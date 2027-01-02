//! Pattern composition: places typed blocks in layout-pattern slots resolved inside design-token
//! frames, so composed slides share one spacing, type and color system. Text is measured at token
//! sizes and never shrunk to fit; undersized slots and overflow fail with the pattern fallback.
use crate::{
    composition::{CompositionBlock, CompositionSpec, CompositionStyle, PatternChoice},
    composition_fit::{Body, Heights},
    composition_rhythm::{text_format, Look},
    composition_stage::Foot,
    design::{SlideLayout, Theme},
    design_tokens::{DesignTokens, Setting},
    layout_patterns::{Frame, PlacedSlot, ResolveOptions, Traits},
    model::{Deck, Element, Placeholder, PlaceholderKind, TextAlign, TextFormat, VerticalAlign, valid_text},
    parts::{PartData, PartFit, PartLayout, PartSpec},
    preset_stages::NUMBER_FIRST,
    rich_text::{RichParagraph, RichRun, RunStyle},
    Error, Result,
};
use std::collections::{BTreeMap, BTreeSet};

/// Elements and managed parts of one composed slide, before parts are registered.
pub(crate) struct Built {
    pub elements: Vec<Element>,
    pub parts: Vec<(String, PartSpec)>,
    /// Size up to which the text of the parts may grow. `None` leaves them as their presets draw them.
    pub part_text: Option<f64>,
    /// The size that the text of a part does not exceed whose boxes choose it from the room they have.
    pub box_text: f64,
    /// Layout the slide belongs on; `None` keeps the one it has.
    pub layout_id: Option<String>,
    /// Page color of a slide that carries its own design.
    pub background: Option<String>,
    /// Whether the slide leaves out the shapes of its layout and its master, though others of the deck show them.
    pub hide_master: bool,
    /// Pictures that say nothing a reader has to know: icons beside a label that names what they show, and a photo without a description.
    pub decorative: Vec<String>,
}

/// Slide furniture drawn around the pattern body.
pub(crate) struct Chrome<'a> {
    pub title: &'a str,
    pub footer: &'a str,
    /// The slide and its place in the deck, where its number is shown.
    pub number: Option<(&'a str, usize)>,
    /// Layouts of the deck: with the current preset templates a slide fills their placeholders.
    pub layouts: &'a [SlideLayout],
}

