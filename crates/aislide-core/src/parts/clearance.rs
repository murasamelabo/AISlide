//! What a reader sees at once when the text of a drawing gets larger: words that run into a line, over the edge of a shape or into other words,
//! and headings that turn into paragraphs. A larger drawing must not have more of that than the usual one.
use crate::{design::Theme, model::{Element, TextAlign, VerticalAlign}, visual::VisualStyle, Result};
use std::collections::BTreeSet;

/// Where the words of a drawing stand.
#[derive(Default)]
pub(super) struct Clearance {
    /// Texts and the pieces that they touch, both by their place in the drawing.
    touching: BTreeSet<(usize, usize)>,
    /// Lines of the bold texts, in the order they are drawn.
    headings: Vec<usize>,
}

/// A heading may take that many lines: it is still read at a glance.
const HEADING_LINES: usize = 2;

impl Clearance {
    /// `map` tells that the polygons of the drawing are land, over which the names of places stand anyhow.
    pub(super) fn of(element: &Element, theme: &Theme, map: bool) -> Result<Self> {
        let mut pieces = Vec::new();
        collect(element, [1.0, 1.0, 0.0, 0.0], theme, &mut pieces)?;
        let mut found = Self::default();
        for (index, piece) in pieces.iter().enumerate() {
            let Some(words) = &piece.words else { continue };
            if words.bold { found.headings.push(words.lines); }
            for (other, neighbor) in pieces.iter().enumerate() {
                // The box under the words hides what lies below it, such as the end of a line that leads to the box.
                let hidden = || (other + 1..=index).any(|over| pieces[over].cover.as_ref().is_some_and(|cover| holds(cover, words.area)));
                let meets = !(map && neighbor.land) && neighbor.edges.iter().any(|edge| crosses(words.area, edge)) && !hidden()
                    || other > index && neighbor.words.as_ref().is_some_and(|other| overlap(words.area, other.area));
                if meets { found.touching.insert((index, other)); }
            }
        }
        Ok(found)
    }

    /// Whether a larger drawing of the same pieces keeps its words as clear as this one.
    pub(super) fn kept_by(&self, larger: &Self) -> bool {
        larger.touching.is_subset(&self.touching) && self.headings.len() == larger.headings.len() && self.headings.iter().zip(&larger.headings).all(|(before, after)| after <= before.max(&HEADING_LINES))
    }
}

/// What a text may run into.
enum Edge { Box([f64; 4]), Ellipse([f64; 4]), Lines(Vec<[f64; 2]>) }

/// The area that the letters of a text take, as left, top, right and bottom.
struct Words { area: [f64; 4], lines: usize, bold: bool }

struct Piece {
    edges: Vec<Edge>,
    /// What it hides completely.
    cover: Option<Edge>,
    land: bool,
    words: Option<Words>,
}

/// The pieces of a drawing in its own coordinates. `scale` holds the factors and the offset of the group around them.
fn collect(element: &Element, scale: [f64; 4], theme: &Theme, pieces: &mut Vec<Piece>) -> Result<()> {
    let (_, x, y, width, height) = element.bounds();
    let at = |x: f64, y: f64| [scale[2] + x * scale[0], scale[3] + y * scale[1]];
    let bounds = || { let ([left, top], [right, bottom]) = (at(x, y), at(x + width, y + height)); [left, top, right, bottom] };
    let route = |points: &[[f64; 2]]| Edge::Lines(points.iter().map(|point| at(x + point[0] * width, y + point[1] * height)).collect());
    let closed = |points: &[[f64; 2]]| route(&points.iter().chain(points.first()).copied().collect::<Vec<_>>());
    let edges = match element {
        Element::Group { view_width, view_height, children, .. } => {
            let [left, top] = at(x, y);
            for child in children { collect(child, [scale[0] * width / view_width, scale[1] * height / view_height, left, top], theme, pieces)?; }
            return Ok(());
        }
        Element::Shape { fill, stroke_width, .. } if fill == "none" && *stroke_width <= 0.0 => Vec::new(),
        Element::Shape { preset, .. } => match preset.as_str() {
            "ellipse" => vec![Edge::Ellipse(bounds())],
            "diamond" => vec![closed(&[[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]])],
            // PowerPoint stands a hexagon on its side, with points a quarter of the shorter side away, and the preview on its point.
            "hexagon" => {
                let point = (width.min(height) / width / 4.0).min(0.5);
                vec![closed(&[[0.0, 0.5], [point, 0.0], [1.0 - point, 0.0], [1.0, 0.5], [1.0 - point, 1.0], [point, 1.0]]), closed(&[[0.5, 0.0], [0.933, 0.25], [0.933, 0.75], [0.5, 1.0], [0.067, 0.75], [0.067, 0.25]])]
            }
            _ => vec![Edge::Box(bounds())],
        },
        Element::Polygon { points, .. } => vec![closed(points)],
        Element::Connector { routing, flip_v, .. } => match routing {
            Some(routing) => vec![route(&routing.points)],
            None => vec![route(&if *flip_v { [[0.0, 1.0], [1.0, 0.0]] } else { [[0.0, 0.0], [1.0, 1.0]] })],
        },
        Element::Rect { .. } | Element::Picture { .. } | Element::Table { .. } | Element::Chart { .. } => vec![Edge::Box(bounds())],
        Element::Text { .. } => Vec::new(),
    };
    let solid = |fill: &str, visual: &Option<VisualStyle>| fill != "none" && visual.as_ref().and_then(|visual| visual.opacity).is_none_or(|opacity| opacity >= 1.0);
    let cover = match element {
        Element::Rect { fill, visual, .. } if solid(fill, visual) => Some(Edge::Box(bounds())),
        Element::Shape { preset, fill, visual, .. } if solid(fill, visual) => match preset.as_str() { "ellipse" => Some(Edge::Ellipse(bounds())), "rect" | "roundRect" => Some(Edge::Box(bounds())), _ => None },
        _ => None,
    };
    pieces.push(Piece { edges, cover, land: matches!(element, Element::Polygon { .. }), words: words(element, scale, theme)? });
    Ok(())
}

