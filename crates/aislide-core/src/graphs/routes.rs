//! The arrows of an arranged diagram: the side and the point at which each leaves its box and reaches the other, where it bends, and where its
//! label stands. All bends lie in the gaps between the layers, so no arrow runs through a box. Arrows that belong together share a trunk.
use super::layers::{Plan, Way};

/// The sides of a box, named by the flow: `Front` faces what comes next, `Start` is the side at which the order across the flow begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Side { Front, Back, Start, End }

/// A box, along the flow and across it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Block {
    pub along: [f64; 2],
    /// Where along the flow arrows join its sides.
    pub heart: f64,
    pub across: [f64; 2],
    /// How far from the middle of a side an arrow may join it, as a share of the length of the side.
    pub share: f64,
    pub decision: bool,
}

fn middle(range: [f64; 2]) -> f64 { (range[0] + range[1]) / 2.0 }

/// The largest even number of pixels up to `step`: half of it is a whole number too, so lines stand on whole pixels.
fn whole(step: f64) -> f64 { (step / 2.0).floor() * 2.0 }

/// What the arrows run through.
pub(super) struct Field<'a> {
    pub plan: &'a Plan,
    pub blocks: &'a [Block],
    /// The place of each item across the flow, at which arrows join it.
    pub middle: &'a [f64],
    /// The free part of the gap behind each layer, and the part of it in which an arrow may bend.
    pub zones: &'a [[f64; 2]],
    pub bends: &'a [[f64; 2]],
    /// Arrows with the same number look the same and may share a trunk.
    pub looks: &'a [usize],
    /// How far the label of an arrow reaches along the flow, and across it.
    pub labels: &'a [Option<f64>],
    pub wide: &'a [Option<f64>],
    /// Headings that an arrow keeps away from: along the flow, then across it.
    pub headings: &'a [[[f64; 2]; 2]],
    /// The places between two rows of a chain, for the arrow from the one to the other.
    pub turns: &'a [f64],
    /// Where along the flow that arrow leads behind its first box and before its second one. Without such a place it uses the sides of the two
    /// that face each other.
    pub aside: &'a [[Option<f64>; 2]],
    /// The outermost places before and behind all layers, for arrows that lead around the ends of the rows.
    pub ends: [f64; 2],
    /// The end of the frame along the flow.
    pub length: f64,
}

/// The way of one arrow, from its source to its target.
#[derive(Clone, Debug)]
pub(super) struct Path {
    pub sides: [Side; 2],
    /// How far from the middle of its side each end is.
    pub offsets: [f64; 2],
    /// Along the flow and across it.
    pub points: Vec<[f64; 2]>,
}

/// In an arrow that goes on in the same direction a step of fewer pixels looks like a mistake.
pub(super) const STEP: f64 = 22.0;

impl Path {
    /// Whether the arrow looks as if it was meant to be straight.
    pub(super) fn stepped(&self) -> bool {
        self.points.windows(4).any(|way| (0..2).any(|axis| (way[2][axis] - way[1][axis]).abs() < STEP && (way[1][1 - axis] - way[0][1 - axis]) * (way[3][1 - axis] - way[2][1 - axis]) > 0.0))
    }
}

/// The part of an arrow in one row. `edge` is the number of the arrow.
struct Wire { ends: [usize; 2], lanes: Vec<usize>, stubs: [bool; 2], sides: [Side; 2], offsets: [f64; 2], back: bool, edge: usize }

/// What stands for a box where an arrow leads to the end of its row, or comes from the start of one. It takes no side of a box, like a stub.
const OPEN: usize = usize::MAX;

/// How far arrows around the ends of the rows are from each other.
pub(super) const APART: f64 = 12.0;

/// Arrows that bend at one place of a gap.
#[derive(Debug)]
struct Trunk { members: Vec<[usize; 2]>, left: Vec<f64>, right: Vec<f64>, low: f64, high: f64, labels: bool, at: f64 }

/// The free space that an arrow keeps from boxes that it does not join.
pub(super) const CLEAR: f64 = 10.0;
/// The shortest piece at the start of an arrow, and the shortest one before its head.
pub(super) const LEAD: f64 = 14.0;
/// The least length of the first piece of an arrow that leaves a box at its side.
pub(super) const EXIT: f64 = LEAD + 4.0;
pub(super) const TAIL: f64 = 20.0;
const LEVEL: f64 = 0.5;
/// Two levels that are not farther apart than this look as if they were meant to be one.
const NEARLY: f64 = 16.0;

/// A straight piece of an arrow, along the flow and across it.
type Piece = [[f64; 2]; 2];

/// How often two arrows cross.
fn crossings(paths: &[Path]) -> usize {
    let pieces: Vec<Vec<Piece>> = paths.iter().map(|path| path.points.windows(2).map(|pair| [0, 1].map(|axis| [pair[0][axis].min(pair[1][axis]), pair[0][axis].max(pair[1][axis])])).collect()).collect();
    let cross = |one: &Piece, other: &Piece| one[1][0] == one[1][1] && other[0][0] == other[0][1] && one[0][0] < other[0][0] && other[0][0] < one[0][1] && other[1][0] < one[1][0] && one[1][0] < other[1][1];
    pieces.iter().enumerate().flat_map(|(at, one)| pieces[..at].iter().map(move |other| one.iter().flat_map(|one| other.iter().map(move |other| (one, other))).filter(|(one, other)| cross(one, other) || cross(other, one)).count())).sum()
}

/// Whether two pieces run so near beside each other that they look like one line.
fn alike(one: Piece, other: Piece) -> bool {
    let sorted = |range: [f64; 2]| [range[0].min(range[1]), range[0].max(range[1])];
    (0..2).any(|axis| [one, other].iter().all(|piece| piece[axis][0] == piece[axis][1]) && (one[axis][0] - other[axis][0]).abs() < CLEAR && {
        let (one, other) = (sorted(one[1 - axis]), sorted(other[1 - axis]));
        one[0] < other[1] && other[0] < one[1]
    })
}

