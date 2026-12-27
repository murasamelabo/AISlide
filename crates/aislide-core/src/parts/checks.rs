use super::briefing::{label, label_on, mix, shape, text, too_small, Drawn, Fill};
use super::business::{items, single};
use super::fit::{clause, even, largest, round, share, Fit, Need, Room};
use super::marks::{answer, pale, rule, Language, Legend, Mark, CLOSE, SMALLEST};
use super::{Drawing, PartData, PartOverflow, PartSpec};
use crate::{model::{TextAlign, VerticalAlign}, Error, Result};
use serde::{Deserialize, Serialize};

/// An option that is compared. `highlight` marks the one that the slide recommends or is about; at most one column has it.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckColumn {
    #[schemars(length(min = 1, max = 24))] pub label: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub highlight: bool,
}

/// A criterion with one cell per column: `yes`, `no`, `partial` or `na` draws a mark, any other text of up to 12 characters is shown as it is.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckRow {
    #[schemars(length(min = 1, max = 48))] pub label: String,
    #[schemars(length(min = 2, max = 5), inner(length(min = 1, max = 12)))] pub cells: Vec<String>,
}

/// The words of the legend. One that is left out is written in the language of the part's own text (English or Japanese).
#[derive(Clone, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CheckWords {
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 20))] pub yes: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 20))] pub partial: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 20))] pub no: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 20))] pub na: String,
}

const SIZES: [f64; 6] = [22.0, 20.0, 18.0, 16.0, 15.0, SMALLEST];
const FOOT_GAP: f64 = 14.0;
/// The width of a mark in the legend.
const SAMPLE: f64 = 20.0;
/// A column wider than this only moves its marks away from the criteria.
const COLUMN: f64 = 250.0;
/// The greatest share of the width that the criteria take where they divide a word on less.
const WIDEST: f64 = 0.5;

struct Data<'a> { columns: &'a [CheckColumn], rows: &'a [CheckRow], corner: &'a str, legend: bool, note: &'a str, words: CheckWords, language: Language }

impl<'a> Data<'a> {
    fn of(spec: &'a PartSpec) -> Result<Self> {
        let PartData::Checks { columns, rows, corner_label, legend, note, words } = &spec.data else { return Err(Error::Invalid("checks data".into())); };
        Ok(Self { columns, rows, corner: corner_label, legend: legend.unwrap_or(true), note, words: words.clone().unwrap_or_default(), language: Language::of(spec) })
    }

    fn word(&self, mark: Mark) -> &str {
        match mark {
            Mark::Tick => self.language.word(&self.words.yes, "Yes", "対応"),
            Mark::Half => self.language.word(&self.words.partial, "Partly", "一部対応"),
            Mark::Cross => self.language.word(&self.words.no, "No", "非対応"),
            _ => self.language.word(&self.words.na, "Not applicable", "対象外"),
        }
    }

    /// The marks that the cells use, in the order of the legend.
    fn marks(&self) -> Vec<Mark> { [Mark::Tick, Mark::Half, Mark::Cross, Mark::Dash].into_iter().filter(|mark| self.rows.iter().flat_map(|row| &row.cells).any(|cell| mark_of(cell) == Some(*mark))).collect() }
}

fn mark_of(cell: &str) -> Option<Mark> { match cell { "yes" => Some(Mark::Tick), "partial" => Some(Mark::Half), "no" => Some(Mark::Cross), "na" => Some(Mark::Dash), _ => None } }

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::Checks { columns, rows, corner_label, note, words, .. } = data else { return Ok(()); };
    items(columns.len(), 2, 5, "checks columns")?;
    items(rows.len(), 2, 8, "checks rows")?;
    for (index, column) in columns.iter().enumerate() { single(&column.label, 24, &format!("checks columns[{index}].label"), true)?; }
    if columns.iter().filter(|column| column.highlight).count() > 1 { return Err(Error::Invalid("checks allow highlight on one column, the option that the slide is about".into())); }
    for (index, row) in rows.iter().enumerate() {
        single(&row.label, 48, &format!("checks rows[{index}].label"), true)?;
        if row.cells.len() != columns.len() { return Err(Error::Invalid(format!("checks rows[{index}].cells must have one cell per column: {} given for {} columns", row.cells.len(), columns.len()))); }
        for (column, cell) in row.cells.iter().enumerate() {
            let name = format!("checks rows[{index}].cells[{column}]");
            single(cell, 12, &name, true)?;
            // A mark that is written almost right would be shown as a word and read as a mistake on the slide.
            if mark_of(cell).is_none() && mark_of(&cell.trim().to_lowercase().replace("n/a", "na")).is_some() { return Err(Error::Invalid(format!("{name} \"{cell}\": write yes, no, partial or na in lower case for a mark"))); }
        }
    }
    single(corner_label, 24, "checks corner_label", false)?;
    single(note, 120, "checks note", false)?;
    if let Some(words) = words { for (value, name) in [(&words.yes, "yes"), (&words.partial, "partial"), (&words.no, "no"), (&words.na, "na")] { single(value, 20, &format!("checks words.{name}"), false)?; } }
    Ok(())
}

