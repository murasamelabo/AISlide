//! How the text of a content slide is set: one size for all of its slots, the distance of its lines, the space between its paragraphs, its
//! bullets, and where short texts end their lines. An author's own paragraph settings always win.
use crate::{
    balanced_lines::{arrange, Lines, UNSOUND},
    composition_pattern::{language, lines as lines_of},
    design::Theme,
    design_tokens::DesignTokens,
    layout::{Measurement, Ruler},
    line_ends::on_lines,
    model::{Bullet, Element, TextAlign, TextFormat, TextPadding, VerticalAlign},
    parts::lines::{self, Paragraph},
    rich_text::{plain_text, RichParagraph, Spacing, SINGLE},
    Result,
};
use std::collections::HashMap;

/// A distance of lines as a multiple of the text size. No other place of the composer turns one into a `Spacing`.
pub(crate) fn times(multiple: f64) -> Spacing { Spacing::Percent((multiple / SINGLE * 100_000.0).round() as u32) }

/// A space above or below a paragraph.
pub(crate) fn pixels(value: f64) -> Spacing { Spacing::Points((value * 75.0).round() as u32) }

/// Distance of the lines of labels, table cells and other text that is read at a glance.
pub(crate) const LABEL_PITCH: f64 = 1.2;

/// Size, color and place of one text.
#[derive(Clone, Copy)]
pub(crate) struct Look { pub size: f64, pub color: &'static str, pub bold: bool, pub major: bool, pub align: TextAlign, pub vertical: VerticalAlign }

pub(crate) fn text_format(paragraphs: Vec<RichParagraph>, look: Look) -> TextFormat {
    TextFormat { alignment: look.align, vertical: look.vertical, font_family: Some(if look.major { "@major" } else { "@minor" }.into()), paragraphs, ..Default::default() }
}

/// The lines that `paragraphs` take on `width`, and their height.
pub(crate) fn measure(paragraphs: &[RichParagraph], width: f64, look: Look, theme: &Theme) -> Result<Measurement> {
    crate::layout::graph_rich_metrics(&plain_text(paragraphs), width, 4096.0, look.size, look.bold, &text_format(paragraphs.to_vec(), look), theme)
}

/// How much room the text of a slide asks for. A slide takes the first of these that it can.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rhythm {
    /// Size of running text; every slot of the slide shares it.
    pub size: f64,
    /// Distance of the lines of running text, as a multiple of its size.
    pub pitch: f64,
    /// The part of the usual space between paragraphs that is left.
    pub air: f64,
    /// A size above the usual one, for a slide with so little text that it would look empty.
    pub enlarged: bool,
    /// Boxes keep their usual margins although the text in them is larger: a few pixels can decide whether a word stays whole.
    pub snug: bool,
    /// The part of its first height that a chart or a picture keeps when the text beside or below it needs more than its share.
    pub visual: f64,
    /// Smaller margins inside boxes and between them: what is left to give before a slide is refused.
    pub tight: bool,
    /// Text as it is written, with nothing added: a page that is composed as the first version of the templates had it.
    pub plain: bool,
}

/// The ways to set a slide in the order they are tried: larger text for a slide with little on it, then the size of the design with less and
/// less air. Text is never made smaller than that size.
pub(crate) fn rhythms(tokens: &DesignTokens, enlarge: bool, east_asian: bool) -> Vec<Rhythm> {
    let scale = &tokens.type_scale;
    // Kana and kanji fill their line from top to bottom, so they need more air between the lines than Latin letters.
    let loose = if east_asian { 1.4 } else { 1.35 };
    let mut rhythms: Vec<Rhythm> = scale.steps.iter().rev().filter(|size| enlarge && **size > scale.body)
        .flat_map(|size| [false, true].map(|snug| Rhythm { size: *size, pitch: loose, air: 1.0, enlarged: true, snug, visual: 1.0, tight: false, plain: false })).collect();
    rhythms.extend([(loose, 1.0, 0.8, false), (1.25, 1.0, 0.65, false), (1.15, 0.6, 0.0, false), (1.15, 0.0, 0.0, true)].map(|(pitch, air, visual, tight)| Rhythm { size: scale.body, pitch, air, enlarged: false, snug: false, visual, tight, plain: false }));
    rhythms
}

pub(crate) fn east_asian(text: &str) -> bool { language(text) != "en-US" }

/// Whether a paragraph is a bold line that heads the ones after it.
fn heads(paragraph: &RichParagraph) -> bool {
    let mut shown = paragraph.runs.iter().filter(|run| !run.text.trim().is_empty()).peekable();
    shown.peek().is_some() && shown.all(|run| run.style.bold == Some(true))
}

fn blank(paragraph: &RichParagraph) -> bool { paragraph.runs.iter().all(|run| run.text.trim().is_empty()) }

