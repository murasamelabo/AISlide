//! Cards and metric tiles. A card is a label with its explanation, and a number or an icon may stand in front of them. Cards that share a width on
//! a slide follow one rule, so that numbers, icons and words line up from card to card. What a card looks like is up to the design
//! (`design_tokens::Surface`): a pale area, a thin frame, no area at all, or a head with its name.
use crate::{
    composition::{CardItem, CompositionBlock},
    composition_blocks::{even, line_length, role, text, Asked, Blocks, Page, Place, Tone, LARGE},
    composition_pattern::{lines, run, tagged},
    composition_rhythm::{broken, measure, pixels, text_format, times, Look, LABEL_PITCH},
    design_tokens::DesignTokens,
    graphs::GraphIcon,
    layout_patterns::{heights::{level, Need}, PlacedSlot},
    model::{Element, TextAlign, TextPadding, VerticalAlign},
    rich_text::{open_line, plain_text, RichParagraph, Spacing},
    visual::VisualStyle,
    Error, Result,
};
use std::collections::{BTreeMap, BTreeSet};

/// Side of the disc behind an icon, as a multiple of the text size.
const ICON: f64 = 2.2;
/// The part of its disc that an icon takes.
const DRAWING: f64 = 0.56;
/// How much of the accent color the disc takes into the surface below it.
const TINT: f64 = 0.14;
/// Diameter of the number of a step, as a multiple of the text size, and of one that stands on the head of a card.
const NUMBER: f64 = 1.6;
const HEAD_NUMBER: f64 = 1.4;
/// Characters of full width that a line of text keeps beside an icon. A narrower card has its icon above the text, unless the card is flat.
const BESIDE: f64 = 14.0;
/// The same for cards that are too low for an icon above the text.
const NARROW: f64 = 8.0;
/// Size of the one metric that a slide is about, on a page of 720 px, where its tile has room for it. No other metric is larger.
const HERO: f64 = 120.0;
/// Characters of full width that a card may have to be a tile whatever its width.
const KEYWORD: f64 = 14.0;
/// Characters of full width that a name may have at most to stand in the middle of its card. More of them are a sentence, which is read from a
/// left edge.
const NAME: f64 = 28.0;
/// The lines that such a name fills at most, the last one a little short.
const NAME_LINES: f64 = 1.85;
/// Height of a tile on a page of 720 px, and of one that stands in the only row of its page.
const TILE: f64 = 168.0;
const ONLY_ROW: f64 = 224.0;
/// A tile in the only row is no taller than this part of its width.
const TALLEST: f64 = 0.7;
/// Size of the words in the value of a metric, as a part of that of its number.
pub(crate) const WORDS: f64 = 0.55;
/// Side of the disc behind the icon of a tile and diameter of its number, as multiples of the text size.
const TILE_MARKS: [f64; 2] = [3.0, 2.0];
/// Least width of a tile. A few words need less room than a card with an explanation.
pub(crate) const TILE_WIDTH: f64 = 160.0;

/// Numbers and icons of the cards and tiles of a slide, by slot.
#[derive(Default)]
pub(crate) struct Marks {
    /// Slots that keep the place of an icon, because one of the cards that share their width has one.
    pub icons: BTreeSet<String>,
    pub numbers: BTreeMap<String, usize>,
    /// The cards are too low for an icon above their words, so that it stands beside them although their lines get shorter.
    pub low: bool,
}

fn metric(block: &CompositionBlock) -> bool { matches!(block, CompositionBlock::Metric { .. }) }

/// Length of a line of text in characters of full width.
fn wide(line: &str) -> f64 { line.trim().chars().map(|character| if character >= '\u{2e80}' { 1.0 } else { 0.5 }).sum() }

/// Whether a block is made of cards without an explanation whose names have at most this many characters of full width on a line.
fn brief(block: &CompositionBlock, most: f64) -> bool {
    matches!(block, CompositionBlock::Cards { items, .. } if items.iter().all(|item| item.detail.trim().is_empty() && item.label.split('\n').all(|line| wide(line) <= most)))
}

/// Whether a block is made of cards that hold a few words each and no explanation.
pub(crate) fn keywords(block: &CompositionBlock) -> bool { brief(block, KEYWORD) }

/// Whether a block is made of cards that hold a name each and nothing else, on one line or two where the cards share `width` px.
pub(crate) fn named(block: &CompositionBlock, width: f64, tokens: &DesignTokens) -> bool {
    let CompositionBlock::Cards { items, columns } = block else { return false };
    let card = grid(items.len(), *columns, width, tokens.gaps.peer).1;
    brief(block, ((card - tokens.card.padding) / tokens.type_scale.body * NAME_LINES).clamp(KEYWORD, NAME))
}

/// Columns and card width for several cards in one slot. Without a wish of the author no card gets narrower than a card slot may be.
fn grid(count: usize, columns: Option<usize>, width: f64, gap: f64) -> (usize, f64) {
    let columns = columns.unwrap_or_else(|| (((width + gap) / (240.0 + gap)).floor() as usize).clamp(1, count.clamp(1, 3)));
    (columns, ((width - gap * (columns - 1) as f64) / columns as f64).floor())
}

/// The parts of a value, each with whether it is words: "年約 45,900 時間" is read for its number, and the words around it say what is counted. What
/// stands directly at a digit belongs to the number, as in "1.2M" and "-12%". A value without a number is one part.
pub(crate) fn counted(value: &str) -> Vec<(String, bool)> {
    let digit = |character: char| character.is_ascii_digit() || ('０'..='９').contains(&character);
    let full = |character: char| character >= '\u{2e80}' && !digit(character) && !"％￥＋－．，／：〜～".contains(character);
    // Letters of full width, spaces, and everything else, each as a stretch of its own.
    let mut parts: Vec<(String, u8)> = Vec::new();
    for character in value.chars() {
        let kind = if character.is_whitespace() { 0 } else if full(character) { 1 } else { 2 };
        match parts.last_mut() { Some((text, last)) if *last == kind => text.push(character), _ => parts.push((character.to_string(), kind)) }
    }
    let word = |(text, kind): &(String, u8)| *kind == 1 || *kind == 2 && text.chars().any(char::is_alphabetic) && !text.chars().any(digit);
    let words: Vec<bool> = parts.iter().map(word).collect();
    if !value.chars().any(digit) || !words.contains(&true) { return vec![(value.into(), false)]; }
    let mut joined: Vec<(String, bool)> = Vec::new();
    for (index, (text, kind)) in parts.into_iter().enumerate() {
        // The space beside a word is as narrow as those between small letters.
        let small = words[index] || kind == 0 && (index.checked_sub(1).is_some_and(|before| words[before]) || words.get(index + 1) == Some(&true));
        match joined.last_mut() { Some((before, last)) if *last == small => before.push_str(&text), _ => joined.push((text, small)) }
    }
    joined
}

/// The words of a value whose number has this size. What stands around the number is smaller, but not smaller than `least`, the text of the slide.
pub(crate) fn value_words(value: &str, size: f64, least: f64) -> Vec<RichParagraph> {
    let small = even(size * WORDS).max(least);
    let mut paragraphs = lines(value);
    if small > size * 0.8 { return paragraphs; }
    for paragraph in &mut paragraphs {
        let parts = counted(&paragraph.runs[0].text);
        if parts.len() < 2 { continue; }
        paragraph.runs = parts.into_iter().map(|(text, words)| { let mut run = run(&text, None); run.style.font_size = words.then_some(small); run }).collect();
    }
    paragraphs
}

