//! The heights of a pattern once its content is known.
//!
//! The first placement divides the body by the weights of the pattern. That settles the widths, but as a height it gives a card with two lines
//! half the page. Here the same tree is walked again with what the content of each slot needs: text, cards and tables get their own height,
//! charts, parts and pictures take what that leaves, and whatever follows a row that got shorter moves up.
use super::{children, find, framed, Context, GapScale, Kind, Node, ResolveOptions, Size};
use crate::Result;
use std::collections::BTreeMap;

/// What the content of a slot asks of its height, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Need {
    /// With less it does not fit.
    pub least: f64,
    /// What it takes beside or above something that can use the room better.
    pub natural: f64,
    /// What it takes when nobody else wants the room.
    pub ample: f64,
    /// Up to this height it may follow a taller neighbor without looking lost. Infinite for what fills any height.
    pub most: f64,
    /// Drawn as a box, which is seen at its full height. Open text and pictures stand in a taller frame without anybody noticing.
    pub boxed: bool,
}

impl Need {
    /// Open text: as tall as its lines.
    pub(crate) fn fixed(height: f64) -> Self { Self { least: height, natural: height, ample: height, most: height, boxed: false } }

    /// Something that fills whatever height it gets, from `least` on.
    pub(crate) fn filling(least: f64) -> Self { Self { least, natural: least, ample: least, most: f64::INFINITY, boxed: false } }

    pub(crate) fn grows(&self) -> bool { self.most.is_infinite() }
}

/// Neighbors that keep one height: the one that needs most decides, and none of them gets more than it can bear, unless that one needs it.
pub(crate) fn level(needs: &[Need]) -> Option<Need> {
    let greatest = |value: fn(&Need) -> f64| needs.iter().map(value).reduce(f64::max);
    let (least, natural) = (greatest(|need| need.least)?, greatest(|need| need.natural)?);
    let most = if needs.iter().any(Need::grows) { f64::INFINITY } else {
        needs.iter().filter(|need| need.most > need.natural + 0.5).map(|need| need.most).reduce(f64::min).unwrap_or(natural).max(natural)
    };
    Some(Need { least, natural, ample: greatest(|need| need.ample)?.clamp(natural, most), most, boxed: needs.iter().all(|need| need.boxed) })
}

/// Heights for things that stand on each other in `room`, and whether each has at least what it needs. What fills any height takes all that the
/// others leave, by its weight and never less than it takes by itself. Without such a one they grow together, up to what each of them bears, and
/// the rest of the room stays free below them.
fn share(needs: &[Need], weights: &[f64], room: f64) -> (Vec<f64>, bool) {
    let sum = |value: fn(&Need) -> f64| needs.iter().map(value).sum::<f64>();
    let (least, natural) = (sum(|need| need.least), sum(|need| need.natural));
    if least > room + 0.5 { return (needs.iter().map(|need| need.least * (room / least).max(0.0)).collect(), false); }
    if natural > room {
        // Rows of one kind stay equally tall as long as the longest of them bears it.
        let even = room / needs.len() as f64;
        if needs.iter().all(|need| need.natural == needs[0].natural && need.least <= even) { return (vec![even; needs.len()], true); }
        let part = (natural - room) / (natural - least).max(1e-9);
        return (needs.iter().map(|need| need.natural - part * (need.natural - need.least)).collect(), true);
    }
    let mut open: Vec<bool> = needs.iter().map(Need::grows).collect();
    if open.contains(&true) {
        // One that its weight gives too little takes its natural height, which leaves less for the others, so that the next one may be short then.
        loop {
            let rest = room - needs.iter().zip(&open).filter(|(_, open)| !**open).map(|(need, _)| need.natural).sum::<f64>();
            let weight: f64 = weights.iter().zip(&open).filter(|(_, open)| **open).map(|(weight, _)| weight).sum();
            let heights: Vec<f64> = needs.iter().zip(weights).zip(&open).map(|((need, own), open)| if *open { rest * own / weight } else { need.natural }).collect();
            let short: Vec<usize> = (0..needs.len()).filter(|index| open[*index] && heights[*index] < needs[*index].natural - 1e-6).collect();
            if short.is_empty() { return (heights, true); }
            for index in short { open[index] = false; }
        }
    }
    let part = ((room - natural) / (sum(|need| need.most) - natural).max(1e-9)).min(1.0);
    (needs.iter().map(|need| need.natural + part * (need.most - need.natural)).collect(), true)
}

