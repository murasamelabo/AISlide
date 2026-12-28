//! The slides that open, divide and close a deck, in pattern mode: cover, section, statement (a quotation too) and closing.
//!
//! Places, colors and alignment come from text templates: the layouts of the preset, or `preset_stages::plain` for a deck without them. This
//! module sets the words. It picks the size and the line breaks of the headline, lets a title grow when it needs more lines, and moves what
//! follows a text of unknown length. A slide has one headline: where a statement or a message is that headline, the title of the slide
//! becomes the small label above it.
use crate::{
    composition::CompositionBlock,
    composition_blocks::{quotation_mark, QUOTATION},
    composition_pattern::{caption_text, language, lines, overflow, required, run, tagged, Chrome},
    design::{Design, SlideLayout, Theme},
    design_tokens::{DesignTokens, Setting},
    layout_patterns::{Canvas, PlacedSlot, LEAD_BAND},
    line_ends::on_authored_lines,
    model::{Deck, Element, Placeholder, PlaceholderKind, TextFormat, VerticalAlign, valid_text},
    preset_stages::{foot, Kind, ATTRIBUTION, CLOSING_BAND, CLOSING_CARDS, DISPLAY_LINE, MAIN, META, NUMERAL, TITLE},
    rich_text::{plain_text, RichParagraph, RichRun, RunStyle, Spacing},
    Error, Result,
};
use std::collections::BTreeMap;

type Blocks = BTreeMap<String, CompositionBlock>;
type Frame = [f64; 4];

/// A composed stage slide: its elements, what the slide takes over from its design, and the slots left to the pattern composer.
pub(crate) struct Staged {
    pub elements: Vec<Element>,
    pub layout_id: Option<String>,
    /// Page color of a slide that carries its own design.
    pub background: Option<String>,
    pub rest: Vec<PlacedSlot>,
}

/// Which of these slides a pattern makes, if any.
pub(crate) fn kind(pattern: &str) -> Option<Kind> {
    match pattern { "structure/cover" => Some(Kind::Cover), "structure/section" => Some(Kind::Section), "focus/statement" | "text/quote" => Some(Kind::Statement), "structure/closing" => Some(Kind::Closing), _ => None }
}

/// What composing calls the texts of these slides, behind the ID of the composition.
const NAMES: [&str; 13] = ["title", "subtitle", "meta", "number", "statement", "quote", "message", "attribution", "statement-attribution", "quote-attribution", "message-attribution", "lead-message", "footer"];

/// Whether a text has one of these names.
pub(crate) fn is_named(id: &str) -> bool { NAMES.iter().any(|name| id.strip_suffix(name).is_some_and(|start| start.ends_with('-'))) }

fn text_ids(elements: &[Element]) -> impl Iterator<Item = &str> { elements.iter().filter(|element| matches!(element, Element::Text { .. })).map(|element| element.bounds().0) }

/// The ID of the composition that a slide has its texts from. Theirs begin with it and a hyphen.
pub(crate) fn start(elements: &[Element]) -> Option<&str> {
    ["-title", "-message", "-statement", "-quote"].into_iter().find_map(|name| text_ids(elements).find_map(|id| id.strip_suffix(name)))
}

/// The texts of a slide that carry the names that composing gives, each with its name. A slide has them from one composition.
pub(crate) fn composed(elements: &[Element]) -> BTreeMap<String, &'static str> {
    let Some(start) = start(elements) else { return BTreeMap::new(); };
    text_ids(elements).filter_map(|id| { let name = id.strip_prefix(start)?.strip_prefix('-')?; Some((id.to_owned(), *NAMES.iter().find(|known| **known == name)?)) }).collect()
}

/// How far up the page a title may grow.
pub(crate) const TITLE_TOP: f64 = 48.0;

/// Lines that a title takes at most, because five are a paragraph.
pub(crate) const TITLE_LINES: usize = 4;

/// Lines at display size that a title may take in `room`.
pub(crate) fn title_lines(room: f64, size: f64) -> usize { (room / (size * DISPLAY_LINE)).floor().clamp(1.0, TITLE_LINES as f64) as usize }

/// Lines a headline may take at its smallest size. More of them are a paragraph, which belongs into another pattern.
const HEADLINE_LINES: f64 = 6.0;

/// Line pitch of a subtitle of several lines, as a multiple of its size. Smaller type needs more air between its lines than display type.
const SUBTITLE_LINE: f64 = 1.35;

