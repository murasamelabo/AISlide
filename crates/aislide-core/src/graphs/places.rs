//! Where everything in an arranged diagram stands across the flow. What the order of `layers` puts next to each other keeps a distance, and
//! within that each box goes as near as it can to the middle of what it is joined to. The boxes of a straight way are one thing here, a rail,
//! so that an arrow between them has no bend.
use super::layers::{Entry, Kind, Layers, Plan, Way};

/// What everything needs across the flow, in slide pixels.
#[derive(Clone, Debug)]
pub(super) struct Room {
    /// What each item takes before and after its middle. A line with a label takes room on the side of the label.
    pub items: Vec<[f64; 2]>,
    /// What each rack keeps free inside, before its first part and after its last: header and padding of a group.
    pub inside: Vec<[f64; 2]>,
    /// The least that each rack takes in all, for its heading.
    pub least: Vec<f64>,
    /// How far behind the start of a rack an item stands at least: an arrow that comes in through the header passes the heading.
    pub behind: Vec<(usize, usize, f64)>,
    /// How far two groups are from each other at least, where the label of an arrow across the flow stands between them.
    pub between: Vec<([usize; 2], f64)>,
    /// How far a box and a line are from each other at least, in their order, so that the arrow can leave the box at that side.
    pub exits: Vec<([usize; 2], f64)>,
    /// The distances between two boxes, a box and the step beside it, a box and a line, a box and the lane that joins it, two lines, groups
    /// and what stands beside them, and two bands.
    pub boxes: f64, pub pair: f64, pub line: f64, pub stub: f64, pub lines: f64, pub frames: f64, pub bands: f64,
}

/// The places across the flow.
#[derive(Clone, Debug)]
pub(super) struct Places {
    /// The middle of each item.
    pub middle: Vec<f64>,
    /// Where each rack begins and ends.
    pub reach: Vec<[f64; 2]>,
    /// How far each of them can reach without coming near to something else.
    free: Vec<[f64; 2]>,
}

/// `after` stands at least `least` behind `before`.
#[derive(Clone, Copy, Debug)]
struct Rule { before: usize, after: usize, least: f64 }

#[derive(Clone, Copy)]
enum Mark { Open(usize), Item(usize), Close(usize) }

/// The items that share one place, each named by the first of them.
#[derive(Clone, Debug)]
pub(super) struct Rails(pub Vec<usize>);

impl Rails {
    fn joined(&self, one: usize, other: usize) -> Self {
        let (from, to) = (self.0[other], self.0[one]);
        Self(self.0.iter().map(|rail| if *rail == from { to } else { *rail }).collect())
    }
}

/// What stands in a layer, in order, with the borders of the racks around it.
fn marks(plan: &Plan, layer: usize, rack: usize, marks_of: &mut Vec<Mark>) {
    let known = &plan.racks[rack];
    if rack != 0 && !(known.first..=known.last).contains(&layer) { return; }
    let framed = known.kind != Kind::Pair;
    if framed { marks_of.push(Mark::Open(rack)); }
    for entry in &known.entries {
        match entry {
            Entry::Item(item) => if (plan.items[*item].first..=plan.items[*item].last).contains(&layer) { marks_of.push(Mark::Item(*item)); },
            Entry::Rack(inner) => marks(plan, layer, *inner, marks_of),
        }
    }
    if framed { marks_of.push(Mark::Close(rack)); }
}