/// `paragraphs` with what their author left open. Half a line stands between two of them, a whole one in front of a bold line that starts a
/// group and little behind it. Bullets start at the edge of the text, in `accent`, and the text hangs beside them.
pub(crate) fn spaced(mut paragraphs: Vec<RichParagraph>, rhythm: &Rhythm, accent: Option<&str>) -> Vec<RichParagraph> {
    let (count, size) = (paragraphs.len(), rhythm.size);
    for index in 0..count {
        let gap = paragraphs.get(index + 1).filter(|next| next.space_before.is_none() && !blank(next) && !blank(&paragraphs[index])).map(|next| {
            let (own, next) = (heads(&paragraphs[index]), heads(next));
            size * rhythm.air * if next && !own { 1.0 } else if own && !next { 0.3 } else { 0.5 }
        }).filter(|gap| *gap > 0.0);
        let paragraph = &mut paragraphs[index];
        paragraph.line_spacing.get_or_insert(times(rhythm.pitch));
        if paragraph.space_after.is_none() { paragraph.space_after = gap.map(pixels); }
        if paragraph.bullet == Some(Bullet::Bullet) {
            if paragraph.margin_left.is_none() && paragraph.indent.is_none() {
                let step = (size * 9525.0).round() as i32;
                paragraph.margin_left = Some(step * (i32::from(paragraph.level.unwrap_or(0)) + 1));
                paragraph.indent = Some(-step);
            }
        }
        if matches!(paragraph.bullet, Some(Bullet::Bullet | Bullet::Numbered)) && paragraph.bullet_color.is_none() { paragraph.bullet_color = accent.map(str::to_owned); }
    }
    paragraphs
}

/// The line ends of a longer paragraph do not count when a text size is chosen: nobody notices one of them among so many.
const SHORT: usize = 4;
/// A paragraph of more lines keeps the breaks of the text engine. Up to here a character alone on the last line of a card is still seen.
pub(crate) const LONG: usize = 8;
/// The part of a frame that a line may fill to be sure of its end.
const SURE: f64 = 0.99;
/// Down to this part of its width a frame gets narrower for better line ends.
const LEAST: f64 = 0.55;

/// Where the lines of a text end.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ends {
    /// Width of the frame.
    pub width: f64,
    /// How badly the lines of a short text still end: two for each that divides a word or leaves a character or two for the last one, one where
    /// only a font that runs a little wider would do that, four for a word that is longer than a line, and one for a line that a long word
    /// leaves less than half full.
    pub poor: usize,
}

/// The width, at most that of `frame`, on which each line of a short text ends where a reader would pause. It takes as many lines as on the whole
/// width, or one more where only that keeps words whole and the height of `frame` has room for it. The frame gets narrower, the text keeps no
/// breaks of its own and flows again when somebody edits it.
pub(crate) fn settled(paragraphs: &[RichParagraph], frame: [f64; 2], look: Look, theme: &Theme) -> Result<Ends> {
    ends(paragraphs, frame, look.size, look.bold, &text_format(Vec::new(), look), theme)
}