/// The lines of display text stand at a distance that goes with its size, as composing sets it. An edit that gives such a text another size and says
/// nothing about its lines means them too. Answers whether there was one.
pub(crate) fn follow_size(before: &Deck, after: &mut Deck) -> bool {
    /// The size of all words of a text and the exact distance of all its lines.
    fn pitched(element: &Element) -> Option<(f64, u32)> {
        let Element::Text { font_size, format, .. } = element else { return None; };
        let mut pitches = format.paragraphs.iter().filter(|line| !line.continued).map(|line| line.line_spacing);
        let Some(Spacing::Points(pitch)) = pitches.next()? else { return None; };
        let mut sizes = format.paragraphs.iter().flat_map(|line| &line.runs).filter(|run| !run.text.is_empty()).map(|run| run.style.font_size.unwrap_or(*font_size));
        let size = sizes.next()?;
        (pitches.all(|other| other == Some(Spacing::Points(pitch))) && sizes.all(|other| other == size)).then_some((size, pitch))
    }
    let composed = |size: f64, pitch: u32| [1.0, DISPLAY_LINE, SUBTITLE_LINE].iter().any(|leading| (size * leading * 75.0 - f64::from(pitch)).abs() <= 1.0);
    let mut any = false;
    for (index, slide) in after.slides.iter_mut().enumerate() {
        let Some(previous) = before.slides.get(index).filter(|previous| previous.id == slide.id).or_else(|| before.slides.iter().find(|previous| previous.id == slide.id)) else { continue; };
        for element in &mut slide.elements {
            let Some((size, pitch)) = pitched(element) else { continue; };
            let Some((was, had)) = previous.elements.iter().find(|previous| previous.bounds().0 == element.bounds().0).and_then(pitched) else { continue; };
            if size == was || pitch != had || !composed(was, had) { continue; }
            let Element::Text { format, .. } = element else { continue; };
            for line in &mut format.paragraphs { if let Some(Spacing::Points(value)) = &mut line.line_spacing { *value = ((f64::from(had) * size / was).round() as u32).clamp(1, 158_400); } }
            any = true;
        }
    }
    any
}

struct Stage<'a> {
    id: &'a str,
    tokens: &'a DesignTokens,
    theme: &'a Theme,
    fallback: Option<&'static str>,
    templates: Vec<Element>,
}

/// Display text with its line breaks, the height it takes, and whether each line ends where a reader would pause.
struct Set { paragraphs: Vec<RichParagraph>, height: f64, sound: bool }

pub(crate) fn compose(kind: Kind, tokens: &DesignTokens, theme: &Theme, id: &str, chrome: &Chrome<'_>, blocks: &Blocks, placed: Vec<PlacedSlot>, fallback: Option<&'static str>) -> Result<Staged> {
    let mut staged = Staged { elements: Vec::new(), layout_id: tokens.layout_id.clone(), background: None, rest: Vec::new() };
    let templates = templates(kind, tokens, theme, id, chrome.layouts, &mut staged)?;
    let stage = Stage { id, tokens, theme, fallback, templates };
    match kind {
        Kind::Cover => stage.cover(blocks, chrome, &mut staged)?,
        Kind::Section => stage.section(blocks, chrome, &mut staged)?,
        Kind::Statement => stage.statement(blocks, chrome, &mut staged)?,
        Kind::Closing => stage.closing(blocks, chrome, placed, &mut staged)?,
    }
    Ok(staged)
}

/// The text templates of a stage: those of its layout, or the ones that are drawn on the slide.
fn templates(kind: Kind, tokens: &DesignTokens, theme: &Theme, id: &str, layouts: &[SlideLayout], staged: &mut Staged) -> Result<Vec<Element>> {
    if tokens.setting != Setting::Second { return Ok(drawn(kind, tokens, theme, id, staged)); }
    let layout = layouts.iter().find(|layout| layout.id == kind.layout_id()).ok_or_else(|| Error::Invalid(format!("the deck has no layout {}; apply its design preset again", kind.layout_id())))?;
    staged.layout_id = Some(layout.id.clone());
    Ok(layout.elements.clone())
}

/// What a text slot holds: the size of its text, the full-width characters of a line, and its lines.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room { pub size: f64, pub characters: u32, pub lines: u32 }

impl Room { fn total(&self) -> u32 { self.characters * self.lines } }

/// A deck with a design and nothing else, which is all that the design tokens are made from.
pub(crate) fn shell(design: Design, canvas: Canvas) -> Deck {
    Deck { version: 1, title: String::new(), width: canvas.width, height: canvas.height, slides: Vec::new(), design: Some(design), embedded_fonts: Vec::new(), auxiliary_design: None }
}

