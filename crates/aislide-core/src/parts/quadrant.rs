use super::briefing::{field, label, label_on, shape, text, too_small, Drawn, Fill, Rich};
use super::business::{items, single};
use super::fit::{below_title, clause, even, largest, round, share, Fit, Need, Room};
use super::marks::{line, marker_diameter, number, pale, quiet, SMALLEST};
use super::{Drawing, PartData, PartOverflow, PartSpec};
use crate::{model::{TextAlign, VerticalAlign}, Error, Result};
use serde::{Deserialize, Serialize};

/// `low` and `high` name the ends of the axis, where `x` or `y` of an item is 0 and 1.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadrantAxis {
    #[schemars(length(min = 1, max = 24))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 12))] pub low: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 12))] pub high: String,
}

/// `x` and `y` place the item on the two axes, from 0 (low) to 1 (high). `emphasis` marks what the slide is about.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadrantItem {
    #[schemars(length(min = 1, max = 32))] pub label: String,
    #[schemars(range(min = 0, max = 1))] pub x: f64,
    #[schemars(range(min = 0, max = 1))] pub y: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 80))] pub detail: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub emphasis: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuadrantCorner { TopLeft, TopRight, BottomLeft, BottomRight }

/// Text sizes to try, from the largest: the name of an item, its explanation, the words of the axes and the name of a quadrant.
const SIZES: [[f64; 4]; 7] = [[24.0, 20.0, 17.0, 20.0], [22.0, 18.0, 16.0, 18.0], [20.0, 17.0, 16.0, 18.0], [18.0, 16.0, 15.0, 17.0], [17.0, 15.0, 15.0, 16.0], [16.0, SMALLEST, SMALLEST, 15.0], [15.0, SMALLEST, SMALLEST, 15.0]];
/// The room between the plot and the list, and between two quadrants.
const LIST_GAP: f64 = 36.0;
const SEAM: f64 = 4.0;

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::Quadrant { x_axis, y_axis, quadrants, items: entries, .. } = data else { return Ok(()); };
    items(entries.len(), 1, 8, "quadrant items")?;
    for (axis, name) in [(x_axis, "x_axis"), (y_axis, "y_axis")] {
        single(&axis.label, 24, &format!("quadrant {name}.label"), true)?;
        single(&axis.low, 12, &format!("quadrant {name}.low"), false)?;
        single(&axis.high, 12, &format!("quadrant {name}.high"), false)?;
    }
    if !quadrants.is_empty() && quadrants.len() != 4 { return Err(Error::Invalid("quadrant quadrants must have four names (top left, top right, bottom left, bottom right) or be left out".into())); }
    for (index, name) in quadrants.iter().enumerate() { single(name, 24, &format!("quadrant quadrants[{index}]"), false)?; }
    for (index, item) in entries.iter().enumerate() {
        single(&item.label, 32, &format!("quadrant items[{index}].label"), true)?;
        field(&item.detail, 80, &format!("quadrant items[{index}].detail"), false)?;
        for (value, name) in [(item.x, "x"), (item.y, "y")] { if !(0.0..=1.0).contains(&value) { return Err(Error::Invalid(format!("quadrant items[{index}].{name} must be a share of the axis from 0 to 1"))); } }
    }
    Ok(())
}

struct Plan {
    sizes: [f64; 4],
    /// The plot: left, top, width and height within the body.
    plot: [f64; 4],
    /// The height of a line of an axis caption, and of the strip that a quadrant's name takes at the edge of the plot.
    caption: f64,
    strip: f64,
    /// Where the words for the ends of the vertical axis stand: their width left of the plot.
    ends: f64,
    marker: f64,
    list: [f64; 2],
    rows: Vec<f64>,
}

impl Plan {
    /// The center of a marker. Markers stay inside the plot and off the names, and the middle of an axis is the seam of the plot.
    fn at(&self, x: f64, y: f64) -> [f64; 2] {
        let [left, top, width, height] = self.plot;
        let side = self.marker / 2.0 + 4.0;
        let edge = if self.strip > 0.0 { self.strip + self.marker / 2.0 } else { side };
        [left + side + x * (width - 2.0 * side), top + edge + (1.0 - y) * (height - 2.0 * edge)]
    }
}

