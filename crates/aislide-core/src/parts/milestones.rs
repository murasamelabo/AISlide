use super::briefing::{field, text, too_small, Drawn, Fill, Rich, shape};
use super::business::{items, single};
use super::dates::Day;
use super::fit::{below_title, clause, largest, Fit, Need, Room};
use super::marks::{corner, disc, line, pale, rail, Language, SMALLEST};
use super::{Drawing, PartData, PartOverflow, PartSpec};
use crate::{model::{TextAlign, VerticalAlign}, Error, Result};
use serde::{Deserialize, Serialize};

/// `date` is a day (`2027-04-01`), a month (`2027-04`) or, where the spacing is equal, any short text such as `Q3`. A day or a month is
/// shown in the language of the part's text. `emphasis` marks the event that the slide is about.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MilestoneEvent {
    #[schemars(length(min = 1, max = 16))] pub date: String,
    #[schemars(length(min = 1, max = 40))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 100))] pub detail: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub emphasis: bool,
    /// The name of this entry for later changes. Give it back with the entry; leave it out for a new one.
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub id: String,
}

/// `equal` sets the events at equal distances, `proportional` by the time between them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MilestoneSpacing { #[default] Equal, Proportional }

/// Text sizes to try, from the largest: the date, the name of the event and its explanation.
const SIZES: [[f64; 3]; 7] = [[22.0, 26.0, 20.0], [20.0, 24.0, 18.0], [18.0, 22.0, 18.0], [18.0, 20.0, 16.0], [16.0, 18.0, 16.0], [15.0, 16.0, 14.0], [SMALLEST, 15.0, SMALLEST]];
/// The greatest width of a card, the room between two cards on one side, and the padding between a card's edges and its text.
const CARD_WIDTH: f64 = 360.0;
const CARD_GAP: f64 = 20.0;
const PADDING: [f64; 2] = [14.0, 10.0];
/// The width of a marker on the axis, and that of the emphasized event. The line to its card starts at its center and runs beside the text, but
/// ends at the box of the emphasized event: along an edge of it, it would make a box with one colored edge.
const MARKER: f64 = 18.0;
const STRONG: f64 = MARKER + 8.0;
/// The room between the axis and a card. Free height widens it up to `LIFT` more, so that a short text does not cling to the axis.
const AXIS_GAP: f64 = 20.0;
const LIFT: f64 = 24.0;
/// The least width at which a text beside its line is still read as lines and not as single words.
const LEAST: f64 = 104.0;

fn moment(value: &str) -> Option<Day> { Day::parse(value).or_else(|| Day::parse_month(value)) }

pub(super) fn validate(events: &[MilestoneEvent], spacing: MilestoneSpacing) -> Result<()> {
    items(events.len(), 2, 8, "milestones events")?;
    let mut before: Option<(usize, Day)> = None;
    for (index, event) in events.iter().enumerate() {
        let name = |field: &str| format!("milestones events[{index}].{field}");
        single(&event.date, 16, &name("date"), true)?;
        single(&event.label, 40, &name("label"), true)?;
        field(&event.detail, 100, &name("detail"), false)?;
        let Some(day) = moment(&event.date) else {
            if spacing == MilestoneSpacing::Proportional { return Err(Error::Invalid(format!("{} must be a day (2027-04-01) or a month (2027-04) where the spacing is proportional; got \"{}\"", name("date"), event.date))); }
            before = None;
            continue;
        };
        if let Some((earlier, previous)) = before {
            if day < previous || (day == previous && spacing == MilestoneSpacing::Proportional) {
                return Err(Error::Invalid(format!("{} {} must be later than events[{earlier}].date {}; list the events in the order of their dates", name("date"), event.date, events[earlier].date)));
            }
        }
        before = Some((index, day));
    }
    if events.iter().filter(|event| event.emphasis).count() > 1 { return Err(Error::Invalid("milestones allow emphasis on one event, the one that the slide is about".into())); }
    Ok(())
}

