//! The pictures of a report that a document keeps. The slides made from it hold them already, so the report names each by the SHA-256 of its
//! bytes, as the metadata of a saved presentation does (see `provenance`). A picture that no slide shows is in the report itself.
use crate::{document::Document, limits::CapacityLimits, model::{element_list, Deck, Element}, preflight::serialized_bytes, provenance::{unresolved_media, visit_images, MEDIA_REFERENCE}, report::{ReportInput, Section}, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{borrow::Cow, cell::RefCell, collections::{BTreeMap, BTreeSet}};

/// The room that a document keeps for what sealing and the next small edits add, before its report may hold a picture that no slide shows.
pub(crate) const RESERVE: usize = 64 * 1024;

fn pictures(deck: &Deck) -> BTreeSet<&str> {
    deck.slides.iter().flat_map(|slide| element_list(&slide.elements)).filter_map(|element| match element { Element::Picture { base64, .. } => Some(base64.as_str()), _ => None }).collect()
}

fn sha256(base64: &str) -> Option<String> { STANDARD.decode(base64).ok().map(|bytes| format!("{:x}", Sha256::digest(bytes))) }

/// The name of a picture, as `by_name` puts it into a report.
pub(crate) fn name_of(base64: &str) -> Option<String> { sha256(base64).map(|hash| format!("{MEDIA_REFERENCE}{hash}")) }

/// The pictures that a serialized report holds, and the hashes of those that it only names.
fn told(report: &mut Value) -> [BTreeSet<String>; 2] {
    let [mut held, mut named] = [BTreeSet::new(), BTreeSet::new()];
    visit_images(report, &mut |image| if let Some(base64) = image.get("base64").and_then(Value::as_str) {
        match base64.strip_prefix(MEDIA_REFERENCE) { Some(hash) => named.insert(hash.to_owned()), None => held.insert(base64.to_owned()) };
    });
    [held, named]
}

/// The report with the name of each picture that it holds and for which `which` answers yes.
fn naming<'a>(report: &'a ReportInput, which: impl Fn(&str) -> bool) -> Result<Cow<'a, ReportInput>> {
    let (mut value, mut named) = (serde_json::to_value(report)?, false);
    visit_images(&mut value, &mut |image| {
        let base64 = image.get("base64").and_then(Value::as_str).filter(|base64| !base64.starts_with(MEDIA_REFERENCE) && which(base64));
        if let Some(name) = base64.and_then(name_of) { image.insert("base64".into(), name.into()); named = true; }
    });
    Ok(if named { Cow::Owned(serde_json::from_value(value)?) } else { Cow::Borrowed(report) })
}

/// Names the largest pictures that a serialized report holds until it is `over` bytes shorter, and answers how many it has named.
pub(crate) fn name_largest(report: &mut Value, mut over: usize) -> usize {
    let mut places: BTreeMap<String, usize> = BTreeMap::new();
    visit_images(report, &mut |image| if let Some(base64) = image.get("base64").and_then(Value::as_str).filter(|base64| !base64.starts_with(MEDIA_REFERENCE)) { *places.entry(base64.to_owned()).or_default() += 1; });
    let mut largest: Vec<_> = places.into_iter().collect();
    largest.sort_by_key(|(base64, _)| std::cmp::Reverse(base64.len()));
    let mut names = BTreeMap::new();
    for (base64, count) in largest {
        if over == 0 { break; }
        let Some(name) = name_of(&base64) else { continue; };
        over = over.saturating_sub(count * base64.len().saturating_sub(name.len()));
        names.insert(base64, name);
    }
    visit_images(report, &mut |image| {
        let name = image.get("base64").and_then(Value::as_str).and_then(|base64| names.get(base64)).cloned();
        if let Some(name) = name { image.insert("base64".into(), name.into()); }
    });
    names.len()
}

