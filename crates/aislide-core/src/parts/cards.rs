//! The presets that are cards themselves: key figures, and entries with an icon. They look like the cards of the design (`PartLook`).
//!
//! A frame that held the cards of an earlier version holds these too: gaps and limits are the same, and the padding is no wider. A part that an
//! earlier version drew keeps the drawing in `business` and `briefing`.
use super::{boxes::{divide, gaps, ground, panel}, briefing::{icon, label, label_on, mix, shape, text, too_small, Drawn, Fill, IconCard, Rich, GAP, SMALL}, business::{darken, KpiCard, KpiStatus, KPI_BAD_ACCENT, KPI_HEIGHT}, fit::Fit, look::{PartLook, PartSurface}, marks::disc, signals::{good, neutral}, Drawing};
use crate::{design::Theme, graphs::GraphIcon, model::{Element, TextAlign, VerticalAlign}, rich_text::RichParagraph, visual::VisualStyle, Result};

/// The padding of a card, across and down, and that of a name on the accent color above and below its words.
const PADDING: f64 = 20.0;
const LOW_PADDING: f64 = 12.0;
const HEAD: f64 = 8.0;
/// The size of a name.
const NAME: f64 = 18.0;
/// The sizes of a figure, of its unit, its label and its change.
const VALUE: [f64; 2] = [44.0, 24.0];
const UNIT: f64 = 18.0;
const LABEL: f64 = 15.0;
const CHANGE: f64 = 16.0;
/// The diameter of the dot that says how a figure is doing, and its distance from the label.
const DOT: f64 = 14.0;
const BESIDE: f64 = 10.0;
/// A card with a figure is no higher than this multiple of what its words need: one that is half empty looks as if something were missing.
const GROWTH: f64 = 1.6;
/// How much of the accent color lies on the disc behind an icon, through which the area below it shines.
const TINT: f64 = 0.14;

/// Cards in a grid: how many there are in a row, the space between them, and their size.
struct Grid { columns: usize, gap: [f64; 2], width: f64, height: f64 }

impl Grid {
    /// `least` is the smallest card that the preset takes, with the space that earlier versions left between cards.
    fn new(count: usize, columns: usize, frame: [f64; 4], fit: &Fit, look: PartLook, least: [f64; 2], what: &str) -> Result<Self> {
        let rows = count.div_ceil(columns);
        let size = |gap: [f64; 2]| [(frame[2] - gap[0] * (columns - 1) as f64) / columns as f64, (frame[3] - gap[1] * (rows - 1) as f64) / rows as f64];
        if size([GAP; 2]).iter().zip(least).any(|(size, least)| *size < least) { return Err(too_small(what)); }
        // White space alone has to be wider than the space between areas.
        let gap = if look.surface == PartSurface::Open { gaps(fit, look, columns) } else { [GAP; 2] };
        let [width, height] = size(gap);
        Ok(Self { columns, gap, width, height })
    }

    /// The frame of a card in rows that are `height` px high.
    fn frame(&self, index: usize, [left, top]: [f64; 2], height: f64) -> [f64; 4] {
        [left + (index % self.columns) as f64 * (self.width + self.gap[0]), top + (index / self.columns) as f64 * (height + self.gap[1]), self.width, height]
    }

    fn bottom(&self, count: usize, top: f64, height: f64) -> f64 { let rows = count.div_ceil(self.columns) as f64; top + rows * height + (rows - 1.0) * self.gap[1] }

    /// The area of a card, or the thin line between it and its neighbor on the left.
    fn ground(&self, drawing: &mut Drawing, index: usize, frame: [f64; 4], fit: &Fit, look: PartLook) {
        panel(drawing, frame, look, false, fit.theme());
        if look.surface == PartSurface::Open && index % self.columns > 0 { divide(drawing, [frame[0] - self.gap[0] / 2.0, frame[1], 1.0, frame[3]]); }
    }
}

/// `paragraphs` at the top of `frame`, on lines that end where a reader would pause.
fn write(drawing: &mut Drawing, fit: &Fit, frame: [f64; 4], paragraphs: Vec<RichParagraph>, vertical: VerticalAlign, [place, pointer]: [String; 2]) -> Result<Option<String>> {
    if paragraphs.is_empty() { return Ok(None); }
    let slack = fit.slack(&paragraphs, frame[2], false)?;
    drawing.name_next_at(place, pointer);
    Ok(text(drawing, [frame[0], frame[1], frame[2] - slack, frame[3]], paragraphs, TextAlign::Left, vertical))
}

