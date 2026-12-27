use super::PartSpec;
use crate::{document::{Document, ImportedOrigin, Transaction, TransactionResult}, model::{Deck, Element}, native::{NativeDeck, properties, is_shape}, package::Package, Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Serialize, Deserialize};
use serde_json::json;
use sha2::{Digest,Sha256};
use std::collections::BTreeSet;

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartInstance {
    pub slide_id:String, pub element_id:String, pub spec:PartSpec,
    pub render_sha256:String,
    #[serde(default,skip_serializing_if="Option::is_none")] pub native_sha256:Option<String>,
    #[serde(default)] pub stale:bool,
}

pub(crate) struct NativeRegenerationGuard<'a> {
    origin: Option<&'a ImportedOrigin>,
    original: Option<(Package, std::sync::Arc<NativeDeck>)>,
    checked: BTreeSet<(String, String)>,
    // The language of the deck where the document says it: that of its guided creation record. `update_part` writes the generated
    // descriptions of a part again in it (see `guided::rebuilt_description_form`).
    record_language: Option<&'a str>,
}

impl<'a> NativeRegenerationGuard<'a> {
    pub(crate) fn new(document: &'a Document) -> Self {
        Self { origin: document.origin.as_ref().filter(|origin| origin.native), original: None, checked: BTreeSet::new(),
            record_language: document.guided_record.as_ref().map(|record| record.input.language.as_str()) }
    }

    fn load_original(&mut self) -> Result<()> {
        let Some(origin) = self.origin else { return Ok(()); };
        if self.original.is_none() {
            self.original = Some(crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("part origin".into()))?).native()?);
        }
        Ok(())
    }

    pub(crate) fn check_rich_text(&mut self, source: &str, id: &str) -> Result<()> {
        self.load_original()?;
        if let Some((package, native)) = &self.original {
            if let Some(binding) = native.slides.iter().find(|binding| binding.id == source) { crate::native_save::check_rich_text(package, binding, id)?; }
        }
        Ok(())
    }

    pub(crate) fn check(&mut self, slide: &crate::model::Slide, id: &str) -> Result<()> {
        if self.origin.is_none() { return Ok(()); }
        let source = slide.native_source_id.as_deref().unwrap_or(&slide.id);
        let identity = (source.to_owned(), id.to_owned());
        if self.checked.contains(&identity) { return Ok(()); }
        self.load_original()?;
        if let Some((package, native)) = &self.original {
            if let Some(binding) = native.slides.iter().find(|binding| binding.id == source) {
                let original = native.deck.slides.iter().find(|slide| slide.id == source).and_then(|slide| slide.elements.iter().find(|element| element.bounds().0 == id));
                if let Some(original) = original {
                    for element in crate::model::element_list(std::slice::from_ref(original)) {
                        if let Element::Chart { id, kind, categories, series, options, .. } = element {
                            if !crate::native_save::chart_is_representable(package, binding, id, *kind, categories, series, options)? {
                                return Err(Error::Unsupported("custom native chart dependencies, settings or workbook content cannot be regenerated as a managed part".into()));
                            }
                        }
                    }
                }
            }
        }
        self.checked.insert(identity);
        Ok(())
    }
}

/// The hash a part record keeps for what the part drew: the element without its root frame (a part can be moved and resized) and
/// without the `alt` of its pictures, which a reviewer sets with `set_accessibility` and which an update carries over, so a
/// description is not a manual edit of the drawing.
pub(crate) fn render_hash(element:&Element)->Result<String> {
    let mut value=serde_json::to_value(element)?;
    if let Some(object)=value.as_object_mut() {for field in ["x","y","width","height"] {object.remove(field);}}
    ignore_alt(&mut value);
    Ok(format!("{:x}",Sha256::digest(crate::canonical::bytes(&value)?)))
}

fn ignore_alt(value:&mut serde_json::Value) {
    match value {
        serde_json::Value::Object(object)=>{
            if object.get("type").is_some_and(|kind|kind=="picture") {object.remove("alt");}
            for child in object.values_mut() {ignore_alt(child);}
        }
        serde_json::Value::Array(items)=>for item in items {ignore_alt(item);},
        _=>{}
    }
}

/// The hash records had before `alt` was ignored; those records still match their unchanged elements.
fn render_hash_with_alt(element:&Element)->Result<String> {
    let mut value=serde_json::to_value(element)?;
    if let Some(object)=value.as_object_mut() {for field in ["x","y","width","height"] {object.remove(field);}}
    Ok(format!("{:x}",Sha256::digest(crate::canonical::bytes(&value)?)))
}

