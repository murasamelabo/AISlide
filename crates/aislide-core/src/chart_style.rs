//! The designed look of the charts that carry `ChartOptions::style`: what the file writer, the reader and the preview have to agree on
//! (legend, gaps, markers, number formats, places and paints of labels), the native XML of those choices, and the step that fills the
//! look for a new chart. A chart without a style never comes here.
use crate::{design::Theme, model::{chart_format::*, valid_color, ChartKind, ChartSeries, Deck, Element, Slide}, native::{child, C}, pptx::empty, Error, Result};
use roxmltree::Node;
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, BTreeSet}};
use xmlwriter::XmlWriter;

#[path = "chart_style_extended.rs"]
mod extended;
#[path = "chart_style_numbers.rs"]
mod numbers;
pub(crate) use extended::{check_fills, read_extended, read_fills, settle_extended, takes_accents, BOX_FILL, FUNNEL_GAP};
pub(crate) use numbers::{close_together, decimals, nice_step, percent_format, places, shown};

/// Marks the chart part of a styled chart, so that the reopened file gives the same options back. An application that does not know the
/// extension ignores it: everything the look needs is ordinary chart formatting beside it.
pub(crate) const STYLE_NS: &str = "urn:aislide:chart-style:v1";
/// From this share of the whole on, a short label fits on its slice or stacked part at every frame size, because the text size follows the frame.
const LABEL_SHARE: f64 = 0.06;
/// From this share of the whole on, a percentage with two decimals says more than 0. A thinner slice goes without a label that says nothing else.
pub(crate) const LEAST_SHARE: f64 = 1e-4;
/// What a mark keeps of its color when other categories carry the message.
const STEP_BACK: f64 = 0.35;
const LINE_STEP_BACK: f64 = 0.45;
/// A line with more points than this is read as a curve; markers would only thicken it.
const MARKED_POINTS: usize = 12;
/// Labels in place of the value axis stay readable up to this many bars.
const DIRECT_BARS: usize = 8;
const DIRECT_SLICES: usize = 8;
const ACCENTS: [&str; 6] = ["@accent1", "@accent2", "@accent3", "@accent4", "@accent5", "@accent6"];
/// The inks of a theme for the text of a chart: for a light and for a dark page, each time the quiet one first.
const INKS: [&str; 4] = ["@dk2", "@dk1", "@lt2", "@lt1"];
/// The order in which slices take the accents, and how much of its lightness each keeps. Some palettes have a fifth accent that looks like the first. It
/// comes last and darker, because the last slice lies beside the first.
const SLICES: [(&str, f64); 6] = [("@accent1", 1.0), ("@accent2", 1.0), ("@accent3", 1.0), ("@accent4", 1.0), ("@accent6", 1.0), ("@accent5", 0.75)];
/// The free space around a label inside its slice, in pixels: left and right, above and below.
pub(crate) const SLICE_INSET: [f64; 2] = [10.0, 6.0];
/// Lightness changes for what comes after the six accents, in the order in which PowerPoint varies them.
const CYCLES: [(f64, f64); 6] = [(1.0, 0.0), (0.6, 0.0), (0.8, 0.2), (0.8, 0.0), (0.6, 0.4), (0.5, 0.0)];

/// The paint of a slice. The second round begins between the darkened sixth slice and the first, so it is the darkest one.
fn slice(point: usize) -> Paint<'static> {
    let ((color, kept), (modulate, offset)) = (SLICES[point % 6], CYCLES[[0, 5, 2, 3, 4, 1][point / 6 % 6]]);
    Paint { color, modulate: modulate * kept, offset, alpha: 1.0 }
}

pub(crate) fn stacked(kind: ChartKind) -> bool { kind.is_percent() || matches!(kind, ChartKind::StackedColumn | ChartKind::StackedBar) }

/// How a mark is painted: a color with the changes that the file writes as `a:lumMod`, `a:lumOff` and `a:alpha`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Paint<'a> { pub color: &'a str, pub modulate: f64, pub offset: f64, pub alpha: f64 }

impl<'a> Paint<'a> {
    pub fn solid(color: &'a str) -> Self { Self { color, modulate: 1.0, offset: 0.0, alpha: 1.0 } }
    pub fn faint(color: &'a str, alpha: f64) -> Self { Self { alpha, ..Self::solid(color) } }

    /// The paint as six hexadecimal digits without its transparency.
    pub fn resolve(&self, theme: &Theme) -> String {
        let base = crate::design::resolve_color(self.color, Some(theme));
        if self.modulate == 1.0 && self.offset == 0.0 { return base; }
        let [red, green, blue] = channels(&base);
        let (high, low) = (red.max(green).max(blue), red.min(green).min(blue));
        let light = (high + low) / 2.0;
        let target = (light * self.modulate + self.offset).clamp(0.0, 1.0);
        // The same hue and saturation at another lightness: scale the distance of each channel from the middle.
        let chroma = |light: f64| 1.0 - (2.0 * light - 1.0).abs();
        let factor = if chroma(light) > 0.0 { chroma(target) / chroma(light) } else { 0.0 };
        hex([red, green, blue].map(|channel| target + (channel - light) * factor))
    }

    /// What the paint looks like on a background.
    fn over(&self, theme: &Theme, background: &str) -> String {
        let (front, back) = (channels(&self.resolve(theme)), channels(background));
        hex([0, 1, 2].map(|index| front[index] * self.alpha + back[index] * (1.0 - self.alpha)))
    }

    pub fn write(&self, writer: &mut XmlWriter) {
        writer.start_element("a:solidFill");
        match self.color.strip_prefix('@') { Some(slot) => { writer.start_element("a:schemeClr"); writer.write_attribute("val", slot); } None => { writer.start_element("a:srgbClr"); writer.write_attribute("val", self.color); } }
        for (name, value, plain) in [("a:lumMod", self.modulate, 1.0), ("a:lumOff", self.offset, 0.0), ("a:alpha", self.alpha, 1.0)] { if value != plain { empty(writer, name, &[("val", &format!("{:.0}", value * 100_000.0))]); } }
        writer.end_element(); writer.end_element();
    }
}

fn channels(color: &str) -> [f64; 3] { [0, 2, 4].map(|start| color.get(start..start + 2).and_then(|value| u8::from_str_radix(value, 16).ok()).unwrap_or(0) as f64 / 255.0) }
fn hex(channels: [f64; 3]) -> String { channels.iter().map(|channel| format!("{:02X}", (channel.clamp(0.0, 1.0) * 255.0).round() as u8)).collect() }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot { Center, InsideEnd, OutsideEnd, Above }

impl Spot {
    fn native(self) -> &'static str { match self { Self::Center => "ctr", Self::InsideEnd => "inEnd", Self::OutsideEnd => "outEnd", Self::Above => "t" } }
}

/// One data label: where it goes, how it is written and whether it lies on a plate in the color of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Label<'a> { pub spot: Spot, pub color: &'a str, pub bold: bool, pub plate: bool }

/// Where the labels of a kind go when the author does not say: at the end of a bar, in the middle of a stacked part, above a point. The name of
/// a slice is too long for the slice and goes beside it.
fn usual_spot(kind: ChartKind, labels: &DataLabels) -> Spot {
    match kind {
        ChartKind::Pie | ChartKind::Pie3d if labels.show_category_name || labels.show_series_name => Spot::OutsideEnd,
        ChartKind::Pie | ChartKind::Pie3d => Spot::InsideEnd,
        ChartKind::Doughnut | ChartKind::Area | ChartKind::Bubble => Spot::Center,
        kind if stacked(kind) => Spot::Center,
        kind if kind.is_bar() => Spot::OutsideEnd,
        _ => Spot::Above,
    }
}

/// The label position of a styled file as the author gave it: the place that the look chooses anyway reads back as no choice.
pub(crate) fn read_position(kind: ChartKind, labels: &DataLabels, native: &str) -> Result<Option<LabelPosition>> {
    if usual_spot(kind, labels).native() == native { return Ok(None); }
    Ok(Some(match native { "ctr" => LabelPosition::Center, "inEnd" => LabelPosition::InsideEnd, "outEnd" => LabelPosition::OutsideEnd, "bestFit" => LabelPosition::BestFit, _ => return Err(Error::Unsupported("chart label position".into())) }))
}

#[derive(Clone, Copy)]
pub(crate) struct Look<'a> { pub kind: ChartKind, pub categories: &'a [String], pub series: &'a [ChartSeries], pub options: &'a ChartOptions, pub style: &'a ChartStyle }

impl<'a> Look<'a> {
    pub fn of(kind: ChartKind, categories: &'a [String], series: &'a [ChartSeries], options: &'a ChartOptions) -> Option<Self> {
        options.style.as_ref().map(|style| Self { kind, categories, series, options, style })
    }

    pub fn text_color(&self) -> &'a str { self.style.text_color.as_deref().unwrap_or("@dk2") }
    /// The color of data labels and, thinned, of the axis lines: the ink of the page that the text color belongs to.
    pub fn ink(&self) -> &'a str { ink_beside(self.text_color()) }
    /// The color of the page that the chart lies on, for the thin gaps between parts: dark behind light text.
    pub fn page(&self) -> &'static str {
        let text = self.text_color();
        let light = if text.starts_with('@') { text.starts_with("@lt") } else { channels(text).iter().sum::<f64>() > 1.8 };
        if light { "@dk1" } else { "@lt1" }
    }

    /// One series needs no legend: the title of the slide or of the chart says what it shows.
    pub fn legend(&self) -> LegendPosition {
        self.options.legend.unwrap_or(if self.kind.is_extended() { self.extended_legend() } else if self.kind.is_polar() {
            if self.options.data_labels.as_ref().is_some_and(|labels| labels.show_category_name) { LegendPosition::Hidden } else { LegendPosition::Right }
        } else if self.series.len() == 1 { LegendPosition::Hidden } else { LegendPosition::Top })
    }

    /// The name of the only series, written above the plot: without a legend nothing else says what the chart measures and in which unit.
    pub fn title(&self) -> Option<&'a str> {
        let [entry] = self.series else { return None; };
        if self.kind.is_extended() { return None; }
        let shown = self.style.series_title.unwrap_or(self.kind.is_polar() || self.options.legend.is_none());
        (shown && !entry.name.trim().is_empty()).then_some(entry.name.as_str())
    }

    pub fn gridlines(&self) -> bool {
        if self.kind.is_extended() { return self.extended_gridlines(); }
        self.style.gridlines.unwrap_or(self.options.primary_axis.label_position != Some(AxisLabelPosition::Hidden))
    }

    /// The space between two categories in percent of a bar: narrow for many bars, wide for few, which would otherwise become blocks.
    pub fn gap(&self, bars: usize) -> f64 {
        let table: &[f64] = if bars <= 1 { &[240.0, 200.0, 160.0, 130.0, 110.0, 90.0, 75.0, 75.0] } else { &[200.0, 160.0, 120.0, 100.0] };
        table.get(self.categories.len() - 1).copied().unwrap_or(if bars <= 1 { 60.0 } else { 80.0 })
    }

    pub fn overlap(kind: ChartKind, bars: usize) -> f64 { if stacked(kind) { 100.0 } else if bars > 1 { -6.0 } else { 0.0 } }

    /// A line at one level beside other series is a target or a limit, not a measurement: it goes without markers.
    pub fn reference(&self, kind: ChartKind, series: usize) -> bool { kind == ChartKind::Line && self.series.len() > 1 && self.categories.len() > 2 && self.series[series].values.windows(2).all(|pair| pair[0] == pair[1]) }

