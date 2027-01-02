//! Which IDs a document can still give to its slides, to the sections, items and metrics of its report and to the entries of its parts. What is said about one of
//! them elsewhere, such as a review comment, names it by its ID, so the ID of something that went never becomes that of another thing.
use crate::{model::{Deck, valid_text}, parts::{state::PartInstance, PartData}, report::{Layout, ReportInput, Section}, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}, iter::once};

/// How many names of what was removed a document keeps. The oldest leave first, and only these can come again.
const MAX_RETIRED: usize = 1024;
/// Above this, an ID like `s12` is an ordinary name.
const MAX_NUMBER: u64 = 999_999_999;
/// How long the ID of a section, an item, a metric or an entry can be: the name of what a part draws between two entries has two of them in it.
const MAX_ID: usize = 16;

/// The IDs that are gone. They stand beside the revision of a document, outside the content that an undo brings back, and do not enter its hash.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ids {
    /// The highest number among the removed IDs like `s12` or `i12`. All numbers up to it are used up.
    pub last: u64,
    /// The other IDs that were removed, the newest last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub retired: Vec<String>,
}

/// The number of an ID like `s12` or `i12`. Any other form is a name.
fn number(id: &str) -> Option<u64> {
    let digits = id.strip_prefix(['s', 'i'])?;
    if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
    digits.parse().ok().filter(|number| *number <= MAX_NUMBER)
}

/// The entries of a part that draws a list: the ID of each and what it is called. No other part has any.
pub(crate) fn of_data(data: &PartData) -> Vec<(&String, &str)> {
    match data {
        PartData::IconRows { rows, .. } => rows.iter().map(|row| (&row.id, row.label.as_str())).collect(),
        PartData::Agenda { items, .. } => items.iter().map(|item| (&item.id, item.label.as_str())).collect(),
        PartData::OpenSteps { steps, .. } | PartData::RailSteps { steps, .. } => steps.iter().map(|step| (&step.id, step.label.as_str())).collect(),
        PartData::Milestones { events, .. } => events.iter().map(|event| (&event.id, event.label.as_str())).collect(),
        _ => Vec::new(),
    }
}

/// The IDs of `of_data`, to change them.
pub(crate) fn of_data_mut(data: &mut PartData) -> Vec<&mut String> {
    match data {
        PartData::IconRows { rows, .. } => rows.iter_mut().map(|row| &mut row.id).collect(),
        PartData::Agenda { items, .. } => items.iter_mut().map(|item| &mut item.id).collect(),
        PartData::OpenSteps { steps, .. } | PartData::RailSteps { steps, .. } => steps.iter_mut().map(|step| &mut step.id).collect(),
        PartData::Milestones { events, .. } => events.iter_mut().map(|event| &mut event.id).collect(),
        _ => Vec::new(),
    }
}

/// The numbers among the IDs that the entries of these parts are drawn with. A definition that somebody has written into the document may have none: its entries are counted
/// from 1.
pub(crate) fn of_parts(parts: &[PartInstance]) -> Vec<String> {
    parts.iter().flat_map(|part| {
        let mut data = Cow::Borrowed(&part.spec.data);
        // One for which no number is left is not drawn.
        if has_gaps(&data) { let _ = fill_part(data.to_mut(), 0); }
        of_data(&data).into_iter().filter(|(id, _)| number(id).is_some()).map(|(id, _)| id.clone()).collect::<Vec<_>>()
    }).collect()
}

/// The IDs of a section, its items, its metrics and the entries of its part, each with the letter in front of a number that the core gives.
fn of_section(section: &mut Section) -> impl Iterator<Item = (char, &mut String)> {
    let Section { id, items, metrics, part, .. } = section;
    let drawn = part.iter_mut().flat_map(|part| of_data_mut(&mut part.data)).map(|id| ('i', id));
    once(('s', id)).chain(items.iter_mut().map(|item| ('i', &mut item.id))).chain(metrics.iter_mut().map(|metric| ('i', &mut metric.id))).chain(drawn)
}

/// The items and the metrics of a section and the entries of its part: the ID of each and what it is called.
fn entries(section: &Section) -> impl Iterator<Item = (&String, &str)> {
    let drawn = section.part.iter().flat_map(|part| of_data(&part.data));
    section.items.iter().map(|item| (&item.id, item.label.as_str())).chain(section.metrics.iter().map(|metric| (&metric.id, metric.label.as_str()))).chain(drawn)
}

/// The IDs that a report has.
pub(crate) fn of_report(report: &ReportInput) -> impl Iterator<Item = &String> { of_sections(&report.sections) }

/// The IDs of these sections, each before those of its items, its metrics and the entries of its part.
pub(crate) fn of_sections(sections: &[Section]) -> impl Iterator<Item = &String> {
    sections.iter().flat_map(|section| once(&section.id).chain(entries(section).map(|(id, _)| id))).filter(|id| !id.is_empty())
}

/// Whether a section, an item, a metric or an entry of a part can have this ID. It stands in the names of what is drawn (`parts::entries`), where `to` is a word between
/// two of them.
pub(crate) fn check_id(id: &str) -> bool {
    id.len() <= MAX_ID && id.starts_with(|first: char| first.is_ascii_lowercase()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-') && !is_numbered(id, "slide-") && id != "to"
}

fn invalid(id: &str, what: &str) -> Error { Error::Invalid(format!("ID_INVALID: \"{}\" cannot be the id of {what}; an id must be 1-{MAX_ID} ASCII small letters, digits and hyphens, the first one a letter, but neither slide-1, which is the name of a slide, nor the word to", start(id))) }

/// Checks the IDs that a report has. One that has none is taken as it is: the core gives it one when the report is compiled, stored or changed.
pub(crate) fn check_report(report: &ReportInput) -> Result<()> {
    let mut known = BTreeSet::new();
    for id in of_report(report) {
        if !check_id(id) { return Err(invalid(id, "a section, an item, a metric or an entry of a part")); }
        if !known.insert(id) { return Err(repeated(id)); }
    }
    Ok(())
}

/// Checks the IDs that the entries of a part have. One that has none is taken as it is.
pub(crate) fn check_part(data: &PartData) -> Result<()> {
    let mut known = BTreeSet::new();
    for (id, _) in of_data(data).into_iter().filter(|(id, _)| !id.is_empty()) {
        if !check_id(id) { return Err(invalid(id, "an entry of a part")); }
        if !known.insert(id) { return Err(Error::Invalid(format!("ID_REPEATED: \"{id}\" is there twice; each entry of a part has an id of its own, and a new or copied one is given without id"))); }
    }
    Ok(())
}

/// Whether a section, an item, a metric or an entry of a report has no ID.
fn has_none(report: &ReportInput) -> bool { report.sections.iter().any(|section| section.id.is_empty() || entries(section).any(|(id, _)| id.is_empty())) }

/// Whether an entry of a part has no ID.
pub(crate) fn has_gaps(data: &PartData) -> bool { of_data(data).iter().any(|(id, _)| id.is_empty()) }

/// Gives an ID to each entry of a part that has none, in their order and above `top` and every number that the part has.
pub(crate) fn fill_part(data: &mut PartData, top: u64) -> Result<()> {
    let mut top = of_data(data).iter().filter_map(|(id, _)| number(id)).fold(top, u64::max);
    for id in of_data_mut(data).into_iter().filter(|id| id.is_empty()) {
        if top >= MAX_NUMBER { return Err(Error::Limit("no number is left for the ids of the entries".into())); }
        top += 1;
        *id = format!("i{top}");
    }
    Ok(())
}

/// `fill_part` for the parts of a new deck one after another, above the numbers of its `slides`.
pub(crate) fn fill_parts<'a>(slides: impl Iterator<Item = &'a String>, parts: impl Iterator<Item = &'a mut PartData>) -> Result<()> {
    let mut top = slides.filter_map(|id| number(id)).fold(0, u64::max);
    for data in parts {
        fill_part(data, top)?;
        top = of_data(data).iter().filter_map(|(id, _)| number(id)).fold(top, u64::max);
    }
    Ok(())
}

/// Takes the numbers off the entries of a part: those of a definition that was drawn elsewhere are used there. Names stay.
pub(crate) fn unnumber(data: &mut PartData) { of_data_mut(data).into_iter().filter(|id| number(id).is_some()).for_each(String::clear); }

/// What each entry of a part says, without its ID.
fn said(data: &PartData) -> Result<Vec<Value>> {
    let mut data = data.clone();
    of_data_mut(&mut data).into_iter().for_each(String::clear);
    let mut data = serde_json::to_value(data)?;
    Ok(["rows", "items", "steps", "events"].iter().find_map(|list| data.get_mut(*list)?.as_array_mut().map(std::mem::take)).unwrap_or_default())
}

/// A section among the others, or an item, a metric or an entry of a part among those of its list.
struct Entry<'a> {
    /// Empty if it has none.
    id: &'a str,
    /// The layout of a section, and nothing for the others.
    kind: &'static str,
    /// The title or the label.
    name: &'a str,
    /// All else that it has, without IDs.
    rest: Value,
    /// How often each word or number of its content is there (`words`).
    words: BTreeMap<String, usize>,
}

impl<'a> Entry<'a> {
    fn new(id: &'a str, kind: &'static str, name: &'a str, mut rest: Value, called: &str) -> Self {
        if let Some(fields) = rest.as_object_mut() { for name in ["id", "layout", called] { fields.remove(name); } }
        let mut found = BTreeMap::new();
        words(&rest, &mut found);
        Entry { id, kind, name: name.trim(), rest, words: found }
    }

