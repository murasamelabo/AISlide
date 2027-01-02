use crate::{composition::PicturePlace, data_report::SourceBinding, document::Document, graphs::{GraphDirection, GraphEdge, GraphIcon, GraphLayoutGroup, GraphLayoutNode}, limits::CapacityProfile, model::{Deck, Slide, Element, Issue, ChartKind, ChartSeries, ChartOptions, element_list, valid_text, validate_deck, validate_rows}, parts::{state::PartInstance, PartData}, report_design::line_ids, setup::Setup, sources::SourceDocument, Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportInput {
    #[schemars(length(min = 1, max = 120))]
    pub title: String,
    #[schemars(length(max = 200))]
    pub subtitle: String,
    #[schemars(length(max = 80))]
    pub period: String,
    #[schemars(length(max = 1200))]
    pub source: String,
    #[schemars(length(min = 1, max = 128))]
    pub sections: Vec<Section>,
}

/// One slide of a report. The layout says which of the other fields the slide shows. `items`, `highlight`, `part`, `graph` and `image` need a design:
/// the fixed layouts have no place for them.
///
/// The JSON schema of a report is what `generation` asks a model for. It leaves out what only a design takes.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// What the section is known by in a changed report, whatever it says and wherever it stands then (`ids`). Without one it is new.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[schemars(skip)]
    pub id: String,
    #[schemars(length(max = 100))]
    pub title: String,
    pub layout: Layout,
    #[serde(default)]
    #[schemars(length(max = 4))]
    pub body: Vec<String>,
    #[serde(default)]
    pub metrics: Vec<Metric>,
    #[serde(default)]
    pub rows: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<ReportChart>,
    /// Cards, steps, dated events, chapters, findings or next steps, whatever the layout makes of them. With items, `body` is the message below them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(skip)]
    pub items: Vec<ReportItem>,
    /// What the slide is about, counted from 0: a column of the table, a category of the chart or an event of the timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub highlight: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub part: Option<ReportPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub graph: Option<ReportGraph>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub image: Option<ReportImage>,
    /// Where the content of this slide comes from, shown at its foot in place of the title of the report.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[schemars(length(max = 180))]
    pub source: String,
    /// What the speaker says. Without it the notes repeat `body`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[schemars(skip)]
    pub notes: String,
}

impl Section {
    /// A section with nothing but its title.
    pub fn new(title: impl Into<String>, layout: Layout) -> Self {
        Self { id: String::new(), title: title.into(), layout, body: Vec::new(), metrics: Vec::new(), rows: Vec::new(), chart: None, items: Vec::new(), highlight: None, part: None, graph: None, image: None, source: String::new(), notes: String::new() }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportItem {
    /// As that of a section. No two sections, items and metrics of a report have the same.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// When: the date of an event or of a next step, the time of a chapter.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<GraphIcon>,
}

/// A diagram of the part catalog with its data.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportPart { pub preset: String, pub data: PartData }

/// Boxes and the arrows between them, arranged along the arrows for the room that they get. With `columns` they fill a grid in the order they are
/// given.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportGraph {
    pub nodes: Vec<GraphLayoutNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<GraphDirection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<GraphLayoutGroup>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportImage {
    pub base64: String,
    pub mime_type: String,
    /// What the picture shows, for readers who do not see it. On a slide that opens, divides or closes the deck it may be empty: the picture is there for
    /// the mood alone then.
    pub alt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
    /// Where the picture of a cover, a section, a statement, a quote or a closing section stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<PicturePlace>,
    /// The point of such a picture that stays in view where it is cut to its frame, in parts of its width and its height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<[f64; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportChart {
    pub kind: ChartKind, pub categories: Vec<String>, pub series: Vec<ChartSeries>,
    #[serde(default, skip_serializing_if = "ChartOptions::says_nothing")]
    pub options: ChartOptions,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    Cover, Metrics, Table, Columns, Statement, Chart, Process,
    #[schemars(skip)] Section, #[schemars(skip)] Agenda, #[schemars(skip)] Quote, #[schemars(skip)] Timeline, #[schemars(skip)] Image, #[schemars(skip)] Diagram, #[schemars(skip)] Closing,
}

impl Layout {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Cover => "cover", Self::Metrics => "metrics", Self::Table => "table", Self::Columns => "columns", Self::Statement => "statement", Self::Chart => "chart", Self::Process => "process",
            Self::Section => "section", Self::Agenda => "agenda", Self::Quote => "quote", Self::Timeline => "timeline", Self::Image => "image", Self::Diagram => "diagram", Self::Closing => "closing",
        }
    }

    /// The name with its article, as in `an agenda`.
    fn named(self) -> String { format!("{} {}", if matches!(self, Self::Agenda | Self::Image) { "an" } else { "a" }, self.name()) }

    /// Whether the slide opens, divides or closes the deck, or has one sentence, and can have a picture for that.
    pub(crate) fn staged(self) -> bool { matches!(self, Self::Cover | Self::Section | Self::Statement | Self::Quote | Self::Closing) }

    /// Whether the layout is there without a design.
    pub(crate) fn fixed(self) -> bool { matches!(self, Self::Cover | Self::Metrics | Self::Table | Self::Columns | Self::Statement | Self::Chart | Self::Process) }