fn words(element: &Element, scale: [f64; 4], theme: &Theme) -> Result<Option<Words>> {
    let (Element::Text { x, y, text, font_size, bold, format, .. } | Element::Shape { x, y, text, font_size, bold, format, .. }) = element else { return Ok(None) };
    if text.trim().is_empty() { return Ok(None); }
    let [left, top, inner, tall] = element.content_frame();
    let measured = crate::layout::graph_rich_metrics(text, inner, 4096.0, *font_size, *bold, format, theme)?;
    let (wide, high) = (f64::from(measured.measured_width).min(inner), f64::from(measured.measured_height));
    let alignment = format.paragraphs.first().and_then(|paragraph| paragraph.alignment).unwrap_or(format.alignment);
    let across = match alignment { TextAlign::Center => (inner - wide) / 2.0, TextAlign::Right => inner - wide, _ => 0.0 };
    let down = match format.vertical { VerticalAlign::Top => 0.0, VerticalAlign::Middle => (tall - high) / 2.0, VerticalAlign::Bottom => tall - high };
    // Letters leave some of their line free above and below.
    let air = (font_size * 0.15).min(high / 4.0);
    let (left, top) = (x + left + across, y + top + down);
    let bold = if format.paragraphs.is_empty() { *bold } else { format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).all(|run| run.style.bold.unwrap_or(*bold)) };
    Ok(Some(Words { area: [scale[2] + left * scale[0], scale[3] + (top + air) * scale[1], scale[2] + (left + wide) * scale[0], scale[3] + (top + high - air) * scale[1]], lines: measured.lines, bold }))
}

/// Half a pixel of contact is no contact.
const TOUCH: f64 = 0.5;

pub(crate) fn overlap(one: [f64; 4], other: [f64; 4]) -> bool { one[0] < other[2] - TOUCH && other[0] < one[2] - TOUCH && one[1] < other[3] - TOUCH && other[1] < one[3] - TOUCH }

/// Whether an area lies inside a shape as a whole.
fn holds(shape: &Edge, area: [f64; 4]) -> bool {
    match shape {
        Edge::Box(frame) => area[0] >= frame[0] - TOUCH && area[1] >= frame[1] - TOUCH && area[2] <= frame[2] + TOUCH && area[3] <= frame[3] + TOUCH,
        Edge::Ellipse(frame) => [area[0], area[2]].iter().all(|x| [area[1], area[3]].iter().all(|y| {
            let [across, down] = [(x - (frame[0] + frame[2]) / 2.0) / (frame[2] - frame[0]) * 2.0, (y - (frame[1] + frame[3]) / 2.0) / (frame[3] - frame[1]) * 2.0];
            across.powi(2) + down.powi(2) <= 1.0
        })),
        Edge::Lines(_) => false,
    }
}

/// Whether an area lies partly on this side of an edge and partly on the other.
fn crosses(area: [f64; 4], edge: &Edge) -> bool {
    let inner = [area[0] + TOUCH, area[1] + TOUCH, area[2] - TOUCH, area[3] - TOUCH];
    match edge {
        Edge::Box(frame) => overlap(area, *frame) && (inner[0] < frame[0] || inner[1] < frame[1] || inner[2] > frame[2] || inner[3] > frame[3]),
        Edge::Ellipse(frame) => {
            let (center, radius) = ([(frame[0] + frame[2]) / 2.0, (frame[1] + frame[3]) / 2.0], [(frame[2] - frame[0]) / 2.0, (frame[3] - frame[1]) / 2.0]);
            let reach = |x: f64, y: f64| ((x - center[0]) / radius[0]).powi(2) + ((y - center[1]) / radius[1]).powi(2);
            let nearest = reach(center[0].clamp(inner[0], inner[2].max(inner[0])), center[1].clamp(inner[1], inner[3].max(inner[1])));
            nearest < 1.0 && [inner[0], inner[2]].iter().any(|x| [inner[1], inner[3]].iter().any(|y| reach(*x, *y) > 1.0))
        }
        Edge::Lines(points) => points.windows(2).any(|ends| passes(ends[0], ends[1], inner)),
    }
}

