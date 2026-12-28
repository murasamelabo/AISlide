//! Advice about the design of a deck: what a practised author would change before showing it, with the slides it is about and the change that
//! helps.
//!
//! It is neither an error nor a warning, nothing is refused for it, and a good deck may leave any of it as it is. The rules about the deck look
//! at every slide, whichever pages are checked; the rules about one slide look at the checked pages. They go by places, sizes and words, so each
//! has a limit that well-made slides keep, and a test on both sides of it.

use super::{foot_line, Object};
use crate::{balanced_lines::{class, pauses, Class, UNSOUND}, design::{contrast, hue, slide_theme, ColorPlace, ColorUse, Theme}, document::Document, model::{Bullet, Deck, Element, PlaceholderKind, Slide, TextFormat}, render::RenderedText, rich_text::RichRun};
use kurbo::Rect;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// More pieces than this would not be read, and most of them say the same about other slides.
const LIMIT: usize = 24;
const LISTED_ELEMENTS: usize = 12;

/// A deck this long needs a slide that opens it, one that shows its parts, and numbers to refer to.
const DECK_WITH_OPENING: usize = 5;
const DECK_WITH_SECTIONS: usize = 12;
const DECK_WITH_NUMBERS: usize = 10;
/// So many slides in a row with nothing but text, or with the same arrangement.
const TEXT_RUN: usize = 3;
const SAME_RUN: usize = 4;
/// Half-width characters (a kanji or kana counts as two) that an audience still reads on one slide, and those that a cover or a message holds.
const CROWDED: f64 = 900.0;
const STAGE_WORDS: f64 = 240.0;
/// Parts of the height that words fill in a box, and content below a title, before it looks empty. Words without boxes take less of a page than
/// cards with the same words, so less is enough where so many half-width characters or so many pictures stand below the title.
const BOX_FILLED: f64 = 0.3;
const PAGE_FILLED: f64 = 0.35;
const PAGE_USED: f64 = 0.2;
const ENOUGH_WORDS: f64 = 60.0;
const ENOUGH_PICTURES: usize = 3;
const SIZES: usize = 6;
const FONTS: usize = 2;
/// How far boxes that were meant to stand in one line are off it. Closer is not seen, farther is meant.
const MISALIGNED: std::ops::RangeInclusive<f64> = 1.5..=12.0;
const UNEVEN_GAP: f64 = super::UNEVEN;
/// So many elements with strong colors of their own: two such colors on that many, or one on twice as many. A color belongs to the theme when
/// its hue is this near to one of the theme's, in degrees, for tints and shades of a theme color look like it.
const OWN_COLORS: usize = 3;
const STRONG_COLOR: f64 = 0.2;
const SAME_HUE: f64 = 10.0;
/// So many boxes with a line along one edge are a habit. A line is that thick, runs along so much of the edge, and is seen from this contrast on.
const EDGE_LINES: usize = 2;
const LINE: std::ops::Range<f64> = 2.0..10.0;
const ALONG: f64 = 0.8;
const SEEN: f64 = 2.0;
/// The nearest that words come to the edge of the page.
const EDGE: f64 = 16.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Advice {
	pub code: String,
	/// The slides it is about, counted from 0. Empty when it is about the deck as a whole.
	pub page_indices: Vec<usize>,
	pub slide_ids: Vec<String>,
	pub element_ids: Vec<String>,
	pub message: String,
	pub suggestions: Vec<String>,
}

/// One piece about a checked slide: its code, the elements, the message and what helps.
type Said<'a> = Vec<(&'a str, Vec<&'a str>, String, Vec<&'a str>)>;

/// A text with words, on the slide itself or in a group, and the place it takes on the page.
struct Words<'a> { element: &'a Element, id: &'a str, text: &'a str, sizes: Vec<f64>, frame: Rect, grouped: bool }

impl Words<'_> {
	fn size(&self) -> f64 { self.sizes.iter().copied().fold(0.0, f64::max) }
}

/// A slide as the rules see it: its own elements, without page number, date, footer and the lines at its foot.
struct Page<'a> {
	index: usize,
	slide: &'a Slide,
	own: Vec<(&'a Element, Rect)>,
	/// What the author drew piece by piece: every element outside managed parts, those in groups included.
	pieces: Vec<(&'a Element, Rect)>,
	texts: Vec<Words<'a>>,
	title: Option<usize>,
	managed: BTreeSet<&'a str>,
	/// Charts, tables, diagrams and other groups with words: what a slide has to look at beside its text.
	figures: usize,
	pictures: usize,
	surfaces: usize,
	connectors: usize,
	characters: f64,
	agenda: bool,
	/// A cover, a divider, a statement or a closing slide: large words with room around them.
	stage: bool,
	arrangement: String,
}

fn hidden(element: &Element) -> bool { element.visual().is_some_and(|style| style.hidden) }

/// The length of a text in half-width characters.
fn length(text: &str) -> f64 {
	text.chars().map(|character| match class(character) {
		Class::Space => 0.5,
		Class::Kanji | Class::Hiragana | Class::Katakana => 2.0,
		_ if ('\u{3000}'..='\u{30ff}').contains(&character) || ('\u{ac00}'..='\u{d7af}').contains(&character) || ('\u{ff00}'..='\u{ff60}').contains(&character) => 2.0,
		_ => 1.0,
	}).sum()
}

fn plain(text: &str) -> String { text.chars().filter(|character| !character.is_whitespace()).flat_map(char::to_lowercase).collect() }

/// The pieces of a text that hold words.
fn runs(format: &TextFormat) -> impl Iterator<Item = &RichRun> { format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter(|run| !run.text.trim().is_empty()) }

fn sizes(format: &TextFormat, base: f64) -> Vec<f64> {
	let sizes: Vec<f64> = runs(format).map(|run| run.style.font_size.unwrap_or(base)).collect();
	let scale = format.font_scale();
	if sizes.is_empty() { vec![base * scale] } else { sizes.into_iter().map(|size| size * scale).collect() }
}

/// Collects the texts with words among these elements. `origin` and `scale` place the children of a group on the page.
fn collect<'a>(elements: &'a [Element], origin: [f64; 2], scale: [f64; 2], grouped: bool, foot: f64, texts: &mut Vec<Words<'a>>) {
	for element in elements {
		if hidden(element) { continue; }
		let (id, x, y, width, height) = element.bounds();
		let corner = [origin[0] + x * scale[0], origin[1] + y * scale[1]];
		let frame = Rect::new(corner[0], corner[1], corner[0] + width * scale[0], corner[1] + height * scale[1]);
		match element {
			Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. } => {
				let at_foot = !grouped && matches!(element, Element::Text { .. }) && frame.y0 >= foot;
				if text.trim().is_empty() || at_foot || crate::fields::special(element).is_some() { continue; }
				let smaller = scale[0].min(scale[1]);
				texts.push(Words { element, id, text, sizes: sizes(format, *font_size).into_iter().map(|size| size * smaller).collect(), frame, grouped });
			}
			Element::Group { view_width, view_height, children, .. } =>
				collect(children, corner, [scale[0] * width / view_width, scale[1] * height / view_height], true, foot, texts),
			_ => {}
		}
	}
}

