//! The scale with which PowerPoint shrinks a text that does not fit its frame (`a:normAutofit`). PowerPoint finds it while someone edits the
//! text, and stores it with the text. The model keeps the sizes that the text states, and whatever draws, measures or checks a text goes by
//! `drawn`. An edit that changes how much room a text needs gives it the next scale (`refit`), as PowerPoint would. A text that shows in its
//! own sizes has the scale `Autofit::FULL` as long as it is one that PowerPoint shrinks.

use crate::{model::{Deck, Element, PlaceholderKind, Slide, TextFormat, element_list}, native::{A, child}, rich_text::{RichParagraph, RichRun, RunStyle}, Error, Result};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeMap};

const WHOLE: u32 = 100_000;
/// PowerPoint shrinks a text in steps of 7.5% and stops at a quarter of its size.
const STEP: u32 = 7_500;
const SMALLEST: u32 = 25_000;
/// How much higher than here PowerPoint may set the lines of a text.
const LINES: f64 = 1.25;

/// In thousandths of a percent, as the file has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Autofit {
    /// What the sizes of the text are multiplied with.
    pub font_scale: u32,
    /// What a line spacing in percent loses.
    #[serde(default)]
    pub line_reduction: u32,
}

impl Autofit {
    /// The scale of a text that PowerPoint shrinks as soon as it does not fit its frame, and that still fits.
    pub(crate) const FULL: Self = Self { font_scale: WHOLE, line_reduction: 0 };

    pub(crate) fn validate(&self) -> Result<()> {
        if !(1_000..=WHOLE).contains(&self.font_scale) || self.line_reduction > 90_000 { return Err(Error::Invalid("autofit requires font_scale 1000..100000 and line_reduction 0..90000 (thousandths of a percent)".into())); }
        Ok(())
    }

    /// The scale that the body of a text states, or nothing where PowerPoint does not shrink the text.
    pub(crate) fn read(body: roxmltree::Node<'_, '_>) -> Option<Self> {
        let node = child(body, A, "bodyPr").and_then(|node| child(node, A, "normAutofit"))?;
        let value = |name: &str, default: u32| crate::text_styles::percentage(node, name).unwrap_or(i64::from(default));
        Some(Self { font_scale: value("fontScale", WHOLE).clamp(1_000, i64::from(WHOLE)) as u32, line_reduction: value("lnSpcReduction", 0).clamp(0, 90_000) as u32 })
    }

    /// The attributes of `a:normAutofit`.
    pub(crate) fn attributes(&self) -> impl Iterator<Item = (&'static str, u32)> {
        [("fontScale", self.font_scale, WHOLE), ("lnSpcReduction", self.line_reduction, 0)].into_iter().filter(|(_, value, default)| value != default).map(|(name, value, _)| (name, value))
    }
}

impl TextFormat {
    /// What the sizes of the text are drawn with.
    pub(crate) fn font_scale(&self) -> f64 { self.autofit.map_or(1.0, |fit| f64::from(fit.font_scale) / f64::from(WHOLE)) }

    /// What a line spacing in percent loses, as a part of the size of the text.
    pub(crate) fn line_reduction(&self) -> f64 { self.autofit.map_or(0.0, |fit| f64::from(fit.line_reduction) / f64::from(WHOLE)) }
}

fn format(element: &Element) -> Option<&TextFormat> { match element { Element::Text { format, .. } | Element::Shape { format, .. } => Some(format), _ => None } }

/// Whether a text has sizes or lines that `drawn` has to work out. Only paragraphs have a line spacing.
fn shrunk(element: &Element) -> bool { format(element).is_some_and(|format| format.autofit.is_some_and(|fit| fit.font_scale < WHOLE || fit.line_reduction > 0 && format.paragraphs.is_empty())) }

/// A text in the sizes that it shows. Its lines lose their part of the spacing where they are set (`rich_text::paragraph_metrics`).
pub(crate) fn drawn(element: &Element) -> Cow<'_, Element> {
    match element {
        Element::Group { children, .. } if element_list(children).into_iter().any(shrunk) => {
            let mut result = element.clone();
            if let Element::Group { children, .. } = &mut result { for child in children { *child = drawn(child).into_owned(); } }
            Cow::Owned(result)
        }
        _ if shrunk(element) => {
            let mut result = element.clone();
            if let Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. } = &mut result { shrink(text, font_size, format); }
            Cow::Owned(result)
        }
        _ => Cow::Borrowed(element),
    }
}

fn shrink(text: &str, size: &mut f64, format: &mut TextFormat) {
    let scale = format.font_scale();
    let mut paragraphs = crate::rich_text::shown(text, format);
    for paragraph in &mut paragraphs {
        // The indents of a list do not shrink with it. Those that the model derives from the size are worked out before.
        let (margin, indent) = crate::rich_text::paragraph_indents(paragraph, format, *size);
        if (margin, indent) != (0, 0) { paragraph.margin_left = Some(margin); paragraph.indent = Some(indent); }
        for run in &mut paragraph.runs { run.style.font_size = Some((run.style.font_size.unwrap_or(*size) * scale).max(1.0)); }
    }
    format.paragraphs = paragraphs;
    *size = (*size * scale).max(8.0);
    if let Some(fit) = &mut format.autofit { fit.font_scale = WHOLE; }
}

