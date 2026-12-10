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
    ContentRef { deck: &document.deck, sources: &document.sources, bindings: &document.bindings,
        references: &document.references, parts: &document.parts, report: &document.report, guided_record: &document.guided_record, origin: &document.origin }
}

fn seal(document: &mut Document) -> Result<()> {
    seal_with_previous(document, None)
}

fn seal_with_previous(document: &mut Document, previous: Option<&Deck>) -> Result<()> {
    valid_text(&document.id, 80)?;
    if document.version != 1 || document.id.is_empty() || document.revision > MAX_REVISION || document.sources.len() > 8 || document.bindings.len() > 4096 { return Err(Error::Invalid("document version, identity, revision or resource count is invalid".into())); }
    crate::preflight::serialized_bytes(&content_ref(document), document.capacity_profile.limits().document_bytes, "document content including immutable origin")?;
    let allow_existing_over = document.origin.is_some();
    if let Some(before) = previous {
        crate::preflight::enforce_image_growth(before, &document.deck, document.capacity_profile, allow_existing_over)?;
    } else {
        crate::preflight::check_deck(&document.deck, document.capacity_profile, allow_existing_over)?;
    }
    crate::model::validate_deck_structure(&document.deck, allow_existing_over)?;
    if let Some(state) = &document.references { crate::references::validate(state)?; }
    if let Some(record) = &document.guided_record { crate::guided::validate_record(record)?; }
    crate::parts::state::refresh(&mut document.parts,&document.deck,document.origin.as_ref())?;
    if let Some(origin) = &document.origin {
        let bytes = crate::preflight::decode_archive(&origin.base64, document.capacity_profile.limits().archive_bytes)?;
        if digest(&bytes) != origin.sha256 { return Err(Error::Conflict("import origin hash mismatch".into())); }
        if origin.native { crate::native::save(bytes, &document.deck)?; } else { crate::import::save_import(bytes, &document.deck)?; }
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
    let targets: BTreeSet<_> = document.bindings.iter().map(|binding| (binding.slide_id.as_str(), binding.element_id.as_str())).collect();
    if !targets.is_empty() {
        for slide in &document.deck.slides {
            for element in element_list(&slide.elements) {
                let key = (slide.id.as_str(), element.bounds().0);
                if targets.contains(&key) { elements.insert(key, serde_json::to_value(element)?); }
            }
        }
    }
    for binding in &mut document.bindings {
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
    document.hash = digest(&crate::canonical::bytes(&content_ref(document))?);
    crate::preflight::serialized_bytes(document, document.capacity_profile.limits().document_bytes, "complete document including immutable origin")?;
    Ok(())
}

pub fn verify(document: &Document) -> Result<()> {
    crate::preflight::serialized_bytes(document, document.capacity_profile.limits().document_bytes, "complete document including immutable origin")?;
    crate::preflight::check_deck(&document.deck, document.capacity_profile, document.origin.is_some())?;
    let mut checked = document.clone(); seal(&mut checked)?;
    if checked.hash != document.hash { return Err(Error::Conflict("document content has changed outside a transaction".into())); }
    Ok(())
}

pub fn create(id: String, deck: Deck, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, report: Option<ReportInput>) -> Result<Document> {
    create_with_profile(id, deck, sources, bindings, report, crate::limits::CapacityProfile::default())
}

pub fn create_with_profile(id: String, deck: Deck, sources: Vec<SourceDocument>, bindings: Vec<SourceBinding>, report: Option<ReportInput>, capacity_profile: crate::limits::CapacityProfile) -> Result<Document> {
    let mut document = Document { capacity_profile, version: 1, id, revision: 0, hash: String::new(), deck, sources, bindings, references: None, parts: Vec::new(), report, guided_record: None, origin: None };
    seal(&mut document)?; Ok(document)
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
    let package = crate::package::Package::open(bytes.clone())?;
    let mut imported = crate::native::read(&package)?;
    let mut metadata = imported.metadata.take();
    if let Some(metadata) = metadata.as_mut() {
        // Part images come back only within what the profile leaves of the complete document (issue 123): a definition past it leaves
        // management below, rather than the presentation failing to open.
        let budget = crate::provenance::opening_budget(capacity_profile, &imported.deck, metadata, bytes.len())?;
        crate::provenance::restore_media(metadata, &package, budget)?;
    }
    let (sources, bindings, parts, references, guided_record) = metadata.map(|metadata| (metadata.sources, metadata.bindings, metadata.parts, metadata.references, metadata.guided_record)).unwrap_or_default();
    let parts = crate::parts::state::imported_parts(parts, &mut imported.warnings)?;
    let guided_record = crate::guided::imported_record(guided_record, &mut imported.warnings);
    crate::parts::state::restore_generated_accessibility(&mut imported.deck, &parts);
    let budget = crate::preflight::check_deck(&imported.deck, capacity_profile, true)?;
    imported.warnings.extend(budget.warnings);
    let mut document = Document { capacity_profile, version: 1, id, revision: 0, hash: String::new(), deck: imported.deck, sources, bindings, references, parts, report: None, guided_record,
        origin: Some(ImportedOrigin { base64: STANDARD.encode(&bytes), sha256: digest(&bytes), native: true }) };
    seal(&mut document)?;
    Ok(json!({"document":document,"warnings":imported.warnings,"objects":[],"format":"open_xml_pptx"}))
}

pub fn transact(document: &Document, transaction: Transaction) -> Result<TransactionResult> {
    transact_settled(document, transaction, |_, _| {})
}

/// `transact` with one more step over the edited deck before it is checked and sealed: `settle(previous, next)`.
pub(crate) fn transact_settled(document: &Document, transaction: Transaction, settle: impl FnOnce(&Deck, &mut Deck)) -> Result<TransactionResult> {
    verify(document)?;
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
    export_internal(document, true)
}

// Checkpoints keep other metadata in JSON, but the PPTX record must follow the document so a removed origin record does not reopen.
fn with_provenance(bytes: Vec<u8>, document: &Document, checkpoint: bool) -> Result<Vec<u8>> {
    if !checkpoint || document.guided_record.is_some() || (document.origin.is_some() && crate::provenance::has_guided_record(&bytes)?) { crate::provenance::attach(bytes, document) }
    else { Ok(bytes) }
}

fn export_internal(document: &Document, checkpoint: bool) -> Result<Value> {
    verify(document)?;
    if document.bindings.iter().any(|binding| binding.stale) { return Err(Error::Conflict("source bindings are stale; undo data edits or explicitly remove/rebind affected citations before export".into())); }
    let layout = if document.origin.is_none() { Some(crate::layout::measure_visible_layout(&document.deck)?) } else { None };
    if let Some(issue) = layout.as_ref().and_then(|report| report.issues.iter().find(|issue| issue.severity == "error")) {
        return Err(Error::Invalid(format!("project export blocked by {}: {}", issue.code, issue.message)));
    }
    let bytes = with_provenance(presentation(document)?, document, checkpoint)?;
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
    export_internal(document, false)
}