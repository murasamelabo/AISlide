use super::{count, fit::Fit, look::{current, PartSurface}, Drawing, PartData, PartFailure, PartOverflow, PartSpec};
use crate::{design::Theme, graphs::GraphIcon, model::{Bullet, Crop, Element, TextAlign, TextFormat, TextPadding, VerticalAlign, valid_color, valid_text}, rich_text::{RichParagraph, RichRun, RunStyle, Spacing}, visual::{ShapeAdjustment, VisualStyle}, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// `specialized` presets fit one analysis or modeling method: they stay recommended for agents when their
/// use_when applies, but editors list them after the general variants and never pick them as a category default.
pub(super) struct Preset { pub id: &'static str, pub kind: &'static str, pub name: &'static str, pub specialized: bool, pub use_when: &'static str, pub avoid_when: &'static str }

pub(super) const PRESETS: &[Preset] = &[
    Preset { id: "list-horizontal/icon-cards", kind: "icon_cards", name: "Icon feature cards", specialized: false,
        use_when: "2-6 equal-status concepts that each need a meaningful icon, a heading and a short explanation, optional caption, check points or footer tag. Fixed typography; overflow rejects.",
        avoid_when: "Ordered stages, measured comparisons or two paired alternatives; use flow/cards, a chart or contrast/panels instead. Do not add icons that only decorate." },
    Preset { id: "list/icon-rows", kind: "icon_rows", name: "Icon explanation rows", specialized: false,
        use_when: "2-6 stacked statements, risks or capabilities read top to bottom, each with a meaningful icon, bold heading and supporting detail.",
        avoid_when: "Sequences with handoffs, dense tables, or topics without supporting detail; use flow/cards, a table or list/rows instead." },
    Preset { id: "before-after/shift", kind: "shift_rows", name: "Role and focus shift rows", specialized: false,
        use_when: "2-5 explicit from-to changes such as role, metric or operating-model shifts, optionally with column headings and one explanation per row.",
        avoid_when: "Two broad alternatives explained through paired statements (contrast/panels) or changes without a real from-to relationship." },
    Preset { id: "flow/cards", kind: "step_cards", name: "Step cards", specialized: false,
        use_when: "2-4 ordered steps with a numbered step pill, heading, explanation, optional supplied image or icon, check points and an outcome box.",
        avoid_when: "Unordered peers (list-horizontal/icon-cards) or more than four stages; split long procedures across slides." },
    Preset { id: "list/agenda", kind: "agenda", name: "Numbered agenda", specialized: false,
        use_when: "2-7 agenda or chapter entries with a number badge, heading, optional one-line detail and optional duration or page label.",
        avoid_when: "Content slides or process steps with relationships; use the matching list, flow or diagram preset." },
    Preset { id: "list-enumeration/screenshot-callouts", kind: "screenshot_callouts", name: "Screenshot with numbered callouts", specialized: false,
        use_when: "One approved screenshot with 1-6 numbered UI callouts explained beside it. Callout x/y are 0-1 fractions of the source image, so badges stay on the picture; legend numbers share one uniform pitch.",
        avoid_when: "Decorative photos, more than six callouts, or explanations unrelated to screen positions; use flow/cards images or list/icon-rows instead. Never hand-place numbered legends." },
    Preset { id: "flow/open-steps", kind: "open_steps", name: "Open horizontal steps", specialized: false,
        use_when: "2-5 ordered stages with short labels and explanations beneath one native axis and numbered milestones; no enclosing cards. Fixed typography rejects overflow.",
        avoid_when: "Unordered peers, branching processes or time-proportional schedules; choose open columns, diagram/custom or a Gantt chart." },
    Preset { id: "vertical-flow/rail", kind: "rail_steps", name: "Vertical rail steps", specialized: false,
        use_when: "2-5 ordered stages with one numbered vertical rail and aligned explanations on its right, without enclosing cards. Fixed typography rejects overflow.",
        avoid_when: "Unordered topics or processes with decisions and handoffs; use open lists or flow/swimlane." },
    Preset { id: "flow/roadmap", kind: "roadmap", name: "Phase roadmap", specialized: false,
        use_when: "2-4 successive phases with supplied period labels, priorities and outcomes on one milestone axis. Equal phase spacing is categorical, never proportional to elapsed time.",
        avoid_when: "Date-accurate schedules, parallel workstreams or unconfirmed durations; use a Gantt chart or swimlane. Keep each phase to four short points." },
    Preset { id: "list-horizontal/icon-columns", kind: "icon_columns", name: "Open icon columns", specialized: false,
        use_when: "2-4 equal-status concepts with meaningful supplied icons, headings and short explanations grouped by whitespace, not cards.",
        avoid_when: "Ordered stages or concepts without a meaningful icon; use open steps or list-horizontal/columns. Do not add decorative icons." },
    Preset { id: "list-horizontal/fact-columns", kind: "fact_columns", name: "Open fact columns", specialized: false,
        use_when: "2-6 supplied headline facts with large verbatim value/unit text, a short interpretation and a qualifier preserving each denominator or condition. Values can have different units and are never compared by area or length.",
        avoid_when: "Trends, comparable series or KPI status/change against a target; use a chart or kpi-cards. Never invent, normalize or infer numbers." },
    Preset { id: "list-horizontal/image-columns", kind: "image_columns", name: "Open image columns", specialized: false,
        use_when: "2-4 approved screenshots, product images or evidence figures, fully contained above captions, headings and short explanations; every source image keeps its aspect ratio.",
        avoid_when: "Decorative stock imagery, missing approved images or a process whose sequence matters more than pictures; use open columns or open steps." },
    Preset { id: "list-horizontal/kpi-cards", kind: "kpi_cards", name: "KPI cards", specialized: true,
        use_when: "1-8 headline metrics, each with a large supplied value, unit, change versus a baseline and a good, bad or neutral status. Values are text, so round and format them first.",
        avoid_when: "Trends over time or many comparable numbers; use a chart or table. Do not assign good or bad without an agreed target or baseline." },
    Preset { id: "horizontal-bar-graph/bullet", kind: "bullet_graphs", name: "Bullet graphs", specialized: true,
        use_when: "1-6 metrics compared with a target marker and 1-3 qualitative ranges, one compact row each; set lower_is_better for costs, times or defects.",
        avoid_when: "Metrics without a target or ranges, or values over time; use list-horizontal/kpi-cards or a line chart." },
    Preset { id: "water-fall/variance", kind: "variance", name: "Plan versus actual variance", specialized: true,
        use_when: "2-10 line items with plan and actual values where each gap, colored by whether it helps, and an optional total drive the discussion.",
        avoid_when: "A cumulative bridge from a start value to an end value (water-fall/balanced) or rows measured in different units." },
    Preset { id: "matrix/harvey-balls", kind: "harvey_matrix", name: "Harvey ball comparison", specialized: true,
        use_when: "2-8 options rated on 2-6 criteria with 0-4 quarter levels, optionally explained by a five-entry legend; with both a message band and the legend, up to seven options fit.",
        avoid_when: "Measured numbers (matrix/heatmap or a chart) or ratings without a shared, explained scale." },
    Preset { id: "matrix/heatmap", kind: "heatmap", name: "Heatmap table", specialized: true,
        use_when: "2-10 rows by 2-12 columns of comparable numbers where color intensity around a midpoint reveals hot spots; every value stays printed.",
        avoid_when: "Mixed units, a handful of values or data where position matters more than intensity; use a table or chart." },
    Preset { id: "matrix/raci", kind: "raci", name: "RACI matrix", specialized: true,
        use_when: "2-10 tasks by 2-8 roles with R, A, C, I or A/R assignments; every task needs exactly one A and at least one R. With the legend, up to nine tasks fit.",
        avoid_when: "Reporting lines or ordered handoffs; use tree or flow/swimlane." },
    Preset { id: "matrix/risk", kind: "risk_matrix", name: "Risk matrix", specialized: true,
        use_when: "1-10 risks scored 1-5 for likelihood and impact, placed on a 5x5 grid with a list ranked by likelihood x impact and one action each.",
        avoid_when: "Unscored risks or more than four risks in one cell; use a table. Zones follow the product score (15+, 10-14, 5-9, 1-4)." },
    Preset { id: "vertical-bar-graph/pareto", kind: "pareto", name: "Pareto chart", specialized: true,
        use_when: "3-12 nonnegative causes sorted into a native column chart with the cumulative share and a threshold line on the right-hand percentage axis.",
        avoid_when: "Categories whose order carries meaning, such as time, or negative values; use a column or line chart." },
    Preset { id: "line-graph/control-chart", kind: "control_chart", name: "Control chart", specialized: true,
        use_when: "5-32 sequential measurements checked against a center line and control limits; omitted limits use the individuals chart rule of 3 x average moving range / 1.128, and limits must satisfy lower < center < upper.",
        avoid_when: "Comparing categories or showing goals; use bullet graphs or a line chart." },
    Preset { id: "tree/fishbone", kind: "fishbone", name: "Fishbone diagram", specialized: true,
        use_when: "One effect with 2-6 cause categories and 1-3 short causes each; mark focus causes to highlight what will be addressed first.",
        avoid_when: "Verified causal chains or quantified drivers; use a flow or chart." },
    Preset { id: "flow/swimlane", kind: "swimlane", name: "Swimlane process", specialized: true,
        use_when: "2-5 lanes for roles or systems with 2-16 steps and handoffs across up to seven columns; exception and return flows draw dashed routes through free lane channels and column gutters. Renders through the diagram engine with glued native connectors. Step names must be short where authoring raises the text: at 24px (projection) with three lanes a task box holds two lines of about 3 full-width characters at seven columns, 4 at six, 5 at five and 6 at four or fewer; four or five lanes leave a task box one line, and a decision diamond holds one line of 2 to 4 with three or four lanes and nothing with five. Use fewer columns or lanes, or diagram/custom, for longer names.",
        avoid_when: "Linear steps without handoffs (flow/cards) or processes longer than seven columns; split them across slides." },
    Preset { id: "flow/sequence", kind: "sequence", name: "Sequence diagram", specialized: false,
        use_when: "Who sends what to whom, in order: 2-6 participants (users, systems, services) in a row with a lifeline under each, and 1-12 messages as arrows from top to bottom, such as the steps of a sign-in or an API call. reply draws a dashed return arrow; the same participant in from and to draws a loop beside its lifeline. A label is one line above its arrow in the gap beside the sender, so keep it short: between neighbouring lifelines a label holds about 23 full-width characters at 24px (projection) with two participants, 15 with three, 11 with four, 8 with five and 7 with six, and about nine messages fit at that size.",
        avoid_when: "Steps without a sender and a receiver (flow/open-steps or flow/cards), work by role with decisions and branches (flow/swimlane), or the static structure of a system (diagram/custom or correlation/c4-container). Split a longer exchange across slides." },
    Preset { id: "gantt-chart/schedule", kind: "schedule", name: "Schedule with dates", specialized: false,
        use_when: "What happens when, what is done and which dates must not move: 1-10 tasks with real first and last days (YYYY-MM-DD), optionally under up to four group headings, with a status (planned, active, done, late), a share of progress and an owner, up to six milestones and a line for today when you give the date. Bars and diamonds stand where the calendar puts them, in columns of weeks, months or quarters. At 24px (projection) about seven rows fit, group headings and the row of milestones included.",
        avoid_when: "Two to eight dates without durations (flow/milestones), phases without dates (flow/roadmap) or steps without time (flow/cards). Do not invent dates, owners or progress; leave out what is not known." },
    Preset { id: "flow/milestones", kind: "milestones", name: "Milestones on one axis", specialized: false,
        use_when: "The two to eight dates that matter, in order: each event with a date, a name and one short sentence, above and below one axis in turn; emphasis marks the one event the slide is about. Equal spacing takes any date text such as Q3; proportional spacing sets the events by the time between them and needs days or months (2027-04-01, 2027-04).",
        avoid_when: "Work that lasts from one date to another (gantt-chart/schedule), phases with several points each (flow/roadmap) or steps without dates (flow/open-steps)." },
    Preset { id: "matrix/checks", kind: "checks", name: "Check matrix", specialized: false,
        use_when: "Which option has what: 2-5 options in columns against 2-8 criteria in rows, each cell a tick, a half mark, a cross or a dash (yes, partial, no, na) or a short text such as a price. highlight marks the one column that the slide recommends; its marks alone have the accent colour.",
        avoid_when: "Degrees that need five levels (matrix/harvey-balls), sentences in the cells (matrix/balanced), or one option weighed against itself (contrast/pros-cons). Write an unknown cell as a text such as open; do not guess a mark." },
    Preset { id: "matrix/quadrant", kind: "quadrant", name: "Quadrant on two axes", specialized: false,
        use_when: "Where 1-8 items stand on two named axes, each from 0 to 1, with the numbered list of the items beside the plot: effort against benefit, cost against risk. The four quadrants can have names and one of them a tint; emphasis marks the items that the slide is about. A position is data or a judgement: bind it to its source or assumption.",
        avoid_when: "Measured values that need numbers on the axes (scatter/balanced), risks with a likelihood and an impact from 1 to 5 (matrix/risk), or four blocks of text (matrix/swot). Two items in one place are refused; describe them as one." },
    Preset { id: "matrix/swot", kind: "swot", name: "Four panels, SWOT", specialized: false,
        use_when: "Strengths, weaknesses, opportunities and threats with 1-4 short points each. Without headings the preset writes the four headings and the names of both axes in the language of the text; with four headings of your own it is any other frame of two by two texts, such as start, stop, continue and change.",
        avoid_when: "Items that have a position on two axes (matrix/quadrant) or two sides only (contrast/pros-cons). More than four points in a panel are a list, not a judgement; keep the ones that decide." },
    Preset { id: "contrast/pros-cons", kind: "pros_cons", name: "Pros and cons", specialized: false,
        use_when: "What speaks for one option, what speaks against it and what follows: two lists of 1-6 points, which need not be equally long, and an optional verdict below them.",
        avoid_when: "Several options against the same criteria (matrix/checks or matrix/harvey-balls), or two states compared point by point (contrast/panels)." },
    Preset { id: "list/checklist", kind: "checklist", name: "Checklist with status", specialized: false,
        use_when: "What is done and what is still open: 2-8 items with a status (done, open, blocked, na), each with an optional line of detail, an owner and a due date (YYYY-MM-DD, shown in the language of the text, or a text such as Week 3). Open and blocked items stand out, settled ones step back.",
        avoid_when: "Tasks that last from one date to another (gantt-chart/schedule), work by role (matrix/raci) or points without a status (list/icon-rows). Do not invent owners or dates; leave them out." },
    Preset { id: "layer/stack", kind: "stack", name: "Layers with components", specialized: false,
        use_when: "Which components sit in which layer: 2-6 layers from the top, each with a name, an optional explanation, up to five components and an optional icon, and an optional pillar for what cuts across all layers, such as security or operations. emphasis marks the layer or the component that the slide is about.",
        avoid_when: "Requests and data between components (diagram/custom or correlation/c4-container), who calls whom in order (flow/sequence) or a hierarchy of people (tree/org-chart)." },
    Preset { id: "tree/org-chart", kind: "org_chart", name: "Organization chart", specialized: false,
        use_when: "Who reports to whom, for a company, a unit or a project: 2-15 boxes in up to four levels, each with a name and a role, lines that stay attached to the boxes, and up to two assistants beside the top box. Boxes with nobody below them are stacked under their lead where the width runs out.",
        avoid_when: "A breakdown of topics (tree/balanced) or causes (tree/fishbone), tasks by role (matrix/raci) or relations across branches (diagram/custom). Names of people come from the author; never invent them." },
    Preset { id: "list/code", kind: "code", name: "Code or terminal text", specialized: false,
        use_when: "What exactly to type, or what the system answered: up to 18 lines of up to 80 columns in a monospace font, as code on a light ground or as a terminal on a dark one, with optional line numbers, highlighted lines and up to four numbered remarks. It stays text that can be copied. A full-width character counts as two columns.",
        avoid_when: "A picture of a screen (list-enumeration/screenshot-callouts), a whole file, or calls between systems in order (flow/sequence). Never show real keys or passwords." },
    Preset { id: "flow/sankey", kind: "sankey", name: "Sankey flow", specialized: true,
        use_when: "2-16 nodes in up to five stages where link widths show how quantities split and merge; nodes with inflow and outflow must balance.",
        avoid_when: "Flows that do not balance (add an explicit loss node) or precise value comparison; use a table or bar chart." },
    Preset { id: "flow/journey", kind: "journey", name: "Customer journey map", specialized: true,
        use_when: "2-6 stages with 1-4 text rows such as actions, touchpoints and opportunities, an optional -2..2 emotion curve and one highlighted stage.",
        avoid_when: "Internal procedures with owners (flow/swimlane) or stages without customer-facing content." },
    Preset { id: "correlation/c4-container", kind: "architecture", name: "C4 container diagram", specialized: true,
        use_when: "One system boundary with containers and then databases in at most three rows of up to three (for example six containers and three databases), up to three people and three external systems, and labeled straight relations; a relation that would pass through another box is rejected. Renders through the diagram engine.",
        avoid_when: "Deployment or network topology, or more than twelve elements; use diagram/custom or split the view." },
];

pub(super) const GAP: f64 = 16.0;
const PAD: f64 = 20.0;
const LABEL: f64 = 18.0;
pub(super) const BODY: f64 = 16.0;
/// Allowed `body_size` (px) of the briefing presets; comparison panels use `PANEL_BODY_SIZE_MIN`/`PANEL_BODY_SIZE_MAX`.
pub const BODY_SIZE_MIN: f64 = 14.0;
pub const BODY_SIZE_MAX: f64 = 22.0;
pub(super) const SMALL: f64 = 13.0;
const FIT_MARGIN: f64 = 28.0;
const ROW_PITCH: f64 = 112.0;
const CALLOUT: f64 = 28.0;

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartMessage {
    #[schemars(length(min = 1, max = 120))] pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 160))] pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub color: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IconCard {
    #[schemars(length(min = 1, max = 48))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 64))] pub caption: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 240))] pub detail: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4), inner(length(min = 1, max = 80)))] pub points: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 40))] pub tag: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub icon: Option<GraphIcon>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub accent: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IconRow {
    #[schemars(length(min = 1, max = 60))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 200))] pub detail: String,
    /// Phrases of `detail` shown in bold with the emphasis color; each must occur verbatim and phrases may not overlap.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4), inner(length(min = 1, max = 200)))] pub detail_emphasis: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub icon: Option<GraphIcon>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub accent: Option<String>,
}

/// Splits `detail` into (text, emphasized) pieces at the first occurrence of each emphasis phrase.
fn detail_pieces(detail: &str, emphasis: &[String]) -> Result<Vec<(String, bool)>> {
    if emphasis.len() > 4 { return Err(Error::Limit("a row accepts at most four emphasized phrases".into())); }
    let mut spans = Vec::new();
    for phrase in emphasis {
        valid_text(phrase, 200)?;
        if phrase.trim().is_empty() { return Err(Error::Invalid("an emphasized phrase requires text".into())); }
        let start = detail.find(phrase.as_str()).ok_or_else(|| Error::Invalid(format!("emphasized phrase \"{phrase}\" does not occur verbatim in the row detail")))?;
        spans.push((start, start + phrase.len()));
    }
    spans.sort_unstable();
    if spans.windows(2).any(|pair| pair[0].1 > pair[1].0) { return Err(Error::Invalid("emphasized phrases in one row may not overlap".into())); }
    let mut pieces = Vec::new();
    let mut cursor = 0;
    for (start, end) in spans {
        if start > cursor { pieces.push((detail[cursor..start].to_owned(), false)); }
        pieces.push((detail[start..end].to_owned(), true));
        cursor = end;
    }
    if cursor < detail.len() { pieces.push((detail[cursor..].to_owned(), false)); }
    Ok(pieces)
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShiftRow {
    #[schemars(length(min = 1, max = 48))] pub from: String,
    #[schemars(length(min = 1, max = 48))] pub to: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 64))] pub caption: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 200))] pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StepCard {
    #[schemars(length(min = 1, max = 48))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 240))] pub detail: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 4), inner(length(min = 1, max = 80)))] pub points: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 64))] pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub image: Option<GraphIcon>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub icon: Option<GraphIcon>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgendaItem {
    #[schemars(length(min = 1, max = 60))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 120))] pub detail: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub meta: String,
}

/// `x` and `y` are 0-1 fractions of the source image, measured from its top-left corner.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Callout {
    #[schemars(range(min = 0, max = 1))] pub x: f64,
    #[schemars(range(min = 0, max = 1))] pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub target_region: Option<CalloutRegion>,
    #[schemars(length(min = 1, max = 48))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 200))] pub detail: String,
}

/// A 0-1 rectangle of the source image: `x + width` and `y + height` stay within 1, and the callout's own `x` and `y` lie inside it.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalloutRegion {
    #[schemars(range(min = 0, max = 1))] pub x: f64,
    #[schemars(range(min = 0, max = 1))] pub y: f64,
    #[schemars(range(max = 1), extend("exclusiveMinimum" = 0))] pub width: f64,
    #[schemars(range(max = 1), extend("exclusiveMinimum" = 0))] pub height: f64,
}

impl CalloutRegion {
    fn validate(&self, point: [f64; 2]) -> Result<()> {
        if ![self.x, self.y, self.width, self.height].iter().all(|value| value.is_finite())
            || self.x < 0.0 || self.y < 0.0 || self.width <= 0.0 || self.height <= 0.0 || self.x + self.width > 1.0 || self.y + self.height > 1.0 {
            return Err(Error::Invalid("callout target_region requires a positive 0-1 source-image rectangle within the original".into()));
        }
        if point[0] < self.x || point[0] > self.x + self.width || point[1] < self.y || point[1] > self.y + self.height {
            return Err(Error::Invalid("callout position must lie inside its supplied target_region".into()));
        }
        Ok(())
    }
}

/// The words a preset is found by beyond its name and its use: what authors call the figure it draws. `part_catalog` lists them as `keywords`.
pub(super) fn keywords(id: &str) -> &'static [&'static str] {
    match id {
        "flow/sequence" => &["sequence diagram", "sequence", "message sequence", "interaction", "request and response", "API call", "sign-in flow", "protocol", "handshake", "lifeline", "UML", "シーケンス図", "シーケンス", "やり取り", "メッセージ", "認証フロー"],
        _ => super::figures::keywords(id),
    }
}

