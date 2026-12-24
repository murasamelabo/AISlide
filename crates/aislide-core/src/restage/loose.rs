//! What another design does to words that follow no placeholder: the numbers of tiles, the names and sentences of cards. They keep their place and
//! their size, and get the typeface of the new design. Where that runs wider, a long number would need a second line, for which its frame has no
//! room. Such a text gets smaller, together with those of its slide that look the same, and a number goes back to its size with the next design
//! that has the room for it.
use super::{cramped, fits, Side};
use crate::{
    composition_cards::{value_height, value_words, WORDS},
    composition_blocks::even,
    design::{master_theme, Design},
    export_static::RenderWarning,
    layout_patterns::Canvas,
    line_ends::{anew, divided, same_fonts},
    model::{Deck, Element, TextFormat},
    rich_text::{append, bare, paragraphs, RichParagraph, RunStyle, Spacing},
    Error, Result,
};

/// These texts of a slide before the change, each with its place among the elements.
pub(super) struct Loose { slide: usize, texts: Vec<(usize, Element)> }

fn preset(layout_id: Option<&String>) -> bool { layout_id.is_some_and(|id| id.starts_with("preset-")) }

/// The words, the size of the frame and the format of a text box or a shape.
fn look(element: &Element) -> Option<(&str, f64, &TextFormat)> {
    match element { Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. } => Some((text, *font_size, format)), _ => None }
}

