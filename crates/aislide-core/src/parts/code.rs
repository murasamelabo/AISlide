use super::briefing::{field, label, label_on, mix, shape, text, Drawn, Fill};
use super::business::{items, single};
use super::fit::{clause, least_size, pixels, plural, round, Fit, Need, Room, LOWER};
use super::marks::{border, corner, marker_diameter, number, quiet, SMALLEST};
use super::{Drawing, PartData, PartOverflow, PartSpec};
use crate::{design::Theme, model::{TextAlign, TextFormat, VerticalAlign}, rich_text::{RichParagraph, RichRun, RunStyle, Spacing}, Error, Result};
use serde::{Deserialize, Serialize};

/// `code` stands on a light ground, `terminal` on a dark one. In a terminal the lines that begin with a prompt (`$ `, `> `, `PS C:\> `) are
/// what one types; the others are what the system answers and step back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CodeStyle { #[default] Code, Terminal }

/// Lines `from` to `to`, counted from 1, that the slide is about.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeRange { #[schemars(range(min = 1, max = 18))] pub from: u32, #[schemars(range(min = 1, max = 18))] pub to: u32 }

/// A numbered remark on one line.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeCallout { #[schemars(range(min = 1, max = 18))] pub line: u32, #[schemars(length(min = 1, max = 100))] pub text: String }

pub(super) const LINES: usize = 18;
pub(super) const COLUMNS: usize = 80;

/// The fonts of code: both ship with Windows and with Office for the Mac. The second one draws what the first one has no glyphs for, and
/// its wide characters take one em each, close to two of the narrow ones.
const NARROW: &str = "Consolas";
const WIDE: &str = "MS Gothic";

/// Where the remarks stand: beside the code, or below it where the lines are too long for that.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Remarks { Beside, Below }

/// Text sizes of the code to try, from the largest: the comfortable ones, then the others.
const SIZES: [f64; 6] = [26.0, 24.0, 22.0, 20.0, 19.0, 18.0];
const SMALL: [f64; 4] = [17.0, 16.0, 15.0, SMALLEST];
const HEAD: f64 = 15.0;
/// The distance between two lines as a share of the text size, and the shorter ones for the smallest size.
const LEADING: f64 = 1.5;
const TIGHT: [f64; 2] = [1.4, 1.3];
const INSET: f64 = 20.0;
const GAP: f64 = 28.0;
/// The least width of a column of remarks beside the code.
const REMARK_WIDTH: f64 = 200.0;

/// The size of the remarks beside code of `size`.
fn remark(size: f64) -> f64 { (size * 0.85).round().clamp(16.0, 20.0) }