pub(super) fn kind(data: &PartData) -> Option<&'static str> {
    Some(match data {
        PartData::IconCards { .. } => "icon_cards",
        PartData::IconRows { .. } => "icon_rows",
        PartData::ShiftRows { .. } => "shift_rows",
        PartData::StepCards { .. } => "step_cards",
        PartData::OpenSteps { .. } => "open_steps",
        PartData::RailSteps { .. } => "rail_steps",
        PartData::Roadmap { .. } => "roadmap",
        PartData::IconColumns { .. } => "icon_columns",
        PartData::FactColumns { .. } => "fact_columns",
        PartData::ImageColumns { .. } => "image_columns",
        PartData::Agenda { .. } => "agenda",
        PartData::ScreenshotCallouts { .. } => "screenshot_callouts",
        PartData::KpiCards { .. } => "kpi_cards",
        PartData::BulletGraphs { .. } => "bullet_graphs",
        PartData::Variance { .. } => "variance",
        PartData::HarveyMatrix { .. } => "harvey_matrix",
        PartData::Heatmap { .. } => "heatmap",
        PartData::Raci { .. } => "raci",
        PartData::RiskMatrix { .. } => "risk_matrix",
        PartData::Pareto { .. } => "pareto",
        PartData::ControlChart { .. } => "control_chart",
        PartData::Fishbone { .. } => "fishbone",
        PartData::Swimlane { .. } => "swimlane",
        PartData::Sequence { .. } => "sequence",
        PartData::Sankey { .. } => "sankey",
        PartData::Journey { .. } => "journey",
        PartData::Architecture { .. } => "architecture",
        PartData::Schedule { .. } => "schedule",
        PartData::Milestones { .. } => "milestones",
        PartData::Checks { .. } => "checks",
        PartData::Quadrant { .. } => "quadrant",
        PartData::Swot { .. } => "swot",
        PartData::ProsCons { .. } => "pros_cons",
        PartData::Checklist { .. } => "checklist",
        PartData::Stack { .. } => "stack",
        PartData::OrgChart { .. } => "org_chart",
        PartData::Code { .. } => "code",
        _ => return None,
    })
}

