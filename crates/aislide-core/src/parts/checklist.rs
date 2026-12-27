use super::briefing::{field, label, mix, shape, text, too_small, Drawn, Fill, Rich};
use super::business::{items, single};
use super::fit::{below_title, clause, even, largest, round, share, Fit, Need, Room};
use super::marks::{glyph, rule, Language, Legend, Mark, ALERT, CHIP, CLOSE, SMALLEST};
use super::{signals::good, Drawing, PartData, PartOverflow, PartSpec};
use crate::{model::{TextAlign, VerticalAlign}, Error, Result};
use serde::{Deserialize, Serialize};

/// `open` (the default), `done`, `blocked`, or `na` for an item that does not apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChecklistStatus { #[default] Open, Done, Blocked, Na }

fn open(status: &ChecklistStatus) -> bool { *status == ChecklistStatus::Open }

/// `due` is a day (`2027-05-15`), which is shown in the language of the part's text, or any short text such as `Week 3`.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChecklistItem {
    #[schemars(length(min = 1, max = 60))] pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 100))] pub detail: String,
    #[serde(default, skip_serializing_if = "open")] pub status: ChecklistStatus,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub owner: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 12))] pub due: String,
}

/// The words of the legend and of the two columns on the right. One that is left out is written in the language of the part's own text.
#[derive(Clone, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ChecklistWords {
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 20))] pub done: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 20))] pub open: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 20))] pub blocked: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 20))] pub na: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 12))] pub owner: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 12))] pub due: String,
}

/// Text sizes to try, from the largest: the name of an item and its explanation.
const SIZES: [[f64; 2]; 7] = [[26.0, 19.0], [22.0, 17.0], [20.0, 16.0], [18.0, 15.0], [17.0, SMALLEST], [16.0, SMALLEST], [15.0, SMALLEST]];
const HEAD: f64 = 15.0;
const COLUMN_GAP: f64 = 28.0;
/// The shares of the width that the columns of the owner and of the day take, each with the gap on its left, where the texts leave them
/// free. At their least width the two would stand close to each other and far from the names they belong to.
const SHARES: [f64; 2] = [0.22, 0.18];
const FOOT_GAP: f64 = 14.0;
/// The width of a box in the legend.
const SAMPLE: f64 = 20.0;

struct Data<'a> { items: &'a [ChecklistItem], legend: bool, words: ChecklistWords, language: Language }

impl<'a> Data<'a> {
    fn of(spec: &'a PartSpec) -> Result<Self> {
        let PartData::Checklist { items, legend, words } = &spec.data else { return Err(Error::Invalid("checklist data".into())); };
        Ok(Self { items, legend: legend.unwrap_or(true), words: words.clone().unwrap_or_default(), language: Language::of(spec) })
    }

    fn status(&self, status: ChecklistStatus) -> &str {
        match status {
            ChecklistStatus::Done => self.language.word(&self.words.done, "Done", "完了"),
            ChecklistStatus::Open => self.language.word(&self.words.open, "Open", "未完了"),
            ChecklistStatus::Blocked => self.language.word(&self.words.blocked, "Blocked", "停止中"),
            ChecklistStatus::Na => self.language.word(&self.words.na, "Not applicable", "対象外"),
        }
    }

    fn statuses(&self) -> Vec<ChecklistStatus> { [ChecklistStatus::Done, ChecklistStatus::Open, ChecklistStatus::Blocked, ChecklistStatus::Na].into_iter().filter(|status| self.items.iter().any(|item| item.status == *status)).collect() }
    fn due(&self, item: &ChecklistItem) -> String { super::dates::shown(&item.due, self.language, false) }
    fn heads(&self) -> [&str; 2] { [self.language.word(&self.words.owner, "Owner", "担当"), self.language.word(&self.words.due, "Due", "期限")] }
}

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::Checklist { items: entries, words, .. } = data else { return Ok(()); };
    items(entries.len(), 2, 8, "checklist items")?;
    for (index, item) in entries.iter().enumerate() {
        single(&item.label, 60, &format!("checklist items[{index}].label"), true)?;
        field(&item.detail, 100, &format!("checklist items[{index}].detail"), false)?;
        single(&item.owner, 16, &format!("checklist items[{index}].owner"), false)?;
        single(&item.due, 12, &format!("checklist items[{index}].due"), false)?;
    }
    if let Some(words) = words {
        for (value, name, limit) in [(&words.done, "done", 20), (&words.open, "open", 20), (&words.blocked, "blocked", 20), (&words.na, "na", 20), (&words.owner, "owner", 12), (&words.due, "due", 12)] { single(value, limit, &format!("checklist words.{name}"), false)?; }
    }
    Ok(())
}

