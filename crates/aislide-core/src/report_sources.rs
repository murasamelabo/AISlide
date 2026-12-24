//! The files that a report was made from, when its slides are made anew. A link says from which cell of a file a value on a slide comes, and it names the
//! slide, the element and the place in it. All of these can be others afterwards, so a link goes with its value: to where the changed report says the same.
//! Where it says something else there is no link any more, and the caller is told so.
use crate::{canonical::equal, data_report::{source_note, SourceBinding}, document::Document, model::{element_list, valid_text, Element, Issue}, report::{CompiledReport, ReportInput, Section}, sources::SourceDocument, Result};
use serde_json::{json, Value};
use std::{cmp::Reverse, collections::{btree_map::Entry, BTreeMap, BTreeSet}, mem::discriminant};

/// Gives each of the old ones a new one that no other has: the best pairs first, and of several that are as good the nearest. Two that could as well have the
/// new one of each other stay in their order: with one more in front of them, the nearest is that of the next.
pub(crate) fn paired<K: Ord>(old: usize, pairs: Vec<(K, usize, usize)>) -> Vec<Option<usize>> {
    let known: BTreeMap<(usize, usize), K> = pairs.into_iter().map(|(key, left, right)| ((left, right), key)).collect();
    let mut order: Vec<(&K, usize, usize, usize)> = known.iter().map(|((left, right), key)| (key, left.abs_diff(*right), *left, *right)).collect();
    order.sort();
    let (mut found, mut taken) = (vec![None; old], BTreeSet::new());
    for (_, _, left, right) in order { if found[left].is_none() && taken.insert(right) { found[left] = Some(right); } }
    // Each change brings two more into their order, so there is an end.
    let mut changed = true;
    while std::mem::take(&mut changed) {
        for left in 0..old {
            for next in left + 1..old {
                let Some((one, other)) = found[left].zip(found[next]).filter(|(one, other)| one > other) else { continue };
                let Some((here, there)) = known.get(&(left, other)).zip(known.get(&(next, one))) else { continue };
                let (mut was, mut now) = ([&known[&(left, one)], &known[&(next, other)]], [here, there]);
                was.sort();
                now.sort();
                if now <= was { found.swap(left, next); changed = true; }
            }
        }
    }
    found
}

/// The entries that two sorted lists have in common.
pub(crate) fn in_common<'a>(left: &'a [String], right: &[String]) -> Vec<&'a str> {
    let (mut at, mut common) = (0, Vec::new());
    for entry in left {
        while right.get(at).is_some_and(|other| other < entry) { at += 1; }
        if right.get(at) == Some(entry) { common.push(entry.as_str()); at += 1; }
    }
    common
}

/// The words and the numbers that a section has beside its title, sorted. It is known again by them. What only names the form of a picture or a diagram, or
/// the place of a box, is no part of them.
pub(crate) fn said(section: &Section) -> Vec<String> {
    fn collect(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Array(values) => values.iter().for_each(|value| collect(value, found)),
            Value::Object(fields) => fields.iter().filter(|(name, _)| !["id", "kind", "mime_type", "version"].contains(&name.as_str())).for_each(|(_, value)| collect(value, found)),
            Value::String(text) if !text.is_empty() => found.push(text.clone()),
            Value::Number(number) => found.push(number.to_string()),
            _ => {}
        }
    }
    let chart = section.chart.as_ref().map(|chart| (&chart.categories, chart.series.iter().map(|series| (&series.name, &series.values)).collect::<Vec<_>>()));
    let graph = section.graph.as_ref().map(|graph| json!([graph.nodes.iter().map(|node| (&node.label, &node.detail)).collect::<Vec<_>>(), graph.edges.iter().map(|edge| &edge.label).collect::<Vec<_>>(), graph.groups.iter().map(|group| &group.label).collect::<Vec<_>>()]));
    let part = section.part.as_ref().map(|part| &part.data);
    let mut found = Vec::new();
    collect(&json!([section.body, section.rows, section.metrics, section.items, part, graph, section.image, section.notes, chart]), &mut found);
    found.sort();
    found
}

