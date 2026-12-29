//! Proposal mode: planning candidates for a new deck, compiled from a brief the caller writes.
//!
//! The caller, a person or an assistant, reads the user's instruction and states what it knows: the goal, the audience and the points to
//! cover, each with the relation its content has. `propose` answers with alternative outlines, a primary visual and nearby alternatives
//! for every slide, the information each slide needs and the questions that remain. `accept` turns the user's choices into one plan and
//! refuses a choice that the brief rules out, and `alignment` compares a guided input with that plan.
//!
//! Everything here is a fixed rule table. No model is called, the instruction text is not interpreted, and no fact, number or source is
//! invented: the relations and counts are the caller's classification, and the wording of questions and sections is a template to rewrite.

use crate::{guided::{EvidenceKind, GuidedInput}, model::valid_text, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_POINTS: usize = 24;
/// Guided creation accepts this many slides unless `authoring.slide_limit` raises the limit.
const GUIDED_SLIDE_LIMIT: usize = 32;
const NOTE: &str = "Candidates come from fixed rules over the caller's brief; no model was called and the instruction text was not interpreted. Relations and counts are the caller's classification. Questions and section names are templates: rewrite them for the content. Nothing here verifies a fact, a number or a source.";

/// Japanese and English wording of one text, in that order.
type L = [&'static str; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Language { Ja, En }

impl Language {
    fn text(self, text: L) -> String { text[self as usize].to_string() }
}

/// What the deck is for. It selects the outlines and the guided profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    /// The audience approves or chooses something.
    Decision,
    /// The audience understands how something works or why it is so.
    Explanation,
    /// The audience can do something themselves afterwards.
    Training,
    /// The audience learns the current state and what is asked of them.
    Status,
    /// A talk that leaves the audience with a viewpoint or a next action.
    Talk,
}

/// How the deck reaches its audience.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// A speaker presents it.
    Live,
    /// It is read without a speaker.
    ReadAlone,
    /// Participants work along with it.
    HandsOn,
    /// A recorded talk.
    Recorded,
}

/// How the things in one point relate, as the content states it. It selects the visual.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    /// Equal-status items with no order or ranking.
    Peers,
    /// Ordered stages or steps.
    Sequence,
    /// Handoffs between roles or systems.
    Handoff,
    /// Options compared on shared criteria.
    Comparison,
    /// A change from one state to another.
    Change,
    /// A parent-child hierarchy or classification.
    Hierarchy,
    /// Ordered layers.
    Layers,
    /// Components, boundaries and connections.
    Architecture,
    /// A concept, its instances and the relations between concepts.
    Concept,
    /// A loop that returns to its start.
    Cycle,
    /// One effect and its causes.
    Cause,
    /// Phases or a schedule over time.
    Timeline,
    /// Measured values compared across categories.
    Magnitude,
    /// Measured values over time.
    Trend,
    /// Parts of a whole, in numbers.
    Composition,
    /// A few headline numbers or facts.
    Facts,
    /// Risks and their responses.
    Risks,
    /// Who does what for each task.
    Roles,
    /// How to read a real screen or source figure.
    Image,
    /// A single message, quote or decision with no relation to draw.
    Statement,
}

/// What the user asked to leave out. An exclusion removes candidates; it never adds a requirement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Exclusions {
    /// Text only: no diagrams, charts, icons or images.
    pub visuals: bool,
    pub diagrams: bool,
    pub charts: bool,
    pub icons: bool,
    pub images: bool,
}

impl Exclusions {
    fn is_empty(&self) -> bool { *self == Self::default() }
    /// The deck shows no image: the brief excludes images or asks for text only.
    fn no_images(&self) -> bool { self.images || self.visuals }
}

/// One thing the deck has to cover, in the caller's words and classification.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Point {
    #[schemars(length(min = 1, max = 40), regex(pattern = r"^[A-Za-z0-9][A-Za-z0-9_-]*$"))] pub id: String,
    /// What this part of the deck is about, on one line.
    #[schemars(length(min = 1, max = 120), regex(pattern = r"^[^\r\n]*$"))] pub label: String,
    /// How the things in this point relate. Omit it when the content does not say: the proposal then asks.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub relation: Option<Relation>,
    /// How many things are related: steps, options, components, values.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = 1, max = 64))] pub items: Option<usize>,
    /// What supports the point: a source, an assumption, or nothing yet (`unknown`). Omit it when this was not checked.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub evidence: Option<EvidenceKind>,
    /// Whether the measured values this point needs are at hand with their unit, period and denominator.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub quantities: Option<bool>,
    /// Whether an approved image (screenshot, source figure) exists for this point.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub image: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    pub version: u32,
    /// The request in the user's own words. It is recorded with the proposal and not interpreted.
    #[schemars(length(min = 1, max = 2000))] pub instruction: String,
    /// The language of the deck and of the proposal's wording.
    pub language: Language,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub goal: Option<Goal>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(length(min = 1, max = 240))] pub audience: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(length(min = 1, max = 600))] pub purpose: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub delivery: Option<Delivery>,
    /// Speaking time in minutes. With a speaker (`delivery` live, recorded or not stated) it sets the length by a rule of thumb. For a
    /// deck that is read alone or worked through hands-on it is not converted into a number of slides.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = 1, max = 480))] pub minutes: Option<u32>,
    /// The number of slides the user asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = 1, max = 128))] pub slide_count: Option<usize>,
    /// What the deck has to cover, in the order it should appear.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 24))] pub points: Vec<Point>,
    /// True when the user gave the order of the points. Outlines then add slides around the points and move none of them: a slide an
    /// outline adds stays even when a point elsewhere has its relation, and names that point in `overlaps_point`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub keep_order: bool,
    #[serde(default, skip_serializing_if = "Exclusions::is_empty")] pub exclusions: Exclusions,
}

