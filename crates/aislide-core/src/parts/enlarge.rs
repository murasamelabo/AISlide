//! Larger text for a part on a composed slide. Most presets draw their text at one size, whatever room they get: right for a part on a canvas of
//! its own, and small beside the text of a slide, in boxes that then stand half empty.
//!
//! The part is drawn once more for a smaller frame, and that drawing is enlarged to the frame of the part. Text, icons, margins and lines grow
//! together, and each preset arranges the larger text by its own rules. The drawing counts only when nothing in it has to give way: no text is
//! smaller or divided worse than in the usual drawing or runs into something, headings still stand out, and no picture loses its size. Else a
//! smaller step is tried, and in the end the part stays as large as its preset draws it. The lines of its texts then end where those of the slide
//! around it do: at a pause.
use super::{boxes, clearance::Clearance, create_located, process::{FLOW_LABEL_SIZE, STEP_SIZE}, state::resize_canvas, with_text_hint, PartData, PartFailure, PartFit, PartLayout, PartSpec, TextHint, TextLocations};
use crate::{composition_rhythm::{free, poor_ends, settle}, design::Theme, model::{element_list, Element}, Result};
use std::{cell::Cell, collections::{BTreeMap, HashMap}};

/// Steps in which the larger sizes are tried, in pixels.
const STEP: f64 = 2.0;
/// The least gain in pixels that is worth another drawing.
const GAIN: f64 = 1.0;
/// Icons, lines and margins grow with the text. Beyond this factor they look coarse.
const MOST: f64 = 1.75;
/// The part of its usual width and height that a picture keeps. A screenshot is looked at before its remarks are read.
const PICTURE: f64 = 0.85;
/// A name in a diagram that is too long for its box may be that much smaller than the names beside it.
const LOWERED: f64 = 0.85;
/// The title of the part may become as large as this multiple of the text of the slide, and stays below the title of the slide.
const TITLE: f64 = 1.35;
/// How much larger than the text below it a heading stays that was larger before.
const HEADING: f64 = 1.08;
/// How large the names of an agenda are against the text of the slide when nothing explains them: all of it is headings.
const NAMES: f64 = 1.2;
/// The part of its usual size, against that of the main text, that any other text keeps: a number in its disc must not get lost beside it.
const SHARE: f64 = 0.7;

/// `create_located` with text up to `limit` px where the part has room for that, and with lines that end like those of the slide around it.
pub(crate) fn create(id: &str, spec: &PartSpec, theme: &Theme, limit: Option<f64>) -> std::result::Result<(Element, TextLocations), PartFailure> {
    let mut drawn = boxes::beside_text(limit, || create_located(id, spec, theme));
    let (Some(limit), Some(layout)) = (limit, &spec.layout) else { return drawn; };
    // An arranged diagram has chosen its boxes, the size of its text and the ends of its lines together.
    if matches!(&spec.data, PartData::Diagram { graph } if graph.arranged) { return drawn; }
    let limit = if matches!(&spec.data, PartData::Agenda { items, .. } if items.iter().all(|item| item.detail.trim().is_empty())) { limit * NAMES } else { limit };
    let mut poor = match &mut drawn { Ok((usual, _)) => end_lines(usual, theme, 1.0)?, Err(_) => usize::MAX };
    // The boxes of some diagrams get smaller with their frame until names are divided or do not fit at all. Planned for their text they hold it.
    if let Some(hint) = planned(spec, layout, 1.0).filter(|_| poor > 0) {
        if let Ok((mut other, locations)) = with_text_hint(Some(hint), || create_located(id, spec, theme)) {
            keep_labels(&mut other, FLOW_LABEL_SIZE * hint.horizontal.min(hint.vertical).max(1.0));
            let left = end_lines(&mut other, theme, LOWERED)?;
            if left < poor && drawn.as_ref().map_or(true, |(usual, _)| alike(usual, &other) && !smaller(&texts(usual), &texts(&other), 1.0)) {
                drawn = Ok(match drawn { Ok((usual, known)) => { take_names(&usual, &mut other); (other, known) } Err(_) => (other, locations) });
                poor = left;
            }
        }
    }
    let (usual, locations) = drawn?;
    // A chart takes the size of its text from its frame already.
    if one_size(&spec.data) && !boxes::native(spec) && !element_list(std::slice::from_ref(&usual)).iter().any(|element| matches!(element, Element::Chart { .. })) {
        let texts = texts(&usual);
        if let Some(size) = main_size(&texts) {
            let title = locations.iter().find(|(_, location)| location.pointer == "/title").and_then(|(id, _)| texts.iter().find(|text| text.id == id)).map_or(0.0, |text| text.size);
            let most = if title > 0.0 { MOST.min(limit * TITLE / title) } else { MOST };
            let known = Usual { element: &usual, poor, clear: Clearance::of(&usual, theme, map(spec))? };
            let mut target = limit.min(size * most);
            let mut best: Option<(f64, Element)> = None;
            // In a tight frame the text gives up a part of its growth again, so a smaller step can give larger text.
            while target >= best.as_ref().map_or(size + STEP, |(reached, _)| *reached) - 0.01 {
                // A size that cannot be drawn is no reason to refuse the part.
                if let Ok(Some(larger)) = redrawn(id, spec, layout, theme, &known, target / size) {
                    let reached = main_size(&self::texts(&larger)).unwrap_or(0.0);
                    if reached >= best.as_ref().map_or(size + GAIN, |(known, _)| known + 0.01) { best = Some((reached, larger)); }
                }
                target -= STEP;
            }
            if let Some((_, larger)) = best { return Ok((larger, locations)); }
        }
    }
    Ok((usual, locations))
}

