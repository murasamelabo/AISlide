//! The style that a text of an opened presentation takes from its parents (issue 168).
//!
//! A text in a PowerPoint file states only what differs from its parents. What it leaves open comes from the first place that states it:
//! the run, the paragraph, the list style of the shape, the placeholder of the layout, the placeholder of the master, the text styles of
//! the master (`p:titleStyle`, `p:bodyStyle` or `p:otherStyle`) and the default text style of the presentation. Each of these holds nine
//! levels, and a paragraph takes the values of its own level.
//!
//! `native::text_format` reads a text with its layout alone. That is all of it in a file that AISlide wrote, where the text or its layout
//! states every value, and such a text stays as it reads it, value for value. This module reads the other texts.
//!
//! In the model an open value of a paragraph or a run (`None`) means the value of the frame of its text. The frame holds one style, and
//! the parents hold nine, so a value is left open only where the frame gives what the text inherits, and is written out where it does
//! not (`settle`). The model then shows a text as PowerPoint does, and the writer (`native_text`) keeps what a text inherits out of the
//! file by comparing with the parents again.

use crate::{design::ColorMap, document::ImportedOrigin, model::{Bullet, Deck, Element, Placeholder, PlaceholderKind, Slide, TextAlign, TextFormat, TextPadding, VerticalAlign, element_list}, native::{A, P, child}, native_color::Palette, package::Package, shape_style::{Look as ShapeLook, Looks, Outside}, rich_text::{RichParagraph, RichRun, RunStyle, Spacing, TabAlign, TabStop, OPEN, UNSTATED}, Error, Result};
use roxmltree::Node;
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, BTreeSet}, rc::Rc};

mod edits;
pub(crate) use edits::{complete_edits, set_otherwise};

/// The insets of a text that nobody states, in EMU: left, right, top and bottom (ECMA-376 part 1, 21.1.2.1.1). In the first reading there are none.
pub(crate) const INSETS: [i64; 4] = [91_440, 91_440, 45_720, 45_720];

/// The levels of a list style, `a:lvl1pPr` to `a:lvl9pPr`. The model has as many.
const LEVELS: usize = 9;
/// The largest margin and indent of a paragraph in EMU, in the file and in the model.
const MARGIN: i64 = 51_206_400;
/// The size of a text that nobody gives one: 18 pt in pixels.
const DEFAULT_SIZE: f64 = 24.0;
const DOT: &str = "\u{2022}";

/// The size, the color, the weight and the format of a text element.
pub(crate) type Style = (f64, String, bool, TextFormat);

/// A text style that the model does not have. The text is drawn without it, or with the nearest one, and the file keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Loss { PictureBullet, SymbolBullet, BulletColor, BulletSize, Numbering, Alignment, Direction, Capitals, LetterSpacing, Strikethrough, Underline, Color, Fill, Outline, Effects, Size, Link, Symbols, Objects, Vertical, Turned, Columns, Unwrapped, Centered, Upright, Edges }

const LOSSES: [(Loss, &str); 26] = [
    (Loss::PictureBullet, "picture bullets"), (Loss::SymbolBullet, "bullets of a symbol font"), (Loss::BulletColor, "adjusted bullet colors"), (Loss::BulletSize, "bullet sizes"),
    (Loss::Numbering, "numbering styles"), (Loss::Alignment, "distributed alignment"), (Loss::Direction, "right-to-left paragraphs"), (Loss::Capitals, "capitals"),
    (Loss::LetterSpacing, "letter spacing"), (Loss::Strikethrough, "strikethrough"), (Loss::Underline, "underline styles"), (Loss::Color, "adjusted and system colors"),
    (Loss::Fill, "text without a plain fill"), (Loss::Outline, "text outlines"), (Loss::Effects, "text effects"), (Loss::Size, "sizes above 300 pt"),
    (Loss::Link, "links of single words, to slides or to files"), (Loss::Symbols, "characters of a symbol font"), (Loss::Objects, "equations and other objects among the words"),
    // These are styles of the whole text (`Body::lost`).
    (Loss::Vertical, "vertical text"), (Loss::Turned, "text turned in its shape"), (Loss::Columns, "text columns"), (Loss::Unwrapped, "text that does not wrap"),
    (Loss::Centered, "text blocks centered in their shape"), (Loss::Upright, "text that stays upright in a turned shape"), (Loss::Edges, "the space above the first and below the last paragraph"),
];

impl Loss { pub(crate) fn name(self) -> &'static str { LOSSES.iter().find(|(loss, _)| *loss == self).map_or("", |(_, name)| name) } }

/// For each `Loss`, whether a place states that style (`true`), states the plain one instead (`false`), or says nothing.
type Lost = [Option<bool>; LOSSES.len()];

fn note(lost: &mut Lost, loss: Loss, value: bool) { lost[loss as usize] = Some(value); }

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Marker { None, Character(String), Number { numbering: String, start: u32 } }

impl Marker {
    pub(crate) fn kind(&self) -> Bullet { match self { Marker::None => Bullet::None, Marker::Character(_) => Bullet::Bullet, Marker::Number { .. } => Bullet::Numbered } }
}

/// What one place says about the characters.
#[derive(Clone, Debug, Default)]
pub(crate) struct Characters { pub style: RunStyle, lost: Lost }

impl Characters {
    /// This place where it says something, and `parent` where it does not. The language is a property of the text, not of its style.
    pub(crate) fn or(mut self, parent: &Self) -> Self {
        macro_rules! fill { ($($field:ident),*) => { $(if self.style.$field.is_none() { self.style.$field = parent.style.$field.clone(); })* }; }
        fill!(bold, italic, underline, font_size, color, font_family, baseline, highlight);
        for (own, parent) in self.lost.iter_mut().zip(&parent.lost) { *own = own.or(*parent); }
        self
    }

    /// These characters after an edit that turned the style `was` into `now`.
    pub(crate) fn changed(mut self, was: &RunStyle, now: &RunStyle) -> Self {
        macro_rules! change { ($($field:ident),*) => { $(if was.$field != now.$field { self.style.$field = now.$field.clone(); })* }; }
        change!(bold, italic, underline, font_size, color, font_family);
        self
    }

    /// The style with every value that shows. A baseline of zero is none.
    pub(crate) fn complete(&self) -> RunStyle {
        let style = &self.style;
        RunStyle {
            bold: style.bold.or(Some(false)), italic: style.italic.or(Some(false)), underline: style.underline.or(Some(false)), font_size: style.font_size.or(Some(DEFAULT_SIZE)),
            color: style.color.clone().or_else(|| Some(text_color())), font_family: style.font_family.clone().or_else(|| Some("@minor".into())),
            baseline: style.baseline.filter(|value| *value != 0), highlight: style.highlight.clone(), language: style.language.clone(), alternative_language: style.alternative_language.clone(),
        }
    }
}

fn text_color() -> String { format!("@{}", crate::design::color_slot("tx1")) }

/// What one place says about a paragraph of one level and its characters.
#[derive(Clone, Debug, Default)]
pub(crate) struct Level {
    pub alignment: Option<TextAlign>,
    marker: Option<Marker>,
    /// The font of the bullet, empty where the bullet follows the text.
    marker_font: Option<String>,
    /// The color of the bullet, empty where the bullet follows the text.
    marker_color: Option<String>,
    /// The size of the bullet in hundredths of a point, zero where it goes by the size of the text.
    marker_size: Option<i64>,
    pub margin: Option<i32>,
    pub indent: Option<i32>,
    pub line: Option<Spacing>,
    pub before: Option<Spacing>,
    pub after: Option<Spacing>,
    pub tabs: Option<Vec<TabStop>>,
    pub run: Characters,
    lost: Lost,
}

impl Level {
    pub(crate) fn or(mut self, parent: &Self) -> Self {
        macro_rules! fill { ($($field:ident),*) => { $(if self.$field.is_none() { self.$field = parent.$field.clone(); })* }; }
        fill!(alignment, marker, marker_font, marker_color, marker_size, margin, indent, line, before, after, tabs);
        self.run = std::mem::take(&mut self.run).or(&parent.run);
        for (own, parent) in self.lost.iter_mut().zip(&parent.lost) { *own = own.or(*parent); }
        self
    }

    /// This level after an edit of its list style that turned the look `was` into `now`.
    pub(crate) fn changed(mut self, was: &Look, now: &Look) -> Self {
        if was.alignment != now.alignment { self.alignment = Some(now.alignment); }
        if was.marker != now.marker { self.marker = Some(now.marker.clone()); self.marker_font = Some(String::new()); }
        if was.marker_color != now.marker_color { self.marker_color = Some(now.marker_color.clone().unwrap_or_default()); }
        if was.margin != now.margin { self.margin = Some(now.margin); }
        if was.indent != now.indent { self.indent = Some(now.indent); }
        self.run = std::mem::take(&mut self.run).changed(&was.run, &now.run);
        self
    }

    pub(crate) fn states_marker(&self) -> bool { self.marker.is_some() }

    pub(crate) fn states_marker_color(&self) -> bool { self.marker_color.is_some() }

    /// The bullet as it is drawn. A symbol font has its own characters, which are drawn with a similar one that other fonts have, or as
    /// a dot.
    pub(crate) fn drawn_marker(&self) -> Marker {
        match (&self.marker, self.symbol_font()) {
            (None, _) => Marker::None,
            (Some(Marker::Character(character)), Some(font)) => Marker::Character(symbol(font, character).unwrap_or(DOT).into()),
            (Some(marker), _) => marker.clone(),
        }
    }

    pub(crate) fn symbol_font(&self) -> Option<&str> { self.marker_font.as_deref().filter(|font| of_symbols(font)) }

