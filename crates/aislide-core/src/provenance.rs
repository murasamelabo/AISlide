use crate::{data_report::SourceBinding, document::Document, native::{REL, relations_path}, native_save::{apply, insert_child}, package::Package, pptx::{empty, parse, relationship_targets}, sources::SourceDocument, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use roxmltree::Node;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use xmlwriter::{Options, XmlWriter};

const NS: &str = "urn:aislide:provenance:1";
const MAX_BYTES: usize = 2 * 1024 * 1024;
// Each JSON level adds a value element and a field element below the root, so 30 levels fit the 64-level XML reader limit.
pub(crate) const MAX_VALUE_DEPTH: usize = 30;
/// A part definition stores each image that a slide of the package already draws as this prefix and the SHA-256 of the image's bytes,
/// in the place of the bytes' base64: inline base64 kept every screenshot a second time and counted it against the 2 MiB limit (issue
/// 123). The value stays a string, so a reader that predates references still opens the file; it only cannot draw the part again from
/// that image. `read` puts the base64 of the drawn image back, within `MAX_RESTORED_BASE64`; a reference that no drawn image matches, or
/// that would pass that budget, is left as written, and opening the presentation then leaves that record unmanaged
/// (`PART_METADATA_UNMANAGED`).
pub(crate) const MEDIA_REFERENCE: &str = "aislide-media:sha256:";

/// The most base64 that `read` puts back for references: the largest complete document that a capacity profile allows. The parts of a
/// document that AISlide wrote never restore more, and a small record that names one large picture many times cannot make reading it
/// allocate without bound.
pub(crate) const MAX_RESTORED_BASE64: usize = crate::limits::LARGE.document_bytes;

/// The images that the slides of `package` draw, by the SHA-256 of their bytes. Unreadable relationships are skipped, so an image is
/// then kept inline or left unresolved rather than misread.
fn drawn_media(package: &Package) -> BTreeMap<String, &[u8]> {
    let image = crate::pptx::relationship_type("image");
    let mut media = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for slide in crate::pptx::slide_paths(package).unwrap_or_default() {
        let Ok(parsed) = package.text(&relations_path(&slide)).and_then(parse) else { continue; };
        for relation in parsed.root_element().children().filter(|node| node.has_tag_name((REL, "Relationship")) && node.attribute("Type") == Some(image.as_str()) && node.attribute("TargetMode").is_none_or(|mode| mode == "Internal")) {
            let Some(target) = relation.attribute("Target").and_then(|target| crate::pptx::resolve(&slide, target).ok()) else { continue; };
            if !seen.insert(target.clone()) { continue; }
            if let Ok(bytes) = package.part(&target) { media.entry(format!("{:x}", Sha256::digest(bytes))).or_insert(bytes); }
        }
    }
    media
}

/// Calls `visit` with every image of a serialized part definition: an object with string `base64` and `mime_type`, as `GraphIcon` is.
fn visit_images(value: &mut Value, visit: &mut dyn FnMut(&mut serde_json::Map<String, Value>)) {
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

/// Replaces the base64 of each part image that a slide of `package` draws with a `MEDIA_REFERENCE` to it.
fn reference_media(metadata: &mut Value, package: &Package) {
    let mut media = None;
    for spec in part_specs(metadata) {
        visit_images(spec, &mut |image| {
            let Some(Ok(bytes)) = image.get("base64").and_then(Value::as_str).map(|data| STANDARD.decode(data)) else { return; };
            let hash = format!("{:x}", Sha256::digest(&bytes));
            if media.get_or_insert_with(|| drawn_media(package)).contains_key(&hash) { image.insert("base64".into(), Value::String(format!("{MEDIA_REFERENCE}{hash}"))); }
        });
    }
}

/// Puts back the base64 of each `MEDIA_REFERENCE` that an image drawn by a slide of `package` matches, while the base64 put back stays
/// within `budget` bytes.
fn resolve_media(metadata: &mut Value, package: &Package, budget: usize) {
    let mut media = None;
    let mut left = budget;
    for spec in part_specs(metadata) {
        visit_images(spec, &mut |image| {
            let Some(hash) = image.get("base64").and_then(Value::as_str).and_then(|data| data.strip_prefix(MEDIA_REFERENCE)).map(str::to_owned) else { return; };
            let Some(bytes) = media.get_or_insert_with(|| drawn_media(package)).get(&hash) else { return; };
            let Some(rest) = left.checked_sub(bytes.len().div_ceil(3) * 4) else { return; };
            left = rest;
            image.insert("base64".into(), Value::String(STANDARD.encode(bytes)));
        });
    }
}

/// The path, below `value` and written like `.data.items[2].image.base64`, of the first image whose base64 is still a `MEDIA_REFERENCE`
/// that `read` could not resolve.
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
    let sections: Vec<String> = ["guided_record", "sources", "bindings", "identities", "references"].into_iter()
        .filter_map(|name| metadata.get(name).map(|section| format!("{name} {} bytes", xml_bytes(section)))).collect();
    Error::Limit(format!("provenance XML > 2 MiB ({total} bytes, limit {MAX_BYTES}); largest of {} part definitions: {}; other metadata: {}. Images that a slide draws are stored by reference and do not count. detach_part on the largest parts keeps them as native shapes, which update_part can then no longer regenerate; export_clean_copy with categories [\"custom_xml\"] removes all part definitions",
        parts.len(), if largest.is_empty() { "none".into() } else { largest.join("; ") }, if sections.is_empty() { "none".into() } else { sections.join(", ") }))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity { pub part: String, pub id: String, pub objects: BTreeMap<String, String> }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Metadata { pub version: u32, pub sources: Vec<SourceDocument>, pub bindings: Vec<SourceBinding>, pub identities: Vec<Identity>, #[serde(default,skip_serializing_if="Vec::is_empty")] pub parts: Vec<crate::parts::state::PartInstance>, #[serde(default,skip_serializing_if="Option::is_none")] pub references: Option<crate::references::ReferenceState>, #[serde(default,skip_serializing_if="Option::is_none")] pub guided_record: Option<crate::guided::GuidedRecord> }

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
    Ok(())
}

fn encode(metadata: &Metadata, package: &Package) -> Result<Vec<u8>> {
    validate_resources(metadata)?;
    let mut value = serde_json::to_value(metadata)?;
    reference_media(&mut value, package);
    check_storable(&value, 0)?;
    let mut writer = XmlWriter::new(Options { indent: xmlwriter::Indent::None, ..Options::default() });
    writer.start_element("m:provenance"); writer.write_attribute("xmlns:m", NS); write_value(&mut writer, &value); writer.end_element();
    let xml = writer.end_document();
    if xml.len() > MAX_BYTES { return Err(size_error(&value, xml.len())); }
    let document = parse(&xml).map_err(|error| Error::Limit(format!("provenance XML would not reopen: {error}")))?;
    let children: Vec<_> = document.root_element().children().filter(|node| node.is_element()).collect();
    if children.len() != 1 || read_value(children[0], 0)? != value { return Err(Error::Invalid("provenance XML does not preserve metadata exactly".into())); }
    Ok(xml.into_bytes())
}

pub(crate) fn has_guided_record(bytes: &[u8]) -> Result<bool> {
    Ok(read(&Package::open(bytes.to_vec())?)?.is_some_and(|(_, metadata)| metadata.guided_record.is_some()))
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

fn is_aislide_part(path: &str, bytes: &[u8]) -> bool {
    match root_namespace(bytes) {
        Some(namespace) => namespace == NS,
        // An unreadable part still counts as AISlide-owned when it uses the name AISlide writes, so corrupt metadata is reported.
        None => path.to_ascii_lowercase().starts_with("customxml/aislide-provenance"),
    }
}

pub(crate) fn read(package: &Package) -> Result<Option<(String, Metadata)>> {
    let roots = relationship_targets(package, "", "officeDocument")?;
    let main = roots.values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    let targets = relationship_targets(package, main, "customXml")?;
    let mut found = None;
    for path in targets.values() {
        if !is_aislide_part(path, package.part(path)?) { continue; }
        let xml = package.text(path)?;
        if xml.len() > MAX_BYTES { return Err(Error::Limit("custom provenance XML > 2 MiB".into())); }
        let document = parse(xml)?;
        if !document.root_element().has_tag_name((NS, "provenance")) { continue; }
        if found.is_some() { return Err(Error::Invalid("multiple AISlide provenance parts".into())); }
        let children: Vec<_> = document.root_element().children().filter(|node| node.is_element()).collect();
        if children.len() != 1 { return Err(Error::Invalid("provenance root must contain one object".into())); }
        let mut value = read_value(children[0], 0)?;
        resolve_media(&mut value, package, MAX_RESTORED_BASE64);
        let value: Metadata = serde_json::from_value(value)?;
        if value.version != 1 { return Err(Error::Unsupported("provenance version".into())); }
        validate_resources(&value)?;
        found = Some((path.clone(), value));
    }
    Ok(found)
}

pub(crate) fn attach(bytes: Vec<u8>, document: &Document) -> Result<Vec<u8>> {
    let mut package = Package::open(bytes.clone())?;
    let existing = read(&package)?;
    let native = crate::native::read(&package)?;
    let different_ids = native.deck.slides.iter().map(|slide| &slide.id).ne(document.deck.slides.iter().map(|slide| &slide.id))
        || document.deck.design.as_ref().is_some_and(|design| native.masters.iter().map(|master| &master.id).ne(design.masters.iter().map(|master| &master.id)) || native.layouts.iter().map(|layout| &layout.id).ne(design.layouts.iter().map(|layout| &layout.id)));
    if document.sources.is_empty() && document.bindings.is_empty() && document.parts.is_empty() && document.references.is_none() && document.guided_record.is_none() && existing.is_none() && !different_ids { return Ok(bytes); }
    let mut identities = Vec::new();
    for (part, slide) in native.slides.iter().zip(&document.deck.slides) { identities.push(Identity { part: part.path.clone(), id: slide.id.clone(), objects: part.nodes.iter().map(|(id, numeric)| (numeric.clone(), id.clone())).collect() }); }
    if let Some(design) = document.deck.design.as_ref().or(native.deck.design.as_ref()) {
        for (part, master) in native.masters.iter().zip(&design.masters) { identities.push(Identity { part: part.path.clone(), id: master.id.clone(), objects: part.nodes.iter().map(|(id, numeric)| (numeric.clone(), id.clone())).collect() }); }
        for (part, layout) in native.layouts.iter().zip(&design.layouts) { identities.push(Identity { part: part.path.clone(), id: layout.id.clone(), objects: part.nodes.iter().map(|(id, numeric)| (numeric.clone(), id.clone())).collect() }); }
    }
    let mut parts=document.parts.clone();
    for part in &mut parts {
        if !part.stale {
            let slide_index=document.deck.slides.iter().position(|slide|slide.id==part.slide_id).ok_or_else(||Error::Invalid("part slide identity".into()))?;
            let native_slide=&native.deck.slides[slide_index];
            let element=native_slide.elements.iter().find(|element|element.bounds().0==part.element_id).ok_or_else(||Error::Invalid("exported part cannot be reopened".into()))?;
            part.render_sha256=crate::parts::state::render_hash(element)?;
            part.native_sha256=Some(crate::parts::state::native_hash(&package,&native,&native_slide.id,&part.element_id)?);
        } else if let Some(old)=existing.as_ref().and_then(|(_,metadata)|metadata.parts.iter().find(|old|old.slide_id==part.slide_id && old.element_id==part.element_id)) {part.stale=old.stale;}
    }
    let references = document.references.as_ref().map(|state| crate::references::exported_state(state, &document.deck, &native.deck)).transpose()?;
    let metadata = Metadata { version: 1, sources: document.sources.clone(), bindings: document.bindings.clone(), identities, parts, references, guided_record: document.guided_record.clone() };
    if existing.as_ref().is_some_and(|(_, old)| crate::canonical::bytes(old).ok() == crate::canonical::bytes(&metadata).ok()) { return Ok(bytes); }
    if document.origin.as_ref().is_some_and(|origin| origin.native && origin.sha256 == format!("{:x}", Sha256::digest(&bytes))) {
        if let Some((_, old)) = &existing {
            let mut readable = old.clone();
            let count = readable.parts.len();
            readable.parts = crate::parts::state::imported_parts(readable.parts, &mut Vec::new())?;
            if readable.parts.len() < count && crate::canonical::bytes(&readable)? == crate::canonical::bytes(&metadata)? { return Ok(bytes); }
        }
    }
    crate::review::ensure_native_write(&package, "provenance update")?;
    let encoded = encode(&metadata, &package)?;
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

    #[test]
    fn restoring_media_references_stops_at_the_budget() {
        // A hand-made record may name one drawn picture many times: what reading puts back stays within the budget, and the references
        // past it stay as written, so the record leaves management instead of growing without bound.
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 128, 255, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let encoded = STANDARD.encode(&png);
        let picture = json!({"type":"picture","id":"shot","x":0,"y":0,"width":64,"height":64,"base64":encoded,"mime_type":"image/png","alt":"Synthetic picture"});
        let slide = json!({"id":"slide-1","title":"Budget","background":"FFFFFF","notes":"Synthetic","elements":[picture]});
        let document = crate::execute_request(json!({"op":"new_document","id":"budget","deck":{"version":1,"title":"Budget","width":1280,"height":720,"slides":[slide]}})).unwrap();
        let exported = crate::execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
        let image = json!({"base64":format!("{MEDIA_REFERENCE}{:x}", Sha256::digest(&png)),"mime_type":"image/png"});
        let mut metadata = json!({"parts":[{"spec":{"data":{"items":[image.clone(), image.clone(), image]}}}]});
        resolve_media(&mut metadata, &package, encoded.len() * 5 / 2);
        let restored: Vec<bool> = metadata["parts"][0]["spec"]["data"]["items"].as_array().unwrap().iter().map(|item| item["base64"] == encoded.as_str()).collect();
        assert_eq!(restored, [true, true, false]);
        assert_eq!(unresolved_media(&metadata["parts"][0]["spec"]).as_deref(), Some(".data.items[2].base64"));
    }
}
