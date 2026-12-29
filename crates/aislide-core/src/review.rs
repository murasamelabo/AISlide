use crate::{Error, Result, model::{Slide, element_list, valid_text}};
use serde::{Deserialize, Serialize};
use crate::package_use::{relationships, remove_parts, Relationship};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SlideReview {
    #[serde(skip_serializing_if = "Vec::is_empty")] pub comments: Vec<crate::comments::Comment>,
    #[serde(skip_serializing_if = "Option::is_none")] pub modern_threads: Option<Vec<crate::comments::modern::ModernThread>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")] pub table_headers: BTreeMap<String, TableHeaders>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")] pub accessibility: BTreeMap<String, ElementAccessibility>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub reading_order: Vec<String>,
}

fn is_false(value: &bool) -> bool { !*value }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ElementAccessibility {
    #[serde(skip_serializing_if = "Option::is_none")] pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub decorative: Option<bool>,
    /// Set by the core on a description that it wrote itself (`guided::describe`, `update_part`), and given back to such a description
    /// when a presentation is opened (`guided::restore_generated_accessibility`); see `settle_generated`.
    #[serde(default, skip_serializing_if = "is_false")] pub generated: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableHeaders { #[default] Unknown, None, FirstRow, FirstColumn, Both }

pub fn validate_slide(slide: &Slide) -> Result<()> {
    let Some(review) = &slide.review else { return Ok(()); };
    crate::comments::validate(&review.comments)?;
    if let Some(threads) = &review.modern_threads { crate::comments::modern::validate(threads)?; }
    let ids: BTreeSet<_> = element_list(&slide.elements).iter().map(|element| element.bounds().0).collect();
    for id in review.table_headers.keys() {
        if !element_list(&slide.elements).iter().any(|element| matches!(element, crate::model::Element::Table { id: table_id, .. } if table_id == id)) { return Err(Error::Invalid(format!("table header target missing: {id} is not a table on slide {}", slide.id))); }
    }
    for (id, metadata) in &review.accessibility {
        if !ids.contains(id.as_str()) { return Err(Error::Invalid(format!("accessibility target missing: {id} is not an element of slide {}; set_accessibility with metadata null removes the setting (update_part and update_graph move the settings of the children they draw again)", slide.id))); }
        if let Some(title) = &metadata.title { valid_text(title, 500)?; }
        if let Some(description) = &metadata.description { valid_text(description, 4000)?; }
        if metadata.title.iter().chain(metadata.description.iter()).any(|value| value.chars().any(char::is_control)) { return Err(Error::Invalid("native accessibility attributes cannot contain control characters".into())); }
    }
    if !review.reading_order.is_empty() {
        let top: BTreeSet<_> = slide.elements.iter().map(|element| element.bounds().0).collect();
        let order: BTreeSet<_> = review.reading_order.iter().map(String::as_str).collect();
        if top != order || order.len() != review.reading_order.len() { return Err(Error::Invalid("reading order must name each top-level element exactly once".into())); }
    }
    Ok(())
}

/// Drops the settings of elements that are no longer on the slide. A setting without its element is refused, so an element that has a
/// description or is marked as decoration could not be deleted or ungrouped otherwise.
pub(crate) fn forget_removed(slide: &mut Slide) {
    let Some(review) = &mut slide.review else { return; };
    let ids: BTreeSet<_> = element_list(&slide.elements).iter().map(|element| element.bounds().0).collect();
    review.table_headers.retain(|id, _| ids.contains(id.as_str()));
    review.accessibility.retain(|id, _| ids.contains(id.as_str()));
    review.reading_order.retain(|id| ids.contains(id.as_str()));
    if *review == SlideReview::default() { slide.review = None; }
}

/// Gives copies of elements what their slide keeps beside the elements: descriptions, the mark of a decoration and the headers of a table. `ids`
/// has the ID of each copy by the ID of what it is a copy of.
pub(crate) fn copy_settings(source: Option<&SlideReview>, target: &mut Slide, ids: &BTreeMap<String, String>) {
    fn copied<T: Clone>(settings: &BTreeMap<String, T>, ids: &BTreeMap<String, String>) -> BTreeMap<String, T> {
        settings.iter().filter_map(|(id, setting)| Some((ids.get(id)?.clone(), setting.clone()))).collect()
    }
    let Some(source) = source else { return; };
    let (accessibility, table_headers) = (copied(&source.accessibility, ids), copied(&source.table_headers, ids));
    if accessibility.is_empty() && table_headers.is_empty() { return; }
    let review = target.review.get_or_insert_with(SlideReview::default);
    review.accessibility.extend(accessibility);
    review.table_headers.extend(table_headers);
}

/// Whether an attribute of the properties of a shape is one of these settings. The description of a picture is part of its element.
pub(crate) fn is_setting(properties: roxmltree::Node<'_, '_>, attribute: &str) -> bool {
    attribute == "title" || attribute == "descr" && !properties.parent().is_some_and(|shape| shape.has_tag_name((crate::native::P, "nvPicPr")))
}

/// Whether the extensions in the properties of a shape say nothing but such settings.
pub(crate) fn are_settings(node: roxmltree::Node<'_, '_>) -> bool {
    use crate::native::A;
    if node.has_tag_name((A, "extLst")) { return node.children().filter(|node| node.is_element()).all(are_settings); }
    node.has_tag_name((A, "ext")) && node.attribute("uri").is_some_and(|uri| [DECORATIVE_URI, HEADERS_URI].contains(&uri))
}

pub(crate) const NS: &str = "urn:aislide:review:1";
pub(crate) const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

pub(crate) fn put_part(package: &mut crate::package::Package, path: &str, bytes: Vec<u8>) -> Result<()> {
    if package.part_names().contains(path) { package.replace_part(path, bytes) } else { package.add_part(path.into(), bytes) }
}

pub(crate) fn unused_path(package: &crate::package::Package, prefix: &str) -> String {
    let mut number = 1;
    loop {
        let path = format!("{prefix}{number}.xml");
        if !package.part_names().iter().any(|name| name.eq_ignore_ascii_case(&path)) { return path; }
        number += 1;
    }
}

pub(crate) fn add_type(package: &mut crate::package::Package, path: &str, kind: &str) -> Result<()> {
    let xml = package.text("[Content_Types].xml")?.to_owned();
    let parsed = crate::pptx::parse(&xml)?;
    let entries: Vec<_> = parsed.root_element().children().filter(|node| node.attribute("PartName") == Some(format!("/{path}").as_str())).collect();
    if !entries.is_empty() {
        if entries.len() != 1 || entries[0].attribute("ContentType") != Some(kind) { return Err(Error::Invalid("content type mismatch".into())); }
        return Ok(());
    }
    let mut edits = Vec::new();
    crate::native_save::insert_child(&xml, parsed.root_element(), &format!("<Override xmlns=\"{CT}\" PartName=\"/{}\" ContentType=\"{}\"/>", quick_xml::escape::escape(path), quick_xml::escape::escape(kind)), None, &mut edits)?;
    package.replace_part("[Content_Types].xml", crate::native_save::apply(xml, edits)?)
}

pub(crate) fn link(package: &mut crate::package::Package, source: &str, kind: &str, target: &str) -> Result<()> {
    let path = crate::native::relations_path(source);
    let xml = if package.part_names().contains(path.as_str()) { package.text(&path)?.to_owned() } else { format!("<Relationships xmlns=\"{}\"/>", crate::native::REL) };
    let parsed = crate::pptx::parse(&xml)?;
    let mut number = 1;
    let id = loop { let id = format!("rIdAislideReview{number}"); if !parsed.root_element().children().any(|node| node.attribute("Id") == Some(&id)) { break id; } number += 1; };
    let mut edits = Vec::new();
    crate::native_save::insert_child(&xml, parsed.root_element(), &format!("<Relationship xmlns=\"{}\" Id=\"{id}\" Type=\"{}/{kind}\" Target=\"/{}\"/>", crate::native::REL, crate::native::R, quick_xml::escape::escape(target)), None, &mut edits)?;
    put_part(package, &path, crate::native_save::apply(xml, edits)?)
}

pub(crate) fn targets(package: &crate::package::Package, source: &str, kind: &str) -> Result<BTreeMap<String, String>> {
    if !package.part_names().contains(crate::native::relations_path(source).as_str()) { return Ok(BTreeMap::new()); }
    crate::pptx::relationship_targets(package, source, kind)
}

const DECORATIVE: &str = "http://schemas.microsoft.com/office/drawing/2017/decorative";
const DECORATIVE_URI: &str = "{C183D7F6-B498-43B3-948B-1728B52AA6E4}";
const ORDER_URI: &str = "urn:aislide:reading-order:1";
const HEADERS_URI: &str = "urn:aislide:table-headers:1";

pub(crate) fn read_slide(package: &crate::package::Package, binding: &crate::native::NativePart, elements: &[crate::model::Element]) -> Result<Option<SlideReview>> {
    use crate::native::{P, A, child, properties};
    let parsed = crate::pptx::parse(package.text(&binding.path)?)?;
    let mut review = SlideReview { comments: crate::comments::read(package, &binding.path)?, modern_threads: crate::comments::modern::read(package, &binding.path)?, ..Default::default() };
    for shape in parsed.descendants().filter(|node| crate::native::is_shape(*node)) {
        let Some(props) = properties(shape) else { continue };
        let Some((id, _)) = binding.nodes.iter().find(|(_, numeric)| Some(numeric.as_str()) == props.attribute("id")) else { continue };
        if !element_list(elements).iter().any(|element| element.bounds().0 == id) { continue; }
        let decorative = child(props, A, "extLst").into_iter().flat_map(|node| node.children()).flat_map(|node| node.children()).find(|node| node.has_tag_name((DECORATIVE, "decorative"))).and_then(|node| node.attribute("val")).map(|value| matches!(value, "1" | "true"));
        let metadata = ElementAccessibility { title: props.attribute("title").map(str::to_owned), description: props.attribute("descr").filter(|_| !shape.has_tag_name((P, "pic"))).map(str::to_owned), decorative, generated: false };
        if metadata != ElementAccessibility::default() { review.accessibility.insert(id.clone(), metadata); }
        if let Some(headers) = child(props, A, "extLst").into_iter().flat_map(|node| node.children()).filter(|node| node.has_tag_name((A, "ext")) && node.attribute("uri") == Some(HEADERS_URI)).flat_map(|node| node.children()).find(|node| node.has_tag_name((NS, "tableHeaders"))) {
            let policy = headers.attribute("policy").ok_or_else(|| Error::Invalid("table headers policy missing".into()))?;
            review.table_headers.insert(id.clone(), serde_json::from_value(serde_json::Value::String(policy.into()))?);
        }
    }
    if child(parsed.root_element(), P, "extLst").into_iter().flat_map(|node| node.children()).any(|node| node.attribute("uri") == Some(ORDER_URI)) {
        review.reading_order = elements.iter().map(|element| element.bounds().0.to_owned()).collect();
    }
    Ok((review != SlideReview::default()).then_some(review))
}

fn write_accessibility(package: &mut crate::package::Package, binding: &crate::native::NativePart, before: Option<&SlideReview>, slide: &Slide) -> Result<()> {
    use crate::native::{P, A, child, properties};
    use crate::native_save::{apply, insert_child, set_attribute};
    let empty = SlideReview::default(); let before = before.unwrap_or(&empty); let after = slide.review.as_ref().unwrap_or(&empty);
    if before.accessibility == after.accessibility && before.reading_order == after.reading_order && before.table_headers == after.table_headers { return Ok(()); }
    let mut xml = package.text(&binding.path)?.to_owned();
    let parsed = crate::pptx::parse(&xml)?; let mut edits = Vec::new();
    let ids: BTreeSet<_> = before.accessibility.keys().chain(after.accessibility.keys()).chain(before.table_headers.keys()).chain(after.table_headers.keys()).collect();
    for id in ids {
        if before.accessibility.get(id) == after.accessibility.get(id) && before.table_headers.get(id) == after.table_headers.get(id) { continue; }
        let numeric = binding.nodes.get(id);
        let shape = parsed.descendants().filter(|node| crate::native::is_shape(*node)).find(|node| properties(*node).is_some_and(|props| numeric.is_some_and(|numeric| props.attribute("id") == Some(numeric)) || (numeric.is_none() && props.attribute("name") == Some(id))));
        let Some(shape) = shape else {
            if after.accessibility.contains_key(id) || after.table_headers.contains_key(id) { return Err(Error::Unsupported("accessibility shape unavailable".into())); }
            continue;
        };
        let props = properties(shape).ok_or_else(|| Error::Invalid("accessibility properties missing".into()))?;
        let mut added_extensions = String::new();
        if before.table_headers.get(id) != after.table_headers.get(id) {
            let policy = serde_json::to_value(after.table_headers.get(id).copied().unwrap_or_default())?;
            let extension = format!("<a:ext xmlns:a=\"{A}\" uri=\"{HEADERS_URI}\"><rv:tableHeaders xmlns:rv=\"{NS}\" policy=\"{}\"/></a:ext>", policy.as_str().ok_or_else(|| Error::Invalid("header policy".into()))?);
            if let Some(list) = child(props, A, "extLst") {
                if let Some(existing) = list.children().find(|node| node.has_tag_name((A, "ext")) && node.attribute("uri") == Some(HEADERS_URI)) { edits.push((existing.range(), extension)); }
                else { added_extensions.push_str(&extension); }
            } else { added_extensions.push_str(&extension); }
        }
        let defaults = ElementAccessibility::default(); let old = before.accessibility.get(id).unwrap_or(&defaults); let new = after.accessibility.get(id).unwrap_or(&defaults);
        for (name, previous, next) in [("title", &old.title, &new.title), ("descr", &old.description, &new.description)] {
            if previous != next { set_attribute(&xml, props, name, next.as_deref().unwrap_or(""), &mut edits)?; }
        }
        if old.decorative != new.decorative {
            let extension = format!("<a:ext xmlns:a=\"{A}\" uri=\"{DECORATIVE_URI}\"><adec:decorative xmlns:adec=\"{DECORATIVE}\" val=\"{}\"/></a:ext>", if new.decorative == Some(true) { 1 } else { 0 });
            if let Some(list) = child(props, A, "extLst") {
                if let Some(existing) = list.children().find(|node| node.has_tag_name((A, "ext")) && node.attribute("uri") == Some(DECORATIVE_URI)) { edits.push((existing.range(), extension)); }
                else { added_extensions.push_str(&extension); }
            } else { added_extensions.push_str(&extension); }
        }
        if !added_extensions.is_empty() {
            if let Some(list) = child(props, A, "extLst") { insert_child(&xml, list, &added_extensions, None, &mut edits)?; }
            else { insert_child(&xml, props, &format!("<a:extLst xmlns:a=\"{A}\">{added_extensions}</a:extLst>"), None, &mut edits)?; }
        }
    }
    if !edits.is_empty() { xml = String::from_utf8(apply(xml, edits)?).map_err(|_| Error::Invalid("accessibility XML encoding".into()))?; }
    if before.reading_order != after.reading_order {
        let parsed = crate::pptx::parse(&xml)?; let mut edits = Vec::new();
        if !after.reading_order.is_empty() {
            let tree = child(parsed.root_element(), P, "cSld").and_then(|node| child(node, P, "spTree")).ok_or_else(|| Error::Unsupported("reading order tree missing".into()))?;
            let shapes: Vec<_> = tree.children().filter(|node| crate::native::is_shape(*node)).collect();
            if shapes.len() != after.reading_order.len() { return Err(Error::Unsupported("reading order includes unmodeled native shapes".into())); }
            let ordered = after.reading_order.iter().map(|id| {
                let numeric = binding.nodes.get(id);
                shapes.iter().find(|shape| properties(**shape).is_some_and(|props| numeric.is_some_and(|numeric| props.attribute("id") == Some(numeric)) || (numeric.is_none() && props.attribute("name") == Some(id))))
                    .map(|node| xml[node.range()].to_owned()).ok_or_else(|| Error::Invalid("reading order target missing".into()))
            }).collect::<Result<Vec<_>>>()?;
            for (node, fragment) in shapes.iter().zip(ordered) { edits.push((node.range(), fragment)); }
        }
        let marker = format!("<p:ext xmlns:p=\"{P}\" uri=\"{ORDER_URI}\"><rv:readingOrder xmlns:rv=\"{NS}\"/></p:ext>");
        if let Some(list) = child(parsed.root_element(), P, "extLst") {
            if let Some(existing) = list.children().find(|node| node.attribute("uri") == Some(ORDER_URI)) { edits.push((existing.range(), if after.reading_order.is_empty() { String::new() } else { marker })); }
            else if !after.reading_order.is_empty() { insert_child(&xml, list, &marker, None, &mut edits)?; }
        } else if !after.reading_order.is_empty() { insert_child(&xml, parsed.root_element(), &format!("<p:extLst xmlns:p=\"{P}\">{marker}</p:extLst>"), None, &mut edits)?; }
        xml = String::from_utf8(apply(xml, edits)?).map_err(|_| Error::Invalid("reading order XML encoding".into()))?;
    }
    package.replace_part(&binding.path, xml.into_bytes())
}

pub(crate) fn write_generated(package: &mut crate::package::Package, deck: &crate::model::Deck) -> Result<()> {
    crate::comments::modern::validate_deck(deck)?;
    for (slide, path) in deck.slides.iter().zip(crate::pptx::slide_paths(package)?) {
        let binding = crate::native::NativePart { path, id: slide.id.clone(), nodes: BTreeMap::new() };
        let comments = slide.review.as_ref().map(|review| review.comments.as_slice()).unwrap_or(&[]);
        crate::comments::write(package, &binding.path, &[], comments, false)?;
        crate::comments::modern::write(package, &binding.path, None, slide.review.as_ref().and_then(|review| review.modern_threads.as_deref()), false)?;
        write_accessibility(package, &binding, None, slide)?;
    }
    Ok(())
}

pub(crate) fn save_end(package: &mut crate::package::Package, original: &crate::native::NativeDeck, deck: &crate::model::Deck, bindings: &[crate::native::NativePart]) -> Result<()> {
    crate::comments::modern::validate_deck(deck)?;
    crate::fields::write_bound(package, deck, bindings)?;
    for (slide, binding) in deck.slides.iter().zip(bindings) {
        let before = original.deck.slides.iter().find(|old| old.id == slide.native_source_id.as_deref().unwrap_or(&slide.id));
        let old = before.and_then(|slide| slide.review.as_ref()); let new = slide.review.as_ref();
        crate::comments::write(package, &binding.path, old.map(|review| review.comments.as_slice()).unwrap_or(&[]), new.map(|review| review.comments.as_slice()).unwrap_or(&[]), slide.native_source_id.is_some())?;
        crate::comments::modern::write(package, &binding.path, old.and_then(|review| review.modern_threads.as_deref()), new.and_then(|review| review.modern_threads.as_deref()), slide.native_source_id.is_some())?;
        // A shape of another kind was written anew, so it has none of the settings that the former one has in the file.
        let settings = old.filter(|review| !review.accessibility.is_empty() || !review.table_headers.is_empty()).zip(before).map(|(review, before)| {
            let kinds = |slide: &Slide| element_list(&slide.elements).into_iter().map(|element| (element.bounds().0.to_owned(), std::mem::discriminant(element))).collect::<BTreeMap<_, _>>();
            let (was, now) = (kinds(before), kinds(slide));
            let mut review = review.clone();
            review.accessibility.retain(|id, _| was.get(id) == now.get(id));
            review.table_headers.retain(|id, _| was.get(id) == now.get(id));
            review
        });
        write_accessibility(package, binding, settings.as_ref().or(old), slide)?;
    }
    Ok(())
}

pub(crate) fn set_accessibility_on_slide(slide: &mut crate::model::Slide, element_id: &str, mut metadata: Option<ElementAccessibility>) -> Result<()> {
    fn picture_description(elements: &mut [crate::model::Element], id: &str, metadata: &mut Option<ElementAccessibility>) {
        for element in elements {
            match element {
                crate::model::Element::Picture { id: picture_id, alt, .. } if picture_id == id => { if let Some(description) = metadata.as_mut().and_then(|metadata| metadata.description.take()) { *alt = description; } }
                crate::model::Element::Group { children, .. } => picture_description(children, id, metadata),
                _ => {},
            }
        }
    }
    picture_description(&mut slide.elements, element_id, &mut metadata);
    let entries = &mut slide.review.get_or_insert_with(Default::default).accessibility;
    if let Some(metadata) = metadata { entries.insert(element_id.into(), metadata); } else { entries.remove(element_id); }
    validate_slide(slide)
}

/// A description that a client writes is the user's. `generated` marks a description that the core wrote itself, which an update of
/// its part may write again from the new definition (`update_part`). A client may send the mark back, as in a deck read with `get_deck`,
/// but it stays only on a description that the write leaves exactly as it was, at the same element of the same slide. So a description
/// that a client writes or changes keeps its text through `update_part`, and a client cannot mark its own text as the core's.
fn settle_generated(current: Option<&ElementAccessibility>, metadata: &mut ElementAccessibility) {
    if metadata.generated && current != Some(&*metadata) { metadata.generated = false; }
}

/// `set_accessibility` from a client: the request and its `apply_operations` variant (see `settle_generated`).
pub(crate) fn set_client_accessibility_on_slide(slide: &mut crate::model::Slide, element_id: &str, mut metadata: Option<ElementAccessibility>) -> Result<()> {
    if let Some(metadata) = metadata.as_mut() { settle_generated(slide.review.as_ref().and_then(|review| review.accessibility.get(element_id)), metadata); }
    set_accessibility_on_slide(slide, element_id, metadata)
}

/// The descriptions in a deck that a client transaction wrote (the `transaction` request: Studio, the SDK, and MCP `replace_deck` and
/// `apply_transaction`), against the deck before it (see `settle_generated`).
pub(crate) fn settle_client_accessibility(previous: &crate::model::Deck, next: &mut crate::model::Deck) {
    let before: BTreeMap<&str, &SlideReview> = previous.slides.iter().filter_map(|slide| Some((slide.id.as_str(), slide.review.as_ref()?))).collect();
    for slide in &mut next.slides {
        let review = before.get(slide.id.as_str()).copied();
        let Some(review_next) = slide.review.as_mut() else { continue; };
        for (id, metadata) in &mut review_next.accessibility { settle_generated(review.and_then(|review| review.accessibility.get(id)), metadata); }
    }
}

/// Whether a slide marks an element as a decoration.
fn is_decoration(slide: &Slide, id: &str) -> bool { slide.review.as_ref().and_then(|review| review.accessibility.get(id)).is_some_and(|metadata| metadata.decorative == Some(true)) }

/// A picture that is marked as a decoration and then gets an alternative text is one no longer, because nobody would hear or read the text. A mark that comes
/// with the edit itself stays, and an empty text sets none. Every edit of a document comes here (`document::transact_settled`).
pub(crate) fn end_decorations(previous: &crate::model::Deck, next: &mut crate::model::Deck) {
    for slide in &mut next.slides {
        let Some(before) = previous.slides.iter().find(|before| before.id == slide.id) else { continue; };
        let told: Vec<String> = element_list(&slide.elements).into_iter().filter_map(|element| {
            let crate::model::Element::Picture { id, alt, .. } = element else { return None; };
            let new = !alt.trim().is_empty() && is_decoration(before, id) && is_decoration(slide, id)
                && !element_list(&before.elements).into_iter().any(|before| matches!(before, crate::model::Element::Picture { id: own, alt: had, .. } if own == id && had == alt));
            new.then(|| id.clone())
        }).collect();
        let Some(review) = &mut slide.review else { continue; };
        for id in &told {
            let Some(metadata) = review.accessibility.get_mut(id) else { continue; };
            metadata.decorative = None;
            if *metadata == ElementAccessibility::default() { review.accessibility.remove(id); }
        }
    }
}

/// The elements, each with its slide, that `set_accessibility` has marked as decorations. It says so itself, so `end_decorations` does not take that back.
pub(crate) struct Marked(Vec<[String; 2]>);

impl Marked {
    /// Those of the settings that `deck` has after all of them.
    pub(crate) fn of<'a>(deck: &crate::model::Deck, settings: impl Iterator<Item = (&'a String, &'a String, Option<&'a ElementAccessibility>)>) -> Self {
        Self(settings.filter(|(slide_id, id, metadata)| metadata.is_some_and(|metadata| metadata.decorative == Some(true)) && deck.slides.iter().any(|slide| slide.id == **slide_id && is_decoration(slide, id)))
            .map(|(slide_id, id, _)| [slide_id.clone(), id.clone()]).collect())
    }

    pub(crate) fn keep(&self, deck: &mut crate::model::Deck) {
        for [slide_id, id] in &self.0 {
            let Some(slide) = deck.slides.iter_mut().find(|slide| slide.id == *slide_id) else { continue; };
            slide.review.get_or_insert_with(Default::default).accessibility.entry(id.clone()).or_default().decorative = Some(true);
        }
    }
}