fn drawn_by_author<'a>(elements: &'a [Element], origin: [f64; 2], scale: [f64; 2], managed: &BTreeSet<&str>, found: &mut Vec<(&'a Element, Rect)>) {
	for element in elements {
		let (id, x, y, width, height) = element.bounds();
		if hidden(element) || managed.contains(id) { continue; }
		let corner = [origin[0] + x * scale[0], origin[1] + y * scale[1]];
		match element {
			Element::Group { view_width, view_height, children, .. } => drawn_by_author(children, corner, [scale[0] * width / view_width, scale[1] * height / view_height], managed, found),
			_ => found.push((element, Rect::new(corner[0], corner[1], corner[0] + width * scale[0], corner[1] + height * scale[1]))),
		}
	}
}

/// Whether the color at this place of an element is seen. A line without a width, words that are blank or that all have another color, and a cell that a
/// merge covers do not show theirs. The colors of labels and of falling steps in a chart are those that the core has chosen for them.
fn seen(element: &Element, place: ColorPlace) -> bool {
	let open = TextFormat::default();
	let (text, format, width) = match element {
		Element::Text { text, format, .. } => (text.as_str(), format, 0.0),
		Element::Shape { text, format, stroke_width, .. } => (text.as_str(), format, *stroke_width),
		Element::Polygon { stroke_width, .. } => ("", &open, *stroke_width),
		Element::Table { rows, format, .. } => {
			let own = format.cells.iter().find(|cell| place.cell == Some([cell.row, cell.column]));
			let shown = own.filter(|cell| format.merge_at(cell.row, cell.column).is_none_or(|region| (region.row, region.column) == (cell.row, cell.column)));
			let Some((cell, text)) = shown.and_then(|cell| Some((cell, rows.get(cell.row)?.get(cell.column)?))) else { return false; };
			(text.as_str(), cell.style.text_format.as_ref().unwrap_or(&open), cell.style.outline.as_ref().map_or(0.0, |outline| outline.width))
		}
		_ => return !matches!(place.role, ColorUse::ChartLabel | ColorUse::ChartFall),
	};
	let written = |run: &RichRun| !run.text.trim().is_empty();
	match (place.role, place.piece) {
		(ColorUse::Line, _) => width > 0.0,
		(ColorUse::Bullet, Some([line, _])) => format.paragraphs.get(line).is_some_and(|paragraph| paragraph.bullet.unwrap_or(format.bullet) != Bullet::None && paragraph.runs.iter().any(written)),
		(ColorUse::Text | ColorUse::Highlight, Some([line, at])) => format.paragraphs.get(line).and_then(|paragraph| paragraph.runs.get(at)).is_some_and(written),
		(ColorUse::Text | ColorUse::Highlight, None) => {
			let mut own = runs(format).map(|run| if place.role == ColorUse::Text { run.style.color.is_some() } else { run.style.highlight.is_some() }).peekable();
			if own.peek().is_some() { own.any(|own| !own) } else { matches!(element, Element::Text { .. }) || !text.trim().is_empty() }
		}
		_ => true,
	}
}

/// The colors that an element shows.
fn colors(element: &Element) -> Vec<&str> {
	let mut shown = Vec::new();
	crate::design::colors(element, &mut |place, color| if seen(element, place) { shown.push(color); });
	shown
}

/// A line, a rule or an accent bar.
fn thin(frame: Rect) -> bool { frame.width().min(frame.height()) < 10.0 }

/// Whether an element is a painted area on the page: a card, a panel or a band, and not the background of the page.
fn surface(element: &Element, frame: Rect, deck: &Deck) -> bool {
	let painted = match element {
		Element::Rect { fill, .. } => fill != "none",
		Element::Shape { fill, stroke_width, .. } | Element::Polygon { fill, stroke_width, .. } => fill != "none" || *stroke_width > 0.0,
		_ => false,
	};
	painted && !thin(frame) && !(frame.width() >= f64::from(deck.width) * 0.98 && frame.height() >= f64::from(deck.height) * 0.98)
}

/// The place and the color of an element that is a line without words: a thin area or a straight connector.
fn line(element: &Element, frame: Rect) -> Option<(Rect, &str)> {
	match element {
		Element::Rect { fill, .. } | Element::Polygon { fill, .. } => Some((frame, fill.as_str())),
		Element::Shape { fill, text, .. } if text.trim().is_empty() => Some((frame, fill.as_str())),
		Element::Connector { color, stroke_width, .. } if frame.width().min(frame.height()) <= 1.0 => {
			let half = stroke_width / 2.0;
			Some((if frame.width() > frame.height() { frame.inflate(0.0, half) } else { frame.inflate(half, 0.0) }, color.as_str()))
		}
		_ => None,
	}
}

/// Whether a line runs along the left or the top edge of a box, just inside or outside it.
fn along_edge(line: Rect, area: Rect) -> bool {
	let near = |one: f64, other: f64| (one - other).abs() <= 4.0;
	let inside = |from: f64, to: f64, start: f64, end: f64| from >= start - 4.0 && to <= end + 4.0 && to - from >= (end - start) * ALONG;
	if line.height() > line.width() {
		LINE.contains(&line.width()) && inside(line.y0, line.y1, area.y0, area.y1) && (near(line.x0, area.x0) || near(line.x1, area.x0))
	} else {
		LINE.contains(&line.height()) && inside(line.x0, line.x1, area.x0, area.x1) && (near(line.y0, area.y0) || near(line.y1, area.y0))
	}
}

fn informative(element: &Element) -> bool {
	match element {
		Element::Chart { .. } | Element::Table { .. } | Element::Picture { .. } => true,
		Element::Text { text, .. } | Element::Shape { text, .. } => !text.trim().is_empty(),
		Element::Group { children, .. } => children.iter().any(informative),
		_ => false,
	}
}

fn within(inner: Rect, outer: Rect) -> bool {
	inner.x0 >= outer.x0 - 1.0 && inner.y0 >= outer.y0 - 1.0 && inner.x1 <= outer.x1 + 1.0 && inner.y1 <= outer.y1 + 1.0
}

/// Words by which a slide says that it lists the parts of the deck.
const AGENDA: [&str; 9] = ["目次", "アジェンダ", "本日の内容", "本日の流れ", "議題", "agenda", "contents", "outline", "what we will cover"];