/// The sizes of values that stand beside each other, of which `found` has the largest one that each of them can have. They have one size, but a date
/// or some words would make the numbers beside them as small as text. As long as no more than half of the values are that long, they alone are
/// smaller than `large`.
fn value_sizes(values: &[&str], found: &[f64], large: f64) -> Vec<f64> {
    let least = |values: &mut dyn Iterator<Item = f64>| values.fold(f64::INFINITY, f64::min);
    let long = found.iter().filter(|size| **size < large).count();
    let numbers = values.iter().zip(found).any(|(value, size)| *size >= large && value.chars().any(char::is_numeric));
    let small = least(&mut found.iter().copied());
    if long * 2 > found.len() || !numbers { return vec![small; found.len()]; }
    let shared = least(&mut found.iter().copied().filter(|size| *size >= large));
    found.iter().map(|size| if *size >= large { shared } else { small }).collect()
}

/// Height of the frame of a value, which is one line high.
pub(crate) fn value_height(size: f64) -> f64 { (open_line(size) + 2.0).ceil() }

/// The number that a label brings along: `STEP 2`, `2. Test`, `②`.
fn numbered(label: &str) -> Option<usize> {
    let mut found: Option<usize> = None;
    for character in label.trim_start().chars().take(10) {
        let digit = match character {
            '0'..='9' => Some(character as usize - '0' as usize),
            '０'..='９' => Some(character as usize - '０' as usize),
            '①'..='⑳' => return Some(character as usize - '①' as usize + 1),
            _ => None,
        };
        match (digit, found) { (Some(digit), _) => found = Some(found.unwrap_or(0) * 10 + digit), (None, Some(_)) => break, (None, None) => {} }
    }
    found
}

impl Marks {
    /// The steps of a sequence in a row get numbers, unless their labels have them already.
    pub(crate) fn of(pattern: &str, slots: &[PlacedSlot], blocks: &Blocks, marked: bool) -> Self {
        let filled: Vec<(&PlacedSlot, &CompositionBlock)> = slots.iter().filter_map(|slot| blocks.get(&slot.id).map(|block| (slot, block))).filter(|(_, block)| matches!(block, CompositionBlock::Cards { .. } | CompositionBlock::Text { .. }) || metric(block)).collect();
        let pictured = |block: &CompositionBlock| match block { CompositionBlock::Cards { items, .. } => items.iter().any(|item| item.icon.is_some()), CompositionBlock::Metric { icon, .. } => icon.is_some(), _ => false };
        let icons = filled.iter().filter(|(slot, block)| !matches!(block, CompositionBlock::Text { .. }) && filled.iter().any(|(other, peer)| pictured(peer) && metric(peer) == metric(block) && (other.frame[2] - slot.frame[2]).abs() < 2.0)).map(|(slot, _)| slot.id.clone()).collect();
        let steps: Vec<(&str, usize, String)> = if marked && pattern == "sequence/steps-h" {
            filled.iter().filter(|(slot, _)| role(&slot.id) == "step").filter_map(|(slot, block)| {
                let head = match block { CompositionBlock::Cards { items, .. } => items.first().map(|item| item.label.clone()), CompositionBlock::Text { paragraphs } => Some(plain_text(paragraphs)), _ => None };
                Some((slot.id.as_str(), slot.id.rsplit('-').next()?.parse().ok()?, head?))
            }).collect()
        } else { Vec::new() };
        let numbers = if steps.iter().all(|(_, number, label)| numbered(label) == Some(*number)) { BTreeMap::new() } else { steps.into_iter().map(|(id, number, _)| (id.to_owned(), number)).collect() };
        Self { icons, numbers, low: false }
    }

    /// The same marks for low cards, where there are icons that can move beside the words.
    pub(crate) fn lowered(&self, blocks: &Blocks) -> Option<Self> {
        self.icons.iter().any(|id| !self.numbers.contains_key(id) && matches!(blocks.get(id), Some(CompositionBlock::Cards { .. }))).then(|| Self { icons: self.icons.clone(), numbers: self.numbers.clone(), low: true })
    }
}

/// The place of the marks in the text area of a card, and what they leave to the text.
#[derive(Clone, Copy)]
struct Head { side: f64, gap: f64, beside: bool }

/// Where the icon of a metric stands, with the side of its disc: at the right of the value, or in front of the label where the value needs the
/// whole width of its tile.
#[derive(Clone, Copy)]
enum Badge { Corner(f64), Label(f64) }

/// Sizes that the metrics of a row share: that of the value, that of the label, the height of the texts on their areas together, that of the line of
/// the values, and that of the heads with their labels, where the design has some.
#[derive(Clone, Copy)]
pub(crate) struct Figure { value: f64, label: f64, height: f64, line: f64, head: f64 }

/// The heads of the cards of one width.
#[derive(Clone, Copy)]
pub(crate) struct Crown {
    width: f64,
    height: f64,
    /// Whether one of these cards has more to say than its name.
    below: bool,
}

/// The words of a card by the place where they stand.
struct Sorted<'p> {
    /// Height of the head with the name, 0 for a card without one.
    head: f64,
    name: &'p [RichParagraph],
    words: &'p [RichParagraph],
    /// The card is a name and nothing else, and all of it has the color of a head.
    whole: bool,
}

/// The words of one metric.
#[derive(Clone, Copy)]
struct Words<'a> { value: &'a str, label: &'a str, detail: &'a str, icon: Option<&'a GraphIcon> }

/// How many paragraphs at the start of a card are its name.
fn names(item: &CardItem) -> usize { if item.label.is_empty() { 0 } else { item.label.split('\n').count() } }

fn figure(block: &CompositionBlock) -> Option<Words<'_>> {
    match block { CompositionBlock::Metric { value, label, detail, icon } => Some(Words { value, label, detail, icon: icon.as_ref() }), _ => None }
}

