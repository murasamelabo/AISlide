//! Which IDs a document can still give to its slides, to the sections, items and metrics of its report and to the entries of its parts. What is said about one of
//! them elsewhere, such as a review comment, names it by its ID, so the ID of something that went never becomes that of another thing.
use crate::{model::{Deck, valid_text}, parts::{state::PartInstance, PartData}, report::{ReportInput, Section}, Error, Result};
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

/// Settles the IDs of the entries of a part before it is drawn, in the place of the part `known` if there is one, and says with a code what became of those that this has.
/// An entry that comes back without its ID is known by its words alone, so one with other words is a new one, above `top`. Neither it nor a part of another kind can take the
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
    let (words, before) = (said(data)?, said(&known)?);
    let free: Vec<usize> = (0..was.len()).filter(|at| ids.iter().all(|id| id.as_str() != was[*at].0)).collect();
    let bare: Vec<usize> = (0..ids.len()).filter(|at| ids[*at].is_empty()).collect();
    for (at, own) in bare.iter().map(|at| (at, &words[*at])) {
        // Of several that say the same nobody can say which one is gone.
        let [alike, others] = [(&bare, &words), (&free, &before)].map(|(list, words)| list.iter().copied().filter(|other| words[*other] == *own).collect::<Vec<usize>>());
        if alike.len() == others.len() { if let Some(place) = alike.iter().position(|other| other == at) { ids[*at] = was[others[place]].0.to_owned(); } }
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
/// the entries of its part along that do not come back elsewhere. All others are new, and have no ID yet.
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
    Err(Error::Invalid(format!("IDS_MISSING: nothing was changed, for these ids are neither in the report nor in remove: {left}. Give each of them back with its section, item or metric, or name it in remove; a section in remove takes its items and metrics along. The report has {}", all())))
}

/// The report with an ID for each section, item, metric and entry that has none. The same report always gets the same ones: those of its slides are the ones of its sections, and
/// what a slide shows is called by them.
pub(crate) fn filled(report: &ReportInput) -> Result<Cow<'_, ReportInput>> {
    check_report(report)?;
    if report.sections.iter().all(|section| !section.id.is_empty() && entries(section).all(|(id, _)| !id.is_empty())) { return Ok(Cow::Borrowed(report)); }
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
        let mut deck = crate::editing::create("ids".into(), "IDs".into()).unwrap().deck;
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
