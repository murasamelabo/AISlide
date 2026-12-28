//! The slides that open, divide and close a deck ("stages"): cover, section, statement and closing. Template version 2 of the design presets has
//! layouts for each, one without a picture and one for every place that a picture can have; a deck without a preset gets the same drawn on its
//! slides.
//!
//! One function draws them all (`stage`). A design brings no drawing of its own but a few values (`Manner`): the ground of each slide, the frame
//! of a picture and its corners, the size of a title that has the page for itself. Without a picture such a slide is large type on that ground.
use crate::{
    composition::PicturePlace,
    design::{contrast, SlideLayout, Theme},
    fields::{NUMBER_SIGN, PRESET_FOOTER, PRESET_NUMBER},
    model::{Element, Placeholder, PlaceholderKind, TextAlign, TextFormat, TextPadding, VerticalAlign},
    vector::{PathCommand, VectorPath},
    visual::VisualStyle,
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
pub(crate) const PICTURE: u32 = 15;

/// Line pitch of display text as a factor of its size.
pub(crate) const DISPLAY_LINE: f64 = 1.2;
/// The space between a picture and the words below it.
pub(crate) const PICTURE_GAP: f64 = 40.0;
/// Width of the number of a slide that stands in front of its footer, and the space between the two.
pub(crate) const NUMBER_FIRST: [f64; 2] = [40.0, 8.0];
/// Width of the words that stand on a picture.
const COLUMN: f64 = 800.0;
/// The width of the texts of a cover on a picture that fills the page.
const FULL_COVER: f64 = 640.0;
/// Lines for which the title of a layout has room where a number or a picture stands above it, as the title of a content slide has. Somebody who types
/// into the layout moves nothing out of the way. Composing knows the words, and puts what is above them close to their first line.
const TYPED_LINES: f64 = 2.0;
const PAGE: Frame = [0.0, 0.0, 1280.0, 720.0];

type Frame = [f64; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind { Cover, Section, Statement, Closing }

impl Kind {
    pub(crate) const ALL: [Self; 4] = [Self::Cover, Self::Section, Self::Statement, Self::Closing];

    fn name(self) -> &'static str { match self { Kind::Cover => "cover", Kind::Section => "section", Kind::Statement => "statement", Kind::Closing => "closing" } }

    /// Every way in which the slide can have a picture, after the one without.
    pub(crate) fn places(self) -> &'static [Option<PicturePlace>] {
        static ALL: [Option<PicturePlace>; 4] = [None, Some(PicturePlace::Half), Some(PicturePlace::Full), Some(PicturePlace::Band)];
        if self == Kind::Closing { &ALL[..3] } else { &ALL }
    }

    /// Where a picture stands that says nothing about it. A closing slide has its message, a picture and cards, which are too many things side by side.
    pub(crate) fn usual_place(self) -> PicturePlace { if self == Kind::Closing { PicturePlace::Full } else { PicturePlace::Half } }

    /// The place that a picture gets on this slide: a closing slide has no room for one above its words, so it stands behind them there.
    pub(crate) fn place(self, place: Option<PicturePlace>) -> Option<PicturePlace> { if self == Kind::Closing && place == Some(PicturePlace::Band) { Some(PicturePlace::Full) } else { place } }

    pub(crate) fn layout_id(self, place: Option<PicturePlace>) -> String {
        let suffix = match self.place(place) { None => "", Some(PicturePlace::Half) => "-half", Some(PicturePlace::Full) => "-full", Some(PicturePlace::Band) => "-band" };
        format!("preset-{}{suffix}", self.name())
    }

    /// What `layout_id` has made this ID from.
    pub(crate) fn of(layout_id: &str) -> Option<(Self, Option<PicturePlace>)> {
        Self::ALL.into_iter().find_map(|kind| kind.places().iter().find(|place| kind.layout_id(**place) == layout_id).map(|place| (kind, *place)))
    }
}

/// One stage: what is painted, from back to front, and the text templates with their placeholders.
#[derive(Clone, Debug)]
pub(crate) struct Stage {
    /// `None` for the page of the content slides.
    pub background: Option<String>,
    /// Whether the slide leaves out the shapes of the master, which belong to content slides.
    pub hides_master: bool,
    /// Solid area that carries the headline of a closing slide.
    pub band: Option<Element>,
    pub picture: Option<Frame>,
    pub texts: Vec<Element>,
    /// Left edge and width of the words, and the color of the small ones.
    pub column: [f64; 2],
    pub muted: &'static str,
}

/// The ink of words on the accent color: white, or the dark of the theme where its accent is too light for white. All words of a slide have the
/// same one, so it has the contrast that the small ones among them need.
pub(crate) fn ink(theme: &Theme) -> &'static str {
    let ratio = |ink: &str| contrast(ink, "@accent1", Some(theme)).unwrap_or(1.0);
    if ratio("@lt1") < 4.5 && ratio("@dk1") > ratio("@lt1") { "@dk1" } else { "@lt1" }
}