/// The box of a status in a square of `size` around `center`: filled with a tick, empty, filled with a cross, or pale with a dash.
fn status_box(drawing: &mut Drawing, status: ChecklistStatus, center: [f64; 2], size: f64, fit: &Fit) {
    let (muted, done) = (mix("@dk2", fit.theme(), 0.12), good(fit.theme()));
    let (fill, stroke, mark) = match status {
        ChecklistStatus::Done => (done, done, Some((Mark::Tick, "@lt1"))),
        ChecklistStatus::Open => ("@lt1", muted.as_str(), None),
        ChecklistStatus::Blocked => (ALERT, ALERT, Some((Mark::Cross, "@lt1"))),
        ChecklistStatus::Na => ("@lt1", muted.as_str(), Some((Mark::Dash, muted.as_str()))),
    };
    shape(drawing, Fill { preset: "roundRect", fill, stroke, stroke_width: 2.0, radius: Some(CHIP) }, [center[0] - size / 2.0 + 1.0, center[1] - size / 2.0 + 1.0, size - 2.0, size - 2.0], None);
    if let Some((mark, color)) = mark { glyph(drawing, mark, center, size * 0.64, color); }
}

struct Plan { sizes: [f64; 2], sign: f64, room: f64, owner: f64, due: f64, head: f64, rows: Vec<f64>, legend: Option<Legend> }

fn content(item: &ChecklistItem, sizes: [f64; 2]) -> Vec<crate::rich_text::RichParagraph> {
    // What is settled steps back, so that the eye goes to what is still to do.
    let settled = matches!(item.status, ChecklistStatus::Done | ChecklistStatus::Na);
    Rich::default().add(&item.label, sizes[0], if settled { "@dk2" } else { "@dk1" }, !settled, 100).add(&item.detail, sizes[1], "@dk2", false, 0).finish()
}

