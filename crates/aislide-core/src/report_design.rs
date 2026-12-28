//! Report compilation with a design preset. Each section becomes a layout-pattern composition in the design tokens of the preset: the ways to
//! set it are tried in a fixed order, and the first whose slots fit and whose text fits at token sizes is kept. Covers are composed like the
//! pattern `structure/cover`. Without a preset, `report::compile_report` is unchanged.
use crate::{
    composition::{CardItem, CompositionBlock, ImageFit, PatternChoice},
    composition_pattern::{build_with, lines, overflow, place, run, Built, Chrome},
    design::{SlideLayout, Theme},
    design_tokens::DesignTokens,
    graphs::GraphLayoutInput,
    model::{ChartOptions, Deck, Element, Issue, Slide, validate_deck, validate_rows},
    parts::{state::{NativeRegenerationGuard, PartInstance}, AgendaItem, EditorialStep, IconRow, MilestoneEvent, PartData, PartSpec},
    preset_stages::Kind,
    report::{foot_line, slide, unused, CompiledReport, Layout, ReportGraph, ReportImage, ReportInput, ReportItem, Section},
    report_names::rename,
    rich_text::{RichParagraph, Spacing},
    Error, Result,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

type Slots = BTreeMap<String, CompositionBlock>;

/// Text of a diagram that is smaller than this many pixels is a reason to set the section in another way, if there is one.
const READABLE: f64 = 14.0;
/// The most a sentence below or beside a diagram may say, in full-width characters, to stand in the message band.
const SENTENCE: f64 = 60.0;

/// One way to set a section.
struct Candidate {
    choice: PatternChoice,
    slots: Slots,
    /// The icons of the items have no place in it.
    plain: bool,
    /// The IDs of the items, the metrics or the lines of the body that have slots of their own, in the order of these.
    items: Vec<String>,
}

/// What stands behind the name of a slot in those of the elements that are drawn for it.
const SUFFIXES: [&str; 10] = ["icon-disc", "icon", "head", "value", "label", "detail", "caption", "surface", "separator", "number"];

/// Which one of the items of a section a slot shows, and what it is of that if there are several for each.
fn shows<'a>(pattern: &str, slot: &'a str) -> Option<(usize, &'a str)> {
    let (kind, number) = match slot {
        "left" | "metric" => return Some((0, "")),
        "right" => return Some((1, "")),
        _ => slot.split_once('-')?,
    };
    if kind == "cell" {
        let (row, column) = number.split_once('-')?;
        let (row, column): (usize, usize) = (row.parse().ok()?, column.parse().ok()?);
        let columns = if pattern == "grid/3x2" { 3 } else { 2 };
        return Some((row.checked_sub(1)? * columns + column.checked_sub(1)?, ""));
    }
    let role = match kind { "column" | "item" | "insight" | "action" | "metric" | "step" => "", "label" | "detail" => kind, "marker" => "number", _ => return None };
    Some((number.parse::<usize>().ok()?.checked_sub(1)?, role))
}

impl Candidate {
    fn new(id: &str, count: Option<usize>, entries: Vec<(String, CompositionBlock)>) -> Self {
        Self { choice: PatternChoice { id: id.into(), count, mirror: false, message_band: false, lead: false }, slots: entries.into_iter().collect(), plain: false, items: Vec::new() }
    }

    /// With the body in the band below the content.
    fn banded(mut self, body: &[String]) -> Self {
        if !body.is_empty() {
            self.choice.message_band = true;
            self.slots.insert("message".into(), CompositionBlock::Callout { text: body.join("\n") });
        }
        self
    }

    fn plain(mut self) -> Self { self.plain = true; self }

    fn of(mut self, ids: &[String]) -> Self { self.items = ids.to_vec(); self }

    /// What an element is called on the slide of a report (`report_names`) that the composer has named by its slot: by the item that it shows, or by a place that every
    /// arrangement has. `None` for one that keeps its name.
    fn called(&self, own: &str) -> Option<String> {
        let pattern = self.choice.id.as_str();
        // What leads from one step to the next: an arrow between two cards, or the line between two numbers.
        if let Some(step) = own.strip_prefix("connector-").or_else(|| own.strip_prefix("line-").filter(|_| pattern == "sequence/steps-v")) {
            let step: usize = step.parse().ok()?;
            return Some(format!("{}.to.{}", self.items.get(step.checked_sub(1)?)?, self.items.get(step)?));
        }
        let (slot, suffix) = SUFFIXES.iter().find_map(|suffix| Some((own.strip_suffix(suffix)?.strip_suffix('-')?, *suffix))).unwrap_or((own, ""));
        if let Some((id, role)) = shows(pattern, slot).and_then(|(at, role)| Some((self.items.get(at)?, role))) {
            return Some(format!("{id}.{}", if !suffix.is_empty() { suffix } else if !role.is_empty() { role } else { "card" }));
        }
        let place = match slot { "table" | "chart" | "left" => "primary", "right" => "support", _ => return None };
        Some(if suffix.is_empty() { place.into() } else { format!("{place}-{suffix}") })
    }
}

/// The picture of a slide that opens, divides or closes the deck.
fn staged_picture(image: &ReportImage) -> (String, CompositionBlock) {
    slot("picture", CompositionBlock::Picture { base64: image.base64.clone(), mime_type: image.mime_type.clone(), alt: image.alt.trim().into(), arrangement: image.arrangement, focus: image.focus })
}

/// What a report says of a picture and a title that are not at their best on the slide of a section.
fn stage_issues(slide: &Slide, section: &Section, index: usize) -> Vec<Issue> {
    let mut issues = Vec::new();
    if !section.layout.staged() { return issues; }
    let path = format!("report.sections[{index}]");
    let mut warn = |code: &str, message: String| issues.push(Issue { severity: "warning".into(), code: code.into(), message });
    for element in &slide.elements {
        match element {
            Element::Picture { base64, mime_type, crop, width, height, .. } if crate::stage_picture::is_picture(element) => {
                let Ok(info) = crate::media::inspect_raster(base64, mime_type) else { continue; };
                let (times, [across, down]) = crate::media::enlarged([f64::from(info.width), f64::from(info.height)], crop, [*width, *height]);
                if times > crate::media::ENLARGED {
                    warn("PICTURE_ENLARGED", format!("{path}.image shows {across:.0} x {down:.0} pixels of the picture ({} x {}) in a frame of {width:.0} x {height:.0}, {times:.1} times their size, so it looks blurred; use a larger version of the picture", info.width, info.height));
                }
            }
            Element::Text { id, format, text, .. } if matches!(section.layout, Layout::Cover | Layout::Section | Layout::Closing) => {
                // Above next steps the title is the message of the slide, unless the body has that place.
                let words = |text: &str| text.split_whitespace().collect::<String>();
                let message = section.layout == Layout::Closing && id.ends_with("-message") && words(text) == words(&section.title);
                if !message && !id.ends_with("-title") { continue; }
                let lines = format.paragraphs.len().max(text.lines().count());
                let (kind, name) = if message { (Kind::Closing, "message") } else if section.layout == Layout::Cover { (Kind::Cover, "title") } else { (Kind::Section, "title") };
                if lines > 2 { warn("LONG_TITLE", format!("{path}.title takes {lines} lines; say it in two{}", other_arrangement(section, Some(kind), name))); }
            }
            _ => {}
        }
    }
    issues
}

