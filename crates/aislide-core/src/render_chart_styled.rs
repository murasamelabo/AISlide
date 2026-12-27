//! The preview of styled charts. Gaps, line and marker sizes, paints, the legend and the place of every label come from `chart_style`, which
//! writes the same choices into the file. This module adds what Office works out from the frame when it opens the file: the steps of a value
//! axis, the wrapping of names and the size of the plot. Text is measured with the installed fonts. A label without room is left out with a
//! warning and is never drawn over another one.
use super::Scene;
use crate::{chart_style::{close_together, nice_step, places, shown, stacked, Label, Look, Paint, Spot, SLICE_INSET}, model::{chart_format::{compute_chart_presentation, AxisLabelPosition, AxisOptions, ChartAxis, LegendPosition, PresentationPoint, PresentationSeries, PresentationTrend, TrendlineKind}, ChartKind, TextFormat}, Result};
use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping};
use std::{collections::{BTreeMap, HashMap}, f64::consts::TAU, fmt::Write as _, rc::Rc};

#[path = "render_chart_extended.rs"]
mod extended;
use extended::{Form, Marks};

/// What the preview of a styled chart cannot promise. Preflight sums these notices up.
pub(crate) const NOTICE: &str = "The chart preview draws the sizes, gaps and label places of the file; Office chooses its own axis steps, line breaks and plot size (exported PPTX retains editable native OOXML charts; do not replace with hand-drawn shapes)";

/// Height of a line of text in text sizes, as `Scene::text` sets it.
const LINE: f64 = 1.15;
/// Pixels of one point, the unit of line widths and marker sizes in the file.
const POINT: f64 = 96.0 / 72.0;
/// Names above or below a plot take at most this many lines before some of them are left out.
const NAME_LINES: usize = 3;
/// Office divides a value axis into at most this many steps, however long the axis is.
const MOST_STEPS: f64 = 10.0;

#[derive(Clone, Copy, Debug)]
struct Area { left: f64, top: f64, right: f64, bottom: f64 }

impl Area {
    fn width(&self) -> f64 { (self.right - self.left).max(1.0) }
    fn height(&self) -> f64 { (self.bottom - self.top).max(1.0) }
    fn meets(&self, other: &Area) -> bool { self.left < other.right && other.left < self.right && self.top < other.bottom && other.top < self.bottom }
    fn path(&self) -> String { format!("M{:.2} {:.2}H{:.2}V{:.2}H{:.2}Z", self.left, self.top, self.right, self.bottom, self.left) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Anchor { Start, Middle, End }

/// A value axis with the limits and steps that Office chooses for a plot of this length.
struct Scale { low: f64, high: f64, ticks: Vec<f64>, base: Option<f64>, reverse: bool }

impl Scale {
    /// `zero` keeps the axis at zero, where bars and areas start; `spacing` is the smallest distance between two steps in pixels.
    fn new(values: &[f64], zero: bool, percent: bool, options: &AxisOptions, length: f64, spacing: f64) -> Self {
        let mut low = values.iter().copied().reduce(f64::min).unwrap_or(0.0); let mut high = values.iter().copied().reduce(f64::max).unwrap_or(1.0);
        if let Some(base) = options.log_base {
            let power = |value: f64| value.max(f64::MIN_POSITIVE).ln() / base.ln();
            low = options.min.unwrap_or_else(|| base.powf((power(low) + 1e-9).floor())); high = options.max.unwrap_or_else(|| base.powf((power(high) - 1e-9).ceil()));
            if high <= low { high = low * base; }
            let first = (power(low) - 1e-9).ceil(); let count = ((power(high) + 1e-9).floor() - first + 1.0).clamp(0.0, 40.0) as usize;
            return Self { low, high, ticks: (0..count).map(|index| base.powf(first + index as f64)).collect(), base: Some(base), reverse: options.reverse.is_on() };
        }
        if percent { low = 0.0; high = 1.0; } else {
            if zero { low = low.min(0.0); high = high.max(0.0); }
            // Office starts at zero unless the values lie close together far from it, and leaves a twentieth of the range free beyond them.
            let (first, last) = (low, high);
            let near = |inner: f64, outer: f64| if zero || !close_together(first, last) { 0.0 } else { inner - (outer - inner) / 2.0 };
            if first >= 0.0 { low = near(first, last).max(0.0); }
            if last <= 0.0 { high = near(last, first).min(0.0); }
            let free = (high - low) * 0.05;
            if first < 0.0 { low -= free; }
            if last > 0.0 { high += free; }
        }
        low = options.min.unwrap_or(low); high = options.max.unwrap_or(high);
        if high <= low { let reach = low.abs().max(1.0); if options.max.is_some() { low = high - reach; } else { high = low + reach; } }
        let step = options.major_unit.unwrap_or_else(|| nice_step((high - low) / (length / spacing).clamp(1.0, MOST_STEPS)));
        if !percent {
            if options.min.is_none() { low = (low / step + 1e-9).floor() * step; }
            if options.max.is_none() { high = (high / step - 1e-9).ceil() * step; }
        }
        let count = (((high - low) / step + 1e-6).floor().max(0.0) as usize).min(100);
        // Steps are counted from the start of the axis; a round start keeps its steps free of rounding noise.
        let origin = low / step; let origin = if (origin - origin.round()).abs() < 1e-6 { origin.round() } else { origin };
        Self { low, high, ticks: (0..=count).map(|index| (origin + index as f64) * step).collect(), base: None, reverse: options.reverse.is_on() }
    }

    fn at(&self, value: f64) -> f64 {
        let map = |value: f64| if self.base.is_some() { value.max(f64::MIN_POSITIVE).ln() } else { value };
        let position = (map(value) - map(self.low)) / (map(self.high) - map(self.low));
        if self.reverse { 1.0 - position } else { position }
    }

    fn within(&self, value: f64) -> f64 { self.at(value).clamp(0.0, 1.0) }
    /// Where bars start and the category axis lies: at zero, or at the end of the axis nearest to it.
    fn foot(&self) -> f64 { if self.base.is_some() { self.at(self.low) } else { self.within(0.0) } }
}

/// Every how many-th number along a level axis is written, so that none touches the next one. `middles` is where they stand and `widths` how wide
/// they are.
fn spread(middles: &[f64], widths: &[f64], free: f64) -> usize {
    let apart = |every: &usize| {
        let written: Vec<_> = middles.iter().zip(widths).step_by(*every).collect();
        written.windows(2).all(|pair| (pair[1].0 - pair[0].0).abs() >= (pair[0].1 + pair[1].1) / 2.0 + free)
    };
    (1..=middles.len()).find(apart).unwrap_or(1)
}

/// Whether a line may end before the character at byte `at`: after a space, a slash or a hyphen, and between East Asian characters except where
/// a line would then start or end with punctuation that belongs to its neighbor.
fn breaks_before(text: &str, at: usize) -> bool {
    let (Some(before), Some(after)) = (text[..at].chars().next_back(), text[at..].chars().next()) else { return false; };
    if after.is_whitespace() { return false; }
    if before.is_whitespace() || matches!(before, '/' | '・') || before == '-' && after.is_alphabetic() { return true; }
    let wide = |character: char| matches!(u32::from(character), 0x2E80..=0x9FFF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFF00..=0xFFEF);
    (wide(before) || wide(after)) && !"、。，．・：；！？）」』】〕〉》］｝ー々ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮ％!?),.:;%]}".contains(after) && !"（「『【〔〈《［｛([{".contains(before)
}

/// The names below or beside a plot: the lines of each name and which names are shown.
struct Names { lines: Vec<Vec<String>>, every: usize }
impl Names { fn most(&self) -> usize { self.lines.iter().step_by(self.every).map(Vec::len).max().unwrap_or(0) } }

struct Board<'a, 'b, 'c> { look: Look<'a>, formats: [Option<String>; 2], scene: &'b mut Scene<'c>, id: &'b str, size: f64, taken: Vec<Area>, left_out: usize, measured: HashMap<(String, bool), Rc<[(usize, f64)]>>, marks: Option<Marks<'a>> }

impl Scene<'_> {
    pub(super) fn styled_chart(&mut self, id: &str, look: Look<'_>, width: f64, height: f64) -> Result<()> {
        let size = look.style.text_size;
        let mut board = Board { look, formats: Board::formats(look), scene: self, id, size, taken: Vec::new(), left_out: 0, measured: HashMap::new(), marks: None };
        let margin = (size * 0.3).clamp(2.0, 8.0);
        let area = board.title(Area { left: margin, top: margin, right: width - margin, bottom: height - margin })?;
        let area = board.legend(area)?;
        if look.kind.is_extended() { board.extended(area)?; } else if look.kind.is_polar() { board.round(area)?; } else if look.kind.is_radar() { board.radar(area)?; } else { board.cartesian(area)?; }
        let left_out = board.left_out;
        if left_out > 0 { self.warning(id, "CHART_LABEL_LAYOUT", format!("{left_out} data label(s) have no room at {size}px and are left out of the preview; Office may draw them over their neighbors. Make the chart larger, show fewer categories or hide the labels")); }
        self.warning(id, "CHART_PREVIEW", NOTICE);
        if look.kind.is_3d() { self.warning(id, "CHART_3D_PROJECTED", "Native 3D chart rendered as an explicit 2D data projection; depth and perspective are omitted"); }
        Ok(())
    }
}