/// What composing accepts in the text slots of these slides, from the frames, sizes and limits that it uses itself, in the design of the deck.
/// Where that is not known it is what every design of AISlide takes on this canvas. A section slide is counted with its large numeral, a closing
/// slide without an attribution. Other patterns have no entry, and neither has a deck with the first templates, which composes these slides as
/// it does all others.
pub(crate) fn rooms(pattern: &str, canvas: Canvas, design: Option<&Design>) -> Result<BTreeMap<&'static str, Room>> {
    let mut rooms: BTreeMap<&'static str, Room> = BTreeMap::new();
    let Some(kind) = kind(pattern) else { return Ok(rooms); };
    let mut designs: Vec<Design> = vec![design.cloned().unwrap_or_default()];
    if design.is_none() && canvas.width == 1280 && canvas.height == 720 { designs.extend(crate::design_presets::catalog()?.into_iter().map(|preset| preset.design)); }
    for design in designs {
        let deck = shell(design, canvas);
        let tokens = crate::design_tokens::resolve(&deck)?;
        if tokens.setting == Setting::First { continue; }
        let Some(design) = &deck.design else { continue; };
        let mut staged = Staged { elements: Vec::new(), layout_id: None, background: None, rest: Vec::new() };
        let theme = crate::design::layout_theme(design, tokens.layout_id.as_deref());
        let templates = templates(kind, &tokens, theme, "room", &design.layouts, &mut staged)?;
        let stage = Stage { id: "room", tokens: &tokens, theme, fallback: None, templates };
        for (slot, room) in stage.rooms(kind, pattern == "text/quote")? {
            if rooms.get(slot).is_none_or(|smallest| room.total() < smallest.total()) { rooms.insert(slot, room); }
        }
    }
    Ok(rooms)
}

/// The stage of a deck without a preset, put on the slide itself. Its decoration is one group, so that one click and one key remove it.
fn drawn(kind: Kind, tokens: &DesignTokens, theme: &Theme, id: &str, staged: &mut Staged) -> Vec<Element> {
    let canvas = (f64::from(tokens.canvas.width), f64::from(tokens.canvas.height));
    let voice = crate::design_presets::voice("", tokens.margin * 1280.0 / canvas.0, 36.0, 20.0);
    let [cover, section, statement, closing] = crate::preset_stages::plain(&voice, canvas, tokens.setting == Setting::Plain);
    let mut stage = match kind { Kind::Cover => cover, Kind::Section => section, Kind::Statement => statement, Kind::Closing => closing };
    // White words on the accent color, or dark ones where the theme has a light accent.
    if stage.band.is_some() || stage.background.as_deref() == Some("@accent1") {
        for element in &mut stage.texts { if let Element::Text { color, .. } = element { if color == "@lt1" { *color = crate::preset_stages::ink(theme).into(); } } }
    }
    staged.background = stage.background;
    if let Some(mut band) = stage.band { settle(&mut band, format!("{id}-band"), [0.0, 0.0]); staged.elements.push(band); }
    staged.elements.extend(grouped(format!("{id}-art"), stage.art.into_iter().chain(stage.mark).collect()));
    stage.texts
}

/// Gives a shape of the art its name on this slide and moves it to the origin of the group it goes into.
fn settle(shape: &mut Element, name: String, origin: [f64; 2]) {
    if let Element::Rect { id, x, y, .. } | Element::Polygon { id, x, y, .. } | Element::Shape { id, x, y, .. } = shape { *id = name; *x -= origin[0]; *y -= origin[1]; }
}

fn grouped(id: String, mut children: Vec<Element>) -> Option<Element> {
    let edges = children.iter().map(|child| { let (_, x, y, width, height) = child.bounds(); [x, y, x + width, y + height] })
        .reduce(|all, next| [all[0].min(next[0]), all[1].min(next[1]), all[2].max(next[2]), all[3].max(next[3])])?;
    let [x, y, width, height] = [edges[0], edges[1], edges[2] - edges[0], edges[3] - edges[1]];
    for (index, child) in children.iter_mut().enumerate() { settle(child, format!("{id}-{}", index + 1), [x, y]); }
    Some(Element::Group { id, x, y, width, height, view_width: width, view_height: height, children, visual: None })
}

