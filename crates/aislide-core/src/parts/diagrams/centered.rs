//! Diagrams in which a word stands at the middle of the height of its box, a name next to what explains it, and in which no box stays empty
//! because nobody gave an explanation.
//!
//! They replace the drawings of the same presets in `diagrams`. A part that an earlier version made has no look (`PartLook`) and keeps its
//! drawing there.
use super::{accent, count, display, filled_arrow, node_positions, Drawing, PartData, PartItem};
use crate::{design::Theme, model::{Element, TextAlign::{self, Center, Left, Right}, TextFormat, VerticalAlign::{self, Bottom, Middle, Top}}, parts::{look::{current, PartSurface}, PartSpec, PartTask}, Error, Result};

/// Whether a new part with this preset is drawn otherwise than one that an earlier version made: here, or in `diagrams` with other places for
/// its words.
pub(crate) fn applies(spec: &PartSpec) -> bool {
    let Some((category, variant)) = spec.preset.split_once('/') else { return false };
    let Some(variant) = ["balanced", "focus", "labeled"].iter().position(|known| *known == variant) else { return false };
    match category {
        "correlation" | "flow" | "puzzle" | "pyramid" | "radiation" | "step" | "tree" | "triangle" | "venn" | "vertical-flow" => true,
        "contrast" | "gantt-chart" | "matrix" => variant < 2,
        "layer" => variant == 1,
        _ => false,
    }
}

/// Whether the part that is drawn is a new one.
pub(crate) fn now() -> bool { current().surface != PartSurface::EdgeLine }

/// Draws a new part, where its preset has a drawing here.
pub(super) fn render(drawing: &mut Drawing, category: &str, variant: usize, data: &PartData, theme: &Theme) -> Option<Result<()>> {
    if !now() || variant > 2 { return None; }
    Some(match (category, data) {
        ("matrix" | "contrast", _) if variant < 2 => cells(drawing, variant, data),
        ("gantt-chart", PartData::Timeline { periods, tasks }) if variant < 2 => bars(drawing, periods, tasks, variant, theme),
        ("flow", PartData::Items { items, .. }) => across(drawing, items, variant),
        ("vertical-flow", PartData::Items { items, .. }) => down(drawing, items, variant),
        ("radiation", PartData::Items { items, center }) => around(drawing, items, center, variant),
        ("venn", PartData::Items { items, center }) => circles(drawing, items, center, variant),
        ("triangle", PartData::Items { items, center }) => corners(drawing, items, center, variant),
        ("step", PartData::Items { items, .. }) => stairs(drawing, items, variant),
        ("layer", PartData::Items { items, .. }) if variant == 1 => sheets(drawing, items),
        ("puzzle", PartData::Items { items, .. }) => pieces(drawing, items, variant),
        ("pyramid", PartData::Items { items, .. }) => tiers(drawing, items, variant),
        _ => return None,
    })
}

/// Words of a size and a color, bold or not, on a ground. Nothing where there are none.
pub(super) fn words(drawing: &mut Drawing, text: &str, frame: [f64; 4], (size, color, ground, bold): (f64, &str, &str, bool), alignment: TextAlign, vertical: VerticalAlign) {
    if text.is_empty() { return; }
    drawing.text_on(text, frame, size, color, ground, bold, alignment);
    if let Some(Element::Text { format, .. }) = drawing.elements.last_mut() { format.vertical = vertical; }
}