impl<'a> Board<'a, '_, '_> {
    /// The number formats of the labels on the first and on the second axis.
    fn formats(look: Look<'_>) -> [Option<String>; 2] { [ChartAxis::Primary, ChartAxis::Secondary].map(|axis| look.label_format(axis)) }

    fn line(&self) -> f64 { self.size * LINE }

    /// The pieces of a text that cannot be parted, by their first byte, with their widths. Every try of a layout measures the same names.
    fn clusters(&mut self, text: &str, bold: bool) -> Rc<[(usize, f64)]> {
        let key = (text.to_owned(), bold);
        if let Some(known) = self.measured.get(&key) { return Rc::clone(known); }
        let family = crate::fonts::requested_family(text, None, self.scene.theme).to_owned();
        let weight = crate::fonts::weight(self.scene.fonts, &family, bold, false);
        let mut buffer = Buffer::new(self.scene.fonts, Metrics::new(self.size as f32, self.line() as f32));
        buffer.set_size(None, None);
        buffer.set_text(text, &Attrs::new().family(Family::Name(&family)).weight(weight), Shaping::Advanced, None);
        buffer.shape_until_scroll(self.scene.fonts, false);
        let mut clusters = BTreeMap::new();
        for run in buffer.layout_runs() { for glyph in run.glyphs { *clusters.entry(glyph.start).or_insert(0.0) += f64::from(glyph.w); } }
        let clusters: Rc<[_]> = clusters.into_iter().collect();
        self.measured.insert(key, Rc::clone(&clusters));
        clusters
    }

    fn extent(&mut self, text: &str, bold: bool) -> f64 { self.clusters(text, bold).iter().map(|(_, advance)| advance).sum() }

    /// Breaks a name into lines of at most `width`; `None` when a word is wider than that or more than `limit` lines are needed.
    fn wrap(&mut self, text: &str, width: f64, limit: usize) -> Option<Vec<String>> {
        let clusters = self.clusters(text, false);
        let (mut lines, mut start, mut index, mut used, mut turn) = (Vec::new(), 0, 0, 0.0, None);
        while index < clusters.len() {
            let (at, advance) = clusters[index];
            if at > start && breaks_before(text, at) { turn = Some(index); }
            let blank = text[at..].starts_with(char::is_whitespace);
            if at > start && !blank && used + advance > width {
                let next: usize = turn.take()?;
                lines.push(text[start..clusters[next].0].trim().to_owned());
                if lines.len() == limit { return None; }
                (start, index, used) = (clusters[next].0, next, 0.0);
                continue;
            }
            used += advance; index += 1;
        }
        if used > width && clusters.iter().filter(|(at, _)| *at >= start).count() == 1 { return None; }
        lines.push(text[start..].trim().to_owned());
        Some(lines)
    }

    /// The beginning of a name that fits `width`, with an ellipsis.
    fn shorten(&mut self, text: &str, width: f64) -> String {
        if self.extent(text, false) <= width { return text.to_owned(); }
        let room = width - self.extent("…", false); let mut used = 0.0; let mut end = 0;
        for (at, advance) in self.clusters(text, false).iter().copied() { if used + advance > room { break; } used += advance; end = at + text[at..].chars().next().map_or(0, char::len_utf8); }
        format!("{}…", text[..end].trim_end())
    }

    /// Writes one line of text with its middle at `middle`.
    fn write(&mut self, text: &str, x: f64, middle: f64, anchor: Anchor, color: &str, bold: bool) -> Result<()> {
        if text.is_empty() { return Ok(()); }
        let width = self.extent(text, bold) + 1.0;
        let left = match anchor { Anchor::Start => x, Anchor::Middle => x - width / 2.0, Anchor::End => x - width };
        self.taken.push(Area { left, top: middle - self.size * 0.5, right: left + width, bottom: middle + self.size * 0.5 });
        let family = crate::fonts::requested_family(text, None, self.scene.theme).to_owned();
        self.scene.text(self.id, text, [left, middle - self.line() / 2.0, width, self.size * 1.5], self.size, color, bold, &TextFormat { font_family: Some(family), ..Default::default() })
    }

    /// Writes lines of text below each other, the block centered on `middle`.
    fn block(&mut self, lines: &[String], x: f64, middle: f64, anchor: Anchor, color: &str) -> Result<()> {
        let first = middle - (lines.len() as f64 - 1.0) * self.line() / 2.0;
        for (index, line) in lines.iter().enumerate() { self.write(line, x, first + index as f64 * self.line(), anchor, color, false)?; }
        Ok(())
    }

    fn path(&mut self, path: &str, fill: Option<Paint<'_>>, stroke: Option<(Paint<'_>, f64)>, dashes: Option<&str>) {
        let theme = self.scene.theme;
        self.scene.path_bytes += path.len() + 256;
        let writer = &mut self.scene.writer;
        writer.start_element("path"); writer.write_attribute("d", path);
        match fill { Some(paint) => { writer.write_attribute("fill", &format!("#{}", paint.resolve(theme))); if paint.alpha < 1.0 { writer.write_attribute("fill-opacity", &paint.alpha); } } None => writer.write_attribute("fill", "none") }
        if let Some((paint, width)) = stroke {
            writer.write_attribute("stroke", &format!("#{}", paint.resolve(theme))); writer.write_attribute("stroke-width", &width); writer.write_attribute("stroke-linejoin", "round"); writer.write_attribute("stroke-linecap", if dashes.is_some() { "butt" } else { "round" });
            if paint.alpha < 1.0 { writer.write_attribute("stroke-opacity", &paint.alpha); }
            if let Some(dashes) = dashes { writer.write_attribute("stroke-dasharray", dashes); }
        }
        writer.end_element();
    }

    fn rule(&mut self, from: (f64, f64), to: (f64, f64), alpha: f64) {
        let ink = Paint::faint(self.look.ink(), alpha);
        self.path(&format!("M{:.2} {:.2}L{:.2} {:.2}", from.0, from.1, to.0, to.1), None, Some((ink, 1.0)), None);
    }

    fn dot(&mut self, at: (f64, f64), radius: f64, fill: Paint<'_>, ring: bool) {
        let page = Paint::solid(self.look.page());
        self.path(&format!("M{:.2} {:.2}a{radius:.2} {radius:.2} 0 1 0 {:.2} 0a{radius:.2} {radius:.2} 0 1 0 {:.2} 0Z", at.0 - radius, at.1, radius * 2.0, -radius * 2.0), Some(fill), ring.then_some((page, 1.0)), None);
    }

    /// Writes the name of the only series over the plot, at the left like the title of a slide, and gives back what is left.
    fn title(&mut self, area: Area) -> Result<Area> {
        let Some(name) = self.look.title().map(plain) else { return Ok(area); };
        let lines = self.wrap(&name, area.width(), 2).unwrap_or_else(|| vec![self.shorten(&name, area.width())]);
        let height = lines.len() as f64 * self.line();
        self.block(&lines, area.left, area.top + height / 2.0, Anchor::Start, self.look.text_color())?;
        Ok(Area { top: area.top + height + self.size * 0.45, ..area })
    }