/// Language tag for proofing and line breaking, chosen from the script of the text.
pub(crate) fn language(text: &str) -> &'static str {
    if text.chars().any(|character| matches!(character, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7af}')) { return "ko-KR"; }
    if text.chars().any(|character| matches!(character, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{323af}')) { return "ja-JP"; }
    "en-US"
}

pub(crate) fn run(text: &str, bold: Option<bool>) -> RichRun {
    RichRun { text: text.into(), style: RunStyle { bold, language: Some(language(text).into()), ..Default::default() }, field: None }
}

/// One paragraph per line of plain text, each run tagged with its language.
pub(crate) fn lines(text: &str) -> Vec<RichParagraph> {
    text.split('\n').map(|line| RichParagraph { runs: vec![run(line.trim_end_matches('\r'), None)], ..Default::default() }).collect()
}

pub(crate) fn tagged(paragraphs: &[RichParagraph]) -> Result<Vec<RichParagraph>> {
    crate::rich_text::validate_paragraphs(paragraphs)?;
    let mut paragraphs = paragraphs.to_vec();
    for run in paragraphs.iter_mut().flat_map(|paragraph| paragraph.runs.iter_mut()) {
        if run.field.is_some() { return Err(Error::Unsupported("composition text cannot contain dynamic fields; use refresh_fields or set_design_field after composing".into())); }
        if run.style.language.is_none() { run.style.language = Some(language(&run.text).into()); }
    }
    Ok(paragraphs)
}

fn text(id: String, frame: [f64; 4], paragraphs: Vec<RichParagraph>, look: Look) -> Result<Element> {
    crate::rich_text::validate_paragraphs(&paragraphs)?;
    let [x, y, width, height] = frame;
    Ok(Element::Text { id, x, y, width, height, text: crate::rich_text::plain_text(&paragraphs), font_size: look.size, color: look.color.into(), bold: look.bold, format: text_format(paragraphs, look), visual: None })
}

/// Language-tagged text box in the theme's minor font, for furniture outside pattern slots.
pub(crate) fn caption_text(id: String, frame: [f64; 4], value: &str, size: f64, color: &str, bold: bool, align: TextAlign) -> Result<Element> {
    let paragraphs = lines(value);
    crate::rich_text::validate_paragraphs(&paragraphs)?;
    let [x, y, width, height] = frame;
    let format = TextFormat { alignment: align, vertical: VerticalAlign::Middle, font_family: Some("@minor".into()), paragraphs, ..Default::default() };
    Ok(Element::Text { id, x, y, width, height, text: crate::rich_text::plain_text(&format.paragraphs), font_size: size, color: color.into(), bold, format, visual: None })
}

pub(crate) fn required(value: &str, limit: usize, what: &str) -> Result<()> {
    valid_text(value, limit)?;
    if value.trim().is_empty() { return Err(Error::Invalid(format!("{what} requires text"))); }
    Ok(())
}

/// The size of what explains the layers beside a table. Their names, which the text of the table is as large as, are a little larger.
const PAIRED: f64 = 16.0;

/// Text size of a table that stands beside a layer diagram: that of the names of the layers.
fn paired_table_size(blocks: &BTreeMap<String, CompositionBlock>, placed: &[PlacedSlot], tokens: &DesignTokens, theme: &Theme) -> Result<Option<f64>> {
    if !blocks.values().any(|block| matches!(block, CompositionBlock::Table { .. })) { return Ok(None); }
    for slot in placed {
        let Some(block @ CompositionBlock::Part { spec, .. }) = blocks.get(&slot.id) else { continue };
        if spec.preset != "layer/balanced" { continue; }
        let PartData::Items { items, .. } = &spec.data else { continue };
        let spec = part(block, slot.frame, theme, f64::INFINITY)?;
        let rendered = crate::parts::with_look((&tokens.card).into(), || crate::parts::beside_text(Some(PAIRED.min(tokens.type_scale.body)), || crate::parts::create_with_theme("paired-table", &spec, theme)))?;
        let sizes = crate::model::element_list(std::slice::from_ref(&rendered)).into_iter().filter_map(|element| match element {
            Element::Text { text, font_size, .. } | Element::Shape { text, font_size, .. } if items.iter().any(|item| item.label == *text) => Some(*font_size),
            _ => None,
        });
        if let Some(size) = sizes.reduce(f64::min) { return Ok(Some(size)); }
    }
    Ok(None)
}

/// The managed part of a block in its frame. `text` is the size of the running text of the slide, above which no text of a diagram goes.
pub(crate) fn part(block: &CompositionBlock, frame: [f64; 4], theme: &Theme, text: f64) -> Result<PartSpec> {
    let (mut spec, explicit_show_title) = match block {
        CompositionBlock::Steps { items } => (PartSpec { version: 1, preset: "list-horizontal/labeled".into(), title: String::new(), subtitle: String::new(), data: PartData::Items { items: items.clone(), center: String::new() }, layout: None }, None),
        CompositionBlock::Comparison { rows, columns, cells, corner_label } => (PartSpec { version: 1, preset: "matrix/balanced".into(), title: String::new(), subtitle: String::new(), data: PartData::Matrix { rows: rows.clone(), columns: columns.clone(), cells: cells.clone(), corner_label: corner_label.clone() }, layout: None }, None),
        CompositionBlock::Graph { input } => {
            let graph = crate::graphs::layout_graph_on(input, &crate::graphs::Stage { frame: Some([frame[2], frame[3]]), band: !input.title.trim().is_empty(), text, theme, known: true })?;
            (PartSpec { version: 1, preset: "diagram/custom".into(), title: graph.title.clone(), subtitle: graph.subtitle.clone(), data: PartData::Diagram { graph }, layout: None }, None)
        }
        CompositionBlock::Part { spec, show_title } => {
            if spec.layout.is_some() { return Err(Error::Invalid("composition supplies part layout; omit explicit part coordinates".into())); }
            (spec.clone(), *show_title)
        }
        other => return Err(Error::Invalid(format!("{} is not a managed part block", other.kind_name()))),
    };
    let [x, y, width, height] = frame;
    let show_title = crate::composition::resolve_part_show_title(explicit_show_title, &spec)?;
    spec.layout = Some(PartLayout { x, y, width, height, show_title, fit: PartFit::Stretch });
    let advice = crate::parts::aspect::fit_in(&crate::parts::aspect::profile(&spec)?, width, height);
    if advice["fit"] == "contain" { if let Some(layout) = spec.layout.as_mut() { layout.fit = PartFit::Contain; } }
    Ok(spec)
}

pub(crate) fn advice(fallback: Option<&str>) -> String {
    fallback.map_or_else(|| "split the content or choose another pattern".into(), |pattern| format!("use fallback pattern {pattern}, split the content or choose another pattern"))
}

pub(crate) fn overflow(elements: &[String], fallback: Option<&str>) -> Error {
    Error::Invalid(format!("composition text overflows {} at design-token sizes; shorten the text, {}; font sizes are not reduced", elements.join(", "), advice(fallback)))
}

/// The first text that an error of `overflow` is about.
pub(crate) fn overflowing(error: &Error) -> Option<&str> {
    let Error::Invalid(message) = error else { return None; };
    message.strip_prefix("composition text overflows ")?.split_once(" at design-token sizes")?.0.split(", ").next()
}

fn frame_of(frame: Frame) -> [f64; 4] { [frame.x, frame.y, frame.width, frame.height] }

fn infer_count(choice: &PatternChoice, traits: &Traits, slots: &BTreeMap<String, CompositionBlock>, body: Frame, tokens: &DesignTokens) -> Option<usize> {
    let Some([minimum, maximum, default]) = traits.count else { return choice.count };
    if choice.count.is_some() { return choice.count; }
    let provided: BTreeSet<&str> = slots.keys().map(String::as_str).collect();
    for count in minimum..=maximum {
        let options = ResolveOptions { mirror: choice.mirror, message_band: choice.message_band, lead: choice.lead, note: choice.note, count: Some(count), ..Default::default() };
        let Ok(placed) = crate::layout_patterns::placement(&choice.id, tokens.canvas, Some(body), Some(tokens.gaps), &options) else { continue };
        let content: BTreeSet<&str> = placed.iter().filter(|slot| slot.kind != "marker" && (!slot.optional || provided.contains(slot.id.as_str()))).map(|slot| slot.id.as_str()).collect();
        if content == provided { return Some(count); }
    }
    Some(default)
}

/// The title above the body of a content slide: a placeholder, so that it names the slide in the outline and for a screen reader. Somebody else's
/// template would put its own formatting on a placeholder, so there it stays a text box, and so it does in a deck with the first templates.
fn heading(tokens: &DesignTokens, theme: &Theme, id: &str, title: &str, layout: Option<&SlideLayout>) -> Result<Element> {
    let look = Look { size: tokens.type_scale.title, color: tokens.colors.ink, bold: true, major: true, align: TextAlign::Left, vertical: VerticalAlign::Top };
    let mut element = text(format!("{id}-title"), frame_of(tokens.frames.title), lines(title), look)?;
    let placeholder = Placeholder { kind: PlaceholderKind::Title, index: 0 };
    let template = layout.filter(|_| tokens.setting == Setting::Second && tokens.source.starts_with("preset:"))
        .and_then(|layout| layout.elements.iter().find(|template| matches!(template, Element::Text { format, .. } if format.placeholder.as_ref() == Some(&placeholder))));
    if let Some(template) = template { element = filled(template, format!("{id}-title"), lines(title))?; }
    else if let Element::Text { format, .. } = &mut element { if matches!(tokens.setting, Setting::Second | Setting::Plain) { format.placeholder = Some(placeholder); } }
    crate::line_ends::pause(&mut element, theme)?;
    Ok(element)
}

/// A placeholder of the layout with these words, in the place and look the layout gives it.
fn filled(template: &Element, name: String, paragraphs: Vec<RichParagraph>) -> Result<Element> {
    crate::rich_text::validate_paragraphs(&paragraphs)?;
    let mut element = template.clone();
    if let Element::Text { id, text, format, .. } = &mut element {
        *id = name;
        *text = crate::rich_text::plain_text(&paragraphs);
        // Words that say nothing else are an open text: it leaves its look to the layout in the file too.
        format.paragraphs = if crate::rich_text::bare(&paragraphs) { Vec::new() } else { paragraphs };
        format.inherit_layout = true;
    }
    Ok(element)
}

/// Gives a source line that is too long for its row the smallest size of the design, and one that is still too long a second line, for which its frame reaches further `up`
/// or down.
pub(crate) fn fitted(mut line: Element, minimum: f64, up: bool, theme: &Theme) -> Result<Element> {
    let fits = |line: &Element| crate::layout::first_overflow(std::slice::from_ref(line), theme).map(|found| found.is_none());
    if fits(&line)? { return Ok(line); }
    if let Element::Text { text, font_size, format, .. } = &mut line {
        // What fills a placeholder keeps the size of its layout beside that of its words.
        if minimum < *font_size && format.inherit_layout {
            format.paragraphs = lines(text);
            for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) { run.style.font_size = Some(minimum); }
        } else { *font_size = font_size.min(minimum); }
    }
    if fits(&line)? { return Ok(line); }
    if let Element::Text { y, width, height, format, .. } = &mut line {
        let more = ((2.0 * crate::rich_text::open_line(minimum)).ceil() - format.padded(*width, *height)[3]).max(0.0);
        if up { *y -= more; }
        *height += more;
        format.inherit_layout = false;
    }
    Ok(line)
}

/// The footer and the slide number. They fill the placeholders of the layout, those of the preset or some that were set up in the deck;
/// without them, or for a component profile that has frames of its own, they stand on the footer line of the design tokens. A source line stands there
/// too beside a footer that was set up in the deck, which says the same on all slides.
fn furniture(tokens: &DesignTokens, theme: &Theme, id: &str, chrome: &Chrome<'_>, layout: Option<&SlideLayout>, foot: Option<Foot>) -> Result<Vec<Element>> {
    let ready = |kind| layout.and_then(|layout| crate::fields::furniture(&layout.elements, kind))
        .filter(|template| match tokens.setting { Setting::Second => tokens.source.starts_with("preset:") || !crate::fields::from_preset(template), Setting::Plain => true, _ => false });
    // Beside a picture that is drawn on the slide they end with the words, and not where the layout has them.
    let offered = |kind| ready(kind).filter(|_| foot.is_none());
    let caption = Look { size: tokens.type_scale.caption, color: foot.map_or(tokens.colors.muted, |foot| foot.color), bold: false, major: false, align: TextAlign::Left, vertical: VerticalAlign::Middle };
    let mut elements = Vec::new();
    let [mut x, y, mut whole, height] = frame_of(tokens.frames.footer);
    if let Some(foot) = foot { (x, whole) = (foot.left, foot.width); }
    let mut width = whole;
    // Whoever takes the number out of a layout of our designs wants none on its slides.
    let removed = tokens.setting == Setting::Second && tokens.source.starts_with("preset:") && layout.is_some() && ready(PlaceholderKind::SlideNumber).is_none();
    let number = match chrome.number.filter(|_| !removed) {
        Some((slide, number)) => Some(if let Some(template) = offered(PlaceholderKind::SlideNumber) {
            // The source line ends before a number that stands behind it in its row.
            let (_, left, top, across, tall) = template.bounds();
            if top < y + height && y < top + tall {
                if left > x + whole / 2.0 { width = whole.min(left - 16.0 - x); }
                // One in front of it moves its beginning.
                else if (left - x).abs() < 1.0 { let taken = across + NUMBER_FIRST[1] * crate::design_tokens::scale(tokens.canvas); x += taken; width -= taken; }
            }
            let mut element = crate::fields::instantiate(template, &format!("slide:{slide}"), number);
            if let Element::Text { id: name, format, .. } = &mut element { *name = format!("{id}-page"); format.inherit_layout = true; }
            element
        } else {
            let numbered = foot.is_some_and(|foot| foot.numbered);
            let [size, gap] = if numbered { NUMBER_FIRST } else { [96.0, 16.0] }.map(|value| (value * crate::design_tokens::scale(tokens.canvas)).round());
            width -= size + gap;
            let left = if numbered { x } else { x + width + gap };
            if numbered { x += size + gap; }
            let paragraphs = vec![crate::fields::slide_number(&format!("slide:{slide}"), &format!("{id}-page"), &number.to_string())];
            // The briefing profile sets its source line smaller than 16, which is too small for a number that people look for.
            let mut element = text(format!("{id}-page"), [left, y, size, height], paragraphs, Look { size: caption.size.max(16.0), align: if numbered { TextAlign::Left } else { TextAlign::Right }, ..caption })?;
            if let Element::Text { format, .. } = &mut element { format.placeholder = Some(Placeholder { kind: PlaceholderKind::SlideNumber, index: crate::preset_stages::NUMBER }); }
            element
        }),
        None => None,
    };
    match offered(PlaceholderKind::Footer).filter(|template| chrome.footer.is_empty() || crate::fields::from_preset(template)) {
        // Words that somebody put into the footer of the layout belong on a slide that brings none of its own.
        Some(template) => {
            let words = match template { Element::Text { text, .. } if chrome.footer.is_empty() => text.as_str(), _ => chrome.footer };
            if !words.is_empty() { elements.push(fitted(filled(template, format!("{id}-footer"), lines(words))?, tokens.type_scale.minimum, true, theme)?); }
        }
        None if !chrome.footer.is_empty() => {
            let footer = text(format!("{id}-footer"), [x, y, width, height], lines(chrome.footer), caption)?;
            elements.push(fitted(footer, tokens.type_scale.minimum, true, theme)?);
        }
        None => {}
    }
    elements.extend(number);
    Ok(elements)
}

/// Builds the slide content for a pattern composition and verifies that every text frame fits.
pub(crate) fn build(tokens: &DesignTokens, theme: &Theme, id: &str, chrome: &Chrome<'_>, choice: &PatternChoice, slots: &BTreeMap<String, CompositionBlock>) -> Result<Built> {
    build_with(tokens, theme, id, chrome, choice, slots, &SPARE)
}

/// The same, where only these steps of `SPARE` give room to a table that has none.
pub(crate) fn build_with(tokens: &DesignTokens, theme: &Theme, id: &str, chrome: &Chrome<'_>, choice: &PatternChoice, slots: &BTreeMap<String, CompositionBlock>, spare: &[Spare]) -> Result<Built> {
    let once = |give: Give| build_once(tokens, theme, id, chrome, choice, slots, give);
    let refused = match once(Give::default()) { Err(error) => error, built => return built };
    let lanes = choice.id == "sequence/swimlane";
    let narrow = lanes && crate::design_tokens::scale(tokens.canvas) > 1.0;
    let tables = slots.values().any(|block| matches!(block, CompositionBlock::Table { .. }));
    let steps: Vec<Spare> = std::iter::once(Spare::default()).chain(spare.iter().filter(|_| tables).map(|step| Spare { quiet: step.quiet && choice.lead, ..*step })).collect();
    let (usual, last) = steps.split_at(steps.len().min(2));
    let mut ways = vec![Give::default()];
    for steps in [usual, last] {
        for small_names in 0..=if lanes { crate::composition_blocks::NAMES } else { 0 } {
            for (spare, narrow_names) in steps.iter().flat_map(|spare| [(*spare, false), (*spare, narrow)]) {
                let give = Give { narrow_names, spare, small_names };
                if !ways.contains(&give) { ways.push(give); }
            }
        }
    }
    ways.into_iter().skip(1).find_map(|give| once(give).ok()).ok_or(refused)
}

/// What a slide gives up for the room of its table.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Spare {
    /// The bold names, and columns that are as wide as their content asks.
    pub dense: bool,
    /// The size of the line above the table, which gets that of the cells.
    pub quiet: bool,
    /// The size of captions: the cells have the smallest one that a slide may have.
    pub least: bool,
}

