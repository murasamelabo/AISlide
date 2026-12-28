//! Arranges a diagram whose author named boxes and arrows and no places. The flow runs in one direction, right or down, whichever leaves the
//! larger text in the frame that the diagram gets on its slide; a chain that is too long for one row goes on in the next. Everything is
//! measured in pixels of the slide and only the result is written in the units of the canvas.
use super::{
    layers::{self, Kind, Layers, Net, Plan, Way},
    places::{self, Places, Rails, Room},
    routes::{self, Block, Field, Path, Side},
    GraphDetailFit, GraphDirection, GraphLabelFit, GraphLabelPlacement, GraphLabelSide, GraphNode, GraphPresentation, GraphSpec, GraphTextAlign, NodeKind, Port, Route, HEIGHT, LINE_RESERVE, MIN_HEIGHT, MIN_WIDTH, WIDTH,
};
use crate::{design::Theme, model::TextFormat, parts::lines::{self, Paragraph}, rich_text::open_line, Error, Result};
use std::{borrow::Cow, cell::RefCell, collections::HashMap, rc::Rc};

/// Where a diagram is going to stand.
pub(crate) struct Stage<'a> {
    /// The frame of its part on the slide; without it the canvas is the slide.
    pub frame: Option<[f64; 2]>,
    /// Whether the band for its title stays free above it.
    pub band: bool,
    /// The size of the running text on the slide, above which no text of the diagram goes.
    pub text: f64,
    pub theme: &'a Theme,
    /// Whether it is the theme of the deck. Without a deck the diagram gets room for the text of each of AISlide's designs.
    pub known: bool,
}

impl<'a> Stage<'a> {
    /// The canvas by itself, for a diagram whose place on a slide is not known yet.
    pub(crate) fn canvas(theme: &'a Theme) -> Self { Self { frame: None, band: true, text: 20.0, theme, known: true } }

    /// The canvas for a deck that nobody has named.
    pub(super) fn anywhere(theme: &'a Theme) -> Self { Self { known: false, ..Self::canvas(theme) } }

    /// The place of a part that shows the diagram already.
    pub(super) fn of_part(graph: &GraphSpec, layout: Option<&crate::parts::PartLayout>, theme: &'a Theme) -> Self {
        let Some(layout) = layout else { return Self::canvas(theme); };
        let canvas = if crate::parts::graph_title_band_removed(graph, layout) { [WIDTH, HEIGHT - super::CONTENT_TOP] } else { [WIDTH, HEIGHT] };
        let frame = if layout.fit == crate::parts::PartFit::Contain { let scale = (layout.width / canvas[0]).min(layout.height / canvas[1]); canvas.map(|length| length * scale) } else { [layout.width, layout.height] };
        Self { frame: Some(frame), band: layout.show_title, ..Self::canvas(theme) }
    }
}

/// What the author left to the arrangement.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Open { pub width: bool, pub height: bool, pub text: bool }

/// No text gets smaller than this.
const LEAST: f64 = 12.0;
/// The least width that a label may say.
const LABEL: f64 = 16.0;
const SIZES: [f64; 15] = [28.0, 26.0, 24.0, 22.0, 21.0, 20.0, 19.0, 18.0, 17.0, 16.0, 15.0, 14.0, 13.0, 12.5, LEAST];
/// From this height on the text of a box has to keep eight pixels above and below it, see `GRAPH_NODE_PADDING`. In a flat box seven are enough.
const HIGH: f64 = 60.0;

/// The canvas on the slide: how large it is there, and where the diagram begins on it.
#[derive(Clone, Copy)]
struct Scale { x: f64, y: f64, top: f64, width: f64, height: f64 }

impl Scale {
    fn new(spec: &GraphSpec, stage: &Stage) -> Self {
        let [width, height] = stage.frame.unwrap_or([WIDTH, HEIGHT]);
        let top = spec.content_top();
        // The layout of a part takes away the band of a title that it does not show.
        let height = if stage.band || top == 0.0 { height * (HEIGHT - top) / HEIGHT } else { height };
        // Everything stands on whole pixels, so a part of one at the end is of no use.
        Self { x: width / WIDTH, y: height / (HEIGHT - top), top, width: width.floor(), height: height.floor() }
    }
}

/// Texts are measured character by character, as multiples of their size: every size and every width is then a sum. In several themes a character
/// has the width of the widest.
struct Widths<'a> { themes: Vec<Cow<'a, Theme>>, format: TextFormat, known: HashMap<(char, bool), f64> }

impl<'a> Widths<'a> {
    fn new(theme: &'a Theme) -> Self { Self { themes: vec![Cow::Borrowed(theme)], format: TextFormat { font_family: Some("@minor".into()), ..Default::default() }, known: HashMap::new() } }

    /// The widths on a stage.
    fn on(stage: &Stage<'a>) -> Self {
        let mut widths = Self::new(stage.theme);
        if !stage.known { widths.themes.extend(crate::design_presets::typefaces().into_iter().map(|fonts| Cow::Owned(Theme { fonts, ..stage.theme.clone() }))); }
        widths
    }

    fn of(&mut self, character: char, bold: bool) -> Result<f64> {
        const SIZE: f64 = 40.0;
        // One kana stands for all of them and for the ideographs: they are equally wide.
        let character = if matches!(character, '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}') { 'あ' } else { character };
        if let Some(width) = self.known.get(&(character, bold)) { return Ok(*width); }
        let mut width = 0.0_f64;
        for theme in &self.themes {
            let wide = |value: &str| crate::layout::text_width(value, SIZE, bold, &self.format, theme);
            width = width.max(if character.is_whitespace() { wide(&format!("n{character}n"))? - wide("nn")? } else { wide(&character.to_string())? } / SIZE);
        }
        self.known.insert((character, bold), width);
        Ok(width)
    }

    fn paragraphs(&mut self, text: &str, bold: bool) -> Result<Vec<Paragraph>> {
        text.lines().map(|line| {
            let advances = line.chars().map(|character| self.of(character, bold)).collect::<Result<Vec<f64>>>()?;
            let size = if line.chars().any(|character| character >= '\u{2e80}') { 1.0 } else { 0.5 };
            Ok(Paragraph::new(line, advances, size, 0.0))
        }).collect()
    }
}

/// The lines that a text takes on a width, how long the longest is, and what the places where they end cost a reader, in pixels of text.
#[derive(Clone, Copy, Default)]
struct Set { lines: usize, length: f64, harm: f64 }

/// What it costs when a word is longer than the line, which ends after any letter then.
const TORN: f64 = 10.0;
/// What it costs to divide a word so that a character or two stand alone.
const DIVIDED: f64 = 5.0;
/// What it costs to divide one into two good halves. That is easier to read, but nothing here knows where a compound of katakana has its joint,
/// so a text that is a little smaller, or a diagram that runs down, is better.
const HALVED: f64 = 4.6;

/// `paragraphs` and `width` are in multiples of the size of the text.
fn set(paragraphs: &[Paragraph], width: f64) -> Set {
    let mut sum = Set::default();
    for paragraph in paragraphs { let (lines, length) = lines::taken(paragraph, width); sum.lines += lines; sum.length = sum.length.max(length); }
    if sum.lines > paragraphs.len() {
        let width = settled(paragraphs, width, true);
        sum.harm = paragraphs.iter().map(|paragraph| match lines::divided(paragraph, width) {
            None => TORN,
            Some((0, shortest)) => if shortest < 1.2 { 1.5 } else { 0.0 },
            Some((_, shortest)) => if shortest < 2.5 { DIVIDED } else { HALVED },
        }).fold(0.0, f64::max);
    }
    sum
}

/// The width within `width` on which each line ends where a reader pauses, with as many lines as on the whole width.
fn settled(paragraphs: &[Paragraph], width: f64, centered: bool) -> f64 {
    match lines::range(paragraphs, width, centered) { Some([least, most]) if most.is_finite() => (least + most.min(width)) / 2.0, _ => width }
}

/// The part of `content`, the room for the text of a box, in which the text stands: as wide as lines that end well need, and with a detail
/// as high as both texts, in the middle of the room. A text that may shrink keeps the whole room.
pub(super) fn text_frame(node: &GraphNode, content: [f64; 4], theme: &Theme) -> Result<[f64; 4]> {
    if node.label_fit == GraphLabelFit::Shrink || node.detail_fit == GraphDetailFit::Shrink { return Ok(content); }
    let mut widths = Widths::new(theme);
    let detail_size = super::detail_size(node);
    let heading: Vec<Paragraph> = widths.paragraphs(&node.label, node.heading_bold)?.iter().map(|paragraph| paragraph.scaled(node.font_size)).collect();
    let detail: Vec<Paragraph> = node.detail.as_ref().map_or(Ok(Vec::new()), |detail| widths.paragraphs(detail, false))?.iter().map(|paragraph| paragraph.scaled(detail_size)).collect();
    let [mut left, mut top, mut width, mut height] = content;
    let align = node.text_align.unwrap_or(if detail.is_empty() { GraphTextAlign::Center } else { GraphTextAlign::Left });
    // A rhombus is widest in the middle, where a single line stands.
    if node.kind == NodeKind::Diamond && node.presentation == GraphPresentation::Card && detail.is_empty() && heading.len() == 1 && lines::taken(&heading[0], node.width * RHOMBUS - 1.0).0 == 1 { (left, width) = (node.x + node.width * (1.0 - RHOMBUS) / 2.0, node.width * RHOMBUS); }
    let all: Vec<Paragraph> = heading.into_iter().chain(detail).collect();
    let room = settled(&all, width, align == GraphTextAlign::Center);
    match align { GraphTextAlign::Left => {} GraphTextAlign::Center => left += (width - room) / 2.0, GraphTextAlign::Right => left += width - room }
    width = room;
    if let Some(detail) = &node.detail {
        let tall = |text: &str, size: f64, bold: bool| crate::layout::graph_text_metrics(text, width, 4096.0, size, bold, theme).map(|(metrics, _)| f64::from(metrics.measured_height));
        let needed = tall(&node.label, node.font_size, node.heading_bold)?.max(15.0) + 8.0 + tall(detail, detail_size, false)?.max(15.0) + 1.0;
        if needed < height { top += (height - needed) / 2.0; height = needed; }
    }
    Ok([left, top, width, height])
}

/// Whether `text` divides a word badly on a width of so many times its size.
pub(super) fn divides_word(text: &str, bold: bool, width: f64, theme: &Theme) -> bool {
    Widths::new(theme).paragraphs(text, bold).is_ok_and(|paragraphs| set(&paragraphs, width).harm >= DIVIDED)
}

/// The part of the width of a rhombus that a single line in its middle can take.
const RHOMBUS: f64 = 0.64;

/// A box, with its texts as multiples of their size.
struct Shape {
    kind: NodeKind,
    picture: bool,
    icon: bool,
    label: Vec<Paragraph>,
    detail: Vec<Paragraph>,
    text: Option<f64>,
    detail_text: Option<f64>,
    given: [Option<f64>; 2],
    /// How the label is set, by the twentieths of an em that it has.
    known: RefCell<HashMap<u32, Set>>,
}

/// Boxes of one class get one size.
const CLASSES: usize = 5;

/// The even number of pixels below `length`. Boxes of such sizes around a whole pixel have sharp borders, and arrows that share a trunk look
/// like one line.
fn even(length: f64) -> f64 { (length / 2.0).floor() * 2.0 }

impl Shape {
    fn decides(&self) -> bool { self.kind == NodeKind::Diamond && !self.picture }

