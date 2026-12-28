//! Finds where the rows and the columns of an edited table come from.
//!
//! The deck has a table as it is after an edit, and not what the edit did. The file has more for some cells than the model: words that are struck
//! through, a link, a picture as the fill. That belongs to the words. So a row is found again by its words, wherever it stands after the edit. Two rows
//! can look the same in the deck and not in the file, and when one of them goes, nobody can tell which. A changed color of the theme in one of them and
//! its digits in the other are such a difference (`kept_look`).

use crate::{model::Element, native::{A, child}, native_color, native_save::xml_value_with_hyperlinks, table_format::{CellStyle, TableFormat}};
use roxmltree::Node;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The old number of each row or each column, and `None` for a new one.
pub(crate) type Origins = Vec<Option<usize>>;

/// Where the rows and the columns of an edited table come from.
pub(crate) enum Places {
    /// All of them are where they were, though their words may be others.
    Still,
    /// The origins of the rows and those of the columns. `apart` tells that something in the file would get to other words if these were written cell by cell,
    /// and `recolored` that a color which stays the same to the eye would follow the theme then, or no longer do so.
    Moved { origins: [Origins; 2], apart: bool, recolored: bool },
    /// The file has something for a row or a column, and it cannot be told where that one is now, or whether it is still there.
    Unclear,
}

/// The words of a cell and their look in the model.
type Cell<'a> = (&'a str, CellStyle);
/// The cells of a row or of a column.
type Line<'a, 'b> = Vec<&'b Cell<'a>>;

impl Places {
    /// `shape` is the frame of the table in the file, and `old` and `new` are the table before and after the edit.
    pub(crate) fn of(shape: Node<'_, '_>, old: &Element, new: &Element) -> Self {
        fn cells<'a>(rows: &'a [Vec<String>], format: &TableFormat) -> Vec<Vec<Cell<'a>>> {
            rows.iter().enumerate().map(|(row, texts)| texts.iter().enumerate().map(|(column, text)| (text.as_str(), format.cell_style(row, column).without_single_lines())).collect()).collect()
        }
        let (Element::Table { rows, format, .. }, Element::Table { rows: next_rows, format: next_format, .. }) = (old, new) else { return Self::Still };
        let Some(table) = shape.descendants().find(|node| node.has_tag_name((A, "tbl"))) else { return Self::Still };
        let (height, width, next_width) = (rows.len(), rows[0].len(), next_rows[0].len());
        let marks: Vec<Vec<Value>> = table_cells(table).into_iter().map(|row| row.into_iter().map(marks).collect()).collect();
        if marks.len() != height || marks.iter().any(|row| row.len() != width) { return Self::Still; }
        let tints: Vec<Vec<Tints>> = table_cells(table).into_iter().map(|row| row.into_iter().map(tints).collect()).collect();
        let (was, now) = (cells(rows, format), cells(next_rows, next_format));
        let still = |count: usize| (0..count).map(Some).collect::<Origins>();
        let [lines, next_lines] = [&was, &now].map(|cells| cells.iter().map(|row| row.iter().collect()).collect::<Vec<Line>>());
        let own: Vec<Vec<&Tints>> = tints.iter().map(|row| row.iter().collect()).collect();
        let Some(rows) = origins(&lines, &next_lines, &marks.iter().map(|row| together(row.iter())).collect::<Vec<_>>(), &own) else { return Self::Unclear };
        // Columns are compared in the rows that are there before the edit and after it.
        let there: Vec<_> = rows.iter().enumerate().filter_map(|(new, old)| old.map(|old| (old, new))).collect();
        let lines: Vec<Line> = (0..width).map(|column| there.iter().map(|(row, _)| &was[*row][column]).collect()).collect();
        let next_lines: Vec<Line> = (0..next_width).map(|column| there.iter().map(|(_, row)| &now[*row][column]).collect()).collect();
        let below = |column: usize| together(there.iter().map(|(row, _)| &marks[*row][column]));
        let own: Vec<Vec<&Tints>> = (0..width).map(|column| there.iter().map(|(row, _)| &tints[*row][column]).collect()).collect();
        let Some(columns) = origins(&lines, &next_lines, &(0..width).map(below).collect::<Vec<_>>(), &own) else { return Self::Unclear };
        if rows == still(height) && columns == still(width) { return Self::Still; }
        // A new cell has nothing of its own yet.
        let mark = |cell: Option<(usize, usize)>| cell.and_then(|(row, column)| marks.get(row)?.get(column)).unwrap_or(&Value::Null);
        let cells: Vec<_> = rows.iter().enumerate().flat_map(|(row, from)| columns.iter().enumerate().map(move |(column, across)| (from.zip(*across), (row, column)))).collect();
        let apart = cells.iter().any(|(from, place)| mark(*from) != mark(Some(*place)));
        // The look and the tints of a cell of the file.
        let there = |(row, column): (usize, usize)| Some((&was.get(row)?.get(column)?.1, tints.get(row)?.get(column)?));
        let recolored = cells.iter().any(|(from, place)| {
            let (Some((old, own)), Some((before, other)), next) = (from.and_then(there), there(*place), &now[place.0][place.1].1) else { return false };
            let one = |color: &dyn Fn(&CellStyle) -> bool| color(old) && color(before);
            one(&|look| look.fill == next.fill) && own.fill != other.fill || one(&|look| inks(look) == inks(next)) && own.inks != other.inks
        });
        Self::Moved { origins: [rows, columns], apart, recolored }
    }
}

