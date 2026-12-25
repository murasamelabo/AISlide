//! Chart parts. A chart and the texts beside it keep their size when a part is fitted to its frame, so these presets are laid out in pixels
//! of the finished slide (`Body`) and brought onto the part canvas at the end.
use super::{accent, briefing::too_small, display, text_hint, Drawing, PartData, PartFit, PartLayout};
use crate::{chart_style::{self, shown, Look, Setting}, design::Theme, layout::Measurement, model::{chart_format::{ChartAxis, ChartStyle, DataLabels, LegendPosition, Trendline, TrendlineKind}, ChartKind, ChartOptions, ChartSeries, Element, TextAlign, TextFormat}, Error, Result};
use std::{cell::RefCell, collections::BTreeSet};

const CANVAS: [f64; 2] = [1152.0, 512.0];
/// The body of a part starts here; `layout.show_title:false` removes what lies above.
const TITLE_BAND: f64 = 88.0;
/// The texts of a part line up with its title. A part without one starts where the other content of its slide does.
const EDGE: [f64; 2] = [16.0, 5.0];
/// The space that a chart keeps around its texts itself.
const INNER: f64 = 5.0;
/// The size of the labels, like the captions of a deck, before a small frame or a reading context changes it.
const LABEL: f64 = 16.0;
/// The smallest text that a part may have in a frame.
const SMALLEST: f64 = 12.0;
/// From this width on a figure or a table stands beside its chart. In a narrower part the figure goes over the chart, and the table where the chart
/// keeps more room.
const SIDE_BY_SIDE: f64 = 560.0;
/// The space between a chart and the table under it.
const UNDER: f64 = 14.0;

/// The labels of a chart part, each with its place in the data.
fn labels(spec: &super::PartSpec) -> Vec<(String, &str)> {
    let PartData::Chart { categories, series, x_axis, y_axis } = &spec.data else { return Vec::new(); };
    let axes = [("x_axis".to_owned(), x_axis.as_str()), ("y_axis".to_owned(), y_axis.as_str())];
    categories.iter().enumerate().map(|(index, label)| (format!("categories[{index}]"), label.as_str()))
        .chain(series.iter().enumerate().map(|(index, entry)| (format!("series[{index}].name"), entry.name.as_str()))).chain(axes).collect()
}

thread_local! { static BROKEN: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) }; }

struct Restore(BTreeSet<String>);
impl Drop for Restore { fn drop(&mut self) { BROKEN.with(|labels| labels.replace(std::mem::take(&mut self.0))); } }

/// The labels with a line break in a part that is drawn anew. An earlier version took them, so they may stay as they are.
pub(super) fn broken(spec: &super::PartSpec) -> BTreeSet<String> { labels(spec).into_iter().filter(|(_, label)| label.contains(['\n', '\r'])).map(|(_, label)| label.to_owned()).collect() }

/// Draws a part that may keep the labels `kept` although they have a line break.
pub(super) fn keeping<T>(kept: BTreeSet<String>, draw: impl FnOnce() -> T) -> T {
    let _restore = Restore(BROKEN.with(|labels| labels.replace(kept)));
    draw()
}

/// The first label of a chart part that has a line break: its JSON Pointer in the part, and the message that refuses it.
pub(crate) fn label_break(spec: &super::PartSpec) -> Option<(String, String)> {
    labels(spec).into_iter().filter(|(_, label)| !BROKEN.with_borrow(|kept| kept.contains(*label))).find_map(|(place, label)| match crate::model::chart_format::require_one_line(&spec.preset, [(place.clone(), label)]) {
        Err(Error::Invalid(message)) => Some((format!("/data/{}", place.replace('[', "/").replace("].", "/").replace(']', "")), message)),
        _ => None,
    })
}

pub(super) fn render(drawing: &mut Drawing, category: &str, variant: usize, data: &PartData, layout: Option<&PartLayout>) -> Result<()> {
    if category == "infographic" { return infographic(drawing, variant, data); }
    let body = Body::new(layout, drawing.theme.clone().unwrap_or_default());
    if category == "water-fall" { return waterfall(drawing, &body, variant, data); }
    let PartData::Chart { categories, series, x_axis, y_axis } = data else { return Err(Error::Invalid("chart preset requires chart data".into())); };
    let kind = match category {
        "pie-chart" => if variant == 1 { ChartKind::Pie } else { ChartKind::Doughnut },
        "vertical-bar-graph" => ChartKind::Column, "horizontal-bar-graph" => ChartKind::Bar,
        "add-vertical-bar-graph" => ChartKind::StackedColumn,
        "100-add-vertical-bar-graph" => ChartKind::PercentStackedColumn,
        "area-graph" => ChartKind::Area, "line-graph" => ChartKind::Line, "scatter" => ChartKind::Scatter,
        _ => return Err(Error::Unsupported("chart category".into())),
    };
    let mut series: Vec<_> = series.iter().map(|entry| ChartSeries { name: entry.name.clone(), values: entry.values.clone(), ..Default::default() }).collect();
    chart_style::fill_colors(&mut series, &body.theme);
    crate::model::validate_chart_kind(kind, categories, &series)?;
    if kind == ChartKind::Area && series.len() > 1 { return Err(Error::Invalid("area overview currently requires a single series to avoid occluded data".into())); }
    // A table beside the chart has the values already.
    let graph = Graph { kind, categories, series, options: ChartOptions::default(), direct: kind.is_polar() || variant != 2 };
    if kind.is_polar() { round(drawing, &body, variant, graph, [x_axis, y_axis]) } else { plotted(drawing, &body, variant, graph, [x_axis, y_axis]) }
}

/// The body of a chart part in pixels of the finished slide: `place` says where a frame lies on the canvas, which is fitted to the frame of the
/// part, and by guided creation to the body of its slide, afterwards. A part that is scaled evenly has one geometry for every frame, that of its
/// canvas; `even` is the scale, and its texts shrink with it.
struct Body { theme: Theme, across: f64, down: f64, even: f64, text: f64, floor: f64, line: f64, width: f64, height: f64, edge: f64 }

