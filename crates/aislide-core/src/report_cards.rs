//! What belongs together on a slide of a report: a card, a quote with its author, a diagram. A number or a name in it says nothing without the rest, and a
//! design may give its texts to several elements or end their lines elsewhere. So what somebody has set on one of them goes along to where the changed slide
//! says all of this again, whatever was grouped, copied or put in front on the slide before. What somebody has changed on the slide itself is gone with it: a
//! card is known by what it said when its slide was made, and only then by what it says now.
use crate::{document::Document, media::redrawn, model::{element_list, Element, Slide}, parts::{entries, state::PartInstance, PartData, PartSpec}, report::{compile_like, compile_report, designed_name, CompiledReport, Layout, Section}, report_diagrams::Diagram, report_sources::{paired, renumbered, without}, rich_text::paragraphs};
use serde_json::{json, Value};
use std::{cell::OnceCell, collections::{BTreeMap, BTreeSet}, mem::discriminant, ops::Range};

/// The words in the IDs of the texts that belong to the slide itself, as its title and the numbers of its steps do.
const FRAME: [&str; 6] = ["title", "period", "footer", "page", "number", "marker"];

/// The words in the IDs of the texts that a design sets by themselves beside the cards.
const SPOKEN: [&str; 10] = ["message", "lead-message", "statement", "body", "support", "decision", "context", "evidence", "subtitle", "meta"];

/// What stands behind the place of a card in the IDs of its elements, in the order in which a card is read. Those behind the caption have no words.
const ROLES: [&str; 12] = ["head", "label", "value", "", "detail", "caption", "area", "icon", "icon-disc", "surface", "separator", "mark"];

/// The slides of a document as its report makes them. What somebody changes on a slide leaves the IDs of its elements, so this tells what each of them was. All
/// designs give the same ones, but a deck that was made without a design has others, also when it has got one since. There is nothing where no caller, no link
/// and no setting has `asked` for it, or where the report cannot be compiled any more.
pub(crate) fn made(document: &Document, asked: bool) -> Option<CompiledReport> {
    let asks = |slide: &Slide| slide.review.as_ref().is_some_and(|review| !review.accessibility.is_empty()) || element_list(&slide.elements).iter().any(|element| matches!(element, Element::Picture { .. }));
    if !asked && document.bindings.is_empty() && !document.deck.slides.iter().any(asks) { return None; }
    let mut report = document.report.clone()?;
    crate::report_pictures::restore(&mut report, document).ok()?;
    let designed = |slide: &Slide| element_list(&slide.elements).iter().any(|element| designed_name(&slide.id, element.bounds().0).is_some());
    if document.deck.slides.iter().any(designed) { return compile_like(&report, &document.deck, None).ok(); }
    let mut compiled = compile_report(&report).ok()?;
    // Its slides can have a date, a footer or a number that was switched on for the deck since.
    let own = std::mem::replace(&mut compiled.deck.design, document.deck.design.clone());
    let slides = 0..compiled.deck.slides.len();
    crate::fields::complete(&mut compiled.deck, slides, |_, template| crate::fields::shows(&document.deck, template), true).ok()?;
    compiled.deck.design = own;
    Some(compiled)
}

/// Where an element stands: on the card of this kind with these numbers, in the diagram of this name, in something with a name of its own, or in the frame of the
/// slide.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Place<'a> { Card(&'a str, Vec<usize>), Diagram(&'a str), Named(&'a str), Frame(&'static str, &'a str) }

/// The name of the diagram that an element of a slide is in, and what it is called there. In a graph that is what its author calls it, as in `s2-primary.graph-n-client`, and in a list
/// the ID of its entry with what it is of that, as in `s2-primary.i3.text`. In any other preset the digest of the definition stands between them, as in
/// `s2-primary-4f0c2a9b1e-7`, or a word if there is something to click, as in `s2-primary-interactive-text-7`. A name like `note.title` can be that of any text, so what belongs to a
/// list itself is known only in one that a report has made.
fn in_diagram<'a>(slide: &str, id: &'a str) -> Option<(&'a str, &'a str)> {
    let listed = || entries::drawn(id).filter(|(root, own)| !entries::key(own).is_empty() || designed_name(slide, root).is_some());
    if let Some(found) = crate::graphs::named(id).or_else(listed) { return Some(found); }
    // The ID of the slide can look like a digest as well.
    let start = designed_name(slide, id).map_or(0, |own| id.len() - own.len());
    let mut from = start;
    for step in id[start..].split('-') {
        let until = from + step.len();
        let own = id.get(until + 1..).unwrap_or_default();
        let digest = step.len() == 10 && step.bytes().all(|byte| byte.is_ascii_hexdigit());
        if from > start && (digest || step == "interactive" && clicked(own).is_some()) { return Some((&id[..from - 1], own)); }
        from = until + 1;
    }
    None
}

/// The number of an element in a diagram with something to click, where the texts and the areas are counted by themselves.
fn clicked(own: &str) -> Option<usize> { own.strip_prefix("text-").or_else(|| own.strip_prefix("rect-"))?.parse().ok() }

/// What an element is called in its diagram. Any other one has its whole ID.
fn own_name<'a>(slide: &str, id: &'a str) -> &'a str { in_diagram(slide, id).map_or(id, |(_, own)| own) }

