//! What a diagram of a report is drawn with, followed when the report changes. A diagram of the catalog is drawn anew from its definition then, and all that it
//! consists of gets other IDs. The names that its author has given tell which entry is which. Whatever else the design has drawn, such as a box, a bar, a dot or
//! a value, belongs to the entry whose name it holds or stands beside, so it goes where that goes. So do words that several entries can have, such as the owner
//! of a task. What belongs to no entry, such as the axis of a chart, stays at its place. Where a diagram shows a list or a graph, `report_cards` knows what each
//! entry consists of.
use crate::{model::{covered, Element}, parts::PartData, report_cards::{head, said, tells, wide}};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet, HashMap}, hash::Hash, mem::{discriminant, Discriminant}, ops::Range};

/// What a definition has beside its entries: pictures, a legend, the words that the design writes around them, and which entry of a tree another one is below.
const AROUND: &[&str] = &["base64", "legend", "parent", "words", "zone_labels"];

/// What stands in the cells of a table. It tells as little about an entry as a number does.
const CELLS: &[&str] = &["assignments", "cells"];

/// What an author says about an entry. Several entries can have the same, so it does not tell which one this is. The words in any other field are a name.
const ABOUT: &[&str] = &[
    "action", "alt", "caption", "comparison", "date", "delta", "detail", "due", "end", "meta", "note", "outcome", "owner", "period", "qualifier", "role", "start", "status", "tag", "unit", "value",
];

/// Where a definition has numbers that a design writes as they are.
const VALUES: &[&str] = &["actual", "assignments", "cells", "levels", "plan", "target", "value", "values"];

/// How wide a text in a cell is at least that says something by itself, unlike a grade or a yes.
const STATEMENT: usize = 10;

/// How wide an explanation is at least that tells which entry it is about.
const EXPLANATION: usize = 14;

/// How many pixels nearer a name has to be to count as nearer.
const NEARER: f64 = 2.0;

/// How many pixels something is thick at least that is no line.
const LINE: f64 = 4.0;

/// A diagram that shows neither a list nor a graph: what it is drawn with, in this order, and its definition if that is known. `here` has what somebody has made
/// of its elements on the slide, by their IDs.
#[derive(Default)]
pub(crate) struct Diagram<'a> { pub(crate) drawn: Vec<&'a Element>, pub(crate) data: Option<&'a PartData>, pub(crate) here: BTreeMap<&'a str, &'a Element> }

impl<'a> Diagram<'a> {
    /// Which element of the same diagram with other entries each one is by now. `known` has the IDs of those that are known already, and `taken` has all elements of
    /// the changed slide that something is. `sure` asks for the words alone, for what stands beside them, and for the only picture.
    pub(crate) fn follow(&self, now: &Self, known: &BTreeMap<&'a str, &'a str>, taken: &BTreeSet<&'a str>, sure: bool) -> Vec<(&'a Element, &'a Element)> {
        let [mut was, mut now] = [self, now].map(Scene::of);
        was.arrange(&now.times());
        now.arrange(&was.times());
        // The order of the drawing tells only where it does so in both.
        let both: Vec<[Vec<(usize, usize)>; 2]> = was.order.iter().filter_map(|(kind, (field, own))| {
            let (_, others) = now.order.get(kind).filter(|(other, _)| other == field)?;
            // What stands in the cells of a table belongs to its column as well.
            let grid = |scene: &Scene<'_>, all: &[(usize, usize)]| scene.given.grid && all.iter().all(|(at, name)| scene.things[*at].gridded() && scene.things[*at].beside.contains(&Some(*name)));
            (!grid(&was, own) && !grid(&now, others)).then(|| [own.clone(), others.clone()])
        }).collect();
        for [own, others] in both {
            for (at, name) in own { was.things[at].give(name); }
            for (at, name) in others { now.things[at].give(name); }
        }
        let mut links = Links::of([&was, &now], known, taken);
        links.find(sure);
        let mut found: Vec<_> = links.count().into_iter().map(|(own, next)| (was.counts[own].element, now.counts[next].element)).collect();
        links.picture();
        found.extend(was.things.iter().zip(&links.next[0]).filter_map(|(own, next)| Some((own.element, now.things[(*next)?].element))));
        found
    }
}

/// From where to where something reaches along one side of the page.
type Span = [f64; 2];

/// Where an area is along a side of the page: 0 across, 1 down.
fn side(area: [f64; 4], line: usize) -> Span { [area[line], area[line] + area[line + 2]] }

fn middle(span: Span) -> f64 { (span[0] + span[1]) / 2.0 }

fn within(span: Span, other: Span) -> bool { span[0] >= other[0] - 1.0 && span[1] <= other[1] + 1.0 }

/// Whether two things stand in one line: the middle of one of them is in the other one, and not at its edge.
fn level(one: Span, other: Span) -> bool {
    let holds = |span: Span, point: f64| span[0] + 2.0 <= point && point <= span[1] - 2.0;
    holds(one, middle(other)) || holds(other, middle(one))
}

/// What a line of a definition is: a name, something about an entry, or a cell of a table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort { Name, About, Cell }

/// A line of a definition without its spaces, the field that it is from, which is empty if it is from several, and the entries that have it. `entry` is the one that
/// has it if there is no other.
struct Line { said: String, field: String, sort: Sort, entry: Option<usize>, entries: Vec<usize> }

/// What a definition gives: its lines, where each of them is in this list, the numbers that a design writes as they are, and its entries, each with the one
/// that it is in and its path. The first one is the definition itself. Where nobody knows the definition, any words may be a name. A `grid` has cells or marks
/// in rows and columns, `sides` tells that what flows from one side to the other can have the same names on both, and `below` has the entries of a tree that are below
/// another one, in the order in which a design draws the lines to them.
#[derive(Default)]
struct Given { known: bool, lines: Vec<Line>, places: HashMap<String, usize>, values: BTreeSet<String>, entries: Vec<(usize, String)>, map: bool, grid: bool, sides: bool, below: Vec<usize> }

impl Given {
    fn of(data: Option<&PartData>) -> Self {
        let mut given = Self { known: data.is_some(), entries: vec![(0, String::new())], ..Self::default() };
        if let Some(data) = data.map(|data| json!(data)) {
            (given.map, given.sides) = (data["kind"] == "map", data["kind"] == "sankey");
            given.collect(&data, "", "", 0, false);
            if let (Some("tree"), Some(nodes)) = (data["kind"].as_str(), data["nodes"].as_array()) {
                let mut below: Vec<(usize, usize)> = nodes.iter().zip(1..).filter_map(|(node, entry)| Some((nodes.iter().position(|other| other["id"] == node["parent"])?, entry))).collect();
                below.sort_unstable();
                given.below = below.into_iter().map(|(_, entry)| entry).collect();
            }
        }
        given
    }

    /// `key` is the last step on the way to a value, `field` has all of them, and `entry` is the one that the value is in.
    fn collect(&mut self, value: &Value, key: &str, field: &str, entry: usize, cell: bool) {
        match value {
            Value::Number(number) if VALUES.contains(&key) => self.values.extend(number.as_f64().map(|number| number.to_string())),
            Value::String(text) => for line in text.split('\n').map(|line| line.split_whitespace().collect::<String>()).filter(|line| !line.is_empty()) {
                let sort = if cell { Sort::Cell } else if ABOUT.contains(&key) { Sort::About } else { Sort::Name };
                // Words without letters can be a name, such as a year, but as a value they are like any other number.
                if tells(&line.as_str()) || sort == Sort::Name { self.add(&line, field, sort, entry); }
                if !tells(&line.as_str()) && VALUES.contains(&key) { self.values.insert(line); }
            },
            Value::Array(values) => for (at, value) in values.iter().enumerate() {
                let path = format!("{field}.{}.{at}", self.entries[entry].1);
                self.entries.push((entry, path));
                self.collect(value, key, field, self.entries.len() - 1, cell);
            },
            Value::Object(fields) => for (key, value) in fields.iter().filter(|(key, _)| !AROUND.contains(&key.as_str())) {
                let field = if field.is_empty() { key.to_owned() } else { format!("{field}/{key}") };
                self.grid |= CELLS.contains(&key.as_str()) || key == "levels";
                self.collect(value, key, &field, entry, cell || CELLS.contains(&key.as_str()));
            },
            _ => {}
        }
    }

    fn add(&mut self, said: &str, field: &str, sort: Sort, entry: usize) {
        let Some(at) = self.places.get(said).copied() else {
            self.places.insert(said.to_owned(), self.lines.len());
            self.lines.push(Line { said: said.to_owned(), field: field.to_owned(), sort, entry: Some(entry), entries: vec![entry] });
            return;
        };
        let line = &mut self.lines[at];
        if line.field != field { line.field.clear(); }
        if line.entry != Some(entry) || line.sort != sort { line.entry = None; }
        if line.sort == sort { line.entries.push(entry); } else if sort == Sort::Name || line.sort == Sort::Cell { (line.sort, line.entries) = (sort, vec![entry]); }
    }

    fn line(&self, said: &str) -> Option<&Line> { self.places.get(said).map(|at| &self.lines[*at]) }

