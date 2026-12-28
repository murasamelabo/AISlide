use super::{PartFit, PartSpec};
use crate::{model::Element, Error, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const CANVAS_WIDTH: f64 = 1152.0;
const LOCAL_AREA: f64 = 0.03;
const SQUARE: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity { Free, Tolerant, Strict }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding { None, Area, Count, Geography }

/// Every category declares whether its data meaning lives in shape, area, count or geography.
const ENCODINGS: [(&str, Encoding); 37] = [
    ("interactive", Encoding::None),
    ("pie-chart", Encoding::None), ("vertical-bar-graph", Encoding::None), ("add-vertical-bar-graph", Encoding::None), ("100-add-vertical-bar-graph", Encoding::None),
    ("horizontal-bar-graph", Encoding::None), ("area-graph", Encoding::None), ("water-fall", Encoding::None), ("line-graph", Encoding::None),
    ("infographic", Encoding::Count), ("scatter", Encoding::None), ("tree", Encoding::None), ("pyramid", Encoding::None), ("flow", Encoding::None),
    ("vertical-flow", Encoding::None), ("cycle", Encoding::None), ("before-after", Encoding::None), ("map", Encoding::Geography), ("puzzle", Encoding::None),
    ("radiation", Encoding::None), ("correlation", Encoding::None), ("matrix", Encoding::None), ("venn", Encoding::None), ("cross", Encoding::None),
    ("set", Encoding::None), ("list-set", Encoding::None), ("contrast", Encoding::None), ("scale-contrast", Encoding::Area), ("grow", Encoding::Area),
    ("layer", Encoding::None), ("triangle", Encoding::None), ("step", Encoding::None), ("gantt-chart", Encoding::None), ("list", Encoding::None),
    ("list-horizontal", Encoding::None), ("list-enumeration", Encoding::None), ("ranking", Encoding::None),
];

#[derive(Clone, Debug, Serialize)]
pub struct AspectProfile {
    pub layout: &'static str,
    pub canvas: [f64; 2],
    pub sensitivity: Sensitivity,
    pub encoding: Encoding,
    pub markers: usize,
    pub tolerance: Option<f64>,
    pub reasons: Vec<String>,
}

fn encoding(category: &str) -> Result<Encoding> {
    if category == "diagram" { return Ok(Encoding::None); }
    ENCODINGS.iter().find(|entry| entry.0 == category).map(|entry| entry.1)
        .ok_or_else(|| Error::Invalid(format!("part category {category} must declare its aspect encoding")))
}

pub(super) fn frame(element: &Element) -> [f64; 4] {
    match element {
        Element::Text { x, y, width, height, .. } | Element::Rect { x, y, width, height, .. } | Element::Polygon { x, y, width, height, .. }
        | Element::Shape { x, y, width, height, .. } | Element::Table { x, y, width, height, .. } | Element::Chart { x, y, width, height, .. }
        | Element::Picture { x, y, width, height, .. } | Element::Connector { x, y, width, height, .. } | Element::Group { x, y, width, height, .. } => [*x, *y, *width, *height],
    }
}

fn square(width: f64, height: f64) -> bool { width >= 8.0 && (width - height).abs() <= width.max(height) * SQUARE }

fn diagonal(points: &[[f64; 2]], closed: bool) -> bool {
    let edges = if closed { points.len() } else { points.len().saturating_sub(1) };
    (0..edges).any(|index| { let (a, b) = (points[index], points[(index + 1) % points.len()]); (a[0] - b[0]).abs() > 1e-6 && (a[1] - b[1]).abs() > 1e-6 })
}

/// Rendered geometry, not the category, decides how an element tolerates per-axis stretching.
fn classify(element: &Element) -> (Sensitivity, &'static str) {
    match element {
        Element::Picture { .. } => (Sensitivity::Strict, "images"),
        Element::Rect { width, height, .. } if square(*width, *height) => (Sensitivity::Strict, "square tiles"),
        // What nobody sees has no form to keep: such a shape holds the text below the icon of a diagram node.
        Element::Shape { fill, stroke_width, .. } if fill == "none" && *stroke_width == 0.0 => (Sensitivity::Free, ""),
        Element::Shape { width, height, rotation, preset, .. } => {
            if square(*width, *height) { (Sensitivity::Strict, "circles or square markers") }
            else if *rotation != 0.0 { (Sensitivity::Tolerant, "rotated shapes") }
            else if matches!(preset.as_str(), "rect" | "roundRect") { (Sensitivity::Free, "") }
            else { (Sensitivity::Tolerant, "arrows, chevrons or ovals") }
        }
        Element::Polygon { points, .. } if points.len() > 8 => (Sensitivity::Strict, "curved outlines"),
        Element::Polygon { points, .. } if diagonal(points, true) => (Sensitivity::Tolerant, "diagonal edges"),
        Element::Connector { width, height, routing, .. } => {
            let straight = [[0.0, 0.0], [1.0, 1.0]];
            let points = routing.as_ref().map_or(&straight[..], |routing| routing.points.as_slice());
            if *width > 1.0 && *height > 1.0 && diagonal(points, false) { (Sensitivity::Tolerant, "diagonal connectors") } else { (Sensitivity::Free, "") }
        }
        Element::Group { children, .. } => children.iter().map(classify).max_by_key(|entry| entry.0).unwrap_or((Sensitivity::Free, "")),
        _ => (Sensitivity::Free, ""),
    }
}

fn local(element: &Element, canvas_area: f64) -> bool { let [_, _, width, height] = frame(element); width * height <= canvas_area * LOCAL_AREA }

/// Small square markers and images are re-squared after stretching, so they never distort.
pub(crate) fn is_marker(element: &Element, canvas_area: f64) -> bool {
    matches!(element, Element::Picture { .. } | Element::Rect { .. } | Element::Shape { .. })
        && classify(element).0 == Sensitivity::Strict && local(element, canvas_area)
}

/// Whether `is_marker` takes a shape of this size on the 1152x512 part canvas for a marker: about square and small.
pub(crate) fn marker_frame(width: f64, height: f64) -> bool { square(width, height) && width * height <= 1152.0 * 512.0 * LOCAL_AREA }

/// The least height at which a shape `width` wide is clearly taller than square, so that `is_marker` never takes it for a marker.
pub(crate) fn taller_than_square(width: f64) -> f64 { width / (1.0 - SQUARE) + 1.0 }

/// Whether a shape of this size counts as square (`classify`), whatever the area of its canvas.
pub(crate) fn about_square(width: f64, height: f64) -> bool { square(width, height) }

/// Gives an element that was stretched by these factors of its page or its group (`model::placed`) its form back, in the middle of its place.
pub(crate) fn restore_marker(element: &mut Element, horizontal: f64, vertical: f64) {
    let (horizontal, vertical) = if crate::native::lies_on_side(crate::model::turn(element), (horizontal, vertical)) { (vertical, horizontal) } else { (horizontal, vertical) };
    let scale = horizontal.min(vertical);
    if let Element::Picture { x, y, width, height, .. } | Element::Rect { x, y, width, height, .. } | Element::Shape { x, y, width, height, .. } = element {
        let (fitted_width, fitted_height) = (*width * scale / horizontal, *height * scale / vertical);
        *x += (*width - fitted_width) / 2.0; *y += (*height - fitted_height) / 2.0;
        *width = fitted_width; *height = fitted_height;
    }
}

/// What went along with a drawing that was stretched as a whole (`state::resize_canvas`): the frames that its markers would have if they did not keep their
/// form, and the points that the lines at them had before (`follow_markers`), by their IDs.
#[derive(Default)]
pub(crate) struct Kept { pub places: BTreeMap<String, [f64; 4]>, pub lines: BTreeMap<String, Vec<[f64; 2]>> }

/// A shape that kept its form: the frame it would have otherwise, its own frame and what form it is.
struct Marker { place: [f64; 4], frame: [f64; 4], preset: String }

/// Moves the ends of lines along with the markers that they are fixed to. `places` has the frame that each marker would have if it did not keep its form.
/// The lines were drawn up to the edge of that place, and a marker is smaller. Answers with the points that each of these lines had before, by its ID.
pub(crate) fn follow_markers(children: &mut [Element], places: &BTreeMap<String, [f64; 4]>) -> BTreeMap<String, Vec<[f64; 2]>> {
    let moved: BTreeMap<String, Marker> = children.iter().filter_map(|child| {
        let (place, frame) = (*places.get(child.bounds().0)?, frame(child));
        let preset = if let Element::Shape { preset, .. } = child { preset.clone() } else { "rect".into() };
        place.iter().zip(frame).any(|(place, own)| (place - own).abs() > 1e-6).then(|| (child.bounds().0.to_owned(), Marker { place, frame, preset }))
    }).collect();
    let mut before = BTreeMap::new();
    if moved.is_empty() { return before; }
    for child in children {
        let Element::Connector { id, x, y, width, height, start, end, routing: Some(routing), .. } = child else { continue; };
        let [source, target] = [start, end].map(|end| end.as_ref().and_then(|end| moved.get(&end.element_id)));
        if source.is_none() && target.is_none() { continue; }
        let mut points: Vec<[f64; 2]> = routing.points.iter().map(|point| [*x + point[0] * *width, *y + point[1] * *height]).collect();
        before.insert(id.clone(), points.clone());
        for marker in [source, target] {
            if let Some(marker) = marker { pull(&mut points, marker); }
            points.reverse();
        }
        if !routing.custom { straighten(&mut points); }
        let [(left, across), (top, down)] = [0, 1].map(|axis| {
            let (least, most) = points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(least, most), point| (least.min(point[axis]), most.max(point[axis])));
            (least, (most - least).max(crate::graphs::MIN_CONNECTOR_EXTENT))
        });
        (*x, *y, *width, *height) = (left, top, across, down);
        // A standard form has its bend on a hundred-thousandth of its frame (`ConnectorRouting::native_preset`).
        let steps = if routing.custom { 1e6 } else { 1e5 };
        routing.points = points.iter().map(|point| [(point[0] - left) / across, (point[1] - top) / down].map(|share| (share * steps).round() / steps)).collect();
        // A run of a freeform line that is gone.
        if routing.custom { routing.points.dedup(); }
    }
    before
}

