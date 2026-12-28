//! Which IDs a document can still give to its slides and to the sections, items and metrics of its report. What is said about one of them elsewhere, such as a
//! review comment, names it by its ID, so the ID of something that went never becomes that of another thing.
use crate::{model::{Deck, valid_text}, report::{ReportInput, Section}, Error, Result};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, iter::once};

/// How many names of what was removed a document keeps. The oldest leave first, and only these can come again.
const MAX_RETIRED: usize = 1024;
/// Above this, an ID like `s12` is an ordinary name.
const MAX_NUMBER: u64 = 999_999_999;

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

/// The IDs of a section, its items and its metrics, each with the letter in front of a number that the core gives.
fn of_section(section: &mut Section) -> impl Iterator<Item = (char, &mut String)> {
    let Section { id, items, metrics, .. } = section;
    once(('s', id)).chain(items.iter_mut().map(|item| ('i', &mut item.id))).chain(metrics.iter_mut().map(|metric| ('i', &mut metric.id)))
}

/// The items and the metrics of a section: the ID of each and what it is called.
fn entries(section: &Section) -> impl Iterator<Item = (&String, &str)> {
    section.items.iter().map(|item| (&item.id, item.label.as_str())).chain(section.metrics.iter().map(|metric| (&metric.id, metric.label.as_str())))
}

/// The IDs that a report has, each section before its items and metrics.
pub(crate) fn of_report(report: &ReportInput) -> impl Iterator<Item = &String> {
    report.sections.iter().flat_map(|section| once(&section.id).chain(entries(section).map(|(id, _)| id))).filter(|id| !id.is_empty())
}

/// Whether a section is another one than `before`: it has another ID and says something else. Where only the IDs differ, the same report was compiled a second time.
pub(crate) fn is_another(section: &Section, before: &Section) -> Result<bool> {
    if section.id == before.id { return Ok(false); }
    let said = |section: &Section| {
        let mut section = section.clone();
        of_section(&mut section).for_each(|(_, id)| id.clear());
        serde_json::to_value(section)
    };
    Ok(said(section)? != said(before)?)
}