/// The end of a sentence that says what else gives a text on the slide of a section more room than its picture leaves (`composition_stage::roomier`).
fn other_arrangement(section: &Section, kind: Option<Kind>, text: &str) -> String {
    let place = |kind: Kind| section.image.as_ref().map(|image| image.arrangement.unwrap_or(kind.usual_place()));
    kind.filter(|_| section.layout.staged()).and_then(|kind| crate::composition_stage::roomier(kind, place(kind)?, text)).map_or_else(String::new, |advice| format!(", or {advice}"))
}

/// A section as it stands on its slide.
struct Placed<'a> { slide: Slide, parts: Vec<PartInstance>, candidate: &'a Candidate, size: f64 }

fn slot(id: impl Into<String>, block: CompositionBlock) -> (String, CompositionBlock) { (id.into(), block) }

/// Body strings as paragraphs. The lines of one string stay together; the composer puts its usual space between two strings.
fn reading(body: &[String]) -> CompositionBlock {
    let mut paragraphs = Vec::new();
    for entry in body {
        let mut block = lines(entry.trim());
        let last = block.len() - 1;
        for line in &mut block[..last] { line.space_after = Some(Spacing::Points(0)); }
        paragraphs.extend(block);
    }
    CompositionBlock::Text { paragraphs }
}

/// A heading without the colon that may end it.
fn bare(label: &str) -> &str { label.trim().trim_end_matches([':', '：']).trim_end() }

/// A body string whose first line is a heading becomes a labelled card.
fn card(entry: &str) -> CompositionBlock {
    let (label, detail) = entry.split_once('\n').map_or(("", entry.trim()), |(label, detail)| (bare(label), detail.trim()));
    one_card(CardItem { label: label.into(), detail: detail.into(), icon: None })
}

fn one_card(item: CardItem) -> CompositionBlock { CompositionBlock::Cards { items: vec![item], columns: None } }

/// An item as a card. Its date, if it has one, stands above its explanation.
fn item_card(item: &ReportItem) -> CompositionBlock {
    let detail = [item.date.trim(), item.detail.trim()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
    one_card(CardItem { label: item.label.trim().into(), detail, icon: item.icon.clone() })
}

/// The heading of a body string and what it says: on a line of its own ("Access\nWho may see what"), or before a colon ("Access: who may see
/// what"). A time, an address and half a sentence before a colon are no heading.
fn heading(entry: &str) -> Option<(&str, &str)> {
    let (label, detail) = entry.trim().split_once('\n').or_else(|| {
        let (label, detail) = entry.trim().split_once('：').or_else(|| entry.trim().split_once(": "))?;
        let time = label.ends_with(char::is_numeric) && detail.starts_with(char::is_numeric);
        (!time && wide(label) <= 16.0 && label.chars().any(char::is_alphabetic) && !label.contains(['、', '。'])).then_some((label, detail))
    })?;
    let (label, detail) = (bare(label), detail.trim());
    (!label.is_empty() && !detail.is_empty()).then_some((label, detail))
}

/// What the strings of a body are known by, for they have no IDs. With the same heading it is the same one, wherever it stands and whatever is said below. Without one, or
/// where several have the same, all of its words tell which one it is, and only strings that say the same are told apart by their order.
pub(crate) fn line_ids(body: &[String]) -> Vec<String> {
    let headings: Vec<Option<&str>> = body.iter().map(|entry| heading(entry).map(|(label, _)| label)).collect();
    let mut known: BTreeMap<String, usize> = BTreeMap::new();
    body.iter().zip(&headings).map(|(entry, own)| {
        let words = own.filter(|_| headings.iter().filter(|other| *other == own).count() == 1).unwrap_or(entry.trim());
        let id = format!("w{}", &format!("{:x}", Sha256::digest(words))[..8]);
        let count = known.entry(id.clone()).or_default();
        *count += 1;
        if *count > 1 { format!("{id}-{count}") } else { id }
    }).collect()
}

/// The strings of a body as items, where there are several and all of them have a heading.
fn named(body: &[String]) -> Option<Vec<ReportItem>> {
    if body.len() < 2 { return None; }
    body.iter().zip(line_ids(body)).map(|(entry, id)| heading(entry).map(|(label, detail)| ReportItem { id, label: label.into(), detail: detail.into(), ..Default::default() })).collect()
}

/// The strings of a body with their headings, if all of them have one, on lines of their own.
fn on_lines(body: &[String]) -> Vec<String> {
    named(body).map_or_else(|| body.to_vec(), |items| items.iter().map(|item| format!("{}\n{}", item.label, item.detail)).collect())
}

/// An item as text: its label in bold, and its explanation below.
fn headed(item: &ReportItem) -> Vec<RichParagraph> {
    let mut paragraphs: Vec<_> = item.label.trim().split('\n').map(|line| RichParagraph { runs: vec![run(line, Some(true))], ..Default::default() }).collect();
    if !item.detail.trim().is_empty() { paragraphs.extend(lines(item.detail.trim())); }
    paragraphs
}

fn headed_text(items: &[ReportItem]) -> CompositionBlock { CompositionBlock::Text { paragraphs: items.iter().flat_map(headed).collect() } }

/// Rows with a name and its explanation. Every row needs both.
fn label_detail<'a>(entries: impl ExactSizeIterator<Item = Option<(&'a str, &'a str)>>) -> Option<Candidate> {
    let count = entries.len();
    let mut slots = Vec::new();
    for (index, entry) in entries.enumerate() {
        let (label, detail) = entry.filter(|(label, detail)| !label.trim().is_empty() && !detail.trim().is_empty())?;
        slots.push(slot(format!("label-{}", index + 1), CompositionBlock::Label { text: label.trim().into() }));
        slots.push(slot(format!("detail-{}", index + 1), CompositionBlock::Text { paragraphs: lines(detail.trim()) }));
    }
    Some(Candidate::new("text/label-detail", Some(count), slots))
}

fn part(preset: &str, data: PartData) -> CompositionBlock {
    CompositionBlock::Part { spec: PartSpec { version: 1, preset: preset.into(), title: String::new(), subtitle: String::new(), data, layout: None }, show_title: None }
}

/// Rows with an icon, a name and an explanation. `None` where the diagram takes less text than the items have.
fn icon_rows(items: &[ReportItem]) -> Option<Candidate> {
    if !(2..=6).contains(&items.len()) || items.iter().any(|item| item.label.trim().chars().count() > 60 || item.detail.trim().chars().count() > 200) { return None; }
    let rows = items.iter().map(|item| IconRow { label: item.label.trim().into(), detail: item.detail.trim().into(), detail_emphasis: Vec::new(), icon: item.icon.clone(), accent: None, id: item.id.clone() }).collect();
    Some(Candidate::new("focus/full", None, vec![slot("primary", part("list/icon-rows", PartData::IconRows { rows, boxed: false, body_size: None, message: None }))]))
}

