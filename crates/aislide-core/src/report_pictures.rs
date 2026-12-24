//! The pictures of a report that a document keeps. The slides made from it hold them already, so the report names each by the SHA-256 of its
//! bytes, as the metadata of a saved presentation does (see `provenance`).
use crate::{model::{element_list, Deck, Element}, provenance::{unresolved_media, visit_images, MEDIA_REFERENCE}, report::{ReportInput, Section}, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn pictures(deck: &Deck) -> BTreeSet<&str> {
    deck.slides.iter().flat_map(|slide| element_list(&slide.elements)).filter_map(|element| match element { Element::Picture { base64, .. } => Some(base64.as_str()), _ => None }).collect()
}

fn sha256(base64: &str) -> Option<String> { STANDARD.decode(base64).ok().map(|bytes| format!("{:x}", Sha256::digest(bytes))) }

/// Names the pictures of the report that a slide of `deck` shows. One that no slide shows stays as it is.
pub(crate) fn name(report: &mut ReportInput, deck: &Deck) -> Result<()> {
    let mut value = serde_json::to_value(&*report)?;
    let (mut drawn, mut named) = (None, false);
    visit_images(&mut value, &mut |image| {
        let Some(base64) = image.get("base64").and_then(|value| value.as_str()).filter(|base64| drawn.get_or_insert_with(|| pictures(deck)).contains(base64)) else { return; };
        if let Some(hash) = sha256(base64) { image.insert("base64".into(), format!("{MEDIA_REFERENCE}{hash}").into()); named = true; }
    });
    if named { *report = serde_json::from_value(value)?; }
    Ok(())
}

/// Puts the pictures back that `name` has named, as far as a slide of `deck` still shows them. A name is short, and a small report can have a large
/// picture in very many places. Each slide made from it holds the picture itself, so all of them together may take `limit` bytes, as a document may.
pub(crate) fn restore(report: &mut ReportInput, deck: &Deck, limit: usize) -> Result<()> {
    let mut value = serde_json::to_value(&*report)?;
    let (mut drawn, mut restored): (Option<BTreeMap<String, &str>>, usize) = (None, 0);
    visit_images(&mut value, &mut |image| {
        let Some(hash) = image.get("base64").and_then(|value| value.as_str()).and_then(|base64| base64.strip_prefix(MEDIA_REFERENCE)) else { return; };
        let drawn = drawn.get_or_insert_with(|| pictures(deck).into_iter().filter_map(|base64| Some((sha256(base64)?, base64))).collect());
        let Some(base64) = drawn.get(hash) else { return; };
        restored = restored.saturating_add(base64.len());
        if restored <= limit { image.insert("base64".into(), (*base64).into()); }
    });
    if restored > limit { return Err(Error::Limit(format!("the pictures that the report names would take {restored} bytes on its slides, and the whole presentation may take {limit}; show them in fewer sections, or give smaller ones"))); }
    if restored > 0 { *report = serde_json::from_value(value)?; }
    Ok(())
}

/// What a section says about this picture, wherever it has it: the description, and whether it is a decoration. Each statement counts once.
pub(crate) fn stated(section: &Section, base64: &str) -> BTreeSet<(String, bool)> {
    let mut found = BTreeSet::new();
    let Ok(mut value) = serde_json::to_value(section) else { return found; };
    let named = sha256(base64).map(|hash| format!("{MEDIA_REFERENCE}{hash}"));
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