pub fn set_accessibility(deck: &crate::model::Deck, slide_id: &str, element_id: &str, metadata: Option<ElementAccessibility>) -> Result<crate::model::Deck> {
    let mut next = deck.clone();
    let slide = next.slides.iter_mut().find(|slide| slide.id == slide_id).ok_or_else(|| Error::Invalid("slide missing".into()))?;
    set_client_accessibility_on_slide(slide, element_id, metadata)?;
    crate::model::validate_deck(&next)?; Ok(next)
}

pub(crate) fn set_table_headers_on_slide(slide: &mut crate::model::Slide, element_id: &str, policy: TableHeaders) -> Result<()> {
    slide.review.get_or_insert_with(Default::default).table_headers.insert(element_id.into(), policy);
    validate_slide(slide)
}

pub fn set_table_headers(deck: &crate::model::Deck, slide_id: &str, element_id: &str, policy: TableHeaders) -> Result<crate::model::Deck> {
    let mut next = deck.clone();
    let slide = next.slides.iter_mut().find(|slide| slide.id == slide_id).ok_or_else(|| Error::Invalid("slide missing".into()))?;
    set_table_headers_on_slide(slide, element_id, policy)?;
    crate::model::validate_deck(&next)?;
    Ok(next)
}

pub fn set_reading_order(deck: &crate::model::Deck, slide_id: &str, order: Vec<String>) -> Result<crate::model::Deck> {
    let mut next = deck.clone();
    let slide = next.slides.iter_mut().find(|slide| slide.id == slide_id).ok_or_else(|| Error::Invalid("slide missing".into()))?;
    slide.review.get_or_insert_with(Default::default).reading_order = order.clone(); validate_slide(slide)?;
    if !order.is_empty() { slide.elements.sort_by_key(|element| order.iter().position(|id| id == element.bounds().0)); }
    crate::model::validate_deck(&next)?; Ok(next)
}

