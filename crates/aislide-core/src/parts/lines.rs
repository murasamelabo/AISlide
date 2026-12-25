//! Where the lines of a text in a figure end. The text engine fills a line and goes on with the next, which ends Japanese lines in the middle
//! of a word and leaves one or two characters on the last one. The texts of a figure stay as they were written, without hard breaks: a frame
//! that is a little narrower ends the lines where a reader would pause (`balanced_lines` knows such places).
use crate::balanced_lines::{mark, pauses};
use std::collections::HashMap;

/// What a line end costs that divides a word, against the costs of `balanced_lines`.
const DIVIDED: f64 = 40.0;
/// From this cost on a reader finds half a word at the end of a line: `balanced_lines` asks as much for the middle of two kanji.
const WORD: f64 = 30.0;
/// What a last line costs that is shorter than `REST` times the text size: it looks like something left over.
const LEFT_OVER: f64 = 8.0;
const REST: f64 = 4.0;
/// What each em costs that the frame gives up. Text aligned on one side reads best on long lines.
const NARROWER: f64 = 0.35;
/// What uneven lines cost in centered text.
const UNEVEN: f64 = 24.0;
/// Down to this part of its width a frame is made narrower.
const LEAST: f64 = 0.6;

/// Signs that never begin a line, and those that never end one.
pub(crate) const NEVER_FIRST: &str = "、。，．・：；？！ー々ゝゞヽヾ）］｝〉》」』】〕ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ)]}!?,.:;%％℃°…‥";
const NEVER_LAST: &str = "（［｛〈《「『【〔([{$¥￥#";

/// Whether the text engine may begin a line with `next`.
pub(crate) fn may_break(last: char, next: char) -> bool {
    let full = |character: char| character >= '\u{2e80}';
    if next.is_whitespace() || mark(next) { return false; }
    last.is_whitespace() || last == '-' && next.is_alphabetic() || (full(last) || full(next)) && !NEVER_FIRST.contains(next) && !NEVER_LAST.contains(last)
}

/// The pieces of a text that the engine keeps on one line as long as a line has the room for them: its words, where it is written with spaces.
pub(crate) fn pieces(text: &str) -> Vec<&str> {
    let (mut pieces, mut start, mut last) = (Vec::new(), 0, None);
    for (at, character) in text.char_indices() {
        if last.is_some_and(|last| may_break(last, character)) { pieces.push(text[start..at].trim_end()); start = at; }
        last = Some(character);
    }
    pieces.push(text[start..].trim_end());
    pieces
}

/// One paragraph, measured character by character. `places` has the cost of beginning a line with a character where that is possible.
pub(crate) struct Paragraph { advances: Vec<f64>, blank: Vec<bool>, pub(crate) places: Vec<Option<f64>>, size: f64, indent: f64 }

/// The lines of a paragraph on a given width: where each but the first begins, how long each is, and the length at which each but the last
/// would take more of the text.
struct Flow { begins: Vec<usize>, lengths: Vec<f64>, limits: Vec<f64> }

impl Paragraph {
    /// `advances` has the width of each character of `text`; `indent` is what a bullet takes of every line.
    pub(crate) fn new(text: &str, advances: Vec<f64>, size: f64, indent: f64) -> Self {
        let characters: Vec<char> = text.chars().collect();
        let pauses: HashMap<usize, f64> = pauses(text).into_iter().collect();
        let places = (0..characters.len()).map(|at| {
            if at == 0 || !may_break(characters[at - 1], characters[at]) { return None; }
            let end = at - characters[..at].iter().rev().take_while(|character| character.is_whitespace()).count();
            Some(pauses.get(&end).copied().unwrap_or(DIVIDED))
        }).collect();
        Self { advances, blank: characters.iter().map(|character| character.is_whitespace()).collect(), places, size, indent }
    }

    /// The paragraph with text that is `by` times as large.
    pub(crate) fn scaled(&self, by: f64) -> Self {
        Self { advances: self.advances.iter().map(|advance| advance * by).collect(), blank: self.blank.clone(), places: self.places.clone(), size: self.size * by, indent: self.indent * by }
    }

