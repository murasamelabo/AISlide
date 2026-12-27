use super::briefing::{field, label, shape, text, too_small, Drawn, Fill};
use super::business::{items, single};
use super::fit::{below_title, clause, even, largest, round, share, Fit, Need, Room};
use super::marks::{band, band_height, corner, disc, glyph, hairline, pale, quiet, Language, Mark, SMALLEST};
use super::{Drawing, PartData, PartOverflow, PartSpec};
use crate::{model::{TextAlign, VerticalAlign}, Error, Result};

/// Text sizes to try, from the largest: the head of a list, its items and the verdict.
const SIZES: [[f64; 3]; 7] = [[28.0, 24.0, 24.0], [24.0, 22.0, 22.0], [22.0, 20.0, 20.0], [20.0, 18.0, 18.0], [18.0, 16.0, 18.0], [17.0, 15.0, 17.0], [16.0, SMALLEST, 16.0]];
const SEAM: f64 = 16.0;
const BAND_GAP: f64 = 16.0;

struct Side<'a> { label: &'a str, items: &'a [String], list: &'static str, mark: Mark }

fn sides(spec: &PartSpec) -> Result<([Side<'_>; 2], &str)> {
    let PartData::ProsCons { pros, cons, pros_label, cons_label, verdict } = &spec.data else { return Err(Error::Invalid("pros_cons data".into())); };
    let language = Language::of(spec);
    Ok(([Side { label: language.word(pros_label, "Pros", "メリット"), items: pros, list: "pros", mark: Mark::Plus }, Side { label: language.word(cons_label, "Cons", "デメリット"), items: cons, list: "cons", mark: Mark::Dash }], verdict))
}

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::ProsCons { pros, cons, pros_label, cons_label, verdict } = data else { return Ok(()); };
    for (values, name) in [(pros, "pros"), (cons, "cons")] {
        items(values.len(), 1, 6, &format!("pros_cons {name}"))?;
        for (index, value) in values.iter().enumerate() { field(value, 100, &format!("pros_cons {name}[{index}]"), true)?; }
    }
    single(pros_label, 24, "pros_cons pros_label", false)?;
    single(cons_label, 24, "pros_cons cons_label", false)?;
    field(verdict, 120, "pros_cons verdict", false)
}

struct Plan { sizes: [f64; 3], panel: f64, padding: [f64; 2], sign: f64, head: f64, mark: f64, rows: Vec<f64>, own: [Vec<f64>; 2], band: f64, inset: [f64; 2] }