/// Which section of the changed report each old one has become: one of the same layout that says most of what it said, and of several the nearest.
pub(crate) fn sections(old: &[Section], new: &[Section]) -> Vec<Option<usize>> {
    let with_title = |section: &Section| { let mut said = said(section); if !section.title.is_empty() { said.push(section.title.clone()); said.sort(); } said };
    let [was, now] = [old, new].map(|sections| sections.iter().map(with_title).collect::<Vec<_>>());
    let kind = |section: &Section| section.chart.as_ref().map(|chart| chart.kind);
    let mut pairs = Vec::new();
    for (left, section) in old.iter().enumerate() {
        for (right, other) in new.iter().enumerate().filter(|(_, other)| other.layout == section.layout) {
            let common = in_common(&was[left], &now[right]).len();
            if common > 0 { pairs.push(((Reverse(common), kind(section) != kind(other)), left, right)); }
        }
    }
    paired(old.len(), pairs)
}

/// A row or a column: its name and its values, sorted.
type Line = (String, Vec<String>);

fn line(name: &str, values: impl Iterator<Item = String>) -> Line {
    let mut values: Vec<_> = values.collect();
    values.sort();
    (name.to_owned(), values)
}

/// Where each old row or column is now: the one of its name, and of several the one with most of its values. One that has another name is only known where
/// `renamed` says that nothing but names is new: it has kept its place then.
fn lines(old: &[Line], new: &[Line], renamed: bool) -> Vec<Option<usize>> {
    let mut pairs = Vec::new();
    for (left, (name, values)) in old.iter().enumerate() {
        for (right, (other, others)) in new.iter().enumerate() {
            if name == other || renamed && left == right { pairs.push(((name != other, Reverse(in_common(values, others).len())), left, right)); }
        }
    }
    paired(old.len(), pairs)
}

/// What a section gives to its chart or its table: the value as the element has it, the rows and the columns, and all values without the names of these. A
/// chart has a row for each category.
struct Given { value: Value, rows: Vec<Line>, columns: Vec<Line>, body: Vec<Vec<String>> }

impl Given {
    fn of(section: &Section, element: &Element) -> Option<Self> {
        match element {
            Element::Chart { .. } => section.chart.as_ref().map(|chart| {
                let body: Vec<Vec<String>> = chart.series.iter().map(|series| series.values.iter().map(f64::to_string).collect()).collect();
                Self {
                    value: json!({"categories": chart.categories, "series": chart.series}),
                    rows: chart.categories.iter().enumerate().map(|(row, name)| line(name, body.iter().filter_map(|values| values.get(row).cloned()))).collect(),
                    columns: chart.series.iter().zip(&body).map(|(series, values)| line(&series.name, values.iter().cloned())).collect(),
                    body,
                }
            }),
            Element::Table { .. } => section.rows.first().map(|header| {
                let body: Vec<Vec<String>> = section.rows.iter().skip(1).map(|row| row.iter().skip(1).cloned().collect()).collect();
                Self {
                    value: json!({"rows": section.rows}),
                    rows: section.rows.iter().map(|row| line(row.first().map_or("", String::as_str), row.iter().skip(1).cloned())).collect(),
                    columns: header.iter().enumerate().map(|(column, name)| line(name, section.rows.iter().skip(1).filter_map(|row| row.get(column).cloned()))).collect(),
                    body,
                }
            }),
            _ => None,
        }
    }
}

/// What a field of a chart or a table is called where its rows and columns stand now.
fn moved(field: &str, [rows, columns]: &[Vec<Option<usize>>; 2]) -> Option<String> {
    let mut path: Vec<String> = field.split('/').map(str::to_owned).collect();
    let steps: Vec<&str> = field.split('/').collect();
    let turns: Vec<(usize, &Vec<Option<usize>>)> = match steps[..] {
        ["", "categories", _] => vec![(2, rows)],
        ["", "series", _] | ["", "series", _, _] => vec![(2, columns)],
        ["", "series", _, _, _] => vec![(2, columns), (4, rows)],
        ["", "rows", _, _] => vec![(2, rows), (3, columns)],
        _ => vec![],
    };
    for (step, lines) in turns { path[step] = lines.get(path[step].parse::<usize>().ok()?).copied().flatten()?.to_string(); }
    Some(path.join("/"))
}

