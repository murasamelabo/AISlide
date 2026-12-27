use crate::{design::Design, layout_patterns::Canvas, model::{Deck, Element, validate_deck}, native::{P, child}, package::Package, pptx::parse, Error, Result};
use serde::{Deserialize, Serialize};

const NS: &str = "urn:aislide:canvas:1";

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResizeMode { Scale, Keep }

pub fn validate_size(width: u32, height: u32) -> Result<()> {
    if !(320..=4096).contains(&width) || !(320..=4096).contains(&height) {
        return Err(Error::Limit("page dimensions must each be 320..4096".into()));
    }
    Ok(())
}

pub fn resize(mut deck: Deck, width: u32, height: u32, mode: ResizeMode) -> Result<Deck> {
    validate_deck(&deck)?;
    validate_size(width, height)?;
    let factors = (f64::from(width) / f64::from(deck.width), f64::from(height) / f64::from(deck.height));
    let canvas = (f64::from(width), f64::from(height));
    let scale = matches!(mode, ResizeMode::Scale);
    // Keep is about the content of the slides. The masters and layouts stay as they are too while they fit. Where an element of one does not,
    // nobody can move it out of the way first: they all follow the canvas, and with them the placeholders of slides that have no place of
    // their own but take the one of their layout.
    let templates = scale || deck.design.as_ref().is_some_and(|design| design.masters.iter().map(|master| &master.elements)
        .chain(design.layouts.iter().map(|layout| &layout.elements)).flatten().any(|element| !fits(element, canvas)));
    // The date, the footer and the number of a slide go along with their layout, and make room for its content on the new page again.
    let (added, own) = if templates { (crate::fields::added(&deck), crate::fields::placed(&deck)) } else { Default::default() };
    let mut fields = if templates { crate::fields::step_back(&mut deck)? } else { Default::default() };
    fields.templates.extend(own);
    if let Some(design) = deck.design.as_mut().filter(|_| templates) {
        let before = design.clone();
        scale_templates(design, factors, factors.0.min(factors.1), least_run);
        crate::design_presets::settle_resized(design, &before, (deck.width, deck.height), (width, height))?;
        fields.templates.extend(crate::fields::settle_added(design, &mut deck.slides, &added, canvas, false));
    }
    for slide in &mut deck.slides {
        for element in &mut slide.elements {
            let inherits = templates && matches!(element, Element::Text { format, .. } if format.inherit_layout);
            if inherits { scale_held(std::slice::from_mut(element), factors); }
            else if scale { scale_elements(std::slice::from_mut(element), factors); say_in_words(std::slice::from_mut(element)); }
        }
        let outside: Vec<_> = slide.elements.iter().filter(|element| !scale && !fits(element, canvas)).collect();
        if let Some((id, x, y, element_width, element_height)) = outside.first().map(|element| element.bounds()) {
            let others = if outside.len() > 1 { format!(", and neither do {} more of its elements", outside.len() - 1) } else { String::new() };
            return Err(Error::Invalid(format!("resize_canvas keep leaves slide elements where they are, but slide {} element {id} (x {}, y {}, {}x{}) does not fit the new {width}x{height} canvas{others}; move or resize it first (a managed part with update_part and a new layout), or use mode scale, which scales the slides with the canvas", slide.id, number(x), number(y), number(element_width), number(element_height))));
        }
        for root in &slide.elements {
            let Some((id, (size, at, sizes, range))) = crate::model::element_list(std::slice::from_ref(root)).into_iter().filter(|_| scale).find_map(|element| unreadable_size(element).map(|size| (element.bounds().0, size))) else { continue; };
            let place = if id == root.bounds().0 { id.to_owned() } else { format!("{id} in {}", root.bounds().0) };
            return Err(Error::Invalid(format!("resize_canvas scale to {width}x{height} would give slide {} element {place} a font size of {}px{at}, and {sizes} must be {}-{}px; choose a canvas closer to {}x{}, change that size first, or use mode keep", slide.id, number(size), range.start(), range.end(), deck.width, deck.height)));
        }
    }
    deck.width = width; deck.height = height;
    if templates {
        crate::design::follow_layouts(&mut deck);
        crate::fields::step_aside_from(&mut deck, &fields);
    }
    validate_deck(&deck).map_err(|error| match error { Error::Invalid(message) => Error::Invalid(format!("resize_canvas to {width}x{height}: {message}")), other => other })?;
    Ok(deck)
}