/// Steps below one another on a rail, which takes the longest explanations in small text. `None` where they are longer than the diagram allows.
fn rail(items: &[ReportItem]) -> Option<Candidate> {
    if !(2..=5).contains(&items.len()) || items.iter().any(|item| item.label.trim().chars().count() > 48 || item.detail.trim().chars().count() > 160) { return None; }
    let steps = items.iter().map(|item| EditorialStep { label: item.label.trim().into(), detail: item.detail.trim().into(), id: item.id.clone() }).collect();
    Some(Candidate::new("focus/full", None, vec![slot("primary", part("vertical-flow/rail", PartData::RailSteps { steps, accent: None, body_size: None }))]))
}

/// Blocks in rows of `columns` cells.
fn grid(columns: usize, blocks: &[CompositionBlock]) -> Vec<(String, CompositionBlock)> {
    blocks.iter().enumerate().map(|(index, block)| slot(format!("cell-{}-{}", index / columns + 1, index % columns + 1), block.clone())).collect()
}

fn numbered(prefix: &str, blocks: &[CompositionBlock]) -> Vec<(String, CompositionBlock)> {
    blocks.iter().enumerate().map(|(index, block)| slot(format!("{prefix}-{}", index + 1), block.clone())).collect()
}

fn with(first: (String, CompositionBlock), rest: Vec<(String, CompositionBlock)>) -> Vec<(String, CompositionBlock)> { std::iter::once(first).chain(rest).collect() }

/// Width of a text in full-width characters.
fn wide(text: &str) -> f64 { text.chars().map(|character| if character < '\u{2e80}' { 0.55 } else { 1.0 }).sum() }

/// What a section is set with: the design and the rest of the report.
struct Setting<'a> {
    report: &'a ReportInput,
    preset: &'a str,
    tokens: &'a DesignTokens,
    theme: &'a Theme,
    layouts: &'a [SlideLayout],
}