    /// How far from the middle of a side an arrow may join it, as a share of the length of the side. Towards the ends of its sides the outline of a
    /// rhombus and that of a cloud lie far inside.
    fn share(&self) -> f64 { if !self.picture && matches!(self.kind, NodeKind::Diamond | NodeKind::Cloud) { 0.22 } else { 0.36 } }

    fn class(&self) -> usize {
        if self.picture { return 4; }
        match self.kind { NodeKind::Rectangle | NodeKind::RoundedRectangle => 0, NodeKind::Diamond => 1, NodeKind::Ellipse | NodeKind::Cloud => 2, NodeKind::Cylinder => 3 }
    }

    fn sizes(&self, text: f64) -> [f64; 2] {
        let heading = self.text.unwrap_or(text);
        [heading, self.detail_text.unwrap_or((heading * 0.8).max(LEAST))]
    }

    /// How far below the top of its box the middle of an icon is, which is where an arrow points at it.
    fn heart(&self, size: [f64; 2], text: f64) -> f64 {
        let [heading, detail] = self.sizes(text);
        let below = if self.detail.is_empty() { heading * 2.0 * LINE_RESERVE } else {
            let room = self.room(size[0]);
            let tall = |paragraphs: &[Paragraph], text: f64| (paragraphs.len() as f64 * LINE_RESERVE).max(open_line(paragraphs.iter().map(|paragraph| lines::taken(paragraph, room / text).0).sum::<usize>() as f64)) * text;
            tall(&self.label, heading) + 8.0 + tall(&self.detail, detail)
        };
        (4.0 + (size[1] * 0.55).min(size[1] - 16.0 - below).clamp(24.0, 96.0) / 2.0).round()
    }

    /// The width of its text in a box of `width`.
    fn room(&self, width: f64) -> f64 {
        if self.picture { return width - 8.0; }
        let content = width * (1.0 - 2.0 * self.kind.label_inset());
        if self.icon { content - (content / 4.0).min(48.0) - (content / 8.0).min(8.0) } else { content }
    }

    /// The width of a box whose text has `room`.
    fn around(&self, room: f64) -> f64 {
        if self.picture { return room + 8.0; }
        let share = 1.0 - 2.0 * self.kind.label_inset();
        if self.icon { ((room + 56.0).min(room * 8.0 / 5.0)).max(room) / share } else { room / share }
    }

    /// The width at which the text reads best at a size: a label up to `short` on one line, a longer one on two that divide no word.
    fn natural(&self, text: f64, short: f64) -> f64 {
        let [heading, detail] = self.sizes(text);
        let label = self.label.iter().map(|paragraph| { let whole = lines::taken(paragraph, f64::INFINITY).1; if whole <= short { whole } else { lines::least(paragraph).max(6.0) } }).fold(0.0, f64::max) * heading;
        let below = self.detail.iter().map(|paragraph| { let whole = lines::taken(paragraph, f64::INFINITY).1; if whole <= 10.0 { whole } else { (whole / 2.0).clamp(10.0, 15.0) + 1.0 } }).fold(0.0, f64::max) * detail;
        // A hair more than the text, which the engine measures with other roundings.
        self.around(label.max(below) * 1.01 + 2.0)
    }

    /// The least height that a box of `width` needs for its text, and how that text is set.
    fn need(&self, width: f64, text: f64) -> (f64, Set) {
        let [heading, detail] = self.sizes(text);
        let room = self.room(width) - 1.0;
        let label = |room: f64| {
            let width = (room / heading * 20.0).floor().max(0.0);
            *self.known.borrow_mut().entry(width as u32).or_insert_with(|| set(&self.label, width / 20.0))
        };
        if self.kind == NodeKind::Diamond && !self.picture && self.detail.is_empty() {
            let one = label(width * RHOMBUS - 1.0);
            if one.lines <= 1 { return (open_line(heading) / (1.0 - RHOMBUS) + 1.0, one); }
        }
        let label = label(room);
        let mut content = open_line(label.lines.max(1) as f64) * heading;
        let mut sum = label;
        if !self.detail.is_empty() {
            let below: usize = self.detail.iter().map(|paragraph| lines::taken(paragraph, room / detail).0).sum();
            content = (content + 8.0 + open_line(below as f64) * detail).max(38.0);
            // A detail is running text: two lines of it are as good as one, and after that two count like one of the label.
            let torn = self.detail.iter().any(|paragraph| lines::divided(paragraph, room / detail).is_none());
            sum = Set { lines: label.lines + below.saturating_sub(2) / 2, harm: if torn { TORN } else { label.harm }, ..label };
        }
        let height = if self.picture {
            let icon = (heading * 2.4).clamp(36.0, 72.0);
            if self.detail.is_empty() && label.lines <= 2 { (heading * 2.0 * LINE_RESERVE + 16.0 + icon).max(icon / 0.55) } else if self.detail.is_empty() { content + 112.0 } else { (content + 18.0 + icon).max(icon / 0.55) }
        } else {
            match self.kind {
                NodeKind::Diamond => content / 0.52,
                NodeKind::Ellipse | NodeKind::Cloud => content / 0.64,
                NodeKind::Cylinder => (content + 2.0) / 0.6 + 2.0,
                NodeKind::Rectangle | NodeKind::RoundedRectangle => (content / 0.8).max(content + if content + 17.0 < HIGH { 14.0 } else { 18.0 }),
            }
        };
        (height + 1.0, sum)
    }
}

/// A frame around boxes, in pixels.
struct Frame { padding: f64, header: f64, text: Option<f64>, heading: f64, icon: bool, given: [bool; 2] }

/// The boxes where a plain one has a certain width.
struct Sizes {
    boxes: Vec<[f64; 2]>,
    /// The least height of each class.
    least: [f64; CLASSES],
    /// What their texts lose by the way they are set, in pixels of text: by words that are divided and by more than two lines.
    wording: f64,
    /// Whether so many words are divided that nobody would call that readable.
    broken: bool,
}

/// What a size of text is worth. What can be read from the last row is good; more than that is only a little better, less is much worse.
fn worth(text: f64) -> f64 { if text > 18.0 { 18.0 + (text - 18.0) * 0.5 } else { text - (16.0 - text).max(0.0) } }

/// Width and height of the label of each arrow that has one.
type Labels = Vec<Option<[f64; 2]>>;

/// A diagram to arrange, with everything that does not depend on a size.
struct Task<'a> {
    spec: &'a GraphSpec,
    scale: Scale,
    text: f64,
    net: Net,
    shapes: Vec<Shape>,
    frames: Vec<Frame>,
    labels: Vec<Vec<Paragraph>>,
    looks: Vec<usize>,
    /// The least width of a decision with each of their labels on one line or on two that divide no word, as a multiple of the size of the text.
    decision: f64,
    /// Whether the decisions take that width.
    broad: bool,
    /// What `sizes` has found, by size of the text and width.
    known: RefCell<HashMap<[u64; 2], Rc<Sizes>>>,
    /// The sizes of the labels, by size of the text of the boxes and lines.
    labelled: RefCell<HashMap<(u64, usize), Rc<Labels>>>,
}

/// One order of the diagram.
#[derive(Clone)]
struct Order {
    plan: Plan,
    rails: Rails,
    rows: usize,
    /// Over how many combs the boxes that hang on one box are divided; none where they stand side by side.
    combs: usize,
    /// How much shorter the shortest row is than the longest.
    uneven: f64,
    /// How many more arrows lead back than in another order.
    back: usize,
    /// Whether the groups are lanes, which stand close together.
    lanes: bool,
    /// How many lines run beside each other around the end of a row.
    strands: usize,
    /// How many answers lead back beside the arrow to their decision and not from a corner of their own.
    pairs: usize,
    /// See `Layers::exits`.
    exits: Option<bool>,
    /// How many arrows bend beside each other in each gap, and the room that its labels need besides.
    tracks: Vec<usize>,
    labels: Vec<f64>,
    /// What came down on a heading in a drawing, see `Drawing`.
    behind: Vec<(usize, usize, f64)>,
}

/// One way to draw it: the order, the direction, the size of the text, the sizes of the boxes and the distances.
#[derive(Clone)]
struct Draft {
    order: usize,
    right: bool,
    text: f64,
    /// The lines that the labels of the arrows may take.
    wrap: usize,
    boxes: Vec<[f64; 2]>,
    /// Where each layer begins and ends.
    layers: Vec<[f64; 2]>,
    /// The free part of the gap behind each layer.
    zones: Vec<[f64; 2]>,
    /// The part of each zone in which an arrow may bend.
    bends: Vec<[f64; 2]>,
    leads: Vec<[f64; 2]>,
    /// See `Field`.
    aside: Vec<[Option<f64>; 2]>,
    /// The outermost places before and behind the layers.
    ends: [f64; 2],
    room: Room,
    score: f64,
}

/// A diagram with its places, in pixels from the corner of its area.
struct Drawing {
    boxes: Vec<[f64; 4]>,
    frames: Vec<[f64; 4]>,
    paths: Vec<Path>,
    labels: Vec<Option<(routes::Spot, [f64; 2])>>,
    flaws: usize,
    /// How many answers leave their decision at the corner of another one.
    shared: usize,
    /// How many arrows bend beside each other in each gap, and the room that is missing there for labels.
    tracks: Vec<usize>,
    missing: Vec<f64>,
    /// The items between which an arrow makes a step of a few pixels, for want of room.
    steps: Vec<[usize; 2]>,
    /// Where an arrow comes down on the heading of a group: its frame, the item in there to which it leads, and how far behind the start of
    /// the frame that would have to stand.
    behind: Vec<(usize, usize, f64)>,
}

impl<'a> Task<'a> {
    fn new(spec: &'a GraphSpec, open: &[Open], stage: &Stage) -> Result<Self> {
        let scale = Scale::new(spec, stage);
        let mut widths = Widths::on(stage);
        let home = spec.nodes.iter().map(|node| node.group.as_ref().map_or(0, |group| spec.groups.iter().position(|known| &known.id == group).map_or(0, |at| at + 1))).collect();
        let around = std::iter::once(0).chain(spec.groups.iter().map(|group| group.parent.as_ref().map_or(0, |parent| spec.groups.iter().position(|known| &known.id == parent).map_or(0, |at| at + 1)))).collect();
        let node = |id: &String| spec.nodes.iter().position(|node| &node.id == id).ok_or_else(|| Error::Invalid(format!("unknown graph node '{id}'")));
        let arrows = spec.edges.iter().map(|edge| Ok([node(&edge.source)?, node(&edge.target)?])).collect::<Result<Vec<_>>>()?;
        let shapes = spec.nodes.iter().zip(open).map(|(node, open)| Ok(Shape {
            kind: node.kind, picture: node.presentation == GraphPresentation::Icon, icon: node.icon.is_some(),
            label: widths.paragraphs(&node.label, node.heading_bold)?, detail: node.detail.as_ref().map_or(Ok(Vec::new()), |detail| widths.paragraphs(detail, false))?,
            text: (!open.text).then_some(node.font_size), detail_text: node.detail_font_size,
            given: [(!open.width).then_some(node.width * scale.x), (!open.height).then_some(node.height * scale.y)], known: RefCell::default(),
        })).collect::<Result<Vec<_>>>()?;
        let frames = spec.groups.iter().map(|group| Ok(Frame {
            padding: group.padding.map_or(0.0, |padding| padding * scale.x.max(scale.y)), header: group.header_height.map_or(0.0, |header| header * scale.y), text: group.header_font_size,
            heading: widths.paragraphs(&group.label, true)?.iter().map(|paragraph| lines::taken(paragraph, f64::INFINITY).1).fold(0.0, f64::max), icon: group.icon.is_some(),
            given: [group.padding.is_some(), group.header_height.is_some()],
        })).collect::<Result<Vec<_>>>()?;
        let labels = spec.edges.iter().map(|edge| widths.paragraphs(&edge.label, false)).collect::<Result<Vec<_>>>()?;
        let mut known: Vec<String> = Vec::new();
        let looks = spec.edges.iter().map(|edge| {
            let look = format!("{} {:?} {} {} {}", edge.color, edge.stroke_width, edge.arrow, edge.start_arrow, edge.dashed);
            known.iter().position(|other| *other == look).unwrap_or_else(|| { known.push(look); known.len() - 1 })
        }).collect();
        let decision = shapes.iter().filter(|shape: &&Shape| shape.decides() && shape.given[0].is_none()).flat_map(|shape| shape.label.iter().map(|paragraph| {
            let whole = if shape.detail.is_empty() && shape.label.len() == 1 { lines::taken(paragraph, f64::INFINITY).1 / RHOMBUS } else { f64::INFINITY };
            whole.min(shape.around(lines::least(paragraph)))
        }).collect::<Vec<_>>()).fold(0.0, f64::max);
        Ok(Self { spec, scale, text: stage.text, net: Net { home, around, arrows, combs: 0 }, shapes, frames, labels, looks, decision, broad: false, known: RefCell::default(), labelled: RefCell::default() })
    }

