//! The look of the `chartEx` kinds: waterfall, funnel, histogram, box and whisker, treemap and sunburst. Office reads these parts more strictly than
//! other charts, so the file gets only forms that Office writes itself: text formats, label switches, gap widths, lines and fills. There is no
//! marker in it: a chart whose text as a whole has the kind of format that the look writes is read as one that has the look.
use super::*;
use crate::{chart_extended::NS, native::A};

/// Values on the bars take the place of the value axis of a waterfall up to this many bars.
const DIRECT_STEPS: usize = 12;
/// What the fill of a box keeps of the color of its outline.
pub(crate) const BOX_FILL: f64 = 0.25;
/// The gap between the bars of a funnel, as a part of their height.
pub(crate) const FUNNEL_GAP: f64 = 0.06;
/// What a character of a number takes of the widest bar of a funnel, in the narrowest frame that a text size is chosen for. A bar can be narrower than
/// the number on it. The number then lies partly on the page, and the bars keep only this much of their color, so that one ink reads on both.
const CHARACTER: f64 = 0.024;
const FUNNEL_FILL: f64 = 0.5;
const FACES: [(&str, &str); 3] = [("latin", "+mn-lt"), ("ea", "+mn-ea"), ("cs", "+mn-cs")];

impl<'a> Look<'a> {
    /// Whether the steps of a waterfall and the branches of a hierarchy have colors of their own. A color given to the series is that of all of them.
    fn automatic(&self) -> bool { matches!(self.kind, ChartKind::Waterfall | ChartKind::Treemap | ChartKind::Sunburst) && self.series[0].color == ACCENTS[0] }

    pub fn total(&self, point: usize) -> bool { self.options.waterfall_totals.as_ref().is_some_and(|totals| totals.iter().any(|index| *index as usize == point)) }

    fn falling(&self, point: usize) -> bool { !self.total(point) && self.series[0].values[point] < 0.0 }

    /// The steps of a waterfall that have a fill of their own in the file.
    fn painted(&self) -> std::ops::Range<usize> { if self.kind == ChartKind::Waterfall && self.automatic() { 0..self.series[0].values.len() } else { 0..0 } }

    /// Whether the chart has steps that go down and need a color.
    pub(super) fn falls(&self) -> bool { self.painted().any(|point| self.falling(point)) }

    /// The colors of rises, falls and totals, the same as in the managed part: the first accent, the one that stands apart from it, and the ink of the
    /// page. By itself Office takes the first three accents, whatever they are, so that some themes show a green fall beside a red total.
    fn step_colors(&self) -> [&'a str; 3] {
        if self.automatic() { [ACCENTS[0], self.style.fall_color.as_deref().unwrap_or(ACCENTS[1]), self.ink()] } else { [self.series[0].color.as_str(); 3] }
    }