/// The distances that the order asks for. What stands at one place is one variable: a rail, or a border of a rack.
fn rules(plan: &Plan, room: &Room, rails: &Rails) -> Vec<Rule> {
    let count = plan.items.len();
    let variable = |mark: Mark| match mark { Mark::Item(item) => rails.0[item], Mark::Open(rack) => count + 2 * rack, Mark::Close(rack) => count + 2 * rack + 1 };
    let line = |item: usize| item >= plan.boxes;
    let around = |rack: usize, item: usize| if plan.racks[rack].kind == Kind::Band { room.bands } else if line(item) { room.line } else { room.frames };
    let distance = |one: Mark, other: Mark| match (one, other) {
        (Mark::Open(rack), Mark::Item(item)) => room.inside[rack][0] + room.items[item][0],
        (Mark::Item(item), Mark::Close(rack)) => room.items[item][1] + room.inside[rack][1],
        (Mark::Open(rack), Mark::Open(_)) => room.inside[rack][0],
        (Mark::Close(_), Mark::Close(rack)) => room.inside[rack][1],
        (Mark::Open(rack), Mark::Close(_)) => room.inside[rack][0] + room.inside[rack][1],
        (Mark::Close(rack), Mark::Open(other)) => if plan.racks[rack].kind == Kind::Band || plan.racks[other].kind == Kind::Band { room.bands } else { room.frames },
        (Mark::Close(rack), Mark::Item(item)) => around(rack, item) + room.items[item][0],
        (Mark::Item(item), Mark::Open(rack)) => around(rack, item) + room.items[item][1],
        (Mark::Item(one), Mark::Item(other)) => room.items[one][1] + room.items[other][0] + match (line(one), line(other)) {
            (true, true) => room.lines,
            (false, false) => if plan.items[one].home == plan.items[other].home && plan.racks[plan.items[one].home].kind == Kind::Pair { room.pair } else { room.boxes },
            _ => if plan.stubs.iter().any(|stub| [stub[0], stub[1]] == [one, other] || [stub[1], stub[0]] == [one, other]) { room.stub } else { room.line },
        },
    };
    let mut rules: Vec<Rule> = Vec::new();
    for layer in 0..plan.layers {
        let mut found = Vec::new();
        marks(plan, layer, 0, &mut found);
        for pair in found.windows(2) {
            let (before, after, least) = (variable(pair[0]), variable(pair[1]), distance(pair[0], pair[1]));
            match rules.iter_mut().find(|rule| rule.before == before && rule.after == after) {
                Some(rule) => rule.least = rule.least.max(least),
                None => rules.push(Rule { before, after, least }),
            }
        }
    }
    for (rack, least) in room.least.iter().enumerate() { if *least > 0.0 { rules.push(Rule { before: count + 2 * rack, after: count + 2 * rack + 1, least: *least }); } }
    rules.extend(room.behind.iter().map(|(rack, item, least)| Rule { before: count + 2 * rack, after: rails.0[*item], least: *least }));
    rules.extend(room.exits.iter().map(|([one, other], least)| Rule { before: rails.0[*one], after: rails.0[*other], least: *least }));
    rules.extend(room.between.iter().map(|([one, other], least)| {
        let (before, after) = if plan.reach[*one][0] < plan.reach[*other][0] { (one, other) } else { (other, one) };
        Rule { before: count + 2 * before + 1, after: count + 2 * after, least: *least }
    }));
    rules
}

/// Moves what stands too near to what is before it. `false` where the rules contradict each other.
fn push(rules: &[Rule], at: &mut [f64]) -> bool {
    for _ in 0..=at.len() {
        let mut moved = false;
        for rule in rules {
            let least = at[rule.before] + rule.least;
            if at[rule.after] < least - 1e-7 { at[rule.after] = least; moved = true; }
        }
        if !moved { return true; }
    }
    false
}

/// How much room the diagram needs across the flow.
pub(super) fn needed(plan: &Plan, room: &Room, rails: &Rails) -> f64 {
    let mut at = vec![0.0; plan.items.len() + 2 * plan.racks.len()];
    if push(&rules(plan, room, rails), &mut at) { at[plan.items.len() + 1] } else { f64::INFINITY }
}

/// What each item is joined to in the next layer, and in the one before.
fn neighbors(plan: &Plan) -> [Vec<Vec<usize>>; 2] {
    let mut found = [vec![Vec::new(); plan.items.len()], vec![Vec::new(); plan.items.len()]];
    for [one, other] in plan.links.iter().flatten() {
        if one == other || found[0][*one].contains(other) { continue; }
        found[0][*one].push(*other);
        found[1][*other].push(*one);
    }
    found
}

