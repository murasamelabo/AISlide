//! The files that a report was made from, when its slides are made anew. A link says from which cell of a file a value on a slide comes, and it names the
//! slide, the element and the place in it. All of these can be others afterwards, so a link goes with its value: to where the changed report says the same.
//! Where it says something else there is no link any more, and the caller is told so.
use crate::{canonical::equal, data_report::{source_note, SourceBinding}, document::Document, model::{element_list, valid_text, Deck, Element, Issue}, parts::PartData, report::{CompiledReport, Layout, Metric, ReportChart, ReportInput, Section}, report_cards::{self, figure, words, Matched, Side}, report_slides::{other_words, usual}, sources::SourceDocument, Result};
use serde_json::{json, Value};
use std::{cell::{LazyCell, OnceCell}, cmp::Reverse, collections::{btree_map::Entry, BTreeMap, BTreeSet}, mem::discriminant};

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

/// The fields of a section or a part that nobody learns from what its slide is about: how something looks, which form it has, where it stands or what it belongs
/// to, and the words of a legend.
const SETTINGS: [&str; 34] = [
    "accent", "appearance", "body_size", "color", "column", "fill", "group_id", "heading_color", "heading_fill", "highlight", "icon", "icon_fill", "id", "initial_state", "kind", "lane", "latitude", "legend",
    "line", "longitude", "mime_type", "parent", "position", "scale", "shape", "spacing", "status", "style", "target_region", "template", "version", "words", "x", "y",
];

/// Takes the fields out of a value, and out of all that it holds, for which `leave` answers yes.
pub(crate) fn without(value: &mut Value, leave: &mut dyn FnMut(&str, &Value) -> bool) {
    match value {
        Value::Array(values) => values.iter_mut().for_each(|value| without(value, leave)),
        Value::Object(fields) => {
            fields.retain(|name, value| !leave(name, value));
            fields.values_mut().for_each(|value| without(value, leave));
        }
        _ => {}
    }
}

/// What people read on the slide of a section beside its title.
pub(crate) fn content(section: &Section) -> Value {
    let labels = |graph: Value| {
        let lists = ["nodes", "edges", "groups"].map(|list| graph[list].as_array().into_iter().flatten().map(|entry| json!({"label": entry["label"], "detail": entry["detail"]})).collect::<Vec<_>>());
        json!([graph["title"], graph["subtitle"], lists])
    };
    // An arrow goes from one step to another, but what changes goes from one text to another.
    let (part, ends) = match section.part.as_ref().map(|part| &part.data) {
        Some(PartData::Diagram { graph }) => (labels(json!(graph)), false),
        Some(data) => (json!(data), matches!(data, PartData::ShiftRows { .. })),
        None => (Value::Null, false),
    };
    let graph = section.graph.as_ref().map(|graph| labels(json!(graph)));
    let chart = section.chart.as_ref().map(|chart| json!({"categories": chart.categories, "series": chart.series.iter().map(|series| json!({"name": series.name, "values": series.values})).collect::<Vec<_>>()}));
    let mut content = json!({"body": section.body, "rows": section.rows, "metrics": section.metrics, "items": section.items, "part": part, "graph": graph, "image": section.image, "notes": section.notes, "chart": chart});
    without(&mut content, &mut |name, value| SETTINGS.contains(&name) || name.ends_with("_label") || name.ends_with("_labels") || !ends && matches!(name, "from" | "to") || name == "columns" && value.is_number());
    content
}

/// The texts and the numbers in a value.
pub(crate) fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::Array(values) => values.iter().flat_map(texts).collect(),
        Value::Object(fields) => fields.values().flat_map(texts).collect(),
        Value::String(text) if !text.is_empty() => vec![text.clone()],
        Value::Number(number) => vec![number.to_string()],
        _ => Vec::new(),
    }
}

/// The columns with the names of the rows of each table in two reports, by its header, as far as the tables themselves tell. Those with the same header are read
/// alike: a table is the same one, whether it has a row more or less by now.
pub(crate) struct RowNames<'a>(BTreeMap<&'a [String], Vec<usize>>);

impl<'a> RowNames<'a> {
    pub(crate) fn of(reports: [&'a [Section]; 2]) -> Self {
        let mut tables: BTreeMap<&[String], [Vec<&[Vec<String>]>; 2]> = BTreeMap::new();
        for (side, sections) in reports.into_iter().enumerate() {
            for section in sections { if let Some(header) = section.rows.first() { tables.entry(header.as_slice()).or_default()[side].push(&section.rows); } }
        }
        Self(tables.into_iter().map(|(header, slides)| (header, names_in(&slides, &[]))).collect())
    }

    /// Those of the table with these rows.
    pub(crate) fn columns(&self, rows: &[Vec<String>]) -> &[usize] {
        rows.first().and_then(|header| self.0.get(header.as_slice())).map_or(&[0], Vec::as_slice)
    }
}

/// The name of a row, which can stand in several columns.
pub(crate) fn row_name(row: &[String], names: &[usize]) -> String {
    names.iter().map(|column| row.get(*column).map_or("", String::as_str)).collect::<Vec<_>>().join("\n")
}

/// Each value of a chart, a table or the metrics of a section in its order, behind the names of its row and its column.
/// A table has the names of its rows in the columns `names`.
pub(crate) fn values(section: &Section, names: &[usize]) -> Vec<[String; 3]> {
    fn beside(row: &str, name: &str, value: &str) -> [String; 3] { [row, name, value].map(str::to_owned) }
    if let Some(chart) = &section.chart {
        return chart.series.iter().flat_map(|series| chart.categories.iter().zip(&series.values).map(move |(row, value)| beside(row, &series.name, &value.to_string()))).collect();
    }
    if let Some((header, rows)) = section.rows.split_first() {
        let cells = |row: &Vec<String>| {
            let own = row_name(row, names);
            header.iter().zip(row).enumerate().filter(|(column, (_, cell))| (!names.contains(column) || row.len() == names.len()) && !cell.is_empty()).map(|(_, (name, cell))| beside(&own, name, cell)).collect::<Vec<_>>()
        };
        return rows.iter().flat_map(cells).collect();
    }
    section.metrics.iter().flat_map(|metric| [beside(&metric.label, "value", &metric.value), beside(&metric.label, "detail", &metric.detail)]).filter(|[.., value]| !value.is_empty()).collect()
}

/// Where the links of each old section are looked for in the changed report: in the section that its slide is by now, as `slides` tells, or else in one of the
/// same layout. More than half of the values of the longer one of the two stand beside the same names in both then, or all of them in their order beside other
/// names. Slides about the same cities or months can have a number in common, and that says nothing about where it comes from. A `whole` table, with the rows of
/// all its slides, can get many more rows, keep only its best ones, or have another year in one of its columns: if more than two values are the same and more than
/// half of the rows of the shorter one are in both, only the values count that both have beside the same names.
fn sections(old: &[Section], new: &[Section], slides: &[Option<usize>], whole: bool, names: &RowNames<'_>) -> Vec<Option<usize>> {
    let mut found: Vec<Option<usize>> = old.iter().enumerate().map(|(left, section)| slides.get(left).copied().flatten().filter(|right| new[*right].layout == section.layout)).collect();
    let taken = |found: &[Option<usize>]| found.iter().flatten().copied().collect::<BTreeSet<_>>();
    let said = |section: &Section| {
        let told = Told::of(section, names);
        let mut said = if told.values.is_empty() { texts(&content(section)) } else { told.named.clone() };
        said.sort();
        (said, told)
    };
    // Most slides are known already.
    let [was, now] = [old, new].map(|sections| sections.iter().map(|section| LazyCell::new(move || said(section))).collect::<Vec<_>>());
    let kind = |section: &Section| section.chart.as_ref().map(|chart| chart.kind);
    let (known, mut pairs) = (taken(&found), Vec::new());
    for (left, section) in old.iter().enumerate().filter(|(left, _)| found[*left].is_none()) {
        for (right, other) in new.iter().enumerate().filter(|(right, other)| other.layout == section.layout && !known.contains(right)) {
            let ((said, told), (says, tells)) = (&*was[left], &*now[right]);
            let (common, most) = (in_common(said, says).len(), said.len().max(says.len()));
            let same_rows = || 2 * told.rows().intersection(tells.rows()).count() > told.rows().len().min(tells.rows().len());
            let count = if whole && common > 2 && same_rows() { in_common(told.names(), tells.names()).len() } else { most };
            let common = if told.values.len() > 1 && told.has_values_of(tells) { most } else { common };
            if 2 * common > count { pairs.push(((Reverse(common), kind(section) != kind(other)), left, right)); }
        }
    }
    for (slot, right) in found.iter_mut().zip(paired(old.len(), pairs)) { *slot = slot.or(right); }
    // A slide that has another layout by now has at least the lines that name the file.
    let known = taken(&found);
    for (slot, right) in found.iter_mut().zip(slides) { *slot = slot.or(right.filter(|right| !known.contains(right))); }
    found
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

/// What a section gives to its chart or its table, as the element has it.
fn given(section: &Section, element: &Element) -> Option<Value> {
    match element {
        Element::Chart { .. } => section.chart.as_ref().map(|chart| json!({"categories": chart.categories, "series": chart.series})),
        Element::Table { .. } => Some(json!({"rows": section.rows})).filter(|_| !section.rows.is_empty()),
        _ => None,
    }
}

/// Where the rows and the columns of a chart are now. It has a row for each category.
fn in_chart(old: &ReportChart, new: &ReportChart) -> [Vec<Option<usize>>; 2] {
    let [was, now] = [old, new].map(|chart| chart.series.iter().map(|series| series.values.iter().map(f64::to_string).collect::<Vec<_>>()).collect::<Vec<_>>());
    let rows = |chart: &ReportChart, body: &[Vec<String>]| chart.categories.iter().enumerate().map(|(row, name)| line(name, body.iter().filter_map(|values| values.get(row).cloned()))).collect::<Vec<_>>();
    let columns = |chart: &ReportChart, body: &[Vec<String>]| chart.series.iter().zip(body).map(|(series, values)| line(&series.name, values.iter().cloned())).collect::<Vec<_>>();
    let renamed = was == now;
    [lines(&rows(old, &was), &rows(new, &now), renamed), lines(&columns(old, &was), &columns(new, &now), renamed)]
}

/// Where the metrics of a slide are now.
fn in_metrics(old: &[Metric], new: &[Metric]) -> Vec<Option<usize>> {
    let [was, now] = [old, new].map(|metrics| metrics.iter().map(|metric| line(&metric.label, [&metric.value, &metric.detail].into_iter().cloned())).collect::<Vec<_>>());
    lines(&was, &now, old.iter().map(|metric| &metric.value).eq(new.iter().map(|metric| &metric.value)))
}

/// The ID that an element of the slide `old` has on the slide `new`: a design puts the number of the slide into it.
pub(crate) fn renumbered(id: &str, old: usize, new: usize) -> String {
    id.strip_prefix(&format!("s{}-", old + 1)).map_or_else(|| id.to_owned(), |rest| format!("s{}-{rest}", new + 1))
}

/// The place on the slide of each metric of its section, by its label and, of several with the same one, by its value.
fn metrics<'a>(side: &Side<'a>, section: &Section) -> Vec<Option<report_cards::Place<'a>>> {
    let mut tiles: BTreeMap<report_cards::Place, (bool, [String; 2])> = BTreeMap::new();
    for (gone, element) in side.made() {
        let Some((place, what)) = figure(side.index, element.bounds().0) else { continue };
        let Some(at) = ["label", "value"].iter().position(|name| *name == what) else { continue };
        let tile = tiles.entry(place).or_default();
        (tile.0, tile.1[at]) = (gone, words(element));
    }
    let (tiles, mut pairs) = (tiles.into_iter().collect::<Vec<_>>(), Vec::new());
    for (metric, given) in section.metrics.iter().enumerate() {
        let [label, value] = [&given.label, &given.value].map(|text| text.split_whitespace().collect::<String>());
        let known = tiles.iter().enumerate().filter(|(_, (_, (_, said)))| said[0] == label);
        pairs.extend(known.map(|(at, (_, (gone, said)))| ((said[1] != value, *gone), metric, at)));
    }
    paired(section.metrics.len(), pairs).into_iter().map(|tile| tile.map(|tile| tiles[tile].0.clone())).collect()
}

