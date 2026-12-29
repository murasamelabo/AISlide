use crate::{model::{chart_format::ChartStyle, Deck, Element, Slide, TextFormat, Placeholder, PlaceholderKind, valid_text, validate_deck}, rich_text::{RichParagraph, RichRun, RunStyle}, table_format::{CellFormat, CellOutline, CellStyle}, visual::{Glow, Gradient, Shadow, VisualStyle}, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const COLOR_KEYS: [&str; 12] = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
pub(crate) const COLOR_MAP_KEYS: [&str; 12] = ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ColorMap([&'static str; 12]);
thread_local! { static ACTIVE_COLOR_MAP: std::cell::Cell<(ColorMap, bool, usize)> = Default::default(); }
#[must_use]
pub(crate) struct ColorMapGuard((ColorMap, bool, usize), std::marker::PhantomData<*const ()>);
impl Drop for ColorMapGuard { fn drop(&mut self) { ACTIVE_COLOR_MAP.with(|a| { if !std::thread::panicking() { debug_assert_eq!(a.get().2, self.0.2 + 1); } a.set(self.0); }); } }

impl Default for ColorMap {
    fn default() -> Self { Self(["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"]) }
}

impl ColorMap {
    pub(crate) fn scoped() -> Result<Self> {
        ACTIVE_COLOR_MAP.with(|a| match a.get() { (m, true, d) if d > 0 => Ok(m), (_, false, d) if d > 0 => Err(Error::Unsupported("native color map hierarchy".into())), _ => Err(Error::Invalid("color map scope missing".into())) })
    }
    #[must_use]
    pub(crate) fn enter(self) -> ColorMapGuard { Self::enter_opt(Some((self, false))) }
    #[must_use]
    pub(crate) fn enter_opt(s: Option<(Self, bool)>) -> ColorMapGuard { ColorMapGuard(ACTIVE_COLOR_MAP.with(|a| { let p = a.get(); a.set((s.map(|(m, _)| m).unwrap_or_default(), s.is_some_and(|(_, u)| !u), p.2 + 1)); p }), std::marker::PhantomData) }
    pub(crate) fn scope<R>(self, run: impl FnOnce() -> R) -> R { let _g = self.enter(); run() }
    pub(crate) fn resolve<'a>(&self, v: &'a str) -> &'a str { COLOR_MAP_KEYS.iter().position(|k| *k == v).map_or(v, |i| self.0[i]) }
    pub(crate) fn set(&mut self, name: &str, value: &str) -> bool {
        let (Some(i), Some(s)) = (COLOR_MAP_KEYS.iter().position(|k| *k == name), COLOR_KEYS.iter().copied().find(|k| *k == value)) else { return false };
        self.0[i] = s; true
    }
    pub(crate) fn encode<'a>(&self, slot: &'a str) -> Option<&'a str> {
        let s = COLOR_KEYS.iter().copied().find(|k| *k == slot)?;
        (self.resolve(s) == s).then_some(s).or_else(|| COLOR_MAP_KEYS.iter().copied().find(|k| self.resolve(k) == s))
    }
}