/// Whether the accent color is too pale for large words on this ground.
pub(crate) fn pale(theme: &Theme, ground: &str) -> bool { contrast("@accent1", ground, Some(theme)).unwrap_or(1.0) < 3.0 }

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
    matches!((Kind::of(layout_id).map(|(kind, _)| kind), index), (Some(Kind::Cover), META) | (Some(Kind::Section), MAIN | NUMERAL) | (Some(Kind::Statement), ATTRIBUTION))
}

/// Margin and type sizes that the four stages of one design share.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Voice { pub margin: f64, pub display: f64, pub lead: f64, pub label: f64, pub caption: f64 }

/// Height of a frame that holds this many lines of display text, on the 8 px grid, and a line as high as a text engine makes it for words that are
/// typed there.
fn high(size: f64, lines: f64) -> f64 { ((size * DISPLAY_LINE * lines + 8.0).max(size * 1.5) / 8.0).ceil() * 8.0 }

/// What tells these slides of one design from those of the others, beside its colors and its typefaces.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Manner {
    /// The grounds of the cover, the section and the statement slide. A section slide with a picture has that of the cover.
    grounds: [&'static str; 3],
    /// Whether a title beside or below a picture has the accent color too. Alone on the page it always has.
    accented: bool,
    /// A picture beside the words of a cover or a statement, and beside those of a section slide.
    half: Frame, section: Frame,
    /// Size of a title that has the page for itself.
    large: f64,
    /// Radius of the corners of a picture that reaches no edge of the page.
    pub radius: f64,
    /// The color whose dark shade lies under words on a picture.
    pub veil: &'static str,
}

pub(crate) fn manner(id: &str) -> Manner {
    let usual = Manner { grounds: ["@lt1", "@accent1", "@lt2"], accented: false, half: [640.0, 0.0, 640.0, 720.0], section: [0.0, 0.0, 460.0, 720.0], large: 96.0, radius: 0.0, veil: "@accent1" };
    match id {
        "public" => Manner { half: [704.0, 64.0, 512.0, 592.0], section: [64.0, 64.0, 408.0, 592.0], radius: 16.0, ..usual },
        "pop" => Manner { grounds: ["@lt2", "@accent1", "@lt2"], accented: true, half: [640.0, 56.0, 584.0, 608.0], section: [56.0, 56.0, 440.0, 608.0], radius: 40.0, ..usual },
        "stylish" => Manner { grounds: ["@dk1", "@accent1", "@dk1"], veil: "@dk1", ..usual },
        "minimal" => Manner { grounds: ["@lt1", "@accent1", "@lt1"], half: [760.0, 104.0, 424.0, 512.0], section: [96.0, 104.0, 344.0, 512.0], large: 80.0, veil: "@dk1", ..usual },
        "luxury" => Manner { grounds: ["@lt2", "@dk1", "@lt2"], half: [712.0, 72.0, 464.0, 576.0], section: [104.0, 72.0, 376.0, 576.0], large: 80.0, veil: "@dk1", ..usual },
        "dynamic" => Manner { grounds: ["@accent1", "@accent1", "@lt2"], half: [700.0, 0.0, 580.0, 720.0], section: [0.0, 0.0, 440.0, 720.0], ..usual },
        _ => usual,
    }
}

// Shapes, in page pixels.

fn short(value: f64) -> f64 { (value * 10_000.0).round() / 10_000.0 }

fn rect(id: impl Into<String>, frame: Frame, fill: &str) -> Element {
    Element::Rect { id: id.into(), x: frame[0], y: frame[1], width: frame[2], height: frame[3], fill: fill.into(), visual: None }
}

/// A rectangle with another name.
pub(crate) fn named(mut element: Element, name: String) -> Element { if let Element::Rect { id, .. } = &mut element { *id = name; } element }

