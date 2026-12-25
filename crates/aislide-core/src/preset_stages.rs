//! The slides that open, divide and close a deck ("stages"): cover, section, statement and closing. Template version 2 of the design presets has
//! a layout for each; a deck without a preset gets the same four drawn on its slides.
//!
//! Every preset has one motif: large on the cover, cropped or quieter on the section slide, quieter still on the other two, so that a deck
//! reads as one family. The art is native vector shapes in theme colors and holds no text. It does not run behind text: its boxes stay clear
//! of the text frames, or one solid shape covers a frame whole. It lies inside the page, because the model refuses anything else, so a shape
//! that seems to run off the edge is drawn as a path that ends there.
use crate::{
    design::{resolve_color, SlideLayout, Theme},
    fields::{NUMBER_SIGN, PRESET_FOOTER, PRESET_NUMBER},
    model::{Element, Placeholder, PlaceholderKind, TextAlign, TextFormat, TextPadding, VerticalAlign},
    review::contrast_ratio,
    vector::{PathCommand, VectorPath},
    visual::{Gradient, GradientStop, VisualStyle},
};

/// Placeholder indices of the stage layouts. The title is 0; on statement and closing slides it is the small label above the headline.
pub(crate) const TITLE: u32 = 0;
/// The subtitle, or the headline of a statement or closing slide.
pub(crate) const MAIN: u32 = 1;
pub(crate) const ATTRIBUTION: u32 = 2;
pub(crate) const FOOTER: u32 = 11;
pub(crate) const NUMBER: u32 = 12;
pub(crate) const META: u32 = 13;
pub(crate) const NUMERAL: u32 = 14;

/// Line pitch of display text as a factor of its size.
pub(crate) const DISPLAY_LINE: f64 = 1.2;
/// Size of the numeral on a section slide. A text frame can say 120 at most, so the runs on the slide carry this size.
pub(crate) const NUMERAL_SIZE: f64 = 184.0;

type Frame = [f64; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind { Cover, Section, Statement, Closing }

impl Kind {
    pub(crate) const ALL: [Self; 4] = [Self::Cover, Self::Section, Self::Statement, Self::Closing];

    pub(crate) fn layout_id(self) -> &'static str {
        match self { Kind::Cover => "preset-cover", Kind::Section => "preset-section", Kind::Statement => "preset-statement", Kind::Closing => "preset-closing" }
    }
}

/// One stage: what is painted, from back to front, and the text templates with their placeholders.
#[derive(Clone, Debug)]
pub(crate) struct Stage {
    pub background: Option<String>,
    /// Whether the slide leaves out the shapes of the master, which belong to content slides.
    pub hides_master: bool,
    /// Solid area that carries the headline of a closing slide. The text on it needs it, unlike the art.
    pub band: Option<Element>,
    pub art: Vec<Element>,
    /// The short rule or ornament between two texts.
    pub mark: Vec<Element>,
    pub texts: Vec<Element>,
}

/// The ink of words on the accent color: white, or the dark of the theme where its accent is too light for white. All words of a slide have the
/// same one, so it has the contrast that the small ones among them need.
pub(crate) fn ink(theme: &Theme) -> &'static str {
    let ratio = |ink: &str| contrast_ratio(&resolve_color(ink, Some(theme)), &resolve_color("@accent1", Some(theme))).unwrap_or(1.0);
    if ratio("@lt1") < 4.5 && ratio("@dk1") > ratio("@lt1") { "@dk1" } else { "@lt1" }
}

/// The texts of a layout that stand on the accent color, which is that of its page or of the last rectangle that lies under the whole text.
pub(crate) fn on_accent(layout: &SlideLayout) -> Vec<usize> {
    let covers = |under: &Element, text: &Element| {
        let ((_, x, y, width, height), (_, left, top, across, down)) = (under.bounds(), text.bounds());
        x <= left && y <= top && x + width >= left + across && y + height >= top + down
    };
    layout.elements.iter().enumerate().filter(|(index, text)| {
        let surface = layout.elements[..*index].iter().rev().find_map(|under| match under { Element::Rect { fill, visual: None, .. } if covers(under, text) => Some(fill), _ => None });
        matches!(text, Element::Text { .. }) && surface.or(layout.background.as_ref()).is_some_and(|surface| surface == "@accent1")
    }).map(|(index, _)| index).collect()
}

/// Placeholders of these layouts that may stay empty. A slide that gets the layout has only the others filled with sample text.
pub(crate) fn optional(layout_id: &str, index: u32) -> bool {
    matches!((layout_id, index), ("preset-cover", META) | ("preset-section", MAIN | NUMERAL) | ("preset-statement", ATTRIBUTION))
}

/// Margin and type sizes that the four stages of one design share.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Voice { pub margin: f64, pub display: f64, pub lead: f64, pub label: f64, pub caption: f64 }

impl Voice {
    /// Height of a frame that holds this many lines at display size, on the 8 px grid.
    fn lines(&self, count: f64) -> f64 { ((self.display * DISPLAY_LINE * count + 8.0) / 8.0).ceil() * 8.0 }
}

