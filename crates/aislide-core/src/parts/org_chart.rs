use super::briefing::{shape, too_small, Drawn, Fill, Rich};
use super::business::{items, single};
use super::fit::{largest, round, Fit, Need, Room};
use super::marks::{border, corner, pale, quiet, rail, SMALLEST};
use super::process::{identifier, unique};
use super::{Drawing, PartData, PartOverflow, PartSpec};
use crate::{design::Theme, model::{Connection, ConnectorRouting, Element, TextAlign}, rich_text::RichParagraph, Error, Result};
use serde::{Deserialize, Serialize};

/// A box of the chart: a person or a unit with its role. `id` is 1-24 ASCII letters, digits, `-` or `_`; `parent` is the `id` of the box it
/// reports to. One box has no `parent` and stands at the top. An `assistant` stands beside the top box and has nobody below it.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrgNode {
    #[schemars(length(min = 1, max = 24))] pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[schemars(length(min = 1, max = 24))] pub parent: Option<String>,
    #[schemars(length(min = 1, max = 32))] pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] #[schemars(length(max = 48))] pub role: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub emphasis: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub assistant: bool,
}

/// Text sizes to try, from the largest: a name and a role.
const SIZES: [[f64; 2]; 8] = [[24.0, 18.0], [22.0, 17.0], [20.0, 16.0], [19.0, 15.0], [18.0, 15.0], [17.0, SMALLEST], [16.0, SMALLEST], [15.0, SMALLEST]];
/// Down to this size all boxes of a level stand side by side where they fit: that shows the levels better than stacks do.
const FLAT: f64 = 17.0;
/// The least room between two boxes side by side, between a box and the ones below it, and between two boxes of a stack.
const SIDE: f64 = 18.0;
const LEVEL: [f64; 2] = [26.0, 68.0];
const STACK: [f64; 2] = [8.0, 16.0];
/// A stacked box stands right of the line that ties it to its parent.
const INDENT: f64 = 24.0;
/// A box is at most this wide, and boxes stand at most this far apart: beyond that the lines are longer than what they connect.
const WIDEST: f64 = 280.0;
const APART: f64 = 64.0;
const TALLEST: f64 = 108.0;
/// From the edge of the top box to its assistant.
const ASIDE: f64 = 36.0;
/// A box this close to the middle of the ones below it, in columns, moves over the one there: the line between them is then straight.
const SNAP: f64 = 0.3;

/// The boxes by their place in the hierarchy: the top one, its assistants, and who reports to whom in the order of the input.
struct Tree { root: usize, assistants: Vec<usize>, below: Vec<Vec<usize>> }

impl Tree {
    fn of(nodes: &[OrgNode]) -> Result<Self> {
        let place = |id: &str| nodes.iter().position(|node| node.id == id);
        let mut below = vec![Vec::new(); nodes.len()];
        let (mut root, mut assistants) = (None, Vec::new());
        for (index, node) in nodes.iter().enumerate() {
            match &node.parent {
                None => { if root.replace(index).is_some() { return Err(Error::Invalid("org_chart needs one box without a parent, the top one; a second top box needs a chart of its own".into())); } }
                Some(parent) => {
                    let parent = place(parent).ok_or_else(|| Error::Invalid(format!("org_chart nodes[{index}].parent \"{parent}\" is not the id of a node")))?;
                    if node.assistant { assistants.push(index); } else { below[parent].push(index); }
                }
            }
        }
        let root = root.ok_or_else(|| Error::Invalid("org_chart needs one box without a parent, the top one".into()))?;
        if nodes[root].assistant { return Err(Error::Invalid("org_chart: the top box cannot be an assistant".into())); }
        for &index in &assistants {
            if nodes[index].parent.as_deref() != Some(nodes[root].id.as_str()) { return Err(Error::Invalid(format!("org_chart nodes[{index}]: an assistant stands beside the top box, so its parent must be \"{}\"", nodes[root].id))); }
            if !below[index].is_empty() { return Err(Error::Invalid(format!("org_chart nodes[{index}]: nobody can report to an assistant; leave assistant out"))); }
        }
        if assistants.len() > 2 { return Err(Error::Limit("org_chart allows at most two assistants, one on each side of the top box".into())); }
        Ok(Self { root, assistants, below })
    }