/// One event on the slide: where its marker stands on the axis, the side of its card, how far the card may reach and the size of its text.
struct Card { x: f64, above: bool, width: f64, text: f64, height: f64 }

impl Card {
    /// How far the text is from the left edge of the marker. The box of the emphasized event begins there, the text of the others beside the line.
    fn inset(event: &MilestoneEvent) -> f64 { PADDING[0] + if event.emphasis { 0.0 } else { MARKER / 2.0 } }
    /// The width that the text may take. Only the card of the emphasized event is painted, so only its text needs room on the right.
    fn room(&self, event: &MilestoneEvent) -> f64 { self.width - Self::inset(event) - if event.emphasis { PADDING[0] } else { 0.0 } }
}

struct Plan { sizes: [f64; 3], cards: Vec<Card>, dates: Vec<String>, above: f64 }

/// Dates as the slide shows them: the year with the first one and wherever it changes.
fn dates(events: &[MilestoneEvent], language: Language) -> Vec<String> {
    let mut year = None;
    events.iter().map(|event| {
        let own = moment(&event.date).map(|day| day.civil().0);
        let shown = super::dates::shown(&event.date, language, own != year);
        if own.is_some() { year = own; }
        shown
    }).collect()
}

fn content(event: &MilestoneEvent, date: &str, sizes: [f64; 3], accent: &str) -> Vec<crate::rich_text::RichParagraph> {
    Rich::default().add(date, sizes[0], accent, true, 200).add(&event.label, sizes[1], "@dk1", true, 300).add(&event.detail, sizes[2], "@dk2", false, 0).finish()
}

/// The markers on an axis `width` long and the cards beside them. A card starts at its marker and may run up to the next card on its
/// side, so that with alternating sides every card has the room of two events; the last one keeps the same width at the end of the axis.
fn places(events: &[MilestoneEvent], spacing: MilestoneSpacing, width: f64) -> Vec<Card> {
    let count = events.len() as f64;
    let last = CARD_WIDTH.min((2.0 * width - CARD_GAP * (count - 1.0)) / (count + 1.0));
    // The wider marker of an emphasized first event would stand over the left edge of the frame.
    let start = if events[0].emphasis { (STRONG - MARKER) / 2.0 } else { 0.0 };
    let length = width - last - start;
    let days: Vec<f64> = events.iter().map(|event| moment(&event.date).map_or(0.0, |day| day.0 as f64)).collect();
    let x = |index: usize| start + match spacing {
        MilestoneSpacing::Equal => length * index as f64 / (count - 1.0),
        MilestoneSpacing::Proportional => length * (days[index] - days[0]) / (days[events.len() - 1] - days[0]),
    };
    let mut cards: Vec<Card> = Vec::new();
    for index in 0..events.len() {
        let x = x(index);
        let room = |above: bool, cards: &[Card]| cards.iter().rev().find(|card| card.above == above).map_or(f64::MAX, |card| x - card.x - CARD_GAP);
        let turn = cards.last().is_none_or(|card| !card.above);
        // Two dates close to each other leave the card on their side too narrow; then the other side is taken where it has more room.
        let above = if room(turn, &cards) < 1.6 * LEAST && room(!turn, &cards) > room(turn, &cards) { !turn } else { turn };
        let before = room(above, &cards);
        if let Some(card) = cards.iter_mut().rev().find(|card| card.above == above) { card.width = card.width.min(before); }
        cards.push(Card { x, above, width: CARD_WIDTH.min(width - x), text: 0.0, height: 0.0 });
    }
    cards
}

