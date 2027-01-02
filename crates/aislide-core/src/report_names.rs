//! What the elements on the slides of a report are called, and which one each of them is after a change of the report.
//!
//! What shows an item, a metric or a line of the body is `{slide}-{item}.{role}`, in every design and without one, and what leads from one step to the next is
//! `{slide}-{from}.to.{to}`. A diagram that draws a list names its elements by the same items (`parts::entries`), and a graph by what its author calls the nodes. Everything else belongs to
//! the frame of the slide, where each place has a name of its own. So an element is the one of its name, whatever it says and wherever it stands, and what has no such one is gone. The other
//! diagrams name what they draw by a digest of their definition: what is in them is known only as long as that is the same.
use crate::{
    ids::check_id,
    media::redrawn,
    model::{element_list, Element, Slide},
    parts::{entries, state::PartInstance, PartData, PartSpec},
    report::{designed, designed_name, is_fixed, Layout, Section},
    report_design::line_ids,
    review::ElementAccessibility,
};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, mem::discriminant};

/// What an element can be of its item. Those of the first six have words, in the order in which they are read. tools/review/places.mjs has the same words.
const ROLES: [&str; 14] = ["head", "label", "value", "card", "text", "detail", "number", "icon", "icon-disc", "surface", "separator", "area", "rule", "node"];

/// The places on a slide that show its body, by how the section is set. The first one can also have all items as one text.
pub(crate) const BODY: [&str; 11] = ["support", "message", "note", "lead-message", "decision", "body", "statement", "statement-attribution", "quote", "context", "evidence"];

/// The texts of a slide that are no content. Whether one of them is read out does not depend on what it says.
const FRAME: [&str; 5] = ["title", "footer", "page", "period", "number"];

/// The words of which a design makes the names of its places, such as `primary-caption`. The number of a piece can stand behind them.
const PLACES: [&str; 38] = [
    "note", "title", "subtitle", "meta", "number", "statement", "quote", "message", "attribution", "lead", "footer", "page", "period", "support", "decision", "body", "context", "evidence", "primary", "label",
    "surface", "separator", "caption", "mark", "head", "icon", "disc", "art", "band", "accent", "line", "divider", "connector", "date", "area", "rule", "picture", "veil",
];

/// Gives the elements of a slide other names. `name` tells that of an element by the one that it has, or nothing if it stays. The arrows between them and what is set on them go along.
pub(crate) fn rename(slide: &mut Slide, name: &dyn Fn(&str) -> Option<String>) {
    fn turn(own: &mut String, name: &dyn Fn(&str) -> Option<String>) { if let Some(next) = name(own) { *own = next; } }
    fn each(elements: &mut [Element], name: &dyn Fn(&str) -> Option<String>) {
        for element in elements {
            match element {
                Element::Group { id, children, .. } => { turn(id, name); each(children, name); }
                Element::Connector { id, start, end, .. } => { turn(id, name); for end in [start, end].into_iter().flatten() { turn(&mut end.element_id, name); } }
                Element::Text { id, .. } | Element::Rect { id, .. } | Element::Polygon { id, .. } | Element::Shape { id, .. } | Element::Table { id, .. } | Element::Chart { id, .. } | Element::Picture { id, .. } => turn(id, name),
            }
        }
    }
    fn settings<T>(settings: &mut BTreeMap<String, T>, name: &dyn Fn(&str) -> Option<String>) {
        *settings = std::mem::take(settings).into_iter().map(|(id, set)| (name(&id).unwrap_or(id), set)).collect();
    }
    each(&mut slide.elements, name);
    if let Some(review) = &mut slide.review { settings(&mut review.accessibility, name); settings(&mut review.table_headers, name); }
}

/// What an element shows by its name, and what it is of that. The boxes of a graph have names that their author gives, which are none of an item (`graph`). What leads from one item to the
/// next is one of its own, with the role `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shown<'a> { graph: bool, item: &'a str, pub(crate) role: &'a str }

impl Shown<'_> {
    fn is_of(&self, other: &Shown<'_>) -> bool { (self.graph, self.item) == (other.graph, other.item) }

    /// The place of a text among those of its item, in the order in which they are read. What only counts the items is none of them.
    pub(crate) fn turn(&self) -> Option<usize> {
        if self.graph { return Some(0); }
        ROLES[..6].iter().position(|role| *role == self.role)
    }
}