/// `reason` explains an `unsupported` contrast check: `background_not_solid`, `partial_cover`, `unsupported_backdrop`,
/// `transformed_text` or `text_highlight_or_baseline`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccessibilityIssue { pub code: String, pub slide_id: String, pub element_id: Option<String>, pub status: String, pub contrast_ratio: Option<f64>, pub required_ratio: Option<f64>, pub repair_target: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] pub reason: Option<String> }

/// `contrast_checked` counts the text elements (not runs) whose every text color was compared with a known solid background, low
/// contrast included; `contrast_unsupported` counts those that could not be, each with an `unsupported` issue. Together they cover
/// every text element that is not marked decorative. `checked_features` lists what the checker can evaluate, not what it did in this deck.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccessibilityReport { pub issues: Vec<AccessibilityIssue>, pub checked_features: Vec<String>, #[serde(default)] pub contrast_checked: usize, #[serde(default)] pub contrast_unsupported: usize, pub limitations: Vec<String>, pub wcag_certified: bool }

/// The contrast that WCAG 2 asks of text of this size at level AA: 3:1 of large text, 4.5:1 of any other.
pub(crate) fn needed_contrast(size: f64, bold: bool) -> f64 { if size >= 24.0 || bold && size >= 56.0 / 3.0 { 3.0 } else { 4.5 } }

/// The WCAG contrast of two colors in six hexadecimal digits. The name of a theme color is an error.
pub fn contrast_ratio(foreground: &str, background: &str) -> Result<f64> {
    let named = foreground.starts_with('@') || background.starts_with('@');
    crate::design::contrast(foreground, background, None).filter(|_| !named).ok_or_else(|| Error::Invalid("contrast requires resolved six-digit RGB".into()))
}

