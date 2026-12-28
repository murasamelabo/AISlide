//! Which parts of a presentation file are used, and what leaves the file when an edit takes an object out of it.
//!
//! A chart, a workbook, a picture or a comment is a part of its own. The slide names it by the number of a relationship. When the name goes, the relationship and
//! the part have to go too: their numbers and words would otherwise stay in the file that somebody passes on, where nothing shows them.

use crate::{native::{relations_path, P, R, REL}, native_save::apply, package::Package, pptx::{parse, relationship_type, resolve}, Error, Result};
use std::collections::{BTreeMap, BTreeSet};

/// The namespace of relationship names in files that follow the strict variant of the standard.
const R_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";
const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

/// `target` is the part that the relationship leads to. External targets have none, and neither has one that cannot be read as the name of a part.
#[derive(Clone)]
pub(crate) struct Relationship { pub(crate) source: String, pub(crate) part: String, pub(crate) id: String, pub(crate) kind: String, pub(crate) target: Option<String>, pub(crate) external: bool }

/// The relationships of a package. With `strict`, a target that cannot be read as the name of a part is an error.
pub(crate) fn relationships(package: &Package, strict: bool) -> Result<Vec<Relationship>> {
    relationships_in(package.part_names(), |name| package.part(name).ok(), strict)
}

fn relationships_in<'a>(names: impl IntoIterator<Item = &'a str>, part: impl Fn(&str) -> Option<&'a [u8]>, strict: bool) -> Result<Vec<Relationship>> {
    let mut result = Vec::new();
    for path in names.into_iter().filter(|path| path.ends_with(".rels")) {
        let source = if path == "_rels/.rels" { String::new() }
            else if let Some((folder, name)) = path.rsplit_once("/_rels/") { format!("{folder}/{}", name.trim_end_matches(".rels")) }
            else if let Some(name) = path.strip_prefix("_rels/") { name.trim_end_matches(".rels").into() }
            else { return Err(Error::Unsupported("nonstandard OPC relationship path".into())); };
        let parsed = parse(part(path).and_then(|bytes| std::str::from_utf8(bytes).ok()).ok_or_else(|| Error::Unsupported("non-UTF-8 XML part".into()))?)?;
        if !parsed.root_element().has_tag_name((REL, "Relationships")) { return Err(Error::Invalid("OPC relationships root".into())); }
        let mut ids = BTreeSet::new();
        for node in parsed.root_element().children().filter(|node| node.has_tag_name((REL, "Relationship"))) {
            let id = node.attribute("Id").ok_or_else(|| Error::Invalid("OPC relationship ID missing".into()))?;
            if !ids.insert(id) { return Err(Error::Invalid("duplicate OPC relationship ID".into())); }
            let raw = node.attribute("Target").ok_or_else(|| Error::Invalid("OPC relationship target missing".into()))?;
            let external = match node.attribute("TargetMode") {
                Some("External") => true,
                Some("Internal") | None => false,
                _ => return Err(Error::Unsupported("OPC relationship mode".into())),
            };
            let target = if external { None } else if strict { Some(resolve(&source, raw)?) } else { resolve(&source, raw).ok() };
            result.push(Relationship { source: source.clone(), part: path.into(), id: id.into(), kind: node.attribute("Type").unwrap_or("").into(), target, external });
        }
    }
    Ok(result)
}

/// The last word of the kind of a relationship, such as `chart`. It is the same in all variants of the standard.
pub(crate) fn kind(relation: &Relationship) -> &str { relation.kind.rsplit('/').next().unwrap_or("") }

/// The relationships that the XML of their owner names.
fn named(owner: roxmltree::Node<'_, '_>) -> BTreeSet<String> {
    owner.descendants().flat_map(|node| node.attributes()).filter(|attribute| matches!(attribute.namespace(), Some(R | R_STRICT))).map(|attribute| attribute.value().to_owned()).collect()
}