pub(super) fn field(value: &str, maximum: usize, name: &str, required: bool) -> Result<()> {
    if value.chars().count() > maximum { return Err(Error::Limit(format!("{name} exceeds {maximum} Unicode scalars"))); }
    valid_text(value, maximum)?;
    if value.contains('\r') { return Err(Error::Invalid(format!("{name} must use LF line breaks"))); }
    if value.split('\n').count() > 3 { return Err(Error::Invalid(format!("{name} allows at most three lines"))); }
    if required && value.trim().is_empty() { return Err(Error::Invalid(format!("{name} is required"))); }
    Ok(())
}

pub(super) fn colors(values: &[&Option<String>]) -> Result<()> {
    for value in values.iter().copied().flatten() { valid_color(value)?; }
    Ok(())
}

pub(super) fn body_size(value: Option<f64>) -> Result<()> {
    if value.is_some_and(|size| !size.is_finite() || !(BODY_SIZE_MIN..=BODY_SIZE_MAX).contains(&size)) { return Err(Error::Invalid(format!("body_size must be {BODY_SIZE_MIN}-{BODY_SIZE_MAX}px"))); }
    Ok(())
}

fn picture(value: &Option<GraphIcon>) -> Result<()> {
    if let Some(value) = value { crate::graphs::validate_icon(value)?; }
    Ok(())
}

fn points(values: &[String], name: &str) -> Result<()> {
    if values.len() > 4 { return Err(Error::Limit(format!("{name} allows at most four points"))); }
    for value in values { field(value, 80, name, true)?; }
    Ok(())
}

pub(super) fn message(value: &Option<PartMessage>) -> Result<()> {
    if let Some(value) = value {
        field(&value.text, 120, "message text", true)?;
        field(&value.detail, 160, "message detail", false)?;
        colors(&[&value.fill, &value.color])?;
    }
    Ok(())
}

pub(super) fn validate(data: &PartData) -> Result<()> {
    match data {
        PartData::IconCards { cards, columns, numbered: _, body_size: size, message: band } => {
            count(cards.len(), 2, 6)?;
            let columns = columns.unwrap_or(if cards.len() <= 4 { cards.len() } else { 3 });
            if !(2..=4).contains(&columns) || columns > cards.len() || cards.len().div_ceil(columns) > 2 {
                return Err(Error::Invalid("icon cards require 2-4 columns, at most the card count and at most two rows".into()));
            }
            for card in cards {
                field(&card.label, 48, "card label", true)?; field(&card.caption, 64, "card caption", false)?;
                field(&card.detail, 240, "card detail", false)?; field(&card.tag, 40, "card tag", false)?;
                points(&card.points, "card point")?; picture(&card.icon)?; colors(&[&card.accent])?;
            }
            body_size(*size)?; message(band)?;
        }
        PartData::IconRows { rows, boxed: _, body_size: size, message: band } => {
            count(rows.len(), 2, 6)?;
            for row in rows { field(&row.label, 60, "row label", true)?; field(&row.detail, 200, "row detail", false)?; detail_pieces(&row.detail, &row.detail_emphasis)?; picture(&row.icon)?; colors(&[&row.accent])?; }
            body_size(*size)?; message(band)?;
        }
        PartData::ShiftRows { from_label, to_label, rows, accent, body_size: size, message: band } => {
            count(rows.len(), 2, 5)?;
            field(from_label, 24, "from_label", false)?; field(to_label, 24, "to_label", false)?;
            for row in rows { field(&row.from, 48, "shift from", true)?; field(&row.to, 48, "shift to", true)?; field(&row.caption, 64, "shift caption", false)?; field(&row.detail, 200, "shift detail", false)?; }
            colors(&[accent])?; body_size(*size)?; message(band)?;
        }
        PartData::StepCards { steps, step_label, accent, body_size: size, message: band } => {
            count(steps.len(), 2, 4)?;
            field(step_label, 12, "step_label", false)?;
            if step_label.contains('\n') { return Err(Error::Invalid("step_label must be one line".into())); }
            for step in steps {
                field(&step.label, 48, "step label", true)?; field(&step.detail, 240, "step detail", false)?; field(&step.outcome, 64, "step outcome", false)?;
                points(&step.points, "step point")?; picture(&step.image)?; picture(&step.icon)?;
            }
            colors(&[accent])?; body_size(*size)?; message(band)?;
        }
        PartData::Agenda { items, accent, body_size: size } => {
            count(items.len(), 2, 7)?;
            for item in items {
                field(&item.label, 60, "agenda label", true)?; field(&item.detail, 120, "agenda detail", false)?; field(&item.meta, 16, "agenda meta", false)?;
                if item.meta.contains('\n') { return Err(Error::Invalid("agenda meta must be one line".into())); }
            }
            colors(&[accent])?; body_size(*size)?;
        }
        PartData::ScreenshotCallouts { image, callouts, detail_views, accent, body_size: size, message: band } => {
            count(callouts.len(), 1, 6)?;
            if *detail_views && callouts.len() > 3 { return Err(Error::Invalid("screenshot detail views require 1-3 callouts; split overview and detail pages".into())); }
            crate::graphs::validate_icon(image)?;
            for callout in callouts {
                if ![callout.x, callout.y].iter().all(|value| value.is_finite() && (0.0..=1.0).contains(value)) {
                    return Err(Error::Invalid("callout x/y must be 0-1 fractions of the source image".into()));
                }
                if let Some(region) = &callout.target_region { region.validate([callout.x, callout.y])?; }
                field(&callout.label, 48, "callout label", true)?; field(&callout.detail, 200, "callout detail", false)?;
            }
            colors(&[accent])?; body_size(*size)?; message(band)?;
        }
        PartData::OpenSteps { .. } | PartData::RailSteps { .. } | PartData::Roadmap { .. } | PartData::IconColumns { .. } | PartData::FactColumns { .. } | PartData::ImageColumns { .. } => super::editorial::validate(data)?,
        PartData::Sequence { participants, messages } => super::sequence::validate(participants, messages)?,
        PartData::Schedule { .. } | PartData::Milestones { .. } | PartData::Checks { .. } | PartData::Quadrant { .. } | PartData::Swot { .. } | PartData::ProsCons { .. }
        | PartData::Checklist { .. } | PartData::Stack { .. } | PartData::OrgChart { .. } | PartData::Code { .. } => super::figures::validate(data)?,
        _ => super::business::validate(data)?,
    }
    Ok(())
}