// Shapes, in page pixels.

fn short(value: f64) -> f64 { (value * 10_000.0).round() / 10_000.0 }

fn rect(id: impl Into<String>, frame: Frame, fill: &str) -> Element {
    Element::Rect { id: id.into(), x: frame[0], y: frame[1], width: frame[2], height: frame[3], fill: fill.into(), visual: None }
}

fn styled(mut element: Element, change: impl FnOnce(&mut VisualStyle)) -> Element {
    if let Some(visual) = element.visual_mut() { change(visual.get_or_insert_with(Default::default)); }
    element
}

fn sheer(element: Element, opacity: f64) -> Element { if opacity < 1.0 { styled(element, |visual| visual.opacity = Some(opacity)) } else { element } }

/// Linear gradient; 90 degrees runs from top to bottom.
fn shaded(element: Element, angle: f64, from: (&str, f64), to: (&str, f64)) -> Element {
    let stop = |offset, (color, opacity): (&str, f64)| GradientStop { offset, color: color.into(), opacity };
    styled(element, |visual| visual.gradient = Some(Gradient::Linear { angle, stops: vec![stop(0.0, from), stop(1.0, to)] }))
}

/// The box around the points, in whole pixels, and the points as fractions of it. A file rounds place and size of a box one by one: with half
/// pixels, a box at the page edge would end just outside the page there, and everyone who opens the file would be told so.
fn boxed(points: &[[f64; 2]]) -> (Frame, impl Fn(&[f64; 2]) -> [f64; 2]) {
    let edge = |axis: usize, pick: fn(f64, f64) -> f64, start: f64| short(points.iter().map(|point| point[axis]).fold(start, pick));
    let (left, top) = (edge(0, f64::min, f64::INFINITY).floor(), edge(1, f64::min, f64::INFINITY).floor());
    let (width, height) = (edge(0, f64::max, 0.0).ceil() - left, edge(1, f64::max, 0.0).ceil() - top);
    ([left, top, width, height], move |[x, y]| [short(((x - left) / width).clamp(0.0, 1.0)), short(((y - top) / height).clamp(0.0, 1.0))])
}

fn polygon(id: impl Into<String>, points: &[[f64; 2]], fill: &str) -> Element {
    let ([x, y, width, height], within) = boxed(points);
    Element::Polygon { id: id.into(), x, y, width, height, points: points.iter().map(within).collect(), fill: fill.into(), stroke: "@dk1".into(), stroke_width: 0.0, visual: None }
}

/// An outline with curves or holes.
pub(crate) fn outline(id: impl Into<String>, commands: Vec<PathCommand>, fill: &str) -> Element {
    let page = VectorPath { commands };
    let ([x, y, width, height], within) = boxed(&page.points());
    let path = VectorPath { commands: page.commands.iter().map(|command| match command {
        PathCommand::Move { point } => PathCommand::Move { point: within(point) },
        PathCommand::Line { point } => PathCommand::Line { point: within(point) },
        PathCommand::Quadratic { control, point } => PathCommand::Quadratic { control: within(control), point: within(point) },
        PathCommand::Cubic { control1, control2, point } => PathCommand::Cubic { control1: within(control1), control2: within(control2), point: within(point) },
        PathCommand::Close => PathCommand::Close,
    }).collect() };
    let element = Element::Polygon { id: id.into(), x, y, width, height, points: path.points(), fill: fill.into(), stroke: "@dk1".into(), stroke_width: 0.0, visual: None };
    styled(element, |visual| visual.path = Some(path))
}

/// Point on a circle; the angle grows clockwise, because y grows downwards.
fn on([x, y]: [f64; 2], radius: f64, degrees: f64) -> [f64; 2] {
    let (sine, cosine) = degrees.to_radians().sin_cos();
    [x + radius * cosine, y + radius * sine]
}

/// Cubic pieces of an arc, each at most 45 degrees long. The pen is already at the start.
fn arc([x, y]: [f64; 2], radius: f64, from: f64, to: f64) -> Vec<PathCommand> {
    let pieces = ((to - from).abs() / 45.0).ceil().max(1.0);
    let step = (to - from).to_radians() / pieces;
    let reach = 4.0 / 3.0 * (step / 4.0).tan();
    (0..pieces as usize).map(|index| {
        let start = from.to_radians() + step * index as f64;
        let ((sine, cosine), (end_sine, end_cosine)) = (start.sin_cos(), (start + step).sin_cos());
        PathCommand::Cubic {
            control1: [x + radius * (cosine - reach * sine), y + radius * (sine + reach * cosine)],
            control2: [x + radius * (end_cosine + reach * end_sine), y + radius * (end_sine - reach * end_cosine)],
            point: [x + radius * end_cosine, y + radius * end_sine],
        }
    }).collect()
}

