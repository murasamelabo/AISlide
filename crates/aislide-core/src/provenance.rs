use crate::{data_report::SourceBinding, document::Document, native::{child, NativePart, P, R, REL, relations_path}, native_save::{apply, insert_child}, package::Package, pptx::{empty, parse, relationship_targets}, report::ReportInput, report_record::Kept, sources::SourceDocument, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use roxmltree::Node;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use xmlwriter::{Options, XmlWriter};

/// What the namespaces of the records of all versions begin with. The number behind it is the version of the record.
const FAMILY: &str = "urn:aislide:provenance:";
/// The record that this version writes and reads. Its number goes up when a record of the version before can no longer be read. A file with a record of
/// another version opens like any other presentation (`OTHER_VERSION`), and that record goes with the first edit (`remove_other_versions`).
pub(crate) const NS: &str = "urn:aislide:provenance:3";
/// The namespace of what PowerPoint 2010 added.
pub(crate) const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const MAX_BYTES: usize = 2 * 1024 * 1024;
// Each JSON level adds a value element and a field element below the root, so 30 levels fit the 64-level XML reader limit.
pub(crate) const MAX_VALUE_DEPTH: usize = 30;
/// A part definition stores each image that a slide of the package draws as this prefix and the SHA-256 of the image's bytes, in the place
/// of the bytes' base64: inline base64 kept every screenshot a second time and counted it against the 2 MiB limit (issue 123). The part
/// definitions of `parts` and the slide parts of a guided creation record are stored this way. `restore_media` puts the base64 back, one
/// definition at a time and within a budget; a definition with a reference that no drawn image matches, or past the budget, is left as
/// written, and opening the presentation then leaves it out of the document (`PART_METADATA_UNMANAGED`).
pub(crate) const MEDIA_REFERENCE: &str = "aislide-media:sha256:";
/// A reference with its SHA-256 in hexadecimal digits.
const REFERENCE_BYTES: usize = MEDIA_REFERENCE.len() + 64;

/// The most that `read` lets putting back references add to the metadata: the largest complete document that a capacity profile allows.
/// Opening a presentation allows only what its profile leaves (`opening_room`), and a small record that names one large picture many
/// times cannot make reading it allocate without bound.
pub(crate) const MAX_RESTORED_BASE64: usize = crate::limits::LARGE.document_bytes;

/// The images that the slides of `package` draw, by the SHA-256 of their bytes: the targets of the image relationships that a slide's XML
/// embeds (`r:embed`). A replaced picture can leave its old relationship and media behind, and a relationship that nothing embeds draws
/// nothing. Unreadable parts are skipped, so an image is then kept inline or left unresolved rather than misread.
fn drawn_media(package: &Package) -> BTreeMap<String, &[u8]> {
    let image = crate::pptx::relationship_type("image");
    let mut media = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for slide in crate::pptx::slide_paths(package).unwrap_or_default() {
        let Ok(xml) = package.text(&slide).and_then(parse) else { continue; };
        let embedded: BTreeSet<&str> = xml.descendants().filter_map(|node| node.attribute((R, "embed"))).collect();
        let Ok(parsed) = package.text(&relations_path(&slide)).and_then(parse) else { continue; };
        for relation in parsed.root_element().children().filter(|node| node.has_tag_name((REL, "Relationship")) && node.attribute("Type") == Some(image.as_str()) && node.attribute("TargetMode").is_none_or(|mode| mode == "Internal") && node.attribute("Id").is_some_and(|id| embedded.contains(id))) {
            let Some(target) = relation.attribute("Target").and_then(|target| crate::pptx::resolve(&slide, target).ok()) else { continue; };
            if !seen.insert(target.clone()) { continue; }
            if let Ok(bytes) = package.part(&target) { media.entry(format!("{:x}", Sha256::digest(bytes))).or_insert(bytes); }
        }
    }
    media
}

/// Calls `visit` with every image of a serialized part definition: an object with string `base64` and `mime_type`, as `GraphIcon` is.
pub(crate) fn visit_images(value: &mut Value, visit: &mut dyn FnMut(&mut serde_json::Map<String, Value>)) {
    match value {
        Value::Object(object) if object.get("base64").is_some_and(Value::is_string) && object.get("mime_type").is_some_and(Value::is_string) => visit(object),
        Value::Object(object) => object.values_mut().for_each(|child| visit_images(child, visit)),
        Value::Array(items) => items.iter_mut().for_each(|item| visit_images(item, visit)),
        _ => {}
    }
}

fn part_specs(metadata: &mut Value) -> impl Iterator<Item = &mut Value> {
    metadata.get_mut("parts").and_then(Value::as_array_mut).into_iter().flatten().filter_map(|part| part.get_mut("spec"))
}

/// The part definitions that a serialized guided creation record keeps for its slides (`input.slides[].part`).
fn snapshot_specs(record: &mut Value) -> impl Iterator<Item = &mut Value> {
    record.pointer_mut("/input/slides").and_then(Value::as_array_mut).into_iter().flatten().filter_map(|slide| slide.get_mut("part")).filter(|part| part.is_object())
}

/// What the images of a serialized part definition take as base64 beyond the references that can stand in their place.
fn inline_media(spec: &mut Value) -> usize {
    let mut bytes = 0;
    visit_images(spec, &mut |image| bytes += image.get("base64").and_then(Value::as_str).map_or(0, |data| data.len().saturating_sub(REFERENCE_BYTES)));
    bytes
}

/// The size of a serialized guided creation record as its limit counts it: an image of a slide part is as long as the reference that a saved
/// file keeps in its place, however large it is and however many slides use it (issue 147). The images themselves count in the size of the
/// document and in the image limits of its capacity profile.
pub(crate) fn record_bytes(record: &mut Value) -> Result<usize> {
    let inline: usize = snapshot_specs(record).map(inline_media).sum();
    Ok(crate::preflight::serialized_bytes(&*record, usize::MAX, "guided creation record")? - inline)
}

/// Replaces the base64 of each image of a part definition, in `parts` and in the guided creation record, that a slide of `package` draws
/// with a `MEDIA_REFERENCE` to it. An image of the creation record that no slide draws any more, because its slide was deleted or its
/// picture replaced, stays inline while the record keeps to its limit with it. Past that the slide parts with the largest ones get
/// references all the same, so that the presentation can still be saved: opening it then leaves these parts out of the record.
fn reference_media(metadata: &mut Value, package: &Package) -> Result<()> {
    let mut media = None;
    let mut reference = |spec: &mut Value, drawn: bool| visit_images(spec, &mut |image| {
        let Some(Ok(bytes)) = image.get("base64").and_then(Value::as_str).map(|data| STANDARD.decode(data)) else { return; };
        let hash = format!("{:x}", Sha256::digest(&bytes));
        if !drawn || media.get_or_insert_with(|| drawn_media(package)).contains_key(&hash) { image.insert("base64".into(), Value::String(format!("{MEDIA_REFERENCE}{hash}"))); }
    });
    for spec in part_specs(metadata) { reference(spec, true); }
    let Some(record) = metadata.get_mut("guided_record") else { return Ok(()); };
    for spec in snapshot_specs(record) { reference(spec, true); }
    let mut size = crate::preflight::serialized_bytes(&*record, usize::MAX, "guided creation record")?;
    let mut specs: Vec<_> = snapshot_specs(record).map(|spec| (inline_media(spec), spec)).filter(|(inline, _)| *inline > 0).collect();
    specs.sort_by(|one, other| other.0.cmp(&one.0));
    for (inline, spec) in specs {
        if size <= crate::guided::MAX_RECORD_BYTES { break; }
        reference(spec, false);
        size -= inline;
    }
    Ok(())
}

/// What putting back one image adds to a serialized definition: the base64 of `bytes` in the place of its reference.
fn growth(bytes: &[u8]) -> usize {
    (bytes.len().div_ceil(3) * 4).saturating_sub(REFERENCE_BYTES)
}

/// Puts back every reference of one serialized part definition, or none of them: a definition with a reference that no drawn image
/// matches, or whose images would add more than `allowance` bytes, is left as written, since it leaves management either way. Returns
/// what it added.
fn restore_definition<'a>(spec: &mut Value, package: &'a Package, media: &mut Option<BTreeMap<String, &'a [u8]>>, allowance: usize) -> usize {
    let mut hashes = Vec::new();
    visit_images(spec, &mut |image| if let Some(hash) = image.get("base64").and_then(Value::as_str).and_then(|data| data.strip_prefix(MEDIA_REFERENCE)) { hashes.push(hash.to_owned()); });
    if hashes.is_empty() { return 0; }
    let media = media.get_or_insert_with(|| drawn_media(package));
    let Some(added) = hashes.iter().try_fold(0usize, |total, hash| media.get(hash).map(|bytes| total.saturating_add(growth(bytes)))) else { return 0; };
    if added > allowance { return 0; }
    visit_images(spec, &mut |image| {
        let Some(bytes) = image.get("base64").and_then(Value::as_str).and_then(|data| data.strip_prefix(MEDIA_REFERENCE)).and_then(|hash| media.get(hash).copied()) else { return; };
        image.insert("base64".into(), Value::String(STANDARD.encode(bytes)));
    });
    added
}

