//! Where lines end that composing has ended itself: those of titles, of the large sentences on cover, section and closing slides, and of short texts
//! on cards. A text engine fills the first line and leaves what is left to the next one: "…最も早く始めら / れる". Composing ends the lines where a
//! reader pauses. The breaks stand in the paragraph, as Shift+Enter makes them, so that it stays one, and a space at a break stays in front of it.
//!
//! Such lines belong to certain words at one size, in one width and one typeface. When an edit or another design changes any of these, they are set
//! anew, unless somebody has ended them elsewhere.
use crate::{
    balanced_lines::{arrange, arrange_evenly},
    composition_pattern::{language, lines},
    composition_rhythm::{limits, poor_ends, LONG},
    composition_stage::{display_pitch, is_named, TITLE_LINES},
    design::{slide_theme, Theme},
    model::{Bullet, Deck, Element, PlaceholderKind, Slide, TextFormat},
    preset_stages::Kind,
    rich_text::{append, bare, plain_text, RichParagraph, RichRun, RunStyle},
    Error, Result,
};
use std::collections::HashMap;

/// Whether a character belongs to a script that is written without spaces.
pub(crate) fn wide(character: char) -> bool { language(character.encode_utf8(&mut [0; 4])) == "ja-JP" }

fn dense(text: &str) -> String { text.chars().filter(|character| !character.is_whitespace()).collect() }

fn said(line: &RichParagraph) -> String { line.runs.iter().map(|run| run.text.as_str()).collect() }

/// The words of a text box or a shape, and the size, weight and format of its frame.
fn content(element: &Element) -> Option<(&str, f64, bool, &TextFormat)> {
    match element {
        Element::Text { text, font_size, bold, format, .. } | Element::Shape { text, font_size, bold, format, .. } => Some((text, *font_size, *bold, format)),
        _ => None,
    }
}

fn words(element: &Element) -> &str { content(element).map_or("", |(text, ..)| text) }

pub(crate) fn divided(element: &Element) -> bool { content(element).is_some_and(|(.., format)| format.paragraphs.iter().any(|line| line.continued)) }

/// The lines of a text as its author or composing wrote them.
fn written(element: &Element) -> Vec<RichParagraph> {
    content(element).map_or_else(Vec::new, |(text, .., format)| if format.paragraphs.is_empty() { lines(text) } else { format.paragraphs.clone() })
}

fn fill(element: &mut Element, paragraphs: Vec<RichParagraph>) {
    let (Element::Text { text, format, .. } | Element::Shape { text, format, .. }) = element else { return; };
    *text = plain_text(&paragraphs);
    format.paragraphs = if bare(&paragraphs) { Vec::new() } else { paragraphs };
}

/// A paragraph on these lines, as Shift+Enter divides it. A space at a break stays at the end of its line, so that no character of the text is lost.
pub(crate) fn on_lines(paragraph: &RichParagraph, lines: &[String]) -> Vec<RichParagraph> {
    if lines.len() < 2 { return vec![paragraph.clone()]; }
    let mut letters = paragraph.runs.iter().flat_map(|run| run.text.chars().map(move |letter| (letter, run))).peekable();
    lines.iter().enumerate().map(|(index, line)| {
        let (mut runs, mut of): (Vec<RichRun>, Option<&RichRun>) = (Vec::new(), None);
        let mut rest = line.chars().count();
        while let Some((letter, run)) = letters.next_if(|(letter, _)| rest > 0 || letter.is_whitespace()) {
            rest = rest.saturating_sub(1);
            if !of.is_some_and(|of| std::ptr::eq(of, run)) { runs.push(RichRun { text: String::new(), style: run.style.clone(), field: None }); of = Some(run); }
            if let Some(last) = runs.last_mut() { last.text.push(letter); }
        }
        if index == 0 { RichParagraph { runs, ..paragraph.clone() } } else { RichParagraph { runs, continued: true, ..Default::default() } }
    }).collect()
}