    /// The size of the text on an arrow beside boxes with text of `text`.
    fn label_text(&self, edge: usize, text: f64) -> f64 { self.spec.edges[edge].label_font_size.unwrap_or((text * 0.75).clamp(LEAST, 18.0).round()) }

    /// Width and height of the label of an arrow on at most `wrap` lines. Up to `short` times the size of its text it stays on one.
    fn label(&self, edge: usize, text: f64, wrap: usize, short: f64) -> Option<[f64; 2]> {
        let paragraphs = &self.labels[edge];
        if self.spec.edges[edge].label.trim().is_empty() { return None; }
        let size = self.label_text(edge, text);
        let whole = set(paragraphs, f64::INFINITY);
        let mut width = whole.length;
        if wrap > 1 && whole.length > short {
            let mut tried = whole.length * 1.05 / wrap as f64;
            while tried < whole.length {
                let found = set(paragraphs, tried);
                if found.harm == 0.0 && found.lines <= whole.lines * wrap { width = found.length; break; }
                tried += 0.25;
            }
        }
        let lines = set(paragraphs, width + 0.01).lines;
        Some([(width * size * 1.01 + 8.0).ceil(), (open_line(lines as f64) * size + 4.0).ceil()])
    }

    fn header_text(&self, frame: usize, text: f64) -> f64 { self.frames[frame].text.unwrap_or((text * 0.8).clamp(LEAST, 18.0).round()) }

    /// Padding and height of the header of a frame, in whole pixels: a border and a box that are rounded each for itself keep that distance.
    fn border(&self, frame: usize, text: f64) -> [f64; 2] {
        let known = &self.frames[frame];
        let padding = if known.given[0] { (known.padding + 0.1).ceil() } else { (text * 0.75).clamp(9.0, 18.0).round() };
        // The text needs this height by `validate`, which counts in units of the canvas. Below a header four more pixels stay free, so one that
        // is given is not made higher for the rounding: it would grow each time that the diagram is arranged.
        let header = if known.given[1] { known.header - 0.1 } else { (self.header_text(frame, text) * LINE_RESERVE + 12.5) * self.scale.y.max(1.0) + 0.1 };
        [padding, header.ceil()]
    }

    /// The orders to try: each way to layer the diagram, without and with combs, in one row and, for a chain, in several.
    fn orders(&self) -> Vec<Order> {
        let mut orders: Vec<Order> = (0..=2).filter_map(|combs| Some((if combs == 0 { self.net.clone() } else { self.net.combed(&self.looks, combs)? }, combs))).flat_map(|(net, combs)| {
            let mut found = vec![layers::layers(&net, false)];
            found.extend(Some(layers::layers(&net, true)).filter(|layers| layers.of != found[0].of));
            found.extend(layers::level(&net, false));
            found.extend(layers::lanes(&net, &found[0]));
            found.extend(found.iter().find_map(|layers| layers::copies(&net, layers)));
            let decisions: Vec<bool> = self.shapes.iter().map(Shape::decides).collect();
            let detours = layers::detours(&net, &decisions, &found[0], false);
            let exits = layers::detours(&net, &decisions, &found[0], true).filter(|layers| detours.as_ref().is_none_or(|detours| detours.beside != layers.beside));
            found.extend(detours.into_iter().chain(exits));
            found.iter().filter(|layers| net.leads_on(layers)).flat_map(|layers| self.rows(&net, layers, combs)).collect::<Vec<_>>()
        }).collect();
        // One arrow of each circle leads back in every order.
        let least = orders.iter().map(|order| order.back).min().unwrap_or(0);
        for order in &mut orders { order.back -= least; }
        orders
    }

    fn rows(&self, net: &Net, layers: &Layers, combs: usize) -> Vec<Order> {
        let decisions: Vec<bool> = self.shapes.iter().map(Shape::decides).collect();
        let turns = layers::turns(net, layers);
        let wraps = layers::wraps(net, layers, |one, other| self.looks[one] == self.looks[other] && self.labels[one].is_empty() && self.labels[other].is_empty());
        let known = |places: &[usize], rows: usize| layers::cuts(places, layers.count, rows).filter(|_| rows == 1 || layers.count >= 2 * rows);
        // No arrow passes a whole row.
        let near = |cuts: &Vec<usize>| net.arrows.iter().all(|arrow| cuts.iter().filter(|cut| (layers.of[arrow[0]] < **cut) != (layers.of[arrow[1]] < **cut)).count() < 2);
        (1..=3).flat_map(|rows| {
            let alone = known(&turns, rows);
            let more = known(&wraps, rows).filter(|cuts| rows > 1 && Some(cuts) != alone.as_ref() && near(cuts));
            [alone, more].into_iter().flatten().map(move |cuts| (rows, cuts))
        }).flat_map(|(rows, cuts)| {
            let ends: Vec<usize> = std::iter::once(0).chain(cuts.iter().copied()).chain([layers.count]).collect();
            let lengths = ends.windows(2).map(|pair| pair[1] - pair[0]);
            let (shortest, longest) = (lengths.clone().min().unwrap_or(1), lengths.max().unwrap_or(1));
            let uneven = 1.0 - shortest as f64 / longest as f64;
            // One box beside a long row is no row of its own.
            if uneven > 0.5 && shortest < 2 || !self.fits(net, layers, longest) { return Vec::new(); }
            let order = |plan: Plan, pairs: usize| {
                let rails = places::rails(&plan, layers, &decisions);
                let tracks = routes::tracks(&plan, &rails.0);
                let strands = (0..rows).map(|row| plan.strands(row).len()).max().unwrap_or(0);
                Order { labels: vec![0.0; tracks.len()], behind: Vec::new(), plan, rails, rows, combs, uneven, tracks, back: layers.returning(net), lanes: layers.lanes, strands, pairs, exits: layers.exits(net) }
            };
            let plan = Plan::new(net, layers, &cuts, &decisions);
            let loops = plan.ways.iter().filter(|way| matches!(way, Way::Round { low, high, .. } if decisions[*high] && plan.items[*low].first + 1 == plan.items[*high].first)).count();
            let flat = (loops > 0).then(|| Plan::new(net, layers, &cuts, &[]));
            [Some((plan, 0)), flat.map(|plan| (plan, loops))].into_iter().flatten().filter(|(plan, _)| plan.free_across()).map(|(plan, pairs)| order(plan, pairs)).collect()
        }).collect()
    }

    /// Whether the smallest boxes and the smallest gaps fit in one direction at least, with rows of `most` layers. Where they do not, the order
    /// is of no use, and that of a large diagram takes long to find.
    fn fits(&self, net: &Net, layers: &Layers, most: usize) -> bool {
        let (area, least) = ([self.scale.width, self.scale.height], [MIN_WIDTH * self.scale.x, MIN_HEIGHT * self.scale.y]);
        // Each layer with its boxes and with the arrows that pass it, which need a place of their own. Those of a comb share one.
        let full: Vec<[usize; 2]> = (0..layers.count).map(|layer| {
            let mut combs: Vec<usize> = Vec::new();
            let passing = net.arrows.iter().filter(|[from, to]| { let [from, to] = [layers.of[*from], layers.of[*to]]; layer > from.min(to) && layer < from.max(to) })
                .filter(|arrow| net.comb(arrow).is_none_or(|comb| { let new = !combs.contains(&comb); combs.push(comb); new })).count();
            [layers.of.iter().filter(|of| **of == layer).count(), passing]
        }).collect();
        let row = |count: usize, length: f64, gaps: usize, gap: f64| count as f64 * length + gaps.saturating_sub(1) as f64 * gap;
        [0, 1].into_iter().any(|along| row(most, least[along], most, SHORTEST) <= area[along] && full.iter().all(|[boxes, lines]| row(*boxes, least[1 - along], boxes + lines, NEAREST) <= area[1 - along]))
    }

    /// The racks of the frames, what is inside another one first.
    fn inner_first(&self, plan: &Plan) -> Vec<usize> {
        let depth = |mut rack: usize| { let mut depth = 0; while rack != 0 { rack = plan.racks[rack].around; depth += 1; } depth };
        let mut order: Vec<usize> = (1..=self.frames.len()).collect();
        order.sort_by_key(|rack| std::cmp::Reverse(depth(*rack)));
        order
    }

    /// How far each frame reaches beyond the first and the last of its layers. `more` is what its heading needs beyond that at either end.
    fn leads(&self, plan: &Plan, order: &[usize], text: f64, right: bool, more: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let mut leads = vec![[0.0; 2]; plan.racks.len()];
        for rack in order.iter().copied() {
            let [padding, header] = self.border(rack - 1, text);
            let inner = |side: usize| (1..=self.frames.len()).filter(|other| plan.racks[*other].around == rack && if side == 0 { plan.racks[*other].first == plan.racks[rack].first } else { plan.racks[*other].last == plan.racks[rack].last })
                .map(|other| leads[other][side]).fold(0.0, f64::max);
            leads[rack] = [more[rack][0] + inner(0) + if right { padding } else { header + 4.0 }, more[rack][1] + inner(1) + padding];
        }
        leads
    }

    /// The least length of a frame along its heading.
    fn heading(&self, frame: usize, text: f64) -> f64 {
        let [padding, header] = self.border(frame, text);
        self.frames[frame].heading * self.header_text(frame, text) * 1.02 + 2.0 * (padding + 4.0) + 4.0 + if self.frames[frame].icon { header.min(40.0) } else { 0.0 }
    }