/// Puts back the base64 of the `MEDIA_REFERENCE`s of the serialized `metadata` that images drawn by a slide of `package` match, one
/// definition at a time: the part definitions first, then the slide parts of the guided creation record, while what they add stays within
/// `budget` bytes. The limit of the record itself counts an image as its reference (`record_bytes`), so it leaves room for all of them.
fn resolve_media(metadata: &mut Value, package: &Package, budget: usize) {
    let mut media = None;
    let mut left = budget;
    for spec in part_specs(metadata) { left -= restore_definition(spec, package, &mut media, left); }
    if let Some(record) = metadata.get_mut("guided_record") { for spec in snapshot_specs(record) { left -= restore_definition(spec, package, &mut media, left); } }
}

/// Puts back the part images of `metadata`, as `read_stored` gives it, that the slides of `package` draw, within `budget` bytes; see
/// `resolve_media`.
pub(crate) fn restore_media(metadata: &mut Metadata, package: &Package, budget: usize) -> Result<()> {
    let mut value = serde_json::to_value(&*metadata)?;
    resolve_media(&mut value, package, budget);
    *metadata = serde_json::from_value(value)?;
    Ok(())
}

/// How many elements of a deck have accessibility settings.
fn described(deck: &crate::model::Deck) -> usize { deck.slides.iter().filter_map(|slide| slide.review.as_ref()).map(|review| review.accessibility.len()).sum() }

/// What opening a presentation of `archive_bytes` bytes may add to its document by putting back part images and with the report of the
/// record: what `profile` leaves of the complete document after the deck, the other metadata as it is and the archive kept as the
/// immutable origin, less a reserve for the document's own fields and for what opening and sealing may add (the mark on each generated
/// description, the stale flags). A report or a definition past it is left out instead of the whole presentation failing to open. Opening
/// and `attach` compute it from the same package and profile, so an unchanged presentation still exports byte for byte.
fn opening_room(profile: crate::limits::CapacityProfile, deck: &crate::model::Deck, metadata: &Metadata, archive_bytes: usize) -> Result<usize> {
    use crate::preflight::serialized_bytes;
    let stored = serialized_bytes(deck, usize::MAX, "deck")? + serialized_bytes(&metadata.sources, usize::MAX, "sources")? + serialized_bytes(&metadata.bindings, usize::MAX, "bindings")?
        + serialized_bytes(&metadata.references, usize::MAX, "references")? + serialized_bytes(&metadata.parts, usize::MAX, "parts")? + serialized_bytes(&metadata.guided_record, usize::MAX, "guided creation record")?
        + serialized_bytes(&metadata.ids, usize::MAX, "removed IDs")?;
    let marks = described(deck) * ",\"generated\":true".len();
    let reserve = 4096 + marks + metadata.parts.len() + metadata.bindings.len();
    Ok(profile.limits().document_bytes.saturating_sub(stored + archive_bytes.div_ceil(3) * 4 + reserve))
}

/// Why a definition whose image is still a `MEDIA_REFERENCE` after opening cannot be drawn again, for `PART_METADATA_UNMANAGED`.
pub(crate) const UNRESOLVED_MEDIA: &str = "the image refers to embedded media that no slide of the presentation draws, or that the capacity profile leaves no room to put back";

/// The path, below `value` and written like `.data.items[2].image.base64`, of the first image whose base64 is still a `MEDIA_REFERENCE`
/// that could not be put back.
pub(crate) fn unresolved_media(value: &Value) -> Option<String> {
    match value {
        Value::Object(object) if object.get("base64").and_then(Value::as_str).is_some_and(|data| data.starts_with(MEDIA_REFERENCE)) => Some(".base64".into()),
        Value::Object(object) => object.iter().find_map(|(key, child)| unresolved_media(child).map(|path| format!(".{key}{path}"))),
        Value::Array(items) => items.iter().enumerate().find_map(|(index, item)| unresolved_media(item).map(|path| format!("[{index}]{path}"))),
        _ => None,
    }
}

fn xml_bytes(value: &Value) -> usize {
    let mut writer = XmlWriter::new(Options { indent: xmlwriter::Indent::None, ..Options::default() });
    write_value(&mut writer, value);
    writer.end_document().len()
}