    /// When it is: the date of an event or the time of a chapter.
    fn time(&self) -> [Option<&Value>; 2] { ["date", "meta"].map(|field| self.rest.get(field)) }
}

/// Whether a field is no content by which one thing is known from another: how something is drawn or which others it is about, and its icon, its time, its source and its notes, which another
/// thing can have as well.
fn beside(field: &str) -> bool {
    const FIELDS: [&str; 26] = ["accent", "arrangement", "date", "detail_emphasis", "direction", "fill", "focus", "group", "height", "highlight", "icon", "id", "kind", "meta", "mime_type", "notes", "options", "padding", "parent", "preset",
        "presentation", "route", "source", "stroke", "target", "width"];
    FIELDS.contains(&field) || ["_align", "_color", "_fill", "_fit", "_height", "_offset", "_placement", "_port", "_size", "_width"].iter().any(|end| field.ends_with(end)) || field == "color"
}

/// The words and numbers of the content: what stands in one field of text is one word.
fn words(value: &Value, found: &mut BTreeMap<String, usize>) {
    let word = match value {
        Value::Object(fields) => return fields.iter().filter(|(name, _)| !beside(name)).for_each(|(_, value)| words(value, found)),
        Value::Array(values) => return values.iter().for_each(|value| words(value, found)),
        Value::String(text) => text.trim().to_owned(),
        Value::Number(number) => number.to_string(),
        _ => return,
    };
    if !word.is_empty() { *found.entry(word).or_default() += 1; }
}

/// How many words two entries have in common, and how many the longer one has.
fn shared(left: &Entry<'_>, right: &Entry<'_>) -> (usize, usize) {
    let both: usize = left.words.iter().map(|(word, count)| right.words.get(word).map_or(0, |other| *count.min(other))).sum();
    (both, left.words.values().sum::<usize>().max(right.words.values().sum()))
}

/// Whether more than two thirds of the content are the same, so all of it where that is a line or two.
fn mostly((both, all): (usize, usize)) -> bool { 3 * both > 2 * all }

/// Which entry of the list `was` each one of the list `now` is, by its place there: the one with its ID, and for one without ID the one that says exactly the same, wherever it stands,
/// if there are as many of them in both lists. None is one whose ID is `given` elsewhere.
fn unchanged(was: &[Entry<'_>], now: &[Entry<'_>], given: &BTreeSet<&str>) -> Vec<Option<usize>> {
    let mut found: Vec<Option<usize>> = now.iter().map(|entry| was.iter().position(|own| !own.id.is_empty() && own.id == entry.id)).collect();
    let mut same = BTreeMap::<_, [Vec<usize>; 2]>::new();
    for (side, list) in [was, now].into_iter().enumerate() {
        for (at, entry) in list.iter().enumerate() {
            let open = if side == 0 { !given.contains(entry.id) } else { entry.id.is_empty() };
            if open { same.entry((entry.kind, entry.name, entry.rest.to_string())).or_default()[side].push(at); }
        }
    }
    // Of several that say the same nobody can say which one is gone.
    for [own, others] in same.into_values().filter(|[own, others]| own.len() == others.len()) {
        for (own, at) in own.into_iter().zip(others) { found[at] = Some(own); }
    }
    found
}