/// Whether `element` is what a part record with the hash `stored` drew.
pub(crate) fn render_matches(element:&Element,stored:&str)->bool {
    [render_hash(element),render_hash_with_alt(element)].into_iter().any(|hash|hash.is_ok_and(|hash|hash==stored))
}

pub(crate) fn native_hash(package:&Package,native:&NativeDeck,slide_id:&str,element_id:&str)->Result<String> {
    let part=native.slides.iter().find(|part|part.id==slide_id).ok_or_else(||Error::Conflict("part slide missing".into()))?;
    let numeric=part.nodes.get(element_id).ok_or_else(||Error::Conflict("part native identity missing".into()))?;
    let xml=package.text(&part.path)?;let parsed=crate::pptx::parse(xml)?;
    let node=parsed.descendants().find(|node|is_shape(*node) && properties(*node).and_then(|node|node.attribute("id"))==Some(numeric)).ok_or_else(||Error::Conflict("part native shape missing".into()))?;
    let mut digest=Sha256::new();digest.update(&xml.as_bytes()[node.range()]);
    for (kind,namespace,tag,attribute) in [("chart",crate::native::C,"chart","id"),("image",crate::native::A,"blip","embed")] {
        let targets=crate::pptx::relationship_targets(package,&part.path,kind)?;
        for reference in node.descendants().filter(|node|node.has_tag_name((namespace,tag))).filter_map(|node|node.attribute((crate::native::R,attribute))) {
            let path=targets.get(reference).ok_or_else(||Error::Conflict("part resource missing".into()))?;digest.update(path.as_bytes());digest.update(package.part(path)?);
            if kind=="chart" {for workbook in crate::pptx::relationship_targets(package,path,"package")?.values() {digest.update(workbook.as_bytes());digest.update(package.part(workbook)?);}}
        }
    }
    Ok(format!("{:x}",digest.finalize()))
}

fn validate_instances(parts:&[PartInstance])->Result<()> {
    if parts.len()>128 {return Err(Error::Limit("more than 128 metadata parts".into()));}
    let mut identities=BTreeSet::new();
    for part in parts {
        crate::model::valid_text(&part.slide_id,80)?;crate::model::valid_text(&part.element_id,40)?;
        if !identities.insert((&part.slide_id,&part.element_id)) || part.render_sha256.len()!=64 || !part.render_sha256.bytes().all(|byte|byte.is_ascii_hexdigit()) {return Err(Error::Invalid("part metadata identity/hash".into()));}
    }
    Ok(())
}

pub(crate) fn imported_parts(parts:Vec<PartInstance>,warnings:&mut Vec<String>)->Result<Vec<PartInstance>> {
    validate_instances(&parts)?;
    let mut retained=Vec::new();
    for (index,part) in parts.into_iter().enumerate() {
        // An image stored as a reference to embedded media that no slide draws any more, or past the budget that opening restores, cannot
        // be drawn again (issue 123).
        if let Some(path)=serde_json::to_value(&part.spec).ok().as_ref().and_then(crate::provenance::unresolved_media) {
            warnings.push(format!("PART_METADATA_UNMANAGED parts[{index}] (slide_id={}, element_id={}): spec{path}: {}; native geometry is retained, but this record is no longer a managed part",part.slide_id,part.element_id,crate::provenance::UNRESOLVED_MEDIA));
            continue;
        }
        match super::validate_spec(&part.spec) {
            Ok(_)=>retained.push(part),
            Err(error)=>{
                let mut detail=format!("spec: {error}");
                if let super::PartData::Timeline {tasks,..}=&part.spec.data {
                    if let Some((task_index,task))=tasks.iter().enumerate().find(|(_,task)|task.label.chars().count()>32) {
                        detail=format!("spec.data.tasks[{task_index}].label: {} > 32 characters",task.label.chars().count());
                    }
                }
                warnings.push(format!("PART_METADATA_UNMANAGED parts[{index}] (slide_id={}, element_id={}): {detail}; native geometry is retained, but this record is no longer a managed part",part.slide_id,part.element_id));
            }
        }
    }
    Ok(retained)
}

