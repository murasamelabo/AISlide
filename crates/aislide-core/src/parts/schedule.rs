use super::briefing::{label, label_on, mix, shape, text, too_small, Drawn, Fill, Rich};
use super::business::{items, single};
use super::dates::{Day, ScheduleScale};
use super::fit::{below_title, largest, round, share, Fit, Need, Room};
use super::marks::{glyph, hairline, line, pale, quiet, rule, Language, Legend, Mark, ALERT, CHIP, CLOSE, SMALLEST};
use super::{signals::good, Drawing, PartData, PartOverflow, PartSpec};
use crate::{model::{TextAlign, VerticalAlign}, Error, Result};
use serde::{Deserialize, Serialize};

/// What stands of a task: `planned` (the default), `active`, `done` or `late`. Each has a bar of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleStatus { #[default] Planned, Active, Done, Late }

fn planned(status: &ScheduleStatus) -> bool { *status == ScheduleStatus::Planned }

/// `start` and `end` are the first and the last day of the task (`YYYY-MM-DD`). Tasks with the same `group` stand together under that
/// heading; tasks without one come first. `progress` is the share that is done, from 0 to 1, of an `active` or a `late` task.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleTask {
    #[schemars(length(min = 1, max = 40))] pub label: String,
    #[schemars(regex(pattern = r"^\d{4}-\d{2}-\d{2}$"))] pub start: String,
    #[schemars(regex(pattern = r"^\d{4}-\d{2}-\d{2}$"))] pub end: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 32))] pub group: String,
    #[serde(default, skip_serializing_if = "planned")] pub status: ScheduleStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(range(min = 0, max = 1))] pub progress: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 12))] pub owner: String,
}

/// A date that must not move. `task` is the label of a task: the milestone then stands in the row of that task, otherwise in a row above
/// all tasks.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleMilestone {
    #[schemars(length(min = 1, max = 24))] pub label: String,
    #[schemars(regex(pattern = r"^\d{4}-\d{2}-\d{2}$"))] pub date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 40))] pub task: String,
}

/// The words that a schedule adds itself. One that is left out is written in the language of the part's own text (English or Japanese).
#[derive(Clone, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ScheduleWords {
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub planned: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub active: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub done: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub late: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub today: String,
    #[serde(skip_serializing_if = "String::is_empty")] #[schemars(length(max = 16))] pub milestones: String,
}

/// More columns than this leave no room for their labels.
const MAX_COLUMNS: usize = 24;
/// Without a `scale`, the shortest period that gives at most this many columns.
const COLUMNS: usize = 14;
const MAX_GROUPS: usize = 4;
const HEAD: f64 = 15.0;
const DIAMOND: f64 = 20.0;
const SAMPLE: f64 = 30.0;
const SAMPLE_HEIGHT: f64 = 14.0;

/// What a drawing tries, from the most comfortable: the size of the names, whether the dates of a task stand below its name (otherwise the
/// bar alone shows them), and whether rows and head take only the height they need.
#[derive(Clone, Copy)]
struct Fitting { size: f64, meta: bool, tight: bool }

const fn fitting(size: f64, meta: bool, tight: bool) -> Fitting { Fitting { size, meta, tight } }

const FITTINGS: [Fitting; 11] = [
    fitting(22.0, true, false), fitting(20.0, true, false), fitting(18.0, true, false), fitting(16.0, true, false), fitting(18.0, false, false), fitting(16.0, false, false),
    fitting(16.0, false, true), fitting(15.0, false, false), fitting(15.0, false, true), fitting(SMALLEST, false, false), fitting(SMALLEST, false, true),
];

struct Data<'a> {
    tasks: &'a [ScheduleTask], milestones: &'a [ScheduleMilestone], today: &'a str, legend: bool, words: ScheduleWords, language: Language,
    /// Whether the schedule is longer than a year. A date without its year could be two days then.
    long: bool,
}

impl<'a> Data<'a> {
    fn of(spec: &'a PartSpec) -> Option<Self> {
        let PartData::Schedule { tasks, milestones, today, legend, words, .. } = &spec.data else { return None; };
        let long = Axis::of(&spec.data).is_ok_and(|axis| axis.end.0 - axis.starts[0].0 > 366);
        Some(Self { tasks, milestones, today, legend: legend.unwrap_or(true), words: words.clone().unwrap_or_default(), language: Language::of(spec), long })
    }

    fn status(&self, status: ScheduleStatus) -> &str {
        match status {
            ScheduleStatus::Planned => self.language.word(&self.words.planned, "Planned", "予定"),
            ScheduleStatus::Active => self.language.word(&self.words.active, "In progress", "進行中"),
            ScheduleStatus::Done => self.language.word(&self.words.done, "Done", "完了"),
            ScheduleStatus::Late => self.language.word(&self.words.late, "Late", "遅延"),
        }
    }

    /// The groups in the order of their first task, each with its tasks; the tasks without a group come first.
    fn groups(&self) -> Vec<(&'a str, Vec<usize>)> {
        let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
        for (index, task) in self.tasks.iter().enumerate() {
            match groups.iter_mut().find(|group| group.0 == task.group) { Some(group) => group.1.push(index), None => groups.push((&task.group, vec![index])) }
        }
        groups.sort_by_key(|group| !group.0.is_empty());
        groups
    }

    fn date(&self, value: &str) -> String { super::dates::shown(value, self.language, self.long) }

    fn dates(&self, task: &ScheduleTask) -> String {
        if task.start == task.end { return self.date(&task.start); }
        // A year that both dates have is said once: before the first one in Japanese, behind the second one in English.
        let both = self.long && task.start.get(..4) != task.end.get(..4);
        let show = |value: &str, year: bool| super::dates::shown(value, self.language, year);
        if self.language == Language::Japanese { format!("{}～{}", show(&task.start, self.long), show(&task.end, both)) } else { format!("{} – {}", show(&task.start, both), show(&task.end, self.long)) }
    }

    /// The lines below the name of a task: its dates and who does it, on one line where `joined`.
    fn meta(&self, task: &ScheduleTask, joined: bool) -> Vec<String> {
        if task.owner.is_empty() { vec![self.dates(task)] }
        else if joined { vec![format!("{}{}{}", self.dates(task), if self.language == Language::Japanese { "・" } else { " · " }, task.owner)] }
        else { vec![self.dates(task), task.owner.clone()] }
    }
}

fn day(value: &str, name: &str) -> Result<Day> { Day::parse(value).ok_or_else(|| Error::Invalid(format!("{name} must be a calendar day written YYYY-MM-DD; got \"{}\"", value.chars().take(40).collect::<String>()))) }