/// The words of a block for a text whose look the design decides.
fn words(name: &str, block: &CompositionBlock) -> Result<Vec<RichParagraph>> {
    match block {
        CompositionBlock::Label { text } => { required(text, 200, "a label")?; Ok(lines(text)) }
        CompositionBlock::Callout { text } => { required(text, 400, "a callout")?; Ok(lines(text)) }
        CompositionBlock::Text { paragraphs } => {
            let paragraphs = tagged(paragraphs)?;
            if plain_text(&paragraphs).trim().is_empty() { return Err(Error::Invalid(format!("text slot {name} requires text"))); }
            Ok(paragraphs)
        }
        CompositionBlock::Emphasis { paragraphs, .. } => { let paragraphs = tagged(paragraphs)?; required(&plain_text(&paragraphs), 400, "an emphasis block")?; Ok(paragraphs) }
        other => Err(Error::Invalid(format!("slot {name} takes text; a {} block has none", other.kind_name()))),
    }
}

/// The sentence of a statement or quotation, and the source a quotation names in the same block.
fn sentence<'a>(block: &'a CompositionBlock, sourced: bool) -> Result<(&'a str, &'a str)> {
    match block {
        CompositionBlock::Statement { text } => { required(text, 400, "a statement")?; Ok((text, "")) }
        CompositionBlock::Quote { text, attribution } => {
            required(text, 400, "a quotation")?; valid_text(attribution, 200)?;
            if sourced { return Ok((text, "")); }
            if attribution.trim().is_empty() { return Err(Error::Invalid("quotations require an attribution; set quote.attribution or fill the attribution slot".into())); }
            Ok((text, attribution))
        }
        other => Err(Error::Invalid(format!("a headline needs a statement or quote block, not {}", other.kind_name()))),
    }
}

/// Digits or a very short mark ("01", "A", "2.1") are shown as a large numeral; "Part 1" is a line above the title.
fn numeral(value: &str) -> bool {
    let count = value.chars().count();
    (1..=3).contains(&count) && value.chars().any(char::is_alphanumeric) && value.chars().all(|character| character.is_ascii_graphic())
}

