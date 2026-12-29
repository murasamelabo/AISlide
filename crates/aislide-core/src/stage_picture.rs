//! The picture of a slide that opens, divides or closes a deck: how it is cut to its frame, and what makes words on it readable.
//!
//! It is an ordinary picture with the name `{id}-picture`, so that whatever changes a picture changes this one, in PowerPoint too. Under words that
//! stand on it lies a veil, `{id}-veil`: a shape with a gradient in a dark shade of the design. How dense it is follows from its color alone and
//! holds for a white picture, which is the worst one for light words. So it is right for every picture that anybody puts there later. It is that dense
//! as far as the longest line on the picture reaches (`settle`), and thins out behind it, so that the rest of the picture is seen as it is.
use crate::{
    composition::{CompositionBlock, PicturePlace},
    design::{contrast, slide_theme, Theme},
    media::{cover, enlarged, inspect_raster, PIXELS},
    model::{covered, valid_text, Deck, Element, Slide, TextAlign},
    preset_stages::Manner,
    visual::{Gradient, GradientStop, PictureMask, ShapeAdjustment, VisualStyle},
    Error, Result,
};

type Frame = [f64; 4];

/// What the picture and its veil are called behind the ID of their slide or composition.
pub(crate) const PICTURE: &str = "-picture";
pub(crate) const VEIL: &str = "-veil";

/// The contrast of words on the veil. Rounded colors still have the 4.5 that small words need.
const READABLE: f64 = 4.6;

/// The veil at the left edge of its slide and at the end of the words, as far as they do not need more.
const DENSITY: [f64; 2] = [0.86, 0.62];
/// How far behind the longest line the veil stays that dense, in parts of its width. Another program may measure that line a little wider.
const MARGIN: f64 = 0.025;
/// How the veil thins out behind that: the way to each place, in parts of its width, and what is left of it there. It begins and ends gently, because an
/// edge would be seen on a light picture. At the right edge of the slide it is nothing.
const FALL: [[f64; 2]; 7] = [[0.04, 0.965], [0.08, 0.86], [0.12, 0.66], [0.16, 0.41], [0.2, 0.19], [0.24, 0.06], [0.28, 0.015]];
/// Two ends of the words that are nearer to each other than this are the same one. A file rounds places and sizes.
const SAME_END: f64 = 0.002;

pub(crate) fn is_picture(element: &Element) -> bool { matches!(element, Element::Picture { id, .. } if id.ends_with(PICTURE)) }

pub(crate) fn misplaced(slot: &str) -> Error {
    Error::Invalid(format!("slot {slot} takes no picture block; it goes into the slot picture of structure/cover, structure/section, focus/statement, text/quote and structure/closing, and an image block anywhere else"))
}

/// The dark shade of a color of the theme that a veil has.
fn shade(source: &str, theme: &Theme) -> String {
    let color = source.strip_prefix('@').and_then(|slot| theme.colors.get(slot)).map_or("000000", String::as_str);
    let channel = |at: usize| color.get(at..at + 2).and_then(|digits| u8::from_str_radix(digits, 16).ok()).unwrap_or(0);
    [0, 2, 4].map(|at| format!("{:02X}", (f64::from(channel(at)) * 0.42).round() as u8)).concat()
}

/// How dense a veil of this color has to be so that words in `ink` can be read on it over a white picture. `None` where they cannot be on the color itself.
fn needed(color: &str, ink: &str, theme: &Theme) -> Option<f64> {
    let over_white = |density: f64| [0, 2, 4].map(|at| {
        let own = color.get(at..at + 2).and_then(|digits| u8::from_str_radix(digits, 16).ok()).map_or(0.0, f64::from);
        format!("{:02X}", (own * density + 255.0 * (1.0 - density)).round() as u8)
    }).concat();
    (0..=100).map(|step| f64::from(step) / 100.0).find(|density| contrast(ink, &over_white(*density), Some(theme)).is_some_and(|ratio| ratio >= READABLE))
}