    /// The diameter of a point marker in points, `None` when the line shows none there.
    pub fn marker(&self, kind: ChartKind, series: usize, point: usize) -> Option<f64> {
        match kind {
            ChartKind::Line if self.reference(kind, series) => None,
            ChartKind::Scatter => Some(8.0),
            ChartKind::Line | ChartKind::Radar if self.highlighted(point) => Some(9.0),
            // A point that steps back has none: the line is transparent then and would show through the marker.
            ChartKind::Line | ChartKind::Radar if self.categories.len() <= MARKED_POINTS && !self.steps_back(point) => Some(7.0),
            _ => None,
        }
    }

    /// The first and last point of an area lie on the edges of the plot, as Office draws area charts.
    pub fn edge_to_edge(&self) -> bool { self.kind == ChartKind::Area && self.categories.len() > 1 }

    pub fn highlighted(&self, point: usize) -> bool { self.style.highlight.as_ref().is_some_and(|points| points.iter().any(|index| *index as usize == point)) }
    pub fn steps_back(&self, point: usize) -> bool { self.style.highlight.is_some() && !self.highlighted(point) }

    /// The fill of a bar, slice, bubble or point marker, and of the area under a line.
    pub fn fill(&self, kind: ChartKind, series: usize, point: usize) -> Paint<'a> {
        let color = self.series[series].color.as_str();
        let mut paint = if kind.is_polar() { slice(point) } else { Paint::solid(color) };
        paint.alpha = match kind { ChartKind::Area | ChartKind::RadarFilled => 0.22, ChartKind::Bubble => 0.65, _ => 1.0 };
        if self.steps_back(point) { paint.alpha = if kind == ChartKind::Line { LINE_STEP_BACK } else { STEP_BACK }; }
        paint
    }

    /// The paint of a line series as a whole: the curve steps back behind its highlighted points.
    pub fn stroke(&self, series: usize) -> Paint<'a> { Paint::faint(&self.series[series].color, if self.style.highlight.is_some() { LINE_STEP_BACK } else { 1.0 }) }

    /// What the labels show: what the author asked for or, in a chart with highlighted categories and no labels of its own, the value of those
    /// categories (the percentage in a pie).
    fn content(&self) -> Option<DataLabels> {
        self.options.data_labels.clone().or_else(|| self.style.highlight.as_ref().map(|_| DataLabels { show_value: !self.kind.is_polar(), show_percent: self.kind.is_polar(), ..Default::default() }))
    }

    fn east_asian(&self) -> bool { self.categories.iter().chain(self.series.iter().map(|entry| &entry.name)).flat_map(|name| name.chars()).any(|character| matches!(u32::from(character), 0x3040..=0x30FF | 0x4E00..=0x9FFF)) }

    /// The labels of the category axis, and of both axes of a scatter chart, stay at the edge of the plot when values lie below zero.
    pub fn labels_at_edge(&self, value_axis: bool, secondary: bool) -> bool { !secondary && (!value_axis || self.kind.is_xy()) }

    /// The distance between the plot and the names of the categories, in percent of the usual one. A value that hangs below its bar would read as one
    /// text with the name under it, and so would the lowest number of the axis with the first name of an area, which stands below the corner of the plot.
    pub fn name_distance(&self) -> u32 {
        let corner = self.edge_to_edge() && self.options.primary_axis.label_position != Some(AxisLabelPosition::Hidden);
        let hangs = |index: usize| { let kind = self.series[index].kind.unwrap_or(self.kind); kind.is_bar() && (0..self.categories.len()).any(|point| self.series[index].values[point] < 0.0 && self.label(kind, index, point).is_some_and(|label| label.spot == Spot::OutsideEnd)) };
        if corner || (0..self.series.len()).any(hangs) { 200 } else { 100 }
    }

    /// What a slice or a stacked part is measured against: all slices, all parts of its category in a 100% stack, else the longest stack.
    fn whole(&self, point: usize) -> f64 {
        let value = |entry: &ChartSeries, point: usize| entry.values.get(point).copied().unwrap_or(0.0);
        if self.kind.is_polar() { return self.series.iter().flat_map(|entry| &entry.values).sum(); }
        if self.kind.is_percent() { return self.series.iter().map(|entry| value(entry, point)).sum(); }
        let reach = |positive: bool| (0..self.categories.len()).map(|index| self.series.iter().map(|entry| value(entry, index)).filter(|value| (*value > 0.0) == positive).sum::<f64>().abs()).fold(0.0, f64::max);
        reach(true) + reach(false)
    }

    /// The label of one point, `None` when it has none. A part that is too small for a label on it goes without, or has it beside the slice.
    pub fn label(&self, kind: ChartKind, series: usize, point: usize) -> Option<Label<'a>> { self.label_in(kind, series, point, || self.whole(point)) }

    /// `label` for a caller that goes through many points and knows what their parts are measured against.
    fn label_in(&self, kind: ChartKind, series: usize, point: usize, whole: impl FnOnce() -> f64) -> Option<Label<'a>> {
        let labels = self.content()?;
        if self.options.data_labels.is_none() && !self.highlighted(point) || parts_shown(&labels) == 0 { return None; }
        let part = if kind.is_polar() || stacked(kind) { let whole = whole(); if whole > 0.0 { self.series[series].values[point].abs() / whole } else { 0.0 } } else { 1.0 };
        // Nothing marks the place of an empty slice, and a very thin one would call itself 0%.
        if kind.is_polar() && (part == 0.0 || part < LEAST_SHARE && labels.show_percent && parts_shown(&labels) == 1) { return None; }
        let small = part < LABEL_SHARE;
        let spot = match labels.position {
            Some(LabelPosition::Center) => Spot::Center, Some(LabelPosition::InsideEnd) => Spot::InsideEnd, Some(LabelPosition::OutsideEnd) => Spot::OutsideEnd,
            _ => match usual_spot(kind, &labels) { Spot::InsideEnd if small => Spot::OutsideEnd, spot => spot },
        };
        if small && (kind == ChartKind::Doughnut || stacked(kind)) { return None; }
        let on_part = matches!(spot, Spot::Center | Spot::InsideEnd) && (kind.is_bar() || kind.is_polar());
        // A bar that steps back is pale whatever its color is, so its label takes the ink of the page.
        let color = if on_part && !kind.is_polar() && self.steps_back(point) { self.ink() }
            else if on_part { self.style.label_colors.as_ref().and_then(|colors| colors.get(if kind.is_polar() { point } else { series })).map_or("@lt1", String::as_str) }
            else if self.steps_back(point) { self.text_color() } else { self.ink() };
        Some(Label { spot, color, bold: self.highlighted(point), plate: self.plate(kind) })
    }

    /// The labels of a line in front of bars can come to lie on a bar, where ink does not read.
    fn plate(&self, kind: ChartKind) -> bool { self.kind == ChartKind::Combo && !kind.is_bar() }

    fn write_text(&self, writer: &mut XmlWriter, color: &str, bold: bool, level: TextBox) {
        writer.start_element("c:txPr");
        // Without a fixed angle Office turns long category names sideways; level text wraps instead.
        let [side, end] = SLICE_INSET.map(|inset| format!("{:.0}", inset * 9525.0));
        let body: &[(&str, &str)] = match level { TextBox::Level => &[("rot", "0"), ("vert", "horz")], TextBox::Slice => &[("lIns", &side), ("tIns", &end), ("rIns", &side), ("bIns", &end)], TextBox::Heading => &[("lIns", "0"), ("tIns", "0"), ("rIns", "0"), ("bIns", "0")], TextBox::Plate => &[("lIns", "28575"), ("tIns", "0"), ("rIns", "28575"), ("bIns", "0")], TextBox::Plain => &[] };
        empty(writer, "a:bodyPr", body); empty(writer, "a:lstStyle", &[]);
        writer.start_element("a:p"); writer.start_element("a:pPr"); writer.start_element("a:defRPr");
        writer.write_attribute("sz", &format!("{:.0}", self.style.text_size * 75.0)); writer.write_attribute("b", if bold { "1" } else { "0" });
        Paint::solid(color).write(writer);
        for (tag, face) in [("a:latin", "+mn-lt"), ("a:ea", "+mn-ea"), ("a:cs", "+mn-cs")] { empty(writer, tag, &[("typeface", face)]); }
        writer.end_element(); writer.end_element(); empty(writer, "a:endParaRPr", &[("lang", "ja-JP")]); writer.end_element();
        writer.end_element();
    }

    /// The frame of the whole chart shows the page through; the text of all its parts follows from here.
    pub fn write_chart_format(&self, writer: &mut XmlWriter) { write_clear(writer); self.write_text(writer, self.text_color(), false, TextBox::Plain); }

    /// The title shows the cell that names the series, so it follows an edit of the data in Office. It stands at the left like the title of a slide
    /// and keeps its room above the plot.
    pub fn write_title(&self, writer: &mut XmlWriter, name: impl FnOnce(&mut XmlWriter)) {
        writer.start_element("c:title");
        writer.start_element("c:tx"); name(writer); writer.end_element();
        writer.start_element("c:layout"); writer.start_element("c:manualLayout");
        for (tag, value) in [("c:xMode", "edge"), ("c:yMode", "edge"), ("c:x", "0"), ("c:y", "0")] { empty(writer, tag, &[("val", value)]); }
        writer.end_element(); writer.end_element();
        empty(writer, "c:overlay", &[("val", "0")]);
        write_clear(writer); self.write_text(writer, self.text_color(), false, TextBox::Heading);
        writer.end_element();
    }

    pub fn write_gridlines(&self, writer: &mut XmlWriter) {
        writer.start_element("c:majorGridlines"); writer.start_element("c:spPr"); write_line(writer, 9525, &Paint::faint(self.ink(), 0.12), false); writer.end_element(); writer.end_element();
    }

    /// The category axis keeps a thin line for the bars to stand on; the value axis has none.
    pub fn write_axis_format(&self, writer: &mut XmlWriter, value_axis: bool) {
        writer.start_element("c:spPr");
        if value_axis { writer.start_element("a:ln"); empty(writer, "a:noFill", &[]); writer.end_element(); } else { write_line(writer, 9525, &Paint::faint(self.ink(), 0.25), false); }
        writer.end_element();
        self.write_text(writer, self.text_color(), false, TextBox::Level);
    }

    /// The shape of a series, its marker and the points that differ from the rest.
    pub fn write_series_format(&self, writer: &mut XmlWriter, kind: ChartKind, series: usize) {
        // Point 0 stands for a series without highlighted categories; with them every point that keeps its color is written below.
        let ordinary = (0..self.categories.len()).find(|point| !self.highlighted(*point)).unwrap_or(0);
        let fill = self.fill(kind, series, ordinary);
        writer.start_element("c:spPr");
        match kind {
            ChartKind::Line | ChartKind::Radar => write_line(writer, 28575, &self.stroke(series), true),
            ChartKind::Scatter => { writer.start_element("a:ln"); writer.write_attribute("w", "28575"); empty(writer, "a:noFill", &[]); writer.end_element(); }
            ChartKind::Area | ChartKind::RadarFilled => { fill.write(writer); write_line(writer, 19050, &Paint::solid(&self.series[series].color), true); }
            _ if kind.is_polar() => { Paint::solid(&self.series[series].color).write(writer); write_line(writer, 19050, &Paint::solid(self.page()), false); }
            _ => { fill.write(writer); if stacked(kind) || kind == ChartKind::Bubble { write_line(writer, 9525, &Paint::solid(self.page()), false); } }
        }
        writer.end_element();
        match kind {
            ChartKind::Line | ChartKind::Scatter | ChartKind::Radar => self.write_marker_shape(writer, self.marker(kind, series, ordinary), &fill),
            _ if kind.is_bar() || kind == ChartKind::Bubble => empty(writer, "c:invertIfNegative", &[("val", "0")]),
            _ => {}
        }
        for point in 0..self.categories.len() {
            let paint = self.fill(kind, series, point);
            if !kind.is_polar() && paint == fill && self.marker(kind, series, point) == self.marker(kind, series, ordinary) { continue; }
            writer.start_element("c:dPt"); empty(writer, "c:idx", &[("val", &point.to_string())]);
            if kind.is_bar() || kind == ChartKind::Bubble { empty(writer, "c:invertIfNegative", &[("val", "0")]); }
            if matches!(kind, ChartKind::Line | ChartKind::Radar) { self.write_marker_shape(writer, self.marker(kind, series, point), &paint); }
            empty(writer, "c:bubble3D", &[("val", "0")]);
            if !matches!(kind, ChartKind::Line | ChartKind::Radar) {
                writer.start_element("c:spPr"); paint.write(writer);
                if kind.is_polar() { write_line(writer, 19050, &Paint::solid(self.page()), false); }
                writer.end_element();
            }
            writer.end_element();
        }
    }

    fn write_marker_shape(&self, writer: &mut XmlWriter, size: Option<f64>, paint: &Paint<'_>) {
        writer.start_element("c:marker");
        empty(writer, "c:symbol", &[("val", if size.is_some() { "circle" } else { "none" })]);
        if let Some(size) = size {
            empty(writer, "c:size", &[("val", &size.to_string())]);
            writer.start_element("c:spPr"); paint.write(writer); write_line(writer, 9525, &Paint::solid(self.page()), false); writer.end_element();
        }
        writer.end_element();
    }

    /// The labels of a chart group: the usual place and color. Points that differ are written with their series.
    pub fn write_group_labels(&self, writer: &mut XmlWriter, kind: ChartKind, axis: ChartAxis) {
        let Some(labels) = &self.options.data_labels else { return; };
        writer.start_element("c:dLbls");
        let spot = match labels.position { Some(LabelPosition::Center) => "ctr", Some(LabelPosition::InsideEnd) => "inEnd", Some(LabelPosition::OutsideEnd) => "outEnd", Some(LabelPosition::BestFit) => "bestFit", None => usual_spot(kind, labels).native() };
        self.write_label_body(writer, labels, self.label_format(axis).as_deref(), (!automatic_label_position(kind)).then_some(spot), &Label { spot: usual_spot(kind, labels), color: self.ink(), bold: false, plate: self.plate(kind) });
        if automatic_label_position(kind) && labels.position == Some(LabelPosition::Center) {
            writer.start_element("c:extLst"); writer.start_element("c:ext"); writer.write_attribute("uri", LABEL_POSITION_NS);
            empty(writer, "ais:position", &[("xmlns:ais", LABEL_POSITION_NS), ("val", "center")]);
            writer.end_element(); writer.end_element();
        }
        writer.end_element();
    }

    /// The labels of one series, for the charts whose points do not all have the same label: slices, stacked parts and highlighted categories.
    pub fn write_series_labels(&self, writer: &mut XmlWriter, kind: ChartKind, series: usize) {
        let Some(labels) = self.content() else { return; };
        if self.style.highlight.is_none() && !kind.is_polar() && !matches!(labels.position, Some(LabelPosition::Center | LabelPosition::InsideEnd)) && !stacked(kind) { return; }
        let all: Vec<_> = (0..self.categories.len()).map(|point| self.label(kind, series, point)).collect();
        // The series carries the label that most of its points share, so that a point added in Office gets it too.
        let common = if self.options.data_labels.is_none() { None } else { all.iter().flatten().max_by_key(|label| all.iter().flatten().filter(|other| other == label).count()).copied() };
        let place = |label: &Label<'_>| (!automatic_label_position(kind)).then_some(label.spot.native());
        let format = self.label_format(self.series[series].axis.unwrap_or_default());
        writer.start_element("c:dLbls");
        for (point, label) in all.iter().enumerate() {
            if *label == common { continue; }
            writer.start_element("c:dLbl"); empty(writer, "c:idx", &[("val", &point.to_string())]);
            match label { Some(label) => self.write_label_body(writer, &labels, format.as_deref(), place(label), label), None => empty(writer, "c:delete", &[("val", "1")]) }
            writer.end_element();
        }
        match common {
            Some(label) => self.write_label_body(writer, &labels, format.as_deref(), place(&label), &label),
            None => self.write_label_body(writer, &DataLabels::default(), format.as_deref(), None, &Label { spot: Spot::Center, color: self.ink(), bold: false, plate: false }),
        }
        writer.end_element();
    }

    fn write_label_body(&self, writer: &mut XmlWriter, labels: &DataLabels, format: Option<&str>, spot: Option<&str>, label: &Label<'_>) {
        if let Some(format) = format { empty(writer, "c:numFmt", &[("formatCode", format), ("sourceLinked", "0")]); }
        if label.plate { writer.start_element("c:spPr"); Paint::solid(self.page()).write(writer); writer.start_element("a:ln"); empty(writer, "a:noFill", &[]); writer.end_element(); writer.end_element(); } else { write_clear(writer); }
        self.write_text(writer, label.color, label.bold, if label.plate { TextBox::Plate } else if self.kind.is_polar() && spot != Some("outEnd") { TextBox::Slice } else { TextBox::Plain });
        if let Some(spot) = spot { empty(writer, "c:dLblPos", &[("val", spot)]); }
        for (name, show) in [("c:showLegendKey", false), ("c:showVal", labels.show_value), ("c:showCatName", labels.show_category_name), ("c:showSerName", labels.show_series_name), ("c:showPercent", labels.show_percent), ("c:showBubbleSize", false)] { empty(writer, name, &[("val", if show { "1" } else { "0" })]); }
        if parts_shown(labels) > 1 { writer.start_element("c:separator"); writer.write_text(" "); writer.end_element(); }
    }

    /// The paint of a trend line: the series color, thin and dashed.
    pub fn write_trend_format(&self, writer: &mut XmlWriter, series: usize) {
        writer.start_element("c:spPr"); writer.start_element("a:ln"); writer.write_attribute("w", "19050"); writer.write_attribute("cap", "rnd");
        Paint::solid(&self.series[series].color).write(writer); empty(writer, "a:prstDash", &[("val", "sysDash")]);
        writer.end_element(); writer.end_element();
    }

    pub fn write_error_format(&self, writer: &mut XmlWriter) { writer.start_element("c:spPr"); write_line(writer, 9525, &Paint::faint(self.ink(), 0.6), false); writer.end_element(); }

    pub fn write_marker_extension(&self, writer: &mut XmlWriter) {
        writer.start_element("c:extLst"); writer.start_element("c:ext"); writer.write_attribute("uri", STYLE_NS);
        writer.start_element("ais:style"); writer.write_attribute("xmlns:ais", STYLE_NS); writer.write_attribute("textSize", &self.style.text_size);
        if let Some(color) = &self.style.text_color { writer.write_attribute("textColor", color); }
        if let Some(shown) = self.style.gridlines { writer.write_attribute("gridlines", if shown { "1" } else { "0" }); }
        if let Some(points) = &self.style.highlight { writer.write_attribute("highlight", &points.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")); }
        if let Some(shown) = self.style.series_title { writer.write_attribute("seriesTitle", if shown { "1" } else { "0" }); }
        if let Some(colors) = &self.style.label_colors { writer.write_attribute("labelColors", &colors.join(" ")); }
        if self.options.legend.is_none() { writer.write_attribute("legend", "auto"); }
        writer.end_element(); writer.end_element(); writer.end_element();
    }
}

/// Level text wraps instead of turning, text in a slice keeps away from its edge, a plate is hardly larger than its text, and the heading starts
/// where the frame does.
#[derive(Clone, Copy)]
enum TextBox { Plain, Level, Slice, Plate, Heading }

pub(crate) fn parts_shown(labels: &DataLabels) -> usize { [labels.show_value, labels.show_category_name, labels.show_series_name, labels.show_percent].into_iter().filter(|show| *show).count() }

fn write_line(writer: &mut XmlWriter, width: u32, paint: &Paint<'_>, round: bool) {
    writer.start_element("a:ln"); writer.write_attribute("w", &width); if round { writer.write_attribute("cap", "rnd"); }
    paint.write(writer); if round { empty(writer, "a:round", &[]); }
    writer.end_element();
}

pub(crate) fn write_clear(writer: &mut XmlWriter) {
    writer.start_element("c:spPr"); empty(writer, "a:noFill", &[]); writer.start_element("a:ln"); empty(writer, "a:noFill", &[]); writer.end_element(); writer.end_element();
}

thread_local! { static LOST: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }

/// Has `watch` say something about the chart that is being read.
pub(crate) fn tell(message: String) { LOST.with_borrow_mut(|messages| messages.push(message)); }

/// Runs the reader of a part and says what the styled charts in it have lost, because another application had changed them since they were saved, and what the
/// charts of other applications show that the drawing does not.
pub(crate) fn watch<T>(read: impl FnOnce() -> T) -> (T, Vec<String>) { LOST.take(); let read = read(); (read, LOST.take()) }

/// Whether a chart with a look is read as one: the versions before knew no look and read such a chart as any other.
fn looked_at() -> bool {
    crate::reading::touch();
    !crate::rich_text::earlier()
}

/// The style that a chart part carries, and whether its legend is the look's own choice. The part may have gone through another application, and a
/// chart is worth more than its style: what cannot be read counts as not set.
pub(crate) fn read(root: Node<'_, '_>, read_color: fn(Node<'_, '_>, &str) -> String) -> Option<(ChartStyle, bool)> {
    let marker = child(root, C, "extLst").and_then(|list| list.children().find(|entry| entry.has_tag_name((C, "ext")) && entry.attribute("uri") == Some(STYLE_NS))).and_then(|entry| child(entry, STYLE_NS, "style")).filter(|_| looked_at())?;
    let flag = |name: &str| match marker.attribute(name) { Some("0") => Some(false), Some("1") => Some(true), _ => None };
    let number = |value: &str| value.parse::<f64>().ok().filter(|value| value.is_finite());
    let known = |color: &str| valid_color(color).is_ok().then(|| color.to_owned());
    // The size and the color of the chart's text are what Office shows; the marker only keeps the exact value of the size and the way the color was
    // given.
    let text = child(root, C, "txPr").and_then(|node| node.descendants().find(|node| node.has_tag_name((crate::native::A, "defRPr"))));
    let size = text.and_then(|node| node.attribute("sz")).and_then(number).map(|size| size / 75.0);
    let written = marker.attribute("textSize").and_then(number).filter(|written| size.is_none_or(|size| (size - written).abs() <= 0.02));
    let color = marker.attribute("textColor").and_then(known);
    let ink = text.map(|node| read_color(node, INKS[0])).filter(|ink| !ink.eq_ignore_ascii_case(color.as_deref().unwrap_or(INKS[0])));
    let style = ChartStyle {
        text_size: written.or(size).unwrap_or(16.0).clamp(8.0, 40.0),
        text_color: ink.or(color).filter(|color| color != INKS[0] || marker.attribute("textColor") == Some(INKS[0])),
        gridlines: flag("gridlines"),
        highlight: marker.attribute("highlight").map(|value| value.split_whitespace().filter_map(|index| index.parse().ok()).collect()),
        series_title: flag("seriesTitle"),
        label_colors: marker.attribute("labelColors").and_then(|value| value.split_whitespace().map(known).collect::<Option<Vec<_>>>()).filter(|colors| (1..=32).contains(&colors.len())),
        fall_color: None,
    };
    Some((style, marker.attribute("legend") == Some("auto")))
}

/// Gives a reopened styled chart its labels, which every group of it (`groups`) carries, without what the look fills in anyway, so that they equal
/// those it was saved with. If another application has changed the chart since, what the look had chosen for the chart as it was and does not fit it
/// any more goes.
pub(crate) fn settle(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &mut ChartOptions, mut groups: Vec<(ChartAxis, Option<DataLabels>)>) -> Result<()> {
    let Some(style) = options.style.as_mut() else { return Ok(()); };
    if let Some(lost) = fit(kind, categories.len(), series.len(), style) { tell(format!("{lost}. The file stays as it is until the chart is edited")); }
    for (_, labels) in &mut groups { if let Some(labels) = labels {
        if labels.position.is_some_and(|position| !takes_label_position(kind, position)) { labels.position = None; }
        labels.show_percent &= kind.is_polar();
    } }
    let written: Vec<_> = groups.iter_mut().map(|(_, labels)| labels.as_mut().and_then(|labels| labels.number_format.take())).collect();
    if groups.windows(2).any(|pair| pair[0].1 != pair[1].1) { return Err(Error::Unsupported("different labels across combo groups".into())); }
    options.data_labels = groups.first().and_then(|(_, labels)| labels.clone());
    let own = |look: Look<'_>| groups.iter().zip(&written).all(|((axis, _), written)| written.is_none() || *written == look.label_format(*axis));
    // The formats of two axes differ only if the look has chosen them, for these values or for those that the chart had.
    if !Look::of(kind, categories, series, options).is_some_and(own) && written.windows(2).all(|pair| pair[0] == pair[1]) {
        if let Some((labels, format)) = options.data_labels.as_mut().zip(written.into_iter().next()) { labels.number_format = format; }
    }
    Ok(())
}

/// The marker names what the author chose, and the look adds the rest. If another application has taken away a legend, a title or the lines of a
/// reopened chart, or added them, the file decides instead: these are choices of a person too.
pub(crate) fn settle_frame(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &mut ChartOptions, chart: Node<'_, '_>) -> Result<()> {
    let there = read_legend(chart)?.unwrap_or(LegendPosition::Bottom);
    if options.legend.is_none() && Look::of(kind, categories, series, options).is_some_and(|look| look.legend() != there) { options.legend = Some(there); }
    let Some((title, lines)) = Look::of(kind, categories, series, options).map(|look| (look.title().is_some(), look.gridlines())) else { return Ok(()); };
    let titled = child(chart, C, "title").is_some();
    let ruled = child(chart, C, "plotArea").is_some_and(|plot| plot.children().any(|axis| child(axis, C, "majorGridlines").is_some()));
    if let Some(style) = options.style.as_mut() {
        if series.len() == 1 && title != titled { style.series_title = Some(titled); }
        if !kind.is_polar() && lines != ruled { style.gridlines = Some(ruled); }
    }
    Ok(())
}

pub(crate) fn validate(kind: ChartKind, categories: usize, series: &[ChartSeries], style: &ChartStyle) -> Result<()> {
    let refuse = |message: String| Err(Error::Invalid(message));
    if kind.is_extended() && style.series_title.is_some() { return refuse("chart style.series_title is not available for waterfall, funnel, histogram, box_whisker, treemap and sunburst charts; leave it out".into()); }
    if !(8.0..=40.0).contains(&style.text_size) { return refuse("chart style.text_size must be 8 to 40 pixels".into()); }
    for color in style.text_color.iter().chain(&style.fall_color).chain(style.label_colors.iter().flatten()) { valid_color(color)?; }
    if style.label_colors.as_ref().is_some_and(|colors| colors.is_empty() || colors.len() > 32) { return refuse("chart style.label_colors takes 1 to 32 colors".into()); }
    let Some(points) = &style.highlight else { return Ok(()); };
    // The way out is the same for a new chart and for an edit of one: an empty list.
    if !takes_highlight(kind, series.len()) { return refuse("chart style.highlight needs one series of columns, bars, a line, a pie or a doughnut; leave it out for this chart, and give highlight: [] in update_chart to take an earlier one away".into()); }
    if points.is_empty() { return refuse("chart style.highlight needs at least one category; leave it out to highlight none".into()); }
    if let Some(index) = points.iter().find(|index| **index as usize >= categories) { return refuse(format!("chart style.highlight names category {index}, but the chart has {categories} (counted from 0); name other categories, or give highlight: [] in update_chart to highlight none")); }
    if points.iter().enumerate().any(|(at, index)| points[..at].contains(index)) { return refuse("chart style.highlight names a category twice".into()); }
    Ok(())
}

fn takes_highlight(kind: ChartKind, series: usize) -> bool { series == 1 && (matches!(kind, ChartKind::Column | ChartKind::Bar | ChartKind::Line | ChartKind::Column3d | ChartKind::Bar3d) || kind.is_polar()) }

/// Takes the categories out of a highlight that the chart does not have, or all of them if such a chart has no highlight, and gives back which went.
fn trim(kind: ChartKind, categories: usize, series: usize, style: &mut ChartStyle) -> Vec<u32> {
    let mut kept: Vec<u32> = Vec::new(); let points = style.highlight.take().unwrap_or_default();
    if takes_highlight(kind, series) { for point in &points { if (*point as usize) < categories && !kept.contains(point) { kept.push(*point); } } }
    let lost = points.into_iter().filter(|point| !kept.contains(point)).collect();
    style.highlight = (!kept.is_empty()).then_some(kept);
    lost
}

/// Takes out of a look what the chart has no use for, after a change of its kind or its data or when the look comes from another chart. If that costs
/// it a highlighted category, the text says so.
pub(crate) fn fit(kind: ChartKind, categories: usize, series: usize, style: &mut ChartStyle) -> Option<String> {
    if kind.is_extended() { (style.series_title, style.label_colors) = (None, None); }
    let lost = trim(kind, categories, series, style);
    if lost.is_empty() { return None; }
    let names = lost.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
    Some(if !takes_highlight(kind, series) { format!("The highlight of category {names} (counted from 0) is gone: only one series of columns, bars, a line, a pie or a doughnut can have one") }
        else { format!("The highlight of category {names} (counted from 0) is gone: the chart has {categories} categories now{}", if style.highlight.is_some() { ", and the others keep theirs" } else { "" }) })
}

fn ink_beside(text: &str) -> &str { match text { "@dk1" | "@dk2" => "@dk1", "@lt1" | "@lt2" => "@lt1", other => other } }

/// What a deck offers for a new chart, and who makes the chart.
pub(crate) struct Setting<'a> {
    pub theme: &'a Theme,
    /// What the chart lies on, as a theme slot or six digits.
    pub background: &'a str,
    /// The size of captions and labels in this deck.
    pub caption: f64,
    /// The smallest text that the reading context of the deck allows.
    pub floor: f64,
    /// The product made the chart, so it may put labels on the marks in place of the value axis.
    pub direct: bool,
}