/// `unchanged`, and for an entry without ID that has other words the former one that it surely is. `gone` are those of the former list that the author has taken out.
/// 1. Both have the same name, which nothing else in either list has, and sections also the same layout. This does not hold where the names have `slipped`.
/// 2. Each is the only one left between the same neighbours, and the former `became` the other one, or each is the only cover. This holds only for a list in which nothing has an ID, for whoever
///    gives IDs leaves out that of a new one.
fn recognized(was: &[Entry<'_>], gone: &[Entry<'_>], now: &[Entry<'_>], given: &BTreeSet<&str>) -> Vec<Option<usize>> {
    let mut found = unchanged(was, now, given);
    let slipped = slipped(was, gone, now, &found, given);
    let left = |found: &[Option<usize>], own: usize, at: usize| now[at].id.is_empty() && found[at].is_none() && !given.contains(was[own].id) && !found.contains(&Some(own));
    let mut named = BTreeMap::<_, [Vec<usize>; 2]>::new();
    for (side, list) in [was, now].into_iter().enumerate() {
        for (at, entry) in list.iter().enumerate().filter(|(_, entry)| !entry.name.is_empty() && !slipped) { named.entry((entry.kind, entry.name)).or_default()[side].push(at); }
    }
    for [own, others] in named.into_values() {
        if let ([own], [at]) = (&own[..], &others[..]) { if left(&found, *own, *at) { found[*at] = Some(*own); } }
    }
    if now.iter().any(|entry| !entry.id.is_empty()) { return found; }
    let cover = |list: &[Entry<'_>]| { let mut covers = (0..list.len()).filter(|at| list[*at].kind == Layout::Cover.name()); covers.next().filter(|_| covers.next().is_none()) };
    if let Some((own, at)) = cover(was).zip(cover(now)).filter(|(own, at)| left(&found, *own, *at)) { found[at] = Some(own); }
    for at in 0..now.len() {
        // The places before and behind it, where the lists begin and end as well.
        let before = if at == 0 { Some(0) } else { found[at - 1].map(|own| own + 1) };
        let behind = if at + 1 == now.len() { Some(was.len()) } else { found[at + 1] };
        let only = before.filter(|own| behind == Some(own + 1) && left(&found, *own, at));
        if let Some(own) = only.filter(|own| became((was, *own), (now, at), slipped)) { found[at] = Some(own); }
    }
    found
}

/// Whether names of the former list stand at the content of others by now, as where one more is put in front of `Phase 1`, so that a name does not tell what has it: what one entry said is
/// under another name, and what has its name says something else. A name that several have tells nothing here.
fn slipped(was: &[Entry<'_>], gone: &[Entry<'_>], now: &[Entry<'_>], found: &[Option<usize>], given: &BTreeSet<&str>) -> bool {
    let former: Vec<&Entry<'_>> = was.iter().enumerate().filter(|(own, entry)| !given.contains(entry.id) && !found.contains(&Some(*own))).map(|(_, entry)| entry).collect();
    let next: Vec<&Entry<'_>> = now.iter().zip(found).filter(|(entry, own)| entry.id.is_empty() && own.is_none()).map(|(entry, _)| entry).collect();
    let mut named = BTreeMap::<_, [Vec<&Entry<'_>>; 2]>::new();
    for (side, list) in [&former, &next].into_iter().enumerate() {
        for entry in list.iter().copied().filter(|entry| !entry.name.is_empty()) { named.entry(entry.name).or_default()[side].push(entry); }
    }
    named.into_values().any(|[own, entry]| {
        let ([own], [entry]) = (&own[..], &entry[..]) else { return false; };
        let same = shared(own, entry);
        let nearer = |left: &Entry<'_>, right: &Entry<'_>| { let other = shared(left, right); left.name != right.name && mostly(other) && other.0 * same.1 > same.0 * other.1 };
        next.iter().any(|other| nearer(own, other)) || former.iter().copied().chain(gone).any(|other| nearer(other, entry))
    })
}

/// Whether the entry at `own` in the list `was` is the one at `at` in the list `now` with changes, which stands at the same place among the same others: its name is the same, unless the names
/// have `slipped`, or its time is, and most of its content, which no other entry there has.
fn became((was, own): (&[Entry<'_>], usize), (now, at): (&[Entry<'_>], usize), slipped: bool) -> bool {
    let (former, next) = (&was[own], &now[at]);
    if !slipped && !former.name.is_empty() && former.name == next.name { return true; }
    let only = |list: &[Entry<'_>], place: usize, other: &Entry<'_>| list.iter().enumerate().all(|(at, entry)| (at == place) == mostly(shared(entry, other)));
    former.kind == next.kind && former.time() == next.time() && only(was, own, next) && only(now, at, former)
}

/// The entries of a part.
fn drawn_entries(data: &PartData) -> Result<Vec<Entry<'_>>> {
    Ok(of_data(data).into_iter().zip(said(data)?).map(|((id, label), rest)| Entry::new(id, "", label, rest, "label")).collect())
}

/// These sections among each other. The picture of one that opens, divides or closes the deck is there for the mood and tells nothing about it.
fn section_entries<'a>(sections: &[&'a Section]) -> Result<Vec<Entry<'a>>> {
    sections.iter().map(|section| {
        let mut bare = (*section).clone();
        of_section(&mut bare).for_each(|(_, id)| id.clear());
        let mut entry = Entry::new(&section.id, section.layout.name(), &section.title, serde_json::to_value(bare)?, "title");
        if section.layout.staged() {
            let mut seen = BTreeMap::new();
            if let Some(image) = entry.rest.get("image") { words(image, &mut seen); }
            for (word, count) in seen { if let Some(all) = entry.words.get_mut(&word) { *all -= count; } }
        }
        Ok(entry)
    }).collect()
}

/// The items, the metrics and the entries of the part of a section, each list by itself, in the order of `of_section`.
fn entry_lists(section: &Section) -> Result<[Vec<Entry<'_>>; 3]> {
    let items = section.items.iter().map(|item| Ok(Entry::new(&item.id, "", &item.label, serde_json::to_value(item)?, "label"))).collect::<Result<_>>()?;
    let metrics = section.metrics.iter().map(|metric| Ok(Entry::new(&metric.id, "", &metric.label, serde_json::to_value(metric)?, "label"))).collect::<Result<_>>()?;
    Ok([items, metrics, section.part.as_ref().map_or_else(|| Ok(Vec::new()), |part| drawn_entries(&part.data))?])
}

/// Gives the sections, items, metrics and entries of a changed report that have no ID those of the report `known` that they surely are (`recognized`), entries only within their section, and
/// returns these IDs. None gets an ID that `remove` names, nor one that goes with a section there.
pub(crate) fn recognize(known: &ReportInput, report: &mut ReportInput, remove: &[String]) -> Result<Vec<String>> {
    check_report(report)?;
    if !has_none(report) { return Ok(Vec::new()); }
    let ids: Vec<Vec<Option<String>>> = {
        let (known, report) = (crate::report_pictures::by_name(known)?, crate::report_pictures::by_name(report)?);
        let given: BTreeSet<&str> = of_report(&report).map(String::as_str).collect();
        let stays = |id: &str| !remove.iter().any(|gone| gone == id);
        let (was, gone): (Vec<&Section>, Vec<&Section>) = known.sections.iter().partition(|section| stays(&section.id));
        let now: Vec<&Section> = report.sections.iter().collect();
        let places = recognized(&section_entries(&was)?, &section_entries(&gone)?, &section_entries(&now)?, &given);
        places.into_iter().zip(now).map(|(place, section)| {
            let own = place.map(|at| was[at]);
            let mut ids = vec![own.map(|own| own.id.clone())];
            let former = own.map_or_else(|| Ok(Default::default()), entry_lists)?;
            for (former, now) in former.into_iter().zip(entry_lists(section)?) {
                let (was, gone): (Vec<Entry<'_>>, Vec<Entry<'_>>) = former.into_iter().partition(|entry| stays(entry.id));
                ids.extend(recognized(&was, &gone, &now, &given).into_iter().map(|place| place.map(|at| was[at].id.to_owned())));
            }
            Ok(ids)
        }).collect::<Result<_>>()?
    };
    let mut adopted = Vec::new();
    for (section, ids) in report.sections.iter_mut().zip(ids) {
        for ((_, id), own) in of_section(section).zip(ids) {
            if let Some(own) = own.filter(|_| id.is_empty()) { id.clone_from(&own); adopted.push(own); }
        }
    }
    Ok(adopted)
}

/// Settles the IDs of the entries of a part before it is drawn, in the place of the part `known` if there is one, and says with a code what became of those that this has.
/// An entry that comes back without its ID is known by its words alone (`unchanged`), so one with other words is a new one, above `top`. Neither it nor a part of another kind can take the
/// place of one that the report has from which the part is drawn (`reported`), for the report would not follow.
pub(crate) fn settle_part(data: &mut PartData, known: Option<&PartData>, top: u64, reported: &BTreeSet<String>) -> Result<Vec<(&'static str, String)>> {
    check_part(data)?;
    let Some(known) = known else { fill_part(data, top)?; return Ok(Vec::new()); };
    let list = |entries: &[Named<'_>]| entries.iter().map(named).collect::<Vec<_>>().join(", ");
    let owed = |entries: &[Named<'_>]| {
        let owed: Vec<Named<'_>> = entries.iter().copied().filter(|(id, _)| reported.contains(*id)).collect();
        if owed.is_empty() { return Ok(()); }
        Err(Error::Invalid(format!("IDS_MISSING: nothing was changed. These entries come from the report and are not in the part: {}. Give each back with its id, or change the report with update_report", list(&owed))))
    };
    if of_data(data).is_empty() {
        owed(&of_data(known).into_iter().map(|(id, label)| (id.as_str(), label)).collect::<Vec<_>>())?;
        return Ok(Vec::new());
    }
    let mut known = known.clone();
    // A definition that somebody has written into the document may have no IDs. It is drawn with these.
    fill_part(&mut known, 0)?;
    let was: Vec<Named<'_>> = of_data(&known).into_iter().map(|(id, label)| (id.as_str(), label)).collect();
    let top = was.iter().filter_map(|(id, _)| number(id)).fold(top, u64::max);
    let mut ids: Vec<String> = of_data(data).into_iter().map(|(id, _)| id.clone()).collect();
    if let Some(id) = ids.iter().find(|id| !id.is_empty() && was.iter().all(|(own, _)| *own != id.as_str())) {
        return Err(Error::Invalid(format!("ID_UNKNOWN: the part has no entry \"{id}\"; leave id out for a new one. The part has {}", if was.is_empty() { "no entries with ids".into() } else { list(&was) })));
    }
    let given = ids.clone();
    let given = given.iter().map(String::as_str).filter(|id| !id.is_empty()).collect();
    for (id, place) in ids.iter_mut().zip(unchanged(&drawn_entries(&known)?, &drawn_entries(data)?, &given)) {
        if let Some(at) = place { was[at].0.clone_into(id); }
    }
    let missing: Vec<Named<'_>> = was.iter().copied().filter(|(own, _)| ids.iter().all(|id| id.as_str() != *own)).collect();
    let fresh: Vec<usize> = (0..ids.len()).filter(|at| ids[*at].is_empty()).collect();
    if !fresh.is_empty() { owed(&missing)?; }
    for (own, id) in of_data_mut(data).into_iter().zip(ids) { *own = id; }
    fill_part(data, top)?;
    let now: Vec<Named<'_>> = of_data(data).into_iter().map(|(id, label)| (id.as_str(), label)).collect();
    let mut notes = Vec::new();
    if !fresh.is_empty() && !missing.is_empty() {
        let new: Vec<Named<'_>> = fresh.iter().map(|at| now[*at]).collect();
        notes.push(("PART_ENTRIES_NEW", format!("These entries are gone, with what was set on them: {}. New are: {}. To change an entry and keep it, give it back with its id", list(&missing), list(&new))));
    }
    notes.extend(moved_entries(moved(&was, &now)).map(|message| ("PART_ENTRY_IDS_MOVED", message)));
    Ok(notes)
}

/// The labels in a list that have another ID by now while the one that they had is that of another entry. A label that several entries have tells nothing.
pub(crate) fn moved<'a>(was: &[Named<'a>], now: &[Named<'a>]) -> Vec<String> {
    let labels = |entries: &[Named<'a>]| {
        let mut found: BTreeMap<&'a str, Option<&'a str>> = BTreeMap::new();
        for (id, label) in entries.iter().map(|(id, label)| (*id, label.trim())).filter(|(_, label)| !label.is_empty()) { found.entry(label).and_modify(|only| *only = None).or_insert(Some(id)); }
        found
    };
    let next = labels(now);
    labels(was).into_iter().filter_map(|(label, id)| {
        let (id, other) = (id?, (*next.get(label)?)?);
        (id != other && now.iter().any(|(entry, _)| *entry == id)).then(|| format!("'{label}' was {id} and is {other}"))
    }).collect()
}

/// What there is to say about the labels that `moved` has found: each ID stands for one entry, which is `what`, and `advice` says what a new one gets.
pub(crate) fn moved_message(mut moved: Vec<String>, what: &str, advice: &str) -> Option<String> {
    if moved.is_empty() { return None; }
    let more = moved.len().saturating_sub(8);
    moved.truncate(8);
    Some(format!("Labels have the IDs of other entries: {}{}. An ID stands for one {what}: comments, descriptions and links stay with the ID and are on another entry now. Keep the ID of each entry and {advice}",
        moved.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }))
}

fn moved_entries(moved: Vec<String>) -> Option<String> { moved_message(moved, "entry", "leave id out for a new one") }

/// What there is to say where the items, the metrics or the entries of a section, or the nodes, the edges or the groups of its graph have the IDs of others of it in the changed report.
pub(crate) fn moved_in_report(before: &ReportInput, after: &ReportInput) -> Option<String> {
    fn of(section: &Section) -> [Vec<Named<'_>>; 4] {
        let graph = || section.graph.iter();
        [entries(section).map(|(id, label)| (id.as_str(), label)).collect(), graph().flat_map(|graph| &graph.nodes).map(|node| (node.id.as_str(), node.label.as_str())).collect(),
            graph().flat_map(|graph| &graph.edges).map(|edge| (edge.id.as_str(), edge.label.as_str())).collect(), graph().flat_map(|graph| &graph.groups).map(|group| (group.id.as_str(), group.label.as_str())).collect()]
    }
    let sections = before.sections.iter().filter_map(|section| Some((of(section), of(after.sections.iter().find(|other| other.id == section.id)?))));
    let moved = sections.flat_map(|(was, now)| was.into_iter().zip(now)).flat_map(|(was, now)| moved(&was, &now)).collect();
    moved_message(moved, "entry", "leave id out for a new one, or in a graph give it one of its own")
}

/// Checks the names that the author of a new report has given. The numbers are those of the core.
pub(crate) fn check_names(report: &ReportInput) -> Result<()> {
    check_report(report)?;
    match of_report(report).find(|id| is_numbered(id, "s") || is_numbered(id, "i")) {
        Some(id) => Err(Error::Invalid(format!("ID_RESERVED: \"{id}\" has the form of the ids that AISlide gives; leave id out in a new report, or give a name such as costs"))),
        None => Ok(()),
    }
}

fn is_numbered(id: &str, front: &str) -> bool { id.strip_prefix(front).is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())) }

fn repeated(id: &str) -> Error { Error::Invalid(format!("ID_REPEATED: \"{id}\" is there twice; each section, item, metric and entry of a part has an id of its own in the whole report, and a new or copied one is given without id")) }