    /// Draws the legend at its side and gives back what is left for the plot.
    fn legend(&mut self, area: Area) -> Result<Area> {
        let (look, size, line) = (self.look, self.size, self.line());
        let place = look.legend();
        if place == LegendPosition::Hidden { return Ok(area); }
        let keys = look.keys();
        let names: Vec<String> = if !keys.is_empty() { keys.iter().map(|(name, _)| plain(name)).collect() } else if look.kind.is_polar() { look.categories.iter().map(|name| plain(name)).collect() } else { look.series.iter().map(|entry| plain(&entry.name)).collect() };
        let curve = |index: usize| matches!(look.series.get(index).map(|entry| entry.kind.unwrap_or(look.kind)), Some(ChartKind::Line | ChartKind::Radar)) && !look.kind.is_polar();
        let key = |index: usize| if curve(index) { size * 1.5 } else { size * 0.65 };
        let space = size * 0.45;
        let beside = matches!(place, LegendPosition::Left | LegendPosition::Right | LegendPosition::TopRight);
        let widest = (0..names.len()).map(key).fold(0.0, f64::max);
        // The place of each entry: its left edge, its middle and the lines of its name.
        let mut entries: Vec<(f64, f64, Vec<String>)> = Vec::new();
        let rest = if beside {
            let mut width: f64 = 0.0; for name in &names { width = width.max(self.extent(name, false)); }
            let width = width.min(area.width() * 0.42 - widest - space);
            let mut top = 0.0;
            for name in &names {
                let lines = self.wrap(name, width + 1.0, 2).unwrap_or_else(|| vec![self.shorten(name, width)]);
                let height = lines.len() as f64 * line; entries.push((0.0, top + height / 2.0, lines)); top += height + size * 0.4;
            }
            let height = top - size * 0.4;
            let from = if place == LegendPosition::TopRight { area.top } else { area.top + ((area.height() - height) / 2.0).max(0.0) };
            let used = widest + space + width;
            let left = if place == LegendPosition::Left { area.left } else { area.right - used };
            for entry in &mut entries { entry.0 += left; entry.1 += from; }
            if place == LegendPosition::Left { Area { left: area.left + used + size, ..area } } else { Area { right: area.right - used - size, ..area } }
        } else {
            let mut rows: Vec<(f64, Vec<(usize, String, f64)>)> = Vec::new();
            for (index, name) in names.iter().enumerate() {
                let name = self.shorten(name, area.width() - key(index) - space);
                let width = key(index) + space + self.extent(&name, false);
                match rows.last_mut() { Some((used, row)) if *used + size * 1.3 + width <= area.width() => { *used += size * 1.3 + width; row.push((index, name, width)); } _ => rows.push((width, vec![(index, name, width)])) }
            }
            let height = rows.len() as f64 * line * 1.1;
            let from = if place == LegendPosition::Top { area.top } else { area.bottom - height };
            for (row, (used, items)) in rows.into_iter().enumerate() {
                let mut left = if look.legend_at_start() { area.left } else { area.left + (area.width() - used) / 2.0 };
                for (_, name, width) in items { entries.push((left, from + (row as f64 + 0.5) * line * 1.1, vec![name])); left += width + size * 1.3; }
            }
            if place == LegendPosition::Top { Area { top: area.top + height + size * 0.55, ..area } } else { Area { bottom: area.bottom - height - size * 0.45, ..area } }
        };
        if entries.iter().any(|(_, middle, lines)| middle + lines.len() as f64 * line / 2.0 > area.bottom + 1.0) || rest.height() < area.height() * 0.45 || rest.width() < area.width() * 0.3 {
            self.scene.warning(self.id, "CHART_LEGEND_LAYOUT", "The legend does not fit beside the plot at this size and is left out of the preview; make the chart larger or name fewer parts");
            return Ok(area);
        }
        for (index, (left, middle, lines)) in entries.into_iter().enumerate() {
            let kind = look.series.get(index).and_then(|entry| entry.kind).unwrap_or(look.kind);
            let width = key(index);
            if curve(index) {
                let stroke = look.stroke(index); let middle_x = left + width / 2.0;
                self.path(&format!("M{:.2} {middle:.2}H{:.2}", left, left + width), None, Some((Paint { alpha: 1.0, ..stroke }, 3.0)), None);
                if let Some(marker) = look.marker(kind, index, 0) { self.dot((middle_x, middle), marker * POINT / 2.0, Paint { alpha: 1.0, ..look.fill(kind, index, 0) }, true); }
            } else if look.kind == ChartKind::Scatter { self.dot((left + width / 2.0, middle), width / 2.0, look.fill(kind, index, 0), false); }
            else {
                let fill = if let Some((_, paint)) = keys.get(index) { *paint } else if look.kind.is_polar() { look.fill(kind, 0, index) } else { look.fill(kind, index, 0) };
                let outline = matches!(kind, ChartKind::Area | ChartKind::RadarFilled).then(|| (Paint::solid(&look.series[index].color), 1.5));
                self.path(&Area { left, top: middle - width / 2.0, right: left + width, bottom: middle + width / 2.0 }.path(), Some(fill), outline, None);
            }
            self.block(&lines, left + width + space, middle, Anchor::Start, look.text_color())?;
        }
        Ok(rest)
    }

    /// What a data label says, in the order in which Office puts its parts.
    fn label_text(&self, series: usize, point: usize) -> String {
        let look = self.look; let entry = &look.series[series];
        let (value, percent, category, name) = look.options.data_labels.as_ref().map_or((!look.kind.is_polar(), look.kind.is_polar(), false, false), |labels| (labels.show_value, labels.show_percent, labels.show_category_name, labels.show_series_name));
        let mut parts = Vec::new();
        if name { parts.push(plain(&entry.name)); }
        if category { parts.push(plain(&look.categories[point])); }
        // The file has one number format for both numbers. It is that of the value; a percentage beside it stays one.
        let format = self.formats[usize::from(entry.axis == Some(ChartAxis::Secondary))].as_deref();
        if value { parts.push(shown(entry.values[point], format).0); }
        if percent { let total = entry.values.iter().sum::<f64>(); parts.push(shown(entry.values[point] / total, Some(format.filter(|format| format.contains('%')).unwrap_or("0%"))).0); }
        parts.retain(|part| !part.is_empty()); parts.join(" ")
    }

    /// Writes a label into a box of its own size around `center` unless another text is already there.
    fn put_label(&mut self, text: &str, label: Label<'_>, center: (f64, f64), width: f64) -> Result<()> {
        let half = (width / 2.0 + 1.0, self.size * 0.5);
        let area = Area { left: center.0 - half.0, top: center.1 - half.1, right: center.0 + half.0, bottom: center.1 + half.1 };
        if self.taken.iter().any(|other| other.meets(&area)) { self.left_out += 1; return Ok(()); }
        if label.plate { let (page, tall) = (Paint::solid(self.look.page()), self.line() / 2.0); self.path(&Area { left: area.left - 2.0, top: center.1 - tall, right: area.right + 2.0, bottom: center.1 + tall }.path(), Some(page), None, None); }
        self.write(text, center.0, center.1, Anchor::Middle, label.color, label.bold)
    }

    /// Names for a row of slots of this width: every name in up to three lines, or as many names as fit when some need more.
    fn names_below(&mut self, names: &[String], slot: f64) -> Names {
        for every in 1..=names.len() {
            let width = slot * every as f64 - self.size * 0.35;
            let mut lines = vec![Vec::new(); names.len()]; let mut fits = width > 0.0;
            for index in (0..names.len()).step_by(every) { match self.wrap(&names[index], width, NAME_LINES).filter(|_| fits) { Some(wrapped) => lines[index] = wrapped, None => { fits = false; break; } } }
            if fits { return Names { lines, every }; }
        }
        let every = names.len().max(1); let mut lines = vec![Vec::new(); names.len()];
        if let Some(name) = names.first() { lines[0] = vec![self.shorten(name, slot * every as f64)]; }
        Names { lines, every }
    }

    /// Names beside horizontal bars: a column of up to 35 % of the chart, a little more when no name has to wrap then, each name in as many lines
    /// as its bar has room for. The column is as narrow as these lines allow, which leaves no single characters on a line of their own.
    fn names_beside(&mut self, names: &[String], slot: f64, chart: f64) -> (Names, f64) {
        let every = (self.line() / slot).ceil().max(1.0) as usize;
        let limit = ((slot * every as f64 / self.line()) as usize).clamp(1, NAME_LINES);
        let mut widest: f64 = 0.0; for name in names { widest = widest.max(self.extent(name, false)); }
        let mut column = if widest <= chart * 0.4 { widest } else { chart * 0.35 };
        let mut lines: Vec<_> = names.iter().map(|name| self.wrap(name, column + 1.0, limit).unwrap_or_else(|| vec![self.shorten(name, column)])).collect();
        for _ in 0..8 {
            if lines.iter().all(|lines| lines.len() == 1) { break; }
            column *= 0.95;
            let Some(tighter) = names.iter().zip(&lines).map(|(name, lines)| self.wrap(name, column + 1.0, lines.len())).collect() else { break; };
            lines = tighter;
        }
        let mut used: f64 = 0.0; for line in lines.iter().flatten() { used = used.max(self.extent(line, false)); }
        (Names { lines, every }, used)
    }

