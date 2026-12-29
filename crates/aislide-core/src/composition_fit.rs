//! Fits the content of a slide into the body of its pattern. The first placement gives the widths; this module measures what stands in the slots,
//! picks the text size and the distance of the lines for the whole slide, divides the heights again and draws the blocks.
//!
//! The same input always gives the same slide: the ways to set it are tried in a fixed order, from large text with much air for a slide with
//! little on it to the size of the design with the least air. Text is never set smaller than that.
use crate::{
    composition::{CompositionBlock, PatternChoice},
    composition_blocks::{check, disc, hairline, managed, role, visual, Asked, Blocks, Content, Page, Place, Shared, NAMES},
    composition_cards::{named, Marks},
    composition_pattern::{advice, overflow, Spare},
    composition_rhythm::{east_asian, rhythms, Rhythm},
    design::Theme,
    design_tokens::{DesignTokens, Setting},
    layout_patterns::{heights::{level, settle, stretched, Need}, PlacedSlot, ResolveOptions},
    model::{Element, VerticalAlign},
    parts::PartSpec,
    rich_text::plain_text,
    Error, Result,
};
use std::collections::BTreeMap;

/// A slide takes a larger text size as long as its content then fills no more than this part of the body.
const SPARSE: f64 = 0.6;
/// Characters that a line of running text keeps at least when the text gets larger, in full-width ones. Below that a text reads like a list of
/// words. A Latin word needs more room than one in kanji.
const LINE: [f64; 2] = [9.5, 11.0];
/// By how much the boxes and rows of a page may grow that ends far above its foot.
const STRETCH: f64 = 1.2;
/// Width of a comfortable line of prose, in characters of full width.
const PROSE: f64 = 36.0;

/// The highest and the lowest point of what an element shows, as shares of its height.
fn reach(element: &Element) -> [f64; 2] {
    let Element::Group { view_height, children, .. } = element else { return [0.0, 1.0] };
    children.iter().map(|child| { let ((_, _, top, _, height), [from, to]) = (child.bounds(), reach(child)); [(top + height * from) / view_height, (top + height * to) / view_height] })
        .fold([1.0, 0.0], |[top, foot], [from, to]| [f64::min(top, from), f64::max(foot, to)])
}

/// A part can end far above the foot of its slot, which only shows when it is drawn. Text at the middle of the slot beside it then moves to the
/// middle of what is there to see.
pub(crate) fn follow_part(elements: &mut [Element], part: &str, theme: &Theme) -> Result<()> {
    let Some((top, tall, [from, to])) = elements.iter().find(|element| element.bounds().0 == part).map(|element| { let (_, _, top, _, height) = element.bounds(); (top, height, reach(element)) }) else { return Ok(()) };
    let middle = tall * (from + to) / 2.0;
    // The tallest frame in the slot that has its middle there.
    let drawn = middle.min(tall - middle) * 2.0;
    if drawn > tall * 0.9 { return Ok(()); }
    for element in elements {
        let Element::Text { y, width, height, text, font_size, bold, format, .. } = element else { continue };
        if format.vertical != VerticalAlign::Middle || (*y - top).abs() > 1.0 || (*height - tall).abs() > 1.0 { continue; }
        let needed = f64::from(crate::layout::graph_rich_metrics(text, *width, 4096.0, *font_size, *bold, format, theme)?.measured_height) + 2.0;
        let room = drawn.max(needed).ceil().min(*height);
        *y = top + (middle - room / 2.0).clamp(0.0, tall - room).round();
        *height = room;
    }
    Ok(())
}

/// Equal heights that fill `room`, but for those that need more than that. `None` where all together need more than there is.
fn leveled(least: &[f64], room: f64) -> Option<Vec<f64>> {
    let mut heights: Vec<Option<f64>> = vec![None; least.len()];
    loop {
        let open = heights.iter().filter(|height| height.is_none()).count();
        let even = (room - heights.iter().flatten().sum::<f64>()) / open.max(1) as f64;
        if even < 0.0 { return None; }
        let taller: Vec<usize> = (0..least.len()).filter(|index| heights[*index].is_none() && least[*index] > even).collect();
        if taller.is_empty() { return Some(heights.into_iter().map(|height| height.unwrap_or(even)).collect()); }
        if taller.len() == open { return None; }
        for index in taller { heights[index] = Some(least[index]); }
    }
}

/// Who decides how tall the slots are.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Heights {
    /// The first placement: a page of its own whose empty parts belong to its design.
    Given,
    /// One row of cards from the top of their slots down to the bottom of the body, under a line that may stand in front of them.
    Row,
    /// The content.
    Settled,
}

/// The body of one slide before anything is drawn.
pub(crate) struct Body<'a> {
    pub tokens: &'a DesignTokens,
    pub theme: &'a Theme,
    pub id: &'a str,
    pub choice: &'a PatternChoice,
    pub options: &'a ResolveOptions,
    /// The frame that the pattern divides.
    pub frame: [f64; 4],
    pub blocks: &'a Blocks,
    /// The slots of the first placement.
    pub slots: &'a [PlacedSlot],
    pub heights: Heights,
    pub fallback: Option<&'static str>,
    /// Text size of a table that has to match the labels of a diagram beside it.
    pub paired: Option<f64>,
    /// Whether the source of a quotation has got a slot of its own.
    pub attributed: bool,
    /// What gives way to a table, after everything else had too little room.
    pub spare: Spare,
    /// By how many steps the names of lanes give way, after that did not help either.
    pub small_names: usize,
}