/// The relationships of a part that its XML names, and those that belong to an object that it names: the drawing of a diagram is named in the data of the diagram,
/// and the drawing that has the picture of an embedded object is found by the number of a shape. `None` if the part is no XML that can be read.
fn used<'a>(xml: &[u8], relations: &[&Relationship], part: impl Fn(&str) -> Option<&'a [u8]>) -> Option<BTreeSet<String>> {
    let parsed = parse(std::str::from_utf8(xml).ok()?).ok()?;
    let mut ids = named(parsed.root_element());
    let vml = parsed.descendants().any(|node| ["oleObj", "control"].contains(&node.tag_name().name()) && node.attribute("spid").is_some());
    let mut drawings = BTreeSet::new();
    for data in relations.iter().filter(|relation| kind(relation) == "diagramData" && ids.contains(&relation.id)).filter_map(|relation| relation.target.as_deref()) {
        let Some(data) = part(data).and_then(|bytes| std::str::from_utf8(bytes).ok()).and_then(|xml| parse(xml).ok()) else { continue };
        drawings.extend(data.descendants().filter(|node| node.tag_name().name() == "dataModelExt").filter_map(|node| node.attribute("relId")).map(str::to_owned));
    }
    ids.extend(drawings);
    if vml { ids.extend(relations.iter().filter(|relation| kind(relation) == "vmlDrawing").map(|relation| relation.id.clone())); }
    Some(ids)
}

/// The parts that the relationships lead to from the start of the package, in lower case: the names of parts do not differ by case.
fn reachable<'a>(relations: impl IntoIterator<Item = &'a Relationship>, removed: &BTreeSet<String>) -> BTreeSet<String> {
    let mut targets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for relation in relations {
        if let Some(target) = relation.target.as_ref().filter(|target| !removed.contains(*target)) { targets.entry(relation.source.to_ascii_lowercase()).or_default().push(target.to_ascii_lowercase()); }
    }
    let mut visited = BTreeSet::from([String::new()]); let mut queue = vec![String::new()];
    while let Some(source) = queue.pop() {
        for target in targets.remove(&source).unwrap_or_default() { if visited.insert(target.clone()) { queue.push(target); } }
    }
    visited
}

/// The relationships to a chart, a picture or the like that a slide, layout, master or notes page has but does not name, by their owner and number. They show nothing.
fn unnamed(package: &Package, relations: &[Relationship]) -> Result<BTreeSet<(String, String)>> {
    const NAMED: [&str; 14] = ["chart", "chartEx", "image", "hdphoto", "video", "audio", "media", "oleObject", "package", "diagramData", "diagramLayout", "diagramQuickStyle", "diagramColors", "diagramDrawing"];
    let mut owners: BTreeMap<&str, Vec<&Relationship>> = BTreeMap::new();
    for relation in relations.iter().filter(|relation| relation.target.is_some() && NAMED.contains(&kind(relation))) { owners.entry(&relation.source).or_default().push(relation); }
    let mut result = BTreeSet::new();
    for (source, relations) in owners {
        let Ok(xml) = package.text(source) else { continue };
        // What cannot be read here, such as a chart with very many values, may name all that it has.
        let Ok(parsed) = parse(xml) else { continue };
        if parsed.root_element().tag_name().namespace() != Some(P) { continue; }
        let Some(ids) = used(xml.as_bytes(), &relations, |name| package.part(name).ok()) else { continue };
        // Not every version of PowerPoint wrote in the data of a diagram which drawing it has.
        let diagram = relations.iter().any(|relation| kind(relation) == "diagramData" && ids.contains(&relation.id));
        result.extend(relations.into_iter().filter(|relation| !ids.contains(&relation.id) && !(diagram && kind(relation) == "diagramDrawing")).map(|relation| (source.to_owned(), relation.id.clone())));
    }
    Ok(result)
}