    fn cartesian(&mut self, area: Area) -> Result<()> {
        let (look, size, line) = (self.look, self.size, self.line());
        let (kind, options, series, count) = (look.kind, look.options, look.series, look.categories.len());
        // Marks of their own have no trend and no error bars, and there can be more bins than a chart may have categories.
        let marks = self.marks.take();
        let (entries, warnings) = match &marks {
            Some(marks) => (vec![PresentationSeries { axis: ChartAxis::Primary, points: marks.spans.iter().enumerate().map(|(point, span)| PresentationPoint { x: point as f64 + 1.0, y: span[1] }).collect(), labels: Vec::new(), errors: Vec::new(), trend: None }], Vec::new()),
            None => { let model = compute_chart_presentation(kind, look.categories, series, options)?; (model.series, model.warnings) }
        };
        let funnel = marks.as_ref().is_some_and(|marks| matches!(marks.form, Form::Funnel));
        // What the plain preview does not know about a format is no news here: `shown` knows more of them.
        for warning in warnings.iter().skip(1).filter(|warning| !["Unsupported number format", "Unsupported data-label format"].iter().any(|start| warning.starts_with(start))) { self.scene.warning(self.id, "CHART_PRESENTATION", warning.clone()); }
        for format in [options.primary_axis.number_format.as_ref(), options.secondary_axis.number_format.as_ref(), options.category_axis.number_format.as_ref(), options.data_labels.as_ref().and_then(|labels| labels.number_format.as_ref())].into_iter().flatten() {
            if !shown(1.0, Some(format)).1 { self.scene.warning(self.id, "CHART_PRESENTATION", format!("The preview does not know the number format {format:?} and shows plain numbers; Office applies it")); }
        }
        let (horizontal, xy, stack) = (kind.is_horizontal(), kind.is_xy(), stacked(kind));
        let actual = |index: usize| series[index].kind.unwrap_or(kind);
        let side = |index: usize| series[index].axis.unwrap_or_default();
        // Where the parts of a stack begin and end; other marks begin at zero.
        let mut spans = vec![vec![[0.0, 0.0]; count]; series.len()];
        for point in 0..count { let mut ends = [0.0, 0.0]; for (index, entry) in entries.iter().enumerate() {
            let value = entry.points[point].y; let end = &mut ends[usize::from(value < 0.0)];
            spans[index][point] = if stack { [*end, *end + value] } else { [0.0, value] }; *end += value;
        } }
        if let Some(marks) = &marks { spans[0].clone_from(&marks.spans); }
        // Which way a mark points: down from zero, or down from where it begins.
        let falls = |index: usize, point: usize| { let [from, to] = spans[index][point]; to < if marks.is_some() { from } else { 0.0 } };
        let reach = |axis: ChartAxis| -> Vec<f64> { entries.iter().enumerate().filter(|(index, _)| side(*index) == axis).flat_map(|(index, entry)| spans[index].iter().map(|span| span[1]).chain(entry.errors.iter().flat_map(|error| [error.lower.y, error.upper.y])).chain(entry.trend.iter().flat_map(|trend| trend.points.iter().map(|point| point.y)))).collect() };
        let from_zero = |axis: ChartAxis| (0..series.len()).any(|index| side(index) == axis && (actual(index).is_bar() || actual(index) == ChartKind::Area));
        let second = reach(ChartAxis::Secondary);
        let values = marks.as_ref().map_or_else(|| reach(ChartAxis::Primary), |marks| marks.spans.iter().flatten().copied().collect());
        let hidden = |axis: &AxisOptions| axis.label_position == Some(AxisLabelPosition::Hidden);
        let codes = [(ChartAxis::Primary, &options.primary_axis), (ChartAxis::Secondary, &options.secondary_axis)].map(|(axis, options)| options.number_format.clone().unwrap_or_else(|| look.axis_format(axis).0));
        let code = |axis: ChartAxis| codes[usize::from(axis == ChartAxis::Secondary)].as_str();
        let tick_text = |value: f64, code: &str| shown(value, Some(code)).0;
        let code_across = options.category_axis.number_format.clone().or_else(|| look.x_format()).unwrap_or_else(|| "General".into());
        let names: Vec<String> = if xy { Vec::new() } else { look.categories.iter().map(|name| match (name.parse::<f64>(), options.category_axis.number_format.as_deref()) { (Ok(number), Some(format)) => shown(number, Some(format)).0, _ => plain(name) }).collect() };
        let labelled = |index: usize, point: usize| look.label(actual(index), index, point);
        let mut across: Vec<f64> = entries.iter().flat_map(|entry| entry.points.iter().chain(entry.errors.iter().flat_map(|error| [&error.lower, &error.upper])).chain(entry.trend.iter().flat_map(|trend| &trend.points)).map(|point| point.x)).collect();
        let mut widened = values.clone();
        // Bubbles at the rim need room for their radius. A logarithmic axis ends at a power of its base anyway, and has no place for zero.
        if kind == ChartKind::Bubble { for (list, _) in [(&mut across, &options.category_axis), (&mut widened, &options.primary_axis)].into_iter().filter(|(_, axis)| axis.log_base.is_none()) { let (low, high) = (list.iter().copied().fold(f64::INFINITY, f64::min), list.iter().copied().fold(f64::NEG_INFINITY, f64::max)); let room = (high - low) * 0.1; list.extend([low - room, high + room]); } }
        // A trend line that goes on beyond the categories gets whole ones to do so, without a name, as in Office. A category is a slot of the axis with
        // its mark in the middle; an area begins and ends at the middle of one.
        let half = if look.edge_to_edge() { 0.0 } else { 0.5 };
        let ends = entries.iter().filter(|_| !xy).flat_map(|entry| &entry.trend).flat_map(|trend| &trend.points).fold([1.0, count as f64], |[first, last], point| [point.x.min(first), point.x.max(last)]);
        let (before, after) = ((1.0 - half - ends[0] - 1e-9).ceil().max(0.0), (ends[1] - count as f64 - half - 1e-9).ceil().max(0.0));
        let slots = before + count as f64 + after - 1.0 + half * 2.0;
        // Where the category at this number stands on the axis, counted from 1.
        let category = |number: f64| (before + number - 1.0 + half) / slots;
        let gap = size * 0.5; let apart = if marks.is_some() { gap } else { gap * f64::from(look.name_distance()) / 100.0 };
        let categories_after = matches!(options.category_axis.label_position, Some(AxisLabelPosition::High)) != options.primary_axis.reverse.is_on();
        let values_after = match options.primary_axis.label_position { Some(AxisLabelPosition::High) => !options.category_axis.reverse.is_on(), Some(AxisLabelPosition::Low) => options.category_axis.reverse.is_on() && !xy, _ => false };

        // The radius of a bubble as a share of the shorter side of the plot.
        let largest = series.iter().filter_map(|entry| entry.bubble_sizes.as_ref()).flatten().copied().fold(0.0, f64::max);
        let bubble = |index: usize, point: usize| { let size = series[index].bubble_sizes.as_ref().and_then(|sizes| sizes.get(point)).copied().unwrap_or(0.0); if largest > 0.0 && size > 0.0 { 0.125 * (size / largest).sqrt() } else { 0.0 } };

        // The plot, its axis steps and the lines of its names depend on each other; the third round changes nothing any more.
        let mut plot = area;
        let mut wide = 0.0; for value in values.iter().copied() { wide = self.extent(&tick_text(value, code(ChartAxis::Primary)), false).max(wide); }
        let mut wide_across = 0.0; for value in across.iter().copied().filter(|_| xy) { wide_across = self.extent(&tick_text(value, &code_across), false).max(wide_across); }
        let mut state = None;
        for _ in 0..3 {
            let spacing = if horizontal { (wide + size).max(size * 2.0) } else { size * 1.7 };
            let length = if horizontal { plot.width() } else { plot.height() };
            let scale = Scale::new(&widened, from_zero(ChartAxis::Primary), kind.is_percent(), &options.primary_axis, length, spacing);
            let other = (!second.is_empty()).then(|| Scale::new(&second, from_zero(ChartAxis::Secondary), false, &options.secondary_axis, length, spacing));
            let ticks: Vec<String> = scale.ticks.iter().map(|value| tick_text(*value, code(ChartAxis::Primary))).collect();
            let mut column = 0.0; if !hidden(&options.primary_axis) { for text in &ticks { column = self.extent(text, false).max(column); } }
            wide = column;
            let mut far = 0.0; if let Some(other) = other.as_ref().filter(|_| !hidden(&options.secondary_axis)) { for value in &other.ticks { far = self.extent(&tick_text(*value, code(ChartAxis::Secondary)), false).max(far); } }
            let flat = xy.then(|| Scale::new(&across, false, false, &options.category_axis, plot.width(), (wide_across + size).max(size * 4.0)));
            let level: Vec<f64> = flat.iter().filter(|_| !hidden(&options.category_axis)).flat_map(|flat| &flat.ticks).map(|value| self.extent(&tick_text(*value, &code_across), false)).collect();
            wide_across = level.iter().copied().fold(0.0, f64::max);
            let mut next = area;
            let (below, beside) = if xy || hidden(&options.category_axis) { (Names { lines: vec![Vec::new(); count], every: 1 }, 0.0) }
                else if horizontal { self.names_beside(&names, plot.height() / slots, area.width()) }
                else { (self.names_below(&names, plot.width() / slots), 0.0) };
            if horizontal {
                if beside > 0.0 { if categories_after { next.right -= beside + apart; } else { next.left += beside + apart; } }
                if column > 0.0 { if values_after { next.top += line + gap * 0.7; } else { next.bottom -= line + gap * 0.7; } next.right -= column / 2.0 * f64::from(u8::from(!categories_after)); }
                if far > 0.0 { next.top += line + gap * 0.7; }
            } else {
                if column > 0.0 { if values_after { next.right -= column + gap; } else { next.left += column + gap; } next.top += line * 0.5; }
                if far > 0.0 { next.right -= far + gap; }
                let height = if xy && !hidden(&options.category_axis) { line } else { below.most() as f64 * line };
                if height > 0.0 { if categories_after { next.top += height + apart * 0.7; } else { next.bottom -= height + apart * 0.7; } }
                // So does half of the first and of the last number of a level axis.
                if let (Some(first), Some(last)) = (level.first(), level.last()) { let most = area.width() * 0.2; next.left = next.left.max(area.left + (first / 2.0).min(most)); next.right = next.right.min(area.right - (last / 2.0).min(most)); }
                // Half of the first and of the last name of an area chart lies beside the plot.
                if look.edge_to_edge() && !names.is_empty() { let half = self.extent(&names[0], false) / 2.0; next.left = next.left.max(area.left + half.min(area.width() * 0.1)); let half = self.extent(&names[count - 1], false) / 2.0; next.right = next.right.min(area.right - half.min(area.width() * 0.1)); }
            }
            // Labels at the ends of the longest marks need room beyond the plot.
            let (mut beyond, mut before): (f64, f64) = (0.0, 0.0);
            for index in 0..series.len() { let scale = if side(index) == ChartAxis::Secondary { other.as_ref().unwrap_or(&scale) } else { &scale }; for point in 0..count {
                let Some(label) = labelled(index, point).filter(|label| matches!(label.spot, Spot::OutsideEnd | Spot::Above)) else { continue; };
                let text = self.label_text(index, point); let marker = look.marker(actual(index), index, point).map_or(0.0, |size| size * POINT / 2.0);
                let need = if horizontal { self.extent(&text, label.bold) + gap } else { line + size * 0.2 + marker };
                let length = if horizontal { next.width() } else { next.height() };
                let end = scale.within(spans[index][point][1]);
                if falls(index, point) && label.spot == Spot::OutsideEnd { before = before.max(need - end * length); } else { beyond = beyond.max(need - (1.0 - end) * length); }
            } }
            // So does a bubble at the end of an axis: one that would leave the area of the chart moves in with the plot.
            if let Some(flat) = flat.as_ref().filter(|_| kind == ChartKind::Bubble) {
                let (width, height) = (next.width(), next.height()); let mut over = [0.0_f64; 4];
                for (index, entry) in entries.iter().enumerate() { let axis = if side(index) == ChartAxis::Secondary { other.as_ref().unwrap_or(&scale) } else { &scale }; for (point, at) in entry.points.iter().enumerate() {
                    let (x, y, radius) = (flat.at(at.x), axis.at(at.y), bubble(index, point) * width.min(height));
                    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) || radius == 0.0 { continue; }
                    let out = [(area.left - next.left - x * width + radius, 1.0 - x), (next.left + x * width + radius - area.right, x), (area.top - next.bottom + y * height + radius, y), (next.bottom - y * height + radius - area.bottom, 1.0 - y)];
                    for (over, (out, share)) in over.iter_mut().zip(out) { if out > 0.0 { *over = over.max(out / share.max(0.5)); } }
                } }
                next.left += over[0].min(width * 0.2); next.right -= over[1].min(width * 0.2); next.top += over[2].min(height * 0.2); next.bottom -= over[3].min(height * 0.2);
            }
            if horizontal { next.right -= beyond.min(next.width() * 0.4); next.left += before.min(next.width() * 0.4); } else { next.top += beyond.min(next.height() * 0.4); next.bottom -= before.min(next.height() * 0.4); }
            plot = next; state = Some((scale, other, ticks, below, flat));
        }
        let Some((scale, other, ticks, below, flat)) = state else { return Ok(()); };
        if below.every > 1 && kind.is_bar() { self.scene.warning(self.id, "CHART_LABEL_LAYOUT", format!("the names of the categories do not all fit at {size}px; the preview shows one in {}. Make the chart larger, shorten the names or use horizontal bars", below.every)); }

