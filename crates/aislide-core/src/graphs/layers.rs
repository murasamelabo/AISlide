//! The structure of an arranged diagram: the layer of each box, what passes a layer on its way, and the order in which all of it stands across
//! the flow. Nothing here knows a size or a direction; `places` turns the order into coordinates and `routes` draws the arrows.
//!
//! It is the layered drawing of a directed graph (Sugiyama), with two rules of its own. A group is one block: where arrows join it to
//! something else, its layers belong to it alone, and its members stand next to each other. And there is one order for the whole diagram, not
//! one for each layer, so the frame of a group is a rectangle, and a line that passes several layers stays on one side of all it passes.
//! What hangs on one box in great number can also stand in a comb, which takes more layers and is narrower, see `Net::combed`. With groups
//! there are two more ways to find the layers: `level` puts groups beside each other that only an arrow between equals joins, and in `lanes`
//! they are lanes along the flow instead of blocks. What is too long for one row goes on in the next, see `turns` and `wraps`.

/// A diagram by index: its boxes, the frames around them and its arrows.
#[derive(Clone)]
pub(super) struct Net {
    /// The frame in which each box stands. Frame 0 is the diagram itself.
    pub home: Vec<usize>,
    /// The frame around each frame; frame 0 names itself.
    pub around: Vec<usize>,
    /// From which box to which.
    pub arrows: Vec<[usize; 2]>,
    /// So many of the last frames are combs, see `combed`. Nobody sees those.
    pub combs: usize,
}

/// The fewest boxes that make a comb. Fewer of them have room enough side by side.
const TEETH: usize = 6;

/// What stands directly in a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part { Box(usize), Frame(usize) }

impl Net {
    /// The part of `frame` that holds a box: the box itself or the outermost frame around it in there. `None` for a box outside.
    fn part(&self, frame: usize, node: usize) -> Option<Part> {
        let (mut part, mut at) = (Part::Box(node), self.home[node]);
        while at != frame {
            if at == 0 { return None; }
            part = Part::Frame(at);
            at = self.around[at];
        }
        Some(part)
    }

    /// What stands in each frame, in the order in which the input names the first box of each part.
    fn parts(&self) -> Vec<Vec<Part>> {
        let mut parts = vec![Vec::new(); self.around.len()];
        for node in 0..self.home.len() {
            let (mut part, mut at) = (Part::Box(node), self.home[node]);
            while !parts[at].contains(&part) {
                parts[at].push(part);
                if at == 0 { break; }
                part = Part::Frame(at);
                at = self.around[at];
            }
        }
        parts
    }

    fn depth(&self, mut frame: usize) -> usize {
        let mut depth = 0;
        while frame != 0 { frame = self.around[frame]; depth += 1; }
        depth
    }

    /// The same diagram with a comb for each box from which arrows lead to many that have no other arrow, or to which many such lead. Side by
    /// side in one layer they have little room each. In a comb two of them share a layer, one on each side of a line that runs on from the
    /// box. With `parts` of 2 they are divided over two combs beside each other, which takes half the layers. Arrows that do not look alike,
    /// by `looks`, cannot share a line. `None` where there is no such box.
    pub(super) fn combed(&self, looks: &[usize], parts: usize) -> Option<Self> {
        let alone = |node: usize| self.arrows.iter().filter(|arrow| arrow.contains(&node)).count() == 1;
        let mut teeth: Vec<([usize; 4], Vec<usize>)> = Vec::new();
        for (arrow, look) in self.arrows.iter().zip(looks) {
            for end in 0..2 {
                if !alone(arrow[end]) { continue; }
                let key = [arrow[1 - end], end, *look, self.home[arrow[end]]];
                match teeth.iter_mut().find(|(known, _)| *known == key) { Some((_, nodes)) => nodes.push(arrow[end]), None => teeth.push((key, vec![arrow[end]])) }
            }
        }
        let mut net = self.clone();
        for ([.., home], nodes) in teeth.iter().filter(|(_, nodes)| nodes.len() >= TEETH) {
            for nodes in nodes.chunks(nodes.len().div_ceil(parts)) {
                net.combs += 1;
                net.around.push(*home);
                for node in nodes { net.home[*node] = net.around.len() - 1; }
            }
        }
        (net.combs > 0).then_some(net)
    }

    /// The two groups beside each other in which the ends of an arrow stand, if it leads from one to the other.
    fn divided(&self, [from, to]: &[usize; 2]) -> Option<[usize; 2]> {
        let mut frame = self.home[*from];
        loop {
            match (self.part(frame, *from), self.part(frame, *to)) {
                (Some(Part::Frame(one)), Some(Part::Frame(other))) => return (one != other && !self.is_comb(one) && !self.is_comb(other)).then_some([one.min(other), one.max(other)]),
                (_, None) => frame = self.around[frame],
                _ => return None,
            }
        }
    }

    fn is_comb(&self, frame: usize) -> bool { frame + self.combs >= self.around.len() }

    /// The comb to which an arrow belongs.
    pub(super) fn comb(&self, arrow: &[usize; 2]) -> Option<usize> { arrow.iter().map(|node| self.home[*node]).find(|frame| self.is_comb(*frame)) }

    /// Whether all arrows of combs run with the flow. Other arrows between the groups in which they stand may turn them round.
    pub(super) fn leads_on(&self, layers: &Layers) -> bool { self.arrows.iter().filter(|arrow| self.comb(arrow).is_some()).all(|[from, to]| layers.of[*from] < layers.of[*to]) }
}

/// The layer of each box, counted along the flow.
pub(super) struct Layers {
    pub of: Vec<usize>,
    pub count: usize,
    /// For a step back, such as "revise": the box beside which it stands in the same layer. One arrow leads to it, and all of its own lead back.
    pub beside: Vec<Option<usize>>,
    /// Boxes without arrows are set in rows. Each pair stands in the same one.
    pub rows: Vec<[usize; 2]>,
    /// The arrows that run straight across the flow, between two boxes of one layer in groups that stand beside each other.
    pub across: Vec<bool>,
    /// Whether the groups are lanes, from the first layer to the last.
    pub lanes: bool,
}

impl Layers {
    fn new(net: &Net, mut of: Vec<usize>, rows: Vec<[usize; 2]>) -> Self {
        let beside = steps_back(net, &mut of);
        // A step that moved beside another box may have left its layer empty.
        let mut used = of.clone();
        used.sort_unstable();
        used.dedup();
        for layer in &mut of { *layer = used.partition_point(|known| known < layer); }
        Self { count: used.len(), of, beside, rows, across: vec![false; net.arrows.len()], lanes: false }
    }

    /// Whether a group has boxes before `layer` and others behind it.
    fn divides(&self, net: &Net, layer: usize) -> bool {
        (1..net.around.len()).any(|frame| {
            let mut before = (0..net.home.len()).filter(|node| net.part(frame, *node).is_some()).map(|node| self.of[node] < layer);
            before.next().is_some_and(|first| before.any(|other| other != first))
        })
    }

    /// Whether boxes with which the flow ends stand beside the only line of a flow, or in a tree. `None` where no such box stands beside another.
    pub(super) fn exits(&self, net: &Net) -> Option<bool> {
        let leads = |node: usize| net.arrows.iter().any(|arrow| arrow[0] == node);
        let on = |node: usize| net.arrows.iter().filter(|[from, to]| *from == node && self.of[*to] > self.of[node] && leads(*to)).count();
        let exits: Vec<usize> = self.beside.iter().enumerate().filter(|(step, _)| !leads(*step)).filter_map(|(_, from)| *from).collect();
        (!exits.is_empty()).then(|| exits.iter().any(|from| on(*from) > 0) && (0..self.of.len()).all(|node| on(node) < 2))
    }

    /// How many arrows do not lead on, nor to a step on the side.
    pub(super) fn returning(&self, net: &Net) -> usize {
        net.arrows.iter().zip(&self.across).filter(|([from, to], across)| !**across && self.beside[*to] != Some(*from) && self.of[*from] >= self.of[*to]).count()
    }
}

/// Everything that a group leads to stands behind its last layer. With `beside` a box outside may stand beside the group instead, right behind
/// the box from which the arrow comes: that takes fewer layers.
pub(super) fn layers(net: &Net, beside: bool) -> Layers {
    let (of, rows) = blocks(net, beside);
    Layers::new(net, of, rows)
}