    /// The length of the characters from `start` to `end` without the spaces after them, which hang over the end of a line.
    fn length(&self, start: usize, end: usize) -> f64 {
        let seen = (start..end).rev().find(|at| !self.blank[*at]).map_or(start, |at| at + 1);
        self.advances[start..seen].iter().sum()
    }

    /// The lines as the engine fills them; `None` where a word is longer than a line, which the engine divides wherever the line ends.
    fn flow(&self, width: f64) -> Option<Flow> {
        let (room, count) = (width - self.indent, self.advances.len());
        let mut flow = Flow { begins: Vec::new(), lengths: Vec::new(), limits: Vec::new() };
        let mut start = 0;
        loop {
            if self.length(start, count) <= room { flow.lengths.push(self.length(start, count)); return Some(flow); }
            let mut ends = (start + 1..count).filter(|at| self.places[*at].is_some()).chain([count]);
            let mut next = None;
            let limit = loop {
                let end = ends.next()?;
                let length = self.length(start, end);
                if length > room { break length; }
                next = Some((end, length));
            };
            let (begin, length) = next?;
            flow.begins.push(begin); flow.lengths.push(length); flow.limits.push(limit);
            start = begin;
        }
    }

    fn cost(&self, flow: &Flow, centered: bool) -> f64 {
        if flow.begins.is_empty() { return 0.0; }
        let breaks: f64 = flow.begins.iter().map(|at| self.places[*at].unwrap_or(DIVIDED)).sum();
        let longest = flow.lengths.iter().copied().fold(1.0, f64::max);
        let rest = if flow.lengths[flow.lengths.len() - 1] < (REST * self.size).min(longest / 2.0) { LEFT_OVER } else { 0.0 };
        let average = flow.lengths.iter().sum::<f64>() / flow.lengths.len() as f64;
        breaks + rest + if centered { flow.lengths.iter().map(|length| UNEVEN * ((length - average) / longest).powi(2)).sum() } else { 0.0 }
    }
}

/// The least and the greatest width, at most `width`, between which the lines of `paragraphs` end best, with as many lines as on `width`. The
/// greatest one is infinite where no paragraph needs a second line. `None` leaves the frame as it is.
pub(crate) fn range(paragraphs: &[Paragraph], width: f64, centered: bool) -> Option<[f64; 2]> {
    let flows = |width: f64| paragraphs.iter().map(|paragraph| paragraph.flow(width)).collect::<Option<Vec<Flow>>>();
    let full = flows(width)?;
    let size = paragraphs.iter().map(|paragraph| paragraph.size).reduce(f64::min)?;
    let mut best: Option<(f64, [f64; 2])> = None;
    let mut room = width;
    while room >= width * LEAST {
        let Some(tried) = flows(room) else { break; };
        if tried.iter().zip(&full).any(|(one, other)| one.lengths.len() != other.lengths.len()) { break; }
        let cost = tried.iter().zip(paragraphs).map(|(flow, paragraph)| paragraph.cost(flow, centered)).sum::<f64>() + if centered { 0.0 } else { NARROWER * (width - room) / size };
        if best.is_none_or(|(known, _)| cost < known - 1e-6) {
            let mut range = [0.0, f64::INFINITY];
            for (flow, paragraph) in tried.iter().zip(paragraphs) {
                for length in &flow.lengths { range[0] = f64::max(range[0], length + paragraph.indent); }
                for limit in &flow.limits { range[1] = f64::min(range[1], limit + paragraph.indent); }
            }
            best = Some((cost, range));
        }
        room -= size / 4.0;
    }
    best.map(|(_, range)| range)
}