/// Chooses the straight ways. A box goes on straight to the middle one of what it leads to, or to the one from which the longest way leads
/// on; between two that are equal it stands in the middle, unless it is a decision, which keeps one way straight. An arrow is straight where
/// both of its ends choose each other.
pub(super) fn rails(plan: &Plan, layers: &Layers, decisions: &[bool]) -> Rails {
    let sides = neighbors(plan);
    let mut order: Vec<usize> = (0..plan.items.len()).collect();
    order.sort_by_key(|item| plan.items[*item].first);
    // How many boxes follow on the longest way from each item, and how many come before it.
    let mut ways = [vec![0_usize; plan.items.len()], vec![0_usize; plan.items.len()]];
    for (side, ways) in ways.iter_mut().enumerate() {
        let mut walk = order.clone();
        if side == 0 { walk.reverse(); }
        for item in walk { ways[item] = sides[side][item].iter().map(|next| ways[*next] + usize::from(*next < plan.boxes)).max().unwrap_or(0); }
    }
    let returning: Vec<usize> = plan.ways.iter().filter_map(|way| if let Way::Round { lane, .. } = way { Some(*lane) } else { None }).collect();
    let choose = |item: usize, side: usize| {
        let all = &sides[side][item];
        let mut near: Vec<usize> = all.iter().copied().filter(|other| *other < plan.boxes).collect();
        if near.is_empty() { near = all.iter().copied().filter(|other| !returning.contains(other)).collect(); }
        if near.is_empty() { near.clone_from(all); }
        near.sort_by_key(|other| plan.rank[*other]);
        let longest = near.iter().map(|other| ways[side][*other]).max()?;
        let mut longer = near.iter().copied().filter(|other| ways[side][*other] == longest);
        let first = longer.next()?;
        let alone = longer.next().is_none();
        let ahead = near.iter().filter(|other| **other != first).map(|other| longest - ways[side][*other]).min().unwrap_or(usize::MAX);
        if near.len() == 1 || alone && (near.len() == 2 || ahead > 1) { Some(first) }
        else if near.len() % 2 == 1 { Some(near[near.len() / 2]) }
        else if decisions.get(item) == Some(&true) && side == 0 { Some(near[(near.len() - 1) / 2]) }
        else { None }
    };
    let chosen: Vec<[Option<usize>; 2]> = (0..plan.items.len()).map(|item| [choose(item, 0), choose(item, 1)]).collect();
    let mut pairs: Vec<[usize; 2]> = layers.rows.clone();
    for item in &order { if let Some(next) = chosen[*item][0].filter(|next| chosen[*next][1] == Some(*item)) { pairs.push([*item, next]); } }
    // Where two straight ways would cross, the one between boxes stays.
    pairs.sort_by_key(|pair| pair.iter().filter(|item| **item >= plan.boxes).count());
    straight(plan, &Rails((0..plan.items.len()).collect()), &pairs)
}

/// `rails` with the ways between `pairs` straight too, as far as the order allows.
pub(super) fn straight(plan: &Plan, rails: &Rails, pairs: &[[usize; 2]]) -> Rails {
    let room = Room {
        items: vec![[1.0, 1.0]; plan.items.len()], inside: vec![[1.0, 1.0]; plan.racks.len()], least: vec![0.0; plan.racks.len()], behind: Vec::new(), between: Vec::new(), exits: Vec::new(),
        boxes: 1.0, pair: 1.0, line: 1.0, stub: 1.0, lines: 1.0, frames: 1.0, bands: 1.0,
    };
    let mut rails = rails.clone();
    for [one, other] in pairs {
        let tried = rails.joined(*one, *other);
        if needed(plan, &room, &tried).is_finite() { rails = tried; }
    }
    rails
}

/// Finds the places in a frame that is `limit` deep across the flow. `rails` gets the ways that are straight for want of a bend one can see.
pub(super) fn place(plan: &Plan, room: &Room, rails: &mut Rails, limit: f64) -> Places {
    let mut places = relax(plan, room, rails, limit);
    // An arrow with a bend of a few pixels looks like a mistake. To straighten one can bring the next one near enough.
    for _ in 0..8 {
        let bend = plan.links.iter().flatten().filter(|[one, other]| rails.0[*one] != rails.0[*other]).filter_map(|[one, other]| {
            let bend = (places.middle[*one] - places.middle[*other]).abs();
            let small = [*one, *other].iter().filter(|item| **item < plan.boxes).map(|item| room.items[*item][0].min(room.items[*item][1])).fold(24.0, f64::min) * 0.6;
            (bend < small).then_some((bend, [*one, *other]))
        });
        let mut bends: Vec<(f64, [usize; 2])> = bend.collect();
        bends.sort_by(|one, other| one.0.total_cmp(&other.0));
        let mut found = false;
        for (_, [one, other]) in bends {
            let tried = rails.joined(one, other);
            if rails.0[one] != rails.0[other] && needed(plan, room, &tried) <= limit + 1e-6 { *rails = tried; found = true; }
        }
        if !found { break; }
        places = relax(plan, room, rails, limit);
    }
    // The frames are drawn around what stands there afterwards, so that nothing comes nearer to a border.
    whole(&mut places.middle);
    places.frame(plan, room);
    places
}