    /// How a paragraph looks that states nothing against this level. Where nobody states a line spacing, PowerPoint sets single lines.
    pub(crate) fn look(&self) -> Look {
        let shown = |spacing: Option<Spacing>| spacing.filter(|spacing| !matches!(spacing, Spacing::Percent(0) | Spacing::Points(0)));
        Look { alignment: self.alignment.unwrap_or_default(), marker: self.drawn_marker(), marker_color: self.marker_color.clone().filter(|color| !color.is_empty()), margin: self.margin.unwrap_or(0), indent: self.indent.unwrap_or(0), line: self.line.or(Some(UNSTATED)), before: shown(self.before), after: shown(self.after), tabs: self.tabs.clone().unwrap_or_default(), run: self.run.complete() }
    }
}

/// How a paragraph looks: every value that shows, for its bullet and for characters that state nothing themselves. `line` is `None` only for a
/// paragraph of the model that leaves its line spacing open; spacing around the paragraph is `None` where there is none, and `marker_color`
/// where a bullet has the color of its text. A level says the color of a bullet even where it has none: a paragraph that has one takes it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look { pub alignment: TextAlign, pub marker: Marker, pub marker_color: Option<String>, pub margin: i32, pub indent: i32, pub line: Option<Spacing>, pub before: Option<Spacing>, pub after: Option<Spacing>, pub tabs: Vec<TabStop>, pub run: RunStyle }

impl Look {
    /// This look on a page of another size: what is measured in it has grown by `factor` there, as in the texts (`canvas::resize`). A size
    /// stays within those that a run can have.
    fn scaled(mut self, factor: f64) -> Self {
        let measure = |value: i32| (f64::from(value) * factor).round() as i32;
        let spacing = |spacing: Option<Spacing>, least: u32| spacing.map(|spacing| spacing.scaled(factor, least));
        (self.margin, self.indent) = (measure(self.margin), measure(self.indent));
        (self.line, self.before, self.after) = (spacing(self.line, 1), spacing(self.before, 0), spacing(self.after, 0));
        for tab in &mut self.tabs { tab.position = measure(tab.position); }
        self.run.font_size = self.run.font_size.map(|size| (size * factor).clamp(8.0, 400.0));
        self
    }
}

/// A run with every value that shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run { pub text: String, pub style: RunStyle, pub field: Option<crate::fields::Field> }

/// A paragraph with every value that shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Paragraph { pub level: u8, pub look: Look, pub runs: Vec<Run>, pub continued: bool }

/// The one style of a text element, which its open paragraphs and runs take.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Frame { pub run: RunStyle, pub alignment: TextAlign, pub bullet: Bullet }

impl Frame {
    pub(crate) fn new(size: f64, color: &str, bold: bool, format: &TextFormat) -> Self {
        Self { run: RunStyle { language: None, ..RunStyle::frame(size, color, bold, format) }, alignment: format.alignment, bullet: format.bullet }
    }

    pub(crate) fn of(element: &Element) -> Option<(&str, Self, &TextFormat)> {
        match element {
            Element::Text { text, font_size, color, bold, format, .. } | Element::Shape { text, font_size, color, bold, format, .. } => Some((text, Self::new(*font_size, color, *bold, format), format)),
            _ => None,
        }
    }

    /// The frame of a text whose paragraphs all look like this.
    pub(crate) fn from(look: &Look) -> Self {
        let run = RunStyle { baseline: None, highlight: None, language: None, alternative_language: None, font_size: look.run.font_size.map(frame_size), ..look.run.clone() };
        Self { run, alignment: look.alignment, bullet: look.marker.kind() }
    }

    fn size(&self) -> f64 { self.run.font_size.unwrap_or(DEFAULT_SIZE) }