/// The columns of a schedule: the first day of each period, and the first day after the last one.
struct Axis { scale: ScheduleScale, starts: Vec<Day>, end: Day }

impl Axis {
    fn over(first: Day, last: Day, scale: ScheduleScale) -> Self {
        let mut starts = vec![first.period(scale)];
        loop {
            let next = starts[starts.len() - 1].next(scale);
            // One column more than a schedule can have is enough to refuse it.
            if next > last || starts.len() > 4096 { return Self { scale, starts, end: next }; }
            starts.push(next);
        }
    }

    fn of(data: &PartData) -> Result<Self> {
        let PartData::Schedule { start, end, scale, tasks, milestones, .. } = data else { return Err(Error::Invalid("schedule data".into())); };
        let mut days = Vec::new();
        for task in tasks { days.push(day(&task.start, "schedule task start")?); days.push(day(&task.end, "schedule task end")?); }
        for milestone in milestones { days.push(day(&milestone.date, "schedule milestone date")?); }
        let first = if start.is_empty() { days.iter().copied().min() } else { Some(day(start, "schedule start")?) }.ok_or_else(|| Error::Invalid("schedule tasks are required".into()))?;
        let last = if end.is_empty() { days.iter().copied().max() } else { Some(day(end, "schedule end")?) }.unwrap_or(first);
        if last < first { return Err(Error::Invalid("schedule end must not be before its start".into())); }
        if let Some(scale) = scale { return Ok(Self::over(first, last, *scale)); }
        let [week, month, quarter] = [ScheduleScale::Week, ScheduleScale::Month, ScheduleScale::Quarter].map(|scale| Self::over(first, last, scale));
        Ok(if week.starts.len() <= COLUMNS { week } else if month.starts.len() <= COLUMNS { month } else { quarter })
    }

    /// The label of a column below the longer period that it belongs to.
    fn label(&self, start: Day, language: Language) -> String {
        match self.scale {
            ScheduleScale::Week => start.civil().2.to_string(),
            ScheduleScale::Month => start.show_month(language, false),
            // A quarter is named by its months: `Q1` is April to June in one organization and January to March in the next.
            ScheduleScale::Quarter => {
                let last = Day(start.next(ScheduleScale::Quarter).0 - 1);
                if language == Language::Japanese { format!("{}～{}月", start.civil().1, last.civil().1) } else { format!("{}–{}", start.show_month(language, false), last.show_month(language, false)) }
            }
        }
    }

    fn parent(&self, start: Day) -> (i64, i64) { let (year, month, _) = start.civil(); (year, if self.scale == ScheduleScale::Week { month } else { 0 }) }

    fn parent_label(&self, start: Day, language: Language, with_year: bool) -> String { if self.scale == ScheduleScale::Week { start.show_month(language, with_year) } else { start.show_year(language) } }

    /// The label of a column in a head of one line, and whether it names the longer period too: the first column does, and each one that
    /// starts another period.
    fn whole_label(&self, index: usize, language: Language) -> (String, bool) {
        let start = self.starts[index];
        let named = index == 0 || self.parent(start) != self.parent(self.starts[index - 1]);
        if !named { return (self.label(start, language), false); }
        let with_year = index == 0 || start.civil().0 != self.starts[index - 1].civil().0;
        let label = match self.scale {
            ScheduleScale::Week => start.show(language, with_year),
            ScheduleScale::Month => start.show_month(language, true),
            ScheduleScale::Quarter if language == Language::Japanese => format!("{}{}", start.show_year(language), self.label(start, language)),
            ScheduleScale::Quarter => format!("{} {}", self.label(start, language), start.show_year(language)),
        };
        (label, true)
    }
}

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::Schedule { start, end, today, tasks, milestones, words, scale, .. } = data else { return Ok(()); };
    items(tasks.len(), 1, 10, "schedule tasks")?;
    if milestones.len() > 6 { return Err(Error::Limit("schedule milestones allow at most 6".into())); }
    let bounds = [if start.is_empty() { None } else { Some(day(start, "schedule start")?) }, if end.is_empty() { None } else { Some(day(end, "schedule end")?) }];
    let inside = |value: Day, name: &str| -> Result<()> {
        if bounds[0].is_some_and(|first| value < first) { return Err(Error::Invalid(format!("{name} is before the start of the schedule, {start}"))); }
        if bounds[1].is_some_and(|last| value > last) { return Err(Error::Invalid(format!("{name} is after the end of the schedule, {end}"))); }
        Ok(())
    };
    for (index, task) in tasks.iter().enumerate() {
        let name = |field: &str| format!("schedule tasks[{index}].{field}");
        single(&task.label, 40, &name("label"), true)?;
        single(&task.group, 32, &name("group"), false)?;
        single(&task.owner, 12, &name("owner"), false)?;
        let (first, last) = (day(&task.start, &name("start"))?, day(&task.end, &name("end"))?);
        if last < first { return Err(Error::Invalid(format!("{} {} is before its start {}", name("end"), task.end, task.start))); }
        inside(first, &name("start"))?; inside(last, &name("end"))?;
        if let Some(progress) = task.progress {
            if !(0.0..=1.0).contains(&progress) { return Err(Error::Invalid(format!("{} must be a share from 0 to 1", name("progress")))); }
            if !matches!(task.status, ScheduleStatus::Active | ScheduleStatus::Late) { return Err(Error::Invalid(format!("{} is for a task whose status is active or late", name("progress")))); }
        }
    }
    let mut groups: Vec<&str> = tasks.iter().map(|task| task.group.as_str()).filter(|group| !group.is_empty()).collect();
    groups.sort_unstable(); groups.dedup();
    if groups.len() > MAX_GROUPS { return Err(Error::Limit(format!("schedule tasks allow at most {MAX_GROUPS} different groups"))); }
    for (index, milestone) in milestones.iter().enumerate() {
        let name = |field: &str| format!("schedule milestones[{index}].{field}");
        single(&milestone.label, 24, &name("label"), true)?;
        single(&milestone.task, 40, &name("task"), false)?;
        inside(day(&milestone.date, &name("date"))?, &name("date"))?;
        let rows = tasks.iter().filter(|task| task.label == milestone.task).count();
        if !milestone.task.is_empty() && rows != 1 { return Err(Error::Invalid(format!("{} must be the label of {} task", name("task"), if rows == 0 { "a" } else { "only one" }))); }
    }
    if let Some(words) = words {
        for (value, name) in [(&words.planned, "planned"), (&words.active, "active"), (&words.done, "done"), (&words.late, "late"), (&words.today, "today"), (&words.milestones, "milestones")] { single(value, 16, &format!("schedule words.{name}"), false)?; }
    }
    let axis = Axis::of(data)?;
    if axis.starts.len() > MAX_COLUMNS {
        let advice = if scale.is_some_and(|scale| scale != ScheduleScale::Quarter) { "use a longer scale (month or quarter) or a shorter schedule" } else { "shorten the schedule or split it across slides" };
        return Err(Error::Limit(format!("schedule has {} columns and at most {MAX_COLUMNS} have room: {advice}", axis.starts.len())));
    }
    if !today.is_empty() {
        let today_day = day(today, "schedule today")?;
        if today_day < axis.starts[0] || today_day >= axis.end { return Err(Error::Invalid(format!("schedule today {today} is outside the periods that the schedule draws; leave it out or extend start or end"))); }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line { Milestones, Group(usize), Task(usize) }

struct Row { line: Line, height: f64, limit: f64 }

/// A milestone on the axis: where its diamond is, the start and the width of its label, and its lane in the row of milestones.
struct Flag { index: usize, center: f64, x: f64, width: f64, lane: usize, right: bool }

struct Plan<'a> {
    data: Data<'a>,
    axis: Axis,
    groups: Vec<(&'a str, Vec<usize>)>,
    size: f64,
    /// Whether the dates and the owner share a line below the name; `None` where they are not written there.
    meta: Option<bool>,
    inset: f64,
    label_width: f64,
    owner_width: f64,
    /// The width of the name of the row of milestones.
    band_name: f64,
    /// Where the axis ends: the right edge, less the room for what stands beside the last bars.
    plot: f64,
    /// The height of a line of the head, and whether the head has two: the longer periods above the columns.
    head: f64,
    double: bool,
    rows: Vec<Row>,
    lanes: usize,
    lane_height: f64,
    flags: Vec<Flag>,
    legend: Option<Legend>,
    statuses: Vec<ScheduleStatus>,
    /// The text of the flag at the foot of today's line, its width and height.
    today: Option<(String, f64, f64)>,
    /// How far the legend stands from the left edge and below the rows, and what the lines below the rows take.
    legend_at: [f64; 2],
    foot: f64,
}

const FOOT_GAP: f64 = 12.0;
/// The room between a diamond and its label, between two labels in one lane, and between a label and a line beside it.
const LABEL_GAP: f64 = 6.0;
const FLAG_GAP: f64 = 10.0;
const CLEAR: f64 = 4.0;
/// The size of the mark at the end of a bar and the distance of its middle from there, as shares of the thickness of the bar.
const MARK_SHARE: f64 = 0.62;
const MARK_INSET: f64 = 0.6;

impl Plan<'_> {
    fn position(&self, day: f64) -> f64 { position(&self.axis, self.label_width, self.plot, day) }

    fn head_height(&self) -> f64 { if self.double { 2.0 * self.head } else { self.head } }
}