impl Setting<'_> {
    /// Whether the steps can stand side by side: the longest explanation then takes five lines at most.
    fn side_by_side(&self, items: &[ReportItem]) -> bool {
        let count = items.len() as f64;
        let characters = ((self.tokens.frames.body.width - 32.0 * (count - 1.0)) / count - self.tokens.card.padding * 2.0) / self.tokens.type_scale.body;
        count <= 5.0 && items.iter().all(|item| wide(&item.detail) <= characters * 5.0)
    }

    fn candidates(&self, section: &Section, index: usize) -> Result<Vec<Candidate>> {
        let path = format!("report.sections[{index}]");
        // Steps that all have a heading are items. The slide numbers them, so "Step 1: measure" has none.
        let steps = match section.layout {
            Layout::Process if section.items.is_empty() => named(&section.body).filter(|steps| !steps.iter().any(|step| step.label.ends_with(char::is_numeric))).unwrap_or_default(),
            _ => Vec::new(),
        };
        let (body, items) = if steps.is_empty() { (&section.body[..], &section.items[..]) } else { (&[][..], &steps[..]) };
        let spoken = !body.iter().all(|entry| entry.trim().is_empty());
        let cards: Vec<CompositionBlock> = items.iter().map(item_card).collect();
        let ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
        Ok(match section.layout {
            Layout::Cover => Vec::new(),
            Layout::Section => {
                let dividers: Vec<usize> = self.report.sections.iter().enumerate().filter(|(_, section)| section.layout == Layout::Section).map(|(index, _)| index).collect();
                let number = dividers.iter().position(|divider| *divider == index).filter(|_| dividers.len() > 1).map(|position| format!("{:02}", position + 1));
                vec![divider(section, number)]
            }
            Layout::Agenda => {
                let chapters = if items.is_empty() { self.chapters(&path)? } else {
                    items.iter().map(|item| AgendaItem { label: item.label.trim().into(), detail: item.detail.trim().into(), meta: item.date.trim().into(), id: item.id.clone() }).collect()
                };
                let agenda = part("list/agenda", PartData::Agenda { items: chapters, accent: None, body_size: None });
                if spoken { vec![Candidate::new("focus/full-band", None, vec![slot("primary", agenda), slot("message", CompositionBlock::Callout { text: body.join("\n") })])] }
                else { vec![Candidate::new("structure/agenda", None, vec![slot("part", agenda)])] }
            }
            Layout::Statement => {
                if !spoken { return Err(Error::Invalid(format!("{path}.body: a statement requires text"))); }
                vec![
                    Candidate::new("focus/statement", None, vec![slot("statement", CompositionBlock::Statement { text: body.join("\n") })]),
                    Candidate::new("text/reading", None, vec![slot("body", reading(body))]),
                ]
            }
            Layout::Quote => {
                let [text, source] = body else { return Err(Error::Invalid(format!("{path}.body: a quote has two strings, its words and who said them where; actual={}", body.len()))); };
                if text.trim().is_empty() || source.trim().is_empty() { return Err(Error::Invalid(format!("{path}.body: a quote requires its words and who said them where"))); }
                vec![
                    Candidate::new("text/quote", None, vec![slot("quote", CompositionBlock::Quote { text: text.trim().into(), attribution: source.trim().into() })]),
                    Candidate::new("text/reading", None, vec![slot("body", reading(body))]),
                ]
            }
            Layout::Columns if !items.is_empty() => {
                let (short, icons) = (items.iter().all(|item| item.detail.trim().is_empty()), items.iter().any(|item| item.icon.is_some()));
                let side_by_side = |cards: &[CompositionBlock]| match cards.len() {
                    2 => vec![Candidate::new("split/1-1", None, vec![slot("left", cards[0].clone()), slot("right", cards[1].clone())])],
                    3 => vec![Candidate::new("columns/3", None, numbered("column", cards))],
                    4 => vec![Candidate::new("grid/2x2", None, grid(2, cards)), Candidate::new("columns/4", None, numbered("column", cards))],
                    6 => vec![Candidate::new("grid/3x2", None, grid(3, cards))],
                    _ => Vec::new(),
                };
                let mut list = side_by_side(&cards);
                // Five names stand in one row where each of them fits into a narrow tile, and else three above two. Sentences are a list.
                if items.len() == 5 && short {
                    let widest = items.iter().flat_map(|item| item.label.split('\n')).map(|line| wide(line.trim())).fold(0.0, f64::max);
                    let (row, rows) = (Candidate::new("columns/5-compact", None, numbered("item", &cards)), Candidate::new("grid/3x2", None, grid(3, &cards)));
                    if widest > 24.0 { list.extend(icon_rows(items)); }
                    list.extend(if widest <= 6.5 { [row, rows] } else { [rows, row] });
                }
                list.extend(icon_rows(items).filter(|_| icons));
                if icons { list.extend(side_by_side(&items.iter().map(|item| item_card(&ReportItem { icon: None, ..item.clone() })).collect::<Vec<_>>()).into_iter().map(Candidate::plain)); }
                list.extend(label_detail(items.iter().map(|item| Some((item.label.as_str(), item.detail.as_str())))).map(Candidate::plain));
                list.extend(icon_rows(items).filter(|_| !icons));
                // Five of which some have no explanation, or one that is too long for a list.
                if items.len() == 5 && !short { list.push(Candidate::new("grid/3x2", None, grid(3, &cards))); }
                list.into_iter().map(|candidate| candidate.of(&ids).banded(body)).collect()
            }
            Layout::Columns => {
                if body.is_empty() { return Err(Error::Invalid("columns layout requires body blocks".into())); }
                let (ids, body) = (line_ids(body), &on_lines(body));
                let cards: Vec<CompositionBlock> = body.iter().map(|entry| card(entry)).collect();
                let mut list = match body.len() {
                    1 => vec![Candidate::new("text/reading", None, vec![slot("body", reading(body))])],
                    2 => vec![
                        Candidate::new("split/1-1", None, vec![slot("left", cards[0].clone()), slot("right", cards[1].clone())]),
                        Candidate::new("text/two-column", None, numbered("column", &body.iter().map(|entry| reading(std::slice::from_ref(entry))).collect::<Vec<_>>())),
                    ],
                    3 => vec![Candidate::new("columns/3", None, numbered("column", &cards))],
                    _ => vec![Candidate::new("grid/2x2", None, grid(2, &cards)), Candidate::new("columns/4", None, numbered("column", &cards))],
                };
                if body.len() > 2 { list.extend(label_detail(body.iter().map(|entry| entry.split_once('\n')))); }
                list.into_iter().map(|candidate| candidate.of(&ids)).collect()
            }
            Layout::Metrics => self.metrics(section, &path)?,
            Layout::Table => {
                validate_rows(&section.rows)?;
                let table = CompositionBlock::Table { rows: section.rows.clone(), highlight: section.highlight };
                if body.is_empty() { vec![Candidate::new("focus/full", None, vec![slot("primary", table)])] }
                else {
                    let mut list = vec![Candidate::new("compare/table-full", None, vec![slot("table", table.clone()), slot("decision", CompositionBlock::Callout { text: body.join("\n") })])];
                    // More than a conclusion is read beside the table.
                    list.push(Candidate::new("split/2-1", None, vec![slot("primary", table), slot("support", reading(body))]));
                    list
                }
            }
            Layout::Chart => {
                let primary = chart(section, self.theme)?;
                let beside = |text: CompositionBlock| ["split/2-1", "split/3-2"].map(|id| Candidate::new(id, None, vec![slot("primary", primary.clone()), slot("support", text.clone())]));
                let below = |cards: &[CompositionBlock]| Candidate::new("stack/2-1", Some(cards.len()), with(slot("primary", primary.clone()), numbered("insight", cards)));
                match (items.len(), body.is_empty()) {
                    (0, true) => vec![Candidate::new("focus/full", None, vec![slot("primary", primary)])],
                    (0, false) => {
                        let [narrow, broad] = beside(reading(body));
                        let mut list = vec![narrow];
                        if (2..=4).contains(&body.len()) { list.push(below(&on_lines(body).iter().map(|entry| card(entry)).collect::<Vec<_>>()).of(&line_ids(body))); }
                        list.push(broad);
                        list
                    }
                    (count, _) => {
                        let row = (count > 1).then(|| below(&cards));
                        let column = (2..=3).contains(&count).then(|| Candidate::new("compound/main-stack", Some(count), with(slot("primary", primary.clone()), numbered("insight", &cards))));
                        let [narrow, broad] = beside(headed_text(items)).map(|candidate| Some(candidate.plain()));
                        // A pie is as large as its frame is high. Many categories of another chart need the width of the page.
                        let list = match &section.chart {
                            Some(chart) if chart.kind.is_polar() && items.iter().all(|item| item.icon.is_none()) => [column, narrow, broad, row],
                            Some(chart) if chart.categories.len() > 8 && !chart.kind.is_polar() => [row, column, narrow, broad],
                            _ => [column, row, narrow, broad],
                        };
                        list.into_iter().flatten().map(|candidate| candidate.of(&ids).banded(body)).collect()
                    }
                }
            }
            Layout::Process if !items.is_empty() => {
                let rows: Vec<CompositionBlock> = items.iter().map(|item| CompositionBlock::Text { paragraphs: headed(item) }).collect();
                let mut list = vec![Candidate::new("sequence/steps-v", Some(items.len()), numbered("step", &rows)).plain()];
                if items.len() <= 5 { list.insert(usize::from(!self.side_by_side(items)), Candidate::new("sequence/steps-h", Some(items.len()), numbered("step", &cards))); }
                // Beside its name an explanation has one line more than below it.
                let names: Vec<String> = items.iter().enumerate().map(|(index, item)| format!("{}. {}", index + 1, item.label.trim())).collect();
                list.extend(label_detail(names.iter().zip(items).map(|(name, item)| Some((name.as_str(), item.detail.as_str())))).map(Candidate::plain));
                list.extend(rail(items).map(Candidate::plain));
                list.into_iter().map(|candidate| candidate.of(&ids).banded(body)).collect()
            }
            Layout::Process => {
                let steps: Vec<CompositionBlock> = body.iter().map(|entry| one_card(CardItem { label: entry.trim().into(), ..Default::default() })).collect();
                let rows: Vec<CompositionBlock> = body.iter().map(|entry| CompositionBlock::Text { paragraphs: lines(entry.trim()) }).collect();
                [("sequence/steps-h", &steps), ("sequence/steps-v", &rows)].map(|(id, blocks)| Candidate::new(id, Some(body.len()), numbered("step", blocks)).of(&line_ids(body))).into()
            }
            Layout::Timeline => {
                let events = items.iter().enumerate().map(|(index, item)| MilestoneEvent { date: item.date.trim().into(), label: item.label.trim().into(), detail: item.detail.trim().into(), emphasis: section.highlight == Some(index), id: item.id.clone() }).collect();
                let line = part("flow/milestones", PartData::Milestones { events, spacing: Default::default() });
                vec![Candidate::new("focus/full", None, vec![slot("primary", line)]).banded(body)]
            }
            Layout::Image => match &section.image { Some(image) => pictured(section, image, &cards, &ids)?, None => Vec::new() },
            Layout::Diagram => {
                let block = match (&section.part, &section.graph) {
                    (Some(chosen), _) => match part(&chosen.preset, chosen.data.clone()) {
                        // A diagram with something to click has to have a name, for its readers and for its export: that of the slide, which shows it already.
                        CompositionBlock::Part { spec, .. } if matches!(spec.data, PartData::Interactive { .. }) => {
                            let title = section.title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
                            CompositionBlock::Part { spec: PartSpec { title, ..spec }, show_title: Some(false) }
                        }
                        block => block,
                    },
                    (None, Some(graph)) => CompositionBlock::Graph { input: connected(graph) },
                    (None, None) => return Ok(Vec::new()),
                };
                explained(block, body)
            }
            Layout::Closing if items.is_empty() => {
                // Two strings stand below the title. More than that are points of their own.
                let points: Vec<CompositionBlock> = on_lines(body).iter().filter(|entry| !entry.trim().is_empty()).map(|entry| card(entry)).collect();
                if (3..=4).contains(&points.len()) {
                    let ids = line_ids(&body.iter().filter(|entry| !entry.trim().is_empty()).cloned().collect::<Vec<_>>());
                    return Ok(vec![Candidate::new("structure/closing", Some(points.len()), with(slot("message", CompositionBlock::Statement { text: section.title.clone() }), numbered("action", &points))).of(&ids)]);
                }
                vec![divider(section, None)]
            }
            Layout::Closing => {
                let said = |text: String| Candidate::new("structure/closing", Some(items.len()), with(slot("message", CompositionBlock::Statement { text }), numbered("action", &cards))).of(&ids);
                let mut titled = said(section.title.clone());
                if !spoken { return Ok(vec![titled]); }
                // The title stays the sentence of the slide, and the body leads from it to the next steps. A body that is too long for that
                // takes the place of the sentence.
                titled.choice.lead = true;
                titled.slots.insert("lead-message".into(), CompositionBlock::Callout { text: body.join("\n") });
                vec![titled, said(body.join("\n"))]
            }
        })
    }

    /// The chapters of the report, from its section slides.
    fn chapters(&self, path: &str) -> Result<Vec<AgendaItem>> {
        let titles: Vec<(&String, String)> = self.report.sections.iter().filter(|section| section.layout == Layout::Section).map(|section| (&section.id, section.title.split_whitespace().collect::<Vec<_>>().join(" "))).collect();
        if !(2..=7).contains(&titles.len()) { return Err(Error::Invalid(format!("{path}.items: an agenda lists 2-7 items, or takes the titles of the section slides, of which this report has {}", titles.len()))); }
        if let Some(title) = titles.iter().map(|(_, title)| title).find(|title| title.chars().count() > 60) { return Err(Error::Invalid(format!("{path}.items: the title \"{title}\" is too long for an agenda; list the chapters with labels of at most 60 characters"))); }
        Ok(titles.into_iter().map(|(id, label)| AgendaItem { label, detail: String::new(), meta: String::new(), id: id.clone() }).collect())
    }

    fn metrics(&self, section: &Section, path: &str) -> Result<Vec<Candidate>> {
        if section.metrics.is_empty() { return Err(Error::Invalid("metrics layout requires metrics".into())); }
        let body = &section.body;
        let ids: Vec<String> = section.metrics.iter().map(|metric| metric.id.clone()).collect();
        let metrics: Vec<CompositionBlock> = section.metrics.iter().map(|metric| CompositionBlock::Metric { value: metric.value.clone(), label: metric.label.clone(), detail: metric.detail.trim().into(), icon: metric.icon.clone() }).collect();
        if section.chart.is_some() {
            if metrics.len() < 2 { return Err(Error::Invalid(format!("{path}.metrics: 2-4 metrics stand above a chart; for one, use a chart section and say it in an item"))); }
            return Ok(vec![Candidate::new("compound/kpi-chart", Some(metrics.len()), with(slot("chart", chart(section, self.theme)?), numbered("metric", &metrics))).of(&ids).banded(body)]);
        }
        let list = match metrics.len() {
            1 => match body.len() {
                0 => return Err(Error::Invalid(format!("{path}.body: a single metric needs a body string with its definition or evidence"))),
                1 => vec![Candidate::new("split/1-1", None, vec![slot("left", metrics[0].clone()), slot("right", reading(body))])],
                // Beside the number everything that explains it is read in one place; below and beside it a few words each look lost.
                _ => vec![
                    Candidate::new("split/1-1", None, vec![slot("left", metrics[0].clone()), slot("right", reading(body))]),
                    Candidate::new("focus/kpi-hero", None, vec![slot("metric", metrics[0].clone()), slot("context", reading(&body[..1])), slot("evidence", reading(&body[1..]))]),
                ],
            },
            2 => vec![Candidate::new("split/1-1", None, vec![slot("left", metrics[0].clone()), slot("right", metrics[1].clone())]).banded(body)],
            3 => vec![Candidate::new("columns/3", None, numbered("column", &metrics)).banded(body)],
            _ => vec![Candidate::new("grid/2x2", None, grid(2, &metrics)).banded(body), Candidate::new("columns/4", None, numbered("column", &metrics)).banded(body)],
        };
        Ok(list.into_iter().map(|candidate| candidate.of(&ids)).collect())
    }

    /// Sets one section on the last slide of the deck, which has nothing on it yet, and says what it had to leave out.
    fn content(&self, deck: &mut Deck, parts: &mut Vec<PartInstance>, section: &Section, index: usize) -> Result<Vec<Issue>> {
        let (id, source) = (&section.id, foot_line(self.report, section));
        let chrome = Chrome { title: &section.title, footer: if stands_alone(section) { "" } else { &source }, number: Some((id, index + 1)), layouts: self.layouts };
        let (blank, kept) = (deck.slides[index].clone(), parts.len());
        let mut failure = None;
        let mut candidates = self.candidates(section, index)?;
        if let Some(image) = section.image.as_ref().filter(|_| section.layout.staged()) {
            // As running text the section would lose its picture.
            candidates.retain(|candidate| crate::composition_stage::kind(&candidate.choice.id).is_some());
            for candidate in &mut candidates { candidate.slots.extend([staged_picture(image)]); }
        }
        // The first way whose text is large enough, or else the one that has the largest.
        let mut best: Option<Placed<'_>> = None;
        // A table is set densely only where none of them has room for it as usual.
        let densely = candidates.iter().filter(|_| section.layout == Layout::Table).map(|candidate| (candidate, true));
        for (candidate, dense) in candidates.iter().map(|candidate| (candidate, false)).chain(densely) {
            deck.slides[index] = blank.clone();
            parts.truncate(kept);
            let placed = build_with(self.tokens, self.theme, id, &chrome, &candidate.choice, &candidate.slots, dense)
                .map(|mut built| { for (name, _) in &mut built.parts { if *name == format!("{id}-part") { *name = format!("{id}-primary"); } } built })
                .and_then(|built| place(deck, parts, index, built, self.tokens.layout_id.clone(), self.tokens, self.theme, &mut NativeRegenerationGuard::unbound()));
            match placed {
                Ok(()) => {
                    let size = smallest(&deck.slides[index].elements, 1.0, false);
                    if best.as_ref().is_none_or(|best| size > best.size) { best = Some(Placed { slide: deck.slides[index].clone(), parts: parts[kept..].to_vec(), candidate, size }); }
                    if size >= READABLE { break; }
                }
                Err(error) => failure = Some((candidate.choice.id.clone(), error)),
            }
        }
        parts.truncate(kept);
        let Some(best) = best else { return Err(self.refusal(section, index, failure)); };
        deck.slides[index] = best.slide;
        parts.extend(best.parts);
        // The composer, its messages and the texts beside a diagram go by the slots, so the names of the report come last.
        rename(&mut deck.slides[index], &|name| Some(format!("{id}-{}", best.candidate.called(name.strip_prefix(id.as_str())?.strip_prefix('-')?)?)));
        let icons = best.candidate.plain && section.items.iter().any(|item| item.icon.is_some());
        Ok(icons.then(|| Issue { severity: "warning".into(), code: "SECTION_ICONS_LEFT_OUT".into(), message: format!("report.sections[{index}].items: with icons the texts do not fit in the {} design, so the slide shows the items without them; shorten the details to keep the icons", self.preset) }).into_iter().collect())
    }

    fn refusal(&self, section: &Section, index: usize, failure: Option<(String, Error)>) -> Error {
        let path = format!("report.sections[{index}]");
        let Some((pattern, error)) = failure else { return Error::Invalid(format!("{path} has nothing to show")); };
        if let Error::Limit(reason) = error { return Error::Limit(format!("{path}: {reason}")); }
        let reason = error.to_string().replace("Invalid input: ", "").replace("Unsupported: ", "");
        let overflows = |name: &str| reason.contains(&format!("overflows {}-{name} ", section.id));
        let other = |text: &str| other_arrangement(section, crate::composition_stage::kind(&pattern), text);
        if overflows("footer") {
            let advice = other("footer");
            return Error::Invalid(if section.source.trim().is_empty() { format!("report.title does not fit the foot of the slides in the {} design; shorten it{advice}", self.preset) } else { format!("{path}.source does not fit the foot of the slide in the {} design; shorten it{advice}", self.preset) });
        }
        if overflows("subtitle") {
            return Error::Invalid(format!("{path}.body has more lines than there is room for below the title of this slide in the {} design; shorten it, or give the slide after it what is left{}", self.preset, other("subtitle")));
        }
        if overflows("title") {
            // The slides that carry one message set their title at the size of its length, so no number of characters can be named there.
            let room = if matches!(section.layout, Layout::Section | Layout::Statement | Layout::Quote | Layout::Closing) { String::new() } else {
                let script = if crate::composition_rhythm::east_asian(&section.title) { &self.tokens.scripts.east_asian } else { &self.tokens.scripts.latin };
                let lines = section.title.trim().lines().count();
                if lines > 1 { format!(": it has {lines} lines, and there is room for {} of about {} characters", script.title_lines, script.title_line) }
                else { format!(": it has {} characters, and about {} fit", section.title.trim().chars().count(), script.title_line * script.title_lines) }
            };
            return Error::Invalid(format!("{path}.title is too long for the {} design{room}; shorten it{}", self.preset, other("title")));
        }
        // What is wrong with the content stays wrong in every size.
        if !["overflow", "does not fit", "do not fit", "too narrow", "too small", "px wide"].iter().any(|sign| reason.contains(sign)) { return Error::Invalid(format!("{path}: {reason}")); }
        Error::Invalid(format!("{path} does not fit the {} design at its type sizes ({pattern}: {reason}); shorten the text or split the section", self.preset))
    }

    /// The cover of a report: its subtitle, and on the date line its period and the first body line of the section.
    fn cover(&self, section: &Section, index: usize) -> Result<Built> {
        let (id, preset) = (&section.id, self.preset);
        let mut slots = Slots::from([slot("title", CompositionBlock::Statement { text: section.title.clone() })]);
        if !self.report.subtitle.trim().is_empty() { slots.extend([slot("subtitle", CompositionBlock::Text { paragraphs: lines(self.report.subtitle.trim()) })]); }
        let line = [self.report.period.trim(), section.body.first().map_or("", |entry| entry.trim())].into_iter().filter(|entry| !entry.is_empty()).collect::<Vec<_>>().join(" | ");
        let crowded = |advice: &str| Error::Invalid(format!("report.period and report.sections[{index}].body do not fit the date line of the {preset} cover; shorten them{advice}"));
        // More than composing takes on a line.
        if line.chars().count() > 200 { return Err(crowded("")); }
        if !line.is_empty() { slots.extend([slot("meta", CompositionBlock::Label { text: line })]); }
        if let Some(image) = &section.image {
            if self.tokens.setting == crate::design_tokens::Setting::First { return Err(Error::Unsupported(format!("report.sections[{index}].image: the design of this presentation is from a version without pictures on its cover; apply its design preset again"))); }
            slots.extend([staged_picture(image)]);
        }
        let chrome = Chrome { title: &section.title, footer: "", number: None, layouts: self.layouts };
        let composed = crate::composition_stage::compose(Kind::Cover, Default::default(), self.tokens, self.theme, id, &chrome, &slots, Vec::new(), None).and_then(|staged| match crate::layout::first_overflow(&staged.elements, self.theme)? {
            Some(element) => Err(overflow(&element, None)),
            None => Ok(Built { elements: staged.elements, parts: Vec::new(), part_text: None, box_text: self.tokens.type_scale.body, layout_id: staged.layout_id, background: staged.background, hide_master: staged.hide_master, decorative: staged.decorative }),
        });
        composed.map_err(|error| {
            let message = error.to_string();
            let refuses = |part: &str| message.contains(&format!("overflows {id}-{part} "));
            let other = |text: &str| other_arrangement(section, Some(Kind::Cover), text);
            if refuses("title") { Error::Invalid(format!("report.sections[{index}].title does not fit the {preset} cover title; shorten it{}", other("title"))) }
            else if refuses("subtitle") { Error::Invalid(format!("report.subtitle does not fit the {preset} cover; shorten it{}", other("subtitle"))) }
            else if refuses("meta") { crowded(&other("meta")) }
            else { error }
        })
    }
}