/// Resolves a scheme color name through the active color map. Callers must be inside a scope (`enter`, `scope` or `enter_part_color_map`);
/// content that has no color map of its own, such as modern comments, enters `ColorMap::default().scope` explicitly.
/// Debug builds assert on a missing scope so that a read path added without one fails in tests; release builds resolve with the default map.
pub(crate) fn color_slot(value: &str) -> &str {
    ACTIVE_COLOR_MAP.with(|active| {
        let (map, _, depth) = active.get();
        debug_assert!(depth > 0, "color_slot requires an active ColorMap scope; wrap content without a color map in ColorMap::default().scope");
        map.resolve(value)
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeFonts {
    pub major: String, pub minor: String, pub east_asian: String, pub complex_script: String,
    /// How the file leaves typeface slots unspecified (major and minor, each Latin, East Asian and complex script): `empty` for an element
    /// with no typeface, `absent` for a missing element, or `written` once an edit has named a font for such a slot. The four names above
    /// are then the fonts AISlide draws with, not the file's setting, and PowerPoint chooses its own for `empty` and `absent` slots.
    /// Absent when the file specifies all six. Send it back unchanged to keep a slot unspecified; changing its font name, or leaving the
    /// entry out, specifies the slot (`written`), and the name is then saved even when it equals the one shown.
    // Boxed so that the many by-value copies of a Document in a debug build do not each carry the markers inline.
    #[serde(default, skip_serializing_if = "crate::theme_fonts::UnsetFontSlots::is_empty")] pub unset: Box<crate::theme_fonts::UnsetFontSlots>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme { pub name: String, pub colors: BTreeMap<String, String>, pub fonts: ThemeFonts }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Master { pub id: String, pub name: String, pub background: String, pub elements: Vec<Element>, #[serde(default, skip_serializing_if = "Option::is_none")] pub theme: Option<Theme> }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlideLayout { pub id: String, pub name: String, pub master_id: String, #[serde(default, skip_serializing_if = "Option::is_none")] pub source_id: Option<String>, #[serde(default)] pub background: Option<String>,
    /// Whether slides on this layout leave out the shapes of its master (`showMasterSp`), as a cover with artwork of its own does. Absent
    /// when the file does not say, which shows them.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub hide_master_graphics: Option<bool>,
    pub elements: Vec<Element> }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design { pub theme: Theme, pub masters: Vec<Master>, pub layouts: Vec<SlideLayout> }

impl SlideLayout {
    pub(crate) fn hides_master(&self) -> bool { self.hide_master_graphics == Some(true) }

    /// Nothing to fill in and nothing drawn: a layout that carries at most the date, footer and slide number placeholders.
    pub(crate) fn is_blank(&self) -> bool {
        self.elements.iter().all(|element| matches!(element, Element::Text { format, .. } if format.placeholder.as_ref().is_some_and(|placeholder| matches!(placeholder.kind, PlaceholderKind::Date | PlaceholderKind::Footer | PlaceholderKind::SlideNumber))))
    }
}

impl Design {
    /// The design that every new deck starts with, as it is on a page of this size.
    pub(crate) fn starter(page: (u32, u32)) -> Self {
        let mut design = Self::default();
        crate::canvas::fit_templates(&mut design, page);
        design
    }

    /// The layout for a slide that brings its own content: one with nothing on it, or else one of the file with nothing to fill in. A theme may
    /// decorate that one.
    pub(crate) fn open_layout(&self) -> Option<&SlideLayout> {
        let unasked = |layout: &&SlideLayout| layout.source_id.is_some() && layout.elements.iter().all(|element| {
            let Element::Text { format, .. } = element else { return true };
            format.placeholder.as_ref().is_none_or(|placeholder| matches!(placeholder.kind, PlaceholderKind::Date | PlaceholderKind::Footer | PlaceholderKind::SlideNumber))
        });
        self.layouts.iter().find(|layout| layout.is_blank()).or_else(|| self.layouts.iter().find(unasked))
    }

    /// The layout of a slide that names this one, or the first one for a slide that names none. The PPTX puts the slide on the same layout.
    pub(crate) fn layout_or_first(&self, id: Option<&str>) -> Option<&SlideLayout> {
        id.and_then(|id| self.layouts.iter().find(|layout| layout.id == id)).or_else(|| self.layouts.first())
    }

    /// The master of a layout.
    pub(crate) fn master_of(&self, layout: &SlideLayout) -> Option<&Master> { self.masters.iter().find(|master| master.id == layout.master_id) }
}

impl Default for Theme {
    fn default() -> Self {
        Self { name: "AISlide Report".into(), colors: COLOR_KEYS.into_iter().zip(["202525", "FFFFFF", "586563", "EDF3F0", "087F73", "CF5847", "416CA5", "C68B19", "677C54", "9A506B", "0066CC", "734C8C"]).map(|(key, value)| (key.into(), value.into())).collect(),
            fonts: ThemeFonts::new("Aptos", "Aptos", "Yu Gothic", "Arial") }
    }
}

fn placeholder(id: &str, kind: PlaceholderKind, index: u32, bounds: [f64; 4], size: f64, text: &str) -> Element {
    Element::Text { visual: None, id: id.into(), x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3], text: text.into(), font_size: size, color: "@dk1".into(), bold: kind == PlaceholderKind::Title,
        format: TextFormat { font_family: Some(if kind == PlaceholderKind::Title { "@major" } else { "@minor" }.into()), placeholder: Some(Placeholder { kind, index }), ..Default::default() } }
}

impl Default for Design {
    fn default() -> Self {
        let title = || placeholder("title", PlaceholderKind::Title, 0, [64.0, 80.0, 1152.0, 120.0], 42.0, "Title");
        Self { theme: Theme::default(), masters: vec![Master { id: "master-1".into(), name: "Main master".into(), background: "@lt1".into(), elements: Vec::new(), theme: None }], layouts: vec![
            SlideLayout { id: "blank".into(), name: "Blank".into(), master_id: "master-1".into(), source_id: None, background: None, hide_master_graphics: None, elements: Vec::new() },
            SlideLayout { id: "title-content".into(), name: "Title and content".into(), master_id: "master-1".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![title(), placeholder("body", PlaceholderKind::Body, 1, [64.0, 230.0, 1152.0, 370.0], 28.0, "Content")] },
            SlideLayout { id: "two-columns".into(), name: "Two columns".into(), master_id: "master-1".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![title(), placeholder("body-left", PlaceholderKind::Body, 1, [64.0, 230.0, 548.0, 370.0], 26.0, "Left content"), placeholder("body-right", PlaceholderKind::Body, 2, [668.0, 230.0, 548.0, 370.0], 26.0, "Right content")] },
            SlideLayout { id: "section".into(), name: "Section header".into(), master_id: "master-1".into(), source_id: None, background: Some("@lt2".into()), hide_master_graphics: None, elements: vec![placeholder("title", PlaceholderKind::Title, 0, [100.0, 250.0, 1080.0, 200.0], 56.0, "Section")] },
        ] }
    }
}

pub fn validate_theme(theme: &Theme) -> Result<()> {
    valid_text(&theme.name, 80)?;
    if theme.colors.len() != COLOR_KEYS.len() || COLOR_KEYS.iter().any(|key| !theme.colors.contains_key(*key)) { return Err(Error::Invalid("theme requires the twelve OOXML color slots".into())); }
    for value in theme.colors.values() { if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) { return Err(Error::Invalid("theme slots must contain six-digit RGB colors".into())); } }
    for font in [&theme.fonts.major, &theme.fonts.minor, &theme.fonts.east_asian, &theme.fonts.complex_script] {
        valid_text(font, 100)?; if font.trim().is_empty() || font.chars().any(char::is_control) { return Err(Error::Invalid("theme font names must be nonempty and contain no control characters".into())); }
    }
    theme.fonts.validate()?;
    Ok(())
}

/// The most layouts of a deck: those of a design and as many that somebody has added.
pub(crate) const LAYOUTS: usize = 48;

pub fn validate_design(design: &Design) -> Result<()> {
    validate_design_on_canvas(design, 1280, 720)
}

pub fn validate_design_on_canvas(design: &Design, width: u32, height: u32) -> Result<()> {
    crate::canvas::validate_size(width, height)?;
    validate_theme(&design.theme)?;
    if design.masters.is_empty() || design.masters.len() > 8 || design.layouts.is_empty() || design.layouts.len() > LAYOUTS { return Err(Error::Limit(format!("design requires 1-8 masters and 1-{LAYOUTS} layouts"))); }
    for elements in design.masters.iter().map(|master| master.elements.as_slice()).chain(design.layouts.iter().map(|layout| layout.elements.as_slice())) {
        if crate::model::element_list(elements).iter().any(|element| matches!(element, Element::Text { format, .. } if format.inherit_layout)) { return Err(Error::Invalid("master/layout templates cannot use slide-only inherit_layout".into())); }
    }
    let mut ids = BTreeSet::new(); let mut total = 0; let mut images = 0;
    for master in &design.masters {
        if let Some(theme) = &master.theme { validate_theme(theme)?; }
        valid_text(&master.id, 80)?; valid_text(&master.name, 100)?; crate::model::valid_color(&master.background)?;
        if master.id.is_empty() || !ids.insert(master.id.clone()) || !design.layouts.iter().any(|layout| layout.master_id == master.id) { return Err(Error::Invalid("master IDs must be unique and each master must own a layout".into())); }
        crate::model::validate_elements(&master.elements, (f64::from(width), f64::from(height)), 0, &mut BTreeSet::new(), &mut total, &mut images)?;
    }
    let mut layouts = BTreeSet::new();
    for layout in &design.layouts {
        valid_text(&layout.id, 80)?; valid_text(&layout.name, 100)?;
        if let Some(source) = &layout.source_id {
            valid_text(source, 512)?;
            if source.is_empty() { return Err(Error::Invalid("layout source_id must be nonempty when present".into())); }
        }
        if layout.id.is_empty() || !layouts.insert(&layout.id) || !ids.contains(&layout.master_id) { return Err(Error::Invalid("layout ID or master reference is invalid".into())); }
        if let Some(background) = &layout.background { crate::model::valid_color(background)?; }
        crate::model::validate_elements(&layout.elements, (f64::from(width), f64::from(height)), 0, &mut BTreeSet::new(), &mut total, &mut images)?;
        let mut placeholders = BTreeSet::new();
        for element in &layout.elements { if let Element::Text { text, format, .. } = element { if let Some(placeholder) = &format.placeholder {
            if !placeholders.insert(placeholder.index) { return Err(Error::Invalid("layout placeholder indices must be unique".into())); }
            // By its name a file is known to have it from here. The places of pictures in other templates stay in their file.
            if placeholder.kind == PlaceholderKind::Picture && (!text.is_empty() || placeholder.index != crate::preset_stages::PICTURE || element.bounds().0 != crate::preset_stages::PRESET_PICTURE) {
                return Err(Error::Invalid(format!("a picture placeholder holds no words; it has the ID {} and the index {}", crate::preset_stages::PRESET_PICTURE, crate::preset_stages::PICTURE)));
            }
        } } }
    }
    Ok(())
}

/// Whether a text can follow this placeholder of a layout. One that is turned, as the dates of some themes are, gives its text the turn too, but
/// the model has a text with a turn or an effect only as one with a look of its own.
pub(crate) fn can_be_followed(template: &Element) -> bool { template.visual().is_none_or(|visual| *visual == Default::default()) }

/// A text that takes its place and its style from the layout. Its words, the links on them and what it states for single paragraphs and runs
/// stay its own.
pub(crate) fn inherit(existing: &Element, template: &Element) -> Element {
    match (existing, template) {
        (Element::Text { id, text, height: previous_height, font_size: previous_size, format: existing_format, .. }, Element::Text { .. }) => {
            let mut result = template.clone();
            if let Element::Text { id: new_id, text: new_text, height: new_height, font_size: new_size, format, .. } = &mut result {
                *new_id = id.clone(); *new_text = text.clone(); format.inherit_layout = can_be_followed(template);
                format.paragraphs = existing_format.paragraphs.clone(); format.autofit = existing_format.autofit;
                if existing_format.hyperlink.is_some() { format.hyperlink = existing_format.hyperlink.clone(); }
                rescale(&mut format.paragraphs, (*previous_height, *new_height), (*previous_size, *new_size));
            }
            result
        }
        _ => existing.clone(),
    }
}

/// Brings what paragraphs state for the size of their frame to another frame. `heights` and `sizes` are the old and the new height of the
/// frame and size of its text.
pub(crate) fn rescale(paragraphs: &mut [crate::rich_text::RichParagraph], heights: (f64, f64), sizes: (f64, f64)) {
    for paragraph in paragraphs {
        let own = paragraph.runs.iter().filter_map(|run| run.style.font_size).fold(0.0, f64::max);
        // Exact line spacing was set for the old size: kept as it is, larger lines would run into each other. Runs with a size of
        // their own keep both. Above 120, the most a frame can say, they are a numeral as high as its frame, which grows with it.
        let numeral = own > 120.0;
        let (from, to) = if numeral { heights } else if own > 0.0 && paragraph.runs.iter().all(|run| run.style.font_size.is_some()) { continue } else { sizes };
        if from == to { continue; }
        if let Some(spacing) = &mut paragraph.line_spacing { *spacing = spacing.scaled(to / from, 1); }
        if numeral { for size in paragraph.runs.iter_mut().filter_map(|run| run.style.font_size.as_mut()) { *size = (*size * to / from).clamp(1.0, 400.0); } }
    }
}

fn placeholders(elements: &[Element]) -> impl Iterator<Item = &Element> { elements.iter().filter(|element| matches!(element, Element::Text { format, .. } if format.placeholder.is_some())) }

/// Whether two masters or layouts give the same to the texts that take their style from their placeholders.
pub(crate) fn same_placeholders(left: &[Element], right: &[Element]) -> Result<bool> {
    let (left, right): (Vec<_>, Vec<_>) = (placeholders(left).collect(), placeholders(right).collect());
    if left.len() != right.len() { return Ok(false); }
    for (left, right) in left.into_iter().zip(right) { if crate::canonical::bytes(left)? != crate::canonical::bytes(right)? { return Ok(false); } }
    Ok(true)
}

/// The masters of `after` that give another style to their texts than in `before`: those that are new and those whose placeholders changed.
pub(crate) fn restyled_masters(before: Option<&Design>, after: &Design) -> Result<BTreeSet<String>> {
    let mut masters = BTreeSet::new();
    for master in &after.masters {
        let same = match before.and_then(|before| before.masters.iter().find(|old| old.id == master.id)) { Some(old) => same_placeholders(&old.elements, &master.elements)?, None => false };
        if !same { masters.insert(master.id.clone()); }
    }
    Ok(masters)
}

/// The layouts of `after` that give another style to their texts than in `before`: those that are new, that have another master, or whose
/// placeholders or whose master's placeholders changed.
pub(crate) fn restyled_layouts(before: Option<&Design>, after: Option<&Design>) -> Result<BTreeSet<String>> {
    let Some(after) = after else { return Ok(BTreeSet::new()) };
    let masters = restyled_masters(before, after)?;
    let mut layouts = BTreeSet::new();
    for layout in &after.layouts {
        let old = before.and_then(|before| before.layouts.iter().find(|old| old.id == layout.id));
        let same = match old { Some(old) => old.master_id == layout.master_id && !masters.contains(&layout.master_id) && same_placeholders(&old.elements, &layout.elements)?, None => false };
        if !same { layouts.insert(layout.id.clone()); }
    }
    Ok(layouts)
}

/// A file repeats the look of a placeholder in its runs, so a text that follows its layout comes back as one with a look of its own. Where that
/// look is still the one of the layout, the text is put back as it was: it follows the layout, also into the next design. `rewritable` tells
/// whether a save can write that next look; a text in which PowerPoint left more than the model knows keeps the look it has.
pub(crate) fn follow_layout(elements: &mut [Element], layout: &SlideLayout, rewritable: impl Fn(&Element) -> bool) -> Result<()> {
    for element in elements {
        let mut own = element.clone();
        let Element::Text { font_size, color, bold, format, .. } = &mut own else { continue; };
        if format.placeholder.is_none() { continue; }
        let Some(template) = layout.elements.iter().find(|template| matches!(template, Element::Text { format: other, .. } if other.placeholder == format.placeholder)) else { continue; };
        format.inherit_layout = true;
        let frame = crate::rich_text::RunStyle::frame(*font_size, color, *bold, format);
        for paragraph in &mut format.paragraphs {
            if paragraph.alignment == Some(format.alignment) { paragraph.alignment = None; }
            if paragraph.bullet == Some(format.bullet) { paragraph.bullet = None; }
            if paragraph.line_spacing == Some(crate::rich_text::OPEN) { paragraph.line_spacing = None; }
            for run in &mut paragraph.runs { run.style.drop_frame_style(&frame); }
        }
        if crate::canonical::bytes(&own)? == crate::canonical::bytes(&inherit(&own, template))? && rewritable(&own) { *element = own; }
    }
    Ok(())
}

pub(crate) fn validate_inheritance(slide: &Slide, design: Option<&Design>) -> Result<()> {
    let layout = design.and_then(|design| design.layout_or_first(slide.layout_id.as_deref()));
    let mut placeholders = BTreeSet::new();
    for element in &slide.elements {
        if let Element::Text { format, .. } = element {
            if let Some(placeholder) = &format.placeholder {
                if placeholder.kind == PlaceholderKind::Picture { return Err(Error::Invalid("a picture placeholder belongs to a layout; put a picture on the slide itself".into())); }
                if !placeholders.insert(placeholder.index) { return Err(Error::Invalid("slide placeholder indices must be unique".into())); }
            }
            if format.inherit_layout {
                let template = layout.and_then(|layout| layout.elements.iter().find(|entry| matches!(entry, Element::Text { format: other, .. } if format.placeholder.is_some() && other.placeholder == format.placeholder)))
                    .ok_or_else(|| Error::Invalid("inherited text requires a matching layout placeholder".into()))?;
                if crate::canonical::bytes(element)? != crate::canonical::bytes(&inherit(element, template))? { return Err(Error::Invalid("detach inherit_layout before individual geometry/style edits, or use update_design/assign_layout".into())); }
            }
        }
    }
    Ok(())
}

/// A replaced design keeps a font slot unspecified only as `ThemeFonts::after_edit` allows, against the theme it replaces. A master the design
/// did not have comes with its own theme, whose markers are the ones read from its source, so they stay as given.
fn keep_unset_fonts(design: &mut Design, previous: &Design) {
    design.theme.fonts.after_edit(&previous.theme.fonts);
    for master in &mut design.masters {
        let (Some(theme), Some(before)) = (master.theme.as_mut(), previous.masters.iter().find(|entry| entry.id == master.id)) else { continue };
        theme.fonts.after_edit(&before.theme.as_ref().unwrap_or(&previous.theme).fonts);
    }
}

/// Gives a text that follows its layout the place and the look that its placeholder has there now.
pub(crate) fn follow(element: &mut Element, layout: &SlideLayout) {
    let Element::Text { format, .. } = &*element else { return; };
    if !format.inherit_layout || format.placeholder.is_none() { return; }
    if let Some(template) = layout.elements.iter().find(|template| matches!(template, Element::Text { format: other, .. } if other.placeholder == format.placeholder)) { *element = inherit(element, template); }
}

/// `follow` for all texts of all slides.
pub(crate) fn follow_layouts(deck: &mut Deck) {
    let Some(design) = &deck.design else { return; };
    for slide in &mut deck.slides {
        let Some(layout) = design.layout_or_first(slide.layout_id.as_deref()) else { continue; };
        for element in &mut slide.elements { follow(element, layout); }
    }
}

pub fn update_design(deck: Deck, design: Design) -> Result<Deck> { update_design_showing(deck, design, None) }

/// `update_design` that also puts the date, the footer or the number of these layouts on their slides.
pub(crate) fn update_design_showing(mut deck: Deck, mut design: Design, switched_on: Option<(PlaceholderKind, &BTreeSet<String>)>) -> Result<Deck> {
    validate_design_on_canvas(&design, deck.width, deck.height)?;
    if let Some(previous) = &deck.design { keep_unset_fonts(&mut design, previous); }
    let previous = deck.design.replace(design);
    if let Some(previous) = &previous { crate::design_presets::settle_ink(&mut deck, previous)?; }
    crate::composition_table::settle_inks(&mut deck, previous.as_ref().unwrap_or(&Design::default()));
    crate::fields::propagate_defaults(previous.as_ref(), &mut deck)?;
    let design = deck.design.take().ok_or_else(|| Error::Invalid("design missing".into()))?;
    for slide in &mut deck.slides {
        if let Some(layout) = design.layout_or_first(slide.layout_id.as_deref()) {
            for element in &mut slide.elements {
                if let Element::Text { format, .. } = element {
                    if format.inherit_layout {
                        if let Some(template) = layout.elements.iter().find(|template| matches!(template, Element::Text { format: other, .. } if other.placeholder == format.placeholder && other.placeholder.is_some())) { *element = inherit(element, template); }
                        else { format.inherit_layout = false; format.placeholder = None; }
                    }
                }
            }
        }
    }
    deck.design = Some(design); crate::fields::materialize(&mut deck, previous.as_ref(), switched_on)?; validate_deck(&deck)?; Ok(deck)
}

pub fn assign_layout(deck: Deck, slide_id: &str, layout_id: &str) -> Result<Deck> {
    assign_layout_with_options(deck, slide_id, layout_id, false)
}

fn resolve_layout<'a>(design: &'a Design, requested: &str) -> Result<&'a SlideLayout> {
    if let Some(layout) = design.layouts.iter().find(|layout| layout.id == requested) { return Ok(layout); }
    let mut named = design.layouts.iter().filter(|layout| layout.name == requested);
    if let Some(layout) = named.next() {
        if named.next().is_none() { return Ok(layout); }
    }
    let choices = design.layouts.iter().map(|layout| format!("{} ({:?})", layout.id, layout.name)).collect::<Vec<_>>().join(", ");
    let reason = if requested.starts_with("ppt/slideLayouts/") {
        "This is a package-part source_id, not a document layout ID; use the mapped id from open_presentation or get_deck_summary"
    } else if design.layouts.iter().filter(|layout| layout.name == requested).count() > 1 {
        "Layout name is ambiguous; use a unique document layout ID"
    } else { "Use a document layout ID or an unambiguous layout name from get_deck_summary" };
    Err(Error::Invalid(format!("layout not found: {requested:?}. {reason}. Available document layouts: {choices}")))
}