impl<'a> Setting<'a> {
    pub fn new(theme: &'a Theme, background: &'a str, caption: f64) -> Self { Self { theme, background, caption, floor: 0.0, direct: false } }
    pub fn direct(self) -> Self { Self { direct: true, ..self } }
}

/// The text size of a chart: the deck's caption size, smaller only where the frame is small, and never below 11 pixels.
pub(crate) fn text_size(caption: f64, size: [f64; 2], floor: f64) -> f64 { caption.min(size[1] / 14.0).min(size[0] / 28.0).max(11.0).max(floor).floor().clamp(8.0, 40.0) }

/// The text size of a chart beside other text of a slide: that of the captions, also in a small frame, as long as the names of the categories and the
/// values have room beside one another in it. Where they have none, it is the size that the frame suggests.
pub(crate) fn text_size_beside(kind: ChartKind, categories: &[String], series: &[ChartSeries], caption: f64, [width, height]: [f64; 2]) -> f64 {
    let usual = text_size(caption, [width, height], 0.0);
    if categories.is_empty() || kind.is_polar() || kind.is_xy() || kind.is_extended() { return usual; }
    let widest = |names: &mut dyn Iterator<Item = f64>| names.fold(0.0, f64::max);
    let name = widest(&mut categories.iter().flat_map(|name| name.split('\n')).map(ems));
    let value = widest(&mut series.iter().flat_map(|entry| &entry.values).map(|value| ems(&value.to_string())));
    let count = categories.len() as f64;
    let room = |size: f64| height >= size * 11.0 && if kind.is_horizontal() { (height - size * 3.5) / count >= size * 1.5 && name * size <= width * 0.35 } else { name.max(value) * size <= (width - (value + 1.0) * size) / count * 0.9 };
    let mut size = caption.floor();
    while size > usual && !room(size) { size -= 1.0; }
    size.max(usual)
}

