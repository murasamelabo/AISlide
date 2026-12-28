//! What a chart leaves behind when it becomes one of another kind. `update_chart` and an edit that writes into the document itself
//! (`document::complete_writing`) both come here, so that a chart loses the same settings on either way.
use crate::{chart_style::own_labels, model::{chart_format::{takes_label_position, takes_trendline, AxisOptions, ChartOptions, DataLabels, ErrorBarDirection}, ChartKind, ChartSeries, Deck, Element}, Result};
use serde_json::Value;

/// A chart as it was before somebody gave it another kind.
pub(crate) struct Former {
    kind: ChartKind,
    series: Vec<ChartSeries>,
    options: ChartOptions,
    /// Its labels, and the value axis that is hidden for them, are the choice of its look.
    own: bool,
}

impl Former {
    pub fn of(kind: ChartKind, categories: &[String], series: &[ChartSeries], options: &ChartOptions) -> Self {
        Self { kind, series: series.to_vec(), options: options.clone(), own: options.style.is_some() && own_labels(kind, categories, series, options) }
    }

    /// Whether the chart was one of the kinds that take something and is none of them now.
    fn leaves(&self, takes: impl Fn(ChartKind) -> bool, kind: ChartKind) -> bool { takes(self.kind) && !takes(kind) }

    /// Takes out of the chart, which has this kind now, what the former kind had and the new one cannot have. What the look has chosen itself stays where
    /// `chart_style::follow` takes it back and chooses again. Which way the categories run is left to the look too.
    pub fn turn(&self, kind: ChartKind, series: &mut [ChartSeries], options: &mut ChartOptions) {
        if kind == self.kind { return; }
        for entry in series {
            if self.leaves(|kind| kind == ChartKind::Bubble, kind) { entry.bubble_sizes = None; }
            if self.leaves(|kind| kind == ChartKind::Combo, kind) { (entry.kind, entry.axis) = (None, None); }
            if self.leaves(takes_trendline, kind) { (entry.trendline, entry.error_bars) = (None, None); }
            // Error bars along the axis below need numbers there.
            if self.leaves(ChartKind::is_xy, kind) && entry.error_bars.as_ref().is_some_and(|errors| errors.direction == ErrorBarDirection::X) { entry.error_bars = None; }
        }
        if kind != ChartKind::Waterfall { options.waterfall_totals = None; }
        if kind != ChartKind::Histogram { options.histogram = None; }
        if kind != ChartKind::BoxWhisker { options.box_whisker = None; }
        if !matches!(kind, ChartKind::Treemap | ChartKind::Sunburst) { options.hierarchy = None; }
        // A sunburst has the levels of a treemap, but no names above its parts.
        if kind == ChartKind::Sunburst { if let Some(hierarchy) = &mut options.hierarchy { hierarchy.parent_labels = None; } }
        if kind.is_extended() {
            (options.primary_axis, options.secondary_axis, options.category_axis, options.data_labels) = Default::default();
            if let Some(style) = &mut options.style { style.series_title = None; }
            return;
        }
        let own = self.own && options.style.is_some() && options.data_labels == self.options.data_labels && options.primary_axis == self.options.primary_axis;
        if self.leaves(|kind| kind == ChartKind::Combo, kind) { options.secondary_axis = Default::default(); }
        if kind.is_polar() && !self.kind.is_polar() {
            (options.secondary_axis, options.category_axis) = Default::default();
            if !own { options.primary_axis = Default::default(); }
        }
        // The axis below points counts. The one below columns or a line names them.
        if self.leaves(ChartKind::is_xy, kind) {
            let axis = &mut options.category_axis;
            (axis.min, axis.max, axis.major_unit, axis.minor_unit, axis.log_base) = Default::default();
        }
        if kind.is_percent() != self.kind.is_percent() { recount(&mut options.primary_axis, &self.options.primary_axis); }
        if !own { relabel(kind, &mut options.data_labels, self.options.data_labels.as_ref()); }
    }

