//! What other colors do to words that composing sets in an accent color: the number of a tile, the name of a card and the message where the design has
//! no areas, an emphasized sentence, the number of a step on the head of its card. Where the accent is too pale or too bright to be read there,
//! composing takes the ink of the theme instead. So does a change of the theme, and the next theme whose accent can be read gives it back to these
//! words. A color that somebody else has chosen stays. For the header of a table, which stands on the accent color, see
//! `composition_table::settle_inks`. The thin frame of a card and the veil on a picture have a shade that is worked out from the theme, and they go with
//! them.
use crate::{
    composition_blocks::{contrast, LARGE, NAME},
    composition_stage::start,
    design::{slide_background, slide_theme, Design, Theme},
    design_presets::{recognize_on, Version},
    design_tokens::{plain_title, BRIEFING_TITLE, PLAIN_TITLE},
    model::{Deck, Element, TextFormat},
    rich_text::RichRun,
};

const INK: &str = "@dk1";
const ACCENT: &str = "@accent1";
/// The accent of an emphasized sentence in the briefing profile and without one of our designs. Elsewhere it has the first one.
const SECOND: &str = "@accent2";

/// Gives such words the color that they need in the theme that the deck has now. `previous` is the design before. In a presentation that was opened from
/// a file (`native`) every word states its color, so nothing tells there which ink stands for an accent. Only numbers and headers get theirs back.
pub(super) fn settle(previous: &Design, deck: &mut Deck, native: bool) {
    let Some(design) = deck.design.take() else { return; };
    let own = recognize_on(&design, (deck.width, deck.height)).is_some_and(|(geometry, _)| geometry.version == Version::Second);
    // The deck may have come to its page after its slides were composed.
    let down = [1.0, crate::canvas::from_usual((deck.width, deck.height)).1];
    let titles = [BRIEFING_TITLE, PLAIN_TITLE].map(|title| down.map(|down| title * down)).concat();
    let other_title = |height: f64| titles.iter().chain([&plain_title((deck.width, deck.height))]).any(|title| (height - title).abs() < 1.0);
    let usual = Theme::default();
    for slide in &mut deck.slides {
        let themes = [previous, &design].map(|design| slide_theme(slide, Some(design)).unwrap_or(&usual));
        if themes[0].colors == themes[1].colors { continue; }
        let Some(start) = start(&slide.elements).map(|start| format!("{start}-")) else { continue; };
        let [frame, other] = themes.map(crate::parts::border);
        for element in &mut slide.elements {
            if let Element::Shape { id, stroke, .. } = element { if *stroke == frame && id.starts_with(&start) { stroke.clone_from(&other); } }
            if element.bounds().0.strip_prefix(&start) == Some("veil") { crate::stage_picture::recolor(element, themes); }
        }
        let page = slide_background(slide, Some(&design)).to_owned();
        let others = slide.elements.iter().any(|element| { let (id, .., height) = element.bounds(); id.strip_prefix(&start) == Some("title") && other_title(height) });
        let voice = if own && !others { ACCENT } else { SECOND };
        for index in 0..slide.elements.len() {
            let element = &slide.elements[index];
            if !matches!(element, Element::Text { .. } | Element::Shape { .. }) { continue; }
            let Some(name) = element.bounds().0.strip_prefix(&start).map(str::to_owned) else { continue; };
            let area = |name: &str| slide.elements.iter().find_map(|element| match element {
                Element::Shape { id, fill, .. } | Element::Rect { id, fill, .. } if id.strip_prefix(&start) == Some(name) => Some(fill.clone()),
                _ => None,
            });
            // The tile of a number, or what an emphasized sentence has below or above it. On the slide of a report all of these have the name of their item.
            let beside = |what: &str| area(&format!("{name}-{what}")).or_else(|| area(&format!("{}.{what}", name.strip_suffix(".card")?)));
            let surface = match name.strip_suffix("-value") {
                Some(tile) => area(tile),
                None => match name.strip_suffix(".value") { Some(item) => area(&format!("{item}.card")), None => beside("surface") },
            };
            let sentence = surface.is_some() || ["message", "decision", "caption"].contains(&name.as_str()) || beside("separator").is_some();
            let ground = surface.filter(|fill| fill != "none").unwrap_or_else(|| page.clone());
            turn(&mut slide.elements[index], &name, &ground, sentence.then_some(voice), themes, native);
        }
    }
    deck.design = Some(design);
}

fn runs(format: &mut TextFormat) -> impl Iterator<Item = &mut RichRun> { format.paragraphs.iter_mut().flat_map(|line| &mut line.runs) }

