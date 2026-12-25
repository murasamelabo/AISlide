//! Keeps what the file says about the look of an element in what AISlide writes anew.
//!
//! An edit of one word, one stop of a gradient or one value of a shadow makes AISlide write a whole text, gradient or shadow again, from a model that
//! has less than the file. What is missing there comes back here.
//!
//! `<a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr>` is six digits in the model (`native_color`). These digits would take its place,
//! and the color would no longer follow the theme. So it gets the form back that it has in the file, at the place where it stood: the fill of a cell by
//! its row and its column, the stop of a gradient by its position, and the color of words with these words, which an edit may move, join or split. The
//! same digits at another place are a color of their own: somebody may have chosen them there. The fill of a cell can also stay where it is while the words
//! move, as in a table where every other row has one.
//!
//! The model has the colors and the direction of a gradient, and not whether it turns with its shape or fits its angle to it. It has the size, the
//! distance and the color of a shadow, and not that it is slanted. A gradient that runs another way after the edit is the one of AISlide, and so is a
//! shadow of which more than one value is another: somebody took the old one off, say, and set one again.

use crate::{native::{A, P, child}, native_color::{self, Palette}, table_origins::{Places, table_cells}, text_origins, text_styles::percentage, Result};
use roxmltree::Node;
use std::ops::Range;

type Edits = Vec<(Range<usize>, String)>;

/// Gives `written`, which AISlide made from the changed model, what `original` says about its look, the same element in the file. `places` tells where the
/// rows and the columns of a table are now.
pub(crate) fn keep(original: Node<'_, '_>, mut written: String, places: &Places) -> Result<String> {
    // What is in a group comes here on its own.
    let own = |element| if original.has_tag_name((P, "grpSp")) { child(element, P, "grpSpPr") } else { Some(element) };
    let says_more = |node| native_color::is_changed(node) || ["gradFill", "outerShdw", "reflection"].iter().any(|name| node.has_tag_name((A, *name)));
    let Some(old) = own(original).filter(|old| Palette::scoped().is_some() && old.descendants().any(says_more)) else { return Ok(written) };
    let mut edits = Edits::new();
    {
        let document = crate::pptx::parse(&written)?;
        if let Some(new) = own(document.root_element()) {
            beside(old, new, places, &mut edits);
            line_of_style(old, new, &mut edits);
        }
    }
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    for (range, form) in edits.into_iter().rev() { written.replace_range(range, &form); }
    Ok(written)
}

/// The form of the color below `old`, where that is a changed color of the theme that shows the same as `digits`, which AISlide wrote.
fn form(old: Node<'_, '_>, digits: Node<'_, '_>) -> Option<String> {
    // Some places, such as a stop of a gradient, say of every color how opaque it is.
    let opacity = child(digits, A, "alpha").map_or(Some(100_000), |node| percentage(node, "val"))?;
    let same = |paint: &native_color::Paint| digits.attribute("val") == Some(paint.value().as_str()) && (paint.alpha * 100_000.0).round() as i64 == opacity;
    native_color::changed(old).filter(|(paint, _)| same(paint)).map(|(_, form)| form)
}

fn same_color(old: Node<'_, '_>, new: Node<'_, '_>, edits: &mut Edits) {
    if let Some(digits) = child(new, A, "srgbClr") { edits.extend(form(old, digits).map(|form| (digits.range(), form))); }
}

/// Goes through `new` with what stands at the same place in the file.
fn beside(old: Node<'_, '_>, new: Node<'_, '_>, places: &Places, edits: &mut Edits) {
    same_color(old, new, edits);
    unread(old, new, edits);
    let text = new.tag_name().name() == "txBody";
    for part in new.children().filter(|node| node.is_element() && !(text && node.has_tag_name((A, "p")))) {
        if let Some(other) = counterpart(old, part, places) { beside(other, part, places, edits); }
    }
    if text { words(old, new, edits); }
    if new.has_tag_name((A, "tbl")) { fills_that_stayed(old, new, places, edits); }
}

/// The fills that a table of the same size shows where it had them before, though the words there are new or came from a cell with another one.
fn fills_that_stayed(old: Node<'_, '_>, new: Node<'_, '_>, places: &Places, edits: &mut Edits) {
    let Places::Moved { origins: [rows, columns], .. } = places else { return };
    let (was, now) = (table_cells(old), table_cells(new));
    if [&was, &now].map(|cells| cells.iter().map(Vec::len).collect::<Vec<_>>()) != [vec![columns.len(); rows.len()], vec![columns.len(); rows.len()]] { return; }
    fn fill<'a>(cell: Node<'a, '_>) -> Option<Node<'a, 'a>> { child(cell, A, "tcPr").and_then(|look| child(look, A, "solidFill")) }
    let shown = |fill: Node<'_, '_>| native_color::read(fill).map(|paint| (paint.value(), (paint.alpha * 100_000.0).round() as i64));
    for (row, from) in rows.iter().enumerate() {
        for (column, across) in columns.iter().enumerate() {
            let (Some(before), Some(after)) = (fill(was[row][column]), fill(now[row][column])) else { continue };
            let brought = from.zip(*across).and_then(|(row, column)| fill(was[row][column])).and_then(shown);
            if brought != shown(after) { same_color(before, after, edits); }
        }
    }
}