/// The share of the axis that has passed at a point in time, counted in days.
fn passed(axis: &Axis, day: f64) -> f64 {
    let first = axis.starts[0].0 as f64;
    (day - first) / (axis.end.0 as f64 - first)
}

fn position(axis: &Axis, label_width: f64, plot: f64, day: f64) -> f64 { label_width + passed(axis, day) * (plot - label_width) }

/// Where a milestone stands on the axis: in the middle of its day, or at the end of the bar of its task when that is its last day.
fn moment(milestone: &ScheduleMilestone, tasks: &[ScheduleTask]) -> Result<f64> {
    let last = !milestone.task.is_empty() && tasks.iter().any(|task| task.label == milestone.task && task.end == milestone.date);
    Ok(day(&milestone.date, "milestone date")?.0 as f64 + if last { 1.0 } else { 0.5 })
}

/// The right end of the axis. Half a diamond has to fit beyond a milestone on the last day, and the label of a milestone stands beside the
/// end of its bar where that takes no more than a sixth of the axis.
fn axis_end(axis: &Axis, label_width: f64, width: f64, marks: impl Iterator<Item = (f64, f64)>) -> f64 {
    let least = width - (width - label_width) / 6.0;
    let mut plot = width;
    for (day, beside) in marks {
        let share = passed(axis, day);
        if share <= 0.0 { continue; }
        let end = |room: f64| label_width + (width - label_width - DIAMOND / 2.0 - room) / share;
        plot = plot.min(if end(beside) >= least { end(beside) } else { end(0.0) });
    }
    plot
}

/// The size of the small texts beside names at `size`.
fn second(size: f64) -> f64 { (size - 3.0).max(SMALLEST) }

fn flag_size(size: f64) -> f64 { size.min(17.0) }

/// Every order of `count` lanes. More than four are taken as they come: a schedule with so many has no height for them anyway.
fn orders(count: usize) -> Vec<Vec<usize>> {
    if count > 4 { return vec![(0..count).collect()]; }
    let mut orders: Vec<Vec<usize>> = vec![Vec::new()];
    for lane in 0..count {
        orders = orders.iter().flat_map(|order| (0..=order.len()).map(move |place| { let mut next = order.clone(); next.insert(place, lane); next })).collect();
    }
    orders
}