impl Field<'_> {
    fn clear(&self, along: [f64; 2], across: [f64; 2], except: [usize; 2]) -> bool {
        let sorted = |range: [f64; 2]| [range[0].min(range[1]), range[0].max(range[1])];
        let (along, across) = (sorted(along), sorted(across));
        let free = |other: [[f64; 2]; 2], space: f64| along[1] + space <= other[0][0] || other[0][1] + space <= along[0] || across[1] + space <= other[1][0] || other[1][1] + space <= across[0];
        self.blocks.iter().enumerate().all(|(at, block)| except.contains(&at) || free([block.along, block.across], CLEAR)) && self.headings.iter().all(|heading| free(*heading, 2.0))
    }

    /// The way of an arrow that leaves a box at the side toward `level`, goes straight to that level and runs on there to the end of its
    /// layer, if nothing is in the way. `own` are the lanes of the arrow itself, and `ways` those that others take to the sides of boxes.
    fn stub(&self, node: usize, level: f64, forward: bool, other: usize, own: &[usize], ways: &[(usize, [Piece; 2])]) -> Option<[Piece; 2]> {
        let block = &self.blocks[node];
        let side = if level < middle(block.across) { block.across[0] } else { block.across[1] };
        let least = if level < side { side - level } else { level - side };
        let layer = self.plan.items[node].first;
        let end = if forward { self.zones.get(layer).map_or(block.along[1], |zone| zone[0]) } else { layer.checked_sub(1).and_then(|gap| self.zones.get(gap)).map_or(block.along[0], |zone| zone[1]) };
        let pieces = [[[block.heart; 2], [side, level]], [[block.heart, end], [level; 2]]];
        let passed = || (self.plan.boxes..self.plan.items.len()).any(|line| !own.contains(&line) && (self.plan.items[line].first..=self.plan.items[line].last).contains(&layer) && (self.middle[line] - level).abs() < CLEAR);
        // Two that join the same side of a box are spread over it later.
        let shared = || ways.iter().any(|(joined, way)| *joined != node && way.iter().any(|one| pieces.iter().any(|other| alike(*one, *other))));
        ((level < block.across[0] || level > block.across[1]) && least >= EXIT
            && pieces.iter().all(|[along, across]| self.clear(*along, *across, [node, other])) && !passed() && !shared()).then_some(pieces)
    }

    /// The wire of each arrow. For one that goes on in the next row it is the one there, and the wires up to the end of a row follow after all
    /// others, one for each box from which such arrows come. Without `common` one of several arrows that look the same may leave its box at the
    /// side while the others start at the front, and the second answer is whether one does.
    fn wires(&self, common: bool) -> (Vec<Option<Wire>>, bool) {
        let plan = self.plan;
        let mut wires: Vec<Option<Wire>> = plan.ways.iter().enumerate().map(|(edge, way)| match way {
            Way::Through { path, back } => Some(Wire { ends: [path[0], path[path.len() - 1]], lanes: path[1..path.len() - 1].to_vec(), stubs: [false; 2], sides: [Side::Front, Side::Back], offsets: [0.0; 2], back: *back, edge }),
            Way::Round { low, lane, high, back } => Some(Wire { ends: [*low, *high], lanes: vec![*lane], stubs: [false; 2], sides: [Side::Front, Side::Back], offsets: [0.0; 2], back: *back, edge }),
            // From the line of a comb to the side of the box that faces it.
            Way::Branch { path, tooth } => {
                let out = path[0] < plan.boxes;
                let line = path[if out { path.len() - 1 } else { 0 }];
                let side = if self.middle[line] < self.middle[*tooth] { Side::Start } else { Side::End };
                Some(if out { Wire { ends: [path[0], *tooth], lanes: path[1..].to_vec(), stubs: [false, true], sides: [Side::Front, side], offsets: [0.0; 2], back: false, edge } }
                    else { Wire { ends: [*tooth, path[path.len() - 1]], lanes: path[..path.len() - 1].to_vec(), stubs: [true, false], sides: [side, Side::Back], offsets: [0.0; 2], back: false, edge } })
            }
            Way::Wrap { into, .. } => Some(Wire { ends: [OPEN, into[into.len() - 1]], lanes: into[..into.len() - 1].to_vec(), stubs: [true, false], sides: [Side::Front, Side::Back], offsets: [0.0; 2], back: false, edge }),
            Way::Beside { .. } | Way::Across { .. } | Way::Turn { .. } => None,
        }).collect();
        for (edge, way) in plan.ways.iter().enumerate() {
            let Way::Wrap { out, .. } = way else { continue; };
            if wires[plan.ways.len()..].iter().flatten().any(|wire| wire.ends[0] == out[0]) { continue; }
            wires.push(Some(Wire { ends: [out[0], OPEN], lanes: out[1..].to_vec(), stubs: [false, true], sides: [Side::Front, Side::Back], offsets: [0.0; 2], back: false, edge }));
        }
        // How many arrows use the side of a box that faces the next or the last layer.
        let count = |wires: &[Option<Wire>], node: usize, end: usize| wires.iter().flatten().filter(|wire| wire.ends[end] == node && !wire.stubs[end]).count();
        // Whether an arrow is not the only one of its look that goes past other boxes on that side of its box. Two between the same boxes stay
        // apart, and those that come on one line need one place only.
        let several = |wires: &[Option<Wire>], wire: &Wire, end: usize| {
            let before = |wire: &Wire| self.toward(wire, end) < self.middle[wire.ends[end]];
            wires.iter().flatten().any(|other| other.ends[end] == wire.ends[end] && other.ends[1 - end] != wire.ends[1 - end] && other.back == wire.back && !other.lanes.is_empty() && before(other) == before(wire) && self.looks[other.edge] == self.looks[wire.edge] && !(end == 1 && self.together(other, wire)))
        };
        let mut divided = false;
        let mut taken: Vec<(usize, Side)> = Vec::new();
        let mut ways: Vec<(usize, [Piece; 2])> = Vec::new();
        // The answers of a decision choose first, because two that leave it at one point are hard to tell apart.
        let answer = |wire: &Wire| wire.ends[0] != OPEN && !wire.back && self.blocks[wire.ends[0]].decision;
        let mut order: Vec<[usize; 2]> = wires.iter().enumerate().filter(|(_, wire)| wire.is_some()).flat_map(|(index, _)| [[index, 0], [index, 1]]).collect();
        order.sort_by_key(|[index, end]| !(*end == 0 && wires[*index].as_ref().is_some_and(answer)));
        for [index, end] in order {
            let Some(wire) = &wires[index] else { continue; };
            let (node, partner) = (wire.ends[end], wire.ends[1 - end]);
            if node == OPEN || matches!(plan.ways.get(index), Some(Way::Branch { .. })) { continue; }
            let round = |index: usize| matches!(plan.ways.get(index), Some(Way::Round { .. }));
            let carried = if end == 0 { self.carried(&wires, wire) } else { None };
            let lanes = carried.as_ref().unwrap_or(&wire.lanes);
            let next = if let Some(carried) = &carried { self.middle[carried[0]] } else { self.toward(wire, end) };
            let own = self.middle[node];
            if (next - own).abs() < LEVEL { continue; }
            let one_of = !round(index) && !(end == 0 && self.blocks[node].decision) && several(&wires, wire, end);
            let wanted = round(index) || count(&wires, node, end) > 1 && if end == 0 && self.blocks[node].decision { true } else { !(common && one_of) && !wire.lanes.is_empty() && plan.items[lanes[if end == 0 { 0 } else { lanes.len() - 1 }]].home == plan.items[node].home };
            let side = if next < own { Side::Start } else { Side::End };
            // What goes on from the front of the box, farther than this arrow and to the same side, would cross it.
            let crossed = wires.iter().enumerate().any(|(other, wire)| other != index && !round(other) && wire.as_ref().is_some_and(|wire| wire.ends[end] == node && !wire.stubs[end] && {
                let farther = self.toward(wire, end) - next;
                if side == Side::Start { farther < -LEVEL } else { farther > LEVEL }
            }));
            let layer = plan.items[node].first;
            let passing = || (plan.boxes..plan.items.len()).any(|line| !lanes.contains(&line) && (plan.items[line].first..=plan.items[line].last).contains(&layer) && (self.middle[line] - own) * (self.middle[line] - next) < 0.0);
            // Two that come on one line end at one point.
            let joined = end == 1 && wires.iter().flatten().any(|other| other.stubs[1] && other.sides[1] == side && self.together(other, wire));
            if !joined && (!wanted || !round(index) && (crossed || taken.contains(&(node, side)) || passing())) { continue; }
            let Some(way) = self.stub(node, next, end == 0, partner, lanes, &ways) else { continue; };
            divided |= one_of && !joined;
            taken.push((node, side));
            ways.push((node, way));
            let lanes = lanes.clone();
            let wire = wires[index].as_mut().expect("the wire was there");
            wire.lanes = lanes;
            wire.stubs[end] = true;
            wire.sides[end] = side;
        }
        (wires, divided)
    }

    /// An arrow from a decision to the next layer goes on with another one to the same box where that one passes between the two and looks the
    /// same. These are the lines on which it does.
    fn carried(&self, wires: &[Option<Wire>], wire: &Wire) -> Option<Vec<usize>> {
        if wire.back || !wire.lanes.is_empty() || wire.ends.contains(&OPEN) || !self.blocks[wire.ends[0]].decision { return None; }
        let (from, to) = (self.middle[wire.ends[0]], self.middle[wire.ends[1]]);
        let layer = self.plan.items[wire.ends[0]].first;
        let passing = (self.plan.boxes..self.plan.items.len()).filter(|line| (self.plan.items[*line].first..=self.plan.items[*line].last).contains(&layer) && ((self.middle[*line] - from) * (self.middle[*line] - to) < 0.0 || (self.middle[*line] - to).abs() < CLEAR));
        let nearest = passing.min_by(|one, other| (self.middle[*one] - from).abs().total_cmp(&(self.middle[*other] - from).abs()))?;
        wires.iter().flatten().filter(|other| !other.back && other.ends[1] == wire.ends[1] && self.looks[other.edge] == self.looks[wire.edge])
            .find_map(|other| other.lanes.iter().position(|lane| *lane == nearest).map(|at| other.lanes[at..].to_vec()))
    }

    /// Whether two arrows come to their box on one line.
    fn together(&self, one: &Wire, other: &Wire) -> bool { one.ends[1] == other.ends[1] && !one.lanes.is_empty() && one.lanes.last() == other.lanes.last() && self.looks[one.edge] == self.looks[other.edge] }

    /// The level that an arrow has right behind one of its ends. One that runs straight to the end of its row keeps that of its box.
    fn toward(&self, wire: &Wire, end: usize) -> f64 {
        let lane = if end == 0 { wire.lanes.first() } else { wire.lanes.last() };
        self.middle[lane.copied().unwrap_or(wire.ends[if wire.ends[1 - end] == OPEN { end } else { 1 - end }])]
    }

    /// Arrows that share a point at a box and the trunk behind it, as (box, side, arrows).
    fn stars(&self, wires: &[Option<Wire>]) -> Vec<(usize, Side, Vec<usize>)> {
        let mut found: Vec<((usize, usize, bool, usize), Vec<usize>)> = Vec::new();
        for (index, wire) in wires.iter().enumerate() {
            let Some(wire) = wire else { continue; };
            for end in 0..2 {
                if wire.stubs[end] { continue; }
                let key = (wire.ends[end], end, wire.back, self.looks[wire.edge]);
                match found.iter_mut().find(|(known, _)| *known == key) { Some((_, members)) => members.push(index), None => found.push((key, vec![index])) }
            }
        }
        found.sort_by_key(|(key, members)| (std::cmp::Reverse(members.len()), key.0, key.1));
        let mut taken: Vec<usize> = Vec::new();
        let mut stars = Vec::new();
        for ((node, end, _, _), mut members) in found {
            // An arrow between neighboring layers has one bend, so it belongs to one star only.
            members.retain(|index| !taken.contains(index));
            // Of several arrows between the same two boxes one belongs here, and the others stay apart from it.
            let mut ends: Vec<usize> = Vec::new();
            members.retain(|index| wires[*index].as_ref().is_some_and(|wire| { let new = !ends.contains(&wire.ends[1 - end]); ends.push(wire.ends[1 - end]); new }));
            if members.len() < 2 { continue; }
            taken.extend(members.iter().copied().filter(|index| wires[*index].as_ref().is_some_and(|wire| wire.lanes.is_empty())));
            stars.push((node, if end == 0 { Side::Front } else { Side::Back }, members));
        }
        stars
    }

    /// Spreads what joins one side of a box over that side, in the order in which it goes on, so that nothing crosses right at the box.
    fn ports(&self, wires: &mut [Option<Wire>], stars: &[(usize, Side, Vec<usize>)]) {
        // For each side its ports in order, the place among them that is the middle of the side, and the distance between two of them.
        let mut sides: Vec<(usize, Vec<Vec<usize>>, f64, f64)> = Vec::new();
        // The place of each arrow among those of the side at either end. Arrows side by side between two boxes have one order: where one of
        // them shares its port at one box with arrows that lead elsewhere, that decides at the other box too, in the second round.
        let mut places = vec![[0_usize; 2]; wires.len()];
        for (round, node, block) in [false, true].into_iter().flat_map(|round| self.blocks.iter().enumerate().map(move |(node, block)| (round, node, block))) {
            if round && node == 0 { sides.clear(); }
            for (end, side) in [(0, Side::Front), (1, Side::Back)] {
                let mut ports: Vec<(f64, Vec<usize>)> = stars.iter().filter(|star| star.0 == node && star.1 == side)
                    .map(|star| (star.2.iter().filter_map(|index| wires[*index].as_ref()).map(|wire| self.toward(wire, end)).sum::<f64>() / star.2.len() as f64, star.2.clone())).collect();
                for (index, wire) in wires.iter().enumerate() {
                    let Some(wire) = wire else { continue; };
                    if wire.ends[end] == node && !wire.stubs[end] && !ports.iter().any(|(_, members)| members.contains(&index)) { ports.push((self.toward(wire, end), vec![index])); }
                }
                if ports.len() < 2 { continue; }
                ports.sort_by_cached_key(|(level, members)| ((level / LEVEL).round() as i64, members.iter().map(|index| places[*index][1 - end]).min(), members.clone()));
                for (at, (_, members)) in ports.iter().enumerate() { for index in members { places[*index][end] = at; } }
                let own = self.middle[node];
                let level: Vec<usize> = ports.iter().enumerate().filter(|(_, (_, members))| members.iter().any(|index| wires[*index].as_ref().is_some_and(|wire| (self.toward(wire, end) - own).abs() < LEVEL))).map(|(at, _)| at).collect();
                let center = if level.is_empty() { (ports.len() - 1) as f64 / 2.0 } else { level.iter().sum::<usize>() as f64 / level.len() as f64 };
                let length = 2.0 * (own - block.across[0]).min(block.across[1] - own);
                let farthest = center.max((ports.len() - 1) as f64 - center);
                // Between arrows that stand far enough apart there is room for their labels.
                let labelled = ports.iter().filter(|(_, members)| members.iter().any(|index| wires[*index].as_ref().is_some_and(|wire| self.labels[wire.edge].is_some()))).count();
                // Those between others that join the same two boxes have their labels between the arrows.
                let between = ports.iter().skip(1).take(ports.len() - 2).flat_map(|(_, members)| members).filter_map(|index| wires[*index].as_ref())
                    .filter(|wire| wires.iter().flatten().filter(|other| other.ends == wire.ends).count() > 2).filter_map(|wire| self.wide[wire.edge]).fold(0.0, f64::max);
                let step = (length * block.share / farthest).min(if labelled > 2 { (between + 10.0).max(32.0) } else { 22.0 });
                sides.push((end, ports.into_iter().map(|(_, members)| members).collect(), center, whole(step)));
            }
            if !round { continue; }
            for side in [Side::Start, Side::End] {
                // From the left: what goes back, the nearest lane first, then what goes on, the farthest first.
                let mut ports: Vec<(i32, f64, Vec<[usize; 2]>)> = Vec::new();
                for (index, wire) in wires.iter().enumerate() {
                    let Some(wire) = wire else { continue; };
                    for end in 0..2 {
                        if wire.ends[end] != node || !wire.stubs[end] || wire.sides[end] != side { continue; }
                        let known = ports.iter_mut().find(|port| end == 1 && port.2.iter().any(|[other, known]| *known == 1 && wires[*other].as_ref().is_some_and(|other| self.together(other, wire))));
                        if let Some(port) = known { port.2.push([index, end]); continue; }
                        let far = (self.toward(wire, end) - self.middle[node]).abs();
                        ports.push(if end == 0 { (1, -far, vec![[index, end]]) } else { (-1, far, vec![[index, end]]) });
                    }
                }
                let beside = self.plan.ways.iter().enumerate().any(|(at, way)| match way {
                    Way::Beside { one, other } | Way::Across { one, other } => [*one, *other].contains(&node) && {
                        let partner = if *one == node { *other } else { *one };
                        (self.middle[partner] < self.middle[node]) == (side == Side::Start)
                    },
                    Way::Turn { from, to } => if side == Side::End { *from == node && self.aside[at][0].is_none() } else { *to == node && self.aside[at][1].is_none() },
                    Way::Through { .. } | Way::Round { .. } | Way::Branch { .. } | Way::Wrap { .. } => false,
                });
                if ports.len() + usize::from(beside) < 2 { continue; }
                if beside { ports.push((0, 0.0, Vec::new())); }
                ports.sort_by(|one, other| one.0.cmp(&other.0).then(one.1.total_cmp(&other.1)).then(one.2.cmp(&other.2)));
                let center = ports.iter().position(|port| port.0 == 0).map_or((ports.len() - 1) as f64 / 2.0, |at| at as f64);
                let farthest = center.max((ports.len() - 1) as f64 - center);
                let step = whole((2.0 * (block.heart - block.along[0]).min(block.along[1] - block.heart) * block.share / farthest).min(28.0));
                for (at, (_, _, members)) in ports.iter().enumerate() { for [index, end] in members { if let Some(wire) = wires[*index].as_mut() { wire.offsets[*end] = (at as f64 - center) * step; } } }
            }
        }
        // Arrows side by side between two boxes are straight, so both sides that they join have the same distances.
        for _ in 0..3 {
            for one in 0..sides.len() {
                for other in 0..sides.len() {
                    if sides[one].0 == sides[other].0 { continue; }
                    let common = sides[one].1.iter().flatten().filter(|index| sides[other].1.iter().flatten().any(|known| known == *index)).count();
                    if common > 1 { let step = sides[one].3.min(sides[other].3); sides[one].3 = step; sides[other].3 = step; }
                }
            }
        }
        for (end, ports, center, step) in &sides {
            for (at, members) in ports.iter().enumerate() {
                for index in members { if let Some(wire) = wires[*index].as_mut() { wire.offsets[*end] = (at as f64 - center) * step; } }
            }
        }
    }

    /// A bend of a few pixels looks like a mistake. Where the side of a box has room for it, the port moves to the level at which its arrow
    /// goes on, and with it all arrows that share the port.
    fn straighten(&self, wires: &mut [Option<Wire>]) {
        for (index, end) in (0..wires.len()).flat_map(|index| [(index, 1), (index, 0)]) {
            let Some(wire) = &wires[index] else { continue; };
            if wire.stubs[end] || wire.lanes.is_empty() && wire.stubs[1 - end] { continue; }
            let (node, own) = (wire.ends[end], wire.offsets[end]);
            let bend = if wire.lanes.is_empty() { self.port(wire, 1 - end) } else { self.toward(wire, end) } - self.port(wire, end);
            let block = &self.blocks[node];
            let length = 2.0 * (self.middle[node] - block.across[0]).min(block.across[1] - self.middle[node]);
            let wanted = own + bend;
            if bend.abs() <= LEVEL || bend.abs() > NEARLY || wanted.abs() > length * block.share { continue; }
            let fits = wires.iter().enumerate().filter(|(other, _)| *other != index).filter_map(|(_, wire)| wire.as_ref()).filter(|wire| wire.ends[end] == node && !wire.stubs[end]).all(|wire| {
                let other = wire.offsets[end];
                if other == own { (self.toward(wire, end) - self.port(wire, end)).abs() > LEVEL } else { (other - wanted).abs() >= CLEAR && (other < own) == (other < wanted) }
            });
            if !fits { continue; }
            for wire in wires.iter_mut().flatten().filter(|wire| wire.ends[end] == node && !wire.stubs[end] && wire.offsets[end] == own) { wire.offsets[end] = wanted; }
        }
    }

    fn port(&self, wire: &Wire, end: usize) -> f64 { self.middle[wire.ends[end]] + if wire.stubs[end] { 0.0 } else { wire.offsets[end] } }

    /// The levels of an arrow from its first box to its last, each with the layer that it is in.
    fn levels(&self, wire: &Wire) -> Vec<f64> {
        let mut levels = Vec::new();
        if !wire.stubs[0] { levels.push(self.port(wire, 0)); }
        levels.extend(wire.lanes.iter().map(|lane| self.middle[*lane]));
        if wire.ends[1] != OPEN && (!wire.stubs[1] || wire.lanes.is_empty()) { levels.push(self.port(wire, 1)); }
        levels
    }

    /// The gap in which the arrow changes from each of its levels to the next.
    fn gaps(&self, wire: &Wire) -> Vec<usize> {
        let mut gaps = Vec::new();
        if !wire.stubs[0] && !(wire.ends[1] == OPEN && wire.lanes.is_empty()) { gaps.push(self.plan.items[wire.ends[0]].last); }
        for (at, lane) in wire.lanes.iter().enumerate() { if at + 1 < wire.lanes.len() { gaps.push(self.plan.items[*lane].last); } }
        if !wire.stubs[1] && !wire.lanes.is_empty() { gaps.push(self.plan.items[wire.ends[1]].first - 1); }
        gaps
    }

    /// Finds where the arrows bend. Those whose trunks would lie on each other get tracks of their own, in the order that crosses least.
    /// Returns the trunks of each gap and how many tracks they take there.
    fn trunks(&self, wires: &[Option<Wire>], stars: &[(usize, Side, Vec<usize>)]) -> (Vec<Vec<Trunk>>, Vec<usize>) {
        let mut trunks: Vec<Vec<Trunk>> = self.zones.iter().map(|_| Vec::new()).collect();
        let mut done: Vec<[usize; 2]> = Vec::new();
        let mut add = |gap: usize, members: Vec<[usize; 2]>| {
            let levels: Vec<[f64; 2]> = members.iter().filter_map(|[index, at]| wires[*index].as_ref().map(|wire| { let levels = self.levels(wire); [levels[*at], levels[at + 1]] })).collect();
            let low = levels.iter().flatten().copied().fold(f64::INFINITY, f64::min);
            let high = levels.iter().flatten().copied().fold(f64::NEG_INFINITY, f64::max);
            let labels = members.iter().any(|[index, _]| wires[*index].as_ref().is_some_and(|wire| self.labels[wire.edge].is_some()));
            if high - low > LEVEL { trunks[gap].push(Trunk { left: levels.iter().map(|level| level[0]).collect(), right: levels.iter().map(|level| level[1]).collect(), members, low, high, labels, at: 0.0 }); }
        };
        for (_, side, members) in stars {
            // What comes from the side of a decision runs straight to the box and has no bend that it could share.
            let members: Vec<[usize; 2]> = members.iter().filter_map(|index| { let last = self.gaps(wires[*index].as_ref()?).len().checked_sub(1)?; Some([*index, if *side == Side::Front { 0 } else { last }]) }).collect();
            let Some(gap) = members.first().and_then(|[index, at]| wires[*index].as_ref().map(|wire| self.gaps(wire)[*at])) else { continue; };
            done.extend(&members);
            add(gap, members);
        }
        for (index, wire) in wires.iter().enumerate() {
            let Some(wire) = wire else { continue; };
            for (at, gap) in self.gaps(wire).into_iter().enumerate() { if !done.contains(&[index, at]) { add(gap, vec![[index, at]]); } }
        }
        let tracks = trunks.iter_mut().enumerate().map(|(gap, trunks)| self.tracks(gap, trunks)).collect();
        (trunks, tracks)
    }

    fn tracks(&self, gap: usize, trunks: &mut Vec<Trunk>) -> usize {
        // What it costs when the first trunk stands before the second: the lines that cross, and those that would lie on each other.
        let cost = |first: &Trunk, second: &Trunk| {
            let inside = |level: &f64, trunk: &Trunk| *level > trunk.low + LEVEL && *level < trunk.high - LEVEL;
            first.right.iter().filter(|level| inside(level, second)).count() + second.left.iter().filter(|level| inside(level, first)).count()
                + 4 * first.right.iter().flat_map(|one| second.left.iter().map(move |other| (one - other).abs())).filter(|apart| *apart < 6.0).count()
        };
        // Those that go up first, the one that starts highest in front: nothing crosses then in the usual cases.
        trunks.sort_by(|one, other| one.low.total_cmp(&other.low).then(one.high.total_cmp(&other.high)));
        for _ in 0..trunks.len().min(12) {
            let mut moved = false;
            for from in 0..trunks.len() {
                let mut best = (0_isize, from);
                for step in [-1_isize, 1] {
                    let (mut gain, mut at) = (0_isize, from as isize + step);
                    while at >= 0 && (at as usize) < trunks.len() {
                        let (one, other) = (&trunks[from], &trunks[at as usize]);
                        gain += (cost(other, one) as isize - cost(one, other) as isize) * -step;
                        if gain > best.0 { best = (gain, at as usize); }
                        at += step;
                    }
                }
                if best.1 != from { let trunk = trunks.remove(from); trunks.insert(best.1, trunk); moved = true; }
            }
            if !moved { break; }
        }
        // Trunks that share no level can stand one above the other, so each takes the first track that is free behind those that it meets.
        let meets = |one: &Trunk, other: &Trunk| one.low < other.high + CLEAR && other.low < one.high + CLEAR;
        let mut depth: Vec<usize> = Vec::new();
        let mut group: Vec<usize> = (0..trunks.len()).collect();
        for at in 0..trunks.len() {
            depth.push((0..at).filter(|before| meets(&trunks[*before], &trunks[at])).map(|before| depth[before] + 1).max().unwrap_or(0));
            for before in 0..at { if meets(&trunks[before], &trunks[at]) { let (from, to) = (group[at], group[before]); for known in &mut group { if *known == from { *known = to; } } } }
        }
        let (zone, free) = (self.bends[gap], self.zones[gap]);
        for at in 0..trunks.len() {
            let members = (0..trunks.len()).filter(|other| group[*other] == group[at]);
            let count = members.clone().map(|other| depth[other]).max().unwrap_or(0) + 1;
            let labels = members.clone().any(|other| trunks[other].labels);
            // Where several arrows meet in one, each is alone before the trunk, not behind it.
            let fan_in = members.clone().any(|other| trunks[other].labels && trunks[other].members.len() > 1 && trunks[other].right.windows(2).all(|pair| (pair[0] - pair[1]).abs() < LEVEL));
            // Several trunks in a narrow gap take some of the way that each arrow otherwise keeps before its first bend and before its head.
            let zone = if count > 1 && (zone[1] - zone[0]) / ((count - 1) as f64) < 10.0 { [zone[0].min(free[0] + 6.0), zone[1].max(free[1] - 12.0)] } else { zone };
            let width = zone[1] - zone[0];
            let step = if count > 1 { (width / (count - 1) as f64).clamp(0.0, 16.0) } else { 0.0 };
            let taken = step * (count - 1) as f64;
            // A label stands on the piece that belongs to its arrow alone, which gets the room.
            let start = if !labels { (free[0] + free[1] - taken) / 2.0 } else if fan_in { zone[1] - taken } else { zone[0] };
            trunks[at].at = (start.clamp(zone[0].min(middle(zone)), (zone[1] - taken).max(middle(zone))) + step * depth[at] as f64).round();
        }
        depth.into_iter().max().map_or(0, |last| last + 1)
    }

    /// The ways of the arrows, and how many of them bend beside each other in each gap.
    pub(super) fn paths(&self) -> (Vec<Path>, Vec<usize>) {
        let (wires, divided) = self.wires(false);
        let found = self.along(wires);
        if !divided { return found; }
        // Several equal arrows of one box are read as one, so they have a trunk in common wherever that crosses no more.
        let common = self.along(self.wires(true).0);
        if crossings(&common.0) > crossings(&found.0) { found } else { common }
    }

    fn along(&self, mut wires: Vec<Option<Wire>>) -> (Vec<Path>, Vec<usize>) {
        let stars = self.stars(&wires);
        self.ports(&mut wires, &stars);
        self.straighten(&mut wires);
        let (trunks, tracks) = self.trunks(&wires, &stars);
        let bend = |index: usize, at: usize, gap: usize| trunks[gap].iter().find(|trunk| trunk.members.contains(&[index, at])).map_or(middle(self.zones[gap]), |trunk| trunk.at);
        let end = |wire: &Wire, end: usize| {
            let block = &self.blocks[wire.ends[end]];
            match wire.sides[end] {
                Side::Front => [block.along[1], self.port(wire, end)],
                Side::Back => [block.along[0], self.port(wire, end)],
                Side::Start => [block.heart + wire.offsets[end], block.across[0]],
                Side::End => [block.heart + wire.offsets[end], block.across[1]],
            }
        };
        let offset = |wire: &Wire, end: usize| { let block = &self.blocks[wire.ends[end]]; if wire.stubs[end] { block.heart + wire.offsets[end] - middle(block.along) } else { self.port(wire, end) - middle(block.across) } };
        // The way of a wire between its boxes.
        let run = |index: usize, wire: &Wire| {
            let levels = self.levels(wire);
            let mut points = Vec::new();
            if wire.ends[0] != OPEN {
                points.push(end(wire, 0));
                if wire.stubs[0] { points.push([points[0][0], levels[0]]); }
            }
            for (at, gap) in self.gaps(wire).into_iter().enumerate() {
                if (levels[at] - levels[at + 1]).abs() <= LEVEL { continue; }
                let bend = bend(index, at, gap);
                points.extend([[bend, levels[at]], [bend, levels[at + 1]]]);
            }
            if wire.ends[1] != OPEN {
                let last = end(wire, 1);
                if wire.stubs[1] { points.push([last[0], levels[levels.len() - 1]]); }
                points.push(last);
            }
            points
        };
        let paths = self.plan.ways.iter().enumerate().map(|(index, way)| match (way, &wires[index]) {
            (Way::Beside { one, other } | Way::Across { one, other }, _) => self.beside(index, *one, *other),
            (Way::Turn { from, to }, _) => self.turn(index, *from, *to),
            (Way::Wrap { out, into }, Some(wire)) => {
                let (at, first) = wires.iter().enumerate().skip(self.plan.ways.len()).find_map(|(at, wire)| wire.as_ref().filter(|wire| wire.ends[0] == out[0]).map(|wire| (at, wire))).expect("the row of such an arrow has a wire for it");
                let [start, stop, track] = self.around(out[out.len() - 1], into[0]);
                let mut points = run(at, first);
                let (before, behind) = (self.levels(first), self.levels(wire));
                points.extend([[stop, before[before.len() - 1]], [stop, track], [start, track], [start, behind[0]]]);
                points.extend(run(index, wire));
                Path { sides: [first.sides[0], wire.sides[1]], offsets: [offset(first, 0), offset(wire, 1)], points: simple(points) }
            }
            (Way::Through { .. } | Way::Round { .. } | Way::Branch { .. } | Way::Wrap { .. }, None) => unreachable!("every arrow between layers has a wire"),
            (_, Some(wire)) => {
                let mut path = Path { sides: wire.sides, offsets: [offset(wire, 0), offset(wire, 1)], points: simple(run(index, wire)) };
                if wire.back { path.sides.reverse(); path.offsets.reverse(); path.points.reverse(); }
                path
            }
        }).collect();
        (paths, tracks)
    }

    /// Straight from a box to the one beside it, past the heading of a group on the way. Several of them stand next to each other.
    fn beside(&self, index: usize, from: usize, to: usize) -> Path {
        let alike: Vec<usize> = self.plan.ways.iter().enumerate().filter(|(_, way)| matches!(way, Way::Beside { one, other } | Way::Across { one, other } if [*one, *other] == [from, to] || [*other, *one] == [from, to])).map(|(at, _)| at).collect();
        let place = |index: usize| alike.iter().position(|at| *at == index).unwrap_or(0) as f64 - (alike.len() - 1) as f64 / 2.0;
        let (one, other) = (&self.blocks[from], &self.blocks[to]);
        let length = (one.along[1] - one.along[0]).min(other.along[1] - other.along[0]);
        let share = one.share.min(other.share);
        let step = whole(28.0_f64.min(length * 0.3).min(2.0 * length * share / (alike.len() - 1).max(1) as f64));
        let down = middle(one.across) < middle(other.across);
        let heart = one.heart;
        let across = if down { [one.across[1], other.across[0]] } else { [other.across[1], one.across[0]] };
        let passes = |shift: f64| alike.iter().all(|index| self.headings.iter().all(|[along, level]| {
            let at = heart + place(*index) * step + shift;
            at < along[0] - CLEAR || at > along[1] + CLEAR || across[1] <= level[0] || across[0] >= level[1]
        }));
        let most = (length * share - place(alike[alike.len() - 1]) * step).max(0.0);
        // The labels of two arrows stand on the outer sides of them, where the frame may end.
        let (first, last) = (alike[0], alike[alike.len() - 1]);
        let reach = |index: usize| self.labels[index].map_or(0.0, |reach| reach + 5.0);
        let stands = |shift: f64| first == last || (heart + place(first) * step + shift >= reach(first) && heart + place(last) * step + shift + reach(last) <= self.length);
        let shifts = || (0..=(most / 2.0) as usize).flat_map(|far| [far as f64 * 2.0, far as f64 * -2.0]);
        let shift = shifts().find(|shift| shift.abs() <= CLEAR + 6.0 && passes(*shift) && stands(*shift)).or_else(|| shifts().find(|shift| passes(*shift))).unwrap_or(0.0);
        let along = heart + place(index) * step + shift;
        Path { sides: if down { [Side::End, Side::Start] } else { [Side::Start, Side::End] }, offsets: [along - middle(one.along), along - middle(other.along)], points: vec![[along, one.across[usize::from(down)]], [along, other.across[usize::from(!down)]]] }
    }

    /// Where an arrow runs around the end of its row: its places before and behind all layers, and its level between the rows. What stands higher
    /// in its row runs farther out at the end of it and nearer to the boxes at the start of the next one, so that no two of them cross.
    fn around(&self, out: usize, into: usize) -> [f64; 3] {
        let row = self.plan.wraps.iter().find(|wrap| wrap[1..] == [out, into]).map_or(0, |wrap| wrap[0]);
        let strands = self.plan.strands(row);
        let (place, last) = (strands.iter().position(|item| *item == out).unwrap_or(0) as f64, (strands.len() - 1) as f64);
        [self.ends[0] + (last - place) * APART, self.ends[1] - place * APART, self.turns[row] + (last / 2.0 - place) * APART]
    }

    /// To the row below: down into the space between the rows, back to the start of the next one, and down to it. See `aside` for the other ways
    /// into that space and out of it.
    fn turn(&self, index: usize, from: usize, to: usize) -> Path {
        let (one, other) = (&self.blocks[from], &self.blocks[to]);
        let level = self.turns.iter().copied().find(|turn| *turn > one.across[1] && *turn < other.across[0]).unwrap_or((one.across[1] + other.across[0]) / 2.0);
        let (start, end, out, into) = (one.heart, other.heart, self.middle[from], self.middle[to]);
        let (first, left, mut points) = match self.aside[index][0] {
            Some(behind) => (Side::Front, out - middle(one.across), vec![[one.along[1], out], [behind, out], [behind, level]]),
            None => (Side::End, start - middle(one.along), vec![[start, one.across[1]], [start, level]]),
        };
        let (last, joined, rest) = match self.aside[index][1] {
            Some(before) => (Side::Back, into - middle(other.across), vec![[before, level], [before, into], [other.along[0], into]]),
            None => (Side::Start, end - middle(other.along), vec![[end, level], [end, other.across[0]]]),
        };
        points.extend(rest);
        Path { sides: [first, last], offsets: [left, joined], points: simple(points) }
    }
}