/// The same for a paragraph of one run in which its author ended lines: what stands between two of these ends is a paragraph of its own.
pub(crate) fn on_authored_lines(text: &RichParagraph, lines: &[String]) -> Vec<RichParagraph> {
    let (run, mut rest, mut paragraphs) = (&text.runs[0], lines, Vec::with_capacity(lines.len()));
    for authored in run.text.split('\n').map(|line| line.trim_end_matches('\r')) {
        let (letters, mut count, mut taken) = (dense(authored).len(), 0, 0);
        for line in rest { count += 1; taken += dense(line).len(); if taken >= letters { break; } }
        let (own, others) = rest.split_at(count);
        paragraphs.extend(on_lines(&RichParagraph { runs: vec![RichRun { text: authored.into(), ..run.clone() }], ..text.clone() }, own));
        rest = others;
    }
    paragraphs
}

/// These lines with every paragraph whole.
fn whole(lines: &[RichParagraph]) -> Vec<RichParagraph> {
    let mut paragraphs: Vec<RichParagraph> = Vec::new();
    for line in lines {
        let Some(paragraph) = paragraphs.last_mut().filter(|_| line.continued) else { paragraphs.push(line.clone()); continue; };
        for run in &line.runs { if run.field.is_some() { paragraph.runs.push(run.clone()); } else { append(&mut paragraph.runs, run.text.clone(), run.style.clone()); } }
    }
    paragraphs
}

/// The words of a text as its author gave them to composing, which ended the lines inside its paragraphs.
pub(crate) fn authored(element: &Element) -> String { plain_text(&whole(&written(element))) }

/// A text with its paragraphs whole, as if composing had not ended any lines in them.
pub(crate) fn rejoined(element: &Element) -> Element {
    let mut next = element.clone();
    if divided(element) { fill(&mut next, whole(&written(element))); }
    next
}

/// A line break inside a paragraph: how many letters of the text stand before it, and the characters on both sides.
struct Break { at: usize, sides: [Option<char>; 2] }

fn breaks(lines: &[RichParagraph]) -> Vec<Break> {
    let mut at = 0;
    lines.windows(2).filter_map(|pair| {
        let [line, next] = [said(&pair[0]), said(&pair[1])];
        at += dense(&line).chars().count();
        pair[1].continued.then(|| Break { at, sides: [line.trim_end().chars().next_back(), next.trim_start().chars().next()] })
    }).collect()
}

/// Whether each line break of `now` is one of `was`. An edit leaves the breaks outside of the words that it changes in their places, and may take out
/// those between them. It is another matter where somebody moved, typed or took out another one.
fn kept(was: &[RichParagraph], now: &[RichParagraph]) -> bool {
    let [old, new] = [was, now].map(|lines| dense(&plain_text(lines)).chars().collect::<Vec<_>>());
    let start = old.iter().zip(&new).take_while(|(one, other)| one == other).count();
    let end = old.iter().rev().zip(new.iter().rev()).take(old.len().min(new.len()) - start).take_while(|(one, other)| one == other).count();
    // The place of a break among the letters that both texts have at their start or at their end.
    let place = |at: usize, count: usize| if at < start { Some((false, at)) } else { Some((true, count - at)).filter(|_| count - at < end) };
    let earlier = breaks(was);
    let mut rest = earlier.iter();
    for entry in breaks(now) {
        let own = place(entry.at, new.len());
        loop {
            let Some(other) = rest.next() else { return false; };
            let there = place(other.at, old.len());
            if there == own && (own.is_some() || other.sides[0] == entry.sides[0] || other.sides[1] == entry.sides[1]) { break; }
            if there.is_some() { return false; }
        }
    }
    rest.all(|other| place(other.at, old.len()).is_none())
}