/// Places the labels of the milestones in the row above the tasks, which `flags` lists from left to right: each beside its diamond, on the
/// side and in the lane where today's line crosses the fewest labels, with the fewest lanes, the fewest labels in the way of a line that
/// leads down from a lane above, and the fewest labels on the left. Where height is short (`tight`), the lanes count first. Returns the
/// number of lanes, or `None` where a label has no room on either side.
fn arrange(flags: &mut [&mut Flag], bounds: [f64; 2], today: Option<f64>, tight: bool) -> Option<usize> {
    if flags.is_empty() { return Some(0); }
    let count = flags.len();
    let reach = DIAMOND / 2.0;
    let start = |flag: &Flag, left: bool| {
        let x = if left { flag.center - reach - LABEL_GAP - flag.width } else { flag.center + reach + LABEL_GAP };
        (x >= bounds[0] && x + flag.width <= bounds[1]).then_some(x)
    };
    let mut best: Option<([usize; 4], usize, Vec<(f64, usize, bool)>)> = None;
    for sides in 0..1_usize << count {
        let left = |index: usize| sides >> index & 1 == 1;
        let Some(starts) = flags.iter().enumerate().map(|(index, flag)| start(flag, left(index))).collect::<Option<Vec<f64>>>() else { continue; };
        let taken = |index: usize| [starts[index].min(flags[index].center - reach), (starts[index] + flags[index].width).max(flags[index].center + reach)];
        let mut lanes: Vec<Vec<usize>> = Vec::new();
        for index in 0..count {
            let [from, to] = taken(index);
            let place = lanes.iter().position(|lane| lane.iter().all(|other| { let [start, end] = taken(*other); to + FLAG_GAP <= start || end + FLAG_GAP <= from }));
            match place { Some(lane) => lanes[lane].push(index), None => lanes.push(vec![index]) }
        }
        let crossed = |index: usize, x: f64| x > starts[index] - CLEAR && x < starts[index] + flags[index].width + CLEAR;
        let now = (0..count).filter(|index| today.is_some_and(|x| crossed(*index, x))).count();
        for order in orders(lanes.len()) {
            let mut rank = vec![0; count];
            for (place, lane) in order.iter().enumerate() { for index in &lanes[*lane] { rank[*index] = place; } }
            let through = (0..count).map(|index| (0..count).filter(|other| rank[*other] < rank[index] && crossed(index, flags[*other].center)).count()).sum::<usize>();
            let lefts = sides.count_ones() as usize;
            let score = if tight { [lanes.len(), now, through, lefts] } else { [now, lanes.len(), through, lefts] };
            if best.as_ref().is_none_or(|(least, _, _)| score < *least) { best = Some((score, lanes.len(), (0..count).map(|index| (starts[index], rank[index], !left(index))).collect())); }
        }
    }
    let (_, lanes, places) = best?;
    for (flag, (x, lane, right)) in flags.iter_mut().zip(places) { (flag.x, flag.lane, flag.right) = (x, lane, right); }
    Some(lanes)
}

/// The name of a task with the lines below it.
fn name_of(data: &Data, task: &ScheduleTask, size: f64, meta: Option<bool>) -> Vec<crate::rich_text::RichParagraph> {
    let mut content = Rich::default();
    content.add(&task.label, size, "@dk1", false, 0);
    if let Some(joined) = meta { for line in data.meta(task, joined) { content.add(&line, second(size), "@dk2", false, 0); } }
    content.finish()
}