/// Scales the masters and the layouts. `least` tells from each element before that how small its words may get.
fn scale_templates(design: &mut Design, factors: (f64, f64), uniform: f64, least: fn(&Element) -> f64) {
    for elements in design.masters.iter_mut().map(|master| &mut master.elements).chain(design.layouts.iter_mut().map(|layout| &mut layout.elements)) {
        for element in elements {
            let least = least(element);
            scale_elements_with_styles(std::slice::from_mut(element), factors, uniform);
            limit_font_sizes(std::slice::from_mut(element), least);
        }
    }
}

/// The sizes of the texts of the masters and the layouts.
fn template_sizes(design: &Design) -> std::collections::BTreeMap<(&str, &str), f64> {
    let parts = design.masters.iter().map(|master| (master.id.as_str(), &master.elements)).chain(design.layouts.iter().map(|layout| (layout.id.as_str(), &layout.elements)));
    parts.flat_map(|(part, elements)| crate::model::element_list(elements).into_iter().filter_map(move |element| match element {
        // At the ends of its range a size does not say what it would be without them.
        Element::Text { id, font_size, .. } if *font_size > *FONT_SIZES.start() && *font_size < *FONT_SIZES.end() => Some(((part, id.as_str()), *font_size)),
        _ => None,
    })).collect()
}

/// How many times as large as in the file (`read`) the texts of the masters and the layouts are by now because the page got another size. The pages do not tell:
/// after one of other proportions the texts are smaller on the old page too. So it is what most of the texts have in common, and on the old page all of them.
pub(crate) fn text_factor(read: &Design, now: &Design, same_page: bool) -> f64 {
    /// The file has sizes in hundredths of a point, so one can be off by half of that.
    const ROUNDED: f64 = 0.005 / 0.75;
    let (read, now) = (template_sizes(read), template_sizes(now));
    // Each factor with what it can be off by, which is least for the largest text.
    let mut factors: Vec<(f64, f64)> = now.iter().filter_map(|(text, size)| { let read = read.get(text)?; Some((size / read, 1e-6 + size / read * ROUNDED / read)) }).collect();
    factors.sort_by(|(one, _), (other, _)| one.total_cmp(other));
    // What more than half of them have stands in the middle.
    let Some(middle) = factors.get(factors.len() / 2).copied() else { return 1.0; };
    let same = |one: (f64, f64), other: (f64, f64)| (one.0 - other.0).abs() <= one.1 + other.1;
    let shared: Vec<(f64, f64)> = factors.iter().copied().filter(|factor| same(*factor, middle)).collect();
    let agreed = if same_page { shared.len() == factors.len() && shared.len() > 2 } else { shared.len() * 2 > factors.len() };
    let exact = shared.into_iter().min_by(|(_, one), (_, other)| one.total_cmp(other)).unwrap_or(middle);
    if agreed && !same(exact, (1.0, 0.0)) { exact.0 } else { 1.0 }
}

/// `text_factor` after an edit that has left the page as it was. An edit of one text says nothing about the page: as long as most of the texts have the size that
/// they had `before`, the others are as large as they were there.
pub(crate) fn text_factor_since(read: &Design, before: &Design, after: &Design, same_page: bool) -> f64 {
    let (was, now) = (template_sizes(before), template_sizes(after));
    let left = now.iter().filter(|(text, size)| was.get(*text) == Some(*size)).count();
    text_factor(read, if left * 2 > now.len() { before } else { after }, same_page)
}

/// The page for which presets, parts and new objects are made.
pub(crate) const USUAL: (u32, u32) = (1280, 720);

pub(crate) fn from_usual((width, height): (u32, u32)) -> (f64, f64) { (f64::from(width) / f64::from(USUAL.0), f64::from(height) / f64::from(USUAL.1)) }