fn wide(character: char) -> bool { matches!(character, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ff60}' | '\u{ffe0}'..='\u{ffe6}' | '\u{1f300}'..='\u{1f64f}' | '\u{20000}'..='\u{3fffd}') }

fn width_of(line: &str) -> usize { line.chars().map(|character| if wide(character) { 2 } else { 1 }).sum() }

/// The lines as they are drawn: a tab goes to the next multiple of four columns, as an editor shows it.
fn lines(code: &str) -> Vec<String> {
    code.trim_end_matches('\n').split('\n').map(|line| {
        let mut drawn = String::new();
        for character in line.chars() { if character == '\t' { let column = width_of(&drawn); drawn.push_str(&" ".repeat(4 - column % 4)); } else { drawn.push(character); } }
        drawn.trim_end().to_owned()
    }).collect()
}

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::Code { code, language, caption, highlight, callouts, .. } = data else { return Ok(()); };
    crate::model::valid_text(code, LINES * (COLUMNS + 1))?;
    if code.contains('\r') { return Err(Error::Invalid("code must use LF line breaks".into())); }
    if code.trim().is_empty() { return Err(Error::Invalid("code is required".into())); }
    let drawn = lines(code);
    if drawn.len() > LINES { return Err(Error::Limit(format!("code has {} lines and a slide shows at most {LINES}; leave out what the slide does not need or split it across slides", drawn.len()))); }
    for (index, line) in drawn.iter().enumerate() { if width_of(line) > COLUMNS { return Err(Error::Limit(format!("code line {} has {} columns and at most {COLUMNS} fit (a full-width character counts as two); break the line", index + 1, width_of(line)))); } }
    single(language, 16, "code language", false)?;
    single(caption, 80, "code caption", false)?;
    if highlight.len() > 4 { return Err(Error::Limit("code highlight allows at most four ranges".into())); }
    for (index, range) in highlight.iter().enumerate() {
        if range.from == 0 || range.from > range.to || range.to as usize > drawn.len() { return Err(Error::Invalid(format!("code highlight[{index}] must name lines from 1 to {}, the first one before the last one", drawn.len()))); }
    }
    if !callouts.is_empty() { items(callouts.len(), 1, 4, "code callouts")?; }
    for (index, callout) in callouts.iter().enumerate() {
        field(&callout.text, 100, &format!("code callouts[{index}].text"), true)?;
        if callout.line == 0 || callout.line as usize > drawn.len() { return Err(Error::Invalid(format!("code callouts[{index}].line must be a line from 1 to {}", drawn.len()))); }
        if index > 0 && callouts[index - 1].line >= callout.line { return Err(Error::Invalid(format!("code callouts[{index}].line must come after the line of the callout before it, one callout for each line"))); }
    }
    Ok(())
}

/// Lines at an exact distance. Text that is spaced in points keeps its distance and its font where guided creation spaces and sets the
/// other text of a part, so the grounds behind the lines stay behind them.
fn block(lines: &[String], size: f64, points: u32, color: impl Fn(usize) -> String) -> Vec<RichParagraph> {
    lines.iter().enumerate().map(|(index, line)| {
        let color = color(index);
        let run = |text: String, family: &str| RichRun { text, style: RunStyle { bold: Some(false), font_size: Some(size), color: Some(color.clone()), font_family: Some(family.into()), ..Default::default() }, field: None };
        let mut runs: Vec<RichRun> = Vec::new();
        for character in line.chars() {
            let family = if character.is_ascii() { NARROW } else { WIDE };
            match runs.last_mut() { Some(last) if last.style.font_family.as_deref() == Some(family) => last.text.push(character), _ => runs.push(run(character.into(), family)) }
        }
        if runs.is_empty() { runs.push(run(String::new(), NARROW)); }
        RichParagraph { runs, line_spacing: Some(Spacing::Points(points)), ..Default::default() }
    }).collect()
}

struct Plan {
    size: f64,
    remarks: Remarks,
    /// The block: its width and height, the height of its head, and where the code and its line numbers begin.
    block: [f64; 2],
    head: f64,
    padding: f64,
    gutter: f64,
    /// The distance between two lines on the canvas, the same in hundredths of a point for the text, and the height of the text's frame.
    pitch: f64,
    points: u32,
    tall: f64,
    marker: f64,
    notes: Vec<f64>,
    note_width: f64,
}

fn mono_width(lines: &[String], size: f64, theme: &Theme) -> Result<f64> {
    let paragraphs = block(lines, size, (size * LEADING * 75.0).round() as u32, |_| "@dk1".into());
    let plain = crate::rich_text::plain_text(&paragraphs);
    crate::layout::text_width(&plain, size, false, &TextFormat { font_family: Some(NARROW.into()), paragraphs, ..TextFormat::default() }, theme)
}