/// What the element shows that is called `own` on its slide. A copy and what somebody has drawn show nothing of the report, whatever they say.
pub(crate) fn shown(own: &str) -> Option<Shown<'_>> {
    if let Some((root, name)) = crate::graphs::named(own) {
        return name.split_once('-').filter(|_| root == "primary").map(|(role, item)| Shown { graph: true, item, role });
    }
    if let Some((root, name)) = entries::drawn(own) {
        let item = entries::key(name);
        return (root == "primary" && !item.is_empty()).then(|| Shown { graph: false, item, role: entries::role(name).unwrap_or("to") });
    }
    if let Some((from, to)) = own.split_once(".to.") { return (check_id(from) && check_id(to)).then_some(Shown { graph: false, item: own, role: "to" }); }
    own.split_once('.').filter(|(item, role)| check_id(item) && ROLES.contains(role)).map(|(item, role)| Shown { graph: false, item, role })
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
        (Element::Group { .. }, Element::Group { .. }) => {
            let speaks = |element: &&Element| matches!(element, Element::Picture { .. }) || !words(element).is_empty();
            let [left, right] = [left, right].map(|group| children(group).into_iter().filter(speaks).collect::<Vec<_>>());
            left.len() == right.len() && left.into_iter().zip(right).all(|(left, right)| says_the_same(left, right))
        }
        _ => discriminant(left) == discriminant(right),
    }
}

/// Whether an element can become another one. A design draws the same card as a text or as a shape with words.
pub(crate) fn kindred(left: &Element, right: &Element) -> bool {
    let text = |element: &Element| matches!(element, Element::Text { .. } | Element::Shape { .. });
    discriminant(left) == discriminant(right) || text(left) && text(right)
}

fn children(element: &Element) -> Vec<&Element> { match element { Element::Group { children, .. } => element_list(children), _ => Vec::new() } }

/// Whether two diagrams have the same definition, whatever their titles are: the slide of a section does not show these, so what is set on a diagram holds under other ones as well. The place of a
/// box in a graph and the look of an arrow follow from the design and the room, and so does the color of an icon.
pub(crate) fn alike(own: &PartSpec, other: &PartSpec) -> bool {
    fn same(own: &Value, other: &Value) -> bool {
        match (own, other) {
            (Value::Object(own), Value::Object(other)) => own.len() == other.len() && own.iter().all(|(name, own)| other.get(name).is_some_and(|other| {
                same(own, other) || name == "base64" && own.as_str().zip(other.as_str()).is_some_and(|(own, other)| redrawn(own, other))
            })),
            (Value::Array(own), Value::Array(other)) => own.len() == other.len() && own.iter().zip(other).all(|(own, other)| same(own, other)),
            _ => own == other,
        }
    }
    let drawn = |data: &PartData| match data { PartData::Diagram { graph } => connected(&json!(graph)), data => json!(data) };
    own.preset == other.preset && same(&drawn(&own.data), &drawn(&other.data))
}

/// Whether two parts have the same title and subtitle.
pub(crate) fn titled_alike(own: &PartSpec, other: &PartSpec) -> bool { own.title.trim() == other.title.trim() && own.subtitle.trim() == other.subtitle.trim() }

/// The boxes, the arrows and the groups of a graph with what they are called and what they say.
fn connected(graph: &Value) -> Value {
    let list = |name: &str, fields: &[&str]| graph[name].as_array().into_iter().flatten().map(|entry| fields.iter().map(|field| entry.pointer(field).cloned()).collect::<Vec<_>>()).collect::<Vec<_>>();
    let nodes = list("nodes", &["/id", "/label", "/detail", "/kind", "/icon", "/group"]);
    let edges = list("edges", &["/id", "/source", "/target", "/label", "/badge/number", "/arrow", "/start_arrow", "/dashed"]);
    json!([nodes, edges, list("groups", &["/id", "/label", "/icon", "/parent"])])
}

/// A slide of a report, with the definitions of the diagrams on it.
pub(crate) struct Side<'a> {
    pub(crate) slide: &'a Slide, elements: Vec<&'a Element>, ids: BTreeMap<&'a str, &'a Element>,
    /// The elements by what they are called on their slide.
    owns: BTreeMap<&'a str, &'a Element>,
    /// What stands in the diagram that the section shows.
    inside: BTreeSet<&'a str>,
    specs: BTreeMap<&'a str, &'a PartSpec>, entitled: bool,
    /// What each item of the section and each line of its body says, by its lines without the spaces between the words.
    says: BTreeMap<String, Vec<String>>,
}