/// Brings templates from the usual page to one of another size, as `resize` does.
pub(crate) fn fit_templates(design: &mut Design, page: (u32, u32)) {
    let factors = from_usual(page);
    if page != USUAL { scale_templates(design, factors, factors.0.min(factors.1), least_run); }
}

/// Brings slides that were made for the usual page to one of another size, as `fit_templates` does with templates.
pub(crate) fn fit_slides(deck: &mut Deck, page: (u32, u32)) {
    let factors = from_usual(page);
    if page != USUAL { for slide in &mut deck.slides { scale_held(&mut slide.elements, factors); } }
    (deck.width, deck.height) = page;
}

/// The deck on the usual page, as if it had come to its own from there. Sizes stop only at what a text can have, for the way back is to find them
/// again: `return_to` takes up what nobody has changed meanwhile.
pub(crate) fn to_usual(deck: &Deck) -> Deck {
    let (across, down) = from_usual((deck.width, deck.height));
    let (factors, uniform) = ((1.0 / across, 1.0 / down), 1.0 / across.min(down));
    let mut usual = deck.clone();
    (usual.width, usual.height) = USUAL;
    for slide in &mut usual.slides { scale_elements_with_styles(&mut slide.elements, factors, uniform); hold_font_sizes(&mut slide.elements, *RUN_SIZES.start()); }
    if let Some(design) = &mut usual.design { scale_templates(design, factors, uniform, |_| *RUN_SIZES.start()); }
    // Sizes are compared with those of the templates there, and 56 px must not come back as 56.00000000000001.
    let elements = usual.slides.iter_mut().map(|slide| &mut slide.elements);
    let templates = usual.design.iter_mut().flat_map(|design| design.masters.iter_mut().map(|master| &mut master.elements).chain(design.layouts.iter_mut().map(|layout| &mut layout.elements)));
    for elements in elements.chain(templates) { set_font_sizes(elements, &|size, _| (size * 1e6).round() / 1e6); }
    usual
}

/// Brings a deck back to the page of `own`, which `usual` shows on the usual page as it was before the change.
pub(crate) fn return_to(changed: &mut Deck, usual: &Deck, own: &Deck) -> Result<()> {
    let factors = from_usual((own.width, own.height));
    let back = |elements: &mut [Element], before: &[Element], own: &[Element], hold: fn(&mut [Element], f64)| -> Result<()> {
        for element in elements {
            let id = element.bounds().0;
            let find = |list: &[Element]| list.iter().find(|entry| entry.bounds().0 == id).cloned();
            let kept = match find(before) { Some(before) => serde_json::to_value(&before)? == serde_json::to_value(&*element)?, None => false };
            match find(own) {
                Some(own) if kept => *element = own,
                own => {
                    // Words that were smaller on this page than a frame can say may be so again.
                    let least = least_run(own.as_ref().unwrap_or(&*element));
                    scale_elements(std::slice::from_mut(element), factors);
                    hold(std::slice::from_mut(element), least);
                }
            }
        }
        Ok(())
    };
    (changed.width, changed.height) = (own.width, own.height);
    for ((slide, before), own) in changed.slides.iter_mut().zip(&usual.slides).zip(&own.slides) { back(&mut slide.elements, &before.elements, &own.elements, hold_font_sizes)?; }
    let Some(design) = &mut changed.design else { return Ok(()); };
    let (before, own) = (usual.design.clone().unwrap_or_default(), own.design.clone().unwrap_or_default());
    for master in &mut design.masters {
        let find = |list: &[crate::design::Master]| list.iter().find(|entry| entry.id == master.id).map(|entry| entry.elements.clone()).unwrap_or_default();
        let (before, own) = (find(&before.masters), find(&own.masters));
        back(&mut master.elements, &before, &own, limit_font_sizes)?;
    }
    for layout in &mut design.layouts {
        let find = |list: &[crate::design::SlideLayout]| list.iter().find(|entry| entry.id == layout.id).map(|entry| entry.elements.clone()).unwrap_or_default();
        let (before, own) = (find(&before.layouts), find(&own.layouts));
        back(&mut layout.elements, &before, &own, limit_font_sizes)?;
    }
    // One of the two may be as it was while the other one was made anew.
    crate::design::follow_layouts(changed);
    Ok(())
}