    /// How many items the layout takes, if any, and how long their labels and details may be.
    fn items(self) -> Option<([usize; 2], [usize; 2])> {
        Some(match self {
            Self::Columns | Self::Process => ([2, 6], [80, 240]),
            Self::Chart | Self::Image => ([1, 4], [80, 240]),
            Self::Closing => ([2, 4], [80, 240]),
            Self::Agenda => ([2, 7], [60, 120]),
            Self::Timeline => ([2, 8], [40, 100]),
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    /// As that of an item.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[schemars(skip)]
    pub id: String,
    pub label: String, pub value: String,
    /// What the number is compared with, or what it counts.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[schemars(skip)]
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub icon: Option<GraphIcon>,
}

#[derive(Debug, Serialize)]
pub struct CompiledReport {
    pub deck: Deck,
    pub issues: Vec<Issue>,
    /// The definitions of the diagrams in the deck. A document that is made with them can change such a diagram as a whole.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartInstance>,
    /// Whether the slides have the plain arrangement only because a text has no room in the changed layouts of the design.
    #[serde(skip)]
    pub(crate) cramped: bool,
}

/// The slides of a new report, and the report itself as its document is to keep it: each section, item and metric has an ID, and the pictures that the slides show
/// are named by their hash (`report_pictures`).
#[derive(Debug, Serialize)]
pub struct NewReport { #[serde(flatten)] pub compiled: CompiledReport, pub report: ReportInput }

/// A new report as a document, with the definitions of its diagrams, and what the compiler has to say about it.
#[derive(Serialize)]
pub struct ReportDocument { pub document: Document, pub issues: Vec<Issue> }

impl CompiledReport {
    /// The document of these slides, of the report that they show, and of the files that it was made from with the links to their cells.
    pub fn into_document(self, id: String, report: ReportInput, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, profile: CapacityProfile) -> Result<ReportDocument> {
        Ok(ReportDocument { document: crate::document::create_with_parts(id, self.deck, self.parts, sources, bindings, Some(report), profile)?, issues: self.issues })
    }
}

const INK: &str = "202525";
const MUTED: &str = "586563";
const TEAL: &str = "087F73";
const CORAL: &str = "CF5847";
const PALE: &str = "EAF3EF";

fn text(id: &str, bounds: [f64; 4], value: &str, size: f64, color: &str, bold: bool) -> Element {
    Element::Text { visual: None, id: id.into(), x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3], text: value.into(), font_size: size, color: color.into(), bold, format: Default::default() }
}

fn rect(id: &str, bounds: [f64; 4], fill: &str) -> Element {
    Element::Rect { visual: None, id: id.into(), x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3], fill: fill.into() }
}

/// The ground of what a fixed layout sets apart.
fn ground(id: &str, bounds: [f64; 4]) -> Element { crate::composition_blocks::area(id.into(), bounds, (PALE, None), 10.0, None, 16.0) }

/// `text` that does not stand at the top of its frame.
fn placed(id: &str, bounds: [f64; 4], value: &str, size: f64, bold: bool, vertical: crate::model::VerticalAlign) -> Element {
    let mut element = text(id, bounds, value, size, INK, bold);
    if let Element::Text { format, .. } = &mut element { format.vertical = vertical; }
    element
}

fn validate_text_at(value: &str, limit: usize, path: &str) -> Result<()> {
    valid_text(value, limit).map_err(|error| match error {
        Error::Limit(message) => Error::Limit(format!("{path}: {message}; actual={} Unicode scalars, limit={limit}", value.chars().count())),
        Error::Invalid(message) => Error::Invalid(format!("{path}: {message}")),
        other => other,
    })
}

pub(crate) fn validate_header(report: &ReportInput) -> Result<()> {
    validate_text_at(&report.title, 120, "report.title")?;
    validate_text_at(&report.subtitle, 200, "report.subtitle")?;
    validate_text_at(&report.period, 80, "report.period")?;
    validate_text_at(&report.source, 1200, "report.source")?;
    if report.title.trim().is_empty() || report.sections.is_empty() || report.sections.len() > crate::limits::LARGE.slides {
        return Err(Error::Invalid(format!("a title and 1-{} sections are required", crate::limits::LARGE.slides)));
    }
    Ok(())
}

pub(crate) fn validate_section(index: usize, section: &Section) -> Result<()> {
    let path = format!("report.sections[{index}]");
    validate_text_at(&section.title, 100, &format!("{path}.title"))?;
    if section.body.len() > 4 { return Err(Error::Limit(format!("{path}.body: actual={} blocks, limit=4", section.body.len()))); }
    if section.metrics.len() > 4 { return Err(Error::Limit(format!("{path}.metrics: actual={} metrics, limit=4", section.metrics.len()))); }
    let steps = section.layout == Layout::Process && section.items.is_empty();
    if steps && section.body.len() < 2 { return Err(Error::Invalid(format!("{path}.body: process requires 2-4 steps; actual={}", section.body.len()))); }
    let body_limit = if steps { 80 } else { 240 };
    for (body_index, body) in section.body.iter().enumerate() {
        validate_text_at(body, body_limit, &format!("{path}.body[{body_index}]")).map_err(|error| match error {
            Error::Limit(message) if steps => Error::Limit(format!("{message}; shorten the step, or give the steps as items, each with a label and a detail of up to 240")),
            error => error,
        })?;
    }
    for (metric_index, metric) in section.metrics.iter().enumerate() {
        validate_text_at(&metric.label, 48, &format!("{path}.metrics[{metric_index}].label"))?;
        validate_text_at(&metric.value, 20, &format!("{path}.metrics[{metric_index}].value"))?;
        validate_text_at(&metric.detail, 120, &format!("{path}.metrics[{metric_index}].detail"))?;
    }
    if !section.rows.is_empty() { validate_rows(&section.rows)?; }
    if let Some(chart) = &section.chart { crate::model::chart_format::require_one_line(&format!("{path}.chart"), crate::model::chart_format::labels(&chart.categories, &chart.series, &chart.options))?; }
    validate_items(&path, section)?;
    validate_highlight(&path, section)?;
    validate_visual(&path, section)?;
    validate_text_at(&section.source, 180, &format!("{path}.source"))?;
    if section.source.contains('\n') { return Err(Error::Invalid(format!("{path}.source: the source is one line at the foot of the slide"))); }
    validate_text_at(&section.notes, 4000, &format!("{path}.notes"))
}

fn validate_items(path: &str, section: &Section) -> Result<()> {
    let (name, count) = (section.layout.named(), section.items.len());
    let Some(([least, most], [label, detail])) = section.layout.items() else {
        return if count == 0 { Ok(()) } else { Err(Error::Invalid(format!("{path}.items: {name} section shows no items; columns, process, timeline, agenda, chart, image and closing sections do"))) };
    };
    if count == 0 { return if section.layout == Layout::Timeline { Err(Error::Invalid(format!("{path}.items: a timeline requires {least}-{most} items, each with its date"))) } else { Ok(()) }; }
    if !(least..=most).contains(&count) { return Err(Error::Limit(format!("{path}.items: {name} section takes {least}-{most} items; actual={count}"))); }
    for (index, item) in section.items.iter().enumerate() {
        let path = format!("{path}.items[{index}]");
        validate_text_at(&item.label, label, &format!("{path}.label"))?;
        if item.label.trim().is_empty() { return Err(Error::Invalid(format!("{path}.label: an item requires a label"))); }
        validate_text_at(&item.detail, detail, &format!("{path}.detail"))?;
        validate_text_at(&item.date, 16, &format!("{path}.date"))?;
        match section.layout {
            Layout::Timeline if item.date.trim().is_empty() => return Err(Error::Invalid(format!("{path}.date: an event of a timeline requires its date; steps without dates belong into a process section"))),
            Layout::Timeline | Layout::Agenda | Layout::Closing => {}
            _ if !item.date.is_empty() => return Err(Error::Invalid(format!("{path}.date: {name} section shows no dates; timeline, agenda and closing sections do"))),
            _ => {}
        }
    }
    Ok(())
}

fn validate_highlight(path: &str, section: &Section) -> Result<()> {
    let Some(index) = section.highlight else { return Ok(()); };
    let (what, count) = match (section.layout, &section.chart) {
        (Layout::Table, _) => ("columns", section.rows.first().map_or(0, Vec::len)),
        (Layout::Timeline, _) => ("items", section.items.len()),
        (Layout::Chart | Layout::Metrics, Some(chart)) => {
            if chart.options.style.as_ref().is_some_and(|style| style.highlight.is_some()) { return Err(Error::Invalid(format!("{path}.highlight: chart.options.style.highlight says it too; give one of the two"))); }
            ("categories", chart.categories.len())
        }
        _ => return Err(Error::Invalid(format!("{path}.highlight: it names a column of a table, a category of a chart or an event of a timeline; {} section has none", section.layout.named()))),
    };
    if index >= count { return Err(Error::Invalid(format!("{path}.highlight: {index} is not one of the {count} {what}, which are counted from 0"))); }
    if section.layout == Layout::Table && index == 0 { return Err(Error::Invalid(format!("{path}.highlight: column 0 names the rows; name one of the columns 1-{} behind it", count - 1))); }
    Ok(())
}

fn validate_visual(path: &str, section: &Section) -> Result<()> {
    let name = section.layout.named();
    match (section.layout, section.part.is_some(), section.graph.is_some()) {
        (Layout::Diagram, false, false) => return Err(Error::Invalid(format!("{path}: a diagram section requires part (a preset of the part catalog with its data) or graph (nodes and edges)"))),
        (Layout::Diagram, true, true) => return Err(Error::Invalid(format!("{path}: a diagram section shows part or graph, not both"))),
        (Layout::Diagram, ..) => {}
        (_, true, _) => return Err(Error::Invalid(format!("{path}.part: {name} section shows no diagram; use the layout diagram"))),
        (_, _, true) => return Err(Error::Invalid(format!("{path}.graph: {name} section shows no diagram; use the layout diagram"))),
        _ => {}
    }
    match (&section.image, section.layout == Layout::Image) {
        (None, true) => Err(Error::Invalid(format!("{path}.image: an image section requires a picture"))),
        (Some(image), false) if section.layout.staged() => {
            validate_text_at(&image.alt, 500, &format!("{path}.image.alt"))?;
            if !image.caption.is_empty() { return Err(Error::Invalid(format!("{path}.image.caption: {name} section shows no caption; name the source of the picture in source or in notes"))); }
            if image.focus.is_some_and(|focus| focus.iter().any(|value| !(0.0..=1.0).contains(value))) { return Err(Error::Invalid(format!("{path}.image.focus: it is a point in parts of the width and the height of the picture, each from 0 to 1"))); }
            Ok(())
        }
        (Some(_), false) => Err(Error::Invalid(format!("{path}.image: {name} section shows no picture; use the layout image, or put it on a cover, section, statement, quote or closing section"))),
        (Some(image), true) => {
            if image.arrangement.is_some() || image.focus.is_some() { return Err(Error::Invalid(format!("{path}.image: arrangement and focus are for the picture of a cover, section, statement, quote or closing section; an image section arranges its picture by its form"))); }
            validate_text_at(&image.alt, 500, &format!("{path}.image.alt"))?;
            if image.alt.trim().is_empty() { return Err(Error::Invalid(format!("{path}.image.alt: say what the picture shows"))); }
            validate_text_at(&image.caption, 200, &format!("{path}.image.caption"))
        }
        _ => Ok(()),
    }
}

/// Checks a report that a document keeps. A slide of a design takes more than the fixed layouts do, so compiling is no check of it.
pub(crate) fn validate(report: &ReportInput) -> Result<()> {
    validate_header(report)?;
    crate::ids::check_report(report)?;
    for (index, section) in report.sections.iter().enumerate() {
        validate_section(index, section)?;
        match section.layout {
            Layout::Metrics if section.metrics.is_empty() => return Err(Error::Invalid("metrics layout requires metrics".into())),
            Layout::Table => validate_rows(&section.rows)?,
            Layout::Columns if section.body.is_empty() && section.items.is_empty() => return Err(Error::Invalid("columns layout requires body blocks".into())),
            Layout::Chart if section.chart.is_none() => return Err(Error::Invalid("chart layout requires chart data".into())),
            _ => {}
        }
        if let (Layout::Chart, Some(chart)) = (section.layout, &section.chart) {
            // A color that the author left out is chosen whenever the slides are made.
            let mut series = chart.series.clone();
            crate::chart_style::fill_colors(&mut series, &Default::default());
            crate::model::chart_format::validate(chart.kind, &chart.categories, &series, &ChartOptions { style: None, ..chart.options.clone() })?;
        }
    }
    Ok(())
}

/// Refuses what only a design has a place for.
fn require_fixed(index: usize, section: &Section) -> Result<()> {
    beyond_fixed(index, section).map_or(Ok(()), |what| Err(Error::Invalid(format!("{what} needs a design; set design_preset, for example public, minimal or trust"))))
}

/// What a section has that the fixed places of a report without a design have no room for.
pub(crate) fn beyond_fixed(index: usize, section: &Section) -> Option<String> {
    let path = format!("report.sections[{index}]");
    Some(if !section.layout.fixed() { format!("{path}.layout: {} section", section.layout.named()) }
        else if !section.items.is_empty() { format!("{path}.items: a list of items") }
        else if section.highlight.is_some() { format!("{path}.highlight: a highlight") }
        else if section.image.is_some() { format!("{path}.image: a picture") }
        else if let Some(metric) = section.metrics.iter().position(|metric| !metric.detail.is_empty() || metric.icon.is_some()) { format!("{path}.metrics[{metric}]: a metric with a detail or an icon") }
        else { return None; })
}

/// Names the content of a section that its slide does not show.
pub(crate) fn unused(index: usize, section: &Section, designed: bool) -> Vec<Issue> {
    let (path, name, mut issues) = (format!("report.sections[{index}]"), section.layout.named(), Vec::new());
    let mut left_out = |field: &str, advice: &str| issues.push(Issue { severity: "warning".into(), code: "SECTION_FIELD_UNUSED".into(), message: format!("{path}.{field} is not on the slide: {name} section does not show it; {advice}") });
    if !section.metrics.is_empty() && section.layout != Layout::Metrics { left_out("metrics", "give it a metrics section of its own"); }
    if !section.rows.is_empty() && section.layout != Layout::Table { left_out("rows", "give it a table section of its own"); }
    if section.chart.is_some() && !(section.layout == Layout::Chart || designed && section.layout == Layout::Metrics) { left_out("chart", "give it a chart section of its own"); }
    if section.layout == Layout::Cover && section.body.len() > 1 { left_out("body[1]", "a cover shows the first line of the body"); }
    let colored = section.chart.as_ref().filter(|_| designed && matches!(section.layout, Layout::Chart | Layout::Metrics)).and_then(|chart| chart.series.iter().position(|series| !series.color.is_empty() && !series.color.starts_with('@')));
    if designed && !section.source.trim().is_empty() && (section.layout == Layout::Cover || crate::report_design::stands_alone(section)) { left_out("source", "only the notes name it, for slides that open, divide or end a deck have no line at their foot"); }
    if matches!(section.layout, Layout::Agenda | Layout::Timeline) && section.items.iter().any(|item| item.icon.is_some()) { left_out("items[].icon", "columns, process, chart, image and closing sections do"); }
    if let Some(ReportPart { data: data @ PartData::Diagram { graph }, .. }) = &section.part {
        let shown = |own: &str| !graph.show_title || own.trim().is_empty() || own.split_whitespace().eq(section.title.split_whitespace());
        let hidden: Vec<String> = ["title", "subtitle"].into_iter().zip(data.titles().into_iter().flatten()).filter(|(_, own)| !shown(own)).map(|(field, _)| format!("{path}.part.data.graph.{field}")).collect();
        if !hidden.is_empty() {
            issues.push(Issue { severity: "info".into(), code: "SECTION_FIELD_UNUSED".into(), message: format!("{} not on the slide, which shows the title of the section, but in the description of the diagram; what readers should see belongs in the title or the body of the section, and data.graph.show_title false ends this notice", if hidden.len() > 1 { hidden.join(" and ") + " are" } else { hidden.concat() + " is" }) });
        }
    }
    issues.extend(colored.map(|series| Issue { severity: "info".into(), code: "SERIES_COLOR_REPLACED".into(), message: format!("{path}.chart.series[{series}].color gives way to the colors of the design; name a theme slot such as @accent2 to choose one of them, or set another color afterwards with update_chart") }));
    issues
}

/// The speaker notes of a section: what the author wants to be said, or else the body, and the source, unless the author has given the notes of the slide back
/// with it.
fn notes(report: &ReportInput, section: &Section) -> String {
    let said = if section.notes.trim().is_empty() { section.body.join("\n") } else { section.notes.trim_end().to_owned() };
    let source = format!("Source: {}", if section.source.trim().is_empty() { &report.source } else { &section.source });
    // The source of a report can have several lines.
    let lines = |text: &str| text.trim_end().lines().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>();
    let (own, given) = (lines(&source), lines(&said));
    if given.windows(own.len()).any(|lines| lines == own) { said } else { format!("{said}\n\n{source}") }
}

/// What a report calls an element of the slide with the ID `slide`, such as `i3.card` for `s2-i3.card` and, in a design, `title` for `s2-title`. An element that somebody has drawn or
/// copied there has no such name.
pub(crate) fn designed_name<'a>(slide: &str, id: &'a str) -> Option<&'a str> { id.strip_prefix(slide)?.strip_prefix('-').filter(|_| !is_fixed(id)) }

/// Whether a slide was made in a design: what stands in its frame is called after the slide then.
pub(crate) fn designed(slide: &Slide) -> bool { element_list(&slide.elements).iter().any(|element| designed_name(&slide.id, element.bounds().0).is_some_and(|own| !own.contains('.'))) }

/// Whether an element has one of the names with a hyphen that the fixed layouts give. The ID of a section can be the first word of such a name, as `data` is in `data-table`.
pub(crate) fn is_fixed(id: &str) -> bool { ["footer-rule", "coral-rule", "data-table", "data-chart", "statement-area"].contains(&id) }

/// A slide of a report before anything is on it. It has the ID of its section, which has one by then (`ids::filled`).
pub(crate) fn slide(report: &ReportInput, section: &Section) -> Slide {
    Slide { id: section.id.clone(), title: section.title.clone(), background: "FFFFFF".into(), elements: Vec::new(), notes: notes(report, section), notes_paragraphs: Vec::new(), layout_id: None, inherit_background: false, hide_master_graphics: false, native_source_id: None, review: None }
}

pub(crate) fn font_parity_issue() -> Issue {
    Issue { severity: "warning".into(), code: "FONT_PARITY_UNVERIFIED".into(), message: "PowerPoint text wrapping depends on installed fonts. Native Office parity has not been established.".into() }
}

/// Compiles a report that belongs to no document yet, and gives it its IDs.
pub fn compile_new(report: ReportInput, setup: &Setup) -> Result<NewReport> { new(report, |report| compile_report_with(report, setup)) }

fn new(mut report: ReportInput, compile: impl FnOnce(&ReportInput) -> Result<CompiledReport>) -> Result<NewReport> {
    crate::report_pictures::require(&report)?;
    crate::ids::check_names(&report)?;
    crate::ids::Ids::default().fill(&mut report, None, &[])?;
    let compiled = compile(&report)?;
    crate::report_pictures::name(&mut report, &compiled.deck)?;
    Ok(NewReport { compiled, report })
}

/// Compiles a report in the design, the theme and the font of a new deck.
pub fn compile_report_with(report: &ReportInput, setup: &Setup) -> Result<CompiledReport> {
    crate::report_pictures::require(report)?;
    let shell = setup.shell()?;
    crate::report_design::compile_in(&*crate::ids::filled(report)?, shell, false, &[])
}

/// `compile_report_with` in the layouts at fixed places, which reports without a design had. The issues name the texts that have no room there. Only tests call this: old files have such slides.
#[doc(hidden)]
pub fn compile_fixed(report: &ReportInput, setup: &Setup) -> Result<CompiledReport> {
    crate::report_pictures::require(report)?;
    let report = &*crate::ids::filled(report)?;
    let mut compiled = at_fixed_places(report, setup.fixed_shell()?)?;
    compiled.issues.extend(misfits(report, &compiled.deck, compiled.deck.slides.iter()));
    Ok(compiled)
}

/// `compile_new` with `compile_fixed`.
#[doc(hidden)]
pub fn compile_new_fixed(report: ReportInput, setup: &Setup) -> Result<NewReport> { new(report, |report| compile_fixed(report, setup)) }

/// How `compile_like` arranges the slides: in the design of the deck, as if a text had no room in the layouts of that design, where somebody has
/// changed these, or in that design with the body of each section at the places where its slide in the deck has it, if there is such a way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrangement { Designed, Plain, Seen }

/// A deck without its slides.
pub(crate) fn shell(deck: &Deck) -> Deck {
    Deck { version: deck.version, title: String::new(), width: deck.width, height: deck.height, slides: Vec::new(), design: deck.design.clone(), embedded_fonts: deck.embedded_fonts.clone(), auxiliary_design: deck.auxiliary_design.clone() }
}

/// The slides that a report has without a design, on the pages, in the theme and with the fonts of the deck `shell`, which has none yet.
fn at_fixed_places(report: &ReportInput, shell: Deck) -> Result<CompiledReport> {
    let mut compiled = fixed(report)?;
    crate::canvas::fit_slides(&mut compiled.deck, (shell.width, shell.height));
    if let Some(design) = shell.design {
        if design.theme != Default::default() { compiled.deck = crate::design::apply_theme(compiled.deck, design.theme.clone())?; }
        let previous = compiled.deck.design.replace(design).unwrap_or_default();
        // The words on the accent color, as in the header of a table, are those of the usual theme so far. Another accent can need dark ones.
        crate::composition_table::settle_inks(&mut compiled.deck, &previous);
    }
    (compiled.deck.embedded_fonts, compiled.deck.auxiliary_design) = (shell.embedded_fonts, shell.auxiliary_design);
    Ok(compiled)
}

/// Compiles a report for the pages of a deck that was made from an earlier state of it, in the design of `shell`: that of the deck, or another one that it is to get
/// (`Setup::shell_like`). Our designs are composed on the usual page, and the slides come from there to the page of the deck as with `resize_canvas`.
pub(crate) fn compile_like(report: &ReportInput, deck: &Deck, shell: Deck, arrangement: Arrangement) -> Result<CompiledReport> {
    crate::report_pictures::require(report)?;
    let page = (deck.width, deck.height);
    let (plain, seen) = (arrangement == Arrangement::Plain, if arrangement == Arrangement::Seen { &deck.slides[..] } else { &[] });
    let mut compiled = match crate::design_presets::composing_page(&shell)? {
        None => crate::report_design::compile_in(report, shell, plain, seen)?,
        Some((usual, scaled)) => {
            let mut compiled = crate::report_design::compile_in(report, usual, plain, seen)?;
            if scaled {
                crate::canvas::fit_slides(&mut compiled.deck, page);
                crate::parts::state::resized(&mut compiled.parts, &compiled.deck, crate::canvas::from_usual(page))?;
            } else { (compiled.deck.width, compiled.deck.height) = page; }
            compiled.deck.design = shell.design;
            crate::design::follow_layouts(&mut compiled.deck);
            if scaled && !compiled.parts.is_empty() {
                compiled.issues.push(Issue { severity: "info".into(), code: "PARTS_SCALED".into(), message: format!("the diagrams were drawn for a page of {} x {} pixels and came to this one with their slides, so update_part refuses them; change them in the report", crate::canvas::USUAL.0, crate::canvas::USUAL.1) });
            }
            compiled
        }
    };
    // A date, a footer or a number that was switched on for the deck is not in the report, but on its slides.
    let (slides, shown) = (0..compiled.deck.slides.len(), crate::fields::shown(deck));
    crate::fields::complete(&mut compiled.deck, slides, &[], |layout, template| crate::fields::given(&shown, layout, template), true)?;
    Ok(compiled)
}

/// Compiles a report for which nobody has named a design.
pub fn compile_report(report: &ReportInput) -> Result<CompiledReport> { compile_report_with(report, &Setup::default()) }

/// The texts of these slides of `deck` that have no room at their fixed places, each with its field in the report, or with its element where the slide has other words by hand. An export
/// refuses such a text. Of a table the first cell is told, and what the slides have in common once.
pub(crate) fn misfits<'a>(report: &ReportInput, deck: &Deck, slides: impl Iterator<Item = &'a Slide>) -> Vec<Issue> {
    let (mut told, mut issues, mut slides) = (std::collections::BTreeSet::new(), Vec::new(), slides.peekable());
    if slides.peek().is_none() { return issues; }
    let (mut page, bare) = (Deck { title: deck.title.clone(), ..shell(deck) }, |text: &str| text.split_whitespace().collect::<String>());
    for slide in slides {
        let Some(index) = report.sections.iter().position(|section| section.id == slide.id) else { continue; };
        page.slides = vec![slide.clone()];
        // Where no font is installed nothing can be measured, and the export says that.
        let Ok(measured) = crate::layout::measure_layout(&page) else { continue; };
        for text in measured.measurements.iter().filter(|text| text.overflow && text.slide_id == slide.id) {
            let (name, cell) = text.element_id.split_once('[').unwrap_or((text.element_id.as_str(), ""));
            let cell = cell.trim_end_matches(']').split_once(',').and_then(|(row, column)| Some([row.parse::<usize>().ok()?.checked_sub(1)?, column.parse::<usize>().ok()?.checked_sub(1)?]));
            let Some((field, words)) = field_of(report, index, name, cell) else { continue; };
            let shown = element_list(&slide.elements).into_iter().find(|element| element.bounds().0 == name).and_then(|element| match element {
                Element::Text { text, .. } | Element::Shape { text, .. } => Some(text),
                Element::Table { rows, .. } => cell.and_then(|[row, column]| rows.get(row)?.get(column)),
                _ => None,
            });
            let by_hand = shown.is_some_and(|shown| bare(shown) != bare(&words));
            let (place, advice) = if by_hand { (format!("{} on the slide {}", text.element_id, slide.id), "somebody has changed it on the slide, so shorten it there") } else { (field, "shorten it, split the section or set design_preset") };
            if !told.insert(place.clone()) || !told.insert(format!("{} {name}", slide.id)) { continue; }
            issues.push(Issue { severity: "error".into(), code: "TEXT_OVERFLOW".into(), message: format!("{place} has no room{}: the text takes {:.0} x {:.0} px, and its place has {:.0} x {:.0} px. An export refuses such a text: {advice}", if by_hand { "" } else { " on the slide" }, text.measured_width, text.measured_height, text.width, text.height) });
        }
    }
    issues
}