        let along = |point: usize, x: f64| {
            let at = flat.as_ref().map_or_else(|| category(point as f64 + 1.0), |flat| flat.at(x));
            if options.category_axis.reverse.is_on() && !xy { 1.0 - at } else { at }
        };
        let place = |along: f64, across: f64| if horizontal { (plot.left + across * plot.width(), plot.bottom - along * plot.height()) } else { (plot.left + along * plot.width(), plot.bottom - across * plot.height()) };
        let foot = scale.foot();
        if look.gridlines() { for value in &scale.ticks { let at = scale.at(*value); if (at - foot).abs() * plot.height() > 1.0 { self.rule(place(0.0, at), place(1.0, at), 0.12); } } }
        let outside = |axis: &Scale, values: &[f64]| values.iter().any(|value| !(-1e-9..=1.0 + 1e-9).contains(&axis.at(*value)));
        let clip = outside(&scale, &values) || other.as_ref().is_some_and(|other| outside(other, &second)) || flat.as_ref().is_some_and(|flat| outside(flat, &across));
        if clip { self.open_clip(plot); }
        // Office paints areas first, then bars, then lines and points.
        let mut order: Vec<usize> = (0..series.len()).collect();
        order.sort_by_key(|index| match actual(*index) { ChartKind::Area => 0, kind if kind.is_bar() => 1, _ => 2 });
        let mut groups: Vec<(ChartKind, ChartAxis, Vec<usize>)> = Vec::new();
        for index in 0..series.len() { match groups.iter_mut().find(|group| group.0 == actual(index) && group.1 == side(index)) { Some(group) => group.2.push(index), None => groups.push((actual(index), side(index), vec![index])) } }
        let axis_of = |index: usize| if side(index) == ChartAxis::Secondary { other.as_ref().unwrap_or(&scale) } else { &scale };
        // The width of a bar and where the first of its category starts, both as parts of the category axis.
        let bar = |index: usize| {
            let group = groups.iter().find(|group| group.2.contains(&index)).map_or(&[][..], |group| group.2.as_slice());
            let bars = if stack { 1 } else { group.len().max(1) }; let overlap = Look::overlap(actual(index), bars) / 100.0;
            let width = 1.0 / slots / (bars as f64 - (bars as f64 - 1.0) * overlap + marks.as_ref().map_or_else(|| look.gap(bars), |marks| marks.gap) / 100.0);
            let position = if stack { 0 } else { group.iter().position(|other| *other == index).unwrap_or(0) };
            let start = -(bars as f64 * width - (bars as f64 - 1.0) * overlap * width) / 2.0 + position as f64 * width * (1.0 - overlap);
            (start, width)
        };
        let bar_area = |index: usize, point: usize| {
            let (start, width) = bar(index); let axis = axis_of(index); let span = spans[index][point];
            let middle = category(point as f64 + 1.0); let turn = |at: f64| if options.category_axis.reverse.is_on() { 1.0 - at } else { at };
            let begin = if stack || axis.base.is_none() { axis.within(span[0]) } else { axis.foot() };
            let (first, last) = (place(turn(middle + start), begin), place(turn(middle + start + width), axis.within(span[1])));
            Area { left: first.0.min(last.0), top: first.1.min(last.1), right: first.0.max(last.0), bottom: first.1.max(last.1) }
        };
        for index in order.iter().copied() {
            let (kind, axis) = (actual(index), axis_of(index)); let entry = &entries[index];
            if let Some(marks) = &marks {
                let areas: Vec<_> = (0..count).map(|point| bar_area(index, point)).collect();
                self.draw_marks(marks, &areas, &|value| place(0.0, axis.within(value)).1);
                continue;
            }
            let points: Vec<(f64, f64)> = entry.points.iter().enumerate().map(|(point, at)| place(along(point, at.x), axis.at(at.y))).collect();
            if kind.is_bar() {
                for point in 0..count {
                    let area = bar_area(index, point);
                    let empty = if horizontal { area.right - area.left } else { area.bottom - area.top } < 0.01;
                    if !empty { let edge = stacked(kind).then(|| (Paint::solid(look.page()), 1.0)); self.path(&area.path(), Some(look.fill(kind, index, point)), edge, None); }
                }
            } else if kind == ChartKind::Area {
                // Office draws the outline of an area all around, along the axis and up both sides.
                let base = |point: (f64, f64)| (point.0, place(0.0, axis.foot()).1);
                let mut path = String::new(); for (at, point) in points.iter().enumerate() { let _ = write!(path, "{}{:.2} {:.2}", if at == 0 { 'M' } else { 'L' }, point.0, point.1); }
                if let (Some(last), Some(first)) = (points.last(), points.first()) { let _ = write!(path, "L{:.2} {:.2}L{:.2} {:.2}Z", base(*last).0, base(*last).1, base(*first).0, base(*first).1); }
                self.path(&path, Some(look.fill(kind, index, 0)), Some((Paint::solid(&series[index].color), 2.0)), None);
            } else if kind == ChartKind::Bubble {
                for (point, at) in points.iter().enumerate() { let radius = bubble(index, point); if radius > 0.0 { self.dot(*at, plot.width().min(plot.height()) * radius, look.fill(kind, index, point), true); } }
            } else {
                if kind != ChartKind::Scatter && count > 1 {
                    let mut path = String::new(); for (at, point) in points.iter().enumerate() { let _ = write!(path, "{}{:.2} {:.2}", if at == 0 { 'M' } else { 'L' }, point.0, point.1); }
                    self.path(&path, None, Some((look.stroke(index), 3.0)), None);
                }
                for (point, at) in points.iter().enumerate() { let marker = look.marker(kind, index, point).or((count == 1).then_some(7.0)); if let Some(marker) = marker { self.dot(*at, marker * POINT / 2.0, look.fill(kind, index, point), true); } }
            }
            for error in &entry.errors {
                let (from, to) = (place(along(error.index, error.lower.x), axis.within(error.lower.y)), place(along(error.index, error.upper.x), axis.within(error.upper.y)));
                self.rule(from, to, 0.6);
                for end in [from, to] { let level = (from.1 - to.1).abs() < (from.0 - to.0).abs(); if level { self.rule((end.0, end.1 - 4.0), (end.0, end.1 + 4.0), 0.6); } else { self.rule((end.0 - 4.0, end.1), (end.0 + 4.0, end.1), 0.6); } }
            }
            if let Some(trend) = &entry.trend {
                let position = |x: f64| flat.as_ref().map_or_else(|| { let at = category(x); if options.category_axis.reverse.is_on() { 1.0 - at } else { at } }, |flat| flat.at(x));
                let mut path = String::new(); for (at, point) in trend.points.iter().enumerate() { let (x, y) = place(position(point.x), axis.at(point.y)); let _ = write!(path, "{}{x:.2} {y:.2}", if at == 0 { 'M' } else { 'L' }); }
                self.path(&path, None, Some((Paint::solid(&series[index].color), 2.0)), Some("6 4"));
            }
        }
        if clip { self.close_clip(); }
        if !funnel { self.rule(place(0.0, foot), place(1.0, foot), 0.25); }

