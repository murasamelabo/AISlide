use crate::{model::{Bullet, Element, TextAlign, TextFormat, valid_color, valid_text}, Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RunStyle {
    #[serde(skip_serializing_if = "Option::is_none")] pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")] pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")] pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")] pub font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub font_family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub baseline: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub highlight: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub alternative_language: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RichRun { pub text: String, pub style: RunStyle, #[serde(skip_serializing_if = "Option::is_none")] pub field: Option<crate::fields::Field> }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum Spacing { Percent(u32), Points(u32) }

impl Spacing {
    /// The distance that goes with a text of another size. One in percent does so by itself. One in points is in hundredths of a point, up to 1584 pt. `least` is
    /// 1 for the lines of a paragraph, whose distance is never nothing, and 0 for the room around it.
    pub(crate) fn scaled(self, factor: f64, least: u32) -> Self {
        match self { Self::Points(value) => Self::Points(((f64::from(value) * factor).round() as u32).clamp(least, 158_400)), percent => percent }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabAlign { #[default] Left, Center, Right, Decimal }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabStop { pub position: i32, #[serde(default)] pub alignment: TabAlign }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RichParagraph {
    pub runs: Vec<RichRun>,
    #[serde(skip_serializing_if = "Option::is_none")] pub alignment: Option<TextAlign>,
    #[serde(skip_serializing_if = "Option::is_none")] pub bullet: Option<Bullet>,
    #[serde(skip_serializing_if = "Option::is_none")] pub bullet_character: Option<String>,
    /// Color of the bullet or number; without it, that of the text.
    #[serde(skip_serializing_if = "Option::is_none")] pub bullet_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub numbering: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub number_start: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")] pub margin_left: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub indent: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub line_spacing: Option<Spacing>,
    #[serde(skip_serializing_if = "Option::is_none")] pub space_before: Option<Spacing>,
    #[serde(skip_serializing_if = "Option::is_none")] pub space_after: Option<Spacing>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub tabs: Vec<TabStop>,
    /// Whether this line goes on in the paragraph before it, behind a line break (`a:br`). Such a line has its runs alone: its alignment, its
    /// margin and its spacing are those of the paragraph (`shown`), it has no bullet, and the numbers of a list go on behind it.
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub continued: bool,
}

pub const NUMBERING: &[&str] = &["arabicPeriod", "arabicParenR", "arabicParenBoth", "arabicPlain", "alphaLcPeriod", "alphaUcPeriod", "alphaLcParenR", "alphaUcParenR", "romanLcPeriod", "romanUcPeriod"];

impl RunStyle {
    pub fn validate(&self) -> Result<()> {
        if self.font_size.is_some_and(|size| !size.is_finite() || !(1.0..=400.0).contains(&size)) { return Err(Error::Invalid("rich font size must be finite and in 1..400px".into())); }
        if let Some(color) = &self.color { valid_color(color)?; }
        if let Some(color) = &self.highlight { if color != "none" { valid_color(color)?; } }
        if let Some(family) = &self.font_family {
            valid_text(family, 100)?;
            if family.trim().is_empty() || family.chars().any(char::is_control) || (family.starts_with('@') && !["@major", "@minor"].contains(&family.as_str())) { return Err(Error::Invalid("invalid rich font family".into())); }
        }
        if self.baseline.is_some_and(|value| !(-100000..=100000).contains(&value)) { return Err(Error::Invalid("baseline must be in -100000..100000".into())); }
        for language in [&self.language, &self.alternative_language].into_iter().flatten() {
            if language.is_empty() || language.len() > 64 || !language.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') { return Err(Error::Invalid("invalid rich text language".into())); }
        }
        Ok(())
    }

    pub(crate) fn overlay(&mut self, style: &Self) {
        macro_rules! merge { ($($field:ident),*) => { $(if style.$field.is_some() { self.$field = style.$field.clone(); })* }; }
        merge!(bold, italic, underline, font_size, color, font_family, baseline, highlight, language, alternative_language);
    }

    pub(crate) fn frame(size: f64, color: &str, bold: bool, format: &TextFormat) -> Self {
        Self { bold: Some(bold), italic: Some(format.italic), underline: Some(format.underline), font_size: Some(size), color: Some(color.into()), font_family: Some(format.font_family.clone().unwrap_or_else(|| "@minor".into())), baseline: None, highlight: None, language: Some("ja-JP".into()), alternative_language: None }
    }

    /// Drops what a run repeats from its frame.
    pub(crate) fn drop_frame_style(&mut self, frame: &Self) {
        macro_rules! drop_equal { ($($field:ident),*) => { $(if self.$field == frame.$field { self.$field = None; })* }; }
        drop_equal!(bold, italic, underline, font_size, color, font_family);
    }

    pub(crate) fn same_frame_style(&self, other: &Self) -> bool {
        self.bold == other.bold && self.italic == other.italic && self.underline == other.underline
            && self.font_size == other.font_size && self.color == other.color && self.font_family == other.font_family
    }
}

pub fn plain_text(paragraphs: &[RichParagraph]) -> String {
    paragraphs.iter().map(|paragraph| paragraph.runs.iter().map(|run| run.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// Whether paragraphs say no more than their words do: a run for each line, without a style and in Japanese, which is the language of a text
/// without paragraphs in the file. An empty line has no language.
pub(crate) fn bare(paragraphs: &[RichParagraph]) -> bool {
    let japanese = RunStyle { language: Some("ja-JP".into()), ..Default::default() };
    paragraphs.iter().all(|paragraph| match paragraph.runs.as_slice() {
        [run] => run.field.is_none() && RichParagraph { runs: Vec::new(), ..paragraph.clone() } == RichParagraph::default()
            && (run.style == japanese || RunStyle { language: run.style.language.clone().filter(|_| !run.text.is_empty()), ..run.style.clone() } == RunStyle::default()),
        _ => false,
    })
}

/// Scales the size of a text frame. A frame says 120 px at most. Where every word has a size of its own, such as a numeral as high as its
/// frame, the size of the frame shows nowhere, and stops at what a frame can say.
pub(crate) fn scale_frame(size: &mut f64, paragraphs: &[RichParagraph], factor: f64) {
    *size *= factor;
    let sized = !paragraphs.is_empty() && paragraphs.iter().all(|paragraph| !paragraph.runs.is_empty() && paragraph.runs.iter().all(|run| run.style.font_size.is_some()));
    if sized { *size = size.clamp(8.0, 120.0); }
}

/// Scales the size of a run, which stops at the largest one that a run can have.
pub(crate) fn scale_run(size: &mut f64, factor: f64) { *size = (*size * factor).min(400.0); }

/// Scales what a paragraph measures beside its words: its margin, its indent, its tabs and its exact distances.
pub(crate) fn scale_measures(paragraph: &mut RichParagraph, factor: f64) {
    scale_indents(paragraph, factor);
    scale_distances(paragraph, factor);
}

/// Scales the margin, the indent and the tabs of a paragraph.
pub(crate) fn scale_indents(paragraph: &mut RichParagraph, factor: f64) {
    let tabs = paragraph.tabs.iter_mut().map(|tab| &mut tab.position);
    for value in [&mut paragraph.margin_left, &mut paragraph.indent].into_iter().flatten().chain(tabs) { *value = (f64::from(*value) * factor).round() as i32; }
}

/// Scales the exact distances of a paragraph.
pub(crate) fn scale_distances(paragraph: &mut RichParagraph, factor: f64) {
    for (spacing, least) in [(&mut paragraph.line_spacing, 1), (&mut paragraph.space_before, 0), (&mut paragraph.space_after, 0)] {
        if let Some(spacing) = spacing { *spacing = spacing.scaled(factor, least); }
    }
}

/// The factor for the indents of a text that was scaled by `scaled` and may have been raised to a least size after that: from `before` it came to `after`.
/// They get no smaller than the text does, and a text that is raised beyond its old size does not widen them.
pub(crate) fn indent_factor(before: f64, after: f64, scaled: f64) -> f64 { scaled.max((after / before).min(1.0)) }

/// What a line spacing of 100% is in PowerPoint, as a multiple of the text size, whatever the typeface is.
pub(crate) const SINGLE: f64 = 1.2;

/// The distance of the lines of a text of the model that states none, in 1/1000 percent of the text size.
const OPEN_EM: f64 = 115_000.0;

/// That distance as a line spacing, in 1/1000 percent of a single line. Files say it for every such text, and it stands for exactly `OPEN_EM`.
pub(crate) const OPEN_PERCENT: u32 = 95_833;
pub(crate) const OPEN: Spacing = Spacing::Percent(OPEN_PERCENT);

/// The line spacing of a text in a file for which nobody states one, neither its paragraph nor its parents.
pub(crate) const UNSTATED: Spacing = Spacing::Percent(100_000);

/// The line spacing in 1/1000 percent that sets lines `multiple` text sizes apart. It is rounded down, so that lines never need more height than
/// that, and 1.15 is `OPEN_PERCENT`.
pub(crate) fn em_percent(multiple: f64) -> u32 { (multiple / SINGLE * 100_000.0 + 1e-6) as u32 }

/// The height of one line of text of `size`: a percentage counts in single lines (`SINGLE`), and a text that states nothing has the spacing
/// `OPEN`. No line is lower than its text, before `reduction`: what a spacing in percent loses in a text that PowerPoint shrank to fit its frame
/// (`autofit`). The layout, the drawing of lines and the estimates use this. The area of a highlight (`render`) and the reserve for the texts of a
/// graph (`graphs::LINE_RESERVE`) have factors of their own; Studio has the same rule in `design.ts`.
pub(crate) fn line_height(size: f64, spacing: Option<Spacing>, reduction: f64) -> f64 {
    match spacing.unwrap_or(OPEN) {
        Spacing::Percent(value) => {
            let line = if value == OPEN_PERCENT { size * OPEN_EM / 100_000.0 } else { size * SINGLE * value as f64 / 100_000.0 };
            line.max(size) - size * SINGLE * reduction
        }
        Spacing::Points(value) => (value as f64 / 75.0).max(size),
    }
}

/// The height of one line of text of `size` that states no spacing. With a number of lines in place of the size it is their height in text sizes.
pub(crate) fn open_line(size: f64) -> f64 { size * line_height(1.0, None, 0.0) }

/// The largest size of a paragraph and the height of its lines (`line_height`).
pub(crate) fn paragraph_metrics(styles: &[RunStyle], fallback: f64, spacing: Option<Spacing>, reduction: f64) -> (f64, f64) {
    let maximum = styles.iter().filter_map(|style| style.font_size).reduce(f64::max).unwrap_or(fallback);
    (maximum, line_height(maximum, spacing, reduction))
}

std::thread_local! { static EARLIER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// While one of these lives, this thread measures texts as the first reading does (`reading`): a number has the room of a bullet and a level none.
/// A file that is opened in it, and what such a document compares with its file, needs those measures.
pub(crate) struct Earlier(bool);

impl Earlier {
    pub(crate) fn begin() -> Self { Self::set(true) }

    /// Within the first reading a file is also read as in the second one (`native::read_as`).
    pub(crate) fn set(earlier: bool) -> Self { Self(EARLIER.with(|value| value.replace(earlier))) }
}

impl Drop for Earlier { fn drop(&mut self) { EARLIER.with(|earlier| earlier.set(self.0)); } }

pub(crate) fn earlier() -> bool { EARLIER.with(std::cell::Cell::get) }

/// The left margin and the indent of a paragraph in EMU, as it states them. By default each level starts one and a half font sizes further
/// in, a bullet has a room as wide as the font size, and a number one and a half times as wide, as in PowerPoint: "10." and "(1)" fit.
pub(crate) fn paragraph_indents(paragraph: &RichParagraph, format: &TextFormat, size: f64) -> (i32, i32) {
    let emu = |steps: f64| (size * steps * 9525.0).round() as i32;
    if earlier() {
        let (margin, indent) = if paragraph.bullet.unwrap_or(format.bullet) == Bullet::None { (0, 0) } else { (emu(1.0), emu(-0.7)) };
        return (paragraph.margin_left.unwrap_or(margin), paragraph.indent.unwrap_or(indent));
    }
    let (room, indent) = match paragraph.bullet.unwrap_or(format.bullet) { Bullet::None => (0.0, 0.0), Bullet::Bullet => (1.0, -0.7), Bullet::Numbered => (1.5, -1.5) };
    let margin = paragraph.margin_left.unwrap_or_else(|| emu(room + 1.5 * f64::from(paragraph.level.unwrap_or(0))));
    // A margin that leaves less room than that keeps the bullet inside the text area.
    (margin, paragraph.indent.unwrap_or_else(|| emu(indent).max(-margin)))
}

/// The number of a list item in the characters of its numbering: digits, letters (a to z, then aa, ab) or Roman numerals.
fn ordinal(number: u32, numbering: &str) -> String {
    let mut label = String::new();
    if numbering.starts_with("alpha") {
        let mut rest = number;
        while rest > 0 {
            label.insert(0, char::from(b'A' + ((rest - 1) % 26) as u8));
            rest = (rest - 1) / 26;
        }
    } else if numbering.starts_with("roman") {
        let mut rest = number.min(3999);
        for (amount, letters) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
            while rest >= amount { label.push_str(letters); rest -= amount; }
        }
    } else { return number.to_string(); }
    if numbering.contains("Lc") { label.to_lowercase() } else { label }
}

/// The bullet or the number in front of each paragraph. As in PowerPoint, an empty paragraph shows none and is not counted, and a number
/// goes on from the one before it on its level that is numbered in the same way: paragraphs of deeper levels may stand in between, any
/// other paragraph starts the list again. A line behind a line break has none and belongs to its paragraph.
pub(crate) fn markers(paragraphs: &[RichParagraph], format: &TextFormat) -> Vec<Option<String>> {
    // The list that is open on each level: how it is numbered, where it starts and its last number.
    let mut lists: Vec<Option<(&str, u32, u32)>> = Vec::new();
    paragraphs.iter().enumerate().map(|(index, paragraph)| {
        if paragraph.continued { return None; }
        let bullet = paragraph.bullet.unwrap_or(format.bullet);
        let empty = std::iter::once(paragraph).chain(paragraphs[index + 1..].iter().take_while(|line| line.continued)).flat_map(|line| &line.runs).all(|run| run.text.is_empty());
        if empty && bullet == Bullet::Numbered { return None; }
        let level = usize::from(paragraph.level.unwrap_or(0));
        lists.resize(level + 1, None);
        if bullet != Bullet::Numbered { lists[level] = None; }
        if empty || bullet == Bullet::None { return None; }
        if bullet == Bullet::Bullet { return Some(paragraph.bullet_character.clone().unwrap_or_else(|| "\u{2022}".into())); }
        let numbering = paragraph.numbering.as_deref().unwrap_or("arabicPeriod");
        let start = paragraph.number_start.unwrap_or(1);
        let number = lists[level].filter(|list| (list.0, list.1) == (numbering, start)).map_or(start, |list| list.2 + 1);
        lists[level] = Some((numbering, start, number));
        let number = ordinal(number, numbering);
        Some(match numbering {
            "arabicPlain" => number,
            "arabicParenBoth" => format!("({number})"),
            _ if numbering.ends_with("ParenR") => format!("{number})"),
            _ => format!("{number}."),
        })
    }).collect()
}

pub fn validate_paragraphs(paragraphs: &[RichParagraph]) -> Result<()> {
    validate_paragraphs_with_limit(paragraphs, 4000)
}

pub(crate) fn validate_paragraphs_with_limit(paragraphs: &[RichParagraph], limit: usize) -> Result<()> {
    if paragraphs.len() > 256 || paragraphs.iter().map(|paragraph| paragraph.runs.len()).sum::<usize>() > 4096 { return Err(Error::Limit("rich text exceeds 256 paragraphs or 4096 runs".into())); }
    let mut count = paragraphs.len().saturating_sub(1);
    let mut field_ids = std::collections::BTreeSet::new();
    if paragraphs.first().is_some_and(|paragraph| paragraph.continued) { return Err(Error::Invalid("the first line of a text has no paragraph before it to go on with (continued)".into())); }
    for paragraph in paragraphs {
        if paragraph.level.is_some_and(|level| level > 8) || paragraph.margin_left.is_some_and(|value| !(0..=51_206_400).contains(&value)) || paragraph.indent.is_some_and(|value| !(-51_206_400..=51_206_400).contains(&value)) { return Err(Error::Invalid("invalid rich paragraph indentation".into())); }
        if paragraph.number_start.is_some_and(|value| !(1..=32767).contains(&value)) || paragraph.numbering.as_ref().is_some_and(|value| !NUMBERING.contains(&value.as_str())) { return Err(Error::Invalid("invalid rich paragraph numbering".into())); }
        if (paragraph.number_start.is_some() || paragraph.numbering.is_some()) && paragraph.bullet != Some(Bullet::Numbered) { return Err(Error::Invalid("numbering requires a numbered paragraph".into())); }
        if let Some(character) = &paragraph.bullet_character { valid_text(character, 1)?; if paragraph.bullet != Some(Bullet::Bullet) || character.chars().count() != 1 || character.chars().any(char::is_control) { return Err(Error::Invalid("invalid bullet character".into())); } }
        if let Some(color) = &paragraph.bullet_color { valid_color(color)?; }
        for spacing in [paragraph.line_spacing, paragraph.space_before, paragraph.space_after].into_iter().flatten() {
            if match spacing { Spacing::Percent(value) => value > 1_000_000, Spacing::Points(value) => value > 158400 } { return Err(Error::Invalid("rich paragraph spacing out of range".into())); }
        }
        if matches!(paragraph.line_spacing, Some(Spacing::Percent(0) | Spacing::Points(0))) { return Err(Error::Invalid("line spacing must be positive".into())); }
        if paragraph.tabs.len() > 32 || paragraph.tabs.iter().any(|tab| !(0..=51_206_400).contains(&tab.position)) || paragraph.tabs.windows(2).any(|pair| pair[0].position >= pair[1].position) { return Err(Error::Invalid("tab positions must be bounded and strictly increasing".into())); }
        for run in &paragraph.runs {
            if let Some(field) = &run.field { field.validate()?; if !field_ids.insert(crate::fields::parse_id(&field.id)?) { return Err(Error::Invalid("duplicate field UUID in text body".into())); } }
            valid_text(&run.text, limit)?;
            if run.text.contains(['\n', '\r']) { return Err(Error::Invalid("rich runs cannot contain paragraph separators".into())); }
            count += run.text.chars().count(); run.style.validate()?;
        }
    }
    if count > limit { return Err(Error::Limit(format!("rich text exceeds {limit} Unicode scalars"))); }
    Ok(())
}

/// Refuses lines behind a line break where only whole paragraphs can be written.
pub(crate) fn validate_unbroken(paragraphs: &[RichParagraph], place: &str) -> Result<()> {
    if paragraphs.iter().any(|paragraph| paragraph.continued) { return Err(Error::Unsupported(format!("{place} have no lines behind a line break (continued); give each line a paragraph of its own"))); }
    Ok(())
}

pub(crate) fn deserialize_paragraphs<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<RichParagraph>, D::Error> {
    let paragraphs = Vec::<RichParagraph>::deserialize(deserializer)?;
    validate_paragraphs(&paragraphs).map_err(serde::de::Error::custom)?;
    Ok(paragraphs)
}

pub fn validate_element(element: &Element) -> Result<()> {
    if let Element::Text { text, format, .. } | Element::Shape { text, format, .. } = element {
        validate_paragraphs(&format.paragraphs)?;
        if let Some(fit) = &format.autofit { fit.validate()?; }
        if !format.paragraphs.is_empty() {
            let expected = plain_text(&format.paragraphs);
            if expected != *text {
                let preview: String = expected.chars().take(160).collect();
                let suffix = if expected.chars().count() > 160 { " (truncated)" } else { "" };
                return Err(Error::Invalid(format!("plain text must equal rich paragraph run texts joined with newline (\\n) between paragraphs; expected text {preview:?}{suffix}. Use set_rich_text to derive text from paragraphs")));
            }
        }
    }
    Ok(())
}

fn editable(element: &mut Element) -> Result<(&mut String, &mut TextFormat)> {
    match element {
        Element::Text { text, format, .. } | Element::Shape { text, format, .. } => Ok((text, format)),
        _ => Err(Error::Unsupported("rich text requires a text box or shape".into())),
    }
}

/// The paragraphs of a text as the model has them.
pub(crate) fn paragraphs(text: &str, format: &TextFormat) -> Vec<RichParagraph> {
    if !format.paragraphs.is_empty() { return format.paragraphs.clone(); }
    text.split('\n').map(|line| RichParagraph { runs: vec![RichRun { text: line.into(), style: RunStyle::default(), field: None }], ..Default::default() }).collect()
}

/// The paragraphs of a text as they show. A line behind a line break has the values of its paragraph, but no space before it and no indent of
/// its own, and the space after the paragraph stands after its last line.
pub(crate) fn shown(text: &str, format: &TextFormat) -> Vec<RichParagraph> {
    let mut lines = paragraphs(text, format);
    for index in 1..lines.len() {
        if !lines[index].continued { continue; }
        let runs = std::mem::take(&mut lines[index].runs);
        let above = RichParagraph { runs: Vec::new(), ..lines[index - 1].clone() };
        let none = |spacing: Option<Spacing>| matches!(spacing, Some(Spacing::Percent(0) | Spacing::Points(0)));
        let space_after = if none(above.space_after) { lines[index].space_after } else { above.space_after };
        lines[index] = RichParagraph { runs, continued: true, indent: Some(0), space_before: Some(Spacing::Points(0)), space_after, ..above };
        lines[index - 1].space_after = Some(Spacing::Points(0));
    }
    lines
}

/// The line with which the paragraph of a line begins.
pub(crate) fn head(paragraphs: &[RichParagraph], index: usize) -> usize { (0..=index).rev().find(|index| !paragraphs[*index].continued).unwrap_or(0) }

/// The level of each line, from 0. A line behind a line break is on that of its paragraph.
pub(crate) fn levels(paragraphs: &[RichParagraph]) -> Vec<usize> {
    let mut level = 0;
    paragraphs.iter().map(|paragraph| { if !paragraph.continued { level = usize::from(paragraph.level.unwrap_or(0)).min(8); } level }).collect()
}

pub(crate) fn append(runs: &mut Vec<RichRun>, text: String, style: RunStyle) {
    if text.is_empty() { return; }
    if let Some(last) = runs.last_mut().filter(|last| last.field.is_none() && last.style == style) { last.text.push_str(&text); }
    else { runs.push(RichRun { text, style, field: None }); }
}

pub fn apply_range(mut element: Element, start: usize, end: usize, style: RunStyle) -> Result<Element> {
    validate_element(&element)?; style.validate()?;
    let (text, format) = editable(&mut element)?;
    if start > end || end > text.chars().count() { return Err(Error::Invalid("invalid Unicode scalar range".into())); }
    if start == end || style == RunStyle::default() { return Ok(element); }
    let mut result = paragraphs(text, format); let mut offset = 0;
    for paragraph in &mut result {
        let length: usize = paragraph.runs.iter().map(|run| run.text.chars().count()).sum();
        // A paragraph outside of the range stays as it is, with runs that only the file tells apart.
        if end <= offset || start >= offset + length { offset += length + 1; continue; }
        let mut runs = Vec::new();
        for run in &paragraph.runs {
            let chars: Vec<_> = run.text.chars().collect();
            let left = start.saturating_sub(offset).min(chars.len());
            let right = end.saturating_sub(offset).min(chars.len());
            if run.field.is_some() {
                if right > left && (left != 0 || right != chars.len()) { return Err(Error::Unsupported("style ranges cannot split a dynamic field".into())); }
                let mut preserved = run.clone();
                if right > left { preserved.style.overlay(&style); }
                runs.push(preserved); offset += chars.len(); continue;
            }
            append(&mut runs, chars[..left].iter().collect(), run.style.clone());
            if right > left { let mut merged = run.style.clone(); merged.overlay(&style); append(&mut runs, chars[left..right].iter().collect(), merged); }
            append(&mut runs, chars[right.max(left)..].iter().collect(), run.style.clone());
            offset += chars.len();
        }
        if !runs.is_empty() { paragraph.runs = runs; }
        offset += 1;
    }
    format.paragraphs = result; format.inherit_layout = false;
    validate_element(&element)?;
    Ok(element)
}

pub fn replace_paragraphs(mut element: Element, mut paragraphs: Vec<RichParagraph>) -> Result<Element> {
    validate_element(&element)?;
    validate_paragraphs(&paragraphs)?;
    let had_fields = crate::fields::has_fields(&element);
    let (text, format) = editable(&mut element)?;
    if format.paragraphs == paragraphs && *text == plain_text(&paragraphs) { return Ok(element); }
    if had_fields || paragraphs.iter().flat_map(|paragraph| &paragraph.runs).any(|run| run.field.is_some()) {
        return Err(Error::Unsupported("text with dynamic fields cannot be replaced; use refresh_fields or set_design_field for the fields".into()));
    }
    preserve_alternative_languages(&format.paragraphs, &mut paragraphs)?;
    *text = plain_text(&paragraphs);
    format.paragraphs = paragraphs;
    format.inherit_layout = false;
    validate_element(&element)?;
    Ok(element)
}

fn unique_alternative_language<'a>(mut values: impl Iterator<Item=Option<&'a str>>) -> Option<Option<&'a str>> {
    let first = values.next()?;
    values.all(|value|match (first,value) {
        (Some(first),Some(value))=>first.eq_ignore_ascii_case(value),
        (None,None)=>true,
        _=>false,
    }).then_some(first)
}

pub(crate) fn preserve_alternative_languages(previous: &[RichParagraph], paragraphs: &mut [RichParagraph]) -> Result<()> {
    for (index, paragraph) in paragraphs.iter_mut().enumerate() {
        let Some(previous) = previous.get(index) else { continue; };
        if paragraph == previous { continue; }
        if paragraph.runs.iter().all(|run| run.style.alternative_language.is_some()) { continue; }
        if let Some(language) = unique_alternative_language(previous.runs.iter().map(|run|run.style.alternative_language.as_deref())) {
            if let Some(language) = language {
                for run in &mut paragraph.runs { if run.style.alternative_language.is_none() { run.style.alternative_language = Some(language.into()); } }
            }
            continue;
        }
        if previous.runs.iter().any(|run|run.style.alternative_language.is_some()) {
            for run in &mut paragraph.runs {
                if run.style.alternative_language.is_some() { continue; }
                let alternative = run.style.language.as_deref().and_then(|language| unique_alternative_language(previous.runs.iter()
                    .filter(|old|old.style.language.as_deref().is_some_and(|old|old.eq_ignore_ascii_case(language)))
                    .map(|old|old.style.alternative_language.as_deref())));
                if let Some(alternative) = alternative {
                    run.style.alternative_language = alternative.map(str::to_owned);
                    continue;
                }
                let pairs: std::collections::BTreeSet<_> = previous.runs.iter().map(|old|(old.style.language.as_deref(),old.style.alternative_language.as_deref())).collect();
                let mut detail = pairs.iter().take(8).map(|(language,alternative)|format!("({}, {})",language.unwrap_or("<none>"),alternative.unwrap_or("<none>"))).collect::<Vec<_>>().join(", ");
                if pairs.len() > 8 { detail.push_str(&format!(", ... ({} more pairs)",pairs.len()-8)); }
                return Err(Error::Unsupported(format!("mixed native alternative languages require explicit alternative_language or a uniquely mapped language on replacement runs; previous (lang, altLang): {detail}")));
            }
            continue;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct StyleInheritanceWarning {
    pub paragraph_index: usize,
    pub start: usize,
    pub end: usize,
    pub inherited_style: RunStyle,
    pub message: String,
}

fn summarize_run_style(style: &RunStyle) -> String {
    let mut parts = Vec::new();
    if let Some(bold) = style.bold { parts.push(format!("bold={bold}")); }
    if let Some(italic) = style.italic { parts.push(format!("italic={italic}")); }
    if let Some(underline) = style.underline { parts.push(format!("underline={underline}")); }
    if let Some(color) = &style.color { parts.push(format!("color={color}")); }
    if let Some(size) = style.font_size { parts.push(format!("font_size={size}")); }
    if let Some(family) = &style.font_family { parts.push(format!("font_family={family}")); }
    if parts.is_empty() { "default".into() } else { parts.join(", ") }
}

/// Deterministic LCS pairing between the `old` and `new` pieces of a text.
/// Returns matched index pairs `(old_idx, new_idx)` in ascending order.
fn lcs_pairs(old: &[(String, RunStyle)], new: &[String]) -> Option<Vec<(usize, usize)>> {
    let (m, n) = (old.len(), new.len());
    if m == 0 || n == 0 { return Some(Vec::new()); }
    if m.saturating_mul(n) > 250_000 { return None; }
    let cols = n + 1;
    let mut dp = vec![0u32; (m + 1) * cols];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i * cols + j] = if old[i].0 == new[j] {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }
    let mut pairs = Vec::with_capacity(dp[0] as usize);
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if old[i].0 == new[j] {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    Some(pairs)
}

fn uniform_style<T>(slice: &[(T, RunStyle)]) -> Option<&RunStyle> {
    let first = &slice.first()?.1;
    slice.iter().all(|(_, style)| style == first).then_some(first)
}

fn digit(character: char) -> bool { character.is_ascii_digit() || ('０'..='９').contains(&character) }

/// The pieces of a text that an edit replaces as a whole. A number is one, with the marks between its digits, and so is every other character. Digits that
/// two numbers have in common do not say which look the new number gets.
fn pieces(text: &str) -> Vec<String> {
    let mut letters = text.chars().peekable();
    let (mut pieces, mut number) = (Vec::<String>::new(), false);
    while let Some(letter) = letters.next() {
        let goes_on = number && (digit(letter) || ".,．，".contains(letter) && letters.peek().copied().is_some_and(digit));
        match pieces.last_mut().filter(|_| goes_on) { Some(piece) => piece.push(letter), None => { number = digit(letter); pieces.push(letter.into()); } }
    }
    pieces
}

/// Longest text that is taken for a figure, which is what the value of a metric may have.
const FIGURE: usize = 40;

/// The looks of the number and of the words of a figure such as "約 120 億円", whose words are smaller than its number. `size` is that of the text.
fn figure(paragraph: &RichParagraph, size: f64) -> Option<[RunStyle; 2]> {
    let line: String = paragraph.runs.iter().map(|run| run.text.as_str()).collect();
    if line.chars().count() > FIGURE { return None; }
    let mut letters = paragraph.runs.iter().flat_map(|run| run.text.chars().map(move |letter| (letter, &run.style)));
    let mut looks: [Option<&RunStyle>; 2] = [None; 2];
    for (part, words) in crate::composition_cards::counted(&line) {
        for (letter, style) in letters.by_ref().take(part.chars().count()) {
            if !letter.is_whitespace() && *looks[usize::from(words)].get_or_insert(style) != style { return None; }
        }
    }
    let [number, words] = [looks[0]?, looks[1]?];
    let of = |style: &RunStyle| style.font_size.unwrap_or(size);
    (of(words) < of(number)).then(|| [number.clone(), words.clone()])
}

fn replace_paragraph_line(paragraph: &RichParagraph, paragraph_index: usize, replacement: &str, size: f64, warnings: &mut Vec<StyleInheritanceWarning>) -> RichParagraph {
    let mut out = paragraph.clone();
    let old_line: String = paragraph.runs.iter().map(|run| run.text.as_str()).collect();
    if old_line == replacement && !out.runs.is_empty() { return out; }
    let fallback = paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_default();
    if replacement.is_empty() {
        out.runs = vec![RichRun { text: String::new(), style: fallback, field: None }];
        return out;
    }
    // Whatever comes into a figure, and wherever: a number looks like its number and words like its words, told apart as composing does it.
    if let Some([number, words]) = figure(paragraph, size).filter(|_| replacement.chars().count() <= FIGURE) {
        out.runs = crate::composition_cards::counted(replacement).into_iter().map(|(text, small)| RichRun { text, style: if small { words.clone() } else { number.clone() }, field: None }).collect();
        return out;
    }
    let styles: Vec<&RunStyle> = paragraph.runs.iter().flat_map(|run| run.text.chars().map(|_| &run.style)).collect();
    let styled = |pieces: Vec<String>| {
        let mut at = 0;
        pieces.into_iter().map(|piece| {
            let own = &styles[at..at + piece.chars().count()];
            at += own.len();
            own.iter().all(|style| *style == own[0]).then(|| (piece, own[0].clone()))
        }).collect::<Option<Vec<(String, RunStyle)>>>()
    };
    // A number in several looks is somebody's own doing. It is compared by its digits.
    let letters = |text: &str| text.chars().map(String::from).collect::<Vec<_>>();
    let (before, after) = match styled(pieces(&old_line)) { Some(before) => (before, pieces(replacement)), None => (styled(letters(&old_line)).unwrap_or_default(), letters(replacement)) };
    let prefix = before.iter().zip(&after).take_while(|((left, _), right)| left == *right).count();
    let suffix = before[prefix..].iter().rev().zip(after[prefix..].iter().rev()).take_while(|((left, _), right)| left == *right).count();
    let old_mid = &before[prefix..before.len() - suffix];
    let new_mid = &after[prefix..after.len() - suffix];
    out.runs.clear();
    for (piece, style) in &before[..prefix] { append(&mut out.runs, piece.clone(), style.clone()); }

    let mut emit_segment = |out_runs: &mut Vec<RichRun>, o_start: usize, o_end: usize, n_start: usize, n_end: usize, last_style: Option<&RunStyle>, next_style: Option<&RunStyle>, diff_truncated: bool| {
        if n_start >= n_end { return; }
        let old_del = &old_mid[o_start..o_end];
        if uniform_style(old_del).is_none() {
            // A number gets the look of the number that it replaces, and words that of the words.
            let of = |number: bool| uniform_style(&old_del.iter().filter(|(piece, _)| piece.starts_with(digit) == number).cloned().collect::<Vec<_>>()).cloned();
            if let (Some(number), Some(words)) = (of(true), of(false)) {
                for piece in &new_mid[n_start..n_end] { append(out_runs, piece.clone(), if piece.starts_with(digit) { number.clone() } else { words.clone() }); }
                return;
            }
        }
        let text: String = new_mid[n_start..n_end].concat();
        let (chosen, ambiguous) = if old_del.is_empty() {
            let style = last_style.or(next_style).cloned().unwrap_or_else(|| fallback.clone());
            (style, false)
        } else if let Some(single) = uniform_style(old_del) {
            (single.clone(), false)
        } else {
            let style = last_style.cloned().unwrap_or_else(|| old_del[0].1.clone());
            (style, true)
        };
        if ambiguous || (diff_truncated && !old_del.is_empty() && uniform_style(old_del).is_none()) {
            let [abs_start, abs_end] = [n_start, n_end].map(|end| after[..prefix + end].iter().map(|piece| piece.chars().count()).sum::<usize>());
            warnings.push(StyleInheritanceWarning {
                paragraph_index,
                start: abs_start,
                end: abs_end,
                inherited_style: chosen.clone(),
                message: format!(
                    "Paragraph {} characters [{}..{}) replaced text spanning multiple run styles; inherited style ({}) — use update_paragraphs for exact run boundaries",
                    paragraph_index, abs_start, abs_end, summarize_run_style(&chosen)
                ),
            });
        }
        append(out_runs, text, chosen);
    };

    if !new_mid.is_empty() {
        let mut last_style = prefix.checked_sub(1).and_then(|i| before.get(i)).map(|(_, s)| s.clone());
        let suffix_style = (suffix > 0).then(|| before[before.len() - suffix].1.clone());
        if let Some(pairs) = lcs_pairs(old_mid, new_mid) {
            let (mut o_cur, mut n_cur) = (0usize, 0usize);
            for (oi, ni) in pairs {
                emit_segment(&mut out.runs, o_cur, oi, n_cur, ni, last_style.as_ref(), Some(&old_mid[oi].1), false);
                append(&mut out.runs, old_mid[oi].0.clone(), old_mid[oi].1.clone());
                last_style = Some(old_mid[oi].1.clone());
                o_cur = oi + 1;
                n_cur = ni + 1;
            }
            emit_segment(&mut out.runs, o_cur, old_mid.len(), n_cur, new_mid.len(), last_style.as_ref(), suffix_style.as_ref(), false);
        } else {
            emit_segment(&mut out.runs, 0, old_mid.len(), 0, new_mid.len(), last_style.as_ref(), suffix_style.as_ref(), true);
        }
    }
    for (piece, style) in &before[before.len() - suffix..] { append(&mut out.runs, piece.clone(), style.clone()); }
    out
}

pub fn replace_text_content(element: Element, replacement: String) -> Result<Element> {
    Ok(replace_text_content_with_warnings(element, replacement)?.0)
}

pub fn replace_text_content_with_warnings(mut element: Element, replacement: String) -> Result<(Element, Vec<StyleInheritanceWarning>)> {
    validate_element(&element)?; valid_text(&replacement, 4000)?;
    if crate::fields::has_fields(&element) { return Ok((crate::fields::replace_body(element, replacement)?, Vec::new())); }
    let size = if let Element::Text { font_size, .. } | Element::Shape { font_size, .. } = &element { *font_size } else { 0.0 };
    let (text, format) = editable(&mut element)?;
    if *text == replacement { return Ok((element, Vec::new())); }
    if format.paragraphs.is_empty() { *text = replacement; return Ok((element, Vec::new())); }
    if replacement.contains('\r') { return Err(Error::Invalid("rich text uses LF paragraph separators".into())); }
    let mut warnings = Vec::new();
    let lines: Vec<_> = replacement.split('\n').collect();
    if lines.len() == format.paragraphs.len() {
        format.paragraphs = format.paragraphs.iter().enumerate().zip(&lines)
            .map(|((idx, paragraph), line)| replace_paragraph_line(paragraph, idx, line, size, &mut warnings))
            .collect();
        *text = replacement;
        validate_element(&element)?;
        return Ok((element, warnings));
    }
    let before: Vec<_> = text.chars().collect(); let after: Vec<_> = replacement.chars().collect();
    let prefix = before.iter().zip(&after).take_while(|(left, right)| left == right).count();
    let suffix = before[prefix..].iter().rev().zip(after[prefix..].iter().rev()).take_while(|(left, right)| left == right).count();
    let mut tokens = Vec::new();
    for (index, paragraph) in format.paragraphs.iter().enumerate() {
        let empty = paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_default();
        if index > 0 { tokens.push(('\n', empty, index)); }
        for run in &paragraph.runs { for character in run.text.chars() { tokens.push((character, run.style.clone(), index)); } }
    }
    let start_paragraph = before[..prefix].iter().filter(|character| **character == '\n').count();
    let end_paragraph = before[..before.len() - suffix].iter().filter(|character| **character == '\n').count();
    let replaced_non_nl: Vec<(char, RunStyle)> = tokens[prefix..tokens.len() - suffix].iter().filter(|t| t.0 != '\n').map(|t| (t.0, t.1.clone())).collect();
    let first_inherited = prefix.checked_sub(1).and_then(|index| tokens.get(index)).filter(|token| token.0 != '\n')
        .or_else(|| tokens.get(prefix).filter(|token| token.0 != '\n' && token.2 == start_paragraph));
    let (first_style, multi_ambiguous) = if let Some(single) = uniform_style(&replaced_non_nl) {
        (single.clone(), false)
    } else {
        let style = first_inherited.map(|token| token.1.clone())
            .unwrap_or_else(|| format.paragraphs[start_paragraph].runs.first().map(|run| run.style.clone()).unwrap_or_default());
        (style, !replaced_non_nl.is_empty())
    };
    let middle = &after[prefix..after.len() - suffix];
    if multi_ambiguous && !middle.is_empty() {
        warnings.push(StyleInheritanceWarning {
            paragraph_index: start_paragraph,
            start: prefix,
            end: after.len() - suffix,
            inherited_style: first_style.clone(),
            message: format!(
                "Replaced text [{}..{}) spanned multiple run styles across paragraph change; inherited style ({}) — use update_paragraphs for exact run boundaries",
                prefix, after.len() - suffix, summarize_run_style(&first_style)
            ),
        });
    }
    let segments: Vec<&[char]> = middle.split(|character| *character == '\n').collect();
    let suffix_head = (suffix > 0).then(|| tokens.get(tokens.len() - suffix)).flatten().filter(|token| token.0 != '\n');
    let mut inserted = Vec::with_capacity(middle.len());
    for (offset, segment) in segments.iter().enumerate() {
        let (source, style) = if offset == 0 {
            (start_paragraph, first_style.clone())
        } else if offset + 1 == segments.len() && suffix_head.is_some() {
            let head = suffix_head.unwrap();
            (head.2, head.1.clone())
        } else {
            let source = (start_paragraph + offset).min(end_paragraph);
            let style = if source == start_paragraph { first_style.clone() } else { format.paragraphs[source].runs.first().map(|run| run.style.clone()).unwrap_or_default() };
            (source, style)
        };
        if offset > 0 { inserted.push(('\n', style.clone(), source)); }
        for character in *segment { inserted.push((*character, style.clone(), source)); }
    }
    let combined: Vec<_> = tokens[..prefix].iter().cloned().chain(inserted).chain(tokens[tokens.len() - suffix..].iter().cloned()).collect();
    let first_index = match combined.first() {
        Some((ch, _, source)) if *ch != '\n' => *source,
        Some(_) if prefix > 0 || !middle.is_empty() => 0,
        Some((_, _, next_source)) => next_source.saturating_sub(1),
        None => start_paragraph,
    };
    // A line that was split off, and one that lost the line before it, is a paragraph of its own.
    let single = |index: usize| RichParagraph { continued: false, runs: format.paragraphs[index].runs.clone(), ..format.paragraphs[head(&format.paragraphs, index)].clone() };
    let kept = |index: usize| index < prefix || index >= combined.len() - suffix;
    let mut paragraph = single(first_index);
    let mut empty_style = paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_else(|| first_style.clone()); paragraph.runs.clear();
    let mut result = Vec::new();
    for (index, (character, style, source)) in combined.iter().enumerate() {
        if *character == '\n' {
            if paragraph.runs.is_empty() { paragraph.runs.push(RichRun { text: String::new(), style: empty_style.clone(), field: None }); }
            result.push(paragraph);
            let next_source = combined.get(index + 1).filter(|token| token.0 != '\n').map(|token| token.2).unwrap_or(*source);
            paragraph = if format.paragraphs[next_source].continued && kept(index) && *source == next_source { format.paragraphs[next_source].clone() } else { single(next_source) }; empty_style = paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_else(|| style.clone()); paragraph.runs.clear();
        } else { append(&mut paragraph.runs, character.to_string(), style.clone()); }
    }
    if paragraph.runs.is_empty() { paragraph.runs.push(RichRun { text: String::new(), style: empty_style, field: None }); }
    result.push(paragraph); format.paragraphs = result; *text = replacement;
    validate_element(&element)?;
    Ok((element, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_height_counts_percent_in_single_lines() {
        for size in [8.0, 12.5, 24.0, 33.3, 120.0] {
            assert_eq!(line_height(size, None, 0.0), line_height(size, Some(OPEN), 0.0), "{size}: an open spacing");
            assert_eq!(line_height(size, None, 0.0), size * 115_000.0 / 100_000.0, "{size}: exactly 1.15 times the text size");
            assert!((line_height(size, Some(Spacing::Percent(200_000)), 0.0) - size * SINGLE * 2.0).abs() < 1e-9, "{size}: two single lines");
        }
        for (percent, height) in [(100_000, 28.8), (115_000, 33.12), (90_000, 25.92), (130_000, 37.44)] {
            assert!((line_height(24.0, Some(Spacing::Percent(percent)), 0.0) - height).abs() < 1e-9, "{percent}");
        }
        assert_eq!(line_height(24.0, Some(Spacing::Percent(80_000)), 0.0), 24.0, "no line is lower than its text");
    }

    /// Composing thinks in text sizes. What it states never gives its lines more height than it asked for, which would cost a frame a pixel or a line.
    #[test]
    fn a_distance_in_text_sizes_is_stated_in_single_lines() {
        assert_eq!(Spacing::Percent(em_percent(1.15)), OPEN);
        for (multiple, percent) in [(1.0, 83_333), (1.15, 95_833), (1.2, 100_000), (1.25, 104_166), (1.3, 108_333), (1.35, 112_500), (1.4, 116_666)] {
            assert_eq!(em_percent(multiple), percent, "{multiple}");
            for size in [12.0, 20.0, 24.0, 48.0, 120.0] {
                let height = line_height(size, Some(Spacing::Percent(percent)), 0.0);
                assert!(height <= size * multiple + 1e-9 && size * multiple - height < 0.01, "{multiple} at {size}: {height}");
            }
        }
    }

    #[test]
    fn line_height_takes_points_as_they_are_and_a_reduction_from_percent_only() {
        assert_eq!(line_height(24.0, Some(Spacing::Points(3000)), 0.0), 40.0);
        assert_eq!(line_height(24.0, Some(Spacing::Points(3000)), 0.2), 40.0, "an exact spacing loses nothing");
        assert_eq!(line_height(24.0, Some(Spacing::Points(750)), 0.0), 24.0, "no line is lower than its text");
        assert!((line_height(24.0, Some(Spacing::Percent(150_000)), 0.25) - 36.0).abs() < 1e-9);
        assert!((line_height(24.0, Some(Spacing::Percent(100_000)), 0.25) - 21.6).abs() < 1e-9);
        assert!((line_height(24.0, Some(Spacing::Percent(80_000)), 0.25) - 16.8).abs() < 1e-9, "the reduction comes after the least height");
    }

    /// A place that estimates a line and the layout that measures it must not differ by a rounding.
    #[test]
    fn an_open_line_is_as_high_as_the_layout_sets_it() {
        for size in 8..=400 {
            let size = f64::from(size);
            assert_eq!(open_line(size) as f32, paragraph_metrics(&[], size, None, 0.0).1 as f32, "{size}");
            assert_eq!(open_line(size).ceil(), line_height(size, None, 0.0).ceil(), "{size}");
        }
        assert_eq!(open_line(1.0), 1.15);
        let measured = crate::layout::text_height("One", 400.0, 24.0, false, &TextFormat::default(), &crate::design::Theme::default()).unwrap();
        assert_eq!(measured as f32, open_line(24.0) as f32, "plain text is laid out like that");
        assert_eq!(paragraph_metrics(&[RunStyle { font_size: Some(30.0), ..Default::default() }, RunStyle::default()], 16.0, None, 0.0), (30.0, line_height(30.0, None, 0.0)), "the largest run decides");
    }

    /// Studio and the playback of interactive parts cannot ask the core for the height of a line.
    #[test]
    fn studio_and_the_playback_have_the_line_height_of_the_core() {
        let studio = include_str!("../../../apps/studio/src/design.ts");
        for own in [format!("const SINGLE_LINE = {SINGLE}, OPEN_SPACING = {OPEN_PERCENT}"), format!("export const OPEN_LINE = {}", open_line(1.0))] { assert!(studio.lines().any(|line| line == own), "apps/studio/src/design.ts: {own}"); }
        let playback = include_str!("../../../apps/office-content/runtime.css");
        let rules: Vec<_> = playback.split(".aislide-interactive__text {").skip(1).filter_map(|rule| rule.split('}').next()).collect();
        assert!(rules.iter().any(|rule| rule.contains(&format!("line-height: {};", open_line(1.0)))), "apps/office-content/runtime.css: {rules:?}");
    }
}