/// The field of a report that an element shows at a fixed place, and the words that it has from there. `cell` is the row and the column in a table.
fn field_of(report: &ReportInput, index: usize, name: &str, cell: Option<[usize; 2]>) -> Option<(String, String)> {
    let (section, path) = (&report.sections[index], format!("report.sections[{index}]"));
    Some(match name {
        "period" => ("report.period".into(), report.period.clone()),
        "subtitle" => ("report.subtitle".into(), report.subtitle.clone()),
        "title" => (format!("{path}.title"), section.title.clone()),
        "footer" => (if section.source.trim().is_empty() { "report.title at the foot of the slides".into() } else { format!("{path}.source") }, foot_line(report, section)),
        "label" => (format!("{path}.body[0]"), section.body.first().cloned().unwrap_or_default()),
        "body" => (format!("{path}.body"), section.body.concat()),
        "data-table" => {
            let [row, column] = cell?;
            (format!("{path}.rows[{row}][{column}]"), section.rows.get(row).and_then(|row| row.get(column)).cloned().unwrap_or_default())
        }
        _ => {
            let (item, role) = designed_name(&section.id, name)?.split_once('.')?;
            match section.metrics.iter().position(|metric| metric.id == item) {
                Some(at) => { let metric = &section.metrics[at]; (format!("{path}.metrics[{at}].{role}"), (if role == "value" { &metric.value } else { &metric.label }).clone()) }
                None => { let line = line_ids(&section.body).iter().position(|line| line == item)?; (format!("{path}.body[{line}]"), section.body[line].clone()) }
            }
        }
    })
}