/// The start of a title or a label, which is enough to know it by.
fn start(text: &str) -> String {
    let (mut start, more): (String, _) = (text.chars().take(40).collect(), text.chars().nth(40).is_some());
    if more { start.push('…'); }
    start.replace(['\r', '\n'], " ")
}

/// An ID and what has it is called.
pub(crate) type Named<'a> = (&'a str, &'a str);

fn named((id, title): &Named<'_>) -> String { format!("{id} \"{}\"", start(title)) }

/// Sections for a message, without what they have. There can be hundreds of them, so only the first ones come with their titles.
pub(crate) fn titled(sections: &[Section]) -> String {
    sections.iter().enumerate().map(|(at, section)| if at < 8 { named(&(section.id.as_str(), section.title.as_str())) } else { section.id.clone() }).collect::<Vec<_>>().join(", ")
}

/// The sections of a report for a message, each with its items and metrics behind it: `s1 "Costs" (i2 "Rent", i3 "Power")`.
fn listed<'a>(sections: impl Iterator<Item = (Option<Named<'a>>, Vec<Named<'a>>)>) -> String {
    sections.filter(|(section, entries)| section.is_some() || !entries.is_empty()).map(|(section, entries)| {
        let entries = entries.iter().map(named).collect::<Vec<_>>().join(", ");
        match section.as_ref().map(named) { Some(section) if entries.is_empty() => section, Some(section) => format!("{section} ({entries})"), None => entries }
    }).collect::<Vec<_>>().join("; ")
}

/// Checks that the changed report has each ID of `known`, the report as it was, or that `remove` names it. A section that is named there takes the items, the metrics and
/// the entries of its part along that do not come back elsewhere. All others are new, and have no ID yet: `recognize` has given theirs to those that are surely former ones.
pub(crate) fn check_update(known: &ReportInput, report: &ReportInput, remove: &[String], gone: &Ids) -> Result<()> {
    check_report(report)?;
    let sections: BTreeSet<&String> = known.sections.iter().map(|section| &section.id).collect();
    let kinds: BTreeMap<&String, bool> = of_report(known).map(|id| (id, sections.contains(id))).collect();
    let all = || listed(known.sections.iter().map(|section| (Some((section.id.as_str(), section.title.as_str())), entries(section).map(|(id, label)| (id.as_str(), label)).collect())));
    let unknown = |id: &str| {
        if gone.gone(id) { return Error::Conflict(format!("ID_RETIRED: \"{id}\" was removed; leave id out for a new section, item or metric. Undo brings a removed one back with its id. The report has {}", all())); }
        Error::Invalid(format!("ID_UNKNOWN: the report has no \"{}\"; leave id out for a new section, item or metric. The report has {}", start(id), all()))
    };
    for section in &report.sections {
        for (id, is_section) in once((&section.id, true)).chain(entries(section).map(|(id, _)| (id, false))).filter(|(id, _)| !id.is_empty()) {
            match kinds.get(id) {
                None => return Err(unknown(id)),
                Some(known) if *known != is_section => return Err(Error::Invalid(format!("ID_KIND: \"{id}\" is the id of {} and stands at {}", if *known { "a section" } else { "an item or a metric" }, if is_section { "a section" } else { "an item or a metric" }))),
                Some(_) => {}
            }
        }
    }
    let (given, removed): (BTreeSet<&String>, BTreeSet<&String>) = (of_report(report).collect(), remove.iter().collect());
    for id in &removed {
        if !kinds.contains_key(id) { return Err(unknown(id)); }
        if given.contains(id) { return Err(Error::Invalid(format!("ID_REPEATED: \"{id}\" is in remove and in the report; leave one of the two out"))); }
    }
    let missing = |id: &String| !given.contains(id) && !removed.contains(id);
    let left = listed(known.sections.iter().map(|section| {
        let entries = if removed.contains(&section.id) { Vec::new() } else { entries(section).filter(|(id, _)| missing(id)).map(|(id, label)| (id.as_str(), label)).collect() };
        (missing(&section.id).then_some((section.id.as_str(), section.title.as_str())), entries)
    }));
    if left.is_empty() { return Ok(()); }
    Err(Error::Invalid(format!("IDS_MISSING: nothing was changed, for these ids are neither in the report, nor sure from its titles and labels, nor in remove: {left}. Give each to its section, item or metric, or name it in remove; a section in remove takes its items and metrics along. The report has {}", all())))
}

/// The report with an ID for each section, item, metric and entry that has none. The same report always gets the same ones: those of its slides are the ones of its sections, and
/// what a slide shows is called by them.
pub(crate) fn filled(report: &ReportInput) -> Result<Cow<'_, ReportInput>> {
    check_report(report)?;
    if !has_none(report) { return Ok(Cow::Borrowed(report)); }
    let mut report = report.clone();
    Ids::default().fill(&mut report, None, &[])?;
    Ok(Cow::Owned(report))
}

impl Ids {
    pub fn is_empty(&self) -> bool { self.last == 0 && self.retired.is_empty() }

    pub(crate) fn check(&self) -> Result<()> {
        if self.last > MAX_NUMBER || self.retired.len() > MAX_RETIRED { return Err(Error::Limit("record of the removed IDs".into())); }
        self.retired.iter().try_for_each(|id| valid_text(id, 80))
    }

    /// Whether `id`, which nothing has now, was or may have been that of something removed.
    pub(crate) fn gone(&self, id: &str) -> bool {
        number(id).map_or_else(|| self.retired.iter().any(|retired| retired == id), |number| number <= self.last)
    }

    /// Refuses `id` for a new slide if it is `gone`.
    pub(crate) fn refuse(&self, id: &str) -> Result<()> {
        if !self.gone(id) { return Ok(()); }
        let why = if number(id).is_some() { format!("the numbers up to s{} are used up by slides that were removed, or by the report or the parts of the slides", self.last) } else { "a slide that was removed had it, or a part of the report".into() };
        Err(Error::Conflict(format!("SLIDE_ID_RETIRED: slide ID {id} cannot be given to another slide: {why}, and what was said about that slide, such as review comments, would go to the new one. Choose another ID, or leave id out in edit_slides to get a new one. Undo brings a removed slide back with its ID")))
    }

    /// An ID that no slide of `deck` has or had.
    pub(crate) fn mint(&self, deck: &Deck) -> Result<String> {
        let top = deck.slides.iter().filter_map(|slide| number(&slide.id)).fold(self.last, u64::max);
        if top >= MAX_NUMBER { return Err(Error::Limit("no slide number is left; give the slide an id".into())); }
        Ok(format!("s{}", top + 1))
    }

    /// The same record with the IDs of `report` as well. A slide that is added is none of its sections, so it gets none of the IDs that this has.
    pub(crate) fn without_report(&self, report: Option<&ReportInput>) -> Self {
        let mut ids = self.clone();
        report.into_iter().flat_map(of_report).for_each(|id| ids.retire(id));
        ids
    }

    /// The highest number that is or was in a document: among its slides, in its report and in its parts.
    pub(crate) fn top(&self, deck: Option<&Deck>, report: Option<&ReportInput>, parts: &[PartInstance]) -> u64 {
        let (slides, drawn) = (deck.into_iter().flat_map(|deck| &deck.slides).map(|slide| &slide.id), of_parts(parts));
        slides.chain(report.into_iter().flat_map(of_report)).chain(&drawn).filter_map(|id| number(id)).fold(self.last, u64::max)
    }

    /// Gives an ID to each section, item, metric and entry of a part of a report that has none, in their order and above every number that is or was in the document.
    /// `deck` has its slides, if there are any yet, and `parts` its parts, unless these are drawn from this very report.
    pub(crate) fn fill(&self, report: &mut ReportInput, deck: Option<&Deck>, parts: &[PartInstance]) -> Result<()> {
        let mut top = self.top(deck, Some(&*report), parts);
        for (letter, id) in report.sections.iter_mut().flat_map(of_section).filter(|(_, id)| id.is_empty()) {
            if top >= MAX_NUMBER { return Err(Error::Limit("no number is left for the ids of the report".into())); }
            top += 1;
            *id = format!("{letter}{top}");
        }
        Ok(())
    }

    /// Takes in a report that somebody has written into the document in the place of the report `before`, and gives IDs to what has none. What `before` has as well stays what it
    /// is, and an ID that is gone is refused: the slides that came with the report have it too.
    pub(crate) fn adopt(&self, report: &mut ReportInput, before: Option<&ReportInput>, deck: &Deck, parts: &[PartInstance]) -> Result<()> {
        let known: BTreeSet<&String> = before.into_iter().flat_map(of_report).collect();
        if let Some(id) = of_report(report).find(|id| !known.contains(id) && self.gone(id)) {
            return Err(Error::Conflict(format!("ID_RETIRED: \"{id}\" was removed, or its number is used up in this document; leave id out for a new section, item or metric, and make a new document of a report that was compiled by itself. Undo brings a removed one back with its id")));
        }
        self.without_report(before).fill(report, Some(deck), parts)
    }

    pub(crate) fn retire(&mut self, id: &str) {
        if let Some(number) = number(id) { self.last = self.last.max(number); }
        else if !self.retired.iter().any(|retired| retired == id) { self.retired.push(id.to_owned()); }
        if self.retired.len() > MAX_RETIRED { self.retired.drain(..self.retired.len() - MAX_RETIRED); }
    }