struct Plan { size: f64, head: f64, head_height: f64, label_width: f64, column: f64, rows: Vec<f64>, mark: f64, legend: Option<Legend>, note: f64, foot: f64 }

fn head_size(size: f64) -> f64 { (size - 2.0).max(SMALLEST) }

fn mark_size(fit: &Fit, size: f64) -> f64 { fit.marker((fit.size(size) * 1.35).clamp(20.0, 34.0)) }

/// What follows from the width of the criteria. `names` counts what is broken in the labels of the options, `poor` in the criteria.
struct Split { label_width: f64, column: f64, head_height: f64, rows: Vec<f64>, names: usize, poor: usize, refusals: Vec<PartOverflow> }

fn split(spec: &PartSpec, data: &Data, width: f64, label_width: f64, fit: &Fit, size: f64) -> Result<Split> {
    let head = head_size(size);
    let label_width = round(label_width);
    let column = (width - label_width) / data.columns.len() as f64;
    let (room, words) = (column - 2.0 * 10.0, label_width - 20.0);
    let corner = label(data.corner, head, "@dk1", true);
    let mut split = Split { label_width, column, head_height: fit.height(&corner, words)?, rows: Vec::new(), names: 0, poor: fit.poor(&corner, words, false)?, refusals: Vec::new() };
    for (index, entry) in data.columns.iter().enumerate() {
        let name = label(&entry.label, head, "@dk1", true);
        split.names += usize::from(fit.breaks(&entry.label, head, true, room)?) + fit.poor(&name, room, true)?;
        let tall = fit.height(&name, room)?.min(2.0 * fit.line(head, true)? + 1.0);
        let place = Room { what: "column label", pointer: format!("/data/columns/{index}/label"), size: head, bold: true, width: room, height: tall, advice: "shorten it, compare fewer options, enlarge the part frame" };
        split.refusals.extend(fit.check(spec, &place, &entry.label)?);
        split.head_height = split.head_height.max(tall);
    }
    split.head_height += 20.0;
    let least = fit.line(size, false)?.max(mark_size(fit, size));
    let air = (size * 0.3).max(6.0);
    for (index, row) in data.rows.iter().enumerate() {
        let name = label(&row.label, size, "@dk1", false);
        let tall = fit.height(&name, words)?;
        split.poor += fit.poor(&name, words, false)?;
        let place = Room { what: "row label", pointer: format!("/data/rows/{index}/label"), size, bold: false, width: words, height: tall, advice: "shorten it, enlarge the part frame" };
        split.refusals.extend(fit.check(spec, &place, &row.label)?);
        for (cell, value) in row.cells.iter().enumerate().filter(|(_, value)| mark_of(value).is_none()) {
            let place = Room { what: "cell text", pointer: format!("/data/rows/{index}/cells/{cell}"), size: head, bold: true, width: room, height: fit.line(head, true)?, advice: "shorten it, use a mark, compare fewer options" };
            split.refusals.extend(fit.check(spec, &place, value)?);
        }
        split.rows.push(round(tall.max(least) + 2.0 * air));
    }
    Ok(split)
}