    fn names(&self, said: &str) -> bool { if self.known { self.line(said).is_some_and(|line| line.sort == Sort::Name) } else { tells(&said) && wide(said) > 1 } }

    /// How long the number is that a design has put in front of a name, as in `01 Discover` and `2. Design`. A name can begin with a number, too.
    fn numbered(&self, line: &str) -> Option<usize> {
        let digits = line.len() - line.trim_start_matches(|sign: char| sign.is_ascii_digit()).len();
        (1..=digits).flat_map(|end| [end, end + usize::from(line[end..].starts_with(['.', ')']))]).find(|end| self.names(&line[*end..]))
    }

    /// How long the name is that a text begins with, if there is a value behind it. A name without letters ends where a word of the text does.
    fn valued(&self, element: &Element, text: &str) -> Option<usize> {
        let value = |rest: &str| rest.starts_with(|sign: char| !sign.is_alphabetic()) && rest.contains(|sign: char| sign.is_ascii_digit());
        let parted = |end: usize| match element {
            Element::Text { text, .. } | Element::Shape { text, .. } => text.split_whitespace().scan(0, |at, word| { *at += word.len(); Some(*at) }).any(|at| at == end),
            _ => false,
        };
        let names = self.lines.iter().filter(|line| line.sort == Sort::Name && !text.contains('\n') && text.strip_prefix(line.said.as_str()).is_some_and(value));
        names.filter(|line| tells(&line.said.as_str()) || parted(line.said.len())).map(|line| line.said.len()).max()
    }
}

/// What a design has written in one line with the words of an entry: nothing, its number as in `2. Design`, or its value as in `Search 48k`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Form { Plain, Numbered, Valued }

/// Something in a diagram. Its `words` are what it says without the number or the value that the design has written there, `title` is the line of them that is the name of
/// `entry`, `field` is where in the definition they are from, `about` is the line there that they say about some entries, and `corrected` is what somebody has made of both
/// on the slide. A `name` is a title that stands there once, so it tells which entry this is, and a `twin` is one that several entries have. A `cell` of a table belongs to
/// two of them, but a `statement` in one is known by its words as well. A `label` stands there once, too, but the design has written it.
///
/// `over` is the name of the entry that has its list, and `list` tells which list this is if nothing has such a name. `own` is the name of the entry that it is drawn with or
/// says something about. `inside` are the names that something without words holds, `heading` is the one of them that it is drawn for, and `beside` are the one in its row and
/// the one in its column. `side` tells on which side of these it stands. An arrow goes from one end to the other, and what `carries` a number goes along with that.
struct Thing<'a> {
    element: &'a Element, said: String, words: Range<usize>, title: Range<usize>, form: Form, field: String, entry: Option<usize>, about: Option<usize>, corrected: Option<[String; 2]>, area: [f64; 4],
    given: bool, name: bool, twin: bool, cell: bool, statement: bool, label: bool, over: Option<usize>, list: String, own: Option<usize>, inside: Vec<usize>, heading: Option<usize>,
    beside: [Option<usize>; 2], side: [i8; 2], ends: Option<[usize; 2]>, carries: bool,
}

/// What a thing is drawn as. A text is known by its field, for a design may set one of them in a bar and the next one beside it.
type Kind = (Option<Discriminant<Element>>, String);

impl<'a> Thing<'a> {
    fn words(&self) -> &str { &self.said[self.words.clone()] }

    fn title(&self) -> &str { &self.said[self.title.clone()] }

    /// Its words, and how they are written. A design may draw an entry twice, with a number in a list and without one in a circle.
    fn written(&self) -> (Form, &str) { (self.form, self.words()) }

    /// What it says on the slide by now.
    fn stands(&self) -> [&str; 2] { self.corrected.as_ref().map_or([self.words(), self.title()], |[words, title]| [words, title]) }

    fn kind(&self) -> Kind {
        if !self.said.is_empty() { return (None, self.field.clone()); }
        (Some(discriminant(self.element)), match self.element { Element::Shape { preset, .. } => preset.as_str(), Element::Connector { arrow: true, .. } => "arrow", _ => "" }.to_owned())
    }

    fn span(&self, line: usize) -> Span { side(self.area, line) }

    fn place(&self) -> [i64; 4] { self.area.map(|side| side.round() as i64) }

    fn size(&self) -> f64 { self.area[2] * self.area[3] }

    /// Whether it is more than a line.
    fn solid(&self) -> bool { self.area[2].min(self.area[3]) >= LINE }

    fn holds(&self, other: &Thing<'_>) -> bool { [0, 1].iter().all(|line| within(other.span(*line), self.span(*line))) }

    /// Whether a point is on it.
    fn covers(&self, point: [f64; 2]) -> bool {
        if ![0, 1].iter().all(|line| within([point[*line]; 2], self.span(*line))) { return false; }
        let Element::Polygon { points, .. } = self.element else { return true };
        let corners: Vec<[f64; 2]> = points.iter().map(|[across, down]| [self.area[0] + across * self.area[2], self.area[1] + down * self.area[3]]).collect();
        let crossed = |one: &[f64; 2], other: &[f64; 2]| (one[1] > point[1]) != (other[1] > point[1]) && point[0] < (other[0] - one[0]) * (point[1] - one[1]) / (other[1] - one[1]) + one[0];
        corners.iter().zip(corners.iter().cycle().skip(1)).filter(|(one, other)| crossed(one, other)).count() % 2 == 1
    }

    /// Whether it points from one thing to another.
    fn points(&self) -> bool {
        match self.element {
            Element::Connector { arrow, .. } => *arrow,
            Element::Polygon { points, .. } => points.len() == 7,
            Element::Shape { preset, .. } => preset == "chevron" || preset.ends_with("Arrow"),
            _ => false,
        }
    }

    /// Whether it stands in the row of one name and in the column of another one, as the cell of a table does.
    fn gridded(&self) -> bool { self.beside.iter().all(Option::is_some) }

    fn give(&mut self, name: usize) {
        self.own = Some(name);
        self.beside = self.beside.map(|beside| beside.filter(|beside| *beside == name));
    }
}

/// A number that counts something: the sign in front of it, how many others like it are drawn before, whether it stands in front of a name, and what it is `on` if that goes
/// along with it.
struct Count<'a> { element: &'a Element, area: [f64; 4], sign: String, number: usize, turn: usize, listed: bool, on: Option<usize> }

/// A diagram taken apart: the numbers that count something, everything else but its tables and charts, and what its definition gives. `named` has the names by the entries of
/// the definition. `order` has what is drawn with each name of a list by its kind and its words, with the field of that list. `entry` has the title that each number is about.
struct Scene<'a> { counts: Vec<Count<'a>>, things: Vec<Thing<'a>>, given: Given, named: HashMap<usize, usize>, order: HashMap<(Kind, String), (String, Vec<(usize, usize)>)>, entry: BTreeMap<usize, usize> }