/// Gives a gradient, a shadow or a reflection what the file says about it and the model does not have.
fn unread(old: Node<'_, '_>, new: Node<'_, '_>, edits: &mut Edits) {
    if new.tag_name().namespace() != Some(A) { return; }
    // The attributes that the model has, each with its value where it is missing.
    let known: &[(&str, i64)] = match new.tag_name().name() {
        "gradFill" if crate::shape_style::run_alike(old, new) => &[],
        "outerShdw" => &[("blurRad", 0), ("dist", 0), ("dir", 0)],
        "reflection" => &[("blurRad", 0), ("stA", 100_000), ("endA", 0), ("endPos", 100_000), ("dist", 0)],
        _ => return,
    };
    let value = |node: Node<'_, '_>, (name, missing): &(&str, i64)| percentage(node, name).unwrap_or(*missing);
    let paint = |node: Node<'_, '_>| native_color::read(node).map(|paint| (paint.value(), (paint.alpha * 100_000.0).round() as i64));
    let others = known.iter().filter(|known| value(old, known) != value(new, known)).count() + usize::from(!known.is_empty() && paint(old) != paint(new));
    if others > 1 { return; }
    let known: Vec<_> = known.iter().map(|(name, _)| *name).collect();
    let mut own = attributes(old, &known);
    for attribute in new.attributes().filter(|attribute| !known.contains(&attribute.name())) { edits.push((attribute.range(), std::mem::take(&mut own))); }
    fn way<'a, 'input>(gradient: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> { gradient.children().filter(|node| ["lin", "path", "tileRect"].iter().any(|name| node.has_tag_name((A, *name)))) }
    let mut own: String = way(old).map(copied).collect();
    for node in way(new) { edits.push((node.range(), std::mem::take(&mut own))); }
}

/// The attributes of an element but for those with one of the names `but`.
fn attributes(node: Node<'_, '_>, but: &[&str]) -> String {
    node.attributes().filter(|attribute| attribute.namespace().is_none() && !but.contains(&attribute.name())).map(|attribute| format!(" {}=\"{}\"", attribute.name(), quick_xml::escape::escape(attribute.value()))).collect()
}

/// An element that has only attributes and elements like it.
fn copied(node: Node<'_, '_>) -> String {
    let name = node.tag_name().name();
    format!("<a:{name}{}>{}</a:{name}>", attributes(node, &[]), node.children().filter(|node| node.is_element()).map(copied).collect::<String>())
}

/// What stands below `old` where `part` stands below its parent: of the elements with its name the one with the same number. The rows and the columns of a
/// table are known by their `places`.
fn counterpart<'a>(old: Node<'a, '_>, part: Node<'_, '_>, places: &Places) -> Option<Node<'a, 'a>> {
    let named = |node: &Node<'_, '_>| node.is_element() && node.tag_name() == part.tag_name();
    let before = || part.prev_siblings().skip(1).filter(named);
    if let Places::Moved { origins: [rows, columns], .. } = places {
        for (name, origins) in [("tr", rows), ("tc", columns)] {
            if part.has_tag_name((A, name)) { return origins.get(before().count()).copied().flatten().and_then(|origin| old.children().filter(named).nth(origin)); }
        }
    }
    if part.has_tag_name((A, "gs")) {
        // A stop of a gradient says where it stands. One that was moved still has its number, unless others came or went.
        let there = |node: &Node<'_, '_>| percentage(*node, "pos") == percentage(part, "pos");
        if let Some(stop) = old.children().filter(named).filter(there).nth(before().filter(there).count()) { return Some(stop); }
        if old.children().filter(named).count() != before().count() + part.next_siblings().filter(named).count() { return None; }
    }
    old.children().filter(named).nth(before().count())
}