fn plan(spec: &PartSpec, data: &Data, width: f64, height: f64, fit: &Fit, size: f64) -> Result<(Plan, Need)> {
    let count = data.columns.len() as f64;
    let head = head_size(size);
    let names = fit.widest(data.rows.iter().map(|row| row.label.as_str()), size, false)?.max(fit.width(data.corner, head, true)?) + 20.0;
    // The criteria take what their longest name needs; the columns share the rest, and what they do not need goes back to the names. Where
    // the label of a column would break, the names give way: they are the longer texts and have places to break at.
    let heads = fit.widest(data.columns.iter().map(|column| column.label.as_str()), head, true)? + 20.0;
    let names = names.clamp(width * 0.24, width * 0.44).min((width - count * heads).max(width * 0.24));
    let mut chosen = split(spec, data, width, names.max(width - count * COLUMN), fit, size)?;
    // A criterion that divides a word takes more of the width, a character at a time, as long as no label of an option loses by it.
    let mut wider = chosen.label_width + size;
    while chosen.poor > 0 && chosen.refusals.is_empty() && wider <= width * WIDEST {
        let tried = split(spec, data, width, wider, fit, size)?;
        if tried.refusals.is_empty() && tried.names <= chosen.names && tried.poor < chosen.poor { chosen = tried; }
        wider += size;
    }
    let Split { label_width, column, head_height, rows, names, poor, refusals } = chosen;
    let marks = data.marks();
    let legend = if data.legend && !marks.is_empty() { Some(Legend::plan(fit, &marks.iter().map(|mark| (data.word(*mark), SAMPLE)).collect::<Vec<_>>(), SAMPLE, SMALLEST, width)?) } else { None };
    // The note follows the legend on its line where both fit, otherwise it takes lines of its own.
    let beside = legend.as_ref().map_or(0.0, |legend| legend.width + 32.0);
    let note = if data.note.is_empty() { 0.0 } else if beside + fit.width(data.note, SMALLEST, false)? <= width { -fit.line(SMALLEST, false)? } else { fit.height(&label(data.note, SMALLEST, "@dk2", false), width)? };
    let mut foot = legend.as_ref().map_or(0.0, |legend| legend.height() + FOOT_GAP);
    if note > 0.0 { foot += note + if legend.is_some() { 4.0 } else { FOOT_GAP }; } else if note < 0.0 { foot = f64::max(foot, FOOT_GAP - note); }
    let foot = foot.max(CLOSE);
    let need = Need { height: rows.iter().sum(), available: height - head_height - foot, broken: names + poor, size, refusals };
    Ok((Plan { size, head, head_height, label_width, column, rows, mark: mark_size(fit, size), legend, note, foot }, need))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let data = Data::of(spec)?;
    let (plan, mut need) = largest(&SIZES, |size| plan(spec, &data, width, height, fit, size))?;
    if need.refusals.is_empty() && !need.fits() {
        let fits = plan.rows.iter().scan(0.0, |total, row| { *total += row; Some(*total) }).take_while(|total| *total <= need.available + 0.01).count();
        need.refusals.push(fit.too_many(spec, "rows", "row", plan.size, [fits, plan.rows.len()], [need.height, need.available], "leave out the note or the legend, split the comparison across slides"));
    }
    Ok(need.refusals)
}

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let data = Data::of(spec)?;
    let (plan, need) = largest(&SIZES, |size| plan(spec, &data, width, height, fit, size))?;
    if !need.fits() { return Err(too_small("rows of the check matrix")); }
    let needs = even(&plan.rows, need.available);
    let limit = (plan.size * 3.4).max(56.0);
    let heights = share(&needs, &needs.iter().map(|need| need.max(limit)).collect::<Vec<_>>(), need.available);
    let body = top + plan.head_height;
    let bottom = body + heights.iter().sum::<f64>();
    let column = |index: usize| left + plan.label_width + index as f64 * plan.column;
    let ground = pale(theme);
    let muted = mix("@dk2", theme, 0.12);
    let highlighted = data.columns.iter().position(|column| column.highlight);
    if let Some(index) = highlighted {
        shape(drawing, Fill { stroke_width: 0.0, ..Fill::solid("rect", &ground) }, [column(index), body, plan.column, bottom - body], None);
        shape(drawing, Fill { stroke_width: 0.0, ..Fill::solid("rect", "@accent1") }, [column(index), top, plan.column, plan.head_height], None);
    }
    if !data.corner.is_empty() {
        drawing.name_next_at("corner_label".into(), "/data/corner_label".into());
        let (name, room) = (label(data.corner, plan.head, "@dk2", true), plan.label_width - 20.0);
        text(drawing, [left, top + 10.0, room - fit.slack(&name, room, false)?, plan.head_height - 20.0], name, TextAlign::Left, VerticalAlign::Bottom);
    }
    for (index, entry) in data.columns.iter().enumerate() {
        let on = highlighted == Some(index);
        drawing.name_next_at(format!("columns[{index}].label"), format!("/data/columns/{index}/label"));
        let name = label_on(drawing, if on { "@accent1" } else { "@lt1" }, &entry.label, plan.head, if on { crate::preset_stages::ink(theme) } else { "@dk1" }, true);
        let slack = fit.slack(&name, plan.column - 20.0, true)?;
        text(drawing, [column(index) + 10.0 + slack / 2.0, top + 10.0, plan.column - 20.0 - slack, plan.head_height - 20.0], name, TextAlign::Center, VerticalAlign::Bottom);
    }
    rule(drawing, left, body, width, true, theme);
    let mut y = body;
    for (index, (row, tall)) in data.rows.iter().zip(&heights).enumerate() {
        drawing.name_next_at(format!("rows[{index}].label"), format!("/data/rows/{index}/label"));
        let name = label(&row.label, plan.size, "@dk1", false);
        let room = plan.label_width - 20.0;
        text(drawing, [left, y, room - fit.slack(&name, room, false)?, *tall], name, TextAlign::Left, VerticalAlign::Middle);
        for (cell, value) in row.cells.iter().enumerate() {
            let on = highlighted == Some(cell);
            // Where one option is highlighted its marks alone have the accent; without one every mark has it.
            let color = if on || highlighted.is_none() { "@accent1" } else { "@dk2" };
            let center = [column(cell) + plan.column / 2.0, y + tall / 2.0];
            match mark_of(value) {
                Some(mark) => answer(drawing, mark, center, plan.mark, color, &muted),
                None => {
                    drawing.name_next_at(format!("rows[{index}].cells[{cell}]"), format!("/data/rows/{index}/cells/{cell}"));
                    text(drawing, [column(cell) + 10.0, y, plan.column - 20.0, *tall], label(value, plan.head, "@dk1", on), TextAlign::Center, VerticalAlign::Middle);
                }
            }
        }
        y += tall;
        rule(drawing, left, y, width, false, theme);
    }
    let mut end = bottom;
    if let Some(legend) = &plan.legend {
        let marks = data.marks();
        let color = if highlighted.is_some() { "@dk2" } else { "@accent1" };
        legend.draw(drawing, left, bottom + FOOT_GAP, |drawing, index, center| answer(drawing, marks[index], center, SAMPLE, color, &muted));
        end = bottom + FOOT_GAP + legend.height();
    }
    if plan.note != 0.0 {
        let beside = plan.note < 0.0;
        let start = if beside { plan.legend.as_ref().map_or(0.0, |legend| legend.width + 32.0) } else { 0.0 };
        let tall = plan.note.abs();
        let y = if beside { bottom + plan.foot - tall } else { end + if plan.legend.is_some() { 4.0 } else { FOOT_GAP } };
        drawing.name_next_at("note".into(), "/data/note".into());
        let (words, room) = (label(data.note, SMALLEST, "@dk2", false), width - start);
        text(drawing, [left + start, y, room - fit.slack(&words, room, false)?, tall], words, if start > 0.0 { TextAlign::Right } else { TextAlign::Left }, VerticalAlign::Middle);
        end = end.max(y + tall);
    }
    Ok(Drawn { bottom: end, flexible: Vec::new() })
}

/// The rows with what their columns hold, in the form that every matrix has, then the highlighted column and the note.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let Ok(data) = Data::of(spec) else { return Vec::new(); };
    let mut sentences: Vec<String> = data.rows.iter().enumerate().map(|(index, row)| {
        let cells: Vec<String> = data.columns.iter().zip(&row.cells).map(|(column, cell)| format!("{} = {}", column.label, mark_of(cell).map_or(cell.as_str(), |mark| data.word(mark)))).collect();
        let head = match (index, japanese) { (0, true) => "行と列：", (0, false) => "Rows and columns: ", _ => "" };
        format!("{head}{}{}{}", row.label, if japanese { "：" } else { ": " }, cells.join(if japanese { "、" } else { "; " }))
    }).collect();
    if let Some(column) = data.columns.iter().find(|column| column.highlight) { sentences.push(if japanese { format!("強調した列：{}", column.label) } else { format!("Highlighted column: {}", column.label) }); }
    if !data.note.is_empty() { sentences.push(clause(data.note)); }
    sentences
}