impl Body {
    fn new(layout: Option<&PartLayout>, theme: Theme) -> Self {
        let scale = layout.map_or([1.0, 1.0], |layout| [layout.width / CANVAS[0], layout.height / if layout.show_title { CANVAS[1] } else { CANVAS[1] - TITLE_BAND }]);
        let contained = layout.is_some_and(|layout| layout.fit == PartFit::Contain);
        let ([across, down], even) = if contained { ([1.0, 1.0], scale[0].min(scale[1]).min(1.0)) } else { (scale, 1.0) };
        let hint = text_hint();
        let [across, down] = hint.map_or([across, down], |hint| [across * hint.horizontal, down * hint.vertical]);
        Self { theme, across, down, even, text: hint.map_or(1.0, |hint| hint.horizontal.min(hint.vertical)), floor: hint.map_or(0.0, |hint| hint.floor), line: hint.map_or(0.0, |hint| hint.line_spacing + hint.paragraph_spacing).max(1.35), width: CANVAS[0] * across, height: (CANVAS[1] - TITLE_BAND) * down, edge: EDGE[usize::from(layout.is_some_and(|layout| !layout.show_title))] }
    }

    fn point(&self, [x, y]: [f64; 2]) -> [f64; 2] { [x / self.across, TITLE_BAND + y / self.down] }
    fn place(&self, [x, y, width, height]: [f64; 4]) -> [f64; 4] { let [left, top] = self.point([x, y]); [left, top, width / self.across, height / self.down] }

    /// A size as the reading context of the deck allows it.
    fn size(&self, size: f64) -> f64 { size.max(self.floor) }
    /// The size of the labels of a chart with this frame and of the texts around it.
    fn label(&self, width: f64, height: f64) -> f64 { chart_style::text_size(LABEL, [width, height], self.floor).max(SMALLEST) }
    /// The size at which a text is written: an evenly scaled part takes its texts along, as far as a part may have them.
    fn written(&self, size: f64) -> f64 { if self.even < 1.0 { (size * self.even).floor().max(SMALLEST) } else { size } }
    fn row(&self, size: f64) -> f64 { (size * self.line).ceil() }

    fn measure(&self, text: &str, width: f64, size: f64, bold: bool) -> Option<Measurement> {
        crate::layout::graph_rich_metrics(text, width, 4096.0, size, bold, &TextFormat { font_family: Some("@minor".into()), ..Default::default() }, &self.theme).ok()
    }
    /// The width of a text on one line, with room for a font that runs a little wider in Office.
    fn extent(&self, text: &str, size: f64, bold: bool) -> f64 { if text.is_empty() { 0.0 } else { self.measure(text, 4096.0, size, bold).map_or(text.chars().count() as f64 * size, |measured| f64::from(measured.measured_width)) * 1.03 + 2.0 } }
    /// The height of a text on lines of this width, 0 for an empty one.
    fn rise(&self, text: &str, width: f64, size: f64, bold: bool) -> f64 { if text.is_empty() { 0.0 } else { self.measure(text, width, size, bold).map_or(1, |measured| measured.lines.max(1)) as f64 * self.row(size) } }

    /// The width of the longest word, which stays on one line. Japanese breaks between any two characters.
    fn word(&self, text: &str, size: f64) -> f64 { text.split_whitespace().filter(|word| word.chars().all(|character| u32::from(character) < 0x2E80)).map(|word| self.extent(word, size, false)).fold(0.0, f64::max) }
    /// The size, at most this one, at which a figure stands on one line.
    fn one_line(&self, text: &str, width: f64, size: f64) -> f64 { let extent = self.extent(text, size, true); if extent <= width { size } else { (size * width / extent).floor().max(self.size(SMALLEST)) } }

    /// Draws a text; an empty one draws nothing. Where an evenly scaled part is too small for a text, the frame of the text takes some of the space
    /// around it.
    fn text(&self, drawing: &mut Drawing, text: &str, frame: [f64; 4], size: f64, color: &str, bold: bool, alignment: TextAlign) {
        if text.is_empty() { return; }
        let written = self.written(size); let [mut left, mut top, mut width, mut height] = self.place(frame);
        let larger = written / (size * self.even);
        if larger > 1.0 {
            let (wide, tall) = ((self.extent(text, size, bold).min(width) * larger).max(width).min(CANVAS[0]), (height * larger).min(CANVAS[1] - TITLE_BAND));
            left -= (wide - width) * match alignment { TextAlign::Left => 0.0, TextAlign::Right => 1.0, _ => 0.5 };
            top -= (tall - height) / 2.0;
            (left, top, width, height) = (left.clamp(0.0, CANVAS[0] - wide), top.clamp(TITLE_BAND, CANVAS[1] - tall), wide, tall);
        }
        let color = drawing.readable_color(color, "@lt1", written, bold);
        drawing.text(text, [left, top, width, height], written / self.text, &color, bold, alignment);
    }
    fn rect(&self, drawing: &mut Drawing, frame: [f64; 4], fill: &str) { drawing.rect(self.place(frame), fill); }
    /// A color key. The fit to the frame makes everything square again that is about square on the canvas, so there it has to be a square itself.
    fn square(&self, drawing: &mut Drawing, [x, y]: [f64; 2], side: f64, fill: &str) {
        let [x, y] = self.point([x + side / 2.0, y + side / 2.0]); let (mut width, mut height) = (side / self.across, side / self.down);
        if super::aspect::marker_frame(width, height) { width = side / self.across.min(self.down); height = width; }
        drawing.rect([x - width / 2.0, y - height / 2.0, width, height], fill);
    }

    fn chart(&self, drawing: &mut Drawing, graph: Graph<'_>, frame: [f64; 4], size: f64) -> Result<()> {
        if frame[2] < 48.0 || frame[3] < 48.0 { return Err(too_small("the chart and its texts")); }
        let Graph { kind, categories, mut series, mut options, direct } = graph; let size = self.written(size);
        let setting = Setting { floor: self.floor, direct, ..Setting::new(&self.theme, "@lt1", self.written(LABEL)) };
        // The part writes the unit and the names itself.
        options.style.get_or_insert_with(Default::default).series_title = Some(false);
        chart_style::dress(kind, categories, &mut series, &mut options, [frame[2] * self.even, frame[3] * self.even], &setting);
        // The texts around the chart and in it have one size.
        if let Some(style) = options.style.as_mut() { style.text_size = (size / self.text).clamp(8.0, 40.0); }
        let ([x, y, width, height], id) = (self.place(frame), drawing.id());
        drawing.elements.push(Element::Chart { id, x, y, width, height, kind, categories: categories.to_vec(), series, options });
        Ok(())
    }
}