    /// The paint of one bar of a waterfall.
    pub fn step(&self, point: usize) -> Paint<'a> {
        let [rise, fall, total] = self.step_colors();
        Paint::solid(if self.total(point) { total } else if self.falling(point) { fall } else { rise })
    }

    /// The gap between the bars of a waterfall in percent of their width: they read as one run of steps and stand closer than other bars.
    pub fn step_gap(&self) -> f64 { if self.categories.len() <= 5 { 80.0 } else { 55.0 } }

    /// The paint of a branch of a hierarchy with all its parts.
    pub fn branch(&self, index: usize) -> Paint<'a> {
        if !self.automatic() { return Paint::solid(&self.series[0].color); }
        let (modulate, offset) = CYCLES[index / 6 % CYCLES.len()]; Paint { color: ACCENTS[index % 6], modulate, offset, alpha: 1.0 }
    }

    /// The fill of the marks that share the color of the series.
    pub fn body(&self) -> Paint<'a> {
        let (values, format) = (&self.series[0].values, self.label_format(ChartAxis::Primary));
        let widest = values.iter().copied().fold(0.0, f64::max);
        let narrow = self.kind == ChartKind::Funnel && values.iter().any(|value| *value < widest * CHARACTER * shown(*value, format.as_deref()).0.chars().count() as f64);
        Paint::faint(&self.series[0].color, if self.kind == ChartKind::BoxWhisker { BOX_FILL } else if narrow { FUNNEL_FILL } else { 1.0 })
    }

    /// The names of the branches in the order of the data, in which Office hands out the accents.
    fn branches(&self) -> Vec<&'a str> {
        let mut names: Vec<&str> = Vec::new();
        for name in self.options.hierarchy.iter().flat_map(|hierarchy| &hierarchy.paths).filter_map(|path| path.first()) { if !names.contains(&name.as_str()) { names.push(name); } }
        names
    }

    /// The branches of a treemap have their names in a banner unless the author wants them elsewhere.
    pub fn parent_labels(&self) -> Option<ParentLabelLayout> { self.options.hierarchy.as_ref().filter(|_| self.kind == ChartKind::Treemap).map(|hierarchy| hierarchy.parent_labels.unwrap_or(ParentLabelLayout::Banner)) }

    /// A legend is left where nothing else in the chart says what it lists: the only series of a funnel, a histogram or a box plot, and the branches of
    /// a treemap without labels for them. The steps of a waterfall show by their direction and their number what they are.
    pub(super) fn extended_legend(&self) -> LegendPosition {
        let told = match self.kind { ChartKind::Waterfall | ChartKind::Sunburst => true, ChartKind::Treemap => self.parent_labels() != Some(ParentLabelLayout::None), _ => false };
        if told { LegendPosition::Hidden } else { LegendPosition::Top }
    }

    /// The look's own legend starts at the left, where other charts have the name of their only series.
    pub fn legend_at_start(&self) -> bool { self.kind.is_extended() && self.options.legend.is_none() }

    /// What the legend lists. Office names the bars of a waterfall in its own language; the preview takes that of the chart.
    pub fn keys(&self) -> Vec<(String, Paint<'a>)> {
        if !self.kind.is_extended() { return Vec::new(); }
        let branches = self.branches();
        if !branches.is_empty() { return branches.into_iter().enumerate().map(|(index, name)| (name.to_owned(), self.branch(index))).collect(); }
        if self.kind != ChartKind::Waterfall { return vec![(self.series[0].name.clone(), if self.kind == ChartKind::Funnel { self.body() } else { Paint::solid(&self.series[0].color) })]; }
        let names = if self.east_asian() { ["増加", "減少", "合計"] } else { ["Increase", "Decrease", "Total"] };
        names.into_iter().zip(self.step_colors()).map(|(name, color)| (name.to_owned(), Paint::solid(color))).collect()
    }

    /// Whether a chart of these kinds shows its value axis.
    pub fn value_axis(&self) -> bool { !(self.kind == ChartKind::Waterfall && self.categories.len() <= DIRECT_STEPS) || self.style.gridlines == Some(true) }
    pub(super) fn extended_gridlines(&self) -> bool { self.style.gridlines.unwrap_or_else(|| self.value_axis()) }

    /// The labels on the marks: their place in the file, whether they name the category and whether they show its value.
    pub fn mark_labels(&self) -> Option<(Option<&'static str>, bool, bool)> {
        match self.kind {
            ChartKind::Waterfall if self.categories.len() <= DIRECT_STEPS => Some((Some("outEnd"), false, true)),
            ChartKind::Funnel => Some((None, false, true)),
            ChartKind::Treemap => Some((Some("inEnd"), true, true)),
            ChartKind::Sunburst => Some((Some("ctr"), true, false)),
            _ => None,
        }
    }

    /// The one color of the labels that lie on the bars of a funnel or on the parts of a hierarchy.
    pub fn part_ink(&self) -> &'a str { self.style.label_colors.as_ref().and_then(|colors| colors.first()).map_or("@lt1", String::as_str) }

    /// The ink for these labels: of the light and the dark one the one that reads better on the ground where it reads worst.
    pub(super) fn ink_on_parts(&self, theme: &Theme, background: &str) -> Option<String> {
        let mut grounds: Vec<String> = match self.kind {
            ChartKind::Treemap | ChartKind::Sunburst => (0..self.branches().len().min(6)).map(|index| self.branch(index).resolve(theme)).collect(),
            ChartKind::Funnel => vec![self.body().over(theme, background)],
            _ => return None,
        };
        if self.body().alpha < 1.0 { grounds.push(background.to_owned()); }
        let worst = |ink: &str| grounds.iter().map(|ground| contrast(ink, ground, theme)).fold(f64::INFINITY, f64::min);
        Some(if worst("@lt1") >= worst("@dk1") { "@lt1" } else { "@dk1" }.to_owned())
    }

    /// The text format, in both places where Office keeps it for these charts.
    pub fn write_extended_text(&self, writer: &mut XmlWriter, color: &str) {
        writer.start_element("cx:txPr"); empty(writer, "a:bodyPr", &[]); empty(writer, "a:lstStyle", &[]); writer.start_element("a:p"); writer.start_element("a:pPr");
        for (tag, language) in [("a:defRPr", None), ("a:endParaRPr", Some("ja-JP"))] {
            writer.start_element(tag); if let Some(language) = language { writer.write_attribute("lang", language); }
            writer.write_attribute("sz", &format!("{:.0}", self.style.text_size * 75.0)); writer.write_attribute("b", "0");
            Paint::solid(color).write(writer);
            for (tag, face) in FACES { empty(writer, &format!("a:{tag}"), &[("typeface", face)]); }
            writer.end_element(); if language.is_none() { writer.end_element(); }
        }
        writer.end_element(); writer.end_element();
    }

    /// The fill of the series, left out where its parts have colors of their own, the fills of the steps of a waterfall, and the labels.
    pub fn write_extended_series(&self, writer: &mut XmlWriter) {
        let color = &self.series[0].color; let (hierarchy, automatic) = (matches!(self.kind, ChartKind::Treemap | ChartKind::Sunburst), self.automatic());
        if !automatic || hierarchy {
            writer.start_element("cx:spPr");
            if !automatic { self.body().write(writer); }
            // The outline of a box also draws its median and its whiskers; between bins and parts it is a thin gap in the color of the page.
            match self.kind { ChartKind::BoxWhisker => write_line(writer, 19050, &Paint::solid(color), false), ChartKind::Histogram => write_line(writer, 9525, &Paint::solid(self.page()), false), _ if hierarchy => write_line(writer, 19050, &Paint::solid(self.page()), false), _ => {} }
            writer.end_element();
        }
        for point in self.painted() {
            writer.start_element("cx:dataPt"); writer.write_attribute("idx", &point.to_string());
            writer.start_element("cx:spPr"); self.step(point).write(writer); writer.end_element(); writer.end_element();
        }
        let Some((place, category, value)) = self.mark_labels() else { return; };
        writer.start_element("cx:dataLabels"); if let Some(place) = place { writer.write_attribute("pos", place); }
        if let Some(format) = self.label_format(ChartAxis::Primary).filter(|_| value) { empty(writer, "cx:numFmt", &[("formatCode", &format), ("sourceLinked", "0")]); }
        self.write_extended_text(writer, if self.kind == ChartKind::Waterfall { self.ink() } else { self.part_ink() });
        empty(writer, "cx:visibility", &[("seriesName", "0"), ("categoryName", if category { "1" } else { "0" }), ("value", if value { "1" } else { "0" })]);
        writer.end_element();
    }

    pub fn write_extended_axes(&self, writer: &mut XmlWriter) {
        let gap = match self.kind { ChartKind::Waterfall => self.step_gap() / 100.0, ChartKind::Histogram => 0.0, ChartKind::BoxWhisker => 1.0, ChartKind::Funnel => FUNNEL_GAP, _ => return };
        writer.start_element("cx:axis"); writer.write_attribute("id", "0");
        empty(writer, "cx:catScaling", &[("gapWidth", &gap.to_string())]); empty(writer, "cx:tickLabels", &[]);
        writer.start_element("cx:spPr"); if self.kind == ChartKind::Funnel { writer.start_element("a:ln"); empty(writer, "a:noFill", &[]); writer.end_element(); } else { write_line(writer, 9525, &Paint::faint(self.ink(), 0.25), false); } writer.end_element();
        self.write_extended_text(writer, self.text_color());
        writer.end_element();
        if self.kind == ChartKind::Funnel { return; }
        writer.start_element("cx:axis"); writer.write_attribute("id", "1"); if !self.value_axis() { writer.write_attribute("hidden", "1"); }
        empty(writer, "cx:valScaling", &[]);
        if self.gridlines() { writer.start_element("cx:majorGridlines"); writer.start_element("cx:spPr"); write_line(writer, 9525, &Paint::faint(self.ink(), 0.12), false); writer.end_element(); writer.end_element(); }
        empty(writer, "cx:tickLabels", &[]);
        let (format, linked) = self.axis_format(ChartAxis::Primary); if linked == "0" { empty(writer, "cx:numFmt", &[("formatCode", &format), ("sourceLinked", linked)]); }
        writer.start_element("cx:spPr"); writer.start_element("a:ln"); empty(writer, "a:noFill", &[]); writer.end_element(); writer.end_element();
        self.write_extended_text(writer, self.text_color());
        writer.end_element();
    }

    pub fn write_extended_legend(&self, writer: &mut XmlWriter) {
        let (place, align) = match self.legend() { LegendPosition::Hidden => return, LegendPosition::Top => ("t", if self.legend_at_start() { "min" } else { "ctr" }), LegendPosition::Bottom => ("b", "ctr"), LegendPosition::Left => ("l", "ctr"), LegendPosition::Right => ("r", "ctr"), LegendPosition::TopRight => ("r", "max") };
        writer.start_element("cx:legend"); for (name, value) in [("pos", place), ("align", align), ("overlay", "0")] { writer.write_attribute(name, value); }
        self.write_extended_text(writer, self.text_color());
        writer.end_element();
    }
}