/// The same with groups beside each other although an arrow leads from one to the other, such as the copy from one database to the next: where
/// something else leads to each of the two boxes, that arrow is no step of the way. It runs across the flow then, within one layer. `None`
/// where there is no such arrow.
pub(super) fn level(net: &Net, beside: bool) -> Option<Layers> {
    let mut between: Vec<Option<[usize; 2]>> = net.arrows.iter().map(|arrow| net.divided(arrow)).collect();
    loop {
        // All arrows between two groups are of that kind, or none is.
        let led = |node: usize| net.arrows.iter().zip(&between).any(|(arrow, pair)| pair.is_none() && arrow[1] == node);
        let mut steps: Vec<[usize; 2]> = net.arrows.iter().zip(&between).filter(|(arrow, _)| !led(arrow[1])).filter_map(|(_, pair)| *pair).collect();
        if steps.is_empty() {
            if between.iter().all(Option::is_none) { return None; }
            let rest = Net { arrows: net.arrows.iter().zip(&between).filter(|(_, pair)| pair.is_none()).map(|(arrow, _)| *arrow).collect(), ..net.clone() };
            let (mut of, rows) = blocks(&rest, beside);
            // The one that stands before the other may have room to stand behind it.
            for ([from, to], _) in net.arrows.iter().zip(&between).filter(|(_, pair)| pair.is_some()) {
                let (early, layer) = if of[*from] < of[*to] { (*from, of[*to]) } else { (*to, of[*from]) };
                if rest.arrows.iter().all(|arrow| arrow[0] != early || of[arrow[1]] > layer) { of[early] = layer; }
            }
            steps = net.arrows.iter().zip(&between).filter(|([from, to], _)| of[*from] != of[*to]).filter_map(|(_, pair)| *pair).collect();
            if steps.is_empty() {
                let mut layers = Layers::new(&rest, of, rows);
                layers.across = between.iter().map(Option::is_some).collect();
                return net.arrows.iter().zip(&layers.across).all(|([from, to], across)| !across || layers.of[*from] == layers.of[*to]).then_some(layers);
            }
        }
        for pair in &mut between { if pair.is_some_and(|pair| steps.contains(&pair)) { *pair = None; } }
    }
}

/// The layers with a box at the end of one group level with the box of another group from which the only arrow to it comes, where the two groups
/// stand beside each other anyway: the standby database of a second zone is a copy of the first one and no step after it. `None` where there
/// is no such box.
pub(super) fn copies(net: &Net, known: &Layers) -> Option<Layers> {
    let mut of = known.of.clone();
    let across: Vec<bool> = net.arrows.iter().map(|arrow| {
        let [from, to] = *arrow;
        let Some(groups) = net.divided(arrow) else { return false; };
        let beside = |node: usize| node != to && net.part(groups[0], node).is_none() == net.part(groups[0], to).is_none() && groups.iter().any(|group| net.part(*group, node).is_some()) && known.of[node] <= known.of[from];
        let copy = known.of[to] == known.of[from] + 1 && net.arrows.iter().filter(|arrow| arrow.contains(&to)).count() == 1 && (0..net.home.len()).any(beside);
        if copy { of[to] = known.of[from]; }
        copy
    }).collect();
    if net.combs > 0 || !across.contains(&true) { return None; }
    let rest = Net { arrows: net.arrows.iter().zip(&across).filter(|(_, across)| !**across).map(|(arrow, _)| *arrow).collect(), ..net.clone() };
    let mut layers = Layers::new(&rest, of, known.rows.clone());
    (layers.across, layers.lanes) = (across, known.lanes);
    Some(layers)
}

/// The layers with each detour on the side: a step to which one answer of a decision leads, and after which the flow goes on where another
/// answer leads without it. Beside the decision, like a step back, it leaves that other way one straight line and the flow a layer shorter.
/// With `exits` the same holds for a box with which one answer ends while another one leads on. `None` where there is no such box.
pub(super) fn detours(net: &Net, decisions: &[bool], known: &Layers, exits: bool) -> Option<Layers> {
    let mut beside = vec![None; net.home.len()];
    let after = |node: usize| net.arrows.iter().filter(move |arrow| arrow[0] == node).map(|arrow| arrow[1]);
    // Where all answers end somewhere, the first one goes straight on.
    let exit = |from: usize, step: usize| exits && after(from).any(|to| to != step && known.of[to] > known.of[from] && (after(to).next().is_some() || after(from).take_while(|other| *other != step).any(|other| other == to)));
    for step in 0..net.home.len() {
        let mut into = net.arrows.iter().filter(|arrow| arrow[1] == step).map(|arrow| arrow[0]);
        let mut out = after(step);
        let (Some(from), None) = (into.next(), into.next()) else { continue; };
        let taken = known.beside[from].is_some() || known.beside.contains(&Some(from)) || beside.contains(&Some(from));
        if !decisions[from] || decisions[step] || taken || net.home[step] != net.home[from] { continue; }
        let aside = match (out.next(), out.next()) { (Some(to), None) => known.of[to] > known.of[from] && net.arrows.contains(&[from, to]), (None, _) => exit(from, step), _ => false };
        if aside { beside[step] = Some(from); }
    }
    if net.combs > 0 || beside.iter().all(Option::is_none) { return None; }
    let rest = Net { arrows: net.arrows.iter().filter(|[from, to]| beside[*to] != Some(*from)).copied().collect(), ..net.clone() };
    let (mut of, rows) = blocks(&rest, false);
    for (step, from) in beside.iter().enumerate() { if let Some(from) = from { of[step] = of[*from]; } }
    let mut layers = Layers::new(net, of, rows);
    for (step, from) in beside.into_iter().enumerate().filter(|(_, from)| from.is_some()) {
        if layers.beside.contains(&from) { return None; }
        layers.beside[step] = from;
    }
    Some(layers)
}

/// The layers of the boxes whatever group they stand in, where fewer arrows lead back then than in `blocks`. The groups are lanes along the
/// flow, as in a diagram of who does what: the work goes from one to the next and returns to the first, and each step stands behind the one
/// before it.
pub(super) fn lanes(net: &Net, blocks: &Layers) -> Option<Layers> {
    if net.combs > 0 || net.around.len() < 2 { return None; }
    let (of, rows) = self::blocks(&Net { home: vec![0; net.home.len()], around: vec![0], arrows: net.arrows.clone(), combs: 0 }, false);
    let mut layers = Layers::new(net, of, rows);
    layers.lanes = !net.home.contains(&0);
    (layers.returning(net) < blocks.returning(net)).then_some(layers)
}

/// The layers where each group takes some of its own, and the rows of the boxes without arrows.
fn blocks(net: &Net, beside: bool) -> (Vec<usize>, Vec<[usize; 2]>) {
    let parts = net.parts();
    let mut of = vec![0; net.home.len()];
    let mut span = vec![1; net.around.len()];
    let mut rows = Vec::new();
    // From the inside out: how many layers a frame takes is known when the frame around it is arranged.
    let mut frames: Vec<usize> = (0..net.around.len()).collect();
    frames.sort_by_key(|frame| std::cmp::Reverse(net.depth(*frame)));
    for frame in frames {
        let parts = &parts[frame];
        if net.is_comb(frame) {
            for (at, part) in parts.iter().enumerate() { if let Part::Box(node) = part { of[*node] = at / 2; } }
            span[frame] = parts.len().div_ceil(2);
            continue;
        }
        let index = |node: usize| net.part(frame, node).and_then(|part| parts.iter().position(|known| *known == part));
        let spans: Vec<usize> = parts.iter().map(|part| match part { Part::Box(_) => 1, Part::Frame(inner) => span[*inner] }).collect();
        // Each arrow with the number of layers that it leads on. The layers of the boxes count from the start of their part so far.
        let (mut inside, mut outside) = (Vec::new(), vec![[0_usize; 2]; parts.len()]);
        for [from, to] in &net.arrows {
            match (index(*from), index(*to)) {
                (Some(one), Some(other)) => if one != other { inside.push(([one, other], if beside && matches!(parts[other], Part::Box(_)) { of[*from] + 1 } else { spans[one] })); },
                (Some(one), None) => outside[one][0] += 1,
                (None, Some(other)) => outside[other][1] += 1,
                (None, None) => {}
            }
        }
        let mut starts = starts(spans.len(), &inside);
        let mut taken = (0..parts.len()).filter(|part| starts[*part].is_some() || outside[*part] != [0, 0] || matches!(parts[*part], Part::Frame(_)))
            .map(|part| starts[part].unwrap_or(0) + spans[part]).max().unwrap_or(0);
        // What has arrows to the outside only stands where they leave the frame or come in.
        for part in 0..parts.len() {
            if starts[part].is_none() && outside[part] != [0, 0] { starts[part] = Some(if outside[part][0] > outside[part][1] { taken - spans[part] } else { 0 }); }
        }
        // And what has none at all fills rows below the rest.
        let loose: Vec<(usize, usize)> = (0..parts.len()).filter(|part| starts[*part].is_none()).filter_map(|part| match parts[part] { Part::Box(node) => Some((part, node)), Part::Frame(_) => None }).collect();
        let columns = if taken > 0 { taken } else { ((loose.len() as f64 / 1.5).sqrt().round() as usize).max(1) };
        for (at, (part, node)) in loose.iter().enumerate() {
            starts[*part] = Some(at % columns);
            if at % columns > 0 { rows.push([loose[at - 1].1, *node]); }
        }
        if !loose.is_empty() { taken = taken.max(columns.min(loose.len())); }
        span[frame] = taken.max(1);
        for (part, start) in parts.iter().zip(starts) {
            let start = start.unwrap_or(0);
            for node in 0..net.home.len() { if net.part(frame, node) == Some(*part) { of[node] += start; } }
        }
    }
    (of, rows)
}