impl<'a> Page<'a> {
	fn read(document: &'a Document, index: usize) -> Self {
		let deck = &document.deck;
		let slide = &deck.slides[index];
		let (width, height) = (f64::from(deck.width), f64::from(deck.height));
		let parts: Vec<_> = document.parts.iter().filter(|part| part.slide_id == slide.id).collect();
		let managed: BTreeSet<&str> = parts.iter().map(|part| part.element_id.as_str()).collect();
		let mut texts: Vec<Words<'a>> = Vec::new();
		collect(&slide.elements, [0.0, 0.0], [1.0, 1.0], false, height * 0.9, &mut texts);
		let own: Vec<(&Element, Rect)> = slide.elements.iter().filter(|element| !hidden(element) && crate::fields::special(element).is_none()).map(|element| {
			let (_, x, y, width, height) = element.bounds();
			(element, Rect::new(x, y, x + width, y + height))
		}).filter(|(element, frame)| !(matches!(element, Element::Text { .. }) && frame.y0 >= height * 0.9)).collect();
		let title = title_of(slide, &texts, height);
		let figure = |element: &Element| match element {
			Element::Chart { .. } | Element::Table { .. } => true,
			Element::Group { .. } => managed.contains(element.bounds().0) || informative(element),
			_ => false,
		};
		let figures = own.iter().filter(|(element, _)| figure(element)).count();
		let cells: f64 = own.iter().filter_map(|(element, _)| match element { Element::Table { rows, .. } => Some(rows.iter().flatten().map(|cell| length(cell)).sum::<f64>()), _ => None }).sum();
		let mut pieces = Vec::new();
		drawn_by_author(&slide.elements, [0.0, 0.0], [1.0, 1.0], &managed, &mut pieces);
		let mut arrangement = String::new();
		for (element, frame) in &own {
			let id = element.bounds().0;
			if thin(*frame) || title.is_some_and(|title| std::ptr::eq(texts[title].element, *element)) { continue; }
			if let Some(part) = parts.iter().find(|part| part.element_id == id) { arrangement.push_str(&part.spec.preset); arrangement.push(';'); continue; }
			let kind = match element {
				Element::Text { .. } => "text", Element::Rect { .. } | Element::Shape { .. } | Element::Polygon { .. } => "area", Element::Table { .. } => "table",
				Element::Chart { kind, .. } if kind.is_polar() => "round chart", Element::Chart { kind, .. } if kind.is_bar() => "bars", Element::Chart { .. } => "chart",
				Element::Picture { .. } => "picture", Element::Connector { .. } => "line", Element::Group { .. } => "group",
			};
			let cell = |value: f64, extent: f64, cells: f64| (value / extent * cells).round() as i64;
			arrangement.push_str(&format!("{kind} {} {} {} {};", cell(frame.x0, width, 12.0), cell(frame.y0, height, 8.0), cell(frame.width(), width, 12.0), cell(frame.height(), height, 8.0)));
		}
		let name = slide.title.to_lowercase();
		Page {
			index, slide, figures,
			pictures: own.iter().filter(|(element, _)| matches!(element, Element::Picture { .. })).count(),
			surfaces: own.iter().filter(|(element, frame)| surface(element, *frame, deck)).count(),
			connectors: own.iter().filter(|(element, _)| matches!(element, Element::Connector { .. })).count(),
			characters: texts.iter().map(|words| length(words.text)).sum::<f64>() + cells,
			agenda: parts.iter().any(|part| part.spec.preset == "list/agenda") || AGENDA.iter().any(|word| name.contains(word)),
			stage: false, own, pieces, texts, title, managed, arrangement,
		}
	}

	fn title(&self) -> Option<&Words<'a>> { self.title.map(|title| &self.texts[title]) }
	fn loose(&self) -> impl Iterator<Item = &Words<'a>> { self.texts.iter().filter(|words| !words.grouped) }
	fn text_only(&self) -> bool { self.figures + self.pictures + self.surfaces == 0 && self.connectors < 2 && !self.texts.is_empty() }
}