fn plan(spec: &PartSpec, width: f64, height: f64, fit: &Fit, sizes: [f64; 3]) -> Result<(Plan, Need)> {
    let PartData::Milestones { events, spacing } = &spec.data else { return Err(Error::Invalid("milestones data".into())); };
    let mut cards = places(events, *spacing, width);
    let dates = dates(events, Language::of(spec));
    let mut refusals = Vec::new();
    let (mut above, mut below) = (0.0_f64, 0.0_f64);
    let mut broken = 0;
    let axis = 2.0 * AXIS_GAP + 4.0 * PADDING[1];
    for (index, (card, event)) in cards.iter_mut().zip(events).enumerate() {
        let room = card.room(event);
        if card.width < LEAST {
            let next = if *spacing == MilestoneSpacing::Proportional { moment(&event.date).zip(events.get(index + 1).and_then(|next| moment(&next.date))) } else { None };
            let (why, advice) = if let Some((day, next)) = next {
                (format!(" with proportional spacing ({} days until the next event)", next.0 - day.0), "use spacing \"equal\", join events that are close to each other".to_owned())
            } else {
                let holds = (2..events.len()).rev().find(|count| places(&events[..*count], *spacing, width).iter().all(|card| card.width >= LEAST));
                (String::new(), holds.map_or_else(|| "enlarge the part frame".to_owned(), |count| format!("use at most {count} events, enlarge the part frame")))
            };
            refusals.push(PartOverflow { pointer: Some(format!("/data/events/{index}")),
                message: format!("{} event \"{}\" has {}px beside its marker{why} and its text needs at least {LEAST}px; {advice} or split the slide", spec.preset, event.label, card.width.max(0.0).floor()),
                missing_glyphs: false, measured: Some(LEAST as u32), available: Some(card.width.max(0.0) as u32) });
            continue;
        }
        let words = content(event, &dates[index], sizes, "@accent1");
        // The name keeps the frame wide where it is longer than the lines of the explanation, so that only another size helps there.
        let (settled, poor) = fit.settled(&words, room, false)?;
        (card.text, card.height) = (settled, fit.height(&words, settled)?);
        broken += poor;
        for (value, size, name) in [(&dates[index], sizes[0], "date"), (&event.label, sizes[1], "label"), (&event.detail, sizes[2], "detail")] {
            let room = Room { what: "event text", pointer: format!("/data/events/{index}/{name}"), size, bold: name != "detail", width: room, height: 4096.0, advice: "shorten its longest word, use fewer events for wider texts" };
            refusals.extend(fit.check(spec, &room, value)?);
        }
        if card.above { above = above.max(card.height); } else { below = below.max(card.height); }
    }
    let needed = above + below + axis;
    if refusals.is_empty() && needed > height + 0.01 {
        // Name the event whose text is the tallest: shortening it is what helps.
        let (index, tallest) = cards.iter().enumerate().max_by(|one, other| one.1.height.total_cmp(&other.1.height)).ok_or_else(|| too_small("milestones events"))?;
        let field = if events[index].detail.is_empty() { "label" } else { "detail" };
        let free = (height - axis - (above + below - tallest.height)).max(0.0);
        let room = Room { what: "event text", pointer: format!("/data/events/{index}/{field}"), size: sizes[2], bold: false, width: tallest.room(&events[index]), height: free, advice: "that is the room for its date, label and detail together; shorten them, use fewer events for wider texts, enlarge the part frame" };
        let joined = [dates[index].as_str(), events[index].label.as_str(), events[index].detail.as_str()].into_iter().filter(|value| !value.is_empty()).collect::<Vec<_>>().join("\n");
        refusals.push(fit.too_tall(spec, &room, &joined, tallest.height)?);
    }
    Ok((Plan { sizes, cards, dates, above }, Need { height: needed, available: height, broken, size: sizes[2], refusals }))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> { Ok(largest(below_title(spec, &SIZES), |sizes| plan(spec, width, height, fit, sizes))?.1.refusals) }

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let PartData::Milestones { events, .. } = &spec.data else { return Err(Error::Invalid("milestones data".into())); };
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let (plan, need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, width, height, fit, sizes))?;
    if !need.fits() { return Err(too_small("milestones events")); }
    let lift = ((height - need.height) / 4.0).clamp(0.0, LIFT);
    // The drawing stands in the middle of its frame: the axis is its center line.
    let free = (height - need.height - 2.0 * lift).max(0.0);
    let axis = top + free / 2.0 + plan.above + 2.0 * PADDING[1] + AXIS_GAP + lift;
    let quiet = rail(theme);
    let ground = pale(theme);
    for (event, card) in events.iter().zip(&plan.cards) {
        let x = left + card.x + MARKER / 2.0;
        let extent = card.height + 2.0 * PADDING[1];
        let near = AXIS_GAP + lift;
        let reach = near + if event.emphasis { 0.0 } else { extent };
        let (from, to) = if card.above { (axis - reach, axis) } else { (axis, axis + reach) };
        if event.emphasis {
            let wide = card.text + 2.0 * PADDING[0];
            drawing.entry(&event.id, &["box"]);
            shape(drawing, Fill::solid("roundRect", &ground).rounded(corner(wide, extent)), [left + card.x, if card.above { from - extent } else { to }, wide, extent], None);
        }
        drawing.entry(&event.id, &["line"]);
        line(drawing, [x, from], [x, to], if event.emphasis { "@accent1" } else { &quiet }, if event.emphasis { 3.0 } else { 1.5 }, false, false);
    }
    drawing.frame(&["axis"]);
    line(drawing, [left, axis], [left + width, axis], "@accent1", 2.5, false, true);
    for (index, (event, card)) in events.iter().zip(&plan.cards).enumerate() {
        let x = left + card.x + MARKER / 2.0;
        drawing.entry(&event.id, &["disc", "text"]);
        if event.emphasis { disc(drawing, [x, axis], STRONG, "@accent1", "@lt1", 2.0); } else { disc(drawing, [x, axis], MARKER - 3.0, "@lt1", "@accent1", 3.0); }
        let extent = card.height + 2.0 * PADDING[1];
        let y = if card.above { axis - AXIS_GAP - lift - extent } else { axis + AXIS_GAP + lift } + PADDING[1];
        let accent = drawing.readable_color("@accent1", if event.emphasis { &ground } else { "@lt1" }, plan.sizes[0], true);
        drawing.name_next_at(format!("events[{index}]"), format!("/data/events/{index}"));
        text(drawing, [left + card.x + Card::inset(event), y, card.text, card.height], content(event, &plan.dates[index], plan.sizes, &accent), TextAlign::Left, if card.above { VerticalAlign::Bottom } else { VerticalAlign::Top });
    }
    Ok(Drawn { bottom: top + height, flexible: Vec::new() })
}