/// A thin ring that the right edge of the page cuts.
fn cut_ring(id: String, center: [f64; 2], radius: f64, thickness: f64, fill: &str) -> Element {
    let cut = |radius: f64| ((1280.0 - center[0]) / radius).acos().to_degrees();
    let (outer, inner) = (radius + thickness / 2.0, radius - thickness / 2.0);
    let (from, back) = (cut(outer), cut(inner));
    let mut commands = vec![PathCommand::Move { point: on(center, outer, from) }];
    commands.extend(arc(center, outer, from, 360.0 - from));
    commands.push(PathCommand::Line { point: on(center, inner, 360.0 - back) });
    commands.extend(arc(center, inner, 360.0 - back, back));
    commands.push(PathCommand::Close);
    outline(id, commands, fill)
}

fn disc(id: String, [x, y]: [f64; 2], radius: f64, fill: &str) -> Element {
    Element::Shape { id, x: short(x - radius), y: short(y - radius), width: short(radius * 2.0), height: short(radius * 2.0), preset: "ellipse".into(), fill: fill.into(), stroke: "@dk1".into(), stroke_width: 0.0, rotation: 0.0,
        text: String::new(), font_size: 18.0, color: "@dk1".into(), bold: false, format: TextFormat::default(), visual: None }
}

/// The border of a rectangle as one filled path with a hole, which keeps it inside its frame.
fn border(id: String, [x, y, width, height]: Frame, thickness: f64, fill: &str) -> Element {
    let contour = |points: [[f64; 2]; 4]| {
        let mut commands = vec![PathCommand::Move { point: points[0] }];
        commands.extend(points[1..].iter().map(|point| PathCommand::Line { point: *point }));
        commands.push(PathCommand::Close);
        commands
    };
    let (right, bottom) = (x + width, y + height);
    let mut commands = contour([[x, y], [right, y], [right, bottom], [x, bottom]]);
    // The fill rule counts windings, so the hole runs the other way round.
    commands.extend(contour([[x + thickness, y + thickness], [x + thickness, bottom - thickness], [right - thickness, bottom - thickness], [right - thickness, y + thickness]]));
    outline(id, commands, fill)
}

/// The border of a rectangle as four strips, for one that runs around text: a single shape would have its box behind that text.
fn strips(id: &str, [x, y, width, height]: Frame, thickness: f64, fill: &str) -> Vec<Element> {
    let inner = height - thickness * 2.0;
    [("top", [x, y, width, thickness]), ("bottom", [x, y + height - thickness, width, thickness]), ("left", [x, y + thickness, thickness, inner]), ("right", [x + width - thickness, y + thickness, thickness, inner])]
        .into_iter().map(|(side, frame)| rect(format!("{id}-{side}"), frame, fill)).collect()
}

/// Touching columns that rise towards the right and dissolve towards the floor: top and opacity of each.
fn columns(id: &str, left: f64, floor: f64, fill: &str, foot: f64, tops: &[(f64, f64)]) -> Vec<Element> {
    tops.iter().enumerate().map(|(index, (top, opacity))| shaded(rect(format!("{id}-column-{}", index + 1), [left + index as f64 * 104.0, *top, 104.0, floor - top], fill), 90.0, (fill, *opacity), (fill, foot))).collect()
}

/// Squares of a grid that starts at `left`: column, row, color, opacity.
fn mosaic(id: &str, left: f64, size: f64, cells: &[(f64, f64, &str, f64)]) -> Vec<Element> {
    cells.iter().enumerate().map(|(index, (column, row, fill, opacity))| sheer(rect(format!("{id}-cell-{}", index + 1), [left + column * size, row * size, size, size], fill), *opacity)).collect()
}

#[derive(Clone, Copy)]
enum Tile {
    Square, Circle,
    /// Quarter disc with its center in this corner of the tile.
    TopLeft, TopRight, BottomRight, BottomLeft,
}

fn tiles(id: &str, left: f64, size: f64, list: &[(f64, f64, Tile, &str, f64)]) -> Vec<Element> {
    list.iter().enumerate().map(|(index, (column, row, tile, fill, opacity))| {
        let (id, x, y) = (format!("{id}-tile-{}", index + 1), left + column * size, row * size);
        let quarter = |id: String, corner: [f64; 2], from: f64| {
            let mut commands = vec![PathCommand::Move { point: corner }, PathCommand::Line { point: on(corner, size, from) }];
            commands.extend(arc(corner, size, from, from + 90.0));
            commands.push(PathCommand::Close);
            outline(id, commands, fill)
        };
        sheer(match tile {
            Tile::Square => rect(id, [x, y, size, size], fill),
            Tile::Circle => disc(id, [x + size / 2.0, y + size / 2.0], size / 2.0, fill),
            Tile::TopLeft => quarter(id, [x, y], 0.0),
            Tile::TopRight => quarter(id, [x + size, y], 90.0),
            Tile::BottomRight => quarter(id, [x + size, y + size], 180.0),
            Tile::BottomLeft => quarter(id, [x, y + size], 270.0),
        }, *opacity)
    }).collect()
}

/// A small rotated square between two hairlines.
fn ornament(id: &str, [x, y]: [f64; 2], wing: f64, fill: &str) -> Vec<Element> {
    vec![rect(format!("{id}-hairline-left"), [x - 20.0 - wing, y - 0.5, wing, 1.0], fill), polygon(format!("{id}-diamond"), &[[x, y - 7.0], [x + 7.0, y], [x, y + 7.0], [x - 7.0, y]], fill), rect(format!("{id}-hairline-right"), [x + 20.0, y - 0.5, wing, 1.0], fill)]
}