/// The color of words on a picture: the light one of the theme, or white where that is not light enough.
pub(crate) fn ink(manner: &Manner, theme: &Theme) -> &'static str { if needed(&shade(manner.veil, theme), "@lt1", theme).is_some() { "@lt1" } else { "FFFFFF" } }

/// The stops of a veil. `column` is where the words end, in parts of its width; the second stop is there.
fn stops(source: &str, column: f64, theme: &Theme) -> Vec<GradientStop> {
    let color = shade(source, theme);
    let least = needed(&color, "@lt1", theme).or_else(|| needed(&color, "FFFFFF", theme)).unwrap_or(1.0);
    let [left, end] = DENSITY.map(|density| density.max(least));
    // A file keeps places in thousandths of a percent.
    let kept = |value: f64| (value * 100_000.0).round() / 100_000.0;
    let mut places = vec![(0.0, left), (column, end)];
    let rest = 1.0 - column;
    if rest > SAME_END {
        // There is less room for it where the words go nearly all the way across.
        let squeezed = (rest * 0.8 / FALL[FALL.len() - 1][0]).min(1.0);
        places.extend(FALL.map(|[way, part]| (column + way * squeezed, end * part)));
        places.push((1.0, 0.0));
    }
    places.into_iter().map(|(offset, opacity)| GradientStop { offset: kept(offset), color: color.clone(), opacity: kept(opacity) }).collect()
}

/// The veil over a picture in `frame`, as if the words went all the way across it. `settle` finds out where they end.
fn veil(id: String, [x, y, width, height]: Frame, manner: &Manner, theme: &Theme) -> Element {
    let stops = stops(manner.veil, 1.0, theme);
    Element::Rect { id, x, y, width, height, fill: stops[0].color.clone(), visual: Some(VisualStyle { gradient: Some(Gradient::Linear { angle: 0.0, stops }), ..Default::default() }) }
}

/// The colors of which a veil can have a shade.
const SOURCES: [&str; 2] = ["@accent1", "@dk1"];

/// Gives the veil of a slide the shade that it has in another theme. A color that somebody has chosen stays.
pub(crate) fn recolor(element: &mut Element, [was, now]: [&Theme; 2]) {
    let Some((source, column)) = made(element, was) else { return; };
    set(element, source, column, now);
}

fn set(element: &mut Element, source: &str, column: f64, theme: &Theme) {
    let Element::Rect { fill, visual: Some(VisualStyle { gradient: Some(Gradient::Linear { stops: own, .. }), .. }), .. } = element else { return; };
    *own = stops(source, column, theme);
    fill.clone_from(&own[0].color);
}

/// The color of the theme from which a veil has its shade, and where the words end for which it was made. `None` for one that somebody has changed.
fn made(element: &Element, theme: &Theme) -> Option<(&'static str, f64)> {
    let Element::Rect { id, visual: Some(VisualStyle { gradient: Some(Gradient::Linear { stops: own, .. }), .. }), .. } = element else { return None; };
    let column = own.get(1).filter(|_| id.ends_with(VEIL))?.offset;
    let near = |one: f64, other: f64| (one - other).abs() < 0.0005;
    SOURCES.into_iter().find(|source| {
        let stops = stops(source, column, theme);
        stops.len() == own.len() && stops.iter().zip(own).all(|(made, own)| made.color == own.color && near(made.offset, own.offset) && near(made.opacity, own.opacity))
    }).map(|source| (source, column))
}

/// The right end of the longest line of a text, or of its frame where that is not known.
fn end(element: &Element, theme: &Theme) -> f64 {
    let [left, _, across, _] = covered(element);
    let element = &*crate::autofit::drawn(element);
    let (Element::Text { text, font_size, bold, format, .. } | Element::Shape { text, font_size, bold, format, .. }) = element else { return left + across; };
    let (_, x, _, width, height) = element.bounds();
    let aligned = format.paragraphs.iter().filter_map(|paragraph| paragraph.alignment).chain([format.alignment]).any(|alignment| alignment != TextAlign::Left);
    if aligned || (left, across) != (x, width) { return left + across; }
    let [inset, _, room, _] = element.content_frame();
    crate::layout::graph_rich_metrics(text, room, height.max(4096.0), *font_size, *bold, format, theme).map_or(x + width, |measured| x + inset + f64::from(measured.measured_width))
}