/// Moves the first of `points` from the edge of the place of a marker to its outline. A level or upright run stays where it is, with the labels on it, and
/// only its end moves. A run that would miss the marker there goes along with the end, as far as the marker is smaller than its place.
fn pull(points: &mut [[f64; 2]], Marker { place, frame, preset }: &Marker) {
    let [first, second, ..] = *points else { return; };
    let upright = (first[0] - second[0]).abs() < 0.001;
    if upright || (first[1] - second[1]).abs() < 0.001 {
        let (axis, depth) = if upright { (0, 1) } else { (1, 0) };
        let at = (first[axis] - frame[axis]) / frame[axis + 2];
        if (0.05..=0.95).contains(&at) {
            let far = first[depth] > place[depth] + place[depth + 2] / 2.0;
            let side = match (upright, far) { (true, false) => 0, (false, false) => 1, (true, true) => 2, (false, true) => 3 };
            let inset = crate::preset_shapes::inset(preset, [frame[2], frame[3]], side, at).unwrap_or(0.0);
            points[0][depth] = if far { frame[depth] + frame[depth + 2] - inset } else { frame[depth] + inset };
            return;
        }
    }
    for axis in [0, 1] {
        let to = frame[axis] + (first[axis] - place[axis]) * frame[axis + 2] / place[axis + 2];
        let along = points.iter().take_while(|point| (point[axis] - first[axis]).abs() < 0.001).count();
        let run = if along < points.len() { along } else { 1 };
        for point in points.iter_mut().take(run) { point[axis] = to; }
    }
}