// Text templates.

#[derive(Clone, Copy)]
struct Look<'a> { size: f64, color: &'a str, bold: bool, major: bool, align: TextAlign, vertical: VerticalAlign }

fn words(id: &str, frame: Frame, sample: &str, kind: PlaceholderKind, index: u32, look: Look<'_>) -> Element {
    // The lines of a text are closer together than its font is high, so the tail of a "g" in the last line reaches below that line. A text that
    // stands on the lower edge of its frame gets room for it, because some viewers cut a text at its frame.
    let tails = if look.vertical == VerticalAlign::Bottom { (look.size * 0.16).ceil() } else { 0.0 };
    Element::Text { id: id.into(), x: frame[0], y: frame[1], width: frame[2], height: frame[3] + tails, text: sample.into(), font_size: look.size, color: look.color.into(), bold: look.bold, visual: None,
        format: TextFormat { font_family: Some(if look.major { "@major" } else { "@minor" }.into()), alignment: look.align, vertical: look.vertical, placeholder: Some(Placeholder { kind, index }), padding: (tails > 0.0).then(|| TextPadding { bottom: tails, ..Default::default() }), ..Default::default() } }
}

/// The room below the last line of such a text.
pub(crate) fn foot(format: &TextFormat) -> f64 { format.padding.as_ref().map_or(0.0, |padding| padding.bottom) }

/// The footer and the slide number of a layout or master. They are placeholders, the number with its field, so that PowerPoint's Header &
/// Footer dialog works on them. A slide carries one only when it is composed with it or the deck has it switched on: see `fields::left_out`.
pub(crate) fn furniture(owner: &str, footer: Frame, footer_color: &str, number: Frame, number_color: &str, size: f64) -> Vec<Element> {
    let look = |color, align| Look { size, color, bold: false, major: false, align, vertical: VerticalAlign::Middle };
    let mut numbered = words(PRESET_NUMBER, number, NUMBER_SIGN, PlaceholderKind::SlideNumber, NUMBER, look(number_color, TextAlign::Right));
    if let Element::Text { text, format, .. } = &mut numbered { format.paragraphs = vec![crate::fields::slide_number(owner, PRESET_NUMBER, text)]; }
    vec![words(PRESET_FOOTER, footer, "", PlaceholderKind::Footer, FOOTER, look(footer_color, TextAlign::Left)), numbered]
}

/// Colors and frames of the four stages as most presets have them; a preset changes what its art asks for.
#[derive(Clone, Copy)]
struct Plan {
    align: TextAlign, bold: bool,
    /// Left edge and width of the text column of the cover, the section and the statement or closing slide.
    x: f64, widths: [f64; 3],
    /// The title of the cover stands on this line, and the subtitle follows after the gap. The date line is at `meta`.
    cover: Cover, section: Section, statement: Statement, closing: Closing,
}
#[derive(Clone, Copy)]
struct Cover { background: &'static str, ink: &'static str, muted: &'static str, base: f64, gap: f64, meta: f64 }
/// `numeral` is the top and height of the numeral, `base` the line the title stands on, `text` the top of the lines below it.
#[derive(Clone, Copy)]
struct Section { background: &'static str, muted: &'static str, numeral: [f64; 2], base: f64, text: f64 }
/// The headline starts at `top`, and the label ends `gap` above it, with the mark between them.
#[derive(Clone, Copy)]
struct Statement { background: &'static str, ink: &'static str, muted: &'static str, top: f64, gap: f64 }
/// Top and height of the label and of the message.
#[derive(Clone, Copy)]
struct Closing { label: [f64; 2], message: [f64; 2] }

impl Plan {
    fn new(voice: &Voice) -> Self {
        Self {
            align: TextAlign::Left, bold: true, x: voice.margin, widths: [760.0, 848.0, 960.0],
            cover: Cover { background: "@lt1", ink: "@dk1", muted: "@dk2", base: 392.0, gap: 48.0, meta: 636.0 },
            section: Section { background: "@accent1", muted: "@lt1", numeral: [48.0, NUMERAL_SIZE], base: 512.0, text: 566.0 },
            statement: Statement { background: "@lt2", ink: "@dk1", muted: "@dk2", top: 288.0, gap: 48.0 },
            closing: Closing { label: [64.0, 56.0], message: [136.0, 168.0] },
        }
    }

