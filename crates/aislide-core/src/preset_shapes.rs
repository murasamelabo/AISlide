//! The forms of the preset shapes and the areas of their texts, as ECMA-376 defines them (presetShapeDefinitions).
//!
//! `preset_shapes.json` holds the definitions in the notation of the standard: `guides` are formulas, worked out from the first to the last,
//! `text` names the left, the top, the right and the bottom edge of the area for the text, and `paths` draw the shape. The static renderer
//! draws from this file, the writer and the reader find the text insets with it, and the Studio reads the same file
//! (`apps/studio/src/preset-shapes.ts`), so that a shape looks the same everywhere.

use crate::visual::ShapeAdjustment;
use serde::Deserialize;
use std::{collections::{BTreeMap, HashMap}, f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI, TAU}, fmt::Write, ops::RangeInclusive, sync::OnceLock};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    #[serde(default)] adjust: BTreeMap<String, i32>,
    #[serde(default)] guides: Vec<String>,
    text: String,
    paths: Vec<Drawing>,
}

/// Without `w` and `h` the points of a path are in pixels of the frame, else in the units of a frame of that size.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Drawing {
    d: String,
    w: Option<f64>,
    h: Option<f64>,
    #[serde(default)] fill: Fill,
    #[serde(default = "stroked")] stroke: bool,
}

fn stroked() -> bool { true }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Fill {
    #[default] Normal,
    /// Lies over a part that has the fill of the shape and makes it lighter, as the lid of a can.
    Lighten,
    None,
}

/// How much white a part with `Fill::Lighten` adds.
pub(crate) const LIGHTER: f64 = 0.4;

pub(crate) struct Part { pub d: String, pub fill: Fill, pub stroke: bool }

fn definition(preset: &str) -> Option<&'static Definition> {
    static DEFINITIONS: OnceLock<HashMap<String, Definition>> = OnceLock::new();
    DEFINITIONS.get_or_init(|| serde_json::from_str(include_str!("preset_shapes.json")).expect("the definitions of the preset shapes are valid")).get(preset)
}

/// The adjustments of a preset, with the values that hold where a shape gives none.
pub(crate) fn adjustments(preset: &str) -> Option<&'static BTreeMap<String, i32>> { definition(preset).map(|definition| &definition.adjust) }

/// The values that an adjustment may have, or `None` where the preset does not have it. A definition stops at what its form can show, so that a
/// value may lie far outside, as the tip of a callout does.
pub(crate) fn adjustment_range(preset: &str, name: &str) -> Option<RangeInclusive<i32>> {
    const FAR: i32 = 10_000_000;
    adjustments(preset)?.get(name)?;
    Some(match (preset, name) {
        ("roundRect", _) => 0..=50_000,
        ("triangle", _) => 0..=100_000,
        ("chevron", _) => 0..=FAR,
        // These two scale a radius, and a definition may divide by it.
        (_, "hf" | "vf") => 1..=FAR,
        _ => -FAR..=FAR,
    })
}

/// Whether shapes are read and written as the versions before did, which knew the text areas of six presets and the adjustments of three.
pub(crate) fn earlier() -> bool { crate::rich_text::earlier() || crate::reading::of_first() }

struct Values { width: f64, height: f64, guides: HashMap<&'static str, f64> }

impl Values {
    fn new(definition: &'static Definition, width: f64, height: f64, adjustments: &[ShapeAdjustment]) -> Option<Self> {
        let given = |name: &str| adjustments.iter().find(|adjustment| adjustment.name == name).map(|adjustment| adjustment.value);
        let mut values = Self { width, height, guides: definition.adjust.iter().map(|(name, value)| (name.as_str(), f64::from(given(name).unwrap_or(*value)))).collect() };
        for guide in &definition.guides {
            let mut words = guide.split(' ');
            let (name, operation) = (words.next()?, words.next()?);
            let mut value = || words.next().map_or(Some(0.0), |word| values.get(word));
            let result = calculate(operation, value()?, value()?, value()?)?;
            values.guides.insert(name, result);
        }
        Some(values)
    }