/// The title band of a part that lays itself out in its frame.
pub(super) fn heading(drawing: &mut Drawing, spec: &PartSpec, width: f64) {
    drawing.name_next_at("title".into(), "/title".into());
    drawing.text(&spec.title, [0.0, 0.0, width, 40.0], 28.0, "@dk1", true, TextAlign::Left);
    drawing.name_next_at("subtitle".into(), "/subtitle".into());
    drawing.text(&spec.subtitle, [0.0, 44.0, width, 26.0], 16.0, "@dk2", false, TextAlign::Left);
}

pub(super) fn create(id: &str, spec: &PartSpec, theme: &Theme) -> std::result::Result<(Element, super::TextLocations), PartFailure> {
    use sha2::{Digest, Sha256};
    let (x, y, width, height, show_title) = spec.layout.as_ref().map_or((64.0, 144.0, 1152.0, 512.0, true), |layout| (layout.x, layout.y, layout.width, layout.height, layout.show_title));
    let prefix = format!("{id}-{}", &format!("{:x}", Sha256::digest(crate::canonical::bytes(spec)?))[..10]);
    let top = if show_title { 88.0 } else { 0.0 };
    if width < 320.0 || height - top < 120.0 { return Err(Error::Invalid(format!("{} requires a body region of at least 320x120px", spec.preset)).into()); }
    // A sequence says how many of its messages the frame holds before any of them is drawn.
    if let Some(overflow) = super::sequence::capacity_failure(spec, width, height - top, theme)? { return Err(PartFailure::Overflow(vec![overflow])); }
    let refusals = super::figures::refusals(spec, width, height - top, theme)?;
    if !refusals.is_empty() { return Err(PartFailure::Overflow(refusals)); }
    // The drawn texts that the preset names (for messages, and where each is in the spec as a JSON Pointer), by element ID.
    let build = |shrink: f64| -> Result<(Element, Vec<String>, super::TextLocations)> {
        let mut drawing = Drawing::new(&prefix).with_theme(theme);
        if show_title { heading(&mut drawing, spec, width); }
        let body = [0.0, top, width, height - top];
        let flexible = if super::figures::render(&mut drawing, spec, body, theme)? { Vec::new() } else { render(&mut drawing, &spec.data, body, theme, shrink)? };
        let named = drawing.locations();
        Ok((Element::Group { visual: None, id: id.into(), x, y, width, height, view_width: width, view_height: height, children: drawing.elements }, flexible, named))
    };
    let (mut result, flexible, mut named) = build(0.0)?;
    if !flexible.is_empty() {
        let shrink = (super::measured_slack(&result, theme, &flexible)? - FIT_MARGIN).floor();
        if shrink >= 8.0 {
            let rebuilt = build(shrink)?;
            result = rebuilt.0;
            named = rebuilt.2;
        }
    }
    crate::model::validate_elements(std::slice::from_ref(&result), (4096.0, 4096.0), 0, &mut BTreeSet::new(), &mut 0, &mut 0)?;
    let overflows = super::layout_overflows(&result, theme)?;
    if !overflows.is_empty() {
        return Err(PartFailure::Overflow(overflows.into_iter().map(|overflow| {
            let text = &overflow.text;
            let place = named.get(&overflow.element_id).map_or(overflow.element_id.as_str(), |location| location.place.as_str());
            let (measured_px, available_px, _) = overflow.primary_bounds();
            let detail = overflow.deficit_detail(place);
            // A preset that knows how much the frame of this text holds says so (flow/sequence); the others give the general advice.
            let own = named.get(&overflow.element_id).and_then(|location| {
                let element = crate::model::element_list(std::slice::from_ref(&result)).into_iter().find(|element| element.bounds().0 == overflow.element_id)?;
                super::fit_advice(spec, &location.pointer, element, theme).ok().flatten()
            });
            PartOverflow {
                pointer: named.get(&overflow.element_id).map(|location| location.pointer.clone()),
                message: if overflow.missing_glyphs { format!("{} text \"{text}\" uses glyphs missing from the selected font; choose an installed font that covers it", spec.preset) }
                    else { format!("{} text \"{text}\" does not fit at its fixed font size ({detail}); {}", spec.preset, own.as_deref().unwrap_or("shorten the text, enlarge the part frame or split the slide")) },
                missing_glyphs: overflow.missing_glyphs,
                measured: Some(measured_px),
                available: Some(available_px),
            }
        }).collect()));
    }
    Ok((result, named))
}

pub(super) struct Drawn { pub(super) bottom: f64, pub(super) flexible: Vec<String> }

fn render(drawing: &mut Drawing, data: &PartData, body: [f64; 4], theme: &Theme, shrink: f64) -> Result<Vec<String>> {
    let band = match data {
        PartData::IconCards { message, .. } | PartData::IconRows { message, .. } | PartData::ShiftRows { message, .. } | PartData::StepCards { message, .. }
        | PartData::ScreenshotCallouts { message, .. } => message.as_ref(),
        other => super::business::message_of(other),
    };
    let band_height = band.map(message_height);
    let [left, top, width, height] = body;
    let content = [left, top, width, height - band_height.map_or(0.0, |value| value + GAP)];
    if content[3] < 96.0 { return Err(too_small("the message band and body")); }
    let drawn = match data {
        PartData::IconCards { cards, columns, numbered, body_size, .. } => match current() {
            look if look.surface == PartSurface::EdgeLine => icon_cards(drawing, cards, *columns, *numbered, body_size.unwrap_or(BODY), content, theme, shrink)?,
            look => super::cards::icons(drawing, cards, *columns, *numbered, body_size.unwrap_or(BODY), content, &Fit::new(theme), shrink, look)?,
        },
        PartData::IconRows { rows, boxed, body_size, .. } => icon_rows(drawing, rows, *boxed, body_size.unwrap_or(BODY), content, theme)?,
        PartData::ShiftRows { from_label, to_label, rows, accent, body_size, .. } => shift_rows(drawing, [from_label, to_label], rows, accent.as_deref().unwrap_or("@accent1"), body_size.unwrap_or(BODY), content, theme)?,
        PartData::StepCards { steps, step_label, accent, body_size, .. } => step_cards(drawing, steps, if step_label.is_empty() { "STEP" } else { step_label }, accent.as_deref().unwrap_or("@accent1"), body_size.unwrap_or(BODY), content, theme, shrink)?,
        PartData::Agenda { items, accent, body_size } => agenda(drawing, items, accent.as_deref().unwrap_or("@dk1"), body_size.unwrap_or(14.0), content, theme)?,
        PartData::ScreenshotCallouts { image, callouts, detail_views, accent, body_size, .. } => {
            let accent = accent.as_deref().unwrap_or("@accent1");
            if *detail_views { screenshot_details(drawing, image, callouts, accent, body_size.unwrap_or(BODY), content, theme)? }
            else { screenshot_callouts(drawing, image, callouts, accent, body_size.unwrap_or(BODY), content, theme, shrink)? }
        }
        PartData::OpenSteps { .. } | PartData::RailSteps { .. } | PartData::Roadmap { .. } | PartData::IconColumns { .. } | PartData::FactColumns { .. } | PartData::ImageColumns { .. } => super::editorial::render(drawing, data, content, theme)?,
        PartData::Sequence { participants, messages } => super::sequence::render(drawing, participants, messages, content, theme)?,
        other => super::business::render(drawing, other, content, theme)?,
    };
    // The band below cards has corners like theirs.
    let radius = if matches!(data, PartData::KpiCards { .. } | PartData::IconCards { .. }) { current().radius } else { 0.0 };
    if let (Some(band), Some(band_height)) = (band, band_height) { message_band(drawing, band, [left, drawn.bottom + GAP, width, band_height], radius); }
    Ok(drawn.flexible)
}