/// `direct` puts the values on the marks instead of an axis beside them.
struct Graph<'a> { kind: ChartKind, categories: &'a [String], series: Vec<ChartSeries>, options: ChartOptions, direct: bool }

/// The number format that a chart of these values has for its labels.
fn label_code(categories: &[String], series: &[ChartSeries]) -> Option<String> {
    let options = ChartOptions { style: Some(ChartStyle::default()), ..Default::default() };
    Look::of(ChartKind::Column, categories, series, &options).and_then(|look| look.label_format(ChartAxis::Primary))
}

/// The numbers of one column as they were given, with thousands separators. While they need at most four decimals, all get the same number of
/// them, so that the figures line up.
fn figures(values: &[f64]) -> Vec<String> {
    let decimals = values.iter().map(|value| value.to_string().split_once('.').map_or(0, |(_, decimals)| decimals.len())).max().unwrap_or(0);
    if decimals > 4 { return values.iter().map(|value| crate::model::chart_format::exact_chart_number(*value)).collect(); }
    let code = format!("#,##0{}{}", if decimals > 0 { "." } else { "" }, "0".repeat(decimals));
    values.iter().map(|value| shown(*value, Some(&code)).0).collect()
}

/// A sum without the rounding error of its last digits, which would count as decimals.
fn clean(value: f64) -> f64 { (value * 1e9).round() / 1e9 }

/// Shares of a whole as percentages, all with the decimals that the smallest one needs to say more than 0. That is two at most: below a hundredth of a
/// percent the words "less than" say enough.
fn percentages(shares: &[f64]) -> Vec<String> {
    let code = chart_style::percent_format(shares.iter().copied().filter(|share| share.abs() >= chart_style::LEAST_SHARE));
    // A share that is only the rounding error of a sum is none.
    shares.iter().map(|share| if share.abs() > 1e-12 && share.abs() < chart_style::LEAST_SHARE { "<0.01%".into() } else { shown(*share, Some(&code)).0 }).collect()
}

fn percent(share: f64) -> String { percentages(&[share]).remove(0) }

/// Whether the words of a part are Japanese, for the few words that a preset adds itself.
fn japanese<'a>(mut words: impl Iterator<Item = &'a String>) -> bool { words.any(|word| word.chars().any(|character| matches!(u32::from(character), 0x3040..=0x30FF | 0x4E00..=0x9FFF))) }

/// The figure that a focus preset puts beside its chart, in the color of the mark that shows it: what it measures and what it belongs to.
struct Headline { figure: String, label: String, note: String, color: String }

impl Headline {
    fn sizes(&self, body: &Body, size: f64) -> [f64; 3] { [body.size((body.height * 0.14).clamp(30.0, 56.0)), body.size((size * 1.35).round()), size] }

    /// The width of the column beside the chart, `None` in a narrow part, where the figure stands over the chart.
    fn column(&self, body: &Body, size: f64) -> Option<f64> {
        let [figure, label, note] = self.sizes(body, size);
        (body.width >= SIDE_BY_SIDE).then(|| body.extent(&self.figure, figure, true).max(body.extent(&self.label, label, true)).max(body.extent(&self.note, note, false)).clamp(120.0, body.width * 0.34))
    }

    /// Over a chart: the sizes of the figure and of the words beside it, the width of the figure and the rest for the words, and the three heights.
    fn band(&self, body: &Body, size: f64) -> ([f64; 3], [f64; 2], [f64; 3]) {
        let [_, label, note] = self.sizes(body, size); let half = body.width * 0.5; let figure = body.one_line(&self.figure, half, body.size(36.0));
        let wide = body.extent(&self.figure, figure, true).min(half); let rest = body.width - 2.0 * body.edge - wide - 14.0;
        ([figure, label, note], [wide, rest], [body.row(figure), body.rise(&self.label, rest, label, true), body.rise(&self.note, rest, note, false)])
    }

    /// The height that the figure and the words beside it take over a chart.
    fn tall(&self, body: &Body, size: f64) -> f64 { let (_, _, [figure, label, note]) = self.band(body, size); figure.max(label + note) }

    /// Beside the plot, in the middle of its height.
    fn beside(&self, drawing: &mut Drawing, body: &Body, [left, top, width, height]: [f64; 4], size: f64) {
        let [figure, label, note] = self.sizes(body, size); let figure = body.one_line(&self.figure, width, figure);
        let heights = [body.row(figure), body.rise(&self.label, width, label, true), body.rise(&self.note, width, note, false)];
        let mut y = top + (height - heights.iter().sum::<f64>()).max(0.0) / 2.0;
        for ((text, tall), (size, color, bold)) in [&self.figure, &self.label, &self.note].into_iter().zip(heights).zip([(figure, self.color.as_str(), true), (label, "@dk1", true), (note, "@dk2", false)]) {
            body.text(drawing, text, [left, y, width, tall], size, color, bold, TextAlign::Left); y += tall;
        }
    }

    /// Over the chart, with the words to the right of the figure.
    fn over(&self, drawing: &mut Drawing, body: &Body, size: f64) {
        let ([figure, label, note], [wide, rest], heights) = self.band(body, size); let tall = self.tall(body, size);
        body.text(drawing, &self.figure, [body.edge, (tall - heights[0]) / 2.0, wide, heights[0]], figure, &self.color, true, TextAlign::Left);
        let (left, y) = (body.edge + wide + 14.0, (tall - heights[1] - heights[2]) / 2.0);
        body.text(drawing, &self.label, [left, y, rest, heights[1]], label, "@dk1", true, TextAlign::Left);
        body.text(drawing, &self.note, [left, y + heights[1], rest, heights[2]], note, "@dk2", false, TextAlign::Left);
    }
}