/// An icon that cannot be drawn is an error of its own, not a reason to set the section without icons.
fn check_icons(section: &Section, index: usize) -> Result<()> {
    let icons = section.items.iter().enumerate().map(|(position, item)| ("items", position, &item.icon)).chain(section.metrics.iter().enumerate().map(|(position, metric)| ("metrics", position, &metric.icon)));
    for (field, position, icon) in icons {
        let Some(icon) = icon else { continue; };
        crate::graphs::validate_icon(icon).map_err(|error| match error {
            Error::Invalid(message) => Error::Invalid(format!("report.sections[{index}].{field}[{position}].icon: {message}")),
            other => other,
        })?;
    }
    Ok(())
}

/// Slides that divide or end a deck have no line at their foot.
pub(crate) fn stands_alone(section: &Section) -> bool { section.layout == Layout::Section || section.layout == Layout::Closing && section.items.is_empty() }

/// The size of the smallest text of the diagrams on a slide as it is shown, and without a diagram no limit.
fn smallest(elements: &[Element], scale: f64, inside: bool) -> f64 {
    elements.iter().map(|element| match element {
        Element::Group { width, height, view_width, view_height, children, .. } => smallest(children, scale * (width / view_width).min(height / view_height), true),
        Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. } if inside && !text.trim().is_empty() => scale * format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.style.font_size).fold(*font_size, f64::min),
        Element::Table { font_size, .. } if inside => scale * font_size,
        _ => f64::INFINITY,
    }).fold(f64::INFINITY, f64::min)
}