/// The limit error for a record of `total` bytes: the largest part definitions and the other sections with their XML sizes, and what
/// removes them.
fn size_error(metadata: &Value, total: usize) -> Error {
    let mut parts: Vec<(usize, String)> = metadata.get("parts").and_then(Value::as_array).into_iter().flatten().map(|part| {
        let field = |name: &str| part.get(name).and_then(Value::as_str).unwrap_or("?").to_owned();
        let preset = part.get("spec").and_then(|spec| spec.get("preset")).and_then(Value::as_str).unwrap_or("?");
        (xml_bytes(part), format!("slide_id={}, element_id={}, preset={preset}", field("slide_id"), field("element_id")))
    }).collect();
    parts.sort_by(|left, right| right.0.cmp(&left.0));
    let largest: Vec<String> = parts.iter().take(5).map(|(bytes, part)| format!("{part}: {bytes} bytes")).collect();
    let sections: Vec<String> = ["guided_record", "sources", "bindings", "identities", "references", "ids"].into_iter()
        .filter_map(|name| metadata.get(name).map(|section| format!("{name} {} bytes", xml_bytes(section)))).collect();
    Error::Limit(format!("provenance XML > 2 MiB ({total} bytes, limit {MAX_BYTES}); largest of {} part definitions: {}; other metadata: {}. Images that a slide draws are stored by reference and do not count. detach_part on the largest parts keeps them as native shapes, which update_part can then no longer regenerate; export_clean_copy with categories [\"definition\"] removes the whole record",
        parts.len(), if largest.is_empty() { "none".into() } else { largest.join("; ") }, if sections.is_empty() { "none".into() } else { sections.join(", ") }))
}

/// What the record says of a slide, a master or a layout: its ID, and those of its objects by their numbers in the part. `number` is the one that the
/// presentation gives it (`pptx::numbers`), and `creation` what PowerPoint writes into a part so that it can be told from others.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity { pub number: u32, #[serde(default,skip_serializing_if="Option::is_none")] pub creation: Option<u32>, pub id: String, pub objects: BTreeMap<String, String> }
/// `report` is the input that the slides were made from (`report_record`). It has a version of its own and is held as it stands in the file, so that nothing in it
/// keeps the rest from being read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Metadata { pub sources: Vec<SourceDocument>, pub bindings: Vec<SourceBinding>, pub identities: Vec<Identity>, #[serde(default,skip_serializing_if="Vec::is_empty")] pub parts: Vec<crate::parts::state::PartInstance>, #[serde(default,skip_serializing_if="Option::is_none")] pub references: Option<crate::references::ReferenceState>, #[serde(default,skip_serializing_if="Option::is_none")] pub guided_record: Option<crate::guided::GuidedRecord>, #[serde(default,skip_serializing_if="Option::is_none")] pub report: Option<Value>, #[serde(default,skip_serializing_if="crate::ids::Ids::is_empty")] pub ids: crate::ids::Ids }

/// What a file says of one of its slides, masters and layouts. `written` is the creation ID that the part has. One that two parts have, as after a copy,
/// tells neither of them from the other, and `creation` is then absent. So is `names` where the shapes of the part cannot be told apart.
struct Mark { number: u32, written: Option<u32>, creation: Option<u32>, names: Option<BTreeMap<String, String>> }

/// The slides, masters and layouts of `package` that have a number of their own, by the path of the part.
fn marks(package: &Package) -> Result<BTreeMap<String, Mark>> {
    let mut marks = BTreeMap::new();
    for (path, number) in crate::pptx::numbers(package)? {
        let parsed = parse(package.text(&path)?)?;
        let common = child(parsed.root_element(), P, "cSld");
        let written = common.and_then(|common| child(common, P, "extLst")).into_iter().flat_map(|list| list.children()).find_map(|entry| child(entry, P14, "creationId"))
            .and_then(|node| node.attribute("val")).and_then(|value| value.parse().ok());
        let names = common.and_then(|common| child(common, P, "spTree")).and_then(|tree| crate::native::names(tree, None).ok());
        marks.insert(path, Mark { number, written, creation: None, names });
    }
    let mut found: BTreeMap<u32, usize> = BTreeMap::new();
    for written in marks.values().filter_map(|mark| mark.written) { *found.entry(written).or_default() += 1; }
    for mark in marks.values_mut() { mark.creation = mark.written.filter(|written| found[written] == 1); }
    Ok(marks)
}

impl Identity {
    /// What the record says of a part of a saved file. A part without a number of its own could not be found again, so there is nothing to say.
    fn of(marks: &BTreeMap<String, Mark>, part: &NativePart, id: &str) -> Option<Self> {
        let mark = marks.get(&part.path)?;
        Some(Self { number: mark.number, creation: mark.creation, id: id.to_owned(), objects: part.nodes.iter().map(|(id, numeric)| (numeric.clone(), id.clone())).collect() })
    }

    /// Whether this is a slide, and not a master or a layout.
    pub(crate) fn is_slide(&self) -> bool { self.number < crate::pptx::FIRST_DESIGN_NUMBER }

    /// How many shapes of a part have the number and the name that they have here.
    fn shared(&self, names: &BTreeMap<String, String>) -> usize {
        names.iter().filter(|(numeric, id)| self.objects.get(*numeric) == Some(*id)).count()
    }
}

/// The record of a file beside the parts of the file that it names.
pub(crate) struct Record<'a> { pub metadata: &'a Metadata, entries: BTreeMap<String, Option<&'a Identity>> }

impl<'a> Record<'a> {
    pub(crate) fn of(package: &Package, metadata: &'a Metadata) -> Result<Self> {
        if metadata.identities.is_empty() { return Ok(Self { metadata, entries: BTreeMap::new() }); }
        let entries = marks(package)?.into_iter().filter_map(|(path, mark)| {
            let mut named = metadata.identities.iter().filter(|identity| identity.number == mark.number);
            let (Some(identity), None) = (named.next(), named.next()) else { return None; };
            Some((path, metadata.recognizes(identity, &mark).then_some(identity)))
        }).collect();
        Ok(Self { metadata, entries })
    }

    /// What the record says of the part at `path`.
    pub(crate) fn entry(&self, path: &str) -> Option<&'a Identity> { self.entries.get(path).copied().flatten() }

    /// Whether the part at `path` is another one than the record has under its number.
    pub(crate) fn another(&self, path: &str) -> bool { matches!(self.entries.get(path), Some(None)) }

    /// The IDs of the slides that the record names and the file still has.
    fn slides(&self) -> BTreeSet<String> { self.entries.values().flatten().filter(|identity| identity.is_slide()).map(|identity| identity.id.clone()).collect() }
}

/// The code of what `Metadata::settle` says.
const SLIDES_REMOVED: &str = "SLIDES_REMOVED_ELSEWHERE";

impl Metadata {
    /// Whether the part with the number of `identity` is still the same one: a program can give the number of a removed part to a new one. Two creation IDs
    /// decide it. Where only one is known, the shapes do: one has to fit `identity`, or both have none, and no other part of its kind may fit better.
    /// Where none is known, no program that writes them has saved the file, and it is enough that the shapes are not those of another part.
    fn recognizes(&self, identity: &Identity, mark: &Mark) -> bool {
        if identity.creation.is_some() && identity.creation == mark.written { return true; }
        if identity.creation.is_some() && mark.creation.is_some() { return false; }
        let unknown = identity.creation.is_none() && mark.creation.is_none();
        let Some(names) = &mark.names else { return unknown; };
        let own = identity.shared(names);
        let others = self.identities.iter().filter(|other| other.number != identity.number && other.is_slide() == identity.is_slide());
        let best = if own < names.len() { others.map(|other| other.shared(names)).max().unwrap_or(0) } else { 0 };
        if unknown { own > 0 || best == 0 } else { (own > 0 || (identity.objects.is_empty() && names.is_empty())) && best <= own }
    }