/// The parts that the presentation shows or uses, in lower case. What only an unnamed relationship leads to is not among them: AISlide left such ones behind
/// before it removed them with the object.
pub(crate) fn shown(package: &Package, relations: &[Relationship], removed: &BTreeSet<String>) -> Result<BTreeSet<String>> {
    let unnamed = unnamed(package, relations)?;
    Ok(reachable(relations.iter().filter(|relation| !unnamed.contains(&(relation.source.clone(), relation.id.clone()))), removed))
}

/// Takes the relationships `ids` out of the relationship parts that they are in.
pub(crate) fn remove_relationships(package: &mut Package, ids: BTreeMap<String, BTreeSet<String>>) -> Result<()> {
    for (path, ids) in ids {
        let xml = package.text(&path)?.to_owned(); let parsed = parse(&xml)?;
        let edits = parsed.root_element().children().filter(|node| node.has_tag_name((REL, "Relationship")) && node.attribute("Id").is_some_and(|id| ids.contains(id))).map(|node| (node.range(), String::new())).collect();
        package.replace_part(&path, apply(xml, edits)?)?;
    }
    Ok(())
}

/// Removes parts with their own relationships, the relationships that lead to them and what the package says about their types.
pub(crate) fn remove_parts(package: &mut Package, removed: &BTreeSet<String>) -> Result<()> {
    if removed.is_empty() { return Ok(()); }
    let mut all = removed.clone();
    for part in removed { let rels = relations_path(part); if package.part_names().contains(rels.as_str()) { all.insert(rels); } }
    let mut updates: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for relation in relationships(package, false)? {
        if !all.contains(&relation.part) && relation.target.as_ref().is_some_and(|target| all.contains(target)) { updates.entry(relation.part).or_default().insert(relation.id); }
    }
    remove_relationships(package, updates)?;
    let xml = package.text("[Content_Types].xml")?.to_owned(); let parsed = parse(&xml)?;
    let edits = parsed.root_element().children().filter(|node| node.has_tag_name((CT, "Override")) && node.attribute("PartName").is_some_and(|path| all.contains(path.trim_start_matches('/')))).map(|node| (node.range(), String::new())).collect();
    package.replace_part("[Content_Types].xml", apply(xml, edits)?)?;
    for path in all { if package.part_names().contains(path.as_str()) { package.remove_part(&path)?; } }
    Ok(())
}

pub(crate) fn remove_unused_hyperlinks(package: &mut Package) -> Result<()> {
    let mut candidates: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for relation in relationships(package, false)? {
        if !relation.source.is_empty() && relation.external && relation.kind == relationship_type("hyperlink") {
            candidates.entry((relation.source, relation.part)).or_default().insert(relation.id);
        }
    }
    let mut unused = BTreeMap::new();
    for ((source, path), mut ids) in candidates {
        if !package.part_names().contains(source.as_str()) { continue; }
        let names = named(parse(package.text(&source)?)?.root_element());
        ids.retain(|id| !names.contains(id));
        if !ids.is_empty() { unused.insert(path, ids); }
    }
    remove_relationships(package, unused)
}