/// Whether a space goes between two lines that somebody ended, when they are read as one. Some authors put a space between Japanese and Latin words
/// (`parted`) and some do not.
fn space_between(line: &str, next: &str, parted: bool) -> bool {
    let mut before = line.chars().rev();
    let (Some(last), Some(first)) = (before.next(), next.chars().next()) else { return false; };
    if last.is_whitespace() || first.is_whitespace() { return false; }
    // A compound is divided behind its hyphen or slash.
    let bound = matches!(last, '-' | '/' | '\u{2014}' | '\u{2015}') && before.next().is_some_and(|character| !character.is_whitespace());
    !bound && (!wide(last) && !wide(first) || wide(last) != wide(first) && parted)
}

fn parted(text: &str) -> bool {
    text.split('\n').any(|line| line.chars().collect::<Vec<_>>().windows(3).any(|three| three[1] == ' ' && wide(three[0]) != wide(three[2])))
}

/// The words of a text on one line. `title` is the title of its slide, which knows the spaces of a text that says the same.
pub(crate) fn joined(element: &Element, title: &str) -> String {
    let (text, lines) = (words(element), written(element));
    if lines.len() < 2 { return text.to_owned(); }
    if dense(text) == dense(title) { return title.to_owned(); }
    let parted = parted(text);
    let mut whole = String::new();
    for line in &lines {
        let own = said(line);
        // A break inside a paragraph has the space in front of it, unless somebody put it in the place of one.
        if space_between(&whole, &own, parted && !line.continued) { whole.push(' '); }
        whole.push_str(&own);
    }
    whole
}

/// What the lines of a text go by besides its words.
struct Frame<'a> { width: f64, height: f64, size: f64, bold: bool, format: TextFormat, theme: &'a Theme }

impl<'a> Frame<'a> {
    fn of(element: &Element, theme: &'a Theme) -> Option<Self> {
        let (_, size, bold, format) = content(element)?;
        let [_, _, width, height] = element.content_frame();
        Some(Self { width, height, size, bold, format: TextFormat { paragraphs: Vec::new(), ..format.clone() }, theme })
    }

    /// The size, weight and typeface of a paragraph, if all of it has the same and it is no entry of a list, whose lines are indented. One with a few
    /// bold words counts as bold, which is the wider of the two.
    fn look(&self, paragraph: &RichParagraph) -> Option<(f64, bool, TextFormat)> {
        let look = |run: &RichRun| (run.style.font_size.unwrap_or(self.size), run.style.font_family.clone().or_else(|| self.format.font_family.clone()));
        let (size, font_family) = look(paragraph.runs.first()?);
        let bold = paragraph.runs.iter().any(|run| run.style.bold.unwrap_or(self.bold));
        let even = paragraph.runs.iter().all(|run| run.field.is_none() && run.style.baseline.unwrap_or(0) == 0 && look(run) == (size, font_family.clone()));
        let indented = paragraph.bullet.unwrap_or(self.format.bullet) != Bullet::None || paragraph.margin_left.is_some() || paragraph.indent.is_some();
        (even && !indented).then(|| (size, bold, TextFormat { font_family, ..self.format.clone() }))
    }

    /// The number of lines that a text engine makes of these paragraphs, and their height. `None` without a font to go by.
    fn measured(&self, paragraphs: &[RichParagraph]) -> Result<Option<(usize, f64)>> {
        let format = TextFormat { paragraphs: paragraphs.to_vec(), ..self.format.clone() };
        match crate::layout::graph_rich_metrics(&plain_text(paragraphs), self.width, 4096.0, self.size, self.bold, &format, self.theme) {
            Err(Error::Unsupported(_)) => Ok(None),
            measured => measured.map(|measured| Some((measured.lines, f64::from(measured.measured_height)))),
        }
    }

    /// A paragraph on at most `limit` lines that end where a reader pauses, whether they do, and how many of them end inside a word, counted as in
    /// `balanced_lines::Lines`. One that cannot be divided so stays whole. The lines of a headline on a slide that opens, divides or closes the deck are
    /// about equally long; the distance between them tells which texts these are.
    fn arranged(&self, paragraph: &RichParagraph, limit: usize) -> Result<(Vec<RichParagraph>, bool, usize)> {
        let headline = self.look(paragraph).is_some_and(|(size, ..)| display_pitch(size, paragraph.line_spacing));
        self.arranged_as(paragraph, limit, headline)
    }

