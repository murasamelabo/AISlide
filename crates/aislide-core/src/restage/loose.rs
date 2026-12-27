//! What another design does to words that follow no placeholder: the numbers of tiles, the names and sentences of cards. They keep their place and
//! their size, and get the typeface of the new design. Where that runs wider, a long number would need a second line, for which its frame has no
//! room. Such a text gets smaller, together with those of its slide that look the same, and a number goes back to its size with the next design
//! that has the room for it.
//!
//! The sizes that composing knows are those of the usual page. In a deck that came to another page all text is larger or smaller by the same factor.
use super::{cramped, fits, Cause};
use crate::{
    composition_cards::{value_height, value_words, WORDS},
    composition_blocks::even,
    composition_stage::start,
    design::{layout_theme, Design, Theme},
    design_tokens::{MINIMUM_SIZE, PLAIN_BODY},
    export_static::RenderWarning,
    line_ends::{anew, divided, same_fonts},
    model::{Deck, Element, TextFormat},
    rich_text::{append, bare, paragraphs, RichParagraph, RunStyle, Spacing},
    Error, Result,
};

/// The largest size that a frame can say. Its words may be larger.
const LARGEST: f64 = 120.0;

/// One of these texts, with its place among the elements of its slide.
struct Entry { at: usize, element: Element, composed: bool }

/// These texts of a slide before the change.
pub(super) struct Loose { slide: usize, layout_id: Option<String>, texts: Vec<Entry> }

/// The words, the size of the frame and the format of a text box or a shape.
fn look(element: &Element) -> Option<(&str, f64, &TextFormat)> {
    match element { Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. } => Some((text, *font_size, format)), _ => None }
}

/// A preset sets all words of its slides. Otherwise only those that composing has set are not left to whoever put them there.
pub(super) fn remember(deck: &Deck, cause: Cause) -> Vec<Loose> {
    let loose = |element: &Element| look(element).is_some_and(|(text, _, format)| !text.trim().is_empty() && format.placeholder.is_none() && format.autofit.is_none()) && !crate::fields::has_fields(element);
    deck.slides.iter().enumerate().filter_map(|(slide, page)| {
        let start = start(&page.elements).map(|start| format!("{start}-"));
        let texts: Vec<_> = page.elements.iter().enumerate().filter(|(_, element)| loose(element)).filter_map(|(at, element)| {
            let composed = start.as_ref().is_some_and(|start| element.bounds().0.starts_with(start));
            (composed || cause == Cause::Preset).then(|| Entry { at, element: element.clone(), composed })
        }).collect();
        (!texts.is_empty()).then(|| Loose { slide, layout_id: page.layout_id.clone(), texts })
    }).collect()
}

/// Brings these texts to the design that the deck has now. `previous` is the one before, and `named` are the texts of which the change has told.
pub(super) fn settle(before: &[Loose], previous: &Design, deck: &mut Deck, named: &[RenderWarning]) -> Result<Vec<RenderWarning>> {
    let Some(design) = deck.design.take() else { return Ok(Vec::new()); };
    let found = settled(before, [previous, &design], deck, named);
    deck.design = Some(design);
    found
}

