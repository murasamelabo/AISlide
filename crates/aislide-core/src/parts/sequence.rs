use super::briefing::{finished_text_height, label, label_on, mix, shape, text, too_small, Drawn, Fill};
use super::business::{items, single};
use super::process::unique;
use super::{Drawing, PartData, PartOverflow, PartSpec, TextHint};
use crate::{design::Theme, model::{ConnectorRouting, Element, TextAlign, TextFormat, VerticalAlign}, Error, Result};
use serde::{Deserialize, Serialize};

/// `id` is 1-24 ASCII letters, digits, `-` or `_`; the messages name their ends by it. `label` is the name in the participant's box.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SequenceParticipant {
    #[schemars(length(min = 1, max = 24))] pub id: String,
    #[schemars(length(min = 1, max = 24))] pub label: String,
}

/// `from` and `to` are participant IDs. The same ID in both is a message of the participant to itself, drawn as a loop beside its
/// lifeline. `label` is one line above the arrow. `reply` marks a return: its arrow is dashed.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SequenceMessage {
    pub from: String,
    pub to: String,
    #[schemars(length(min = 1, max = 40))] pub label: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub reply: bool,
}

/// The size of a participant's name and of a message label, unless a caller raises the text (`super::text_hint`).
const NAME_SIZE: f64 = 16.0;
const LABEL_SIZE: f64 = 16.0;
/// A participant's box: the room between two boxes, its greatest width, its least height, and its padding on the canvas. The padding is
/// above the 8px that preflight asks of a card so that a part fitted into a slightly smaller frame keeps that floor.
const BOX_GAP: f64 = 24.0;
const BOX_WIDTH: f64 = 240.0;
const BOX_HEIGHT: f64 = 44.0;
const PADDING: f64 = 10.0;
/// What a card keeps between its edge and its text on the finished slide (`graphs::MINIMUM_PADDING`), with half a pixel for rounding.
const FINISHED_PADDING: f64 = crate::graphs::MINIMUM_PADDING + 0.5;
/// A message label stays this far from the lifelines beside it, so that neither runs through its frame.
const INSET: f64 = 8.0;
/// The room between the boxes and the first label, between a label and its arrow, and below an arrow.
const LEAD: f64 = 6.0;
const ARROW_GAP: f64 = 3.0;
const TRAIL: f64 = 5.0;
/// The loop of a message from a participant to itself: how far it reaches beside the lifeline and how far down.
const LOOP_WIDTH: f64 = 28.0;
const LOOP_HEIGHT: f64 = 14.0;
/// Messages that leave room share it, each row taking at most this much more than it needs.
const SPREAD: f64 = 18.0;
const LINE: f64 = 1.5;

pub(super) fn validate(participants: &[SequenceParticipant], messages: &[SequenceMessage]) -> Result<()> {
    items(participants.len(), 2, 6, "sequence participants")?;
    items(messages.len(), 1, 12, "sequence messages")?;
    let index = unique(participants.iter().map(|participant| participant.id.as_str()), "sequence participant id")?;
    for participant in participants { single(&participant.label, 24, "sequence participant label", true)?; }
    for (position, message) in messages.iter().enumerate() {
        single(&message.label, 40, "sequence message label", true)?;
        for (end, id) in [("from", &message.from), ("to", &message.to)] {
            if !index.contains_key(id.as_str()) { return Err(Error::Invalid(format!("sequence messages[{position}].{end} must be the id of a participant"))); }
        }
    }
    Ok(())
}

/// `value` as one paragraph per line at `size`, spaced as a caller that finishes the text will space it (`finish`).
fn paragraphs(value: &str, size: f64, bold: bool, finish: Option<TextHint>) -> Vec<crate::rich_text::RichParagraph> {
    let mut paragraphs = label(value, size, "@dk1", bold);
    if let Some(finish) = finish {
        for paragraph in &mut paragraphs { paragraph.line_spacing = Some(crate::rich_text::Spacing::Percent((finish.line_spacing * 100_000.0).round() as u32)); }
    }
    paragraphs
}

/// The height that `value` takes at `size` on lines `width` px long, as the layout check measures it: spaced as `finish` says where a
/// caller finishes the text, otherwise as the preset draws it.
fn measured(value: &str, size: f64, bold: bool, width: f64, finish: Option<TextHint>, theme: &Theme) -> Result<f64> {
    match finish {
        Some(finish) => finished_text_height(value, size, bold, width, finish, theme),
        None => crate::layout::text_height(value, width, size, bold, &TextFormat { font_family: Some("@minor".into()), paragraphs: paragraphs(value, size, bold, None), ..TextFormat::default() }, theme),
    }
}