/// Where the element with this ID stands, and which one it is there: its role on a card, or its number in a diagram. A design names the kind and the numbers of a
/// card behind the ID of the slide: `s2-column-1` and `s2-column-1-head` are on one card, and so are `s2-label-3` and `s2-detail-3`. In the fixed layout the
/// metrics and the steps of a process have several elements, such as `metric-value-0`, and a text has a line above it. Any other ID, such as that of a copy, is a name of
/// its own.
fn place<'a>(slide: &str, id: &'a str) -> (Place<'a>, usize) {
    if let Some((name, own)) = in_diagram(slide, id) { return (Place::Diagram(name), own.parse().ok().or_else(|| clicked(own)).unwrap_or(0)); }
    let named = designed_name(slide, id);
    let steps: Vec<&str> = named.unwrap_or(id).split('-').collect();
    let number = |step: &&str| match *step { "left" => Some(0), "right" => Some(1), step => step.parse().ok() };
    let card = |kind, numbers, role: &[&str]| { let role = role.join("-"); ROLES.iter().position(|other| *other == role).map(|role| (Place::Card(kind, numbers), role)) };
    let (designed, own) = (named.is_some(), &steps[..]);
    // The numbers of the steps are the only ones in the frame that a card has. A design calls them markers where the steps stand in rows.
    let frame = |word: &&str| own.first() == Some(word) && own[1..].iter().all(|step| number(step).is_some()) || designed && *word == "number" && own.last() == Some(word);
    if let Some(word) = FRAME.into_iter().find(frame) { return (Place::Frame(if word == "marker" { "number" } else { word }, id), 0); }
    let found = match own {
        ["metric", what, at] if !designed => at.parse().ok().and_then(|at| card("metric", vec![at], &[*what])),
        ["process", what, at] if !designed => at.parse().ok().and_then(|at| card("process", vec![at], &[match *what { "text" => "", "node" => "surface", _ => "separator" }])),
        [what @ ("body" | "rule"), at] if !designed => at.parse().ok().and_then(|at| card("body", vec![at], &[if *what == "rule" { "separator" } else { "" }])),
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


/// Whether an element leads from one step of a process to the next one: an arrow between two cards, or the line between two numbers of a list. `own` is its ID without the
/// name of the slide.
fn leads(layout: Layout, own: &str) -> bool { own.starts_with("connector-") || layout == Layout::Process && own.starts_with("line-") }

/// The message that is the title of its slide: on the last one that is the sentence from which the next steps follow.
fn entitled(slide: &Slide, layout: Layout) -> Option<&str> {
    if layout != Layout::Closing { return None; }
    let [title, message] = ["title", "message"].map(|own| { let id = format!("{}-{own}", slide.id); element_list(&slide.elements).into_iter().map(|element| element.bounds().0).find(|own| *own == id) });
    message.filter(|_| title.is_none())
}

/// Which metric of its slide a text belongs to, by its place, and whether it is the value, the label or the detail.
pub(crate) fn figure<'a>(slide: &str, id: &'a str) -> Option<(Place<'a>, &'static str)> {
    match place(slide, id) { (place @ Place::Card(..), role) if ["value", "label", "detail"].contains(&ROLES[role]) => Some((place, ROLES[role])), _ => None }
}

/// What a diagram is beside its words, for these do not tell when one of them belongs to something else: which box stands where, which arrow goes from where to
/// where, how long a bar is and which rows have an icon. Colors, sizes, spaces and line breaks are left out. `shown` has what it emphasizes as well, and with
/// the pictures and the preset it decides which elements without words there are.
struct Drawn { told: String, shown: String, pictures: Vec<String>, preset: String }

impl Drawn {
    fn of(spec: &PartSpec) -> Self {
        const LOOKS: [&str; 11] = ["accent", "alt", "body_size", "boxed", "color", "decorative", "fill", "heading_color", "heading_fill", "icon_fill", "spacing"];
        const SHOWN: [&str; 5] = ["detail_emphasis", "emphasis", "focus", "highlight", "mime_type"];
        fn close(value: &mut Value) {
            match value {
                Value::String(text) => *text = text.split_whitespace().collect(),
                Value::Array(values) => values.iter_mut().for_each(close),
                Value::Object(fields) => fields.values_mut().for_each(close),
                _ => {}
            }
        }
        // An entry is the same one under whatever ID.
        let unnamed = |data: &PartData| { let mut data = data.clone(); crate::ids::of_data_mut(&mut data).into_iter().for_each(String::clear); json!(data) };
        let mut data = match &spec.data { PartData::Diagram { graph } => connected(&json!(graph)), data => unnamed(data) };
        without(&mut data, &mut |name, value| LOOKS.contains(&name) || name == "columns" && value.is_number());
        let mut pictures = Vec::new();
        without(&mut data, &mut |name, value| name == "base64" && { pictures.extend(value.as_str().map(str::to_owned)); true });
        close(&mut data);
        let shown = data.to_string();
        without(&mut data, &mut |name, _| SHOWN.contains(&name));
        Self { told: data.to_string(), shown, pictures, preset: spec.preset.clone() }
    }

    /// Whether another one shows the same, with its icons in whatever color.
    fn shows(&self, other: &Self) -> bool {
        self.shown == other.shown && self.pictures.len() == other.pictures.len() && self.pictures.iter().zip(&other.pictures).all(|(own, other)| own == other || redrawn(own, other))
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

    /// Where the words of the elements that are on a card `now` of a slide were in what it said when it was made. The names of the elements tell where both have the same ones
    /// with words, and in a diagram that has kept its IDs or, in another design, most of its texts under their numbers. A design that the deck has got since may
    /// divide a card in another way. Then the order of the paragraphs tells if there are as many as before. Otherwise only the text of an element is known, and
    /// not its lines.
    fn then(&self, now: &View<'a>, slide: &str) -> BTreeMap<&'a str, Words> {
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
            let own = self.parts.iter().find(|other| own_name(slide, other.element.bounds().0) == own_name(slide, id))?;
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

/// The words of an element without the spaces between them, each paragraph on a line of its own.
pub(crate) fn said(element: &Element) -> String {
    let mut view = View::default();
    view.add(0, element, None);
    view.said
}

/// What the cards of a slide say. `parts` are the managed parts of its deck.
fn views<'a>(slide: &'a Slide, section: &Section, parts: &[PartInstance]) -> BTreeMap<Place<'a>, View<'a>> {
    let mut places: BTreeMap<Place<'a>, Vec<(usize, &'a Element)>> = BTreeMap::new();
    let entitled = entitled(slide, section.layout);
    for element in element_list(&slide.elements).into_iter().filter(|element| !matches!(element, Element::Group { .. })) {
        let id = element.bounds().0;
        let (place, at) = if Some(id) == entitled { (Place::Frame("title", id), 0) } else { place(&slide.id, id) };
        places.entry(place).or_default().push((at, element));
    }
    let holds = |part: &&PartInstance, id: &str| part.slide_id == slide.id && element_list(&slide.elements).iter().any(|group| {
        matches!(group, Element::Group { id: own, children, .. } if *own == part.element_id && element_list(children).iter().any(|child| child.bounds().0 == id))
    });
    places.into_iter().map(|(place, mut elements)| {
        // Somebody may have put one of them in front of the others. The IDs of the entries of a list do not tell their order, so these are read as they are drawn.
        elements.sort_by_key(|(at, element)| (*at, Some(element.bounds().0).filter(|id| entries::drawn(id).is_none())));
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

/// One of two slides: its place in the deck, its ID, its elements, and its cards in their order. `data` are its charts and tables that the report has made. The slide itself, the
/// one that its report makes, and its layout are for `successors`. A slide is `halved` if its right half has a text about what stands in the left one.
pub(crate) struct Side<'a> {
    pub(crate) index: usize, pub(crate) id: &'a str, pub(crate) elements: Vec<&'a Element>, ids: BTreeMap<&'a str, &'a Element>, cards: Vec<Card<'a>>, data: BTreeSet<&'a str>,
    drawing: Drawing<'a>, first: Option<Drawing<'a>>, layout: Layout, halved: bool,
}

impl<'a> Side<'a> {
    /// `parts` are the managed parts of the deck, and `made` is that deck as its report makes it. A slide has nothing there if the report has changed without it.
    pub(crate) fn of(index: usize, slide: &'a Slide, section: &Section, parts: &'a [PartInstance], made: Option<&'a CompiledReport>) -> Self {
        let made: Option<Drawing<'a>> = made.and_then(|made| Some((made.deck.slides.get(index).filter(|slide| !slide.elements.is_empty())?, &made.parts[..])));
        let mut earlier = made.map(|(slide, parts)| views(slide, section, parts)).unwrap_or_default();
        let elements = element_list(&slide.elements);
        let ids: BTreeMap<&str, &Element> = elements.iter().map(|element| (element.bounds().0, *element)).collect();
        let mut cards: Vec<Card<'a>> = views(slide, section, parts).into_iter().map(|(place, view)| {
            let shared = |first: &View<'a>| view.parts.iter().any(|part| first.part(part.element.bounds().0).is_some());
            // The elements of a diagram can have other IDs in another design, and those of a preset have them as soon as its definition is another one.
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
            let then = if let [first, now] = &views[..] { first.then(now, &slide.id) } else { BTreeMap::new() };
            Card { place, views, then, gone: false }
        }).collect();
        // Of several cards that say the same, the second one stays the second when the first is gone.
        cards.extend(earlier.into_iter().map(|(place, view)| Card { place, views: vec![view], then: BTreeMap::new(), gone: true }));
        cards.sort_by(|left, right| left.place.cmp(&right.place));
        let first = made.map(|(slide, _)| element_list(&slide.elements)).unwrap_or_default();
        let data = first.into_iter().filter(|element| matches!(element, Element::Chart { .. } | Element::Table { .. })).map(|element| element.bounds().0).filter(|id| ids.contains_key(id)).collect();
        let halved = match section.layout { Layout::Image => true, Layout::Metrics => section.metrics.len() == 1, _ => false };
        Self { index, id: &slide.id, ids, elements, cards, data, drawing: (slide, parts), first: made, layout: section.layout, halved }
    }

    pub(crate) fn element(&self, id: &str) -> Option<&'a Element> { self.ids.get(id).copied() }

    /// The first words beside an element on its card, by which somebody knows the card.
    pub(crate) fn beside(&self, id: &str) -> Option<&'a str> {
        let view = self.cards.iter().filter(|card| matches!(card.place, Place::Card(..))).find_map(|card| card.views.last().filter(|view| view.part(id).is_some()))?;
        view.parts.iter().filter(|part| part.element.bounds().0 != id).find_map(|part| match part.element { Element::Text { text, .. } | Element::Shape { text, .. } => Some(text.as_str()).filter(|text| !text.trim().is_empty()), _ => None })
    }

    /// Whether this chart or table is a copy, or one that somebody has put there, beside the one that the report has made.
    pub(crate) fn is_beside(&self, element: &Element) -> bool {
        !self.data.contains(element.bounds().0) && self.elements.iter().any(|other| discriminant(*other) == discriminant(element) && self.data.contains(other.bounds().0))
    }

    /// The elements on its cards as they were made, with whether somebody has taken them off the slide.
    pub(crate) fn made(&self) -> impl Iterator<Item = (bool, &'a Element)> + '_ { self.cards.iter().flat_map(|card| card.views[0].parts.iter().map(|part| (card.gone, part.element))) }
}

/// The lists of a report whose entries stand on a slide in their order, as cards, as the rows of a diagram or as its boxes; the boxes and the groups of a graph; the
/// labels of its arrows; the texts that stand by themselves; and the lanes whose names stand in a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum List { Cards, Boxes, Nodes, Groups, Labels, Texts, Lanes }

/// The elements that are about one thing: a card or a row with all that is on it, a box, or a text. `name` is what the author of a graph calls it, the word in the ID
/// of a text, or the box with the name of a lane. `line` is that of its name, which a value can stand above, and `bare` is this name without the number that a design has put
/// in front of it. `corrected` is what somebody has made of its words on the slide.
struct Unit<'a> { list: List, name: &'a str, number: Option<usize>, dated: bool, view: View<'a>, line: usize, bare: Option<String>, corrected: Option<String> }

/// What a unit is known by, if it tells anything.
type Says = for<'u, 'a> fn(&'u Unit<'a>) -> Option<&'u str>;

impl<'a> Unit<'a> {
    fn new(list: List, name: &'a str, number: Option<usize>, mut elements: Vec<(usize, &'a Element)>) -> Self {
        elements.sort_by_key(|(at, _)| *at);
        let mut view = View::default();
        for (at, element) in elements { view.add(at, element, number.filter(|_| ROLES[at] == "label")); }
        Self { list, name, number, dated: false, view, line: 0, bare: None, corrected: None }
    }

    /// A text of a diagram whose definition gives these `names` to its entries.
    fn entry(element: &'a Element, names: &BTreeSet<String>) -> Self {
        let mut unit = Self::new(List::Boxes, "", None, vec![(role(""), element)]);
        let first = match element { Element::Text { text, .. } | Element::Shape { text, .. } => text.split_whitespace().next().unwrap_or_default(), _ => "" };
        let said = unit.view.said.as_str();
        match said.split('\n').position(|line| names.contains(line)) {
            Some(line) => if head(said).contains(char::is_numeric) { unit.line = line; },
            None if first.strip_suffix(['.', ')']).unwrap_or(first).parse::<usize>().is_ok() => unit.bare = head(said).strip_prefix(first).filter(|name| names.contains(*name)).map(str::to_owned),
            None => {}
        }
        unit
    }

    /// What it says. The date in front of an event and the time of an item are none of its words, for one more in front of the others changes all of them.
    fn whole(&self) -> &str {
        let said = self.view.said.as_str();
        if self.dated { return said.split_once('\n').map_or("", |(_, rest)| rest); }
        self.view.parts.iter().find(|part| ROLES[part.at] == "caption").map_or(said, |time| said[..time.words.start].trim_end())
    }

    /// What it says on the slide by now.
    fn stands(&self) -> &str { self.corrected.as_deref().unwrap_or(self.whole()) }

    fn correct(&mut self, here: &BTreeMap<&str, &'a Element>) {
        let elements = self.view.parts.iter().map(|part| (part.at, here.get(part.element.bounds().0).copied().unwrap_or(part.element))).collect();
        let now = Unit { dated: self.dated, ..Unit::new(self.list, self.name, self.number, elements) };
        if now.whole() != self.whole() { self.corrected = Some(now.whole().to_owned()); }
    }

    /// The line with the name in these words of it.
    fn heading<'w>(&self, words: &'w str) -> &'w str { words.split('\n').nth(self.line).unwrap_or_else(|| head(words)) }

    /// What the author of a graph calls it.
    fn given(&self) -> Option<&'a str> { Some(self.name).filter(|_| matches!(self.list, List::Nodes | List::Groups)) }

    /// All that explains its name, if that is long enough to tell anything. Several cards can have the same date, the same value or the same person.
    fn explained(&self) -> Option<&str> { self.whole().split_once('\n').map(|(_, rest)| rest).filter(|rest| self.list < List::Labels && tells(rest) && wide(rest) >= 14) }

    /// The longest line below its name, if that is long enough for a sentence.
    fn sentence(&self) -> Option<&str> { self.whole().split('\n').skip(1).max_by_key(|line| wide(line)).filter(|line| self.list < List::Labels && tells(line) && wide(line) >= 16) }

    /// Its sentence, or else its value. Many things can have the same number of one digit.
    fn detailed(&self) -> Option<&str> {
        let value = self.view.parts.iter().find(|part| ROLES[part.at] == "value").map(|part| &self.view.said[part.words.clone()]);
        self.sentence().or(value.filter(|value| value.chars().filter(char::is_ascii_digit).count() > 1))
    }
}

/// The names that the definition of a diagram gives to its entries, without their spaces.
fn names(data: &PartData) -> BTreeSet<String> {
    let (mut data, mut names) = (json!(data), BTreeSet::new());
    without(&mut data, &mut |field, value| ["label", "heading", "name", "title"].contains(&field) && { names.extend(value.as_str().map(|name| name.split_whitespace().collect::<String>()).filter(|name| tells(&name.as_str()))); false });
    names
}

/// The place of a role in the order in which a card is read.
fn role(name: &str) -> usize { ROLES.iter().position(|role| *role == name).unwrap_or_default() }

/// The first line of a text, which is the name of a card.
pub(crate) fn head(text: &str) -> &str { text.split('\n').next().unwrap_or_default() }

/// Whether a text has letters. A number or a sign can stand for anything.
pub(crate) fn tells(text: &&str) -> bool { text.chars().any(char::is_alphabetic) }

/// How wide a text is. A letter of Japanese says about as much as two others.
pub(crate) fn wide(text: &str) -> usize { text.chars().map(|character| if character < '\u{2e80}' { 1 } else { 2 }).sum() }

/// The number that a text is, if it has nothing else, and whether it is written as #1.
fn numeral(element: &Element) -> Option<(bool, usize)> {
    let words = words(element);
    let digits = words.strip_prefix('#').unwrap_or(&words);
    digits.parse().ok().filter(|_| !digits.starts_with('+')).map(|number| (digits != words, number))
}

/// Whether these lines stand one after another in a text.
fn holds(text: &str, lines: &str) -> bool { format!("\n{text}\n").contains(&format!("\n{lines}\n")) }

/// Whether an element can become another one. A design draws the same card as a text or as a shape with words.
fn kindred(left: &Element, right: &Element) -> bool {
    let text = |element: &Element| matches!(element, Element::Text { .. } | Element::Shape { .. });
    discriminant(left) == discriminant(right) || text(left) && text(right)
}

/// What an element of a graph is by its name there: the list it is in, its role, and what the author calls the box, the group or the arrow. No such name has a dot in it, as
/// the one of an entry has.
fn in_graph(name: &str) -> Option<(List, usize, &str)> {
    let (kind, name) = name.split_once('-').filter(|_| !name.contains('.'))?;
    let (list, what) = match kind {
        "n" => (List::Nodes, ""), "ni" => (List::Nodes, "icon"), "nt" => (List::Nodes, "label"), "nd" => (List::Nodes, "detail"),
        "g" => (List::Groups, ""), "gi" => (List::Groups, "icon"), "gt" => (List::Groups, "label"), "gg" => (List::Groups, "surface"),
        "et" => (List::Labels, ""), "eb" => (List::Labels, "mark"),
        _ => return None,
    };
    Some((list, role(what), name))
}

/// The units in front of one and behind it in its list.
fn neighbors(units: &[Unit<'_>], at: usize) -> [Option<usize>; 2] {
    [at.checked_sub(1), Some(at + 1)].map(|other| other.filter(|other| units.get(*other).is_some_and(|unit| unit.list == units[at].list)))
}

/// An arrow with its label and its number, what the author of a graph calls it, and the two units that it joins.
struct Arrow<'a> { name: Option<&'a str>, ends: [usize; 2], elements: Vec<(usize, &'a Element)> }

/// Whether the names that the author of a graph has given tell which box or which arrow is meant: all that are `known` by something else have kept theirs. If they only
/// count the boxes, others have these names by now. Where nothing is known, there must be the same names as before.
fn kept<'n>(mut known: impl Iterator<Item = (&'n str, &'n str)>, [was, now]: [BTreeSet<&'n str>; 2]) -> bool {
    let mut any = false;
    known.all(|(own, next)| { any = true; own == next }) && (any || was == now)
}

/// What an element of a list is called in its part (`entries`), and whether its part has the name of one that a report makes.
type Called<'a> = (&'a str, bool, &'a Element);

/// A slide with the managed parts of its deck.
type Drawing<'a> = (&'a Slide, &'a [PartInstance]);

/// A slide taken apart for `successors`: the texts of its frame by what they are and the numbers that count something, its units in the order of their lists, its arrows,
/// its diagram if that shows neither a list nor a graph, and the rest. What is drawn for a list stands there as well, and in `entries` by its name.
struct Sheet<'a> {
    slide: &'a str, form: (Layout, Option<&'a str>), frame: BTreeMap<(&'a str, Option<usize>), Vec<&'a Element>>, units: Vec<Unit<'a>>, arrows: Vec<Arrow<'a>>, diagram: Diagram<'a>, others: Vec<&'a Element>, entries: Vec<Called<'a>>,
}