/// The text that is the title of a slide: its placeholder, the headline of guided creation, the words of its name, else the largest one above.
fn title_of(slide: &Slide, texts: &[Words<'_>], height: f64) -> Option<usize> {
	let loose = || texts.iter().enumerate().filter(|(_, words)| !words.grouped);
	let placeholder = |words: &Words<'_>| matches!(words.element, Element::Text { format, .. } if format.placeholder.as_ref().is_some_and(|placeholder| placeholder.kind == PlaceholderKind::Title));
	loose().find(|(_, words)| placeholder(words)).or_else(|| loose().find(|(_, words)| words.id == "headline"))
		.or_else(|| loose().find(|(_, words)| !slide.title.trim().is_empty() && plain(words.text) == plain(&slide.title)))
		.or_else(|| loose().filter(|(_, words)| words.frame.y0 < height * 0.35).reduce(|largest, next| if next.1.size() > largest.1.size() { next } else { largest }))
		.map(|(position, _)| position)
}

/// Whether the layout of a slide says that it is a cover, a divider, a statement or a closing slide.
fn staged(deck: &Deck, slide: &Slide) -> bool {
	let Some(id) = &slide.layout_id else { return false; };
	if id.starts_with("preset-") { return crate::preset_stages::Kind::of(id).is_some(); }
	let name = deck.design.as_ref().and_then(|design| design.layouts.iter().find(|layout| &layout.id == id)).map(|layout| layout.name.to_lowercase()).unwrap_or_default();
	["title slide", "section header", "タイトル スライド", "セクション見出し", "cover", "closing"].iter().any(|kind| name.contains(kind))
}

pub(super) struct Adviser<'a> { document: &'a Document, pages: Vec<Page<'a>>, advice: Vec<Advice> }

impl<'a> Adviser<'a> {
	/// Reads the whole deck and says what is about it as a whole.
	pub(super) fn new(document: &'a Document) -> Self {
		let deck = &document.deck;
		let mut pages: Vec<Page<'a>> = (0..deck.slides.len()).map(|index| Page::read(document, index)).collect();
		// A slide with few words, no figure and one text clearly larger than the titles of the other slides is a stage slide without its layout.
		let staged: Vec<bool> = pages.iter().map(|page| staged(deck, page.slide)).collect();
		let mut titles: Vec<f64> = pages.iter().zip(&staged).filter(|(_, staged)| !**staged).filter_map(|(page, _)| page.title().map(Words::size)).collect();
		titles.sort_by(f64::total_cmp);
		let usual = titles.get(titles.len() / 2).copied().unwrap_or(36.0);
		for (page, staged) in pages.iter_mut().zip(staged) {
			page.stage = staged || page.figures == 0 && page.characters <= STAGE_WORDS && page.loose().count() <= 6 && page.loose().any(|words| words.size() >= usual * 1.25);
		}
		let mut adviser = Self { document, pages, advice: Vec::new() };
		adviser.outline();
		adviser.runs();
		adviser.titles();
		adviser.fonts();
		adviser.colors();
		adviser.edge_lines();
		adviser
	}

	pub(super) fn finish(mut self) -> Vec<Advice> { self.advice.truncate(LIMIT); self.advice }

	fn say(&mut self, code: &str, pages: &[usize], elements: &[&str], message: String, suggestions: &[&str]) {
		let slides = &self.document.deck.slides;
		self.advice.push(Advice {
			code: code.into(), page_indices: pages.to_vec(), slide_ids: pages.iter().map(|page| slides[*page].id.clone()).collect(),
			element_ids: elements.iter().take(LISTED_ELEMENTS).map(|id| (*id).to_owned()).collect(), message, suggestions: suggestions.iter().map(|text| (*text).to_owned()).collect(),
		});
	}

	fn outline(&mut self) {
		let count = self.pages.len();
		let content = |page: &Page<'_>| !page.stage && !page.agenda && (page.figures > 0 || page.characters > STAGE_WORDS);
		if count >= DECK_WITH_OPENING && content(&self.pages[0]) {
			self.say("DECK_WITHOUT_OPENING", &[0], &[], format!("The deck has {count} slides and begins with a content slide, so nothing says first what it is about, for whom and when"),
				&["Insert a cover before it (layout pattern structure/cover, or the layout preset-cover of a design preset)", "Leave it when the deck is a chapter of another one or is read behind a message that introduces it"]);
		}
		if count >= DECK_WITH_SECTIONS && !self.pages[1..count - 1].iter().any(|page| page.stage || page.agenda) {
			self.say("DECK_WITHOUT_SECTIONS", &[], &[], format!("The deck has {count} slides and neither an agenda nor a slide that opens a section, so its parts cannot be told apart"),
				&["Add an agenda behind the cover (part list/agenda or layout pattern structure/agenda)", "Open each part with a divider (layout pattern structure/section)"]);
		}
		let numbered = |page: &Page<'_>| crate::fields::shows_numbers(page.slide) || page.slide.elements.iter().any(numbers);
		if count >= DECK_WITH_NUMBERS && !self.pages.iter().any(numbered) && !self.numbered_by_design() {
			self.say("NO_PAGE_NUMBERS", &[], &[], format!("None of the {count} slides shows its number, so nobody can refer to one"),
				&["Switch them on for the whole deck with set_design_field (kind slide_number)", "Leave them out when the deck is only shown and never discussed or printed"]);
		}
	}

	/// A slide number that a master or layout shows on every slide without a placeholder.
	fn numbered_by_design(&self) -> bool {
		self.document.deck.design.as_ref().is_some_and(|design| design.masters.iter().map(|master| &master.elements).chain(design.layouts.iter().map(|layout| &layout.elements)).flatten()
			.any(|element| !matches!(element, Element::Text { format, .. } if format.placeholder.is_some()) && numbers(element)))
	}

	/// The stretches of slides of which each is like the first one, from this many slides on.
	fn stretches(&self, least: usize, like: &dyn Fn(&Page<'_>, &Page<'_>) -> bool) -> Vec<Vec<usize>> {
		let mut found = Vec::new();
		let mut start = 0;
		for end in 1..=self.pages.len() {
			if self.pages.get(end).is_some_and(|page| like(&self.pages[start], page)) { continue; }
			if end - start >= least { found.push((start..end).collect()); }
			start = end;
		}
		found
	}

	/// Slides in a row that look the same. A cover, a divider or a statement between them ends a run.
	fn runs(&mut self) {
		let words = |page: &Page<'_>| !page.stage && page.text_only();
		for pages in self.stretches(TEXT_RUN, &|first, next| words(first) && words(next)) {
			let count = pages.len();
			self.say("TEXT_ONLY_RUN", &pages, &[], format!("{count} slides in a row show nothing but text, so nothing on them is seen before it is read"),
				&["Show the relation behind one of the texts: propose_presentation and part_catalog name a diagram for steps, comparisons, dates, parts and figures", "Give one number or sentence the slide for itself (part list-horizontal/kpi-cards, layout pattern focus/statement)", "Leave them when the wording is the content, as in a contract or a script"]);
		}
		// Slides with nothing but text are one thing to say, not two.
		let shaped = |page: &Page<'_>| !page.stage && !page.arrangement.is_empty() && !page.text_only();
		for pages in self.stretches(SAME_RUN, &|first, next| shaped(first) && shaped(next) && first.arrangement == next.arrangement) {
			let count = pages.len();
			self.say("SAME_ARRANGEMENT_RUN", &pages, &[], format!("{count} slides in a row have the same arrangement, so they are hard to tell apart"),
				&["Keep it when they are a series that is meant to be compared", "Choose the arrangement by what each slide says (layout_patterns lists them by relation), or put a statement or a divider between them"]);
		}
	}

	/// The place and the size of the titles, which the eye compares from slide to slide.
	fn titles(&mut self) {
		let titles: Vec<(usize, &'a str, Rect, f64)> = self.pages.iter().filter(|page| !page.stage).filter_map(|page| page.title().map(|title| (page.index, title.id, title.frame, title.size()))).collect();
		if titles.len() < 4 { return; }
		let near = |left: &Rect, right: &Rect| (left.x0 - right.x0).abs() <= 4.0 && (left.y0 - right.y0).abs() <= 4.0;
		let mut usual = (Rect::ZERO, 0);
		for (_, _, frame, _) in &titles {
			let count = titles.iter().filter(|(_, _, other, _)| near(frame, other)).count();
			if count > usual.1 { usual = (*frame, count); }
		}
		let (place, count) = usual;
		// A title that stands far away belongs to a slide with another idea; one that stands a little off looks like a mistake.
		let away: Vec<(usize, &str)> = titles.iter().filter(|(_, _, frame, _)| !near(frame, &place) && (frame.x0 - place.x0).abs() <= 120.0 && (frame.y0 - place.y0).abs() <= 80.0).map(|(index, id, _, _)| (*index, *id)).collect();
		if !away.is_empty() && count * 10 >= titles.len() * 6 {
			let (pages, ids): (Vec<usize>, Vec<&str>) = away.into_iter().unzip();
			self.say("TITLE_JUMPS", &pages, &ids, format!("The title of {} slide(s) stands a little off the place it has on the others ({:.0}, {:.0}), so it jumps when the slides are changed", pages.len(), place.x0, place.y0),
				&["Give these titles the position of the others with set_frames, or take the position from the layout (assign_layout)"]);
		}
		let sizes: BTreeSet<i64> = titles.iter().map(|(_, _, _, size)| size.round() as i64).collect();
		if sizes.len() > 2 {
			self.say("TITLE_SIZES", &[], &[], format!("The titles of the content slides have {} sizes ({} px)", sizes.len(), listed(&sizes)),
				&["Use one size for all of them, and shorten or wrap a long title instead of making it smaller"]);
		}
	}

	fn fonts(&mut self) {
		let families: BTreeSet<&'a str> = self.pages.iter().flat_map(|page| page.loose()).flat_map(|words| match words.element {
			Element::Text { format, .. } | Element::Shape { format, .. } => format.font_family.iter().chain(format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.style.font_family.as_ref())).map(String::as_str).collect::<Vec<_>>(),
			_ => Vec::new(),
		}).filter(|family| !family.starts_with(['@', '+'])).collect();
		if families.len() > FONTS {
			let named = families.iter().take(6).copied().collect::<Vec<_>>().join(", ");
			self.say("MANY_FONTS", &[], &[], format!("The texts name {} fonts of their own ({named})", families.len()),
				&["Set one font for headings and one for text in the theme (apply_theme), and use replace_font to take the others out"]);
		}
	}

	/// Colors that the theme does not know. In a deck from a file they are the choice of whoever made it.
	fn colors(&mut self) {
		if self.document.origin.is_some() { return; }
		let plain = Theme::default();
		let mut own: BTreeSet<String> = BTreeSet::new();
		let mut places: Vec<(usize, &'a str)> = Vec::new();
		for page in &self.pages {
			let theme = slide_theme(page.slide, self.document.deck.design.as_ref()).unwrap_or(&plain);
			let known: Vec<f64> = theme.colors.values().filter_map(|color| hue(color, None)).filter(|(_, strength)| *strength >= STRONG_COLOR / 2.0).map(|(hue, _)| hue).collect();
			let foreign = |color: &&str| hue(color, Some(theme)).is_some_and(|(hue, strength)| strength >= STRONG_COLOR && known.iter().all(|other| { let apart = (hue - other).abs(); apart.min(360.0 - apart) > SAME_HUE }));
			for (element, _) in &page.pieces {
				let shown: Vec<String> = colors(element).into_iter().filter(foreign).map(str::to_uppercase).collect();
				if !shown.is_empty() { places.push((page.index, element.bounds().0)); }
				own.extend(shown);
			}
		}
		if places.len() < OWN_COLORS || own.len() < 2 && places.len() < OWN_COLORS * 2 { return; }
		let ids: Vec<&str> = places.iter().map(|(_, id)| *id).collect();
		let pages: Vec<usize> = places.iter().map(|(page, _)| *page).collect::<BTreeSet<_>>().into_iter().collect();
		let named = own.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
		self.say("COLORS_OUTSIDE_THEME", &pages, &ids, format!("{} elements have colors that are not in the theme ({named}), so charts, diagrams and a change of the theme do not go with them", places.len()),
			&["Name the colors of the theme instead (@accent1 to @accent6, @dk1, @dk2, @lt2)", "Put the colors into the theme with apply_theme when they are those of a brand, and every chart and diagram takes them", "Leave a color that has a meaning of its own, such as red for a danger"]);
	}

	/// Boxes with a strong line along one edge. In a deck from a file they are the choice of whoever made it.
	fn edge_lines(&mut self) {
		if self.document.origin.is_some() { return; }
		let deck = &self.document.deck;
		let plain = Theme::default();
		let mut places: Vec<(usize, &'a str)> = Vec::new();
		for page in &self.pages {
			let theme = slide_theme(page.slide, deck.design.as_ref()).unwrap_or(&plain);
			let lines: Vec<(Rect, &str)> = page.pieces.iter().filter_map(|(element, frame)| line(element, *frame)).filter(|(frame, _)| thin(*frame)).collect();
			if lines.is_empty() { continue; }
			for (element, frame) in &page.pieces {
				if !surface(element, *frame, deck) || !page.texts.iter().any(|words| within(words.frame, *frame)) { continue; }
				let fill = match element { Element::Rect { fill, .. } | Element::Shape { fill, .. } | Element::Polygon { fill, .. } if fill != "none" => fill, _ => &page.slide.background };
				let seen = |color: &str| contrast(color, fill, Some(theme)).is_some_and(|ratio| ratio >= SEEN);
				if lines.iter().any(|(place, color)| along_edge(*place, *frame) && seen(color)) { places.push((page.index, element.bounds().0)); }
			}
		}
		if places.len() < EDGE_LINES { return; }
		let ids: Vec<&str> = places.iter().map(|(_, id)| *id).collect();
		let pages: Vec<usize> = places.iter().map(|(page, _)| *page).collect::<BTreeSet<_>>().into_iter().collect();
		self.say("BOXES_WITH_EDGE_LINE", &pages, &ids, format!("{} boxes have a strong line along their left or top edge, which draws the eye to the box and not to its words", places.len()),
			&["Leave the line away: a pale area, a thin frame that is alike on all sides or white space holds the words together (card of design_tokens says how the boxes of this deck look)", "Let compose_slide draw them as cards, which look like the design of the deck", "Keep a line whose color stands for something that the slide names"]);
	}

	/// What is about one slide, from what is drawn on it.
	pub(super) fn page(&mut self, index: usize, objects: &[Object<'_>], rendered: &[RenderedText]) {
		let deck = &self.document.deck;
		let page = &self.pages[index];
		let mut said: Said<'_> = Vec::new();
		// The place that the words of a text really take, which is often a small part of its frame.
		let drawn = |id: &str| objects.iter().find(|object| object.scope == "slide" && object.id == id).map(|object| object.text_bounds).filter(|bounds| bounds.area() > 0.0);
		if !page.stage {
			empty_boxes(page, deck, &drawn, &mut said);
			empty_page(page, deck, &drawn, &mut said);
			headlines(page, rendered, &mut said);
		}
		if page.characters > CROWDED {
			said.push(("SLIDE_CROWDED", Vec::new(), format!("The slide holds about {:.0} half-width characters ({:.0} kanji and kana), more than an audience reads while somebody speaks", page.characters, page.characters / 2.0),
				vec!["Keep what the title needs and move the rest to the notes, an appendix or a second slide", "Leave it when the deck is read and not presented"]));
		}
		let sizes: BTreeSet<i64> = page.loose().flat_map(|words| words.sizes.iter().map(|size| size.round() as i64)).collect();
		if sizes.len() > SIZES {
			said.push(("MANY_TEXT_SIZES", Vec::new(), format!("The texts of the slide have {} sizes ({} px), so size no longer tells what matters more", sizes.len(), listed(&sizes)),
				vec!["Use one size each for the title, headings, body text and notes"]));
		}
		drawn_charts(page, &mut said);
		alignment(page, deck, &mut said);
		line_ends(page, rendered, &mut said);
		if !page.stage {
			let (width, height) = (f64::from(deck.width), f64::from(deck.height));
			let near: Vec<&str> = objects.iter().filter(|object| object.scope == "slide" && object.owner.is_none() && object.text_box.is_some() && foot_line(deck, object).is_none() && object.text_bounds.area() > 0.0)
				.filter(|object| object.text_bounds.x0 < EDGE || object.text_bounds.y0 < EDGE || object.text_bounds.x1 > width - EDGE || object.text_bounds.y1 > height - EDGE).map(|object| object.id).collect();
			if !near.is_empty() {
				said.push(("CLOSE_TO_EDGE", near, format!("Words come closer than {EDGE:.0} px to the edge of the page, where a projector or a printer may cut them"), vec!["Move them inside the margin that the title keeps"]));
			}
		}
		for (element, frame) in &page.own {
			let Element::Picture { id, base64, mime_type, crop, .. } = element else { continue; };
			let Ok(info) = crate::media::inspect_raster(base64, mime_type) else { continue; };
			let (enlarged, shown) = crate::media::enlarged([f64::from(info.width), f64::from(info.height)], crop, [frame.width(), frame.height()]);
			if enlarged > crate::media::ENLARGED && frame.width().min(frame.height()) >= 96.0 {
				said.push(("PICTURE_ENLARGED", vec![id.as_str()], format!("{id} is shown at {enlarged:.1} times its own size ({:.0} x {:.0} pixels), so it looks blurred", shown[0], shown[1]), vec!["Use a larger version of the picture, or show it smaller"]));
			}
		}
		let usual = Theme::default();
		let beyond = crate::stage_picture::beyond(&page.slide.elements, slide_theme(page.slide, deck.design.as_ref()).unwrap_or(&usual));
		if !beyond.is_empty() {
			said.push(("WORDS_BEYOND_VEIL", beyond, "Words on the picture reach farther than the dark veil under them is dense, so a light picture makes them hard to read".into(),
				vec!["Change the words or their place with AISlide, which lets the veil go along with them", "Break the line earlier, or make the dark part of the veil wider"]));
		}
		for (code, elements, message, suggestions) in said { self.say(code, &[index], &elements, message, &suggestions); }
	}
}

fn listed(sizes: &BTreeSet<i64>) -> String { sizes.iter().map(i64::to_string).collect::<Vec<_>>().join(", ") }

/// Whether an element shows the number of its slide.
fn numbers(element: &Element) -> bool {
	match element {
		Element::Text { format, .. } | Element::Shape { format, .. } => format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).any(|run| run.field.as_ref().is_some_and(|field| field.kind == "slidenum")),
		Element::Group { children, .. } => children.iter().any(numbers),
		_ => false,
	}
}

/// Boxes whose words fill a small part of them. One box of a row may be short of words, because its neighbours give it its height.
fn empty_boxes<'a>(page: &Page<'a>, deck: &Deck, drawn: &dyn Fn(&str) -> Option<Rect>, said: &mut Said<'a>) {
	let mut boxes: Vec<(&'a str, Rect, f64)> = Vec::new();
	for (element, frame) in &page.own {
		let id = element.bounds().0;
		if !surface(element, *frame, deck) || frame.height() < f64::from(deck.height) * 0.25 || page.managed.contains(id) { continue; }
		let mut filled = drawn(id).map_or(0.0, |bounds| bounds.height());
		let mut other = false;
		for (candidate, place) in &page.own {
			if std::ptr::eq(*candidate, *element) || thin(*place) || !within(*place, *frame) { continue; }
			match candidate { Element::Text { id, .. } => filled += drawn(id).map_or(0.0, |bounds| bounds.height()), _ => other = true }
		}
		if filled > 0.0 && !other { boxes.push((id, *frame, filled / frame.height())); }
	}
	while let Some((_, first, _)) = boxes.first().copied() {
		let (row, rest): (Vec<_>, Vec<_>) = boxes.into_iter().partition(|(_, frame, _)| (frame.y0 - first.y0).abs() <= 3.0 && (frame.height() - first.height()).abs() <= 3.0);
		boxes = rest;
		let fullest = row.iter().map(|(_, _, filled)| *filled).fold(0.0, f64::max);
		if fullest >= BOX_FILLED { continue; }
		let which = if row.len() == 1 { "this box".to_owned() } else { format!("the fullest of these {} boxes", row.len()) };
		said.push(("BOX_MOSTLY_EMPTY", row.iter().map(|(id, _, _)| *id).collect(), format!("The words fill {:.0} percent of the height of {which}", fullest * 100.0),
			vec!["Make the boxes as high as their words need, and use the room for a figure or an example, or leave it white", "Say more in them: what follows from each point, a number, a date, a name", "Or set the words larger"]));
	}
}

/// A slide whose content ends far above its foot, or that has nothing below its title.
fn empty_page<'a>(page: &Page<'a>, deck: &Deck, drawn: &dyn Fn(&str) -> Option<Rect>, said: &mut Said<'a>) {
	let Some(title) = page.title() else { return; };
	let top = drawn(title.id).map_or(title.frame.y1, |bounds| bounds.y1);
	let room = f64::from(deck.height) * 0.9 - top;
	if room <= 0.0 { return; }
	let content = page.own.iter().filter(|(element, frame)| !std::ptr::eq(*element, title.element) && !thin(*frame))
		.filter_map(|(element, frame)| if matches!(element, Element::Text { .. }) { drawn(element.bounds().0) } else { Some(*frame) }).reduce(|all, next| all.union(next));
	// A line between two columns is as high as the cards that stand there in other designs.
	let content = content.map(|content| page.own.iter().filter(|(_, frame)| thin(*frame) && frame.height() > frame.width() && frame.y0 >= top && frame.y0 < content.y1 && frame.y1 > content.y0)
		.fold(content, |all, (_, line)| all.union(*line)));
	let used = content.map_or(0.0, |content| content.height() / room);
	let enough = page.characters - length(title.text) >= ENOUGH_WORDS || page.pictures >= ENOUGH_PICTURES;
	if used >= if enough { PAGE_USED } else { PAGE_FILLED } { return; }
	let message = if content.is_none() { "Nothing stands below the title".to_owned() } else { format!("The content takes {:.0} percent of the height below the title, so the slide looks unfinished", used * 100.0) };
	said.push(("SLIDE_MOSTLY_EMPTY", Vec::new(), message,
		vec!["Say more about each point: what follows from it, a number, a date, a name", "Join it with the slide before or behind it, or show the point as a diagram, a chart or a large number", "Make it a statement when one sentence is the message (layout pattern focus/statement)"]));
}