/// Whether the file has something for a cell that the model does not have and that belongs to its words.
pub(crate) fn marked(table: Node<'_, '_>) -> bool { table_cells(table).into_iter().flatten().any(|cell| !marks(cell).is_null()) }

/// The cells of a table, row by row.
pub(crate) fn table_cells<'node, 'input>(table: Node<'node, 'input>) -> Vec<Vec<Node<'node, 'input>>> {
    let named = |node: Node<'node, 'input>, name: &'static str| node.children().filter(move |node| node.has_tag_name((A, name)));
    named(table, "tr").map(|row| named(row, "tc").collect()).collect()
}

/// What two lines have in common. Two empty cells are the same, but say nothing.
struct Likeness {
    /// How many cells have the same words, and how many of these the same look as well.
    words: usize, looks: usize,
    /// How many cells have other words.
    others: usize,
    /// All cells are the same, words and look.
    whole: bool,
}

/// The cells of two lines that have the same words. Lines of another length are compared in their order.
fn pairs(old: &Line, new: &Line) -> Vec<(usize, usize)> {
    let value = |left: usize, right: usize| if old[left].0 == new[right].0 { 2 + u32::from(old[left].1 == new[right].1) } else { 0 };
    if old.len() == new.len() { (0..old.len()).filter(|place| value(*place, *place) > 0).map(|place| (place, place)).collect() } else { Pairing::of([old.len(), new.len()], value).first() }
}

impl Likeness {
    /// All of the shorter line has to be in the longer one, where they are of another length.
    fn of(old: &Line, new: &Line) -> Self {
        let (length, pairs) = (old.len().min(new.len()), pairs(old, new));
        let same_look = |(left, right): &(usize, usize)| old[*left].1 == new[*right].1;
        let words = pairs.iter().filter(|(left, _)| !old[*left].0.is_empty());
        Self { words: words.clone().count(), looks: words.filter(|pair| same_look(pair)).count(), others: length - pairs.len(), whole: pairs.len() == length && pairs.iter().all(same_look) }
    }
}

fn letters(words: &str) -> impl Iterator<Item = char> + '_ { words.chars().filter(|letter| letter.is_alphabetic()) }