/// Where a sequence draws in its frame. Lengths are on the canvas; `size` is the size of a message label on the finished slide.
struct Plan {
    column: f64,
    box_width: f64,
    box_height: f64,
    padding: [f64; 2],
    label_height: f64,
    /// The top of each message's label below the boxes, for the messages that fit.
    rows: Vec<f64>,
    /// What the messages need below the boxes and what the frame leaves there.
    needed: f64,
    available: f64,
    size: f64,
    /// The full-width characters that one line of a message label holds at `size`.
    characters: Option<usize>,
}

/// The frames of a sequence in a body `width` x `height`. A caller that raises and spaces the text afterwards and fits the part to its own
/// frame says so through `super::text_hint` (guided creation): the boxes and the rows then have the height that the text needs as it ends
/// up, like the step boxes of flow/swimlane (issue 140). `rows` is shorter than `messages` where the frame does not hold them all.
fn plan(participants: &[SequenceParticipant], messages: &[SequenceMessage], width: f64, height: f64, theme: &Theme) -> Result<Plan> {
    let finish = super::text_hint();
    let scale = finish.map_or([1.0, 1.0], |finish| [finish.horizontal, finish.vertical]);
    // The fit scales text by the smaller factor before the caller raises it to its floor.
    let raised = |size: f64| finish.map_or(size, |finish| finish.floor.max(size * scale[0].min(scale[1])));
    let column = width / participants.len() as f64;
    let box_width = (column - BOX_GAP).min(BOX_WIDTH);
    let padding = [PADDING.max(FINISHED_PADDING / scale[0]), PADDING.max(FINISHED_PADDING / scale[1])];
    let name_size = raised(NAME_SIZE);
    let (mut names, mut name_line) = (0.0_f64, 0.0_f64);
    for participant in participants {
        name_line = name_line.max(measured(&participant.label, name_size, true, 4096.0, finish, theme)?);
        names = names.max(measured(&participant.label, name_size, true, (box_width - 2.0 * padding[0]) * scale[0], finish, theme)?);
    }
    // A name takes two lines at most; a longer one does not fit its box, and the check says so.
    let mut box_height = round(((names.min(2.0 * name_line + 1.0) + 1.0) / scale[1] + 2.0 * padding[1]).max(BOX_HEIGHT));
    // A small box that comes out about square is taken for a marker and fitted by the smaller factor on both axes (`aspect::is_marker`):
    // where the width is stretched more than the height, its lines end up shorter than the ones the name was measured on, and a name
    // that fits two of those no longer fits. Such a box is drawn clearly taller than square, so that it is stretched like the others.
    if finish.is_some() && scale[0] != scale[1] && super::aspect::about_square(box_width, box_height) { box_height = round(box_height.max(super::aspect::taller_than_square(box_width))); }
    let size = raised(LABEL_SIZE);
    // A caller that spaces the text gives a text frame at least one line of that spacing; the frame is drawn with it so that it does not grow over its arrow.
    let mut line = finish.map_or(0.0, |finish| size * finish.line_spacing);
    for message in messages { line = line.max(measured(&message.label, size, false, 4096.0, finish, theme)?); }
    // A pixel of slack keeps the check's rounding off the frame.
    let label_height = round((line + 1.0) / scale[1]);
    let available = height - box_height - LEAD;
    let needs: Vec<f64> = messages.iter().map(|message| label_height + ARROW_GAP + if message.from == message.to { LOOP_HEIGHT } else { 0.0 } + TRAIL).collect();
    let needed: f64 = needs.iter().sum();
    let fits = needs.iter().scan(0.0, |total, need| { *total += need; Some(*total) }).take_while(|total| *total <= available + 1e-6).count();
    let spread = if fits == messages.len() { (((available - needed) / messages.len() as f64).clamp(0.0, SPREAD) * 100.0).floor() / 100.0 } else { 0.0 };
    let mut cursor = box_height + LEAD;
    let rows = needs.iter().take(fits).map(|need| { let top = cursor + spread; cursor = top + need; top }).collect();
    let probe = Element::Text { visual: None, id: "probe".into(), x: 0.0, y: 0.0, width: (column - 2.0 * INSET) * scale[0], height: label_height * scale[1], text: "\u{3042}".into(), font_size: size, color: "@dk1".into(), bold: false,
        format: TextFormat { font_family: Some("@minor".into()), paragraphs: paragraphs("\u{3042}", size, false, finish), ..TextFormat::default() } };
    let characters = super::text_capacity(&probe, theme)?.map(|(_, characters, _)| characters);
    Ok(Plan { column, box_width, box_height, padding, label_height, rows, needed, available, size, characters })
}

