use crate::{data_report::SourceBinding, model::{Deck, element_list, valid_text}, report::{Arrangement, ReportInput}, report_reviews::{made, successors, Successor}, report_update::{self, Edit, SlideChanges}, sources::{SourceDocument, validate_source}, Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use json_patch::Patch;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const MAX_REVISION: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(default, skip_serializing)]
    pub capacity_profile: crate::limits::CapacityProfile,
    pub version: u32, pub id: String, pub revision: u64, pub hash: String,
    #[serde(default, skip_serializing_if = "crate::ids::Ids::is_empty")]
    pub ids: crate::ids::Ids,
    #[serde(deserialize_with = "crate::chart_style::finished")]
    pub deck: Deck, pub sources: Vec<SourceDocument>, pub bindings: Vec<SourceBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub references: Option<crate::references::ReferenceState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<crate::parts::state::PartInstance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<ReportInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guided_record: Option<crate::guided::GuidedRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ImportedOrigin>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportedOrigin {
    pub base64: String, pub sha256: String,
    /// Always true. It is absent or false only in a document that an earlier version made with another reader of PPTX files, and such a document
    /// is refused (`check_origin`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub native: bool,
    /// Which reading of the file the deck is, where that makes a difference: 2 where texts, shapes, placeholders and backgrounds have what
    /// they take from their theme, master and layout. Absent for a deck that every version reads the same, and for a document that an earlier
    /// version opened: there a text without a size has 18 pt, and a shape without a fill of its own is white.
    #[serde(default = "crate::reading::first", skip_serializing_if = "crate::reading::is_first")] pub reading: u8,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Content { deck: Deck, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, #[serde(default, skip_serializing_if = "Option::is_none")] references: Option<crate::references::ReferenceState>, #[serde(default, skip_serializing_if = "Vec::is_empty")] parts: Vec<crate::parts::state::PartInstance>, #[serde(default, skip_serializing_if = "Option::is_none")] report: Option<ReportInput>, #[serde(default, skip_serializing_if = "Option::is_none")] guided_record: Option<crate::guided::GuidedRecord>, #[serde(default, skip_serializing_if = "Option::is_none")] origin: Option<ImportedOrigin> }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transaction { pub expected_revision: u64, pub expected_hash: String, pub operations: Patch }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoReceipt {
    pub document_id: String, pub after_hash: String, pub inverse: Patch,
    /// Set where `update_report` has made slides of changed sections anew between the content that the receipt takes back and the one that it leads to.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub remade: Option<Remade>,
}

/// Slides that are made anew because their sections have changed keep their IDs, and so does what shows an item, but in another arrangement an element can have another one. The other slides
/// stay as they are. `names` tells by the ID of each slide in the content that the receipt takes back that slide in the one that the receipt leads to, and where a comment on each of its
/// elements belongs there. What is not there is left out. Without `names`, nobody has asked `update_report` for the `successors`, and all that is known is that the report has changed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remade { #[serde(default, skip_serializing_if = "Option::is_none")] pub names: Option<BTreeMap<String, Successor>> }

impl Remade {
    fn check(&self) -> Result<()> {
        self.names.iter().flatten().flat_map(|(id, now)| [id, &now.slide_id].into_iter().chain(now.elements.iter().flat_map(|(id, now)| [id, now]))).try_for_each(|name| valid_text(name, 80))
    }

    /// For a receipt that takes back the content of `back` and leads to `to`. `asked`: somebody wants the names.
    fn between(back: &Document, to: &Document, asked: bool, made: Option<&crate::report::CompiledReport>) -> Self {
        Self { names: asked.then(|| successors(back, to, made).into_iter().filter_map(|(id, now)| Some((id, now?))).collect()) }
    }
}

pub const MAX_HISTORY_BYTES: usize = 4 * crate::limits::MIB;
pub const MAX_HISTORY_RECEIPTS: usize = 30;
pub const MAX_RECOVERY_BYTES: usize = 48 * crate::limits::MIB;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionRecovery {
    pub format: String,
    pub version: u32,
    pub capacity_profile: crate::limits::CapacityProfile,
    pub document: Document,
    pub past: Vec<UndoReceipt>,
    pub future: Vec<UndoReceipt>,
    pub history_boundary: Option<String>,
}

pub fn verify_session_recovery(mut envelope: SessionRecovery) -> Result<SessionRecovery> {
    check_session_version(&json!({"format":envelope.format,"version":envelope.version}))?;
    if envelope.history_boundary.as_deref().is_some_and(|boundary| boundary != "history_limit") {
        return Err(Error::Invalid("session history boundary".into()));
    }
    crate::preflight::serialized_bytes(&envelope, MAX_RECOVERY_BYTES, "session recovery")?;
    envelope.document.capacity_profile = envelope.capacity_profile;
    verify(&envelope.document)?;
    for history in [&envelope.past, &envelope.future] {
        if history.len() > MAX_HISTORY_RECEIPTS { return Err(Error::Limit("history exceeds 30 receipts".into())); }
        crate::preflight::serialized_bytes(history, MAX_HISTORY_BYTES, "history stack")?;
        let mut disposable = envelope.document.clone();
        for receipt in history.iter().rev() {
            for operation in &receipt.inverse.0 {
                let operation = serde_json::to_value(operation)?;
                for field in ["path", "from"] {
                    if let Some(path) = operation.get(field).and_then(Value::as_str) {
                        if !["/deck", "/sources", "/bindings", "/parts", "/report", "/references", "/guided_record"].iter().any(|root| path == *root || path.strip_prefix(root).is_some_and(|suffix|suffix.starts_with('/'))) {
                            return Err(Error::Unsupported("recovery receipt path cannot access origin or document identity".into()));
                        }
                    }
                }
            }
            disposable.revision = 0;
            disposable = taken_back(&disposable, 0, receipt.clone())?.document;
        }
    }
    Ok(envelope)
}

/// What one `remove_elements` operation removed from a slide: the IDs it named, and every other element that went with them.
#[derive(Clone, Debug, Serialize)]
pub struct RemovedElements {
    pub slide_id: String,
    pub requested: Vec<String>,
    /// Descendants of a removed group and connectors attached to a removed element, in document order.
    pub cascaded: Vec<String>,
}

/// A review setting (`table_headers` or `accessibility`) attached to a part child that could not be carried over when the part was
/// regenerated under new child IDs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroppedReview {
    pub slide_id: String,
    pub part_id: String,
    pub element_id: String,
    pub kind: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct TransactionResult {
    pub document: Document, pub receipt: Option<UndoReceipt>, pub changes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub diagnostics: Option<crate::graphs::GraphDiagnostics>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub render_warnings: Vec<crate::export_static::RenderWarning>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub removed: Vec<RemovedElements>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub dropped_review: Vec<DroppedReview>,
    #[serde(skip_serializing_if = "Option::is_none")] pub text_replace: Option<crate::text_ops::TextReplaceReport>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint { pub format: String, pub version: u32, pub pptx_sha256: String, pub document: Document }

fn digest(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }

#[derive(Serialize)]
struct ContentRef<'a> {
    deck: &'a Deck, sources: &'a [SourceDocument], bindings: &'a [SourceBinding],
    #[serde(skip_serializing_if = "Option::is_none")]
    references: &'a Option<crate::references::ReferenceState>,
    #[serde(skip_serializing_if = "<[crate::parts::state::PartInstance]>::is_empty")]
    parts: &'a [crate::parts::state::PartInstance],
    #[serde(skip_serializing_if = "Option::is_none")]
    report: &'a Option<ReportInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    guided_record: &'a Option<crate::guided::GuidedRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: &'a Option<ImportedOrigin>,
}

fn content_ref(document: &Document) -> ContentRef<'_> {
    content_with(document, &document.parts, &document.bindings)
}

/// The content of a document with part records and source bindings that are not its own (see `seal_content`).
fn content_with<'a>(document: &'a Document, parts: &'a [crate::parts::state::PartInstance], bindings: &'a [SourceBinding]) -> ContentRef<'a> {
    // Every field is named, so that a field added to `Document` has to be placed here.
    let Document { capacity_profile: _, version: _, id: _, revision: _, hash: _, ids: _, deck, sources, bindings: _, references, parts: _, report, guided_record, origin } = document;
    ContentRef { deck, sources, bindings, references, parts, report, guided_record, origin }
}

/// The complete document as it is written, with a hash and with part records and source bindings that are not its own. `verify` counts
/// the bytes of the sealed form of a document with it, without building that form. The fields and their order are those of `Document`.
#[derive(Serialize)]
struct DocumentRef<'a> {
    version: u32, id: &'a str, revision: u64, hash: &'a str,
    #[serde(skip_serializing_if = "crate::ids::Ids::is_empty")]
    ids: &'a crate::ids::Ids,
    deck: &'a Deck, sources: &'a [SourceDocument], bindings: &'a [SourceBinding],
    #[serde(skip_serializing_if = "Option::is_none")]
    references: &'a Option<crate::references::ReferenceState>,
    #[serde(skip_serializing_if = "<[crate::parts::state::PartInstance]>::is_empty")]
    parts: &'a [crate::parts::state::PartInstance],
    #[serde(skip_serializing_if = "Option::is_none")]
    report: &'a Option<ReportInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    guided_record: &'a Option<crate::guided::GuidedRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: &'a Option<ImportedOrigin>,
}

fn sealed_form<'a>(document: &'a Document, hash: &'a str, parts: &'a [crate::parts::state::PartInstance], bindings: &'a [SourceBinding]) -> DocumentRef<'a> {
    // Every field is named, so that a field added to `Document` has to be placed here.
    let Document { capacity_profile: _, version, id, revision, hash: _, ids, deck, sources, bindings: _, references, parts: _, report, guided_record, origin } = document;
    DocumentRef { version: *version, id, revision: *revision, hash, ids, deck, sources, bindings, references, parts, report, guided_record, origin }
}

#[cfg(test)]
thread_local! {
    /// How often this thread has sealed a document, so that a test can count the passes of one request.
    pub(crate) static SEALS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a seal admits before it reads the content.
enum Admission<'a> {
    /// A document that was just built: its content is counted and its deck is checked against the profile.
    New,
    /// The result of an edit of this deck: as `New`, but an opened presentation that is over the image budget may stay so if it does not grow.
    Edit(&'a Deck),
    /// `verify` has counted the complete document, which holds the content, and has checked the deck with the same arguments.
    Counted,
}

fn seal(document: &mut Document) -> Result<()> {
    seal_with_previous(document, None)
}

fn seal_with_previous(document: &mut Document, previous: Option<&Deck>) -> Result<()> {
    let _phase = crate::timing::span(crate::timing::Phase::Seal);
    crate::chart_style::say_orders(&mut document.deck);
    // Sealing reads the document and writes three things: which part records and which source bindings are stale, and the hash.
    let mut parts = std::mem::take(&mut document.parts);
    let mut bindings = std::mem::take(&mut document.bindings);
    let hash = seal_content(document, &mut parts, &mut bindings, previous.map_or(Admission::New, Admission::Edit));
    document.parts = parts;
    document.bindings = bindings;
    document.hash = hash?;
    crate::preflight::serialized_bytes(document, document.capacity_profile.limits().document_bytes, "complete document including immutable origin")?;
    Ok(())
}

/// Refuses a document whose deck comes from another reader of its file than the one of this version. Comparing it with what this version reads would
/// take every difference between the two readers for an edit.
pub(crate) fn check_origin(origin: Option<&ImportedOrigin>) -> Result<()> {
    if origin.is_none_or(|origin| origin.native) { return Ok(()); }
    Err(Error::Unsupported("ORIGIN_FROM_EARLIER_VERSION: an earlier version of AISlide made this document from its .pptx in a way that this version does not know. Instead, open that .pptx with open_presentation (MCP: open_pptx)".into()))
}

/// Checks a document and returns the hash of its content. `parts` and `bindings` stand for the lists of the document (its own are not
/// read): their `stale` marks are set here and enter the hash. `verify` passes copies of the two lists, so that it can check a document
/// that it only borrows without copying the deck, the pictures and the original package.
fn seal_content(document: &Document, parts: &mut [crate::parts::state::PartInstance], bindings: &mut [SourceBinding], admission: Admission) -> Result<String> {
    #[cfg(test)]
    SEALS.with(|count| count.set(count.get() + 1));
    check_origin(document.origin.as_ref())?;
    valid_text(&document.id, 80)?;
    if document.version != 1 || document.id.is_empty() || document.revision > MAX_REVISION || document.sources.len() > 8 || bindings.len() > 4096 { return Err(Error::Invalid("document version, identity, revision or resource count is invalid".into())); }
    document.ids.check()?;
    let allow_existing_over = document.origin.is_some();
    match admission {
        Admission::New => {
            crate::preflight::serialized_bytes(&content_with(document, parts, bindings), document.capacity_profile.limits().document_bytes, "document content including immutable origin")?;
            crate::preflight::check_deck(&document.deck, document.capacity_profile, allow_existing_over)?;
        }
        Admission::Edit(before) => {
            crate::preflight::serialized_bytes(&content_with(document, parts, bindings), document.capacity_profile.limits().document_bytes, "document content including immutable origin")?;
            crate::preflight::enforce_image_growth(before, &document.deck, document.capacity_profile, allow_existing_over)?;
        }
        Admission::Counted => {}
    }
    crate::model::validate_deck_structure(&document.deck, allow_existing_over)?;
    if let Some(state) = &document.references { crate::references::validate(state)?; }
    if let Some(record) = &document.guided_record { crate::guided::validate_record(record)?; }
    // The part check and the save check below read the same origin: it is decoded once, and opened once for the request (see `origin_cache`).
    let mut decoded = None;
    crate::parts::state::refresh(parts,&document.deck,document.origin.as_ref(),&mut decoded)?;
    if let Some(origin) = &document.origin {
        let decoded = crate::preflight::decode_origin(&origin.base64, document.capacity_profile.limits().archive_bytes, decoded)?;
        if decoded.sha256() != origin.sha256 { return Err(Error::Conflict("import origin hash mismatch".into())); }
        if !(1..=crate::reading::CURRENT).contains(&origin.reading) { return Err(Error::Unsupported("the document reads its original file in a way that this version of AISlide does not know; open it with the version that saved it, or a later one".into())); }
        crate::native::save_origin(&decoded, crate::reading::Reading::of(origin), &document.deck, parts)?;
    }
    if let Some(report) = &document.report { crate::report::validate(report)?; }
    let mut ids = BTreeSet::new();
    let mut cells = BTreeMap::new();
    for source in &document.sources {
        validate_source(source)?;
        if !ids.insert(&source.id) { return Err(Error::Invalid("duplicate source identity".into())); }
        for table in &source.tables {
            for (row, locators) in table.rows.iter().zip(&table.locators) {
                for (value, locator) in row.iter().zip(locators) { cells.insert((source.id.as_str(), locator.as_str()), value); }
            }
        }
    }
    let mut elements = BTreeMap::new();
    let targets: BTreeSet<_> = bindings.iter().map(|binding| (binding.slide_id.as_str(), binding.element_id.as_str())).collect();
    if !targets.is_empty() {
        for slide in &document.deck.slides {
            for element in element_list(&slide.elements) {
                let key = (slide.id.as_str(), element.bounds().0);
                if targets.contains(&key) { elements.insert(key, serde_json::to_value(element)?); }
            }
        }
    }
    for binding in bindings.iter_mut() {
        valid_text(&binding.field, 512)?;
        let source = document.sources.iter().find(|source| source.id == binding.source_id && source.sha256 == binding.source_sha256).ok_or_else(|| Error::Conflict("source binding refers to an unknown source".into()))?;
        let raw = cells.get(&(source.id.as_str(), binding.locator.as_str())).ok_or_else(|| Error::Conflict("source binding locator does not exist".into()))?;
        if !crate::canonical::equal(raw, &binding.raw_value) { return Err(Error::Conflict("source binding no longer matches its recorded cell".into())); }
        let expected = match binding.transform.as_str() {
            "strict_numeric" => json!(crate::data_report::number(raw)?),
            "display_scalar" => json!(crate::data_report::display(raw)),
            _ => return Err(Error::Unsupported("unrecognized source binding transform".into())),
        };
        if !crate::canonical::equal(&expected, &binding.value) { return Err(Error::Conflict("source binding transform does not match its value".into())); }
        binding.stale = !elements.get(&(binding.slide_id.as_str(), binding.element_id.as_str())).and_then(|element| element.pointer(&binding.field)).is_some_and(|value| crate::canonical::equal(value, &binding.value));
    }
    Ok(digest(&crate::canonical::bytes(&content_with(document, parts, bindings))?))
}

/// Proof that `verify` accepted a document. Only `verify` makes one, and it borrows the document, so the document cannot change while
/// the proof is in use. A function that takes a `Verified` cannot be reached with an unchecked document and does not check it again.
/// Verifying is a full pass over the document and, for an opened presentation, over its original package; an edit used to pay it
/// twice, once in the editing function and once in `transact`.
#[derive(Clone, Copy)]
pub struct Verified<'a>(&'a Document);