/// The user's choices on a proposal.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    /// The outline the user chose.
    pub outline_id: String,
    /// Slides whose visual differs from the primary candidate: slide ID to a part preset ID, or `text` for a text-led page. A preset
    /// that the brief rules out for the slide is refused with the reason.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")] pub visuals: BTreeMap<String, String>,
    /// Slides the user removed from the outline.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[schemars(length(max = 128))] pub omit: Vec<String>,
    /// True once the user chose or approved the outline and the visuals. The core cannot verify it.
    pub confirmed_by_user: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Need {
    pub item: String,
    /// `provided`, `to_supply`, `to_confirm`, `assumption`, `unknown` or `missing`.
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")] pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    /// `part` (a preset of part_catalog), `template` (a decision table of the consulting profile) or `text` (a text-led page).
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")] pub preset: Option<&'static str>,
    pub name: String,
    pub reason: String,
    /// How many related things one slide holds with this visual.
    #[serde(skip_serializing_if = "Option::is_none")] pub holds: Option<[usize; 2]>,
    /// What the content has to contain for this visual.
    pub needs: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Withheld {
    #[serde(skip_serializing_if = "Option::is_none")] pub preset: Option<&'static str>,
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct VisualChoice {
    pub primary: Candidate,
    /// Listed without their content needs; the plan states the needs of the visual the user chose.
    #[serde(skip_serializing_if = "Vec::is_empty", serialize_with = "listed")] pub alternatives: Vec<Candidate>,
    /// Up to three candidates that the brief rules out, with the reason: an exclusion, values or an image that are not at hand, or a
    /// number of related things that the visual does not hold on one slide.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub withheld: Vec<Withheld>,
    /// Set when no candidate holds the related things on one slide. The primary candidate is then the one that needs the fewest
    /// slides, and this is their number. A plan needs the point divided in the brief, its items reduced, or another choice.
    #[serde(skip_serializing_if = "Option::is_none")] pub split: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")] pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PointProposal {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub relation: Option<Relation>,
    pub role: &'static str,
    /// The reader's question the slide answers; a template to rewrite.
    pub question: String,
    /// Absent until the point has a relation.
    #[serde(skip_serializing_if = "Option::is_none")] pub visual: Option<VisualChoice>,
    /// What the slide needs beyond the content of its visual.
    pub information: Vec<Need>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SuggestedSlide {
    /// The outline slot, such as `overview` or `summary`; the same in every language.
    pub slot: &'static str,
    pub role: &'static str,
    pub section: String,
    /// The reader's question the slide answers; a template to rewrite.
    pub question: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub relation: Option<Relation>,
    pub visual: VisualChoice,
    pub information: Vec<Need>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OutlineSlide {
    pub id: String,
    /// `point`: the slide presents `point_id`, which `points` describes. `suggested`: the outline adds the slide of `slot`, which
    /// `suggested` describes. `placeholder`: the brief has no points yet.
    pub origin: &'static str,
    /// Whether the user can remove the slide in the selection.
    pub optional: bool,
    /// A point carries a slot when it takes the place of the slide the outline would add there: the outline moved it there, or, with
    /// the order kept, it already stands there.
    #[serde(skip_serializing_if = "Option::is_none")] pub slot: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")] pub point_id: Option<String>,
    pub section: String,
    /// The role of a point placed in a slot.
    #[serde(skip_serializing_if = "Option::is_none")] pub role: Option<&'static str>,
    /// What the slot asks of a point placed in it, beyond the information of the point.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub information: Vec<Need>,
    /// Set on a suggested slide when the order of the points is kept and a point elsewhere has the relation of this slot, so the two
    /// may cover the same ground. The user keeps both, removes this slide, or lets the point move by not keeping the order.
    #[serde(skip_serializing_if = "Option::is_none")] pub overlaps_point: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LeftOut { pub slot: &'static str, pub section: String }

#[derive(Clone, Debug, Serialize)]
pub struct Outline {
    pub id: &'static str,
    pub name: String,
    pub summary: String,
    pub use_when: String,
    pub recommended: bool,
    #[serde(skip_serializing_if = "Option::is_none")] pub recommended_because: Option<String>,
    pub slides: Vec<OutlineSlide>,
    /// Suggested slides left out so that the outline meets the requested length.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub left_out_for_length: Vec<LeftOut>,
    /// How many slides the outline has beyond the requested number, or beyond the upper end of the estimate from the minutes.
    #[serde(skip_serializing_if = "is_zero")] pub over_length_by: usize,
    /// How many slides the outline is short of the requested number, or of the lower end of the estimate from the minutes.
    #[serde(skip_serializing_if = "is_zero")] pub under_length_by: usize,
}

fn is_zero(value: &usize) -> bool { *value == 0 }

#[derive(Clone, Debug, Serialize)]
pub struct Budget {
    /// `slide_count`, `minutes_rule_of_thumb` (minutes for a speaker) or `content` (no length applies, so the outlines follow the points).
    pub basis: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")] pub target: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")] pub range: Option<[usize; 2]>,
    pub guided_slide_limit: usize,
    pub note: String,
}

impl Budget {
    /// The most slides the length allows and the fewest it expects; neither when the outlines follow the content.
    fn bounds(&self) -> (Option<usize>, Option<usize>) {
        match self.basis {
            "slide_count" => (self.target, self.target),
            "minutes_rule_of_thumb" => (self.range.map(|range| range[1]), self.range.map(|range| range[0])),
            _ => (None, None),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ProfileChoice {
    pub id: &'static str,
    pub reason: String,
    /// False when no guided profile matches the goal and the nearest one is named.
    pub exact: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct QuestionOption { pub value: String, pub label: String }

#[derive(Clone, Debug, Serialize)]
pub struct Question {
    pub id: &'static str,
    /// `user`: only the user can answer. `author`: the caller answers from the instruction, and asks the user when it cannot.
    #[serde(rename = "for")] pub audience: &'static str,
    /// Whether outlines cannot be proposed until this is answered.
    pub blocking: bool,
    pub question: String,
    pub why: String,
    /// The points the question is about.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub point_ids: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub options: Vec<QuestionOption>,
}

#[derive(Debug, Serialize)]
pub struct Proposal {
    pub version: u32,
    /// `needs_input` when a blocking question remains, otherwise `ready_for_choice`.
    pub status: &'static str,
    pub brief_hash: String,
    pub language: Language,
    #[serde(skip_serializing_if = "Option::is_none")] pub goal: Option<Goal>,
    #[serde(skip_serializing_if = "Option::is_none")] pub profile: Option<ProfileChoice>,
    pub budget: Budget,
    /// Every point of the brief with its visual candidates, once. Outlines refer to them by `point_id`.
    pub points: Vec<PointProposal>,
    /// Every slide an outline adds, once. Outlines refer to them by `slot`.
    pub suggested: Vec<SuggestedSlide>,
    pub outlines: Vec<Outline>,
    /// What the deck as a whole should contain.
    pub information: Vec<Need>,
    pub questions: Vec<Question>,
    pub next_steps: Vec<String>,
    pub note: &'static str,
    pub model_inference: bool,
    pub classification_verified: bool,
    pub facts_verified: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlannedVisual {
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")] pub preset: Option<String>,
    pub name: String,
    /// `recommended` (the primary candidate), `alternative` (another proposed candidate) or `other` (a visual the proposal does not
    /// list for the slide; an open item says so when its fit for the content was not checked).
    pub choice: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")] pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub needs: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlannedSlide {
    pub id: String,
    pub origin: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")] pub slot: Option<&'static str>,
    pub role: &'static str,
    pub section: String,
    pub question: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub point_id: Option<String>,
    /// The label of the point, in the caller's words.
    #[serde(skip_serializing_if = "Option::is_none")] pub label: Option<String>,
    pub visual: PlannedVisual,
    pub information: Vec<Need>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OpenItem {
    /// `deck` or a slide ID.
    pub scope: String,
    pub item: String,
    pub status: &'static str,
    /// How the deck has to show it while it stays open.
    pub handling: String,
}

#[derive(Debug, Serialize)]
pub struct Plan {
    pub version: u32,
    /// Names the content of the plan: two selections that lead to the same plan share it.
    pub plan_hash: String,
    pub brief_hash: String,
    pub instruction: String,
    pub language: Language,
    pub goal: Goal,
    pub profile: ProfileChoice,
    pub outline_id: &'static str,
    pub outline_name: String,
    pub slides: Vec<PlannedSlide>,
    /// The slides the user removed, in the order of the outline.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub omitted: Vec<String>,
    /// One synthetic part input per chosen preset, from part_catalog. It shows the shape only: replace every label, value and image.
    pub inputs: BTreeMap<String, Value>,
    pub information: Vec<Need>,
    pub open_items: Vec<OpenItem>,
    /// A starting value for `authoring` of a guided input.
    pub authoring: Value,
    pub build: Vec<String>,
    pub confirmed_by_user: bool,
    pub note: &'static str,
    pub model_inference: bool,
    pub classification_verified: bool,
    pub facts_verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Difference {
    /// `deck` or a slide ID.
    pub scope: String,
    /// `visual`, `profile` or `language`.
    pub field: &'static str,
    pub planned: String,
    pub supplied: String,
}

#[derive(Debug, Serialize)]
pub struct Alignment {
    pub plan_hash: String,
    /// True when the input has the planned slides once each, in the planned order, with the planned visuals, profile and language.
    /// Planned text-led pages are expected to be absent.
    pub aligned: bool,
    /// Every slide of the plan, the text-led pages included.
    pub planned_slides: usize,
    pub supplied_slides: usize,
    /// Planned slides with a part or a decision table that the input does not contain.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub missing: Vec<String>,
    /// Slides of the input the plan does not contain.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub unplanned: Vec<String>,
    /// Slide IDs that the input repeats, each once. Every copy is compared with the plan, and the order of the input is that of the
    /// first copies.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub duplicated: Vec<String>,
    /// Planned text-led pages the input does not contain: guided creation has no text-only page, so they are added after creation.
    /// A slide the input does supply for one is a `visual` difference.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub added_after_creation: Vec<String>,
    pub order_changed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub differences: Vec<Difference>,
    pub note: &'static str,
    pub model_inference: bool,
    pub classification_verified: bool,
    pub facts_verified: bool,
}

#[derive(Serialize)]
struct Listed<'a> { kind: &'static str, #[serde(skip_serializing_if = "Option::is_none")] preset: Option<&'static str>, name: &'a str, reason: &'a str }

fn listed<S: serde::Serializer>(candidates: &Vec<Candidate>, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_seq(candidates.iter().map(|candidate| Listed { kind: candidate.kind, preset: candidate.preset, name: &candidate.name, reason: &candidate.reason }))
}

fn key<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default()
}

fn hash(value: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(crate::canonical::bytes(value)?)))
}

const GOALS: &[(Goal, L)] = &[
    (Goal::Decision, ["承認や選択を求める", "The audience approves or chooses something"]),
    (Goal::Explanation, ["仕組みや理由を理解してもらう", "The audience understands how something works or why it is so"]),
    (Goal::Training, ["自分でできるようになってもらう", "The audience can do something themselves afterwards"]),
    (Goal::Status, ["状況と依頼事項を伝える", "The audience learns the current state and what is asked of them"]),
    (Goal::Talk, ["講演で考え方や次の行動を持ち帰ってもらう", "A talk that leaves the audience with a viewpoint or a next action"]),
];

const DELIVERIES: &[(Delivery, L)] = &[
    (Delivery::Live, ["話し手が説明する", "A speaker presents it"]),
    (Delivery::ReadAlone, ["話し手なしで読まれる", "It is read without a speaker"]),
    (Delivery::HandsOn, ["参加者が手を動かしながら使う", "Participants work along with it"]),
    (Delivery::Recorded, ["録画して配信する", "A recorded talk"]),
];

const RELATIONS: &[(Relation, L)] = &[
    (Relation::Peers, ["同格の項目（順序も優劣もない）", "Equal-status items with no order or ranking"]),
    (Relation::Sequence, ["順序のある段階や手順", "Ordered stages or steps"]),
    (Relation::Handoff, ["担当やシステムの間の受け渡し", "Handoffs between roles or systems"]),
    (Relation::Comparison, ["共通の基準での選択肢の比較", "Options compared on shared criteria"]),
    (Relation::Change, ["前と後の変化", "A change from one state to another"]),
    (Relation::Hierarchy, ["親子の階層や分類", "A parent-child hierarchy or classification"]),
    (Relation::Layers, ["順序のある層", "Ordered layers"]),
    (Relation::Architecture, ["構成要素・境界・接続", "Components, boundaries and connections"]),
    (Relation::Concept, ["概念とその具体例、概念どうしの関係", "A concept, its instances and the relations between concepts"]),
    (Relation::Cycle, ["最後が最初に戻る繰り返し", "A loop that returns to its start"]),
    (Relation::Cause, ["1つの結果とその原因", "One effect and its causes"]),
    (Relation::Timeline, ["時期・段階・日程", "Phases or a schedule over time"]),
    (Relation::Magnitude, ["項目ごとの量の比較（数値）", "Measured values compared across categories"]),
    (Relation::Trend, ["時間に沿った数値の推移", "Measured values over time"]),
    (Relation::Composition, ["全体に対する内訳（数値）", "Parts of a whole, in numbers"]),
    (Relation::Facts, ["少数の重要な数値や事実", "A few headline numbers or facts"]),
    (Relation::Risks, ["リスクとその対応", "Risks and their responses"]),
    (Relation::Roles, ["作業ごとの役割分担", "Who does what for each task"]),
    (Relation::Image, ["実際の画面や原図の見方", "How to read a real screen or source figure"]),
    (Relation::Statement, ["単独のメッセージ・引用・決定（描く関係がない）", "A single message, quote or decision with no relation to draw"]),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family { List, Diagram, Chart, Figures, Image, Template, Text }

/// One way to draw a relation. `holds` is the range of related things one slide holds, `(0, 0)` when a count does not apply.
struct Entry {
    preset: &'static str,
    family: Family,
    holds: (usize, usize),
    /// Draws measured values, so it needs them at hand.
    quantities: bool,
    /// Every item carries an icon.
    icons: bool,
    name: L,
    reason: L,
    needs: L,
}

const fn entry(preset: &'static str, family: Family, holds: (usize, usize), name: L, reason: L, needs: L) -> Entry {
    Entry { preset, family, holds, quantities: matches!(family, Family::Chart | Family::Figures), icons: false, name, reason, needs }
}

const fn with_icons(mut entry: Entry) -> Entry { entry.icons = true; entry }

/// What the rules look at in a visual. A table entry states it; for a preset outside the tables the part catalog does.
#[derive(Clone, Copy)]
struct Traits { family: Family, quantities: bool, icons: bool, pie: bool, holds: (usize, usize) }

impl Entry {
    fn traits(&self) -> Traits {
        Traits { family: self.family, quantities: self.quantities, icons: self.icons, pie: self.preset.starts_with("pie-chart/"), holds: self.holds }
    }
}

const ITEM_NEEDS: L = ["各項目の見出しと説明（1〜2文）", "A heading and a one- or two-sentence explanation per item"];
const STAGE_NEEDS: L = ["各段階の短い名前と説明", "A short label and an explanation per stage"];
const VALUE_NEEDS: L = ["項目ごとの値と、その単位・対象期間・分母や条件", "A value per category with its unit, period and denominator or condition"];
const GRAPH_NEEDS: L = ["登場するものの名前と、資料が述べている関係（述べていない関係は描かない）", "The named things and only the relations the material states"];

const ROWS: Entry = entry("list/rows", Family::List, (2, 8), ["縦に並べた項目", "Open rows"],
    ["項目が5つ以上あるとき、または説明が長めのときに、上から順に読める", "Reads top to bottom when there are five or more items or longer explanations"], ITEM_NEEDS);
const COLUMNS: Entry = entry("list-horizontal/columns", Family::List, (2, 4), ["横に並べた項目", "Open columns"],
    ["同格の項目を横に並べ、見出しと説明の位置を揃えて読み比べられる", "Equal-status items read across aligned headings and explanations"], ITEM_NEEDS);
const OPEN_STEPS: Entry = entry("flow/open-steps", Family::Diagram, (2, 5), ["番号付きの段階（横の軸）", "Numbered stages on one axis"],
    ["順序のある段階を1本の軸に並べるので、進む向きが一目で分かる", "Ordered stages on one axis show the direction at a glance"], STAGE_NEEDS);
const CUSTOM_DIAGRAM: Entry = entry("diagram/custom", Family::Diagram, (0, 0), ["関係図（ノード・矢印・境界）", "Relationship diagram"],
    ["名前のあるものどうしの関係を、矢印と枠で自由に描ける", "Named things joined by labeled arrows and grouped by boundaries"], GRAPH_NEEDS);
const UNCHARTED: Entry = entry("", Family::Text, (0, 0), ["文字だけのページ", "Text-led page"],
    ["グラフにしない場合に、分かっている傾向を文章で示す", "Without a chart, the page states in text what is known of the trend"],
    ["分かっている傾向（1〜2文）と、値を確かめていない場合はその旨", "What is known of the trend in one or two sentences, and that the values are unconfirmed when they are"]);
const TEXT: Entry = entry("", Family::Text, (0, 0), ["文字だけのページ", "Text-led page"],
    ["描く関係がないので、メッセージを大きく示す", "There is no relation to draw, so the message stands alone"],
    ["1つのメッセージ（1〜2文）と、必要なら補足の一行", "One message of one or two sentences, with a supporting line if needed"]);

const PEERS: &[Entry] = &[
    COLUMNS,
    ROWS,
    entry("list-enumeration/grid", Family::List, (2, 8), ["格子状に並べた項目", "Open grid"],
        ["順序のない短い項目を一覧として見渡せる", "Short unordered items seen at a glance"], ["各項目の短い見出しと説明", "A short heading and explanation per item"]),
    with_icons(entry("list-horizontal/icon-columns", Family::List, (2, 4), ["アイコン付きの項目", "Icon columns"],
        ["各項目を表すアイコンがあると、項目を見分けやすい", "A meaningful icon per item helps to tell the items apart"],
        ["各項目の見出しと説明、内容を表すアイコン", "A heading, an explanation and a meaningful icon per item"])),
];

const SEQUENCE: &[Entry] = &[
    OPEN_STEPS,
    entry("vertical-flow/rail", Family::Diagram, (2, 5), ["番号付きの段階（縦の軸）", "Numbered stages on a vertical rail"],
        ["各段階の説明が長いときに、縦の軸の右へ説明を揃えられる", "Longer explanations align to the right of a vertical rail"], STAGE_NEEDS),
    entry("flow/cards", Family::Diagram, (2, 4), ["段階ごとのカード", "Step cards"],
        ["段階ごとに確認点や成果を添えられる", "Each step can carry check points and an outcome"],
        ["各段階の名前と説明、必要なら確認点と成果", "A label and an explanation per step, with check points and an outcome where needed"]),
    entry("list/balanced", Family::List, (2, 8), ["番号付きの行", "Numbered rows"],
        ["図を使わずに、順序を番号で示す", "Shows the order with numbers, without a diagram"], STAGE_NEEDS),
];

const HANDOFF: &[Entry] = &[
    entry("flow/swimlane", Family::Diagram, (2, 16), ["担当別の流れ図（スイムレーン）", "Swimlane"],
        ["誰から誰へ何が渡るかを、担当ごとの帯で追える", "Shows who passes what to whom, lane by lane"],
        ["担当やシステム（2〜5）、それぞれの作業（合計2〜16）、作業の間の受け渡し", "The roles or systems (2-5), their steps (2-16 in total) and the handoffs between the steps"]),
    CUSTOM_DIAGRAM,
    OPEN_STEPS,
    ROWS,
];

const COMPARISON: &[Entry] = &[
    entry("contrast/panels", Family::Diagram, (2, 2), ["2案の対比パネル", "Two paired panels"],
        ["2つの案を、対になる記述で左右に比べられる", "Two alternatives compared through paired statements"],
        ["2案それぞれの名前と、対になる記述（各1〜5件、同じ件数）", "A label for each alternative and 1-5 paired statements each, the same number on both sides"]),
    entry("contrast/pros-cons", Family::Diagram, (1, 2), ["利点と欠点", "Pros and cons"],
        ["1つの案を採るかどうかを、利点と欠点の両側から判断できる", "One option weighed from both sides: what speaks for it and what against it"],
        ["案の名前、利点と欠点（各1〜6件。同じ件数でなくてよい）、あれば結論の一文", "The option, 1-6 points for it and 1-6 against it (not necessarily as many), and a verdict where there is one"]),
    entry("matrix/labeled", Family::Diagram, (2, 4), ["比較表", "Comparison table"],
        ["2〜4の案を、共通の基準で並べて比べられる", "Two to four options set against shared criteria"],
        ["比べる対象（2〜4）、共通の基準（2〜4）、各マスの短い記述", "The options (2-4), the shared criteria (2-4) and a short text per cell"]),
    entry("matrix/checks", Family::Diagram, (2, 5), ["対応表（チェック印）", "Check matrix"],
        ["どの案がどの条件を満たすかを、印で一目で見比べられる", "Which option meets which criterion, seen at a glance through marks"],
        ["比べる対象（2〜5）、条件（2〜8）、各マスの対応（対応・一部対応・非対応）か短い値。分からないマスは「未確認」と書く", "The options (2-5), the criteria (2-8) and, for every cell, yes, partly or no or a short value; an unknown cell says so"]),
    entry("matrix/harvey-balls", Family::Diagram, (2, 8), ["評価マトリクス（ハーベイボール）", "Rating matrix (Harvey balls)"],
        ["多くの案を、同じ尺度の5段階評価で見渡せる", "Many options rated on one five-level scale"],
        ["比べる対象（2〜8）、基準（2〜6）、同じ尺度での評価（0〜4）と尺度の説明", "The options (2-8), the criteria (2-6) and a 0-4 rating on one explained scale for every cell"]),
    entry("matrix/quadrant", Family::Diagram, (1, 8), ["2軸の配置図（4象限）", "Quadrant on two axes"],
        ["効果と手間のような2つの基準で位置づけ、優先するものを示せる", "Placed by two criteria, such as benefit and effort, so that the ones to prefer stand out"],
        ["2つの軸の名前、各項目（1〜8）の位置と、その位置の根拠", "The names of the two axes, a place on both for each item (1-8) and what that place rests on"]),
    ROWS,
];

const CHANGE: &[Entry] = &[
    entry("before-after/shift", Family::Diagram, (2, 5), ["変化の対応（前→後）", "From-to rows"],
        ["何が何に変わるかを、項目ごとに前後で対応させて示せる", "Each row pairs what it was with what it becomes"],
        ["変わる項目ごとの「前」と「後」", "A from and a to for each change"]),
    entry("contrast/panels", Family::Diagram, (1, 5), ["前後の対比パネル", "Two paired panels"],
        ["変更前と変更後を、それぞれ1つのまとまりとして左右に対比する", "Before and after shown as two whole pictures side by side"],
        ["変更前と変更後それぞれの記述（各1〜5件、同じ件数）", "1-5 statements for before and for after, the same number on both sides"]),
    ROWS,
];

const HIERARCHY: &[Entry] = &[
    entry("tree/balanced", Family::Diagram, (2, 12), ["階層図（ツリー）", "Tree"],
        ["親子の関係を上から下へたどれる", "Parent-child structure read from the top"], ["各要素の名前とその親", "Each element and its parent"]),
    entry("list-set/balanced", Family::Diagram, (2, 6), ["分類ごとのまとまり", "Grouped lists"],
        ["階層が2段のときに、分類とその中身を並べて示せる", "Two levels: the categories and the items in each"],
        ["分類（2〜6）と、各分類の項目（1〜5）", "The categories (2-6) and the items in each (1-5)"]),
    entry("tree/org-chart", Family::Diagram, (2, 15), ["組織図・体制図", "Organization chart"],
        ["誰が、または何が、どこの下に付くかを、名前と役割を添えて示せる", "Who or what belongs under which box, each with a name and a role"],
        ["各部署や担当の名前と役割、その1つ上（合計2〜15）", "The name and role of each unit or person and the one above it (2-15 in total)"]),
    CUSTOM_DIAGRAM,
    ROWS,
];

const LAYERS: &[Entry] = &[
    entry("layer/stack", Family::Diagram, (2, 6), ["層とその中身", "Layers with components"],
        ["順序のある層を上下に積み、各層の役割とそこに入る要素を1枚で示せる", "Ordered layers stacked from the top, each with its role and the components that sit in it"],
        ["各層の名前（上から順に）、分かっていれば役割と、そこに入る要素（各5件まで）、全層にまたがるもの", "The layers from the top and, where known, the role and up to five components of each and what cuts across all of them"]),
    entry("layer/labeled", Family::Diagram, (2, 6), ["層と説明", "Layers with annotations"],
        ["各層の役割を横に書き添えられる", "Each layer carries its role beside it"], ["各層の名前と役割（上から順に）", "A name and a role for each layer, from the top"]),
    CUSTOM_DIAGRAM,
    ROWS,
];

const ARCHITECTURE: &[Entry] = &[
    entry("diagram/custom", Family::Diagram, (0, 0), ["構成図（ノード・矢印・境界）", "Architecture diagram"],
        ["構成要素、境界、要素の間の呼び出しを、名前を付けて描ける", "Named components, the boundaries that group them and the calls between them"],
        ["構成要素の名前と種類、どれが同じ枠に入るか、要素の間の関係とその意味", "The components and their kinds, the boundaries that group them, and each relation with its meaning"]),
    entry("correlation/c4-container", Family::Diagram, (2, 12), ["C4 コンテナ図", "C4 container view"],
        ["1つのシステムの中身と、利用者・外部システムとの関係に絞って示せる", "One system boundary with its containers and databases, its people and the external systems"],
        ["システム名、コンテナとデータベース、利用者、外部システム、それぞれの関係（要素は合計12まで）", "The system, its containers and databases, the people, the external systems and their relations (twelve elements at most)"]),
    ROWS,
];

const CONCEPT: &[Entry] = &[
    entry("diagram/custom", Family::Diagram, (0, 0), ["概念図", "Concept map"],
        ["概念とその具体例、概念どうしの関係を線で結んで示せる", "A concept, its instances and the stated relations between concepts"], GRAPH_NEEDS),
    entry("radiation/balanced", Family::Diagram, (2, 8), ["中心と周辺（放射）", "Hub and spokes"],
        ["1つの中心となる概念と、それに属する要素を示せる", "One central concept and the elements around it"], ["中心の概念と、周りの要素", "The central concept and the elements around it"]),
    COLUMNS,
    ROWS,
];

const CYCLE: &[Entry] = &[
    entry("cycle/balanced", Family::Diagram, (2, 6), ["循環図", "Cycle"],
        ["最後が最初に戻る繰り返しを、輪で示せる", "A loop whose last stage returns to the first"], STAGE_NEEDS),
    OPEN_STEPS,
    ROWS,
];

const CAUSE: &[Entry] = &[
    entry("tree/fishbone", Family::Diagram, (2, 6), ["特性要因図（フィッシュボーン）", "Fishbone"],
        ["1つの結果に対する原因の候補を、分類ごとに整理できる", "Candidate causes of one effect, grouped by category"],
        ["結果（1つ）、原因の分類（2〜6）、各分類の原因（1〜3）。確かめた因果ではなく候補として示す", "One effect, 2-6 cause categories and 1-3 causes in each, shown as candidates and not as verified causes"]),
    entry("diagram/custom", Family::Diagram, (0, 0), ["因果の関係図", "Cause-and-effect diagram"],
        ["因果のつながりが確かめられている場合に、矢印でたどれるように描ける", "When the chain of causes has been verified, it can be drawn with arrows to follow"],
        ["登場するものの名前と、確かめられた因果のつながり（候補にとどまるものは因果として描かない）", "The named things and only the causal links that have been verified; a candidate is not drawn as a cause"]),
    ROWS,
];

const TIMELINE: &[Entry] = &[
    entry("flow/roadmap", Family::Diagram, (2, 4), ["ロードマップ（時期ごとの段階）", "Roadmap"],
        ["2〜4の時期に分けて、各時期の重点と成果を示せる（間隔は時間の長さに比例しない）", "Two to four phases with their priorities and outcomes; the spacing is not proportional to time"],
        ["各時期の呼び名、重点、成果（決まっていない期日は書かない）", "A period label, the priorities and an outcome per phase, without unconfirmed dates"]),
    entry("flow/milestones", Family::Diagram, (2, 8), ["節目の年表（マイルストーン）", "Milestones on one axis"],
        ["大事な日付だけを1本の軸に並べ、それぞれで何が起きるかを示せる", "Only the dates that matter, on one axis, each with what happens then"],
        ["各節目の日付か時期、名前、必要なら一文の説明（決まっていない期日は書かない）", "A date or period, a name and, where needed, one sentence per event, without unconfirmed dates"]),
    entry("gantt-chart/schedule", Family::Diagram, (1, 10), ["日程表（日付のあるガントチャート）", "Schedule with dates (Gantt chart)"],
        ["作業ごとの期間、進み具合、節目を、暦に合わせた軸で示せる", "The span and progress of each task and the milestones, where the calendar puts them"],
        ["各作業（1〜10）の開始日と終了日。分かっていれば担当、状態、節目の日付", "The first and last day of each task (1-10) and, where known, its owner and status and the dates of milestones"]),
    entry("gantt-chart/balanced", Family::Diagram, (1, 8), ["ガントチャート（時期の区切り）", "Gantt chart by period"],
        ["日付が決まっていない作業の開始と終了を、共通の区切りで示せる", "The start and end of tasks without exact dates, on shared periods"],
        ["時間軸の区切り（2〜12）と、各作業（1〜8）の開始・終了", "The periods (2-12) and each task (1-8) with its start and end"]),
    OPEN_STEPS,
    ROWS,
];

const MAGNITUDE: &[Entry] = &[
    entry("horizontal-bar-graph/balanced", Family::Chart, (2, 12), ["横棒グラフ", "Bar chart"],
        ["項目名が長くても読みやすく、大きさを比べられる", "Compares sizes, with room for long category names"], VALUE_NEEDS),
    entry("vertical-bar-graph/balanced", Family::Chart, (2, 12), ["縦棒グラフ", "Column chart"],
        ["項目が少なく名前が短いときに、高さで比べられる", "Compares heights when the categories are few and their names short"], VALUE_NEEDS),
    entry("list-horizontal/fact-columns", Family::Figures, (2, 6), ["主要な数値の列", "Headline facts"],
        ["単位の違う数値を、長さで比べずに1つずつ示せる", "Numbers with different units shown one by one, not compared by length"],
        ["各数値と単位、何の数値か、分母や条件", "Each value with its unit, what it measures and its denominator or condition"]),
    ROWS,
];

const TREND: &[Entry] = &[
    entry("line-graph/balanced", Family::Chart, (2, 32), ["折れ線グラフ", "Line chart"],
        ["時間に沿った変化と傾きを読み取れる", "Shows the change over time and its slope"],
        ["時点ごとの値と、その単位・集計の条件", "A value per point in time with its unit and how it was counted"]),
    entry("vertical-bar-graph/balanced", Family::Chart, (2, 12), ["縦棒グラフ", "Column chart"],
        ["時点が少ないときに、各時点の大きさを比べられる", "Compares each point in time when there are few of them"],
        ["時点ごとの値と、その単位・集計の条件", "A value per point in time with its unit and how it was counted"]),
    UNCHARTED,
];

const COMPOSITION: &[Entry] = &[
    entry("pie-chart/balanced", Family::Chart, (2, 6), ["円グラフ（ドーナツ）", "Doughnut chart"],
        ["全体に占める割合を、少ない区分で示せる", "Shares of one whole, for a few categories"],
        ["区分ごとの値（合計が全体になること）と、その単位・対象期間", "A value per category that adds up to the whole, with its unit and period"]),
    entry("horizontal-bar-graph/balanced", Family::Chart, (2, 12), ["横棒グラフ", "Bar chart"],
        ["区分が多いとき、または差を正確に比べたいときに使える", "For many categories, or when the differences have to be read exactly"], VALUE_NEEDS),
    entry("100-add-vertical-bar-graph/balanced", Family::Chart, (2, 12), ["100% 積み上げ縦棒グラフ", "100% stacked columns"],
        ["複数のグループの内訳を並べて比べられる", "Compares the make-up of several groups"],
        ["グループごと・区分ごとの値と、その単位・対象期間", "A value per group and category with its unit and period"]),
    ROWS,
];

const FACTS: &[Entry] = &[
    entry("list-horizontal/fact-columns", Family::Figures, (2, 6), ["主要な数値の列", "Headline facts"],
        ["重要な数値を、単位と条件を添えて大きく示せる", "Each headline number shown large with its unit and condition"],
        ["各数値と単位、何の数値か、分母や条件", "Each value with its unit, what it measures and its denominator or condition"]),
    entry("list-horizontal/kpi-cards", Family::Figures, (1, 8), ["KPI カード", "KPI cards"],
        ["基準や目標との差と、良し悪しの状態を添えて示せる", "Each metric with its change against a baseline and a status"],
        ["各指標の値と単位、比べる基準（計画や前回）、差、良否を決める基準", "Each metric with its value and unit, the baseline it is compared with, the change and the rule that makes it good or bad"]),
    ROWS,
];

const RISKS: &[Entry] = &[
    entry("matrix/risk", Family::Diagram, (1, 10), ["リスクマトリクス", "Risk matrix"],
        ["発生の可能性と影響の大きさで位置づけ、優先度の順に対応を示せる", "Risks placed by likelihood and impact, each with one action"],
        ["各リスクの内容、発生の可能性と影響の大きさ（各1〜5）、対応", "Each risk with its likelihood and impact (1-5 each) and one action"]),
    ROWS,
    with_icons(entry("list/icon-rows", Family::List, (2, 6), ["アイコン付きの行", "Icon rows"],
        ["採点していないリスクを、内容と対応の一覧として示せる", "Unscored risks listed with their responses"],
        ["各リスクの内容と対応、内容を表すアイコン", "Each risk with its response and a meaningful icon"])),
];

const ROLES: &[Entry] = &[
    entry("matrix/raci", Family::Diagram, (2, 10), ["RACI 表", "RACI matrix"],
        ["作業ごとに、実行・責任・相談・報告の担当を1つの表で示せる", "Who is responsible, accountable, consulted and informed for each task"],
        ["作業（2〜10）、役割（2〜8）、各作業の R・A・C・I（A は必ず1つ、R は1つ以上）", "The tasks (2-10), the roles (2-8) and R, A, C, I per task: exactly one A and at least one R"]),
    entry("list/checklist", Family::List, (2, 8), ["担当と期限の一覧（チェックリスト）", "Checklist with owners"],
        ["作業ごとの担当、期限、済んだかどうかを一覧で示せる", "Each task with its owner, its due date and whether it is done"],
        ["作業（2〜8）と、それぞれの担当、期限、状態（完了・未完了・停止中）", "The tasks (2-8), each with its owner, due date and status: done, open or blocked"]),
    entry("flow/swimlane", Family::Diagram, (2, 16), ["担当別の流れ図（スイムレーン）", "Swimlane"],
        ["担当の間で作業が渡る順序が重要なときに使える", "When the order of the handoffs between the roles matters"],
        ["担当やシステム（2〜5）、それぞれの作業（合計2〜16）、作業の間の受け渡し", "The roles or systems (2-5), their steps (2-16 in total) and the handoffs between the steps"]),
    ROWS,
];

const IMAGE: &[Entry] = &[
    entry("list-enumeration/screenshot-callouts", Family::Image, (1, 6), ["画面と番号付きの説明", "Screenshot with numbered callouts"],
        ["実際の画面の上に番号を置いて、どこを見るかを示せる", "Numbered marks on the real screen show where to look"],
        ["承認済みの画面画像1枚と、説明する箇所（1〜6）の位置と説明", "One approved screenshot and 1-6 places to explain, each with its position"]),
    entry("list-horizontal/image-columns", Family::Image, (2, 4), ["画像の列", "Image columns"],
        ["複数の画面や図を、説明を添えて並べて見せられる", "Several screens or figures side by side with their captions"],
        ["承認済みの画像（2〜4）と、それぞれの見出しと説明", "The approved images (2-4), each with a heading and an explanation"]),
    ROWS,
];

const STATEMENT: &[Entry] = &[TEXT];

const AGENDA: &[Entry] = &[
    entry("list/agenda", Family::List, (2, 7), ["目次（アジェンダ）", "Agenda"],
        ["全体の流れを最初に示し、いまどこの話かを追えるようにする", "Shows the route first, so the audience can follow where they are"],
        ["章の見出し（2〜7）と、必要なら一行の説明や所要時間", "The chapter headings (2-7), each with a one-line detail or a duration where needed"]),
    ROWS,
];

const fn template(preset: &'static str, name: L, reason: L, needs: L) -> Entry { entry(preset, Family::Template, (0, 0), name, reason, needs) }

const DECISION_SUMMARY: &[Entry] = &[template("C02", ["決定事項の要約（C02）", "Decision summary (C02)"],
    ["決めてほしい事項・求める決定・根拠・分析ページを1枚の表で先に示す", "States every decision asked for, with its evidence and analysis pages, in one table up front"],
    ["決めてほしい事項（3〜6件）ごとの問い、求める決定、根拠", "For each of the 3-6 decisions: the question, the decision asked for and its evidence"])];

const DECISION_CLOSE: &[Entry] = &[template("C03", ["決定と次の行動（C03）", "Decision close (C03)"],
    ["同じ決定事項について、担当・期限・判断基準を示して締める", "Closes with the owner, the due date and the criterion of every decision"],
    ["決めてほしい事項ごとの担当、期限、判断基準", "For each decision: its owner, its due date and its criterion"])];

fn entries(relation: Relation) -> &'static [Entry] {
    match relation {
        Relation::Peers => PEERS, Relation::Sequence => SEQUENCE, Relation::Handoff => HANDOFF, Relation::Comparison => COMPARISON,
        Relation::Change => CHANGE, Relation::Hierarchy => HIERARCHY, Relation::Layers => LAYERS, Relation::Architecture => ARCHITECTURE,
        Relation::Concept => CONCEPT, Relation::Cycle => CYCLE, Relation::Cause => CAUSE, Relation::Timeline => TIMELINE,
        Relation::Magnitude => MAGNITUDE, Relation::Trend => TREND, Relation::Composition => COMPOSITION, Relation::Facts => FACTS,
        Relation::Risks => RISKS, Relation::Roles => ROLES, Relation::Image => IMAGE, Relation::Statement => STATEMENT,
    }
}

/// The entries of every table that names part presets.
fn tables() -> impl Iterator<Item = &'static Entry> {
    RELATIONS.iter().flat_map(|(relation, _)| entries(*relation)).chain(AGENDA)
}

/// Every part preset a proposal can name, for the catalog check.
pub fn proposed_presets() -> BTreeSet<&'static str> {
    tables().filter(|entry| !matches!(entry.family, Family::Text | Family::Template)).map(|entry| entry.preset).collect()
}

/// Every part preset a proposal can name with the range of related things it is proposed for, for the check that the part draws
/// both ends of that range.
pub fn proposed_ranges() -> BTreeSet<(&'static str, usize, usize)> {
    tables().filter(|entry| !matches!(entry.family, Family::Text | Family::Template) && entry.holds != (0, 0))
        .map(|entry| (entry.preset, entry.holds.0, entry.holds.1)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SlotVisual { Relation(Relation), Agenda, DecisionSummary, DecisionClose }

/// A slide an outline adds around the points. Slots with a lower `keep` are left out first when the requested length is short.
struct Fixed { key: &'static str, role: &'static str, section: L, question: L, visual: SlotVisual, keep: u8, info: &'static [L] }

enum Slot { Fixed(Fixed), Points }

struct Frame { id: &'static str, name: L, summary: L, use_when: L, body: L, slots: &'static [Slot] }

const fn fixed(key: &'static str, role: &'static str, section: L, question: L, visual: SlotVisual, keep: u8, info: &'static [L]) -> Slot {
    Slot::Fixed(Fixed { key, role, section, question, visual, keep, info })
}

/// `keep` of a slide the outline cannot lose: the decision tables that a multi-page consulting deck opens and closes with.
const REQUIRED: u8 = u8::MAX;

const SUMMARY: Slot = fixed("summary", "summary", ["まとめ", "Summary"],
    ["要点は何で、次に何を確認すればよいか", "What are the key points, and what should the reader check next?"],
    SlotVisual::Relation(Relation::Peers), 3, &[["持ち帰ってほしい要点（2〜4）", "The two to four points to take away"], ["次に取る行動や確認すること", "The next action or what to check next"]]);
const ORIENTATION: Slot = fixed("orientation", "orientation", ["はじめに", "Introduction"],
    ["この資料は何を説明し、読み終えると何が分かるか", "What does this deck explain, and what will the reader know at the end?"],
    SlotVisual::Agenda, 2, &[["扱う範囲と、対象とする版や時点", "The scope, and the version or date it applies to"], ["読み手に前提として求める知識", "What the reader is expected to know already"]]);
const PITFALLS: Slot = fixed("pitfalls", "claim", ["注意点", "Pitfalls"],
    ["どこで間違えやすく、どう避ければよいか", "Where do people go wrong, and how can they avoid it?"],
    SlotVisual::Relation(Relation::Peers), 1, &[["間違えやすい箇所と、その避け方", "The places where mistakes happen and how to avoid each"]]);
const RISK_SLOT: Slot = fixed("risks", "risk", ["リスクと課題", "Risks and issues"],
    ["何が計画を脅かしていて、誰がどう対応するか", "What threatens the plan, and who responds how?"],
    SlotVisual::Relation(Relation::Risks), 1, &[["リスクや課題の内容と対応", "Each risk or issue with its response"], ["対応の担当", "Who owns each response"]]);

const EXPLANATION_FRAMES: &[Frame] = &[
    Frame { id: "overview-first", name: ["全体像から詳細へ", "Overview first"],
        summary: ["最初に全体の構成を見せてから、論点を1つずつ掘り下げる", "Shows the whole first, then goes into each point"],
        use_when: ["読み手が全体をまだ知らず、部分の位置づけから伝えたいとき", "The reader does not know the whole yet and needs to place each part"],
        body: ["詳細", "Details"],
        slots: &[
            ORIENTATION,
            fixed("overview", "overview", ["全体像", "Overview"], ["全体は何でできていて、それぞれがどうつながるか", "What is the whole made of, and how do the parts connect?"],
                SlotVisual::Relation(Relation::Architecture), 4, &[["構成要素の名前と役割", "The components and what each does"], ["要素の間の関係（何が何を呼び、何を渡すか）", "The relations between them: what calls what, and what is passed"]]),
            Slot::Points,
            fixed("limits", "claim", ["対象外と未確認の点", "Limits"], ["どこまでが対象で、何がまだ確かめられていないか", "What is in scope, and what is not verified yet?"],
                SlotVisual::Relation(Relation::Peers), 1, &[["この資料が扱わない範囲", "What this deck does not cover"], ["確かめられていない点", "What has not been verified"]]),
            SUMMARY,
        ] },
    Frame { id: "problem-first", name: ["課題から解決へ", "Problem first"],
        summary: ["いま困っていることから始め、考え方と各論点を解決として示す", "Starts from what hurts today and presents the approach and the points as the answer"],
        use_when: ["読み手が課題を実感していて、なぜその方法なのかを知りたいとき", "The reader feels the problem and wants to know why this approach"],
        body: ["解決の内容", "The solution"],
        slots: &[
            fixed("problem", "claim", ["背景と課題", "Background"], ["いま何が問題で、なぜ説明が必要か", "What is the problem today, and why does it need explaining?"],
                SlotVisual::Relation(Relation::Peers), 4, &[["いま起きている問題（観測した事実）", "The problems seen today, as observed facts"], ["放置した場合の影響", "What happens if nothing changes"]]),
            fixed("approach", "overview", ["解決の考え方", "Approach"], ["どういう考え方で解決し、何がどう変わるか", "What is the idea behind the solution, and what changes?"],
                SlotVisual::Relation(Relation::Change), 4, &[["現状と変更後の違い", "How things are now and how they will be"]]),
            Slot::Points,
            fixed("alternatives", "comparison", ["他の方法との比較", "Alternatives"], ["他の方法と比べて何が違うか", "How does it differ from the other ways?"],
                SlotVisual::Relation(Relation::Comparison), 1, &[["比べる対象と、共通の比較基準", "The options compared and the shared criteria"]]),
            SUMMARY,
        ] },
    Frame { id: "walkthrough", name: ["流れに沿って", "Walkthrough"],
        summary: ["最初から最後までの流れを先に示し、その順に各論点を説明する", "Shows the route from start to end, then explains each point in that order"],
        use_when: ["処理や作業の順序そのものが説明の中心になるとき", "The order of the process is what has to be understood"],
        body: ["各段階", "Each stage"],
        slots: &[
            ORIENTATION,
            fixed("flow", "overview", ["全体の流れ", "The route"], ["最初から最後まで、どの順に進むか", "In what order does it go from start to end?"],
                SlotVisual::Relation(Relation::Sequence), 4, &[["段階の名前と順序（2〜5）", "The two to five stages in their order"]]),
            Slot::Points,
            PITFALLS,
            SUMMARY,
        ] },
];

const DECISION_FRAMES: &[Frame] = &[
    Frame { id: "conclusion-first", name: ["結論から", "Conclusion first"],
        summary: ["決めてほしい事項を最初に示し、根拠となる分析を続け、担当と期限で締める", "Opens with the decisions asked for, follows with the analysis and closes with owners and dates"],
        use_when: ["決める人の時間が限られ、求める決定がはっきりしているとき", "The decision makers have little time and the decisions asked for are clear"],
        body: ["分析", "Analysis"],
        slots: &[
            fixed("decision-summary", "decision", ["決定事項", "Decisions"], ["何を決めてほしいか、その根拠は何か", "What is to be decided, and on what evidence?"], SlotVisual::DecisionSummary, REQUIRED, &[]),
            Slot::Points,
            fixed("decision-close", "decision", ["決定事項", "Decisions"], ["誰がいつまでに何をするか", "Who does what by when?"], SlotVisual::DecisionClose, REQUIRED, &[]),
        ] },
    Frame { id: "options-first", name: ["選択肢の比較から", "Options first"],
        summary: ["決定事項の要約のあとに選択肢の比較を置き、分析とリスクを経て締める", "After the decision summary, compares the options, then gives the analysis and the risks before closing"],
        use_when: ["複数の案があり、なぜその案かを同じ基準で示す必要があるとき", "There are several options and the choice has to be shown on shared criteria"],
        body: ["分析", "Analysis"],
        slots: &[
            fixed("decision-summary", "decision", ["決定事項", "Decisions"], ["何を決めてほしいか、その根拠は何か", "What is to be decided, and on what evidence?"], SlotVisual::DecisionSummary, REQUIRED, &[]),
            fixed("options", "comparison", ["選択肢", "Options"], ["どんな選択肢があり、同じ基準で比べるとどうか", "What are the options, and how do they compare on the same criteria?"],
                SlotVisual::Relation(Relation::Comparison), 4, &[["選択肢（何もしない場合を含む）", "The options, including doing nothing"], ["共通の比較基準と、各選択肢の評価", "The shared criteria and how each option does on them"]]),
            Slot::Points,
            RISK_SLOT,
            fixed("decision-close", "decision", ["決定事項", "Decisions"], ["誰がいつまでに何をするか", "Who does what by when?"], SlotVisual::DecisionClose, REQUIRED, &[]),
        ] },
];

const NEXT_STEPS: Slot = fixed("next-steps", "next_steps", ["次の予定と依頼", "Next steps and asks"],
    ["次の期間に何をし、読み手に何を求めるか", "What happens next, and what is asked of the reader?"],
    SlotVisual::Relation(Relation::Timeline), 3, &[["次の期間の予定（決まっている期日だけ）", "The plan for the next period, with confirmed dates only"], ["読み手への依頼事項と期限", "What is asked of the reader, and by when"]]);

const STATUS_FRAMES: &[Frame] = &[
    Frame { id: "summary-first", name: ["結論から報告", "Summary first"],
        summary: ["状況の要約を最初に示し、報告事項、リスク、次の予定と依頼の順に続ける", "Opens with the state in brief, then the report items, the risks, and the next steps and asks"],
        use_when: ["定例の報告で、読み手がまず全体の状況を知りたいとき", "A regular report whose readers want the overall state first"],
        body: ["報告事項", "Report items"],
        slots: &[
            fixed("status-summary", "summary", ["要約", "Summary"], ["この期間の状況は一言でどうか、何を依頼したいか", "What is the state of this period in one line, and what is asked?"],
                SlotVisual::Relation(Relation::Facts), 4, &[["対象期間", "The period reported"], ["計画や前回など、比べる基準", "The baseline: the plan or the previous report"], ["主要な数値（単位と分母を添える）", "The headline numbers with their units and denominators"]]),
            Slot::Points,
            RISK_SLOT,
            NEXT_STEPS,
        ] },
    Frame { id: "change-first", name: ["変化から報告", "Changes first"],
        summary: ["前回から変わった点を最初に示し、その内訳と次の予定を続ける", "Opens with what changed since the last report, then the detail and the next steps"],
        use_when: ["前回の報告を読み手が覚えていて、差分だけを伝えたいとき", "The readers remember the last report and need the differences only"],
        body: ["変化の内訳", "Detail of the changes"],
        slots: &[
            fixed("changes", "summary", ["前回からの変化", "Changes since last time"], ["前回の報告から何が変わったか", "What changed since the last report?"],
                SlotVisual::Relation(Relation::Change), 4, &[["前回の状態と今回の状態", "The state last time and the state now"], ["変わった理由", "Why it changed"]]),
            Slot::Points,
            NEXT_STEPS,
        ] },
];

const TAKEAWAY: Slot = fixed("takeaway", "summary", ["持ち帰り", "Takeaway"],
    ["聴衆に明日から何をしてほしいか", "What should the audience do from tomorrow?"],
    SlotVisual::Relation(Relation::Peers), 3, &[["持ち帰ってほしい問いや行動（2〜4）", "The two to four questions or actions to take away"]]);

const TALK_FRAMES: &[Frame] = &[
    Frame { id: "question-led", name: ["問いから始める", "Question led"],
        summary: ["聴衆への問いで始め、本題で答えを組み立て、持ち帰りで締める", "Opens with a question to the audience, builds the answer and closes with the takeaway"],
        use_when: ["考え方や視点を伝える講演で、聴衆に自分のこととして考えてほしいとき", "A talk about a viewpoint that the audience should apply to themselves"],
        body: ["本題", "Main story"],
        slots: &[
            fixed("opening", "orientation", ["問い", "Opening"], ["この講演は聴衆のどんな問いに答えるか", "Which question of the audience does this talk answer?"],
                SlotVisual::Relation(Relation::Peers), 4, &[["話の出発点になる視点（2〜4）", "The two to four viewpoints the talk starts from"], ["聴衆が抱えている状況", "The situation the audience is in"]]),
            Slot::Points,
            TAKEAWAY,
        ] },
    Frame { id: "story", name: ["体験の順に語る", "Story"],
        summary: ["きっかけ、起きたこと、学びの順に語り、持ち帰りで締める", "Tells what started it, what happened and what was learned, and closes with the takeaway"],
        use_when: ["実際の体験や事例が話の中心になるとき", "A real experience or case carries the talk"],
        body: ["起きたこと", "What happened"],
        slots: &[
            fixed("before", "orientation", ["きっかけ", "How it started"], ["何がきっかけで、当時はどうだったか", "What started it, and how were things then?"],
                SlotVisual::Relation(Relation::Change), 4, &[["当時の状況と、変わった後の状況", "How things were then and how they are after"], ["実際の体験か、説明のための例か", "Whether the story is real or an illustration"]]),
            Slot::Points,
            fixed("lesson", "claim", ["学び", "What we learned"], ["そこから何を学んだか", "What did we learn from it?"],
                SlotVisual::Relation(Relation::Peers), 2, &[["体験から得た学び（2〜4）", "The two to four lessons from the experience"]]),
            TAKEAWAY,
        ] },
];

const CHECK: Slot = fixed("check", "check", ["確認", "Check"],
    ["できるようになったことを、どう確かめるか", "How do the participants confirm what they can now do?"],
    SlotVisual::Relation(Relation::Peers), 3, &[["確認の方法と、できたと言える基準", "How to check, and what counts as done"]]);

const TRAINING_FRAMES: &[Frame] = &[
    Frame { id: "goal-first", name: ["できるようになることから", "Goal first"],
        summary: ["終わったときにできることを最初に示し、準備、手順、確認の順に進める", "Opens with what the participants will be able to do, then preparation, the steps and a check"],
        use_when: ["研修や手順書で、参加者が到達点を知ってから取り組むとき", "Training or a procedure whose participants should know the target first"],
        body: ["手順", "Steps"],
        slots: &[
            fixed("goal", "orientation", ["ゴール", "Goal"], ["終わったときに何ができるようになっているか", "What will the participants be able to do at the end?"],
                SlotVisual::Agenda, 4, &[["できるようになること", "What the participants will be able to do"], ["所要時間と進め方", "The time it takes and how the session runs"]]),
            fixed("preparation", "instruction", ["準備", "Preparation"], ["始める前に何を用意するか", "What has to be ready before starting?"],
                SlotVisual::Relation(Relation::Peers), 1, &[["必要な環境・権限・資料", "The environment, permissions and material needed"]]),
            Slot::Points,
            CHECK,
            SUMMARY,
        ] },
    Frame { id: "task-first", name: ["作業の流れから", "Task first"],
        summary: ["作業全体の流れを最初に示し、段階ごとに手順を説明して確認で締める", "Opens with the whole task, explains each stage and closes with a check"],
        use_when: ["1つの作業を最初から最後まで通して行うとき", "One task carried out from start to end"],
        body: ["各段階の手順", "Steps of each stage"],
        slots: &[
            fixed("flow", "overview", ["全体の流れ", "The route"], ["作業は最初から最後まで、どの順に進むか", "In what order does the task go from start to end?"],
                SlotVisual::Relation(Relation::Sequence), 4, &[["段階の名前と順序（2〜5）", "The two to five stages in their order"]]),
            Slot::Points,
            PITFALLS,
            CHECK,
        ] },
];

fn frames(goal: Goal) -> &'static [Frame] {
    match goal {
        Goal::Decision => DECISION_FRAMES, Goal::Explanation => EXPLANATION_FRAMES, Goal::Training => TRAINING_FRAMES,
        Goal::Status => STATUS_FRAMES, Goal::Talk => TALK_FRAMES,
    }
}

fn profile(goal: Goal, language: Language) -> ProfileChoice {
    let (id, exact, reason): (&'static str, bool, L) = match goal {
        Goal::Decision => ("consulting-decision", true, ["決定を求める資料のため、決定事項の表で始まり表で締める型を使う", "A deck that asks for decisions opens and closes with the decision tables"]),
        Goal::Explanation => ("technical-explainer", true, ["仕組みや理由の説明のため、説明用の型を使う", "An explanation of how or why something works"]),
        Goal::Training => ("technical-explainer", false, ["研修専用の型はないため、最も近い説明用の型を使う", "There is no training profile, so the explanation profile is the nearest"]),
        Goal::Status => ("status-report", true, ["状況の報告のため、報告用の型を使う", "A report on the current state"]),
        Goal::Talk => ("event-talk", true, ["講演のため、投影を前提にした型を使う", "A talk, written for projection"]),
    };
    ProfileChoice { id, exact, reason: language.text(reason) }
}

fn excluded(traits: Traits, exclusions: &Exclusions) -> Option<L> {
    if traits.family == Family::Template { return None; }
    if exclusions.visuals && !matches!(traits.family, Family::List | Family::Text) || exclusions.visuals && traits.icons {
        return Some(["文字だけの指定のため", "The brief asks for text only"]);
    }
    if exclusions.diagrams && traits.family == Family::Diagram { return Some(["図を使わない指定のため", "The brief excludes diagrams"]); }
    // A diagram that draws measured values, such as ranked bars or a Sankey flow, is a chart to a brief that excludes charts.
    if exclusions.charts && (traits.family == Family::Chart || traits.family == Family::Diagram && traits.quantities) {
        return Some(["グラフを使わない指定のため", "The brief excludes charts"]);
    }
    if exclusions.icons && traits.icons { return Some(["アイコンを使わない指定のため", "The brief excludes icons"]); }
    if exclusions.images && traits.family == Family::Image { return Some(["画像を使わない指定のため", "The brief excludes images"]); }
    None
}

fn candidate(entry: &Entry, language: Language) -> Candidate {
    Candidate {
        kind: match entry.family { Family::Text => "text", Family::Template => "template", _ => "part" },
        preset: (!entry.preset.is_empty()).then_some(entry.preset),
        name: language.text(entry.name), reason: language.text(entry.reason),
        holds: (entry.holds != (0, 0)).then_some([entry.holds.0, entry.holds.1]),
        needs: language.text(entry.needs),
    }
}

/// What the brief says is at hand for one slide.
struct Material { items: Option<usize>, quantities: Option<bool>, image: bool }

/// Why a visual does not suit a slide as the brief describes it.
enum Objection {
    /// An exclusion of the brief, with its wording.
    Excluded(L),
    /// It draws measured values and they are not at hand.
    Values,
    /// It shows an image and none is approved.
    Image,
    /// A pie in a deck that asks for decisions.
    Pie,
    /// The point has this many related things, more than one slide holds.
    TooMany(usize),
    /// The point has this many related things, fewer than the visual shows.
    TooFew(usize),
}

/// The one rule for what a slide can use. `choose` applies it to the candidates of a proposal and `accept` to the user's choice.
fn objection(traits: Traits, material: &Material, goal: Option<Goal>, exclusions: &Exclusions) -> Option<Objection> {
    if let Some(reason) = excluded(traits, exclusions) { return Some(Objection::Excluded(reason)); }
    if traits.quantities && material.quantities != Some(true) { return Some(Objection::Values); }
    if traits.family == Family::Image && !material.image { return Some(Objection::Image); }
    if traits.pie && goal == Some(Goal::Decision) { return Some(Objection::Pie); }
    match material.items {
        Some(count) if traits.holds != (0, 0) && count > traits.holds.1 => Some(Objection::TooMany(count)),
        Some(count) if traits.holds != (0, 0) && count < traits.holds.0 => Some(Objection::TooFew(count)),
        _ => None,
    }
}

/// The number of related things one slide holds, as a proposal writes it: `2-5`, or `2` when both ends are the same.
fn held(holds: (usize, usize), language: Language) -> String {
    match language {
        _ if holds.0 == holds.1 => holds.0.to_string(),
        Language::Ja => format!("{}〜{}", holds.0, holds.1),
        Language::En => format!("{}-{}", holds.0, holds.1),
    }
}

/// The slides a point of `count` things needs with a visual that holds `holds` on one.
fn slides_for(count: usize, holds: (usize, usize)) -> usize { count.div_ceil(holds.1.max(1)) }

impl Objection {
    /// The reason as a proposal states it for a candidate it holds back.
    fn reason(&self, holds: (usize, usize), language: Language) -> String {
        let range = held(holds, language);
        match (self, language) {
            (Self::Excluded(reason), _) => language.text(*reason),
            (Self::Values, _) => language.text(["値が手元にそろっていないため（確かめた値がなければ数値の図にしない）", "The values are not at hand, and a chart is not drawn without confirmed values"]),
            (Self::Image, _) => language.text(["承認済みの画像がないため", "There is no approved image"]),
            (Self::Pie, _) => language.text(["決定を求める資料では円グラフを使わず、棒で比べるため", "A decision deck compares with bars instead of a pie"]),
            (Self::TooMany(count), Language::Ja) => format!("{count}件は1枚に収まる数（{range}件）を超える。使う場合は{}枚に分けるか、項目を絞る", slides_for(*count, holds)),
            (Self::TooMany(count), Language::En) => format!("{count} items exceed what one slide holds ({range}); using it means splitting the point across {} slides or reducing the items", slides_for(*count, holds)),
            (Self::TooFew(count), Language::Ja) => format!("{range}件を示す図で、この論点は{count}件のため"),
            (Self::TooFew(count), Language::En) => format!("It shows {range} items and the point has {count}"),
        }
    }
}

/// The primary visual and up to two alternatives among `table`, in its order, after the exclusions, the material at hand and the item
/// count have removed what does not apply. What they removed is listed with the reason. When nothing holds the items on one slide,
/// the candidate that needs the fewest slides leads and `split` is their number.
fn choose(table: &'static [Entry], material: &Material, goal: Option<Goal>, exclusions: &Exclusions, language: Language) -> VisualChoice {
    let judged: Vec<(&'static Entry, Option<Objection>)> = table.iter().map(|entry| (entry, objection(entry.traits(), material, goal, exclusions))).collect();
    let eligible: Vec<&'static Entry> = judged.iter().filter(|(_, objection)| objection.is_none()).map(|(entry, _)| *entry).collect();
    // Among equals the earlier entry of the table leads.
    let divided = judged.iter().filter_map(|(entry, objection)| match objection {
        Some(Objection::TooMany(count)) if eligible.is_empty() => Some((*entry, *count, slides_for(*count, entry.holds))),
        _ => None,
    }).min_by_key(|(_, _, parts)| *parts);
    let (chosen, split, note): (&'static Entry, Option<usize>, Option<String>) = match (eligible.first(), divided) {
        (Some(first), _) => (*first, None, None),
        (None, Some((entry, count, parts))) => {
            let range = held(entry.holds, language);
            (entry, Some(parts), Some(match language {
                Language::Ja => format!("{count}件あり、1枚に収まる数（{range}件）を超える。{parts}枚に分けるか、項目を絞る"),
                Language::En => format!("{count} items exceed what one slide holds ({range}). Split the point across {parts} slides or reduce the items"),
            }))
        }
        (None, None) => (&TEXT, None, Some(language.text(["条件に合う図がないため、文字で示す", "No visual fits the brief, so the page is text-led"]))),
    };
    let alternatives = eligible.iter().skip(1).take(2).map(|entry| candidate(entry, language)).collect();
    let withheld = judged.iter().filter(|(entry, _)| !std::ptr::eq(*entry, chosen)).filter_map(|(entry, objection)| objection.as_ref().map(|objection| Withheld {
        preset: (!entry.preset.is_empty()).then_some(entry.preset), name: language.text(entry.name), reason: objection.reason(entry.holds, language) })).take(3).collect();
    VisualChoice { primary: candidate(chosen, language), alternatives, withheld, split, note }
}

fn point_question(relation: Option<Relation>, label: &str, language: Language) -> String {
    let template: L = match relation {
        None | Some(Relation::Statement) => ["「{}」で読み手に伝えたいことは何か", "What should the reader take from \"{}\"?"],
        Some(Relation::Peers) => ["「{}」にはどんな項目があるか", "What does \"{}\" consist of?"],
        Some(Relation::Sequence | Relation::Cycle) => ["「{}」はどの順に進むか", "In what order does \"{}\" proceed?"],
        Some(Relation::Handoff | Relation::Roles) => ["「{}」では誰が何を担当し、何を渡すか", "In \"{}\", who does what and passes what to whom?"],
        Some(Relation::Comparison) => ["「{}」は、同じ基準で比べるとどう違うか", "How do the options in \"{}\" differ on the same criteria?"],
        Some(Relation::Change) => ["「{}」で何がどう変わるか", "What changes in \"{}\", and how?"],
        Some(Relation::Hierarchy | Relation::Layers | Relation::Architecture | Relation::Concept) => ["「{}」は何でできていて、どうつながるか", "What is \"{}\" made of, and how do the parts connect?"],
        Some(Relation::Cause) => ["「{}」はなぜ起きるのか", "Why does \"{}\" happen?"],
        Some(Relation::Timeline) => ["「{}」はいつ何が進むか", "In \"{}\", what happens when?"],
        Some(Relation::Magnitude | Relation::Composition | Relation::Facts) => ["「{}」はどれくらいの大きさで、何と比べてか", "How large is \"{}\", and compared with what?"],
        Some(Relation::Trend) => ["「{}」はどう推移しているか", "How has \"{}\" moved over time?"],
        Some(Relation::Risks) => ["「{}」にはどんなリスクがあり、どう対応するか", "What are the risks in \"{}\", and how are they handled?"],
        Some(Relation::Image) => ["「{}」では画面や図のどこを見ればよいか", "In \"{}\", where should the reader look on the screen or figure?"],
    };
    language.text(template).replace("{}", label)
}

fn point_role(relation: Option<Relation>, goal: Option<Goal>) -> &'static str {
    match relation {
        Some(Relation::Comparison) => "comparison",
        Some(Relation::Magnitude | Relation::Trend | Relation::Composition | Relation::Facts | Relation::Image) => "evidence",
        Some(Relation::Risks) => "risk",
        Some(Relation::Sequence | Relation::Handoff) if goal == Some(Goal::Training) => "instruction",
        _ => "claim",
    }
}

fn quantitative(relation: Relation) -> bool {
    matches!(relation, Relation::Magnitude | Relation::Trend | Relation::Composition | Relation::Facts)
}

fn need(language: Language, item: L, status: &'static str) -> Need { Need { item: language.text(item), status, note: None } }

fn evidence_need(point: &Point, language: Language) -> Need {
    let item: L = ["この論点を支える根拠（出典、または仮定であること）", "What supports this point: a source, or the statement that it is an assumption"];
    let (status, note): (&'static str, L) = match point.evidence {
        Some(EvidenceKind::Source) => ("provided", ["出典の名前と、参照した箇所や日付を添える", "Give the source with its locator or date"]),
        Some(EvidenceKind::Assumption) => ("assumption", ["スライド上で仮定と分かるように書く", "Say on the slide that it is an assumption"]),
        Some(EvidenceKind::Unknown) => ("unknown", ["確かめるまで事実として書かず、数値は xx のままにする", "Until it is confirmed, do not state it as a fact and leave numbers as xx"]),
        None => ("to_confirm", ["出典があるか、仮定かをユーザーに確かめる", "Ask the user whether there is a source or it is an assumption"]),
    };
    Need { item: language.text(item), status, note: Some(language.text(note)) }
}

fn point_proposal(point: &Point, brief: &Brief) -> PointProposal {
    let language = brief.language;
    let mut information = Vec::new();
    let visual = point.relation.map(|relation| {
        if quantitative(relation) && point.quantities != Some(true) {
            information.push(Need { item: language.text(["確かめた値と、その単位・対象期間・分母", "Confirmed values with their unit, period and denominator"]), status: "missing",
                note: Some(language.text(["値がそろうまで数値の図にせず、数値は xx のままにする", "Until the values are at hand, draw no chart and leave numbers as xx"])) });
        }
        // Where the brief shows no image, the slide describes the screen in text, so no image is asked for.
        if relation == Relation::Image && !point.image && !brief.exclusions.no_images() {
            information.push(Need { item: language.text(["承認済みの画面画像や原図", "An approved screenshot or source figure"]), status: "missing",
                note: Some(language.text(["画像を描き直したり作ったりせず、用意できるまで文章で示す", "Do not redraw or invent the image; describe it in text until it is supplied"])) });
        }
        choose(entries(relation), &Material { items: point.items, quantities: point.quantities, image: point.image }, brief.goal, &brief.exclusions, language)
    });
    information.push(evidence_need(point, language));
    PointProposal { id: point.id.clone(), label: point.label.clone(), relation: point.relation, role: point_role(point.relation, brief.goal),
        question: point_question(point.relation, &point.label, language), visual, information }
}

/// The relations a slot takes over from the brief. The first point with one of them fills the slot, so an outline does not suggest a
/// slide the brief already has, and outlines differ in where they put the caller's points.
fn adopts(slot: &str) -> &'static [Relation] {
    match slot {
        "overview" => &[Relation::Architecture, Relation::Hierarchy, Relation::Layers, Relation::Concept],
        "flow" => &[Relation::Sequence, Relation::Handoff, Relation::Cycle],
        "approach" | "changes" | "before" => &[Relation::Change],
        "alternatives" | "options" => &[Relation::Comparison],
        "risks" | "pitfalls" => &[Relation::Risks],
        "status-summary" => &[Relation::Facts],
        _ => &[],
    }
}

fn slot_information(slot: &Fixed, language: Language) -> Vec<Need> { slot.info.iter().map(|item| need(language, *item, "to_supply")).collect() }

fn slot_table(visual: SlotVisual) -> &'static [Entry] {
    match visual {
        SlotVisual::Relation(relation) => entries(relation),
        SlotVisual::Agenda => AGENDA,
        SlotVisual::DecisionSummary => DECISION_SUMMARY,
        SlotVisual::DecisionClose => DECISION_CLOSE,
    }
}

/// The slide that the outlines of `goal` add under `key`.
fn fixed_slot(goal: Goal, key: &str) -> Option<&'static Fixed> {
    frames(goal).iter().flat_map(|frame| frame.slots).find_map(|slot| match slot { Slot::Fixed(fixed) if fixed.key == key => Some(fixed), _ => None })
}

fn suggested_slide(slot: &Fixed, brief: &Brief) -> SuggestedSlide {
    let language = brief.language;
    let relation = match slot.visual { SlotVisual::Relation(relation) => Some(relation), _ => None };
    // A suggested slide has no content yet, so nothing is at hand: charts and images are withheld until a point supplies them.
    let visual = choose(slot_table(slot.visual), &Material { items: None, quantities: None, image: false }, brief.goal, &brief.exclusions, language);
    let mut information = slot_information(slot, language);
    if information.is_empty() { information.push(Need { item: visual.primary.needs.clone(), status: "to_supply", note: None }); }
    SuggestedSlide { slot: slot.key, role: slot.role, section: language.text(slot.section), question: language.text(slot.question), relation, visual, information }
}

fn point_slide(point: &Point, slot: Option<&Fixed>, frame: &Frame, language: Language) -> OutlineSlide {
    OutlineSlide { id: String::new(), origin: "point", optional: true, slot: slot.map(|slot| slot.key), point_id: Some(point.id.clone()),
        section: language.text(slot.map_or(frame.body, |slot| slot.section)), role: slot.map(|slot| slot.role),
        information: slot.map_or_else(Vec::new, |slot| slot_information(slot, language)), overlaps_point: None }
}

fn budget(brief: &Brief) -> Budget {
    let language = brief.language;
    let content = |note: String| Budget { basis: "content", target: None, range: None, guided_slide_limit: GUIDED_SLIDE_LIMIT, note };
    if let Some(count) = brief.slide_count {
        return Budget { basis: "slide_count", target: Some(count), range: None, guided_slide_limit: GUIDED_SLIDE_LIMIT,
            note: language.text(["指定された枚数に合わせる", "The outlines follow the requested number of slides"]) };
    }
    match (brief.minutes, brief.delivery) {
        // The rule of thumb is for a speaker. Minutes without a delivery are read as speaking time, and the note says so.
        (Some(minutes), Some(Delivery::Live | Delivery::Recorded) | None) => {
            let minutes = minutes as usize;
            let mut note = language.text(["話す時間から、1枚あたり1〜3分の経験則で見積もった目安。内容に合わせて調整する", "An estimate from the speaking time by the rule of thumb of one to three minutes per slide; adjust it to the content"]);
            if brief.delivery.is_none() {
                note.push_str(&language.text(["。使い方の指定がないため、話し手が説明する時間として見積もった", ". The delivery is not stated, so the minutes are read as speaking time"]));
            }
            Budget { basis: "minutes_rule_of_thumb", target: Some((minutes / 2).max(1)), range: Some([minutes.div_ceil(3).max(1), minutes]), guided_slide_limit: GUIDED_SLIDE_LIMIT, note }
        }
        (Some(minutes), Some(Delivery::ReadAlone | Delivery::HandsOn)) => content(match language {
            Language::Ja => format!("{minutes}分の指定は枚数に換算していない（1枚あたり1〜3分の経験則は、話し手が説明する場合のもの）。論点の数に合わせる"),
            Language::En => format!("The {minutes} minutes are not converted into slides: the rule of thumb of one to three minutes per slide is for a speaker presenting. The outlines follow the number of points"),
        }),
        (None, _) => content(language.text(["枚数や時間の指定がないため、論点の数に合わせる", "No length was given, so the outlines follow the number of points"])),
    }
}

/// One requested slide for at most one point: the slide is that point, and an outline has nothing to add around it.
fn single_slide(brief: &Brief) -> bool { brief.slide_count == Some(1) && brief.points.len() <= 1 }

fn outline(frame: &'static Frame, brief: &Brief, budget: &Budget, recommended: Option<L>) -> Outline {
    let language = brief.language;
    let single = single_slide(brief);
    let (limit, floor) = budget.bounds();
    let fits = |slot: &Slot, point: &Point| matches!(slot, Slot::Fixed(fixed) if point.relation.is_some_and(|relation| adopts(fixed.key).contains(&relation)));
    // The point that each slot takes in place of the slide the outline would add there.
    let mut adopted: Vec<Option<usize>> = vec![None; frame.slots.len()];
    if brief.keep_order {
        // No point moves, so a slot is taken only where it stands: the slots before the points by the first points in turn, the
        // slots after the points by the last ones.
        let body = frame.slots.iter().position(|slot| matches!(slot, Slot::Points)).unwrap_or(frame.slots.len());
        let count = brief.points.len();
        let lead = (0..=body.min(count)).rev().find(|lead| (0..*lead).all(|index| fits(&frame.slots[body - lead + index], &brief.points[index]))).unwrap_or(0);
        for index in 0..lead { adopted[body - lead + index] = Some(index); }
        let after = frame.slots.len().saturating_sub(body + 1);
        let trail = (0..=after.min(count - lead)).rev().find(|trail| (0..*trail).all(|index| fits(&frame.slots[body + 1 + index], &brief.points[count - trail + index]))).unwrap_or(0);
        for index in 0..trail { adopted[body + 1 + index] = Some(count - trail + index); }
    } else {
        // The first point with a relation of the slot moves into it, so the outline does not add a slide the brief already has.
        for (index, slot) in frame.slots.iter().enumerate() {
            let found = (0..brief.points.len()).find(|point| fits(slot, &brief.points[*point]) && !adopted.contains(&Some(*point)));
            adopted[index] = found;
        }
    }
    let taken_slot = |point: usize| adopted.iter().position(|taken| *taken == Some(point)).and_then(|slot| match &frame.slots[slot] { Slot::Fixed(fixed) => Some(fixed), Slot::Points => None });
    let mut slides: Vec<(Option<&Fixed>, OutlineSlide)> = Vec::new();
    for (slot, taken) in frame.slots.iter().zip(&adopted) {
        match (slot, taken) {
            // With the order kept, the point that takes the slot stays in its place among the points.
            (Slot::Fixed(_), Some(_)) if brief.keep_order => {}
            (Slot::Fixed(fixed), Some(index)) => slides.push((None, point_slide(&brief.points[*index], Some(fixed), frame, language))),
            // One requested slide leaves no room for the slides an outline adds.
            (Slot::Fixed(_), None) if single => {}
            (Slot::Fixed(fixed), None) => slides.push((Some(fixed), OutlineSlide { id: String::new(), origin: "suggested", optional: fixed.keep != REQUIRED, slot: Some(fixed.key),
                point_id: None, section: language.text(fixed.section), role: None, information: Vec::new(),
                // Only a kept order leaves such a point outside the slot.
                overlaps_point: brief.points.iter().find(|point| brief.keep_order && fits(slot, *point)).map(|point| point.id.clone()) })),
            (Slot::Points, _) if brief.points.is_empty() => slides.push((None, OutlineSlide { id: String::new(), origin: "placeholder", optional: false, slot: None,
                point_id: None, section: language.text(frame.body), role: None, overlaps_point: None,
                information: vec![need(language, ["伝えたい論点（3〜5個）と、それぞれの中身の関係", "The three to five points to convey and the relation inside each"], "missing")] })),
            (Slot::Points, _) => slides.extend(brief.points.iter().enumerate().filter(|(index, _)| brief.keep_order || !adopted.contains(&Some(*index)))
                .map(|(index, point)| (None, point_slide(point, taken_slot(index), frame, language)))),
        }
    }
    let mut left_out = Vec::new();
    if let Some(limit) = limit {
        while slides.len() > limit {
            // The least needed suggested slide goes first; among equals, the later one.
            let Some(index) = slides.iter().enumerate().filter_map(|(index, (slot, _))| slot.filter(|slot| slot.keep != REQUIRED).map(|slot| (slot.keep, std::cmp::Reverse(index)))).min().map(|(_, index)| index.0) else { break; };
            let (slot, slide) = slides.remove(index);
            left_out.push(LeftOut { slot: slot.map_or("", |slot| slot.key), section: slide.section });
        }
    }
    let count = slides.len();
    Outline {
        id: frame.id, name: language.text(frame.name), summary: language.text(frame.summary), use_when: language.text(frame.use_when),
        recommended: recommended.is_some(), recommended_because: recommended.map(|reason| language.text(reason)),
        slides: slides.into_iter().enumerate().map(|(index, (_, mut slide))| { slide.id = format!("s{}", index + 1); slide }).collect(),
        left_out_for_length: left_out, over_length_by: limit.map_or(0, |limit| count.saturating_sub(limit)),
        under_length_by: if brief.points.is_empty() { 0 } else { floor.map_or(0, |floor| floor.saturating_sub(count)) },
    }
}

fn deck_information(brief: &Brief, goal: Goal) -> Vec<Need> {
    let language = brief.language;
    let stated = |value: &Option<String>| if value.is_some() { "provided" } else { "missing" };
    let mut needs = vec![
        Need { item: language.text(["読み手・聞き手（誰が、何を知っている前提か）", "The audience: who they are and what they already know"]), status: stated(&brief.audience), note: None },
        Need { item: language.text(["資料の目的（読み終えた人にしてほしいこと）", "The purpose: what the audience should do afterwards"]), status: stated(&brief.purpose), note: None },
        need(language, ["資料全体で伝える1つのメッセージ", "The one message the whole deck conveys"], "to_supply"),
        need(language, ["根拠の一覧（出典・仮定・未確認の区別）", "The evidence list, separating sources, assumptions and unknowns"], "to_supply"),
    ];
    let extra: &[L] = match goal {
        Goal::Decision => &[["決めてほしい事項（3〜6件）と、それぞれの求める決定・判断基準・担当・期限", "The 3-6 decisions asked for, each with the decision requested, its criterion, owner and due date"], ["決めなかった場合に起きること", "What happens if no decision is made"]],
        Goal::Explanation => &[["説明が当てはまる範囲（対象の版、環境、時点）", "Where the explanation applies: version, environment and date"], ["扱わないことと、確かめられていないこと", "What is left out and what is not verified"]],
        Goal::Training => &[["参加者が終わったときにできること", "What the participants can do at the end"], ["始める前に必要な環境と権限", "The environment and permissions needed before starting"], ["段階ごとの確認方法", "How each stage is checked"]],
        Goal::Status => &[["対象期間と、比べる基準（計画や前回）", "The period reported and the baseline: the plan or the previous report"], ["読み手への依頼事項と期限", "What is asked of the readers, and by when"]],
        Goal::Talk => &[["聴衆に持ち帰ってほしい1つのこと", "The one thing the audience should take away"], ["話の中心になる具体例（実際の体験か、説明のための例かを明示）", "The concrete example at the centre of the talk, stated as real or as an illustration"]],
    };
    needs.extend(extra.iter().map(|item| need(language, *item, "to_supply")));
    needs
}

fn options<T: Copy + Serialize>(table: &[(T, L)], language: Language) -> Vec<QuestionOption> {
    table.iter().map(|(value, label)| QuestionOption { value: key(value), label: language.text(*label) }).collect()
}

/// The questions that remain, the ones that change the outline first. One question covers every point it applies to.
fn questions(brief: &Brief, points: &[PointProposal], outlines: &[Outline], budget: &Budget) -> Vec<Question> {
    let language = brief.language;
    let mut list = Vec::new();
    let mut ask = |id: &'static str, audience: &'static str, question: String, why: L, point_ids: Vec<String>, options: Vec<QuestionOption>| {
        list.push(Question { id, audience, blocking: id == "goal", question, why: language.text(why), point_ids, options });
    };
    let fixed = |question: L| language.text(question);
    // The labels of the points a question is about, appended to its text.
    let about = |question: L, ids: &[String]| -> String {
        let labels = brief.points.iter().filter(|point| ids.contains(&point.id)).map(|point| point.label.as_str());
        match language {
            Language::Ja => format!("{}：{}", question[0], labels.map(|label| format!("「{label}」")).collect::<String>()),
            Language::En => format!("{}: {}?", question[1], labels.map(|label| format!("\"{label}\"")).collect::<Vec<_>>().join(", ")),
        }
    };
    let select = |test: &dyn Fn(&Point) -> bool| -> Vec<String> { brief.points.iter().filter(|point| test(point)).map(|point| point.id.clone()).collect() };
    if brief.goal.is_none() {
        ask("goal", "author", fixed(["この資料は何のためのものか", "What is the deck for?"]),
            ["目的によって、構成の型と必要な情報が変わる", "The goal selects the outlines and the information the deck needs"], Vec::new(), options(GOALS, language));
    }
    if brief.points.is_empty() {
        ask("points", "author", fixed(["伝えたい論点は何か（3〜5個）。それぞれの中身はどういう関係か", "What are the three to five points to convey, and how do the things inside each relate?"]),
            ["論点ごとの関係が決まると、図解の候補を出せる", "A visual can be proposed once the relation inside each point is known"], Vec::new(), Vec::new());
    }
    let unrelated = select(&|point| point.relation.is_none());
    if !unrelated.is_empty() {
        ask("relation", "author", about(["次の論点の中身は、それぞれどういう関係か", "How do the things inside each of these points relate"], &unrelated),
            ["関係に合う図解を選ぶため。資料が述べていない関係は選ばない", "The relation selects the visual; do not choose a relation the material does not state"], unrelated, options(RELATIONS, language));
    }
    let unmeasured = select(&|point| point.relation.is_some_and(quantitative) && point.quantities != Some(true));
    if !unmeasured.is_empty() {
        ask("quantities", "user", about(["次の論点の数値はありますか（値、単位、対象期間、分母）", "Do you have the numbers for these points, with values, unit, period and denominator"], &unmeasured),
            ["値がなければグラフにせず、数値は xx のままにする", "Without the values no chart is drawn and numbers stay xx"], unmeasured, Vec::new());
    }
    let unpictured = select(&|point| point.relation == Some(Relation::Image) && !point.image && !brief.exclusions.no_images());
    if !unpictured.is_empty() {
        ask("image", "user", about(["次の論点で使える画面画像や原図はありますか", "Is there a screenshot or source figure to use for these points"], &unpictured),
            ["画像は作らず、提供されたものだけを使う", "Images are never invented; only supplied ones are used"], unpictured, Vec::new());
    }
    let oversized: Vec<String> = points.iter().filter(|point| point.visual.as_ref().is_some_and(|visual| visual.split.is_some())).map(|point| point.id.clone()).collect();
    if !oversized.is_empty() {
        ask("split", "user", about(["次の論点は1枚に収まりません。複数のページに分けますか、項目を絞りますか", "These points do not fit one slide each. Should they be split across slides, or the items reduced"], &oversized),
            ["文字を小さくして詰め込まないため。分ける場合は brief の論点を分ける", "Text is not shrunk to make it fit. To split, divide the point in the brief"], oversized, Vec::new());
    }
    // A spoken length is an estimate, and the questions about it name the minutes and the range.
    let estimate = match (budget.basis, brief.minutes, budget.range) { ("minutes_rule_of_thumb", Some(minutes), Some(range)) => Some((minutes, range)), _ => None };
    if let Some(outline) = outlines.iter().find(|outline| outline.recommended) {
        if outline.over_length_by > 0 {
            let question = match (estimate, language) {
                (Some((minutes, range)), Language::Ja) => format!("論点が、話す時間（{minutes}分）から見積もった目安（{}〜{}枚）に収まりません。どの論点をまとめるか省くか、時間を延ばすかを選んでください", range[0], range[1]),
                (Some((minutes, range)), Language::En) => format!("The points need more slides than the estimate for {minutes} minutes of speaking ({}-{} slides). Which points should be merged or dropped, or can the time be longer?", range[0], range[1]),
                (None, _) => fixed(["論点が指定の枚数に収まりません。どの論点をまとめるか省くか、枚数を増やすかを選んでください", "The points need more slides than requested. Which points should be merged or dropped, or may the deck be longer?"]),
            };
            ask("length:over", "user", question, ["1枚に複数の論点を詰めると読めなくなるため", "Several points on one slide stop being readable"], Vec::new(), Vec::new());
        }
        if outline.under_length_by > 0 {
            let question = match (estimate, language) {
                (Some((minutes, range)), Language::Ja) => format!("構成が、話す時間（{minutes}分）から見積もった目安（{}〜{}枚）より少なくなります。論点を足しますか、時間を短くしますか", range[0], range[1]),
                (Some((minutes, range)), Language::En) => format!("The outline has fewer slides than the estimate for {minutes} minutes of speaking ({}-{} slides). Should points be added, or the time be shorter?", range[0], range[1]),
                (None, _) => fixed(["論点が指定の枚数より少なくなります。論点を足しますか、枚数を減らしますか", "The points fill fewer slides than requested. Should points be added, or the deck be shorter?"]),
            };
            ask("length:under", "user", question, ["中身のないページで枚数を合わせないため", "Slides are not padded to reach a number"], Vec::new(), Vec::new());
        }
    }
    if brief.goal == Some(Goal::Decision) && !single_slide(brief) {
        ask("decisions", "user", fixed(["決めてほしい事項を3〜6件に整理すると、何になりますか（求める決定、判断基準、担当、期限）", "What are the three to six decisions you ask for, each with the decision requested, its criterion, owner and due date?"]),
            ["決定を求める資料は、決定事項の表で始まり表で締める", "A decision deck opens and closes with the table of decisions"], Vec::new(), Vec::new());
    }
    let unsupported = select(&|point| point.evidence.is_none());
    if !unsupported.is_empty() {
        ask("evidence", "user", about(["次の論点の根拠になる資料はありますか。なければ仮定として扱ってよいですか", "Is there a source for these points? If not, may they be shown as assumptions"], &unsupported),
            ["出典・仮定・未確認を区別して示すため", "Sources, assumptions and unknowns are shown apart"], unsupported, Vec::new());
    }
    let unknown = select(&|point| point.evidence == Some(EvidenceKind::Unknown));
    if !unknown.is_empty() {
        ask("evidence:unknown", "user", about(["次の論点は根拠が未確認です。確かめられる資料はありますか。なければ、未確認と明記して載せますか、外しますか", "These points have no confirmed support. Is there a source to check? If not, should they stay marked as unconfirmed, or be left out"], &unknown),
            ["未確認の内容を事実として書かないため", "Unconfirmed content is not stated as fact"], unknown, Vec::new());
    }
    if brief.audience.is_none() {
        ask("audience", "user", fixed(["誰が読みますか（聞きますか）。その人たちは何を知っていますか", "Who will read or hear this, and what do they already know?"]),
            ["読み手の前提知識で、説明の詳しさと用語が決まる", "What the audience knows decides the depth and the vocabulary"], Vec::new(), Vec::new());
    }
    if brief.purpose.is_none() {
        ask("purpose", "user", fixed(["読み終えた人に、何をしてほしいですか", "What should the audience do afterwards?"]),
            ["目的がはっきりすると、入れる情報と省く情報を選べる", "A clear purpose decides what goes in and what stays out"], Vec::new(), Vec::new());
    }
    if brief.delivery.is_none() {
        ask("delivery", "user", fixed(["どのように使いますか", "How will the deck be used?"]),
            ["投影するか読んでもらうかで、文字の大きさと1枚の情報量が変わる", "Projection or reading decides the type size and how much one slide carries"], Vec::new(), options(DELIVERIES, language));
    }
    if budget.basis == "content" {
        let question = match (brief.minutes, language) {
            (Some(minutes), Language::Ja) => format!("枚数の目安はありますか。{minutes}分という時間は枚数に換算していません（1枚あたり1〜3分の目安は、話し手が説明する場合のものです）"),
            (Some(minutes), Language::En) => format!("Is there a number of slides to meet? The {minutes} minutes are not converted into slides: that rule of thumb is for a speaker presenting"),
            (None, _) => fixed(["枚数や発表時間の目安はありますか", "Is there a number of slides or a speaking time to meet?"]),
        };
        ask("length", "user", question, ["長さが決まると、追加するページと絞る論点を選べる", "The length decides which slides are added and which points are cut"], Vec::new(), Vec::new());
    }
    list
}

fn check(brief: &Brief) -> Result<()> {
    if brief.version != 1 { return Err(Error::Unsupported("brief version".into())); }
    let text = |value: &str, limit: usize, field: &str| -> Result<()> {
        if value.trim().is_empty() { return Err(Error::Invalid(format!("brief.{field} must not be empty"))); }
        valid_text(value, limit).map_err(|_| Error::Invalid(format!("brief.{field} must contain at most {limit} valid characters")))
    };
    text(&brief.instruction, 2000, "instruction")?;
    if let Some(audience) = &brief.audience { text(audience, 240, "audience")?; }
    if let Some(purpose) = &brief.purpose { text(purpose, 600, "purpose")?; }
    if brief.minutes.is_some_and(|minutes| !(1..=480).contains(&minutes)) { return Err(Error::Invalid("brief.minutes must be 1..480".into())); }
    if brief.slide_count.is_some_and(|count| !(1..=128).contains(&count)) { return Err(Error::Invalid("brief.slide_count must be 1..128".into())); }
    if brief.points.len() > MAX_POINTS { return Err(Error::Limit(format!("brief.points holds at most {MAX_POINTS} points; split the deck or merge points"))); }
    let mut ids = BTreeSet::new();
    for (index, point) in brief.points.iter().enumerate() {
        let valid_id = !point.id.is_empty() && point.id.len() <= 40 && point.id.bytes().enumerate().all(|(position, byte)| byte.is_ascii_alphanumeric() || position > 0 && matches!(byte, b'_' | b'-'));
        if !valid_id { return Err(Error::Invalid(format!("brief.points[{index}].id must be 1-40 ASCII letters, digits, '_' or '-', starting with a letter or digit"))); }
        if !ids.insert(point.id.as_str()) { return Err(Error::Invalid(format!("brief.points[{index}].id repeats \"{}\"", point.id))); }
        text(&point.label, 120, &format!("points[{index}].label"))?;
        if point.label.contains(['\r', '\n']) { return Err(Error::Invalid(format!("brief.points[{index}].label must be one line"))); }
        if point.items.is_some_and(|items| !(1..=64).contains(&items)) { return Err(Error::Invalid(format!("brief.points[{index}].items must be 1..64"))); }
    }
    Ok(())
}

/// The outline to recommend and why. The rule looks only at the goal and at the relations the caller gave.
fn recommended_frame(goal: Goal, brief: &Brief) -> (&'static str, L) {
    let has = |relations: &[Relation]| brief.points.iter().any(|point| point.relation.is_some_and(|relation| relations.contains(&relation)));
    let ordered = brief.points.iter().filter(|point| matches!(point.relation, Some(Relation::Sequence | Relation::Handoff | Relation::Cycle))).count();
    match goal {
        Goal::Explanation if ordered * 2 > brief.points.len() => ("walkthrough", ["論点の過半が順序のある内容のため", "Most points are ordered steps"]),
        Goal::Explanation => ("overview-first", ["全体を先に示すと、各論点の位置づけを伝えられるため", "Showing the whole first gives every point its place"]),
        Goal::Decision if has(&[Relation::Comparison]) => ("options-first", ["選択肢の比較が論点にあるため", "The brief has a comparison of options"]),
        Goal::Decision => ("conclusion-first", ["求める決定を先に示すと、読み手は必要な根拠だけを追えるため", "With the decisions stated first, the readers follow only the evidence they need"]),
        Goal::Status if has(&[Relation::Change]) && !has(&[Relation::Facts]) => ("change-first", ["前回からの変化が論点にあるため", "The brief has a change since the last report"]),
        Goal::Status => ("summary-first", ["報告の読み手は、まず全体の状況を知りたいため", "Readers of a report want the overall state first"]),
        Goal::Talk if has(&[Relation::Change, Relation::Timeline]) => ("story", ["変化や時系列の論点があり、起きた順に語れるため", "The brief has a change or a timeline to tell in the order it happened"]),
        Goal::Talk => ("question-led", ["問いから始めると、聴衆が自分のこととして聞けるため", "Opening with a question lets the audience apply the talk to themselves"]),
        Goal::Training => ("goal-first", ["到達点を先に示すと、参加者が各手順の目的を分かって進められるため", "With the target stated first, the participants know what each step is for"]),
    }
}

pub fn propose(brief: &Brief) -> Result<Proposal> {
    check(brief)?;
    let language = brief.language;
    let budget = budget(brief);
    let points: Vec<PointProposal> = brief.points.iter().map(|point| point_proposal(point, brief)).collect();
    let outlines: Vec<Outline> = brief.goal.map_or_else(Vec::new, |goal| {
        let (recommended, reason) = recommended_frame(goal, brief);
        let mut outlines: Vec<_> = frames(goal).iter().map(|frame| outline(frame, brief, &budget, (frame.id == recommended).then_some(reason))).collect();
        outlines.sort_by_key(|outline| !outline.recommended);
        // One slide for one point drops the slides that tell the outlines apart, so one outline is enough.
        if single_slide(brief) { outlines.truncate(1); }
        outlines
    });
    // The slides the outlines add, each once and in the order the outlines first use them.
    let mut suggested: Vec<SuggestedSlide> = Vec::new();
    if let Some(goal) = brief.goal {
        for slot in outlines.iter().flat_map(|outline| &outline.slides).filter(|slide| slide.origin == "suggested").filter_map(|slide| slide.slot) {
            if suggested.iter().any(|entry| entry.slot == slot) { continue; }
            suggested.extend(fixed_slot(goal, slot).map(|fixed| suggested_slide(fixed, brief)));
        }
    }
    let questions = questions(brief, &points, &outlines, &budget);
    let blocked = brief.goal.is_none();
    let next_steps: &[L] = if blocked { &[
        ["blocking が true の質問に答え、brief に goal を入れて propose をやり直す", "Answer the blocking question, add the goal to the brief and propose again"],
    ] } else { &[
        ["構成案（outlines）をユーザーに見せ、推奨とその理由、他の案との違いを伝える", "Show the user the outlines: the recommended one, why, and how the others differ"],
        ["ページごとに、図解の第一候補と代わりの候補、入れる情報を示す。question と section はひな型なので内容に合わせて書き直す", "For each slide, show the primary visual, its alternatives and the information to include. The question and section are templates: rewrite them for the content"],
        ["for が user の質問をユーザーに尋ねる。for が author の質問は、依頼文から分かれば呼び出し側が答える", "Ask the user the questions marked for the user. The caller answers the ones marked for the author when the instruction tells"],
        ["内容や順序を変えるときは brief を直して propose をやり直す。ユーザーが案を選んだら、選択を付けて accept する", "To change the content or the order, change the brief and propose again. Once the user has chosen, accept the proposal with their selection"],
        ["未確認の事実や数値は作らない。確かめるまで仮定・未確認として示し、数値は xx のままにする", "Never invent an unconfirmed fact or number: show it as an assumption or an unknown and leave numbers as xx"],
    ] };
    Ok(Proposal {
        version: 1, status: if blocked { "needs_input" } else { "ready_for_choice" }, brief_hash: hash(brief)?, language, goal: brief.goal,
        profile: brief.goal.map(|goal| profile(goal, language)), budget, points, suggested, information: brief.goal.map_or_else(Vec::new, |goal| deck_information(brief, goal)),
        outlines, questions, next_steps: next_steps.iter().map(|step| language.text(*step)).collect(),
        note: NOTE, model_inference: false, classification_verified: false, facts_verified: false,
    })
}

fn catalog_entry<'a>(catalog: &'a Value, preset: &str) -> Option<&'a Value> {
    ["presets", "related"].iter().filter_map(|list| catalog[*list].as_array()).flatten().find(|entry| entry["id"] == preset)
}

/// The catalog's example of a preset, without embedded image bytes: it shows the input shape only.
fn example(entry: &Value) -> Value {
    fn scrub(value: &mut Value) {
        match value {
            Value::Object(object) => for (name, entry) in object.iter_mut() {
                if name == "base64" && entry.is_string() { *entry = json!("<base64 of an approved image; through MCP, register_assets and pass asset_id instead>"); } else { scrub(entry); }
            },
            Value::Array(entries) => entries.iter_mut().for_each(scrub),
            _ => {}
        }
    }
    let mut example = entry["example"].clone();
    scrub(&mut example);
    example
}

/// A preset outside the tables, as the part catalog describes it: its family, whether its example carries icons or an image, and
/// whether it draws measured values. A chart does, and so does a part that cannot be made from its example once the numeric `value`
/// and `values` of the example are taken out: ranked bars, a heatmap or a Sankey flow need them, and a map of places does not. The
/// catalog does not say how many things a preset holds.
fn catalog_traits(entry: &Value) -> Traits {
    fn carries_image(value: &Value) -> bool {
        match value {
            Value::Object(object) => object.iter().any(|(name, entry)| name == "base64" && entry.is_string() || carries_image(entry)),
            Value::Array(entries) => entries.iter().any(carries_image),
            _ => false,
        }
    }
    /// Takes the numeric `value` and `values` out of `value`, and tells whether it had any.
    fn without_values(value: &mut Value) -> bool {
        let numeric = |entry: &Value| entry.is_number() || entry.as_array().is_some_and(|entries| entries.iter().any(Value::is_number));
        match value {
            Value::Object(object) => {
                let before = object.len();
                object.retain(|name, entry| !(matches!(name.as_str(), "value" | "values") && numeric(entry)));
                let removed = object.len() != before;
                object.values_mut().fold(removed, |found, entry| without_values(entry) | found)
            }
            Value::Array(entries) => entries.iter_mut().fold(false, |found, entry| without_values(entry) | found),
            _ => false,
        }
    }
    let category = entry["category"].as_str().unwrap_or_default();
    let chart = entry["family"] == "Charts";
    let family = if chart { Family::Chart } else if carries_image(&entry["example"]) { Family::Image }
        else if matches!(category, "list" | "list-horizontal" | "list-enumeration") { Family::List } else { Family::Diagram };
    let quantities = chart || {
        let mut example = entry["example"].clone();
        without_values(&mut example) && !serde_json::from_value::<crate::parts::PartSpec>(example).is_ok_and(|spec| crate::parts::create("part", &spec).is_ok())
    };
    Traits { family, quantities, icons: entry["example"]["data"]["kind"].as_str().is_some_and(|kind| kind.starts_with("icon_")), pie: category == "pie-chart", holds: (0, 0) }
}

/// Why a plan cannot use the preset chosen for a slide, with what the caller can change.
fn refusal(slide: &str, preset: &str, objection: &Objection, holds: (usize, usize), point: Option<&Point>) -> Error {
    let subject = point.map_or_else(|| "a slide that the outline adds".to_owned(), |point| format!("point \"{}\"", point.id));
    let range = held(holds, Language::En);
    let (why, remedy): (String, Option<String>) = match objection {
        Objection::Excluded(reason) => (reason[1].to_owned(), Some("Remove the exclusion from the brief and propose again".into())),
        Objection::Values => (format!("It draws measured values, and {subject} has none at hand"), Some(match point {
            Some(_) => "Set quantities to true on the point once the values are confirmed with their unit, period and denominator, and propose again",
            None => "Add a point with quantities set to true for this content and propose again",
        }.into())),
        Objection::Image => (format!("It shows an approved image, and {subject} has none"), Some(match point {
            Some(_) => "Set image to true on the point once the image is supplied, and propose again",
            None => "Add a point with image set to true for this content and propose again",
        }.into())),
        Objection::Pie => ("A decision deck compares with bars instead of a pie".into(), Some("Choose a bar chart for the same values".into())),
        Objection::TooMany(count) => (format!("It holds {range} items on one slide, and {subject} has {count}"),
            Some(format!("Divide the point into {} points in the brief or reduce its items, and propose again", slides_for(*count, holds)))),
        Objection::TooFew(count) => (format!("It shows {range} items, and {subject} has {count}"), None),
    };
    let remedy = remedy.map_or_else(|| "Choose another visual or \"text\"".to_owned(), |remedy| format!("{remedy}, or choose another visual or \"text\""));
    Error::Invalid(format!("selection.visuals[\"{slide}\"] is \"{preset}\", which the plan cannot use. {why}. {remedy}"))
}

pub fn accept(brief: &Brief, selection: &Selection) -> Result<Plan> {
    let proposal = propose(brief)?;
    let language = brief.language;
    let Some(goal) = brief.goal else { return Err(Error::Invalid("the brief has no goal: answer the blocking question and propose again".into())); };
    if !selection.confirmed_by_user {
        return Err(Error::Invalid("selection.confirmed_by_user must be true: show the proposal to the user and accept it once they have chosen".into()));
    }
    let outline = proposal.outlines.iter().find(|outline| outline.id == selection.outline_id).ok_or_else(|| Error::Invalid(format!(
        "selection.outline_id \"{}\" is not an outline of this proposal; choose one of: {}", selection.outline_id, proposal.outlines.iter().map(|outline| outline.id).collect::<Vec<_>>().join(", "))))?;
    if outline.slides.iter().any(|slide| slide.origin == "placeholder") {
        return Err(Error::Invalid("the outline has no points yet: add brief.points and propose again".into()));
    }
    let catalog = crate::parts::catalog();
    fn point_of<'a>(proposal: &'a Proposal, slide: &OutlineSlide) -> Option<&'a PointProposal> {
        slide.point_id.as_ref().and_then(|id| proposal.points.iter().find(|point| &point.id == id))
    }
    fn suggested_of<'a>(proposal: &'a Proposal, slide: &OutlineSlide) -> Option<&'a SuggestedSlide> {
        slide.slot.filter(|_| slide.origin == "suggested").and_then(|slot| proposal.suggested.iter().find(|suggested| suggested.slot == slot))
    }
    fn choices_of<'a>(proposal: &'a Proposal, slide: &OutlineSlide) -> Option<&'a VisualChoice> {
        point_of(proposal, slide).map_or_else(|| suggested_of(proposal, slide).map(|suggested| &suggested.visual), |point| point.visual.as_ref())
    }
    let find = |id: &str, field: &str| outline.slides.iter().find(|slide| slide.id == id).ok_or_else(|| Error::Invalid(format!("selection.{field} names \"{id}\", which is not a slide of outline \"{}\"", outline.id)));
    let mut omitted = BTreeSet::new();
    for id in &selection.omit {
        if !find(id, "omit")?.optional { return Err(Error::Invalid(format!("selection.omit names \"{id}\", a decision table that a multi-page decision deck opens and closes with; it cannot be removed"))); }
        if !omitted.insert(id.as_str()) { return Err(Error::Invalid(format!("selection.omit repeats \"{id}\""))); }
    }
    if omitted.len() == outline.slides.len() { return Err(Error::Invalid("selection.omit removes every slide of the outline".into())); }
    for (id, chosen) in &selection.visuals {
        let slide = find(id, "visuals")?;
        if omitted.contains(id.as_str()) { return Err(Error::Invalid(format!("selection.visuals and selection.omit both name \"{id}\""))); }
        if choices_of(&proposal, slide).is_some_and(|visual| visual.primary.kind == "template") { return Err(Error::Invalid(format!("selection.visuals names \"{id}\", a decision table whose form is fixed"))); }
        if chosen != "text" && catalog_entry(&catalog, chosen).is_none() { return Err(Error::Invalid(format!("selection.visuals[\"{id}\"] is \"{chosen}\", which is neither \"text\" nor a preset of part_catalog"))); }
    }
    let mut slides = Vec::new();
    let mut open_items = Vec::new();
    for proposed in outline.slides.iter().filter(|slide| !omitted.contains(slide.id.as_str())) {
        let point = point_of(&proposal, proposed);
        let suggested = suggested_of(&proposal, proposed);
        let choices = choices_of(&proposal, proposed);
        // What the brief says is at hand for the slide, and the table of its relation or of its slot.
        let source = proposed.point_id.as_ref().and_then(|id| brief.points.iter().find(|point| &point.id == id));
        let material = source.map_or(Material { items: None, quantities: None, image: false }, |point| Material { items: point.items, quantities: point.quantities, image: point.image });
        let table: &'static [Entry] = match (source, suggested) {
            (Some(point), _) => point.relation.map(entries).unwrap_or_default(),
            (None, Some(suggested)) => fixed_slot(goal, suggested.slot).map(|slot| slot_table(slot.visual)).unwrap_or_default(),
            (None, None) => &[],
        };
        // The candidate of the proposal that a choice names, with its place: the primary one is first.
        let offered = |test: &dyn Fn(&Candidate) -> bool| choices.and_then(|choices| std::iter::once(&choices.primary).chain(&choices.alternatives).enumerate().find(|(_, candidate)| test(*candidate)));
        let visual = match (selection.visuals.get(&proposed.id).map(String::as_str), choices) {
            (Some("text"), _) => match offered(&|candidate: &Candidate| candidate.kind == "text") {
                Some((index, candidate)) => PlannedVisual { kind: "text", preset: None, name: candidate.name.clone(), choice: if index == 0 { "recommended" } else { "alternative" },
                    reason: Some(candidate.reason.clone()), needs: Some(candidate.needs.clone()) },
                None => PlannedVisual { kind: "text", preset: None, name: language.text(TEXT.name), choice: "other", reason: None, needs: Some(language.text(TEXT.needs)) },
            },
            (Some(chosen), _) => {
                // The entry of the slide's own table decides. A preset of another table is held to the widest count the tables give
                // it, and a preset outside the tables to what the part catalog says of it.
                let own = table.iter().find(|entry| entry.preset == chosen);
                let elsewhere: Vec<&'static Entry> = if own.is_some() { Vec::new() } else { tables().filter(|entry| entry.preset == chosen).collect() };
                let traits = match (own, elsewhere.first()) {
                    (Some(entry), _) => entry.traits(),
                    (None, Some(first)) => {
                        let unbounded = elsewhere.iter().any(|entry| entry.holds == (0, 0));
                        let widest = (elsewhere.iter().map(|entry| entry.holds.0).min().unwrap_or(0), elsewhere.iter().map(|entry| entry.holds.1).max().unwrap_or(0));
                        Traits { holds: if unbounded { (0, 0) } else { widest }, ..first.traits() }
                    }
                    (None, None) => catalog_entry(&catalog, chosen).map_or(Traits { family: Family::Diagram, quantities: false, icons: false, pie: false, holds: (0, 0) }, catalog_traits),
                };
                if let Some(problem) = objection(traits, &material, Some(goal), &brief.exclusions) { return Err(refusal(&proposed.id, chosen, &problem, traits.holds, source)); }
                match (offered(&|candidate: &Candidate| candidate.preset == Some(chosen)), own, elsewhere.first()) {
                    (Some((index, candidate)), _, _) => PlannedVisual { kind: candidate.kind, preset: candidate.preset.map(str::to_owned), name: candidate.name.clone(),
                        choice: if index == 0 { "recommended" } else { "alternative" }, reason: Some(candidate.reason.clone()), needs: Some(candidate.needs.clone()) },
                    // The table of the slide has it, further down than the proposal lists.
                    (None, Some(entry), _) => PlannedVisual { kind: "part", preset: Some(chosen.to_owned()), name: language.text(entry.name), choice: "other",
                        reason: Some(language.text(entry.reason)), needs: Some(language.text(entry.needs)) },
                    (None, None, known) => {
                        open_items.push(OpenItem { scope: proposed.id.clone(), status: "to_confirm",
                            item: language.text(["この図解が内容に合うか（このページ向けのルールにない選択のため、項目の数や必要な内容との適合は確かめていない）", "Whether this visual suits the content: the rules do not give it for this slide, so its fit for the slide's items and content was not checked"]),
                            handling: language.text(["part_catalog の schema と example で、収まる項目数と必要な内容を確かめてから作る", "Check in the schema and example of part_catalog how many items it holds and what it needs before building"]) });
                        PlannedVisual { kind: "part", preset: Some(chosen.to_owned()), choice: "other", reason: None, needs: known.map(|entry| language.text(entry.needs)),
                            name: known.map_or_else(|| catalog_entry(&catalog, chosen).and_then(|entry| entry["name"].as_str()).unwrap_or(chosen).to_owned(), |entry| language.text(entry.name)) }
                    }
                }
            }
            (None, Some(choices)) => {
                // The primary candidate of a point that no visual holds on one slide stands for several slides, and a plan slide is one.
                if let (Some(parts), Some(count), Some(source)) = (choices.split, material.items, source) {
                    return Err(Error::Invalid(format!(
                        "slide \"{}\" presents point \"{}\", whose {count} items exceed what one slide holds with \"{}\" ({}). Divide the point into {parts} points in the brief or reduce its items, and propose again; or choose \"text\" or a visual that holds them in selection.visuals",
                        proposed.id, source.id, choices.primary.preset.unwrap_or("text"), choices.primary.holds.map_or_else(String::new, |holds| held((holds[0], holds[1]), Language::En)))));
                }
                PlannedVisual { kind: choices.primary.kind, preset: choices.primary.preset.map(str::to_owned), name: choices.primary.name.clone(),
                    choice: "recommended", reason: Some(choices.primary.reason.clone()), needs: Some(choices.primary.needs.clone()) }
            }
            (None, None) => return Err(Error::Invalid(format!(
                "slide \"{}\" has no visual because its point has no relation: add the relation to the brief, or choose a preset or \"text\" in selection.visuals", proposed.id))),
        };
        let information: Vec<Need> = proposed.information.iter().chain(point.into_iter().flat_map(|point| &point.information))
            .chain(suggested.into_iter().flat_map(|suggested| &suggested.information)).cloned().collect();
        for need in information.iter().filter(|need| matches!(need.status, "missing" | "unknown" | "assumption" | "to_confirm")) {
            let handling: L = match need.status {
                "assumption" => ["スライド上で仮定と明記する", "State on the slide that it is an assumption"],
                "to_confirm" => ["ユーザーに確かめる。確かめるまで事実として書かない", "Ask the user; do not state it as a fact until confirmed"],
                _ => ["未確認として示し、数値は xx のままにする。作らない", "Show it as unknown and leave numbers as xx; do not invent it"],
            };
            open_items.push(OpenItem { scope: proposed.id.clone(), item: need.item.clone(), status: need.status, handling: need.note.clone().unwrap_or_else(|| language.text(handling)) });
        }
        slides.push(PlannedSlide {
            id: proposed.id.clone(), origin: proposed.origin, slot: proposed.slot, role: proposed.role.or(point.map(|point| point.role)).or(suggested.map(|suggested| suggested.role)).unwrap_or("claim"), section: proposed.section.clone(),
            question: point.map(|point| point.question.clone()).or_else(|| suggested.map(|suggested| suggested.question.clone())).unwrap_or_default(),
            point_id: proposed.point_id.clone(), label: point.map(|point| point.label.clone()), visual, information,
        });
    }
    // Each decision of the tables names the analysis slide that supports it, and that slide has a part.
    if slides.iter().any(|slide| slide.visual.kind == "template") && !slides.iter().any(|slide| slide.visual.kind == "part") {
        return Err(Error::Invalid("a decision deck that opens and closes with the decision tables needs an analysis slide with a part between them, because each decision names the slide that supports it: keep at least one point with a visual other than \"text\"".into()));
    }
    for need in proposal.information.iter().filter(|need| need.status == "missing") {
        open_items.push(OpenItem { scope: "deck".into(), item: need.item.clone(), status: need.status, handling: language.text(["ユーザーに確かめる。推測で埋めない", "Ask the user; do not fill it in by guessing"]) });
    }
    let inputs: BTreeMap<String, Value> = slides.iter().filter(|slide| slide.visual.kind == "part").filter_map(|slide| slide.visual.preset.as_ref())
        .filter_map(|preset| catalog_entry(&catalog, preset).map(|entry| (preset.clone(), example(entry)))).collect();
    let projected = matches!(brief.delivery, Some(Delivery::Live | Delivery::Recorded)) || brief.delivery.is_none() && goal == Goal::Talk;
    let mut build: Vec<L> = vec![
        ["スライド ID（s1 など）をそのまま使う。alignment はこの ID で計画と入力を照らし合わせる", "Keep the slide IDs (s1 and so on): alignment compares the plan and the input by them"],
        ["inputs は part_catalog の合成例で、形だけを示す。ラベル・値・画像をすべて実際の内容に置き換える", "inputs holds synthetic examples from part_catalog that show the shape only: replace every label, value and image with the real content"],
        ["guided で作る場合は best_practice_guide を読み、validate_guided_presentation で確かめてから create_guided_presentation を呼ぶ", "For guided creation read best_practice_guide, check with validate_guided_presentation, then call create_guided_presentation"],
    ];
    if slides.iter().any(|slide| slide.visual.kind == "template") { build.push(["C02 と C03 は guided の pattern_id で指定し、issues に3〜6件の決定事項を入れる", "Name C02 and C03 as the guided pattern_id of their slides, and put the 3-6 decisions into issues"]); }
    if slides.iter().any(|slide| slide.visual.kind == "text") { build.push(["文字だけのページは guided では作れない。作成後に edit_slides と apply_operations で追加する", "Guided creation has no text-only page: add text-led pages afterwards with edit_slides and apply_operations"]); }
    build.extend([
        ["open_items は確かめるまで仮定・未確認として示す。事実や数値を作らない", "Show every open item as an assumption or an unknown until it is confirmed; never invent a fact or number"],
        ["作成後は preview_presentation と preflight_presentation で確かめ、直す案をユーザーに示してから編集する", "After creation check with preview_presentation and preflight_presentation, and show the user what you would change before editing"],
    ] as [L; 2]);
    let omitted: Vec<String> = outline.slides.iter().filter(|slide| omitted.contains(slide.id.as_str())).map(|slide| slide.id.clone()).collect();
    let mut plan = Plan {
        version: 1, plan_hash: String::new(), brief_hash: proposal.brief_hash, instruction: brief.instruction.clone(), language, goal, profile: profile(goal, language),
        outline_id: outline.id, outline_name: outline.name.clone(), omitted, inputs, slides,
        information: proposal.information, open_items, authoring: json!({"context": if projected { "projection" } else { "reading" }}),
        build: build.iter().map(|step| language.text(*step)).collect(), confirmed_by_user: true,
        note: NOTE, model_inference: false, classification_verified: false, facts_verified: false,
    };
    // The hash names the plan itself and is taken with this field empty, so two selections that lead to the same plan share it.
    plan.plan_hash = hash(&plan)?;
    Ok(plan)
}

