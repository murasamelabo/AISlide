//! The pictures of a report that a document keeps. The slides made from it hold them already, so the report names each by the SHA-256 of its
//! bytes, as the metadata of a saved presentation does (see `provenance`).
use crate::{model::{element_list, Deck, Element}, provenance::{unresolved_media, visit_images, MEDIA_REFERENCE}, report::ReportInput, Error, Result};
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

/// Puts the pictures back that `name` has named, as far as a slide of `deck` still shows them.
pub(crate) fn restore(report: &mut ReportInput, deck: &Deck) -> Result<()> {
    let mut value = serde_json::to_value(&*report)?;
    let (mut drawn, mut restored): (Option<BTreeMap<String, &str>>, bool) = (None, false);
    visit_images(&mut value, &mut |image| {
        let Some(hash) = image.get("base64").and_then(|value| value.as_str()).and_then(|base64| base64.strip_prefix(MEDIA_REFERENCE)) else { return; };
        let drawn = drawn.get_or_insert_with(|| pictures(deck).into_iter().filter_map(|base64| Some((sha256(base64)?, base64))).collect());
        if let Some(base64) = drawn.get(hash) { image.insert("base64".into(), (*base64).into()); restored = true; }
    });
    if restored { *report = serde_json::from_value(value)?; }
    Ok(())
}

/// A slide can only be made from a picture itself.
pub(crate) fn require(report: &ReportInput) -> Result<()> {
    match unresolved_media(&serde_json::to_value(report)?) {
        Some(path) => Err(Error::Invalid(format!("report{path} names a picture of the presentation that the report was made for; give the picture itself, or change the report within that presentation"))),
        None => Ok(()),
    }
}
