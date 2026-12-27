use super::briefing::{badge, label, label_on, mix, shape, too_small, Drawn, Fill, Rich};
use super::business::{items, single};
use super::fit::{clause, even, largest, round, share, Fit, Need, Room, EXACT};
use super::marks::{border, corner, pale, quiet, SMALLEST};
use super::{Drawing, PartData, PartOverflow, PartSpec};
use crate::{graphs::GraphIcon, model::TextAlign, Error, Result};
use serde::{Deserialize, Serialize};

/// A component of a layer. `emphasis` marks the one that the slide is about.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StackItem {
    #[schemars(length(min = 1, max = 28))] pub label: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub emphasis: bool,
}

/// A layer, the top one first. Its `detail` stands under its name; a layer without components has it in the place of the components.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StackLayer {
    #[schemars(length(min = 1, max = 24))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 80))] pub detail: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 5))] pub items: Vec<StackItem>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub emphasis: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub icon: Option<GraphIcon>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StackPosition { #[default] Right, Left }

fn right(position: &StackPosition) -> bool { *position == StackPosition::Right }

/// What cuts across all layers, such as security or operations: a pillar beside them.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StackPillar {
    #[schemars(length(min = 1, max = 24))] pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4))] pub items: Vec<StackItem>,
    #[serde(default, skip_serializing_if = "right")] pub position: StackPosition,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub emphasis: bool,
}

/// Text sizes to try, from the largest: the name of a layer, its explanation and a component; and the least room above and below a text in
/// its box, which only the last step takes down to what a box needs.
const SIZES: [([f64; 3], f64); 7] = [
    ([24.0, 17.0, 20.0], 12.0), ([22.0, 16.0, 19.0], 12.0), ([20.0, 16.0, 18.0], 12.0), ([18.0, 15.0, 17.0], 12.0), ([17.0, SMALLEST, 16.0], 12.0), ([16.0, SMALLEST, 15.0], 10.0),
    ([16.0, SMALLEST, SMALLEST], 8.0),
];
/// The room between two layers and beside the pillar, between the name of a layer and its components, and around the components.
const SEAM: f64 = 10.0;
const SPLIT: f64 = 6.0;
const CHIP_GAP: f64 = 10.0;
/// The room left and right of a text in its box: a name, an explanation in place of components, a component.
const INSET: [f64; 3] = [14.0, 18.0, 10.0];
/// A layer or a component that is taller than this is an empty box.
const LAYER: f64 = 150.0;
const CHIP_HEIGHT: f64 = 84.0;

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::Stack { layers, side } = data else { return Ok(()); };
    items(layers.len(), 2, 6, "stack layers")?;
    for (index, layer) in layers.iter().enumerate() {
        single(&layer.label, 24, &format!("stack layers[{index}].label"), true)?;
        super::briefing::field(&layer.detail, 80, &format!("stack layers[{index}].detail"), false)?;
        if layer.items.len() > 5 { return Err(Error::Limit(format!("stack layers[{index}].items allows at most five components"))); }
        for (item, entry) in layer.items.iter().enumerate() { single(&entry.label, 28, &format!("stack layers[{index}].items[{item}].label"), true)?; }
        if let Some(icon) = &layer.icon { crate::graphs::validate_icon(icon)?; }
    }
    if let Some(side) = side {
        single(&side.label, 24, "stack side.label", true)?;
        if side.items.len() > 4 { return Err(Error::Limit("stack side.items allows at most four components".into())); }
        for (item, entry) in side.items.iter().enumerate() { single(&entry.label, 28, &format!("stack side.items[{item}].label"), true)?; }
    }
    Ok(())
}

struct Plan {
    sizes: [f64; 3],
    /// Left and width of the layers and of the pillar within the body.
    layers: [f64; 2],
    pillar: [f64; 2],
    /// The width of the names; the whole layer where no layer holds anything else.
    name: f64,
    padding: [f64; 2],
    chip: [f64; 2],
    /// The widths of the components, layer by layer.
    chips: Vec<Vec<f64>>,
    icon: f64,
    rows: Vec<f64>,
    /// The height of the pillar's name with its padding.
    head: f64,
}