/// Whether the parts of a chart take the accents of the theme one by one. They do so as long as its series has the first of them.
pub(crate) fn takes_accents(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions) -> bool { Look::of(kind, categories, series, options).is_some_and(|look| look.automatic()) }

/// The style of a `chartEx` chart, `None` when the text of the chart as a whole does not have the format that the look gives it: a size and a font for
/// each kind of script. The look writes the format in two places, and one of them is enough: another application may tidy up the other when it saves
/// the file. Somebody may choose another font there, which stays in the file, or a size beyond the range of the style, which is read as the nearest
/// one within it.
pub(crate) fn read_extended(root: Node<'_, '_>, read_color: fn(Node<'_, '_>, &str) -> String) -> Option<ChartStyle> {
    let format = |node: Node<'_, '_>| {
        let paragraph = child(node, NS, "txPr").and_then(|text| child(text, A, "p"))?;
        [child(paragraph, A, "pPr").and_then(|properties| child(properties, A, "defRPr")), child(paragraph, A, "endParaRPr")].into_iter().flatten().find_map(|format| {
            let faced = FACES.iter().all(|(tag, _)| child(format, A, tag).is_some_and(|font| font.attribute("typeface").is_some()));
            let written = format.attribute("sz").filter(|_| faced)?;
            let exact = written.parse::<f64>().ok().filter(|size| size.is_finite())? / 75.0;
            // The file holds whole hundredths of a point. A size with one decimal, as people give it, comes back as it was.
            let short = (exact * 10.0).round() / 10.0;
            let size = if format!("{:.0}", short * 75.0) == written { short } else { exact };
            Some((size.clamp(8.0, 40.0), read_color(format, "@dk2")))
        })
    };
    let (text_size, color) = format(root).filter(|_| looked_at())?;
    let labels = root.descendants().find(|node| node.has_tag_name((NS, "dataLabels"))).and_then(format);
    Some(ChartStyle { text_size, text_color: Some(color).filter(|color| color != "@dk2"), label_colors: labels.map(|(_, ink)| vec![ink]), ..Default::default() })
}

