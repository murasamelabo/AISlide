//! Finds where the paragraphs and the characters of an edited text come from.
//!
//! The file has more for a text than the model: links on some of its words, strike-through, letter spacing. An edit sends the text anew,
//! often with lines added, moved or taken away, and with runs joined or split where the model sees no difference. So neither the place of a
//! line nor that of a run tells which one of the file it was. Their words do.

use crate::balanced_lines::{Class, class};
use std::ops::Range;

/// How alike two paragraphs are that are the same line, changed or moved: half of their words. The scale ends at 1000.
const SAME_LINE: u32 = 500;
/// How alike a changed line has to be at another place, where its position tells nothing.
const SAME_LINE_ELSEWHERE: u32 = 750;
/// The value of a pair of equal lines. No number of lines that are only alike outweighs it.
const EQUAL: u32 = 1_000_000;
/// The largest table of pairs. A text that needs more has very many lines or words, and is paired in its order.
const LARGEST: usize = 1_000_000;

/// What a new paragraph is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Source {
    /// The old paragraph.
    pub old: usize,
    /// Whether it takes the place of that one. Otherwise it stands behind the new paragraph before it.
    pub place: bool,
    /// Whether it is that line, with its words as they were, changed or replaced. Otherwise it is a new line that only looks like it.
    pub words: bool,
}

/// What a new character is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Origin {
    /// The old run.
    pub run: usize,
    /// Whether it belongs to the words of that run or stands in for them. Otherwise it only looks like them.
    pub words: bool,
}

/// The words of a text. Japanese has no spaces, but a change of the script mostly is a border.
fn words(text: &[char]) -> Vec<Range<usize>> {
    let (mut result, mut last): (Vec<Range<usize>>, _) = (Vec::new(), None);
    for (index, character) in text.iter().enumerate() {
        let kind = match class(*character) { kind @ (Class::Kanji | Class::Hiragana | Class::Katakana) => Some(kind), _ => character.is_alphanumeric().then_some(Class::Word) };
        if kind.is_some() {
            match result.last_mut().filter(|_| kind == last) { Some(word) => word.end = index + 1, None => result.push(index..index + 1) }
        }
        last = kind;
    }
    result
}

fn same_word(left: &[char], right: &[char]) -> bool { left.iter().flat_map(|character| character.to_lowercase()).eq(right.iter().flat_map(|character| character.to_lowercase())) }

/// Pairs the members of two rows in their order so that the sum of the values is as large as it can be. Without a value two members are no
/// pair. The answer is `None` for rows that are too long.
fn align(old: usize, new: usize, value: impl Fn(usize, usize) -> Option<u32>) -> Option<Vec<(usize, usize)>> {
    if old.saturating_mul(new) > LARGEST { return None; }
    let at = |left: usize, right: usize| left * (new + 1) + right;
    let mut best = vec![0u32; (old + 1) * (new + 1)];
    let mut pair = vec![false; best.len()];
    for left in (0..old).rev() {
        for right in (0..new).rev() {
            let apart = best[at(left + 1, right)].max(best[at(left, right + 1)]);
            let together = value(left, right).map(|value| value + best[at(left + 1, right + 1)]);
            pair[at(left, right)] = together.is_some_and(|together| together >= apart);
            best[at(left, right)] = together.unwrap_or(0).max(apart);
        }
    }
    let (mut left, mut right, mut result) = (0, 0, Vec::new());
    while left < old && right < new {
        if pair[at(left, right)] { result.push((left, right)); left += 1; right += 1; }
        else if best[at(left + 1, right)] >= best[at(left, right + 1)] { left += 1; } else { right += 1; }
    }
    Some(result)
}

/// The words that two texts have in common, in their order, and the share of them: 1000 where both have the same words.
fn common(old: &[char], old_words: &[Range<usize>], new: &[char], new_words: &[Range<usize>]) -> (Vec<(usize, usize)>, u32) {
    let pairs = align(old_words.len(), new_words.len(), |left, right| same_word(&old[old_words[left].clone()], &new[new_words[right].clone()]).then(|| old_words[left].len() as u32)).unwrap_or_default();
    let both: usize = pairs.iter().map(|(left, right)| old_words[*left].len() + new_words[*right].len()).sum();
    let all: usize = old_words.iter().chain(new_words).map(Range::len).sum();
    (pairs, (both * 1000 / all.max(1)) as u32)
}

