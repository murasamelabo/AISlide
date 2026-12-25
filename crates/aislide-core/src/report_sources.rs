//! The files that a report was made from, when its slides are made anew. A link says from which cell of a file a value on a slide comes, and it names the
//! slide, the element and the place in it. All of these can be others afterwards, so a link goes with its value: to where the changed report says the same.
//! Where it says something else there is no link any more, and the caller is told so.
use crate::{canonical::equal, data_report::{source_note, SourceBinding}, document::Document, model::{valid_text, Element, Issue}, parts::PartData, report::{CompiledReport, Layout, Metric, ReportChart, ReportInput, Section}, report_cards::{self, figure, words, Matched, Side}, sources::SourceDocument, Result};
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

/// Which section of the changed report each old one has become: one of the same layout that says most of what it said, and of several the nearest.
pub(crate) fn sections(old: &[Section], new: &[Section]) -> Vec<Option<usize>> {
    let with_title = |section: &Section| { let mut said = texts(&content(section)); if !section.title.is_empty() { said.push(section.title.clone()); } said.sort(); said };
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
    let letters: BTreeSet<String> = entries.iter().map(|entry| entry.chars().filter(|character| character.is_alphabetic()).collect()).collect();
    letters.len() < 2 && entries.iter().all(|entry| entry.contains(char::is_numeric))
}

/// The cells of the files that the names along the axes of the charts come from. In a table they name the rows.
fn names(bindings: &[SourceBinding]) -> BTreeSet<(&str, &str)> {
    bindings.iter().filter(|binding| binding.field.starts_with("/categories/")).map(|binding| (binding.source_id.as_str(), binding.locator.as_str())).collect()
}

/// The column of a table with the names of its rows. It is the first one until somebody puts another one in front of it, a rank for example. `links` are the
/// columns with links, and whether the cell of the file is a name along the axis of a chart as well. Without such a chart it is the first column that has more
/// than figures, among those with links and those in front of them.
fn names_in(rows: &[Vec<String>], links: &[(usize, bool)]) -> usize {
    let first = links.iter().map(|(column, _)| *column).min().unwrap_or(0);
    let known = |column: usize| column < first || links.iter().any(|(other, _)| *other == column);
    let figures = |column: usize| counts(rows[1..].iter().filter_map(|row| row.get(column)).map(String::as_str));
    links.iter().find(|(_, name)| *name).map(|(column, _)| *column).or_else(|| (0..rows[0].len()).find(|column| known(*column) && !figures(*column))).unwrap_or(0)
}