/// A tint of `color`, of which the share `white` is white. A theme with light words on a dark page has its tints from the color of the page, or
/// nobody could read those words on them.
pub(super) fn mix(color: &str, theme: &Theme, white: f64) -> String {
    let value = |color: &str| u32::from_str_radix(&crate::design::resolve_color(color, Some(theme)), 16).unwrap_or(0x80_80_80);
    let part = |value: u32, shift: u32| f64::from((value >> shift) & 0xFF);
    let light = |value: u32| part(value, 16) * 0.299 + part(value, 8) * 0.587 + part(value, 0) * 0.114;
    let (color, page) = (value(color), value("@lt1"));
    let page = if light(page) < light(value("@dk1")) { page } else { 0xFF_FF_FF };
    let channel = |shift: u32| (part(color, shift) + (part(page, shift) - part(color, shift)) * white).round() as u8;
    format!("{:02X}{:02X}{:02X}", channel(16), channel(8), channel(0))
}

fn pill_width(text: &str, size: f64) -> f64 {
    text.chars().map(|character| if character.is_ascii() { size * 0.64 } else { size * 1.1 }).sum::<f64>() + 32.0
}

/// The padding inside the pill of a column heading: left, top, right, bottom.
const HEADING_PADDING: [f64; 4] = [10.0, 1.0, 10.0, 1.0];
/// The same inside the pill of an agenda item's time or page.
const META_PADDING: [f64; 4] = [10.0, 0.0, 10.0, 0.0];

/// The width and height of the pill that holds a heading at `size` in a column `column` px wide. Its width is the estimate of `pill_width`,
/// at most the column. Its height is 28px, unless the caller will raise and space the text (`finish`, from guided creation): then the pill is
/// as tall as the text takes once the part is fitted to its frame, measured as the layout check will measure it.
fn heading_pill(heading: &str, size: f64, column: f64, finish: Option<super::TextHint>, theme: &Theme) -> Result<(f64, f64)> {
    let wide = pill_width(heading, size).min(column);
    let Some(finish) = finish else { return Ok((wide, 28.0)); };
    Ok((wide, finished_pill_height(heading, size, true, HEADING_PADDING, wide, finish, theme)?))
}

/// The height that `value` takes at `size` on lines `width` px long once a caller has spaced it as `finish` says (`author_text` in guided
/// creation): the line height of each paragraph, and the gap after all but the last. Measured as the layout check measures the finished text.
pub(super) fn finished_text_height(value: &str, size: f64, bold: bool, width: f64, finish: super::TextHint, theme: &Theme) -> Result<f64> {
    let mut paragraphs = label(value, size, "@dk1", bold);
    let last = paragraphs.len().saturating_sub(1);
    for (index, paragraph) in paragraphs.iter_mut().enumerate() {
        paragraph.line_spacing = Some(Spacing::Percent((finish.line_spacing * 100_000.0).round() as u32));
        paragraph.space_after = Some(Spacing::Percent(if index == last { 0 } else { (finish.paragraph_spacing * 100_000.0).round() as u32 }));
    }
    let plain = crate::rich_text::plain_text(&paragraphs);
    crate::layout::text_height(&plain, width, size, bold, &format(TextAlign::Center, VerticalAlign::Middle, None, paragraphs), theme)
}

/// The height of a pill `wide` px wide with `padding` (left, top, right, bottom) that holds `value` at `size` once the part is fitted to the
/// caller's frame: at least the 28px of a pill that nobody raises.
fn finished_pill_height(value: &str, size: f64, bold: bool, padding: [f64; 4], wide: f64, finish: super::TextHint, theme: &Theme) -> Result<f64> {
    let needed = finished_text_height(value, size, bold, (wide - padding[0] - padding[2]) * finish.horizontal, finish, theme)?;
    // The frame is scaled by `vertical` afterwards, its padding with it, and the text is not: a pixel of slack keeps the check's rounding off it.
    Ok(((needed + 1.0) / finish.vertical + padding[1] + padding[3]).max(28.0))
}

#[derive(Default)]
pub(super) struct Rich(Vec<RichParagraph>);

impl Rich {
    pub(super) fn add(&mut self, value: &str, size: f64, color: &str, bold: bool, after: u32) -> &mut Self { self.lines(value, size, color, bold, after, false) }
    /// `add` with `color` checked against `background` through `Drawing::readable_color` so pale theme accents fall back to `@dk1`.
    pub(super) fn add_on(&mut self, drawing: &Drawing, background: &str, value: &str, size: f64, color: &str, bold: bool, after: u32) -> &mut Self {
        let color = drawing.readable_color(color, background, size, bold);
        self.add(value, size, &color, bold, after)
    }
    pub(super) fn bullet(&mut self, value: &str, size: f64, color: &str, after: u32) -> &mut Self { self.lines(value, size, color, false, after, true) }
    /// One paragraph of differently styled runs, such as a KPI value followed by its unit; empty runs are skipped.
    pub(super) fn runs(&mut self, runs: &[(&str, f64, &str, bool)], after: u32) -> &mut Self {
        let runs: Vec<RichRun> = runs.iter().filter(|run| !run.0.is_empty()).map(|&(value, size, color, bold)| RichRun { text: value.into(), style: RunStyle { bold: Some(bold), font_size: Some(size), color: Some(color.into()), font_family: Some("@minor".into()), ..Default::default() }, field: None }).collect();
        if !runs.is_empty() { self.0.push(RichParagraph { runs, space_after: (after > 0).then_some(Spacing::Points(after)), ..Default::default() }); }
        self
    }
    /// `runs` with each run's color checked against `background` through `Drawing::readable_color`.
    pub(super) fn runs_on(&mut self, drawing: &Drawing, background: &str, runs: &[(&str, f64, &str, bool)], after: u32) -> &mut Self {
        let resolved: Vec<(&str, f64, String, bool)> = runs.iter().filter(|run| !run.0.is_empty())
            .map(|&(value, size, color, bold)| (value, size, drawing.readable_color(color, background, size, bold), bold)).collect();
        let borrowed: Vec<(&str, f64, &str, bool)> = resolved.iter().map(|(value, size, color, bold)| (*value, *size, color.as_str(), *bold)).collect();
        self.runs(&borrowed, after)
    }
    fn lines(&mut self, value: &str, size: f64, color: &str, bold: bool, after: u32, bullet: bool) -> &mut Self {
        if value.is_empty() { return self; }
        let lines: Vec<_> = value.split('\n').collect();
        for (index, line) in lines.iter().enumerate() {
            self.0.push(RichParagraph {
                runs: vec![RichRun { text: (*line).into(), style: RunStyle { bold: Some(bold), font_size: Some(size), color: Some(color.into()), font_family: Some("@minor".into()), ..Default::default() }, field: None }],
                bullet: bullet.then_some(Bullet::Bullet),
                margin_left: bullet.then_some(171_450), indent: bullet.then_some(-171_450),
                space_after: (index + 1 == lines.len() && after > 0).then_some(Spacing::Points(after)),
                ..Default::default()
            });
        }
        self
    }
    pub(super) fn finish(&mut self) -> Vec<RichParagraph> {
        let mut paragraphs = std::mem::take(&mut self.0);
        if let Some(last) = paragraphs.last_mut() { last.space_after = None; }
        paragraphs
    }
}

fn format(alignment: TextAlign, vertical: VerticalAlign, padding: Option<[f64; 4]>, paragraphs: Vec<RichParagraph>) -> TextFormat {
    TextFormat { alignment, vertical, font_family: Some("@minor".into()), padding: padding.map(|[left, top, right, bottom]| TextPadding { left, top, right, bottom }), paragraphs, ..TextFormat::default() }
}

pub(super) fn text(drawing: &mut Drawing, bounds: [f64; 4], paragraphs: Vec<RichParagraph>, alignment: TextAlign, vertical: VerticalAlign) -> Option<String> {
    if paragraphs.is_empty() { return None; }
    let [x, y, width, height] = bounds;
    let id = drawing.id();
    let text = crate::rich_text::plain_text(&paragraphs);
    let (font_size, color, bold) = frame_style(&paragraphs);
    drawing.elements.push(Element::Text { visual: None, id: id.clone(), x, y, width, height, text, font_size, color, bold, format: format(alignment, vertical, None, paragraphs) });
    Some(id)
}

// Native reopen derives frame styles from the first run; matching them keeps later part updates writable.
fn frame_style(paragraphs: &[RichParagraph]) -> (f64, String, bool) {
    let style = paragraphs.first().and_then(|paragraph| paragraph.runs.first()).map(|run| &run.style);
    (style.and_then(|style| style.font_size).unwrap_or(BODY), style.and_then(|style| style.color.clone()).unwrap_or_else(|| "@dk1".into()), style.and_then(|style| style.bold).unwrap_or(false))
}

pub(super) struct Fill<'a> { pub(super) preset: &'a str, pub(super) fill: &'a str, pub(super) stroke: &'a str, pub(super) stroke_width: f64, pub(super) radius: Option<i32> }

impl<'a> Fill<'a> {
    pub(super) fn solid(preset: &'a str, fill: &'a str) -> Self { Self { preset, fill, stroke: fill, stroke_width: 0.75, radius: None } }
    pub(super) fn rounded(mut self, radius: i32) -> Self { self.radius = Some(radius); self }
}