/// Whether a preset draws its text at one size and the author asked for no other. A preset that chooses the size from its frame is not here:
/// it has chosen the largest one that suits it.
fn one_size(data: &PartData) -> bool {
    match data {
        PartData::IconCards { body_size, .. } | PartData::IconRows { body_size, .. } | PartData::ShiftRows { body_size, .. } | PartData::StepCards { body_size, .. }
        | PartData::RailSteps { body_size, .. } | PartData::FactColumns { body_size, .. } | PartData::Agenda { body_size, .. } | PartData::ScreenshotCallouts { body_size, .. } => body_size.is_none(),
        PartData::ComparisonPanels { panels, .. } => panels.iter().all(|panel| panel.body_size.is_none()),
        PartData::Diagram { graph } => !crate::graphs::chosen_sizes(graph),
        PartData::OpenSteps { .. } | PartData::Roadmap { .. } | PartData::IconColumns { .. } | PartData::ImageColumns { .. } | PartData::KpiCards { .. } | PartData::BulletGraphs { .. }
        | PartData::Variance { .. } | PartData::HarveyMatrix { .. } | PartData::Heatmap { .. } | PartData::Raci { .. } | PartData::RiskMatrix { .. } | PartData::Fishbone { .. }
        | PartData::Swimlane { .. } | PartData::Sequence { .. } | PartData::Sankey { .. } | PartData::Journey { .. } | PartData::Architecture { .. } | PartData::Items { .. }
        | PartData::Tree { .. } | PartData::Network { .. } | PartData::Matrix { .. } | PartData::Groups { .. } | PartData::Timeline { .. } | PartData::Map { .. } => true,
        _ => false,
    }
}

/// A piece of text of one size.
struct Piece<'a> { id: &'a str, size: f64, bold: bool, length: usize }

/// The texts of a drawing in the order they are drawn, with one entry for each run and each cell.
fn texts(element: &Element) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    for element in element_list(std::slice::from_ref(element)) {
        match element {
            Element::Text { id, text, font_size, bold, format, .. } | Element::Shape { id, text, font_size, bold, format, .. } => {
                let length = |text: &str| text.trim().chars().count();
                if format.paragraphs.is_empty() { if length(text) > 0 { pieces.push(Piece { id, size: *font_size, bold: *bold, length: length(text) }); } }
                else { pieces.extend(format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter(|run| length(&run.text) > 0).map(|run| Piece { id, size: run.style.font_size.unwrap_or(*font_size), bold: run.style.bold.unwrap_or(*bold), length: length(&run.text) })); }
            }
            Element::Table { id, rows, font_size, .. } => pieces.extend(rows.iter().flatten().filter(|cell| !cell.trim().is_empty()).map(|cell| Piece { id, size: *font_size, bold: false, length: cell.trim().chars().count() })),
            _ => {}
        }
    }
    pieces
}

/// The size that most characters have, and of two such sizes the larger one.
fn main_size(texts: &[Piece<'_>]) -> Option<f64> {
    let mut lengths: BTreeMap<i64, usize> = BTreeMap::new();
    for text in texts { *lengths.entry(hundredths(text.size)).or_default() += text.length; }
    lengths.into_iter().max_by_key(|(size, length)| (*length, *size)).map(|(size, _)| size as f64 / 100.0)
}

/// Gives texts that had one size in the usual drawing one size again: the least of theirs.
fn level(usual: &[Piece<'_>], element: &mut Element) {
    let mut least: BTreeMap<i64, f64> = BTreeMap::new();
    for (before, after) in usual.iter().zip(texts(element)) { least.entry(hundredths(before.size)).and_modify(|size| *size = size.min(after.size)).or_insert(after.size); }
    set_sizes(element, &mut usual.iter().map(|before| least[&hundredths(before.size)]));
}

/// Sets the sizes of the texts in the order of `texts`.
fn set_sizes(element: &mut Element, sizes: &mut impl Iterator<Item = f64>) {
    match element {
        Element::Group { children, .. } => for child in children { set_sizes(child, sizes); },
        Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. } => {
            if format.paragraphs.is_empty() { if !text.trim().is_empty() { *font_size = sizes.next().unwrap_or(*font_size); } }
            else {
                for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| !run.text.trim().is_empty()) {
                    let Some(size) = sizes.next() else { return };
                    if let Some(own) = &mut run.style.font_size { *own = size; } else { *font_size = size; }
                }
            }
        }
        Element::Table { rows, font_size, .. } => for cell in rows.iter().flatten() { if !cell.trim().is_empty() { *font_size = sizes.next().unwrap_or(*font_size); } },
        _ => {}
    }
}