fn plan(spec: &PartSpec, width: f64, height: f64, fit: &Fit, sizes: [f64; 3]) -> Result<(Plan, Need)> {
    let (sides, verdict) = sides(spec)?;
    let (mut refusals, mut broken) = (Vec::new(), 0);
    let panel = (width - SEAM) / 2.0;
    let padding = fit.padding(18.0);
    let sign = fit.marker(fit.size(sizes[0]) * 1.4);
    let mark = fit.marker(fit.size(sizes[1]) * 0.72);
    let room = panel - 2.0 * padding[0] - mark - 14.0;
    if room < 140.0 { return Err(too_small("the two lists")); }
    let mut head = sign;
    let air = (sizes[1] * 0.34).max(6.0);
    let mut own: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for (index, side) in sides.iter().enumerate() {
        let head_room = panel - 2.0 * padding[0] - sign - 12.0;
        let line = fit.line(sizes[0], true)?;
        let place = Room { what: "list heading", pointer: format!("/data/{}_label", side.list), size: sizes[0], bold: true, width: head_room, height: line, advice: "shorten it, enlarge the part frame" };
        refusals.extend(fit.check(spec, &place, side.label)?);
        head = head.max(line);
        for (item, value) in side.items.iter().enumerate() {
            let words = label(value, sizes[1], "@dk1", false);
            let tall = fit.height(&words, room)?;
            broken += fit.poor(&words, room, false)?;
            let place = Room { what: "item", pointer: format!("/data/{}/{item}", side.list), size: sizes[1], bold: false, width: room, height: tall, advice: "shorten its longest word, enlarge the part frame" };
            refusals.extend(fit.check(spec, &place, value)?);
            own[index].push(round(tall + 2.0 * air));
        }
    }
    // The rows of both lists have one pitch, so that their rules meet across the gap; what the longer list needs decides the height.
    let rows: Vec<f64> = (0..own[0].len().max(own[1].len())).map(|row| own.iter().filter_map(|side| side.get(row)).copied().fold(0.0, f64::max)).collect();
    let (band, inset) = if verdict.is_empty() { (0.0, [0.0; 2]) } else { band_height(fit, verdict, sizes[2], width)? };
    if !verdict.is_empty() {
        let place = Room { what: "verdict", pointer: "/data/verdict".into(), size: sizes[2], bold: true, width: width - 2.0 * inset[0], height: 2.0 * fit.line(sizes[2], true)? + 1.0, advice: "shorten it to two lines" };
        refusals.extend(fit.check(spec, &place, verdict)?);
        broken += fit.poor(&label(verdict, sizes[2], "@lt1", true), place.width, false)?;
    }
    let frame = 2.0 * padding[1] + head + 8.0 + if band > 0.0 { band + BAND_GAP } else { 0.0 };
    let need = Need { height: rows.iter().sum(), available: height - frame, broken, size: sizes[1], refusals };
    Ok((Plan { sizes, panel, padding, sign, head, mark, rows, own, band, inset }, need))
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let (plan, mut need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, width, height, fit, sizes))?;
    if need.refusals.is_empty() && !need.fits() {
        let (sides, verdict) = sides(spec)?;
        let side = usize::from(plan.own[1].iter().sum::<f64>() > plan.own[0].iter().sum::<f64>());
        let fits = plan.rows.iter().scan(0.0, |total, row| { *total += row; Some(*total) }).take_while(|total| *total <= need.available + 0.01).count().min(plan.own[side].len().saturating_sub(1));
        let advice = if verdict.is_empty() { "shorten the longest items" } else { "shorten the longest items, leave out the verdict" };
        need.refusals.push(fit.too_many(spec, sides[side].list, "item", plan.sizes[1], [fits, plan.own[side].len()], [need.height, need.available], advice));
    }
    Ok(need.refusals)
}

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let [left, top, width, _] = frame;
    let theme = fit.theme();
    let (sides, verdict) = sides(spec)?;
    let (plan, need) = largest(below_title(spec, &SIZES), |sizes| plan(spec, width, frame[3], fit, sizes))?;
    if !need.fits() { return Err(too_small("the two lists")); }
    let needs = even(&plan.rows, need.available);
    let limits: Vec<f64> = needs.iter().map(|need| need.max(plan.sizes[1] * 4.2)).collect();
    let rows = share(&needs, &limits, need.available);
    let extent = 2.0 * plan.padding[1] + plan.head + 8.0 + rows.iter().sum::<f64>();
    let (tint, neutral, rule) = (pale(theme), quiet(theme), hairline(theme));
    for (index, side) in sides.iter().enumerate() {
        let x = left + index as f64 * (plan.panel + SEAM);
        let (fill, strong) = if index == 0 { (&tint, "@accent1") } else { (&neutral, "@dk2") };
        shape(drawing, Fill::solid("roundRect", fill).rounded(corner(plan.panel, extent)), [x, top, plan.panel, extent], None);
        let inner = x + plan.padding[0];
        let head = top + plan.padding[1];
        let center = [inner + plan.sign / 2.0, head + plan.head / 2.0];
        disc(drawing, center, plan.sign, strong, strong, 0.75);
        glyph(drawing, side.mark, center, plan.sign * 0.56, "@lt1");
        drawing.name_next_at(format!("{}_label", side.list), format!("/data/{}_label", side.list));
        text(drawing, [inner + plan.sign + 12.0, head, plan.panel - 2.0 * plan.padding[0] - plan.sign - 12.0, plan.head], label(side.label, plan.sizes[0], "@dk1", true), TextAlign::Left, VerticalAlign::Middle);
        let mut y = head + plan.head + 8.0;
        for (item, value) in side.items.iter().enumerate() {
            shape(drawing, Fill { preset: "rect", fill: &rule, stroke: &rule, stroke_width: 0.0, radius: None }, [inner, y - 0.4, plan.panel - 2.0 * plan.padding[0], 0.8], None);
            glyph(drawing, side.mark, [inner + plan.mark / 2.0, y + rows[item] / 2.0], plan.mark, strong);
            drawing.name_next_at(format!("{}[{item}]", side.list), format!("/data/{}/{item}", side.list));
            let words = label(value, plan.sizes[1], "@dk1", false);
            let room = plan.panel - 2.0 * plan.padding[0] - plan.mark - 14.0;
            text(drawing, [inner + plan.mark + 14.0, y, room - fit.slack(&words, room, false)?, rows[item]], words, TextAlign::Left, VerticalAlign::Middle);
            y += rows[item];
        }
    }
    let mut bottom = top + extent;
    if !verdict.is_empty() {
        band(drawing, fit, verdict, "/data/verdict", plan.sizes[2], [left, bottom + BAND_GAP, width, plan.band], plan.inset)?;
        bottom += BAND_GAP + plan.band;
    }
    Ok(Drawn { bottom, flexible: Vec::new() })
}

pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let Ok((sides, verdict)) = sides(spec) else { return Vec::new(); };
    let (colon, comma) = if japanese { ("：", "、") } else { (": ", "; ") };
    let mut sentences: Vec<String> = sides.iter().map(|side| format!("{}{colon}{}", side.label, side.items.iter().map(|item| clause(item)).collect::<Vec<_>>().join(comma))).collect();
    if !verdict.is_empty() { sentences.push(format!("{}{colon}{}", if japanese { "結論" } else { "Verdict" }, clause(verdict))); }
    sentences
}
