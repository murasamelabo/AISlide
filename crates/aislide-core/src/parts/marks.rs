use super::briefing::{label, label_on, mix, shape, text, Fill};
use super::business::{path_polygon, KPI_BAD_ACCENT};
use super::fit::{round, Fit};
use super::{Drawing, PartSpec};
use crate::{design::Theme, model::{ConnectorRouting, Element, TextAlign, VerticalAlign}, vector::PathCommand, Error, Result};
use serde_json::Value;

/// The look that several native presets share, in one place: the marks of an answer or a status, numbered markers, rules, the axis of a
/// timeline, legends and the closing band. A mark differs from the others in its shape and not only in its color.

/// The color of what is late or blocked. It is fixed, as in the KPI cards: a theme's second accent may be a tint of the first one.
pub(super) const ALERT: &str = KPI_BAD_ACCENT;
/// The corner of a panel or a box in px, and the shape adjustment for the corners of a small box such as a bar or a status.
const RADIUS: f64 = 8.0;
pub(super) const CHIP: i32 = 22000;
/// The least size of a text that a preset adds beside its main text.
pub(super) const SMALLEST: f64 = 14.0;

/// The shape adjustment that gives a box of `width` x `height` a corner of `RADIUS`, so that large and small boxes have the same one.
pub(super) fn corner(width: f64, height: f64) -> i32 { (RADIUS / width.min(height) * 100_000.0).round() as i32 }

pub(super) fn hairline(theme: &Theme) -> String { mix("@dk2", theme, 0.84) }
pub(super) fn quiet(theme: &Theme) -> String { mix("@dk2", theme, 0.94) }
/// The frame around a box in the color of the page.
pub(crate) fn border(theme: &Theme) -> String { mix("@dk2", theme, 0.72) }
pub(super) fn pale(theme: &Theme) -> String { mix("@accent1", theme, 0.90) }
pub(super) fn rail(theme: &Theme) -> String { mix("@dk2", theme, 0.45) }

/// The language of the words that a drawing adds by itself (a legend, the four headings of a SWOT). Nothing tells a preset the language of
/// its deck, and a part that is drawn again later must come out the same, so the part's own text decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Language { English, Japanese }

/// Keys whose strings name something for the program and are not read by the audience, and the marks of a check matrix.
const NOT_TEXT: [&str; 13] = ["kind", "preset", "id", "parent", "status", "scale", "spacing", "style", "position", "base64", "mime_type", "language", "code"];
const MARKS: [&str; 4] = ["yes", "no", "partial", "na"];