/// The frame of a pie or ring that the product places: as wide as the ring with its legend, in the middle of the room for it. In a wider frame Office
/// puts the legend at the far edge, away from the ring.
pub(crate) fn frame(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions, [x, y, width, height]: [f64; 4]) -> [f64; 4] {
    let Some(look) = Look::of(kind, categories, series, options).filter(|look| kind.is_polar() && matches!(look.legend(), LegendPosition::Left | LegendPosition::Right)) else { return [x, y, width, height]; };
    let size = look.style.text_size;
    let names = categories.iter().map(|name| ems(name) * size).fold(0.0, f64::max).min(width * 0.42);
    let wide = height - if look.title().is_some() { size * 2.0 } else { 0.0 } + names + size * 4.5;
    if wide > width * 0.9 { [x, y, width, height] } else { [x + (width - wide) / 2.0, y, wide, height] }
}

/// The width of a name in heights of its text. A frame needs no exact widths: wide characters are as wide as the text is high, others little more
/// than half of it.
fn ems(name: &str) -> f64 { name.chars().map(|character| if u32::from(character) >= 0x2E80 { 1.0 } else { 0.56 }).sum() }

/// Whether the names of a pie or ring have room below each other beside it, on one line each or on two.
fn listed(look: &Look<'_>, [width, height]: [f64; 2]) -> bool {
    let size = look.style.text_size;
    let beside = width * 0.42 - size * 1.1;
    let lines: f64 = look.categories.iter().map(|name| if ems(name) * size > beside { 2.0 } else { 1.0 }).sum();
    let above = if look.title().is_some() { size * 1.6 } else { 0.0 };
    crate::rich_text::open_line(lines * size) + (look.categories.len() as f64 - 1.0) * size * 0.4 <= height - above - size * 0.6
}

/// Gives every series without a color the next accent that does not look like the color of another series of the chart.
pub(crate) fn fill_colors(series: &mut [ChartSeries], theme: &Theme) {
    let looks = |color: &str| channels(&crate::design::resolve_color(color, Some(theme)));
    let mut taken: Vec<_> = series.iter().filter(|entry| !entry.color.is_empty()).map(|entry| looks(&entry.color)).collect();
    // Some palettes hold two accents that nobody can tell apart in a legend.
    let apart = |one: [f64; 3], other: [f64; 3]| (0..3).any(|channel| (one[channel] - other[channel]).abs() > 0.06);
    for index in 0..series.len() {
        if !series[index].color.is_empty() { continue; }
        let free = ACCENTS.into_iter().find(|accent| taken.iter().all(|other| apart(looks(accent), *other)));
        let accent = free.or_else(|| ACCENTS.into_iter().find(|accent| !series.iter().any(|entry| entry.color == *accent))).unwrap_or(ACCENTS[index % 6]);
        taken.push(looks(accent)); series[index].color = accent.into();
    }
}