/// `points` without those in the middle of a straight piece.
fn simple(points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let mut kept: Vec<[f64; 2]> = Vec::new();
    for point in points {
        if kept.last().is_some_and(|last| (last[0] - point[0]).abs() < 1e-6 && (last[1] - point[1]).abs() < 1e-6) { continue; }
        while kept.len() > 1 && (0..2).any(|axis| (kept[kept.len() - 1][axis] - point[axis]).abs() < 1e-6 && (kept[kept.len() - 2][axis] - point[axis]).abs() < 1e-6) { kept.pop(); }
        kept.push(point);
    }
    kept
}

/// How far `count` trunks in one gap are from each other at most.
pub(super) fn apart(free: [f64; 2], count: usize) -> f64 { (free[1] - free[0] - 18.0) / count.saturating_sub(1).max(1) as f64 }

/// How many tracks the arrows need in each gap, told from the order alone, before any size is known.
pub(super) fn tracks(plan: &Plan, rails: &[usize]) -> Vec<usize> {
    plan.links.iter().map(|links| {
        let bent: Vec<[usize; 2]> = links.iter().copied().filter(|[one, other]| rails[*one] != rails[*other]).collect();
        let fan = |side: usize, item: usize| bent.iter().filter(|link| link[side] == item).count();
        let mut trunks: Vec<((usize, usize), [usize; 2])> = Vec::new();
        for link in &bent {
            let key = if fan(0, link[0]) >= fan(1, link[1]) { (0, link[0]) } else { (1, link[1]) };
            let reach = [plan.rank[link[0]].min(plan.rank[link[1]]), plan.rank[link[0]].max(plan.rank[link[1]])];
            match trunks.iter_mut().find(|(known, _)| *known == key) { Some((_, known)) => *known = [known[0].min(reach[0]), known[1].max(reach[1])], None => trunks.push((key, reach)) }
        }
        trunks.iter().map(|(_, [start, _])| trunks.iter().filter(|(_, reach)| reach[0] <= *start && *start < reach[1]).count()).max().unwrap_or(0)
    }).collect()
}