impl<'a> Side<'a> {
    /// `parts` are the managed parts of the deck.
    pub(crate) fn of(slide: &'a Slide, section: &Section, parts: &'a [PartInstance]) -> Self {
        let elements = element_list(&slide.elements);
        let ids: BTreeMap<&str, &Element> = elements.iter().map(|element| (element.bounds().0, *element)).collect();
        // On the last slide the message is the sentence from which the next steps follow, and there it is the title.
        let entitled = section.layout == Layout::Closing && !ids.contains_key(format!("{}-title", slide.id).as_str());
        let specs = parts.iter().filter(|part| part.slide_id == slide.id).map(|part| (part.element_id.as_str(), &part.spec)).collect();
        let lines = |text: &str| text.lines().map(|line| line.split_whitespace().collect()).collect::<Vec<String>>();
        let items = section.items.iter().map(|item| (item.id.clone(), lines(&format!("{}\n{}", item.label, item.detail))));
        let says = items.chain(line_ids(&section.body).into_iter().zip(section.body.iter().map(|line| lines(line)))).collect();
        let mut side = Self { slide, elements, ids, owns: BTreeMap::new(), inside: BTreeSet::new(), specs, entitled, says };
        // Somebody can have drawn something without the name of the slide that would be called the same.
        for designed in [true, false] {
            for element in &side.elements {
                let id = element.bounds().0;
                let own = side.own(id);
                if designed_name(&slide.id, id).is_some() == designed { side.owns.entry(own).or_insert(*element); }
            }
        }
        side.inside = side.owns.get("primary").copied().into_iter().flat_map(children).map(|child| child.bounds().0).collect();
        side
    }

    pub(crate) fn element(&self, id: &str) -> Option<&'a Element> { self.ids.get(id).copied() }

    /// What an element is called on its slide, whatever design that has: without the ID of the slide, and by one name for the table or the chart and for the title.
    pub(crate) fn own<'b>(&self, id: &'b str) -> &'b str {
        match designed_name(&self.slide.id, id).unwrap_or(id) {
            "data-table" | "data-chart" => "primary",
            "message" if self.entitled => "title",
            own => own,
        }
    }

    /// Whether the report has made this table or this chart: it is the one that is called so, or the only one of its kind where that is not on the slide any more.
    pub(crate) fn is_reported(&self, element: &Element) -> bool {
        let alike = |other: &Element| discriminant(other) == discriminant(element);
        match self.owns.get("primary").filter(|own| alike(own)) {
            Some(own) => own.bounds().0 == element.bounds().0,
            None => self.elements.iter().filter(|other| alike(other)).count() == 1,
        }
    }

    /// All elements that show the same as this one.
    fn of_item(&self, of: Shown<'_>) -> Vec<&'a Element> {
        self.elements.iter().copied().filter(|other| shown(self.own(other.bounds().0)).is_some_and(|other| other.is_of(&of))).collect()
    }

    /// The elements that show the same item as this one, or this one alone.
    pub(crate) fn unit(&self, id: &str) -> Vec<&'a Element> { shown(self.own(id)).map_or_else(|| self.element(id).into_iter().collect(), |of| self.of_item(of)) }

    /// All that shows the items from which and to which an element leads, for each of the two that is on the slide.
    pub(crate) fn ends(&self, id: &str) -> Vec<Vec<&'a Element>> {
        let Some((from, to)) = shown(self.own(id)).filter(|shown| shown.role == "to").and_then(|shown| shown.item.split_once(".to.")) else { return Vec::new(); };
        [from, to].into_iter().map(|item| self.of_item(Shown { graph: false, item, role: "to" })).filter(|unit| !unit.is_empty()).collect()
    }

    /// The words of the item that an element shows, in the order in which they are read.
    pub(crate) fn told(&self, own: &str) -> String { shown(own).map(|of| self.texts_of(of, false).into_iter().map(words).collect()).unwrap_or_default() }

    /// Whether this is a name for something that the report shows: for an item, or for a place of the body.
    pub(crate) fn is_content(&self, id: &str) -> bool {
        let own = self.own(id);
        (shown(own).is_some() || BODY.contains(&own)) && (designed_name(&self.slide.id, id).is_some() || !designed(self.slide))
    }

    /// Whether an element that somebody has on this slide, which is as its report makes it, was drawn or copied there. Unless the slide is `settled`, that is, most of it stands where the report puts
    /// it, it can have an ornament of another design, which has a name that a report gives. Where nobody knows what the report has made (`slide` is empty), every name that one gives counts, and so does a text at a place of the layout.
    pub(crate) fn is_drawn(&self, element: &Element, settled: bool) -> bool {
        let counts = |word: &str| word.len() < 3 && word.bytes().all(|byte| byte.is_ascii_digit());
        let given = |own: &str| own.split('-').enumerate().all(|(at, word)| PLACES.contains(&word) || at > 0 && counts(word));
        let named = |id: &str| is_fixed(id) || designed_name(&self.slide.id, id).is_some() || given(id) || ["field", "process"].contains(&id);
        let reported = |element: &Element| named(element.bounds().0) || matches!(element, Element::Text { format, .. } if format.placeholder.is_some());
        let known = element_list(std::slice::from_ref(element)).into_iter().any(|element| self.ids.contains_key(element.bounds().0) || self.ids.is_empty() && reported(element));
        let id = element.bounds().0;
        !known && !is_fixed(id) && !designed_name(&self.slide.id, id).is_some_and(|own| !settled && given(own) || shown(own).is_some())
    }

    /// The texts of an item in the order in which they are read, or only those that are the same of it.
    pub(crate) fn texts_of(&self, of: Shown<'_>, alone: bool) -> Vec<&'a Element> {
        let turn = |text: &Element| shown(self.own(text.bounds().0)).filter(|own| !alone || own.role == of.role)?.turn();
        let mut texts: Vec<(usize, &'a Element)> = self.of_item(of).into_iter().filter_map(|text| Some((turn(text)?, text))).collect();
        texts.sort_by_key(|(turn, _)| *turn);
        texts.into_iter().map(|(_, text)| text).collect()
    }

    /// The text that says an item or a line of the body together with the others, as beside a picture that leaves no room for cards, and the lines of this one in it.
    pub(crate) fn shared(&self, of: Shown<'_>) -> Option<(&'a Element, &[String])> {
        let lines = self.says.get(of.item).filter(|_| !of.graph)?;
        let text = BODY.iter().filter_map(|own| self.owns.get(*own).copied()).find(|text| words(text).contains(&lines.concat()))?;
        Some((text, lines.as_slice()))
    }

    /// The item that an element shows. What leads from one to the next shows none.
    fn item<'b>(&self, id: &'b str) -> Option<&'b str> { shown(self.own(id)).filter(|shown| shown.role != "to").map(|shown| shown.item) }

    /// What an element stands with: its item, or in the frame the text whose ground, line or head it is.
    fn base<'b>(&self, id: &'b str) -> (bool, &'b str) {
        let own = self.own(id);
        let front = || own.rsplit_once('-').filter(|(_, what)| ["surface", "separator", "mark", "head"].contains(what)).map_or(own, |(front, _)| front);
        self.item(id).map_or_else(|| (false, front()), |item| (true, item))
    }

    /// The first words beside an element that show the same item, by which somebody knows it.
    pub(crate) fn beside(&self, id: &str) -> Option<&'a str> {
        self.of_item(shown(self.own(id))?).into_iter().filter(|other| other.bounds().0 != id).find_map(|other| match other {
            Element::Text { text, .. } | Element::Shape { text, .. } => Some(text.as_str()).filter(|text| !text.trim().is_empty()),
            _ => None,
        })
    }
}