    fn get(&self, name: &str) -> Option<f64> {
        if let Some(value) = self.guides.get(name) { return Some(*value); }
        let part = |prefix: &str, length: f64| name.strip_prefix(prefix)?.parse::<f64>().ok().map(|parts| length / parts);
        match name {
            "l" | "t" => Some(0.0),
            "r" | "w" => Some(self.width),
            "b" | "h" => Some(self.height),
            "hc" => Some(self.width / 2.0),
            "vc" => Some(self.height / 2.0),
            "ss" => Some(self.width.min(self.height)),
            "cd2" => Some(10_800_000.0),
            "cd4" => Some(5_400_000.0),
            "3cd4" => Some(16_200_000.0),
            _ => part("wd", self.width).or_else(|| part("hd", self.height)).or_else(|| name.parse().ok()),
        }
    }
}

/// Angles are in 60000ths of a degree.
fn radians(angle: f64) -> f64 { angle / 60_000.0 * PI / 180.0 }

fn calculate(operation: &str, x: f64, y: f64, z: f64) -> Option<f64> {
    Some(match operation {
        "*/" => x * y / z,
        "+-" => x + y - z,
        "+/" => (x + y) / z,
        "?:" => if x > 0.0 { y } else { z },
        "pin" => if y < x { x } else if y > z { z } else { y },
        "abs" => x.abs(),
        "cos" => x * radians(y).cos(),
        "sin" => x * radians(y).sin(),
        "at2" => y.atan2(x) * 180.0 / PI * 60_000.0,
        _ => return None,
    })
}

/// The text areas that the versions before knew, worked out as they did. A file, a part or a project of theirs is compared with what is
/// written now, and where a distance is half an EMU over a whole one, the last bit of another way to the same number would decide.
fn released_insets(preset: &str, width: f64, height: f64, adjustments: &[ShapeAdjustment]) -> Option<[f64; 4]> {
    let short = width.min(height);
    if !adjustments.is_empty() && preset != "roundRect" { return None; }
    Some(match preset {
        "rect" => [0.0; 4],
        "roundRect" => {
            let corner = adjustments.iter().find(|adjustment| adjustment.name == "adj").map_or(16667.0, |adjustment| f64::from(adjustment.value));
            [short * corner.clamp(0.0, 50000.0) / 100000.0 * 29289.0 / 100000.0; 4]
        }
        "ellipse" => {
            let (across, down) = (width / 2.0 * (1.0 - FRAC_1_SQRT_2), height / 2.0 * (1.0 - FRAC_1_SQRT_2));
            [across, down, across, down]
        }
        "diamond" => [width / 4.0, height / 4.0, width / 4.0, height / 4.0],
        "can" => { let cap = short * 25000f64.min(50000.0 * height / short) / 200000.0; [0.0, 2.0 * cap, 0.0, cap] }
        "cloud" => [width * 2977.0 / 21600.0, height * 3262.0 / 21600.0, width * 4513.0 / 21600.0, height * 4263.0 / 21600.0],
        _ => return None,
    })
}

/// The distances of the area for the text from the left, the top, the right and the bottom side of the frame.
pub(crate) fn text_insets(preset: &str, width: f64, height: f64, adjustments: &[ShapeAdjustment]) -> Option<[f64; 4]> {
    if let Some(known) = released_insets(preset, width, height, adjustments) { return Some(known); }
    defined_insets(preset, width, height, adjustments)
}

fn defined_insets(preset: &str, width: f64, height: f64, adjustments: &[ShapeAdjustment]) -> Option<[f64; 4]> {
    let definition = definition(preset)?;
    let values = Values::new(definition, width, height, adjustments)?;
    let mut edges = definition.text.split(' ').map(|name| values.get(name));
    let mut edge = || edges.next().flatten();
    // The writer and the reader round to whole EMU. What the last bits of a difference add must not decide about half an EMU.
    Some([edge()?, edge()?, width - edge()?, height - edge()?].map(|inset| (inset * 1e9).round() / 1e9))
}

/// Whether words of this width and height stay inside the form of a shape although they are higher than the area that it leaves for them, as
/// a number does in a small circle. PowerPoint draws them whole, around the middle of that area when they are centred. A shape with a padding
/// says itself where its words end.
pub(crate) fn holds(element: &crate::model::Element, [wide, high]: [f64; 2]) -> bool {
    use crate::model::{TextAlign, VerticalAlign};
    let crate::model::Element::Shape { preset, width, height, font_size, format, visual, .. } = element else { return false; };
    let [left, top, area_width, area_height] = element.content_frame();
    if format.padding.is_some() || wide > area_width + 1.0 || high > height + 1.0 { return false; }
    let adjustments = visual.as_ref().map_or(&[][..], |style| &style.adjustments);
    let form = outline(preset, *width, *height, adjustments).and_then(|parts| kurbo::BezPath::from_svg(&parts.first()?.d).ok());
    let Some(form) = form else { return false; };
    // Paragraphs that are aligned in other ways may use the whole width.
    let alike = format.paragraphs.iter().all(|paragraph| paragraph.alignment.is_none_or(|alignment| alignment == format.alignment));
    let (start, end) = match format.alignment {
        _ if !alike => (left, left + area_width),
        TextAlign::Left => (left, left + wide),
        TextAlign::Center => (left + (area_width - wide) / 2.0, left + (area_width + wide) / 2.0),
        TextAlign::Right => (left + area_width - wide, left + area_width),
        TextAlign::Justify => (left, left + area_width),
    };
    let first = match format.vertical { VerticalAlign::Top => top, VerticalAlign::Middle => top + (area_height - high) / 2.0, VerticalAlign::Bottom => top + area_height - high };
    // A line is higher than its letters: a tenth of their size stays free above and below them.
    let (first, last) = (first + font_size * 0.1, first + high - font_size * 0.1);
    let mirrored = visual.as_ref().is_some_and(|style| style.flip_h != style.flip_v);
    let inside = |across: f64, down: f64| kurbo::Shape::contains(&form, kurbo::Point::new(if mirrored { width - across } else { across }, down));
    let (middle, center) = ((start + end) / 2.0, (first + last) / 2.0);
    [(start, first), (middle, first), (end, first), (start, center), (end, center), (start, last), (middle, last), (end, last)].into_iter().all(|(across, down)| inside(across, down))
}

/// Left, top, right and bottom of what an element paints without its effects, in its own coordinates: its frame, and the tip of a callout.
pub(crate) fn painted(element: &crate::model::Element) -> [f64; 4] {
    let (_, _, _, width, height) = element.bounds();
    let frame = [0.0, 0.0, width, height];
    let crate::model::Element::Shape { preset, visual, .. } = element else { return frame; };
    if !preset.starts_with("wedge") { return frame; }
    let parts = outline(preset, width, height, visual.as_ref().map_or(&[], |style| &style.adjustments)).unwrap_or_default();
    parts.iter().filter_map(|part| kurbo::BezPath::from_svg(&part.d).ok()).fold(frame, |[left, top, right, bottom], path| {
        let drawn = kurbo::Shape::bounding_box(&path);
        [left.min(drawn.x0), top.min(drawn.y0), right.max(drawn.x1), bottom.max(drawn.y1)]
    })
}

/// What a shape draws, in the pixels of its frame.
pub(crate) fn outline(preset: &str, width: f64, height: f64, adjustments: &[ShapeAdjustment]) -> Option<Vec<Part>> {
    let definition = definition(preset)?;
    let values = Values::new(definition, width, height, adjustments)?;
    definition.paths.iter().map(|path| Some(Part { d: draw(path, &values)?, fill: path.fill, stroke: path.stroke })).collect()
}

/// How far the outline of a preset lies inside its frame, in pixels, at the share `at` of a side of the frame: 0 is the top, 1 the left, 2 the bottom
/// and 3 the right one. `None` where a line into the frame from there does not meet it.
pub(crate) fn inset(preset: &str, [width, height]: [f64; 2], side: usize, at: f64) -> Option<f64> {
    let upright = side % 2 == 0;
    let line = if upright { kurbo::Line::new((at * width, -1.0), (at * width, height + 1.0)) } else { kurbo::Line::new((-1.0, at * height), (width + 1.0, at * height)) };
    let depth = if upright { height } else { width };
    let met = outline(preset, width, height, &[])?.iter().filter(|part| part.fill == Fill::Normal).filter_map(|part| kurbo::BezPath::from_svg(&part.d).ok()).flat_map(|path| {
        path.segments().flat_map(|segment| segment.intersect_line(line).into_iter().map(|meeting| meeting.line_t * (depth + 2.0) - 1.0).collect::<Vec<_>>()).collect::<Vec<_>>()
    }).map(|met| if side < 2 { met } else { depth - met }).reduce(f64::min)?;
    Some(met.clamp(0.0, depth))
}

/// What the definition of a preset says in DrawingML, as the guides and the paths of a custom geometry. Its adjustments are guides like the others.
pub(crate) fn custom_geometry(preset: &str) -> Option<[String; 2]> {
    let definition = definition(preset)?;
    let guides = definition.adjust.iter().map(|(name, value)| format!("<a:gd name=\"{name}\" fmla=\"val {value}\"/>"))
        .chain(definition.guides.iter().filter_map(|guide| guide.split_once(' ')).map(|(name, formula)| format!("<a:gd name=\"{name}\" fmla=\"{formula}\"/>"))).collect();
    let paths = definition.paths.iter().map(|path| {
        let mut words = path.d.split(' ');
        let mut commands = String::new();
        while let Some(command) = words.next() {
            let mut point = || Some(format!("<a:pt x=\"{}\" y=\"{}\"/>", words.next()?, words.next()?));
            commands += &match command {
                "M" => format!("<a:moveTo>{}</a:moveTo>", point()?),
                "L" => format!("<a:lnTo>{}</a:lnTo>", point()?),
                "C" => format!("<a:cubicBezTo>{}{}{}</a:cubicBezTo>", point()?, point()?, point()?),
                "A" => format!("<a:arcTo wR=\"{}\" hR=\"{}\" stAng=\"{}\" swAng=\"{}\"/>", words.next()?, words.next()?, words.next()?, words.next()?),
                "Z" => "<a:close/>".to_owned(),
                _ => return None,
            };
        }
        let size = path.w.zip(path.h).map(|(width, height)| format!(" w=\"{width}\" h=\"{height}\"")).unwrap_or_default();
        let fill = match path.fill { Fill::Normal => "", Fill::Lighten => " fill=\"lighten\"", Fill::None => " fill=\"none\"" };
        Some(format!("<a:path{size}{fill}{}>{commands}</a:path>", if path.stroke { "" } else { " stroke=\"0\"" }))
    }).collect::<Option<String>>()?;
    Some([guides, paths])
}

fn draw(path: &Drawing, values: &Values) -> Option<String> {
    let scale = [path.w.map_or(1.0, |width| values.width / width), path.h.map_or(1.0, |height| values.height / height)];
    let mut result = String::new();
    let mut current = [0.0, 0.0];
    let mut write = |command: char, points: &[[f64; 2]]| {
        result.push(command);
        for (index, point) in points.iter().enumerate() {
            let [x, y] = [0, 1].map(|axis| (point[axis] * scale[axis] * 1000.0).round() / 1000.0 + 0.0);
            let _ = write!(result, "{}{x} {y}", if index == 0 { "" } else { " " });
        }
    };
    let mut words = path.d.split(' ');
    while let Some(command) = words.next() {
        let mut value = || values.get(words.next()?);
        let mut point = || Some([value()?, value()?]);
        match command {
            "M" | "L" => { current = point()?; write(if command == "M" { 'M' } else { 'L' }, &[current]); }
            "C" => { let points = [point()?, point()?, point()?]; current = points[2]; write('C', &points); }
            "A" => {
                let (radii, [start, sweep]) = (point()?, point()?);
                for curve in arc(current, radii, radians(start), radians(sweep)) { current = curve[2]; write('C', &curve); }
            }
            "Z" => write('Z', &[]),
            _ => return None,
        }
    }
    Some(result)
}

/// An arc that starts at `from`, as curves that turn by a right angle at most. The angles are those of the rays from the centre to the ends of
/// the arc; the points of an ellipse go by another angle, which lies in the same quarter.
fn arc(from: [f64; 2], radii: [f64; 2], start: f64, sweep: f64) -> Vec<[[f64; 2]; 3]> {
    if radii == [0.0, 0.0] || sweep == 0.0 { return Vec::new(); }
    let turned = |angle: f64| {
        if radii.contains(&0.0) || radii[0] == radii[1] { return angle; }
        let turns = ((radii[0] * angle.sin()).atan2(radii[1] * angle.cos()) - angle) / TAU;
        angle + (turns - turns.round()) * TAU
    };
    let (first, last) = (turned(start), turned(start + sweep));
    let center = [from[0] - radii[0] * first.cos(), from[1] - radii[1] * first.sin()];
    let count = ((last - first).abs() / FRAC_PI_2 - 1e-9).ceil().max(1.0);
    let step = (last - first) / count;
    let reach = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |angle: f64| [center[0] + radii[0] * angle.cos(), center[1] + radii[1] * angle.sin()];
    (0..count as usize).map(|index| {
        let (begin, end) = (first + step * index as f64, first + step * (index as f64 + 1.0));
        let (left, right) = (at(begin), at(end));
        [
            [left[0] - reach * radii[0] * begin.sin(), left[1] + reach * radii[1] * begin.cos()],
            [right[0] + reach * radii[0] * end.sin(), right[1] - reach * radii[1] * end.cos()],
            right,
        ]
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{BezPath, Point, Shape};

    fn presets() -> impl Iterator<Item = &'static str> { crate::objects::SHAPES.iter().map(|(id, _)| *id).chain(["can", "cloud"]) }

    #[test]
    fn every_preset_of_the_catalog_fills_its_frame_and_leaves_room_for_text() {
        for preset in presets() {
            for [width, height] in [[200.0, 200.0], [320.0, 80.0], [60.0, 240.0], [33.3, 21.7]] {
                let outline = outline(preset, width, height, &[]).unwrap_or_else(|| panic!("{preset} has no definition"));
                assert_eq!(outline.first().map(|part| (part.fill, part.d.starts_with('M'), part.d.ends_with('Z'))), Some((Fill::Normal, true, true)), "{preset}");
                // The curves of a heart and a cloud have their handles outside, so the drawn path counts and not its points.
                let drawn = outline.iter().map(|part| BezPath::from_svg(&part.d).unwrap().bounding_box()).reduce(|all, next| all.union(next)).unwrap();
                // Those of the standard end a little beside the frame, and so does the wavy foot of a document.
                let callout = preset.starts_with("wedge");
                let slack = if matches!(preset, "cloud" | "heart" | "flowChartDocument") { 0.02 * width.max(height) } else if callout { 0.03 } else { 0.002 };
                for (side, distance) in [("left", drawn.x0), ("top", drawn.y0), ("right", drawn.x1 - width), ("bottom", drawn.y1 - height)] {
                    assert!(distance.abs() <= slack || callout && side == "bottom" && distance > 0.0, "{preset} {width}x{height}: {side} {distance}");
                }
                let [left, top, right, bottom] = text_insets(preset, width, height, &[]).unwrap();
                assert!([left, top, right, bottom].iter().all(|inset| *inset >= -1e-9), "{preset} {width}x{height}: {left} {top} {right} {bottom}");
                assert!(width - left - right > width * 0.15 && height - top - bottom > height * 0.15, "{preset} {width}x{height}: {left} {top} {right} {bottom}");
                // In a narrow chevron the middle of the area lies on the tip of its notch, so the point beside it is taken.
                let path = BezPath::from_svg(&outline[0].d).unwrap();
                assert!(path.contains(Point::new((left + width - right) / 2.0 + width * 0.01, (top + height - bottom) / 2.0)), "{preset} {width}x{height}: the text stands beside the shape");
            }
        }
    }

    #[test]
    fn arcs_follow_the_ellipse_they_are_cut_from() {
        // The ray at 30 degrees meets an ellipse of 100 x 25 elsewhere than the parameter of 30 degrees would.
        let curves = arc([100.0, 0.0], [100.0, 25.0], 0.0, PI / 6.0);
        let end = curves.last().unwrap()[2];
        assert!((end[1] / end[0] - (PI / 6.0).tan()).abs() < 1e-9 && ((end[0] / 100.0).powi(2) + (end[1] / 25.0).powi(2) - 1.0).abs() < 1e-9, "{end:?}");
        let around = arc([0.0, 50.0], [50.0, 50.0], PI, TAU);
        assert_eq!(around.len(), 4);
        assert!(around[3][2][0].abs() < 1e-9 && (around[3][2][1] - 50.0).abs() < 1e-9);
        assert_eq!(arc([0.0, 50.0], [50.0, 50.0], PI, -PI).len(), 2);
        assert!(arc([5.0, 5.0], [0.0, 0.0], PI, FRAC_PI_2).is_empty(), "a corner without a radius is a corner");
    }

    #[test]
    fn adjustments_change_the_form_and_the_text_area_within_the_limits_of_the_standard() {
        let adjusted = |preset: &str, value: i32| (outline(preset, 200.0, 100.0, &[ShapeAdjustment { name: "adj".into(), value }]).unwrap().remove(0).d, text_insets(preset, 200.0, 100.0, &[ShapeAdjustment { name: "adj".into(), value }]).unwrap());
        assert_eq!(adjusted("chevron", 20_000), ("M0 0L180 0L200 50L180 100L0 100L20 50Z".into(), [20.0, 0.0, 20.0, 0.0]));
        assert_eq!(adjusted("triangle", 25_000), ("M0 100L50 0L200 100Z".into(), [25.0, 50.0, 75.0, 0.0]));
        assert_eq!(adjusted("roundRect", 0), ("M0 0L200 0L200 100L0 100Z".into(), [0.0; 4]));
        assert_eq!(adjusted("roundRect", 90_000).0, adjusted("roundRect", 50_000).0);
    }

    /// A project of an earlier version is bound to the bytes of its file, and these are the insets that it wrote. The definitions of the standard
    /// say the same but for the last digits.
    #[test]
    fn the_text_areas_that_earlier_versions_knew_are_the_same() {
        for (width, height) in [(200.0_f64, 100.0_f64), (123.4, 456.7), (42.796875, 42.796875), (100.0, 123.4), (230.0, 831_818.0 / 9525.0)] {
            for preset in ["rect", "roundRect", "ellipse", "diamond", "can", "cloud"] {
                let (known, defined) = (text_insets(preset, width, height, &[]).unwrap(), defined_insets(preset, width, height, &[]).unwrap());
                assert!(known.iter().zip(defined).all(|(known, defined)| (known - defined).abs() < 1e-6), "{preset} {width}x{height}: {known:?} {defined:?}");
            }
        }
        // The lid of this can is 207954.5 EMU high, and the released versions wrote the next whole number.
        let emu = |insets: [f64; 4]| insets.map(|inset| (inset * 9525.0).round());
        assert_eq!(emu(text_insets("can", 230.0, 831_818.0 / 9525.0, &[]).unwrap()), [0.0, 207_955.0, 0.0, 103_977.0]);
        assert_eq!(emu(text_insets("roundRect", 200.0, 100.0, &[]).unwrap()), [46_497.0; 4]);
        assert_eq!(emu(text_insets("ellipse", 42.796875, 42.796875, &[]).unwrap()), [59_698.0; 4]);
    }

    #[test]
    fn a_shape_holds_words_that_stay_inside_its_form() {
        let shape = |preset: &str, [width, height]: [f64; 2], format: serde_json::Value| -> crate::model::Element { serde_json::from_value(serde_json::json!({"type":"shape","id":"a","x":0,"y":0,"width":width,"height":height,"preset":preset,
            "fill":"FFFFFF","stroke":"000000","stroke_width":1,"text":"8","font_size":20,"color":"000000","bold":false,"format":format})).unwrap() };
        let middle = serde_json::json!({"alignment":"center","vertical":"middle"});
        // A circle of 28px leaves 19.8px for a line of 23px.
        assert!(holds(&shape("ellipse", [28.0, 28.0], middle.clone()), [12.0, 23.0]));
        for (preset, frame, format, words) in [
            // Wider than the area, where PowerPoint breaks the line; higher than the frame; with a padding of its own.
            ("ellipse", [28.0, 28.0], middle.clone(), [21.0, 23.0]),
            ("ellipse", [21.0, 21.0], middle.clone(), [12.0, 23.0]),
            ("ellipse", [28.0, 28.0], serde_json::json!({"alignment":"center","vertical":"middle","padding":{"left":4,"right":4,"top":4,"bottom":4}}), [12.0, 23.0]),
            // Across the sloping sides of a diamond, and out of the shaft of an arrow.
            ("diamond", [120.0, 60.0], middle.clone(), [60.0, 46.0]),
            ("rightArrow", [120.0, 60.0], middle.clone(), [60.0, 46.0]),
            // At the top of the circle the corners of the same words lie outside.
            ("ellipse", [28.0, 28.0], serde_json::json!({"alignment":"left","vertical":"bottom"}), [19.0, 26.0]),
        ] { assert!(!holds(&shape(preset, frame, format), words), "{preset} {frame:?} {words:?}"); }
        // A mirrored chevron has its notch on the other side.
        let words = [40.0, 60.0];
        let mut chevron = shape("chevron", [120.0, 60.0], serde_json::json!({"vertical":"middle","alignment":"left"}));
        let plain = holds(&chevron, words);
        *chevron.visual_mut().unwrap() = Some(crate::visual::VisualStyle { flip_h: true, ..Default::default() });
        assert_eq!(holds(&chevron, words), plain);
    }

    #[test]
    fn an_outline_is_met_where_it_lies_inside_its_frame() {
        let near = |found: Option<f64>, wanted: f64| assert!(found.is_some_and(|found| (found - wanted).abs() < 0.01), "{found:?} is not {wanted}");
        // The lid of a can is as high as a quarter of its shorter side, and half of that lies above the sides.
        for side in [0, 2] { near(inset("can", [200.0, 80.0], side, 0.5), 0.0); near(inset("can", [200.0, 80.0], side, 0.8), 10.0 * (1.0 - 0.8)); near(inset("can", [200.0, 80.0], side, 0.2), 10.0 * (1.0 - 0.8)); }
        for side in [1, 3] { near(inset("can", [200.0, 80.0], side, 0.5), 0.0); near(inset("can", [200.0, 80.0], side, 0.2), 0.0); }
        near(inset("ellipse", [200.0, 100.0], 1, 0.8), 100.0 * (1.0 - 0.8));
        // A cloud reaches its frame at a few places only, and nowhere at the corners.
        for side in 0..4 {
            for at in [0.3, 0.5, 0.7] { assert!(inset("cloud", [200.0, 100.0], side, at).is_some_and(|inset| inset < if side % 2 == 0 { 20.0 } else { 40.0 }), "side {side} at {at}"); }
            assert!(inset("cloud", [200.0, 100.0], side, 0.0).is_none_or(|inset| inset > 1.0));
        }
    }

    #[test]
    fn a_callout_paints_its_tip_outside_the_frame() {
        let shape = |preset: &str| -> crate::model::Element { serde_json::from_value(serde_json::json!({"type":"shape","id":"a","x":40,"y":40,"width":200,"height":100,"preset":preset,
            "fill":"FFFFFF","stroke":"000000","stroke_width":1,"text":"","font_size":12,"color":"000000","bold":false})).unwrap() };
        assert_eq!(painted(&shape("cloud")), [0.0, 0.0, 200.0, 100.0]);
        for preset in ["wedgeRectCallout", "wedgeRoundRectCallout", "wedgeEllipseCallout"] {
            let [left, top, right, bottom] = painted(&shape(preset));
            assert!([left, top, 200.0 - right].iter().all(|outside| (-0.03..=0.0).contains(outside)), "{preset}: {left} {top} {right}");
            assert!((bottom - 112.5).abs() < 0.01, "{preset}: {bottom}");
        }
    }
}