fn plan(spec: &PartSpec, width: f64, height: f64, fit: &Fit, sizes: [f64; 4]) -> Result<(Plan, Need)> {
    let PartData::Quadrant { x_axis, y_axis, quadrants, items: entries, .. } = &spec.data else { return Err(Error::Invalid("quadrant data".into())); };
    let (mut refusals, mut broken) = (Vec::new(), 0);
    let [_, _, words, title] = sizes;
    let caption = fit.line(words, true)?;
    let ends = fit.widest([y_axis.low.as_str(), y_axis.high.as_str()], words, false)?.min(width * 0.12);
    // Without words for its ends the vertical axis itself still needs its place left of the plot.
    let ends = if ends > 0.0 { ends + 10.0 } else { 4.0 };
    for (value, name) in [(&y_axis.low, "low"), (&y_axis.high, "high")] {
        let place = Room { what: "axis end", pointer: format!("/data/y_axis/{name}"), size: words, bold: false, width: (ends - 10.0).max(1.0), height: 2.0 * caption, advice: "shorten it" };
        refusals.extend(fit.check(spec, &place, value)?);
        if !value.is_empty() { broken += fit.poor(&label(value, words, "@dk1", false), place.width, false)?; }
    }
    let tall = height - 2.0 * (caption + 8.0);
    let wide = (tall * 1.5).min(width * 0.52 - ends).max(width * 0.36 - ends);
    let plot = [ends, caption + 8.0, wide, tall];
    if tall < 180.0 || wide < 200.0 { return Err(too_small("the axes of the quadrant")); }
    let named = quadrants.iter().any(|name| !name.is_empty());
    let strip = if named { fit.line(title, true)? + 16.0 } else { 0.0 };
    for (index, name) in quadrants.iter().enumerate() {
        let place = Room { what: "quadrant name", pointer: format!("/data/quadrants/{index}"), size: title, bold: true, width: (wide - SEAM) / 2.0 - 24.0, height: strip - 16.0, advice: "shorten it, enlarge the part frame" };
        refusals.extend(fit.check(spec, &place, name)?);
    }
    let third = wide / 3.0 - 8.0;
    for (value, name, bold) in [(&x_axis.low, "low", false), (&x_axis.high, "high", false)] {
        let place = Room { what: "axis end", pointer: format!("/data/x_axis/{name}"), size: words, bold, width: third, height: caption, advice: "shorten it, enlarge the part frame" };
        refusals.extend(fit.check(spec, &place, value)?);
    }
    let middle = wide - 2.0 * fit.widest([x_axis.low.as_str(), x_axis.high.as_str()], words, false)?.min(third) - 24.0;
    for (value, pointer, room) in [(&x_axis.label, "/data/x_axis/label", middle), (&y_axis.label, "/data/y_axis/label", ends + wide)] {
        let place = Room { what: "axis label", pointer: pointer.into(), size: words, bold: true, width: room, height: caption, advice: "shorten it or the names of its ends, enlarge the part frame" };
        refusals.extend(fit.check(spec, &place, value)?);
    }
    let marker = marker_diameter(fit, words);
    let list_left = ends + wide + LIST_GAP;
    let list = [list_left, width - list_left];
    let room = list[1] - marker - 14.0;
    if room < 120.0 { return Err(too_small("the items beside the plot")); }
    let air = (sizes[0] * 0.32).max(6.0);
    let mut rows = Vec::new();
    for (index, item) in entries.iter().enumerate() {
        let content = Rich::default().add(&item.label, sizes[0], "@dk1", true, 200).add(&item.detail, sizes[1], "@dk2", false, 0).finish();
        let content_height = fit.height(&content, room)?;
        broken += fit.poor(&content, room, false)?;
        for (value, size, bold, name) in [(&item.label, sizes[0], true, "label"), (&item.detail, sizes[1], false, "detail")] {
            let place = Room { what: "item text", pointer: format!("/data/items/{index}/{name}"), size, bold, width: room, height: content_height, advice: "shorten it, enlarge the part frame" };
            refusals.extend(fit.check(spec, &place, value)?);
        }
        rows.push(round(content_height.max(marker) + 2.0 * air));
    }
    let plan = Plan { sizes, plot, caption, strip, ends, marker, list, rows };
    let need = Need { height: plan.rows.iter().sum(), available: height, broken, size: sizes[0], refusals };
    Ok((plan, need))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let PartData::Quadrant { items: entries, .. } = &spec.data else { return Ok(Vec::new()); };
    let (plan, mut need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, width, height, fit, sizes))?;
    if need.refusals.is_empty() && !need.fits() {
        let fits = plan.rows.iter().scan(0.0, |total, row| { *total += row; Some(*total) }).take_while(|total| *total <= need.available + 0.01).count();
        need.refusals.push(fit.too_many(spec, "items", "item", plan.sizes[0], [fits, plan.rows.len()], [need.height, need.available], "shorten or leave out the details, split the figure across slides"));
    }
    // A marker that hides the number of another one leaves the reader without either.
    for (index, item) in entries.iter().enumerate() {
        for (earlier, other) in entries.iter().enumerate().take(index) {
            let (one, two) = (plan.at(item.x, item.y), plan.at(other.x, other.y));
            let distance = (one[0] - two[0]).hypot(one[1] - two[1]);
            if distance < plan.marker * 0.8 {
                need.refusals.push(PartOverflow { pointer: Some(format!("/data/items/{index}")),
                    message: format!("{} items[{index}] \"{}\" covers items[{earlier}] \"{}\": their markers are {}px apart and {}px wide; move one of them by about {} in x or {} in y, or describe both as one item", spec.preset, item.label, other.label, distance.round(), plan.marker.round(),
                        share_of(plan.marker, plan.plot[2]), share_of(plan.marker, plan.plot[3])),
                    missing_glyphs: false, measured: Some(plan.marker.ceil() as u32), available: Some(distance as u32) });
            }
        }
    }
    Ok(need.refusals)
}