/// A PPTX does not store `generated`, so the descriptions of a reopened deck have lost it. Opening a presentation gives the mark back
/// to each description of a managed part's groups and charts that is exactly what the core writes from the part's definition. From then
/// on, client writes decide the mark like any other (`review::settle_generated`): a description that a client writes, even back to the
/// core's text, is the user's, and `update_part` keeps it.
///
/// "What the core writes" is every form it has written for the part: the Japanese and the English form of today, whatever the language
/// of the deck, and the English form before issue 138. A description of an older presentation is so still the core's, and the next
/// `update_part` writes it again in the form of today.
pub(crate) fn restore_generated_accessibility(deck: &mut Deck, parts: &[PartInstance]) {
    for part in parts {
        let Some(slide) = deck.slides.iter_mut().find(|slide| slide.id == part.slide_id) else { continue; };
        let Some(root) = slide.elements.iter().find(|element| element.bounds().0 == part.element_id) else { continue; };
        let Some(review) = slide.review.as_mut() else { continue; };
        for form in crate::guided::DescriptionForm::ALL {
            for (id, core) in crate::guided::part_visual_descriptions(root, &part.spec, form) {
                let Some(existing) = review.accessibility.get_mut(&id) else { continue; };
                if existing.decorative.is_none() && existing.title == core.title && existing.description == core.description { existing.generated = true; }
            }
        }
    }
}

/// `decoded` receives the origin when it was decoded here, for the caller that goes on to check the same origin.
pub(crate) fn refresh(parts:&mut [PartInstance],deck:&Deck,origin:Option<&ImportedOrigin>,decoded:&mut Option<crate::origin_cache::Origin>)->Result<()> {
    validate_instances(parts)?;
    let original=if !parts.is_empty() {origin.filter(|origin|origin.native).map(|origin|->Result<_>{let opened=crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_|Error::Invalid("part origin".into()))?);let original=opened.native()?;*decoded=Some(opened);Ok(original)}).transpose()?} else {None};
    for part in parts {
        super::validate_spec(&part.spec)?;
        let element=deck.slides.iter().find(|slide|slide.id==part.slide_id).and_then(|slide|slide.elements.iter().find(|element|element.bounds().0==part.element_id));
        let native_changed=match &part.native_sha256 {
            Some(expected)=>original.as_ref().is_none_or(|(package,native)|native_hash(package,native,&part.slide_id,&part.element_id).map_or(true,|hash|&hash!=expected)),
            None=>original.as_ref().is_some_and(|(_,native)|native.slides.iter().any(|slide|slide.id==part.slide_id && slide.nodes.contains_key(&part.element_id))),
        };
        part.stale=native_changed || !element.is_some_and(|element|render_matches(element,&part.render_sha256));
    }
    Ok(())
}

pub fn detach(document:&Document,expected_revision:u64,slide_id:&str,id:&str)->Result<TransactionResult> {
    let verified=crate::document::verify(document)?;
    if document.revision!=expected_revision {return Err(Error::Conflict("stale document revision".into()));}
    crate::model::valid_text(slide_id,80)?;crate::model::valid_text(id,40)?;
    let index=document.parts.iter().position(|part|part.slide_id==slide_id && part.element_id==id)
        .ok_or_else(||Error::Invalid(format!("managed part not found (slide_id={slide_id}, element_id={id})")))?;
    if let Some(origin)=document.origin.as_ref().filter(|origin|origin.native) {
        let package=crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_|Error::Invalid("part origin".into()))?).package()?;
        crate::review::ensure_metadata_detach(&package)?;
    }
    crate::document::transact_verified(verified,Transaction {expected_revision,expected_hash:document.hash.clone(),operations:serde_json::from_value(json!([{"op":"remove","path":format!("/parts/{index}")}]))?})
}