fn settled(before: &[Loose], designs: [&Design; 2], deck: &mut Deck, named: &[RenderWarning]) -> Result<Vec<RenderWarning>> {
    let (page, mut scales, mut warnings) = ((deck.width, deck.height), None, Vec::new());
    for loose in before {
        let Some(slide) = deck.slides.get_mut(loose.slide) else { continue; };
        let themes = [layout_theme(designs[0], loose.layout_id.as_deref()), layout_theme(designs[1], slide.layout_id.as_deref())];
        if same_fonts(themes) { continue; }
        let [old, new] = *scales.get_or_insert_with(|| designs.map(|design| Scale::of(design, page)));
        let sides = [Side { theme: themes[0], scale: old }, Side { theme: themes[1], scale: new }];
        let whole = slide.layout_id.as_ref().is_some_and(|id| id.starts_with("preset-"));
        let told = |id: &str| named.iter().any(|warning| warning.page_index == loose.slide && warning.element_id == id);
        match turn(loose, &mut slide.elements, sides, &|entry| (whole || entry.composed) && !told(entry.element.bounds().0)) {
            Ok(found) => warnings.extend(found),
            // Without a font nothing can be measured.
            Err(Error::Unsupported(_)) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(warnings)
}

/// The size of the text of a slide in a design on the usual page, and how many times as large a text and how many times as high a frame is in this deck.
#[derive(Clone, Copy)]
struct Scale { body: f64, by: f64, down: f64 }

impl Scale {
    fn of(design: &Design, page: (u32, u32)) -> Self {
        let (body, page) = crate::design_presets::recognize_on(design, page).map_or((PLAIN_BODY, page), |(geometry, page)| (geometry.body, page));
        let (across, down) = crate::canvas::from_usual(page);
        Self { body, by: across.min(down), down }
    }
}

/// One of the two designs, for one slide.
#[derive(Clone, Copy)]
struct Side<'a> { theme: &'a Theme, scale: Scale }

/// The size of each character of a text.
fn sizes(lines: &[RichParagraph], usual: f64) -> Vec<f64> {
    lines.iter().flat_map(|line| &line.runs).flat_map(|run| std::iter::repeat_n(run.style.font_size.unwrap_or(usual), run.text.chars().count())).collect()
}

/// A size as it is on the usual page, where a text is `by` times as large in this deck. Composing sets whole numbers, and scaling and files leave them a
/// little off.
fn unit(size: f64, by: f64) -> f64 {
    if by == 1.0 { return size; }
    let (own, whole) = (size / by, (size / by).round());
    if (own - whole).abs() * by < 0.01 { whole } else { own }
}

/// One of these texts before the change. Its sizes are those of the usual page.
struct Text<'a> {
    was: &'a Element,
    /// As the change left it, where its lines have been ended anew since.
    now: Option<Element>,
    at: usize,
    /// How many times as large it is in this deck.
    by: f64,
    /// Whether it is a number as composing sets it.
    number: bool,
    /// The size of its largest words.
    size: f64,
    /// The size that composing gave to a number. For any other text it is the one that it has.
    made: f64,
    /// Whether it had room before, and has none now.
    tight: bool,
    /// Whether it had room before.
    roomy: bool,
}

/// The size for which composing has made a number, which is heavy, in the typeface of titles, and on one line. The height of its frame tells it, which is
/// `down` times what it is on the usual page. `None` for any other text.
fn made(element: &Element, down: f64) -> Option<f64> {
    let Element::Text { text, height, bold: true, format, .. } = element else { return None; };
    if format.font_family.as_deref() != Some("@major") || text.contains('\n') { return None; }
    let height = height / down;
    let made = ((height - 2.0) / 2.3 + 1e-6).floor() * 2.0;
    ((value_height(made) - height).abs() < 0.01).then_some(made)
}

/// How many times as large as on the usual page a text is whose largest words have this size, that size there, and the one for which a number was made.
/// Composing has made it on the usual page, before the deck came to this one, or on this page, where it has other sizes. Those are taken as they are.
fn measured(element: &Element, largest: f64, scale: Scale) -> (f64, f64, Option<f64>) {
    let ways = [(scale.by, scale.down), (1.0, 1.0)].map(|(by, down)| (by, unit(largest, by), made(element, down)));
    *ways.iter().find(|(_, size, made)| made.is_some_and(|made| made >= *size)).or_else(|| ways.iter().find(|(.., made)| made.is_some())).unwrap_or(&ways[0])
}