/// Where the color squares of a table stand: nowhere, before the name of each row, or before the heading of each column of figures.
#[derive(Clone)]
enum Keys { Without, Rows(Vec<String>), Heads(Vec<String>) }

/// The two parts of a name with its unit in brackets, as in `Orders (USD million)`.
fn split_unit(name: &str) -> Option<(&str, &str)> { name.find(['(', '（']).filter(|at| *at > 0).map(|at| (name[..at].trim_end(), &name[at..])) }

/// The values of a chart as a table beside it: a name and right-aligned figures, in rows as high as their text. A tight one, for a narrow part, breaks
/// its headings sooner and sets its columns closer.
#[derive(Clone)]
struct Sheet { head: Vec<String>, rows: Vec<Vec<String>>, keys: Keys, total: bool, size: f64, row: f64, top: f64, columns: Vec<f64>, blocks: usize, tight: bool }

impl Sheet {
    const BLOCK_GAP: f64 = 36.0;

    fn new(head: Vec<String>, rows: Vec<Vec<String>>, keys: Keys, total: bool, size: f64) -> Self { Self { head, rows, keys, total, size, row: 0.0, top: 0.0, columns: Vec::new(), blocks: 1, tight: false } }

    /// The table and whether it stands beside its chart. In a wide part it does, in the first of `widths` that can hold it. In a narrow one it goes
    /// beside the chart or under it, where the chart becomes larger: `apart` is the width that both leave free between and around them, `chart` the size
    /// of a chart in a space.
    fn placed(&self, body: &Body, widths: &[f64], height: f64, apart: f64, chart: impl Fn([f64; 2]) -> f64) -> (Self, bool) {
        if body.width >= SIDE_BY_SIDE { return (self.fitted(body, widths, height, false), true); }
        let beside = self.fitted(body, &[body.width * 0.5], body.height, true);
        let under = self.fitted(body, &[body.width - 2.0 * body.edge], body.height * 0.4, false);
        let left = chart([body.width - beside.width() - apart, if beside.within(f64::INFINITY, body.height) { body.height } else { 0.0 }]);
        if left > chart([body.width, body.height - under.height() - UNDER]) { (beside, true) } else { (under, false) }
    }

    /// The table in the first of `widths` that can hold it, at the largest size of its text down to 12 pixels. Its rows move together a little, and a
    /// long list goes into two blocks, before the text shrinks; they stand as close as lines of text only where nothing else fits.
    fn fitted(&self, body: &Body, widths: &[f64], height: f64, tight: bool) -> Self {
        let sizes: Vec<_> = std::iter::successors(Some(self.size), |size| Some(size - 1.0).filter(|size| *size >= body.size(SMALLEST)))
            .map(|size| { let mut sheet = Self { size, tight, ..self.clone() }; sheet.arrange(body); sheet }).collect();
        let (most, close) = (if self.rows.len() > 12 { 2 } else { 1 }, 0.96 * body.line);
        for apart in [1.1 * body.line, close] { for width in widths { for sheet in &sizes { for blocks in 1..=most {
            let sheet = Self { blocks, ..sheet.clone() }.closed(height, sheet.size * apart);
            if sheet.within(*width, height) { return sheet; }
        } } } }
        // Names that are still too long wrap: the first column takes what the figures leave.
        let width = widths.iter().copied().fold(0.0, f64::max); let mut sheet = sizes[sizes.len() - 1].clone();
        let (name, natural) = (sheet.columns[0], sheet.row); let word = sheet.rows.iter().map(|row| body.word(&row[0], sheet.size)).fold(sheet.size * 4.0, f64::max) + sheet.key();
        for blocks in 1..=most {
            (sheet.blocks, sheet.columns[0], sheet.row) = (blocks, name, natural);
            sheet.columns[0] = (name - ((sheet.width() - width) / blocks as f64).max(0.0)).max(word.min(name));
            let tallest = sheet.rows.iter().map(|row| body.rise(&row[0], sheet.columns[0] - sheet.key(), sheet.size, false)).fold(0.0, f64::max);
            if tallest > body.row(sheet.size) { sheet.row = natural.max(tallest + sheet.size * 0.3); }
            sheet.top = sheet.heading(body);
            let least = if tallest > body.row(sheet.size) { tallest } else { sheet.size * close }; sheet = sheet.closed(height, least);
            if sheet.within(width, height) { break; }
        }
        sheet
    }

    fn within(&self, width: f64, height: f64) -> bool { self.width() <= width + 0.01 && self.height() <= height + 0.01 }
    /// With its rows as close together as `height` asks for, but `least` apart.
    fn closed(mut self, height: f64, least: f64) -> Self {
        if self.height() > height { self.row = self.row.min(((height - self.top) / self.lines() as f64).max(least)); }
        self
    }

    fn arrange(&mut self, body: &Body) {
        let size = self.size;
        self.row = (size * 1.75).round().max(body.row(size) + 2.0);
        self.columns = (0..self.rows[0].len()).map(|column| {
            let cells = self.rows.iter().enumerate().map(|(index, row)| body.extent(&row[column], size, self.total && index + 1 == self.rows.len())).fold(0.0, f64::max);
            let (head, key) = (self.head.get(column).map_or("", String::as_str), self.head_key(column)); let whole = body.extent(head, size, false);
            // A long heading wraps before its unit or between its words rather than pulling its figures apart.
            let most = (cells - key).max(size * if self.tight { 5.0 } else { 7.0 }).max(body.word(head, size));
            let head = if whole <= most || column == 0 && !self.tight { whole } else { split_unit(head).map_or(most, |(name, unit)| body.extent(name, size, false).max(body.extent(unit, size, false)).min(most)) };
            cells.max(head + key) + if column == 0 { self.key() } else { 0.0 }
        }).collect();
        self.top = self.heading(body);
    }