impl<'a> Sheet<'a> {
    /// `belongs` tells which elements are part of it, and `open` which of them nobody knows yet. A diagram is taken as a whole, for what is known in it tells about the rest.
    fn of(side: &Side<'a>, (slide, parts): Drawing<'a>, belongs: &dyn Fn(&str) -> bool, open: &dyn Fn(&str) -> bool) -> Self {
        let all = element_list(&slide.elements);
        let mut specs: BTreeMap<&str, &'a PartSpec> = BTreeMap::new();
        // A diagram that somebody has put into a group is not managed any more, but its report still says what it is.
        let reported = side.first.into_iter().flat_map(|(first, parts)| parts.iter().filter(|part| part.slide_id == first.id));
        for part in parts.iter().filter(|part| part.slide_id == slide.id).chain(reported) {
            let inside = all.iter().find_map(|element| match element { Element::Group { id, children, .. } if *id == part.element_id => Some(element_list(children)), _ => None });
            for child in inside.into_iter().flatten() { specs.entry(child.bounds().0).or_insert(&part.spec); }
        }
        let entitled = entitled(slide, side.layout);
        let (mut frame, mut units, mut drawn, mut others) = (BTreeMap::<_, Vec<&'a Element>>::new(), Vec::new(), Vec::new(), Vec::new());
        let mut cards: BTreeMap<(Vec<usize>, &str), Vec<(usize, &'a Element)>> = BTreeMap::new();
        let mut graph: Vec<((List, &str), Vec<(usize, &'a Element)>)> = Vec::new();
        let (mut joined, mut steps, mut notes) = (Vec::new(), Vec::new(), Vec::new());
        for element in all.into_iter().filter(|element| belongs(element.bounds().0)) {
            let (id, spoken) = (element.bounds().0, !words(element).is_empty());
            let (own, name) = (designed_name(side.id, id).unwrap_or(id), in_diagram(side.id, id).map(|(_, name)| name));
            let whole = name.is_some_and(|name| in_graph(name).is_none()) && !matches!(element, Element::Connector { start: Some(_), end: Some(_), .. });
            if !whole && !open(id) { continue; }
            if let Element::Connector { start: Some(start), end: Some(end), .. } = element {
                joined.push(([start.element_id.as_str(), end.element_id.as_str()], name.and_then(|name| name.split_once('-')).map(|(_, name)| name), element));
                continue;
            }
            if let Some((list, at, name)) = name.and_then(in_graph) {
                if list == List::Labels { notes.push((at, name, element)); continue; }
                match graph.iter_mut().find(|(unit, _)| *unit == (list, name)) { Some((_, elements)) => elements.push((at, element)), None => graph.push(((list, name), vec![(at, element)])) }
                continue;
            }
            if name.is_some() { drawn.push(element); continue; }
            // The fixed layout counts from 0.
            let number = own.split('-').find_map(|step| step.parse::<usize>().ok()).map(|number| number + usize::from(own == id));
            let mut text = |name| units.push(Unit::new(List::Texts, name, None, vec![(role(""), element)]));
            match place(side.id, id) {
                _ if matches!(element, Element::Group { .. } | Element::Table { .. } | Element::Chart { .. }) => others.push(element),
                _ if leads(side.layout, own) => steps.extend(number.map(|number| (number, element))),
                (Place::Frame(word, _), _) => { frame.entry((word, number)).or_default().push(element); }
                _ if Some(id) == entitled => { frame.entry(("title", None)).or_default().push(element); }
                (Place::Card("quote", _), _) => text(own),
                (Place::Card(..), at) if ROLES[at] == "caption" => text("caption"),
                (Place::Card(..), at) if matches!(element, Element::Picture { .. }) && ROLES[at] != "icon" => others.push(element),
                (Place::Card("", numbers), _) if side.halved && numbers == [1] => text(own),
                (Place::Card(kind, numbers), at) => cards.entry((numbers, kind)).or_default().push((at, element)),
                _ if spoken => text(own),
                _ => others.push(element),
            }
        }
        // What a diagram that shows a list draws for an entry has the ID of that in its name.
        let (mut listed, mut drawn): (Vec<&'a Element>, Vec<&'a Element>) = drawn.into_iter().partition(|element: &&'a Element| entries::drawn(element.bounds().0).is_some());
        let spec = drawn.iter().chain(&listed).find_map(|element| specs.get(element.bounds().0).copied());
        let names = spec.map(|spec| names(&spec.data)).unwrap_or_default();
        let diagram = Diagram { drawn: drawn.clone(), data: spec.map(|spec| &spec.data), ..Diagram::default() };
        for elements in [&mut listed, &mut drawn] { elements.retain(|element| open(element.bounds().0)); }
        // What counts the entries of a diagram is 1, 2, 3 and so on. These numbers stay where they are when the entries change their places.
        let counted = [false, true].map(|signed| {
            let numbers: BTreeSet<usize> = drawn.iter().filter_map(|element| numeral(element)).filter(|(own, _)| *own == signed).map(|(_, number)| number).collect();
            numbers.len() > 1 && numbers.iter().copied().eq(1..=numbers.len())
        });
        let (counts, drawn): (Vec<&'a Element>, Vec<&'a Element>) = drawn.into_iter().partition(|element| {
            numeral(element).is_some_and(|(signed, _)| counted[usize::from(signed)])
        });
        for element in counts { frame.entry(("number", numeral(element).map(|(_, number)| number))).or_default().push(element); }
        for element in drawn {
            if matches!(element, Element::Table { .. } | Element::Chart { .. }) { others.push(element); }
            else if !words(element).is_empty() { units.push(Unit::entry(element, &names)); }
        }
        let mut rows: Vec<([&str; 2], bool, Vec<(usize, &'a Element)>)> = Vec::new();
        let (mut called, mut between) = (Vec::new(), Vec::new());
        for element in listed {
            let id = element.bounds().0;
            let Some((root, own)) = entries::drawn(id) else { continue };
            called.push((own, designed_name(side.id, root).is_some(), element));
            if let Some((from, to)) = own.split_once(".to.") { between.push(([from, to].map(|entry| format!("{root}.{entry}.text")), element)); continue; }
            let at = match entries::role(own) {
                Some("disc") if numeral(element).is_some() => { frame.entry(("number", numeral(element).map(|(_, number)| number))).or_default().push(element); continue; }
                Some("text") => role(""), Some("pill") => role("caption"), Some("icon") => role("icon"), Some("disc") => role("icon-disc"), Some("box") => role("surface"), Some("rule") => role("separator"), Some(_) => role("mark"),
                // The title and the message of a list are about none of its entries.
                None => { if words(element).is_empty() { others.push(element); } else { units.push(Unit::new(List::Texts, own, None, vec![(role(""), element)])); } continue; }
            };
            let row = [root, entries::key(own)];
            match rows.iter_mut().find(|(other, ..)| *other == row) {
                Some((.., elements)) => elements.push((at, element)),
                None => rows.push((row, specs.get(id).is_some_and(|spec| matches!(spec.data, PartData::Milestones { .. })), vec![(at, element)])),
            }
        }
        let numbered = |kind: &str, numbers: &[usize]| numbers.first().copied().filter(|_| kind == "label" && side.layout == Layout::Process);
        for ((numbers, kind), elements) in cards {
            // A line between two cards has a number too.
            if elements.iter().all(|(_, element)| words(element).is_empty()) { others.extend(elements.into_iter().map(|(_, element)| element)); }
            else { units.push(Unit::new(List::Cards, "", numbered(kind, &numbers), elements)); }
        }
        units.extend(rows.into_iter().map(|(_, dated, elements)| Unit { dated, ..Unit::new(List::Cards, "", None, elements) }));
        // The lanes of a swimlane are only counted, and the box `lane-label-0` has the name of the lane `lane-0`.
        let lane = |name: &str| {
            let number = name.strip_prefix("lane-")?;
            graph.iter().map(|((list, name), _)| (*list, *name)).find(|(list, name)| *list == List::Nodes && name.strip_prefix("lane-label-") == Some(number)).map(|(_, name)| name)
        };
        let lanes: Vec<Option<&'a str>> = graph.iter().map(|((list, name), elements)| lane(name).filter(|_| *list == List::Groups && elements.iter().all(|(_, element)| words(element).is_empty()))).collect();
        units.extend(graph.into_iter().zip(lanes).map(|(((list, name), elements), lane)| Unit::new(lane.map_or(list, |_| List::Lanes), lane.unwrap_or(name), None, elements)));
        units.extend(notes.iter().filter(|(at, ..)| ROLES[*at].is_empty()).map(|(at, _, element)| Unit::new(List::Labels, "", None, vec![(*at, *element)])));
        units.sort_by_key(|unit| unit.list);
        let home: BTreeMap<&str, usize> = units.iter().enumerate().flat_map(|(at, unit)| unit.view.parts.iter().map(move |part| (part.element.bounds().0, at))).collect();
        let mut arrows: Vec<Arrow<'a>> = joined.into_iter().filter_map(|([from, to], name, element)| {
            let notes = notes.iter().filter(|(_, other, _)| name == Some(*other)).map(|(at, _, element)| (*at, *element));
            Some(Arrow { name, ends: [*home.get(from)?, *home.get(to)?], elements: std::iter::once((ROLES.len(), element)).chain(notes).collect() })
        }).collect();
        let count = units.iter().filter(|unit| unit.list == List::Cards).count();
        arrows.extend(steps.into_iter().filter(|(number, _)| (1..count).contains(number)).map(|(number, element)| Arrow { name: None, ends: [number - 1, number], elements: vec![(ROLES.len(), element)] }));
        arrows.extend(between.into_iter().filter_map(|([from, to], element)| Some(Arrow { name: None, ends: [*home.get(from.as_str())?, *home.get(to.as_str())?], elements: vec![(ROLES.len(), element)] })));
        Self { slide: side.id, form: (side.layout, spec.map(|spec| spec.preset.as_str())), frame, units, arrows, diagram, others, entries: called }
    }
}

/// Where something may stand only once if it is to tell which unit is meant: on the slide, in the list of the unit, or among those of its list that are not known yet.
#[derive(Clone, Copy, PartialEq)]
enum Among { Slide, List, Rest }

/// The pairs that have nothing in common with another one.
fn alone(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    pairs.iter().filter(|pair| pairs.iter().filter(|other| other.0 == pair.0 || other.1 == pair.1).count() == 1).copied().collect()
}

/// Which unit of another slide each one of a slide is, and the other way round. Where both have the same diagram, what is `drawn` in it was followed as a whole.
struct Pairs<'s, 'a> { was: &'s [Unit<'a>], now: &'s [Unit<'a>], next: Vec<Option<usize>>, back: Vec<Option<usize>>, drawn: bool }

impl<'s, 'a> Pairs<'s, 'a> {
    /// The units that say the same or have the same name, or that stand between the same ones if they say something else. `sure` asks for the words alone. Where nothing
    /// tells which one it is, a unit has none. `known` has the successors that are known by now: those of the entries that have kept their names and, if both have the same
    /// diagram (`drawn`), those of what it consists of.
    fn of(was: &'s Sheet<'a>, now: &'s Sheet<'a>, sure: bool, known: &BTreeMap<&'a str, &'a str>, drawn: bool) -> Self {
        let mut pairs = Self { was: &was.units, now: &now.units, next: vec![None; was.units.len()], back: vec![None; now.units.len()], drawn };
        let home = |units: &[Unit<'a>]| units.iter().enumerate().flat_map(|(at, unit)| unit.view.parts.iter().map(move |part| (part.element.bounds().0, at))).collect::<BTreeMap<&'a str, usize>>();
        let others = home(pairs.now);
        for (id, own) in home(pairs.was) { if let Some(other) = known.get(id).and_then(|next| others.get(next)) { pairs.link(own, *other); } }
        let said: Says = |unit| Some(unit.view.said.as_str()).filter(|words| unit.corrected.is_none() && tells(words));
        let whole: Says = |unit| Some(unit.whole()).filter(tells);
        let named: Says = |unit| Some(unit.heading(unit.whole())).filter(|words| unit.list < List::Labels && tells(words));
        let stands: Says = |unit| Some(unit.stands()).filter(tells);
        let known: Says = |unit| Some(unit.heading(unit.stands())).filter(|words| unit.list < List::Labels && tells(words));
        let bare: Says = |unit| unit.bare.as_deref();
        let any: Says = |unit| (unit.list != List::Labels && !unit.whole().is_empty()).then_some(unit.whole());
        // What somebody has written on the slide comes first, for this is what a comment is about.
        for among in [Among::List, Among::Slide] {
            for says in [[said, said], [stands, whole], [whole, whole]] { pairs.once(among, says); }
            for says in [[known, named], [named, named]] { let found = pairs.found(among, says).into_iter().filter(|(own, other)| !pairs.passed_on(*own, *other)).collect(); pairs.join(found); }
        }
        // A diagram may have an entry twice, with its number in a list and without one in a circle.
        for says in [[bare, bare], [bare, named], [named, bare]] { pairs.once(Among::Slide, says); }
        if sure { pairs.once(Among::List, [any; 2]); pairs.lanes(); return pairs; }
        // A box can have a year for its name. That tells more than what its author calls it, which may only count.
        pairs.once(Among::List, [|unit| Some(unit.whole()).filter(|words| unit.list == List::Nodes && !words.is_empty()); 2]);
        if kept(pairs.given(), [was, now].map(|sheet| sheet.units.iter().filter_map(Unit::given).collect())) { pairs.once(Among::List, [|unit| unit.given(); 2]); }
        let explained: Says = |unit| unit.explained();
        let detailed: Says = |unit| unit.detailed();
        for says in [explained, detailed] { pairs.once(Among::Rest, [says; 2]); }
        // What several units say tells only which one of those at the same place it is. Words without letters count anywhere else only where the place tells nothing.
        while pairs.beside(3, |unit| Some(&unit.view.said)) || pairs.beside(3, |unit| Some(unit.whole())) || pairs.beside(3, |unit| Some(head(unit.whole()))) || pairs.beside(1, explained) || pairs.beside(1, detailed)
            || pairs.between(false) || pairs.once(Among::List, [any; 2]) || was.form == now.form && pairs.between(true) {}
        let left = |list: List, units: &'s [Unit<'a>], paired: &[Option<usize>]| {
            let mut left: BTreeMap<&'s str, Vec<usize>> = BTreeMap::new();
            for at in (0..units.len()).filter(|at| units[*at].list == list && paired[*at].is_none()) { left.entry(units[at].whole()).or_default().push(at); }
            left
        };
        // Nobody can tell apart cards that say the same.
        for list in [List::Cards, List::Nodes] {
            let others = left(list, pairs.now, &pairs.back);
            for (words, own) in left(list, pairs.was, &pairs.next) { for (own, other) in own.into_iter().zip(others.get(words).into_iter().flatten()) { pairs.link(own, *other); } }
        }
        // A design may set all points of a list as one text, and a text can get one more sentence.
        for (at, own) in was.units.iter().enumerate().filter(|(_, own)| own.list != List::Labels && tells(&own.whole())) {
            if pairs.follows(own) { continue; }
            let same = |other: &Unit<'_>| other.list == List::Texts && [own.name, other.name].iter().all(|name| *name != "caption") && (holds(other.whole(), own.whole()) || own.list == List::Texts && holds(own.whole(), other.whole()));
            let mut others = (0..now.units.len()).filter(|other| same(&now.units[*other]));
            if let (Some(other), None) = (others.next(), others.next()) { pairs.link(at, other); }
        }
        pairs.once(Among::List, [|unit| (unit.list == List::Texts).then_some(unit.name); 2]);
        let only = |units: &[Unit<'_>]| { let mut texts = (0..units.len()).filter(|at| units[*at].list == List::Texts && units[*at].name != "caption"); texts.next().filter(|_| texts.next().is_none()) };
        if let Some((own, other)) = only(&was.units).zip(only(&now.units)).filter(|_| was.form.0 == now.form.0) { pairs.link(own, other); }
        pairs.lanes();
        pairs
    }

    /// Pairs the lanes whose names stand in the same box.
    fn lanes(&mut self) {
        let named = |units: &[Unit<'a>], list: List, name: &str| units.iter().position(|unit| unit.list == list && unit.name == name);
        for own in (0..self.was.len()).filter(|own| self.was[*own].list == List::Lanes) {
            let label = named(self.was, List::Nodes, self.was[own].name).and_then(|label| self.next[label]);
            if let Some(other) = label.and_then(|label| named(self.now, List::Lanes, self.now[label].name)) { self.link(own, other); }
        }
    }

    /// What the author of a graph calls the boxes and the groups that are known, before and now.
    fn given(&self) -> impl Iterator<Item = (&'a str, &'a str)> + '_ { self.was.iter().zip(&self.next).filter_map(|(own, next)| Some((own.given()?, self.now[(*next)?].given()?))) }

    fn link(&mut self, own: usize, other: usize) -> bool {
        let free = self.next[own].is_none() && self.back[other].is_none();
        if free { (self.next[own], self.back[other]) = (Some(other), Some(own)); }
        free
    }

    fn join(&mut self, found: Vec<(usize, usize)>) -> bool { found.into_iter().fold(false, |any, (own, other)| self.link(own, other) || any) }

    fn once(&mut self, among: Among, says: [Says; 2]) -> bool { let found = self.found(among, says); self.join(found) }

    /// Whether a unit was followed with its diagram, so that nothing else tells more about it.
    fn follows(&self, unit: &Unit<'_>) -> bool { self.drawn && unit.list == List::Boxes }

    /// Whether the entry `other` has got the name of `own` from it: the sentence below the name of one of them is with another entry, which stands where it stood, and the
    /// name stands somewhere else.
    fn passed_on(&self, own: usize, other: usize) -> bool {
        let place = |units: &[Unit<'a>], at: usize| { let same = |unit: &&Unit<'a>| unit.list == units[at].list; [units[..at].iter().filter(same).count(), units[at..].iter().filter(same).count()] };
        let stays = |own: usize, other: usize| place(self.was, own).into_iter().zip(place(self.now, other)).any(|(own, other)| own == other);
        let with = |units: &[Unit<'a>], unit: &Unit<'a>| {
            let mut all = (0..units.len()).filter(|at| units[*at].list == unit.list && units[*at].sentence().is_some_and(|words| Some(words) == unit.sentence()));
            all.next().filter(|_| all.next().is_none())
        };
        let elsewhere = |unit: &Unit<'a>| with(self.was, unit).zip(with(self.now, unit)).is_some_and(|(before, after)| (before == own) != (after == other) && stays(before, after));
        self.was[own].list == self.now[other].list && !stays(own, other) && (elsewhere(&self.was[own]) || elsewhere(&self.now[other]))
    }

    /// The units that say something which no other one `among` these says.
    fn found(&self, among: Among, [left, right]: [Says; 2]) -> Vec<(usize, usize)> {
        let found = |units: &'s [Unit<'a>], paired: &[Option<usize>], says: Says| {
            let mut found: BTreeMap<(Option<List>, &'s str), Vec<usize>> = BTreeMap::new();
            let counts = |at: usize| match among { Among::Slide => units[at].list != List::Labels, Among::List => true, Among::Rest => paired[at].is_none() };
            for at in (0..units.len()).filter(|at| counts(*at) && !self.follows(&units[*at])) {
                if let Some(words) = says(&units[at]) { found.entry((Some(units[at].list).filter(|_| among != Among::Slide), words)).or_default().push(at); }
            }
            found
        };
        let now = found(self.now, &self.back, right);
        found(self.was, &self.next, left).into_iter().filter_map(|(key, own)| match (&own[..], now.get(&key).map(Vec::as_slice)) { ([own], Some([other])) => Some((*own, *other)), _ => None }).collect()
    }

    /// Which arrow each one is by now: the one between the same two boxes. Of several between them it is the one with the same words, or else the one with the same name. If
    /// neither tells it, those without words go by their order, and one with other words is the one at the same place if there are as many as before. `sure` asks for the same
    /// boxes. Otherwise an arrow can also be the one with the same name between others.
    fn arrows<'r>(&self, [was, now]: [&'r [Arrow<'a>]; 2], sure: bool) -> Vec<(&'r Arrow<'a>, &'r Arrow<'a>)> {
        fn take([own, others]: &mut [Vec<usize>; 2], found: &mut Vec<(usize, usize)>, same: impl Fn(usize, usize) -> bool) {
            own.retain(|at| others.iter().position(|other| same(*at, *other)).map(|place| found.push((*at, others.remove(place)))).is_none());
        }
        let mut between: BTreeMap<[usize; 2], [Vec<usize>; 2]> = BTreeMap::new();
        for (at, own) in was.iter().enumerate() { if let Some((from, to)) = self.next[own.ends[0]].zip(self.next[own.ends[1]]) { between.entry([from, to]).or_default()[0].push(at); } }
        for (at, next) in now.iter().enumerate() { if let Some([_, others]) = between.get_mut(&next.ends) { others.push(at); } }
        let [before, after] = [was, now].map(|arrows| arrows.iter().map(|arrow| arrow.elements.iter().filter(|(at, _)| *at == role("")).map(|(_, label)| words(label)).collect::<String>()).collect::<Vec<_>>());
        let called = |own: usize, other: usize| was[own].name.is_some() && was[own].name == now[other].name;
        let says = |own: usize, other: usize| !before[own].is_empty() && before[own] == after[other];
        let mut found = Vec::new();
        let places = |count: Option<usize>| between.values().filter(|[own, others]| own.len() == others.len() && count.is_none_or(|count| own.len() == count)).flat_map(|[own, others]| own.iter().copied().zip(others.iter().copied())).collect::<Vec<_>>();
        let (mut known, places) = (places(Some(1)), places(None));
        for arrows in between.values_mut() {
            take(arrows, &mut found, |own, other| says(own, other) && called(own, other));
            take(arrows, &mut found, says);
        }
        known.extend(&found);
        let named = kept(self.given().chain(known.into_iter().filter_map(|(own, other)| was[own].name.zip(now[other].name))), [was, now].map(|arrows| arrows.iter().filter_map(|arrow| arrow.name).collect()));
        for arrows in between.values_mut() {
            if named { take(arrows, &mut found, called); }
            take(arrows, &mut found, |own, other| before[own].is_empty() && after[other].is_empty());
            take(arrows, &mut found, |own, other| places.contains(&(own, other)));
        }
        if named && !sure {
            let free = |place: fn(&(usize, usize)) -> usize, count: usize| (0..count).filter(|at| found.iter().all(|pair| place(pair) != *at)).collect::<Vec<_>>();
            let mut left = [free(|pair| pair.0, was.len()), free(|pair| pair.1, now.len())];
            take(&mut left, &mut found, called);
        }
        found.into_iter().map(|(own, other)| (&was[own], &now[other])).collect()
    }

    /// How sure it is that two places in a list are the same one, by what stands in front of them and behind them: 0 between the same two units or between the end of the
    /// list and the same unit, 1 beside the same one, 2 where the lists have nothing else, and 3 at the same end.
    fn near(&self, own: [Option<usize>; 2], other: [Option<usize>; 2]) -> Option<u8> {
        let same = |side: usize| match (own[side], other[side]) { (None, None) => Some(false), (Some(own), Some(other)) if self.next[own] == Some(other) => Some(true), _ => None };
        match (same(0), same(1)) { (Some(false), Some(false)) => Some(2), (Some(_), Some(_)) => Some(0), (Some(true), _) | (_, Some(true)) => Some(1), (None, None) => None, _ => Some(3) }
    }

    /// Pairs two units that have something in common and stand as `near` as that, the surest first. Such words may stand on the slide more than once, as the values in the
    /// rows of a table do. Where several could be meant, none is.
    fn beside(&mut self, least: u8, says: Says) -> bool {
        let mut near: BTreeMap<u8, Vec<(usize, usize)>> = BTreeMap::new();
        for (own, unit) in self.was.iter().enumerate().filter(|(own, unit)| self.next[*own].is_none() && unit.list < List::Labels && !self.follows(unit)) {
            let around = neighbors(self.was, own);
            let end = |last: bool| { let mut all = (0..self.now.len()).filter(|other| self.now[*other].list == unit.list); if last { all.next_back() } else { all.next() } };
            let others = [0, 1].map(|side| match around[side] { None => end(side == 1), Some(other) => neighbors(self.now, self.next[other]?)[1 - side] });
            for other in others.into_iter().flatten().collect::<BTreeSet<_>>() {
                if self.back[other].is_some() || self.now[other].list != unit.list || says(unit).is_none() || says(unit) != says(&self.now[other]) { continue; }
                if let Some(sure) = self.near(around, neighbors(self.now, other)).filter(|sure| *sure <= least) { near.entry(sure).or_default().push((own, other)); }
            }
        }
        near.values().any(|pairs| self.join(alone(pairs)))
    }

    /// Pairs what stands between the same two units as before, whatever it says, if there is as much of it: somebody may have asked for just these words. Where some of them
    /// have moved, only the words tell which is which, and only if there are no others. If the slides have the same form (`alike`), it pairs the lists that have nothing in
    /// common, too. The boxes of another diagram stand in another order.
    fn between(&mut self, alike: bool) -> bool {
        let open = |units: &[Unit<'a>], paired: &[Option<usize>]| {
            let mut found: Vec<Range<usize>> = Vec::new();
            for at in (0..units.len()).filter(|at| paired[*at].is_none() && units[*at].list < List::Labels) {
                match found.last_mut() { Some(run) if run.end == at && units[run.start].list == units[at].list => run.end = at + 1, _ => found.push(at..at + 1) }
            }
            found.into_iter().map(|run| ([neighbors(units, run.start)[0], neighbors(units, run.end - 1)[1]], run)).collect::<Vec<_>>()
        };
        let (was, now, mut found) = (open(self.was, &self.next), open(self.now, &self.back), Vec::new());
        for (around, own) in &was {
            for (others, other) in now.iter().filter(|(_, other)| self.now[other.start].list == self.was[own.start].list) {
                let next = around.map(|unit| self.next[unit?]);
                let turned = own.len() == 1 && other.len() == 1 && next[0].is_some() && next[1].is_some() && [next[1], next[0]] == *others;
                let fits = match self.was[own.start].list { List::Boxes => false, List::Nodes | List::Groups => next != [None; 2], _ => true };
                if !fits || !turned && match self.near(*around, *others) { Some(0) => false, Some(2) => !alike, _ => true } { continue; }
                let [before, after] = [&self.was[own.clone()], &self.now[other.clone()]].map(|units| units.iter().map(Unit::whole).collect::<Vec<_>>());
                let moved = before.iter().zip(&after).any(|(own, other)| own != other && after.contains(own));
                if own.len() == other.len() && !moved { found.extend(own.clone().zip(other.clone())); }
                else if before.iter().all(|words| after.contains(words)) || after.iter().all(|words| before.contains(words)) {
                    let same: Vec<_> = own.clone().flat_map(|own| other.clone().map(move |other| (own, other))).filter(|(own, other)| self.was[*own].whole() == self.now[*other].whole()).collect();
                    found.extend(alone(&same));
                }
            }
        }
        self.join(found)
    }
}

/// The successors that are known, each of which belongs to one element. `steady` has the arrows among them that still join the two that they have joined before, by name.
/// `loose` has the entries of lists that somebody has added on the slide: the report has them under other IDs, if at all.
#[derive(Default)]
struct Found<'a> { next: BTreeMap<&'a str, &'a str>, taken: BTreeSet<&'a str>, steady: BTreeSet<&'a str>, loose: BTreeSet<&'a str> }

/// The entry of a list that an element is drawn for, or the two that a line leads from and to.
fn entry(id: &str) -> Option<&str> { entries::drawn(id).map(|(_, own)| entries::key(own)).filter(|key| !key.is_empty()) }

impl<'a> Found<'a> {
    /// An entry never becomes another one, whatever that says.
    fn link(&mut self, own: &'a Element, next: &'a Element) {
        let (own, next) = (own.bounds().0, next.bounds().0);
        if entry(own).zip(entry(next)).is_some_and(|(own, next)| own != next && !self.loose.contains(own)) { return; }
        if !self.next.contains_key(own) && self.taken.insert(next) { self.next.insert(own, next); }
    }

    /// Which element of its next unit each one of a unit is: the one that says the same, the one with the same role, or else the one that holds its words or a part of them.
    /// The first text of a unit can be any text of the next one but a time. What has no words, such as an icon, needs the same role, whatever it shows. An empty box can have
    /// got words.
    fn inside(&mut self, own: &View<'a>, next: &View<'a>) {
        // A design may set the name of a card by itself.
        let headed = |view: &View<'a>| view.parts.iter().any(|part| ROLES[part.at] == "head");
        let what = |view: &View<'a>, part: &Part<'a>| match ROLES[part.at] { "head" => "label", "" if headed(view) => "detail", role => role };
        let says = |view: &View<'a>, part: &Part<'a>| view.said[part.words.clone()].to_owned();
        let first = own.parts.iter().position(|part| !part.words.is_empty());
        for rule in 0..7 {
            for (at, left) in own.parts.iter().enumerate() {
                let spoken = !left.words.is_empty();
                let fits = |right: &&Part<'a>| {
                    let alike = if rule == 6 { !spoken && !right.words.is_empty() } else if spoken { !right.words.is_empty() && kindred(left.element, right.element) } else { right.words.is_empty() && discriminant(left.element) == discriminant(right.element) };
                    alike && !self.taken.contains(right.element.bounds().0) && match rule {
                        0 => left.at == right.at && says(own, left) == says(next, right),
                        1 => spoken && says(own, left) == says(next, right),
                        2 | 6 => left.at == right.at,
                        3 => what(own, left) == what(next, right),
                        4 => spoken && { let (left, right) = (says(own, left), says(next, right)); holds(&right, &left) || holds(&left, &right) },
                        _ => first == Some(at) && ROLES[right.at] != "caption",
                    }
                };
                if let Some(right) = next.parts.iter().find(fits) { self.link(left.element, right.element); }
            }
        }
    }

    /// Finds which element of the slide `now` each one of the slide `was` is. `renamed` gives the name that an ID has on the next slide. `sure` asks for the words alone, and for what
    /// each slide has once.
    fn follow(&mut self, was: &Sheet<'a>, now: &Sheet<'a>, renamed: &dyn Fn(&str) -> String, sure: bool) {
        // An entry of a list is called the same as long as it is there. Its part can have another name by now, but a copy of the part is none that a report has made.
        for (own, reported, element) in &was.entries {
            let (place, alike) = (renamed(element.bounds().0), |(other, _, next): &&Called<'a>| other == own && kindred(element, next));
            let next = now.entries.iter().filter(alike).find(|(.., next)| next.bounds().0 == place).or_else(|| now.entries.iter().filter(alike).find(|(_, other, _)| *reported && *other));
            if let Some((.., next)) = next { self.link(element, next); }
        }
        let same = was.form.1 == now.form.1 && ![was, now].iter().any(|sheet| sheet.diagram.drawn.is_empty());
        // A diagram that is followed as a whole knows itself where its numbers belong.
        let whole = |element: &Element| same && in_diagram(was.slide, element.bounds().0).is_some();
        for (place, own) in &was.frame { for (own, next) in own.iter().zip(now.frame.get(place).into_iter().flatten()).filter(|(own, _)| !whole(own)) { self.link(own, next); } }
        if same { for (own, next) in was.diagram.follow(&now.diagram, &self.next, &self.taken, sure) { self.link(own, next); } }
        let pairs = Pairs::of(was, now, sure, &self.next, same);
        for (own, next) in was.units.iter().zip(&pairs.next).filter_map(|(own, next)| Some((own, &now.units[(*next)?]))) { self.inside(&own.view, &next.view); }
        // The only table, chart, picture or diagram of a slide is the same one whatever it shows, and so is the table or the chart in the diagram. Anything else without words
        // is known by its name.
        let drawn = |sheet: &Sheet<'a>, element: &Element| in_diagram(sheet.slide, element.bounds().0).is_some() || matches!(element, Element::Group { children, .. } if element_list(children).iter().any(|child| in_diagram(sheet.slide, child.bounds().0).is_some()));
        for own in was.others.iter().filter(|own| !sure || !drawn(was, own)) {
            let within = drawn(was, own);
            let alike = |sheet: &Sheet<'a>, other: &Element| discriminant(other) == discriminant(*own) && drawn(sheet, other) == within;
            let only = |sheet: &Sheet<'a>| { let mut all = sheet.others.iter().copied().filter(|other| alike(sheet, other)); all.next().filter(|_| all.next().is_none()) };
            let shows = within || matches!(own, Element::Table { .. } | Element::Chart { .. } | Element::Picture { .. });
            let name = renamed(own.bounds().0);
            let next = only(was).and(only(now)).filter(|_| shows).or_else(|| now.others.iter().copied().filter(|other| alike(now, other)).find(|other| other.bounds().0 == name));
            if let Some(next) = next { self.link(own, next); }
        }
        // The cover of a design has the period in a line with more.
        let meta = now.units.iter().find(|unit| !sure && unit.list == List::Texts && unit.name == "meta");
        if let Some((own, next)) = was.frame.get(&("period", None)).zip(meta) { self.link(own[0], next.view.parts[0].element); }
        for (own, next) in pairs.arrows([&was.arrows, &now.arrows], sure) {
            let called = |(own, next): (&usize, &usize)| { let (own, next) = (&was.units[*own], head(now.units[*next].whole())); [own.whole(), own.stands()].iter().any(|name| head(name) == next) };
            let steady = own.ends.iter().zip(&next.ends).all(called);
            for (role, element) in &own.elements {
                // What leads from one step to the next is a thin bar in one design and an arrow in another.
                let Some((_, next)) = next.elements.iter().find(|(other, next)| other == role && (*role == ROLES.len() || kindred(element, next))) else { continue; };
                self.link(element, next);
                if steady && self.next.get(element.bounds().0) == Some(&next.bounds().0) { self.steady.insert(next.bounds().0); }
            }
        }
    }
}

/// A slide of a report and the one that it is after a change of the report. Each old card has the one that says now what its first view does, and one for the
/// second view if it has that: somebody may have changed the slide first and then the report in the same way. `first` has the new cards that an old one on the
/// slide has by its first view, and `followed` the successors and the steady ones of the new arrows as soon as something needs them.
pub(crate) struct Matched<'a> {
    pub(crate) was: Side<'a>, pub(crate) now: Side<'a>, pairs: Vec<Vec<(usize, usize)>>, first: BTreeSet<usize>, places: BTreeMap<&'a str, usize>, followed: OnceCell<(BTreeMap<String, String>, BTreeSet<&'a str>)>,
}

impl<'a> Matched<'a> {
    pub(crate) fn of(was: Side<'a>, now: Side<'a>) -> Self {
        let mut said: BTreeMap<(Option<&str>, &str), Vec<usize>> = BTreeMap::new();
        for (right, card) in now.cards.iter().enumerate().filter(|(_, card)| !card.views[0].said.is_empty()) { said.entry(card.known(0)).or_default().push(right); }
        let find = |last: bool| {
            let mut pairs = Vec::new();
            for (left, card) in was.cards.iter().enumerate() {
                let view = if last { card.views.len() - 1 } else { 0 };
                // Of two texts with the same words the one that has kept its name is the same one.
                let name = card.name().map(|name| renumbered(name, was.id, now.id));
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
        Self { was, now, pairs, first, places, followed: OnceCell::new() }
    }

    /// Whether a card has this partner only by the words that somebody has exchanged with those of another card, whose partner it is.
    fn exchanged(&self, (view, next): (usize, usize)) -> bool { view > 0 && self.first.contains(&next) }

    /// Whether an element has words, or had some when its slide was made.
    pub(crate) fn speaks(&self, id: &str) -> bool {
        self.places.get(id).map(|card| &self.was.cards[*card]).is_some_and(|card| (0..card.views.len()).any(|view| card.at(view, id, None).is_some()))
    }

    /// What an element of an entry of a list is on the changed slide, by its name and whatever it says there: nothing (`Some(None)`) where the changed list does not have
    /// it any more. The name tells nothing (`None`) where the report did not make the entry, or where the changed slide has no list.
    fn entry(&self, id: &str) -> Option<Option<&'a Element>> {
        let own = entries::drawn(id).map(|(_, own)| own).filter(|_| entry(id).is_some())?;
        let (element, place) = (self.was.element(id)?, renumbered(id, self.was.id, self.now.id));
        if let Some(next) = self.now.element(&place).filter(|next| kindred(element, next)) { return Some(Some(next)); }
        // A copy has a part of its own, which goes with the slide.
        if !element_list(&self.was.first.unwrap_or(self.was.drawing).0.elements).iter().any(|first| first.bounds().0 == id) { return None; }
        let mut others = self.now.elements.iter().copied().filter(|other| { let id = other.bounds().0; designed_name(self.now.id, id).is_some() && entry(id).is_some() }).peekable();
        others.peek()?;
        Some(others.find(|other| entries::drawn(other.bounds().0).is_some_and(|(_, name)| name == own) && kindred(element, other)))
    }

    /// The element that has the words of an old one on the changed slide, or those of one of its lines: whether it has no others, and which of its lines has
    /// just these. There can be two where somebody has changed words on the card. The words of an entry of a list are looked for in this entry alone, at the same line first.
    pub(crate) fn again(&self, id: &str, line: Option<usize>) -> Vec<(&'a Element, bool, Option<usize>)> {
        if let Some(next) = self.entry(id) {
            let Some((next, card)) = next.zip(self.places.get(id).map(|card| &self.was.cards[*card])) else { return Vec::new() };
            let mut view = View::default();
            view.add(0, next, None);
            let part = &view.parts[0];
            return (0..card.views.len()).filter_map(|at| {
                let words = &card.views[at].said[card.at(at, id, line)?.clone()];
                let same = |own: &Range<usize>| view.said[own.clone()] == *words;
                let own = line.filter(|line| part.lines.get(*line).is_some_and(same)).or_else(|| part.lines.iter().position(same));
                (same(&part.words) || own.is_some()).then(|| (next, same(&part.words), own))
            }).collect();
        }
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
        if let Some(next) = self.entry(id) {
            let found = |element: &'a Element| { let mut view = View::default(); view.add(0, element, None); view.with(words) };
            let (own, mut next) = (found(self.was.element(id)?), found(next?));
            return next.pop().filter(|_| next.is_empty() && own.len() < 2);
        }
        let card = *self.places.get(id)?;
        if self.was.cards[card].views.last()?.with(words).len() > 1 { return None; }
        let mut found: Vec<_> = self.pairs[card].iter().filter(|pair| !self.exchanged(**pair)).flat_map(|(_, next)| self.now.cards[*next].views[0].with(words)).collect();
        found.pop().filter(|_| found.is_empty())
    }

    /// The card that an old one is now, as far as anybody can say that: the words of two cards may have been exchanged on the slide.
    fn next(&self, card: usize) -> Option<(usize, usize)> { match self.pairs[card][..] { [only] if !self.exchanged(only) => Some(only), _ => None } }

    /// The diagram that a group is, if somebody has not taken a line or a box out of it.
    fn drawn_in(&self, element: &Element) -> Option<usize> {
        let Element::Group { children, .. } = element else { return None };
        let inside: BTreeSet<&str> = children.iter().map(|child| child.bounds().0).collect();
        self.was.cards.iter().position(|card| matches!(card.place, Place::Diagram(_)) && !card.gone && card.views.last().is_some_and(|view| {
            let mut left = view.parts.iter().map(|part| part.element.bounds().0).filter(|id| self.was.element(id).is_some()).peekable();
            !view.said.is_empty() && left.peek().is_some() && left.all(|id| inside.contains(id))
        }))
    }

    /// The group that a diagram of the changed slide is in.
    fn group(&self, card: usize) -> Option<&'a Element> {
        let id = self.now.cards[card].views[0].parts.first()?.element.bounds().0;
        self.now.elements.iter().copied().find(|other| matches!(other, Element::Group { children, .. } if element_list(children).iter().any(|child| child.bounds().0 == id)))
    }

    /// The group that a diagram is on the changed slide, which has another name beside a message. Nothing in it may have been changed by hand. With less room a diagram can
    /// leave out some words, such as the dates of its tasks. If it is the only one on both slides, it is known by its definition then.
    fn diagram(&self, card: usize) -> Option<&'a Element> {
        let was = &self.was.cards[card];
        let only = |side: &Side<'a>| {
            let mut all = side.cards.iter().enumerate().filter(|(_, card)| matches!(card.place, Place::Diagram(_)) && !card.gone);
            all.next().map(|(at, _)| at).filter(|_| all.next().is_none())
        };
        let (view, next) = self.next(card).or_else(|| only(&self.was).and(only(&self.now)).filter(|_| self.pairs[card].is_empty()).map(|next| (was.views.len() - 1, next)))?;
        if view + 1 < was.views.len() || !was.is_like(view, &self.now.cards[next], Drawn::shows) { return None; }
        self.group(next)
    }

    /// The element that an old one is now. A setting that is about its content (`same`) needs one with the same content, and a text needs the same card. What
    /// has no words, such as an icon, goes with its card too, and a diagram with what is in it. A chart, a table or a picture that both slides have just once is
    /// known wherever it stands. An entry of a list is known by its name, so what is set on it stays when its words change. A picture has to be the same one there, too.
    pub(crate) fn counterpart(&self, id: &str, same: bool) -> Option<&'a Element> {
        let element = self.was.element(id)?;
        if let Some(card) = self.drawn_in(element) { return self.diagram(card); }
        let (data, picture) = (matches!(element, Element::Table { .. } | Element::Chart { .. }), matches!(element, Element::Picture { .. }));
        let alike = |other: &&'a Element| discriminant(*other) == discriminant(element) && (!same || says_the_same(element, other));
        // On a card that is known an icon is the same one in the color of another design.
        let icon = |other: &&'a Element| alike(other) || matches!((element, *other), (Element::Picture { base64, .. }, Element::Picture { base64: other, .. }) if redrawn(base64, other));
        if let Some(next) = self.entry(id) { return next.filter(|next| !picture || icon(next)); }
        let once = |side: &Side<'a>| { let mut found = side.elements.iter().copied().filter(alike); found.next().filter(|_| found.next().is_none()) };
        // What leads from one step to the next is called by its number, and these can have other places by now, or other names. What is said about it is about these two.
        // One design has a thin bar there and another one an arrow.
        let joins = matches!(element, Element::Connector { start: Some(_), end: Some(_), .. }) || designed_name(self.was.id, id).is_some_and(|own| leads(self.was.layout, own));
        if same && (joins && in_diagram(self.was.id, id).is_none() || entries::drawn(id).is_some_and(|(_, own)| own.contains(".to."))) {
            let (next, steady) = self.followed();
            return next.get(id).filter(|next| steady.contains(next.as_str())).and_then(|next| self.now.element(next));
        }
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
                if matches!(was.place, Place::Card(..)) { let at = own.part(id)?.at; return others.iter().find(|other| other.at == at).map(|other| other.element).filter(icon); }
                // A diagram may have several that are the same, and others where it has another form or emphasizes something else, or in another design.
                let drawn = |parts: &[Part<'a>]| parts.iter().map(|part| discriminant(part.element)).collect::<Vec<_>>();
                if !was.is_like(view, now, |own, other| own.preset == other.preset && own.shows(other)) || drawn(&own.parts) != drawn(others) { return None; }
                own.parts.iter().position(|part| part.element.bounds().0 == id).map(|at| others[at].element).filter(icon)
            }),
            None if data || picture || matches!(element, Element::Group { .. }) || in_diagram(self.was.id, id).is_some() => self.now.element(&renumbered(id, self.was.id, self.now.id)).filter(alike),
            None => self.followed().0.get(id).and_then(|next| self.now.element(next)).filter(alike),
        };
        own.or_else(|| once(&self.was).and(once(&self.now)).filter(|_| data || picture))
    }

    /// What stands now in the place of an element that is a decoration or not whatever the slide says: of a line, of a shape without words, or of a text in the
    /// frame of the slide, such as its number. Beside the frame it must have no words either, for a decoration is not read out.
    pub(crate) fn decoration(&self, id: &str) -> Option<&'a Element> {
        let element = self.was.element(id)?;
        let framed = self.places.get(id).is_some_and(|card| matches!(self.was.cards[*card].place, Place::Frame(..)));
        let silent = |element: &Element| framed || !matches!(element, Element::Picture { .. } | Element::Group { .. }) && words(element).is_empty();
        let own = renumbered(id, self.was.id, self.now.id);
        // In a diagram with another definition it has the same number.
        let same = |other: &&'a Element| in_diagram(self.now.id, &own).is_some_and(|own| in_diagram(self.now.id, other.bounds().0) == Some(own));
        let now = self.now.element(&own).or_else(|| self.entry(id).flatten()).or_else(|| self.now.elements.iter().copied().find(same));
        now.filter(|other| discriminant(*other) == discriminant(element) && silent(element) && silent(other))
    }

    /// The order in which the changed slide is read if the old one was read as `read` says, and if it has an element in the place of each of these (`top`). Its cards are read
    /// in the order of the changed report. Only where somebody had put any of them in another order, and some stand elsewhere by now, all are read as before, wherever they are.
    pub(crate) fn order(&self, read: &[String], top: &[Element]) -> Option<Vec<String>> {
        let places: Vec<String> = read.iter().map(|id| renumbered(id, self.was.id, self.now.id)).collect();
        let there: BTreeSet<&str> = top.iter().map(|element| element.bounds().0).collect();
        if places.len() != there.len() || !places.iter().all(|id| there.contains(id.as_str())) { return None; }
        let next = |id: &String| self.followed().0.get(id).map(String::as_str).filter(|next| there.contains(next));
        // Each card that is read, and whether it stands elsewhere by now. An arrow between two cards belongs to neither.
        let cards: Vec<(usize, bool)> = read.iter().zip(&places).filter(|(id, _)| self.speaks(id)).filter_map(|(id, place)| Some((*self.places.get(id.as_str())?, next(id).is_some_and(|next| next != place.as_str())))).collect();
        let kind = |card: usize| match self.was.cards[card].place { Place::Card(kind, _) => Some(kind), _ => None };
        // Somebody can have put a card before others that has kept its place, or that the report does not have any more.
        let kinds: BTreeSet<&str> = cards.iter().filter(|(_, moved)| *moved).filter_map(|(card, _)| kind(*card)).collect();
        let mut seen = BTreeSet::new();
        let among = cards.iter().filter(|(card, moved)| *moved || kind(*card).is_some_and(|kind| kinds.contains(kind))).map(|(card, _)| *card);
        if among.filter(|card| seen.insert(*card)).collect::<Vec<_>>().is_sorted() { return Some(places); }
        // The number of a step stands in the frame of the slide, but it is read with its card.
        let number = |slide: &str, id: &str| matches!(place(slide, id).0, Place::Frame("number", _)).then(|| designed_name(slide, id).unwrap_or(id).split('-').filter_map(|step| step.parse().ok()).collect::<Vec<usize>>());
        let (steps, own): (Vec<_>, Vec<_>) = read.iter().zip(&places).enumerate().partition(|(_, (id, _))| number(self.was.id, id).is_some());
        let taken: BTreeSet<&str> = own.iter().filter_map(|(_, (id, _))| next(id)).collect();
        let mut free: Vec<&Element> = top.iter().filter(|element| !taken.contains(element.bounds().0)).collect();
        // What no old element has become is something new in its place, or the same part of a new card that takes the turn of one that is gone, or another line without words.
        let silent = |element: &Element| !matches!(element, Element::Picture { .. } | Element::Group { .. }) && words(element).is_empty();
        let same_part = |own: &str, other: &str| matches!((place(self.was.id, own), place(self.now.id, other)), ((Place::Card(own, _), part), (Place::Card(other, _), another)) if own == other && part == another);
        let (mut order, mut turns) = (vec![String::new(); read.len()], BTreeMap::new());
        for (turn, (id, place)) in own {
            let element = self.was.element(id)?;
            if let Some(next) = next(id) { order[turn] = next.to_owned(); }
            else {
                let at = free.iter().position(|other| other.bounds().0 == place && kindred(element, other));
                let at = at.or_else(|| free.iter().position(|other| kindred(element, other) && same_part(id, other.bounds().0))).or_else(|| free.iter().position(|other| silent(element) && silent(other)))?;
                order[turn] = free.remove(at).bounds().0.to_owned();
            }
            if let (true, (Place::Card(_, own), _), (Place::Card(_, now), _)) = (self.speaks(id), self::place(self.was.id, id), self::place(self.now.id, &order[turn])) { turns.insert(own, now); }
        }
        for (turn, (id, place)) in steps {
            let own = number(self.was.id, id)?;
            let now = turns.get(&own).unwrap_or(&own);
            let at = free.iter().position(|other| number(self.now.id, other.bounds().0).as_ref() == Some(now)).or_else(|| free.iter().position(|other| other.bounds().0 == place))?;
            order[turn] = free.remove(at).bounds().0.to_owned();
        }
        free.is_empty().then_some(order)
    }

    /// Which element each old one is now, by their IDs, for what somebody keeps about it outside of the document, as a review does with its comments. The slide as its report
    /// makes it tells what each element was before somebody has changed it, and also that something was drawn by hand: the report never had that, so it is nothing now.
    pub(crate) fn successors(&self) -> BTreeMap<String, String> { self.followed().0.clone() }

    fn followed(&self) -> &(BTreeMap<String, String>, BTreeSet<&'a str>) { self.followed.get_or_init(|| self.follow()) }

    fn follow(&self) -> (BTreeMap<String, String>, BTreeSet<&'a str>) {
        let (was, now) = (&self.was, &self.now);
        let made: BTreeMap<&str, &'a Element> = element_list(&was.first.unwrap_or(was.drawing).0.elements).into_iter().map(|element| (element.bounds().0, element)).collect();
        // The entries that somebody has added to a list on the slide.
        let known: BTreeSet<&str> = made.keys().filter_map(|id| entry(id)).collect();
        let loose: BTreeSet<&'a str> = was.elements.iter().filter_map(|element| entry(element.bounds().0)).filter(|entry| !known.contains(entry)).collect();
        let mut own = Found { loose: loose.clone(), ..Found::default() };
        let named = |element: &Element| made.get(element.bounds().0).copied().filter(|first| kindred(element, first));
        // The names in a graph stay when somebody corrects its definition, but by then one of them can be that of another entry.
        let graphs = |(slide, parts): Drawing<'a>| -> BTreeMap<&'a str, Vec<u8>> {
            parts.iter().filter(|part| part.slide_id == slide.id && matches!(part.spec.data, PartData::Diagram { .. })).filter_map(|part| Some((part.element_id.as_str(), crate::canonical::bytes(&part.spec).ok()?))).collect()
        };
        let first = was.first.map(graphs).unwrap_or_default();
        let redefined: BTreeSet<&str> = graphs(was.drawing).into_iter().filter(|(id, spec)| first.get(id).is_some_and(|first| first != spec)).map(|(id, _)| id).collect();
        let corrected = |id: &str| crate::graphs::named(id).is_some_and(|(graph, _)| redefined.contains(graph));
        // With another design by hand an ID can belong to another element, and somebody may have written the words of one element into another one. So the ID alone comes last.
        for element in &was.elements { if let Some(first) = named(element).filter(|first| !corrected(first.bounds().0) && words(element) == words(first)) { own.link(element, first); } }
        let (all, mut direct) = (|_: &str| true, BTreeMap::new());
        if let Some(first) = was.first.filter(|_| own.next.len() < was.elements.len()) {
            // Elements whose words somebody has exchanged go along with them, whatever they are, if the changed slide still has these words: also the number and the name of
            // an item.
            let said = |elements: &[&'a Element]| {
                let mut said: BTreeMap<String, Option<&'a Element>> = BTreeMap::new();
                for element in elements { said.entry(words(element)).and_modify(|only| *only = None).or_insert(Some(*element)); }
                said
            };
            let (before, after) = (said(&element_list(&first.0.elements)), said(&now.elements));
            let mut exchanged: BTreeMap<&str, (&'a Element, &'a Element)> = said(&was.elements).into_iter().filter(|(words, _)| !words.is_empty() && after.contains_key(words)).filter_map(|(words, element)| {
                let (element, other) = (element?, (*before.get(&words)?)?);
                named(element).filter(|first| !corrected(first.bounds().0) && first.bounds().0 != other.bounds().0 && kindred(element, other)).map(|_| (element.bounds().0, (element, other)))
            }).collect();
            while let Some(id) = exchanged.iter().find(|(_, (_, other))| was.element(other.bounds().0).is_some() && !exchanged.contains_key(other.bounds().0)).map(|(id, _)| *id) { exchanged.remove(id); }
            for (element, other) in exchanged.into_values() { own.link(element, other); }
            // What is drawn for an entry of a list is this entry with whatever words. A copy that says what it said before is none.
            for element in was.elements.iter().filter(|element| entries::drawn(element.bounds().0).is_some()) { if let Some(first) = named(element) { own.link(element, first); } }
            let groups = was.elements.iter().filter_map(|element| match element { Element::Group { id, children, .. } if own.next.contains_key(id.as_str()) => Some(element_list(children)), _ => None });
            let inside: BTreeSet<&str> = groups.flatten().map(|child| child.bounds().0).collect();
            // What a corrected diagram consists of is known by its words: a preset has given it other IDs.
            let redrawn = |id: &str| in_diagram(was.id, id).is_some_and(|(name, _)| inside.contains(id) || made.contains_key(name));
            // A deck that got another design by hand has the elements of the one before.
            let reported = |id: &str| !redrawn(id) && (in_diagram(was.id, id).is_some() || !matches!(place(was.id, id).0, Place::Named(_)) || designed_name(was.id, id).is_some_and(|name| SPOKEN.contains(&name)));
            for (sure, known) in [(false, &redrawn as &dyn Fn(&str) -> bool), (true, &reported)] {
                let before = Sheet::of(was, was.drawing, known, &|id| !own.next.contains_key(id));
                let after = Sheet::of(was, first, &|id| sure || in_diagram(was.id, id).is_some(), &|id| !own.taken.contains(id));
                own.follow(&before, &after, &str::to_owned, sure);
            }
            if was.elements.iter().map(|element| element.bounds().0).any(|id| redrawn(id) && (corrected(id) || !made.contains_key(id))) { direct = self.direct(&redrawn, &loose); }
        }
        for element in &was.elements { if let Some(first) = named(element) { own.link(element, first); } }
        let (mut before, after) = (Sheet::of(was, was.first.unwrap_or(was.drawing), &all, &all), Sheet::of(now, now.drawing, &all, &all));
        let here: BTreeMap<&str, &'a Element> = was.elements.iter().filter_map(|element| Some((*own.next.get(element.bounds().0)?, *element))).collect();
        for unit in &mut before.units { unit.correct(&here); }
        before.diagram.here = here;
        // An entry that somebody has added to a diagram is not one of the others with new words.
        let added = direct.iter().filter(|(id, _)| !own.next.contains_key(**id)).map(|(_, next)| *next).collect();
        let mut next = Found { taken: added, ..Found::default() };
        next.follow(&before, &after, &|id| renumbered(id, was.id, now.id), false);
        // What a diagram says on the slide counts more than what its report has said.
        let known: BTreeSet<&str> = direct.values().copied().collect();
        let others = own.next.iter().filter(|(id, _)| !direct.contains_key(**id)).filter_map(|(id, first)| Some((*id, *next.next.get(first)?))).filter(|(_, next)| !known.contains(next));
        let all = direct.iter().map(|(id, next)| (*id, *next)).chain(others).map(|(id, next)| (id.to_owned(), next.to_owned())).collect();
        (all, next.steady)
    }

    /// Which element each one of a diagram that somebody has changed is now, as far as the words on the slide tell: the report did not have an entry that was added there, but
    /// the changed one may have it. `redrawn` tells which elements are part of the diagram, and `loose` has the entries that were added.
    fn direct(&self, redrawn: &dyn Fn(&str) -> bool, loose: &BTreeSet<&'a str>) -> BTreeMap<&'a str, &'a str> {
        let (was, now) = (&self.was, &self.now);
        let (all, drawn, renamed) = (|_: &str| true, |id: &str| in_diagram(now.id, id).is_some(), |id: &str| renumbered(id, was.id, now.id));
        let [own, others] = [(was, redrawn), (now, &drawn as &dyn Fn(&str) -> bool)].map(|(side, part)| side.elements.iter().copied().filter(|element| part(element.bounds().0)).collect::<Vec<_>>());
        // The same definition gives the same elements with the same IDs. An arrow in a graph can have its ID and other ends by now, and what is said about it is about these two.
        let ends = |element: &'a Element| match element { Element::Connector { start, end, .. } => [start, end].map(|end| end.as_ref().map(|end| end.element_id.as_str())), _ => [None; 2] };
        let joined = |own: &'a Element, other: &'a Element| ends(own).into_iter().zip(ends(other)).all(|(own, other)| own.map(&renamed).as_deref() == other);
        let same = |(&own, &other): (&&'a Element, &&'a Element)| renamed(own.bounds().0) == other.bounds().0 && kindred(own, other) && words(own) == words(other) && joined(own, other);
        if own.len() == others.len() && own.iter().zip(&others).all(same) { return own.iter().zip(&others).map(|(own, other)| (own.bounds().0, other.bounds().0)).collect(); }
        let mut found = Found { loose: loose.clone(), ..Found::default() };
        found.follow(&Sheet::of(was, was.drawing, redrawn, &all), &Sheet::of(now, now.drawing, &drawn, &all), &renamed, true);
        found.next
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
            ("s2-primary-interactive-text-7", (Place::Diagram("s2-primary"), 7)), ("s2-primary-interactive", (Place::Named("s2-primary-interactive"), 0)),
            // The names of the nodes of a diagram are up to its author.
            ("part-0123456789abcdef01234567-4f0c2a9b1e-n-title", (Place::Diagram("part-0123456789abcdef01234567"), 0)), ("s2-primary-4f0c2a9b1e-e-number", (Place::Diagram("s2-primary"), 0)),
            ("s2-primary.i3.text", (Place::Diagram("s2-primary"), 0)), ("s2-primary.i3.to.i4", (Place::Diagram("s2-primary"), 0)), ("s2-primary.axis", (Place::Diagram("s2-primary"), 0)),
            // What a copy has of the list itself, and a text that somebody has named like that.
            ("copy.i3.text", (Place::Diagram("copy"), 0)), ("copy.message", (Place::Named("copy.message"), 0)), ("note.title", (Place::Named("note.title"), 0)),
            ("s2-primary.graph-n-title", (Place::Diagram("s2-primary"), 0)), ("s2-primary.graph-subtitle", (Place::Diagram("s2-primary"), 0)), ("a.graph-b.graph-et-4f0c2a9b1e-7", (Place::Diagram("a.graph-b"), 0)),
            ("s2-primary.graph-x-client", (Place::Named("s2-primary.graph-x-client"), 0)), (".graph-n-client", (Place::Named(".graph-n-client"), 0)),
            ("s2-title", (Place::Frame("title", "s2-title"), 0)), ("title", (Place::Frame("title", "title"), 0)), ("s2-marker-2", (Place::Frame("number", "s2-marker-2"), 0)),
            ("number-0", (Place::Frame("number", "number-0"), 0)), ("s2-step-1-number", (Place::Frame("number", "s2-step-1-number"), 0)),
            // Copies, what stands on another slide and everything that somebody has named.
            ("s2-column-1-copy", (Place::Named("s2-column-1-copy"), 0)), ("s2-title-copy", (Place::Named("s2-title-copy"), 0)), ("s1-column-1", (Place::Named("s1-column-1"), 0)),
            ("copy-1a2b3c4d", (Place::Named("copy-1a2b3c4d"), 0)), ("s2", (Place::Named("s2"), 0)), ("-", (Place::Named("-"), 0)), ("metric-value-x", (Place::Named("metric-value-x"), 0)),
        ] { assert_eq!(place("s2", id), expected, "{id}"); }
        // The ID of a section can look like a digest, or be the first word of a name in the fixed layouts.
        for (slide, id, expected) in [
            ("q-2026010203", "q-2026010203-title", (Place::Frame("title", "q-2026010203-title"), 0)), ("q-2026010203", "q-2026010203-primary-4f0c2a9b1e-7", (Place::Diagram("q-2026010203-primary"), 7)),
            ("costs-2027", "costs-2027-column-1-head", card("column", &[1], "head")), ("costs", "costs-2027-column-1", (Place::Named("costs-2027-column-1"), 0)),
            ("process", "process-text-1", card("process", &[1], "")),
            ("body", "body-0", card("body", &[0], "")), ("number", "number-0", (Place::Frame("number", "number-0"), 0)), ("number", "number-number", (Place::Frame("number", "number-number"), 0)), ("data", "data-table", (Place::Named("data-table"), 0)),
        ] { assert_eq!(place(slide, id), expected, "{slide}: {id}"); }
        for (id, expected) in [("s2-title", Some("title")), ("s2-primary.i3.text", Some("primary.i3.text")), ("s2-", Some("")), ("s12-title", None), ("s02-title", None), ("s-title", None), ("slide-2", None), ("s2.title", None), ("copy", None)] {
            assert_eq!(designed_name("s2", id), expected, "{id}");
        }
        // A diagram can have more elements than a card has roles.
        for (id, expected) in [("s2-column-1-value", Some((Place::Card("column", vec![1]), "value"))), ("s2-column-1", None), ("s2-primary-4f0c2a9b1e-57", None), ("mine-4f0c2a9b1e-1", None)] {
            assert_eq!(figure("s2", id), expected, "{id}");
        }
    }
}