/// The slides of a report at the fixed places.
fn fixed(report: &ReportInput) -> Result<CompiledReport> {
    validate_header(report)?;
    let filled = crate::ids::filled(report)?;
    let report = &*filled;
    let (mut slides, mut issues) = (Vec::new(), vec![font_parity_issue()]);
    for (index, section) in report.sections.iter().enumerate() {
        validate_section(index, section)?;
        require_fixed(index, section)?;
        issues.extend(unused(index, section, false));
        // What shows a metric or a line of the body is named after it, as in a design.
        let own = |item: &str, role: &str| format!("{}-{item}.{role}", section.id);
        let footer = foot_line(report, section);
        let mut elements = vec![
            rect("accent", [64.0, 52.0, 40.0, 5.0], TEAL),
            text("period", [122.0, 42.0, 1050.0, 30.0], &report.period, 16.0, MUTED, false),
            text("title", [64.0, 105.0, 1152.0, 104.0], &section.title, 42.0, INK, true),
            rect("footer-rule", [64.0, 657.0, 1152.0, 1.0], "DDE4E1"),
            text("footer", [64.0, 672.0, 1080.0, 25.0], &footer, 13.0, MUTED, false),
            text("page", [1150.0, 672.0, 66.0, 25.0], &format!("{:02}", index + 1), 14.0, MUTED, true),
        ];
        match section.layout {
            Layout::Cover => {
                elements = vec![
                    rect("field", [0.0, 0.0, 1280.0, 720.0], PALE),
                    text("period", [64.0, 78.0, 1096.0, 36.0], &report.period, 20.0, TEAL, true),
                    text("title", [64.0, 178.0, 1096.0, 214.0], &section.title, 62.0, INK, true),
                    text("subtitle", [64.0, 418.0, 1056.0, 130.0], &report.subtitle, 26.0, MUTED, false),
                    rect("coral-rule", [64.0, 584.0, 60.0, 5.0], CORAL),
                    text("label", [146.0, 574.0, 1006.0, 60.0], section.body.first().map_or("", String::as_str), 18.0, MUTED, false),
                ];
            }
            Layout::Metrics => {
                if section.metrics.is_empty() { return Err(Error::Invalid("metrics layout requires metrics".into())); }
                const GAP: f64 = 16.0;
                let column = (1152.0 + GAP) / section.metrics.len() as f64;
                let side = if section.metrics.len() > 3 { 16.0 } else { 24.0 };
                for (metric_index, metric) in section.metrics.iter().enumerate() {
                    let left = 64.0 + metric_index as f64 * column;
                    let width = column - GAP - 2.0 * side;
                    elements.push(ground(&own(&metric.id, "area"), [left, 246.0, column - GAP, 278.0]));
                    let size = crate::layout::fit_metric_size(&metric.value, width, 106.0)?;
                    // The value stands on the middle of the area and its label below that, so that both have room to grow.
                    elements.push(placed(&own(&metric.id, "value"), [left + side, 262.0, width, 120.0], &metric.value, size, true, crate::model::VerticalAlign::Bottom));
                    elements.push(text(&own(&metric.id, "label"), [left + side, 392.0, width, 116.0], &metric.label, 23.0, MUTED, false));
                }
                elements.push(text("body", [64.0, 548.0, 1152.0, 87.0], &section.body.join("\n"), 20.0, MUTED, false));
            }
            Layout::Table => {
                validate_rows(&section.rows)?;
                elements.push(Element::Table { id: "data-table".into(), x: 64.0, y: 230.0, width: 1152.0, height: 340.0, rows: section.rows.clone(), font_size: if section.rows.len() > 6 { 12.0 } else { 20.0 }, format: Default::default() });
                elements.push(text("body", [64.0, 590.0, 1152.0, 57.0], &section.body.join("\n"), 16.0, MUTED, false));
            }
            Layout::Chart => {
                let chart = section.chart.as_ref().ok_or_else(|| Error::Invalid("chart layout requires chart data".into()))?;
                let (mut series, mut options) = (chart.series.clone(), chart.options.clone());
                crate::chart_style::dress(chart.kind, &chart.categories, &mut series, &mut options, [1152.0, 352.0], &crate::chart_style::Setting::new(&crate::design::Theme::default(), "@lt1", 16.0).direct());
                crate::model::chart_format::validate(chart.kind, &chart.categories, &series, &options)?;
                let [x, y, width, height] = crate::chart_style::frame(chart.kind, &chart.categories, &series, &options, [64.0, 225.0, 1152.0, 352.0]);
                elements.push(Element::Chart { id: "data-chart".into(), x, y, width, height, kind: chart.kind, categories: chart.categories.clone(), series, options });
                elements.push(text("body", [64.0, 590.0, 1152.0, 57.0], &section.body.join("\n"), 16.0, MUTED, false));
            }
            Layout::Process => elements.push(crate::graphics::create_diagram("process", &section.body)?),
            Layout::Columns => {
                if section.body.is_empty() { return Err(Error::Invalid("columns layout requires body blocks".into())); }
                let column = 1152.0 / section.body.len() as f64;
                for (body_index, (body, line)) in section.body.iter().zip(line_ids(&section.body)).enumerate() {
                    let left = 64.0 + body_index as f64 * column;
                    elements.push(text(&own(&line, "number"), [left, 246.0, column - 30.0, 72.0], &format!("{:02}", body_index + 1), 42.0, if body_index % 2 == 0 { TEAL } else { CORAL }, true));
                    elements.push(rect(&own(&line, "rule"), [left, 337.0, column - 32.0, 2.0], "DDE4E1"));
                    elements.push(text(&own(&line, "card"), [left, 362.0, column - 40.0, 250.0], body, 25.0, INK, false));
                }
            }
            Layout::Statement => {
                let words = section.body.join("\n\n");
                // The area is as high as its words need, as far as the page has room for them.
                let needed = crate::layout::text_height(&words, 1072.0, 32.0, false, &Default::default(), &Default::default()).unwrap_or(300.0);
                let height = (needed.ceil() + 72.0).clamp(144.0, 372.0);
                elements.push(ground("statement-area", [64.0, 236.0, 1152.0, height]));
                elements.push(placed("body", [104.0, 236.0, 1072.0, height], &words, 32.0, false, crate::model::VerticalAlign::Middle));
            }
            // `require_fixed` has refused them.
            Layout::Section | Layout::Agenda | Layout::Quote | Layout::Timeline | Layout::Image | Layout::Diagram | Layout::Closing => {}
        }
        if let Some(title) = elements.iter_mut().find(|element| element.bounds().0 == "title") { crate::line_ends::pause(title, &Default::default())?; }
        let mut slide = Slide { elements, ..slide(report, section) };
        if section.layout == Layout::Process {
            let lines = line_ids(&section.body);
            crate::report_names::rename(&mut slide, &|name| {
                let (what, step) = name.strip_prefix("process-")?.split_once('-')?;
                let step: usize = step.parse().ok()?;
                Some(if what == "link" { format!("{}-{}.to.{}", section.id, lines[step], lines[step + 1]) } else { own(&lines[step], what) })
            });
        }
        crate::guided::describe(&mut slide, &[], None);
        slides.push(slide);
    }
    let deck = Deck { version: 1, title: report.title.clone(), width: 1280, height: 720, slides, design: None, embedded_fonts: Vec::new(), auxiliary_design: None };
    validate_deck(&deck)?;
    Ok(CompiledReport { deck, issues, parts: Vec::new(), cramped: false })
}