/// Lines on whole pixels are crisp. Less than a pixel is what the search leaves between things that belong on one line, so they go to the same
/// one: rounded each for itself, a box of a column could stand out by a pixel.
fn whole(places: &mut [f64]) {
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by(|one, other| places[*one].total_cmp(&places[*other]));
    let mut first = f64::NEG_INFINITY;
    for item in order {
        if places[item] - first >= 0.8 { first = places[item]; }
        places[item] = first.round();
    }
}

/// The places at which each rail is nearest to the average of what its items are joined to. The diagram stands in the middle of the frame.
fn relax(plan: &Plan, room: &Room, rails: &Rails, limit: f64) -> Places {
    let count = plan.items.len();
    let rules = rules(plan, room, rails);
    let mut at = vec![0.0; count + 2 * plan.racks.len()];
    push(&rules, &mut at);
    // The search begins with everything close together in the middle.
    let slack = (limit - at[count + 1]) / 2.0;
    for place in &mut at { *place += slack; }
    // What pulls what, and how strongly. A box that leads to several others stands in the middle of these, whatever leads to it, and one to
    // which several lead stands in the middle of those: the other side does not pull it.
    let sides = neighbors(plan);
    let strength = |item: usize, other: usize, side: usize| {
        let (own, far) = (sides[side][item].len(), sides[1 - side][item].len());
        if item < plan.boxes && far > 1 && own < 2 { 0.0 } else if other < plan.boxes { 1.0 } else { 0.4 }
    };
    let mut springs: Vec<(usize, usize, f64)> = plan.links.iter().flatten().filter(|link| link[0] != link[1])
        .flat_map(|[one, other]| [(*one, *other, strength(*one, *other, 0)), (*other, *one, strength(*other, *one, 1))]).collect();
    springs.extend(plan.stubs.iter().flat_map(|[node, lane, _]| [(*node, *lane, 0.05), (*lane, *node, 0.4)]));
    for (one, other, _) in &mut springs { *one = rails.0[*one]; *other = rails.0[*other]; }
    springs.retain(|(one, other, _)| one != other);
    let mut weight = vec![0.0; at.len()];
    for (one, _, strength) in &springs { weight[*one] += 2.0 * strength; }
    // What nothing holds stands in the middle, which pulls everything else a little too.
    let middle: Vec<f64> = weight.iter().enumerate().map(|(variable, weight)| if variable < count && *weight == 0.0 { 0.01 } else { 0.001 }).collect();
    let fixed = [count, count + 1];
    // The least weight is for the borders of the groups, which have no springs: a light one between a box and the end of the frame would hand
    // on next to nothing of a push, and the search would end long before the distances are kept.
    let free: Vec<f64> = (0..at.len()).map(|variable| if fixed.contains(&variable) { 0.0 } else { 1.0 / weight[variable].max(0.5) }).collect();
    at[count] = 0.0; at[count + 1] = limit;
    let mut force = vec![0.0; rules.len()];
    for _ in 0..400 {
        // Half of the way to where the springs pull, then back to where the distances are kept (Hildreth's method). The forces of the last
        // round are nearly those of this one, so a few passes are enough.
        let mut pull = vec![0.0; at.len()];
        for (one, other, strength) in &springs { pull[*one] += (at[*other] - at[*one]) * strength; }
        let mut next: Vec<f64> = (0..at.len()).map(|variable| at[variable] + (pull[variable] + middle[variable] * (limit / 2.0 - at[variable])) * free[variable]).collect();
        for (rule, force) in rules.iter().zip(&force) { next[rule.before] -= force * free[rule.before]; next[rule.after] += force * free[rule.after]; }
        for _ in 0..4 {
            for (rule, force) in rules.iter().zip(&mut force) {
                let share = free[rule.before] + free[rule.after];
                if share <= 0.0 { continue; }
                let step = ((rule.least - next[rule.after] + next[rule.before]) / share).max(-*force);
                *force += step;
                next[rule.before] -= step * free[rule.before];
                next[rule.after] += step * free[rule.after];
            }
        }
        let moved = rails.0.iter().map(|rail| (next[*rail] - at[*rail]).abs()).fold(0.0, f64::max);
        at = next;
        if moved < 0.002 && rules.iter().all(|rule| at[rule.after] - at[rule.before] > rule.least - 0.05) { break; }
    }
    // What the passes left open, first from the start and then from the end.
    at[count] = 0.0;
    push(&rules, &mut at);
    at[count + 1] = limit;
    for _ in 0..=at.len() {
        let mut moved = false;
        for rule in rules.iter().rev() { let most = at[rule.after] - rule.least; if at[rule.before] > most + 1e-7 { at[rule.before] = most; moved = true; } }
        if !moved { break; }
    }
    let middle: Vec<f64> = (0..count).map(|item| at[rails.0[item]]).collect();
    let free = (0..plan.racks.len()).map(|rack| if plan.racks[rack].kind == Kind::Pair { [f64::NEG_INFINITY, f64::INFINITY] } else { [at[count + 2 * rack], at[count + 2 * rack + 1]] }).collect();
    let mut places = Places { middle, reach: vec![[0.0, limit]; plan.racks.len()], free };
    places.frame(plan, room);
    let [start, end] = places.reach[0];
    let shift = (limit - start - end) / 2.0;
    for place in places.middle.iter_mut().chain(places.free.iter_mut().flatten()) { *place += shift; }
    places
}