    /// Takes out what the record has of slides that are not among `live`, the IDs of the slides of the file. Their IDs are then those of removed slides,
    /// except for pages of references, whose IDs come again. Answers with a warning where more than the IDs went.
    pub(crate) fn settle(&mut self, live: &BTreeSet<String>) -> Option<String> {
        let pages = self.references.as_ref().map(|state| state.slides.clone()).unwrap_or_default();
        let gone: Vec<String> = self.identities.iter().filter(|identity| identity.is_slide() && !live.contains(&identity.id)).map(|identity| identity.id.clone()).collect();
        self.identities.retain(|identity| !identity.is_slide() || live.contains(&identity.id));
        for id in &gone { if !pages.contains(id) { self.ids.retire(id); } }
        let parts: Vec<String> = self.parts.iter().filter(|part| !live.contains(&part.slide_id)).map(|part| format!("{}/{}", part.slide_id, part.element_id)).collect();
        self.parts.retain(|part| live.contains(&part.slide_id));
        let bound: BTreeSet<String> = self.bindings.iter().filter(|binding| !live.contains(&binding.slide_id)).map(|binding| binding.slide_id.clone()).collect();
        self.bindings.retain(|binding| live.contains(&binding.slide_id));
        let page = pages.iter().find(|page| !live.contains(*page));
        if page.is_some() { self.references = None; }
        if let Some(state) = &mut self.references { state.elements.retain(|element| live.contains(&element.slide_id)); }
        let mut lost = Vec::new();
        if !parts.is_empty() { lost.push(format!("parts {}", parts.join(", "))); }
        if !bound.is_empty() { lost.push(format!("source bindings of {}", bound.into_iter().collect::<Vec<_>>().join(", "))); }
        if let Some(page) = page { lost.push(format!("the managed references, whose page {page} is gone (their texts on other slides, and their other pages, are ordinary content now)")); }
        (!lost.is_empty()).then(|| format!("{SLIDES_REMOVED}: slides that the record names are not in this file, so the document does not have what belongs to them: {}", lost.join("; ")))
    }

    /// What a document in `profile` holds of the record of a file with `archive_bytes` bytes, and the report in it. `native` is what is read from the file now, and
    /// `deck` the deck that the document was opened with, which for a large file is the first reading (`reading`). Opening and a save without an edit both ask
    /// this, so they cannot come to different answers.
    pub(crate) fn opened(mut self, profile: crate::limits::CapacityProfile, package: &Package, native: &crate::native::NativeDeck, deck: &crate::model::Deck, archive_bytes: usize, warnings: &mut Vec<String>) -> Result<(Self, Option<ReportInput>)> {
        warnings.extend(self.settle(&deck.slides.iter().map(|slide| slide.id.clone()).collect()));
        // What the record adds comes only within what the profile leaves of the complete document (issue 123): a definition past it leaves management, rather
        // than the presentation failing to open. The report gets what the definitions leave, for they can still draw their parts anew.
        let stored = self.report.take();
        let room = opening_room(profile, deck, &self, archive_bytes)?;
        restore_media(&mut self, package, room.min(MAX_RESTORED_BASE64))?;
        let report = match stored {
            Some(stored) => {
                let room = opening_room(profile, deck, &self, archive_bytes)?;
                let others = serde_json::to_value((deck, &self.sources, &self.bindings, &self.parts, &self.references, &self.guided_record, &self.ids))?;
                // The fields of the document, its warnings and the mark on each generated description are values too.
                let values = (profile.limits().json_nodes / 10 * 9).saturating_sub(crate::preflight::nodes(&others) + 1024 + described(deck));
                crate::report_record::imported(&stored, room, values, deck, &mut self.ids, warnings)
            }
            None => None,
        };
        self.parts = crate::parts::state::imported_parts(self.parts, warnings)?;
        renew_parts(&mut self.parts, package, native)?;
        self.guided_record = crate::guided::imported_record(self.guided_record, warnings);
        Ok((self, report))
    }
}

// Character references keep CR, and whitespace in attributes, out of XML end-of-line and attribute-value normalization.
fn escape(text: &str, attribute: bool) -> String {
    let escaped = quick_xml::escape::escape(text);
    let mut output = String::with_capacity(escaped.len());
    for character in escaped.chars() {
        match character {
            '\r' => output.push_str("&#13;"),
            '\n' if attribute => output.push_str("&#10;"),
            '\t' if attribute => output.push_str("&#9;"),
            character => output.push(character),
        }
    }
    output
}

fn write_value(writer: &mut XmlWriter, value: &Value) {
    match value {
        Value::Object(values) => { writer.start_element("m:object"); for (name, value) in values { writer.start_element("m:field"); writer.write_attribute("name", &escape(name, true)); write_value(writer, value); writer.end_element(); } writer.end_element(); }
        Value::Array(values) => { writer.start_element("m:array"); for value in values { write_value(writer, value); } writer.end_element(); }
        Value::Null => empty(writer, "m:null", &[]),
        value => { writer.start_element(match value { Value::String(_) => "m:string", Value::Bool(_) => "m:boolean", _ => "m:number" }); let text = value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string()); writer.write_text(&escape(&text, false)); writer.end_element(); }
    }
}

/// Rejects values that the provenance XML writer cannot store for a later read; `depth` is the value's level below the metadata root.
pub(crate) fn check_storable(value: &Value, depth: usize) -> Result<()> {
    if depth > MAX_VALUE_DEPTH { return Err(Error::Limit(format!("provenance value nesting exceeds {MAX_VALUE_DEPTH} levels"))); }
    let text = |text: &str| crate::model::valid_text(text, usize::MAX).map_err(|_| Error::Invalid("provenance value contains a character not permitted in XML 1.0".into()));
    match value {
        Value::String(value) => text(value),
        Value::Object(values) => values.iter().try_for_each(|(name, value)| { text(name)?; check_storable(value, depth + 1) }),
        Value::Array(values) => values.iter().try_for_each(|value| check_storable(value, depth + 1)),
        _ => Ok(()),
    }
}