/// Whether the explanation of a layer takes the place of components that it does not have. Otherwise it stands under the name.
fn beside(layer: &StackLayer) -> bool { layer.items.is_empty() && !layer.detail.is_empty() }

fn name(layer: &StackLayer, sizes: [f64; 3], color: &str, muted: &str) -> Vec<crate::rich_text::RichParagraph> {
    Rich::default().add(&layer.label, sizes[0], color, true, 200).add(if beside(layer) { "" } else { &layer.detail }, sizes[1], muted, false, 0).finish()
}

/// The widths of components side by side where equal ones would break a name: each has the width that its name needs, and the boxes that need
/// less than the others share the rest equally. `None` where the layer is too narrow for that.
fn unequal(needs: &[f64], available: f64) -> Option<Vec<f64>> {
    if needs.is_empty() || needs.iter().sum::<f64>() > available { return None; }
    let mut level = available / needs.len() as f64;
    loop {
        let wide: Vec<f64> = needs.iter().copied().filter(|need| *need > level).collect();
        // Names that fill the layer to the last hundredth leave nothing to share, and rounding may count the box with the least need as well.
        if wide.len() == needs.len() { break; }
        let next = (available - wide.iter().sum::<f64>()) / (needs.len() - wide.len()) as f64;
        if level - next < 0.01 { break; }
        level = next;
    }
    Some(needs.iter().map(|need| need.max(level)).collect())
}

