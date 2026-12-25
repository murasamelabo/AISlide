//! Literal text operations on scene content, not metadata, chart data, or picture descriptions.
//! Paths are relative to Deck; offsets count Unicode scalars and end is exclusive.
//! Case-insensitive matching uses per-scalar Unicode lowercase, without normalization or
//! locale-specific/full case folding. Whole words have no adjacent alphanumeric or underscore.
//! A line break inside a paragraph counts as the space that it took the place of, or as nothing in Japanese text, unless the query has one itself.
//! Matches are nonoverlapping. `search_limited` lists at most `max_matches` matches and reports whether more exist; `search` and
//! `replace` with `replace_all` return Limit instead, because an operation that acts on every match must never act on a prefix.
//! Rich text is synchronized one match at a time; dynamic field caches are searchable but protected.

use crate::{model::{Deck, Element, TextFormat, valid_text, validate_deck}, Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_MATCHES: usize = 1024;
const MAX_TEXT: usize = 8000;
const SNIPPET_SCALARS: usize = 160;

fn default_case_sensitive() -> bool { true }
fn default_max_matches() -> usize { 100 }

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchOptions {
    #[schemars(length(min = 1, max = MAX_TEXT))]
    pub query: String,
    #[serde(default = "default_case_sensitive")]
    pub case_sensitive: bool,
    #[serde(default)]
    pub whole_word: bool,
    #[serde(default)]
    pub include_notes: bool,
    #[serde(default)]
    pub include_masters: bool,
    /// The most matches to list, in document order (default 100). Further matches are not listed and `truncated` is true.
    /// `replace_text` with `replace_all` fails with a Limit error instead of replacing a prefix.
    #[serde(default = "default_max_matches")]
    #[schemars(range(min = 1, max = MAX_MATCHES))]
    pub max_matches: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextMatch {
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub expected: String,
    pub snippet: String,
}

/// The result of `search_text`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchResult {
    /// At most `max_matches` matches in document order.
    pub matches: Vec<TextMatch>,
    /// True when more matches exist than `matches` lists: raise `max_matches` (up to 1024) or narrow the query.
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OverflowPolicy {
    #[default]
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextReplacementChange {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element_id: Option<String>,
    pub is_notes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_id: Option<String>,
    pub start: usize,
    pub end: usize,
    pub before_snippet: String,
    pub after_snippet: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StalePartNotice {
    pub slide_id: String,
    pub part_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextReplaceReport {
    pub replacement_count: usize,
    pub changes: Vec<TextReplacementChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale_parts: Vec<StalePartNotice>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplaceOptions {
    pub search: SearchOptions,
    pub replacement: String,
    #[serde(default)]
    pub replace_all: bool,
    #[serde(default)]
    pub selected: Option<Vec<TextMatch>>,
    /// What to do if replacement causes TEXT_OVERFLOW on an edited element: warn (default) or error (reject atomically).
    #[serde(default)]
    pub on_overflow: OverflowPolicy,
    /// When true, matches inside managed parts are skipped instead of turning those parts stale.
    #[serde(default)]
    pub skip_managed_parts: bool,
}

struct TextField<'a> {
    path: String,
    value: &'a str,
    limit: usize,
    /// Where a line ends inside a paragraph, in characters.
    breaks: Vec<usize>,
}

fn check_options(options: &SearchOptions) -> Result<()> {
    valid_text(&options.query, MAX_TEXT)?;
    if options.query.is_empty() { return Err(Error::Invalid("literal query must not be empty".into())); }
    if !(1..=MAX_MATCHES).contains(&options.max_matches) {
        return Err(Error::Limit(format!("max_matches must be 1-{MAX_MATCHES}")));
    }
    Ok(())
}

fn element_fields<'a>(elements: &'a [Element], path: &str, fields: &mut Vec<TextField<'a>>) -> Result<()> {
    for (index, element) in elements.iter().enumerate() {
        let path = format!("{path}/{index}");
        match element {
            Element::Text { text, format, .. } | Element::Shape { text, format, .. } => {
                fields.push(TextField { path: format!("{path}/text"), value: text, limit: 4000, breaks: line_breaks(format) });
            }
            Element::Table { rows, .. } => {
                for (row_index, row) in rows.iter().enumerate() {
                    for (column, value) in row.iter().enumerate() {
                        fields.push(TextField { path: format!("{path}/rows/{row_index}/{column}"), value, limit: 200, breaks: Vec::new() });
                    }
                }
            }
            Element::Group { children, .. } => element_fields(children, &format!("{path}/children"), fields)?,
            Element::Rect { .. } | Element::Polygon { .. } | Element::Chart { .. }
            | Element::Picture { .. } | Element::Connector { .. } => {}
        }
    }
    Ok(())
}

fn text_fields<'a>(deck: &'a Deck, options: &SearchOptions) -> Result<Vec<TextField<'a>>> {
    let mut fields = Vec::new();
    for (index, slide) in deck.slides.iter().enumerate() {
        element_fields(&slide.elements, &format!("/slides/{index}/elements"), &mut fields)?;
        if options.include_notes {
            fields.push(TextField { path: format!("/slides/{index}/notes"), value: &slide.notes, limit: MAX_TEXT, breaks: Vec::new() });
        }
    }
    if let Some(design) = deck.design.as_ref().filter(|_| options.include_masters) {
        for (index, master) in design.masters.iter().enumerate() {
            element_fields(&master.elements, &format!("/design/masters/{index}/elements"), &mut fields)?;
        }
        for (index, layout) in design.layouts.iter().enumerate() {
            element_fields(&layout.elements, &format!("/design/layouts/{index}/elements"), &mut fields)?;
        }
    }
    Ok(fields)
}

fn line_breaks(format: &TextFormat) -> Vec<usize> {
    let (mut breaks, mut at) = (Vec::new(), 0);
    for (index, paragraph) in format.paragraphs.iter().enumerate() {
        if index > 0 { if paragraph.continued { breaks.push(at); } at += 1; }
        at += paragraph.runs.iter().map(|run| run.text.chars().count()).sum::<usize>();
    }
    breaks
}

fn lowercase(value: &str) -> String { value.chars().flat_map(char::to_lowercase).collect() }
fn word_character(character: char) -> bool { character.is_alphanumeric() || character == '_' }

/// Where the query stands in a text, as ranges of its characters. Nobody wrote a line break inside a paragraph as one of its words, so the query goes
/// over it. A space at the break stands in front of it, and a compound is divided behind its hyphen or slash, so the break itself is nothing. Somebody
/// may have typed one in the place of a space all the same.
fn occurrences(characters: &[char], breaks: &[usize], needle: &str, options: &SearchOptions) -> Vec<(usize, usize)> {
    if breaks.is_empty() || needle.contains('\n') { return matched(characters, needle, options, |_| None); }
    let broken = |at: usize| breaks.binary_search(&at).is_ok();
    let beside = |at: usize| [at.checked_sub(1).and_then(|before| characters.get(before)), characters.get(at + 1)].map(|character| character.copied().unwrap_or(' '));
    let bare = |at: usize| !beside(at).iter().any(|character| character.is_whitespace());
    // Between two Latin words there was one, behind a sign there may have been one, and between a Latin word and a Japanese one some authors put a
    // space and some do not. Two Japanese words have none between them.
    let latin = |at: usize| beside(at).iter().filter(|character| !crate::line_ends::wide(**character)).count();
    let words = |at: usize| bare(at) && latin(at) == 2 && beside(at).iter().all(|character| word_character(*character));
    let signs = |at: usize| bare(at) && latin(at) == 2;
    let mixed = |at: usize| bare(at) && latin(at) > 0;
    let mut found: Vec<(usize, usize)> = Vec::new();
    for space in [&words as &dyn Fn(usize) -> bool, &signs, &mixed] {
        for range in matched(characters, needle, options, |at| broken(at).then(|| if space(at) { " " } else { "" })) {
            if found.iter().all(|other| range.1 <= other.0 || other.1 <= range.0) { found.push(range); }
        }
    }
    found.sort_unstable();
    found
}

/// The same, where `instead` gives what a character counts as that is not one of the words.
fn matched(characters: &[char], needle: &str, options: &SearchOptions, instead: impl Fn(usize) -> Option<&'static str>) -> Vec<(usize, usize)> {
    let mut haystack = String::new();
    let mut boundaries = Vec::with_capacity(characters.len() + 1);
    for (index, character) in characters.iter().enumerate() {
        boundaries.push(haystack.len());
        if let Some(other) = instead(index) { haystack.push_str(other); }
        else if options.case_sensitive { haystack.push(*character); }
        else { haystack.extend(character.to_lowercase()); }
    }
    boundaries.push(haystack.len());
    let counts = |index: &usize| boundaries[*index] < boundaries[*index + 1];
    let (mut found, mut cursor) = (Vec::new(), 0);
    while let Some(relative) = haystack[cursor..].find(needle) {
        let (first, last) = (cursor + relative, cursor + relative + needle.len());
        // What counts as nothing belongs to no match, neither in front of it nor behind.
        let (start, end) = (boundaries.partition_point(|boundary| *boundary <= first) - 1, boundaries.partition_point(|boundary| *boundary < last));
        if boundaries[start] == first && boundaries.get(end) == Some(&last) {
            let whole_word = (0..start).rev().find(counts).is_none_or(|index| !word_character(characters[index]))
                && (end..characters.len()).find(counts).is_none_or(|index| !word_character(characters[index]));
            if !options.whole_word || whole_word {
                found.push((start, end));
                cursor = last;
                continue;
            }
        }
        cursor = first + haystack[first..].chars().next().map_or(1, char::len_utf8);
    }
    found
}

/// The first `max_matches` matches in document order, and whether more exist. A reader that only looks at a prefix, such as `search_text`,
/// uses this; an operation that acts on every match uses `search`.
pub fn search_limited(deck: &Deck, options: &SearchOptions) -> Result<SearchResult> {
    check_options(options)?;
    validate_deck(deck)?;
    let needle = if options.case_sensitive { options.query.clone() } else { lowercase(&options.query) };
    let mut matches = Vec::new();
    for field in text_fields(deck, options)? {
        let characters: Vec<_> = field.value.chars().collect();
        for (start, end) in occurrences(&characters, &field.breaks, &needle, options) {
            if matches.len() == options.max_matches { return Ok(SearchResult { matches, truncated: true }); }
            let snippet_start = start.saturating_sub(32);
            let snippet_end = characters.len().min(snippet_start + SNIPPET_SCALARS);
            matches.push(TextMatch { path: field.path.clone(), start, end, expected: field.value.into(),
                snippet: characters[snippet_start..snippet_end].iter().collect() });
        }
    }
    Ok(SearchResult { matches, truncated: false })
}

fn overflow(max_matches: usize) -> String {
    if max_matches == MAX_MATCHES { format!("more than {MAX_MATCHES} text matches; narrow the query") }
    else { format!("more than {max_matches} text matches; raise max_matches (up to {MAX_MATCHES}) or narrow the query") }
}

/// Every match, or a Limit error when more than `max_matches` exist.
pub fn search(deck: &Deck, options: &SearchOptions) -> Result<Vec<TextMatch>> {
    let found = search_limited(deck, options)?;
    if found.truncated { return Err(Error::Limit(overflow(options.max_matches))); }
    Ok(found.matches)
}

struct MatchLocation {
    slide_index: Option<usize>,
    slide_id: Option<String>,
    element_id: Option<String>,
    top_level_id: Option<String>,
    is_notes: bool,
}

fn locate_element(elements: &[Element], segments: &[&str]) -> Option<(String, String)> {
    let (index, rest) = segments.split_first()?;
    let element = elements.get(index.parse::<usize>().ok()?)?;
    let top_id = element.bounds().0.to_owned();
    match (element, rest) {
        (Element::Text { id, .. } | Element::Shape { id, .. }, ["text"]) => Some((top_id, id.clone())),
        (Element::Table { id, .. }, ["rows", _, _]) => Some((top_id, id.clone())),
        (Element::Group { children, .. }, ["children", rest @ ..]) => {
            let (_, leaf_id) = locate_element(children, rest)?;
            Some((top_id, leaf_id))
        }
        _ => None,
    }
}

fn locate_path(deck: &Deck, path: &str) -> MatchLocation {
    let segments: Vec<_> = path.split('/').collect();
    match segments.as_slice() {
        ["", "slides", index, "notes"] => {
            let idx = index.parse::<usize>().ok();
            MatchLocation { slide_index: idx, slide_id: idx.and_then(|i| deck.slides.get(i)).map(|s| s.id.clone()), element_id: None, top_level_id: None, is_notes: true }
        }
        ["", "slides", index, "elements", rest @ ..] => {
            let idx = index.parse::<usize>().ok();
            let slide = idx.and_then(|i| deck.slides.get(i));
            let found = slide.and_then(|s| locate_element(&s.elements, rest));
            MatchLocation {
                slide_index: idx,
                slide_id: slide.map(|s| s.id.clone()),
                top_level_id: found.as_ref().map(|(top, _)| top.clone()),
                element_id: found.map(|(_, leaf)| leaf),
                is_notes: false,
            }
        }
        _ => MatchLocation { slide_index: None, slide_id: None, element_id: None, top_level_id: None, is_notes: false },
    }
}

fn make_snippet(text: &str, start: usize) -> String {
    let chars: Vec<_> = text.chars().collect();
    let snippet_start = start.saturating_sub(32);
    let snippet_end = chars.len().min(snippet_start + SNIPPET_SCALARS);
    chars[snippet_start..snippet_end].iter().collect()
}

pub fn replace(deck: Deck, options: &ReplaceOptions) -> Result<Deck> {
    Ok(replace_with_report(deck, &[], options)?.0)
}

pub(crate) fn replace_with_report(mut deck: Deck, parts: &[crate::parts::state::PartInstance], options: &ReplaceOptions) -> Result<(Deck, TextReplaceReport, Vec<(usize, String)>)> {
    valid_text(&options.replacement, MAX_TEXT)?;
    if options.replace_all == options.selected.is_some() {
        return Err(Error::Invalid("choose replace_all or selected, exclusively".into()));
    }
    if options.selected.as_ref().is_some_and(|selected| selected.len() > MAX_MATCHES) {
        return Err(Error::Limit("too many selected text matches".into()));
    }
    let managed_parts: BTreeSet<(&str, &str)> = parts.iter().map(|part| (part.slide_id.as_str(), part.element_id.as_str())).collect();
    let part_owner = |loc: &MatchLocation| -> Option<String> {
        let slide_id = loc.slide_id.as_deref()?;
        let top_id = loc.top_level_id.as_deref()?;
        managed_parts.contains(&(slide_id, top_id)).then(|| top_id.to_owned())
    };
    // Selected matches come from an earlier search and may lie in the prefix of a larger result; replace_all has to see every match.
    let (available, truncated) = if options.selected.is_some() {
        let found = search_limited(&deck, &options.search)?;
        (found.matches, found.truncated)
    } else { (search(&deck, &options.search)?, false) };
    let mut chosen = if let Some(selected) = &options.selected {
        let indexed: BTreeMap<_, _> = available.iter().map(|found| ((found.path.as_str(), found.start, found.end), found)).collect();
        let mut seen = BTreeSet::new();
        let mut chosen = Vec::with_capacity(selected.len());
        for requested in selected {
            let key = (requested.path.as_str(), requested.start, requested.end);
            let actual = indexed.get(&key).filter(|found| found.expected == requested.expected)
                .ok_or_else(|| Error::Conflict(if truncated {
                    "selected text path, range, or expected value changed, or lies beyond max_matches; search again with a larger max_matches".into()
                } else { "selected text path, range, or expected value changed".into() }))?;
            if !seen.insert(key) { return Err(Error::Conflict("duplicate selected text match".into())); }
            chosen.push((*actual).clone());
        }
        chosen
    } else { available };
    if options.skip_managed_parts {
        chosen.retain(|found| {
            let loc = locate_path(&deck, &found.path);
            part_owner(&loc).is_none()
        });
    }
    let mut grouped: BTreeMap<&str, Vec<&TextMatch>> = BTreeMap::new();
    for found in &chosen { grouped.entry(&found.path).or_default().push(found); }
    let replacement_length = options.replacement.chars().count();
    for field in text_fields(&deck, &options.search)? {
        let Some(found) = grouped.get_mut(field.path.as_str()) else { continue; };
        found.sort_by_key(|found| found.start);
        let old_length = field.value.chars().count();
        let removed: usize = found.iter().map(|found| found.end - found.start).sum();
        let next_length = replacement_length.checked_mul(found.len())
            .and_then(|inserted| (old_length - removed).checked_add(inserted))
            .ok_or_else(|| Error::Limit("replacement length overflow".into()))?;
        if next_length > field.limit { return Err(Error::Limit(format!("{} exceeds {} characters", field.path, field.limit))); }
    }
    let mut changes = Vec::with_capacity(chosen.len());
    let mut edited_targets: BTreeSet<(usize, String)> = BTreeSet::new();
    for found in &chosen {
        let loc = locate_path(&deck, &found.path);
        let part_id = part_owner(&loc);
        if let (Some(slide_idx), Some(elem_id)) = (loc.slide_index, &loc.element_id) {
            edited_targets.insert((slide_idx, elem_id.clone()));
        }
        let after_preview = replace_range(&found.expected, found.start, found.end, &options.replacement);
        changes.push(TextReplacementChange {
            path: found.path.clone(),
            slide_id: loc.slide_id,
            element_id: loc.element_id,
            is_notes: loc.is_notes,
            part_id,
            start: found.start,
            end: found.end,
            before_snippet: found.snippet.clone(),
            after_snippet: make_snippet(&after_preview, found.start),
        });
    }
    for (path, found) in grouped {
        for found in found.into_iter().rev() {
            text_destination(&mut deck, path).ok_or_else(|| Error::Conflict("text destination changed".into()))?
                .replace(found.start, found.end, &options.replacement)?;
        }
    }
    validate_deck(&deck)?;
    let report = TextReplaceReport { replacement_count: changes.len(), changes, stale_parts: Vec::new() };
    Ok((deck, report, edited_targets.into_iter().collect()))
}

enum TextDestination<'a> {
    Body(&'a mut Element),
    Cell(&'a mut String, Option<&'a mut TextFormat>),
    Plain(&'a mut String),
}

fn replace_range(text: &str, start: usize, end: usize, replacement: &str) -> String {
    text.chars().take(start).chain(replacement.chars()).chain(text.chars().skip(end)).collect()
}

fn check_field_range(format: &TextFormat, start: usize, end: usize) -> Result<()> {
    let mut offset = 0;
    for paragraph in &format.paragraphs {
        for run in &paragraph.runs {
            let limit = offset + run.text.chars().count();
            if run.field.is_some() && ((start < limit && end > offset) || (offset == limit && start <= offset && end >= offset)) {
                return Err(Error::Unsupported("selected text range overlaps a dynamic field cache".into()));
            }
            offset = limit;
        }
        offset += 1;
    }
    Ok(())
}

impl TextDestination<'_> {
    fn replace(self, start: usize, end: usize, replacement: &str) -> Result<()> {
        match self {
            Self::Body(element) => {
                let (text, format) = match &*element {
                    Element::Text { text, format, .. } | Element::Shape { text, format, .. } => (text, format),
                    _ => return Err(Error::Unsupported("text destination is not a body".into())),
                };
                check_field_range(format, start, end)?;
                *element = crate::rich_text::replace_text_content(element.clone(), replace_range(text, start, end, replacement))?;
            }
            Self::Cell(text, Some(format)) if !format.paragraphs.is_empty() => {
                check_field_range(format, start, end)?;
                let next = replace_range(text, start, end, replacement);
                let proxy = Element::Text { id: "cell".into(), x: 0.0, y: 0.0, width: 1.0, height: 1.0,
                    text: text.clone(), font_size: 24.0, color: "000000".into(), bold: false, format: format.clone(), visual: None };
                let Element::Text { text: next, format: updated, .. } = crate::rich_text::replace_text_content(proxy, next)? else { unreachable!() };
                *text = next;
                *format = updated;
            }
            Self::Cell(text, _) | Self::Plain(text) => *text = replace_range(text, start, end, replacement),
        }
        Ok(())
    }
}

fn element_destination<'a>(elements: &'a mut [Element], segments: &[&str]) -> Option<TextDestination<'a>> {
    let (index, rest) = segments.split_first()?;
    let element = elements.get_mut(index.parse::<usize>().ok()?)?;
    match (element, rest) {
        (element @ (Element::Text { .. } | Element::Shape { .. }), ["text"]) => Some(TextDestination::Body(element)),
        (Element::Table { rows, format, .. }, ["rows", row, column]) => {
            let row = row.parse::<usize>().ok()?;
            let column = column.parse::<usize>().ok()?;
            let text = rows.get_mut(row)?.get_mut(column)?;
            let format = format.cells.iter_mut().find(|cell| cell.row == row && cell.column == column)
                .and_then(|cell| cell.style.text_format.as_mut());
            Some(TextDestination::Cell(text, format))
        }
        (Element::Group { children, .. }, ["children", rest @ ..]) => element_destination(children, rest),
        _ => None,
    }
}