impl<'a> Verified<'a> {
    /// The document as it was checked.
    pub fn document(self) -> &'a Document { self.0 }
}

impl std::ops::Deref for Verified<'_> {
    type Target = Document;
    fn deref(&self) -> &Document { self.0 }
}

impl std::fmt::Debug for Verified<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Verified").field("id", &self.0.id).field("revision", &self.0.revision).field("hash", &self.0.hash).finish()
    }
}

pub fn verify(document: &Document) -> Result<Verified<'_>> {
    let _phase = crate::timing::span(crate::timing::Phase::Verify);
    let _keeping = crate::origin_cache::keeping();
    let limit = document.capacity_profile.limits().document_bytes;
    crate::preflight::serialized_bytes(document, limit, "complete document including immutable origin")?;
    crate::preflight::check_deck(&document.deck, document.capacity_profile, document.origin.is_some())?;
    let mut parts = document.parts.clone();
    let mut bindings = document.bindings.clone();
    let hash = seal_content(document, &mut parts, &mut bindings, Admission::Counted)?;
    // The sealed form of the document is counted as the document was. Where sealing changed nothing, it is the document, byte for byte,
    // and that count has passed above.
    let sealed_as_given = hash == document.hash
        && parts.iter().map(|part| part.stale).eq(document.parts.iter().map(|part| part.stale))
        && bindings.iter().map(|binding| binding.stale).eq(document.bindings.iter().map(|binding| binding.stale));
    if !sealed_as_given {
        crate::preflight::serialized_bytes(&sealed_form(document, &hash, &parts, &bindings), limit, "complete document including immutable origin")?;
    }
    if hash != document.hash { return Err(Error::Conflict("document content has changed outside a transaction".into())); }
    Ok(Verified(document))
}

pub fn create(id: String, deck: Deck, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, report: Option<ReportInput>) -> Result<Document> {
    create_with_profile(id, deck, sources, bindings, report, crate::limits::CapacityProfile::default())
}

pub fn create_with_profile(id: String, deck: Deck, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, report: Option<ReportInput>, capacity_profile: crate::limits::CapacityProfile) -> Result<Document> {
    create_with_parts(id, deck, Vec::new(), sources, bindings, report, capacity_profile)
}

/// `create_with_profile` for a deck with diagrams whose definitions are known, such as a compiled report.
pub fn create_with_parts(id: String, mut deck: Deck, parts: Vec<crate::parts::state::PartInstance>, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, mut report: Option<ReportInput>, capacity_profile: crate::limits::CapacityProfile) -> Result<Document> {
    crate::chart_style::complete_deck(&mut deck);
    if let Some(report) = &mut report {
        crate::report_pictures::name(report, &deck)?;
        join(report, &deck)?;
        // The parts are those of the report and have its numbers.
        crate::ids::Ids::default().fill(report, Some(&deck), &[])?;
    }
    let mut document = Document { capacity_profile, version: 1, id, revision: 0, hash: String::new(), ids: Default::default(), deck, sources, bindings, references: None, parts, report, guided_record: None, origin: None };
    seal(&mut document)?; Ok(document)
}

/// A document with a changed report. The slides of the sections that say something else were made anew, and `slides` tells what became of each one. `issues` is what the compiler has to say,
/// `overwritten` the first of what somebody had changed on these slides and the report has replaced, and `kept_edits` the first of what stays there although the report says something else.
/// `successors` tells a caller that has asked for it which of the former slides are still there, and where a comment on each of their elements belongs by now: on the element of the same name, or
/// on the one that shows the same in another arrangement.
#[derive(Serialize)]
pub struct ReportUpdate {
    #[serde(flatten)]
    pub transaction: TransactionResult,
    pub issues: Vec<crate::model::Issue>,
    pub slides: SlideChanges,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub overwritten: Vec<Edit>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept_edits: Vec<Edit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub successors: Option<BTreeMap<String, Option<Successor>>>,
}

/// Changes the report of a document, also of an opened one, and makes the slides of the sections anew that say something else by now, in the design that the document has or in that of another
/// preset, which makes all of them anew. The other slides stay as they are, with everything that was edited on them, and so do those that somebody has added (`report_update`). What was
/// edited on a slide that is made anew stays where the report says the same as before (`report_merge`), and the rest is replaced, in one step that can be undone. Each section, item, metric and entry
/// of a part is known by its ID: the changed report has it, or `remove` names it. The links to the cells of source files go with their values (`report_sources`), and comments and settings with what they are about (`report_reviews`).
pub fn update_report(document: &Document, expected_revision: u64, mut report: ReportInput, remove: &[String], design_preset: Option<&str>, asked: bool) -> Result<ReportUpdate> {
    let _keeping = crate::origin_cache::keeping();
    let verified = verify(document)?;
    if document.revision != expected_revision { return Err(Error::Conflict("stale document revision".into())); }
    // A caller may have given a report to other slides.
    let Some(before) = linked(document) else {
        return Err(Error::Invalid("this presentation was not made from a report, or an earlier version of AISlide made it, or its slides are not those of the report, for example because one was replaced or moved, or its file does not have the report; compile the report as a new presentation, without the ids that it has got here".into()));
    };
    // The report does not have the marks on the slides that cite them, nor the pages that list them.
    if document.references.is_some() {
        return Err(Error::Conflict("the slides are made anew without the references of this presentation; clear them with set_references and entries: [], update the report, and set them again".into()));
    }
    crate::ids::check_update(before, &report, remove, &document.ids)?;
    document.ids.without_report(Some(before)).fill(&mut report, Some(&document.deck), &document.parts)?;
    crate::report_pictures::restore(&mut report, document)?;
    let mut compiled = crate::report::compile_like(&report, &document.deck, design_preset, Arrangement::Own)?;
    compiled.issues.extend(crate::ids::moved_in_report(before, &report).map(|message| crate::model::Issue { severity: "warning".into(), code: "REPORT_ENTRY_IDS_MOVED".into(), message }));
    let made = made(document, Arrangement::Designed);
    let made = made.as_ref();
    let [before, after] = [crate::report_pictures::by_name(before)?, crate::report_pictures::by_name(&report)?];
    let former = report_update::former(document, [&before, &after], &report, made, &compiled, design_preset)?;
    let order = report_update::order(document, &former, after.sections.len());
    let slides = report_update::changes(document, &after, &former, &order);
    let places: Vec<usize> = order.iter().enumerate().filter(|(_, stand)| matches!(stand, report_update::Stand::Section(_))).map(|(place, _)| place).collect();
    let redesigned = !report_update::has_design(document, design_preset);
    let mut merged = crate::report_merge::merge(document, [&before.sections, &after.sections], &former, made, &mut compiled, redesigned);
    let mut overwritten = report_update::overwritten(&former, made, &compiled, &merged, &document.sources);
    report_update::warn(&before, &former, made, &overwritten, &merged, &mut compiled.issues);
    for edits in [&mut overwritten, &mut merged.kept] { edits.truncate(report_update::MOST); }
    report_update::keep_notes(document, &before, &former, made, &mut compiled);
    crate::report_reviews::carry(document, made, &before.sections, &after.sections, &mut compiled, &former, &places);
    let bindings = crate::report_sources::carry(document, made, &before, &after, &mut compiled, &former)?;
    crate::parts::state::replace_native(document, &mut compiled)?;
    let (deck, parts) = report_update::assemble(document, &mut compiled, &former, &order, before.title != after.title, design_preset)?;
    drop((before, after));
    // What a slide shows is the slides as they are now: somebody can have taken a picture off one that stays.
    crate::report_pictures::name(&mut report, &deck)?;
    let change = |path: &str, value: Value| json!({"op":"add","path":path,"value":value});
    let operations = serde_json::from_value(json!([
        change("/deck", serde_json::to_value(&deck)?), change("/parts", serde_json::to_value(&parts)?), change("/report", serde_json::to_value(&report)?),
        change("/bindings", serde_json::to_value(&bindings)?),
    ]))?;
    let anew = || slides.remade.iter().chain(&slides.added).cloned().collect::<Vec<_>>().join(", ");
    let mut transaction = transact_verified(verified, Transaction { expected_revision, expected_hash: document.hash.clone(), operations }).map_err(|error| match error {
        Error::Unsupported(message) if document.origin.is_some() => Error::Unsupported(format!("REPORT_SLIDES_HELD: nothing was changed, for the file has something that cannot be kept when a slide or its notes are made anew: {message}. Slides made anew: {}. Give the section of that slide back as it was, change the slide in PowerPoint, or send the section without its id and the ids that it had in remove, which makes a new slide", anew())),
        error => error,
    })?;
    let successors = asked.then(|| successors(document, &transaction.document, made));
    // The history of a session outlives the caller who gets the successors, for the session can be recovered. What somebody has drawn has the same name on both sides.
    if let Some(receipt) = &mut transaction.receipt { receipt.remade = Some(Remade::between(&transaction.document, document, asked, None)); }
    Ok(ReportUpdate { transaction, issues: compiled.issues, slides, overwritten, kept_edits: merged.kept, successors })
}

/// A document as its seal left it. It cannot be changed while it is held this way, and verifying a document straight after its seal
/// reads the same content to the same hash, so it gives the proof of verification without the second pass.
pub(crate) struct Sealed(Document);

impl Sealed {
    pub(crate) fn verified(&self) -> Verified<'_> { Verified(&self.0) }
    pub(crate) fn into_document(self) -> Document { self.0 }
}

/// `create` for a caller that goes on to edit the new document.
pub(crate) fn create_sealed(id: String, deck: Deck, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, report: Option<ReportInput>) -> Result<Sealed> {
    create(id, deck, sources, bindings, report).map(Sealed)
}

pub fn open_presentation(id: String, bytes: Vec<u8>) -> Result<Value> {
    open_presentation_with_profile(id, bytes, crate::limits::CapacityProfile::default())
}

pub fn open_presentation_with_profile(id: String, bytes: Vec<u8>, capacity_profile: crate::limits::CapacityProfile) -> Result<Value> {
    if bytes.len() > capacity_profile.limits().archive_bytes { return Err(Error::Limit("selected profile archive budget".into())); }
    open_within(&id, &crate::origin_cache::Origin::new(bytes), capacity_profile, capacity_profile.limits().json_nodes)
}

/// Opens a presentation where a document can have so many values. In the second reading (`reading`) the texts and shapes have with them what they take from
/// the theme and the layouts, which can double the document. Where that leaves no room for edits, the file opens in the first reading, as in the versions
/// before.
fn open_within(id: &str, opened: &crate::origin_cache::Origin, capacity_profile: crate::limits::CapacityProfile, nodes: usize) -> Result<Value> {
    use crate::reading::Reading;
    let second = open_as(id, opened, capacity_profile, Reading::Second);
    let message = match &second {
        Err(Error::Limit(message)) => message.clone(),
        Ok(result) if !result["document"]["origin"]["reading"].is_null() && crate::preflight::nodes(result) > nodes / 10 * 9 => "JSON node budget".into(),
        _ => return second,
    };
    let Ok(mut first) = open_as(id, opened, capacity_profile, Reading::First) else { return second };
    if let Some(warnings) = first["warnings"].as_array_mut() { warnings.push(json!(crate::native::without_styles(&message))); }
    Ok(first)
}

fn open_as(id: &str, opened: &crate::origin_cache::Origin, capacity_profile: crate::limits::CapacityProfile, wanted: crate::reading::Reading) -> Result<Value> {
    // Sealing the document below reads the same file: it is opened and read once (see `origin_cache`).
    let (package, read) = opened.native_for(wanted)?;
    let mut imported = crate::native::NativeDeck::clone(&read);
    let reading = if imported.differs { crate::reading::CURRENT } else { crate::reading::first() };
    let mut warnings = std::mem::take(&mut imported.warnings);
    let (metadata, report) = match imported.metadata.take() {
        Some(metadata) => metadata.opened(capacity_profile, &package, &imported, &imported.deck, opened.bytes().len(), &mut warnings)?,
        None => Default::default(),
    };
    let crate::provenance::Metadata { sources, bindings, parts, references, guided_record, ids, .. } = metadata;
    crate::parts::state::restore_generated_accessibility(&mut imported.deck, &parts);
    let budget = crate::preflight::check_deck(&imported.deck, capacity_profile, true)?;
    warnings.extend(budget.warnings);
    let mut document = Document { capacity_profile, version: 1, id: id.to_owned(), revision: 0, hash: String::new(), ids, deck: imported.deck, sources, bindings, references, parts, report, guided_record,
        origin: Some(ImportedOrigin { base64: STANDARD.encode(opened.bytes().as_slice()), sha256: opened.sha256().to_owned(), native: true, reading }) };
    seal(&mut document)?;
    Ok(json!({"document":document,"warnings":warnings,"format":"open_xml_pptx"}))
}