fn plan(spec: &PartSpec, width: f64, height: f64, fit: &Fit, (sizes, least): ([f64; 3], f64)) -> Result<(Plan, Need)> {
    let PartData::Stack { layers, side } = &spec.data else { return Err(Error::Invalid("stack data".into())); };
    let mut need = Need { size: sizes[2], ..Need::default() };
    let high = fit.padding(least)[1];
    let padding = [fit.padding(INSET[0])[0], high];
    let chip = [fit.padding(INSET[2])[0], fit.padding(least.min(INSET[2]))[1]];
    let margin = CHIP_GAP.min(high);
    let two_lines = 2.0 * fit.line(sizes[2], true)? + 1.0;
    let component = |entry: &StackItem, box_width: f64, pointer: String, need: &mut Need| -> Result<f64> {
        let room = box_width - 2.0 * chip[0];
        let tall = fit.height(&label(&entry.label, sizes[2], "@dk1", true), room)?;
        let place = Room { what: "component", pointer, size: sizes[2], bold: true, width: room, height: tall.min(two_lines), advice: "shorten it, use fewer components in this layer, enlarge the part frame" };
        need.refusals.extend(fit.check(spec, &place, &entry.label)?);
        need.broken += usize::from(fit.breaks(&entry.label, sizes[2], true, room)?) + fit.poor(&label(&entry.label, sizes[2], "@dk1", true), room, true)?;
        Ok(tall + 2.0 * chip[1])
    };
    let pillar_width = match side {
        Some(side) => {
            let words = (fit.width(&side.label, sizes[0], true)? + 2.0 * padding[0]).max(fit.widest(side.items.iter().map(|item| item.label.as_str()), sizes[2], true)? + 2.0 * (chip[0] + margin));
            round(words.clamp(width * 0.15, width * 0.23))
        }
        None => 0.0,
    };
    let left = side.as_ref().is_some_and(|side| side.position == StackPosition::Left);
    let bands = width - if side.is_some() { pillar_width + SEAM } else { 0.0 };
    let icon = if layers.iter().any(|layer| layer.icon.is_some()) { fit.marker(fit.size(sizes[0]) * 1.8) } else { 0.0 };
    let icon_room = if icon > 0.0 { icon + 12.0 } else { 0.0 };
    // The names take what the longest one or the longest explanation needs, within the share of the width that leaves the components enough.
    let words = fit.widest(layers.iter().map(|layer| layer.label.as_str()), sizes[0], true)?.max(fit.widest(layers.iter().filter(|layer| !beside(layer)).map(|layer| layer.detail.as_str()), sizes[1], false)?);
    let bare = layers.iter().all(|layer| layer.items.is_empty() && layer.detail.is_empty());
    let name_width = if bare { bands } else { round((words + icon_room + 2.0 * padding[0]).clamp(bands * 0.2, bands * 0.33)) };
    let name_room = name_width - icon_room - 2.0 * padding[0];
    let ground = bands - name_width - SPLIT;
    if name_room < 60.0 || !bare && ground < 180.0 { return Err(too_small("the layers")); }
    let (mut rows, mut chips) = (Vec::new(), Vec::new());
    for (index, layer) in layers.iter().enumerate() {
        let words = name(layer, sizes, "@dk1", "@dk2");
        let tall = fit.height(&words, name_room)?;
        need.broken += fit.poor(&words, name_room, bare && icon == 0.0)?;
        let detail = ground - 2.0 * INSET[1];
        let mut inner = 0.0;
        if beside(layer) {
            let words = label(&layer.detail, sizes[2], "@dk1", false);
            inner = fit.height(&words, detail)?;
            need.broken += fit.poor(&words, detail, false)?;
        }
        for (value, size, bold, field, room) in [(&layer.label, sizes[0], true, "label", name_room), (&layer.detail, if beside(layer) { sizes[2] } else { sizes[1] }, false, "detail", if beside(layer) { detail } else { name_room })] {
            let place = Room { what: "layer text", pointer: format!("/data/layers/{index}/{field}"), size, bold, width: room, height: tall.max(inner), advice: "shorten its longest word, enlarge the part frame" };
            need.refusals.extend(fit.check(spec, &place, value)?);
        }
        need.broken += usize::from(fit.breaks(&layer.label, sizes[0], true, name_room)?);
        inner += 2.0 * high;
        let count = layer.items.len();
        let shared = ground - 2.0 * margin - CHIP_GAP * count.saturating_sub(1) as f64;
        // Equal boxes read as equals. Where they break a name, its box takes the missing width from those that have it to spare: for one
        // line, in a full row without the air for a wider font, and otherwise for two lines that divide no word.
        let needs = |width: &dyn Fn(&str) -> Result<f64>| layer.items.iter().map(|entry| Ok(width(&entry.label)? + 2.0 * chip[0])).collect::<Result<Vec<f64>>>();
        let mut widths = vec![shared / count.max(1) as f64; count];
        let mut least = usize::MAX;
        for attempt in 0..4 {
            let tried = match attempt {
                0 => Some(widths.clone()),
                1 => unequal(&needs(&|value| fit.width(value, sizes[2], true))?, shared),
                2 => unequal(&needs(&|value| fit.width_with(value, sizes[2], true, EXACT))?, shared),
                _ => unequal(&needs(&|value| fit.least(value, sizes[2], true))?, shared),
            };
            let Some(tried) = tried else { continue; };
            let mut found = Need::default();
            for (entry, wide) in layer.items.iter().zip(&tried) { component(entry, *wide, String::new(), &mut found)?; }
            let broken = found.broken + found.refusals.len();
            if broken < least { (widths, least) = (tried, broken); }
            if least == 0 { break; }
        }
        for (item, (entry, wide)) in layer.items.iter().zip(&widths).enumerate() {
            inner = inner.max(component(entry, *wide, format!("/data/layers/{index}/items/{item}/label"), &mut need)? + 2.0 * margin);
        }
        rows.push(round((tall + 2.0 * high).max(inner)));
        chips.push(widths);
    }
    let gaps = SEAM * (layers.len() - 1) as f64;
    let mut head = 0.0;
    if let Some(side) = side {
        let room = pillar_width - 2.0 * padding[0];
        let tall = fit.height(&label(&side.label, sizes[0], "@dk1", true), room)?;
        let place = Room { what: "pillar label", pointer: "/data/side/label".into(), size: sizes[0], bold: true, width: room, height: tall, advice: "shorten its longest word, enlarge the part frame" };
        need.refusals.extend(fit.check(spec, &place, &side.label)?);
        need.broken += usize::from(fit.breaks(&side.label, sizes[0], true, room)?) + fit.poor(&label(&side.label, sizes[0], "@dk1", true), room, true)?;
        head = tall + 2.0 * high;
        let mut pillar = head;
        if !side.items.is_empty() {
            let mut tallest = 0.0_f64;
            for (item, entry) in side.items.iter().enumerate() { tallest = tallest.max(component(entry, pillar_width - 2.0 * margin, format!("/data/side/items/{item}/label"), &mut need)?); }
            pillar += SPLIT + 2.0 * margin + side.items.len() as f64 * (tallest + CHIP_GAP) - CHIP_GAP;
        }
        // The pillar is as tall as the layers together; where it needs more, the layers grow to its height.
        let total: f64 = rows.iter().sum::<f64>() + gaps;
        if pillar > total { let more = (pillar - total) / rows.len() as f64; for row in &mut rows { *row += more; } }
    }
    (need.height, need.available) = (rows.iter().sum(), height - gaps);
    let (bands_left, pillar_left) = if left { (pillar_width + SEAM, 0.0) } else { (0.0, width - pillar_width) };
    Ok((Plan { sizes, layers: [bands_left, bands], pillar: [pillar_left, pillar_width], name: name_width, padding, chip, chips, icon, rows, head }, need))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let (plan, mut need) = largest(&SIZES, |step| plan(spec, width, height, fit, step))?;
    if need.refusals.is_empty() && !need.fits() {
        let fits = plan.rows.iter().scan(-SEAM, |total, row| { *total += row + SEAM; Some(*total) }).take_while(|total| *total <= height + 0.01).count();
        need.refusals.push(fit.too_many(spec, "layers", "layer", plan.sizes[0], [fits, plan.rows.len()], [need.height, need.available], "shorten the details and the components"));
    }
    Ok(need.refusals)
}