/// Where a label stands: the share of the way of its arrow, the side of the line, the distance from it, and the frame that this gives.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spot { pub position: f64, pub above: bool, pub offset: f64, pub frame: [f64; 4], /** Two for each thing that the frame lies on, and one where another arrow takes the same way. */ pub harm: usize }

fn overlaps(one: [f64; 4], other: [f64; 4], space: f64) -> bool {
    one[0] < other[0] + other[2] + space && other[0] < one[0] + one[2] + space && one[1] < other[1] + other[3] + space && other[1] < one[1] + one[3] + space
}

/// The frame of a segment of a line.
fn strip(pair: &[[f64; 2]]) -> [f64; 4] { [pair[0][0].min(pair[1][0]), pair[0][1].min(pair[1][1]), (pair[0][0] - pair[1][0]).abs(), (pair[0][1] - pair[1][1]).abs()] }

/// How far a frame reaches beyond the lines on which its left part lies.
pub(super) fn reach(frame: [f64; 4], lines: &[Vec<[f64; 2]>]) -> f64 {
    lines.iter().flat_map(|line| line.windows(2)).map(strip).filter(|line| overlaps(frame, *line, 0.0)).map(|line| line[0] + line[2] - frame[0]).fold(0.0, f64::max)
}

/// Finds a place for a label of `size` beside the line `points`, on the slide. It keeps off `solid` (boxes, headings, borders of groups and
/// other labels) and off every line, and it stays inside `area`. `own` has the piece of the way that this arrow shares with no other one:
/// a label there cannot be taken for that of another arrow. With `near` it stands at the start of that piece, otherwise in its middle. Where
/// there is no room for it, the label rather stands beside the rest of the way than on something.
pub(super) fn spot(points: &[[f64; 2]], size: [f64; 2], own: [f64; 2], near: bool, solid: &[[f64; 4]], lines: &[Vec<[f64; 2]>], area: [f64; 4]) -> Option<Spot> {
    let lengths: Vec<f64> = points.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs() + (pair[1][1] - pair[0][1]).abs()).collect();
    let total: f64 = lengths.iter().sum();
    let own = [own[0] * total, own[1] * total];
    let mut found: Vec<(f64, Spot)> = Vec::new();
    let mut start = 0.0_f64;
    for (pair, length) in points.windows(2).zip(&lengths) {
        let flat = (pair[1][1] - pair[0][1]).abs() < 1e-6;
        let (along, deep) = if flat { (size[0], size[1]) } else { (size[1], size[0]) };
        let (whole, alone) = ([start, start + length], [start.max(own[0]), (start + length).min(own[1])]);
        let ranges = [(alone, 0), (whole, 1)].into_iter().filter(|(range, shared)| range[1] > range[0] && (*shared == 0 || *range != alone));
        for (range, shared, step) in ranges.flat_map(|(range, shared)| (0..=12).map(move |step| (range, shared, step))) {
            // The middle of the piece first, then to both sides of it.
            let share = 0.5 + if step % 2 == 0 { 0.5 } else { -0.5 } * (step as f64 / 2.0).ceil() / 6.0 * 0.92;
            let at = range[0] + (range[1] - range[0]) * share;
            let point = [pair[0][0] + (pair[1][0] - pair[0][0]) * ((at - start) / length), pair[0][1] + (pair[1][1] - pair[0][1]) * ((at - start) / length)];
            for above in [true, false] {
                for offset in [5.0, 9.0, 14.0] {
                    let away = deep / 2.0 + offset;
                    let center = if flat { [point[0], point[1] + if above { -away } else { away }] } else { [point[0] + if above { away } else { -away }, point[1]] };
                    let frame = [center[0] - size[0] / 2.0, center[1] - size[1] / 2.0, size[0], size[1]];
                    if frame[0] < area[0] || frame[1] < area[1] || frame[0] + frame[2] > area[0] + area[2] || frame[1] + frame[3] > area[1] + area[3] { continue; }
                    // What a label misses at the ends of its piece, how far it is from its best place, and the side on which one looks for it.
                    let beyond = ((at - along / 2.0) - range[0]).min(0.0).abs() + (range[1] - (at + along / 2.0)).min(0.0).abs();
                    let far = if near { (at - own[0] - along / 2.0).abs() } else { (at - (own[0] + own[1]) / 2.0).abs() * 0.5 };
                    let price = beyond * 1.5 + far + (offset - 5.0) * 1.5 + if above { 0.0 } else { 6.0 } + if flat { 0.0 } else { 4.0 };
                    found.push((price, Spot { position: (at / total).clamp(0.0, 1.0), above, offset, frame, harm: shared }));
                }
            }
        }
        start += length;
    }
    found.sort_by(|one, other| one.0.total_cmp(&other.0));
    let covers = |frame: [f64; 4], space: f64| {
        solid.iter().filter(|other| overlaps(frame, **other, space)).count() + lines.iter().flat_map(|line| line.windows(2)).filter(|pair| overlaps(frame, strip(pair), space)).count()
    };
    for space in [3.0, 0.0] {
        if let Some((_, spot)) = found.iter().find(|(_, spot)| spot.harm == 0 && covers(spot.frame, space) == 0) { return Some(*spot); }
    }
    found.into_iter().map(|(price, spot)| (price, Spot { harm: spot.harm + 2 * covers(spot.frame, 0.0), ..spot })).min_by(|one, other| one.1.harm.cmp(&other.1.harm).then(one.0.total_cmp(&other.0))).map(|(_, spot)| spot)
}

