use crate::{document::Document, model::{Deck, Element, Slide, TextAlign, TextFormat, valid_text}, parts::{PartSpec, state::{AuthoredText, PartInstance, TextFinish}}, review::ElementAccessibility, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const COMMON: &str = include_str!("../../../docs/authoring/common.md");
const PATTERNS: &str = include_str!("../../../docs/authoring/consulting-patterns.json");
const DEFAULT_SLIDE_LIMIT: usize = 32;
const MAX_SLIDE_LIMIT: usize = 128;
pub const MAX_RECORD_BYTES: usize = crate::limits::MIB;
pub(crate) const LAYOUT_ID: &str = "guided-content";
const MASTER_ID: &str = "guided-master";
const SOURCE_ID: &str = "source";
const PAGE_ID: &str = "page";
/// The size, in canvas pixels, at which every guided slide draws its source line and page number. The guided input cannot change it.
const ANNOTATION_SIZE: f64 = 12.0;
/// The size and frame of the section label above the headline, unless a body floor above this size raises it (see `section_label`).
const SECTION_SIZE: f64 = 18.0;
const SECTION_FRAME: [f64; 4] = [64.0, 24.0, 1152.0, 28.0];
const PROFILES: &[(&str, &str, &str)] = &[
    ("consulting-decision", "Consulting and decision meetings", include_str!("../../../docs/authoring/consulting-decision.md")),
    ("technical-explainer", "Technical explanation", include_str!("../../../docs/authoring/technical-explainer.md")),
    ("event-talk", "Event presentation", include_str!("../../../docs/authoring/event-talk.md")),
    ("status-report", "Reports and operational updates", include_str!("../../../docs/authoring/status-report.md")),
];

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuidedInput {
    pub version: u32, pub profile_id: String, pub title: String, pub audience: String, pub purpose: String,
    pub governing_message: String, pub language: String,
    #[serde(default)] pub brand_color: Option<String>,
    #[serde(default, skip_serializing_if="Option::is_none")] pub authoring: Option<Authoring>,
    pub evidence: Vec<Evidence>,
    #[serde(default)] pub issues: Vec<DecisionIssue>,
    pub slides: Vec<GuidedSlide>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuidedRecord { pub version: u32, pub input: GuidedInput }

pub(crate) fn validate_record(record:&GuidedRecord)->Result<()> {
    let mut value=serde_json::to_value(record)?;
    let size=crate::provenance::record_bytes(&mut value)?;
    if size>MAX_RECORD_BYTES {return Err(Error::Limit(format!("guided creation record exceeds {MAX_RECORD_BYTES} bytes ({size} bytes without its images)")));}
    if record.version!=1 {return Err(Error::Unsupported("guided creation record version".into()));}
    if record.input.slides.iter().any(|slide|slide.speaker_notes.is_some()) {return Err(Error::Invalid("guided creation record must not duplicate speaker_notes".into()));}
    crate::provenance::check_storable(&value,1).map_err(|error|match error {
        Error::Limit(message)=>Error::Limit(format!("guided creation record: {message}")),
        Error::Invalid(message)=>Error::Invalid(format!("guided creation record: {message}")),
        error=>error,
    })?;
    // Content checks run only at creation so stored snapshots stay readable as rules evolve.
    Ok(())
}

/// The creation record that opening a presentation keeps: a slide part whose image opening could not put back (it is still a
/// `provenance::MEDIA_REFERENCE`, issue 123) is left out of the record with a warning, so a document never holds a reference in the place of
/// an image.
pub(crate) fn imported_record(record:Option<GuidedRecord>,warnings:&mut Vec<String>)->Option<GuidedRecord> {
    let mut record=record?;
    for (index,slide) in record.input.slides.iter_mut().enumerate() {
        let Some(path)=slide.part.as_ref().and_then(|part|serde_json::to_value(part).ok()).as_ref().and_then(crate::provenance::unresolved_media) else {continue;};
        warnings.push(format!("PART_METADATA_UNMANAGED guided_record.input.slides[{index}] (slide_id={}): part{path}: {}; the creation record keeps this slide without its part definition",slide.id,crate::provenance::UNRESOLVED_MEDIA));
        slide.part=None;
    }
    Some(record)
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub id: String, pub kind: EvidenceKind, pub reference: String, pub statement: String,
    /// A short form of `reference` for the source line at the foot of each slide that cites this evidence: one line of at most 60
    /// characters. The line shows `[ID] label` when this is given and `[ID] reference` when it is not. `reference` stays whole in the
    /// notes (unless `ledger_notes` is `none`) and in the creation record.
    #[serde(default, skip_serializing_if="Option::is_none")]
    #[schemars(length(min=1, max=60), regex(pattern = r"^[^\r\n]*$"))] pub label: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind { Source, Assumption, Unknown }

#[derive(Clone, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Authoring {
    pub context: Option<AuthoringContext>,
    pub density: Option<AuthoringDensity>,
    pub spacing: Option<AuthoringSpacing>,
    #[schemars(range(min=12, max=40))] pub body_font_min: Option<f64>,
    #[schemars(range(min=28, max=64))] pub headline_font_size: Option<f64>,
    #[schemars(length(min=1, max=100))] pub font_family: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")] pub headline_style: Option<HeadlineStyle>,
    #[serde(skip_serializing_if="Option::is_none")]
    #[schemars(range(min=32, max=128))] pub slide_limit: Option<usize>,
    #[serde(skip_serializing_if="Option::is_none")] pub ledger_notes: Option<LedgerNotes>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all="snake_case")]
pub enum LedgerNotes { #[default] Full, Summary, None }

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all="snake_case")]
pub enum HeadlineStyle { #[default] Sentence, Keyword }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all="snake_case")]
pub enum AuthoringContext { Reading, Projection }

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all="snake_case")]
pub enum AuthoringDensity { #[default] Comfortable, Compact }

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all="snake_case")]
pub enum AuthoringSpacing { #[default] Standard, Relaxed }

struct ResolvedAuthoring<'a> {
    body_floor: f64, headline_size: f64, margin: f64, gap: f64,
    line_spacing: u32, paragraph_spacing: u32, font_family: Option<&'a str>,
}

impl ResolvedAuthoring<'_> {
    /// The height of one line of text of `size`.
    fn line(&self,size:f64)->f64 {crate::rich_text::line_height(size,Some(crate::rich_text::Spacing::Percent(self.line_spacing)),0.0)}

    /// The height of two paragraphs of one line each.
    fn two_lines(&self,size:f64)->f64 {size*(2.0*self.line(100000.0)+self.paragraph_spacing as f64)/100000.0}

    /// The settings for body text, which the parts of the deck keep so that `update_part` can finish them the same way.
    fn body_text(&self) -> AuthoredText {
        AuthoredText {body_floor:self.body_floor,line_spacing:self.line_spacing,paragraph_spacing:self.paragraph_spacing,font_family:self.font_family.map(Into::into)}
    }
}

impl Authoring {
    fn has_typography(&self) -> bool {
        self.context.is_some() || self.density.is_some() || self.spacing.is_some()
            || self.body_font_min.is_some() || self.headline_font_size.is_some() || self.font_family.is_some()
            || (self.headline_style.is_none() && self.slide_limit.is_none() && self.ledger_notes.is_none())
    }