/// The sizes that a frame can say for its text.
const FONT_SIZES: std::ops::RangeInclusive<f64> = 8.0..=120.0;
/// A run may be larger than that, as a numeral is that fills its frame, and smaller, as an exponent is (`RunStyle`).
const RUN_SIZES: std::ops::RangeInclusive<f64> = 1.0..=400.0;

fn number(value: f64) -> f64 { (value * 100.0).round() / 100.0 }

/// Whether an element lies inside the canvas, as `validate_deck` asks for.
fn fits(element: &Element, canvas: (f64, f64)) -> bool {
    let (_, x, y, width, height) = element.bounds();
    x >= 0.0 && y >= 0.0 && x + width <= canvas.0 + 0.01 && y + height <= canvas.1 + 0.01 || crate::model::lies_on(element, canvas)
}

/// The sizes that the words of an element have of their own. Those of the objects in a group are theirs.
fn run_sizes(element: &Element) -> Vec<f64> {
    match element {
        Element::Text { format, .. } | Element::Shape { format, .. } => format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.style.font_size).collect(),
        Element::Table { format, .. } => format.clone().run_sizes().map(|size| *size).collect(),
        _ => Vec::new(),
    }
}

/// The first font size of an element that it cannot have, where it has it, what has such a size and from where to where that may go.
fn unreadable_size(element: &Element) -> Option<(f64, &'static str, &'static str, std::ops::RangeInclusive<f64>)> {
    let (Element::Text { font_size, .. } | Element::Shape { font_size, .. } | Element::Table { font_size, .. }) = element else { return None; };
    if !FONT_SIZES.contains(font_size) { return Some((*font_size, "", "text sizes", FONT_SIZES)); }
    run_sizes(element).into_iter().find(|size| !RUN_SIZES.contains(size)).map(|size| (size, " in a run", "the sizes of runs", RUN_SIZES))
}

/// How small the words of an element may get where they are held at a size that can be read: not smaller than a frame can say, unless some of them are
/// so already. An exponent of 6 px does not become as large as the text beside it.
fn least_run(element: &Element) -> f64 {
    crate::model::element_list(std::slice::from_ref(element)).into_iter().flat_map(run_sizes).fold(*FONT_SIZES.start(), f64::min)
}

/// Puts a size that a frame cannot say into the words, which may be larger, as composing does with the numeral of a section. A layout cannot say it
/// either, so the words of a text that follows one say it as well.
pub(crate) fn say_in_words(elements: &mut [Element]) {
    for element in elements {
        match element {
            Element::Text { text, font_size, .. } | Element::Shape { text, font_size, .. } if *font_size > *FONT_SIZES.end() => {
                let size = std::mem::replace(font_size, *FONT_SIZES.end());
                if !text.trim().is_empty() { crate::restage::say_size(element, size, size.min(*RUN_SIZES.end())); }
            }
            Element::Group { children, .. } => say_in_words(children),
            _ => {}
        }
    }
}

/// Scales slides, and holds their texts at sizes that they can have, where a page of another size is no reason to refuse them.
fn scale_held(elements: &mut [Element], factors: (f64, f64)) {
    for element in elements {
        let least = least_run(element);
        scale_elements(std::slice::from_mut(element), factors);
        hold_font_sizes(std::slice::from_mut(element), least);
    }
}

fn hold_font_sizes(elements: &mut [Element], least: f64) { say_in_words(elements); limit_font_sizes(elements, least); }

/// Holds text at sizes that a frame can say, and its words at `least`: in masters and layouts, whose scaled text is only a pattern for new slides,
/// and what is left on slides.
fn limit_font_sizes(elements: &mut [Element], least: f64) {
    set_font_sizes(elements, &|size, range| if range == RUN_SIZES { size.clamp(least, *range.end()) } else { size.clamp(*range.start(), *range.end()) });
}