#[cfg(test)]
mod tests {
    use super::super::layers::{layers, level, Layers, Net};
    use super::*;

    /// The ways of the arrows between boxes of 120x60 in layers that are 200 apart, which leaves 80 behind each. `levels` has the middle of
    /// each box across the flow. Also returned: how many arrows bend beside each other in each gap.
    fn drawn(net: &Net, cuts: &[usize], levels: &[f64], decision: Option<usize>, aside: [Option<f64>; 2]) -> (Vec<Path>, Vec<usize>) { drawn_with(net, &layers(net, false), cuts, levels, decision, aside, &[]) }

    /// The outermost places are 4 and 36 pixels away from the boxes, and what leads to the next row runs at 250.
    fn drawn_with(net: &Net, layers: &Layers, cuts: &[usize], levels: &[f64], decision: Option<usize>, aside: [Option<f64>; 2], headings: &[[[f64; 2]; 2]]) -> (Vec<Path>, Vec<usize>) {
        let plan = Plan::new(net, layers, cuts, &(0..net.home.len()).map(|node| decision == Some(node)).collect::<Vec<_>>());
        let blocks: Vec<Block> = (0..net.home.len()).map(|node| {
            let start = plan.items[node].first as f64 * 200.0 + 40.0;
            Block { along: [start, start + 120.0], heart: start + 60.0, across: [levels[node] - 30.0, levels[node] + 30.0], share: if decision == Some(node) { 0.22 } else { 0.36 }, decision: decision == Some(node) }
        }).collect();
        let gaps = plan.items.iter().map(|item| item.last).max().unwrap_or(0);
        let zones: Vec<[f64; 2]> = (0..gaps).map(|gap| [gap as f64 * 200.0 + 160.0, gap as f64 * 200.0 + 240.0]).collect();
        let bends: Vec<[f64; 2]> = zones.iter().map(|zone| [zone[0] + LEAD, zone[1] - TAIL]).collect();
        let count = net.arrows.len();
        Field { plan: &plan, blocks: &blocks, middle: levels, zones: &zones, bends: &bends, looks: &vec![0; count], labels: &vec![None; count], wide: &vec![None; count], headings, turns: &vec![250.0; cuts.len()], aside: &vec![aside; count], ends: [4.0, gaps as f64 * 200.0 + 196.0], length: gaps as f64 * 200.0 + 200.0 }.paths()
    }