/// What two elements of one item have in common that stand for each other in two designs, or without one: its words, its ground, its disc or its line. Below a head the card has only the
/// explanation. The body of a slide can stand at several places. Anything else is known by its name alone.
fn class<'b>(side: &Side<'_>, own: &'b str, element: &Element) -> Option<(bool, &'b str, &'b str)> {
    let silent = words(element).is_empty();
    let Some(Shown { graph, item, role }) = shown(own) else { return BODY.contains(&own).then_some((false, "", "body")) };
    let kind = match role {
        _ if graph => role,
        "card" if silent => "area",
        "card" if side.owns.contains_key(format!("{item}.head").as_str()) => "detail",
        "card" | "text" | "label" | "head" => "card",
        "disc" if !silent => "number",
        "disc" | "icon-disc" => "disc",
        "surface" | "area" | "box" | "node" => "area",
        "separator" | "rule" => "rule",
        role => role,
    };
    Some((graph, item, kind))
}

/// The element of the slide `to` that this one of the slide `from` is, and whether it has the same name there. In another arrangement it can also be one of the same class, but none whose name
/// the slide `from` has for something else. Of several it is the one that says the same, or else small print for small print.
fn find<'b>(from: &Side<'_>, to: &Side<'b>, id: &str) -> Option<(&'b Element, bool)> {
    let own = from.own(id);
    let element = *from.owns.get(own).filter(|element| element.bounds().0 == id)?;
    // What leads from one step to the next is a line in one design and an arrow in another.
    let joins = shown(own).is_some_and(|shown| shown.role == "to");
    let fits = |next: &Element| joins || kindred(element, next);
    if let Some(next) = to.owns.get(own).copied().filter(|next| fits(next)) { return Some((next, true)); }
    let kind = class(from, own, element)?;
    let small = |own: &str| ["note", "statement-attribution"].contains(&own);
    to.elements.iter().copied().filter(|next| { let name = to.own(next.bounds().0); fits(next) && class(to, name, next) == Some(kind) && !from.owns.contains_key(name) })
        .min_by_key(|next| (words(next) != words(element), small(to.own(next.bounds().0)) != small(own))).map(|next| (next, false))
}