    /// This frame with the size that a file has for it.
    pub(crate) fn written(mut self) -> Self { self.run.font_size = self.run.font_size.map(file_size); self }
}

/// A size as a file has it, in hundredths of a point. On a page of another size a text of the deck is as large as the page makes it, and what its parents give it
/// is as large as its file says.
fn file_size(size: f64) -> f64 { (size * 75.0).round() / 75.0 }

fn same_size(one: Option<f64>, other: Option<f64>) -> bool { one.map(file_size) == other.map(file_size) }

/// Whether two margins or indents are one. The way over a page of another size rounds them, in the deck otherwise than in its file.
pub(crate) fn same_length(one: i32, other: i32) -> bool { one.abs_diff(other) <= 2 }

/// `same_length` for the distances between lines and paragraphs.
pub(crate) fn same_spacing(one: Option<Spacing>, other: Option<Spacing>) -> bool {
    match (one, other) { (Some(Spacing::Points(one)), Some(Spacing::Points(other))) => one.abs_diff(other) <= 1, _ => one == other }
}

/// The margin and the indent of a paragraph of the model: those that it states, and what the model gives a paragraph of its kind and level.
fn indents(paragraph: &RichParagraph, frame: &Frame) -> (i32, i32) {
    crate::rich_text::paragraph_indents(paragraph, &TextFormat { bullet: frame.bullet, ..Default::default() }, frame.size())
}

/// How a paragraph of a level looks that states nothing else against the frame of its text.
pub(crate) fn open_look(frame: &Frame, level: u8) -> Look { look(&RichParagraph { level: (level > 0).then_some(level), ..Default::default() }, frame) }

/// How a paragraph of the model looks, with characters that state nothing.
fn look(paragraph: &RichParagraph, frame: &Frame) -> Look {
    let shown = |spacing: Option<Spacing>| spacing.filter(|spacing| !matches!(spacing, Spacing::Percent(0) | Spacing::Points(0)));
    let bullet = paragraph.bullet.unwrap_or(frame.bullet);
    let (margin, indent) = indents(paragraph, frame);
    Look {
        alignment: paragraph.alignment.unwrap_or(frame.alignment),
        marker: match bullet {
            Bullet::None => Marker::None,
            Bullet::Bullet => Marker::Character(paragraph.bullet_character.clone().unwrap_or_else(|| DOT.into())),
            Bullet::Numbered => Marker::Number { numbering: paragraph.numbering.clone().unwrap_or_else(|| "arabicPeriod".into()), start: paragraph.number_start.unwrap_or(1) },
        },
        marker_color: paragraph.bullet_color.clone().filter(|_| bullet != Bullet::None),
        margin, indent, line: paragraph.line_spacing, before: shown(paragraph.space_before), after: shown(paragraph.space_after),
        tabs: paragraph.tabs.clone(), run: frame.run.clone(),
    }
}

/// The paragraphs of a text of the model with every value that shows, and with the sizes that a file has for them.
pub(crate) fn expand(text: &str, frame: &Frame, format: &TextFormat) -> Vec<Paragraph> {
    let frame = &frame.clone().written();
    crate::rich_text::shown(text, format).into_iter().map(|paragraph| {
        let runs = paragraph.runs.iter().map(|run| {
            let mut style = frame.run.clone();
            style.overlay(&run.style);
            style.font_size = style.font_size.map(file_size);
            style.baseline = style.baseline.filter(|value| *value != 0);
            style.highlight = style.highlight.filter(|value| value != "none");
            Run { text: run.text.clone(), style, field: run.field.clone() }
        }).collect();
        Paragraph { level: paragraph.level.unwrap_or(0).min(LEVELS as u8 - 1), look: look(&paragraph, frame), runs, continued: paragraph.continued }
    }).collect()
}

/// Gives the open values of a paragraph what its text inherits, where the frame would give another value: the frame has one style, and
/// the levels of the parents have their own. A value that the frame does not take from the first level was set for the whole text, and
/// stays open. A paragraph that was read from a file stays as it is, and so does one that has been through here before.
pub(crate) fn settle(paragraph: &mut RichParagraph, frame: &Frame, levels: &[Look]) {
    let first = &levels[0];
    let level = &levels[usize::from(paragraph.level.unwrap_or(0)).min(LEVELS - 1)];
    if paragraph.alignment.is_none() && frame.alignment == first.alignment && level.alignment != frame.alignment { paragraph.alignment = Some(level.alignment); }
    let kind = paragraph.bullet.unwrap_or(if frame.bullet == first.marker.kind() { level.marker.kind() } else { frame.bullet });
    if kind != frame.bullet { paragraph.bullet = Some(kind); }
    // A bullet of another kind than the inherited one brings the indents that the model gives it.
    if kind == level.marker.kind() {
        match &level.marker {
            Marker::Character(character) if paragraph.bullet_character.is_none() && character != DOT => { paragraph.bullet = Some(kind); paragraph.bullet_character = Some(character.clone()); }
            Marker::Number { numbering, start } => {
                if paragraph.numbering.is_none() && numbering != "arabicPeriod" { paragraph.bullet = Some(kind); paragraph.numbering = Some(numbering.clone()); }
                if paragraph.number_start.is_none() && *start != 1 { paragraph.bullet = Some(kind); paragraph.number_start = Some(*start); }
            }
            _ => {}
        }
        if paragraph.margin_left.is_none() && level.margin != indents(paragraph, frame).0 { paragraph.margin_left = Some(level.margin); }
        if paragraph.indent.is_none() && level.indent != indents(paragraph, frame).1 { paragraph.indent = Some(level.indent); }
    }
    if paragraph.bullet_color.is_none() && kind != Bullet::None { paragraph.bullet_color = level.marker_color.clone(); }
    // An open line spacing is drawn as `OPEN`.
    if paragraph.line_spacing.is_none() { paragraph.line_spacing = level.line.filter(|line| *line != OPEN); }
    if paragraph.space_before.is_none() { paragraph.space_before = level.before; }
    if paragraph.space_after.is_none() { paragraph.space_after = level.after; }
    if paragraph.tabs.is_empty() { paragraph.tabs = level.tabs.clone(); }
    for run in &mut paragraph.runs { settle_run(&mut run.style, frame, &first.run, &level.run); }
}

/// `settle` for all paragraphs of a text. A line behind a line break has its runs alone.
pub(crate) fn settle_all(paragraphs: &mut [RichParagraph], frame: &Frame, levels: &[Look]) {
    for (paragraph, level) in crate::rich_text::levels(paragraphs).into_iter().enumerate() {
        let paragraph = &mut paragraphs[paragraph];
        if paragraph.continued { for run in &mut paragraph.runs { settle_run(&mut run.style, frame, &levels[0].run, &levels[level].run); } } else { settle(paragraph, frame, levels); }
    }
}

fn settle_run(style: &mut RunStyle, frame: &Frame, first: &RunStyle, level: &RunStyle) {
    macro_rules! fill { ($($field:ident),*) => { $(if style.$field.is_none() && frame.run.$field == first.$field && level.$field != frame.run.$field { style.$field = level.$field.clone(); })* }; }
    fill!(bold, italic, underline, color, font_family);
    if style.font_size.is_none() && same_size(frame.run.font_size, first.font_size.map(frame_size)) && !same_size(level.font_size, frame.run.font_size) { style.font_size = level.font_size; }
}

/// A frame holds 8 to 120 px. A run holds more, so its text keeps the size that it has.
fn frame_size(size: f64) -> f64 { size.clamp(8.0, 120.0) }

fn flag(node: Node<'_, '_>, name: &str) -> Option<bool> { match node.attribute(name)? { "1" | "true" => Some(true), "0" | "false" => Some(false), _ => None } }
fn integer(node: Node<'_, '_>, name: &str) -> Option<i64> { node.attribute(name)?.trim().parse().ok() }

/// A percentage in thousandths, which newer files may write with a sign ("90%").
pub(crate) fn percentage(node: Node<'_, '_>, name: &str) -> Option<i64> {
    let value = node.attribute(name)?.trim();
    match value.strip_suffix('%') {
        Some(value) => value.trim().parse::<f64>().ok().filter(|value| value.is_finite()).map(|value| (value * 1000.0).round() as i64),
        None => value.parse().ok(),
    }
}

fn spacing(node: Node<'_, '_>, name: &str) -> Option<Spacing> {
    let node = child(node, A, name)?;
    if let Some(value) = child(node, A, "spcPct").and_then(|node| percentage(node, "val")) { return Some(Spacing::Percent(value.clamp(0, 1_000_000) as u32)); }
    child(node, A, "spcPts").and_then(|node| integer(node, "val")).map(|value| Spacing::Points(value.clamp(0, 158_400) as u32))
}

/// The color of a solid fill or a gradient stop as the model names it, and whether the file adjusts it or states it in a way that the
/// model does not read.
fn color(node: Node<'_, '_>) -> Option<(String, bool)> {
    if let Some(paint) = crate::native_color::read(node) { return Some((paint.value(), !paint.exact || paint.alpha < 1.0)); }
    let entry = node.children().find(|node| node.is_element() && node.tag_name().namespace() == Some(A))?;
    let adjusted = entry.children().any(|node| node.is_element() && !(node.has_tag_name((A, "alpha")) && percentage(node, "val") == Some(100_000)));
    let value = match entry.tag_name().name() {
        "srgbClr" => entry.attribute("val").map(str::to_owned),
        "sysClr" => entry.attribute("lastClr").map(str::to_owned),
        "schemeClr" => entry.attribute("val").map(|slot| format!("@{}", crate::design::color_slot(slot))),
        _ => None,
    }.filter(|value| crate::model::valid_color(value).is_ok());
    Some(match value { Some(value) => (value, adjusted), None => (text_color(), true) })
}

/// The font of the model for a typeface. The theme fonts for East Asian and complex scripts belong to the same pair of fonts there.
fn family(typeface: &str) -> Option<String> {
    let value = match typeface { "+mj-lt" | "+mj-ea" | "+mj-cs" => "@major", "+mn-lt" | "+mn-ea" | "+mn-cs" => "@minor", value => value };
    let style = RunStyle { font_family: Some(value.into()), ..Default::default() };
    style.validate().is_ok().then_some(value.into())
}

/// What `a:rPr`, `a:defRPr` or `a:endParaRPr` states. A value that cannot be read counts as not stated.
pub(crate) fn characters(node: Node<'_, '_>) -> Characters {
    let mut result = Characters::default();
    let (style, lost) = (&mut result.style, &mut result.lost);
    style.bold = flag(node, "b"); style.italic = flag(node, "i");
    if let Some(value) = node.attribute("u") { style.underline = Some(value != "none"); note(lost, Loss::Underline, !matches!(value, "none" | "sng")); }
    if let Some(value) = integer(node, "sz").filter(|value| *value > 0) { style.font_size = Some(value.clamp(75, 30_000) as f64 / 75.0); note(lost, Loss::Size, value > 30_000); }
    style.baseline = percentage(node, "baseline").map(|value| value.clamp(-100_000, 100_000) as i32);
    for (name, target) in [("lang", &mut style.language), ("altLang", &mut style.alternative_language)] {
        *target = node.attribute(name).filter(|value| RunStyle { language: Some((*value).into()), ..Default::default() }.validate().is_ok()).map(str::to_owned);
    }
    if let Some(value) = node.attribute("cap") { note(lost, Loss::Capitals, value != "none"); }
    // Less than a tenth of a point does not show. Some programs write it for every text.
    if let Some(value) = integer(node, "spc") { note(lost, Loss::LetterSpacing, value.abs() >= 10); }
    if let Some(value) = node.attribute("strike") { note(lost, Loss::Strikethrough, value != "noStrike"); }
    for part in node.children().filter(|node| node.is_element() && node.tag_name().namespace() == Some(A)) {
        match part.tag_name().name() {
            "solidFill" => if let Some((value, adjusted)) = color(part) { style.color = Some(value); note(lost, Loss::Color, adjusted); note(lost, Loss::Fill, false); },
            "gradFill" => {
                if let Some((value, _)) = child(part, A, "gsLst").and_then(|node| child(node, A, "gs")).and_then(color) { style.color = Some(value); note(lost, Loss::Color, false); }
                note(lost, Loss::Fill, true);
            }
            "noFill" | "blipFill" | "pattFill" | "grpFill" => note(lost, Loss::Fill, true),
            "highlight" => style.highlight = color(part).map(|(value, _)| value),
            "ln" => note(lost, Loss::Outline, part.children().any(|node| node.is_element() && ["solidFill", "gradFill", "pattFill"].contains(&node.tag_name().name()))),
            "effectLst" | "effectDag" => note(lost, Loss::Effects, part.children().any(|node| node.is_element())),
            "latin" => style.font_family = part.attribute("typeface").and_then(family),
            "hlinkClick" => note(lost, Loss::Link, true),
            _ => {}
        }
    }
    result
}

/// What the style of a shape gives its text (`p:style/a:fontRef`): a color, and one of the two fonts of the theme. The first reading does not
/// know it.
fn referenced(shape: Node<'_, '_>) -> Option<Characters> {
    Palette::scoped()?;
    let node = child(shape, P, "style").and_then(|style| child(style, A, "fontRef"))?;
    let mut result = Characters::default();
    result.style.font_family = match node.attribute("idx") { Some("major") => Some("@major".into()), Some("minor") => Some("@minor".into()), _ => None };
    if let Some((value, adjusted)) = color(node) { result.style.color = Some(value); note(&mut result.lost, Loss::Color, adjusted); }
    Some(result)
}

/// Whether a run states a size and a font that a presentation can have. A text that states others is not read at all: `native` leaves it out of
/// the deck and in the file. A font without a name is none.
fn valid(run: Node<'_, '_>) -> bool {
    let Some(node) = child(run, A, "rPr") else { return true };
    integer(node, "sz").is_none_or(|size| (100..=400_000).contains(&size)) && child(node, A, "latin").and_then(|node| node.attribute("typeface")).is_none_or(|typeface| typeface.is_empty() || family(typeface).is_some())
}

/// What `a:pPr` or a level of a list style states, with the default run properties that stand in it.
pub(crate) fn level(node: Node<'_, '_>) -> Level {
    let mut result = Level::default();
    if let Some(value) = node.attribute("algn") {
        result.alignment = match value { "l" => Some(TextAlign::Left), "ctr" => Some(TextAlign::Center), "r" => Some(TextAlign::Right), "just" | "justLow" | "dist" | "thaiDist" => Some(TextAlign::Justify), _ => None };
        note(&mut result.lost, Loss::Alignment, matches!(value, "dist" | "thaiDist"));
    }
    result.margin = integer(node, "marL").map(|value| value.clamp(0, MARGIN) as i32);
    result.indent = integer(node, "indent").map(|value| value.clamp(-MARGIN, MARGIN) as i32);
    if let Some(value) = flag(node, "rtl") { note(&mut result.lost, Loss::Direction, value); }
    result.line = spacing(node, "lnSpc").filter(|value| !matches!(value, Spacing::Percent(0) | Spacing::Points(0)));
    result.before = spacing(node, "spcBef"); result.after = spacing(node, "spcAft");
    for part in node.children().filter(|node| node.is_element() && node.tag_name().namespace() == Some(A)) {
        let mut marker = |marker: Marker, picture: bool, numbering: bool| {
            result.marker = Some(marker); note(&mut result.lost, Loss::PictureBullet, picture); note(&mut result.lost, Loss::Numbering, numbering);
        };
        match part.tag_name().name() {
            "buNone" => marker(Marker::None, false, false),
            "buChar" => {
                let character = part.attribute("char").and_then(|value| value.chars().next()).filter(|value| !value.is_control()).map_or_else(|| DOT.into(), String::from);
                marker(Marker::Character(character), false, false);
            }
            "buAutoNum" => {
                let numbering = part.attribute("type").unwrap_or("arabicPeriod");
                let known = crate::rich_text::NUMBERING.contains(&numbering);
                marker(Marker::Number { numbering: if known { numbering } else { "arabicPeriod" }.into(), start: integer(part, "startAt").unwrap_or(1).clamp(1, 32_767) as u32 }, false, !known);
            }
            "buBlip" => marker(Marker::Character(DOT.into()), true, false),
            "buFont" => result.marker_font = Some(part.attribute("typeface").unwrap_or("").into()),
            "buFontTx" => result.marker_font = Some(String::new()),
            "buClr" => if let Some((value, adjusted)) = color(part) { result.marker_color = Some(value); note(&mut result.lost, Loss::BulletColor, adjusted); },
            "buClrTx" => { result.marker_color = Some(String::new()); note(&mut result.lost, Loss::BulletColor, false); }
            "buSzPct" => { result.marker_size = Some(0); note(&mut result.lost, Loss::BulletSize, percentage(part, "val") != Some(100_000)); }
            "buSzPts" => { result.marker_size = Some(integer(part, "val").unwrap_or(0)); note(&mut result.lost, Loss::BulletSize, true); }
            "buSzTx" => { result.marker_size = Some(0); note(&mut result.lost, Loss::BulletSize, false); }
            "tabLst" => {
                let mut tabs: Vec<TabStop> = part.children().filter(|node| node.has_tag_name((A, "tab"))).filter_map(|tab| Some(TabStop {
                    position: integer(tab, "pos").filter(|value| (0..=MARGIN).contains(value))? as i32,
                    alignment: match tab.attribute("algn").unwrap_or("l") { "ctr" => TabAlign::Center, "r" => TabAlign::Right, "dec" => TabAlign::Decimal, _ => TabAlign::Left },
                })).collect();
                tabs.sort_by_key(|tab| tab.position); tabs.dedup_by_key(|tab| tab.position); tabs.truncate(32);
                if !tabs.is_empty() { result.tabs = Some(tabs); }
            }
            "defRPr" => result.run = characters(part),
            _ => {}
        }
    }
    result
}

const SYMBOL_FONTS: [&str; 5] = ["Wingdings", "Wingdings 2", "Wingdings 3", "Symbol", "Webdings"];

fn of_symbols(font: &str) -> bool { SYMBOL_FONTS.iter().any(|name| font.eq_ignore_ascii_case(name)) }

/// Whether a run has a character that stands for a sign of a symbol font, such as the arrow that PowerPoint makes of `-->`. PowerPoint names that font for
/// the words after the arrow too, and these are not in it.
fn has_symbols(run: Node<'_, '_>, text: &str) -> bool {
    let font = child(run, A, "rPr").and_then(|node| child(node, A, "sym")).and_then(|node| node.attribute("typeface"));
    font.is_some_and(of_symbols) && text.chars().any(|character| matches!(u32::from(character), 0x80..=0xff | 0xf000..=0xf0ff))
}

/// A character that other fonts have and that looks like `character` in a symbol font. Symbol fonts are addressed by the character or by
/// its place in the private use area.
fn symbol(font: &str, character: &str) -> Option<&'static str> {
    let code = character.chars().next().map_or(0, u32::from);
    let code = if (0xf000..=0xf0ff).contains(&code) { code - 0xf000 } else { code };
    Some(match (font.to_ascii_lowercase().as_str(), code) {
        ("wingdings", 0xa7) => "\u{25aa}", ("wingdings", 0x6e) => "\u{25a0}", ("wingdings", 0x6c) => "\u{25cf}", ("wingdings", 0x75) => "\u{25c6}",
        ("wingdings", 0x76) => "\u{2756}", ("wingdings", 0xd8) => "\u{27a2}", ("wingdings", 0xfc) => "\u{2713}", ("wingdings", 0xfb) => "\u{2717}", ("wingdings", 0x71) => "\u{2751}",
        ("wingdings", 0x6f) => "\u{25a1}", ("wingdings", 0xa1) => "\u{25cb}", ("wingdings", 0xe0) => "\u{2192}", ("wingdings", 0xe8) => "\u{2794}", ("wingdings", 0x9f) => DOT,
        ("wingdings 3", 0x7d) => "\u{25b6}", ("wingdings 2", 0x97) => "\u{25cf}", ("wingdings 2", 0xa2) => "\u{25a0}",
        ("symbol", 0xb7) => DOT, ("symbol", 0xae) => "\u{2192}", ("symbol", 0x2d) => "\u{2212}",
        ("webdings", 0x3d) => "\u{25a0}", ("webdings", 0x34) => "\u{25b6}",
        _ => return None,
    })
}