/// Elements and managed parts of a body.
pub(crate) type Drawn = (Vec<Element>, Vec<(String, PartSpec)>);

/// The words of a block, for the choice between the line distances of scripts.
fn words(block: &CompositionBlock) -> String {
    match block {
        CompositionBlock::Cards { items, .. } => items.iter().map(|item| format!("{}{}", item.label, item.detail)).collect(),
        CompositionBlock::Steps { items } => items.iter().map(|item| format!("{}{}", item.label, item.detail)).collect(),
        CompositionBlock::Text { paragraphs } | CompositionBlock::Emphasis { paragraphs, .. } => plain_text(paragraphs),
        CompositionBlock::Callout { text } | CompositionBlock::Statement { text } | CompositionBlock::Quote { text, .. } | CompositionBlock::Label { text } => text.clone(),
        CompositionBlock::Metric { label, detail, .. } => format!("{label}{detail}"),
        _ => String::new(),
    }
}

/// The slots that have content.
fn filled<'a>(slots: &'a [PlacedSlot], blocks: &'a Blocks) -> impl Iterator<Item = (&'a PlacedSlot, &'a CompositionBlock)> {
    slots.iter().filter_map(move |slot| blocks.get(&slot.id).map(|block| (slot, block)))
}

/// Whether two slots stand side by side in the first placement.
fn beside(one: &PlacedSlot, other: &PlacedSlot) -> bool { one.id != other.id && one.frame[1] < other.frame[1] + other.frame[3] - 1.0 && other.frame[1] < one.frame[1] + one.frame[3] - 1.0 }

/// Whether two slots stand above each other and take the same width.
fn aligned(one: &PlacedSlot, other: &PlacedSlot) -> bool { (one.frame[0] - other.frame[0]).abs() < 2.0 && (one.frame[2] - other.frame[2]).abs() < 2.0 }