pub(super) fn shape(drawing: &mut Drawing, style: Fill<'_>, bounds: [f64; 4], content: Option<(Vec<RichParagraph>, TextAlign, [f64; 4])>) {
    let [x, y, width, height] = bounds;
    let id = drawing.id();
    let (text, font_size, color, bold, format) = match content {
        Some((paragraphs, alignment, padding)) => { let (size, color, bold) = frame_style(&paragraphs); (crate::rich_text::plain_text(&paragraphs), size, color, bold, format(alignment, VerticalAlign::Middle, Some(padding), paragraphs)) }
        None => (String::new(), BODY, "@dk1".into(), false, TextFormat::default()),
    };
    let visual = style.radius.map(|value| VisualStyle { adjustments: vec![ShapeAdjustment { name: "adj".into(), value }], ..Default::default() });
    drawing.elements.push(Element::Shape { visual, id, x, y, width, height, preset: style.preset.into(), fill: style.fill.into(), stroke: style.stroke.into(), stroke_width: style.stroke_width, rotation: 0.0, text, font_size, color, bold, format });
}

pub(super) fn label(value: &str, size: f64, color: &str, bold: bool) -> Vec<RichParagraph> { Rich::default().add(value, size, color, bold, 0).finish() }

pub(super) fn label_on(drawing: &Drawing, background: &str, value: &str, size: f64, color: &str, bold: bool) -> Vec<RichParagraph> {
    Rich::default().add_on(drawing, background, value, size, color, bold, 0).finish()
}

pub(super) fn icon(drawing: &mut Drawing, icon: &GraphIcon, center: [f64; 2], size: f64) -> Result<()> {
    let mut picture = crate::graphs::icon_element(&drawing.id(), icon)?;
    if let Element::Picture { x, y, width, height, .. } = &mut picture {
        let scale = size / width.max(*height);
        *width *= scale; *height *= scale;
        *x = center[0] - *width / 2.0; *y = center[1] - *height / 2.0;
    }
    drawing.elements.push(picture);
    Ok(())
}

pub(super) fn badge(drawing: &mut Drawing, value: &GraphIcon, origin: [f64; 2], diameter: f64, fill: &str) -> Result<()> {
    shape(drawing, Fill::solid("ellipse", fill), [origin[0], origin[1], diameter, diameter], None);
    icon(drawing, value, [origin[0] + diameter / 2.0, origin[1] + diameter / 2.0], diameter * 0.58)
}

fn cover(drawing: &mut Drawing, image: &GraphIcon, bounds: [f64; 4]) -> Result<()> {
    let info = crate::media::inspect_raster(&image.base64, &image.mime_type)?;
    let mut picture = crate::graphs::icon_element(&drawing.id(), image)?;
    if let Element::Picture { x, y, width, height, crop, .. } = &mut picture {
        [*x, *y, *width, *height] = bounds;
        let source = f64::from(info.width) / f64::from(info.height);
        let target = bounds[2] / bounds[3];
        *crop = if source > target { let excess = (1.0 - target / source) / 2.0; Crop { left: excess, right: excess, ..Crop::default() } }
            else { let excess = (1.0 - source / target) / 2.0; Crop { top: excess, bottom: excess, ..Crop::default() } };
    }
    drawing.elements.push(picture);
    Ok(())
}

pub(super) fn too_small(what: &str) -> Error { Error::Invalid(format!("{what} do not fit the part frame at fixed font sizes; enlarge the frame, reduce items or split the slide")) }

fn message_height(band: &PartMessage) -> f64 {
    let lines = band.text.split('\n').count() as f64;
    let detail_lines = if band.detail.is_empty() { 0.0 } else { band.detail.split('\n').count() as f64 };
    (24.0 + 24.0 * lines + if detail_lines > 0.0 { 4.0 + 19.0 * detail_lines } else { 0.0 }).max(52.0).round()
}

fn message_band(drawing: &mut Drawing, band: &PartMessage, frame: [f64; 4], radius: f64) {
    let [x, top, width, band_height] = frame;
    let fill = band.fill.as_deref().unwrap_or("@dk1");
    let color = band.color.as_deref().unwrap_or("@lt1");
    let detail = if band.fill.is_some() { color } else { "@lt1" };
    let ground = if radius > 0.0 { Fill::solid("roundRect", fill).rounded((radius.min(band_height / 2.0) / band_height.min(width) * 100_000.0).round() as i32) } else { Fill::solid("rect", fill) };
    shape(drawing, ground, [x, top, width, band_height], None);
    // Fitting the part to a slide takes a little of the space above and below the words, and a rounded band needs all of its 8 px.
    let inset = if radius > 0.0 { 9.0 } else { 8.0 };
    text(drawing, [x + 24.0, top + inset, width - 48.0, band_height - 2.0 * inset], Rich::default().add(&band.text, 17.0, color, true, 200).add(&band.detail, SMALL, detail, false, 0).finish(), TextAlign::Left, VerticalAlign::Middle);
}

/// The icon cards of earlier versions, with a line in the accent color on top of each.
fn icon_cards(drawing: &mut Drawing, cards: &[IconCard], columns: Option<usize>, numbered: bool, size: f64, frame: [f64; 4], theme: &Theme, shrink: f64) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let columns = columns.unwrap_or(if cards.len() <= 4 { cards.len() } else { 3 });
    let rows = cards.len().div_ceil(columns);
    let card_width = (width - GAP * (columns - 1) as f64) / columns as f64;
    let natural = (height - GAP * (rows - 1) as f64) / rows as f64;
    if card_width < 180.0 || natural < 120.0 { return Err(too_small("icon cards")); }
    let card_height = (natural - shrink).max(120.0);
    let border = mix("@dk2", theme, 0.80);
    let number_color = mix("@dk2", theme, 0.45);
    let has_icon = cards.iter().any(|card| card.icon.is_some());
    let mut flexible = Vec::new();
    for (index, card) in cards.iter().enumerate() {
        let x = left + (index % columns) as f64 * (card_width + GAP);
        let y = top + (index / columns) as f64 * (card_height + GAP);
        let accent = card.accent.as_deref().unwrap_or("@accent1");
        let tint = mix(accent, theme, 0.88);
        shape(drawing, Fill { preset: "rect", fill: "@lt1", stroke: &border, stroke_width: 1.0, radius: None }, [x, y, card_width, card_height], None);
        shape(drawing, Fill::solid("rect", accent), [x, y, card_width, 4.0], None);
        let mut cursor = y + 22.0;
        if let Some(value) = &card.icon { badge(drawing, value, [x + PAD, cursor], 44.0, &tint)?; }
        if numbered {
            let num = label_on(drawing, "@lt1", &format!("{:02}", index + 1), LABEL, &number_color, true);
            text(drawing, [x + card_width - PAD - 64.0, cursor + 6.0, 64.0, 30.0], num, TextAlign::Right, VerticalAlign::Top);
        }
        if has_icon { cursor += 58.0; } else if numbered { cursor += 40.0; }
        let mut bottom = y + card_height - PAD;
        if !card.tag.is_empty() {
            bottom -= 30.0;
            let tag = label_on(drawing, &tint, &card.tag, SMALL, accent, true);
            shape(drawing, Fill::solid("roundRect", &tint).rounded(50000), [x + PAD, bottom, card_width - PAD * 2.0, 30.0], Some((tag, TextAlign::Center, [10.0, 2.0, 10.0, 2.0])));
            bottom -= 12.0;
        }
        if bottom - cursor < 40.0 { return Err(too_small("icon card texts")); }
        let mut content = Rich::default();
        content.add(&card.label, LABEL, "@dk1", true, 600).add(&card.caption, SMALL, "@dk2", false, 800).add(&card.detail, size, "@dk1", false, 800);
        for point in &card.points { content.bullet(point, size, "@dk1", 700); }
        drawing.name_next_at(format!("item {} (cards[{index}])", index + 1), format!("/data/cards/{index}"));
        flexible.extend(text(drawing, [x + PAD, cursor, card_width - PAD * 2.0, bottom - cursor], content.finish(), TextAlign::Left, VerticalAlign::Top));
    }
    Ok(Drawn { bottom: top + rows as f64 * card_height + GAP * (rows - 1) as f64, flexible })
}

fn icon_rows(drawing: &mut Drawing, rows: &[IconRow], boxed: bool, size: f64, frame: [f64; 4], theme: &Theme) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let gap = if boxed { 12.0 } else { 0.0 };
    let row_height = ((height - gap * (rows.len() - 1) as f64) / rows.len() as f64).min(ROW_PITCH);
    if row_height < 52.0 { return Err(too_small("icon rows")); }
    let diameter = if row_height >= 64.0 { 44.0 } else { 36.0 };
    let inset = if boxed { 18.0 } else { 0.0 };
    let border = mix("@dk2", theme, 0.80);
    let pale = mix("@dk2", theme, 0.94);
    let has_icon = rows.iter().any(|row| row.icon.is_some());
    for (index, row) in rows.iter().enumerate() {
        let y = top + index as f64 * (row_height + gap);
        let accent = row.accent.as_deref().unwrap_or("@accent1");
        if boxed { shape(drawing, Fill::solid("roundRect", &pale).rounded(6000), [left, y, width, row_height], None); }
        let mut x = left + inset;
        if has_icon {
            if let Some(value) = &row.icon { badge(drawing, value, [x, y + (row_height - diameter) / 2.0], diameter, &mix(accent, theme, 0.88))?; }
            x += diameter + 16.0;
        }
        let ground = if boxed { pale.as_str() } else { "@lt1" };
        let mut content = Rich::default();
        content.add_on(drawing, ground, &row.label, LABEL, "@dk1", true, 300);
        let pieces = detail_pieces(&row.detail, &row.detail_emphasis)?;
        if pieces.iter().any(|piece| piece.1) {
            // One paragraph of runs: the supplied phrase is bold in the emphasis color (or @dk1 when the accent is too pale for the row background), the rest keeps the detail color.
            let runs: Vec<(&str, f64, &str, bool)> = pieces.iter().map(|(value, emphasized)| (value.as_str(), size, if *emphasized { "@accent2" } else { "@dk2" }, *emphasized)).collect();
            content.runs_on(drawing, ground, &runs, 0);
        } else {
            content.add_on(drawing, ground, &row.detail, size, "@dk2", false, 0);
        }
        drawing.name_next_at(format!("item {} (rows[{index}])", index + 1), format!("/data/rows/{index}"));
        text(drawing, [x, y + 6.0, left + width - inset - x, row_height - 12.0], content.finish(), TextAlign::Left, VerticalAlign::Middle);
        if !boxed && index + 1 < rows.len() { shape(drawing, Fill::solid("rect", &border), [x, y + row_height - 0.5, left + width - x, 1.0], None); }
    }
    Ok(Drawn { bottom: top + rows.len() as f64 * row_height + gap * (rows.len() - 1) as f64, flexible: Vec::new() })
}