/// The first layer of each of `count` parts, so that every arrow leads on by as many layers as it asks for. An arrow that closes a circle does
/// not count: the walk along the arrows begins with what no arrow leads to, and then follows the order of the input. `None` for a part without
/// arrows to others.
fn starts(count: usize, arrows: &[([usize; 2], usize)]) -> Vec<Option<usize>> {
    // Arrows between the same two parts count as one, for the way that most of them go. As many both ways are a circle of two.
    let mut ways: Vec<([usize; 2], isize)> = Vec::new();
    for (arrow, _) in arrows {
        let [from, to] = *arrow;
        match ways.iter_mut().find(|(way, _)| *way == [from, to] || *way == [to, from]) {
            Some((way, more)) => *more += if way == arrow { 1 } else { -1 },
            None => ways.push((*arrow, 1)),
        }
    }
    let mut ways: Vec<[usize; 3]> = ways.into_iter().flat_map(|([from, to], more)| [(more >= 0).then_some([from, to]), (more <= 0).then_some([to, from])]).flatten()
        .map(|way| [way[0], way[1], arrows.iter().filter(|(arrow, _)| *arrow == way).map(|(_, length)| *length).max().unwrap_or(1)]).collect();
    let mut roots: Vec<usize> = (0..count).filter(|part| ways.iter().any(|way| way[..2].contains(part))).collect();
    let connected = roots.clone();
    roots.sort_by_key(|part| ways.iter().any(|way| way[1] == *part));
    let (mut state, mut order, mut closing) = (vec![0_u8; count], Vec::new(), vec![false; ways.len()]);
    for root in roots {
        if state[root] != 0 { continue; }
        state[root] = 1;
        let mut open = vec![(root, 0)];
        while let Some((part, next)) = open.pop() {
            let Some(way) = (next..ways.len()).find(|way| ways[*way][0] == part) else { state[part] = 2; order.push(part); continue; };
            open.push((part, way + 1));
            let to = ways[way][1];
            match state[to] {
                0 => { state[to] = 1; open.push((to, 0)); }
                1 => closing[way] = true,
                _ => {}
            }
        }
    }
    order.reverse();
    let mut closing = closing.into_iter();
    ways.retain(|_| !closing.next().unwrap_or(false));
    let mut start = vec![0; count];
    for part in &order { start[*part] = ways.iter().filter(|way| way[1] == *part).map(|way| start[way[0]] + way[2]).max().unwrap_or(0); }
    // The longest path puts everything as early as it can stand. What more arrows leave than reach moves to them: a source stands right before
    // the first box that it leads to.
    for _ in 0..3 {
        for part in order.iter().rev() {
            let into = ways.iter().filter(|way| way[1] == *part).map(|way| start[way[0]] + way[2]);
            let onward = ways.iter().filter(|way| way[0] == *part).map(|way| start[way[1]] - way[2]);
            let more = onward.clone().count() > into.clone().count();
            start[*part] = match (into.max(), onward.min()) {
                (_, Some(last)) if more => last,
                (Some(before), _) => before,
                (None, _) => start[*part],
            };
        }
    }
    let first = connected.iter().map(|part| start[*part]).min().unwrap_or(0);
    (0..count).map(|part| connected.contains(&part).then(|| start[part] - first)).collect()
}

/// Moves each step back beside the box that leads to it, where that box has another way on. The way on stays one straight line then, and the
/// loop is as short as it can be.
fn steps_back(net: &Net, of: &mut [usize]) -> Vec<Option<usize>> {
    let mut beside = vec![None; of.len()];
    for step in 0..of.len() {
        let mut into = net.arrows.iter().filter(|arrow| arrow[1] == step).map(|arrow| arrow[0]);
        let (Some(from), None) = (into.next(), into.next()) else { continue; };
        let mut out = net.arrows.iter().filter(|arrow| arrow[0] == step).map(|arrow| arrow[1]).peekable();
        if out.peek().is_none() || out.any(|to| of[to] > of[from]) { continue; }
        let way_on = net.arrows.iter().any(|arrow| arrow[0] == from && arrow[1] != step && of[arrow[1]] > of[from]);
        if !way_on || net.home[step] != net.home[from] || of[step] <= of[from] || beside[from].is_some() || beside.contains(&Some(from)) { continue; }
        beside[step] = Some(from);
        of[step] = of[from];
    }
    beside
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry { Item(usize), Rack(usize) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The diagram itself, or a group with its frame.
    Frame,
    /// A part of the diagram without arrows to the others, or one row of a long chain. It has no frame, and nothing else stands between.
    Band,
    /// A box with the step that stands beside it.
    Pair,
    /// Boxes on both sides of the line that joins them to another one. It has no frame, and its order is given.
    Comb,
}

/// What stands together, with the order of its parts across the flow.
#[derive(Clone, Debug)]
pub(super) struct Rack {
    pub kind: Kind,
    pub around: usize,
    pub entries: Vec<Entry>,
    /// Its first and its last layer.
    pub first: usize,
    pub last: usize,
}

/// A box, or a line that passes layers: what needs a place of its own across the flow.
#[derive(Clone, Copy, Debug)]
pub(super) struct Item { pub home: usize, pub first: usize, pub last: usize }

/// The way of an arrow, whose ends are the items of its boxes.
#[derive(Clone, Debug)]
pub(super) enum Way {
    /// From layer to layer: a box, the lines through the layers between, and a box. `back` where the arrow itself leads the other way.
    Through { path: Vec<usize>, back: bool },
    /// Along a lane beside everything between the two boxes: the box in the earlier layer, the lane, and the box in the later one.
    Round { low: usize, lane: usize, high: usize, back: bool },
    /// Between a box and the step beside it.
    Beside { one: usize, other: usize },
    /// Straight across the flow, between two boxes of one layer in different groups.
    Across { one: usize, other: usize },
    /// From the last box of a row to the first of the next.
    Turn { from: usize, to: usize },
    /// From a row to the next one around the end of it: a box and the lines through the layers behind it, then the lines through the layers of
    /// the next row and a box. Arrows from one box have the first part in common.
    Wrap { out: Vec<usize>, into: Vec<usize> },
    /// Between a box of a comb and the box on which the comb hangs. `path` leads from that one through the layers between to the line of the
    /// comb, or from there to it, and all arrows of the comb have it in common.
    Branch { path: Vec<usize>, tooth: usize },
}

/// The order of a diagram.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    /// The boxes in the order of the input, then the lines.
    pub items: Vec<Item>,
    pub boxes: usize,
    /// The frames, then the other racks.
    pub racks: Vec<Rack>,
    pub ways: Vec<Way>,
    pub layers: usize,
    /// The place of each item in the one order of the diagram.
    pub rank: Vec<usize>,
    /// The first place in each rack and the one after its last.
    pub reach: Vec<[usize; 2]>,
    /// What is joined between each layer and the next.
    pub links: Vec<Vec<[usize; 2]>>,
    /// The boxes that a lane joins from the side, each with the lane and its layer.
    pub stubs: Vec<[usize; 3]>,
    /// The boxes that arrows across the flow join, with their layer, and the groups between which these arrows lead.
    pub across: Vec<([usize; 3], [usize; 2])>,
    /// What leads around the end of a row: the row, what of the arrow stands there last, and what of it stands first in the next one.
    pub wraps: Vec<[usize; 3]>,
    /// What stands in each layer.
    within: Vec<Vec<usize>>,
    /// The rows of a chain keep their order.
    fixed: bool,
    /// The place of each box in the order that is wished for: that of the input, but for what `lead` puts first.
    wish: Vec<usize>,
}

/// How much worse than nothing each flaw of an order is.
const CROSSING: usize = 2;
const THROUGH_FRAME: usize = 3;
const STUB_OVER_BOX: usize = 5;
const STUB_OVER_LINE: usize = 2;

/// Places before which a chain may go on in the next row: one arrow alone leads there, from a box that stands alone to one that stands alone,
/// and no group has a part on either side.
pub(super) fn turns(net: &Net, layers: &Layers) -> Vec<usize> {
    (1..layers.count).filter(|layer| {
        let mut over = net.arrows.iter().filter(|arrow| (layers.of[arrow[0]] < *layer) != (layers.of[arrow[1]] < *layer));
        let (Some([from, to]), None) = (over.next(), over.next()) else { return false; };
        let alone = |node: usize| layers.of.iter().filter(|of| **of == layers.of[node]).count() == 1;
        layers.of[*from] + 1 == layers.of[*to] && alone(*from) && alone(*to) && !layers.divides(net, *layer)
    }).collect()
}

/// At most so many boxes lead on to the next row around the end of theirs.
const STRANDS: usize = 3;

/// More places for a next row, where several arrows lead on. None of them may lead back, and those from one box run on one line, for which
/// they have to be `alike`.
pub(super) fn wraps(net: &Net, layers: &Layers, alike: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    (1..layers.count).filter(|layer| {
        let before = |node: usize| layers.of[node] < *layer;
        let over: Vec<usize> = (0..net.arrows.len()).filter(|arrow| { let [from, to] = net.arrows[*arrow]; before(from) != before(to) }).collect();
        let mut strands: Vec<usize> = over.iter().map(|arrow| net.arrows[*arrow][0]).collect();
        strands.sort_unstable();
        strands.dedup();
        (1..=STRANDS).contains(&strands.len()) && over.iter().all(|arrow| before(net.arrows[*arrow][0]) && net.comb(&net.arrows[*arrow]).is_none())
            && over.iter().enumerate().all(|(at, one)| over[at + 1..].iter().all(|other| net.arrows[*one][0] != net.arrows[*other][0] || alike(*one, *other)))
            && !layers.divides(net, *layer)
    }).collect()
}