    /// The names of the settings that somebody had given the chart and `turn` has taken. What the look had chosen itself is none of them.
    pub fn left_out(&self, series: &[ChartSeries], options: &ChartOptions) -> Result<Vec<String>> {
        let mut had = self.options.clone();
        if self.own { (had.data_labels, had.primary_axis) = Default::default(); }
        if had.category_axis.reverse.is_on() == (had.style.is_some() && self.kind.is_horizontal()) { had.category_axis.reverse = Default::default(); }
        let mut lost = Vec::new();
        gone("", &serde_json::to_value(had)?, &serde_json::to_value(options)?, &mut lost);
        for (index, (had, entry)) in self.series.iter().zip(series).enumerate() { gone(&format!("series[{index}]"), &serde_json::to_value(had)?, &serde_json::to_value(entry)?, &mut lost); }
        Ok(lost)
    }
}

/// Takes the numbers off the axis of a chart that shows amounts instead of shares, or the other way round. Other numbers than the chart had were given
/// together with the new kind.
fn recount(axis: &mut AxisOptions, had: &AxisOptions) {
    fn leave<T: PartialEq>(now: &mut Option<T>, had: &Option<T>) { if now == had { *now = None; } }
    leave(&mut axis.min, &had.min); leave(&mut axis.max, &had.max); leave(&mut axis.log_base, &had.log_base);
    leave(&mut axis.major_unit, &had.major_unit); leave(&mut axis.minor_unit, &had.minor_unit); leave(&mut axis.number_format, &had.number_format);
}

/// Labels for another kind. Only a slice has a share of the whole. Labels that also tell the value or a name go on telling it, without the format of the
/// shares, and those of the shares alone go.
fn relabel(kind: ChartKind, given: &mut Option<DataLabels>, had: Option<&DataLabels>) {
    let Some(labels) = given else { return; };
    if labels.position.is_some_and(|position| !takes_label_position(kind, position)) { labels.position = None; }
    if !labels.show_percent || kind.is_polar() { return; }
    labels.show_percent = false;
    if labels.number_format.as_ref().is_some_and(|format| format.contains('%')) && had.is_some_and(|had| had.number_format == labels.number_format) { labels.number_format = None; }
    if !(labels.show_value || labels.show_category_name || labels.show_series_name) { *given = None; }
}

/// Collects the settings that a chart had and has no more, each with its path. The settings of an axis are named one by one, also where all of them go.
fn gone(path: &str, had: &Value, now: &Value, lost: &mut Vec<String>) {
    let Value::Object(fields) = had else {
        if had != now { lost.push(path.to_owned()); }
        return;
    };
    if now.is_null() && !path.ends_with("_axis") { lost.push(path.to_owned()); return; }
    for (name, value) in fields { gone(&if path.is_empty() { name.clone() } else { format!("{path}.{name}") }, value, &now[name.as_str()], lost); }
}

/// Whether the options of a call give this setting anew. A call gives an axis and the look field by field, and labels and data as a whole.
pub(crate) fn gives(options: &ChartOptions, setting: &str) -> bool {
    let place = match setting.split_once('.') { Some((group, _)) if !group.ends_with("_axis") && group != "style" => group, _ => setting };
    serde_json::to_value(options).is_ok_and(|value| value.pointer(&format!("/{}", place.replace('.', "/"))).is_some_and(|value| !value.is_null()))
}

/// `Former::turn` for every chart whose kind somebody has changed by writing into the document.
pub(crate) fn turn_written(before: &Deck, deck: &mut Deck) {
    fn visit(elements: &mut [Element], before: &[&Element]) {
        for element in elements {
            match element {
                Element::Chart { id, kind, series, options, .. } => {
                    let former = before.iter().find_map(|old| match old {
                        Element::Chart { id: name, kind: was, categories, series, options, .. } if name == id && was != kind => Some(Former::of(*was, categories, series, options)),
                        _ => None,
                    });
                    if let Some(former) = former { former.turn(*kind, series, options); }
                }
                Element::Group { children, .. } => visit(children, before),
                _ => {}
            }
        }
    }
    for slide in &mut deck.slides {
        if !crate::model::element_list(&slide.elements).iter().any(|element| matches!(element, Element::Chart { .. })) { continue; }
        let Some(before) = before.slides.iter().find(|old| old.id == slide.id) else { continue; };
        visit(&mut slide.elements, &crate::model::element_list(&before.elements));
    }
}