fn text_destination<'a>(deck: &'a mut Deck, path: &str) -> Option<TextDestination<'a>> {
    let segments: Vec<_> = path.split('/').collect();
    match segments.as_slice() {
        ["", "slides", index, "notes"] => Some(TextDestination::Plain(&mut deck.slides.get_mut(index.parse::<usize>().ok()?)?.notes)),
        ["", "slides", index, "elements", rest @ ..] => element_destination(&mut deck.slides.get_mut(index.parse::<usize>().ok()?)?.elements, rest),
        ["", "design", "masters", index, "elements", rest @ ..] => element_destination(&mut deck.design.as_mut()?.masters.get_mut(index.parse::<usize>().ok()?)?.elements, rest),
        ["", "design", "layouts", index, "elements", rest @ ..] => element_destination(&mut deck.design.as_mut()?.layouts.get_mut(index.parse::<usize>().ok()?)?.elements, rest),
        _ => None,
    }
}

fn check_font(family: &str) -> Result<()> {
    valid_text(family, 100)?;
    if family.trim().is_empty() || family.chars().any(char::is_control) || family.starts_with('@') {
        return Err(Error::Invalid("font replacement requires explicit nonempty families, not theme tokens".into()));
    }
    Ok(())
}

fn format_fonts(format: &mut TextFormat, from: &str, to: &str) {
    if format.font_family.as_deref() == Some(from) { format.font_family = Some(to.into()); }
    for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) {
        if run.style.font_family.as_deref() == Some(from) { run.style.font_family = Some(to.into()); }
    }
}

