//! What a presentation file says about its slides beside the slides: the small picture of the first one, the list of their titles, and who has commented on them.
//!
//! PowerPoint writes these when it saves. The presentation names them, so they do not leave the file with the objects of an edit (`package_use`), and would go
//! on showing somebody who gets the file what the slides showed before.

use crate::{native::{child, A, P}, native_save::apply, package::Package, pptx::{parse, relationship_targets, slide_paths}, report_titles::bare, Result};
use crate::package_use::{kind, relationships, remove_left_behind, remove_relationships, remove_unused_hyperlinks, Relationship};
use std::collections::{BTreeMap, BTreeSet};

const PICTURE: &[&str] = &["thumbnail"];
/// The part with the list of titles. The strict variant of the standard writes the kind in the second way.
const PROPERTIES: &[&str] = &["extended-properties", "extendedProperties"];
/// The namespace of the vectors in the properties.
const VALUES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";
/// The authors of the comments of both kinds.
const AUTHORS: &[&str] = &["commentAuthors", "authors"];

/// The numbers of relationships, by the part that they are in.
type Links = BTreeMap<String, BTreeSet<String>>;

fn add(links: &mut Links, relation: &Relationship) { links.entry(relation.part.clone()).or_default().insert(relation.id.clone()); }

fn of_kind<'a>(relations: &'a [Relationship], kinds: &'a [&'a str]) -> impl Iterator<Item = &'a Relationship> + 'a { relations.iter().filter(move |relation| kinds.contains(&kind(relation))) }

/// The last step of an edited save and of every clean copy (`clean`): takes out what the edits took out of use, and makes the rest fit the slides as they are now.
/// A package without an edit stays as it is, unless it is a clean copy.
pub(crate) fn settle(package: &mut Package, clean: bool) -> Result<()> {
    remove_unused_hyperlinks(package)?;
    if clean || !package.changed_parts().is_empty() {
        let (opened, relations) = (package.opened(), relationships(package, false)?);
        let mut gone = Links::new();
        if of_kind(&relations, PICTURE).next().is_some() && (clean || first_slide_changed(&opened, package, &relations)) {
            for relation in of_kind(&relations, PICTURE) { add(&mut gone, relation); }
        }
        fit_titles(package, &opened, &relations, &mut gone)?;
        fit_authors(package, &relations, &mut gone)?;
        remove_relationships(package, gone)?;
    }
    remove_left_behind(package)
}

/// Which of these a file has: `thumbnail`, `slide_titles`, `comment_authors`.
pub(crate) fn details(package: &Package, relations: &[Relationship]) -> Vec<String> {
    let listed = |relation: &Relationship| relation.target.as_deref().and_then(|path| package.text(path).ok()).and_then(|xml| parse(xml).ok()).is_some_and(|parsed| !title_lists(&parsed).is_empty());
    let there = [("thumbnail", of_kind(relations, PICTURE).next().is_some()), ("slide_titles", of_kind(relations, PROPERTIES).any(listed)), ("comment_authors", of_kind(relations, AUTHORS).next().is_some())];
    there.into_iter().filter(|(_, there)| *there).map(|(name, _)| name.to_owned()).collect()
}

/// Parts by their name, each with its content and with the parts that it shows.
type Shown<'a> = BTreeMap<String, (Option<&'a [u8]>, BTreeSet<(String, String)>)>;

/// The first slide with all that it shows: its pictures and charts, its layout, the master and the theme. The presentation stands there with the size of its pages.
fn first_slide<'a>(package: &'a Package, relations: &[Relationship]) -> Option<Shown<'a>> {
    // Notes, comments and the slides that a link leads to are not on the slide.
    const BESIDE: [&str; 3] = ["notesSlide", "comments", "slide"];
    let first = slide_paths(package).ok()?.into_iter().next()?;
    let main = relationship_targets(package, "", "officeDocument").ok()?.into_values().next()?;
    let presentation = package.text(&main).ok()?;
    let page = child(parse(presentation).ok()?.root_element(), P, "sldSz").map(|size| &presentation.as_bytes()[size.range()]);
    let (mut shown, mut queue) = (Shown::from([(main, (page, BTreeSet::new()))]), vec![first.clone()]);
    while let Some(path) = queue.pop() {
        if shown.contains_key(&path) { continue; }
        // A master names all its layouts, of which the slide shows its own.
        let targets: BTreeSet<_> = relations.iter().filter(|relation| relation.source == path && !BESIDE.contains(&kind(relation)) && (path == first || kind(relation) != "slideLayout"))
            .filter_map(|relation| Some((relation.id.clone(), relation.target.clone()?))).collect();
        queue.extend(targets.iter().map(|(_, target)| target.clone()));
        let content = package.part(&path).ok();
        shown.insert(path, (content, targets));
    }
    Some(shown)
}