fn says(run: &RichRun, color: &str) -> bool { run.style.color.as_deref() == Some(color) }

fn heavy(run: &RichRun) -> bool { run.style.bold == Some(true) }

/// Whether an element is this of its tile or its card, by the name that composing or a report gives it.
fn is(name: &str, what: &str) -> bool { name.strip_suffix(what).is_some_and(|front| front.ends_with(['-', '.'])) }

/// The words of one element. `name` is its ID behind that of the composition, `ground` the color that they stand on, and `sentence` the accent
/// that they have if they are an emphasized sentence, where they may be one.
fn turn(element: &mut Element, name: &str, ground: &str, sentence: Option<&'static str>, themes: [&Theme; 2], native: bool) {
    // What words in `color` get instead, where they have `accent` as long as it can be read.
    let next = |color: &str, accent: &'static str, ground: &str, least: f64| {
        let [was, now] = themes.map(|theme| contrast(accent, ground, theme) >= least);
        if color == accent && !now { Some(INK) } else if color == INK && !was && now { Some(accent) } else { None }
    };
    // Composing writes the color of a number for its whole text, and leaves its words without one. In an opened file all of them repeat it. Elsewhere words that
    // say the ink have it from somebody who has chosen it.
    let chosen = |color: &str, format: &mut TextFormat| color == INK && !native && runs(format).any(|run| says(run, INK));
    match element {
        Element::Text { bold: true, color, format, .. } if is(name, "value") && format.font_family.as_deref() == Some("@major") => {
            let Some(to) = next(color, ACCENT, ground, LARGE).filter(|_| !chosen(color, format)) else { return; };
            let repeated = runs(format).all(|run| says(run, color));
            for run in runs(format).filter(|run| repeated || to == INK && says(run, ACCENT)) { run.style.color = native.then(|| to.into()); }
            *color = to.into();
        }
        // The title and the number of a slide that brings its own design. Only such a slide has them in the accent color, so nothing tells later that they had it.
        Element::Text { bold: true, color, format, .. } if matches!(name, "title" | "number") && color == ACCENT && format.font_family.as_deref() == Some("@major") => {
            if next(color, ACCENT, ground, LARGE).is_none() { return; }
            for run in runs(format).filter(|run| says(run, ACCENT)) { run.style.color = native.then(|| INK.into()); }
            *color = INK.into();
        }
        // On the head of a card the number stands on a disc in the color of the page.
        Element::Shape { preset, fill, color, format, .. } if is(name, "number") && preset == "ellipse" && fill == "@lt1" => {
            let Some(to) = next(color, ACCENT, fill, NAME).filter(|_| !chosen(color, format)) else { return; };
            for run in runs(format).filter(|run| says(run, color)) { run.style.color = native.then(|| to.into()); }
            *color = to.into();
        }
        Element::Text { bold, color, format, .. } if format.placeholder.is_none() && format.font_family.as_deref() != Some("@major") => {
            let heads: Vec<Option<String>> = format.paragraphs.iter().take_while(|line| line.runs.iter().all(heavy)).flat_map(|line| &line.runs).map(|run| run.style.color.clone()).collect();
            if let Some(Some(from)) = heads.first() {
                // The name of a card, or an emphasized sentence. Where the ink stands for an accent, these words say it, though the
                // whole text has it: see `composition_blocks::Page::meant`. Where the words below a name say it too, somebody has given it to all of them.
                if heads.iter().any(|color| color.as_ref() != Some(from)) || from == INK && (native || color != INK || runs(format).any(|run| !heavy(run) && says(run, INK))) { return; }
                let accent = if from == SECOND { SECOND } else if from == INK { sentence.unwrap_or(ACCENT) } else { ACCENT };
                let Some(to) = next(from, accent, ground, if sentence.is_some() || accent == SECOND { LARGE } else { NAME }) else { return; };
                for run in runs(format).filter(|run| heavy(run) && says(run, from)) { run.style.color = Some(to.into()); }
                if to == INK && color == from { *color = INK.into(); }
            } else if *bold || sentence.is_some() {
                // The whole message, the name of a lane, or the words of a tile.
                if color == INK && (native || !runs(format).any(|run| !heavy(run) && says(run, INK))) { return; }
                let Some(to) = next(color, ACCENT, ground, NAME) else { return; };
                for run in runs(format) {
                    if to == INK { if says(run, ACCENT) || run.style.color.is_none() && !heavy(run) { run.style.color = Some(INK.into()); } }
                    else if says(run, INK) && !heavy(run) { run.style.color = None; }
                }
                *color = to.into();
            }
        }
        _ => {}
    }
}