/// The title and what competes with it.
fn headlines<'a>(page: &Page<'a>, rendered: &[RenderedText], said: &mut Said<'a>) {
	let Some(title) = page.title() else { return; };
	let size = title.size();
	let largest = page.loose().map(Words::size).fold(0.0, f64::max);
	let subtitle = |words: &Words<'_>| matches!(words.element, Element::Text { format, .. } if format.placeholder.as_ref().is_some_and(|placeholder| placeholder.kind == PlaceholderKind::Subtitle));
	// A number or a sentence that is much larger than the title is meant to be seen first.
	if largest < size * 1.35 {
		let second: Vec<&str> = page.loose().filter(|words| !std::ptr::eq(words.element, title.element) && !subtitle(words) && words.size() >= size * 0.9 && length(words.text) >= 14.0).map(|words| words.id).collect();
		if !second.is_empty() {
			said.push(("SECOND_HEADLINE", second, format!("A text is about as large as the title ({size:.0} px), so the slide has two headlines"), vec!["Make it clearly smaller, or clearly larger when it is the message of the slide", "Give it a slide of its own when both matter"]));
		}
	}
	if let Some(lines) = rendered.iter().find(|text| text.scope == "slide" && text.element_id == title.id).map(|text| rows(text).len()).filter(|lines| *lines >= 3) {
		said.push(("LONG_TITLE", vec![title.id], format!("The title takes {lines} lines ({:.0} half-width characters)", length(title.text)), vec!["Say the point in one sentence of at most two lines, and move conditions and names to the text below it"]));
	}
	let words = plain(title.text);
	let again: Vec<&str> = page.texts.iter().filter(|other| !std::ptr::eq(other.element, title.element) && words.chars().count() >= 4 && plain(other.text) == words).map(|other| other.id).collect();
	if !again.is_empty() {
		said.push(("TITLE_REPEATED", again, "A text on the slide repeats its title word for word".into(), vec!["Remove it, or say there what the title leaves open: the unit, the period, the scope", "Change the title of a managed part through its spec (update_part)"]));
	}
}