/// `fill_colors` for the charts of raw data: a deck, a transaction or a preview may leave a color out like any typed route. Their look stays as given.
fn color_elements(elements: &mut [Element], theme: &Theme) {
    for element in elements {
        match element { Element::Chart { series, .. } => fill_colors(series, theme), Element::Group { children, .. } => color_elements(children, theme), _ => {} }
    }
}

pub(crate) fn color_deck(deck: &mut Deck) {
    let bare = |element: &&Element| matches!(element, Element::Chart { series, .. } if series.iter().any(|entry| entry.color.is_empty()));
    for index in 0..deck.slides.len() {
        if !crate::model::element_list(&deck.slides[index].elements).iter().any(bare) { continue; }
        let theme = crate::design::slide_theme(&deck.slides[index], deck.design.as_ref()).cloned().unwrap_or_default();
        color_elements(&mut deck.slides[index].elements, &theme);
    }
}

fn has_look(chart: &Element) -> bool { matches!(chart, Element::Chart { options, .. } if options.style.is_some()) }
fn styled(elements: &[Element]) -> bool { crate::model::element_list(elements).into_iter().any(has_look) }

/// Completes the charts of a deck that comes as raw data and becomes a new document or file: missing colors, and the inks of the labels on filled
/// parts, which depend on the theme and the page.
pub(crate) fn complete_deck(deck: &mut Deck) {
    color_deck(deck);
    say_orders(deck);
    for index in 0..deck.slides.len() {
        if !styled(&deck.slides[index].elements) { continue; }
        let page = Page::of(deck, &deck.slides[index]);
        page.each(&[], &mut deck.slides[index].elements, None, [1.0, 1.0], &|_, kind, categories, series, options, _, setting| fill_label_colors(kind, categories, series, options, setting.theme, setting.background));
    }
}

/// Completes a chart that comes as raw data for its preview. Nobody says what it lies on: without inks of its own it gets those for a light page.
pub(crate) fn complete_element(element: &mut Element, theme: &Theme) {
    color_elements(std::slice::from_mut(element), theme);
    let Element::Chart { kind, categories, series, options, .. } = element else { return; };
    if options.style.as_ref().is_some_and(|style| style.label_colors.is_none()) { fill_label_colors(*kind, categories, series, options, theme, "@lt1"); }
}

/// The accent for what falls beside `@accent1` for what rises: apart from it in hue and in lightness, so that readers who do not see the hue still
/// tell the two apart, and warm where the theme has such an accent. A theme with one hue has the secondary text or another shade for it, if that is no
/// color of a rise or of a total. In a theme with one color what falls has a color that is not of the theme. No choice is as light or as dark as the
/// ground that the chart lies on.
pub(crate) fn counterpart(theme: &Theme, ground: &str) -> &'static str {
    let light = |color: &str| lightness(color, theme);
    let hue = |color: &str| {
        let [red, green, blue] = channels(&crate::design::resolve_color(color, Some(theme)));
        let (high, spread) = (red.max(green).max(blue), red.max(green).max(blue) - red.min(green).min(blue));
        let sector = if high == red { (green - blue) / spread } else if high == green { 2.0 + (blue - red) / spread } else { 4.0 + (red - green) / spread };
        (spread >= 0.15).then(|| (sector * 60.0).rem_euclid(360.0))
    };
    let rise = hue(ACCENTS[0]);
    let far = |one: f64, other: f64| { let turn = (one - other).abs(); turn.min(360.0 - turn) >= 50.0 };
    let apart = |accent: &str| rise.zip(hue(accent)).is_some_and(|(rise, hue)| far(rise, hue));
    let other = |accent: &str| (light(accent) - light(ACCENTS[0])).abs() >= 8.0;
    let warm = |accent: &str| hue(accent).is_some_and(|hue| !(65.0..330.0).contains(&hue));
    let steps = |one: &str, two: &str| (light(one) - light(two)).abs() >= 15.0;
    let differ = |one: &str, two: &str| steps(one, two) || match (hue(one), hue(two)) { (Some(one), Some(two)) => far(one, two), (one, two) => one != two };
    // One that is lighter or darker than the ground comes before one that only has another hue.
    let pick = |seen: &dyn Fn(&str) -> bool| {
        let first = |wanted: &dyn Fn(&str) -> bool| ACCENTS[1..].iter().copied().find(|accent| apart(accent) && seen(accent) && wanted(accent));
        first(&|accent| warm(accent) && other(accent)).or_else(|| first(&other)).or_else(|| first(&warm)).or_else(|| first(&|_| true))
    };
    let total = ink_beside(quiet(theme, ground).unwrap_or(INKS[0]));
    let told = |color: &&str| steps(color, ground) && [ACCENTS[0], total].iter().all(|beside| differ(color, beside));
    let shades = if rise.is_some() { ["@dk2", ACCENTS[1]] } else { [ACCENTS[1], "@dk2"] };
    let others = if rise.is_some_and(|rise| !far(rise, 6.0)) { ["2B6CB0", "9CC3EE"] } else { ["C0392B", "F0A79E"] };
    pick(&|accent| steps(accent, ground)).or_else(|| pick(&|accent| differ(accent, ground)))
        .or_else(|| shades.into_iter().chain(ACCENTS[2..].iter().copied()).chain(others).find(told)).unwrap_or(others[0])
}

/// How light a color looks: 100 for white, and below 0 for black.
pub(crate) fn lightness(color: &str, theme: &Theme) -> f64 { 116.0 * (contrast(color, "000000", theme) * 0.05 - 0.05).max(0.0).cbrt() - 16.0 }

fn contrast(color: &str, background: &str, theme: &Theme) -> f64 { crate::review::contrast_ratio(&crate::design::resolve_color(color, Some(theme)), background).unwrap_or(0.0) }

/// Chooses the colors of the labels that sit on filled parts: the light or the dark ink of the theme, whichever reads better on the part. Called
/// wherever the data, the labels or the theme of a styled chart change, and so the place where the falls of a waterfall get a color if they have none.
pub(crate) fn fill_label_colors(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &mut ChartOptions, theme: &Theme, background: &str) {
    // This runs before the validation, which refuses incomplete data with a message.
    if series.is_empty() || !kind.is_extended() && (categories.is_empty() || series.iter().any(|entry| entry.values.len() != categories.len())) { return; }
    let background = crate::design::resolve_color(background, Some(theme));
    let colors = Look::of(kind, categories, series, options).and_then(|look| {
        if kind.is_extended() { return look.ink_on_parts(theme, &background).map(|ink| vec![ink]); }
        let labels = look.content()?;
        let on_parts = kind.is_polar() || kind.is_bar() && (stacked(kind) || matches!(labels.position, Some(LabelPosition::Center | LabelPosition::InsideEnd)));
        if !on_parts { return None; }
        let ink = |paint: Paint<'_>| { let part = paint.over(theme, &background); let (light, dark) = (contrast("@lt1", &part, theme), contrast("@dk1", &part, theme)); if light >= 4.5 || light >= dark { "@lt1" } else { "@dk1" }.to_owned() };
        Some(if kind.is_polar() { (0..categories.len()).map(|point| ink(look.fill(kind, 0, point))).collect() } else { (0..series.len()).map(|index| ink(look.fill(kind, index, (0..categories.len()).find(|point| !look.steps_back(*point)).unwrap_or(0)))).collect() })
    });
    let falls = Look::of(kind, categories, series, options).is_some_and(|look| look.falls());
    if let Some(style) = options.style.as_mut() {
        style.label_colors = colors;
        style.fall_color = if falls { style.fall_color.take().or_else(|| Some(counterpart(theme, &background).to_owned())) } else { None };
    }
}

/// The format of percentages that a stacked chart already holds as its values, when every category adds up to 100 or to 1.
fn whole_format(categories: usize, series: &[ChartSeries]) -> Option<&'static str> {
    let adds_up = |whole: f64| (0..categories).all(|index| (series.iter().map(|entry| entry.values.get(index).copied().unwrap_or(f64::NAN)).sum::<f64>() - whole).abs() <= whole * 0.006);
    let decimals = series.iter().flat_map(|entry| &entry.values).any(|value| (value - value.round()).abs() > 1e-9);
    if adds_up(100.0) { Some(if decimals { "0.0\"%\"" } else { "0\"%\"" }) } else if adds_up(1.0) { Some("0%") } else { None }
}

/// Fills what the author of a new chart left open: a color for every series and the look.
pub(crate) fn dress(kind: ChartKind, categories: &[String], series: &mut [ChartSeries], options: &mut ChartOptions, size: [f64; 2], setting: &Setting<'_>) {
    fill_colors(series, setting.theme);
    // Incomplete data is refused by the validation that follows every one of these calls.
    if categories.is_empty() && !kind.is_extended() || series.is_empty() { return; }
    complete(options.style.get_or_insert_with(Default::default), size, setting);
    if kind.is_extended() { return fill_label_colors(kind, categories, series, options, setting.theme, setting.background); }
    // A list of bars is read from the top, but Office starts at the bottom. Who wants that says so.
    from_the_top(kind, options);
    say_order(kind, options);
    choose(kind, categories, series, options, size, setting.direct, false);
    fill_label_colors(kind, categories, series, options, setting.theme, setting.background);
}

/// Turns the axis of horizontal bars, so that the first one stands at the top, unless the author has said which way it runs.
pub(crate) fn from_the_top(kind: ChartKind, options: &mut ChartOptions) {
    let turned = &mut options.category_axis.reverse;
    if kind.is_horizontal() && turned.told().is_none() { *turned = true.into(); }
}

/// Lets a finished chart say in which order its horizontal bars stand, also where they begin at the bottom. The look would turn them in a chart that is made from an
/// answer that leaves this out. Other axes that are not turned say nothing.
pub(crate) fn say_order(kind: ChartKind, options: &mut ChartOptions) {
    for axis in [&mut options.primary_axis, &mut options.secondary_axis, &mut options.category_axis] { if !axis.reverse.is_on() { axis.reverse = Default::default(); } }
    let turned = &mut options.category_axis.reverse;
    if kind.is_horizontal() && !turned.is_on() { *turned = false.into(); }
}

/// `say_order` for all the charts of a deck. It changes no hash (`canonical`), so that it also holds for a document of an earlier version.
pub(crate) fn say_orders(deck: &mut Deck) {
    fn visit(elements: &mut [Element]) {
        for element in elements {
            match element {
                Element::Chart { kind, options, .. } => say_order(*kind, options),
                Element::Group { children, .. } => visit(children),
                _ => {}
            }
        }
    }
    let templates = deck.design.iter_mut().flat_map(|design| design.masters.iter_mut().map(|master| &mut master.elements).chain(design.layouts.iter_mut().map(|layout| &mut layout.elements)));
    for elements in deck.slides.iter_mut().map(|slide| &mut slide.elements).chain(templates) { visit(elements); }
}

/// The deck of a document that somebody gives back. One of an earlier version says nothing where its bars begin at the bottom.
pub(crate) fn finished<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Deck, D::Error> {
    let mut deck = <Deck as serde::Deserialize>::deserialize(deserializer)?;
    say_orders(&mut deck);
    Ok(deck)
}

