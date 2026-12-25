//! What belongs together on a slide of a report: a card, a quote with its author, a diagram. A number or a name in it says nothing without the rest, and a
//! design may give its texts to several elements or end their lines elsewhere. So what somebody has set on one of them goes along to where the changed slide
//! says all of this again, whatever was grouped, copied or put in front on the slide before. What somebody has changed on the slide itself is gone with it: a
//! card is known by what it said when its slide was made, and only then by what it says now.
use crate::{document::Document, model::{element_list, Element, Slide}, parts::{state::PartInstance, PartData, PartSpec}, report::{compile_like, compile_report, CompiledReport, Layout, Section}, report_sources::{paired, renumbered, without}, rich_text::paragraphs};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, mem::discriminant, ops::Range};

/// The words in the IDs of the texts that belong to the slide itself, as its title and the numbers of its steps do.
const FRAME: [&str; 6] = ["title", "period", "footer", "page", "number", "marker"];

/// What stands behind the place of a card in the IDs of its elements, in the order in which a card is read. Those behind the caption have no words.
const ROLES: [&str; 12] = ["head", "label", "value", "", "detail", "caption", "area", "icon", "icon-disc", "surface", "separator", "mark"];

/// The slides of a document as its report makes them. What somebody changes on a slide leaves the IDs of its elements, so this tells what each of them was. All
/// designs give the same ones, but a deck that was made without a design has others, also when it has got one since. There is nothing where no link and no
/// setting asks for it, or where the report cannot be compiled any more.
pub(crate) fn made(document: &Document) -> Option<CompiledReport> {
    let asks = |slide: &Slide| slide.review.as_ref().is_some_and(|review| !review.accessibility.is_empty()) || element_list(&slide.elements).iter().any(|element| matches!(element, Element::Picture { .. }));
    if document.bindings.is_empty() && !document.deck.slides.iter().any(asks) { return None; }
    let mut report = document.report.clone()?;
    crate::report_pictures::restore(&mut report, document).ok()?;
    let designed = |(index, slide): (usize, &Slide)| element_list(&slide.elements).iter().any(|element| element.bounds().0.starts_with(&format!("s{}-", index + 1)));
    if document.deck.slides.iter().enumerate().any(designed) { compile_like(&report, &document.deck, None).ok() } else { compile_report(&report).ok() }
}

/// Where an element stands: on the card of this kind with these numbers, in the diagram of this name, in something with a name of its own, or in the frame of the
/// slide.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Place<'a> { Card(&'a str, Vec<usize>), Diagram(&'a str), Named(&'a str), Frame(&'static str, &'a str) }

/// The name of the diagram that an element is in, and what it is called there. The digest of the definition stands between them, as in `s2-primary-4f0c2a9b1e-7`.
fn in_diagram(id: &str) -> Option<(&str, &str)> {
    let mut from = 0;
    for step in id.split('-') {
        let until = from + step.len();
        if from > 0 && step.len() == 10 && step.bytes().all(|byte| byte.is_ascii_hexdigit()) { return Some((&id[..from - 1], id.get(until + 1..).unwrap_or_default())); }
        from = until + 1;
    }
    None
}

/// What an element is called in its diagram. Any other one has its whole ID.
fn own_name(id: &str) -> &str { in_diagram(id).map_or(id, |(_, own)| own) }