fn plan<'a>(spec: &'a PartSpec, width: f64, height: f64, fit: &Fit, Fitting { size, meta, tight }: Fitting) -> Result<(Plan<'a>, Need)> {
    let data = Data::of(spec).ok_or_else(|| Error::Invalid("schedule data".into()))?;
    let axis = Axis::of(&spec.data)?;
    let groups = data.groups();
    let headed = groups.iter().any(|group| !group.0.is_empty());
    let own_row = data.milestones.iter().any(|milestone| milestone.task.is_empty());
    let inset = if headed || own_row { 12.0 } else { 0.0 };
    let owner_width = if meta { 0.0 } else { fit.widest(data.tasks.iter().map(|task| task.owner.as_str()), second(size), false)? };
    let owner_room = if owner_width > 0.0 { owner_width + 14.0 } else { 0.0 };
    // The names take what they need, up to a share of the width that leaves the bars the greater part.
    let most = width * 0.38;
    let wide = |joined: bool| { let lines: Vec<String> = data.tasks.iter().flat_map(|task| data.meta(task, joined)).collect(); fit.widest(lines.iter().map(String::as_str), second(size), false) };
    let mut names = fit.widest(data.tasks.iter().map(|task| task.label.as_str()), size, false)? + owner_room;
    // The owner gets a line of its own where it would break the line of the dates in the middle of a word.
    let meta = if meta { Some(wide(true)? <= most - inset - 16.0) } else { None };
    if let Some(joined) = meta { names = names.max(wide(joined)?); }
    names = names.max(fit.widest(groups.iter().map(|group| group.0), second(size), true)?);
    let band_name = if own_row { fit.width(data.language.word(&data.words.milestones, "Milestones", "マイルストーン"), second(size), true)? } else { 0.0 };
    names = names.max(band_name);
    let label_width = round((names + inset + 16.0).clamp(width * 0.16, most));
    let label_room = label_width - inset - 16.0 - owner_room;

    let flag = flag_size(size);
    let mut marks = Vec::new();
    for milestone in data.milestones {
        let room = fit.width(&format!("{} {}", milestone.label, data.date(&milestone.date)), flag, true)?;
        marks.push((moment(milestone, data.tasks)?, room));
    }
    let plot = axis_end(&axis, label_width, width, data.milestones.iter().zip(&marks).map(|(milestone, (day, room))| (*day, if milestone.task.is_empty() { 0.0 } else { room + LABEL_GAP })));

    // A head of one line names the longer period in the column that starts it.
    let edge = |index: usize| position(&axis, label_width, plot, axis.starts.get(index).unwrap_or(&axis.end).0 as f64);
    let mut double = !tight;
    for index in 0..axis.starts.len() {
        if double { break; }
        let (name, strong) = axis.whole_label(index, data.language);
        double = fit.width(&name, HEAD, strong)? + 9.0 > edge(index + 1) - edge(index);
    }
    let head = fit.line(HEAD, true)? + if tight { 1.0 } else { 3.0 };
    let (mut refusals, mut broken) = (Vec::new(), 0);
    let mut rows = Vec::new();
    // A line of text has air of its own, which is enough where the height is short.
    let air = if tight { 1.5 } else { (size * 0.24).max(5.0) };

    let mut flags: Vec<Flag> = marks.iter().enumerate().map(|(index, (day, room))| {
        let center = position(&axis, label_width, plot, *day);
        Flag { index, center, x: center + DIAMOND / 2.0 + LABEL_GAP, width: *room, lane: 0, right: true }
    }).collect();
    flags.sort_by(|one, other| one.center.total_cmp(&other.center));
    let now = if data.today.is_empty() { None } else { Some(position(&axis, label_width, plot, day(data.today, "today")?.0 as f64 + 0.5)) };
    let mut above: Vec<&mut Flag> = flags.iter_mut().filter(|flag| data.milestones[flag.index].task.is_empty()).collect();
    // The row of milestones has no grid, so a label may reach back to the name of the row.
    let from = inset + band_name + 16.0;
    let lanes = arrange(&mut above, [from, width], now, tight);
    if lanes.is_none() {
        for flag in &above {
            let room = (width - flag.center).max(flag.center - from) - DIAMOND / 2.0 - LABEL_GAP;
            if flag.width <= room { continue; }
            refusals.push(PartOverflow { pointer: Some(format!("/data/milestones/{}/label", flag.index)),
                message: format!("{} milestone \"{}\" has no room beside its diamond: with its date it takes {}px on one line and the wider side has {}px; shorten the label or enlarge the part frame", spec.preset, data.milestones[flag.index].label, flag.width.ceil(), room.max(0.0).floor()),
                missing_glyphs: false, measured: Some(flag.width.ceil() as u32), available: Some(room.max(0.0) as u32) });
        }
    }
    let lanes = lanes.unwrap_or(1);
    // A milestone of a task stands on the task's bar, and its label beside the bar.
    let mut beside: Vec<(usize, [f64; 2])> = Vec::new();
    for flag in flags.iter_mut().filter(|flag| !data.milestones[flag.index].task.is_empty()) {
        let milestone = &data.milestones[flag.index];
        let task = data.tasks.iter().position(|task| task.label == milestone.task).unwrap_or_default();
        let bar = [position(&axis, label_width, plot, day(&data.tasks[task].start, "start")?.0 as f64), position(&axis, label_width, plot, day(&data.tasks[task].end, "end")?.0 as f64 + 1.0)];
        let span = [bar[0].min(flag.center - DIAMOND / 2.0) - LABEL_GAP, bar[1].max(flag.center + DIAMOND / 2.0) + LABEL_GAP];
        let free = |from: f64| from >= label_width && from + flag.width <= width && beside.iter().all(|(row, [start, end])| *row != task || from + flag.width + FLAG_GAP <= *start || *end + FLAG_GAP <= from);
        let sides: Vec<(f64, bool)> = [(span[1], true), (span[0] - flag.width, false)].into_iter().filter(|(from, _)| free(*from)).collect();
        let clear = |from: f64| now.is_none_or(|x| x < from - CLEAR || x > from + flag.width + CLEAR);
        match sides.iter().find(|(from, _)| clear(*from)).or(sides.first()) {
            Some((from, right)) => { (flag.x, flag.right) = (*from, *right); beside.push((task, [*from, *from + flag.width])); }
            None => refusals.push(PartOverflow { pointer: Some(format!("/data/milestones/{}/label", flag.index)),
                message: format!("{} milestone \"{}\" has no room beside the bar of \"{}\": its label takes {}px and neither side of the bar has them; shorten the label, or leave out task so that the milestone stands in the row above the tasks", spec.preset, milestone.label, milestone.task, flag.width.ceil()),
                missing_glyphs: false, measured: Some(flag.width.ceil() as u32), available: Some((width - span[1]).max(span[0] - label_width).max(0.0) as u32) }),
        }
    }
    let lane_height = round((fit.line(flag, true)? + 4.0).max(fit.tall(DIAMOND)));
    if own_row { let content = lane_height * lanes as f64 + if tight { 4.0 } else { 8.0 }; rows.push(Row { line: Line::Milestones, height: content, limit: content + 14.0 }); }
    for (position, (name, members)) in groups.iter().enumerate() {
        if !name.is_empty() { let content = round(fit.height(&label(name, second(size), "@dk1", true), label_width.max(width * 0.6))? + if tight { 2.0 } else { 6.0 }); rows.push(Row { line: Line::Group(position), height: content, limit: content + 8.0 }); }
        for index in members {
            let task = &data.tasks[*index];
            let name = name_of(&data, task, size, meta);
            let tall = fit.height(&name, label_room)?;
            broken += fit.poor(&name, label_room, false)?;
            let room = Room { what: "task name", pointer: format!("/data/tasks/{index}/label"), size, bold: false, width: label_room, height: tall, advice: "shorten it, enlarge the part frame" };
            refusals.extend(fit.check(spec, &room, &task.label)?);
            rows.push(Row { line: Line::Task(*index), height: round(tall + 2.0 * air), limit: (tall + 2.0 * air).max(88.0) });
        }
    }

    let statuses: Vec<ScheduleStatus> = [ScheduleStatus::Done, ScheduleStatus::Active, ScheduleStatus::Late, ScheduleStatus::Planned].into_iter().filter(|status| data.tasks.iter().any(|task| task.status == *status)).collect();
    let legend = if data.legend && statuses.iter().any(|status| *status != ScheduleStatus::Planned) {
        let entries: Vec<(&str, f64)> = statuses.iter().map(|status| (data.status(*status), SAMPLE)).collect();
        Some(Legend::plan(fit, &entries, SAMPLE_HEIGHT, SMALLEST, width)?)
    } else { None };
    let today = if data.today.is_empty() { None } else {
        let words = format!("{} {}", data.language.word(&data.words.today, "Today", "今日"), data.date(data.today));
        Some((words.clone(), fit.width(&words, SMALLEST, true)? + 20.0, fit.line(SMALLEST, true)? + 4.0))
    };
    // With a long word of the author the flag of today can be wider than a small frame.
    if today.as_ref().is_some_and(|(_, flag_width, _)| *flag_width > width) { return Err(too_small("the words of today's line")); }
    let mut legend_at = [0.0, FOOT_GAP];
    let mut foot = CLOSE;
    if let Some(legend) = &legend { foot = legend.height() + FOOT_GAP; }
    if let (Some((_, flag_width, flag_height)), Some(center)) = (&today, now) {
        // Today's flag stands right below the rows. The legend is left of it or, where only that side is free, at the right edge; without room
        // beside the flag it takes the line below, so that today's line never runs through its words.
        let start = (center - flag_width / 2.0).clamp(0.0, width - flag_width);
        let below = flag_height + 8.0;
        foot = match &legend {
            Some(legend) if legend.width + 24.0 <= start => foot.max(below),
            Some(legend) if start + flag_width + 24.0 + legend.width <= width => { legend_at[0] = width - legend.width; foot.max(below) }
            Some(_) => { legend_at[1] += below; foot + below }
            None => below,
        };
    }
    let need = Need { height: rows.iter().map(|row| row.height).sum(), available: height - if double { 2.0 * head } else { head } - foot, broken, size, refusals };
    Ok((Plan { data, axis, groups, size, meta, inset, label_width, owner_width, band_name, plot, head, double, rows, lanes, lane_height, flags, legend, statuses, today, legend_at, foot }, need))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let (plan, mut need) = largest(below_title(spec, &FITTINGS), |fitting| plan(spec, width, height, fit, fitting))?;
    if need.height > need.available + 0.01 {
        let mut total = 0.0;
        let mut fits = 0;
        for row in &plan.rows { total += row.height; if total > need.available + 0.01 { break; } if matches!(row.line, Line::Task(_)) { fits += 1; } }
        let advice: Vec<&str> = [(plan.groups.iter().any(|group| !group.0.is_empty()), "leave out group headings"), (plan.legend.is_some(), "set legend to false"), (true, "split the schedule across slides")]
            .into_iter().filter_map(|(open, advice)| open.then_some(advice)).collect();
        need.refusals.push(fit.too_many(spec, "tasks", "task", plan.size, [fits, plan.data.tasks.len()], [need.height, need.available], &advice.join(", ")));
    }
    Ok(need.refusals)
}