/// Whether the line from one point to another passes through an area.
fn passes(from: [f64; 2], to: [f64; 2], area: [f64; 4]) -> bool {
    let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
    for axis in 0..2 {
        let (start, step, low, high) = (from[axis], to[axis] - from[axis], area[axis], area[axis + 2]);
        if step.abs() < 1e-9 { if start <= low || start >= high { return false; } continue; }
        let (one, other) = ((low - start) / step, (high - start) / step);
        enter = enter.max(one.min(other)); leave = leave.min(one.max(other));
    }
    enter < leave
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn clear(size: f64, pieces: &[Value]) -> Clearance {
        let mut children = vec![json!({"type":"text","id":"words","x":20,"y":20,"width":160,"height":60,"text":"現状の調査","font_size":size,"color":"@dk1","bold":true})];
        children.extend_from_slice(pieces);
        let drawing: Element = serde_json::from_value(json!({"type":"group","id":"g","x":0,"y":0,"width":400,"height":400,"view_width":200,"view_height":200,"children":children})).unwrap();
        Clearance::of(&drawing, &Theme::default(), false).unwrap()
    }

    #[test]
    fn larger_words_that_reach_a_line_or_the_edge_of_a_shape_are_noticed() {
        let shape = |preset: &str, frame: [f64; 4]| json!({"type":"shape","id":"shape","preset":preset,"x":frame[0],"y":frame[1],"width":frame[2],"height":frame[3],"fill":"@lt2","stroke":"@dk1","stroke_width":1,"text":"","font_size":16,"color":"@dk1","bold":false});
        let line = json!({"type":"connector","id":"line","x":0,"y":44,"width":200,"height":0,"color":"@dk1","stroke_width":1,"arrow":false});
        for (name, piece) in [("line below", line), ("circle below", shape("ellipse", [30.0, 44.0, 40.0, 40.0])), ("circle around", shape("ellipse", [10.0, 5.0, 110.0, 50.0])), ("box around", shape("rect", [15.0, 15.0, 125.0, 40.0])), ("hexagon around", shape("hexagon", [0.0, 5.0, 130.0, 50.0]))] {
            let (small, large) = (clear(16.0, &[piece.clone()]), clear(26.0, &[piece]));
            assert!(small.kept_by(&small) && !small.kept_by(&large), "{name}: {:?} {:?}", small.touching, large.touching);
            assert!(large.kept_by(&small), "{name}: words that move away are no loss");
        }
    }

    #[test]
    fn a_line_that_ends_under_the_box_of_the_words_is_no_edge() {
        let drawing = |size: f64, fill: &str| -> Clearance {
            let children = json!([
                {"type":"connector","id":"line","x":0,"y":0,"width":100,"height":60,"color":"@dk1","stroke_width":1,"arrow":false},
                {"type":"shape","id":"node","preset":"ellipse","x":20,"y":20,"width":160,"height":80,"fill":fill,"stroke":"@dk1","stroke_width":1,"text":"","font_size":16,"color":"@dk1","bold":false},
                {"type":"text","id":"words","x":20,"y":20,"width":160,"height":80,"text":"現状の調査","font_size":size,"color":"@dk1","bold":false,"format":{"alignment":"center","vertical":"middle"}}]);
            let drawing: Element = serde_json::from_value(json!({"type":"group","id":"g","x":0,"y":0,"width":200,"height":120,"view_width":200,"view_height":120,"children":children})).unwrap();
            Clearance::of(&drawing, &Theme::default(), false).unwrap()
        };
        assert!(drawing(24.0, "@lt2").touching.is_empty(), "{:?}", drawing(24.0, "@lt2").touching);
        // Without a fill the line is seen behind the words.
        assert_eq!(drawing(24.0, "none").touching, BTreeSet::from([(2, 0)]));
    }

    #[test]
    fn a_heading_that_turns_into_a_paragraph_is_noticed() {
        let (one, two, three) = (clear(26.0, &[]), clear(40.0, &[]), clear(60.0, &[]));
        assert_eq!((&one.headings, &two.headings, &three.headings), (&vec![1], &vec![2], &vec![3]));
        assert!(one.kept_by(&two) && !one.kept_by(&three) && three.kept_by(&three));
    }
}