/// The places among `turns` at which `rows` rows are as short as they can be. `None` where so many rows are not possible.
pub(super) fn cuts(turns: &[usize], count: usize, rows: usize) -> Option<Vec<usize>> {
    (count.div_ceil(rows)..=count).find_map(|most| {
        let (mut cuts, mut start) = (Vec::new(), 0);
        while count - start > most {
            let cut = *turns.iter().rfind(|turn| **turn > start && **turn <= start + most)?;
            cuts.push(cut);
            start = cut;
        }
        (cuts.len() + 1 == rows).then_some(cuts)
    })
}

impl Plan {
    /// `cuts` has the layers before which the next row begins, and `decisions` tells which boxes are one.
    pub(super) fn new(net: &Net, layers: &Layers, cuts: &[usize], decisions: &[bool]) -> Self {
        let row = |layer: usize| cuts.iter().filter(|cut| layer >= **cut).count();
        let at: Vec<usize> = layers.of.iter().map(|layer| layer - row(*layer).checked_sub(1).map_or(0, |cut| cuts[cut])).collect();
        let mut plan = Self {
            items: at.iter().enumerate().map(|(node, layer)| Item { home: net.home[node], first: *layer, last: *layer }).collect(), boxes: at.len(),
            racks: net.parts().into_iter().zip(&net.around).enumerate().map(|(frame, (parts, around))| Rack {
                kind: if net.is_comb(frame) { Kind::Comb } else { Kind::Frame }, around: *around, entries: parts.into_iter().map(|part| match part { Part::Box(node) => Entry::Item(node), Part::Frame(frame) => Entry::Rack(frame) }).collect(), first: usize::MAX, last: 0,
            }).collect(),
            ways: Vec::new(), layers: at.iter().max().map_or(1, |last| last + 1), rank: Vec::new(), reach: Vec::new(), links: Vec::new(), stubs: Vec::new(), across: Vec::new(), wraps: Vec::new(), within: Vec::new(), fixed: !cuts.is_empty(), wish: (0..at.len()).map(|node| 2 * node + 1).collect(),
        };
        let turns = if cuts.is_empty() { Vec::new() } else { turns(net, layers) };
        plan.bands(net, &layers.of, &row, cuts.len() + 1);
        for (step, from) in layers.beside.iter().enumerate() { if let Some(from) = from { plan.pair(*from, step); } }
        for node in 0..plan.boxes {
            let mut rack = plan.items[node].home;
            loop {
                plan.racks[rack].first = plan.racks[rack].first.min(at[node]);
                plan.racks[rack].last = plan.racks[rack].last.max(at[node]);
                if rack == 0 { break; }
                rack = plan.racks[rack].around;
            }
        }
        for rack in 0..net.around.len() {
            if rack > 0 && !(layers.lanes && net.around[rack] == 0) { continue; }
            plan.racks[rack].first = 0;
            plan.racks[rack].last = plan.layers - 1;
        }
        for rack in 0..net.around.len() {
            if !net.is_comb(rack) { continue; }
            let (line, known) = (Entry::Item(plan.items.len()), &mut plan.racks[rack]);
            plan.items.push(Item { home: rack, first: known.first, last: known.last });
            let teeth = std::mem::take(&mut known.entries);
            known.entries = teeth.iter().step_by(2).copied().chain([line]).chain(teeth.iter().skip(1).step_by(2).copied()).collect();
        }
        for ([from, to], across) in net.arrows.iter().zip(&layers.across) {
            let way = if let Some(way) = plan.branch(*from, *to) { way }
                else if let Some(groups) = net.divided(&[*from, *to]).filter(|_| *across) { plan.across.push(([*from, *to, at[*from]], groups)); Way::Across { one: *from, other: *to } }
                else if row(layers.of[*from]) != row(layers.of[*to]) { if turns.contains(&cuts[row(layers.of[*from])]) { Way::Turn { from: *from, to: *to } } else { plan.wrap(row(layers.of[*from]), *from, *to) } }
                else if layers.beside[*from] == Some(*to) || layers.beside[*to] == Some(*from) { Way::Beside { one: *from, other: *to } }
                else if at[*from] < at[*to] { plan.through(*from, *to, false) }
                else if at[*from] == at[*to] + 1 && layers.beside[*from].is_none() && decisions.get(*from) != Some(&true) { plan.through(*to, *from, true) }
                else { plan.round(*to, *from, layers.beside[*from].is_some()) };
            plan.ways.push(way);
        }
        plan.lead(net, layers, decisions);
        plan.links = vec![Vec::new(); plan.layers];
        for way in &plan.ways {
            match way {
                Way::Through { path, .. } => for pair in path.windows(2) { plan.links[plan.items[pair[0]].last].push([pair[0], pair[1]]); },
                Way::Round { low, lane, high, .. } => {
                    plan.stubs.push([*low, *lane, plan.items[*low].first]);
                    if plan.items[*lane].last < plan.items[*high].first { plan.links[plan.items[*lane].last].push([*lane, *high]); }
                    else { plan.stubs.push([*high, *lane, plan.items[*high].first]); }
                }
                Way::Branch { path, tooth } => {
                    for pair in path.windows(2) {
                        let (links, link) = (&mut plan.links[plan.items[pair[0]].last], [pair[0], pair[1]]);
                        if !links.contains(&link) { links.push(link); }
                    }
                    let line = path[if path[0] < plan.boxes { path.len() - 1 } else { 0 }];
                    plan.stubs.push([*tooth, line, plan.items[*tooth].first]);
                }
                Way::Wrap { out, into } => for pair in out.windows(2).chain(into.windows(2)) {
                    let (links, link) = (&mut plan.links[plan.items[pair[0]].last], [pair[0], pair[1]]);
                    if !links.contains(&link) { links.push(link); }
                },
                Way::Beside { .. } | Way::Across { .. } | Way::Turn { .. } => {}
            }
        }
        for item in plan.boxes..plan.items.len() { for layer in plan.items[item].first..plan.items[item].last { plan.links[layer].push([item, item]); } }
        plan.order();
        plan
    }

    /// Racks for what stands apart: the rows of a chain, the parts of the diagram that no arrow joins, and the boxes without arrows.
    fn bands(&mut self, net: &Net, of: &[usize], row: &dyn Fn(usize) -> usize, rows: usize) {
        let entries = std::mem::take(&mut self.racks[0].entries);
        let holds = |entry: &Entry, node: usize| net.part(0, node) == Some(match entry { Entry::Item(node) => Part::Box(*node), Entry::Rack(frame) => Part::Frame(*frame) });
        let band: Vec<usize> = if rows > 1 {
            entries.iter().map(|entry| (0..self.boxes).find(|node| holds(entry, *node)).map_or(0, |node| row(of[node]))).collect()
        } else {
            let mut band: Vec<usize> = (0..entries.len()).collect();
            let index = |node: usize| entries.iter().position(|entry| holds(entry, node)).unwrap_or(0);
            for [from, to] in &net.arrows {
                let (one, other) = (band[index(*from)], band[index(*to)]);
                for known in &mut band { if *known == one.max(other) { *known = one.min(other); } }
            }
            // All boxes without arrows share one band, the last.
            for (at, entry) in entries.iter().enumerate() {
                if matches!(entry, Entry::Item(node) if !net.arrows.iter().any(|arrow| arrow.contains(node))) { band[at] = usize::MAX; }
            }
            band
        };
        let mut kinds = band.clone();
        kinds.sort_unstable();
        kinds.dedup();
        if kinds.len() < 2 { self.racks[0].entries = entries; return; }
        for kind in kinds {
            let rack = self.racks.len();
            let members: Vec<Entry> = entries.iter().zip(&band).filter(|(_, band)| **band == kind).map(|(entry, _)| *entry).collect();
            for member in &members { match member { Entry::Item(item) => self.items[*item].home = rack, Entry::Rack(inner) => self.racks[*inner].around = rack } }
            self.racks.push(Rack { kind: Kind::Band, around: 0, entries: members, first: usize::MAX, last: 0 });
            self.racks[0].entries.push(Entry::Rack(rack));
        }
    }

    fn pair(&mut self, upper: usize, lower: usize) {
        let (rack, home) = (self.racks.len(), self.items[upper].home);
        let entries = &mut self.racks[home].entries;
        entries.retain(|entry| *entry != Entry::Item(lower));
        for entry in entries.iter_mut() { if *entry == Entry::Item(upper) { *entry = Entry::Rack(rack); } }
        for item in [upper, lower] { self.items[item].home = rack; }
        self.racks.push(Rack { kind: Kind::Pair, around: home, entries: vec![Entry::Item(upper), Entry::Item(lower)], first: usize::MAX, last: 0 });
    }

    /// The racks around an item from the inside out, without the pairs.
    pub(super) fn homes(&self, item: usize) -> Vec<usize> {
        let mut homes = vec![self.items[item].home];
        while homes[homes.len() - 1] != 0 { homes.push(self.racks[homes[homes.len() - 1]].around); }
        homes.retain(|rack| self.racks[*rack].kind != Kind::Pair);
        homes
    }