/// The steps in which it does so. Only the first one is there for a table beside the names of lanes before these get smaller.
pub(crate) const SPARE: [Spare; 4] = [Spare { dense: true, quiet: false, least: false }, Spare { dense: false, quiet: true, least: false }, Spare { dense: true, quiet: true, least: false }, Spare { dense: true, quiet: true, least: true }];

/// What a slide gives up that has no room otherwise: on a larger page the wider column with the names of its lanes, the first of the steps of its table, and after
/// both the usual size of the names of its lanes, step by step. The other steps of the table are the last.
#[derive(Clone, Copy, Default, PartialEq)]
struct Give { narrow_names: bool, spare: Spare, small_names: usize }

fn build_once(tokens: &DesignTokens, theme: &Theme, id: &str, chrome: &Chrome<'_>, choice: &PatternChoice, slots: &BTreeMap<String, CompositionBlock>, give: Give) -> Result<Built> {
    required(chrome.title, 120, "a pattern composition title")?;
    valid_text(chrome.footer, 200)?;
    if slots.len() > 32 { return Err(Error::Limit("pattern composition accepts at most 32 slots".into())); }
    let traits = crate::layout_patterns::traits(&choice.id)?;
    let kind = crate::composition_stage::kind(&choice.id);
    // The picture of a slide that opens, divides or closes the deck is part of its design, and no slot of the pattern has it.
    let (picture, slots) = match slots.get("picture").filter(|block| kind.is_some() || matches!(block, CompositionBlock::Picture { .. })) {
        Some(_) if kind.is_none() => return Err(crate::stage_picture::misplaced("picture")),
        Some(_) if tokens.setting == Setting::First => return Err(Error::Unsupported("the design of this presentation is from a version without pictures on such slides; apply its design preset again".into())),
        Some(block) if !matches!(block, CompositionBlock::Picture { .. }) => return Err(Error::Invalid(format!("slot picture takes a picture block; a {} block is none", block.kind_name()))),
        Some(block) => { let mut others = slots.clone(); others.remove("picture"); (Some(block), std::borrow::Cow::Owned(others)) }
        None => (None, std::borrow::Cow::Borrowed(slots)),
    };
    let slots = &*slots;
    let body = if traits.full_page { tokens.frames.full_page } else { tokens.frames.body };
    let options = ResolveOptions { mirror: choice.mirror, message_band: choice.message_band, lead: choice.lead, note: choice.note, count: infer_count(choice, &traits, slots, body, tokens), narrow_names: give.narrow_names, ..Default::default() };
    let placed = crate::layout_patterns::placement(&choice.id, tokens.canvas, Some(body), Some(tokens.gaps), &options)?;
    let mut blocks = slots.clone();
    if traits.full_page && placed.iter().any(|slot| slot.id == "title") && !blocks.contains_key("title") {
        blocks.insert("title".into(), CompositionBlock::Statement { text: chrome.title.into() });
    }
    let names = || placed.iter().filter(|slot| slot.kind != "marker").map(|slot| slot.id.as_str()).collect::<Vec<_>>().join(", ");
    for key in blocks.keys() {
        match placed.iter().find(|slot| &slot.id == key) {
            None => return Err(Error::Invalid(format!("{} has no slot {key}; its slots are {}", choice.id, names()))),
            Some(slot) if slot.kind == "marker" => return Err(Error::Invalid(format!("{key} is a marker slot; arrows, numbers and axes are drawn automatically"))),
            _ => {}
        }
    }
    let quoted = blocks.values().find_map(|block| match block { CompositionBlock::Quote { attribution, .. } if !attribution.trim().is_empty() => Some(attribution.clone()), _ => None });
    let mut attribution_slot = false;
    if placed.iter().any(|slot| slot.id == "attribution") {
        match (blocks.contains_key("attribution"), quoted) {
            (true, Some(_)) => return Err(Error::Invalid("quote attribution is given twice; use the quote attribution or the attribution slot".into())),
            (false, Some(attribution)) => { blocks.insert("attribution".into(), CompositionBlock::Label { text: attribution }); attribution_slot = true; }
            _ => {}
        }
    }
    let missing: Vec<&str> = placed.iter().filter(|slot| slot.kind != "marker" && !slot.optional && !blocks.contains_key(&slot.id)).map(|slot| slot.id.as_str()).collect();
    if !missing.is_empty() { return Err(Error::Invalid(format!("{} requires slots {}; markers are drawn automatically", choice.id, missing.join(", ")))); }
    for slot in &placed {
        let Some(block) = blocks.get(&slot.id) else { continue };
        if !block.content().iter().any(|content| slot.accepts.contains(content)) {
            return Err(Error::Invalid(format!("slot {} is a {} slot accepting {}; a {} block provides {}", slot.id, slot.kind, slot.accepts.join(", "), block.kind_name(), block.content().join(", "))));
        }
    }
    // The widths are settled here. Whether a slot is tall enough shows only when its content has been measured.
    let least = |slot: &PlacedSlot| if tokens.setting != Setting::First && blocks.get(&slot.id).is_some_and(crate::composition_cards::keywords) { slot.min[0].min(crate::composition_cards::TILE_WIDTH) } else { slot.min[0] };
    let issues: Vec<String> = placed.iter().filter(|slot| slot.frame[2] + 8.0 < least(slot) && (!slot.optional || blocks.contains_key(&slot.id))).map(|slot| format!("{} is {}px wide but a {} slot needs {}px", slot.id, slot.frame[2], slot.kind, slot.min[0])).collect();
    if !issues.is_empty() { return Err(Error::Invalid(format!("{} does not fit the design body ({}); {}", choice.id, issues.join("; "), advice(traits.fallback)))); }
    let paired = paired_table_size(&blocks, &placed, tokens, theme)?;
    if let Some(picture) = picture { blocks.insert("picture".into(), picture.clone()); }
    let staged = match kind.filter(|_| tokens.setting != Setting::First) {
        Some(kind) => crate::composition_stage::compose(kind, Default::default(), tokens, theme, id, chrome, &blocks, placed, traits.fallback)?,
        None => crate::composition_stage::Staged { layout_id: tokens.layout_id.clone(), rest: placed, ..Default::default() },
    };
    let layout = staged.layout_id.as_ref().and_then(|id| chrome.layouts.iter().find(|layout| &layout.id == id));
    let mut elements = staged.elements;
    if elements.is_empty() && !traits.full_page { elements.push(heading(tokens, theme, id, chrome.title, layout)?); }
    // A deck with the first templates keeps its opening, section and closing slides as they were.
    let heights = match kind { None => Heights::Settled, Some(_) if tokens.setting == Setting::First => Heights::Given, Some(_) => Heights::Row };
    let (mut parts, mut decorative) = (Vec::new(), staged.decorative);
    if !staged.rest.is_empty() {
        let body = Body { tokens, theme, id, choice, options: &options, frame: frame_of(body), blocks: &blocks, slots: &staged.rest, heights, fallback: traits.fallback, paired, attributed: attribution_slot, spare: give.spare, small_names: give.small_names };
        let (composed, declared) = crate::graphs::with_decorative_pictures(|| body.compose());
        let (drawn, managed) = composed?;
        // Ways to set the slide that were given up have noted their icons as well, under the same IDs.
        decorative.extend(declared.into_iter().filter(|id| drawn.iter().any(|element| element.bounds().0 == id)).collect::<BTreeSet<_>>());
        elements.extend(drawn);
        parts = managed;
    }
    // A cover or section slide has no number, and its stage has placed the footer.
    if !traits.full_page { elements.extend(furniture(tokens, theme, id, chrome, layout, staged.foot)?); }
    else if tokens.setting == Setting::First { elements.extend(furniture(tokens, theme, id, &Chrome { number: None, ..*chrome }, layout, None)?); }
    crate::stage_picture::settle(&mut elements, theme);
    let crowded = crate::layout::overflows(&elements, theme)?;
    if !crowded.is_empty() { return Err(overflow(&crowded, traits.fallback)); }
    // Diagrams of the briefing profile have sizes of their own that its slides are planned for, and the names in a layer diagram keep the size of
    // the table that repeats them.
    let part_text = (tokens.source != "component:technical_briefing" && paired.is_none()).then_some(tokens.type_scale.body);
    let box_text = if paired.is_some() { PAIRED.min(tokens.type_scale.body) } else { tokens.type_scale.body };
    // On a very large page a title or a number is larger than a frame can say.
    crate::canvas::say_in_words(&mut elements);
    Ok(Built { elements, parts, part_text, box_text, layout_id: staged.layout_id, background: staged.background, hide_master: staged.hide_master, decorative })
}