fn read_value(node: Node<'_, '_>, depth: usize) -> Result<Value> {
    if depth > 32 || node.tag_name().namespace() != Some(NS) { return Err(Error::Limit("provenance XML shape/depth".into())); }
    match node.tag_name().name() {
        "object" => {
            let mut values = serde_json::Map::new();
            for field in node.children().filter(|node| node.is_element()) {
                if !field.has_tag_name((NS, "field")) { return Err(Error::Invalid("provenance object field".into())); }
                let name = field.attribute("name").ok_or_else(|| Error::Invalid("provenance field name".into()))?;
                let children: Vec<_> = field.children().filter(|node| node.is_element()).collect();
                if children.len() != 1 || values.contains_key(name) { return Err(Error::Invalid("duplicate or ambiguous provenance field".into())); }
                values.insert(name.into(), read_value(children[0], depth + 1)?);
            }
            Ok(Value::Object(values))
        }
        "array" => Ok(Value::Array(node.children().filter(|node| node.is_element()).map(|node| read_value(node, depth + 1)).collect::<Result<_>>()?)),
        "string" => { if node.children().any(|node| node.is_element()) { return Err(Error::Invalid("nested provenance scalar".into())); } Ok(Value::String(node.text().unwrap_or("").into())) }
        "number" => Ok(Value::Number(node.text().unwrap_or("").parse().map_err(|_| Error::Invalid("provenance number".into()))?)),
        "boolean" => match node.text() { Some("true") => Ok(Value::Bool(true)), Some("false") => Ok(Value::Bool(false)), _ => Err(Error::Invalid("provenance boolean".into())) },
        "null" => Ok(Value::Null),
        _ => Err(Error::Unsupported("provenance XML value".into())),
    }
}

fn validate_resources(metadata: &Metadata) -> Result<()> {
    if metadata.sources.len() > 8 || metadata.bindings.len() > 4096
        || metadata.identities.len() > crate::limits::MAX_PROVENANCE_IDENTITIES
        || metadata.identities.iter().any(|entry| entry.objects.len() > crate::limits::STANDARD.elements_per_slide)
        || metadata.identities.iter().map(|entry| entry.objects.len()).sum::<usize>() > crate::limits::STANDARD.elements_total {
        return Err(Error::Limit("provenance resources".into()));
    }
    if let Some(record)=&metadata.guided_record {crate::guided::validate_record(record)?;}
    metadata.ids.check()
}

/// The record as XML, and how it has the report. No save fails because of the report, and no file fails to open because of it: where the record is too large with
/// it, takes more than `room` bytes of an opened document (`report_room`), or cannot be read again, its largest pictures are in it by name only, and if that is
/// not enough, the report is left out.
fn encode(metadata: &Metadata, package: &Package, room: usize) -> Result<(Vec<u8>, Option<Kept>)> {
    validate_resources(metadata)?;
    let mut value = serde_json::to_value(metadata)?;
    reference_media(&mut value, package)?;
    if metadata.report.is_none() { return Ok((written(&value)?, None)); }
    let mut named = 0;
    loop {
        let over = match written(&value) {
            Ok(xml) => {
                let over = as_origin(&xml, room)?.saturating_sub(room);
                if over == 0 { return Ok((xml, Some(if named == 0 { Kept::Whole } else { Kept::Named(named) }))); }
                over
            }
            // The root element takes a few bytes too.
            Err(_) => (xml_bytes(&value) + 256).saturating_sub(MAX_BYTES),
        };
        let more = if over > 0 { crate::report_pictures::name_largest(&mut value["report"], over) } else { 0 };
        if more == 0 { break; }
        named += more;
    }
    if let Some(value) = value.as_object_mut() { value.remove("report"); }
    Ok((written(&value)?, Some(Kept::Left)))
}

/// What a part takes in the document that its file is opened as, which has the archive as base64. It is only measured where the part could be over `room`.
fn as_origin(part: &[u8], room: usize) -> Result<usize> {
    let encoded = |bytes: usize| bytes.div_ceil(3) * 4;
    let most = encoded(part.len());
    if most <= room { Ok(most) } else { crate::package::packed(part).map(encoded) }
}

/// How much of the document that the file is opened as may be its record with the report. `archive_bytes` are those of the file without the record. Where the file has no
/// room in this profile even without the report, leaving it out would not help. Some of the room stays for edits.
fn report_room(document: &Document, metadata: &Metadata, archive_bytes: usize) -> Result<usize> {
    let room = opening_room(document.capacity_profile, &document.deck, metadata, archive_bytes)?;
    Ok(if room == 0 { usize::MAX } else { room.saturating_sub(crate::report_pictures::RESERVE).max(room / 2) })
}

fn written(value: &Value) -> Result<Vec<u8>> {
    check_storable(value, 0)?;
    let mut writer = XmlWriter::new(Options { indent: xmlwriter::Indent::None, ..Options::default() });
    writer.start_element("m:provenance"); writer.write_attribute("xmlns:m", NS); write_value(&mut writer, value); writer.end_element();
    let xml = writer.end_document();
    if xml.len() > MAX_BYTES { return Err(size_error(value, xml.len())); }
    let document = parse(&xml).map_err(|error| Error::Limit(format!("provenance XML would not reopen: {error}")))?;
    let children: Vec<_> = document.root_element().children().filter(|node| node.is_element()).collect();
    if children.len() != 1 || read_value(children[0], 0)? != *value { return Err(Error::Invalid("provenance XML does not preserve metadata exactly".into())); }
    Ok(xml.into_bytes())
}

/// Whether the record of a file has the input that the presentation was made from.
pub(crate) fn has_input(bytes: &[u8]) -> Result<bool> {
    Ok(read_stored(&Package::open(bytes.to_vec())?)?.is_some_and(|(_, metadata)| metadata.guided_record.is_some() || metadata.report.is_some()))
}

// Finds the root element namespace without loading the whole part, so unrelated Custom XML stays opaque regardless of size.
// The declaration is unescaped like an XML parser would, so `&#49;` or `&#x31;` spellings of the same URI still match.
fn root_namespace(bytes: &[u8]) -> Option<String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_reader(bytes);
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                let declaration = match element.name().prefix() { Some(prefix) => [b"xmlns:".as_slice(), prefix.as_ref()].concat(), None => b"xmlns".to_vec() };
                let mut namespace = String::new();
                for attribute in element.attributes() {
                    let attribute = attribute.ok()?;
                    if attribute.key.as_ref() == declaration.as_slice() { namespace = attribute.decode_and_unescape_value(reader.decoder()).ok()?.into_owned(); }
                }
                return Some(namespace);
            }
            Ok(Event::Eof) | Err(_) => return None,
            Ok(_) => buffer.clear(),
        }
    }
}

/// The Custom XML parts of the presentation.
fn custom_xml(package: &Package) -> Result<BTreeSet<String>> {
    let roots = relationship_targets(package, "", "officeDocument")?;
    let main = roots.values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    Ok(relationship_targets(package, main, "customXml")?.into_values().collect())
}

/// The records in `package` that another version of AISlide wrote. Nothing in them is read, so no such record can keep a presentation from opening.
pub(crate) fn other_versions(package: &Package) -> Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();
    for path in custom_xml(package)? {
        if root_namespace(package.part(&path)?).is_some_and(|namespace| namespace != NS && namespace.starts_with(FAMILY)) { found.insert(path); }
    }
    Ok(found)
}