/// Top and height of the slots of a pattern, by slot ID.
#[derive(Debug)]
pub(crate) struct Settled {
    pub rows: BTreeMap<String, [f64; 2]>,
    /// Whether every slot has the height that its content needs.
    pub fits: bool,
    /// The height that the content takes before anything is stretched.
    pub natural: f64,
}

/// What things that stand on each other ask for together.
fn stacked(needs: &[Option<Need>], gap: f64) -> Option<Need> {
    let needs: Vec<Need> = needs.iter().flatten().copied().collect();
    let gaps = gap * needs.len().checked_sub(1)? as f64;
    let sum = |value: fn(&Need) -> f64| needs.iter().map(value).sum::<f64>() + gaps;
    Some(Need { least: sum(|need| need.least), natural: sum(|need| need.natural), ample: sum(|need| need.ample), most: sum(|need| need.most), boxed: needs.iter().all(|need| need.boxed) })
}

/// What the tiers of a stack ask for, and the gap between them.
struct Tiers { needs: Vec<Option<Need>>, gap: f64 }

struct Walk<'a> { context: Context, need: &'a dyn Fn(&str) -> Option<Need>, rows: BTreeMap<String, [f64; 2]>, fits: bool }

impl Walk<'_> {
    /// What the children of a row or a stack ask for. `None` where nothing stands: empty space, an optional slot without content, and an arrow
    /// or a number in a row, which follows its neighbors.
    fn needs(&self, node: &Node, vertical: bool, items: &[(Size, &Node, String)]) -> Vec<Option<Need>> {
        let tiers = if vertical { Vec::new() } else { self.tiers(items) };
        let mut needs: Vec<Option<Need>> = items.iter().enumerate().map(|(index, (size, child, suffix))| match (child, size) {
            (Node::Slot(_, Kind::Marker), Size::Fixed(height)) if vertical => Some(Need::fixed(*height)),
            (Node::Slot(_, Kind::Marker), _) => None,
            _ => {
                let asked = self.asked(child, suffix)?;
                // Where that does not fit, the tiers need not be in line.
                let common = tiers.get(index).and_then(Option::as_ref).and_then(|tiers| stacked(&tiers.needs, tiers.gap));
                Some(common.map_or(asked, |common| Need { least: asked.least, ..common }))
            }
        }).collect();
        // Rows of the same kind below each other read as one set when they are equally tall.
        if matches!(node, Node::Repeat { vertical: true, .. }) {
            if let Some(common) = level(&needs.iter().flatten().copied().collect::<Vec<_>>()) {
                for need in needs.iter_mut().flatten() { *need = Need { least: need.least, ..common }; }
            }
        }
        needs
    }

    /// Stacks of one form beside each other have their tiers in line: the headings above some charts, or the pictures above their cards, are as tall as
    /// the one of them that needs most. `None` for every child of a row that is no such stack.
    fn tiers(&self, items: &[(Size, &Node, String)]) -> Vec<Option<Tiers>> {
        let mut stacks: Vec<Option<Tiers>> = items.iter().map(|(_, child, suffix)| {
            let (vertical, gap, tiers) = children(child, &self.context, suffix)?;
            vertical.then(|| Tiers { needs: self.needs(child, true, &tiers), gap })
        }).collect();
        let form = |tiers: &Tiers| tiers.needs.iter().map(Option::is_some).collect::<Vec<_>>();
        let forms: Vec<Vec<bool>> = stacks.iter().flatten().map(form).collect();
        if forms.len() < 2 || forms.iter().any(|other| *other != forms[0]) { return items.iter().map(|_| None).collect(); }
        let common: Vec<Option<Need>> = (0..forms[0].len()).map(|tier| level(&stacks.iter().flatten().filter_map(|tiers| tiers.needs[tier]).collect::<Vec<_>>())).collect();
        for tiers in stacks.iter_mut().flatten() { tiers.needs.clone_from(&common); }
        stacks
    }

    fn asked(&self, node: &Node, suffix: &str) -> Option<Need> {
        if let Node::Slot(id, _) | Node::Optional(id, _) = node { return (self.need)(&format!("{id}{suffix}")); }
        let (vertical, gap, items) = children(node, &self.context, suffix)?;
        let needs = self.needs(node, vertical, &items);
        if vertical { stacked(&needs, gap) } else { level(&needs.into_iter().flatten().collect::<Vec<_>>()) }
    }

    /// `tiers` is what the tiers of a stack ask for that has others beside it.
    fn set(&mut self, node: &Node, suffix: &str, top: f64, height: f64, tiers: Option<Tiers>) {
        if let Node::Slot(id, _) | Node::Optional(id, _) = node { self.rows.insert(format!("{id}{suffix}"), [top, height]); return; }
        let Some((vertical, gap, items)) = children(node, &self.context, suffix) else { return };
        let needs = tiers.map_or_else(|| self.needs(node, vertical, &items), |tiers| tiers.needs);
        let present: Vec<Need> = needs.iter().flatten().copied().collect();
        if vertical {
            let weights: Vec<f64> = items.iter().zip(&needs).filter(|(_, need)| need.is_some()).map(|((size, ..), _)| match size { Size::Weight(weight) => *weight, Size::Fixed(_) => 1.0 }).collect();
            let (heights, fits) = share(&present, &weights, height - gap * present.len().saturating_sub(1) as f64);
            self.fits &= fits;
            let mut position = top;
            for ((_, child, suffix), height) in items.iter().zip(&needs).filter(|(_, need)| need.is_some()).map(|(item, _)| item).zip(heights) {
                // Whole pixels, and gaps that stay exactly as wide as the design says.
                let (from, to) = (position.round(), (position + height).round());
                self.set(child, suffix, from, to - from, None);
                position += height + gap;
            }
            return;
        }
        // Boxes beside a chart or a picture follow its height as far as they can bear it, all of them alike, and else stand at its middle.
        let boxes = level(&present.iter().filter(|need| need.boxed).copied().collect::<Vec<_>>()).filter(|_| present.iter().any(Need::grows));
        for (((_, child, suffix), need), tiers) in items.iter().zip(&needs).zip(self.tiers(&items)) {
            let mut frame = [top, height];
            if let Some(boxes) = boxes.filter(|_| need.is_some_and(|need| need.boxed)) {
                let bearable = boxes.most.min(height).floor();
                frame = [top + ((height - bearable) / 2.0).round(), bearable];
            }
            if need.is_some_and(|need| need.least > frame[1] + 0.5) { self.fits = false; }
            let tiers = tiers.filter(|tiers| stacked(&tiers.needs, tiers.gap).is_some_and(|need| need.least <= frame[1] + 0.5));
            if need.is_some() || matches!(child, Node::Slot(_, Kind::Marker)) { self.set(child, suffix, frame[0], frame[1], tiers); }
        }
    }
}