fn plan(spec: &PartSpec, data: &Data, width: f64, height: f64, fit: &Fit, sizes: [f64; 2]) -> Result<(Plan, Need)> {
    let (mut refusals, mut broken) = (Vec::new(), 0);
    let side = sizes[1] + 1.0;
    let [owner_head, due_head] = data.heads();
    let dues: Vec<String> = data.items.iter().map(|item| data.due(item)).collect();
    let column = |values: Vec<&str>, head: &str, share: f64| -> Result<f64> {
        if values.iter().all(|value| value.is_empty()) { return Ok(0.0); }
        Ok(fit.widest(values, side, false)?.max(fit.width(head, HEAD, true)?).min(width * share))
    };
    let owner = column(data.items.iter().map(|item| item.owner.as_str()).collect(), owner_head, 0.24)?;
    let due = column(dues.iter().map(String::as_str).collect(), due_head, 0.2)?;
    let sign = fit.marker((fit.size(sizes[0]) * 1.3).clamp(20.0, 32.0));
    let taken = |columns: [f64; 2]| columns.into_iter().filter(|column| *column > 0.0).map(|column| column + COLUMN_GAP).sum::<f64>();
    let words = width - sign - 16.0;
    let longest = fit.widest(data.items.iter().map(|item| item.label.as_str()), sizes[0], true)?.max(fit.widest(data.items.iter().flat_map(|item| item.detail.lines()), sizes[1], false)?);
    let more = [(owner, SHARES[0]), (due, SHARES[1])].map(|(column, share)| if column > 0.0 { (width * share - COLUMN_GAP - column).max(0.0) } else { 0.0 });
    let part = ((words - taken([owner, due]) - longest) / (more[0] + more[1]).max(1.0)).clamp(0.0, 1.0);
    let (owner, due) = (round(owner + part * more[0]), round(due + part * more[1]));
    let taken = taken([owner, due]);
    let room = words - taken;
    if room < 140.0 { return Err(too_small("the checklist items")); }
    let head = if taken > 0.0 { fit.line(HEAD, true)? + 8.0 } else { 0.0 };
    let air = (sizes[0] * 0.36).max(6.0);
    let mut rows = Vec::new();
    for (index, item) in data.items.iter().enumerate() {
        let words = content(item, sizes);
        let tall = fit.height(&words, room)?;
        broken += fit.poor(&words, room, false)?;
        for (value, name, size, bold, place_width, place_height) in [(item.label.as_str(), "label", sizes[0], true, room, tall), (item.detail.as_str(), "detail", sizes[1], false, room, tall), (item.owner.as_str(), "owner", side, false, owner, fit.line(side, false)? * 2.0 + 1.0), (dues[index].as_str(), "due", side, false, due, fit.line(side, false)?)] {
            let place = Room { what: "item text", pointer: format!("/data/items/{index}/{name}"), size, bold, width: place_width, height: place_height, advice: "shorten it, enlarge the part frame" };
            refusals.extend(fit.check(spec, &place, value)?);
        }
        let name = label(&item.owner, side, "@dk1", false);
        let owner_height = if item.owner.is_empty() { 0.0 } else { broken += fit.poor(&name, owner, false)?; fit.height(&name, owner)? };
        rows.push(round(tall.max(sign).max(owner_height) + 2.0 * air));
    }
    let statuses = data.statuses();
    let legend = if data.legend && statuses.iter().any(|status| *status != ChecklistStatus::Open) { Some(Legend::plan(fit, &statuses.iter().map(|status| (data.status(*status), SAMPLE)).collect::<Vec<_>>(), SAMPLE, SMALLEST, width)?) } else { None };
    let foot = legend.as_ref().map_or(CLOSE, |legend| legend.height() + FOOT_GAP);
    let need = Need { height: rows.iter().sum(), available: height - head - foot, broken, size: sizes[0], refusals };
    Ok((Plan { sizes, sign, room, owner, due, head, rows, legend }, need))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let data = Data::of(spec)?;
    let (plan, mut need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, &data, width, height, fit, sizes))?;
    if need.refusals.is_empty() && !need.fits() {
        let fits = plan.rows.iter().scan(0.0, |total, row| { *total += row; Some(*total) }).take_while(|total| *total <= need.available + 0.01).count();
        need.refusals.push(fit.too_many(spec, "items", "item", plan.sizes[0], [fits, plan.rows.len()], [need.height, need.available], "shorten or leave out the details, split the list across slides"));
    }
    Ok(need.refusals)
}

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let data = Data::of(spec)?;
    let (plan, need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, &data, width, height, fit, sizes))?;
    if !need.fits() { return Err(too_small("the checklist items")); }
    let needs = even(&plan.rows, need.available);
    let rows = share(&needs, &needs.iter().map(|need| need.max(plan.sizes[0] * 3.8)).collect::<Vec<_>>(), need.available);
    let due_left = left + width - plan.due;
    let owner_left = if plan.due > 0.0 { due_left - COLUMN_GAP } else { left + width } - plan.owner;
    let side = plan.sizes[1] + 1.0;
    let mut y = top + plan.head;
    if plan.head > 0.0 {
        for (word, x, column) in [(data.heads()[0], owner_left, plan.owner), (data.heads()[1], due_left, plan.due)] {
            if column > 0.0 { text(drawing, [x, top, column, plan.head - 8.0], label(word, HEAD, "@dk2", true), TextAlign::Left, VerticalAlign::Middle); }
        }
        rule(drawing, left, y, width, true, theme);
    }
    for (index, (item, tall)) in data.items.iter().zip(&rows).enumerate() {
        status_box(drawing, item.status, [left + plan.sign / 2.0, y + tall / 2.0], plan.sign, fit);
        drawing.name_next_at(format!("items[{index}]"), format!("/data/items/{index}"));
        let words = content(item, plan.sizes);
        text(drawing, [left + plan.sign + 16.0, y, plan.room - fit.slack(&words, plan.room, false)?, *tall], words, TextAlign::Left, VerticalAlign::Middle);
        let settled = matches!(item.status, ChecklistStatus::Done | ChecklistStatus::Na);
        for (value, name, x, column) in [(item.owner.clone(), "owner", owner_left, plan.owner), (data.due(item), "due", due_left, plan.due)] {
            if value.is_empty() { continue; }
            drawing.name_next_at(format!("items[{index}].{name}"), format!("/data/items/{index}/{name}"));
            let words = label(&value, side, if settled { "@dk2" } else { "@dk1" }, false);
            text(drawing, [x, y, column - fit.slack(&words, column, false)?, *tall], words, TextAlign::Left, VerticalAlign::Middle);
        }
        y += tall;
        rule(drawing, left, y, width, false, theme);
    }
    if let Some(legend) = &plan.legend {
        let statuses = data.statuses();
        legend.draw(drawing, left, y + FOOT_GAP, |drawing, index, center| status_box(drawing, statuses[index], center, SAMPLE, fit));
        y += FOOT_GAP + legend.height();
    }
    Ok(Drawn { bottom: y, flexible: Vec::new() })
}

/// The items under their status, each with who does it and until when.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let Ok(data) = Data::of(spec) else { return Vec::new(); };
    data.statuses().into_iter().map(|status| {
        let entries: Vec<String> = data.items.iter().filter(|item| item.status == status).map(|item| {
            let facts: Vec<String> = [item.owner.clone(), item.due.clone(), clause(&item.detail)].into_iter().filter(|fact| !fact.is_empty()).collect();
            if facts.is_empty() { item.label.clone() } else if japanese { format!("{}（{}）", item.label, facts.join("、")) } else { format!("{} ({})", item.label, facts.join(", ")) }
        }).collect();
        format!("{}{}{}", data.status(status), if japanese { "：" } else { ": " }, entries.join(if japanese { "、" } else { "; " }))
    }).collect()
}