pub fn alignment(brief: &Brief, selection: &Selection, input: &GuidedInput) -> Result<Alignment> {
    let plan = accept(brief, selection)?;
    // What each copy of a supplied slide shows: its part, or the decision table that its pattern names. Guided validation refuses a
    // repeated slide ID; here every copy is compared with the plan, and `first` keeps the IDs in the order of their first copies.
    let mut supplied: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let (mut first, mut duplicated): (Vec<&str>, Vec<String>) = (Vec::new(), Vec::new());
    for slide in &input.slides {
        let copies = supplied.entry(slide.id.as_str()).or_default();
        match copies.len() { 0 => first.push(slide.id.as_str()), 1 => duplicated.push(slide.id.clone()), _ => {} }
        copies.push(match (&slide.part, slide.pattern_id.as_str()) {
            (Some(part), _) => part.preset.clone(),
            (None, table @ ("C02" | "C03")) => table.to_owned(),
            (None, pattern) => format!("no part (pattern_id {pattern})"),
        });
    }
    let planned_ids: BTreeSet<&str> = plan.slides.iter().map(|slide| slide.id.as_str()).collect();
    // Guided creation has no text-only page, so a planned one is expected to be absent and is added afterwards.
    let absent = |slide: &&PlannedSlide, text: bool| (slide.visual.kind == "text") == text && !supplied.contains_key(slide.id.as_str());
    let missing: Vec<String> = plan.slides.iter().filter(|slide| absent(slide, false)).map(|slide| slide.id.clone()).collect();
    let added_after_creation: Vec<String> = plan.slides.iter().filter(|slide| absent(slide, true)).map(|slide| slide.id.clone()).collect();
    let unplanned: Vec<String> = first.iter().filter(|id| !planned_ids.contains(*id)).map(|id| (*id).to_owned()).collect();
    let common_planned: Vec<&str> = plan.slides.iter().map(|slide| slide.id.as_str()).filter(|id| supplied.contains_key(id)).collect();
    let common_supplied: Vec<&str> = first.iter().copied().filter(|id| planned_ids.contains(id)).collect();
    let mut differences: Vec<Difference> = Vec::new();
    for slide in &plan.slides {
        let expected = slide.visual.preset.as_deref().unwrap_or(slide.visual.kind);
        for actual in supplied.get(slide.id.as_str()).into_iter().flatten().filter(|actual| actual.as_str() != expected) {
            let difference = Difference { scope: slide.id.clone(), field: "visual", planned: expected.to_owned(), supplied: actual.clone() };
            if !differences.contains(&difference) { differences.push(difference); }
        }
    }
    if input.profile_id != plan.profile.id { differences.push(Difference { scope: "deck".into(), field: "profile", planned: plan.profile.id.into(), supplied: input.profile_id.clone() }); }
    let language = key(&plan.language);
    if input.language != language { differences.push(Difference { scope: "deck".into(), field: "language", planned: language, supplied: input.language.clone() }); }
    let order_changed = common_planned != common_supplied;
    Ok(Alignment {
        aligned: missing.is_empty() && unplanned.is_empty() && duplicated.is_empty() && differences.is_empty() && !order_changed,
        planned_slides: plan.slides.len(), supplied_slides: input.slides.len(), plan_hash: plan.plan_hash, missing, unplanned, duplicated, added_after_creation, order_changed, differences,
        note: "A structural comparison by slide ID, visual, profile and language. A difference is a question to settle with the user, not an error; the content of the slides is not compared. A planned text-led page is expected to be absent from a guided input and is listed in added_after_creation.",
        model_inference: false, classification_verified: false, facts_verified: false,
    })
}