/// With how many cells two lines begin that have the same letters. Numbers do not count: they are often the rank of a row, and stay when rows change their
/// places.
fn beginning(line: &Line, other: &Line) -> usize { line.iter().zip(other).take_while(|(cell, other)| letters(cell.0).eq(letters(other.0))).count() }

fn together<'a>(marks: impl Iterator<Item = &'a Value> + Clone) -> Value {
    if marks.clone().all(Value::is_null) { Value::Null } else { marks.cloned().collect() }
}

/// What can be seen of a cell in the file and is not in the model: what its words have, each with its place in the text, and a fill that is no color.
/// Null where that is nothing. The lines of a cell are not among it. They mostly belong to the place, such as those of a frame around the table.
fn marks(cell: Node<'_, '_>) -> Value {
    let words = through(cell, of_words);
    let properties = child(cell, A, "tcPr");
    let fills = properties.iter().flat_map(|node| node.children()).filter(|node| ["gradFill", "blipFill", "pattFill", "grpFill"].iter().any(|name| node.has_tag_name((A, *name)))).map(|node| xml_value_with_hyperlinks(node, false));
    let turned = properties.and_then(|node| node.attribute("vert")).filter(|value| *value != "horz").map(|value| json!(value));
    let look: Vec<_> = fills.chain(turned).collect();
    if words.is_empty() && look.is_empty() { Value::Null } else { json!([words, look]) }
}

/// What `own` finds in the properties of the runs of a cell, each time with the words that have it and their place in the text.
fn through(cell: Node<'_, '_>, own: impl Fn(Node<'_, '_>) -> Vec<Value>) -> Vec<(usize, String, Vec<Value>)> {
    let (mut words, mut at): (Vec<(usize, String, Vec<Value>)>, _) = (Vec::new(), 0);
    for node in cell.descendants().filter(|node| ["p", "r", "fld", "br"].iter().any(|name| node.has_tag_name((A, *name)))) {
        // Each paragraph and each line break is one character.
        let text = child(node, A, "t").and_then(|node| node.text()).unwrap_or_default();
        if let Some(own) = child(node, A, "rPr").map(&own).filter(|own| !own.is_empty() && !text.is_empty()) {
            match words.last_mut().filter(|(start, before, found)| start + before.len() == at && *found == own) {
                Some((_, before, _)) => before.push_str(text),
                None => words.push((at, text.to_owned(), own)),
            }
        }
        at += if node.has_tag_name((A, "p")) || node.has_tag_name((A, "br")) { 1 } else { text.len() };
    }
    words
}

/// The changed colors of the theme in a cell of the file: that of its fill, those of its words with their places, and the latter without the words. The
/// model has the digits of such a color, as if somebody had chosen these.
struct Tints { fill: Value, words: Value, inks: Value }

fn tints(cell: Node<'_, '_>) -> Tints {
    let form = |place: Node<'_, '_>| native_color::changed(place).filter(|(paint, _)| paint.alpha == 1.0).map(|(_, form)| form);
    let words = through(cell, |properties| ["solidFill", "highlight"].into_iter().filter_map(|name| child(properties, A, name).and_then(form).map(|form| json!([name, form]))).collect());
    let inks: BTreeSet<String> = words.iter().flat_map(|(_, _, own)| own).map(Value::to_string).collect();
    Tints { fill: json!(child(cell, A, "tcPr").and_then(|node| child(node, A, "solidFill")).and_then(form)), words: json!(words), inks: json!(inks) }
}

/// The colors that the model has for the words of a cell.
fn inks(look: &CellStyle) -> BTreeSet<&str> {
    let runs = look.text_format.iter().flat_map(|format| &format.paragraphs).flat_map(|paragraph| &paragraph.runs).map(|run| &run.style);
    look.text_style.iter().chain(runs).flat_map(|style| [&style.color, &style.highlight]).filter_map(|color| color.as_deref()).collect()
}