/// The share of an axis `length` px long that a marker takes, rounded up to hundredths.
fn share_of(marker: f64, length: f64) -> f64 { (marker / length * 100.0).ceil() / 100.0 }

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let PartData::Quadrant { x_axis, y_axis, quadrants, highlight, items: entries } = &spec.data else { return Err(Error::Invalid("quadrant data".into())); };
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let (plan, need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, width, height, fit, sizes))?;
    if !need.fits() { return Err(too_small("the items beside the plot")); }
    let [_, _, caption, title] = plan.sizes;
    let [plot_left, plot_top, wide, tall] = [left + plan.plot[0], top + plan.plot[1], plan.plot[2], plan.plot[3]];
    let half = [(wide - SEAM) / 2.0, (tall - SEAM) / 2.0];
    let (neutral, tint) = (quiet(theme), pale(theme));
    for (index, corner) in [QuadrantCorner::TopLeft, QuadrantCorner::TopRight, QuadrantCorner::BottomLeft, QuadrantCorner::BottomRight].into_iter().enumerate() {
        let (right, low) = (index % 2 == 1, index > 1);
        let on = *highlight == Some(corner);
        let (x, y) = (plot_left + if right { half[0] + SEAM } else { 0.0 }, plot_top + if low { half[1] + SEAM } else { 0.0 });
        let fill = if on { &tint } else { &neutral };
        shape(drawing, Fill::solid("rect", fill), [x, y, half[0], half[1]], None);
        let Some(name) = quadrants.get(index).filter(|name| !name.is_empty()) else { continue; };
        drawing.name_next_at(format!("quadrants[{index}]"), format!("/data/quadrants/{index}"));
        let words = label_on(drawing, fill, name, title, if on { "@accent1" } else { "@dk2" }, true);
        text(drawing, [x + 12.0, if low { y + half[1] - plan.strip + 8.0 } else { y + 8.0 }, half[0] - 24.0, plan.strip - 16.0], words, if right { TextAlign::Right } else { TextAlign::Left }, if low { VerticalAlign::Bottom } else { VerticalAlign::Top });
    }
    // The axes run along the outer edges; their arrows point to the high ends.
    let bottom = plot_top + tall;
    line(drawing, [plot_left - 2.0, bottom + 2.0], [plot_left + wide + 6.0, bottom + 2.0], "@dk2", 1.5, false, true);
    line(drawing, [plot_left - 2.0, bottom + 2.0], [plot_left - 2.0, plot_top - 6.0], "@dk2", 1.5, false, true);
    drawing.name_next_at("y_axis.label".into(), "/data/y_axis/label".into());
    text(drawing, [left, top, plan.ends + wide, plan.caption], label(&y_axis.label, caption, "@dk1", true), TextAlign::Left, VerticalAlign::Middle);
    let below = bottom + 8.0;
    let side = fit.widest([x_axis.low.as_str(), x_axis.high.as_str()], caption, false)?.min(wide / 3.0 - 8.0);
    drawing.name_next_at("x_axis.label".into(), "/data/x_axis/label".into());
    text(drawing, [plot_left + side + 12.0, below, wide - 2.0 * side - 24.0, plan.caption], label(&x_axis.label, caption, "@dk1", true), TextAlign::Center, VerticalAlign::Middle);
    for (value, name, x, alignment) in [(&x_axis.low, "low", plot_left, TextAlign::Left), (&x_axis.high, "high", plot_left + wide - side, TextAlign::Right)] {
        if value.is_empty() { continue; }
        drawing.name_next_at(format!("x_axis.{name}"), format!("/data/x_axis/{name}"));
        text(drawing, [x, below, side, plan.caption], label(value, caption, "@dk2", false), alignment, VerticalAlign::Middle);
    }
    for (value, name, y, vertical) in [(&y_axis.high, "high", plot_top, VerticalAlign::Top), (&y_axis.low, "low", bottom - 2.0 * plan.caption, VerticalAlign::Bottom)] {
        if value.is_empty() { continue; }
        drawing.name_next_at(format!("y_axis.{name}"), format!("/data/y_axis/{name}"));
        let (words, room) = (label(value, caption, "@dk2", false), plan.ends - 10.0);
        let slack = fit.slack(&words, room, false)?;
        text(drawing, [left + slack, y, room - slack, 2.0 * plan.caption], words, TextAlign::Right, vertical);
    }
    // Where some items are emphasized they alone have the accent.
    let some = entries.iter().any(|item| item.emphasis);
    let fill = |emphasis: bool| if emphasis || !some { "@accent1" } else { "@dk2" };
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by_key(|index| entries[*index].emphasis);
    for index in order {
        let [x, y] = plan.at(entries[index].x, entries[index].y);
        number(drawing, [left + x, top + y], plan.marker, index + 1, caption, fill(entries[index].emphasis));
    }
    // The list has the height of the plot; its rows stand at the top, as the reader starts there.
    let needs = even(&plan.rows, need.available);
    let limits: Vec<f64> = needs.iter().map(|row| (row * 1.35).max(plan.sizes[0] * 3.6)).collect();
    let heights = share(&needs, &limits, height);
    let mut y = top + ((height - heights.iter().sum::<f64>()) / 2.0).clamp(0.0, plan.plot[1]);
    let list = left + plan.list[0];
    for (index, (item, tall)) in entries.iter().zip(&heights).enumerate() {
        number(drawing, [list + plan.marker / 2.0, y + tall / 2.0], plan.marker, index + 1, caption, fill(item.emphasis));
        let content = Rich::default().add(&item.label, plan.sizes[0], "@dk1", true, 200).add(&item.detail, plan.sizes[1], "@dk2", false, 0).finish();
        drawing.name_next_at(format!("items[{index}]"), format!("/data/items/{index}"));
        let room = plan.list[1] - plan.marker - 14.0;
        text(drawing, [list + plan.marker + 14.0, y, room - fit.slack(&content, room, false)?, *tall], content, TextAlign::Left, VerticalAlign::Middle);
        y += tall;
        if index + 1 < entries.len() { super::marks::rule(drawing, list, y, plan.list[1], false, theme); }
    }
    Ok(Drawn { bottom: top + height, flexible: Vec::new() })
}