/// An edit by somebody who writes into the document itself (`complete_writing`).
pub fn transact(document: &Document, transaction: Transaction) -> Result<TransactionResult> {
    let result = transact_settled(verify(document)?, transaction, complete_writing)?;
    changed_together(document, &result.document)?;
    Ok(result)
}

/// Refuses an edit by somebody who writes into the document itself that changes the sections of the report and leaves the slides as they are, or after which these do not have the
/// IDs of the sections any more.
pub(crate) fn changed_together(document: &Document, next: &Document) -> Result<()> {
    let (Some(before), Some(after)) = (&document.report, &next.report) else { return Ok(()); };
    if serde_json::to_value(&before.sections)? == serde_json::to_value(&after.sections)? { return Ok(()); }
    // A report that has only followed the slides (`settled`) is not one that somebody has changed.
    let mut followed = Some(before.clone());
    crate::report_record::follow(&mut followed, &next.deck);
    if let Some(followed) = &followed {
        let [followed, after] = [crate::report_pictures::by_name(followed)?, crate::report_pictures::by_name(after)?];
        if serde_json::to_value(&followed.sections)? == serde_json::to_value(&after.sections)? { return Ok(()); }
    }
    let changed = serde_json::to_value(&document.deck.slides)? != serde_json::to_value(&next.deck.slides)?;
    // A section comes and goes with its slide. A slide that stays without one would look like one that somebody has added.
    let alone = |report: &ReportInput, other: &ReportInput, deck: &Deck| report.sections.iter().any(|section| !other.sections.iter().any(|other| other.id == section.id) && deck.slides.iter().any(|slide| slide.id == section.id));
    let together = || linked(next).is_some() && !alone(before, after, &next.deck) && !alone(after, before, &document.deck);
    if changed && (linked(document).is_none() || together()) { return Ok(()); }
    Err(Error::Conflict("REPORT_SECTIONS_ALONE: this changes the sections of the report and not the slides that were made from them, or gives the slides other ids than the sections have, in their order; update_report (compile_report with deck_id) changes both together, and a report with slides of its own becomes a new document".into()))
}

/// What goes with the words of somebody who writes into the document itself. They may write all the rows of a table anew without a word about its cells
/// (`table_format::follow_rows`), give a chart another kind without one about the settings of the former kind (`chart_kind::turn_written`), and give a shape
/// of a file of PowerPoint another size without one about its padding (`selection::settle_insets`).
pub(crate) fn complete_writing(document: &Document, next: &mut Document) {
    let Document { deck, parts, .. } = next;
    crate::table_format::follow_rows(&document.deck, deck);
    crate::chart_kind::turn_written(&document.deck, deck);
    if document.origin.as_ref().is_some_and(|origin| !crate::reading::is_first(&origin.reading)) {
        crate::selection::settle_insets(&document.deck, deck, &|slide, element| parts.iter().any(|part| part.slide_id == slide && part.element_id == element));
    }
}

/// An edit that the core has worked out itself. It says everything that changes. The caller has verified the document, for the checks it makes
/// before it builds the transaction.
pub fn transact_verified(document: Verified<'_>, transaction: Transaction) -> Result<TransactionResult> {
    transact_settled(document, transaction, |_, _| {})
}

/// `transact_verified` with one more step over the edited document before it is checked and sealed: `settle(previous, next)`. Its answer names the
/// managed parts that the edit has made stale, other than by the size of their page.
pub(crate) fn transact_settled(document: Verified<'_>, transaction: Transaction, settle: impl Fn(&Document, &mut Document)) -> Result<TransactionResult> {
    let mut result = settled(document, transaction, settle)?;
    crate::notices::warn_of_stale_parts(document.document(), &mut result);
    Ok(result)
}

fn settled(document: Verified<'_>, transaction: Transaction, settle: impl Fn(&Document, &mut Document)) -> Result<TransactionResult> {
    use crate::selection::Resizing;
    let once = |resizing: Option<Resizing>, lines: bool| {
        let (resized, set) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
        let result = commit(document, &transaction, |document, next, reported| {
            crate::model::measurable(&next.deck)?;
            // The report goes with its slides, unless the operations say what it is to be. The pages that `set_references` adds are none of them. An undo does not come
            // here: it brings the report back as it was.
            if !reported && authored(document).ne(authored(next)) { crate::report_record::follow(&mut next.report, &next.deck); }
            adopt_report(document, next)?;
            refuse_gone(document, next)?;
            settle(document, next);
            let deck = &mut next.deck;
            let second = document.origin.as_ref().filter(|origin| !crate::reading::is_first(&origin.reading));
            if let Some(resizing) = resizing {
                let among = |parts: &[crate::parts::state::PartInstance], slide: &str, element: &str| parts.iter().any(|part| part.slide_id == slide && part.element_id == element);
                crate::selection::settle_groups(&document.deck, deck, [&|slide, element| among(&document.parts, slide, element), &|slide, element| among(&next.parts, slide, element)], second.is_some(), resizing, &resized)?;
            }
            if lines { set.set(crate::composition_stage::follow_size(&document.deck, deck) | crate::line_ends::follow(&document.deck, deck)?); }
            crate::parts::themes::follow(document, deck, &mut next.parts)?;
            crate::table_format::follow_frames(&document.deck, deck);
            if let Some(origin) = &document.origin { crate::native::settle_hidden(origin, &document.deck, deck)?; }
            if lines && crate::composition_table::follow(&document.deck, deck) { set.set(true); }
            crate::chart_style::settle_deck(document, deck)?;
            if let Some(origin) = second {
                let following = crate::environment::Following::of(origin, &document.deck, deck)?;
                if let Some(following) = &following { following.apply(&document.deck, deck, false)?; }
                crate::text_styles::complete_edits(origin, &document.parts, &document.deck, deck)?;
                if let Some(following) = &following { following.apply(&document.deck, deck, true)?; }
            }
            // A text that shrinks may have come from another deck, and only an opened deck of Office is read with such texts.
            crate::autofit::refit(document.origin.as_ref(), &document.deck, deck)?;
            crate::report_pictures::settle(document, next)
        });
        (result, resized.get(), set.get())
    };
    let attempt = |resizing: Option<Resizing>| match once(resizing, true) {
        // PowerPoint may have given a text a look that AISlide cannot write. No edit fails because lines of such a text would end elsewhere.
        (Err(Error::Unsupported(_)), _, true) => once(resizing, false),
        done => done,
    };
    // Everything in a group goes with its size. Where a text would become too small for that or the file protects it, the frames go alone, and where even
    // that cannot be, the group is drawn scaled, as in the versions before: no edit of a group fails for what is in it.
    for resizing in [Resizing::Scaled, Resizing::Stretched] {
        let (result, resized, _) = attempt(Some(resizing));
        if result.is_ok() || !resized { return result; }
    }
    attempt(None).0
}

/// The slides of a document in their order, without the pages of its references.
fn authored(document: &Document) -> impl Iterator<Item = &String> {
    document.deck.slides.iter().map(|slide| &slide.id).filter(|id| document.references.as_ref().is_none_or(|references| !references.slides.contains(id)))
}

/// The report of a document, also of an opened one, each section of which has a slide with its ID, in the same order. Others may stand between these. `update_report` can change only such a
/// one.
pub(crate) fn linked(document: &Document) -> Option<&ReportInput> {
    let mut slides = authored(document);
    document.report.as_ref().filter(|report| !report.sections.is_empty() && report.sections.iter().all(|section| slides.any(|id| *id == section.id)))
}

/// The report of a document that has no other slides than those with the IDs of its sections, in the same order.
fn paired(document: &Document) -> Option<&ReportInput> {
    document.report.as_ref().filter(|report| authored(document).eq(report.sections.iter().map(|section| &section.id)))
}

/// Refuses a slide with the ID of a removed one. A slide that is added beside those of the report is none of its sections, so it gets none of the IDs that the report has either.
/// An undo and a redo do not come here: they bring back the slides themselves.
fn refuse_gone(document: &Document, next: &Document) -> Result<()> {
    let before: BTreeSet<_> = document.deck.slides.iter().map(|slide| &slide.id).collect();
    let ids = if paired(document).is_some() && paired(next).is_some() { document.ids.clone() } else { document.ids.without_report(document.report.as_ref()) };
    authored(next).filter(|id| !before.contains(id)).try_for_each(|id| ids.refuse(id))
}

/// Joins a report without IDs to the slides that it has made: it gets the IDs with which it was compiled (`ids::filled`) where these slides have them.
fn join(report: &mut ReportInput, deck: &Deck) -> Result<()> {
    let filled = crate::ids::filled(report)?.into_owned();
    if deck.slides.iter().map(|slide| &slide.id).eq(filled.sections.iter().map(|section| &section.id)) { *report = filled; }
    Ok(())
}

/// Gives the IDs that are missing to a report whose sections an edit has changed or brought, and refuses those that are gone (`ids`).
fn adopt_report(document: &Document, next: &mut Document) -> Result<()> {
    let Some(report) = &mut next.report else { return Ok(()); };
    let before = document.report.as_ref();
    if let Some(before) = before { if serde_json::to_value(&before.sections)? == serde_json::to_value(&report.sections)? { return Ok(()); } }
    join(report, &next.deck)?;
    document.ids.adopt(report, before, &next.deck, &next.parts)
}

/// Applies the operations, lets `settle` complete the edited document, checks and seals it. `settle` is told whether an operation names the report. An undo settles
/// nothing: the receipt of the edit before it only fits a state that comes back exactly as it was.
fn commit(document: Verified<'_>, transaction: &Transaction, settle: impl FnOnce(&Document, &mut Document, bool) -> Result<()>) -> Result<TransactionResult> {
    let _phase = crate::timing::span(crate::timing::Phase::Edit);
    let document = document.document();
    if document.revision != transaction.expected_revision || document.hash != transaction.expected_hash { return Err(Error::Conflict("stale document revision or content hash".into())); }
    if transaction.operations.0.is_empty() || transaction.operations.0.len() > 128 { return Err(Error::Limit("transaction requires 1-128 operations".into())); }
    let original = serde_json::to_value(content_ref(document))?;
    let mut working = original.clone();
    let mut reported = false;
    let limits = crate::report_pictures::limits(document)?;
    for operation in &transaction.operations.0 {
        let encoded = serde_json::to_value(operation)?;
        reported |= encoded["path"].as_str().is_some_and(|path| path.is_empty() || path == "/report" || path.starts_with("/report/"));
        for field in ["path", "from"] { if encoded.get(field).and_then(Value::as_str).is_some_and(|path| path.len() > 2048) { return Err(Error::Limit("transaction path > 2048 bytes".into())); } }
        json_patch::patch(&mut working, &Patch(vec![operation.clone()])).map_err(|_| Error::Conflict("transaction precondition or path failed; no changes applied".into()))?;
        crate::preflight::value(&working, &limits, None)?;
        if !working.as_object().is_some_and(|content| ["deck", "sources", "bindings"].iter().all(|key| content.contains_key(*key))) {
            crate::preflight::serialized_bytes(&working, limits.document_bytes, "transaction document")?;
        }
    }
    let next: Content = serde_json::from_value(working)?;
    let mut updated = Document { capacity_profile: document.capacity_profile, version: document.version, id: document.id.clone(), revision: document.revision, hash: String::new(), ids: document.ids.clone(), deck: next.deck, sources: next.sources, bindings: next.bindings, references: next.references, parts: next.parts, report: next.report, guided_record: next.guided_record, origin: next.origin };
    if crate::canonical::bytes(&document.origin)? != crate::canonical::bytes(&updated.origin)? { return Err(Error::Unsupported("import origin cannot be attached, detached or replaced inside an edit transaction".into())); }
    updated.parts.retain(|part| {
        let contains = |deck: &Deck| deck.slides.iter().any(|slide| slide.id == part.slide_id && slide.elements.iter().any(|element| element.bounds().0 == part.element_id));
        contains(&updated.deck) || !contains(&document.deck)
    });
    if document.deck.slides.iter().map(|slide| &slide.id).ne(updated.deck.slides.iter().map(|slide| &slide.id)) {
        crate::fields::refresh_pagination(&mut updated.deck, Some(&document.deck));
    }
    crate::guided::sync_slide_titles(&document.deck, &mut updated.deck);
    settle(document, &mut updated, reported)?;
    crate::references::refresh(&mut updated)?;
    let drawn = crate::ids::of_parts(&document.parts);
    let before = authored(document).chain(document.report.iter().flat_map(crate::ids::of_report)).chain(&drawn);
    updated.ids.follow(before, (&updated.deck, updated.report.as_ref(), &updated.parts));
    seal_with_previous(&mut updated, Some(&document.deck))?;
    if updated.hash == document.hash { return Ok(TransactionResult { document: document.clone(), receipt: None, changes: Vec::new(), diagnostics: None, render_warnings: Vec::new(), removed: Vec::new(), dropped_review: Vec::new(), text_replace: None }); }
    updated.revision = document.revision.checked_add(1).filter(|revision| *revision <= MAX_REVISION).ok_or_else(|| Error::Limit("document revision exhausted".into()))?;
    crate::preflight::serialized_bytes(&updated, document.capacity_profile.limits().document_bytes, "complete transaction document")?;
    let updated_content = serde_json::to_value(content_ref(&updated))?;
    let mut inverse = json_patch::diff(&updated_content, &original);
    if inverse.0.len() > 128 {
        let before = original.as_object().ok_or_else(|| Error::Invalid("document content object".into()))?;
        let after = updated_content.as_object().ok_or_else(|| Error::Invalid("document content object".into()))?;
        let mut operations = Vec::new();
        for key in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
            if before.get(key) == after.get(key) { continue; }
            operations.push(match before.get(key) {
                Some(value) => json!({"op":if after.contains_key(key) { "replace" } else { "add" },"path":format!("/{key}"),"value":value}),
                None => json!({"op":"remove","path":format!("/{key}")}),
            });
        }
        inverse = serde_json::from_value(json!(operations))?;
    }
    let changes = serde_json::to_value(&transaction.operations)?.as_array().into_iter().flatten().filter_map(|operation| operation["path"].as_str().map(String::from)).collect();
    crate::receipt_media::name(&mut inverse, &updated_content);
    let receipt = UndoReceipt { document_id: updated.id.clone(), after_hash: updated.hash.clone(), inverse, remade: None };
    Ok(TransactionResult { document: updated, receipt: Some(receipt), changes, diagnostics: None, render_warnings: Vec::new(), removed: Vec::new(), dropped_review: Vec::new(), text_replace: None })
}