/// Whether all entries have figures and the same letters beside them, as "1", "2026", "Q1" or "12 %" do. Many columns of a table have such entries.
fn counts<'a>(entries: impl Iterator<Item = &'a str>) -> bool {
    let entries: Vec<&str> = entries.filter(|entry| !entry.trim().is_empty()).collect();
    let letters = |entry: &'a str| entry.chars().filter(|character| character.is_alphabetic());
    entries.iter().all(|entry| entry.contains(char::is_numeric) && letters(entry).eq(letters(entries[0])))
}

/// The cells of the files that values of the slides come from: those that the names along the axes of the charts come from, and the column of each one that a
/// table has.
struct Cells<'a> { names: BTreeSet<(&'a str, &'a str)>, columns: BTreeMap<(&'a str, &'a str), usize> }

impl<'a> Cells<'a> {
    fn of(document: &'a Document) -> Self {
        let linked = |place: &str| document.bindings.iter().filter(|binding| binding.field.starts_with(place)).map(|binding| (binding.source_id.as_str(), binding.locator.as_str())).collect::<BTreeSet<_>>();
        let (names, cells, mut columns) = (linked("/categories/"), linked("/rows/"), BTreeMap::new());
        if !cells.is_empty() {
            for source in &document.sources {
                for row in source.tables.iter().flat_map(|table| &table.locators) {
                    columns.extend(row.iter().enumerate().map(|(column, locator)| ((source.id.as_str(), locator.as_str()), column)).filter(|(cell, _)| cells.contains(cell)));
                }
            }
        }
        Self { names, columns }
    }

    /// Whether the cell that a link names is a name along the axis of a chart, and its column in the file.
    fn of_link(&self, binding: &SourceBinding) -> (bool, usize) {
        let cell = (binding.source_id.as_str(), binding.locator.as_str());
        (self.names.contains(&cell), self.columns.get(&cell).copied().unwrap_or(usize::MAX))
    }
}

/// Whether the entries do nothing but number the rows, as 1, 2, 3 or "1st", "2nd" do, which can begin again for each group of them.
fn numbers_rows<'a>(mut entries: impl Iterator<Item = &'a str>) -> bool {
    let mut last = 0;
    entries.all(|entry| {
        let (digits, rest) = entry.split_at(entry.find(|character: char| !character.is_ascii_digit()).unwrap_or(entry.len()));
        let (number, letters) = (digits.parse().unwrap_or(0_u64), rest.chars().filter(|character| character.is_alphabetic()).collect::<String>());
        let goes_on = [1, last + 1].contains(&number) && ["", "st", "nd", "rd", "th", "位"].contains(&letters.as_str());
        last = number;
        goes_on
    })
}

/// Whether it is a date or a time of the day, which is a name also where nothing but its figures differs: "2026", "2026-04-01", "4/1", "4月", "2Q" or "8:00".
/// 「3か月」 and 「3週間」 say how long something takes, and "1.200.000" is an amount.
fn is_dated(entry: &str) -> bool {
    let entry: String = entry.chars().map(usual).collect();
    let year = |text: &str| text.len() == 4 && matches!(text.parse::<u32>(), Ok(1900..=2099));
    let behind_figures = |unit: char| entry.split_once(unit).is_some_and(|(before, after)| before.ends_with(|character: char| character.is_ascii_digit()) && !after.starts_with('間'));
    let parts: Vec<&str> = entry.split(['-', '/', '.']).collect();
    let in_parts = || parts.iter().all(|part| year(part) || matches!(part.parse::<u32>(), Ok(1..=31))) && match parts[..] {
        [_, _, _] => true,
        [one, other] => entry.contains('/') || entry.contains('-') && (year(one) || year(other)),
        _ => false,
    };
    entry.contains(':') || year(&entry) || entry.split_once('年').is_some_and(|(before, _)| year(before)) || ['月', '週', '時'].into_iter().any(behind_figures)
        || matches!(entry.as_bytes(), [b'1'..=b'4', b'Q', ..] | [b'1' | b'2', b'H', ..]) || in_parts()
}

/// The columns that together are the names of the rows of a table, as day and shift are. `reports` has the slides with the table before and after a change, each
/// with its header. `links` are the columns with links, whether the cell of the file is a name along the axis of a chart as well, and its column in the file.
/// Without any it is as if each column came from the same one of a file.
///
/// The names stand in as many of the first columns as tell the rows apart nearly as well as all columns that can have names. Those in front that nothing depends
/// on are left out, such as the region of each town. Names are words and dates, and also figures if they come from the first column of the file or stand for groups
/// of rows in front of words, as weeks and floors do. A value with a unit ("12 kg") is none where it has a link, and "Ticket 101" is one. Of the columns that tell
/// the rows apart alone the one goes first that a chart has its names from, then the one from the first column of the file. What only numbers the rows goes last.
/// Where no column can have names, it is one in front of the links that does more than that, or the one that stands first in the file.
fn names_in(reports: &[Vec<&[Vec<String>]>], links: &[(usize, bool, usize)]) -> Vec<usize> {
    struct Column<'a> { cells: Vec<&'a str>, words: bool, figures: bool, numbers: bool, names: bool }
    fn different<'a>(rows: impl Iterator<Item = &'a Vec<String>>, names: &[usize]) -> usize {
        let name = |row: &'a Vec<String>| names.iter().map(|column| row.get(*column).map_or("", |cell| cell.trim())).collect::<Vec<_>>();
        rows.map(name).filter(|name| name.iter().any(|cell| !cell.is_empty())).collect::<BTreeSet<_>>().len()
    }
    let slides = || reports.iter().flatten().map(|rows| &rows[1..]);
    let linked = |column: usize| links.is_empty() || links.iter().any(|(other, ..)| *other == column);
    let charted = |column: usize| links.iter().any(|(other, name, _)| *other == column && *name);
    let leads = |column: usize| links.is_empty() && column == 0 || links.iter().any(|(other, _, place)| (*other, *place) == (column, 0));
    let columns: Vec<Column> = (0..reports.iter().flatten().next().map_or(0, |rows| rows[0].len())).map(|column| {
        let cells: Vec<&str> = slides().flatten().filter_map(|row| row.get(column)).map(|cell| cell.trim()).filter(|cell| !cell.is_empty()).collect();
        let (dated, letters) = (!cells.is_empty() && cells.iter().all(|cell| is_dated(cell)), cells.iter().any(|cell| cell.contains(char::is_alphabetic)));
        let (figures, numbers) = (counts(cells.iter().copied()), numbers_rows(cells.iter().copied()));
        let names = dated || letters && (!figures || !linked(column) || cells.iter().any(|cell| cell.starts_with(char::is_alphabetic)));
        Column { cells, words: dated || letters, figures, numbers, names }
    }).collect();
    // How many rows some columns tell apart: on each slide by itself, or in each report as a whole.
    let apart = |names: &[usize]| slides().map(|rows| different(rows.iter(), names)).sum::<usize>();
    let whole = |names: &[usize]| reports.iter().map(|slides| different(slides.iter().flat_map(|rows| &rows[1..]), names)).sum::<usize>();
    let every = LazyCell::new(|| apart(&(0..columns.len()).collect::<Vec<_>>()));
    // Figures behind the names are values.
    let in_front = |column: usize| {
        let own = &columns[column];
        own.figures && !own.cells.is_empty() && columns[column + 1..].iter().any(|other| other.names && !other.figures) && (own.words || !own.numbers && 3 * apart(&[column]) <= 2 * own.cells.len())
            && (0..column).all(|before| 10 * apart(&[before]) < 9 * *every)
    };
    let known: Vec<usize> = (0..columns.len()).filter(|column| charted(*column) || leads(*column) || columns[*column].names || in_front(*column)).collect();
    if known.is_empty() {
        let first = links.iter().map(|(column, ..)| *column).min().unwrap_or(0);
        let in_file = || links.iter().min_by_key(|(column, _, place)| (*place, *column)).map(|(column, ..)| *column);
        return vec![(0..first).find(|column| !columns[*column].cells.is_empty() && !columns[*column].numbers).or_else(in_file).unwrap_or(0)];
    }
    // One name in ten may stand in two rows.
    let most = apart(&known);
    let alone = |column: usize| 10 * apart(&[column]) >= 9 * most;
    let mut names = known.clone();
    names.sort_by_cached_key(|column| {
        let (own, column) = (&columns[*column], *column);
        if !alone(column) { 2 } else if charted(column) { 0 } else if !own.words { 4 } else if own.numbers { 3 } else if leads(column) { 1 } else { 2 }
    });
    let count = (1..names.len()).find(|count| 10 * apart(&names[..*count]) >= 9 * most);
    names.truncate(count.unwrap_or(names.len()));
    if names.len() > 1 {
        let all = whole(&names);
        while names.len() > 1 && 10 * whole(&names[1..]) >= 9 * all { names.remove(0); }
    }
    if names.len() == 1 { return names; }
    // The number of a week or of an invoice says more than several others together. What only numbers the rows does so if it comes from the file.
    let first = known.into_iter().find(|column| (charted(*column) || leads(*column)) && alone(*column) && !(links.is_empty() && columns[*column].numbers));
    first.map_or(names, |column| vec![column])
}

