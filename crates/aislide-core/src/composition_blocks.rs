//! What stands in the slots of a content slide: how tall each block wants to be at its width, and its elements in the frame that it gets. The two
//! belong together, because a box is as tall as its content needs.
use crate::{
    composition::{CompositionBlock, ImageFit},
    composition_cards::{Crown, Figure, Marks},
    composition_pattern::{lines, part, required, tagged, Spare},
    composition_rhythm::{measure, placed, settled, spaced, text_format, times, Ends, Look, Rhythm, LABEL_PITCH},
    composition_table::Grid,
    design::Theme,
    design_tokens::{DesignTokens, EmphasisPlacement, EmphasisSpec, EmphasisStrength, EmphasisStyle, Setting, Surface},
    graphs::GraphIcon,
    layout_patterns::{heights::Need, Frame, PlacedSlot, LEAD_BAND, MESSAGE_BAND},
    model::{Crop, Element, TextAlign, TextFormat, TextPadding, VerticalAlign, valid_text, validate_rows},
    parts::PartSpec,
    rich_text::{open_line, plain_text, RichParagraph},
    vector::PathCommand,
    visual::{ShapeAdjustment, VisualStyle},
    Error, Result,
};
use std::{cell::{Cell, RefCell}, collections::BTreeMap};

pub(crate) type Blocks = BTreeMap<String, CompositionBlock>;

/// Cards and tiles grow in steps of this height, so that they do not jump by a few pixels from slide to slide.
const STEP: f64 = 16.0;
/// Text beside a visual stands at its middle when it fills less than this part of its height. A larger text size may fill no more either.
pub(crate) const FULL: f64 = 0.6;
/// The part of a picture that may be cut off at both sides together so that it fills its slot. A photo bears that. A screenshot or a diagram,
/// which comes as PNG, has words up to its edges.
fn spare(mime_type: &str) -> f64 { if mime_type == "image/jpeg" { 0.3 } else { 0.0 } }

/// What is cut off so that a picture of one shape fills a frame of another, as a part of its width or height.
fn lost(picture: f64, frame: f64) -> f64 { 1.0 - (picture / frame).min(frame / picture) }

/// What a block asks for at its width, and what tells whether a larger text size would do it good.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked {
    pub need: Need,
    /// Lines of labels and messages. A larger size that adds one makes the slide harder to read, not easier.
    pub labels: usize,
    /// Characters (in full-width ones) on the lines of running text that takes several of them.
    pub measure: f64,
    /// Lines of short texts that end inside a word, or that have only a character or two.
    pub poor: usize,
    /// Height of the text itself.
    pub text: f64,
}

impl Asked {
    pub(crate) fn of(need: Need) -> Self { Self { need, labels: 0, measure: f64::INFINITY, poor: 0, text: need.least } }
}

/// `Asked::measure` for `count` paragraphs that take `lines` lines of `characters` each. A text of two lines can bear shorter ones, because
/// the eye goes back to the start of a line only once.
pub(crate) fn line_length(characters: f64, lines: usize, count: usize) -> f64 { if lines <= count { f64::INFINITY } else if lines <= count * 2 { characters * 4.0 / 3.0 } else { characters } }

/// What stands beside a slot.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place {
    /// A chart, a diagram, a picture or a table.
    pub visual: bool,
    /// A card or a tile.
    pub boxed: bool,
    /// Something of the same width right below it, such as a caption.
    pub footed: bool,
}

/// How a text stands in its slot.
#[derive(Clone, Copy, PartialEq)]
enum Manner { Open, Card, Band, Lead }

/// What an area of a slide is for. The design decides its color, its corners and its frame.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tone {
    /// A card, a tile or the name of a lane.
    Card,
    /// The sentence that the slide comes down to.
    Message,
    /// A name on the accent color.
    Name,
}

/// Sizes that several blocks of a slide share, and frames that depend on what a neighbor became.
#[derive(Default)]
pub(crate) struct Shared {
    /// Metrics, by slot.
    pub metrics: BTreeMap<String, Figure>,
    /// By how much the text of a card that is taller than its words need stands lower than its padding says, by slot.
    pub lifts: BTreeMap<String, f64>,
}

impl Shared {
    pub(crate) fn lift(&self, slot: &str) -> f64 { self.lifts.get(slot).copied().unwrap_or(0.0) }
}

/// What a slide holds, whatever its text size.
#[derive(Clone, Copy)]
pub(crate) struct Content<'a> {
    pub slots: &'a [PlacedSlot],
    pub blocks: &'a Blocks,
    /// Width and height of the pictures, by slot.
    pub pictures: &'a BTreeMap<String, [f64; 2]>,
    pub marks: &'a Marks,
}

/// One way to set a slide: the tokens of the deck at the text size of this slide, and the distance of its lines.
pub(crate) struct Page<'a> {
    pub tokens: DesignTokens,
    pub theme: &'a Theme,
    pub id: &'a str,
    pub rhythm: Rhythm,
    /// The text size of the design, which this slide may exceed.
    pub usual: f64,
    pub content: Content<'a>,
    /// Text size of a table that has to match the labels of the diagram beside it.
    pub paired: Option<f64>,
    /// How many of the smaller sizes a table has to give up to.
    pub smaller: usize,
    /// What gives way to a table.
    pub spare: Spare,
    /// By how many steps the names of lanes give way, up to `NAMES`.
    pub small_names: usize,
    /// Cards without any explanation on the whole slide: their labels are its text and not larger than text.
    pub bare: bool,
    /// Nothing but a few words on each card of the slide, which makes them tiles.
    pub tiles: bool,
    /// Color of the explanation on a card.
    pub secondary: &'static str,
    /// Color of captions and other small print on the page.
    pub quiet: &'static str,
    /// Color of words on the accent color.
    pub on_accent: &'static str,
    /// Color of a name or a message that stands on the page without an area: the accent color where that can be read.
    pub strong: &'static str,
    /// Color of the frame around a card.
    pub border: String,
    /// The heads of the cards, measured once for each width.
    pub crowns: RefCell<Vec<Crown>>,
    /// The size of the names of the lanes, found once.
    pub lanes: Cell<Option<f64>>,
    /// The space beside them, found once.
    pub inset: Cell<Option<f64>>,
}

/// Charts, diagrams, pictures and tables: what a text beside them explains.
pub(crate) fn visual(block: &CompositionBlock) -> bool {
    matches!(block, CompositionBlock::Chart { .. } | CompositionBlock::Image { .. } | CompositionBlock::Table { .. }) || managed(block)
}

pub(crate) fn managed(block: &CompositionBlock) -> bool {
    matches!(block, CompositionBlock::Steps { .. } | CompositionBlock::Comparison { .. } | CompositionBlock::Graph { .. } | CompositionBlock::Part { .. })
}

/// The part of a slot ID in front of its number: `step-2` is a `step`.
pub(crate) fn role(id: &str) -> &str { id.split('-').next().unwrap_or(id) }

pub(crate) fn even(value: f64) -> f64 { (value / 2.0).round() * 2.0 }

fn frame_of(frame: Frame) -> [f64; 4] { [frame.x, frame.y, frame.width, frame.height] }

/// The contrast that words in an accent color need: the name of a card, a lane or a message at any size, and what is large or a bold sentence, such as the
/// number of a tile.
pub(crate) const NAME: f64 = 4.5;
pub(crate) const LARGE: f64 = 3.0;

pub(crate) fn contrast(ink: &str, ground: &str, theme: &Theme) -> f64 {
    crate::design::contrast(ink, ground, Some(theme)).unwrap_or(1.0)
}

pub(crate) fn rectangle(id: String, frame: [f64; 4], fill: &str) -> Element {
    Element::Rect { id, x: frame[0], y: frame[1], width: frame[2], height: frame[3], fill: fill.into(), visual: None }
}

/// A line that divides or connects without being looked at itself.
pub(crate) fn hairline(id: String, frame: [f64; 4], color: &str, opacity: f64) -> Element {
    Element::Rect { id, x: frame[0], y: frame[1], width: frame[2], height: frame[3], fill: color.into(), visual: Some(VisualStyle { opacity: Some(opacity), ..Default::default() }) }
}