/// The ground of the name of a card that stands on the accent color.
fn head(drawing: &mut Drawing, fill: &str, [x, y, width, height]: [f64; 4]) {
    shape(drawing, Fill { preset: "rect", fill, stroke: fill, stroke_width: 0.0, radius: None }, [x, y, width, height], None);
}

fn highest(heights: impl Iterator<Item = Result<f64>>) -> Result<f64> {
    let mut highest = 0.0_f64;
    for height in heights { highest = highest.max(height?); }
    Ok(highest)
}

// ---- Key figures ----

/// The color that says how a figure is doing. A card that says nothing about that has none.
fn status<'a>(card: &'a KpiCard, theme: &Theme) -> Option<&'a str> {
    card.accent.as_deref().or_else(|| match card.status { KpiStatus::Good => Some(good(theme)), KpiStatus::Bad => Some(KPI_BAD_ACCENT), KpiStatus::Neutral => None })
}

/// A figure with its unit, its change and what it is compared with.
fn figures(drawing: &Drawing, card: &KpiCard, value: f64, ground: &str, fit: &Fit) -> Vec<RichParagraph> {
    let unit = if card.unit.is_empty() { String::new() } else { format!(" {}", card.unit) };
    let change = status(card, fit.theme()).map_or_else(|| neutral(fit.theme()).to_owned(), |accent| darken(accent, fit.theme(), 0.2));
    let mut content = Rich::default();
    content.runs_on(drawing, ground, &[(card.value.as_str(), value, "@dk1", true), (unit.as_str(), UNIT, "@dk2", false)], 200)
        .add_on(drawing, ground, &card.delta, CHANGE, &change, true, 100)
        .add_on(drawing, ground, &card.comparison, SMALL, "@dk2", false, 0);
    content.finish()
}

/// Key figures. The label stands above its figure, and a dot at its right says how the figure is doing; where cards have a name on the accent
/// color, the label is that name and its ground says it.
pub(super) fn kpi(drawing: &mut Drawing, cards: &[KpiCard], columns: usize, frame: [f64; 4], fit: &Fit, look: PartLook) -> Result<Drawn> {
    let grid = Grid::new(cards.len(), columns, frame, fit, look, [180.0, 128.0], "kpi cards")?;
    let (open, crowned) = (look.surface == PartSurface::Open, look.surface == PartSurface::Header);
    let [side, low] = if open { [0.0; 2] } else { [fit.padding(PADDING)[0], fit.padding(LOW_PADDING)[1]] };
    let (inner, dot, between) = (grid.width - 2.0 * side, fit.marker(DOT), fit.tall(4.0));
    let ground = ground(look);
    let room = |card: &KpiCard| if crowned || status(card, fit.theme()).is_none() { inner } else { inner - dot - fit.wide(BESIDE) };
    let name = |card: &KpiCard| label(&card.label, LABEL, "@dk2", true);
    // The label, and what surrounds the words of a card, for each row: figures in a row begin on one line.
    let labels: Vec<f64> = cards.chunks(columns).map(|row| highest(row.iter().map(|card| fit.height(&name(card), room(card))))).collect::<Result<_>>()?;
    let around = if crowned { 2.0 * (fit.padding(HEAD)[1] + low) } else { between + 2.0 * low };
    let most = grid.height.min(KPI_HEIGHT);
    let needs = |value: f64| -> Result<Vec<f64>> { cards.chunks(columns).map(|row| highest(row.iter().map(|card| fit.height(&figures(drawing, card, value, ground, fit), inner)))).collect() };
    let one_line = |value: f64| -> Result<bool> {
        for card in cards {
            let unit = if card.unit.is_empty() { 0.0 } else { fit.width(&format!(" {}", card.unit), UNIT, false)? };
            if fit.width(&card.value, value, true)? + unit > inner { return Ok(false); }
        }
        Ok(true)
    };
    let fits = |needs: &[f64]| needs.iter().zip(&labels).all(|(figures, label)| figures + label + around <= most);
    // The largest figures that stand on one line; where the frame has no room for that, the smallest.
    let (mut value, mut bodies) = (VALUE[1], needs(VALUE[1])?);
    let mut size = VALUE[0];
    while size > VALUE[1] {
        if one_line(size)? { let found = needs(size)?; if fits(&found) { (value, bodies) = (size, found); break; } }
        size -= 2.0;
    }
    let need = bodies.iter().zip(&labels).map(|(figures, label)| figures + label + around).fold(0.0, f64::max);
    let height = if open { need.min(most) } else { (need * GROWTH).max(128.0).min(most) };
    let ink = crate::preset_stages::ink(fit.theme());
    for (index, card) in cards.iter().enumerate() {
        let (tall, body) = (labels[index / columns], bodies[index / columns]);
        let [x, y, width, height] = grid.frame(index, [frame[0], frame[1]], height);
        grid.ground(drawing, index, [x, y, width, height], fit, look);
        let accent = status(card, fit.theme());
        let place = [format!("cards[{index}].label"), format!("/data/cards/{index}/label")];
        // The words stand in the middle of the card, and those of a row on the same lines.
        let top = if crowned {
            let (fill, crown) = (accent.unwrap_or_else(|| neutral(fit.theme())), tall + 2.0 * fit.padding(HEAD)[1]);
            head(drawing, fill, [x, y, width, crown]);
            let words = label_on(drawing, fill, &card.label, LABEL, if accent == Some("@accent1") { ink } else { "@lt1" }, true);
            write(drawing, fit, [x + side, y, inner, crown], words, VerticalAlign::Middle, place)?;
            y + crown + low + ((height - crown - 2.0 * low - body) / 2.0).max(0.0)
        } else {
            let top = y + low + ((height - 2.0 * low - tall - between - body) / 2.0).max(0.0);
            write(drawing, fit, [x + side, top, room(card), tall], label_on(drawing, ground, &card.label, LABEL, "@dk2", true), VerticalAlign::Top, place)?;
            if let Some(accent) = accent { disc(drawing, [x + width - side - dot / 2.0, top + fit.line(LABEL, true)?.min(tall) / 2.0], dot, accent, accent, 0.0); }
            top + tall + between
        };
        write(drawing, fit, [x + side, top, inner, body.min(y + height - low - top)], figures(drawing, card, value, ground, fit), VerticalAlign::Top, [format!("item {} (cards[{index}])", index + 1), format!("/data/cards/{index}")])?;
    }
    Ok(Drawn { bottom: grid.bottom(cards.len(), frame[1], height), flexible: Vec::new() })
}