/// The sources of the paragraphs `new`. `alike` tells whether two paragraphs are the same in every respect.
pub(crate) fn paragraphs(old: &[String], new: &[String], alike: impl Fn(usize, usize) -> bool) -> Vec<Source> {
    let shorter = old.len().min(new.len());
    let start = (0..shorter).take_while(|index| alike(*index, *index)).count();
    let end = (0..shorter - start).take_while(|index| alike(old.len() - 1 - index, new.len() - 1 - index)).count();
    let mut result: Vec<Option<Source>> = (0..new.len()).map(|index| {
        let old = if index < start { index } else if index >= new.len() - end { index + old.len() - new.len() } else { return None };
        Some(Source { old, place: true, words: true })
    }).collect();
    let (left, right) = (start..old.len() - end, start..new.len() - end);
    let split = |texts: &[String]| -> Vec<(Vec<char>, Vec<Range<usize>>)> { texts.iter().map(|text| { let text: Vec<_> = text.chars().collect(); let words = words(&text); (text, words) }).collect() };
    let (old_lines, new_lines) = (split(&old[left.clone()]), split(&new[right.clone()]));
    let small = left.len().saturating_mul(right.len()) <= LARGEST;
    // How alike two lines are. An empty line is like any other, and says little.
    let values: Vec<u32> = if !small { Vec::new() } else {
        old_lines.iter().zip(left.clone()).flat_map(|(old_line, old_index)| new_lines.iter().zip(right.clone()).map(move |(new_line, new_index)| (old_line, old_index, new_line, new_index))).map(|((text, words), old_index, (new_text, new_words), new_index)| {
            if text == new_text { (if words.is_empty() { SAME_LINE } else { EQUAL }) + u32::from(alike(old_index, new_index)) }
            else { common(text, words, new_text, new_words).1.min(999) }
        }).collect()
    };
    let value = |old: usize, new: usize| values[(old - left.start) * right.len() + new - right.start];
    let pairs = align(left.len(), right.len(), |old, new| Some(1 + values[old * right.len() + new])).unwrap_or_else(|| (0..left.len().min(right.len())).map(|index| (index, index)).collect());
    let pairs: Vec<_> = pairs.into_iter().map(|(old, new)| (left.start + old, right.start + new)).collect();
    let mut free: Vec<bool> = vec![true; old.len()];
    // Between two lines that are still there, as many new lines as there were old ones stand in for them, as in a translation.
    let sure = |(old, new): &(usize, usize)| small && value(*old, *new) >= SAME_LINE;
    let mut from = (left.start, right.start);
    let mut index = 0;
    while index <= pairs.len() {
        let next = (index..pairs.len()).find(|index| sure(&pairs[*index])).unwrap_or(pairs.len());
        let to = pairs.get(next).copied().unwrap_or((left.end, right.end));
        let words = to.0 - from.0 == to.1 - from.1;
        for (old, new) in &pairs[index..next] { result[*new] = Some(Source { old: *old, place: true, words }); free[*old] = !words; }
        if let Some((old, new)) = pairs.get(next) { result[*new] = Some(Source { old: *old, place: true, words: true }); free[*old] = false; }
        from = (to.0 + 1, to.1 + 1);
        index = next + 1;
    }
    // A line that moved past another one is still that line.
    if small {
        let mut moved: Vec<_> = right.clone().filter(|new| result[*new].is_none_or(|source| !source.words)).flat_map(|new| left.clone().filter(|old| free[*old]).map(move |old| (old, new)))
            .filter(|(old, new)| value(*old, *new) >= SAME_LINE_ELSEWHERE && !old_lines[old - left.start].1.is_empty()).collect();
        moved.sort_by_key(|(old, new)| std::cmp::Reverse(value(*old, *new)));
        let mut done = vec![false; new.len()];
        for (old, new) in moved { if free[old] && !done[new] { result[new] = Some(Source { old, place: false, words: true }); free[old] = false; done[new] = true; } }
    }
    // A new line looks like the one before it.
    let first = result.iter().flatten().next().map_or(0, |source| source.old);
    let mut before = first;
    result.into_iter().map(|source| { let source = source.unwrap_or(Source { old: before, place: false, words: false }); before = source.old; source }).collect()
}