/// Where the rows and the columns of a table are now. The first row has the names of the columns, and the column `names` those of the rows. That one is
/// looked for first: it may stand at another place or have another name by now. Where it was taken out and no other column is new, a row is known by its
/// place among rows that are all as before, or by what is left of it if no other row says the same.
fn in_table(old: &[Vec<String>], new: &[Vec<String>], names: usize) -> [Vec<Option<usize>>; 2] {
    let [was, now] = [old, new].map(|rows| rows[0].iter().enumerate().map(|(column, name)| line(name, rows[1..].iter().filter_map(|row| row.get(column).cloned()))).collect::<Vec<_>>());
    let Some((header, own)) = was.get(names) else { return Default::default() };
    let [before, after] = [old, new].map(|rows| rows[1..].iter().map(|row| row.iter().enumerate().filter(|(column, _)| *column != names).map(|(_, cell)| cell).collect::<Vec<_>>()).collect::<Vec<_>>());
    let mut columns = lines(&was, &now, before == after);
    let (before, after) = (&old[1..], &new[1..]);
    let kept: Vec<(usize, usize)> = columns.iter().enumerate().filter(|(left, _)| *left != names).filter_map(|(left, right)| Some((left, (*right)?))).collect();
    let same = |was: &[String], now: &[String]| kept.iter().all(|(left, right)| was.get(*left) == now.get(*right));
    // Only names are new where all values stand in the same rows, in whatever order their columns are.
    let renamed = !kept.is_empty() && kept.len() + 1 == was.len() && before.len() == after.len() && before.iter().zip(after).all(|(was, now)| same(was, now));
    let mut twice = false;
    if columns[names].is_none_or(|column| now[column].0 != *header) {
        // Under another header it is the column with most of the names. A rank has the figures of the weeks before it, so where the names are figures each of
        // them must have the same values beside it, and more than half of them must be there.
        let figures = counts(own.iter().map(String::as_str));
        let common = |column: usize| in_common(own, &now[column].1).len();
        let beside = |column: usize| before.iter().all(|row| {
            let mut found = after.iter().filter(|other| other.get(column) == row.get(names)).peekable();
            found.peek().is_none() || found.any(|other| same(row, other))
        });
        let known = |column: usize| common(column) > 0 && (!figures || !kept.is_empty() && 2 * common(column) > before.len().min(after.len()) && beside(column));
        let free = |column: usize| kept.iter().all(|(_, other)| *other != column);
        let found: Vec<usize> = (0..now.len()).filter(|column| free(*column) && known(*column)).collect();
        twice = figures && found.len() > 1;
        columns[names] = found.into_iter().max_by_key(|column| (common(*column), Reverse(*column)));
    }
    let named = |rows: &[Vec<String>], names: usize| rows.iter().map(|row| line(row.get(names).map_or("", String::as_str), row.iter().enumerate().filter(|(column, _)| *column != names).map(|(_, cell)| cell.clone()))).collect::<Vec<_>>();
    let rows = match columns[names] {
        Some(place) => lines(&named(before, names), &named(after, place), renamed),
        None => {
            let old_rows: Vec<Vec<_>> = before.iter().map(|row| kept.iter().map(|(column, _)| row.get(*column)).collect()).collect();
            let new_rows: Vec<Vec<_>> = after.iter().map(|row| kept.iter().map(|(_, column)| row.get(*column)).collect()).collect();
            let nothing_new = kept.len() == now.len();
            let once = |row: &Vec<_>| [&old_rows, &new_rows].iter().all(|rows| rows.iter().filter(|other| *other == row).count() == 1);
            if renamed || nothing_new && old_rows == new_rows { (0..before.len()).map(Some).collect() }
            else { old_rows.iter().map(|row| new_rows.iter().position(|other| other == row).filter(|_| nothing_new && once(row))).collect() }
        }
    };
    // Of two columns with the same figures nobody can say which one has the names, but both say which row is which.
    if twice { columns[names] = None; }
    [std::iter::once(Some(0)).chain(rows.into_iter().map(|row| row.map(|row| row + 1))).collect(), columns]
}

/// Where the rows and the columns of a chart or a table are now.
type Lines = [Vec<Option<usize>>; 2];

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

/// Where the values of an element of the old slides are now: what the old section gave to the element, the column with the names if that is a table, whether the
/// text of a metric is something else than its label, and the element that has them by its ID, with where its lines are if it is a chart or a table. Any other
/// text goes with its card (`on_card`), of which several elements may have the lines by now.
struct Place { was: Option<Value>, names: usize, metric: Option<bool>, on_card: bool, now: Option<(String, Value, Option<Lines>)> }