    /// The least free length of the gap behind each layer: for the head and the shaft of an arrow, for its bends and for its label.
    fn gaps(&self, order: &Order, labels: &[Option<[f64; 2]>], around: &[Vec<f64>; 2], right: bool) -> Vec<f64> {
        let plan = &order.plan;
        (0..plan.layers.saturating_sub(1)).map(|gap| {
            if plan.links[gap].iter().all(|[one, other]| one == other) { return SHORTEST; }
            let bends = order.tracks[gap];
            let [start, end] = margins(around, gap);
            let shaft = if bends == 0 { SHORTEST } else { (start + end + (bends - 1) as f64 * 10.0).max(SHORTEST) };
            plan.ways.iter().enumerate().zip(labels).filter_map(|((edge, way), label)| {
                let Way::Through { path, .. } = way else { return None; };
                if path.len() != 2 || plan.items[path[0]].last != gap { return None; }
                let label = (*label)?[usize::from(!right)];
                let straight = |path: &[usize]| order.rails.0[path[0]] == order.rails.0[path[1]];
                // One of the arrows of a decision leaves it at the front, the straight one or else the last or one that goes far. Each other one
                // has half of the decision for its label. Where that is not enough, the drawing asks for more.
                let decides = self.shapes[path[0]].decides() && !straight(path)
                    && plan.ways.iter().enumerate().any(|(other, way)| matches!(way, Way::Through { path: known, .. } if known[0] == path[0] && (straight(known) || known.len() > 2 || other > edge)));
                if decides { return None; }
                Some(if straight(path) { label + 12.0 } else { label + 26.0 + bends.saturating_sub(1) as f64 * 10.0 })
            }).fold(shaft, f64::max) + order.labels[gap]
        }).collect()
    }

    fn room(&self, order: &Order, boxes: &[[f64; 2]], labels: &[Option<[f64; 2]>], text: f64, right: bool, gap: f64) -> Room {
        let plan = &order.plan;
        let across = usize::from(right);
        let mut items: Vec<[f64; 2]> = boxes.iter().zip(&self.shapes).map(|(size, shape)| { let before = if right && shape.picture { shape.heart(*size, text).ceil() } else { size[across] / 2.0 }; [before.ceil(), (size[across] - before).ceil()] }).collect();
        items.resize(plan.items.len(), [0.0; 2]);
        // Two short arrows to both sides of a line look like one with two heads, so those of a comb are longer where there is room.
        for (item, room) in items.iter_mut().enumerate().skip(plan.boxes) { if plan.racks[plan.items[item].home].kind == Kind::Comb { *room = [(gap * 0.5 - 10.0).clamp(0.0, 20.0); 2]; } }
        let (mut pair, mut bands) = (36.0_f64, gap.max(30.0));
        let mut between = Vec::new();
        for (way, label) in plan.ways.iter().zip(labels) {
            let Some(label) = label else { continue; };
            match way {
                Way::Through { path, .. } if path.len() > 2 => items[path[1]] = if right { [label[1] + 6.0, 0.0] } else { [0.0, label[0] + 6.0] },
                Way::Round { low, lane, high, .. } => {
                    let before = plan.rank[*lane] < plan.rank[*low].min(plan.rank[*high]);
                    items[*lane] = if before { [label[across] + 6.0, 0.0] } else { [0.0, label[across] + 6.0] };
                }
                Way::Beside { .. } => pair = pair.max(label[across] + if right { 14.0 } else { 20.0 }),
                Way::Across { one, other } => between.extend(plan.across.iter().find(|(ends, _)| ends[..2] == [*one, *other]).map(|(_, groups)| (*groups, label[across] + 14.0))),
                Way::Turn { .. } | Way::Wrap { .. } => bands = bands.max(label[across] + 30.0),
                Way::Branch { path, tooth } => {
                    // Between the line of the comb and the box there is the length of a stub already.
                    let line = path[if path[0] < plan.boxes { path.len() - 1 } else { 0 }];
                    let side = &mut items[line][usize::from(plan.rank[*tooth] > plan.rank[line])];
                    *side = side.max(label[across] - 6.0);
                }
                Way::Through { .. } => {}
            }
        }
        // A line is as wide as its stroke, also at the end of the frame. The distances below are those between the middles of lines.
        const STROKE: f64 = 1.0;
        for side in items[plan.boxes..].iter_mut().flatten() { *side = side.max(STROKE); }
        // The arrow that leads farthest to one side of a decision leaves it there, where the line on which it goes on runs far enough from it.
        let mut exits = Vec::new();
        for node in (0..plan.boxes).filter(|node| self.shapes[*node].decides()) {
            let next = plan.next(node);
            // What stands straight behind the decision tells on which side of it a line runs.
            let layer = plan.items[node].last + 1;
            let behind = (0..plan.items.len()).find(|item| order.rails.0[*item] == order.rails.0[node] && (plan.items[*item].first..=plan.items[*item].last).contains(&layer)).unwrap_or(node);
            for side in 0..2 {
                let beside = next.iter().copied().filter(|item| order.rails.0[*item] != order.rails.0[node] && (plan.rank[*item] > plan.rank[behind]) == (side == 1));
                let Some(line) = beside.max_by_key(|item| plan.rank[*item].abs_diff(plan.rank[behind])).filter(|item| next.len() > 1 && *item >= plan.boxes) else { continue; };
                exits.push((if side == 1 { [node, line] } else { [line, node] }, items[node][side] + routes::EXIT + 1.0));
            }
        }
        // An answer that goes on with the line of another arrow to the same box has only the way up to that line to itself, for its label.
        for (way, label) in plan.ways.iter().zip(labels) {
            let (Way::Through { path, back: false }, Some(label)) = (way, label) else { continue; };
            let [node, target] = path[..] else { continue; };
            if !self.shapes[node].decides() || order.rails.0[node] == order.rails.0[target] { continue; }
            let layer = plan.items[node].first;
            let passing = plan.ways.iter().filter_map(|other| if let Way::Through { path, back: false } = other { (path.len() > 2 && path[path.len() - 1] == target).then_some(path) } else { None })
                .flat_map(|path| &path[1..path.len() - 1]).copied().find(|line| (plan.items[*line].first..=plan.items[*line].last).contains(&layer));
            let Some(line) = passing else { continue; };
            let after = plan.rank[line] > plan.rank[node];
            exits.push((if after { [node, line] } else { [line, node] }, items[node][usize::from(after)] + label[across] + 8.0));
        }
        let inside = (0..plan.racks.len()).map(|rack| if rack == 0 || rack > self.frames.len() { [0.0; 2] } else { let [padding, header] = self.border(rack - 1, text); if right { [header + 4.0, padding] } else { [padding; 2] } }).collect();
        let least = (0..plan.racks.len()).map(|rack| if right || rack == 0 || rack > self.frames.len() { 0.0 } else { self.heading(rack - 1, text) }).collect();
        // Down through the header of a frame an arrow comes beside the heading. Several between the same two boxes stand next to each other.
        let mut behind = order.behind.clone();
        let rows: Vec<[usize; 2]> = plan.wraps.iter().map(|[_, out, into]| [*out, *into]).collect();
        for (links, [one, other]) in plan.links.iter().chain([&rows]).flat_map(|links| links.iter().map(move |link| (links, link))).filter(|_| !right) {
            let beside = links.iter().filter(|link| **link == [*one, *other]).count() as f64 * 11.0;
            let mut rack = plan.items[*other].home;
            while rack != 0 {
                let known = &plan.racks[rack];
                if rack <= self.frames.len() && known.first == plan.items[*other].first { behind.push((rack, *other, self.heading(rack - 1, text) - self.border(rack - 1, text)[0] - 5.0 + beside)); }
                rack = known.around;
            }
        }
        let turning = order.rows > 1;
        // Where there is room, a line that passes a box keeps more than the least distance from it.
        let (line, lines) = ((gap * 0.6).clamp(NEAREST, 28.0) - STROKE, (gap * 0.4).clamp(NEAREST, 20.0) - 2.0 * STROKE);
        let mut room = Room { items, inside, least, behind, between, exits, boxes: gap, pair: pair.max(gap), line, stub: 28.0 - STROKE, lines, frames: if order.lanes { (gap * 0.4).clamp(8.0, 16.0) } else { gap.clamp(20.0, 40.0) }, bands: if turning { bands.max(44.0).max(32.0 + routes::APART * order.strands as f64) } else { bands * 1.2 } };
        // Something else can keep a line from the side of its decision. Then the arrow leaves it at the front.
        if !room.exits.is_empty() && !places::needed(plan, &room, &order.rails).is_finite() { room.exits.clear(); }
        room
    }

    /// The boxes where those that the author left open are `width` wide.
    fn sizes(&self, width: f64, text: f64) -> Rc<Sizes> {
        let key = [text.to_bits(), width.to_bits()];
        if let Some(known) = self.known.borrow().get(&key) { return known.clone(); }
        let mut least = [0.0_f64; CLASSES];
        let mut sets = Vec::with_capacity(self.shapes.len());
        let widths: Vec<f64> = self.shapes.iter().map(|shape| self.wide(shape, width, text)).collect();
        for (shape, width) in self.shapes.iter().zip(&widths) {
            let (height, set) = shape.need(*width, text);
            if shape.given[1].is_none() { least[shape.class()] = least[shape.class()].max(height); }
            sets.push(set);
        }
        let lowest = MIN_HEIGHT * self.scale.y + 0.1;
        // A database and a decision are at least as high as the boxes beside them.
        for class in [1, 3] { least[class] = least[class].max(least[0]); }
        for height in &mut least { *height = (height.max(lowest) / 2.0).ceil() * 2.0; }
        let boxes = self.shapes.iter().zip(&widths).map(|(shape, width)| [*width, shape.given[1].unwrap_or(least[shape.class()])]).collect();
        let broken = sets.iter().filter(|set| set.harm >= DIVIDED || set.lines > 5).count();
        let over = |most: usize| sets.iter().map(|set| set.lines.saturating_sub(most) as f64).sum::<f64>() / sets.len() as f64;
        let longest = sets.iter().map(|set| set.lines).max().unwrap_or(1);
        // In a crowded diagram many compounds may be divided, which costs no more than twelve pixels. A torn word is worse than that.
        let harm = sets.iter().map(|set| set.harm.min(DIVIDED)).sum::<f64>().min(12.0) + sets.iter().map(|set| (set.harm - DIVIDED).max(0.0)).sum::<f64>();
        let sizes = Rc::new(Sizes { boxes, least, wording: harm + 3.0 * over(2) + 0.3 * over(1) + 1.5 * longest.saturating_sub(3) as f64, broken: broken * 4 > sets.len().max(4) });
        self.known.borrow_mut().insert(key, sizes.clone());
        sizes
    }

    /// The widths up to `most` at which the texts are set best, the best one first. One that is wider than `airy` costs the gaps their air.
    fn widths(&self, most: f64, airy: f64, text: f64) -> Vec<f64> {
        let grain = text / 4.0 / 0.8;
        let mut found: Vec<(f64, f64)> = Vec::new();
        for step in (0..=(most / grain) as usize).rev() {
            // Room for so many quarters of an em in a plain box, and for the pixel that `need` keeps free.
            let width = ((step as f64 * grain + 1.3) / 2.0).ceil() * 2.0;
            if width > most { continue; }
            if width <= most * 0.45 || width < MIN_WIDTH * self.scale.x { break; }
            let sizes = self.sizes(width, text);
            let narrower = (most - width) / grain / 4.0;
            let tight = ((width - airy) / (most - airy).max(1.0)).max(0.0);
            if !sizes.broken { found.push((sizes.wording + 0.15 * narrower + 1.2 * tight, width)); }
        }
        found.sort_by(|one, other| one.0.total_cmp(&other.0));
        found.into_iter().take(6).map(|(_, width)| width).collect()
    }