/// A dot with a ring in the color of the page around it.
pub(crate) fn disc(id: String, [x, y, side]: [f64; 3], fill: &str, ring: &str) -> Element {
    Element::Shape { id, x, y, width: side, height: side, preset: "ellipse".into(), fill: fill.into(), stroke: ring.into(), stroke_width: 3.0, rotation: 0.0, text: String::new(), font_size: 16.0, color: fill.into(), bold: false, format: TextFormat::default(), visual: None }
}

/// An area that carries words: its color and how much of it covers what is below, the radius of its corners in px, and the color of a thin frame
/// around all of it. `size` is the text size for whoever writes on it.
pub(crate) fn area(id: String, [x, y, width, height]: [f64; 4], (fill, opacity): (&str, Option<f64>), radius: f64, border: Option<&str>, size: f64) -> Element {
    let side = width.min(height);
    let round = (radius > 0.0).then(|| ShapeAdjustment { name: "adj".into(), value: (radius.min(side / 2.0) / side * 100_000.0).round() as i32 });
    let preset = if round.is_some() { "roundRect" } else { "rect" };
    let visual = (round.is_some() || opacity.is_some()).then(|| VisualStyle { opacity, adjustments: round.into_iter().collect(), ..Default::default() });
    Element::Shape { id, x, y, width, height, preset: preset.into(), fill: fill.into(), stroke: border.unwrap_or(fill).into(), stroke_width: if border.is_some() { FRAME } else { 0.0 }, rotation: 0.0,
        text: String::new(), font_size: size, color: "@dk1".into(), bold: false, format: TextFormat::default(), visual }
}

/// An opening quotation mark, drawn so that it looks the same with every font. `scale` is 1 on a page of 720 px.
pub(crate) fn quotation_mark(id: String, [x, y]: [f64; 2], scale: f64, fill: &str) -> Element {
    let height = 32.0 * scale;
    let commands = [0.0, 0.8].into_iter().flat_map(|across: f64| {
        let at = |left: f64, down: f64| [x + (across + left) * height, y + down * height];
        let curve = |[a, b]: [f64; 2], [c, d]: [f64; 2], [e, f]: [f64; 2]| PathCommand::Cubic { control1: at(a, b), control2: at(c, d), point: at(e, f) };
        [PathCommand::Move { point: at(0.6, 0.0) }, curve([0.22, 0.1], [0.0, 0.36], [0.0, 0.7]), curve([0.0, 0.88], [0.13, 1.0], [0.3, 1.0]), curve([0.47, 1.0], [0.6, 0.88], [0.6, 0.71]),
            curve([0.6, 0.55], [0.48, 0.43], [0.32, 0.43]), curve([0.29, 0.43], [0.27, 0.43], [0.25, 0.44]), curve([0.3, 0.28], [0.44, 0.17], [0.66, 0.1]), PathCommand::Close]
    }).collect();
    crate::preset_stages::outline(id, commands, fill)
}

pub(crate) fn text(id: String, frame: [f64; 4], paragraphs: Vec<RichParagraph>, look: Look) -> Result<Element> {
    crate::rich_text::validate_paragraphs(&paragraphs)?;
    let [x, y, width, height] = frame;
    Ok(Element::Text { id, x, y, width, height, text: plain_text(&paragraphs), font_size: look.size, color: look.color.into(), bold: look.bold, format: text_format(paragraphs, look), visual: None })
}

/// The most characters of a message.
pub(crate) const MESSAGE_TEXT: usize = 400;
/// The most characters of the small print of a report: all four strings of a body.
const NOTE_TEXT: usize = 1000;

/// What the author wrote into a slot has to be there, short enough and complete, whatever size it gets.
pub(crate) fn check(slot: &PlacedSlot, block: &CompositionBlock, blocks: &Blocks, attributed: bool) -> Result<()> {
    match block {
        CompositionBlock::Cards { items, columns } => {
            if items.is_empty() || items.len() > 6 { return Err(Error::Limit("composition cards require 1-6 items".into())); }
            if matches!(slot.kind, "card" | "tile") && items.len() != 1 { return Err(Error::Invalid(format!("{} slot {} holds one card; use a panel slot or one card per slot", slot.kind, slot.id))); }
            if columns.is_some_and(|columns| !(1..=3).contains(&columns) || columns > items.len()) { return Err(Error::Invalid("composition cards require 1-3 columns, not more than the item count".into())); }
            for item in items {
                valid_text(&item.label, 80)?; valid_text(&item.detail, 400)?;
                if item.label.trim().is_empty() && item.detail.trim().is_empty() { return Err(Error::Invalid("composition cards require a label or detail".into())); }
            }
            for (index, icon) in items.iter().enumerate().filter_map(|(index, item)| item.icon.as_ref().map(|icon| (index, icon))) { check_icon(&format!("{}: items[{index}]", slot.id), icon)?; }
        }
        CompositionBlock::Callout { text } => required(text, MESSAGE_TEXT, "a callout")?,
        CompositionBlock::Text { paragraphs } => if plain_text(&tagged(paragraphs)?).trim().is_empty() { return Err(Error::Invalid(format!("text slot {} requires text", slot.id))); },
        CompositionBlock::Emphasis { paragraphs, .. } => required(&plain_text(&tagged(paragraphs)?), MESSAGE_TEXT, "an emphasis block")?,
        CompositionBlock::Statement { text } => required(text, MESSAGE_TEXT, "a statement")?,
        CompositionBlock::Quote { text, attribution } => {
            required(text, 400, "a quotation")?; valid_text(attribution, 200)?;
            if !attributed && attribution.trim().is_empty() && !blocks.contains_key("attribution") { return Err(Error::Invalid("quotations require an attribution; set quote.attribution or fill the attribution slot".into())); }
        }
        CompositionBlock::Metric { value, label, detail, icon } => {
            required(value, 40, "metric value")?; required(label, 120, "metric label")?; valid_text(detail, 240)?;
            if let Some(icon) = icon { check_icon(&slot.id, icon)?; }
        }
        CompositionBlock::Label { text } => required(text, if slot.id == "note" { NOTE_TEXT } else { 200 }, "a label")?,
        CompositionBlock::Image { alt, caption, .. } => { required(alt, 500, "image alt text")?; valid_text(caption, 200)?; }
        CompositionBlock::Picture { .. } => return Err(crate::stage_picture::misplaced(&slot.id)),
        CompositionBlock::Table { rows, highlight } => {
            validate_rows(rows)?;
            if let Some(column) = highlight.filter(|column| *column == 0 || *column >= rows[0].len()) { return Err(Error::Invalid(format!("table highlight {column} is not one of the columns behind the first; they are counted from 0, and this table has {}", rows[0].len()))); }
        }
        CompositionBlock::Chart { .. } | CompositionBlock::Steps { .. } | CompositionBlock::Comparison { .. } | CompositionBlock::Graph { .. } | CompositionBlock::Part { .. } => {}
    }
    Ok(())
}

/// The checks that parts apply to their icons, with the place of the icon in the error.
fn check_icon(place: &str, icon: &GraphIcon) -> Result<()> {
    crate::graphs::validate_icon(icon).and_then(|()| crate::media::inspect_raster(&icon.base64, &icon.mime_type).map(drop)).map_err(|error| Error::Invalid(format!("icon of {place}: {error}")))
}

impl<'a> Page<'a> {
    pub(crate) fn new(tokens: &DesignTokens, theme: &'a Theme, id: &'a str, rhythm: Rhythm, content: Content<'a>) -> Self {
        let mut set = tokens.clone();
        let larger = rhythm.size / tokens.type_scale.body;
        set.type_scale.body = rhythm.size;
        if rhythm.enlarged {
            set.type_scale.metric = even(tokens.type_scale.metric * larger);
            if !rhythm.snug { for padding in [&mut set.card.padding, &mut set.card.band_padding] { *padding = (*padding * larger / 4.0).round() * 4.0; } }
        }
        if rhythm.tight {
            for padding in [&mut set.card.padding, &mut set.card.band_padding] { *padding = (*padding * 2.0 / 3.0 / 4.0).round() * 4.0; }
            for gap in [&mut set.gaps.peer, &mut set.gaps.support, &mut set.gaps.contrast] { *gap = gap.min(set.gaps.tight); }
        }
        // Somebody's own template keeps its text color; what a theme calls its second dark color may be anything there. What a slide is read
        // for has to be darker than small print.
        let ratio = |ground: &str| contrast(tokens.colors.muted, ground, theme);
        let quieter = |ground: &str, least: f64| if tokens.setting != Setting::Foreign && ratio(ground) >= least { tokens.colors.muted } else { tokens.colors.ink };
        let strong = if contrast(tokens.colors.accent, tokens.colors.background, theme) >= NAME { tokens.colors.accent } else { tokens.colors.ink };
        Self {
            secondary: quieter(tokens.card.fill, 6.0), quiet: quieter(tokens.colors.background, 4.5), on_accent: crate::preset_stages::ink(theme), strong, border: crate::parts::border(theme), crowns: RefCell::default(), lanes: Cell::default(), inset: Cell::default(),
            usual: tokens.type_scale.body, tokens: set, theme, id, rhythm, content, paired: None, smaller: 0, spare: Spare::default(), small_names: 0, bare: false, tiles: false,
        }
    }