/// Bars over periods, each beside the name of its task. A percentage stands in the larger part of its bar: in what is done, or in what is left. Where that
/// is too short for it, it stands behind the bar, or before one that ends at the last period.
fn bars(drawing: &mut Drawing, periods: &[String], tasks: &[PartTask], variant: usize, theme: &Theme) -> Result<()> {
    let (column, row) = (832.0 / periods.len() as f64, 328.0 / tasks.len() as f64);
    let format = TextFormat { font_family: Some("@minor".into()), ..Default::default() };
    for (index, period) in periods.iter().enumerate() {
        let left = 288.0 + index as f64 * column;
        words(drawing, period, [left, 98.0, column, 36.0], (16.0, "@dk2", "@lt1", false), Center, Top);
        drawing.rect([left, 146.0, 1.0, 328.0], "@lt2");
    }
    // A few tasks have no higher bars than four, but more room between them.
    let height = (row - 20.0).min(62.0);
    for (index, task) in tasks.iter().enumerate() {
        let (top, shade) = (148.0 + index as f64 * row, accent(index));
        let (left, width, bar) = (288.0 + task.start as f64 * column, (task.end - task.start) as f64 * column, top + (row - height) / 2.0);
        words(drawing, &task.label, [24.0, top + 4.0, 238.0, row - 8.0], (18.0, "@dk1", "@lt1", true), Left, Middle);
        if variant == 0 { drawing.rect([left, bar, width, height], &shade); continue; }
        let done = width * task.progress;
        drawing.rect([left, bar, width, height], "@lt2");
        drawing.rect([left, bar, done, height], &shade);
        let (from, room, ink, ground) = if task.progress >= 0.5 { (left, done, "@lt1", shade.as_str()) } else { (left + done, width - done, "@dk1", "@lt2") };
        let share = format!("{}%", display(task.progress * 100.0));
        // Without a font nothing can be measured, and it stands in its bar.
        let long = crate::layout::text_width(&share, 14.0, true, &format, theme).map_or(0.0, |long| long + 1.0);
        let (before, behind) = (left - 288.0, 1120.0 - left - width);
        let (frame, look, alignment) = if long <= room - 4.0 { ([from + 2.0, bar, room - 4.0, height], (14.0, ink, ground, true), Center) }
            else if long + 6.0 <= behind { ([left + width + 6.0, bar, behind - 6.0, height], (14.0, "@dk1", "@lt1", true), Left) }
            else { ([288.0, bar, before - 6.0, height], (14.0, "@dk1", "@lt1", true), Right) };
        words(drawing, &share, frame, look, alignment, Middle);
    }
    Ok(())
}

/// Whether no entry has an explanation. Its names have the room for themselves.
fn unexplained(items: &[PartItem]) -> bool { items.iter().all(|item| item.detail.is_empty()) }

/// Steps beside each other: a box with the number and the name, and below it one with the explanation. `labeled` has one box for both.
fn across(drawing: &mut Drawing, items: &[PartItem], variant: usize) -> Result<()> {
    count(items.len(), 2, 6)?;
    let (slot, bare) = (1104.0 / items.len() as f64, unexplained(items));
    let (shade, ink, quiet) = if variant == 0 { ("@accent1", "@lt1", "@lt1") } else { ("@lt2", "@dk1", "@accent1") };
    // Steps without explanations stand in the middle of the figure. A box for both holds the name near its top, and the explanation below that.
    let whole = variant == 2 && !bare;
    let (top, height) = if whole { (112.0, 368.0) } else { (if bare { 198.0 } else { 144.0 }, 180.0) };
    for (index, item) in items.iter().enumerate() {
        let (left, width, inset) = (24.0 + index as f64 * slot, slot - 20.0, if variant == 1 { 32.0 } else { 14.0 });
        match variant {
            1 => drawing.polygon(vec![[left, top], [left + width - 22.0, top], [left + width, top + 90.0], [left + width - 22.0, top + 180.0], [left, top + 180.0], [left + 22.0, top + 90.0]], shade, "@accent1"),
            _ => drawing.rect([left, top, width, height], shade),
        }
        words(drawing, &format!("{:02}", index + 1), [left + inset, top + 20.0, width - inset * 2.0, 36.0], (24.0, quiet, shade, true), Left, Top);
        words(drawing, &item.label, [left + inset, top + 76.0, width - inset * 2.0, 76.0], (20.0, ink, shade, true), Left, Top);
        if !item.detail.is_empty() {
            if !whole { drawing.rect([left, 344.0, width, 136.0], "@lt2"); }
            words(drawing, &item.detail, [left + 14.0, if whole { 276.0 } else { 356.0 }, width - 28.0, if whole { 188.0 } else { 108.0 }], (18.0, "@dk2", "@lt2", false), Left, Top);
        }
        if index + 1 < items.len() { filled_arrow(drawing, [left + width + 2.0, top + height / 2.0], [left + slot - 2.0, top + height / 2.0], 16.0, "@accent1"); }
    }
    Ok(())
}