type Levels = Vec<Level>;

/// The levels of a list style, or nothing where it states none.
fn levels(list: Option<Node<'_, '_>>) -> Option<Levels> {
    let list = list.filter(|list| list.children().any(|node| node.is_element()))?;
    Some((1..=LEVELS).map(|number| child(list, A, &format!("lvl{number}pPr")).map(level).unwrap_or_default()).collect())
}

/// Which of the text styles of the master a placeholder takes, and which placeholders of the layout and the master can be its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class { Title, Body, Date, Footer, SlideNumber, Header }

impl Class {
    /// A placeholder without a type is a content placeholder. Everything that is not a title or one of the small texts around a slide
    /// takes the body style: subtitles, content, and the prompts of pictures, charts and tables.
    fn of(kind: &str) -> Self { match kind { "title" | "ctrTitle" => Self::Title, "dt" => Self::Date, "ftr" => Self::Footer, "sldNum" => Self::SlideNumber, "hdr" => Self::Header, _ => Self::Body } }
}

fn placeholder(shape: Node<'_, '_>) -> Option<(Class, u32)> {
    let node = child(shape, P, if shape.has_tag_name((P, "pic")) { "nvPicPr" } else { "nvSpPr" }).and_then(|node| child(node, P, "nvPr")).and_then(|node| child(node, P, "ph"))?;
    Some((Class::of(node.attribute("type").unwrap_or("obj")), integer(node, "idx").and_then(|value| u32::try_from(value).ok()).unwrap_or(0)))
}

fn placeholder_of(placeholder: &Placeholder) -> (Class, u32) {
    let class = match placeholder.kind { PlaceholderKind::Title => Class::Title, PlaceholderKind::Body | PlaceholderKind::Subtitle | PlaceholderKind::Picture => Class::Body, PlaceholderKind::Date => Class::Date, PlaceholderKind::Footer => Class::Footer, PlaceholderKind::SlideNumber => Class::SlideNumber };
    (class, placeholder.index)
}

/// What the body properties of one place say.
#[derive(Clone, Copy, Debug, Default)]
struct Body { anchor: Option<VerticalAlign>, insets: [Option<i64>; 4], lost: Lost }

impl Body {
    fn read(body: Node<'_, '_>) -> Self {
        let Some(node) = child(body, A, "bodyPr") else { return Self::default() };
        let mut lost = Lost::default();
        if let Some(direction) = node.attribute("vert") { note(&mut lost, Loss::Vertical, direction != "horz"); }
        if let Some(angle) = integer(node, "rot") { note(&mut lost, Loss::Turned, angle % 21_600_000 != 0); }
        if let Some(columns) = integer(node, "numCol") { note(&mut lost, Loss::Columns, columns > 1); }
        if let Some(wrap) = node.attribute("wrap") { note(&mut lost, Loss::Unwrapped, wrap == "none"); }
        for (name, loss) in [("anchorCtr", Loss::Centered), ("upright", Loss::Upright), ("spcFirstLastPara", Loss::Edges)] { if let Some(value) = flag(node, name) { note(&mut lost, loss, value); } }
        Self { lost, anchor: node.attribute("anchor").map(|anchor| match anchor { "ctr" => VerticalAlign::Middle, "b" => VerticalAlign::Bottom, _ => VerticalAlign::Top }), insets: ["lIns", "rIns", "tIns", "bIns"].map(|name| integer(node, name)) }
    }

    fn or(self, parent: &Self) -> Self {
        let mut insets = self.insets;
        for (own, parent) in insets.iter_mut().zip(&parent.insets) { *own = own.or(*parent); }
        let mut lost = self.lost;
        for (own, parent) in lost.iter_mut().zip(&parent.lost) { *own = own.or(*parent); }
        Self { anchor: self.anchor.or(parent.anchor), insets, lost }
    }
}

/// Where a placeholder stands: its frame in EMU, its rotation in sixty thousandths of a degree, and whether it is flipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Spot { pub frame: [i64; 4], pub rotation: i64, pub flip_h: bool, pub flip_v: bool }

impl Spot {
    fn read(shape: Node<'_, '_>) -> Option<Self> {
        let transform = child(shape, P, "spPr").and_then(|node| child(node, A, "xfrm"))?;
        let (offset, extent) = (child(transform, A, "off")?, child(transform, A, "ext")?);
        Some(Self {
            frame: [integer(offset, "x")?, integer(offset, "y")?, integer(extent, "cx")?, integer(extent, "cy")?], rotation: integer(transform, "rot").unwrap_or(0),
            flip_h: flag(transform, "flipH").unwrap_or(false), flip_v: flag(transform, "flipV").unwrap_or(false),
        })
    }
}

/// A placeholder of a layout or a master. `outside` tells of its fill and its line.
struct Template { class: Class, index: u32, levels: Option<Levels>, body: Body, spot: Option<Spot>, outside: Outside }

/// The placeholders of a layout or a master, and the text styles of a master. For the presentation part `other` is its default style.
#[derive(Default)]
struct PartStyles { templates: Vec<Template>, title: Option<Levels>, body: Option<Levels>, other: Option<Levels>, plain: bool }

impl PartStyles {
    fn read(package: &Package, path: &str) -> Option<Self> {
        let document = crate::native::doc(package, path)?;
        let root = document.root_element();
        if root.has_tag_name((P, "presentation")) { return Some(Self { other: levels(child(root, P, "defaultTextStyle")), ..Default::default() }); }
        let tree = child(root, P, "cSld").and_then(|node| child(node, P, "spTree"));
        let templates = tree.into_iter().flat_map(|tree| tree.children()).filter(|node| node.has_tag_name((P, "sp"))).filter_map(|shape| {
            let (class, index) = placeholder(shape)?;
            let body = child(shape, P, "txBody");
            Some(Template { class, index, levels: levels(body.and_then(|body| child(body, A, "lstStyle"))), body: body.map(Body::read).unwrap_or_default(), spot: Spot::read(shape), outside: Outside::read(shape) })
        }).collect();
        let styles = child(root, P, "txStyles");
        let style = |name| levels(styles.and_then(|styles| child(styles, P, name)));
        Some(Self { templates, title: style("titleStyle"), body: style("bodyStyle"), other: style("otherStyle"), plain: styles.is_some_and(written_by_aislide) })
    }

    /// The parent of a placeholder. A slide names its parent in the layout by the index. Titles and the small texts around a slide are
    /// there once and are also found without it, as is the only placeholder for content. A layout and its master go by the kind alone.
    fn template(&self, class: Class, index: Option<u32>) -> Option<&Template> {
        let mut same = self.templates.iter().filter(|entry| entry.class == class);
        if let Some(index) = index {
            if let Some(found) = same.clone().find(|entry| entry.index == index) { return Some(found); }
            if class == Class::Body && same.clone().count() != 1 { return None; }
        }
        same.next()
    }
}

/// Whether two pieces of XML say the same. Some colors of a theme have two names.
fn same_xml(one: Node<'_, '_>, other: Node<'_, '_>) -> bool {
    let parts = |node: Node<'_, '_>| -> Vec<_> { node.children().filter(|node| node.is_element()).map(|node| node.id()).collect() };
    let value = |node: Node<'_, '_>, name: &str| node.attribute(name).map(|value| if node.has_tag_name((A, "schemeClr")) { ColorMap::default().resolve(value).to_owned() } else { value.to_owned() });
    let (mine, others) = (parts(one), parts(other));
    one.tag_name() == other.tag_name() && one.attributes().len() == other.attributes().len() && one.attributes().all(|attribute| value(one, attribute.name()) == value(other, attribute.name()))
        && mine.len() == others.len() && mine.into_iter().zip(others).all(|(mine, its)| one.document().get_node(mine).zip(other.document().get_node(its)).is_some_and(|(mine, its)| same_xml(mine, its)))
}

/// The size of the bodies on a master in hundredths of a point and the distance of their lines, where they have the style that AISlide gives them
/// (`pptx::body_style`), whatever size that is. The lines of the versions before are at 135%.
pub(crate) fn own_body(style: Node<'_, '_>) -> Option<(u32, Spacing)> {
    let size = child(style, A, "lvl1pPr").and_then(|level| child(level, A, "defRPr")).and_then(|run| integer(run, "sz")).and_then(|size| u32::try_from(size).ok())?;
    if !(100..=400_000).contains(&size) { return None; }
    [crate::pptx::body_lines(), Spacing::Percent(135_000)].into_iter().find(|lines| {
        let own = crate::pptx::body_style(size, *lines);
        roxmltree::Document::parse(&own).is_ok_and(|own| child(own.root_element(), P, "bodyStyle").is_some_and(|own| same_xml(own, style)))
    }).map(|lines| (size, lines))
}