/// The boxes of a stack: the ground behind components, the name of a layer or of the pillar, and a component.
struct Boxes<'a> { plan: &'a Plan, fit: &'a Fit<'a>, light: String, tint: String, neutral: String, edge: String }

impl Boxes<'_> {
    /// A box with `words`, or a ground without any.
    fn block(&self, drawing: &mut Drawing, fill: &str, [x, y, width, height]: [f64; 4], words: Option<(Vec<crate::rich_text::RichParagraph>, TextAlign, [f64; 4])>) {
        shape(drawing, Fill::solid("roundRect", fill).rounded(corner(width, height)), [x, y, width, height], words);
    }

    /// Fill of a name and the colors on it: the accent where the slide is about it, otherwise a gray that leaves the eye to the accent.
    fn head(&self, drawing: &Drawing, on: bool) -> (String, String, String) {
        let small = self.plan.sizes[1];
        if on { let color = drawing.readable_color("@lt1", "@accent1", small, false); return ("@accent1".into(), color.clone(), color); }
        (self.light.clone(), "@dk1".into(), drawing.readable_color("@dk2", &self.light, small, false))
    }

    fn ground(&self, on: bool) -> &str { if on { &self.tint } else { &self.neutral } }

    fn component(&self, drawing: &mut Drawing, entry: &StackItem, place: (String, String), bounds: [f64; 4]) -> Result<()> {
        let [wide, high] = self.plan.chip;
        let (fill, stroke) = if entry.emphasis { ("@accent1", "@accent1") } else { ("@lt1", self.edge.as_str()) };
        let words = label_on(drawing, fill, &entry.label, self.plan.sizes[2], if entry.emphasis { "@lt1" } else { "@dk1" }, entry.emphasis);
        let wide = wide + self.fit.slack(&words, bounds[2] - 2.0 * wide, true)? / 2.0;
        drawing.name_next_at(place.0, place.1);
        shape(drawing, Fill { preset: "roundRect", fill, stroke, stroke_width: 1.0, radius: Some(corner(bounds[2], bounds[3])) }, bounds, Some((words, TextAlign::Center, [wide, high, wide, high])));
        Ok(())
    }
}

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let PartData::Stack { layers, side } = &spec.data else { return Err(Error::Invalid("stack data".into())); };
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let (plan, need) = largest(&SIZES, |step| plan(spec, width, height, fit, step))?;
    if !need.fits() { return Err(too_small("the layers")); }
    let needs = even(&plan.rows, need.available);
    let rows = share(&needs, &needs.iter().map(|need| need.max(LAYER)).collect::<Vec<_>>(), need.available);
    let extent = rows.iter().sum::<f64>() + SEAM * (rows.len() - 1) as f64;
    // Where a layer, a component or the pillar is emphasized it alone has the accent.
    let some = layers.iter().any(|layer| layer.emphasis || layer.items.iter().any(|item| item.emphasis)) || side.as_ref().is_some_and(|side| side.emphasis || side.items.iter().any(|item| item.emphasis));
    let boxes = Boxes { plan: &plan, fit, light: mix("@dk2", theme, 0.80), tint: pale(theme), neutral: quiet(theme), edge: border(theme) };
    let [across, high] = plan.padding;
    let margin = CHIP_GAP.min(high);
    let [x, bands] = [left + plan.layers[0], plan.layers[1]];
    let start = top + ((height - extent) / 2.0).max(0.0);
    let mut y = start;
    for (index, (layer, tall)) in layers.iter().zip(&rows).enumerate() {
        let on = layer.emphasis || !some;
        let (fill, color, muted) = boxes.head(drawing, on);
        let icon_room = if plan.icon > 0.0 { plan.icon + 12.0 } else { 0.0 };
        let alignment = if plan.name >= bands && plan.icon == 0.0 { TextAlign::Center } else { TextAlign::Left };
        drawing.name_next_at(format!("layers[{index}]"), format!("/data/layers/{index}"));
        let words = name(layer, plan.sizes, &color, &muted);
        let centered = matches!(alignment, TextAlign::Center);
        let slack = fit.slack(&words, plan.name - 2.0 * across - icon_room, centered)?;
        let [before, after] = if centered { [slack / 2.0; 2] } else { [0.0, slack] };
        boxes.block(drawing, &fill, [x, y, plan.name, *tall], Some((words, alignment, [across + icon_room + before, high, across + after, high])));
        if let Some(icon) = &layer.icon { badge(drawing, icon, [x + across, y + (tall - plan.icon) / 2.0], plan.icon, "@lt1")?; }
        if plan.name < bands {
            let ground = [x + plan.name + SPLIT, y, bands - plan.name - SPLIT, *tall];
            if beside(layer) {
                drawing.name_next_at(format!("layers[{index}].detail"), format!("/data/layers/{index}/detail"));
                let words = label(&layer.detail, plan.sizes[2], "@dk1", false);
                let slack = fit.slack(&words, ground[2] - 2.0 * INSET[1], false)?;
                boxes.block(drawing, boxes.ground(on), ground, Some((words, TextAlign::Left, [INSET[1], high, INSET[1] + slack, high])));
            } else { boxes.block(drawing, boxes.ground(on), ground, None); }
            let box_height = (tall - 2.0 * margin).min(CHIP_HEIGHT.max(tall * 0.66));
            let mut left = ground[0] + margin;
            for (item, (entry, wide)) in layer.items.iter().zip(&plan.chips[index]).enumerate() {
                let place = (format!("layers[{index}].items[{item}]"), format!("/data/layers/{index}/items/{item}/label"));
                boxes.component(drawing, entry, place, [left, y + (tall - box_height) / 2.0, *wide, box_height])?;
                left += wide + CHIP_GAP;
            }
        }
        y += tall + SEAM;
    }
    if let Some(side) = side {
        let [x, wide] = [left + plan.pillar[0], plan.pillar[1]];
        let on = side.emphasis || !some;
        let (fill, color, _) = boxes.head(drawing, on);
        // Without components the name takes the whole pillar.
        let head = if side.items.is_empty() { extent } else { plan.head };
        drawing.name_next_at("side.label".into(), "/data/side/label".into());
        let words = label(&side.label, plan.sizes[0], &color, true);
        let across = across + fit.slack(&words, wide - 2.0 * across, true)? / 2.0;
        boxes.block(drawing, &fill, [x, start, wide, head], Some((words, TextAlign::Center, [across, high, across, high])));
        if !side.items.is_empty() {
            let ground = [x, start + head + SPLIT, wide, extent - head - SPLIT];
            boxes.block(drawing, boxes.ground(on), ground, None);
            // Its components share the height: what they stand for reaches across all layers.
            let count = side.items.len() as f64;
            let tall = (ground[3] - 2.0 * margin - CHIP_GAP * (count - 1.0)) / count;
            for (item, entry) in side.items.iter().enumerate() {
                boxes.component(drawing, entry, (format!("side.items[{item}]"), format!("/data/side/items/{item}/label")), [x + margin, ground[1] + margin + item as f64 * (tall + CHIP_GAP), wide - 2.0 * margin, tall])?;
            }
        }
    }
    Ok(Drawn { bottom: start + extent, flexible: Vec::new() })
}