    /// A heading as its column shows it: where it needs a second line, that begins with the unit.
    fn headed(&self, body: &Body, column: usize) -> String {
        let head = &self.head[column]; let wraps = body.extent(head, self.size, false) > self.columns[column] - self.head_key(column) + 0.5;
        split_unit(head).filter(|_| wraps).map_or_else(|| head.clone(), |(name, unit)| format!("{name}\n{unit}"))
    }
    /// The height of the headings with the space under them.
    fn heading(&self, body: &Body) -> f64 { if self.head.iter().all(String::is_empty) { 0.0 } else { (0..self.head.len()).map(|column| body.rise(&self.headed(body, column), self.columns[column] - self.head_key(column), self.size, false)).fold(0.0, f64::max) + 6.0 } }
    fn gap(&self) -> f64 { if self.tight { 14.0 } else { 22.0 } }
    /// The width that a color square and its gap take before a name and before a heading.
    fn key(&self) -> f64 { if matches!(self.keys, Keys::Rows(_)) { self.size * 1.35 } else { 0.0 } }
    fn head_key(&self, column: usize) -> f64 { if column > 0 && matches!(self.keys, Keys::Heads(_)) { self.size * 1.2 } else { 0.0 } }
    fn block(&self) -> f64 { self.columns.iter().sum::<f64>() + self.gap() * (self.columns.len() - 1) as f64 }
    fn width(&self) -> f64 { self.block() * self.blocks as f64 + Self::BLOCK_GAP * (self.blocks - 1) as f64 }
    fn lines(&self) -> usize { self.rows.len().div_ceil(self.blocks) }
    fn height(&self) -> f64 { self.top + self.lines() as f64 * self.row }

    /// Draws a text of a column. The frame of one on a single line takes some of the gap beside it, so that a font which runs wider does not divide it.
    fn cell(&self, drawing: &mut Drawing, body: &Body, column: usize, text: &str, [left, top, width, height]: [f64; 4], color: &str, bold: bool) {
        let air = if body.rise(text, width, self.size, bold) > body.row(self.size) { 0.0 } else { (width * 0.12).min(self.gap() / 2.0) };
        let (left, alignment) = if column == 0 { (left, TextAlign::Left) } else { (left - air, TextAlign::Right) };
        body.text(drawing, text, [left, top, width + air, height], self.size, color, bold, alignment);
    }

    fn draw(&self, drawing: &mut Drawing, body: &Body, [left, top]: [f64; 2]) -> Result<()> {
        if left < -1.0 || top < -1.0 || left + self.width() > body.width + 1.0 || top + self.height() > body.height + 1.0 { return Err(too_small("the chart and its table")); }
        let (size, block, square) = (self.size, self.block(), (self.size * 0.75).round());
        for part in 0..self.blocks {
            let left = left + part as f64 * (block + Self::BLOCK_GAP);
            let at = |column: usize| left + self.columns[..column].iter().sum::<f64>() + self.gap() * column as f64;
            if self.top > 0.0 {
                for column in 0..self.head.len() {
                    let head = self.headed(body, column); let width = self.columns[column] - self.head_key(column); let tall = body.rise(&head, width, size, false);
                    let (right, y) = (at(column) + self.columns[column], top + self.top - 6.0 - tall);
                    if let (Keys::Heads(colors), true) = (&self.keys, column > 0) {
                        let line = body.extent(head.lines().next().unwrap_or_default(), size, false).min(width);
                        body.square(drawing, [right - line - size * 1.1, y + (body.row(size) - square) / 2.0], square, &colors[column - 1]);
                    }
                    self.cell(drawing, body, column, &head, [right - width, y, width, tall], "@dk2", false);
                }
            }
            for (line, (index, row)) in self.rows.iter().enumerate().skip(part * self.lines()).take(self.lines()).enumerate() {
                let y = top + self.top + line as f64 * self.row; let last = self.total && index + 1 == self.rows.len();
                body.rect(drawing, [left, y, block, 1.0], if last { "@dk2" } else { "@lt2" });
                if let Keys::Rows(colors) = &self.keys { if let Some(color) = colors.get(index) { body.square(drawing, [left, y + (self.row - square) / 2.0], square, color); } }
                for (column, cell) in row.iter().enumerate() {
                    let indent = if column == 0 { self.key() } else { 0.0 }; let width = self.columns[column] - indent;
                    let tall = body.rise(cell, width, size, last).clamp(body.row(size), self.row.max(body.row(size)));
                    // In rows closer than its line a text reaches over them, but not over the end of the part.
                    let y = (y + (self.row - tall) / 2.0).min(body.height - tall).max(0.0);
                    self.cell(drawing, body, column, cell, [at(column) + indent, y, width, tall], "@dk1", last);
                }
            }
        }
        Ok(())
    }
}