    /// Whether everybody below `index` has nobody below, so that they can stand in a stack.
    fn leaves(&self, index: usize) -> bool { !self.below[index].is_empty() && self.below[index].iter().all(|child| self.below[*child].is_empty()) }
}

pub(super) fn validate(data: &PartData) -> Result<()> {
    let PartData::OrgChart { nodes } = data else { return Ok(()); };
    items(nodes.len(), 2, 15, "org_chart nodes")?;
    unique(nodes.iter().map(|node| node.id.as_str()), "org_chart node id")?;
    for (index, node) in nodes.iter().enumerate() {
        single(&node.name, 32, &format!("org_chart nodes[{index}].name"), true)?;
        single(&node.role, 48, &format!("org_chart nodes[{index}].role"), false)?;
        if let Some(parent) = &node.parent { identifier(parent, &format!("org_chart nodes[{index}].parent"))?; }
    }
    let tree = Tree::of(nodes)?;
    // Walk down from the top: a box that is not reached reports in a circle.
    let (mut level, mut reached, mut depth) = (vec![tree.root], 1 + tree.assistants.len(), 1);
    loop {
        let next: Vec<usize> = level.iter().flat_map(|index| tree.below[*index].iter().copied()).collect();
        if next.is_empty() { break; }
        reached += next.len(); depth += 1;
        if depth > 4 { return Err(Error::Limit("org_chart allows at most four levels; show a part of the organization on a slide of its own".into())); }
        level = next;
    }
    if reached != nodes.len() { return Err(Error::Invalid("org_chart nodes report to each other in a circle".into())); }
    Ok(())
}

/// Where a box stands: its center in columns, its level, its step in a stack, and the left edge of the stack in columns.
#[derive(Clone, Copy, Default)]
struct Place { center: f64, level: usize, step: usize, stack: Option<f64> }

/// The places of the boxes, and the columns they take. `per` boxes without anybody below them stand in one stack; 1 sets all side by side.
struct Arrangement { places: Vec<Place>, columns: f64 }

fn arrange(tree: &Tree, per: usize) -> Arrangement {
    fn visit(tree: &Tree, per: usize, index: usize, level: usize, start: f64, places: &mut [Place]) -> f64 {
        let below = &tree.below[index];
        // One box alone below another stands under it, not beside a line.
        let stacked = per > 1 && below.len() > 1 && tree.leaves(index);
        let columns = if below.is_empty() { 1.0 } else if stacked {
            let count = below.len().div_ceil(per);
            // Even columns: seven in two stacks are four and three.
            let tall = below.len().div_ceil(count);
            for (order, child) in below.iter().enumerate() {
                let column = start + (order / tall) as f64;
                places[*child] = Place { center: column + 0.5, level: level + 1, step: order % tall, stack: Some(column) };
            }
            count as f64
        } else {
            let mut cursor = start;
            for child in below { cursor += visit(tree, per, *child, level + 1, cursor, places); }
            cursor - start
        };
        // Over the middle between the first and the last box below it, so that a branch with many boxes does not pull its parent aside.
        let center = if below.is_empty() || stacked { start + columns / 2.0 } else {
            let middle = (places[below[0]].center + places[below[below.len() - 1]].center) / 2.0;
            below.iter().map(|child| places[*child].center).filter(|center| (center - middle).abs() <= SNAP).min_by(|one, other| (one - middle).abs().total_cmp(&(other - middle).abs())).unwrap_or(middle)
        };
        places[index] = Place { center, level, step: 0, stack: None };
        columns
    }
    let mut places = vec![Place::default(); tree.below.len()];
    let columns = visit(tree, per, tree.root, 0, 0.0, &mut places);
    Arrangement { places, columns }
}

struct Plan { sizes: [f64; 2], places: Vec<Place>, column: f64, width: f64, left: f64, height: f64, padding: [f64; 2], assistants: Vec<f64> }