/// Where the rows and the columns of a table are now. The first row has the names of the columns, and the columns `names` those of the rows. These are looked
/// for first: they may stand at another place or have another name by now. Where one was taken out and no other column is new, a row is known by its place among
/// rows that are all as before, or by what is left of it if no other row says the same.
fn in_table(old: &[Vec<String>], new: &[Vec<String>], names: &[usize]) -> Lines {
    let [was, now] = [old, new].map(|rows| rows[0].iter().enumerate().map(|(column, name)| line(name, rows[1..].iter().filter_map(|row| row.get(column).cloned()))).collect::<Vec<_>>());
    if names.iter().any(|column| *column >= was.len()) { return Default::default(); }
    let [before, after] = [old, new].map(|rows| rows[1..].iter().map(|row| row.iter().enumerate().filter(|(column, _)| !names.contains(column)).map(|(_, cell)| cell).collect::<Vec<_>>()).collect::<Vec<_>>());
    let mut columns = lines(&was, &now, before == after);
    let (before, after) = (&old[1..], &new[1..]);
    let kept: Vec<(usize, usize)> = columns.iter().enumerate().filter(|(left, _)| !names.contains(left)).filter_map(|(left, right)| Some((left, (*right)?))).collect();
    let same = |was: &[String], now: &[String]| kept.iter().all(|(left, right)| was.get(*left) == now.get(*right));
    // Only names are new where all values stand in the same rows, in whatever order their columns are.
    let renamed = !kept.is_empty() && kept.len() + names.len() == was.len() && before.len() == after.len() && before.iter().zip(after).all(|(was, now)| same(was, now));
    let mut twice = Vec::new();
    for name in names {
        let (header, own) = &was[*name];
        if columns[*name].is_some_and(|column| now[column].0 == *header) { continue; }
        // Under another header it is the column with most of the names. A rank has the figures of the weeks before it, so where the names are figures each of
        // them must have the same values beside it, and more than half of them must be there.
        let figures = counts(own.iter().map(String::as_str));
        let common = |column: usize| in_common(own, &now[column].1).len();
        let beside = |column: usize| before.iter().all(|row| {
            let mut found = after.iter().filter(|other| other.get(column) == row.get(*name)).peekable();
            found.peek().is_none() || found.any(|other| same(row, other))
        });
        let known = |column: usize| common(column) > 0 && (!figures || !kept.is_empty() && 2 * common(column) > before.len().min(after.len()) && beside(column));
        let free = |column: usize| columns.iter().enumerate().all(|(left, other)| left == *name || *other != Some(column));
        let found: Vec<usize> = (0..now.len()).filter(|column| free(*column) && known(*column)).collect();
        if figures && found.len() > 1 { twice.push(*name); }
        let place = found.into_iter().max_by_key(|column| (common(*column), Reverse(*column)));
        columns[*name] = place;
    }
    let named = |rows: &[Vec<String>], names: &[usize]| rows.iter().map(|row| line(&row_name(row, names), row.iter().enumerate().filter(|(column, _)| !names.contains(column)).map(|(_, cell)| cell.clone()))).collect::<Vec<_>>();
    let rows = match names.iter().map(|name| columns[*name]).collect::<Option<Vec<_>>>() {
        Some(places) => lines(&named(before, names), &named(after, &places), renamed),
        None => {
            // One of the columns with names can still be there.
            let (left, right): (Vec<usize>, Vec<usize>) = columns.iter().enumerate().filter_map(|(left, right)| Some((left, (*right)?))).unzip();
            let rest = |rows: &[Vec<String>], columns: &[usize]| rows.iter().map(|row| columns.iter().map(|column| row.get(*column).cloned()).collect::<Vec<_>>()).collect::<Vec<_>>();
            let (old_rows, new_rows, nothing_new) = (rest(before, &left), rest(after, &right), right.len() == now.len());
            let once = |row: &Vec<_>| [&old_rows, &new_rows].iter().all(|rows| rows.iter().filter(|other| *other == row).count() == 1);
            if renamed || nothing_new && old_rows == new_rows { (0..before.len()).map(Some).collect() }
            else { old_rows.iter().map(|row| new_rows.iter().position(|other| other == row).filter(|_| nothing_new && once(row))).collect() }
        }
    };
    // Of two columns with the same figures nobody can say which one has the names, but both say which row is which.
    for name in twice { columns[name] = None; }
    [std::iter::once(Some(0)).chain(rows.into_iter().map(|row| row.map(|row| row + 1))).collect(), columns]
}

/// Where the rows and the columns of a chart or a table are now.
type Lines = [Vec<Option<usize>>; 2];

/// The first slide of the table that each section belongs to. A long table goes over several slides, which stand one behind the other, have the same header, and
/// titles that differ in nothing but numbers and the names of periods, such as months. So do two tables about two halls or two years, but these have the same
/// names in their rows: a slide with half of its names from those before it, or more, begins another table.
pub(crate) fn tables(sections: &[Section], names: &RowNames<'_>) -> Vec<usize> {
    let (mut firsts, mut known): (Vec<usize>, BTreeSet<String>) = Default::default();
    for (index, section) in sections.iter().enumerate() {
        let goes_on = |before: &Section| [before, section].iter().all(|section| section.layout == Layout::Table) && before.rows.first() == section.rows.first() && !other_words(&before.title, &section.title);
        let before = firsts.last().copied().filter(|_| goes_on(&sections[index - 1]));
        let own: Vec<String> = section.rows.iter().skip(1).map(|row| row_name(row, names.columns(&section.rows))).collect();
        let first = before.filter(|_| 2 * own.iter().filter(|name| known.contains(*name)).count() < own.len());
        if first.is_none() { known.clear(); }
        known.extend(own);
        firsts.push(first.unwrap_or(index));
    }
    firsts
}

/// A row of a table that goes over several slides: its slide and its place there.
type Row = (usize, usize);

/// The table on these slides, with its header once, and where each of its rows stands.
fn joined(sections: &[Section], pages: &[usize]) -> (Vec<Row>, Vec<Vec<String>>) {
    pages.iter().enumerate().flat_map(|(at, page)| sections[*page].rows.iter().enumerate().skip(usize::from(at > 0)).map(move |(row, cells)| ((*page, row), cells.clone()))).unzip()
}

/// The names in these columns that rows on more than one slide have.
fn on_several(places: &[Row], rows: &[Vec<String>], columns: &[usize]) -> BTreeSet<String> {
    let mut found: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for ((page, _), row) in places.iter().zip(rows).skip(1) { found.entry(row_name(row, columns)).or_default().insert(*page); }
    found.into_iter().filter(|(_, pages)| pages.len() > 1).map(|(name, _)| name).collect()
}

/// What a table says: its values in their order, each behind the names of its row and its column, and the same sorted. The names alone are asked for more rarely.
struct Told { values: Vec<[String; 3]>, named: Vec<String>, names: OnceCell<Vec<String>>, rows: OnceCell<BTreeSet<String>> }

impl Told {
    fn of(table: &Section, names: &RowNames<'_>) -> Self {
        let values = values(table, names.columns(&table.rows));
        Self { named: Self::sorted(&values, 3), values, names: OnceCell::new(), rows: OnceCell::new() }
    }

    fn sorted(values: &[[String; 3]], steps: usize) -> Vec<String> {
        let mut told: Vec<String> = values.iter().map(|value| value[..steps].join("\n")).collect();
        told.sort();
        told
    }

    /// The names of row and column beside each value, sorted.
    fn names(&self) -> &[String] { self.names.get_or_init(|| Self::sorted(&self.values, 2)) }

    /// The names of the rows.
    fn rows(&self) -> &BTreeSet<String> { self.rows.get_or_init(|| self.values.iter().map(|[row, ..]| row.clone()).collect()) }

    /// Whether both have the same values in the same order, whatever stands beside them.
    fn has_values_of(&self, other: &Self) -> bool { self.values.iter().map(|[.., value]| value).eq(other.values.iter().map(|[.., value]| value)) }