/// These records with what only they lead to: PowerPoint gives a Custom XML part another part with its properties.
fn with_properties(package: &Package, mut records: BTreeSet<String>) -> Result<BTreeSet<String>> {
    if records.is_empty() { return Ok(records); }
    let relations = crate::package_use::relationships(package, false)?;
    let of = |record: bool| relations.iter().filter(|relation| records.contains(&relation.source) == record).filter_map(|relation| relation.target.clone()).collect::<BTreeSet<_>>();
    let properties: Vec<_> = of(true).difference(&of(false)).cloned().collect();
    let names = package.part_names();
    let paths: Vec<_> = records.iter().map(|record| relations_path(record)).filter(|path| names.contains(path.as_str())).collect();
    records.extend(properties);
    records.extend(paths);
    Ok(records)
}

/// The parts of `package` that are records of AISlide, of this version and of others, with what belongs to them.
pub(crate) fn parts_of_records(package: &Package) -> Result<BTreeSet<String>> {
    let mut records = other_versions(package)?;
    records.extend(read_stored(package)?.map(|(path, _)| path));
    with_properties(package, records)
}

/// Takes out the records of other versions, which do not say what an edited presentation has, and can hold texts and sources that it no longer shows.
pub(crate) fn remove_other_versions(package: &mut Package) -> Result<()> {
    let others = with_properties(package, other_versions(package)?)?;
    crate::package_use::remove_parts(package, &others)
}

/// Takes removed slides out of the record: their IDs, and what belongs to those that another program removed. The report goes too. A template and a document
/// made from one are new: these slides were never in them, and no report made theirs.
pub(crate) fn forget_removed(package: &mut Package) -> Result<()> {
    let Some((path, mut metadata)) = read_stored(package)? else { return Ok(()); };
    let live = Record::of(package, &metadata)?.slides();
    if metadata.ids.is_empty() && metadata.report.is_none() && metadata.identities.iter().all(|identity| !identity.is_slide() || live.contains(&identity.id)) { return Ok(()); }
    metadata.settle(&live);
    metadata.ids = Default::default();
    metadata.report = None;
    let (encoded, _) = encode(&metadata, package, usize::MAX)?;
    package.replace_part(&path, encoded)
}

/// What opening a presentation with a record of another version says.
pub(crate) const OTHER_VERSION: &str = "PROVENANCE_FROM_OTHER_VERSION: another version of AISlide saved this presentation. It opens like any other presentation and can be edited, but what that version recorded is not read: the definitions of its parts, its sources, its managed references and the input that it was made from. The first edit removes that record from the file";

fn is_aislide_part(path: &str, bytes: &[u8]) -> bool {
    match root_namespace(bytes) {
        Some(namespace) => namespace == NS,
        // An unreadable part still counts as AISlide-owned when it uses the name AISlide writes, so corrupt metadata is reported.
        None => path.to_ascii_lowercase().starts_with("customxml/aislide-provenance"),
    }
}

/// The record of `package` with its part images put back within `MAX_RESTORED_BASE64`; see `restore_media`.
pub(crate) fn read(package: &Package) -> Result<Option<(String, Metadata)>> {
    let mut found = read_stored(package)?;
    if let Some((_, metadata)) = found.as_mut() { restore_media(metadata, package, MAX_RESTORED_BASE64)?; }
    Ok(found)
}

/// The record of `package` as written: part images that a slide draws are still `MEDIA_REFERENCE`s.
pub(crate) fn read_stored(package: &Package) -> Result<Option<(String, Metadata)>> {
    let mut found = None;
    for path in custom_xml(package)? {
        if !is_aislide_part(&path, package.part(&path)?) { continue; }
        let xml = package.text(&path)?;
        if xml.len() > MAX_BYTES { return Err(Error::Limit("custom provenance XML > 2 MiB".into())); }
        let document = parse(xml)?;
        if !document.root_element().has_tag_name((NS, "provenance")) { continue; }
        if found.is_some() { return Err(Error::Invalid("multiple AISlide provenance parts".into())); }
        let children: Vec<_> = document.root_element().children().filter(|node| node.is_element()).collect();
        if children.len() != 1 { return Err(Error::Invalid("provenance root must contain one object".into())); }
        let value: Metadata = serde_json::from_value(read_value(children[0], 0)?)?;
        validate_resources(&value)?;
        found = Some((path, value));
    }
    Ok(found)
}

/// Writes the record of `document` into its presentation. `notes` gets what there is to say about the report in it.
pub(crate) fn attach(bytes: Vec<u8>, document: &Document, notes: &mut Vec<String>) -> Result<Vec<u8>> {
    let _phase = crate::timing::span(crate::timing::Phase::Save);
    attach_record(bytes, document, true, notes)
}

/// `attach` whose record always holds exactly what `document` holds. An unchanged presentation otherwise keeps its record when the document
/// differs from it only by what opening left out, such as a definition whose image another editor replaced: that is pre-edit text that a
/// clean copy must not keep, even when it removes nothing else from the package.
pub(crate) fn attach_exact(bytes: Vec<u8>, document: &Document, notes: &mut Vec<String>) -> Result<Vec<u8>> {
    attach_record(bytes, document, false, notes)
}

/// A part record has the digest of the drawing as it was read back when the file was saved. The same file can be read otherwise when it opens again: a large
/// one opens in the first reading (`reading`), which takes a rectangle with a line and without words for a text, and PowerPoint writes in its own way what
/// nobody has edited. Where the XML of a part still says what the record has the digest of, nobody has changed the part, and the record gets the digest of
/// what `native` makes of it.
pub(crate) fn renew_parts(parts: &mut [crate::parts::state::PartInstance], package: &Package, native: &crate::native::NativeDeck) -> Result<()> {
    use crate::parts::state::{native_hash, render_hash, render_matches};
    for part in parts {
        let Some(now) = native.deck.slides.iter().find(|slide| slide.id == part.slide_id).and_then(|slide| slide.elements.iter().find(|element| element.bounds().0 == part.element_id)) else { continue; };
        if render_matches(now, part.digest()) || part.native_sha256.is_none() { continue; }
        if native_hash(package, native, &part.slide_id, &part.element_id).ok() == part.native_sha256 { *part.digest_mut() = render_hash(now)?; }
    }
    Ok(())
}