/// Whether an element has words that stand on a veil in this place.
fn stands_on(element: &Element, [left, top, across, down]: Frame) -> bool {
    let words = match element { Element::Text { text, .. } => text, Element::Shape { text, fill, .. } if fill == "none" => text, _ => return false };
    let [x, y, width, height] = covered(element);
    !words.trim().is_empty() && element.visual().is_none_or(|visual| !visual.hidden) && x < left + across && x + width > left && y < top + down - 0.5 && y + height > top + 0.5
}

/// Lets the veil of a slide end with the words on it, and tells whether it has another end now. One that somebody has changed stays, and so does one
/// without words.
pub(crate) fn settle(elements: &mut [Element], theme: &Theme) -> bool {
    let Some(at) = elements.iter().position(|element| element.bounds().0.ends_with(VEIL)) else { return false; };
    let Some((source, column)) = made(&elements[at], theme) else { return false; };
    let (_, x, y, width, height) = elements[at].bounds();
    let words = elements[at + 1..].iter().filter(|element| stands_on(element, [x, y, width, height]));
    let Some(end) = words.map(|element| end(element, theme)).reduce(f64::max) else { return false; };
    let wanted = ((((end - x) / width + MARGIN) * 1000.0).ceil() / 1000.0).clamp(0.0, 1.0);
    if (wanted - column).abs() < SAME_END { return false; }
    set(&mut elements[at], source, wanted, theme);
    true
}

/// `settle` for all slides of a deck.
pub(crate) fn settle_all(deck: &mut Deck) {
    let usual = Theme::default();
    let Deck { slides, design, .. } = deck;
    for slide in slides { let theme = slide_theme(slide, design.as_ref()).unwrap_or(&usual); settle(&mut slide.elements, theme); }
}

/// `settle` for the slides of `after` on which an edit has changed anything.
pub(crate) fn follow(before: &Deck, after: &mut Deck) -> bool {
    let usual = Theme::default();
    let Deck { slides, design, .. } = after;
    let mut any = false;
    for (index, slide) in slides.iter_mut().enumerate().filter(|(_, slide)| slide.elements.iter().any(|element| element.bounds().0.ends_with(VEIL))) {
        let same = |previous: &&Slide| previous.id == slide.id;
        let was = before.slides.get(index).filter(same).or_else(|| before.slides.iter().find(same));
        let theme = slide_theme(slide, design.as_ref()).unwrap_or(&usual);
        // A picture is large, and where the words end does not go by it.
        let words = |slide: &Slide| serde_json::to_vec(&slide.elements.iter().filter(|element| !matches!(element, Element::Picture { .. })).collect::<Vec<_>>()).ok();
        if was.is_some_and(|was| words(was) == words(slide) && slide_theme(was, before.design.as_ref()).unwrap_or(&usual) == theme) { continue; }
        any |= settle(&mut slide.elements, theme);
    }
    any
}

/// The words on the picture of a slide that reach beyond the dense part of its veil, if it has one: somebody has written or moved them in another program,
/// or has changed the veil.
pub(crate) fn beyond<'a>(elements: &'a [Element], theme: &Theme) -> Vec<&'a str> {
    let Some(at) = elements.iter().position(|element| element.bounds().0.ends_with(VEIL)) else { return Vec::new(); };
    let Element::Rect { x, y, width, height, fill, visual: Some(VisualStyle { gradient: Some(Gradient::Linear { angle: 0.0, stops }), .. }), .. } = &elements[at] else { return Vec::new(); };
    let Some(least) = needed(fill, "@lt1", theme).or_else(|| needed(fill, "FFFFFF", theme)) else { return Vec::new(); };
    // A file rounds densities, and `READABLE` is a little more than words need.
    let dense = stops.iter().take_while(|stop| stop.opacity >= least - 0.005).last().map_or(*x, |stop| x + stop.offset * width);
    elements[at + 1..].iter().filter(|element| stands_on(element, [*x, *y, *width, *height]) && end(element, theme) > dense + 1.0).map(|element| element.bounds().0).collect()
}