impl Plan {
    /// The height of the drawing with boxes of `height` and these gaps.
    fn extent(&self, height: f64, level: f64, stack: f64) -> f64 { self.places.iter().map(|place| place.level as f64 * (height + level) + place.step as f64 * (height + stack)).fold(0.0, f64::max) + height }
}

fn content(node: &OrgNode, sizes: [f64; 2], colors: [&str; 2]) -> Vec<RichParagraph> {
    Rich::default().add(&node.name, sizes[0], colors[0], true, 200).add(&node.role, sizes[1], colors[1], false, 0).finish()
}

fn plan(spec: &PartSpec, tree: &Tree, width: f64, height: f64, fit: &Fit, (sizes, per): ([f64; 2], usize)) -> Result<(Plan, Need)> {
    let PartData::OrgChart { nodes } = &spec.data else { return Err(Error::Invalid("org_chart data".into())); };
    let Arrangement { places, columns } = arrange(tree, per);
    let center = places[tree.root].center;
    // An assistant takes the place beside the top box. The first one stands on its right.
    let sides: Vec<f64> = tree.assistants.iter().enumerate().map(|(index, _)| if index == 0 { 1.0 } else { -1.0 }).collect();
    // In columns: from the center of the top box to the far edge of an assistant is one and a half boxes and the room between them.
    let reach = 1.5 + ASIDE / (width / columns).max(1.0);
    let start = if sides.contains(&-1.0) { (center - reach).min(0.0) } else { 0.0 };
    let end = if sides.contains(&1.0) { (center + reach).max(columns) } else { columns };
    let column = (width / (end - start)).min(WIDEST + APART);
    let wide = (column - SIDE).min(WIDEST);
    let left = (width - column * (end - start)) / 2.0 - start * column;
    let padding = fit.padding(10.0);
    let (mut refusals, mut broken) = (Vec::new(), 0);
    let mut tallest = 0.0_f64;
    let name_line = fit.line(sizes[0], true)?;
    let role_line = fit.line(sizes[1], false)?;
    for (index, node) in nodes.iter().enumerate() {
        let room = wide - 2.0 * padding[0] - if places[index].stack.is_some() { INDENT } else { 0.0 };
        if room < 40.0 { refusals.push(PartOverflow { pointer: Some(format!("/data/nodes/{index}")), message: format!("{} nodes[{index}] \"{}\" has no room: {} boxes stand side by side in this frame; show fewer branches, enlarge the part frame", spec.preset, node.name, columns), missing_glyphs: false, measured: None, available: None }); continue; }
        // A name stays on one line, a role may take two.
        for (value, field, size, bold, high) in [(&node.name, "name", sizes[0], true, name_line), (&node.role, "role", sizes[1], false, 2.0 * role_line)] {
            let place = Room { what: field, pointer: format!("/data/nodes/{index}/{field}"), size, bold, width: room, height: high, advice: "shorten it, show fewer boxes side by side, enlarge the part frame" };
            refusals.extend(fit.check(spec, &place, value)?);
        }
        let words = content(node, sizes, ["@dk1", "@dk2"]);
        broken += usize::from(fit.breaks(&node.role, sizes[1], false, room)?) + fit.poor(&words, room, true)?;
        tallest = tallest.max(fit.height(&words, room)?);
    }
    let box_height = round(tallest + 2.0 * padding[1]);
    let assistants = sides.iter().map(|side| left + center * column + side * (wide + ASIDE)).collect();
    let mut planned = Plan { sizes, places, column, width: wide, left, height: box_height, padding, assistants };
    for index in &tree.assistants { planned.places[*index] = Place { center, level: 0, step: 0, stack: None }; }
    let need = Need { height: planned.extent(box_height, LEVEL[0], STACK[0]), available: height, broken, size: sizes[0], refusals };
    Ok((planned, need))
}