/// Where the element with this ID stands, and which one it is there: its role on a card, or its number in a diagram. A design names the kind and the numbers of a
/// card behind the number of the slide: `s2-column-1` and `s2-column-1-head` are on one card, and so are `s2-label-3` and `s2-detail-3`. In the fixed layout the
/// metrics and the steps of a process have several elements, such as `metric-value-0`. Any other ID, such as that of a copy, is a name of its own.
fn place(index: usize, id: &str) -> (Place<'_>, usize) {
    if let Some((name, own)) = in_diagram(id) { return (Place::Diagram(name), own.parse().unwrap_or(0)); }
    let steps: Vec<&str> = id.split('-').collect();
    let number = |step: &&str| match *step { "left" => Some(0), "right" => Some(1), step => step.parse().ok() };
    let card = |kind, numbers, role: &[&str]| { let role = role.join("-"); ROLES.iter().position(|other| *other == role).map(|role| (Place::Card(kind, numbers), role)) };
    let designed = steps[0].strip_prefix('s').is_some_and(|slide| slide.parse() == Ok(index + 1));
    let own = &steps[usize::from(designed)..];
    // The numbers of the steps are the only ones in the frame that a card has.
    let frame = |word: &&str| own.first() == Some(word) && own[1..].iter().all(|step| number(step).is_some()) || designed && *word == "number" && own.last() == Some(word);
    if let Some(word) = FRAME.into_iter().find(frame) { return (Place::Frame(word, id), 0); }
    let found = match own {
        ["metric", what, at] if !designed => at.parse().ok().and_then(|at| card("metric", vec![at], &[*what])),
        ["process", what, at] if !designed => at.parse().ok().and_then(|at| card("process", vec![at], &[match *what { "text" => "", "node" => "surface", _ => "separator" }])),
        _ if !designed => None,
        // A quote has its author below it, and a picture its caption.
        ["quote"] => card("quote", Vec::new(), &[]),
        ["attribution"] => card("quote", Vec::new(), &["caption"]),
        ["primary"] => card("primary", Vec::new(), &[]),
        ["primary", "caption"] => card("primary", Vec::new(), &["caption"]),
        [first, rest @ ..] => {
            // The cards on the left and on the right have no other name.
            let (kind, rest) = if number(first).is_some() { ("", own) } else { (*first, rest) };
            let numbers: Vec<usize> = rest.iter().map_while(number).collect();
            let behind = &rest[numbers.len()..];
            // The only metric of a slide has no number.
            if numbers.is_empty() && kind != "metric" { None }
            else if behind.is_empty() && matches!(kind, "label" | "detail") { card("label", numbers, &[kind]) }
            else { card(kind, numbers, behind) }
        }
        [] => None,
    };
    found.unwrap_or((Place::Named(id), 0))
}

/// Which metric of its slide a text belongs to, by its place, and whether it is the value, the label or the detail.
pub(crate) fn figure(index: usize, id: &str) -> Option<(Place<'_>, &'static str)> {
    match place(index, id) { (place @ Place::Card(..), role) if ["value", "label", "detail"].contains(&ROLES[role]) => Some((place, ROLES[role])), _ => None }
}

/// What a diagram is beside its words, for these do not tell when one of them belongs to something else: which box stands where, which arrow goes from where to
/// where, how long a bar is and which rows have an icon. Colors, sizes, spaces and line breaks are left out. `shown` has its pictures and what it emphasizes as
/// well, and with the preset it decides which elements without words there are.
struct Drawn { told: String, shown: String, preset: String }

impl Drawn {
    fn of(spec: &PartSpec) -> Self {
        const LOOKS: [&str; 11] = ["accent", "alt", "body_size", "boxed", "color", "decorative", "fill", "heading_color", "heading_fill", "icon_fill", "spacing"];
        const SHOWN: [&str; 6] = ["base64", "detail_emphasis", "emphasis", "focus", "highlight", "mime_type"];
        fn close(value: &mut Value) {
            match value {
                Value::String(text) => *text = text.split_whitespace().collect(),
                Value::Array(values) => values.iter_mut().for_each(close),
                Value::Object(fields) => fields.values_mut().for_each(close),
                _ => {}
            }
        }
        let mut data = match &spec.data { PartData::Diagram { graph } => connected(&json!(graph)), data => json!(data) };
        without(&mut data, &mut |name, value| LOOKS.contains(&name) || name == "columns" && value.is_number());
        close(&mut data);
        let shown = data.to_string();
        without(&mut data, &mut |name, _| SHOWN.contains(&name));
        Self { told: data.to_string(), shown, preset: spec.preset.clone() }
    }
}

/// The boxes, the arrows and the groups of a graph, which name each other by their places in these lists. Where a box stands follows from that, or somebody has
/// moved it.
fn connected(graph: &Value) -> Value {
    let list = |name: &str| graph[name].as_array().map(Vec::as_slice).unwrap_or_default();
    let at = |name: &str, id: &Value| list(name).iter().position(|entry| entry["id"] == *id);
    let nodes = list("nodes").iter().map(|node| json!([node["label"], node["detail"], node["kind"], node["icon"], at("groups", &node["group"])])).collect::<Vec<_>>();
    let edges = list("edges").iter().map(|edge| json!([at("nodes", &edge["source"]), at("nodes", &edge["target"]), edge["label"], edge["badge"]["number"], edge["arrow"], edge["start_arrow"], edge["dashed"]])).collect::<Vec<_>>();
    let groups = list("groups").iter().map(|group| json!([group["label"], group["icon"], at("groups", &group["parent"])])).collect::<Vec<_>>();
    json!([nodes, edges, groups])
}