pub(crate) fn resize_canvas(element: &mut Element, target_width: f64, target_height: f64) -> Result<()> {
    let Element::Group { view_width, view_height, .. } = element else { return Ok(()); };
    let horizontal = target_width / *view_width;
    let vertical = target_height / *view_height;
    fn markers(element: &Element, area: f64, output: &mut BTreeSet<String>) {
        if super::aspect::is_marker(element, area) { output.insert(element.bounds().0.into()); }
        if let Element::Group { children, view_width, view_height, .. } = element {
            for child in children { markers(child, view_width * view_height, output); }
        }
    }
    let mut marker_ids = BTreeSet::new();
    markers(element, 0.0, &mut marker_ids);
    fn scale(value: &mut serde_json::Value, horizontal: f64, vertical: f64, markers: &BTreeSet<String>) -> Result<()> {
        let uniform = if value["type"] == "picture" || value["id"].as_str().is_some_and(|id| markers.contains(id)) {
            let coordinate = |name: &str| value.get(name).and_then(serde_json::Value::as_f64).ok_or_else(|| Error::Invalid(format!("part marker {name} is missing or invalid")));
            Some((coordinate("x")?, coordinate("y")?, coordinate("width")?, coordinate("height")?))
        } else { None };
        for (field, factor) in [("x", horizontal), ("y", vertical), ("width", horizontal), ("height", vertical), ("view_width", horizontal), ("view_height", vertical)] {
            if let Some(number) = value.get(field).and_then(serde_json::Value::as_f64) { value[field] = json!(number * factor); }
        }
        let factor = horizontal.min(vertical);
        if let Some((x, y, width, height)) = uniform {
            value["x"] = json!(x * horizontal + width * (horizontal - factor) / 2.0);
            value["y"] = json!(y * vertical + height * (vertical - factor) / 2.0);
            value["width"] = json!(width * factor); value["height"] = json!(height * factor);
        }
        if let Some(padding) = value.get_mut("format").and_then(|format| format.get_mut("padding")) {
            let (horizontal, vertical) = if uniform.is_some() { (factor, factor) } else { (horizontal, vertical) };
            for (field, factor) in [("left", horizontal), ("right", horizontal), ("top", vertical), ("bottom", vertical)] {
                if let Some(number) = padding.get(field).and_then(serde_json::Value::as_f64) { padding[field] = json!(number * factor); }
            }
        }
        if let Some(number) = value.get("font_size").and_then(serde_json::Value::as_f64) { value["font_size"] = json!((number * factor).clamp(8.0, 120.0)); }
        // A size written on a run and a paragraph spacing in points are sizes of the same text and follow it (issue 143). The heading and
        // the detail of a diagram node are such paragraphs: they kept the size of the unscaled drawing while their box and its padding
        // shrank, so that text which fit the drawing no longer fit the box. A run outside 8-120px is not pulled into that range.
        if let Some(paragraphs) = value.get_mut("format").and_then(|format| format.get_mut("paragraphs")).and_then(serde_json::Value::as_array_mut) {
            for paragraph in paragraphs {
                for run in paragraph.get_mut("runs").and_then(serde_json::Value::as_array_mut).into_iter().flatten() {
                    if let Some(number) = run.get("style").and_then(|style| style.get("font_size")).and_then(serde_json::Value::as_f64) { run["style"]["font_size"] = json!((number * factor).clamp(number.min(8.0), number.max(120.0))); }
                }
                for field in ["line_spacing", "space_before", "space_after"] {
                    let Some(spacing) = paragraph.get_mut(field).filter(|spacing| spacing["kind"] == "points") else { continue; };
                    // Hundredths of a point, at most 1584pt; a line spacing stays positive.
                    if let Some(number) = spacing.get("value").and_then(serde_json::Value::as_f64) { spacing["value"] = json!((number * factor).round().clamp(if field == "line_spacing" { 1.0 } else { 0.0 }, 158400.0) as u32); }
                }
            }
        }
        if let Some(number) = value.get("stroke_width").and_then(serde_json::Value::as_f64).filter(|number| *number > 0.0) { value["stroke_width"] = json!((number * factor).max(0.5)); }
        if let Some(children) = value.get_mut("children").and_then(serde_json::Value::as_array_mut) { for child in children { scale(child, horizontal, vertical, markers)?; } }
        Ok(())
    }
    let mut value = serde_json::to_value(&*element)?;
    if let Some(children) = value.get_mut("children").and_then(serde_json::Value::as_array_mut) { for child in children { scale(child, horizontal, vertical, &marker_ids)?; } }
    value["view_width"] = json!(target_width); value["view_height"] = json!(target_height);
    *element = serde_json::from_value(value)?;
    Ok(())
}

pub fn change(document:&Document,expected_revision:u64,slide_id:&str,id:&str,spec:&PartSpec,update:bool)->Result<TransactionResult> {
    change_verified(crate::document::verify(document)?,expected_revision,slide_id,id,spec,update)
}