fn shift_rows(drawing: &mut Drawing, headings: [&String; 2], rows: &[ShiftRow], accent: &str, size: f64, frame: [f64; 4], theme: &Theme) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let has_detail = rows.iter().any(|row| !row.detail.is_empty());
    let (from_width, to_width) = if has_detail { ((width * 0.22).max(150.0), (width * 0.28).max(190.0)) } else { let from = (width - 50.0) * 0.42; (from, width - 50.0 - from) };
    let chevron_x = left + from_width + 12.0;
    let to_x = chevron_x + 26.0 + 12.0;
    let detail_x = to_x + to_width + 24.0;
    let detail_width = left + width - detail_x;
    if has_detail && detail_width < 160.0 { return Err(too_small("shift explanations")); }
    let neutral = mix("@dk2", theme, 0.88);
    let mut y = top;
    if !headings[0].is_empty() || !headings[1].is_empty() {
        // A heading is drawn in a pill that fits its text. A caller that will raise and space the part's text afterwards (guided creation) says
        // so through `super::text_hint`, and the pill is then sized for the text as it ends up, growing by a line where the text wraps.
        let finish = super::text_hint();
        let size = finish.map_or(SMALL, |finish| SMALL.max(finish.floor));
        let mut pill_height = 0.0_f64;
        for (heading, x, column, fill, color, place, pointer) in [
            (headings[0], left, from_width, mix("@dk2", theme, 0.80), "@dk1".to_string(), "from_label", "/data/from_label"),
            (headings[1], to_x, to_width, mix(accent, theme, 0.84), accent.to_string(), "to_label", "/data/to_label"),
        ] {
            if heading.is_empty() { continue; }
            let (wide, height) = heading_pill(heading, size, column, finish, theme)?;
            pill_height = pill_height.max(height);
            drawing.name_next_at(place.into(), pointer.into());
            let pill_text = label_on(drawing, &fill, heading, size, &color, true);
            shape(drawing, Fill::solid("roundRect", &fill).rounded(50000), [x, y, wide, height], Some((pill_text, TextAlign::Center, HEADING_PADDING)));
        }
        y += pill_height + 12.0;
    }
    let gap = 10.0;
    let row_height = ((top + height - y - gap * (rows.len() - 1) as f64) / rows.len() as f64).min(ROW_PITCH);
    if row_height < 44.0 { return Err(too_small("shift rows")); }
    for (index, row) in rows.iter().enumerate() {
        let row_top = y + index as f64 * (row_height + gap);
        drawing.name_next_at(format!("rows[{index}].from"), format!("/data/rows/{index}/from"));
        shape(drawing, Fill::solid("rect", &neutral), [left, row_top, from_width, row_height], Some((label(&row.from, BODY, "@dk1", false), TextAlign::Center, [12.0, 8.0, 12.0, 8.0])));
        shape(drawing, Fill::solid("chevron", accent), [chevron_x, row_top + row_height / 2.0 - 16.0, 26.0, 32.0], None);
        let destination = Rich::default().add_on(drawing, accent, &row.to, 17.0, "@lt1", true, 200).add_on(drawing, accent, &row.caption, 12.0, "@lt1", false, 0).finish();
        drawing.name_next_at(format!("rows[{index}].to"), format!("/data/rows/{index}/to"));
        shape(drawing, Fill::solid("rect", accent), [to_x, row_top, to_width, row_height], Some((destination, TextAlign::Left, [16.0, 8.0, 12.0, 8.0])));
        if !row.detail.is_empty() {
            drawing.name_next_at(format!("rows[{index}].detail"), format!("/data/rows/{index}/detail"));
            text(drawing, [detail_x, row_top, detail_width, row_height], label(&row.detail, size, "@dk1", false), TextAlign::Left, VerticalAlign::Middle);
        }
    }
    Ok(Drawn { bottom: y + rows.len() as f64 * row_height + gap * (rows.len() - 1) as f64, flexible: Vec::new() })
}

fn step_cards(drawing: &mut Drawing, steps: &[StepCard], step_label: &str, accent: &str, size: f64, frame: [f64; 4], theme: &Theme, shrink: f64) -> Result<Drawn> {
    let [left, top, width, natural] = frame;
    let arrow = 32.0;
    let column = (width - arrow * (steps.len() - 1) as f64) / steps.len() as f64;
    if column < 180.0 { return Err(too_small("step cards")); }
    let has_image = steps.iter().any(|step| step.image.is_some());
    let has_icon = steps.iter().any(|step| step.icon.is_some());
    let has_outcome = steps.iter().any(|step| !step.outcome.is_empty());
    let image_height = if has_image { (natural * 0.40).min(column * 0.62).round() } else { 0.0 };
    let height = (natural - shrink).max(image_height + 160.0).min(natural);
    let mut flexible = Vec::new();
    let tint = mix(accent, theme, 0.88);
    let placeholder = mix("@dk2", theme, 0.94);
    let chevron = mix("@dk2", theme, 0.55);
    let chevron_center = if has_image { top + image_height / 2.0 } else if has_icon { top + 18.0 } else { top + 13.0 };
    for (index, step) in steps.iter().enumerate() {
        let x = left + index as f64 * (column + arrow);
        let mut y = top;
        if has_image {
            match &step.image { Some(image) => cover(drawing, image, [x, y, column, image_height])?, None => shape(drawing, Fill::solid("rect", &placeholder), [x, y, column, image_height], None) }
            y += image_height + 14.0;
        }
        let mut pill_x = x;
        let mut pill_y = y;
        if has_icon {
            if let Some(value) = &step.icon { badge(drawing, value, [x, y], 36.0, &tint)?; }
            pill_x += 48.0;
            pill_y += 5.0;
        }
        let pill = format!("{step_label} {}", index + 1);
        shape(drawing, Fill::solid("roundRect", accent).rounded(50000), [pill_x, pill_y, pill_width(&pill, 12.0).max(72.0).min(x + column - pill_x), 26.0], Some((label_on(drawing, accent, &pill, 12.0, "@lt1", true), TextAlign::Center, [8.0, 0.0, 8.0, 0.0])));
        y += if has_icon { 48.0 } else { 38.0 };
        let mut bottom = top + height;
        if has_outcome {
            bottom -= 52.0;
            if !step.outcome.is_empty() {
                let outcome = label_on(drawing, &tint, &step.outcome, 14.0, accent, true);
                shape(drawing, Fill::solid("rect", &tint), [x, bottom, column, 52.0], Some((outcome, TextAlign::Center, [10.0, 8.0, 10.0, 8.0])));
            }
            bottom -= 12.0;
        }
        if bottom - y < 48.0 { return Err(too_small("step card texts")); }
        let mut content = Rich::default();
        content.add(&step.label, LABEL, "@dk1", true, 600).add(&step.detail, size, "@dk1", false, 800);
        for point in &step.points { content.bullet(point, size, "@dk1", 600); }
        drawing.name_next_at(format!("item {} (steps[{index}])", index + 1), format!("/data/steps/{index}"));
        flexible.extend(text(drawing, [x, y, column, bottom - y], content.finish(), TextAlign::Left, VerticalAlign::Top));
        if index + 1 < steps.len() { shape(drawing, Fill::solid("chevron", &chevron), [x + column + (arrow - 14.0) / 2.0, chevron_center - 13.0, 14.0, 26.0], None); }
    }
    Ok(Drawn { bottom: top + height, flexible })
}