/// What an element says by itself: its words without the spaces and the line breaks between them, its cells or its values.
pub(crate) fn words(element: &Element) -> String {
    match element {
        Element::Text { text, .. } | Element::Shape { text, .. } => text.split_whitespace().collect(),
        Element::Table { rows, .. } => json!(rows).to_string(),
        Element::Chart { categories, series, .. } => json!([categories, series.iter().map(|series| json!([series.name, series.values])).collect::<Vec<_>>()]).to_string(),
        _ => String::new(),
    }
}

/// Whether two elements have the same content, in whatever look.
fn says_the_same(left: &Element, right: &Element) -> bool {
    match (left, right) {
        (Element::Text { text, .. } | Element::Shape { text, .. }, Element::Text { text: other, .. } | Element::Shape { text: other, .. }) => text.trim() == other.trim(),
        (Element::Table { rows, .. }, Element::Table { rows: others, .. }) => rows == others,
        (Element::Chart { kind, categories, series, .. }, Element::Chart { kind: other, categories: names, series: others, .. }) => {
            kind == other && categories == names && series.len() == others.len() && series.iter().zip(others).all(|(series, other)| series.name == other.name && series.values == other.values)
        }
        (Element::Picture { base64, .. }, Element::Picture { base64: other, .. }) => base64 == other,
        (Element::Group { children, .. }, Element::Group { children: others, .. }) => {
            let speaks = |element: &&Element| matches!(element, Element::Picture { .. }) || !words(element).is_empty();
            let [left, right] = [children, others].map(|children| element_list(children).into_iter().filter(speaks).collect::<Vec<_>>());
            left.len() == right.len() && left.into_iter().zip(right).all(|(left, right)| says_the_same(left, right))
        }
        _ => discriminant(left) == discriminant(right),
    }
}

/// An element of a card and which one it is there, with the place of its words among those of the card and that of each of its lines.
struct Part<'a> { at: usize, element: &'a Element, words: Range<usize>, lines: Vec<Range<usize>> }

/// Where the words of an element are among those of its card, and those of each of its lines. Where there are none the range is empty.
type Words = (Range<usize>, Vec<Range<usize>>);

/// What a card says: its words without the spaces between them, each paragraph on a line of its own. A diagram that is still one has its definition as well.
#[derive(Default)]
struct View<'a> { said: String, parts: Vec<Part<'a>>, drawn: Option<Drawn> }

impl<'a> View<'a> {
    /// `number` is the one that the name of a step has in front of it.
    fn add(&mut self, at: usize, element: &'a Element, number: Option<usize>) {
        let mut lines: Vec<(bool, String)> = match element {
            Element::Text { text, format, .. } | Element::Shape { text, format, .. } => {
                paragraphs(text, format).into_iter().map(|line| (line.continued, line.runs.iter().flat_map(|run| run.text.split_whitespace()).collect())).collect()
            }
            _ => vec![(false, words(element))],
        };
        if let Some((number, (_, line))) = number.zip(lines.first_mut()) { if let Some(name) = line.strip_prefix(&format!("{number}.")).map(str::to_owned) { *line = name; } }
        let mut apart = true;
        let lines: Vec<Range<usize>> = lines.into_iter().map(|(continued, line)| {
            // Where a design has ended a line, the paragraph goes on.
            apart |= !continued;
            if !line.is_empty() { if apart && !self.said.is_empty() { self.said.push('\n'); } apart = false; }
            let start = self.said.len();
            self.said.push_str(&line);
            start..self.said.len()
        }).collect();
        let mut spoken = lines.iter().filter(|line| !line.is_empty());
        let words = spoken.next().map_or(0..0, |first| first.start..spoken.next_back().unwrap_or(first).end);
        self.parts.push(Part { at, element, words, lines });
    }

    fn part(&self, id: &str) -> Option<&Part<'a>> { self.parts.iter().find(|part| part.element.bounds().0 == id) }

    /// Its lines with these words, and its texts of several lines that have just them: the element, whether it has no others, and which of its lines it is.
    fn with(&self, words: &str) -> Vec<(&'a Element, bool, Option<usize>)> {
        let same = |own: &Range<usize>| !own.is_empty() && self.said[own.clone()].replace('\n', "") == words;
        self.parts.iter().flat_map(|part| {
            let lines = part.lines.iter().enumerate().filter(|(_, line)| same(line)).map(|(at, line)| (part.element, part.words == *line, Some(at)));
            lines.chain(Some((part.element, true, None)).filter(|_| same(&part.words) && !part.lines.contains(&part.words)))
        }).collect()
    }