impl Text<'_> {
    /// Whether two texts stand beside each other as equals, such as the numbers in a row of tiles.
    fn like(&self, other: &Self) -> bool {
        let looks = |element: &Element| match element {
            Element::Text { color, bold, format, .. } => Some((false, color.clone(), *bold, format.font_family.clone())),
            Element::Shape { color, bold, format, .. } => Some((true, color.clone(), *bold, format.font_family.clone())),
            _ => None,
        };
        self.by == other.by && self.size == other.size && self.made == other.made && looks(self.was) == looks(other.was)
    }

    /// The text with its largest words in another size. Those around a number get the size that composing gives them beside it, unless they have to
    /// be `kept` as they are; other smaller words keep their proportion, but none gets smaller than `least`.
    fn resized(&self, element: &Element, to: f64, [body, next_body]: [f64; 2], least: f64, kept: bool) -> Element {
        let mut element = element.clone();
        let (Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. }) = &mut element else { return element; };
        let (mut lines, plain) = (paragraphs(text, format), format.paragraphs.is_empty());
        let scaled = |own: f64| if own == self.size { to } else { even(own * to / self.size).max(least).min(to) };
        let own: Vec<f64> = sizes(&lines, *font_size).into_iter().map(|size| unit(size, self.by)).collect();
        let smallest = own.iter().copied().fold(self.size, f64::min);
        let composed = |size: f64, body: f64| sizes(&value_words(text, size, body), size);
        // Words that are larger than their share of the number have the size of the text of the slide, which no design changes.
        let next_body = if smallest == self.size { next_body } else if smallest > even(self.size * WORDS) { smallest } else { next_body.min(smallest) };
        let next = if self.number && !kept && own == composed(self.size, if smallest < self.size { smallest } else { body }) { composed(to, next_body) } else { own.iter().map(|own| scaled(*own)).collect() };
        // A frame that says the largest size it can say has larger words, and goes with them.
        let framed = if *font_size == LARGEST && self.size * self.by > LARGEST { to } else { scaled(unit(*font_size, self.by)) };
        *font_size = (framed * self.by).min(LARGEST);
        let mut next = next.into_iter();
        for line in &mut lines {
            if let Some(Spacing::Points(value)) = &mut line.line_spacing { *value = ((f64::from(*value) * to / self.size).round() as u32).clamp(1, 158_400); }
            let mut runs = Vec::new();
            for run in &line.runs {
                for character in run.text.chars() {
                    let size = next.next().unwrap_or(to) * self.by;
                    let mut style = RunStyle { font_size: (size != *font_size).then_some(size), ..run.style.clone() };
                    // A text without paragraphs is Japanese in the file, and stays so with those that it gets for its size.
                    if plain && size > LARGEST { style.language = Some("ja-JP".into()); }
                    append(&mut runs, character.to_string(), style);
                }
            }
            if !runs.is_empty() { line.runs = runs; }
        }
        format.paragraphs = if bare(&lines) { Vec::new() } else { lines };
        element
    }

    /// The text in another size, with its lines ended as composing would end them there. `None` where it does not fit.
    fn fitted(&self, element: &Element, to: f64, [old, new]: [Side<'_>; 2], least: f64, kept: bool) -> Result<Option<Element>> {
        let body = |side: Side<'_>| side.scale.body * (side.scale.by / self.by);
        let mut element = self.resized(element, to, [body(old), body(new)], least, kept);
        if divided(self.was) { if let Some(set) = anew(self.was, &element, false, [old.theme, new.theme])? { element = set; } }
        Ok(fits(&element, new.theme)?.then_some(element))
    }
}