impl Place {
    fn of(document: &Document, [old, new]: [&Section; 2], slides: &Matched, known: &BTreeSet<(&str, &str)>, binding: &SourceBinding) -> Result<Option<Self>> {
        let id = binding.element_id.as_str();
        let Some(element) = slides.was.element(id) else { return Ok(None) };
        let was = given(old, element).filter(|_| !slides.was.is_beside(element));
        let mut names = 0;
        if let (Element::Table { .. }, Some(width)) = (element, old.rows.first().map(Vec::len)) {
            let links: Vec<(usize, bool)> = document.bindings.iter().filter(|other| (&other.slide_id, &other.element_id) == (&binding.slide_id, &binding.element_id)).filter_map(|other| {
                let column = other.field.strip_prefix("/rows/")?.split('/').nth(1)?.parse().ok().filter(|column| *column < width)?;
                Some((column, known.contains(&(other.source_id.as_str(), other.locator.as_str()))))
            }).collect();
            names = names_in(&old.rows, &links);
        }
        let text = matches!(element, Element::Text { .. } | Element::Shape { .. });
        let metric = figure(slides.was.index, id).filter(|_| text && old.layout == Layout::Metrics);
        let on_card = text && metric.is_none() && slides.speaks(id);
        let (now, lines) = if was.is_some() {
            let lines = match element {
                Element::Chart { .. } => old.chart.as_ref().zip(new.chart.as_ref()).map(|(old, new)| in_chart(old, new)),
                Element::Table { .. } if !old.rows.is_empty() && !new.rows.is_empty() => Some(in_table(&old.rows, &new.rows, names)),
                _ => None,
            }.unwrap_or_default();
            // The chart of a section has another ID in another design, but there is only one.
            (slides.now.elements.iter().find(|other| discriminant(**other) == discriminant(element)).copied(), Some(lines))
        } else if let Some((place, what)) = &metric {
            // The number of a metric says nothing without the label beside it. It may stand at another place, and has another ID in another design.
            let known = metrics(&slides.was, old).iter().position(|other| other.as_ref() == Some(place));
            let next = known.and_then(|metric| in_metrics(&old.metrics, &new.metrics)[metric]).and_then(|metric| metrics(&slides.now, new).swap_remove(metric)).map(|place| (place, *what));
            (slides.now.elements.iter().find(|other| next.is_some() && figure(slides.now.index, other.bounds().0) == next).copied(), None)
        } else if on_card { (None, None) }
        // A chart or a table in a diagram has the rest of it beside it. Anything else has no words.
        else if !words(element).is_empty() { (slides.again(id, None).into_iter().find(|(_, whole, _)| *whole).map(|(other, ..)| other), None) }
        else { (slides.counterpart(id, true), None) };
        let now = now.map(|now| Ok::<_, crate::Error>((now.bounds().0.to_owned(), serde_json::to_value(now)?, lines))).transpose()?;
        Ok(Some(Self { was, names, metric: metric.map(|(_, what)| what != "label"), on_card, now }))
    }

    /// Whether a field is a value of a chart, a table or a metric that has a name beside it, and not such a name.
    fn beside_a_name(&self, field: &str) -> bool {
        self.metric.unwrap_or_else(|| match field.split('/').collect::<Vec<_>>()[..] { ["", "series", _, "values", _] => true, ["", "rows", row, column] => row != "0" && column.parse() != Ok(self.names), _ => false })
    }

    /// The element and the field that say now what the link is about.
    fn follow(&self, slides: &Matched, binding: &SourceBinding) -> Result<Option<(String, String)>> {
        const TEXT: &str = "/text";
        let says = |value: Option<&Value>| value.is_some_and(|value| equal(value, &binding.value));
        let line = |line: usize, rest: &str| format!("/format/paragraphs/{line}/{rest}");
        let field = binding.field.as_str();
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
        let Some((id, now, lines)) = &self.now else { return Ok(None) };
        let fields = match lines { Some(lines) => vec![moved(field, lines)], None => vec![Some(field.to_owned()), Some(TEXT.to_owned()), Some(line(0, "runs/0/text"))] };
        Ok(fields.into_iter().flatten().find(|field| says(now.pointer(field))).map(|field| (id.clone(), field)))
    }
}

/// The cells that the notes of a slide name, where they name this file.
fn selection<'a>(notes: &'a str, source: &SourceDocument) -> Option<&'a str> {
    notes.rsplit_once(&format!("\n\nSource ID: {}\nSelection: ", source.id)).and_then(|(_, rest)| rest.lines().next())
}