/// The sizes with all boxes of a level side by side, then every size with the arrangements from the flattest to the one that takes the least
/// width: stacks of two and more where only the top box has others below it, otherwise one stack below each box, then lower ones.
fn ladder(tree: &Tree) -> Vec<([f64; 2], usize)> {
    let steps: Vec<usize> = if tree.leaves(tree.root) { (1..=tree.below[tree.root].len()).collect() } else { vec![1, 15, 4, 3, 2] };
    let mut ladder: Vec<_> = SIZES.iter().filter(|sizes| sizes[0] >= FLAT).map(|sizes| (*sizes, 1)).collect();
    ladder.extend(SIZES.iter().flat_map(|sizes| steps.iter().map(|per| (*sizes, *per))));
    // Last comes what a message is about when nothing fits: the smallest size with the narrowest arrangement.
    ladder.push((SIZES[SIZES.len() - 1], if tree.leaves(tree.root) { 4 } else { 15 }));
    ladder
}

pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, fit: &Fit) -> Result<Vec<PartOverflow>> {
    let PartData::OrgChart { nodes } = &spec.data else { return Ok(Vec::new()); };
    let tree = Tree::of(nodes)?;
    let (plan, mut need) = largest(&ladder(&tree), |step| plan(spec, &tree, width, height, fit, step))?;
    if need.refusals.is_empty() && !need.fits() {
        // The rows of boxes that fit one above the other, and the first box below them.
        let row = |place: &Place| place.level + place.step + 1;
        let rows = plan.places.iter().map(row).max().unwrap_or(1);
        let fits = (1..=rows).take_while(|count| *count as f64 * plan.height + (*count - 1) as f64 * LEVEL[0].min(STACK[0]) <= need.available).count().clamp(1, rows.saturating_sub(1).max(1));
        let index = plan.places.iter().position(|place| row(place) > fits).unwrap_or(0);
        need.refusals.push(PartOverflow { pointer: Some(format!("/data/nodes/{index}")),
            message: format!("{} boxes do not fit: at {}px this frame holds {fits} of the {rows} rows of boxes that stand one below the other; show fewer boxes under one parent, leave out the roles, enlarge the part frame or, {}", spec.preset, super::fit::pixels(fit.size(plan.sizes[0])), super::fit::LOWER),
            missing_glyphs: false, measured: Some(fit.finished_height(need.height).ceil() as u32), available: Some(fit.finished_height(need.available).floor().max(0.0) as u32) });
    }
    Ok(need.refusals)
}

/// A line from the box `from` to the box `to`, each a point and, where the line is glued, the box with its connection site.
fn link(drawing: &mut Drawing, from: ([f64; 2], Option<(String, u32)>), to: ([f64; 2], Option<(String, u32)>), bend: Bend, color: &str) {
    let ((start, source), (end, target)) = (from, to);
    let (x, y) = (start[0].min(end[0]), start[1].min(end[1]));
    let (width, height) = ((start[0] - end[0]).abs(), (start[1] - end[1]).abs());
    // Below this a line is straight: a bend of less than a pixel only blurs it.
    let (aside, down) = (width > 0.5, height > 0.5);
    let share = |point: [f64; 2]| [if aside { ((point[0] - x) / width).round() } else { 0.0 }, if down { ((point[1] - y) / height).round() } else { 0.0 }];
    let (first, last) = (share(start), share(end));
    let points = match bend {
        _ if !aside || !down => vec![first, last],
        Bend::Middle => vec![first, [first[0], 0.5], [last[0], 0.5], last],
        Bend::Corner => vec![first, [first[0], last[1]], last],
    };
    let glue = |end: Option<(String, u32)>| end.map(|(element_id, site)| Connection { element_id, site });
    let id = drawing.id();
    drawing.elements.push(Element::Connector { visual: None, id, x, y, width: if aside { width } else { 0.01 }, height: if down { height } else { 0.01 }, color: color.into(), stroke_width: 1.5, arrow: false, flip_v: false, start: glue(source), end: glue(target),
        routing: Some(ConnectorRouting { points, custom: false, start_arrow: false, dashed: false }) });
}

/// How a line that goes down and aside runs: aside in the middle of its height, or down first and then aside.
#[derive(Clone, Copy)]
enum Bend { Middle, Corner }