    /// Where the words of the elements that are on a card `now` were in what it said when it was made. The names of the elements tell where both have the same ones
    /// with words, and in a diagram that has kept its IDs or, in another design, most of its texts under their numbers. A design that the deck has got since may
    /// divide a card in another way. Then the order of the paragraphs tells if there are as many as before. Otherwise only the text of an element is known, and
    /// not its lines.
    fn then(&self, now: &View<'a>) -> BTreeMap<&'a str, Words> {
        let [was, is] = [&self.said, &now.said].map(|said| {
            let mut from = 0;
            said.split('\n').map(|line| { let start = from; from += line.len() + 1; start..start + line.len() }).collect::<Vec<_>>()
        });
        // In a paragraph with other words only its two ends are known.
        let at = |place: usize| {
            let paragraph = is.iter().position(|own| own.start <= place && place <= own.end)?;
            let (own, then) = (&is[paragraph], &was[paragraph]);
            if now.said[own.clone()] == self.said[then.clone()] { return Some(then.start + place - own.start); }
            if place == own.start { Some(then.start) } else { Some(then.end).filter(|_| place == own.end) }
        };
        let turned = |words: &Range<usize>| Some(words).filter(|words| !words.is_empty() && was.len() == is.len()).and_then(|words| Some(at(words.start)?..at(words.end)?)).unwrap_or_default();
        let in_order: BTreeMap<&str, Words> = now.parts.iter().map(|part| (part.element.bounds().0, (turned(&part.words), part.lines.iter().map(turned).collect()))).collect();
        let mut by_name: BTreeMap<&str, Words> = now.parts.iter().filter_map(|part| {
            let id = part.element.bounds().0;
            let own = self.parts.iter().find(|other| own_name(other.element.bounds().0) == own_name(id))?;
            Some((id, (own.words.clone(), own.lines.clone())))
        }).collect();
        // How many lines say what they said then.
        let same = |then: &BTreeMap<&str, Words>| now.parts.iter().filter_map(|part| {
            let (_, lines) = then.get(part.element.bounds().0)?;
            Some(part.lines.iter().zip(lines).filter(|(line, then)| !line.is_empty() && now.said[(*line).clone()] == self.said[(*then).clone()]).count())
        }).sum::<usize>();
        let kept = same(&by_name);
        let spoken = |view: &View<'a>| view.parts.iter().filter(|part| !part.words.is_empty()).map(|part| part.element.bounds().0).collect::<BTreeSet<_>>();
        let all = now.parts.iter().flat_map(|part| &part.lines).filter(|line| !line.is_empty()).count();
        let named = if self.drawn.is_some() { 2 * kept > all || now.parts.iter().all(|part| self.part(part.element.bounds().0).is_some()) } else { spoken(self) == spoken(now) };
        if was.len() == is.len() && (!named || same(&in_order) > kept) { return in_order; }
        if !named { by_name.values_mut().for_each(|(_, lines)| lines.clear()); }
        by_name
    }
}

/// What the cards of a slide say. `parts` are the managed parts of its deck.
fn views<'a>(index: usize, slide: &'a Slide, section: &Section, parts: &[PartInstance]) -> BTreeMap<Place<'a>, View<'a>> {
    let mut places: BTreeMap<Place<'a>, Vec<(usize, &'a Element)>> = BTreeMap::new();
    for element in element_list(&slide.elements).into_iter().filter(|element| !matches!(element, Element::Group { .. })) {
        let (place, at) = place(index, element.bounds().0);
        places.entry(place).or_default().push((at, element));
    }
    let holds = |part: &&PartInstance, id: &str| part.slide_id == slide.id && element_list(&slide.elements).iter().any(|group| {
        matches!(group, Element::Group { id: own, children, .. } if *own == part.element_id && element_list(children).iter().any(|child| child.bounds().0 == id))
    });
    places.into_iter().map(|(place, mut elements)| {
        // Somebody may have put one of them in front of the others.
        elements.sort_by_key(|(at, element)| (*at, element.bounds().0));
        // Where the steps of a process stand in rows, their names have numbers in front of them.
        let number = match &place { Place::Card("label", numbers) if section.layout == Layout::Process => numbers.first().copied(), _ => None };
        let mut view = View::default();
        if let (Place::Diagram(_), Some((_, first))) = (&place, elements.first()) { view.drawn = parts.iter().find(|part| holds(part, first.bounds().0)).map(|part| Drawn::of(&part.spec)); }
        for (at, element) in elements { view.add(at, element, number.filter(|_| ROLES[at] == "label")); }
        (place, view)
    }).collect()
}