/// Whether these are the text styles that AISlide gives a master of its own (`pptx::text_styles`): a size, a color and a font for the first
/// level, and nothing about paragraphs but those of the bodies. The texts on such a master were written by AISlide, except those that someone
/// added elsewhere. A master whose texts got another color or font in PowerPoint is none of these any more.
pub(crate) fn written_by_aislide(styles: Node<'_, '_>) -> bool {
    let own = crate::pptx::text_styles();
    let Ok(own) = roxmltree::Document::parse(&own) else { return false };
    ["titleStyle", "bodyStyle", "otherStyle"].into_iter().all(|name| {
        let (Some(style), Some(own)) = (child(styles, P, name), child(own.root_element(), P, name)) else { return false };
        // The versions before gave the bodies no more than the other texts.
        name == "bodyStyle" && own_body(style).is_some() || same_xml(own, style)
    })
}

/// What a paragraph of each level takes when it states nothing itself.
#[derive(Clone)]
pub(crate) struct Parents { pub levels: Vec<Level>, pub looks: Vec<Look> }

impl Parents {
    /// These parents below what the style of the shape gives its characters.
    fn below(&self, reference: Option<Characters>) -> std::borrow::Cow<'_, Self> {
        let Some(reference) = reference else { return std::borrow::Cow::Borrowed(self) };
        let levels: Vec<_> = self.levels.iter().map(|parent| Level { run: reference.clone(), ..Default::default() }.or(parent)).collect();
        let looks = levels.iter().map(Level::look).collect();
        std::borrow::Cow::Owned(Self { levels, looks })
    }

    /// The parents of the paragraphs of a text: the list style of the text itself comes before the parents of the text.
    fn with(&self, list: Option<&Levels>) -> std::borrow::Cow<'_, Self> {
        let Some(list) = list else { return std::borrow::Cow::Borrowed(self) };
        let levels: Vec<_> = list.iter().zip(&self.levels).map(|(own, parent)| own.clone().or(parent)).collect();
        let looks = levels.iter().map(Level::look).collect();
        std::borrow::Cow::Owned(Self { levels, looks })
    }
}

/// What a text takes from its parents, without its own list style. `placeholder` tells whether the text is one, and `plain` that its master has the
/// text styles of AISlide.
struct Chain { parents: Parents, body: Body, spot: Option<Spot>, outside: Outside, placeholder: bool, plain: bool }

/// What a text takes from its parents, for the writer. `parents` are those with the style of its shape, where it has one. `placeholder` tells
/// whether the text is one.
pub(crate) struct Inherited { chain: Rc<Chain>, parents: Option<Parents>, list: Option<Levels>, pub placeholder: bool }

impl Inherited {
    /// Whether the master of the text has the text styles that AISlide gives a master.
    pub(crate) fn plain(&self) -> bool { self.chain.plain }

    /// What the paragraphs of the text take, first from its own list style.
    pub(crate) fn parents(&self) -> std::borrow::Cow<'_, Parents> { self.above().with(self.list.as_ref()) }

    /// What its list style takes.
    pub(crate) fn above(&self) -> &Parents { self.parents.as_ref().unwrap_or(&self.chain.parents) }

    /// The insets that the layout or the master gives the text in EMU: left, right, top and bottom.
    pub(crate) fn insets(&self) -> [Option<i64>; 4] { self.chain.body.insets }

    /// The insets where neither the text nor its parents state them. In the first reading there are none.
    pub(crate) fn open_insets(&self) -> [i64; 4] { if Palette::scoped().is_some() { INSETS } else { [0; 4] } }

    pub(crate) fn anchor(&self) -> Option<VerticalAlign> { self.chain.body.anchor }

    pub(crate) fn spot(&self) -> Option<Spot> { self.chain.spot }
}

/// Where a text stands: on a slide with its layout, on a layout, on a master, or in another part.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place { Slide(Option<String>), Layout(String), Master(String), Other }

/// The colors that a part is read with: its color map and its theme.
type Colors = (ColorMap, Option<Palette>);

fn colors() -> Colors { (ColorMap::scoped().unwrap_or_default(), Palette::scoped()) }

/// The text styles of an opened presentation, read once for each part and for the colors they are read with: a slide with a color map or a
/// theme of its own resolves the colors of its parents with it. `looks` holds the same for shapes. The parts must not change while one of
/// these is in use.
#[derive(Default)]
pub(crate) struct TextStyles {
    pub looks: Looks,
    parts: RefCell<BTreeMap<(String, Colors), Rc<PartStyles>>>,
    parents: RefCell<BTreeMap<String, Option<String>>>,
    chains: RefCell<BTreeMap<(Place, Colors, Option<(Class, u32)>), Rc<Chain>>>,
    lost: RefCell<BTreeMap<String, BTreeSet<Loss>>>,
    design_differs: Cell<bool>,
    keeps_views: Cell<bool>,
    /// The managed parts of a file whose record does not have them yet, by the part of the package with their slide and their element.
    pub managed: Option<BTreeSet<(String, String)>>,
    /// What is not shown of the group that is read now: for each object that the model cannot have, the error that names it.
    pub left_out: RefCell<Vec<String>>,
}

impl TextStyles {
    /// For a file whose record does not have its managed parts yet.
    pub(crate) fn with_parts(managed: BTreeSet<(String, String)>) -> Self { Self { managed: Some(managed), ..Self::default() } }

    /// Whether the groups that are read now keep the size that the file gives them within themselves, and not that of their frame.
    pub(crate) fn keeps_views(&self) -> bool { self.keeps_views.get() }

    pub(crate) fn keep_views(&self, keep: bool) { self.keeps_views.set(keep); }

    /// Whether a text of a master or a layout was read here, because `native::text_format` alone reads it differently.
    pub(crate) fn design_differs(&self) -> bool { self.design_differs.get() }

    /// The styles of the texts of each part that the model does not have.
    pub(crate) fn losses(&self) -> BTreeMap<String, BTreeSet<Loss>> { self.lost.borrow().clone() }

    fn part(&self, package: &Package, path: &str, colors: Colors) -> Rc<PartStyles> {
        let key = (path.to_owned(), colors);
        if let Some(part) = self.parts.borrow().get(&key) { return Rc::clone(part); }
        let part = Rc::new(PartStyles::read(package, path).unwrap_or_default());
        self.parts.borrow_mut().insert(key, Rc::clone(&part));
        part
    }

    fn parent(&self, package: &Package, path: &str, tag: &str) -> Option<String> {
        if let Some(parent) = self.parents.borrow().get(path) { return parent.clone(); }
        let parent = crate::native::parent_part(package, path, tag).map(|(path, _)| path);
        self.parents.borrow_mut().insert(path.into(), parent.clone());
        parent
    }

    fn presentation(&self, package: &Package) -> Option<String> {
        if let Some(path) = self.parents.borrow().get("") { return path.clone(); }
        let path = crate::pptx::relationship_targets(package, "", "officeDocument").ok().and_then(|targets| targets.into_values().next());
        self.parents.borrow_mut().insert(String::new(), path.clone());
        path
    }

    /// Where the texts of the part at `path` stand. `tag` is its root element.
    fn place(&self, package: &Package, path: &str, tag: &str) -> Place {
        match tag { "sld" => Place::Slide(self.parent(package, path, tag)), "sldLayout" => Place::Layout(path.into()), "sldMaster" => Place::Master(path.into()), _ => Place::Other }
    }

    /// What the parents give a text at this place.
    fn chain(&self, package: &Package, place: Place, placeholder: Option<(Class, u32)>) -> Rc<Chain> {
        let colors = colors();
        let key = (place, colors, placeholder);
        if let Some(chain) = self.chains.borrow().get(&key) { return Rc::clone(chain); }
        let of_master = matches!(key.0, Place::Master(_));
        let (layout, master) = match &key.0 {
            Place::Slide(layout) => (layout.clone(), layout.as_deref().and_then(|layout| self.parent(package, layout, "sldLayout"))),
            Place::Layout(path) => (None, self.parent(package, path, "sldLayout")),
            Place::Master(path) => (None, Some(path.clone())),
            Place::Other => (None, None),
        };
        let layout = layout.map(|path| self.part(package, &path, colors));
        let master = master.map(|path| self.part(package, &path, colors));
        let presentation = self.presentation(package).map(|path| self.part(package, &path, colors));
        let class = placeholder.map(|(class, _)| class);
        let from_layout = placeholder.zip(layout.as_ref()).and_then(|((class, index), layout)| layout.template(class, Some(index)));
        // A placeholder of the master is its own parent there, and takes the rest from the text styles.
        let from_master = class.zip(master.as_ref()).filter(|_| !of_master).and_then(|(class, master)| master.template(class, None));
        let styles = master.as_ref().and_then(|master| match class { Some(Class::Title) => master.title.as_ref(), Some(Class::Body) => master.body.as_ref(), _ => master.other.as_ref() });
        let places = [from_layout.and_then(|entry| entry.levels.as_ref()), from_master.and_then(|entry| entry.levels.as_ref()), styles, presentation.as_ref().and_then(|part| part.other.as_ref())];
        let mut levels = vec![Level::default(); LEVELS];
        for place in places.into_iter().flatten() { for (level, parent) in levels.iter_mut().zip(place) { *level = std::mem::take(level).or(parent); } }
        let mut body = Body::default();
        let mut outside = Outside::default();
        for parent in [from_layout, from_master].into_iter().flatten() { body = body.or(&parent.body); outside = outside.or(parent.outside); }
        let looks = levels.iter().map(Level::look).collect();
        let spot = [from_layout, from_master].into_iter().flatten().find_map(|parent| parent.spot);
        let chain = Rc::new(Chain { parents: Parents { levels, looks }, body, spot, outside, placeholder: placeholder.is_some(), plain: master.is_some_and(|master| master.plain) });
        self.chains.borrow_mut().insert(key, Rc::clone(&chain));
        chain
    }
}

struct OwnRun { text: String, own: Characters, field: Option<crate::fields::Field> }

/// A paragraph of the file, or one of its lines where it has line breaks: a paragraph of the model has none, but a line that goes on in the
/// paragraph before it (`continued`).
struct OwnParagraph { level: usize, own: Level, runs: Vec<OwnRun>, continued: bool }

impl OwnParagraph {
    fn shows(&self) -> bool { self.runs.iter().any(|run| !run.text.is_empty()) }

    /// Whether nobody says how far its lines are apart: neither the paragraph nor these parents.
    fn unspaced(&self, parents: &Parents) -> bool { self.own.line.is_none() && parents.levels[self.level].line.is_none() }
}