/// Frames are measured as `f32`; hundredths of a pixel keep the geometry free of that width's noise, rounded up so nothing loses room.
fn round(value: f64) -> f64 { (value * 100.0 - 1e-6).ceil() / 100.0 }

fn pixels(size: f64) -> f64 { (size * 10.0).round() / 10.0 }

fn plural(count: usize) -> &'static str { if count == 1 { "" } else { "s" } }

/// What a message label of this sequence holds, for a message about one that does not fit or about messages that do not.
fn label_capacity(participants: usize, size: f64, characters: Option<usize>) -> String {
    match characters {
        Some(characters) => format!("at {}px a message label of this sequence ({participants} participants) holds one line of about {characters} full-width character{}, the room between two neighbouring lifelines", pixels(size), plural(characters)),
        None => format!("at {}px a message label of this sequence ({participants} participants) holds no character between two neighbouring lifelines", pixels(size)),
    }
}

/// Why the messages of a sequence do not all fit a body `width` x `height`, when they do not: how many of them the frame holds at the
/// size the text ends up with, and what a label holds, at the first message without room. `None` for a sequence that fits and for
/// another part. Checked before drawing so that the message names the capacity instead of a text frame.
pub(super) fn capacity_failure(spec: &PartSpec, width: f64, height: f64, theme: &Theme) -> Result<Option<PartOverflow>> {
    let PartData::Sequence { participants, messages } = &spec.data else { return Ok(None); };
    let plan = plan(participants, messages, width, height, theme)?;
    let fits = plan.rows.len();
    if fits == messages.len() { return Ok(None); }
    if fits == 0 { return Err(too_small("sequence participants and messages")); }
    let taller = if messages.iter().any(|message| message.from == message.to) { " (a message of a participant to itself takes more height)" } else { "" };
    Ok(Some(PartOverflow {
        pointer: Some(format!("/data/messages/{fits}")),
        message: format!("{} messages do not fit: at {}px this frame holds {fits} of the {} message{} below the participants{taller}, and {}; use at most {fits} message{}, split the sequence across slides, enlarge the part frame or, where authoring raises the text size, lower authoring.body_font_min",
            spec.preset, pixels(plan.size), messages.len(), plural(messages.len()), label_capacity(participants.len(), plan.size, plan.characters), plural(fits)),
        missing_glyphs: false,
        measured: Some(plan.needed.ceil() as u32),
        available: Some(plan.available.floor().max(0.0) as u32),
    }))
}

/// What a sequence says about one of its texts that does not fit, in place of the general advice: how much the frame of that text holds
/// at the size the text has, and what changes that. `pointer` is where the text is in the spec and `element` the element that shows
/// it; the capacity is measured on that element as the layout check measures text. `None` for another part.
pub(super) fn fit_advice(spec: &PartSpec, pointer: &str, element: &Element, theme: &Theme) -> Result<Option<String>> {
    let PartData::Sequence { participants, .. } = &spec.data else { return Ok(None); };
    const LOWER: &str = "where authoring raises the text size, lower authoring.body_font_min";
    let capacity = super::text_capacity(element, theme)?;
    let count = participants.len();
    // Two participants already share the whole width.
    let wider = |what: &str| if count > 2 { format!(", use fewer participants for wider {what}") } else { String::new() };
    if pointer.starts_with("/data/messages/") {
        let size = capacity.map_or_else(|| match element { Element::Text { font_size, .. } => *font_size, _ => LABEL_SIZE }, |(_, _, size)| size);
        return Ok(Some(format!("{}; shorten the label{} or, {LOWER}", label_capacity(count, size, capacity.map(|(_, characters, _)| characters)), wider("gaps"))));
    }
    if pointer.starts_with("/data/participants/") {
        return Ok(Some(match capacity {
            Some((lines, characters, size)) => format!("at {}px the box of a participant of this sequence ({count} participants) holds {lines} line{} of about {characters} full-width character{}; shorten the name{} or, {LOWER}", pixels(size), plural(lines), plural(characters), wider("boxes")),
            None => format!("the box of a participant of this sequence ({count} participants) holds no line of text at the size the text ends up with; use fewer participants for wider boxes or, {LOWER}"),
        }));
    }
    Ok(None)
}