    /// The boxes with their heights on the way from the least one to the one that looks best.
    fn raised(&self, sizes: &Sizes, width: f64, share: f64, right: bool) -> Vec<[f64; 2]> {
        let least = &sizes.least;
        let look = |class: usize| {
            let (flat, most) = match class { 1 => (1.75, 190.0), 2 => (2.0, 150.0), 3 => (1.8, 150.0), 4 => (1.1, 170.0), _ => if right { (2.0, 140.0) } else { (2.6, 116.0) } };
            (width * FACTORS[class] / flat).min(most).max(least[class])
        };
        sizes.boxes.iter().zip(&self.shapes).map(|(size, shape)| if shape.given[1].is_some() { *size } else { let class = shape.class(); let height = even(least[class] + (look(class) - least[class]) * share); [size[0], if height >= HIGH && least[class] < HIGH { height.max(least[class] + 4.0) } else { height }] }).collect()
    }

    /// The box of an icon has no border that one could see. It is only as wide as the icon and the text below it, so that arrows end near them.
    fn hugged(&self, boxes: &mut [[f64; 2]], text: f64) {
        for (shape, size) in self.shapes.iter().zip(boxes) {
            if !shape.picture || shape.given[0].is_some() { continue; }
            let [heading, detail] = shape.sizes(text);
            let all: Vec<Paragraph> = shape.label.iter().map(|paragraph| paragraph.scaled(heading)).chain(shape.detail.iter().map(|paragraph| paragraph.scaled(detail))).collect();
            if let Some([least, _]) = lines::range(&all, shape.room(size[0]) - 1.0, true) { size[0] = even(least * 1.02 + 16.0).max(104.0).min(size[0]); }
        }
    }

    fn natural(&self, text: f64, short: f64) -> f64 { self.shapes.iter().filter(|shape| shape.given[0].is_none()).map(|shape| shape.natural(text, short) / if self.broad && shape.decides() { WIDEST } else { FACTORS[shape.class()] }).fold(0.0, f64::max) }

    /// The width of a box where a plain one is `width` wide. Only half of a rhombus takes text, so a decision may be wider than usual where
    /// that is enough for the labels of all decisions.
    fn wide(&self, shape: &Shape, width: f64, text: f64) -> f64 {
        shape.given[0].unwrap_or_else(|| {
            let usual = width * FACTORS[shape.class()];
            let wanted = if self.broad && shape.decides() { self.decision * shape.sizes(text)[0] * 1.01 + 6.0 } else { 0.0 };
            even(if wanted <= width * WIDEST { usual.max(wanted) } else { usual })
        })
    }

    /// Whether an arrow to the next row leaves its first box and comes to its second one along the flow, and not at the sides that face each
    /// other. The heading of a group is in the way there, and of a decision each arrow has a corner of its own.
    fn aside(&self, order: &Order, way: &Way, right: bool) -> [bool; 2] {
        let Way::Turn { from, to } = way else { return [false; 2]; };
        let plan = &order.plan;
        let answered = || { let next = plan.next(*to); next.len() > 1 && next.iter().min_by_key(|item| plan.rank[**item]).is_some_and(|first| order.rails.0[*first] != order.rails.0[*to]) };
        [self.shapes[*from].decides() && plan.returns(*from, true), right && plan.framed(*to) || self.shapes[*to].decides() && (plan.returns(*to, false) || answered())]
    }

    /// Finds sizes and distances for one order, one direction and one size of the text. `None` where they do not fit.
    fn draft(&self, orders: &[Order], index: usize, right: bool, text: f64, wrap: usize) -> Option<Draft> {
        let order = &orders[index];
        let plan = &order.plan;
        let (length, depth) = if right { (self.scale.width, self.scale.height) } else { (self.scale.height, self.scale.width) };
        let labels = self.labelled.borrow_mut().entry((text.to_bits(), wrap)).or_insert_with(|| Rc::new((0..self.labels.len()).map(|edge| self.label(edge, text, wrap, SHORT)).collect())).clone();
        let inner_first = self.inner_first(plan);
        let mut more = vec![[0.0; 2]; plan.racks.len()];
        let mut leads = self.leads(plan, &inner_first, text, right, &more);
        let count = plan.layers;
        let open = self.shapes.iter().any(|shape| shape.given[0].is_none());
        let widest = self.natural(text, 7.0).max((text * 11.0).min(self.scale.width * 0.27)).min(self.scale.width);
        // Where the frame is too low for labels on two lines, wider boxes may have them on one.
        let whole = Some((self.natural(text, 14.0) / 2.0).ceil() * 2.0).filter(|whole| open && *whole > widest);
        let aside: Vec<[bool; 2]> = plan.ways.iter().map(|way| self.aside(order, way, right)).collect();
        let before = aside.iter().any(|ends| ends[1]);
        // Behind the end of a shorter row there is room without that.
        let behind = plan.ways.iter().zip(&aside).any(|(way, ends)| ends[0] && matches!(way, Way::Turn { from, .. } if plan.items[*from].last == count - 1));
        let beyond = |leads: &[[f64; 2]]| -> [Vec<f64>; 2] {
            let mut around = [0, 1].map(|side| (0..count).map(|layer| (1..=self.frames.len())
                .filter(|rack| layer == if side == 0 { plan.racks[*rack].first } else { plan.racks[*rack].last }).map(|rack| leads[rack][side]).fold(0.0, f64::max)).collect::<Vec<f64>>());
            if before { around[0][0] += ASIDE; }
            if order.strands > 0 {
                let more = (order.strands - 1) as f64 * routes::APART + 1.0;
                around[0][0] += more + if before { 0.0 } else { routes::TAIL };
                around[1][count - 1] += more + routes::LEAD;
            } else if behind { around[1][count - 1] += routes::LEAD + 1.0; }
            around
        };
        let mut around = beyond(&leads);
        let framed = |around: &[Vec<f64>; 2]| around.iter().flatten().sum::<f64>();
        let least_gaps = self.gaps(order, &labels, &around, right);
        // The extent of each layer along the flow.
        let extents = |boxes: &[[f64; 2]]| { let mut extents = vec![0.0_f64; count]; for (node, size) in boxes.iter().enumerate() { let layer = plan.items[node].first; extents[layer] = extents[layer].max((size[usize::from(!right)] / 2.0).ceil() * 2.0); } extents };
        let (width, boxes, mut gaps, room) = if right {
            let lengths = |width: f64| extents(&self.shapes.iter().map(|shape| [self.wide(shape, width, text), 0.0]).collect::<Vec<_>>());
            let airy = |width: f64, air: f64| -> Vec<f64> { least_gaps.iter().map(|gap| gap.max((width * air).min(96.0))).collect() };
            let total = |width: f64, air: f64, around: &[Vec<f64>; 2]| lengths(width).iter().sum::<f64>() + airy(width, air).iter().sum::<f64>() + framed(around);
            let most = |air: f64, around: &[Vec<f64>; 2]| if open { largest(widest, |width| total(width, air, around) <= length) } else { (total(0.0, 0.0, around) <= length).then_some(0.0) };
            const AIR: f64 = 0.3;
            let tried = |width: f64, around: &[Vec<f64>; 2]| -> Option<(Vec<f64>, Vec<[f64; 2]>, Room)> {
                let sizes = self.sizes(width, text);
                let (raised, room) = self.across(order, &sizes, &labels, text, width, depth)?;
                Some((airy(width, if open && total(width, AIR, around) <= length { AIR } else { 0.0 }), raised, room))
            };
            let mut width = 0.0;
            let mut found = None;
            for _ in 0..2 {
                let tight = most(0.0, &around)?;
                // A text takes the fewest lines in the widest box. Most sizes of the text are too large, and where the lowest boxes of that
                // width do not fit one above the other, those of no width do.
                let widest = whole.filter(|whole| total(*whole, 0.0, &around) <= length).unwrap_or(tight);
                if places::needed(plan, &self.room(order, &self.raised(&self.sizes(widest, text), widest, 0.0, right), &labels, text, right, NEAREST), &order.rails) > depth { return None; }
                let mut widths = if open { self.widths(tight, most(AIR, &around).unwrap_or(0.0), text) } else { vec![0.0] };
                widths.extend(whole.filter(|whole| total(*whole, 0.0, &around) <= length));
                (width, found) = widths.into_iter().find_map(|width| tried(width, &around).map(|found| (width, Some(found))))?;
                // A heading that is longer than its frame makes the frame longer, which leaves the boxes less.
                let (lengths, gaps) = (lengths(width), &found.as_ref()?.0);
                let mut longer = false;
                for rack in inner_first.iter().copied() {
                    let known = &plan.racks[rack];
                    let own = lengths[known.first..=known.last].iter().sum::<f64>() + (known.first..known.last).map(|gap| gaps[gap] + around[1][gap] + around[0][gap + 1]).sum::<f64>() + leads[rack][0] + leads[rack][1];
                    let missing = ((self.heading(rack - 1, text) - own).max(0.0) / 2.0).ceil();
                    if missing > 0.0 { longer = true; for more in &mut more[rack] { *more += missing; } leads = self.leads(plan, &inner_first, text, right, &more); }
                }
                // An arrow across the flow comes down through the header of the lower group, behind the heading.
                for (ends, _) in &plan.across {
                    let (upper, lower) = if plan.rank[ends[0]] < plan.rank[ends[1]] { (ends[0], ends[1]) } else { (ends[1], ends[0]) };
                    let [one, other] = [upper, lower].map(|node| self.wide(&self.shapes[node], width, text) * self.shapes[node].share());
                    for rack in (1..=self.frames.len()).filter(|rack| plan.racks[*rack].first == ends[2] && (plan.reach[*rack][0]..plan.reach[*rack][1]).contains(&plan.rank[lower])) {
                        let missing = (self.heading(rack - 1, text) - self.border(rack - 1, text)[0] + routes::CLEAR + 1.0 - leads[rack][0] - lengths[ends[2]] / 2.0 - one.min(other)).ceil();
                        if missing > 0.0 { longer = true; more[rack][0] += missing; leads = self.leads(plan, &inner_first, text, right, &more); }
                    }
                }
                if !longer { break; }
                around = beyond(&leads);
                if total(width, 0.0, &around) <= length { break; }
            }
            if total(width, 0.0, &around) > length + 1e-6 { return None; }
            let (gaps, raised, room) = found?;
            (width, raised, if total(width, AIR, &around) <= length { gaps } else { airy(width, 0.0) }, room)
        } else {
            // The same question as above, along the flow.
            let widest_box = if open { whole.unwrap_or(widest) } else { 0.0 };
            if extents(&self.raised(&self.sizes(widest_box, text), widest_box, 0.0, right)).iter().sum::<f64>() + least_gaps.iter().sum::<f64>() + framed(&around) > length { return None; }
            let wide = |width: f64| (width * 0.16).clamp(18.0, 48.0);
            let fits = |width: f64| places::needed(plan, &self.room(order, &self.sizes(width, text).boxes, &labels, text, right, wide(width)), &order.rails) <= depth;
            let mut widths = if open { let most = if fits(widest) { widest } else { largest(widest, fits)? }; self.widths(most, most, text) } else if fits(0.0) { vec![0.0] } else { return None; };
            widths.extend(whole.filter(|whole| fits(*whole)));
            widths.into_iter().find_map(|width| {
                let sizes = self.sizes(width, text);
                let total = |share: f64| {
                    let raised = self.raised(&sizes, width, share, right);
                    let gaps: Vec<f64> = least_gaps.iter().map(|gap| gap + (52.0 - gap).max(0.0) * share).collect();
                    (extents(&raised).iter().sum::<f64>() + gaps.iter().sum::<f64>() + framed(&around), raised, gaps)
                };
                if total(0.0).0 > length { return None; }
                let share = if total(1.0).0 <= length { 1.0 } else { largest(1.0, |share| total(share).0 <= length)? };
                let (_, raised, gaps) = total(share);
                // What the frame has left goes between the boxes.
                let mut gap = wide(width);
                while gap < 80.0 && places::needed(plan, &self.room(order, &raised, &labels, text, right, gap + 8.0), &order.rails) <= depth { gap += 8.0; }
                let room = self.room(order, &raised, &labels, text, right, gap);
                Some((width, raised, gaps, room))
            })?
        };
        let lengths = extents(&boxes);
        // The first and the last layer reach the border of the frame unless the arrows would get too long for that.
        let free = length - lengths.iter().sum::<f64>() - gaps.iter().sum::<f64>() - framed(&around);
        let most = |gap: f64| gap.max(if right { (width * 0.62).clamp(56.0, 170.0) } else { 72.0 });
        let wanted: f64 = gaps.iter().map(|gap| most(*gap) - gap).sum();
        let given = free.clamp(0.0, wanted);
        if wanted > 0.0 { for gap in &mut gaps { *gap += (most(*gap) - *gap) * given / wanted; } }
        let mut rest = (free - given).max(0.0);
        // A few pixels more make no arrow too long.
        if rest < gaps.iter().sum::<f64>() * 0.25 { let share = rest / gaps.len() as f64; for gap in &mut gaps { *gap += share; } rest = 0.0; }
        let mut at = rest / 2.0;
        let mut layers: Vec<[f64; 2]> = Vec::new();
        for layer in 0..count {
            at += around[0][layer];
            let start = (at + 1e-6).floor();
            layers.push([start, start + lengths[layer]]);
            at += lengths[layer] + around[1][layer] + gaps.get(layer).copied().unwrap_or(0.0);
        }
        let ends = [(rest / 2.0 + 1.0).round(), (at - 1.0).floor()];
        let zones: Vec<[f64; 2]> = layers.windows(2).enumerate().map(|(gap, pair)| [pair[0][1] + around[1][gap], pair[1][0] - around[0][gap + 1]]).collect();
        let aside = plan.ways.iter().zip(aside).map(|(way, sides)| {
            let Way::Turn { from, .. } = way else { return [None; 2]; };
            [zones.get(plan.items[*from].last).map_or(ends[1], |zone| (zone[0] + routes::LEAD).round()), ends[0]].into_iter().zip(sides).map(|(at, used)| used.then_some(at)).collect::<Vec<_>>().try_into().expect("two ends")
        }).collect();
        let bends = zones.iter().enumerate().map(|(gap, zone): (usize, &[f64; 2])| { let [start, end] = margins(&around, gap); [zone[0] + start, zone[1] - end] }).collect();
        let score = self.score(order, right, text, wrap, &self.sizes(width, text), &boxes, &gaps);
        let mut boxes = boxes;
        self.hugged(&mut boxes, text);
        Some(Draft { order: index, right, text, wrap, boxes, layers, zones, bends, leads, aside, ends, room, score })
    }