/// Takes the words from a placeholder that a slide gets from a layout of a file. There they are a prompt, which PowerPoint shows while the slide
/// is edited and nowhere else. An empty paragraph with the look of the first line stays, for the text to come.
fn without_prompt(element: &mut Element) {
    let Element::Text { text, format, .. } = element else { return };
    text.clear();
    format.paragraphs.truncate(1);
    for paragraph in &mut format.paragraphs {
        paragraph.runs.truncate(1);
        for run in &mut paragraph.runs { run.text.clear(); run.field = None; }
    }
}

pub fn assign_layout_with_options(deck: Deck, slide_id: &str, layout_id: &str, preserve_freeform: bool) -> Result<Deck> { put_on_layout(deck, slide_id, layout_id, preserve_freeform, false) }

/// `assign_layout_with_options`, and with `complete` every placeholder of the layout with its prompt, as a picture of the layout shows them.
pub(crate) fn put_on_layout(mut deck: Deck, slide_id: &str, layout_id: &str, preserve_freeform: bool, complete: bool) -> Result<Deck> {
    let design = deck.design.get_or_insert_with(|| Design::starter((deck.width, deck.height)));
    let layout = resolve_layout(design, layout_id)?.clone();
    let numbered = deck.slides.iter().any(crate::fields::shows_numbers);
    let position = deck.slides.iter().position(|slide| slide.id == slide_id).ok_or_else(|| Error::Invalid("slide not found".into()))?;
    let beside = crate::fields::beside(&deck.slides, position);
    let slide = &mut deck.slides[position];
    slide.layout_id = Some(layout.id.clone()); slide.inherit_background = true;
    for template in &layout.elements {
        if let Element::Text { format, .. } = template {
            // The place of a picture stays on the layout. A slide has a picture there or nothing.
            if format.placeholder.as_ref().is_none_or(|placeholder| placeholder.kind == PlaceholderKind::Picture) { continue; }
            // The layouts of a file can number the date, the footer and the slide number each in their own way.
            let chosen = crate::fields::chosen(&layout, template);
            let counterpart = |element: &Element| chosen && crate::fields::special(element).map(|placeholder| placeholder.kind) == crate::fields::special(template).map(|placeholder| placeholder.kind);
            if let Some(existing) = slide.elements.iter_mut().find(|existing| counterpart(existing) || matches!(existing, Element::Text { format: other, .. } if (!preserve_freeform && existing.bounds().0 == template.bounds().0) || other.placeholder == format.placeholder)) { *existing = inherit(existing, template); }
            else if let Some(mut source) = if chosen && !complete { crate::fields::taken(&beside, template) } else { Some(template).filter(|_| !crate::fields::left_out(&layout, template, numbered)) }.cloned() {
                if let Element::Text { id, .. } = &mut source { template.bounds().0.clone_into(id); }
                let mut added = inherit(&crate::fields::instantiate(&source, &format!("slide:{}", slide.id), position + 1), template);
                if !complete && layout.source_id.is_some() && crate::fields::special(template).is_none() { without_prompt(&mut added); }
                let used: BTreeSet<_> = crate::model::element_list(&slide.elements).into_iter().map(|element| element.bounds().0).collect();
                if used.contains(added.bounds().0) {
                    let id = (1..=257).map(|number| format!("layout-placeholder-{number}")).find(|id| !used.contains(id.as_str())).ok_or_else(|| Error::Limit("layout placeholder IDs exhausted".into()))?;
                    if let Element::Text { id: target, .. } = &mut added { *target = id; }
                }
                slide.elements.push(added);
            }
        }
    }
    for element in &mut slide.elements {
        if let Element::Text { format, .. } = element {
            if format.placeholder.is_some() && !layout.elements.iter().any(|template| matches!(template, Element::Text { format: other, .. } if other.placeholder == format.placeholder)) { format.inherit_layout = false; format.placeholder = None; }
        }
    }
    validate_deck(&deck)?; Ok(deck)
}