fn plan(spec: &PartSpec, width: f64, height: f64, fit: &Fit, (size, remarks, leading): (f64, Remarks, f64)) -> Result<(Plan, Need)> {
    let PartData::Code { code, language, caption, line_numbers, callouts, .. } = &spec.data else { return Err(Error::Invalid("code data".into())); };
    let drawn = lines(code);
    let mut refusals = Vec::new();
    let finished = fit.size(size);
    let widest = mono_width(&drawn, finished, fit.theme())?;
    // The text is checked as it is drawn and again when it is finished (`Fit::height`), and either size can be the larger one.
    let wide = |lines: &[String]| -> Result<f64> { Ok(mono_width(lines, size, fit.theme())?.max(fit.wide(mono_width(lines, finished, fit.theme())?))) };
    // A hair of room: a line that is as wide as its frame would break where a font is a little wider.
    let need = wide(&drawn)? * 1.01 + 2.0;
    let digits = if *line_numbers { wide(&[drawn.len().to_string()])? + 2.0 } else { 0.0 };
    let gutter = if digits > 0.0 { round(digits + 18.0) } else { 0.0 };
    let marker = if callouts.is_empty() { 0.0 } else { marker_diameter(fit, HEAD) };
    let around = 2.0 * INSET + gutter + if marker > 0.0 { marker + 12.0 } else { 0.0 };
    let block_width = if callouts.is_empty() || remarks == Remarks::Below { width } else { (need + around).clamp(width * 0.5, width - GAP - (width * 0.27).max(REMARK_WIDTH)) };
    if need > block_width - around {
        let line = drawn.iter().enumerate().max_by_key(|(_, line)| width_of(line)).map_or(0, |(index, _)| index);
        let one = widest / drawn.iter().map(|line| width_of(line)).max().unwrap_or(1).max(1) as f64;
        let holds = ((block_width - around) * (widest / need) / one).floor().max(0.0);
        refusals.push(PartOverflow { pointer: Some("/data/code".into()),
            message: format!("{} line {} does not fit: it has {} columns and at {}px this frame holds {holds} (a full-width character counts as two); break the line, leave out line_numbers, enlarge the part frame or, {LOWER}", spec.preset, line + 1, width_of(&drawn[line]), pixels(finished)),
            missing_glyphs: false, measured: Some(widest.ceil() as u32), available: Some(((block_width - around) * (widest / need)).max(0.0) as u32) });
    }
    let step = (finished * leading).ceil();
    let pitch = fit.tall(step);
    let points = fit.points(step);
    // The lines of the finished text are `pitch` apart. Where the fit narrows the part more than it lowers it, they are further apart before.
    let tall = drawn.len() as f64 * pitch.max(f64::from(points) / 75.0) + 1.0;
    let head = if caption.is_empty() && language.is_empty() { 0.0 } else { fit.line(HEAD, true)? + 2.0 * fit.padding(8.0)[1] };
    if head > 0.0 {
        let side = fit.width(language, HEAD, true)?;
        for (value, pointer, room) in [(caption, "/data/caption", block_width - 2.0 * INSET - if side > 0.0 { side + 20.0 } else { 0.0 }), (language, "/data/language", block_width - 2.0 * INSET)] {
            let place = Room { what: "head", pointer: pointer.into(), size: HEAD, bold: true, width: room, height: fit.line(HEAD, true)?, advice: "shorten it, enlarge the part frame" };
            refusals.extend(fit.check(spec, &place, value)?);
        }
    }
    let padding = fit.padding(16.0)[1];
    let mut block_height = head + 2.0 * padding + drawn.len() as f64 * pitch;
    let note_width = if remarks == Remarks::Beside { width - block_width - GAP } else { width } - marker - 14.0;
    let (mut notes, mut broken) = (Vec::new(), 0);
    for (index, callout) in callouts.iter().enumerate() {
        let words = label(&callout.text, remark(size), "@dk1", false);
        let tall = fit.height(&words, note_width)?;
        broken += fit.poor(&words, note_width, false)?;
        let place = Room { what: "callout", pointer: format!("/data/callouts/{index}/text"), size: remark(size), bold: false, width: note_width, height: tall, advice: "shorten its longest word, enlarge the part frame" };
        refusals.extend(fit.check(spec, &place, &callout.text)?);
        notes.push(tall.max(marker));
    }
    let remarks_height = notes.iter().map(|tall| tall + 10.0).sum::<f64>();
    let total = match remarks { Remarks::Below if !notes.is_empty() => block_height + 6.0 + remarks_height, _ => { if !notes.is_empty() { block_height = block_height.max(remarks_height - 10.0); } block_height } };
    let need = Need { height: total.max(head + padding + tall), available: height, broken, size, refusals };
    Ok((Plan { size, remarks, block: [block_width, block_height], head, padding, gutter, pitch, points, tall, marker, notes, note_width }, need))
}