/// A slide as it was before a change of the report, and after it.
pub(crate) struct Names<'a> { pub(crate) was: Side<'a>, pub(crate) now: Side<'a>, made: Option<Side<'a>> }

impl<'a> Names<'a> {
    /// `made` is the former slide as its report makes it, which tells what somebody has drawn there.
    pub(crate) fn of(mut was: Side<'a>, now: Side<'a>, made: Option<Side<'a>>) -> Self {
        // A diagram that somebody has put into a group is not managed any more, but its report still says what it is.
        for (id, spec) in made.iter().flat_map(|made| &made.specs) { was.specs.entry(*id).or_insert(*spec); }
        Self { was, now, made }
    }

    /// Whether the report has made an element. What somebody has drawn can have any name.
    fn is_made(&self, id: &str) -> bool {
        let Some(made) = &self.made else { return true };
        self.was.inside.contains(id) || find(&self.was, made, id).is_some() || shown(self.was.own(id)).is_some_and(|shown| !made.of_item(shown).is_empty())
    }

    /// The element that a former one is now, and whether it has the same name. What somebody has drawn is only itself, as long as it is still there.
    pub(crate) fn next(&self, id: &str) -> Option<(&'a Element, bool)> {
        let stays = |(own, next): &(&Element, &Element)| !self.is_made(id) && says_the_same(own, next) && own.bounds() == next.bounds();
        find(&self.was, &self.now, id).filter(|_| self.is_made(id)).or_else(|| self.piece(&self.now, id).map(|next| (next, false)))
            .or_else(|| self.was.element(id).zip(self.now.element(id)).filter(stays).map(|(_, next)| (next, true)))
    }