/// Rounded corners for a picture that stands free on its page.
fn corners(frame: Frame, radius: f64) -> Option<VisualStyle> {
    let value = (radius / frame[2].min(frame[3]) * 100_000.0).round() as i32;
    (radius > 0.0).then(|| VisualStyle { picture_mask: Some(PictureMask::RoundRect), adjustments: vec![ShapeAdjustment { name: "adj".into(), value: value.clamp(0, 50_000) }], ..Default::default() })
}

/// The radius of a picture at this place: one that reaches the edges of the page has none.
fn radius(manner: &Manner, place: PicturePlace, scale: f64) -> f64 { if place == PicturePlace::Full { 0.0 } else { manner.radius * scale } }

/// The picture of a slide in its frame, and the veil that goes over it where the words stand on it. `scale` is how large the page is beside the usual one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn elements(id: &str, block: &CompositionBlock, frame: Frame, place: PicturePlace, manner: &Manner, theme: &Theme, scale: f64) -> Result<Vec<Element>> {
    let CompositionBlock::Picture { base64, mime_type, alt, focus, .. } = block else { return Err(Error::Invalid(format!("the slot picture takes a picture block, not {}", block.kind_name()))); };
    valid_text(alt, 500)?;
    if focus.iter().flatten().any(|value| !(0.0..=1.0).contains(value)) { return Err(Error::Invalid("the focus of a picture is a point in parts of its width and its height, each from 0 to 1".into())); }
    let info = inspect_raster(base64, mime_type)?;
    // A preset photo knows its own point.
    let focus = focus.unwrap_or_else(|| crate::photos::by_hash(&info.sha256).map_or([0.5; 2], |photo| photo.focus));
    if u64::from(info.width) * u64::from(info.height) > PIXELS {
        return Err(Error::Limit(format!("the picture has {} x {} pixels, and a slide can show {PIXELS} of them; resize it to 2560 on its longest side, for example with prepare_assets", info.width, info.height)));
    }
    let [x, y, width, height] = frame;
    let mut made = vec![Element::Picture {
        id: format!("{id}{PICTURE}"), x, y, width, height, base64: base64.clone(), mime_type: mime_type.clone(), alt: alt.trim().into(),
        crop: cover([f64::from(info.width), f64::from(info.height)], [width, height], focus), visual: corners(frame, radius(manner, place, scale)), svg: None,
    }];
    if place == PicturePlace::Full { made.push(veil(format!("{id}{VEIL}"), frame, manner, theme)); }
    Ok(made)
}

/// Cuts a picture anew to the frame that it has, around `focus` or else the middle of what it shows.
pub(crate) fn recut(element: &mut Element, focus: Option<[f64; 2]>) {
    let Element::Picture { base64, mime_type, width, height, crop, .. } = element else { return; };
    let Ok(info) = inspect_raster(base64, mime_type) else { return; };
    let middle = [(crop.left + 1.0 - crop.right) / 2.0, (crop.top + 1.0 - crop.bottom) / 2.0];
    *crop = cover([f64::from(info.width), f64::from(info.height)], [*width, *height], focus.unwrap_or(middle));
}

/// Gives a picture the frame of `now` and, unless somebody has given it a look of its own since `was`, the corners as well.
pub(crate) fn put(element: &mut Element, was: &Element, now: &Element) {
    let Element::Picture { x, y, width, height, visual, .. } = element else { return; };
    (_, *x, *y, *width, *height) = now.bounds();
    if visual.as_ref() == was.visual() { *visual = now.visual().cloned(); }
    recut(element, None);
}

/// Whether a picture is cut anew where its frame gets another shape: one of these slides that fills its frame unstretched, also where nothing had to be cut
/// off for that.
pub(crate) fn is_cut(element: &Element) -> bool {
    let Element::Picture { base64, mime_type, width, height, crop, .. } = element else { return false; };
    is_picture(element) && inspect_raster(base64, mime_type).is_ok_and(|info| {
        let (_, [across, down]) = enlarged([f64::from(info.width), f64::from(info.height)], crop, [*width, *height]);
        (across / down / (width / height) - 1.0).abs() < 0.01
    })
}