/// What an element has a color for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ColorUse { Fill, Line, Text, Highlight, Bullet, Shadow, Glow, Series, ChartText, ChartFall, ChartLabel }

/// Where an element has a color. No two colors of one element have the same place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ColorPlace {
    pub role: ColorUse,
    /// The row and the column of a cell in a table.
    pub cell: Option<[usize; 2]>,
    /// `None` for the element or the cell as a whole: its fill, its line, and what its words have unless they say otherwise. For words that do, the
    /// paragraph and the run. For everything else that there can be several of, its number and 0: the stop of a gradient, the paragraph of a bullet,
    /// the series or the label of a chart.
    pub piece: Option<[usize; 2]>,
}

impl ColorPlace {
    /// The background of a slide, a layout or a master.
    pub(crate) const PAGE: Self = Self::whole(ColorUse::Fill);

    const fn whole(role: ColorUse) -> Self { Self { role, cell: None, piece: None } }

    const fn piece(role: ColorUse, at: usize) -> Self { Self { role, cell: None, piece: Some([at, 0]) } }
}

/// The walk over every color of an element, once to read them (`colors`) and once to change them (`colors_mut`). Each is a slot of the theme, six digits or
/// `none`. Those of the elements in a group are not among them. The styles are taken apart whole, so that a new field of one has to be placed here.
macro_rules! walk_colors { ($colors:ident, $effects:ident, $words:ident, $style:ident, $color:ty $(, $change:tt)?) => {
    pub(crate) fn $colors<'a>(element: &'a $($change)? Element, run: &mut impl FnMut(ColorPlace, &'a $($change)? $color)) {
        match element {
            Element::Text { color, format, visual, .. } => { run(ColorPlace::whole(ColorUse::Text), color); $words(format, None, run); $effects(visual, run); }
            Element::Rect { fill, visual, .. } => { run(ColorPlace::whole(ColorUse::Fill), fill); $effects(visual, run); }
            Element::Polygon { fill, stroke, visual, .. } => { run(ColorPlace::whole(ColorUse::Fill), fill); run(ColorPlace::whole(ColorUse::Line), stroke); $effects(visual, run); }
            Element::Shape { fill, stroke, color, format, visual, .. } => {
                run(ColorPlace::whole(ColorUse::Fill), fill); run(ColorPlace::whole(ColorUse::Line), stroke); run(ColorPlace::whole(ColorUse::Text), color);
                $words(format, None, run); $effects(visual, run);
            }
            Element::Connector { color, visual, .. } => { run(ColorPlace::whole(ColorUse::Line), color); $effects(visual, run); }
            Element::Picture { visual, .. } | Element::Group { visual, .. } => $effects(visual, run),
            Element::Table { format, .. } => for CellFormat { row, column, style } in &$($change)? format.cells {
                let cell = Some([*row, *column]);
                let CellStyle { fill, outline, text_style, text_format, padding: _, vertical: _ } = style;
                if let Some(color) = fill { run(ColorPlace { role: ColorUse::Fill, cell, piece: None }, color); }
                if let Some(CellOutline { color, width: _ }) = outline { run(ColorPlace { role: ColorUse::Line, cell, piece: None }, color); }
                if let Some(style) = text_style { $style(style, cell, None, run); }
                if let Some(format) = text_format { $words(format, cell, run); }
            },
            Element::Chart { series, options, .. } => {
                for (at, entry) in (0..).zip(series) { run(ColorPlace::piece(ColorUse::Series, at), &$($change)? entry.color); }
                if let Some(ChartStyle { text_color, fall_color, label_colors, text_size: _, gridlines: _, highlight: _, series_title: _ }) = &$($change)? options.style {
                    if let Some(color) = text_color { run(ColorPlace::whole(ColorUse::ChartText), color); }
                    if let Some(color) = fall_color { run(ColorPlace::whole(ColorUse::ChartFall), color); }
                    if let Some(colors) = label_colors { for (at, color) in (0..).zip(colors) { run(ColorPlace::piece(ColorUse::ChartLabel, at), color); } }
                }
            }
        }
    }

    fn $effects<'a>(visual: &'a $($change)? Option<VisualStyle>, run: &mut impl FnMut(ColorPlace, &'a $($change)? $color)) {
        let Some(VisualStyle { gradient, shadow, glow, rotation: _, flip_h: _, flip_v: _, hidden: _, locked: _, opacity: _, soft_edge: _, reflection: _, text_warp: _, adjustments: _, picture_mask: _, path: _, connection_sites: _ }) = visual else { return; };
        // The first stop of a gradient is the fill of its shape.
        if let Some(Gradient::Linear { stops, angle: _ } | Gradient::Radial { stops, center: _ }) = gradient {
            for (at, stop) in (0..).zip(stops) { run(ColorPlace::piece(ColorUse::Fill, at), &$($change)? stop.color); }
        }
        if let Some(Shadow { color, opacity: _, blur: _, distance: _, angle: _ }) = shadow { run(ColorPlace::whole(ColorUse::Shadow), color); }
        if let Some(Glow { color, opacity: _, radius: _ }) = glow { run(ColorPlace::whole(ColorUse::Glow), color); }
    }

    fn $words<'a>(format: &'a $($change)? TextFormat, cell: Option<[usize; 2]>, run: &mut impl FnMut(ColorPlace, &'a $($change)? $color)) {
        for (line, paragraph) in (0..).zip(&$($change)? format.paragraphs) {
            let RichParagraph { runs, bullet_color, alignment: _, bullet: _, bullet_character: _, numbering: _, number_start: _, level: _, margin_left: _, indent: _, line_spacing: _, space_before: _, space_after: _, tabs: _, continued: _ } = paragraph;
            if let Some(color) = bullet_color { run(ColorPlace { role: ColorUse::Bullet, cell, piece: Some([line, 0]) }, color); }
            for (at, RichRun { style, text: _, field: _ }) in (0..).zip(runs) { $style(style, cell, Some([line, at]), run); }
        }
    }

    fn $style<'a>(style: &'a $($change)? RunStyle, cell: Option<[usize; 2]>, piece: Option<[usize; 2]>, run: &mut impl FnMut(ColorPlace, &'a $($change)? $color)) {
        let RunStyle { color, highlight, bold: _, italic: _, underline: _, font_size: _, font_family: _, baseline: _, language: _, alternative_language: _ } = style;
        if let Some(color) = color { run(ColorPlace { role: ColorUse::Text, cell, piece }, color); }
        if let Some(color) = highlight { run(ColorPlace { role: ColorUse::Highlight, cell, piece }, color); }
    }
} }
walk_colors!(colors, effect_colors, word_colors, style_colors, str);
walk_colors!(colors_mut, effect_colors_mut, word_colors_mut, style_colors_mut, String, mut);