/// Where the values of an element of the old slides are now: the section, what the old one gave to the element, where its rows and columns are, and the
/// elements that may say the same, with their IDs.
struct Place { section: usize, was: Option<Value>, lines: [Vec<Option<usize>>; 2], now: Vec<(String, Value)> }

impl Place {
    fn of(document: &Document, before: &ReportInput, report: &ReportInput, compiled: &CompiledReport, sections: &[Option<usize>], binding: &SourceBinding) -> Result<Option<Self>> {
        let slide = document.deck.slides.iter().enumerate().find(|(_, slide)| slide.id == binding.slide_id);
        let found = slide.and_then(|(index, slide)| Some((index, sections.get(index).copied().flatten()?, element_list(&slide.elements).into_iter().find(|element| element.bounds().0 == binding.element_id)?)));
        let Some((index, section, element)) = found else { return Ok(None) };
        let (was, now) = (Given::of(&before.sections[index], element), Given::of(&report.sections[section], element));
        let lines = match (&was, &now) {
            (Some(was), Some(now)) => { let renamed = was.body == now.body; [lines(&was.rows, &now.rows, renamed), lines(&was.columns, &now.columns, renamed)] }
            _ => Default::default(),
        };
        // A design puts the number of the slide into the IDs. The chart of a section has another one in another design, but there is only one.
        let id = binding.element_id.strip_prefix(&format!("s{}-", index + 1)).map_or_else(|| binding.element_id.clone(), |rest| format!("s{}-{rest}", section + 1));
        let same = |other: &Element| if was.is_some() { discriminant(other) == discriminant(element) } else { other.bounds().0 == id };
        let elements = element_list(&compiled.deck.slides[section].elements).into_iter().filter(|other| same(other)).map(|other| Ok((other.bounds().0.to_owned(), serde_json::to_value(other)?))).collect::<Result<_>>()?;
        Ok(Some(Self { section, was: was.map(|given| given.value), lines, now: elements }))
    }

    /// The element and the field that say now what the link is about.
    fn follow(&self, binding: &SourceBinding) -> Option<(String, String)> {
        let says = |value: Option<&Value>| value.is_some_and(|value| equal(value, &binding.value));
        let field = match &self.was {
            // Somebody may have put another chart on the slide, or other numbers into it. These are gone with the slide.
            Some(was) => moved(&binding.field, &self.lines).filter(|_| says(was.pointer(&binding.field)))?,
            None => binding.field.clone(),
        };
        self.now.iter().find(|(_, now)| says(now.pointer(&field))).map(|(id, _)| (id.clone(), field))
    }
}

/// The cells that the notes of a slide name, where they name this file.
fn selection<'a>(notes: &'a str, source: &SourceDocument) -> Option<&'a str> {
    notes.rsplit_once(&format!("\n\nSource ID: {}\nSelection: ", source.id)).and_then(|(_, rest)| rest.lines().next())
}