/// A card with what it said when its slide was made, and with what it says now where somebody has changed that. `then` tells where the words of its elements
/// were before that. A card that is `gone` was taken off the slide.
struct Card<'a> { place: Place<'a>, views: Vec<View<'a>>, then: BTreeMap<&'a str, Words>, gone: bool }

impl<'a> Card<'a> {
    fn name(&self) -> Option<&'a str> { match self.place { Place::Card(..) => None, Place::Diagram(name) | Place::Named(name) | Place::Frame(_, name) => Some(name) } }

    /// What another card must have in common with it: the number of a page or of a step is no value.
    fn known(&self, view: usize) -> (Option<&'static str>, &str) { (match self.place { Place::Frame(word, _) => Some(word), _ => None }, &self.views[view].said) }

    /// Where the words of an element of the slide, or those of one of its lines, are in this `view`.
    fn at(&self, view: usize, id: &str, line: Option<usize>) -> Option<&Range<usize>> {
        let (all, lines) = if view + 1 < self.views.len() { self.then.get(id).map(|(all, lines)| (all, lines))? } else { self.views[view].part(id).map(|part| (&part.words, &part.lines))? };
        line.map_or(Some(all), |line| lines.get(line)).filter(|words| !words.is_empty())
    }

    /// Whether another card that says the same as this `view` can be the same one. The words of a diagram do not tell.
    fn is_like(&self, view: usize, other: &Card<'_>, same: impl Fn(&Drawn, &Drawn) -> bool) -> bool {
        let diagrams = [&self.place, &other.place].map(|place| matches!(place, Place::Diagram(_)));
        diagrams == [false; 2] || diagrams == [true; 2] && self.views[view].drawn.as_ref().zip(other.views[0].drawn.as_ref()).is_some_and(|(own, other)| same(own, other))
    }
}

/// One of two slides: its place in the deck, its elements, and its cards in their order. `data` are its charts and tables that the report has made.
pub(crate) struct Side<'a> { pub(crate) index: usize, pub(crate) elements: Vec<&'a Element>, ids: BTreeMap<&'a str, &'a Element>, cards: Vec<Card<'a>>, data: BTreeSet<&'a str> }

impl<'a> Side<'a> {
    /// `parts` are the managed parts of the deck, and `made` is that deck as its report makes it.
    pub(crate) fn of(index: usize, slide: &'a Slide, section: &Section, parts: &[PartInstance], made: Option<&'a CompiledReport>) -> Self {
        let made = made.and_then(|made| Some((made.deck.slides.get(index)?, &made.parts)));
        let mut earlier = made.map(|(slide, parts)| views(index, slide, section, parts)).unwrap_or_default();
        let elements = element_list(&slide.elements);
        let ids: BTreeMap<&str, &Element> = elements.iter().map(|element| (element.bounds().0, *element)).collect();
        let mut cards: Vec<Card<'a>> = views(index, slide, section, parts).into_iter().map(|(place, view)| {
            let shared = |first: &View<'a>| view.parts.iter().any(|part| first.part(part.element.bounds().0).is_some());
            // The elements of a diagram have other IDs in another design, and also as soon as its definition is another one.
            let elsewhere = |first: &View<'a>| first.parts.iter().any(|part| ids.contains_key(part.element.bounds().0));
            let again = |first: &View<'a>| shared(first) || !elsewhere(first) && first.drawn.as_ref().zip(view.drawn.as_ref()).is_some_and(|(first, own)| first.told == own.told);
            let diagram = matches!(place, Place::Diagram(_));
            let known = if diagram { earlier.iter().find(|(other, first)| matches!(other, Place::Diagram(_)) && again(first)).map(|(other, _)| other.clone()) } else { Some(place.clone()) };
            let views = match known.and_then(|known| earlier.remove(&known)) {
                Some(first) if first.said != view.said => vec![first, view],
                Some(first) if diagram && shared(&first) => vec![first],
                // The deck may have had another design, which gives the same words to other elements.
                _ => vec![view],
            };
            let then = if let [first, now] = &views[..] { first.then(now) } else { BTreeMap::new() };
            Card { place, views, then, gone: false }
        }).collect();
        // Of several cards that say the same, the second one stays the second when the first is gone.
        cards.extend(earlier.into_iter().map(|(place, view)| Card { place, views: vec![view], then: BTreeMap::new(), gone: true }));
        cards.sort_by(|left, right| left.place.cmp(&right.place));
        let first = made.map(|(slide, _)| element_list(&slide.elements)).unwrap_or_default();
        let data = first.into_iter().filter(|element| matches!(element, Element::Chart { .. } | Element::Table { .. })).map(|element| element.bounds().0).filter(|id| ids.contains_key(id)).collect();
        Self { index, ids, elements, cards, data }
    }

    pub(crate) fn element(&self, id: &str) -> Option<&'a Element> { self.ids.get(id).copied() }

    /// Whether this chart or table is a copy, or one that somebody has put there, beside the one that the report has made.
    pub(crate) fn is_beside(&self, element: &Element) -> bool {
        !self.data.contains(element.bounds().0) && self.elements.iter().any(|other| discriminant(*other) == discriminant(element) && self.data.contains(other.bounds().0))
    }

    /// The elements on its cards as they were made, with whether somebody has taken them off the slide.
    pub(crate) fn made(&self) -> impl Iterator<Item = (bool, &'a Element)> + '_ { self.cards.iter().flat_map(|card| card.views[0].parts.iter().map(|part| (card.gone, part.element))) }
}