    fn arranged_as(&self, paragraph: &RichParagraph, limit: usize, even: bool) -> Result<(Vec<RichParagraph>, bool, usize)> {
        let arrange = if even { arrange_evenly } else { arrange };
        let Some((size, bold, format)) = self.look(paragraph) else { return Ok((vec![paragraph.clone()], false, 0)); };
        let ruler = crate::layout::Ruler::new(size, bold, &format, self.theme);
        match arrange(&said(paragraph), self.width, limit, &|piece| ruler.width(piece)) {
            Err(Error::Unsupported(_)) => Ok((vec![paragraph.clone()], false, 0)),
            set => set.map(|set| (on_lines(paragraph, &set.lines), set.sound, set.broken)),
        }
    }
}

/// Ends the lines of a text where a reader pauses, if it needs more than one. A text that somebody divided stays as it is, and so does one that
/// would need more lines than its frame holds, or than composing gives a title.
pub(crate) fn pause(element: &mut Element, theme: &Theme) -> Result<()> {
    let Some(frame) = Frame::of(element, theme) else { return Ok(()); };
    let written = written(element);
    if written.iter().any(|line| line.continued) { return Ok(()); }
    let Some((lines, height)) = frame.measured(&written)? else { return Ok(()); };
    let most = if element.bounds().0.ends_with("-title") { TITLE_LINES } else { usize::MAX };
    let room = (((frame.height + 1.0) * lines as f64 / height.max(1.0)).floor() as usize).min(most);
    let mut spare = room.saturating_sub(written.len());
    let mut divided = Vec::with_capacity(written.len() + 1);
    for paragraph in &written {
        let (lines, ..) = frame.arranged(paragraph, spare + 1)?;
        spare = (spare + 1).saturating_sub(lines.len());
        divided.extend(lines);
    }
    if divided.len() > written.len() { fill(element, divided); }
    Ok(())
}

/// A text with every paragraph whole. `None` where a line ends elsewhere than composing would end it in this typeface. The paragraphs of a title that a
/// text engine wraps are those for which its frame has no room otherwise.
fn undivided(element: &Element, title: bool, theme: &Theme) -> Result<Option<Element>> {
    let Some(frame) = Frame::of(element, theme) else { return Ok(None); };
    let written = written(element);
    let paragraphs = whole(&written);
    let mut wrapped = false;
    for (paragraph, lines) in paragraphs.iter().zip(written.chunk_by(|_, next| next.continued)) {
        if lines.len() > 1 {
            // The headlines of an earlier version end their lines as other texts do.
            let own = |set: (Vec<RichParagraph>, bool, usize)| set.0.iter().map(said).eq(lines.iter().map(said));
            if !own(frame.arranged(paragraph, lines.len())?) && !own(frame.arranged_as(paragraph, lines.len(), false)?) { return Ok(None); }
        } else if title {
            let Some((count, _)) = frame.measured(lines)? else { return Ok(None); };
            wrapped |= count > 1;
        }
    }
    let mut element = element.clone();
    if wrapped {
        // The frame may have no room for the lines that composing would give it.
        let mut set = element.clone();
        pause(&mut set, theme)?;
        if words(&set) != words(&element) { return Ok(None); }
    }
    if paragraphs.len() < written.len() { fill(&mut element, paragraphs); }
    Ok(Some(element))
}

/// A title that composing has put on a slide, which is a placeholder in every deck that has a design of AISlide or none.
fn is_title(element: &Element) -> bool {
    matches!(element, Element::Text { id, format, .. } if id.ends_with("-title") && format.placeholder.as_ref().is_some_and(|placeholder| placeholder.kind == PlaceholderKind::Title))
}