/// What stands at the foot of the slide of a section: where its content comes from, or else the title of the report, which has only one line there.
pub(crate) fn foot_line(report: &ReportInput, section: &Section) -> String {
    if section.source.trim().is_empty() { report.title.split('\n').map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ") } else { source_line(section) }
}

/// Whether an author has written what a text is with one of these words, as in `Source: ...` or `（注1）...`. A name that only begins with the same letters, such as that of a reference
/// room, does not say it. In Japanese and Chinese a space is enough behind the word, and so it is in Korean, but for words that also mean something else.
fn says(text: &str, words: &[&str]) -> bool {
    let written = text.trim_start().trim_start_matches(['(', '[', '（', '［', '【', '〔']).to_lowercase();
    words.iter().filter_map(|word| Some((word, written.strip_prefix(word)?))).any(|(word, rest)| {
        let behind = rest.trim_start().trim_start_matches(|character: char| character.is_ascii_digit()).trim_start();
        rest.is_empty() || behind.starts_with([')', ']', '）', '］', '】', '〕', ':', '：', '–', '—']) || behind.starts_with("- ") || !word.is_ascii() && !["주", "주의"].contains(word) && rest.starts_with(char::is_whitespace)
    })
}

fn says_source(text: &str) -> bool { says(text, &["sources", "source", "出典", "出所", "参考資料", "参考文献", "資料", "参考", "출처", "来源", "來源"]) }

/// Whether a text only says where the content comes from or how far it goes: by the word or the mark that it begins with, or as a label for values that somebody has made up.
pub(crate) fn is_aside(text: &str) -> bool {
    let bare = |text: &str| text.trim_matches(|character: char| character.is_whitespace() || "()[]（）［］【】〔〕.。".contains(character)).to_lowercase();
    let label = bare(text);
    let label = ["only", "のみ"].iter().find_map(|word| label.strip_suffix(word)).map_or_else(|| label.clone(), bare);
    if ["synthetic data", "sample data", "illustrative values", "合成データ", "架空のデータ", "サンプルデータ"].contains(&label.as_str()) { return true; }
    let marked = text.trim_start().strip_prefix(['※', '*', '＊']).is_some_and(|rest| !rest.starts_with('*'));
    marked || says_source(text) || says(text, &["notes", "note", "caution", "注記", "注意", "注釈", "注", "備考", "補足", "주의", "비고", "주", "备注", "備註", "注释", "附注"])
}

/// The source of a section as it stands at the foot of its slide, with the word that says what it is unless the author has written one.
fn source_line(section: &Section) -> String {
    let source = section.source.trim();
    if says_source(source) { return source.into(); }
    match crate::composition_pattern::language(&format!("{}{source}", section.title)) {
        "ja-JP" => format!("\u{51fa}\u{5178}: {source}"),
        "ko-KR" => format!("\u{cd9c}\u{cc98}: {source}"),
        _ => format!("Source: {source}"),
    }
}

pub fn sample_report() -> ReportInput {
    let make = |title: &str, layout, body: &[&str]| Section { body: body.iter().map(|text| (*text).into()).collect(), ..Section::new(title, layout) };
    let mut sections = vec![
        make("Quarterly performance\n\u{56db}\u{534a}\u{671f}\u{30ec}\u{30dd}\u{30fc}\u{30c8}", Layout::Cover, &["SYNTHETIC DATA / DESIGN STUDY"]),
        make("The quarter at a glance", Layout::Columns, &["Growth\nRevenue increased in this synthetic scenario.", "Efficiency\nOperating costs stayed within the sample budget.", "Focus\nRetention is the next experiment, not a proven conclusion."]),
        make("Three signals. One clear direction.", Layout::Metrics, &["Note: illustrative values only, not investment or business guidance."]),
        make("Revenue by region", Layout::Table, &["Half of the sample revenue comes from the Americas."]),
        make("What changed this quarter", Layout::Columns, &["Demand\nSample enterprise accounts expanded.", "Mix\nThe fictional product mix shifted toward services.", "Capacity\nHeadcount is held constant in this scenario."]),
        make("A healthier operating model", Layout::Metrics, &["Note: all ratios are illustrative inputs, not audited results."]),
        make("Channel performance", Layout::Table, &["Direct sales convert best in this scenario.", "Note: illustrative attribution. These rows are editable PowerPoint table cells."]),
        make("From evidence to action", Layout::Process, &["Collect\nRecord the source and period.", "Validate\nReconcile totals before drawing conclusions.", "Communicate\nState uncertainty alongside the result."]),
        make("Risks worth watching", Layout::Table, &["Note: fictional risks for demonstrating the report layout."]),
        make("The decision, in one sentence", Layout::Statement, &["Test retention before scaling the program."]),
        make("Next quarter: three commitments", Layout::Process, &["Baseline\nConfirm a reproducible metric definition.", "Experiment\nRun a small, measurable retention test.", "Review\nCompare outcomes with the original baseline."]),
        make("Sources & methodology", Layout::Columns, &["Numbers\nEvery number in this deck is synthetic.", "Method\nAISlide has made the deck on this computer.", "Sources\nNo external source or AI model was called."]),
    ];
    sections[3].source = "Built-in synthetic dataset, USD millions".into();
    sections[2].metrics = [("Sample revenue", "$12.4M"), ("Sample growth", "+18%"), ("Sample retention", "94%")].into_iter().map(|(label, value)| Metric { label: label.into(), value: value.into(), ..Default::default() }).collect();
    sections[5].metrics = [("Gross margin", "72%"), ("Operating ratio", "0.64"), ("Payback period", "11 mo")].into_iter().map(|(label, value)| Metric { label: label.into(), value: value.into(), ..Default::default() }).collect();
    for (index, rows) in [
        (3, vec![vec!["Region", "Revenue", "Share"], vec!["Americas", "6.2", "50%"], vec!["Europe", "3.7", "30%"], vec!["Asia Pacific", "2.5", "20%"], vec!["Total", "12.4", "100%"]]),
        (6, vec![vec!["Channel", "Accounts", "Conversion"], vec!["Direct", "240", "12%"], vec!["Partner", "180", "9%"], vec!["Self-service", "580", "5%"]]),
        (8, vec![vec!["Risk", "Signal", "Response"], vec!["Concentration", "Few large accounts", "Diversify pipeline"], vec!["Capacity", "Long lead times", "Measure bottlenecks"], vec!["Data quality", "Missing attribution", "Audit inputs"]]),
    ] {
        sections[index].rows = rows.into_iter().map(|row| row.into_iter().map(String::from).collect()).collect();
    }
    ReportInput { title: "Quarterly performance".into(), subtitle: "An evidence-led view of growth, efficiency and the next quarter.".into(), period: "Q3 2026 / DEMO REPORT".into(), source: "AISlide built-in synthetic demonstration data. No external factual claims.".into(), sections }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_of_a_report_begins_with_the_id_of_its_slide() {
        for (slide, id, expected) in [
            ("s2", "s2-title", Some("title")), ("s2", "s2-i3.card", Some("i3.card")), ("s2", "s2-primary.i3.text", Some("primary.i3.text")), ("s2", "s2-", Some("")), ("s2", "s12-title", None), ("s2", "s02-title", None),
            ("s2", "s2.title", None), ("s2", "slide-2", None), ("s2", "copy", None), ("s2", "title", None), ("costs-2027", "costs-2027-i3.card", Some("i3.card")), ("costs", "costs-costs-total.value", Some("costs-total.value")),
            // The ID of a section can be the first word of a name in the fixed layouts.
            ("data", "data-table", None), ("data", "data-primary", Some("primary")), ("statement", "statement-area", None), ("process", "process", None), ("metric", "metric-i3.label", Some("i3.label")),
        ] { assert_eq!(designed_name(slide, id), expected, "{slide}: {id}"); }
    }

    #[test]
    fn a_text_says_by_its_first_word_that_it_is_a_source_or_a_note() {
        for text in ["Synthetic data", "SAMPLE DATA ONLY.", "Illustrative values only", "(Synthetic data.)", "合成データ", "架空のデータ。", "（サンプルデータのみ）", "Source: desk log", "Sources - two files", "(Source) desk log", "Note: synthetic", "NOTES: two of them", "Note 1: synthetic", "Caution – synthetic", "注：合成値です。", "（注1）合成値です。", "注記: 合成値", "注意：速報値", "備考　速報値", "※ 合成値", "※合成値", "* p < 0.05", "＊速報値", "出典：窓口の記録", "参考: 記録", "주: 합성", "주의: 합성", "출처: 기록", "출처 기록", "注 速報値", "备注：合成", "來源：紀錄"] { assert!(is_aside(text), "{text}"); }
        for text in ["Synthetic data shows a rise", "Sample data: it rose", "Only", "合成データで試した", "架空のデータです。窓口は三つ", "주 4일 근무제로 이직률이 줄었다.", "주 고객은 여성이다.", "주의 깊은 관리가 필요하다.", "Notebook sales rose", "Note-taking takes an hour", "Noted: nothing", "Sourcing: two suppliers", "Source-bound data", "Notes on the desk", "注文が増えた", "注目：午前の枠", "備考欄を減らす", "資料室を閉じる", "**Bold**", "Growth: it rose", ""] { assert!(!is_aside(text), "{text}"); }
    }

    #[test]
    fn a_fixed_layout_names_what_it_shows_by_metrics_and_lines() {
        let sections = [
            Section { metrics: vec![Metric { id: "costs-total".into(), label: "All costs".into(), value: "800".into(), ..Default::default() }, Metric { id: "total".into(), label: "All sales".into(), value: "900".into(), ..Default::default() }], id: "costs".into(), ..Section::new("Costs", Layout::Metrics) },
            Section { body: vec!["Read".into(), "Sort".into()], id: "way".into(), ..Section::new("The way", Layout::Process) },
        ];
        let report = ReportInput { title: "Costs".into(), subtitle: String::new(), period: String::new(), source: "Synthetic".into(), sections: sections.into() };
        let compiled = compile_fixed(&report, &Setup::default()).unwrap();
        let names = |slide: usize| crate::model::element_list(&compiled.deck.slides[slide].elements).into_iter().map(|element| element.bounds().0.to_owned()).filter(|id| id.contains('.')).collect::<Vec<_>>();
        assert_eq!(names(0), ["costs-costs-total.area", "costs-costs-total.value", "costs-costs-total.label", "costs-total.area", "costs-total.value", "costs-total.label"]);
        let [read, sort] = <[String; 2]>::try_from(line_ids(&report.sections[1].body)).unwrap();
        assert_eq!(names(1), [format!("way-{read}.node"), format!("way-{read}.text"), format!("way-{read}.to.{sort}"), format!("way-{sort}.node"), format!("way-{sort}.text")]);
        // The arrow leads from one box to the other under their new names.
        let ends = crate::model::element_list(&compiled.deck.slides[1].elements).into_iter().find_map(|element| match element { Element::Connector { start: Some(start), end: Some(end), .. } => Some([start.element_id.clone(), end.element_id.clone()]), _ => None });
        assert_eq!(ends, Some([format!("way-{read}.node"), format!("way-{sort}.node")]));
    }
}