impl<'a> Scene<'a> {
    fn of(diagram: &Diagram<'a>) -> Self {
        let given = Given::of(diagram.data);
        let drawn = diagram.drawn.iter().filter(|element| !matches!(element, Element::Group { .. } | Element::Table { .. } | Element::Chart { .. }));
        let drawn: Vec<(String, &'a Element)> = drawn.map(|element| (said(element), *element)).collect();
        // What counts the entries is 1, 2, 3 and so on, each as often as the others. A design also writes it as `#1` or `STEP 1`. What the definition has given counts nothing.
        let count = |text: &str| {
            let sign = text.trim_end_matches(|sign: char| sign.is_ascii_digit());
            let number = text[sign.len()..].parse::<usize>().ok()?;
            let counts = ["", "#"].contains(&sign) || given.known && tells(&sign) && !sign.contains(|sign: char| sign.is_ascii_digit());
            (counts && given.line(text).is_none()).then(|| (sign.to_owned(), number))
        };
        let mut numbers: BTreeMap<String, (BTreeMap<usize, usize>, bool)> = BTreeMap::new();
        for (text, (sign, number)) in drawn.iter().filter_map(|(text, _)| Some((text, count(text)?))) {
            let (times, values) = numbers.entry(sign).or_insert((BTreeMap::new(), true));
            *times.entry(number).or_default() += 1;
            *values &= given.values.contains(text);
        }
        numbers.retain(|_, (times, values)| !*values && times.len() > 1 && times.keys().copied().eq(1..=times.len()) && times.values().all(|count| *count == times[&1]));
        let (mut counts, mut things): (Vec<Count<'a>>, Vec<Thing<'a>>) = (Vec::new(), Vec::new());
        for (text, element) in drawn {
            if let Some((sign, number)) = count(&text).filter(|(sign, _)| numbers.contains_key(sign)) {
                let turn = counts.iter().filter(|other| other.sign == sign && other.number == number).count();
                counts.push(Count { element, area: covered(element), sign, number, turn, listed: false, on: None });
                continue;
            }
            let mut end = 0;
            let lines: Vec<Range<usize>> = text.split('\n').map(|line| { let start = end; end += line.len() + 1; start..end - 1 }).collect();
            let title = lines.iter().find(|line| given.names(&text[(*line).clone()])).cloned();
            let (all, first) = (0..text.len(), lines[0].end);
            let (form, words, title) = if title.as_ref().is_some_and(|title| title.start == 0) { (Form::Plain, all, title) }
                else if let Some(start) = given.numbered(&text[..first]) { (Form::Numbered, start..all.end, Some(start..first)) }
                else if title.is_some() { (Form::Plain, all, title) }
                else if let Some(end) = given.valued(element, &text) { (Form::Valued, 0..end, Some(0..end)) }
                else { (Form::Plain, all, None) };
            let line = title.as_ref().map(|title| text[words.start..title.start].matches('\n').count());
            let here = diagram.here.get(element.bounds().0).map(|here| said(here)).filter(|here| *here != text);
            let corrected = here.map(|here| {
                let rest = here.strip_prefix(&text[..words.start]).unwrap_or(&here);
                let words = rest.strip_suffix(&text[words.end..]).unwrap_or(rest);
                [words.to_owned(), line.and_then(|line| words.split('\n').nth(line)).unwrap_or_default().to_owned()]
            });
            let named = title.is_some();
            let title = title.unwrap_or_default();
            let given_lines = || lines.iter().filter_map(|line| given.places.get(&text[line.clone()]));
            let known = given.line(if named { &text[title.clone()] } else { head(&text[words.clone()]) });
            let about = given_lines().copied().find(|line| !named && given.lines[*line].sort == Sort::About);
            things.push(Thing {
                form, field: known.map(|line| line.field.clone()).unwrap_or_default(), entry: known.filter(|_| named).and_then(|line| line.entry), about, corrected, area: covered(element),
                given: named || !given.known || given_lines().next().is_some(), name: false, twin: false, cell: !named && about.is_none() && given_lines().any(|line| given.lines[*line].sort == Sort::Cell),
                statement: false, label: false, over: None, list: String::new(), own: None, inside: Vec::new(), heading: None, beside: [None; 2], side: [0; 2], ends: None, carries: false,
                element, words, title, said: text,
            });
        }
        Self { counts, things, given, named: HashMap::new(), order: HashMap::new(), entry: BTreeMap::new() }
    }

    /// How often each text stands there.
    fn times(&self) -> BTreeMap<(Form, &str), usize> {
        let mut times = BTreeMap::new();
        for thing in &self.things { *times.entry(thing.written()).or_default() += 1; }
        times
    }

    /// Finds the names, and which of them everything belongs to. `others` are the texts of the other diagram: what stands there twice is no name in this one.
    fn arrange(&mut self, others: &BTreeMap<(Form, &str), usize>) {
        let times = self.times();
        let known: Vec<[bool; 4]> = self.things.iter().map(|thing| {
            let (words, named) = (thing.words(), !thing.title.is_empty());
            let once = !words.is_empty() && times[&thing.written()] == 1 && others.get(&thing.written()).is_none_or(|times| *times == 1);
            let says = once && !named && tells(&words);
            // A design may write the name of one entry in several places, and a cell can say the same as a name.
            let several = || self.given.line(thing.title()).is_some_and(|line| line.entries.iter().any(|entry| *entry != line.entries[0]));
            let twin = named && !once && self.given.known && (times[&thing.written()] == 1 || several());
            [once && named, twin, says && thing.given && wide(words) >= if thing.cell { STATEMENT } else { EXPLANATION }, says && !thing.given && !words.contains(|sign: char| sign.is_ascii_digit())]
        }).collect();
        for (thing, known) in self.things.iter_mut().zip(known) { [thing.name, thing.twin, thing.statement, thing.label] = known; }
        let names: Vec<usize> = (0..self.things.len()).filter(|at| self.things[*at].name).collect();
        for name in &names { if let Some(entry) = self.things[*name].entry { self.named.entry(entry).or_insert(*name); } }
        // A design draws the lists one after the other, so the entries that have the same name are in the order of the definition.
        let mut twins: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (at, thing) in self.things.iter().enumerate().filter(|(_, thing)| thing.twin) { twins.entry(thing.title().to_owned()).or_default().push(at); }
        for (title, twins) in twins {
            let Some(line) = self.given.line(&title).filter(|line| !line.field.is_empty() && line.entries.len() == twins.len()) else { continue };
            for (at, entry) in twins.into_iter().zip(line.entries.clone()) { self.things[at].entry = Some(entry); }
        }
        let headings: HashMap<usize, usize> = self.things.iter().enumerate().filter(|(_, thing)| thing.twin).filter_map(|(at, thing)| Some((thing.entry?, at))).collect();
        for thing in self.things.iter_mut().filter(|thing| !thing.title.is_empty()) {
            let Some((up, path)) = thing.entry.map(|entry| &self.given.entries[entry]).filter(|(up, _)| *up > 0) else { continue };
            thing.over = self.named.get(up).or(headings.get(up).filter(|_| thing.twin)).copied();
            if thing.over.is_none() { thing.list = path.rsplit_once('.').map(|(list, _)| list.to_owned()).unwrap_or_default(); }
        }
        let single = self.single();
        let beside = self.beside(&names, &single);
        for (thing, (inside, beside)) in self.things.iter_mut().zip(beside) { (thing.inside, thing.beside) = (inside, beside); }
        self.own();
        self.part(&names, &single);
        let headings: Vec<Option<usize>> = (0..self.things.len()).map(|at| self.heading(at)).collect();
        for (thing, heading) in self.things.iter_mut().zip(headings) { thing.heading = heading; }
        self.point();
        self.count();
    }

    /// Whether each thing can belong to one name along each side of the page. What reaches over several ones that stand apart belongs to none of them in this direction, and
    /// neither does a line that reaches over a name and what is said about it, such as those between the rows of a table.
    fn single(&self) -> Vec<[bool; 2]> {
        let things = &self.things;
        let [names, row] = [false, true].map(|row| (0..things.len()).filter(|at| things[*at].name || things[*at].twin || row && things[*at].about.is_some()).collect::<Vec<_>>());
        things.iter().map(|thing| [0, 1].map(|line| {
            let inside = if thing.said.is_empty() { &row } else { &names }.iter().map(|at| things[*at].span(line)).filter(|span| within(*span, thing.span(line)));
            let (last, first) = inside.fold((f64::NEG_INFINITY, f64::INFINITY), |(last, first), [start, end]| (last.max(start), first.min(end)));
            first > last + 1.0
        })).collect()
    }

    /// The names that each thing without words holds, or else the ones that a thing stands beside, in its row and in its column.
    fn beside(&self, names: &[usize], single: &[[bool; 2]]) -> Vec<(Vec<usize>, [Option<usize>; 2])> {
        let things = &self.things;
        // What is said about an entry stands beside its name, also if others have the same one.
        let owners: Vec<usize> = (0..things.len()).filter(|at| things[*at].name || things[*at].twin).collect();
        // The name beside something is the one with the least empty space on the way to it: the last value in a row belongs to the name in front of all of them. Between two
        // that are as near it is the one in front, as in a list whose lines are all as far apart. What is from the same field is another entry, not the name of this one.
        let nearest = |at: usize, along: usize| {
            let (line, own) = (1 - along, things[at].span(along));
            let stands = |other: &usize| *other != at && level(things[at].span(line), things[*other].span(line));
            let mut beside: Vec<usize> = if things[at].title.is_empty() { &owners } else { names }.iter().copied().filter(|name| single[*name][line] && stands(name) && (things[at].field.is_empty() || things[at].field != things[*name].field)).collect();
            if !single[at][line] || beside.len() < 2 { return beside.first().copied().filter(|_| single[at][line]); }
            let mut around: Vec<usize> = (0..things.len()).filter(|other| single[*other][along] && stands(other)).collect();
            around.sort_by(|left, right| things[*left].span(along)[0].total_cmp(&things[*right].span(along)[0]));
            let space = |name: usize| {
                let other = things[name].span(along);
                let ([_, mut from], [to, _]) = if middle(other) >= middle(own) { (own, other) } else { (other, own) };
                let mut widest = 0.0_f64;
                for [start, end] in around.iter().filter(|other| **other != name).map(|other| things[*other].span(along)) {
                    if start >= to { break; }
                    if end > from { (widest, from) = (widest.max(start - from), end); }
                }
                widest.max(to - from)
            };
            let gap = |name: usize| { let [first, last] = things[name].span(along); (own[0] - last).max(first - own[1]).max(0.0) };
            for far in [&space as &dyn Fn(usize) -> f64, &gap] {
                let far: Vec<f64> = beside.iter().map(|name| far(*name)).collect();
                let least = far.iter().copied().fold(f64::INFINITY, f64::min);
                beside = beside.into_iter().zip(far).filter(|(_, far)| *far <= least + NEARER).map(|(name, _)| name).collect();
            }
            beside.iter().copied().find(|name| middle(things[*name].span(along)) < middle(own)).or(beside.first().copied())
        };
        things.iter().enumerate().map(|(at, thing)| {
            let held = |all: &[usize]| all.iter().copied().filter(|name| thing.said.is_empty() && thing.holds(&things[*name])).collect::<Vec<_>>();
            // A card with one name is that of its entry, also if others have the same name.
            let inside = Some(held(names)).filter(|inside| !inside.is_empty()).or_else(|| Some(held(&owners)).filter(|inside| inside.len() == 1)).unwrap_or_default();
            // The land of a map is drawn below all of its names.
            let alone = !inside.is_empty() || self.given.map && matches!(thing.element, Element::Polygon { .. });
            (inside, [0, 1].map(|along| if alone { None } else { nearest(at, along) }))
        }).collect()
    }

    /// What says something about an entry belongs to that one, and what says the same about several does so in the order in which they are drawn. A box around such words belongs
    /// to the entry as if it held its name.
    fn own(&mut self) {
        let mut same: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (at, thing) in self.things.iter().enumerate() { if let Some(about) = thing.about { same.entry(about).or_default().push(at); } }
        for (about, texts) in same {
            let mut owners: Vec<Option<usize>> = self.given.lines[about].entries.iter().map(|entry| self.named.get(entry).copied()).collect();
            if owners.iter().all(Option::is_some) { owners.sort_unstable(); }
            if owners.len() != texts.len() || !owners.iter().flatten().is_sorted() { continue; }
            for (at, owner) in texts.into_iter().zip(owners) { if let Some(owner) = owner { self.things[at].give(owner); } }
        }
        // So does another name of an entry that stands there several times, such as the ID of a risk in the matrix and in the list.
        for thing in self.things.iter_mut().filter(|thing| !thing.name) {
            if let Some(owner) = thing.entry.and_then(|entry| self.named.get(&entry)) { thing.give(*owner); }
        }
        for at in 0..self.things.len() {
            let thing = &self.things[at];
            if !thing.said.is_empty() { continue; }
            let mut inside: BTreeSet<usize> = self.things.iter().filter(|other| thing.holds(other)).filter_map(|other| other.own).collect();
            if inside.is_empty() { continue; }
            inside.extend(&thing.inside);
            (self.things[at].inside, self.things[at].beside) = (inside.into_iter().collect(), [None; 2]);
        }
    }

    /// Takes away the names that things stand beside only by chance, and finds what is drawn with each name of a list.
    fn part(&mut self, names: &[usize], single: &[[bool; 2]]) {
        let kinds: Vec<Kind> = self.things.iter().map(Thing::kind).collect();
        // What belongs to a name stands beside it as others of its kind do beside theirs. The rows of a grid may be level with those of a list only by chance.
        let chance = [0, 1].map(|along| {
            let things = &self.things;
            let way = |own: Span, name: Span| [own[0] - name[0], middle(own) - middle(name), own[1] - name[1]];
            let found: Vec<(usize, usize, [f64; 3])> = (0..things.len()).filter(|at| !things[*at].name).filter_map(|at| {
                let name = things[at].beside[along]?;
                Some((at, name, way(things[at].span(1 - along), things[name].span(1 - along))))
            }).collect();
            found.iter().filter(|(at, name, way)| {
                let mut others = found.iter().filter(|(other, beside, _)| beside != name && kinds[*other] == kinds[*at]).peekable();
                others.peek().is_some() && others.all(|(.., other)| way.iter().zip(other).all(|(own, other)| (own - other).abs() >= 1.5))
            }).map(|(at, ..)| *at).collect::<Vec<_>>()
        });
        for (along, found) in chance.into_iter().enumerate() { for at in found { self.things[at].beside[along] = None; } }
        // A design draws a list entry by entry. What is drawn as far from each of its names as from all others belongs to that one, wherever it stands.
        let mut alike: HashMap<(Kind, String), Vec<usize>> = HashMap::new();
        let across = |at: usize, thing: &Thing<'_>| thing.said.is_empty() && !thing.solid() && single[at].contains(&false);
        for (at, thing) in self.things.iter().enumerate().filter(|(at, thing)| thing.title.is_empty() && thing.own.is_none() && thing.inside.is_empty() && !across(*at, thing)) {
            alike.entry((kinds[at].clone(), thing.said.clone())).or_default().push(at);
        }
        let lists = self.lists(|thing| thing.name);
        for (kind, all) in alike.into_iter().filter(|(_, all)| all.len() > 1) {
            // A list has no part in what stands beside other names from its field, such as those that several entries have.
            let other = |own: usize, list: &[usize]| self.things[own].beside.iter().flatten().any(|name| self.things[*name].twin && self.things[*name].field == self.things[list[0]].field);
            let Some(list) = lists.iter().find(|list| list.len() == all.len() && all.iter().zip(*list).all(|(own, name)| own + list[0] == name + all[0] && !other(*own, list))) else { continue };
            self.order.insert(kind, (self.things[list[0]].field.clone(), all.into_iter().zip(list.iter().copied()).collect()));
        }
        // To each entry of a tree that is below another one the design draws as many lines.
        let below: Vec<usize> = self.given.below.iter().filter_map(|entry| self.named.get(entry).copied()).collect();
        let lines: Vec<usize> = (0..self.things.len()).filter(|at| self.things[*at].said.is_empty() && matches!(self.things[*at].element, Element::Connector { .. })).collect();
        if !below.is_empty() && below.len() == self.given.below.len() && lines.len() % below.len() == 0 {
            for (at, line) in lines.iter().enumerate() { (self.things[*line].own, self.things[*line].beside) = (Some(below[at * below.len() / lines.len()]), [None; 2]); }
        }
        // A name that shares the one beside it with others from its field, such as the rows below a heading, is not known by that one.
        let things = &self.things;
        let shared = [0, 1].map(|along| {
            let same = |at: usize, other: usize| other != at && !things[other].said.is_empty() && things[other].field == things[at].field && things[other].beside[along] == things[at].beside[along];
            names.iter().copied().filter(|at| things[*at].beside[along].is_some() && (0..things.len()).any(|other| same(*at, other))).collect::<Vec<_>>()
        });
        for (along, found) in shared.into_iter().enumerate() { for at in found { self.things[at].beside[along] = None; } }
        for at in names {
            let own = &self.things[*at];
            self.things[*at].side = [0, 1].map(|along| {
                let side = own.beside[along].map_or(0.0, |name| middle(own.span(along)) - middle(self.things[name].span(along)));
                i8::from(side >= 0.5) - i8::from(side <= -0.5)
            });
        }
    }

    /// The name that a box is drawn for: the heading that is in it, or that of the list from which its names are, or else the only one in it that no smaller box holds.
    fn heading(&self, at: usize) -> Option<usize> {
        let (things, own) = (&self.things, &self.things[at]);
        if let [only] = own.inside[..] { return Some(only); }
        let below = |name: usize| own.inside.iter().all(|other| *other == name || things[*other].over == Some(name));
        let over = things[*own.inside.first()?].over;
        own.inside.iter().copied().find(|name| below(*name)).or(over.filter(|over| own.inside.iter().all(|name| things[*name].over == Some(*over)))).or_else(|| {
            let smaller = |other: &Thing<'_>, name: usize| !other.inside.is_empty() && other.inside.len() < own.inside.len() && other.inside.contains(&name) && other.kind() == own.kind();
            let mut left = own.inside.iter().copied().filter(|name| !things.iter().any(|other| smaller(other, *name)));
            left.next().filter(|_| left.next().is_none())
        })
    }

    /// The lists that such things are from, each in the order of the drawing.
    fn lists(&self, such: fn(&Thing<'_>) -> bool) -> Vec<Vec<usize>> {
        let mut lists: Vec<((&str, Option<usize>, &str), Vec<usize>)> = Vec::new();
        for (at, thing) in self.things.iter().enumerate().filter(|(_, thing)| such(thing)) {
            let list = (thing.field.as_str(), thing.over, thing.list.as_str());
            match lists.iter_mut().find(|(other, _)| *other == list) { Some((_, all)) => all.push(at), None => lists.push((list, vec![at])) }
        }
        lists.into_iter().map(|(_, all)| all).collect()
    }

    /// Finds the arrows without words that lead from each entry of a list to the next one.
    fn point(&mut self) {
        let mut kinds: HashMap<(Kind, String), Vec<usize>> = HashMap::new();
        for (at, thing) in self.things.iter().enumerate().filter(|(_, thing)| thing.said.is_empty() && thing.inside.is_empty() && thing.points()) { kinds.entry((thing.kind(), String::new())).or_default().push(at); }
        let lists = self.lists(|thing| !thing.title.is_empty());
        for (_, arrows) in kinds.into_iter().filter(|(kind, _)| !self.order.contains_key(kind)) {
            let things = &self.things;
            let joins = |list: &[usize], line: usize| arrows.iter().zip(list.windows(2)).all(|(arrow, ends)| {
                let ([from, to], own, long) = ([ends[0], ends[1]].map(|name| middle(things[name].span(line))), middle(things[*arrow].span(line)), things[*arrow].area[line + 2]);
                from < own && own < to && long > 1.0 && long < to - from
            });
            let Some(list) = lists.iter().find(|list| list.len() == arrows.len() + 1 && (joins(list, 0) || joins(list, 1))) else { continue };
            for (arrow, ends) in arrows.into_iter().zip(list.windows(2)) { self.things[arrow].ends = Some([ends[0], ends[1]]); }
        }
    }

    /// Finds the numbers that stand in front of the names of a list, and which entry every other one is about. What such a number stands on goes along with it.
    fn count(&mut self) {
        let mut series: Vec<Vec<usize>> = Vec::new();
        for (at, count) in self.counts.iter().enumerate() {
            let same = |other: &&mut Vec<usize>| { let first = &self.counts[other[0]]; first.sign == count.sign && first.turn == count.turn };
            match series.iter_mut().find(same) { Some(all) => all.push(at), None => series.push(vec![at]) }
        }
        let (counts, things, lists) = (&self.counts, &self.things, self.lists(|thing| !thing.title.is_empty()));
        let mut fronts: Vec<(f64, usize, usize)> = Vec::new();
        for (row, numbers) in series.iter().enumerate().filter(|(_, numbers)| numbers.iter().zip(1..).all(|(own, number)| counts[*own].number == number)) {
            for (at, list) in lists.iter().enumerate().filter(|(_, list)| list.len() == numbers.len()) {
                let along = [0, 1].into_iter().find(|along| {
                    let way = |own: usize, name: usize| counts[own].area[*along] - things[name].area[*along];
                    let beside = |own: usize, name: usize| level(side(counts[own].area, 1 - along), things[name].span(1 - along)) && (way(own, name) - way(numbers[0], list[0])).abs() <= 2.0;
                    numbers.iter().zip(list).all(|(own, name)| beside(*own, *name))
                });
                let Some(along) = along else { continue };
                let [own, other] = [side(counts[numbers[0]].area, along), things[list[0]].span(along)];
                fronts.push(((own[0] - other[1]).max(other[0] - own[1]).max(0.0), row, at));
            }
        }
        // Only the nearest numbers stand in front of a list.
        fronts.sort_by(|left, right| left.0.total_cmp(&right.0));
        let (mut entry, mut listed): (BTreeMap<usize, usize>, Vec<(usize, usize)>) = (BTreeMap::new(), Vec::new());
        for (_, row, at) in fronts {
            if listed.iter().any(|(other, list)| *other == row || *list == at) { continue; }
            listed.push((row, at));
            for (number, name) in (1..).zip(&lists[at]) { entry.entry(number).or_insert(*name); }
        }
        for (at, thing) in things.iter().enumerate().filter(|(_, thing)| thing.form == Form::Numbered) {
            if let Ok(number) = thing.said[..thing.words.start].trim_end_matches(['.', ')']).parse() { entry.entry(number).or_insert(at); }
        }
        let mut carried: Vec<(usize, usize)> = Vec::new();
        for numbers in series.iter().enumerate().filter(|(row, _)| !entry.is_empty() && !listed.iter().any(|(other, _)| other == row)).map(|(_, numbers)| numbers) {
            let carries = |thing: &Thing<'_>| thing.said.is_empty() && thing.inside.is_empty() && thing.ends.is_none() && !matches!(thing.element, Element::Connector { .. } | Element::Picture { .. });
            let under: Vec<usize> = numbers.iter().filter_map(|own| {
                let point = [0, 1].map(|line| middle(side(counts[*own].area, line)));
                let found = things.iter().enumerate().filter(|(_, thing)| carries(thing) && thing.covers(point));
                found.min_by(|(_, one), (_, other)| one.size().total_cmp(&other.size())).map(|(at, _)| at)
            }).collect();
            let like = |at: usize| (things[at].kind(), if let Element::Polygon { points, .. } = things[at].element { points.len() } else { 0 });
            if under.len() == numbers.len() && under.iter().all(|at| like(*at) == like(under[0])) && under.iter().collect::<BTreeSet<_>>().len() == under.len() { carried.extend(numbers.iter().copied().zip(under)); }
        }
        for own in listed.into_iter().flat_map(|(row, _)| &series[row]) { self.counts[*own].listed = true; }
        for (own, on) in carried { (self.counts[own].on, self.things[on].carries) = (Some(on), true); }
        self.entry = entry;
    }
}

/// What something belongs to in one direction: to no name, to one that nobody has found in the other diagram, or to one by its place in the old diagram.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Near { Nothing, Unknown, Name(usize) }

/// What a thing says, or nothing where that does not tell anything.
type Says = for<'t, 'a> fn(&'t Thing<'a>) -> &'t str;

/// A thing by its place in the diagram, with what it belongs to: the name that it is drawn for, the one in its row and the one in its column.
type Asked<'s, 'a> = (usize, &'s Thing<'a>, [Near; 3]);

/// Which thing of one diagram each one of the other is, and the other way round. What is `closed` goes along with something outside of the diagram.
struct Links<'s, 'a> { scenes: [&'s Scene<'a>; 2], next: [Vec<Option<usize>>; 2], closed: [BTreeSet<usize>; 2] }

impl<'s, 'a> Links<'s, 'a> {
    fn of(scenes: [&'s Scene<'a>; 2], known: &BTreeMap<&'a str, &'a str>, taken: &BTreeSet<&'a str>) -> Self {
        let [was, now] = scenes.map(|scene| scene.things.iter().map(|thing| thing.element.bounds().0).collect::<Vec<_>>());
        let home: BTreeMap<&str, usize> = now.iter().enumerate().map(|(at, id)| (*id, at)).collect();
        let mut links = Self { scenes, next: [vec![None; was.len()], vec![None; now.len()]], closed: Default::default() };
        for (own, next) in was.iter().enumerate().filter_map(|(own, id)| Some((own, known.get(id)?))) {
            if !home.get(next).is_some_and(|other| links.link(own, *other)) { links.closed[0].insert(own); }
        }
        links.closed[1] = (0..now.len()).filter(|at| links.next[1][*at].is_none() && taken.contains(now[*at])).collect();
        links
    }

    fn open(&self, side: usize, at: usize) -> bool { self.next[side][at].is_none() && !self.closed[side].contains(&at) }

    fn link(&mut self, own: usize, other: usize) -> bool {
        let free = self.open(0, own) && self.open(1, other);
        if free { (self.next[0][own], self.next[1][other]) = (Some(other), Some(own)); }
        free
    }

    fn join(&mut self, found: Vec<(usize, usize)>) -> bool { found.into_iter().fold(false, |any, (own, other)| self.link(own, other) || any) }

    /// What a name is in the old diagram, if it is known.
    fn whose(&self, side: usize, name: Option<usize>) -> Near {
        let Some(name) = name else { return Near::Nothing };
        if side == 0 { self.next[0][name].map(|_| name) } else { self.next[1][name] }.map_or(Near::Unknown, Near::Name)
    }

    fn near(&self, side: usize, thing: &Thing<'_>) -> [Near; 3] {
        if !thing.inside.is_empty() { return [if thing.heading.is_none() { Near::Unknown } else { self.whose(side, thing.heading) }, Near::Nothing, Near::Nothing]; }
        // A title that several lists have belongs to the entry whose list it is from.
        [thing.own.or(thing.over.filter(|_| thing.twin)), thing.beside[0], thing.beside[1]].map(|name| self.whose(side, name))
    }

    /// Whether two things belong to different names.
    fn against(&self, own: usize, other: usize) -> bool {
        let [own, other] = [(0, own), (1, other)].map(|(side, at)| self.near(side, &self.scenes[side].things[at]));
        own.iter().zip(&other).any(|pair| matches!(pair, (Near::Name(own), Near::Name(other)) if own != other))
    }

    /// Whether something that two things belong to is not known.
    fn unknown(&self, own: usize, other: usize) -> bool { [(0, own), (1, other)].iter().any(|(side, at)| self.near(*side, &self.scenes[*side].things[*at]).contains(&Near::Unknown)) }

    /// Pairs what says something that no other one `among` these says, if both `fit` together. `written` asks for the same number or value beside it, too.
    fn once(&mut self, among: impl Fn(&Self, usize, usize) -> bool, says: [Says; 2], written: bool, fit: impl Fn(&Self, usize, usize) -> bool) {
        let scenes = self.scenes;
        let [own, others] = [0, 1].map(|side| {
            let mut found: BTreeMap<(Form, &'s str), Vec<usize>> = BTreeMap::new();
            for (at, thing) in scenes[side].things.iter().enumerate().filter(|(at, _)| among(self, side, *at)) {
                found.entry((if written { thing.form } else { Form::Plain }, says[side](thing))).or_default().push(at);
            }
            found.retain(|(_, words), found| !words.is_empty() && found.len() == 1);
            found
        });
        let mut found: Vec<(usize, usize)> = own.into_iter().filter_map(|(words, own)| Some((own[0], others.get(&words)?[0]))).collect();
        found.sort_unstable();
        for (own, other) in found { if fit(self, own, other) { self.link(own, other); } }
    }

    /// Pairs the entries that the author says the same about, if that is long enough to tell which one it is, and if nothing else in the definitions says so.
    fn explained(&mut self) {
        let [was, now] = self.scenes;
        let entry = |scene: &Scene<'_>, said: &str| scene.given.line(said).filter(|line| line.sort == Sort::About).and_then(|line| scene.named.get(&line.entry?).copied());
        let telling = was.given.lines.iter().map(|line| line.said.as_str()).filter(|said| tells(said) && wide(said) >= EXPLANATION);
        let mut found: Vec<(usize, usize)> = telling.filter_map(|said| entry(was, said).zip(entry(now, said))).filter(|(own, other)| was.things[*own].field == now.things[*other].field).collect();
        found.extend(was.things.iter().zip(&self.next[0]).filter(|(thing, _)| thing.statement && !thing.cell).filter_map(|(thing, next)| thing.own.zip(now.things[(*next)?].own)));
        self.join(found);
    }

    /// The things of both diagrams that a question is about. Arrows and what carries a number go along with others.
    fn asked(&self, about: impl Fn(&Thing<'a>) -> bool) -> [Vec<Asked<'s, 'a>>; 2] {
        let scenes = self.scenes;
        [0, 1].map(|side| {
            let things = scenes[side].things.iter().enumerate().filter(|(_, thing)| thing.ends.is_none() && !thing.carries && about(thing));
            things.map(|(at, thing)| (at, thing, self.near(side, thing))).collect()
        })
    }

    /// Pairs the only one with this `key` that belongs to a name with the only one that belongs to the same name in the other diagram, and so for the row of a name and for its
    /// column, whatever stands in the other directions, if both `fit` together.
    fn alone<Key: Eq + Hash>(&mut self, asked: &[Vec<Asked<'s, 'a>>; 2], key: impl Fn(&'s Thing<'a>, usize) -> Key, fit: impl Fn(&Self, &Asked<'s, 'a>, &Asked<'s, 'a>) -> bool) -> bool {
        let ways = [0, 1, 2].map(|way| {
            let mut found: HashMap<(Near, Key), [Vec<&Asked<'s, 'a>>; 2]> = HashMap::new();
            for (side, things) in asked.iter().enumerate() {
                for one in things.iter().filter(|(.., near)| matches!(near[way], Near::Name(_))) { found.entry((one.2[way], key(one.1, way))).or_default()[side].push(one); }
            }
            found.into_values().filter_map(|[own, others]| match (&own[..], &others[..]) { ([own], [other]) if fit(self, own, other) => Some((own.0, other.0)), _ => None }).collect::<HashMap<_, _>>()
        });
        let mut any = false;
        for (own, ..) in &asked[0] {
            let mut others = ways.iter().filter_map(|found| found.get(own).copied());
            if let Some(other) = others.next().filter(|first| others.all(|other| other == *first)) { any |= self.link(*own, other); }
        }
        any
    }

    /// Pairs the same words beside the same name as before, if they stand there once: an item that several groups have, or the owner of several tasks. `letters` takes what
    /// has some. A number and a cell of a table say little, so everything that they belong to has to be known.
    fn again(&mut self, letters: bool) -> bool {
        let asked = self.asked(|thing| !thing.name && !thing.said.is_empty() && tells(&thing.said.as_str()) == letters);
        self.alone(&asked, |thing, _| thing.said.as_str(), |links, own, other| letters && !own.1.cell && !other.1.cell || !links.unknown(own.0, other.0) && !links.against(own.0, other.0))
    }

    /// Pairs the names that several entries have. In a table one of them is above a column and the other one in front of a row, and what flows starts on one side and ends on
    /// the other. Those of one list are told apart by what stands beside them, and if that says nothing by the name in front of them. Else they are in their order, unless
    /// some have changed places. `ordered` allows for that.
    fn twins(&mut self, ordered: bool) -> bool {
        let scenes = self.scenes;
        let apart = |words: &str| [0, 1].iter().any(|side| { let given = &scenes[*side].given; given.sides || given.line(words).is_some_and(|line| line.field.is_empty() && line.entries.len() > 1) });
        // The lists of two entries are not the same one, though each of them has this name.
        let [own, others] = [0, 1].map(|side| {
            let mut twins: BTreeMap<(&'s str, Option<usize>, &'s str), Vec<usize>> = BTreeMap::new();
            for (at, thing) in scenes[side].things.iter().enumerate().filter(|(_, thing)| thing.twin) {
                let list = if apart(thing.words()) { (None, "") } else {
                    (match self.whose(side, thing.over) { Near::Unknown => continue, Near::Nothing => None, Near::Name(over) => Some(over) }, thing.list.as_str())
                };
                twins.entry((thing.words(), list.0, list.1)).or_default().push(at);
            }
            twins
        });
        // The line that most titles stand in with this one: 0 one below the other, 1 side by side.
        let line = |side: usize, at: usize| {
            let things = &scenes[side].things;
            let [down, across] = [0, 1].map(|line| things.iter().filter(|other| !other.title.is_empty() && (other.area[line] - things[at].area[line]).abs() < 1.5).count());
            (down != across).then_some(usize::from(across > down))
        };
        let mut found: Vec<(usize, usize)> = Vec::new();
        for (list, own) in &own {
            let Some(others) = others.get(list) else { continue };
            let lists = [own, others];
            let left: [Vec<usize>; 2] = [0, 1].map(|side| lists[side].iter().copied().filter(|at| self.open(side, *at)).collect());
            if apart(list.0) {
                let lines = [0, 1].map(|side| left[side].iter().map(|at| (line(side, *at), *at)).collect::<Vec<_>>());
                for (along, at) in lines[0].iter().filter_map(|(line, at)| Some(((*line)?, *at))) {
                    let same = |side: usize, own: usize| lines[side].iter().filter(|(line, other)| *line == Some(along) && (!scenes[0].given.sides || (scenes[side].things[*other].area[along] - scenes[0].things[own].area[along]).abs() < 1.5)).map(|(_, at)| *at).collect::<Vec<_>>();
                    if let ([_], [other]) = (&same(0, at)[..], &same(1, at)[..]) { found.push((at, *other)); }
                }
                // Where one of the two has another name by now, that one stands at its place. What flows has none of its own, and what is in the list of an entry goes with that.
                for (side, at) in [0, 1].into_iter().filter(|side| ordered && !scenes[0].given.sides && lists[*side].len() > lists[1 - *side].len()).flat_map(|side| left[side].iter().map(move |at| (side, *at))) {
                    if found.iter().any(|pair| [pair.0, pair.1][side] == at) { continue; }
                    let (own, things) = (&scenes[side].things, &scenes[1 - side].things);
                    let there = |other: &Thing<'_>| other.name && other.over.is_none() && other.list.is_empty() && other.place() == own[at].place() && !own.iter().any(|thing| thing.words() == other.words());
                    if let Some(other) = things.iter().position(there).filter(|other| self.open(1 - side, *other)) { found.push(if side == 0 { (at, other) } else { (other, at) }); }
                }
                continue;
            }
            let told = [0, 1].map(|side| left[side].iter().map(|at| self.told(side, *at)).collect::<Vec<_>>());
            let only = |side: usize, words: &str| { let mut all = (0..told[side].len()).filter(|at| told[side][*at].contains(&words)); all.next().filter(|_| all.next().is_none()) };
            let front = |side: usize, at: usize| {
                let (all, own) = (&scenes[side].things, &scenes[side].things[at]);
                all[..at].iter().rposition(|other| !other.title.is_empty() && (&other.field, other.over, &other.list) == (&own.field, own.over, &own.list))
            };
            // A number says less than words do, for another entry can have it by now.
            let telling = |words: &str| wide(words) >= EXPLANATION || tells(&words) && !words.contains(|sign: char| sign.is_ascii_digit());
            let mut votes = vec![vec![0; left[1].len()]; left[0].len()];
            for words in told[0].iter().flatten().collect::<BTreeSet<_>>() { if let Some((own, other)) = only(0, words).zip(only(1, words)) { votes[own][other] += if telling(words) { 2 } else { 1 }; } }
            // So does the name in front. If there are as many of them as before, all or none of them are known by that.
            if left[0].len() != left[1].len() || [0, 1].iter().all(|side| left[*side].iter().all(|at| front(*side, *at).is_none_or(|front| scenes[*side].things[front].name))) {
                for (at, own) in left[0].iter().enumerate() {
                    let Some(next) = front(0, *own).and_then(|front| self.next[0][front]) else { continue };
                    for (to, _) in left[1].iter().enumerate().filter(|(_, other)| front(1, **other) == Some(next)) { votes[at][to] += 1; }
                }
            }
            let best = |own: usize, other: usize| votes[own][other] > 0 && (0..left[1].len()).all(|to| to == other || votes[own][to] < votes[own][other]) && (0..left[0].len()).all(|at| at == own || votes[at][other] < votes[own][other]);
            let known: Vec<(usize, usize)> = (0..left[0].len()).flat_map(|own| (0..left[1].len()).map(move |other| (own, other))).filter(|(own, other)| best(*own, *other)).collect();
            let rest = [0, 1].map(|side| (0..left[side].len()).filter(|at| !known.iter().any(|pair| [pair.0, pair.1][side] == *at)).collect::<Vec<_>>());
            let mut all = known.clone();
            all.extend(rest[0].iter().copied().zip(rest[1].iter().copied()));
            all.sort_unstable();
            let all = if ordered && rest[0].len() == rest[1].len() && (rest[0].len() == 1 || all.is_sorted_by_key(|pair| pair.1)) { all } else { known };
            found.extend(all.into_iter().map(|(own, other)| (left[0][own], left[1][other])));
        }
        self.join(found)
    }

    /// Pairs what stands beside the same names as before and is of the same kind, if there is as much of it, and then the only one of a kind that belongs to a name. `spoken` takes
    /// the texts, and `also` takes what belongs to no name as well, unless it is one.
    fn placed(&mut self, spoken: bool, also: bool) -> bool {
        let asked = self.asked(|thing| thing.said.is_empty() != spoken && thing.inside.is_empty());
        // A name in front of another one is not the one behind it.
        let mut groups: HashMap<_, [Vec<usize>; 2]> = HashMap::new();
        for (side, things) in asked.iter().enumerate() {
            let known = |near: &[Near; 3], name: bool| !near.contains(&Near::Unknown) && (also && !name || *near != [Near::Nothing; 3]);
            // What several entries have is told apart by `twins`, or not at all.
            let twin = |thing: &Thing<'_>| thing.twin && self.scenes[1 - side].things.iter().any(|other| other.twin && other.words() == thing.words());
            for (at, thing, near) in things.iter().filter(|(at, thing, near)| self.open(side, *at) && known(near, thing.name) && !twin(thing)) {
                groups.entry((thing.kind(), thing.name.then_some(thing.side), *near)).or_default()[side].push(*at);
            }
        }
        let any = self.join(groups.into_values().filter(|[own, others]| own.len() == others.len()).flat_map(|[own, others]| own.into_iter().zip(others)).collect());
        // A text may be about the other name, which nobody has found.
        // What stands in a cell belongs to two names, so one of them does not do.
        let grid = self.scenes[0].given.grid;
        let fits = |links: &Self, own: &Asked<'s, 'a>, other: &Asked<'s, 'a>| !(spoken || grid) || !links.unknown(own.0, other.0) && !(grid && links.against(own.0, other.0));
        self.alone(&asked, |thing, way| (thing.kind(), way.checked_sub(1).filter(|_| thing.name).map(|along| thing.side[along])), fits) || any
    }

    /// What is written about a name or beside it, but for the words of the design.
    fn told(&self, side: usize, name: usize) -> Vec<&'s str> {
        let scene = self.scenes[side];
        let about = |thing: &&'s Thing<'a>| !thing.said.is_empty() && !thing.name && (thing.own == Some(name) || thing.beside.contains(&Some(name)));
        scene.things.iter().filter(about).filter(|thing| thing.given || !tells(&thing.said.as_str())).map(|thing| thing.said.as_str()).collect()
    }

    /// Pairs the names of one list between the same two of them as before, or between one and the same end: those that have the same beside them, and the others in their order if
    /// there are as many. Somebody may have asked for just these words. `alike` asks for no such name, for where all of them are others by now.
    fn between(&mut self, alike: bool) -> bool {
        let scenes = self.scenes;
        let names = [0, 1].map(|side| {
            let mut names: BTreeMap<(&str, Option<usize>, &str), Vec<usize>> = BTreeMap::new();
            for (at, thing) in scenes[side].things.iter().enumerate().filter(|(at, thing)| thing.name && !self.closed[side].contains(at)) {
                let over = match self.whose(side, thing.over) { Near::Unknown => continue, Near::Nothing => None, Near::Name(over) => Some(over) };
                names.entry((&thing.field, over, &thing.list)).or_default().push(at);
            }
            names
        });
        let runs = |side: usize, names: &[usize]| {
            let mut runs: Vec<Range<usize>> = Vec::new();
            for at in (0..names.len()).filter(|at| self.open(side, names[*at])) { match runs.last_mut() { Some(run) if run.end == at => run.end = at + 1, _ => runs.push(at..at + 1) } }
            runs.into_iter().map(|run| ([run.start.checked_sub(1).map(|at| names[at]), names.get(run.end).copied()], names[run].to_vec())).collect::<Vec<_>>()
        };
        let mut found = Vec::new();
        for (own, other) in names[0].iter().filter_map(|(list, own)| Some((runs(0, own), runs(1, names[1].get(list)?)))) {
            for (around, own) in &own {
                for (others, other) in &other {
                    let same = |side: usize| match (around[side], others[side]) { (None, None) => Some(false), (Some(own), Some(other)) if self.next[0][own] == Some(other) => Some(true), _ => None };
                    if !same(0).zip(same(1)).is_some_and(|(before, behind)| before || behind || alike) { continue; }
                    let told = [(0, own), (1, other)].map(|(side, names)| names.iter().map(|name| self.told(side, *name)).collect::<Vec<_>>());
                    let only = |side: usize, words: &Vec<&str>| { let mut all = told[side].iter().enumerate().filter(|(_, other)| *other == words); all.next().filter(|_| all.next().is_none()).map(|(at, _)| at) };
                    let known: Vec<(usize, usize)> = told[0].iter().filter(|words| !words.is_empty()).filter_map(|words| Some((own[only(0, words)?], other[only(1, words)?]))).collect();
                    let own: Vec<usize> = own.iter().copied().filter(|name| !known.iter().any(|pair| pair.0 == *name)).collect();
                    let other: Vec<usize> = other.iter().copied().filter(|name| !known.iter().any(|pair| pair.1 == *name)).collect();
                    found.extend(known);
                    if own.len() == other.len() { found.extend(own.into_iter().zip(other)); }
                }
            }
        }
        self.join(found)
    }

    /// Pairs the boxes that are drawn for the same name, and then those that have the most names in common. The box around a name is not the one around what is said about it.
    fn boxes(&mut self) {
        let asked = self.asked(|thing| !thing.inside.is_empty());
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for (at, own, near) in &asked[0] {
            for (to, other, around) in asked[1].iter().filter(|(_, other, _)| other.kind() == own.kind()) {
                let [heading, next] = [near, around].map(|near| Some(near[0]).filter(|near| matches!(near, Near::Name(_))));
                if heading.is_some() && next.is_some() && heading != next && own.inside.len() > 1 && other.inside.len() > 1 { continue; }
                let shared = own.inside.iter().filter(|name| self.next[0][**name].is_some_and(|next| other.inside.contains(&next))).count();
                let score = f64::from(u8::from(heading.is_some() && heading == next)) + 2.0 * shared as f64 / (own.inside.len() + other.inside.len()) as f64;
                let around = [(0, *own), (1, *other)].map(|(side, thing)| thing.heading.is_some_and(|name| thing.holds(&self.scenes[side].things[name])));
                if score >= 0.5 { pairs.push((score + if around[0] == around[1] { 0.001 } else { 0.0 }, *at, *to)); }
            }
        }
        pairs.sort_by(|left, right| right.0.total_cmp(&left.0));
        let mut rest = &pairs[..];
        while let Some((most, ..)) = rest.first() {
            let (same, less) = rest.split_at(rest.iter().take_while(|(score, ..)| most - score < 1e-9).count());
            rest = less;
            let same: Vec<(usize, usize)> = same.iter().map(|(_, own, other)| (*own, *other)).filter(|(own, other)| self.open(0, *own) && self.open(1, *other)).collect();
            for (own, other) in &same {
                // Nobody can tell apart boxes that have as much in common, so they go in their order if there are as many.
                let owns: Vec<usize> = same.iter().filter(|pair| pair.1 == *other).map(|pair| pair.0).collect();
                let others: Vec<usize> = same.iter().filter(|pair| pair.0 == *own).map(|pair| pair.1).collect();
                if owns.len() == others.len() && owns.iter().position(|at| at == own) == others.iter().position(|at| at == other) { self.link(*own, *other); }
            }
        }
    }

    /// Pairs what stays where it is because it belongs to no name, if the same stands there still, and so do words that are beside another name by now. `spoken` takes the texts, too.
    fn stays(&mut self, spoken: bool) {
        let [was, now] = self.scenes;
        let mut stays: HashMap<_, [Vec<usize>; 2]> = HashMap::new();
        for (side, things) in self.asked(|thing| spoken || thing.said.is_empty()).into_iter().enumerate() {
            for (at, thing, _) in things.into_iter().filter(|(at, ..)| self.open(side, *at)) { stays.entry((thing.kind(), thing.said.as_str(), thing.place())).or_default()[side].push(at); }
        }
        let stays = stays.into_values().filter(|[own, others]| own.len() == others.len()).flat_map(|[own, others]| own.into_iter().zip(others));
        let stays = stays.filter(|(own, other)| {
            let things = [&was.things[*own], &now.things[*other]];
            let near = [0, 1].map(|side| self.near(side, things[side]));
            // Nobody knows which one of several entries with this name the box is for.
            let twin = |side: usize| {
                let all = &self.scenes[side].things;
                let name = things[side].heading.map(|name| &all[name]).filter(|name| name.twin)?;
                Some((name.words(), self.whose(side, name.over), all.iter().filter(|other| other.twin && other.words() == name.words()).count())).filter(|(_, over, _)| *over != Near::Unknown)
            };
            near.contains(&[Near::Nothing; 3]) || twin(0).is_some() && twin(0) == twin(1) || tells(&things[0].said.as_str()) && !things.iter().any(|thing| thing.cell) && !self.unknown(*own, *other)
        }).collect();
        self.join(stays);
    }

    /// Pairs the mark of a cell or of an entry with the one that stands there by now, which may look otherwise, the largest ones first. A dot and a bar are not the same mark.
    /// Where there are more or fewer of them now, those of one mark are inside of its largest one. Any others do not tell which of them is new, unless they look as before or
    /// are where they were.
    fn marks(&mut self) {
        let mut groups: HashMap<[Near; 3], [Vec<(f64, usize)>; 2]> = HashMap::new();
        for (side, things) in self.asked(|thing| thing.said.is_empty() && thing.inside.is_empty() && thing.solid()).into_iter().enumerate() {
            for (at, thing, near) in things.into_iter().filter(|(at, _, near)| self.open(side, *at) && !near.contains(&Near::Unknown) && *near != [Near::Nothing; 3]) {
                groups.entry(near).or_default()[side].push((thing.size(), at));
            }
        }
        for mut group in groups.into_values() {
            for things in &mut group { things.sort_by(|one, other| other.0.total_cmp(&one.0)); }
            let alike = |(size, own): (f64, usize), (other, next): (f64, usize)| (size <= 8.0 * other && other <= 8.0 * size).then_some((own, next));
            if group[0].len() == group[1].len() {
                let [own, others] = group;
                self.join(own.into_iter().zip(others).filter_map(|(own, other)| alike(own, other)).collect());
                continue;
            }
            let scenes = self.scenes;
            let [own, others] = [0, 1].map(|side| {
                let mut marks: Vec<Vec<(f64, usize)>> = Vec::new();
                for one in &group[side] {
                    let things = &scenes[side].things;
                    match marks.iter_mut().find(|mark| things[mark[0].1].holds(&things[one.1])) { Some(mark) => mark.push(*one), None => marks.push(vec![*one]) }
                }
                marks
            });
            let look = |side: usize, mark: &[(f64, usize)], from: usize| { let thing = &scenes[side].things[mark[0].1]; (thing.kind(), thing.place()[from..].to_vec()) };
            let as_many = own.len() == others.len();
            let mut pairs: Vec<(usize, usize)> = if as_many { (0..own.len()).map(|at| (at, at)).collect() } else { Vec::new() };
            // First those at the same place, then those of the same size.
            for from in [0, 2].into_iter().filter(|_| !as_many) {
                let left = [0, 1].map(|side| (0..[&own, &others][side].len()).filter(|at| !pairs.iter().any(|pair| [pair.0, pair.1][side] == *at)).collect::<Vec<_>>());
                let only = |side: usize, own: &(Kind, Vec<i64>), marks: &[Vec<(f64, usize)>]| { let mut all = left[side].iter().copied().filter(|at| look(side, &marks[*at], from) == *own); all.next().filter(|_| all.next().is_none()) };
                let found: Vec<(usize, usize)> = left[0].iter().filter_map(|at| { let look = look(0, &own[*at], from); only(0, &look, &own).zip(only(1, &look, &others)) }).collect();
                pairs.extend(found);
            }
            self.join(pairs.into_iter().flat_map(|(mark, next)| own[mark].iter().copied().zip(others[next].iter().copied())).filter_map(|(own, other)| alike(own, other)).collect());
        }
    }

    /// Pairs the arrows between two entries that are neighbors still.
    fn arrows(&mut self) {
        let [was, now] = self.scenes;
        for (own, thing) in was.things.iter().enumerate() {
            let Some(ends) = thing.ends.and_then(|[from, to]| Some([self.next[0][from]?, self.next[0][to]?])) else { continue };
            if let Some(other) = now.things.iter().position(|other| other.ends == Some(ends) && other.kind() == thing.kind()) { self.link(own, other); }
        }
    }

    /// Which number each one is by now. In front of a name it stays at its place. Any other one does so if the same number is there still, or else it goes with its entry.
    fn count(&mut self) -> Vec<(usize, usize)> {
        let [was, now] = self.scenes;
        let mut found: Vec<(usize, usize)> = Vec::new();
        for (at, own) in was.counts.iter().enumerate() {
            let find = |number: usize| now.counts.iter().position(|other| other.sign == own.sign && other.turn == own.turn && other.number == number);
            let place = |count: &Count<'_>| count.area.map(|side| side.round() as i64);
            let steady = own.listed || was.entry.is_empty() || now.entry.is_empty();
            let next = find(own.number).filter(|other| steady || place(&now.counts[*other]) == place(own)).or_else(|| {
                let name = was.entry.get(&own.number).filter(|_| !steady)?;
                let next = self.next[0][*name]?;
                find(*now.entry.iter().find(|(_, name)| **name == next)?.0)
            });
            let Some(other) = next.filter(|other| found.iter().all(|(_, taken)| taken != other)) else { continue };
            found.push((at, other));
            if let Some((own, other)) = own.on.zip(now.counts[other].on) { self.link(own, other); }
        }
        found
    }

    /// Pairs the only picture of a diagram with the only one of the other, whatever it shows.
    fn picture(&mut self) {
        let picture = |scene: &Scene<'_>| { let mut all = (0..scene.things.len()).filter(|at| matches!(scene.things[*at].element, Element::Picture { .. })); all.next().filter(|_| all.next().is_none()) };
        if let Some((own, other)) = picture(self.scenes[0]).zip(picture(self.scenes[1])) { self.link(own, other); }
    }

    /// Whether both diagrams have the same entries in the same order, as far as the drawing tells.
    fn alike(&self) -> bool {
        let [was, now] = self.scenes;
        // Another value may stand in another cell of the same row, and an entry of a tree may be below another one.
        let stays = |own: &Thing<'_>, other: &Thing<'_>| own.own.zip(other.own).is_none_or(|(own, other)| own == other) && (!was.given.grid || !own.gridded() || !other.gridded() || own.beside == other.beside);
        let same = |at: usize| was.things[at].kind() == now.things[at].kind() && stays(&was.things[at], &now.things[at]) && [0, 1].iter().all(|side| self.next[*side][at].is_none_or(|other| other == at));
        let [own, others] = [was, now].map(|scene| {
            let mut places: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
            for (at, thing) in scene.things.iter().enumerate().filter(|(_, thing)| tells(&thing.said.as_str())) { places.entry(&thing.said).or_default().push(at); }
            places
        });
        // What stands there several times tells this only as a name, such as the ID of a risk.
        let moved = own.iter().any(|(words, own)| (own.len() == 1 || !was.things[own[0]].title.is_empty()) && others.get(words).is_some_and(|others| own.len() == others.len() && own != others));
        !moved && was.things.len() == now.things.len() && was.counts.len() == now.counts.len() && (0..was.things.len()).all(same)
    }

    fn find(&mut self, sure: bool) {
        let [was, now] = self.scenes;
        let said: Says = |thing| if thing.corrected.is_none() { thing.said.as_str() } else { "" };
        let (words, stands): (Says, Says) = (|thing| thing.words(), |thing| thing.stands()[0]);
        let (title, known): (Says, Says) = (|thing| thing.title(), |thing| thing.stands()[1]);
        // What somebody has written on the slide comes first, for this is what a comment is about.
        let telling = |links: &Self, side: usize, at: usize| { let thing = &links.scenes[side].things[at]; (thing.name || thing.statement) && !links.closed[side].contains(&at) };
        self.once(telling, [said, said], false, |_, _, _| true);
        for written in [true, false] {
            for says in [[stands, words], [words, words], [known, title], [title, title]] { self.once(telling, says, written, |_, _, _| true); }
        }
        self.explained();
        self.once(|links, side, at| links.scenes[side].things[at].label && links.open(side, at), [words; 2], false, |links, own, other| was.things[own].place() == now.things[other].place() || !links.against(own, other));
        self.again(true);
        // The same entries in the same order give the same drawing, whatever their values are.
        if !sure && self.alike() { let all = self.asked(|_| true)[0].iter().map(|(at, ..)| (*at, *at)).collect(); self.join(all); }
        // What is known now can tell more. Where no name is known at all, their order has to do.
        let strange = ![0, 1].iter().any(|side| self.scenes[*side].things.iter().zip(&self.next[*side]).any(|(thing, next)| thing.name && next.is_some()));
        while self.again(true) || self.twins(!sure) || self.placed(true, false) || self.again(false) || !sure && (self.between(false) || strange && self.between(true)) {}
        self.placed(true, !sure);
        self.boxes();
        self.placed(false, !sure);
        self.stays(false);
        self.marks();
        // Words that stand there once among what is left are the same ones, unless they belong to another name by now. If they say little, everything that they belong to has to be known.
        let left = |links: &Self, side: usize, at: usize| { let thing = &links.scenes[side].things[at]; links.open(side, at) && (tells(&thing.words()) || !thing.title.is_empty()) };
        for says in [[said, said], [stands, words], [words, words]] {
            self.once(left, says, false, |links, own, other| {
                let (one, next) = (&was.things[own], &now.things[other]);
                !links.against(own, other) && (tells(&one.words()) && wide(one.words()) >= EXPLANATION && !(one.twin && next.twin) || !links.unknown(own, other))
            });
        }
        self.stays(true);
        self.arrows();
    }
}