fn hundredths(size: f64) -> i64 { (size * 100.0).round() as i64 }

/// Whether the texts of a drawing keep their order when they get `factor` times as large: none is smaller than it was, a heading stays larger
/// than the text that follows it, or loses nothing against it where weight alone sets it apart, and nothing gets lost beside the main text.
fn ordered(before: &[Piece<'_>], after: &[Piece<'_>], factor: f64) -> bool {
    let (Some(usual), Some(main)) = (main_size(before), main_size(after)) else { return false };
    before.len() == after.len()
        && before.iter().zip(after).all(|(before, after)| after.size * factor >= before.size * 0.99 && after.size / main >= SHARE * (before.size / usual).min(1.0))
        && before.windows(2).zip(after.windows(2)).all(|(before, after)| {
            let heads = before[0].size >= before[1].size || before[0].bold && !before[1].bold;
            !heads || after[0].size >= after[1].size * HEADING.min(before[0].size / before[1].size) * 0.99
        })
}

/// Whether a text is smaller than it was, by more than `allowance` makes up for.
fn smaller(before: &[Piece<'_>], after: &[Piece<'_>], allowance: f64) -> bool { before.len() != after.len() || before.iter().zip(after).any(|(before, after)| after.size * allowance < before.size - 0.01) }

/// The drawing that a larger one has to match.
struct Usual<'a> {
    element: &'a Element,
    /// How many of its lines end badly.
    poor: usize,
    clear: Clearance,
}

/// The part with all of its text `factor` times as large, or `None` where something had to give way for that.
fn redrawn(id: &str, spec: &PartSpec, layout: &PartLayout, theme: &Theme, known: &Usual<'_>, factor: f64) -> Result<Option<Element>> {
    let usual = known.element;
    let mut reduced = spec.clone();
    reduced.layout = Some(PartLayout { width: layout.width / factor, height: layout.height / factor, ..layout.clone() });
    let hint = planned(spec, layout, factor);
    let Ok((mut element, _)) = with_text_hint(hint, || with_good_ends(|| create_located(id, &reduced, theme))) else { return Ok(None) };
    if !alike(usual, &element) || texts(usual).len() != texts(&element).len() { return Ok(None); }
    let pictures = |element: &Element| element_list(std::slice::from_ref(element)).into_iter().filter(|element| matches!(element, Element::Picture { .. })).map(|picture| { let (_, _, _, width, height) = picture.bounds(); [width, height] }).collect::<Vec<_>>();
    if pictures(usual).iter().flatten().zip(pictures(&element).iter().flatten()).any(|(before, after)| after * factor < before * PICTURE) { return Ok(None); }
    if let Some(hint) = hint {
        // The engine of these diagrams lowers a name that is a little too long for its box. Its text still gets larger than it was.
        let lowered = factor.min(1.0 / LOWERED);
        keep_labels(&mut element, FLOW_LABEL_SIZE * (hint.horizontal.min(hint.vertical) * factor).max(1.0));
        if end_lines(&mut element, theme, 1.0 / lowered)? > known.poor || smaller(&texts(usual), &texts(&element), lowered) { return Ok(None); }
    } else {
        level(&texts(usual), &mut element);
        if end_lines(&mut element, theme, 1.0)? > known.poor || !ordered(&texts(usual), &texts(&element), factor) { return Ok(None); }
    }
    take_names(usual, &mut element);
    resize_canvas(&mut element, layout.width, layout.height)?;
    if let Element::Group { width, height, .. } = &mut element { *width = layout.width; *height = layout.height; }
    Ok((super::layout_overflow(&element, theme)?.is_none() && known.clear.kept_by(&Clearance::of(&element, theme, map(spec))?)).then_some(element))
}

fn map(spec: &PartSpec) -> bool { matches!(spec.data, PartData::Map { .. }) }

thread_local! { static GOOD_ENDS: Cell<bool> = const { Cell::new(false) }; }

struct RestoreGoodEnds(bool);
impl Drop for RestoreGoodEnds { fn drop(&mut self) { GOOD_ENDS.with(|current| current.set(self.0)); } }