/// Steps below each other: the number, the name, and on one line with it the explanation.
fn down(drawing: &mut Drawing, items: &[PartItem], variant: usize) -> Result<()> {
    count(items.len(), 2, 5)?;
    let (row, bare) = (392.0 / items.len() as f64, unexplained(items));
    let (shade, ink) = if variant == 0 { ("@accent1", "@lt1") } else { ("@lt2", "@dk1") };
    let width = if variant == 2 || bare { 1040.0 } else { 392.0 };
    // A box that points down ends in a tip, which takes no words.
    let (height, tip) = (row - 20.0, if variant == 1 { 10.0 } else { 0.0 });
    for (index, item) in items.iter().enumerate() {
        let top = 100.0 + index as f64 * row;
        drawing.rect([24.0, top, 48.0, height], "@accent1");
        words(drawing, &(index + 1).to_string(), [28.0, top + 6.0, 40.0, height - 12.0], (20.0, "@lt1", "@accent1", true), Center, Middle);
        if variant == 1 { drawing.polygon(vec![[88.0, top], [88.0 + width, top], [88.0 + width, top + height - tip], [88.0 + width / 2.0, top + height], [88.0, top + height - tip]], shade, "@accent1"); }
        else { drawing.rect([88.0, top, width, height], shade); }
        let inner = height - 12.0 - tip / 2.0;
        words(drawing, &item.label, [108.0, top + 6.0, if bare { 1000.0 } else { 350.0 }, inner], (22.0, ink, shade, true), Left, Middle);
        if !item.detail.is_empty() {
            if variant != 2 { drawing.rect([496.0, top, 632.0, height], "@lt2"); }
            words(drawing, &item.detail, [516.0, top + 6.0, 590.0, inner], (18.0, "@dk2", "@lt2", false), Left, Middle);
        }
        if index + 1 < items.len() { filled_arrow(drawing, [48.0, top + height + 2.0], [48.0, top + row - 2.0], 14.0, "@accent1"); }
    }
    Ok(())
}

/// Entries around a center. Words beside the center begin or end at their spoke; those above and below it are centered on it.
fn around(drawing: &mut Drawing, items: &[PartItem], center_label: &str, variant: usize) -> Result<()> {
    count(items.len(), 2, 8)?;
    // The list beside the figure explains the entries. Without explanations there is nothing to list.
    let variant = if unexplained(items) && variant == 2 { 0 } else { variant };
    let (center, radius, width) = if variant == 2 { ([416.0, 286.0], [274.0, 136.0], 152.0) } else { ([576.0, 286.0], [380.0, 138.0], 200.0) };
    let positions = if items.len() == 2 { vec![[center[0] - radius[0], center[1]], [center[0] + radius[0], center[1]]] } else { node_positions(items.len(), center, radius) };
    // Three lines at 14px, and two where a diagonal entry stands close to the one beside the center.
    let explained = if items.len() > 7 { 36.0 } else { 52.0 };
    let pitch = if items.len() > 6 { 408.0 / items.len() as f64 } else { 64.0 };
    if variant == 1 { drawing.shape("ellipse", [center[0] - radius[0], center[1] - radius[1], radius[0] * 2.0, radius[1] * 2.0], "none", "@lt2"); }
    drawing.shape("ellipse", [center[0] - 96.0, center[1] - 42.0, 192.0, 84.0], "@lt1", "@accent1");
    words(drawing, center_label, [center[0] - 80.0, center[1] - 28.0, 160.0, 56.0], (18.0, "@dk1", "@lt1", true), Center, Middle);
    for (index, (item, [x, y])) in items.iter().zip(positions).enumerate() {
        let alone = variant == 2 || item.detail.is_empty();
        let (above, below) = if alone { (34.0, 34.0) } else { (44.0, explained + 6.0) };
        let [across, down] = [x - center[0], y - center[1]];
        // The part of the way from the words to the center at which the spoke leaves their frame, and that at which it reaches the center.
        let (side, edge) = ((width / 2.0 + 8.0) / across.abs().max(0.01), if down > 0.0 { above } else { below } / down.abs().max(0.01));
        let (leaves, reaches) = (side.min(edge), 1.0 / ((across / 96.0).powi(2) + (down / 42.0).powi(2)).sqrt());
        // The ring goes through the middle of the words.
        if variant == 1 { drawing.rect([x - width / 2.0 - 8.0, y - above, width + 16.0, above + below], "@lt1"); }
        if leaves + reaches < 1.0 { drawing.line([center[0] + across * reaches, center[1] + down * reaches], [x - across * leaves, y - down * leaves], false, "@dk2"); }
        let alignment = if side > edge { Center } else if across > 0.0 { Left } else { Right };
        let (left, name) = (x - width / 2.0, accent(index));
        if alone { words(drawing, &item.label, [left, y - 28.0, width, 56.0], (18.0, &name, "@lt1", true), alignment, Middle); }
        else {
            words(drawing, &item.label, [left, y - 42.0, width, 42.0], (18.0, &name, "@lt1", true), alignment, Bottom);
            words(drawing, &item.detail, [left, y + 2.0, width, explained], (14.0, "@dk2", "@lt1", false), alignment, Top);
        }
        if variant == 2 {
            let top = 98.0 + index as f64 * pitch;
            words(drawing, &format!("{}. {}", index + 1, item.label), [832.0, top, 280.0, 26.0], (17.0, "@dk1", "@lt1", true), Left, Top);
            words(drawing, &item.detail, [832.0, top + 28.0, 280.0, pitch - 30.0], (14.0, "@dk2", "@lt1", false), Left, Top);
        }
    }
    Ok(())
}