pub(super) fn remember(deck: &Deck) -> Vec<Loose> {
    let loose = |element: &Element| look(element).is_some_and(|(text, _, format)| !text.trim().is_empty() && format.placeholder.is_none() && format.autofit.is_none()) && !crate::fields::has_fields(element);
    deck.slides.iter().enumerate().filter(|(_, slide)| preset(slide.layout_id.as_ref())).filter_map(|(index, slide)| {
        let texts: Vec<_> = slide.elements.iter().enumerate().filter(|(_, element)| loose(element)).map(|(at, element)| (at, element.clone())).collect();
        (!texts.is_empty()).then_some(Loose { slide: index, texts })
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
    let (canvas, mut warnings) = (Canvas { width: deck.width, height: deck.height }, Vec::new());
    if before.is_empty() || same_fonts(designs.map(|design| master_theme(design, "preset-master"))) { return Ok(warnings); }
    let (Some(old), Some(new)) = (Side::new(designs[0], canvas)?, Side::new(designs[1], canvas)?) else { return Ok(warnings); };
    for page in before {
        let Some(slide) = deck.slides.get_mut(page.slide).filter(|slide| preset(slide.layout_id.as_ref())) else { continue; };
        let told = |id: &str| named.iter().any(|warning| warning.page_index == page.slide && warning.element_id == id);
        match turn(page, &mut slide.elements, [&old, &new], &told) {
            Ok(found) => warnings.extend(found),
            // Without a font nothing can be measured.
            Err(Error::Unsupported(_)) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(warnings)
}

/// The size of each character of a text.
fn sizes(lines: &[RichParagraph], usual: f64) -> Vec<f64> {
    lines.iter().flat_map(|line| &line.runs).flat_map(|run| std::iter::repeat_n(run.style.font_size.unwrap_or(usual), run.text.chars().count())).collect()
}

/// One of these texts before the change.
struct Text<'a> {
    was: &'a Element,
    /// As the change left it, where its lines have been ended anew since.
    now: Option<Element>,
    at: usize,
    /// The size of its largest words.
    size: f64,
    /// The size that composing gave to a number. For any other text it is the one that it has.
    made: f64,
    /// Whether it had room before, and has none now.
    tight: bool,
    /// Whether it had room before.
    roomy: bool,
}

/// A number as composing sets it: heavy, in the typeface of titles, and on one line. The height of its frame tells the size that it was made for.
fn made(element: &Element, size: f64) -> f64 {
    let Element::Text { text, height, bold: true, format, .. } = element else { return size; };
    if format.font_family.as_deref() != Some("@major") || text.contains('\n') { return size; }
    let made = ((height - 2.0) / 2.3 + 1e-6).floor() * 2.0;
    if (value_height(made) - height).abs() < 0.01 { made.max(size) } else { size }
}

impl Text<'_> {
    /// Whether two texts stand beside each other as equals, such as the numbers in a row of tiles.
    fn like(&self, other: &Self) -> bool {
        let looks = |element: &Element| match element {
            Element::Text { color, bold, format, .. } => Some((false, color.clone(), *bold, format.font_family.clone())),
            Element::Shape { color, bold, format, .. } => Some((true, color.clone(), *bold, format.font_family.clone())),
            _ => None,
        };
        self.size == other.size && self.made == other.made && looks(self.was) == looks(other.was)
    }

    /// The text with its largest words in another size. Those around a number get the size that composing gives them beside it, unless they have to
    /// be `kept` as they are; other smaller words keep their proportion, but none gets smaller than `least`.
    fn resized(&self, element: &Element, to: f64, [body, next_body]: [f64; 2], least: f64, kept: bool) -> Element {
        let mut element = element.clone();
        let number = made(self.was, 0.0) > 0.0;
        let (Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. }) = &mut element else { return element; };
        let mut lines = paragraphs(text, format);
        let scaled = |own: f64| if own == self.size { to } else { even(own * to / self.size).max(least).min(to) };
        let own = sizes(&lines, *font_size);
        let smallest = own.iter().copied().fold(self.size, f64::min);
        let composed = |size: f64, body: f64| sizes(&value_words(text, size, body), size);
        // Words that are larger than their share of the number have the size of the text of the slide, which no design changes.
        let next_body = if smallest == self.size { next_body } else if smallest > even(self.size * WORDS) { smallest } else { next_body.min(smallest) };
        let next = if number && !kept && own == composed(self.size, if smallest < self.size { smallest } else { body }) { composed(to, next_body) } else { own.iter().map(|own| scaled(*own)).collect() };
        *font_size = scaled(*font_size).min(120.0);
        let mut next = next.into_iter();
        for line in &mut lines {
            if let Some(Spacing::Points(value)) = &mut line.line_spacing { *value = ((f64::from(*value) * to / self.size).round() as u32).clamp(1, 158_400); }
            let mut runs = Vec::new();
            for run in &line.runs {
                for character in run.text.chars() {
                    let size = next.next().unwrap_or(to);
                    append(&mut runs, character.to_string(), RunStyle { font_size: (size != *font_size).then_some(size), ..run.style.clone() });
                }
            }
            if !runs.is_empty() { line.runs = runs; }
        }
        format.paragraphs = if bare(&lines) { Vec::new() } else { lines };
        element
    }

    /// The text in another size, with its lines ended as composing would end them there. `None` where it does not fit.
    fn fitted(&self, element: &Element, to: f64, [old, new]: [&Side<'_>; 2], kept: bool) -> Result<Option<Element>> {
        let mut element = self.resized(element, to, [&old.tokens, &new.tokens].map(|tokens| tokens.type_scale.body), new.tokens.type_scale.minimum, kept);
        if divided(self.was) { if let Some(set) = anew(self.was, &element, false, [old.theme, new.theme])? { element = set; } }
        Ok(fits(&element, new.theme)?.then_some(element))
    }
}

/// The largest size, from `start` on, at which all of these texts fit, and the texts in it.
fn common(texts: &[(&Text<'_>, &Element)], start: f64, sides: [&Side<'_>; 2], kept: bool) -> Result<Option<(f64, Vec<Element>)>> {
    let mut size = start;
    while size >= sides[1].tokens.type_scale.minimum {
        let mut set = Vec::with_capacity(texts.len());
        for (text, element) in texts { match text.fitted(element, size, sides, kept)? { Some(element) => set.push(element), None => break } }
        if set.len() == texts.len() { return Ok(Some((size, set))); }
        size -= 2.0;
    }
    Ok(None)
}

/// Brings the texts of one slide from one design to the other.
fn turn(page: &Loose, elements: &mut [Element], [old, new]: [&Side<'_>; 2], told: &dyn Fn(&str) -> bool) -> Result<Vec<RenderWarning>> {
    let mut texts = Vec::with_capacity(page.texts.len());
    for (at, was) in &page.texts {
        let id = was.bounds().0;
        let Some(at) = Some(*at).filter(|at| elements.get(*at).is_some_and(|element| element.bounds().0 == id)).or_else(|| elements.iter().position(|element| element.bounds().0 == id)) else { continue; };
        let (Some((words, usual, format)), Some((other, now_usual, now_format))) = (look(was), look(&elements[at])) else { continue; };
        let own = sizes(&paragraphs(words, format), usual);
        // What the change has set itself is settled.
        if told(id) || words != other || was.content_frame() != elements[at].content_frame() || usual != now_usual || own != sizes(&paragraphs(other, now_format), now_usual) { continue; }
        let size = own.into_iter().reduce(f64::max).unwrap_or(usual);
        // Lines that composing has ended have other ends in another typeface.
        let set = if divided(was) { anew(was, &elements[at], false, [old.theme, new.theme])? } else { None };
        let now = set.map(|set| std::mem::replace(&mut elements[at], set));
        let tight = !fits(&elements[at], new.theme)?;
        let roomy = !tight || fits(was, old.theme)?;
        texts.push(Text { was, now, at, size, made: made(was, size), tight: tight && roomy, roomy });
    }
    let mut warnings = Vec::new();
    while let Some(first) = texts.iter().position(|text| text.tight || text.made > text.size) {
        let first = texts.swap_remove(first);
        let (mut group, rest): (Vec<Text<'_>>, Vec<Text<'_>>) = texts.into_iter().partition(|text| text.like(&first));
        texts = rest;
        group.push(first);
        // One that was too long for its frame before is not one that the design has to answer for.
        group.retain(|text| text.roomy);
        let Some((size, made)) = group.first().map(|text| (text.size, text.made)) else { continue; };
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
                if to < start { warnings.extend(group.iter().map(|text| cramped(page.slide, text.was.bounds().0, to, Some((start, to))))); }
                let places: Vec<usize> = group.iter().map(|text| text.at).collect();
                for (at, element) in places.into_iter().zip(set) { elements[at] = element; }
            }
            None => warnings.extend(group.iter().filter(|text| text.tight).map(|text| cramped(page.slide, text.was.bounds().0, size, None))),
        }
    }
    Ok(warnings)
}