fn attach_record(bytes: Vec<u8>, document: &Document, keep_unchanged: bool, notes: &mut Vec<String>) -> Result<Vec<u8>> {
    let mut package = Package::open(bytes.clone())?;
    let bytes = if keep_unchanged || other_versions(&package)?.is_empty() { bytes } else {
        crate::review::ensure_native_write(&package, "provenance update")?;
        remove_other_versions(&mut package)?;
        package.save()?
    };
    let stored = read_stored(&package)?;
    let existing = stored.clone().map(|(path, mut metadata)| restore_media(&mut metadata, &package, MAX_RESTORED_BASE64).map(|()| (path, metadata))).transpose()?;
    let native = crate::native::read_for(&package, document)?;
    let different_ids = native.deck.slides.iter().map(|slide| &slide.id).ne(document.deck.slides.iter().map(|slide| &slide.id))
        || document.deck.design.as_ref().is_some_and(|design| native.masters.iter().map(|master| &master.id).ne(design.masters.iter().map(|master| &master.id)) || native.layouts.iter().map(|layout| &layout.id).ne(design.layouts.iter().map(|layout| &layout.id)));
    // An opened file that is written without a change stays as it is, also where a slide was added and taken back since.
    let unchanged = keep_unchanged && document.origin.as_ref().is_some_and(|origin| origin.sha256 == format!("{:x}", Sha256::digest(&bytes)));
    let (report, gone) = crate::report_record::stored(document.report.as_ref(), &document.deck)?;
    let mut say = |kept: Option<Kept>, unread: &[crate::report::Section]| notes.extend(crate::report_record::note(kept, &gone, unread));
    if document.sources.is_empty() && document.bindings.is_empty() && document.parts.is_empty() && document.references.is_none() && document.guided_record.is_none() && report.is_none() && existing.is_none() && !different_ids && (unchanged || document.ids.is_empty()) { say(None, &[]); return Ok(bytes); }
    let marks = marks(&package)?;
    let mut identities: Vec<Identity> = native.slides.iter().zip(&document.deck.slides).filter_map(|(part, slide)| Identity::of(&marks, part, &slide.id)).collect();
    if let Some(design) = document.deck.design.as_ref().or(native.deck.design.as_ref()) {
        identities.extend(native.masters.iter().zip(&design.masters).filter_map(|(part, master)| Identity::of(&marks, part, &master.id)));
        identities.extend(native.layouts.iter().zip(&design.layouts).filter_map(|(part, layout)| Identity::of(&marks, part, &layout.id)));
    }
    let mut parts=document.parts.clone();
    for part in &mut parts {
        if !part.edited() {
            let slide_index=document.deck.slides.iter().position(|slide|slide.id==part.slide_id).ok_or_else(||Error::Invalid("part slide identity".into()))?;
            let native_slide=&native.deck.slides[slide_index];
            let element=native_slide.elements.iter().find(|element|element.bounds().0==part.element_id).ok_or_else(||Error::Invalid("exported part cannot be reopened".into()))?;
            *part.digest_mut()=crate::parts::state::render_hash(element)?;
            part.native_sha256=Some(crate::parts::state::native_hash(&package,&native,&native_slide.id,&part.element_id)?);
        } else if let Some(old)=existing.as_ref().and_then(|(_,metadata)|metadata.parts.iter().find(|old|old.slide_id==part.slide_id && old.element_id==part.element_id)) {
            part.stale=old.stale;
            // The digest of the file is that of what the former definition drew. Beside another definition it would vouch for a drawing that this one never made.
            if crate::canonical::bytes(&old.spec)?!=crate::canonical::bytes(&part.spec)? {part.native_sha256=None;}
        }
    }
    let references = document.references.as_ref().map(|state| crate::references::exported_state(state, &document.deck, &native.deck)).transpose()?;
    let metadata = Metadata { sources: document.sources.clone(), bindings: document.bindings.clone(), identities, parts, references, guided_record: document.guided_record.clone(), report, ids: document.ids.clone() };
    if existing.as_ref().is_some_and(|(_, old)| crate::canonical::bytes(old).ok() == crate::canonical::bytes(&metadata).ok()) { say(metadata.report.as_ref().map(|_| Kept::Whole), &[]); return Ok(bytes); }
    if unchanged {
        if let Some((_, old)) = &stored {
            // The unchanged presentation keeps its record when the document differs from it only by what opening left out: what belongs to
            // slides that are gone, and a report and definitions that it could not read, or that had no room.
            let first = if native.differs && document.origin.as_ref().is_some_and(|origin| crate::reading::is_first(&origin.reading)) { Some(crate::native::read_first(&package)?) } else { None };
            let deck = &first.as_ref().unwrap_or(&native).deck;
            let (mut readable, report) = old.clone().opened(document.capacity_profile, &package, &native, deck, bytes.len(), &mut Vec::new())?;
            (readable.report, _) = crate::report_record::stored(report.as_ref(), deck)?;
            readable.ids = metadata.ids.clone();
            // Another program changes the names of shapes and adds creation IDs. That is no edit of the document.
            if !different_ids { readable.identities = metadata.identities.clone(); }
            if crate::canonical::bytes(&readable)? == crate::canonical::bytes(&metadata)? {
                say(old.report.as_ref().map(|_| Kept::Whole), &crate::report_record::unread(old.report.as_ref(), document.report.as_ref()));
                return Ok(bytes);
            }
        }
    }
    crate::review::ensure_native_write(&package, "provenance update")?;
    remove_other_versions(&mut package)?;
    let room = if metadata.report.is_none() { usize::MAX } else {
        let replaced = existing.as_ref().map(|(path, _)| package.part(path).and_then(crate::package::packed)).transpose()?.unwrap_or(0);
        report_room(document, &metadata, bytes.len().saturating_sub(replaced))?
    };
    let (encoded, kept) = encode(&metadata, &package, room)?;
    say(kept, &[]);
    if let Some((path, _)) = existing { package.replace_part(&path, encoded)?; return package.save(); }
    let mut index = 1;
    let path = loop { let path = format!("customXml/aislide-provenance{index}.xml"); if !package.part_names().iter().any(|name| name.eq_ignore_ascii_case(&path)) { break path; } index += 1; };
    package.add_part(path.clone(), encoded)?;
    let main = relationship_targets(&package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    let relation_path = relations_path(&main); let xml = package.text(&relation_path)?.to_owned(); let parsed = parse(&xml)?;
    let mut counter = 1;
    let id = loop { let candidate = format!("rIdAislideProvenance{counter}"); if !parsed.root_element().children().any(|node| node.attribute("Id") == Some(&candidate)) { break candidate; } counter += 1; };
    let relation = format!("<Relationship xmlns=\"{REL}\" Id=\"{id}\" Type=\"{}/customXml\" Target=\"/{path}\"/>", crate::native::R);
    let mut edits = Vec::new(); insert_child(&xml, parsed.root_element(), &relation, None, &mut edits)?; package.replace_part(&relation_path, apply(xml, edits)?)?;
    let xml = package.text("[Content_Types].xml")?.to_owned(); let parsed = parse(&xml)?;
    let entry = format!("<Override xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\" PartName=\"/{path}\" ContentType=\"application/xml\"/>");
    let mut edits = Vec::new(); insert_child(&xml, parsed.root_element(), &entry, None, &mut edits)?; package.replace_part("[Content_Types].xml", apply(xml, edits)?)?;
    package.save()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A file can have the digest of a part as the first reading read it back, which takes the empty frame around a screenshot for a text. The part stays a managed one, whatever the reading of the record was, as long as the XML is what the record says, and a save without an edit leaves the file as it is.
    #[test]
    fn a_part_that_the_first_reading_recorded_stays_managed() {
        let run = |request: Value| crate::execute_request(request).unwrap();
        let catalog = run(json!({"op":"part_catalog"}));
        let example = catalog["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "list-enumeration/screenshot-callouts").unwrap()["example"].clone();
        let created = run(json!({"op":"create_presentation","id":"frame","title":"Frame","setup":{}}));
        let document = created.get("document").unwrap_or(&created);
        let made = run(json!({"op":"insert_part","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"id":"part","spec":example}));
        let saved = run(json!({"op":"export_presentation","document":made["document"]}));
        let mut package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
        let [before, now] = [crate::native::read_first(&package), crate::native::read(&package)].map(|native| crate::parts::state::render_hash(native.unwrap().deck.slides[0].elements.last().unwrap()).unwrap());
        assert_ne!(before, now);
        let (path, stored) = read_stored(&package).unwrap().unwrap();
        let native = stored.parts[0].native_sha256.clone().unwrap();
        let record = package.text(&path).unwrap().to_owned();
        let other = "0".repeat(64);
        for (from, to, stale) in [(&now, &before, false), (&now, &now, false), (&now, &other, false), (&native, &other, true)] {
            assert!(record.contains(from));
            package.replace_part(&path, record.replace(from, to).into_bytes()).unwrap();
            let bytes = STANDARD.encode(package.save().unwrap());
            let opened = run(json!({"op":"open_presentation","id":"again","base64":bytes}))["document"].clone();
            assert_eq!((&opened["origin"]["reading"], &opened["parts"][0]["stale"]), (&json!(2), &json!(stale)));
            assert!(run(json!({"op":"export_presentation","document":opened}))["base64"] == bytes, "a save without an edit");
        }
    }

    #[test]
    fn restoring_media_references_stops_at_the_budget_one_definition_at_a_time() {
        // A hand-made record may name one drawn picture many times: what reading puts back stays within the budget, and a definition past
        // it stays as written, so it leaves management instead of growing without bound. A definition comes back whole or not at all: half
        // of one would leave management anyway and only take budget from the definitions after it.
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(16, 16, |x, y| image::Rgba([(x * 37 ^ y * 91) as u8, (x * y * 13) as u8, (x + y * 7) as u8, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let encoded = STANDARD.encode(&png);
        let picture = json!({"type":"picture","id":"shot","x":0,"y":0,"width":64,"height":64,"base64":encoded,"mime_type":"image/png","alt":"Synthetic picture"});
        let slide = json!({"id":"slide-1","title":"Budget","background":"FFFFFF","notes":"Synthetic","elements":[picture]});
        let document = crate::execute_request(json!({"op":"new_document","id":"budget","deck":{"version":1,"title":"Budget","width":1280,"height":720,"slides":[slide]}})).unwrap();
        let exported = crate::execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
        let reference = format!("{MEDIA_REFERENCE}{:x}", Sha256::digest(&png));
        let added = growth(&png);
        assert_eq!(added, encoded.len() - reference.len());
        let spec = |count: usize| json!({"data":{"items":vec![json!({"base64":reference,"mime_type":"image/png"}); count]}});
        let restored = |spec: &Value| spec["data"]["items"].as_array().unwrap().iter().map(|item| item["base64"] == encoded.as_str()).collect::<Vec<bool>>();
        // Room for four images: the first definition (two) and the last (one) come back, and the second (three) does not fit what is left.
        let mut metadata = json!({"parts":[{"spec":spec(2)},{"spec":spec(3)},{"spec":spec(1)}]});
        resolve_media(&mut metadata, &package, added * 4);
        let parts: Vec<Vec<bool>> = metadata["parts"].as_array().unwrap().iter().map(|part| restored(&part["spec"])).collect();
        assert_eq!(parts, [vec![true, true], vec![false, false, false], vec![true]]);
        assert_eq!(unresolved_media(&metadata["parts"][1]["spec"]).as_deref(), Some(".data.items[0].base64"));
        // The slide parts of a guided creation record come back after the part definitions, from the same budget.
        let mut metadata = json!({"parts":[{"spec":spec(1)}],"guided_record":{"version":1,"input":{"title":"","slides":[{"id":"a","part":spec(1)},{"id":"b","part":null},{"id":"c","part":spec(1)}]}}});
        resolve_media(&mut metadata, &package, added * 2);
        let slides = &metadata["guided_record"]["input"]["slides"];
        assert_eq!([restored(&metadata["parts"][0]["spec"]), restored(&slides[0]["part"]), restored(&slides[2]["part"])], [vec![true], vec![true], vec![false]]);
        assert!(slides[1]["part"].is_null());
        // The limit of the record counts an image as its reference, so a record whose text fills it gets its images back all the same.
        let mut record = json!({"version":1,"input":{"title":"","slides":[{"id":"a","part":spec(2)}]}});
        let size = record_bytes(&mut record).unwrap();
        assert_eq!(size, serde_json::to_vec(&record).unwrap().len());
        record["input"]["title"] = json!("x".repeat(crate::guided::MAX_RECORD_BYTES - size));
        let mut metadata = json!({"guided_record":record});
        resolve_media(&mut metadata, &package, MAX_RESTORED_BASE64);
        assert_eq!(restored(&metadata["guided_record"]["input"]["slides"][0]["part"]), [true, true]);
        assert_eq!(record_bytes(&mut metadata["guided_record"]).unwrap(), crate::guided::MAX_RECORD_BYTES);
        // A picture that no slide draws never comes back.
        let mut metadata = json!({"parts":[{"spec":{"data":{"image":{"base64":format!("{MEDIA_REFERENCE}{}", "0".repeat(64)),"mime_type":"image/png"}}}}]});
        resolve_media(&mut metadata, &package, MAX_RESTORED_BASE64);
        assert_eq!(unresolved_media(&metadata["parts"][0]["spec"]).as_deref(), Some(".data.image.base64"));
    }

    #[test]
    fn issue147_a_record_keeps_undrawn_images_only_while_its_limit_has_room_for_them() {
        let document = crate::execute_request(json!({"op":"new_document","id":"undrawn","deck":{"version":1,"title":"Undrawn","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Undrawn","background":"FFFFFF","notes":"","elements":[]}]}})).unwrap();
        let exported = crate::execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
        let image = |fill: u8, bytes: usize| json!({"data":{"image":{"base64":STANDARD.encode(vec![fill; bytes]),"mime_type":"image/png"}}});
        let kept = |sizes: &[usize]| {
            let slides: Vec<Value> = sizes.iter().enumerate().map(|(index, bytes)| json!({"id":format!("s{index}"),"part":image(index as u8, *bytes)})).collect();
            let mut metadata = json!({"guided_record":{"version":1,"input":{"title":"","slides":slides}}});
            assert!(record_bytes(&mut metadata["guided_record"]).unwrap() < 2048);
            reference_media(&mut metadata, &package).unwrap();
            assert!(serde_json::to_vec(&metadata["guided_record"]).unwrap().len() <= crate::guided::MAX_RECORD_BYTES);
            metadata["guided_record"]["input"]["slides"].as_array().unwrap().iter().map(|slide| unresolved_media(&slide["part"]).is_none()).collect::<Vec<bool>>()
        };
        assert_eq!(kept(&[300_000, 300_000]), [true, true]);
        assert_eq!(kept(&[300_000, 700_000, 1_000]), [true, false, true]);
        assert_eq!(kept(&[900_000, 3_000, 900_000]), [false, true, false]);
    }
}