/// What the alternative text says after the title: the events in their order, and what the distance between them means.
pub(super) fn sentences(events: &[MilestoneEvent], spacing: MilestoneSpacing, japanese: bool) -> Vec<String> {
    let entries: Vec<String> = events.iter().map(|event| {
        let detail = clause(&event.detail);
        match (japanese, event.detail.is_empty()) {
            (true, true) => format!("{} {}", event.date, event.label),
            (true, false) => format!("{} {}（{detail}）", event.date, event.label),
            (false, true) => format!("{}: {}", event.date, event.label),
            (false, false) => format!("{}: {} ({detail})", event.date, event.label),
        }
    }).collect();
    let mut sentences = vec![if japanese { format!("時系列：{}", entries.join("、")) } else { format!("Events in order: {}", entries.join("; ")) }];
    if let Some(event) = events.iter().find(|event| event.emphasis) { sentences.push(if japanese { format!("強調：{}", event.label) } else { format!("Emphasized: {}", event.label) }); }
    sentences.push(match (spacing, japanese) {
        (MilestoneSpacing::Equal, true) => "間隔は等間隔で、期間の長さを示さない".into(),
        (MilestoneSpacing::Equal, false) => "Equal spacing; distances do not show the time between events".into(),
        (MilestoneSpacing::Proportional, true) => "間隔は日付の差に比例する".into(),
        (MilestoneSpacing::Proportional, false) => "Distances are proportional to the time between events".into(),
    });
    sentences
}
