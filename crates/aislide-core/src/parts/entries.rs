//! What a part that draws a list calls its elements. The names come from the part and from the IDs of its entries (`ids`) alone, so each stays the same while words, sizes
//! and places change and while entries come and go: `{part}.{entry}.{role}` for what is drawn for one entry, `{part}.{from}.to.{to}` for the line between two of them, and
//! `{part}.{role}` for the rest.
use super::PartData;

/// What is drawn for an entry.
const ENTRY: [&str; 7] = ["text", "disc", "icon", "box", "pill", "rule", "line"];
/// What is drawn for the part itself.
const FRAME: [&str; 5] = ["title", "subtitle", "band", "message", "axis"];

/// Whether a part has these names.
pub(super) fn draws(data: &PartData) -> bool { matches!(data, PartData::IconRows { .. } | PartData::Agenda { .. } | PartData::OpenSteps { .. } | PartData::RailSteps { .. } | PartData::Milestones { .. }) }

/// The part that draws an element with this name, and what it is called there. No entry and no role has a dot in it, so the name is read from its end.
pub(crate) fn drawn(id: &str) -> Option<(&str, &str)> {
    let (front, last) = id.rsplit_once('.')?;
    let named = |front: &str| front.rsplit_once('.').filter(|(_, entry)| crate::ids::check_id(entry)).map(|(root, _)| root.len());
    let root = named(front).filter(|_| ENTRY.contains(&last))
        .or_else(|| front.strip_suffix(".to").and_then(named).filter(|_| crate::ids::check_id(last)))
        .or_else(|| FRAME.contains(&last).then_some(front.len()))?;
    (root > 0).then(|| (&id[..root], &id[root + 1..]))
}

/// The entry that an element is drawn for, by what it is called in its part. A line between two entries is one of its own, and what is drawn for the part itself has none.
pub(crate) fn key(own: &str) -> &str { if own.contains(".to.") { own } else { own.rsplit_once('.').map_or("", |(entry, _)| entry) } }

/// What an element of an entry is there. `None` for any other one.
pub(crate) fn role(own: &str) -> Option<&str> { own.rsplit_once('.').filter(|_| !own.contains(".to.")).map(|(_, role)| role) }

/// The name that the copy `copy` of the part `root` has for what the part draws as `id`: the one that it would have if it had been drawn under its own ID, so that an update of
/// the copy finds what somebody has set in it. `None` for what has no name from an ID, and where the copy has an ID that no part can have.
pub(crate) fn copied_name(root: &str, copy: &str, id: &str) -> Option<String> {
    crate::graphs::copied_name(root, copy, id).or_else(|| {
        let (_, own) = drawn(id).filter(|(part, _)| *part == root && (1..=40).contains(&copy.chars().count()))?;
        Some(format!("{copy}.{own}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_its_part_and_its_entry() {
        for (id, expected) in [
            ("plan.i2.text", Some(("plan", "i2.text", "i2", Some("text")))), ("s2-primary.costs-2027.pill", Some(("s2-primary", "costs-2027.pill", "costs-2027", Some("pill")))),
            ("plan.i2.to.i3", Some(("plan", "i2.to.i3", "i2.to.i3", None))), ("plan.axis", Some(("plan", "axis", "", None))),
            // A part and an entry can be called as anything is, and only `to` is no entry.
            ("a.b.i2.text", Some(("a.b", "i2.text", "i2", Some("text")))), ("plan.text.text", Some(("plan", "text.text", "text", Some("text")))), ("plan.title.to.text", Some(("plan", "title.to.text", "title.to.text", None))),
            ("plan.to.title", Some(("plan.to", "title", "", None))), ("計画.i2.disc", Some(("計画", "i2.disc", "i2", Some("disc")))),
            ("plan", None), ("plan.text", None), ("plan.i2.title-1", None), ("plan.I2.text", None), ("plan.i2.shape", None), (".i2.text", None), (".title", None), ("plan.i2.to.to", None), ("plan.unnamed-3", None),
            ("plan.slide-1.text", None), ("plan.abcdefghijklmnopq.text", None),
        ] {
            assert_eq!(drawn(id).map(|(root, own)| (root, own, key(own), role(own))), expected, "{id}");
        }
        assert_eq!(copied_name("plan", "copy", "plan.i2.text").as_deref(), Some("copy.i2.text"));
        assert_eq!(copied_name("plan", "copy", "plan.graph-n-client").as_deref(), Some("copy.graph-n-client"));
        for (root, copy, id) in [("plan", "copy", "other.i2.text"), ("plan", "copy", "plan"), ("plan", &"c".repeat(41), "plan.i2.text")] { assert_eq!(copied_name(root, copy, id), None, "{id}"); }
    }
}