    /// Whether two tables are the same one: half of the values that both have beside the same names are the same, as in a table of plans whose results are new, or all
    /// of them in their order beside other names.
    fn agrees(&self, other: &Self) -> bool {
        let common = in_common(&self.named, &other.named).len();
        common > 0 && (2 * common >= self.values.len() || 2 * common >= in_common(self.names(), other.names()).len()) || self.has_values_of(other)
    }
}

/// The slides of a report before and after a change. `own` is the new slide that each old one is by now, and `table` has the old slides of its table and the new
/// ones that have it by now. A slide without a table stands alone. `names` has the columns with the names of the rows of each table, by its first slide, and
/// `rows` what `lines` has found out about a whole table: its rows and its columns.
struct Pages<'a> { old: &'a [Section], new: &'a [Section], own: Vec<Option<usize>>, table: Vec<[Vec<usize>; 2]>, names: BTreeMap<usize, Vec<usize>>, rows: BTreeMap<[usize; 2], (BTreeMap<Row, Row>, Vec<Option<usize>>)> }

impl<'a> Pages<'a> {
    fn of(old: &'a [Section], new: &'a [Section], slides: &[Option<usize>]) -> Self {
        let names = RowNames::of([old, new]);
        let mut own = sections(old, new, slides, false, &names);
        let [was, now] = [old, new].map(|sections| tables(sections, &names));
        let pages = |firsts: &[usize], first: usize| (first..firsts.len()).take_while(|page| firsts[*page] == first).collect::<Vec<_>>();
        // Each table as if it stood on one slide, under its first one.
        let whole = |sections: &[Section], firsts: &[usize]| {
            let first = |page: &usize| firsts[*page] == *page && sections[*page].layout == Layout::Table;
            (0..sections.len()).filter(first).map(|first| (first, Section { rows: joined(sections, &pages(firsts, first)).1, ..sections[first].clone() })).collect::<BTreeMap<_, _>>()
        };
        let (tables, others) = (whole(old, &was), whole(new, &now));
        // The new tables that each old one is by now: those that its slides have come to, if they agree, or else the one with most of its values.
        let mut same: BTreeSet<(usize, usize)> = own.iter().enumerate().filter_map(|(page, next)| Some((was[page], now[(*next)?]))).collect();
        let [told, tells] = [&tables, &others].map(|tables| tables.iter().map(|(first, table)| (*first, Told::of(table, &names))).collect::<BTreeMap<_, _>>());
        same.retain(|(first, next)| told.get(first).zip(tells.get(next)).is_some_and(|(one, other)| pages(&was, *first).len() + pages(&now, *next).len() == 2 || one.agrees(other)));
        let (left, tables): (Vec<_>, Vec<_>) = tables.into_iter().filter(|(first, _)| same.iter().all(|(known, _)| known != first)).unzip();
        let (right, others): (Vec<_>, Vec<_>) = others.into_iter().filter(|(first, _)| same.iter().all(|(_, known)| known != first)).unzip();
        same.extend(left.iter().zip(sections(&tables, &others, &vec![None; left.len()], true, &names)).filter_map(|(first, next)| Some((*first, right[next?]))));
        let (taken, mut table) = (own.iter().enumerate().filter_map(|(page, next)| Some(((*next)?, was[page]))).collect::<BTreeMap<_, _>>(), Vec::new());
        for first in (0..old.len()).filter(|page| was[*page] == *page) {
            // Where another table has come to the new one as well, nobody can say whose rows a new slide has.
            let known = |next: &usize| same.iter().filter(|(_, other)| *other == now[*next]).map(|(first, _)| *first).eq([first]);
            let after: Vec<usize> = (0..new.len()).filter(known).filter(|next| taken.get(next).is_none_or(|table| *table == first)).collect();
            let (all, mut free) = (pages(&was, first), after.iter().copied().filter(|next| !taken.contains_key(next)));
            for page in &all { own[*page] = own[*page].or_else(|| free.next()); }
            // A slide that has come to another table stands alone.
            let before: Vec<usize> = all.iter().copied().filter(|page| own[*page].map_or(!after.is_empty(), |next| after.contains(&next))).collect();
            for page in all {
                if !before.contains(&page) { table.push([vec![page], own[page].into_iter().collect()]); continue; }
                let header = own[page].iter().chain(&after).find_map(|next| new[*next].rows.first());
                table.push([before.clone(), after.iter().copied().filter(|next| new[*next].rows.first() == header).collect()]);
            }
        }
        Self { old, new, own, table, names: BTreeMap::new(), rows: BTreeMap::new() }
    }

    /// The columns with the names of the rows in the table on an old slide, as the links on all of its slides tell. It is read alike before and after the change.
    fn names(&mut self, document: &Document, cells: &Cells<'_>, index: usize) -> Vec<usize> {
        let (reports, table) = ([self.old, self.new], &self.table[index]);
        self.names.entry(table[0][0]).or_insert_with(|| {
            let slides: BTreeSet<&str> = table[0].iter().map(|page| document.deck.slides[*page].id.as_str()).collect();
            let header = &reports[0][index].rows[0];
            let links: BTreeSet<(usize, bool, usize)> = document.bindings.iter().filter(|binding| slides.contains(binding.slide_id.as_str())).filter_map(|binding| {
                let column = binding.field.strip_prefix("/rows/")?.split('/').nth(1)?.parse().ok().filter(|column| *column < header.len())?;
                let (name, place) = cells.of_link(binding);
                Some((column, name, place))
            }).collect();
            let rows = [0, 1].map(|side| joined(reports[side], &table[side].iter().copied().filter(|page| reports[side][*page].rows.first() == Some(header)).collect::<Vec<_>>()).1);
            let whole: Vec<Vec<&[Vec<String>]>> = rows.iter().map(|rows| if rows.is_empty() { Vec::new() } else { vec![rows.as_slice()] }).collect();
            names_in(&whole, &links.into_iter().collect::<Vec<_>>())
        }).clone()
    }

    /// Where the rows and the columns of the table on an old slide are now, on each slide that has some of them. The rows are looked for in the whole table. There
    /// the name of rows on several slides, such as that of a sum, does not tell which one is which, and nothing does where the names have been taken out. Such a
    /// row is only known on what its own slide is by now, and so is the header.
    fn lines(&mut self, index: usize, names: &[usize]) -> Vec<(usize, Lines)> {
        let (old, new, own, [before, after]) = (self.old, self.new, &self.own, &self.table[index]);
        if after.iter().all(|next| new[*next].rows.is_empty()) { return Vec::new(); }
        let (rows, columns) = self.rows.entry([before[0], after[0]]).or_insert_with(|| {
            let ((was, before), (now, after)) = (joined(old, before), joined(new, after));
            let [rows, columns] = in_table(&before, &after, names);
            let Some(places) = names.iter().map(|name| *columns.get(*name)?).collect::<Option<Vec<_>>>() else { return (BTreeMap::new(), columns) };
            let (several, others) = (on_several(&was, &before, names), on_several(&now, &after, &places));
            let known = rows.iter().enumerate().skip(1).filter_map(|(row, next)| {
                let next = (*next)?;
                let once = || !several.contains(&row_name(&before[row], names)) && !others.contains(&row_name(&after[next], &places));
                (own[was[row].0] == Some(now[next].0) || once()).then_some((was[row], now[next]))
            }).collect();
            (known, columns)
        });
        let here = own[index].filter(|next| after.contains(next)).map(|next| (next, in_table(&old[index].rows, &new[next].rows, names)));
        let on_own = |row: usize| here.as_ref().and_then(|(next, [lines, _])| Some((*next, (*lines.get(row)?)?)));
        // What the name of another row has found is not free.
        let places: Vec<Option<Row>> = (0..old[index].rows.len()).map(|row| rows.get(&(index, row)).copied().or_else(|| on_own(row).filter(|place| rows.values().all(|other| other != place)))).collect();
        let columns = here.as_ref().map(|(_, [_, own])| own).filter(|own| own.iter().flatten().count() > columns.iter().flatten().count()).unwrap_or(&*columns);
        let lines = |next: usize| places.iter().map(|place| place.filter(|(page, _)| *page == next).map(|(_, line)| line)).collect::<Vec<_>>();
        after.iter().map(|next| (*next, [lines(*next), columns.clone()])).filter(|(_, [rows, _])| rows.iter().any(Option::is_some)).collect()
    }
}