pub fn check_accessibility(deck: &crate::model::Deck) -> AccessibilityReport {
    use crate::{contrast::{self, Backdrop}, model::Element};
    let mut issues = Vec::new();
    let (mut contrast_checked, mut contrast_unsupported) = (0usize, 0usize);
    for (page, slide) in deck.slides.iter().enumerate() {
        let backdrops = contrast::text_backdrops(deck, page);
        let reason = std::cell::Cell::new(None::<&'static str>);
        let slide_theme = crate::design::slide_theme(slide, deck.design.as_ref());
        let mut issue = |code: &str, element: Option<&str>, status: &str, ratio, required| issues.push(AccessibilityIssue { code: code.into(), slide_id: slide.id.clone(), element_id: element.map(str::to_owned), status: status.into(), contrast_ratio: ratio, required_ratio: required, repair_target: if code.contains("alt_missing") { Some("alternative_text".into()) } else if code.starts_with("table_") { Some("table_headers".into()) } else { None }, reason: reason.take().map(str::to_owned) });
        if slide.title.trim().is_empty() { issue("title_missing", None, "finding", None, None); }
        if slide.review.as_ref().is_none_or(|review| review.reading_order.is_empty()) { issue("reading_order_review", None, "manual_review", None, None); }
        fn collect_scaled<'a>(elements: &'a [Element], scale: f64, out: &mut Vec<(&'a Element, f64)>) {
            for element in elements {
                out.push((element, scale));
                if let Element::Group { width, height, view_width, view_height, children, .. } = element {
                    let child_scale = if *view_width > 0.0 && *view_height > 0.0 {
                        scale * (width / view_width).min(height / view_height)
                    } else { scale };
                    collect_scaled(children, child_scale, out);
                }
            }
        }
        let mut scaled_elements = Vec::new();
        collect_scaled(&slide.elements, 1.0, &mut scaled_elements);
        for (element, element_scale) in scaled_elements {
            let id = element.bounds().0;
            let metadata = slide.review.as_ref().and_then(|review| review.accessibility.get(id));
            if metadata.is_some_and(|metadata| metadata.decorative == Some(true)) { issue("decoration_meaning_unverified", Some(id), "manual_review", None, None); continue; }
            match element {
                Element::Picture { alt, .. } => {
                    if metadata.and_then(|metadata| metadata.description.as_deref()).unwrap_or(alt).trim().is_empty() { issue("image_alt_missing", Some(id), "finding", None, None); }
                }
                Element::Table { rows, font_size, format, .. } => {
                    let policy = slide.review.as_ref().and_then(|review| review.table_headers.get(id)).copied().unwrap_or_default();
                    match policy {
                        TableHeaders::Unknown => issue("table_headers_unknown", Some(id), "manual_review", None, None),
                        TableHeaders::None => issue("table_headers_none_review", Some(id), "manual_review", None, None),
                        _ => {
                            let blank = |cell: &String| cell.trim().is_empty();
                            // Where only the columns have headers, the corner above the names of the rows needs none.
                            let corner = |row: &[String]| usize::from(policy == TableHeaders::FirstRow && !row.iter().all(blank));
                            let empty_row = matches!(policy, TableHeaders::FirstRow | TableHeaders::Both) && rows.first().is_none_or(|row| row.iter().skip(corner(row)).any(blank));
                            let empty_column = matches!(policy, TableHeaders::FirstColumn | TableHeaders::Both) && rows.iter().any(|row| row.first().is_none_or(|cell| cell.trim().is_empty()));
                            if empty_row || empty_column { issue("table_declared_header_empty", Some(id), "finding", None, None); }
                        }
                    }
                    if !format.merges.is_empty() { issue("table_merged_semantics_unverified", Some(id), "manual_review", None, None); }
                    for (row_index, row) in rows.iter().enumerate() {
                        for (col_index, cell_text) in row.iter().enumerate() {
                            if cell_text.trim().is_empty() { continue; }
                            let (_, _, h_merge, v_merge) = crate::table_format::merge_flags(format, row_index, col_index);
                            if h_merge || v_merge { continue; }
                            let cell_id = format!("{id}[{row_index},{col_index}]");
                            let style = format.cell_style(row_index, col_index);
                            let fill = style.fill.as_deref().unwrap_or(crate::table_format::default_fill(row_index));
                            if fill == "none" {
                                reason.set(Some("table_cell_unfilled"));
                                issue("contrast_background_unverified", Some(&cell_id), "unsupported", None, None);
                                contrast_unsupported += 1;
                                continue;
                            }
                            let text_format = style.text(cell_text);
                            let styled = text_format.paragraphs.iter().flat_map(|p| &p.runs).any(|run| run.style.highlight.as_deref().is_some_and(|v| v != "none") || run.style.baseline.is_some_and(|v| v != 0));
                            if styled {
                                reason.set(Some(contrast::TEXT_STYLE));
                                issue("contrast_background_unverified", Some(&cell_id), "unsupported", None, None);
                                contrast_unsupported += 1;
                                continue;
                            }
                            let default_fg = crate::table_format::effective_default_color(row_index, style.fill.as_deref(), slide_theme);
                            let default_bold = row_index == 0;
                            let mut verified = true;
                            let mut check_cell = |fg: &str, size: f64, bold: bool| {
                                let required = needed_contrast(size * element_scale, bold);
                                match crate::design::contrast(fg, fill, slide_theme) {
                                    Some(ratio) if ratio < required => issue("text_contrast_low", Some(&cell_id), "finding", Some(ratio), Some(required)),
                                    None => { verified = false; issue("contrast_color_unverified", Some(&cell_id), "unsupported", None, None); }
                                    _ => {}
                                }
                            };
                            if text_format.paragraphs.is_empty() {
                                check_cell(default_fg, *font_size, default_bold);
                            } else {
                                for run in text_format.paragraphs.iter().flat_map(|p| &p.runs).filter(|run| !run.text.trim().is_empty()) {
                                    check_cell(
                                        run.style.color.as_deref().unwrap_or(default_fg),
                                        run.style.font_size.unwrap_or(*font_size),
                                        run.style.bold.unwrap_or(default_bold),
                                    );
                                }
                            }
                            if verified { contrast_checked += 1; } else { contrast_unsupported += 1; }
                        }
                    }
                }
                Element::Text { text, color, font_size, bold, format, .. } | Element::Shape { text, color, font_size, bold, format, .. } if !text.trim().is_empty() => {
                    let styled = format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).any(|run| run.style.highlight.as_deref().is_some_and(|value| value != "none") || run.style.baseline.is_some_and(|value| value != 0));
                    let site = backdrops.get(id);
                    match if styled { Backdrop::Unsupported(contrast::TEXT_STYLE) } else { site.map_or(Backdrop::Unsupported(contrast::UNSUPPORTED_BACKDROP), |site| site.backdrop.clone()) } {
                        Backdrop::Unsupported(why) => { reason.set(Some(why)); issue("contrast_background_unverified", Some(id), "unsupported", None, None); contrast_unsupported += 1; }
                        Backdrop::Solid(background) => {
                            let scale = site.map_or(1.0, |site| site.scale) * format.font_scale();
                            let mut verified = true;
                            let mut check = |color: &str, size: f64, bold: bool| {
                                let required = needed_contrast(size * scale, bold);
                                match crate::design::contrast(color, &background, slide_theme) {
                                    Some(ratio) if ratio < required => issue("text_contrast_low", Some(id), "finding", Some(ratio), Some(required)),
                                    None => { verified = false; issue("contrast_color_unverified", Some(id), "unsupported", None, None) }
                                    _ => {}
                                }
                            };
                            if format.paragraphs.is_empty() { check(color, *font_size, *bold); }
                            else { for run in format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter(|run| !run.text.trim().is_empty()) { check(run.style.color.as_deref().unwrap_or(color), run.style.font_size.unwrap_or(*font_size), run.style.bold.unwrap_or(*bold)); } }
                            if verified { contrast_checked += 1; } else { contrast_unsupported += 1; }
                        }
                    }
                }
                Element::Chart { .. } | Element::Group { .. } => {
                    if metadata.and_then(|metadata| metadata.description.as_deref()).is_none_or(|description| description.trim().is_empty()) { issue(if matches!(element, Element::Chart { .. }) { "chart_alt_missing" } else { "group_alt_missing" }, Some(id), "finding", None, None); }
                    if matches!(element, Element::Group { .. }) { issue("group_reading_order_unverified", Some(id), "manual_review", None, None); }
                }
                _ => {},
            }
        }
    }
    AccessibilityReport { issues, checked_features: ["slide_titles", "image_descriptions", "solid_rgb_text_contrast", "table_header_presence", "merged_table_flags", "top_level_reading_order", "decoration_flags"].map(str::to_owned).to_vec(), contrast_checked, contrast_unsupported, limitations: ["Not a WCAG certification or screen-reader test", "Alternative text meaning and arbitrary personal data are not inferred", "Text contrast is compared only with one known solid color behind the text: the fill of the shape that holds it, where the outline of a rectangle, rounded rectangle or ellipse contains the text (a turned shape included), a shape that covers it, or the slide background; images, charts, tables, gradients, transparency, partial covers, soft edges, other or custom outlines, a connector or an unfilled outline whose stroke (as wide as it is drawn, with its corners and arrowheads) crosses the text frame, and the reach of a shadow, glow or reflection stay unsupported with a reason, and so does rotated or skewed text whose background is not its own fill", "Table header associations and group reading order require review"].map(str::to_owned).to_vec(), wcag_certified: false }
}

/// `Definition` is all that AISlide records about how the slides were made (`provenance`): the report or the input of a guided creation, the sources, the definitions
/// of the parts, the references and the IDs of removed slides. `CustomXml` is what other programs keep in the file; without it the record goes too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionCategory { Definition, CustomXml, Comments, Notes, UnusedMedia, OffSlide, Invisible }

/// What a copy to give away is without, unless its author chooses otherwise.
fn preselected() -> BTreeSet<InspectionCategory> { BTreeSet::from([InspectionCategory::Definition]) }

fn is_zero_usize(count: &usize) -> bool { *count == 0 }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InspectionFinding {
    pub category: InspectionCategory,
    pub count: usize,
    pub paths: Vec<String>,
    /// Whether a clean copy is without this category when none is named (`CleanCopyOptions`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preselected: bool,
    /// For `definition`: whether the file has a record of AISlide (`provenance::NS`, or that of another version).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aislide_provenance: bool,
    /// For `definition`: managed part definitions currently stored in AISlide provenance.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub managed_parts: usize,
    /// For `definition`: managed part definitions marked `stale`, whose stored `spec` predates manual slide edits.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub stale_parts: usize,
    /// For `definition`: the sections of the report that the slides were made from. A report in the file that the document could not read has none here.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub report_sections: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersonalDataCandidate { pub rule: String, pub scope: String, pub surface: String, pub count: usize, pub locations: Vec<Vec<usize>>, pub masked_value: String }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InspectionReport {
    pub findings: Vec<InspectionFinding>,
    /// What the file as it would be exported now says about the slides beside them: `thumbnail`, `slide_titles`, `comment_authors` (`former_content`). None is a
    /// category: every clean copy is without the first and has the others only as the slides are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub file_details: Vec<String>,
    pub candidates: Vec<PersonalDataCandidate>, pub candidate_scan_truncated: bool, pub limitations: Vec<String>, pub complete_personal_data_detection: bool,
}

#[derive(Default)]
struct CandidateScan {
    entries: BTreeMap<(String, String, String), PersonalDataCandidate>,
    bytes: usize,
    locations: usize,
    truncated: bool,
}

impl CandidateScan {
    fn record(&mut self, rule: &str, scope: &str, surface: &str, location: &[usize], offset: usize) {
        if self.locations >= 4096 { self.truncated = true; return; }
        self.locations += 1;
        let entry = self.entries.entry((rule.into(), scope.into(), surface.into())).or_insert_with(|| PersonalDataCandidate { rule: rule.into(), scope: scope.into(), surface: surface.into(), count: 0, locations: Vec::new(), masked_value: "[REDACTED]".into() });
        entry.count += 1;
        let mut location = location.to_vec(); location.push(offset); entry.locations.push(location);
    }