/// Gives each frame and each run the size that `change` makes of its own one and the range of sizes that it can have.
fn set_font_sizes(elements: &mut [Element], change: &dyn Fn(f64, std::ops::RangeInclusive<f64>) -> f64) {
    let (frame, run) = (|size: &mut f64| *size = change(*size, FONT_SIZES), |size: &mut f64| *size = change(*size, RUN_SIZES));
    for element in elements {
        match element {
            Element::Text { font_size, format, .. } | Element::Shape { font_size, format, .. } => {
                frame(font_size);
                format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter_map(|run| run.style.font_size.as_mut()).for_each(run);
            }
            Element::Table { font_size, format, .. } => { frame(font_size); format.run_sizes().for_each(run); }
            Element::Group { children, .. } => set_font_sizes(children, change),
            _ => {}
        }
    }
}

fn scale_elements(elements: &mut [Element], factors: (f64, f64)) {
    scale_elements_with_styles(elements, factors, factors.0.min(factors.1));
}

/// The frame of an element, to change it.
fn sides(element: &mut Element) -> [&mut f64; 4] {
    match element {
        Element::Text { x, y, width, height, .. } | Element::Rect { x, y, width, height, .. }
        | Element::Polygon { x, y, width, height, .. } | Element::Shape { x, y, width, height, .. }
        | Element::Table { x, y, width, height, .. } | Element::Chart { x, y, width, height, .. }
        | Element::Picture { x, y, width, height, .. } | Element::Connector { x, y, width, height, .. }
        | Element::Group { x, y, width, height, .. } => [x, y, width, height],
    }
}

fn set_sides(element: &mut Element, place: [f64; 4]) {
    for (side, value) in sides(element).into_iter().zip(place) { *side = value; }
}

/// Scales the frames by `factors` and with them what is measured against a frame, as the padding of a text is. Everything that would look
/// stretched, like text and lines, takes the `uniform` factor.
fn scale_elements_with_styles(elements: &mut [Element], factors: (f64, f64), uniform: f64) {
    for element in elements {
        let place = crate::model::placed(element, factors);
        // What is measured along the sides of an object on its side takes the factors of these.
        let factors = if crate::native::lies_on_side(crate::model::turn(element), factors) { (factors.1, factors.0) } else { factors };
        set_sides(element, place);
        match element {
            Element::Text { font_size, format, .. } | Element::Shape { font_size, format, .. } => {
                crate::rich_text::scale_frame(font_size, &format.paragraphs, uniform);
                scale_paragraphs(&mut format.paragraphs, uniform);
                if let Some(padding) = &mut format.padding { padding.scale(factors.0, factors.1); }
            }
            Element::Table { width, height, font_size, format, .. } => {
                *font_size *= uniform;
                format.follow_frame(*width, *height);
                format.scale_cells(factors.0, factors.1, uniform);
                for text in format.cell_texts() { scale_paragraphs(&mut text.paragraphs, uniform); }
            }
            Element::Chart { options, .. } => if let Some(style) = &mut options.style { style.text_size = (style.text_size * uniform).clamp(8.0, 40.0); },
            Element::Group { view_width, view_height, children, .. } => {
                // The size of a group within itself goes along, so that it stays as large as its frame. PowerPoint leaves text and lines alone
                // where the two differ, and a preview would scale the text a second time.
                let view = (*view_width * factors.0, *view_height * factors.1);
                let factors = if [view.0, view.1].iter().all(|size| (1.0..=4096.0).contains(size)) { (*view_width, *view_height) = view; factors } else { (1.0, 1.0) };
                scale_elements_with_styles(children, factors, uniform);
            }
            _ => {}
        }
        // A line stops at the ends of the range that it can have, as a line of a file does that is thinner or thicker.
        match element {
            Element::Shape { stroke_width, .. } | Element::Polygon { stroke_width, .. } => *stroke_width = (*stroke_width * uniform).min(20.0),
            Element::Connector { stroke_width, .. } => *stroke_width = (*stroke_width * uniform).clamp(0.5, 20.0),
            _ => {}
        }
    }
}