/// One bar as its status shows it. A bar is a tube that fills with the progress of its task: empty while the task is planned, partly full
/// while it runs, in the color of an alert with an exclamation mark when it is late. What is done steps back to gray, with a tick. `taken` is
/// what a milestone or today's line takes at its right end.
fn bar(drawing: &mut Drawing, status: ScheduleStatus, progress: Option<f64>, bounds: [f64; 4], taken: f64, fit: &Fit) {
    let [x, y, width, height] = bounds;
    let theme = fit.theme();
    let block = |drawing: &mut Drawing, fill: &str, stroke: &str, weight: f64, bounds: [f64; 4]| shape(drawing, Fill { preset: "roundRect", fill, stroke, stroke_width: weight, radius: Some(CHIP) }, bounds, None);
    let mark = height * MARK_SHARE;
    let at = [x + width - taken - height * MARK_INSET, y + height / 2.0];
    let roomy = width - taken >= height * 1.3;
    if status == ScheduleStatus::Done {
        let fill = mix("@dk2", theme, 0.68);
        block(drawing, &fill, &fill, 0.75, bounds);
        if roomy { glyph(drawing, Mark::Tick, at, mark, "@dk1"); }
        return;
    }
    let color = if status == ScheduleStatus::Late { ALERT } else { good(theme) };
    let share = if status == ScheduleStatus::Planned { 0.0 } else { progress.unwrap_or(1.0) };
    if share < 1.0 {
        block(drawing, &mix(color, theme, 0.84), color, 1.25, bounds);
        let wall = (height * 0.14).max(2.0);
        let full = (width - 2.0 * wall) * share;
        if full >= 2.0 { block(drawing, color, color, 0.0, [x + wall, y + wall, full, height - 2.0 * wall]); }
    } else { block(drawing, color, color, 0.75, bounds); }
    if status == ScheduleStatus::Late && roomy { glyph(drawing, Mark::Alert, at, mark, if share * width >= width - taken - height { "@lt1" } else { ALERT }); }
}

fn diamond(drawing: &mut Drawing, center: [f64; 2]) {
    shape(drawing, Fill { preset: "diamond", fill: "@accent1", stroke: "@lt1", stroke_width: 1.5, radius: None }, [center[0] - DIAMOND / 2.0, center[1] - DIAMOND / 2.0, DIAMOND, DIAMOND], None);
}