    pub(crate) fn vertical(&self) -> f64 { crate::design_tokens::scale(self.tokens.canvas) }

    pub(crate) fn briefing(&self) -> bool { self.tokens.source == "component:technical_briefing" }

    /// Whether the slide may carry marks of its own beside the cards: lines, numbers and tints that somebody's template does not know.
    pub(crate) fn marked(&self) -> bool { self.tokens.setting != Setting::Foreign && !self.briefing() }

    pub(crate) fn size(&self) -> f64 { self.tokens.type_scale.body }

    pub(crate) fn look(&self) -> Look { Look { size: self.size(), color: self.tokens.colors.ink, bold: false, major: false, align: TextAlign::Left, vertical: VerticalAlign::Top } }

    /// A label stands out from the text below it by weight and a little by size, and stays below the title of the slide.
    pub(crate) fn label_size(&self) -> f64 {
        let size = self.size();
        // On the accent color it stands out at any size.
        if self.briefing() || self.bare || self.rhythm.plain || self.heads() { return size; }
        (size + 4.0 * self.vertical()).min(even(self.tokens.type_scale.title * 0.82)).max(size)
    }

    /// Whether the names of cards stand on heads in the accent color.
    pub(crate) fn heads(&self) -> bool { self.tokens.card.surface == Surface::Header && !self.briefing() }

    /// Whether cards and messages have no area of their own.
    pub(crate) fn open(&self) -> bool { self.tokens.card.surface == Surface::Open && !self.briefing() }

    pub(crate) fn running(&self, paragraphs: Vec<RichParagraph>) -> Vec<RichParagraph> {
        if self.rhythm.plain { return paragraphs; }
        spaced(paragraphs, &self.rhythm, self.marked().then_some(self.tokens.colors.accent))
    }

    /// The frame in which a short text ends its lines well without getting taller.
    pub(crate) fn ends(&self, paragraphs: &[RichParagraph], width: f64, look: Look) -> Result<Ends> { self.ends_in(paragraphs, [width, 0.0], look) }

    /// The same for a text that may fill a frame of this height.
    pub(crate) fn ends_in(&self, paragraphs: &[RichParagraph], frame: [f64; 2], look: Look) -> Result<Ends> { if self.rhythm.plain { Ok(Ends { width: frame[0], poor: 0 }) } else { settled(paragraphs, frame, look, self.theme) } }

    /// The same with line breaks in the sentences that no width ends well.
    pub(crate) fn placed(&self, paragraphs: Vec<RichParagraph>, frame: [f64; 2], look: Look) -> Result<(Vec<RichParagraph>, Ends)> { if self.rhythm.plain { Ok((paragraphs, Ends { width: frame[0], poor: 0 })) } else { placed(&paragraphs, frame, look, self.theme) } }

    pub(crate) fn stepped(&self, height: f64) -> f64 { let step = STEP * self.vertical(); if self.rhythm.tight { height.ceil() } else { (height / step).ceil() * step } }

    pub(crate) fn padding(&self, slot: &PlacedSlot) -> f64 { if slot.kind == "tile" { self.tokens.card.band_padding } else { self.tokens.card.padding } }

    /// Whether a block is seen as a box, so that open text beside it has to find the line of its first words.
    pub(crate) fn boxes(&self, slot: &PlacedSlot, block: &CompositionBlock, place: Place) -> bool {
        !self.briefing() && match block {
            CompositionBlock::Cards { .. } | CompositionBlock::Metric { .. } => true,
            CompositionBlock::Label { .. } => slot.kind == "tile",
            CompositionBlock::Text { .. } | CompositionBlock::Callout { .. } => self.manner(slot, place) == Manner::Card,
            _ => false,
        }
    }

    fn manner(&self, slot: &PlacedSlot, place: Place) -> Manner {
        match slot.kind {
            _ if slot.id == "lead-message" => Manner::Lead,
            "band" => Manner::Band,
            "card" => Manner::Card,
            // Beside a chart or a picture a box would compete with it for the first look.
            "panel" if !place.visual || self.rhythm.plain => Manner::Card,
            _ => Manner::Open,
        }
    }

    // ---- What the blocks ask for ----

    pub(crate) fn asked(&self, slot: &PlacedSlot, block: &CompositionBlock, place: Place) -> Result<Asked> {
        let [_, _, width, first] = slot.frame;
        let filling = || Asked::of(Need::filling((first * self.rhythm.visual).floor().max(slot.min[1] - 8.0)));
        Ok(match block {
            CompositionBlock::Cards { items, columns } => self.cards_asked(slot, items, *columns)?,
            CompositionBlock::Callout { text } => self.text_asked(slot, lines(text), width, place)?,
            CompositionBlock::Text { paragraphs } => self.text_asked(slot, tagged(paragraphs)?, width, place)?,
            CompositionBlock::Emphasis { paragraphs, emphasis } => {
                let paragraphs = self.message_words(slot, tagged(paragraphs)?, width, emphasis)?;
                if slot.id == "lead-message" { return self.message_asked(&paragraphs, width, &lead_spec(emphasis)?, self.lead_size(), EmphasisPlacement::Lead, LEAD_BAND); }
                let band = slot.kind == "band";
                self.message_asked(&paragraphs, width, emphasis, if band { self.message_size() } else { self.size() }, EmphasisPlacement::Bottom, if band { MESSAGE_BAND } else { 0.0 })?
            }
            CompositionBlock::Label { text } => self.label_asked(slot, text, width)?,
            CompositionBlock::Metric { .. } => self.metric_asked(slot, block)?,
            CompositionBlock::Image { fit, mime_type, caption, .. } => {
                // Equal columns can differ by a pixel, and the pictures in them still have one height.
                let across = self.picture_row(slot).iter().map(|(other, ..)| other.frame[2]).fold(width, f64::max);
                let (picture, below) = ((across / self.picture_shape(slot)).round().max(1.0), self.caption_room(caption, width)?);
                let natural = picture + below;
                let most = match fit { ImageFit::Contain => natural, ImageFit::Auto => (picture / (1.0 - spare(mime_type))).floor() + below, ImageFit::Cover => f64::INFINITY };
                let least = (first * self.rhythm.visual).floor().max(slot.min[1] + below).min(natural);
                Asked::of(Need { least, natural: if *fit == ImageFit::Cover { least } else { natural }, ample: natural.max(least), most, boxed: false })
            }
            CompositionBlock::Table { rows, highlight } => Asked::of(self.table(slot, rows, *highlight)?.need()),
            CompositionBlock::Chart { .. } | CompositionBlock::Steps { .. } | CompositionBlock::Comparison { .. } | CompositionBlock::Graph { .. } | CompositionBlock::Part { .. } => filling(),
            CompositionBlock::Statement { .. } | CompositionBlock::Quote { .. } | CompositionBlock::Picture { .. } => filling(),
        })
    }