    /// Heights and distances across a flow to the right: as near to what looks best as the frame allows.
    fn across(&self, order: &Order, sizes: &Sizes, labels: &[Option<[f64; 2]>], text: f64, width: f64, depth: f64) -> Option<(Vec<[f64; 2]>, Room)> {
        let tried = |share: f64| {
            let raised = self.raised(sizes, width, share, true);
            let height = raised.iter().map(|size| size[1]).fold(0.0, f64::max);
            let gap = NEAREST + ((height * 0.55).clamp(NEAREST, 64.0) - NEAREST) * share;
            let room = self.room(order, &raised, labels, text, true, gap);
            (places::needed(&order.plan, &room, &order.rails) <= depth).then_some((raised, room))
        };
        if let Some(found) = tried(1.0) { return Some(found); }
        let mut best = tried(0.0)?;
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..6 {
            let share = (low + high) / 2.0;
            match tried(share) { Some(found) => { best = found; low = share; } None => high = share }
        }
        Some(best)
    }

    /// What a direction and a number of rows are worth before anything is measured. A wide frame is read from left to right, the more so the
    /// longer the way is, and so is a chain in several rows, like the lines of a text; several columns make the reader go back up. A comb is
    /// read two boxes at a time, which is as easy from top to bottom. It is one line to follow, so two combs have to be worth their while. An
    /// arrow that leads back without need looks like a repetition, and several that run around the ends of the rows are harder to follow than
    /// one. Exits are easy to find beside a single line that runs on, but the ends of a tree are a list.
    fn bonus(&self, order: &Order, right: bool) -> f64 {
        let wide = ((self.scale.width / self.scale.height - 0.9) * 4.0).clamp(-4.0, 6.0);
        let more = (order.rows - 1) as f64;
        let (wide, price) = match order.combs { 0 => (if order.rows > 1 { wide } else { wide.min(2.0 * order.plan.layers.saturating_sub(1) as f64) }, 0.0), 1 => (wide.min(0.5), 0.0), _ => (wide.min(2.0), 5.5) };
        let exits = order.exits.map_or(0.0, |line| if line { 0.5 } else { -1.5 });
        exits - price - 4.0 * order.uneven - 2.0 * order.back as f64 - (2 * order.strands).saturating_sub(1) as f64 - 1.5 * order.pairs as f64 + if right { wide - 3.0 * more } else { -4.0 * more }
    }

    /// How good a draft is, in pixels of text: that is what a reader at the back of the room needs first.
    #[allow(clippy::too_many_arguments)]
    fn score(&self, order: &Order, right: bool, text: f64, wrap: usize, sizes: &Sizes, boxes: &[[f64; 2]], gaps: &[f64]) -> f64 {
        // Boxes that are much wider than high, or hardly wider than high, look like bars and pillars.
        let bars = boxes.iter().zip(&self.shapes).filter(|(_, shape)| !shape.picture).map(|(size, _)| (size[0] / size[1] - 4.5).max(0.0) + (1.4 - size[0] / size[1]).max(0.0) * 6.0).sum::<f64>() / boxes.len() as f64;
        let tight = gaps.iter().map(|gap| (40.0 - gap).max(0.0)).sum::<f64>() / gaps.len().max(1) as f64;
        // The labels of the arrows are smaller than the text of the boxes, and are to be read too.
        let small = (0..self.labels.len()).filter(|edge| !self.spec.edges[*edge].label.trim().is_empty()).map(|edge| (15.0 - self.label_text(edge, text)).max(0.0)).sum::<f64>() / self.labels.len().max(1) as f64;
        worth(text) + self.bonus(order, right) - sizes.wording - bars.min(6.0) - tight * 0.08 - small * 0.7 - 0.4 * (wrap - 1) as f64
    }

    fn draw(&self, orders: &[Order], draft: &Draft) -> Drawing {
        let order = &orders[draft.order];
        let plan = &order.plan;
        let depth = if draft.right { self.scale.height } else { self.scale.width };
        let mut rails = order.rails.clone();
        let mut places: Places = places::place(plan, &draft.room, &mut rails, depth);
        for place in places.reach.iter_mut().flatten() { *place = place.round(); }
        let blocks: Vec<Block> = self.shapes.iter().enumerate().map(|(node, shape)| {
            let [start, end] = draft.layers[plan.items[node].first];
            let (along, across) = if draft.right { (draft.boxes[node][0], draft.boxes[node][1]) } else { (draft.boxes[node][1], draft.boxes[node][0]) };
            let (middle, level) = (((start + end) / 2.0).round(), places.middle[node]);
            let before = if draft.right && shape.picture { draft.room.items[node][0] } else { across / 2.0 };
            let heart = if shape.picture && !draft.right { middle - along / 2.0 + shape.heart(draft.boxes[node], draft.text) } else { middle };
            Block { along: [middle - along / 2.0, middle + along / 2.0], heart, across: [level - before, level - before + across], share: shape.share(), decision: shape.decides() }
        }).collect();
        let mut frames: Vec<[[f64; 2]; 2]> = (1..=self.frames.len()).map(|rack| {
            let known = &plan.racks[rack];
            [[(draft.layers[known.first][0] - draft.leads[rack][0]).round(), (draft.layers[known.last][1] + draft.leads[rack][1]).round()], places.reach[rack]]
        }).collect();
        // A frame around a single layer hugs what is in it.
        for frame in &mut frames { if frame[0][0] > frame[0][1] { frame[0].reverse(); } }
        let place = |along: [f64; 2], across: [f64; 2]| if draft.right { [along[0], across[0], along[1] - along[0], across[1] - across[0]] } else { [across[0], along[0], across[1] - across[0], along[1] - along[0]] };
        let boxes: Vec<[f64; 4]> = blocks.iter().map(|block| place(block.along, block.across)).collect();
        let outlines: Vec<[f64; 4]> = frames.iter().map(|[along, across]| place(*along, *across)).collect();
        let headings: Vec<[f64; 4]> = outlines.iter().enumerate().map(|(frame, [x, y, _, _])| { let [padding, header] = self.border(frame, draft.text); [x + padding, y + 4.0, self.heading(frame, draft.text) - 2.0 * padding, header - 6.0] }).collect();
        let turned = |frame: &[f64; 4]| if draft.right { [[frame[0], frame[0] + frame[2]], [frame[1], frame[1] + frame[3]]] } else { [[frame[1], frame[1] + frame[3]], [frame[0], frame[0] + frame[2]]] };
        let turns: Vec<f64> = plan.racks.iter().enumerate().filter(|(_, rack)| rack.kind == Kind::Band).map(|(rack, _)| places.reach[rack]).collect::<Vec<_>>().windows(2).map(|pair| ((pair[0][1] + pair[1][0]) / 2.0).round()).collect();
        let [labels, wide] = [!draft.right, draft.right].map(|axis| (0..self.labels.len()).map(|edge| self.label(edge, draft.text, draft.wrap, SHORT).map(|size| size[usize::from(axis)])).collect::<Vec<Option<f64>>>());
        let length = if draft.right { self.scale.width } else { self.scale.height };
        let headed: Vec<_> = headings.iter().map(turned).collect();
        let field = Field { plan, blocks: &blocks, middle: &places.middle, zones: &draft.zones, bends: &draft.bends, looks: &self.looks, labels: &labels, wide: &wide, headings: &headed, turns: &turns, aside: &draft.aside, ends: draft.ends, length };
        let (mut paths, tracks) = field.paths();
        let steps = paths.iter().zip(&plan.ways).filter(|(path, _)| path.stepped()).flat_map(|(_, way)| if let Way::Through { path, .. } = way { path.as_slice() } else { &[] }.windows(2))
            .filter(|pair| (0.5..routes::STEP).contains(&(places.middle[pair[0]] - places.middle[pair[1]]).abs())).map(|pair| [pair[0], pair[1]]).collect();
        let mut behind = Vec::new();
        if !draft.right {
            for path in &mut paths { for point in &mut path.points { point.swap(0, 1); } }
            for ((path, way), (frame, [x, y, width, height])) in paths.iter().zip(&plan.ways).flat_map(|arrow| headings.iter().enumerate().map(move |heading| (arrow, heading))) {
                let rack = frame + 1;
                let (Way::Through { path: items, .. } | Way::Wrap { into: items, .. }) = way else { continue; };
                let Some(item) = items.iter().copied().find(|item| plan.items[*item].first == plan.racks[rack].first && plan.homes(*item).contains(&rack)) else { continue; };
                let cut = path.points.windows(2).filter(|pair| pair[0][0] == pair[1][0] && pair[0][1].min(pair[1][1]) < y + height && pair[0][1].max(pair[1][1]) > *y).map(|pair| pair[0][0]).filter(|at| (*x..x + width).contains(at));
                if let Some(at) = cut.reduce(f64::min) { behind.push((rack, item, places.middle[item] - places.reach[rack][0] + x + width + 6.0 - at)); }
            }
        }
        let mut drawing = Drawing { boxes, frames: outlines, paths, labels: vec![None; self.labels.len()], flaws: 0, shared: 0, missing: vec![0.0; tracks.len()], tracks, steps, behind };
        self.label_all(plan, draft, &headings, &mut drawing);
        // Two arrows that lie on each other cannot be told apart, which is worse than a label in the way.
        drawing.shared = drawing.paths.iter().zip(&self.net.arrows).enumerate().filter(|(at, (path, [from, _]))| self.shapes[*from].decides() && drawing.paths[..*at].iter().zip(&self.net.arrows).any(|(other, arrow)| arrow[0] == *from && other.points[0] == path.points[0])).count();
        drawing.flaws += self.flaws(&drawing, &headings) + 2 * drawing.tracks.iter().zip(&draft.zones).filter(|(tracks, zone)| **tracks > 1 && routes::apart(**zone, **tracks) < 8.0).count();
        drawing
    }