/// Two or three circles, and what they share. Two of them share enough room for a word.
fn circles(drawing: &mut Drawing, items: &[PartItem], center: &str, variant: usize) -> Result<()> {
    let three = variant == 1;
    count(items.len(), if three { 3 } else { 2 }, if three { 3 } else { 2 })?;
    // The frame of the name in each circle, and how high that of its explanation is.
    let (positions, frames, explained): (&[[f64; 2]], &[[f64; 4]], f64) = if three {
        (&[[452.0, 228.0], [652.0, 228.0], [552.0, 352.0]], &[[310.0, 146.0, 152.0, 38.0], [642.0, 146.0, 152.0, 38.0], [472.0, 398.0, 160.0, 40.0]], 36.0)
    } else { (&[[440.0, 286.0], [680.0, 286.0]], &[[280.0, 240.0, 200.0, 48.0], [640.0, 240.0, 200.0, 48.0]], 50.0) };
    for (index, position) in positions.iter().enumerate() { drawing.shape("ellipse", [position[0] - 176.0, position[1] - 148.0, 352.0, 296.0], "none", &accent(index)); }
    for (index, (item, [left, top, width, height])) in items.iter().zip(frames).enumerate() {
        let name = accent(index);
        if item.detail.is_empty() { words(drawing, &item.label, [*left, *top, *width, height + 4.0 + explained], (22.0, &name, "@lt1", true), Center, Middle); }
        else {
            words(drawing, &item.label, [*left, *top, *width, *height], (22.0, &name, "@lt1", true), Center, Bottom);
            words(drawing, &item.detail, [*left, top + height + 4.0, *width, explained], (14.0, "@dk2", "@lt1", false), Center, Top);
        }
    }
    if variant == 2 { drawing.rect([500.0, 250.0, 120.0, 72.0], "@lt2"); }
    words(drawing, center, if three { [504.0, 258.0, 96.0, 42.0] } else { [504.0, 250.0, 112.0, 72.0] }, (16.0, "@dk1", if variant == 2 { "@lt2" } else { "@lt1" }, true), Center, Middle);
    Ok(())
}

/// Three entries at the corners of a triangle, and what is between them.
fn corners(drawing: &mut Drawing, items: &[PartItem], center: &str, variant: usize) -> Result<()> {
    count(items.len(), 3, 3)?;
    let (corners, middle) = ([[576.0, 110.0], [984.0, 432.0], [168.0, 432.0]], [576.0, 320.0]);
    for index in 0..3 {
        let next = corners[(index + 1) % 3];
        if variant == 1 { drawing.polygon(vec![middle, corners[index], next], "@lt2", &accent(index)); }
        else { drawing.line(corners[index], next, variant == 2, &accent(index)); }
    }
    for (index, item) in items.iter().enumerate() {
        let (left, name) = (corners[index][0] - 132.0, accent(index));
        // The words hide the corner behind them.
        if item.detail.is_empty() {
            let top = if index == 0 { 90.0 } else { 404.0 };
            drawing.rect([left, top, 264.0, 56.0], "@lt1");
            words(drawing, &item.label, [left + 16.0, top + 4.0, 232.0, 48.0], (22.0, &name, "@lt1", true), Center, Middle);
        } else {
            let top = if index == 0 { 90.0 } else { 380.0 };
            drawing.rect([left, top, 264.0, 112.0], "@lt1");
            words(drawing, &item.label, [left + 16.0, top + 2.0, 232.0, 42.0], (22.0, &name, "@lt1", true), Center, Bottom);
            words(drawing, &item.detail, [left + 16.0, top + 48.0, 232.0, 62.0], (16.0, "@dk2", "@lt1", false), Center, Top);
        }
    }
    // The three areas meet where the words of the center stand.
    if variant == 1 && !center.is_empty() { drawing.shape("ellipse", [middle[0] - 150.0, middle[1] - 56.0, 300.0, 112.0], "@lt1", "@accent1"); }
    let width = if variant == 1 { 248.0 } else { 272.0 };
    words(drawing, center, [middle[0] - width / 2.0, middle[1] - 31.0, width, 62.0], (22.0, "@dk1", "@lt1", true), Center, Middle);
    Ok(())
}