    fn net(boxes: usize, arrows: &[[usize; 2]]) -> Net { Net { home: vec![0; boxes], around: vec![0], arrows: arrows.to_vec(), combs: 0 } }

    #[test]
    fn arrows_into_one_box_share_their_last_piece_and_a_second_one_from_the_same_box_stays_beside_it() {
        let (paths, tracks) = drawn(&net(4, &[[0, 3], [1, 3], [2, 3], [1, 3]]), &[], &[50.0, 150.0, 250.0, 150.0], None, [None; 2]);
        let end = |arrow: usize| paths[arrow].points[paths[arrow].points.len() - 1];
        assert_eq!((end(0), end(0)), (end(1), end(2)), "one point for all that come together");
        assert_eq!(paths[0].points[1][0], paths[2].points[1][0], "one trunk");
        assert_eq!(tracks, [1]);
        // The two arrows between the same boxes are straight and apart from each other.
        assert_eq!((paths[1].points.len(), paths[3].points.len()), (2, 2));
        assert!((end(1)[1] - end(3)[1]).abs() >= 8.0, "{:?} {:?}", end(1), end(3));
    }

    #[test]
    fn a_decision_sends_an_answer_out_at_its_side() {
        let (paths, _) = drawn(&net(4, &[[0, 1], [1, 2], [1, 3]]), &[], &[100.0, 100.0, 100.0, 250.0], Some(1), [None; 2]);
        assert_eq!((paths[1].sides, paths[1].points.len()), ([Side::Front, Side::Back], 2), "the way on is straight");
        assert_eq!((paths[2].sides, &paths[2].points), ([Side::End, Side::Back], &vec![[300.0, 130.0], [300.0, 250.0], [440.0, 250.0]]));
        // From another box both leave at the front.
        let (paths, _) = drawn(&net(4, &[[0, 1], [1, 2], [1, 3]]), &[], &[100.0, 100.0, 100.0, 250.0], None, [None; 2]);
        assert_eq!((paths[2].sides, paths[1].points[0]), ([Side::Front, Side::Back], paths[2].points[0]));
    }