    fn label_all(&self, plan: &Plan, draft: &Draft, headings: &[[f64; 4]], drawing: &mut Drawing) {
        let lines: Vec<Vec<[f64; 2]>> = drawing.paths.iter().map(|path| path.points.clone()).collect();
        let mut solid: Vec<[f64; 4]> = drawing.boxes.clone();
        for (frame, outline) in drawing.frames.iter().enumerate() {
            let [x, y, width, height] = *outline;
            let header = headings[frame][3] + 6.0;
            solid.extend([[x, y, width, header], [x - 1.0, y, 2.0, height], [x + width - 1.0, y, 2.0, height], [x, y + height - 1.0, width, 2.0]]);
        }
        let area = [0.0, 0.0, self.scale.width, self.scale.height];
        // The labels with the least room first: those of the shortest arrows.
        let mut order: Vec<usize> = (0..self.labels.len()).collect();
        let length = |line: &[[f64; 2]]| line.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs() + (pair[1][1] - pair[0][1]).abs()).sum::<f64>();
        order.sort_by(|one, other| length(&lines[*one]).total_cmp(&length(&lines[*other])));
        for edge in order {
            let own = own_part(&lines, edge);
            let source = self.net.arrows[edge][0];
            // What a decision leads to is read right at the decision.
            let near = self.shapes[source].kind == NodeKind::Diamond && lines[edge].len() > 2;
            let mut best: Option<(routes::Spot, [f64; 2])> = None;
            for (wrap, short) in [(draft.wrap, SHORT), (2, SHORT - 1.0), (3, SHORT - 1.0)] {
                let Some(size) = self.label(edge, draft.text, wrap, short) else { break; };
                let Some(spot) = routes::spot(&lines[edge], size, own, near, &solid, &lines, area) else { continue; };
                if best.as_ref().is_none_or(|(known, _)| spot.harm < known.harm) { best = Some((spot, size)); }
                if best.as_ref().is_some_and(|(known, _)| known.harm == 0) { break; }
            }
            if let Some(size) = self.label(edge, draft.text, draft.wrap, SHORT) {
                if best.as_ref().is_none_or(|(spot, _)| spot.harm > 0) {
                    let (gap, room) = match (&plan.ways[edge], &best) {
                        (Way::Through { path, .. }, _) => (Some(plan.items[path[0]].last), size[usize::from(!draft.right)] + 10.0),
                        // Beside an arrow straight down the label may reach into the gap before the two boxes, in the middle of which others bend.
                        (Way::Across { one, .. } | Way::Beside { one, .. }, Some((spot, _))) if draft.right => (plan.items[*one].first.checked_sub(1), 2.0 * routes::reach(spot.frame, &lines) + 8.0),
                        _ => (None, 0.0),
                    };
                    if let Some(gap) = gap { drawing.missing[gap] = drawing.missing[gap].max(room); }
                }
                match &best { Some((spot, _)) => { solid.push(spot.frame); drawing.flaws += spot.harm.div_ceil(2); } None => drawing.flaws += 3 }
            }
            drawing.labels[edge] = best;
        }
    }

    /// What is wrong with a drawing: arrows through boxes and headings, and arrows on top of each other.
    fn flaws(&self, drawing: &Drawing, headings: &[[f64; 4]]) -> usize {
        let cuts = |points: &[[f64; 2]], frame: [f64; 4], space: f64| points.windows(2).any(|pair| {
            pair[0][0].min(pair[1][0]) < frame[0] + frame[2] - space && pair[0][0].max(pair[1][0]) > frame[0] + space && pair[0][1].min(pair[1][1]) < frame[1] + frame[3] - space && pair[0][1].max(pair[1][1]) > frame[1] + space
        });
        drawing.paths.iter().zip(&self.net.arrows).map(|(path, ends)| {
            2 * drawing.boxes.iter().enumerate().filter(|(node, frame)| !ends.contains(node) && cuts(&path.points, **frame, 1.0)).count()
                + headings.iter().filter(|frame| cuts(&path.points, **frame, 1.0)).count()
        }).sum()
    }
}

/// The room before the groups for an arrow that comes down from the row before.
const ASIDE: f64 = 24.0;

/// A label of so few characters stays on one line, unless there is no room for that.
const SHORT: f64 = 5.0;

/// The shortest gap between two layers: a straight arrow with its head.
const SHORTEST: f64 = 20.0;

/// The smallest distance across the flow, between two boxes or a box and a line.
const NEAREST: f64 = 14.0;

/// How much wider than a plain box each class of boxes is: what stands in a rhombus or an ellipse has less room.
const FACTORS: [f64; CLASSES] = [1.0, 1.25, 1.1, 1.0, 1.0];

/// How much wider than a plain box a decision is at most. A plain box has less room for its own text then, so this has to be worth its while.
const WIDEST: f64 = 1.75;
const BROAD: f64 = 0.7;

/// What an arrow keeps free at both ends of the gap behind a layer before it bends. The frames around the boxes there, which reach `around`
/// beyond them, are a part of its way already.
fn margins(around: &[Vec<f64>; 2], gap: usize) -> [f64; 2] { [(routes::LEAD - around[1][gap]).max(6.0), (routes::TAIL - around[0][gap + 1]).max(6.0)] }

/// The largest number up to `most` for which `fits` holds, to a five-hundredth part; `None` where there is none.
fn largest(most: f64, fits: impl Fn(f64) -> bool) -> Option<f64> {
    let (mut low, mut high) = (0.0, most);
    if fits(most) { return Some(most); }
    for _ in 0..9 { let middle = (low + high) / 2.0; if fits(middle) { low = middle; } else { high = middle; } }
    (low > 0.0).then_some(low)
}

/// The part of a line, as shares of its length, that it does not have in common with another arrow at either of its ends.
fn own_part(lines: &[Vec<[f64; 2]>], index: usize) -> [f64; 2] {
    let line = &lines[index];
    let length: f64 = line.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs() + (pair[1][1] - pair[0][1]).abs()).sum();
    let common = |one: &[[f64; 2]], other: &[[f64; 2]]| {
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 0.5 && (a[1] - b[1]).abs() < 0.5;
        if one.len() < 2 || other.len() < 2 || !near(one[0], other[0]) { return 0.0; }
        let mut sum = 0.0;
        for (a, b) in one.windows(2).zip(other.windows(2)) {
            let (first, second) = ([a[1][0] - a[0][0], a[1][1] - a[0][1]], [b[1][0] - b[0][0], b[1][1] - b[0][1]]);
            let axis = usize::from(first[0].abs() < first[1].abs());
            if second[1 - axis].abs() > 0.5 || first[axis] * second[axis] <= 0.0 { return sum; }
            sum += first[axis].abs().min(second[axis].abs());
            if (first[axis] - second[axis]).abs() > 0.5 { return sum; }
        }
        sum
    };
    let turned = |line: &Vec<[f64; 2]>| line.iter().rev().copied().collect::<Vec<_>>();
    let back = turned(line);
    let (mut start, mut end) = (0.0_f64, 0.0_f64);
    for (other, points) in lines.iter().enumerate() {
        if other == index { continue; }
        let other = turned(points);
        start = start.max(common(line, points)).max(common(line, &other));
        end = end.max(common(&back, points)).max(common(&back, &other));
    }
    if length <= 0.0 || start + end >= length { return [0.0, 1.0]; }
    [start / length, 1.0 - end / length]
}

/// Arranges `spec`, whose coordinates do not count. `open` has what the author left open about each box.
pub(super) fn arrange(spec: &GraphSpec, open: &[Open], direction: Option<GraphDirection>, stage: &Stage) -> Result<GraphSpec> {
    let mut task = Task::new(spec, open, stage)?;
    // Boxes whose text has a size already ask for one try only, with distances and labels that suit that text.
    let mut sizes: Vec<f64> = if open.iter().any(|open| open.text) { std::iter::once(task.text.max(LEAST)).chain(SIZES.into_iter().filter(|text| *text < task.text - 0.01)).collect() } else {
        let mut given: Vec<f64> = spec.nodes.iter().map(|node| node.font_size).collect();
        given.sort_by(f64::total_cmp);
        vec![given[given.len() / 2]]
    };
    sizes.dedup();
    let orders = task.orders();
    let mut best = task.best(orders.clone(), &sizes, direction);
    if task.decision > 0.0 {
        (task.broad, task.known) = (true, RefCell::default());
        let known = best.as_ref().map_or(f64::NEG_INFINITY, |(value, _, _)| *value + BROAD);
        best = task.best(orders, &sizes, direction).filter(|(value, _, _)| *value > known).or(best);
    }
    let Some((_, draft, drawing)) = best else {
        let Scale { width, height, .. } = task.scale;
        let given = if open.iter().any(|open| !open.width || !open.height || !open.text) { ", or smaller nodes: lower their width, height and font_size or, in a graph without coordinates, leave them out" } else { "" };
        return Err(Error::Invalid(format!("graph does not fit {width:.0}x{height:.0} at {LEAST:.0}px: {} nodes need more room; give the diagram a larger place, fewer nodes or shorter labels{given}", spec.nodes.len())));
    };
    Ok(task.write(&draft, &drawing))
}