/// How many line ends of `paragraphs` make a reader stumble in a frame of `width`: those that divide a word, and a last line of only a
/// character or two, a sign counted, below a line that is more than twice as long.
pub(crate) fn poor(paragraphs: &[Paragraph], width: f64) -> usize {
    paragraphs.iter().map(|paragraph| {
        let Some(flow) = paragraph.flow(width) else { return 1; };
        let divided = flow.begins.iter().filter(|at| paragraph.places[**at].is_none_or(|cost| cost >= WORD)).count();
        let longest = flow.lengths.iter().copied().fold(1.0, f64::max);
        divided + usize::from(flow.lengths[flow.lengths.len() - 1] < (2.2 * paragraph.size).min(longest / 2.0))
    }).sum()
}

/// What the worst line end of `paragraphs` costs in a frame of `width`. Infinite where a word is longer than a line.
pub(crate) fn worst(paragraphs: &[Paragraph], width: f64) -> f64 {
    paragraphs.iter().map(|paragraph| paragraph.flow(width).map_or(f64::INFINITY, |flow| flow.begins.iter().map(|at| paragraph.places[*at].unwrap_or(DIVIDED)).fold(0.0, f64::max))).fold(0.0, f64::max)
}

/// How many of `paragraphs` have a word that is longer than a line of `width`, so that the engine divides it wherever the line ends.
pub(crate) fn overrun(paragraphs: &[Paragraph], width: f64) -> usize { paragraphs.iter().filter(|paragraph| paragraph.flow(width).is_none()).count() }

/// How many lines of `paragraphs` stay less than half full because a long word follows. In a narrow box large text then reads as a column of
/// single words. A last line ends where the text ends and does not count.
pub(crate) fn hollow(paragraphs: &[Paragraph], width: f64) -> usize {
    paragraphs.iter().filter_map(|paragraph| paragraph.flow(width).map(|flow| flow.lengths[..flow.begins.len()].iter().filter(|length| **length < (width - paragraph.indent) / 2.0).count())).sum()
}

/// How many lines of `paragraph` end inside a word on `width`, and how long the shortest line is. `None` where a word is longer than the line,
/// which ends after any letter then.
pub(crate) fn divided(paragraph: &Paragraph, width: f64) -> Option<(usize, f64)> {
    let flow = paragraph.flow(width)?;
    Some((flow.begins.iter().filter(|at| paragraph.places[**at].is_none_or(|cost| cost >= WORD)).count(), flow.lengths.iter().copied().fold(f64::INFINITY, f64::min)))
}

/// How many lines `paragraph` takes on `width`, and the length of the longest. A word that is longer than the line is divided wherever the
/// line ends, so the count is an estimate then.
pub(crate) fn taken(paragraph: &Paragraph, width: f64) -> (usize, f64) {
    match paragraph.flow(width) {
        Some(flow) => (flow.lengths.len(), flow.lengths.iter().copied().fold(0.0, f64::max)),
        None => ((paragraph.length(0, paragraph.advances.len()) / (width - paragraph.indent).max(0.1)).ceil() as usize + 1, width),
    }
}