/// A slide between two chapters, or the last one: a title, its number and what it is about.
fn divider(section: &Section, number: Option<String>) -> Candidate {
    let mut entries = vec![slot("title", CompositionBlock::Statement { text: section.title.clone() })];
    entries.extend(number.map(|text| slot("number", CompositionBlock::Label { text })));
    if section.body.iter().any(|entry| !entry.trim().is_empty()) { entries.push(slot("subtitle", reading(&section.body))); }
    Candidate::new("structure/section", None, entries)
}

/// The chart of a section in the colors of the theme, with the highlighted category. A theme slot is a choice within the design; any other
/// color gives way to it, which `report::unused` says.
fn chart(section: &Section, theme: &Theme) -> Result<CompositionBlock> {
    let mut chart = section.chart.clone().ok_or_else(|| Error::Invalid("chart layout requires chart data".into()))?;
    for series in &mut chart.series { if !series.color.starts_with('@') { series.color.clear(); } }
    crate::chart_style::fill_colors(&mut chart.series, theme);
    if let Some(index) = section.highlight { chart.options.style.get_or_insert_with(Default::default).highlight = Some(vec![index as u32]); }
    // A look without a text size gets it when the slide is composed.
    crate::model::chart_format::validate(chart.kind, &chart.categories, &chart.series, &ChartOptions { style: None, ..chart.options.clone() })?;
    Ok(CompositionBlock::Chart { chart })
}