impl Task<'_> {
    /// The best drawing of all orders, both directions and all sizes of the text, with what it is worth.
    fn best(&self, mut orders: Vec<Order>, sizes: &[f64], direction: Option<GraphDirection>) -> Option<(f64, Draft, Drawing)> {
        let mut drafts: Vec<Draft> = Vec::new();
        let wraps = if self.labels.iter().any(|label| set(label, f64::INFINITY).length > SHORT) { 3 } else { 1 };
        for order in 0..orders.len() {
            for right in [true, false] {
                if direction.is_some_and(|direction| (direction == GraphDirection::Right) != right) { continue; }
                for wrap in 1..=wraps {
                    // What fits with none of the smallest texts fits with no other. It takes more than one of them, because boxes are whole pixels wide.
                    if sizes.len() > 3 && sizes.iter().rev().take(3).all(|text| self.draft(&orders, order, right, *text, wrap).is_none()) { continue; }
                    let mut best = f64::NEG_INFINITY;
                    for text in sizes {
                        // Smaller text is only better where words break less and boxes look better, which has an end.
                        if best >= worth(*text) + self.bonus(&orders[order], right) - 0.4 * (wrap - 1) as f64 { break; }
                        if let Some(draft) = self.draft(&orders, order, right, *text, wrap) { best = best.max(draft.score); drafts.push(draft); }
                    }
                }
            }
        }
        drafts.sort_by(|one, other| other.score.total_cmp(&one.score));
        let mut best: Option<(f64, Draft, Drawing)> = None;
        for draft in drafts.into_iter().take(6) {
            if best.as_ref().is_some_and(|(value, _, _)| *value >= draft.score) { break; }
            let mut drawings = vec![(self.draw(&orders, &draft), draft)];
            // Only a drawing shows where arrows and labels are in each other's way, and which arrows miss being straight by a few pixels. Such
            // gaps get more room and such arrows one place for both ends, if need be with smaller text.
            for straight in [false, true] {
                let (drawing, draft) = &drawings[drawings.len() - 1];
                let mut order = orders[draft.order].clone();
                if straight {
                    if drawing.steps.is_empty() { continue; }
                    order.rails = places::straight(&order.plan, &order.rails, &drawing.steps);
                } else {
                    if drawing.missing.iter().all(|room| *room <= 0.0) && drawing.behind.is_empty() && drawing.tracks.iter().zip(&order.tracks).all(|(used, known)| used <= known) { continue; }
                    for (known, used) in order.tracks.iter_mut().zip(&drawing.tracks) { *known = (*known).max(*used); }
                    order.labels.clone_from(&drawing.missing);
                    order.behind.clone_from(&drawing.behind);
                }
                orders.push(order);
                let Some(better) = sizes.iter().filter(|text| **text <= draft.text).take(4).find_map(|text| self.draft(&orders, orders.len() - 1, draft.right, *text, draft.wrap)) else { continue; };
                drawings.push((self.draw(&orders, &better), better));
            }
            for (drawing, draft) in drawings {
                let value = draft.score - 5.0 * drawing.flaws as f64 - 2.0 * drawing.shared as f64 - 1.5 * drawing.steps.len().min(3) as f64;
                if best.as_ref().is_none_or(|(known, _, _)| value > *known) { best = Some((value, draft, drawing)); }
            }
        }
        best
    }

    /// The diagram in the units of the canvas.
    fn write(&self, draft: &Draft, drawing: &Drawing) -> GraphSpec {
        let scale = self.scale;
        let mut next = self.spec.clone();
        next.arranged = true;
        // Hundredths of a unit: middles are rounded, and sizes to an even number of hundredths, so that what was level stays level.
        let whole = |value: f64| (value * 100.0).round() / 100.0;
        let even = |value: f64| (value * 50.0).round() / 50.0;
        for ((node, shape), [x, y, width, height]) in next.nodes.iter_mut().zip(&self.shapes).zip(&drawing.boxes) {
            let size = [if shape.given[0].is_some() { node.width } else { even(width / scale.x).clamp(MIN_WIDTH, WIDTH) }, if shape.given[1].is_some() { node.height } else { even(height / scale.y).clamp(MIN_HEIGHT, HEIGHT - scale.top) }];
            let center = [whole((x + width / 2.0) / scale.x), whole(scale.top + (y + height / 2.0) / scale.y)];
            node.x = (center[0] - size[0] / 2.0).clamp(0.0, WIDTH - size[0]);
            node.y = (center[1] - size[1] / 2.0).clamp(scale.top, HEIGHT - size[1]);
            [node.width, node.height] = size;
            if shape.text.is_none() { node.font_size = draft.text; }
            // Below an icon both texts stand in the middle, as a label alone does.
            if shape.picture && node.detail.is_some() && node.text_align.is_none() { node.text_align = Some(GraphTextAlign::Center); }
        }
        for (frame, (group, [x, y, width, height])) in next.groups.iter_mut().zip(&drawing.frames).enumerate() {
            let [padding, header] = self.border(frame, draft.text);
            let (left, top) = ((x / scale.x).max(0.0), (scale.top + y / scale.y).max(scale.top));
            let (right, bottom) = (((x + width) / scale.x).min(WIDTH), (scale.top + (y + height) / scale.y).min(HEIGHT));
            group.x = whole(left); group.y = whole(top);
            group.width = whole(right - group.x).clamp(MIN_WIDTH, WIDTH - group.x); group.height = whole(bottom - group.y).clamp(MIN_HEIGHT, HEIGHT - group.y);
            // A little less than what was kept free, which leaves the rounding its room and is the same padding when it is read again.
            if !self.frames[frame].given[0] { group.padding = Some(((padding - 0.1) / scale.x.max(scale.y) * 10.0).floor() / 10.0); }
            if !self.frames[frame].given[1] { group.header_height = Some(((header / scale.y) * 10.0).round() / 10.0); }
            if self.frames[frame].text.is_none() { group.header_font_size = Some(self.header_text(frame, draft.text)); }
        }
        let unit = |point: [f64; 2]| [(point[0] / scale.x).clamp(0.0, WIDTH), (scale.top + point[1] / scale.y).clamp(scale.top, HEIGHT)];
        for index in 0..next.edges.len() {
            let path = &drawing.paths[index];
            let [from, to] = self.net.arrows[index];
            let port = |side: Side| match (side, draft.right) {
                (Side::Front, true) | (Side::End, false) => Port::Right,
                (Side::Back, true) | (Side::Start, false) => Port::Left,
                (Side::Start, true) | (Side::Back, false) => Port::Top,
                (Side::End, true) | (Side::Front, false) => Port::Bottom,
            };
            let offset = |end: usize, node: usize| {
                let port = port(path.sides[end]);
                let length = if matches!(port, Port::Left | Port::Right) { drawing.boxes[node][3] } else { drawing.boxes[node][2] };
                let share = (path.offsets[end] / length * 1e6).round() / 1e6;
                (share != 0.0).then(|| share.clamp(-0.5, 0.5))
            };
            let edge = &mut next.edges[index];
            (edge.source_port, edge.target_port) = (port(path.sides[0]), port(path.sides[1]));
            (edge.source_offset, edge.target_offset) = (offset(0, from), offset(1, to));
            (edge.route, edge.bend) = (Route::Straight, None);
            edge.waypoints.clear();
            if edge.label_font_size.is_none() && !edge.label.is_empty() { edge.label_font_size = Some(self.label_text(index, draft.text)); }
            let edge = &next.edges[index];
            let (source, target) = (&next.nodes[from], &next.nodes[to]);
            let (start, end) = (super::offset_endpoint(source, edge.source_port, target, edge.source_offset), super::offset_endpoint(target, edge.target_port, source, edge.target_offset));
            let (start, end) = ([start.0, start.1], [end.0, end.1]);
            let points: Vec<[f64; 2]> = path.points.iter().copied().map(unit).collect();
            let placement = match (&edge.label_placement, &drawing.labels[index]) {
                (None, Some((spot, size))) => {
                    // Beside the tip of a rhombus or an ellipse the arrow begins inside the frame of the box, before the way that `spot` counts.
                    let length = |pair: &[[f64; 2]]| ((pair[1][0] - pair[0][0]) * scale.x).abs() + ((pair[1][1] - pair[0][1]) * scale.y).abs();
                    let before = length(&[start, points[0]]);
                    let way: f64 = points.windows(2).map(length).sum();
                    let share = (before + spot.position * way) / (before + way + length(&[points[points.len() - 1], end]));
                    Some(GraphLabelPlacement { position: (share * 1e4).round() / 1e4, side: if spot.above { GraphLabelSide::Above } else { GraphLabelSide::Below }, offset: spot.offset, on_overlap: Default::default(), width: Some(size[0].max(LABEL)) })
                }
                (known, _) => known.clone(),
            };
            let flat = |pair: &[[f64; 2]]| (pair[0][1] - pair[1][1]).abs() < (pair[0][0] - pair[1][0]).abs();
            let route = match points.len() {
                2 => (Route::Straight, None, Vec::new()),
                3 => (Route::Elbow, None, Vec::new()),
                4 if flat(&points[0..2]) == flat(&points[2..4]) => {
                    let axis = usize::from(!flat(&points[0..2]));
                    let share = (points[1][axis] - start[axis]) / (end[axis] - start[axis]);
                    if (0.02..=0.98).contains(&share) { (Route::Elbow, Some((share * 1e5).round() / 1e5).filter(|share| *share != 0.5), Vec::new()) } else { (Route::Manual, None, Vec::new()) }
                }
                _ => (Route::Manual, None, Vec::new()),
            };
            let mut waypoints = route.2;
            if route.0 == Route::Manual {
                waypoints = points[1..points.len() - 1].to_vec();
                let last = waypoints.len() - 1;
                let (first_axis, last_axis) = (usize::from(flat(&points[0..2])), usize::from(flat(&points[points.len() - 2..])));
                // The corners lie exactly on the line of the ends, and what was one level stays one.
                let (one, other) = (waypoints[0][first_axis], waypoints[last][last_axis]);
                for point in &mut waypoints { if (point[first_axis] - one).abs() < 1e-6 { point[first_axis] = start[first_axis]; } }
                for point in &mut waypoints { if (point[last_axis] - other).abs() < 1e-6 { point[last_axis] = end[last_axis]; } }
            }
            let edge = &mut next.edges[index];
            (edge.route, edge.bend, edge.waypoints, edge.label_placement) = (route.0, route.1, waypoints, placement);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_that_is_longer_than_its_line_costs_more_than_any_division() {
        let theme = Theme::default();
        let mut widths = Widths::new(&theme);
        let mut shape = |label: &str, detail: &str| Shape {
            kind: NodeKind::Rectangle, picture: false, icon: false, label: widths.paragraphs(label, true).unwrap(), detail: widths.paragraphs(detail, false).unwrap(),
            text: None, detail_text: None, given: [None; 2], known: RefCell::default(),
        };
        let duties = shape("Web", "Renders the pages and checks the sign-in.");
        // The label has room in both boxes, and "Renders" in the wider one only.
        assert_eq!(duties.need(60.0, 20.0).1.harm, TORN);
        assert_eq!(duties.need(130.0, 20.0).1.harm, 0.0);
        let name = shape("Procurement", "");
        assert_eq!(name.need(60.0, 20.0).1.harm, TORN);
        assert_eq!(name.need(190.0, 20.0).1.harm, 0.0);
        // Two lines of running text are as good as one, and a column of them is not.
        assert_eq!(duties.need(240.0, 20.0).1.lines, 1);
        assert!(duties.need(110.0, 20.0).1.lines > 1);
    }
}