/// The first number in a short text, such as "1,240", "4.8%", "12件" or "２，４００".
fn amount(text: &str) -> Option<f64> {
	if length(text) > 14.0 { return None; }
	let half = |character: char| if ('！'..='～').contains(&character) { char::from_u32(character as u32 - 0xFEE0).unwrap_or(character) } else { character };
	let digits: String = text.chars().map(half).skip_while(|character| !character.is_ascii_digit()).take_while(|character| character.is_ascii_digit() || matches!(character, '.' | ',')).filter(|character| *character != ',').collect();
	digits.trim_end_matches('.').parse().ok()
}

/// Whether the longer of these lengths stand for the larger numbers. Numbers that only count on, as steps and years do, say nothing about it.
fn follows(mut pairs: Vec<(f64, f64)>) -> bool {
	pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
	let pairs: Vec<_> = pairs.windows(2).map(|pair| (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1)).collect();
	pairs.iter().filter(|(longer, _)| *longer > 2.0).count() >= 2 && pairs.iter().filter(|(_, more)| *more != 0.0).count() >= 2
		&& pairs.iter().all(|(longer, more)| *more >= 0.0 || *longer < 2.0) && !pairs.iter().all(|(_, more)| *more == 1.0)
}

/// Boxes with one foot, or with one left edge, whose lengths follow the numbers beside them.
fn drawn_charts<'a>(page: &Page<'a>, said: &mut Said<'a>) {
	let boxes: Vec<(&'a str, Rect)> = page.pieces.iter().filter(|(element, frame)| frame.width().min(frame.height()) >= 4.0 && match element {
		Element::Rect { fill, .. } => fill != "none",
		Element::Shape { fill, preset, .. } => fill != "none" && preset.to_ascii_lowercase().contains("rect"),
		_ => false,
	}).map(|(element, frame)| (element.bounds().0, *frame)).collect();
	let mut found: Vec<&'a str> = Vec::new();
	for upright in [true, false] {
		// Where a bar begins, how thick it is, how long, and where its middle stands among the others.
		let measures = |frame: &Rect| if upright { [frame.y1, frame.width(), frame.height(), frame.center().x] } else { [frame.x0, frame.height(), frame.width(), frame.center().y] };
		let mut left = boxes.clone();
		while let Some((_, first)) = left.first().copied() {
			let [begin, thickness, ..] = measures(&first);
			let (mut bars, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|(_, frame)| { let [other, thick, ..] = measures(frame); (begin - other).abs() <= 2.0 && (thickness - thick).abs() <= 2.0 });
			left = rest;
			// Of two bars that lie on each other the longer one is the track of the shorter, or the lower one where the bar is full.
			bars.reverse();
			bars.sort_by(|a, b| { let (a, b) = (measures(&a.1), measures(&b.1)); a[3].round().total_cmp(&b[3].round()).then(a[2].total_cmp(&b[2])) });
			bars.dedup_by(|next, kept| (measures(&next.1)[3] - measures(&kept.1)[3]).abs() <= 2.0);
			if bars.len() < 3 { continue; }
			let middles: Vec<f64> = bars.iter().map(|(_, frame)| measures(frame)[3]).collect();
			let pitch = middles.windows(2).map(|pair| pair[1] - pair[0]).fold(f64::INFINITY, f64::min);
			let all = bars.iter().map(|(_, frame)| *frame).reduce(|all, next| all.union(next)).unwrap_or_default();
			let around = if upright { all.inflate(pitch, 80.0) } else { all.inflate(400.0, pitch) };
			// The numbers beside each bar, from top to bottom or from left to right: its value, and perhaps the name of its category.
			let mut numbers: Vec<Vec<(f64, f64)>> = vec![Vec::new(); bars.len()];
			for words in page.texts.iter().filter(|words| around.contains(words.frame.center())) {
				let Some(amount) = amount(words.text) else { continue; };
				let (across, along) = if upright { (words.frame.center().x, words.frame.y0) } else { (words.frame.center().y, words.frame.x0) };
				let Some((nearest, distance)) = middles.iter().map(|middle| (middle - across).abs()).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)) else { continue; };
				if distance <= pitch / 2.0 + 1.0 { numbers[nearest].push((along, amount)); }
			}
			for list in &mut numbers { list.sort_by(|a, b| a.0.total_cmp(&b.0)); }
			let most = numbers.iter().map(Vec::len).max().unwrap_or(0);
			let agrees = |place: usize, from_end: bool| {
				let pairs: Vec<(f64, f64)> = bars.iter().zip(&numbers).filter_map(|((_, frame), list)| {
					let place = if from_end { list.len().checked_sub(place + 1)? } else { place };
					Some((measures(frame)[2], list.get(place)?.1))
				}).collect();
				pairs.len() * 5 >= bars.len() * 4 && follows(pairs)
			};
			if (0..most).any(|place| agrees(place, false) || agrees(place, true)) { found.extend(bars.iter().map(|(id, _)| *id)); }
		}
	}
	if !found.is_empty() {
		let message = format!("The lengths of {} boxes follow the numbers beside them: a chart drawn by hand, whose numbers cannot be edited as data and whose lengths nothing checks", found.len());
		said.push(("CHART_DRAWN_BY_HAND", found, message,
			vec!["Make a native chart of the same numbers (add_elements with type chart, kind column or bar; options.style.highlight marks the one that matters)", "Show values against a target with the part horizontal-bar-graph/bullet, and a change from one value to another with water-fall/variance"]));
	}
}