    /// The texts of the item that a former element shows, or that element alone, as the report has made them. Somebody can have written other words there since.
    pub(crate) fn as_made(&self, id: &str, alone: bool) -> Option<Vec<&'a Element>> {
        let made = self.made.as_ref()?;
        match shown(self.was.own(id)).filter(|shown| shown.turn().is_some()) {
            Some(shown) => Some(made.texts_of(shown, alone)),
            None => find(&self.was, made, id).map(|(own, _)| own).or_else(|| self.piece(made, id)).map(|own| vec![own]),
        }
    }

    /// Something in a diagram with the same definition on the slide `to`: what stands at its place there. In another frame it has another name. The texts and the pictures come from the
    /// definition, so they have their places among each other also where another design draws more or fewer grounds and lines. These have a place only where all is drawn with the same pieces.
    fn piece(&self, to: &Side<'a>, id: &str) -> Option<&'a Element> {
        let group = self.was.specs.keys().filter_map(|root| self.was.element(root)).find(|group| children(group).iter().any(|child| child.bounds().0 == id))?;
        let (next, _) = find(&self.was, to, group.bounds().0)?;
        if !self.is_same(group, to, next) { return None; }
        let all = [group, next].map(children);
        let given = all.each_ref().map(|pieces| pieces.iter().copied().filter(|piece| matches!(piece, Element::Text { .. } | Element::Picture { .. })).collect::<Vec<_>>());
        let alike = |[own, others]: &[Vec<&Element>; 2]| own.len() == others.len() && own.iter().zip(others).all(|(own, other)| kindred(own, other));
        [given, all].into_iter().filter(alike).find_map(|[own, others]| own.iter().position(|child| child.bounds().0 == id).map(|at| others[at]))
    }

    /// Whether a group is the same one: a diagram by its definition, and any other one by what it says.
    pub(crate) fn is_same(&self, group: &Element, to: &Side<'_>, next: &Element) -> bool {
        match (self.was.specs.get(group.bounds().0), to.specs.get(next.bounds().0)) {
            (Some(own), Some(other)) => alike(own, other),
            (None, None) => says_the_same(group, next),
            _ => false,
        }
    }

    /// The element for which something still holds that is set on a former one: a description, or the mark of a decoration. A text of an item is the same one in other words, but not a value, and any
    /// other text has to say the same. So has a table, a chart, a picture and a diagram. A decoration is not read out, so it must not have got words.
    pub(crate) fn keeps(&self, id: &str, set: &ElementAccessibility) -> Option<&'a Element> {
        let (element, (next, _)) = (self.was.element(id)?, self.next(id)?);
        let own = self.was.own(id);
        let kind = class(&self.was, own, element).map(|(.., kind)| kind);
        let same = || words(element) == words(next);
        let holds = match (element, next) {
            (Element::Picture { base64, .. }, Element::Picture { base64: other, .. }) => base64 == other || redrawn(base64, other),
            (Element::Table { .. } | Element::Chart { .. }, _) => says_the_same(element, next),
            (Element::Group { .. }, _) => self.is_same(element, &self.now, next),
            _ if set.decorative == Some(true) => FRAME.contains(&own) || kind == Some("number") || words(next).is_empty() || same(),
            _ => set.title.is_none() && set.description.is_none() || shown(own).is_some() && kind != Some("value") || same(),
        };
        holds.then_some(next)
    }

    /// The order in which the changed slide is read if the former one was read as `read` says. Everything stays in its turn, and what the report has for the first time stands beside the rest of
    /// its item, or else behind all of the item that is drawn before it. Where the items were read in the order of the report, they are so in the changed one, and if that has the same order, nothing changes.
    pub(crate) fn order(&self, read: &[String]) -> Vec<String> {
        let all = &self.now.slide.elements;
        let top: Vec<&'a str> = all.iter().map(|element| element.bounds().0).collect();
        let mut order: Vec<&'a str> = Vec::new();
        for id in read {
            // It can stand in a diagram by now, which is read as a whole.
            let next = self.next(id).and_then(|(next, _)| all.iter().find(|own| own.bounds().0 == next.bounds().0 || children(own).iter().any(|child| child.bounds().0 == next.bounds().0)));
            if let Some(next) = next.map(|next| next.bounds().0).filter(|next| !order.contains(next)) { order.push(next); }
        }
        // Somebody can have put all values before all labels, which is the order of the report as well.
        let mut last = BTreeMap::new();
        let settled = order.iter().copied().filter_map(|id| { let own = shown(self.now.own(id))?; Some((own.role, top.iter().position(|other| self.now.item(other) == Some(own.item))?)) }).all(|(role, at)| last.insert(role, at).is_none_or(|before| before <= at));
        if !settled && self.made.as_ref().is_some_and(|made| self.is_in_order(made, read)) {
            let (turns, mut items): (Vec<usize>, Vec<&'a str>) = order.iter().copied().enumerate().filter(|(_, id)| self.now.item(id).is_some()).unzip();
            items.sort_by_key(|id| top.iter().position(|other| self.now.item(other) == self.now.item(id)));
            for (at, id) in turns.into_iter().zip(items) { order[at] = id; }
        }
        for (at, id) in top.iter().copied().enumerate() {
            if order.contains(&id) { continue; }
            let beside = |other: &&&str| self.now.base(other) == self.now.base(id);
            let place = |other: &&str| order.iter().position(|own| own == other);
            let turn = top[..at].iter().rev().filter(beside).find_map(place).map(|turn| turn + 1)
                .or_else(|| top[at + 1..].iter().filter(beside).find_map(place))
                .or_else(|| top[..at].last().and_then(|before| order.iter().rposition(|own| self.now.base(own) == self.now.base(before))).map(|turn| turn + 1));
            order.insert(turn.unwrap_or(0), id);
        }
        order.into_iter().map(str::to_owned).collect()
    }

    /// Whether the texts, the numbers and the grounds of the items were read in the order in which the report has the items, each of these for itself.
    fn is_in_order(&self, made: &Side<'_>, read: &[String]) -> bool {
        let items: Vec<&str> = made.slide.elements.iter().filter_map(|element| made.item(element.bounds().0)).collect();
        let mut last: BTreeMap<&str, usize> = BTreeMap::new();
        read.iter().filter_map(|id| shown(self.was.own(id))).all(|shown| {
            items.iter().position(|item| *item == shown.item).is_none_or(|at| last.insert(shown.role, at).is_none_or(|before| before < at))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::ReportItem;

    #[test]
    fn a_name_says_what_an_element_shows() {
        let item = |item, role| Some(Shown { graph: false, item, role });
        for (own, expected) in [
            ("i3.card", item("i3", "card")), ("i3.icon-disc", item("i3", "icon-disc")), ("costs-2027.value", item("costs-2027", "value")), ("w4f0c2a9b-2.rule", item("w4f0c2a9b-2", "rule")), ("i3.to.i4", item("i3.to.i4", "to")),
            // An item can be called as a place on the slide is, or as what is drawn for an item.
            ("title.card", item("title", "card")), ("primary.text", item("primary", "text")), ("card.card", item("card", "card")),
            ("primary.i3.text", item("i3", "text")), ("primary.i3.to.i4", item("i3.to.i4", "to")), ("primary.axis", None), ("primary.title", None),
            ("primary.graph-nt-client", Some(Shown { graph: true, item: "client", role: "nt" })), ("primary.graph-n-title", Some(Shown { graph: true, item: "title", role: "n" })), ("primary.graph-title", None),
            // The frame of a slide, what a digest names, copies and what somebody has drawn.
            ("title", None), ("primary", None), ("primary-4f0c2a9b1e-7", None), ("i3.card-copy", None), ("i3", None), ("i3.shape", None), ("I3.card", None), ("i3.to.to", None), ("i3.to.", None), (".card", None),
            ("copy.i3.text", None), ("copy.graph-n-client", None), ("note.title", None), ("my.note.text", None),
        ] { assert_eq!(shown(own), expected, "{own}"); }
    }

    fn slide(id: &str, elements: Value) -> Slide { serde_json::from_value(json!({"id": id, "title": "Costs", "background": "FFFFFF", "notes": "", "elements": elements})).unwrap() }

    fn text(id: &str, text: &str) -> Value { json!({"type": "text", "id": id, "x": 0, "y": 0, "width": 100, "height": 40, "text": text, "font_size": 20, "color": "000000", "bold": false}) }

    fn rect(id: &str) -> Value { json!({"type": "rect", "id": id, "x": 0, "y": 0, "width": 100, "height": 40, "fill": "000000"}) }

    fn table(id: &str) -> Value { json!({"type": "table", "id": id, "x": 0, "y": 0, "width": 100, "height": 40, "rows": [["Rent"]], "font_size": 20}) }

    fn names<'a>(was: &'a Slide, now: &'a Slide, made: Option<&'a Slide>, layout: Layout) -> Names<'a> {
        let side = |slide: &'a Slide| Side::of(slide, &Section::new("Costs", layout), &[]);
        Names::of(side(was), side(now), made.map(side))
    }

    #[test]
    fn an_element_is_the_one_of_its_name_or_of_its_class() {
        for (was, now, expected) in [
            // A card that is a name and an explanation by now, the other way round, and with a head of its own.
            (json!([text("s2-i3.card", "Rent 800")]), json!([text("s2-i3.label", "Rent"), text("s2-i3.detail", "800")]), &[("s2-i3.card", Some("s2-i3.label"))][..]),
            (json!([text("s2-i3.label", "Rent"), text("s2-i3.detail", "800")]), json!([text("s2-i3.card", "Rent 800")]), &[("s2-i3.label", Some("s2-i3.card")), ("s2-i3.detail", None)]),
            (json!([text("s2-i3.head", "Rent"), text("s2-i3.card", "800")]), json!([text("s2-i3.card", "Rent 800")]), &[("s2-i3.head", None), ("s2-i3.card", Some("s2-i3.card"))]),
            (json!([text("s2-i3.head", "Rent"), text("s2-i3.card", "800")]), json!([text("s2-i3.label", "Rent"), text("s2-i3.detail", "800")]), &[("s2-i3.head", Some("s2-i3.label")), ("s2-i3.card", Some("s2-i3.detail"))]),
            (json!([text("s2-i3.label", "Rent"), text("s2-i3.detail", "800")]), json!([text("s2-i3.head", "Rent"), text("s2-i3.card", "800")]), &[("s2-i3.label", Some("s2-i3.head")), ("s2-i3.detail", Some("s2-i3.card"))]),
            // The ground of a number is no text, and it is none of another number.
            (json!([rect("s2-i3.area"), text("s2-i3.value", "800")]), json!([rect("s2-i4.area"), text("s2-i3.value", "820"), text("s2-i3.label", "Rent")]), &[("s2-i3.area", None), ("s2-i3.value", Some("s2-i3.value"))]),
            (json!([rect("s2-i3.node")]), json!([rect("s2-i3.area")]), &[("s2-i3.node", Some("s2-i3.area"))]),
            // What leads from one step to the next can be drawn in any way, but only between these two.
            (json!([rect("s2-i3.to.i4"), rect("s2-i4.to.i5")]), json!([text("s2-i3.to.i4", ""), rect("s2-i4.to.i6")]), &[("s2-i3.to.i4", Some("s2-i3.to.i4")), ("s2-i4.to.i5", None)]),
            // The body stands at another place. A place that both slides have is the same one.
            (json!([text("s2-message", "Rent goes up")]), json!([text("s2-support", "Rent goes up")]), &[("s2-message", Some("s2-support"))]),
            (json!([text("s2-statement", "Rent goes up"), text("s2-statement-attribution", "Note: 800")]), json!([text("s2-body", "Rent goes up in May"), text("s2-note", "Note: 800")]), &[("s2-statement", Some("s2-body")), ("s2-statement-attribution", Some("s2-note"))]),
            (json!([text("s2-decision", "Note: 800")]), json!([text("s2-lead-message", "Rent goes up"), text("s2-note", "Note: 800")]), &[("s2-decision", Some("s2-note"))]),
            (json!([text("s2-support", "Rent 800"), text("s2-message", "Rent goes up")]), json!([text("s2-message", "Rent goes up")]), &[("s2-support", None), ("s2-message", Some("s2-message"))]),
            // Without a design the table has another name. A copy of it is nothing of the report.
            (json!([table("data-table"), table("my-table")]), json!([table("s2-primary")]), &[("data-table", Some("s2-primary")), ("my-table", None)]), (json!([table("s2-primary")]), json!([text("s2-primary", "Rent")]), &[("s2-primary", None)]),
        ] {
            let (was, now) = (slide("s2", was), slide("s2", now));
            let names = names(&was, &now, None, Layout::Columns);
            for (id, next) in expected { assert_eq!(names.next(id).map(|(next, _)| next.bounds().0), *next, "{id}"); }
        }
    }

    #[test]
    fn the_message_of_the_last_slide_is_its_title() {
        let [alone, both] = [json!([text("s2-message", "Next steps")]), json!([text("s2-title", "Next steps"), text("s2-message", "We need the budget")])].map(|elements| slide("s2", elements));
        for (was, now, id, expected) in [(&alone, &both, "s2-message", "s2-title"), (&both, &alone, "s2-title", "s2-message")] {
            assert_eq!(names(was, now, None, Layout::Closing).next(id).unwrap().0.bounds().0, expected);
        }
        assert!(names(&both, &alone, None, Layout::Closing).next("s2-message").is_none());
        assert_eq!(names(&alone, &both, None, Layout::Columns).next("s2-message").unwrap().0.bounds().0, "s2-message");
    }

    #[test]
    fn what_somebody_has_drawn_is_nothing_of_the_report() {
        let [was, now, made] = [json!([text("s2-i3.card", "Rent"), text("s2-message", "Ask them"), text("s2-i3.card-copy", "Rent")]), json!([text("s2-i3.card", "Rent"), text("s2-message", "Rent goes up")]), json!([text("s2-i3.card", "Rent")])].map(|elements| slide("s2", elements));
        let names = names(&was, &now, Some(&made), Layout::Columns);
        assert_eq!(["s2-i3.card", "s2-message", "s2-i3.card-copy"].map(|id| names.next(id).map(|(next, _)| next.bounds().0)), [Some("s2-i3.card"), None, None]);
    }

    /// Beside a picture all items can be one text, and the body another one. An item is found in it by its words, but the text is not the element that the item had, and nothing of an item that is
    /// gone is in it.
    #[test]
    fn an_item_that_shares_a_text_is_found_in_it() {
        let item = |id: &str, label: &str, detail: &str| ReportItem { id: id.into(), label: label.into(), detail: detail.into(), ..Default::default() };
        let section = Section { items: vec![item("i3", "Rent", "800 a month"), item("i4", "Power", "270")], body: vec!["Rent: it goes up".into()], ..Section::new("Costs", Layout::Image) };
        let line = format!("s2-{}.card", line_ids(&section.body)[0]);
        let was = slide("s2", json!([text("s2-i3.card", "Rent\n800 a month"), text("s2-i4.card", "Power\n270"), text("s2-i5.card", "Water\n90"), text(&line, "Rent\nit goes up")]));
        let now = slide("s2", json!([text("s2-support", "Rent\n800 a month\nPower\n270"), text("s2-message", "Rent: it goes up")]));
        let names = Names::of(Side::of(&was, &section, &[]), Side::of(&now, &section, &[]), None);
        let texts = ["s2-i3.card", "s2-i4.card", "s2-i5.card", line.as_str()].map(|id| shown(names.was.own(id)).and_then(|of| names.now.shared(of)).map(|(text, _)| text.bounds().0));
        assert_eq!(texts, [Some("s2-support"), Some("s2-support"), None, Some("s2-message")]);
        assert!(names.next("s2-i3.card").is_none());
    }

    /// The ground of a card stands behind its words, wherever the card is read.
    #[test]
    fn a_new_ground_is_read_before_the_words_on_it() {
        let [was, now] = [json!([text("s2-title", "Costs"), text("s2-i3.value", "800"), text("s2-i4.value", "270")]),
            json!([text("s2-title", "Costs"), rect("s2-i3.card"), text("s2-i3.value", "800"), rect("s2-i4.card"), text("s2-i4.value", "270"), rect("s2-i4.to.i5"), text("s2-i5.value", "90")])].map(|elements| slide("s2", elements));
        let order = |read: [&str; 3]| names(&was, &now, Some(&was), Layout::Columns).order(&read.map(str::to_owned)).join(" ");
        assert_eq!(order(["s2-i4.value", "s2-title", "s2-i3.value"]), "s2-i4.card s2-i4.value s2-i4.to.i5 s2-i5.value s2-title s2-i3.card s2-i3.value");
        assert_eq!(order(["s2-i3.value", "s2-i4.value", "s2-title"]), "s2-i3.card s2-i3.value s2-i4.card s2-i4.value s2-i4.to.i5 s2-i5.value s2-title");
    }
}