/// The least width on which `paragraph` takes one line, or two that divide no word.
pub(crate) fn least(paragraph: &Paragraph) -> f64 {
    let count = paragraph.advances.len();
    (1..count).filter(|at| paragraph.places[*at].is_some()).map(|at| paragraph.length(0, at).max(paragraph.length(at, count)) + paragraph.indent)
        .filter(|width| poor(std::slice::from_ref(paragraph), *width) == 0).fold(paragraph.length(0, count) + paragraph.indent, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Full-width characters one em, all others 0.55 em, so that the tests do not depend on installed fonts.
    fn paragraph(text: &str) -> Paragraph { Paragraph::new(text, text.chars().map(|character| if character < '\u{2e80}' { 0.55 } else { 1.0 }).collect(), 1.0, 0.0) }

    /// `text` as the engine sets it in the frame that `range` chooses.
    fn set(text: &str, width: f64, centered: bool) -> String {
        let paragraph = paragraph(text);
        let [low, high] = range(std::slice::from_ref(&paragraph), width, centered).unwrap();
        assert!(low <= width && low < high, "{text}: {low} to {high}");
        let flow = paragraph.flow(((low + high) / 2.0).min(width)).unwrap();
        let characters: Vec<char> = text.chars().collect();
        let mut starts = vec![0]; starts.extend(&flow.begins); starts.push(characters.len());
        starts.windows(2).map(|pair| characters[pair[0]..pair[1]].iter().collect::<String>().trim_end().to_owned()).collect::<Vec<_>>().join(" / ")
    }

    #[test]
    fn a_narrower_frame_ends_the_lines_where_a_reader_would_pause() {
        for (text, width, expected) in [
            // In the whole frame the last line would be "れる", "る" and "必要" with half a word before it.
            ("すべての依頼を一か所で受けられる", 14.0, "すべての依頼を一か所で / 受けられる"),
            ("既存の帳票を使い続けられる", 12.0, "既存の帳票を使い / 続けられる"),
            ("対応中の案件を新しい画面に移す必要がある", 18.0, "対応中の案件を新しい画面に / 移す必要がある"),
            ("Blocked tickets need an owner before the switch.", 25.0, "Blocked tickets need an owner / before the switch."),
            // What fits on one line stays there, and a word that is longer than its line is left to the engine.
            ("操作の記録", 12.0, "操作の記録"),
        ] { assert_eq!(set(text, width, false), expected); }
        assert!(range(&[paragraph("Telecommunication")], 6.0, false).is_none());
    }

    #[test]
    fn half_a_word_at_the_end_of_a_line_and_a_lone_character_on_the_last_one_are_poor() {
        let found = |text: &str, width: f64| poor(&[paragraph(text), paragraph("2014")], width);
        // "分け / る。" is both, "二つに分 / ける。" divides a word only.
        assert_eq!([12.5, 11.5, 9.5, 8.5].map(|width| found("開発部門を二つに分ける。", width)), [0, 2, 1, 0]);
        // A compound may be divided between its words, a word of two kanji or of katakana not.
        assert_eq!([8.5, 9.5].map(|width| found("二つの部門が日常業務で使い始める", width)), [0, 1]);
        assert_eq!([5.5, 6.5].map(|width| found("販売ダッシュボード", width)), [1, 1]);
    }

    #[test]
    fn a_short_word_alone_on_a_line_leaves_it_hollow() {
        // "Pick / departments / and / documents." against "Pick departments / and documents."
        assert_eq!([6.5, 9.0].map(|width| hollow(&[paragraph("Pick departments and documents."), paragraph("Try it")], width)), [2, 0]);
        // Japanese text fills its lines, and a last line may be short.
        assert_eq!([4.5, 7.0].map(|width| hollow(&[paragraph("部門と文書の範囲を絞る。")], width)), [0, 0]);
    }

    #[test]
    fn a_name_needs_one_line_or_two_that_divide_no_word() {
        for (text, expected) in [("ダッシュボード", 7.0), ("販売ダッシュボード", 9.0), ("現行システムの延命（保守延長）", 9.0), ("顧客情報", 2.0)] { assert_eq!(least(&paragraph(text)), expected, "{text}"); }
    }

    #[test]
    fn centered_lines_are_about_equally_long() {
        for (text, width, expected) in [
            ("現行システムの延命（保守延長）", 11.0, "現行システムの延命 / （保守延長）"),
            ("Everyday Support Desk", 9.0, "Everyday / Support Desk"),
        ] { assert_eq!(set(text, width, true), expected); }
    }

    #[test]
    fn a_sign_does_not_begin_a_line_and_no_paragraph_gets_another_line() {
        let short = paragraph("二週間の研修");
        let long = paragraph("部門ごとに、二週間の研修がいる");
        let [low, high] = range(&[short, long], 9.0, false).unwrap();
        assert!(low >= 6.0 && high <= 10.0, "{low} to {high}");
        assert!(!may_break('に', '、') && !may_break('「', '新') && may_break('、', '二') && !may_break('n', 'e') && may_break(' ', 'n') && !may_break('n', ' '));
    }
}