    fn resolve(&self, profile: &str) -> ResolvedAuthoring<'_> {
        let projection = self.context.unwrap_or(if profile=="event-talk" {AuthoringContext::Projection} else {AuthoringContext::Reading})==AuthoringContext::Projection;
        let compact = self.density.unwrap_or_default()==AuthoringDensity::Compact;
        let relaxed = self.spacing.unwrap_or_default()==AuthoringSpacing::Relaxed;
        ResolvedAuthoring {
            body_floor: self.body_font_min.unwrap_or(if projection {24.0} else {16.0}),
            headline_size: self.headline_font_size.unwrap_or(if projection {40.0} else {34.0}),
            margin: if compact {48.0} else {64.0}, gap: if relaxed {24.0} else {12.0},
            line_spacing: crate::rich_text::em_percent(if relaxed {1.3} else {1.15}),
            paragraph_spacing: if compact {0} else {20000}, font_family: self.font_family.as_deref(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuidedSlide {
    pub id: String, pub section: String, pub headline: String, pub sentence_form: String,
    pub pattern_id: String, pub question: String, pub parent_message: String, pub transition: String,
    pub parallel_basis: String,
    #[serde(default)] pub part: Option<PartSpec>,
    pub support: Vec<ClauseSupport>,
    #[serde(default)] pub numbers: Vec<NumberEvidence>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    #[schemars(length(max=4000))] pub speaker_notes: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClauseSupport { pub clause: String, pub body_paths: Vec<String>, pub evidence_ids: Vec<String> }

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NumberEvidence { pub path: String, pub value: Value, pub evidence_id: String }

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionIssue {
    pub id: String, pub question: String, pub requested_decision: String, pub criterion: String,
    pub owner: String, pub due: String, pub evidence_ids: Vec<String>, pub analysis_slide_ids: Vec<String>,
}

#[derive(Serialize)]
pub struct Review {
    pub ready: bool, pub issues: Vec<String>,
    /// The slide problems among `issues`, structured; absent when there are none.
    #[serde(skip_serializing_if="Vec::is_empty")] pub diagnostics: Vec<Diagnostic>,
    /// What the creation does not treat as a problem, so that `ready` does not depend on it, but that the author may want to change: a source
    /// line shortened to the evidence IDs, text that a fixed size leaves below the body floor. Absent when there is none.
    #[serde(skip_serializing_if="Vec::is_empty")] pub warnings: Vec<Diagnostic>,
    /// How many warnings beyond the listed maximum were counted, not listed. Absent when none were left out.
    #[serde(skip_serializing_if="is_zero")] pub warnings_omitted: usize,
    pub review_required: Vec<String>,
    /// The deck's mix of part presets (slides and instances per preset, the longest runs of one preset, slides with a relationship diagram and
    /// slides without a part). Information for review, never a target; absent when the input has no slides.
    #[serde(skip_serializing_if="Option::is_none")] pub expression: Option<Value>,
    pub semantic_truth_verified: bool, pub office_visual_parity: bool,
}

pub fn profiles() -> Value {
    json!({"version":1,"profiles":PROFILES.iter().map(|(id,title,_)|json!({"id":id,"title":title,"language":"en","default_primary":"1976D2"})).collect::<Vec<_>>()})
}

pub fn guide(id: &str) -> Result<Value> {
    let (_,title,content)=PROFILES.iter().find(|entry|entry.0==id).ok_or_else(||Error::Unsupported("unknown authoring profile".into()))?;
    let patterns:Value=if id=="consulting-decision" {serde_json::from_str(PATTERNS)?} else {json!([])};
    let automatic_patterns=if id=="consulting-decision" {vec!["native-part","C02","C03"]} else {vec!["native-part"]};
    let numeric_exclusions=excluded_numeric_guidance();
    Ok(json!({"version":1,"profile_id":id,"title":title,"language":"en","markdown":format!("{}\n\n{}\n\nAuthoring overrides: authoring.slide_limit explicitly selects {DEFAULT_SLIDE_LIMIT}..{MAX_SLIDE_LIMIT} slides (default {DEFAULT_SLIDE_LIMIT}); resource capacity limits still apply. authoring.headline_style defaults to sentence. keyword waives Japanese decision headline length and adjacent sentence-form variation only; supported sentence_form names, logical support, evidence and numeric declarations remain required. These validation-only options do not activate typography overrides. authoring.ledger_notes selects full (default, unchanged legacy notes), summary (speaker text first, readable question/claim/evidence references), or none (speaker text only). A notes-mode-only override does not activate typography. Summary/none preserve the complete creation input except duplicated speaker_notes in document.guided_record and PPTX Custom XML; retrieve the record with MCP get_document or the SDK session.document. It is a creation snapshot, not proof of current content, and these modes are not privacy redaction. speaker_notes allows 4000 Unicode scalars; complete slide notes allow 8000 including separators and summaries. No text is truncated. The independent creation-record JSON budget is {MAX_RECORD_BYTES} bytes without the images of parts; total provenance XML remains limited to 2 MiB and summary/none creation rejects input that would exceed it after XML escaping. Stored records are validated structurally (XML 1.0 characters in strings and keys, at most {} nesting levels below the provenance root, exact XML reread); content checks run only at creation. preflight_presentation with checks personal_data scans the record and export_clean_copy removes it when sources or notes is selected.\n\n{numeric_exclusions}",COMMON.trim_start_matches('\u{feff}'),content.trim_start_matches('\u{feff}'),crate::provenance::MAX_VALUE_DEPTH),"patterns":patterns,"input_schema":schemars::schema_for!(GuidedInput),"automatic_patterns":automatic_patterns,"semantic_truth_verified":false,"limits":{"slides":DEFAULT_SLIDE_LIMIT,"maximum_slides":MAX_SLIDE_LIMIT,"evidence":64,"issues":6,"speaker_notes_scalars":4000,"slide_notes_scalars":8000,"guided_record_bytes":MAX_RECORD_BYTES},"creation":"Supply a structured, evidence-linked input; validate_guided_presentation before create_guided_presentation. No model call or file write."}))
}

fn required(value:&str, maximum:usize, field:&str, issues:&mut Vec<String>) {
    if value.trim().is_empty() || valid_text(value,maximum).is_err() {issues.push(format!("{field}: nonempty text within {maximum} characters is required"));}
}

/// Geometry, version and structural index keys that never require a `numbers` source/assumption declaration on any part.
pub const EXCLUDED_NUMERIC_KEYS:&[&str]=&["x","y","width","height","font_size","detail_font_size","stroke_width","version","from","to","start","end","longitude","latitude"];

/// Part-scoped layout, placement, index and diagram step-badge paths below `/data` (`*` matches an array index) excluded from `numbers`
/// declarations. Only these exact `(data.kind, path)` pairs are excluded; quantitative fields (including any other `number`) still require
/// an exact `numbers` entry.
pub const EXCLUDED_NUMERIC_PATHS:&[(&[&str],&[&str])]=&[
    (&["icon_cards","fact_columns","kpi_cards"],&["columns"]),
    (&["icon_cards","icon_rows","shift_rows","step_cards","rail_steps","fact_columns","agenda","screenshot_callouts"],&["body_size"]),
    (&["comparison_panels"],&["panels","*","body_size"]),
    (&["interactive"],&["spec","initial_state","dimension"]),
    (&["swimlane"],&["steps","*","lane"]),
    (&["swimlane"],&["steps","*","column"]),
    (&["journey"],&["highlight"]),
    (&["code"],&["callouts","*","line"]),
    (&["diagram"],&["graph","edges","*","bend"]),
    (&["diagram"],&["graph","groups","*","padding"]),
    (&["diagram"],&["graph","groups","*","header_height"]),
    (&["diagram"],&["graph","groups","*","header_font_size"]),
    (&["diagram"],&["graph","edges","*","label_font_size"]),
    (&["diagram"],&["graph","edges","*","waypoints"]),
    (&["diagram"],&["graph","edges","*","source_offset"]),
    (&["diagram"],&["graph","edges","*","target_offset"]),
    (&["diagram"],&["graph","edges","*","label_placement","position"]),
    (&["diagram"],&["graph","edges","*","label_placement","offset"]),
    (&["diagram"],&["graph","edges","*","badge","position"]),
    (&["diagram"],&["graph","edges","*","badge","size"]),
    (&["diagram"],&["graph","edges","*","badge","number"]),
];

/// Paths below `/data` whose values need a `numbers` declaration although their key is a place or an index on other parts (`x`, `start`), or
/// although they are text: the days of a schedule, of milestones and of a checklist, and the positions that a quadrant shows. A text counts
/// only where it is a day (`2027-05-15`) or a month (`2027-05`); `Q3` or `Week 3` is wording.
pub const BOUND_PATHS:&[(&[&str],&[&str])]=&[
    (&["schedule"],&["today"]),
    (&["schedule"],&["tasks","*","start"]),
    (&["schedule"],&["tasks","*","end"]),
    (&["schedule"],&["milestones","*","date"]),
    (&["milestones"],&["events","*","date"]),
    (&["checklist"],&["items","*","due"]),
    (&["quadrant"],&["items","*","x"]),
    (&["quadrant"],&["items","*","y"]),
];

fn excluded_numeric_guidance()->String {
    let keys=EXCLUDED_NUMERIC_KEYS.join(", ");
    let list=|paths:&[(&[&str],&[&str])]|paths.iter().map(|(kinds,segments)|format!("{} /data/{}",kinds.join("|"),segments.join("/"))).collect::<Vec<_>>().join("; ");
    let (paths,bound)=(list(EXCLUDED_NUMERIC_PATHS),list(BOUND_PATHS));
    format!("Numeric declaration exclusions: geometry and index keys ({keys}) and part layout/placement paths ({paths}; diagram badge/number is a display step number on an edge badge, not a general exemption for quantitative numbers). Declare these like numbers, dates with their text as the value: {bound}.")
}

/// Whether `path` below `/data` is one of `list` for parts of `kind` (`*` matches an array index).
fn listed_path(list:&[(&[&str],&[&str])],kind:&str,path:&str)->bool {
    let Some(rest)=path.strip_prefix("/data/") else {return false;};
    let segments:Vec<&str>=rest.split('/').collect();
    list.iter().any(|(kinds,pattern)|kinds.contains(&kind) && segments.len()==pattern.len()
        && segments.iter().zip(*pattern).all(|(actual,expected)|if *expected=="*" {actual.parse::<usize>().is_ok()} else {actual==expected}))
}

fn is_excluded_numeric_path(kind:&str,path:&str,key:&str)->bool {
    if EXCLUDED_NUMERIC_KEYS.contains(&key) {return true;}
    listed_path(EXCLUDED_NUMERIC_PATHS,kind,&format!("{path}/{}",key.replace('~',"~0").replace('/',"~1")))
}

fn numeric_paths(value:&Value, path:&str, kind:&str, output:&mut Vec<(String,Value)>) {
    match value {
        Value::Number(_) => output.push((path.into(),value.clone())),
        Value::Array(values) => for (index,item) in values.iter().enumerate() {numeric_paths(item,&format!("{path}/{index}"),kind,output);},
        Value::Object(values) => for (key,item) in values {
            let child=format!("{path}/{}",key.replace('~',"~0").replace('/',"~1"));
            if listed_path(BOUND_PATHS,kind,&child) {
                if item.is_number() || item.as_str().is_some_and(crate::parts::is_date) {output.push((child,item.clone()));}
            } else if !is_excluded_numeric_path(kind,path,key) {
                numeric_paths(item,&child,kind,output);
            }
        },
        _ => (),
    }
}

fn checks(input:&GuidedInput)->Vec<String> {
    let mut issues=Vec::new();
    if input.version!=1 || !PROFILES.iter().any(|entry|entry.0==input.profile_id) {issues.push("Unknown profile or input version".into());}
    if !["en","ja"].contains(&input.language.as_str()) {issues.push("language must be en or ja".into());}
    required(&input.title,120,"title",&mut issues);required(&input.audience,240,"audience",&mut issues);
    required(&input.purpose,600,"purpose",&mut issues);required(&input.governing_message,600,"governing_message",&mut issues);
    let slide_limit=input.authoring.as_ref().and_then(|settings|settings.slide_limit).unwrap_or(DEFAULT_SLIDE_LIMIT);
    if !(DEFAULT_SLIDE_LIMIT..=MAX_SLIDE_LIMIT).contains(&slide_limit) {issues.push(format!("authoring.slide_limit must be {DEFAULT_SLIDE_LIMIT}..{MAX_SLIDE_LIMIT}"));return issues;}
    if !(1..=slide_limit).contains(&input.slides.len()) || input.evidence.len()>64 || input.issues.len()>6 {issues.push(format!("Guided input exceeds slide/evidence/decision limits: 1..{slide_limit} slides, at most 64 evidence entries and 6 decision issues"));return issues;}
    let sentence_headlines=input.authoring.as_ref().and_then(|settings|settings.headline_style).unwrap_or_default()==HeadlineStyle::Sentence;
    if let Some(color)=&input.brand_color {if color.len()!=6 || !color.bytes().all(|byte|byte.is_ascii_hexdigit()) {issues.push("brand_color must be a six-digit RGB value".into());}}
    if let Some(authoring)=&input.authoring {
        for (name,value,min,max) in [("body_font_min",authoring.body_font_min,12.0,40.0),("headline_font_size",authoring.headline_font_size,28.0,64.0)] {
            if value.is_some_and(|value|!value.is_finite() || !(min..=max).contains(&value)) {issues.push(format!("authoring.{name} must be finite and in {min}..{max}"));}
        }
        if let Some(family)=&authoring.font_family {
            required(family,100,"authoring.font_family",&mut issues);
            if family.chars().any(char::is_control) {issues.push("authoring.font_family cannot contain control characters".into());}
        }
    }
    let mut evidence=BTreeMap::new();
    for entry in &input.evidence {
        required(&entry.id,40,"evidence id",&mut issues);required(&entry.reference,600,"evidence reference",&mut issues);required(&entry.statement,1200,"evidence statement",&mut issues);
        if let Some(label)=&entry.label {
            required(label,60,"evidence label",&mut issues);
            if label.contains(['\n','\r']) {issues.push("evidence label must be one line".into());}
        }
        if evidence.insert(entry.id.as_str(),entry).is_some() {issues.push("Duplicate evidence id".into());}
    }
    let mut slide_ids=BTreeSet::new();
    for slide in &input.slides {if slide.id=="governing" || !slide_ids.insert(slide.id.as_str()) {issues.push("Duplicate or reserved slide id".into());}}
    let mut decision_ids=BTreeSet::new();
    for issue in &input.issues {
        for (name,value,maximum) in [("issue id",&issue.id,32),("decision question",&issue.question,100),("requested decision",&issue.requested_decision,120),("criterion",&issue.criterion,120),("owner",&issue.owner,48),("due",&issue.due,48)] {required(value,maximum,name,&mut issues);}
        if !decision_ids.insert(&issue.id) {issues.push("Duplicate decision issue id".into());}
        if issue.evidence_ids.is_empty() || issue.evidence_ids.len()>8 || issue.evidence_ids.iter().any(|id|!evidence.contains_key(id.as_str())) {issues.push(format!("{}: unknown or missing decision evidence",issue.id));}
        if issue.analysis_slide_ids.is_empty() || issue.analysis_slide_ids.len()>12 || issue.analysis_slide_ids.iter().any(|id|!input.slides.iter().any(|slide|&slide.id==id && slide.pattern_id=="native-part" && slide.part.is_some())) {issues.push(format!("{}: unknown or missing analysis slide; summary and closing pages are not analysis evidence",issue.id));}
    }
    if input.profile_id=="consulting-decision" && input.slides.len()>1 {
        if !(3..=6).contains(&input.issues.len()) {issues.push("Multi-page decision decks require 3-6 decision issues".into());}
        if input.slides.first().is_none_or(|slide|slide.pattern_id!="C02") || input.slides.last().is_none_or(|slide|slide.pattern_id!="C03") {issues.push("Decision decks must open with C02 and close with C03".into());}
    }
    let mut prior=BTreeSet::from(["governing"]);
    for (index,slide) in input.slides.iter().enumerate() {
        if let Some(notes)=&slide.speaker_notes {if valid_text(notes,4000).is_err() {issues.push(format!("{}: speaker_notes must contain at most 4000 valid Unicode scalars",slide.id));}}
        for (name,value,maximum) in [("slide id",&slide.id,80),("section",&slide.section,80),("headline",&slide.headline,240),("question",&slide.question,240),("parent_message",&slide.parent_message,80),("transition",&slide.transition,80),("parallel_basis",&slide.parallel_basis,80)] {required(value,maximum,name,&mut issues);}
        if !prior.contains(slide.parent_message.as_str()) {issues.push(format!("{}: parent must be governing or an earlier slide",slide.id));}prior.insert(&slide.id);
        if !["causal","conditional","contrast","causal-focus","evaluation","proposal","explanation","comparison","outcome"].contains(&slide.sentence_form.as_str()) {issues.push(format!("{}: unknown sentence form",slide.id));}
        if sentence_headlines && input.profile_id=="consulting-decision" && index>=2 && input.slides[index-1].sentence_form==slide.sentence_form && input.slides[index-2].sentence_form==slide.sentence_form {issues.push(format!("{}: vary sentence forms across adjacent pages",slide.id));}
        if slide.headline.contains(['\u{2014}','\u{2015}']) || ["本ページ","この1枚","this slide"].iter().any(|word|slide.headline.to_lowercase().contains(word)) {issues.push(format!("{}: headline contains a forbidden dash or self-reference",slide.id));}
        if input.profile_id=="consulting-decision" {
            let mut count=0;let mut in_number=false;
            for character in slide.headline.chars() {if character.is_ascii_digit() || ('\u{ff10}'..='\u{ff19}').contains(&character) {if !in_number {count+=1;}in_number=true;} else if !['.',','].contains(&character) {in_number=false;}}
            if count>2 {issues.push(format!("{}: the headline contains more than two numeric claims",slide.id));}
        }
        if sentence_headlines && input.language=="ja" && input.profile_id=="consulting-decision" {
            let length=slide.headline.chars().filter(|character|!character.is_whitespace()).count();
            if !(30..=56).contains(&length) {issues.push(format!("{}: Japanese decision headline must contain 30-56 characters",slide.id));}
        }
        let body=match (&slide.pattern_id[..],&slide.part) {
            ("native-part",Some(part))=>serde_json::to_value(part).unwrap_or(Value::Null),
            ("C02"|"C03",None) if input.profile_id=="consulting-decision" && (3..=6).contains(&input.issues.len())=>json!({"issues":input.issues}),
            _=>{issues.push(format!("{}: pattern requires manual composition, is unsupported, or has the wrong body",slide.id));Value::Null},
        };
        if slide.support.is_empty() || slide.support.len()>8 {issues.push(format!("{}: every headline clause needs body and evidence support",slide.id));}
        let joined=slide.support.iter().map(|support|support.clause.as_str()).collect::<String>();
        let normalized=|value:&str|value.chars().filter(|character|!character.is_whitespace()).collect::<String>();
        if normalized(&joined)!=normalized(&slide.headline) {issues.push(format!("{}: ordered support clauses must reconstruct the whole headline",slide.id));}
        for support in &slide.support {
            let root=if slide.pattern_id=="native-part" {"/data"} else {"/issues"};
            if support.clause.is_empty() || support.body_paths.is_empty() || support.body_paths.len()>16 || support.body_paths.iter().any(|path|path.len()>512 || (path!=root && !path.starts_with(&format!("{root}/"))) || body.pointer(path).is_none_or(|value|value.is_null() || value.as_str().is_some_and(|text|text.trim().is_empty()) || value.as_array().is_some_and(Vec::is_empty) || value.as_object().is_some_and(serde_json::Map::is_empty))) {issues.push(format!("{}: clause refers to missing body evidence; use populated data, not titles",slide.id));}
            if support.evidence_ids.is_empty() || support.evidence_ids.len()>16 || support.evidence_ids.iter().any(|id|!evidence.contains_key(id.as_str())) {issues.push(format!("{}: clause refers to missing evidence id",slide.id));}
        }
        let mut numbers=Vec::new();if let Some(data)=body.get("data") {numeric_paths(data,"/data",data["kind"].as_str().unwrap_or(""),&mut numbers);}
        if slide.numbers.len()>256 {issues.push(format!("{}: too many number declarations",slide.id));}
        let mut declared=BTreeSet::new();
        for number in &slide.numbers {
            if !declared.insert(&number.path) || number.path.len()>512 || !body.pointer(&number.path).is_some_and(|value|crate::canonical::equal(value,&number.value)) {issues.push(format!("{}: numeric evidence path/value mismatch",slide.id));}
            if evidence.get(number.evidence_id.as_str()).is_none_or(|entry|entry.kind==EvidenceKind::Unknown && number.value!=json!("xx")) {issues.push(format!("{}: numeric evidence is missing or unknown",slide.id));}
        }
        for (path,value) in numbers {if !slide.numbers.iter().any(|entry|entry.path==path && crate::canonical::equal(&entry.value,&value)) {issues.push(format!("{}: {} at {path} has no source or assumption",slide.id,if value.is_string() {"date"} else {"number"}));}}
        if input.profile_id=="consulting-decision" && slide.part.as_ref().is_some_and(|part|part.preset.starts_with("pie-chart/")) {issues.push(format!("{}: use a comparison chart; majority-only pie exceptions require manual review",slide.id));}
    }
    issues
}

fn text(id:&str,value:&str,bounds:[f64;4],size:f64,color:&str,bold:bool)->Element {
    let [x,y,width,height]=bounds;
    Element::Text{visual:None,id:id.into(),x,y,width,height,text:value.into(),font_size:size,color:color.into(),bold,format:TextFormat{font_family:Some("@minor".into()),alignment:TextAlign::Left,..TextFormat::default()}}
}

pub(crate) fn is_guided_slide(deck: &Deck, slide: &crate::model::Slide) -> bool {
    slide.layout_id.as_deref() == Some(LAYOUT_ID)
        && deck.design.as_ref().is_some_and(|design| design.layouts.iter().any(|layout| layout.id == LAYOUT_ID && layout.master_id == MASTER_ID))
}

pub(crate) fn headline(slide: &crate::model::Slide) -> Option<&Element> {
    slide.elements.iter().find(|element| matches!(element, Element::Text { id, .. } if id == "headline"))
}

/// The title of a slide with this headline on one line. `title` is the one it has, which knows where a line break took the place of a space.
pub(crate) fn expected_slide_title(headline: &Element, title: &str) -> String {
    crate::line_ends::joined(headline, title).replace('\r', " ").trim().chars().take(120).collect()
}

pub(crate) fn sync_slide_titles(before: &Deck, after: &mut Deck) {
    let guided_design = after.design.as_ref().is_some_and(|design| design.layouts.iter().any(|layout| layout.id == LAYOUT_ID && layout.master_id == MASTER_ID));
    if !guided_design { return; }
    for slide in &mut after.slides {
        if slide.layout_id.as_deref() != Some(LAYOUT_ID) { continue; }
        let Some(previous) = before.slides.iter().find(|candidate| candidate.id == slide.id) else { continue; };
        // Respect explicit rename/title edits in the same transaction.
        if slide.title != previous.title { continue; }
        let said = |element: &Element| match element { Element::Text { text, .. } => text.clone(), _ => String::new() };
        let (Some(was), Some(now)) = (headline(previous), headline(slide)) else { continue; };
        if said(was) != said(now) { slide.title = expected_slide_title(now, ""); }
    }
}

/// What `element` is when it is still the source line or page number that guided creation drew on `slide`, at the size it fixes for them.
/// The guided input cannot resize these two (docs/authoring/README.md keeps citations and page numbers out of the body floor), so
/// preflight reports their size as information rather than as something to repair.
///
/// The identity is the layout the slide still uses, which guided creation defines and the PPTX preserves, and the generated ID of a
/// top-level text box. Nothing else is read: not the array position, the text or the frame. Same-named text on a slide of another
/// layout, text inside a group, and an element whose size was changed afterwards (even for one run only) are ordinary text. Editing
/// what the text says keeps the exemption, because the size is what the preset fixes.
pub(crate) fn fixed_annotation(deck:&Deck,slide:&crate::model::Slide,element:&Element)->Option<&'static str> {
    let Element::Text{id,font_size,format,..}=element else {return None;};
    let role=match id.as_str() {SOURCE_ID=>"source line",PAGE_ID=>"page number",_=>return None};
    let unchanged=|size:f64|(size-ANNOTATION_SIZE).abs()<0.01;
    (slide.layout_id.as_deref()==Some(LAYOUT_ID)
        && deck.design.as_ref().is_some_and(|design|design.layouts.iter().any(|layout|layout.id==LAYOUT_ID&&layout.master_id==MASTER_ID))
        && unchanged(*font_size)
        && format.paragraphs.iter().flat_map(|paragraph|&paragraph.runs).all(|run|run.style.font_size.is_none_or(unchanged))
    ).then_some(role)
}

fn decision_table(rows:&[Vec<String>],top:f64,height:f64,closing:bool)->Element {
    let widths=if closing {[180.0,360.0,180.0,432.0]} else {[180.0,300.0,530.0,142.0]};
    let mut drawing=crate::parts::Drawing::new("decision-cell");
    let row_height=(height-44.0)/(rows.len()-1) as f64;
    for (row_index,row) in rows.iter().enumerate() {
        let row_top=if row_index==0 {0.0} else {44.0+(row_index-1) as f64*row_height};
        let current_height=if row_index==0 {44.0} else {row_height};
        drawing.rect([0.0,row_top,1152.0,current_height],if row_index%2==0 {"@lt2"} else {"@lt1"});
        drawing.rect([0.0,row_top+current_height-1.0,1152.0,1.0],"D9DEE3");
        let mut left=0.0;
        for (column,value) in row.iter().enumerate() {
            drawing.text(value,[left+14.0,row_top+if row_index==0 {2.0} else {7.0},widths[column]-28.0,current_height-if row_index==0 {4.0} else {12.0}],if row_index==0 {16.0} else {18.0},if row_index==0 || column==0 {"@accent1"} else {"@dk1"},row_index==0 || column==0,TextAlign::Left);
            left+=widths[column];
        }
    }
    Element::Group{visual:None,id:"decision-table".into(),x:64.0,y:top,width:1152.0,height,view_width:1152.0,view_height:height,children:drawing.elements}
}

fn author_text(text: &str, format: &mut TextFormat, settings: &AuthoredText, floor: f64) {
    use crate::rich_text::{RichParagraph, RichRun, Spacing};
    if let Some(family)=&settings.font_family {format.font_family=Some(family.into());}
    if format.paragraphs.is_empty() {
        format.paragraphs=text.split('\n').map(|line|RichParagraph {runs:vec![RichRun {text:line.into(),..Default::default()}],..Default::default()}).collect();
    }
    let last=format.paragraphs.len().saturating_sub(1);
    for (index,paragraph) in format.paragraphs.iter_mut().enumerate() {
        // Lines at an exact distance are code (`list/code`): the grounds behind them were drawn for that distance, and the columns line up
        // only in their monospace font. No other text of a part is spaced in points.
        let code=matches!(paragraph.line_spacing,Some(Spacing::Points(_)));
        if !code {
            paragraph.line_spacing=Some(Spacing::Percent(settings.line_spacing));
            paragraph.space_after=Some(Spacing::Percent(if index==last {0} else {settings.paragraph_spacing}));
        }
        for run in &mut paragraph.runs {
            if let Some(size)=&mut run.style.font_size {*size=size.max(floor);}
            if let Some(family)=settings.font_family.as_ref().filter(|_|!code) {run.style.font_family=Some(family.into());}
        }
    }
}

fn author_body(element: &mut Element, settings: &AuthoredText, scale: f64, available_height: f64, fixed: &BTreeSet<String>) {
    let floor=settings.body_floor/scale;
    match element {
        Element::Text {id,text,font_size,format,..}|Element::Shape {id,text,font_size,format,..} => {
            let floor=if fixed.contains(id) {0.0} else {floor};
            *font_size=font_size.max(floor);
            author_text(text,format,settings,floor);
        }
        Element::Table {rows,font_size,format,..} => {
            *font_size=font_size.max(floor);
            for (row,values) in rows.iter().enumerate() {for (column,text) in values.iter().enumerate() {
                let mut style=format.cell_style(row,column);
                let run=style.text_style.get_or_insert_with(Default::default);
                run.font_size=Some(run.font_size.unwrap_or(*font_size).max(floor));
                if let Some(family)=&settings.font_family {run.font_family=Some(family.into());}
                author_text(text,style.text_format.get_or_insert_with(Default::default),settings,floor);
                if let Some(cell)=format.cells.iter_mut().find(|cell|cell.row==row && cell.column==column) {cell.style=style;}
                else {format.cells.push(crate::table_format::CellFormat {row,column,style});}
            }}
        }
        // The axis, legend and data labels of a chart are text of the slide too, as far as the look of the chart sizes them.
        Element::Chart {options,..} => if let Some(style)=options.style.as_mut() {style.text_size=style.text_size.max(floor).min(40.0);},
        Element::Group {width,height,view_width,view_height,children,..} => {
            let child_scale=scale*(*width / *view_width).min(*height / *view_height);
            let limits:Vec<_>=children.iter().map(|child| {
                let (_,left,top,width,height)=child.bounds();
                children.iter().filter(|peer|matches!(peer,Element::Text{..}|Element::Shape{..}|Element::Table{..}|Element::Chart{..}|Element::Group{..}))
                    .map(Element::bounds).filter(|(_,peer_left,peer_top,peer_width,_)|*peer_top>=top+height && *peer_left<left+width && peer_left+peer_width>left)
                    .map(|(_,_,peer_top,_,_)|peer_top-top).fold(*view_height-top,f64::min)
            }).collect();
            for (child,limit) in children.iter_mut().zip(limits) {author_body(child,settings,child_scale,limit,fixed);}
        }
        _ => (),
    }
    if let Element::Text {text,font_size,height,format,..}=element {if !text.is_empty() {
        let size=format.paragraphs.iter().flat_map(|paragraph|&paragraph.runs).filter_map(|run|run.style.font_size).fold(*font_size,f64::max);
        *height=height.max(crate::rich_text::line_height(size,Some(crate::rich_text::Spacing::Percent(settings.line_spacing)),0.0).min(available_height));
    }}
}

/// The fit scales the sizes written on runs with the text they belong to (issue 143), so the 12px floor covers them too: a run that was at
/// least 12px before the fit does not end below it. A run that the part drew smaller than that keeps its scaled size.
fn minimum_text(element:&mut Element,fixed:&BTreeSet<String>,small_diagram_annotations:bool,fit:f64) {
    if let Element::Text{id,format,..}|Element::Shape{id,format,..}=element {
        if !small_diagram_annotations || !fixed.contains(id) {
            for size in format.paragraphs.iter_mut().flat_map(|paragraph|&mut paragraph.runs).filter_map(|run|run.style.font_size.as_mut()) {if *size<12.0 && *size/fit>=12.0-1e-9 {*size=12.0;}}
        }
    }
    match element {Element::Text{id,font_size,..}|Element::Shape{id,font_size,..}|Element::Table{id,font_size,..}=>if !small_diagram_annotations || !fixed.contains(id) {*font_size=font_size.max(12.0);},Element::Chart{options,..}=>if let Some(style)=options.style.as_mut() {style.text_size=style.text_size.max(12.0);},Element::Group{children,..}=>for child in children {minimum_text(child,fixed,small_diagram_annotations,fit);},_=>()}
}

/// The texts of a part with an indent or tabs, by their IDs: the size of each frame and its paragraphs.
type Indented=BTreeMap<String,(f64,Vec<crate::rich_text::RichParagraph>)>;

fn indented(element:&Element)->Indented {
    crate::model::element_list(std::slice::from_ref(element)).into_iter().filter_map(|element|match element {
        Element::Text{id,font_size,format,..}|Element::Shape{id,font_size,format,..}
            if format.paragraphs.iter().any(|paragraph|paragraph.margin_left.is_some() || paragraph.indent.is_some() || !paragraph.tabs.is_empty())=>Some((id.clone(),(*font_size,format.paragraphs.clone()))),
        _=>None,
    }).collect()
}

/// Gives the texts of a part the indents that belong to their finished size. `drawn` has them as they were before the fit scaled them by `fit`
/// (`rich_text::indent_factor`). A preset with boxes of its own measures its texts the same way (`parts::fit`).
fn settle_indents(element:&mut Element,drawn:&Indented,fit:f64) {
    fn size(paragraph:&crate::rich_text::RichParagraph,frame:f64)->f64 {paragraph.runs.first().and_then(|run|run.style.font_size).unwrap_or(frame)}
    match element {
        Element::Group{children,..}=>for child in children {settle_indents(child,drawn,fit);},
        Element::Text{id,font_size,format,..}|Element::Shape{id,font_size,format,..}=>{
            let Some((frame,paragraphs))=drawn.get(id.as_str()) else {return;};
            for (paragraph,before) in format.paragraphs.iter_mut().zip(paragraphs) {
                let factor=crate::rich_text::indent_factor(size(before,*frame),size(paragraph,*font_size),fit);
                (paragraph.margin_left,paragraph.indent)=(before.margin_left,before.indent);
                paragraph.tabs.clone_from(&before.tabs);
                crate::rich_text::scale_indents(paragraph,factor);
            }
        }
        _=>{}
    }
}

/// Fits a part that was drawn on its own canvas to `width` x `height` and finishes its text as `finish` says; the caller places it. Guided
/// creation and `update_part` share this, so that a changed part reads like the one that it replaces (issues 148 and 155).
pub(crate) fn finish_part(element:&mut Element,element_id:&str,spec:&PartSpec,finish:&TextFinish,width:f64,height:f64,theme:&crate::design::Theme)->Result<()> {
    use crate::parts::PartData;
    let fixed=crate::parts::fixed_annotation_ids(element_id,spec,element)?;
    // The factor by which the fit scales the text of the part: the smaller of the two axes.
    let mut fit=1.0;
    if let Element::Group{width:frame_width,height:frame_height,view_width,view_height,..}=element {
        *frame_width=width;*frame_height=height;
        fit=(width/ *view_width).min(height/ *view_height);
    }
    let drawn=indented(element);
    let kept=crate::parts::state::resize_canvas(element,width,height);
    crate::parts::settle_fitted(element_id,spec,element,&kept,theme)?;
    minimum_text(element,&fixed,matches!(spec.data,PartData::Diagram{..}),fit);
    match finish {
        TextFinish::Preset=>{}
        TextFinish::EventTalk=>{
            // Boxes that are laid out for this size (`finish_hint`) have it in every text.
            let least=if crate::parts::sizes_itself(spec) {0.0} else {40.0};
            let mut encoded=serde_json::to_value(&*element)?;
            if let Some(children)=encoded["children"].as_array_mut() {for child in children {if child["type"]=="text" && child["y"].as_f64().is_some_and(|value|value>70.0) && child["height"].as_f64().is_some_and(|value|value>=least) {child["font_size"]=json!(child["font_size"].as_f64().unwrap_or(22.0).max(22.0));}}}
            *element=serde_json::from_value(encoded)?;
        }
        TextFinish::Authored(settings)=>author_body(element,settings,1.0,height,&fixed),
    }
    settle_indents(element,&drawn,fit);
    // Fitting the part scaled the padding of its cards with it, below the 8px that preflight asks of a card (a row of before-after/shift,
    // issue 144, like a diagram node, issue 98). Every kind of part gets the floor back, after the text has the size it ends up with, and
    // only where that text still fits.
    crate::graphs::restore_part_padding(element,matches!(spec.data,PartData::Diagram{..}|PartData::Swimlane{..}|PartData::Architecture{..}),theme)?;
    crate::parts::end_lines(element,spec,theme)
}

/// How the text of a part ends up that is drawn at its layout (1152x512 without one), fitted to `width` x `height` and then finished, so that
/// a part which sizes a frame from its text can size it for that text (see `parts::with_text_hint`). `None` where text keeps the sizes of
/// the preset. Boxes that choose the size of their text always want to know.
pub(crate) fn finish_hint(finish:&TextFinish,spec:&PartSpec,width:f64,height:f64)->Option<crate::parts::TextHint> {
    let (floor,line_spacing,paragraph_spacing)=match finish {
        TextFinish::Authored(settings)=>(settings.body_floor,crate::rich_text::Spacing::Percent(settings.line_spacing),settings.paragraph_spacing),
        _ if !crate::parts::sizes_itself(spec)=>return None,
        TextFinish::EventTalk=>(22.0,crate::rich_text::OPEN,0),
        TextFinish::Preset=>(12.0,crate::rich_text::OPEN,0),
    };
    let (view_width,view_height)=spec.layout.as_ref().map_or((1152.0,512.0),|layout|(layout.width,layout.height));
    Some(crate::parts::TextHint{floor,line_spacing,paragraph_spacing:paragraph_spacing as f64/100000.0,horizontal:width/view_width,vertical:height/view_height})
}

fn measurement_cells(element: &mut Element) -> Result<()> {
    match element {
        Element::Group {children,..} => for child in children {measurement_cells(child)?;},
        Element::Table {id,x,y,width,height,rows,font_size,format} => {
            let widths=crate::table_format::tracks(format.column_widths.as_ref(),rows[0].len(),*width)?;
            let heights=crate::table_format::tracks(format.row_heights.as_ref(),rows.len(),*height)?;
            let mut children=Vec::new();
            for (row,values) in rows.iter().enumerate() {for (column,value) in values.iter().enumerate() {
                let merged=format.merge_at(row,column);
                if merged.is_some_and(|region|region.row!=row || region.column!=column) {continue;}
                let style=format.cell_style(row,column);
                let padding=style.padding.unwrap_or(crate::table_format::CellPadding {left:6.0,right:6.0,top:6.0,bottom:6.0});
                let row_span=merged.map_or(1,|region|region.row_span);let col_span=merged.map_or(1,|region|region.col_span);
                // A cell without room between its padding gets the smallest frame, in which any text is reported as too long.
                let cell_width=(widths[column..column+col_span].iter().sum::<f64>()-padding.left-padding.right).max(1.0);
                let cell_height=(heights[row..row+row_span].iter().sum::<f64>()-padding.top-padding.bottom).max(1.0);
                let run=style.text_style.unwrap_or_default();
                let mut text_format=style.text_format.unwrap_or_default();
                if let Some(family)=run.font_family {text_format.font_family=Some(family);}
                if let Some(italic)=run.italic {text_format.italic=italic;}
                if let Some(underline)=run.underline {text_format.underline=underline;}
                children.push(Element::Text {
                    id:format!("{id}[{},{}]",row+1,column+1),x:widths[..column].iter().sum::<f64>()+padding.left,
                    y:heights[..row].iter().sum::<f64>()+padding.top,width:cell_width,height:cell_height,
                    text:value.clone(),font_size:run.font_size.unwrap_or(*font_size),color:run.color.unwrap_or_else(||"@dk1".into()),
                    bold:run.bold.unwrap_or(row==0),format:text_format,visual:None,
                });
            }}
            *element=Element::Group {id:id.clone(),x:*x,y:*y,width:*width,height:*height,view_width:*width,view_height:*height,children,visual:None};
        }
        _ => (),
    }
    Ok(())
}

fn slide_notes(input:&GuidedInput,slide:&GuidedSlide,citations:&[&Evidence])->Result<String> {
    let mode=input.authoring.as_ref().and_then(|settings|settings.ledger_notes).unwrap_or_default();
    let notes=match mode {
        LedgerNotes::Full=>{
            let mut ledger=slide.clone();ledger.speaker_notes=None;
            let mut notes=format!("Profile: {}\nAudience: {}\nPurpose: {}\nGoverning message: {}\nLedger: {}\nEvidence: {}\nSemantic truth and Office parity require human review.",input.profile_id,input.audience,input.purpose,input.governing_message,serde_json::to_string(&ledger)?,serde_json::to_string(&citations)?);
            if let Some(speaker_notes)=&slide.speaker_notes {notes.push_str("\nSpeaker notes:\n");notes.push_str(speaker_notes);}
            notes
        }
        LedgerNotes::Summary=>{
            let (heading,question,claim,evidence,caution)=if input.language=="ja" {("作成根拠の要約","問い","主張","根拠","内容の正しさと PowerPoint での表示は、人が確認してください。")} else {("Authoring summary","Question","Claim","Evidence","Semantic truth and Office parity require human review.")};
            let references=citations.iter().map(|entry|format!("[{}] {} ({})",entry.id,entry.reference,match entry.kind {EvidenceKind::Source=>"source",EvidenceKind::Assumption=>"assumption",EvidenceKind::Unknown=>"unknown"})).collect::<Vec<_>>().join("\n");
            let summary=format!("{heading}\n{question}: {}\n{claim}: {}\n{evidence}:\n{references}\n{caution}",slide.question,slide.headline);
            match slide.speaker_notes.as_deref().filter(|notes|!notes.is_empty()) {Some(notes)=>format!("{notes}\n\n---\n{summary}"),None=>summary}
        }
        LedgerNotes::None=>slide.speaker_notes.clone().unwrap_or_default(),
    };
    valid_text(&notes,8000).map_err(|_|Error::Limit(match mode {
        LedgerNotes::Full=>format!("{}: combined ledger, evidence and speaker notes exceed 8000 valid Unicode scalars",slide.id),
        _=>format!("{}: speaker text, authoring summary and separators exceed 8000 valid Unicode scalars; speaker_notes allows at most 4000",slide.id),
    }))?;
    Ok(notes)
}

/// The form of the description that the core writes for the groups and charts of a slide (`visual_descriptions`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DescriptionForm {
    /// English headings (`Labels:`, `Connections:`) and `->` between the ends of a connection.
    English,
    /// Japanese text, for a deck whose language is Japanese: 「ラベル：…。つながり：1. 利用者からアプリへ：開く。」
    Japanese,
}

impl DescriptionForm {
    /// Every form that the core writes, for recognising a description as its own.
    pub(crate) const ALL: [Self; 2] = [Self::Japanese, Self::English];

    /// The form for a language tag: Japanese for `ja` and its regional tags (`ja-JP`), English for every other language.
    pub(crate) fn of_language(language: &str) -> Self {
        if language.split(['-', '_']).next().is_some_and(|primary| primary.eq_ignore_ascii_case("ja")) { Self::Japanese } else { Self::English }
    }

    /// The form for a slide of a deck in this language. Where nothing says that, the words on the slide tell it.
    fn of_slide(slide: &Slide, language: Option<&str>) -> Self {
        let written = || crate::model::element_list(&slide.elements).into_iter().map(crate::report_names::words).fold(slide.title.clone(), |written, words| written + &words);
        Self::of_language(language.unwrap_or_else(|| crate::composition_pattern::language(&written())))
    }
}

fn bounded_description(value: &str, limit: usize, form: DescriptionForm) -> String {
    let value=value.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.chars().count()<=limit {value} else {
        let suffix=if form==DescriptionForm::Japanese {"…［説明を途中で切りました。元のデータを確認してください］"} else {"... [description truncated; inspect the supplied data]"};
        format!("{}{}",value.chars().take(limit-suffix.chars().count()).collect::<String>(),suffix)
    }
}

/// Japanese sentences, each closed with its full stop; a sentence that already ends with one does not get a second, and an empty one is
/// left out.
fn japanese_sentences(sentences: &[String]) -> String {
    sentences.iter().map(|sentence| sentence.trim().trim_end_matches('。')).filter(|sentence| !sentence.is_empty()).map(|sentence| format!("{sentence}。")).collect()
}

/// What the description of a diagram says about its edges, one item for each edge that has something to say (issue 138). A node or an
/// edge without a label is not written: an unlabeled edge has no `()`, an unlabeled node leaves its end out, and an edge between two
/// unlabeled nodes is its label alone. An edge that would leave only the name of one node (the vertical line under a participant of a
/// sequence drawn with unlabeled helper nodes), or nothing, is no item: the node's label is already among the labels. Where somebody has written
/// another label into the drawing `root`, that is the one that counts, as among the labels.
fn connection_items(root: &Element, graph: &crate::graphs::GraphSpec, form: DescriptionForm) -> Vec<String> {
    let (prefix, drawn) = (crate::graphs::name_prefix(root.bounds().0), crate::model::element_list(std::slice::from_ref(root)));
    let shown = |role: &str, id: &str, label: &str, detail: &str| -> String {
        let (name, bare) = (format!("{prefix}-{role}-{id}"), |text: &str| text.split_whitespace().collect::<String>());
        let Some(Element::Text { text, .. } | Element::Shape { text, .. }) = drawn.iter().copied().find(|element| element.bounds().0 == name) else { return label.to_owned(); };
        if bare(text) == bare(label) + &bare(detail) { return label.to_owned(); }
        // The detail of a node stands below its label.
        let lines = text.lines().count().saturating_sub(detail.lines().count()).max(1);
        text.lines().take(lines).collect::<Vec<_>>().join(" ")
    };
    graph.edges.iter().filter_map(|edge| {
        let label = |id: &str| graph.nodes.iter().find(|node| node.id == id).map_or(id.to_owned(), |node| shown("n", id, &node.label, node.detail.as_deref().unwrap_or_default()));
        let (source, target, text) = (label(&edge.source), label(&edge.target), shown("et", &edge.id, &edge.label, ""));
        let japanese = form == DescriptionForm::Japanese;
        match (source.trim(), target.trim(), text.trim()) {
            ("", "", "") | (_, "", "") | ("", _, "") => None,
            (source, target, "") => Some(if japanese { format!("{source}から{target}へ") } else { format!("{source} -> {target}") }),
            ("", "", text) => Some(text.to_owned()),
            (source, "", text) => Some(if japanese { format!("{source}から：{text}") } else { format!("from {source} ({text})") }),
            ("", target, text) => Some(if japanese { format!("{target}へ：{text}") } else { format!("to {target} ({text})") }),
            (source, target, text) => Some(if japanese { format!("{source}から{target}へ：{text}") } else { format!("{source} -> {target} ({text})") }),
        }
    }).collect()
}

/// What the description of a sequence says (issue 139): its participants from left to right, then its messages in the order they are
/// sent, each with its sender, its receiver and its label. A reply is marked, also where a participant replies to itself, and a message of a participant to
/// itself names that participant once.
fn sequence_items(participants: &[crate::parts::SequenceParticipant], messages: &[crate::parts::SequenceMessage], form: DescriptionForm) -> (Vec<String>, Vec<String>) {
    let japanese = form == DescriptionForm::Japanese;
    let name = |id: &str| participants.iter().find(|participant| participant.id == id).map_or_else(|| id.to_owned(), |participant| participant.label.trim().to_owned());
    let items = messages.iter().map(|message| {
        let (from, to, text) = (name(&message.from), name(&message.to), message.label.trim());
        match (japanese, message.from == message.to, message.reply) {
            (true, true, false) => format!("{from}の内部処理：{text}"),
            (true, true, true) => format!("{from}の内部処理（応答）：{text}"),
            (true, false, false) => format!("{from}から{to}へ：{text}"),
            (true, false, true) => format!("{from}から{to}へ（応答）：{text}"),
            (false, true, false) => format!("{from} -> itself ({text})"),
            (false, true, true) => format!("{from} -> itself, reply ({text})"),
            (false, false, false) => format!("{from} -> {to} ({text})"),
            (false, false, true) => format!("{from} -> {to}, reply ({text})"),
        }
    }).collect();
    (participants.iter().map(|participant| participant.label.trim().to_owned()).collect(), items)
}

/// What a part says beyond the texts it draws, for the descriptions of its groups and charts.
#[derive(Default)]
struct DescribedData<'a> {
    /// The rows of a matrix, each with what its columns hold; they replace the list of labels.
    matrix: Option<Vec<String>>,
    /// The axis titles of a chart part.
    axes: Option<(&'a str, &'a str)>,
    /// The items of `connection_items`.
    connections: Vec<String>,
    /// The participants and the messages of a sequence (`sequence_items`); they replace the list of labels.
    sequence: Option<(Vec<String>, Vec<String>)>,
    /// The sentences of a preset that describes itself (`parts::described`); they replace the list of labels.
    sentences: Vec<String>,
}

/// The descriptions of the groups and charts among `elements` and below them, by element ID, in `form`. `context` opens each description;
/// `title` and `subtitle` are the texts that it already holds, so they are not repeated among the labels.
fn visual_descriptions(elements: &[Element], form: DescriptionForm, title: &str, subtitle: &str, context: &str, data: &DescribedData<'_>) -> BTreeMap<String, ElementAccessibility> {
    let japanese = form == DescriptionForm::Japanese;
    let series_values = |categories: &[String], series: &[crate::model::ChartSeries]| -> Vec<String> {
        series.iter().map(|series| format!("{}{}{}", series.name, if japanese { "：" } else { ": " }, categories.iter().zip(&series.values)
            .map(|(category, value)| format!("{category} = {value}")).collect::<Vec<_>>().join(if japanese { "、" } else { "; " }))).collect()
    };
    let mut descriptions = BTreeMap::new();
    for element in crate::model::element_list(elements) {
        let description = match element {
            Element::Group { children, .. } => {
                let labels = crate::model::element_list(children).into_iter().filter_map(|element| match element {
                    Element::Text { text, .. } | Element::Shape { text, .. } if !text.is_empty() && text != title && text != subtitle => Some(text.as_str()),
                    Element::Picture { alt, .. } if !alt.is_empty() => Some(alt.as_str()),
                    _ => None,
                }).collect::<Vec<_>>();
                if japanese {
                    let mut sentences = vec![context.to_owned()];
                    match (&data.matrix, &data.sequence) {
                        _ if !data.sentences.is_empty() => sentences.extend(data.sentences.iter().cloned()),
                        (_, Some((participants, messages))) => {
                            sentences.push(format!("参加者：{}", participants.join("、")));
                            sentences.extend(messages.iter().enumerate().map(|(index, item)| format!("{}{}. {item}", if index == 0 { "メッセージ：" } else { "" }, index + 1)));
                        }
                        (Some(rows), None) => sentences.extend(rows.iter().enumerate().map(|(index, row)| format!("{}{row}", if index == 0 { "行と列：" } else { "" }))),
                        (None, None) => if !labels.is_empty() { sentences.push(format!("ラベル：{}", labels.join("、"))); },
                    }
                    sentences.extend(data.connections.iter().enumerate().map(|(index, item)| format!("{}{}. {item}", if index == 0 { "つながり：" } else { "" }, index + 1)));
                    japanese_sentences(&sentences)
                } else {
                    let mut description = match (&data.matrix, &data.sequence) {
                        _ if !data.sentences.is_empty() => format!("{context}. {}", data.sentences.join(". ")),
                        (_, Some((participants, messages))) => format!("{context}. Participants: {}. Messages: {}", participants.join("; "), messages.iter().enumerate().map(|(index, item)| format!("{}. {item}", index + 1)).collect::<Vec<_>>().join("; ")),
                        (Some(rows), None) => format!("{context}. Rows and columns: {}", rows.join(". ")),
                        (None, None) => format!("{context}. Labels: {}", labels.join("; ")),
                    };
                    if !data.connections.is_empty() { description.push_str(&format!(". Connections: {}", data.connections.join("; "))); }
                    description
                }
            }
            Element::Chart { categories, series, .. } => {
                let values = series_values(categories, series);
                if japanese {
                    let mut sentences = vec![context.to_owned()];
                    let axes = data.axes.iter().flat_map(|(x, y)| [*x, *y]).filter(|axis| !axis.trim().is_empty()).collect::<Vec<_>>();
                    if !axes.is_empty() { sentences.push(format!("軸：{}", axes.join("、"))); }
                    sentences.extend(values);
                    japanese_sentences(&sentences)
                } else {
                    format!("{context}. {}{}", data.axes.map_or(String::new(), |(x, y)| format!("Axes: {x}; {y}. ")), values.join(". "))
                }
            }
            _ => continue,
        };
        descriptions.insert(element.bounds().0.to_owned(), ElementAccessibility {
            title: Some(bounded_description(title, 500, form)),
            description: Some(bounded_description(&description, 4000, form)),
            decorative: None,
            generated: true,
        });
    }
    descriptions
}

/// The descriptions that the core writes for the root group of a part and the groups and charts in it, from the part's definition and
/// what it drew, in `form`: the title and subtitle, then the labels (for a matrix, its rows with their columns), a chart's axes and
/// values, and a diagram's connections. Guided creation writes them in the form of the deck's language, `update_part` writes them
/// again (`rebuilt_description_form`), and opening a presentation recognises them in every form (`DescriptionForm::ALL`). A part without a title
/// is described by `heading`, the title of its slide.
pub(crate) fn part_visual_descriptions(root: &Element, spec: &PartSpec, heading: &str, form: DescriptionForm) -> BTreeMap<String, ElementAccessibility> {
    let japanese = form == DescriptionForm::Japanese;
    let title = if spec.title.trim().is_empty() { heading } else { spec.title.as_str() };
    let context = if spec.subtitle.trim().is_empty() { title.to_owned() } else if japanese { format!("{title}（{}）", spec.subtitle) } else { format!("{title}; {}", spec.subtitle) };
    let relation = |label: &str, cells: Vec<String>| format!("{label}{}{}", if japanese { "：" } else { ": " }, cells.join(if japanese { "、" } else { "; " }));
    let matrix = match &spec.data {
        crate::parts::PartData::Raci { roles, tasks, .. } => Some(tasks.iter().map(|task| relation(&task.label, roles.iter().zip(&task.assignments).map(|(role, value)| format!("{role} = {value}")).collect())).collect()),
        crate::parts::PartData::Matrix { rows, columns, cells, .. } => Some(rows.iter().zip(cells).map(|(row, cells)| relation(row, columns.iter().zip(cells).map(|(column, value)| format!("{column} = {value}")).collect())).collect()),
        crate::parts::PartData::Heatmap { columns, rows, unit, .. } => Some(rows.iter().map(|row| relation(&row.label, columns.iter().zip(&row.values).map(|(column, value)| format!("{column} = {value}{unit}")).collect())).collect()),
        crate::parts::PartData::HarveyMatrix { columns, rows, .. } => Some(rows.iter().map(|row| relation(&row.label, columns.iter().zip(&row.levels).map(|(column, value)| format!("{column} = {value}/4")).collect())).collect()),
        _ => None,
    };
    let axes = if let crate::parts::PartData::Chart { x_axis, y_axis, .. } = &spec.data { Some((x_axis.as_str(), y_axis.as_str())) } else { None };
    let connections = if let crate::parts::PartData::Diagram { graph } = &spec.data { connection_items(root, graph, form) } else { Vec::new() };
    let sequence = if let crate::parts::PartData::Sequence { participants, messages } = &spec.data { Some(sequence_items(participants, messages, form)) } else { None };
    visual_descriptions(std::slice::from_ref(root), form, title, &spec.subtitle, &context, &DescribedData { matrix, axes, connections, sequence, sentences: crate::parts::described(spec, japanese) })
}

/// The form in which `update_part` writes the generated descriptions of a part again. It is the language of the deck where the
/// document still has its creation record (`guided_record`, which a deck keeps unless `ledger_notes` is `full`). Otherwise nothing in
/// the document names the language, and the descriptions keep the language they are in: the form that gives, from the part as it was
/// (`previous`, `old`), exactly a description that is marked generated.
pub(crate) fn rebuilt_description_form(record_language: Option<&str>, review: &crate::review::SlideReview, previous: &Element, old: &PartSpec) -> DescriptionForm {
    if let Some(language) = record_language { return DescriptionForm::of_language(language); }
    let heading = review.accessibility.get(previous.bounds().0).and_then(|root| root.title.as_deref()).unwrap_or_default();
    DescriptionForm::ALL.into_iter().find(|form| part_visual_descriptions(previous, old, heading, *form).iter()
        .any(|(id, core)| review.accessibility.get(id).is_some_and(|existing| existing.generated && existing.description == core.description)))
        .unwrap_or(DescriptionForm::English)
}

/// The descriptions of what stands on a slide as one element: of a part by its definition, and of any other group or chart by the title of the slide and what it draws.
fn element_descriptions(element: &Element, slide: &str, parts: &[PartInstance], heading: &str, form: DescriptionForm) -> BTreeMap<String, ElementAccessibility> {
    match parts.iter().find(|part| part.slide_id == slide && part.element_id == element.bounds().0) {
        Some(part) => part_visual_descriptions(element, &part.spec, heading, form),
        None => visual_descriptions(std::slice::from_ref(element), form, heading, "", heading, &DescribedData::default()),
    }
}

fn slide_descriptions(slide: &Slide, parts: &[PartInstance], form: DescriptionForm) -> BTreeMap<String, ElementAccessibility> {
    slide.elements.iter().flat_map(|element| element_descriptions(element, &slide.id, parts, &slide.title, form)).collect()
}

/// Writes what somebody hears who does not see a slide that the core has made: the descriptions of its groups and charts, and which cells of its tables are headers. What is set
/// already stays. `language` is that of the deck, if the document says it.
pub(crate) fn describe(slide: &mut Slide, parts: &[PartInstance], language: Option<&str>) {
    let descriptions = slide_descriptions(slide, parts, DescriptionForm::of_slide(slide, language));
    let tables = crate::model::element_list(&slide.elements).into_iter().filter(|element| matches!(element, Element::Table { .. }));
    let headers: Vec<_> = tables.filter_map(|table| Some((table.bounds().0.to_owned(), crate::parts::state::headers_of(slide, parts, table.bounds().0)?))).collect();
    if descriptions.is_empty() && headers.is_empty() { return; }
    let review = slide.review.get_or_insert_with(Default::default);
    for (id, description) in descriptions { review.accessibility.entry(id).or_insert(description); }
    for (id, headers) in headers { review.table_headers.entry(id).or_insert(headers); }
}

/// Writes the descriptions of the core on a slide again, for what is on it by now. `language` as in `describe`.
pub(crate) fn describe_again(slide: &mut Slide, parts: &[PartInstance], language: Option<&str>) {
    let now = slide_descriptions(slide, parts, DescriptionForm::of_slide(slide, language));
    for (id, metadata) in slide.review.iter_mut().flat_map(|review| &mut review.accessibility).filter(|(_, metadata)| metadata.generated) {
        if let Some(description) = now.get(id) { metadata.clone_from(description); }
    }
}

/// Keeps the descriptions of the core true over an edit of `document` that has made `deck` and `parts`: one that told what was there tells what is there now, in its language.
pub(crate) fn follow_descriptions(document: &Document, deck: &mut Deck, parts: &[PartInstance]) {
    for slide in &mut deck.slides {
        if !slide.review.as_ref().is_some_and(|review| review.accessibility.values().any(|metadata| metadata.generated)) { continue; }
        let Some(before) = document.deck.slides.iter().find(|before| before.id == slide.id) else { continue; };
        // A drawing that is no part any more keeps what its definition said.
        let former: Vec<_> = document.parts.iter().filter(|part| part.slide_id == slide.id && parts.iter().any(|next| next.slide_id == slide.id && next.element_id == part.element_id)).cloned().collect();
        for form in DescriptionForm::ALL {
            let was = slide_descriptions(before, &former, form);
            let told: Vec<String> = slide.review.iter().flat_map(|review| &review.accessibility).filter(|(id, metadata)| metadata.generated && was.get(*id) == Some(*metadata)).map(|(id, _)| id.clone()).collect();
            if told.is_empty() { continue; }
            let now = slide_descriptions(slide, parts, form);
            for (id, metadata) in slide.review.iter_mut().flat_map(|review| &mut review.accessibility).filter(|(id, _)| told.contains(id)) {
                if let Some(description) = now.get(id) { metadata.clone_from(description); }
            }
        }
    }
}

/// A PPTX does not store `generated`, so the descriptions of a reopened deck have lost it. Opening a presentation gives the mark back to each description of a group or a chart
/// that is exactly what the core writes. From then on, client writes decide the mark like any other (`review::settle_generated`): a description that a client writes, even back
/// to the core's text, is the user's, and `update_part` keeps it.
///
/// "What the core writes" is the Japanese and the English form, whatever the language of the deck, under the title that the description has itself.
pub(crate) fn restore_generated_accessibility(deck: &mut Deck, parts: &[PartInstance]) {
    for slide in &mut deck.slides {
        let Some(review) = slide.review.as_mut().filter(|review| !review.accessibility.is_empty()) else { continue; };
        for element in &slide.elements {
            let headings: BTreeSet<String> = crate::model::element_list(std::slice::from_ref(element)).into_iter().filter_map(|element| review.accessibility.get(element.bounds().0)?.title.clone()).collect();
            for (heading, form) in headings.iter().flat_map(|heading| DescriptionForm::ALL.map(|form| (heading, form))) {
                for (id, core) in element_descriptions(element, &slide.id, parts, heading, form) {
                    let Some(existing) = review.accessibility.get_mut(&id) else { continue; };
                    if existing.decorative.is_none() && existing.title == core.title && existing.description == core.description { existing.generated = true; }
                }
            }
        }
    }
}

/// The theme of a guided deck. What the input checks reject (a brand color that is not six hex digits, an unusable font family)
/// falls back to the default, so that the parts of an input that fails those checks can still be compiled on their own.
fn guided_design(input:&GuidedInput,authoring:Option<&ResolvedAuthoring<'_>>)->crate::design::Design {
    let primary=input.brand_color.as_deref().filter(|color|color.len()==6 && color.bytes().all(|byte|byte.is_ascii_hexdigit())).unwrap_or("1976D2");
    let tint=|weight:f64|->String {crate::design::rgb(primary,None).unwrap_or_default().map(f64::from).iter().map(|&channel|format!("{:02X}",(channel+(255.0-channel)*weight).round() as u8)).collect()};
    let mut design=crate::design::Design::default();
    design.theme.name=format!("Guided {}",input.profile_id);
    for (slot,value) in [("accent1",primary.to_owned()),("accent2",tint(0.28)),("accent3",tint(0.52)),("accent4",tint(0.75)),("accent5",primary.into()),("accent6","222222".into()),("dk1","222222".into()),("dk2","5F6F78".into()),("lt1","FFFFFF".into()),("lt2","EEF3F6".into())] {design.theme.colors.insert(slot.into(),value);}
    design.theme.fonts.major="Yu Gothic".into();design.theme.fonts.minor="Yu Gothic".into();design.theme.fonts.east_asian="Yu Gothic".into();
    if let Some(family)=authoring.and_then(|settings|settings.font_family).filter(|family|!family.trim().is_empty() && family.chars().count()<=100 && !family.chars().any(char::is_control)) {
        design.theme.fonts.major=family.into();design.theme.fonts.minor=family.into();
        design.theme.fonts.east_asian=family.into();design.theme.fonts.complex_script=family.into();
    }
    design
}

/// One problem found while compiling a slide of the input: which slide, and for a text that does not fit, where it is and what was
/// measured. `Review::issues` carries the same problems as sentences.
#[derive(Clone,Serialize)]
pub struct Diagnostic {
    /// `PART_TEXT_OVERFLOW`, `PART_MISSING_GLYPHS`, `PART_INVALID` (the part could not be created) or `SLIDE_INVALID`; from the layout
    /// check of the finished slide, `LAYOUT_TEXT_OVERFLOW` and `LAYOUT_MISSING_GLYPHS`. Among `warnings`, `SOURCE_LINE_SHORTENED`
    /// and `SMALL_TEXT`, and for a `diagram/custom` part the codes of `graphs::author_code`: `GRAPH_LABEL_OVERLAP`,
    /// `GRAPH_LABEL_BORDER_OVERLAP`, `GRAPH_EDGE_LABEL_WRAPPED`, `GRAPH_NODE_LABEL_SHRINK_LIMIT`, `GRAPH_NODE_LABEL_SHRUNK`,
    /// `GRAPH_NODE_DETAIL_SHRUNK` and `GRAPH_NODE_PADDING`.
    pub code: &'static str,
    /// The input's slide ID, never derived from an element ID.
    pub slide_id: String,
    #[serde(skip_serializing_if="Option::is_none")] pub preset: Option<String>,
    /// JSON Pointer into the slide's part (`/data/rows/0/from`), as in `support.body_paths`, when the preset names the text.
    #[serde(skip_serializing_if="Option::is_none")] pub path: Option<String>,
    /// The text the slide draws itself, as `section`, `headline`, `source` (the source line) or `page` (the page number), when that is the text.
    #[serde(skip_serializing_if="Option::is_none")] pub field: Option<&'static str>,
    /// For the source line, the evidence it cites: the references to shorten, or to give a `label`.
    #[serde(skip_serializing_if="Vec::is_empty")] pub evidence_ids: Vec<String>,
    pub message: String,
    #[serde(skip_serializing_if="Option::is_none")] pub measured_px: Option<u32>,
    #[serde(skip_serializing_if="Option::is_none")] pub available_px: Option<u32>,
}

impl Diagnostic {
    fn new(code:&'static str,slide_id:&str,message:String)->Self {
        Self{code,slide_id:slide_id.into(),preset:None,path:None,field:None,evidence_ids:Vec::new(),message,measured_px:None,available_px:None}
    }