    #[test]
    fn a_label_rather_stands_beside_the_way_that_its_arrow_shares_than_on_a_box() {
        // Another arrow turns up shortly before the box, so this one is alone for the last 25 pixels only.
        let (arrow, other) = (vec![[0.0, 100.0], [104.0, 100.0]], vec![[0.0, 100.0], [79.0, 100.0], [79.0, 20.0]]);
        let spot = spot(&arrow, [60.0, 20.0], [0.76, 1.0], false, &[[104.0, 70.0, 108.0, 60.0]], &[arrow.clone(), other], [0.0, 0.0, 400.0, 200.0]).unwrap();
        assert_eq!(spot.harm, 1);
        assert!(spot.frame[0] >= 0.0 && spot.frame[0] + spot.frame[2] <= 104.0, "{spot:?}");
    }

    #[test]
    fn an_arrow_between_boxes_that_are_nearly_level_has_no_bend() {
        let (paths, _) = drawn(&net(2, &[[0, 1]]), &[], &[100.0, 108.0], None, [None; 2]);
        assert_eq!((&paths[0].points, paths[0].offsets), (&vec![[160.0, 100.0], [240.0, 100.0]], [0.0, -8.0]));
        // Farther apart the bend is there on purpose, and both ends keep the middle of their side.
        let (paths, _) = drawn(&net(2, &[[0, 1]]), &[], &[100.0, 120.0], None, [None; 2]);
        assert_eq!((paths[0].points.len(), paths[0].offsets), (4, [0.0, 0.0]));
    }

    #[test]
    fn a_step_of_a_few_pixels_in_an_arrow_that_goes_on_looks_like_a_mistake() {
        let way = |points: &[[f64; 2]]| Path { sides: [Side::Front, Side::Back], offsets: [0.0; 2], points: points.to_vec() }.stepped();
        assert!(way(&[[0.0, 50.0], [40.0, 50.0], [40.0, 68.0], [80.0, 68.0]]));
        assert!(way(&[[50.0, 0.0], [50.0, 40.0], [32.0, 40.0], [32.0, 80.0], [200.0, 80.0]]), "in a flow that runs down");
        assert!(!way(&[[0.0, 50.0], [40.0, 50.0], [40.0, 90.0], [80.0, 90.0]]), "a bend that is there on purpose");
        assert!(!way(&[[0.0, 50.0], [40.0, 50.0], [40.0, 68.0], [0.0, 68.0]]), "a way back");
        assert!(!way(&[[0.0, 50.0], [40.0, 50.0]]));
    }

    #[test]
    fn arrows_that_would_lie_on_each_other_bend_at_places_of_their_own() {
        let (paths, tracks) = drawn(&net(4, &[[0, 3], [1, 2]]), &[], &[50.0, 150.0, 50.0, 150.0], None, [None; 2]);
        assert_eq!(tracks, [2]);
        let bends = [paths[0].points[1][0], paths[1].points[1][0]];
        assert!((bends[0] - bends[1]).abs() >= 8.0, "{bends:?}");
    }

    #[test]
    fn an_arrow_to_the_next_row_leads_around_a_box_whose_side_is_taken() {
        let turn = |aside: [Option<f64>; 2]| {
            let path = drawn(&net(4, &[[0, 1], [1, 2], [2, 3]]), &[2], &[50.0, 50.0, 250.0, 250.0], None, aside).0.swap_remove(1);
            (path.sides, path.points)
        };
        assert_eq!(turn([None; 2]), ([Side::End, Side::Start], vec![[300.0, 80.0], [300.0, 150.0], [100.0, 150.0], [100.0, 220.0]]), "the sides that face each other");
        // A heading stands above the second box.
        assert_eq!(turn([None, Some(4.0)]), ([Side::End, Side::Back], vec![[300.0, 80.0], [300.0, 150.0], [4.0, 150.0], [4.0, 250.0], [40.0, 250.0]]));
        // Another answer leaves the first box below.
        assert_eq!(turn([Some(380.0), None]), ([Side::Front, Side::Start], vec![[360.0, 50.0], [380.0, 50.0], [380.0, 150.0], [100.0, 150.0], [100.0, 220.0]]));
    }