/// The fill that the file gives a single bar or part: its number, and its color unless the fill is more than a plain color.
pub(crate) type Fill = (usize, Option<String>);

pub(crate) fn read_fills(series: Node<'_, '_>, read_color: fn(Node<'_, '_>, &str) -> String) -> Vec<Fill> {
    let elements = |node: Node<'_, '_>| node.descendants().filter(|node| node.is_element()).count();
    // The shape properties, the fill in them and the color in that.
    let plain = |point: Node<'_, '_>| child(point, NS, "spPr").filter(|shape| elements(*shape) == 3 && child(*shape, A, "solidFill").is_some()).map(|shape| read_color(shape, ACCENTS[0]));
    let mut fills: Vec<Fill> = series.children().filter(|node| node.has_tag_name((NS, "dataPt"))).map(|point| (point.attribute("idx").and_then(|index| index.parse().ok()).unwrap_or(usize::MAX), plain(point))).collect();
    fills.sort_by_key(|(point, _)| *point);
    fills
}

/// Says so where single bars or parts of an opened chart have fills that the look would not give them: the preview does not show these.
pub(crate) fn check_fills(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions, fills: &[Fill]) {
    let own = Look::of(kind, categories, series, options).map_or_else(Vec::new, |look| look.painted().map(|point| (point, Some(look.step(point).color.to_owned()))).collect());
    if own != fills { LOST.with_borrow_mut(|messages| messages.push("Some bars or parts have other colors in the file than the preview shows. The file keeps them".into())); }
}

/// Takes out of a reopened chart what the look chooses by itself, so that it equals the chart that was saved. `lines` says whether the file has gridlines.
pub(crate) fn settle_extended(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &mut ChartOptions, lines: bool, fills: &[Fill]) {
    let Some(look) = Look::of(kind, categories, series, options) else { return; };
    let (usual, none, fall) = (look.extended_gridlines(), look.extended_legend() == LegendPosition::Hidden, look.painted().find(|point| look.falling(*point)));
    // The reader leaves a legend open that stands where the look puts its own. A look without a legend has none there, so somebody has added it.
    options.legend = match options.legend { Some(LegendPosition::Hidden) if none => None, None if none => Some(LegendPosition::Top), legend => legend };
    let marked = matches!(kind, ChartKind::Funnel | ChartKind::Treemap | ChartKind::Sunburst);
    let Some(style) = options.style.as_mut() else { return; };
    if !marked { style.label_colors = None; }
    if usual != lines && !marked { style.gridlines = Some(lines); }
    style.fall_color = fills.iter().find(|(point, _)| Some(*point) == fall).and_then(|(_, color)| color.clone());
}