    fn text(&mut self, text: &str, scope: &str, surface: &str, location: &[usize]) {
        self.bytes = self.bytes.saturating_add(text.len());
        if self.bytes > 8 * 1024 * 1024 { self.truncated = true; return; }
        let email_character = |character: char| character.is_ascii_alphanumeric() || "._%+-@".contains(character);
        let mut start = 0;
        for token in text.split(|character| !email_character(character)) {
            if let Some(relative) = text[start..].find(token) { start += relative; }
            let token = token.trim_matches('.');
            if let Some((local, domain)) = token.split_once('@') {
                if !local.is_empty() && local.len() <= 64 && !local.contains('@') && !domain.contains('@') && domain.len() <= 253 && domain.split('.').count() >= 2 && domain.split('.').all(|label| !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')) && domain.rsplit('.').next().is_some_and(|label| label.len() >= 2 && label.bytes().all(|byte| byte.is_ascii_alphabetic())) { self.record("email_candidate", scope, surface, location, text[..start].chars().count()); }
            }
            start = (start + token.len()).min(text.len());
        }
        let bytes = text.as_bytes(); let mut index = 0;
        while index < bytes.len() {
            if !(bytes[index].is_ascii_digit() || matches!(bytes[index], b'+' | b'(')) || (index > 0 && (bytes[index - 1].is_ascii_alphanumeric() || matches!(bytes[index - 1], b'-' | b'@'))) { index += 1; continue; }
            let begin = index;
            while index < bytes.len() && (bytes[index].is_ascii_digit() || matches!(bytes[index], b'+' | b'(' | b')' | b' ' | b'-' | b'.')) { index += 1; }
            let token = text[begin..index].trim();
            let digits = token.bytes().filter(u8::is_ascii_digit).count();
            let groups: Vec<_> = token.split(|character: char| !character.is_ascii_digit()).filter(|group| !group.is_empty()).collect();
            let phone = (10..=15).contains(&digits) && groups.len() >= 3 && groups.len() <= 5 && (token.starts_with('+') || token.starts_with('(') || token.bytes().filter(|byte| *byte == b'-').count() == 2) && !groups.iter().any(|group| group.len() > 4);
            if phone { self.record("phone_candidate", scope, surface, location, text[..begin].chars().count()); }
        }
    }

    fn document(&mut self, document: &crate::document::Document) {
        let scope = "current_deck";
        self.text(&document.deck.title, scope, "document_title", &[]);
        for (slide_index, slide) in document.deck.slides.iter().enumerate() {
            self.text(&slide.title, scope, "slide_title", &[slide_index]);
            self.text(&slide.notes, scope, "notes", &[slide_index]);
            for (paragraph_index, paragraph) in slide.notes_paragraphs.iter().enumerate() { self.text(&crate::rich_text::plain_text(std::slice::from_ref(paragraph)), scope, "rich_notes", &[slide_index, paragraph_index]); }
            for (element_index, element) in element_list(&slide.elements).iter().enumerate() {
                match element {
                    crate::model::Element::Text { text, .. } | crate::model::Element::Shape { text, .. } => self.text(text, scope, "text", &[slide_index, element_index]),
                    crate::model::Element::Table { rows, .. } => for (row_index, row) in rows.iter().enumerate() { for (column_index, cell) in row.iter().enumerate() { self.text(cell, scope, "table_cell", &[slide_index, element_index, row_index, column_index]); } },
                    crate::model::Element::Picture { alt, .. } => self.text(alt, scope, "alternative_text", &[slide_index, element_index]),
                    _ => {},
                }
            }
            if let Some(review) = &slide.review {
                for (index, comment) in review.comments.iter().enumerate() {
                    self.text(&comment.text, scope, "legacy_comment", &[slide_index, index]);
                    self.text(&comment.author, scope, "comment_author", &[slide_index, index]);
                }
                for (index, thread) in review.modern_threads.iter().flatten().enumerate() {
                    self.text(&crate::rich_text::plain_text(&thread.body), scope, "modern_comment", &[slide_index, index]);
                    self.text(&thread.author.name, scope, "comment_author", &[slide_index, index, 0]);
                    self.text(&thread.author.user_id, scope, "comment_author", &[slide_index, index, 1]);
                    for (reply_index, reply) in thread.replies.iter().enumerate() {
                        self.text(&crate::rich_text::plain_text(&reply.body), scope, "modern_reply", &[slide_index, index, reply_index]);
                        self.text(&reply.author.name, scope, "comment_author", &[slide_index, index, reply_index, 0]);
                        self.text(&reply.author.user_id, scope, "comment_author", &[slide_index, index, reply_index, 1]);
                    }
                }
            }
        }
        self.sources(&document.sources, scope);
        self.parts(&document.parts, scope);
        self.input(&document.guided_record, scope, "guided_record");
        self.input(&document.report, scope, "report");
    }

    /// Reads all texts of a value but its pictures. `location` leads to the value, and `index` counts the texts in it.
    fn strings(&mut self, value: &serde_json::Value, scope: &str, surface: &str, location: &[usize], index: &mut usize) {
        match value {
            serde_json::Value::String(text) => { self.text(text, scope, surface, &[location, &[*index]].concat()); *index += 1; }
            serde_json::Value::Array(values) => for value in values { self.strings(value, scope, surface, location, index); },
            serde_json::Value::Object(values) => for (_, value) in values.iter().filter(|(name, _)| *name != "base64") { self.strings(value, scope, surface, location, index); },
            _ => {},
        }
    }

    fn parts(&mut self, parts: &[crate::parts::state::PartInstance], scope: &str) {
        for (part_index, part) in parts.iter().enumerate() {
            if let Ok(value) = serde_json::to_value(&part.spec) { self.strings(&value, scope, "part_metadata", &[part_index], &mut 0); }
        }
    }

    /// Reads what a presentation was made from.
    fn input(&mut self, input: &impl Serialize, scope: &str, surface: &str) {
        if let Ok(value) = serde_json::to_value(input) { self.strings(&value, scope, surface, &[], &mut 0); }
    }

    fn sources(&mut self, sources: &[crate::sources::SourceDocument], scope: &str) {
        for (source_index, source) in sources.iter().enumerate() {
            self.text(&source.text, scope, "source_plain", &[source_index]);
            for (table_index, table) in source.tables.iter().enumerate() {
                for (column_index, column) in table.columns.iter().enumerate() { self.text(column, scope, "source_cell", &[source_index, table_index, 0, column_index]); }
                for (row_index, row) in table.rows.iter().enumerate() { for (column_index, value) in row.iter().enumerate() { if let Some(text) = value.as_str() { self.text(text, scope, "source_cell", &[source_index, table_index, row_index + 1, column_index]); } } }
            }
        }
    }

    fn package(&mut self, package: &crate::package::Package, scope: &str, properties_only: bool) -> Result<()> {
        for (part_index, (path, kind)) in content_types(package)?.into_iter().enumerate() {
            let core_properties = kind == "application/vnd.openxmlformats-package.core-properties+xml";
            let custom_properties = kind == "application/vnd.openxmlformats-officedocument.custom-properties+xml";
            let surface = if core_properties { "core_properties" } else if custom_properties { "custom_properties" }
                else if properties_only { continue; }
                else if comment_type(&kind) { "comments_xml" }
                else if kind == "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml" { "notes_xml" }
                else if kind == "application/vnd.openxmlformats-officedocument.presentationml.slide+xml" { "slide_xml" }
                else { continue; };
            let xml = package.text(&path)?;
            if self.bytes.saturating_add(xml.len()) > 8 * 1024 * 1024 { self.truncated = true; continue; }
            let parsed = crate::pptx::parse(xml)?;
            for (node_index, node) in parsed.descendants().filter(|node| node.is_element()).enumerate() {
                let location = [part_index, node_index];
                if core_properties || custom_properties {
                    if node.children().any(|node| node.is_element()) { continue; }
                    if let Some(text) = node.text().filter(|text| !text.trim().is_empty()) {
                        self.text(text, scope, surface, &location);
                        if custom_properties || matches!(node.tag_name().name(), "creator" | "lastModifiedBy") { self.record("personal_property_candidate", scope, surface, &location, 0); }
                    }
                } else if node.has_tag_name((crate::native::A, "p")) {
                    let text: String = node.descendants().filter(|node| node.has_tag_name((crate::native::A, "t"))).filter_map(|node| node.text()).collect();
                    self.text(&text, scope, surface, &location);
                } else if node.has_tag_name((crate::native::P, "text")) { self.text(node.text().unwrap_or(""), scope, surface, &location); }
                else if node.has_tag_name((crate::comments::modern::NS, "author")) || node.has_tag_name((crate::native::P, "cmAuthor")) {
                    for name in ["name", "userId", "initials"] { if let Some(value) = node.attribute(name) { self.text(value, scope, "comment_author", &location); } }
                }
            }
        }
        if !properties_only { if let Some((_, provenance)) = crate::provenance::read(package)? {
            self.sources(&provenance.sources, scope);
            self.parts(&provenance.parts, scope);
            self.input(&provenance.guided_record, scope, "guided_record");
            self.input(&provenance.report, scope, "report");
        } }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleanCopyOptions { pub new_document_id: String, #[serde(default = "preselected")] pub categories: BTreeSet<InspectionCategory>, pub confirmed: bool }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CleanCopy {
    pub bytes: Vec<u8>,
    pub document: crate::document::Document,
    pub inspection: InspectionReport,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

fn content_types(package: &crate::package::Package) -> Result<BTreeMap<String, String>> {
    let parsed = crate::pptx::parse(package.text("[Content_Types].xml")?)?;
    if !parsed.root_element().has_tag_name((CT, "Types")) { return Err(Error::Invalid("[Content_Types].xml: OPC content types root".into())); }
    let mut overrides = BTreeSet::new();
    let mut defaults = BTreeSet::new();
    let mut override_types = BTreeMap::new();
    let mut default_types = BTreeMap::new();
    for node in parsed.root_element().children().filter(|node| node.is_element()) {
        let (key, entries, types) = if node.has_tag_name((CT, "Override")) {
            (node.attribute("PartName").ok_or_else(|| Error::Invalid("[Content_Types].xml: override part name missing".into()))?, &mut overrides, &mut override_types)
        } else if node.has_tag_name((CT, "Default")) {
            (node.attribute("Extension").ok_or_else(|| Error::Invalid("[Content_Types].xml: default extension missing".into()))?, &mut defaults, &mut default_types)
        } else { return Err(Error::Invalid("[Content_Types].xml: unknown content type declaration".into())); };
        if key.is_empty() || node.attribute("ContentType").is_none_or(str::is_empty) { return Err(Error::Invalid("[Content_Types].xml: empty content type declaration".into())); }
        if !entries.insert(key.to_ascii_lowercase()) { return Err(Error::Invalid(format!("[Content_Types].xml: duplicate content type declaration {key}"))); }
        if let Some(kind) = node.attribute("ContentType") { types.insert(key, kind); }
    }
    let mut result = BTreeMap::new();
    let mut part_name = String::new();
    for path in package.part_names() {
        part_name.clear(); part_name.push('/'); part_name.push_str(path);
        let kind = override_types.get(part_name.as_str()).or_else(|| path.rsplit('.').next().and_then(|extension| default_types.get(extension)));
        if let Some(kind) = kind { result.insert(path.into(), (*kind).into()); }
    }
    Ok(result)
}

pub(crate) fn ensure_unprotected(package: &crate::package::Package) -> Result<()> {
    ensure_protection(package, false)
}

pub(crate) fn ensure_slide_copy(package: &crate::package::Package) -> Result<()> {
    ensure_native_write(package, "slide duplication")
}

pub(crate) fn ensure_metadata_detach(package: &crate::package::Package) -> Result<()> {
    ensure_native_write(package, "part metadata detach")
}

pub(crate) fn ensure_native_write(package: &crate::package::Package, operation: &str) -> Result<()> {
    ensure_protection(package, true).map_err(|error| match error {
        Error::Unsupported(reason) => Error::Unsupported(format!("{operation} rejected: {reason}")),
        error => error,
    })
}

fn protection_xml<'a>(package: &'a crate::package::Package, path: &str) -> Result<std::borrow::Cow<'a, str>> {
    use std::borrow::Cow;
    let bytes = package.part(path)?;
    if bytes.len() > 4 * 1024 * 1024 { return Err(Error::Limit(format!("{path}: XML part > 4 MiB"))); }
    let utf16 = if bytes.starts_with(&[0xff, 0xfe]) { Some((true, &bytes[2..])) }
        else if bytes.starts_with(&[0xfe, 0xff]) { Some((false, &bytes[2..])) }
        else if bytes.starts_with(&[b'<', 0, b'?', 0]) { Some((true, bytes)) }
        else if bytes.starts_with(&[0, b'<', 0, b'?']) { Some((false, bytes)) }
        else { None };
    if let Some((little_endian, bytes)) = utf16 {
        if bytes.len() % 2 != 0 { return Err(Error::Unsupported(format!("{path}: invalid UTF-16 XML encoding"))); }
        let units = bytes.chunks_exact(2).map(|unit| if little_endian { u16::from_le_bytes([unit[0], unit[1]]) } else { u16::from_be_bytes([unit[0], unit[1]]) }).collect::<Vec<_>>();
        return String::from_utf16(&units).map(Cow::Owned).map_err(|_| Error::Unsupported(format!("{path}: invalid UTF-16 XML encoding")));
    }
    std::str::from_utf8(bytes).map(Cow::Borrowed).map_err(|_| Error::Unsupported(format!("{path}: unsupported XML encoding")))
}

const PROTECTION_ELEMENT_NAMES: [&str; 3] = ["Signature", "EncryptedData", "modifyVerifier"];

fn ensure_protection(package: &crate::package::Package, preserve_labels: bool) -> Result<()> {
    for path in package.part_names() {
        let lower = path.to_ascii_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        let reason = if lower.starts_with("_xmlsignatures/") { Some("signed package marker") }
            else if matches!(name, "encryptedpackage" | "encryptioninfo") { Some("encrypted package marker") }
            else if !preserve_labels && lower.contains("labelinfo") { Some("classification label marker") }
            else { None };
        if let Some(reason) = reason { return Err(Error::Unsupported(format!("{path}: {reason}"))); }
    }
    for relation in relationships(package, !preserve_labels)? {
        if relation.kind.starts_with("http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/") {
            return Err(Error::Unsupported(format!("{}: signed package relationship {} ({})", relation.part, relation.id, relation.kind)));
        }
    }
    for (path, kind) in content_types(package)? {
        let lower = path.to_ascii_lowercase(); let lower_kind = kind.to_ascii_lowercase();
        if matches!(lower_kind.as_str(), "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml" | "application/vnd.openxmlformats-package.digital-signature-origin" | "application/vnd.openxmlformats-package.digital-signature-certificate")
            || !preserve_labels && lower_kind.contains("sensitivitylabel") {
            return Err(Error::Unsupported(format!("{path}: protected content type {kind}")));
        }
        if lower.ends_with(".xml") || lower_kind.ends_with("+xml") || lower_kind == "application/xml" || lower_kind == "text/xml" {
            let xml = match protection_xml(package, &path) {
                Ok(xml) => xml,
                Err(Error::Unsupported(_) | Error::Limit(_)) if preserve_labels => continue,
                Err(error) => return Err(error),
            };
            // Absence is sufficient to skip native element checks; presence still requires namespace-aware parsing.
            if preserve_labels && !PROTECTION_ELEMENT_NAMES.iter().any(|name| xml.contains(name)) { continue; }
            let parsed = match crate::pptx::parse(&xml) {
                Ok(parsed) => parsed,
                // Native reads validate required parts; optional XML outside the scan budget remains opaque.
                Err(Error::Xml(_) | Error::Limit(_)) if preserve_labels => continue,
                Err(Error::Xml(roxmltree::Error::NodesLimitReached)) => return Err(Error::Limit(format!("{path}: XML node limit"))),
                Err(Error::Xml(roxmltree::Error::DtdDetected)) => return Err(Error::Unsupported(format!("{path}: XML DTD is not supported"))),
                Err(Error::Limit(reason)) => return Err(Error::Limit(format!("{path}: {reason}"))),
                Err(error) => return Err(error),
            };
            if let Some(node) = parsed.descendants().filter(|node| node.is_element()).find(|node| {
                let namespace = node.tag_name().namespace().unwrap_or("").to_ascii_lowercase();
                (!preserve_labels && (namespace.contains("sensitivitylabel") || namespace.contains("miplabel") || namespace.contains("labelmetadata")
                    || node.attribute("name").is_some_and(|name| name.to_ascii_lowercase().starts_with("msip_label_"))))
                    || node.has_tag_name((crate::native::P, "modifyVerifier"))
                    || node.has_tag_name(("http://www.w3.org/2001/04/xmlenc#", "EncryptedData"))
                    || node.has_tag_name(("http://www.w3.org/2000/09/xmldsig#", "Signature"))
            }) {
                return Err(Error::Unsupported(format!("{path}: protected element {{{}}}{}", node.tag_name().namespace().unwrap_or(""), node.tag_name().name())));
            }
        }
    }
    Ok(())
}

fn current_package(document: &crate::document::Document) -> Result<crate::package::Package> {
    use base64::Engine;
    let bytes = if let Some(origin) = &document.origin {
        let bytes = base64::engine::general_purpose::STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("origin encoding".into()))?;
        crate::native::save(bytes, crate::reading::Reading::of(origin), &document.deck, &document.parts)?
    } else { crate::pptx::export_pptx(&document.deck)? };
    crate::package::Package::open(crate::provenance::attach(bytes, document, &mut Vec::new())?)
}

fn hidden_or_offslide(package: &crate::package::Package) -> Result<BTreeMap<InspectionCategory, BTreeMap<String, BTreeSet<String>>>> {
    use crate::native::{P, A, child, properties};
    let main = crate::pptx::relationship_targets(package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    let parsed = crate::pptx::parse(package.text(&main)?)?;
    let size = child(parsed.root_element(), P, "sldSz").ok_or_else(|| Error::Invalid("slide size missing".into()))?;
    let number = |node: roxmltree::Node<'_, '_>, name: &str| node.attribute(name).and_then(|value| value.parse::<f64>().ok()).filter(|value| value.is_finite());
    let width = number(size, "cx").ok_or_else(|| Error::Invalid("slide width".into()))?;
    let height = number(size, "cy").ok_or_else(|| Error::Invalid("slide height".into()))?;
    let mut result: BTreeMap<InspectionCategory, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for path in crate::pptx::slide_paths(package)? {
        let parsed = crate::pptx::parse(package.text(&path)?)?;
        let Some(tree) = child(parsed.root_element(), P, "cSld").and_then(|node| child(node, P, "spTree")) else { continue };
        for shape in tree.children().filter(|node| crate::native::is_shape(*node)) {
            let Some(props) = properties(shape) else { continue };
            let Some(id) = props.attribute("id") else { continue };
            let mut categories = Vec::new();
            if matches!(props.attribute("hidden"), Some("1" | "true")) { categories.push(InspectionCategory::Invisible); }
            let transform = child(shape, P, "xfrm").or_else(|| child(shape, P, if shape.has_tag_name((P, "grpSp")) { "grpSpPr" } else { "spPr" }).and_then(|node| child(node, A, "xfrm")));
            if let Some(transform) = transform.filter(|node| number(*node, "rot").unwrap_or(0.0) == 0.0) {
                if let (Some(offset), Some(extent)) = (child(transform, A, "off"), child(transform, A, "ext")) {
                    if let (Some(left), Some(top), Some(object_width), Some(object_height)) = (number(offset, "x"), number(offset, "y"), number(extent, "cx"), number(extent, "cy")) {
                        if object_width > 0.0 && object_height > 0.0 && (left >= width || top >= height || left + object_width <= 0.0 || top + object_height <= 0.0) { categories.push(InspectionCategory::OffSlide); }
                    }
                }
            }
            for category in categories { result.entry(category).or_default().entry(path.clone()).or_default().insert(id.into()); }
        }
    }
    Ok(result)
}

fn comment_type(kind: &str) -> bool {
    ["application/vnd.openxmlformats-officedocument.presentationml.comments+xml", "application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml", crate::comments::modern::MIME, crate::comments::modern::AUTHORS_MIME].contains(&kind)
}

pub fn inspect_document(document: &crate::document::Document) -> Result<InspectionReport> {
    inspect_document_inner(document).map_err(|_| Error::Invalid("document inspection failed validation; no candidate values returned".into()))
}

/// What a part of the file is for whoever wants to give the file away. `reached` has the parts that the presentation shows or uses.
fn category_of(path: &str, kind: &str, relations: &[Relationship], reached: &BTreeSet<String>) -> Option<InspectionCategory> {
    use InspectionCategory::*;
    if comment_type(kind) { Some(Comments) }
    else if kind == "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml" { Some(Notes) }
    else if path.starts_with("customXml/") || relations.iter().any(|relation| relation.kind == format!("{}/customXml", crate::native::R) && relation.target.as_deref() == Some(path)) { Some(CustomXml) }
    else if path != "[Content_Types].xml" && !path.ends_with(".rels") && !reached.contains(&path.to_ascii_lowercase()) { Some(UnusedMedia) }
    else { None }
}

fn inspect_document_inner(document: &crate::document::Document) -> Result<InspectionReport> {
    use InspectionCategory::*;
    use base64::Engine;
    crate::document::verify(document)?;
    let mut candidates = CandidateScan::default();
    candidates.document(document);
    let mut found: BTreeMap<InspectionCategory, BTreeSet<String>> = [Definition, CustomXml, Comments, Notes, UnusedMedia, OffSlide, Invisible].into_iter().map(|category| (category, BTreeSet::new())).collect();
    let definition = found.entry(Definition).or_default();
    for (list, count) in [("sources", document.sources.len()), ("parts", document.parts.len())] { for index in 0..count { definition.insert(format!("document/{list}/{index}")); } }
    for (field, present) in [("report", document.report.is_some()), ("guided_record", document.guided_record.is_some()), ("references", document.references.is_some()), ("ids", !document.ids.is_empty())] {
        if present { definition.insert(format!("document/{field}")); }
    }
    for (index, slide) in document.deck.slides.iter().enumerate() {
        if !slide.notes.is_empty() { found.entry(Notes).or_default().insert(format!("document/deck/slides/{index}/notes")); }
        for position in 0..slide.review.as_ref().map_or(0, |review| review.comments.len()) { found.entry(Comments).or_default().insert(format!("document/deck/slides/{index}/review/comments/{position}")); }
    }
    let (mut aislide_provenance, mut file_details) = (false, Vec::new());
    let managed_parts = document.parts.len();
    let stale_parts = document.parts.iter().filter(|part| part.stale).count();
    let mut packages = vec![("current", current_package(document)?)];
    if let Some(origin) = &document.origin { packages.push(("original", crate::origin_cache::Origin::new(base64::engine::general_purpose::STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("origin encoding".into()))?).package()?)); }
    for (scope, package) in packages {
        candidates.package(&package, if scope == "current" { "current_deck" } else { "embedded_origin" }, scope == "current")?;
        let relations = relationships(&package, true)?; let reached = crate::package_use::shown(&package, &relations, &BTreeSet::new())?;
        if scope == "current" { file_details = crate::former_content::details(&package, &relations); }
        let records = crate::provenance::parts_of_records(&package)?;
        aislide_provenance |= !records.is_empty();
        for (path, kind) in content_types(&package)? {
            let category = if records.contains(&path) { Some(Definition).filter(|_| !path.ends_with(".rels")) } else { category_of(&path, &kind, &relations, &reached) };
            if let Some(category) = category { found.entry(category).or_default().insert(format!("{scope}/{path}")); }
        }
        for (category, parts) in hidden_or_offslide(&package)? { for (path, ids) in parts { for id in ids { found.entry(category).or_default().insert(format!("{scope}/{path}#shape-{id}")); } } }
    }
    let preselected = preselected();
    let findings = found.into_iter().map(|(category, paths)| {
        let definition = category == Definition;
        InspectionFinding {
            category, count: paths.len(), paths: Vec::new(),
            preselected: preselected.contains(&category),
            aislide_provenance: definition && aislide_provenance,
            managed_parts: if definition { managed_parts } else { 0 },
            stale_parts: if definition { stale_parts } else { 0 },
            report_sections: document.report.as_ref().filter(|_| definition).map_or(0, |report| report.sections.len()),
        }
    }).collect();
    Ok(InspectionReport { findings, file_details, candidates: candidates.entries.into_values().collect(), candidate_scan_truncated: candidates.truncated, limitations: ["Candidates require manual review; email, formatted phone and personal-property rules are not proof of personal data or completeness", "Numeric locations and Unicode-scalar offsets are scope-local; matched values and paths are never returned", "Current deck and embedded origin are scanned separately; history and recovery snapshots retain previous content", "The scan is bounded to 8 MiB of text and 4096 candidate locations; no OCR or embedded binary inspection", "Off-slide covers wholly outside, unrotated top-level objects; invisible covers native hidden top-level objects", "External relationships are inspected as metadata only; no targets are fetched or executed", "What another version of AISlide recorded in the presentation is counted as definition but not scanned; an unchanged export keeps it, and the first edit or a clean copy removes it", "The report can have words, numbers and pictures that were changed on the slides since or that no slide shows", "The names of the slides and the title in the properties of the file can have words that no slide shows; a clean copy without the definition only replaces those that are titles of the report"].map(str::to_owned).to_vec(), complete_personal_data_detection: false })
}

fn remove_shapes(package: &mut crate::package::Package, selected: &BTreeSet<InspectionCategory>, document: &crate::document::Document) -> Result<BTreeSet<(String, String)>> {
    let native = crate::native::read(package)?;
    let mut paths: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (category, parts) in hidden_or_offslide(package)? { if selected.contains(&category) { for (path, ids) in parts { paths.entry(path).or_default().extend(ids); } } }
    let mut removed = BTreeSet::new();
    for (path, ids) in paths {
        let binding = native.slides.iter().find(|binding| binding.path == path).ok_or_else(|| Error::Invalid("redaction slide missing".into()))?;
        let xml = package.text(&path)?.to_owned(); let parsed = crate::pptx::parse(&xml)?;
        let shapes: Vec<_> = parsed.descendants().filter(|node| crate::native::is_shape(*node) && crate::native::properties(*node).and_then(|node| node.attribute("id")).is_some_and(|id| ids.contains(id))).collect();
        let ids: BTreeSet<_> = shapes.iter().flat_map(|shape| shape.descendants()).filter(|node| crate::native::is_shape(*node)).filter_map(|node| crate::native::properties(node).and_then(|props| props.attribute("id"))).map(str::to_owned).collect();
        for (element_id, numeric) in &binding.nodes { if ids.contains(numeric) { removed.insert((binding.id.clone(), element_id.clone())); } }
        let mut edits = Vec::new();
        for node in parsed.descendants().filter(|node| node.is_element()) {
            if shapes.iter().any(|shape| node.ancestors().any(|ancestor| ancestor == *shape)) { continue; }
            if node.attributes().any(|attribute| ["spid", "spId"].contains(&attribute.name()) && ids.contains(attribute.value())) { return Err(Error::Unsupported("redacted shape is referenced by native animation/metadata".into())); }
            if ["stCxn", "endCxn"].contains(&node.tag_name().name()) && node.attribute("id").is_some_and(|id| ids.contains(id)) { edits.push((node.range(), String::new())); }
        }
        for shape in shapes { edits.push((shape.range(), String::new())); }
        package.replace_part(&path, crate::native_save::apply(xml, edits)?)?;
    }
    if !selected.contains(&InspectionCategory::Definition) && document.bindings.iter().any(|binding| removed.contains(&(binding.slide_id.clone(), binding.element_id.clone()))) { return Err(Error::Unsupported("removing a source-bound object also requires explicit definition selection".into())); }
    Ok(removed)
}

/// Takes the names of modern comments off the slides: those that `gone` picks by the slide and the number of the relationship.
pub(crate) fn remove_modern_links(package: &mut crate::package::Package, gone: impl Fn(&str, &str) -> bool) -> Result<()> {
    for path in crate::pptx::slide_paths(package)? {
        let xml = package.text(&path)?.to_owned(); let parsed = crate::pptx::parse(&xml)?;
        let edits: Vec<_> = crate::native::child(parsed.root_element(), crate::native::P, "extLst").into_iter().flat_map(|list| list.children()).filter(|node| node.has_tag_name((crate::native::P, "ext")) && node.attribute("uri") == Some(crate::comments::modern::EXT) && node.descendants().filter_map(|node| node.attribute((crate::native::R, "id"))).all(|id| gone(&path, id))).map(|node| (node.range(), String::new())).collect();
        if !edits.is_empty() { package.replace_part(&path, crate::native_save::apply(xml, edits)?)?; }
    }
    Ok(())
}

/// Takes all that `InspectionCategory::Definition` stands for out of a document.
fn forget_definition(document: &mut crate::document::Document) {
    document.sources.clear();
    document.bindings.clear();
    document.parts.clear();
    document.references = None;
    document.guided_record = None;
    document.report = None;
    document.ids = Default::default();
}

/// Takes the descriptions that AISlide has written for stale parts off the slides: they say what the definition says, also where the part shows something else by now.
/// Answers with the parts that had one.
fn forget_descriptions(deck: &mut crate::model::Deck, parts: &[crate::parts::state::PartInstance]) -> Vec<String> {
    let mut described = Vec::new();
    for part in parts.iter().filter(|part| part.stale) {
        let Some(slide) = deck.slides.iter_mut().find(|slide| slide.id == part.slide_id) else { continue; };
        let (Some(root), Some(review)) = (slide.elements.iter().find(|element| element.bounds().0 == part.element_id), slide.review.as_mut()) else { continue; };
        let ids: BTreeSet<&str> = element_list(std::slice::from_ref(root)).into_iter().map(|element| element.bounds().0).collect();
        let before = review.accessibility.len();
        review.accessibility.retain(|id, metadata| !metadata.generated || !ids.contains(id.as_str()));
        if review.accessibility.len() < before { described.push(format!("{}/{}", part.slide_id, part.element_id)); }
    }
    described
}

pub fn export_clean_copy(document: &crate::document::Document, options: &CleanCopyOptions) -> Result<CleanCopy> {
    use InspectionCategory::*;
    crate::document::verify(document)?;
    valid_text(&options.new_document_id, 80)?;
    if !options.confirmed || options.new_document_id.is_empty() || options.new_document_id == document.id || options.categories.is_empty() { return Err(Error::Invalid("clean-copy export requires confirmation, at least one category and a new document ID".into())); }
    let mut categories = options.categories.clone();
    if categories.contains(&CustomXml) { categories.insert(Definition); }
    // The first export already leaves out the metadata that the selected categories remove, and the stale part definitions, with the
    // creation record's parts of their slides, that a clean copy always detaches, so a record too large to write (issue 123) does not stop
    // the clean copy that removes it.
    let mut exported = document.clone();
    let stale_part_slides: BTreeSet<&str> = document.parts.iter().filter(|part| part.stale).map(|part| part.slide_id.as_str()).collect();
    exported.parts.retain(|part| !part.stale);
    // The copy is a new document. The names of slides that were removed from this one stay here.
    exported.ids = Default::default();
    if let Some(record) = exported.guided_record.as_mut() { for slide in &mut record.input.slides { if stale_part_slides.contains(slide.id.as_str()) { slide.part = None; } } }
    // Full ledger notes carry the same evidence, so the guided record goes with the notes too.
    if categories.contains(&Notes) { exported.guided_record = None; }
    let described = forget_descriptions(&mut exported.deck, &document.parts);
    let (mut renamed, mut title) = (Vec::new(), None);
    if categories.contains(&Definition) {
        if let Some(report) = &document.report { (renamed, title) = crate::report_titles::forget(&mut exported.deck, report); }
        forget_definition(&mut exported);
    }
    let mut package = current_package(&exported)?;
    let record_only = categories.iter().all(|category| matches!(category, Definition | CustomXml));
    if record_only {
        ensure_native_write(&package, "clean-copy export")?;
    } else {
        ensure_unprotected(&package)?;
    }
    // A file without a title in its properties has none to take out.
    let retitled = match &title { Some(title) => crate::native_save::rename_presentation(&mut package, title)?, None => false };
    let mut sanitized = document.clone();
    sanitized.ids = Default::default();
    if categories.contains(&Notes) { sanitized.guided_record = None; }
    if categories.contains(&Definition) { forget_definition(&mut sanitized); }
    let removed_elements = remove_shapes(&mut package, &categories, document)?;
    sanitized.parts.retain(|part| !removed_elements.contains(&(part.slide_id.clone(), part.element_id.clone())));
    let stale_slides: BTreeSet<String> = sanitized.parts.iter().filter(|part| part.stale).map(|part| part.slide_id.clone()).collect();
    let stale_detached = sanitized.parts.iter().filter(|part| part.stale).count();
    sanitized.parts.retain(|part| !part.stale);
    if !stale_slides.is_empty() {
        if let Some(record) = sanitized.guided_record.as_mut() {
            for slide in &mut record.input.slides {
                if stale_slides.contains(&slide.id) { slide.part = None; }
            }
        }
    }
    let types = content_types(&package)?; let relations = relationships(&package, true)?;
    let others = crate::provenance::other_versions(&package)?;
    let records = if categories.contains(&Definition) { crate::provenance::parts_of_records(&package)? } else { BTreeSet::new() };
    let mut removed = records.clone();
    for (path, kind) in &types {
        if (categories.contains(&Comments) && comment_type(kind))
            || (categories.contains(&Notes) && ["application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml", "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"].contains(&kind.as_str()))
            || (categories.contains(&CustomXml) && (path.starts_with("customXml/") || relations.iter().any(|relation| relation.kind == format!("{}/customXml", crate::native::R) && relation.target.as_ref() == Some(path)))) {
            if record_only && (path.to_ascii_lowercase().contains("labelinfo") || kind.to_ascii_lowercase().contains("sensitivitylabel") || relations.iter().any(|relation| relation.target.as_ref() == Some(path) && relation.kind.to_ascii_lowercase().contains("classificationlabel"))) {
                return Err(Error::Unsupported(format!("{path}: clean-copy custom_xml export cannot remove classification label parts")));
            }
            removed.insert(path.clone());
        }
    }
    let mut warnings = Vec::new();
    let recorded = !document.sources.is_empty() || !document.bindings.is_empty() || !document.parts.is_empty() || document.references.is_some() || document.guided_record.is_some() || document.report.is_some();
    if categories.contains(&Definition) && (recorded || !records.is_empty()) {
        warnings.push("AISlide provenance metadata was removed: the report or the input that the slides were made from, the sources, the part definitions, the references and the names of removed slides. The slides stay editable, but update_part, update_graph and update_report cannot make anything of them anew. Speaker notes and comments stay unless they are selected.".into());
    } else if stale_detached > 0 {
        warnings.push(format!("{stale_detached} stale managed part definition(s) were detached so pre-edit spec text is not retained in the clean copy; visible slide elements are unchanged."));
    }
    if !described.is_empty() { warnings.push(format!("The descriptions that AISlide had written for these stale parts were removed, for they can have former words: {}. set_accessibility gives them new ones.", described.join(", "))); }
    if !renamed.is_empty() { warnings.push(format!("The names of these slides were titles of the report that the slides do not show. They have the title on the slide or its number now: {}.", renamed.join(", "))); }
    if retitled { warnings.push("The title in the properties of the file was one of the report that no slide shows. It is the name of the first slide now.".into()); }
    // The report still says what is taken out here. A picture that no slide shows any more is in it, and so are the notes and the former words of a stale part.
    let outdated = categories.contains(&Notes) || categories.contains(&UnusedMedia) || stale_detached > 0 || !removed_elements.is_empty();
    if outdated && sanitized.report.take().is_some() { warnings.push("The report that the slides were made from was left out, for it can have what this copy leaves out.".into()); }
    if !others.is_empty() { warnings.push("What another version of AISlide recorded in this presentation was removed, whatever the selected categories.".into()); }
    if categories.contains(&Notes) {
        let main = crate::pptx::relationship_targets(&package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
        let xml = package.text(&main)?.to_owned(); let parsed = crate::pptx::parse(&xml)?;
        if let Some(list) = crate::native::child(parsed.root_element(), crate::native::P, "notesMasterIdLst") { package.replace_part(&main, crate::native_save::apply(xml.clone(), vec![(list.range(), String::new())])?)?; }
    }
    if categories.contains(&UnusedMedia) {
        let reached = crate::package_use::shown(&package, &relations, &removed)?;
        for (path, kind) in &types { if category_of(path, kind, &relations, &reached) == Some(UnusedMedia) { removed.insert(path.clone()); } }
    }
    if categories.contains(&Comments) { remove_modern_links(&mut package, |_, _| true)?; }
    remove_parts(&mut package, &removed)?;
    // The data of the objects, comments and notes that this copy leaves out, and what the file says about the slides beside them.
    crate::former_content::settle(&mut package, true)?;
    let native = crate::native::read(&package)?;
    sanitized.deck = native.deck;
    // The record holds exactly what the clean copy keeps: an unchanged package would otherwise keep definitions that opening left out.
    let bytes = crate::provenance::attach_exact(package.save()?, &sanitized, &mut warnings)?;
    let verified = crate::package::Package::open(bytes.clone())?;
    for relation in relationships(&verified, true)? { if let Some(target) = relation.target { if !verified.part_names().contains(target.as_str()) { return Err(Error::Invalid("clean copy would contain a dangling OPC relationship".into())); } } }
    let clean: crate::document::Document = serde_json::from_value(crate::document::open_presentation(options.new_document_id.clone(), bytes.clone())?["document"].clone())?;
    let inspection = inspect_document(&clean)?;
    Ok(CleanCopy { bytes, document: clean, inspection, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Package;

    fn content_types_by_search(package: &Package) -> Result<BTreeMap<String, String>> {
        let parsed = crate::pptx::parse(package.text("[Content_Types].xml")?)?;
        if !parsed.root_element().has_tag_name((CT, "Types")) { return Err(Error::Invalid("[Content_Types].xml: OPC content types root".into())); }
        let mut overrides = BTreeSet::new();
        let mut defaults = BTreeSet::new();
        for node in parsed.root_element().children().filter(|node| node.is_element()) {
            let (key, entries) = if node.has_tag_name((CT, "Override")) {
                (node.attribute("PartName").ok_or_else(|| Error::Invalid("[Content_Types].xml: override part name missing".into()))?, &mut overrides)
            } else if node.has_tag_name((CT, "Default")) {
                (node.attribute("Extension").ok_or_else(|| Error::Invalid("[Content_Types].xml: default extension missing".into()))?, &mut defaults)
            } else { return Err(Error::Invalid("[Content_Types].xml: unknown content type declaration".into())); };
            if key.is_empty() || node.attribute("ContentType").is_none_or(str::is_empty) { return Err(Error::Invalid("[Content_Types].xml: empty content type declaration".into())); }
            if !entries.insert(key.to_ascii_lowercase()) { return Err(Error::Invalid(format!("[Content_Types].xml: duplicate content type declaration {key}"))); }
        }
        let mut result = BTreeMap::new();
        for path in package.part_names() {
            let kind = parsed.root_element().children().find(|node| node.has_tag_name((CT, "Override")) && node.attribute("PartName") == Some(format!("/{path}").as_str()))
                .or_else(|| parsed.root_element().children().find(|node| node.has_tag_name((CT, "Default")) && node.attribute("Extension") == path.rsplit('.').next())).and_then(|node| node.attribute("ContentType"));
            if let Some(kind) = kind { result.insert(path.into(), kind.into()); }
        }
        Ok(result)
    }

    fn same_as_search(declarations: &str, paths: &[&str]) -> Result<BTreeMap<String, String>> {
        let mut parts: BTreeMap<String, Vec<u8>> = paths.iter().map(|path| ((*path).to_owned(), b"<part/>".to_vec())).collect();
        parts.insert("[Content_Types].xml".into(), format!("<Types xmlns=\"{CT}\">{declarations}</Types>").into_bytes());
        let package = Package::from_parts(parts).unwrap();
        let expected = content_types_by_search(&package);
        let actual = content_types(&package);
        match (&expected, &actual) {
            (Ok(expected), Ok(actual)) => assert_eq!(expected, actual, "{declarations}"),
            (Err(expected), Err(actual)) => assert_eq!(expected.to_string(), actual.to_string(), "{declarations}"),
            _ => panic!("{declarations}: search gave {expected:?}, tables gave {actual:?}"),
        }
        actual
    }

    #[test]
    fn content_type_indexes_preserve_precedence_spelling_and_extension_rules() {
        let kinds = same_as_search("<Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/ppt/slides/slide1.xml\" ContentType=\"slide\"/>", &["ppt/slides/slide1.xml", "ppt/slides/slide2.xml"]).unwrap();
        assert_eq!(kinds.get("ppt/slides/slide1.xml").map(String::as_str), Some("slide"));
        assert_eq!(kinds.get("ppt/slides/slide2.xml").map(String::as_str), Some("application/xml"));
        let kinds = same_as_search("<Default Extension=\"XML\" ContentType=\"upper\"/><Override PartName=\"/PPT/slides/slide1.xml\" ContentType=\"upper-path\"/>", &["ppt/slides/slide1.xml"]).unwrap();
        assert!(kinds.is_empty());
        let kinds = same_as_search("<Default Extension=\"EncryptionInfo\" ContentType=\"whole-path\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>", &["EncryptionInfo", "ppt/EncryptionInfo", "ppt/dir.d/EncryptionInfo", "ppt/EncryptionInfo.xml"]).unwrap();
        assert_eq!(kinds.get("EncryptionInfo").map(String::as_str), Some("whole-path"));
        assert!(!kinds.contains_key("ppt/EncryptionInfo"));
        assert!(!kinds.contains_key("ppt/dir.d/EncryptionInfo"));
    }

    #[test]
    fn invalid_content_type_declarations_keep_their_errors() {
        for (declarations, message) in [
            ("<Default Extension=\"xml\" ContentType=\"a\"/><Default Extension=\"XML\" ContentType=\"b\"/>", "duplicate content type declaration XML"),
            ("<Override PartName=\"/a.xml\" ContentType=\"a\"/><Override PartName=\"/A.XML\" ContentType=\"b\"/>", "duplicate content type declaration /A.XML"),
            ("<Override PartName=\"/a.xml\" ContentType=\"\"/>", "empty content type declaration"),
            ("<Override PartName=\"/a.xml\"/>", "empty content type declaration"),
            ("<Default Extension=\"\" ContentType=\"a\"/>", "empty content type declaration"),
            ("<Default ContentType=\"a\"/>", "default extension missing"),
            ("<Override ContentType=\"a\"/>", "override part name missing"),
            ("<Unknown Extension=\"xml\" ContentType=\"a\"/>", "unknown content type declaration"),
        ] {
            assert!(same_as_search(declarations, &["a.xml"]).unwrap_err().to_string().contains(message));
        }
        same_as_search("<Default Extension=\"xml\" ContentType=\"a\"/><Override PartName=\"xml\" ContentType=\"b\"/>", &["xml", "a.xml"]).unwrap();
    }

    #[test]
    fn content_type_indexes_match_reference_on_generated_packages() {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |bound: usize| { state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); ((state >> 33) as usize) % bound };
        let extensions = ["xml", "XML", "rels", "png", "Png", "bin", "x.y", "EncryptionInfo", "noextension"];
        let names = ["ppt/slides/slide1.xml", "ppt/slides/slide2.XML", "ppt/media/image1.png", "ppt/media/image2.PNG", "docProps/core.xml", "x/y.z.rels", "EncryptionInfo", "ppt/Encrypted.bin", "noextension", "dir.d/noextension"];
        for _ in 0..600 {
            let mut declarations = String::new();
            for _ in 0..next(10) {
                if next(2) == 0 {
                    let name = names[next(names.len())];
                    let name = if next(5) == 0 { name.to_ascii_uppercase() } else { name.to_owned() };
                    declarations.push_str(&format!("<Override PartName=\"/{name}\" ContentType=\"type-{}\"/>", next(100)));
                } else {
                    declarations.push_str(&format!("<Default Extension=\"{}\" ContentType=\"type-{}\"/>", extensions[next(extensions.len())], next(100)));
                }
            }
            let _ = same_as_search(&declarations, &names);
        }
    }
}