/// What a field is called where these lines stand now.
fn moved(field: &str, [rows, columns]: &Lines) -> Option<String> {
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

/// Where the values of an element of the old slides are now: the slide that its own one is by now, what the old section gave to the element, the columns with
/// the names of the rows if that is a table, whether the text of a metric is something else than its label, and the element that has them by its slide and its ID, with where its
/// lines are if it is a chart or a table. The rows of a table may be on several slides. Any other text goes with its card (`on_card`), of which several elements
/// may have the lines by now.
struct Place { own: Option<usize>, was: Option<Value>, names: Vec<usize>, metric: Option<bool>, on_card: bool, now: Vec<(usize, String, Value, Option<Lines>)> }

impl Place {
    fn of(document: &Document, deck: &Deck, pages: &mut Pages<'_>, slides: &Matched, cells: &Cells<'_>, binding: &SourceBinding) -> Result<Option<Self>> {
        let (id, index, next) = (binding.element_id.as_str(), slides.was.index, slides.now.index);
        let (old, new) = (&pages.old[index], &pages.new[next]);
        let Some(element) = slides.was.element(id) else { return Ok(None) };
        let was = given(old, element).filter(|_| !slides.was.is_beside(element));
        let names = if matches!(element, Element::Table { .. }) && !old.rows.is_empty() { pages.names(document, cells, index) } else { Vec::new() };
        let text = matches!(element, Element::Text { .. } | Element::Shape { .. });
        let metric = figure(slides.was.index, id).filter(|_| text && old.layout == Layout::Metrics);
        let on_card = text && metric.is_none() && slides.speaks(id);
        let now = if was.is_some() {
            let lines = if let Element::Table { .. } = element { pages.lines(index, &names) } else { old.chart.iter().zip(&new.chart).map(|(old, new)| (next, in_chart(old, new))).collect() };
            // The chart of a section has another ID in another design, but there is only one.
            let element = |slide: usize| element_list(&deck.slides[slide].elements).into_iter().find(|other| discriminant(*other) == discriminant(element));
            lines.into_iter().filter_map(|(slide, lines)| Some((slide, element(slide)?, Some(lines)))).collect()
        } else {
            let now = if let Some((place, what)) = &metric {
                // The number of a metric says nothing without the label beside it. It may stand at another place, and has another ID in another design.
                let known = metrics(&slides.was, old).iter().position(|other| other.as_ref() == Some(place));
                let known = known.and_then(|metric| in_metrics(&old.metrics, &new.metrics)[metric]).and_then(|metric| metrics(&slides.now, new).swap_remove(metric)).map(|place| (place, *what));
                slides.now.elements.iter().find(|other| known.is_some() && figure(next, other.bounds().0) == known).copied()
            } else if on_card { None }
            // A chart or a table in a diagram has the rest of it beside it. Anything else has no words.
            else if !words(element).is_empty() { slides.again(id, None).into_iter().find(|(_, whole, _)| *whole).map(|(other, ..)| other) }
            else { slides.counterpart(id, true) };
            now.map(|now| (next, now, None)).into_iter().collect::<Vec<_>>()
        };
        let now = now.into_iter().map(|(slide, now, lines)| Ok((slide, now.bounds().0.to_owned(), serde_json::to_value(now)?, lines))).collect::<Result<_>>()?;
        Ok(Some(Self { own: pages.own[index], was, names, metric: metric.map(|(_, what)| what != "label"), on_card, now }))
    }

    /// The new slide that a value is looked for on: the one with its row, if the table goes over several slides, or else what its own slide is by now.
    fn slide(&self, field: &str) -> Option<usize> {
        let row: Option<usize> = field.strip_prefix("/rows/").and_then(|rest| rest.split('/').next()?.parse().ok());
        let has_it = |lines: &Lines| row.and_then(|row| *lines[0].get(row)?).is_some();
        self.now.iter().find(|(.., lines)| lines.as_ref().is_some_and(has_it)).map(|(slide, ..)| *slide).or(self.own)
    }

    /// Whether a field is a value of a chart, a table or a metric that has a name beside it, and not such a name.
    fn beside_a_name(&self, field: &str) -> bool {
        self.metric.unwrap_or_else(|| match field.split('/').collect::<Vec<_>>()[..] { ["", "series", _, "values", _] => true, ["", "rows", row, column] => row != "0" && !self.names.iter().any(|name| column.parse() == Ok(*name)), _ => false })
    }

    /// The element and the field that say now what the link is about.
    fn follow(&self, slides: &Matched, binding: &SourceBinding) -> Result<Option<(String, String)>> {
        const TEXT: &str = "/text";
        let says = |value: Option<&Value>| value.is_some_and(|value| equal(value, &binding.value));
        let line = |line: usize, rest: &str| format!("/format/paragraphs/{line}/{rest}");
        let field = binding.field.as_str();
        let Some(slide) = self.slide(field) else { return Ok(None) };
        // Somebody may have put another chart on the slide, or other numbers into it. These are gone with the slide.
        if self.was.as_ref().is_some_and(|was| !says(was.pointer(field))) { return Ok(None); }
        if self.on_card {
            // The whole text of an element may be one of several lines of another by now, or the other way round.
            let (own, rest) = match field.splitn(5, '/').collect::<Vec<_>>()[..] { ["", "format", "paragraphs", own, rest] => (own.parse().ok(), rest), _ => (None, "runs/0/text") };
            // Where somebody has changed the card, or its design has, the value itself may be the only one that tells.
            let value = binding.value.as_str().map(|value| value.split_whitespace().collect::<String>()).filter(|value| !value.is_empty());
            for (element, whole, now) in slides.again(&binding.element_id, own).into_iter().chain(value.and_then(|value| slides.only(&binding.element_id, &value))) {
                let (in_all, in_line) = (whole.then(|| if own.is_some() { TEXT } else { field }.to_owned()), now.map(|now| line(now, rest)));
                let (fields, now) = (if own.is_some() { [in_line, in_all] } else { [in_all, in_line] }, serde_json::to_value(element)?);
                if let Some(field) = fields.into_iter().flatten().find(|field| says(now.pointer(field))) { return Ok(Some((element.bounds().0.to_owned(), field))); }
            }
            return Ok(None);
        }
        let Some((_, id, now, lines)) = self.now.iter().find(|(other, ..)| *other == slide) else { return Ok(None) };
        let fields = match lines { Some(lines) => vec![moved(field, lines)], None => vec![Some(field.to_owned()), Some(TEXT.to_owned()), Some(line(0, "runs/0/text"))] };
        Ok(fields.into_iter().flatten().find(|field| says(now.pointer(field))).map(|field| (id.clone(), field)))
    }
}

/// The cells that the notes of a slide name, where they name this file.
fn selection<'a>(notes: &'a str, source: &SourceDocument) -> Option<&'a str> {
    notes.rsplit_once(&format!("\n\nSource ID: {}\nSelection: ", source.id)).and_then(|(_, rest)| rest.lines().next())
}