/// The sites of a box at which lines are glued, as PowerPoint numbers them.
const LEFT: u32 = 1;
const BOTTOM: u32 = 2;
const TOP: u32 = 0;
const RIGHT: u32 = 3;

/// Fill, stroke and the colors of name and role of a box.
fn look(node: &OrgNode, place: &Place, some: bool, theme: &Theme) -> [String; 4] {
    let line = border(theme);
    let own = |fill: &str, stroke: &str, name: &str, role: &str| [fill.to_string(), stroke.to_string(), name.to_string(), role.to_string()];
    // Where a box is emphasized it alone has the accent; otherwise the top box has it, and the level below it a tint.
    if node.emphasis || !some && place.level == 0 && !node.assistant { return own("@accent1", "@accent1", "@lt1", "@lt1"); }
    if node.assistant { return own("@lt1", &line, "@dk1", "@dk2"); }
    match place.level {
        0 => own("@dk2", "@dk2", "@lt1", "@lt1"),
        1 => { let ground = if some { quiet(theme) } else { pale(theme) }; let edge = if some { line } else { mix_edge(theme) }; own(&ground, &edge, "@dk1", "@dk2") }
        _ => own("@lt1", &line, "@dk1", "@dk2"),
    }
}

fn mix_edge(theme: &Theme) -> String { super::briefing::mix("@accent1", theme, 0.55) }

pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, frame: [f64; 4], fit: &Fit) -> Result<Drawn> {
    let PartData::OrgChart { nodes } = &spec.data else { return Err(Error::Invalid("org_chart data".into())); };
    let [left, top, width, height] = frame;
    let theme = fit.theme();
    let tree = Tree::of(nodes)?;
    let (plan, need) = largest(&ladder(&tree), |step| plan(spec, &tree, width, height, fit, step))?;
    if !need.fits() { return Err(too_small("the boxes")); }
    // Boxes and gaps grow together until the drawing fills the frame or has the most air that still holds it together.
    let grown = |share: f64| [plan.height + share * (plan.height * 1.4).min(TALLEST.max(plan.height)).max(plan.height) - share * plan.height, LEVEL[0] + share * (LEVEL[1] - LEVEL[0]), STACK[0] + share * (STACK[1] - STACK[0])];
    let [tall, level, stack] = (0..=20).rev().map(|step| grown(f64::from(step) / 20.0)).find(|[tall, level, stack]| plan.extent(*tall, *level, *stack) <= height + 0.01).unwrap_or([plan.height, LEVEL[0], STACK[0]]);
    let extent = plan.extent(tall, level, stack);
    let start = top + ((height - extent) / 2.0).max(0.0);
    let some = nodes.iter().any(|node| node.emphasis);
    let bounds: Vec<[f64; 4]> = nodes.iter().enumerate().map(|(index, _)| {
        let place = plan.places[index];
        let y = start + place.level as f64 * (tall + level) + place.step as f64 * (tall + stack);
        if let Some(order) = tree.assistants.iter().position(|assistant| *assistant == index) { return [left + plan.assistants[order] - plan.width / 2.0, y, plan.width, tall]; }
        let x = left + plan.left + place.center * plan.column - plan.width / 2.0;
        if place.stack.is_some() { [x + INDENT, y, plan.width - INDENT, tall] } else { [x, y, plan.width, tall] }
    }).collect();
    let mut ids = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let [fill, stroke, name, role] = look(node, &plan.places[index], some, theme);
        let (name, role) = (drawing.readable_color(&name, &fill, plan.sizes[0], true), drawing.readable_color(&role, &fill, plan.sizes[1], false));
        ids.push(drawing.id());
        drawing.name_next_at(format!("nodes[{index}]"), format!("/data/nodes/{index}"));
        let [x, y, wide, tall] = bounds[index];
        let words = content(node, plan.sizes, [&name, &role]);
        let side = plan.padding[0] + fit.slack(&words, wide - 2.0 * plan.padding[0], true)? / 2.0;
        shape(drawing, Fill { preset: "roundRect", fill: &fill, stroke: &stroke, stroke_width: 1.0, radius: Some(corner(wide, tall)) }, [x, y, wide, tall],
            Some((words, TextAlign::Center, [side, plan.padding[1], side, plan.padding[1]])));
    }
    let color = rail(theme);
    let bottom = |index: usize| [bounds[index][0] + bounds[index][2] / 2.0, bounds[index][1] + bounds[index][3]];
    for (index, below) in tree.below.iter().enumerate() {
        let mut stacks: Vec<f64> = below.iter().filter_map(|child| plan.places[*child].stack).collect();
        stacks.dedup();
        for child in below {
            let [x, y, _, _] = bounds[*child];
            if plan.places[*child].stack.is_none() {
                link(drawing, (bottom(index), Some((ids[index].clone(), BOTTOM))), ([bottom(*child)[0], y], Some((ids[*child].clone(), TOP))), Bend::Middle, &color);
                continue;
            }
            // One stack hangs from the edge of its parent, several from a line below it.
            let from = if stacks.len() == 1 { bottom(index)[1] } else { bottom(index)[1] + level / 2.0 };
            link(drawing, ([x - INDENT / 2.0, from], None), ([x, y + tall / 2.0], Some((ids[*child].clone(), LEFT))), Bend::Corner, &color);
        }
        if stacks.len() > 1 {
            let bus = bottom(index)[1] + level / 2.0;
            let ends = below.iter().map(|child| bounds[*child][0] - INDENT / 2.0).fold([f64::INFINITY, 0.0], |[low, high], x| [low.min(x), high.max(x)]);
            link(drawing, (bottom(index), Some((ids[index].clone(), BOTTOM))), ([bottom(index)[0], bus], None), Bend::Middle, &color);
            link(drawing, ([ends[0].min(bottom(index)[0]), bus], None), ([ends[1].max(bottom(index)[0]), bus], None), Bend::Middle, &color);
        }
    }
    for (order, assistant) in tree.assistants.iter().enumerate() {
        let (own, other) = (bounds[tree.root], bounds[*assistant]);
        let y = own[1] + own[3] / 2.0;
        let (from, to, sites) = if order == 0 { (own[0] + own[2], other[0], [RIGHT, LEFT]) } else { (own[0], other[0] + other[2], [LEFT, RIGHT]) };
        link(drawing, ([from, y], Some((ids[tree.root].clone(), sites[0]))), ([to, y], Some((ids[*assistant].clone(), sites[1]))), Bend::Middle, &color);
    }
    Ok(Drawn { bottom: start + extent, flexible: Vec::new() })
}