/// Removes what the edits of this package took out of use: the relationships that their owner named in the package as it was opened and names no longer, and then
/// every part that was in use then and is not now. The same goes for what the edits themselves brought and nothing shows, such as the chart of a copied slide that
/// got other numbers at once. What was not in use before stays, as an edit of something else must not change it.
pub(crate) fn remove_left_behind(package: &mut Package) -> Result<()> {
    let changed = package.changed_parts();
    if changed.is_empty() { return Ok(()); }
    let opened = package.parts();
    let before_part = |name: &str| opened.get(name).map(Vec::as_slice);
    let before = relationships_in(opened.keys().map(String::as_str), before_part, false)?;
    let now = relationships(package, false)?;
    let known: BTreeSet<(&str, &str, Option<&str>)> = before.iter().map(|relation| (relation.source.as_str(), relation.id.as_str(), relation.target.as_deref())).collect();
    let (kept, added): (Vec<Relationship>, Vec<Relationship>) = now.iter().cloned().partition(|relation| known.contains(&(&relation.source, &relation.id, relation.target.as_deref())));
    let mut dropped = unnamed(package, &added)?;
    for owner in changed.iter().filter(|name| !name.ends_with(".rels")) {
        let (Some(old), Ok(new)) = (before_part(owner), package.part(owner)) else { continue };
        let of = |relations: &'_ [Relationship]| relations.iter().filter(|relation| &relation.source == owner).cloned().collect::<Vec<_>>();
        let (old_relations, new_relations) = (of(&before), of(&now));
        let Some(was) = used(old, &old_relations.iter().collect::<Vec<_>>(), before_part) else { continue };
        let Some(is) = used(new, &new_relations.iter().collect::<Vec<_>>(), |name| package.part(name).ok()) else { continue };
        dropped.extend(kept.iter().filter(|relation| &relation.source == owner && was.contains(&relation.id) && !is.contains(&relation.id)).map(|relation| (owner.clone(), relation.id.clone())));
    }
    let is_dropped = |relation: &Relationship| dropped.contains(&(relation.source.clone(), relation.id.clone()));
    let left = reachable(now.iter().filter(|relation| !is_dropped(relation)), &BTreeSet::new());
    let before = reachable(&before, &BTreeSet::new());
    let gone = package.part_names().into_iter().filter(|name| {
        let lower = name.to_ascii_lowercase();
        !left.contains(&lower) && *name != "[Content_Types].xml" && !name.ends_with(".rels") && (before.contains(&lower) || !opened.contains_key(*name))
    }).map(str::to_owned).collect();
    let mut ids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for relation in now.iter().filter(|relation| is_dropped(relation)) { ids.entry(relation.part.clone()).or_default().insert(relation.id.clone()); }
    remove_relationships(package, ids)?;
    remove_parts(package, &gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rels(entries: &[(&str, &str, &str)]) -> Vec<u8> {
        let entries: String = entries.iter().map(|(id, kind, target)| format!("<Relationship Id=\"{id}\" Type=\"{R}/{kind}\" Target=\"{target}\"/>")).collect();
        format!("<Relationships xmlns=\"{REL}\">{entries}</Relationships>").into_bytes()
    }

    fn slide(inner: &str) -> Vec<u8> { format!("<p:sld xmlns:p=\"{P}\" xmlns:r=\"{R}\" xmlns:dgm=\"urn:dgm\">{inner}</p:sld>").into_bytes() }

    fn diagram(number: usize) -> String { format!("<dgm:relIds r:dm=\"d{number}\" r:lo=\"l{number}\"/>") }

    fn data(drawing: &str) -> Vec<u8> { format!("<dgm:dataModel xmlns:dgm=\"urn:dgm\" xmlns:dsp=\"urn:dsp\"><dsp:dataModelExt relId=\"{drawing}\"/></dgm:dataModel>").into_bytes() }

    /// A slide with two diagrams and an embedded table, whose picture is in a drawing that the slide does not name.
    fn package() -> Package {
        let mut parts = BTreeMap::from([
            ("[Content_Types].xml".to_owned(), format!("<Types xmlns=\"{CT}\"><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/ppt/diagrams/drawing1.xml\" ContentType=\"application/drawing+xml\"/></Types>").into_bytes()),
            ("_rels/.rels".to_owned(), rels(&[("s", "slide", "ppt/slides/slide1.xml")])),
            ("ppt/slides/slide1.xml".to_owned(), slide(&format!("{}{}<p:oleObj spid=\"_x0000_s1026\" r:id=\"o\"/>", diagram(1), diagram(2)))),
            ("ppt/slides/_rels/slide1.xml.rels".to_owned(), rels(&[
                ("d1", "diagramData", "../diagrams/data1.xml"), ("l1", "diagramLayout", "../diagrams/layout.xml"), ("w1", "diagramDrawing", "../diagrams/drawing1.xml"),
                ("d2", "diagramData", "../diagrams/data2.xml"), ("l2", "diagramLayout", "../diagrams/layout.xml"), ("w2", "diagramDrawing", "../diagrams/drawing2.xml"),
                ("o", "oleObject", "../embeddings/table.bin"), ("v", "vmlDrawing", "../drawings/vml.xml"), ("t", "tags", "../Tags/Tag1.xml"),
            ])),
            ("ppt/drawings/_rels/vml.xml.rels".to_owned(), rels(&[("i", "image", "../media/table.emf")])),
            ("ppt/diagrams/data1.xml".to_owned(), data("w1")), ("ppt/diagrams/data2.xml".to_owned(), data("w2")),
            ("ppt/unused.xml".to_owned(), b"<x/>".to_vec()),
        ]);
        for name in ["ppt/diagrams/layout.xml", "ppt/diagrams/drawing1.xml", "ppt/diagrams/drawing2.xml", "ppt/drawings/vml.xml", "ppt/tags/tag1.xml"] { parts.insert(name.into(), b"<x/>".to_vec()); }
        for name in ["ppt/embeddings/table.bin", "ppt/media/table.emf"] { parts.insert(name.into(), b"bytes".to_vec()); }
        Package::from_parts(parts).unwrap()
    }

    fn left(inner: &str) -> (Package, Vec<String>) {
        let mut package = package();
        let all: BTreeSet<String> = package.part_names().into_iter().map(str::to_owned).collect();
        package.replace_part("ppt/slides/slide1.xml", slide(inner)).unwrap();
        remove_left_behind(&mut package).unwrap();
        let now: BTreeSet<String> = package.part_names().into_iter().map(str::to_owned).collect();
        (package, all.difference(&now).cloned().collect())
    }

    #[test]
    fn a_diagram_takes_its_drawing_along_and_an_embedded_object_its_picture() {
        let object = "<p:oleObj spid=\"_x0000_s1026\" r:id=\"o\"/>";
        let (package, gone) = left(&format!("{}{object}", diagram(2)));
        assert_eq!(gone, ["ppt/diagrams/data1.xml", "ppt/diagrams/drawing1.xml"], "the layout is that of the other diagram too");
        assert!(!package.text("[Content_Types].xml").unwrap().contains("drawing1"));
        let (_, gone) = left(&format!("{}{}<p:spTgt spid=\"5\"/>", diagram(1), diagram(2)));
        assert_eq!(gone, ["ppt/drawings/_rels/vml.xml.rels", "ppt/drawings/vml.xml", "ppt/embeddings/table.bin", "ppt/media/table.emf"]);
        let (package, gone) = left("");
        assert_eq!(gone.len(), 9, "{gone:?}");
        assert!(package.part("ppt/tags/tag1.xml").is_ok(), "its name is written otherwise in the relationship");
        assert!(package.part("ppt/unused.xml").is_ok(), "nothing used it before either");
        let (_, gone) = left(&format!("{}{}{object}<p:new/>", diagram(1), diagram(2)));
        assert!(gone.is_empty());
    }

    #[test]
    fn only_what_nothing_shows_counts_as_unused() {
        let mut package = package();
        let unused = |package: &Package| {
            let shown = shown(package, &relationships(package, true).unwrap(), &BTreeSet::new()).unwrap();
            package.part_names().into_iter().filter(|name| !name.ends_with(".rels") && !name.starts_with('[') && !shown.contains(&name.to_ascii_lowercase())).map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(unused(&package), ["ppt/unused.xml"]);
        // The first diagram does not say which drawing it has.
        package.replace_part("ppt/diagrams/data1.xml", b"<x/>".to_vec()).unwrap();
        assert_eq!(unused(&package), ["ppt/unused.xml"]);
        package.replace_part("ppt/slides/slide1.xml", slide("")).unwrap();
        assert_eq!(unused(&package), ["ppt/diagrams/data1.xml", "ppt/diagrams/data2.xml", "ppt/diagrams/drawing1.xml", "ppt/diagrams/drawing2.xml", "ppt/diagrams/layout.xml", "ppt/embeddings/table.bin", "ppt/unused.xml"]);
    }
}