impl Language {
    pub(super) fn of(spec: &PartSpec) -> Self {
        let japanese = |value: &str| value.chars().any(|character| matches!(character, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ff66}'..='\u{ff9d}'));
        if japanese(&spec.title) || japanese(&spec.subtitle) { return Self::Japanese; }
        // Without a Japanese title the greater part of the texts decides: one Japanese name does not make an English figure Japanese.
        fn count(value: &Value, japanese: &dyn Fn(&str) -> bool, found: &mut [usize; 2]) {
            match value {
                Value::String(text) if !MARKS.contains(&text.as_str()) => if japanese(text) { found[0] += 1; } else if text.chars().any(|character| character.is_alphabetic()) { found[1] += 1; },
                Value::Array(values) => for value in values { count(value, japanese, found); },
                Value::Object(values) => for (key, value) in values { if !NOT_TEXT.contains(&key.as_str()) { count(value, japanese, found); } },
                _ => {}
            }
        }
        let mut found = [0, 0];
        count(&serde_json::to_value(&spec.data).unwrap_or_default(), &japanese, &mut found);
        if found[0] > found[1] { Self::Japanese } else { Self::English }
    }

    /// The author's own word where there is one, otherwise the word of this language.
    pub(super) fn word<'a>(self, own: &'a str, english: &'a str, japanese: &'a str) -> &'a str {
        if !own.trim().is_empty() { own } else if self == Self::Japanese { japanese } else { english }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark { Tick, Cross, Half, Dash, Plus, Alert }

/// The outline of a line through `points` that is `width` wide, with mitred corners and square ends.
fn stroke(points: &[[f64; 2]], width: f64) -> Vec<[f64; 2]> {
    let unit = |from: [f64; 2], to: [f64; 2]| { let (x, y) = (to[0] - from[0], to[1] - from[1]); let length = x.hypot(y); [x / length, y / length] };
    let offset = |index: usize| {
        let before = (index > 0).then(|| unit(points[index - 1], points[index]));
        let after = (index + 1 < points.len()).then(|| unit(points[index], points[index + 1]));
        let (one, other) = (before.or(after).unwrap_or([1.0, 0.0]), after.or(before).unwrap_or([1.0, 0.0]));
        // The sum of the two normals points along the mitre; this length keeps both edges `width` apart.
        let normal = [-(one[1] + other[1]), one[0] + other[0]];
        let share = width / (normal[0].powi(2) + normal[1].powi(2));
        [normal[0] * share, normal[1] * share]
    };
    let edge = |index: usize, side: f64| { let [x, y] = offset(index); [points[index][0] + side * x, points[index][1] + side * y] };
    (0..points.len()).map(|index| edge(index, 1.0)).chain((0..points.len()).rev().map(|index| edge(index, -1.0))).collect()
}

/// `mark` without a ground, in a square of `size` around `center`.
pub(super) fn glyph(drawing: &mut Drawing, mark: Mark, center: [f64; 2], size: f64, color: &str) {
    let at = |x: f64, y: f64| [center[0] + (x - 0.5) * size, center[1] + (y - 0.5) * size];
    let bar = |drawing: &mut Drawing, bounds: [f64; 4]| { let [x, y] = at(bounds[0], bounds[1]); shape(drawing, Fill { preset: "rect", fill: color, stroke: color, stroke_width: 0.0, radius: None }, [x, y, bounds[2] * size, bounds[3] * size], None); };
    match mark {
        Mark::Tick => { let outline = stroke(&[at(0.12, 0.53), at(0.39, 0.79), at(0.88, 0.22)], 0.16 * size); drawing.polygon(outline, color, color); }
        Mark::Cross => for (from, to) in [([0.2, 0.2], [0.8, 0.8]), ([0.2, 0.8], [0.8, 0.2])] {
            let outline = stroke(&[at(from[0], from[1]), at(to[0], to[1])], 0.14 * size);
            drawing.polygon(outline, color, color);
        },
        Mark::Half => {
            const K: f64 = 0.552_284_75 / 2.0;
            let commands = vec![PathCommand::Move { point: [0.5, 0.0] }, PathCommand::Cubic { control1: [0.5 + K, 0.0], control2: [1.0, 0.5 - K], point: [1.0, 0.5] },
                PathCommand::Cubic { control1: [1.0, 0.5 + K], control2: [0.5 + K, 1.0], point: [0.5, 1.0] }, PathCommand::Close];
            let [x, y] = at(0.0, 0.0);
            path_polygon(drawing, [x, y, size, size], commands, color, None);
        }
        Mark::Dash => bar(drawing, [0.16, 0.43, 0.68, 0.14]),
        Mark::Plus => { bar(drawing, [0.12, 0.42, 0.76, 0.16]); bar(drawing, [0.42, 0.12, 0.16, 0.76]); }
        Mark::Alert => { bar(drawing, [0.41, 0.08, 0.18, 0.54]); bar(drawing, [0.41, 0.74, 0.18, 0.18]); }
    }
}

/// A disc of `diameter` around `center`.
pub(super) fn disc(drawing: &mut Drawing, center: [f64; 2], diameter: f64, fill: &str, stroke: &str, stroke_width: f64) {
    shape(drawing, Fill { preset: "ellipse", fill, stroke, stroke_width, radius: None }, [center[0] - diameter / 2.0, center[1] - diameter / 2.0, diameter, diameter], None);
}

/// The answer of a cell: a filled disc with a tick, a ring that is half filled, a cross, or a dash. Only the first two have a disc, so that a
/// reader who scans a column counts what is there. The half stays inside its ring where a frame is fitted unequally: discs keep their
/// shape there (`aspect::is_marker`), outlines do not.
pub(super) fn answer(drawing: &mut Drawing, mark: Mark, center: [f64; 2], diameter: f64, color: &str, muted: &str) {
    match mark {
        Mark::Tick => { disc(drawing, center, diameter, color, color, 0.75); glyph(drawing, mark, center, diameter * 0.58, "@lt1"); }
        Mark::Half => { disc(drawing, center, diameter - 2.0, "@lt1", color, 2.0); glyph(drawing, mark, center, diameter * 0.62, color); }
        Mark::Cross => glyph(drawing, mark, center, diameter * 0.72, muted),
        _ => glyph(drawing, mark, center, diameter * 0.62, muted),
    }
}

/// The diameter of a marker that holds a number of one or two digits at `size` as it ends up.
pub(super) fn marker_diameter(fit: &Fit, size: f64) -> f64 { fit.marker(fit.size(size) * 1.7) }

/// A round marker with a number, as the list beside a plot repeats it.
pub(super) fn number(drawing: &mut Drawing, center: [f64; 2], diameter: f64, value: usize, size: f64, fill: &str) {
    let digits = label_on(drawing, fill, &value.to_string(), size, "@lt1", true);
    shape(drawing, Fill { preset: "ellipse", fill, stroke: "@lt1", stroke_width: 1.5, radius: None }, [center[0] - diameter / 2.0, center[1] - diameter / 2.0, diameter, diameter], Some((digits, TextAlign::Center, [0.0; 4])));
}

/// What the rule below the last row of a table takes of the height.
pub(super) const CLOSE: f64 = 1.0;

/// A horizontal rule: `heavy` under the head of a table, otherwise a hairline between its rows.
pub(super) fn rule(drawing: &mut Drawing, left: f64, y: f64, width: f64, heavy: bool, theme: &Theme) {
    let (color, weight) = if heavy { ("@dk2".to_string(), 1.5) } else { (hairline(theme), 0.75) };
    shape(drawing, Fill { preset: "rect", fill: &color, stroke: &color, stroke_width: 0.0, radius: None }, [left, y - weight / 2.0, width, weight], None);
}

/// A straight line that no box is glued to. `drawing.line` sets its own weight and has no dashes.
pub(super) fn line(drawing: &mut Drawing, from: [f64; 2], to: [f64; 2], color: &str, weight: f64, dashed: bool, arrow: bool) {
    let id = drawing.id();
    let (x, y) = (from[0].min(to[0]), from[1].min(to[1]));
    let (width, height) = ((from[0] - to[0]).abs(), (from[1] - to[1]).abs());
    let end = |point: [f64; 2]| [if width > 0.0 { (point[0] - x) / width } else { 0.0 }, if height > 0.0 { (point[1] - y) / height } else { 0.0 }];
    drawing.elements.push(Element::Connector { visual: None, id, x, y, width: width.max(0.01), height: height.max(0.01), color: color.into(), stroke_width: weight, arrow, flip_v: false, start: None, end: None,
        routing: Some(ConnectorRouting { points: vec![end(from), end(to)], custom: false, start_arrow: false, dashed }) });
}

/// One line of samples with their words, below a figure.
pub(super) struct Legend { size: f64, height: f64, entries: Vec<Entry>, pub(super) width: f64 }
struct Entry { word: String, sample: f64, start: f64, room: f64 }

impl Legend {
    const GAP: f64 = 28.0;
    const LEAD: f64 = 8.0;