/// Who stands at the top, then for each box who reports to it.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    let PartData::OrgChart { nodes } = &spec.data else { return Vec::new(); };
    let Ok(tree) = Tree::of(nodes) else { return Vec::new(); };
    let full = |index: usize| {
        let node = &nodes[index];
        let role = if node.role.is_empty() { String::new() } else if japanese { format!("（{}）", node.role) } else { format!(" ({})", node.role) };
        let mark = match (node.emphasis, japanese) { (false, _) => "", (true, true) => "、強調", (true, false) => ", highlighted" };
        format!("{}{role}{mark}", node.name)
    };
    let list = |indices: &[usize]| indices.iter().map(|index| full(*index)).collect::<Vec<_>>().join(if japanese { "、" } else { "; " });
    let mut sentences = vec![if japanese { format!("最上位：{}", full(tree.root)) } else { format!("At the top: {}", full(tree.root)) }];
    if !tree.assistants.is_empty() { sentences.push(if japanese { format!("補佐：{}", list(&tree.assistants)) } else { format!("Assistants: {}", list(&tree.assistants)) }); }
    // From the top down, so that each name is known before others report to it.
    let mut level = vec![tree.root];
    while !level.is_empty() {
        for index in &level {
            if tree.below[*index].is_empty() { continue; }
            sentences.push(if japanese { format!("{}の下：{}", nodes[*index].name, list(&tree.below[*index])) } else { format!("Reporting to {}: {}", nodes[*index].name, list(&tree.below[*index])) });
        }
        level = level.iter().flat_map(|index| tree.below[*index].iter().copied()).collect();
    }
    sentences
}