    fn headline(&self, voice: &Voice, color: &'static str, vertical: VerticalAlign) -> Look<'static> { Look { size: voice.display, color, bold: self.bold, major: true, align: self.align, vertical } }
    fn plain(&self, size: f64, color: &'static str) -> Look<'static> { Look { size, color, bold: false, major: false, align: self.align, vertical: VerticalAlign::Top } }
    fn label(&self, voice: &Voice, color: &'static str) -> Look<'static> { Look { bold: true, vertical: VerticalAlign::Bottom, ..self.plain(voice.label, color) } }

    fn cover(&self, voice: &Voice, art: Vec<Element>, mark: Vec<Element>) -> Stage {
        let (plan, width, height) = (self.cover, self.widths[0], voice.lines(3.0));
        let top = plan.base + plan.gap;
        Stage { background: Some(plan.background.into()), hides_master: true, band: None, art, mark, texts: vec![
            words("title", [self.x, plan.base - height, width, height], "Presentation title", PlaceholderKind::Title, TITLE, self.headline(voice, plan.ink, VerticalAlign::Bottom)),
            words("subtitle", [self.x, top, width, plan.meta - 24.0 - top], "Subtitle", PlaceholderKind::Subtitle, MAIN, self.plain(voice.lead, plan.muted)),
            words("meta", [self.x, plan.meta, width, 28.0], "Date, organization or presenter", PlaceholderKind::Body, META, Look { vertical: VerticalAlign::Middle, ..self.plain(voice.caption, plan.muted) }),
        ] }
    }

    fn section(&self, voice: &Voice, art: Vec<Element>, mark: Vec<Element>) -> Stage {
        let (plan, width) = (self.section, self.widths[1]);
        // Three lines, or as many as there is room for below the numeral. The composer moves the numeral up for a longer title.
        let height = voice.lines(3.0).min(plan.base - plan.numeral[0] - plan.numeral[1]);
        // Large digits have space on their left; without it the numeral stands on the same edge as the title.
        let numeral = if self.align == TextAlign::Center { [self.x, plan.numeral[0], width, plan.numeral[1]] } else { [self.x - 9.0, plan.numeral[0], 640.0, plan.numeral[1]] };
        Stage { background: Some(plan.background.into()), hides_master: true, band: None, art, mark, texts: vec![
            words("number", numeral, "01", PlaceholderKind::Body, NUMERAL, Look { size: (plan.numeral[1] / 1.3).floor().min(120.0), ..self.headline(voice, "@lt1", VerticalAlign::Top) }),
            words("title", [self.x, plan.base - height, width, height], "Section title", PlaceholderKind::Title, TITLE, self.headline(voice, "@lt1", VerticalAlign::Bottom)),
            words("subtitle", [self.x, plan.text, width, 80.0], "What this section covers", PlaceholderKind::Body, MAIN, self.plain(voice.lead, plan.muted)),
        ] }
    }

    fn statement(&self, voice: &Voice, art: Vec<Element>, mark: Vec<Element>) -> Stage {
        let (plan, width, height) = (self.statement, self.widths[2], voice.lines(3.0));
        Stage { background: Some(plan.background.into()), hides_master: true, band: None, art, mark, texts: vec![
            words("title", [self.x, plan.top - plan.gap - 88.0, width, 88.0], "Topic", PlaceholderKind::Title, TITLE, self.label(voice, plan.muted)),
            words("statement", [self.x, plan.top, width, height], "One sentence to remember", PlaceholderKind::Body, MAIN, self.headline(voice, plan.ink, VerticalAlign::Top)),
            words("attribution", [self.x, plan.top + height + 16.0, width, 32.0], "Source", PlaceholderKind::Body, ATTRIBUTION, self.plain(voice.caption, plan.muted)),
        ] }
    }

    /// The master stays in view: the band covers what it has at the top, and its rule at the foot goes with the cards.
    fn closing(&self, voice: &Voice, band: &str, art: Vec<Element>) -> Stage {
        let (plan, width) = (self.closing, if self.align == TextAlign::Center { self.widths[2] } else { 800.0 });
        Stage { background: None, hides_master: false, band: Some(rect("preset-closing-band", [0.0, 0.0, 1280.0, CLOSING_BAND], band)), art, mark: Vec::new(), texts: vec![
            words("title", [self.x, plan.label[0], width, plan.label[1]], "Topic", PlaceholderKind::Title, TITLE, self.label(voice, "@lt1")),
            words("message", [self.x, plan.message[0], width, plan.message[1]], "Closing message", PlaceholderKind::Body, MAIN, self.headline(voice, "@lt1", VerticalAlign::Top)),
        ] }
    }
}

/// Height of the band of a closing slide.
pub(crate) const CLOSING_BAND: f64 = 336.0;

/// Top of the cards below the band of a closing slide.
pub(crate) const CLOSING_CARDS: f64 = 376.0;

/// The stages of a preset on the 1280 x 720 page, in the order cover, section, statement, closing.
pub(crate) fn stages(id: &str, voice: &Voice) -> [Stage; 4] {
    let margin = voice.margin;
    let mut plan = Plan::new(voice);
    let rule = |stage: &str, y: f64, width: f64, height: f64, fill: &str| vec![rect(format!("preset-{stage}-rule"), [margin, y, width, height], fill)];
    match id {
        // A grid of squares in tints of one color, with a single one in the second.
        "public" => {
            let (one, two, white) = ("@accent1", "@accent2", "@lt1");
            [
                plan.cover(voice, mosaic("preset-cover", 800.0, 120.0, &[(3.0, 0.0, one, 1.0), (2.0, 0.0, one, 0.12), (1.0, 1.0, one, 0.08), (3.0, 1.0, one, 0.24), (2.0, 2.0, one, 0.5), (3.0, 2.0, one, 0.12), (1.0, 3.0, one, 0.16), (3.0, 3.0, two, 1.0), (2.0, 4.0, one, 0.24), (1.0, 5.0, one, 0.5), (2.0, 5.0, one, 1.0), (3.0, 5.0, one, 0.12)]), rule("cover", 412.0, 72.0, 6.0, one)),
                plan.section(voice, mosaic("preset-section", 800.0, 120.0, &[(3.0, 0.0, white, 0.16), (2.0, 1.0, white, 0.08), (3.0, 2.0, white, 0.3), (3.0, 3.0, white, 0.08), (2.0, 4.0, white, 0.2), (1.0, 5.0, white, 0.1), (3.0, 5.0, white, 0.16)]), rule("section", 536.0, 72.0, 6.0, white)),
                plan.statement(voice, mosaic("preset-statement", 800.0, 120.0, &[(3.0, 0.0, one, 0.14), (3.0, 2.0, one, 0.07), (3.0, 4.0, one, 0.14), (2.0, 5.0, one, 0.3), (3.0, 5.0, one, 1.0)]), rule("statement", 256.0, 72.0, 6.0, one)),
                plan.closing(voice, one, mosaic("preset-closing", 832.0, 112.0, &[(3.0, 0.0, white, 0.2), (2.0, 1.0, white, 0.1), (3.0, 1.0, white, 0.3), (1.0, 2.0, white, 0.07), (3.0, 2.0, white, 0.14)])),
            ]
        }
        // One very large thin ring with a dot on it.
        "minimal" => {
            plan.widths = [720.0, 744.0, 960.0];
            plan.section.text = 536.0;
            let ring = |stage: &str, center: [f64; 2], radius: f64, thickness: f64, dot: (f64, f64), fill: &str, opacity: f64| vec![sheer(cut_ring(format!("preset-{stage}-ring"), center, radius, thickness, fill), opacity), disc(format!("preset-{stage}-dot"), on(center, radius, dot.0), dot.1, fill)];
            plan.statement.background = "@lt1";
            [
                plan.cover(voice, ring("cover", [1160.0, 360.0], 296.0, 3.0, (152.0, 15.0), "@accent1", 1.0), Vec::new()),
                plan.section(voice, ring("section", [1160.0, 360.0], 296.0, 3.0, (152.0, 15.0), "@lt1", 0.6), Vec::new()),
                plan.statement(voice, ring("statement", [1220.0, 504.0], 150.0, 2.0, (205.0, 9.0), "@accent1", 0.6), rule("statement", 256.0, 48.0, 3.0, "@accent1")),
                plan.closing(voice, "@accent1", ring("closing", [1190.0, 168.0], 120.0, 2.0, (152.0, 9.0), "@lt1", 0.6)),
            ]
        }
        // An accent panel that runs off the dark page, crossed by fine lines, and a frame that overlaps its edge.
        "stylish" => {
            let panel = |stage: &str, frame: Frame, from: &str, to: &str, lines: usize, border_frame: Frame, line_opacity: f64| {
                let mut art = vec![shaded(rect(format!("preset-{stage}-panel"), frame, from), 60.0, (from, 1.0), (to, 1.0))];
                art.extend((1..=lines).map(|index| sheer(rect(format!("preset-{stage}-line-{index}"), [frame[0], frame[1] + index as f64 * 112.0, frame[2], 1.0], "@lt1"), line_opacity)));
                art.push(border(format!("preset-{stage}-frame"), border_frame, 2.0, "@lt1"));
                art
            };
            plan.cover = Cover { background: "@dk1", ink: "@lt1", muted: "@lt2", ..plan.cover };
            plan.statement = Statement { background: "@dk1", ink: "@lt1", muted: "@lt2", ..plan.statement };
            [
                plan.cover(voice, panel("cover", [912.0, 0.0, 368.0, 560.0], "@accent1", "@accent3", 4, [856.0, 304.0, 280.0, 336.0], 0.28), rule("cover", 412.0, 64.0, 3.0, "@lt1")),
                plan.section(voice, panel("section", [1040.0, 0.0, 240.0, 560.0], "@accent3", "@dk1", 4, [984.0, 304.0, 184.0, 336.0], 0.24), rule("section", 536.0, 64.0, 3.0, "@lt1")),
                plan.statement(voice, panel("statement", [1168.0, 0.0, 112.0, 560.0], "@accent1", "@accent3", 0, [1112.0, 448.0, 112.0, 192.0], 0.0), rule("statement", 256.0, 64.0, 3.0, "@lt1")),
                plan.closing(voice, "@dk1", panel("closing", [1016.0, 0.0, 264.0, 272.0], "@accent1", "@accent3", 0, [960.0, 136.0, 200.0, 168.0], 0.0)),
            ]
        }
        // Geometric tiles in three colors.
        "pop" => {
            use Tile::{BottomLeft, BottomRight, Circle, Square, TopLeft, TopRight};
            let (one, two, three, white) = ("@accent1", "@accent2", "@accent3", "@lt1");
            plan.cover.background = "@lt2";
            plan.section.text = 568.0;
            plan.widths[2] = 920.0;
            [
                plan.cover(voice, tiles("preset-cover", 848.0, 144.0, &[(2.0, 0.0, BottomLeft, one, 1.0), (1.0, 0.0, Circle, three, 1.0), (2.0, 1.0, Square, two, 1.0), (1.0, 1.0, BottomRight, one, 1.0), (2.0, 2.0, Circle, one, 1.0), (1.0, 2.0, Square, three, 1.0), (0.0, 3.0, BottomRight, two, 1.0), (1.0, 3.0, TopLeft, one, 1.0), (2.0, 3.0, TopRight, three, 1.0), (0.0, 4.0, Circle, one, 1.0), (1.0, 4.0, Square, two, 1.0), (2.0, 4.0, TopLeft, one, 1.0)]), rule("cover", 412.0, 72.0, 8.0, one)),
                plan.section(voice, tiles("preset-section", 848.0, 144.0, &[(2.0, 0.0, BottomLeft, white, 0.2), (2.0, 1.0, Square, white, 0.12), (2.0, 2.0, Circle, white, 0.28), (1.0, 3.0, BottomRight, white, 0.12), (2.0, 3.0, TopRight, white, 0.2), (1.0, 4.0, Circle, white, 0.2), (2.0, 4.0, Square, white, 0.12)]), rule("section", 536.0, 72.0, 8.0, white)),
                plan.statement(voice, tiles("preset-statement", 848.0, 144.0, &[(2.0, 3.0, BottomRight, three, 1.0), (1.0, 4.0, Circle, two, 1.0), (2.0, 4.0, Square, one, 1.0)]), rule("statement", 256.0, 72.0, 8.0, one)),
                plan.closing(voice, one, tiles("preset-closing", 944.0, 112.0, &[(2.0, 0.0, BottomLeft, white, 0.24), (2.0, 1.0, Square, white, 0.14), (1.0, 1.0, BottomRight, white, 0.2), (2.0, 2.0, Circle, white, 0.28), (1.0, 2.0, Square, white, 0.12)])),
            ]
        }
        // Large diagonal planes that sweep in from the right, all with one slope per slide.
        "dynamic" => {
            let plane = |stage: &str, index: usize, points: &[[f64; 2]], fill: &str| polygon(format!("preset-{stage}-plane-{index}"), points, fill);
            plan.widths = [780.0, 880.0, 960.0];
            plan.cover = Cover { background: "@accent1", ink: "@lt1", muted: "@lt1", base: 424.0, gap: 36.0, ..plan.cover };
            plan.section.text = 536.0;
            plan.closing = Closing { label: [48.0, 56.0], message: [120.0, 192.0] };
            [
                plan.cover(voice, vec![plane("cover", 1, &[[1152.0, 0.0], [1280.0, 0.0], [1280.0, 720.0], [936.0, 720.0]], "@dk1"), sheer(plane("cover", 2, &[[1056.0, 0.0], [1152.0, 0.0], [936.0, 720.0], [840.0, 720.0]], "@lt1"), 0.18), plane("cover", 3, &[[1280.0, 360.0], [1280.0, 720.0], [1172.0, 720.0]], "@accent1")], Vec::new()),
                plan.section(voice, vec![plane("section", 1, &[[1280.0, 120.0], [1280.0, 720.0], [1100.0, 720.0]], "@dk1"), sheer(plane("section", 2, &[[1220.0, 0.0], [1280.0, 0.0], [1280.0, 120.0], [1100.0, 720.0], [1004.0, 720.0]], "@lt1"), 0.18)], Vec::new()),
                plan.statement(voice, vec![plane("statement", 1, &[[1280.0, 112.0], [1280.0, 240.0], [1100.0, 720.0], [1052.0, 720.0]], "@accent1"), plane("statement", 2, &[[1280.0, 240.0], [1280.0, 720.0], [1100.0, 720.0]], "@dk1")], rule("statement", 256.0, 96.0, 8.0, "@accent1")),
                plan.closing(voice, "@accent1", vec![plane("closing", 1, &[[1180.0, 0.0], [1280.0, 0.0], [1280.0, 336.0], [1079.2, 336.0]], "@dk1"), sheer(plane("closing", 2, &[[1084.0, 0.0], [1180.0, 0.0], [1079.2, 336.0], [983.2, 336.0]], "@lt1"), 0.18)]),
            ]
        }
        // A thin double frame and a small ornament, with everything centered.
        "luxury" => {
            let gold = "@accent1";
            let frame = |stage: &str, height: f64| {
                let mut art = strips(&format!("preset-{stage}-outer"), [28.0, 28.0, 1224.0, height], 2.0, gold);
                art.extend(strips(&format!("preset-{stage}-inner"), [38.0, 38.0, 1204.0, height - 20.0], 1.0, gold));
                art
            };
            plan.align = TextAlign::Center;
            plan.x = 160.0;
            plan.widths = [960.0; 3];
            plan.cover = Cover { background: "@lt2", base: 368.0, gap: 72.0, meta: 608.0, ..plan.cover };
            plan.section = Section { background: "@dk1", muted: "@lt2", numeral: [176.0, 136.0], base: 480.0, text: 548.0 };
            plan.statement = Statement { top: 312.0, gap: 64.0, ..plan.statement };
            plan.closing = Closing { label: [52.0, 48.0], message: [140.0, 152.0] };
            let mut framed = Stage { mark: ornament("preset-closing", [640.0, 120.0], 96.0, gold), ..plan.closing(voice, "@dk1", frame("closing", 288.0)) };
            // One line of a message stands in the middle of the frame, and two lines fill it.
            if let Some(Element::Text { format, .. }) = framed.texts.last_mut() { format.vertical = VerticalAlign::Middle; }
            [
                plan.cover(voice, frame("cover", 664.0), ornament("preset-cover", [640.0, 404.0], 120.0, gold)),
                plan.section(voice, frame("section", 664.0), ornament("preset-section", [640.0, 516.0], 120.0, gold)),
                Stage { hides_master: false, ..plan.statement(voice, Vec::new(), ornament("preset-statement", [640.0, 272.0], 120.0, gold)) },
                framed,
            ]
        }
        // A deep panel over the right third with rising translucent columns.
        _ => {
            let mut panel = vec![rect("preset-cover-panel", [864.0, 0.0, 416.0, 720.0], "@accent1")];
            panel.extend(columns("preset-cover", 864.0, 720.0, "@lt1", 0.02, &[(560.0, 0.2), (400.0, 0.26), (216.0, 0.32), (32.0, 0.4)]));
            [
                plan.cover(voice, panel, rule("cover", 412.0, 96.0, 6.0, "@accent1")),
                plan.section(voice, columns("preset-section", 968.0, 720.0, "@lt1", 0.02, &[(512.0, 0.12), (336.0, 0.16), (144.0, 0.22)]), rule("section", 536.0, 96.0, 6.0, "@lt1")),
                plan.statement(voice, columns("preset-statement", 1072.0, 672.0, "@accent1", 0.0, &[(440.0, 0.12), (248.0, 0.18)]), rule("statement", 256.0, 96.0, 6.0, "@accent1")),
                plan.closing(voice, "@accent1", columns("preset-closing", 968.0, CLOSING_BAND, "@lt1", 0.02, &[(232.0, 0.14), (136.0, 0.2), (32.0, 0.26)])),
            ]
        }
    }
}

/// Width of the slide number on the statement slide of a preset, and its color, where the art asks for something else than the content slides
/// have: two presets lay one solid tile and one a solid plane under it.
pub(crate) fn statement_number(id: &str) -> Option<(f64, &'static str)> {
    match id { "public" => Some((56.0, "@lt1")), "pop" | "dynamic" => Some((64.0, "@lt1")), "stylish" => Some((64.0, "@lt2")), _ => None }
}

/// The stages of a deck without a preset. It has the motif of `trust` in its own theme colors, scaled to the canvas. With somebody else's
/// template (`drawn` is false) nothing is painted: the slide keeps its background, and the texts take the colors of ordinary text.
pub(crate) fn plain(voice: &Voice, canvas: (f64, f64), drawn: bool) -> [Stage; 4] {
    let (horizontal, vertical) = (canvas.0 / 1280.0, canvas.1 / 720.0);
    // A narrow page gives each line less room, so the type follows the smaller side of a 4:3 page.
    let size = vertical.min(canvas.0 / 960.0);
    let resize = |element: &mut Element| {
        let (x, y, width, height) = match element {
            // Below 16 px a text is hard to read on a page of any size.
            Element::Text { x, y, width, height, font_size, format, .. } => {
                *font_size = ((*font_size * size / 2.0).round() * 2.0).clamp(16.0, 120.0);
                if let Some(padding) = &mut format.padding { padding.bottom = (padding.bottom * vertical).round(); }
                (x, y, width, height)
            }
            Element::Rect { x, y, width, height, .. } => (x, y, width, height),
            _ => return,
        };
        let (right, bottom) = (((*x + *width) * horizontal).round(), ((*y + *height) * vertical).round());
        *x = (*x * horizontal).round(); *y = (*y * vertical).round();
        *width = (right - *x).max(1.0); *height = (bottom - *y).max(1.0);
    };
    stages("", voice).map(|mut stage| {
        for element in stage.band.iter_mut().chain(&mut stage.art).chain(&mut stage.mark).chain(&mut stage.texts) { resize(element); }
        if !drawn {
            stage.background = None; stage.band = None; stage.art.clear(); stage.mark.clear();
            for element in &mut stage.texts {
                if let Element::Text { color, format, .. } = element {
                    let index = format.placeholder.as_ref().map_or(TITLE, |placeholder| placeholder.index);
                    let label = format.font_family.as_deref() == Some("@minor");
                    *color = if index == NUMERAL { "@accent1" } else if label { "@dk2" } else { "@dk1" }.into();
                }
            }
        }
        stage
    })
}