        // The texts of the axes come first: they have their place, and a data label keeps clear of them. The author can choose steps, or the base of
        // a logarithmic axis, whose numbers have no room beside each other.
        let widths: Vec<f64> = ticks.iter().map(|text| self.extent(text, false)).collect();
        let every = if horizontal { spread(&scale.ticks.iter().map(|value| place(0.0, scale.at(*value)).0).collect::<Vec<_>>(), &widths, size * 0.3) } else { 1 };
        for (value, text) in scale.ticks.iter().zip(&ticks).step_by(every) {
            if hidden(&options.primary_axis) { break; }
            let at = scale.at(*value);
            if horizontal { let (x, _) = place(0.0, at); self.write(text, x, if values_after { plot.top - gap * 0.7 - line / 2.0 } else { plot.bottom + gap * 0.7 + line / 2.0 }, Anchor::Middle, look.text_color(), false)?; }
            else { let (_, y) = place(0.0, at); let (x, anchor) = if values_after { (plot.right + gap, Anchor::Start) } else { (plot.left - gap, Anchor::End) }; self.write(text, x, y, anchor, look.text_color(), false)?; }
        }
        if let Some(other) = other.as_ref().filter(|_| !hidden(&options.secondary_axis)) { for value in &other.ticks {
            let text = tick_text(*value, code(ChartAxis::Secondary)); let (_, y) = place(0.0, other.at(*value)); self.write(&text, plot.right + gap, y, Anchor::Start, look.text_color(), false)?;
        } }
        // Names next to the axis follow it when it runs through the middle of the plot; at the edge they stay clear of the bars.
        let level = if options.category_axis.label_position == Some(AxisLabelPosition::NextTo) { foot } else if categories_after { 1.0 } else { 0.0 };
        if let Some(flat) = flat.as_ref().filter(|_| !hidden(&options.category_axis)) {
            let numbers: Vec<_> = flat.ticks.iter().map(|value| (tick_text(*value, &code_across), place(flat.at(*value), level))).collect();
            let widths: Vec<f64> = numbers.iter().map(|(text, _)| self.extent(text, false)).collect();
            let every = spread(&numbers.iter().map(|(_, at)| at.0).collect::<Vec<_>>(), &widths, size * 0.3);
            for (text, (x, y)) in numbers.iter().step_by(every) { self.write(text, *x, y + gap * 0.7 + line / 2.0, Anchor::Middle, look.text_color(), false)?; }
        }
        for (point, lines) in below.lines.iter().enumerate().step_by(below.every) {
            if lines.is_empty() { continue; }
            let (x, y) = place(along(point, 0.0), level);
            if horizontal { let (x, anchor) = if categories_after { (x + apart, Anchor::Start) } else { (x - apart, Anchor::End) }; self.block(lines, x, y, anchor, look.text_color())?; }
            else { let height = lines.len() as f64 * line; let middle = if categories_after { y - apart * 0.7 - height / 2.0 } else { y + apart * 0.7 + height / 2.0 }; self.block(lines, x, middle, Anchor::Middle, look.text_color())?; }
        }
        self.trend_texts(&entries, plot)?;