fn scale_paragraphs(paragraphs: &mut [crate::rich_text::RichParagraph], uniform: f64) {
    for paragraph in paragraphs {
        for run in &mut paragraph.runs { if let Some(size) = &mut run.style.font_size { crate::rich_text::scale_run(size, uniform); } }
        for value in [&mut paragraph.margin_left, &mut paragraph.indent].into_iter().flatten() { *value = (f64::from(*value) * uniform).round() as i32; }
        for tab in &mut paragraph.tabs { tab.position = (f64::from(tab.position) * uniform).round() as i32; }
        for spacing in [&mut paragraph.line_spacing, &mut paragraph.space_before, &mut paragraph.space_after].into_iter().flatten() {
            if let crate::rich_text::Spacing::Points(value) = spacing { *value = (f64::from(*value) * uniform).round() as u32; }
        }
    }
}

pub(crate) fn physical_size(package: &Package, main: &str) -> Result<(u64, u64)> {
    let xml = parse(package.text(main)?)?;
    let size = child(xml.root_element(), P, "sldSz").ok_or_else(|| Error::Invalid("slide size missing".into()))?;
    let dimension = |name| size.attribute(name).and_then(|value| value.parse::<u64>().ok()).filter(|value| *value > 0 && *value <= 51206400).ok_or_else(|| Error::Limit("native slide dimension outside supported positive EMU range".into()));
    Ok((dimension("cx")?, dimension("cy")?))
}

/// The page of a presentation in pixels, and whether everything on it has the scale of the page. The second reading takes a page as it is
/// wherever the model has such a page: a text of 24 pt then has the same part of it as in the file. The first reading makes the longer side
/// 1280 px, unless the file says that it has a size of its own.
pub(crate) fn native_size(package: &Package, main: &str, second: bool) -> Result<((u32, u32), bool)> {
    let (physical_width, physical_height) = physical_size(package, main)?;
    let xml = parse(package.text(main)?)?;
    let size = child(xml.root_element(), P, "sldSz").ok_or_else(|| Error::Invalid("slide size missing".into()))?;
    let markers: Vec<_> = child(xml.root_element(), P, "extLst").into_iter().flat_map(|list| list.children())
        .filter(|node| node.has_tag_name((P, "ext")) && node.attribute("uri") == Some(NS))
        .flat_map(|node| node.children()).filter(|node| node.has_tag_name((NS, "canvas"))).collect();
    if markers.len() > 1 { return Err(Error::Invalid("ambiguous native page metadata".into())); }
    if let Some(marker) = markers.first() {
        let value = |name| marker.attribute(name).and_then(|value| value.parse::<u64>().ok());
        if value("cx") == Some(physical_width) && value("cy") == Some(physical_height) {
            let width = value("width").and_then(|value| u32::try_from(value).ok()).ok_or_else(|| Error::Invalid("page width metadata".into()))?;
            let height = value("height").and_then(|value| u32::try_from(value).ok()).ok_or_else(|| Error::Invalid("page height metadata".into()))?;
            validate_size(width, height)?;
            return Ok(((width, height), true));
        }
    }
    let width = physical_width as f64 / 9525.0; let height = physical_height as f64 / 9525.0;
    if size.attribute("type") == Some("custom") && width.fract() == 0.0 && height.fract() == 0.0 && validate_size(width as u32, height as u32).is_ok() {
        return Ok(((width as u32, height as u32), true));
    }
    if second && validate_size(width.round() as u32, height.round() as u32).is_ok() { return Ok(((width.round() as u32, height.round() as u32), true)); }
    let factor = (1280.0 / width.max(height)).max(320.0 / width.min(height));
    let dimensions = ((width * factor).round() as u32, (height * factor).round() as u32);
    validate_size(dimensions.0, dimensions.1)?;
    Ok((dimensions, false))
}

/// What a page has of the one of 1280 x 720 px for which parts and new objects are made: of a smaller one the share of each side, and for a page
/// that is larger in both directions one factor.
pub(crate) fn share((width, height): (f64, f64)) -> (f64, f64) {
    let (across, down) = (width / 1280.0, height / 720.0);
    let even = across.min(down);
    if even > 1.0 { (even, even) } else { (across.min(1.0), down.min(1.0)) }
}

