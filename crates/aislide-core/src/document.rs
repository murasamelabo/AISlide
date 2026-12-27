use crate::{data_report::SourceBinding, model::{Deck, element_list, valid_text}, report::ReportInput, sources::{SourceDocument, validate_source}, Error, Result};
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
pub struct ImportedOrigin { pub base64: String, pub sha256: String, #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub native: bool }

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Content { deck: Deck, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, #[serde(default, skip_serializing_if = "Option::is_none")] references: Option<crate::references::ReferenceState>, #[serde(default, skip_serializing_if = "Vec::is_empty")] parts: Vec<crate::parts::state::PartInstance>, #[serde(default, skip_serializing_if = "Option::is_none")] report: Option<ReportInput>, #[serde(default, skip_serializing_if = "Option::is_none")] guided_record: Option<crate::guided::GuidedRecord>, #[serde(default, skip_serializing_if = "Option::is_none")] origin: Option<ImportedOrigin> }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transaction { pub expected_revision: u64, pub expected_hash: String, pub operations: Patch }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoReceipt { pub document_id: String, pub after_hash: String, pub inverse: Patch }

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
    if envelope.format != "aislide.session" || envelope.version != 1 {
        return Err(Error::Unsupported("session recovery version".into()));
    }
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
            disposable = undo(&disposable, 0, receipt.clone())?.document;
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
    let Document { capacity_profile: _, version: _, id: _, revision: _, hash: _, deck, sources, bindings: _, references, parts: _, report, guided_record, origin } = document;
    ContentRef { deck, sources, bindings, references, parts, report, guided_record, origin }
}

/// The complete document as it is written, with a hash and with part records and source bindings that are not its own. `verify` counts
/// the bytes of the sealed form of a document with it, without building that form. The fields and their order are those of `Document`.
#[derive(Serialize)]
struct DocumentRef<'a> {
    version: u32, id: &'a str, revision: u64, hash: &'a str,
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
    let Document { capacity_profile: _, version, id, revision, hash: _, deck, sources, bindings: _, references, parts: _, report, guided_record, origin } = document;
    DocumentRef { version: *version, id, revision: *revision, hash, deck, sources, bindings, references, parts, report, guided_record, origin }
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

/// Checks a document and returns the hash of its content. `parts` and `bindings` stand for the lists of the document (its own are not
/// read): their `stale` marks are set here and enter the hash. `verify` passes copies of the two lists, so that it can check a document
/// that it only borrows without copying the deck, the pictures and the original package.
fn seal_content(document: &Document, parts: &mut [crate::parts::state::PartInstance], bindings: &mut [SourceBinding], admission: Admission) -> Result<String> {
    #[cfg(test)]
    SEALS.with(|count| count.set(count.get() + 1));
    valid_text(&document.id, 80)?;
    if document.version != 1 || document.id.is_empty() || document.revision > MAX_REVISION || document.sources.len() > 8 || bindings.len() > 4096 { return Err(Error::Invalid("document version, identity, revision or resource count is invalid".into())); }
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
        if origin.native { crate::native::save_origin(&decoded, &document.deck)?; } else { crate::import::save_import_origin(&decoded, &document.deck)?; }
    }
    if let Some(report) = &document.report { crate::report::compile_report(report)?; }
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
    let mut document = Document { capacity_profile, version: 1, id, revision: 0, hash: String::new(), deck, sources, bindings, references: None, parts: Vec::new(), report, guided_record: None, origin: None };
    seal(&mut document)?; Ok(document)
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

pub fn import_document(id: String, bytes: Vec<u8>) -> Result<Value> {
    import_document_with_profile(id, bytes, crate::limits::CapacityProfile::default())
}

pub fn import_document_with_profile(id: String, bytes: Vec<u8>, capacity_profile: crate::limits::CapacityProfile) -> Result<Value> {
    if bytes.len() > capacity_profile.limits().archive_bytes { return Err(Error::Limit("selected profile archive budget".into())); }
    let imported = crate::import::import_pptx_with_profile(bytes.clone(), capacity_profile)?;
    let mut document = Document { capacity_profile, version: 1, id, revision: 0, hash: String::new(), deck: imported.deck, sources: Vec::new(), bindings: Vec::new(), references: None, parts: Vec::new(), report: None, guided_record: None,
        origin: Some(ImportedOrigin { base64: STANDARD.encode(&bytes), sha256: digest(&bytes), native: false }) };
    seal(&mut document)?;
    Ok(json!({"document":document,"warnings":imported.warnings,"objects":imported.objects}))
}

pub fn open_presentation(id: String, bytes: Vec<u8>) -> Result<Value> {
    open_presentation_with_profile(id, bytes, crate::limits::CapacityProfile::default())
}

pub fn open_presentation_with_profile(id: String, bytes: Vec<u8>, capacity_profile: crate::limits::CapacityProfile) -> Result<Value> {
    if bytes.len() > capacity_profile.limits().archive_bytes { return Err(Error::Limit("selected profile archive budget".into())); }
    // Sealing the document below reads the same file: it is opened and read once (see `origin_cache`).
    let opened = crate::origin_cache::Origin::new(bytes);
    let (package, read) = opened.native()?;
    let mut imported = crate::native::NativeDeck::clone(&read);
    let mut metadata = imported.metadata.take();
    if let Some(metadata) = metadata.as_mut() {
        // Part images come back only within what the profile leaves of the complete document (issue 123): a definition past it leaves
        // management below, rather than the presentation failing to open.
        let budget = crate::provenance::opening_budget(capacity_profile, &imported.deck, metadata, opened.bytes().len())?;
        crate::provenance::restore_media(metadata, &package, budget)?;
    }
    let (sources, bindings, parts, references, guided_record) = metadata.map(|metadata| (metadata.sources, metadata.bindings, metadata.parts, metadata.references, metadata.guided_record)).unwrap_or_default();
    let parts = crate::parts::state::imported_parts(parts, &mut imported.warnings)?;
    let guided_record = crate::guided::imported_record(guided_record, &mut imported.warnings);
    crate::parts::state::restore_generated_accessibility(&mut imported.deck, &parts);
    let budget = crate::preflight::check_deck(&imported.deck, capacity_profile, true)?;
    imported.warnings.extend(budget.warnings);
    let mut document = Document { capacity_profile, version: 1, id, revision: 0, hash: String::new(), deck: imported.deck, sources, bindings, references, parts, report: None, guided_record,
        origin: Some(ImportedOrigin { base64: STANDARD.encode(opened.bytes().as_slice()), sha256: opened.sha256().to_owned(), native: true }) };
    seal(&mut document)?;
    Ok(json!({"document":document,"warnings":imported.warnings,"objects":[],"format":"open_xml_pptx"}))
}

pub fn transact(document: &Document, transaction: Transaction) -> Result<TransactionResult> {
    transact_verified(verify(document)?, transaction)
}

/// `transact` for a caller that has verified the document itself, for the checks it makes before it builds the transaction.
pub fn transact_verified(document: Verified<'_>, transaction: Transaction) -> Result<TransactionResult> {
    transact_settled(document, transaction, |_, _| {})
}

/// `transact_verified` with one more step over the edited deck before it is checked and sealed: `settle(previous, next)`.
pub(crate) fn transact_settled(document: Verified<'_>, transaction: Transaction, settle: impl FnOnce(&Deck, &mut Deck)) -> Result<TransactionResult> {
    let _phase = crate::timing::span(crate::timing::Phase::Edit);
    let document = document.document();
    if document.revision != transaction.expected_revision || document.hash != transaction.expected_hash { return Err(Error::Conflict("stale document revision or content hash".into())); }
    if transaction.operations.0.is_empty() || transaction.operations.0.len() > 128 { return Err(Error::Limit("transaction requires 1-128 operations".into())); }
    let original = serde_json::to_value(content_ref(document))?;
    let mut working = original.clone();
    for operation in &transaction.operations.0 {
        let encoded = serde_json::to_value(operation)?;
        for field in ["path", "from"] { if encoded.get(field).and_then(Value::as_str).is_some_and(|path| path.len() > 2048) { return Err(Error::Limit("transaction path > 2048 bytes".into())); } }
        json_patch::patch(&mut working, &Patch(vec![operation.clone()])).map_err(|_| Error::Conflict("transaction precondition or path failed; no changes applied".into()))?;
        crate::preflight::value(&working, document.capacity_profile.limits(), None)?;
        if !working.as_object().is_some_and(|content| ["deck", "sources", "bindings"].iter().all(|key| content.contains_key(*key))) {
            crate::preflight::serialized_bytes(&working, document.capacity_profile.limits().document_bytes, "transaction document")?;
        }
    }
    let next: Content = serde_json::from_value(working)?;
    let mut updated = Document { capacity_profile: document.capacity_profile, version: document.version, id: document.id.clone(), revision: document.revision, hash: String::new(), deck: next.deck, sources: next.sources, bindings: next.bindings, references: next.references, parts: next.parts, report: next.report, guided_record: next.guided_record, origin: next.origin };
    if crate::canonical::bytes(&document.origin)? != crate::canonical::bytes(&updated.origin)? { return Err(Error::Unsupported("import origin cannot be attached, detached or replaced inside an edit transaction".into())); }
    updated.parts.retain(|part| {
        let contains = |deck: &Deck| deck.slides.iter().any(|slide| slide.id == part.slide_id && slide.elements.iter().any(|element| element.bounds().0 == part.element_id));
        contains(&updated.deck) || !contains(&document.deck)
    });
    if document.deck.slides.iter().map(|slide| &slide.id).ne(updated.deck.slides.iter().map(|slide| &slide.id)) {
        crate::fields::refresh_pagination(&mut updated.deck, Some(&document.deck));
    }
    crate::guided::sync_slide_titles(&document.deck, &mut updated.deck);
    settle(&document.deck, &mut updated.deck);
    crate::references::refresh(&mut updated)?;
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
    let receipt = UndoReceipt { document_id: updated.id.clone(), after_hash: updated.hash.clone(), inverse };
    Ok(TransactionResult { document: updated, receipt: Some(receipt), changes, diagnostics: None, render_warnings: Vec::new(), removed: Vec::new(), dropped_review: Vec::new(), text_replace: None })
}

pub fn undo(document: &Document, expected_revision: u64, receipt: UndoReceipt) -> Result<TransactionResult> {
    if document.id != receipt.document_id || document.hash != receipt.after_hash { return Err(Error::Conflict("undo receipt does not match current document content".into())); }
    transact(document, Transaction { expected_revision, expected_hash: receipt.after_hash, operations: receipt.inverse })
}

fn presentation(document: &Document) -> Result<Vec<u8>> {
    if let Some(origin) = &document.origin {
        let bytes = STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("invalid imported origin".into()))?;
        if origin.native { crate::native::save(bytes, &document.deck) } else { crate::import::save_import(bytes, &document.deck) }
    }
    else { crate::pptx::export_pptx(&document.deck) }
}