fn first_slide_changed(opened: &Package, package: &Package, relations: &[Relationship]) -> bool {
    let before = relationships(opened, false).ok().and_then(|relations| first_slide(opened, &relations));
    before.is_none() || before != first_slide(package, relations)
}

/// The two lists of the properties that belong together: the headings with the number of their entries, and the entries.
fn title_lists<'a, 'input>(properties: &'a roxmltree::Document<'input>) -> Vec<roxmltree::Node<'a, 'input>> {
    properties.root_element().children().filter(|node| ["HeadingPairs", "TitlesOfParts"].contains(&node.tag_name().name())).collect()
}

/// The titles of the slides as PowerPoint lists them: what stands in the title of a slide, in one line.
fn titles(package: &Package) -> Vec<Option<String>> {
    let title = |path: &String| {
        let parsed = parse(package.text(path).ok()?).ok()?;
        let placeholder = parsed.descendants().find(|node| node.has_tag_name((P, "ph")) && matches!(node.attribute("type"), Some("title" | "ctrTitle")))?;
        let body = child(placeholder.ancestors().find(|node| node.has_tag_name((P, "sp")))?, P, "txBody")?;
        let text: String = body.descendants().filter_map(|node| if node.has_tag_name((A, "t")) { node.text() } else { (node.has_tag_name((A, "p")) || node.has_tag_name((A, "br"))).then_some(" ") }).collect();
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(line).filter(|line| !line.is_empty())
    };
    slide_paths(package).unwrap_or_default().iter().map(title).collect()
}

/// The heading of the slide titles, which is in the language of the program. It is found by its entries: as many as there were slides, with titles of these. The list
/// can be older than the slides, so one of the titles is enough. `None` if the lists do not have this form.
fn slide_heading(lists: &[roxmltree::Node<'_, '_>], before: &[Option<String>]) -> Option<String> {
    let values = |list: &str, names: &[&str]| {
        let list = lists.iter().find(|node| node.tag_name().name() == list)?;
        Some(list.descendants().filter(|node| names.contains(&node.tag_name().name())).map(|node| node.text().unwrap_or("").to_owned()).collect::<Vec<_>>())
    };
    let (headings, entries) = (values("HeadingPairs", &["lpstr", "i4"])?, values("TitlesOfParts", &["lpstr"])?);
    let (mut start, mut best) = (0usize, None::<(usize, String)>);
    for pair in headings.chunks(2) {
        let [heading, count] = pair else { return None };
        let count = count.trim().parse::<usize>().ok()?;
        let group = entries.get(start..start.checked_add(count)?)?;
        start += count;
        let found = group.iter().zip(before).filter(|(entry, title)| title.as_deref().is_some_and(|title| bare(title) == bare(entry))).count();
        // The slides come after the fonts and the themes, one of which can have the same name.
        if count == before.len() && found > 0 && best.as_ref().is_none_or(|(most, _)| found >= *most) { best = Some((found, heading.clone())); }
    }
    best.filter(|_| lists.len() == 2 && start == entries.len()).map(|(_, heading)| heading)
}