/// What the properties of a run say that the model does not have. PowerPoint also states much that changes nothing, such as `strike="noStrike"`.
fn of_words(properties: Node<'_, '_>) -> Vec<Value> {
    let stated = |name: &str, plain: &[&str]| properties.attribute(name).filter(|value| !plain.contains(value)).map(|value| json!([name, value]));
    let attributes = [("strike", &["noStrike"][..]), ("cap", &["none"]), ("spc", &["0"]), ("normalizeH", &["0", "false"]), ("u", &["none", "sng"])].into_iter().filter_map(|(name, plain)| stated(name, plain));
    let filled = |node: Node<'_, '_>| node.children().any(|node| ["solidFill", "gradFill", "pattFill"].iter().any(|name| node.has_tag_name((A, *name))));
    let seen = |node: &Node<'_, '_>| node.tag_name().namespace() == Some(A) && match node.tag_name().name() {
        "ln" => filled(*node),
        "effectLst" | "effectDag" => node.children().any(|node| node.is_element()),
        "noFill" | "gradFill" | "blipFill" | "pattFill" | "uLn" | "uFill" | "sym" | "hlinkClick" | "hlinkMouseOver" => true,
        _ => false,
    };
    attributes.chain(properties.children().filter(seen).map(|node| xml_value_with_hyperlinks(node, false))).collect()
}