/// Keeps a line one of the standard forms: its bends lie between its ends, and ends that are level or upright to each other need none.
fn straighten(points: &mut Vec<[f64; 2]>) {
    let (first, last) = (points[0], points[points.len() - 1]);
    let aligned = [0, 1].map(|axis| (first[axis] - last[axis]).abs() < crate::graphs::MIN_CONNECTOR_EXTENT);
    if aligned.contains(&true) { *points = vec![first, last]; }
    for axis in [0, 1] {
        for point in points.iter_mut() {
            point[axis] = if aligned[axis] { first[axis] } else { point[axis].clamp(first[axis].min(last[axis]), first[axis].max(last[axis])) };
        }
    }
}

/// Height of the canvas region mapped into a part layout frame.
pub fn content_height(spec: &PartSpec) -> f64 {
    if matches!(spec.data, super::PartData::Interactive { .. }) { return spec.layout.as_ref().map_or(512.0,|layout|layout.height); }
    let Some(layout) = &spec.layout else { return 512.0 };
    // A diagram only loses the title band when its own title was drawn there (mirrors `graph_context`).
    if let super::PartData::Diagram { graph } = &spec.data { return if super::graph_title_band_removed(graph, layout) { 424.0 } else { 512.0 }; }
    if layout.show_title { 512.0 } else if spec.preset == "venn/focus" { 432.0 } else { 424.0 }
}