    /// Text in the way of its slot. Rows of steps, takeaways and definitions take some air above and below, so that they fill the page together.
    fn text_asked(&self, slot: &PlacedSlot, paragraphs: Vec<RichParagraph>, width: f64, place: Place) -> Result<Asked> {
        match self.manner(slot, place) {
            Manner::Lead => self.message_asked(&self.running(paragraphs), width, &lead_spec(&Default::default())?, self.lead_size(), EmphasisPlacement::Lead, LEAD_BAND),
            Manner::Band if self.briefing() => self.message_asked(&self.message_words(slot, paragraphs, width, &Default::default())?, width, &Default::default(), self.message_size(), EmphasisPlacement::Bottom, MESSAGE_BAND),
            Manner::Band => {
                let (paragraphs, look, sides) = self.message(paragraphs);
                let inner = width - sides * 2.0;
                let measured = measure(&paragraphs, inner, look, self.theme)?;
                let height = (f64::from(measured.measured_height) + self.tokens.card.band_padding.max(12.0) * 1.5).max(self.least(MESSAGE_BAND));
                Ok(Asked { labels: measured.lines, poor: self.ends(&paragraphs, inner, look)?.poor, ..Asked::of(Need::fixed((height / 8.0).ceil() * 8.0)) })
            }
            Manner::Card => { let paragraphs = self.headed(paragraphs); self.card_asked(slot, &paragraphs, self.heading(&paragraphs), width) }
            Manner::Open => {
                let paragraphs = self.running(paragraphs);
                let measured = measure(&paragraphs, width, self.look(), self.theme)?;
                let tall = |measured: f32| f64::from(measured).ceil() + 2.0;
                let height = tall(measured.measured_height);
                let line = line_length(width / self.size(), measured.lines, paragraphs.len());
                let need = if self.row(slot) { self.spread(height, if role(&slot.id) == "detail" { height } else { height.max(MARKER * self.vertical()) }) } else {
                    // The frame is only as tall as the words, so they ask for the lines as well that keep them whole, and beside a card for
                    // what is above its first line.
                    let (set, ends) = self.placed(paragraphs.clone(), [width, f64::from(self.tokens.canvas.height)], self.look())?;
                    let above = if self.level(place) { self.first(0.0).ceil() } else { 0.0 };
                    Need { least: height, ..Need::fixed(tall(measure(&set, ends.width, self.look(), self.theme)?.measured_height).max(height) + above) }
                };
                Ok(Asked { need, labels: 0, measure: line, poor: self.ends(&paragraphs, width, self.look())?.poor, text: height })
            }
        }
    }

    /// One of several rows below each other, with `height` px of text. Each of them takes some air above and below, so that they fill the page
    /// together.
    fn spread(&self, height: f64, least: f64) -> Need {
        let natural = least.max(height + 12.0 * self.vertical());
        let ample = natural + self.size() * 1.2;
        Need { least, natural, ample, most: ample, boxed: false }
    }

    /// Whether a text is one of several rows below each other, each with its number or its label.
    pub(crate) fn row(&self, slot: &PlacedSlot) -> bool { slot.kind == "text" && matches!(role(&slot.id), "step" | "takeaway" | "detail") }

    fn label_asked(&self, slot: &PlacedSlot, value: &str, width: f64) -> Result<Asked> {
        if slot.kind == "band" && slot.id != "note" { return self.text_asked(slot, lines(value), width, Place::default()); }
        let (paragraphs, look) = self.label_look(slot, value)?;
        let inset = self.label_inset(slot);
        let measured = measure(&paragraphs, width - inset * 2.0, look, self.theme)?;
        let height = f64::from(measured.measured_height).ceil() + 2.0;
        let need = match role(&slot.id) {
            _ if slot.kind == "tile" && self.tiles => self.tile(height - 2.0, inset * 2.0, width),
            _ if slot.kind == "tile" => self.boxed(height - 2.0, inset * 2.0),
            // The names of the lanes stand beside the diagram whose lanes they name, each at the middle of its share. Beside rows they get as
            // small as those ask, so they need no more than their smallest size takes.
            "lane" if self.small_names > 0 || self.lane_rows().is_some() => Need::filling(self.lane_height(slot, value, width, self.tokens.type_scale.caption)?),
            "lane" => Need::filling(height + inset),
            // An index takes the height of the card beside it.
            "entry" if !self.briefing() => self.spread(height, height),
            _ => Need::fixed(height),
        };
        // The names of lanes get smaller where they would divide a word. Other labels have the size of the text beside them.
        let poor = if role(&slot.id) == "lane" { 0 } else { self.ends(&paragraphs, width - inset * 2.0, look)?.poor };
        Ok(Asked { need, labels: measured.lines, measure: f64::INFINITY, poor, text: height })
    }

    /// The room between the edge of a label and its words.
    fn label_inset(&self, slot: &PlacedSlot) -> f64 { if slot.kind == "tile" { self.tokens.card.band_padding } else if self.lane(slot) { self.lane_inset() } else { 0.0 } }

    /// The size of the names of all lanes: the largest one, from that of the slide down to that of captions, at which none of them divides a word in
    /// its narrow column. A word that is longer than the column is divided in any case; then it is the one that divides the fewest.
    pub(crate) fn lane_size(&self) -> Result<f64> {
        if let Some(size) = self.lanes.get() { return Ok(size); }
        self.name_lanes(None)?;
        Ok(self.lanes.get().unwrap_or(self.size()))
    }

    /// The names of the lanes and their slots.
    fn names(&self) -> Vec<(&PlacedSlot, &str)> {
        self.content.slots.iter().filter(|slot| role(&slot.id) == "lane")
            .filter_map(|slot| match self.content.blocks.get(&slot.id) { Some(CompositionBlock::Label { text }) => Some((slot, text.as_str())), _ => None }).collect()
    }

    /// Finds that size, beside rows of `room` px the largest one at which every name also stands in its row. Returns what is wrong all the same:
    /// whether a name is too tall for its row, and how badly the lines end.
    pub(crate) fn name_lanes(&self, room: Option<f64>) -> Result<(bool, usize)> {
        let (caption, step, names) = (self.tokens.type_scale.caption, 2.0 * self.vertical(), self.names());
        let (mut size, mut best) = (self.size(), (self.size(), (true, usize::MAX)));
        loop {
            let mut faults = (false, 0);
            for (slot, name) in &names {
                if let Some(room) = room {
                    let (height, poor) = self.name_in(slot, name, size, room)?;
                    faults = (faults.0 || height > room, faults.1 + poor);
                    continue;
                }
                let (paragraphs, look) = self.label_in(slot, name, size);
                faults.1 += self.ends(&paragraphs, slot.frame[2] - self.label_inset(slot) * 2.0, look)?.poor;
            }
            // The smallest size is also the one for names that no size sets in their rows.
            if faults < best.1 || best.1.0 && size <= caption { best = (size, faults); }
            if faults == (false, 0) || size <= caption { break; }
            size = (size - step).max(caption);
        }
        self.lanes.set(Some(best.0));
        Ok(best.1)
    }

    /// The height of a name in `size` as it is drawn beside a row of `room` px, and how badly its lines end.
    fn name_in(&self, slot: &PlacedSlot, name: &str, size: f64, room: f64) -> Result<(f64, usize)> {
        let ((paragraphs, look), inset) = (self.label_in(slot, name, size), self.label_inset(slot));
        let (paragraphs, ends) = self.placed(paragraphs, [slot.frame[2] - inset * 2.0, room - inset / 2.0], look)?;
        Ok((f64::from(measure(&paragraphs, ends.width, look, self.theme)?.measured_height).ceil() + 2.0 + inset / 2.0, ends.poor))
    }

    /// The heights at which the names of the lanes have good line ends in the smallest size, and how badly they end even so.
    pub(crate) fn whole_names(&self) -> Result<(Vec<f64>, usize)> {
        let names = self.names().into_iter().map(|(slot, name)| self.name_in(slot, name, self.tokens.type_scale.caption, 4096.0)).collect::<Result<Vec<_>>>()?;
        Ok((names.iter().map(|(height, _)| *height).collect(), names.iter().map(|(_, poor)| poor).sum()))
    }

    /// The height of the name of a lane beside a row: its lines and a little air. In the last step it is all that the check of a finished slide asks.
    pub(crate) fn lane_height(&self, slot: &PlacedSlot, name: &str, width: f64, size: f64) -> Result<f64> {
        let ((paragraphs, look), inset) = (self.label_in(slot, name, size), self.label_inset(slot));
        let height = f64::from(measure(&paragraphs, width - inset * 2.0, look, self.theme)?.measured_height);
        Ok(if self.plain_names() { height - 1.0 } else { height.ceil() + 2.0 + inset / 2.0 })
    }