/// Runs `render` for a drawing whose lines are moved to good ends afterwards.
fn with_good_ends<T>(render: impl FnOnce() -> T) -> T {
    let _restore = RestoreGoodEnds(GOOD_ENDS.with(|current| current.replace(true)));
    render()
}

/// The least height that the texts `ids` leave free when their lines end well, which can take one line more. Cards close up to their texts, and
/// without this they would close up to a text whose last line is still missing. Infinite in every drawing but the larger ones that are tried here.
pub(super) fn slack(element: &Element, theme: &Theme, ids: &[String]) -> Result<f64> {
    let mut least = f64::INFINITY;
    if !GOOD_ENDS.with(Cell::get) { return Ok(least); }
    for text in element_list(std::slice::from_ref(element)).into_iter().filter(|element| ids.iter().any(|id| id == element.bounds().0)) { least = least.min(free(text, theme)?); }
    Ok(least)
}

/// What a diagram that plans its boxes and labels for the text that they get has to know: the size of the text, and by how much the drawing is
/// made smaller for its frame while that text stays as it is.
fn planned(spec: &PartSpec, layout: &PartLayout, factor: f64) -> Option<TextHint> {
    if !matches!(spec.data, PartData::Swimlane { .. } | PartData::Architecture { .. }) { return None; }
    let [across, down] = [layout.width / 1152.0, layout.height / if layout.show_title { 512.0 } else { 424.0 }].map(|scale| scale / factor);
    let [horizontal, vertical] = if layout.fit == PartFit::Contain { [across.min(down); 2] } else { [across, down] };
    Some(TextHint { floor: STEP_SIZE, line_spacing: 1.15, paragraph_spacing: 0.0, horizontal, vertical })
}

/// The names of flows and relations were planned with room for the fit of the drawing. They go back to `size`, that of the usual one.
fn keep_labels(element: &mut Element, size: f64) {
    match element {
        Element::Group { children, .. } => for child in children { keep_labels(child, size); },
        Element::Text { font_size, format, .. } if format.paragraphs.is_empty() => *font_size = font_size.min(size),
        _ => {}
    }
}

/// Ends the lines of the texts in a drawing where a reader would pause, as far as wider margins do that, and counts those that still end badly. A
/// text may get smaller for a good end, down to `least` times its size.
pub(super) fn end_lines(element: &mut Element, theme: &Theme, least: f64) -> Result<usize> {
    if let Element::Group { children, .. } = element {
        let mut left = 0;
        for child in children { left += end_lines(child, theme, least)?; }
        return Ok(left);
    }
    if poor_ends(element, theme)? == 0 { return Ok(0); }
    let drawn = element.clone();
    let mut fewest = settle(element, theme)?;
    let mut share = 1.0;
    while fewest > 0 && share > least {
        share = (share - 0.05).max(least);
        let mut lower = drawn.clone();
        scale(&mut lower, share);
        let left = settle(&mut lower, theme)?;
        if left < fewest { *element = lower; fewest = left; }
    }
    Ok(fewest)
}

/// Makes all of a text `share` times as large.
fn scale(element: &mut Element, share: f64) {
    let (Element::Text { font_size, format, .. } | Element::Shape { font_size, format, .. }) = element else { return };
    *font_size *= share;
    for size in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter_map(|run| run.style.font_size.as_mut()) { *size *= share; }
}

/// Whether two drawings consist of the same pieces.
fn alike(one: &Element, other: &Element) -> bool {
    let (one, other) = (element_list(std::slice::from_ref(one)), element_list(std::slice::from_ref(other)));
    one.len() == other.len() && one.iter().zip(&other).all(|(one, other)| std::mem::discriminant(*one) == std::mem::discriminant(*other))
}

/// Gives the pieces of `element` the names of those in the usual drawing. Everything else that knows a part finds them by the names that its
/// definition gives them.
fn take_names(usual: &Element, element: &mut Element) {
    let names: HashMap<String, String> = element_list(std::slice::from_ref(&*element)).iter().zip(element_list(std::slice::from_ref(usual))).map(|(other, one)| (other.bounds().0.to_owned(), one.bounds().0.to_owned())).collect();
    rename(element, &names);
}

fn rename(element: &mut Element, names: &HashMap<String, String>) {
    let known = |id: &mut String| if let Some(name) = names.get(id.as_str()) { *id = name.clone(); };
    match element {
        Element::Connector { id, start, end, .. } => { known(id); for connection in [start, end].into_iter().flatten() { known(&mut connection.element_id); } }
        Element::Group { id, children, .. } => { known(id); for child in children { rename(child, names); } }
        Element::Text { id, .. } | Element::Rect { id, .. } | Element::Polygon { id, .. } | Element::Shape { id, .. } | Element::Table { id, .. } | Element::Chart { id, .. } | Element::Picture { id, .. } => known(id),
    }
}