/// Steps that rise from left to right. The name stands on its step, and the explanation in it or below it.
fn stairs(drawing: &mut Drawing, items: &[PartItem], variant: usize) -> Result<()> {
    // Each step stands 54px above the one before it, so a sixth step would reach the title band.
    count(items.len(), 2, 5)?;
    let slot = 1080.0 / items.len() as f64;
    for (index, item) in items.iter().enumerate() {
        let (left, top, width, shade) = (32.0 + index as f64 * slot, 376.0 - index as f64 * 54.0, slot - 36.0, accent(index));
        let number = (index + 1).to_string();
        if variant != 0 { drawing.line([left, top + 48.0], [left + slot - 10.0, top + 48.0], false, &shade); }
        let (foot, explained) = match variant {
            0 => {
                drawing.rect([left, top, slot - 10.0, 100.0 + index as f64 * 54.0], "@lt2");
                words(drawing, &number, [left + 14.0, top + 8.0, width, 36.0], (24.0, &shade, "@lt2", true), Left, Top);
                (top - 6.0, top + 46.0)
            }
            1 => {
                drawing.shape("ellipse", [left + 12.0, top + 28.0, 40.0, 40.0], "@lt1", &shade);
                words(drawing, &number, [left + 14.0, top + 30.0, 36.0, 36.0], (20.0, &shade, "@lt1", true), Center, Middle);
                (top + 20.0, top + 74.0)
            }
            _ => { words(drawing, &number, [left + 14.0, top + 8.0, width, 36.0], (24.0, &shade, "@lt1", true), Left, Top); (top - 2.0, top + 56.0) }
        };
        words(drawing, &item.label, [left + 14.0, foot - 64.0, width, 64.0], (20.0, "@dk1", "@lt1", true), Left, Bottom);
        words(drawing, &item.detail, [left + 14.0, explained, width, 50.0], (14.0, "@dk2", if variant == 0 { "@lt2" } else { "@lt1" }, false), Left, Top);
    }
    Ok(())
}

/// Layers seen from the side, each a little to the right of the one above it: 26px up to five layers, and the same 104px in all for six.
fn sheets(drawing: &mut Drawing, items: &[PartItem]) -> Result<()> {
    count(items.len(), 2, 6)?;
    let (row, shift) = (380.0 / items.len() as f64, (104.0 / (items.len() - 1) as f64).min(26.0));
    for (index, item) in items.iter().enumerate() {
        let (left, top) = (32.0 + index as f64 * shift, 100.0 + index as f64 * row);
        drawing.polygon(vec![[left, top + 16.0], [left + 968.0, top], [left + 1000.0, top + row - 18.0], [left + 32.0, top + row - 4.0]], "@lt2", &accent(index));
        words(drawing, &item.label, [left + 38.0, top + 17.0, 302.0, row - 28.0], (21.0, "@dk1", "@lt2", true), Left, Middle);
        words(drawing, &item.detail, [left + 360.0, top + 17.0, 600.0, row - 28.0], (16.0, "@dk2", "@lt2", false), Left, Middle);
    }
    Ok(())
}