    /// Where an arrow comes to a decision from the row before, the longest of the ways on goes first. It runs straight, and the others leave the
    /// decision on the side that this arrow does not need.
    fn lead(&mut self, net: &Net, layers: &Layers, decisions: &[bool]) {
        let mut ahead = vec![0_usize; self.boxes];
        let mut walk: Vec<usize> = (0..self.boxes).collect();
        walk.sort_by_key(|node| std::cmp::Reverse(layers.of[*node]));
        for node in walk { ahead[node] = net.arrows.iter().filter(|[from, to]| *from == node && layers.of[*to] > layers.of[node]).map(|[_, to]| ahead[*to] + 1).max().unwrap_or(0); }
        let starts: Vec<usize> = self.ways.iter().filter_map(|way| if let Way::Turn { to, .. } = way { Some(*to) } else { None }).filter(|start| decisions.get(*start) == Some(&true)).collect();
        for start in starts {
            let next: Vec<usize> = self.next(start).into_iter().filter(|item| *item < self.boxes).collect();
            let longest = next.iter().map(|node| ahead[*node]).max().unwrap_or(0);
            let mut longer = next.iter().copied().filter(|node| ahead[*node] == longest);
            if let (Some(main), None) = (longer.next(), longer.next()) { self.wish[main] = next.iter().map(|node| 2 * node).min().unwrap_or(0); }
        }
        // The search moves one thing at a time, so it has to begin near what is wished for: with the lines behind the boxes, if there is a wish.
        for rack in 0..self.racks.len() {
            let entries = &self.racks[rack].entries;
            if !matches!(self.racks[rack].kind, Kind::Frame | Kind::Band) || rack == 0 && self.fixed || entries.iter().filter_map(|entry| self.named(*entry)).is_sorted() { continue; }
            let mut entries = entries.clone();
            entries.sort_by_key(|entry| self.named(*entry).unwrap_or(usize::MAX));
            self.racks[rack].entries = entries;
        }
    }

    /// The items to which the arrows that leave `node` at the front lead in the next layer.
    pub(super) fn next(&self, node: usize) -> Vec<usize> {
        self.ways.iter().filter_map(|way| match way { Way::Through { path, back: false } | Way::Wrap { out: path, .. } if path[0] == node => path.get(1).copied(), _ => None }).collect()
    }

    /// Whether an arrow that leads back joins `node` from a lane behind it across the flow, or from one before it.
    pub(super) fn returns(&self, node: usize, behind: bool) -> bool {
        self.ways.iter().any(|way| matches!(way, Way::Round { low, lane, high, .. } if [*low, *high].contains(&node) && (self.rank[*lane] > self.rank[node]) == behind))
    }

    /// Whether a box stands in a group.
    pub(super) fn framed(&self, item: usize) -> bool { self.homes(item).iter().any(|rack| *rack != 0 && self.racks[*rack].kind == Kind::Frame) }

    /// Puts a line into a rack, next to where `near` stands in there.
    fn line(&mut self, home: usize, first: usize, last: usize, near: &[usize]) -> usize {
        let item = self.items.len();
        self.items.push(Item { home, first, last });
        let inside = |entry: &Entry, node: usize| match entry { Entry::Item(known) => *known == node, Entry::Rack(rack) => {
            let mut at = self.items[node].home;
            loop { if at == *rack { return true; } if at == 0 { return false; } at = self.racks[at].around; }
        } };
        let place = near.iter().find_map(|node| self.racks[home].entries.iter().position(|entry| inside(entry, *node))).map_or(self.racks[home].entries.len(), |place| place + 1);
        self.racks[home].entries.insert(place, Entry::Item(item));
        item
    }

    /// A way from layer to layer.
    fn through(&mut self, low: usize, high: usize, back: bool) -> Way {
        let mut path = vec![low];
        path.extend(self.passing(low, high, self.items[low].last + 1..self.items[high].first));
        path.push(high);
        Way::Through { path, back }
    }

    /// The way of an arrow from one row to the next.
    fn wrap(&mut self, row: usize, from: usize, to: usize) -> Way {
        let known = self.ways.iter().find_map(|way| match way { Way::Wrap { out, .. } if out[0] == from => Some(out.clone()), _ => None });
        let out = known.unwrap_or_else(|| {
            let homes = self.homes(from);
            let end = self.racks[homes[homes.len() - 2]].last;
            std::iter::once(from).chain(self.passing(from, from, self.items[from].last + 1..end + 1)).collect()
        });
        let mut into = self.passing(to, to, 0..self.items[to].first);
        into.push(to);
        self.wraps.push([row, out[out.len() - 1], into[0]]);
        Way::Wrap { out, into }
    }

    /// What leads on from a row around its end, in order.
    pub(super) fn strands(&self, row: usize) -> Vec<usize> {
        let mut strands: Vec<usize> = self.wraps.iter().filter(|wrap| wrap[0] == row).map(|wrap| wrap[1]).collect();
        strands.sort_unstable_by_key(|item| self.rank[*item]);
        strands.dedup();
        strands
    }

    /// The way of an arrow that belongs to a comb.
    fn branch(&mut self, from: usize, to: usize) -> Option<Way> {
        let tooth = [from, to].into_iter().find(|node| self.racks[self.items[*node].home].kind == Kind::Comb)?;
        let rack = self.items[tooth].home;
        let known = self.ways.iter().find_map(|way| match way { Way::Branch { path, tooth } if self.items[*tooth].home == rack => Some(path.clone()), _ => None });
        if let Some(path) = known { return Some(Way::Branch { path, tooth }); }
        let line = (self.boxes..self.items.len()).find(|item| self.items[*item].home == rack)?;
        let (mut path, first, last) = (Vec::new(), self.racks[rack].first, self.racks[rack].last);
        if tooth == to {
            path.push(from);
            path.extend(self.passing(from, to, self.items[from].last + 1..first));
            path.push(line);
        } else {
            path.push(line);
            path.extend(self.passing(from, to, last + 1..self.items[to].first));
            path.push(to);
        }
        Some(Way::Branch { path, tooth })
    }

    /// The lines through `layers` between two boxes, or between a box and an end of its row, where both are the same. In each layer the line
    /// belongs to the innermost group of either end that takes this layer.
    fn passing(&mut self, low: usize, high: usize, layers: std::ops::Range<usize>) -> Vec<usize> {
        let (from, to) = (self.homes(low), self.homes(high));
        let common = from.iter().copied().find(|rack| low != high && to.contains(rack)).unwrap_or(0);
        let mut runs: Vec<(usize, usize, usize)> = Vec::new();
        for layer in layers {
            let own = |homes: &[usize]| homes.iter().copied().take_while(|rack| *rack != common).find(|rack| (self.racks[*rack].first..=self.racks[*rack].last).contains(&layer));
            let home = own(&from).or_else(|| own(&to)).unwrap_or(common);
            match runs.last_mut() { Some((known, _, last)) if *known == home => *last = layer, _ => runs.push((home, layer, layer)) }
        }
        runs.into_iter().map(|(home, first, last)| self.line(home, first, last, &[low, high])).collect()
    }

    /// A lane beside everything between two boxes. That of a step beside another box begins at the side of the step that faces the flow, so
    /// it does not take the layer of the step.
    fn round(&mut self, low: usize, high: usize, step: bool) -> Way {
        let (one, other) = (self.homes(low), self.homes(high));
        let home = one.iter().copied().find(|rack| other.contains(rack)).unwrap_or(0);
        let last = self.items[high].first - usize::from(step && self.items[high].first > self.items[low].first);
        let lane = self.line(home, self.items[low].first, last, &[high, low]);
        Way::Round { low, lane, high, back: true }
    }

    fn number(&mut self) {
        self.rank.resize(self.items.len(), 0);
        self.reach.resize(self.racks.len(), [0, 0]);
        let mut next = 0;
        self.visit(0, &mut next);
    }

    fn visit(&mut self, rack: usize, next: &mut usize) {
        self.reach[rack][0] = *next;
        for at in 0..self.racks[rack].entries.len() {
            match self.racks[rack].entries[at] {
                Entry::Item(item) => { self.rank[item] = *next; *next += 1; }
                Entry::Rack(inner) => self.visit(inner, next),
            }
        }
        self.reach[rack][1] = *next;
    }

    /// Whether two links between the same layers cross.
    pub(super) fn crosses(&self, one: [usize; 2], other: [usize; 2]) -> bool {
        one[0] != other[0] && one[1] != other[1] && (self.rank[one[0]] < self.rank[other[0]]) != (self.rank[one[1]] < self.rank[other[1]])
    }

    /// How many links that do not belong to it pass from one side of a group to the other between a layer and the next, both of them its own.
    fn cuts_through(&self, rack: usize, layer: usize, links: &[[usize; 2]]) -> usize {
        let Rack { kind, first, last, .. } = self.racks[rack];
        if kind == Kind::Pair || rack == 0 || layer < first || layer >= last { return 0; }
        let [start, end] = self.reach[rack];
        links.iter().filter(|[one, other]| { let (one, other) = (self.rank[*one], self.rank[*other]); one < start && other >= end || other < start && one >= end }).count()
    }