/// `change` for a caller that has verified the document itself.
pub(crate) fn change_verified(verified:crate::document::Verified<'_>,expected_revision:u64,slide_id:&str,id:&str,spec:&PartSpec,update:bool)->Result<TransactionResult> {
    let document=verified.document();
    if document.revision!=expected_revision {return Err(Error::Conflict("stale document revision".into()));}
    let mut parts=document.parts.clone();let mut deck=document.deck.clone();
    let mut native_guard=NativeRegenerationGuard::new(document);
    let (dropped, warnings)=change_in_deck(&mut deck,&mut parts,slide_id,id,spec,update,&mut native_guard)?;
    let mut result=crate::document::transact_verified(verified,Transaction {expected_revision,expected_hash:document.hash.clone(),operations:serde_json::from_value(json!([{"op":"replace","path":"/deck","value":deck},{"op":"add","path":"/parts","value":parts}]))?})?;
    result.dropped_review=dropped;
    result.render_warnings.extend(warnings);
    let targets=if matches!(spec.data,super::PartData::Diagram {..}) {BTreeSet::from([(slide_id.into(),id.into())])} else {BTreeSet::new()};
    Ok(crate::graphs::annotate_transaction(result,&targets))
}

fn explicit_native_padding(element: &mut Element) {
    match element {
        Element::Shape { format, .. } => { format.padding.get_or_insert_with(Default::default); }
        Element::Group { children, .. } => { for child in children { explicit_native_padding(child); } }
        _ => {}
    }
}

fn picture_alt_mut<'a>(element: &'a mut Element, id: &str) -> Option<&'a mut String> {
    match element {
        Element::Picture { id: picture_id, alt, .. } if picture_id == id => Some(alt),
        Element::Group { children, .. } => children.iter_mut().find_map(|child| picture_alt_mut(child, id)),
        _ => None,
    }
}