pub fn undo(document: &Document, expected_revision: u64, receipt: UndoReceipt) -> Result<TransactionResult> {
    let asked = receipt.remade.as_ref().map(|remade| remade.names.is_some());
    let mut result = taken_back(document, expected_revision, receipt)?;
    // Several elements can have come to one, so the names for the other direction do not follow from those that the receipt had.
    if let Some((asked, receipt)) = asked.zip(result.receipt.as_mut()) {
        let made = if asked { made(&result.document, Arrangement::Designed) } else { None };
        receipt.remade = Some(Remade::between(&result.document, document, asked, made.as_ref()));
    }
    Ok(result)
}

/// The document as it was before the step of the receipt. The new receipt does not say yet whether the slides were made anew between the two.
fn taken_back(document: &Document, expected_revision: u64, mut receipt: UndoReceipt) -> Result<TransactionResult> {
    if document.id != receipt.document_id || document.hash != receipt.after_hash { return Err(Error::Conflict("undo receipt does not match current document content".into())); }
    crate::receipt_media::complete(&mut receipt.inverse, document.capacity_profile.limits().document_bytes, || Ok(serde_json::to_value(content_ref(document))?))?;
    if let Some(remade) = &receipt.remade { remade.check()?; }
    commit(verify(document)?, &Transaction { expected_revision, expected_hash: receipt.after_hash, operations: receipt.inverse }, |_, _, _| Ok(()))
}

fn presentation(document: &Document) -> Result<Vec<u8>> {
    if let Some(origin) = &document.origin {
        let bytes = STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("invalid imported origin".into()))?;
        crate::native::save(bytes, crate::reading::Reading::of(origin), &document.deck, &document.parts)
    }
    else { crate::pptx::export_pptx(&document.deck) }
}

pub fn export(document: &Document) -> Result<Value> {
    let _keeping = crate::origin_cache::keeping();
    export_internal(verify(document)?, true)
}

// Checkpoints keep other metadata in JSON, but the PPTX record must follow the document so a removed origin record does not reopen.
fn with_provenance(bytes: Vec<u8>, document: &Document, checkpoint: bool, notes: &mut Vec<String>) -> Result<Vec<u8>> {
    if !checkpoint || document.guided_record.is_some() || document.report.is_some() || (document.origin.is_some() && crate::provenance::has_input(&bytes)?) { crate::provenance::attach(bytes, document, notes) }
    else { Ok(bytes) }
}

/// The PPTX of a document with what there is to say about it, and the layout that was measured for it.
fn written(document: &Document, checkpoint: bool) -> Result<((Vec<u8>, Vec<String>), Option<crate::layout::LayoutReport>)> {
    if document.bindings.iter().any(|binding| binding.stale) { return Err(Error::Conflict("source bindings are stale; undo data edits or explicitly remove/rebind affected citations before export".into())); }
    let layout = if document.origin.is_none() { Some(crate::layout::measure_visible_layout(&document.deck)?) } else { None };
    if let Some(issue) = layout.as_ref().and_then(|report| report.issues.iter().find(|issue| issue.severity == "error")) {
        return Err(Error::Invalid(format!("project export blocked by {}: {}", issue.code, issue.message)));
    }
    Ok((saved(document, checkpoint)?, layout))
}

/// The PPTX of a document as it is, whatever room its texts have, and what there is to say about it.
fn saved(document: &Document, checkpoint: bool) -> Result<(Vec<u8>, Vec<String>)> {
    let mut notes = Vec::new();
    let bytes = { let _phase = crate::timing::span(crate::timing::Phase::Save); with_provenance(presentation(document)?, document, checkpoint, &mut notes)? };
    if bytes.len() > document.capacity_profile.limits().archive_bytes { return Err(Error::Limit(format!("presentation exceeds {} byte binary budget", document.capacity_profile.limits().archive_bytes))); }
    Ok((bytes, notes))
}

fn export_internal(document: Verified<'_>, checkpoint: bool) -> Result<Value> {
    let document = document.document();
    let ((bytes, notes), layout) = written(document, checkpoint)?;
    let mut result = json!({"base64":STANDARD.encode(&bytes),"filename":"report.pptx","layout":layout});
    if !notes.is_empty() { result["warnings"] = json!(notes); }
    if checkpoint {
        result["checkpoint"] = json!({"format":PROJECT_FORMAT,"version":PROJECT_VERSION,"pptx_sha256":digest(&bytes),"document":document});
        result["checkpoint_filename"] = json!("report.aislide.json");
    }
    Ok(result)
}

const PROJECT_FORMAT: &str = "aislide.project";
/// The version of the project files that are written and opened. It goes up when a document of the version before can no longer be read or means
/// something else. That the writer makes other bytes of a document is no reason: a project is bound to its file by the hash of it.
const PROJECT_VERSION: u32 = 3;

const SESSION_FORMAT: &str = "aislide.session";
/// The version of the copies of unsaved work. It goes up for the same reasons as the one of the project files. The list of the copies has a version of
/// its own (`recovery::State`), which stays: a copy of another version is still in the list and can be discarded there.
const SESSION_VERSION: u32 = 3;

/// Refuses what is not of version `current` of `format`. `none` begins the answer to something else; `earlier` and `later` say what another version is, and
/// what to do with it. It takes the JSON as it came, since the document of another version may have fields that this one does not know, and an
/// answer about such a field would help nobody.
fn check_version(saved: &Value, format: &str, current: u32, none: &str, [earlier, later]: [[&str; 2]; 2]) -> Result<()> {
    let version = saved["version"].as_u64().filter(|version| saved["format"] == format && *version > 0)
        .ok_or_else(|| Error::Invalid(format!("{none} has the format {format} and a version")))?;
    let [what, instead] = match version.cmp(&u64::from(current)) {
        std::cmp::Ordering::Equal => return Ok(()),
        std::cmp::Ordering::Less => earlier,
        std::cmp::Ordering::Greater => later,
    };
    Err(Error::Unsupported(format!("{what} (version {version}), and this one opens version {current} only. {instead}")))
}

/// Refuses a checkpoint that is not of this version.
pub(crate) fn check_project_version(checkpoint: &Value) -> Result<()> {
    check_version(checkpoint, PROJECT_FORMAT, PROJECT_VERSION, "not an AISlide project: a checkpoint", [
        ["PROJECT_FROM_EARLIER_VERSION: an earlier version of AISlide saved this project", "Instead, open the .pptx that was saved with it: it opens like any other presentation"],
        ["PROJECT_FROM_LATER_VERSION: a later version of AISlide saved this project", "Open it with that version, or open the .pptx that was saved with it"],
    ])
}

/// Refuses a copy of unsaved work that is not of this version.
pub(crate) fn check_session_version(envelope: &Value) -> Result<()> {
    check_version(envelope, SESSION_FORMAT, SESSION_VERSION, "not a copy of unsaved AISlide work: an envelope", [
        ["SESSION_FROM_EARLIER_VERSION: an earlier version of AISlide saved this copy of unsaved work", "Open the .pptx that was saved last, if there is one, or open the copy with the version that saved it. The copy is not changed"],
        ["SESSION_FROM_LATER_VERSION: a later version of AISlide saved this copy of unsaved work", "Open it with that version. The copy is not changed"],
    ])
}

pub fn open(base64: &str, checkpoint: Checkpoint) -> Result<Document> {
    check_project_version(&json!({"format":checkpoint.format,"version":checkpoint.version}))?;
    let bytes = STANDARD.decode(base64).map_err(|_| Error::Invalid("invalid project PPTX base64".into()))?;
    if digest(&bytes) != checkpoint.pptx_sha256 { return Err(Error::Conflict("PPTX does not match this checkpoint".into())); }
    verify(&checkpoint.document)?;
    Ok(checkpoint.document)
}

pub fn export_presentation(document: &Document) -> Result<Value> {
    let _keeping = crate::origin_cache::keeping();
    export_internal(verify(document)?, false)
}

pub(crate) fn export_presentation_verified(document: Verified<'_>) -> Result<Value> {
    export_internal(document, false)
}