    /// The flaws of the order that `moved`, which stands in the layers from `first` to `last`, has a part in. Those of frames and stubs are
    /// counted whole there; in all other layers they stay what they are, wherever it moves.
    fn flaws(&self, moved: &[bool], [first, last]: [usize; 2]) -> usize {
        let mut flaws = 0;
        for (layer, links) in self.links.iter().enumerate().take(last + 1).skip(first.saturating_sub(1)) {
            for (at, one) in links.iter().enumerate() {
                if moved[one[0]] || moved[one[1]] {
                    flaws += CROSSING * links.iter().enumerate().filter(|(other_at, other)| (*other_at > at || !(moved[other[0]] || moved[other[1]])) && self.crosses(*one, **other)).count();
                }
            }
            for rack in 1..self.racks.len() { flaws += THROUGH_FRAME * self.cuts_through(rack, layer, links); }
        }
        for stub in self.stubs.iter().chain(self.across.iter().map(|(ends, _)| ends)).filter(|stub| (first..=last).contains(&stub[2])) {
            flaws += self.between(stub).map(|item| if item < self.boxes { STUB_OVER_BOX } else { STUB_OVER_LINE }).sum::<usize>();
        }
        // Around the ends of the rows nothing crosses that begins in the next one in the same order.
        for (at, [_, out, into]) in self.wraps.iter().enumerate() { flaws += CROSSING * self.wraps[at + 1..].iter().filter(|[_, one, other]| self.crosses([*out, *into], [*one, *other])).count(); }
        flaws
    }