/// The links of a document that still hold for the slides that its changed report has become. These slides name the files in their notes as the old ones
/// did, and the issues tell which links are gone.
pub(crate) fn carry(document: &Document, report: &ReportInput, compiled: &mut CompiledReport) -> Result<Vec<SourceBinding>> {
    let Some(before) = document.report.as_ref().filter(|_| !document.sources.is_empty()) else { return Ok(Vec::new()) };
    let sections = sections(&before.sections, &report.sections);
    let (mut places, mut kept) = (BTreeMap::new(), Vec::new());
    // The slides that had links, with whether one is left, and the cells of each file that lose one.
    let mut linked: BTreeMap<&str, bool> = BTreeMap::new();
    let mut lost: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for binding in &document.bindings {
        let place = match places.entry((&binding.slide_id, &binding.element_id)) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(Place::of(document, before, report, compiled, &sections, binding)?),
        };
        let next = place.as_ref().and_then(|place| Some((place.section, place.follow(binding)?)));
        *linked.entry(&binding.slide_id).or_default() |= next.is_some();
        if let Some((section, (element_id, field))) = next {
            kept.push(SourceBinding { slide_id: compiled.deck.slides[section].id.clone(), element_id, field, stale: false, ..binding.clone() });
        } else {
            let section = place.as_ref().map(|place| format!(" in report.sections[{}]", place.section));
            lost.entry(&binding.source_id).or_default().push(format!("{}{}", binding.locator, section.unwrap_or_default()));
        }
    }
    for source in &document.sources {
        for (slide, section) in document.deck.slides.iter().zip(&sections) {
            let (Some(section), Some(selection)) = (section, selection(&slide.notes, source)) else { continue };
            if linked.get(slide.id.as_str()) == Some(&false) { continue; }
            let notes = &mut compiled.deck.slides[*section].notes;
            let longer = format!("{notes}{}", source_note(source, selection));
            if valid_text(&longer, 8000).is_ok() { *notes = longer; continue; }
            compiled.issues.push(Issue { severity: "warning".into(), code: "SOURCE_NOTE_LEFT_OUT".into(), message: format!("report.sections[{section}].notes leaves no room for the lines that name the cells of {}; the notes of a slide hold 8000 characters", source.name) });
        }
        let Some(cells) = lost.get(source.id.as_str()) else { continue };
        let all = document.bindings.iter().filter(|binding| binding.source_id == source.id).count();
        let (first, more) = (cells.iter().take(3).cloned().collect::<Vec<_>>().join(", "), if cells.len() > 3 { format!(" and {} more", cells.len() - 3) } else { String::new() });
        compiled.issues.push(Issue { severity: "warning".into(), code: "SOURCE_BINDINGS_REMOVED".into(), message: format!("{} of the {all} values that come from cells of {} are not linked to them any more, for the changed report has others in their place, names them otherwise or leaves them out: {first}{more}. The file itself stays in the presentation", cells.len(), source.name) });
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(old: &str, new: &str, renamed: bool) -> String {
        let read = |rows: &str| rows.split_whitespace().map(|row| { let mut cells = row.split(':'); line(cells.next().unwrap(), cells.map(str::to_owned)) }).collect::<Vec<_>>();
        lines(&read(old), &read(new), renamed).into_iter().map(|line| line.map_or("-".into(), |line| line.to_string())).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_row_is_known_by_its_name_and_then_by_its_values() {
        for (old, new, expected) in [
            ("a:1 b:2 c:3", "c:3 a:1 b:2", "1 2 0"), ("a:1 b:2 c:3", "a:1 c:3", "0 - 1"),
            // Of two rows with one name the one that has kept its values stays the same.
            ("a:1 a:2", "a:2", "- 0"), ("a:1 a:2", "x:9 a:2 a:1", "2 1"), ("a:1 a:1", "a:1 a:1 a:1", "0 1"),
            ("a:1 b:2", "a:1 z:2", "0 -"), ("a:1 b:2", "b:1 a:2", "1 0"),
        ] { assert_eq!(found(old, new, false), expected, "{old} -> {new}"); }
        // Where all values stand as before, a row that has another name now is the one at its place.
        for (old, new, expected) in [("a:1 b:2 c:3", "a:1 z:2 c:3", "0 1 2"), ("a:1 b:2", "b:1 a:2", "1 0"), ("a:1 b:2", "b:1 z:2", "- 0")] { assert_eq!(found(old, new, true), expected, "{old} -> {new}"); }
    }

    #[test]
    fn a_field_goes_with_its_row_and_its_column() {
        let lines = [vec![Some(1), None, Some(0)], vec![Some(2), Some(0)]];
        for (field, expected) in [
            ("/series/0/values/2", Some("/series/2/values/0")), ("/series/1/values/1", None), ("/series/1/name", Some("/series/0/name")), ("/categories/0", Some("/categories/1")),
            ("/rows/0/1", Some("/rows/1/0")), ("/rows/1/0", None), ("/rows/9/0", None), ("/rows/x/0", None), ("/options/title", Some("/options/title")),
        ] { assert_eq!(moved(field, &lines).as_deref(), expected, "{field}"); }
    }
}