/// Every slide (0), layout (1) and master (2) of a deck with its ID, its background and its elements. The masters of notes and handouts are not visited: they
/// have a theme of their own.
fn deck_parts_mut(deck: &mut Deck, run: &mut impl FnMut((usize, &str), Option<&mut String>, &mut [Element])) {
    for slide in &mut deck.slides { run((0, slide.id.as_str()), Some(&mut slide.background), &mut slide.elements); }
    let Some(design) = &mut deck.design else { return; };
    for layout in &mut design.layouts { run((1, layout.id.as_str()), layout.background.as_mut(), &mut layout.elements); }
    for master in &mut design.masters { run((2, master.id.as_str()), Some(&mut master.background), &mut master.elements); }
}

/// Every color of the parts of `deck_parts_mut`, with the part and the element that has it, also one in a group. The background of a part has no element: its ID
/// is empty.
pub(crate) fn deck_colors_mut(deck: &mut Deck, run: &mut impl FnMut((usize, &str), &str, ColorPlace, &mut String)) {
    fn visit(elements: &mut [Element], run: &mut impl FnMut(&str, ColorPlace, &mut String)) {
        for element in elements {
            let id = element.bounds().0.to_owned();
            colors_mut(element, &mut |place, color| run(&id, place, color));
            if let Element::Group { children, .. } = element { visit(children, run); }
        }
    }
    deck_parts_mut(deck, &mut |part, background, elements| {
        if let Some(color) = background { run(part, "", ColorPlace::PAGE, color); }
        visit(elements, &mut |id, place, color| run(part, id, place, color));
    });
}

