//! The pictures and fonts in the receipt that undoes an edit. An edit that changes all slides, as another design or a changed report does, would have every one
//! of them in its receipt, although the edited document still has most of them. A history takes 4 MiB: in a deck with a few photos neither such an edit nor
//! those before it could be undone. So a long receipt names what the edited document has, and the undo takes it from there. A receipt fits no other document.
use crate::{preflight::serialized_bytes, Error, Result};
use json_patch::{AddOperation, Patch, PatchOperation, ReplaceOperation};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// A shorter receipt holds everything itself, as those of earlier versions do. A history has room for several that are almost as long.
const LONG: usize = 512 * 1024;
/// A shorter value is never named.
const LEAST: usize = 1024;
/// No document has such a value: a report names its pictures in another way (see `report_pictures`), and all others are base64.
const NAMED: &str = "aislide-kept:sha256:";

/// Whether a file stands under this key, as base64: a picture, the vector source of one, or a font.
fn file(key: &str) -> bool { matches!(key, "base64" | "svg") }

/// The name of a value has the hash of the text itself, so that the very same text comes back.
fn named(base64: &str) -> String { format!("{NAMED}{:x}", Sha256::digest(base64)) }

/// Finds every long file in a value. `own` says that the value itself is one.
fn held<'a>(value: &'a Value, own: bool, found: &mut BTreeSet<&'a str>) {
    match value {
        Value::String(text) if own && text.len() >= LEAST => { found.insert(text); }
        Value::Object(object) => object.iter().for_each(|(key, child)| held(child, file(key), found)),
        Value::Array(items) => items.iter().for_each(|item| held(item, false, found)),
        _ => {}
    }
}

/// Changes every file in a value for which `other` has another text.
fn exchange(value: &mut Value, own: bool, other: &mut dyn FnMut(&str) -> Option<String>) {
    match value {
        Value::String(text) if own => if let Some(next) = other(text) { *text = next; },
        Value::Object(object) => object.iter_mut().for_each(|(key, child)| exchange(child, file(key), other)),
        Value::Array(items) => items.iter_mut().for_each(|item| exchange(item, false, other)),
        _ => {}
    }
}

fn exchange_in(inverse: &mut Patch, other: &mut dyn FnMut(&str) -> Option<String>) {
    for operation in &mut inverse.0 {
        if let PatchOperation::Add(AddOperation { path, value }) | PatchOperation::Replace(ReplaceOperation { path, value }) = operation {
            exchange(value, path.as_str().rsplit('/').next().is_some_and(file), other);
        }
    }
}

/// Shortens what undoes an edit after which the document has the content `after`.
pub(crate) fn name(inverse: &mut Patch, after: &Value) {
    if serialized_bytes(&*inverse, LONG, "undo receipt").is_ok() { return; }
    let mut known = BTreeSet::new();
    held(after, false, &mut known);
    let mut names: BTreeMap<&str, Option<String>> = known.into_iter().map(|base64| (base64, None)).collect();
    exchange_in(inverse, &mut |base64| names.get_mut(base64).map(|name| name.get_or_insert_with(|| named(base64)).clone()));
}

/// Puts back what a receipt names. `content` is that of the document which the receipt fits, and `limit` is how large a document may be: what brings one back
/// has no more in it, however often a receipt that was not made here names the same.
pub(crate) fn complete(inverse: &mut Patch, limit: usize, content: impl FnOnce() -> Result<Value>) -> Result<()> {
    let mut names: BTreeMap<String, u64> = BTreeMap::new();
    exchange_in(inverse, &mut |base64| { if base64.starts_with(NAMED) { *names.entry(base64.to_owned()).or_default() += 1; } None });
    if names.is_empty() { return Ok(()); }
    let (content, mut known) = (content()?, BTreeSet::new());
    held(&content, false, &mut known);
    let known: BTreeMap<String, &str> = known.into_iter().map(|base64| (named(base64), base64)).filter(|(name, _)| names.contains_key(name)).collect();
    if known.len() < names.len() { return Err(Error::Conflict("undo receipt names a picture or a font that the document does not have".into())); }
    if names.iter().map(|(name, count)| count * known[name].len() as u64).sum::<u64>() > limit as u64 { return Err(Error::Limit(format!("undo receipt exceeds {limit} bytes"))); }
    exchange_in(inverse, &mut |name| known.get(name).map(|base64| (*base64).to_owned()));
    Ok(())
}