/// The pieces of a vertical line at `x` that keep clear of `labels`: a line that would run through one ends above it and goes on below. A
/// stub between two labels is not drawn.
fn pieces(x: f64, [from, to]: [f64; 2], labels: &[[f64; 4]]) -> Vec<[f64; 2]> {
    let mut hit: Vec<[f64; 2]> = labels.iter().filter(|[left, top, width, height]| x > left - CLEAR && x < left + width + CLEAR && *top < to && top + height > from).map(|[_, top, _, height]| [*top, top + height]).collect();
    hit.sort_by(|one, other| one[0].total_cmp(&other[0]));
    let mut pieces = Vec::new();
    let mut start = from;
    for [top, bottom] in hit { if top - start >= DIAMOND { pieces.push([start, top]); } start = start.max(bottom); }
    if to > start { pieces.push([start, to]); }
    pieces
}

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let (plan, need) = largest(below_title(spec, &FITTINGS), |fitting| plan(spec, width, height, fit, fitting))?;
    if !need.fits() { return Err(too_small("schedule tasks")); }
    let data = &plan.data;
    let columns = plan.axis.starts.len();
    let axis_left = left + plan.label_width;
    let column = |index: usize| left + plan.position(if index < columns { plan.axis.starts[index].0 } else { plan.axis.end.0 } as f64);
    let body = top + plan.head_height();

    let (needs, limits): (Vec<f64>, Vec<f64>) = plan.rows.iter().map(|row| (row.height, row.limit)).unzip();
    let heights = share(&needs, &limits, need.available);
    let mut tops = Vec::with_capacity(heights.len());
    let mut cursor = body;
    for height in &heights { tops.push(cursor); cursor += height; }
    let bottom = cursor;

    // The diamonds with the middle of their rows, and the frames of their labels, which no line may cross.
    let mut flags: Vec<(&Flag, f64)> = Vec::new();
    for (index, row) in plan.rows.iter().enumerate() {
        let (y, tall) = (tops[index], heights[index]);
        match row.line {
            Line::Milestones => {
                let start = y + (tall - plan.lane_height * plan.lanes as f64) / 2.0;
                flags.extend(plan.flags.iter().filter(|flag| data.milestones[flag.index].task.is_empty()).map(|flag| (flag, start + plan.lane_height * (flag.lane as f64 + 0.5))));
            }
            Line::Task(task) => flags.extend(plan.flags.iter().filter(|flag| data.milestones[flag.index].task == data.tasks[task].label).map(|flag| (flag, y + tall / 2.0))),
            Line::Group(_) => {}
        }
    }
    let labels: Vec<[f64; 4]> = flags.iter().map(|(flag, center)| [left + flag.x, center - plan.lane_height / 2.0, flag.width, plan.lane_height]).collect();

    // Grounds, then the grid, then the rules, so that bars and texts stand on all of them.
    for (index, row) in plan.rows.iter().enumerate() {
        match row.line {
            Line::Group(_) => shape(drawing, Fill::solid("rect", &quiet(theme)), [left, tops[index], width, heights[index]], None),
            Line::Task(_) => if index > 0 && matches!(plan.rows[index - 1].line, Line::Task(_)) { rule(drawing, left, tops[index], width, false, theme); },
            Line::Milestones => {}
        }
    }
    let grid = hairline(theme);
    // An axis that ends before the right edge is closed by a line of its own.
    for index in 0..columns + usize::from(plan.plot < width - 1.0) {
        let heavy = index > 0 && index < columns && plan.axis.parent(plan.axis.starts[index]) != plan.axis.parent(plan.axis.starts[index - 1]);
        let from = if heavy || index == 0 || index == columns || !plan.double { top + 3.0 } else { top + plan.head };
        let (color, weight) = if heavy { ("@dk2", 1.0) } else { (grid.as_str(), 0.75) };
        let x = column(index) - if index == 0 { 0.0 } else { weight / 2.0 };
        for [from, to] in pieces(x, [from, bottom], &labels) { shape(drawing, Fill { preset: "rect", fill: color, stroke: color, stroke_width: 0.0, radius: None }, [x, from, weight, to - from], None); }
    }
    // The row of milestones covers the grid: the line of a month or a year would run through its labels.
    let milestones = plan.rows.iter().position(|row| row.line == Line::Milestones);
    if let Some(row) = milestones { shape(drawing, Fill::solid("rect", &pale(theme)), [left, tops[row], width, heights[row]], None); }
    rule(drawing, left, body, width, true, theme);
    rule(drawing, left, bottom, width, false, theme);

    // The head: the longer periods above, the columns below. Labels that would touch are thinned evenly.
    if plan.double {
        let mut with_year = true;
        let mut index = 0;
        while index < columns {
            let parent = plan.axis.parent(plan.axis.starts[index]);
            let end = (index..columns).find(|next| plan.axis.parent(plan.axis.starts[*next]) != parent).unwrap_or(columns);
            let january = plan.axis.starts[index].civil().1 == 1;
            let name = plan.axis.parent_label(plan.axis.starts[index], data.language, with_year || january);
            let room = column(end) - column(index) - 8.0;
            if fit.width(&name, HEAD, true)? <= room {
                text(drawing, [column(index) + 6.0, top, room, plan.head], label(&name, HEAD, "@dk1", true), TextAlign::Left, VerticalAlign::Middle);
                with_year = false;
            }
            index = end;
        }
    }
    let mut names: Vec<(String, bool)> = (0..columns).map(|index| if plan.double { (plan.axis.label(plan.axis.starts[index], data.language), false) } else { plan.axis.whole_label(index, data.language) }).collect();
    let mut widest = fit.widest(names.iter().map(|name| name.0.as_str()), HEAD, false)?;
    let narrowest = (0..columns).map(|index| column(index + 1) - column(index)).fold(f64::INFINITY, f64::min);
    let every = |width: f64| (1..=columns).find(|step| width <= *step as f64 * narrowest).unwrap_or(columns);
    let mut step = if plan.double { every(widest + 4.0) } else { 1 };
    // Quarters that are too narrow for their two months are named by the first one, where they begin.
    let begin = step > 1 && plan.axis.scale == ScheduleScale::Quarter;
    if begin {
        for (name, start) in names.iter_mut().zip(&plan.axis.starts) { name.0 = start.show_month(data.language, false); }
        widest = fit.widest(names.iter().map(|name| name.0.as_str()), HEAD, false)?;
        step = every(widest + 8.0);
    }
    // A week is named by its first day, which is where the column starts; a month and a quarter are the whole column.
    let centered = step == 1 && !begin && plan.axis.scale != ScheduleScale::Week;
    // Where the line of the next longer period stands behind a column.
    let line_behind = |index: usize| (index + 1..columns).find(|next| plan.axis.parent(plan.axis.starts[*next]) != plan.axis.parent(plan.axis.starts[index])).map_or(left + width, column);
    for (index, (name, strong)) in names.iter().enumerate().step_by(step) {
        let (from, to) = (column(index), column(index + 1));
        let (x, room) = if centered { (from + 1.0, to - from - 2.0) } else { (from + 6.0, if step == 1 { to - from - 8.0 } else { widest.max(to - from - 8.0) }) };
        if x + room > left + width + 0.5 || !centered && step > 1 && x + fit.width(name, HEAD, false)? > line_behind(index) - 1.0 { continue; }
        text(drawing, [x, body - plan.head, room.min(left + width - x), plan.head], label(name, HEAD, if *strong { "@dk1" } else { "@dk2" }, *strong), if centered { TextAlign::Center } else { TextAlign::Left }, VerticalAlign::Middle);
    }

    let name_room = plan.label_width - plan.inset - 16.0;
    let owner_room = if plan.owner_width > 0.0 { plan.owner_width + 14.0 } else { 0.0 };
    let mut bars = Vec::new();
    let now = if data.today.is_empty() { None } else { Some(left + plan.position(day(data.today, "today")?.0 as f64 + 0.5)) };
    for (index, row) in plan.rows.iter().enumerate() {
        let (y, tall) = (tops[index], heights[index]);
        match row.line {
            Line::Milestones => {
                let word = data.language.word(&data.words.milestones, "Milestones", "マイルストーン");
                let ground = pale(theme);
                let name = label_on(drawing, &ground, word, second(plan.size), "@dk1", true);
                text(drawing, [left + plan.inset, y, plan.band_name, tall], name, TextAlign::Left, VerticalAlign::Middle);
            }
            Line::Group(group) => {
                let (name, members) = &plan.groups[group];
                drawing.name_next_at(format!("tasks[{}].group", members[0]), format!("/data/tasks/{}/group", members[0]));
                let room = fit.width(name, second(plan.size), true)?.max(name_room).min(width - 2.0 * plan.inset);
                text(drawing, [left + plan.inset, y, room, tall], label(name, second(plan.size), "@dk1", true), TextAlign::Left, VerticalAlign::Middle);
            }
            Line::Task(task_index) => {
                let task = &data.tasks[task_index];
                drawing.name_next_at(format!("tasks[{task_index}].label"), format!("/data/tasks/{task_index}/label"));
                let name = name_of(data, task, plan.size, plan.meta);
                let room = name_room - owner_room;
                text(drawing, [left + plan.inset, y, room - fit.slack(&name, room, false)?, tall], name, TextAlign::Left, VerticalAlign::Middle);
                if owner_room > 0.0 && !task.owner.is_empty() {
                    drawing.name_next_at(format!("tasks[{task_index}].owner"), format!("/data/tasks/{task_index}/owner"));
                    text(drawing, [axis_left - 16.0 - plan.owner_width, y, plan.owner_width, tall], label(&task.owner, second(plan.size), "@dk2", false), TextAlign::Right, VerticalAlign::Middle);
                }
                let (from, to) = (left + plan.position(day(&task.start, "start")?.0 as f64), left + plan.position(day(&task.end, "end")?.0 as f64 + 1.0));
                let thick = (tall * 0.46).clamp(12.0, 30.0);
                // A task of a day or two stays visible on a long axis.
                let length = (to - from).max(4.0);
                let from = from.min(left + width - length);
                // The mark at the end of a bar makes room for the milestone there, and for today's line.
                let mut taken = if data.milestones.iter().any(|milestone| milestone.task == task.label && milestone.date == task.end) { DIAMOND / 2.0 + 2.0 } else { 0.0 };
                if let Some(rest) = now.map(|x| from + length - x) {
                    if rest > taken + thick * (MARK_INSET - MARK_SHARE / 2.0) - CLEAR && rest < taken + thick * (MARK_INSET + MARK_SHARE / 2.0) + CLEAR { taken = rest + CLEAR - thick * (MARK_INSET - MARK_SHARE / 2.0); }
                }
                bars.push((task, [from, y + (tall - thick) / 2.0, length, thick], taken));
            }
        }
    }

    // A milestone above the tasks is a date for all of them: a dashed line carries it down through their rows, behind the bars. No line runs
    // through a label: where one stands in the way, the line goes on below it, and today's line starts below the row of milestones.
    let tint = mix("@accent1", theme, 0.35);
    for (flag, center) in flags.iter().filter(|(flag, _)| data.milestones[flag.index].task.is_empty()) {
        for [from, to] in pieces(left + flag.center, [*center, bottom], &labels) { line(drawing, [left + flag.center, from], [left + flag.center, to], &tint, 1.25, true, false); }
    }
    for (task, bounds, taken) in bars { bar(drawing, task.status, task.progress, bounds, taken, fit); }
    if let (Some((words, flag_width, flag_height)), Some(center)) = (&plan.today, now) {
        let y = bottom + 8.0;
        let crossed = labels.iter().zip(&flags).any(|([x, _, wide, _], (flag, _))| data.milestones[flag.index].task.is_empty() && center > x - CLEAR && center < x + wide + CLEAR);
        let from = match milestones { Some(row) if crossed => tops[row] + heights[row], _ => body + 1.0 };
        for [from, to] in pieces(center, [from, y], &labels) { line(drawing, [center, from], [center, to], "@dk1", 2.0, false, false); }
        let x = (center - flag_width / 2.0).clamp(left, left + width - flag_width);
        shape(drawing, Fill::solid("roundRect", "@dk1").rounded(CHIP), [x, y, *flag_width, *flag_height], Some((label(words, SMALLEST, "@lt1", true), TextAlign::Center, [4.0, 1.0, 4.0, 0.0])));
    }
    for ((flag, center), bounds) in flags.iter().zip(&labels) {
        let milestone = &data.milestones[flag.index];
        diamond(drawing, [left + flag.center, *center]);
        let date = data.date(&milestone.date);
        let size = flag_size(plan.size);
        drawing.name_next_at(format!("milestones[{}].label", flag.index), format!("/data/milestones/{}/label", flag.index));
        let content = Rich::default().runs(&[(milestone.label.as_str(), size, "@dk1", true), (&format!(" {date}"), size, "@dk2", false)], 0).finish();
        text(drawing, *bounds, content, if flag.right { TextAlign::Left } else { TextAlign::Right }, VerticalAlign::Middle);
    }
    if let Some(legend) = &plan.legend {
        legend.draw(drawing, left + plan.legend_at[0], bottom + plan.legend_at[1], |drawing, index, center| {
            // The sample is half full where a bar of the drawing shows progress, and full where none has a share to show.
            let status = plan.statuses[index];
            let partly = data.tasks.iter().any(|task| task.status == status && task.progress.is_some());
            bar(drawing, status, partly.then_some(0.5), [center[0] - SAMPLE / 2.0, center[1] - SAMPLE_HEIGHT / 2.0, SAMPLE, SAMPLE_HEIGHT], 0.0, fit);
        });
    }
    Ok(Drawn { bottom: bottom + plan.foot, flexible: Vec::new() })
}