/// A line that states no color has that of the style of its shape. The style goes where an element is written as a whole, as a connector is
/// that gets a route of its own.
fn line_of_style(old: Node<'_, '_>, new: Node<'_, '_>, edits: &mut Edits) {
    let Some(reference) = child(old, P, "style").and_then(|style| child(style, A, "lnRef")) else { return };
    let own = child(old, P, "spPr").and_then(|properties| child(properties, A, "ln"));
    if own.is_some_and(|line| ["noFill", "solidFill", "gradFill", "pattFill"].iter().any(|name| child(line, A, name).is_some())) { return; }
    let line = child(new, P, "spPr").and_then(|properties| child(properties, A, "ln"));
    if let Some(fill) = line.and_then(|line| child(line, A, "solidFill")) { same_color(reference, fill, edits); }
}

/// What says how a line of a text or a run of it looks: its own properties, and those around it, nearest first.
struct Place<'a> { own: Option<Node<'a, 'a>>, around: Vec<Node<'a, 'a>> }

impl<'a> Place<'a> {
    fn stated(&self, name: &str) -> Option<Node<'a, 'a>> { self.own.iter().chain(&self.around).find_map(|node| child(*node, A, name)) }
}

struct Line<'a> { place: Place<'a>, runs: Vec<(Place<'a>, String)> }

impl Line<'_> {
    fn text(&self) -> String { self.runs.iter().map(|(_, text)| text.as_str()).collect() }

    /// Its characters with the colors that they show.
    fn colors(&self) -> Vec<(char, Option<String>)> {
        self.runs.iter().flat_map(|(place, text)| {
            let color = place.stated("solidFill").and_then(native_color::read).map(|paint| paint.value());
            text.chars().map(move |character| (character, color.clone()))
        }).collect()
    }
}

fn lines<'a>(body: Node<'a, '_>) -> Vec<Line<'a>> {
    let list = child(body, A, "lstStyle");
    body.children().filter(|node| node.has_tag_name((A, "p"))).map(|paragraph| {
        let own = child(paragraph, A, "pPr");
        let level = own.and_then(|node| node.attribute("lvl")).and_then(|level| level.parse::<u8>().ok()).unwrap_or(0).min(8);
        let around: Vec<_> = list.and_then(|list| child(list, A, &format!("lvl{}pPr", level + 1))).into_iter().collect();
        let defaults: Vec<_> = own.iter().chain(&around).filter_map(|node| child(*node, A, "defRPr")).collect();
        let run = |own, text| (Place { own, around: defaults.clone() }, text);
        let mut runs: Vec<_> = paragraph.children().filter(|node| ["r", "fld", "br"].iter().any(|name| node.has_tag_name((A, *name)))).map(|node| {
            let words = if node.has_tag_name((A, "br")) { "\n".into() } else { node.children().filter(|node| node.has_tag_name((A, "t"))).filter_map(|node| node.text()).collect() };
            run(child(node, A, "rPr"), words)
        }).collect();
        // An empty line has the look of its end.
        if runs.is_empty() { runs.push(run(child(paragraph, A, "endParaRPr"), String::new())); }
        Line { place: Place { own, around }, runs }
    }).collect()
}

/// Words take their color along: a line that moved, and a run that was split or joined with another, are known by their characters.
fn words(old: Node<'_, '_>, new: Node<'_, '_>, edits: &mut Edits) {
    let (old, new) = (lines(old), lines(new));
    if old.is_empty() { return; }
    let [was, now] = [&old, &new].map(|lines| lines.iter().map(Line::text).collect::<Vec<_>>());
    let [had, has] = [&old, &new].map(|lines| lines.iter().map(Line::colors).collect::<Vec<_>>());
    for (line, source) in new.iter().zip(text_origins::paragraphs(&was, &now, |old, new| had[old] == has[new])) {
        let before = &old[source.old];
        if let (Some(mark), Some(next)) = (before.place.stated("buClr"), line.place.own.and_then(|own| child(own, A, "buClr"))) { same_color(mark, next, edits); }
        let [old_runs, new_runs] = [before, line].map(|line| line.runs.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>());
        let mut origins = text_origins::characters(&old_runs, &vec![String::new(); old_runs.len()], &new_runs).into_iter();
        for (number, (place, text)) in line.runs.iter().enumerate() {
            let mut from: Vec<_> = origins.by_ref().take(text.chars().count()).map(|origin| origin.run).collect();
            from.dedup();
            // A run without words is known by its number.
            if from.is_empty() { from.push(number.min(old_runs.len() - 1)); }
            for name in ["solidFill", "highlight"] {
                let Some(digits) = place.own.and_then(|own| child(own, A, name)).and_then(|place| child(place, A, "srgbClr")) else { continue };
                // All that a joined run is made of has to have had this color.
                let forms: Option<Vec<_>> = from.iter().map(|run| before.runs[*run].0.stated(name).and_then(|place| form(place, digits))).collect();
                edits.extend(forms.into_iter().flatten().next().map(|form| (digits.range(), form)));
            }
        }
    }
}