/// The title of a content slide whose lines end where composing ends them.
pub(crate) struct Title { slide: usize, id: String, words: String }

/// Joins the lines of these titles for a change of the design, which goes by their words, and names them.
pub(crate) fn join(deck: &mut Deck) -> Result<Vec<Title>> {
    let (mut titles, mut texts, usual) = (Vec::new(), Vec::new(), Theme::default());
    for (index, slide) in deck.slides.iter().enumerate() {
        if slide.layout_id.as_deref().and_then(Kind::of).is_some() { continue; }
        let theme = slide_theme(slide, deck.design.as_ref()).unwrap_or(&usual);
        for (place, element) in slide.elements.iter().enumerate().filter(|(_, element)| is_title(element)) {
            let Some(whole) = undivided(element, true, theme)? else { continue; };
            titles.push(Title { slide: index, id: element.bounds().0.to_owned(), words: words(&whole).to_owned() });
            texts.push((index, place, whole));
        }
    }
    put(deck, texts);
    Ok(titles)
}

/// Ends the lines of these titles in the design that the deck has now.
pub(crate) fn divide(deck: &mut Deck, titles: &[Title]) -> Result<()> {
    let (mut texts, usual) = (Vec::new(), Theme::default());
    for title in titles {
        let Some(slide) = deck.slides.get(title.slide) else { continue; };
        let Some(place) = slide.elements.iter().position(|element| element.bounds().0 == title.id && words(element) == title.words) else { continue; };
        let mut element = slide.elements[place].clone();
        pause(&mut element, slide_theme(slide, deck.design.as_ref()).unwrap_or(&usual))?;
        texts.push((title.slide, place, element));
    }
    put(deck, texts);
    Ok(())
}

fn put(deck: &mut Deck, texts: Vec<(usize, usize, Element)>) { for (slide, place, text) in texts { deck.slides[slide].elements[place] = text; } }

/// Sets the lines of the texts anew that composing ended, where an edit has changed what they go by, and says whether there were any.
pub(crate) fn follow(before: &Deck, after: &mut Deck) -> Result<bool> {
    let earlier: HashMap<&str, &Slide> = before.slides.iter().map(|slide| (slide.id.as_str(), slide)).collect();
    let (mut texts, usual) = (Vec::new(), Theme::default());
    for (index, slide) in after.slides.iter().enumerate() {
        let Some(previous) = earlier.get(slide.id.as_str()) else { continue; };
        let themes = [slide_theme(previous, before.design.as_ref()), slide_theme(slide, after.design.as_ref())].map(|theme| theme.unwrap_or(&usual));
        for (place, now) in slide.elements.iter().enumerate() {
            let id = now.bounds().0;
            let same = |element: &&Element| element.bounds().0 == id;
            let Some(was) = previous.elements.get(place).filter(same).or_else(|| previous.elements.iter().find(same)) else { continue; };
            // A title that has stood on a single line may need two now. Of the other texts the breaks tell.
            let title = is_title(now) || id == "headline" && slide.layout_id.as_deref() == Some(crate::guided::LAYOUT_ID);
            if !title && !divided(was) || alike(was, now) && same_fonts(themes) { continue; }
            texts.extend(anew(was, now, title, themes)?.map(|text| (index, place, text)));
        }
    }
    let set = !texts.is_empty();
    put(after, texts);
    Ok(set)
}