/// `height` is what the text may take where that is more than it takes on the whole width.
fn ends(paragraphs: &[RichParagraph], [width, height]: [f64; 2], size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Result<Ends> {
    let set = |paragraphs: &[RichParagraph], width: f64| crate::layout::graph_rich_metrics(&plain_text(paragraphs), width, 4096.0, size, bold, &TextFormat { paragraphs: paragraphs.to_vec(), ..format.clone() }, theme);
    let mut ends = Ends { width, poor: 0 };
    let whole = set(paragraphs, width)?;
    if whole.lines <= paragraphs.len() { return Ok(ends); }
    let alone = |at: usize, width: f64| set(std::slice::from_ref(&paragraphs[at]), width).map(|measured| measured.lines);
    let counts = (0..paragraphs.len()).map(|at| alone(at, width)).collect::<Result<Vec<usize>>>()?;
    let longest = counts.iter().copied().max().unwrap_or(1);
    if longest > LONG { return Ok(ends); }
    let mut measured = advances(paragraphs, size, bold, format, theme)?;
    ease(&mut measured, paragraphs);
    let narrowed = |from: f64, height: f64| -> Result<Option<f64>> {
        let Some([least, most]) = lines::range(&measured, from, format.alignment == TextAlign::Center).filter(|range| range[1].is_finite()) else { return Ok(None) };
        let most = most.min(from);
        // In the middle of the range a font that runs a little wider or narrower in PowerPoint still ends the lines at the same places. A bullet
        // that takes more room than its indent may need the greatest width.
        for narrow in [(least + most) / 2.0, most - 1.0].map(|narrow| (narrow * 100.0).ceil() / 100.0) {
            if narrow >= least && f64::from(set(paragraphs, narrow)?.measured_height) <= height + 0.5 { return Ok(Some(narrow)); }
        }
        Ok(None)
    };
    let usual = f64::from(whole.measured_height);
    if let Some(narrow) = narrowed(width, usual)? { ends.width = narrow; }
    if longest > SHORT { return Ok(ends); }
    // A line that only just fits here is one character too long in a font that runs a little wider. "Approv / e it" is worse than a short word
    // alone on the last line.
    let poor = |width: f64| lines::poor(&measured, width) + lines::poor(&measured, width * SURE) + 2 * lines::overrun(&measured, width) + lines::hollow(&measured, width);
    ends.poor = poor(ends.width);
    // A narrower frame ends the lines of some texts better, and so does one line more where the box has room for it. The widest such frame is
    // the best. A line that only just fits is no reason for that, and the heading above a text takes no other line for its sake.
    let headings: Vec<usize> = if paragraphs.iter().all(heads) { Vec::new() } else { (0..paragraphs.len()).filter(|at| heads(&paragraphs[*at])).collect() };
    let mut room = width - size / 2.0;
    while ends.poor > 1 && room >= width * LEAST {
        if poor(room) < ends.poor {
            // What is too tall here is not less tall in a frame that is narrower still.
            let Some(narrow) = narrowed(room, usual.max(height))? else { break };
            for at in &headings { if alone(*at, narrow)? > counts[*at] { return Ok(ends); } }
            let poor = poor(narrow);
            if poor < ends.poor { ends = Ends { width: narrow, poor }; }
        }
        room -= size / 2.0;
    }
    Ok(ends)
}

/// `settled` for a finished text: its frame stays, and the words get a wider margin. Returns how badly the lines still end.
pub(crate) fn settle(element: &mut Element, theme: &Theme) -> Result<usize> {
    let [left, top, inner, tall] = element.content_frame();
    let (Element::Text { text, width, height, font_size, bold, format, .. } | Element::Shape { text, width, height, font_size, bold, format, .. }) = element else { return Ok(0) };
    if text.trim().is_empty() { return Ok(0); }
    let paragraphs = if format.paragraphs.is_empty() { lines_of(text) } else { format.paragraphs.clone() };
    let ends = ends(&paragraphs, [inner, tall], *font_size, *bold, format, theme)?;
    let spare = inner - ends.width;
    if spare > 0.5 {
        let before = match format.alignment { TextAlign::Center => spare / 2.0, TextAlign::Right => spare, _ => 0.0 };
        format.padding = Some(TextPadding { left: left + before, right: *width - left - inner + spare - before, top, bottom: *height - top - tall });
    }
    Ok(ends.poor)
}

/// A name with line breaks where a reader pauses, for one that no width ends well: "会社の / ツールだけを使う". `None` where its lines need none. A
/// name is read like a title, so half a word or a lone particle at the end of its line is seen at once. The breaks stand in its one paragraph, as
/// Shift+Enter makes them.
pub(crate) fn broken(name: &RichParagraph, width: f64, look: Look, theme: &Theme) -> Result<Option<Vec<RichParagraph>>> {
    let ([run], alone) = (name.runs.as_slice(), std::slice::from_ref(name)) else { return Ok(None) };
    let count = measure(alone, width, look, theme)?.lines;
    if count < 2 || !east_asian(&run.text) { return Ok(None); }
    let format = text_format(Vec::new(), look);
    let ends = settled(alone, [width, 0.0], look, theme)?;
    let mut measured = advances(alone, look.size, look.bold, &format, theme)?;
    ease(&mut measured, alone);
    let worst = lines::worst(&measured, ends.width);
    if ends.poor == 0 && worst < UNSOUND { return Ok(None); }
    // One line more is better than half a word, but not than a compound on two lines.
    for limit in count..=count + usize::from(ends.poor > 0 || worst >= PARTICLE) {
        let set = divided(name, width, limit, look, theme)?;
        if set.sound && set.lines.len() > 1 { return Ok(Some(on_lines(name, &set.lines))); }
    }
    Ok(None)
}

/// The numbers of lines that a sentence of `count` lines may take for good line ends. In a narrow column a line holds two or three words, so a
/// longer one may need two more.
pub(crate) fn limits(count: usize) -> std::ops::RangeInclusive<usize> { count..=count + if count < 4 { 1 } else { 2 } }

/// The paragraphs of a card, or of a text beside a chart, as they stand in a frame, and where their lines end: on the width that suits them best, and
/// where no width ends a sentence well, with line breaks in it.
pub(crate) fn placed(paragraphs: &[RichParagraph], frame: [f64; 2], look: Look, theme: &Theme) -> Result<(Vec<RichParagraph>, Ends)> {
    let ends = settled(paragraphs, frame, look, theme)?;
    let (mut lines, mut set, mut torn) = (paragraphs.to_vec(), ends, 0);
    // A width on which the lines of these sentences do not wrap once more may be wrong for one that ended well before. That one gets line breaks as
    // well then, until no other sentence asks for them.
    let (mut width, mut marked) = (ends.width, vec![None; paragraphs.len()]);
    for _ in 0..=paragraphs.len() {
        let before = marked.iter().flatten().count();
        let Some(eased) = eased(paragraphs, width, &mut marked, frame, look, theme)? else { break; };
        let anew = settled(&eased.paragraphs, frame, look, theme)?;
        width = anew.width.max(eased.width / SURE).min(frame[0]);
        if anew.poor == 0 || anew.poor < set.poor { (lines, set, torn) = (eased.paragraphs, anew, 2 * eased.broken); }
        if anew.poor == 0 || marked.iter().flatten().count() == before { break; }
    }
    if let Some(named) = named(&lines, set.width, frame[0], look, theme)? {
        let anew = settled(&named, frame, look, theme)?;
        if anew.poor <= set.poor { (lines, set) = (named, anew); }
    }
    Ok((lines, Ends { poor: (set.poor + torn).min(ends.poor), ..set }))
}

/// The names above sentences with a line break where a reader pauses, for those that end badly on `settled`. A name alone would have a narrower frame,
/// but the sentences below may need the width: "本文まで / 探せる" above "添付ファイルも / 対象にする". `None` where nothing changes.
fn named(paragraphs: &[RichParagraph], settled: f64, width: f64, look: Look, theme: &Theme) -> Result<Option<Vec<RichParagraph>>> {
    if paragraphs.iter().all(heads) { return Ok(None); }
    let format = text_format(Vec::new(), look);
    let (mut output, mut changed) = (Vec::with_capacity(paragraphs.len() + 1), false);
    for (at, paragraph) in paragraphs.iter().enumerate() {
        let alone = std::slice::from_ref(paragraph);
        let whole = paragraph.runs.len() == 1 && !paragraph.continued && paragraphs.get(at + 1).is_none_or(|next| !next.continued);
        if heads(paragraph) && whole && east_asian(&paragraph.runs[0].text) {
            let count = measure(alone, width, look, theme)?.lines;
            let mut measured = advances(alone, look.size, look.bold, &format, theme)?;
            ease(&mut measured, alone);
            if count > 1 && (lines::poor(&measured, settled) > 0 || lines::worst(&measured, settled) >= UNSOUND) {
                let set = divided(paragraph, width, count, look, theme)?;
                if set.sound && set.lines.len() > 1 { output.extend(on_lines(paragraph, &set.lines)); changed = true; continue; }
            }
        }
        output.push(paragraph.clone());
    }
    Ok(changed.then_some(output))
}

/// A text with line breaks in some of its sentences.
struct Eased {
    paragraphs: Vec<RichParagraph>,
    /// How many of the breaks divide a word, counted as in `Lines`.
    broken: usize,
    /// The width of the longest line that ends with such a break or begins behind one.
    width: f64,
}

/// The sentences of a text with line breaks where a reader pauses, for those that end badly on `settled`, the width that suits all of the text best.
/// The name above a sentence may keep the frame from getting narrower ("120人が / 参加する。"), and in a sentence of several lines the engine fills
/// one of them with half of the next word on every width ("題名だけでなく、本 / 文と添付ファイルも / 対象にする"). They take a line or two more where
/// only that keeps the words whole and `frame` has the height for it. A word that is longer than a line is divided once and not the ones around it.
/// `marked` remembers for each paragraph that needed line breaks on some width how badly it ended there; it gets them on every other width too.
/// `None` where nothing changes.
fn eased(paragraphs: &[RichParagraph], settled: f64, marked: &mut [Option<usize>], [width, height]: [f64; 2], look: Look, theme: &Theme) -> Result<Option<Eased>> {
    let format = text_format(Vec::new(), look);
    let mut output: Vec<Vec<RichParagraph>> = paragraphs.iter().map(|paragraph| vec![paragraph.clone()]).collect();
    let mut torn = vec![None; paragraphs.len()];
    for (at, paragraph) in paragraphs.iter().enumerate() {
        let alone = std::slice::from_ref(paragraph);
        let written = paragraph.runs.len() == 1 && !paragraph.continued && paragraphs.get(at + 1).is_none_or(|next| !next.continued);
        if !written || heads(paragraph) || matches!(paragraph.bullet, Some(Bullet::Bullet | Bullet::Numbered)) || !east_asian(&paragraph.runs[0].text) { continue; }
        let count = measure(alone, width, look, theme)?.lines;
        if !(2..=LONG).contains(&count) { continue; }
        let mut measured = advances(alone, look.size, look.bold, &format, theme)?;
        ease(&mut measured, alone);
        let (poor, worst) = (lines::poor(&measured, settled), lines::worst(&measured, settled));
        if poor > 0 || worst >= PARTICLE { marked[at] = marked[at].max(Some(poor)); }
        let poor = marked[at].unwrap_or(poor);
        // A line that ends inside a compound, or lines that end well but are one more than the sentence needs, give way to line breaks that need no more.
        let limits = if marked[at].is_some() { limits(count) } else if worst >= UNSOUND || measure(alone, settled, look, theme)?.lines > count { count..=count } else { continue };
        for limit in limits {
            let set = divided(paragraph, width, limit, look, theme)?;
            if set.lines.len() < 2 || !set.sound && set.broken >= torn[at].unwrap_or(poor) { continue; }
            let whole = std::mem::replace(&mut output[at], on_lines(paragraph, &set.lines));
            if set.lines.len() > count && f64::from(measure(&output.concat(), width, look, theme)?.measured_height) > height + 0.5 { output[at] = whole; continue; }
            torn[at] = Some(set.broken);
            if set.sound { break; }
        }
    }
    if torn.iter().all(Option::is_none) { return Ok(None); }
    let divided: Vec<RichParagraph> = output.iter().zip(&torn).filter(|(_, torn)| torn.is_some()).flat_map(|(lines, _)| lines.clone()).collect();
    let widest = f64::from(measure(&divided, width, look, theme)?.measured_width);
    Ok(Some(Eased { paragraphs: output.concat(), broken: torn.into_iter().flatten().sum(), width: widest }))
}

/// A paragraph of one run on at most `limit` lines that end where a reader pauses.
fn divided(paragraph: &RichParagraph, width: f64, limit: usize, look: Look, theme: &Theme) -> Result<Lines> {
    let (run, format) = (&paragraph.runs[0], text_format(Vec::new(), look));
    let ruler = Ruler::new(run.style.font_size.unwrap_or(look.size), run.style.bold.unwrap_or(look.bold), &format, theme);
    arrange(&run.text, width, limit, &|piece| ruler.width(piece))
}

/// The height that a finished text leaves free in its frame once `settle` has moved the ends of its lines.
pub(crate) fn free(element: &Element, theme: &Theme) -> Result<f64> {
    let mut element = element.clone();
    settle(&mut element, theme)?;
    let [_, _, inner, tall] = element.content_frame();
    let (Element::Text { text, font_size, bold, format, .. } | Element::Shape { text, font_size, bold, format, .. }) = &element else { return Ok(f64::INFINITY) };
    Ok(tall - f64::from(crate::layout::graph_rich_metrics(text, inner, 4096.0, *font_size, *bold, format, theme)?.measured_height))
}

/// How many lines of a finished text end inside a word or in front of a particle, or leave a character or two for the last one.
pub(crate) fn poor_ends(element: &Element, theme: &Theme) -> Result<usize> {
    let (Element::Text { text, font_size, bold, format, .. } | Element::Shape { text, font_size, bold, format, .. }) = element else { return Ok(0) };
    if text.trim().is_empty() { return Ok(0); }
    let paragraphs = if format.paragraphs.is_empty() { lines_of(text) } else { format.paragraphs.clone() };
    let [_, _, width, _] = element.content_frame();
    Ok(lines::poor(&advances(&paragraphs, *font_size, *bold, format, theme)?, width))
}

/// What a line end costs in front of a particle: less than half a word, more than any place where a reader pauses.
const PARTICLE: f64 = 20.0;

/// Particles, and particles in a row, that begin a word of hiragana behind a noun.
const LONGER: [&str; 24] = ["だけ", "まで", "から", "より", "など", "ほど", "しか", "ばかり", "くらい", "ぐらい", "ごと", "ずつ", "には", "では", "とは", "への", "との", "での", "にも", "でも", "とも", "について", "として", "による"];

/// Where a particle follows the noun it belongs to, or "する" the noun that it makes a verb of. No word is divided there, so such a line end
/// does not speak against a larger text size.
fn particles(text: &str) -> Vec<usize> {
    let characters: Vec<char> = text.chars().collect();
    let starts = |at: usize, word: &str| word.chars().enumerate().all(|(offset, character)| characters.get(at + offset) == Some(&character));
    let hiragana = |character: char| ('\u{3041}'..='\u{309f}').contains(&character);
    let noun = |character: char| !hiragana(character) && !character.is_whitespace() && !"、。，．・".contains(character);
    // A single kanji may be the first half of an adverb, as in "特に", and more hiragana may be the ending of a verb, as in "広がる". After two
    // kanji "して" and "した" may belong to another verb, as in "見直した", but "する" never does.
    (2..characters.len()).filter(|at| noun(characters[at - 1]) && noun(characters[at - 2]) && (characters[*at] == 'を'
        || characters[*at] == 'す' && characters.get(at + 1) == Some(&'る')
        || LONGER.iter().any(|word| starts(*at, word))
        || "がはにでとへもの".contains(characters[*at]) && characters.get(at + 1).is_none_or(|next| !hiragana(*next)))).collect()
}

/// Lets a line begin with a particle where every other place divides a word.
fn ease(measured: &mut [Paragraph], paragraphs: &[RichParagraph]) {
    for (measured, paragraph) in measured.iter_mut().zip(paragraphs) {
        let text: String = paragraph.runs.iter().map(|run| run.text.as_str()).collect();
        for at in particles(&text) { if let Some(cost) = &mut measured.places[at] { *cost = cost.min(PARTICLE); } }
    }
}

/// The characters of each paragraph with their widths, as the search for good line ends takes them.
fn advances(paragraphs: &[RichParagraph], usual: f64, heavy: bool, format: &TextFormat, theme: &Theme) -> Result<Vec<Paragraph>> {
    let format = TextFormat { paragraphs: Vec::new(), ..format.clone() };
    let mut known: HashMap<(char, u64, bool), f64> = HashMap::new();
    let mut output = Vec::with_capacity(paragraphs.len());
    for paragraph in paragraphs {
        let (mut text, mut advances, mut tallest) = (String::new(), Vec::new(), 1.0_f64);
        // What is left on a last line is judged by its length in characters, and a Latin one is about half as wide as a full-width one.
        let full = paragraph.runs.iter().flat_map(|run| run.text.chars()).any(|character| character >= '\u{2e80}');
        for run in &paragraph.runs {
            let (size, bold) = (run.style.font_size.unwrap_or(usual), run.style.bold.unwrap_or(heavy));
            let ruler = Ruler::new(size, bold, &format, theme);
            for character in run.text.chars() {
                let key = (character, size.to_bits(), bold);
                if !known.contains_key(&key) {
                    // A space at the end of a line has no width, so it is measured between two letters.
                    let advance = if character.is_whitespace() { (ruler.width(&format!("n{character}n"))? - ruler.width("nn")?).max(0.0) } else { ruler.width(&character.to_string())? };
                    known.insert(key, advance);
                }
                advances.push(known[&key]);
            }
            text.push_str(&run.text);
            tallest = tallest.max(size);
        }
        let (margin, _) = crate::rich_text::paragraph_indents(paragraph, &format, usual);
        output.push(Paragraph::new(&text, advances, if full { tallest } else { tallest / 2.0 }, f64::from(margin) / 9525.0));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich_text::{RichRun, RunStyle};

    const LOOSE: Rhythm = Rhythm { size: 20.0, pitch: 1.4, air: 1.0, enlarged: false, snug: false, visual: 1.0, tight: false, plain: false };

    fn paragraph(text: &str, bold: bool) -> RichParagraph { RichParagraph { runs: vec![RichRun { text: text.into(), style: RunStyle { bold: bold.then_some(true), ..Default::default() }, field: None }], ..Default::default() } }

    #[test]
    fn paragraphs_get_half_a_line_between_them_and_a_group_stands_apart() {
        let text = [paragraph("Before", false), paragraph("Heading", true), paragraph("First", false), paragraph("Second", false)];
        let set = spaced(text.to_vec(), &LOOSE, None);
        assert_eq!(set.iter().map(|paragraph| paragraph.space_after).collect::<Vec<_>>(), [Some(pixels(20.0)), Some(pixels(6.0)), Some(pixels(10.0)), None]);
        assert!(set.iter().all(|paragraph| paragraph.line_spacing == Some(times(1.4))));
        // A blank line is the author's own space.
        assert_eq!(spaced(vec![paragraph("One", false), paragraph("", false), paragraph("Two", false)], &LOOSE, None)[0].space_after, None);
    }

    #[test]
    fn what_the_author_set_stays() {
        let mut own = paragraph("Own", false);
        own.line_spacing = Some(times(1.0)); own.space_after = Some(pixels(2.0)); own.bullet = Some(Bullet::Bullet); own.indent = Some(0); own.bullet_color = Some("112233".into());
        let set = spaced(vec![own.clone(), paragraph("Next", false)], &LOOSE, Some("@accent1"));
        assert_eq!(set[0], own);
    }

    #[test]
    fn bullets_start_at_the_edge_and_their_text_hangs_beside_them() {
        let mut item = paragraph("Item", false);
        item.bullet = Some(Bullet::Bullet);
        let mut nested = item.clone();
        nested.level = Some(1);
        let set = spaced(vec![item, nested], &LOOSE, Some("@accent1"));
        assert_eq!((set[0].margin_left, set[0].indent, set[0].bullet_color.as_deref()), (Some(190_500), Some(-190_500), Some("@accent1")));
        // The nested bullet stands under the text of the first one.
        assert_eq!(set[1].margin_left.unwrap() + set[1].indent.unwrap(), set[0].margin_left.unwrap());
    }

    #[test]
    fn a_short_text_gets_a_frame_in_which_its_lines_end_well() {
        let (theme, look) = (Theme::default(), Look { size: 20.0, color: "@dk1", bold: false, major: false, align: TextAlign::Left, vertical: VerticalAlign::Top });
        let text = [paragraph("対応中の案件を新しい画面に移す必要がある", false)];
        // On the whole width the last line would be "必要がある" with half a word before it, or even less.
        let ends = settled(&text, [18.0 * 20.0, 0.0], look, &theme).unwrap();
        assert!((13.0 * 20.0..18.0 * 20.0).contains(&ends.width) && ends.poor == 0, "{ends:?}");
        assert_eq!(settled(&[paragraph("短い文", false)], [360.0, 0.0], look, &theme).unwrap().width, 360.0);
        let long = [paragraph(&"長い文章は折り返しの位置を気にせずに読める。".repeat(6), false)];
        assert_eq!(settled(&long, [360.0, 0.0], look, &theme).unwrap().width, 360.0);
        // A word that no width keeps whole counts, so that another text size can be tried.
        assert_eq!(settled(&[paragraph("最新版を見分けられない", false)], [200.0, 0.0], look, &theme).unwrap().poor, 2);
        // A line that only just fits is a smaller fault than a divided word, so no larger text takes its place that divides one for sure.
        let just = [paragraph("同じ内容の版が複数あり、最新がわからない", false)];
        assert_eq!([240.0, 236.0].map(|width| settled(&just, [width, 0.0], look, &theme).unwrap().poor), [1, 2]);
        // It takes no third line either, which would begin with a particle.
        assert_eq!(settled(&just, [240.0, 200.0], look, &theme).unwrap().poor, 1);
        // Eleven characters of 20 px fill 221 px so closely that another font may push the last one down.
        let list = [paragraph("三部門から十二名が参加", false), paragraph("優先度の高い五件を試行に反映", false)];
        assert_ne!(settled(&list, [221.0, 0.0], look, &theme).unwrap().poor, 0);
        assert_eq!(settled(&list, [230.0, 0.0], look, &theme).unwrap().poor, 0);
        // Two lines divide a word, and three do not.
        let text = [paragraph("古い版の資料がフォルダー内に四つずつ残る", false)];
        assert_ne!(settled(&text, [205.0, 0.0], look, &theme).unwrap().poor, 0);
        let ends = settled(&text, [205.0, 200.0], look, &theme).unwrap();
        assert!(ends.poor == 0 && ends.width < 160.0, "{ends:?}");
        // Several texts divide a word on the whole width. A frame that is not much narrower spares them that, and the last text then takes one line more.
        let four = ["問い合わせ先がわからず、担当者探しに時間を使う", "権限がなく開けない文書が全体の二割ある", "スキャンした紙の資料は、文字として検索できない", "退職者が作成した文書は、更新されないまま共有に残っている"].map(|text| paragraph(text, false));
        let [flat, tall] = [0.0, 400.0].map(|height| settled(&four, [285.0, height], look, &theme).unwrap());
        assert!(flat.poor >= 4 && tall.poor == 0 && (240.0..260.0).contains(&tall.width), "{flat:?} {tall:?}");
        // The heading above it is 200 px wide and would need a second line on that width.
        let headed = [paragraph("検索の対象になる文書", true), text[0].clone()];
        assert!(settled(&headed, [205.0, 400.0], look, &theme).unwrap().width >= 200.0);
    }

    #[test]
    fn a_word_that_is_longer_than_a_line_is_worse_than_a_short_last_line() {
        let (theme, look) = (Theme::default(), Look { size: 20.0, color: "@dk1", bold: true, major: false, align: TextAlign::Center, vertical: VerticalAlign::Top });
        let poor = |width: f64| settled(&[paragraph("Approve it", true)], [width, 0.0], look, &theme).unwrap().poor;
        assert_eq!([55.0, 95.0, 200.0].map(poor), [4, 2, 0]);
        let column = |width: f64| settled(&[paragraph("Pick departments and documents.", false)], [width, 0.0], look, &theme).unwrap().poor;
        assert_eq!([135.0, 200.0].map(column), [2, 0]);
    }

    #[test]
    fn a_sentence_gets_line_breaks_where_no_width_ends_it_well() {
        let (theme, look) = (Theme::default(), Look { size: 20.0, color: "@dk1", bold: false, major: false, align: TextAlign::Left, vertical: VerticalAlign::Top });
        let set = |text: &[RichParagraph], characters: f64, height: f64| {
            let (lines, ends) = placed(text, [characters * 20.0, height], look, &theme).unwrap();
            assert!(f64::from(measure(&lines, ends.width, look, &theme).unwrap().measured_height) <= f64::from(measure(text, characters * 20.0, look, &theme).unwrap().measured_height).max(height) + 0.5);
            lines.iter().map(|line| format!("{}{}", if line.continued { " / " } else { "|" }, line.runs.iter().map(|run| run.text.as_str()).collect::<String>())).collect::<String>()
        };
        let alone = |text: &str, characters: f64, height: f64| set(&[paragraph(text, false)], characters, height);
        // The engine divides "一か月", and on a narrower frame a line begins with "で".
        assert_eq!(alone("総務部門で一か月試す。", 6.5, 400.0), "|総務部門で / 一か月試す。");
        // A line more keeps "本文" whole, where there is room for it.
        let long = "題名だけでなく、本文と添付ファイルも対象にする";
        assert_eq!([400.0, 0.0].map(|height| alone(long, 9.5, height)), ["|題名だけでなく、 / 本文と / 添付ファイルも / 対象にする".to_owned(), format!("|{long}")]);
        // Two sentences that no single width suits, below a name that keeps its own line.
        let card = [paragraph("本文まで探せる", true), paragraph("検索にかかる時間を比べる。", false), paragraph("短い文", false)];
        assert_eq!(set(&card, 7.5, 400.0), "|本文まで探せる|検索にかかる / 時間を比べる。|短い文");
        // The larger name would end well on a narrower frame, but the sentence needs this one.
        let mut name = paragraph("本文まで探せる", true);
        name.runs[0].style.font_size = Some(24.0);
        assert_eq!(set(&[name, paragraph(long, false)], 8.2, 400.0), "|本文まで / 探せる|題名だけでなく、 / 本文と / 添付ファイルも / 対象にする");
        // The first sentence needs line breaks, and a frame for these lines is wider than the one in which the second sentence ends well.
        let two = ["検索の条件を保存しておくと、次からは一度の操作で探せるようになります。", "ご不明な点がありましたら、担当者までお気軽にお知らせください"].map(|text| paragraph(text, false));
        assert_eq!(set(&two, 15.0, 400.0), "|検索の条件を保存しておくと、 / 次からは一度の操作で / 探せるようになります。|ご不明な点がありましたら、 / 担当者までお気軽に / お知らせください");
        // Two lines have room for all of the compound, but on every width the first one would end behind "二酸化".
        assert_eq!(alone("配送ルートを見直し、二酸化炭素の排出量を下げる", 13.5, 0.0), "|配送ルートを見直し、 / 二酸化炭素の排出量を下げる");
        // "題名だけでなく、" is longer than a line here. It is divided where the script changes and not in the middle of the kana.
        assert_eq!(alone(long, 7.2, 400.0), "|題名 / だけでなく、 / 本文と / 添付ファイルも / 対象にする");
        // On some width these lines end well, and a list or a text with line breaks of its author stays as it is.
        assert_eq!(alone("対応中の案件を新しい画面に移す必要がある", 18.0, 400.0), "|対応中の案件を新しい画面に移す必要がある");
        let listed = RichParagraph { bullet: Some(Bullet::Bullet), ..paragraph(long, false) };
        assert_eq!(set(&[listed], 9.5, 400.0), format!("|{long}"));
        let own = [paragraph("題名だけでなく、本文と", false), RichParagraph { continued: true, ..paragraph("添付ファイルも対象にする", false) }];
        assert_eq!(set(&own, 9.5, 400.0), "|題名だけでなく、本文と / 添付ファイルも対象にする");
    }

    #[test]
    fn a_line_may_begin_with_a_particle_where_every_other_place_divides_a_word() {
        let places = |text: &str| particles(text).into_iter().map(|at| text.chars().skip(at).collect::<String>()).collect::<Vec<_>>();
        assert_eq!(places("異動しても見られる範囲が変わる"), ["が変わる"]);
        assert_eq!(places("最新版を見分ける"), ["を見分ける"]);
        assert_eq!(places("120人が参加する。"), ["が参加する。", "する。"]);
        assert_eq!(places("手順を見直した"), ["を見直した"]);
        assert_eq!(places("会社のツールだけを使う"), ["のツールだけを使う", "だけを使う"]);
        assert_eq!(places("担当部門への共有は来月から"), ["への共有は来月から", "は来月から", "から"]);
        // "特に" is one word, and so are "広がる" and "上がり"; nothing pauses after a sign.
        assert_eq!(places("特に影響範囲が広がる、に"), ["が広がる、に"]);
        let (theme, look) = (Theme::default(), Look { size: 20.0, color: "@dk1", bold: false, major: false, align: TextAlign::Left, vertical: VerticalAlign::Top });
        let ends = settled(&[paragraph("個人ごとの設定をやめ、異動しても見られる範囲が変わる。", false)], [13.0 * 20.0, 0.0], look, &theme).unwrap();
        assert!((11.0 * 20.0..12.0 * 20.0).contains(&ends.width) && ends.poor == 0, "{ends:?}");
    }

    #[test]
    fn a_name_gets_a_line_break_only_where_no_width_ends_its_lines_well() {
        let (theme, look) = (Theme::default(), Look { size: 26.0, color: "@dk1", bold: false, major: false, align: TextAlign::Left, vertical: VerticalAlign::Top });
        let set = |text: &str, characters: f64| broken(&RichParagraph { space_after: Some(pixels(8.0)), ..paragraph(text, true) }, characters * 26.0, look, &theme).unwrap();
        let lines = |text: &str, characters: f64| set(text, characters).map(|lines| lines.iter().map(plain).collect::<Vec<_>>().join(" / "));
        fn plain(line: &RichParagraph) -> String { line.runs.iter().map(|run| run.text.as_str()).collect() }
        // A frame may end a line in front of "だけ" at best, and leaves two characters for the last line of the second name.
        assert_eq!(lines("会社のツールだけを使う", 8.8).as_deref(), Some("会社の / ツールだけを使う"));
        assert_eq!(lines("企画のアイデア出し", 7.6).as_deref(), Some("企画の / アイデア出し"));
        // The space below the name stays that of its paragraph, and the lines behind a break have their words alone.
        let broken = set("会社のツールだけを使う", 8.8).unwrap();
        assert!(broken[0].space_after == Some(pixels(8.0)) && !broken[0].continued);
        assert_eq!(broken[1], RichParagraph { runs: broken[1].runs.clone(), continued: true, ..Default::default() });
        assert_eq!(broken[1].runs[0].style.bold, Some(true));
        // One line, lines that end well on some width, words divided at spaces, and a compound with no place for a break.
        for (text, characters) in [("会社のツールだけを使う", 12.0), ("入れる情報を確かめる", 7.0), ("Draft documents", 5.0), ("情報", 1.5)] { assert_eq!(lines(text, characters), None, "{text}"); }
    }
}