/// The PPTX of a document that nobody has measured, with its record, and what there is to say about it. Like the low-level `export` of a deck it asks only whether the
/// structure is right: a text that does not fit, or that has a character without a glyph, is in the file as it is.
pub fn structural_bytes(document: &Document) -> Result<(Vec<u8>, Vec<String>)> {
    let _keeping = crate::origin_cache::keeping();
    saved(verify(document)?.document(), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::execute_request;

    /// `verify` as it was while it sealed a copy of the whole document. The tests below hold today's `verify` to its answers.
    fn verify_by_sealing_a_copy(document: &Document) -> Result<()> {
        crate::preflight::serialized_bytes(document, document.capacity_profile.limits().document_bytes, "complete document including immutable origin")?;
        crate::preflight::check_deck(&document.deck, document.capacity_profile, document.origin.is_some())?;
        let mut checked = document.clone(); seal(&mut checked)?;
        if checked.hash != document.hash { return Err(Error::Conflict("document content has changed outside a transaction".into())); }
        Ok(())
    }

    fn outcome<T>(result: Result<T>) -> std::result::Result<(), String> { result.map(|_| ()).map_err(|error| error.to_string()) }

    fn seals(run: impl FnOnce()) -> usize {
        SEALS.with(|count| count.set(0));
        run();
        SEALS.with(|count| count.get())
    }

    fn parsed(value: &Value) -> Document { serde_json::from_value(value.clone()).unwrap() }

    fn part_spec() -> Value {
        json!({"version":1,"preset":"list-horizontal/balanced","title":"Synthetic steps","subtitle":"Synthetic example","data":{"kind":"items","items":[{"label":"Check"},{"label":"Act"}]}})
    }

    /// Two slides, a managed part, a source with one binding, and the report it was compiled from.
    fn managed() -> Document {
        let source = execute_request(json!({"op":"ingest","input":{"name":"synthetic.csv","format":"csv","base64":STANDARD.encode("label,value\nAlpha,28\n")}})).unwrap();
        let mut deck = serde_json::to_value(crate::editing::create("fixture".into(), "Synthetic fixture".into()).unwrap().deck).unwrap();
        let mut second = deck["slides"][0].clone();
        second["id"] = json!("slide-2");
        second["elements"] = json!([{"type":"text","id":"text","x":20,"y":20,"width":600,"height":100,"text":"Alpha","font_size":28,"color":"202525","bold":false,"format":{}}]);
        deck["slides"].as_array_mut().unwrap().push(second);
        let binding = json!({"slide_id":"slide-2","element_id":"text","field":"/font_size","source_id":source["id"],"source_sha256":source["sha256"],"locator":source["tables"][0]["locators"][0][1],"raw_value":source["tables"][0]["rows"][0][1],"value":28,"transform":"strict_numeric","stale":false});
        let created = execute_request(json!({"op":"new_document","id":"fixture","deck":deck,"sources":[source],"bindings":[binding],"report":execute_request(json!({"op":"sample"})).unwrap()})).unwrap();
        let slide = created["deck"]["slides"][0]["id"].clone();
        let changed = execute_request(json!({"op":"apply_operations","document":created,"expected_revision":0,"expected_hash":created["hash"],"operations":[{"op":"add_part","slide_id":slide,"id":"steps","spec":part_spec()}]})).unwrap();
        parsed(&changed["document"])
    }


    /// The managed deck (without its sources) saved as a PPTX and opened again, so that the document carries the file as its origin.
    fn opened() -> Document {
        let mut generated = managed();
        generated.sources.clear(); generated.bindings.clear(); generated.report = None;
        seal(&mut generated).unwrap();
        let exported = export_presentation(&generated).unwrap();
        let bytes = STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap();
        let document = parsed(&open_presentation("fixture-opened".into(), bytes).unwrap()["document"]);
        assert!(document.origin.is_some() && !document.parts.is_empty());
        document
    }

    fn notes_edit(document: &Document) -> Vec<crate::authoring_batch::Operation> {
        serde_json::from_value(json!([{"op":"update_notes","slide_id":document.deck.slides[0].id,"notes":"A note for the count"}])).unwrap()
    }

    #[test]
    fn verify_answers_as_sealing_a_copy_did_for_sound_and_forged_documents() {
        let plain = crate::editing::create("plain".into(), "Plain".into()).unwrap();
        let managed = managed();
        let opened = opened();
        let mut stale_binding = managed.clone();
        if let crate::model::Element::Text { font_size, .. } = &mut stale_binding.deck.slides[1].elements[0] { *font_size = 30.0; }
        seal(&mut stale_binding).unwrap();
        assert!(stale_binding.bindings[0].stale);
        let mut cases: Vec<(String, Document)> = Vec::new();
        for (name, document) in [("plain", &plain), ("managed", &managed), ("opened", &opened), ("stale binding", &stale_binding)] {
            cases.push((name.into(), document.clone()));
            let forge = |label: &str, change: &dyn Fn(&mut Document)| { let mut forged = document.clone(); change(&mut forged); (format!("{name}: {label}"), forged) };
            cases.push(forge("another hash", &|document| document.hash = "0".repeat(64)));
            cases.push(forge("no hash", &|document| document.hash.clear()));
            cases.push(forge("notes changed", &|document| document.deck.slides[0].notes.push_str(" changed")));
            cases.push(forge("no identity", &|document| document.id.clear()));
            cases.push(forge("another version", &|document| document.version = 2));
            cases.push(forge("revision past the limit", &|document| document.revision = MAX_REVISION + 1));
            cases.push(forge("no slides", &|document| document.deck.slides.clear()));
            cases.push(forge("part marked stale", &|document| for part in &mut document.parts { part.stale = !part.stale; }));
            cases.push(forge("binding marked stale", &|document| for binding in &mut document.bindings { binding.stale = !binding.stale; }));
            cases.push(forge("part record of a missing element", &|document| for part in &mut document.parts { part.element_id = "missing".into(); }));
            cases.push(forge("binding to an unknown cell", &|document| for binding in &mut document.bindings { binding.locator = "Z99".into(); }));
            cases.push(forge("origin replaced", &|document| if let Some(origin) = &mut document.origin { origin.base64 = STANDARD.encode(b"not the verified package"); }));
            cases.push(forge("origin hash changed", &|document| if let Some(origin) = &mut document.origin { origin.sha256 = "0".repeat(64); }));
            cases.push(forge("origin kind changed", &|document| if let Some(origin) = &mut document.origin { origin.native = !origin.native; }));
        }
        let mut accepted = 0;
        for (name, document) in &cases {
            let expected = outcome(verify_by_sealing_a_copy(document));
            assert_eq!(outcome(verify(document)), expected, "{name}");
            accepted += usize::from(expected.is_ok());
        }
        // The four sound documents, and those whose stale marks alone were changed: the hash is of the marks as sealing sets them.
        assert!(accepted >= 4 && accepted < cases.len(), "{accepted} of {} accepted", cases.len());
        assert!(verify(&managed).is_ok() && verify(&opened).is_ok());
    }

    #[test]
    fn the_sealed_form_that_verify_counts_is_the_document_byte_for_byte() {
        for document in [crate::editing::create("plain".into(), "Plain".into()).unwrap(), managed(), opened()] {
            let sealed = sealed_form(&document, &document.hash, &document.parts, &document.bindings);
            assert_eq!(serde_json::to_vec(&sealed).unwrap(), serde_json::to_vec(&document).unwrap());
            let content: Content = serde_json::from_value(serde_json::to_value(content_ref(&document)).unwrap()).unwrap();
            assert_eq!(serde_json::to_vec(&content).unwrap(), serde_json::to_vec(&content_ref(&document)).unwrap());
        }
    }

    /// A PNG of noise, which does not compress, so that its size follows its dimensions.
    fn noise_picture(id: &str, width: u32, height: u32, seed: u32) -> crate::model::Element {
        let mut state = seed;
        let pixels = image::RgbaImage::from_fn(width, height, |_, _| {
            let mut channel = || { state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (state >> 24) as u8 };
            image::Rgba([channel(), channel(), channel(), 255])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
        crate::media::create_picture(id, STANDARD.encode(png.into_inner()), "image/png", "Synthetic noise").unwrap()
    }

    #[test]
    fn a_forged_document_whose_sealed_form_is_too_large_is_refused_for_its_size() {
        // The legacy profile allows 2 MiB. The document is filled to just under it; then it is given the short hash of a forgery and notes that
        // put its sealed form, with a hash of 64 characters, over the limit while the document as sent still fits.
        let profile = crate::limits::CapacityProfile::Legacy;
        let limit = profile.limits().document_bytes;
        let mut deck = crate::editing::create("large".into(), "Large".into()).unwrap().deck;
        deck.slides[0].elements.push(noise_picture("noise-1", 512, 500, 1));
        deck.slides[0].elements.push(noise_picture("noise-2", 512, 260, 2));
        let mut document = create_with_profile("large".into(), deck, Vec::new(), Vec::new(), None, profile).unwrap();
        let size = |document: &Document| serde_json::to_vec(document).unwrap().len();
        // Notes hold at most 8000 characters a slide, so slides of notes take up most of the room that the pictures leave.
        while limit - size(&document) >= 7000 {
            let mut slide = document.deck.slides[0].clone();
            slide.id = format!("filler-{}", document.deck.slides.len());
            slide.elements.clear();
            slide.notes = "n".repeat((limit - size(&document) - 2000).min(7000));
            document.deck.slides.push(slide);
            seal(&mut document).unwrap();
        }
        let room = limit - size(&document);
        assert!((100..7000).contains(&room), "the fixture leaves {room} bytes");
        document.deck.slides[0].notes = "n".repeat(room + 10);
        document.hash.clear();
        assert_eq!(size(&document), limit - 54);
        let expected = outcome(verify_by_sealing_a_copy(&document));
        assert!(expected.as_ref().is_err_and(|error| error.ends_with(&format!("complete document including immutable origin exceeds {limit} bytes"))), "{expected:?}");
        assert_eq!(outcome(verify(&document)), expected);
        // With notes that leave the sealed form within the limit, the same forgery is refused for its hash.
        document.deck.slides[0].notes = "n".repeat(room - 20);
        assert_eq!(outcome(verify(&document)), outcome(verify_by_sealing_a_copy(&document)));
        assert!(verify(&document).unwrap_err().to_string().contains("changed outside a transaction"));
    }

    #[test]
    fn a_created_document_is_edited_without_a_second_pass_and_to_the_same_result() {
        let deck = managed().deck;
        let patch = |document: &Document| Transaction { expected_revision: document.revision, expected_hash: document.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Patched"}])).unwrap() };
        let created = create("sealed".into(), deck.clone(), Vec::new(), Vec::new(), None).unwrap();
        let expected = serde_json::to_vec(&transact(&created, patch(&created)).unwrap()).unwrap();
        let mut result = None;
        assert_eq!(seals(|| {
            let sealed = create_sealed("sealed".into(), deck.clone(), Vec::new(), Vec::new(), None).unwrap();
            // What a seal leaves is what `verify` accepts.
            assert_eq!(outcome(verify_by_sealing_a_copy(sealed.verified().document())), Ok(()));
            result = Some(transact_verified(sealed.verified(), patch(sealed.verified().document())).unwrap());
        }), 3, "the creation, the check of this test and the result");
        assert_eq!(serde_json::to_vec(&result.unwrap()).unwrap(), expected);
        // Guided creation seals the deck it built and the document with its parts and its creation record.
        let input: crate::guided::GuidedInput = serde_json::from_value(json!({"version":1,"profile_id":"status-report","title":"Source-bound briefing","audience":"Decision owners","purpose":"Choose the first remediation step","governing_message":"We should prioritize the highest measured exposure.","language":"en","evidence":[{"id":"source-a","kind":"source","reference":"Provided synthetic test fixture, not factual business data","statement":"The fixture values are 12 and 24."}],"slides":[{"id":"evidence-slide","section":"Exposure","headline":"We should prioritize the larger exposure because it doubles the baseline.","sentence_form":"causal","pattern_id":"native-part","question":"Which exposure should be addressed first?","parent_message":"governing","transition":"because","parallel_basis":"exposure","part":{"version":1,"preset":"horizontal-bar-graph/labeled","title":"Exposure by area","subtitle":"Synthetic test fixture / units","data":{"kind":"chart","categories":["Baseline","Priority"],"series":[{"name":"Units","values":[12,24]}],"x_axis":"Units","y_axis":"Area"}},"support":[{"clause":"We should prioritize the larger exposure because it doubles the baseline.","body_paths":["/data/series/0/values"],"evidence_ids":["source-a"]}],"numbers":[{"path":"/data/series/0/values/0","value":12,"evidence_id":"source-a"},{"path":"/data/series/0/values/1","value":24,"evidence_id":"source-a"}]}]})).unwrap();
        let mut created = None;
        assert_eq!(seals(|| created = Some(crate::guided::create("guided", &input).unwrap())), 2, "guided creation");
        let document = parsed(&created.unwrap()["document"]);
        assert!(!document.parts.is_empty());
        assert_eq!(outcome(verify(&document)), Ok(()));
    }

    /// The first slide has a title and a text of a presentation made in PowerPoint: their styles stand in the text styles of the master.
    fn styled_by_its_master() -> Vec<u8> {
        let bytes = STANDARD.decode(export_presentation(&crate::editing::create("styles".into(), "Styles".into()).unwrap()).unwrap()["base64"].as_str().unwrap()).unwrap();
        let mut package = crate::package::Package::open(bytes).unwrap();
        let mut replace = |path: &str, from: &str, to: &str, value: &str| {
            let xml = package.text(path).unwrap().to_owned();
            let start = xml.find(from).unwrap() + from.len();
            let end = start + xml[start..].find(to).unwrap();
            package.replace_part(path, format!("{}{value}{}", &xml[..start], &xml[end..]).into_bytes()).unwrap();
        };
        replace("ppt/slideMasters/slideMaster1.xml", "<p:txStyles>", "</p:txStyles>", r#"<p:titleStyle><a:lvl1pPr algn="ctr"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:defRPr sz="4400"/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="228600" indent="-228600"><a:buChar char="•"/><a:defRPr sz="2800"/></a:lvl1pPr></p:bodyStyle><p:otherStyle/>"#);
        let shape = |id: u32, kind: &str, y: u32, text: &str| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{kind}"/><p:cNvSpPr/><p:nvPr><p:ph type="{kind}" idx="{id}"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="600000" y="{y}"/><a:ext cx="9000000" cy="1500000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#);
        replace("ppt/slides/slide1.xml", "</p:grpSpPr>", "</p:spTree>", &(shape(2, "title", 300_000, "Heading") + &shape(3, "body", 2_400_000, "Item")));
        // The record of AISlide in the file names the shapes that the slide had. Saved again, it names these.
        let document = parsed(&open_presentation("styles".into(), package.save().unwrap()).unwrap()["document"]);
        STANDARD.decode(export_presentation(&document).unwrap()["base64"].as_str().unwrap()).unwrap()
    }

    /// The document that a version without these styles made of a file, with an edit of its own.
    fn opened_before(bytes: &[u8], edit: impl FnOnce(&mut Deck)) -> Document {
        let mut document = parsed(&open_presentation("before".into(), bytes.to_vec()).unwrap()["document"]);
        document.origin.as_mut().unwrap().reading = 1;
        document.deck = crate::native::read_first(&crate::package::Package::open(bytes.to_vec()).unwrap()).unwrap().deck;
        edit(&mut document.deck);
        seal(&mut document).unwrap();
        document
    }

    /// A version that did not know whether a layout hides the shapes of its master opened a file without a word about it. The first setting of this kind leaves the others as the file has them.
    #[test]
    fn one_layout_that_hides_its_master_leaves_the_others_as_they_were() {
        let made = parsed(&crate::execute_request(json!({"op":"create_presentation","id":"flag","title":"Flag","setup":{"design_preset":"trust"}})).unwrap());
        let bytes = |document: &Document| STANDARD.decode(export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap();
        let hiding = |document: &Document| document.deck.design.as_ref().unwrap().layouts.iter().filter(|layout| layout.hides_master()).map(|layout| layout.id.clone()).collect::<Vec<_>>();
        let reopened = |document: &Document| hiding(&parsed(&open_presentation("again".into(), bytes(document)).unwrap()["document"]));
        let mut old = parsed(&open_presentation("old".into(), bytes(&made)).unwrap()["document"]);
        for layout in &mut old.deck.design.as_mut().unwrap().layouts { layout.hide_master_graphics = None; }
        seal(&mut old).unwrap();
        let usual = ["preset-cover", "preset-section", "preset-statement"];
        assert_eq!((hiding(&old).len(), reopened(&old)), (0, usual.map(str::to_owned).to_vec()));
        let at = old.deck.design.as_ref().unwrap().layouts.iter().position(|layout| layout.id == "preset-blank").unwrap();
        let hide = Transaction { expected_revision: old.revision, expected_hash: old.hash.clone(), operations: serde_json::from_value(json!([{"op":"add","path":format!("/deck/design/layouts/{at}/hide_master_graphics"),"value":true}])).unwrap() };
        let edited = transact(&old, hide).unwrap();
        let expected = ["preset-blank"].into_iter().chain(usual).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!((hiding(&edited.document), reopened(&edited.document)), (expected.clone(), expected));
        let undone = undo(&edited.document, edited.document.revision, edited.receipt.clone().unwrap()).unwrap().document;
        assert_eq!((hiding(&undone).len(), reopened(&undone)), (0, usual.map(str::to_owned).to_vec()), "an undo leaves the document as it was");
    }

    fn texts(deck: &Deck) -> Vec<(f64, bool, crate::model::TextFormat)> {
        crate::model::element_list(&deck.slides[0].elements).into_iter().map(|element| match element { crate::model::Element::Text { font_size, bold, format, .. } => (*font_size, *bold, format.clone()), other => panic!("{other:?}") }).collect()
    }

    fn slide_xml(document: &Document) -> String {
        let bytes = STANDARD.decode(export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap();
        crate::package::Package::open(bytes).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned()
    }

    /// An edit that an earlier version made in such a text: it wrote the paragraph with its whole style.
    fn make_bold(deck: &mut Deck) { if let crate::model::Element::Text { format, .. } = &mut deck.slides[0].elements[0] { format.paragraphs[0].runs[0].style.bold = Some(true); } }

    /// The parts of a file that another one has differently.
    fn changed_parts(before: &[u8], after: &[u8]) -> Vec<String> {
        let [before, after] = [before, after].map(|bytes| crate::package::Package::open(bytes.to_vec()).unwrap());
        before.part_names().union(&after.part_names()).filter(|name| before.part(name).ok() != after.part(name).ok()).map(|name| (*name).to_owned()).collect()
    }

    /// Issue #168: a document that carries a file and what an earlier version read from it shows its texts in 18 pt. That is no edit.
    #[test]
    fn a_document_of_an_earlier_version_keeps_the_styles_of_its_file() {
        let bytes = styled_by_its_master();
        let current = parsed(&open_presentation("before".into(), bytes.clone()).unwrap()["document"]);
        assert_eq!(texts(&current.deck).iter().map(|(size, _, format)| (*size, format.alignment, format.bullet)).collect::<Vec<_>>(), [(4400.0 / 75.0, crate::model::TextAlign::Center, crate::model::Bullet::None), (2800.0 / 75.0, crate::model::TextAlign::Left, crate::model::Bullet::Bullet)]);
        assert_eq!(current.origin.as_ref().unwrap().reading, 2);

        let older = opened_before(&bytes, |_| {});
        assert_eq!(texts(&older.deck).iter().map(|(size, ..)| *size).collect::<Vec<_>>(), [24.0, 24.0]);
        verify(&older).unwrap();
        // The mark is a part of the document only where it says something, so that the hash of an older document stays what it was.
        assert!(!serde_json::to_string(&older).unwrap().contains("reading"));
        let saved = STANDARD.decode(export_presentation(&older).unwrap()["base64"].as_str().unwrap()).unwrap();
        assert_eq!(changed_parts(&bytes, &saved), Vec::<String>::new());
        assert!(saved == bytes);

        // An edit that the earlier version made, and one that is made now: each is all that the file gets.
        let source = crate::package::Package::open(bytes.clone()).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
        let expected = source.replacen(r#"<a:rPr lang="en-US"/>"#, r#"<a:rPr lang="en-US" b="1"/>"#, 1);
        let edited = opened_before(&bytes, make_bold);
        verify(&edited).unwrap();
        assert_eq!(slide_xml(&edited), expected);
        let id = older.deck.slides[0].elements[0].bounds().0.to_owned();
        let operations: Vec<crate::authoring_batch::Operation> = serde_json::from_value(json!([{"op":"set_text_style","slide_id":older.deck.slides[0].id,"ids":[id],"style":{"bold":true}}])).unwrap();
        let bold = crate::authoring_batch::apply_operations(&older, older.revision, &older.hash, &operations).unwrap().document;
        assert_eq!(slide_xml(&bold), expected);
        assert_eq!(slide_xml(&undo(&bold, bold.revision, crate::authoring_batch::apply_operations(&older, older.revision, &older.hash, &operations).unwrap().receipt.unwrap()).unwrap().document), source);
    }

    /// What PowerPoint has given the words of such a document stays, in a text with the look of its master and in one with a list of its own: the file gets
    /// the size of the letters and nothing else.
    #[test]
    fn a_document_of_an_earlier_version_takes_edits_of_words_that_powerpoint_has_formatted() {
        let own = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="own"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="600000" y="4200000"/><a:ext cx="9000000" cy="1500000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr marL="800100" lvl="1" indent="-342900"><a:buChar char="•"/></a:pPr><a:r><a:rPr lang="en-US" spc="300"/><a:t>Listed</a:t></a:r></a:p></p:txBody></p:sp>"#;
        let mut package = crate::package::Package::open(styled_by_its_master()).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen(r#"<a:rPr lang="en-US"/>"#, r#"<a:rPr lang="en-US" spc="300"/>"#, 1).replacen("</p:spTree>", &format!("{own}</p:spTree>"), 1);
        package.replace_part("ppt/slides/slide1.xml", xml.clone().into_bytes()).unwrap();
        let bytes = package.save().unwrap();
        let older = opened_before(&bytes, |_| {});
        assert_eq!(slide_xml(&older), xml);
        let current = parsed(&open_presentation("before".into(), bytes).unwrap()["document"]);
        for document in [older, current] {
            let slide = &document.deck.slides[0];
            let ids: Vec<_> = [0, 2].map(|index| slide.elements[index].bounds().0.to_owned()).to_vec();
            let operations: Vec<crate::authoring_batch::Operation> = serde_json::from_value(json!([{"op":"set_text_style","slide_id":slide.id,"ids":ids,"style":{"font_size":30}}])).unwrap();
            let larger = crate::authoring_batch::apply_operations(&document, document.revision, &document.hash, &operations).unwrap().document;
            assert_eq!(slide_xml(&larger), xml.replace(r#" spc="300"/>"#, r#" spc="300" sz="2250"/>"#), "reading {}", document.origin.unwrap().reading);
        }
    }

    /// Somebody has struck a word of a table through in PowerPoint, which the deck does not have. An earlier version wrote the cells of a table where they
    /// stood, and in its document other words can stand there now. In a document that is made today the mark goes with its word.
    #[test]
    fn a_document_of_an_earlier_version_keeps_its_edits_of_a_table_that_powerpoint_has_marked() {
        use crate::model::Element;
        let bytes = {
            let mut document = crate::editing::create("table".into(), "Table".into()).unwrap();
            let rows = [["Item", "Price"], ["Pear", "2"], ["Plum", "3"]].map(|row| row.map(str::to_owned).to_vec()).to_vec();
            document.deck.slides[0].elements = vec![Element::Table { id: "table".into(), x: 40.0, y: 100.0, width: 600.0, height: 180.0, rows, font_size: 18.0, format: Default::default() }];
            seal(&mut document).unwrap();
            let mut package = crate::package::Package::open(STANDARD.decode(export_presentation(&document).unwrap()["base64"].as_str().unwrap()).unwrap()).unwrap();
            let mut xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
            let place = xml[..xml.find("<a:t>Pear").unwrap()].rfind("<a:rPr").unwrap() + "<a:rPr".len();
            xml.insert_str(place, r#" strike="sngStrike""#);
            package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
            package.save().unwrap()
        };
        let sort = |deck: &mut Deck| match &mut deck.slides[0].elements[0] { Element::Table { rows, .. } => rows.swap(1, 2), other => panic!("{other:?}") };
        let struck = |document: &Document| { let xml = slide_xml(document); let rest = &xml[xml.find("strike=").unwrap()..]; rest[..rest.find("</a:t>").unwrap()].rsplit('>').next().unwrap().to_owned() };
        let older = opened_before(&bytes, sort);
        verify(&older).unwrap();
        let mut current = parsed(&open_presentation("before".into(), bytes).unwrap()["document"]);
        assert_eq!(current.origin.as_ref().unwrap().reading, 2);
        sort(&mut current.deck);
        seal(&mut current).unwrap();
        assert_eq!((struck(&older), struck(&current)), ("Plum".into(), "Pear".into()));
    }

    /// A text of the first reading that is scaled with its frame beside a new group, and whose insets the document left as they were, is saved as it is.
    #[test]
    fn a_document_of_the_first_reading_keeps_a_scaled_text_beside_a_new_group() {
        use crate::model::Element;
        const SIZED: &str = r#"<p:txBody><a:bodyPr lIns="95250" tIns="38100" rIns="95250" bIns="38100"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="2400"/><a:t>Words</a:t></a:r></a:p></p:txBody>"#;
        let look = r#"<a:solidFill><a:srgbClr val="DDEEFF"/></a:solidFill>"#;
        // Its color has more to it than the model knows, so the outline cannot be written anew, only its width.
        let outlined = format!(r#"{look}<a:ln w="19050" algn="ctr"><a:solidFill><a:schemeClr val="accent1"><a:lumOff val="0"/></a:schemeClr></a:solidFill></a:ln>"#);
        let bytes = drawn(&(boxed(2, "", "rect", &outlined, "", SIZED) + &boxed(3, r#" txBox="1""#, "rect", "", "", SIZED) + &boxed(4, "", "roundRect", look, "", WORDS) + &boxed(5, "", "ellipse", look, "", WORDS)), &[]);
        let document = opened_before(&bytes, |deck| {
            let elements = &mut deck.slides[0].elements;
            assert!(matches!(&elements[..2], [Element::Shape { .. }, Element::Text { .. }]), "{elements:?}");
            for element in &mut elements[..2] {
                let (Element::Shape { width, height, font_size, format, .. } | Element::Text { width, height, font_size, format, .. }) = element else { panic!() };
                (*width, *height, *font_size) = (*width * 0.5, *height * 0.5, *font_size * 0.5);
                for size in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter_map(|run| run.style.font_size.as_mut()) { *size *= 0.5; }
                if let Element::Shape { stroke_width, .. } = element { *stroke_width *= 0.5; }
            }
            let mut children = elements.split_off(2);
            for child in &mut children { if let Element::Shape { x, y, .. } = child { (*x, *y) = (0.0, 0.0); } }
            elements.push(Element::Group { id: "group".into(), x: 100.0, y: 100.0, width: 200.0, height: 100.0, view_width: 200.0, view_height: 100.0, children, visual: None });
        });
        verify(&document).unwrap();
        let saved = STANDARD.decode(export_presentation(&document).unwrap()["base64"].as_str().unwrap()).unwrap();
        let file = crate::native::read_first(&crate::package::Package::open(saved).unwrap()).unwrap().deck;
        assert_eq!(rounded(json!(file.slides[0].elements[..2])), rounded(json!(document.deck.slides[0].elements[..2])));
    }

    /// What is scaled beside a new group is written in the XML of its file by the rules of the model: a line stops at the widths that it can have, and the room of
    /// a bullet and the tabs go with the letters, not with the width of the frame.
    #[test]
    fn a_document_of_the_first_reading_scales_lines_and_indents_as_the_model_does() {
        use crate::model::Element;
        let look = r#"<a:solidFill><a:srgbClr val="DDEEFF"/></a:solidFill>"#;
        let line = |width: u32| format!(r#"<a:ln w="{width}"><a:solidFill><a:srgbClr val="123456"/></a:solidFill></a:ln>"#);
        let indented = r#"<a:pPr marL="190500" indent="-190500"><a:tabLst><a:tab pos="381000" algn="l"/></a:tabLst></a:pPr>"#;
        let words = format!(r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p>{indented}<a:r><a:rPr lang="en-US" sz="2400"/><a:t>Words</a:t></a:r></a:p></p:txBody>"#);
        let connector = format!(r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="3" name="Line 3"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom>{}</p:spPr></p:cxnSp>"#, line(9_525));
        let bytes = drawn(&(boxed(2, "", "rect", &format!("{look}{}", line(95_250)), "", &words) + &connector + &boxed(4, r#" txBox="1""#, "rect", "", "", &words) + &boxed(5, "", "roundRect", look, "", WORDS) + &boxed(6, "", "ellipse", look, "", WORDS)), &[]);
        let document = opened_before(&bytes, |deck| {
            let elements = &mut deck.slides[0].elements;
            assert!(matches!(&elements[..3], [Element::Shape { .. }, Element::Connector { .. }, Element::Text { .. }]), "{elements:?}");
            for (element, scale) in elements.iter_mut().zip([[3.0, 3.0], [0.4, 0.4], [2.0, 1.0]]) {
                let (_, x, y, ..) = element.bounds();
                crate::selection::transform(element, [x, y], [x, y], scale).unwrap();
            }
            assert!(matches!(&elements[..2], [Element::Shape { stroke_width: thick, .. }, Element::Connector { stroke_width: thin, .. }] if (*thick, *thin) == (20.0, 0.5)), "{elements:?}");
            let mut children = elements.split_off(3);
            for child in &mut children { if let Element::Shape { x, y, .. } = child { (*x, *y) = (0.0, 0.0); } }
            elements.push(Element::Group { id: "group".into(), x: 100.0, y: 100.0, width: 200.0, height: 100.0, view_width: 200.0, view_height: 100.0, children, visual: None });
        });
        verify(&document).unwrap();
        let xml = slide_xml(&document);
        for written in [line(190_500), line(4_763), indented.to_owned()] { assert!(xml.contains(&written), "{written}\n{xml}"); }
    }

    /// An earlier version read a color of a theme without what the file changes of it, and left the change with a new color. The old color is
    /// no edit now, and a new color takes the place of the whole one.
    #[test]
    fn a_document_of_an_earlier_version_keeps_the_changed_colors_of_its_theme() {
        const THEME: &str = "ppt/theme/theme1.xml";
        let stated = r#"<a:srgbClr val="FF0000"><a:lumMod val="50000"/></a:srgbClr>"#;
        let bytes = drawn(&boxed(2, "", "rect", "", "", WORDS), &[(THEME, "<a:accent1>", "</a:accent1>", stated)]);
        let accent = |document: &Document| (document.deck.design.as_ref().unwrap().theme.colors["accent1"].clone(), document.origin.as_ref().unwrap().reading);
        let (current, older) = (parsed(&open_presentation("before".into(), bytes.clone()).unwrap()["document"]), opened_before(&bytes, |_| {}));
        assert_eq!([accent(&current), accent(&older)], [("800000".into(), 2), ("FF0000".into(), 1)]);
        let written = |document: &Document| STANDARD.decode(export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap();
        let slot = |bytes: &[u8]| { let package = crate::package::Package::open(bytes.to_vec()).unwrap(); let xml = package.text(THEME).unwrap(); xml.split_once("<a:accent1>").unwrap().1.split_once("</a:accent1>").unwrap().0.to_owned() };
        for document in [&current, &older] {
            verify(document).unwrap();
            assert_eq!(changed_parts(&bytes, &written(document)).into_iter().filter(|name| !name.starts_with("customXml/")).collect::<Vec<_>>(), Vec::<String>::new());
            let recolored = |name: &str| {
                let operations = serde_json::from_value(json!([{"op":"replace","path":format!("/deck/design/theme/colors/{name}"),"value":"123456"}])).unwrap();
                let edited = transact(document, Transaction { expected_revision: document.revision, expected_hash: document.hash.clone(), operations }).unwrap().document;
                verify(&edited).unwrap();
                slot(&written(&edited))
            };
            assert_eq!(recolored("accent2"), stated);
            assert_eq!(recolored("accent1"), format!("<a:srgbClr xmlns:a=\"{}\" val=\"123456\"/>", crate::native::A));
        }
    }

    /// Files whose first slide has these shapes, each made of the same export with other parts replaced.
    fn drawn(shapes: &str, parts: &[(&str, &str, &str, &str)]) -> Vec<u8> {
        static EXPORT: std::sync::OnceLock<crate::package::Package> = std::sync::OnceLock::new();
        let mut package = EXPORT.get_or_init(|| crate::package::Package::open(STANDARD.decode(export_presentation(&crate::editing::create("looks".into(), "Looks".into()).unwrap()).unwrap()["base64"].as_str().unwrap()).unwrap()).unwrap()).clone();
        for (path, from, to, value) in [("ppt/slides/slide1.xml", "</p:grpSpPr>", "</p:spTree>", shapes)].iter().chain(parts) {
            let xml = package.text(path).unwrap().to_owned();
            let start = xml.find(from).unwrap_or_else(|| panic!("{path}: {from}")) + from.len();
            let end = start + xml[start..].find(to).unwrap_or_else(|| panic!("{path}: {to}"));
            package.replace_part(path, format!("{}{value}{}", &xml[..start], &xml[end..]).into_bytes()).unwrap();
        }
        package.save().unwrap()
    }

    const STYLE: &str = r#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#;
    fn boxed(id: u32, kind: &str, geometry: &str, look: &str, style: &str, body: &str) -> String {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr{kind}/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/></a:xfrm><a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom>{look}</p:spPr>{style}{body}</p:sp>"#)
    }
    const WORDS: &str = r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Words</a:t></a:r></a:p></p:txBody>"#;

    /// Issues #171, #172 and #173: an earlier version read a shape without a fill of its own as a white one, a background by reference as white,
    /// and a page of 10 inches as one of 1280 px. Its documents go on that way: they verify, they are saved as they were and edited as before.
    #[test]
    fn a_document_of_an_earlier_version_keeps_its_shapes_its_background_and_its_page() {
        // The theme of AISlide has white fills for every style. Those of PowerPoint start with the color that a shape or a background names.
        let plain = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#.repeat(3);
        let bytes = drawn(&(boxed(2, "", "roundRect", "", STYLE, WORDS) + &boxed(3, "", "rect", r#"<a:solidFill><a:schemeClr val="accent1"><a:lumMod val="50000"/></a:schemeClr></a:solidFill>"#, "", "")), &[
            ("ppt/theme/theme1.xml", "<a:fillStyleLst>", "</a:fillStyleLst>", &plain), ("ppt/theme/theme1.xml", "<a:bgFillStyleLst>", "</a:bgFillStyleLst>", &plain),
            ("ppt/presentation.xml", "<p:sldSz ", "/>", r#"cx="9144000" cy="5143500""#),
            ("ppt/slideMasters/slideMaster1.xml", "<p:bg>", "</p:bg>", r#"<p:bgRef idx="1001"><a:schemeClr val="accent1"/></p:bgRef>"#),
        ]);
        let current = parsed(&open_presentation("before".into(), bytes.clone()).unwrap()["document"]);
        let older = opened_before(&bytes, |_| {});
        assert_eq!(((current.origin.as_ref().unwrap().reading, current.deck.width, current.deck.height), (older.deck.width, older.deck.height)), ((2, 960, 540), (1280, 720)));
        let fills = |document: &Document| document.deck.slides[0].elements.iter().map(|element| match element { crate::model::Element::Shape { fill, .. } | crate::model::Element::Rect { fill, .. } => fill.clone(), _ => String::new() }).collect::<Vec<_>>();
        assert_eq!(fills(&current)[0], "@accent1");
        assert_ne!(fills(&current), fills(&older));
        assert_ne!(current.deck.design.as_ref().unwrap().masters[0].background, older.deck.design.as_ref().unwrap().masters[0].background);
        for document in [&current, &older] {
            verify(document).unwrap();
            // The record of the export that the file was made from no longer fits it, and is written anew.
            let saved = STANDARD.decode(export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap();
            assert_eq!(changed_parts(&bytes, &saved).into_iter().filter(|name| !name.starts_with("customXml/")).collect::<Vec<_>>(), Vec::<String>::new());
        }
        // An edit is saved against the reading that the document has, and shows in it when the file is read that way again. The earlier version
        // refused another fill where the file has a changed color, and still does.
        let slide = &current.deck.slides[0].id;
        let fill = json!([{"op":"set_surface","slide_id":slide,"ids":["Shape 3"],"surface":{"fill":"C00000"}}]);
        let place = json!([{"op":"set_frame","slide_id":slide,"id":"Shape 3","frame":{"x":200,"y":100,"width":300,"height":100}}]);
        let apply = |document: &Document, operations: &serde_json::Value| crate::authoring_batch::apply_operations(document, document.revision, &document.hash, &serde_json::from_value::<Vec<crate::authoring_batch::Operation>>(operations.clone()).unwrap());
        assert!(matches!(apply(&older, &fill), Err(Error::Unsupported(_))));
        for (document, operations, written) in [(&current, &fill, r#"<a:srgbClr val="C00000"/></a:solidFill>"#), (&older, &place, r#"<a:off x="1428750" y="714375"/><a:ext cx="2143125" cy="714375"/>"#)] {
            let edited = apply(document, operations).unwrap().document;
            verify(&edited).unwrap();
            let saved = STANDARD.decode(export_presentation(&edited).unwrap()["base64"].as_str().unwrap()).unwrap();
            assert_eq!(changed_parts(&bytes, &saved).into_iter().filter(|name| !name.starts_with("customXml/")).collect::<Vec<_>>(), ["ppt/slides/slide1.xml"]);
            let package = crate::package::Package::open(saved).unwrap();
            assert!(package.text("ppt/slides/slide1.xml").unwrap().contains(written));
            let again = if document.origin.as_ref().unwrap().reading == 2 { crate::native::read(&package) } else { crate::native::read_first(&package) }.unwrap().deck;
            assert_eq!(rounded(json!(again.slides[0].elements)), rounded(json!(edited.deck.slides[0].elements)));
        }
    }

    /// A group on the first slide whose frame has 200 by 100 pixels, and which measures its two objects in a size of its own.
    fn grouped(inside: &str) -> Vec<u8> {
        let place = |id: u32, frame: &str| boxed(id, "", "roundRect", "", "", WORDS).replace(r#"<a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/>"#, frame);
        drawn(&format!(r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="Pair"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/>{inside}</a:xfrm></p:grpSpPr>{}{}</p:grpSp>"#,
            place(2, r#"<a:off x="0" y="0"/><a:ext cx="952500" cy="476250"/>"#), place(3, r#"<a:off x="952500" y="476250"/><a:ext cx="952500" cy="476250"/>"#)), &[])
    }

    /// PowerPoint leaves a group that it resized the size within itself that it had before. An earlier version took both sizes over and drew the group
    /// scaled with its texts. Its documents go on that way: they verify, they are saved as they were, and an edit in the group is measured as before.
    #[test]
    fn a_document_of_an_earlier_version_keeps_the_size_of_its_groups() {
        let bytes = grouped(r#"<a:chOff x="0" y="0"/><a:chExt cx="3810000" cy="1905000"/>"#);
        let current = parsed(&open_presentation("before".into(), bytes.clone()).unwrap()["document"]);
        let older = opened_before(&bytes, |_| {});
        let frames = |document: &Document| {
            let crate::model::Element::Group { width, height, view_width, view_height, children, .. } = &document.deck.slides[0].elements[0] else { panic!("{:?}", document.deck.slides[0].elements) };
            let (_, x, y, across, down) = children[1].bounds();
            json!([[width, height], [view_width, view_height], [x, y, across, down]])
        };
        assert_eq!(rounded(frames(&current)), json!([[200.0, 100.0], [200.0, 100.0], [50.0, 25.0, 50.0, 25.0]]));
        assert_eq!(rounded(frames(&older)), json!([[200.0, 100.0], [400.0, 200.0], [100.0, 50.0, 100.0, 50.0]]));
        assert_eq!((current.origin.as_ref().unwrap().reading, older.origin.as_ref().unwrap().reading), (2, 1));
        let slide = &current.deck.slides[0].id;
        let apply = |document: &Document, operations: serde_json::Value| crate::authoring_batch::apply_operations(document, document.revision, &document.hash, &serde_json::from_value::<Vec<crate::authoring_batch::Operation>>(operations).unwrap()).unwrap().document;
        let again = |document: &Document| {
            let package = crate::package::Package::open(STANDARD.decode(export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap()).unwrap();
            let deck = if document.origin.as_ref().unwrap().reading == 2 { crate::native::read(&package) } else { crate::native::read_first(&package) }.unwrap().deck;
            let [file, deck] = [&deck, &document.deck].map(|deck| rounded(json!(deck.slides[0].elements)));
            assert!(near(&file, &deck), "{file}\n{deck}");
        };
        for (document, scale) in [(&current, 0.5), (&older, 1.0)] {
            verify(document).unwrap();
            let saved = STANDARD.decode(export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap();
            assert_eq!(changed_parts(&bytes, &saved).into_iter().filter(|name| !name.starts_with("customXml/")).collect::<Vec<_>>(), Vec::<String>::new());
            // The same place in the group, in the pixels of each document.
            let edited = apply(document, json!([{"op":"set_frame","slide_id":slide,"id":"Shape 3","frame":{"x":240.0*scale,"y":80.0*scale,"width":120.0*scale,"height":100.0*scale}}]));
            verify(&edited).unwrap();
            assert!(slide_xml(&edited).contains(r#"<a:off x="2286000" y="762000"/><a:ext cx="1143000" cy="952500"/>"#), "{}", slide_xml(&edited));
            assert!(slide_xml(&edited).contains(r#"<a:chExt cx="3810000" cy="1905000"/>"#));
            again(&edited);
            // A frame alone, as Studio changes it: what is in the group goes with it, as the document has it.
            let operations = serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/elements/0/width","value":160.0},{"op":"replace","path":"/deck/slides/0/elements/0/height","value":80.0}])).unwrap();
            let dragged = transact(document, Transaction { expected_revision: document.revision, expected_hash: document.hash.clone(), operations }).unwrap();
            assert_eq!(rounded(frames(&dragged.document)), json!([[160.0, 80.0], [160.0, 80.0], [40.0, 20.0, 40.0, 20.0]]));
            verify(&dragged.document).unwrap();
            again(&dragged.document);
            assert_eq!(slide_xml(&undo(&dragged.document, dragged.document.revision, dragged.receipt.clone().unwrap()).unwrap().document), slide_xml(document));
        }
    }

    /// Two boxes in a group, of which one stands on its side at the left edge: it reaches over the edge as it stands upright. Turned by 84 degrees, it
    /// covers a little more than the group as well. `beside` stands before the group.
    fn sideways(degrees: u32) -> Vec<u8> { sideways_beside(degrees, "") }
    fn sideways_beside(degrees: u32, beside: &str) -> Vec<u8> {
        let place = |id: u32, frame: &str| boxed(id, "", "roundRect", "", "", WORDS).replace(r#"<a:xfrm><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/>"#, frame);
        let group = format!(r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="Pair"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/><a:chOff x="0" y="0"/><a:chExt cx="1905000" cy="952500"/></a:xfrm></p:grpSpPr>{}{}</p:grpSp>"#,
            place(2, &format!(r#"<a:xfrm rot="{}"><a:off x="-285750" y="285750"/><a:ext cx="952500" cy="381000"/>"#, degrees * 60_000)), place(3, r#"<a:xfrm><a:off x="952500" y="476250"/><a:ext cx="952500" cy="476250"/>"#));
        drawn(&(beside.to_owned() + &group + &boxed(4, "", "roundRect", "", "", WORDS).replace(r#"<a:off x="952500" y="952500"/>"#, r#"<a:off x="952500" y="3810000"/>"#)), &[])
    }

    /// A file of AISlide whose title follows its layout as a whole, with `value` in place of `from` in the XML of the slide.
    fn following(from: &str, value: &str) -> Vec<u8> {
        let deck = crate::design::assign_layout(crate::editing::create("follows".into(), "Follows".into()).unwrap().deck, "slide-1", "title-content").unwrap();
        let document = parsed(&execute_request(json!({"op":"new_document","id":"follows","deck":deck})).unwrap());
        let mut package = crate::package::Package::open(STANDARD.decode(export_presentation(&document).unwrap()["base64"].as_str().unwrap()).unwrap()).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
        assert!(xml.contains(from), "{xml}");
        package.replace_part("ppt/slides/slide1.xml", xml.replacen(from, value, 1).into_bytes()).unwrap();
        package.save().unwrap()
    }
    const SHADOW: &str = r#"<p:spPr><a:effectLst><a:outerShdw blurRad="50800" dist="38100" dir="2700000"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst></p:spPr>"#;

    /// An earlier version did not show a group with such an object, nor a text that follows its layout as a whole and is hidden, or has a shadow, nor one
    /// whose first link leads to a file. A document of that version lacks them, and nobody removed them: a save leaves them in the file, and a project
    /// that is bound to the file opens.
    #[test]
    fn what_an_earlier_version_did_not_show_stays_in_the_file() {
        for degrees in [90, 84] { stays(sideways(degrees), ["Pair", "Shape 4"], ["<p:grpSp>", "</p:grpSp>"]); }
        // Nor did it show a group with an object that the model cannot have, here a graphic of a kind of its own.
        let unknown = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="7" name="Unknown"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="381000" cy="381000"/></p:xfrm><a:graphic><a:graphicData uri="urn:unknown"/></a:graphic></p:graphicFrame></p:grpSp>"#;
        let mut package = crate::package::Package::open(sideways(0)).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen("</p:grpSp>", unknown, 1).replacen(r#"<a:off x="-285750" y="285750"/>"#, r#"<a:off x="0" y="285750"/>"#, 1);
        package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
        stays(package.save().unwrap(), ["Pair", "Shape 4"], ["<p:grpSp>", "</p:grpSp>"]);
        for bytes in [following(r#"name="title""#, r#"name="title" hidden="1""#), following("<p:spPr/>", SHADOW)] { stays(bytes, ["title", "body"], ["<p:sp>", "</p:sp>"]); }
        let linked = WORDS.replace(r#"<a:rPr lang="en-US"/>"#, r#"<a:rPr lang="en-US"><a:hlinkClick xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rIdFile"/></a:rPr>"#);
        let file = r#"<Relationship Id="rIdFile" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="file:///C:/notes.txt" TargetMode="External"/>"#;
        let below = boxed(4, "", "roundRect", "", "", WORDS).replace(r#"<a:off x="952500" y="952500"/>"#, r#"<a:off x="952500" y="3810000"/>"#);
        stays(drawn(&(boxed(2, "", "roundRect", "", "", &linked) + &below), &[("ppt/slides/_rels/slide1.xml.rels", "/>", "</Relationships>", file)]), ["Shape 2", "Shape 4"], ["<p:sp>", "</p:sp>"]);
    }
    fn stays(bytes: Vec<u8>, [hidden, shown]: [&str; 2], [start, end]: [&str; 2]) {
        let current = parsed(&open_presentation("before".into(), bytes.clone()).unwrap()["document"]);
        let older = opened_before(&bytes, |_| {});
        let ids = |document: &Document| document.deck.slides[0].elements.iter().map(|element| element.bounds().0.to_owned()).collect::<Vec<_>>();
        assert_eq!((ids(&current), ids(&older)), (vec![hidden.to_owned(), shown.to_owned()], vec![shown.to_owned()]));
        assert_eq!((current.origin.as_ref().unwrap().reading, older.origin.as_ref().unwrap().reading), (2, 1));
        let group = |xml: &str| xml[xml.find(start).unwrap()..xml.find(end).unwrap()].to_owned();
        for document in [&current, &older] {
            verify(document).unwrap();
            let saved = STANDARD.decode(export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap();
            assert_eq!(changed_parts(&bytes, &saved).into_iter().filter(|name| !name.starts_with("customXml/")).collect::<Vec<_>>(), Vec::<String>::new());
            let operations: Vec<crate::authoring_batch::Operation> = serde_json::from_value(json!([{"op":"set_frame","slide_id":document.deck.slides[0].id,"id":shown,"frame":{"x":300.0,"y":400.0,"width":200.0,"height":100.0}}])).unwrap();
            let edited = crate::authoring_batch::apply_operations(document, document.revision, &document.hash, &operations).unwrap().document;
            assert_eq!(group(&slide_xml(&edited)), group(&slide_xml(document)));
            let project = export(&edited).unwrap();
            assert_eq!(open(project["base64"].as_str().unwrap(), serde_json::from_value(project["checkpoint"].clone()).unwrap()).unwrap().hash, edited.hash);
        }
    }

    /// The second reading shows the group, and the slide would have more objects than a deck can have. The file opens as in an earlier version, and a document
    /// of that version is saved.
    #[test]
    fn a_slide_near_the_limit_of_objects_opens_as_before() {
        let many: String = (10..264).map(|id| boxed(id, "", "roundRect", "", "", "")).collect();
        // Without a record of AISlide, which has no room for more objects of a slide either.
        let mut package = crate::package::Package::open(sideways_beside(90, &many)).unwrap();
        package.replace_part("customXml/aislide-provenance1.xml", b"<other/>".to_vec()).unwrap();
        let bytes = package.save().unwrap();
        for document in [parsed(&open_presentation("before".into(), bytes.clone()).unwrap()["document"]), opened_before(&bytes, |_| {})] {
            assert_eq!((document.origin.as_ref().unwrap().reading, document.deck.slides[0].elements.len()), (1, 255));
            let saved = STANDARD.decode(export_presentation(&document).unwrap()["base64"].as_str().unwrap()).unwrap();
            assert_eq!(changed_parts(&bytes, &saved), Vec::<String>::new());
        }
    }

    /// The same where the document would have more values than a request can have. With room for them it opens in the second reading.
    #[test]
    fn a_large_file_opens_as_before() {
        let bytes = styled_by_its_master();
        let open = |nodes: usize| super::open_within("large", &crate::origin_cache::Origin::new(bytes.clone()), crate::limits::CapacityProfile::default(), nodes).unwrap();
        let second = open(250_000);
        let values = crate::preflight::nodes(&second);
        assert!(!second["warnings"].to_string().contains("a document has no room for all of that"));
        assert_eq!((second["document"]["origin"]["reading"].as_u64(), open(values * 10 / 9 + 10)["document"]["origin"]["reading"].as_u64()), (Some(2), Some(2)));
        let first = open(values);
        assert!(first["warnings"].to_string().contains("a document has no room for all of that (JSON node budget)"), "{}", first["warnings"]);
        assert!(first["document"]["origin"]["reading"].is_null());
        let [first, older] = [parsed(&first["document"]).deck, opened_before(&bytes, |_| {}).deck].map(|deck| String::from_utf8(crate::canonical::bytes(&deck).unwrap()).unwrap());
        assert_eq!(first, older);
    }

    /// Coordinates come back from a file with other last digits, and an edit leaves a `visual` without a value.
    fn rounded(value: serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Number(number) => json!((number.as_f64().unwrap() * 1e6).round() / 1e6),
            serde_json::Value::Array(items) => items.into_iter().map(rounded).collect(),
            serde_json::Value::Object(fields) => fields.into_iter().filter(|(name, value)| !(name == "visual" && *value == json!({}))).map(|(name, value)| (name, rounded(value))).collect(),
            other => other,
        }
    }

    /// Whether two values differ in nothing but what the whole units of a file take off a scaled size.
    fn near(one: &serde_json::Value, other: &serde_json::Value) -> bool {
        match (one, other) {
            (serde_json::Value::Number(one), serde_json::Value::Number(other)) => (one.as_f64().unwrap() - other.as_f64().unwrap()).abs() < 0.01,
            (serde_json::Value::Array(one), serde_json::Value::Array(other)) => one.len() == other.len() && one.iter().zip(other).all(|(one, other)| near(one, other)),
            (serde_json::Value::Object(one), serde_json::Value::Object(other)) => one.keys().eq(other.keys()) && one.iter().all(|(name, value)| near(value, &other[name])),
            _ => one == other,
        }
    }

    /// The mark of the second reading is left out where no rule of it applied, and an earlier version opens such a document with its own
    /// reading. So both have to give the same deck there, whatever a shape, a background or a page states.
    #[test]
    fn both_readings_give_the_same_deck_for_a_file_without_the_mark() {
        let color = |change: &str| format!(r#"<a:schemeClr val="accent1">{change}</a:schemeClr>"#);
        let solid = |color: &str| format!("<a:solidFill>{color}</a:solidFill>");
        let blend = |stops: &str, shape: &str| format!("<a:gradFill><a:gsLst>{stops}</a:gsLst>{shape}</a:gradFill>");
        let stops = r#"<a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs>"#;
        let fills = ["<a:noFill/>".into(), String::new(), solid(r#"<a:srgbClr val="00FF00"/>"#), solid(&color("")), solid(&color(r#"<a:alpha val="50000"/>"#)), solid(&color(r#"<a:alpha val="100000"/>"#)), solid(&color(r#"<a:lumMod val="75000"/>"#)), solid(r#"<a:sysClr val="window" lastClr="FFFFFF"/>"#),
            solid(r#"<a:prstClr val="black"/>"#), blend(stops, r#"<a:lin ang="2700000"/>"#), blend(stops, r#"<a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path>"#), blend(stops, r#"<a:path path="rect"/>"#), r#"<a:pattFill prst="pct50"><a:fgClr><a:srgbClr val="000000"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill>"#.into()];
        let lines = [r#"<a:ln><a:noFill/></a:ln>"#, r#"<a:ln w="0"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#, "", "<a:ln/>", r#"<a:ln w="12700"/>"#, r#"<a:ln w="0"><a:noFill/></a:ln>"#, r#"<a:ln w="12700"><a:noFill/></a:ln>"#, r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#, r#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#,
            r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill><a:prstDash val="dash"/></a:ln>"#, r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="00FF00"><a:alpha val="50000"/></a:srgbClr></a:solidFill></a:ln>"#, r#"<a:ln w="500000"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#, r#"<a:ln w="12700"><a:gradFill><a:gsLst/></a:gradFill></a:ln>"#].map(str::to_owned);
        let shadow = |size: &str, color: &str| format!(r#"<a:effectLst><a:outerShdw blurRad="50800" dist="38100" dir="2700000"{size}>{color}</a:outerShdw></a:effectLst>"#);
        let effects = [String::new(), "<a:effectLst/>".into(), shadow("", r#"<a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr>"#), shadow(r#" sx="150000""#, r#"<a:srgbClr val="000000"/>"#), shadow("", &color(r#"<a:shade val="50000"/>"#)), r#"<a:effectLst><a:glow rad="101600"><a:srgbClr val="FF0000"><a:alpha val="40000"/></a:srgbClr></a:glow><a:softEdge rad="12700"/></a:effectLst>"#.into(),
            r#"<a:effectLst><a:innerShdw blurRad="63500"><a:srgbClr val="000000"/></a:innerShdw></a:effectLst>"#.into(), r#"<a:effectLst><a:reflection blurRad="6350" stA="50000" endA="300" endPos="35000" dir="5400000"/></a:effectLst>"#.into()];
        let insets = r#"lIns="0" tIns="0" rIns="0" bIns="0""#;
        let styled = r#"<a:rPr lang="en-US" sz="1800"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Arial"/></a:rPr>"#;
        let texts = [String::new(), WORDS.into(), WORDS.replace("<a:bodyPr/>", &format!("<a:bodyPr {insets}/>")), WORDS.replace("<a:bodyPr/>", &format!("<a:bodyPr {insets}/>")).replace("<a:p>", r#"<a:p><a:pPr algn="l"/>"#).replace(r#"<a:rPr lang="en-US"/>"#, styled), "<p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody>".into()];
        let geometries = ["rect", "roundRect", "ellipse", "plaque", "cloudCallout", "line", "donut"];
        let frames = ["", r#"<a:off x="-19050" y="0"/><a:ext cx="952500" cy="952500"/>"#, r#"<a:off x="0" y="0"/><a:ext cx="12192000" cy="6858000"/>"#, r#"<a:off x="0" y="0"/><a:ext cx="12196000" cy="6858000"/>"#, r#"<a:off x="0" y="0"/><a:ext cx="0" cy="0"/>"#, r#"<a:off x="952500" y="952500"/><a:ext cx="9525" cy="9525"/>"#];
        // Every value with every value of the next kind, and the first ones for the rest.
        let sizes = [fills.len(), lines.len(), effects.len(), texts.len(), geometries.len(), 2, 2, frames.len()];
        let mut cases = std::collections::BTreeSet::new();
        for one in 0..sizes.len() { for other in one + 1..sizes.len() { for first in 0..sizes[one] { for second in 0..sizes[other] { let mut case = [0; 8]; case[one] = first; case[other] = second; cases.insert(case); } } } }
        let mut files: Vec<(String, Vec<u8>)> = cases.into_iter().map(|case| {
            let shape = boxed(2, if case[5] == 1 { r#" txBox="1""# } else { "" }, geometries[case[4]], &(fills[case[0]].clone() + &lines[case[1]] + &effects[case[2]]), if case[6] == 1 { STYLE } else { "" }, &texts[case[3]]);
            let shape = if frames[case[7]].is_empty() { shape } else { shape.replace(r#"<a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/>"#, frames[case[7]]) };
            (format!("{case:?} {shape}"), drawn(&shape, &[]))
        }).collect();
        let shape = boxed(2, "", "rect", &solid(&color("")), "", "");
        for background in ["<p:bgPr><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill><a:effectLst/></p:bgPr>", "<p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr>", "<p:bgPr><a:noFill/><a:effectLst/></p:bgPr>", "<p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef>", "<p:bgRef idx=\"0\"><a:schemeClr val=\"bg1\"/></p:bgRef>"] {
            files.push((background.into(), drawn(&shape, &[("ppt/slideMasters/slideMaster1.xml", "<p:bg>", "</p:bg>", background)])));
        }
        for size in [r#"cx="12192000" cy="6858000""#, r#"cx="9144000" cy="6858000""#, r#"cx="9144000" cy="5143500""#, r#"cx="51206400" cy="28803600""#, r#"cx="12192000" cy="6858000" type="custom""#] { files.push((size.into(), drawn(&shape, &[("ppt/presentation.xml", "<p:sldSz ", "/>", size)]))); }
        // A group with the size within itself of its frame, nearly so, and with another one, each measured from its corner and from another place.
        for inside in ["", r#"<a:chOff x="0" y="0"/><a:chExt cx="1905000" cy="952500"/>"#, r#"<a:chOff x="-95250" y="-9525"/><a:chExt cx="2095500" cy="1047750"/>"#, r#"<a:chOff x="0" y="0"/><a:chExt cx="1905040" cy="952460"/>"#,
            r#"<a:chOff x="0" y="0"/><a:chExt cx="1905100" cy="952500"/>"#, r#"<a:chOff x="0" y="0"/><a:chExt cx="3810000" cy="1905000"/>"#, r#"<a:chOff x="0" y="0"/><a:chExt cx="1905000" cy="1905000"/>"#, r#"<a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/>"#] {
            files.push((inside.into(), grouped(inside)));
        }
        for degrees in [90, 84] { files.push((format!("an object turned by {degrees} at the edge of its group"), sideways(degrees))); }
        // A text whose link leads to a place that the model has no address for.
        for target in [r#"r:id="""#, r#"r:id="" action="ppaction://hlinkshowjump?jump=nextslide""#, r#"r:id="rId99""#] {
            let link = format!(r#"<a:rPr lang="en-US"><a:hlinkClick xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" {target}/></a:rPr>"#);
            files.push((link.clone(), drawn(&boxed(2, "", "rect", "", "", &WORDS.replace(r#"<a:rPr lang="en-US"/>"#, &link)), &[])));
        }
        // A title that follows its layout as a whole, one that is hidden and one that has a shadow of its own.
        for value in [("<p:spPr/>", "<p:spPr/>"), ("<p:spPr/>", SHADOW), (r#"name="title""#, r#"name="title" hidden="1""#)] { files.push((format!("a title with {}", value.1), following(value.0, value.1))); }
        // No valid file has two fills in a shape. The first reading looked for each kind on its own, and left out what it had no color for.
        for (one, other) in [("<a:noFill/>".to_owned(), blend(stops, r#"<a:lin ang="2700000"/>"#)), ("<a:noFill/>".into(), blend(&stops.replace(r#"<a:srgbClr val="FF0000"/>"#, r#"<a:prstClr val="red"/>"#), r#"<a:lin ang="2700000"/>"#)), (solid(&color("")), "<a:noFill/>".into())] {
            for look in [one.clone() + &other, other.clone() + &lines[0] + &one] { files.push((look.clone(), drawn(&boxed(2, "", "rect", &look, "", WORDS), &[]))); }
        }
        let mut counts = [0, 0];
        for (name, bytes) in files {
            let package = crate::package::Package::open(bytes.clone()).unwrap();
            let current = crate::native::read(&package).unwrap_or_else(|error| panic!("{name}: {error}"));
            counts[usize::from(current.differs)] += 1;
            if current.differs { continue; }
            let first = crate::native::read_first(&package).unwrap_or_else(|error| panic!("{name}: only the second reading opens this: {error}"));
            assert_eq!(serde_json::to_value(&current.deck).unwrap(), serde_json::to_value(&first.deck).unwrap(), "{name}");
        }
        assert!(counts[0] > 50 && counts[1] > 50, "{counts:?}");
    }

    #[test]
    fn an_edit_seals_its_document_twice_the_input_and_the_result() {
        for document in [managed(), opened()] {
            let label = if document.origin.is_some() { "opened" } else { "created" };
            let slide = document.deck.slides[0].id.clone();
            let part = document.parts[0].clone();
            let mut spec = part.spec.clone();
            spec.title = "Another heading".into();
            let mut updated = None;
            assert_eq!(seals(|| { crate::authoring_batch::apply_operations(&document, document.revision, &document.hash, &notes_edit(&document)).unwrap(); }), 2, "{label}: apply_operations");
            assert_eq!(seals(|| { updated = Some(crate::parts::state::change(&document, document.revision, &part.slide_id, &part.element_id, &spec, true).unwrap()); }), 2, "{label}: update_part");
            let updated = updated.unwrap();
            assert_eq!(seals(|| { undo(&updated.document, updated.document.revision, updated.receipt.clone().unwrap()).unwrap(); }), 2, "{label}: undo");
            assert_eq!(seals(|| { crate::parts::state::detach(&document, document.revision, &part.slide_id, &part.element_id).unwrap(); }), 2, "{label}: detach_part");
            assert_eq!(seals(|| { crate::editing::slides(&document, document.revision, &serde_json::from_value::<Vec<crate::editing::SlideOperation>>(json!([{"op":"rename","slide_id":slide,"title":"Renamed"}])).unwrap()).unwrap(); }), 2, "{label}: edit_slides");
            assert_eq!(seals(|| { crate::authoring_ops::update_rich_notes(&document, document.revision, &slide, Vec::new()).unwrap(); }), 2, "{label}: update_rich_notes");
            let patch = || Transaction { expected_revision: document.revision, expected_hash: document.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Patched"}])).unwrap() };
            assert_eq!(seals(|| { crate::authoring_ops::client_transaction(&document, patch()).unwrap(); }), 2, "{label}: transaction");
            assert_eq!(seals(|| { transact(&document, patch()).unwrap(); }), 2, "{label}: transact");
            assert_eq!(seals(|| { verify(&document).unwrap(); }), 1, "{label}: verify");
            // A delivery verifies once for its export, its preflight and its preview.
            let delivery = crate::delivery::DeliveryOptions::default();
            assert_eq!(seals(|| { crate::delivery::prepare_delivery(&document, document.revision, &document.hash, &delivery).unwrap(); }), 1, "{label}: prepare_delivery");
        }
    }
}