/// What an update of a part does with the review state kept under the IDs of its children. A managed diagram names its children from
/// its own spec, so a child whose role and entity (the node, edge or group it belongs to) are still drawn keeps its accessibility
/// settings under its new ID, and a picture keeps a description set with `set_accessibility` unless the definition's own `alt` changed.
/// Tables drawn in the same slot of a same-kind part carry over their `table_headers` policy under the new table ID. Settings of
/// children or tables that are gone are dropped and returned so the caller can disclose them. Of the descriptions of the root group and
/// charts, only those marked `generated` are written again from the new definition; the others are the user's and are kept.
fn rehome_review(review: &mut Option<crate::review::SlideReview>, page_index: usize, slide_id: &str, root: &str, old: &PartSpec, new: &PartSpec, previous: &Element, next: &mut Element, record_language: Option<&str>) -> (Vec<crate::document::DroppedReview>, Vec<crate::export_static::RenderWarning>) {
    let mut dropped = Vec::new();
    let mut warnings = Vec::new();
    let Some(review_ref) = review.as_mut() else { return (dropped, warnings); };
    let kinds = |element: &Element| -> std::collections::BTreeMap<String, std::mem::Discriminant<Element>> {
        crate::model::element_list(std::slice::from_ref(element)).into_iter().map(|element| (element.bounds().0.to_owned(), std::mem::discriminant(element))).collect()
    };
    let table_ids = |element: &Element| -> Vec<String> {
        crate::model::element_list(std::slice::from_ref(element)).into_iter().filter_map(|child| match child {
            Element::Table { id, .. } => Some(id.clone()),
            _ => None,
        }).collect()
    };
    let chart_ids = |element: &Element| -> Vec<String> {
        crate::model::element_list(std::slice::from_ref(element)).into_iter().filter_map(|child| match child {
            Element::Chart { id, .. } => Some(id.clone()),
            _ => None,
        }).collect()
    };
    let new_auto = crate::guided::part_visual_descriptions(next, new, crate::guided::rebuilt_description_form(record_language, review_ref, previous, old));

    // 1. Rebuild auto-generated accessibility on the part root group while keeping user-authored descriptions intact.
    if let Some(existing_root) = review_ref.accessibility.get(root).cloned() {
        if existing_root.generated {
            if let Some(rebuilt) = new_auto.get(root) {
                if existing_root.title != rebuilt.title || existing_root.description != rebuilt.description {
                    review_ref.accessibility.insert(root.to_owned(), rebuilt.clone());
                    warnings.push(crate::export_static::RenderWarning {
                        code: "PART_ACCESSIBILITY_REBUILT".into(),
                        page_index,
                        element_id: root.to_owned(),
                        element_ids: Vec::new(),
                        scope: Some("slide".into()),
                        message: format!("Part '{}' was regenerated; auto-generated accessibility description was rebuilt from the new spec", root),
                    });
                }
            }
        }
    }

    // 2. Rehome or rebuild accessibility for chart children across ID regeneration (same role by chart slot).
    let (old_charts, new_charts) = (chart_ids(previous), chart_ids(next));
    if !old_charts.is_empty() && old_charts.len() == new_charts.len() {
        for (old_id, new_id) in old_charts.iter().zip(&new_charts) {
            let Some(existing_chart) = review_ref.accessibility.remove(old_id) else { continue; };
            if existing_chart.generated {
                if let Some(rebuilt) = new_auto.get(new_id) {
                    review_ref.accessibility.insert(new_id.clone(), rebuilt.clone());
                    warnings.push(crate::export_static::RenderWarning {
                        code: "PART_ACCESSIBILITY_REBUILT".into(),
                        page_index,
                        element_id: new_id.clone(),
                        element_ids: Vec::new(),
                        scope: Some("slide".into()),
                        message: format!("Part '{}' chart was regenerated ({old_id} -> {new_id}); auto-generated accessibility description was rebuilt from the new spec", root),
                    });
                }
            } else {
                review_ref.accessibility.insert(new_id.clone(), existing_chart);
                if old_id != new_id {
                    warnings.push(crate::export_static::RenderWarning {
                        code: "PART_ACCESSIBILITY_REHOMED".into(),
                        page_index,
                        element_id: new_id.clone(),
                        element_ids: Vec::new(),
                        scope: Some("slide".into()),
                        message: format!("Part '{}' chart was regenerated ({old_id} -> {new_id}); user-authored accessibility description was preserved on the updated chart", root),
                    });
                }
            }
        }
    }

    let (old_kinds, new_kinds) = (kinds(previous), kinds(next));
    let (old_names, new_names) = (crate::graphs::managed_names(root, old), crate::graphs::managed_names(root, new));
    // The same role and entity under the new prefix, when it is drawn again as the same kind of element.
    let target = |id: &str| -> Option<String> {
        let (role, entity) = old_names.as_ref()?.classify(id)?;
        let target = new_names.as_ref()?.id(role, &entity);
        (new_kinds.get(&target)? == old_kinds.get(id)?).then_some(target)
    };
    let gone: Vec<(String, Option<String>)> = review_ref.accessibility.keys().filter(|key| old_kinds.contains_key(*key) && !new_kinds.contains_key(*key)).map(|key| (key.clone(), target(key))).collect();
    for (from, to) in gone {
        let Some(metadata) = review_ref.accessibility.remove(&from) else { continue; };
        if let Some(to) = to {
            review_ref.accessibility.insert(to, metadata);
        } else {
            let reason = if old_charts.contains(&from) {
                "chart element is not drawn in the updated part"
            } else {
                "target child element is not drawn in the updated part"
            };
            dropped.push(crate::document::DroppedReview {
                slide_id: slide_id.into(), part_id: root.into(), element_id: from, kind: "accessibility".into(),
                reason: reason.into(),
            });
        }
    }
    let (old_tables, new_tables) = (table_ids(previous), table_ids(next));
    if std::mem::discriminant(&old.data) == std::mem::discriminant(&new.data) && old_tables.len() == new_tables.len() {
        for (old_id, new_id) in old_tables.iter().zip(&new_tables) {
            if old_id != new_id {
                if let Some(policy) = review_ref.table_headers.remove(old_id) {
                    review_ref.table_headers.insert(new_id.clone(), policy);
                }
            }
        }
    }
    let gone_tables: Vec<String> = review_ref.table_headers.keys().filter(|key| old_kinds.contains_key(*key) && !new_kinds.contains_key(*key)).cloned().collect();
    for table_id in gone_tables {
        review_ref.table_headers.remove(&table_id);
        dropped.push(crate::document::DroppedReview {
            slide_id: slide_id.into(), part_id: root.into(), element_id: table_id, kind: "table_headers".into(),
            reason: "table is not drawn in the updated part".into(),
        });
    }
    if let (Some(old_names), Some(new_names)) = (&old_names, &new_names) {
        let (old_icons, new_icons) = (crate::graphs::diagram_icons(old), crate::graphs::diagram_icons(new));
        for (role, entity, old_icon) in &old_icons {
            let Some((_, _, new_icon)) = new_icons.iter().find(|(new_role, new_entity, _)| new_role == role && new_entity == entity) else { continue; };
            let (old_id, new_id) = (old_names.id(role, entity), new_names.id(role, entity));
            // A description set with set_accessibility lives in the picture's own alt, which drawing the part again would reset.
            if let Some(Element::Picture { alt, .. }) = crate::model::element_list(std::slice::from_ref(previous)).into_iter().find(|element| element.bounds().0 == old_id) {
                if *alt != old_icon.alt && new_icon.alt == old_icon.alt { if let Some(target) = picture_alt_mut(next, &new_id) { *target = alt.clone(); } }
            }
            // The definition no longer declares the picture decorative, so the decoration it recorded goes.
            if old_icon.decorative && !new_icon.decorative {
                if let Some(entry) = review_ref.accessibility.get_mut(&new_id) {
                    entry.decorative = None;
                    if *entry == crate::review::ElementAccessibility::default() { review_ref.accessibility.remove(&new_id); }
                }
            }
        }
    }
    if *review_ref == crate::review::SlideReview::default() { *review = None; }
    (dropped, warnings)
}