pub fn profile(spec: &PartSpec) -> Result<AspectProfile> {
    // What cannot be drawn has no profile. The refusal of an unknown preset names those that there are; each of their categories has an encoding.
    super::validate_spec(spec)?;
    let encoding = encoding(spec.preset.split('/').next().unwrap_or_default())?;
    let canvas = if matches!(spec.data, super::PartData::Interactive { .. }) {
        spec.layout.as_ref().map_or([CANVAS_WIDTH,512.0],|layout|[layout.width,layout.height])
    } else { [CANVAS_WIDTH, content_height(spec)] };
    if matches!(spec.data, super::PartData::Interactive { .. }) {
        return Ok(AspectProfile {layout:"native",canvas,sensitivity:Sensitivity::Free,encoding,markers:0,tolerance:None,reasons:vec!["typed interactive view lays out natively; no HTML execution".into()]});
    }
    if super::briefing::kind(&spec.data).is_some() || super::boxes::sizes_itself(spec) || matches!(&spec.data, super::PartData::Diagram { graph } if graph.arranged) {
        return Ok(AspectProfile { layout: "native", canvas, sensitivity: Sensitivity::Free, encoding, markers: 0, tolerance: None, reasons: vec!["lays out natively inside the frame".into()] });
    }
    let mut natural = spec.clone();
    natural.layout = None;
    let element = super::create_with_theme("aspect-probe", &natural, &crate::design::Theme::default())?;
    let Element::Group { view_width, view_height, children, .. } = &element else { return Err(Error::Invalid("part aspect requires a group".into())); };
    let area = view_width * view_height;
    let (mut sensitivity, mut markers, mut reasons) = (Sensitivity::Free, 0, BTreeSet::new());
    for child in children {
        let (class, reason) = classify(child);
        if class == Sensitivity::Free || (class == Sensitivity::Tolerant && local(child, area)) { continue; }
        if is_marker(child, area) { markers += 1; continue; }
        sensitivity = sensitivity.max(class);
        reasons.insert(reason.to_owned());
    }
    if encoding != Encoding::None {
        sensitivity = Sensitivity::Strict;
        reasons.insert(format!("{} encodes data", match encoding { Encoding::Area => "area", Encoding::Count => "unit count", Encoding::Geography => "geography", Encoding::None => "" }));
    }
    let tolerance = match sensitivity { Sensitivity::Free => None, Sensitivity::Tolerant => Some(1.15), Sensitivity::Strict => Some(if encoding == Encoding::None { 1.05 } else { 1.02 }) };
    Ok(AspectProfile { layout: "canvas", canvas, sensitivity, encoding, markers, tolerance, reasons: reasons.into_iter().collect() })
}