/// Charts with a plot: the unit over it at the left, the name of the category axis under it.
fn plotted(drawing: &mut Drawing, body: &Body, variant: usize, mut graph: Graph<'_>, [x_axis, y_axis]: [&String; 2]) -> Result<()> {
    let (kind, single) = (graph.kind, graph.series.len() == 1);
    let (mut above, mut below) = (y_axis.clone(), x_axis.clone());
    if kind == ChartKind::PercentStackedColumn && !above.contains(['%', '％']) {
        above = if japanese(graph.categories.iter().chain(graph.series.iter().map(|entry| &entry.name)).chain([x_axis, y_axis])) { "割合（%）" } else { "Share (%)" }.into();
    }
    // One series has no legend. Where nothing else says what the values are, its name does.
    let quantity = if kind == ChartKind::Bar { &mut below } else { &mut above };
    if variant == 0 && single && quantity.is_empty() { quantity.clone_from(&graph.series[0].name); }

    let mut size = body.label(body.width, body.height);
    let headline = if variant == 1 { headline(&mut graph, [x_axis, y_axis]) } else { None };
    let gap = if body.width < SIDE_BY_SIDE { 14.0 } else { 24.0 }; let edge = body.edge - INNER;
    let sheet = (variant == 2).then(|| {
        // The headings of the table carry the colors, so the chart needs no legend.
        let keys = if single { Keys::Without } else { graph.options.legend = Some(LegendPosition::Hidden); Keys::Heads(graph.series.iter().map(|entry| entry.color.clone()).collect()) };
        let head = std::iter::once(if kind == ChartKind::Bar { y_axis } else { x_axis }).chain(graph.series.iter().map(|entry| &entry.name)).cloned().collect();
        let values: Vec<_> = graph.series.iter().map(|entry| figures(&entry.values)).collect();
        let rows = graph.categories.iter().enumerate().map(|(index, category)| std::iter::once(category.clone()).chain(values.iter().map(|column| column[index].clone())).collect()).collect();
        // A plot is about one and a half times as wide as it is high. The unit and its first number stand over it, the names of its categories and that
        // of their axis under it. One that is too narrow for the names, in lines of at least three characters, counts half.
        let lines = 1.5 + [&above, &below].into_iter().filter(|text| !text.is_empty()).count() as f64;
        let names = |size: f64| if kind == ChartKind::Bar || kind.is_xy() { 0.0 } else { size * 3.0 + graph.categories.len() as f64 * graph.categories.iter().map(|name| body.extent(name, size, false).min(body.word(name, size).max(size * 3.0))).fold(0.0, f64::max) };
        Sheet::new(head, rows, keys, false, size).placed(body, &[0.45, 0.52, 0.6].map(|share| body.width * share), body.height - 8.0, 2.0 * edge + INNER + gap,
            |[width, height]| (width / 1.5).min(height - lines * body.row(size)) * if width < names(body.label(width, height).min(size)) { 0.5 } else { 1.0 })
    });

    // The chart takes what the figure or the table leaves.
    let side = headline.as_ref().and_then(|headline| headline.column(body, size)).or_else(|| sheet.as_ref().filter(|(_, beside)| *beside).map(|(sheet, _)| sheet.width()));
    let (mut width, mut bottom, mut top) = (body.width - 2.0 * edge, body.height, 0.0);
    if let Some(side) = side {
        width -= side + INNER + gap;
        if width < body.width * 0.25 { return Err(too_small("the chart and its table")); }
    } else {
        if let Some(headline) = &headline { top = headline.tall(body, size) + 6.0; }
        if let Some((sheet, _)) = &sheet { bottom -= sheet.height() + UNDER; }
    }
    size = body.label(width, bottom - top).min(size);
    let wide = width - 2.0 * INNER; let (over, under) = (body.rise(&above, wide, size, false), body.rise(&below, wide, size, false));
    let start = top + if over > 0.0 { over + 4.0 } else { 0.0 };
    let end = bottom - if under > 0.0 { under + 2.0 } else { 0.0 };
    // Between a number and the names under it a plot needs some height of its own.
    if end - start < 3.5 * body.row(size) { return Err(too_small("the chart and its texts")); }
    body.chart(drawing, graph, [edge, start, width, end - start], size)?;
    body.text(drawing, &below, [body.edge, bottom - under, wide, under], size, "@dk2", false, TextAlign::Center);
    body.text(drawing, &above, [body.edge, top, wide, over], size, "@dk2", false, TextAlign::Left);
    // The plot ends over the names of its categories.
    let (left, plot) = (edge + width + gap, end - start - body.row(size));
    if let Some(headline) = &headline { if let Some(side) = side { headline.beside(drawing, body, [left, start, side, plot], size); } else { headline.over(drawing, body, size); } }
    if let Some((sheet, _)) = &sheet {
        // In the middle of the plot, or from its top down when the table is higher; a long one begins as far up as it must.
        let top = (start + ((plot - sheet.height()) / 2.0).max(0.0)).min(body.height - sheet.height());
        sheet.draw(drawing, body, if side.is_some() { [left, top] } else { [body.edge, body.height - sheet.height()] })?;
    }
    Ok(())
}

/// What the figure beside a chart says: the latest value or, for points in a plane, how closely they follow a line. Points that have no such
/// line have no single figure that is worth showing.
fn headline(graph: &mut Graph<'_>, [x_axis, y_axis]: [&String; 2]) -> Option<Headline> {
    let last = graph.categories.len() - 1; let single = graph.series.len() == 1;
    let note = graph.series[0].name.clone();
    if graph.kind == ChartKind::Scatter {
        let points: Vec<_> = graph.categories.iter().zip(&graph.series[0].values).map(|(x, y)| Some((x.trim().parse::<f64>().ok()?, *y))).collect::<Option<_>>()?;
        let explained = determination(&points).filter(|_| single && points.len() > 2)?;
        graph.series[0].trendline = Some(Trendline { kind: TrendlineKind::Linear, order: None, period: None, intercept: None, forward: None, backward: None, display_equation: false, display_r_squared: false });
        // Points that follow no line at all still give a tiny number from the rounding of their sums.
        let places = Some(chart_style::places(explained)).filter(|places| *places <= 6).map_or(2, |places| places.max(2));
        return Some(Headline { figure: format!("R² = {}", shown(explained, Some(&format!("0.{}", "0".repeat(places)))).0), label: [x_axis, y_axis].into_iter().filter(|name| !name.is_empty()).cloned().collect::<Vec<_>>().join(" × "), note, color: accent(0) });
    }
    // The marks of an area, of a stack and of several series belong together; in a single series of bars or points the others step back.
    if single && matches!(graph.kind, ChartKind::Column | ChartKind::Bar | ChartKind::Line) { graph.options.style = Some(ChartStyle { highlight: Some(vec![last as u32]), ..Default::default() }); }
    let value = graph.series[0].values[last];
    let figure = if graph.kind == ChartKind::PercentStackedColumn { percent(value / graph.series.iter().map(|entry| entry.values[last]).sum::<f64>()) }
        else { shown(value, label_code(graph.categories, &graph.series).as_deref()).0 };
    Some(Headline { figure, label: graph.categories[last].clone(), note, color: accent(0) })
}

/// The share of the spread in y that a straight line through the points explains, `None` when they do not spread in both directions.
fn determination(points: &[(f64, f64)]) -> Option<f64> {
    let count = points.len() as f64;
    let (x, y) = (points.iter().map(|point| point.0).sum::<f64>() / count, points.iter().map(|point| point.1).sum::<f64>() / count);
    let sum = |of: &dyn Fn(f64, f64) -> f64| points.iter().map(|point| of(point.0 - x, point.1 - y)).sum::<f64>();
    let (across, up, both) = (sum(&|x, _| x * x), sum(&|_, y| y * y), sum(&|x, y| x * y));
    let explained = both * both / (across * up);
    (across > 0.0 && up > 0.0 && explained.is_finite()).then_some(explained.min(1.0))
}