/// Brings the picture and the veil of a slide from the frame that one design has for them to that of another. What somebody has put elsewhere stays.
pub(crate) fn turn(elements: &mut [Element], [was, now]: [Frame; 2], place: PicturePlace, manner: &Manner, theme: &Theme) {
    for element in elements {
        let (id, x, y, width, height) = element.bounds();
        if !crate::restage::close([x, y, width, height], was) { continue; }
        if id.ends_with(VEIL) && matches!(element, Element::Rect { .. }) { *element = veil(id.to_owned(), now, manner, theme); }
        else if is_picture(element) {
            if let Element::Picture { x, y, width, height, visual, .. } = element {
                [*x, *y, *width, *height] = now;
                let mut look = visual.take().unwrap_or_default();
                let made = corners(now, radius(manner, place, 1.0)).unwrap_or_default();
                (look.picture_mask, look.adjustments) = (made.picture_mask, made.adjustments);
                *visual = (look != VisualStyle::default()).then_some(look);
            }
            recut(element, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White words over every color that a picture can have, and the color of the veil in all designs and with light accents.
    #[test]
    fn a_veil_is_dense_enough_for_every_picture() {
        for preset in crate::design_presets::catalog().unwrap() {
            for accent in [None, Some("FFD54A"), Some("FFFFFF")] {
                let mut theme = preset.design.theme.clone();
                if let Some(accent) = accent { theme.colors.insert("accent1".into(), accent.into()); }
                let manner = crate::preset_stages::manner(&preset.id);
                for column in [0.3, 0.7, 0.97, 1.0] {
                    let stops = stops(manner.veil, column, &theme);
                    assert!(stops.windows(2).all(|pair| pair[0].offset <= pair[1].offset && pair[0].opacity >= pair[1].opacity) && stops[1].offset == column, "{} {accent:?} {column}: {stops:?}", preset.id);
                    assert!(column == 1.0 || stops[stops.len() - 1].offset == 1.0 && stops[stops.len() - 1].opacity == 0.0, "{} {accent:?} {column}: {stops:?}", preset.id);
                }
                let stops = stops(manner.veil, 0.7, &theme);
                let own = |at: usize| f64::from(u8::from_str_radix(&stops[0].color[at..at + 2], 16).unwrap());
                for ground in [[255.0; 3], [0.0; 3], [255.0, 255.0, 0.0], [0.0, 255.0, 255.0], [128.0; 3]] {
                    let mixed: String = [0, 2, 4].iter().zip(ground).map(|(at, ground)| format!("{:02X}", (own(*at) * stops[1].opacity + ground * (1.0 - stops[1].opacity)).round() as u8)).collect();
                    let ratio = contrast(ink(&manner, &theme), &mixed, Some(&theme)).unwrap();
                    assert!(ratio >= 4.5, "{} {accent:?} {ground:?}: {ratio}", preset.id);
                }
            }
        }
    }

    #[test]
    fn a_picture_keeps_its_focus_in_view() {
        for (focus, expected) in [([0.5, 0.5], [0.25, 0.25]), ([0.0, 0.5], [0.0, 0.5]), ([1.0, 0.0], [0.5, 0.0]), ([0.4, 0.5], [0.15, 0.35])] {
            let crop = cover([2000.0, 1000.0], [500.0, 500.0], focus);
            assert!((crop.left - expected[0]).abs() < 1e-9 && (crop.right - expected[1]).abs() < 1e-9 && crop.top == 0.0 && crop.bottom == 0.0, "{focus:?}: {crop:?}");
            crop.validate().unwrap();
        }
        let crop = cover([1000.0, 2000.0], [1280.0, 320.0], [0.5, 1.0]);
        assert!((crop.top - 0.875).abs() < 1e-9 && crop.bottom == 0.0, "{crop:?}");
    }
}