impl Stage<'_> {
    fn vertical(&self) -> f64 { f64::from(self.tokens.canvas.height) / 720.0 }

    fn template(&self, index: u32) -> Result<&Element> {
        self.templates.iter().find(|element| matches!(element, Element::Text { format, .. } if format.placeholder.as_ref().is_some_and(|placeholder| placeholder.index == index)))
            .ok_or_else(|| Error::Invalid(format!("the layout has no placeholder {index}; apply its design preset again")))
    }

    fn frame(&self, index: u32) -> Result<Frame> { let (_, x, y, width, height) = self.template(index)?.bounds(); Ok([x, y, width, height]) }

    fn size(&self, index: u32) -> Result<f64> { match self.template(index)? { Element::Text { font_size, .. } => Ok(*font_size), _ => Err(Error::Invalid("not a text template".into())) } }

    /// A text of the stage as an element of the slide. As a placeholder of the layout it keeps the place and the look of the layout; one with
    /// another frame keeps only the connection. `size` and `frame` are what it needs on this slide.
    fn text(&self, name: &str, index: u32, paragraphs: Vec<RichParagraph>, size: Option<f64>, frame: Option<Frame>) -> Result<Element> {
        crate::rich_text::validate_paragraphs(&paragraphs)?;
        let mut element = self.template(index)?.clone();
        if let Element::Text { id, x, y, width, height, text, font_size, format, .. } = &mut element {
            let moved = frame.filter(|frame| *frame != [*x, *y, *width, *height]);
            if let Some(frame) = moved { [*x, *y, *width, *height] = frame; }
            *id = format!("{}-{name}", self.id);
            *text = plain_text(&paragraphs);
            format.paragraphs = paragraphs;
            format.inherit_layout = self.tokens.setting == Setting::Second && moved.is_none();
            if let Some(size) = size.filter(|size| size != font_size) {
                if format.inherit_layout || size > 120.0 { for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) { run.style.font_size.get_or_insert(size); } }
                else { *font_size = size; }
            }
            if crate::rich_text::bare(&format.paragraphs) { format.paragraphs.clear(); }
            // Only the title is a placeholder where the layout has none to fill: it names the slide in the outline and for a screen reader.
            if match self.tokens.setting { Setting::Second => false, Setting::Plain => index != TITLE, _ => true } { format.placeholder = None; }
        }
        Ok(element)
    }

    /// A text that has no placeholder of its own, in the look of the template at `index`.
    fn aside(&self, name: &str, index: u32, paragraphs: Vec<RichParagraph>, size: f64, frame: Frame) -> Result<Element> {
        let mut element = self.text(name, index, paragraphs, None, Some(frame))?;
        if let Element::Text { font_size, bold, format, .. } = &mut element { *font_size = size; *bold = false; format.placeholder = None; format.inherit_layout = false; format.vertical = Default::default(); format.padding = None; }
        Ok(element)
    }

    fn overflow(&self, name: &str) -> Error { overflow(&format!("{}-{name}", self.id), self.fallback) }

    /// Height of a text in the look of a template at a size of its own.
    fn height(&self, index: u32, paragraphs: &[RichParagraph], width: f64, size: f64) -> Result<f64> {
        let Element::Text { bold, format, .. } = self.template(index)? else { return Err(Error::Invalid("not a text template".into())); };
        let format = TextFormat { font_family: format.font_family.clone(), paragraphs: paragraphs.to_vec(), ..Default::default() };
        crate::layout::text_height(&plain_text(paragraphs), width, size, *bold, &format, self.theme)
    }

    /// Text at one size, broken into at most `limit` lines where a reader would pause. `leading` is its line pitch in multiples of the size.
    fn set(&self, index: u32, value: &str, width: f64, size: f64, leading: f64, limit: usize) -> Result<Set> {
        let Element::Text { bold, format, .. } = self.template(index)? else { return Err(Error::Invalid("not a text template".into())); };
        let plain = TextFormat { font_family: format.font_family.clone(), ..Default::default() };
        let ruler = crate::layout::Ruler::new(size, *bold, &plain, self.theme);
        let broken = crate::balanced_lines::arrange(value, width, limit, &|piece| ruler.width(piece))?;
        // An exact pitch keeps the lines one text: PowerPoint multiplies a relative one with the line height of the font, which is half as much
        // again for Japanese fonts.
        let paragraph = RichParagraph { runs: vec![run(value, None)], line_spacing: Some(Spacing::Points((size * leading * 75.0).round() as u32)), ..Default::default() };
        let paragraphs = on_authored_lines(&paragraph, &broken.lines);
        let height = self.height(index, &paragraphs, width, size)?;
        Ok(Set { paragraphs, height, sound: broken.sound })
    }

    /// What this slide holds: see the function of the same name. Display text has an exact line pitch, and the lines of a subtitle are as high
    /// as the text engine makes them.
    fn rooms(&self, kind: Kind, quoted: bool) -> Result<Vec<(&'static str, Room)>> {
        let vertical = self.vertical();
        let room = |size: f64, width: f64, lines: f64| Room { size, characters: (width / size).floor() as u32, lines: lines.floor().max(0.0) as u32 };
        let display = |size: f64, width: f64, height: f64, most: f64| room(size, width, ((height + 1.0) / (size * DISPLAY_LINE)).min(most));
        let title = |above: f64| -> Result<Room> {
            let ([_, y, width, height], size) = (self.frame(TITLE)?, self.size(TITLE)?);
            let foot = match self.template(TITLE)? { Element::Text { format, .. } => foot(format), _ => 0.0 };
            Ok(display(size, width, y + height - foot - TITLE_TOP * vertical - above, 4.0))
        };
        let subtitle = || -> Result<Room> {
            let ([_, _, width, height], size) = (self.frame(MAIN)?, self.size(MAIN)?);
            Ok(room(size, width, height / self.height(MAIN, &lines("国"), width, size)?))
        };
        // A headline counts at its smallest size, which is the one that takes most words.
        let headline = |bottom: f64, indent: f64| -> Result<Room> {
            let [_, y, width, _] = self.frame(MAIN)?;
            Ok(display(self.size(MAIN)?.min(self.tokens.type_scale.statement), width - indent, bottom - y, HEADLINE_LINES))
        };
        let gap = (24.0 * vertical).round();
        Ok(match kind {
            Kind::Cover => vec![("title", title(0.0)?), ("subtitle", subtitle()?)],
            Kind::Section => vec![("title", title(self.frame(NUMERAL)?[3])?), ("subtitle", subtitle()?)],
            Kind::Statement if quoted => {
                let source = self.height(ATTRIBUTION, &lines("国"), self.frame(ATTRIBUTION)?[2], self.size(ATTRIBUTION)?)?.ceil() + 4.0;
                vec![("quote", headline(616.0 * vertical - source - gap, if self.tokens.setting == Setting::Foreign { (QUOTATION * vertical).round() } else { 0.0 })?)]
            }
            Kind::Statement => vec![("statement", headline(616.0 * vertical, 0.0)?)],
            Kind::Closing => vec![("message", headline((CLOSING_BAND - 24.0) * vertical, 0.0)?)],
        })
    }

    /// The title of a cover or section slide and the top of its text. It stands at the foot of its frame and grows upwards to `top` when
    /// it needs more lines than the frame holds. Beyond that it is refused, because a title is never made smaller.
    fn title(&self, block: &CompositionBlock, top: f64) -> Result<(Element, f64)> {
        let (value, source) = sentence(block, false)?;
        if !source.is_empty() { return Err(Error::Invalid("the title of a cover or section slide has no line for an attribution; use a statement block, or the pattern text/quote".into())); }
        let ([x, y, width, height], size) = (self.frame(TITLE)?, self.size(TITLE)?);
        let foot = match self.template(TITLE)? { Element::Text { format, .. } => foot(format), _ => 0.0 };
        let (bottom, line) = (y + height, y + height - foot);
        let room = line - top;
        let set = self.set(TITLE, value, width, size, DISPLAY_LINE, title_lines(room, size))?;
        if set.height > room + 1.0 { return Err(self.overflow("title")); }
        let needed = if set.height > height - foot { (((set.height + foot) / 8.0).ceil() * 8.0).min(room + foot) } else { height };
        Ok((self.text("title", TITLE, set.paragraphs, None, Some([x, bottom - needed, width, needed]))?, line - set.height))
    }

    /// The headline of a statement or closing slide and the bottom of its text: at display size where it fits on three lines, else a step
    /// smaller, and at the size of a statement on up to six lines, as far as there is room above `bottom`. A word divided between two lines
    /// disturbs a reader more than smaller type does, so a size at which that happens is taken only when it happens at all of them.
    fn headline(&self, name: &str, value: &str, frame: Frame, bottom: f64) -> Result<(Element, f64)> {
        let [x, y, width, height] = frame;
        let mut sizes = vec![self.size(MAIN)?];
        for size in [self.tokens.type_scale.title, self.tokens.type_scale.statement] { if sizes.last().is_some_and(|last| size < *last) { sizes.push(size); } }
        let smallest = sizes.len() - 1;
        let mut chosen: Option<(f64, Set)> = None;
        for (index, size) in sizes.into_iter().enumerate() {
            let pitch = size * DISPLAY_LINE;
            let room = (bottom - y).min(pitch * if index == smallest { HEADLINE_LINES } else { 3.0 } + 1.0);
            if room < pitch { continue; }
            let set = self.set(MAIN, value, width, size, DISPLAY_LINE, ((room + 1.0) / pitch).floor() as usize)?;
            if set.height > room + 1.0 { continue; }
            let sound = set.sound;
            if sound || chosen.is_none() { chosen = Some((size, set)); }
            if sound { break; }
        }
        let (size, set) = chosen.ok_or_else(|| self.overflow(name))?;
        let frame = [x, y, width, if set.height > height { set.height.ceil() } else { height }];
        let centered = matches!(self.template(MAIN)?, Element::Text { format, .. } if format.vertical == VerticalAlign::Middle);
        let end = y + if centered { (frame[3] + set.height) / 2.0 } else { set.height };
        Ok((self.text(name, MAIN, set.paragraphs, Some(size), Some(frame))?, end))
    }

    /// The words below the title of a cover or section slide. A text engine fills one line and goes on with the next, which leaves half a word
    /// or a single character alone, and below a title that is set with care that is what catches the eye. So a subtitle of more than one line
    /// is divided like the title. Words with a format of their own stay as they are written, and so do those that would not fit divided.
    fn subtitle(&self, block: &CompositionBlock) -> Result<Vec<RichParagraph>> {
        let ([_, _, width, height], size) = (self.frame(MAIN)?, self.size(MAIN)?);
        self.divided(words("subtitle", block)?, MAIN, [width, height], size)
    }

    fn divided(&self, written: Vec<RichParagraph>, index: u32, [width, height]: [f64; 2], size: f64) -> Result<Vec<RichParagraph>> {
        let value = plain_text(&written);
        if written != lines(&value) { return Ok(written); }
        let set = self.set(index, &value, width, size, SUBTITLE_LINE, (height / (size * SUBTITLE_LINE)).floor() as usize)?;
        Ok(if set.paragraphs.len() > written.len() && set.height <= height { set.paragraphs } else { written })
    }

    /// The slide title as the label above the headline. When both say the same, one is enough: the headline then is the title.
    fn label(&self, title: &str, headline: &mut Element, elements: &mut Vec<Element>) -> Result<()> {
        let same = |value: &str| value.split_whitespace().collect::<String>();
        if let Element::Text { text, format, .. } = headline {
            if same(text) == same(title) {
                if matches!(self.tokens.setting, Setting::Second | Setting::Plain) { format.placeholder = Some(Placeholder { kind: PlaceholderKind::Title, index: TITLE }); }
                format.inherit_layout = false;
                return Ok(());
            }
        }
        elements.push(self.text("title", TITLE, lines(title), None, None)?);
        Ok(())
    }

    /// The footer of a cover or section slide. Their layouts have no placeholder for it, so it is a line below their last text.
    fn footnote(&self, index: u32, value: &str, elements: &mut Vec<Element>) -> Result<()> {
        if value.is_empty() { return Ok(()); }
        let [x, y, width, height] = self.frame(index)?;
        let Element::Text { color, format, .. } = self.template(index)? else { return Err(Error::Invalid("not a text template".into())); };
        let frame = [x, y + height + (4.0 * self.vertical()).round(), width, (28.0 * self.vertical()).round()];
        let line = caption_text(format!("{}-footer", self.id), frame, value, self.tokens.type_scale.caption, color, false, format.alignment)?;
        elements.push(crate::composition_pattern::fitted(line, self.tokens.type_scale.minimum, false, self.theme)?);
        Ok(())
    }

    fn cover(&self, blocks: &Blocks, chrome: &Chrome<'_>, staged: &mut Staged) -> Result<()> {
        staged.elements.push(self.title(&blocks["title"], TITLE_TOP * self.vertical())?.0);
        let [_, mut end, width, _] = self.frame(MAIN)?;
        if let Some(block) = blocks.get("subtitle") {
            let subtitle = self.subtitle(block)?;
            end += self.height(MAIN, &subtitle, width, self.size(MAIN)?)?;
            staged.elements.push(self.text("subtitle", MAIN, subtitle, None, None)?);
        }
        if let Some(block) = blocks.get("meta") {
            // One line as a rule. A longer one grows upwards, because the footer stands below it.
            let meta = words("meta", block)?;
            let [x, y, width, height] = self.frame(META)?;
            let needed = self.height(META, &meta, width, self.size(META)?)?.ceil().max(height);
            if y + height - needed < end + 8.0 { return Err(self.overflow("meta")); }
            staged.elements.push(self.text("meta", META, meta, None, Some([x, y + height - needed, width, needed]))?);
        }
        self.footnote(META, chrome.footer, &mut staged.elements)
    }

    fn section(&self, blocks: &Blocks, chrome: &Chrome<'_>, staged: &mut Staged) -> Result<()> {
        let number = blocks.get("number").map(|block| words("number", block)).transpose()?;
        let edge = TITLE_TOP * self.vertical();
        match number {
            Some(paragraphs) if numeral(plain_text(&paragraphs).trim()) => {
                let [x, y, width, height] = self.frame(NUMERAL)?;
                // The frame is as high as the digits are large. That is more than a text frame may say, so the runs say it, up to their limit.
                let (value, size) = (plain_text(&paragraphs), height.min(400.0));
                let digits = RichParagraph { runs: vec![RichRun { text: value.trim().into(), style: RunStyle { font_size: Some(size), language: Some(language(&value).into()), ..Default::default() }, field: None }], line_spacing: Some(Spacing::Points((size * 75.0).round() as u32)), ..Default::default() };
                if self.height(NUMERAL, std::slice::from_ref(&digits), width, size)? > height + 1.0 { return Err(self.overflow("number")); }
                // A title of many lines pushes the numeral up, at most to the top edge.
                let (title, _) = self.title(&blocks["title"], edge + height)?;
                staged.elements.push(self.text("number", NUMERAL, vec![digits], None, Some([x, y.min((title.bounds().2 - height).floor()), width, height]))?);
                staged.elements.push(title);
            }
            Some(paragraphs) => {
                let [x, _, width, _] = self.frame(TITLE)?;
                let size = self.size(MAIN)?;
                let height = self.height(NUMERAL, &paragraphs, width, size)?.ceil();
                let gap = (12.0 * self.vertical()).round();
                let (title, top) = self.title(&blocks["title"], edge + height + gap)?;
                staged.elements.push(self.text("number", NUMERAL, paragraphs, Some(size), Some([x, (top - gap - height).round(), width, height]))?);
                staged.elements.push(title);
            }
            None => staged.elements.push(self.title(&blocks["title"], edge)?.0),
        }
        if let Some(block) = blocks.get("subtitle") { staged.elements.push(self.text("subtitle", MAIN, self.subtitle(block)?, None, None)?); }
        self.footnote(MAIN, chrome.footer, &mut staged.elements)
    }

    fn statement(&self, blocks: &Blocks, chrome: &Chrome<'_>, staged: &mut Staged) -> Result<()> {
        let name = if blocks.contains_key("quote") { "quote" } else { "statement" };
        let (value, source) = sentence(&blocks[name], blocks.contains_key("attribution"))?;
        let vertical = self.vertical();
        let gap = (24.0 * vertical).round();
        let mut frame = self.frame(MAIN)?;
        // Somebody's template has no mark for this slide, so a quotation there brings one along.
        let marked = (name == "quote" && self.tokens.setting == Setting::Foreign).then_some(frame[0]);
        if marked.is_some() { let indent = (QUOTATION * vertical).round(); frame[0] += indent; frame[2] -= indent; }
        // What follows the sentence, in the order it is read.
        let mut after = Vec::new();
        if let Some(block) = blocks.get("lead-message") {
            let size = self.size(TITLE)?.max(self.tokens.type_scale.body);
            after.push(("lead-message".to_owned(), self.divided(words("lead-message", block)?, ATTRIBUTION, [frame[2], size * SUBTITLE_LINE * 3.0 + 1.0], size)?, size));
        }
        if let Some(block) = blocks.get("attribution") { after.push(("attribution".into(), words("attribution", block)?, self.size(ATTRIBUTION)?)); }
        else if !source.is_empty() { after.push((format!("{name}-attribution"), lines(source), self.size(ATTRIBUTION)?)); }
        let heights = after.iter().map(|(_, paragraphs, size)| Ok(self.height(ATTRIBUTION, paragraphs, frame[2], *size)?.ceil() + 4.0)).collect::<Result<Vec<f64>>>()?;
        let bottom = 616.0 * vertical - heights.iter().map(|height| height + gap).sum::<f64>();
        let (mut headline, mut end) = self.headline(name, value, frame, bottom)?;
        self.label(chrome.title, &mut headline, &mut staged.elements)?;
        if let (Some(left), Element::Text { y, font_size, .. }) = (marked, &headline) { staged.elements.push(quotation_mark(format!("{}-{name}-mark", self.id), [left, y + font_size * 0.2], vertical, "@accent1")); }
        staged.elements.push(headline);
        for ((name, paragraphs, size), height) in after.into_iter().zip(heights) {
            let frame = [frame[0], (end + gap).round(), frame[2], height];
            staged.elements.push(if name == "attribution" { self.text(&name, ATTRIBUTION, paragraphs, None, Some(frame))? } else { self.aside(&name, ATTRIBUTION, paragraphs, size, frame)? });
            end = frame[1] + height;
        }
        Ok(())
    }

    fn closing(&self, blocks: &Blocks, chrome: &Chrome<'_>, placed: Vec<PlacedSlot>, staged: &mut Staged) -> Result<()> {
        let (value, source) = sentence(&blocks["message"], false)?;
        let vertical = self.vertical();
        let gap = (16.0 * vertical).round();
        let frame = self.frame(MAIN)?;
        let caption = self.tokens.type_scale.caption;
        let height = if source.is_empty() { 0.0 } else { self.height(TITLE, &lines(source), frame[2], caption)?.ceil() + 4.0 };
        let bottom = (CLOSING_BAND - 24.0) * vertical - if source.is_empty() { 0.0 } else { height + gap };
        let (mut headline, end) = self.headline("message", value, frame, bottom)?;
        self.label(chrome.title, &mut headline, &mut staged.elements)?;
        staged.elements.push(headline);
        if !source.is_empty() { staged.elements.push(self.aside("message-attribution", TITLE, lines(source), caption, [frame[0], (end + gap).round(), frame[2], height])?); }
        // The cards stand under the band, with a line in front where one is asked for. How tall they get depends on what is on them.
        let top = (CLOSING_CARDS * vertical).round();
        let body = self.tokens.frames.body;
        for mut slot in placed.into_iter().filter(|slot| slot.id != "message") {
            [slot.frame[1], slot.frame[3]] = if slot.id == "lead-message" { [top - gap, (LEAD_BAND * vertical).round()] } else { [top, body.y + body.height - top] };
            staged.rest.push(slot);
        }
        Ok(())
    }
}