/// The origins of the characters of a paragraph. `old` are the texts of its runs in the file, `new` those of the model, and `marks` is what
/// belongs to the words of each old run and not to their look, such as a link.
pub(crate) fn characters(old: &[&str], marks: &[String], new: &[&str]) -> Vec<Origin> {
    fn flat(runs: &[&str]) -> (Vec<char>, Vec<usize>) { runs.iter().enumerate().flat_map(|(run, text)| text.chars().map(move |character| (character, run))).unzip() }
    let ((old, old_runs), (new, new_runs)) = (flat(old), flat(new));
    let mut finder = Finder { result: vec![Origin { run: 0, words: false }; new.len()], old, old_runs, marks, new, new_runs };
    let (old, new) = (0..finder.old.len(), 0..finder.new.len());
    finder.find(old, new);
    for run in 0..marks.len() { finder.search(run); }
    finder.result
}

struct Finder<'a> { old: Vec<char>, old_runs: Vec<usize>, marks: &'a [String], new: Vec<char>, new_runs: Vec<usize>, result: Vec<Origin> }

impl Finder<'_> {
    fn same_marks(&self, mut runs: impl Iterator<Item = usize>) -> bool { runs.next().is_none_or(|first| runs.all(|run| self.marks[run] == self.marks[first])) }

    /// Text without a link has nothing that only its words may have.
    fn set(&mut self, new: Range<usize>, run: usize, words: bool) { let words = words || self.marks.get(run).is_none_or(String::is_empty); self.result[new].fill(Origin { run, words }); }

    /// Finds a link that is lost in the order of the words, because it moved within the paragraph.
    fn search(&mut self, run: usize) {
        if self.marks[run].is_empty() || self.result.contains(&Origin { run, words: true }) { return; }
        let text: Vec<char> = self.old.iter().zip(&self.old_runs).filter(|(_, of)| **of == run).map(|(character, _)| *character).collect();
        let own = words(&text);
        let (Some(first), Some(last)) = (own.first(), own.last()) else { return };
        let text = &text[first.start..last.end];
        let all = words(&self.new);
        let places: Vec<_> = all.iter().map(|word| word.start..word.start + text.len()).filter(|place| self.new.get(place.clone()) == Some(text) && all.iter().any(|word| word.end == place.end)).collect();
        if let [place] = &places[..] {
            if !self.result[place.clone()].iter().any(|origin| origin.words && !self.marks[origin.run].is_empty()) { self.set(place.clone(), run, true); }
        }
    }

    /// Finds the origins of a part of the new text that stands where this part of the old one stood.
    fn find(&mut self, mut old: Range<usize>, mut new: Range<usize>) {
        while !old.is_empty() && !new.is_empty() && self.old[old.start] == self.new[new.start] { self.result[new.start] = Origin { run: self.old_runs[old.start], words: true }; old.start += 1; new.start += 1; }
        while !old.is_empty() && !new.is_empty() && self.old[old.end - 1] == self.new[new.end - 1] { old.end -= 1; new.end -= 1; self.result[new.end] = Origin { run: self.old_runs[old.end], words: true }; }
        if new.is_empty() { return; }
        if old.is_empty() {
            let before = old.start.checked_sub(1).map(|index| self.old_runs[index]);
            let after = self.old_runs.get(old.start).copied();
            // Within a link the new text belongs to it, at its end it does not. At the ends of a paragraph it has what all of the words have.
            let words = if before.is_some() && after.is_some() { self.same_marks([before, after].into_iter().flatten()) } else { self.same_marks(self.old_runs.iter().copied()) };
            self.set(new, before.or(after).unwrap_or(0), words);
            return;
        }
        let runs = |runs: &[usize]| { let mut runs = runs.to_vec(); runs.dedup(); runs };
        let (gone, into) = (runs(&self.old_runs[old.clone()]), runs(&self.new_runs[new.clone()]));
        if let [run] = gone[..] { self.set(new, run, true); return; }
        let shift = |words: Vec<Range<usize>>, by: usize| -> Vec<Range<usize>> { words.into_iter().map(|word| word.start + by..word.end + by).collect() };
        let (old_words, new_words) = (shift(words(&self.old[old.clone()]), old.start), shift(words(&self.new[new.clone()]), new.start));
        let (mut pairs, share) = common(&self.old, &old_words, &self.new, &new_words);
        // Runs that say little by their words, as in a translation, stand in for those before them.
        if share < SAME_LINE && gone.len() == into.len() {
            for index in new { let place = into.iter().position(|run| *run == self.new_runs[index]).unwrap_or(0); self.result[index] = Origin { run: gone[place], words: true }; }
            return;
        }
        if pairs.is_empty() && old_words.len() == new_words.len() { pairs = (0..old_words.len()).map(|index| (index, index)).collect(); }
        let one = matches!(pairs[..], [(left, right)] if old_words[left] == old && new_words[right] == new);
        if one && old.len() == new.len() {
            for (index, old) in new.zip(old) { self.result[index] = Origin { run: self.old_runs[old], words: true }; }
            return;
        }
        if one || pairs.is_empty() {
            // The words are gone, and nothing tells which of the new ones have their links.
            let words = self.same_marks(gone.iter().copied());
            self.set(new, gone[0], words);
            return;
        }
        let (mut left, mut right) = (old.start, new.start);
        for (old_word, new_word) in pairs.into_iter().map(|(left, right)| (old_words[left].clone(), new_words[right].clone())) {
            self.find(left..old_word.start, right..new_word.start);
            (left, right) = (old_word.end, new_word.end);
            self.find(old_word, new_word);
        }
        self.find(left..old.end, right..new.end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The new lines with the number of the old line that each is made from. `=` is that line in its place, `~` a line that moved, `?` one
    /// that takes the place of another, and `+` a new one.
    fn lines(old: &[&str], new: &[&str]) -> Vec<String> {
        let [old, new] = [old, new].map(|lines| lines.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>());
        paragraphs(&old, &new, |left, right| old[left] == new[right]).into_iter().map(|source| format!("{}{}", match (source.place, source.words) { (true, true) => '=', (false, true) => '~', (true, false) => '?', (false, false) => '+' }, source.old)).collect()
    }

    #[test]
    fn a_line_is_found_by_its_words() {
        let old = ["Alpha", "Old price 100", "Read the docs", "Gamma", "Delta"];
        assert_eq!(lines(&old, &old), ["=0", "=1", "=2", "=3", "=4"]);
        assert_eq!(lines(&old, &["Alpha", "Read the docs", "Gamma", "Delta", "New"]), ["=0", "=2", "=3", "=4", "+4"]);
        assert_eq!(lines(&old, &["Alpha", "Gamma", "Old price 100", "Read the docs", "Delta"]), ["=0", "~3", "=1", "=2", "=4"]);
        assert_eq!(lines(&old, &["Alpha", "New", "Old price 100", "Read the docs", "Gamma", "Epsilon"]), ["=0", "+0", "=1", "=2", "=3", "=4"]);
        assert_eq!(lines(&old, &["New", "Alpha", "Old price 90", "Read the docs", "Gamma"]), ["+0", "=0", "=1", "=2", "=3"]);
        // Two lines change their places, and one of them its words as well.
        assert_eq!(lines(&["Alpha", "Read the docs"], &["Read the new docs", "Alpha"]), ["~1", "=0"]);
        // Equal lines count for more than any number of lines that are alike.
        assert_eq!(lines(&["Price 100", "Price 200"], &["Price 200", "Price 300"]), ["=1", "+1"]);
        assert_eq!(lines(&["Alpha beta", "", "Gamma"], &["", "Alpha beta gamma", "Gamma"]), ["+0", "=0", "=2"]);
    }

    #[test]
    fn as_many_new_lines_stand_in_for_the_old_ones() {
        assert_eq!(lines(&["Old price", "Read the docs"], &["以前の価格", "資料を読む"]), ["=0", "=1"]);
        assert_eq!(lines(&["Title", "Old price", "Read the docs", "End"], &["Title", "以前の価格", "資料を読む", "End"]), ["=0", "=1", "=2", "=3"]);
        // One line for two may be either of them.
        assert_eq!(lines(&["Old price", "Read the docs"], &["以前の価格"]), ["?0"]);
        assert_eq!(lines(&["Old price"], &["以前の価格", "資料を読む"]), ["?0", "+0"]);
    }

    /// The new text cut where the run or its marks change: the number of the run, with `-` where the text only looks like it. The second and
    /// the fourth run have a mark each.
    fn parts(old: &[&str], new: &[&str]) -> Vec<(String, String)> {
        let marks: Vec<_> = (0..old.len()).map(|index| if index % 2 == 1 { format!("link {index}") } else { String::new() }).collect();
        let mut result: Vec<(String, String)> = Vec::new();
        for (character, origin) in new.concat().chars().zip(characters(old, &marks, new)) {
            let name = format!("{}{}", origin.run, if origin.words { "" } else { "-" });
            match result.last_mut().filter(|(last, _)| *last == name) { Some((_, text)) => text.push(character), None => result.push((name, character.into())) }
        }
        result
    }
    fn expected(parts: &[(&str, &str)]) -> Vec<(String, String)> { parts.iter().map(|(name, text)| ((*name).into(), (*text).into())).collect() }

    #[test]
    fn a_link_stays_with_its_words() {
        let old = ["See ", "docs", " for details"];
        assert_eq!(parts(&old, &["See docs for details"]), expected(&[("0", "See "), ("1", "docs"), ("2", " for details")]));
        assert_eq!(parts(&old, &["See docs for more"]), expected(&[("0", "See "), ("1", "docs"), ("2", " for more")]));
        assert_eq!(parts(&old, &["See guides for details"]), expected(&[("0", "See "), ("1", "guides"), ("2", " for details")]));
        assert_eq!(parts(&old, &["Now see our docs for more"]), expected(&[("0", "Now see our "), ("1", "docs"), ("2", " for more")]));
        assert_eq!(parts(&old, &["For details see docs"]), expected(&[("2", "For details see "), ("1", "docs")]));
        // Within the link, and behind it.
        assert_eq!(parts(&old, &["See doc pages for details"]), expected(&[("0", "See "), ("1", "doc pages"), ("2", " for details")]));
        assert_eq!(parts(&["See ", "docs"], &["See docs today"]), expected(&[("0", "See "), ("1", "docs"), ("1-", " today")]));
        assert_eq!(parts(&["", "Docs", " have it"], &["New Docs have it"]), expected(&[("1-", "New "), ("1", "Docs"), ("2", " have it")]));
        // A line that is a link as a whole stays one.
        assert_eq!(parts(&["", "Read the docs"], &["Read the docs today"]), expected(&[("1", "Read the docs today")]));
        // Its words are gone.
        assert_eq!(parts(&old, &["See for details"]), expected(&[("0", "See "), ("2", "for details")]));
        assert_eq!(parts(&old, &["Nothing left"]), expected(&[("0", "Nothing left")]));
        assert_eq!(parts(&["", "Docs", " for ", "details"], &["Nothing left"]), expected(&[("1-", "Nothing left")]));
    }

    #[test]
    fn as_many_words_or_runs_stand_in_for_the_old_ones() {
        assert_eq!(parts(&["Read the ", "docs", " now"], &["Read a guide today"]), expected(&[("0", "Read a "), ("1", "guide"), ("2", " today")]));
        assert_eq!(parts(&["Open the ", "Entra admin center", " to manage Entra"], &["Entra を管理するには ", "Entra 管理センター", "を開きます"]), expected(&[("0", "Entra を管理するには "), ("1", "Entra 管理センター"), ("2", "を開きます")]));
        assert_eq!(parts(&["詳細は", "資料", "を参照"], &["詳しくは資料を確認"]), expected(&[("0", "詳しくは"), ("1", "資料"), ("2", "を確認")]));
        assert_eq!(parts(&["詳細は", "資料", "を参照"], &["詳細は別紙を参照"]), expected(&[("0", "詳細は"), ("1", "別紙"), ("2", "を参照")]));
    }
}