/// `compose_slide` in pattern mode: fills a new empty slide and registers its managed parts.
pub(crate) fn compose(deck: &mut Deck, parts: &mut Vec<crate::parts::state::PartInstance>, slide_id: &str, id: &str, spec: &CompositionSpec, choice: &PatternChoice, native_guard: &mut crate::parts::state::NativeRegenerationGuard<'_>) -> Result<bool> {
    if !spec.blocks.is_empty() { return Err(Error::Invalid("pattern compositions place content in slots; omit blocks".into())); }
    if !spec.subtitle.is_empty() { return Err(Error::Invalid("pattern compositions have no subtitle; use a text slot or message_band".into())); }
    if spec.style != CompositionStyle::default() { return Err(Error::Invalid("pattern compositions take sizes and colors from design tokens; omit style".into())); }
    let index = deck.slides.iter().position(|slide| slide.id == slide_id).ok_or_else(|| Error::Invalid("composition slide not found".into()))?;
    let had = crate::composition::cleared(deck, index, native_guard)?;
    let mut tokens = crate::design_tokens::resolve_profile(deck, spec.component_profile)?;
    if let Some(plain) = tokens.fallback(deck).filter(|_| spec.component_profile.is_none()) {
        let (mut changed, mut added) = (deck.clone(), parts.clone());
        if set(&mut changed, &mut added, index, id, spec, choice, &tokens, native_guard).is_ok() {
            (*deck, *parts) = (changed, added);
            crate::composition::complete(deck, index, had, spec)?;
            return Ok(false);
        }
        tokens = plain;
    }
    set(deck, parts, index, id, spec, choice, &tokens, native_guard)?;
    crate::composition::complete(deck, index, had, spec)?;
    Ok(tokens.setting == Setting::Foreign && spec.component_profile.is_none())
}