impl Body<'_> {
    pub(crate) fn compose(&self) -> Result<Drawn> {
        let mut pictures = BTreeMap::new();
        for (slot, block) in filled(self.slots, self.blocks) {
            check(slot, block, self.blocks, self.attributed)?;
            if let CompositionBlock::Image { base64, mime_type, .. } = block {
                let info = crate::media::inspect_raster(base64, mime_type)?;
                pictures.insert(slot.id.clone(), [f64::from(info.width), f64::from(info.height)]);
            }
        }
        let titled = filled(self.slots, self.blocks).filter(|(_, block)| matches!(block, CompositionBlock::Image { caption, .. } if !caption.trim().is_empty())).find_map(|(slot, _)| self.caption_slot(self.slots, slot).map(|caption| (slot, caption)));
        if let Some((slot, caption)) = titled { return Err(Error::Invalid(format!("{} has two captions; use the caption of the image or the slot {}", slot.id, caption.id))); }
        let text: String = self.blocks.values().map(words).collect();
        let east_asian = east_asian(&text);
        let bare = !self.blocks.values().any(|block| matches!(block, CompositionBlock::Cards { items, .. } if items.iter().any(|item| !item.detail.trim().is_empty())));
        let briefing = self.tokens.source == "component:technical_briefing";
        let names = |slot: &PlacedSlot, block: &CompositionBlock| named(block, slot.frame[2], self.tokens);
        let tiles = self.heights != Heights::Given && !briefing && filled(self.slots, self.blocks).any(|(slot, block)| names(slot, block))
            && filled(self.slots, self.blocks).all(|(slot, block)| slot.kind == "band" || names(slot, block) || slot.kind == "tile" && matches!(block, CompositionBlock::Label { .. }));
        let marks = Marks::of(&self.choice.id, self.slots, self.blocks, self.tokens.setting != Setting::Foreign && !briefing);
        let page = |rhythm: Rhythm, smaller: usize| Page { paired: self.paired, smaller, spare: self.spare, small_names: self.small_names, bare, tiles, ..Page::new(self.tokens, self.theme, self.id, rhythm, Content { slots: self.slots, blocks: self.blocks, pictures: &pictures, marks: &marks }) };
        // An index that comes back on the next slides keeps its size, and so do references, which nobody reads from their seat. Text beside a
        // diagram has the size that the diagram takes at most, and text beside a chart, a picture or a table explains it and is not its rival.
        let enlarge = self.heights != Heights::Given && self.paired.is_none() && self.small_names == 0 && !briefing && !self.blocks.values().any(managed)
            && !matches!(self.choice.id.as_str(), "compound/master-detail" | "structure/appendix-refs");
        let mut ways = rhythms(self.tokens, enlarge, east_asian);
        if self.blocks.values().any(visual) { ways.retain(|rhythm| !rhythm.enlarged || rhythm.size <= self.tokens.type_scale.steps[0]); }
        if self.heights == Heights::Given { ways = vec![Rhythm { plain: true, ..ways[0] }]; }
        let usual = ways.iter().copied().find(|rhythm| !rhythm.enlarged).ok_or_else(|| Error::Invalid("the design has no text size".into()))?;
        let base = if ways[0].enlarged { self.asked(&page(usual, 0), &self.widened(usual.size)).ok() } else { None };
        // A table may take a smaller size, as the text of the slide may not. It does so after the slide has given all the air it can.
        let tables = if self.blocks.values().any(|block| matches!(block, CompositionBlock::Table { .. })) { page(usual, 0).table_sizes().len() } else { 1 };
        // Low cards get their icons beside the words. That is tried after everything else, but before the slide is given up.
        let lowered = marks.lowered(self.blocks).filter(|_| self.heights == Heights::Settled && !briefing);
        // The last way is drawn even without the air that it asks for, but names of lanes that can still give way do that first.
        let (mut last, close) = (None, self.small_names == 0 || self.small_names == NAMES);
        for (smaller, rhythm) in (if self.spare.dense { tables - 1 } else { 0 }..tables).flat_map(|smaller| ways.iter().filter(move |rhythm| smaller == 0 || !rhythm.enlarged).map(move |rhythm| (smaller, *rhythm))) {
            if rhythm.enlarged && base.is_none() { continue; }
            let final_try = close && smaller + 1 == tables && rhythm == ways[ways.len() - 1] && lowered.is_none();
            match self.attempt(&page(rhythm, smaller), base.as_ref(), LINE[usize::from(!east_asian)], final_try) {
                Ok(Some(drawn)) => return Ok(drawn),
                Ok(None) => {}
                Err(error) => last = Some(error),
            }
        }
        if let Some(marks) = &lowered {
            for rhythm in ways.iter().filter(|rhythm| !rhythm.enlarged) {
                let page = Page { paired: self.paired, smaller: tables - 1, spare: self.spare, small_names: self.small_names, bare, tiles, ..Page::new(self.tokens, self.theme, self.id, *rhythm, Content { slots: self.slots, blocks: self.blocks, pictures: &pictures, marks }) };
                match self.attempt(&page, None, 0.0, close && *rhythm == ways[ways.len() - 1]) {
                    Ok(Some(drawn)) => return Ok(drawn),
                    Ok(None) => {}
                    Err(error) => last = Some(error),
                }
            }
        }
        Err(last.unwrap_or_else(|| Error::Invalid(format!("{} does not fit the design body; {}", self.choice.id, advice(self.fallback)))))
    }

    /// The slots with the width that they have at a text size: a column of prose gets wider with its letters.
    fn widened(&self, size: f64) -> Vec<PlacedSlot> {
        let mut slots = self.slots.to_vec();
        if self.choice.id == "text/reading" {
            if let Some(slot) = slots.iter_mut().find(|slot| slot.id == "body") {
                let width = (PROSE.max(slot.frame[2] / self.tokens.type_scale.body) * size).clamp(slot.frame[2], self.frame[2]).round();
                if self.choice.mirror { slot.frame[0] += slot.frame[2] - width; }
                slot.frame[2] = width;
            }
        }
        slots
    }

    /// Whether a card has a label and an explanation, which a reader has to tell apart.
    fn labelled(&self) -> bool { self.blocks.values().any(|block| matches!(block, CompositionBlock::Cards { items, .. } if items.iter().any(|item| !item.label.trim().is_empty() && !item.detail.trim().is_empty()))) }

    /// The slot with the caption of a picture, right below it.
    fn caption_slot<'b>(&'b self, slots: &'b [PlacedSlot], picture: &PlacedSlot) -> Option<&'b PlacedSlot> {
        filled(slots, self.blocks).find(|(slot, block)| matches!(block, CompositionBlock::Label { .. }) && slot.id.contains("caption") && slot.frame[1] > picture.frame[1] && aligned(picture, slot)).map(|(slot, _)| slot)
    }

    fn places(&self, page: &Page<'_>, slots: &[PlacedSlot]) -> BTreeMap<String, Place> {
        let filled: Vec<_> = filled(slots, self.blocks).collect();
        let mut places: BTreeMap<String, Place> = filled.iter().map(|(slot, _)| {
            let visual = filled.iter().any(|(other, block)| visual(block) && beside(slot, other));
            let footed = filled.iter().any(|(other, _)| other.kind != "band" && other.frame[1] > slot.frame[1] && aligned(slot, other));
            (slot.id.clone(), Place { visual, footed, boxed: false })
        }).collect();
        let boxes: Vec<&PlacedSlot> = filled.iter().filter(|(slot, block)| page.boxes(slot, block, places[&slot.id])).map(|(slot, _)| *slot).collect();
        for (slot, _) in &filled { if let Some(place) = places.get_mut(&slot.id) { place.boxed = boxes.iter().any(|other| beside(slot, other)); } }
        places
    }

    fn asked(&self, page: &Page<'_>, slots: &[PlacedSlot]) -> Result<BTreeMap<String, Asked>> {
        let places = self.places(page, slots);
        filled(slots, self.blocks).map(|(slot, block)| Ok((slot.id.clone(), page.asked(slot, block, places[&slot.id])?))).collect()
    }

    /// One way to set the slide. `None` when the text would be too large for it, or when it needs more room and another way is left.
    fn attempt(&self, page: &Page<'_>, base: Option<&BTreeMap<String, Asked>>, line: f64, last: bool) -> Result<Option<Drawn>> {
        let mut slots = self.widened(page.rhythm.size);
        let places = self.places(page, &slots);
        let asked = self.asked(page, &slots)?;
        if let Some(base) = base.filter(|_| page.rhythm.enlarged) {
            // Larger letters are no gain when they divide words that the usual ones keep whole, or when a label no longer stands out.
            if asked.iter().any(|(id, asked)| asked.labels > base[id].labels || asked.poor > base[id].poor || asked.measure < line) || self.labelled() && page.label_size() < page.size() + 3.0 * page.vertical() { return Ok(None); }
        }
        let need = |id: &str| asked.get(id).map(|asked| asked.need);
        let mut fits = true;
        match self.heights {
            Heights::Given => {}
            Heights::Row => {
                let bottom = self.frame[1] + self.frame[3];
                let mut top = slots.iter().filter(|slot| slot.id != "lead-message").map(|slot| slot.frame[1]).reduce(f64::min).unwrap_or(bottom);
                if let (Some(lead), Some(need)) = (slots.iter_mut().find(|slot| slot.id == "lead-message"), need("lead-message")) {
                    lead.frame[3] = need.natural;
                    top = top.max((lead.frame[1] + need.natural + page.tokens.gaps.tight / 2.0).round());
                }
                let cards: Vec<Need> = slots.iter().filter(|slot| slot.id != "lead-message").filter_map(|slot| need(&slot.id)).collect();
                let Some(common) = level(&cards) else { return Err(Error::Invalid(format!("{} has no content", self.choice.id))) };
                let room = bottom - top;
                if page.rhythm.enlarged && (common.grows() || common.natural > room * SPARSE) { return Ok(None); }
                fits = common.least <= room + 0.5;
                let height = if common.grows() { room } else { stretched(&common, room, self.stretch(page)) };
                for slot in slots.iter_mut().filter(|slot| slot.id != "lead-message") { slot.frame[1] = top; slot.frame[3] = height; }
            }
            Heights::Settled => {
                let settled = settle(&self.choice.id, [self.frame[1], self.frame[3]], page.tokens.gaps, self.options, self.stretch(page), &need)?;
                if page.rhythm.enlarged && !self.sparse(page, &slots, &asked, &places, settled.natural) { return Ok(None); }
                fits = settled.fits;
                slots.retain_mut(|slot| settled.rows.get(&slot.id).map(|[top, height]| { slot.frame[1] = *top; slot.frame[3] = *height; }).is_some());
                // The message of a briefing stands at one place on every slide, however little there is above it.
                if page.tiles {
                    // One row of tiles under the title leaves most of the page empty. It moves a little towards the middle, a full page stays.
                    let foot = slots.iter().map(|slot| slot.frame[1] + slot.frame[3]).fold(self.frame[1], f64::max);
                    let down = ((self.frame[1] + self.frame[3] - foot - self.frame[3] * 0.25) * 0.4).max(0.0).round();
                    for slot in slots.iter_mut().filter(|slot| slot.id != "lead-message") { slot.frame[1] += down; }
                    self.center_last(&mut slots);
                }
                if page.briefing() { for band in slots.iter_mut().filter(|slot| slot.kind == "band" && slot.id != "lead-message") { band.frame[1] = self.frame[1] + self.frame[3] - band.frame[3]; } }
            }
        }
        if !fits {
            let small: Vec<String> = filled(&slots, self.blocks).filter(|(slot, block)| visual(block) && !matches!(block, CompositionBlock::Table { .. }) && asked[&slot.id].need.least > slot.frame[3] + 0.5)
                .map(|(slot, _)| format!("{} is {}x{}px but a {} slot needs {}x{}px", slot.id, slot.frame[2], slot.frame[3], slot.kind, slot.min[0], slot.min[1])).collect();
            if !small.is_empty() { return Err(Error::Invalid(format!("{} does not fit the design body ({}); {}", self.choice.id, small.join("; "), advice(self.fallback)))); }
            // The last way is drawn all the same, so that the error can name the text that is too long.
            if !last { return Ok(None); }
        }
        self.draw(page, slots, &places, &asked).map(Some)
    }

    /// Tiles in a last row that is not full stand at the middle of the page, as five of them do in rows of three.
    fn center_last(&self, slots: &mut [PlacedSlot]) {
        let mut rows: Vec<(f64, Vec<usize>)> = Vec::new();
        for (index, slot) in slots.iter().enumerate().filter(|(_, slot)| !matches!(slot.kind, "band" | "marker")) {
            match rows.iter_mut().find(|(top, _)| (top - slot.frame[1]).abs() < 2.0) { Some((_, row)) => row.push(index), None => rows.push((slot.frame[1], vec![index])) }
        }
        rows.sort_by(|(one, _), (other, _)| one.total_cmp(other));
        let Some(((_, last), above)) = rows.split_last() else { return };
        let width = slots[last[0]].frame[2];
        if above.is_empty() || above.iter().any(|(_, row)| row.len() <= last.len()) || slots.iter().any(|slot| slot.kind == "marker") || last.iter().any(|index| (slots[*index].frame[2] - width).abs() > 2.0) { return; }
        let edges = last.iter().map(|index| (slots[*index].frame[0], slots[*index].frame[0] + slots[*index].frame[2])).fold((f64::INFINITY, 0.0_f64), |(left, right), (from, to)| (left.min(from), right.max(to)));
        let aside = (self.frame[0] + (self.frame[2] - (edges.1 - edges.0)) / 2.0 - edges.0).round();
        for index in last { slots[*index].frame[0] += aside; }
    }

    /// The tiles of a page have their height for how they look, a briefing has the same places on every slide, and a photo that gets taller loses
    /// its sides.
    fn stretch(&self, page: &Page<'_>) -> f64 {
        let pictured = self.blocks.values().any(|block| matches!(block, CompositionBlock::Image { .. }));
        if page.tiles || page.briefing() || pictured { 1.0 } else { STRETCH }
    }

    /// Whether a slide has so little on it that its text may be larger.
    fn sparse(&self, page: &Page<'_>, slots: &[PlacedSlot], asked: &BTreeMap<String, Asked>, places: &BTreeMap<String, Place>, natural: f64) -> bool {
        // The tiles are the page, so their words may be as large as they have room for.
        if page.tiles { return natural <= self.frame[3] * 0.9; }
        let bands: f64 = filled(slots, self.blocks).filter(|(slot, _)| slot.kind == "band").map(|(slot, _)| asked[&slot.id].need.natural + page.tokens.gaps.peer).sum();
        if !self.blocks.values().any(visual) { return natural - bands <= SPARSE * (self.frame[3] - bands); }
        // What stands beside or below a chart or a picture must not take room from it.
        filled(slots, self.blocks).filter(|(slot, block)| slot.kind != "band" && !managed(block) && !matches!(block, CompositionBlock::Chart { .. } | CompositionBlock::Image { .. })).all(|(slot, block)| {
            let need = asked[&slot.id].need;
            let part = if matches!(block, CompositionBlock::Table { .. }) || places[&slot.id].visual && !need.boxed { SPARSE } else { 1.0 };
            need.natural <= slot.frame[3] * part
        })
    }

    fn draw(&self, page: &Page<'_>, mut slots: Vec<PlacedSlot>, places: &BTreeMap<String, Place>, asked: &BTreeMap<String, Asked>) -> Result<Drawn> {
        let (mut elements, mut parts) = (self.rules(page, &slots), Vec::new());
        self.level_rows(&mut slots, asked);
        self.level_lanes(page, &mut slots, asked)?;
        elements.extend(self.dividers(page, &slots, places));
        let shared = self.shared(page, &slots, places, asked)?;
        for slot in &slots {
            if slot.kind == "marker" {
                let mut slot = slot.clone();
                if let Some(line) = self.chain(page, &slots, &slot, &shared) { slot.frame[1] = line - slot.frame[3] / 2.0; }
                elements.extend(page.marker(&slot, self.choice.mirror));
                if role(&slot.id) == "axis" { elements.extend(self.dates(page, &slots, &slot)); }
                continue;
            }
            let Some(block) = self.blocks.get(&slot.id) else { continue };
            let name = format!("{}-{}", self.id, slot.id);
            if let (CompositionBlock::Label { text }, "label") = (block, slot.kind) {
                if let Some(picture) = self.pictured(&slots, slot).and_then(|above| elements.iter().find(|element| element.bounds().0 == format!("{}-{}", self.id, above.id))) {
                    let (_, x, _, width, _) = picture.bounds();
                    elements.push(page.caption(name, slot.frame, [x, width], text)?);
                    continue;
                }
            }
            let frame = if self.choice.id == "media/image-overlay-band" && slot.kind == "band" { self.below_picture(page, slot, block, &slots, &elements)? } else { slot.frame };
            let (drawn, part) = page.draw(slot, block, frame, places[&slot.id], &shared)?;
            if let Some(Element::Table { height, font_size, .. }) = drawn.first() {
                if *height > slot.frame[3] + 0.5 { return Err(Error::Invalid(format!("table {name} does not fit at {font_size}px; shorten cells, reduce rows or split the table"))); }
            }
            elements.extend(drawn);
            parts.extend(part.map(|part| (name, part)));
        }
        let crowded = crate::layout::overflows(&elements, self.theme)?;
        if !crowded.is_empty() { return Err(overflow(&crowded, self.fallback)); }
        Ok((elements, parts))
    }

    /// The height of an arrow between two steps: that of their numbers, or the middle of the pictures that it connects.
    fn chain(&self, page: &Page<'_>, slots: &[PlacedSlot], arrow: &PlacedSlot, shared: &Shared) -> Option<f64> {
        if role(&arrow.id) != "connector" { return None; }
        let left = |slot: &&PlacedSlot| slot.kind != "marker" && beside(slot, arrow) && slot.frame[0] < arrow.frame[0];
        // A picture may stand on the card that explains it; the arrow then leads from picture to picture.
        let shown = |slot: &PlacedSlot| matches!(self.blocks.get(&slot.id), Some(CompositionBlock::Image { .. }));
        let before = slots.iter().filter(left).max_by(|one, other| one.frame[0].total_cmp(&other.frame[0]).then(shown(one).cmp(&shown(other))))?;
        match self.blocks.get(&before.id)? {
            // Pictures of one row stand in frames of one height, which the tallest of them fills.
            CompositionBlock::Image { caption, .. } => Some(before.frame[1] + (before.frame[3] - page.caption_room(caption, before.frame[2]).ok()?) / 2.0),
            block if self.choice.id == "sequence/steps-h" && !page.briefing() => Some(before.frame[1] + page.mark_line(before, block, shared.lift(&before.id)).ok()?),
            _ => None,
        }
    }

    /// The picture right above a caption.
    fn pictured<'b>(&self, slots: &'b [PlacedSlot], caption: &PlacedSlot) -> Option<&'b PlacedSlot> {
        slots.iter().filter(|slot| matches!(self.blocks.get(&slot.id), Some(CompositionBlock::Image { .. })) && slot.frame[1] < caption.frame[1] && aligned(slot, caption)).max_by(|one, other| one.frame[1].total_cmp(&other.frame[1]))
    }

    /// The frame of a message right below a picture: as wide as the picture, so that the two are seen as one, unless the message needs more.
    fn below_picture(&self, page: &Page<'_>, band: &PlacedSlot, block: &CompositionBlock, slots: &[PlacedSlot], elements: &[Element]) -> Result<[f64; 4]> {
        let picture = self.pictured(slots, band).and_then(|above| elements.iter().find(|element| element.bounds().0 == format!("{}-{}", self.id, above.id)));
        let Some((_, x, _, width, _)) = picture.map(Element::bounds) else { return Ok(band.frame) };
        let narrow = PlacedSlot { frame: [x, band.frame[1], width, band.frame[3]], ..band.clone() };
        if width < band.min[0] { return Ok(band.frame); }
        Ok(if page.asked(&narrow, block, Place::default())?.need.least <= band.frame[3] { narrow.frame } else { band.frame })
    }

    /// Dots on the axis of a timeline, one for each date, so that the cards above and below belong to a point in time.
    fn dates(&self, page: &Page<'_>, slots: &[PlacedSlot], axis: &PlacedSlot) -> Vec<Element> {
        if !page.marked() { return Vec::new(); }
        let (side, middle) = ((16.0 * page.vertical()).round(), axis.frame[1] + axis.frame[3] / 2.0);
        slots.iter().filter(|slot| role(&slot.id) == "above").enumerate().map(|(index, slot)| disc(format!("{}-date-{}", self.id, index + 1), [(slot.frame[0] + (slot.frame[2] - side) / 2.0).round(), (middle - side / 2.0).round(), side], page.tokens.colors.accent, page.tokens.colors.background)).collect()
    }

    /// Thin lines that hold rows together: between definitions, between the entries of an index, and from number to number of the steps.
    fn rules(&self, page: &Page<'_>, slots: &[PlacedSlot]) -> Vec<Element> {
        if !page.marked() { return Vec::new(); }
        let colors = page.tokens.colors;
        let line = |index: usize, frame: [f64; 4], color: &str, opacity: f64| hairline(format!("{}-line-{}", self.id, index + 1), frame, color, opacity);
        match self.choice.id.as_str() {
            "text/label-detail" => slots.iter().filter(|slot| role(&slot.id) == "detail").collect::<Vec<_>>().windows(2).enumerate().map(|(index, rows)| {
                let middle = (rows[0].frame[1] + rows[0].frame[3] + rows[1].frame[1]) / 2.0;
                line(index, [self.frame[0], middle.floor(), self.frame[2], 1.0], colors.muted, 0.4)
            }).collect(),
            "compound/master-detail" => slots.iter().filter(|slot| role(&slot.id) == "entry").collect::<Vec<_>>().windows(2).enumerate().map(|(index, rows)| {
                let middle = (rows[0].frame[1] + rows[0].frame[3] + rows[1].frame[1]) / 2.0;
                line(index, [rows[0].frame[0], middle.floor(), rows[0].frame[2], 1.0], colors.muted, 0.4)
            }).collect(),
            "sequence/steps-v" => slots.iter().filter(|slot| role(&slot.id) == "marker").collect::<Vec<_>>().windows(2).enumerate().map(|(index, rows)| {
                let [above, below] = [rows[0], rows[1]].map(|slot| page.disc(slot));
                let top = above[1] + above[3] + 6.0;
                line(index, [above[0] + (above[2] / 2.0).floor() - 1.0, top, 2.0, below[1] - 6.0 - top], colors.accent, 0.5)
            }).filter(|line| line.bounds().4 >= 4.0).collect(),
            _ => Vec::new(),
        }
    }

    /// Thin lines between cards and numbers that have no area of their own: from column to column, or between the rows where there are several.
    fn dividers(&self, page: &Page<'_>, slots: &[PlacedSlot], places: &BTreeMap<String, Place>) -> Vec<Element> {
        if !page.open() { return Vec::new(); }
        // Each frame with the free space at its right, which is a part of the space between the words of two columns.
        let cells: Vec<([f64; 4], f64)> = filled(slots, self.blocks).flat_map(|(slot, block)| {
            let [left, right, ..] = page.inset(slot, false);
            page.frames(slot, block, places[&slot.id]).into_iter().map(move |cell| (cell, right - left))
        }).collect();
        let near = |gap: f64| (-1.0..=page.tokens.gaps.contrast + 1.0).contains(&gap);
        let same = |one: f64, other: f64| (one - other).abs() < 2.0;
        // Where an arrow or the axis of a timeline connects two of them, nothing divides them.
        let connected = |[left, top, width, height]: [f64; 4]| slots.iter().any(|slot| slot.kind == "marker" && slot.frame[0] < left + width && slot.frame[0] + slot.frame[2] > left && slot.frame[1] < top + height && slot.frame[1] + slot.frame[3] > top);
        let (mut across, mut down, mut stacked) = (Vec::<[f64; 3]>::new(), Vec::new(), vec![false; cells.len()]);
        for (index, (above, _)) in cells.iter().enumerate() {
            for (other, (below, _)) in cells.iter().enumerate() {
                let foot = above[1] + above[3];
                if other == index || !same(above[0], below[0]) || !same(above[2], below[2]) || !near(below[1] - foot) { continue; }
                (stacked[index], stacked[other]) = (true, true);
                if !connected([above[0], foot - 1.0, above[2], below[1] - foot + 2.0]) { across.push([((foot + below[1]) / 2.0).floor(), above[0], above[0] + above[2]]); }
            }
        }
        for (index, (left, free)) in cells.iter().enumerate() {
            for (other, (right, _)) in cells.iter().enumerate() {
                let end = left[0] + left[2];
                if other == index || stacked[index] || stacked[other] || !same(left[1], right[1]) || !same(left[3], right[3]) || !near(right[0] - end) || connected([end - 1.0, left[1], right[0] - end + 2.0, left[3]]) { continue; }
                down.push([(right[0] - (right[0] - end + free) / 2.0).round(), left[1], 1.0, left[3]]);
            }
        }
        // The lines of one row are one line.
        across.sort_by(|one, other| one[0].total_cmp(&other[0]).then(one[1].total_cmp(&other[1])));
        let mut rows: Vec<[f64; 3]> = Vec::new();
        for line in across { match rows.last_mut().filter(|last| same(last[0], line[0]) && near(line[1] - last[2])) { Some(last) => last[2] = line[2], None => rows.push(line) } }
        rows.into_iter().map(|[top, from, to]| [from, top, to - from, 1.0]).chain(down).enumerate().map(|(index, frame)| hairline(format!("{}-divider-{}", self.id, index + 1), frame, page.tokens.colors.muted, 0.4)).collect()
    }

    /// A label and its explanation start on one line, and the taller of the two stands in the middle of the row.
    fn level_rows(&self, slots: &mut [PlacedSlot], asked: &BTreeMap<String, Asked>) {
        if self.choice.id != "text/label-detail" || self.heights != Heights::Settled { return; }
        let text = |id: &str| asked.get(id).map_or(0.0, |asked| asked.text);
        for slot in slots.iter_mut().filter(|slot| matches!(role(&slot.id), "label" | "detail")) {
            let number = &slot.id[role(&slot.id).len()..];
            let air = ((slot.frame[3] - text(&format!("label{number}")).max(text(&format!("detail{number}")))) / 2.0).max(0.0).floor();
            slot.frame[1] += air; slot.frame[3] -= air;
        }
    }

    /// The names of lanes stand beside the rows of the diagram that they name, also where its title takes the room above the first row. They get
    /// smaller where a row is too low for them. Where the smallest size does not help, the long ones take from the height of the others, so that
    /// they keep their words whole. A diagram without a row for each lane has none that they could follow.
    fn level_lanes(&self, page: &Page<'_>, slots: &mut [PlacedSlot], asked: &BTreeMap<String, Asked>) -> Result<()> {
        if self.choice.id != "sequence/swimlane" || self.heights != Heights::Settled || page.rhythm.plain { return Ok(()); }
        let lanes: Vec<usize> = (0..slots.len()).filter(|index| role(&slots[*index].id) == "lane").collect();
        let (Some(rows), Some(canvas)) = (page.lane_rows(), slots.iter().find(|slot| slot.id == "canvas").map(|slot| slot.frame)) else { return self.share_lanes(page, slots, &lanes, asked) };
        let (gap, [first, height]) = (page.tokens.gaps.tight, rows[0]);
        let row = height * canvas[3] - gap;
        let room = row * lanes.len() as f64;
        let mut heights = Some(vec![row; lanes.len()]);
        let faults = page.name_lanes(Some(row))?;
        if faults != (false, 0) {
            let (whole, poor) = page.whole_names()?;
            if let Some(taller) = leveled(&whole, room).filter(|_| (false, poor) < faults) {
                page.lanes.set(Some(page.tokens.type_scale.caption));
                heights = Some(taller);
            } else if faults.0 {
                let least: Vec<f64> = lanes.iter().map(|index| asked.get(&slots[*index].id).map_or(0.0, |asked| asked.need.least)).collect();
                heights = leveled(&least, room);
            }
        }
        let Some(heights) = heights else { return self.share_lanes(page, slots, &lanes, asked) };
        let mut top = canvas[1] + first * canvas[3] + gap / 2.0;
        for (index, height) in lanes.into_iter().zip(heights) { slots[index].frame[1] = top.round(); slots[index].frame[3] = height.round(); top += height + gap; }
        Ok(())
    }

    /// Names that are too tall for their lanes in the usual size take the largest one in which they stand below each other in the column that they
    /// have, the long ones with more of its height than the others.
    fn share_lanes(&self, page: &Page<'_>, slots: &mut [PlacedSlot], lanes: &[usize], asked: &BTreeMap<String, Asked>) -> Result<()> {
        let (Some(first), Some(last), true) = (lanes.first(), lanes.last(), page.small_names > 0) else { return Ok(()) };
        let (gap, caption, mut top) = (page.tokens.gaps.tight, page.tokens.type_scale.caption, slots[*first].frame[1]);
        let room = slots[*last].frame[1] + slots[*last].frame[3] - top - gap * (lanes.len() - 1) as f64;
        let mut size = page.lane_size()?;
        loop {
            page.lanes.set(Some(size));
            let least = lanes.iter().map(|index| match self.blocks.get(&slots[*index].id) {
                Some(CompositionBlock::Label { text }) => page.lane_height(&slots[*index], text, slots[*index].frame[2], size),
                _ => Ok(asked.get(&slots[*index].id).map_or(0.0, |asked| asked.need.least)),
            }).collect::<Result<Vec<_>>>()?;
            if let Some(heights) = leveled(&least, room) {
                for (index, height) in lanes.iter().zip(heights) { slots[*index].frame[1] = top.round(); slots[*index].frame[3] = height.ceil(); top += height + gap; }
                return Ok(());
            }
            if size <= caption { return Ok(()); }
            size = (size - 2.0 * page.vertical()).max(caption);
        }
    }

    /// Metrics of one row have one size, and so have those of equal tiles in several rows. The words of cards in one row start on one line.
    fn shared(&self, page: &Page<'_>, slots: &[PlacedSlot], places: &BTreeMap<String, Place>, asked: &BTreeMap<String, Asked>) -> Result<Shared> {
        let mut groups: Vec<Vec<(&PlacedSlot, &CompositionBlock)>> = Vec::new();
        for (slot, block) in filled(slots, self.blocks).filter(|(_, block)| matches!(block, CompositionBlock::Metric { .. })) {
            match groups.iter_mut().find(|group| (group[0].0.frame[2] - slot.frame[2]).abs() < 2.0 && (group[0].0.frame[3] - slot.frame[3]).abs() < 2.0) { Some(group) => group.push((slot, block)), None => groups.push(vec![(slot, block)]) }
        }
        let mut shared = Shared::default();
        for group in groups { shared.metrics.extend(page.figures(&group)?); }
        let cards: Vec<(&PlacedSlot, f64)> = filled(slots, self.blocks)
            .filter(|(slot, block)| matches!(block, CompositionBlock::Cards { .. } | CompositionBlock::Text { .. } | CompositionBlock::Callout { .. }) && page.boxes(slot, block, places[&slot.id]))
            .map(|(slot, block)| Ok((slot, page.lift(slot, block, asked[&slot.id].need.least)?))).collect::<Result<_>>()?;
        for slot in slots.iter().filter(|slot| self.blocks.contains_key(&slot.id)) {
            let row = cards.iter().filter(|(card, _)| card.id == slot.id || beside(card, slot)).map(|(_, lift)| *lift).reduce(f64::min);
            if let Some(lift) = row.filter(|lift| *lift > 0.0) { shared.lifts.insert(slot.id.clone(), lift); }
        }
        Ok(shared)
    }
}

#[cfg(test)]
mod tests {
    use super::leveled;

    #[test]
    fn long_names_take_from_the_height_of_the_others() {
        assert_eq!(leveled(&[40.0, 50.0, 60.0], 180.0), Some(vec![60.0; 3]));
        assert_eq!(leveled(&[30.0, 90.0, 30.0], 180.0), Some(vec![45.0, 90.0, 45.0]));
        assert_eq!(leveled(&[40.0, 90.0, 50.0], 180.0), Some(vec![40.0, 90.0, 50.0]));
        assert_eq!(leveled(&[70.0, 90.0, 50.0], 180.0), None);
        assert_eq!(leveled(&[], 180.0), Some(Vec::new()));
    }
}