impl Page<'_> {
    // ---- Words ----

    /// The words of a card: a bold label, and below it the explanation in the quieter color.
    fn item(&self, item: &CardItem) -> Vec<RichParagraph> {
        let (size, plain) = (self.label_size(), self.rhythm.plain);
        let mut paragraphs: Vec<RichParagraph> = if item.label.is_empty() { Vec::new() } else {
            item.label.split('\n').map(|line| {
                let mut run = run(line, Some(true));
                if size != self.size() { run.style.font_size = Some(size); }
                if self.open() { run.style.color = Some(self.strong.into()); }
                RichParagraph { runs: vec![run], line_spacing: (!plain).then(|| times(LABEL_PITCH)), ..Default::default() }
            }).collect()
        };
        if item.detail.is_empty() { return paragraphs; }
        if let Some(last) = paragraphs.last_mut() { last.space_after = Some(if plain { Spacing::Points(800) } else { pixels((self.size() * 0.38).round()) }); }
        let mut detail = self.running(lines(&item.detail));
        if !item.label.trim().is_empty() && self.secondary != self.tokens.colors.ink && !self.briefing() && !plain {
            for run in detail.iter_mut().flat_map(|paragraph| &mut paragraph.runs) { run.style.color = Some(self.secondary.into()); }
        }
        paragraphs.extend(detail);
        paragraphs
    }

    /// The author's own paragraphs on a card. A bold first line heads them like the label of a card.
    pub(crate) fn headed(&self, mut paragraphs: Vec<RichParagraph>) -> Vec<RichParagraph> {
        let size = self.label_size();
        if paragraphs.len() > 1 && size != self.size() {
            if let Some(head) = paragraphs.first_mut().filter(|head| head.runs.iter().all(|run| run.style.bold == Some(true) && run.style.font_size.is_none())) {
                for run in &mut head.runs {
                    run.style.font_size = Some(size);
                    if self.open() { run.style.color.get_or_insert_with(|| self.strong.into()); }
                }
                head.line_spacing.get_or_insert(times(LABEL_PITCH));
                if head.space_after.is_none() { head.space_after = Some(pixels((self.size() * 0.38).round())); }
            }
        }
        self.running(paragraphs)
    }

    /// How many paragraphs of the author's own text stand on the head of its card: a bold line in front of the others.
    pub(crate) fn heading(&self, paragraphs: &[RichParagraph]) -> usize {
        let bold = |paragraph: &RichParagraph| paragraph.runs.iter().all(|run| run.style.bold == Some(true)) && paragraph.runs.iter().any(|run| !run.text.trim().is_empty());
        usize::from(self.heads() && paragraphs.len() > 1 && bold(&paragraphs[0]))
    }

    /// A name with the line breaks that it needs on `inner` px.
    fn broken(&self, name: &[RichParagraph], inner: f64, look: Look) -> Result<Vec<RichParagraph>> {
        if self.briefing() || self.rhythm.plain || inner < self.size() * 2.0 { return Ok(name.to_vec()); }
        let mut set = Vec::with_capacity(name.len());
        for line in name { match broken(line, inner, look, self.theme)? { Some(lines) => set.extend(lines), None => set.push(line.clone()) } }
        Ok(set)
    }

    /// The words of a card that is `width` px wide, and how many paragraphs at their start are its name with its line breaks.
    fn set(&self, slot: &PlacedSlot, item: &CardItem, width: f64) -> Result<(Vec<RichParagraph>, usize)> {
        let (words, count) = (self.item(item), names(item));
        if count == 0 || self.briefing() || self.rhythm.plain { return Ok((words, count)); }
        let sorted = self.sorted(&words, count, width)?;
        let (inner, look) = if sorted.head > 0.0 {
            let [left, right] = self.name_sides(slot);
            (width - left - right, self.name_look(slot))
        } else {
            let [left, right, ..] = self.inset(slot, false);
            let inner = width - left - right;
            (inner - self.room(self.head(slot, inner, false)?, sorted.words, inner, false)?[0], self.card_look())
        };
        let mut set = self.broken(&words[..count], inner, look)?;
        let names = set.len();
        set.extend_from_slice(&words[count..]);
        Ok((set, names))
    }

    /// The words of the cards that a block is made of as their author wrote them, each with the number of paragraphs that are its name, and the
    /// columns that the author asks for.
    fn worded(&self, block: &CompositionBlock) -> Result<(Vec<(Vec<RichParagraph>, usize)>, Option<usize>)> {
        let own = |paragraphs: Vec<RichParagraph>| { let paragraphs = self.headed(paragraphs); let names = self.heading(&paragraphs); vec![(paragraphs, names)] };
        Ok(match block {
            CompositionBlock::Cards { items, columns } => (items.iter().map(|item| (self.item(item), names(item))).collect(), *columns),
            CompositionBlock::Text { paragraphs } => (own(tagged(paragraphs)?), None),
            CompositionBlock::Callout { text } => (own(lines(text)), None),
            _ => (Vec::new(), None),
        })
    }

    /// The same words by the place where they stand on a card of this width.
    fn sorted<'p>(&self, paragraphs: &'p [RichParagraph], names: usize, width: f64) -> Result<Sorted<'p>> {
        let one = Sorted { head: 0.0, name: &[], words: paragraphs, whole: false };
        if !self.heads() || names == 0 { return Ok(one); }
        let crown = self.crown(width)?;
        if !crown.below { return Ok(Sorted { whole: true, ..one }); }
        let (name, words) = paragraphs.split_at(names);
        Ok(Sorted { head: crown.height, name, words, whole: false })
    }

    // ---- Heads ----

    /// The heads of the cards that are `width` px wide. They are alike, so that the words below them start on one line.
    fn crown(&self, width: f64) -> Result<Crown> {
        if let Some(crown) = self.crowns.borrow().iter().find(|crown| (crown.width - width).abs() < 2.0) { return Ok(*crown); }
        let (mut tallest, mut below) = (0.0_f64, false);
        for slot in self.content.slots {
            let Some(block) = self.content.blocks.get(&slot.id).filter(|block| matches!(block, CompositionBlock::Cards { .. }) || matches!(slot.kind, "card" | "panel")) else { continue };
            let (cards, columns) = self.worded(block)?;
            if cards.is_empty() || (self.grid(cards.len(), columns, slot.frame[2]).1 - width).abs() >= 2.0 { continue; }
            let [left, right] = self.name_sides(slot);
            for (paragraphs, names) in &cards {
                below |= paragraphs.len() > *names;
                if *names == 0 { continue; }
                let (inner, look) = ((width - left - right).max(1.0), self.name_look(slot));
                // An author's own paragraphs keep the lines that they have.
                let name = if matches!(block, CompositionBlock::Cards { .. }) { self.broken(&paragraphs[..*names], inner, look)? } else { paragraphs[..*names].to_vec() };
                tallest = tallest.max(measure(&name, inner, look, self.theme)?.lines as f64 * self.size() * LABEL_PITCH);
            }
        }
        let crown = Crown { width, height: self.crowned(tallest), below };
        self.crowns.borrow_mut().push(crown);
        Ok(crown)
    }

    /// Height of a head with `text` px of text on it.
    fn crowned(&self, text: f64) -> f64 {
        let step = if self.rhythm.tight { 1.0 } else { 8.0 * self.vertical() };
        ((text + self.tokens.card.band_padding.max(12.0) * 1.5) / step).ceil() * step
    }

    /// The room left and right of a name on its head. The number of a step stands in front of it.
    fn name_sides(&self, slot: &PlacedSlot) -> [f64; 2] {
        let near = (self.padding(slot) * 0.6).round();
        if self.content.marks.numbers.contains_key(&slot.id) { [near + even(self.size() * HEAD_NUMBER) + (self.size() * 0.5).round(), near] }
        else if self.centered() { [near; 2] }
        else { [self.padding(slot), near] }
    }

    fn name_look(&self, slot: &PlacedSlot) -> Look {
        let middle = self.centered() && !self.content.marks.numbers.contains_key(&slot.id);
        Look { color: self.on_accent, bold: true, align: if middle { TextAlign::Center } else { TextAlign::Left }, vertical: VerticalAlign::Middle, ..self.look() }
    }

    /// The head of a card with its name.
    fn name(&self, slot: &PlacedSlot, id: String, frame: [f64; 4], paragraphs: Vec<RichParagraph>, look: Look, [left, right]: [f64; 2]) -> Result<Element> {
        let mut paragraphs = paragraphs;
        self.legible(&mut paragraphs, self.tokens.colors.accent);
        for paragraph in &mut paragraphs { paragraph.space_after = None; }
        let inner = frame[2] - left - right;
        if inner < self.size() * 2.0 { return Err(Error::Invalid(format!("a card of {}px is too small for its name; use a larger slot than {} or another pattern", frame[2].round(), slot.id))); }
        let spare = (inner - self.ends(&paragraphs, inner, look)?.width).max(0.0);
        let before = if look.align == TextAlign::Center { spare / 2.0 } else { 0.0 };
        self.area(id, frame, Tone::Name, paragraphs, TextPadding { left: left + before, right: right + spare - before, top: 0.0, bottom: 0.0 }, look)
    }

    // ---- Numbers and icons ----

    /// Whether the words of the cards stand in the middle, below their icon or number. A tile that is too low for that is a card like the others.
    fn centered(&self) -> bool { self.tiles && !self.content.marks.low }

    /// The room left, right, above and below of the words of a card, or of the area below its head. Words in the middle of a tile keep their
    /// distance from its edges by themselves, and a longer one needs the width. Without an area the words start at the edge of their column.
    pub(crate) fn inset(&self, slot: &PlacedSlot, crowned: bool) -> [f64; 4] {
        if self.briefing() { return [0.0; 4]; }
        let padding = self.padding(slot);
        let (half, high) = ((padding / 2.0).round(), if crowned { (padding * 0.75).round() } else { padding });
        match (self.open(), self.centered()) { (true, true) => [half; 4], (true, false) => [0.0, padding, half, half], (false, true) => [half, half, high, padding], (false, false) => [padding, padding, high, padding] }
    }

    /// From the top of a card to its first line, for the text that stands beside it.
    pub(crate) fn first(&self, lift: f64) -> f64 {
        if let Some(head) = self.crowns.borrow().iter().filter(|crown| crown.below).map(|crown| crown.height).reduce(f64::max) { return ((head - self.size() * self.rhythm.pitch) / 2.0).max(0.0); }
        self.tokens.card.padding * if self.open() { 0.5 } else { 1.0 } + lift
    }

    /// The look of the words on a card.
    fn card_look(&self) -> Look { Look { align: if self.centered() { TextAlign::Center } else { TextAlign::Left }, ..self.look() } }

    /// The marks of the cards in a slot whose text area is `inner` wide. On a card with a head the number stands there.
    fn head(&self, slot: &PlacedSlot, inner: f64, crowned: bool) -> Result<Option<Head>> {
        let (icon, number) = (self.content.marks.icons.contains(&slot.id), !crowned && self.content.marks.numbers.contains_key(&slot.id));
        if !icon && !number { return Ok(None); }
        if self.centered() { return Ok(Some(Head { side: even(self.size() * TILE_MARKS[usize::from(!icon)]), gap: (self.size() * 0.5).round(), beside: false })); }
        let side = even(self.size() * if icon { ICON } else { NUMBER });
        let gap = (self.size() * 0.6).round();
        let left = inner - side - gap;
        // An icon and a number share the line above the words, which would run into the number beside the icon.
        let beside = !(icon && number) && (left >= self.size() * BESIDE || icon && (self.content.marks.low && left >= self.size() * NARROW || self.flat(slot, inner, left, crowned)?));
        Ok(Some(Head { side, gap: if beside { gap } else { (self.size() * 0.5).round() }, beside }))
    }

    /// Whether the cards that share a width with that of `slot` are flat, and their words take no other line beside an icon, on `left` px instead
    /// of `inner`. The frames of the pattern say it, before the heights follow the content: a card of a stack is flat, a column is not.
    fn flat(&self, slot: &PlacedSlot, inner: f64, left: f64, crowned: bool) -> Result<bool> {
        if left < self.size() * 4.0 { return Ok(false); }
        let Some(own) = self.content.slots.iter().find(|own| own.id == slot.id) else { return Ok(false) };
        for other in self.content.slots.iter().filter(|other| (other.frame[2] - own.frame[2]).abs() < 2.0) {
            let Some(CompositionBlock::Cards { items, columns }) = self.content.blocks.get(&other.id) else { continue };
            let (columns, width) = self.grid(items.len(), *columns, other.frame[2]);
            if other.frame[3] / items.len().div_ceil(columns) as f64 > width { return Ok(false); }
            for words in items.iter().map(|item| self.item(item).split_off(if crowned { names(item) } else { 0 })).filter(|words| !words.is_empty()) {
                let set = |width: f64| -> Result<[usize; 2]> { Ok([measure(&words, width, self.look(), self.theme)?.lines, self.ends(&words, width, self.look())?.poor]) };
                let ([lines, poor], [above, usual]) = (set(left)?, set(inner)?);
                if lines > above || poor > usual { return Ok(false); }
            }
        }
        Ok(true)
    }

    /// Left and top edge of the text of a card, measured from its text area of `inner` px. Beside a mark the first line stands at the middle of
    /// the mark. An explanation whose name stands on the head of its card does so as a whole.
    fn room(&self, head: Option<Head>, paragraphs: &[RichParagraph], inner: f64, crowned: bool) -> Result<[f64; 2]> {
        Ok(match head {
            None => [0.0, 0.0],
            Some(Head { side, gap, beside: false }) => [0.0, side + gap],
            Some(Head { side, gap, .. }) => {
                let tall = if crowned && !paragraphs.is_empty() { f64::from(measure(paragraphs, (inner - side - gap).max(1.0), self.look(), self.theme)?.measured_height) } else { self.first_line(paragraphs) };
                [side + gap, ((side - tall) / 2.0).max(0.0).round()]
            }
        })
    }

    fn first_line(&self, paragraphs: &[RichParagraph]) -> f64 {
        let size = paragraphs.first().and_then(|paragraph| paragraph.runs.iter().filter_map(|run| run.style.font_size).reduce(f64::max)).unwrap_or(self.size());
        size * if size > self.size() { LABEL_PITCH } else { self.rhythm.pitch }
    }

    /// The height, from the top of the slot, at which the marks of its cards stand: arrows from card to card stand there as well. Tiles are
    /// connected at their middle.
    pub(crate) fn mark_line(&self, slot: &PlacedSlot, block: &CompositionBlock, lift: f64) -> Result<f64> {
        let (words, names) = self.worded(block)?.0.into_iter().next().unwrap_or_default();
        let head = self.sorted(&words, names, slot.frame[2])?.head;
        if head > 0.0 { return Ok(head / 2.0); }
        if self.centered() { return Ok(slot.frame[3] / 2.0); }
        let [left, right, above, _] = self.inset(slot, false);
        let mark = self.head(slot, slot.frame[2] - left - right, false)?.map_or_else(|| self.first_line(&words), |head| head.side);
        Ok(above + lift + mark / 2.0)
    }

    /// An icon on a disc in a tint of the accent color, which lets the surface below shine through, or in the color of the page on the head of a
    /// card.
    fn badge(&self, id: &str, icon: &GraphIcon, [x, y, side]: [f64; 3], on_head: bool) -> Result<[Element; 2]> {
        let fill = if on_head { self.tokens.colors.background } else { self.tokens.colors.accent };
        let disc = Element::Shape { id: format!("{id}-icon-disc"), x, y, width: side, height: side, preset: "ellipse".into(), fill: fill.into(), stroke: fill.into(), stroke_width: 0.0, rotation: 0.0,
            text: String::new(), font_size: self.size(), color: self.tokens.colors.ink.into(), bold: false, format: Default::default(), visual: (!on_head).then(|| VisualStyle { opacity: Some(TINT), ..Default::default() }) };
        // The label beside it says what the icon shows, so an icon without a description is a decoration.
        let mut picture = crate::graphs::icon_element(&format!("{id}-icon"), &GraphIcon { decorative: icon.decorative || icon.alt.trim().is_empty(), ..icon.clone() })?;
        if let Element::Picture { x: left, y: top, width, height, .. } = &mut picture {
            let scale = side * DRAWING / width.max(*height);
            *width *= scale; *height *= scale;
            *left = x + (side - *width) / 2.0; *top = y + (side - *height) / 2.0;
        }
        Ok([disc, picture])
    }

    /// The number of a step on its disc, with the colors changed over where it stands on the accent color.
    fn number(&self, id: &str, number: usize, [x, y, side]: [f64; 3], on_head: bool) -> Element {
        let (fill, color) = if on_head { (self.tokens.colors.background, self.strong) } else { (self.tokens.colors.accent, self.on_accent) };
        let look = Look { size: even(side * if on_head { 0.55 } else { 0.48 }), color, bold: true, major: false, align: TextAlign::Center, vertical: VerticalAlign::Middle };
        let paragraphs = lines(&number.to_string());
        Element::Shape { id: format!("{id}-number"), x, y, width: side, height: side, preset: "ellipse".into(), fill: fill.into(), stroke: fill.into(), stroke_width: 0.0, rotation: 0.0,
            text: number.to_string(), font_size: look.size, color: look.color.into(), bold: true, format: crate::model::TextFormat { padding: Some(TextPadding { left: 0.0, right: 0.0, top: 0.0, bottom: 0.0 }), ..text_format(paragraphs, look) }, visual: None }
    }

    // ---- Cards ----

    fn grid(&self, count: usize, columns: Option<usize>, width: f64) -> (usize, f64) { grid(count, columns, width, self.tokens.gaps.peer) }

    /// The frames of `count` cards in one slot.
    fn cells(&self, frame: [f64; 4], count: usize, columns: Option<usize>) -> Vec<[f64; 4]> {
        let gap = self.tokens.gaps.peer;
        let (columns, width) = self.grid(count, columns, frame[2]);
        let rows = count.div_ceil(columns);
        let height = ((frame[3] - gap * (rows - 1) as f64) / rows as f64).floor();
        (0..count).map(|index| [frame[0] + (index % columns) as f64 * (width + gap), frame[1] + (index / columns) as f64 * (height + gap), width, height]).collect()
    }

    /// The frames of the cards, the tiles and the metrics in a slot.
    pub(crate) fn frames(&self, slot: &PlacedSlot, block: &CompositionBlock, place: Place) -> Vec<[f64; 4]> {
        if !self.boxes(slot, block, place) { return Vec::new(); }
        match block { CompositionBlock::Cards { items, columns } => self.cells(slot.frame, items.len(), *columns), _ => vec![slot.frame] }
    }

    pub(crate) fn cards_asked(&self, slot: &PlacedSlot, items: &[CardItem], columns: Option<usize>) -> Result<Asked> {
        let (columns, width) = self.grid(items.len(), columns, slot.frame[2]);
        let asked = items.iter().map(|item| { let (words, names) = self.set(slot, item, width)?; self.card_asked(slot, &words, names, width) }).collect::<Result<Vec<_>>>()?;
        let common = level(&asked.iter().map(|asked| asked.need).collect::<Vec<_>>()).unwrap_or(Need::fixed(0.0));
        let rows = items.len().div_ceil(columns) as f64;
        let gaps = self.tokens.gaps.peer * (rows - 1.0);
        let need = Need { least: common.least * rows + gaps, natural: common.natural * rows + gaps, ample: common.ample * rows + gaps, most: common.most * rows + gaps, boxed: common.boxed };
        Ok(Asked { need, labels: asked.iter().map(|asked| asked.labels).sum(), measure: asked.iter().map(|asked| asked.measure).fold(f64::INFINITY, f64::min), poor: asked.iter().map(|asked| asked.poor).sum(), text: need.least })
    }

    /// By how much the words of the cards in a slot move down when the cards are taller than they need: a card with all of its free room at the
    /// foot looks as if something were missing there. In steps, so that the words do not jump by a few pixels from slide to slide.
    pub(crate) fn lift(&self, slot: &PlacedSlot, block: &CompositionBlock, least: f64) -> Result<f64> {
        if self.briefing() || self.rhythm.plain { return Ok(0.0); }
        let (mut cards, columns) = self.worded(block)?;
        let (columns, width) = self.grid(cards.len(), columns, slot.frame[2]);
        if let CompositionBlock::Cards { items, .. } = block { cards = items.iter().map(|item| self.set(slot, item, width)).collect::<Result<_>>()?; }
        let rows = cards.len().max(1).div_ceil(columns) as f64;
        let height = (slot.frame[3] - self.tokens.gaps.peer * (rows - 1.0)) / rows;
        let (mut more, mut middle) = (0.0_f64, self.centered());
        for (card, names) in &cards {
            let sorted = self.sorted(card, *names, width)?;
            middle |= sorted.whole;
            more = more.max(self.longer(slot, &sorted, [width, height])?);
        }
        let free = ((slot.frame[3] - least) / rows - more).max(0.0);
        // A name that is all of a card stands in the middle of it.
        if middle { return Ok((free / 2.0).floor()); }
        let step = 4.0 * self.vertical();
        Ok(((free * 0.4).min(self.padding(slot)) / step).floor() * step)
    }

    /// How much taller the words of a card get that takes one line more to keep them whole, where a card of this size has room for it.
    fn longer(&self, slot: &PlacedSlot, sorted: &Sorted<'_>, [width, height]: [f64; 2]) -> Result<f64> {
        if sorted.words.is_empty() { return Ok(0.0); }
        let [left, right, above, below] = self.inset(slot, sorted.head > 0.0);
        let [indent, top] = self.room(self.head(slot, width - left - right, sorted.head > 0.0)?, sorted.words, width - left - right, sorted.head > 0.0)?;
        let inner = width - left - right - indent;
        let tall = |words: &[RichParagraph], width: f64| measure(words, width, self.look(), self.theme).map(|measured| f64::from(measured.measured_height));
        let (words, ends) = self.placed(sorted.words.to_vec(), [inner, height - sorted.head - above - below - top], self.card_look())?;
        Ok(tall(&words, ends.width)? - tall(sorted.words, inner)?)
    }

    pub(crate) fn cards(&self, slot: &PlacedSlot, id: &str, frame: [f64; 4], items: &[CardItem], columns: Option<usize>, lift: f64) -> Result<Vec<Element>> {
        let mut elements = Vec::new();
        for (index, (item, cell)) in items.iter().zip(self.cells(frame, items.len(), columns)).enumerate() {
            let name = if items.len() == 1 { id.to_owned() } else { format!("{id}-c{}", index + 1) };
            elements.extend(self.card(slot, name, cell, self.set(slot, item, cell[2])?, item.icon.as_ref(), lift)?);
        }
        Ok(elements)
    }

    /// `names` paragraphs at the start are the name of the card.
    pub(crate) fn card_asked(&self, slot: &PlacedSlot, paragraphs: &[RichParagraph], names: usize, width: f64) -> Result<Asked> {
        let sorted = self.sorted(paragraphs, names, width)?;
        let crowned = sorted.head > 0.0;
        let [left, right, above, below] = self.inset(slot, crowned);
        let head = self.head(slot, width - left - right, crowned)?;
        let [indent, top] = self.room(head, sorted.words, width - left - right, crowned)?;
        let inner = width - left - right - indent;
        if inner < self.size() * 2.0 { return Err(Error::Invalid(format!("a card of {}px is too small for its padding; use a larger slot or another pattern", width.round()))); }
        let (mut tall, mut count, mut poor) = (0.0, 0, 0);
        if !sorted.words.is_empty() {
            let measured = measure(sorted.words, inner, self.look(), self.theme)?;
            (tall, count, poor) = (f64::from(measured.measured_height), measured.lines, self.ends(sorted.words, inner, self.card_look())?.poor);
        }
        let height = (tall + top).max(head.filter(|head| head.beside).map_or(0.0, |head| head.side));
        let mut label_lines = 0;
        // A name on a head is no part of the text whose lines are counted.
        let mut line = line_length(inner / self.size(), count, sorted.words.len());
        if crowned {
            let ([left, right], look) = (self.name_sides(slot), self.name_look(slot));
            let inner = (width - left - right).max(1.0);
            label_lines = measure(sorted.name, inner, look, self.theme)?.lines;
            poor += self.ends(sorted.name, inner, look)?.poor;
        } else if names > 0 {
            label_lines = measure(&paragraphs[..names], inner, self.look(), self.theme)?.lines;
            line = line_length(inner / self.size(), count - label_lines, paragraphs.len() - names);
        }
        let around = above + below + sorted.head;
        let mut need = if self.briefing() { Need::fixed(height.ceil() + 2.0) } else if self.centered() { self.tile(height, around, width) } else { self.boxed(height, around) };
        // A card without an area is only as tall as its words, so it asks for the lines as well that keep them whole.
        if self.open() {
            need.natural = need.natural.max(self.stepped(need.least + self.longer(slot, &sorted, [width, f64::from(self.tokens.canvas.height)])?));
            need.ample = need.ample.max(need.natural);
            need.most = need.most.max(need.ample);
        }
        Ok(Asked { need, labels: label_lines, measure: line, poor, text: height })
    }

    /// A tile `width` px wide. It is looked at like a picture, so it is taller than its words need: a flat one looks like a row of a table. The
    /// only row of a page is what there is to see on it, so its tiles are taller still.
    pub(crate) fn tile(&self, text: f64, around: f64, width: f64) -> Need {
        let (need, usual) = (self.boxed(text, around), TILE * self.vertical());
        let tall = if self.one_row() { (width * TALLEST).clamp(usual, ONLY_ROW * self.vertical()) } else { usual };
        let ample = need.ample.max(tall.round());
        Need { ample, most: need.most.max((ample * 1.2).round()), ..need }
    }

    /// Whether all the tiles of the page stand side by side.
    fn one_row(&self) -> bool {
        let tiles: Vec<(&PlacedSlot, &CompositionBlock)> = self.content.slots.iter().filter(|slot| slot.kind != "band").filter_map(|slot| self.content.blocks.get(&slot.id).map(|block| (slot, block))).collect();
        tiles.iter().all(|(slot, block)| (slot.frame[1] - tiles[0].0.frame[1]).abs() < 2.0 && match block { CompositionBlock::Cards { items, columns } => items.len() <= self.grid(items.len(), *columns, slot.frame[2]).0, _ => true })
    }

    /// A card with its words, `lift` px below their usual place, and the number of paragraphs at the start that are its name.
    pub(crate) fn card(&self, slot: &PlacedSlot, id: String, frame: [f64; 4], (mut paragraphs, names): (Vec<RichParagraph>, usize), icon: Option<&GraphIcon>, lift: f64) -> Result<Vec<Element>> {
        if self.briefing() { for run in paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| run.style.bold == Some(true) && run.style.color.is_none()) { run.style.color = Some(self.strong.into()); } }
        let sorted = self.sorted(&paragraphs, names, frame[2])?;
        let crowned = sorted.head > 0.0;
        let area = [frame[0], frame[1] + sorted.head, frame[2], frame[3] - sorted.head];
        let [left, right, above, below] = self.inset(slot, crowned);
        let head = self.head(slot, frame[2] - left - right, crowned)?;
        let [indent, top] = self.room(head, sorted.words, frame[2] - left - right, crowned)?;
        let inner = frame[2] - left - right - indent;
        let number = self.content.marks.numbers.get(&slot.id).copied();
        let mut elements = Vec::new();
        if crowned {
            elements.push(self.name(slot, format!("{id}-head"), [frame[0], frame[1], frame[2], sorted.head], sorted.name.to_vec(), self.name_look(slot), self.name_sides(slot))?);
            if let Some(number) = number {
                let side = even(self.size() * HEAD_NUMBER);
                elements.push(self.number(&id, number, [frame[0] + (self.padding(slot) * 0.6).round(), frame[1] + ((sorted.head - side) / 2.0).round(), side], true));
            }
        }
        let mut words = sorted.words.to_vec();
        if self.briefing() {
            let (words, ends) = self.placed(words, [inner, area[3] - top - below], self.look())?;
            elements.push(text(id.clone(), [area[0] + indent, area[1] + top, ends.width, area[3] - top], words, self.look())?);
        } else if words.is_empty() {
            if !self.open() { elements.push(self.ground(id.clone(), area, Tone::Card)); }
        } else {
            if sorted.whole { self.legible(&mut words, self.tokens.colors.accent); }
            let look = if sorted.whole { Look { color: self.on_accent, ..self.card_look() } } else { self.card_look() };
            let above = above + lift + top;
            // A neighbor with more text often leaves this card room for one line more.
            let room = [inner, area[3] - above - below];
            let (words, ends) = self.placed(words, room, look)?;
            let spare = (inner - ends.width).max(0.0);
            let before = if self.centered() { spare / 2.0 } else { 0.0 };
            elements.push(self.area(id.clone(), area, if sorted.whole { Tone::Name } else { Tone::Card }, words, TextPadding { left: left + indent + before, right: right + spare - before, top: above, bottom: below }, look)?);
        }
        let Some(head) = head else { return Ok(elements) };
        let origin = [if self.centered() { (area[0] + (area[2] - head.side) / 2.0).round() } else { area[0] + left }, area[1] + above + lift];
        if let Some(icon) = icon { elements.extend(self.badge(&id, icon, [origin[0], origin[1], head.side], sorted.whole)?); }
        if let Some(number) = number.filter(|_| !crowned) {
            // With an icon in its place the number goes to the other end of the same line, and on a tile to its corner.
            let (pictured, corner) = (self.content.marks.icons.contains(&slot.id), (self.padding(slot) * 0.6).round());
            let side = if pictured || !self.centered() { even(self.size() * NUMBER) } else { head.side };
            let place = match (pictured, self.centered()) {
                (true, true) => [area[0] + corner, area[1] + corner],
                (true, false) => [area[0] + area[2] - right - side, origin[1] + ((head.side - side) / 2.0).round()],
                _ => [origin[0], origin[1] + ((head.side - side) / 2.0).round()],
            };
            elements.push(self.number(&id, number, [place[0], place[1], side], sorted.whole));
        }
        Ok(elements)
    }

    // ---- Metrics ----

    fn label_words(&self, value: &str, size: f64, color: &'static str) -> (Vec<RichParagraph>, Look) {
        (lines(value).into_iter().map(|paragraph| RichParagraph { line_spacing: Some(times(LABEL_PITCH)), ..paragraph }).collect(), Look { size, color, ..self.look() })
    }

    /// The label of a metric, which has the look of a name where it stands on a head.
    fn metric_words(&self, value: &str, size: f64) -> (Vec<RichParagraph>, Look) {
        let (paragraphs, look) = self.label_words(value, size, if self.heads() { self.on_accent } else { self.tokens.colors.ink });
        (paragraphs, Look { bold: self.heads(), ..look })
    }

    /// The room left, right, above and below of the texts of a metric, below its head where it has one.
    fn metric_inset(&self, slot: &PlacedSlot) -> [f64; 4] {
        let padding = self.padding(slot);
        let (half, high) = ((padding / 2.0).round(), (padding * 0.75).round());
        if self.open() { [0.0, padding, half, half] } else if self.heads() { [padding, padding, high, high] } else { [padding; 4] }
    }

    fn tile_width(&self, slot: &PlacedSlot) -> f64 { let [left, right, ..] = self.metric_inset(slot); slot.frame[2] - left - right }

    /// The one metric that a slide is about fills its tile.
    fn hero(&self, slot: &PlacedSlot) -> bool { slot.id == "metric" }

    /// Where the icons of the metrics stand that have the width of this one.
    fn badge_place(&self, slot: &PlacedSlot) -> Result<Option<Badge>> {
        if !self.content.marks.icons.contains(&slot.id) { return Ok(None); }
        let side = even(self.size() * if self.hero(slot) { 3.0 } else { ICON });
        let largest = self.tokens.type_scale.metric;
        for (peer, words) in self.content.slots.iter().filter(|peer| (peer.frame[2] - slot.frame[2]).abs() < 2.0).filter_map(|peer| self.content.blocks.get(&peer.id).and_then(figure).map(|words| (peer, words))) {
            let width = self.tile_width(peer);
            let size = self.value_size(peer, words.value, width, f64::INFINITY, largest)?;
            if crate::layout::text_width(words.value, size, true, &text_format(self.value_words(words.value, size), self.value_look(size)), self.theme)? + self.size() * 0.5 + side > width { return Ok(Some(Badge::Label(even(self.size() * 1.6)))); }
        }
        Ok(Some(Badge::Corner(side)))
    }

    /// What the icon leaves to the value, and to the label with its explanation.
    fn metric_widths(&self, slot: &PlacedSlot, badge: Option<Badge>) -> [f64; 2] {
        let width = self.tile_width(slot);
        match badge { None => [width; 2], Some(Badge::Corner(side)) => [(width - side - self.size() * 0.5).floor(), width], Some(Badge::Label(side)) => [width, width - side - (self.size() * 0.4).round()] }
    }

    /// Size of the labels of metrics: the largest one from that of the design on at which each of them stays on one line. In narrow tiles a size
    /// between that and the one of captions: the largest one at which they take two lines that divide no word, or a slightly smaller one at which
    /// one line is enough. Only where the slide is short of room or a label is long it is that of captions itself.
    fn metric_label(&self, labels: &[(&str, f64)]) -> Result<f64> {
        let (caption, step) = (self.tokens.type_scale.caption, 2.0 * self.vertical());
        let mut sizes = vec![self.size()];
        while !self.rhythm.tight && sizes[sizes.len() - 1] - step > caption { sizes.push(sizes[sizes.len() - 1] - step); }
        let fit = |size: f64, most: usize| -> Result<bool> {
            for (value, width) in labels {
                let (paragraphs, look) = self.metric_words(value, size);
                let more = measure(&paragraphs, *width, look, self.theme)?.lines - paragraphs.len();
                if more > most || more > 0 && self.ends(&paragraphs, *width, look)?.poor > 0 { return Ok(false); }
            }
            Ok(true)
        };
        let mut two = None;
        for size in sizes {
            if two.is_some_and(|two: f64| size < (two * 0.85).min(self.usual)) { break; }
            if fit(size, 0)? { return Ok(size); }
            if two.is_none() && !self.rhythm.tight && fit(size, 1)? { two = Some(size); }
        }
        Ok(two.unwrap_or(caption))
    }

    /// Height of the label with its icon.
    fn metric_name(&self, words: Words<'_>, width: f64, size: f64, badge: Option<Badge>) -> Result<f64> {
        let (paragraphs, look) = self.metric_words(words.label, size);
        let height = f64::from(measure(&paragraphs, width, look, self.theme)?.measured_height).ceil() + 2.0;
        Ok(match badge { Some(Badge::Label(side)) => height.max(side), _ => height })
    }

    /// Height of the head with the label of a metric, 0 in a design without heads.
    fn metric_head(&self, slot: &PlacedSlot, words: Words<'_>, size: f64, badge: Option<Badge>) -> Result<f64> {
        if !self.heads() { return Ok(0.0); }
        let (paragraphs, look) = self.metric_words(words.label, size);
        let label = measure(&paragraphs, self.metric_widths(slot, badge)[1], look, self.theme)?.lines as f64 * size * LABEL_PITCH;
        // The disc of an icon needs less air around it than words do.
        Ok(self.crowned(if let Some(Badge::Label(side)) = badge { label.max(side - 8.0 * self.vertical()) } else { label }))
    }

    /// What stands below the value of a metric: the space, the label unless it stands on a head, and its explanation.
    fn below(&self, slot: &PlacedSlot, words: Words<'_>, size: f64, badge: Option<Badge>) -> Result<f64> {
        let width = if self.heads() { self.tile_width(slot) } else { self.metric_widths(slot, badge)[1] };
        let detail = if words.detail.trim().is_empty() { 0.0 } else {
            let (paragraphs, look) = self.label_words(words.detail, self.detail_size(slot), self.secondary);
            self.detail_gap() + f64::from(measure(&paragraphs, width, look, self.theme)?.measured_height).ceil() + 2.0
        };
        if self.heads() { return Ok(detail); }
        Ok(self.metric_gap(slot) + self.metric_name(words, width, size, badge)? + detail)
    }

    /// Space between a value and its label. The comma of a very large value hangs deep below it.
    fn metric_gap(&self, slot: &PlacedSlot) -> f64 { (if self.hero(slot) { 12.0 } else { 6.0 } * self.vertical()).round() }

    fn detail_gap(&self) -> f64 { (4.0 * self.vertical()).round() }

    fn detail_size(&self, slot: &PlacedSlot) -> f64 { if self.hero(slot) { self.size() } else { self.tokens.type_scale.caption } }

    /// A number has the accent color, unless it cannot be read on its tile in it.
    fn value_look(&self, size: f64) -> Look {
        let (colors, card) = (self.tokens.colors, self.tokens.card);
        Look { size, color: self.readable(colors.accent, if self.open() { colors.background } else { card.fill }, LARGE), bold: true, major: true, ..self.look() }
    }

    fn value_words(&self, value: &str, size: f64) -> Vec<RichParagraph> { value_words(value, size, self.size()) }

    /// Largest size at which a value stays on one line of `width` and within `height`.
    fn value_size(&self, slot: &PlacedSlot, value: &str, width: f64, height: f64, largest: f64) -> Result<f64> {
        // No words of a slide may be larger than 400 px.
        let (smallest, largest) = (self.size(), largest.min(HERO * self.vertical().max(1.0)).min(400.0));
        // One line, whatever the digits: a value on two lines is read as two values.
        let mut size = if height >= open_line(smallest) && width > smallest { largest } else { 0.0 };
        while size >= smallest - 1e-9 {
            if !crate::layout::graph_rich_metrics(value, width, height.min(open_line(size) + 1.0), size, true, &text_format(self.value_words(value, size), self.value_look(size)), self.theme)?.overflow { return Ok(size); }
            size -= 2.0;
        }
        Err(Error::Invalid(format!("metric value in {}-{} does not fit at {smallest}px with its label; use a larger slot, fewer metrics or a shorter label", self.id, slot.id)))
    }

    pub(crate) fn metric_asked(&self, slot: &PlacedSlot, block: &CompositionBlock) -> Result<Asked> {
        let Some(words) = figure(block) else { return Err(Error::Invalid(format!("slot {} has no metric", slot.id))) };
        if self.tile_width(slot) < self.size() * 2.0 { return Err(Error::Invalid(format!("{}-{} is too small for a metric; use a larger slot or another pattern", self.id, slot.id))); }
        let badge = self.badge_place(slot)?;
        let [value, label] = self.metric_widths(slot, badge);
        let size = self.metric_label(&[(words.label, label)])?;
        let [_, _, above, foot] = self.metric_inset(slot);
        let around = above + foot + self.metric_head(slot, words, size, badge)? + self.below(slot, words, size, badge)?;
        let preferred = self.value_size(slot, words.value, value, f64::INFINITY, self.tokens.type_scale.metric)?;
        let least = around + value_height((preferred * 0.6).max(self.size()));
        let natural = self.stepped(around + value_height(preferred));
        // The one metric of a slide becomes as large as text can be, and its tile leaves that some room and no more.
        let full = if self.hero(slot) { around + value_height(self.value_size(slot, words.value, value, f64::INFINITY, HERO * self.vertical())?) } else { natural };
        let most = full.max(natural) * if self.hero(slot) { 1.5 } else { 2.0 };
        Ok(Asked::of(Need { least, natural, ample: self.stepped(full.max(natural) * 1.15).min(most), most, boxed: true }))
    }

    /// What metrics share that have the same width and height, by slot.
    pub(crate) fn figures(&self, tiles: &[(&PlacedSlot, &CompositionBlock)]) -> Result<Vec<(String, Figure)>> {
        let metrics: Vec<(&PlacedSlot, Words<'_>)> = tiles.iter().filter_map(|(slot, block)| figure(block).map(|words| (*slot, words))).collect();
        let Some((first, _)) = metrics.first() else { return Ok(Vec::new()) };
        let badge = self.badge_place(first)?;
        let label = self.metric_label(&metrics.iter().map(|(slot, words)| (words.label, self.metric_widths(slot, badge)[1])).collect::<Vec<_>>())?;
        let mut head = 0.0_f64;
        for (slot, words) in &metrics { head = head.max(self.metric_head(slot, *words, label, badge)?); }
        let [_, _, above, foot] = self.metric_inset(first);
        let room = first.frame[3] - above - foot - head;
        let (mut found, mut below) = (Vec::with_capacity(metrics.len()), 0.0_f64);
        for (slot, words) in &metrics {
            let under = self.below(slot, *words, label, badge)?;
            let largest = if self.hero(slot) { HERO * self.vertical() } else { even(self.tokens.type_scale.metric * 1.25) };
            found.push(self.value_size(slot, words.value, self.metric_widths(slot, badge)[0], room - under, largest)?);
            below = below.max(under);
        }
        let mut sizes = value_sizes(&metrics.iter().map(|(_, words)| words.value).collect::<Vec<_>>(), &found, self.tokens.type_scale.metric * 0.6);
        let mut largest = sizes.iter().copied().fold(0.0, f64::max);
        // The words below a long value may take more height than those below the numbers.
        if sizes.iter().any(|size| *size < largest) {
            largest = self.value_size(first, "0", self.tile_width(first), room - below, largest)?;
            for size in &mut sizes { *size = size.min(largest); }
        }
        let line = value_height(largest);
        Ok(metrics.into_iter().zip(sizes).map(|((slot, _), value)| (slot.id.clone(), Figure { value, label, height: line + below, line, head })).collect())
    }

    /// Tile with a large value, and close below it what the value says, or on a head above it. The texts of neighbors stand at the same height.
    pub(crate) fn metric(&self, slot: &PlacedSlot, id: &str, frame: [f64; 4], block: &CompositionBlock, shared: Figure) -> Result<Vec<Element>> {
        let Some(words) = figure(block) else { return Ok(Vec::new()) };
        let [before, behind, above, foot] = self.metric_inset(slot);
        let badge = self.badge_place(slot)?;
        let [value_width, mut label_width] = self.metric_widths(slot, badge);
        let inner = [frame[0] + before, frame[1] + shared.head + above, frame[2] - before - behind, frame[3] - shared.head - above - foot];
        let mut top = inner[1] + ((inner[3] - shared.height) / 2.0).max(0.0).floor();
        let mut elements = Vec::new();
        if shared.head > 0.0 {
            let (paragraphs, look) = self.metric_words(words.label, shared.label);
            elements.push(self.name(slot, format!("{id}-label"), [frame[0], frame[1], frame[2], shared.head], paragraphs, Look { vertical: VerticalAlign::Middle, ..look }, [frame[2] - behind - label_width, behind])?);
            if let (Some(Badge::Label(side)), Some(icon)) = (badge, words.icon) { elements.extend(self.badge(id, icon, [inner[0], frame[1] + ((shared.head - side) / 2.0).round(), side], true)?); }
            label_width = inner[2];
        }
        if !self.open() { elements.push(self.ground(id.into(), [frame[0], frame[1] + shared.head, frame[2], frame[3] - shared.head], Tone::Card)); }
        let tall = value_height(shared.value);
        // A smaller value stands on the line of the larger ones, whose letters end a little higher above the foot of their frames.
        let foot = ((shared.line - tall) * 0.17).round();
        elements.push(text(format!("{id}-value"), [inner[0], top + shared.line - tall - foot, value_width, tall], self.value_words(words.value, shared.value), self.value_look(shared.value))?);
        if let (Some(Badge::Corner(side)), Some(icon)) = (badge, words.icon) {
            let y = if self.hero(slot) { inner[1] } else { top + ((shared.line - side) / 2.0).round() };
            elements.extend(self.badge(id, icon, [inner[0] + inner[2] - side, y, side], false)?);
        }
        top += shared.line;
        let left = inner[0] + inner[2] - label_width;
        if shared.head == 0.0 {
            top += self.metric_gap(slot);
            let (paragraphs, look) = self.metric_words(words.label, shared.label);
            let tall = self.metric_name(words, label_width, shared.label, badge)?;
            if let (Some(Badge::Label(side)), Some(icon)) = (badge, words.icon) { elements.extend(self.badge(id, icon, [inner[0], top + ((tall - side) / 2.0).round(), side], false)?); }
            let width = self.ends(&paragraphs, label_width, look)?.width;
            elements.push(text(format!("{id}-label"), [left, top, width, tall], paragraphs, Look { vertical: if matches!(badge, Some(Badge::Label(_))) { VerticalAlign::Middle } else { VerticalAlign::Top }, ..look })?);
            top += tall;
        }
        if !words.detail.trim().is_empty() {
            top += self.detail_gap();
            let (paragraphs, look) = self.label_words(words.detail, self.detail_size(slot), self.secondary);
            let tall = f64::from(measure(&paragraphs, label_width, look, self.theme)?.measured_height).ceil() + 2.0;
            let width = self.ends(&paragraphs, label_width, look)?.width;
            elements.push(text(format!("{id}-detail"), [left, top, width, tall], paragraphs, look)?);
        }
        Ok(elements)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_that_brings_its_number_gets_no_second_one() {
        assert_eq!(["STEP 2", "2. Test", "②試験", "第２段階", "Q4 review"].map(numbered), [Some(2), Some(2), Some(2), Some(2), Some(4)]);
        assert_eq!([numbered("Prepare the data for 3 teams"), numbered("準備"), numbered("2026年4月")], [None, None, Some(2026)]);
    }

    #[test]
    fn a_long_value_leaves_the_numbers_beside_it_their_size() {
        let sizes = |values: &[(&str, f64)]| value_sizes(&values.iter().map(|(value, _)| *value).collect::<Vec<_>>(), &values.iter().map(|(_, size)| *size).collect::<Vec<_>>(), 38.0);
        assert_eq!(sizes(&[("42%", 64.0), ("1,234,567円", 46.0), ("120件", 60.0)]), [46.0; 3]);
        assert_eq!(sizes(&[("42%", 64.0), ("2026年10月から", 28.0), ("120件", 60.0)]), [60.0, 28.0, 60.0]);
        assert_eq!(sizes(&[("42%", 64.0), ("対応済み（試行中）", 26.0)]), [64.0, 26.0]);
        // Most of them are long, or they are all words.
        assert_eq!(sizes(&[("42%", 64.0), ("2026年10月から", 28.0), ("2027年3月末まで", 26.0)]), [26.0; 3]);
        assert_eq!(sizes(&[("対応済み", 56.0), ("検討中", 64.0), ("対応済み（試行中）", 26.0)]), [26.0; 3]);
        assert_eq!(sizes(&[("2026年10月から", 28.0)]), [28.0]);
    }

    #[test]
    fn a_value_is_a_number_with_the_words_that_say_what_it_counts() {
        let parts = |value: &str| counted(value).into_iter().map(|(text, words)| if words { format!("[{text}]") } else { text }).collect::<String>();
        for (value, expected) in [
            ("年約 45,900 時間", "[年約 ]45,900[ 時間]"), ("売上の 2.9 %", "[売上の ]2.9 %"), ("月 130 件", "[月 ]130[ 件]"), ("1,800万円", "1,800[万円]"), ("1億2,000万円", "1[億]2,000[万円]"),
            ("12 weeks", "12[ weeks]"), ("２４時間", "２４[時間]"), ("3〜5 月", "3〜5[ 月]"),
            // A number with its signs and the letters at its digits is one part, and so is a value without a number.
            ("42%", "42%"), ("-1.2 %", "-1.2 %"), ("$1.2M", "$1.2M"), ("Q4", "Q4"), ("4.8% → 2.1%", "4.8% → 2.1%"), ("三割", "三割"), ("Yes", "Yes"), ("対応済み", "対応済み"),
        ] { assert_eq!(parts(value), expected); }
    }
}