/// The sections that name a picture which neither a slide of `deck` shows nor the report holds.
pub(crate) fn missing(report: &ReportInput, deck: &Deck) -> Result<Vec<Section>> {
    let [held, named] = told(&mut serde_json::to_value(report)?);
    if named.is_empty() { return Ok(Vec::new()); }
    let known: BTreeSet<String> = pictures(deck).into_iter().chain(held.iter().map(String::as_str)).filter_map(sha256).collect();
    let mut sections = Vec::new();
    for section in &report.sections {
        let [_, named] = told(&mut serde_json::to_value(section)?);
        if !named.is_subset(&known) { sections.push(section.clone()); }
    }
    Ok(sections)
}

/// Names the pictures of the report that a slide of `deck` shows. One that no slide shows stays at the first place that has it, and is named at the others.
pub(crate) fn name(report: &mut ReportInput, deck: &Deck) -> Result<()> {
    let (shown, held) = (pictures(deck), RefCell::new(BTreeSet::new()));
    let named = match naming(report, |base64| shown.contains(base64) || !held.borrow_mut().insert(base64.to_owned()))? { Cow::Owned(named) => named, Cow::Borrowed(_) => return Ok(()) };
    *report = named;
    Ok(())
}

/// The report with the names of all its pictures, for comparing it with another one: a picture is the same whether a report holds it or not.
pub(crate) fn by_name(report: &ReportInput) -> Result<Cow<'_, ReportInput>> { naming(report, |_| true) }

/// The limits for the steps of an edit on the way to its result. The pictures that no slide shows give way to the slides at the end (`settle`), so what they take
/// in the report does not count before.
pub(crate) fn limits(document: &Document) -> Result<CapacityLimits> {
    let mut limits = *document.capacity_profile.limits();
    let Some(report) = &document.report else { return Ok(limits); };
    let [held, _] = told(&mut serde_json::to_value(report)?);
    if held.is_empty() { return Ok(limits); }
    let shown = pictures(&document.deck);
    limits.document_bytes += held.iter().filter(|base64| !shown.contains(base64.as_str())).map(String::len).sum::<usize>();
    Ok(limits)
}

/// Keeps the report of an edited document as it is to be: it names the pictures that a slide shows, and holds those that the edit has taken from the last one.
/// With the name of a picture that is nowhere the whole report could not be changed any more. The first place that names it holds it then, and `restore` finds
/// it there for the others. No edit fails for want of room for a picture that no slide shows: the report has only the names of the largest then.
pub(crate) fn settle(before: &Document, next: &mut Document) -> Result<()> {
    let Some(report) = &next.report else { return Ok(()); };
    let mut value = serde_json::to_value(report)?;
    let [held, named] = told(&mut value);
    if held.is_empty() && named.is_empty() { return Ok(()); }
    let old = before.report.as_ref().map(serde_json::to_value).transpose()?.map(|mut report| { let [held, _] = told(&mut report); held }).unwrap_or_default();
    let shown = pictures(&next.deck);
    let left = pictures(&before.deck).into_iter().chain(old.iter().map(String::as_str)).filter(|base64| !named.is_empty() && !shown.contains(base64) && !held.contains(*base64));
    let gone: BTreeMap<String, &str> = left.filter_map(|base64| Some((sha256(base64)?, base64))).filter(|(hash, _)| named.contains(hash)).collect();
    if held.is_empty() && gone.is_empty() { return Ok(()); }
    let arranged = |without: &BTreeSet<&str>| -> Result<ReportInput> {
        let (mut value, mut missing) = (value.clone(), gone.clone());
        missing.retain(|_, base64| !without.contains(base64));
        visit_images(&mut value, &mut |image| {
            let hash = image.get("base64").and_then(Value::as_str).and_then(|base64| base64.strip_prefix(MEDIA_REFERENCE));
            if let Some(base64) = hash.and_then(|hash| missing.remove(hash)) { image.insert("base64".into(), base64.into()); }
        });
        let report: ReportInput = serde_json::from_value(value)?;
        Ok(naming(&report, |base64| shown.contains(base64) || without.contains(base64))?.into_owned())
    };
    let (mut spare, mut without): (Vec<&str>, _) = (gone.values().copied().chain(old.intersection(&held).map(String::as_str)).collect(), BTreeSet::new());
    spare.sort_by_key(|base64| base64.len());
    next.report = Some(arranged(&without)?);
    let (most, mut size) = (next.capacity_profile.limits().document_bytes.saturating_sub(RESERVE), serialized_bytes(&*next, usize::MAX, "document")?);
    if size <= most { return Ok(()); }
    // The names take their places in the report, which may have one of them several times.
    let mut places: BTreeMap<&str, usize> = spare.iter().map(|base64| (*base64, 0)).collect();
    visit_images(&mut serde_json::to_value(&next.report)?, &mut |image| {
        if let Some(count) = image.get("base64").and_then(Value::as_str).and_then(|base64| places.get_mut(base64)) { *count += 1; }
    });
    while size > most {
        let Some(largest) = spare.pop() else { break; };
        size = size.saturating_sub(places[largest] * largest.len().saturating_sub(MEDIA_REFERENCE.len() + 64));
        without.insert(largest);
    }
    next.report = Some(arranged(&without)?);
    Ok(())
}