/// Finds the rows or the columns of a table again. `marks` is what the file says about each old one, and `tints` how it writes the colors of its cells.
///
/// One that is the same in all its cells is found wherever it is. The others are known by what they still have in common with an old one, first of all by
/// their name, which is the heading of a column. What is left belongs together where it is between the same neighbours: those of the lines found so far
/// that have kept their order, as many as can be, and of two ways to do so the one in which more cells keep their look. There is no answer where all this
/// could be done in another way as well, and something in the file would get to another line then.
fn origins(old: &[Line], new: &[Line], marks: &[Value], tints: &[Vec<&Tints>]) -> Option<Origins> {
    let size = [old.len(), new.len()];
    let like: Vec<Vec<_>> = old.iter().map(|line| new.iter().map(|other| Likeness::of(line, other)).collect()).collect();
    let same = |left: usize, right: usize| like[left][right].whole;
    let whole = Pairing::of(size, |left, right| u32::from(same(left, right)));
    let mut origins: Origins = vec![None; new.len()];
    for (left, right) in whole.first() { origins[right] = Some(left); }
    for right in 0..new.len() {
        if origins[right].is_none() { origins[right] = (0..old.len()).find(|left| same(*left, right) && !origins.contains(&Some(*left))); }
    }
    // Nothing moved unless more of them are found elsewhere than in their places.
    let in_place: Origins = (0..new.len()).map(|place| (place < old.len() && same(place, place)).then_some(place)).collect();
    let settled = old.len() == new.len() && in_place.iter().flatten().count() == origins.iter().flatten().count();
    if settled { origins = in_place; }
    let exact: Vec<_> = origins.iter().map(Option::is_some).collect();
    // The name of a line is what it begins with, up to the letters that no other one has there.
    let names: Vec<_> = (0..old.len()).map(|line| {
        let shared = (0..old.len()).filter(|other| *other != line).map(|other| beginning(&old[line], &old[other])).max().unwrap_or(0);
        (shared..old[line].len()).find(|cell| letters(old[line][*cell].0).next().is_some())
    }).collect();
    let named = |left: usize, right: usize| names[left].is_some_and(|name| {
        let mut those = (0..new.len()).filter(|right| beginning(&old[left], &new[*right]) > name && old[left][name].0 == new[*right][name].0);
        those.next() == Some(right) && those.next().is_none()
    });
    // More than half of the words are the same, and neither line has as many in common with another one.
    let most = |left: usize, right: usize| {
        let words = like[left][right].words;
        words > like[left][right].others && (0..old.len()).all(|other| other == left || like[other][right].words < words) && (0..new.len()).all(|other| other == right || like[left][other].words < words)
    };
    let mut find = |known: &dyn Fn(usize, usize) -> bool| for left in 0..old.len() { for right in 0..new.len() {
        if origins[right].is_none() && !origins.contains(&Some(left)) && known(left, right) { origins[right] = Some(left); }
    } };
    if settled { find(&|left, right| left == right && most(left, right)); }
    find(&named);
    find(&most);
    let settled = settled && origins.iter().enumerate().all(|(place, origin)| origin.is_none_or(|origin| origin == place));
    let anchors = Pairing::of(size, |left, right| u32::from(origins[right] == Some(left))).first();
    let between = |left: usize, right: usize| anchors.iter().all(|(old, new)| (*old < left) == (*new < right));
    let free: Vec<_> = (0..old.len()).filter(|left| !origins.contains(&Some(*left))).collect();
    let bare: Vec<_> = (0..new.len()).filter(|right| origins[*right].is_none()).collect();
    let near = |left: usize, right: usize| (10 * (2 * like[left][right].words + like[left][right].looks) + 1) as u32;
    let rest = Pairing::of(size, |left, right| if free.contains(&left) && bare.contains(&right) && between(left, right) { near(left, right) } else { 0 });
    let still = settled && bare.iter().map(|place| near(*place, *place)).sum::<u32>() == rest.total();
    // The same, with the cells that keep their look behind all that the words say.
    let looks = |left: usize, right: usize| old[left].iter().zip(&new[right]).filter(|(cell, other)| cell.1 == other.1).count();
    let most_looks = old.iter().map(Vec::len).sum::<usize>() + 1;
    let alike = Pairing::of(size, |left, right| if rest.value[rest.at(left, right)] == 0 { 0 } else { rest.value[rest.at(left, right)] * most_looks as u32 + looks(left, right) as u32 });
    for (left, right) in if still { bare.iter().map(|place| (*place, *place)).collect() } else { alike.first() } { origins[right] = Some(left); }
    // Whether all old lines that a new one may come from write a color in the same way, as far as they show the one that it has. Else it could get the color
    // of the theme from a line that is gone, or lose its own. It does not matter that the new line may be one that was added: such a one has digits.
    let one_way = |from: &[usize], right: usize, twins: bool| {
        let mut ways: BTreeMap<(usize, usize), &Value> = BTreeMap::new();
        from.iter().all(|left| {
            let (line, next) = (&old[*left], &new[right]);
            let cells = if line.len() == next.len() { (0..line.len()).map(|place| (place, place)).collect() } else { pairs(line, next) };
            cells.into_iter().all(|(cell, place)| {
                let (was, now, own) = (&line[cell].1, &next[place].1, tints[*left][cell]);
                let colors = [(was.fill == now.fill, &own.fill), (inks(was) == inks(now), if twins { &own.words } else { &own.inks })];
                colors.into_iter().enumerate().all(|(color, (shown, way))| !shown || *ways.entry((place, color)).or_insert(way) == way)
            })
        })
    };
    // What the file has for the one that each new one may come from. It has nothing for one that may be new.
    let sure = |right: usize| {
        let twins: Vec<_> = (0..old.len()).filter(|left| same(*left, right)).collect();
        if twins.is_empty() && !bare.contains(&right) { return true; }
        let pairing = if twins.is_empty() { &rest } else { &whole };
        let from: Vec<_> = (0..old.len()).filter(|left| pairing.has(*left, right) || pairing.leaves(right) && twins.contains(left)).collect();
        let added = match twins.first() { Some(twin) => (0..new.len()).filter(|right| same(*twin, *right)).count() > twins.len(), None => rest.leaves(right) };
        let mut said: Vec<_> = from.iter().map(|left| &marks[*left]).collect();
        if added { said.push(&Value::Null); }
        let likely: Vec<_> = from.into_iter().filter(|left| !twins.is_empty() || alike.has(*left, right)).collect();
        said.windows(2).all(|pair| pair[0] == pair[1]) && one_way(&likely, right, !twins.is_empty())
    };
    // Whether half of the words of an old line, or more, are in a new one that did not get it.
    let elsewhere = |left: usize| {
        let place = origins.iter().position(|origin| *origin == Some(left));
        let here = place.map_or(0, |place| like[left][place].words);
        (0..new.len()).filter(|right| Some(*right) != place && !exact[*right]).any(|right| {
            let Likeness { words, others, .. } = like[left][right];
            words > here && words >= others && (0..old.len()).all(|other| other == left || like[other][right].words < words)
        })
    };
    ((still || (0..new.len()).all(sure)) && !free.iter().any(|left| !marks[*left].is_null() && elsewhere(*left))).then_some(origins)
}