/// A picture with what there is to say about it. Its form decides where the words stand.
fn pictured(section: &Section, image: &ReportImage, cards: &[CompositionBlock], ids: &[String]) -> Result<Vec<Candidate>> {
    let info = crate::media::inspect_raster(&image.base64, &image.mime_type)?;
    let ratio = f64::from(info.width) / f64::from(info.height);
    let picture = CompositionBlock::Image { base64: image.base64.clone(), mime_type: image.mime_type.clone(), alt: image.alt.trim().into(), fit: ImageFit::Auto, caption: image.caption.trim().into() };
    let (body, items) = (&section.body, &section.items);
    let beside = |id: &str, text: &CompositionBlock| {
        let [first, second] = if id == "split/1-1" { ["left", "right"] } else { ["primary", "support"] };
        Candidate::new(id, None, vec![slot(first, picture.clone()), slot(second, text.clone())])
    };
    let halves: &[&str] = if ratio >= 1.4 { &["split/2-1", "split/3-2", "split/1-1"] } else { &["split/1-1", "split/3-2"] };
    if items.is_empty() {
        if body.is_empty() { return Ok(vec![Candidate::new("focus/full", None, vec![slot("primary", picture)])]); }
        let mut list: Vec<Candidate> = halves.iter().map(|id| beside(id, &reading(body))).collect();
        // A panorama would be a narrow strip beside its text.
        if ratio >= 2.2 && body.len() == 1 && wide(&body[0]) <= SENTENCE { list.insert(0, Candidate::new("focus/full-band", None, vec![slot("primary", picture.clone()), slot("message", CompositionBlock::Callout { text: body[0].clone() })])); }
        return Ok(list);
    }
    let mut list = Vec::new();
    let below = || Candidate::new("stack/2-1", Some(items.len()), with(slot("primary", picture.clone()), numbered("insight", cards))).of(ids);
    if ratio >= 2.2 && items.len() > 1 { list.push(below()); }
    if ratio >= 1.2 && (2..=3).contains(&items.len()) { list.push(Candidate::new("compound/main-stack", Some(items.len()), with(slot("primary", picture.clone()), numbered("insight", cards))).of(ids)); }
    // All items are one text here, and the picture can stand on the left.
    list.extend(halves.iter().map(|id| beside(id, &headed_text(items)).plain()));
    Ok(list.into_iter().map(|candidate| candidate.banded(body)).collect())
}

/// A diagram with what there is to say about it: one sentence below, more beside it.
fn explained(diagram: CompositionBlock, body: &[String]) -> Vec<Candidate> {
    if body.is_empty() { return vec![Candidate::new("focus/full", None, vec![slot("primary", diagram)])]; }
    let below = Candidate::new("focus/full-band", None, vec![slot("primary", diagram.clone()), slot("message", CompositionBlock::Callout { text: body.join("\n") })]);
    let mut list: Vec<Candidate> = ["split/2-1", "split/3-2"].into_iter().map(|id| Candidate::new(id, None, vec![slot("primary", diagram.clone()), slot("support", reading(body))])).collect();
    if (2..=4).contains(&body.len()) { list.push(Candidate::new("stack/2-1", Some(body.len()), with(slot("primary", diagram.clone()), numbered("insight", &body.iter().map(|entry| card(entry)).collect::<Vec<_>>()))).of(&line_ids(body))); }
    list.insert(if body.len() == 1 && wide(&body[0]) <= SENTENCE { 0 } else { list.len() }, below);
    list
}

/// The boxes of a graph. The slot in which it stands arranges them.
fn connected(graph: &ReportGraph) -> GraphLayoutInput {
    GraphLayoutInput {
        version: 1, title: String::new(), subtitle: String::new(), show_title: false, columns: graph.columns, direction: graph.direction,
        nodes: graph.nodes.clone(), edges: graph.edges.clone(), groups: graph.groups.clone(),
    }
}

pub(crate) fn compile(report: &ReportInput, preset: &str) -> Result<CompiledReport> {
    let design = crate::design_presets::preset(preset)?.design;
    compile_in(report, Deck { version: 1, title: String::new(), width: 1280, height: 720, slides: Vec::new(), design: Some(design), embedded_fonts: Vec::new(), auxiliary_design: None }, false)
}

/// Compiles onto the pages of a deck without slides that has a design, for example that of a preset with the colors of a company. `plain` as in `report::Arrangement`.
pub(crate) fn compile_in(report: &ReportInput, deck: Deck, plain: bool) -> Result<CompiledReport> {
    crate::report::validate_header(report)?;
    let tokens = crate::design_tokens::resolve(&deck)?;
    let Some(own) = crate::design_tokens::of_edited(&deck, &tokens) else { return arrange(report, deck, &tokens, None); };
    if plain { return arrange(report, deck, &tokens, None); }
    // The plain arrangement has room for texts that have none in the layouts as somebody has changed them. A report that is wrong is wrong in both.
    arrange(report, deck.clone(), &own, None).or_else(|error| {
        let reason = match &error { Error::Invalid(reason) => reason.clone(), other => other.to_string() };
        arrange(report, deck, &tokens, Some(&reason)).map_err(|_| error)
    })
}