    /// Top and height of the rows that the lanes name, as parts of the height of the diagram. `None` where it has another number of rows, or none
    /// that are known before it is arranged.
    pub(crate) fn lane_rows(&self) -> Option<Vec<[f64; 2]>> {
        let Some(CompositionBlock::Graph { input }) = self.content.blocks.get("canvas") else { return None };
        let lanes = self.content.slots.iter().filter(|slot| role(&slot.id) == "lane").count();
        input.rows().filter(|rows| rows.len() == lanes)
    }

    /// Whether a label is the head of a lane and may have a surface of its own.
    fn lane(&self, slot: &PlacedSlot) -> bool { role(&slot.id) == "lane" && self.marked() && !self.plain_names() }

    /// The room beside the name of a lane. Without a surface it starts at the edge like the rest of the slide. There is less of it where a long word would be divided
    /// even in the smallest size.
    fn lane_inset(&self) -> f64 {
        if self.open() || self.plain_names() { return 0.0; }
        if let Some(inset) = self.inset.get() { return inset; }
        let mut words = Vec::new();
        for (slot, name) in self.names() {
            for word in name.split_whitespace().filter(|word| !crate::composition_rhythm::east_asian(word)) {
                let (paragraphs, look) = self.label_in(slot, word, self.tokens.type_scale.caption);
                if let Ok(measured) = measure(&paragraphs, 4096.0, look, self.theme) { words.push(slot.frame[2] - f64::from(measured.measured_width)); }
            }
        }
        // The first one of those that divide the fewest words.
        let inset = LANE[self.small_names.saturating_sub(1)..].iter().copied().min_by_key(|inset| words.iter().filter(|spare| **spare < inset * 2.0).count()).unwrap_or(0.0);
        self.inset.set(Some(inset));
        inset
    }

    /// Whether the names of lanes are nothing but captions on the page, the last step before they are refused.
    fn plain_names(&self) -> bool { self.small_names == NAMES }

    /// A box with `text` px of text in it and `around` px of margins above and below.
    pub(crate) fn boxed(&self, text: f64, around: f64) -> Need {
        let least = (text + around + 2.0).ceil();
        let natural = self.stepped(least);
        // Nobody sees how tall a card without an area is, only how far the lines beside it reach.
        if self.open() { return Need { least, natural, ample: natural, most: (least * 1.5).max(natural), boxed: true }; }
        // Room to breathe, but no empty half: a long text needs no more of it than a short one.
        let ample = ((around + text + (text * 0.5).min(self.size() * 3.5)) / (STEP * self.vertical())).floor() * STEP * self.vertical();
        Need { least, natural, ample: ample.max(natural), most: (least * 2.0).max(natural), boxed: true }
    }

    /// The text of a message with a rule or a surface. In the briefing profile the message has one place and one height on every slide, so that
    /// its text gives up its air before it takes more room.
    fn message_words(&self, slot: &PlacedSlot, paragraphs: Vec<RichParagraph>, width: f64, spec: &EmphasisSpec) -> Result<Vec<RichParagraph>> {
        let loose = self.running(paragraphs.clone());
        if !self.briefing() || slot.kind != "band" || slot.id == "lead-message" { return Ok(loose); }
        let asked = self.message_asked(&loose, width, spec, self.message_size(), EmphasisPlacement::Bottom, MESSAGE_BAND)?;
        Ok(if asked.need.natural > (MESSAGE_BAND * self.vertical()).round() { paragraphs } else { loose })
    }

    /// The least height of a message that has this one on a page of 720 px. Beside a table that needs all the room it has no more on a larger page than its
    /// words take.
    fn least(&self, least: f64) -> f64 { least * if self.spare.dense { self.vertical().min(1.0) } else { self.vertical() } }

    /// An emphasized text with its rule or its surface, at least `least` px tall on a page of 720 px.
    fn message_asked(&self, paragraphs: &[RichParagraph], width: f64, spec: &EmphasisSpec, size: f64, placement: EmphasisPlacement, least: f64) -> Result<Asked> {
        // The decoration takes the same height from every frame.
        let probe = Frame { x: 0.0, y: 0.0, width, height: 1000.0 };
        let layout = crate::design_tokens::emphasis_layout_at(&self.tokens, probe, spec, placement)?;
        let look = Look { size: layout.text_size.unwrap_or(size), ..self.look() };
        let measured = measure(paragraphs, layout.text_frame.width, look, self.theme)?;
        let height = f64::from(measured.measured_height).ceil() + 2.0 + probe.height - layout.text_frame.height;
        let least = if self.spare.quiet && placement == EmphasisPlacement::Lead { 0.0 } else { self.least(least).round() };
        Ok(Asked { labels: measured.lines, ..Asked::of(Need::fixed(height.max(least))) })
    }

    // ---- Text ----

    /// Size of the sentence under the title. The claim that is read first is never smaller than the text below it.
    fn lead_size(&self) -> f64 {
        if self.spare.quiet { let sizes = self.table_sizes(); return sizes[self.smaller.min(sizes.len() - 1)]; }
        let size = 24.0 * self.vertical();
        if self.briefing() || self.rhythm.plain { size } else { size.max(self.size()) }
    }

    fn message_size(&self) -> f64 { let size = 20.0 * self.vertical(); if self.briefing() { size } else { size.max(self.size()) } }

    /// `color` for words that reach this contrast with it on `ground`, and the ink for others.
    pub(crate) fn readable(&self, color: &'static str, ground: &str, least: f64) -> &'static str { if contrast(color, ground, self.theme) >= least { color } else { self.tokens.colors.ink } }

    /// Words that have the accent color in a design without areas. Where the ink stands for an accent that cannot be read they say so, though the whole
    /// text has it, so that they get the accent back in a theme where it can be read: see `restage::accents`.
    fn meant(&self, mut paragraphs: Vec<RichParagraph>) -> Vec<RichParagraph> {
        if self.open() && self.strong == self.tokens.colors.ink {
            for run in paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| run.style.bold != Some(true)) { run.style.color.get_or_insert_with(|| self.strong.into()); }
        }
        paragraphs
    }

    /// The words of the message below the body with their look, and the room left and right of them. One sentence is bold as a whole, unless
    /// its author has marked some of its words.
    fn message(&self, paragraphs: Vec<RichParagraph>) -> (Vec<RichParagraph>, Look, f64) {
        let colors = self.tokens.colors;
        let mut paragraphs = paragraphs;
        if !self.rhythm.plain { paragraphs = spaced(paragraphs, &self.rhythm, (self.marked() && !self.heads()).then_some(colors.accent)); }
        if self.heads() { self.legible(&mut paragraphs, colors.ink); }
        let whole = paragraphs.len() == 1 && paragraphs[0].runs.iter().all(|run| run.style.bold.is_none());
        let color = if self.open() { self.strong } else if self.heads() { colors.background } else { colors.ink };
        // The sentence starts on the left edge of the words on the cards.
        (self.meant(paragraphs), Look { color, bold: whole, vertical: VerticalAlign::Middle, ..self.look() }, if self.open() { 0.0 } else { self.tokens.card.padding })
    }