/// Makes all of a drawing larger, its texts, lines and indents included, as they are on a slide that is enlarged with its page.
pub(crate) fn enlarge(drawing: &mut Element, factor: f64) {
    scale_held(std::slice::from_mut(drawing), (factor, factor));
}

/// Brings a new object to a page of another size than the one it is made for. On a smaller page it has the same share of the sides; its text
/// keeps its size, and the rows of a table their height as long as the page has room for them. Then the letters of the table become smaller, and one
/// with too many rows or columns for the page is refused. On a larger page all of it is larger. A group is a drawing, and all of it goes along with the page.
pub(crate) fn place_object(object: &mut Element, page: Option<Canvas>) -> Result<()> {
    let Some(Canvas { width, height }) = page else { return Ok(()); };
    validate_size(width, height)?;
    let (across, down) = share((f64::from(width), f64::from(height)));
    if across > 1.0 || matches!(object, Element::Group { .. }) {
        scale_held(std::slice::from_mut(object), (across, down));
        return Ok(());
    }
    let (_, x, y, wide, high) = object.bounds();
    let top = y * down;
    let high = if matches!(object, Element::Table { .. }) { high.min(656.0 * down - top) } else { (high * down).max(1.0) };
    set_sides(object, [x * across, top, wide * across, high]);
    if let Element::Table { width, height, format, .. } = object { format.follow_frame(*width, *height); }
    if (across, down) != (1.0, 1.0) && !crate::composition_table::settle(object, [across, down], *FONT_SIZES.start(), &crate::design::Theme::default())? {
        let (rows, columns) = if let Element::Table { rows, .. } = object { (rows.len(), rows[0].len()) } else { (0, 0) };
        return Err(Error::Invalid(format!("a page of {width}x{height} has no room for a table of {rows}x{columns} cells, whose text would be smaller than {}px; ask for fewer rows or columns", number(*FONT_SIZES.start()))));
    }
    Ok(())
}

/// Brings a new picture of no size in particular to a page of another size, where it takes as much room as on the usual one.
pub(crate) fn place_picture(picture: &mut Element, page: Option<Canvas>) -> Result<()> {
    let Some(Canvas { width, height }) = page else { return Ok(()); };
    validate_size(width, height)?;
    let ((across, down), (_, x, y, wide, high)) = (share((f64::from(width), f64::from(height))), picture.bounds());
    let even = across.min(down);
    set_sides(picture, [x * across, y * down, wide * even, high * even]);
    Ok(())
}

/// Brings a new picture to a page of another size. It keeps the size that was asked for unless the page is smaller than that, and stands in the
/// middle where its usual place would lead it over an edge.
pub(crate) fn place_asset(picture: &mut Element, page: Option<Canvas>) -> Result<()> {
    let Some(Canvas { width, height }) = page else { return Ok(()); };
    validate_size(width, height)?;
    let (page, (_, x, y, wide, high)) = ((f64::from(width), f64::from(height)), picture.bounds());
    let (across, down) = share(page);
    let margin = 64.0 * across.min(down);
    let fit = if wide > page.0 || high > page.1 { ((page.0 - 2.0 * margin) / wide).min((page.1 - 2.0 * margin) / high) } else { 1.0 };
    let (wide, high) = (wide * fit, high * fit);
    let start = |usual: f64, size: f64, page: f64| if usual + size <= page { usual } else { (page - size) / 2.0 };
    set_sides(picture, [start(x * across, wide, page.0), start(y * down, high, page.1), wide, high]);
    Ok(())
}

/// Whether a page does not hold parts where they stand on the one of 1280 x 720 px, for which they are drawn.
pub(crate) fn lacks_room(deck: &Deck) -> bool { deck.width < 1216 || deck.height < 656 }

/// The place of a new part that has none of its own. A page that lacks the room for it gives it the same share as the usual one. `None` leaves a part where it
/// is: on that page, in the region that a layout of a preset has for it, or on a larger page, where all of the part grows once it is drawn.
pub(crate) fn place_of_part(deck: &Deck, slide_id: &str) -> Option<crate::parts::PartLayout> {
    let region = deck.slides.iter().any(|slide| slide.id == slide_id && slide.layout_id.as_deref() == Some("preset-visual-content"));
    if region || !lacks_room(deck) { return None; }
    let (across, down) = share((f64::from(deck.width), f64::from(deck.height)));
    Some(crate::parts::PartLayout { x: 64.0 * across, y: 144.0 * down, width: 1152.0 * across, height: 512.0 * down, show_title: true, fit: Default::default() })
}