// ---- Entries with an icon ----

/// The space above the words of a card, the side of the disc behind its icon and the space below that. The second is for a card whose words
/// would not fit otherwise.
const MARKS: [[f64; 3]; 2] = [[20.0, 44.0, 14.0], [12.0, 36.0, 8.0]];

fn badge(drawing: &mut Drawing, value: &GraphIcon, [x, y]: [f64; 2], side: f64, accent: &str) -> Result<()> {
    disc(drawing, [x + side / 2.0, y + side / 2.0], side, accent, accent, 0.0);
    if let Some(Element::Shape { visual, .. }) = drawing.elements.last_mut() { *visual = Some(VisualStyle { opacity: Some(TINT), ..Default::default() }); }
    icon(drawing, value, [x + side / 2.0, y + side / 2.0], side * 0.58)
}

/// Entries that each have a name, and an icon, a number, a caption, an explanation, points and a tag as far as they are given. `size` is that of
/// the explanations; `shrink` is what every text of a first drawing had left, by which the cards close up.
#[allow(clippy::too_many_arguments)]
pub(super) fn icons(drawing: &mut Drawing, cards: &[IconCard], columns: Option<usize>, numbered: bool, size: f64, frame: [f64; 4], fit: &Fit, shrink: f64, look: PartLook) -> Result<Drawn> {
    let columns = columns.unwrap_or(if cards.len() <= 4 { cards.len() } else { 3 });
    let grid = Grid::new(cards.len(), columns, frame, fit, look, [180.0, 120.0], "icon cards")?;
    let (open, crowned) = (look.surface == PartSurface::Open, look.surface == PartSurface::Header);
    let side = if open { 0.0 } else { PADDING };
    let (inner, ground, theme) = (grid.width - 2.0 * side, ground(look), fit.theme());
    let has_icon = cards.iter().any(|card| card.icon.is_some());
    // On the head of a card its number stands on a disc in front of the name.
    let (number, lead) = if crowned && numbered { (fit.marker(28.0), fit.marker(28.0) + 10.0) } else { (0.0, 0.0) };
    let mut crowns: Vec<f64> = cards.chunks(columns).map(|row| Ok(if crowned { highest(row.iter().map(|card| fit.height(&label(&card.label, NAME, "@lt1", true), inner - lead)))?.max(number) + 2.0 * fit.padding(HEAD)[1] } else { 0.0 })).collect::<Result<_>>()?;
    let mut height = (grid.height - shrink).max(120.0_f64.min(grid.height));
    // A card that is a name and nothing else is all head.
    if crowned && cards.iter().all(|card| card.icon.is_none() && card.caption.is_empty() && card.detail.is_empty() && card.points.is_empty() && card.tag.is_empty()) {
        height = crowns.iter().copied().fold(fit.tall(72.0), f64::max).min(grid.height);
        crowns.fill(height);
    }
    let mut flexible = Vec::new();
    for (row, entries) in cards.chunks(columns).enumerate() {
        let crown = crowns[row];
        for (column, card) in entries.iter().enumerate() {
            let index = row * columns + column;
            let [x, y, width, height] = grid.frame(index, [frame[0], frame[1]], height);
            grid.ground(drawing, index, [x, y, width, height], fit, look);
            let accent = card.accent.as_deref().unwrap_or("@accent1");
            let mut content = Rich::default();
            if !crowned { content.add_on(drawing, ground, &card.label, NAME, if open { accent } else { "@dk1" }, true, 600); }
            content.add_on(drawing, ground, &card.caption, SMALL, "@dk2", false, 800).add_on(drawing, ground, &card.detail, size, "@dk1", false, 800);
            for point in &card.points { content.bullet(point, size, "@dk1", 700); }
            let content = content.finish();
            let foot = if open { 0.0 } else { side };
            let tag = if card.tag.is_empty() { 0.0 } else { 42.0 };
            // What stands above the words: the icon and the number share a line.
            let marked = has_icon || numbered && !crowned;
            let above = |[top, side, below]: [f64; 3]| (if open { 0.0 } else { top }) + if has_icon { side + below } else if marked { side - 12.0 + below } else { 0.0 };
            let needed = fit.height(&content, inner)?;
            let marks = MARKS[usize::from(needed > height - crown - above(MARKS[0]) - foot - tag)];
            if crowned {
                head(drawing, accent, [x, y, width, crown]);
                let color = if accent == "@accent1" { crate::preset_stages::ink(theme) } else { "@lt1" };
                if numbered {
                    disc(drawing, [x + side + number / 2.0, y + crown / 2.0], number, "@lt1", "@lt1", 0.0);
                    let digits = label_on(drawing, "@lt1", &(index + 1).to_string(), LABEL, accent, true);
                    text(drawing, [x + side, y + (crown - number) / 2.0, number, number], digits, TextAlign::Center, VerticalAlign::Middle);
                }
                let words = label_on(drawing, accent, &card.label, NAME, color, true);
                write(drawing, fit, [x + side + lead, y, inner - lead, crown], words, VerticalAlign::Middle, [format!("cards[{index}].label"), format!("/data/cards/{index}/label")])?;
            }
            let top = y + crown + if open { 0.0 } else { marks[0] };
            if let Some(value) = &card.icon { badge(drawing, value, [x + side, top], marks[1], accent)?; }
            if numbered && !crowned {
                let digits = label_on(drawing, ground, &format!("{:02}", index + 1), NAME, accent, true);
                text(drawing, [x + width - side - 64.0, top, 64.0, if has_icon { marks[1] } else { marks[1] - 12.0 }], digits, TextAlign::Right, VerticalAlign::Middle);
            }
            let mut bottom = y + height - foot;
            if !card.tag.is_empty() {
                bottom -= 30.0;
                let fill = mix(accent, theme, 0.82);
                let words = label_on(drawing, &fill, &card.tag, SMALL, accent, true);
                shape(drawing, Fill { preset: "roundRect", fill: &fill, stroke: &fill, stroke_width: 0.0, radius: Some(50000) }, [x + side, bottom, inner, 30.0], Some((words, TextAlign::Center, [10.0, 2.0, 10.0, 2.0])));
                bottom -= 12.0;
            }
            let start = y + crown + above(marks);
            if content.is_empty() { continue; }
            if bottom - start < 24.0 { return Err(too_small("icon card texts")); }
            flexible.extend(write(drawing, fit, [x + side, start, inner, bottom - start], content, VerticalAlign::Top, [format!("item {} (cards[{index}])", index + 1), format!("/data/cards/{index}")])?);
        }
    }
    Ok(Drawn { bottom: grid.bottom(cards.len(), frame[1], height), flexible })
}