/// Pies and rings: the shares on the chart, the names and values beside it.
fn round(drawing: &mut Drawing, body: &Body, variant: usize, mut graph: Graph<'_>, [x_axis, y_axis]: [&String; 2]) -> Result<()> {
    let values = graph.series[0].values.clone(); let total: f64 = values.iter().sum(); let name = graph.series[0].name.clone();
    let size = body.label(body.width, body.height);
    let plain = ChartOptions { style: Some(ChartStyle::default()), ..Default::default() };
    let look = Look::of(graph.kind, graph.categories, &graph.series, &plain).ok_or_else(|| Error::Invalid("chart look".into()))?;
    let colors: Vec<String> = (0..values.len()).map(|point| { let paint = look.fill(graph.kind, 0, point); if paint.modulate == 1.0 { paint.color.to_owned() } else { paint.resolve(&body.theme) } }).collect();
    if variant == 1 {
        // The largest part carries the message; the others keep their names and step back.
        let largest = (0..values.len()).fold(0, |best, index| if values[index] > values[best] { index } else { best });
        graph.options.style = Some(ChartStyle { highlight: Some(vec![largest as u32]), ..Default::default() });
        graph.options.data_labels = Some(DataLabels { show_category_name: true, show_percent: true, ..Default::default() });
        // The figure and the labels of the pie say the same.
        let code = chart_style::percent_format(values.iter().map(|value| value / total)); let share = |value: f64| shown(value / total, Some(&code)).0;
        let headline = Headline { figure: share(values[largest]), label: graph.categories[largest].clone(), note: name, color: colors[largest].clone() };
        let side = headline.column(body, size); let top = if side.is_none() { headline.tall(body, size) + 6.0 } else { 0.0 };
        let room = side.map_or(0.0, |side| side + 40.0);
        // The names beside the pie take their room from the chart, which is no wider than both need.
        let names = graph.categories.iter().zip(&values).map(|(category, value)| body.extent(&format!("{category} {}", share(*value)), size, true)).fold(0.0, f64::max);
        let width = (body.width - body.edge - room).min(body.height - top + 2.0 * names); let left = (body.width - width - room) / 2.0;
        body.chart(drawing, graph, [left, top, width, body.height - top], size)?;
        if let Some(side) = side { headline.beside(drawing, body, [left + width + 40.0, 0.0, side, body.height], size); } else { headline.over(drawing, body, size); }
        return Ok(());
    }
    graph.options.legend = Some(LegendPosition::Hidden);
    let words = figures(&values);
    // Values that are percentages already have no total worth showing.
    let sum = figures(&values.iter().copied().chain([clean(total)]).collect::<Vec<_>>()).pop().filter(|_| !y_axis.contains(['%', '％']));
    let mut rows: Vec<Vec<String>> = graph.categories.iter().zip(&words).map(|(category, value)| vec![category.clone(), value.clone()]).collect();
    let (mut head, mut totalled) = (Vec::new(), false);
    if variant == 2 {
        let mut shares = percentages(&values.iter().map(|value| value / total).chain([1.0]).collect::<Vec<_>>()); let whole = shares.pop().unwrap_or_default();
        for (row, share) in rows.iter_mut().zip(shares) { row.push(share); }
        head = vec![x_axis.clone(), if y_axis.is_empty() { name.clone() } else { y_axis.clone() }, String::new()];
        if let Some(sum) = &sum {
            rows.push(vec![if japanese(graph.categories.iter().chain([x_axis, y_axis, &name])) { "合計" } else { "Total" }.into(), sum.clone(), whole]);
            totalled = true;
        }
    }
    // In a wide part the ring has its size and the table the rest; in a narrow one the ring takes what the table leaves.
    let wide = body.width >= SIDE_BY_SIDE; let gap = if wide { 48.0 } else { 24.0 }; let half = body.height.min(body.width * 0.48);
    let (sheet, beside) = Sheet::new(head, rows, Keys::Rows(colors), totalled, if variant == 2 { size } else { size + 2.0 })
        .placed(body, &[body.width - half - gap - body.edge], body.height, gap + body.edge, |[width, height]| width.min(height));
    let side = if wide { half } else if beside { body.height.min(body.width - sheet.width() - gap - body.edge) } else { body.width.min(body.height - sheet.height() - UNDER) };
    let ring = if beside { [((body.width - side - gap - sheet.width()) / 2.0).max(0.0), (body.height - side) / 2.0] } else { [(body.width - side) / 2.0, 0.0] };
    body.chart(drawing, graph, [ring[0], ring[1], side, side], size)?;
    if let Some(sum) = sum.filter(|_| variant == 0 && !y_axis.is_empty()) {
        // The hole is three fifths of the ring wide; the total and its unit stay inside it.
        let width = side * 0.46; let large = body.one_line(&sum, width, body.size((side * 0.1).clamp(18.0, 40.0)));
        let heights = [body.row(large), body.rise(y_axis, width, size, false)];
        let (left, top) = (ring[0] + (side - width) / 2.0, ring[1] + (side - heights[0] - heights[1]) / 2.0);
        body.text(drawing, &sum, [left, top, width, heights[0]], large, "@dk1", true, TextAlign::Center);
        body.text(drawing, y_axis, [left, top + heights[0], width, heights[1]], size, "@dk2", false, TextAlign::Center);
    }
    sheet.draw(drawing, body, if beside { [ring[0] + side + gap, (body.height - sheet.height()) / 2.0] } else { [(body.width - sheet.width()) / 2.0, side + UNDER] })
}