/// The profile of a definition that nobody has drawn yet. A part that is made for its frame is not drawn for its profile, so it is drawn here once:
/// data that its preset does not take have no profile either. A text that is too long for this frame may stand in another one.
pub fn checked_profile(spec: &PartSpec) -> Result<AspectProfile> {
    let profile = profile(spec)?;
    if profile.layout == "native" && !matches!(spec.data, super::PartData::Interactive { .. }) {
        if let Err(super::PartFailure::Error(error)) = super::create_detailed("aspect-probe", spec, &crate::design::Theme::default()) { return Err(error); }
    }
    Ok(profile)
}

/// How a part with this profile fills a frame: per-axis distortion, recommended fit and share of the frame used.
pub fn fit_in(profile: &AspectProfile, width: f64, height: f64) -> Value {
    if profile.layout == "native" { return json!({"distortion": 1.0, "fit": "native", "area_used": 1.0, "tolerance": null}); }
    let (horizontal, vertical) = (width / profile.canvas[0], height / profile.canvas[1]);
    let distortion = horizontal.max(vertical) / horizontal.min(vertical);
    let stretch = profile.tolerance.is_none_or(|tolerance| distortion <= tolerance);
    let area_used = if stretch { 1.0 } else { horizontal.min(vertical).powi(2) * profile.canvas[0] * profile.canvas[1] / (width * height) };
    json!({"distortion": (distortion * 100.0).round() / 100.0, "fit": if stretch { "stretch" } else { "contain" }, "area_used": (area_used * 100.0).round() / 100.0, "tolerance": profile.tolerance})
}

/// Profile of a catalog preset's example, as placed without (default) or with its title band.
pub fn profile_for_preset(preset: &str, show_title: bool) -> Result<AspectProfile> {
    let catalog = super::catalog();
    let example = catalog["presets"].as_array().and_then(|presets| presets.iter().find(|entry| entry["id"] == preset))
        .ok_or_else(|| Error::Invalid(format!("unknown part preset {preset}; call part_catalog for preset IDs")))?["example"].clone();
    let mut spec: PartSpec = serde_json::from_value(example)?;
    spec.layout = Some(super::PartLayout { x: 0.0, y: 0.0, width: CANVAS_WIDTH, height: 424.0, show_title, fit: PartFit::Stretch });
    profile(&spec)
}

/// Distortion of an explicit stretched layout that exceeds the part's tolerance.
pub fn excessive_distortion(spec: &PartSpec) -> Result<Option<(f64, AspectProfile)>> {
    let Some(layout) = &spec.layout else { return Ok(None) };
    if layout.fit == PartFit::Contain { return Ok(None); }
    let profile = profile(spec)?;
    let Some(tolerance) = profile.tolerance else { return Ok(None) };
    let (horizontal, vertical) = (layout.width / profile.canvas[0], layout.height / profile.canvas[1]);
    let distortion = horizontal.max(vertical) / horizontal.min(vertical);
    Ok((distortion > tolerance).then_some((distortion, profile)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    #[test]
    fn every_catalog_category_declares_an_encoding() {
        let catalog=crate::parts::catalog::catalog();
        let categories:BTreeSet<_>=catalog["presets"].as_array().unwrap().iter()
            .map(|preset|preset["category"].as_str().unwrap()).collect();
        for category in &categories { super::encoding(category).unwrap(); }
        assert_eq!(super::ENCODINGS.len(), categories.len());
    }
}