/// Records that the definition declares these pictures decorative. The definition is authoritative for what it declares: it replaces a
/// description kept for the picture and is applied each time the part is drawn, so it does not have to be set again after an update.
pub(crate) fn declare_decoration(review: &mut Option<crate::review::SlideReview>, declared: &[String]) {
    for id in declared {
        let entry = review.get_or_insert_with(Default::default).accessibility.entry(id.clone()).or_default();
        entry.decorative = Some(true);
        entry.description = None;
    }
}

/// Records semantic table headers for tables drawn by a part whose structure fixes header rows and columns (`matrix/labeled` and
/// `contrast/labeled` draw column headings across the first row and row headings down the first column). Preserves any explicit policy
/// already recorded on the table (for example, carried over across `update_part`).
pub(crate) fn declare_table_headers(review: &mut Option<crate::review::SlideReview>, spec: &PartSpec, element: &Element) {
    let Some(default_policy) = (match &spec.data {
        super::PartData::Matrix { .. } => Some(crate::review::TableHeaders::Both),
        _ => None,
    }) else { return; };
    for child in crate::model::element_list(std::slice::from_ref(element)) {
        if let Element::Table { id, .. } = child {
            review.get_or_insert_with(Default::default).table_headers.entry(id.clone()).or_insert(default_policy);
        }
    }
}