/// The best ways to pair the members of two rows in their order. A pair has a value, or 0 where the two are none.
struct Pairing { size: [usize; 2], value: Vec<u32>, before: Vec<u32>, behind: Vec<u32> }

impl Pairing {
    fn of([old, new]: [usize; 2], value: impl Fn(usize, usize) -> u32) -> Self {
        let empty = vec![0; (old + 1) * (new + 1)];
        let mut pairing = Self { size: [old, new], value: empty.clone(), before: empty.clone(), behind: empty };
        for left in 0..old {
            for right in 0..new {
                let (here, next) = (pairing.at(left, right), pairing.at(left + 1, right + 1));
                pairing.value[here] = value(left, right);
                pairing.before[next] = (pairing.before[here] + pairing.value[here]).max(pairing.before[pairing.at(left, right + 1)]).max(pairing.before[pairing.at(left + 1, right)]);
            }
        }
        for left in (0..old).rev() {
            for right in (0..new).rev() {
                let (here, next) = (pairing.at(left, right), pairing.at(left + 1, right + 1));
                pairing.behind[here] = (pairing.behind[next] + pairing.value[here]).max(pairing.behind[pairing.at(left + 1, right)]).max(pairing.behind[pairing.at(left, right + 1)]);
            }
        }
        pairing
    }

    fn at(&self, left: usize, right: usize) -> usize { left * (self.size[1] + 1) + right }

    fn total(&self) -> u32 { self.behind[0] }

    /// Whether one of the best ways has this pair.
    fn has(&self, left: usize, right: usize) -> bool {
        let here = self.at(left, right);
        self.value[here] > 0 && self.before[here] + self.value[here] + self.behind[self.at(left + 1, right + 1)] == self.total()
    }

    /// Whether one of the best ways leaves this new member alone.
    fn leaves(&self, right: usize) -> bool { (0..=self.size[0]).any(|left| self.before[self.at(left, right)] + self.behind[self.at(left, right + 1)] == self.total()) }