/// Pieces beside each other, in rows of three or four.
fn pieces(drawing: &mut Drawing, items: &[PartItem], variant: usize) -> Result<()> {
    count(items.len(), 2, 6)?;
    let (columns, bare) = (if variant == 0 { items.len().min(4) } else { 3 }, unexplained(items));
    let width = if variant == 0 { 1080.0 / columns as f64 } else { 300.0 };
    // A single row stands in the middle of the figure.
    let first = if items.len() > columns { 112.0 } else { 206.0 };
    for (index, item) in items.iter().enumerate() {
        let (row, column) = ((index / columns) as f64, (index % columns) as f64);
        let (left, top) = (if variant == 0 { 32.0 } else { 100.0 + row * 70.0 } + column * width, first + row * 188.0);
        if variant == 2 { drawing.polygon(vec![[left, top], [left + width - 28.0, top], [left + width, top + 34.0], [left + width - 28.0, top + 68.0], [left + width - 28.0, top + 164.0], [left, top + 164.0], [left + 24.0, top + 82.0]], "@lt2", &accent(index)); }
        else { drawing.shape("hexagon", [left, top, width - 14.0, 164.0], "@lt2", &accent(index)); }
        let name = if bare { ([left + 42.0, top + 20.0, width - 98.0, 124.0], Middle) } else { ([left + 42.0, top + 34.0, width - 98.0, 54.0], Bottom) };
        words(drawing, &item.label, name.0, (20.0, "@dk1", "@lt2", true), Center, name.1);
        words(drawing, &item.detail, [left + 42.0, top + 92.0, width - 98.0, 58.0], (14.0, "@dk2", "@lt2", false), Center, Top);
    }
    Ok(())
}

/// The tiers of a pyramid with their numbers, and beside each its name.
fn tiers(drawing: &mut Drawing, items: &[PartItem], variant: usize) -> Result<()> {
    count(items.len(), 2, 5)?;
    let (tier, center) = (384.0 / items.len() as f64, 380.0);
    let (shade, wide) = (if variant == 2 { "@lt2" } else { "@lt1" }, |fraction: f64| if variant == 1 { (1.0 - fraction) * 660.0 } else { fraction * 660.0 });
    for (index, item) in items.iter().enumerate() {
        let (top, name) = (96.0 + index as f64 * tier, accent(index));
        let (upper, lower) = (wide(index as f64 / items.len() as f64), wide((index + 1) as f64 / items.len() as f64));
        drawing.polygon(vec![[center - upper / 2.0, top], [center + upper / 2.0, top], [center + lower / 2.0, top + tier - 8.0], [center - lower / 2.0, top + tier - 8.0]], shade, &name);
        words(drawing, &format!("{:02}", index + 1), [center - 40.0, top + tier * 0.4, 80.0, 32.0], (22.0, &name, shade, true), Center, Top);
        if item.detail.is_empty() { words(drawing, &item.label, [776.0, top, 336.0, tier - 8.0], (22.0, "@dk1", "@lt1", true), Left, Middle); }
        else {
            words(drawing, &item.label, [776.0, top + 8.0, 336.0, 40.0], (22.0, "@dk1", "@lt1", true), Left, Bottom);
            words(drawing, &item.detail, [776.0, top + 52.0, 336.0, (tier - 56.0).max(28.0)], (16.0, "@dk2", "@lt1", false), Left, Top);
        }
        if variant == 2 { drawing.line([center + lower / 2.0, top + tier / 2.0], [748.0, top + tier / 2.0], false, "@dk2"); }
    }
    Ok(())
}

/// Values in boxes, below the names of their columns and beside those of their rows. `focus` sets the last column apart.
fn cells(drawing: &mut Drawing, variant: usize, data: &PartData) -> Result<()> {
    let PartData::Matrix { rows, columns, cells, corner_label } = data else { return Err(Error::Invalid("matrix data required".into())); };
    let (width, height) = (880.0 / columns.len() as f64, 320.0 / rows.len() as f64);
    words(drawing, corner_label, [24.0, 90.0, 180.0, 52.0], (22.0, "@dk1", "@lt1", true), Left, Bottom);
    for (index, column) in columns.iter().enumerate() { words(drawing, column, [224.0 + index as f64 * width, 90.0, width - 12.0, 52.0], (22.0, &accent(index), "@lt1", true), Center, Bottom); }
    for (row_index, row) in rows.iter().enumerate() {
        let top = 150.0 + row_index as f64 * height;
        words(drawing, row, [24.0, top, 180.0, height - 12.0], (20.0, "@dk1", "@lt1", true), Left, Middle);
        for (index, cell) in cells[row_index].iter().enumerate() {
            let left = 224.0 + index as f64 * width;
            let (shade, ink) = if variant == 1 && index + 1 == columns.len() { ("@accent1", "@lt1") } else { ("@lt2", "@dk1") };
            drawing.rect([left, top, width - 12.0, height - 12.0], shade);
            words(drawing, cell, [left + 20.0, top + 10.0, width - 52.0, height - 32.0], (22.0, ink, shade, false), Center, Middle);
        }
    }
    Ok(())
}