/// Whether an edit changed how much room a text needs or has: its words, their sizes and fonts, its paragraphs, or its frame.
pub(crate) fn resized(old: &Element, new: &Element) -> bool {
    let room = |element: &Element| -> Option<(f64, f64, f64, bool, String, TextFormat)> {
        let (Element::Text { text, font_size, bold, format, width, height, .. } | Element::Shape { text, font_size, bold, format, width, height, .. }) = element else { return None };
        let run = |run: RichRun| RichRun { style: RunStyle { color: None, underline: None, highlight: None, language: None, alternative_language: None, ..run.style }, ..run };
        let paragraphs = crate::rich_text::paragraphs(text, format).into_iter().map(|paragraph| RichParagraph { alignment: None, bullet_color: None, runs: paragraph.runs.into_iter().map(run).collect(), ..paragraph }).collect();
        let format = TextFormat { paragraphs, underline: false, alignment: Default::default(), vertical: Default::default(), hyperlink: None, placeholder: None, inherit_layout: false, autofit: None, ..format.clone() };
        Some((*width, *height, *font_size, *bold, text.clone(), format))
    };
    room(old) != room(new)
}

/// Gives a text that PowerPoint shrinks, and that an edit changed, the scale that fits it now. `before` is the deck before the edit. A scale
/// that the edit itself gave stays, and so does that of a text with fields, whose words change without an edit.
pub(crate) fn refit(before: &Deck, after: &mut Deck) {
    let mut scales = Vec::new();
    for (index, slide) in after.slides.iter().enumerate() {
        let Some(source) = crate::text_styles::source(before, slide) else { continue };
        let old: BTreeMap<_, _> = element_list(&source.elements).into_iter().map(|element| (element.bounds().0, element)).collect();
        for element in element_list(&slide.elements) {
            let Some(old) = old.get(element.bounds().0) else { continue };
            let Some(fit) = format(element).and_then(|format| format.autofit) else { continue };
            if format(old).and_then(|format| format.autofit) != Some(fit) || crate::fields::has_fields(element) || !resized(old, element) { continue; }
            scales.push((index, element.bounds().0.to_owned(), next(after, slide, old, element, fit)));
        }
    }
    for (index, id, fit) in scales {
        let _ = crate::text_styles::visit(&mut after.slides[index].elements, &mut |element| {
            if element.bounds().0 == id { set(element, fit); }
            Ok(())
        });
    }
}

fn set(element: &mut Element, fit: Autofit) { if let Element::Text { format, .. } | Element::Shape { format, .. } = element { format.autofit = Some(fit); } }

/// The largest step with which the new text takes no more of its frame than the old one did. PowerPoint found that this much fits, and it
/// does not set its lines exactly as AISlide does, so the old text is a better measure than the frame alone. A text that takes much less
/// than its frame was not shrunk for its frame, and one that has the smallest step or none may not have fitted it: there the frame counts,
/// with what the lines of PowerPoint may take more than these. Where no step fits, as with an exact line spacing, which has no scale, a text
/// is not made smaller for nothing.
fn next(deck: &Deck, slide: &Slide, old: &Element, new: &Element, fit: Autofit) -> Autofit {
    let room = |element: &Element| element.content_frame()[3];
    let scaled = |fit: Autofit| { let mut element = new.clone(); set(&mut element, fit); element };
    let measure = |elements: &[&Element]| -> Vec<Option<f64>> { crate::layout::text_extents(deck, slide, elements).into_iter().map(|extent| extent.map(|(_, height)| height)).collect() };
    // Without fonts nothing can be measured, and the scale stays.
    let [Some(before), Some(full)] = measure(&[old, &scaled(Autofit::FULL)])[..] else { return fit };
    let fitted = (SMALLEST + 1..WHOLE).contains(&fit.font_scale) || before <= room(old) + 0.5;
    let limit = if fitted { before * room(new) / room(old).max(1.0) } else { 0.0 }.max(room(new) / LINES);
    if full <= limit + 0.5 { return Autofit::FULL; }
    // With the size PowerPoint takes from the space between the lines, but for a title.
    let title = format(new).and_then(|format| format.placeholder.as_ref()).is_some_and(|placeholder| placeholder.kind == PlaceholderKind::Title);
    let line_reduction = |scale: u32| if fit != Autofit::FULL { fit.line_reduction } else if title { 0 } else if scale > 85_000 { 10_000 } else { 20_000 };
    let mut steps: Vec<u32> = (SMALLEST..WHOLE).step_by(STEP as usize).chain([fit.font_scale].into_iter().filter(|scale| *scale < WHOLE)).collect();
    steps.sort_unstable(); steps.dedup(); steps.reverse();
    let steps: Vec<_> = steps.into_iter().map(|font_scale| Autofit { font_scale, line_reduction: line_reduction(font_scale) }).collect();
    let elements: Vec<_> = steps.iter().map(|fit| scaled(*fit)).collect();
    let heights = measure(&elements.iter().collect::<Vec<_>>());
    let lowest = heights.iter().flatten().copied().fold(full, f64::min);
    std::iter::once((Autofit::FULL, Some(full))).chain(steps.into_iter().zip(heights)).find(|(_, height)| height.is_some_and(|height| height <= limit.max(lowest) + 0.5)).map_or(fit, |(fit, _)| fit)
}
