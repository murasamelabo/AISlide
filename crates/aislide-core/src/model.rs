use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub version: u32,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub slides: Vec<Slide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<crate::design::Design>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embedded_fonts: Vec<crate::fonts::EmbeddedFont>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auxiliary_design: Option<AuxiliaryDesign>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuxiliaryMaster {
    pub name: String,
    pub background: String,
    pub theme: crate::design::Theme,
    pub elements: Vec<Element>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuxiliaryDesign {
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_master: Option<AuxiliaryMaster>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handout_master: Option<AuxiliaryMaster>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slide {
    pub id: String,
    pub title: String,
    pub background: String,
    pub elements: Vec<Element>,
    pub notes: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes_paragraphs: Vec<crate::rich_text::RichParagraph>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inherit_background: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_master_graphics: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<crate::review::SlideReview>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Element {
    Text { id: String, x: f64, y: f64, width: f64, height: f64, text: String, font_size: f64, color: String, bold: bool, #[serde(default, skip_serializing_if = "TextFormat::is_default")] format: TextFormat, #[serde(default, skip_serializing_if = "Option::is_none")] visual: Option<crate::visual::VisualStyle> },
    Rect { id: String, x: f64, y: f64, width: f64, height: f64, fill: String, #[serde(default, skip_serializing_if = "Option::is_none")] visual: Option<crate::visual::VisualStyle> },
    Polygon { id: String, x: f64, y: f64, width: f64, height: f64, points: Vec<[f64; 2]>, fill: String, stroke: String, stroke_width: f64, #[serde(default, skip_serializing_if = "Option::is_none")] visual: Option<crate::visual::VisualStyle> },
    Shape { id: String, x: f64, y: f64, width: f64, height: f64, preset: String, fill: String, stroke: String, stroke_width: f64, #[serde(default)] rotation: f64, text: String, font_size: f64, color: String, bold: bool, #[serde(default)] format: TextFormat, #[serde(default, skip_serializing_if = "Option::is_none")] visual: Option<crate::visual::VisualStyle> },
    Table { id: String, x: f64, y: f64, width: f64, height: f64, rows: Vec<Vec<String>>, font_size: f64, #[serde(default, skip_serializing_if = "crate::table_format::TableFormat::is_default")] format: crate::table_format::TableFormat },
    Chart { id: String, x: f64, y: f64, width: f64, height: f64, kind: ChartKind, categories: Vec<String>, series: Vec<ChartSeries>, #[serde(default, skip_serializing_if = "ChartOptions::says_nothing")] options: ChartOptions },
    Picture { id: String, x: f64, y: f64, width: f64, height: f64, base64: String, mime_type: String, alt: String, #[serde(default)] crop: Crop, #[serde(default, skip_serializing_if = "Option::is_none")] visual: Option<crate::visual::VisualStyle>, #[serde(default, skip_serializing_if = "Option::is_none")] svg: Option<String> },
    Connector { id: String, x: f64, y: f64, width: f64, height: f64, color: String, stroke_width: f64, arrow: bool, #[serde(default)] flip_v: bool, #[serde(default)] start: Option<Connection>, #[serde(default)] end: Option<Connection>, #[serde(default, skip_serializing_if = "Option::is_none")] routing: Option<ConnectorRouting>, #[serde(default, skip_serializing_if = "Option::is_none")] visual: Option<crate::visual::VisualStyle> },
    Group { id: String, x: f64, y: f64, width: f64, height: f64, view_width: f64, view_height: f64, children: Vec<Element>, #[serde(default, skip_serializing_if = "Option::is_none")] visual: Option<crate::visual::VisualStyle> },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign { #[default] Left, Center, Right, Justify }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalAlign { #[default] Top, Middle, Bottom }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bullet { #[default] None, Bullet, Numbered }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceholderKind { Title, Body, Subtitle, Footer, Date, SlideNumber,
    /// The place of a picture. Only a layout has one, as a text without words.
    Picture,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placeholder { pub kind: PlaceholderKind, pub index: u32 }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextPadding { pub left: f64, pub right: f64, pub top: f64, pub bottom: f64 }
impl TextPadding {
    pub fn validate(&self, width: f64, height: f64) -> Result<()> {
        if [self.left, self.right, self.top, self.bottom].iter().any(|value| !value.is_finite() || !(0.0..=4096.0).contains(value))
            || self.left + self.right >= width || self.top + self.bottom >= height {
            return Err(Error::Invalid("text padding must be finite and nonnegative and leave a positive content area".into()));
        }
        Ok(())
    }

    pub(crate) fn scale(&mut self, horizontal: f64, vertical: f64) {
        self.left *= horizontal; self.right *= horizontal; self.top *= vertical; self.bottom *= vertical;
    }
}

// AISlide padding is measured from the shape frame, while DrawingML bodyPr insets are measured from the preset geometry's own text
// rectangle (`preset_shapes`). Returns that rectangle's distances from the frame, None for anything but a shape. Left and right are those
// of a reader: a flip mirrors the form of a shape and never its text, so both sides of a shape that is mirrored once change places.
pub(crate) fn preset_text_inset(element: &Element) -> Option<TextPadding> {
    let Element::Shape { preset, width, height, visual, .. } = element else { return None; };
    // Custom connection sites are written as custGeom whose text rectangle is the whole frame.
    if visual.as_ref().is_some_and(|style| !style.connection_sites.is_empty()) { return Some(TextPadding::default()); }
    // The versions before knew the text rectangle of these presets alone, and did not think of flips.
    let earlier = crate::preset_shapes::earlier();
    if earlier && !matches!(preset.as_str(), "rect" | "roundRect" | "ellipse" | "diamond" | "can" | "cloud") { return None; }
    // The frame as the file holds it, in whole EMU. A file is written from the frame of the model and read back with the frame in whole
    // EMU, and both must find the same rectangle: its distances are rounded to whole EMU, and near half an EMU the two frames would round
    // them apart. A circle of 42.796875px lost an EMU of its zero padding that way and came back with a negative inset.
    let (width, height) = ((*width * 9525.0).round() / 9525.0, (*height * 9525.0).round() / 9525.0);
    let (adjustments, mirrored) = visual.as_ref().map_or((&[][..], false), |style| (&style.adjustments[..], style.flip_h != style.flip_v));
    let [left, top, right, bottom] = crate::preset_shapes::text_insets(preset, width, height, adjustments)?;
    let (left, right) = if mirrored && !earlier { (right, left) } else { (left, right) };
    Some(TextPadding { left, right, top, bottom })
}

// DrawingML insets for an explicit frame-relative padding; negative values are valid OOXML coordinates.
// Both sides are rounded to whole EMU so writing and reading back reproduce the padding exactly.
pub(crate) fn drawing_text_insets(element: &Element) -> Option<TextPadding> {
    let (Element::Text { format, .. } | Element::Shape { format, .. }) = element else { return None; };
    let padding = format.padding.clone()?;
    let Some(inset) = preset_text_inset(element) else { return Some(padding); };
    let shift = |value: f64, inset: f64| ((value * 9525.0).round() - (inset * 9525.0).round()) / 9525.0;
    Some(TextPadding { left: shift(padding.left, inset.left), right: shift(padding.right, inset.right), top: shift(padding.top, inset.top), bottom: shift(padding.bottom, inset.bottom) })
}

pub(crate) fn frame_text_padding(element: &Element, insets: &TextPadding) -> Option<TextPadding> {
    let inset = preset_text_inset(element)?;
    let shift = |value: f64, inset: f64| ((value * 9525.0).round() + (inset * 9525.0).round()) / 9525.0;
    Some(TextPadding { left: shift(insets.left, inset.left), right: shift(insets.right, inset.right), top: shift(insets.top, inset.top), bottom: shift(insets.bottom, inset.bottom) })
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextFormat {
    pub italic: bool, pub underline: bool, pub alignment: TextAlign, pub vertical: VerticalAlign, pub bullet: Bullet,
    pub font_family: Option<String>, pub hyperlink: Option<String>, pub placeholder: Option<Placeholder>, pub inherit_layout: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<TextPadding>,
    /// The scale with which PowerPoint fitted the text into its frame. The sizes of the text are those without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autofit: Option<crate::autofit::Autofit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::rich_text::deserialize_paragraphs")]
    pub paragraphs: Vec<crate::rich_text::RichParagraph>,
}
impl TextFormat {
    pub fn is_default(&self) -> bool { self == &Self::default() }
    /// The area inside the padding, or a whole frame of this size without one. `Element::content_frame` also knows the form of a shape.
    pub(crate) fn padded(&self, width: f64, height: f64) -> [f64; 4] {
        let Some(padding) = &self.padding else { return [0.0, 0.0, width, height]; };
        [padding.left, padding.top, width - padding.left - padding.right, height - padding.top - padding.bottom]
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Crop { pub left: f64, pub top: f64, pub right: f64, pub bottom: f64 }

impl Crop {
    pub(crate) fn validate(&self) -> Result<()> {
        if [self.left, self.right, self.top, self.bottom].iter().any(|value| !value.is_finite() || !(0.0..1.0).contains(value)) || self.left + self.right >= 1.0 || self.top + self.bottom >= 1.0 {
            return Err(Error::Invalid("image crop must retain positive area".into()));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection { pub element_id: String, pub site: u32 }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectorRouting {
    pub points: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub custom: bool,
    #[serde(default)] pub start_arrow: bool,
    #[serde(default)] pub dashed: bool,
}

pub(crate) struct ConnectorPreset {
    pub name: &'static str,
    pub adjustments: Vec<(&'static str, f64)>,
    pub flip_h: bool,
    pub flip_v: bool,
    pub zero_width: bool,
    pub zero_height: bool,
}

impl ConnectorRouting {
    pub(crate) fn native_preset(&self) -> Option<ConnectorPreset> {
        if self.custom { return None; }
        let start = self.points.first()?;
        let end = self.points.last()?;
        let flip_h = start[0] > end[0];
        let flip_v = start[1] > end[1];
        let points: Vec<_> = self.points.iter().map(|point| [if flip_h { 1.0 - point[0] } else { point[0] }, if flip_v { 1.0 - point[1] } else { point[1] }]).collect();
        let end = points.last()?;
        if points[0] != [0.0, 0.0] || *end == [0.0, 0.0] || end.iter().any(|value| *value != 0.0 && *value != 1.0) { return None; }
        let (name, adjustments) = match points.as_slice() {
            [_, _] => ("straightConnector1", vec![]),
            [_, corner, end] if *end == [1.0, 1.0] && *corner == [1.0, 0.0] => ("bentConnector2", vec![]),
            [_, corner, end] if *end == [1.0, 1.0] && *corner == [0.0, 1.0] => ("bentConnector3", vec![("adj1", 0.0)]),
            [_, first, second, end] if *end == [1.0, 1.0] && first[0] == second[0] && first[1] == 0.0 && second[1] == 1.0 => ("bentConnector3", vec![("adj1", first[0] * 100000.0)]),
            [_, first, second, end] if *end == [1.0, 1.0] && first[1] == second[1] && first[0] == 0.0 && second[0] == 1.0 => ("bentConnector4", vec![("adj1", 0.0), ("adj2", first[1] * 100000.0)]),
            _ => return None,
        };
        if adjustments.iter().any(|(_, value)| !value.is_finite() || !(0.0..=100000.0).contains(value) || (value.round() - value).abs() > 1e-6) { return None; }
        Some(ConnectorPreset { name, adjustments, flip_h, flip_v, zero_width: end[0] == 0.0, zero_height: end[1] == 0.0 })
    }
}

#[path = "chart_format.rs"]
pub mod chart_format;
pub use chart_format::{ChartOptions, ChartAxis, Trendline, ErrorBars};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind { Column, Bar, Line, Pie, Doughnut, Area, Scatter, StackedColumn, StackedBar, PercentStackedColumn, PercentStackedBar, Combo, Bubble, Radar, RadarFilled, Column3d, Bar3d, Pie3d, Funnel, Waterfall, Histogram, BoxWhisker, Treemap, Sunburst }
impl ChartKind {
    pub fn is_extended(self) -> bool { matches!(self, Self::Funnel | Self::Waterfall | Self::Histogram | Self::BoxWhisker | Self::Treemap | Self::Sunburst) }
    pub fn is_bar(self) -> bool { matches!(self, Self::Column | Self::Bar | Self::StackedColumn | Self::StackedBar | Self::PercentStackedColumn | Self::PercentStackedBar | Self::Column3d | Self::Bar3d) }
    pub fn is_horizontal(self) -> bool { matches!(self, Self::Bar | Self::StackedBar | Self::PercentStackedBar | Self::Bar3d) }
    pub fn is_percent(self) -> bool { matches!(self, Self::PercentStackedColumn | Self::PercentStackedBar) }
    pub fn is_polar(self) -> bool { matches!(self, Self::Pie | Self::Doughnut | Self::Pie3d) }
    pub fn is_xy(self) -> bool { matches!(self, Self::Scatter | Self::Bubble) }
    pub fn is_3d(self) -> bool { matches!(self, Self::Column3d | Self::Bar3d | Self::Pie3d) }
    pub fn is_radar(self) -> bool { matches!(self, Self::Radar | Self::RadarFilled) }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChartSeries {
    pub name: String, pub values: Vec<f64>,
    /// Six hexadecimal digits or a theme slot. Left out, a new chart takes the next theme accent (`chart_style::fill_colors`); a document always holds one.
    #[serde(default, skip_serializing_if = "String::is_empty")] pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub kind: Option<ChartKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub axis: Option<ChartAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub bubble_sizes: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub trendline: Option<Trendline>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub error_bars: Option<ErrorBars>,
}

impl Element {
    /// Left, top, width and height of the area for the text in the frame, as a reader of the text sees it. A shape without a padding has its
    /// text in the text rectangle of its form, as the file says it and PowerPoint draws it.
    pub(crate) fn content_frame(&self) -> [f64; 4] { self.content_frame_in(false) }

    /// The same for an element in groups that mirror it an odd number of times: its form is mirrored once more than it says itself.
    pub(crate) fn content_frame_in(&self, mirrored: bool) -> [f64; 4] {
        let (_, _, _, width, height) = self.bounds();
        let (Self::Text { format, .. } | Self::Shape { format, .. }) = self else { return [0.0, 0.0, width, height]; };
        let inset = preset_text_inset(self).unwrap_or_default();
        let [left, top, content_width, content_height] = if format.padding.is_some() || !matches!(self, Self::Shape { .. }) { format.padded(width, height) }
            else { [inset.left, inset.top, (width - inset.left - inset.right).max(1.0), (height - inset.top - inset.bottom).max(1.0)] };
        [if mirrored { left + inset.right - inset.left } else { left }, top, content_width, content_height]
    }

    pub fn bounds(&self) -> (&str, f64, f64, f64, f64) {
        match self {
            Self::Text { id, x, y, width, height, .. }
            | Self::Rect { id, x, y, width, height, .. }
            | Self::Polygon { id, x, y, width, height, .. }
            | Self::Shape { id, x, y, width, height, .. }
            | Self::Table { id, x, y, width, height, .. }
            | Self::Chart { id, x, y, width, height, .. }
            | Self::Picture { id, x, y, width, height, .. }
            | Self::Connector { id, x, y, width, height, .. }
            | Self::Group { id, x, y, width, height, .. } => (id, *x, *y, *width, *height),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Issue {
    pub severity: String,
    pub code: String,
    pub message: String,
}

pub fn valid_text(value: &str, limit: usize) -> Result<()> {
    if value.chars().count() > limit {
        return Err(Error::Limit(format!("text exceeds {limit} characters")));
    }
    if value.chars().any(|character| !matches!(character, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')) {
        return Err(Error::Invalid("character not permitted in XML 1.0".into()));
    }
    Ok(())
}

pub fn valid_color(value: &str) -> Result<()> {
    if value.strip_prefix('@').is_some_and(|key| crate::design::COLOR_KEYS.contains(&key)) { return Ok(()); }
    if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Error::Invalid("color must be six hexadecimal digits".into()));
    }
    Ok(())
}

pub fn validate_deck(deck: &Deck) -> Result<()> {
    validate_deck_inner(deck, false)
}

pub(crate) fn validate_deck_structure(deck: &Deck, allow_over_image_budget: bool) -> Result<()> {
    validate_deck_inner(deck, allow_over_image_budget)
}

fn validate_deck_inner(deck: &Deck, allow_over_image_budget: bool) -> Result<()> {
    crate::fonts::validate(&deck.embedded_fonts)?;
    crate::preflight::check_deck(deck, crate::limits::CapacityProfile::Large, allow_over_image_budget)?;
    if deck.version != 1 {
        return Err(Error::Unsupported("expected scene version 1".into()));
    }
    crate::canvas::validate_size(deck.width, deck.height)?;
    valid_text(&deck.title, 120)?;
    if let Some(design) = &deck.design { crate::design::validate_design_on_canvas(design, deck.width, deck.height)?; }
    let mut slide_ids = BTreeSet::new();
    let mut total = 0;
    let mut image_bytes = 0;
    if let Some(auxiliary) = &deck.auxiliary_design {
        crate::canvas::validate_size(auxiliary.width, auxiliary.height)?;
        for master in [&auxiliary.notes_master, &auxiliary.handout_master].into_iter().flatten() {
            valid_text(&master.name, 100)?; valid_color(&master.background)?;
            crate::design::validate_theme(&master.theme)?;
            validate_elements(&master.elements, (f64::from(auxiliary.width), f64::from(auxiliary.height)), 0, &mut BTreeSet::new(), &mut total, &mut image_bytes)?;
            if element_list(&master.elements).iter().any(|element| matches!(element, Element::Text { format, .. } if format.inherit_layout)) { return Err(Error::Invalid("auxiliary masters cannot inherit slide layouts".into())); }
        }
    }
    for slide in &deck.slides {
        valid_text(&slide.id, 80)?;
        valid_text(&slide.title, 120)?;
        valid_text(&slide.notes, 8000)?;
        crate::rich_text::validate_paragraphs_with_limit(&slide.notes_paragraphs, 8000)?;
        crate::rich_text::validate_unbroken(&slide.notes_paragraphs, "speaker notes")?;
        if !slide.notes_paragraphs.is_empty() && crate::rich_text::plain_text(&slide.notes_paragraphs) != slide.notes { return Err(Error::Unsupported("rich notes require an atomic plain text and paragraph update".into())); }
        valid_color(&slide.background)?;
        if let Some(id) = &slide.layout_id { if !deck.design.as_ref().is_some_and(|design| design.layouts.iter().any(|layout| &layout.id == id)) { return Err(Error::Invalid("slide refers to an unknown layout".into())); } }
        if slide.id.is_empty() || !slide_ids.insert(&slide.id) {
            return Err(Error::Invalid(if slide.id.is_empty() { "a slide has no ID; give every slide its own".into() } else { format!("duplicate slide ID: {}; give every slide its own", slide.id) }));
        }
        let mut ids = BTreeSet::new();
        validate_elements(&slide.elements, (f64::from(deck.width), f64::from(deck.height)), 0, &mut ids, &mut total, &mut image_bytes).map_err(|error| on_slide(error, slide))?;
        crate::design::validate_inheritance(slide, deck.design.as_ref())?;
        crate::review::validate_slide(slide)?;
    }
    Ok(())
}

/// The error of an element with the slide on which it stands.
fn on_slide(error: Error, slide: &Slide) -> Error {
    reword(error, |message| format!("slide {}{} {message}", slide.id, if message.starts_with("element ") { "," } else { ":" }))
}

/// `error` with its message changed, for a caller that knows what the check that raised it could not say.
pub(crate) fn reword(error: Error, change: impl FnOnce(String) -> String) -> Error {
    match error {
        Error::Invalid(message) => Error::Invalid(change(message)),
        Error::Unsupported(message) => Error::Unsupported(change(message)),
        Error::Limit(message) => Error::Limit(change(message)),
        other => other,
    }
}

pub(crate) fn validate_elements(elements: &[Element], canvas: (f64, f64), depth: usize, ids: &mut BTreeSet<String>, total: &mut usize, _image_bytes: &mut usize) -> Result<()> {
    crate::preflight::element_image_budget(elements, depth)?;
    validate_element_tree(elements, canvas, depth, ids, total)
}

fn validate_element_tree(elements: &[Element], canvas: (f64, f64), depth: usize, ids: &mut BTreeSet<String>, total: &mut usize) -> Result<()> {
    if depth > crate::limits::STANDARD.group_depth { return Err(Error::Limit("group nesting > 8".into())); }
    *total += elements.len();
    if elements.len() > crate::limits::STANDARD.elements_per_slide || *total > crate::limits::STANDARD.elements_total { return Err(Error::Limit("too many scene elements".into())); }
    for (index, element) in elements.iter().enumerate() { validate_element(element, elements, canvas, depth, ids, total).map_err(|error| named(error, element, index))?; }
    Ok(())
}

/// The error of an element, which is the one at `index` in its list, with its ID. The checks of an element know the value that breaks a rule and not whose
/// it is, and a request may hold hundreds of elements. The error of a child has its ID by the time it passes the group.
fn named(error: Error, element: &Element, index: usize) -> Error {
    reword(error, |message| match element.bounds().0 {
        _ if message.starts_with("element ") => message,
        "" => format!("element {} of its list: {message}", index + 1),
        id => format!("element {id}: {message}"),
    })
}

/// A slide with no elements but those that `kept` names, for a step that compares them with what becomes of them.
pub(crate) fn sketch(slide: &mut Slide, kept: impl Fn(&Element) -> bool) -> Slide {
    let elements = std::mem::take(&mut slide.elements);
    let sketch = Slide { elements: elements.iter().filter(|element| kept(element)).cloned().collect(), ..slide.clone() };
    slide.elements = elements;
    sketch
}

/// A deck with these slides in the design of `deck`.
pub(crate) fn sketched(deck: &Deck, slides: Vec<Slide>) -> Deck {
    Deck { version: deck.version, title: String::new(), width: deck.width, height: deck.height, slides, design: deck.design.clone(), embedded_fonts: Vec::new(), auxiliary_design: None }
}

/// Checks what the steps that complete an edit take for granted, because they measure texts: frames with a size, sizes that a text can be set in, and tables
/// with a grid. They run before the whole document is checked.
pub(crate) fn measurable(deck: &Deck) -> Result<()> {
    fn check(elements: &[Element], canvas: (f64, f64), depth: usize) -> Result<()> {
        let runs = |format: &TextFormat| format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).try_for_each(|run| run.style.validate());
        for (index, element) in elements.iter().enumerate() {
            let (_, x, y, width, height) = element.bounds();
            let sized = width > 0.0 && height > 0.0 && (x + y + width + height).is_finite();
            let sound = match element {
                _ if !sized => frame_problem([x, y, width, height], canvas, depth).map_or(Ok(()), |problem| Err(Error::Invalid(problem))),
                Element::Text { font_size, format, .. } | Element::Shape { font_size, format, .. } => font_size_check(*font_size).and_then(|()| runs(format)),
                Element::Table { rows, font_size, format, .. } => font_size_check(*font_size).and_then(|()| validate_rows(rows)).and_then(|()| format.cells.iter().try_for_each(|cell| {
                    if let Some(style) = &cell.style.text_style { style.validate()?; }
                    cell.style.text_format.as_ref().map_or(Ok(()), runs)
                })),
                Element::Group { view_width, view_height, children, .. } => check(children, (*view_width, *view_height), depth + 1),
                _ => Ok(()),
            };
            sound.map_err(|error| named(error, element, index))?;
        }
        Ok(())
    }
    let canvas = (f64::from(deck.width), f64::from(deck.height));
    for slide in &deck.slides { check(&slide.elements, canvas, 0).map_err(|error| on_slide(error, slide))?; }
    let Some(design) = &deck.design else { return Ok(()); };
    design.masters.iter().map(|master| &master.elements).chain(design.layouts.iter().map(|layout| &layout.elements)).try_for_each(|elements| check(elements, canvas, 0))
}

/// Why a frame does not lie on its canvas, with the values it was given and what to do; `None` when it does.
fn frame_problem([x, y, width, height]: [f64; 4], canvas: (f64, f64), depth: usize) -> Option<String> {
    if [x, y, width, height].iter().any(|value| !value.is_finite()) { return Some("invalid element geometry: x, y, width and height must be finite numbers".into()); }
    let number = |value: f64| (value * 100.0).round() / 100.0;
    let mut found = Vec::new();
    for (name, value) in [("x", x), ("y", y)] { if value < 0.0 { found.push(format!("{name} {} is below 0", number(value))); } }
    for (name, value) in [("width", width), ("height", height)] { if value <= 0.0 { found.push(format!("{name} {} is not above 0", number(value))); } }
    if x + width > canvas.0 + 0.01 { found.push(format!("x + width = {} is beyond the width {}", number(x + width), number(canvas.0))); }
    if y + height > canvas.1 + 0.01 { found.push(format!("y + height = {} is beyond the height {}", number(y + height), number(canvas.1))); }
    let area = if depth == 0 { "canvas" } else { "coordinate space of its group (view_width x view_height)" };
    (!found.is_empty()).then(|| format!("invalid element geometry: {}; an element needs a width and a height above 0 and must lie inside the {}x{} {area}, so move or resize it", found.join(", "), number(canvas.0), number(canvas.1)))
}

/// The sine and the cosine of an angle in degrees without their last digits, in which systems differ. A document holds numbers that were read
/// from its file, and is compared with the same numbers read again, maybe on another system.
pub(crate) fn direction(angle: f64) -> (f64, f64) {
    let (sine, cosine) = angle.to_radians().sin_cos();
    ((sine * 1e9).round() / 1e9, (cosine * 1e9).round() / 1e9)
}

/// The angle by which an element is turned, in degrees.
pub(crate) fn turn(element: &Element) -> f64 { match element { Element::Shape { rotation, .. } => *rotation, _ => element.visual().and_then(|style| style.rotation).unwrap_or(0.0) } }

/// The frame of an element that is stretched with the page or the group that it is in, by `scale` along the two sides of that. One that stands on its side
/// (`native::lies_on_side`) has its width along the height there. Measured the other way it would get longer or shorter than what is beside it, and
/// one at the edge would leave the page.
pub(crate) fn placed(element: &Element, scale: (f64, f64)) -> [f64; 4] {
    let (_, x, y, width, height) = element.bounds();
    if !crate::native::lies_on_side(turn(element), scale) { return [x * scale.0, y * scale.1, width * scale.0, height * scale.1]; }
    let (across, down) = (width * scale.1, height * scale.0);
    [(x + width / 2.0) * scale.0 - across / 2.0, (y + height / 2.0) * scale.1 - down / 2.0, across, down]
}

/// The upright box around an element as it is turned.
pub(crate) fn covered(element: &Element) -> [f64; 4] {
    let (_, x, y, width, height) = element.bounds();
    let angle = turn(element);
    if angle == 0.0 { return [x, y, width, height]; }
    let (sine, cosine) = direction(angle);
    let (across, down) = (width * cosine.abs() + height * sine.abs(), width * sine.abs() + height * cosine.abs());
    [x + (width - across) / 2.0, y + (height - down) / 2.0, across, down]
}

/// The frame of an element that stands on its side with its sides exchanged about the same middle, and `None` for any other element. A group is
/// measured by this frame: in a theme of Office that has objects turned by 70 to 130 degrees, their groups end exactly with it, and what the objects
/// cover reaches up to 38 pixels farther.
pub(crate) fn laid(element: &Element) -> Option<[f64; 4]> {
    let (_, x, y, width, height) = element.bounds();
    crate::native::on_its_side(turn(element)).then(|| [x + (width - height) / 2.0, y + (height - width) / 2.0, height, width])
}

/// Whether a turned element lies on the canvas although its frame, which stands upright, reaches over the edge: with what it covers, as a date does
/// that PowerPoint has turned at the side of a page, or with its frame laid on its side (`laid`). The first reading (`reading`) leaves a group with
/// such an object out, as the versions did that have it. A document of theirs lacks the group, and one that the file reads and the document lacks
/// is taken for removed.
fn turned_inside(element: &Element, canvas: (f64, f64)) -> bool {
    if crate::rich_text::earlier() { return false; }
    let (_, x, y, width, height) = element.bounds();
    let covered = covered(element);
    if covered == [x, y, width, height] || width <= 0.0 || height <= 0.0 { return false; }
    let inside = [Some(covered), laid(element)].into_iter().flatten()
        .any(|[left, top, across, down]| left >= -0.01 && top >= -0.01 && left + across <= canvas.0 + 0.01 && top + down <= canvas.1 + 0.01);
    if inside { crate::reading::touch(); }
    inside
}

/// Whether an element lies on a canvas as it stands, upright or turned.
pub(crate) fn lies_on(element: &Element, canvas: (f64, f64)) -> bool {
    let (_, x, y, width, height) = element.bounds();
    frame_problem([x, y, width, height], canvas, 0).is_none() || turned_inside(element, canvas)
}

/// Whether the connector `id` among `elements` can end at `connection`: at one of them that has this place for it.
pub(crate) fn connects(elements: &[Element], id: &str, connection: &Connection) -> bool {
    let target = elements.iter().find(|candidate| candidate.bounds().0 == connection.element_id);
    let sites = match target {
        Some(Element::Shape { visual: Some(style), .. }) if !style.connection_sites.is_empty() => style.connection_sites.len() as u32,
        Some(Element::Shape { preset, .. }) if preset == "ellipse" => 8,
        Some(Element::Shape { preset, .. }) if preset == "can" => 5,
        _ => 4,
    };
    connection.site < sites && connection.element_id != id && target.is_some_and(|candidate| matches!(candidate, Element::Rect { .. } | Element::Shape { .. } | Element::Text { .. } | Element::Picture { .. }))
}

fn validate_element(element: &Element, elements: &[Element], canvas: (f64, f64), depth: usize, ids: &mut BTreeSet<String>, total: &mut usize) -> Result<()> {
            let (id, x, y, width, height) = element.bounds();
            valid_text(id, 80)?;
            if id.is_empty() { return Err(Error::Invalid("the element has no ID; give every element of a slide its own".into())); }
            if !ids.insert(id.into()) { return Err(Error::Invalid("duplicate element ID; the elements of a slide, also those inside groups, need IDs of their own, so give this one another".into())); }
            if ids.len() > crate::limits::STANDARD.elements_per_slide { return Err(Error::Limit("too many scene elements".into())); }
            if let Some(problem) = frame_problem([x, y, width, height], canvas, depth).filter(|_| !turned_inside(element, canvas)) { return Err(Error::Invalid(problem)); }
            crate::visual::validate(element)?;
            match element {
                Element::Text { text, font_size, color, format, .. } | Element::Shape { text, font_size, color, format, .. } => {
                    valid_text(text, 4000)?;
                    if let Some(padding) = &format.padding { padding.validate(width, height)?; }
                    crate::rich_text::validate_element(element)?;
                    valid_color(color)?;
                    font_size_check(*font_size)?;
                    if let Some(family) = &format.font_family { valid_text(family, 100)?; if family.trim().is_empty() || family.chars().any(char::is_control) { return Err(Error::Invalid("invalid font family".into())); } }
                    if let Some(link) = &format.hyperlink { validate_hyperlink(link)?; }
                    if format.placeholder.as_ref().is_some_and(|placeholder| placeholder.index > 255) { return Err(Error::Invalid("placeholder index > 255".into())); }
                    if (format.placeholder.is_some() || format.inherit_layout) && (depth > 0 || matches!(element, Element::Shape { .. })) { return Err(Error::Unsupported("placeholders must be top-level text boxes".into())); }
                    if let Element::Shape { preset, fill, stroke, stroke_width, rotation, .. } = element {
                        if !crate::objects::SHAPES.iter().any(|(id, _)| *id == preset) && !matches!(preset.as_str(), "can" | "cloud") { return Err(Error::Unsupported("unknown shape preset".into())); }
                        if fill != "none" { valid_color(fill)?; } valid_color(stroke)?;
                        if !stroke_width.is_finite() || !(0.0..=20.0).contains(stroke_width) || !rotation.is_finite() || !(-360.0..=360.0).contains(rotation) { return Err(Error::Invalid("shape stroke or rotation out of range".into())); }
                    }
                }
                Element::Rect { fill, .. } => valid_color(fill)?,
                Element::Polygon { points, fill, stroke, stroke_width, .. } => {
                    if !(3..=4096).contains(&points.len()) || points.iter().flatten().any(|value| !value.is_finite() || !(0.0..=1.0).contains(value)) { return Err(Error::Invalid("polygon requires 3-4096 normalized finite points".into())); }
                    if fill != "none" { valid_color(fill)?; } valid_color(stroke)?;
                    if !stroke_width.is_finite() || !(0.0..=20.0).contains(stroke_width) { return Err(Error::Invalid("polygon stroke out of range".into())); }
                }
                Element::Table { rows, font_size, .. } => {
                    font_size_check(*font_size)?;
                    validate_rows(rows)?;
                    crate::table_format::validate_element(element)?;
                }
                Element::Chart { kind, categories, series, options, .. } => chart_format::validate(*kind, categories, series, options)?,
                Element::Picture { base64, mime_type, alt, crop, svg, .. } => {
                    valid_text(alt, 500)?;
                    if let Some(svg) = svg {
                        if mime_type != "image/png" { return Err(Error::Invalid("SVG requires a PNG fallback".into())); }
                        crate::vector::prepare_svg(svg)?;
                    }
                    crop.validate()?;
                    crate::media::inspect_raster(base64, mime_type)?;
                }
                Element::Connector { color, stroke_width, start, end, routing, flip_v, .. } => {
                    valid_color(color)?;
                    if !stroke_width.is_finite() || !(0.5..=20.0).contains(stroke_width) { return Err(Error::Invalid("connector stroke must be 0.5-20 pixels".into())); }
                    if let Some(route) = routing {
                        let maximum = if route.custom { 18 } else { 4 };
                        if *flip_v || !(2..=maximum).contains(&route.points.len()) || route.points.iter().flatten().any(|value| !value.is_finite() || !(0.0..=1.0).contains(value)) { return Err(Error::Invalid(format!("routed connector requires 2-{maximum} normalized points without flip_v"))); }
                        if route.points.windows(2).all(|points| points[0] == points[1]) { return Err(Error::Invalid("connector path must have length".into())); }
                        if route.custom {
                            let extent = [(width * 9525.0).round(), (height * 9525.0).round()];
                            if route.points.windows(2).any(|points| (0..2).all(|axis| extent[axis] == 0.0 || (points[0][axis] * 1e6).round() == (points[1][axis] * 1e6).round())) { return Err(Error::Invalid("custom connector segments must remain nonzero at native coordinate precision".into())); }
                        } else if route.native_preset().is_none() {
                            return Err(Error::Unsupported(format!(
                                "connector route {:?} must fit a standard straight or one/two-bend DrawingML preset: after horizontal/vertical flips, start must be [0,0], end must be a different frame corner with coordinates 0 or 1, and bends must match bentConnector2/3/4. Make the frame the route's bounding box, e.g. [[0,0],[1,0]] for a horizontal line, or use routing.custom:true (exported as a freeform line)",
                                route.points
                            )));
                        }
                    }
                    if [start, end].into_iter().flatten().any(|connection| !connects(elements, id, connection)) {
                        return Err(Error::Invalid("connector target must be a supported sibling with an existing connection site".into()));
                    }
                }
                Element::Group { view_width, view_height, children, .. } => {
                    if children.is_empty() || [*view_width, *view_height].iter().any(|value| !value.is_finite() || !(1.0..=4096.0).contains(value)) { return Err(Error::Invalid("group requires children and a 1-4096px coordinate space".into())); }
                    validate_element_tree(children, (*view_width, *view_height), depth + 1, ids, total)?;
                }
            }
    Ok(())
}

pub fn validate_hyperlink(value: &str) -> Result<()> {
    valid_text(value, 2048)?;
    let parsed = reqwest::Url::parse(value).map_err(|_| Error::Invalid("hyperlink must be an absolute URL".into()))?;
    if !["https", "http", "mailto"].contains(&parsed.scheme()) || !parsed.username().is_empty() || parsed.password().is_some() || value.chars().any(char::is_control) { return Err(Error::Unsupported("hyperlink scheme or embedded credentials".into())); }
    Ok(())
}

pub(crate) fn element_list(elements: &[Element]) -> Vec<&Element> {
    let mut result = Vec::new();
    for element in elements {
        result.push(element);
        if let Element::Group { children, .. } = element { result.extend(element_list(children)); }
    }
    result
}

fn font_size_check(size: f64) -> Result<()> {
    if !size.is_finite() || !(8.0..=120.0).contains(&size) {
        return Err(Error::Invalid(format!("font size must be 8-120 pixels, not {}", (size * 100.0).round() / 100.0)));
    }
    Ok(())
}

pub fn validate_chart(categories: &[String], series: &[ChartSeries]) -> Result<()> {
    if categories.is_empty() || categories.len() > 32 || series.is_empty() || series.len() > 6 {
        return Err(Error::Invalid(format!("chart requires 1-32 categories and 1-6 series, not {} and {}", categories.len(), series.len())));
    }
    let at = |place: String| move |error| reword(error, |message| format!("{place}: {message}"));
    for (index, category) in categories.iter().enumerate() { valid_text(category, 80).map_err(at(format!("categories[{index}]")))?; }
    for (index, entry) in series.iter().enumerate() {
        valid_text(&entry.name, 80).map_err(at(format!("series[{index}].name")))?;
        valid_color(&entry.color).map_err(at(format!("series[{index}].color")))?;
        let problem = if entry.values.len() != categories.len() { Some(format!("has {} values for {} categories; give one value for every category", entry.values.len(), categories.len())) }
            else { entry.values.iter().position(|value| !value.is_finite() || value.abs() > 1e15).map(|place| format!("has the value {} for category {}; use another unit, such as millions, or correct it", entry.values[place], place + 1)) };
        if let Some(problem) = problem {
            return Err(Error::Invalid(format!("chart series must match categories with finite values in +/-1e15: series[{index}] \"{}\" {problem}", entry.name)));
        }
    }
    Ok(())
}

pub fn validate_chart_kind(kind: ChartKind, categories: &[String], series: &[ChartSeries]) -> Result<()> {
    chart_format::validate(kind, categories, series, &ChartOptions::default())
}

/// The most characters of a cell.
pub(crate) const CELL: usize = 200;

pub fn validate_rows(rows: &[Vec<String>]) -> Result<()> {
    let columns = rows.first().map_or(0, Vec::len);
    if rows.is_empty() || rows.len() > 12 || columns == 0 || columns > 8 || rows.iter().any(|row| row.len() != columns) {
        let uneven = rows.iter().position(|row| row.len() != columns).map(|row| format!("; rows[{row}] has {} cells and rows[0] {columns}", rows[row].len())).unwrap_or_default();
        return Err(Error::Invalid(format!("table must be rectangular, 1-12 rows, 1-8 columns, not {} rows of {columns}{uneven}", rows.len())));
    }
    for cell in rows.iter().flatten() { valid_text(cell, CELL)?; }
    Ok(())
}