/// What a text states itself.
struct Own { reference: Option<Characters>, list: Option<Levels>, body: Body, paragraphs: Vec<OwnParagraph>, breaks: bool, objects: bool, valid: bool }

impl Own {
    fn read(body: Node<'_, '_>) -> Self {
        let mut result = Self { reference: body.parent().and_then(referenced), list: levels(child(body, A, "lstStyle")), body: Body::read(body), paragraphs: Vec::new(), breaks: false, objects: false, valid: true };
        let mut fields = BTreeSet::new();
        for node in body.children().filter(|node| node.has_tag_name((A, "p"))) {
            let properties = child(node, A, "pPr");
            let at = properties.and_then(|node| integer(node, "lvl")).unwrap_or(0).clamp(0, LEVELS as i64 - 1) as usize;
            let mut current = OwnParagraph { level: at, own: properties.map(level).unwrap_or_default(), runs: Vec::new(), continued: false };
            for part in node.children() {
                if part.has_tag_name((A, "br")) {
                    result.breaks = true;
                    if current.runs.is_empty() { current.runs.push(OwnRun { text: String::new(), own: child(part, A, "rPr").map(characters).unwrap_or_default(), field: None }); }
                    let next = OwnParagraph { level: at, own: current.own.clone(), runs: Vec::new(), continued: true };
                    result.paragraphs.push(std::mem::replace(&mut current, next));
                } else if part.has_tag_name((A, "r")) || part.has_tag_name((A, "fld")) {
                    let field = crate::fields::known(part, &mut fields);
                    result.valid &= valid(part);
                    let text: String = part.children().filter(|node| node.has_tag_name((A, "t"))).filter_map(|node| node.text()).collect();
                    let mut own = child(part, A, "rPr").map(characters).unwrap_or_default();
                    if has_symbols(part, &text) { note(&mut own.lost, Loss::Symbols, true); }
                    current.runs.push(OwnRun { text, own, field });
                } else if part.is_element() && !["pPr", "endParaRPr"].iter().any(|name| part.has_tag_name((A, *name))) { result.objects = true; }
            }
            if current.runs.is_empty() { current.runs.push(OwnRun { text: String::new(), own: child(node, A, "endParaRPr").map(characters).unwrap_or_default(), field: None }); }
            result.paragraphs.push(current);
        }
        result
    }

    /// Whether the text states what AISlide states for every text it writes. AISlide leaves out the margin and the indent of a paragraph
    /// without a bullet, and gives an empty paragraph no more than its size and its line spacing. The space around a paragraph and the color of its
    /// bullet it states where `parents`, which a placeholder has, would give another one. PowerPoint leaves a shape without words with nothing but a
    /// size: the words that come into it take their color and their font from the style of the shape.
    fn complete(&self, parents: Option<&Parents>) -> bool {
        let open = self.reference.is_some() && !self.paragraphs.iter().any(OwnParagraph::shows);
        self.paragraphs.iter().all(|paragraph| {
            let level = match &self.list { Some(list) => paragraph.own.clone().or(&list[paragraph.level]), None => paragraph.own.clone() };
            let style = |run: &OwnRun| run.own.clone().or(&level.run).style;
            if !paragraph.shows() { return level.line.is_some() && paragraph.runs.iter().map(style).all(|style| style.font_size.is_some() && (!open || style.color.is_some() && style.font_family.is_some())); }
            let listed = match level.marker { None => return false, Some(Marker::None) => true, Some(_) => level.margin.is_some() && level.indent.is_some() && level.symbol_font().is_none() };
            let given = parents.map(|parents| &parents.levels[paragraph.level]);
            let spaced = given.is_none_or(|given| (level.before.is_some() || given.before.is_none()) && (level.after.is_some() || given.after.is_none()));
            let colored = level.marker == Some(Marker::None) || level.marker_color.is_some() || given.is_none_or(|given| given.marker_color.is_none());
            listed && spaced && colored && level.alignment.is_some() && level.line.is_some() && paragraph.runs.iter().filter(|run| !run.text.is_empty()).all(|run| {
                let style = style(run);
                style.bold.is_some() && style.italic.is_some() && style.underline.is_some() && style.font_size.is_some() && style.color.is_some() && style.font_family.is_some()
            })
        })
    }

    /// What the parents give the paragraphs, below the style and the list style of the shape. A text that states what AISlide states, and one of which
    /// all lines are `OPEN` apart, means that distance wherever it leaves one open: its paragraphs take it where no parent states another one.
    fn below(&self, chain: &Chain) -> Parents {
        let mut parents = chain.parents.below(self.reference.clone()).with(self.list.as_ref()).into_owned();
        let open = self.complete(chain.placeholder.then_some(&chain.parents)) || self.paragraphs.iter().all(|paragraph| paragraph.own.line.or(parents.levels[paragraph.level].line) == Some(OPEN));
        if open {
            for (level, look) in parents.levels.iter_mut().zip(&mut parents.looks).filter(|(level, _)| level.line.is_none()) { (level.line, look.line) = (Some(OPEN), Some(OPEN)); }
        }
        parents
    }

    /// The insets of the text at a place of the deck, in pixels. `overhang` is that of `native::before_cut`.
    fn padding(&self, chain: &Chain, element: &Element, overhang: [f64; 4]) -> TextPadding {
        let insets = self.body.or(&chain.body).insets;
        crate::native::shown_insets(element, [0, 1, 2, 3].map(|index| insets[index].unwrap_or(INSETS[index])), overhang)
    }

    fn resolve(&self, parents: &Parents) -> Vec<Paragraph> {
        self.paragraphs.iter().map(|paragraph| {
            let level = paragraph.own.clone().or(&parents.levels[paragraph.level]);
            let look = level.look();
            let runs = paragraph.runs.iter().map(|run| Run { text: run.text.clone(), style: run.own.clone().or(&level.run).complete(), field: run.field.clone() }).collect();
            Paragraph { level: paragraph.level as u8, look, runs, continued: paragraph.continued }
        }).collect()
    }

    /// `plain` with single lines where nobody states a line spacing: one that is open in the model is `OPEN`. Beside such a paragraph another one says
    /// `OPEN` where the file does, for an edit gives the open values of the text what it inherits (`settle`).
    fn spaced(&self, text: &str, plain: &Style, parents: &Parents) -> Style {
        let mut lines = crate::rich_text::paragraphs(text, &plain.3);
        let mut set = false;
        if lines.len() == self.paragraphs.len() {
            for (line, own) in lines.iter_mut().zip(&self.paragraphs) {
                if own.continued || line.line_spacing.is_some() || parents.levels[own.level].line.is_some() { continue; }
                line.line_spacing = Some(own.own.line.unwrap_or(UNSTATED));
                set = true;
            }
        } else if self.paragraphs.iter().all(|own| own.unspaced(parents)) {
            // A line feed within a run makes two lines of a paragraph.
            for line in &mut lines { line.line_spacing.get_or_insert(UNSTATED); }
            set = true;
        }
        let mut spaced = plain.clone();
        if set && crate::rich_text::validate_paragraphs(&lines).is_ok() { spaced.3.paragraphs = lines; }
        spaced
    }

    /// The style of the frame: what a paragraph of the first level inherits. A value that all of the text shows and that a part of it states
    /// itself was set for the whole text and stands in its place: a paragraph that inherits the same value has no need to state it.
    fn frame(&self, resolved: &[Paragraph], first: &Look) -> Frame {
        fn common<T: Clone + PartialEq>(values: impl Iterator<Item = (T, bool)>, inherited: &T) -> T {
            let (mut result, mut set) = (None, false);
            for (value, stated) in values {
                if result.as_ref().is_some_and(|result| *result != value) { return inherited.clone(); }
                result = Some(value); set |= stated;
            }
            result.filter(|_| set).unwrap_or_else(|| inherited.clone())
        }
        let any = self.paragraphs.iter().any(OwnParagraph::shows);
        let paragraphs = || self.paragraphs.iter().zip(resolved).filter(|(own, _)| !any || own.shows());
        let runs = || paragraphs().flat_map(|(own, resolved)| own.runs.iter().zip(&resolved.runs).map(move |(run, resolved)| (own, run, resolved))).filter(|(_, run, _)| !any || !run.text.is_empty());
        macro_rules! common_style { ($($field:ident),*) => { RunStyle { $($field: common(runs().map(|(paragraph, own, run)| (run.style.$field.clone(), own.own.style.$field.is_some() || paragraph.own.run.style.$field.is_some())), &first.run.$field),)* ..Default::default() } }; }
        let mut run = common_style!(bold, italic, underline, font_size, color, font_family);
        run.font_size = run.font_size.map(frame_size);
        Frame {
            run,
            alignment: common(paragraphs().map(|(own, resolved)| (resolved.look.alignment, own.own.alignment.is_some())), &first.alignment),
            bullet: common(paragraphs().filter(|(own, _)| !own.continued).map(|(own, resolved)| (resolved.look.marker.kind(), own.own.marker.is_some())), &first.marker.kind()),
        }
    }

    /// Whether a line of the text is certainly longer than its shape is wide. Otherwise it looks the same whether it may wrap or not: PowerPoint gives
    /// each text box that is made with a click `wrap="none"`, and the width of its words.
    fn overruns(&self, parents: &Parents, body: Node<'_, '_>) -> bool {
        let frame = body.parent_element().and_then(|shape| child(shape, P, "spPr")).and_then(|node| child(node, A, "xfrm")).and_then(|node| child(node, A, "ext"));
        let Some(width) = frame.and_then(|node| integer(node, "cx")) else { return true };
        self.resolve(parents).iter().any(|paragraph| {
            let narrow = |run: &Run| run.text.chars().map(|character| if character < '\u{2e80}' { 0.4 } else { 0.9 }).sum::<f64>() * run.style.font_size.unwrap_or(DEFAULT_SIZE);
            paragraph.runs.iter().map(narrow).sum::<f64>() * 9525.0 > width as f64
        })
    }