/// Sets every section of the report with these tokens. `reason` says why the arrangement of the design could not be had.
fn arrange(report: &ReportInput, mut deck: Deck, tokens: &DesignTokens, reason: Option<&str>) -> Result<CompiledReport> {
    deck.title = report.title.clone();
    let design = deck.design.clone().ok_or_else(|| Error::Invalid("the presentation has no design".into()))?;
    let theme = crate::design::layout_theme(&design, tokens.layout_id.as_deref());
    let setting = Setting { report, preset: tokens.source.strip_prefix("preset:").unwrap_or("present"), tokens, theme, layouts: &design.layouts };
    let (mut parts, mut issues) = (Vec::new(), vec![crate::report::font_parity_issue()]);
    if tokens.setting == crate::design_tokens::Setting::Foreign {
        let message = match reason {
            Some(reason) => format!("the report does not fit in the layouts of this presentation as they were changed, so the slides have the plain arrangement ({reason}); restore the layouts, or change that text, to have that of the design"),
            None => "the layouts of this presentation are not those of a design preset, or they were changed so much that a text has no place in them any more, so the slides have the plain arrangement; restore the layouts, or compile the report as a new presentation, to have that of a preset".into(),
        };
        issues.push(Issue { severity: "warning".into(), code: "DESIGN_ARRANGEMENT_PLAIN".into(), message });
    }
    for (index, section) in report.sections.iter().enumerate() {
        crate::report::validate_section(index, section)?;
        check_icons(section, index)?;
        issues.extend(unused(index, section, true));
        let blank = slide(report, section);
        // The notes of a section without a body begin with its source.
        deck.slides.push(Slide { background: "@lt1".into(), inherit_background: true, notes: blank.notes.trim_start().into(), ..blank });
        if section.layout == Layout::Cover {
            let built = setting.cover(section, index)?;
            place(&mut deck, &mut parts, index, built, tokens.layout_id.clone(), tokens, theme, &mut NativeRegenerationGuard::unbound())?;
        } else { issues.extend(setting.content(&mut deck, &mut parts, section, index)?); }
        issues.extend(stage_issues(&deck.slides[index], section, index));
    }
    crate::chart_style::complete_deck(&mut deck);
    validate_deck(&deck)?;
    Ok(CompiledReport { deck, issues, parts, cramped: reason.is_some() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_of_the_body_is_known_by_its_heading() {
        let ids = |body: &[&str]| named(&body.iter().map(|entry| (*entry).to_owned()).collect::<Vec<_>>()).unwrap().into_iter().map(|item| item.id).collect::<Vec<String>>();
        let was = ids(&["Measure: a week", "Try: one team", "Decide: in May"]);
        assert!(was.iter().all(|id| id.len() == 9 && id.starts_with('w') && crate::ids::check_id(id)), "{was:?}");
        // Another explanation, another place and another step change nothing, and another heading is another step.
        assert_eq!(ids(&["Try\nthree teams", "Ask: everybody", "Measure: a month"])[..], [was[1].clone(), ids(&["Ask: nobody", "Decide: now"])[0].clone(), was[0].clone()]);
        // With the same heading all of their words tell them apart, and only the same words count.
        let twice = ids(&["Try: one team", "Try: all teams", "Decide: in May"]);
        assert_eq!((ids(&["Try: all teams", "Decide: in June", "Try: one team"]), twice.contains(&was[1])), (vec![twice[1].clone(), was[2].clone(), twice[0].clone()], false));
        assert_eq!(ids(&["Try: one team"; 2]), [twice[0].clone(), format!("{}-2", twice[0])]);
        // A line without a heading is known by what it says.
        let lines = |body: &[&str]| line_ids(&body.iter().map(|entry| (*entry).to_owned()).collect::<Vec<_>>());
        assert_eq!(lines(&["Rent goes up", "Power: 270"])[..], [lines(&["Rent goes up"])[0].clone(), lines(&["Power: 280"])[0].clone()]);
        assert_ne!(lines(&["Rent goes up"]), lines(&["Rent goes down"]));
    }

    #[test]
    fn a_slot_shows_the_item_at_its_place() {
        for (pattern, slot, expected) in [
            ("split/1-1", "left", Some((0, ""))), ("split/1-1", "right", Some((1, ""))), ("focus/kpi-hero", "metric", Some((0, ""))), ("columns/3", "column-1", Some((0, ""))), ("columns/3", "column-10", Some((9, ""))),
            ("grid/2x2", "cell-2-1", Some((2, ""))), ("grid/3x2", "cell-2-1", Some((3, ""))), ("text/label-detail", "detail-2", Some((1, "detail"))), ("sequence/steps-v", "marker-3", Some((2, "number"))),
            ("columns/3", "column-0", None), ("columns/3", "column", None), ("columns/3", "column-1-2", None), ("grid/2x2", "cell-2", None), ("focus/full", "primary", None), ("columns/3", "message", None),
        ] { assert_eq!(shows(pattern, slot), expected, "{pattern} {slot}"); }
    }

    #[test]
    fn an_element_is_called_by_the_item_that_it_shows() {
        let [one, two] = [&["i2".to_owned()][..], &["i2".to_owned(), "i3".to_owned()]];
        for (pattern, items, own, expected) in [
            ("columns/3", two, "column-1", Some("i2.card")), ("columns/3", two, "column-2-icon-disc", Some("i3.icon-disc")), ("columns/3", two, "column-2-icon", Some("i3.icon")), ("columns/3", two, "column-3", None),
            ("text/label-detail", two, "label-1", Some("i2.label")), ("sequence/steps-v", two, "marker-2", Some("i3.number")), ("sequence/steps-h", two, "step-2-number", Some("i3.number")),
            ("sequence/steps-h", two, "connector-1", Some("i2.to.i3")), ("sequence/steps-h", two, "connector-2", None), ("sequence/steps-v", two, "line-1", Some("i2.to.i3")), ("text/label-detail", two, "line-1", None),
            // One number with a text beside it, a picture on the left, and what has the same name in every arrangement.
            ("split/1-1", one, "left-value", Some("i2.value")), ("split/1-1", one, "right", Some("support")), ("split/1-1", &[], "left", Some("primary")), ("split/1-1", &[], "left-caption", Some("primary-caption")),
            ("compound/kpi-chart", two, "chart", Some("primary")), ("compare/table-full", &[], "table", Some("primary")), ("split/2-1", two, "primary-caption", None), ("columns/3", two, "message", None), ("columns/3", two, "title", None),
            ("focus/full", two, "primary.i2.text", None), ("focus/full", two, "primary-4f0c2a9b1e-7", None),
        ] { assert_eq!(Candidate::new(pattern, None, Vec::new()).of(items).called(own).as_deref(), expected, "{pattern} {own}"); }
    }
}