/// The links of a document, which was made from the report `before` and looked like `made` then, that still hold for the slides that its changed report has become.
/// These slides name the files in their notes as the old ones did, and the issues tell which links are gone.
pub(crate) fn carry(document: &Document, made: Option<&CompiledReport>, before: &ReportInput, report: &ReportInput, compiled: &mut CompiledReport) -> Result<Vec<SourceBinding>> {
    if document.sources.is_empty() { return Ok(Vec::new()); }
    let sections = sections(&before.sections, &report.sections);
    let (known, mut places, mut kept, mut followed) = (names(&document.bindings), BTreeMap::new(), Vec::new(), Vec::new());
    // The slides with links that the changed report still has: the section, what it was and is, and what stands where on them.
    let with_links: BTreeSet<&str> = document.bindings.iter().map(|binding| binding.slide_id.as_str()).collect();
    let mut slides = BTreeMap::new();
    for (index, slide) in document.deck.slides.iter().enumerate().filter(|(_, slide)| with_links.contains(slide.id.as_str())) {
        let Some(section) = sections.get(index).copied().flatten() else { continue };
        let pair = [&before.sections[index], &report.sections[section]];
        let [was, now] = [Side::of(index, slide, pair[0], &document.parts, made), Side::of(section, &compiled.deck.slides[section], pair[1], &compiled.parts, None)];
        slides.insert(slide.id.as_str(), (section, pair, Matched::of(was, now)));
    }
    // The charts, the tables and the metrics of a slide with values that come from a file, with whether one of these is left.
    let mut valued: BTreeMap<(&str, &str), bool> = BTreeMap::new();
    for binding in &document.bindings {
        let element = (binding.slide_id.as_str(), binding.element_id.as_str());
        let slide = slides.get(element.0);
        let place = match (places.entry(element), slide) {
            (Entry::Occupied(entry), _) => entry.into_mut(),
            (Entry::Vacant(entry), Some((_, pair, slides))) => entry.insert(Place::of(document, *pair, slides, &known, binding)?),
            (Entry::Vacant(entry), None) => entry.insert(None),
        };
        let next = match place.as_ref().zip(slide) { Some((place, (.., slides))) => place.follow(slides, binding)?, None => None };
        // Each text of a metric is an element of its own, and an ID is never empty.
        let element = if place.as_ref().is_some_and(|place| place.metric.is_some()) { (element.0, "") } else { element };
        if place.as_ref().is_some_and(|place| place.beside_a_name(&binding.field)) { *valued.entry(element).or_default() |= next.is_some(); }
        followed.push((binding, element, place.as_ref().and(slide).map(|(section, ..)| *section), next));
    }
    // The slides that had links, with whether one is left, and the cells of each file that lose one.
    let mut linked: BTreeMap<&str, bool> = BTreeMap::new();
    let mut lost: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (binding, element, section, next) in followed {
        // The names beside values that are all others say nothing about where these come from.
        let next = next.filter(|_| valued.get(&element) != Some(&false));
        *linked.entry(&binding.slide_id).or_default() |= next.is_some();
        if let Some((section, (element_id, field))) = section.zip(next) {
            kept.push(SourceBinding { slide_id: compiled.deck.slides[section].id.clone(), element_id, field, stale: false, ..binding.clone() });
        } else {
            let section = section.map(|section| format!(" in report.sections[{section}]"));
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
        ] { assert_eq!(told(in_table(&read(old), &read(new), 0)), [rows, columns], "{new}"); }
        // The names of the rows in another language: all values stand in their rows, and at their place or not.
        for (new, columns) in [("City Sales Cost / 東京 12 7 / 大阪 8 5 / 神戸 2 5", "0 1 2"), ("City Cost Sales / 東京 7 12 / 大阪 5 8 / 神戸 5 2", "0 2 1"), ("都市 売上 費用 / 東京 12 7 / 大阪 8 5 / 神戸 2 5", "- 1 2")] {
            assert_eq!(told(in_table(&read(old), &read(new), 0)), ["0 1 2 3", columns], "{new}");
        }
        // A rank stands in front of the names by now. Kobe is the second then, with the cost that Osaka had.
        let ranked = "Rank City Sales Cost / 1 Tokyo 12 7 / 2 Osaka 8 5 / 3 Kobe 2 5";
        for (new, rows, columns) in [
            (ranked, "0 1 2 3", "0 1 2 3"), ("Rank City Sales Cost / 1 Tokyo 12 7 / 2 Kobe 9 5 / 3 Osaka 1 5", "0 1 3 2", "0 1 2 3"), ("City Sales Cost / Kobe 2 5 / Tokyo 12 7 / Osaka 8 5", "0 2 3 1", "- 0 1 2"),
            ("Rank 都市 Sales Cost / 1 東京 12 7 / 2 大阪 8 5 / 3 神戸 2 5", "0 1 2 3", "0 - 2 3"), ("Rank Town Sales Cost / 1 Tokyo 12 7 / 2 Kobe 9 5 / 3 Osaka 1 5", "0 1 3 2", "0 1 2 3"),
        ] { assert_eq!(told(in_table(&read(ranked), &read(new), 1)), [rows, columns], "{new}"); }
        // Weeks are figures. Under another header they are the same ones only where each has its values beside it.
        for (new, rows, columns) in [
            ("Week Sales / 3 2 / 1 3 / 2 1", "0 2 3 1", "0 1"), ("Sales Week / 3 1 / 1 2 / 9 3", "0 1 2 3", "1 0"), ("Sales Period / 1 2 / 3 1 / 2 3 / 8 4", "0 2 1 3", "1 0"),
            ("Rank Sales / 1 3 / 2 2 / 3 1", "0 - - -", "- 1"), ("Rank Sales / 1 3 / 3 1 / 2 2", "0 1 2 3", "- 1"), ("Period / 1 / 2 / 3", "0 - - -", "- -"),
            // One week is gone. A level that is the number of the right week once is no week.
            ("Period Sales / 3 2 / 2 1", "0 - 2 1", "0 1"), ("Level Sales / 2 1 / 5 3 / 5 2", "0 - - -", "- 1"),
            // Rows are numbered from now on, and one of the two columns has the weeks. Both say that the third week is gone.
            ("No Period Sales / 1 1 3 / 2 2 1", "0 1 2 -", "- 2"), ("No Period Sales / 1 3 2 / 2 1 3 / 3 2 1", "0 2 3 1", "1 2"),
        ] { assert_eq!(told(in_table(&read("Week Sales / 1 3 / 2 1 / 3 2"), &read(new), 0)), [rows, columns], "{new}"); }
    }

    #[test]
    fn the_names_of_the_rows_are_told_from_what_stands_beside_them() {
        let read = |rows: &str| rows.split(" / ").map(|row| row.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).collect::<Vec<_>>();
        for (rows, links, expected) in [
            // The cells that a chart has its names from, also where they are figures.
            ("Rank City Sales / 1 Tokyo 12 / 2 Osaka 8", &[(1, true), (2, false)][..], 1), ("Sales Week / 12 1 / 8 2", &[(0, false), (1, true)], 1),
            // There is no chart any more.
            ("Rank City Sales / 1 Tokyo 12 / 2 Osaka 8", &[(1, false), (2, false)], 1), ("Sales City / 12 Tokyo / 8 Osaka", &[(0, false), (1, false)], 1), ("Year Units / 2025 12 / 2026 8", &[(0, false), (1, false)], 0),
            // The names are not from the file: in another language, or left out by whoever made the links.
            ("都市 売上 / 東京 12 / 大阪 8", &[(1, false)], 0), ("順位 都市 売上 / 1 東京 12 / 2 大阪 8", &[(2, false)], 1), ("Quarter Sales Owner / Q1 12 Abe / Q2 8 Ito", &[(1, false)], 0), ("City Sales / Tokyo 12", &[], 0),
        ] { assert_eq!(names_in(&read(rows), links), expected, "{rows} {links:?}"); }
        for (entries, expected) in [("1 2 3", true), ("Q1 Q2", true), ("2025年 2026年", true), ("1,280 12%", true), ("Tokyo Osaka", false), ("Tokyo", false), ("1st 2nd", false), ("一月 二月", false), ("12 none", false), ("", true)] {
            assert_eq!(counts(entries.split(' ')), expected, "{entries}");
        }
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

    #[test]
    fn a_field_goes_with_its_row_and_its_column() {
        let lines = [vec![Some(1), None, Some(0)], vec![Some(2), Some(0)]];
        for (field, expected) in [
            ("/series/0/values/2", Some("/series/2/values/0")), ("/series/1/values/1", None), ("/series/1/name", Some("/series/0/name")), ("/categories/0", Some("/categories/1")),
            ("/rows/0/1", Some("/rows/1/0")), ("/rows/1/0", None), ("/rows/9/0", None), ("/rows/x/0", None), ("/options/title", Some("/options/title")),
        ] { assert_eq!(moved(field, &lines).as_deref(), expected, "{field}"); }
    }
}