pub(crate) fn change_in_deck(deck:&mut Deck,parts:&mut Vec<PartInstance>,slide_id:&str,id:&str,spec:&PartSpec,update:bool,native_guard:&mut NativeRegenerationGuard<'_>)->Result<(Vec<crate::document::DroppedReview>, Vec<crate::export_static::RenderWarning>)> {
    if !update && parts.len()>=128 {return Err(Error::Limit("more than 128 metadata parts".into()));}
    let page_index=deck.slides.iter().position(|slide|slide.id==slide_id).ok_or_else(||Error::Invalid("unknown part slide".into()))?;
    let slide=&mut deck.slides[page_index];
    let fallback=crate::design::Theme::default();
    let existing=parts.iter().position(|part|part.slide_id==slide_id && part.element_id==id);
    let mut effective_spec=spec.clone();
    if update {
        let index=existing.ok_or_else(||Error::Invalid("part metadata missing".into()))?;
        if parts[index].stale {return Err(Error::Conflict("part metadata is stale; retain manual edits or insert a new part".into()));}
        let current=slide.elements.iter().find(|element|element.bounds().0==id).ok_or_else(||Error::Conflict("part element missing".into()))?;
        if !render_matches(current,&parts[index].render_sha256) {return Err(Error::Conflict("part metadata is stale after an earlier edit in this batch".into()));}
        if crate::model::element_list(std::slice::from_ref(current)).iter().any(|element|element.visual().is_some_and(|visual|visual.locked || visual.hidden)) {return Err(Error::Unsupported("unlock and show the managed part before updating".into()));}
        native_guard.check(slide,id)?;
        if let Some(layout)=&mut effective_spec.layout {
            if parts[index].spec.layout.as_ref().is_some_and(|previous| [previous.x,previous.y,previous.width,previous.height]==[layout.x,layout.y,layout.width,layout.height]) {
                let (_,x,y,width,height)=current.bounds();
                layout.x=x;layout.y=y;layout.width=width;layout.height=height;
            }
        }
    }
    // An update may keep a band that is already empty, but must not introduce one.
    if !(update && existing.is_some_and(|index| super::title_band_empty(&parts[index].spec))) { super::validate_title_band(spec)?; }
    let slide_theme = crate::design::slide_theme(slide,deck.design.as_ref()).unwrap_or(&fallback).clone();
    let (created,declared)=crate::graphs::with_decorative_pictures(||super::create_located(id,&effective_spec,&slide_theme));
    let (mut element,locations)=created.map_err(super::PartFailure::into_error)?;
    let is_diagram = matches!(effective_spec.data, super::PartData::Diagram { .. } | super::PartData::Swimlane { .. } | super::PartData::Architecture { .. });
    if !update && effective_spec.layout.is_none() {
        let region = deck.design.as_ref().and_then(|design| design.layouts.iter().find(|layout| Some(&layout.id) == slide.layout_id.as_ref() && layout.id == "preset-visual-content"))
            .and_then(|layout| layout.elements.iter().find(|element| element.bounds().0 == "preset-visual-region"));
        if let (Some(region), Element::Group { x, y, width, height, .. }) = (region, &mut element) {
            let (_, left, top, region_width, region_height) = region.bounds();
            let scale = (region_width / *width).min(region_height / *height);
            *width *= scale; *height *= scale;
            *x = left + (region_width - *width) / 2.0; *y = top + (region_height - *height) / 2.0;
            let target = (*width, *height);
            // Scaling the part into the region scaled the padding of its cards with it: every kind of part gets the 8px floor back where
            // its text still fits (issues 98 and 144), as guided creation does after fitting a part into the body frame.
            resize_canvas(&mut element, target.0, target.1)?;
            crate::graphs::restore_part_padding(&mut element, is_diagram, &slide_theme)?;
            let overflows = super::layout_overflows(&element, &slide_theme)?;
            if !overflows.is_empty() { return Err(super::PartFailure::Overflow(super::part_overflow_details(&effective_spec.preset, overflows, &locations)).into_error()); }
        }
    }
    let native_sha256=existing.and_then(|index|parts[index].native_sha256.clone());
    if native_sha256.is_some() { explicit_native_padding(&mut element); }
    let mut dropped = Vec::new();
    let mut warnings = Vec::new();
    if update {
        let index=existing.ok_or_else(||Error::Invalid("part metadata missing".into()))?;
        if parts[index].stale {return Err(Error::Conflict("part metadata is stale; retain manual edits or insert a new part".into()));}
        let target_frame = slide.elements.iter().find(|element| element.bounds().0 == id)
            .ok_or_else(|| Error::Conflict("part element missing".into()))?
            .clone();
        if effective_spec.layout.is_none() {
            if let Element::Group { view_width, view_height, .. } = &target_frame { resize_canvas(&mut element, *view_width, *view_height)?; }
            if let Element::Group{x,y,width,height,..}=&mut element {let bounds=target_frame.bounds();*x=bounds.1;*y=bounds.2;*width=bounds.3;*height=bounds.4;}
            // The part is drawn again at its canvas size and scaled into the frame it has, so the padding floor is restored again too.
            crate::graphs::restore_part_padding(&mut element, is_diagram, &slide_theme)?;
            let overflows = super::layout_overflows(&element, &slide_theme)?;
            if !overflows.is_empty() { return Err(super::PartFailure::Overflow(super::part_overflow_details(&effective_spec.preset, overflows, &locations)).into_error()); }
        }
        let current=slide.elements.iter_mut().find(|element|element.bounds().0==id).ok_or_else(||Error::Conflict("part element missing".into()))?;
        // The children are drawn again under new IDs: settings made for them follow, or go with the children that are gone.
        let (d, w) = rehome_review(&mut slide.review,page_index,slide_id,id,&parts[index].spec,&effective_spec,current,&mut element,native_guard.record_language);
        dropped = d;
        warnings = w;
        declare_decoration(&mut slide.review,&declared);
        declare_table_headers(&mut slide.review,&effective_spec,&element);
        *current=element.clone();
    } else {
        if existing.is_some() || slide.elements.iter().any(|element|element.bounds().0==id) {return Err(Error::Conflict("part identity already exists".into()));}
        slide.elements.push(element.clone());
        declare_decoration(&mut slide.review,&declared);
        declare_table_headers(&mut slide.review,&effective_spec,&element);
    }
    let instance=PartInstance {slide_id:slide_id.into(),element_id:id.into(),spec:effective_spec,render_sha256:render_hash(&element)?,native_sha256,stale:false};
    if let Some(index)=existing {parts[index]=instance;} else {parts.push(instance);}
    Ok((dropped, warnings))
}