    /// The styles that show in this text and that the model does not have. `body` is what the placeholders above it say.
    fn losses(&self, parents: &Parents, body: &Body) -> BTreeSet<Loss> {
        let mut found = BTreeSet::new();
        let whole = |paragraph: &OwnParagraph| paragraph.own.clone().or(&parents.levels[paragraph.level]);
        if self.objects { found.insert(Loss::Objects); }
        if self.paragraphs.iter().any(OwnParagraph::shows) {
            let body = self.body.or(body);
            found.extend(LOSSES.iter().zip(body.lost).filter(|(_, lost)| *lost == Some(true)).map(|((loss, _), _)| *loss));
            // The middle of a shape is where centered lines stand anyway, and the space at the edges shows only where there is some.
            if self.paragraphs.iter().filter(|paragraph| paragraph.shows()).all(|paragraph| whole(paragraph).alignment == Some(TextAlign::Center)) { found.remove(&Loss::Centered); }
            let some = |space: Option<Spacing>| space.is_some_and(|space| !matches!(space, Spacing::Percent(0) | Spacing::Points(0)));
            let above = body.anchor != Some(VerticalAlign::Bottom) && self.paragraphs.first().is_some_and(|paragraph| some(whole(paragraph).before));
            let below = matches!(body.anchor, Some(VerticalAlign::Middle | VerticalAlign::Bottom)) && self.paragraphs.last().is_some_and(|paragraph| some(whole(paragraph).after));
            if !above && !below { found.remove(&Loss::Edges); }
        }
        for paragraph in self.paragraphs.iter().filter(|paragraph| paragraph.shows()) {
            let level = whole(paragraph);
            let listed = !paragraph.continued && level.drawn_marker() != Marker::None;
            if let (true, Some(Marker::Character(character)), Some(font)) = (listed, &level.marker, level.symbol_font()) { if symbol(font, character) != Some(DOT) { found.insert(Loss::SymbolBullet); } }
            let runs = paragraph.runs.iter().filter(|run| !run.text.is_empty()).map(|run| run.own.clone().or(&level.run));
            // A bullet of the size of its text looks as if it went by it.
            let sized = runs.clone().next().and_then(|run| run.style.font_size).map(|size| (size * 75.0).round() as i64) != level.marker_size;
            let runs = runs.map(|run| run.lost);
            for (index, (loss, _)) in LOSSES.iter().enumerate() {
                if *loss == Loss::BulletSize && !sized { continue; }
                let of_bullet = matches!(loss, Loss::PictureBullet | Loss::BulletColor | Loss::BulletSize | Loss::Numbering);
                if level.lost[index] == Some(true) && (listed || !of_bullet) || runs.clone().any(|lost| lost[index] == Some(true)) { found.insert(*loss); }
            }
        }
        found
    }
}

/// A paragraph of the model that shows the same, with every value open that may be: where the frame gives the value and `settle` agrees.
fn sparse(paragraph: &Paragraph, frame: &Frame, levels: &[Look]) -> RichParagraph {
    let shown = &paragraph.look;
    let mut value = RichParagraph {
        alignment: Some(shown.alignment), bullet: Some(shown.marker.kind()), level: (paragraph.level > 0).then_some(paragraph.level), margin_left: Some(shown.margin), indent: Some(shown.indent), line_spacing: shown.line,
        space_before: Some(shown.before.unwrap_or(Spacing::Points(0))), space_after: Some(shown.after.unwrap_or(Spacing::Points(0))), tabs: shown.tabs.clone(), ..Default::default()
    };
    match &shown.marker {
        Marker::None => {}
        Marker::Character(character) => value.bullet_character = Some(character.clone()),
        Marker::Number { numbering, start } => { value.numbering = Some(numbering.clone()); value.number_start = Some(*start); }
    }
    // The model has no word for a bullet that follows its text where the parents give it a color, so it says the color of the text.
    if shown.marker != Marker::None {
        let followed = || paragraph.runs.iter().find(|run| !run.text.is_empty()).or(paragraph.runs.first()).and_then(|run| run.style.color.clone()).filter(|_| levels[usize::from(paragraph.level)].marker_color.is_some());
        value.bullet_color = shown.marker_color.clone().or_else(followed);
    }
    if paragraph.continued { value = RichParagraph { continued: true, ..Default::default() }; }
    let drawn = |paragraph: &RichParagraph| { let mut look = look(paragraph, frame); look.line.get_or_insert(OPEN); look };
    let clear: [fn(&mut RichParagraph); 10] = [
        |value| value.number_start = None, |value| value.numbering = None, |value| value.bullet_character = None, |value| value.margin_left = None, |value| value.indent = None,
        |value| value.bullet = None, |value| value.alignment = None, |value| value.line_spacing = None, |value| value.space_before = None, |value| value.space_after = None,
    ];
    for clear in clear.into_iter().filter(|_| !paragraph.continued) {
        let mut open = value.clone();
        clear(&mut open);
        // The model gives a character or a numbering only to a paragraph that states its bullet.
        if open.bullet.is_none() && (open.bullet_character.is_some() || open.numbering.is_some() || open.number_start.is_some()) { continue; }
        let mut settled = open.clone();
        settle(&mut settled, frame, levels);
        if settled == open && drawn(&open) == drawn(&value) { value = open; }
    }
    let level = &levels[usize::from(paragraph.level)].run;
    value.runs = paragraph.runs.iter().map(|run| {
        let mut style = run.style.clone();
        if style.language.as_deref() == Some("ja-JP") { style.language = None; }
        macro_rules! open { ($($field:ident),*) => { $({
            let mut open = style.clone(); open.$field = None;
            let mut settled = open.clone(); settle_run(&mut settled, frame, &levels[0].run, level);
            if settled == open && frame.run.$field == style.$field { style = open; }
        })* }; }
        open!(bold, italic, underline, font_size, color, font_family);
        RichRun { text: run.text.clone(), style, field: run.field.clone() }
    }).collect();
    value
}

/// The text of an element with its style.
pub(crate) fn style(element: &Element) -> Option<(&str, Style)> {
    match element {
        Element::Text { text, font_size, color, bold, format, .. } | Element::Shape { text, font_size, color, bold, format, .. } => Some((text, (*font_size, color.clone(), *bold, format.clone()))),
        _ => None,
    }
}

/// Whether two readings of a text show the same. An open line spacing is drawn as `OPEN`, a text without a language is Japanese, and an empty
/// run shows only its height. The older reading has no languages where it could not read the runs. `frame` tells whether the style of the
/// text element counts as well, which no paragraph has to show.
pub(crate) fn same(text: &str, plain: &Style, chained: &Style, frame: bool) -> bool {
    let languages = !plain.3.paragraphs.is_empty();
    let shown = |(size, color, bold, format): &Style| {
        let style = Frame::new(*size, color, *bold, format).written();
        let mut paragraphs = expand(text, &style, format);
        for paragraph in &mut paragraphs {
            if !frame { paragraph.look.run = RunStyle::default(); }
            paragraph.look.line.get_or_insert(OPEN);
            for run in &mut paragraph.runs {
                if run.text.is_empty() && run.field.is_none() { run.style = RunStyle { font_size: run.style.font_size, ..Default::default() }; }
                if !languages || run.style.language.as_deref() == Some("ja-JP") { run.style.language = None; }
                if !languages { run.style.alternative_language = None; }
            }
        }
        (frame.then_some(style), format.vertical, format.padding.clone().unwrap_or_default(), paragraphs)
    };
    shown(plain) == shown(chained)
}

/// Whether two paragraphs show the same, with what `same` leaves out.
pub(crate) fn show_same(left: &Paragraph, right: &Paragraph) -> bool {
    let shown = |paragraph: &Paragraph| {
        let mut paragraph = paragraph.clone();
        paragraph.look.run = RunStyle::default();
        paragraph.look.line.get_or_insert(OPEN);
        for run in &mut paragraph.runs {
            if run.text.is_empty() && run.field.is_none() { run.style = RunStyle { font_size: run.style.font_size, ..Default::default() }; }
            if run.style.language.as_deref() == Some("ja-JP") { run.style.language = None; }
        }
        paragraph
    };
    shown(left) == shown(right)
}

fn settled(text: &str, (size, color, bold, format): &Style, levels: &[Look]) -> bool {
    let frame = Frame::new(*size, color, *bold, format);
    let paragraphs = crate::rich_text::paragraphs(text, format);
    let mut next = paragraphs.clone();
    settle_all(&mut next, &frame, levels);
    // A text with more paragraphs than the model takes cannot say more either.
    next == paragraphs || crate::rich_text::validate_paragraphs(&next).is_err()
}

/// The paragraphs of a text of the file with what they take from these parents.
pub(crate) fn resolved(body: Node<'_, '_>, parents: &Parents) -> Vec<Paragraph> { Own::read(body).resolve(parents) }

/// Whether a text states what AISlide states for every text it writes (`Own::complete`).
pub(crate) fn complete(body: Node<'_, '_>, parents: Option<&Parents>) -> bool { let own = Own::read(body); !own.breaks && own.complete(parents) }

impl TextStyles {
    /// What the text of `shape` takes from its parents. `tag` is the root element of the part at `path`. An edit may have given the text
    /// another placeholder than the file has.
    pub(crate) fn inherited(&self, package: &Package, path: &str, tag: &str, shape: Node<'_, '_>, edited: Option<Option<&Placeholder>>) -> Inherited {
        let list = levels(child(shape, P, "txBody").and_then(|body| child(body, A, "lstStyle")));
        let placeholder = match edited { Some(edited) => edited.map(placeholder_of), None => placeholder(shape) };
        let chain = self.chain(package, self.place(package, path, tag), placeholder);
        let parents = referenced(shape).map(|reference| chain.parents.below(Some(reference)).into_owned());
        Inherited { chain, parents, list, placeholder: placeholder.is_some() }
    }

    fn chain_of(&self, package: &Package, path: &str, shape: Node<'_, '_>) -> Option<Rc<Chain>> {
        let placeholder = placeholder(shape)?;
        Some(self.chain(package, self.place(package, path, shape.document().root_element().tag_name().name()), Some(placeholder)))
    }

    /// Where the layout or the master has a placeholder that does not say it itself.
    pub(crate) fn spot(&self, package: &Package, path: &str, shape: Node<'_, '_>) -> Option<Spot> { self.chain_of(package, path, shape)?.spot }

    /// The insets of a text in pixels, with those that its parents and the format of the file give it.
    pub(crate) fn padding(&self, package: &Package, path: &str, shape: Node<'_, '_>, body: Node<'_, '_>) -> TextPadding {
        let own = Body::read(body);
        let insets = self.chain_of(package, path, shape).map_or(own, |chain| own.or(&chain.body)).insets;
        if insets.iter().any(Option::is_none) { crate::reading::touch(); }
        let inset = |index: usize| insets[index].unwrap_or(INSETS[index]) as f64 / 9525.0;
        TextPadding { left: inset(0), right: inset(1), top: inset(2), bottom: inset(3) }
    }