/// The slot with several blocks in which something stands, by the name that composing has given to it: "left" of "left-c2-value".
fn slot(name: &str) -> Option<&str> {
	name.rmatch_indices("-c").find(|(at, _)| {
		let behind = name[at + 2..].trim_start_matches(|character: char| character.is_ascii_digit());
		behind.len() < name.len() - at - 2 && (behind.is_empty() || behind.starts_with('-'))
	}).map(|(at, _)| &name[..at])
}

/// Boxes of the same kind and about the same size that miss a common line by a little, and rows and columns of them with uneven gaps.
fn alignment<'a>(page: &Page<'a>, deck: &Deck, said: &mut Said<'a>) {
	type Box<'a> = (&'a str, &'a Element, Rect);
	let boxes: Vec<Box<'a>> = page.own.iter().filter(|(element, frame)| !thin(*frame) && !matches!(element, Element::Connector { .. }) && !page.title().is_some_and(|title| std::ptr::eq(title.element, *element)))
		.filter(|(element, frame)| surface(element, *frame, deck) || !matches!(element, Element::Rect { .. } | Element::Shape { .. } | Element::Polygon { .. })).map(|(element, frame)| (element.bounds().0, *element, *frame)).collect();
	let about = |left: f64, right: f64| (left - right).abs() < 0.25 * left.max(right);
	let alike = |left: &Box<'_>, right: &Box<'_>| std::mem::discriminant(left.1) == std::mem::discriminant(right.1) && about(left.2.width(), right.2.width()) && about(left.2.height(), right.2.height());
	// Composing sets a text without a card higher than the ones in the cards beside it, and a smaller number so that it stands on the line of the others.
	let start = crate::composition_stage::start(&page.slide.elements);
	let composed = |id: &'a str| start.and_then(|start| id.strip_prefix(start)?.strip_prefix('-'));
	let place = |(id, element, _): &Box<'a>| match element { Element::Text { font_size, format, .. } => Some((slot(composed(id)?).is_some(), sizes(format, *font_size).into_iter().fold(0.0, f64::max))), _ => None };
	let apart = |left: &Box<'a>, right: &Box<'a>| matches!((place(left), place(right)), (Some(one), Some(other)) if one != other);
	let mut off: BTreeMap<&'a str, f64> = BTreeMap::new();
	for (position, left) in boxes.iter().enumerate() {
		for right in boxes[position + 1..].iter().filter(|right| alike(left, right) && !apart(left, right)) {
			// Two boxes beside each other share a top line, two boxes below each other a left one.
			let beside = left.2.x1.min(right.2.x1) <= left.2.x0.max(right.2.x0);
			let below = left.2.y1.min(right.2.y1) <= left.2.y0.max(right.2.y0);
			if beside == below { continue; }
			let distance = if beside { (left.2.y0 - right.2.y0).abs() } else { (left.2.x0 - right.2.x0).abs() };
			if MISALIGNED.contains(&distance) { for id in [left.0, right.0] { let most = off.entry(id).or_default(); *most = most.max(distance); } }
		}
	}
	if !off.is_empty() {
		let most = off.values().copied().fold(0.0, f64::max);
		said.push(("NEARLY_ALIGNED", off.into_keys().collect(), format!("Boxes that belong together miss a common line by up to {most:.0} px"), vec!["Align them with edit_selection (align top or left)"]));
	}
	for horizontal in [true, false] {
		let span = |frame: &Rect| if horizontal { (frame.x0, frame.x1) } else { (frame.y0, frame.y1) };
		let line = |frame: &Rect| if horizontal { (frame.y0, frame.height()) } else { (frame.x0, frame.width()) };
		let mut left: Vec<&Box<'a>> = boxes.iter().collect();
		while let Some(first) = left.first().copied() {
			let (mut row, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|other| alike(first, other) && (line(&first.2).0 - line(&other.2).0).abs() <= 1.0 && (line(&first.2).1 - line(&other.2).1).abs() <= 1.0);
			left = rest;
			if row.len() < 3 { continue; }
			row.sort_by(|a, b| span(&a.2).0.total_cmp(&span(&b.2).0));
			// Composing leaves more room between two of its slots than between the blocks of one. Those are gaps of two kinds.
			let within: Vec<bool> = row.windows(2).map(|pair| matches!((composed(pair[0].0).and_then(slot), composed(pair[1].0).and_then(slot)), (Some(one), Some(other)) if one == other)).collect();
			let texts_only = row.iter().all(|(_, element, _)| matches!(element, Element::Text { .. }));
			let uneven = [true, false].into_iter().find_map(|kind| {
				let steps = |place: &dyn Fn(&Box<'a>, &Box<'a>) -> f64| -> (f64, f64) {
					row.windows(2).zip(&within).filter(|(_, within)| **within == kind).map(|(pair, _)| place(pair[0], pair[1])).fold((f64::INFINITY, f64::NEG_INFINITY), |(least, most), step| (least.min(step), most.max(step)))
				};
				let (least, most) = steps(&|one, other| span(&other.2).0 - span(&one.2).1);
				// The edges of a text are not seen. Its words begin where its column does, or stand in the middle of it, however wide its frame is.
				let spread = |place: &dyn Fn((f64, f64)) -> f64| { let (least, most) = steps(&|one, other| place(span(&other.2)) - place(span(&one.2))); most - least };
				let even = texts_only && spread(&|(from, _)| from).min(spread(&|(from, to)| (from + to) / 2.0)) <= UNEVEN_GAP;
				// A gap much wider than the others separates groups.
				(!even && least >= 0.0 && most - least > UNEVEN_GAP && most <= least * 2.0 + 24.0).then_some((least, most))
			});
			let Some((least, most)) = uneven else { continue; };
			// Where something stands between two of them, such as the words below the head of a card, there is no gap.
			let taken = row.windows(2).any(|pair| {
				let ((_, from), (to, _), (across, extent)) = (span(&pair[0].2), span(&pair[1].2), line(&pair[0].2));
				let gap = if horizontal { Rect::new(from, across, to, across + extent) } else { Rect::new(across, from, across + extent, to) };
				gap.x1 > gap.x0 && gap.y1 > gap.y0 && page.own.iter().any(|(element, frame)| !row.iter().any(|(id, _, _)| *id == element.bounds().0) && frame.intersect(gap).area() >= gap.area() * 0.25)
			});
			// Numbers and icons go with the texts beside them, which need not be equally long.
			let marks = || row.iter().map(|(_, _, frame)| *frame).collect::<Vec<_>>();
			let texts = || page.own.iter().filter(|(element, _)| matches!(element, Element::Text { .. })).map(|(_, frame)| *frame);
			if !taken && !super::evenly_rowed(&marks(), texts(), horizontal) {
				said.push(("UNEVEN_GAPS", row.iter().map(|(id, _, _)| *id).collect(), format!("The gaps between these {} boxes are {least:.0} to {most:.0} px wide", row.len()), vec!["Distribute them with edit_selection (distribute horizontal or vertical)"]));
			}
		}
	}
}