    /// The one of the best ways that takes each member as early as it can.
    fn first(&self) -> Vec<(usize, usize)> {
        let (mut left, mut right, mut result) = (0, 0, Vec::new());
        while left < self.size[0] && right < self.size[1] {
            let here = self.at(left, right);
            if self.value[here] > 0 && self.value[here] + self.behind[self.at(left + 1, right + 1)] == self.behind[here] { result.push((left, right)); left += 1; right += 1; }
            else if self.behind[self.at(left + 1, right)] == self.behind[here] { left += 1; } else { right += 1; }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Finds rows again. Their cells are the letters of a word. A capital one is the same letter with another look, a dash is an empty cell, and a star
    /// behind the word is a mark in the file. With a plus behind the word the file has a changed color of the theme for the look of the capital letters.
    fn found(old: &str, new: &str) -> Option<String> {
        let cell = |letter: char| (if letter == '-' { String::new() } else { letter.to_lowercase().to_string() }, CellStyle { fill: letter.is_uppercase().then(|| "FFCC00".into()), ..Default::default() });
        let cells = |rows: &str| rows.split(' ').map(|row| row.trim_end_matches(['*', '+']).chars().map(cell).collect::<Vec<_>>()).collect::<Vec<_>>();
        let [was, now] = [cells(old), cells(new)];
        let [was, now] = [&was, &now].map(|rows| rows.iter().map(|row| row.iter().map(|(words, look)| (words.as_str(), look.clone())).collect::<Vec<_>>()).collect::<Vec<_>>());
        let [was, now] = [&was, &now].map(|rows| rows.iter().map(|row| row.iter().collect()).collect::<Vec<Line>>());
        let marks: Vec<_> = old.split(' ').map(|row| if row.ends_with('*') { json!("*") } else { Value::Null }).collect();
        let tint = |row: &str, letter: char| Tints { fill: json!((row.ends_with('+') && letter.is_uppercase()).then_some("accent1")), words: json!([]), inks: json!([]) };
        let tints: Vec<Vec<_>> = old.split(' ').map(|row| row.trim_end_matches(['*', '+']).chars().map(|letter| tint(row, letter)).collect()).collect();
        origins(&was, &now, &marks, &tints.iter().map(|row| row.iter().collect()).collect::<Vec<_>>()).map(|origins| origins.into_iter().map(|origin| origin.map_or("new".into(), |origin| origin.to_string())).collect::<Vec<_>>().join(" "))
    }

    #[test]
    fn rows_are_found_by_their_words() {
        for (old, new, expected) in [
            // One goes, comes, or both.
            ("ab cd* ef", "ab cd", "0 1"), ("ab cd* ef", "cd ef", "1 2"), ("ab cd*", "ab xy cd", "0 new 1"), ("ab cd* ef gh", "ab ef gh xy", "0 2 3 new"),
            // The rows change their places.
            ("ab cd* ef", "cd ef ab", "1 2 0"), ("ab cd*", "cd ab", "1 0"), ("ab cd* ef", "ef cd ab", "2 1 0"),
            // Other words in a row do not move it, nor does a row that gets the words of another one.
            ("ab cd* ef", "ab xy ef", "0 1 2"), ("ab* cd ef", "xx yy zz", "0 1 2"), ("ab cd* ef", "cd cd ef", "0 1 2"), ("ab ab*", "ab xy", "0 1"),
            // A changed row that moved up has a cell in common with the old one.
            ("ab cd ef*", "ab eg", "0 2"), ("ab cd ef*", "ab eg xy", "0 2 new"), ("ab cd*", "ab xy cz", "0 new 1"),
        ] { assert_eq!(found(old, new).as_deref(), Some(expected), "{old} -> {new}"); }
    }

    #[test]
    fn a_row_that_moved_is_found_with_other_words_as_well() {
        for (old, new, expected) in [
            // By its name, whatever else is another, and by more than half of its words.
            ("hhh abc* def ghi", "hhh def ghi axy", "0 2 3 1"), ("hhh abc* def ghi", "hhh def xbc ghi", "0 2 1 3"), ("hhh abc* def ghi", "hhh def xyc ghi", "0 2 new 3"),
            // Its number is not its name. The numbers stay when rows change their places.
            ("hhh 1ab* 2cd 3ef", "hhh 1cd 2ab 3ef", "0 2 1 3"), ("hhh 1ab* 2cd 3ef", "hhh 1cd 2ef 3ax", "0 2 3 1"),
            // Its look can be that of the place, as where every other row has a color.
            ("hhh abc DEF* ghi", "hhh def ABC ghi", "0 2 1 3"), ("hhh ABC* def ghi", "hhh abc DEF ghi", "0 1 2 3"), ("hhh xx- XX-* ghi", "hhh XX- ghi", "0 2 3"), ("hhh xx- XX-* ghi", "hhh xx- ghi", "0 1 3"),
            // Two rows exchange their names, or what is behind these. Both stay, unless they are the same otherwise.
            ("hhh a11* b22", "hhh b11 a22", "0 1 2"), ("hhh a11* b22", "hhh a22 b11", "0 1 2"), ("hhh a11* b11", "hhh b11 a11", "0 2 1"),
            // Another row that came is not the one that went.
            ("hhhh axyz* bxyz", "hhhh bxyz cxyz", "0 2 new"), ("hh a1* b1", "hh b1 c1", "0 2 new"), ("hh a1* b2", "hh b2 c3", "0 2 new"),
        ] { assert_eq!(found(old, new).as_deref(), Some(expected), "{old} -> {new}"); }
        // With another name at another place it could be either.
        for (old, new) in [("hhhh a123* b456", "hhhh b456 c129"), ("hh a1* b2", "hh b2 c1")] { assert_eq!(found(old, new), None, "{old} -> {new}"); }
    }

    #[test]
    fn it_is_not_guessed_which_row_has_the_marks() {
        for (old, new) in [
            // One of two that look the same is gone, or one came.
            ("ab cd cd*", "ab cd"), ("ab cd* cd", "ab cd"), ("ab cd* cd", "ab cd cd cd"), ("ab cd*", "ab cd cd"),
            // Two came at the place of one, or one at the place of two, and nothing tells which is the old one.
            ("ab cd* ef", "ab xy zz ef"), ("ab cd* ef gh", "ab xy gh"), ("ab* ac", "ad"), ("a- b-*", "c-"),
        ] { assert_eq!(found(old, new), None, "{old} -> {new}"); }
        // Without marks it makes no difference. The first ones stay.
        for (old, new, expected) in [("ab cd cd", "ab cd", "0 1"), ("ab cd", "ab cd cd", "0 1 new"), ("ab cd ef", "ab xy zz ef", "0 1 new 2")] { assert_eq!(found(old, new).as_deref(), Some(expected), "{old} -> {new}"); }
        // Between other neighbours there is no doubt.
        for (old, new, expected) in [("ab cd* ef cd", "ab ef cd", "0 2 3"), ("ab cd* ef cd", "ab cd ef", "0 1 2")] { assert_eq!(found(old, new).as_deref(), Some(expected), "{old} -> {new}"); }
    }

    #[test]
    fn it_is_not_guessed_which_row_has_the_color_of_the_theme() {
        for (old, new) in [
            // The other of two rows that look the same has the digits of that color.
            ("ab CD+ CD", "ab CD"), ("ab CD CD+", "ab CD"), ("ab CD+ CD", "ab CD CD CD"), ("ab Cd+ Cd", "ab Cd"),
            // One is gone, and the one that is left has other words.
            ("ab CD+ EF", "ab XY"), ("ab CD EF+ gh", "ab XY gh"),
        ] { assert_eq!(found(old, new), None, "{old} -> {new}"); }
        for (old, new, expected) in [
            // Both have it, one is somewhere else, or one was added, which has digits in any case.
            ("ab CD+ CD+", "ab CD", "0 1"), ("ab CD+ ef CD", "ab ef CD", "0 2 3"), ("ab CD+ ef", "ab CD CD ef", "0 1 new 2"), ("ab CD+ CD+", "ab CD CD CD", "0 1 2 new"),
            // Rows with other words are known by their look, as where every other row has a color. Of several ways that keep it any will do.
            ("ab CD+ ef", "ab xy", "0 2"), ("ab CD ef+", "ab xy", "0 2"), ("hh AB+ cd EF+ gh", "hh XY uv WZ", "0 1 2 3"), ("hh AB+ cd EF+ gh IJ+", "hh XY uv WZ", "0 3 4 5"), ("hh ab CD+ ef GH+", "hh uv XY wz", "0 1 2 3"),
            ("hh AB+ cd", "hh UV WX YZ", "0 1 2 new"), ("hh AB+ cd", "hh uv WX yz", "0 new 1 2"),
        ] { assert_eq!(found(old, new).as_deref(), Some(expected), "{old} -> {new}"); }
    }
}