impl Places {
    /// Draws each rack around what stands in it, then gives groups that stand side by side the same height where nothing is in the way.
    fn frame(&mut self, plan: &Plan, room: &Room) {
        self.hug(plan, room, 0);
        self.level(plan, room, 0);
    }

    fn hug(&mut self, plan: &Plan, room: &Room, rack: usize) {
        let (mut start, mut end) = (f64::INFINITY, f64::NEG_INFINITY);
        for entry in &plan.racks[rack].entries {
            let [from, to] = match entry {
                Entry::Item(item) => [self.middle[*item] - room.items[*item][0], self.middle[*item] + room.items[*item][1]],
                Entry::Rack(inner) => { self.hug(plan, room, *inner); self.reach[*inner] }
            };
            start = start.min(from); end = end.max(to);
        }
        let [before, after] = room.inside[rack];
        for (_, item, least) in room.behind.iter().filter(|(known, _, _)| *known == rack) { start = start.min(self.middle[*item] - least + before); }
        let (start, end) = (start - before, end + after);
        // A heading that is longer than what stands below it makes the frame longer, on both sides if there is room.
        let missing = (room.least[rack] - (end - start)).max(0.0);
        let [low, high] = self.free[rack];
        let first = (start - missing / 2.0).max(low).min(high - (end - start) - missing).clamp(start - missing, start);
        self.reach[rack] = [first, first + (end - start) + missing];
    }

    fn level(&mut self, plan: &Plan, room: &Room, rack: usize) {
        let inner: Vec<usize> = plan.racks[rack].entries.iter().filter_map(|entry| if let Entry::Rack(inner) = entry { Some(*inner) } else { None }).collect();
        let frames: Vec<usize> = inner.iter().copied().filter(|inner| plan.racks[*inner].kind == Kind::Frame).collect();
        for (at, frame) in frames.iter().enumerate() {
            // Only frames that begin at about the same place belong to one row.
            let row: Vec<usize> = frames.iter().enumerate().filter(|(other_at, other)| *other_at == at || {
                let (one, other) = (&plan.racks[*frame], &plan.racks[**other]);
                (one.last < other.first || other.last < one.first) && self.reach[*frame][0] < self.reach[frames[*other_at]][1] && self.reach[frames[*other_at]][0] < self.reach[*frame][1]
            }).map(|(_, other)| *other).collect();
            let wanted = [row.iter().map(|other| self.reach[*other][0]).fold(f64::INFINITY, f64::min), row.iter().map(|other| self.reach[*other][1]).fold(f64::NEG_INFINITY, f64::max)];
            let limits = self.limits(plan, room, rack, *frame);
            let own = self.reach[*frame];
            self.reach[*frame] = [wanted[0].max(limits[0]).min(own[0]), wanted[1].min(limits[1]).max(own[1])];
        }
        for inner in inner { self.level(plan, room, inner); }
    }