    /// The places of `entries`, each a word and the width of its sample; a sample is up to `tall` px high. All of them stand on one line of `most` px.
    pub(super) fn plan(fit: &Fit, entries: &[(&str, f64)], tall: f64, size: f64, most: f64) -> Result<Self> {
        let mut cursor = 0.0;
        let mut height = tall + 1.0;
        let mut planned = Vec::new();
        for (word, sample) in entries {
            let room = fit.width(word, size, false)?;
            height = height.max(fit.height(&label(word, size, "@dk2", false), room)?);
            planned.push(Entry { word: (*word).into(), sample: *sample, start: cursor, room });
            cursor += sample + Self::LEAD + room + Self::GAP;
        }
        let width = (cursor - Self::GAP).max(0.0);
        // Fewer entries in the figure do not make its legend shorter.
        if width > most { return Err(Error::Invalid("the words of the legend do not fit the part frame at fixed font sizes; enlarge the frame, shorten those words or leave the legend out with legend:false".into())); }
        Ok(Self { size, height, entries: planned, width })
    }

    pub(super) fn height(&self) -> f64 { self.height }

    /// Draws the words from `left`, `top` on; `sample` draws the sample of an entry around a center.
    pub(super) fn draw(&self, drawing: &mut Drawing, left: f64, top: f64, mut sample: impl FnMut(&mut Drawing, usize, [f64; 2])) {
        for (index, entry) in self.entries.iter().enumerate() {
            let x = left + entry.start;
            sample(drawing, index, [x + entry.sample / 2.0, top + self.height / 2.0]);
            text(drawing, [x + entry.sample + Self::LEAD, top, entry.room, self.height], label(&entry.word, self.size, "@dk2", false), TextAlign::Left, VerticalAlign::Middle);
        }
    }
}

/// The height of a closing band that holds `value` at `size`, and its padding on the canvas.
pub(super) fn band_height(fit: &Fit, value: &str, size: f64, width: f64) -> Result<(f64, [f64; 2])> {
    let padding = fit.padding(12.0);
    let inset = [padding[0].max(24.0), padding[1]];
    Ok((round(fit.height(&label(value, size, "@lt1", true), width - 2.0 * inset[0])? + 2.0 * inset[1]), inset))
}

/// The closing statement of a figure, as the message band of the other native presets: light text on the ink of the page.
pub(super) fn band(drawing: &mut Drawing, fit: &Fit, value: &str, pointer: &str, size: f64, bounds: [f64; 4], inset: [f64; 2]) -> Result<()> {
    drawing.name_next_at(pointer.trim_start_matches("/data/").into(), pointer.into());
    let words = label(value, size, "@lt1", true);
    let right = inset[0] + fit.slack(&words, bounds[2] - 2.0 * inset[0], false)?;
    shape(drawing, Fill::solid("rect", "@dk1"), bounds, Some((words, TextAlign::Left, [inset[0], inset[1], right, inset[1]])));
    Ok(())
}