pub fn export(document: &Document) -> Result<Value> {
    let _keeping = crate::origin_cache::keeping();
    export_internal(verify(document)?, true)
}

// Checkpoints keep other metadata in JSON, but the PPTX record must follow the document so a removed origin record does not reopen.
fn with_provenance(bytes: Vec<u8>, document: &Document, checkpoint: bool) -> Result<Vec<u8>> {
    if !checkpoint || document.guided_record.is_some() || (document.origin.is_some() && crate::provenance::has_guided_record(&bytes)?) { crate::provenance::attach(bytes, document) }
    else { Ok(bytes) }
}

fn export_internal(document: Verified<'_>, checkpoint: bool) -> Result<Value> {
    let document = document.document();
    if document.bindings.iter().any(|binding| binding.stale) { return Err(Error::Conflict("source bindings are stale; undo data edits or explicitly remove/rebind affected citations before export".into())); }
    let layout = if document.origin.is_none() { Some(crate::layout::measure_visible_layout(&document.deck)?) } else { None };
    if let Some(issue) = layout.as_ref().and_then(|report| report.issues.iter().find(|issue| issue.severity == "error")) {
        return Err(Error::Invalid(format!("project export blocked by {}: {}", issue.code, issue.message)));
    }
    let bytes = { let _phase = crate::timing::span(crate::timing::Phase::Save); with_provenance(presentation(document)?, document, checkpoint)? };
    if bytes.len() > document.capacity_profile.limits().archive_bytes { return Err(Error::Limit(format!("presentation exceeds {} byte binary budget", document.capacity_profile.limits().archive_bytes))); }
    let mut result = json!({"base64":STANDARD.encode(&bytes),"filename":"report.pptx","layout":layout});
    if checkpoint {
        result["checkpoint"] = json!({"format":"aislide.project","version":1,"pptx_sha256":digest(&bytes),"document":document});
        result["checkpoint_filename"] = json!("report.aislide.json");
    }
    Ok(result)
}

pub fn open(base64: &str, checkpoint: Checkpoint) -> Result<Document> {
    if checkpoint.format != "aislide.project" || checkpoint.version != 1 { return Err(Error::Unsupported("project checkpoint version".into())); }
    let bytes = STANDARD.decode(base64).map_err(|_| Error::Invalid("invalid project PPTX base64".into()))?;
    if digest(&bytes) != checkpoint.pptx_sha256 { return Err(Error::Conflict("PPTX does not match this checkpoint".into())); }
    verify(&checkpoint.document)?;
    let reproduced = with_provenance(presentation(&checkpoint.document)?, &checkpoint.document, true)?;
    if reproduced != bytes { return Err(Error::Conflict("checkpoint scene does not reproduce its bound PPTX".into())); }
    Ok(checkpoint.document)
}

pub fn export_presentation(document: &Document) -> Result<Value> {
    let _keeping = crate::origin_cache::keeping();
    export_internal(verify(document)?, false)
}

pub(crate) fn export_presentation_verified(document: Verified<'_>) -> Result<Value> {
    export_internal(document, false)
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