/// Puts the pictures back that the report only names: those that a slide of the document shows, and those that its own report holds. A name is short, and a small
/// report can have a large picture in very many places. Each slide made from it holds the picture itself, so all of them together may take what a document may.
pub(crate) fn restore(report: &mut ReportInput, document: &Document) -> Result<()> {
    let mut value = serde_json::to_value(&*report)?;
    let [_, named] = told(&mut value);
    if named.is_empty() { return Ok(()); }
    let held = document.report.as_ref().map(serde_json::to_value).transpose()?.map(|mut report| { let [held, _] = told(&mut report); held }).unwrap_or_default();
    let known: BTreeMap<String, &str> = pictures(&document.deck).into_iter().chain(held.iter().map(String::as_str)).filter_map(|base64| Some((sha256(base64)?, base64))).collect();
    let (limit, mut restored) = (document.capacity_profile.limits().document_bytes, 0_usize);
    visit_images(&mut value, &mut |image| {
        let hash = image.get("base64").and_then(Value::as_str).and_then(|base64| base64.strip_prefix(MEDIA_REFERENCE));
        let Some(base64) = hash.and_then(|hash| known.get(hash)) else { return; };
        restored = restored.saturating_add(base64.len());
        if restored <= limit { image.insert("base64".into(), (*base64).into()); }
    });
    if restored > limit { return Err(Error::Limit(format!("the pictures that the report names would take {restored} bytes on its slides, and the whole presentation may take {limit}; show them in fewer sections, or give smaller ones"))); }
    if let Some(path) = unresolved_media(&value) { return Err(Error::Invalid(format!("report{path} names a picture that neither the slides nor the report of this presentation have; give the picture itself, or take it out of the report"))); }
    *report = serde_json::from_value(value)?;
    Ok(())
}

/// What a section says about this picture, wherever it has it: the description, and whether it is a decoration. Each statement counts once.
pub(crate) fn stated(section: &Section, base64: &str) -> BTreeSet<(String, bool)> {
    let mut found = BTreeSet::new();
    let Ok(mut value) = serde_json::to_value(section) else { return found; };
    let named = name_of(base64);
    visit_images(&mut value, &mut |image| {
        let known = image.get("base64").and_then(|value| value.as_str());
        if known.is_some_and(|known| known == base64 || Some(known) == named.as_deref()) {
            found.insert((image.get("alt").and_then(|alt| alt.as_str()).unwrap_or_default().to_owned(), image.get("decorative").and_then(|value| value.as_bool()).unwrap_or_default()));
        }
    });
    found
}

/// A slide can only be made from a picture itself.
pub(crate) fn require(report: &ReportInput) -> Result<()> {
    match unresolved_media(&serde_json::to_value(report)?) {
        Some(path) => Err(Error::Invalid(format!("report{path} names a picture of the presentation that the report was made for; give the picture itself, or change the report within that presentation"))),
        None => Ok(()),
    }
}