    /// How a shape, a connector, a picture or a group of the part at `path` looks. The other objects have a look of their own.
    pub(crate) fn look(&self, package: &Package, path: &str, shape: Node<'_, '_>) -> Option<ShapeLook> {
        if shape.has_tag_name((P, "grpSp")) { return Some(ShapeLook::of_group(shape)); }
        if shape.has_tag_name((P, "graphicFrame")) { return None; }
        let mut look = ShapeLook::of(shape, &self.looks.scheme(package, path));
        // The text of a placeholder has no fill and no line in the model, whoever states them.
        if shape.has_tag_name((P, "sp")) {
            if let Some(chain) = self.chain_of(package, path, shape) { look.boxed = Outside::read(shape).or(chain.outside).visible(); }
            if look.shows() && crate::native::text_alone(shape) { look.boxed = true; }
        }
        Some(look)
    }

    /// The style and the paragraphs of a text with what it takes from its parents, or `None` where `plain`, which knows the text and its
    /// layout alone, shows the same. `plain` has the insets of the text already (`padding`). `shape` belongs to the part at `path`. An edit may
    /// have given the text another placeholder than the file has.
    pub(crate) fn read(&self, package: &Package, path: &str, shape: Node<'_, '_>, body: Node<'_, '_>, plain: &Style, edited: Option<Option<&Placeholder>>) -> Option<Style> {
        let tag = shape.document().root_element().tag_name().name();
        let placeholder = match edited { Some(edited) => edited.map(placeholder_of), None => placeholder(shape) };
        self.reading(package, path, tag, self.place(package, path, tag), placeholder, &Own::read(body), body, plain)
    }

    /// `read` for a text that states `own` at another place than its file has it.
    #[allow(clippy::too_many_arguments)]
    fn reading(&self, package: &Package, path: &str, tag: &str, place: Place, placeholder: Option<(Class, u32)>, own: &Own, body: Node<'_, '_>, plain: &Style) -> Option<Style> {
        if !own.valid { return None; }
        let chain = self.chain(package, place, placeholder);
        let parents = own.below(&chain);
        // The sample text of a placeholder shows on no slide.
        if tag == "sld" || placeholder.is_none() {
            let mut losses = own.losses(&parents, &chain.body);
            // The model has a link that is that of the whole text.
            if plain.3.hyperlink.is_some() { losses.remove(&Loss::Link); }
            if losses.contains(&Loss::Unwrapped) && !own.overruns(&parents, body) { losses.remove(&Loss::Unwrapped); }
            let turned = || body.parent_element().and_then(Spot::read).or(chain.spot).is_some_and(|spot| spot.rotation % 21_600_000 != 0);
            if losses.contains(&Loss::Upright) && !turned() { losses.remove(&Loss::Upright); }
            if !losses.is_empty() { self.lost.borrow_mut().entry(path.into()).or_default().extend(losses); }
        }
        // The scale of the sample text of a placeholder is not that of the texts on its slides.
        let autofit = crate::autofit::Autofit::read(body).filter(|_| tag == "sld" || placeholder.is_none());
        // AISlide writes a text box whole on every master. It means what it leaves out, such as the space before a paragraph, as none.
        let whole = own.complete(placeholder.map(|_| &chain.parents));
        if (chain.plain || placeholder.is_none()) && whole && !own.breaks && autofit.is_none() { return None; }
        let resolved = own.resolve(&parents);
        // The frame of a placeholder on a layout is what the texts on its slides take. Its sample text does not reach them.
        let first = &parents.looks[0];
        // The list style of a text that AISlide wrote is that of its frame, whatever its words have in common. `plain` goes by it, but does not know
        // the line breaks.
        let listed = whole && own.list.as_ref().is_some_and(|list| list[0].run.style.font_size.is_some());
        let frame = if tag != "sld" && placeholder.is_some() { Frame::from(first) } else if own.breaks && listed { Frame::new(plain.0, &plain.1, plain.2, &plain.3) } else { own.frame(&resolved, first) };
        let anchor = own.body.or(&chain.body).anchor;
        let mut format = TextFormat {
            italic: frame.run.italic.unwrap_or(false), underline: frame.run.underline.unwrap_or(false), alignment: frame.alignment, vertical: anchor.unwrap_or_default(), bullet: frame.bullet, font_family: frame.run.font_family.clone(),
            hyperlink: plain.3.hyperlink.clone(), padding: plain.3.padding.clone(), autofit, ..Default::default()
        };
        let text = crate::native::body_text(body);
        let paragraphs: Vec<_> = resolved.iter().map(|paragraph| sparse(paragraph, &frame, &parents.looks)).collect();
        let open = |paragraph: &RichParagraph| paragraph.runs.len() == 1 && *paragraph == RichParagraph { runs: vec![RichRun { text: paragraph.runs[0].text.clone(), ..Default::default() }], ..Default::default() };
        if !paragraphs.iter().all(open) && crate::rich_text::validate_paragraphs(&paragraphs).is_ok() && crate::rich_text::plain_text(&paragraphs) == text { format.paragraphs = paragraphs; }
        let mut chained = (frame.size(), frame.run.color.clone().unwrap_or_else(text_color), frame.run.bold.unwrap_or(false), format);
        // On a master of AISlide the older reading stays wherever it shows the same, but for the lines of which nobody says how far they are apart.
        let frame = !(chain.plain && tag == "sld");
        let mut stated = chained.clone();
        for (paragraph, own) in stated.3.paragraphs.iter_mut().zip(&own.paragraphs) { if own.unspaced(&parents) { paragraph.line_spacing = None; } }
        // Neither `plain` nor a text whose paragraphs are not those of the model tells where nobody states a line spacing.
        let spaced = own.spaced(&text, plain, &parents);
        if autofit.is_none() && same(&text, plain, &stated, frame) && settled(&text, &spaced, &parents.looks) {
            if spaced == *plain { return None; }
            chained = spaced;
        } else if chained.3.paragraphs.is_empty() { chained = own.spaced(&text, &chained, &parents); }
        crate::reading::touch();
        if tag != "sld" { self.design_differs.set(true); }
        Some(chained)
    }
}

/// Whether a text is as AISlide writes one that takes its whole style from its layout: it states nothing but languages and hyperlinks.
fn states_nothing(body: Node<'_, '_>) -> bool {
    let plain = |node: Node<'_, '_>| node.attributes().len() == 0 && !node.children().any(|node| node.is_element());
    child(body, A, "bodyPr").is_none_or(plain) && child(body, A, "lstStyle").is_none_or(plain) && body.children().filter(|node| node.has_tag_name((A, "p"))).all(|paragraph| {
        paragraph.children().filter(|node| node.is_element()).all(|run| run.has_tag_name((A, "r")) && child(run, A, "rPr").is_none_or(|node| node.attributes().all(|attribute| attribute.name() == "lang") && node.children().filter(|node| node.is_element()).all(|node| node.has_tag_name((A, "hlinkClick")))))
    })
}

fn text_changed(old: Option<&Element>, new: &Element) -> bool {
    match (old.and_then(Frame::of), Frame::of(new)) { (_, None) => false, (None, Some(_)) => true, (Some(old), Some(new)) => old != new }
}

/// Opens the values of a paragraph that it had from its parents, for a text that gets other ones. `look` is what they gave its level. `own` is
/// what the file states for it, where the paragraph is still as it was read: that is no value of the parents, even where both are the same.
fn follow(paragraph: &mut RichParagraph, own: Option<&OwnParagraph>, look: &Look) {
    let states = |stated: fn(&Level) -> bool| own.is_some_and(|own| stated(&own.own));
    let spacing = |value: Option<Spacing>| value.unwrap_or(Spacing::Points(0));
    if paragraph.alignment == Some(look.alignment) && !states(|own| own.alignment.is_some()) { paragraph.alignment = None; }
    let marker = match paragraph.bullet {
        Some(Bullet::None) => Some(Marker::None),
        Some(Bullet::Bullet) => Some(Marker::Character(paragraph.bullet_character.clone().unwrap_or_else(|| DOT.into()))),
        Some(Bullet::Numbered) => Some(Marker::Number { numbering: paragraph.numbering.clone().unwrap_or_else(|| "arabicPeriod".into()), start: paragraph.number_start.unwrap_or(1) }),
        None => None,
    };
    if paragraph.bullet_color.is_some() && paragraph.bullet_color == look.marker_color && !states(|own| own.marker_color.is_some()) { paragraph.bullet_color = None; }
    if marker.as_ref() == Some(&look.marker) && !states(|own| own.marker.is_some()) { paragraph.bullet = None; paragraph.bullet_character = None; paragraph.numbering = None; paragraph.number_start = None; }
    if paragraph.margin_left.is_some_and(|margin| same_length(margin, look.margin)) && !states(|own| own.margin.is_some()) { paragraph.margin_left = None; }
    if paragraph.indent.is_some_and(|indent| same_length(indent, look.indent)) && !states(|own| own.indent.is_some()) { paragraph.indent = None; }
    if same_spacing(paragraph.line_spacing, look.line) && !states(|own| own.line.is_some()) { paragraph.line_spacing = None; }
    if same_spacing(paragraph.space_before, Some(spacing(look.before))) && !states(|own| own.before.is_some()) { paragraph.space_before = None; }
    if same_spacing(paragraph.space_after, Some(spacing(look.after))) && !states(|own| own.after.is_some()) { paragraph.space_after = None; }
    if paragraph.tabs == look.tabs && !states(|own| own.tabs.is_some()) { paragraph.tabs = Vec::new(); }
    let count = paragraph.runs.len();
    for (index, run) in paragraph.runs.iter_mut().enumerate() {
        let own = own.filter(|own| own.runs.len() == count).map(|own| &own.runs[index].own.style);
        macro_rules! open { ($($field:ident),*) => { $(if run.style.$field == look.run.$field && own.is_none_or(|own| own.$field.is_none()) { run.style.$field = None; })* }; }
        open!(bold, italic, underline, color, font_family);
        if same_size(run.style.font_size, look.run.font_size) && own.is_none_or(|own| own.font_size.is_none()) { run.style.font_size = None; }
    }
}

/// The slide of `deck` that `slide` was before an edit, or the one that it was copied from.
pub(crate) fn source<'a>(deck: &'a Deck, slide: &Slide) -> Option<&'a Slide> {
    deck.slides.iter().find(|before| before.id == slide.id).or_else(|| deck.slides.iter().find(|before| Some(&before.id) == slide.native_source_id.as_ref()))
}

/// Runs `change` on every element, those of groups included.
pub(crate) fn visit(elements: &mut [Element], change: &mut impl FnMut(&mut Element) -> Result<()>) -> Result<()> {
    for element in elements {
        change(element)?;
        if let Element::Group { children, .. } = element { visit(children, change)?; }
    }
    Ok(())
}