    #[test]
    fn arrows_around_the_end_of_a_row_are_nested_and_those_from_one_box_share_their_way() {
        // One box leads to two, and each of those to one in the next row.
        let levels = [100.0, 50.0, 150.0, 350.0, 450.0];
        let (paths, _) = drawn(&net(5, &[[0, 1], [0, 2], [1, 3], [2, 4]]), &[2], &levels, None, [None; 2]);
        assert_eq!((paths[2].sides, &paths[2].points), ([Side::Front, Side::Back], &vec![[360.0, 50.0], [396.0, 50.0], [396.0, 256.0], [16.0, 256.0], [16.0, 350.0], [40.0, 350.0]]));
        assert_eq!(paths[3].points, [[360.0, 150.0], [384.0, 150.0], [384.0, 244.0], [4.0, 244.0], [4.0, 450.0], [40.0, 450.0]]);
        // Two arrows from one box are one line up to the second box.
        let (paths, _) = drawn(&net(4, &[[0, 1], [1, 2], [1, 3]]), &[2], &[100.0, 100.0, 350.0, 450.0], None, [None; 2]);
        assert_eq!(paths[1].points, [[360.0, 100.0], [396.0, 100.0], [396.0, 250.0], [4.0, 250.0], [4.0, 350.0], [40.0, 350.0]]);
        assert_eq!((&paths[1].points[..4], paths[2].points[4]), (&paths[2].points[..4], [4.0, 450.0]));
    }

    #[test]
    fn an_answer_goes_on_with_what_passes_to_the_same_box_and_crosses_nothing_else() {
        // The first box leads to the last one past a decision, which leads to a box and to that last one too.
        let flow = net(4, &[[0, 1], [1, 2], [0, 3], [1, 3]]);
        let plan = Plan::new(&flow, &layers(&flow, false), &[], &[]);
        assert_eq!((plan.items.len(), plan.items[4].first), (5, 1));
        let (paths, _) = drawn(&flow, &[], &[100.0, 100.0, 100.0, 300.0, 200.0], Some(1), [None; 2]);
        assert_eq!((paths[3].sides[0], &paths[3].points[..2]), (Side::End, &[[300.0, 130.0], [300.0, 200.0]][..]));
        assert_eq!((paths[2].sides, paths[3].points[2..].to_vec()), ([Side::End, Side::Start], paths[2].points[2..].to_vec()), "one line from there on");
        let (paths, _) = drawn(&flow, &[], &[100.0, 100.0, 100.0, 300.0, 400.0], Some(1), [None; 2]);
        assert_eq!((paths[3].sides[0], &paths[3].points), (Side::End, &vec![[300.0, 130.0], [300.0, 300.0], [440.0, 300.0]]));
        // What passes on its way to another box would be crossed.
        let (paths, _) = drawn(&net(6, &[[0, 1], [1, 2], [0, 4], [1, 3], [0, 5], [5, 4]]), &[], &[100.0, 100.0, 100.0, 300.0, 400.0, 500.0, 200.0], Some(1), [None; 2]);
        assert_eq!(paths[3].sides[0], Side::Front, "{:?}", paths[3]);
    }

    #[test]
    fn equal_arrows_past_other_boxes_have_one_trunk_unless_that_crosses_more() {
        // The first box leads to the second one and past it to others, to which the second one leads too.
        let past = |others: usize| {
            let arrows: Vec<[usize; 2]> = std::iter::once([0, 1]).chain((0..others).map(|other| [0, 2 + other])).chain((0..others).map(|other| [1, 2 + other])).collect();
            let ends: Vec<f64> = (0..others).map(|other| 50.0 + 100.0 * other as f64).collect();
            drawn(&net(2 + others, &arrows), &[], &[vec![400.0; 2], ends.clone(), ends].concat(), None, [None; 2]).0
        };
        let one = past(1);
        assert_eq!((one[0].points[0], one[1].sides[0]), ([160.0, 400.0], Side::Start), "{one:?}");
        let several = past(3);
        assert!(several[..4].iter().all(|path| path.points[0] == [160.0, 400.0] && path.points[1][0] >= 174.0), "{several:?}");
        // The trunk to the upper box would cross an arrow that comes up from below, and what goes on from there.
        let flow = net(6, &[[0, 1], [0, 2], [0, 3], [1, 2], [4, 5], [5, 3]]);
        let (paths, _) = drawn(&flow, &[], &[400.0, 500.0, 200.0, 100.0, 500.0, 200.0, 300.0, 100.0], None, [None; 2]);
        assert_eq!([paths[1].sides[0], paths[2].sides[0]].iter().filter(|side| **side == Side::Start).count(), 1, "{paths:?}");
        assert_eq!(crossings(&paths), 2);
    }

    #[test]
    fn an_arrow_across_the_flow_runs_past_the_heading_of_the_group_below() {
        let net = Net { home: vec![0, 1, 1, 2, 2], around: vec![0; 3], arrows: vec![[0, 1], [0, 3], [1, 2], [3, 4], [2, 4]], combs: 0 };
        let levels = [200.0, 100.0, 100.0, 300.0, 300.0];
        let copy = |headings: &[[[f64; 2]; 2]]| drawn_with(&net, &level(&net, false).unwrap(), &[], &levels, None, [None; 2], headings).0[4].clone();
        assert_eq!((copy(&[]).sides, copy(&[]).points), ([Side::End, Side::Start], vec![[500.0, 130.0], [500.0, 270.0]]));
        // The heading ends behind the middle of the box, so the arrow stands beside it, 12 pixels away.
        assert_eq!(copy(&[[[260.0, 504.0], [240.0, 262.0]]]).points, [[516.0, 130.0], [516.0, 270.0]]);
    }

    #[test]
    fn the_arrows_of_a_comb_have_one_line_and_end_at_the_sides_that_face_it() {
        let hub = net(7, &(1..7).map(|tooth| [0, tooth]).collect::<Vec<_>>()).combed(&[0; 6], 1).unwrap();
        // The hub and the line of the comb at 200, the teeth on both sides of them.
        let (paths, _) = drawn(&hub, &[], &[200.0, 100.0, 300.0, 100.0, 300.0, 100.0, 300.0, 200.0], None, [None; 2]);
        assert_eq!((paths[0].sides, &paths[0].points), ([Side::Front, Side::End], &vec![[160.0, 200.0], [300.0, 200.0], [300.0, 130.0]]));
        assert_eq!((paths[5].sides, &paths[5].points), ([Side::Front, Side::Start], &vec![[160.0, 200.0], [700.0, 200.0], [700.0, 270.0]]));
        assert!(paths.iter().all(|path| path.offsets == [0.0, 0.0]));
        let sources = net(7, &(0..6).map(|tooth| [tooth, 6]).collect::<Vec<_>>()).combed(&[0; 6], 1).unwrap();
        let (paths, _) = drawn(&sources, &[], &[100.0, 300.0, 100.0, 300.0, 100.0, 300.0, 200.0, 200.0], None, [None; 2]);
        assert_eq!((paths[1].sides, &paths[1].points), ([Side::Start, Side::Back], &vec![[100.0, 270.0], [100.0, 200.0], [640.0, 200.0]]));
    }

    #[test]
    fn a_label_stands_beside_its_line_and_off_everything_else() {
        let line = vec![[100.0, 100.0], [300.0, 100.0]];
        let area = [0.0, 0.0, 400.0, 200.0];
        let free = spot(&line, [40.0, 20.0], [0.0, 1.0], false, &[], &[line.clone()], area).unwrap();
        assert_eq!((free.harm, free.above, free.frame), (0, true, [180.0, 75.0, 40.0, 20.0]), "in the middle, above the line");
        // Something above the line moves it below, and where nothing is free the count says so.
        let below = spot(&line, [40.0, 20.0], [0.0, 1.0], false, &[[90.0, 60.0, 220.0, 36.0]], &[line.clone()], area).unwrap();
        assert!(!below.above && below.harm == 0);
        assert!(spot(&line, [40.0, 20.0], [0.0, 1.0], false, &[area], &[line.clone()], area).unwrap().harm > 1);
    }
}