/// As much of the body fills a page whose boxes got taller for that.
const FULL: f64 = 0.92;

/// The height of content on a page with `room` for it that nothing on it fills. A page that ends far above its foot looks unfinished, so the
/// content becomes up to `stretch` times as tall as is comfortable for it, as far as its boxes and rows bear that.
pub(crate) fn stretched(asked: &Need, room: f64, stretch: f64) -> f64 {
    let ample = asked.ample.min(room);
    ample.max((ample * stretch).min(room * FULL).min(asked.most).round())
}

/// The heights of a pattern in the body from `top` on, `height` pixels tall. `need` says what the content of a slot asks for, `None` for a slot
/// that stays empty. A slide without anything that fills the page ends where its content ends, or a little below that (see `stretched`).
pub(crate) fn settle(pattern_id: &str, [top, height]: [f64; 2], gaps: GapScale, options: &ResolveOptions, stretch: f64, need: &dyn Fn(&str) -> Option<Need>) -> Result<Settled> {
    let pattern = find(pattern_id)?;
    let count = options.count.or(pattern.count.map(|[_, _, default]| default)).unwrap_or(0);
    let root = framed(&pattern, options.message_band, options.lead);
    let mut walk = Walk { context: Context { gaps, count }, need, rows: BTreeMap::new(), fits: true };
    let Some(asked) = walk.asked(&root, "") else { return Ok(Settled { rows: BTreeMap::new(), fits: true, natural: 0.0 }) };
    let (top, room) = (top.round(), height.round());
    walk.set(&root, "", top, if asked.grows() { room } else { stretched(&asked, room, stretch) }, None);
    Ok(Settled { rows: walk.rows, fits: walk.fits, natural: asked.natural })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: [f64; 2] = [192.0, 448.0];

    fn card(text: f64) -> Need { Need { least: text + 51.0, natural: text + 51.0, ample: text * 1.5 + 51.0, most: (text + 51.0) * 2.0, boxed: true } }

    fn settled(pattern: &str, options: ResolveOptions, need: impl Fn(&str) -> Option<Need>) -> Settled { settle(pattern, BODY, GapScale::standard(true), &options, 1.0, &need).unwrap() }

    #[test]
    fn a_row_of_cards_is_as_tall_as_its_longest_card_and_the_band_follows_it() {
        let settled = settled("columns/3", ResolveOptions { message_band: true, ..Default::default() }, |id| Some(match id { "column-2" => card(120.0), "message" => Need::fixed(72.0), _ => card(60.0) }));
        assert!(settled.fits);
        let rows = ["column-1", "column-2", "column-3"].map(|id| settled.rows[id]);
        // 171 px are needed and 231 comfortable; the shorter cards bear 222.
        assert_eq!(rows, [[192.0, 222.0]; 3]);
        assert_eq!(settled.rows["message"], [192.0 + 222.0 + 24.0, 72.0]);
        assert_eq!(settled.natural, 171.0 + 24.0 + 72.0);
    }

    #[test]
    fn rows_of_one_kind_stay_equally_tall_as_long_as_the_longest_bears_it() {
        let row = |least: f64| Need { least, natural: 110.0, ample: 130.0, most: 200.0, boxed: true };
        assert_eq!(share(&[row(60.0), row(60.0), row(60.0), row(90.0)], &[1.0; 4], 376.0), (vec![94.0; 4], true));
        // Here the longest needs more than a quarter of the room, and the others give it that.
        let (rows, fits) = share(&[row(60.0), row(60.0), row(60.0), row(100.0)], &[1.0; 4], 376.0);
        assert!(fits && rows[..3] == [rows[0]; 3] && rows[3] > 100.0 && (rows.iter().sum::<f64>() - 376.0).abs() < 1e-6, "{rows:?}");
    }

    #[test]
    fn what_fills_the_page_gets_its_share_by_weight_and_never_less_than_it_needs() {
        let [large, small, text] = [Need::filling(200.0), Need::filling(100.0), Need::fixed(40.0)];
        assert_eq!(share(&[large, small], &[1.0, 1.0], 500.0), (vec![250.0, 250.0], true));
        // Half of the room is too little for the large one.
        assert_eq!(share(&[large, small], &[1.0, 1.0], 320.0), (vec![200.0, 120.0], true));
        assert_eq!(share(&[small, large], &[3.0, 1.0], 320.0), (vec![120.0, 200.0], true));
        // What the first one takes more makes the second one short as well.
        assert_eq!(share(&[Need::filling(300.0), Need::filling(110.0), small], &[1.0, 1.0, 2.0], 560.0), (vec![300.0, 110.0, 150.0], true));
        assert_eq!(share(&[large, text, small], &[1.0, 1.0, 1.0], 340.0), (vec![200.0, 40.0, 100.0], true));
    }

    #[test]
    fn a_chart_takes_what_the_cards_below_it_leave() {
        let options = ResolveOptions { count: Some(2), ..Default::default() };
        let settled = settled("stack/2-1", options, |id| Some(if id == "primary" { Need::filling(200.0) } else { card(80.0) }));
        assert!(settled.fits);
        assert_eq!(settled.rows["primary"], [192.0, 448.0 - 24.0 - 131.0]);
        assert_eq!(settled.rows["insight-1"], [640.0 - 131.0, 131.0]);
        assert_eq!(settled.rows["insight-1"], settled.rows["insight-2"]);
    }

    #[test]
    fn cards_beside_a_chart_reach_from_its_top_to_its_foot_or_stand_at_its_middle() {
        let beside = |text: f64| settled("compound/main-stack", ResolveOptions { count: Some(2), ..Default::default() }, |id| Some(if id == "primary" { Need::filling(200.0) } else { card(text) }));
        let tall = beside(80.0);
        assert_eq!(tall.rows["primary"], [192.0, 448.0]);
        assert_eq!((tall.rows["insight-1"], tall.rows["insight-2"]), ([192.0, 212.0], [428.0, 212.0]));
        // Twice what the text needs is the limit, and what is left over is the same above and below.
        let short = beside(30.0);
        assert_eq!((short.rows["insight-1"], short.rows["insight-2"]), ([242.0, 162.0], [428.0, 162.0]));
    }

    #[test]
    fn text_beside_a_chart_has_the_height_of_the_chart_and_an_index_stays_at_the_top() {
        let text = settled("split/2-1", ResolveOptions::default(), |id| Some(if id == "primary" { Need::filling(200.0) } else { Need::fixed(90.0) }));
        assert_eq!(text.rows["support"], [192.0, 448.0]);
        let index = settled("compound/master-detail", ResolveOptions { count: Some(3), ..Default::default() }, |id| Some(if id == "detail" { card(200.0) } else { Need::fixed(32.0) }));
        assert_eq!(["entry-1", "entry-2", "entry-3"].map(|id| index.rows[id]), [[192.0, 32.0], [240.0, 32.0], [288.0, 32.0]]);
    }

    #[test]
    fn rows_of_a_grid_are_alike_where_that_fits_and_keep_their_own_height_where_it_does_not() {
        let grid = |long: f64| settled("grid/2x2", ResolveOptions::default(), move |id| Some(if id == "cell-1-1" { card(long) } else { card(60.0) }));
        let even = grid(100.0);
        assert!(even.fits && even.rows["cell-1-1"][1] == even.rows["cell-2-2"][1]);
        let uneven = grid(230.0);
        assert!(uneven.fits, "{uneven:?}");
        assert!(uneven.rows["cell-1-1"][1] >= 281.0 && uneven.rows["cell-2-1"][1] >= 111.0, "{uneven:?}");
        assert_eq!(uneven.rows["cell-2-1"][0] + uneven.rows["cell-2-1"][1], 640.0);
        assert!(!grid(300.0).fits);
    }

    #[test]
    fn stacks_beside_each_other_have_their_tiers_in_line_as_long_as_that_fits() {
        let count = |count: usize| ResolveOptions { count: Some(count), ..Default::default() };
        let rows = |settled: &Settled, role: &str, count: usize| (1..=count).map(|index| settled.rows[&format!("{role}-{index}")]).collect::<Vec<_>>();
        // The heading of the second chart takes two lines.
        let headed = |least: f64| settled("compare/visuals", count(3), move |id| Some(match id { "heading-2" => Need::fixed(60.0), "visual-1" => Need::filling(least), id if id.starts_with("visual") => Need::filling(150.0), _ => Need::fixed(30.0) }));
        let even = headed(150.0);
        assert!(even.fits);
        assert_eq!(rows(&even, "heading", 3), [[192.0, 60.0]; 3]);
        assert_eq!(rows(&even, "visual", 3), [[268.0, 372.0]; 3]);
        // The first chart needs what the line would take from it.
        let uneven = headed(390.0);
        assert!(uneven.fits && uneven.rows["heading-1"] == [192.0, 30.0] && uneven.rows["visual-1"][1] >= 390.0 && uneven.rows["heading-2"][1] == 60.0, "{uneven:?}");
        // The instructions below three screens, and arrows between them that follow the row.
        let steps = settled("media/image-steps", count(3), |id| Some(match id { "step-3" => card(140.0), id if id.starts_with("image") => Need::filling(100.0), _ => card(60.0) }));
        assert!(steps.fits);
        assert_eq!(rows(&steps, "step", 3), [[640.0 - 191.0, 191.0]; 3]);
        assert_eq!(rows(&steps, "image", 3), [[192.0, 448.0 - 16.0 - 191.0]; 3]);
        // So do the notes on both sides of a picture, and what stands beside one stack only does not move.
        let notes = settled("compound/center-corners", ResolveOptions::default(), |id| Some(match id { "center" => Need::filling(200.0), "note-right-2" => card(150.0), _ => card(60.0) }));
        assert!(notes.fits && (1..=2).all(|index| notes.rows[&format!("note-left-{index}")] == notes.rows[&format!("note-right-{index}")]), "{notes:?}");
    }

    #[test]
    fn a_short_page_gives_its_boxes_part_of_the_room_at_its_foot() {
        let rows = |text: f64, stretch: f64| {
            let settled = settle("columns/3", BODY, GapScale::standard(true), &ResolveOptions { message_band: true, ..Default::default() }, stretch, &|id| Some(if id == "message" { Need::fixed(72.0) } else { card(text) })).unwrap();
            assert!(settled.fits);
            [settled.rows["column-1"][1], settled.rows["message"][0] + settled.rows["message"][1] - BODY[0]]
        };
        assert_eq!(rows(80.0, 1.0), [171.0, 267.0]);
        // The message keeps its height, so the cards take all of the fifth.
        assert_eq!(rows(80.0, 1.2), [224.0, 320.0]);
        // The page is full before the fifth is used up, and one that is full already stays as it is.
        assert_eq!(rows(160.0, 1.2)[1], (BODY[1] * FULL).round());
        assert_eq!(rows(210.0, 1.2), rows(210.0, 1.0));
    }

    #[test]
    fn a_slot_without_content_takes_neither_height_nor_gap() {
        let settled = settled("focus/image-caption", ResolveOptions::default(), |id| (id == "image").then(|| Need::filling(200.0)));
        assert_eq!(settled.rows.len(), 1);
        assert_eq!(settled.rows["image"], BODY);
    }
}
