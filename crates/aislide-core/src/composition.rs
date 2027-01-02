use crate::{graphs::GraphIcon, model::{Deck, Element, PlaceholderKind, valid_color, valid_text}, parts::{PartData, PartItem, PartLayout, PartSpec}, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompositionSpec {
    pub title: String,
    #[serde(default)] pub subtitle: String,
    #[serde(default)] pub footer: String,
    #[serde(default)] pub style: CompositionStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub component_profile: Option<crate::design_tokens::ComponentProfile>,
    #[serde(default)] pub blocks: Vec<CompositionBlock>,
    /// Layout pattern whose slots receive `slots`; frames, sizes and colors then come from design tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pattern: Option<PatternChoice>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")] pub slots: BTreeMap<String, CompositionBlock>,
    /// Whether the slide shows its number. Unset, slides of the current preset templates and of a deck without a design do; a cover or a section slide never does.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub page_number: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternChoice {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub count: Option<usize>,
    #[serde(default)] pub mirror: bool,
    #[serde(default)] pub message_band: bool,
    /// Adds a `lead-message` slot directly under the title for the claim or conclusion that should be read first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub lead: bool,
    /// Adds a `note` slot below everything else, as the slides of a report have it.
    #[serde(skip)] pub(crate) note: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    /// The picture fills its slot when it loses little that way, else it is shown whole.
    #[default] Auto,
    Contain, Cover,
}

/// Where the picture of a slide stands that opens, divides or closes a deck.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PicturePlace {
    /// Beside the words.
    Half,
    /// Over the whole page, with the words on it.
    Full,
    /// Above the words, from margin to margin.
    Band,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CompositionStyle {
    pub title_size: f64,
    pub body_size: f64,
    pub footer_size: f64,
    pub padding: f64,
    pub card_fill: String,
    pub accent: String,
}

impl Default for CompositionStyle {
    fn default() -> Self { Self { title_size: 40.0, body_size: 24.0, footer_size: 14.0, padding: 24.0, card_fill: "@lt2".into(), accent: "@accent1".into() } }
}

/// One card: a label, its explanation and an icon that says at a glance what the card is about. The steps of a sequence are cards as well.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardItem {
    pub label: String,
    #[serde(default)] pub detail: String,
    /// Pattern mode only.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub icon: Option<GraphIcon>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CompositionBlock {
    Cards { items: Vec<CardItem>, #[serde(default)] columns: Option<usize> },
    Callout { text: String },
    Text { paragraphs: Vec<crate::rich_text::RichParagraph> },
    Emphasis { paragraphs: Vec<crate::rich_text::RichParagraph>, #[serde(default)] emphasis: crate::design_tokens::EmphasisSpec },
    Steps { items: Vec<PartItem> },
    Comparison { rows: Vec<String>, columns: Vec<String>, cells: Vec<Vec<String>>, #[serde(default)] corner_label: String },
    Graph { input: crate::graphs::GraphLayoutInput },
    Part { spec: PartSpec, #[serde(default, skip_serializing_if = "Option::is_none")] show_title: Option<bool> },
    Statement { text: String },
    Quote { text: String, #[serde(default)] attribution: String },
    Metric { value: String, label: String, #[serde(default)] detail: String, #[serde(default, skip_serializing_if = "Option::is_none")] icon: Option<GraphIcon> },
    Label { text: String },
    /// `caption` stands below the picture, in any slot that takes one.
    Image { base64: String, mime_type: String, alt: String, #[serde(default)] fit: ImageFit, #[serde(default)] caption: String },
    /// The picture of a slide that opens, divides or closes the deck, for the slot `picture` of the patterns that make one. It fills the frame that the
    /// design has for it, and an empty `alt` says that it is there for the mood alone.
    Picture {
        base64: String, mime_type: String,
        #[serde(default)] alt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] arrangement: Option<PicturePlace>,
        /// The point that stays in view where the picture is cut to its frame, in parts of its width and its height.
        #[serde(default, skip_serializing_if = "Option::is_none")] focus: Option<[f64; 2]>,
    },
    Table {
        rows: Vec<Vec<String>>,
        /// The column that the table is about, counted from 0. The first column names the rows and cannot be it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        highlight: Option<usize>,
    },
    Chart { chart: crate::report::ReportChart },
}

impl CompositionBlock {
    pub(crate) fn kind_name(&self) -> &'static str {
        match self {
            Self::Cards { .. } => "cards", Self::Callout { .. } => "callout", Self::Text { .. } => "text", Self::Emphasis { .. } => "emphasis", Self::Steps { .. } => "steps",
            Self::Comparison { .. } => "comparison", Self::Graph { .. } => "graph", Self::Part { .. } => "part", Self::Statement { .. } => "statement",
            Self::Quote { .. } => "quote", Self::Metric { .. } => "metric", Self::Label { .. } => "label", Self::Image { .. } => "image", Self::Picture { .. } => "picture",
            Self::Table { .. } => "table", Self::Chart { .. } => "chart",
        }
    }

    /// Content types matched against a layout-pattern slot's `accepts` list.
    pub(crate) fn content(&self) -> &'static [&'static str] {
        match self {
            Self::Cards { .. } if crate::composition_cards::keywords(self) => &["card", "short_label"],
            Self::Cards { .. } => &["card"],
            Self::Callout { .. } => &["callout", "message"],
            Self::Text { .. } => &["text", "rich_text", "list"],
            Self::Emphasis { .. } => &["text", "rich_text", "callout", "message", "caption"],
            Self::Steps { .. } | Self::Comparison { .. } | Self::Part { .. } => &["part"],
            Self::Graph { .. } => &["graph", "diagram", "part"],
            Self::Statement { .. } => &["statement", "title"],
            Self::Quote { .. } => &["quote"],
            Self::Metric { .. } => &["metric", "card"],
            Self::Label { .. } => &["label", "heading", "caption", "short_label"],
            Self::Image { .. } => &["image", "screenshot"],
            Self::Picture { .. } => &["picture"],
            Self::Table { .. } => &["table"],
            Self::Chart { .. } => &["chart"],
        }
    }

    fn diagram(&self) -> bool {
        matches!(self, Self::Graph { .. }) || matches!(self, Self::Part { spec, .. } if matches!(spec.data, PartData::Diagram { .. }))
    }
}

pub(crate) fn resolve_part_show_title(explicit: Option<bool>, part: &PartSpec) -> Result<bool> {
    if explicit == Some(true) && part.title.trim().is_empty() {
        return Err(Error::Invalid(crate::parts::TITLE_BAND_MESSAGE.into()));
    }
    Ok(explicit.unwrap_or(!part.title.trim().is_empty()))
}

impl CompositionSpec {
    /// Managed diagram element IDs this composition creates, for graph diagnostics.
    pub(crate) fn diagram_ids(&self, id: &str) -> Vec<String> {
        if self.pattern.is_some() { return self.slots.iter().filter(|(_, block)| block.diagram()).map(|(slot, _)| format!("{id}-{slot}")).collect(); }
        self.blocks.iter().enumerate().filter(|(_, block)| block.diagram()).map(|(index, _)| format!("{id}-b{index}")).collect()
    }
}

fn text(id: &str, value: &str, frame: [f64; 4], size: f64, font: &str) -> Result<Element> {
    Ok(serde_json::from_value(json!({"type":"text","id":id,"x":frame[0],"y":frame[1],"width":frame[2],"height":frame[3],"text":value,"font_size":size,"bold":false,"color":"@dk1","format":{"font_family":font}}))?)
}

fn card(id: &str, item: &CardItem, frame: [f64; 4], style: &CompositionStyle) -> Result<Element> {
    valid_text(&item.label, 80)?; valid_text(&item.detail, 400)?;
    if item.icon.is_some() { return Err(Error::Invalid("icons on cards require a pattern; set spec.pattern and place the cards in its slots".into())); }
    let mut paragraphs = Vec::new();
    if !item.label.is_empty() { paragraphs.push(json!({"runs":[{"text":item.label,"style":{"bold":true}}],"space_after":{"kind":"points","value":800}})); }
    if !item.detail.is_empty() { paragraphs.push(json!({"runs":[{"text":item.detail}]})); }
    let paragraphs = serde_json::from_value::<Vec<crate::rich_text::RichParagraph>>(json!(paragraphs))?;
    crate::rich_text::validate_paragraphs(&paragraphs)?;
    let padding = style.padding;
    Ok(serde_json::from_value(json!({"type":"shape","id":id,"x":frame[0],"y":frame[1],"width":frame[2],"height":frame[3],"preset":"rect","fill":style.card_fill,"stroke":style.accent,"stroke_width":1,"text":crate::rich_text::plain_text(&paragraphs),"font_size":style.body_size,"bold":false,"color":"@dk1","format":{"font_family":"@minor","padding":{"left":padding,"right":padding,"top":padding,"bottom":padding},"paragraphs":paragraphs}}))?)
}

/// `fields::emptied`, with a message for a slide that has content.
pub(crate) fn emptied(slide: &mut crate::model::Slide, design: Option<&crate::design::Design>) -> Result<Vec<Element>> {
    crate::fields::emptied(slide, design).map_err(|content| {
        let more = content.len().saturating_sub(5);
        let names = content.into_iter().take(5).chain((more > 0).then(|| format!("{more} more"))).collect::<Vec<_>>().join(", ");
        Error::Conflict(format!("a page is composed on an empty slide, and existing content is never replaced: slide {} holds {names}; take off what is not needed with remove_elements, or insert another slide", slide.id))
    })
}

/// Clears the slide that is composed, and answers with what `complete` puts back. A slide with content is refused, also with something that only the file of an opened deck has.
pub(crate) fn cleared(deck: &mut Deck, index: usize, native_guard: &mut crate::parts::state::NativeRegenerationGuard<'_>) -> Result<Vec<Element>> {
    let Deck { slides, design, .. } = deck;
    let slide = &mut slides[index];
    let had = emptied(slide, design.as_ref())?;
    if let Some(unseen) = native_guard.unseen_on(slide)? {
        return Err(Error::Unsupported(format!("a page is composed on an empty slide: slide {} holds {unseen}, which AISlide cannot show and keeps in the PPTX; insert another slide", slide.id)));
    }
    Ok(had)
}

/// Puts back on the slide what `cleared` has taken off, unless the composition has brought its own or leaves it no place. A pattern stands on a slide like the others of the
/// deck, so that one has what is switched on for the deck in any case. Only the footer and the number of a cover or a section slide are up to the slide.
pub(crate) fn complete(deck: &mut Deck, index: usize, mut had: Vec<Element>, spec: &CompositionSpec) -> Result<()> {
    let whole = spec.pattern.as_ref().map(|choice| crate::layout_patterns::traits(&choice.id).is_ok_and(|traits| traits.full_page));
    let asked = |element: &Element| crate::fields::special(element).is_some_and(|placeholder| placeholder.kind != PlaceholderKind::SlideNumber || spec.page_number != Some(false));
    let usual = |template: &Element| if crate::fields::special(template).is_some_and(|placeholder| placeholder.kind == PlaceholderKind::Date) { whole.is_some() } else { whole == Some(false) };
    had.retain(asked);
    let shown = crate::fields::shown(deck);
    crate::fields::complete(deck, index..index + 1, &had, |layout, template| asked(template) && usual(template) && crate::fields::given(&shown, layout, template), false)
}

/// A warning about a slide on which the pattern has the plain arrangement, as `report_design` gives one for a report.
pub(crate) fn plain_notice(page_index: usize, deck: &Deck) -> crate::export_static::RenderWarning {
    let message = format!("slide_id {} has the plain arrangement, in the colors and fonts of this presentation but without the artwork of its layouts, because these are not those of a design preset on a page of {} x {} px, or were changed so that a text has no place in them; compare it with the other slides in a preview", deck.slides[page_index].id, crate::canvas::USUAL.0, crate::canvas::USUAL.1);
    crate::export_static::RenderWarning { code: "DESIGN_ARRANGEMENT_PLAIN".into(), page_index, element_id: String::new(), element_ids: Vec::new(), scope: None, message }
}

/// Gives a slide without the artwork of its layout a page in the light color of its theme, if its texts are easier to read there than on the background that it has.
pub(crate) fn readable_page(slide: &mut crate::model::Slide, design: Option<&crate::design::Design>) {
    let theme = crate::design::slide_theme(slide, design);
    let contrast = |ground: &str| ["@dk1", "@dk2"].into_iter().filter_map(|ink| crate::design::contrast(ink, ground, theme)).fold(f64::INFINITY, f64::min);
    let present = contrast(crate::design::slide_background(slide, design));
    if present < 4.5 && present < contrast("@lt1") { (slide.background, slide.inherit_background) = ("@lt1".into(), false); }
}

/// Fills an empty slide. The answer is whether it has the plain arrangement for want of the layouts of a design.
pub(crate) fn compose(deck: &mut Deck, parts: &mut Vec<crate::parts::state::PartInstance>, slide_id: &str, id: &str, spec: &CompositionSpec, native_guard: &mut crate::parts::state::NativeRegenerationGuard<'_>) -> Result<bool> {
    if id.is_empty() || id.len() > 24 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')) { return Err(Error::Invalid("composition ID requires 1-24 ASCII letters, digits, underscores or hyphens".into())); }
    if let Some(pattern) = &spec.pattern { return crate::composition_pattern::compose(deck, parts, slide_id, id, spec, pattern, native_guard); }
    if spec.component_profile.is_some() { return Err(Error::Invalid("component_profile requires pattern mode; block mode uses its explicit style".into())); }
    if !spec.slots.is_empty() { return Err(Error::Invalid("composition slots require a pattern; set spec.pattern or use blocks".into())); }
    if spec.page_number == Some(true) { return Err(Error::Invalid("page_number requires pattern mode; block mode draws no slide number".into())); }
    if spec.blocks.is_empty() || spec.blocks.len() > 3 { return Err(Error::Limit("composition requires 1-3 blocks".into())); }
    valid_text(&spec.title, 120)?; valid_text(&spec.subtitle, 160)?; valid_text(&spec.footer, 200)?;
    let style = &spec.style;
    for (name, value, minimum, maximum) in [("title_size", style.title_size, 24.0, 64.0), ("body_size", style.body_size, 16.0, 40.0), ("footer_size", style.footer_size, 10.0, 24.0), ("padding", style.padding, 8.0, 64.0)] {
        if !value.is_finite() || !(minimum..=maximum).contains(&value) { return Err(Error::Invalid(format!("composition {name} must be in {minimum}..{maximum}"))); }
    }
    valid_color(&style.card_fill)?; valid_color(&style.accent)?;
    let index = deck.slides.iter().position(|slide| slide.id == slide_id).ok_or_else(|| Error::Invalid("composition slide not found".into()))?;
    let had = cleared(deck, index, native_guard)?;
    let width = deck.width as f64; let height = deck.height as f64;
    let margin = 48.0; let gutter = 24.0; let body_width = width - margin * 2.0;
    let title_height = style.title_size * 1.5;
    let mut top = margin + title_height + 16.0;
    let mut elements = vec![text(&format!("{id}-title"), &spec.title, [margin, margin, body_width, title_height], style.title_size, "@major")?];
    if !spec.subtitle.is_empty() {
        let subtitle_height = style.body_size * 1.5;
        elements.push(text(&format!("{id}-subtitle"), &spec.subtitle, [margin, top, body_width, subtitle_height], style.body_size, "@minor")?);
        top += subtitle_height + 16.0;
    }
    let footer_height = if spec.footer.is_empty() { 0.0 } else { style.footer_size * 1.6 + 16.0 };
    let bottom = height - margin - footer_height;
    let block_height = (bottom - top - gutter * (spec.blocks.len() - 1) as f64) / spec.blocks.len() as f64;
    if body_width < 200.0 || block_height < 80.0 { return Err(Error::Invalid("composition content area is too small; use fewer blocks or a larger canvas".into())); }
    if !spec.footer.is_empty() { elements.push(text(&format!("{id}-footer"), &spec.footer, [margin, height - margin - style.footer_size * 1.6, body_width, style.footer_size * 1.6], style.footer_size, "@minor")?); }
    let mut managed = Vec::new();
    for (block_index, block) in spec.blocks.iter().enumerate() {
        let block_id = format!("{id}-b{block_index}");
        let frame = [margin, top + block_index as f64 * (block_height + gutter), body_width, block_height];
        let (part, explicit_show_title) = match block {
            CompositionBlock::Cards { items, columns } => {
                if items.is_empty() || items.len() > 6 { return Err(Error::Limit("composition cards require 1-6 items".into())); }
                let columns = columns.unwrap_or(items.len().min(3));
                if !(1..=3).contains(&columns) || columns > items.len() { return Err(Error::Invalid("composition cards require 1-3 columns, not more than the item count".into())); }
                let rows = items.len().div_ceil(columns);
                let card_width = (frame[2] - gutter * (columns - 1) as f64) / columns as f64;
                let card_height = (frame[3] - gutter * (rows - 1) as f64) / rows as f64;
                for (item_index, item) in items.iter().enumerate() {
                    elements.push(card(&format!("{block_id}-c{item_index}"), item, [frame[0] + (item_index % columns) as f64 * (card_width + gutter), frame[1] + (item_index / columns) as f64 * (card_height + gutter), card_width, card_height], style)?);
                }
                (None, None)
            }
            CompositionBlock::Callout { text: value } => {
                elements.push(card(&block_id, &CardItem { detail: value.clone(), ..Default::default() }, frame, style)?);
                (None, None)
            }
            CompositionBlock::Text { paragraphs } => {
                elements.push(crate::rich_text::replace_paragraphs(text(&block_id, "", frame, style.body_size, "@minor")?, paragraphs.clone())?);
                (None, None)
            }
            CompositionBlock::Steps { items } => (Some(PartSpec { version: 1, preset: "list-horizontal/labeled".into(), title: String::new(), subtitle: String::new(), data: PartData::Items { items: items.clone(), center: String::new() }, layout: None }), None),
            CompositionBlock::Comparison { rows, columns, cells, corner_label } => (Some(PartSpec { version: 1, preset: "matrix/balanced".into(), title: String::new(), subtitle: String::new(), data: PartData::Matrix { rows: rows.clone(), columns: columns.clone(), cells: cells.clone(), corner_label: corner_label.clone() }, layout: None }), None),
            CompositionBlock::Graph { input } => {
                let fallback = crate::design::Theme::default();
                // The slide names no layout once it is composed.
                let theme = deck.design.as_ref().map_or(&fallback, |design| crate::design::layout_theme(design, None));
                let graph = crate::graphs::layout_graph_on(input, &crate::graphs::Stage { frame: Some([frame[2], frame[3]]), band: !input.title.trim().is_empty(), text: style.body_size, theme, known: true })?;
                (Some(PartSpec { version: 1, preset: "diagram/custom".into(), title: graph.title.clone(), subtitle: graph.subtitle.clone(), data: PartData::Diagram { graph }, layout: None }), None)
            }
            CompositionBlock::Part { spec: part, show_title } => {
                if part.layout.is_some() { return Err(Error::Invalid("composition supplies part layout; omit explicit part coordinates".into())); }
                (Some(part.clone()), *show_title)
            }
            other => return Err(Error::Invalid(format!("{} blocks require a pattern; set spec.pattern and place blocks in slots", other.kind_name()))),
        };
        if let Some(mut part) = part {
            let show_title = resolve_part_show_title(explicit_show_title, &part)?;
            part.layout = Some(PartLayout { x: frame[0], y: frame[1], width: frame[2], height: frame[3], show_title, fit: crate::parts::PartFit::Stretch });
            managed.push((block_id, part));
        }
    }
    deck.slides[index].title = spec.title.clone();
    deck.slides[index].layout_id = None;
    deck.slides[index].hide_master_graphics = true;
    deck.slides[index].elements = elements;
    readable_page(&mut deck.slides[index], deck.design.as_ref());
    for (part_id, part) in managed {
        let text_up_to = crate::parts::state::beside(&part, || Some(style.body_size));
        crate::parts::state::change_with_text(deck, parts, slide_id, &part_id, &part, false, text_up_to, native_guard)?;
    }
    let mut measured = deck.clone(); measured.slides = vec![deck.slides[index].clone()];
    let report = crate::layout::measure_layout(&measured)?;
    if let Some(measurement) = report.measurements.iter().find(|measurement| measurement.slide_id == slide_id && measurement.overflow) {
        return Err(Error::Invalid(format!("composition text overflows {}: reduce content or split the slide; font sizes are not reduced", measurement.element_id)));
    }
    crate::guided::describe(&mut deck.slides[index], parts, native_guard.record_language);
    complete(deck, index, had, spec)?;
    Ok(false)
}