/// A slide of a report and the one that it is after a change of the report. Each old card has the one that says now what its first view does, and one for the
/// second view if it has that: somebody may have changed the slide first and then the report in the same way. `first` has the new cards that an old one on the
/// slide has by its first view.
pub(crate) struct Matched<'a> { pub(crate) was: Side<'a>, pub(crate) now: Side<'a>, pairs: Vec<Vec<(usize, usize)>>, first: BTreeSet<usize>, places: BTreeMap<&'a str, usize> }

impl<'a> Matched<'a> {
    pub(crate) fn of(was: Side<'a>, now: Side<'a>) -> Self {
        let mut said: BTreeMap<(Option<&str>, &str), Vec<usize>> = BTreeMap::new();
        for (right, card) in now.cards.iter().enumerate().filter(|(_, card)| !card.views[0].said.is_empty()) { said.entry(card.known(0)).or_default().push(right); }
        let find = |last: bool| {
            let mut pairs = Vec::new();
            for (left, card) in was.cards.iter().enumerate() {
                let view = if last { card.views.len() - 1 } else { 0 };
                // Of two texts with the same words the one that has kept its name is the same one.
                let name = card.name().map(|name| renumbered(name, was.index, now.index));
                let others = said.get(&card.known(view)).into_iter().flatten().filter(|right| card.is_like(view, &now.cards[**right], |own, other| own.told == other.told));
                pairs.extend(others.map(|right| ((if card.gone { 2 } else { view }, name.as_deref() != now.cards[*right].name()), left, *right)));
            }
            paired(was.cards.len(), pairs)
        };
        let mut pairs: Vec<Vec<(usize, usize)>> = find(false).into_iter().map(|right| right.map(|right| (0, right)).into_iter().collect()).collect();
        let first = pairs.iter().zip(&was.cards).filter(|(_, card)| !card.gone).flat_map(|(pairs, _)| pairs.iter().map(|(_, right)| *right)).collect();
        if was.cards.iter().any(|card| card.views.len() > 1) {
            for (left, right) in find(true).into_iter().enumerate().filter(|(left, _)| was.cards[*left].views.len() > 1) { pairs[left].extend(right.map(|right| (1, right))); }
        }
        let places = was.cards.iter().enumerate().flat_map(|(card, own)| own.views.iter().flat_map(|view| &view.parts).map(move |part| (part.element.bounds().0, card))).collect();
        Self { was, now, pairs, first, places }
    }

    /// Whether a card has this partner only by the words that somebody has exchanged with those of another card, whose partner it is.
    fn exchanged(&self, (view, next): (usize, usize)) -> bool { view > 0 && self.first.contains(&next) }

    /// Whether an element has words, or had some when its slide was made.
    pub(crate) fn speaks(&self, id: &str) -> bool {
        self.places.get(id).map(|card| &self.was.cards[*card]).is_some_and(|card| (0..card.views.len()).any(|view| card.at(view, id, None).is_some()))
    }

    /// The element that has the words of an old one on the changed slide, or those of one of its lines: whether it has no others, and which of its lines has
    /// just these. There can be two where somebody has changed words on the card.
    pub(crate) fn again(&self, id: &str, line: Option<usize>) -> Vec<(&'a Element, bool, Option<usize>)> {
        let pairs = self.places.get(id).map(|card| (&self.was.cards[*card], &self.pairs[*card]));
        pairs.into_iter().flat_map(|(card, pairs)| pairs.iter().filter(|pair| !self.exchanged(**pair)).filter_map(|(view, next)| {
            let words = card.at(*view, id, line)?;
            let part = self.now.cards[*next].views[0].parts.iter().find(|part| part.words.start <= words.start && words.end <= part.words.end)?;
            Some((part.element, part.words == *words, part.lines.iter().position(|line| line == words)))
        })).collect()
    }

