use super::briefing::{field, label, label_on, shape, text, too_small, Drawn, Fill, Rich};
use super::business::{items, single};
use super::fit::{below_title, clause, even, largest, round, share, Fit, Need, Room};
use super::marks::{corner, pale, quiet, Language, CHIP, SMALLEST};
use super::{Drawing, PartData, PartOverflow, PartSpec};
use crate::{model::{TextAlign, VerticalAlign}, rich_text::RichParagraph, Error, Result};
use serde::{Deserialize, Serialize};

/// One of four panels. `heading` is left out in all four for a SWOT, whose headings the preset writes in the language of the text; the same
/// four written out are a SWOT too. `emphasis` tints the panels that the slide is about; a SWOT without it tints the helpful ones.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SwotPanel {
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 24))] pub heading: String,
    #[schemars(length(min = 1, max = 4), inner(length(min = 1, max = 80)))] pub points: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub emphasis: bool,
}

/// Text sizes to try, from the largest: a heading, its points and the names of the columns and rows. All four panels have the same ones.
const SIZES: [[f64; 3]; 8] = [[28.0, 24.0, 17.0], [24.0, 22.0, 16.0], [22.0, 20.0, 16.0], [21.0, 19.0, 15.0], [20.0, 18.0, 15.0], [18.0, 16.0, 15.0], [17.0, 15.0, SMALLEST], [16.0, SMALLEST, SMALLEST]];
const SEAM: f64 = 14.0;
/// The room between a heading and the points, and the least room between two points, as shares of the text size.
const HEAD_GAP: f64 = 0.45;
const POINT_GAP: f64 = 0.3;

/// The headings of the panels, `given` where the author wrote them, with the letters of a SWOT, and the names of the two columns and two rows.
struct Names { headings: [String; 4], given: bool, letters: bool, columns: Vec<String>, rows: Vec<String> }

/// The language of the headings where they are the ones that the preset would write itself. Authors often write them out, and mean the same figure.
fn usual(headings: &[String; 4]) -> Option<Language> {
    [(Language::English, ["strengths", "weaknesses", "opportunities", "threats"]), (Language::English, ["strength", "weakness", "opportunity", "threat"]), (Language::Japanese, ["強み", "弱み", "機会", "脅威"])]
        .into_iter().find(|(_, names)| headings.iter().zip(names).all(|(heading, name)| heading.trim().to_lowercase() == *name)).map(|(language, _)| language)
}

fn names(spec: &PartSpec) -> Result<Names> {
    let PartData::Swot { panels, columns, rows } = &spec.data else { return Err(Error::Invalid("swot data".into())); };
    if panels.len() != 4 { return Err(Error::Invalid("swot requires four panels".into())); }
    let given = panels.iter().any(|panel| !panel.heading.is_empty());
    let own = [0, 1, 2, 3].map(|index| panels[index].heading.clone());
    let known = usual(&own);
    let language = known.unwrap_or_else(|| Language::of(spec));
    let word = |english: &str, japanese: &str| language.word("", english, japanese).to_owned();
    let headings = if given { own } else { [word("Strengths", "強み"), word("Weaknesses", "弱み"), word("Opportunities", "機会"), word("Threats", "脅威")] };
    // Only the SWOT itself has axes that the preset can name; other frameworks name theirs or go without.
    let letters = !given || known.is_some();
    let pair = |own: &[String], one: String, two: String| if !own.is_empty() { own.to_vec() } else if letters { vec![one, two] } else { Vec::new() };
    Ok(Names { headings, given, letters, columns: pair(columns, word("Helpful", "プラス要因"), word("Harmful", "マイナス要因")), rows: pair(rows, word("Internal", "内部環境"), word("External", "外部環境")) })
}

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::Swot { panels, columns, rows } = data else { return Ok(()); };
    items(panels.len(), 4, 4, "swot panels")?;
    for (index, panel) in panels.iter().enumerate() {
        single(&panel.heading, 24, &format!("swot panels[{index}].heading"), false)?;
        items(panel.points.len(), 1, 4, &format!("swot panels[{index}].points"))?;
        for (point, value) in panel.points.iter().enumerate() { field(value, 80, &format!("swot panels[{index}].points[{point}]"), true)?; }
    }
    let named = panels.iter().filter(|panel| !panel.heading.trim().is_empty()).count();
    if named != 0 && named != 4 { return Err(Error::Invalid("swot panels: give all four headings, or none for Strengths, Weaknesses, Opportunities and Threats in this order".into())); }
    for (values, name) in [(columns, "columns"), (rows, "rows")] {
        if !values.is_empty() && values.len() != 2 { return Err(Error::Invalid(format!("swot {name} must have two names or be left out"))); }
        for value in values { single(value, 16, &format!("swot {name}"), true)?; }
    }
    Ok(())
}