    /// How far a frame could reach: up to its neighbors in the same rack, and up to the border of that rack.
    fn limits(&self, plan: &Plan, room: &Room, rack: usize, frame: usize) -> [f64; 2] {
        let [start, end] = plan.reach[frame];
        let (first, last) = (plan.racks[frame].first, plan.racks[frame].last);
        let mut limits = [self.reach[rack][0] + room.inside[rack][0], self.reach[rack][1] - room.inside[rack][1]];
        for (item, place) in plan.items.iter().enumerate() {
            if place.first > last || place.last < first || (start..end).contains(&plan.rank[item]) { continue; }
            let gap = if item < plan.boxes { room.frames } else { room.line };
            if plan.rank[item] < start { limits[0] = limits[0].max(self.middle[item] + room.items[item][1] + gap); } else { limits[1] = limits[1].min(self.middle[item] - room.items[item][0] - gap); }
        }
        for entry in &plan.racks[rack].entries {
            let Entry::Rack(other) = entry else { continue; };
            if *other == frame || plan.racks[*other].kind != Kind::Frame || plan.racks[*other].first > last || plan.racks[*other].last < first { continue; }
            let gap = room.between.iter().filter(|(pair, _)| pair.contains(other) && pair.contains(&frame)).map(|(_, least)| *least).fold(room.frames, f64::max);
            if plan.reach[*other][0] < start { limits[0] = limits[0].max(self.reach[*other][1] + gap); } else { limits[1] = limits[1].min(self.reach[*other][0] - gap); }
        }
        limits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::layers::{layers, level, Net};

    fn placed(boxes: usize, arrows: &[[usize; 2]], limit: f64) -> (Plan, Places) { placed_in(&Net { home: vec![0; boxes], around: vec![0], arrows: arrows.to_vec(), combs: 0 }, limit) }

    fn placed_in(net: &Net, limit: f64) -> (Plan, Places) { placed_with(net, layers(net, false), limit, |_, _| {}) }

    /// The header of a group is higher than its padding, as in a flow to the right.
    fn placed_with(net: &Net, layers: Layers, limit: f64, more: impl Fn(&Plan, &mut Room)) -> (Plan, Places) {
        let plan = Plan::new(net, &layers, &[], &[]);
        let mut room = Room {
            items: (0..plan.items.len()).map(|item| if item < plan.boxes { [30.0, 30.0] } else { [0.0, 0.0] }).collect(), inside: (0..plan.racks.len()).map(|rack| if rack == 0 { [0.0, 0.0] } else { [40.0, 12.0] }).collect(), least: vec![0.0; plan.racks.len()], behind: Vec::new(), between: Vec::new(), exits: Vec::new(),
            boxes: 30.0, pair: 40.0, line: 15.0, stub: 26.0, lines: 14.0, frames: 24.0, bands: 40.0,
        };
        more(&plan, &mut room);
        let mut rails = rails(&plan, &layers, &[]);
        let places = place(&plan, &room, &mut rails, limit);
        (plan, places)
    }

    fn rounded(places: &Places, boxes: usize) -> Vec<f64> { places.middle[..boxes].iter().map(|middle| middle.round()).collect() }

    #[test]
    fn a_chain_is_one_line_in_the_middle_of_the_frame() {
        let (_, places) = placed(4, &[[0, 1], [1, 2], [2, 3]], 400.0);
        assert_eq!(places.middle, [200.0; 4]);
    }

    #[test]
    fn a_hub_stands_in_the_middle_of_what_leads_to_it() {
        let (_, places) = placed(6, &[[0, 4], [1, 4], [2, 4], [3, 4], [4, 5]], 400.0);
        assert_eq!(rounded(&places, 6), [65.0, 155.0, 245.0, 335.0, 200.0, 200.0]);
    }

    #[test]
    fn a_tree_is_balanced_and_its_longer_way_is_straight() {
        // Two branches with two leaves each: every parent stands between its children.
        let (_, places) = placed(7, &[[0, 1], [0, 2], [1, 3], [1, 4], [2, 5], [2, 6]], 400.0);
        assert_eq!(rounded(&places, 7), [200.0, 110.0, 290.0, 65.0, 155.0, 245.0, 335.0]);
        // One branch goes on, the other ends: the way that goes on has no bend.
        let (_, places) = placed(4, &[[0, 1], [0, 2], [1, 3]], 400.0);
        assert_eq!(places.middle[0], places.middle[1]);
        assert_eq!(places.middle[1], places.middle[3]);
        assert!(places.middle[2] - places.middle[1] >= 90.0 - 1e-6);
    }

    #[test]
    fn what_stands_on_one_line_goes_to_the_same_pixel() {
        let mut places = [122.0, 458.501, 277.25, 458.497, 459.4, 458.499, 0.0];
        whole(&mut places);
        assert_eq!(places, [122.0, 458.0, 277.0, 458.0, 459.0, 458.0, 0.0]);
    }

    #[test]
    fn what_leads_into_two_groups_and_out_of_them_stands_between_them() {
        // The borders of the groups touch the end of the frame, which is no deeper than the diagram needs.
        let net = Net { home: vec![0, 1, 1, 2, 2, 0], around: vec![0, 0, 0], arrows: vec![[0, 1], [1, 2], [0, 3], [3, 4], [2, 5], [4, 5]], combs: 0 };
        for limit in [248.0, 250.0, 300.0, 448.0] {
            let (_, places) = placed_in(&net, limit);
            let between = (places.middle[1] + places.middle[3]) / 2.0;
            assert_eq!([places.middle[2], places.middle[4]], [places.middle[1], places.middle[3]]);
            assert!([0, 5].iter().all(|node| (places.middle[*node] - between).abs() <= 1.0), "{limit}: {:?}", places.middle);
        }
    }

    #[test]
    fn a_label_between_two_groups_and_an_exit_of_a_decision_get_the_room_they_ask_for() {
        // Two groups with a copy between them, as in `level`.
        let net = Net { home: vec![0, 1, 1, 2, 2], around: vec![0; 3], arrows: vec![[0, 1], [0, 3], [1, 2], [3, 4], [2, 4]], combs: 0 };
        for least in [24.0, 70.0] {
            let (_, places) = placed_with(&net, level(&net, false).unwrap(), 448.0, |_, room| room.between = vec![([1, 2], least)]);
            let mut groups = [places.reach[1], places.reach[2]];
            groups.sort_by(|one, other| one[0].total_cmp(&other[0]));
            assert!(groups[1][0] - groups[0][1] >= least - 1.0, "{groups:?}");
        }
        // A line past the box to which the decision leads keeps a distance from the decision itself, which stands in another layer.
        let net = Net { home: vec![0; 4], around: vec![0], arrows: vec![[0, 1], [1, 2], [2, 3], [1, 3]], combs: 0 };
        let exit = |asked: bool| {
            let (plan, places) = placed_with(&net, layers(&net, false), 400.0, |plan, room| if asked { room.exits = vec![(if plan.rank[4] > plan.rank[2] { [1, 4] } else { [4, 1] }, 80.0)]; });
            assert_eq!(plan.items.len(), 5);
            (places.middle[4] - places.middle[1]).abs()
        };
        let found = [exit(false), exit(true)];
        assert!(found[0] < 80.0 && found[1] >= 80.0 - 1e-6, "{found:?}");
    }

    #[test]
    fn an_arrow_over_a_box_keeps_its_distance_from_it() {
        let (plan, places) = placed(3, &[[0, 1], [1, 2], [0, 2]], 400.0);
        assert_eq!(plan.items.len(), 4);
        assert_eq!(places.middle[0], places.middle[1]);
        assert_eq!(places.middle[1], places.middle[2]);
        assert!((places.middle[3] - places.middle[1]).abs() >= 45.0 - 1e-6);
    }
}