/// The labels that can take the place of the value axis: values on the bars of one series, shares on the parts of a whole.
fn direct_labels(kind: ChartKind, categories: &[String], series: &[ChartSeries]) -> Option<DataLabels> {
    let plain = series.iter().all(|entry| entry.trendline.is_none() && entry.error_bars.is_none());
    if matches!(kind, ChartKind::Column | ChartKind::Bar) && series.len() == 1 && plain { Some(DataLabels { show_value: true, ..Default::default() }) }
    else if kind.is_polar() { Some(DataLabels { show_percent: true, ..Default::default() }) }
    else if kind.is_percent() { whole_format(categories.len(), series).map(|format| DataLabels { show_value: true, number_format: Some(format.into()), ..Default::default() }) }
    else { None }
}

/// `direct_labels` for a chart of this size, `None` where they have no room: beside many bars, over columns that stand closer than their numbers are
/// wide, on many parts, or on the bars of a stack that are narrower than the numbers. Then the value axis says how large the marks are.
fn direct_labels_in(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions, size: [f64; 2]) -> Option<DataLabels> {
    let labels = direct_labels(kind, categories, series)?;
    let look = Look::of(kind, categories, series, options);
    let room = if kind.is_polar() { categories.len() <= DIRECT_SLICES }
        else if kind.is_percent() { look.is_none_or(|look| on_bars(&look, &labels, size)) }
        else { categories.len() <= DIRECT_BARS && look.is_none_or(|look| over_columns(&look, size[0])) };
    room.then_some(labels)
}

/// Whether the numbers over the columns of one series have room beside one another. One that is wider than the way from a column to the next runs into
/// the number or the column beside it: the preview leaves one of the two numbers out, and Office writes them over each other. Beside horizontal bars
/// the numbers stand below one another.
fn over_columns(look: &Look<'_>, width: f64) -> bool {
    if look.kind.is_horizontal() { return true; }
    let (size, format) = (look.style.text_size, look.label_format(ChartAxis::Primary));
    // A comma or a point is half as wide as a digit.
    let wide = |text: &str| ems(text) - 0.28 * text.matches([',', '.']).count() as f64;
    let widest = look.series.iter().flat_map(|entry| &entry.values).map(|value| wide(&numbers::shown(*value, format.as_deref()).0)).fold(0.0, f64::max);
    (widest + 0.2) * size <= (width - size * 0.6) / look.categories.len() as f64
}

/// Whether the numbers of a stack have room on its bars. The preview leaves out one that is wider or higher than its bar, and Office writes it over
/// the edges.
fn on_bars(look: &Look<'_>, labels: &DataLabels, [width, height]: [f64; 2]) -> bool {
    let size = look.style.text_size;
    let bar = |length: f64| length / look.categories.len() as f64 / (1.0 + look.gap(1) / 100.0);
    // The legend stands above the bars.
    if look.kind.is_horizontal() { return size * 0.95 <= bar(height - size * 2.4); }
    let widest = look.series.iter().flat_map(|entry| &entry.values).map(|value| {
        let text = numbers::shown(*value, labels.number_format.as_deref()).0;
        // The sign of a percentage is nearly as wide as the text is high.
        ems(&text) + if text.ends_with('%') { 0.34 } else { 0.0 }
    }).fold(0.0, f64::max);
    (widest - 0.3) * size <= bar(width - size * 0.6)
}

/// Whether the names of a pie or ring go below it. Beside a narrow ring they would take the width that the ring needs, and beside a low one many of
/// them have no room. Without its names nobody knows what a part stands for. Labels that carry the names leave a legend nothing to say. Where the names
/// stand `beside` the ring already, its frame may be narrow because it was made for them.
fn names_below(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions, size: [f64; 2], beside: bool) -> bool {
    let named = options.data_labels.as_ref().is_some_and(|labels| labels.show_category_name);
    kind.is_polar() && !named && (!beside && size[0] < size[1] * 1.25 || Look::of(kind, categories, series, options).is_some_and(|look| !listed(&look, size)))
}

/// Sets what depends on the kind and the data, where the author says nothing: direct labels if the product makes the chart, and the legend of a ring.
fn choose(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &mut ChartOptions, size: [f64; 2], direct: bool, beside: bool) {
    if direct && options.data_labels.is_none() && options.primary_axis.is_default() {
        options.data_labels = direct_labels_in(kind, categories, series, options, size);
        if options.data_labels.is_some() && !kind.is_polar() { options.primary_axis.label_position = Some(AxisLabelPosition::Hidden); }
    }
    if options.legend.is_none() && names_below(kind, categories, series, options, size, beside) { options.legend = Some(LegendPosition::Bottom); }
}

/// Whether a chart has the labels that the look chooses for it, and a value axis that is hidden for them. `follow` takes back both.
pub(crate) fn own_labels(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions) -> bool {
    let hidden = AxisOptions { label_position: Some(AxisLabelPosition::Hidden), ..Default::default() };
    let labels = direct_labels(kind, categories, series);
    labels.is_some() && options.data_labels == labels && (kind.is_polar() || options.primary_axis == hidden)
}

/// What the look has chosen by itself in a chart, taken before an edit. A setting that differs from the look's own choice is the author's. `told` is no
/// such choice: it says that the labels tell the values and the value axis is hidden, whoever arranged it.
pub(crate) struct Chosen { kind: ChartKind, labels: Option<DataLabels>, direct: bool, ordered: bool, below: bool, told: bool, size: [f64; 2], beside: bool, usual: Usual }

/// What the look chooses for a chart where the author says nothing: its direct labels, and whether the names of a ring go below it.
type Usual = (Option<DataLabels>, bool);

fn usual(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions, size: [f64; 2], beside: bool) -> Usual {
    (direct_labels_in(kind, categories, series, options, size), names_below(kind, categories, series, options, size, beside))
}

impl Chosen {
    pub fn of(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions, size: [f64; 2]) -> Self {
        let labels = direct_labels(kind, categories, series);
        let direct = own_labels(kind, categories, series, options);
        let told = options.style.is_some() && options.primary_axis.label_position == Some(AxisLabelPosition::Hidden) && shows_values(options);
        let (below, beside) = (kind.is_polar() && options.legend == Some(LegendPosition::Bottom), kind.is_polar() && options.legend.is_none());
        Self { kind, labels, direct, ordered: options.category_axis.reverse.is_on() == kind.is_horizontal(), below, told, size, beside, usual: usual(kind, categories, series, options, size, beside) }
    }
}

fn shows_values(options: &ChartOptions) -> bool { options.data_labels.as_ref().is_some_and(|labels| labels.show_value) }

/// Brings back the value axis of a chart after an edit that takes away the labels which told the values in its place. Without both nothing would say
/// how large the marks are. Who wants neither says so in an edit that hides the axis itself, or takes the labels from a chart that shows its axis.
pub(crate) fn reveal(before: &Chosen, options: &mut ChartOptions) {
    if before.told && !shows_values(options) && options.primary_axis.label_position == Some(AxisLabelPosition::Hidden) { options.primary_axis.label_position = None; }
}

thread_local! { static ASKED: RefCell<BTreeMap<(String, String), bool>> = const { RefCell::new(BTreeMap::new()) }; }

/// The charts that the operations of a request name, each with its slide and with whether the request hides its value axis, for as long as the request
/// runs. The deck that the request leaves behind does not show what somebody has asked for.
pub(crate) struct Asked;

impl Asked {
    pub fn note(charts: impl Iterator<Item = ((String, String), bool)>) -> Self {
        let mut named = BTreeMap::new(); for (chart, hides) in charts { *named.entry(chart).or_insert(false) |= hides; }
        ASKED.set(named); Self
    }
    /// Whether the request hides the value axis of a chart, `None` for a chart that it does not name.
    fn of(slide: &str, chart: &str) -> Option<bool> { ASKED.with_borrow(|charts| charts.get(&(slide.to_owned(), chart.to_owned())).copied()) }
}

impl Drop for Asked { fn drop(&mut self) { ASKED.take(); } }

/// Lets the look choose again after an edit of what its choices hang on: the kind of the chart, whether its values are shares of a whole, and how many
/// categories it has. Without this a labelled column chart could not become a pie, a stack could call its values percentages that are none, and thirty
/// bars would write their numbers over each other. Settings of the author stay, except those that `chart_kind::Former::turn` has taken before.
pub(crate) fn follow(before: &Chosen, kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &mut ChartOptions, size: [f64; 2]) {
    let turned = before.kind != kind;
    if options.style.is_none() || kind.is_extended() || categories.is_empty() || series.is_empty() { return; }
    let beside = before.beside && before.size == size;
    if !turned && before.labels == direct_labels(kind, categories, series) && before.usual == usual(kind, categories, series, options, size, beside) { return; }
    let direct = before.direct && options.data_labels == before.labels;
    if direct { options.data_labels = None; if !before.kind.is_polar() { options.primary_axis.label_position = None; } }
    if turned {
        turn(before, kind, options);
        if before.below && !kind.is_polar() && options.legend == Some(LegendPosition::Bottom) { options.legend = None; }
    }
    choose(kind, categories, series, options, size, direct, beside);
}

/// Bars are read from the top, so the look reverses their axis. Columns that kept this after a change of kind would show their categories backwards.
fn turn(before: &Chosen, kind: ChartKind, options: &mut ChartOptions) {
    if before.ordered && options.category_axis.reverse.is_on() == before.kind.is_horizontal() { options.category_axis.reverse = kind.is_horizontal().into(); }
}

/// A raw edit of the document keeps what it says. The look chooses again only where its own settings would make the chart invalid or its labels false.
fn repair(before: &Chosen, kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &mut ChartOptions, size: [f64; 2]) {
    let unfit = if before.kind == kind { kind.is_percent() } else { crate::model::chart_format::validate(kind, categories, series, options).is_err() };
    if unfit { follow(before, kind, categories, series, options, size); }
}

/// The text color that the look chooses on a ground: the first of the theme's inks that reads well there, `None` for the usual one.
fn quiet(theme: &Theme, ground: &str) -> Option<&'static str> {
    let ground = crate::design::resolve_color(ground, Some(theme));
    INKS.into_iter().find(|ink| contrast(ink, &ground, theme) >= 4.5).filter(|ink| *ink != INKS[0])
}

/// Whether a text color can be the look's own choice. It changes with the page, so it is not part of what somebody made of a chart.
pub(crate) fn own_ink(color: &str) -> bool { INKS.contains(&color) }

/// The size and the text color of a style that leaves them open.
fn complete(style: &mut ChartStyle, size: [f64; 2], setting: &Setting<'_>) {
    if style.text_size == 0.0 { style.text_size = text_size(setting.caption, size, setting.floor); }
    if style.highlight.as_ref().is_some_and(Vec::is_empty) { style.highlight = None; }
    if style.text_color.is_none() { style.text_color = quiet(setting.theme, setting.background).map(str::to_owned); }
}

/// Lays the fields that an edit gives over the style a chart has. An empty list of highlighted categories takes the highlight away.
pub(crate) fn merge(current: &mut Option<ChartStyle>, patch: &ChartStyle) {
    let style = current.get_or_insert_with(Default::default);
    if patch.text_size != 0.0 { style.text_size = patch.text_size; }
    if patch.text_color.is_some() { style.text_color = patch.text_color.clone(); }
    if patch.fall_color.is_some() { style.fall_color = patch.fall_color.clone(); }
    if patch.gridlines.is_some() { style.gridlines = patch.gridlines; }
    if patch.series_title.is_some() { style.series_title = patch.series_title; }
    if let Some(points) = &patch.highlight { style.highlight = (!points.is_empty()).then(|| points.clone()); }
}