/// The rows in which a text is drawn: the characters of each, in reading order.
fn rows(text: &RenderedText) -> Vec<String> {
	let mut rows: Vec<(f64, String)> = Vec::new();
	for glyph in &text.glyphs {
		match rows.last_mut() {
			Some((baseline, row)) if (*baseline - glyph.origin[1]).abs() < 0.5 => row.push_str(&glyph.text),
			_ => rows.push((glyph.origin[1], glyph.text.clone())),
		}
	}
	rows.into_iter().map(|(_, row)| row).filter(|row| !row.trim().is_empty()).collect()
}

/// Where the drawn lines of each paragraph end, in characters without the spaces, with the characters and the ends of words among them. Nothing
/// for a text whose rows are not its own words in order, as with ligatures.
fn paragraph_ends(text: &str, format: &TextFormat, drawn: &RenderedText) -> Vec<(Vec<char>, BTreeSet<usize>, Vec<usize>)> {
	let mut rows = rows(drawn).into_iter();
	let mut result = Vec::new();
	for paragraph in crate::rich_text::shown(text, format) {
		let mut characters: Vec<char> = Vec::new();
		let mut spaces: BTreeSet<usize> = BTreeSet::new();
		for character in paragraph.runs.iter().flat_map(|run| run.text.chars()) {
			if character.is_whitespace() { spaces.insert(characters.len()); } else { characters.push(character); }
		}
		let mut ends: Vec<usize> = Vec::new();
		let mut end = 0;
		while end < characters.len() {
			let Some(row) = rows.next() else { return Vec::new(); };
			let row: Vec<char> = row.chars().filter(|character| !character.is_whitespace()).collect();
			// The first line may begin with the mark of a list.
			let skipped = if ends.is_empty() { (0..row.len().min(8)).find(|skipped| characters.starts_with(&row[*skipped..])) } else { Some(0) };
			let Some(row) = skipped.map(|skipped| &row[skipped..]).filter(|row| !row.is_empty() && characters[end..].starts_with(row)) else { return Vec::new(); };
			end += row.len();
			ends.push(end);
		}
		result.push((characters, spaces, ends));
	}
	result
}

/// Up to so many characters a line is as short as that of a name in a narrow box.
const SHORT_LINE: usize = 12;

/// Lines of short texts that end where a reader would not pause: inside a katakana word, a Latin word or a number, or with one or two
/// characters left for the last line. In running text of more lines nobody minds.
fn line_ends<'a>(page: &Page<'a>, rendered: &[RenderedText], said: &mut Said<'a>) {
	let katakana = |character: char| class(character) == Class::Katakana;
	let latin = |character: char| character.is_ascii_alphanumeric();
	let japanese = |character: &char| matches!(class(*character), Class::Kanji | Class::Hiragana | Class::Katakana);
	let mut found: Vec<(&'a str, String)> = Vec::new();
	for words in &page.texts {
		let (Element::Text { format, .. } | Element::Shape { format, .. }) = words.element else { continue; };
		let Some(drawn) = rendered.iter().find(|text| text.scope == "slide" && text.element_id == words.id) else { continue; };
		for (characters, spaces, ends) in paragraph_ends(words.text, format, drawn) {
			if !(2..=3).contains(&ends.len()) { continue; }
			for end in &ends[..ends.len() - 1] {
				let (before, behind) = (characters[*end - 1], characters[*end]);
				let word = |same: &dyn Fn(char) -> bool| {
					let start = characters[..*end].iter().rposition(|character| !same(*character)).map_or(0, |position| position + 1);
					let stop = characters[*end..].iter().position(|character| !same(*character)).map_or(characters.len(), |position| *end + position);
					characters[start..stop].iter().take(24).collect::<String>()
				};
				if spaces.contains(end) { continue; }
				if katakana(before) && katakana(behind) { found.push((words.id, format!("divides \"{}\"", word(&katakana)))); }
				else if latin(before) && latin(behind) { found.push((words.id, format!("divides \"{}\"", word(&latin)))); }
				else if class(before) == Class::Digit && "年月日時分秒件社名人倍円万億兆割%％".contains(behind) { found.push((words.id, format!("parts a number from \"{behind}\""))); }
			}
			let start = ends[ends.len() - 2];
			let (last, above) = (&characters[start..], start - ends.len().checked_sub(3).map_or(0, |line| ends[line]));
			// A word of its own below a short line, as in "請求書の / 発行".
			let word = || last.len() == 2 && above <= SHORT_LINE && pauses(&characters.iter().collect::<String>()).iter().any(|(at, cost)| *at == start && *cost < UNSOUND);
			if last.len() <= 2 && last.iter().any(japanese) && !word() { found.push((words.id, format!("leaves \"{}\" alone on its last line", last.iter().collect::<String>()))); }
		}
	}
	if found.is_empty() { return; }
	let mut ids: Vec<&str> = Vec::new();
	for (id, _) in &found { if !ids.contains(id) { ids.push(id); } }
	let shown = found.iter().take(3).map(|(id, what)| format!("{id} {what}")).collect::<Vec<_>>().join("; ");
	let more = if found.len() > 3 { format!("; and {} more", found.len() - 3) } else { String::new() };
	said.push(("LINE_ENDS", ids, format!("Lines end where a reader does not pause: {shown}{more}"), vec!["Shorten the text by a few characters, or make its box a little wider", "Or break the line yourself where the sense pauses"]));
}