/// The axes with their ends, then each item with its number, its place on both axes and its quadrant.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let PartData::Quadrant { x_axis, y_axis, quadrants, items: entries, .. } = &spec.data else { return Vec::new(); };
    let axis = |axis: &QuadrantAxis| match (axis.low.is_empty() || axis.high.is_empty(), japanese) {
        (true, _) => axis.label.clone(),
        (false, true) => format!("{}（{}から{}）", axis.label, axis.low, axis.high),
        (false, false) => format!("{} ({} to {})", axis.label, axis.low, axis.high),
    };
    let axes = if japanese { format!("軸：横は{}、縦は{}", axis(x_axis), axis(y_axis)) } else { format!("Axes: horizontal {}; vertical {}", axis(x_axis), axis(y_axis)) };
    let places = entries.iter().enumerate().map(|(index, item)| {
        // An item on the seam belongs to no quadrant.
        let name = if item.x == 0.5 || item.y == 0.5 { None } else { quadrants.get(usize::from(item.x > 0.5) + if item.y > 0.5 { 0 } else { 2 }).filter(|name| !name.is_empty()) };
        let quadrant = name.map_or(String::new(), |name| if japanese { format!("、{name}") } else { format!(", {name}") });
        let detail = if item.detail.is_empty() { String::new() } else { format!("{}{}", if japanese { "、" } else { ", " }, clause(&item.detail)) };
        let (x, y) = (&x_axis.label, &y_axis.label);
        if japanese { format!("{}. {}（{x} {}、{y} {}{quadrant}{detail}）", index + 1, item.label, item.x, item.y) } else { format!("{}. {} ({x} {}, {y} {}{quadrant}{detail})", index + 1, item.label, item.x, item.y) }
    }).collect::<Vec<_>>().join(if japanese { "、" } else { "; " });
    vec![axes, if japanese { format!("項目（軸上の位置は0から1）：{places}") } else { format!("Items, each axis from 0 to 1: {places}") }]
}