/// The steps from the most comfortable one: a remark beside the code stands at the height of its line, so the comfortable sizes are tried
/// there first and then with the remarks below the code. Where a column of remarks would leave the code less than half of the frame, they
/// are only below it.
fn ladder(spec: &PartSpec, width: f64) -> Vec<(f64, Remarks, f64)> {
    let places: &[Remarks] = match &spec.data {
        PartData::Code { callouts, .. } if !callouts.is_empty() && width < 2.0 * (GAP + REMARK_WIDTH) => &[Remarks::Below],
        PartData::Code { callouts, .. } if !callouts.is_empty() => &[Remarks::Beside, Remarks::Below],
        _ => &[Remarks::Beside],
    };
    let mut ladder: Vec<_> = places.iter().flat_map(|place| SIZES.iter().map(|size| (*size, *place, LEADING))).collect();
    ladder.extend(SMALL.iter().flat_map(|size| places.iter().map(|place| (*size, *place, LEADING))));
    ladder.extend(TIGHT.iter().flat_map(|leading| places.iter().map(|place| (SMALLEST, *place, *leading))));
    ladder
}

/// The first step that fits, or one of the next sizes where fewer remarks are broken (`fit::largest`), otherwise the last one. The lines
/// stand at exact distances, so they need no air as other text does.
fn chosen(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<(Plan, Need)> {
    let (mut found, mut last): (Option<(Plan, Need)>, Option<(Plan, Need)>) = (None, None);
    let mut least = 0.0;
    for step in ladder(spec, width) {
        if let Some((plan, need)) = &found {
            if need.broken == 0 || step.0 < least { break; }
            // The remarks keep their place.
            if step.1 != plan.remarks || step.0 > plan.size { continue; }
        }
        let planned = plan(spec, width, height, fit, step)?;
        if planned.1.fits() {
            if found.is_none() { least = least_size(step.0); }
            if found.as_ref().is_none_or(|(_, need)| planned.1.broken < need.broken) { found = Some(planned); }
        } else if last.as_ref().is_none_or(|(_, need)| !need.refusals.is_empty() || planned.1.refusals.is_empty()) {
            // A message is about the step that comes closest: one that is only too high says more than one whose lines are too long.
            last = Some(planned);
        }
    }
    found.or(last).ok_or_else(|| Error::Invalid("code needs a text size".into()))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let PartData::Code { code, callouts, .. } = &spec.data else { return Ok(Vec::new()); };
    let (plan, mut need) = chosen(spec, width, height, fit)?;
    if need.refusals.is_empty() && !need.fits() {
        let count = lines(code).len();
        let holds = count.saturating_sub(((need.height - need.available) / plan.pitch).ceil() as usize);
        let advice = if callouts.is_empty() { "leave out the caption and the language" } else { "leave out callouts" };
        need.refusals.push(PartOverflow { pointer: Some("/data/code".into()),
            message: format!("{} lines do not fit: at {}px this frame holds {holds} of the {count} line{}; leave out lines that the slide does not need, {advice}, enlarge the part frame or, {LOWER}", spec.preset, pixels(fit.size(plan.size)), plural(count)),
            missing_glyphs: false, measured: Some(fit.finished_height(need.height).ceil() as u32), available: Some(fit.finished_height(need.available).floor().max(0.0) as u32) });
    }
    Ok(need.refusals)
}

/// `one` and `other` mixed, with `share` of the other.
fn blend(one: &str, other: &str, share: f64, theme: &Theme) -> String {
    let channels = |color: &str| { let value = u32::from_str_radix(&crate::design::resolve_color(color, Some(theme)), 16).unwrap_or(0x80_80_80); [16, 8, 0].map(|shift| f64::from((value >> shift) & 0xFF)) };
    let (one, other) = (channels(one), channels(other));
    (0..3).map(|index| format!("{:02X}", (one[index] + (other[index] - one[index]) * share).round() as u8)).collect()
}

/// Whether a line of a terminal is typed: it begins with a prompt.
fn typed(line: &str) -> bool { ["$ ", "> ", "% ", "# "].iter().any(|prompt| line.starts_with(prompt)) || line.starts_with("PS ") && line.contains("> ") || line.get(1..3) == Some(":\\") && line.contains('>') }

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let PartData::Code { code, language, caption, style, line_numbers, highlight, callouts } = &spec.data else { return Err(Error::Invalid("code data".into())); };
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let (plan, need) = chosen(spec, width, height, fit)?;
    if !need.fits() { return Err(super::briefing::too_small("the lines of the code")); }
    let drawn = lines(code);
    let dark = *style == CodeStyle::Terminal;
    let (ground, band, edge, ink, muted, marked) = if dark {
        ("@dk1".to_string(), mix("@dk1", theme, 0.14), mix("@dk1", theme, 0.14), "@lt1", mix("@dk1", theme, 0.66), blend("@dk1", "@accent1", 0.55, theme))
    } else {
        (quiet(theme), mix("@dk2", theme, 0.86), border(theme), "@dk1", "@dk2".to_string(), mix("@accent1", theme, 0.74))
    };
    let extent = need.height;
    let y = top + ((height - extent) / 2.0).max(0.0);
    let [block_width, block_height] = plan.block;
    shape(drawing, Fill { preset: "roundRect", fill: &ground, stroke: &edge, stroke_width: 1.0, radius: Some(corner(block_width, block_height)) }, [left, y, block_width, block_height], None);
    if plan.head > 0.0 {
        shape(drawing, Fill { preset: "rect", fill: &band, stroke: &band, stroke_width: 0.0, radius: None }, [left + 1.0, y + plan.head - 1.0, block_width - 2.0, 1.0], None);
        let clear = fit.padding(8.0)[1];
        let line = [y + clear, plan.head - 2.0 * clear];
        let side = fit.width(language, HEAD, true)?;
        for (value, name, x, room, color, alignment) in [(caption, "caption", left + INSET, block_width - 2.0 * INSET - if side > 0.0 { side + 20.0 } else { 0.0 }, ink, TextAlign::Left), (language, "language", left + block_width - INSET - side, side, muted.as_str(), TextAlign::Right)] {
            if value.is_empty() { continue; }
            drawing.name_next_at(name.into(), format!("/data/{name}"));
            let words = label_on(drawing, &ground, value, HEAD, color, true);
            text(drawing, [x, line[0], room, line[1]], words, alignment, VerticalAlign::Middle);
        }
    }
    let first = y + plan.head + plan.padding;
    let on = |index: usize| highlight.iter().any(|range| (range.from as usize..=range.to as usize).contains(&(index + 1)));
    for range in highlight {
        let (from, count) = (f64::from(range.from - 1), f64::from(range.to - range.from + 1));
        shape(drawing, Fill { preset: "rect", fill: &marked, stroke: &marked, stroke_width: 0.0, radius: None }, [left + 1.0, first + from * plan.pitch, block_width - 2.0, count * plan.pitch], None);
    }
    let prompts = dark && highlight.is_empty() && drawn.iter().any(|line| typed(line));
    let tone = |index: usize| if (highlight.is_empty() || on(index)) && (!prompts || typed(&drawn[index])) { ink.to_string() } else { muted.clone() };
    if *line_numbers {
        let digits = drawn.len().to_string().len();
        let numbers: Vec<String> = (1..=drawn.len()).map(|index| format!("{index:>digits$}")).collect();
        text(drawing, [left + INSET, first, plan.gutter - 14.0, plan.tall], block(&numbers, plan.size, plan.points, |_| muted.clone()), TextAlign::Left, VerticalAlign::Top);
    }
    drawing.name_next_at("code".into(), "/data/code".into());
    let room = block_width - 2.0 * INSET - plan.gutter - if plan.marker > 0.0 { plan.marker + 12.0 } else { 0.0 };
    text(drawing, [left + INSET + plan.gutter, first, room, plan.tall], block(&drawn, plan.size, plan.points, tone), TextAlign::Left, VerticalAlign::Top);
    // Each remark stands at the height of its line where the one above leaves the room; the numbers tie the two together otherwise.
    let line_center = |callout: &CodeCallout| first + (f64::from(callout.line) - 0.5) * plan.pitch;
    let mut places: Vec<f64> = Vec::new();
    if plan.remarks == Remarks::Beside {
        let mut floor = y;
        for (callout, tall) in callouts.iter().zip(&plan.notes) { let place = (line_center(callout) - tall / 2.0).max(floor); places.push(place); floor = place + tall + 10.0; }
        let mut ceiling = y + block_height;
        for (place, tall) in places.iter_mut().zip(&plan.notes).rev() { *place = place.min(ceiling - tall); ceiling = *place - 10.0; }
    } else {
        let mut next = y + block_height + 16.0;
        for tall in &plan.notes { places.push(next); next += tall + 10.0; }
    }
    let note_left = if plan.remarks == Remarks::Beside { left + block_width + GAP } else { left };
    for (index, (callout, place)) in callouts.iter().zip(&places).enumerate() {
        number(drawing, [left + block_width - INSET - plan.marker / 2.0 + 6.0, line_center(callout)], plan.marker, index + 1, HEAD, "@accent1");
        number(drawing, [note_left + plan.marker / 2.0, place + plan.notes[index] / 2.0], plan.marker, index + 1, HEAD, "@accent1");
        drawing.name_next_at(format!("callouts[{index}].text"), format!("/data/callouts/{index}/text"));
        let words = label(&callout.text, remark(plan.size), "@dk1", false);
        text(drawing, [note_left + plan.marker + 14.0, *place, plan.note_width - fit.slack(&words, plan.note_width, false)?, plan.notes[index]], words, TextAlign::Left, VerticalAlign::Middle);
    }
    Ok(Drawn { bottom: y + extent, flexible: Vec::new() })
}