/// What the alternative text says after the title: the period, then every task with its dates and its state, then the milestones.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let Some(data) = Data::of(spec) else { return Vec::new(); };
    let PartData::Schedule { start, end, .. } = &spec.data else { return Vec::new(); };
    let list = |values: Vec<String>| values.join(if japanese { "、" } else { "; " });
    let first = data.tasks.iter().map(|task| task.start.as_str()).chain(data.milestones.iter().map(|milestone| milestone.date.as_str())).min().unwrap_or_default();
    let last = data.tasks.iter().map(|task| task.end.as_str()).chain(data.milestones.iter().map(|milestone| milestone.date.as_str())).max().unwrap_or_default();
    let (first, last) = (if start.is_empty() { first } else { start }, if end.is_empty() { last } else { end });
    let span = |from: &str, to: &str| if japanese { format!("{from}から{to}") } else { format!("{from} to {to}") };
    let tasks = data.groups().into_iter().flat_map(|(group, members)| members.into_iter().map(move |index| (group, index))).map(|(group, index)| {
        let task = &data.tasks[index];
        let mut facts = vec![span(&task.start, &task.end), data.status(task.status).to_owned()];
        if let Some(progress) = task.progress { let share = (progress * 1000.0).round() / 10.0; facts.push(if japanese { format!("進捗{share}%") } else { format!("{share}% complete") }); }
        if !task.owner.is_empty() { facts.push(if japanese { format!("担当{}", task.owner) } else { format!("owner {}", task.owner) }); }
        let name = if group.is_empty() { task.label.clone() } else { format!("{group} / {}", task.label) };
        if japanese { format!("{name}（{}）", facts.join("、")) } else { format!("{name} ({})", facts.join(", ")) }
    }).collect::<Vec<_>>();
    let mut sentences = vec![format!("{}{}", if japanese { "期間：" } else { "Period: " }, span(first, last)), format!("{}{}", if japanese { "作業：" } else { "Tasks: " }, list(tasks))];
    if !data.milestones.is_empty() {
        let flags = data.milestones.iter().map(|milestone| {
            let row = if milestone.task.is_empty() { String::new() } else if japanese { format!("（{}）", milestone.task) } else { format!(" ({})", milestone.task) };
            format!("{}{} {}", milestone.label, row, milestone.date)
        }).collect();
        sentences.push(format!("{}{}", if japanese { "マイルストーン：" } else { "Milestones: " }, list(flags)));
    }
    if !data.today.is_empty() { sentences.push(format!("{}{}", if japanese { "今日の線：" } else { "Line for today: " }, data.today)); }
    sentences
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_that_would_end_outside_the_frame_goes_to_the_left_of_its_diamond() {
        // Half a diamond and the gap take 16 px, so the label of 100 px ends at 500 or a third of a pixel behind it.
        for (center, width, expected) in [(384.0, 100.0, Some(true)), (384.3, 100.0, Some(false)), (384.3, 280.0, None)] {
            let mut flag = Flag { index: 0, center, x: 0.0, width, lane: 0, right: true };
            let lanes = arrange(&mut [&mut flag], [100.0, 500.0], None, false);
            assert_eq!(lanes.map(|_| flag.right), expected, "{center}");
            assert!(lanes.is_none() || flag.x >= 100.0 && flag.x + flag.width <= 500.0, "{center}: {}", flag.x);
        }
    }
}