/// Checks the IDs that a report has. One that has none is taken as it is: the core gives it one when the report is compiled, stored or changed.
pub(crate) fn check_report(report: &ReportInput) -> Result<()> {
    let mut known = BTreeSet::new();
    for id in of_report(report) {
        let is_name = id.len() <= 40 && id.starts_with(|first: char| first.is_ascii_lowercase()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if !is_name || is_numbered(id, "slide-") { return Err(Error::Invalid(format!("ID_INVALID: \"{}\" cannot be the id of a section, an item or a metric; take a small letter and up to 39 small letters, digits and hyphens, and no slide-1, which is the name of a slide", start(id)))); }
        if !known.insert(id) { return Err(repeated(id)); }
    }
    Ok(())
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

fn repeated(id: &str) -> Error { Error::Invalid(format!("ID_REPEATED: \"{id}\" is there twice; each section, item and metric has an id of its own in the whole report, and a new or copied one is given without id")) }

/// The start of a title or a label, which is enough to know it by.
fn start(text: &str) -> String {
    let (mut start, more): (String, _) = (text.chars().take(40).collect(), text.chars().nth(40).is_some());
    if more { start.push('…'); }
    start.replace(['\r', '\n'], " ")
}

/// An ID and what has it is called.
type Named<'a> = (&'a str, &'a str);

/// The sections of a report for a message, each with its items and metrics behind it: `s1 "Costs" (i2 "Rent", i3 "Power")`.
fn listed<'a>(sections: impl Iterator<Item = (Option<Named<'a>>, Vec<Named<'a>>)>) -> String {
    let named = |(id, title): &Named<'_>| format!("{id} \"{}\"", start(title));
    sections.filter(|(section, entries)| section.is_some() || !entries.is_empty()).map(|(section, entries)| {
        let entries = entries.iter().map(named).collect::<Vec<_>>().join(", ");
        match section.as_ref().map(named) { Some(section) if entries.is_empty() => section, Some(section) => format!("{section} ({entries})"), None => entries }
    }).collect::<Vec<_>>().join("; ")
}

/// Checks that the changed report has each ID of `known`, the report as it was, or that `remove` names it. A section that is named there takes the items and metrics
/// along that do not come back elsewhere. All other sections, items and metrics are new, and have no ID yet.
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
        let why = if number(id).is_some() { format!("the numbers up to s{} are used up by slides that were removed, or by the report of the slides", self.last) } else { "a slide that was removed had it, or a part of the report".into() };
        Err(Error::Conflict(format!("SLIDE_ID_RETIRED: slide ID {id} cannot be given to another slide: {why}, and what was said about that slide, such as review comments, would go to the new one. Choose another ID, or leave id out in edit_slides to get a new one. Undo brings a removed slide back with its ID")))
    }

    /// An ID that no slide of `deck` has or had.
    pub(crate) fn mint(&self, deck: &Deck) -> Result<String> {
        let top = deck.slides.iter().filter_map(|slide| number(&slide.id)).fold(self.last, u64::max);
        if top >= MAX_NUMBER { return Err(Error::Limit("no slide number is left; give the slide an id".into())); }
        Ok(format!("s{}", top + 1))
    }

    /// The same record once `report` is gone as well. A slide that is added ends the link to the report, so it gets none of the IDs that this has.
    pub(crate) fn without_report(&self, report: Option<&ReportInput>) -> Self {
        let mut ids = self.clone();
        report.into_iter().flat_map(of_report).for_each(|id| ids.retire(id));
        ids
    }

    /// Gives an ID to each section, item and metric of a report that has none, in their order and above every number that is or was in the document. `deck` has its
    /// slides, if there are any yet.
    pub(crate) fn fill(&self, report: &mut ReportInput, deck: Option<&Deck>) -> Result<()> {
        let slides = deck.into_iter().flat_map(|deck| &deck.slides).map(|slide| &slide.id);
        let mut top = slides.chain(of_report(report)).filter_map(|id| number(id)).fold(self.last, u64::max);
        for (letter, id) in report.sections.iter_mut().flat_map(of_section).filter(|(_, id)| id.is_empty()) {
            if top >= MAX_NUMBER { return Err(Error::Limit("no number is left for the ids of the report".into())); }
            top += 1;
            *id = format!("{letter}{top}");
        }
        Ok(())
    }

    /// Takes in a report that came with the slides that it makes, in the place of the report `before`. It was compiled without knowing this document, so the
    /// numbers in it that are used up here become new ones. What `before` has as well stays what it is.
    pub(crate) fn adopt(&self, report: &mut ReportInput, before: Option<&ReportInput>, deck: &Deck) -> Result<()> {
        let known: BTreeSet<&String> = before.into_iter().flat_map(of_report).collect();
        for (_, id) in report.sections.iter_mut().flat_map(of_section).filter(|(_, id)| !id.is_empty() && !known.contains(&**id) && self.gone(id)) {
            if number(id).is_none() { return Err(Error::Conflict(format!("ID_RETIRED: \"{id}\" was removed; leave id out for a new section, item or metric. Undo brings a removed one back with its id"))); }
            id.clear();
        }
        self.without_report(before).fill(report, Some(deck))
    }

    pub(crate) fn retire(&mut self, id: &str) {
        if let Some(number) = number(id) { self.last = self.last.max(number); }
        else if !self.retired.iter().any(|retired| retired == id) { self.retired.push(id.to_owned()); }
        if self.retired.len() > MAX_RETIRED { self.retired.drain(..self.retired.len() - MAX_RETIRED); }
    }

    /// Takes in what became of the IDs `before`: those that neither the slides nor the report have `now` are gone, and one that an undo or a redo has brought back
    /// is not.
    pub(crate) fn follow<'a>(&mut self, before: impl Iterator<Item = &'a String>, now: (&Deck, Option<&ReportInput>)) {
        let live: BTreeSet<&str> = now.0.slides.iter().map(|slide| &slide.id).chain(now.1.into_iter().flat_map(of_report)).map(String::as_str).collect();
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
        ids.follow(["cover".to_owned(), "s2".to_owned(), "end".to_owned()].iter(), (&deck(&["s2"]), None));
        assert_eq!(ids, Ids { last: 0, retired: vec!["cover".into(), "end".into()] });
        ids.follow(["s2".to_owned()].iter(), (&deck(&["cover"]), None));
        assert_eq!(ids, Ids { last: 2, retired: vec!["end".into()] });
        ids.follow(["s2".to_owned(), "i3".to_owned()].iter(), (&deck(&["cover"]), Some(&report(json!([{"id": "end", "items": [{"id": "s2"}]}])))));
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
        Ids::default().fill(&mut new, None).unwrap();
        assert_eq!(given(&new), "s1 i2 rent i3 costs i4 i5 s6");
        check_report(&new).unwrap();
        // Above the numbers of slides, of what the report has and of what is gone.
        for (last, slide, expected) in [(0, "slide-1", "s8 i7 i9"), (20, "slide-1", "s21 i7 i22"), (0, "s30", "s31 i7 i32")] {
            let mut changed = report(json!([{"items": [{"id": "i7"}, {}]}]));
            Ids { last, retired: Vec::new() }.fill(&mut changed, Some(&deck(&[slide]))).unwrap();
            assert_eq!(given(&changed), expected, "{last} {slide}");
        }
        assert!(matches!(Ids { last: MAX_NUMBER, retired: Vec::new() }.fill(&mut report(json!([{}])), None), Err(Error::Limit(_))));
    }

    #[test]
    fn a_section_is_another_one_if_its_id_and_its_words_are_others() {
        let known = json!({"id": "s1", "title": "Costs", "items": [{"id": "i2", "label": "Rent"}]});
        for (section, expected) in [
            (known.clone(), false), (json!({"id": "s1", "title": "Risks"}), false), (json!({"id": "s4", "title": "Costs", "items": [{"id": "i5", "label": "Rent"}]}), false),
            (json!({"id": "s4", "title": "Costs", "items": [{"id": "i2", "label": "Power"}]}), true), (json!({"title": "Risks"}), true),
        ] {
            assert_eq!(is_another(&report(json!([section])).sections[0], &report(json!([known])).sections[0]).unwrap(), expected, "{section}");
        }
    }

    #[test]
    fn a_name_is_no_number_and_is_there_once() {
        for id in ["costs", "q4-2026", "s", "s12a", "i-1", "slides", "a".repeat(40).as_str()] { check_names(&report(json!([{"id": id}]))).unwrap(); }
        for (id, code) in [("s1", "ID_RESERVED"), ("i12", "ID_RESERVED"), ("s007", "ID_RESERVED"), ("Costs", "ID_INVALID"), ("1st", "ID_INVALID"), ("-a", "ID_INVALID"), ("a b", "ID_INVALID"), ("費用", "ID_INVALID"), ("slide-2", "ID_INVALID"), ("a".repeat(41).as_str(), "ID_INVALID")] {
            for sections in [json!([{"id": id}]), json!([{"items": [{"id": id}]}]), json!([{"metrics": [{"id": id}]}])] {
                let error = check_names(&report(sections)).unwrap_err().to_string();
                assert!(error.contains(code), "{id}: {error}");
            }
        }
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
        let mut other = report(json!([{"id": "s1", "items": [{"id": "i2"}, {"id": "i3"}]}, {"id": "s4"}, {"id": "s8"}, {}]));
        ids.adopt(&mut other, Some(&before), &deck(&["slide-1"])).unwrap();
        assert_eq!(given(&other), "s1 i2 i9 s10 s8 s11");
        assert!(ids.adopt(&mut report(json!([{"id": "plan"}])), Some(&before), &deck(&[])).unwrap_err().to_string().contains("ID_RETIRED"));
    }
}