/// One of the two lists with nothing but the slides in it. A slide without a title has its number.
fn slide_list(list: roxmltree::Node<'_, '_>, heading: &str, titles: &[Option<String>]) -> String {
    let (name, properties) = (list.tag_name().name(), list.tag_name().namespace().unwrap_or(""));
    let types = list.first_element_child().and_then(|vector| vector.tag_name().namespace()).unwrap_or(VALUES);
    let text = |value: &str| format!("<vt:lpstr>{}</vt:lpstr>", quick_xml::escape::escape(value));
    let (size, base, content) = if name == "HeadingPairs" {
        (2, "variant", format!("<vt:variant>{}</vt:variant><vt:variant><vt:i4>{}</vt:i4></vt:variant>", text(heading), titles.len()))
    } else {
        (titles.len(), "lpstr", titles.iter().enumerate().map(|(index, title)| text(title.as_deref().unwrap_or(&format!("Slide {}", index + 1)))).collect::<String>())
    };
    format!("<{name} xmlns=\"{properties}\" xmlns:vt=\"{types}\"><vt:vector size=\"{size}\" baseType=\"{base}\">{content}</vt:vector></{name}>")
}

/// Writes the list of titles anew from the slides. The fonts, themes and other names in it, which may be former ones too, are left out: PowerPoint lists them again
/// when it saves. A list of another form goes, and so do the list of the addresses that links lead to and a part that cannot be read. All of them are optional.
fn fit_titles(package: &mut Package, opened: &Package, relations: &[Relationship], gone: &mut Links) -> Result<()> {
    for relation in of_kind(relations, PROPERTIES) {
        let Some((path, xml)) = relation.target.as_deref().and_then(|path| Some((path, package.text(path).ok()?.to_owned()))) else { add(gone, relation); continue };
        let Ok(parsed) = parse(&xml) else { add(gone, relation); continue };
        let lists = title_lists(&parsed);
        let (heading, titles) = (slide_heading(&lists, &titles(opened)), titles(package));
        let addresses = parsed.root_element().children().filter(|node| node.tag_name().name() == "HLinks").map(|node| (node.range(), String::new()));
        let edits: Vec<_> = lists.iter().map(|list| (list.range(), heading.as_deref().map(|heading| slide_list(*list, heading, &titles)).unwrap_or_default())).chain(addresses).collect();
        if !edits.is_empty() { package.replace_part(path, apply(xml, edits)?)?; }
    }
    Ok(())
}

/// Takes out the authors that no comment names, and the whole part where none is left. A list of comments without a comment goes too: it is read with its authors.
fn fit_authors(package: &mut Package, relations: &[Relationship], gone: &mut Links) -> Result<()> {
    let slides = slide_paths(package)?;
    let (mut named, mut empty) = (BTreeSet::<String>::new(), Vec::new());
    for relation in of_kind(relations, &["comments"]).filter(|relation| slides.contains(&relation.source)) {
        // Who is named in comments that cannot be read is not known.
        let Some(comments) = relation.target.as_deref().and_then(|path| package.text(path).ok()).and_then(|xml| parse(xml).ok()) else { return Ok(()) };
        if !comments.root_element().children().any(|node| node.is_element()) { empty.push(relation); }
        // Modern comments name authors by a GUID, also those that a task is given to.
        named.extend(comments.descendants().flat_map(|node| node.attributes()).filter(|attribute| attribute.name() == "authorId" || attribute.value().starts_with('{')).flat_map(|attribute| attribute.value().split_whitespace()).map(str::to_ascii_uppercase));
    }
    if !empty.is_empty() { crate::review::remove_modern_links(package, |slide, id| empty.iter().any(|relation| relation.source == slide && relation.id == id))?; }
    for relation in empty { add(gone, relation); }
    for relation in of_kind(relations, AUTHORS) {
        let Some((path, xml)) = relation.target.as_deref().and_then(|path| Some((path, package.text(path).ok()?.to_owned()))) else { continue };
        let Ok(parsed) = parse(&xml) else { continue };
        let authors: Vec<_> = parsed.root_element().children().filter_map(|node| Some((node.range(), node.attribute("id")?.to_ascii_uppercase()))).collect();
        let edits: Vec<_> = authors.iter().filter(|(_, id)| !named.contains(id)).map(|(range, _)| (range.clone(), String::new())).collect();
        if edits.len() == authors.len() { add(gone, relation); } else if !edits.is_empty() { package.replace_part(path, apply(xml, edits)?)?; }
    }
    Ok(())
}
