//! What another theme does to the managed parts of a deck. Most colors of a part name a slot of the theme, and such a color follows it. The others
//! were worked out when the part was drawn: a pale tint of the accent color, words that can be read on it, the color of a good value.
use super::{charts::{broken, keeping}, enlarge, state::{self, render_hash, PartInstance}, with_look, with_text_hint, PartLook};
use crate::{design::{resolve_color, slide_theme, Theme, ThemeFonts, COLOR_KEYS}, document::{Document, ImportedOrigin}, model::{Deck, Element}, Result};
use serde_json::Value;

/// Gives the parts of `deck`, which is that of `before` after an edit, the colors that they have in the theme that their slides got with it. Their
/// words, sizes, places and boxes stay, unless a text has no room in the typefaces of the theme: then the part is drawn again for its frame, as an
/// update draws it. A part that was changed by hand, also in this edit, is left alone, and one that cannot be drawn any more keeps what it has.
pub(crate) fn follow(before: &Document, deck: &mut Deck, parts: &mut Vec<PartInstance>) -> Result<()> {
    let default = Theme::default();
    let Deck { slides, design, .. } = deck;
    let mut crowded = Vec::new();
    for part in parts.iter_mut() {
        let Some(known) = before.parts.iter().find(|known| known.slide_id == part.slide_id && known.element_id == part.element_id) else { continue; };
        if known.edited() || known.digest() != part.digest() { continue; }
        let Some(source) = before.deck.slides.iter().find(|slide| slide.id == part.slide_id) else { continue; };
        let Some(slide) = slides.iter_mut().find(|slide| slide.id == part.slide_id) else { continue; };
        let was = slide_theme(source, before.deck.design.as_ref()).unwrap_or(&default);
        let now = slide_theme(slide, design.as_ref()).unwrap_or(&default);
        if same(was, now) { continue; }
        let Some(original) = source.elements.iter().find(|element| element.bounds().0 == part.element_id) else { continue; };
        let Some(element) = slide.elements.iter_mut().find(|element| element.bounds().0 == part.element_id) else { continue; };
        let (mut shown, changed) = (serde_json::to_value(original)?, serde_json::to_value(&*element)?);
        for side in ["x", "y", "width", "height"] { if let (Some(to), Some(from)) = (shown.get_mut(side), changed.get(side)) { to.clone_from(from); } }
        // `apply_theme` gives a color that is one of the former theme the name of its slot.
        let meant = |color: &str| resolve_color(color, Some(was)).to_ascii_uppercase();
        if !alike("", &shown, &changed, &|_, left, right| is_color(left) && is_color(right) && meant(left) == meant(right)) { continue; }
        if was.colors != now.colors {
            // With the fonts that the part was measured with, the two drawings differ in nothing but their colors. As a rule those are the fonts of the deck. A
            // part that was made in an earlier design has the lines and labels that had room in the fonts of that one.
            let named = |key: &str, left: &str, right: &str| key == "id" || key == "element_id" || is_color(left) && is_color(right);
            let mut tried: Vec<ThemeFonts> = Vec::new();
            for fonts in [was.fonts.clone(), default.fonts.clone()].into_iter().chain(crate::design_presets::typefaces()) {
                if tried.iter().any(|known| known.minor == fonts.minor && known.east_asian == fonts.east_asian) { continue; }
                let draw = |theme: &Theme| drawn(part, original, &Theme { colors: theme.colors.clone(), fonts: fonts.clone(), name: was.name.clone() });
                if let Some(old) = draw(was).filter(|old| pieces(&shown, old)) {
                    if let Some(new) = draw(now).filter(|new| alike("", &old, new, &named)) { recolor(&mut shown, &old, &new); break; }
                }
                tried.push(fonts);
            }
        }
        *element = serde_json::from_value(shown)?;
        if was.colors != now.colors { crate::composition_table::settle_ink(element, [was, now]); }
        *part.digest_mut() = render_hash(element)?;
        if typefaces(was) != typefaces(now) && crate::layout::first_overflow(std::slice::from_ref(&*element), now)?.is_some() { crowded.push((part.slide_id.clone(), part.element_id.clone())); }
    }
    for (slide, id) in crowded { state::draw_again(before, deck, parts, &slide, &id); }
    Ok(())
}

fn typefaces(theme: &Theme) -> [&str; 4] { let fonts = &theme.fonts; [&fonts.major, &fonts.minor, &fonts.east_asian, &fonts.complex_script] }

/// The slides of a deck that have groups, with nothing else on them, for `overflowing`.
pub(crate) fn groups(deck: &mut Deck) -> Deck {
    let group = |element: &Element| matches!(element, Element::Group { .. });
    let slides = deck.slides.iter_mut().filter(|slide| slide.elements.iter().any(group)).map(|slide| crate::model::sketch(slide, group)).collect();
    crate::model::sketched(deck, slides)
}