/// Gives a deck another theme. Every color with the digits of a color of the theme before gets the name of its slot, and every text without a font that
/// of the theme. Single words and the words of a cell that have the digits of `@lt1` or `@dk1` keep them: with the name they would be taken for the ink that
/// composing chooses, and get another one. The fill of such a cell keeps its digits too, so that the words can still be read on it. A slide, a layout or a master whose master has a theme of its own stays as it is, and so do the masters of notes
/// and handouts.
pub fn apply_theme(mut deck: Deck, mut theme: Theme) -> Result<Deck> {
    validate_theme(&theme)?;
    let before = deck.design.clone().unwrap_or_default();
    theme.fonts.after_edit(&before.theme.fonts);
    let owned = |layout: &SlideLayout| before.master_of(layout).is_some_and(|master| master.theme.is_some());
    let apart: BTreeSet<(usize, String)> = deck.slides.iter().filter(|slide| before.layout_or_first(slide.layout_id.as_deref()).is_some_and(owned)).map(|slide| (0, slide.id.clone()))
        .chain(before.layouts.iter().filter(|layout| owned(layout)).map(|layout| (1, layout.id.clone())))
        .chain(before.masters.iter().filter(|master| master.theme.is_some()).map(|master| (2, master.id.clone()))).collect();
    deck.design.get_or_insert_with(|| Design::starter((deck.width, deck.height))).theme = theme;
    // Before the colors below are bound to the theme: a color that somebody chose is still told from white there.
    crate::design_presets::settle_ink(&mut deck, &before)?;
    let own_ink = |place: ColorPlace, color: &str| place.role == ColorUse::Text && (place.cell.is_some() || place.piece.is_some())
        && ["lt1", "dk1"].iter().any(|slot| before.theme.colors.get(*slot).is_some_and(|value| value.eq_ignore_ascii_case(color)));
    let bind = |place: ColorPlace, color: &mut String| {
        // The core chooses the colors of labels by what they stand on.
        if place.role == ColorUse::ChartLabel || own_ink(place, color) { return; }
        if let Some((key, _)) = before.theme.colors.iter().find(|(_, value)| value.eq_ignore_ascii_case(color)) { *color = format!("@{key}"); }
    };
    fn visit(elements: &mut [Element], own_ink: &impl Fn(ColorPlace, &str) -> bool, bind: &impl Fn(ColorPlace, &mut String)) {
        for element in elements {
            let mut kept = BTreeSet::new();
            colors(element, &mut |place, color| if place.cell.is_some() && own_ink(place, color) { kept.insert(place.cell); });
            colors_mut(element, &mut |place, color| if place.role != ColorUse::Fill || !kept.contains(&place.cell) { bind(place, color); });
            match element {
                // A shape without a font of its own has the one of the theme already.
                Element::Text { format, bold, .. } => if format.font_family.is_none() { format.font_family = Some(if *bold { "@major" } else { "@minor" }.into()); },
                Element::Group { children, .. } => visit(children, own_ink, bind),
                _ => {}
            }
        }
    }
    deck_parts_mut(&mut deck, &mut |(kind, id), background, elements| {
        if apart.contains(&(kind, id.to_owned())) { return; }
        if let Some(color) = background { bind(ColorPlace::PAGE, color); }
        visit(elements, &own_ink, &bind);
    });
    // After it: a cell whose fill had the digits of the accent color stands on the accent color of the new theme.
    crate::composition_table::settle_inks(&mut deck, &before);
    validate_deck(&deck)?; Ok(deck)
}