    /// Where the changed slide has these words on the card of an old element, if just one place there has them. It tells in the same way as `again`. When two lines
    /// of the old card have them, as where somebody has added one, nobody can say which one is meant.
    pub(crate) fn only(&self, id: &str, words: &str) -> Option<(&'a Element, bool, Option<usize>)> {
        let card = *self.places.get(id)?;
        if self.was.cards[card].views.last()?.with(words).len() > 1 { return None; }
        let mut found: Vec<_> = self.pairs[card].iter().filter(|pair| !self.exchanged(**pair)).flat_map(|(_, next)| self.now.cards[*next].views[0].with(words)).collect();
        found.pop().filter(|_| found.is_empty())
    }

    /// The card that an old one is now, as far as anybody can say that: the words of two cards may have been exchanged on the slide.
    fn next(&self, card: usize) -> Option<(usize, usize)> { match self.pairs[card][..] { [only] if !self.exchanged(only) => Some(only), _ => None } }

    /// The group that a diagram is on the changed slide, which has another name beside a message. Nothing on the slide may have been changed by hand.
    fn diagram(&self, card: usize) -> Option<&'a Element> {
        let (was, (view, next)) = (&self.was.cards[card], self.next(card)?);
        if view + 1 < was.views.len() || !was.is_like(view, &self.now.cards[next], |own, other| own.shown == other.shown) { return None; }
        let id = self.now.cards[next].views[0].parts.first()?.element.bounds().0;
        self.now.elements.iter().copied().find(|other| matches!(other, Element::Group { children, .. } if element_list(children).iter().any(|child| child.bounds().0 == id)))
    }

    /// The element that an old one is now. A setting that is about its content (`same`) needs one with the same content, and a text needs the same card. What
    /// has no words, such as an icon, goes with its card too, and a diagram with what is in it. A chart, a table or a picture that both slides have just once is
    /// known wherever it stands.
    pub(crate) fn counterpart(&self, id: &str, same: bool) -> Option<&'a Element> {
        let element = self.was.element(id)?;
        if let Element::Group { children, .. } = element {
            let inside: BTreeSet<&str> = children.iter().map(|child| child.bounds().0).collect();
            // Somebody may have taken a line or a box out of it.
            let whole = |card: &Card<'_>| matches!(card.place, Place::Diagram(_)) && !card.gone && card.views.last().is_some_and(|view| {
                let mut left = view.parts.iter().map(|part| part.element.bounds().0).filter(|id| self.was.element(id).is_some()).peekable();
                !view.said.is_empty() && left.peek().is_some() && left.all(|id| inside.contains(id))
            });
            if let Some(card) = self.was.cards.iter().position(whole) { return self.diagram(card); }
        }
        let (data, picture) = (matches!(element, Element::Table { .. } | Element::Chart { .. }), matches!(element, Element::Picture { .. }));
        let alike = |other: &&'a Element| discriminant(*other) == discriminant(element) && (!same || says_the_same(element, other));
        let once = |side: &Side<'a>| { let mut found = side.elements.iter().copied().filter(alike); found.next().filter(|_| found.next().is_none()) };
        let own = match self.places.get(id).filter(|card| same && !data && self.was.cards[**card].views.iter().any(|view| !view.said.is_empty())) {
            Some(card) if self.speaks(id) => {
                let (_, next) = self.next(*card)?;
                // The number that a design has put in front of the name of a step is none of its words.
                let says = |view: &View<'a>, id: &str| Some(view.said[view.part(id)?.words.clone()].replace('\n', ""));
                let own = self.was.cards[*card].views.last().and_then(|view| says(view, id))?;
                return self.again(id, None).into_iter().find(|(other, whole, _)| *whole && says(&self.now.cards[next].views[0], other.bounds().0).as_ref() == Some(&own)).map(|(other, ..)| other);
            }
            Some(card) => self.next(*card).and_then(|(view, next)| {
                let (was, now) = (&self.was.cards[*card], &self.now.cards[next]);
                let (own, others) = (was.views.iter().find(|view| view.part(id).is_some())?, &now.views[0].parts);
                if matches!(was.place, Place::Card(..)) { let at = own.part(id)?.at; return others.iter().find(|other| other.at == at).map(|other| other.element).filter(alike); }
                // A diagram may have several that are the same, and others where it has another form or emphasizes something else, or in another design.
                let drawn = |parts: &[Part<'a>]| parts.iter().map(|part| discriminant(part.element)).collect::<Vec<_>>();
                if !was.is_like(view, now, |own, other| (&own.shown, &own.preset) == (&other.shown, &other.preset)) || drawn(&own.parts) != drawn(others) { return None; }
                own.parts.iter().position(|part| part.element.bounds().0 == id).map(|at| others[at].element).filter(alike)
            }),
            None => self.now.element(&renumbered(id, self.was.index, self.now.index)).filter(alike),
        };
        own.or_else(|| once(&self.was).and(once(&self.now)).filter(|_| data || picture))
    }

    /// What stands now in the place of an element that is a decoration or not whatever the slide says: of a line, of a shape without words, or of a text in the
    /// frame of the slide, such as its number. Beside the frame it must have no words either, for a decoration is not read out.
    pub(crate) fn decoration(&self, id: &str) -> Option<&'a Element> {
        let element = self.was.element(id)?;
        let framed = self.places.get(id).is_some_and(|card| matches!(self.was.cards[*card].place, Place::Frame(..)));
        let silent = |element: &Element| framed || !matches!(element, Element::Picture { .. } | Element::Group { .. }) && words(element).is_empty();
        let own = renumbered(id, self.was.index, self.now.index);
        // In a diagram with another definition it has the same number.
        let same = |other: &&'a Element| in_diagram(&own).is_some_and(|own| in_diagram(other.bounds().0) == Some(own));
        let now = self.now.element(&own).or_else(|| self.now.elements.iter().copied().find(same));
        now.filter(|other| discriminant(*other) == discriminant(element) && silent(element) && silent(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_says_where_its_element_stands() {
        let card = |kind, numbers: &[usize], role: &str| (Place::Card(kind, numbers.to_vec()), ROLES.iter().position(|other| *other == role).unwrap());
        for (id, expected) in [
            ("s2-column-1", card("column", &[1], "")), ("s2-column-1-head", card("column", &[1], "head")), ("s2-cell-1-2-icon-disc", card("cell", &[1, 2], "icon-disc")),
            ("s2-left", card("", &[0], "")), ("s2-right-head", card("", &[1], "head")), ("s2-label-3", card("label", &[3], "label")), ("s2-detail-3", card("label", &[3], "detail")),
            ("s2-metric-value", card("metric", &[], "value")), ("s2-metric-2-label", card("metric", &[2], "label")), ("metric-value-0", card("metric", &[0], "value")),
            ("s2-quote", card("quote", &[], "")), ("s2-attribution", card("quote", &[], "caption")), ("process-text-1", card("process", &[1], "")), ("process-node-1", card("process", &[1], "surface")),
            ("s2-primary", card("primary", &[], "")), ("s2-primary-caption", card("primary", &[], "caption")), ("s2-primary-4f0c2a9b1e-7", (Place::Diagram("s2-primary"), 7)),
            // The names of the nodes of a diagram are up to its author.
            ("part-0123456789abcdef01234567-4f0c2a9b1e-n-title", (Place::Diagram("part-0123456789abcdef01234567"), 0)), ("s2-primary-4f0c2a9b1e-e-number", (Place::Diagram("s2-primary"), 0)),
            ("s2-title", (Place::Frame("title", "s2-title"), 0)), ("title", (Place::Frame("title", "title"), 0)), ("s2-marker-2", (Place::Frame("marker", "s2-marker-2"), 0)),
            ("number-0", (Place::Frame("number", "number-0"), 0)), ("s2-step-1-number", (Place::Frame("number", "s2-step-1-number"), 0)),
            // Copies, what stands on another slide and everything that somebody has named.
            ("s2-column-1-copy", (Place::Named("s2-column-1-copy"), 0)), ("s2-title-copy", (Place::Named("s2-title-copy"), 0)), ("s1-column-1", (Place::Named("s1-column-1"), 0)),
            ("copy-1a2b3c4d", (Place::Named("copy-1a2b3c4d"), 0)), ("s2", (Place::Named("s2"), 0)), ("-", (Place::Named("-"), 0)), ("metric-value-x", (Place::Named("metric-value-x"), 0)),
        ] { assert_eq!(place(1, id), expected, "{id}"); }
        // A diagram can have more elements than a card has roles.
        for (id, expected) in [("s2-column-1-value", Some((Place::Card("column", vec![1]), "value"))), ("s2-column-1", None), ("s2-primary-4f0c2a9b1e-57", None), ("mine-4f0c2a9b1e-1", None)] {
            assert_eq!(figure(1, id), expected, "{id}");
        }
    }
}