/// Completes a chart after an edit of its data or options. A series without a color gets the one that stood at its place before, unless another
/// series has it now. A chart without a style stays without one.
pub(crate) fn refresh(kind: ChartKind, categories: &[String], earlier: &[String], series: &mut [ChartSeries], options: &mut ChartOptions, size: [f64; 2], setting: &Setting<'_>) {
    for index in 0..series.len() {
        let Some(color) = earlier.get(index).filter(|color| series[index].color.is_empty() && !series.iter().any(|entry| entry.color == **color)) else { continue; };
        series[index].color = color.clone();
    }
    fill_colors(series, setting.theme);
    if let Some(style) = options.style.as_mut() { complete(style, size, setting); }
    if !categories.is_empty() && !series.is_empty() { fill_label_colors(kind, categories, series, options, setting.theme, setting.background); }
}

/// The caption size of a deck, looked up once in a request and only for a chart that still needs a text size: to recognise the design of a deck takes
/// longer than a small edit of it.
#[derive(Default)]
pub(crate) struct Caption(Option<f64>);

impl Caption {
    pub fn of(&mut self, deck: &Deck) -> Result<f64> {
        if let Some(size) = self.0 { return Ok(size); }
        let size = crate::design_tokens::resolve(deck)?.type_scale.caption; self.0 = Some(size);
        Ok(size)
    }
}

/// What a slide offers its charts: its theme, the color of the page and, for a chart without a text size, the caption size of the deck.
pub(crate) struct Page { theme: Theme, background: String, caption: f64 }

impl Page {
    /// The page for charts that have a text size.
    pub fn of(deck: &Deck, slide: &Slide) -> Self {
        let design = deck.design.as_ref();
        Self { theme: crate::design::slide_theme(slide, design).cloned().unwrap_or_default(), background: crate::design::slide_background(slide, design).to_owned(), caption: 0.0 }
    }
    pub fn with(self, caption: f64) -> Self { Self { caption, ..self } }

    /// The color that a chart of the slide lies on.
    pub fn ground<'a>(&'a self, elements: &'a [Element], chart: &str) -> &'a str { grounds(elements, &self.background).into_iter().find(|(element, _)| element.bounds().0 == chart).map_or(self.background.as_str(), |(_, ground)| ground) }
    pub fn setting<'a>(&'a self, ground: &'a str) -> Setting<'a> { Setting::new(&self.theme, ground, self.caption) }

    /// Gives the look to every new chart that comes without one.
    pub fn dress(&self, existing: &[Element], added: &mut [Element]) { self.each(existing, added, None, [1.0, 1.0], &|_, kind, categories, series, options, size, setting| dress(kind, categories, series, options, size, setting)); }

    /// Calls `act` for every chart with what lies under it.
    fn each(&self, below: &[Element], added: &mut [Element], ground: Option<&str>, scale: [f64; 2], act: &Act<'_>) {
        for index in 0..added.len() {
            let (earlier, rest) = added.split_at_mut(index);
            if !matches!(rest[0], Element::Chart { .. } | Element::Group { .. }) { continue; }
            let (_, x, y, width, height) = rest[0].bounds();
            let ground = earlier.iter().rev().chain(below.iter().rev()).find_map(|element| surface(element, [x, y, width, height])).or(ground).unwrap_or(&self.background);
            match &mut rest[0] {
                Element::Chart { id, kind, categories, series, options, .. } => act(id, *kind, categories, series, options, [width * scale[0], height * scale[1]], &self.setting(ground)),
                Element::Group { view_width, view_height, children, .. } => self.each(&[], children, Some(ground), [scale[0] * width / view_width.max(1.0), scale[1] * height / view_height.max(1.0)], act),
                _ => {}
            }
        }
    }
}

type Act<'a> = dyn Fn(&str, ChartKind, &[String], &mut [ChartSeries], &mut ChartOptions, [f64; 2], &Setting<'_>) + 'a;

/// Every chart among these elements, also inside groups, with the color that it lies on.
fn grounds<'a>(elements: &'a [Element], page: &'a str) -> Vec<(&'a Element, &'a str)> {
    let mut found = Vec::new();
    for (index, element) in elements.iter().enumerate() {
        if !matches!(element, Element::Chart { .. } | Element::Group { .. }) { continue; }
        let (_, x, y, width, height) = element.bounds();
        let ground = elements[..index].iter().rev().find_map(|below| surface(below, [x, y, width, height])).unwrap_or(page);
        if let Element::Group { children, .. } = element { found.extend(grounds(children, ground)); } else { found.push((element, ground)); }
    }
    found
}

/// Leaves the color of the text and that of the falls open in the look of a chart that is copied from a slide, where the look had chosen them for that
/// page. They are chosen again for the page on which the copy arrives.
pub(crate) fn open_color(deck: &Deck, slide: &Slide, chart: &str, style: &mut ChartStyle) {
    let page = Page::of(deck, slide); let ground = page.ground(&slide.elements, chart);
    if style.fall_color.as_deref() == Some(counterpart(&page.theme, ground)) { style.fall_color = None; }
    if style.text_color.as_deref() == quiet(&page.theme, ground) { style.text_color = None; }
}

/// `open_color` for every chart among elements that are copied from a slide.
pub(crate) fn open_colors(deck: &Deck, slide: &Slide, copied: &mut [Element]) {
    for element in copied {
        match element {
            Element::Chart { id, options, .. } => if let Some(style) = options.style.as_mut() { open_color(deck, slide, id, style); },
            Element::Group { children, .. } => open_colors(deck, slide, children),
            _ => {}
        }
    }
}

/// Whether two charts hold the same data and settings. Where they stand and how large they are changes nothing that the look has chosen.
fn alike(one: &Element, other: &Element) -> bool {
    let (Element::Chart { kind, categories, series, options, .. }, Element::Chart { kind: other_kind, categories: names, series: values, options: settings, .. }) = (one, other) else { return false; };
    kind == other_kind && categories == names && series == values && options == settings
}

fn palette<'a>(deck: &'a Deck, slide: &Slide) -> Option<&'a BTreeMap<String, String>> { crate::design::slide_theme(slide, deck.design.as_ref()).map(|theme| &theme.colors) }

/// Lets the look follow an edit, whatever route it took. Where a chart, its page or the theme has changed, the text and the labels on filled parts
/// take the inks that read there, and what the look had chosen for the chart as it was gives way: labels of another kind, the order of bars, a highlight
/// that the chart can no longer have, a hidden axis without the labels that stood in for it. Colors and settings of a person stay. A chart that Office
/// has rewritten cannot be written again; it stays as it is, so that a change of theme never fails because of it.
pub(crate) fn settle_deck(document: &crate::document::Document, deck: &mut Deck) -> Result<()> {
    color_deck(deck);
    let mut guard = crate::parts::state::NativeRegenerationGuard::new(document);
    for index in 0..deck.slides.len() {
        let slide = &deck.slides[index];
        let before = document.deck.slides.get(index).filter(|before| before.id == slide.id).or_else(|| document.deck.slides.iter().find(|before| before.id == slide.id));
        if !styled(&slide.elements) && !before.is_some_and(|before| styled(&before.elements)) { continue; }
        let earlier: BTreeMap<&str, (&Element, &str)> = before.map(|before| grounds(&before.elements, crate::design::slide_background(before, document.deck.design.as_ref()))).unwrap_or_default().into_iter().map(|chart| (chart.0.bounds().0, chart)).collect();
        let repainted = before.is_none_or(|before| palette(&document.deck, before) != palette(deck, slide));
        let touched: BTreeSet<String> = grounds(&slide.elements, crate::design::slide_background(slide, deck.design.as_ref())).into_iter().filter(|(chart, ground)| match earlier.get(chart.bounds().0) {
            Some((was, beneath)) => (has_look(chart) || has_look(was)) && (repainted || beneath != ground || !alike(was, chart)),
            None => has_look(chart),
        }).map(|(chart, _)| chart.bounds().0.to_owned()).collect();
        if touched.is_empty() { continue; }
        let (page, old) = (Page::of(deck, slide), before.map(|before| Page::of(&document.deck, before)));
        for at in 0..deck.slides[index].elements.len() {
            let slide = &deck.slides[index];
            if !crate::model::element_list(std::slice::from_ref(&slide.elements[at])).iter().any(|element| touched.contains(element.bounds().0)) { continue; }
            let (mut element, changed) = (slide.elements[at].clone(), Cell::new(false));
            page.each(&slide.elements[..at], std::slice::from_mut(&mut element), None, [1.0, 1.0], &|id, kind, categories, series, options, size, setting| {
                if !touched.contains(id) { return; }
                let given = options.clone();
                // Whether the look itself had chosen the color of the text, for the page as it was.
                let mut own = false;
                if let Some(((Element::Chart { kind: before, categories: names, series: values, options: chosen, .. }, beneath), old)) = earlier.get(id).zip(old.as_ref()) {
                    if let Some((style, was)) = options.style.as_mut().zip(chosen.style.as_ref()) {
                        // An edit that names another highlight answers for it; `validate` says what is wrong with it.
                        if style.highlight == was.highlight { trim(kind, categories.len(), series.len(), style); }
                        own = style.text_color == was.text_color && was.text_color.as_deref() == quiet(&old.theme, beneath);
                        // The same holds for the falls of a waterfall, which go by the page and the accents of the earlier theme.
                        if style.fall_color == was.fall_color && was.fall_color.as_deref().is_some_and(|fall| fall == counterpart(&old.theme, beneath)) { style.fall_color = None; }
                    }
                    let (chosen, asked) = (Chosen::of(*before, names, values, chosen, size), Asked::of(&slide.id, id));
                    // A call that names the chart has turned it already, and what the call says about the order comes over that. A finished chart of another kind
                    // than horizontal bars does not say `false`: there the edit does.
                    let told = !before.is_horizontal() && options.category_axis.reverse.told() == Some(false);
                    if asked.is_none() && !told && options.style.is_some() { turn(&chosen, kind, options); }
                    repair(&chosen, kind, categories, series, options, size);
                    if told { options.category_axis.reverse = false.into(); }
                    if asked != Some(true) { reveal(&chosen, options); }
                }
                // Such a color belongs to the page as it is now, and so does one that nobody has chosen: that of a copy or of a chart from raw data.
                if let Some(style) = options.style.as_mut().filter(|style| own || style.text_color.is_none()) { style.text_color = quiet(setting.theme, setting.background).map(str::to_owned); }
                fill_label_colors(kind, categories, series, options, setting.theme, setting.background);
                if *options != given { changed.set(true); }
            });
            if changed.get() && guard.check(slide, slide.elements[at].bounds().0).is_ok() { deck.slides[index].elements[at] = element; }
        }
    }
    Ok(())
}