/// The text `now` with its lines set anew. `None` where they stay, because composing did not end those of `was`, or an edit has ended them elsewhere.
pub(crate) fn anew(was: &Element, now: &Element, title: bool, [old, new]: [&Theme; 2]) -> Result<Option<Element>> {
    if undivided(was, title, old)?.is_none() { return Ok(None); }
    let (earlier, lines) = (written(was), written(now));
    let same = dense(words(was)) == dense(words(now));
    let alone = |lines: &[RichParagraph]| lines.iter().filter(|line| !line.continued).count() == 1;
    let paragraphs = if divided(now) {
        if !kept(&earlier, &lines) { return Ok(None); }
        let paragraphs = whole(&lines);
        // Nobody can set the lines of a list, or of words in several sizes, anew. They stay as long as each of them holds its words.
        let Some(frame) = Frame::of(now, new) else { return Ok(None); };
        let fixed = paragraphs.iter().zip(lines.chunk_by(|_, next| next.continued)).any(|(paragraph, lines)| lines.len() > 1 && frame.look(paragraph).is_none());
        if fixed && frame.measured(&lines)?.is_some_and(|(count, _)| count == lines.len()) { return Ok(None); }
        paragraphs
    } else if same && divided(was) && looks(&whole(&earlier)) == looks(&lines) || !title && !(alone(&earlier) && alone(&lines)) {
        // Somebody took the breaks out and did nothing else, or wrote paragraphs of which nobody knows what they stand for.
        return Ok(None);
    } else { lines.clone() };
    let mut element = now.clone();
    if title || is_named(now.bounds().0) {
        fill(&mut element, paragraphs);
        pause(&mut element, new)?;
    } else {
        let short: Vec<bool> = lines.chunk_by(|_, next| next.continued).map(|lines| lines.len() > 1 || !divided(now)).collect();
        fill(&mut element, again(paragraphs, &short, now, new)?);
    }
    Ok((words(&element) != words(now)).then_some(element))
}

/// The looks of the runs of a text. Not everybody who writes one says its language.
fn looks(lines: &[RichParagraph]) -> Vec<RunStyle> {
    lines.iter().flat_map(|line| &line.runs).map(|run| RunStyle { language: None, alternative_language: None, ..run.style.clone() }).collect()
}

/// The paragraphs of a text on a card, the `short` ones divided anew as `composition_rhythm` divides them. They take more lines than a text engine makes
/// of them only where that keeps the words whole and the frame has the room.
fn again(paragraphs: Vec<RichParagraph>, short: &[bool], element: &Element, theme: &Theme) -> Result<Vec<RichParagraph>> {
    let Some(frame) = Frame::of(element, theme) else { return Ok(paragraphs); };
    let mut set: Vec<Vec<RichParagraph>> = paragraphs.into_iter().map(|paragraph| vec![paragraph]).collect();
    for at in 0..set.len() {
        let paragraph = set[at][0].clone();
        let count = if short.get(at) == Some(&true) { frame.measured(&set[at])?.map_or(1, |(count, _)| count) } else { 1 };
        if !(2..=LONG).contains(&count) { continue; }
        let mut torn = None;
        for limit in limits(count) {
            let (lines, sound, broken) = frame.arranged(&paragraph, limit)?;
            if lines.len() < 2 { continue; }
            if !sound {
                let known = match torn { Some(known) => known, None => { let mut alone = element.clone(); fill(&mut alone, vec![paragraph.clone()]); poor_ends(&alone, theme)? } };
                if broken >= known { continue; }
            }
            let taller = lines.len() > count;
            let whole = std::mem::replace(&mut set[at], lines);
            if taller && frame.measured(&set.concat())?.is_none_or(|(_, height)| height > frame.height + 1.0) { set[at] = whole; continue; }
            torn = Some(broken);
            if sound { break; }
        }
    }
    Ok(set.concat())
}

/// Whether two states of a text have all in common that its lines go by.
pub(crate) fn alike(was: &Element, now: &Element) -> bool {
    let (Some((text, size, bold, format)), Some((words, now_size, now_bold, look))) = (content(was), content(now)) else { return false; };
    text == words && size == now_size && bold == now_bold && format.font_family == look.font_family && format.paragraphs == look.paragraphs && was.content_frame() == now.content_frame()
}

pub(crate) fn same_fonts([old, new]: [&Theme; 2]) -> bool {
    let (old, new) = (&old.fonts, &new.fonts);
    old.major == new.major && old.minor == new.minor && old.east_asian == new.east_asian && old.complex_script == new.complex_script
}