    /// On an area in a strong color, a color that the author chose for the page may be hard to read. Such words take the color of the others.
    pub(crate) fn legible(&self, paragraphs: &mut [RichParagraph], ground: &str) {
        for run in paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) { if run.style.color.as_ref().is_some_and(|color| contrast(color, ground, self.theme) < 4.5) { run.style.color = None; } }
    }

    // ---- Areas ----

    /// The area of a card, a message or a name, without words.
    pub(crate) fn ground(&self, id: String, frame: [f64; 4], tone: Tone) -> Element {
        let (colors, card) = (self.tokens.colors, self.tokens.card);
        let (fill, opacity) = match (tone, card.surface) {
            (Tone::Name, _) => (colors.accent, None),
            // What lies below it is known in our own designs only.
            (Tone::Message, Surface::Tint) if self.tokens.setting != Setting::Foreign => (colors.accent, Some(MESSAGE)),
            (Tone::Message, Surface::Outline) => (colors.surface, None),
            (Tone::Message, Surface::Header) => (colors.ink, None),
            _ => (card.fill, None),
        };
        let framed = tone == Tone::Card && card.surface == Surface::Outline;
        area(id, frame, (fill, opacity), card.radius, framed.then_some(self.border.as_str()), self.size())
    }

    /// An area with its words. Where the design has no areas, the words stand on the page in the same place.
    pub(crate) fn area(&self, id: String, frame: [f64; 4], tone: Tone, paragraphs: Vec<RichParagraph>, padding: TextPadding, look: Look) -> Result<Element> {
        crate::rich_text::validate_paragraphs(&paragraphs)?;
        padding.validate(frame[2], frame[3]).map_err(|_| Error::Invalid(format!("{id} is too small for its padding; use a larger slot or another pattern")))?;
        if self.open() && tone != Tone::Name { return text(id, [frame[0] + padding.left, frame[1] + padding.top, frame[2] - padding.left - padding.right, frame[3] - padding.top - padding.bottom], paragraphs, look); }
        let mut area = self.ground(id, frame, tone);
        if let Element::Shape { text, font_size, color, bold, format, .. } = &mut area {
            *text = plain_text(&paragraphs); *font_size = look.size; *color = look.color.into(); *bold = look.bold;
            *format = TextFormat { padding: Some(padding), ..text_format(paragraphs, look) };
        }
        Ok(area)
    }

    /// The words and the look of a label. Names of rows, entries and lanes are read as text; captions are smaller and quieter.
    fn label_look(&self, slot: &PlacedSlot, value: &str) -> Result<(Vec<RichParagraph>, Look)> {
        let size = if role(&slot.id) == "lane" && !self.rhythm.plain { self.lane_size()? } else { self.size() };
        Ok(self.label_in(slot, value, size))
    }

    /// The same with the names of lanes in `size`.
    fn label_in(&self, slot: &PlacedSlot, value: &str, size: f64) -> (Vec<RichParagraph>, Look) {
        let caption = Look { size: self.tokens.type_scale.caption, color: self.quiet, ..self.look() };
        if self.rhythm.plain && slot.kind != "tile" { return (lines(value), Look { color: self.tokens.colors.muted, vertical: VerticalAlign::Middle, ..caption }); }
        if self.plain_names() && role(&slot.id) == "lane" { return (lines(value), Look { color: self.tokens.colors.ink, vertical: VerticalAlign::Middle, ..caption }); }
        let ink = if self.heads() { self.on_accent } else if self.open() { self.strong } else { self.tokens.colors.ink };
        let look = match (slot.kind, role(&slot.id)) {
            ("tile", _) => Look { color: ink, bold: true, align: TextAlign::Center, vertical: VerticalAlign::Middle, ..self.look() },
            (_, "lane") => Look { size, color: if self.lane(slot) { ink } else { self.tokens.colors.ink }, bold: true, vertical: VerticalAlign::Middle, ..self.look() },
            (_, "label" | "heading") if !self.briefing() => Look { bold: true, ..self.look() },
            (_, "entry") if !self.briefing() => Look { bold: true, vertical: VerticalAlign::Middle, ..self.look() },
            _ => caption,
        };
        // A name stands on the first line of its explanation, so both have the same distance of lines.
        let pitch = if role(&slot.id) == "label" { self.rhythm.pitch } else { LABEL_PITCH };
        let paragraphs = lines(value).into_iter().map(|paragraph| RichParagraph { line_spacing: Some(times(pitch)), ..paragraph }).collect();
        (if slot.kind == "tile" || self.lane(slot) { self.meant(paragraphs) } else { paragraphs }, look)
    }

    // ---- Elements ----

    /// The elements of a block in `frame`; a managed part comes back as its definition.
    pub(crate) fn draw(&self, slot: &PlacedSlot, block: &CompositionBlock, frame: [f64; 4], place: Place, shared: &Shared) -> Result<(Vec<Element>, Option<PartSpec>)> {
        let id = format!("{}-{}", self.id, slot.id);
        let colors = self.tokens.colors;
        let scale = self.tokens.type_scale;
        let mut elements = Vec::new();
        match block {
            CompositionBlock::Cards { items, columns } => elements.extend(self.cards(slot, &id, frame, items, *columns, shared.lift(&slot.id))?),
            CompositionBlock::Callout { text } => elements.extend(self.words(slot, id, frame, lines(text), place, shared)?),
            CompositionBlock::Text { paragraphs } => elements.extend(self.words(slot, id, frame, tagged(paragraphs)?, place, shared)?),
            CompositionBlock::Emphasis { paragraphs, emphasis } => {
                let paragraphs = self.message_words(slot, tagged(paragraphs)?, frame[2], emphasis)?;
                if slot.id == "lead-message" { elements.extend(self.emphasized(id, frame, paragraphs, &lead_spec(emphasis)?, self.lead_size(), EmphasisPlacement::Lead, false)?); }
                else { elements.extend(self.emphasized(id, frame, paragraphs, emphasis, if slot.kind == "band" { self.message_size() } else { self.size() }, EmphasisPlacement::Bottom, true)?); }
            }
            CompositionBlock::Steps { .. } | CompositionBlock::Comparison { .. } | CompositionBlock::Graph { .. } | CompositionBlock::Part { .. } => return Ok((elements, Some(part(block, frame, self.theme, scale.body)?))),
            CompositionBlock::Statement { text: value } => {
                let body = frame_of(self.tokens.frames.body);
                let centered = frame[2] < body[2] - 1.0 && ((frame[0] + frame[2] / 2.0) - (body[0] + body[2] / 2.0)).abs() < 1.0;
                elements.push(text(id, frame, lines(value), Look { size: scale.statement, bold: true, major: true, align: if centered { TextAlign::Center } else { TextAlign::Left }, vertical: VerticalAlign::Middle, ..self.look() })?);
            }
            CompositionBlock::Quote { text: value, attribution } => {
                // The composer moves an attribution into its slot where the pattern has one.
                let source = if attribution.trim().is_empty() || slot.id == "quote" { "" } else { attribution };
                let indent = (QUOTATION * self.vertical()).round();
                let height = if source.is_empty() { 0.0 } else { (open_line(scale.caption) * 2.0 + 4.0).ceil() };
                let (paragraphs, look) = (lines(value), Look { size: scale.statement, major: true, vertical: VerticalAlign::Middle, ..self.look() });
                let above = ((frame[3] - height - f64::from(measure(&paragraphs, frame[2] - indent, look, self.theme)?.measured_height)) / 2.0).max(0.0);
                elements.push(quotation_mark(format!("{id}-mark"), [frame[0], frame[1] + above + look.size * 0.2], self.vertical(), colors.accent));
                elements.push(text(id.clone(), [frame[0] + indent, frame[1], frame[2] - indent, frame[3] - height], paragraphs, look)?);
                if !source.is_empty() { elements.push(text(format!("{id}-attribution"), [frame[0] + indent, frame[1] + frame[3] - height, frame[2] - indent, height], lines(source), Look { size: scale.caption, color: colors.muted, ..self.look() })?); }
            }
            CompositionBlock::Metric { .. } => elements.extend(self.metric(slot, &id, frame, block, shared.metrics[&slot.id])?),
            CompositionBlock::Label { text: value } => match slot.kind {
                "band" if slot.id != "note" => elements.extend(self.words(slot, id, frame, lines(value), place, shared)?),
                _ => {
                    let (paragraphs, look) = self.label_look(slot, value)?;
                    let tone = if self.heads() { Tone::Name } else { Tone::Card };
                    let (inset, high) = (self.label_inset(slot), if slot.kind == "tile" { self.tokens.card.band_padding } else { 0.0 });
                    let inner = frame[2] - inset * 2.0;
                    let (paragraphs, ends) = self.placed(paragraphs, [inner, frame[3] - high * 2.0], look)?;
                    let spare = (inner - ends.width).max(0.0);
                    let before = if look.align == TextAlign::Center { spare / 2.0 } else { 0.0 };
                    let padding = TextPadding { left: inset + before, right: inset + spare - before, top: high, bottom: high };
                    elements.push(if slot.kind == "tile" || self.lane(slot) { self.area(id, frame, tone, paragraphs, padding, look)? } else { text(id, [frame[0], frame[1], ends.width, frame[3]], paragraphs, look)? });
                }
            },
            CompositionBlock::Image { base64, mime_type, alt, fit, caption } => {
                let below = self.caption_room(caption, frame[2])?;
                let picture = self.picture(slot, id.clone(), [frame[0], frame[1], frame[2], frame[3] - below], [base64, mime_type, alt], *fit, place.footed);
                let (_, x, y, width, height) = picture.bounds();
                elements.push(picture);
                if below > 0.0 { elements.push(self.caption(format!("{id}-caption"), [frame[0], y + height + self.caption_gap(), frame[2], below - self.caption_gap()], [x, width], caption)?); }
            }
            CompositionBlock::Picture { .. } => return Err(crate::stage_picture::misplaced(&slot.id)),
            CompositionBlock::Table { rows, highlight } => elements.push(self.table(slot, rows, *highlight)?.element(id, frame, rows, self.theme)?),
            CompositionBlock::Chart { chart } => {
                let mut chart = chart.clone();
                let floor = crate::chart_style::text_size_beside(chart.kind, &chart.categories, &chart.series, scale.caption, [frame[2], frame[3]]);
                crate::chart_style::dress(chart.kind, &chart.categories, &mut chart.series, &mut chart.options, [frame[2], frame[3]], &crate::chart_style::Setting { floor, ..crate::chart_style::Setting::new(self.theme, colors.background, scale.caption).direct() });
                let frame = crate::chart_style::frame(chart.kind, &chart.categories, &chart.series, &chart.options, frame);
                crate::model::chart_format::validate(chart.kind, &chart.categories, &chart.series, &chart.options)?;
                crate::model::chart_format::require_one_line("chart", crate::model::chart_format::labels(&chart.categories, &chart.series, &chart.options))?;
                elements.push(Element::Chart { id, x: frame[0], y: frame[1], width: frame[2], height: frame[3], kind: chart.kind, categories: chart.categories, series: chart.series, options: chart.options });
            }
        }
        Ok((elements, None))
    }

    /// Whether the first line of open text stands level with the first line of the card beside it.
    fn level(&self, place: Place) -> bool { place.boxed && !place.visual && !self.briefing() }

    /// Running text in the way of its slot.
    fn words(&self, slot: &PlacedSlot, id: String, frame: [f64; 4], paragraphs: Vec<RichParagraph>, place: Place, shared: &Shared) -> Result<Vec<Element>> {
        Ok(match self.manner(slot, place) {
            Manner::Lead => self.emphasized(id, frame, self.running(paragraphs), &lead_spec(&Default::default())?, self.lead_size(), EmphasisPlacement::Lead, false)?,
            Manner::Band if self.briefing() => self.emphasized(id, frame, self.message_words(slot, paragraphs, frame[2], &Default::default())?, &Default::default(), self.message_size(), EmphasisPlacement::Bottom, true)?,
            Manner::Band => {
                let (paragraphs, look, sides) = self.message(paragraphs);
                // The words stay out of the corners, and nowhere closer to the edge than 8 px.
                let (inner, high) = (frame[2] - sides * 2.0, (self.tokens.card.band_padding / 2.0).max((self.tokens.card.radius * 0.3).ceil()).max(8.0));
                let right = sides + inner - self.ends(&paragraphs, inner, look)?.width;
                vec![self.area(id, frame, Tone::Message, paragraphs, TextPadding { left: sides, right, top: high, bottom: high }, look)?]
            }
            Manner::Card => { let paragraphs = self.headed(paragraphs); let names = self.heading(&paragraphs); self.card(slot, id, frame, (paragraphs, names), None, shared.lift(&slot.id))? }
            Manner::Open => {
                let paragraphs = self.running(paragraphs);
                if self.rhythm.plain { return Ok(vec![text(id, frame, paragraphs, self.look())?]); }
                let height = f64::from(measure(&paragraphs, frame[2], self.look(), self.theme)?.measured_height);
                let middle = self.row(slot) && role(&slot.id) != "detail" || place.visual && height < frame[3] * FULL;
                // No width suits several paragraphs that each need another one.
                let (paragraphs, ends) = self.placed(paragraphs, [frame[2], frame[3]], self.look())?;
                let mut frame = [frame[0], frame[1], ends.width, frame[3]];
                // Beside a card the first line stands where the first line of the card stands.
                if self.level(place) {
                    let height = f64::from(measure(&paragraphs, frame[2], self.look(), self.theme)?.measured_height);
                    let inset = self.first(shared.lift(&slot.id)).min((frame[3] - height).max(0.0)).floor();
                    frame[1] += inset; frame[3] -= inset;
                }
                vec![text(id, frame, paragraphs, Look { vertical: if middle { VerticalAlign::Middle } else { VerticalAlign::Top }, ..self.look() })?]
            }
        })
    }

    /// Emphasis frame: the style decides rule, surface, text size and reversed color; `size` is the usual text size of the slot. `whole_line`
    /// styles an undecorated first paragraph as a whole; a lead keeps its weight and lets explicit runs carry the emphasis.
    fn emphasized(&self, id: String, frame: [f64; 4], mut paragraphs: Vec<RichParagraph>, spec: &EmphasisSpec, size: f64, placement: EmphasisPlacement, whole_line: bool) -> Result<Vec<Element>> {
        let colors = self.tokens.colors;
        // In our own designs it has the accent and the corners of what stands around it. The second accent looks like a warning beside some of the first.
        let (accent, radius) = if self.tokens.setting == Setting::Second && !self.briefing() { (colors.accent, self.tokens.card.radius) } else { (colors.accent_alt, 0.0) };
        let mut layout = crate::design_tokens::emphasis_layout_at(&self.tokens, Frame { x: frame[0], y: frame[1], width: frame[2], height: frame[3] }, spec, placement)?;
        if layout.stroke == Some(colors.accent_alt) { layout.stroke = Some(accent); }
        let size = layout.text_size.unwrap_or(size);
        let reversed = layout.text_color.is_some();
        if let Some(heading) = paragraphs.first_mut().filter(|_| whole_line) {
            if !heading.runs.iter().any(|run| run.style.bold.is_some() || run.style.color.is_some()) {
                let subtle = spec.strength == EmphasisStrength::Subtle;
                let accent = self.readable(accent, layout.fill.unwrap_or(colors.background), LARGE);
                for run in &mut heading.runs {
                    run.style.bold = Some(!subtle);
                    // Reversed text keeps one color; the accent green is unreadable on the ink surface.
                    run.style.color = Some(if reversed { colors.on_accent } else if subtle { colors.muted } else { accent }.into());
                }
            }
        }
        let mut elements = Vec::new();
        if let Some(surface) = layout.surface_frame {
            let mut ground = area(format!("{id}-surface"), frame_of(surface), (layout.fill.unwrap_or("none"), None), radius, layout.stroke, size);
            if let Element::Shape { stroke_width, .. } = &mut ground { *stroke_width = layout.stroke_width; }
            elements.push(ground);
        }
        if let Some(separator) = layout.separator_frame { elements.push(rectangle(format!("{id}-separator"), frame_of(separator), layout.stroke.unwrap_or(colors.muted))); }
        let look = Look { size, color: layout.text_color.unwrap_or(colors.ink), vertical: VerticalAlign::Middle, ..self.look() };
        let mut words = frame_of(layout.text_frame);
        words[2] = self.ends(&paragraphs, words[2], look)?.width;
        elements.push(text(id, words, paragraphs, look)?);
        Ok(elements)
    }

    // ---- Pictures and tables ----

    /// The pictures side by side with that of `slot`, itself among them, in columns of one width.
    fn picture_row(&self, slot: &PlacedSlot) -> Vec<(&PlacedSlot, &String, ImageFit)> {
        self.content.slots.iter().filter(|other| (other.frame[1] - slot.frame[1]).abs() < 2.0 && (other.frame[2] - slot.frame[2]).abs() < 2.0)
            .filter_map(|other| match self.content.blocks.get(&other.id) { Some(CompositionBlock::Image { mime_type, fit, .. }) => Some((other, mime_type, *fit)), _ => None }).collect()
    }

    /// Width of a picture as a multiple of its height. Pictures side by side get one shape where a little off each of them is enough for that,
    /// and else the height of the tallest one: a row of unlike pictures looks as if it had been left lying about.
    fn picture_shape(&self, slot: &PlacedSlot) -> f64 {
        let shape = |id: &str| { let [wide, tall] = self.content.pictures[id]; wide / tall };
        let row = self.picture_row(slot);
        // A picture that has to cover its frame takes any shape.
        let whole = || row.iter().filter(|(_, _, fit)| *fit != ImageFit::Cover).map(|(other, ..)| shape(&other.id));
        let (Some(tallest), Some(widest)) = (whole().reduce(f64::min), whole().reduce(f64::max)) else { return shape(&slot.id) };
        let common = (tallest * widest).sqrt();
        let alike = row.iter().all(|(other, mime_type, fit)| *fit == ImageFit::Cover || *fit == ImageFit::Auto && lost(shape(&other.id), common) <= spare(mime_type));
        if alike { common } else { tallest }
    }

    /// A picture that fills its frame when little of it is lost that way, else the whole picture at the middle of the frame. One with something
    /// below it stands at the foot of the frame, so that the captions of a row share a line.
    fn picture(&self, slot: &PlacedSlot, id: String, frame: [f64; 4], [base64, mime_type, alt]: [&String; 3], fit: ImageFit, footed: bool) -> Element {
        let [wide, tall] = self.content.pictures[&slot.id];
        let (picture, room) = (wide / tall, frame[2] / frame[3]);
        let cut = lost(picture, room);
        let (bounds, crop) = if fit == ImageFit::Cover || fit == ImageFit::Auto && cut <= spare(mime_type) + 1e-6 {
            (frame, crate::media::cover([wide, tall], [frame[2], frame[3]], [0.5; 2]))
        } else {
            let scale = (frame[2] / wide).min(frame[3] / tall);
            let (width, height) = (wide * scale, tall * scale);
            ([frame[0] + (frame[2] - width) / 2.0, frame[1] + (frame[3] - height) / if footed { 1.0 } else { 2.0 }, width, height], Crop::default())
        };
        Element::Picture { id, x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3], base64: base64.clone(), mime_type: mime_type.clone(), alt: alt.clone(), crop, visual: None, svg: None }
    }

    fn caption_gap(&self) -> f64 { (8.0 * self.vertical()).round() }

    /// Height of the caption that a picture brings along, with the space above it.
    pub(crate) fn caption_room(&self, value: &str, width: f64) -> Result<f64> {
        if value.trim().is_empty() { return Ok(0.0); }
        let (paragraphs, look) = self.caption_words(value);
        Ok(self.caption_gap() + f64::from(measure(&paragraphs, width, look, self.theme)?.measured_height).ceil() + 2.0)
    }

    fn caption_words(&self, value: &str) -> (Vec<RichParagraph>, Look) {
        (lines(value).into_iter().map(|paragraph| RichParagraph { line_spacing: Some(times(LABEL_PITCH)), ..paragraph }).collect(), Look { size: self.tokens.type_scale.caption, color: self.quiet, ..self.look() })
    }

    /// The words under a picture that takes `[x, width]` of the frame: along its left edge, or in the middle below a narrow one.
    pub(crate) fn caption(&self, id: String, frame: [f64; 4], [x, width]: [f64; 2], value: &str) -> Result<Element> {
        let (paragraphs, look) = self.caption_words(value);
        if width >= frame[2] * 0.5 && f64::from(measure(&paragraphs, width, look, self.theme)?.measured_height) <= frame[3] { return text(id, [x, frame[1], width, frame[3]], paragraphs, look); }
        text(id, frame, paragraphs, Look { align: TextAlign::Center, ..look })
    }

    /// The sizes of table text, from that of the slide down to that of captions. Cells are read at a glance, so a table of a very sparse slide
    /// takes only the first larger step.
    pub(crate) fn table_sizes(&self) -> Vec<f64> {
        let scale = self.tokens.type_scale;
        let own = self.paired.unwrap_or(scale.body.min(scale.steps[0]));
        if self.rhythm.enlarged { return vec![own]; }
        if self.spare.least { return vec![scale.caption.min(crate::design_tokens::MINIMUM_SIZE * self.vertical().max(1.0))]; }
        let mut sizes = vec![own];
        for size in [even((scale.body + scale.caption) / 2.0), scale.caption] { if sizes.last().is_some_and(|last| size < *last) { sizes.push(size); } }
        sizes
    }

    fn table(&self, slot: &PlacedSlot, rows: &[Vec<String>], highlight: Option<usize>) -> Result<Grid> {
        let (sizes, id) = (self.table_sizes(), format!("{}-{}", self.id, slot.id));
        if self.spare.dense { return Grid::dense(&id, rows, highlight, slot.frame[2], sizes[sizes.len() - 1], self.vertical(), self.theme); }
        let mut from = self.smaller.min(sizes.len() - 1);
        loop {
            let grid = Grid::measure(&id, rows, highlight, slot.frame[2], sizes[from], self.vertical(), self.rhythm.tight, self.theme)?;
            // A number in two halves is worse than a smaller one.
            if grid.broken == 0 || from + 1 >= sizes.len() { return Ok(grid); }
            from += 1;
        }
    }

    // ---- Markers ----

    /// The disc with the number of a row.
    pub(crate) fn disc(&self, slot: &PlacedSlot) -> [f64; 4] {
        let [x, y, width, height] = slot.frame;
        let diameter = width.min(height).min(MARKER * self.vertical()).floor();
        [x + ((width - diameter) / 2.0).round(), y + ((height - diameter) / 2.0).round(), diameter, diameter]
    }

    /// Arrow between two steps, number of a row, or the axis of a timeline.
    pub(crate) fn marker(&self, slot: &PlacedSlot, mirror: bool) -> Vec<Element> {
        let [x, y, width, height] = slot.frame;
        let (id, colors) = (format!("{}-{}", self.id, slot.id), self.tokens.colors);
        let shape = |preset: &str, bounds: [f64; 4], label: &str, size: f64| -> Element {
            let look = Look { size, color: self.on_accent, bold: true, major: false, align: TextAlign::Center, vertical: VerticalAlign::Middle };
            let paragraphs = if label.is_empty() { Vec::new() } else { lines(label) };
            Element::Shape { id: id.clone(), x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3], preset: preset.into(), fill: colors.accent.into(), stroke: colors.accent.into(), stroke_width: 0.0, rotation: 0.0,
                text: label.into(), font_size: size, color: look.color.into(), bold: true, format: text_format(paragraphs, look), visual: None }
        };
        match role(&slot.id) {
            "connector" | "arrow" => {
                let wide = (width * 0.75).min(48.0).floor();
                let tall = (wide * 0.75).floor();
                // Mirroring reverses the horizontal slot order, so arrows must point right to left.
                vec![shape(if mirror { "leftArrow" } else { "rightArrow" }, [x + ((width - wide) / 2.0).round(), y + ((height - tall) / 2.0).round(), wide, tall], "", self.tokens.type_scale.caption)]
            }
            "marker" | "number" => {
                let disc = self.disc(slot);
                let number = slot.id.rsplit('-').next().filter(|value| value.bytes().all(|byte| byte.is_ascii_digit())).unwrap_or("1");
                vec![shape("ellipse", disc, number, even(disc[2] * 0.45))]
            }
            "axis" => vec![rectangle(id.clone(), [x, (y + height / 2.0 - 2.0).round(), width, 4.0], colors.accent)],
            _ => Vec::new(),
        }
    }
}