fn element_fonts(elements: &mut [Element], from: &str, to: &str) {
    for element in elements {
        match element {
            Element::Text { format, .. } | Element::Shape { format, .. } => {
                format_fonts(format, from, to);
            }
            Element::Table { format, .. } => {
                for cell in &mut format.cells {
                    if let Some(style) = &mut cell.style.text_style {
                        if style.font_family.as_deref() == Some(from) { style.font_family = Some(to.into()); }
                    }
                    if let Some(format) = &mut cell.style.text_format { format_fonts(format, from, to); }
                }
            }
            Element::Group { children, .. } => element_fonts(children, from, to),
            Element::Rect { .. } | Element::Polygon { .. }
            | Element::Chart { .. } | Element::Picture { .. } | Element::Connector { .. } => {}
        }
    }
}

/// Replace exact, case-sensitive explicit family names, including master/layout fonts and those of the theme and of the themes that masters have for themselves.
/// Unspecified families and theme references such as @major remain unchanged. A theme slot that the template leaves empty counts as the font
/// AISlide draws it with, so replacing that name names a font for the slot, which is then saved (see `ThemeFonts::after_edit`).
pub fn replace_font(mut deck: Deck, from: &str, to: &str) -> Result<Deck> {
    check_font(from)?;
    check_font(to)?;
    validate_deck(&deck)?;
    if from == to { return Ok(deck); }
    for slide in &mut deck.slides { element_fonts(&mut slide.elements, from, to); }
    if let Some(design) = &mut deck.design {
        for master in &mut design.masters { element_fonts(&mut master.elements, from, to); }
        for layout in &mut design.layouts { element_fonts(&mut layout.elements, from, to); }
        for theme in std::iter::once(&mut design.theme).chain(design.masters.iter_mut().filter_map(|master| master.theme.as_mut())) {
            let fonts = &mut theme.fonts;
            let previous = fonts.clone();
            for family in [&mut fonts.major, &mut fonts.minor, &mut fonts.east_asian, &mut fonts.complex_script] {
                if family == from { *family = to.into(); }
            }
            fonts.after_edit(&previous);
        }
    }
    validate_deck(&deck)?;
    Ok(deck)
}