/// The background that a slide shows: its own or, when it inherits, its layout's, else that layout's master's. As for
/// `slide_theme`, a slide without a layout of its own uses the first layout.
pub fn slide_background<'a>(slide: &'a Slide, design: Option<&'a Design>) -> &'a str {
    if !slide.inherit_background { return &slide.background; }
    let layout = design.and_then(|design| design.layout_or_first(slide.layout_id.as_deref()));
    let master = design.zip(layout).and_then(|(design, layout)| design.master_of(layout));
    layout.and_then(|layout| layout.background.as_deref()).or_else(|| master.map(|master| master.background.as_str())).unwrap_or(&slide.background)
}

/// The hue of a color in degrees, and how strong the color is: 0 for a gray, 1 for a pure one.
pub(crate) fn hue(color: &str, theme: Option<&Theme>) -> Option<(f64, f64)> {
    let [red, green, blue] = crate::native_color::unit(rgb(color, theme)?);
    let most = red.max(green).max(blue);
    let strength = most - red.min(green).min(blue);
    if strength == 0.0 { return Some((0.0, 0.0)); }
    let sixth = if most == red { (green - blue) / strength } else if most == green { 2.0 + (blue - red) / strength } else { 4.0 + (red - green) / strength };
    Some(((sixth * 60.0).rem_euclid(360.0), strength))
}

pub fn resolve_color(value: &str, theme: Option<&Theme>) -> String {
    value.strip_prefix('@').and_then(|key| theme.and_then(|theme| theme.colors.get(key)).cloned().or_else(|| Theme::default().colors.get(key).cloned())).unwrap_or_else(|| value.into())
}

/// The channels of a color in a theme, and none for `none` and for what is no color.
pub(crate) fn rgb(value: &str, theme: Option<&Theme>) -> Option<[u8; 3]> { crate::native_color::digits(&resolve_color(value, theme)) }

/// The WCAG contrast of two colors in a theme, and none if one of them is no color.
pub(crate) fn contrast(ink: &str, ground: &str, theme: Option<&Theme>) -> Option<f64> {
    use crate::native_color::{linear, luminance, unit};
    let light = |color: &str| rgb(color, theme).map(|channels| luminance(unit(channels).map(linear)));
    let (ink, ground) = (light(ink)?, light(ground)?);
    Some((ink.max(ground) + 0.05) / (ink.min(ground) + 0.05))
}

pub fn master_theme<'a>(design: &'a Design, master_id: &str) -> &'a Theme {
    design.masters.iter().find(|master| master.id == master_id).and_then(|master| master.theme.as_ref()).unwrap_or(&design.theme)
}

pub fn slide_theme<'a>(slide: &Slide, design: Option<&'a Design>) -> Option<&'a Theme> {
    design.map(|design| layout_theme(design, slide.layout_id.as_deref()))
}

/// The theme of the slides that name this layout, or none.
pub(crate) fn layout_theme<'a>(design: &'a Design, id: Option<&str>) -> &'a Theme {
    design.layout_or_first(id).map_or(&design.theme, |layout| master_theme(design, &layout.master_id))
}