/// The groups with a text that had room in `before` and has none in the typefaces of `after`: the page, the ID and the text. A part that `follow` will draw again
/// is not among them.
pub(crate) fn overflowing(before: &Deck, after: &mut Deck, parts: &[PartInstance], origin: Option<&ImportedOrigin>) -> Result<Vec<(usize, String, String)>> {
    let default = Theme::default();
    let room = |element: &Element, theme: &Theme| crate::layout::first_overflow(std::slice::from_ref(element), theme).map(|text| text.is_none());
    let mut guard = state::NativeRegenerationGuard::of(origin);
    let mut found = Vec::new();
    for slide in &before.slides {
        let Some(page) = after.slides.iter().position(|now| now.id == slide.id) else { continue; };
        let was = slide_theme(slide, before.design.as_ref()).unwrap_or(&default);
        let now = slide_theme(&after.slides[page], after.design.as_ref()).unwrap_or(&default).clone();
        if typefaces(was) == typefaces(&now) { continue; }
        for group in &slide.elements {
            let id = group.bounds().0;
            let Some(element) = after.slides[page].elements.iter().find(|element| element.bounds().0 == id) else { continue; };
            if room(element, &now)? || !room(group, was)? { continue; }
            let words = super::layout_overflows(element, &now)?.into_iter().next().map_or_else(String::new, |text| text.text);
            if let Some(part) = parts.iter().find(|part| part.slide_id == slide.id && part.element_id == id && !part.stale) {
                // Its colors do not follow before the edit of the document, so the part is tried as it was.
                let mut alone = crate::model::sketch(&mut after.slides[page], |_| false);
                alone.elements.push(group.clone());
                let mut trial = crate::model::sketched(after, vec![alone]);
                if state::change_in_deck(&mut trial, &mut vec![part.clone()], &slide.id, id, &part.spec, true, &mut guard).is_ok_and(|(dropped, _)| dropped.is_empty()) { continue; }
            }
            found.push((page, id.to_owned(), words));
        }
    }
    Ok(found)
}

fn same(was: &Theme, now: &Theme) -> bool { was.colors == now.colors && was.name == now.name && typefaces(was) == typefaces(now) }

/// The part as it is drawn in `theme`, for the size and with the look and the text sizes that it has, but for the ink of a header. One that came to another page
/// with its slide is drawn as on the former one.
fn drawn(part: &PartInstance, shown: &Element, theme: &Theme) -> Option<Value> {
    let (across, down) = part.scaled.as_ref().map_or((1.0, 1.0), |scaled| (scaled.across, scaled.down));
    let hint = match (&part.text_finish, shown) {
        (Some(rules), Element::Group { view_width, view_height, .. }) => crate::guided::finish_hint(rules, &part.spec, view_width / across, view_height / down),
        _ => None,
    };
    let look = PartLook::kept(&part.spec, part.look, PartLook::default());
    let (mut element, _) = with_look(look, || with_text_hint(hint, || keeping(broken(&part.spec), || enlarge::create(&part.element_id, &part.spec, theme, part.text_up_to)))).ok()?;
    crate::composition_table::without_ink(&mut element);
    serde_json::to_value(element).ok()
}

/// How an element says a color: `none`, the name of a slot of the theme, or six digits.
fn is_color(value: &str) -> bool {
    value == "none" || value.strip_prefix('@').map_or_else(|| value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit()), |slot| COLOR_KEYS.contains(&slot))
}

/// Whether two drawings differ at most in strings that `same` takes for one another. It gets the name of their field with them.
fn alike(key: &str, left: &Value, right: &Value, same: &dyn Fn(&str, &str, &str) -> bool) -> bool {
    match (left, right) {
        (Value::Object(left), Value::Object(right)) => left.len() == right.len() && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| alike(key, value, other, same))),
        (Value::Array(left), Value::Array(right)) => left.len() == right.len() && left.iter().zip(right).all(|(left, right)| alike(key, left, right, same)),
        (Value::String(left), Value::String(right)) => left == right || same(key, left, right),
        _ => left == right,
    }
}

/// Whether two drawings have the same pieces, whatever their sizes and colors. Their IDs do not tell: some diagrams put a hash of their colors
/// into them, and a part keeps those that it was drawn with.
fn pieces(left: &Value, right: &Value) -> bool {
    // A rectangle that was written to a file may come back as another kind of shape.
    let kind = |value: &Value| value["type"].as_str().map_or("", |kind| if matches!(kind, "rect" | "polygon") { "shape" } else { kind }).to_owned();
    kind(left) == kind(right) && match (left["children"].as_array(), right["children"].as_array()) {
        (Some(left), Some(right)) => left.len() == right.len() && left.iter().zip(right).all(|(left, right)| pieces(left, right)),
        (left, right) => left.is_none() && right.is_none(),
    }
}

/// Gives `shown` the colors of `new` where it has those of `old`.
fn recolor(shown: &mut Value, old: &Value, new: &Value) {
    match (shown, old, new) {
        (Value::Object(shown), Value::Object(old), Value::Object(new)) => for (key, old) in old {
            if let (Some(shown), Some(new)) = (shown.get_mut(key), new.get(key).filter(|new| *new != old)) { recolor(shown, old, new); }
        },
        (Value::Array(shown), Value::Array(old), Value::Array(new)) => {
            let even = shown.len() == old.len();
            for (index, (old, new)) in old.iter().zip(new).enumerate().filter(|(_, (old, new))| old != new) {
                // Guided creation gives a format to every cell of a table, also to those that the drawing says nothing about.
                let place = if old.get("row").is_some() { shown.iter().position(|entry| entry["row"] == old["row"] && entry["column"] == old["column"]) } else { Some(index).filter(|_| even) };
                if let Some(place) = place { recolor(&mut shown[place], old, new); }
            }
        }
        (Value::String(shown), Value::String(old), Value::String(new)) if is_color(old) && is_color(new) && shown.eq_ignore_ascii_case(old) => shown.clone_from(new),
        _ => {}
    }
}