        for index in 0..series.len() { let (kind, axis) = (actual(index), axis_of(index)); for point in 0..count {
            let Some(label) = labelled(index, point) else { continue; };
            let text = self.label_text(index, point); if text.is_empty() { continue; }
            let width = self.extent(&text, label.bold); let half = line / 2.0;
            let value = spans[index][point][1];
            if kind.is_bar() {
                let area = bar_area(index, point); let middle = ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
                let down = falls(index, point) != axis.reverse;
                let center = match label.spot {
                    Spot::Center => middle,
                    Spot::InsideEnd if horizontal => (if down { area.left + gap * 0.6 + width / 2.0 } else { area.right - gap * 0.6 - width / 2.0 }, middle.1),
                    Spot::InsideEnd => (middle.0, if down { area.bottom - half - size * 0.1 } else { area.top + half + size * 0.1 }),
                    _ if horizontal => (if down { area.left - gap * 0.7 - width / 2.0 } else { area.right + gap * 0.7 + width / 2.0 }, middle.1),
                    _ => (middle.0, if down { area.bottom + half + size * 0.05 } else { area.top - half - size * 0.05 }),
                };
                // A label on a part has to fit it; Office would let it run over the edge. That of a funnel has an ink that also reads beside its bar.
                if !funnel && matches!(label.spot, Spot::Center | Spot::InsideEnd) && (width > area.width() + size * 0.3 || size * 0.95 > area.height()) { self.left_out += 1; continue; }
                self.put_label(&text, label, center, width)?;
            } else {
                // A point beyond the limits that the author gave the level axis does not show, and neither does its label.
                if flat.as_ref().is_some_and(|flat| outside(flat, &[entries[index].points[point].x])) { continue; }
                let at = place(along(point, entries[index].points[point].x), axis.within(value));
                let marker = look.marker(kind, index, point).map_or(1.5, |size| size * POINT / 2.0);
                // The labels at the two ends of an area move into the plot.
                let inside = |x: f64| x.clamp(plot.left + width / 2.0 + 3.0, (plot.right - width / 2.0 - 3.0).max(plot.left + width / 2.0 + 3.0));
                let center = match label.spot { Spot::Above => (at.0, at.1 - marker - half - size * 0.05), _ if kind == ChartKind::Area => (inside(at.0), (at.1 + place(0.0, axis.foot()).1) / 2.0), _ => at };
                self.put_label(&text, label, center, width)?;
            }
        } }
        Ok(())
    }

    /// The equations and coefficients of determination of the trend lines, in the upper right corner of the plot.
    fn trend_texts(&mut self, entries: &[PresentationSeries], plot: Area) -> Result<()> {
        let mut row = 0.0;
        for (entry, source) in entries.iter().zip(self.look.series) {
            let (Some(trend), Some(config)) = (&entry.trend, &source.trendline) else { continue; };
            let equation = config.display_equation.then(|| equation(config.kind, trend, &source.values));
            let fit = config.display_r_squared.then(|| trend.r_squared.map_or("R² undefined".into(), |value| format!("R² = {value:.0$}", if places(value) > 9 { 4 } else { places(value).max(4) })));
            for text in [equation, fit].into_iter().flatten() {
                let text = self.shorten(&text, plot.width()); let color = self.look.text_color();
                self.write(&text, plot.right, plot.top + (row + 0.6) * self.line(), Anchor::End, color, false)?; row += 1.0;
            }
        }
        Ok(())
    }

    fn open_clip(&mut self, area: Area) {
        let id = self.scene.identity(); let writer = &mut self.scene.writer;
        writer.start_element("defs"); writer.start_element("clipPath"); writer.write_attribute("id", &id);
        writer.start_element("path"); writer.write_attribute("d", &area.path()); writer.end_element(); writer.end_element(); writer.end_element();
        writer.start_element("g"); writer.write_attribute("clip-path", &format!("url(#{id})"));
    }

    fn close_clip(&mut self) { self.scene.writer.end_element(); }

    /// A pie or ring that starts at 12 o'clock and runs clockwise.
    fn round(&mut self, area: Area) -> Result<()> {
        let (look, size, line) = (self.look, self.size, self.line());
        let (kind, values) = (look.kind, &look.series[0].values);
        let total = values.iter().sum::<f64>(); if total <= 0.0 { return Ok(()); }
        let labels: Vec<_> = (0..values.len()).map(|point| look.label(kind, 0, point).filter(|_| values[point] > 0.0).map(|label| (label, self.label_text(0, point)))).collect();
        // Labels beside the pie take their room from its radius.
        let mut beside: f64 = 0.0; for (label, text) in labels.iter().flatten() { if label.spot == Spot::OutsideEnd { beside = beside.max(self.extent(text, label.bold)); } }
        let center = ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
        let radius = if beside > 0.0 { (area.width() / 2.0 - beside.min(area.width() * 0.3) - size * 0.6).min(area.height() / 2.0 - line - size * 0.2) } else { (area.width().min(area.height()) - 2.0) / 2.0 }.max(4.0);
        let hole = if kind == ChartKind::Doughnut { radius * 0.62 } else { 0.0 };
        let mut start = 0.0; let mut slices = Vec::new();
        for (point, value) in values.iter().enumerate() {
            let slice = Sector { center, hole, radius, from: start, to: start + value / total * TAU }; start = slice.to; slices.push(slice);
            if *value > 0.0 { self.path(&slice.path(), Some(look.fill(kind, 0, point)), Some((Paint::solid(look.page()), 2.0)), None); }
        }
        for (point, entry) in labels.into_iter().enumerate() {
            let Some((label, text)) = entry else { continue; };
            let width = self.extent(&text, label.bold); let slice = slices[point]; let angle = (slice.from + slice.to) / 2.0;
            if label.spot == Spot::OutsideEnd {
                // The box touches the circle with the side that faces it.
                let reach = (width / 2.0 * angle.sin().abs() + line / 2.0 * angle.cos().abs()) + size * 0.3;
                self.put_label(&text, label, slice.at(angle, radius + reach), width)?;
                continue;
            }
            let half = (width / 2.0, size * 0.45);
            let inside = |distance: f64| slice.holds(slice.at(angle, distance), half);
            let ring = (radius + hole) / 2.0;
            // The box of the label, with the space around the text, touches the circle from inside.
            let (side, end) = (half.0 + SLICE_INSET[0], half.1 + SLICE_INSET[1]);
            let edge = { let (sine, cosine) = (angle.sin().abs(), angle.cos().abs()); let along = side * sine + end * cosine; let aside = side * cosine - end * sine; (radius * radius - aside * aside).max(0.0).sqrt() - along };
            let distance = if hole > 0.0 { inside(ring).then_some(ring) } else if label.spot == Spot::Center { inside(radius / 2.0).then_some(radius / 2.0) } else { (0..8).map(|step| edge - radius * 0.05 * f64::from(step)).find(|distance| inside(*distance)) };
            match distance { Some(distance) => self.put_label(&text, label, slice.at(angle, distance), width)?, None => self.left_out += 1 }
        }
        Ok(())
    }

    fn radar(&mut self, area: Area) -> Result<()> {
        let (look, size, line) = (self.look, self.size, self.line()); let count = look.categories.len();
        let values: Vec<f64> = look.series.iter().flat_map(|entry| entry.values.iter().copied()).collect();
        let names: Vec<String> = look.categories.iter().map(|name| plain(name)).collect();
        let center = ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
        let radius = (area.height() / 2.0 - line * 1.4).min(area.width() * 0.3).max(4.0);
        let scale = Scale::new(&values, true, false, &look.options.primary_axis, radius, (size * 1.8).max(26.0));
        let at = |point: usize, distance: f64| { let angle = TAU * point as f64 / count as f64; (center.0 + distance * angle.sin(), center.1 - distance * angle.cos()) };
        let ring = |distances: &dyn Fn(usize) -> f64| { let mut path = String::new(); for point in 0..count { let (x, y) = at(point, distances(point)); let _ = write!(path, "{}{x:.2} {y:.2}", if point == 0 { 'M' } else { 'L' }); } path.push('Z'); path };
        if look.gridlines() { for value in scale.ticks.iter().filter(|value| scale.within(**value) > 0.0) { let path = ring(&|_| scale.within(*value) * radius); self.path(&path, None, Some((Paint::faint(look.ink(), 0.14), 1.0)), None); } }
        for (index, entry) in look.series.iter().enumerate() {
            let path = ring(&|point| scale.within(entry.values[point]) * radius);
            if look.kind == ChartKind::RadarFilled { self.path(&path, Some(look.fill(look.kind, index, 0)), Some((Paint::solid(&entry.color), 2.0)), None); }
            else {
                self.path(&path, None, Some((look.stroke(index), 3.0)), None);
                for point in 0..count { if let Some(marker) = look.marker(look.kind, index, point) { self.dot(at(point, scale.within(entry.values[point]) * radius), marker * POINT / 2.0, look.fill(look.kind, index, point), true); } }
            }
        }
        if look.options.primary_axis.label_position != Some(AxisLabelPosition::Hidden) { for value in &scale.ticks {
            let code = look.options.primary_axis.number_format.clone().unwrap_or_else(|| look.axis_format(ChartAxis::Primary).0);
            let y = center.1 - scale.within(*value) * radius; self.write(&shown(*value, Some(&code)).0, center.0 - size * 0.4, y, Anchor::End, look.text_color(), false)?;
        } }
        if look.options.category_axis.label_position != Some(AxisLabelPosition::Hidden) { for (point, name) in names.iter().enumerate() {
            let (x, y) = at(point, radius + size * 0.5); let lean = (x - center.0) / radius;
            let (anchor, room) = if lean > 0.15 { (Anchor::Start, area.right - x) } else if lean < -0.15 { (Anchor::End, x - area.left) } else { (Anchor::Middle, area.width()) };
            let lines = self.wrap(name, room, 2).unwrap_or_else(|| vec![self.shorten(name, room)]);
            let height = lines.len() as f64 * line / 2.0; let rise = (y - center.1) / radius;
            self.block(&lines, x, y + rise.clamp(-1.0, 1.0) * height, anchor, look.text_color())?;
        } }
        for index in 0..look.series.len() { for point in 0..count {
            let Some(label) = look.label(look.kind, index, point) else { continue; };
            // Office puts these labels on the outer side of their points.
            let text = self.label_text(index, point); let width = self.extent(&text, label.bold); let angle = TAU * point as f64 / count as f64;
            let reach = scale.within(look.series[index].values[point]) * radius + size * 0.45 + width / 2.0 * angle.sin().abs() + line / 2.0 * angle.cos().abs();
            self.put_label(&text, label, at(point, reach), width)?;
        } }
        Ok(())
    }
}

/// A slice of a pie or, with a hole, of a ring: clockwise from one angle to another, counted from 12 o'clock.
#[derive(Clone, Copy)]
struct Sector { center: (f64, f64), hole: f64, radius: f64, from: f64, to: f64 }

impl Sector {
    fn at(&self, angle: f64, radius: f64) -> (f64, f64) { (self.center.0 + radius * angle.sin(), self.center.1 - radius * angle.cos()) }

    fn path(&self) -> String {
        // A full circle has no start and end that an arc could tell apart; half of it at a time does.
        let half = (self.from + self.to) / 2.0; let arc = |radius: f64, target: f64, turn: u8| { let (x, y) = self.at(target, radius); format!("A{radius:.2} {radius:.2} 0 0 {turn} {x:.2} {y:.2}") };
        let (first, inner) = (self.at(self.from, self.radius), self.at(self.to, self.hole));
        if self.hole > 0.0 { format!("M{:.2} {:.2}{}{}L{:.2} {:.2}{}{}Z", first.0, first.1, arc(self.radius, half, 1), arc(self.radius, self.to, 1), inner.0, inner.1, arc(self.hole, half, 0), arc(self.hole, self.from, 0)) }
        else { format!("M{:.2} {:.2}L{:.2} {:.2}{}{}Z", self.center.0, self.center.1, first.0, first.1, arc(self.radius, half, 1), arc(self.radius, self.to, 1)) }
    }

    /// Whether a box with these half sides lies on the slice with all its corners.
    fn holds(&self, middle: (f64, f64), half: (f64, f64)) -> bool {
        [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].iter().all(|(x, y)| {
            let (x, y) = (middle.0 + x * half.0 - self.center.0, middle.1 + y * half.1 - self.center.1); let away = x.hypot(y); let turn = x.atan2(-y).rem_euclid(TAU);
            away <= self.radius + 1.0 && away >= self.hole - 1.0 && (self.to - self.from > TAU * 0.99 || turn >= self.from - 0.02 && turn <= self.to + 0.02)
        })
    }
}

/// The equation of a trend line in X, as Office writes it. The line was fitted to `(x - center) / scale`, or to the logarithm of X in its place, and
/// to the logarithm of Y where that is a straight line.
fn equation(kind: TrendlineKind, trend: &PresentationTrend, values: &[f64]) -> String {
    let (of_x, of_y) = (matches!(kind, TrendlineKind::Logarithmic | TrendlineKind::Power), matches!(kind, TrendlineKind::Exponential | TrendlineKind::Power));
    // What is far smaller than the values themselves is the rounding error of the calculation.
    let least = values.iter().map(|value| if of_y { value.ln().abs() } else { value.abs() }).fold(0.0, f64::max) * 1e-12;
    let factors: Vec<f64> = (0..trend.coefficients.len()).map(|power| {
        // (u - center)^n has u^power as often as there are ways to choose it.
        let mut ways = 1.0; let mut sum = 0.0;
        for (above, coefficient) in trend.coefficients[power..].iter().enumerate() {
            sum += coefficient * ways * (-trend.center / trend.scale).powi(above as i32);
            ways *= (power + above + 1) as f64 / (above + 1) as f64;
        }
        if sum.abs() > least { sum / trend.scale.powi(power as i32) } else { 0.0 }
    }).collect();
    if of_y {
        let ([start, rate], true) = (&factors[..], factors.first().is_some_and(|start| start.exp().is_finite())) else { return String::new() };
        let rate = coefficient(*rate); let rate = if of_x && rate.starts_with('-') { format!("({rate})") } else { rate };
        return if of_x { format!("y = {}x^{rate}", coefficient(start.exp())) } else { format!("y = {}e^({rate}x)", coefficient(start.exp())) };
    }
    let mut text = String::new();
    for (power, factor) in factors.iter().enumerate().rev() {
        let sign = match (text.is_empty(), *factor < 0.0) { (true, true) => "-", (true, false) => "", (false, true) => " - ", (false, false) => " + " };
        let of = match power { 0 => "", 1 if of_x => "ln(x)", 1 => "x", 2 => "x²", 3 => "x³", 4 => "x⁴", 5 => "x⁵", _ => "x⁶" };
        let _ = write!(text, "{sign}{}{of}", coefficient(factor.abs()));
    }
    if text.is_empty() { text } else { format!("y = {text}") }
}