pub fn set_master_theme(mut deck: Deck, master_id: &str, theme: Option<Theme>) -> Result<Deck> {
    if let Some(theme) = &theme { validate_theme(theme)?; }
    let before = deck.design.clone().unwrap_or_default();
    let design = deck.design.as_mut().ok_or_else(|| Error::Invalid("master not found".into()))?;
    let inherited = design.theme.fonts.clone();
    let master = design.masters.iter_mut().find(|master| master.id == master_id).ok_or_else(|| Error::Invalid("master not found".into()))?;
    master.theme = theme.map(|mut theme| { theme.fonts.after_edit(master.theme.as_ref().map_or(&inherited, |previous| &previous.fonts)); theme });
    crate::design_presets::settle_ink(&mut deck, &before)?;
    crate::composition_table::settle_inks(&mut deck, &before);
    validate_deck(&deck)?;
    Ok(deck)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slide_has_the_layout_that_it_names_or_the_first_one() {
        let mut design = Design::default();
        let found = |design: &Design, id: Option<&str>| design.layout_or_first(id).map(|layout| layout.id.clone());
        assert_eq!(found(&design, Some("section")).as_deref(), Some("section"));
        for id in [None, Some("unknown")] { assert_eq!(found(&design, id).as_deref(), Some("blank"), "{id:?}"); }
        assert_eq!(design.master_of(&design.layouts[0]).map(|master| master.id.as_str()), Some("master-1"));
        design.layouts[0].master_id = "unknown".into();
        assert!(design.master_of(&design.layouts[0]).is_none());
        design.layouts.clear();
        for id in [None, Some("section")] { assert_eq!(found(&design, id), None, "{id:?}"); }
    }

    #[test]
    fn a_color_has_channels_and_a_contrast_in_its_theme() {
        let mut theme = Theme::default(); theme.colors.insert("accent1".into(), "0a1B2c".into());
        for (color, theme, expected) in [("0a1B2c", None, [10, 27, 44]), ("@accent1", Some(&theme), [10, 27, 44]), ("@accent1", None, [8, 127, 115])] {
            assert_eq!(rgb(color, theme), Some(expected), "{color}");
            assert_eq!(hue(color, theme), hue(&resolve_color(color, theme), None), "{color}");
        }
        for color in ["none", "", "FFF", "FFFFFF00", "+1+2+3", "12zz34", "\u{e9}\u{e9}\u{e9}", "@unknown"] {
            assert_eq!((rgb(color, Some(&theme)), hue(color, None)), (None, None), "{color}");
            assert_eq!((contrast(color, "FFFFFF", None), contrast("FFFFFF", color, None)), (None, None), "{color}");
        }
        for (ink, ground, expected) in [("000000", "FFFFFF", 21.0), ("767676", "@lt1", 4.542224959605253), ("@accent1", "@lt1", 4.890961284810686), ("@accent2", "@dk1", 3.7996156323661214)] {
            for ratio in [contrast(ink, ground, None), contrast(ground, ink, None)] { assert!((ratio.unwrap() - expected).abs() < 1e-12, "{ink} on {ground}: {ratio:?}"); }
        }
    }

    /// The digits of each color in these elements are used once, so the text of an element tells how many it has.
    #[test]
    fn every_color_of_an_element_has_a_place_of_its_own() {
        use serde_json::{json, Value};
        let mut last = 0xA0_0000;
        let mut color = || { last += 1; format!("{last:06X}") };
        let mut words = || json!({"paragraphs":[
            {"bullet":"bullet","bullet_color":color(),"runs":[{"text":"One","style":{"color":color(),"highlight":color()}},{"text":"two","style":{"color":color()}}]},
            {"bullet":"bullet","bullet_color":color(),"runs":[{"text":"Three","style":{"highlight":color()}}]}]});
        let formats: Vec<Value> = (0..3).map(|_| words()).collect();
        let visual = json!({"gradient":{"kind":"linear","angle":0,"stops":[{"offset":0,"color":color(),"opacity":1},{"offset":1,"color":color(),"opacity":1}]},
            "shadow":{"color":color(),"opacity":1,"blur":1,"distance":1,"angle":0},"glow":{"color":color(),"opacity":1,"radius":1}});
        let elements = [
            json!({"type":"text","text":"One","font_size":20,"bold":false,"color":color(),"format":formats[0],"visual":visual}),
            json!({"type":"rect","fill":color(),"visual":visual}),
            json!({"type":"polygon","points":[[0,0],[1,0],[1,1]],"fill":color(),"stroke":color(),"stroke_width":1,"visual":visual}),
            json!({"type":"shape","preset":"rect","fill":color(),"stroke":color(),"stroke_width":1,"text":"One","font_size":20,"bold":false,"color":color(),"format":formats[1],"visual":visual}),
            json!({"type":"connector","color":color(),"stroke_width":1,"arrow":false,"visual":visual}),
            json!({"type":"picture","base64":"","mime_type":"image/png","alt":"","visual":visual}),
            json!({"type":"group","view_width":1,"view_height":1,"children":[],"visual":visual}),
            json!({"type":"chart","kind":"column","categories":["A"],"series":[{"name":"One","values":[1],"color":color()},{"name":"Two","values":[1],"color":color()}],
                "options":{"style":{"text_color":color(),"fall_color":color(),"label_colors":[color(),color()]}}}),
            json!({"type":"table","rows":[["One","Two"]],"font_size":20,"format":{"cells":[
                {"row":0,"column":0,"style":{"fill":color(),"outline":{"color":color(),"width":1},"text_style":{"color":color(),"highlight":color()},"text_format":formats[2]}},
                {"row":0,"column":1,"style":{"fill":color(),"text_style":{"color":color()}}}]}}),
        ];
        for mut value in elements {
            for (field, number) in [("x", 0), ("y", 0), ("width", 100), ("height", 100)] { value[field] = json!(number); }
            value["id"] = json!("element");
            let kind = value["type"].clone();
            let mut element: Element = serde_json::from_value(value).unwrap_or_else(|error| panic!("{kind}: {error}"));
            let written = serde_json::to_string(&element).unwrap().matches("\"A0").count();
            let (mut read, mut changed) = (Vec::new(), Vec::new());
            colors(&element, &mut |place, color| read.push((place, color.to_owned())));
            colors_mut(&mut element, &mut |place, color| changed.push((place, color.clone())));
            assert!(written > 0 && read.len() == written, "{kind}: {read:?}");
            assert_eq!(read, changed, "{kind}");
            assert_eq!(read.iter().map(|(place, _)| place).collect::<BTreeSet<_>>().len(), written, "{kind}: {read:?}");
        }
    }

    #[test]
    fn color_slot_resolves_through_the_active_scope() {
        let mut map = ColorMap::default();
        assert!(map.set("bg1", "dk1"));
        map.scope(|| assert_eq!(color_slot("bg1"), "dk1"));
        ColorMap::default().scope(|| assert_eq!(color_slot("bg1"), "lt1"));
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "active ColorMap scope")]
    fn color_slot_without_a_scope_is_a_programming_error() {
        color_slot("bg1");
    }
}