/// Whether the place of a part is the one that `place_of_part` has found for it. Nobody has asked for the band of a title there.
pub(crate) fn is_found(deck: &Deck, slide_id: &str, spec: &crate::parts::PartSpec) -> bool { spec.layout.is_some() && spec.layout == place_of_part(deck, slide_id) }

/// The region that a layout of a preset has for the part of its slide.
pub(crate) fn region_of_part(deck: &Deck, slide_id: &str) -> Option<crate::parts::PartLayout> {
    let slide = deck.slides.iter().find(|slide| slide.id == slide_id)?;
    let layout = deck.design.as_ref()?.layouts.iter().find(|layout| Some(&layout.id) == slide.layout_id.as_ref() && layout.id == "preset-visual-content")?;
    let (_, x, y, width, height) = layout.elements.iter().find(|element| element.bounds().0 == "preset-visual-region")?.bounds();
    Some(crate::parts::PartLayout { x, y, width, height, show_title: true, fit: Default::default() })
}

/// `spec` with a place on the page, for a new part.
pub(crate) fn placed(deck: &Deck, slide_id: &str, spec: &crate::parts::PartSpec) -> crate::parts::PartSpec {
    let mut spec = spec.clone();
    if spec.layout.is_none() { spec.layout = place_of_part(deck, slide_id); }
    spec
}

/// What a page that does not come in its own size says about itself. `physical` is its size in EMU.
pub(crate) fn scale_message((width, height): (u32, u32), physical: (f64, f64)) -> String {
    let inches = |value: f64| (value / 914_400.0 * 100.0).round() / 100.0;
    let look = if f64::from(width) * 9525.0 < physical.0 { "larger" } else { "smaller" };
    format!("PAGE_SIZE_APPROXIMATED: the page of {} x {} inches is read as {width} x {height} pixels. Positions and sizes follow that scale, but texts and lines keep their own size, so they look {look} than in PowerPoint; the PPTX keeps its page", inches(physical.0), inches(physical.1))
}

pub(crate) fn write_page(package: &mut Package, main: &str, width: u32, height: u32, scale: (f64, f64)) -> Result<()> {
    use crate::native_save::{apply, insert_child, set_attribute};
    let physical_width = (f64::from(width) * scale.0).round() as u64;
    let physical_height = (f64::from(height) * scale.1).round() as u64;
    if physical_width == 0 || physical_height == 0 || physical_width > 51206400 || physical_height > 51206400 { return Err(Error::Limit("resized native page exceeds the physical EMU limit".into())); }
    let xml = package.text(main)?.to_owned(); let parsed = parse(&xml)?;
    let size = child(parsed.root_element(), P, "sldSz").ok_or_else(|| Error::Invalid("native slide size missing".into()))?;
    let mut edits = Vec::new();
    for (name, value) in [("cx", physical_width.to_string()), ("cy", physical_height.to_string()), ("type", "custom".into())] { set_attribute(&xml, size, name, &value, &mut edits)?; }
    let marker = format!("<p:ext xmlns:p=\"{P}\" uri=\"{NS}\"><c:canvas xmlns:c=\"{NS}\" width=\"{width}\" height=\"{height}\" cx=\"{physical_width}\" cy=\"{physical_height}\"/></p:ext>");
    if let Some(list) = child(parsed.root_element(), P, "extLst") {
        if let Some(old) = list.children().find(|node| node.has_tag_name((P, "ext")) && node.attribute("uri") == Some(NS)) { edits.push((old.range(), marker)); }
        else { insert_child(&xml, list, &marker, None, &mut edits)?; }
    } else { insert_child(&xml, parsed.root_element(), &format!("<p:extLst xmlns:p=\"{P}\">{marker}</p:extLst>"), None, &mut edits)?; }
    package.replace_part(main, apply(xml, edits)?)
}