/// The links of a document, which was made from the report `before` and looked like `made` then, that still hold for the slides that its changed report has become.
/// `which` tells which one of these each slide is. They name the files in their notes as the old ones did, and the issues tell which links are gone.
pub(crate) fn carry(document: &Document, made: Option<&CompiledReport>, before: &ReportInput, report: &ReportInput, compiled: &mut CompiledReport, which: &[Option<usize>]) -> Result<Vec<SourceBinding>> {
    if document.sources.is_empty() { return Ok(Vec::new()); }
    let mut pages = Pages::of(&before.sections, &report.sections, which);
    let (cells, mut places, mut kept, mut followed) = (Cells::of(document), BTreeMap::new(), Vec::new(), Vec::new());
    // What stands where on the slides with links that the changed report still has. One that is gone may have had rows that others of its table have now.
    let with_links: BTreeSet<&str> = document.bindings.iter().map(|binding| binding.slide_id.as_str()).collect();
    let mut slides = BTreeMap::new();
    for (index, slide) in document.deck.slides.iter().enumerate().filter(|(_, slide)| with_links.contains(slide.id.as_str())) {
        let Some(section) = pages.own.get(index).and_then(|own| own.or_else(|| pages.table[index][1].first().copied())) else { continue };
        let [was, now] = [Side::of(index, slide, &before.sections[index], &document.parts, made), Side::of(section, &compiled.deck.slides[section], &report.sections[section], &compiled.parts, None)];
        slides.insert(slide.id.as_str(), Matched::of(was, now));
    }
    // The charts, the tables and the metrics of a slide with values that come from a file, with whether one of these is left.
    let mut valued: BTreeMap<(&str, &str), bool> = BTreeMap::new();
    for binding in &document.bindings {
        let element = (binding.slide_id.as_str(), binding.element_id.as_str());
        let slide = slides.get(element.0);
        let place = match (places.entry(element), slide) {
            (Entry::Occupied(entry), _) => entry.into_mut(),
            (Entry::Vacant(entry), Some(slides)) => entry.insert(Place::of(document, &compiled.deck, &mut pages, slides, &cells, binding)?),
            (Entry::Vacant(entry), None) => entry.insert(None),
        };
        let next = match place.as_ref().zip(slide) { Some((place, slides)) => place.follow(slides, binding)?, None => None };
        // Each text of a metric is an element of its own, and an ID is never empty.
        let element = if place.as_ref().is_some_and(|place| place.metric.is_some()) { (element.0, "") } else { element };
        if place.as_ref().is_some_and(|place| place.beside_a_name(&binding.field)) { *valued.entry(element).or_default() |= next.is_some(); }
        followed.push((binding, element, place.as_ref().and_then(|place| place.slide(&binding.field)), next));
    }
    // The new slides where the links of each old one to each file stand by now, and the cells of each file that lose one.
    let mut linked: BTreeMap<(&str, &str), BTreeSet<usize>> = BTreeMap::new();
    let mut lost: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (binding, element, section, next) in followed {
        // The names beside values that are all others say nothing about where these come from.
        let next = next.filter(|_| valued.get(&element) != Some(&false));
        let on = linked.entry((&binding.slide_id, &binding.source_id)).or_default();
        if let Some((section, (element_id, field))) = section.zip(next) {
            on.insert(section);
            kept.push(SourceBinding { slide_id: compiled.deck.slides[section].id.clone(), element_id, field, stale: false, ..binding.clone() });
        } else {
            let section = section.map(|section| format!(" in report.sections[{section}]"));
            lost.entry(&binding.source_id).or_default().push(format!("{}{}", binding.locator, section.unwrap_or_default()));
        }
    }
    for source in &document.sources {
        // The lines that name the file go with the links. Those of a slide that had none go with the slide. Rows of several slides can stand on one by now.
        let mut noted = BTreeSet::new();
        for (slide, own) in document.deck.slides.iter().zip(&pages.own) {
            let Some(selection) = selection(&slide.notes, source) else { continue };
            for section in linked.get(&(slide.id.as_str(), source.id.as_str())).cloned().unwrap_or_else(|| own.iter().copied().collect()) {
                let notes = &mut compiled.deck.slides[section].notes;
                // Whoever gives the notes of the slide back with the report gives these lines as well.
                if !noted.insert((section, selection)) || self::selection(notes, source) == Some(selection) { continue; }
                let longer = format!("{notes}{}", source_note(source, selection));
                if valid_text(&longer, 8000).is_ok() { *notes = longer; continue; }
                compiled.issues.push(Issue { severity: "warning".into(), code: "SOURCE_NOTE_LEFT_OUT".into(), message: format!("report.sections[{section}].notes leaves no room for the lines that name the cells of {}; the notes of a slide hold 8000 characters", source.name) });
            }
        }
        let Some(cells) = lost.get(source.id.as_str()) else { continue };
        let all = document.bindings.iter().filter(|binding| binding.source_id == source.id).count();
        let (first, more) = (cells.iter().take(3).cloned().collect::<Vec<_>>().join(", "), if cells.len() > 3 { format!(" and {} more", cells.len() - 3) } else { String::new() });
        compiled.issues.push(Issue { severity: "warning".into(), code: "SOURCE_BINDINGS_REMOVED".into(), message: format!("{} of the {all} values that come from cells of {} are not linked to them any more, for the changed report has others in their place or beside them, names them otherwise or leaves them out, or a slide has them with a number in front or on two lines: {first}{more}. The file itself stays in the presentation", cells.len(), source.name) });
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
    fn a_table_is_known_again_in_another_order() {
        let read = |rows: &str| rows.split(" / ").map(|row| row.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).collect::<Vec<_>>();
        let told = |found: [Vec<Option<usize>>; 2]| found.map(|lines| lines.into_iter().map(|line| line.map_or("-".into(), |line| line.to_string())).collect::<Vec<_>>().join(" "));
        let old = "City Sales Cost / Tokyo 12 7 / Osaka 8 5 / Kobe 2 5";
        for (new, rows, columns) in [
            (old, "0 1 2 3", "0 1 2"), ("City Cost Sales / Tokyo 7 12 / Osaka 5 8 / Kobe 5 2", "0 1 2 3", "0 2 1"),
            // The names of the rows no longer stand in front, and the rows have another order as well.
            ("Sales City Cost / 12 Tokyo 7 / 8 Osaka 5 / 2 Kobe 5", "0 1 2 3", "1 0 2"), ("Cost Sales City / 5 2 Kobe / 7 12 Tokyo / 5 8 Osaka", "0 2 3 1", "2 1 0"),
            ("Rank City Sales Cost / 1 Tokyo 12 7 / 2 Osaka 8 5 / 3 Kobe 2 5", "0 1 2 3", "1 2 3"), ("Cost City / 5 Osaka / 7 Tokyo", "0 2 1 -", "1 - 0"),
            // Their column has another name, at its place or at another one, and other values as well.
            ("Town Sales Cost / Tokyo 12 7 / Osaka 9 5 / Kobe 2 5", "0 1 2 3", "0 1 2"), ("Sales Town Cost / 12 Tokyo 7 / 2 Kobe 5 / 9 Osaka 5", "0 1 3 2", "1 0 2"),
            // The names are in another language, in a column with another name at another place: known only where all values stand in their rows.
            ("売上 都市 / 12 東京 / 8 大阪 / 2 神戸", "0 - - -", "- - -"), ("Sales 都市 Cost / 12 東京 7 / 8 大阪 5 / 2 神戸 5", "0 1 2 3", "- 0 2"), ("Sales 都市 Cost / 12 東京 7 / 9 大阪 5 / 2 神戸 5", "0 - - -", "- 0 2"),
            // Without the names a row is known by what is left of it, but not in a table that has others.
            ("Sales Cost / 2 5 / 12 7 / 8 5", "0 2 3 1", "- 0 1"), ("Cost / 7 / 5 / 5", "0 1 2 3", "- - 0"),
            // Two rows have this cost, and nobody can say whose it is.
            ("Cost / 5 / 7", "0 2 - -", "- - 0"), ("Person Sales Cost / Abe 12 7 / Ito 8 5 / Ono 2 6", "0 - - -", "- 1 2"),
            // Another subject with the same names.
            ("City Visitors / Tokyo 30 / Osaka 20 / Kobe 10", "0 1 2 3", "0 - -"),
        ] { assert_eq!(told(in_table(&read(old), &read(new), &[0])), [rows, columns], "{new}"); }
        // The names of the rows in another language: all values stand in their rows, and at their place or not.
        for (new, columns) in [("City Sales Cost / 東京 12 7 / 大阪 8 5 / 神戸 2 5", "0 1 2"), ("City Cost Sales / 東京 7 12 / 大阪 5 8 / 神戸 5 2", "0 2 1"), ("都市 売上 費用 / 東京 12 7 / 大阪 8 5 / 神戸 2 5", "- 1 2")] {
            assert_eq!(told(in_table(&read(old), &read(new), &[0])), ["0 1 2 3", columns], "{new}");
        }
        // A rank stands in front of the names by now. Kobe is the second then, with the cost that Osaka had.
        let ranked = "Rank City Sales Cost / 1 Tokyo 12 7 / 2 Osaka 8 5 / 3 Kobe 2 5";
        for (new, rows, columns) in [
            (ranked, "0 1 2 3", "0 1 2 3"), ("Rank City Sales Cost / 1 Tokyo 12 7 / 2 Kobe 9 5 / 3 Osaka 1 5", "0 1 3 2", "0 1 2 3"), ("City Sales Cost / Kobe 2 5 / Tokyo 12 7 / Osaka 8 5", "0 2 3 1", "- 0 1 2"),
            ("Rank 都市 Sales Cost / 1 東京 12 7 / 2 大阪 8 5 / 3 神戸 2 5", "0 1 2 3", "0 - 2 3"), ("Rank Town Sales Cost / 1 Tokyo 12 7 / 2 Kobe 9 5 / 3 Osaka 1 5", "0 1 3 2", "0 1 2 3"),
        ] { assert_eq!(told(in_table(&read(ranked), &read(new), &[1])), [rows, columns], "{new}"); }
        // Weeks are figures. Under another header they are the same ones only where each has its values beside it.
        for (new, rows, columns) in [
            ("Week Sales / 3 2 / 1 3 / 2 1", "0 2 3 1", "0 1"), ("Sales Week / 3 1 / 1 2 / 9 3", "0 1 2 3", "1 0"), ("Sales Period / 1 2 / 3 1 / 2 3 / 8 4", "0 2 1 3", "1 0"),
            ("Rank Sales / 1 3 / 2 2 / 3 1", "0 - - -", "- 1"), ("Rank Sales / 1 3 / 3 1 / 2 2", "0 1 2 3", "- 1"), ("Period / 1 / 2 / 3", "0 - - -", "- -"),
            // One week is gone. A level that is the number of the right week once is no week.
            ("Period Sales / 3 2 / 2 1", "0 - 2 1", "0 1"), ("Level Sales / 2 1 / 5 3 / 5 2", "0 - - -", "- 1"),
            // Rows are numbered from now on, and one of the two columns has the weeks. Both say that the third week is gone.
            ("No Period Sales / 1 1 3 / 2 2 1", "0 1 2 -", "- 2"), ("No Period Sales / 1 3 2 / 2 1 3 / 3 2 1", "0 2 3 1", "1 2"),
        ] { assert_eq!(told(in_table(&read("Week Sales / 1 3 / 2 1 / 3 2"), &read(new), &[0])), [rows, columns], "{new}"); }
        // Day and shift are the names together. Two people change places, the days do so under other headers, or both columns stand somewhere else.
        let roster = "Day Shift Person Hours / Mon early Abe 8 / Mon late Ito 6 / Tue early Ito 8 / Tue late Abe 6";
        for (new, rows, columns) in [
            ("Day Shift Person Hours / Mon early Ito 8 / Mon late Abe 6 / Tue early Abe 8 / Tue late Ito 6", "0 1 2 3 4", "0 1 2 3"),
            ("Date Turn Person Hours / Tue early Abe 8 / Tue late Ito 6 / Mon early Ito 8 / Mon late Abe 6", "0 3 4 1 2", "0 1 2 3"),
            ("No Shift Day Hours / 1 late Tue 6 / 2 early Mon 9 / 3 early Tue 8", "0 2 - 3 1", "2 1 - 3"),
            // Another day at the place of the first one has its rows only where nothing else is new.
            ("Day Shift Person Hours / Wed early Abe 8 / Wed late Ito 6 / Tue early Ito 8 / Tue late Abe 6", "0 1 2 3 4", "0 1 2 3"), ("Day Shift Person Hours / Wed early Abe 8 / Wed late Ito 6 / Tue early Ito 8 / Tue late Abe 7", "0 - - 3 4", "0 1 2 3"),
            // The days are left out. What is left of a row says which one it is, unless it has another number.
            ("Shift Person Hours / late Abe 6 / early Ito 8 / late Ito 6 / early Abe 8", "0 4 3 2 1", "- 0 1 2"), ("Shift Person Hours / late Abe 7 / early Ito 8 / late Ito 6 / early Abe 8", "0 4 3 2 -", "- 0 1 2"),
        ] { assert_eq!(told(in_table(&read(roster), &read(new), &[0, 1])), [rows, columns], "{new}"); }
    }

    #[test]
    fn the_names_of_the_rows_are_told_from_what_stands_beside_them() {
        let read = |rows: &str| rows.split(" / ").map(|row| row.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).collect::<Vec<_>>();
        for (rows, links, expected) in [
            // The cells that a chart has its names from, also where they are figures.
            ("Rank City Sales / 1 Tokyo 12 / 2 Osaka 8", &[(1, true, 0), (2, false, 1)][..], 1), ("Sales Week / 12 1 / 8 2", &[(0, false, 1), (1, true, 0)], 1),
            // There is no chart any more.
            ("Rank City Sales / 1 Tokyo 12 / 2 Osaka 8", &[(1, false, 0), (2, false, 1)], 1), ("Sales City / 12 Tokyo / 8 Osaka", &[(0, false, 1), (1, false, 0)], 1), ("Year Units / 2025 12 / 2026 8", &[(0, false, 0), (1, false, 1)], 0),
            // The names are not from the file: in another language, or left out by whoever made the links.
            ("都市 売上 / 東京 12 / 大阪 8", &[(1, false, 1)], 0), ("順位 都市 売上 / 1 東京 12 / 2 大阪 8", &[(2, false, 1)], 1), ("Quarter Sales Owner / Q1 12 Abe / Q2 8 Ito", &[(1, false, 1)], 0), ("City Sales / Tokyo 12", &[], 0),
            // Years behind a rank or a share, and years that nothing is linked to. A rank says nothing about a row either where the names have no links behind it.
            ("Rank Year Units / 1 2025 12 / 2 2026 8", &[(1, false, 0), (2, false, 1)], 1), ("Rank Units Year / 1 12 2025 / 2 8 2026", &[(1, false, 1), (2, false, 0)], 2), ("Share Year Units / 60% 2025 12 / 40% 2026 8", &[(1, false, 0), (2, false, 1)], 1),
            ("Year Units / 2025 12 / 2026 8", &[(1, false, 1)], 0), ("Rank Units City / 1 12 Tokyo / 2 8 Osaka", &[(1, false, 1)], 2), ("Rank Units Cost / 1 12 7 / 2 8 5", &[(1, false, 1), (2, false, 2)], 1),
            // Several rows have the same word: a state behind numbered tickets or weeks, or a region that somebody has put in front of the cities.
            ("Ticket State / T1 open / T2 done / T3 open", &[(0, false, 0), (1, false, 1)], 0), ("Ticket State / T1 open / T2 done / T3 open", &[(1, false, 1)], 0), ("Week State / 1 open / 2 done / 3 open", &[(0, false, 0), (1, false, 1)], 0),
            ("Region City Sales / East Tokyo 12 / West Osaka 8 / East Nagoya 5", &[(1, false, 0), (2, false, 1)], 1), ("Region City Sales / East Tokyo 12 / West Osaka 8 / East Nagoya 5", &[(1, false, 2), (2, false, 3)], 1),
            // Weights and shares are no names, even if each row has another one. A dash is no word.
            ("City Weight / Tokyo 12kg / Osaka 8kg / Tokyo 5kg", &[(0, false, 0), (1, false, 1)], 0), ("Year Units / 2025 12 / 2026 - / 2027 8", &[(0, false, 0), (1, false, 1)], 0),
            // Nothing tells the rows apart better than something else. Words go before ranks, and what comes from the first column of the file before others.
            ("Rank City Sales / 1 Tokyo 12 / 2 Osaka 8", &[(0, false, 0), (1, false, 1), (2, false, 2)], 1), ("順位 都市 売上 / 1位 東京 12 / 2位 大阪 8", &[(1, false, 1), (2, false, 2)], 1), ("Owner Quarter Sales / Abe Q1 12 / Ito Q2 8", &[(1, false, 0), (2, false, 1)], 1),
            // One of ten cities stands in two rows, each with another rank.
            ("Rank City / 1 Tokyo / 2 Osaka / 3 Kobe / 4 Nara / 5 Otaru / 6 Akita / 7 Izumo / 8 Gifu / 9 Mito / 10 Tokyo", &[(0, false, 0), (1, false, 1)], 1),
        ] { assert_eq!(names_in(&[vec![&read(rows)[..]]], links), [expected], "{rows} {links:?}"); }
        for (entries, expected) in [("1 2 3", true), ("Q1 Q2", true), ("2025年 2026年", true), ("1,280 12%", true), ("Tokyo Osaka", false), ("Tokyo", false), ("1st 2nd", false), ("一月 二月", false), ("12 none", false), ("", true)] {
            assert_eq!(counts(entries.split(' ')), expected, "{entries}");
        }
    }

    /// Where no column tells the rows apart alone, the first ones that do so together have their names.
    #[test]
    fn the_names_of_the_rows_can_stand_in_several_columns() {
        let read = |rows: &str| rows.split(" / ").map(|row| row.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).collect::<Vec<_>>();
        for (before, after, expected) in [
            // Whoever has the shift or leads the team is no name, also where everybody is there only once.
            (&["Day Shift Person Hours / Mon early Abe 8 / Mon late Ito 6 / Tue early Ueda 8 / Tue late Kato 6"][..], &[][..], &[0, 1][..]), (&["Quarter Team Lead Tickets / Q1 Sales Ono 12 / Q1 Lab Ito 4 / Q2 Sales Hara 12 / Q2 Lab Mori 6"], &[], &[0, 1]),
            (&["Region Month Units Owner / East April 12 Abe / East May 8 Ito / West April 12 Ueda / West May 9 Kato"], &[], &[0, 1]), (&["Region Office Month Units / East Mito April 7 / East Mito May 8 / East Ota April 6 / West Uji April 5 / West Uji May 5"], &[], &[1, 2]),
            // Weeks, years and times are figures, and names in front of words. What only numbers the rows is none.
            (&["Week Shift Person / 36 early Abe / 36 late Ito / 37 early Ueda / 37 late Kato"], &[], &[0, 1]), (&["Team Year Lead / Sales 2025 Abe / Sales 2026 Ito / Lab 2025 Ueda / Lab 2026 Kato"], &[], &[0, 1]),
            (&["Day Time Person / Mon 8:00 Abe / Mon 13:00 Ito / Tue 8:00 Ueda / Tue 13:00 Kato"], &[], &[0, 1]), (&["Phase No Task / Plan 1 Hall / Plan 2 Print / Build 1 Shelves / Build 2 Cables"], &[], &[2]),
            // What is in stock is no name behind the weeks, whatever stands behind it, and neither is a state with the one who has it.
            (&["Week Sales Stock State / 1 78 7 done / 2 70 7 open / 3 72 3 done / 4 37 8 open"], &[], &[0]), (&["Week Tickets State Owner / 36 12 open Abe / 37 14 done Ito / 38 9 open Ito / 39 11 done Abe"], &[], &[0]),
            (&["店舗 月 件数 / 本店 4月 12 / 本店 5月 7 / 駅前店 4月 9 / 駅前店 5月 5"], &[], &[0, 1]), (&["Town Weight Boxes / Mito 12kg 5 / Mito 14kg 7 / Osaka 12kg 6 / Kobe 14kg 8"], &[], &[0]),
            // Neither are a weight in each week, and numbers that seldom repeat.
            (&["Week Weight State / 1 47kg open / 2 66kg done / 3 56kg done / 4 51kg open"], &[], &[0]), (&["Visitors Sales Name / 7 3 Abe / 9 4 Ito / 7 6 Ono / 9 6 Mori"], &[], &[2]),
            // One column is enough where it tells the rows apart alone. One name in ten may stand in two rows, but not one in four.
            (&["Region Town Sales / East Chiba 12 / East Mito 8 / West Osaka 5 / West Kobe 9"], &[], &[1]), (&["Town State Sales / Mito open 12 / Mito done 8 / Osaka open 5 / Kobe open 9"], &[], &[0, 1]),
            // A slide that has each region only once says nothing about the whole table, and neither does a table with a row less.
            (&["Region Town / East Chiba / East Mito", "Region Town / West Osaka / North Otaru"], &[], &[1]), (&["Phase Task / Plan Hall / Plan Print / Build Shelves"], &["Phase Task / Plan Hall / Build Shelves"], &[1]),
            // Each hall has the same days, on a slide of its own.
            (&["Day Guide / Mon Abe / Tue Ito / Wed Abe", "Day Guide / Mon Ito / Tue Abe / Wed Ito"], &[], &[0]),
        ] {
            let [was, now] = [before, after].map(|slides| slides.iter().map(|rows| read(rows)).collect::<Vec<_>>());
            let links: Vec<_> = (0..was[0][0].len()).map(|column| (column, false, column)).collect();
            assert_eq!(names_in(&[was, now].each_ref().map(|slides| slides.iter().map(Vec::as_slice).collect()), &links), expected, "{before:?} {after:?}");
        }
    }

    #[test]
    fn dates_are_told_from_amounts() {
        for entry in ["2026", "2026-04", "2026-04-01", "2026/4/1", "1.4.2026", "4/1", "2026年", "2026年4月", "4月", "10月", "４月", "4月1日", "36週", "13時", "2Q", "1H", "8:00"] { assert!(is_dated(entry), "{entry}"); }
        for entry in ["", "12", "1200", "3.5", "1.200.000", "40/50", "3-5", "3年", "3か月", "3週間", "2時間", "12 kg", "40 件", "5Q", "2h", "4,800", "-5"] { assert!(!is_dated(entry), "{entry}"); }
    }

    /// Two diagrams that only look alike must not be taken for one. Whoever gives a part a new setting adds its name to `SETTINGS`.
    #[test]
    fn the_settings_of_all_parts_are_no_content() {
        /// Whether a field takes nothing but one of a few words of the program.
        fn choice(field: &Value, all: &Value) -> bool {
            if let Some(name) = field["$ref"].as_str() { return choice(&all["$defs"][name.rsplit('/').next().unwrap()], all); }
            let any = |name: &str| field[name].as_array().is_some_and(|choices| choices.iter().filter(|choice| choice["type"] != "null").all(|one| one["const"].is_string() || choice(one, all)));
            field["enum"].as_array().is_some_and(|words| words.iter().all(|word| word.is_string() || word.is_null())) || any("oneOf") || any("anyOf")
        }
        fn fields(value: &Value, found: &mut Vec<(String, Value)>) {
            if let Some(properties) = value["properties"].as_object() { found.extend(properties.iter().map(|(name, field)| (name.clone(), field.clone()))); }
            match value { Value::Array(values) => values.iter().for_each(|value| fields(value, found)), Value::Object(values) => values.values().for_each(|value| fields(value, found)), _ => {} }
        }
        let mut schema = serde_json::to_value(schemars::schema_for!(PartData)).unwrap();
        // Of a graph only the labels are read.
        schema["$defs"].as_object_mut().unwrap().retain(|name, _| !name.starts_with("Graph") || name == "GraphIcon");
        let mut found = Vec::new();
        fields(&schema, &mut found);
        let settings: BTreeSet<&str> = found.iter().filter(|(_, field)| choice(field, &schema)).map(|(name, _)| name.as_str()).collect();
        assert!(settings.contains("status") && settings.contains("shape") && settings.iter().all(|name| SETTINGS.contains(name)), "{settings:?}");
        assert!(SETTINGS.windows(2).all(|pair| pair[0] < pair[1]) && SETTINGS.iter().all(|name| found.iter().any(|(field, _)| field == name)), "{found:?}");
    }

    #[test]
    fn what_people_read_on_a_diagram_is_its_content() {
        let read = |preset: &str, data: Value| { let mut said = texts(&content(&serde_json::from_value(json!({"title": "T", "layout": "diagram", "part": {"preset": preset, "data": data}})).unwrap())); said.sort(); said.join("|") };
        for (preset, data, expected) in [
            ("flow/swimlane", json!({"kind": "swimlane", "lanes": ["Sales", "Stock"], "steps": [{"id": "a", "label": "Order", "lane": 0, "shape": "event"}, {"id": "b", "label": "Send", "lane": 1}], "flows": [{"from": "a", "to": "b", "label": "Paid"}]}), "Order|Paid|Sales|Send|Stock"),
            ("list/checklist", json!({"kind": "checklist", "items": [{"label": "Badge", "status": "done", "owner": "Abe"}, {"label": "Desk", "detail": "Third floor"}], "words": {"done": "Ready", "open": "Not yet", "blocked": "Waits", "na": "Not needed", "owner": "Who", "due": "When"}}), "Abe|Badge|Desk|Third floor"),
            ("before-after/shift", json!({"kind": "shift_rows", "from_label": "Today", "to_label": "Then", "rows": [{"from": "Paper", "to": "App"}, {"from": "Phone", "to": "Chat"}]}), "App|Chat|Paper|Phone"),
            ("diagram/architecture", json!({"kind": "diagram", "graph": {"version": 1, "title": "Overview", "nodes": [{"id": "a", "label": "Web", "detail": "Two servers", "x": 0, "y": 0, "width": 200, "height": 100}, {"id": "b", "label": "Data", "x": 400, "y": 0, "width": 200, "height": 100}], "edges": [{"id": "e", "source": "a", "target": "b", "label": "reads"}]}}), "Data|Overview|Two servers|Web|reads"),
        ] { assert_eq!(read(preset, data), expected, "{preset}"); }
    }

    /// The links of a slide that is known go with it. Where nobody knows it, most of its values have to stand beside the same names.
    #[test]
    fn links_are_looked_for_on_the_slide_or_where_most_of_its_values_are() {
        let chart = |title: &str, names: [&str; 3], values: [u32; 3]| json!({"title": title, "layout": "chart", "chart": {"kind": "column", "categories": names, "series": [{"name": "Sales", "values": values}]}});
        let table = |title: &str, header: [&str; 2], cells: [&str; 2]| json!({"title": title, "layout": "table", "rows": [header, [cells[0], cells[1]]]});
        let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
        let read = |sections: &[Value]| sections.iter().map(|section| serde_json::from_value(section.clone()).unwrap()).collect::<Vec<Section>>();
        let (cities, others) = (["Tokyo", "Osaka", "Kobe"], ["東京", "大阪", "神戸"]);
        let (sales, visits) = (chart("Sales", cities, [12, 8, 2]), chart("Visits", cities, [30, 20, 10]));
        for (old, new, slides, expected) in [
            // The titles say which slide is which, though both have other numbers now and one of these was on the other slide.
            (&[sales.clone(), visits.clone()][..], &[chart("Visits", cities, [31, 8, 11]), chart("Sales", cities, [30, 9, 3])][..], &[Some(1), Some(0)][..], &[Some(1), Some(0)][..]),
            // Nobody knows the slide: two of three values are enough, and one is not, whatever stands beside it.
            (&[sales.clone()], &[chart("Mostly Tokyo", cities, [12, 8, 3])], &[None], &[Some(0)]), (&[sales.clone()], &[chart("Staff", cities, [12, 9, 3])], &[None], &[None]),
            // All values in their order beside names in another language, and only most of them.
            (&[sales.clone()], &[chart("売上", others, [12, 8, 2])], &[None], &[Some(0)]), (&[sales.clone()], &[chart("売上", others, [12, 8, 3])], &[None], &[None]),
            // One value under another name can be anything.
            (&[table("Users", ["City", "Users"], ["Tokyo", "800"])], &[table("Rooms", ["Office", "Rooms"], ["Osaka", "800"])], &[None], &[None]),
            // A slide that is known goes before one with the same values, and one that has another layout now comes last.
            (&[sales.clone()], &[sales.clone(), chart("Sales", cities, [1, 1, 1])], &[Some(1)], &[Some(1)]), (&[sales.clone()], &[say("Sales", "Tokyo has most of them."), sales.clone()], &[Some(0)], &[Some(1)]),
            (&[sales.clone()], &[say("Sales", "Tokyo has most of them.")], &[Some(0)], &[Some(0)]), (&[say("Sales", "Tokyo: 12")], &[visits.clone(), say("Our sales", "Tokyo: 12")], &[None], &[Some(1)]),
        ] { let (old, new) = (read(old), read(new)); assert_eq!(sections(&old, &new, slides, false, &RowNames::of([&old, &new])), expected, "{old:?} {new:?}"); }
        // A table over all its slides, with eight rows and with three. Two values that both have can be anything, also where that is most of the shorter one.
        let list = |values: &[u32]| json!({"title": "Sales", "layout": "table", "rows": std::iter::once(["City".to_owned(), "Sales".to_owned()]).chain(values.iter().enumerate().map(|(row, value)| [format!("Town {row}"), value.to_string()])).collect::<Vec<_>>()});
        let long = list(&[12, 8, 2, 30, 20, 10, 5, 4]);
        for (short, whole, expected) in [(&[12, 8, 2][..], true, Some(0)), (&[12, 8, 2], false, None), (&[12, 8, 3], true, None), (&[12, 8, 2, 31, 21, 11], true, None)] {
            for (old, new) in [(list(short), long.clone()), (long.clone(), list(short))] { let (old, new) = (read(&[old]), read(&[new])); assert_eq!(sections(&old, &new, &[None], whole, &RowNames::of([&old, &new])), [expected], "{short:?} {whole}"); }
        }
        // Another year has come and the oldest one has gone. What both have is as before, but that says nothing on a single slide, or where only two rows are in both. One of
        // two columns with new numbers can belong to another table.
        let two = |header: &str, rows: &str| json!({"title": "Sales", "layout": "table", "rows": format!("{header} / {rows}").split(" / ").map(|row| row.split(' ').collect::<Vec<_>>()).collect::<Vec<_>>()});
        for (old, new, expected) in [
            (two("City 2025 2026", "Tokyo 12 14 / Osaka 8 9 / Kobe 2 5"), two("City 2026 2027", "Tokyo 14 17 / Osaka 9 11 / Kobe 5 6"), Some(0)), (two("City Plan Actual", "Tokyo 12 14 / Osaka 8 9 / Kobe 2 5"), two("City Plan Actual", "Tokyo 12 17 / Osaka 8 11 / Kobe 2 6"), None),
            (two("City 2025 2026", "Tokyo 12 14 / Osaka 8 9 / Kobe 2 5"), two("City 2026 2027", "Tokyo 14 17 / Osaka 9 11 / Nara 5 6"), None),
        ] { let (old, new) = (read(&[old]), read(&[new])); assert_eq!([true, false].map(|whole| sections(&old, &new, &[None], whole, &RowNames::of([&old, &new]))), [[expected], [None]], "{old:?} {new:?}"); }
    }

    /// The slides of a long table belong together. Those of another table do not, nor those with the same names.
    #[test]
    fn a_long_table_goes_over_several_slides() {
        for (slides, expected) in [
            (&[("Cities 1", "City", "Tokyo Osaka"), ("Cities 2", "City", "Kobe Nara"), ("Cities 3", "City", "Otaru")][..], &[0, 0, 0][..]), (&[("Cities", "City", "Tokyo Osaka Total"), ("Cities", "City", "Kobe Nara Total")], &[0, 0]),
            (&[("Cities 1", "City", "Tokyo Osaka"), ("Towns 2", "City", "Kobe Nara")], &[0, 1]), (&[("Cities 1", "City", "Tokyo Osaka"), ("Cities 2", "Town", "Kobe Nara")], &[0, 1]), (&[("Hall 1", "Day", "Monday Tuesday"), ("Hall 2", "Day", "Monday Friday")], &[0, 1]),
            (&[("2025 (1)", "City", "Tokyo Osaka"), ("2025 (2)", "City", "Kobe Nara"), ("2026 (1)", "City", "Osaka Kobe"), ("2026 (2)", "City", "Nara Tokyo")], &[0, 0, 2, 2]),
        ] {
            let read = |(title, header, names): &(&str, &str, &str)| serde_json::from_value::<Section>(json!({"title": title, "layout": "table", "rows": std::iter::once(*header).chain(names.split(' ')).map(|name| [name, "1"]).collect::<Vec<_>>()})).unwrap();
            let sections: Vec<Section> = slides.iter().map(read).collect();
            assert_eq!(tables(&sections, &RowNames::of([&sections, &[]])), expected, "{slides:?}");
        }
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
