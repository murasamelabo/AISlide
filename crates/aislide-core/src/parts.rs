use crate::{model::{Element, TextAlign, TextFormat, valid_text, validate_elements}, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub mod aspect;
mod boxes;
mod briefing;
mod business;
mod cards;
mod catalog;
pub(crate) mod charts;
mod checklist;
mod checks;
pub(crate) mod clearance;
mod code;
mod dates;
mod diagrams;
mod editorial;
mod enlarge;
pub(crate) mod entries;
mod figures;
mod fit;
mod look;
pub(crate) mod lines;
mod marks;
pub(crate) use boxes::{beside_text, sizes_itself};
pub(crate) use look::with_look;
pub use look::{PartLook, PartSurface};
pub(crate) use marks::border;
pub(crate) use process::crosses_box;
mod milestones;
mod org_chart;
mod process;
mod pros_cons;
mod quadrant;
mod schedule;
mod sequence;
mod signals;
mod stack;
pub mod state;
mod swot;
pub(crate) mod themes;
pub use briefing::{AgendaItem, BODY_SIZE_MAX, BODY_SIZE_MIN, Callout, CalloutRegion, IconCard, IconRow, PartMessage, ShiftRow, StepCard};
pub use business::{BulletRow, HarveyRow, HeatmapRow, KpiCard, KpiStatus, ParetoItem, RaciTask, Risk, VarianceRow};
pub use catalog::catalog;
pub use checklist::{ChecklistItem, ChecklistStatus, ChecklistWords};
pub use checks::{CheckColumn, CheckRow, CheckWords};
pub use code::{CodeCallout, CodeRange, CodeStyle};
pub use dates::ScheduleScale;
pub use editorial::{EditorialStep, FactColumn, IconColumn, ImageColumn, RoadmapPhase};
pub use milestones::{MilestoneEvent, MilestoneSpacing};
pub use org_chart::OrgNode;
pub use process::{ArchitectureElement, ArchitectureKind, ArchitectureRelation, FishboneCategory, FishboneCause, JourneyRow, SankeyLink, SankeyNode, StepShape, SwimlaneFlow, SwimlaneStep};
pub use quadrant::{QuadrantAxis, QuadrantCorner, QuadrantItem};
pub use schedule::{ScheduleMilestone, ScheduleStatus, ScheduleTask, ScheduleWords};
pub use sequence::{SequenceMessage, SequenceParticipant};
pub use stack::{StackItem, StackLayer, StackPillar, StackPosition};
pub use swot::SwotPanel;

/// Allowed `body_size` (px) of a comparison panel; the briefing presets use `BODY_SIZE_MIN`/`BODY_SIZE_MAX`.
pub const PANEL_BODY_SIZE_MIN: f64 = 16.0;
pub const PANEL_BODY_SIZE_MAX: f64 = 28.0;

// With `remote` the derived code is two functions of the type, which its implementations below call.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, remote = "Self")]
#[schemars(rename = "PartSpec")]
pub struct PartSpec {
    #[schemars(range(min = 1, max = 1))] pub version: u32,
    pub preset: String,
    #[schemars(length(max = 80))] pub title: String,
    #[serde(default)] #[schemars(length(max = 120))] pub subtitle: String,
    pub data: PartData,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub layout: Option<PartLayout>,
}

impl Serialize for PartSpec {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> { Self::serialize(self, serializer) }
}

impl<'de> Deserialize<'de> for PartSpec {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> { Self::deserialize(deserializer).map(Self::titled) }
}

impl PartSpec {
    /// The part that a preset makes of data, with the titles that the data has.
    pub(crate) fn of(preset: &str, data: PartData) -> Self {
        Self { version: 1, preset: preset.into(), title: String::new(), subtitle: String::new(), data, layout: None }.titled()
    }

    /// Takes the title and the subtitle from the data where the part has none. Two that say different things are refused by `validate_spec`.
    fn titled(mut self) -> Self {
        let Some(own) = self.data.titles().map(|own| own.map(str::to_owned)) else { return self };
        for (title, own) in [&mut self.title, &mut self.subtitle].into_iter().zip(own) {
            if title.trim().is_empty() { *title = own; }
        }
        self
    }
}

/// `x + width` and `y + height` also stay within 4096.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartLayout {
    #[schemars(range(min = 0, max = 4096))] pub x: f64,
    #[schemars(range(min = 0, max = 4096))] pub y: f64,
    #[schemars(range(max = 4096), extend("exclusiveMinimum" = 0))] pub width: f64,
    #[schemars(range(max = 4096), extend("exclusiveMinimum" = 0))] pub height: f64,
    #[serde(default = "show_part_title")] pub show_title: bool,
    #[serde(default, skip_serializing_if = "PartFit::is_stretch")] pub fit: PartFit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PartFit { #[default] Stretch, Contain }

impl PartFit {
    fn is_stretch(&self) -> bool { *self == PartFit::Stretch }
}

fn show_part_title() -> bool { true }

/// Counted up when the engine draws the same graph in another way.
const RENDER_LAYOUT_VERSION: u32 = 3;

pub(crate) const TITLE_BAND_MESSAGE: &str = "part show_title:true requires a nonempty part title; set a title or show_title:false";

/// Whether the layout reserves a title band that the blank title leaves empty. A diagram draws the band only while its own `show_title` allows it,
/// and an interactive part requires its title whether or not the band is drawn, with an error of its own.
pub(crate) fn title_band_empty(spec: &PartSpec) -> bool {
    let Some(layout) = &spec.layout else { return false };
    let drawn = layout.show_title && match &spec.data { PartData::Diagram { graph } => graph.show_title, PartData::Interactive { .. } => false, _ => true };
    drawn && spec.title.trim().is_empty()
}

/// New and changed parts must not reserve an empty band. `validate_spec` leaves this out so that saved parts that already do stay managed.
pub(crate) fn validate_title_band(spec: &PartSpec) -> Result<()> {
    if title_band_empty(spec) { Err(Error::Invalid(TITLE_BAND_MESSAGE.into())) } else { Ok(()) }
}

impl PartLayout {
    fn validate(&self) -> Result<()> {
        if [self.x, self.y, self.width, self.height].iter().any(|value| !value.is_finite() || !(0.0..=4096.0).contains(value))
            || self.width <= 0.0 || self.height <= 0.0 || self.x + self.width > 4096.0 || self.y + self.height > 4096.0 {
            return Err(Error::Invalid("part layout requires a positive frame within 0..4096".into()));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PartData {
    Interactive { spec: crate::interactive::Spec },
    ComparisonPanels {
        /// Exactly two panels. Both panels must have the same number of items.
        #[schemars(length(min = 2, max = 2))] panels: Vec<ComparisonPanel>,
        #[serde(default)] transition: bool,
    },
    IconCards { #[schemars(length(min = 2, max = 6))] cards: Vec<IconCard>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = 2, max = 4))] columns: Option<usize>, #[serde(default, skip_serializing_if = "std::ops::Not::not")] numbered: bool, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = BODY_SIZE_MIN, max = BODY_SIZE_MAX))] body_size: Option<f64>, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    IconRows { #[schemars(length(min = 2, max = 6))] rows: Vec<IconRow>, #[serde(default, skip_serializing_if = "std::ops::Not::not")] boxed: bool, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = BODY_SIZE_MIN, max = BODY_SIZE_MAX))] body_size: Option<f64>, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    ShiftRows { #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] from_label: String, #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] to_label: String, #[schemars(length(min = 2, max = 5))] rows: Vec<ShiftRow>, #[serde(default, skip_serializing_if = "Option::is_none")] accent: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = BODY_SIZE_MIN, max = BODY_SIZE_MAX))] body_size: Option<f64>, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    StepCards { #[schemars(length(min = 2, max = 4))] steps: Vec<StepCard>, #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 12))] step_label: String, #[serde(default, skip_serializing_if = "Option::is_none")] accent: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = BODY_SIZE_MIN, max = BODY_SIZE_MAX))] body_size: Option<f64>, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    OpenSteps { #[schemars(length(min = 2, max = 5))] steps: Vec<EditorialStep>, #[serde(default, skip_serializing_if = "Option::is_none")] accent: Option<String> },
    RailSteps { #[schemars(length(min = 2, max = 5))] steps: Vec<EditorialStep>, #[serde(default, skip_serializing_if = "Option::is_none")] accent: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = BODY_SIZE_MIN, max = BODY_SIZE_MAX))] body_size: Option<f64> },
    Roadmap { #[schemars(length(min = 2, max = 4))] phases: Vec<RoadmapPhase>, #[serde(default, skip_serializing_if = "Option::is_none")] accent: Option<String> },
    IconColumns { #[schemars(length(min = 2, max = 4))] items: Vec<IconColumn> },
    FactColumns { #[schemars(length(min = 2, max = 6))] items: Vec<FactColumn>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = 2, max = 3))] columns: Option<usize>, #[serde(default, skip_serializing_if = "Option::is_none")] accent: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = BODY_SIZE_MIN, max = BODY_SIZE_MAX))] body_size: Option<f64> },
    ImageColumns { #[schemars(length(min = 2, max = 4))] items: Vec<ImageColumn> },
    Agenda { #[schemars(length(min = 2, max = 7))] items: Vec<AgendaItem>, #[serde(default, skip_serializing_if = "Option::is_none")] accent: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = BODY_SIZE_MIN, max = BODY_SIZE_MAX))] body_size: Option<f64> },
    ScreenshotCallouts { image: crate::graphs::GraphIcon, #[schemars(length(min = 1, max = 6))] callouts: Vec<Callout>, #[serde(default, skip_serializing_if = "std::ops::Not::not")] detail_views: bool, #[serde(default, skip_serializing_if = "Option::is_none")] accent: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = BODY_SIZE_MIN, max = BODY_SIZE_MAX))] body_size: Option<f64>, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    KpiCards { #[schemars(length(min = 1, max = 8))] cards: Vec<KpiCard>, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = 1, max = 4))] columns: Option<usize>, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    BulletGraphs { #[schemars(length(min = 1, max = 6))] rows: Vec<BulletRow>, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    Variance {
        #[schemars(length(min = 2, max = 10))] rows: Vec<VarianceRow>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 8))] unit: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] plan_label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] actual_label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] variance_label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] total_label: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] lower_is_better: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage>,
    },
    HarveyMatrix {
        #[schemars(length(min = 2, max = 6), inner(length(min = 1, max = 24)))] columns: Vec<String>,
        #[schemars(length(min = 2, max = 8))] rows: Vec<HarveyRow>,
        /// Empty, or exactly 5 entries.
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 5), inner(length(min = 1, max = 20)))] legend: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage>,
    },
    Heatmap {
        #[schemars(length(min = 2, max = 12), inner(length(min = 1, max = 16)))] columns: Vec<String>,
        #[schemars(length(min = 2, max = 10))] rows: Vec<HeatmapRow>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 4))] unit: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = -1e15, max = 1e15))] midpoint: Option<f64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] lower_is_better: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage>,
    },
    Raci {
        #[schemars(length(min = 2, max = 8), inner(length(min = 1, max = 20)))] roles: Vec<String>,
        #[schemars(length(min = 2, max = 10))] tasks: Vec<RaciTask>,
        /// Empty, or exactly 4 entries.
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4), inner(length(min = 1, max = 24)))] legend: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage>,
    },
    RiskMatrix {
        #[schemars(length(min = 1, max = 10))] risks: Vec<Risk>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] likelihood_label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] impact_label: String,
        /// Empty, or exactly 4 entries.
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4), inner(length(min = 1, max = 16)))] zone_labels: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage>,
    },
    Pareto {
        #[schemars(length(min = 3, max = 12))] items: Vec<ParetoItem>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] value_label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] cumulative_label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(extend("exclusiveMinimum" = 0, "exclusiveMaximum" = 1))] threshold: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage>,
    },
    ControlChart {
        /// One label per value.
        #[schemars(length(min = 5, max = 32), inner(length(min = 1, max = 12)))] labels: Vec<String>,
        #[schemars(length(min = 5, max = 32), inner(range(min = -1e15, max = 1e15)))] values: Vec<f64>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] series_label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = -1e15, max = 1e15))] center: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = -1e15, max = 1e15))] upper: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = -1e15, max = 1e15))] lower: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage>,
    },
    Fishbone { #[schemars(length(min = 1, max = 60))] effect: String, #[schemars(length(min = 2, max = 6))] categories: Vec<FishboneCategory>, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    Swimlane {
        #[schemars(length(min = 2, max = 5), inner(length(min = 1, max = 24)))] lanes: Vec<String>,
        #[schemars(length(min = 2, max = 16))] steps: Vec<SwimlaneStep>,
        #[schemars(length(min = 1, max = 24))] flows: Vec<SwimlaneFlow>,
    },
    /// A sequence diagram: `participants` in a row, a lifeline under each, and `messages` as arrows between two lifelines from top to bottom.
    Sequence {
        #[schemars(length(min = 2, max = 6))] participants: Vec<SequenceParticipant>,
        #[schemars(length(min = 1, max = 12))] messages: Vec<SequenceMessage>,
    },
    /// A dated schedule: a row for each task with a bar from its first to its last day, milestones as diamonds, columns of weeks, months or
    /// quarters. `start` and `end` (`YYYY-MM-DD`) widen the range beyond the tasks and milestones; without a `scale` the shortest one that
    /// gives at most 14 columns is used. `today` draws a line and only when it is given. `legend` explains the bars unless it is false.
    Schedule {
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(regex(pattern = r"^(\d{4}-\d{2}-\d{2})?$"))] start: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(regex(pattern = r"^(\d{4}-\d{2}-\d{2})?$"))] end: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] scale: Option<ScheduleScale>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(regex(pattern = r"^(\d{4}-\d{2}-\d{2})?$"))] today: String,
        #[schemars(length(min = 1, max = 10))] tasks: Vec<ScheduleTask>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 6))] milestones: Vec<ScheduleMilestone>,
        #[serde(default, skip_serializing_if = "Option::is_none")] legend: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")] words: Option<ScheduleWords>,
    },
    /// Dated events on one axis, their texts above and below it in turn.
    Milestones {
        #[schemars(length(min = 2, max = 8))] events: Vec<MilestoneEvent>,
        #[serde(default)] spacing: MilestoneSpacing,
    },
    /// Options in columns against criteria in rows. A cell is `yes`, `no`, `partial` or `na` and becomes a mark, or a short text.
    Checks {
        #[schemars(length(min = 2, max = 5))] columns: Vec<CheckColumn>,
        #[schemars(length(min = 2, max = 8))] rows: Vec<CheckRow>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] corner_label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] legend: Option<bool>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 120))] note: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] words: Option<CheckWords>,
    },
    /// Items on two axes with a numbered list beside the plot. `quadrants` has no names or four: top left, top right, bottom left, bottom
    /// right. `highlight` tints one quadrant.
    Quadrant {
        x_axis: QuadrantAxis,
        y_axis: QuadrantAxis,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4), inner(length(max = 24)))] quadrants: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] highlight: Option<QuadrantCorner>,
        #[schemars(length(min = 1, max = 8))] items: Vec<QuadrantItem>,
    },
    /// Four panels of points in two rows and two columns. Without headings they are strengths, weaknesses, opportunities and threats.
    /// `columns` and `rows` name the two sides of each axis; a SWOT has names of its own for them.
    Swot {
        #[schemars(length(min = 4, max = 4))] panels: Vec<SwotPanel>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 2), inner(length(min = 1, max = 16)))] columns: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 2), inner(length(min = 1, max = 16)))] rows: Vec<String>,
    },
    /// Two lists that are set against each other, and what follows from them. A heading that is left out is written in the language of the text.
    ProsCons {
        #[schemars(length(min = 1, max = 6), inner(length(min = 1, max = 100)))] pros: Vec<String>,
        #[schemars(length(min = 1, max = 6), inner(length(min = 1, max = 100)))] cons: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] pros_label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] cons_label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 120))] verdict: String,
    },
    /// Items with a status box, and with an owner and a due date where they are given.
    Checklist {
        #[schemars(length(min = 2, max = 8))] items: Vec<ChecklistItem>,
        #[serde(default, skip_serializing_if = "Option::is_none")] legend: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")] words: Option<ChecklistWords>,
    },
    /// Layers from the top with their components, and a pillar for what cuts across all of them.
    Stack {
        #[schemars(length(min = 2, max = 6))] layers: Vec<StackLayer>,
        #[serde(default, skip_serializing_if = "Option::is_none")] side: Option<StackPillar>,
    },
    /// Who reports to whom, in up to four levels.
    OrgChart { #[schemars(length(min = 2, max = 15))] nodes: Vec<OrgNode> },
    /// Up to 18 lines of up to 80 columns in a monospace font; a full-width character counts as two columns.
    Code {
        #[schemars(length(min = 1, max = 1458))] code: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] language: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 80))] caption: String,
        #[serde(default)] style: CodeStyle,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] line_numbers: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4))] highlight: Vec<CodeRange>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4))] callouts: Vec<CodeCallout>,
    },
    Sankey { #[schemars(length(min = 2, max = 16))] nodes: Vec<SankeyNode>, #[schemars(length(min = 1, max = 32))] links: Vec<SankeyLink>, #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 8))] unit: String, #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage> },
    Journey {
        #[schemars(length(min = 2, max = 6), inner(length(min = 1, max = 20)))] stages: Vec<String>,
        #[schemars(length(min = 1, max = 4))] rows: Vec<JourneyRow>,
        /// Empty, or one value from -2 to 2 per stage.
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 6), inner(range(min = -2, max = 2)))] emotions: Vec<i8>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] emotion_label: String,
        /// Empty, or one note per stage (which requires emotions).
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 6), inner(length(max = 32)))] emotion_notes: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] highlight: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")] message: Option<PartMessage>,
    },
    Architecture { #[schemars(length(min = 1, max = 40))] system: String, #[schemars(length(min = 2, max = 12))] elements: Vec<ArchitectureElement>, #[schemars(length(min = 1, max = 16))] relations: Vec<ArchitectureRelation> },
    /// 1-32 categories; all data points are kept and dense axis tick labels may be thinned during rendering.
    Chart { #[schemars(length(min = 1, max = 32), inner(length(max = 32)))] categories: Vec<String>, #[schemars(length(min = 1, max = 4))] series: Vec<PartSeries>, #[serde(default)] #[schemars(length(max = 60))] x_axis: String, #[serde(default)] #[schemars(length(max = 60))] y_axis: String },
    Items { #[schemars(length(min = 2, max = 12))] items: Vec<PartItem>, #[serde(default)] #[schemars(length(max = 48))] center: String },
    Tree { #[schemars(length(min = 2, max = 12))] nodes: Vec<TreeNode> },
    Network { #[schemars(length(min = 2, max = 6))] nodes: Vec<PartItem>, #[schemars(length(min = 1, max = 12))] edges: Vec<PartEdge> },
    Matrix {
        #[schemars(length(min = 2, max = 4), inner(length(max = 48)))] rows: Vec<String>,
        #[schemars(length(min = 2, max = 4), inner(length(max = 48)))] columns: Vec<String>,
        /// One row per row label, each with one cell per column label.
        #[schemars(length(min = 2, max = 4), extend("items" = {"type": "array", "minItems": 2, "maxItems": 4, "items": {"type": "string", "maxLength": 48}}))] cells: Vec<Vec<String>>,
        #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 48))] corner_label: String,
    },
    Groups { #[schemars(length(min = 2, max = 6))] groups: Vec<PartGroup> },
    Timeline { #[schemars(length(min = 2, max = 12), inner(length(max = 16)))] periods: Vec<String>, #[schemars(length(min = 1, max = 8))] tasks: Vec<PartTask> },
    Waterfall { #[schemars(length(min = 2, max = 10))] steps: Vec<WaterfallStep>, #[serde(default)] #[schemars(length(max = 24))] unit: String },
    Map { #[schemars(length(min = 1, max = 8))] points: Vec<MapPoint> },
    Diagram { graph: crate::graphs::GraphSpec },
}

/// `values` holds one number per category (1-32 items).
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartSeries { #[schemars(length(max = 32))] pub name: String, #[schemars(length(min = 1, max = 32), inner(range(min = -1e15, max = 1e15)))] pub values: Vec<f64> }

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartItem { #[schemars(length(max = 48))] pub label: String, #[serde(default)] #[schemars(length(max = 120))] pub detail: String, #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = -1e15, max = 1e15))] pub value: Option<f64> }
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComparisonPanel {
    #[schemars(length(min = 1, max = 64))] pub label: String,
    #[schemars(length(min = 1, max = 5))] pub items: Vec<ComparisonPanelItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub heading_fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub heading_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub icon_fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = PANEL_BODY_SIZE_MIN, max = PANEL_BODY_SIZE_MAX))] pub body_size: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComparisonPanelItem { #[schemars(length(min = 1, max = 240))] pub text: String, #[serde(default, skip_serializing_if = "Option::is_none")] pub icon: Option<crate::graphs::GraphIcon> }
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreeNode { #[schemars(length(min = 1, max = 32))] pub id: String, #[schemars(length(max = 40))] pub label: String, #[serde(default)] pub parent: Option<String> }
/// `from` and `to` index `nodes` and differ.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartEdge { pub from: usize, pub to: usize, #[serde(default)] #[schemars(length(max = 24))] pub label: String }
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartGroup { #[schemars(length(max = 32))] pub label: String, #[schemars(length(min = 1, max = 5), inner(length(max = 40)))] pub items: Vec<String> }
/// `start` and `end` index `periods`: `end` may equal the number of periods and has to exceed `start`.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartTask { #[schemars(length(max = 32))] pub label: String, pub start: usize, #[schemars(range(min = 1))] pub end: usize, #[serde(default)] #[schemars(range(min = 0, max = 1))] pub progress: f64 }
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaterfallStep { #[schemars(length(max = 32))] pub label: String, #[schemars(range(min = -1e15, max = 1e15))] pub value: f64, #[serde(default)] pub total: bool }
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MapPoint { #[schemars(length(max = 32))] pub label: String, #[schemars(range(min = -180, max = 180))] pub longitude: f64, #[schemars(range(min = -85, max = 85))] pub latitude: f64, #[serde(default)] #[schemars(range(min = 0, max = 1e15))] pub value: Option<f64> }

fn bounded_text(value: &str, maximum: usize) -> Result<()> { valid_text(value, maximum) }
fn finite(value: f64) -> Result<()> { if !value.is_finite() || value.abs() > 1e15 { Err(Error::Invalid("part values must be finite and within +/-1e15".into())) } else { Ok(()) } }
fn count(length: usize, minimum: usize, maximum: usize) -> Result<()> { if !(minimum..=maximum).contains(&length) { Err(Error::Invalid(format!("part requires {minimum}-{maximum} items"))) } else { Ok(()) } }

fn validate_data(data: &PartData) -> Result<()> {
    match data {
        PartData::Interactive { spec } => crate::interactive::validate(spec)?,
        PartData::ComparisonPanels { panels, .. } => {
            count(panels.len(), 2, 2)?;
            if panels[0].items.len() != panels[1].items.len() { return Err(Error::Invalid("comparison panels require paired row counts".into())); }
            for panel in panels {
                bounded_text(&panel.label, 64)?;
                if panel.label.trim().is_empty() { return Err(Error::Invalid("comparison panel label is required".into())); }
                count(panel.items.len(), 1, 5)?;
                for item in &panel.items { bounded_text(&item.text, 240)?; if item.text.trim().is_empty() { return Err(Error::Invalid("comparison panel row text is required".into())); } }
                for color in [&panel.fill, &panel.heading_fill, &panel.heading_color, &panel.accent, &panel.icon_fill].into_iter().flatten() { crate::model::valid_color(color)?; }
                if panel.body_size.is_some_and(|size| !size.is_finite() || !(PANEL_BODY_SIZE_MIN..=PANEL_BODY_SIZE_MAX).contains(&size)) { return Err(Error::Invalid(format!("comparison body size must be {PANEL_BODY_SIZE_MIN}-{PANEL_BODY_SIZE_MAX}px"))); }
            }
        }
        PartData::IconCards { .. } | PartData::IconRows { .. } | PartData::ShiftRows { .. } | PartData::StepCards { .. } | PartData::Agenda { .. } | PartData::ScreenshotCallouts { .. }
        | PartData::OpenSteps { .. } | PartData::RailSteps { .. } | PartData::Roadmap { .. } | PartData::IconColumns { .. } | PartData::FactColumns { .. } | PartData::ImageColumns { .. }
        | PartData::KpiCards { .. } | PartData::BulletGraphs { .. } | PartData::Variance { .. } | PartData::HarveyMatrix { .. } | PartData::Heatmap { .. } | PartData::Raci { .. }
        | PartData::RiskMatrix { .. } | PartData::Pareto { .. } | PartData::ControlChart { .. } | PartData::Fishbone { .. } | PartData::Swimlane { .. } | PartData::Sequence { .. } | PartData::Sankey { .. }
        | PartData::Journey { .. } | PartData::Architecture { .. } | PartData::Schedule { .. } | PartData::Milestones { .. }
        | PartData::Checks { .. } | PartData::Quadrant { .. } | PartData::Swot { .. } | PartData::ProsCons { .. } | PartData::Checklist { .. } | PartData::Stack { .. } | PartData::OrgChart { .. } | PartData::Code { .. } => briefing::validate(data)?,
        PartData::Diagram { graph } => crate::graphs::validate(graph)?,
        PartData::Chart { categories, series, x_axis, y_axis } => {
            if categories.is_empty() || categories.len() > 32 {
                return Err(Error::Invalid("chart part requires 1-32 categories; split data across multiple charts when more points are needed".into()));
            }
            count(series.len(), 1, 4)?;
            bounded_text(x_axis, 60)?; bounded_text(y_axis, 60)?;
            for category in categories { bounded_text(category, 32)?; }
            for entry in series {
                bounded_text(&entry.name, 32)?;
                if entry.values.len() != categories.len() {
                    return Err(Error::Invalid(format!("series '{}' has {} values; expected {} to match categories", entry.name, entry.values.len(), categories.len())));
                }
                for value in &entry.values { finite(*value)?; }
            }
        }
        PartData::Items { items, center } => {
            count(items.len(), 2, 12)?; bounded_text(center, 48)?;
            for item in items { bounded_text(&item.label, 48)?; bounded_text(&item.detail, 120)?; if let Some(value) = item.value { finite(value)?; } }
        }
        PartData::Tree { nodes } => {
            count(nodes.len(), 2, 12)?;
            let mut ids = BTreeSet::new();
            for node in nodes { bounded_text(&node.id, 32)?; bounded_text(&node.label, 40)?; if node.id.is_empty() || !ids.insert(&node.id) { return Err(Error::Invalid("duplicate tree node".into())); } }
            if nodes.iter().filter(|node| node.parent.is_none()).count() != 1 { return Err(Error::Invalid("tree requires one root".into())); }
            for node in nodes { let mut seen = BTreeSet::new(); let mut current = Some(node); while let Some(entry) = current { if !seen.insert(&entry.id) { return Err(Error::Invalid("tree contains a cycle".into())); } current = match &entry.parent { Some(parent) => Some(nodes.iter().find(|node| &node.id == parent).ok_or_else(|| Error::Invalid("unknown tree parent".into()))?), None => None }; } if seen.len() > 4 { return Err(Error::Limit("tree depth > 4".into())); } }
        }
        PartData::Network { nodes, edges } => {
            validate_data(&PartData::Items { items: nodes.clone(), center: String::new() })?; count(nodes.len(), 2, 6)?; count(edges.len(), 1, 12)?;
            for edge in edges { bounded_text(&edge.label, 24)?; if edge.from >= nodes.len() || edge.to >= nodes.len() || edge.from == edge.to { return Err(Error::Invalid("network edge endpoint".into())); } }
        }
        PartData::Matrix { rows, columns, cells, corner_label } => {
            count(rows.len(), 2, 4)?; count(columns.len(), 2, 4)?;
            bounded_text(corner_label, 48)?;
            for text in rows.iter().chain(columns).chain(cells.iter().flatten()) { bounded_text(text, 48)?; }
            if cells.len() != rows.len() || cells.iter().any(|row| row.len() != columns.len()) { return Err(Error::Invalid("matrix cells must match row and column labels".into())); }
        }
        PartData::Groups { groups } => {
            count(groups.len(), 2, 6)?;
            for group in groups { bounded_text(&group.label, 32)?; count(group.items.len(), 1, 5)?; for item in &group.items { bounded_text(item, 40)?; } }
        }
        PartData::Timeline { periods, tasks } => {
            count(periods.len(), 2, 12)?; count(tasks.len(), 1, 8)?;
            for period in periods { bounded_text(period, 16)?; }
            for task in tasks { bounded_text(&task.label, 32)?; if task.start >= task.end || task.end > periods.len() || !task.progress.is_finite() || !(0.0..=1.0).contains(&task.progress) { return Err(Error::Invalid("timeline requires start < end within periods and progress 0-1".into())); } }
        }
        PartData::Waterfall { steps, unit } => {
            count(steps.len(), 2, 10)?; bounded_text(unit, 24)?; let mut running = 0.0;
            for (index, step) in steps.iter().enumerate() { bounded_text(&step.label, 32)?; finite(step.value)?; if step.total { if index > 0 && (step.value - running).abs() > f64::EPSILON * 16.0 * running.abs().max(1.0) { return Err(Error::Invalid("waterfall total does not reconcile".into())); } running = step.value; } else { running += step.value; } finite(running)?; }
        }
        PartData::Map { points } => {
            count(points.len(), 1, 8)?;
            for point in points { bounded_text(&point.label, 32)?; if !point.longitude.is_finite() || !point.latitude.is_finite() || !(-180.0..=180.0).contains(&point.longitude) || !(-85.0..=85.0).contains(&point.latitude) { return Err(Error::Invalid("map coordinates outside supported range".into())); } if let Some(value) = point.value { finite(value)?; if value < 0.0 { return Err(Error::Invalid("map sizes must be nonnegative".into())); } } }
        }
    }
    Ok(())
}

impl PartData {
    /// The title and the subtitle that the data has beside those of its part. Only a diagram has them.
    pub(crate) fn titles(&self) -> Option<[&str; 2]> {
        match self { PartData::Diagram { graph } => Some([&graph.title, &graph.subtitle]), _ => None }
    }
}

pub(super) fn validate_spec(spec: &PartSpec) -> Result<(&str, usize)> {
    for (at, (name, text, limit)) in [("title", &spec.title, 80), ("subtitle", &spec.subtitle, 120)].into_iter().enumerate() {
        // A section has no field for the title of its part, so a text that the data has is named there.
        let place = if spec.data.titles().is_some_and(|own| own[at] == text) { format!("data.graph.{name}, which is the part {name}") } else { format!("part {name}") };
        valid_text(text, limit).map_err(|error| crate::model::reword(error, |message| format!("{place}: {message}")))?;
    }
    if let Some(layout) = &spec.layout { layout.validate()?; }
    if spec.version != 1 { return Err(Error::Invalid("part version".into())); }
    if let PartData::Interactive { spec: interactive } = &spec.data {
        if spec.title.trim().is_empty() { return Err(Error::Invalid("interactive.title: nonempty text is required, including when show_title is false".into())); }
        if spec.preset != format!("interactive/{}", interactive.template.name()) { return Err(Error::Invalid("interactive preset must match its template".into())); }
        crate::interactive::validate(interactive)?;
        return Ok(("interactive",0));
    }
    if spec.preset == "contrast/panels" {
        if !matches!(spec.data, PartData::ComparisonPanels { .. }) { return Err(Error::Invalid("contrast/panels requires comparison_panels data".into())); }
        validate_data(&spec.data)?;
        return Ok(("contrast", 3));
    }
    if matches!(spec.data, PartData::ComparisonPanels { .. }) { return Err(Error::Invalid("comparison_panels data requires contrast/panels".into())); }
    if let Some(preset) = briefing::PRESETS.iter().find(|preset| preset.id == spec.preset) {
        if briefing::kind(&spec.data) != Some(preset.kind) { return Err(Error::Invalid(format!("{} requires {} data", preset.id, preset.kind))); }
        validate_data(&spec.data)?;
        return Ok((preset.id.split_once('/').map_or(preset.id, |(category, _)| category), 4));
    }
    if let Some(kind) = briefing::kind(&spec.data) {
        let preset_id = briefing::PRESETS.iter().find(|preset| preset.kind == kind).map_or(kind, |preset| preset.id);
        return Err(Error::Invalid(format!("{kind} data requires its matching briefing preset \"{preset_id}\"")));
    }
    if spec.preset == "diagram/custom" {
        let PartData::Diagram { graph } = &spec.data else { return Err(Error::Invalid("diagram requires graph data".into())); };
        for ((field, part), own) in [("title", &spec.title), ("subtitle", &spec.subtitle)].into_iter().zip(spec.data.titles().into_iter().flatten()) {
            if part != own { return Err(Error::Invalid(format!("graph titles must match part metadata: the {field} of the part is \"{part}\" and that of data.graph is \"{own}\"; write the same text in both"))); }
        }
        crate::graphs::validate(graph)?;
        return Ok(("diagram", 0));
    }
    let (category, variant) = spec.preset.split_once('/').ok_or_else(|| Error::Invalid(format!("part preset \"{}\" must include category/variant, such as list/agenda; part_catalog lists the preset IDs", spec.preset)))?;
    let variant = ["balanced", "focus", "labeled"].iter().position(|candidate| *candidate == variant)
        .or_else(|| catalog::OPEN_LISTS.iter().any(|entry| entry.0 == category && entry.1 == variant).then_some(3))
        .ok_or_else(|| unknown_preset("variant", &spec.preset, category))?;
    let Some((_, _, names)) = catalog::CATEGORIES.iter().find(|entry| entry.0 == category) else { return Err(unknown_preset("category", &spec.preset, category)); };
    if names.get(variant).is_some_and(Option::is_none) { return Err(unknown_preset("variant", &spec.preset, category)); }
    validate_data(&spec.data)?;
    Ok((category, variant))
}

/// The refusal of a preset ID that does not exist, with the presets of its category.
fn unknown_preset(what: &str, preset: &str, category: &str) -> Error {
    let catalog = catalog::catalog();
    let ids: Vec<_> = catalog["presets"].as_array().into_iter().flatten().filter_map(|entry| entry["id"].as_str())
        .filter(|id| id.split_once('/').is_some_and(|(known, _)| known == category)).collect();
    let known = if ids.is_empty() { String::new() } else { format!("; {category} has {}", ids.join(", ")) };
    Error::Unsupported(format!("unknown part {what} in preset \"{preset}\"{known}; part_catalog lists the preset IDs"))
}

/// Whether a part's text below the preflight floor is a size the preset fixes (tags, captions, badges), which the spec cannot change.
/// A `body_size` the author lowered below `floor` is their own choice and stays actionable: raising it clears the finding.
pub(crate) fn fixed_typography(spec: &PartSpec, floor: f64) -> bool {
    if briefing::kind(&spec.data).is_none() { return false; }
    // Presets with a body_size lever draw the body at `body_size` (default 16px); the other presets have no body lever.
    // Agenda alone defaults to 14px, below the default 16px floor. That default is the preset's own size, so it stays information
    // (see issue18_reported_presets_keep_their_finding_as_information); only an explicit `body_size` is checked against the floor.
    let body = match &spec.data {
        PartData::IconCards { body_size, .. } | PartData::IconRows { body_size, .. } | PartData::ShiftRows { body_size, .. }
        | PartData::StepCards { body_size, .. } | PartData::ScreenshotCallouts { body_size, .. }
        | PartData::RailSteps { body_size, .. } | PartData::FactColumns { body_size, .. } => Some(body_size.unwrap_or(briefing::BODY)),
        PartData::Agenda { body_size: Some(size), .. } => Some(*size),
        _ => None,
    };
    body.is_none_or(|size| size + 0.01 >= floor)
}

pub(crate) fn fixed_annotation_ids(id: &str, spec: &PartSpec, element: &Element) -> Result<BTreeSet<String>> {
    if let PartData::Diagram { graph } = &spec.data {
        let (prefix, graph, _) = graph_context(id, spec, graph)?;
        return Ok(crate::graphs::fixed_annotation_ids(&prefix, &graph));
    }
    let PartData::StepCards { steps, step_label, .. } = &spec.data else { return Ok(BTreeSet::new()); };
    let label = if step_label.is_empty() { "STEP" } else { step_label };
    let badges: BTreeSet<_> = (1..=steps.len()).map(|index| format!("{label} {index}")).collect();
    Ok(crate::model::element_list(std::slice::from_ref(element)).into_iter().filter_map(|element| {
        if let Element::Shape { id, text, preset, .. } = element {
            if preset == "roundRect" && badges.contains(text) { return Some(id.clone()); }
        }
        None
    }).collect())
}

/// The edge labels and badges of a diagram part that `fixed_annotation_ids` keeps at the size the diagram draws them, with where the spec sets
/// each size. Empty for any other part.
pub(crate) fn managed_annotations(id: &str, spec: &PartSpec) -> Result<Vec<crate::graphs::ManagedAnnotation>> {
    let PartData::Diagram { graph } = &spec.data else { return Ok(Vec::new()); };
    let (prefix, graph, _) = graph_context(id, spec, graph)?;
    Ok(crate::graphs::managed_annotations(&prefix, &graph))
}

/// What the alternative text of a part says after its title where the preset has more to say than a list of its labels; empty otherwise.
pub(crate) fn described(spec: &PartSpec, japanese: bool) -> Vec<String> { figures::sentences(spec, japanese) }

/// Whether a text is a day (`2027-05-15`) or a month (`2027-05`) as the presets with dates read it.
pub(crate) fn is_date(value: &str) -> bool { dates::Day::parse(value).or_else(|| dates::Day::parse_month(value)).is_some() }

pub fn create(id: &str, spec: &PartSpec) -> Result<Element> { create_with_theme(id, spec, &crate::design::Theme::default()) }

/// What the names of a drawn diagram start with, the diagram as it is drawn, and the size of the canvas that its layout maps to the frame of the
/// part. An arranged diagram is drawn in pixels of the slide, so its canvas is what it fills there.
pub(crate) fn graph_render_context(id: &str, spec: &PartSpec) -> Result<(String, crate::graphs::GraphSpec, [f64; 2])> {
    let PartData::Diagram { graph } = &spec.data else { return Err(Error::Invalid("graph context requires diagram data".into())); };
    graph_context(id, spec, graph)
}

/// A diagram whose own title is removed by the layout shifts up by the 88px title band; every other part keeps its full height.
pub(crate) fn graph_title_band_removed(graph: &crate::graphs::GraphSpec, layout: &PartLayout) -> bool { graph.show_title && !layout.show_title }

fn graph_context(id: &str, spec: &PartSpec, graph: &crate::graphs::GraphSpec) -> Result<(String, crate::graphs::GraphSpec, [f64; 2])> {
    let Some(layout) = &spec.layout else { return Ok((graph_prefix(id, spec, graph)?, graph.clone(), [1152.0, 512.0])); };
    let mut rendered_graph = graph.clone();
    rendered_graph.show_title = graph.show_title && layout.show_title;
    let content_height = if graph_title_band_removed(graph, layout) {
        for node in &mut rendered_graph.nodes { node.y -= 88.0; }
        for group in &mut rendered_graph.groups { group.y -= 88.0; }
        for edge in &mut rendered_graph.edges { for point in &mut edge.waypoints { point[1] -= 88.0; } }
        424.0
    } else { 512.0 };
    let mut canvas = [1152.0, content_height];
    if graph.arranged {
        let scale = [layout.width / canvas[0], layout.height / canvas[1]];
        let scale = if layout.fit == PartFit::Contain { [scale[0].min(scale[1]); 2] } else { scale };
        rendered_graph = rendered_graph.on_slide(scale);
        canvas = [canvas[0] * scale[0], canvas[1] * scale[1]];
    }
    Ok((graph_prefix(id, spec, &rendered_graph)?, rendered_graph, canvas))
}

/// What the names of all that the graph of a part draws start with. A diagram has the names of `graphs::name_prefix`. A preset that the engine draws, whose
/// spec has its lanes, flows and links by number, has a digest of its spec and of the graph as it is drawn in them.
fn graph_prefix(id: &str, spec: &PartSpec, drawn: &crate::graphs::GraphSpec) -> Result<String> {
    if matches!(spec.data, PartData::Diagram { .. }) { return Ok(crate::graphs::name_prefix(id)); }
    use sha2::{Digest, Sha256};
    let digest = |bytes: Vec<u8>, length: usize| format!("{:x}", Sha256::digest(bytes))[..length].to_owned();
    let root = if spec.layout.is_some() { format!("part-{}", digest(crate::canonical::bytes(&(id, spec))?, 24)) } else { id.into() };
    Ok(format!("{root}-{}", digest(crate::canonical::bytes(&(RENDER_LAYOUT_VERSION, drawn))?, 10)))
}

/// Takes the icons, the labels and the numbers of a diagram along where its drawing was stretched as a whole and its small circles and squares kept their form.
/// Their texts are in them by then. No other part has such lines.
pub(crate) fn settle_fitted(id: &str, spec: &PartSpec, element: &mut Element, kept: &aspect::Kept, theme: &crate::design::Theme) -> Result<()> {
    if kept.places.is_empty() { return Ok(()); }
    let graph = match &spec.data { PartData::Diagram { graph } => Some(graph.clone()), _ => process::graph(spec, theme)? };
    let (Some(graph), Element::Group { view_width, view_height, children, .. }) = (graph, element) else { return Ok(()); };
    let (prefix, graph, _) = graph_context(id, spec, &graph)?;
    crate::graphs::settle_icons(&prefix, &graph, children, &kept.places);
    crate::graphs::settle_annotations(&prefix, &graph, children, [*view_width, *view_height], &kept.lines);
    Ok(())
}

pub fn create_with_theme(id: &str, spec: &PartSpec, theme: &crate::design::Theme) -> Result<Element> {
    let mut element = create_detailed(id, spec, theme).map_err(PartFailure::into_error)?;
    end_lines(&mut element, spec, theme)?;
    Ok(element)
}

/// Ends the lines in the texts of a diagram where a reader pauses, once they have their sizes. Presets with boxes of their own and charts choose
/// their frames for that, and a composed slide does it for every part.
pub(crate) fn end_lines(element: &mut Element, spec: &PartSpec, theme: &crate::design::Theme) -> Result<()> {
    if diagrams::centered::applies(spec) { enlarge::end_lines(element, theme, 1.0)?; }
    Ok(())
}

/// `create_with_theme`, except that every fixed-size text that does not fit is returned, not only the first.
pub(crate) fn create_detailed(id: &str, spec: &PartSpec, theme: &crate::design::Theme) -> std::result::Result<Element, PartFailure> {
    create_located(id, spec, theme).map(|(element, _)| element)
}

/// `create_detailed`, with where each text the preset names is in the spec, by element ID. A text the preset does not name has no entry.
pub(crate) fn create_located(id: &str, spec: &PartSpec, theme: &crate::design::Theme) -> std::result::Result<(Element, TextLocations), PartFailure> {
    valid_text(id,40)?; if id.is_empty() {return Err(Error::Invalid("part identity".into()).into());}
    crate::design::validate_theme(theme)?;
    let (category,variant)=validate_spec(spec)?;
    // The entries of a part that belongs to no document are counted from 1.
    let mut counted = crate::ids::has_gaps(&spec.data).then(|| spec.clone());
    if let Some(counted) = &mut counted { crate::ids::fill_part(&mut counted.data, 0)?; }
    let spec = counted.as_ref().unwrap_or(spec);
    if let PartData::Interactive { spec: interactive } = &spec.data {
        return crate::interactive::create(id,spec,interactive,&interactive.initial_state,theme).map(|element| (element, TextLocations::new())).map_err(PartFailure::from);
    }
    if let Some(graph) = process::graph(spec, theme)? { return graph_part(id, spec, &graph, theme, false); }
    if briefing::kind(&spec.data).is_some() {
        return match boxes::on_large_page(spec) {
            Some((smaller, look)) => with_look(look, || briefing::create(id, &smaller, theme)).map(|(element, locations)| (boxes::placed(element, spec), locations)),
            None => briefing::create(id, spec, theme),
        };
    }
    if boxes::sizes_itself(spec) { return boxes::create(id, spec, theme); }
    if let PartData::Diagram { graph } = &spec.data {
        if category != "diagram" { return Err(Error::Invalid("graph data requires diagram/custom".into()).into()); }
        return graph_part(id, spec, graph, theme, true);
    }
    if let Some((_, message)) = charts::label_break(spec) { return Err(Error::Invalid(message).into()); }
    let identity = crate::canonical::bytes(spec)?;
    use sha2::{Digest, Sha256};
    let mut drawing = Drawing::new(&format!("{id}-{}", &format!("{:x}",Sha256::digest(identity))[..10])).with_theme(theme);
    drawing.name_next_at("title".into(), "/title".into());
    drawing.text(&spec.title, [16.0, 0.0, 1120.0, 40.0], 28.0, "@dk1", true, TextAlign::Left);
    drawing.name_next_at("subtitle".into(), "/subtitle".into());
    drawing.text(&spec.subtitle, [16.0, 44.0, 1120.0, 26.0], 16.0, "@dk2", false, TextAlign::Left);
    if catalog::CATEGORIES.iter().take(10).any(|entry| entry.0 == category) { charts::render(&mut drawing, category, variant, &spec.data, spec.layout.as_ref())?; }
    else { diagrams::render(&mut drawing, category, variant, &spec.data, theme)?; }
    let locations = drawing.locations();
    if spec.layout.is_none() { if let Some(misfit) = crate::layout::fit_part_text(&mut drawing.elements,theme)? { return Err(misfit_failure(&spec.preset, &misfit, &locations)); } }
    let mut result = Element::Group { visual: None, id: id.into(), x: 64.0, y: 144.0, width: 1152.0, height: 512.0, view_width: 1152.0, view_height: 512.0, children: drawing.elements };
    validate_elements(std::slice::from_ref(&result), (1280.0, 720.0), 0, &mut BTreeSet::new(), &mut 0, &mut 0)?;
    if let Some(layout) = &spec.layout {
        if !layout.show_title {
            if let Element::Group { children, .. } = &mut result { drop(children.drain(..2)); }
        }
        let content_top = if layout.show_title { 0.0 } else if category == "venn" && variant == 1 { 80.0 } else { 88.0 };
        adopt_layout(&mut result, layout, content_top, 512.0 - content_top, theme, &spec.preset, &locations).map_err(|failure| match failure {
            PartFailure::Error(Error::Invalid(message)) if message.starts_with("part body crosses the removed title band") => Error::Invalid(format!("{} ({})", message, spec.preset)).into(),
            other => other,
        })?;
    } else {
        let overflows = layout_overflows(&result, theme)?;
        if !overflows.is_empty() { return Err(PartFailure::Overflow(part_overflow_details(&spec.preset, overflows, &locations))); }
    }
    if let Element::Group { children, .. } = &mut result { crate::layout::keep_words_whole(children, theme)?; }
    Ok((result, locations))
}

fn graph_part(id: &str, spec: &PartSpec, graph: &crate::graphs::GraphSpec, theme: &crate::design::Theme, diagram_pointers: bool) -> std::result::Result<(Element, TextLocations), PartFailure> {
    // A diagram names its nodes itself. A preset that the engine draws names the texts of its own spec, where it has names for them (the
    // steps, lanes and flow labels of a swimlane).
    let (prefix, rendered_graph, canvas) = graph_context(id, spec, graph)?;
    let Some(layout) = &spec.layout else {
        let (element, located) = crate::graphs::create_detailed(id, &prefix, &rendered_graph, theme, diagram_pointers)?;
        return Ok((element, if diagram_pointers { located } else { process::locations(spec, &prefix) }));
    };
    let content_height = canvas[1];
    let small_annotations = crate::graphs::small_annotation_ids(&prefix, &rendered_graph);
    let locations = if diagram_pointers { crate::graphs::node_locations(&prefix, &rendered_graph) } else { process::locations(spec, &prefix) };
    let (raw_h, raw_v) = (layout.width / canvas[0], layout.height / content_height);
    let (scale_x, scale_y) = if layout.fit == PartFit::Contain { let scale = raw_h.min(raw_v); (scale, scale) } else { (raw_h, raw_v) };
    // An arranged diagram is drawn at its size on the slide, and its text only shrinks where a later layout leaves it less room.
    let arranged = rendered_graph.arranged;
    let enlarged = arranged || scale_x > 1.0 + 1e-6 || scale_y > 1.0 + 1e-6;
    let vertical_compressed = scale_y + 1e-6 < 1.0;
    let mut result = if arranged {
        crate::graphs::draw(id, &prefix, &rendered_graph, theme, canvas)
            .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?
    } else if enlarged {
        crate::graphs::create_with_label_boxes_unfitted(id, &prefix, &rendered_graph, theme)
            .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?
    } else {
        crate::graphs::create_with_label_boxes_fitted(id, &prefix, &rendered_graph, theme, diagram_pointers)?
    };
    let moved = adopt_layout_geometry(&mut result, layout, 0.0, content_height)
        .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?;
    if let Element::Group { children, .. } = &mut result {
        if !arranged {
            crate::graphs::settle_markers(&prefix, &rendered_graph, children, [scale_x, scale_y], theme)?;
            crate::graphs::settle_annotations(&prefix, &rendered_graph, children, [layout.width, layout.height], &moved);
        }
        if enlarged && !vertical_compressed {
            crate::graphs::finish_fitted_graph(&prefix, &rendered_graph, children, theme, diagram_pointers)?;
        } else {
            if enlarged {
                crate::graphs::prepare_widened_compressed_nodes(&prefix, &rendered_graph, children, theme, diagram_pointers, scale_y)?;
            }
            let skip = crate::graphs::reflow_post_layout_nodes(&prefix, &rendered_graph, children, theme, diagram_pointers, scale_y)?;
            if let Some(misfit) = crate::layout::fit_part_text_except(children, theme, &small_annotations, &skip)? {
                return Err(PartFailure::Overflow(vec![crate::graphs::text_misfit(&prefix, &rendered_graph, &misfit, diagram_pointers)]));
            }
            crate::graphs::fit_node_labels(&prefix, &rendered_graph, children, theme)
                .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?;
            crate::graphs::cap_detail_fonts(&prefix, &rendered_graph, children)
                .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?;
            crate::graphs::fit_detail_widows(&prefix, &rendered_graph, children, theme)
                .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?;
            crate::graphs::validate_label_overlaps(&prefix, &rendered_graph, children)
                .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?;
        }
        check_minimum_layout_text(children, &small_annotations)
            .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?;
    }
    if let Some(overflow) = layout_overflow(&result, theme)? {
        return Err(PartFailure::Error(Error::Invalid(frame_clipping_message(&overflow, &locations))));
    }
    if let Element::Group { children, .. } = &mut result {
        crate::graphs::embed_text(&prefix, &rendered_graph, children, theme)
            .map_err(|error| PartFailure::Error(crate::graphs::public_label_error(&prefix, error)))?;
    }
    // The edit checks the place on its page.
    validate_elements(std::slice::from_ref(&result), (4096.0, 4096.0), 0, &mut BTreeSet::new(), &mut 0, &mut 0)?;
    Ok((result, locations))
}

/// What a part element is, for an error message: its quoted text when it has some, otherwise its kind.
fn describe_element(element: &Element) -> String {
    match element {
        Element::Text { text, .. } | Element::Shape { text, .. } if !text.is_empty() => format!("text \"{}\"", text.chars().take(40).collect::<String>()),
        Element::Text { .. } => "an empty text box".into(),
        Element::Rect { .. } => "a rectangle".into(),
        Element::Polygon { .. } => "a polygon".into(),
        Element::Shape { .. } => "a shape".into(),
        Element::Table { .. } => "a table".into(),
        Element::Chart { .. } => "a chart".into(),
        Element::Picture { .. } => "a picture".into(),
        Element::Connector { .. } => "a connector".into(),
        Element::Group { .. } => "a group".into(),
    }
}

/// Stretches an element of a drawing whose uppermost `content_top` px are gone. Texts and lines stay as they are.
fn transform_layout_element(element: &mut Element, horizontal: f64, vertical: f64, content_top: f64) -> Result<()> {
    let top = aspect::frame(element)[1];
    if top < content_top {
        return Err(Error::Invalid(format!("part body crosses the removed title band: {} starts at y={top} but the band ends at y={content_top}; keep layout.show_title:true or remove that element", describe_element(element))));
    }
    offset_layout_element(element, 0.0, -content_top);
    crate::selection::put(element, [horizontal, vertical], false);
    crate::selection::stretch(element, &mut |child: &mut Element, scale| { crate::selection::put(child, scale, false); Ok(()) })
}

fn offset_layout_element(element: &mut Element, dx: f64, dy: f64) {
    match element {
        Element::Text { x, y, .. } | Element::Rect { x, y, .. } | Element::Polygon { x, y, .. } | Element::Shape { x, y, .. }
        | Element::Table { x, y, .. } | Element::Chart { x, y, .. } | Element::Picture { x, y, .. } | Element::Connector { x, y, .. }
        | Element::Group { x, y, .. } => { *x += dx; *y += dy; }
    }
}

fn minimum_layout_text(text: &str, size: f64, format: &TextFormat, minimum: f64) -> Result<()> {
    if !text.is_empty() && (size < minimum || format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs)
        .any(|run| !run.text.is_empty() && run.style.font_size.unwrap_or(size) < minimum)) {
        return Err(Error::Invalid(format!("bounded part text requires at least {minimum}px")));
    }
    Ok(())
}

/// Puts a drawing into the frame of its layout, and answers with the lines that went along with shapes that keep their form (`aspect::follow_markers`).
fn adopt_layout_geometry(element: &mut Element, layout: &PartLayout, content_top: f64, content_height: f64) -> Result<std::collections::BTreeMap<String, Vec<[f64; 2]>>> {
    layout.validate()?;
    let Element::Group { x, y, width, height, view_width, view_height, children, .. } = element else {
        return Err(Error::Invalid("part layout requires a group".into()));
    };
    let (horizontal, vertical) = (layout.width / *view_width, layout.height / content_height);
    let markers: Vec<bool> = children.iter().map(|child| aspect::is_marker(child, *view_width * content_height)).collect();
    let (horizontal, vertical, offset_x, offset_y) = if layout.fit == PartFit::Contain {
        let scale = horizontal.min(vertical);
        (scale, scale, (layout.width - *view_width * scale) / 2.0, (layout.height - content_height * scale) / 2.0)
    } else { (horizontal, vertical, 0.0, 0.0) };
    let mut places = std::collections::BTreeMap::new();
    for (child, marker) in children.iter_mut().zip(markers) {
        transform_layout_element(child, horizontal, vertical, content_top)?;
        offset_layout_element(child, offset_x, offset_y);
        if marker {
            places.insert(child.bounds().0.to_owned(), aspect::frame(child));
            aspect::restore_marker(child, horizontal, vertical);
        }
    }
    let moved = aspect::follow_markers(children, &places);
    *x = layout.x; *y = layout.y; *width = layout.width; *height = layout.height;
    *view_width = layout.width; *view_height = layout.height;
    Ok(moved)
}

fn check_minimum_layout_text(children: &[Element], small_annotations: &BTreeSet<String>) -> Result<()> {
    for child in crate::model::element_list(children) {
        match child {
            Element::Text { id, text, font_size, format, .. } | Element::Shape { id, text, font_size, format, .. } => minimum_layout_text(text, *font_size, format, if small_annotations.contains(id) { 8.0 } else { 12.0 })?,
            Element::Table { rows, font_size, format, .. } => {
                for (row_index, row) in rows.iter().enumerate() {
                    for (column_index, text) in row.iter().enumerate() { minimum_layout_text(text, *font_size, &format.cell_style(row_index, column_index).text(text), 12.0)?; }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn frame_clipping_message(overflow: &LayoutOverflow, locations: &TextLocations) -> String {
    let place = locations.get(&overflow.element_id).map_or(overflow.element_id.as_str(), |location| location.place.as_str());
    let detail = overflow.deficit_detail(place);
    format!("part content does not fit the requested frame without clipping: \"{}\" ({detail})", overflow.text)
}

fn adopt_layout(element: &mut Element, layout: &PartLayout, content_top: f64, content_height: f64, theme: &crate::design::Theme, preset: &str, locations: &TextLocations) -> std::result::Result<(), PartFailure> {
    adopt_layout_geometry(element, layout, content_top, content_height)?;
    if let Element::Group { children, .. } = element {
        if let Some(misfit) = crate::layout::fit_part_text(children, theme)? { return Err(misfit_failure(preset, &misfit, locations)); }
        check_minimum_layout_text(children, &BTreeSet::new())?;
    }
    if let Some(overflow) = layout_overflow(element, theme)? {
        return Err(Error::Invalid(frame_clipping_message(&overflow, locations)).into());
    }
    Ok(())
}

/// The refusal of a text that does not fit at the smallest size either: which text of the spec it is, by how much it does not fit, and what
/// to do. A title or a subtitle has one line, whatever the number of items.
/// The text of a comparison panel that would have to be smaller than the size that it has by its preset or by its author.
fn fixed_size_overflow(expected: f64, size: f64, place: &str, pointer: Option<&str>) -> PartOverflow {
    PartOverflow { pointer: pointer.map(str::to_owned), missing_glyphs: false, measured: None, available: None,
        message: format!("comparison panel text {place}{} does not fit its fixed font size of {expected}px: it would have to be {size:.1}px; shorten the text, enlarge the part or split the slide", pointer.map(|pointer| format!(" at {pointer}")).unwrap_or_default()) }
}

fn misfit_failure(preset: &str, misfit: &crate::layout::Misfit, locations: &TextLocations) -> PartFailure {
    let text = &misfit.text;
    let location = locations.get(&text.element_id);
    let place = location.map_or(text.element_id.as_str(), |location| location.place.as_str());
    let name = format!("{preset} text \"{}\"{}", text.text, location.map(|location| format!(" at {}", location.pointer)).unwrap_or_default());
    let advice = match location.map(|location| location.pointer.as_str()) {
        Some("/title" | "/subtitle") => "shorten it, write it without a line break or enlarge the part; a longer explanation belongs in a text of the slide",
        _ => "shorten the text, reduce the number of items, enlarge the part frame or split the slide",
    };
    let (measured, available, _) = text.primary_bounds();
    PartFailure::Overflow(vec![PartOverflow {
        pointer: location.map(|location| location.pointer.clone()),
        message: if text.missing_glyphs { format!("{name} uses glyphs missing from the selected font; choose an installed font that covers it") }
            else { format!("{name} does not fit at {}px ({}); {advice}", misfit.minimum, text.deficit_detail(place)) },
        missing_glyphs: text.missing_glyphs, measured: Some(measured), available: Some(available),
    }])
}

pub(crate) fn measurement_deck(element: &Element, theme: &crate::design::Theme) -> crate::model::Deck {
    let mut design = crate::design::Design { theme: theme.clone(), ..Default::default() };
    design.layouts.truncate(1);
    crate::model::Deck {
        version: 1, title: "Part layout".into(), width: 4096, height: 4096, design: Some(design), embedded_fonts: Vec::new(), auxiliary_design: None,
        slides: vec![crate::model::Slide {
            id: "part-layout".into(), title: "Part layout".into(), background: "@lt1".into(), elements: vec![element.clone()], notes: String::new(),
            notes_paragraphs: Vec::new(), layout_id: None, inherit_background: false, hide_master_graphics: false, native_source_id: None, review: None,
        }],
    }
}

fn measured_slack(element: &Element, theme: &crate::design::Theme, ids: &[String]) -> Result<f64> {
    let measured = crate::layout::measure_drawing(&measurement_deck(element, theme))?;
    let slack = measured.measurements.iter().filter(|measurement| ids.contains(&measurement.element_id))
        .map(|measurement| if measurement.overflow { 0.0 } else { measurement.height - f64::from(measurement.measured_height) }).fold(f64::INFINITY, f64::min);
    Ok(if slack.is_finite() { slack.min(enlarge::slack(element, theme, ids)?).max(0.0) } else { 0.0 })
}

pub(crate) struct LayoutOverflow {
    pub element_id: String,
    pub text: String,
    pub missing_glyphs: bool,
    pub measured_height: u32,
    pub available_height: f64,
    pub measured_width: u32,
    pub available_width: f64,
}

impl LayoutOverflow {
    pub(crate) fn primary_bounds(&self) -> (u32, u32, &'static str) {
        let available_height = self.available_height.floor().max(0.0) as u32;
        let available_width = self.available_width.floor().max(0.0) as u32;
        if self.measured_height > available_height {
            (self.measured_height, available_height, "")
        } else if self.measured_width > available_width {
            (self.measured_width, available_width, "width ")
        } else {
            (self.measured_height, available_height, "")
        }
    }

    pub(crate) fn deficit_detail(&self, place: &str) -> String {
        let (measured, available, axis) = self.primary_bounds();
        if measured > available {
            format!("{place}: {axis}measured {measured}px > available {available}px, over by {}px", measured - available)
        } else {
            format!("{place}: measured {measured}px in {available}px frame")
        }
    }
}

/// A fixed-size text of a part that does not fit (or lacks glyphs): the `create_part` message for it and where the preset says it is.
#[derive(Debug)]
pub(crate) struct PartOverflow {
    /// JSON Pointer into the part spec (`/data/rows/0/from`) when the preset names the text; otherwise the message names its element.
    pub pointer: Option<String>,
    pub message: String,
    pub missing_glyphs: bool,
    pub measured: Option<u32>,
    pub available: Option<u32>,
}

/// Where a text that a preset names is in the part spec: how messages call it (`rows[0].from`) and its JSON Pointer (`/data/rows/0/from`).
#[derive(Clone, Debug)]
pub(crate) struct TextLocation {
    pub place: String,
    pub pointer: String,
}

/// The texts of a part that its preset names, by element ID. A text the preset does not name has no entry.
pub(crate) type TextLocations = std::collections::BTreeMap<String, TextLocation>;

thread_local! { static TEXT_HINT: std::cell::Cell<Option<TextHint>> = const { std::cell::Cell::new(None) }; }

/// How a caller finishes the text of a part whose frames are sized from their text: the size it raises text to, the line spacing it gives it
/// and the gap after a paragraph (a multiple of the size), and the factors by which it then fits the part's width and height to its own
/// frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextHint {
    pub floor: f64,
    pub line_spacing: crate::rich_text::Spacing,
    pub paragraph_spacing: f64,
    pub horizontal: f64,
    pub vertical: f64,
}

struct RestoreTextHint(Option<TextHint>);
impl Drop for RestoreTextHint { fn drop(&mut self) { TEXT_HINT.with(|hint| hint.set(self.0)); } }

/// Runs `render` for a part that the caller will finish as `hint` says, so that a frame that is sized from its text is sized for the text as it
/// ends up. Without a hint such a frame follows the preset's own text sizes.
pub(crate) fn with_text_hint<T>(hint: Option<TextHint>, render: impl FnOnce() -> T) -> T {
    let _restore = RestoreTextHint(TEXT_HINT.with(|current| current.replace(hint)));
    render()
}

/// The hint that `with_text_hint` announced, `None` outside it.
pub(crate) fn text_hint() -> Option<TextHint> { TEXT_HINT.with(std::cell::Cell::get) }

/// Why a part could not be created. Texts that do not fit at their fixed size are all collected, so a caller can report every one
/// of them; `create_part` and the other single-error callers report the first.
#[derive(Debug)]
pub(crate) enum PartFailure { Error(Error), Overflow(Vec<PartOverflow>) }

impl From<Error> for PartFailure { fn from(error: Error) -> Self { Self::Error(error) } }

impl PartFailure {
    pub(crate) fn into_error(self) -> Error {
        match self {
            Self::Error(error) => error,
            Self::Overflow(overflows) => Error::Invalid(overflows.into_iter().next().map_or_else(|| "part text does not fit".into(), |overflow| overflow.message)),
        }
    }
}

/// Every text of the part (including table cells) that overflows its frame or lacks glyphs, in drawing order.
pub(crate) fn layout_overflows(element: &Element, theme: &crate::design::Theme) -> Result<Vec<LayoutOverflow>> {
    let measured = crate::layout::measure_drawing(&measurement_deck(element, theme))?;
    let elements = crate::model::element_list(std::slice::from_ref(element));
    Ok(measured.measurements.iter().filter(|measurement| measurement.overflow || measurement.missing_glyphs > 0).map(|measurement| {
        let cell = measurement.element_id.strip_suffix(']').and_then(|rest| rest.rsplit_once('[')).and_then(|(table, coords)| {
            let (row, column) = coords.split_once(',')?;
            Some((table, row.parse::<usize>().ok()?.checked_sub(1)?, column.parse::<usize>().ok()?.checked_sub(1)?))
        });
        let text = elements.iter().find_map(|candidate| match candidate {
            Element::Text { id, text, .. } | Element::Shape { id, text, .. } if *id == measurement.element_id => {
                Some(text.replace('\n', " ").chars().take(40).collect::<String>())
            }
            Element::Table { id, rows, .. } => cell.filter(|(table, ..)| *table == id.as_str())
                .and_then(|(_, row, column)| rows.get(row)?.get(column))
                .map(|cell_text| cell_text.replace('\n', " ").chars().take(40).collect::<String>()),
            _ => None,
        }).unwrap_or_else(|| measurement.element_id.clone());
        LayoutOverflow {
            element_id: measurement.element_id.clone(),
            text,
            missing_glyphs: !measurement.overflow,
            measured_height: measurement.measured_height.ceil() as u32,
            available_height: measurement.height,
            measured_width: measurement.measured_width.ceil() as u32,
            available_width: measurement.width,
        }
    }).collect())
}

pub(crate) fn part_overflow_details(preset: &str, overflows: Vec<LayoutOverflow>, locations: &TextLocations) -> Vec<PartOverflow> {
    overflows.into_iter().map(|overflow| {
        let place = locations.get(&overflow.element_id).map_or(overflow.element_id.as_str(), |location| location.place.as_str());
        let (measured, available, _) = overflow.primary_bounds();
        let detail = overflow.deficit_detail(place);
        let text = &overflow.text;
        PartOverflow {
            pointer: locations.get(&overflow.element_id).map(|location| location.pointer.clone()),
            message: if overflow.missing_glyphs {
                format!("{preset} text \"{text}\" uses glyphs missing from the selected font; choose an installed font that covers it")
            } else {
                format!("{preset} text \"{text}\" does not fit without clipping ({detail}); shorten the text, enlarge the part frame or split the slide")
            },
            missing_glyphs: overflow.missing_glyphs,
            measured: Some(measured),
            available: Some(available),
        }
    }).collect()
}

pub(crate) fn layout_overflow(element: &Element, theme: &crate::design::Theme) -> Result<Option<LayoutOverflow>> {
    Ok(layout_overflows(element, theme)?.into_iter().next())
}

/// How much the frame of a finished text element holds at the size and line height of its first paragraph: the number of lines, the
/// number of full-width characters on one line, and that size. Counted with the measurement of the layout check, so text within both
/// numbers is text that the check accepts. `None` for an element without a text frame, and where the frame holds no line or character.
pub(crate) fn text_capacity(element: &Element, theme: &crate::design::Theme) -> Result<Option<(usize, usize, f64)>> {
    let (Element::Text { font_size, bold, format, .. } | Element::Shape { font_size, bold, format, .. }) = element else { return Ok(None); };
    let [_, _, frame_width, frame_height] = element.content_frame();
    if frame_width <= 0.0 || frame_height <= 0.0 { return Ok(None); }
    // One paragraph like the first, holding `count` full-width characters, in a frame of the same width.
    let probe = |count: usize| -> Result<crate::layout::Measurement> {
        let text = "\u{3042}".repeat(count);
        let mut format = format.clone();
        format.paragraphs.truncate(1);
        if let Some(paragraph) = format.paragraphs.first_mut() {
            paragraph.runs.truncate(1);
            paragraph.space_before = None; paragraph.space_after = None;
            if let Some(run) = paragraph.runs.first_mut() { run.text = text.clone(); run.field = None; }
        }
        crate::layout::graph_rich_metrics(&text, frame_width, 4096.0, *font_size, *bold, &format, theme)
    };
    let fits_a_line = |count: usize| -> Result<bool> { let measured = probe(count)?; Ok(measured.lines == 1 && f64::from(measured.measured_width) <= frame_width + 1.0) };
    let mut characters = 0;
    while characters < 64 && fits_a_line(characters + 1)? { characters += 1; }
    if characters == 0 { return Ok(None); }
    let (one, two) = (probe(characters)?, probe(characters + 1)?);
    let line = f64::from(one.measured_height);
    // What a second line adds, which a text of more than one line pays for each further line.
    let pitch = if two.lines == 2 && two.measured_height > one.measured_height { f64::from(two.measured_height) - line } else { line };
    // The check accepts text up to a pixel beyond the frame.
    if line <= 0.0 || frame_height + 1.0 < line { return Ok(None); }
    let lines = 1 + ((frame_height + 1.0 - line) / pitch).floor() as usize;
    let size = format.paragraphs.first().into_iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.style.font_size).fold(f64::NAN, f64::max);
    Ok(Some((lines, characters, if size.is_nan() { *font_size } else { size })))
}

/// What the preset of a part says about one of its texts that does not fit the finished slide, in place of the general advice: how much
/// the frame of the text holds and what to change. `pointer` is where the text is in the spec (`TextLocation::pointer`), `element` the
/// finished element that shows it. `None` for a preset or a text without advice of its own.
pub(crate) fn fit_advice(spec: &PartSpec, pointer: &str, element: &Element, theme: &crate::design::Theme) -> Result<Option<String>> {
    if let Some(advice) = sequence::fit_advice(spec, pointer, element, theme)? { return Ok(Some(advice)); }
    process::fit_advice(spec, pointer, element, theme)
}

/// Elements are called by the `prefix` and their number. Those of a part with a `root` have the names of `entries`: `names` has them by the places of the elements.
pub(crate) struct Drawing { prefix: String, root: Option<String>, names: std::collections::BTreeMap<usize, String>, pub elements: Vec<Element>, places: std::collections::BTreeMap<String, String>, pointers: std::collections::BTreeMap<String, String>, theme: Option<crate::design::Theme> }
impl Drawing {
    pub fn new(prefix: &str) -> Self { Self { prefix: prefix.into(), root: None, names: Default::default(), elements: Vec::new(), places: Default::default(), pointers: Default::default(), theme: None } }
    /// The drawing of the part `root`, whose elements get their names from `entry`, `frame` and `between`.
    pub fn named(root: &str) -> Self { Self { root: Some(root.into()), ..Self::new(&format!("{root}.unnamed")) } }
    fn call(&mut self, names: impl IntoIterator<Item = String>) {
        let Some(root) = &self.root else { return; };
        self.names.extend(names.into_iter().enumerate().map(|(index, own)| (self.elements.len() + index, format!("{root}.{own}"))));
    }
    /// The next elements are these of the entry `id`. Said right before they are drawn, for the names are those of their places.
    pub fn entry(&mut self, id: &str, roles: &[&str]) { self.call(roles.iter().map(|role| format!("{id}.{role}"))); }
    /// The next elements are these of the part itself.
    pub fn frame(&mut self, roles: &[&str]) { self.call(roles.iter().map(|role| (*role).to_owned())); }
    /// The next element leads from one entry to another.
    pub fn between(&mut self, from: &str, to: &str) { self.call([format!("{from}.to.{to}")]); }
    /// Lets `accent_text` choose by contrast against the colors of this theme.
    pub fn with_theme(mut self, theme: &crate::design::Theme) -> Self { self.theme = Some(theme.clone()); self }
    /// `color` as the color of text of `size` and weight `bold` on `background`: kept while it meets WCAG 2 (3:1 for large text, 4.5:1
    /// otherwise), else the color of the words or of the page (`@dk1`, `@lt1`) that reads best. An accent stays the color of lines and
    /// fills; only text falls back. A palette whose accents all meet the ratio renders as before, and without a theme the color is kept.
    pub fn readable_color(&self, color: &str, background: &str, size: f64, bold: bool) -> String {
        let Some(theme) = &self.theme else { return color.into(); };
        let ratio = |value: &str| crate::design::contrast(value, background, Some(theme)).unwrap_or(f64::MAX);
        if ratio(color) >= crate::review::needed_contrast(size, bold) { return color.into(); }
        [color, "@dk1", "@lt1"].into_iter().reduce(|best, other| if ratio(other) > ratio(best) { other } else { best }).unwrap_or(color).into()
    }
    /// `text` with a preferred `color` that gives way to `@dk1` when it is too pale for `background` (see `readable_color`).
    pub fn text_on(&mut self, text: &str, bounds: [f64; 4], size: f64, color: &str, background: &str, bold: bool, alignment: TextAlign) {
        let color = self.readable_color(color, background, size, bold);
        self.text(text, bounds, size, &color, bold, alignment);
    }
    /// Name the spec field the NEXT element stands for, so an error can say `panels[0].label` instead of an element ID, and where
    /// that field is in the part spec as a JSON Pointer (`/data/rows/0/from`).
    pub fn name_next_at(&mut self, place: String, pointer: String) { let id = self.id(); self.name_at(id, place, pointer); }
    /// Name a specific measured sub-element ID (such as a table cell `{table}[row,col]`).
    pub fn name_at(&mut self, id: String, place: String, pointer: String) { self.places.insert(id.clone(), place); self.pointers.insert(id, pointer); }
    pub fn pointer_of(&self, id: &str) -> Option<&str> { self.pointers.get(id).map(String::as_str) }
    /// Every text named so far, by element ID.
    pub fn locations(&self) -> TextLocations {
        self.pointers.iter().map(|(id, pointer)| (id.clone(), TextLocation { place: self.places.get(id).cloned().unwrap_or_default(), pointer: pointer.clone() })).collect()
    }
    pub fn id(&self) -> String { self.names.get(&self.elements.len()).cloned().unwrap_or_else(|| format!("{}-{}", self.prefix, self.elements.len())) }
    pub fn text(&mut self, text: &str, bounds: [f64; 4], size: f64, color: &str, bold: bool, alignment: TextAlign) {
        let [x, y, width, height] = bounds;
        self.elements.push(Element::Text { visual: None, id: self.id(), x, y, width, height, text: text.into(), font_size: size, color: color.into(), bold, format: TextFormat { alignment, font_family: Some("@minor".into()), ..TextFormat::default() } });
    }
    pub fn rect(&mut self, bounds: [f64; 4], fill: &str) { let [x,y,width,height] = bounds; if width > 0.0 && height > 0.0 { self.elements.push(Element::Rect { visual: None, id: self.id(), x,y,width,height,fill:fill.into() }); } }
    pub fn shape(&mut self, preset: &str, bounds: [f64; 4], fill: &str, stroke: &str) {
        let [x,y,width,height] = bounds;
        self.elements.push(Element::Shape { visual: None, id:self.id(),x,y,width,height,preset:preset.into(),fill:fill.into(),stroke:stroke.into(),stroke_width:1.5,rotation:0.0,text:String::new(),font_size:18.0,color:"@dk1".into(),bold:false,format:TextFormat::default() });
    }
    pub fn polygon(&mut self, points: Vec<[f64; 2]>, fill: &str, stroke: &str) {
        let left = points.iter().map(|point| point[0]).fold(f64::INFINITY, f64::min); let top = points.iter().map(|point| point[1]).fold(f64::INFINITY, f64::min);
        let width = points.iter().map(|point| point[0]).fold(f64::NEG_INFINITY, f64::max) - left; let height = points.iter().map(|point| point[1]).fold(f64::NEG_INFINITY, f64::max) - top;
        if width <= 0.0 || height <= 0.0 { return; }
        let points = points.into_iter().map(|point| [((point[0]-left)/width*1e6).round()/1e6,((point[1]-top)/height*1e6).round()/1e6]).collect();
        self.elements.push(Element::Polygon { visual: None, id:self.id(),x:left,y:top,width,height,points,fill:fill.into(),stroke:stroke.into(),stroke_width:1.0 });
    }
    pub fn line(&mut self, start: [f64; 2], end: [f64; 2], arrow: bool, color: &str) {
        let target=end;let distance=((end[0]-start[0]).powi(2)+(end[1]-start[1]).powi(2)).sqrt();let unit=if distance>0.0 {[(end[0]-start[0])/distance,(end[1]-start[1])/distance]} else {[1.0,0.0]};
        let (start,end) = if start[0] <= end[0] { (start,end) } else { (end,start) };
        self.elements.push(Element::Connector { visual: None, id:self.id(),x:start[0],y:start[1].min(end[1]),width:(end[0]-start[0]).max(0.01),height:(end[1]-start[1]).abs().max(0.01),color:color.into(),stroke_width:1.5,arrow:false,flip_v:end[1]<start[1],start:None,end:None,routing:None });
        if arrow {self.polygon(vec![target,[target[0]-unit[0]*9.0-unit[1]*4.0,target[1]-unit[1]*9.0+unit[0]*4.0],[target[0]-unit[0]*9.0+unit[1]*4.0,target[1]-unit[1]*9.0-unit[0]*4.0]],color,color);}
    }
}

pub(super) fn accent(index: usize) -> String { format!("@accent{}", index % 6 + 1) }
pub(super) fn display(value: f64) -> String { if value.abs() >= 1e9 { format!("{:.2}B",value/1e9) } else if value.abs() >= 1e6 { format!("{:.2}M",value/1e6) } else if value.abs() >= 10000.0 { format!("{:.1}k",value/1000.0) } else if value.fract().abs() < 1e-9 { format!("{value:.0}") } else { format!("{value:.2}") } }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tint_or_a_shade_is_that_of_its_color_and_of_a_gray_where_there_is_none() {
        let theme = crate::design::Theme::default();
        assert_eq!((briefing::mix("@accent1", &theme, 0.88), business::darken("@accent1", &theme, 0.5)), ("E1F0EE".into(), "04403A".into()));
        assert_eq!((briefing::mix("none", &theme, 0.0), business::darken("none", &theme, 0.0)), ("808080".into(), "808080".into()));
        assert_eq!(Drawing::new("part").with_theme(&theme).readable_color("none", "@lt1", 14.0, false), "none");
    }

    #[test]
    fn removed_title_band_rejects_crossing_body_without_mutating_it() {
        let mut element: Element = serde_json::from_value(json!({"type":"text","id":"crossing",
            "x":40,"y":76,"width":300,"height":24,"text":"Synthetic unit","font_size":14,"color":"@dk1","bold":false})).unwrap();
        let before = serde_json::to_value(&element).unwrap();
        let error = transform_layout_element(&mut element, 1.0, 1.0, 88.0).unwrap_err().to_string();
        assert!(error.contains("part body crosses the removed title band"), "{error}");
        assert!(error.contains("text \"Synthetic unit\"") && error.contains("y=76") && error.contains("88"), "{error}");
        assert!(error.contains("show_title:true"), "{error}");
        assert_eq!(serde_json::to_value(&element).unwrap(), before);
        let mut boundary = element.clone();
        if let Element::Text { y, .. } = &mut boundary { *y = 88.0; }
        transform_layout_element(&mut boundary, 1.0, 1.0, 88.0).unwrap();
        assert_eq!(aspect::frame(&boundary)[1], 0.0);
    }

    /// A layout stretches a drawing as every other place does that stretches frames alone: what lies on its side goes along its own sides, at every depth, the
    /// tracks of a table add up to its frame, and texts and lines stay as they are.
    #[test]
    fn a_layout_stretches_the_frames_of_a_drawing_alone() {
        let bar = |id: &str, rotation: f64| json!({"type":"shape","id":id,"x":20,"y":40,"width":100,"height":40,"preset":"rect","fill":"@lt2","stroke":"@dk1","stroke_width":2,"rotation":rotation,"text":"Words","font_size":20,"color":"@dk1","bold":false,
            "format":{"padding":{"left":8,"right":8,"top":4,"bottom":4}}});
        let mut group: Element = serde_json::from_value(json!({"type":"group","id":"group","x":0,"y":88,"width":400,"height":200,"view_width":400,"view_height":200,"children":[
            bar("upright", 0.0), bar("on its side", 90.0),
            {"type":"table","id":"table","x":200,"y":0,"width":200,"height":80,"rows":[["One","Two"]],"font_size":20,"format":{"column_widths":{"unit":"absolute","values":[150,50]}}},
            {"type":"group","id":"inner","x":200,"y":100,"width":160,"height":100,"view_width":160,"view_height":100,"children":[bar("deep", 90.0)]},
        ]})).unwrap();
        let before = crate::model::element_list(std::slice::from_ref(&group)).into_iter().map(|element| serde_json::to_value(element).unwrap()).collect::<Vec<_>>();
        transform_layout_element(&mut group, 0.5, 1.0, 88.0).unwrap();
        let after = crate::model::element_list(std::slice::from_ref(&group)).into_iter().map(|element| serde_json::to_value(element).unwrap()).collect::<Vec<_>>();
        let place = |id: &str| aspect::frame(crate::model::element_list(std::slice::from_ref(&group)).into_iter().find(|element| element.bounds().0 == id).unwrap());
        assert_eq!((place("group"), place("inner")), ([0.0, 0.0, 200.0, 200.0], [100.0, 100.0, 80.0, 100.0]));
        assert_eq!(place("upright"), [10.0, 40.0, 50.0, 40.0]);
        // Drawn 40 px wide and 100 px high around (70, 60), and 20 px wide around (35, 60) now.
        assert_eq!((place("on its side"), place("deep")), ([-15.0, 50.0, 100.0, 20.0], [-15.0, 50.0, 100.0, 20.0]));
        for (before, after) in before.iter().zip(&after) { for field in ["font_size", "stroke_width"] { assert_eq!(before[field], after[field], "{field} of {}", before["id"]); } }
        let table = after.iter().find(|element| element["id"] == "table").unwrap();
        assert_eq!(table["format"]["column_widths"]["values"], json!([75.0, 25.0]));
    }

    #[test]
    fn titleless_venn_layout_preserves_body_content_for_all_variants() {
        for variant in ["balanced", "focus", "labeled"] {
            let spec = PartSpec {
                version: 1, preset: format!("venn/{variant}"), title: "Synthetic title".into(), subtitle: "Synthetic subtitle".into(),
                data: PartData::Items {
                    items: ["A", "B", "C"].into_iter().take(if variant == "focus" { 3 } else { 2 })
                        .map(|label| PartItem { label: label.into(), detail: String::new(), value: None }).collect(),
                    center: "Both".into(),
                },
                layout: None,
            };
            let original = create("venn", &spec).unwrap();
            let Element::Group { children: original_children, .. } = &original else { panic!("expected a group") };
            let mut positioned = spec.clone();
            positioned.layout = Some(PartLayout { x: 40.0, y: 160.0, width: 1152.0, height: 424.0, show_title: false, fit: PartFit::Stretch });
            let Element::Group { x, y, width, height, children, .. } = create("venn", &positioned).unwrap() else { panic!("expected a group") };
            assert_eq!([x, y, width, height], [40.0, 160.0, 1152.0, 424.0]);
            assert_eq!(children.len(), original_children.len() - 2);
            if variant == "focus" {
                assert_eq!(children[0].bounds().2, 0.0);
                assert!((children[0].bounds().4 - 296.0 * 424.0 / 432.0).abs() < 0.000001);
            }
            for (child, before) in children.iter().zip(&original_children[2..]) {
                let (_, left, top, width, height) = child.bounds();
                assert!(left >= 0.0 && top >= 0.0 && left + width <= 1152.0 && top + height <= 424.001, "{variant}: {:?}", child.bounds());
                if let (Element::Text { text, .. }, Element::Text { text: original_text, .. }) = (child, before) { assert_eq!(text, original_text); }
            }
        }
    }

    #[test]
    fn bounded_layout_normalizes_nested_geometry_and_absolute_tracks_without_scaling_styles() {
        let rich = json!({"type":"text","id":"rich","x":0,"y":0,"width":200,"height":80,"text":"X","font_size":20,"color":"@dk1","bold":false,
            "format":{"paragraphs":[{"runs":[{"text":"X","style":{"font_size":28,"bold":true,"italic":true,"color":"@accent1"}}]}]}});
        let table = json!({"type":"table","id":"table","x":200,"y":0,"width":600,"height":300,"rows":[["A","B"],["C","D"]],"font_size":18,
            "format":{"column_widths":{"unit":"absolute","values":[200,400]},"row_heights":{"unit":"absolute","values":[150,150]},
                "cells":[{"row":0,"column":0,"style":{"text_style":{"font_size":32,"bold":true}}}]}});
        let source = json!({"type":"rect","id":"source","x":0,"y":300,"width":80,"height":80,"fill":"@accent1"});
        let target = json!({"type":"rect","id":"target","x":400,"y":300,"width":80,"height":80,"fill":"@accent2"});
        let edge = json!({"type":"connector","id":"edge","x":80,"y":340,"width":320,"height":0.01,"color":"@dk1","stroke_width":2,"arrow":true,
            "start":{"element_id":"source","site":3},"end":{"element_id":"target","site":1},"routing":{"points":[[0,0],[1,0]],"dashed":true}});
        let nested = json!({"type":"group","id":"nested","x":100,"y":100,"width":400,"height":200,"view_width":800,"view_height":400,"children":[rich,table,source,target,edge]});
        let mut element: Element = serde_json::from_value(json!({"type":"group","id":"root","x":64,"y":144,"width":1152,"height":512,"view_width":1152,"view_height":512,"children":[nested]})).unwrap();
        let original = serde_json::to_value(&element).unwrap();
        let layout = PartLayout { x: 20.0, y: 30.0, width: 576.0, height: 512.0, show_title: true, fit: PartFit::Stretch };
        adopt_layout(&mut element, &layout, 0.0, 512.0, &crate::design::Theme::default(), "test/part", &TextLocations::new()).unwrap();
        let result = serde_json::to_value(element).unwrap();
        let nested = &result["children"][0];
        assert_eq!(nested["x"], 50.0);
        assert_eq!(nested["y"], 100.0);
        assert_eq!(nested["width"], 200.0);
        assert_eq!(nested["height"], 200.0);
        assert_eq!(nested["view_width"], 200.0);
        assert_eq!(nested["view_height"], 200.0);
        let before = &original["children"][0]["children"];
        let children = &nested["children"];
        assert_eq!(children[0]["width"], 50.0);
        assert_eq!(children[0]["height"], 40.0);
        assert_eq!(children[0]["font_size"], before[0]["font_size"]);
        assert_eq!(children[0]["format"], before[0]["format"]);
        assert_eq!(children[1]["x"], 50.0);
        assert_eq!(children[1]["width"], 150.0);
        assert_eq!(children[1]["height"], 150.0);
        assert_eq!(children[1]["format"]["column_widths"]["values"], json!([50.0,100.0]));
        assert_eq!(children[1]["format"]["row_heights"]["values"], json!([75.0,75.0]));
        assert_eq!(children[1]["font_size"], before[1]["font_size"]);
        assert_eq!(children[1]["format"]["cells"], before[1]["format"]["cells"]);
        assert_eq!(children[4]["x"], 20.0);
        assert_eq!(children[4]["y"], 170.0);
        assert_eq!(children[4]["width"], 80.0);
        assert_eq!(children[4]["height"], 0.005);
        for field in ["routing", "start", "end", "stroke_width"] { assert_eq!(children[4][field], before[4][field], "{field}"); }
    }

    #[test]
    fn bounded_layout_rejects_rich_table_and_shape_clipping_and_subminimum_text() {
        for child in [
            json!({"type":"text","id":"rich","x":0,"y":88,"width":600,"height":20,"text":"X","font_size":18,"color":"@dk1","bold":false,
                "format":{"paragraphs":[{"runs":[{"text":"X","style":{"font_size":32}}]}]}}),
            json!({"type":"table","id":"table","x":0,"y":88,"width":600,"height":20,"rows":[["Table"]],"font_size":18}),
            json!({"type":"shape","id":"shape","x":0,"y":88,"width":600,"height":12,"text":"X","font_size":18,"color":"@dk1","bold":false,"preset":"rect","fill":"@lt1","stroke":"@dk1","stroke_width":1}),
            json!({"type":"text","id":"small","x":0,"y":88,"width":600,"height":20,"text":"X","font_size":11,"color":"@dk1","bold":false}),
        ] {
            let mut element: Element = serde_json::from_value(json!({"type":"group","id":"root","x":64,"y":144,"width":1152,"height":512,"view_width":1152,"view_height":512,"children":[child]})).unwrap();
            let layout = PartLayout { x: 0.0, y: 0.0, width: 1152.0, height: 424.0, show_title: false, fit: PartFit::Stretch };
            assert!(adopt_layout(&mut element, &layout, 88.0, 424.0, &crate::design::Theme::default(), "test/part", &TextLocations::new()).is_err(), "{child}");
        }
    }
}