struct Plan {
    sizes: [f64; 3],
    names: Names,
    /// The strips for the names of the columns, above the panels, and of the rows, left of them.
    top: f64,
    left: f64,
    panel: f64,
    padding: [f64; 2],
    heading: f64,
    gap: f64,
    letter: f64,
    points: [f64; 4],
    rows: [f64; 2],
}

/// The points of a panel, `gap` px apart where no caller spaces the text.
fn points(values: &[String], size: f64, gap: f64) -> Vec<RichParagraph> {
    let mut content = Rich::default();
    for value in values { content.bullet(value, size, "@dk1", (gap * 75.0).round() as u32); }
    content.finish()
}

fn plan(spec: &PartSpec, width: f64, height: f64, fit: &Fit, sizes: [f64; 3]) -> Result<(Plan, Need)> {
    let PartData::Swot { panels, .. } = &spec.data else { return Err(Error::Invalid("swot data".into())); };
    let names = names(spec)?;
    let (mut refusals, mut broken) = (Vec::new(), 0);
    let caption = fit.line(sizes[2], true)?;
    let top = if names.columns.is_empty() { 0.0 } else { caption + 8.0 };
    let left = if names.rows.is_empty() { 0.0 } else { round(fit.widest(names.rows.iter().map(String::as_str), sizes[2], true)?.min(width * 0.13) + 16.0) };
    let panel = (width - left - SEAM) / 2.0;
    let padding = fit.padding(18.0);
    let room = panel - 2.0 * padding[0];
    if room < 160.0 { return Err(too_small("the four panels")); }
    for (values, axis, place_width) in [(&names.columns, "columns", panel), (&names.rows, "rows", left - 16.0)] {
        for (index, value) in values.iter().enumerate() {
            let place = Room { what: "axis name", pointer: format!("/data/{axis}/{index}"), size: sizes[2], bold: true, width: place_width, height: if axis == "rows" { 3.0 * caption } else { caption }, advice: "shorten it" };
            refusals.extend(fit.check(spec, &place, value)?);
            broken += fit.poor(&label(value, sizes[2], "@dk1", true), place_width, false)?;
        }
    }
    let letter = if names.letters { fit.marker(fit.size(sizes[0]) * 1.45) } else { 0.0 };
    let heading_room = room - if names.letters { letter + 12.0 } else { 0.0 };
    let mut heading = letter;
    let mut tall = [0.0; 4];
    for (index, entry) in panels.iter().enumerate() {
        let line = fit.height(&label(&names.headings[index], sizes[0], "@dk1", true), heading_room)?;
        let place = Room { what: "heading", pointer: format!("/data/panels/{index}/heading"), size: sizes[0], bold: true, width: heading_room, height: fit.line(sizes[0], true)?, advice: "shorten it, enlarge the part frame" };
        refusals.extend(fit.check(spec, &place, &names.headings[index])?);
        heading = heading.max(line);
        let words = points(&entry.points, sizes[1], sizes[1] * POINT_GAP);
        tall[index] = fit.height(&words, room)?;
        broken += fit.poor(&words, room, false)?;
        for (point, value) in entry.points.iter().enumerate() {
            let place = Room { what: "point", pointer: format!("/data/panels/{index}/points/{point}"), size: sizes[1], bold: false, width: room - 18.0, height: 4096.0, advice: "shorten its longest word, enlarge the part frame" };
            refusals.extend(fit.check(spec, &place, value)?);
        }
    }
    let gap = (sizes[1] * HEAD_GAP).round();
    let need = |row: usize| heading + gap + tall[2 * row].max(tall[2 * row + 1]) + 2.0 * padding[1];
    let rows = [need(0), need(1)];
    let available = height - top - SEAM;
    let total = Need { height: rows[0] + rows[1], available, broken, size: sizes[1], refusals };
    Ok((Plan { sizes, names, top, left, panel, padding, heading, gap, letter, points: tall, rows }, total))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let PartData::Swot { panels, .. } = &spec.data else { return Ok(Vec::new()); };
    let (plan, mut need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, width, height, fit, sizes))?;
    if need.refusals.is_empty() && !need.fits() {
        // The panel with the most text decides the height of its row; name it and what a panel of this frame holds.
        let index = (0..4).max_by(|one, other| plan.points[*one].total_cmp(&plan.points[*other])).unwrap_or_default();
        let other = plan.rows[1 - index / 2];
        // The room between the points holds no text, so it counts on neither side.
        let gaps = (panels[index].points.len() - 1) as f64 * plan.sizes[1] * POINT_GAP;
        let free = (need.available - other - plan.heading - plan.gap - 2.0 * plan.padding[1] - gaps).max(0.0);
        let place = Room { what: "panel text", pointer: format!("/data/panels/{index}/points"), size: plan.sizes[1], bold: false, width: plan.panel - 2.0 * plan.padding[0] - 18.0, height: free, advice: "shorten the points or use fewer of them, enlarge the part frame" };
        need.refusals.push(fit.too_tall(spec, &place, &panels[index].points.join("\n"), plan.points[index] - gaps)?);
    }
    Ok(need.refusals)
}

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let PartData::Swot { panels, .. } = &spec.data else { return Err(Error::Invalid("swot data".into())); };
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let (plan, need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, width, height, fit, sizes))?;
    if !need.fits() { return Err(too_small("the points of the four panels")); }
    let rows = share(&even(&plan.rows, need.available), &[4096.0, 4096.0], need.available);
    // Where every panel has the room, the points stand further apart, at one distance in all four, and the headings as far from the first.
    let free = (0..4).map(|index| rows[index / 2] - plan.heading - plan.gap - 2.0 * plan.padding[1] - plan.points[index]).fold(f64::INFINITY, f64::min);
    let gaps = panels.iter().map(|panel| panel.points.len()).max().unwrap_or(1) as f64;
    let distance = plan.sizes[1] * POINT_GAP + (free * 0.6 / gaps).clamp(0.0, plan.sizes[1] * 0.6);
    let gap = plan.gap.max(distance.round());
    let marked = panels.iter().any(|panel| panel.emphasis);
    let (tint, neutral) = (pale(theme), quiet(theme));
    for (index, name) in plan.names.columns.iter().enumerate() {
        text(drawing, [left + plan.left + index as f64 * (plan.panel + SEAM), top, plan.panel, plan.top - 8.0], label(name, plan.sizes[2], "@dk2", true), TextAlign::Left, VerticalAlign::Middle);
    }
    for (index, entry) in panels.iter().enumerate() {
        let (row, column) = (index / 2, index % 2);
        let x = left + plan.left + column as f64 * (plan.panel + SEAM);
        let y = top + plan.top + if row == 1 { rows[0] + SEAM } else { 0.0 };
        // Helpful and harmful are set against each other: the helpful side has the accent. An author's own framework has it where they put it.
        let on = if marked { entry.emphasis } else { plan.names.letters && column == 0 };
        let (fill, strong) = if on { (&tint, "@accent1") } else { (&neutral, "@dk2") };
        shape(drawing, Fill::solid("roundRect", fill).rounded(corner(plan.panel, rows[row])), [x, y, plan.panel, rows[row]], None);
        let (inner, head) = (x + plan.padding[0], y + plan.padding[1]);
        let mut start = inner;
        if plan.names.letters {
            let letter = ["S", "W", "O", "T"][index];
            let sign = label_on(drawing, strong, letter, plan.sizes[0] - 2.0, "@lt1", true);
            shape(drawing, Fill::solid("roundRect", strong).rounded(CHIP), [inner, head + (plan.heading - plan.letter) / 2.0, plan.letter, plan.letter], Some((sign, TextAlign::Center, [0.0; 4])));
            start += plan.letter + 12.0;
        }
        if plan.names.given { drawing.name_next_at(format!("panels[{index}].heading"), format!("/data/panels/{index}/heading")); }
        let heading = label_on(drawing, fill, &plan.names.headings[index], plan.sizes[0], if on && !plan.names.letters { "@accent1" } else { "@dk1" }, true);
        text(drawing, [start, head, x + plan.panel - plan.padding[0] - start, plan.heading], heading, TextAlign::Left, VerticalAlign::Middle);
        drawing.name_next_at(format!("panels[{index}].points"), format!("/data/panels/{index}/points"));
        let body = head + plan.heading + gap;
        let words = points(&entry.points, plan.sizes[1], distance);
        let room = plan.panel - 2.0 * plan.padding[0];
        text(drawing, [inner, body, room - fit.slack(&words, room, false)?, y + rows[row] - plan.padding[1] - body], words, TextAlign::Left, VerticalAlign::Top);
    }
    for (index, name) in plan.names.rows.iter().enumerate() {
        let y = top + plan.top + if index == 1 { rows[0] + SEAM } else { 0.0 };
        let (words, room) = (label(name, plan.sizes[2], "@dk2", true), plan.left - 16.0);
        text(drawing, [left, y, room - fit.slack(&words, room, false)?, rows[index]], words, TextAlign::Left, VerticalAlign::Middle);
    }
    Ok(Drawn { bottom: top + height, flexible: Vec::new() })
}

/// Each panel with its points, and what its column and row stand for.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let (PartData::Swot { panels, .. }, Ok(names)) = (&spec.data, names(spec)) else { return Vec::new(); };
    panels.iter().enumerate().map(|(index, panel)| {
        let sides: Vec<&str> = names.rows.get(index / 2).into_iter().chain(names.columns.get(index % 2)).map(String::as_str).collect();
        let sides = if sides.is_empty() { String::new() } else if japanese { format!("（{}）", sides.join("、")) } else { format!(" ({})", sides.join(", ")) };
        let points: Vec<String> = panel.points.iter().map(|point| clause(point)).collect();
        format!("{}{sides}{}{}", names.headings[index], if japanese { "：" } else { ": " }, points.join(if japanese { "、" } else { "; " }))
    }).collect()
}