/// What the block is, how long it is, and what is pointed out in it. Its text stays text on the slide, so it is not read out twice.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let PartData::Code { code, language, caption, style, highlight, callouts, .. } = &spec.data else { return Vec::new(); };
    let count = lines(code).len();
    let mut sentences = Vec::new();
    if !caption.is_empty() { sentences.push(clause(caption)); }
    let terminal = *style == CodeStyle::Terminal;
    sentences.push(if japanese {
        format!("{}{}、{count}行", if terminal { "端末の表示" } else { "コード" }, if language.is_empty() { String::new() } else { format!("（{language}）") })
    } else {
        format!("{}{}, {count} line{}", if terminal { "Terminal text" } else { "Code" }, if language.is_empty() { String::new() } else { format!(" ({language})") }, plural(count))
    });
    let ranges: Vec<String> = highlight.iter().map(|range| if range.from == range.to { range.from.to_string() } else { format!("{}-{}", range.from, range.to) }).collect();
    if !ranges.is_empty() { sentences.push(if japanese { format!("強調した行：{}", ranges.join("、")) } else { format!("Highlighted lines: {}", ranges.join(", ")) }); }
    let notes: Vec<String> = callouts.iter().map(|callout| { let note = clause(&callout.text); if japanese { format!("{}行目：{note}", callout.line) } else { format!("line {}: {note}", callout.line) } }).collect();
    if !notes.is_empty() { sentences.push(if japanese { format!("注記：{}", notes.join("、")) } else { format!("Remarks: {}", notes.join("; ")) }); }
    sentences
}