/// The vocabulary of a brief with its Japanese and English descriptions, the visuals each relation leads to, and the input schemas.
pub fn guide() -> Value {
    let both = |text: L| json!({"ja": text[0], "en": text[1]});
    json!({
        "version": 1,
        "summary": "Proposal mode plans a new deck with the user before anything is built. propose_presentation turns a brief into outlines, a visual per slide with alternatives, the information each slide needs and the questions that remain. accept_proposal turns the user's choices into one plan. proposal_alignment compares a guided input with that plan.",
        "workflow": [
            "Write the brief from the user's instruction: record the instruction verbatim, and state only what the instruction or the user's material says. Leave a field out when you do not know it; the proposal then asks.",
            "List the points in the order they should appear. Give each the relation its content has; omit the relation when the material does not state one. Set quantities and image only when the values or the image are at hand.",
            "Call propose_presentation. Show the user the outlines, the visual and alternatives of each slide and the information to supply, and ask the questions marked for the user. Say with them which picture opens the deck: a preset photo that fits, an own one or none.",
            "Change the brief and propose again until the user is content: add, remove, split or reorder points, set keep_order when the user gave the order, add exclusions the user asks for.",
            "Call accept_proposal with the outline the user chose, the visuals they changed and the slides they removed. Set confirmed_by_user only after the user chose. A visual that the brief rules out for a slide is refused with what to change, and so is a point whose items no visual holds on one slide: divide it in the brief or reduce its items first.",
            "Build the deck from the plan and keep its slide IDs. Keep every open item visible as an assumption or an unknown.",
        ],
        "goals": GOALS.iter().map(|(goal, text)| json!({"id": goal, "description": both(*text), "profile_id": profile(*goal, Language::En).id,
            "outlines": frames(*goal).iter().map(|frame| json!({"id": frame.id, "name": both(frame.name), "use_when": both(frame.use_when)})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "deliveries": DELIVERIES.iter().map(|(delivery, text)| json!({"id": delivery, "description": both(*text)})).collect::<Vec<_>>(),
        "relations": RELATIONS.iter().map(|(relation, text)| json!({"id": relation, "description": both(*text),
            "visuals": entries(*relation).iter().map(|entry| if entry.preset.is_empty() { "text" } else { entry.preset }).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "exclusions": ["visuals", "diagrams", "charts", "icons", "images"],
        "limits": {"points": MAX_POINTS, "instruction_characters": 2000, "guided_slides": GUIDED_SLIDE_LIMIT},
        "brief_schema": schemars::schema_for!(Brief),
        "selection_schema": schemars::schema_for!(Selection),
        "note": NOTE,
        "model_inference": false,
        "classification_verified": false,
        "facts_verified": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOAL_LIST: [Goal; 5] = [Goal::Decision, Goal::Explanation, Goal::Training, Goal::Status, Goal::Talk];

    fn fixed_slots(goal: Goal) -> impl Iterator<Item = &'static Fixed> {
        frames(goal).iter().flat_map(|frame| frame.slots).filter_map(|slot| match slot { Slot::Fixed(fixed) => Some(fixed), Slot::Points => None })
    }

    #[test]
    fn a_slot_key_names_one_slide_within_a_goal() {
        // A proposal describes every suggested slide once by its slot key, so two frames of one goal must not give a key two meanings.
        for goal in GOAL_LIST {
            for slot in fixed_slots(goal) {
                for other in fixed_slots(goal).filter(|other| other.key == slot.key) {
                    assert_eq!((slot.role, slot.section, slot.question, slot.visual, slot.keep, slot.info), (other.role, other.section, other.question, other.visual, other.keep, other.info), "{goal:?} {}", slot.key);
                }
            }
        }
    }

    #[test]
    fn every_frame_places_the_points_once_and_has_its_own_id() {
        for goal in GOAL_LIST {
            let ids: BTreeSet<_> = frames(goal).iter().map(|frame| frame.id).collect();
            assert_eq!(ids.len(), frames(goal).len());
            assert!(frames(goal).len() >= 2, "{goal:?} offers a choice");
            for frame in frames(goal) {
                assert_eq!(frame.slots.iter().filter(|slot| matches!(slot, Slot::Points)).count(), 1, "{}", frame.id);
                let keys: Vec<_> = frame.slots.iter().filter_map(|slot| match slot { Slot::Fixed(fixed) => Some(fixed.key), Slot::Points => None }).collect();
                assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), keys.len(), "{}", frame.id);
            }
            let brief = Brief { version: 1, instruction: "x".into(), language: Language::En, goal: Some(goal), audience: None, purpose: None, delivery: None, minutes: None, slide_count: None, points: Vec::new(), keep_order: false, exclusions: Exclusions::default() };
            assert!(ids.contains(recommended_frame(goal, &brief).0));
        }
    }

    #[test]
    fn slots_that_take_a_point_exist_and_are_content_slides() {
        let mut adopting = BTreeSet::new();
        for goal in GOAL_LIST {
            for slot in fixed_slots(goal).filter(|slot| !adopts(slot.key).is_empty()) {
                adopting.insert(slot.key);
                assert!(matches!(slot.visual, SlotVisual::Relation(_)), "{} takes points but has a fixed visual", slot.key);
            }
        }
        assert_eq!(adopting.into_iter().collect::<Vec<_>>(), ["alternatives", "approach", "before", "changes", "flow", "options", "overview", "pitfalls", "risks", "status-summary"]);
    }

    #[test]
    fn a_table_names_a_preset_once_and_no_outline_exceeds_the_guided_limit() {
        // accept looks the chosen preset up in the table of its slide by the preset ID.
        for table in RELATIONS.iter().map(|(relation, _)| entries(*relation)).chain([AGENDA]) {
            let presets: Vec<_> = table.iter().map(|entry| entry.preset).collect();
            assert_eq!(presets.iter().collect::<BTreeSet<_>>().len(), presets.len(), "{presets:?}");
        }
        // A plan has the points and the slides one frame adds, so guided creation never needs authoring.slide_limit raised for it.
        for goal in GOAL_LIST {
            for frame in frames(goal) { assert!(MAX_POINTS + frame.slots.len() - 1 <= GUIDED_SLIDE_LIMIT, "{}", frame.id); }
        }
    }

    #[test]
    fn the_part_catalog_describes_a_preset_outside_the_tables() {
        let catalog = crate::parts::catalog();
        let traits = |preset: &str| catalog_traits(catalog_entry(&catalog, preset).unwrap_or_else(|| panic!("{preset}")));
        let seen = |preset: &str| { let traits = traits(preset); (traits.family == Family::Chart, traits.family == Family::List, traits.family == Family::Image, traits.quantities, traits.icons, traits.pie) };
        assert_eq!(seen("area-graph/balanced"), (true, false, false, true, false, false));
        assert_eq!(seen("pie-chart/focus"), (true, false, false, true, false, true));
        assert_eq!(seen("list/labeled"), (false, true, false, false, false, false));
        assert_eq!(seen("list-horizontal/icon-cards"), (false, true, false, false, true, false));
        assert_eq!(seen("venn/balanced"), (false, false, false, false, false, false));
        // A diagram draws measured values when its part cannot be made from its example without them. Coordinates, positions,
        // ratings and a schedule are not measured values, and a map of places draws without its values.
        for preset in ["ranking/balanced", "ranking/focus", "scale-contrast/labeled", "grow/balanced", "matrix/heatmap", "flow/sankey", "map/focus", "interactive/dashboard"] {
            assert_eq!(seen(preset), (false, false, false, true, false, false), "{preset}");
        }
        for preset in ["map/balanced", "map/labeled", "interactive/summary", "gantt-chart/balanced", "matrix/risk", "matrix/harvey-balls", "flow/journey", "flow/swimlane", "correlation/balanced", "diagram/custom", "list-enumeration/screenshot-callouts"] {
            assert!(!traits(preset).quantities, "{preset}");
        }
        // The catalog agrees with the tables about the presets both know, and a table asks for values wherever the part needs them.
        for entry in tables().filter(|entry| !entry.preset.is_empty()) {
            let (stated, read) = (entry.traits(), traits(entry.preset));
            assert_eq!((stated.family == Family::Chart, stated.family == Family::Image, stated.icons, stated.pie), (read.family == Family::Chart, read.family == Family::Image, read.icons, read.pie), "{}", entry.preset);
            assert_eq!(matches!(stated.family, Family::List | Family::Figures), read.family == Family::List, "{}", entry.preset);
            assert!(stated.quantities || !read.quantities, "{} needs values that its table does not ask for", entry.preset);
        }
    }

    #[test]
    fn every_table_entry_is_complete() {
        let tables = RELATIONS.iter().map(|(relation, _)| entries(*relation)).chain([AGENDA, DECISION_SUMMARY, DECISION_CLOSE]);
        for entry in tables.flatten() {
            assert!(entry.holds.0 <= entry.holds.1, "{}", entry.preset);
            assert_eq!(entry.preset.is_empty(), entry.family == Family::Text, "only a text page has no preset");
            assert_eq!(entry.quantities, matches!(entry.family, Family::Chart | Family::Figures), "{}", entry.preset);
            for text in [entry.name, entry.reason, entry.needs] { assert!(text.iter().all(|text| !text.trim().is_empty()), "{}", entry.preset); }
        }
        // Every relation ends in a candidate that needs neither values nor an image, so a proposal never comes back empty-handed.
        for (relation, text) in RELATIONS {
            assert!(text.iter().all(|text| !text.is_empty()));
            assert!(entries(*relation).iter().any(|entry| !entry.quantities && entry.family != Family::Image), "{relation:?}");
        }
        assert_eq!((RELATIONS.len(), GOALS.len(), DELIVERIES.len()), (20, 5, 4));
        assert_eq!(RELATIONS.iter().map(|entry| key(&entry.0)).collect::<BTreeSet<_>>().len(), 20);
    }
}