/// The layers from the top with their components, then what cuts across all of them.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let PartData::Stack { layers, side } = &spec.data else { return Vec::new(); };
    let (colon, comma) = if japanese { ("：", "、") } else { (": ", ", ") };
    let names = |entries: &[StackItem]| entries.iter().map(|entry| if !entry.emphasis { entry.label.clone() } else if japanese { format!("{}（強調）", entry.label) } else { format!("{} (highlighted)", entry.label) }).collect::<Vec<_>>().join(comma);
    let mut sentences: Vec<String> = layers.iter().enumerate().map(|(index, layer)| {
        let head = match (index, japanese) { (0, true) => "上から順の層：", (0, false) => "Layers from the top: ", _ => "" };
        let detail = clause(&layer.detail);
        let own = if layer.items.is_empty() || detail.is_empty() { layer.label.clone() } else if japanese { format!("{}（{detail}）", layer.label) } else { format!("{} ({detail})", layer.label) };
        let content = if layer.items.is_empty() { detail.clone() } else { names(&layer.items) };
        if content.is_empty() { format!("{head}{own}") } else { format!("{head}{own}{colon}{content}") }
    }).collect();
    if let Some(side) = side {
        let own = if side.items.is_empty() { side.label.clone() } else { format!("{}{colon}{}", side.label, names(&side.items)) };
        sentences.push(if japanese { format!("すべての層にまたがるもの：{own}") } else { format!("Across all layers: {own}") });
    }
    sentences
}

#[cfg(test)]
mod tests {
    use super::unequal;

    #[test]
    fn a_long_name_takes_its_width_from_boxes_that_have_it_to_spare() {
        assert_eq!(unequal(&[40.0, 220.0, 60.0], 420.0), Some(vec![100.0, 220.0, 100.0]));
        assert_eq!(unequal(&[240.0, 240.0], 420.0), None);
        // These names fill their row to the hundredth. In binary fractions the last box is then left a little less than it needs.
        for (needs, available) in [(vec![193.86, 214.97, 112.45, 111.41], 632.69), (vec![123.54, 206.22], 329.76)] {
            assert_eq!(unequal(&needs, available), Some(needs));
        }
    }
}