    /// Takes in what became of the IDs `before`: those that neither the slides nor the report nor the parts have `now` are gone, and one that an undo or a redo has
    /// brought back is not.
    pub(crate) fn follow<'a>(&mut self, before: impl Iterator<Item = &'a String>, now: (&Deck, Option<&ReportInput>, &[PartInstance])) {
        let drawn = of_parts(now.2);
        let live: BTreeSet<&str> = now.0.slides.iter().map(|slide| &slide.id).chain(now.1.into_iter().flat_map(of_report)).chain(&drawn).map(String::as_str).collect();
        self.retired.retain(|id| !live.contains(id.as_str()));
        for id in before { if !live.contains(id.as_str()) { self.retire(id); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn deck(ids: &[&str]) -> Deck {
        let mut deck = crate::editing::create_plain("ids".into(), "IDs".into()).unwrap().deck;
        deck.slides = ids.iter().map(|id| { let mut slide = deck.slides[0].clone(); slide.id = (*id).into(); slide }).collect();
        deck
    }

    #[test]
    fn only_a_letter_and_a_plain_number_is_a_number() {
        for (id, expected) in [("s1", Some(1)), ("i12", Some(12)), ("s999999999", Some(MAX_NUMBER)), ("s1000000000", None), ("s", None), ("s0", None), ("s01", None), ("s+1", None), ("s1a", None), ("S1", None), ("slide-1", None), ("", None), ("s99999999999999999999999", None)] {
            assert_eq!(number(id), expected, "{id}");
        }
    }

    #[test]
    fn a_new_id_is_above_every_number_that_is_or_was() {
        let ids = Ids { last: 4, retired: vec!["cover".into()] };
        assert_eq!(ids.mint(&deck(&["slide-1", "s2"])).unwrap(), "s5");
        assert_eq!(ids.mint(&deck(&["s6", "i9", "s010"])).unwrap(), "s10");
        assert!(matches!(ids.mint(&deck(&["s999999999"])), Err(Error::Limit(_))));
    }

    #[test]
    fn the_oldest_names_leave_a_full_record_and_no_number_does() {
        let mut ids = Ids::default();
        ids.retire("s7");
        for index in 0..=MAX_RETIRED { ids.retire(&format!("name-{index}")); }
        ids.retire("name-5");
        assert_eq!((ids.retired.len(), ids.retired.first().unwrap().as_str(), ids.retired.last().unwrap().as_str()), (MAX_RETIRED, "name-1", "name-1024"));
        assert!(!ids.gone("name-0") && ids.gone("name-1") && ids.gone("s7") && ids.gone("i3") && !ids.gone("s8"));
        ids.check().unwrap();
        ids.retired.push("one more".into());
        assert!(matches!(ids.check(), Err(Error::Limit(_))));
    }

    #[test]
    fn a_slide_that_comes_back_is_not_gone() {
        let mut ids = Ids::default();
        ids.follow(["cover".to_owned(), "s2".to_owned(), "end".to_owned()].iter(), (&deck(&["s2"]), None, &[]));
        assert_eq!(ids, Ids { last: 0, retired: vec!["cover".into(), "end".into()] });
        ids.follow(["s2".to_owned()].iter(), (&deck(&["cover"]), None, &[]));
        assert_eq!(ids, Ids { last: 2, retired: vec!["end".into()] });
        ids.follow(["s2".to_owned(), "i3".to_owned()].iter(), (&deck(&["cover"]), Some(&report(json!([{"id": "end", "items": [{"id": "s2"}]}]))), &[]));
        assert_eq!(ids, Ids { last: 3, retired: Vec::new() });
    }

    /// A report with these sections, of which only what is about IDs is given.
    fn report(sections: Value) -> ReportInput {
        let named = |value: &Value, name: &str| { let mut value = value.clone(); if value.get(name).is_none() { value[name] = json!("Any"); } value };
        let sections: Vec<Value> = sections.as_array().unwrap().iter().map(|section| {
            let mut section = named(section, "title");
            section["layout"] = json!("columns");
            for list in ["items", "metrics"] {
                if let Some(entries) = section[list].as_array().map(|entries| entries.iter().map(|entry| if list == "items" { named(entry, "label") } else { named(&named(entry, "label"), "value") }).collect::<Vec<_>>()) { section[list] = json!(entries); }
                else { section.as_object_mut().unwrap().remove(list); }
            }
            section
        }).collect();
        serde_json::from_value(json!({"title": "Synthetic", "subtitle": "", "period": "", "source": "", "sections": sections})).unwrap()
    }

    fn given(report: &ReportInput) -> String { of_report(report).map(String::as_str).collect::<Vec<_>>().join(" ") }

    #[test]
    fn a_report_gets_ids_where_it_has_none() {
        let mut new = report(json!([{"items": [{}, {"id": "rent"}, {}]}, {"id": "costs", "metrics": [{}, {}]}, {}]));
        check_names(&new).unwrap();
        Ids::default().fill(&mut new, None, &[]).unwrap();
        assert_eq!(given(&new), "s1 i2 rent i3 costs i4 i5 s6");
        check_report(&new).unwrap();
        // Above the numbers of slides, of what the report has and of what is gone.
        for (last, slide, expected) in [(0, "slide-1", "s8 i7 i9"), (20, "slide-1", "s21 i7 i22"), (0, "s30", "s31 i7 i32")] {
            let mut changed = report(json!([{"items": [{"id": "i7"}, {}]}]));
            Ids { last, retired: Vec::new() }.fill(&mut changed, Some(&deck(&[slide])), &[]).unwrap();
            assert_eq!(given(&changed), expected, "{last} {slide}");
        }
        assert!(matches!(Ids { last: MAX_NUMBER, retired: Vec::new() }.fill(&mut report(json!([{}])), None, &[]), Err(Error::Limit(_))));
    }


    #[test]
    fn a_name_is_no_number_and_is_there_once() {
        for id in ["costs", "q4-2026", "s", "s12a", "i-1", "slides", "tools", "a".repeat(16).as_str()] { check_names(&report(json!([{"id": id}]))).unwrap(); }
        for (id, code) in [("s1", "ID_RESERVED"), ("i12", "ID_RESERVED"), ("s007", "ID_RESERVED"), ("Costs", "ID_INVALID"), ("1st", "ID_INVALID"), ("-a", "ID_INVALID"), ("a b", "ID_INVALID"), ("費用", "ID_INVALID"), ("slide-2", "ID_INVALID"), ("a".repeat(17).as_str(), "ID_INVALID"), ("to", "ID_INVALID")] {
            for sections in [json!([{"id": id}]), json!([{"items": [{"id": id}]}]), json!([{"metrics": [{"id": id}]}])] {
                let error = check_names(&report(sections)).unwrap_err().to_string();
                assert!(error.contains(code), "{id}: {error}");
            }
        }
        // What the elements of a slide are called says nothing against an ID.
        for sections in [json!([{"id": "metric"}]), json!([{"id": "data", "items": [{"id": "title"}]}]), json!([{"metrics": [{"id": "metric"}]}])] { check_names(&report(sections)).unwrap(); }
        // What the core has given comes back with a compiled report.
        check_report(&report(json!([{"id": "s1", "items": [{"id": "i2"}]}]))).unwrap();
        for sections in [json!([{"id": "costs"}, {"id": "costs"}]), json!([{"id": "costs", "items": [{"id": "costs"}]}]), json!([{"items": [{"id": "rent"}]}, {"metrics": [{"id": "rent"}]}])] {
            assert!(check_report(&report(sections)).unwrap_err().to_string().contains("ID_REPEATED"));
        }
    }

    #[test]
    fn a_changed_report_has_every_id_or_says_that_it_goes() {
        let known = report(json!([{"id": "s1", "title": "Costs", "items": [{"id": "i2", "label": "Rent"}, {"id": "i3", "label": "Power"}]}, {"id": "s4", "title": "Risks", "metrics": [{"id": "i5", "label": "Open"}]}]));
        let gone = Ids { last: 9, retired: vec!["plan".into()] };
        let all = "s1 \"Costs\" (i2 \"Rent\", i3 \"Power\"); s4 \"Risks\" (i5 \"Open\")";
        let none: &[&str] = &[];
        for (sections, remove, expected) in [
            // In another order, in another section, and with new ones.
            (json!([{"id": "s4", "items": [{"id": "i3"}, {}], "metrics": [{"id": "i5"}]}, {}, {"id": "s1", "items": [{"id": "i2"}]}]), none, none),
            // A section takes its items along, except for one that comes back elsewhere.
            (json!([{"id": "s4", "items": [{"id": "i2"}], "metrics": [{"id": "i5"}]}]), &["s1"], &[]), (json!([{"id": "s1"}]), &["i2", "i3", "s4"], &[]),
            (json!([{"id": "s1", "items": [{"id": "i2"}]}, {}]), &[], &["IDS_MISSING", "nor in remove: i3 \"Power\"; s4 \"Risks\" (i5 \"Open\"). Give each", all]),
            (json!([{"id": "s1", "items": [{"id": "i2"}, {"id": "i3"}]}, {"id": "s4"}]), &[], &["IDS_MISSING", "nor in remove: i5 \"Open\". Give each", all]),
            (json!([{"id": "s1", "items": [{"id": "i8"}]}]), &[], &["ID_RETIRED: \"i8\" was removed", "Undo", all]), (json!([{"id": "plan"}]), &[], &["ID_RETIRED", all]),
            (json!([{"id": "s12"}]), &[], &["ID_UNKNOWN", all]), (json!([{"id": "cost"}]), &[], &["ID_UNKNOWN: the report has no \"cost\"", all]), (json!([]), &["s1", "s7"], &["ID_RETIRED: \"s7\""]),
            (json!([{"id": "s1", "items": [{"id": "i2"}, {"id": "i2"}]}]), &[], &["ID_REPEATED: \"i2\" is there twice"]), (json!([{"id": "s1"}]), &["s1"], &["ID_REPEATED: \"s1\" is in remove and in the report"]),
            (json!([{"id": "i2"}]), &[], &["ID_KIND: \"i2\" is the id of an item or a metric and stands at a section"]), (json!([{"items": [{"id": "s1"}]}]), &[], &["ID_KIND"]),
        ] {
            let remove: Vec<String> = remove.iter().map(|id| (*id).to_owned()).collect();
            let answer = check_update(&known, &report(sections.clone()), &remove, &gone).err().map(|error| error.to_string());
            assert_eq!(answer.is_none(), expected.is_empty(), "{sections}: {answer:?}");
            for words in expected { assert!(answer.as_ref().unwrap().contains(*words), "{sections}: {words}: {answer:?}"); }
        }
    }

    /// Sections written as `s2#columns/Costs|i3#Rent=800|Power=270`: the ID, if there is one, the layout and the title, and its items. An entry with `!` is a line of the body.
    fn outline(sections: &[&str]) -> ReportInput {
        let id = |text: &str| text.split_once('#').map_or((String::new(), text.to_owned()), |(id, text)| (id.to_owned(), text.to_owned()));
        let sections: Vec<Value> = sections.iter().map(|section| {
            let mut entries = section.split('|');
            let (own, name) = id(entries.next().unwrap());
            let (layout, title) = name.split_once('/').unwrap();
            let (body, items): (Vec<&str>, Vec<&str>) = entries.partition(|entry| entry.starts_with('!'));
            let items: Vec<Value> = items.into_iter().map(|entry| { let (id, entry) = id(entry); let (label, detail) = entry.split_once('=').unwrap_or((&entry, "")); json!({"id": id, "label": label, "detail": detail}) }).collect();
            json!({"id": own, "layout": layout, "title": title, "body": body, "items": items})
        }).collect();
        serde_json::from_value(json!({"title": "Synthetic", "subtitle": "", "period": "", "source": "", "sections": sections})).unwrap()
    }

    #[test]
    fn what_comes_back_without_its_id_gets_it_only_where_nothing_else_can_be_meant() {
        const COSTS: &str = "s2#columns/Costs|i3#Rent=800|i4#Power=270|i5#Water=90";
        const PHASES: &str = "s1#process/Way|i2#Phase 1=Design the form|i3#Phase 2=Check it|i4#Phase 3=Send it";
        let plan = ["s1#cover/Plan", COSTS, "s6#statement/Team|!Five people"];
        for (what, known, now, remove, expected) in [
            ("nothing changed", &plan[..], &["cover/Plan", "columns/Costs|Rent=800|Power=270|Water=90", "statement/Team|!Five people"][..], "", "s1 s2 i3 i4 i5 s6"),
            ("a value, a title of the cover and one of a slide that says the same", &plan, &["cover/Plan for 2027", "columns/Costs|Rent=800|Power=280|Water=90", "statement/Our team|!Five people"], "", "s1 s2 i3 i4 i5 s6"),
            ("a title and one value", &plan, &["cover/Plan", "columns/Costs per month|Rent=800|Power=280|Water=90", "statement/Team|!Six people"], "", "s1 s2 i3 i4 i5 s6"),
            ("all in another order", &plan, &["statement/Team|!Six people", "columns/Costs|Water=90|Rent=850|Power=270", "cover/Plan"], "", "s6 s2 i5 i3 i4 s1"),
            ("another title of the cover and one more slide behind it", &plan, &["cover/Plan for 2027", "section/Why", "columns/Costs|Rent=800|Power=270|Water=90", "statement/Team|!Five people"], "", "s1 - s2 i3 i4 i5 s6"),
            ("one of two covers", &["s1#cover/Plan", "s2#statement/Team|!Five people", "s3#cover/Sales", "s4#statement/Offices|!Two of them"], &["cover/Plan", "statement/Team|!Five people", "cover/Laws", "statement/Offices|!Two of them"], "", "s1 s2 - s4"),
            ("another slide at the place of one", &plan, &["cover/Plan", "columns/Offices|North=May|South=June", "statement/Risks|!Prices rise"], "", "s1 - - - -"),
            ("other titles for two neighbours", &plan, &["cover/Plan", "columns/Prices|Rent=800|Power=270|Water=90", "statement/Our team|!Five people"], "", "s1 - - - - -"),
            ("another layout at the same place", &plan, &["cover/Plan", "process/Costs|Rent=800|Power=270|Water=90", "statement/Team|!Five people"], "", "s1 s2 i3 i4 i5 s6"),
            ("another layout and another place", &plan, &["cover/Plan", "statement/Team|!Five people", "process/Costs|Rent=800|Power=270|Water=90"], "", "s1 s6 - - - -"),
            ("a copy of a slide", &plan, &["cover/Plan", "statement/Team|!Five people", "statement/Team|!Five people", "columns/Costs|Rent=800|Power=270|Water=90"], "", "s1 - - s2 i3 i4 i5"),
            ("one more", &[COSTS], &["columns/Costs|Rent=800|Heat=60|Power=270|Water=90"], "", "s2 i3 - i4 i5"),
            ("one less", &[COSTS], &["columns/Costs|Rent=800|Water=90"], "", "s2 i3 i5"),
            ("another label", &[COSTS], &["columns/Costs|Rent=800|Electricity=270|Water=90"], "", "s2 i3 i4 i5"),
            ("another label and another value", &[COSTS], &["columns/Costs|Rent=800|Heat=60|Water=90"], "", "s2 i3 - i5"),
            ("another label where all say the same", &["s1#columns/Tasks|i2#Ask=open|i3#Check=Open now|i4#Send=Open now"], &["columns/Tasks|Ask=open|Decide=Open now|Send=Open now"], "", "s1 i2 - i4"),
            ("two other labels side by side", &[COSTS], &["columns/Costs|Rent=800|Electricity=270|Tap water=90"], "", "s2 i3 - -"),
            ("another label at another place", &[COSTS], &["columns/Costs|Electricity=270|Rent=800|Water=90"], "", "s2 - i3 i5"),
            ("an item in another section", &plan, &["cover/Plan", "columns/Costs|Rent=800|Power=270", "statement/Team|!Five people|Water=90"], "", "s1 s2 i3 i4 s6 -"),
            ("a label that says nothing else", &["s1#columns/Steps|i2#Ask|i3#Approve"], &["columns/Steps|Ask|Decide"], "", "s1 i2 -"),
            ("two with the same label", &["s1#columns/Rent|i2#Rent=800|i3#Rent=900"], &["columns/Rent|Rent=800|Rent=900"], "", "s1 i2 i3"),
            ("two with the same label, one with another value", &["s1#columns/Rent|i2#Rent=800|i3#Rent=900"], &["columns/Rent|Rent=800|Rent=950"], "", "s1 i2 i3"),
            ("two with the same label, one of which now says what the other said", &["s1#columns/Rent|i2#Rent=800|i3#Rent=900"], &["columns/Rent|Rent=900|Rent=950"], "", "s1 i3 -"),
            ("two with the same label and other values", &["s1#columns/Rent|i2#Rent=800|i3#Rent=900"], &["columns/Rent|Rent=850|Rent=950"], "", "s1 - -"),
            ("two that say the same", &["s1#columns/Rent|i2#Rent=800|i3#Rent=800"], &["columns/Rent|Rent=800|Rent=800"], "", "s1 i2 i3"),
            ("one of two that say the same", &["s1#columns/Rent|i2#Rent=800|i3#Rent=800"], &["columns/Rent|Rent=800"], "", "s1 -"),
            // With numbers as names one more in front, one less or another order gives the names to others.
            ("a number in front", &[PHASES], &["process/Way|Phase 1=Ask the users|Phase 2=Design the form|Phase 3=Check it|Phase 4=Send it"], "", "s1 - - - -"),
            ("a number in front, and other words for one", &[PHASES], &["process/Way|Phase 1=Ask the users|Phase 2=Design a form|Phase 3=Check it|Phase 4=Send it"], "", "s1 - - - -"),
            ("a number in front, with the ID of the one behind it", &[PHASES], &["process/Way|Phase 1=Ask the users|i2#Phase 2=Design the form|Phase 3=Check it|Phase 4=Send it"], "", "s1 - i2 - -"),
            ("a number less", &[PHASES], &["process/Way|Phase 1=Design the form|Phase 2=Send it"], "", "s1 i2 -"),
            ("a number less that is to go", &[PHASES], &["process/Way|Phase 1=Design the form|Phase 2=Send it"], "i3", "s1 i2 i4"),
            ("a number less, and the ID of what is left is to go", &[PHASES], &["process/Way|Phase 1=Design the form|Phase 2=Send it"], "i4", "s1 i2 -"),
            ("numbers in another order", &[PHASES], &["process/Way|Phase 1=Send it|Phase 2=Design the form|Phase 3=Check it"], "", "s1 - - -"),
            ("the next numbers", &[PHASES], &["process/Way|Phase 2=Design the form|Phase 3=Check it|Phase 4=Send it"], "", "s1 - - -"),
            ("other words for a number", &[PHASES], &["process/Way|Phase 1=Ask and design|Phase 2=Check it|Phase 3=Send it"], "", "s1 i2 i3 i4"),
            ("a number in front of slides", &["s1#statement/Step 1|!Design the form", "s2#statement/Step 2|!Send it"], &["statement/Step 1|!Ask the users", "statement/Step 2|!Design the form", "statement/Step 3|!Send it"], "", "- - -"),
            ("a value that another one had", &["s1#columns/Tasks|i2#Form=open|i3#Portal=done"], &["columns/Tasks|Form=done|Portal=done"], "", "s1 i2 i3"),
            // Small letters are words as well.
            ("another label and another small word", &["s1#columns/Tasks|i2#Hire a lead=approved|i3#Sell the van=rejected"], &["columns/Tasks|Hire a lead=approved|Rent a hall=planned"], "", "s1 i2 -"),
            ("another label of a small word", &["s1#columns/Tasks|i2#Check=automatically|i3#Send=daily"], &["columns/Tasks|Verify=automatically|Send=daily"], "", "s1 i2 i3"),
            // Whoever gives IDs leaves out that of a new one, so its place tells nothing there. The other lists are read as before.
            ("another label beside IDs", &[COSTS], &["columns/Costs|i3#Rent=800|Electricity=270|i5#Water=90"], "", "s2 i3 - i5"),
            ("the same label beside IDs", &[COSTS], &["columns/Costs|i3#Rent=800|Power=280|i5#Water=90"], "", "s2 i3 i4 i5"),
            ("a label whose ID another one has", &[COSTS], &["columns/Costs|i4#Rent=800|Power=270|i5#Water=90"], "", "s2 i4 - i5"),
            ("another title beside an ID", &plan, &["cover/Plan", "s2#columns/Costs|Rent=800|Electricity=270|Water=90", "statement/Our team|!Five people"], "", "s1 s2 i3 i4 i5 -"),
            // What is to go comes back as a new one.
            ("an item that is to go", &[COSTS], &["columns/Costs|Rent=800|Power=270|Water=90"], "i4", "s2 i3 - i5"),
            ("a section that is to go", &plan, &["cover/Plan", "columns/Costs|Rent=800|Power=270|Water=90", "statement/Team|!Five people"], "s2", "s1 - - - - s6"),
            ("the first of two with the same label is to go", &["s1#columns/Rent|i2#Rent=800|i3#Rent=900"], &["columns/Rent|Rent=950"], "i2", "s1 i3"),
        ] {
            let (known, mut report) = (outline(known), outline(now));
            let remove: Vec<String> = remove.split_whitespace().map(str::to_owned).collect();
            let given: Vec<String> = of_report(&report).cloned().collect();
            let adopted = recognize(&known, &mut report, &remove).unwrap();
            let shown: Vec<&str> = report.sections.iter().flat_map(|section| once(&section.id).chain(entries(section).map(|(id, _)| id))).map(|id| if id.is_empty() { "-" } else { id }).collect();
            assert_eq!(shown.join(" "), expected, "{what}");
            assert_eq!(adopted, of_report(&report).filter(|id| !given.contains(id)).cloned().collect::<Vec<_>>(), "{what}");
        }
        // What is not sure is named, and nothing else.
        let mut report = outline(&["cover/Plan", "columns/Costs|Rent=800|Heat=60|Water=90", "statement/Team|!Five people"]);
        recognize(&outline(&plan), &mut report, &[]).unwrap();
        let error = check_update(&outline(&plan), &report, &[], &Ids::default()).unwrap_err().to_string();
        assert!(error.contains("nor in remove: i4 \"Power\". Give"), "{error}");
    }

    #[test]
    fn an_icon_a_time_a_source_and_notes_do_not_tell_what_an_entry_is() {
        let icon = |name: &str| json!({"base64": name, "mime_type": "image/png"});
        let [red, blue] = [icon("QUJD"), icon("REVG")];
        let item = |label: &str, detail: &str, date: &str, icon: &Value| json!({"label": label, "detail": detail, "date": date, "icon": icon});
        let metric = |label: &str, value: &str| json!({"label": label, "value": value, "detail": "Compared with 2026", "icon": red});
        let slide = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text], "source": "Synthetic", "notes": "Say it slowly.", "image": {"base64": "QUJD", "mime_type": "image/png", "alt": ""}});
        let (hire, desks, late) = (item("Hire a lead", "By the board", "May", &red), item("Buy desks", "By the office", "June", &blue), item("Buy desks", "By the office", "May", &red));
        let closing = |first: Value, second: &Value| json!([{"title": "Next", "layout": "closing", "items": [first, second]}]);
        let numbers = |first: Value| json!([{"title": "Year", "layout": "metrics", "metrics": [first, {"label": "Sites", "value": "12"}]}]);
        for (what, was, now, expected) in [
            ("another task at the same time", closing(hire.clone(), &desks), closing(item("Sell the van", "By the garage", "May", &red), &desks), "s1 - i3"),
            ("another label only", closing(hire.clone(), &late), closing(item("Employ a lead", "By the board", "May", &red), &late), "s1 i2 i3"),
            ("another label and another time", closing(hire.clone(), &desks), closing(item("Audit", "By the board", "July", &red), &desks), "s1 - i3"),
            ("nothing but a time", closing(item("Hire a lead", "", "May", &red), &desks), closing(item("Sell the van", "", "May", &red), &desks), "s1 - i3"),
            ("times that stay where they are", json!([{"title": "Year", "layout": "timeline", "items": [item("Q1", "Plan it", "January", &red), item("Q2", "Run it", "April", &red)]}]),
                json!([{"title": "Year", "layout": "timeline", "items": [item("Q1", "Ask first", "January", &red), item("Q2", "Plan it", "April", &red), item("Q3", "Run it", "July", &red)]}]), "s1 - - -"),
            ("another number beside the same words", numbers(metric("Sales", "1280")), numbers(metric("Staff", "35")), "s1 - i3"),
            ("another label of a number", numbers(metric("Sales", "1280")), numbers(metric("Turnover", "1280")), "s1 i2 i3"),
            ("another statement", json!([slide("We win", "growth")]), json!([slide("Costs rise", "shrinkage")]), "-"), ("another title of a statement", json!([slide("We win", "growth")]), json!([slide("We grow", "growth")]), "s1"),
        ] {
            let read = |sections: Value| -> ReportInput { serde_json::from_value(json!({"title": "Synthetic", "subtitle": "", "period": "", "source": "", "sections": sections})).unwrap() };
            let (known, mut report) = (filled(&read(was)).unwrap().into_owned(), read(now));
            recognize(&known, &mut report, &[]).unwrap();
            let shown: Vec<&str> = report.sections.iter().flat_map(|section| once(&section.id).chain(entries(section).map(|(id, _)| id))).map(|id| if id.is_empty() { "-" } else { id }).collect();
            assert_eq!(shown.join(" "), expected, "{what}");
        }
    }

    #[test]
    fn a_diagram_and_a_chart_are_the_same_by_their_words_and_not_by_their_look() {
        let with = |title: &str, fields: Value| {
            let mut section = json!({"id": "", "title": title, "layout": "diagram"});
            section.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
            let mut report = report(json!([]));
            report.sections = vec![serde_json::from_value(section).unwrap()];
            report
        };
        let graph = |labels: [&str; 3]| { let nodes: Vec<Value> = labels.iter().enumerate().map(|(at, label)| json!({"id": format!("n{at}"), "label": label})).collect(); json!({"graph": {"nodes": nodes, "edges": [{"id": "e", "source": "n0", "target": "n1"}]}}) };
        let chart = |name: &str, values: [u32; 4]| json!({"layout": "chart", "chart": {"kind": "column", "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{"name": name, "values": values}]}});
        let picture = |alt: &str, base64: &str| json!({"layout": "image", "image": {"base64": base64, "mime_type": "image/png", "alt": alt}});
        for (what, was, now, expected) in [
            ("a graph", graph(["Ask", "Check", "Answer"]), graph(["Ask", "Check", "Answer"]), true), ("another graph", graph(["Ask", "Check", "Answer"]), graph(["Order", "Pack", "Send"]), false),
            ("a chart with one other value", chart("Sales", [10, 12, 15, 20]), chart("Sales", [10, 12, 15, 21]), true), ("another chart of the same quarters", chart("Sales", [10, 12, 15, 20]), chart("Costs", [8, 9, 11, 13]), false),
            ("a picture", picture("The form", "QUJD"), picture("The form", "QUJD"), true), ("another picture", picture("The form", "QUJD"), picture("The office", "REVG"), false),
            ("nothing but a title", json!({"layout": "section"}), json!({"layout": "section"}), false),
        ] {
            let (mut known, mut report) = (with("As it was", was), with("As it is", now));
            known.sections[0].id = "s1".into();
            assert_eq!(recognize(&known, &mut report, &[]).unwrap(), if expected { vec!["s1"] } else { Vec::new() }, "{what}");
        }
    }

    #[test]
    fn a_report_from_elsewhere_gets_no_id_that_is_gone() {
        let ids = Ids { last: 6, retired: vec!["plan".into()] };
        let before = report(json!([{"id": "s1", "items": [{"id": "i2"}]}, {"id": "costs"}]));
        let mut other = report(json!([{"id": "s1", "items": [{"id": "i2"}, {}]}, {"id": "costs"}, {"id": "s8"}, {}]));
        ids.adopt(&mut other, Some(&before), &deck(&["slide-1"]), &[]).unwrap();
        assert_eq!(given(&other), "s1 i2 i9 costs s8 s10");
        for sections in [json!([{"id": "plan"}]), json!([{"id": "s4"}]), json!([{"id": "s1", "items": [{"id": "i3"}]}])] {
            assert!(ids.adopt(&mut report(sections.clone()), Some(&before), &deck(&[]), &[]).unwrap_err().to_string().contains("ID_RETIRED"), "{sections}");
        }
    }

    /// An agenda with these labels and ids, written as `i1:Plan`, or `Plan` for one without.
    fn agenda(entries: &str) -> PartData {
        let items: Vec<Value> = entries.split_whitespace().map(|entry| match entry.split_once(':') { Some((id, label)) => json!({"id": id, "label": label}), None => json!({"label": entry}) }).collect();
        serde_json::from_value(json!({"kind": "agenda", "items": items})).unwrap()
    }

    fn drawn(data: &PartData) -> String { of_data(data).into_iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(" ") }

    /// The part with these entries on a slide.
    fn part(entries: &str) -> PartInstance {
        serde_json::from_value(json!({"slide_id": "slide-1", "element_id": "plan", "render_sha256": "", "spec": {"version": 1, "preset": "list/agenda", "title": "", "data": agenda(entries)}})).unwrap()
    }

    #[test]
    fn an_entry_of_a_part_keeps_its_id_as_long_as_it_can_be_known() {
        let settle = |known: &str, now: &str, reported: &[&str]| {
            let mut data = agenda(now);
            settle_part(&mut data, Some(&agenda(known)), 9, &reported.iter().map(|id| (*id).to_owned()).collect()).map(|notes| (drawn(&data), notes)).map_err(|error| error.to_string())
        };
        let codes = |notes: &[(&'static str, String)]| notes.iter().map(|(code, _)| *code).collect::<Vec<_>>();
        for (known, now, expected, said) in [
            ("i1:Plan i2:Risks", "Costs i1:Plan i2:Risks", "i10 i1 i2", &[][..]), ("i1:Plan i2:Risks", "i1:Plan i2:Dangers", "i1 i2", &[]),
            // Without ids an entry is known by its words, wherever it stands.
            ("i1:Plan i2:Risks", "Risks Plan", "i2 i1", &[]), ("i1:Plan i2:Risks", "Plan Dangers", "i1 i10", &["PART_ENTRIES_NEW"]), ("i1:Plan i2:Risks i3:Costs", "Plan Costs", "i1 i3", &[]),
            // Of two that say the same it is known only where there are two again.
            ("i1:Plan i2:Plan", "Plan Plan", "i1 i2", &[]), ("i1:Plan i2:Plan i3:Costs", "Plan i3:Costs", "i10 i3", &["PART_ENTRIES_NEW"]),
            // The numbers of a definition from elsewhere count from 1, and new ones are above them.
            ("Plan Risks", "Costs i1:Plan i2:Risks", "i10 i1 i2", &[]), ("Plan i20:Risks", "Costs i21:Plan i20:Risks", "i22 i21 i20", &[]),
            // Counted anew, the second one has the id of the first.
            ("i1:Plan i2:Risks", "i1:Costs i2:Plan Risks", "i1 i2 i10", &["PART_ENTRY_IDS_MOVED"]),
        ] {
            let (ids, notes) = settle(known, now, &[]).unwrap();
            assert_eq!((ids.as_str(), codes(&notes).as_slice()), (expected, said), "{known} -> {now}: {notes:?}");
        }
        let (_, notes) = settle("i1:Plan i2:Risks", "Plan Dangers", &[]).unwrap();
        assert!(notes[0].1.contains("i2 \"Risks\". New are: i10 \"Dangers\""), "{notes:?}");
        let (_, notes) = settle("i1:Plan i2:Risks", "i1:Costs i2:Plan Risks", &[]).unwrap();
        assert!(notes[0].1.contains("'Plan' was i1 and is i2, 'Risks' was i2 and is i10"), "{notes:?}");
        for (now, code) in [("i9:Plan", "ID_UNKNOWN: the part has no entry \"i9\""), ("i2:Plan i2:Risks", "ID_REPEATED"), ("to:Plan Risks", "ID_INVALID"), ("aaaaaaaaaaaaaaaaa:Plan Risks", "ID_INVALID")] {
            let error = settle("i1:Plan i2:Risks", now, &[]).unwrap_err();
            assert!(error.contains(code), "{now}: {error}");
        }
        // What the report has is not replaced on the slide alone. One more and one less are.
        let error = settle("i1:Plan i2:Risks", "Plan Dangers", &["i1", "i2"]).unwrap_err();
        assert!(error.contains("IDS_MISSING") && error.contains("not in the part: i2 \"Risks\". Give") && error.contains("update_report"), "{error}");
        for now in ["Plan", "Plan Risks Costs", "i1:Plan i2:Dangers"] { settle("i1:Plan i2:Risks", now, &["i1", "i2"]).unwrap(); }
        // A part of another kind has none of the entries.
        let mut other: PartData = serde_json::from_value(json!({"kind": "items", "items": [{"label": "Plan"}, {"label": "Risks"}]})).unwrap();
        let mut change = |reported: &[&str]| settle_part(&mut other, Some(&agenda("i1:Plan i2:Risks")), 9, &reported.iter().map(|id| (*id).to_owned()).collect()).map_err(|error| error.to_string());
        assert_eq!(change(&["i7"]), Ok(Vec::new()));
        let error = change(&["i2", "i7"]).unwrap_err();
        assert!(error.contains("IDS_MISSING") && error.contains("not in the part: i2 \"Risks\". Give"), "{error}");
    }

    #[test]
    fn a_new_part_counts_on_from_all_numbers() {
        let mut data = agenda("i7:Plan rent:Rent Costs");
        unnumber(&mut data);
        assert_eq!(drawn(&data), " rent ");
        let parts = [part("i3:Plan i12:Risks")];
        assert_eq!(Ids { last: 4, retired: Vec::new() }.top(Some(&deck(&["s6"])), Some(&report(json!([{"id": "s1", "items": [{"id": "i8"}]}]))), &parts), 12);
        settle_part(&mut data, None, 12, &BTreeSet::new()).unwrap();
        assert_eq!(drawn(&data), "i13 rent i14");
        let mut parts = [agenda("Plan Risks"), agenda("Costs")];
        fill_parts(["cover".to_owned(), "s2".to_owned()].iter(), parts.iter_mut()).unwrap();
        assert_eq!(parts.each_ref().map(drawn), ["i3 i4", "i5"]);
        assert!(matches!(fill_part(&mut agenda("Plan"), MAX_NUMBER), Err(Error::Limit(_))));
    }

    #[test]
    fn the_number_of_an_entry_that_is_gone_is_used_up() {
        let mut ids = Ids::default();
        ids.follow([].iter(), (&deck(&["slide-1"]), None, &[part("i1:Plan i2:Risks")]));
        assert_eq!(ids, Ids::default());
        ids.follow(["i1".to_owned(), "i2".to_owned()].iter(), (&deck(&["slide-1"]), None, &[part("i1:Plan")]));
        assert_eq!(ids, Ids { last: 2, retired: Vec::new() });
        assert_eq!(of_parts(&[part("i1:Plan rent:Rent")]), ["i1"]);
        // Without IDs the entries have the numbers that they are drawn with.
        assert_eq!(of_parts(&[part("Plan Risks"), part("Plan i4:Risks rent:Rent Costs")]), ["i1", "i2", "i5", "i4", "i6"]);
        let mut ids = Ids::default();
        ids.follow(of_parts(&[part("Plan Risks Costs")]).iter(), (&deck(&["slide-1"]), None, &[part("i1:Plan i2:Risks")]));
        assert_eq!(ids, Ids { last: 3, retired: Vec::new() });
    }

    #[test]
    fn the_entries_of_a_part_in_a_report_count_as_its_items() {
        let with = |entries: &str| {
            let mut report = report(json!([{"id": "s1", "title": "Costs"}]));
            report.sections[0].part = Some(serde_json::from_value(json!({"preset": "list/agenda", "data": agenda(entries)})).unwrap());
            report
        };
        assert_eq!(given(&filled(&with("Rent Power")).unwrap()), "s1 i2 i3");
        assert!(check_names(&with("i2:Rent Power")).unwrap_err().to_string().contains("ID_RESERVED"));
        let (known, gone) = (with("i2:Rent i3:Power"), Ids::default());
        let error = check_update(&known, &with("i2:Rent Heat"), &[], &gone).unwrap_err().to_string();
        assert!(error.contains("IDS_MISSING") && error.contains("nor in remove: i3 \"Power\". Give each"), "{error}");
        check_update(&known, &with("i2:Rent Heat"), &["i3".to_owned()], &gone).unwrap();
        assert!(moved_in_report(&known, &with("i2:Rent i3:Heat")).is_none());
        assert!(moved_in_report(&known, &with("i2:Heat i3:Rent")).unwrap().contains("'Rent' was i2 and is i3"));
        // The nodes of a graph have names that its author gives. A node and an edge with the same words are two things.
        let graph = |nodes: &str| {
            let mut report = report(json!([{"id": "s1", "title": "Costs"}]));
            let nodes: Vec<Value> = nodes.split(' ').map(|node| { let (id, label) = node.split_once(':').unwrap(); json!({"id": id, "label": label}) }).collect();
            report.sections[0].graph = Some(serde_json::from_value(json!({"nodes": nodes, "edges": [{"id": "e", "source": "n1", "target": "n2", "label": "Rent"}]})).unwrap());
            report
        };
        assert!(moved_in_report(&graph("n1:Rent n2:Power"), &graph("n1:Heat n2:Power")).is_none());
        assert!(moved_in_report(&graph("n1:Rent n2:Power"), &graph("n1:People n2:Rent n3:Power")).unwrap().contains("'Rent' was n1 and is n2"));
    }
}