/// The largest size, from `start` on, at which all of these texts fit, and the texts in it.
fn common(texts: &[(&Text<'_>, &Element)], start: f64, sides: [Side<'_>; 2], kept: bool) -> Result<Option<(f64, Vec<Element>)>> {
    // No text of a deck may be smaller than 8px, however small its page is.
    let least = texts.iter().fold(MINIMUM_SIZE, |least, (text, _)| least.max(8.0 / text.by));
    let mut size = start;
    while size >= least {
        let mut set = Vec::with_capacity(texts.len());
        for (text, element) in texts { match text.fitted(element, size, sides, least, kept)? { Some(element) => set.push(element), None => break } }
        if set.len() == texts.len() { return Ok(Some((size, set))); }
        size -= 2.0;
    }
    Ok(None)
}

/// Brings the texts of one slide that are `meant` from one design to the other.
fn turn(page: &Loose, elements: &mut [Element], [old, new]: [Side<'_>; 2], meant: &dyn Fn(&Entry) -> bool) -> Result<Vec<RenderWarning>> {
    let mut texts = Vec::with_capacity(page.texts.len());
    for entry in page.texts.iter().filter(|entry| meant(entry)) {
        let (was, id) = (&entry.element, entry.element.bounds().0);
        let Some(at) = Some(entry.at).filter(|at| elements.get(*at).is_some_and(|element| element.bounds().0 == id)).or_else(|| elements.iter().position(|element| element.bounds().0 == id)) else { continue; };
        let (Some((words, usual, format)), Some((other, now_usual, now_format))) = (look(was), look(&elements[at])) else { continue; };
        let own = sizes(&paragraphs(words, format), usual);
        // What the change has set itself is settled. On another page all that it has touched is a little off.
        let near = |one: &[f64], other: &[f64]| one.len() == other.len() && one.iter().zip(other).all(|(one, other)| (one - other).abs() < 0.01);
        if words != other || !near(&was.content_frame(), &elements[at].content_frame()) || !near(&[usual], &[now_usual]) || !near(&own, &sizes(&paragraphs(other, now_format), now_usual)) { continue; }
        let (by, size, made) = measured(was, own.into_iter().reduce(f64::max).unwrap_or(usual), old.scale);
        // Lines that composing has ended have other ends in another typeface.
        let set = if divided(was) { anew(was, &elements[at], false, [old.theme, new.theme])? } else { None };
        let now = set.map(|set| std::mem::replace(&mut elements[at], set));
        let tight = !fits(&elements[at], new.theme)?;
        let roomy = !tight || fits(was, old.theme)?;
        texts.push(Text { was, now, at, by, number: made.is_some(), size, made: made.map_or(size, |made| made.max(size)), tight: tight && roomy, roomy });
    }
    let mut warnings = Vec::new();
    while let Some(first) = texts.iter().position(|text| text.tight || text.made > text.size) {
        let first = texts.swap_remove(first);
        let (mut group, rest): (Vec<Text<'_>>, Vec<Text<'_>>) = texts.into_iter().partition(|text| text.like(&first));
        texts = rest;
        group.push(first);
        // One that was too long for its frame before is not one that the design has to answer for.
        group.retain(|text| text.roomy);
        let Some((by, size, made)) = group.first().map(|text| (text.by, text.size, text.made)) else { continue; };
        // The previous design had no room either where it has made the number as much smaller as it needed, with the words around it as composing
        // sets them or as they were.
        let before: Vec<_> = group.iter().map(|text| (text, text.was)).collect();
        let (mut start, mut kept) = (size, false);
        for way in if made > size { &[false, true][..] } else { &[] } {
            if common(&before, made, [old, old], *way)?.is_some_and(|(room, _)| room == size) { (start, kept) = (made, *way); break; }
        }
        if start == size && group.iter().all(|text| !text.tight) { continue; }
        let now: Vec<_> = group.iter().map(|text| (text, text.now.as_ref().unwrap_or(&elements[text.at]))).collect();
        match common(&now, start, [old, new], kept)? {
            Some((to, set)) => {
                if to < start { warnings.extend(group.iter().map(|text| cramped(page.slide, text.was.bounds().0, to * by, Some((start * by, to * by))))); }
                let places: Vec<usize> = group.iter().map(|text| text.at).collect();
                for (at, element) in places.into_iter().zip(set) { elements[at] = element; }
            }
            None => warnings.extend(group.iter().filter(|text| text.tight).map(|text| cramped(page.slide, text.was.bounds().0, size * by, None))),
        }
    }
    Ok(warnings)
}