fn styled(mut element: Element, change: impl FnOnce(&mut VisualStyle)) -> Element {
    if let Some(visual) = element.visual_mut() { change(visual.get_or_insert_with(Default::default)); }
    element
}

/// The box around the points, in whole pixels, and the points as fractions of it. A file rounds place and size of a box one by one: with half
/// pixels, a box at the page edge would end just outside the page there, and everyone who opens the file would be told so.
fn boxed(points: &[[f64; 2]]) -> (Frame, impl Fn(&[f64; 2]) -> [f64; 2]) {
    let edge = |axis: usize, pick: fn(f64, f64) -> f64, start: f64| short(points.iter().map(|point| point[axis]).fold(start, pick));
    let (left, top) = (edge(0, f64::min, f64::INFINITY).floor(), edge(1, f64::min, f64::INFINITY).floor());
    let (width, height) = (edge(0, f64::max, 0.0).ceil() - left, edge(1, f64::max, 0.0).ceil() - top);
    ([left, top, width, height], move |[x, y]| [short(((x - left) / width).clamp(0.0, 1.0)), short(((y - top) / height).clamp(0.0, 1.0))])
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
/// Footer dialog works on them. A slide carries one only when it is composed with it or the deck has it switched on: see `fields::left_out`. A number
/// in front of its footer begins at the left edge of its frame, and any other one ends at the right edge.
pub(crate) fn furniture(owner: &str, footer: Frame, footer_color: &str, number: Frame, number_color: &str, size: f64) -> Vec<Element> {
    let look = |color, align| Look { size, color, bold: false, major: false, align, vertical: VerticalAlign::Middle };
    let mut numbered = words(PRESET_NUMBER, number, NUMBER_SIGN, PlaceholderKind::SlideNumber, NUMBER, look(number_color, if number[0] < footer[0] { TextAlign::Left } else { TextAlign::Right }));
    if let Element::Text { text, format, .. } = &mut numbered { format.paragraphs = vec![crate::fields::slide_number(owner, PRESET_NUMBER, text)]; }
    vec![words(PRESET_FOOTER, footer, "", PlaceholderKind::Footer, FOOTER, look(footer_color, TextAlign::Left)), numbered]
}

/// The place of a picture in a layout. It shows nothing by itself: PowerPoint offers it on a slide that gets the layout, and there one click puts a
/// picture into it.
pub(crate) const PRESET_PICTURE: &str = "preset-picture";

pub(crate) fn picture_place(frame: Frame, color: &str) -> Element {
    words(PRESET_PICTURE, frame, "", PlaceholderKind::Picture, PICTURE, Look { size: 18.0, color, bold: false, major: false, align: TextAlign::Left, vertical: VerticalAlign::Middle })
}

pub(crate) fn is_picture_place(element: &Element) -> bool { matches!(element, Element::Text { format, .. } if format.placeholder.as_ref().is_some_and(|placeholder| placeholder.kind == PlaceholderKind::Picture)) }

/// Where a layout has its picture.
pub(crate) fn picture_frame(elements: &[Element]) -> Option<Frame> { elements.iter().find(|element| is_picture_place(element)).map(|element| { let (_, x, y, width, height) = element.bounds(); [x, y, width, height] }) }

/// The words on a ground, and the small ones among them.
fn inks(ground: &str) -> [&'static str; 2] { match ground { "@dk1" => ["@lt1", "@lt2"], "@accent1" => ["@lt1", "@lt1"], _ => ["@dk1", "@dk2"] } }

/// Height of the band of a closing slide.
pub(crate) const CLOSING_BAND: f64 = 336.0;

/// Top of the cards below the band of a closing slide.
pub(crate) const CLOSING_CARDS: f64 = 376.0;

/// A stage on the 1280 x 720 page, with a picture at `place` or without one. All of them stand at the left edge of their column. The title of a
/// cover or a section slide stands on a line and grows upwards from there, and what is above it leaves room for that.
pub(crate) fn stage(manner: &Manner, voice: &Voice, kind: Kind, place: Option<PicturePlace>) -> Stage {
    use PicturePlace::{Band, Full, Half};
    let (place, margin) = (kind.place(place), voice.margin);
    let whole = 1280.0 - margin * 2.0;
    let [cover, section, statement] = manner.grounds;
    let ground = match (kind, place) {
        (_, Some(Full)) => "@dk1",
        (Kind::Closing, _) => if [cover, section].contains(&"@dk1") { "@dk1" } else { "@accent1" },
        (Kind::Section, None) => section,
        (Kind::Statement, _) => statement,
        _ => cover,
    };
    let [ink, muted] = inks(ground);
    // On a picture nothing is quieter than the rest.
    let muted = if place == Some(Full) { ink } else { muted };
    let accent = if ground.starts_with("@lt") { "@accent1" } else { ink };
    // The picture of a closing slide stands in its band.
    let beside = match kind { Kind::Section => manner.section, Kind::Closing if manner.half[1] > 0.0 => [832.0, 40.0, 448.0 - margin, 256.0], Kind::Closing => [800.0, 0.0, 480.0, CLOSING_BAND], _ => manner.half };
    let [x, width] = match (kind, place) {
        (Kind::Section, Some(Half)) => { let left = beside[0] + beside[2] + 72.0; [left, 1280.0 - margin - left] }
        (Kind::Closing, Some(Half)) => [margin, beside[0] - margin - 40.0],
        (_, Some(Half)) => [margin, beside[0] - margin - 48.0],
        // A long title takes a second line here, so that the veil below it leaves more of the picture.
        (Kind::Cover, Some(Full)) => [margin, FULL_COVER],
        (_, Some(Full)) => [margin, COLUMN],
        (_, None | Some(Band)) => [margin, whole],
    };
    let headline = |size: f64, color: &'static str, vertical: VerticalAlign| Look { size, color, bold: true, major: true, align: TextAlign::Left, vertical };
    let plain = |size: f64, vertical: VerticalAlign| Look { size, color: muted, bold: false, major: false, align: TextAlign::Left, vertical };
    let label = |top: f64, tall: f64, color: &'static str| words("title", [x, top, width, tall], "Topic", PlaceholderKind::Title, TITLE, Look { bold: true, color, ..plain(voice.label, VerticalAlign::Bottom) });
    let title = |sample: &str, base: f64, size: f64, lines: f64, color: &'static str| words("title", [x, base - high(size, lines), width, high(size, lines)], sample, PlaceholderKind::Title, TITLE, headline(size, color, VerticalAlign::Bottom));
    // Above the first of the words, as far down as they leave it.
    let above = |limit: f64| [margin, 48.0, whole, (limit - PICTURE_GAP).floor() - 48.0];
    let pictured = if manner.accented { accent } else { ink };
    let (mut picture, mut band) = (match place { Some(Half) => Some(beside), Some(Full) => Some(PAGE), _ => None }, None);
    let texts = match kind {
        Kind::Cover => {
            let (size, base, lines, color) = match place { None => (manner.large, 528.0, 3.0, accent), Some(Half) => (voice.display, 392.0, 3.0, pictured), Some(Full) => (voice.display, 424.0, 3.0, ink), Some(Band) => (voice.display, 524.0, TYPED_LINES, pictured) };
            if place == Some(Band) { picture = Some(above(base - size * DISPLAY_LINE * lines)); }
            // Alone on the page the title stands low, and the words that go with it have the top.
            let subtitle = if place.is_none() { words("subtitle", [x, 64.0, COLUMN, 104.0], "Subtitle", PlaceholderKind::Subtitle, MAIN, plain(voice.label, VerticalAlign::Top)) }
                else { words("subtitle", [x, base + 16.0, width, 604.0 - base], "Subtitle", PlaceholderKind::Subtitle, MAIN, plain(voice.lead, VerticalAlign::Top)) };
            vec![
                title("Presentation title", base, size, lines, color), subtitle,
                words("meta", [x, 636.0, width, 28.0], "Date, organization or presenter", PlaceholderKind::Body, META, plain(voice.caption, VerticalAlign::Middle)),
            ]
        }
        Kind::Section => {
            let (size, base, numeral, color) = match place { None => (manner.large - 8.0, 544.0, 64.0, ink), Some(Band) => (voice.display, 524.0, 40.0, pictured), Some(Half) => (voice.display, 432.0, 120.0, pictured), Some(Full) => (voice.display, 432.0, 120.0, ink) };
            let (top, below) = (base - high(size, TYPED_LINES) - numeral, base + if place.is_none() { 24.0 } else { 16.0 });
            if place == Some(Band) { picture = Some(above(top)); }
            vec![
                words("number", [x, top, width.min(640.0), numeral], "01", PlaceholderKind::Body, NUMERAL, headline((numeral / 1.5).floor(), accent, VerticalAlign::Top)),
                title("Section title", base, size, TYPED_LINES, color),
                words("subtitle", [x, below, width, 648.0 - below], "What this section covers", PlaceholderKind::Body, MAIN, plain(voice.lead, VerticalAlign::Top)),
            ]
        }
        Kind::Statement => {
            let (size, top, lines) = match place { None => (manner.large - 16.0, 256.0, 3.0), Some(Band) => (voice.display, 400.0, 2.0), _ => (voice.display, 256.0, 3.0) };
            if place == Some(Band) { picture = Some([margin, 48.0, whole, 264.0]); }
            let tall = high(size, lines);
            vec![
                if place == Some(Band) { label(328.0, 56.0, muted) } else { label(152.0, 88.0, muted) },
                words("statement", [x, top, width, tall], "One sentence to remember", PlaceholderKind::Body, MAIN, headline(size, ink, VerticalAlign::Top)),
                words("attribution", [x, top + tall + 16.0, width, 32.0], "Source", PlaceholderKind::Body, ATTRIBUTION, plain(voice.caption, VerticalAlign::Top)),
            ]
        }
        // The master stays in view: the band covers what it has at the top, and its rule at the foot goes with the cards.
        Kind::Closing => {
            band = Some(rect("preset-closing-band", [0.0, 0.0, 1280.0, CLOSING_BAND], ground));
            if place == Some(Full) { picture = Some([0.0, 0.0, 1280.0, CLOSING_BAND]); }
            vec![label(48.0, 72.0, ink), words("message", [x, 136.0, width, 168.0], "Closing message", PlaceholderKind::Body, MAIN, headline(voice.display, ink, VerticalAlign::Top))]
        }
    };
    Stage { background: (kind != Kind::Closing).then(|| ground.into()), hides_master: kind != Kind::Closing, band, picture, texts, column: [x, width], muted }
}

/// A stage that is drawn on its slide, because the deck has no layout for it, scaled to the canvas. With somebody else's template (`painted` is
/// false) the slide keeps its background, and the texts take the colors of ordinary text, unless they stand on a picture.
pub(crate) fn plain(manner: &Manner, voice: &Voice, canvas: (f64, f64), kind: Kind, place: Option<PicturePlace>, painted: bool) -> Stage {
    let (horizontal, vertical) = (canvas.0 / 1280.0, canvas.1 / 720.0);
    // A narrow page gives each line less room, so the type follows the smaller side of a 4:3 page.
    let size = vertical.min(canvas.0 / 960.0);
    let scaled = |[x, y, width, height]: Frame| {
        let (left, top) = ((x * horizontal).round(), (y * vertical).round());
        [left, top, (((x + width) * horizontal).round() - left).max(1.0), (((y + height) * vertical).round() - top).max(1.0)]
    };
    let resize = |element: &mut Element| {
        if let Element::Text { font_size, format, .. } = element {
            // Below 16 px a text is hard to read on a page of any size.
            *font_size = ((*font_size * size / 2.0).round() * 2.0).clamp(16.0, 120.0);
            if let Some(padding) = &mut format.padding { padding.bottom = (padding.bottom * vertical).round(); }
        }
        if let Element::Text { x, y, width, height, .. } | Element::Rect { x, y, width, height, .. } = element { [*x, *y, *width, *height] = scaled([*x, *y, *width, *height]); }
    };
    let mut stage = stage(manner, voice, kind, place);
    for element in stage.band.iter_mut().chain(&mut stage.texts) { resize(element); }
    stage.picture = stage.picture.map(scaled);
    stage.column = [(stage.column[0] * horizontal).round(), (stage.column[1] * horizontal).round()];
    if !painted {
        (stage.background, stage.band) = (None, None);
        if kind.place(place) != Some(PicturePlace::Full) {
            stage.muted = "@dk2";
            for element in &mut stage.texts {
                if let Element::Text { color, format, .. } = element {
                    let index = format.placeholder.as_ref().map_or(TITLE, |placeholder| placeholder.index);
                    let label = format.font_family.as_deref() == Some("@minor");
                    *color = if index == NUMERAL { "@accent1" } else if label { "@dk2" } else { "@dk1" }.into();
                }
            }
        }
    }
    stage
}