/// The fill of a card or panel that lies under the whole frame.
fn surface(element: &Element, frame: [f64; 4]) -> Option<&str> {
    let (Element::Rect { fill, visual, .. } | Element::Shape { fill, visual, .. }) = element else { return None; };
    let (_, x, y, width, height) = element.bounds();
    let covers = x <= frame[0] + 1.0 && y <= frame[1] + 1.0 && x + width >= frame[0] + frame[2] - 1.0 && y + height >= frame[1] + frame[3] - 1.0;
    let plain = fill != "none" && visual.as_ref().is_none_or(|visual| !visual.hidden && visual.gradient.is_none() && visual.opacity.is_none_or(|opacity| opacity >= 0.9));
    (covers && plain).then_some(fill.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn themed(accents: [&str; 6]) -> Theme {
        let mut theme = Theme::default();
        for (slot, color) in accents.into_iter().enumerate() { theme.colors.insert(format!("accent{}", slot + 1), color.into()); }
        theme
    }

    #[test]
    fn rise_and_fall_differ_in_hue_and_lightness() {
        let fall = |theme: &Theme| counterpart(theme, "@lt1");
        assert_eq!(fall(&Theme::default()), "@accent4", "beside the green, the gold is lighter; the red is as dark as the green");
        assert_eq!(fall(&themed(["1976D2", "E07A1F", "2E7D32", "666666", "888888", "AAAAAA"])), "@accent2");
        let secondary = |accents: [&str; 6], color: &str| { let mut theme = themed(accents); theme.colors.insert("dk2".into(), color.into()); theme.colors.insert("dk1".into(), "1A1A1A".into()); theme };
        let blues = ["1976D2", "5B9BE0", "9CC3EE", "CFE1F7", "1976D2", "222222"];
        assert_eq!(fall(&themed(blues)), "@dk2", "a theme with one hue has no second one to offer");
        assert_eq!(fall(&secondary(blues, "1A1A1A")), "@accent3", "the totals have the color of the text, and the second accent is too close to the first");
        assert_eq!(fall(&secondary(["808080"; 6], "404040")), "@dk2");
        assert_eq!(fall(&secondary(["808080", "1976D2", "E07A1F", "808080", "808080", "808080"], "404040")), "@accent2");
        for (only, other) in [("C0392B", "2B6CB0"), ("1F4E79", "C0392B"), ("2E8B57", "C0392B"), ("808080", "C0392B")] {
            for text in [only, "1A1A1A"] { assert_eq!(fall(&secondary([only; 6], text)), other, "nothing but {only}, and {text} for the secondary text"); }
        }
    }

    #[test]
    fn what_falls_is_seen_on_the_ground_of_the_chart() {
        let theme = |accents: [&str; 6]| { let mut theme = themed(accents); theme.colors.insert("dk2".into(), "1F3864".into()); theme.colors.insert("dk1".into(), "1A1A1A".into()); theme };
        let one = theme(["5B9BD5"; 6]);
        assert_eq!(["@lt1", "FFFFFF", "@dk1", "@dk2", "1F3864"].map(|ground| counterpart(&one, ground)), ["@dk2", "@dk2", "C0392B", "C0392B", "C0392B"], "the secondary text of a light page is as dark as a dark one");
        assert_eq!(["@lt1", "@dk2", "C0392B"].map(|ground| counterpart(&theme(["1F4E79"; 6]), ground)), ["C0392B", "C0392B", "F0A79E"], "on a red card a light red");
        let two = theme(["1F4E79", "7B1E1E", "F2C879", "1F4E79", "1F4E79", "1F4E79"]);
        assert_eq!(["@lt1", "@dk2"].map(|ground| counterpart(&two, ground)), ["@accent3", "@accent3"]);
        let dark = theme(["9CC3EE", "7B1E1E", "F2C879", "9CC3EE", "9CC3EE", "9CC3EE"]);
        assert_eq!(["@lt1", "@dk2"].map(|ground| counterpart(&dark, ground)), ["@accent2", "@accent3"], "the dark red is no color on a dark page");
    }

    #[test]
    fn numbers_from_ten_million_on_are_written_in_the_unit_of_their_readers() {
        let format = |name: &str, values: Vec<f64>| {
            let (categories, series) = (vec![name.to_owned(); values.len()], [ChartSeries { name: String::new(), values, ..Default::default() }]);
            let options = ChartOptions { style: Some(ChartStyle::default()), ..Default::default() };
            let look = Look::of(ChartKind::Column, &categories, &series, &options).unwrap();
            let code = look.label_format(ChartAxis::Primary); (0..series[0].values.len()).map(|point| shown(series[0].values[point], code.as_deref()).0).collect::<Vec<_>>()
        };
        assert_eq!(format("Q1", vec![1200.0, 980.0]), ["1,200", "980"]);
        assert_eq!(format("Q1", vec![1.5, 2.0]), ["1.5", "2.0"], "one common number of decimals");
        assert_eq!(format("Q1", vec![12_500_000.0, 8_000_000.0]), ["12.5M", "8.0M"]);
        assert_eq!(format("第1期", vec![320_000_000.0, 45_000_000.0]), ["320百万", "45百万"]);
        assert_eq!(format("Q1", vec![12_500_000.0, 0.0, -3_000_000.0]), ["12.5M", "0", "-3.0M"]);
    }

    #[test]
    fn stacked_values_are_percentages_only_when_every_category_adds_up() {
        let series = |rows: &[&[f64]]| rows.iter().map(|values| ChartSeries { values: values.to_vec(), ..Default::default() }).collect::<Vec<_>>();
        assert_eq!(whole_format(2, &series(&[&[60.0, 72.0], &[40.0, 28.0]])), Some("0\"%\""));
        assert_eq!(whole_format(2, &series(&[&[60.5, 72.0], &[39.5, 28.0]])), Some("0.0\"%\""));
        assert_eq!(whole_format(2, &series(&[&[0.6, 0.72], &[0.4, 0.28]])), Some("0%"));
        assert_eq!(whole_format(2, &series(&[&[6.0, 7.0], &[4.0, 9.0]])), None);
    }

    #[test]
    fn a_request_looks_the_design_up_once_and_only_for_a_chart_without_a_text_size() {
        let edit = |document: &crate::document::Document, operations: serde_json::Value| {
            crate::design_tokens::RESOLVED.set(0);
            let operations: Vec<crate::authoring_batch::Operation> = serde_json::from_value(operations).unwrap();
            let result = crate::authoring_batch::apply_operations(document, document.revision, &document.hash, &operations).unwrap();
            (crate::design_tokens::RESOLVED.get(), result.document)
        };
        let setup = crate::editing::PresentationSetup { design_preset: Some("trust".into()), ..Default::default() };
        let blank = crate::editing::create_with_setup("look".into(), "Synthetic charts".into(), &setup).unwrap(); let slide = blank.deck.slides[0].id.clone();
        let chart = |id: &str, options: serde_json::Value| serde_json::json!({"op":"add_elements","slide_id":slide,"elements":[{"type":"chart","id":id,"x":64,"y":140,"width":500,"height":300,"kind":"column","categories":["A","B"],"series":[{"name":"Orders","values":[4, 9]}],"options":options}]});
        let (lookups, document) = edit(&blank, serde_json::json!([chart("one", serde_json::json!({})), chart("two", serde_json::json!({}))]));
        assert_eq!(lookups, 1, "two new charts ask for the caption size of the deck once");
        for (operation, what) in [
            (serde_json::json!({"op":"update_chart","slide_id":slide,"id":"one","series":[{"name":"Orders","values":[5, 7]}]}), "other data"),
            (serde_json::json!({"op":"set_slide_background","slide_id":slide,"color":"202525"}), "another page under the charts"),
            (serde_json::json!({"op":"add_elements","slide_id":slide,"elements":[{"type":"text","id":"words","x":64,"y":560,"width":400,"height":60,"text":"Words","font_size":20,"color":"@dk1","bold":false}]}), "a text beside the charts"),
            (chart("three", serde_json::json!({"style":{"text_size":18}})), "a new chart with a text size"),
        ] { assert_eq!(edit(&document, serde_json::json!([operation])).0, 0, "{what}"); }
    }

    #[test]
    fn a_paint_changes_the_lightness_of_a_color_and_keeps_its_hue() {
        let theme = Theme::default(); let darker = Paint { modulate: 0.6, ..Paint::solid("@accent1") };
        let [red, green, blue] = channels(&darker.resolve(&theme)); let [first, second, third] = channels(&Paint::solid("@accent1").resolve(&theme));
        assert!(red < second && green < second && green > blue && second > third && red <= first + 0.01, "{}", darker.resolve(&theme));
        assert_eq!(Paint::faint("@dk1", 0.0).over(&theme, "FFFFFF"), "FFFFFF");
        assert_eq!(Paint::solid("@dk1").over(&theme, "FFFFFF"), theme.colors["dk1"].to_ascii_uppercase());
    }

    #[test]
    fn a_chart_beside_other_text_has_the_size_of_captions_as_long_as_its_names_have_room() {
        let size = |kind: ChartKind, names: &[&str], values: &[f64], frame: [f64; 2]| text_size_beside(kind, &names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>(), &[ChartSeries { values: values.to_vec(), ..Default::default() }], 18.0, frame);
        let (months, values, narrow) = (["4月", "5月", "6月", "7月", "8月", "9月"], [180.0, 196.0, 210.0, 224.0, 230.0, 240.0], [363.0, 394.0]);
        assert_eq!(text_size(18.0, narrow, 0.0), 12.0, "what the frame alone suggests");
        assert_eq!([ChartKind::Column, ChartKind::Line, ChartKind::Bar].map(|kind| size(kind, &months, &values, narrow)), [18.0; 3]);
        // Names and values that would run into each other.
        assert_eq!(size(ChartKind::Column, &["総務部の窓口", "人事部の窓口", "経理部の窓口", "法務部の窓口", "広報部の窓口", "監査室の窓口"], &values, narrow), 12.0);
        assert_eq!(size(ChartKind::Column, &months, &[1_234_567.0; 6], narrow), 12.0);
        assert_eq!(size(ChartKind::Bar, &["総務部の問い合わせ窓口", "人事部の問い合わせ窓口"], &values[..2], narrow), 12.0);
        // Seven names below one another need the height that is left beside the value axis and the name of the series.
        let seven = ["一", "二", "三", "四", "五", "六", "七"];
        assert_eq!([211.0, 260.0, 394.0].map(|height| size(ChartKind::StackedBar, &seven, &[5.0; 7], [560.0, height])), [15.0, 18.0, 18.0]);
        // A low chart needs its height for the marks.
        assert_eq!((text_size(18.0, [1152.0, 187.0], 0.0), size(ChartKind::Line, &months, &values, [1152.0, 187.0])), (13.0, 17.0));
        assert_eq!(size(ChartKind::Pie, &months, &values, narrow), 12.0, "the names of a pie stand beside it");
    }

    #[test]
    fn the_frame_of_a_pie_holds_the_pie_and_its_legend_and_no_empty_width() {
        let (categories, series) = (vec!["One".to_owned(), "Two".to_owned()], [ChartSeries { name: "Share".into(), values: vec![60.0, 40.0], ..Default::default() }]);
        let options = ChartOptions { style: Some(ChartStyle { text_size: 16.0, ..Default::default() }), ..Default::default() };
        let slot = [64.0, 140.0, 1152.0, 400.0];
        let [x, y, width, height] = frame(ChartKind::Pie, &categories, &series, &options, slot);
        assert!((y, height) == (140.0, 400.0) && width > 400.0 && width < 560.0 && (x + width / 2.0 - 640.0).abs() < 1e-9, "{x} {width}");
        assert_eq!(frame(ChartKind::Column, &categories, &series, &options, slot), slot);
        let below = ChartOptions { legend: Some(LegendPosition::Bottom), ..options.clone() };
        assert_eq!(frame(ChartKind::Pie, &categories, &series, &below, slot), slot);
        assert_eq!(frame(ChartKind::Pie, &categories, &series, &options, [0.0, 0.0, 480.0, 400.0])[2], 480.0, "a narrow slot is used as it is");
    }
}