    /// What stands between two items in a layer.
    fn between(&self, [one, other, layer]: &[usize; 3]) -> impl Iterator<Item = usize> + '_ {
        let between = self.rank[*one].min(self.rank[*other]) + 1..self.rank[*one].max(self.rank[*other]);
        self.within[*layer].iter().copied().filter(move |item| between.contains(&self.rank[*item]))
    }

    /// Whether no box and no other group is in the way of the arrows across the flow, which cannot go around anything.
    pub(super) fn free_across(&self) -> bool {
        self.across.iter().all(|(ends, _)| {
            let between = self.rank[ends[0]].min(self.rank[ends[1]])..self.rank[ends[0]].max(self.rank[ends[1]]);
            self.between(ends).all(|item| item >= self.boxes)
                && !self.racks.iter().zip(&self.reach).any(|(rack, [start, end])| rack.kind == Kind::Frame && (rack.first..=rack.last).contains(&ends[2]) && between.start < *start && *end <= between.end)
        })
    }

    /// The first and the last layer of an entry.
    fn extent(&self, entry: Entry) -> [usize; 2] {
        match entry { Entry::Item(item) => [self.items[item].first, self.items[item].last], Entry::Rack(rack) => [self.racks[rack].first, self.racks[rack].last] }
    }

    /// The place that is wished for the first box of an entry. A line has none.
    fn named(&self, entry: Entry) -> Option<usize> {
        match entry { Entry::Item(item) => self.wish.get(item).copied(), Entry::Rack(rack) => self.racks[rack].entries.iter().filter_map(|entry| self.named(*entry)).min() }
    }

    fn mark(&self, entry: Entry, marks: &mut [bool]) {
        match entry { Entry::Item(item) => marks[item] = true, Entry::Rack(rack) => for entry in &self.racks[rack].entries { self.mark(*entry, marks); } }
    }

    /// How often two boxes that share a layer stand in another order than the one wished for, in one rack.
    fn turned(&self, rack: usize, entry: Entry) -> usize {
        let Some(name) = self.named(entry) else { return 0; };
        let [first, last] = self.extent(entry);
        let entries = &self.racks[rack].entries;
        let at = entries.iter().position(|known| *known == entry).unwrap_or(0);
        entries.iter().enumerate().filter(|(_, other)| { let [start, end] = self.extent(**other); start <= last && first <= end })
            .filter(|(place, other)| self.named(**other).is_some_and(|other| (other < name) != (*place < at) && other != name)).count()
    }

    /// How far a line is from what it joins, in places of the order. Of two sides that are as good, the later one counts as nearer.
    fn detour(&self, entry: Entry) -> usize {
        let Entry::Item(line) = entry else { return 0; };
        if line < self.boxes { return 0; }
        let ends = self.links.iter().flatten().filter(|link| link[0] != link[1]).filter_map(|link| if link[0] == line { Some(link[1]) } else if link[1] == line { Some(link[0]) } else { None })
            .chain(self.stubs.iter().filter(|stub| stub[1] == line).map(|stub| stub[0]));
        ends.map(|end| if self.rank[end] < self.rank[line] { 2 * (self.rank[line] - self.rank[end]) - 1 } else { 2 * (self.rank[end] - self.rank[line]) }).sum()
    }

    /// Finds the order with the fewest flaws, and of equal ones the one nearest to the input.
    fn order(&mut self) {
        self.within = (0..self.layers).map(|layer| (0..self.items.len()).filter(|item| (self.items[*item].first..=self.items[*item].last).contains(&layer)).collect()).collect();
        self.number();
        let given: Vec<Vec<Entry>> = self.racks.iter().map(|rack| rack.entries.clone()).collect();
        self.settle();
        let all = vec![true; self.items.len()];
        let judge = |plan: &Self| (plan.flaws(&all, [0, plan.layers]), plan.racks.iter().enumerate().map(|(rack, known)| known.entries.iter().map(|entry| plan.turned(rack, *entry)).sum::<usize>()).sum::<usize>());
        let mut best = (judge(self), self.racks.clone());
        if best.0.0 == 0 && best.0.1 > 0 && !self.fixed {
            // Of several lines that begin at one box the last one stands next to it. With the first one there, what they lead to may keep the
            // order of the input.
            let line = |entry: &Entry| matches!(entry, Entry::Item(item) if *item >= self.boxes);
            let turned: Vec<Vec<Entry>> = given.iter().map(|entries| entries.chunk_by(|one, other| line(one) && line(other)).flat_map(|run| run.iter().rev().copied()).collect()).collect();
            if turned != given {
                for (rack, entries) in self.racks.iter_mut().zip(turned) { rack.entries = entries; }
                self.number();
                self.settle();
                let judged = judge(self);
                if judged < best.0 { best = (judged, self.racks.clone()); }
            }
        }
        if best.0.0 > 0 {
            // Moving one thing at a time stops where two of them would have to move at once. Sorting whole layers by their neighbors gets past that.
            for start in [true, false] {
                for (rack, entries) in self.racks.iter_mut().zip(&given) { rack.entries.clone_from(entries); }
                self.number();
                for forward in [start, !start, start] { self.sweep(forward); }
                self.settle();
                let judged = judge(self);
                if judged < best.0 { best = (judged, self.racks.clone()); }
            }
        }
        self.racks = best.1;
        self.number();
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            let mut moved = false;
            for rack in 0..self.racks.len() {
                if rack == 0 && self.fixed || self.racks[rack].kind == Kind::Comb { continue; }
                for entry in self.racks[rack].entries.clone() { moved |= self.sift(rack, entry); }
            }
            if !moved { break; }
        }
    }

    /// Moves an entry to the best place in its rack. Returns whether that is another one.
    fn sift(&mut self, rack: usize, entry: Entry) -> bool {
        let mut marks = vec![false; self.items.len()];
        self.mark(entry, &mut marks);
        let [first, last] = self.extent(entry);
        let Some(from) = self.racks[rack].entries.iter().position(|known| *known == entry) else { return false; };
        // How near the order is to the input only counts between places with equally many flaws.
        let near = |plan: &Self| (plan.turned(rack, entry), plan.detour(entry));
        let mut best = ((self.flaws(&marks, [first, last]), near(self)), from);
        let mut others = self.racks[rack].entries.clone();
        others.remove(from);
        for place in 0..=others.len() {
            // To pass what stands in other layers changes nothing.
            if place == from || place > 0 && { let [start, end] = self.extent(others[place - 1]); start > last || first > end } { continue; }
            let mut entries = others.clone();
            entries.insert(place, entry);
            self.racks[rack].entries = entries;
            self.number();
            let flaws = self.flaws(&marks, [first, last]);
            if flaws > best.0.0 { continue; }
            let judged = (flaws, near(self));
            if judged < best.0 { best = (judged, place); }
        }
        others.insert(best.1, entry);
        self.racks[rack].entries = others;
        self.number();
        best.1 != from
    }

    /// Sorts each layer by where its neighbors stand in the layer before it, seen in the direction of the sweep.
    fn sweep(&mut self, forward: bool) {
        for step in 1..self.layers {
            let layer = if forward { step } else { self.layers - 1 - step };
            let mut before: Vec<usize> = (0..self.items.len()).filter(|item| { let Item { first, last, .. } = self.items[*item]; let other = if forward { layer - 1 } else { layer + 1 }; first <= other && other <= last }).collect();
            before.sort_by_key(|item| self.rank[*item]);
            let mut seat = vec![0.0; self.items.len()];
            for (at, item) in before.iter().enumerate() { seat[*item] = at as f64; }
            let links = &self.links[if forward { layer - 1 } else { layer }];
            let mut sums = vec![(0.0, 0.0); self.items.len()];
            for [one, other] in links {
                let (at, near) = if forward { (*other, *one) } else { (*one, *other) };
                sums[at].0 += seat[near];
                sums[at].1 += 1.0;
            }
            for rack in usize::from(self.fixed)..self.racks.len() {
                if self.racks[rack].kind == Kind::Comb { continue; }
                let mut keyed: Vec<(usize, f64, Entry)> = self.racks[rack].entries.iter().enumerate().filter_map(|(place, entry)| {
                    let mut marks = vec![false; self.items.len()];
                    self.mark(*entry, &mut marks);
                    let (sum, count) = sums.iter().zip(&marks).filter(|(_, marked)| **marked).fold((0.0, 0.0), |total, (sum, _)| (total.0 + sum.0, total.1 + sum.1));
                    (count > 0.0).then_some((place, sum / count, *entry))
                }).collect();
                let places: Vec<usize> = keyed.iter().map(|(place, _, _)| *place).collect();
                keyed.sort_by(|one, other| one.1.total_cmp(&other.1));
                for (place, (_, _, entry)) in places.into_iter().zip(keyed) { self.racks[rack].entries[place] = entry; }
            }
            self.number();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(boxes: usize, arrows: &[[usize; 2]]) -> Net { Net { home: vec![0; boxes], around: vec![0], arrows: arrows.to_vec(), combs: 0 } }

    fn crossings(plan: &Plan) -> usize { plan.links.iter().map(|links| (0..links.len()).flat_map(|one| (0..one).map(move |other| (one, other))).filter(|(one, other)| plan.crosses(links[*one], links[*other])).count()).sum() }

    #[test]
    fn a_source_stands_right_before_its_first_target_and_a_circle_closes_backwards() {
        // 0 -> 1 -> 2 -> 3, and 4 only leads to 3.
        assert_eq!(layers(&net(5, &[[0, 1], [1, 2], [2, 3], [4, 3]]), false).of, [0, 1, 2, 3, 2]);
        // A circle: the arrow back to the first box of the input does not count.
        assert_eq!(layers(&net(3, &[[0, 1], [1, 2], [2, 0]]), false).of, [0, 1, 2]);
        // Where something leads into the circle, that is the start.
        assert_eq!(layers(&net(3, &[[0, 1], [1, 0], [2, 1]]), false).of, [2, 1, 0]);
    }

    #[test]
    fn a_step_back_stands_beside_the_decision() {
        // Request, check, decision, publish, revise, which leads back to the check.
        let found = layers(&net(5, &[[0, 1], [1, 2], [2, 3], [2, 4], [4, 1]]), false);
        assert_eq!((found.of, found.beside), (vec![0, 1, 2, 3, 2], vec![None, None, None, None, Some(2)]));
        // Without another way on it is the next step like any other.
        assert_eq!(layers(&net(3, &[[0, 1], [1, 2], [2, 0]]), false).beside, [None, None, None]);
    }

    #[test]
    fn groups_take_layers_of_their_own() {
        // Two boxes in each of three groups, and an arrow from each group to the next.
        let tiers = Net { home: vec![1, 1, 2, 2, 3, 3], around: vec![0; 4], arrows: vec![[0, 2], [1, 3], [2, 4], [3, 5]], combs: 0 };
        assert_eq!(layers(&tiers, false).of, [0, 0, 1, 1, 2, 2]);
        // The second group is a chain of two, so the third begins after it, whichever of the two leads there.
        let chain = Net { home: vec![1, 2, 2, 3], around: vec![0; 4], arrows: vec![[0, 1], [1, 2], [1, 3]], combs: 0 };
        assert_eq!(layers(&chain, false).of, [0, 1, 2, 3]);
    }

    #[test]
    fn what_a_group_leads_to_can_stand_beside_the_group() {
        // A group of three boxes in a row. From the first of them an arrow leads to a box outside, and from that one to another.
        let net = Net { home: vec![1, 1, 1, 0, 0], around: vec![0; 2], arrows: vec![[0, 1], [1, 2], [0, 3], [3, 4]], combs: 0 };
        assert_eq!(layers(&net, false).of, [0, 1, 2, 3, 4]);
        assert_eq!(layers(&net, true).of, [0, 1, 2, 1, 2]);
    }

    #[test]
    fn many_that_hang_on_one_box_stand_on_both_sides_of_a_line() {
        // A box, the hub to which it leads, and seven to which the hub leads.
        let arrows: Vec<[usize; 2]> = std::iter::once([0, 1]).chain((2..9).map(|tooth| [1, tooth])).collect();
        let plain = net(9, &arrows);
        assert!(plain.combed(&[0, 0, 0, 0, 0, 1, 1, 1], 1).is_none(), "arrows that look different cannot share a line");
        let combed = plain.combed(&[0; 8], 1).unwrap();
        let found = layers(&combed, false);
        assert!(combed.leads_on(&found));
        assert_eq!(found.of, [0, 1, 2, 2, 3, 3, 4, 4, 5]);
        let plan = Plan::new(&combed, &found, &[], &[]);
        // One line for all of them, joined to the hub once.
        assert_eq!((plan.items.len(), plan.items[9].first, plan.items[9].last, &plan.links[1]), (10, 2, 5, &vec![[1, 9]]));
        assert_eq!((2..9).map(|tooth| plan.rank[tooth] < plan.rank[9]).collect::<Vec<_>>(), [true, false, true, false, true, false, true]);
        // Six that lead to one box stand before it.
        let sources = net(8, &(0..6).map(|tooth| [tooth, 6]).chain([[6, 7]]).collect::<Vec<_>>()).combed(&[0; 7], 1).unwrap();
        assert_eq!(layers(&sources, false).of, [0, 0, 1, 1, 2, 2, 3, 4]);
        // In two combs they take half the layers. The first ones stand in the first comb.
        let twice = plain.combed(&[0; 8], 2).unwrap();
        let found = layers(&twice, false);
        assert_eq!(found.of, [0, 1, 2, 2, 3, 3, 2, 2, 3]);
        let plan = Plan::new(&twice, &found, &[], &[]);
        assert_eq!((plan.items.len(), &plan.links[1]), (11, &vec![[1, 9], [1, 10]]));
        assert!((2..6).chain([9]).all(|item| (6..9).chain([10]).all(|other| plan.rank[item] < plan.rank[other])));
    }

    #[test]
    fn groups_that_only_a_copy_joins_stand_beside_each_other() {
        let grouped = |home: &[usize], arrows: &[[usize; 2]]| Net { home: home.to_vec(), around: vec![0; home.iter().max().unwrap() + 1], arrows: arrows.to_vec(), combs: 0 };
        // An entry, two regions with a server and a database each, and a copy from one database to the other.
        let regions = grouped(&[0, 1, 1, 2, 2], &[[0, 1], [0, 3], [1, 2], [3, 4], [2, 4]]);
        assert_eq!(layers(&regions, false).of, [0, 1, 2, 3, 4]);
        let found = level(&regions, false).unwrap();
        assert_eq!((&found.of, &found.across), (&vec![0, 1, 2, 1, 2], &vec![false, false, false, false, true]));
        let plan = Plan::new(&regions, &found, &[], &[]);
        assert!(plan.free_across() && matches!(plan.ways[4], Way::Across { one: 2, other: 4 }), "{:?}", plan.ways);
        // The end that would stand in an earlier layer goes to that of the other one.
        assert_eq!(level(&grouped(&[0, 1, 2, 2], &[[0, 1], [0, 2], [2, 3], [1, 3]]), false).unwrap().of, [0, 2, 1, 2]);
        // A group to which nothing else leads is the next step.
        assert!(level(&grouped(&[1, 2, 3], &[[0, 1], [1, 2]]), false).is_none());
        // Of three groups beside each other the first and the last have the second one between them.
        let free = |copies: &[[usize; 2]]| { let net = grouped(&[0, 1, 2, 3], &[&[[0, 1], [0, 2], [0, 3]], copies].concat()); Plan::new(&net, &level(&net, false).unwrap(), &[], &[]).free_across() };
        assert!(free(&[[1, 2], [2, 3]]) && !free(&[[1, 2], [2, 3], [1, 3]]));
    }

    #[test]
    fn groups_become_lanes_where_fewer_arrows_lead_back_then() {
        // A customer asks, sales offers, the plant makes it, and the customer receives it.
        let work = Net { home: vec![1, 2, 3, 1], around: vec![0; 4], arrows: vec![[0, 1], [1, 2], [2, 3]], combs: 0 };
        let steps = layers(&work, false);
        assert_eq!(steps.returning(&work), 1);
        let found = lanes(&work, &steps).unwrap();
        assert_eq!((&found.of, found.returning(&work)), (&vec![0, 1, 2, 3], 0));
        let plan = Plan::new(&work, &found, &[], &[]);
        assert_eq!((1..4).map(|rack| [plan.racks[rack].first, plan.racks[rack].last]).collect::<Vec<_>>(), [[0, 3]; 3], "each lane is as long as the diagram");
        // Where each group is a step of its own nothing is gained.
        let line = Net { home: vec![1, 1, 2, 3], ..work };
        assert!(lanes(&line, &layers(&line, false)).is_none());
    }

    #[test]
    fn several_arrows_lead_on_to_the_next_row_in_one_order() {
        // Six in a chain, and a way out that leaves it at the third and joins it again at the last.
        let flow = net(7, &[[0, 1], [1, 2], [2, 3], [3, 4], [4, 5], [2, 6], [6, 5]]);
        let found = layers(&flow, false);
        assert_eq!((turns(&flow, &found), wraps(&flow, &found, |_, _| true)), (vec![1, 2], vec![1, 2, 3, 4, 5]));
        // Two arrows from one box run on one line, so they have to look the same.
        assert_eq!(wraps(&flow, &found, |_, _| false), [1, 2, 4, 5]);
        // Nothing leads back around the end of a row.
        let back = net(7, &[&flow.arrows[..], &[[4, 1]]].concat());
        assert_eq!(wraps(&back, &layers(&back, false), |_, _| true), [1, 5]);
        // The lower one of two leads to what the input names first. That stands below too, or the arrows would cross.
        let two = net(7, &[[0, 1], [1, 2], [2, 3], [2, 4], [3, 6], [4, 5]]);
        let plan = Plan::new(&two, &layers(&two, false), &[4], &[]);
        assert!(plan.links[3].is_empty() && plan.wraps.len() == 2, "{:?} {:?}", plan.links, plan.wraps);
        assert_eq!(plan.rank[3] < plan.rank[4], plan.rank[6] < plan.rank[5]);
        assert_eq!(plan.strands(0).len(), 2);
    }

    #[test]
    fn a_comb_whose_arrows_would_run_against_the_flow_is_no_comb() {
        // The group with the teeth comes first in the input, and a box of it leads to the hub by way of another one.
        let net = Net { home: vec![1, 1, 1, 1, 1, 1, 1, 0, 0], around: vec![0; 2], arrows: [[0, 7], [7, 8]].into_iter().chain((1..7).map(|tooth| [8, tooth])).collect(), combs: 0 };
        let combed = net.combed(&[0; 8], 1).unwrap();
        assert!(!combed.leads_on(&layers(&combed, false)));
    }

    #[test]
    fn an_order_without_crossings_is_found_and_the_input_decides_between_equals() {
        // Two trees whose leaves the input names in another order.
        let layered = |net: &Net| { let layers = layers(net, false); Plan::new(net, &layers, &[], &[]) };
        let tree = net(7, &[[0, 1], [0, 2], [2, 3], [1, 4], [2, 5], [1, 6]]);
        assert_eq!(crossings(&layered(&tree)), 0);
        let hub = layered(&net(5, &[[0, 4], [1, 4], [2, 4], [3, 4]]));
        assert!(hub.rank[0] < hub.rank[1] && hub.rank[1] < hub.rank[2] && hub.rank[2] < hub.rank[3]);
    }

    #[test]
    fn what_several_lines_of_one_box_lead_to_keeps_the_order_of_the_input() {
        // Two boxes in a group, and three outside to which the first of them leads past the second.
        let net = Net { home: vec![1, 1, 0, 0, 0], around: vec![0; 2], arrows: vec![[0, 1], [0, 2], [0, 3], [0, 4]], combs: 0 };
        let plan = Plan::new(&net, &layers(&net, false), &[], &[]);
        assert_eq!(crossings(&plan), 0);
        assert!(plan.rank[2] < plan.rank[3] && plan.rank[3] < plan.rank[4], "{:?}", plan.rank);
    }

    #[test]
    fn a_step_that_one_of_two_answers_skips_stands_beside_the_decision() {
        // The second box is a decision. Both of its answers lead to the third box, one of them by way of the fourth.
        let flow = net(5, &[[0, 1], [1, 2], [1, 3], [3, 2], [2, 4]]);
        let decisions = [false, true, false, false, false];
        let known = layers(&flow, false);
        assert_eq!(known.of, [0, 1, 3, 2, 4]);
        let found = detours(&flow, &decisions, &known, false).unwrap();
        assert_eq!((&found.of, found.beside[3], found.returning(&flow)), (&vec![0, 1, 2, 1, 3], Some(1), 0));
        let plan = Plan::new(&flow, &found, &[], &decisions);
        assert!(matches!(plan.ways[2], Way::Beside { one: 1, other: 3 }) && matches!(&plan.ways[3], Way::Through { path, back: false } if *path == [3, 2]), "{:?}", plan.ways);
        assert!(detours(&flow, &[false; 5], &known, false).is_none(), "only a decision has answers");
        // Where the other answer leads somewhere else, both ways are steps of the flow.
        let apart = net(5, &[[0, 1], [1, 4], [1, 3], [3, 2]]);
        assert!(detours(&apart, &decisions, &layers(&apart, false), false).is_none());
    }

    #[test]
    fn what_an_answer_ends_with_stands_beside_the_decision() {
        // Two decisions in a row. The first one has the exit 2. Both answers of the second one end the flow, and the first of them goes straight on.
        let flow = net(5, &[[0, 2], [0, 1], [1, 3], [1, 4]]);
        let decisions = [true, true, false, false, false];
        let known = layers(&flow, false);
        assert!(detours(&flow, &decisions, &known, false).is_none());
        let found = detours(&flow, &decisions, &known, true).unwrap();
        assert_eq!((&found.of, &found.beside), (&vec![0, 1, 0, 2, 1], &vec![None, None, Some(0), None, Some(1)]));
        assert_eq!((found.exits(&flow), known.exits(&flow)), (Some(true), None));
        // Where a decision leads on to two others, the ends are those of a tree.
        let tree = net(7, &[[0, 1], [0, 2], [1, 3], [1, 4], [2, 5], [2, 6]]);
        let found = detours(&tree, &[true, true, true, false, false, false, false], &layers(&tree, false), true).unwrap();
        assert_eq!((found.exits(&tree), &found.beside[3..]), (Some(false), [None, Some(1), None, Some(2)].as_slice()));
    }

    #[test]
    fn a_copy_at_the_end_of_the_second_zone_stands_level_with_its_original() {
        // Two zones of three boxes behind a balancer. The second box of either writes to the database of the first zone, which is copied.
        let zones = Net { home: vec![0, 1, 1, 1, 2, 2, 2], around: vec![0; 3], arrows: vec![[0, 1], [0, 4], [1, 2], [4, 5], [2, 3], [5, 3], [3, 6]], combs: 0 };
        let known = lanes(&zones, &layers(&zones, false)).unwrap();
        assert_eq!(known.of, [0, 1, 2, 3, 1, 2, 4]);
        let found = copies(&zones, &known).unwrap();
        assert_eq!((&found.of, found.count, found.across.iter().position(|across| *across)), (&vec![0, 1, 2, 3, 1, 2, 3], 4, Some(6)));
        let plan = Plan::new(&zones, &found, &[], &[]);
        assert!(plan.free_across() && matches!(plan.ways[6], Way::Across { one: 3, other: 6 }), "{:?}", plan.ways);
        // A zone that begins with that box is a step of its own.
        let next = Net { home: vec![1, 1, 2], around: vec![0; 3], arrows: vec![[0, 1], [1, 2]], combs: 0 };
        assert!(copies(&next, &layers(&next, false)).is_none());
    }

    #[test]
    fn after_a_turn_the_longest_way_on_stands_first() {
        // The third box is a decision and begins the second row. Its first answer ends the flow, and the second one leads on.
        let flow = net(7, &[[0, 1], [1, 2], [2, 3], [2, 4], [4, 5], [5, 6]]);
        let layers = layers(&flow, false);
        let first = |decisions: &[bool]| { let plan = Plan::new(&flow, &layers, &[2], decisions); if plan.rank[3] < plan.rank[4] { 3 } else { 4 } };
        assert_eq!((first(&[]), first(&[false, false, true, false, false, false, false])), (3, 4));
    }

    #[test]
    fn the_way_back_from_a_decision_to_the_step_before_it_is_a_loop() {
        let flow = net(3, &[[0, 1], [1, 0], [1, 2]]);
        let layers = layers(&flow, false);
        let round = |decisions: &[bool]| matches!(Plan::new(&flow, &layers, &[], decisions).ways[1], Way::Round { low: 0, high: 1, .. });
        assert!(round(&[false, true, false]) && !round(&[]), "from any other box it runs beside the arrow");
    }

    #[test]
    fn a_long_chain_goes_on_in_rows_that_are_about_equally_long() {
        let chain = net(8, &[[0, 1], [1, 2], [2, 3], [3, 4], [4, 5], [5, 6], [6, 7]]);
        let layers = layers(&chain, false);
        let turns = turns(&chain, &layers);
        assert_eq!(turns, [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!([1, 2, 3].map(|rows| cuts(&turns, 8, rows)), [Some(vec![]), Some(vec![4]), Some(vec![3, 6])]);
        assert_eq!(cuts(&[1], 8, 3), None);
        let plan = Plan::new(&chain, &layers, &[4], &[]);
        assert_eq!(plan.items.iter().map(|item| item.first).collect::<Vec<_>>(), [0, 1, 2, 3, 0, 1, 2, 3]);
        assert!(matches!(plan.ways[3], Way::Turn { from: 3, to: 4 }));
        // An arrow back over the place keeps the chain together there.
        let loopy = net(4, &[[0, 1], [1, 2], [2, 3], [2, 1]]);
        assert_eq!(super::turns(&loopy, &super::layers(&loopy, false)), [1, 3]);
    }

    #[test]
    fn a_row_ends_between_two_groups_and_not_within_one() {
        // A box, two groups of two boxes each, and a box.
        let mut phases = Net { home: vec![0, 1, 1, 2, 2, 0], around: vec![0; 3], arrows: (0..5).map(|at| [at, at + 1]).collect(), combs: 0 };
        assert_eq!(turns(&phases, &layers(&phases, false)), [1, 3, 5]);
        // A third group holds the two.
        phases.around = vec![0, 3, 3, 0];
        assert_eq!(turns(&phases, &layers(&phases, false)), [1, 5]);
    }
}