fn agenda(drawing: &mut Drawing, items: &[AgendaItem], fill: &str, size: f64, frame: [f64; 4], theme: &Theme) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let row_height = height / items.len() as f64;
    if row_height < 44.0 { return Err(too_small("agenda items")); }
    let diameter = (row_height - 12.0).min(44.0);
    // The pill of an item's time or page. A caller that will raise and space the part's text afterwards (guided creation) says so through
    // `super::text_hint`: the pills are then drawn at that size, in a column and at a height for the text as it ends up (issue 140), like the
    // column headings of before-after/shift. Without a hint they are 28px high for 13px text.
    let finish = super::text_hint();
    let meta_size = finish.map_or(SMALL, |finish| SMALL.max(finish.floor));
    let meta_width = items.iter().filter(|item| !item.meta.is_empty()).map(|item| pill_width(&item.meta, meta_size)).fold(0.0, f64::max);
    let meta_width = if meta_width > 0.0 { meta_width.max(96.0).min(width * 0.25) } else { 0.0 };
    let mut meta_height = 28.0_f64;
    if let Some(finish) = finish {
        for item in items.iter().filter(|item| !item.meta.is_empty()) { meta_height = meta_height.max(finished_pill_height(&item.meta, meta_size, false, META_PADDING, meta_width, finish, theme)?); }
    }
    let text_left = left + diameter + 24.0;
    let text_right = left + width - if meta_width > 0.0 { meta_width + 24.0 } else { 0.0 };
    let border = mix("@dk2", theme, 0.80);
    let pale = mix("@dk2", theme, 0.92);
    for (index, item) in items.iter().enumerate() {
        let y = top + index as f64 * row_height;
        let middle = y + row_height / 2.0;
        let number = label_on(drawing, fill, &format!("{:02}", index + 1), 15.0, "@lt1", true);
        shape(drawing, Fill::solid("ellipse", fill), [left, middle - diameter / 2.0, diameter, diameter], Some((number, TextAlign::Center, [0.0, 0.0, 0.0, 0.0])));
        drawing.name_next_at(format!("item {} (items[{index}])", index + 1), format!("/data/items/{index}"));
        text(drawing, [text_left, y + 4.0, text_right - text_left, row_height - 8.0], Rich::default().add(&item.label, LABEL, "@dk1", true, 200).add(&item.detail, size, "@dk2", false, 0).finish(), TextAlign::Left, VerticalAlign::Middle);
        if !item.meta.is_empty() { shape(drawing, Fill::solid("roundRect", &pale).rounded(50000), [left + width - meta_width, middle - meta_height / 2.0, meta_width, meta_height], Some((label(&item.meta, meta_size, "@dk2", false), TextAlign::Center, META_PADDING))); }
        if index + 1 < items.len() { shape(drawing, Fill::solid("rect", &border), [text_left, y + row_height - 0.5, left + width - text_left, 1.0], None); }
    }
    Ok(Drawn { bottom: top + height, flexible: Vec::new() })
}

fn number_badge(drawing: &mut Drawing, number: usize, origin: [f64; 2], fill: &str) {
    let style = Fill { preset: "ellipse", fill, stroke: "@lt1", stroke_width: 2.0, radius: None };
    let digits = label_on(drawing, fill, &number.to_string(), 14.0, "@lt1", true);
    shape(drawing, style, [origin[0], origin[1], CALLOUT, CALLOUT], Some((digits, TextAlign::Center, [0.0, 0.0, 0.0, 0.0])));
}

fn screenshot_details(drawing: &mut Drawing, image: &GraphIcon, callouts: &[Callout], accent: &str, size: f64, frame: [f64; 4], theme: &Theme) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let info = crate::media::inspect_raster(&image.base64, &image.mime_type)?;
    let source_width = f64::from(info.width);
    let source_height = f64::from(info.height);
    let scale = ((width * 0.42) / source_width).min(height / source_height);
    let image_width = source_width * scale;
    let image_height = source_height * scale;
    let mut original = crate::graphs::icon_element(&drawing.id(), image)?;
    if let Element::Picture { x, y, width, height, .. } = &mut original { [*x, *y, *width, *height] = [left, top, image_width, image_height]; }
    drawing.elements.push(original);
    let detail_left = left + image_width + 72.0;
    let detail_width = left + width - detail_left;
    let pitch = (height - GAP * callouts.len().saturating_sub(1) as f64) / callouts.len() as f64;
    if detail_width < 280.0 || pitch < 112.0 { return Err(too_small("readable screenshot details; split overview and detail pages")); }
    for (index, callout) in callouts.iter().enumerate() {
        let row_top = top + index as f64 * (pitch + GAP);
        let content = Rich::default().add_on(drawing, "@lt1", &callout.label, LABEL, accent, true, 200).add_on(drawing, "@lt1", &callout.detail, size, "@dk1", false, 0).finish();
        let content_text = crate::rich_text::plain_text(&content);
        let content_format = format(TextAlign::Left, VerticalAlign::Top, None, content.clone());
        let content_height = (crate::layout::text_height(&content_text, detail_width, LABEL, true, &content_format, theme)? + 4.0).ceil();
        let detail_height = pitch - content_height - 12.0;
        if detail_height < 64.0 { return Err(too_small("the screenshot detail and its explanation; split overview and detail pages")); }
        text(drawing, [detail_left, row_top, detail_width, content_height], content, TextAlign::Left, VerticalAlign::Top);
        let zoom = 1.25_f64.max(detail_width / source_width).max(detail_height / source_height);
        let crop_width = (detail_width / zoom).min(source_width);
        let crop_height = (detail_height / zoom).min(source_height);
        if callout.target_region.as_ref().is_some_and(|region| region.width * source_width > crop_width + 0.001 || region.height * source_height > crop_height + 0.001) {
            return Err(Error::Invalid("callout target_region does not fit at readable zoom; enlarge the detail frame or split the slide".into()));
        }
        let center = callout.target_region.as_ref().map_or([callout.x, callout.y], |region| [region.x + region.width / 2.0, region.y + region.height / 2.0]);
        let crop_left = (center[0] * source_width - crop_width / 2.0).clamp(0.0, source_width - crop_width) / source_width;
        let crop_top = (center[1] * source_height - crop_height / 2.0).clamp(0.0, source_height - crop_height) / source_height;
        let crop = Crop { left: crop_left, top: crop_top, right: (1.0 - crop_left - crop_width / source_width).max(0.0), bottom: (1.0 - crop_top - crop_height / source_height).max(0.0) };
        let mut detail = crate::graphs::icon_element(&drawing.id(), image)?;
        if let Element::Picture { x, y, width, height, crop: target, .. } = &mut detail {
            [*x, *y, *width, *height] = [detail_left, row_top + content_height + 12.0, detail_width, detail_height];
            *target = crop;
        }
        drawing.elements.push(detail);
        let highlighted = callout.target_region.as_ref().map_or([left + crop_left * image_width, top + crop_top * image_height, crop_width * scale, crop_height * scale], |region| [left + region.x * image_width, top + region.y * image_height, region.width * image_width, region.height * image_height]);
        shape(drawing, Fill { preset: "rect", fill: "none", stroke: accent, stroke_width: 1.0, radius: None },
            highlighted, None);
        if let Some(region) = &callout.target_region {
            shape(drawing, Fill { preset: "rect", fill: "none", stroke: accent, stroke_width: 1.0, radius: None },
                [detail_left + (region.x - crop_left) * source_width * zoom, row_top + content_height + 12.0 + (region.y - crop_top) * source_height * zoom, region.width * source_width * zoom, region.height * source_height * zoom], None);
        }
        let marker_left = left + image_width + 14.0;
        drawing.line([highlighted[0] + highlighted[2], highlighted[1] + highlighted[3] / 2.0], [marker_left + CALLOUT / 2.0, row_top + CALLOUT / 2.0], false, accent);
        number_badge(drawing, index + 1, [marker_left, row_top], accent);
    }
    Ok(Drawn { bottom: top + height, flexible: Vec::new() })
}

#[allow(clippy::too_many_arguments)]
fn screenshot_callouts(drawing: &mut Drawing, image: &GraphIcon, callouts: &[Callout], accent: &str, size: f64, frame: [f64; 4], theme: &Theme, shrink: f64) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let legend_minimum = 280.0;
    let area_width = width - legend_minimum - 32.0;
    if area_width < 240.0 { return Err(too_small("the screenshot and its callout legend")); }
    let info = crate::media::inspect_raster(&image.base64, &image.mime_type)?;
    let aspect = f64::from(info.width) / f64::from(info.height);
    let (image_width, image_height) = if area_width / height > aspect { (height * aspect, height) } else { (area_width, area_width / aspect) };
    let mut picture = crate::graphs::icon_element(&drawing.id(), image)?;
    if let Element::Picture { x, y, width, height, .. } = &mut picture { [*x, *y, *width, *height] = [left, top, image_width, image_height]; }
    drawing.elements.push(picture);
    shape(drawing, Fill { preset: "rect", fill: "none", stroke: &mix("@dk2", theme, 0.70), stroke_width: 1.0, radius: None }, [left, top, image_width, image_height], None);
    let radius = CALLOUT / 2.0;
    for (index, callout) in callouts.iter().enumerate() {
        if let Some(region) = &callout.target_region {
            shape(drawing, Fill { preset: "rect", fill: "none", stroke: accent, stroke_width: 1.0, radius: None }, [left + region.x * image_width, top + region.y * image_height, region.width * image_width, region.height * image_height], None);
        }
        let center_x = (left + callout.x * image_width).clamp(left + radius, left + image_width - radius);
        let center_y = (top + callout.y * image_height).clamp(top + radius, top + image_height - radius);
        number_badge(drawing, index + 1, [center_x - radius, center_y - radius], accent);
    }
    let legend_left = left + image_width + 32.0;
    let legend_width = left + width - legend_left;
    // Every legend row shares one pitch, sized for the tallest measured row.
    let natural = (height / callouts.len() as f64).min(ROW_PITCH + 20.0);
    let pitch = (natural - shrink).max(56.0);
    if natural < 56.0 { return Err(too_small("callout legend rows")); }
    let mut flexible = Vec::new();
    for (index, callout) in callouts.iter().enumerate() {
        let row_top = top + index as f64 * pitch;
        number_badge(drawing, index + 1, [legend_left, row_top], accent);
        let content = Rich::default().add(&callout.label, LABEL, "@dk1", true, 300).add(&callout.detail, size, "@dk1", false, 0).finish();
        drawing.name_next_at(format!("item {} (callouts[{index}])", index + 1), format!("/data/callouts/{index}"));
        flexible.extend(text(drawing, [legend_left + CALLOUT + 14.0, row_top + 1.0, legend_width - CALLOUT - 14.0, pitch - 16.0], content, TextAlign::Left, VerticalAlign::Top));
    }
    Ok(Drawn { bottom: (top + image_height).max(top + pitch * callouts.len() as f64 - 16.0), flexible })
}