/// Totals in ink, rises and falls in two accents that also differ in lightness, and each value over its bar.
fn waterfall(drawing: &mut Drawing, body: &Body, variant: usize, data: &PartData) -> Result<()> {
    let PartData::Waterfall { steps, unit } = data else { return Err(Error::Invalid("waterfall requires steps with explicit totals".into())); };
    let mut running=0.0; let mut segments=Vec::new(); let mut minimum=0.0f64; let mut maximum=0.0f64;
    for step in steps { let from=if step.total {0.0} else {running}; let to=if step.total {step.value} else {running+step.value}; running=to; minimum=minimum.min(from).min(to); maximum=maximum.max(from).max(to); segments.push((from,to)); }
    let labels: Vec<_> = steps.iter().map(|step| step.label.clone()).collect();
    let all = ChartSeries { values: steps.iter().map(|step| clean(step.value)).chain(segments.iter().map(|segment| clean(segment.1))).collect(), ..Default::default() };
    let code = label_code(&labels, std::slice::from_ref(&all));
    let written = |value: f64| shown(clean(value), code.as_deref()).0;
    let signed = |value: f64| if value > 0.0 { format!("+{}", written(value)) } else { written(value) };

    let size = body.label(body.width, body.height); let fall = chart_style::counterpart(&body.theme, "@lt1");
    let shade = |index: usize| if steps[index].total { "@dk1" } else if steps[index].value >= 0.0 { "@accent1" } else { fall };
    let headline = (variant == 1).then(|| {
        let (first, last) = (segments[0].1, segments[segments.len() - 1].1); let change = last - first;
        let share = if first > 0.0 { let share = percent(change / first); format!(" ({}{share})", if change > 0.0 && !share.starts_with('<') { "+" } else { "" }) } else { String::new() };
        Headline { figure: written(last), label: labels[labels.len() - 1].clone(), note: format!("{}{share}", signed(change)), color: shade(steps.len() - 1).into() }
    });
    let side = headline.as_ref().and_then(|headline| headline.column(body, size));
    let mut top = headline.as_ref().filter(|_| side.is_none()).map_or(0.0, |headline| headline.tall(body, size) + 6.0);
    let (left, right) = (body.edge, body.width - body.edge - side.map_or(0.0, |side| side + 32.0));
    let over = body.rise(unit, right - left, size, false);
    body.text(drawing, unit, [left, top, right - left, over], size, "@dk2", false, TextAlign::Left);
    if over > 0.0 { top += over + 4.0; }

    let slot = (right - left) / steps.len() as f64; let bold = size + if slot >= 100.0 { 2.0 } else { 0.0 };
    let words = labels.iter().map(|label| body.rise(label, slot - 8.0, size, true)).fold(0.0, f64::max);
    let sums = if variant == 2 { body.row(size) } else { 0.0 };
    let (ceiling, ground) = (top + body.row(bold) + 4.0, body.height - words - sums - 8.0);
    let span = (maximum - minimum).max(1e-9); let ordinate = |value: f64| ground - (value - minimum) / span * (ground - ceiling);
    let width = slot * if steps.len() <= 5 { 0.56 } else { 0.64 };
    let line = |drawing: &mut Drawing, from: [f64; 2], to: [f64; 2], stroke: f64| {
        drawing.line(body.point(from), body.point(to), false, "@dk2");
        if let Some(Element::Connector { stroke_width, .. }) = drawing.elements.last_mut() { *stroke_width = stroke; }
    };
    line(drawing, [left, ordinate(0.0)], [right, ordinate(0.0)], 1.0);
    for (index,(step,(from,to))) in steps.iter().zip(segments.iter()).enumerate() {
        let x = left + index as f64 * slot; let bar = x + (slot - width) / 2.0; let (upper, lower) = (ordinate(from.max(*to)), ordinate(from.min(*to)));
        body.rect(drawing, [bar, upper, width, (lower - upper).max(1.0)], shade(index));
        body.text(drawing, &if step.total { written(step.value) } else { signed(step.value) }, [x + 2.0, upper - body.row(bold) - 2.0, slot - 4.0, body.row(bold)], bold, "@dk1", true, TextAlign::Center);
        body.text(drawing, &step.label, [x + 4.0, ground + 8.0, slot - 8.0, words], size, "@dk1", step.total, TextAlign::Center);
        if index + 1 < steps.len() { line(drawing, [bar + width, ordinate(*to)], [bar + slot, ordinate(*to)], 0.75); }
        if variant == 2 { body.text(drawing, &format!("= {}", written(*to)), [x + 4.0, body.height - sums, slot - 8.0, sums], size, "@dk2", false, TextAlign::Center); }
    }
    if let Some(headline) = &headline { if let Some(side) = side { headline.beside(drawing, body, [right + 32.0, ceiling, side, ground - ceiling], size); } else { headline.over(drawing, body, size); } }
    Ok(())
}

fn infographic(drawing: &mut Drawing, variant: usize, data: &PartData) -> Result<()> {
    let PartData::Items { items, .. } = data else { return Err(Error::Invalid("pictogram requires labeled values".into())); };
    super::count(items.len(),2,4)?;
    if items.iter().any(|item| item.value.is_none_or(|value| !(0.0..=100.0).contains(&value))) { return Err(Error::Invalid("pictogram values must be percentages 0-100".into())); }
    let row_height=400.0/items.len() as f64;
    for (index,item) in items.iter().enumerate() {
        let value=item.value.unwrap_or(0.0); let top=96.0+index as f64*row_height; let shade=accent(index);
        drawing.text(&item.label,[24.0,top,232.0,48.0],20.0,"@dk1",true,TextAlign::Left);
        drawing.text_on(&format!("{}%",display(value)),[960.0,top,168.0,52.0],32.0,&shade,"@lt1",true,TextAlign::Right);
        if variant==2 { drawing.rect([280.0,top+12.0,640.0,26.0],"@lt2"); drawing.rect([280.0,top+12.0,640.0*value/100.0,26.0],&shade); }
        else {
            for dot in 0..20 { let filled=(value/5.0-dot as f64).clamp(0.0,1.0); let bounds=[280.0+dot as f64*32.0,top+12.0,22.0,22.0];
                drawing.shape(if variant==0 {"ellipse"} else {"rect"},bounds,if filled==1.0 {&shade} else {"@lt2"},"@lt2");
                if filled>0.0 && filled<1.0 { drawing.rect([bounds[0],bounds[1]+26.0,22.0*filled,3.0],&shade); }
            }
            drawing.text("1 unit = 5%; fractional unit shown below",[280.0,top+52.0,640.0,24.0],12.0,"@dk2",false,TextAlign::Left);
        }
    }
    Ok(())
}