    fn issue(&self)->String {
        match (&self.path,self.field) {
            (Some(path),_)=>format!("{} / {path}: {}",self.slide_id,self.message),
            (None,Some(field))=>format!("{} / {field}: {}",self.slide_id,self.message),
            (None,None)=>format!("{}: {}",self.slide_id,self.message),
        }
    }
}

enum SlideFailure {Part(crate::parts::PartFailure),Other(Error)}
impl From<Error> for SlideFailure {fn from(error:Error)->Self {Self::Other(error)}}
impl From<serde_json::Error> for SlideFailure {fn from(error:serde_json::Error)->Self {Self::Other(error.into())}}

fn diagnostics_of(slide:&GuidedSlide,failure:SlideFailure)->Vec<Diagnostic> {
    let preset=slide.part.as_ref().map(|part|part.preset.clone());
    let one=|code:&'static str,error:Error|vec![Diagnostic{preset:preset.clone(),..Diagnostic::new(code,&slide.id,match error {Error::Invalid(message)=>message,other=>other.to_string()})}];
    match failure {
        SlideFailure::Part(crate::parts::PartFailure::Overflow(overflows))=>overflows.into_iter().map(|overflow|Diagnostic{
            preset:preset.clone(),path:overflow.pointer,measured_px:overflow.measured,available_px:overflow.available,
            ..Diagnostic::new(if overflow.missing_glyphs {"PART_MISSING_GLYPHS"} else {"PART_TEXT_OVERFLOW"},&slide.id,overflow.message)
        }).collect(),
        SlideFailure::Part(crate::parts::PartFailure::Error(error))=>{
            // A diagram node or group outside the canvas is where the error says: find it by the message that the graph check gives for it.
            // So is a label of a chart that is not one line.
            let path=match (&slide.part,&error) {
                (Some(part),Error::Invalid(message))=>match &part.data {
                    crate::parts::PartData::Diagram{graph}=>crate::graphs::first_frame_violation(graph).filter(|(_,expected)|expected==message).map(|(pointer,_)|format!("/data/graph{pointer}")),
                    crate::parts::PartData::Chart{..}=>crate::parts::charts::label_break(part).filter(|(_,expected)|expected==message).map(|(pointer,_)|pointer),
                    _=>None,
                },
                _=>None,
            };
            let mut found=one("PART_INVALID",error);
            for diagnostic in &mut found {diagnostic.path=path.clone();}
            found
        }
        SlideFailure::Other(error)=>one("SLIDE_INVALID",error),
    }
}

/// Where the part of a slide goes: the margin, and the top and height of its frame. The part is made 1152x512 and then fitted to this.
fn body_frame(input:&GuidedInput,slide:&GuidedSlide,authoring:Option<&ResolvedAuthoring<'_>>)->(f64,f64,f64) {
    let double=if input.language=="ja" {slide.headline.chars().count()>36} else {slide.headline.chars().count()>80};
    let (mut top,mut height)=if double {(168.0,474.0)} else {(144.0,498.0)};
    let mut margin=64.0;
    if let Some(settings)=authoring {
        let headline=settings.two_lines(settings.headline_size)+8.0;
        top=(64.0+headline+settings.gap).max(144.0);height=642.0-top;margin=settings.margin;
    }
    (margin,top,height)
}

/// How guided creation finishes the text of the part of a slide, so that a part which sizes a frame from its text can size it for the text as
/// it ends up (see `parts::with_text_hint`); `None` where the text keeps the preset's sizes.
fn part_text_hint(input:&GuidedInput,slide:&GuidedSlide,authoring:Option<&ResolvedAuthoring<'_>>)->Option<crate::parts::TextHint> {
    let (margin,_,height)=body_frame(input,slide,authoring);
    finish_hint(&text_finish(input,authoring),slide.part.as_ref()?,1280.0-2.0*margin,height)
}

/// How the text of the parts of an input is finished.
fn text_finish(input:&GuidedInput,authoring:Option<&ResolvedAuthoring<'_>>)->TextFinish {
    match authoring {Some(settings)=>TextFinish::Authored(settings.body_text()),None if input.profile_id=="event-talk"=>TextFinish::EventTalk,None=>TextFinish::Preset}
}

/// The parts of an input that failed its other checks, compiled on their own: a slide's text that does not fit does not depend on them.
fn part_diagnostics(input:&GuidedInput)->Vec<Diagnostic> {
    if input.slides.is_empty() || input.slides.len()>MAX_SLIDE_LIMIT || !PROFILES.iter().any(|entry|entry.0==input.profile_id) {return Vec::new();}
    let authoring=input.authoring.as_ref().filter(|settings|settings.has_typography()).map(|settings|settings.resolve(&input.profile_id));
    let design=guided_design(input,authoring.as_ref());
    let look=crate::parts::PartLook::of(Some(&design),720.0);
    let mut diagnostics=Vec::new();
    for (index,slide) in input.slides.iter().enumerate() {
        let Some(spec)=&slide.part else {continue;};
        let created=crate::parts::with_look(look,||crate::parts::with_text_hint(part_text_hint(input,slide,authoring.as_ref()),||crate::parts::create_detailed(&format!("guided-part-{}",index+1),spec,&design.theme)));
        if let Err(failure)=created {diagnostics.extend(diagnostics_of(slide,SlideFailure::Part(failure)));}
    }
    diagnostics
}

const SOURCE_FRAME:[f64;4]=[64.0,658.0,1052.0,48.0];

/// The size and frame of the section label of a slide. A body floor of 18px or less, and an input without typography settings, keep the
/// label at 18px in its 28px frame. A higher floor (projection, or `authoring.body_font_min`) raises the label to the floor, so that a
/// preflight at the same floor does not report it on every slide while the guided input has no way to resize it (issue 142).
///
/// The label stays a label above the headline, so the floor raises it only up to a cap: three quarters of the headline size, rounded down
/// to a whole pixel, and never more than 34px, the largest size whose single line (`rich_text::open_line`, as the layout check measures it)
/// fits the 40px between a 16px top margin and 8px above the headline at y 64. A floor above the cap leaves the label at the cap. The
/// frame keeps its bottom edge 12px above the headline and grows upwards to the top margin, then down to 8px above the headline.
fn section_label(authoring:Option<&ResolvedAuthoring<'_>>)->(f64,[f64;4]) {
    let Some(settings)=authoring.filter(|settings|settings.body_floor>SECTION_SIZE) else {return (SECTION_SIZE,SECTION_FRAME);};
    let [x,y,width,height]=SECTION_FRAME;
    let size=settings.body_floor.min((settings.headline_size*0.75).floor()).min(34.0).max(SECTION_SIZE);
    let line=crate::rich_text::open_line(size).ceil().max(height);
    (size,[x,(y+height-line).max(16.0),width,line])
}

/// What compiling one slide of the input yields: its page and part, where the part's texts are in the input, and what the author may want to
/// change although the slide is compiled.
struct Built {page:crate::model::Slide,part:Option<PartInstance>,locations:crate::parts::TextLocations,warnings:Vec<Diagnostic>}

/// The text of a slide's source line. Each evidence the slide cites is `[ID] label`, or `[ID] reference` where it has no label. A line that does
/// not fit its frame at the fixed size falls back to the IDs alone, with a pointer to the notes, when the notes keep the references; the
/// slide is then compiled with a warning. Otherwise the line is kept as it is and the layout check reports it.
fn source_line(input:&GuidedInput,slide:&GuidedSlide,citations:&[&Evidence],theme:&crate::design::Theme)->Result<(String,Option<Diagnostic>)> {
    let full=citations.iter().map(|entry|format!("[{}] {}",entry.id,entry.label.as_deref().unwrap_or(&entry.reference))).collect::<Vec<_>>().join("; ");
    let fits=|value:&str|->Result<bool> {Ok(crate::layout::first_overflow(&[text(SOURCE_ID,value,SOURCE_FRAME,ANNOTATION_SIZE,"@dk2",false)],theme)?.is_none())};
    let notes_keep_references=input.authoring.as_ref().and_then(|settings|settings.ledger_notes).unwrap_or_default()!=LedgerNotes::None;
    if !notes_keep_references || fits(&full)? {return Ok((full,None));}
    let ids=citations.iter().map(|entry|format!("[{}]",entry.id)).collect::<Vec<_>>().join(" ");
    let short=format!("{ids} {}",if input.language=="ja" {"（詳細はノート）"} else {"(details in the notes)"});
    if !fits(&short)? {return Ok((full,None));}
    let cited:Vec<String>=citations.iter().map(|entry|entry.id.clone()).collect();
    let warning=Diagnostic{
        field:Some("source"),evidence_ids:cited.clone(),
        ..Diagnostic::new("SOURCE_LINE_SHORTENED",&slide.id,format!("the source line lists only the evidence IDs ({}) because their labels or references do not fit its {}x{}px frame at {}px; the notes keep the references. Give these evidence entries a short label to show them on the slide",cited.join(", "),SOURCE_FRAME[2],SOURCE_FRAME[3],ANNOTATION_SIZE))
    };
    Ok((short,Some(warning)))
}

/// What the text that the layout check measured under `element_id` says, in one line of at most 40 characters. A table that is measured whole
/// reports its cells as `{table}[row,column]`, counted from 1.
fn measured_text(deck:&Deck,slide_id:&str,element_id:&str)->String {
    let cell=element_id.strip_suffix(']').and_then(|rest|rest.rsplit_once('[')).and_then(|(table,at)|{
        let (row,column)=at.split_once(',')?;
        Some((table,row.parse::<usize>().ok()?.checked_sub(1)?,column.parse::<usize>().ok()?.checked_sub(1)?))
    });
    let elements=deck.slides.iter().find(|slide|slide.id==slide_id).map(|slide|crate::model::element_list(&slide.elements)).unwrap_or_default();
    let shown=elements.into_iter().find_map(|element|match element {
        Element::Text{id,text,..}|Element::Shape{id,text,..} if id==element_id=>Some(text.clone()),
        Element::Table{id,rows,..}=>cell.filter(|(table,..)|*table==id.as_str()).and_then(|(_,row,column)|rows.get(row)?.get(column).cloned()),
        _=>None,
    }).unwrap_or_default();
    let shown=shown.split_whitespace().collect::<Vec<_>>().join(" ");
    if shown.chars().count()>40 {format!("{}…",shown.chars().take(40).collect::<String>().trim_end())} else {shown}
}

/// The height that a text needs and the height of its frame, and how the messages about finished slides say it.
fn height_figures(measurement:&crate::layout::Measurement)->(u32,u32,String) {
    let (measured,available)=(measurement.measured_height.ceil() as u32,measurement.height.floor().max(0.0) as u32);
    (measured,available,if measured>available {format!("measured {measured}px > available {available}px, over by {}px",measured-available)} else {format!("measured {measured}px in {available}px frame")})
}

/// What a preset that knows how much the frame of a text holds says about it, and what changes it (a step of flow/swimlane, issue 140).
fn preset_advice(deck:&Deck,slide_id:&str,part:&PartSpec,location:Option<&crate::parts::TextLocation>,element_id:&str)->Option<String> {
    let page=deck.slides.iter().find(|page|page.id==slide_id)?;
    let element=crate::model::element_list(&page.elements).into_iter().find(|element|element.bounds().0==element_id)?;
    let fallback=crate::design::Theme::default();
    crate::parts::fit_advice(part,&location?.pointer,element,crate::design::slide_theme(page,deck.design.as_ref()).unwrap_or(&fallback)).ok().flatten()
}

/// The first text of a part finished by `update_part` that does not fit its frame, or has no glyphs, said as guided creation says it. The text
/// keeps the size that the deck was authored with, so it is not made smaller to fit.
pub(crate) fn finished_overflow(slide_id:&str,element:&Element,spec:&PartSpec,finish:&TextFinish,locations:&crate::parts::TextLocations,theme:&crate::design::Theme)->Result<Option<String>> {
    let mut element=element.clone();
    if matches!(finish,TextFinish::Authored(_)) {measurement_cells(&mut element)?;}
    let deck=crate::parts::measurement_deck(&element,theme);
    let report=crate::layout::measure_drawing(&deck)?;
    let Some(measurement)=report.measurements.iter().find(|measurement|measurement.overflow || measurement.missing_glyphs>0) else {return Ok(None);};
    let (page,element_id)=(deck.slides[0].id.as_str(),measurement.element_id.as_str());
    let location=locations.get(element_id);
    let subject=format!("{} text \"{}\"",spec.preset,measured_text(&deck,page,element_id));
    let message=if measurement.overflow {
        let (_,_,figures)=height_figures(measurement);
        let detail=match location {Some(location)=>format!("{}: {figures}",location.place),None=>figures};
        let advice=preset_advice(&deck,page,spec,location,element_id).unwrap_or_else(||"shorten the text or split the slide; an update keeps the text sizes that the deck was authored with".into());
        format!("{subject} does not fit on the finished slide ({detail}); {advice}")
    } else {format!("{subject} uses glyphs missing from the selected font; choose an installed font that covers it")};
    Ok(Some(match location {Some(location)=>format!("{slide_id} / {}: {message}",location.pointer),None=>format!("{slide_id}: {message}")}))
}

/// The texts that the layout check of the finished slides found not to fit their frames, or without glyphs, as diagnostics of the slides they
/// are on. `located` says where the texts of each slide's part are in the input, by slide ID.
fn layout_diagnostics(input:&GuidedInput,deck:&Deck,report:&crate::layout::LayoutReport,located:&BTreeMap<String,crate::parts::TextLocations>)->Vec<Diagnostic> {
    let mut found=Vec::new();
    for measurement in report.measurements.iter().filter(|measurement|measurement.overflow || measurement.missing_glyphs>0) {
        let Some(slide)=input.slides.iter().find(|slide|slide.id==measurement.slide_id) else {continue;};
        let element_id=measurement.element_id.as_str();
        let field=match element_id {"section"=>Some("section"),"headline"=>Some("headline"),SOURCE_ID=>Some("source"),PAGE_ID=>Some("page"),_=>None};
        let location=located.get(&slide.id).and_then(|locations|locations.get(element_id));
        let evidence_ids:Vec<String>=if field==Some("source") {input.evidence.iter().filter(|entry|slide.support.iter().any(|support|support.evidence_ids.contains(&entry.id))).map(|entry|entry.id.clone()).collect()} else {Vec::new()};
        let (measured,available,figures)=height_figures(measurement);
        let (subject,detail,advice):(String,String,std::borrow::Cow<'static,str>)=match field {
            Some("source")=>(format!("the source line (evidence {})",evidence_ids.join(", ")),figures,"give these evidence entries a short label, shorten their reference or cite fewer of them on this slide".into()),
            Some("section")=>("the section".into(),figures,"shorten the section".into()),
            Some("headline")=>("the headline".into(),figures,"shorten the headline".into()),
            Some(_)=>("the page number".into(),figures,"reduce the number of slides".into()),
            None=>{
                let text=measured_text(deck,&slide.id,element_id);
                let detail=match location {Some(location)=>format!("{}: {figures}",location.place),None=>figures};
                match &slide.part {
                    Some(part)=>{
                        // A preset that knows how much the frame of this text holds says so, and what changes it (a step of flow/swimlane,
                        // issue 140); the others get the general advice.
                        let own=preset_advice(deck,&slide.id,part,location,element_id);
                        (format!("{} text \"{text}\"",part.preset),detail,own.map_or("shorten the text, split the slide or, where authoring raises the text size, lower authoring.body_font_min".into(),Into::into))
                    }
                    None=>(format!("decision slide text \"{text}\""),detail,"shorten the issue texts, split the issues across slides or, where authoring raises the text size, lower authoring.body_font_min".into()),
                }
            }
        };
        // A text that does not fit and also lacks glyphs is two problems, as the layout check counts them.
        for glyphs in [false,true] {
            if !(if glyphs {measurement.missing_glyphs>0} else {measurement.overflow}) {continue;}
            let message=if glyphs {format!("{subject} uses glyphs missing from the selected font; choose an installed font that covers it")}
                else {format!("{subject} does not fit on the finished slide ({detail}); {advice}")};
            found.push(Diagnostic{
                preset:if field.is_none() {slide.part.as_ref().map(|part|part.preset.clone())} else {None},path:location.map(|location|location.pointer.clone()),field,evidence_ids:evidence_ids.clone(),
                measured_px:(!glyphs).then_some(measured),available_px:(!glyphs).then_some(available),
                ..Diagnostic::new(if glyphs {"LAYOUT_MISSING_GLYPHS"} else {"LAYOUT_TEXT_OVERFLOW"},&slide.id,message)
            });
        }
    }
    found
}

fn build(input:&GuidedInput,id:&str,diagnostics:&mut Vec<Diagnostic>,warnings:&mut Vec<Diagnostic>)->Result<Option<Document>> {
    let authoring=input.authoring.as_ref().filter(|settings|settings.has_typography()).map(|settings|settings.resolve(&input.profile_id));
    let design=guided_design(input,authoring.as_ref());
    let design_value=json!({"theme":design.theme,"masters":[{"id":MASTER_ID,"name":"Evidence-led briefing","background":"@lt1","elements":[]}],"layouts":[{"id":LAYOUT_ID,"name":"Claim and evidence","master_id":MASTER_ID,"background":null,"elements":[]}]});
    let mut slides=Vec::new();let mut parts=Vec::new();
    // Where the texts of each slide's part are in the input, by slide ID, for the layout check of the finished slides.
    let mut located=BTreeMap::new();
    // The parts as the document keeps them: their entries have IDs, which the record of the input leaves out as its author did.
    let mut specs:Vec<Option<PartSpec>>=input.slides.iter().map(|slide|slide.part.clone()).collect();
    crate::ids::fill_parts(input.slides.iter().map(|slide|&slide.id),specs.iter_mut().flatten().map(|spec|&mut spec.data))?;
    // One slide's page and part. A slide that cannot be built is reported with its own ID and the others are still compiled.
    let build_slide=|index:usize,slide:&GuidedSlide|->std::result::Result<Built,SlideFailure> {
        let mut part=None;
        let mut decorative=Vec::new();
        let mut locations=crate::parts::TextLocations::new();
        let mut notices=Vec::new();
        let double=if input.language=="ja" {slide.headline.chars().count()>36} else {slide.headline.chars().count()>80};
        let (_,body_top,body_height)=body_frame(input,slide,authoring.as_ref());
        let citations:Vec<_>=input.evidence.iter().filter(|entry|slide.support.iter().any(|support|support.evidence_ids.contains(&entry.id))).collect();
        let (citation,shortened)=source_line(input,slide,&citations,&design.theme)?;
        notices.extend(shortened);
        let (section_size,section_frame)=section_label(authoring.as_ref());
        let mut elements=vec![text("section",&slide.section,section_frame,section_size,"@accent1",true),text("headline",&slide.headline,[64.0,64.0,1152.0,if double {86.0} else {52.0}],if double {29.0} else {32.0},"@dk1",true),text(SOURCE_ID,&citation,SOURCE_FRAME,ANNOTATION_SIZE,"@dk2",false),text(PAGE_ID,&format!("{} / {}",index+1,input.slides.len()),[1132.0,676.0,84.0,26.0],ANNOTATION_SIZE,"@dk2",false)];
        crate::fields::pagination(&mut elements[3],&slide.id,index+1,input.slides.len());
        if let Some(settings)=&authoring {
            if let Element::Text {x,width,height,font_size,format,..}=&mut elements[1] {
                *x=settings.margin;*width=1280.0-2.0*settings.margin;*font_size=settings.headline_size;
                *height=settings.two_lines(settings.headline_size)+8.0;
                if let Some(family)=settings.font_family {format.font_family=Some(family.into());}
            }
        }
        crate::line_ends::pause(&mut elements[1],&design.theme)?;
        if let Some(spec)=&specs[index] {
            let element_id=format!("guided-part-{}",index+1);
            let look=crate::parts::PartLook::of(Some(&design),720.0);
            let (created,declared)=crate::parts::with_look(look,||crate::graphs::with_decorative_pictures(||crate::parts::with_text_hint(part_text_hint(input,slide,authoring.as_ref()),||crate::parts::create_located(&element_id,spec,&design.theme))));
            decorative=declared;
            let (mut element,named)=created.map_err(SlideFailure::Part)?;
            locations=named;
            let margin=authoring.as_ref().map_or(64.0,|settings|settings.margin);
            let finish=text_finish(input,authoring.as_ref());
            crate::parts::with_look(look,||finish_part(&mut element,&element_id,spec,&finish,1280.0-2.0*margin,body_height,&design.theme))?;
            if let Element::Group{x,y,..}=&mut element {*x=margin;*y=body_top;}
            // Edge labels and badges keep the size the diagram draws them, so the body floor does not raise them: say which fall below it.
            if let Some(settings)=&authoring {
                for annotation in crate::parts::managed_annotations(&element_id,spec)? {
                    let Some((message,advice))=crate::graphs::drawn_size(&element,&annotation.element_id).and_then(|size|annotation.small_text(&element_id,size,settings.body_floor)) else {continue;};
                    notices.push(Diagnostic{preset:Some(spec.preset.clone()),path:Some(format!("/data/graph{}",annotation.pointer)),..Diagnostic::new("SMALL_TEXT",&slide.id,format!("{message}. {}",advice[0]))});
                }
            }
            // What the diagram itself finds about the slide as it ends up: an edge label over a node or a border, a label that the search
            // had to break, a card without its padding. An edit of the diagram returns these as its diagnostics; here nothing else would
            // say so before a preview (issue 141).
            if matches!(spec.data,crate::parts::PartData::Diagram{..}) {
                let (prefix,graph,_)=crate::parts::graph_render_context(&element_id,spec)?;
                for finding in crate::graphs::diagnostics(&element_id,&prefix,&graph,&element,&design.theme,&[],crate::graphs::text_scale(spec,&element)).findings {
                    let Some(code)=crate::graphs::author_code(&finding) else {continue;};
                    notices.push(Diagnostic{preset:Some(spec.preset.clone()),path:crate::graphs::author_pointer(&graph,&finding).map(|pointer|format!("/data/graph{pointer}")),..Diagnostic::new(code,&slide.id,crate::graphs::author_message(&element_id,&finding))});
                }
            }
            part=Some(PartInstance{slide_id:slide.id.clone(),element_id,spec:spec.clone(),render_sha256:crate::parts::state::render_hash(&element)?,native_sha256:None,stale:false,text_finish:Some(finish),text_up_to:None,look:look.recorded(spec),scaled:None});
            elements.push(element);
        } else {
            let closing=slide.pattern_id=="C03";
            let headers=if input.language=="ja" {if closing {vec!["論点","決定事項・責任者","日程","判断基準"]} else {vec!["論点","求める決定","根拠","参照ページ"]}} else if closing {vec!["Issue","Decision / owner","Timing","Criterion"]} else {vec!["Issue","Requested decision","Evidence","Analysis pages"]};
            let mut rows=vec![headers.into_iter().map(String::from).collect()];
            for issue in &input.issues {rows.push(if closing {vec![format!("{}: {}",issue.id,issue.question),format!("{}\n{}",issue.requested_decision,issue.owner),issue.due.clone(),issue.criterion.clone()]} else {vec![format!("{}: {}",issue.id,issue.question),issue.requested_decision.clone(),issue.evidence_ids.iter().filter_map(|id|input.evidence.iter().find(|entry|&entry.id==id)).map(|entry|entry.statement.clone()).collect::<Vec<_>>().join("\n"),issue.analysis_slide_ids.iter().filter_map(|id|input.slides.iter().position(|slide|&slide.id==id)).map(|index|(index+1).to_string()).collect::<Vec<_>>().join(", ")]});}
            let gap=authoring.as_ref().map_or(12.0,|settings|settings.gap);
            let margin=authoring.as_ref().map_or(64.0,|settings|settings.margin);
            let body_width=1280.0-2.0*margin;
            let panel_height=authoring.as_ref().map_or(44.0,|settings|(settings.two_lines(settings.body_floor.max(14.0))+8.0).max(44.0));
            let title_height=authoring.as_ref().map_or(28.0,|settings|(settings.line(settings.body_floor.max(20.0))+4.0).max(28.0));
            let panel_top=if authoring.is_some() {642.0-panel_height} else {body_top+434.0};
            let schedule_top=if authoring.is_some() {panel_top-gap-title_height} else {body_top+400.0};
            let table_top=body_top+gap;
            let table_height=if authoring.is_some() {if closing {schedule_top-gap-table_top} else {642.0-table_top}} else if closing {382.0} else {452.0};
            if table_height<=44.0 {return Err(Error::Invalid("guided decision body has insufficient space; reduce density or headline size".into()).into());}
            let mut table=decision_table(&rows,table_top,table_height,closing);
            if let Some(settings)=&authoring {
                if let Element::Group{x,width,..}=&mut table {*x=settings.margin;*width=body_width;}
                crate::parts::state::resize_canvas(&mut table,body_width,table_height);
            }
            elements.push(table);
            if closing {
                elements.push(text("schedule-title",if input.language=="ja" {"直近の実行日程"} else {"Immediate execution schedule"},[margin,schedule_top,body_width,title_height],20.0,"@dk1",true));
                let slot=body_width/input.issues.len() as f64;
                for (offset,issue) in input.issues.iter().enumerate() {elements.push(Element::Rect{visual:None,id:format!("schedule-panel-{offset}"),x:margin+offset as f64*slot,y:panel_top,width:slot-12.0,height:panel_height,fill:"@lt2".into()});elements.push(text(&format!("schedule-{offset}"),&format!("{} / {}\n{}",issue.id,issue.due,issue.owner),[margin+10.0+offset as f64*slot,panel_top+4.0,slot-32.0,panel_height-8.0],14.0,"@dk1",false));}
            }
        }
        if slide.part.is_none() {if let Some(settings)=&authoring {
            for element in &mut elements[4..] {let bounds=element.bounds();author_body(element,&settings.body_text(),1.0,bounds.4,&BTreeSet::new());}
        }}
        let notes=slide_notes(input,slide,&citations)?;
        let mut page=serde_json::from_value(json!({"id":slide.id,"title":slide.headline,"background":"@lt1","layout_id":LAYOUT_ID,"inherit_background":true,"elements":elements,"notes":notes}))?;
        describe(&mut page,part.as_slice(),Some(&input.language));
        crate::parts::state::declare_decoration(&mut page.review,&decorative);
        Ok(Built{page,part,locations,warnings:notices})
    };
    for (index,slide) in input.slides.iter().enumerate() {
        match build_slide(index,slide) {
            Ok(built)=>{slides.push(built.page);parts.extend(built.part);located.insert(slide.id.clone(),built.locations);warnings.extend(built.warnings);}
            Err(failure)=>diagnostics.extend(diagnostics_of(slide,failure)),
        }
    }
    if slides.is_empty() {return Ok(None);}
    let deck:Deck=serde_json::from_value(json!({"version":1,"title":input.title,"width":1280,"height":720,"design":design_value,"slides":slides}))?;
    // With typography settings, tables are measured as the text boxes of their cells, under the names that the report gives to cells.
    let measured_deck=if authoring.is_some() {
        crate::model::validate_deck(&deck)?;
        let mut measurement=deck.clone();
        for slide in &mut measurement.slides {
            slide.review=None;
            for element in &mut slide.elements {measurement_cells(element)?;}
        }
        std::borrow::Cow::Owned(measurement)
    } else {std::borrow::Cow::Borrowed(&deck)};
    let measured=crate::layout::measure_layout(&measured_deck)?;
    diagnostics.extend(layout_diagnostics(input,&measured_deck,&measured,&located));
    // One list in the order of the slides, whether a problem was found in a part or on a finished slide (a slide has only one kind).
    diagnostics.sort_by_key(|diagnostic|input.slides.iter().position(|slide|slide.id==diagnostic.slide_id).unwrap_or(usize::MAX));
    if !diagnostics.is_empty() {return Ok(None);}
    // The new document is edited as its seal left it: it is not verified in between.
    let document=crate::document::create_sealed(id.into(),deck,Vec::new(),Vec::new(),None)?;
    let mut operations=Vec::new();
    if !parts.is_empty() {operations.push(json!({"op":"add","path":"/parts","value":parts}));}
    if input.authoring.as_ref().and_then(|settings|settings.ledger_notes).unwrap_or_default()!=LedgerNotes::Full {
        let mut snapshot=input.clone();
        for slide in &mut snapshot.slides {slide.speaker_notes=None;}
        let record=GuidedRecord{version:1,input:snapshot};
        validate_record(&record)?;
        operations.push(json!({"op":"add","path":"/guided_record","value":record}));
    }
    if operations.is_empty() {return Ok(Some(document.into_document()));}
    let document=crate::document::transact_verified(document.verified(),crate::document::Transaction{expected_revision:document.verified().revision,expected_hash:document.verified().hash.clone(),operations:serde_json::from_value(json!(operations))?})?.document;
    if document.guided_record.is_some() {
        crate::provenance::attach(crate::pptx::export_pptx(&document.deck)?,&document,&mut Vec::new()).map_err(|error|match error {
            Error::Limit(message)=>Error::Limit(format!("guided creation record and native metadata exceed provenance XML limits after XML escaping ({message}); shorten ledger/evidence text or use ledger_notes full")),
            error=>error,
        })?;
    }
    Ok(Some(document))
}

/// Problems beyond this many are counted, not listed, so a response stays bounded and says that it was cut: the problems by a sentence among
/// `issues`, the warnings by `Review::warnings_omitted`.
const MAX_DIAGNOSTICS:usize=200;

fn is_zero(count:&usize)->bool {*count==0}

fn evaluate(input:&GuidedInput,id:&str)->(Option<Document>,Review) {
    let _phase=crate::timing::span(crate::timing::Phase::Build);
    let mut issues=checks(input);
    let mut diagnostics=Vec::new();
    let mut warnings=Vec::new();
    // What stopped the build after the slides were compiled, such as a layout that does not fit.
    let mut failure=None;
    let mut document=None;
    if issues.is_empty() {
        match build(input,id,&mut diagnostics,&mut warnings) {Ok(built)=>document=built,Err(error)=>failure=Some(error.to_string())}
    } else {
        diagnostics=part_diagnostics(input);
    }
    let omitted=diagnostics.len().saturating_sub(MAX_DIAGNOSTICS);
    let warnings_omitted=warnings.len().saturating_sub(MAX_DIAGNOSTICS);
    diagnostics.truncate(MAX_DIAGNOSTICS);
    warnings.truncate(MAX_DIAGNOSTICS);
    issues.extend(diagnostics.iter().map(Diagnostic::issue));
    if omitted>0 {issues.push(format!("{omitted} more problems in the slides are not listed; fix the listed ones and validate again"));}
    issues.extend(failure);
    let expression=(!input.slides.is_empty()).then(||crate::composition_mix::mix(&input.slides.iter().map(|slide|crate::composition_mix::SlideParts{id:slide.id.clone(),presets:slide.part.iter().map(|part|part.preset.clone()).collect()}).collect::<Vec<_>>(),0));
    let review=Review{ready:document.is_some(),issues,diagnostics,warnings,warnings_omitted,review_required:vec!["Verify source authenticity, assumptions and headline entailment; declared references are not proof.".into(),"Review material quantities embedded in prose, arithmetic, qualitative scores, and logical completeness.".into(),"Inspect actual Office rendering, chart scales, figure conventions, shape-label collisions and orphan lines.".into(),"Native parts are primitives, not implementations of every consulting compound pattern.".into(),"Review the part mix in expression: where the content relates, bounds or hands off named things, a relationship diagram (diagram/custom, flow/swimlane or correlation/c4-container) shows it and a list with icons does not. This is information, not a quota, and an explicit no-diagram request wins.".into()],expression,semantic_truth_verified:false,office_visual_parity:false};
    (document,review)
}

pub fn validate(input:&GuidedInput)->Review {evaluate(input,"guided-validation").1}

pub fn create(id:&str,input:&GuidedInput)->Result<Value> {
    valid_text(id,80)?;if id.is_empty() {return Err(Error::Invalid("document id is empty".into()));}
    let (document,review)=evaluate(input,id);
    let document=document.ok_or_else(||Error::Invalid(format!("guided input is not ready: {}",review.issues.join("; "))))?;
    Ok(json!({"document":document,"validation":review,"profile_id":input.profile_id,"model_inference":false}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guided_authoring_nested_rich_and_table_floors_survive_group_scaling() {
        let rich=json!({"type":"text","id":"rich","x":0,"y":0,"width":1500,"height":150,"text":"First\nSecond","font_size":12,"color":"@dk1","bold":false,"format":{"paragraphs":[{"runs":[{"text":"First","style":{"font_size":10,"font_family":"Old","italic":true}}]},{"runs":[{"text":"Second","style":{"bold":true}}]}]}});
        let table=json!({"type":"table","id":"table","x":0,"y":200,"width":1500,"height":500,"rows":[["Cell"]],"font_size":12,"format":{"cells":[{"row":0,"column":0,"style":{"fill":"@accent1","text_style":{"font_size":8,"font_family":"Old"},"text_format":{"paragraphs":[{"runs":[{"text":"Cell","style":{"font_size":9,"font_family":"Old","underline":true}}]}]}}}]}});
        let inner=json!({"type":"group","id":"inner","x":0,"y":0,"width":800,"height":400,"view_width":1600,"view_height":800,"children":[rich,table]});
        let mut element:Element=serde_json::from_value(json!({"type":"group","id":"outer","x":0,"y":0,"width":800,"height":400,"view_width":1600,"view_height":800,"children":[inner]})).unwrap();
        let settings:Authoring=serde_json::from_value(json!({"body_font_min":24,"font_family":"Arial","spacing":"relaxed"})).unwrap();
        author_body(&mut element,&settings.resolve("status-report").body_text(),1.0,400.0,&BTreeSet::new());
        let encoded=serde_json::to_value(&element).unwrap();
        let rich=&encoded["children"][0]["children"][0];
        assert_eq!(rich["font_size"],96.0);
        assert_eq!(rich["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"],96.0);
        assert_eq!(rich["format"]["paragraphs"][0]["runs"][0]["style"]["font_family"],"Arial");
        assert_eq!(rich["format"]["paragraphs"][0]["runs"][0]["style"]["italic"],true);
        assert_eq!(rich["text"],"First\nSecond");
        assert_eq!(rich["format"]["paragraphs"][0]["space_after"]["value"],20000);
        assert_eq!(rich["format"]["paragraphs"][1]["space_after"]["value"],0);
        let table=&encoded["children"][0]["children"][1];
        assert_eq!(table["font_size"],96.0);
        let style=&table["format"]["cells"][0]["style"];
        assert_eq!(style["text_style"]["font_size"],96.0);
        assert_eq!(style["text_format"]["paragraphs"][0]["runs"][0]["style"]["font_size"],96.0);
        assert_eq!(style["text_format"]["paragraphs"][0]["runs"][0]["style"]["font_family"],"Arial");
        assert_eq!(style["text_format"]["paragraphs"][0]["runs"][0]["style"]["underline"],true);
        assert_eq!(style["fill"],"@accent1");
        assert_eq!(table["rows"],json!([["Cell"]]));
    }

    #[test]
    fn measured_text_reads_a_cell_of_a_whole_table_by_its_row_and_column() {
        let deck:Deck=serde_json::from_value(json!({"version":1,"title":"t","width":1152,"height":648,"slides":[{"id":"s1","title":"S","background":"@bg1","notes":"","elements":[
            {"type":"table","id":"t1","x":0,"y":0,"width":400,"height":200,"rows":[["Head","Other"],["Body   with\nbreaks","Last"]],"font_size":14},
            {"type":"text","id":"long","x":0,"y":300,"width":400,"height":40,"text":"abcdefghij abcdefghij abcdefghij abcdefghij abcdefghij","font_size":14,"color":"@dk1","bold":false}
        ]}]})).unwrap();
        assert_eq!(measured_text(&deck,"s1","t1[2,1]"),"Body with breaks");
        assert_eq!(measured_text(&deck,"s1","t1[1,2]"),"Other");
        for unknown in ["t1[3,1]","t1[0,1]","t1[1,3]","t1[1,x]","t1[1]","t1","other[1,1]"] {assert_eq!(measured_text(&deck,"s1",unknown),"","{unknown}");}
        assert_eq!(measured_text(&deck,"missing","t1[1,1]"),"");
        assert_eq!(measured_text(&deck,"s1","long"),"abcdefghij abcdefghij abcdefghij abcdefg…");
    }
}