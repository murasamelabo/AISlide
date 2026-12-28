//! A changed report as an author sends it who goes on with the one of the presentation: with the ids of all that is still there, and with the rest in `remove`.
use serde_json::{json, Value};

/// Sends a request. A section, an item or a metric of a changed report that has no id gets that of the one with the same title or label, or else that of the one at
/// its place, unless the report has ids already. What the request does not have is named in `remove`.
pub fn execute_request(mut request: Value) -> aislide_core::Result<Value> {
    if request["op"] == "update_report" && request.get("remove").is_none() { keep(&mut request); }
    aislide_core::execute_request(request)
}

fn keep(request: &mut Value) {
    let old = request["document"]["report"]["sections"].as_array().cloned().unwrap_or_default();
    let Some(new) = request["report"]["sections"].as_array_mut() else { return };
    give(&old, new, "title");
    for section in new.iter_mut() {
        let Some(own) = old.iter().find(|own| own["id"] == section["id"]) else { continue };
        for list in ["items", "metrics"] {
            if let (Some(old), Some(new)) = (own[list].as_array(), section.get_mut(list).and_then(Value::as_array_mut)) { give(old, new, "label"); }
        }
    }
    let kept = ids(new);
    let gone: Vec<Value> = ids(&old).into_iter().filter(|id| !kept.contains(id)).collect();
    request["remove"] = json!(gone);
}

fn ids(sections: &[Value]) -> Vec<Value> {
    let entries = |section: &Value| ["items", "metrics"].into_iter().flat_map(|list| section[list].as_array().cloned().unwrap_or_default()).collect::<Vec<_>>();
    sections.iter().flat_map(|section| std::iter::once(section.clone()).chain(entries(section))).filter_map(|entry| entry.get("id").cloned()).collect()
}

fn give(old: &[Value], new: &mut [Value], name: &str) {
    let has_ids = new.iter().any(|entry| entry.get("id").is_some());
    let mut left: Vec<Option<&Value>> = old.iter().map(|old| Some(old).filter(|old| new.iter().all(|new| new["id"] != old["id"]))).collect();
    for entry in new.iter_mut().filter(|entry| entry.get("id").is_none()) {
        let same = left.iter_mut().find(|old| old.is_some_and(|old| old[name] == entry[name])).and_then(Option::take);
        if let Some(old) = same { entry["id"] = old["id"].clone(); }
    }
    if has_ids { return; }
    for (entry, old) in new.iter_mut().zip(left) {
        if let (true, Some(old)) = (entry.get("id").is_none(), old) { entry["id"] = old["id"].clone(); }
    }
}