/// Draws the sequence straight onto the canvas: a dashed lifeline and a box for each participant, then each message as its label and
/// one arrow between two lifelines. Nothing here is a node of the diagram engine, so no helper shape stands where an arrow ends.
pub(super) fn render(drawing: &mut Drawing, participants: &[SequenceParticipant], messages: &[SequenceMessage], frame: [f64; 4], theme: &Theme) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let plan = plan(participants, messages, width, height, theme)?;
    if plan.rows.len() < messages.len() { return Err(too_small("sequence messages")); }
    let lifeline = |index: usize| left + plan.column * (index as f64 + 0.5);
    let position = |id: &str| participants.iter().position(|participant| participant.id == id).ok_or_else(|| Error::Invalid("sequence message names an unknown participant".into()));
    let rail = mix("@dk2", theme, 0.45);
    let fill = mix("@accent1", theme, 0.86);
    for index in 0..participants.len() {
        let id = drawing.id();
        drawing.elements.push(Element::Connector { visual: None, id, x: lifeline(index), y: top + plan.box_height, width: 0.01, height: height - plan.box_height, color: rail.clone(), stroke_width: 1.0, arrow: false, flip_v: false, start: None, end: None,
            routing: Some(ConnectorRouting { points: vec![[0.0, 0.0], [0.0, 1.0]], custom: false, start_arrow: false, dashed: true }) });
    }
    for (index, participant) in participants.iter().enumerate() {
        drawing.name_next_at(format!("participants[{index}].label"), format!("/data/participants/{index}/label"));
        let name = label_on(drawing, &fill, &participant.label, NAME_SIZE, "@dk1", true);
        shape(drawing, Fill { preset: "roundRect", fill: &fill, stroke: "@accent1", stroke_width: 1.0, radius: Some(12000) }, [lifeline(index) - plan.box_width / 2.0, top, plan.box_width, plan.box_height],
            Some((name, TextAlign::Center, [plan.padding[0], plan.padding[1], plan.padding[0], plan.padding[1]])));
    }
    for (index, message) in messages.iter().enumerate() {
        let (from, to) = (position(&message.from)?, position(&message.to)?);
        let label_top = top + plan.rows[index];
        let arrow = label_top + plan.label_height + ARROW_GAP;
        // The label stands in the gap beside the sender, on the receiver's side, so the label of a message that passes other
        // lifelines is on none of them. A participant's message to itself loops on its right; the last participant has no gap
        // there, so its loop and label are on its left.
        let leftward = if from == to { from + 1 == participants.len() } else { to < from };
        let gap = if leftward { lifeline(from - 1) } else { lifeline(from) };
        let alignment = if from != to { TextAlign::Center } else if leftward { TextAlign::Right } else { TextAlign::Left };
        drawing.name_next_at(format!("messages[{index}].label"), format!("/data/messages/{index}/label"));
        text(drawing, [gap + INSET, label_top, plan.column - 2.0 * INSET, plan.label_height], label(&message.label, LABEL_SIZE, "@dk1", false), alignment, VerticalAlign::Bottom);
        let id = drawing.id();
        let (x, extent, points, custom) = if from != to {
            (lifeline(from.min(to)), [plan.column * from.abs_diff(to) as f64, 0.01], if leftward { vec![[1.0, 0.0], [0.0, 0.0]] } else { vec![[0.0, 0.0], [1.0, 0.0]] }, false)
        } else if leftward {
            (lifeline(from) - LOOP_WIDTH, [LOOP_WIDTH, LOOP_HEIGHT], vec![[1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0]], true)
        } else {
            (lifeline(from), [LOOP_WIDTH, LOOP_HEIGHT], vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], true)
        };
        drawing.elements.push(Element::Connector { visual: None, id, x, y: arrow, width: extent[0], height: extent[1], color: "@dk1".into(), stroke_width: LINE, arrow: true, flip_v: false, start: None, end: None,
            routing: Some(ConnectorRouting { points, custom, start_arrow: false, dashed: message.reply }) });
    }
    Ok(Drawn { bottom: top + height, flexible: Vec::new() })
}