/// A number of the equation of a trend line: four decimals or as many more as its first digits need, without zeros at the end.
fn coefficient(value: f64) -> String {
    if places(value) > 9 { return shown(value, Some("0.000E+00")).0; }
    format!("{value:.0$}", (places(value) + 3).max(4)).trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A name in one line: a line break inside it is a space to a chart label.
fn plain(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ") }

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(values: &[f64], options: &AxisOptions, zero: bool, length: f64) -> (f64, f64, Vec<f64>) { let scale = Scale::new(values, zero, false, options, length, 27.0); (scale.low, scale.high, scale.ticks) }

    #[test]
    fn a_value_axis_has_the_limits_and_steps_that_office_gives_it() {
        for (largest, high, step) in [(5.0, 6.0, 1.0), (4.5, 5.0, 0.5), (18.0, 20.0, 2.0), (20.0, 25.0, 5.0), (30.0, 35.0, 5.0), (100.0, 120.0, 20.0), (320.0, 350.0, 50.0)] {
            let (low, top, ticks) = axis(&[largest * 0.4, largest], &AxisOptions::default(), true, 350.0);
            assert_eq!((low, top), (0.0, high), "{largest}");
            assert!(ticks.windows(2).all(|pair| (pair[1] - pair[0] - step).abs() < 1e-9), "{largest}: {ticks:?}");
        }
        // However long the axis is, it has at most ten steps; a short one has fewer, so that its numbers do not touch.
        assert!(axis(&[31.0], &AxisOptions::default(), true, 4000.0).2.len() <= 11);
        assert!(axis(&[31.0], &AxisOptions::default(), true, 60.0).2.len() <= 4);
        // Values that lie close together far from zero get an axis that starts near them; bars always start at zero.
        assert!(axis(&[96.0, 100.0], &AxisOptions::default(), false, 350.0).0 > 80.0);
        assert_eq!(axis(&[96.0, 100.0], &AxisOptions::default(), true, 350.0).0, 0.0);
        let (low, high, ticks) = axis(&[-8.1, 12.4], &AxisOptions::default(), true, 350.0);
        assert!(low <= -8.1 && high >= 12.4 && ticks.contains(&0.0), "{low} {high} {ticks:?}");
    }

    #[test]
    fn equal_values_and_a_single_one_have_an_axis_from_zero() {
        let open = AxisOptions::default();
        for values in [&[5.0][..], &[5.0, 5.0, 5.0], &[0.3, 0.1 + 0.2]] { for zero in [true, false] {
            let (low, high, ticks) = axis(values, &open, zero, 400.0);
            assert!(low == 0.0 && high >= values[0] && ticks.len() > 3 && ticks[0] == 0.0, "{values:?}: {low} to {high}");
            let below: Vec<_> = values.iter().map(|value| -value).collect();
            assert_eq!(axis(&below, &open, zero, 400.0).0, -high, "values below zero have the same axis, turned over"); assert_eq!(axis(&below, &open, zero, 400.0).1, 0.0);
        } }
        assert_eq!(axis(&[0.0], &open, false, 400.0).0, 0.0);
        // Values that differ keep an axis of their own when they lie close together, below zero as above it.
        let (low, high, _) = axis(&[95.0, 100.0], &open, false, 400.0); let (under, over, _) = axis(&[-100.0, -95.0], &open, false, 400.0);
        assert!(low > 0.0 && (under, over) == (-high, -low), "{low} to {high} and {under} to {over}");
    }

    #[test]
    fn the_equation_of_a_trend_line_keeps_the_digits_of_small_numbers() {
        for (value, text) in [(0.0, "0"), (12.5, "12.5"), (1200.0, "1200"), (0.12345, "0.1235"), (-0.00001234, "-0.00001234"), (3.2e-11, "3.200E-11")] { assert_eq!(coefficient(value), text); }
    }

    #[test]
    fn the_equation_of_every_trend_line_is_one_in_x() {
        let shown = |kind: TrendlineKind, order: Option<u8>, xs: &[f64], values: &[f64]| {
            let series = [crate::model::ChartSeries { name: "Fitted".into(), values: values.to_vec(), color: "1976D2".into(), trendline: Some(serde_json::from_value(serde_json::json!({"kind":kind,"order":order})).unwrap()), ..Default::default() }];
            let categories: Vec<_> = xs.iter().map(f64::to_string).collect();
            let model = compute_chart_presentation(ChartKind::Scatter, &categories, &series, &Default::default()).unwrap();
            equation(kind, model.series[0].trend.as_ref().unwrap(), values)
        };
        let of = |formula: fn(f64) -> f64| { let xs = [1.0, 2.0, 3.0, 5.0, 8.0]; (xs, xs.map(formula)) };
        for (kind, order, formula, text) in [
            (TrendlineKind::Linear, None, (|x| 3.0 * x - 4.0) as fn(f64) -> f64, "y = 3x - 4"),
            (TrendlineKind::Linear, None, |_| 5.0, "y = 0x + 5"),
            (TrendlineKind::Polynomial, Some(2), |x| 2.0 * x * x - 3.0 * x + 1.5, "y = 2x² - 3x + 1.5"),
            (TrendlineKind::Polynomial, Some(3), |x| -0.5 * x * x * x + x, "y = -0.5x³ + 0x² + 1x + 0"),
            (TrendlineKind::Logarithmic, None, |x| 2.5 * x.ln() + 7.0, "y = 2.5ln(x) + 7"),
            (TrendlineKind::Exponential, None, |x| 3.0 * (0.25 * x).exp(), "y = 3e^(0.25x)"),
            (TrendlineKind::Exponential, None, |x| 3.0 * (-0.25 * x).exp(), "y = 3e^(-0.25x)"),
            (TrendlineKind::Power, None, |x| 4.0 * x.powf(1.5), "y = 4x^1.5"),
            (TrendlineKind::Power, None, |x| 4.0 / x.sqrt(), "y = 4x^(-0.5)"),
        ] { let (xs, values) = of(formula); assert_eq!(shown(kind, order, &xs, &values), text); }
    }

    #[test]
    fn numbers_beside_each_other_never_touch() {
        assert_eq!(spread(&[0.0, 50.0, 100.0, 150.0], &[20.0; 4], 5.0), 1);
        assert_eq!(spread(&[0.0, 50.0, 100.0, 150.0], &[60.0; 4], 5.0), 2);
        assert_eq!(spread(&[150.0, 100.0, 50.0, 0.0], &[120.0; 4], 5.0), 3, "from right to left as well");
        assert_eq!(spread(&[0.0, 1.0], &[90.0; 2], 5.0), 2, "one number is always left");
        assert_eq!(spread(&[], &[], 5.0), 1);
    }

    #[test]
    fn the_limits_and_steps_of_the_author_come_first() {
        let options = AxisOptions { min: Some(10.0), max: Some(50.0), major_unit: Some(20.0), ..Default::default() };
        assert_eq!(axis(&[12.0, 47.0], &options, true, 350.0), (10.0, 50.0, vec![10.0, 30.0, 50.0]));
        let log = AxisOptions { log_base: Some(10.0), ..Default::default() };
        assert_eq!(axis(&[3.0, 4200.0], &log, false, 350.0), (1.0, 10000.0, vec![1.0, 10.0, 100.0, 1000.0, 10000.0]));
        let whole = Scale::new(&[1.0], true, true, &AxisOptions::default(), 350.0, 27.0);
        assert_eq!((whole.low, whole.high, whole.ticks.len()), (0.0, 1.0, 11));
        assert_eq!(whole.at(0.25), 0.25);
    }

    #[test]
    fn names_break_between_words_and_not_before_closing_punctuation() {
        let breaks = |text: &str| text.char_indices().skip(1).filter(|(at, _)| breaks_before(text, *at)).map(|(at, _)| text[..at].to_owned()).collect::<Vec<_>>();
        assert_eq!(breaks("New York"), ["New "]);
        assert_eq!(breaks("on/off"), ["on/"]);
        assert_eq!(breaks("2026-04"), Vec::<String>::new(), "a date stays together");
        assert_eq!(breaks("検索（分）"), ["検", "検索"]);
        assert_eq!(breaks("データ"), ["デー"], "a long vowel mark stays with its letter");
        assert_eq!(breaks("第1期"), ["第", "第1"]);
    }
}