/// How much of the accent color a message takes into the page below it.
const MESSAGE: f64 = 0.15;
/// Width of the frame around a card.
const FRAME: f64 = 1.25;
/// Width that the mark in front of a quotation takes, with the space behind it, on a page of 720 px.
pub(crate) const QUOTATION: f64 = 64.0;
/// Diameter of the number in front of a row.
const MARKER: f64 = 48.0;
/// Space beside the name of a lane, and what is left of it for names that are too tall for their lanes or have a word that is too long for them.
const LANE: [f64; 3] = [12.0, 8.0, 4.0];
/// The steps in which the names of lanes give way where they are too tall for them: they may be as small as captions, they have less and less space
/// beside them, and at last they are captions on the page, without an area and bold letters.
pub(crate) const NAMES: usize = LANE.len() + 1;

/// Lead sentence under the title: open text; only a bare or ruled style keeps it ahead of the body.
fn lead_spec(spec: &EmphasisSpec) -> Result<EmphasisSpec> {
    let style = match spec.style {
        EmphasisStyle::Auto | EmphasisStyle::Inline => EmphasisStyle::Inline,
        EmphasisStyle::Rule => EmphasisStyle::Rule,
        other => return Err(Error::Invalid(format!("the lead slot supports the inline or rule emphasis style, not {}; use a bottom message band for outline, tint, closing or solid", serde_json::to_value(other).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default()))),
    };
    Ok(EmphasisSpec { style, ..*spec })
}