/// Sets the empty slide at `index` with these tokens.
#[allow(clippy::too_many_arguments)]
fn set(deck: &mut Deck, parts: &mut Vec<crate::parts::state::PartInstance>, index: usize, id: &str, spec: &CompositionSpec, choice: &PatternChoice, tokens: &DesignTokens, native_guard: &mut crate::parts::state::NativeRegenerationGuard<'_>) -> Result<()> {
    let slide_id = deck.slides[index].id.clone();
    let layout_id = tokens.layout_id.clone().or_else(|| deck.slides[index].layout_id.clone());
    let theme = deck.design.as_ref().map_or_else(Theme::default, |design| crate::design::layout_theme(design, layout_id.as_deref()).clone());
    let numbered = spec.page_number.unwrap_or(matches!(tokens.setting, Setting::Second | Setting::Plain));
    let chrome = Chrome { title: &spec.title, footer: &spec.footer, number: numbered.then_some((&slide_id, index + 1)), layouts: deck.design.as_ref().map_or(&[], |design| &design.layouts) };
    let built = build(tokens, &theme, id, &chrome, choice, &spec.slots)?;
    deck.slides[index].title = spec.title.clone();
    place(deck, parts, index, built, layout_id, tokens, &theme, native_guard)
}

/// Puts what `build` has made on the slide at `index`, which has nothing on it, registers the parts, measures the slide as it then is and describes it (`guided::describe`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn place(deck: &mut Deck, parts: &mut Vec<crate::parts::state::PartInstance>, index: usize, built: Built, layout_id: Option<String>, tokens: &DesignTokens, theme: &Theme, native_guard: &mut crate::parts::state::NativeRegenerationGuard<'_>) -> Result<()> {
    let slide = &mut deck.slides[index];
    let slide_id = slide.id.clone();
    slide.layout_id = built.layout_id.or(layout_id);
    if tokens.master_graphics { slide.inherit_background = true; }
    if let Some(background) = built.background { slide.background = background; slide.inherit_background = false; }
    // A composed section slide has the accent color as page color and keeps it when its elements are removed. The marks of a content slide
    // have the same color, so the next content on that slide gets the paper back.
    else if tokens.setting == Setting::Plain && slide.background == "@accent1" { slide.background = "@lt1".into(); }
    else if !tokens.master_graphics { crate::composition::readable_page(slide, deck.design.as_ref()); }
    slide.hide_master_graphics = built.hide_master || !tokens.master_graphics;
    slide.elements = built.elements;
    crate::parts::state::declare_decoration(&mut slide.review, &built.decorative);
    for (part_id, part) in built.parts {
        let text = if crate::parts::sizes_itself(&part) { Some(built.box_text) } else { built.part_text };
        crate::parts::state::change_with_text(deck, parts, &slide_id, &part_id, &part, false, text, native_guard)?;
        crate::composition_fit::follow_part(&mut deck.slides[index].elements, &part_id, theme)?;
    }
    // Only this slide is measured, so the others stay where they are while the deck is copied.
    let slides = std::mem::take(&mut deck.slides);
    let measured = Deck { slides: vec![slides[index].clone()], ..deck.clone() };
    deck.slides = slides;
    let report = crate::layout::measure_layout(&measured)?;
    if let Some(measurement) = report.measurements.iter().find(|measurement| measurement.slide_id == slide_id && measurement.overflow) {
        return Err(Error::Invalid(format!("composition text overflows {}: reduce content or split the slide; font sizes are not reduced", measurement.element_id)));
    }
    crate::guided::describe(&mut deck.slides[index], parts, native_guard.record_language);
    Ok(())
}
