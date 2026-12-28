//! Static scene projection. Text uses the same cosmic-text shaping/wrapping
//! primitives as layout measurement, with installed-font outlines.
//! Unsupported effects/chart options fail closed. Returned SVG is generated
//! solely from validated types; there is no arbitrary-SVG rendering endpoint.
//!
//! Shapes: all catalog presets plus can/cloud, from their definitions in the
//! standard (`preset_shapes`). Supports polygons/curves, connectors, groups,
//! rotation/flips, fill opacity, gradients, picture crop/masks, master/layout
//! artwork and inherited backgrounds. Generated shadow/glow/soft-edge filters
//! and mirrored reflections are warned approximations. Eight default WordArt
//! presets warp shaped glyph outlines; PDF semantic text remains searchable.
//! Effect work is preflighted at output scale within 32 MiB and 8192px edges.
//! Rich text supports installed-font shaping, wrap/alignment, run
//! color/size/weight/style, underline/highlight/baseline and paragraph spacing.
//! Tabs reach the paragraph's own stops or the next whole inch, as in PowerPoint;
//! in table cells, chart labels and text that is not left-aligned they are warned
//! approximations. Lines hang from their left margin with the bullet in front of
//! it; the bullet of centred or right-aligned text is a warned approximation.
//! Fields use cached display text. Text overflow clips with an explicit warning.
//! Tables use core dimension/merge/padding/style resolution, not equal-cell math.
//! Charts use Plotters primitives for all 24 accepted families. 3D uses a warned
//! 2D projection; combo axes share one plot with independently scaled values.
//! Histogram counts and box quartiles derive from raw samples, never caches.
//! Hierarchies use stable proportional slice-and-dice / angular projections,
//! not squarification; parent labels overlay regions. Preview layout is warned.
//! Cartesian statistics use a shared bounded SVD/axis projection. Unsupported
//! numeric formats warn and use General, without changing native format codes.
//! Fonts are installed or already licensed document-local faces, never fetched.
//! Text is outlined; SVG pictures retain the explicit sanitized raster fallback.
use crate::{
    design::Theme,
    export_static::{RenderWarning, MAX_SVG_BYTES},
    model::{validate_deck, Deck, Element, TextAlign, TextFormat, VerticalAlign},
    paragraph_lines::{Lines, INDENT},
    rich_text::{RunStyle, Spacing},
    visual::{Gradient, VisualStyle},
    Error, Result,
};
use cosmic_text::{
    Align, Attrs, Buffer, Family, FontSystem, LayoutGlyph, Metrics, Shaping,
};
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    sync::{Mutex, OnceLock},
};
use xmlwriter::{Options, XmlWriter};

static FONTS: OnceLock<Mutex<FontSystem>> = OnceLock::new();
/// What the pictures of one page may take once they are decoded.
pub(crate) const MAX_PICTURE_BYTES: usize = 32 * 1024 * 1024;

pub struct RenderedSlide {
    pub svg: String,
    pub warnings: Vec<RenderWarning>,
    pub(crate) effects_omitted: bool,
    /// What the pictures of the page take once they are decoded, and what the layers of its effects take, as their limits count it.
    pub(crate) picture_bytes: usize,
    pub(crate) effect_bytes: usize,
    pub(crate) text: Vec<RenderedText>,
    pub(crate) objects: Vec<(String, String)>,
}

pub(crate) const THEME_FONT_UNSET: &str = "THEME_FONT_UNSET";

/// Collapses the THEME_FONT_UNSET warnings that share a page, scope and message into one at the position of the first; its `element_ids`
/// list the text elements. A warning for a single element stays as it is.
pub(crate) fn summarize_theme_font_notices(warnings: Vec<RenderWarning>) -> Vec<RenderWarning> {
    type Key = (usize, Option<String>, String);
    let mut groups: std::collections::BTreeMap<Key, Vec<String>> = std::collections::BTreeMap::new();
    for warning in warnings.iter().filter(|warning| warning.code == THEME_FONT_UNSET) {
        let ids = groups.entry((warning.page_index, warning.scope.clone(), warning.message.clone())).or_default();
        if !ids.contains(&warning.element_id) { ids.push(warning.element_id.clone()); }
    }
    let mut emitted: BTreeSet<Key> = BTreeSet::new();
    let mut summarized = Vec::with_capacity(warnings.len());
    for warning in warnings {
        if warning.code != THEME_FONT_UNSET { summarized.push(warning); continue; }
        let key = (warning.page_index, warning.scope.clone(), warning.message.clone());
        if !emitted.insert(key.clone()) { continue; }
        let ids = &groups[&key];
        summarized.push(if ids.len() == 1 { warning } else { RenderWarning { element_id: String::new(), element_ids: ids.clone(), ..warning } });
    }
    summarized
}

pub(crate) struct RenderedText {
    pub element_id: String,
    pub scope: String,
    pub svg_id: String,
    pub glyphs: Vec<RenderedGlyph>,
    frame: [f64; 4],
    /// Left, top, width and height of the area in which the text may appear, seen from `frame`.
    visible: [f64; 4],
    warped: bool,
}

impl RenderedText {
    pub(crate) fn occupied_bounds(&self) -> Option<kurbo::Rect> {
        let [x, y, width, height] = self.frame;
        let [left, top, visible_width, visible_height] = self.visible;
        if self.warped { return Some(kurbo::Rect::new(x, y, x + width, y + height)); }
        self.glyphs.iter().filter(|glyph| !glyph.text.chars().all(char::is_whitespace))
            .map(|glyph| kurbo::Rect::new(glyph.origin[0], glyph.origin[1] - glyph.size, glyph.origin[0] + glyph.width, glyph.origin[1] + glyph.size * 0.15))
            .reduce(|bounds, next| bounds.union(next))
            .map(|bounds| bounds.intersect(kurbo::Rect::new(left, top, left + visible_width, top + visible_height)) + kurbo::Vec2::new(x, y))
            .filter(|bounds| bounds.width() > 0.0 && bounds.height() > 0.0)
    }
}

pub(crate) struct RenderedGlyph {
    pub text: String,
    pub origin: [f64; 2],
    pub size: f64,
    pub width: f64,
}

/// Full-deck validation precedes rendering, even for one selected page.
/// Preview limits: 200000 text scalars, 100000 geometry points, 8 MiB SVG,
/// 32 MiB decoded embedded pixels per selected page. No external references.
pub fn render_slide_svg(
    deck: &Deck,
    page_index: usize,
    transparent: bool,
) -> Result<RenderedSlide> {
    validate_deck(deck)?;
    render_validated(deck, page_index, transparent)
}

pub fn render_element_preview(element: &Element, theme: Option<&Theme>) -> Result<serde_json::Value> {
    if !matches!(element, Element::Chart { .. } | Element::Text { .. } | Element::Shape { .. }) { return Err(Error::Unsupported("preview accepts typed chart/text/shape only".into())); }
    let (_, _, _, width, height) = element.bounds();
    let mut value = serde_json::to_value(element)?;
    value["x"] = serde_json::json!(0); value["y"] = serde_json::json!(0);
    let mut deck: Deck = serde_json::from_value(serde_json::json!({"version":1,"title":"Read-only preview","width":width.ceil().max(320.0) as u32,"height":height.ceil().max(320.0) as u32,"slides":[{"id":"preview","title":"Preview","background":"FFFFFF","notes":"","elements":[value]}]}))?;
    let fallback = Theme::default();
    let theme = theme.unwrap_or(&fallback);
    crate::chart_style::complete_element(&mut deck.slides[0].elements[0], theme);
    validate_deck(&deck)?;
    crate::design::validate_theme(theme)?;
    let mut budget = EffectBudget::default();
    filter_budget(&deck.slides[0].elements[0], 1.0, 1.0, 1, &mut budget)?;
    budget.check("preview", 1.0)?;
    let mut fonts = FONTS.get_or_init(|| Mutex::new(crate::fonts::system())).lock().map_err(|_| Error::Invalid("render font state unavailable".into()))?;
    let mut scene = Scene { writer: XmlWriter::new(Options { indent: xmlwriter::Indent::None, ..Default::default() }), theme, fonts: &mut fonts, page_index: 0, warnings: vec![], omit_effects: false, sequence: 0, path_bytes: 0, scope: "slide".into(), text: vec![], objects: vec![], mirrored: false, turned_back: None };
    scene.writer.start_element("svg"); scene.writer.write_attribute("xmlns", "http://www.w3.org/2000/svg"); scene.writer.write_attribute("xmlns:xlink", "http://www.w3.org/1999/xlink");
    scene.writer.write_attribute("width", &width); scene.writer.write_attribute("height", &height); scene.writer.write_attribute("viewBox", &format!("0 0 {width} {height}"));
    scene.element(&crate::autofit::drawn(&deck.slides[0].elements[0]))?;
    scene.writer.end_element();
    let svg = scene.writer.end_document();
    if svg.len() > MAX_SVG_BYTES { return Err(Error::Limit("preview SVG > 8 MiB".into())); }
    Ok(serde_json::json!({"svg":svg,"warnings":scene.warnings,"office_parity_verified":false}))
}

pub(crate) fn render_validated(
    deck: &Deck,
    page_index: usize,
    transparent: bool,
) -> Result<RenderedSlide> {
    render_at_scale(deck, page_index, transparent, 1.0)
}

pub(crate) fn render_at_scale(
    deck: &Deck,
    page_index: usize,
    transparent: bool,
    scale: f64,
) -> Result<RenderedSlide> {
    render_with_effect_policy(deck, page_index, transparent, scale, EffectPolicy::Strict)
}

pub(crate) fn render_preview_at_scale(
    deck: &Deck,
    page_index: usize,
    transparent: bool,
    scale: f64,
) -> Result<RenderedSlide> {
    render_with_effect_policy(deck, page_index, transparent, scale, EffectPolicy::Preview)
}

#[derive(Clone, Copy)]
pub(crate) enum EffectPolicy { Strict, Preview, Preflight, DeliveryPdf, Opened }

pub(crate) fn render_layers(deck: &Deck, page_index: usize) -> Result<Vec<(String, &[Element])>> {
    let slide = deck.slides.get(page_index)
        .ok_or_else(|| Error::Invalid("render page index out of range".into()))?;
    Ok(slide_layers(deck, slide))
}

/// The master, layout and slide content of `slide` in the order they are painted. A slide that hides the background graphics shows neither the
/// shapes of its master nor those of its layout; a layout that hides them shows its own.
pub(crate) fn slide_layers<'a>(deck: &'a Deck, slide: &'a crate::model::Slide) -> Vec<(String, &'a [Element])> {
    let layout = deck.design.as_ref().and_then(|design| {
        slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id))
            .or_else(|| design.layouts.first())
    });
    let master = layout.and_then(|layout| deck.design.as_ref()?.masters.iter().find(|master| master.id == layout.master_id));
    master.filter(|_| !slide.hide_master_graphics && !layout.is_some_and(|layout| layout.hides_master())).map(|master| (format!("master:{}", master.id), master.elements.as_slice())).into_iter()
        .chain(layout.filter(|_| !slide.hide_master_graphics).map(|layout| (format!("layout:{}", layout.id), layout.elements.as_slice())))
        .chain(std::iter::once(("slide".into(), slide.elements.as_slice()))).collect()
}

fn page_effect_budget(deck: &Deck, page_index: usize, scale: f64) -> Result<EffectBudget> {
    if !scale.is_finite() || !(0.01..=16.0).contains(&scale) {
        return Err(Error::Invalid("effect budget scale must be in 0.01..=16".into()));
    }
    let layers = render_layers(deck, page_index)?;
    let mut budget = EffectBudget::default();
    for (index, (_, layer)) in layers.iter().enumerate() {
        for element in *layer {
            if index + 1 < layers.len() && matches!(element, Element::Text { format, .. } if format.placeholder.is_some()) { continue; }
            filter_budget(element, scale, scale, 1, &mut budget)
                .map_err(|error| Error::Limit(format!("slide {}: {error}", deck.slides[page_index].id)))?;
        }
    }
    Ok(budget)
}

/// Read-only effect-budget analysis after deck validation. No rendering or
/// font-system initialization; an empty result does not certify renderability.
/// Uses visible slide/used-layout/master layers, skips design placeholders,
/// and rejects expanded-node overflow. Scale is bounded to 0.01..=16.
pub fn effect_budget_warnings(deck: &Deck, page_index: usize, scale: f64) -> Result<Vec<RenderWarning>> {
    validate_deck(deck)?;
    let budget = page_effect_budget(deck, page_index, scale)?;
    Ok(budget.warning(&deck.slides[page_index].id, page_index, scale, None).into_iter().collect())
}

pub(crate) fn validated_authoring_effect_warnings(deck: &Deck, page_indices: &[usize]) -> Result<Vec<RenderWarning>> {
    let scale = 1280.0 / f64::from(deck.width.max(deck.height));
    let mut warnings = Vec::new();
    for &page_index in page_indices {
        match page_effect_budget(deck, page_index, scale) {
            Ok(budget) => warnings.extend(budget.warning(&deck.slides[page_index].id, page_index, scale, None)),
            Err(Error::Limit(message)) => warnings.push(RenderWarning { code: "EFFECT_ANALYSIS_UNAVAILABLE".into(), page_index, element_id: String::new(), element_ids: Vec::new(), scope: None, message: format!("Effect budget prediction unavailable at scale={scale}: {message}. The edit is accepted; actual rendering limits remain enforced.") }),
            Err(error) => return Err(error),
        }
    }
    Ok(warnings)
}

pub(crate) fn render_with_effect_policy(
    deck: &Deck,
    page_index: usize,
    transparent: bool,
    scale: f64,
    policy: EffectPolicy,
) -> Result<RenderedSlide> {
    let _phase = crate::timing::span(crate::timing::Phase::Scene);
    let budget = page_effect_budget(deck, page_index, scale)?;
    let mode = match policy {
        EffectPolicy::Strict => { budget.check(&deck.slides[page_index].id, scale)?; "strict" }
        EffectPolicy::Preview => "preview",
        EffectPolicy::Preflight => "preflight",
        EffectPolicy::DeliveryPdf => "delivery PDF",
        EffectPolicy::Opened => "static export of an opened presentation",
    };
    let warning = budget.warning(&deck.slides[page_index].id, page_index, scale, Some(mode));
    let omit_effects = warning.is_some();
    let slide = deck
        .slides
        .get(page_index)
        .ok_or_else(|| Error::Invalid("render page index out of range".into()))?;
    let fallback = Theme::default();
    let theme = crate::design::slide_theme(slide, deck.design.as_ref()).unwrap_or(&fallback);
    let layers = render_layers(deck, page_index)?;
    let mut characters = 0usize;
    let mut points = 0usize;
    let mut pixels = 0usize;
    for (_, layer) in &layers {
        for element in crate::model::element_list(layer) {
            match element {
                Element::Text { text, .. } | Element::Shape { text, .. } => {
                    characters += text.chars().count()
                }
                Element::Table { rows, .. } => {
                    characters += rows
                        .iter()
                        .flatten()
                        .map(|text| text.chars().count())
                        .sum::<usize>()
                }
                Element::Polygon {
                    points: vertices, ..
                } => points += vertices.len(),
                Element::Picture {
                    base64,
                    mime_type,
                    svg,
                    ..
                } => {
                    let info = crate::media::inspect_raster(base64, mime_type)?;
                    pixels = pixels.saturating_add(info.width as usize * info.height as usize * 4);
                    if svg.is_some() {
                        pixels = pixels.saturating_add(4 * 1024 * 1024);
                    }
                }
                _ => {}
            }
        }
    }
    if characters > 200_000 || points > 100_000 || pixels > MAX_PICTURE_BYTES {
        return Err(Error::Limit(
            "static scene text/geometry/decoded-image budget".into(),
        ));
    }
    let mut fonts = FONTS
        .get_or_init(|| Mutex::new(crate::fonts::system()))
        .lock()
        .map_err(|_| Error::Invalid("render font state unavailable".into()))?;
    let mut document_fonts = crate::fonts::document_system(&fonts, deck)?;
    let fonts = document_fonts.as_mut().unwrap_or(&mut fonts);
    let mut scene = Scene {
        writer: XmlWriter::new(Options {
            indent: xmlwriter::Indent::None,
            ..Default::default()
        }),
        theme,
        fonts,
        page_index,
        warnings: warning.into_iter().collect(),
        omit_effects,
        sequence: 0,
        path_bytes: 0,
        scope: String::new(),
        text: Vec::new(),
        objects: Vec::new(),
        mirrored: false,
        turned_back: None,
    };
    scene.writer.start_element("svg");
    scene
        .writer
        .write_attribute("xmlns", "http://www.w3.org/2000/svg");
    scene
        .writer
        .write_attribute("xmlns:xlink", "http://www.w3.org/1999/xlink");
    scene.writer.write_attribute("width", &deck.width);
    scene.writer.write_attribute("height", &deck.height);
    scene
        .writer
        .write_attribute("viewBox", &format!("0 0 {} {}", deck.width, deck.height));
    if !transparent {
        let background = crate::design::rendered_background(slide, deck.design.as_ref());
        scene.rectangle(
            [0.0, 0.0, deck.width as f64, deck.height as f64],
            &scene.color(background),
            None,
        );
    }
    for (index, (scope, layer)) in layers.iter().enumerate() {
        scene.scope.clone_from(scope);
        for element in *layer {
            if index + 1 < layers.len()
                && matches!(element,Element::Text {format,..} if format.placeholder.is_some())
            {
                continue;
            }
            scene.element(&crate::autofit::drawn(&crate::fields::display_element(element, page_index + 1)))?;
        }
    }
    scene.writer.end_element();
    let svg = scene.writer.end_document();
    if svg.len() > MAX_SVG_BYTES {
        return Err(Error::Limit("render SVG > 8 MiB".into()));
    }
    Ok(RenderedSlide {
        svg,
        warnings: scene.warnings,
        effects_omitted: omit_effects,
        picture_bytes: pixels,
        effect_bytes: if omit_effects { 0 } else { budget.bytes as usize },
        text: scene.text,
        objects: scene.objects,
    })
}

struct Scene<'a> {
    writer: XmlWriter,
    theme: &'a Theme,
    fonts: &'a mut FontSystem,
    page_index: usize,
    warnings: Vec<RenderWarning>,
    omit_effects: bool,
    sequence: usize,
    path_bytes: usize,
    scope: String,
    text: Vec<RenderedText>,
    objects: Vec<(String, String)>,
    /// The groups around the element that is drawn mirror it an odd number of times.
    mirrored: bool,
    /// The width of a frame whose text is mirrored once more about the middle, so that it reads as it should.
    turned_back: Option<f64>,
}
impl Scene<'_> {
    fn color(&self, value: &str) -> String {
        if value == "none" {
            return value.into();
        }
        format!(
            "#{}",
            value
                .strip_prefix('@')
                .and_then(|key| self.theme.colors.get(key))
                .map_or(value, String::as_str)
        )
    }
    fn warning(&mut self, id: &str, code: &str, message: impl Into<String>) {
        let message = message.into();
        if !self.warnings.iter().any(|warning| {
            warning.element_id == id && warning.scope.as_deref() == Some(self.scope.as_str()) && warning.code == code && warning.message == message
        }) {
            self.warnings.push(RenderWarning {
                code: code.into(),
                page_index: self.page_index,
                element_id: id.into(),
                element_ids: Vec::new(),
                scope: Some(self.scope.clone()),
                message,
            });
        }
    }
    fn identity(&mut self) -> String {
        self.sequence += 1;
        format!("g35-{}", self.sequence)
    }
    fn rectangle(&mut self, bounds: [f64; 4], fill: &str, outline: Option<(&str, f64)>) {
        self.writer.start_element("rect");
        for (name, value) in ["x", "y", "width", "height"].into_iter().zip(bounds) {
            self.writer.write_attribute(name, &value);
        }
        self.writer.write_attribute("fill", fill);
        if let Some((color, width)) = outline {
            self.writer.write_attribute("stroke", color);
            self.writer.write_attribute("stroke-width", &width);
        }
        self.writer.end_element();
    }
    fn clip(&mut self, area: [f64; 4]) {
        let id = self.identity();
        self.writer.start_element("defs");
        self.writer.start_element("clipPath");
        self.writer.write_attribute("id", &id);
        self.rectangle(area, "#FFFFFF", None);
        self.writer.end_element();
        self.writer.end_element();
        self.writer.start_element("g");
        self.writer
            .write_attribute("clip-path", &format!("url(#{id})"));
    }
    fn fill(&mut self, fill: &str, visual: &VisualStyle) -> String {
        let Some(gradient) = &visual.gradient else {
            return self.color(fill);
        };
        let id = self.identity();
        self.writer.start_element("defs");
        match gradient {
            Gradient::Linear { angle, .. } => {
                self.writer.start_element("linearGradient");
                let radians = angle.to_radians();
                for (name, value) in [
                    ("x1", 0.5 - radians.cos() / 2.0),
                    ("y1", 0.5 - radians.sin() / 2.0),
                    ("x2", 0.5 + radians.cos() / 2.0),
                    ("y2", 0.5 + radians.sin() / 2.0),
                ] {
                    self.writer.write_attribute(name, &value);
                }
            }
            Gradient::Radial { center, .. } => {
                self.writer.start_element("radialGradient");
                self.writer.write_attribute("cx", &center[0]);
                self.writer.write_attribute("cy", &center[1]);
            }
        }
        self.writer.write_attribute("id", &id);
        for stop in gradient.stops() {
            self.writer.start_element("stop");
            self.writer.write_attribute("offset", &stop.offset);
            self.writer
                .write_attribute("stop-color", &self.color(&stop.color));
            self.writer.write_attribute("stop-opacity", &stop.opacity);
            self.writer.end_element();
        }
        self.writer.end_element();
        self.writer.end_element();
        format!("url(#{id})")
    }
    fn primitive(&mut self, name: &str, attributes: &[(&str, String)]) {
        self.writer.start_element(name);
        for (name, value) in attributes { self.writer.write_attribute(*name, value); }
        self.writer.end_element();
    }
    fn effect_filter(&mut self, visual: &VisualStyle, bounds: [f64; 4]) -> Option<String> {
        if visual.shadow.is_none() && visual.glow.is_none() && visual.soft_edge.is_none() { return None; }
        let id = self.identity();
        self.writer.start_element("defs");
        self.writer.start_element("filter");
        self.writer.write_attribute("id", &id);
        self.writer.write_attribute("filterUnits", "userSpaceOnUse");
        self.writer.write_attribute("color-interpolation-filters", "sRGB");
        for (name, value) in ["x", "y", "width", "height"].into_iter().zip(bounds) { self.writer.write_attribute(name, &value); }
        let mut results = Vec::new();
        for (name, color, opacity, blur, offset) in visual.glow.iter().map(|glow| ("glow", glow.color.as_str(), glow.opacity, glow.radius, [0.0, 0.0]))
            .chain(visual.shadow.iter().map(|shadow| ("shadow", shadow.color.as_str(), shadow.opacity, shadow.blur, [shadow.distance * shadow.angle.to_radians().cos(), shadow.distance * shadow.angle.to_radians().sin()]))) {
            self.primitive("feGaussianBlur", &[("in", "SourceAlpha".into()), ("stdDeviation", (blur / 2.0).to_string()), ("result", "blurred".into())]);
            self.primitive("feOffset", &[("in", "blurred".into()), ("dx", offset[0].to_string()), ("dy", offset[1].to_string()), ("result", "offset".into())]);
            self.primitive("feFlood", &[("flood-color", self.color(color)), ("flood-opacity", opacity.to_string()), ("result", "color".into())]);
            self.primitive("feComposite", &[("in", "color".into()), ("in2", "offset".into()), ("operator", "in".into()), ("result", name.into())]);
            results.push(name);
        }
        if let Some(radius) = visual.soft_edge {
            self.primitive("feGaussianBlur", &[("in", "SourceGraphic".into()), ("stdDeviation", (radius / 2.0).to_string()), ("result", "soft".into())]);
        }
        results.push(if visual.soft_edge.is_some() { "soft" } else { "SourceGraphic" });
        self.writer.start_element("feMerge");
        for result in results { self.primitive("feMergeNode", &[("in", result.into())]); }
        self.writer.end_element();
        self.writer.end_element();
        self.writer.end_element();
        Some(id)
    }
    fn reflection(&mut self, source_id: &str, reflection: &crate::visual::Reflection, width: f64, height: f64) {
        let gradient = self.identity();
        let mask = self.identity();
        let padding = reflection.blur * 2.0 + 2.0;
        let filter = self.effect_filter(&VisualStyle { soft_edge: Some(reflection.blur), ..Default::default() }, [-padding, -padding, width + padding * 2.0, height + padding * 2.0]);
        let top = height + reflection.distance;
        self.writer.start_element("defs");
        self.writer.start_element("linearGradient");
        self.writer.write_attribute("id", &gradient);
        self.writer.write_attribute("gradientUnits", "userSpaceOnUse");
        for (name, value) in [("x1", 0.0), ("x2", 0.0), ("y1", top), ("y2", top + height)] { self.writer.write_attribute(name, &value); }
        for (offset, opacity) in [(0.0, reflection.start_opacity), (reflection.end_position, reflection.end_opacity)] {
            self.primitive("stop", &[("offset", offset.to_string()), ("stop-color", "#FFFFFF".into()), ("stop-opacity", opacity.to_string())]);
        }
        self.writer.end_element();
        self.writer.start_element("mask");
        self.writer.write_attribute("id", &mask);
        self.writer.write_attribute("maskUnits", "userSpaceOnUse");
        for (name, value) in [("x", 0.0), ("y", top), ("width", width), ("height", height)] { self.writer.write_attribute(name, &value); }
        self.rectangle([0.0, top, width, height], &format!("url(#{gradient})"), None);
        self.writer.end_element();
        self.writer.end_element();
        self.writer.start_element("g");
        self.writer.write_attribute("mask", &format!("url(#{mask})"));
        self.writer.start_element("g");
        self.writer.write_attribute("transform", &format!("translate(0 {}) scale(1 -1)", height * 2.0 + reflection.distance));
        if let Some(filter) = filter { self.writer.write_attribute("filter", &format!("url(#{filter})")); }
        self.primitive("use", &[("xlink:href", format!("#{source_id}"))]);
        self.writer.end_element();
        self.writer.end_element();
    }
    fn element(&mut self, element: &Element) -> Result<()> {
        let (id, x, y, width, height) = element.bounds();
        let default = VisualStyle::default();
        let visual = element.visual().unwrap_or(&default);
        if visual.hidden {
            return Ok(());
        }
        let mut view;
        let visual = if self.omit_effects {
            view = visual.clone();
            view.shadow = None;
            view.glow = None;
            view.soft_edge = None;
            view.reflection = None;
            &view
        } else { visual };
        if visual.text_warp.is_some() { self.warning(id, "WORDART_APPROXIMATION", "Shaped glyph outlines warped with kurbo subdivision (0.25 local-pixel target, bounded paths); default adjustments only, not Office visual parity. PDF semantic text retained; search/selection geometry, underline and highlight remain unwarped"); }
        let rotation = match element {
            Element::Shape { rotation, .. } => *rotation,
            _ => visual.rotation.unwrap_or(0.0),
        };
        self.writer.start_element("g");
        self.writer.write_attribute("transform",&format!("translate({x} {y}) translate({} {}) rotate({rotation}) scale({} {}) translate({} {})",width/2.0,height/2.0,if visual.flip_h {-1}else{1},if visual.flip_v {-1}else{1},-width/2.0,-height/2.0));
        let object_id = self.identity();
        self.writer.write_attribute("id", &object_id);
        self.objects.push((id.into(), object_id.clone()));
        let effect_id = self.identity();
        let filter = self.effect_filter(visual, effect_bounds(element));
        if filter.is_some() || visual.reflection.is_some() {
            self.warning(id, "EFFECT_APPROXIMATION", "Generated SVG Gaussian shadow/glow/soft-edge and local mirrored reflection approximate DrawingML; PDF may rasterize only effect groups, not the page");
        }
        // Only an effect needs a group of its own. The PDF converter takes 28 groups inside each other at most, and the eight levels that a
        // deck may have came to more with three for each.
        let effect = filter.is_some() || visual.reflection.is_some();
        if effect {
            self.writer.start_element("g");
            self.writer.write_attribute("id", &effect_id);
            if let Some(filter) = filter { self.writer.write_attribute("filter", &format!("url(#{filter})")); }
        }
        // A flip mirrors the form and the pictures and never the words, as in PowerPoint: a text in a shape that is mirrored an odd number of
        // times is mirrored once more. A shape that is flipped from left to right keeps its text upright, and one that is flipped from top to
        // bottom has it upside down and readable.
        let mirrored = self.mirrored ^ visual.flip_h ^ visual.flip_v;
        let words = mirrored && matches!(element, Element::Table { .. } | Element::Chart { .. });
        if words {
            self.writer.start_element("g");
            self.writer.write_attribute("transform", &format!("matrix(-1 0 0 1 {width} 0)"));
        }
        match element {
            Element::Rect { fill, .. } => {
                let paint = self.fill(fill, visual);
                self.writer.start_element("g");
                self.writer
                    .write_attribute("fill-opacity", &visual.opacity.unwrap_or(1.0));
                self.rectangle([0.0, 0.0, width, height], &paint, None);
                self.writer.end_element();
            }
            Element::Polygon {
                points,
                fill,
                stroke,
                stroke_width,
                ..
            } => {
                let path = if let Some(path) = &visual.path {
                    vector_path(path, width, height)
                } else {
                    let mut path = String::new();
                    for (index, point) in points.iter().enumerate() {
                        let _ = write!(
                            path,
                            "{}{} {} ",
                            if index == 0 { "M" } else { "L" },
                            point[0] * width,
                            point[1] * height
                        );
                    }
                    path.push('Z');
                    path
                };
                self.path(&path, fill, stroke, *stroke_width, visual)?;
            }
            Element::Shape {
                preset,
                fill,
                stroke,
                stroke_width,
                text,
                font_size,
                color,
                bold,
                format,
                ..
            } => {
                use crate::preset_shapes::{Fill, LIGHTER};
                for part in shape_outline(preset, width, height, &visual.adjustments)? {
                    let stroke = if part.stroke { stroke } else { "none" };
                    match part.fill {
                        Fill::Normal => self.path(&part.d, fill, stroke, *stroke_width, visual)?,
                        Fill::Lighten if fill == "none" => {}
                        Fill::Lighten => {
                            let lighter = VisualStyle { opacity: Some(LIGHTER * visual.opacity.unwrap_or(1.0)), ..Default::default() };
                            self.path(&part.d, "FFFFFF", stroke, *stroke_width, &lighter)?;
                        }
                        Fill::None => self.path(&part.d, "none", stroke, *stroke_width, &VisualStyle::default())?,
                    }
                }
                self.turned_back = mirrored.then_some(width);
                self.shaped_text(
                    id,
                    text,
                    element.content_frame_in(self.mirrored),
                    *font_size,
                    color,
                    *bold,
                    format,
                    visual.text_warp,
                    Some(element),
                )?;
                self.turned_back = None;
            }
            Element::Text {
                text,
                font_size,
                color,
                bold,
                format,
                ..
            } => {
                self.turned_back = mirrored.then_some(width);
                self.shaped_text(
                    id,
                    text,
                    element.content_frame(),
                    *font_size,
                    color,
                    *bold,
                    format,
                    visual.text_warp,
                    Some(element),
                )?;
                self.turned_back = None;
            }
            Element::Table {
                rows,
                font_size,
                format,
                ..
            } => {
                let columns = crate::table_format::tracks(
                    format.column_widths.as_ref(),
                    rows[0].len(),
                    width,
                )?;
                let heights =
                    crate::table_format::tracks(format.row_heights.as_ref(), rows.len(), height)?;
                let mut top = 0.0;
                for (row_index, row) in rows.iter().enumerate() {
                    let mut left = 0.0;
                    for (column_index, text) in row.iter().enumerate() {
                        let merge = format.merge_at(row_index, column_index);
                        if merge.is_some_and(|region| {
                            (region.row, region.column) != (row_index, column_index)
                        }) {
                            left += columns[column_index];
                            continue;
                        }
                        let cell_width = columns[column_index
                            ..column_index + merge.map_or(1, |region| region.col_span)]
                            .iter()
                            .sum::<f64>();
                        let cell_height = heights
                            [row_index..row_index + merge.map_or(1, |region| region.row_span)]
                            .iter()
                            .sum::<f64>();
                        let style = format.cell_style(row_index, column_index);
                        let outline = style.outline.as_ref();
                        self.rectangle(
                            [left, top, cell_width, cell_height],
                            &self.color(
                                style
                                    .fill
                                    .as_deref()
                                    .unwrap_or(crate::table_format::default_fill(row_index)),
                            ),
                            Some((
                                &self.color(outline.map_or("@lt1", |value| value.color.as_str())),
                                outline.map_or(1.0, |value| value.width),
                            )),
                        );
                        let padding =
                            style
                                .padding
                                .clone()
                                .unwrap_or(crate::table_format::CellPadding {
                                    left: 6.0,
                                    right: 6.0,
                                    top: 6.0,
                                    bottom: 6.0,
                                });
                        let mut text_format = style.text(text);
                        text_format.vertical = style.vertical.unwrap_or(VerticalAlign::Top);
                        let text_width = cell_width - padding.left - padding.right;
                        let text_height = cell_height - padding.top - padding.bottom;
                        if text.contains('\t') && text_format.alignment == TextAlign::Left {
                            self.warning(&format!("{id}[{row_index},{column_index}]"), crate::tabs::TAB_APPROXIMATION, crate::tabs::approximation("a table cell"));
                        }
                        // PowerPoint makes a row higher that is smaller than its padding; here the text has the cell without it.
                        let padded = text_width > 0.0 && text_height > 0.0;
                        self.text(
                            &format!("{id}[{row_index},{column_index}]"),
                            text,
                            if padded { [left + padding.left, top + padding.top, text_width, text_height] } else { [left, top, cell_width, cell_height] },
                            *font_size,
                            crate::table_format::effective_default_color(row_index, style.fill.as_deref(), Some(self.theme)),
                            row_index == 0,
                            &text_format,
                        )?;
                        if !padded && !text.is_empty() {
                            let cell = format!("{id}[{row_index},{column_index}]");
                            self.warnings.retain(|warning| warning.element_id != cell || warning.code != "TEXT_OVERFLOW");
                            self.warning(&cell, "TEXT_OVERFLOW", "Table cell is smaller than its padding and has no room for text; enlarge the table, its rows or its columns, use fewer of them or reduce the cell padding");
                        }
                        left += columns[column_index];
                    }
                    top += heights[row_index];
                }
            }
            Element::Picture {
                base64,
                mime_type,
                crop,
                svg,
                ..
            } => {
                let prepared = svg
                    .as_ref()
                    .map(|svg| crate::vector::prepare_svg(svg))
                    .transpose()?;
                if prepared.is_some() {
                    self.warning(
                        id,
                        "SVG_RASTERIZED",
                        "Sanitized SVG image projected through the core's 1024px PNG renderer",
                    );
                }
                self.clip([0.0, 0.0, width, height]);
                if let Some(mask) = visual.picture_mask {
                    let mask_id = self.identity();
                    self.writer.start_element("defs");
                    self.writer.start_element("clipPath");
                    self.writer.write_attribute("id", &mask_id);
                    let outline = shape_outline(mask.preset(), width, height, &[])?;
                    self.writer.start_element("path");
                    self.writer.write_attribute("d", &outline[0].d);
                    self.writer.end_element();
                    self.writer.end_element();
                    self.writer.end_element();
                    self.writer.start_element("g");
                    self.writer
                        .write_attribute("clip-path", &format!("url(#{mask_id})"));
                }
                let visible_width = 1.0 - crop.left - crop.right;
                let visible_height = 1.0 - crop.top - crop.bottom;
                if visible_width < 0.0001 || visible_height < 0.0001 {
                    return Err(Error::Limit(
                        "static crop magnification exceeds 10000".into(),
                    ));
                }
                let info = crate::media::inspect_raster(base64, mime_type)?;
                let image_ratio = f64::from(info.width) * visible_width / (f64::from(info.height) * visible_height);
                let distortion = (width / height) / image_ratio;
                if distortion.max(1.0 / distortion) > 1.05 {
                    self.warning(id, "IMAGE_ASPECT_DISTORTED", format!("Image frame ratio {:.3} differs from cropped source ratio {image_ratio:.3} by more than 5%; use contain/cover fitting or confirm intentional stretching", width / height));
                }
                self.writer.start_element("image");
                self.writer
                    .write_attribute("x", &(-crop.left * width / visible_width));
                self.writer
                    .write_attribute("y", &(-crop.top * height / visible_height));
                self.writer
                    .write_attribute("width", &(width / visible_width));
                self.writer
                    .write_attribute("height", &(height / visible_height));
                self.writer.write_attribute("preserveAspectRatio", "none");
                self.writer
                    .write_attribute("opacity", &visual.opacity.unwrap_or(1.0));
                let screen = if prepared.is_none() { crate::media::for_screen(base64, mime_type) } else { None };
                self.writer.write_attribute(
                    "xlink:href",
                    &format!(
                        "data:{};base64,{}",
                        if prepared.is_some() {
                            "image/png"
                        } else {
                            mime_type
                        },
                        prepared.as_deref().or(screen.as_deref()).unwrap_or(base64)
                    ),
                );
                self.writer.end_element();
                if visual.picture_mask.is_some() {
                    self.writer.end_element();
                }
                self.writer.end_element();
            }
            Element::Connector {
                color,
                stroke_width,
                arrow,
                flip_v,
                routing,
                ..
            } => {
                let points = routing
                    .as_ref()
                    .map(|route| route.points.clone())
                    .unwrap_or_else(|| {
                        vec![
                            [0.0, if *flip_v { 1.0 } else { 0.0 }],
                            [1.0, if *flip_v { 0.0 } else { 1.0 }],
                        ]
                    });
                let mut path = String::new();
                for (index, point) in points.iter().enumerate() {
                    let _ = write!(
                        path,
                        "{}{} {} ",
                        if index == 0 { "M" } else { "L" },
                        point[0] * width,
                        point[1] * height
                    );
                }
                self.writer.start_element("path");
                self.writer.write_attribute("d", &path);
                self.writer.write_attribute("fill", "none");
                self.writer.write_attribute("stroke", &self.color(color));
                self.writer.write_attribute("stroke-width", stroke_width);
                if routing.as_ref().is_some_and(|route| route.dashed) {
                    self.writer.write_attribute(
                        "stroke-dasharray",
                        &format!("{} {}", stroke_width * 4.0, stroke_width * 3.0),
                    );
                }
                self.writer.end_element();
                if *arrow {
                    self.arrow(
                        points[points.len() - 2],
                        points[points.len() - 1],
                        width,
                        height,
                        *stroke_width,
                        color,
                    )?;
                }
                if routing.as_ref().is_some_and(|route| route.start_arrow) {
                    self.arrow(points[1], points[0], width, height, *stroke_width, color)?;
                }
            }
            Element::Group {
                view_width,
                view_height,
                children,
                ..
            } => {
                self.writer.start_element("g");
                self.writer.write_attribute(
                    "transform",
                    &format!("scale({} {})", width / view_width, height / view_height),
                );
                let around = std::mem::replace(&mut self.mirrored, mirrored);
                for child in children {
                    self.element(child)?;
                }
                self.mirrored = around;
                self.writer.end_element();
            }
            Element::Chart {
                kind,
                categories,
                series,
                options,
                ..
            } => {
                let one_line = self.one_line_labels(id, categories, series, options);
                let (categories, series, options) = one_line.as_ref().map_or((categories, series, options), |(categories, series, options)| (categories, series, options));
                if let Some(look) = crate::chart_style::Look::of(*kind, categories, series, options) { self.styled_chart(id, look, width, height)?; }
                else {
                let svg = chart_svg(
                    *kind, categories, series, options, width, height, self.theme, self.fonts,
                ).map_err(|error| match error {
                    Error::Unsupported(message) => Error::Unsupported(format!("page_index {}, scope {}, chart {id}: {message}",self.page_index,self.scope)),
                    error => error,
                })?;
                if chart_projection::required(series, options) && !kind.is_polar() && !kind.is_extended() && !matches!(kind, crate::model::ChartKind::Radar | crate::model::ChartKind::RadarFilled) {
                    for warning in crate::model::chart_format::compute_chart_presentation(*kind, categories, series, options)?.warnings { self.warning(id, "CHART_PRESENTATION", warning); }
                    if options.legend.is_some_and(|legend| !matches!(legend, crate::model::chart_format::LegendPosition::Bottom | crate::model::chart_format::LegendPosition::Hidden)) { self.warning(id, "CHART_LEGEND_LAYOUT", "Statistical chart preview uses a bottom legend; native legend placement is retained (exported PPTX retains editable native OOXML charts; do not replace with hand-drawn shapes)"); }
                    if options.data_labels.as_ref().and_then(|labels| labels.position).is_some() { self.warning(id, "CHART_LABEL_LAYOUT", "Statistical chart preview places labels by approximate bounds; native placement is retained (exported PPTX retains editable native OOXML charts; do not replace with hand-drawn shapes)"); }
                }
                self.warning(
                    id,
                    "CHART_PREVIEW",
                    "Plotters chart layout; axis/legend placement is not Office parity (exported PPTX retains editable native OOXML charts; do not replace with hand-drawn shapes)",
                );
                if kind.is_3d() {
                    self.warning(id, "CHART_3D_PROJECTED", "Native 3D chart rendered as an explicit 2D data projection; depth and perspective are omitted");
                }
                if matches!(kind, crate::model::ChartKind::Treemap | crate::model::ChartKind::Sunburst) {
                    self.warning(id, "HIERARCHY_LAYOUT", "Stable proportional slice-and-dice treemap / angular sunburst; parent labels overlay data regions, not Office layout");
                }
                self.copy_chart(roxmltree::Document::parse(&svg)?.root_element(), id)?;
                }
            }
        }
        if words { self.writer.end_element(); }
        if effect { self.writer.end_element(); }
        if let Some(reflection) = &visual.reflection { self.reflection(&effect_id, reflection, width, height); }
        self.writer.end_element();
        Ok(())
    }
    /// The labels of a chart with a space for each tab and line break, `None` for a chart that has none. A label is drawn on one line;
    /// authoring refuses a line break in it (`chart_format::require_one_line`), so one comes from an opened file.
    fn one_line_labels(&mut self, id: &str, categories: &[String], series: &[crate::model::ChartSeries], options: &crate::model::ChartOptions) -> Option<(Vec<String>, Vec<crate::model::ChartSeries>, crate::model::ChartOptions)> {
        let places = |marks: &[char]| crate::model::chart_format::labels(categories, series, options).into_iter().filter(|(_, label)| label.contains(marks)).map(|(place, _)| place).collect::<Vec<_>>().join(", ");
        let (tabs, breaks) = (places(&['\t']), places(&['\n', '\r']));
        if tabs.is_empty() && breaks.is_empty() { return None; }
        if !tabs.is_empty() { self.warning(id, crate::tabs::TAB_APPROXIMATION, format!("A tab in a chart label ({tabs}) is drawn as a space; PowerPoint may place the text after it elsewhere (the exported PPTX keeps the tab). Use a space instead")); }
        if !breaks.is_empty() { self.warning(id, "CHART_LABEL_LINE_BREAK", format!("A line break in a chart label ({breaks}) is drawn as a space; PowerPoint may draw the label on several lines (the exported PPTX keeps the line break)")); }
        let one_line = |label: &mut String| *label = label.replace("\r\n", " ").replace(['\t', '\n', '\r'], " ");
        let (mut categories, mut series, mut options) = (categories.to_vec(), series.to_vec(), options.clone());
        categories.iter_mut().chain(series.iter_mut().map(|entry| &mut entry.name)).chain(options.hierarchy.iter_mut().flat_map(|hierarchy| hierarchy.paths.iter_mut().flatten())).for_each(one_line);
        Some((categories, series, options))
    }
    fn path(
        &mut self,
        path: &str,
        fill: &str,
        stroke: &str,
        stroke_width: f64,
        visual: &VisualStyle,
    ) -> Result<()> {
        self.path_bytes += path.len() + 256;
        if self.path_bytes > MAX_SVG_BYTES / 2 {
            return Err(Error::Limit("static path budget".into()));
        }
        let paint = self.fill(fill, visual);
        self.writer.start_element("path");
        self.writer.write_attribute("d", path);
        self.writer.write_attribute("fill", &paint);
        self.writer
            .write_attribute("fill-opacity", &visual.opacity.unwrap_or(1.0));
        self.writer.write_attribute("stroke", &self.color(stroke));
        self.writer.write_attribute("stroke-width", &stroke_width);
        self.writer.write_attribute("stroke-linejoin", "round");
        self.writer.end_element();
        Ok(())
    }
    fn arrow(
        &mut self,
        from: [f64; 2],
        to: [f64; 2],
        width: f64,
        height: f64,
        stroke: f64,
        color: &str,
    ) -> Result<()> {
        let angle = ((to[1] - from[1]) * height).atan2((to[0] - from[0]) * width);
        let length = stroke * 4.0;
        let end = [to[0] * width, to[1] * height];
        let path = format!(
            "M{} {} L{} {} L{} {} Z",
            end[0],
            end[1],
            end[0] - length * angle.cos() + length * 0.4 * angle.sin(),
            end[1] - length * angle.sin() - length * 0.4 * angle.cos(),
            end[0] - length * angle.cos() - length * 0.4 * angle.sin(),
            end[1] - length * angle.sin() + length * 0.4 * angle.cos()
        );
        self.path(&path, color, color, 0.0, &VisualStyle::default())
    }
    fn family(&self, text: &str, requested: Option<&str>) -> String {
        crate::fonts::requested_family(text, requested, self.theme).to_owned()
    }
    fn text(
        &mut self,
        id: &str,
        text: &str,
        bounds: [f64; 4],
        size: f64,
        color: &str,
        bold: bool,
        format: &TextFormat,
    ) -> Result<()> {
        self.shaped_text(id, text, bounds, size, color, bold, format, None, None)
    }
    /// `owner` is the element whose whole text this is; a cell and a label of a chart have none.
    fn shaped_text(
        &mut self,
        id: &str,
        text: &str,
        bounds: [f64; 4],
        size: f64,
        color: &str,
        bold: bool,
        format: &TextFormat,
        warp: Option<crate::visual::TextWarp>,
        owner: Option<&Element>,
    ) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        // PowerPoint draws a text on where its area ends. Here it may reach to the sides of its element.
        let visible = owner.map_or([0.0, 0.0, bounds[2], bounds[3]], |element| { let (_, _, _, width, height) = element.bounds(); [-bounds[0], -bounds[1], width, height] });
        if self.fonts.db().faces().next().is_none() {
            return Err(Error::Unsupported(
                "installed fonts required for static text".into(),
            ));
        }
        let paragraphs = crate::rich_text::shown(text, format);
        let mut glyphs = Vec::new();
        let mut top = 0.0;
        let mut used = BTreeSet::new();
        let mut requested = BTreeSet::new();
        let mut unset_slots = BTreeSet::new();
        let mut fallbacks = std::collections::BTreeMap::<String, BTreeSet<String>>::new();
        let mut overflow = false;
        let mut widest = 0.0_f64;
        let mut approximate_tabs = None;
        let frame = RunStyle::frame(size, color, bold, format);
        let markers = crate::rich_text::markers(&paragraphs, format);
        for (paragraph_index, (paragraph, marker)) in paragraphs.iter().zip(&markers).enumerate() {
            if paragraph.runs.iter().any(|run| run.field.as_ref().is_some_and(|field| field.kind != "slidenum" && field.kind != crate::fields::SLIDE_TOTAL)) {
                self.warning(id,"FIELD_CACHED_TEXT","Date/time or unsupported fields render their stored display text; explicitly refresh supported fields before export");
            }
            let align = match paragraph.alignment.unwrap_or(format.alignment) {
                TextAlign::Left => Align::Left,
                TextAlign::Center => Align::Center,
                TextAlign::Right => Align::Right,
                TextAlign::Justify => Align::Justified,
            };
            if marker.is_some() && matches!(align, Align::Center | Align::Right) {
                self.warning(id, "BULLET_LAYOUT_APPROXIMATION", "The bullet of centred or right-aligned text is drawn in front of its first line; PowerPoint may place it elsewhere");
            }
            let laid_out = Lines::new(self.fonts, paragraph, marker.as_deref(), format, &frame, size, bounds[2], Some(align), self.theme);
            requested.extend(laid_out.families.iter().cloned());
            for (run, style) in paragraph.runs.iter().zip(&laid_out.styles) {
                if let Some(slot) = crate::theme_fonts::unset_slot(&run.text, style.font_family.as_deref(), self.theme) { unset_slots.insert(slot); }
            }
            approximate_tabs = approximate_tabs.or(laid_out.approximate_tabs);
            overflow |= laid_out.exhausted;
            // The space above the first paragraph and below the last one counts for nothing, as in PowerPoint (`spcFirstLastPara`).
            top += paragraph
                .space_before
                .filter(|_| paragraph_index > 0)
                .map_or(0.0, |value| spacing(value, laid_out.size));
            let mut font = |glyph: &LayoutGlyph, requested: &String| {
                let Some(face) = self.fonts.db().face(glyph.font_id) else { return; };
                used.extend(face.families.iter().map(|(name, _)| name.clone()));
                if !face.families.iter().any(|(name, _)| name.eq_ignore_ascii_case(requested)) {
                    fallbacks.entry(requested.clone()).or_default().insert(face.families.first().map_or("unknown", |(name, _)| name.as_str()).to_owned());
                }
            };
            let mut height = laid_out.line_height;
            // The bullet comes first in the text of the page.
            let behind = laid_out.marker.as_ref().map_or(0, |marker| marker.text.len());
            for (line, run) in laid_out.buffer.layout_runs().enumerate() {
                height = height.max((run.line_top + run.line_height) as f64);
                widest = widest.max(laid_out.margin + run.line_w as f64);
                overflow |= laid_out.margin + run.line_w as f64 > bounds[2].max(laid_out.margin + 1.0) + 1.0;
                let marker = laid_out.marker.as_ref().filter(|_| line == 0);
                let text = run.glyphs.iter().filter(|glyph| glyph.metadata != INDENT)
                    .map(|glyph| (glyph, laid_out.margin, &laid_out.styles[glyph.metadata], &laid_out.families[glyph.metadata], laid_out.text.get(glyph.start..glyph.end), if run.line_i == 0 { behind } else { 0 }));
                for (glyph, left, style, family, cluster, offset) in marker.iter().flat_map(|marker| marker.glyphs.iter()
                    .map(|glyph| (glyph, marker.left, &marker.style, &marker.family, marker.text.get(glyph.start..glyph.end), 0))).chain(text) {
                    if glyphs.len() >= 200_000 {
                        return Err(Error::Limit("static glyph count > 200000".into()));
                    }
                    font(glyph, family);
                    let cluster = cluster.unwrap_or("");
                    glyphs.push((
                        glyph.clone(),
                        top + run.line_y as f64,
                        left,
                        style.clone(),
                        cluster.chars().all(char::is_whitespace),
                        cluster.to_owned(),
                        (paragraph_index, run.line_i, offset + glyph.start),
                    ));
                }
            }
            top += height
                + paragraph
                    .space_after
                    .filter(|_| paragraph_index + 1 < paragraphs.len())
                    .map_or(0.0, |value| spacing(value, laid_out.size));
        }
        overflow |= top > bounds[3] + 1.0 && !owner.is_some_and(|element| crate::preset_shapes::holds(element, [widest, top]));
        if overflow {
            self.warning(id,"TEXT_OVERFLOW","Shaped text exceeds its frame and is clipped; shorten content or enlarge the frame");
        }
        if let Some(place) = approximate_tabs {
            self.warning(id, crate::tabs::TAB_APPROXIMATION, crate::tabs::approximation(place));
        }
        for family in requested {
            if !used.iter().any(|name| name.eq_ignore_ascii_case(&family)) {
                fallbacks.entry(family).or_default().extend(used.iter().cloned());
            }
        }
        if !fallbacks.is_empty() && !crate::fields::is_slide_number(format) {
            let message = fallbacks.into_iter().map(|(family, actual)| format!("Requested {family}; used {}", actual.into_iter().collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("; ");
            self.warning(id, "FONT_FALLBACK", message);
        }
        if !unset_slots.is_empty() {
            self.warning(id, THEME_FONT_UNSET, crate::theme_fonts::unset_message(&unset_slots, self.theme));
        }
        let offset = match format.vertical {
            VerticalAlign::Top => 0.0,
            // Of a text that is higher than all of its frame the beginning stays in sight.
            VerticalAlign::Middle => ((bounds[3] - top) / 2.0).max(visible[1]),
            VerticalAlign::Bottom => (bounds[3] - top).max(visible[1]),
        };
        self.writer.start_element("g");
        let text_id = self.identity();
        self.writer.write_attribute("id", &text_id);
        self.writer.write_attribute("transform", &match self.turned_back {
            Some(width) => format!("matrix(-1 0 0 1 {} {})", width - bounds[0], bounds[1]),
            None => format!("translate({} {})", bounds[0], bounds[1]),
        });
        // A text that fits is drawn in full, as PowerPoint does: with a font that is taller than its lines, the tail of a "g" in the last line
        // reaches below the frame. Only what does not fit is cut.
        if overflow { self.clip(visible); } else { self.writer.start_element("g"); }
        self.writer.start_element("title");
        self.writer.write_text(&escape_text(text));
        self.writer.end_element();
        let mut semantic = Vec::new();
        for (glyph, baseline, inset, style, whitespace, cluster, logical) in glyphs {
            let shift = style.baseline.unwrap_or(0) as f64 * glyph.font_size as f64 / 100000.0;
            let origin = [
                inset + glyph.x as f64 + (glyph.x_offset * glyph.font_size) as f64,
                offset + baseline + glyph.y as f64
                    - (glyph.y_offset * glyph.font_size) as f64
                    - shift,
            ];
            if origin[0] >= visible[0] && origin[0] < visible[0] + visible[2] && origin[1] >= visible[1] && origin[1] <= visible[1] + visible[3] {
                semantic.push((logical, RenderedGlyph {
                    text: cluster,
                    origin,
                    size: glyph.font_size as f64,
                    width: glyph.w as f64,
                }));
            }
            if let Some(highlight) = &style.highlight {
                if highlight != "none" {
                    self.rectangle(
                        [
                            origin[0],
                            origin[1] - glyph.font_size as f64,
                            glyph.w as f64,
                            glyph.font_size as f64 * 1.15,
                        ],
                        &self.color(highlight),
                        None,
                    );
                }
            }
            let outlined = self
                .fonts
                .db()
                .with_face_data(glyph.font_id, |data, index| {
                    let mut face = ttf_parser::Face::parse(data, index).ok()?;
                    // Shaping already used this weight; outlines must not fall back to the default instance.
                    if face.is_variable() {
                        face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), glyph.font_weight.0 as f32);
                    }
                    let units = face.units_per_em() as f64;
                    let mut builder = Outline {
                        path: String::new(),
                        scale: glyph.font_size as f64 / units,
                        origin,
                        overflow: false,
                    };
                    let bounds =
                        face.outline_glyph(ttf_parser::GlyphId(glyph.glyph_id), &mut builder);
                    Some((builder, bounds.is_some()))
                })
                .flatten();
            let color = style.color.as_deref().unwrap_or("@dk1");
            match outlined {
                Some((outline, _)) if outline.overflow => {
                    return Err(Error::Limit("static glyph outline > 128 KiB".into()))
                }
                Some((outline, true)) if glyph.glyph_id != 0 => {
                    let path = if let Some(warp) = warp { warp_outline(&outline.path, bounds[2], bounds[3], warp)? } else { outline.path };
                    self.path(&path, color, "none", 0.0, &VisualStyle::default())?
                }
                _ if glyph.glyph_id == 0 => {
                    self.warning(
                        id,
                        "MISSING_GLYPHS",
                        "Unavailable glyph rendered as an outlined replacement box",
                    );
                    self.rectangle(
                        [
                            origin[0],
                            origin[1] - glyph.font_size as f64 * 0.8,
                            (glyph.w as f64).max(4.0),
                            glyph.font_size as f64,
                        ],
                        "none",
                        Some((&self.color(color), 1.0)),
                    );
                }
                _ => {
                    if !whitespace {
                        self.warning(
                            id,
                            "GLYPH_OUTLINE_UNAVAILABLE",
                            "Font has a non-outline glyph; rendered as an outlined replacement box",
                        );
                        self.rectangle(
                            [
                                origin[0],
                                origin[1] - glyph.font_size as f64 * 0.8,
                                (glyph.w as f64).max(4.0),
                                glyph.font_size as f64,
                            ],
                            "none",
                            Some((&self.color(color), 1.0)),
                        );
                    }
                }
            }
            if style.underline.unwrap_or(false) {
                self.rectangle(
                    [
                        origin[0],
                        origin[1] + glyph.font_size as f64 * 0.08,
                        glyph.w as f64,
                        (glyph.font_size as f64 / 16.0).max(1.0),
                    ],
                    &self.color(color),
                    None,
                );
            }
        }
        self.writer.end_element();
        self.writer.end_element();
        semantic.sort_by_key(|(logical, _)| *logical);
        semantic.dedup_by_key(|(logical, _)| *logical);
        self.text.push(RenderedText {
            element_id: id.into(),
            scope: self.scope.clone(),
            svg_id: text_id,
            glyphs: semantic.into_iter().map(|(_, glyph)| glyph).collect(),
            frame: bounds,
            visible,
            warped: warp.is_some(),
        });
        Ok(())
    }
    fn copy_chart(&mut self, node: roxmltree::Node<'_, '_>, id: &str) -> Result<()> {
        if node.is_text() {
            self.writer
                .write_text(&escape_text(node.text().unwrap_or("")));
            return Ok(());
        }
        if !node.is_element() {
            return Ok(());
        }
        if node.tag_name().name() == "text" {
            let text = node.text().unwrap_or("").trim_matches('\n');
            if text.is_empty() {
                return Ok(());
            }
            let number = |name: &str, default: f64| {
                node.attribute(name)
                    .and_then(|value| value.parse::<f64>().ok())
                    .unwrap_or(default)
            };
            let size = number("font-size", 12.0);
            let horizontal = number("x", 0.0);
            let vertical = number("y", 0.0);
            let family = self.family(text, None);
            let extent = chart_text_extent(self.fonts, text, size, &family);
            let left = horizontal
                - match node.attribute("text-anchor") {
                    Some("end") => extent,
                    Some("middle") => extent / 2.0,
                    _ => 0.0,
                };
            let top = vertical
                - match node.attribute("dy") {
                    Some("0.5ex") => size * 0.5,
                    Some("-0.5ex") => size,
                    _ => 0.0,
                };
            self.writer.start_element("g");
            if let Some(transform) = node.attribute("transform") {
                self.writer.write_attribute("transform", transform);
            }
            self.writer
                .write_attribute("opacity", &number("opacity", 1.0));
            self.text(
                id,
                text,
                [left, top, extent, size * 1.5],
                size,
                node.attribute("fill")
                    .unwrap_or("#000000")
                    .trim_start_matches('#'),
                node.attribute("font-weight") == Some("bold"),
                &TextFormat {
                    font_family: Some(family),
                    ..Default::default()
                },
            )?;
            self.writer.end_element();
            return Ok(());
        }
        self.writer.start_element(node.tag_name().name());
        for attribute in node.attributes() {
            if attribute.name() != "font-family" {
                self.writer
                    .write_attribute(attribute.name(), attribute.value());
            }
        }
        for child in node.children() {
            self.copy_chart(child, id)?;
        }
        self.writer.end_element();
        Ok(())
    }
}

pub(crate) fn effect_bounds(element: &Element) -> [f64; 4] {
    let (_, _, _, width, height) = element.bounds();
    let mut bounds = crate::preset_shapes::painted(element);
    if let Element::Group { view_width, view_height, children, .. } = element {
        for child in children {
            if child.visual().is_some_and(|style| style.hidden) { continue; }
            let (_, left, top, child_width, child_height) = child.bounds();
            let [child_left, child_top, extent_width, extent_height] = effect_bounds(child);
            let style = child.visual().cloned().unwrap_or_default();
            let rotation = match child { Element::Shape { rotation, .. } => *rotation, _ => style.rotation.unwrap_or(0.0) }.to_radians();
            for (point_x, point_y) in [(child_left, child_top), (child_left + extent_width, child_top), (child_left, child_top + extent_height), (child_left + extent_width, child_top + extent_height)] {
                let relative_x = (point_x - child_width / 2.0) * if style.flip_h { -1.0 } else { 1.0 };
                let relative_y = (point_y - child_height / 2.0) * if style.flip_v { -1.0 } else { 1.0 };
                let point_x = (left + child_width / 2.0 + relative_x * rotation.cos() - relative_y * rotation.sin()) * width / view_width;
                let point_y = (top + child_height / 2.0 + relative_x * rotation.sin() + relative_y * rotation.cos()) * height / view_height;
                bounds[0] = bounds[0].min(point_x);
                bounds[1] = bounds[1].min(point_y);
                bounds[2] = bounds[2].max(point_x);
                bounds[3] = bounds[3].max(point_y);
            }
        }
    }
    let stroke = match element { Element::Shape { stroke_width, .. } | Element::Polygon { stroke_width, .. } | Element::Connector { stroke_width, .. } => *stroke_width * 4.0, _ => 0.0 };
    let mut padding = stroke + 2.0;
    if let Some(style) = element.visual() {
        padding += style.soft_edge.unwrap_or(0.0) * 2.0;
        padding += style.glow.as_ref().map_or(0.0, |glow| glow.radius * 2.0);
        padding += style.shadow.as_ref().map_or(0.0, |shadow| shadow.blur * 2.0 + shadow.distance);
        if let Some(reflection) = &style.reflection { bounds[3] += height + reflection.distance + reflection.blur * 2.0; }
    }
    [bounds[0] - padding, bounds[1] - padding, bounds[2] - bounds[0] + padding * 2.0, bounds[3] - bounds[1] + padding * 2.0]
}

const MAX_FILTER_BYTES: f64 = 32.0 * 1024.0 * 1024.0;

#[derive(Default)]
struct EffectBudget {
    bytes: f64,
    expanded_nodes: usize,
    highest_cost: f64,
    highest_id: String,
    max_extent: f64,
    extent_id: String,
}

impl EffectBudget {
    fn exceeded(&self) -> bool {
        !self.bytes.is_finite() || self.bytes > MAX_FILTER_BYTES || !self.max_extent.is_finite() || self.max_extent > 8192.0
    }

    fn description(&self, slide_id: &str, scale: f64) -> String {
        format!("slide {slide_id}, highest-cost element {}: static filter working budget exceeds 32 MiB or 8192px; sum_bytes={}, limit_bytes={MAX_FILTER_BYTES}, scale={scale}, max_extent_px={}, extent_element={}, edge_limit_px=8192",
            self.highest_id, self.bytes, self.max_extent, self.extent_id)
    }

    fn check(&self, slide_id: &str, scale: f64) -> Result<()> {
        if self.exceeded() { return Err(Error::Limit(self.description(slide_id, scale))); }
        Ok(())
    }

    fn warning(&self, slide_id: &str, page_index: usize, scale: f64, mode: Option<&str>) -> Option<RenderWarning> {
        self.exceeded().then(|| RenderWarning { code: "EFFECT_APPROXIMATION".into(), page_index, element_id: self.highest_id.clone(), element_ids: Vec::new(), scope: None,
            message: format!("{}; {}: shadow, glow, soft-edge and reflection {} omitted from the disposable rendered view on this page; fills, text, opacity and native PPTX are unchanged. This budget check does not validate other renderer resources.",
                self.description(slide_id, scale), mode.unwrap_or("budget analysis for preview/preflight/delivery"), if mode.is_some() { "are" } else { "would be" }) })
    }
}

fn filter_budget(element: &Element, scale_x: f64, scale_y: f64, copies: usize, budget: &mut EffectBudget) -> Result<()> {
    if element.visual().is_some_and(|style| style.hidden) { return Ok(()); }
    budget.expanded_nodes = budget.expanded_nodes.saturating_add(copies);
    if budget.expanded_nodes > 8192 { return Err(Error::Limit(format!("element {}: static reflection expansion exceeds 8192 objects", element.bounds().0))); }
    let style = element.visual().cloned().unwrap_or_default();
    let scale = scale_x.abs().max(scale_y.abs());
    if style.shadow.is_some() || style.glow.is_some() || style.soft_edge.is_some() || style.reflection.is_some() {
        let bounds = effect_bounds(element);
        let rotation = match element { Element::Shape { rotation, .. } => *rotation, _ => style.rotation.unwrap_or(0.0) }.to_radians();
        let extent_width = (bounds[2] * rotation.cos().abs() + bounds[3] * rotation.sin().abs()) * scale;
        let extent_height = (bounds[2] * rotation.sin().abs() + bounds[3] * rotation.cos().abs()) * scale;
        let cost = extent_width.ceil() * extent_height.ceil() * 4.0 * 8.0 * copies as f64;
        budget.bytes += cost;
        if cost > budget.highest_cost || !cost.is_finite() {
            budget.highest_cost = cost;
            budget.highest_id = element.bounds().0.into();
        }
        let extent = extent_width.max(extent_height);
        if extent > budget.max_extent || !extent.is_finite() {
            budget.max_extent = extent;
            budget.extent_id = element.bounds().0.into();
        }
    }
    if let Element::Group { width, height, view_width, view_height, children, .. } = element {
        for child in children { filter_budget(child, scale * width / view_width, scale * height / view_height, copies * if style.reflection.is_some() { 2 } else { 1 }, budget)?; }
    }
    Ok(())
}

fn escape_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('>', "&gt;")
}
fn spacing(value: Spacing, size: f64) -> f64 {
    match value {
        Spacing::Percent(value) => size * value as f64 / 100000.0,
        Spacing::Points(value) => value as f64 / 75.0,
    }
}
struct Outline {
    path: String,
    scale: f64,
    origin: [f64; 2],
    overflow: bool,
}
impl Outline {
    fn push(&mut self, command: &str, points: &[(f32, f32)]) {
        if self.path.len() > 128 * 1024 {
            self.overflow = true;
            return;
        }
        self.path.push_str(command);
        for (horizontal, vertical) in points {
            let _ = write!(
                self.path,
                "{:.3} {:.3} ",
                self.origin[0] + *horizontal as f64 * self.scale,
                self.origin[1] - *vertical as f64 * self.scale
            );
        }
    }
}
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, horizontal: f32, vertical: f32) {
        self.push("M", &[(horizontal, vertical)]);
    }
    fn line_to(&mut self, horizontal: f32, vertical: f32) {
        self.push("L", &[(horizontal, vertical)]);
    }
    fn quad_to(&mut self, control_x: f32, control_y: f32, horizontal: f32, vertical: f32) {
        self.push("Q", &[(control_x, control_y), (horizontal, vertical)]);
    }
    fn curve_to(
        &mut self,
        first_x: f32,
        first_y: f32,
        second_x: f32,
        second_y: f32,
        horizontal: f32,
        vertical: f32,
    ) {
        self.push(
            "C",
            &[
                (first_x, first_y),
                (second_x, second_y),
                (horizontal, vertical),
            ],
        );
    }
    fn close(&mut self) {
        self.push("Z", &[]);
    }
}
fn vector_path(path: &crate::vector::VectorPath, width: f64, height: f64) -> String {
    use crate::vector::PathCommand;
    let mut result = String::new();
    for command in &path.commands {
        let (name, points) = match command {
            PathCommand::Move { point } => ("M", vec![point]),
            PathCommand::Line { point } => ("L", vec![point]),
            PathCommand::Quadratic { control, point } => ("Q", vec![control, point]),
            PathCommand::Cubic {
                control1,
                control2,
                point,
            } => ("C", vec![control1, control2, point]),
            PathCommand::Close => ("Z", vec![]),
        };
        result.push_str(name);
        for point in points {
            let _ = write!(result, "{} {} ", point[0] * width, point[1] * height);
        }
    }
    result
}

fn shape_outline(preset: &str, width: f64, height: f64, adjustments: &[crate::visual::ShapeAdjustment]) -> Result<Vec<crate::preset_shapes::Part>> {
    crate::preset_shapes::outline(preset, width, height, adjustments).ok_or_else(|| Error::Unsupported(format!("static shape preset {preset}")))
}

fn warp_outline(source: &str, width: f64, height: f64, warp: crate::visual::TextWarp) -> Result<String> {
    use crate::visual::TextWarp;
    use kurbo::{BezPath, PathEl, Point};
    if width < 8.0 || height < 8.0 || !(1.0 / 32.0..=32.0).contains(&(width / height)) { return Err(Error::Limit("WordArt needs an 8px frame and aspect ratio within 1:32..32:1".into())); }
    let path = BezPath::from_svg(source).map_err(|_| Error::Invalid("glyph path could not be parsed".into()))?;
    let transform = |point: Point| {
        let fraction = point.x / width;
        let vertical = point.y / height;
        let sine = (fraction * std::f64::consts::PI).sin();
        let mapped = match warp {
            TextWarp::ArchUp => vertical * 0.65 + 0.3 * (1.0 - sine),
            TextWarp::ArchDown => vertical * 0.65 + 0.3 * sine,
            TextWarp::Wave1 => vertical * 0.65 + 0.175 + 0.15 * (fraction * std::f64::consts::TAU).sin(),
            TextWarp::Wave2 => vertical * 0.65 + 0.175 - 0.15 * (fraction * std::f64::consts::TAU).sin(),
            TextWarp::Inflate => 0.5 + (vertical - 0.5) * (0.6 + 0.4 * sine),
            TextWarp::Deflate => 0.5 + (vertical - 0.5) * (1.0 - 0.4 * sine),
            TextWarp::SlantUp => vertical * 0.7 + 0.3 * (1.0 - fraction),
            TextWarp::SlantDown => vertical * 0.7 + 0.3 * fraction,
        };
        Point::new(point.x, mapped * height)
    };
    let mut result = BezPath::new();
    let mut previous = Point::ZERO;
    let mut beginning = Point::ZERO;
    let mut overflow = false;
    let tolerance = 0.025 / (1.0 + 4.0 * height / width);
    kurbo::flatten(path.iter(), tolerance, |element| {
        if overflow { return; }
        match element {
            PathEl::MoveTo(point) => { previous = point; beginning = point; result.move_to(transform(point)); }
            PathEl::LineTo(_) | PathEl::ClosePath => {
                let point = if matches!(element, PathEl::ClosePath) { beginning } else { match element { PathEl::LineTo(point) => point, _ => previous } };
                let count = ((point.x - previous.x).abs() / width * (height * 160.0).sqrt().max(128.0)).ceil().max(1.0) as usize;
                if result.elements().len().saturating_add(count) > 8192 { overflow = true; return; }
                for index in 1..=count { result.line_to(transform(previous.lerp(point, index as f64 / count as f64))); }
                previous = point;
                if matches!(element, PathEl::ClosePath) { result.close_path(); }
            }
            _ => { overflow = true; }
        }
    });
    if overflow { return Err(Error::Limit("WordArt glyph subdivision > 8192 points".into())); }
    let output = result.to_svg();
    if output.len() > 128 * 1024 || output.contains("NaN") || output.contains("inf") { return Err(Error::Limit("WordArt glyph outline budget/finite guard".into())); }
    Ok(output)
}

#[path = "render_chart.rs"]
mod chart_projection;
#[path = "render_chart_styled.rs"]
mod chart_styled;
pub(crate) use chart_styled::NOTICE as STYLED_CHART_NOTICE;

fn chart_text_extent(fonts: &mut FontSystem, text: &str, size: f64, family: &str) -> f64 {
    let mut buffer = Buffer::new(fonts, Metrics::new(size as f32, crate::rich_text::open_line(size) as f32));
    buffer.set_size(None, None);
    buffer.set_text(text, &Attrs::new().family(Family::Name(family)), Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    buffer.layout_runs().map(|run| run.line_w as f64).fold(1.0, f64::max) + 1.0
}

fn chart_svg(
    kind: crate::model::ChartKind,
    categories: &[String],
    series: &[crate::model::ChartSeries],
    options: &crate::model::ChartOptions,
    width: f64,
    height: f64,
    theme: &Theme,
    fonts: &mut FontSystem,
) -> Result<String> {
    use crate::model::{
        chart_format::{ChartAxis, LabelPosition, LegendPosition},
        ChartKind,
    };
    use plotters::prelude::*;
    use plotters::coord::{ranged1d::Ranged, types::RangedCoordf64};
    if chart_projection::required(series, options) && !kind.is_polar() && !kind.is_extended() && !matches!(kind, ChartKind::Radar | ChartKind::RadarFilled) {
        return chart_projection::svg(kind, categories, series, options, width, height, theme, fonts);
    }
    if kind.is_extended() || matches!(kind, ChartKind::Radar | ChartKind::RadarFilled) {
        return projected_chart_svg(kind, categories, series, options, width, height, theme);
    }
    let kind = match kind {
        ChartKind::Column3d => ChartKind::Column,
        ChartKind::Bar3d => ChartKind::Bar,
        ChartKind::Pie3d => ChartKind::Pie,
        other => other,
    };
    let unsupported = || {
        Error::Unsupported(format!(
            "static chart {kind:?}: family/options are not supported by the Plotters adapter"
        ))
    };
    if !matches!(
        kind,
        ChartKind::Column
            | ChartKind::Bar
            | ChartKind::Line
            | ChartKind::Area
            | ChartKind::Scatter
            | ChartKind::StackedColumn
            | ChartKind::StackedBar
            | ChartKind::PercentStackedColumn
            | ChartKind::PercentStackedBar
            | ChartKind::Pie
            | ChartKind::Doughnut
            | ChartKind::Combo
            | ChartKind::Bubble
    ) || series.iter().any(|entry| {
        entry.trendline.is_some()
            || entry.error_bars.is_some()
    }) || [&options.primary_axis, &options.secondary_axis].iter().any(|axis| {
        axis.major_unit.is_some() || axis.minor_unit.is_some() || axis.log_base.is_some()
            || axis.reverse.is_on() || axis.number_format.is_some()
    })
        || options.category_axis != Default::default()
        || options.data_labels.as_ref().is_some_and(|labels| {
            labels.number_format.is_some()
        })
        || width < 160.0
        || height < 120.0
    {
        return Err(unsupported());
    }
    let rgb = |value: &str| -> RGBColor {
        let value = value
            .strip_prefix('@')
            .and_then(|key| theme.colors.get(key))
            .map_or(value, String::as_str);
        let channel = |start| u8::from_str_radix(&value[start..start + 2], 16).unwrap_or(0);
        RGBColor(channel(0), channel(2), channel(4))
    };
    let error = |value| Error::Invalid(format!("static Plotters chart: {value:?}"));
    let mut svg = String::new();
    {
        let root = SVGBackend::with_string(&mut svg, (width.ceil() as u32, height.ceil() as u32))
            .into_drawing_area();
        if matches!(kind, ChartKind::Pie | ChartKind::Doughnut) {
            if options.primary_axis != Default::default() {
                return Err(unsupported());
            }
            use plotters::style::text_anchor::{HPos, Pos, VPos};
            let legend_style = TextStyle::from(("sans-serif", 13).into_font()).pos(Pos::new(HPos::Left, VPos::Top));
            let legend = options.legend.unwrap_or(LegendPosition::Bottom);
            let mut plot = [0.0, 0.0, width, height];
            let mut legend_items = Vec::new();
            if legend != LegendPosition::Hidden {
                let sizes = categories.iter().map(|label| root.estimate_text_size(label, &legend_style).map_err(error)).collect::<Result<Vec<_>>>()?;
                let item_width = f64::from(sizes.iter().map(|size| size.0).max().unwrap_or(0)) + 30.0;
                let row_height = (f64::from(sizes.iter().map(|size| size.1).max().unwrap_or(0)) + 6.0).max(18.0);
                let vertical = matches!(legend, LegendPosition::Left | LegendPosition::Right | LegendPosition::TopRight);
                let (columns, rows) = if vertical {
                    let rows = (((height - 16.0) / row_height).floor() as usize).max(1).min(categories.len());
                    (categories.len().div_ceil(rows), rows)
                } else {
                    let columns = (((width - 16.0) / item_width).floor() as usize).max(1).min(categories.len());
                    (columns, categories.len().div_ceil(columns))
                };
                let legend_width = columns as f64 * item_width;
                let legend_height = rows as f64 * row_height;
                let (left, top) = if vertical {
                    plot[2] -= legend_width + 16.0;
                    if legend == LegendPosition::Left { plot[0] = legend_width + 16.0; }
                    (if legend == LegendPosition::Left { 8.0 } else { width - legend_width - 8.0 },
                     if legend == LegendPosition::TopRight { 8.0 } else { (height - legend_height) / 2.0 })
                } else {
                    plot[3] -= legend_height + 16.0;
                    if legend == LegendPosition::Top { plot[1] = legend_height + 16.0; }
                    ((width - legend_width) / 2.0, if legend == LegendPosition::Top { 8.0 } else { height - legend_height - 8.0 })
                };
                if plot[2] < 100.0 || plot[3] < 80.0 || legend_width > width - 16.0 || legend_height > height - 16.0 {
                    return Err(Error::Unsupported("static pie legend does not fit; enlarge the chart or hide its legend".into()));
                }
                for index in 0..categories.len() {
                    let (column, row) = if vertical { (index / rows, index % rows) } else { (index % columns, index / columns) };
                    legend_items.push(((left + column as f64 * item_width) as i32, (top + row as f64 * row_height) as i32));
                }
            }
            let center = ((plot[0] + plot[2] / 2.0) as i32, (plot[1] + plot[3] / 2.0) as i32);
            let radius = plot[2].min(plot[3]) * 0.30;
            let values = &series[0].values;
            let colors: Vec<_> = (0..values.len())
                .map(|index| rgb(&format!("@accent{}", index % 6 + 1)))
                .collect();
            let labels: Vec<_> = categories
                .iter()
                .enumerate()
                .map(|(index, category)| {
                    let mut parts = Vec::new();
                    if options
                        .data_labels
                        .as_ref()
                        .is_none_or(|labels| labels.show_category_name)
                    {
                        parts.push(category.clone());
                    }
                    if options
                        .data_labels
                        .as_ref()
                        .is_some_and(|labels| labels.show_value)
                    {
                        parts.push(values[index].to_string());
                    }
                    if options
                        .data_labels
                        .as_ref()
                        .is_some_and(|labels| labels.show_series_name)
                    {
                        parts.push(series[0].name.clone());
                    }
                    if options
                        .data_labels
                        .as_ref()
                        .is_some_and(|labels| labels.show_percent)
                    {
                        parts.push(format!(
                            "{:.1}%",
                            values[index] / values.iter().sum::<f64>() * 100.0
                        ));
                    }
                    parts.join(" ")
                })
                .collect();
            let mut pie = Pie::new(&center, &radius, values, &colors, &labels);
            // The first slice begins at the top.
            pie.start_angle(-90.0);
            pie.label_style(("sans-serif", 14).into_font());
            if kind == ChartKind::Doughnut {
                pie.donut_hole(radius * 0.5);
            }
            root.draw(&pie).map_err(error)?;
            for (index, (left, top)) in legend_items.into_iter().enumerate() {
                root.draw(&Rectangle::new([(left, top + 2), (left + 12, top + 14)], colors[index].filled())).map_err(error)?;
                root.draw(&Text::new(categories[index].as_str(), (left + 18, top), legend_style.clone())).map_err(error)?;
            }
        } else {
            let horizontal = kind.is_horizontal();
            let stacked = matches!(
                kind,
                ChartKind::StackedColumn
                    | ChartKind::StackedBar
                    | ChartKind::PercentStackedColumn
                    | ChartKind::PercentStackedBar
            );
            let mut values: Vec<Vec<f64>> =
                series.iter().map(|entry| entry.values.clone()).collect();
            if kind.is_percent() {
                for index in 0..categories.len() {
                    let total = values.iter().map(|values| values[index]).sum::<f64>();
                    if total <= 0.0 {
                        return Err(unsupported());
                    }
                    for values in &mut values {
                        values[index] /= total;
                    }
                }
            }
            let mut minimum = 0.0f64;
            let mut maximum = 0.0f64;
            for index in 0..categories.len() {
                if stacked {
                    minimum = minimum.min(values.iter().map(|values| values[index].min(0.0)).sum());
                    maximum = maximum.max(values.iter().map(|values| values[index].max(0.0)).sum());
                } else {
                    for (entry, values) in series.iter().zip(&values) {
                        if entry.axis != Some(ChartAxis::Secondary) {
                            minimum = minimum.min(values[index]);
                            maximum = maximum.max(values[index]);
                        }
                    }
                }
            }
            let span = (maximum - minimum).max(1.0);
            let lower = options.primary_axis.min.unwrap_or(if minimum < 0.0 {
                minimum - span * 0.15
            } else {
                0.0
            });
            let upper = options.primary_axis.max.unwrap_or(if kind.is_percent() { 1.0 } else { maximum + span * 0.15 });
            if lower >= upper || upper - lower < 1e-9 {
                return Err(unsupported());
            }
            let category_end = categories.len() as f64;
            let secondary = series.iter().any(|entry| entry.axis == Some(ChartAxis::Secondary));
            let secondary_values: Vec<_> = series.iter().filter(|entry| entry.axis == Some(ChartAxis::Secondary))
                .flat_map(|entry| entry.values.iter().copied()).collect();
            let secondary_min = secondary_values.iter().copied().fold(0.0, f64::min);
            let secondary_max = secondary_values.iter().copied().fold(0.0, f64::max);
            let secondary_span = (secondary_max - secondary_min).max(1.0);
            let secondary_lower = options.secondary_axis.min.unwrap_or(if secondary_min < 0.0 { secondary_min - secondary_span * 0.15 } else { 0.0 });
            let secondary_upper = options.secondary_axis.max.unwrap_or(secondary_max + secondary_span * 0.15);
            if secondary && secondary_lower >= secondary_upper { return Err(unsupported()); }
            let project_secondary = |value: f64| lower + (value - secondary_lower) / (secondary_upper - secondary_lower) * (upper - lower);
            let (x_range, y_range) = if kind.is_xy() {
                let xs: Vec<f64> = categories
                    .iter()
                    .map(|value| value.parse::<f64>().unwrap_or(0.0))
                    .collect();
                let low = xs.iter().copied().fold(f64::INFINITY, f64::min);
                let high = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let pad = ((high - low) * 0.05).max(1.0);
                (low - pad..high + pad, lower..upper)
            } else if horizontal {
                (lower..upper, 0.0..category_end)
            } else {
                (0.0..category_end, lower..upper)
            };
            let format_tick = |value: &f64| crate::model::chart_format::format_chart_number(*value, None).0;
            let y_labels = if horizontal && !kind.is_xy() { categories.to_vec() }
                else { RangedCoordf64::from(y_range.clone()).key_points(11usize).iter().map(&format_tick).collect() };
            let label_width = |fonts: &mut FontSystem, labels: &[String], size: f64| labels.iter()
                .map(|text| chart_text_extent(fonts, text, size, crate::fonts::requested_family(text, None, theme))).fold(0.0, f64::max);
            let left_area = (label_width(fonts, &y_labels, 13.0) + 12.0).ceil().max(if horizontal { 70.0 } else { 42.0 }) as u32;
            let right_area = if secondary {
                let labels = (0..=4).map(|step| format_tick(&(secondary_lower + (secondary_upper - secondary_lower) * step as f64 / 4.0))).collect::<Vec<_>>();
                (label_width(fonts, &labels, 12.0) + 12.0).ceil().max(64.0) as u32
            } else { 0 };
            if f64::from(left_area + right_area) + 56.0 > width {
                return Err(Error::Unsupported("chart axis labels do not fit the requested font and width; enlarge the chart or use an explicit compact number format".into()));
            }
            let (legend_rows, legend_items) = if options.legend == Some(LegendPosition::Hidden) { (0, Vec::new()) } else { chart_projection::legend_layout(series, f64::from(left_area) + 12.0, width, theme, fonts) };
            let legend_band = if legend_rows == 0 { 0u32 } else { (legend_rows as u32 * 16 + 4).min((height as u32).saturating_sub(80)) };
            let (plot_root, legend_root) = if legend_band == 0 { (root.clone(), None) }
                else if options.legend == Some(LegendPosition::Top) { let (t, b) = root.split_vertically(legend_band); (b, Some(t)) }
                else { let (t, b) = root.split_vertically((height.ceil() as u32).saturating_sub(legend_band)); (t, Some(b)) };
            let mut chart = ChartBuilder::on(&plot_root)
                .margin(12)
                .x_label_area_size(32)
                .y_label_area_size(left_area)
                .right_y_label_area_size(right_area)
                .build_cartesian_2d(x_range, y_range)
                .map_err(error)?;
            let mut mesh = chart.configure_mesh();
            mesh.label_style(("sans-serif", 13)).x_label_formatter(&format_tick).y_label_formatter(&format_tick).disable_mesh();
            if !kind.is_xy() {
                if horizontal {
                    mesh.y_labels(0);
                } else {
                    mesh.x_labels(0);
                }
            }
            mesh.draw().map_err(error)?;
            if secondary {
                for step in 0..=4 {
                    let value = secondary_lower + (secondary_upper - secondary_lower) * step as f64 / 4.0;
                    let (left, top) = chart.backend_coord(&(category_end, project_secondary(value)));
                    plot_root.draw(&Text::new(format_tick(&value), (left + 5, top), ("sans-serif", 12).into_font())).map_err(error)?;
                }
            }
            if !kind.is_xy() {
                use plotters::style::text_anchor::{HPos, Pos, VPos};
                let step = if categories.len() <= 1 {
                    1
                } else if horizontal {
                    let (_, y0) = chart.backend_coord(&(lower, 0.5));
                    let (_, y1) = chart.backend_coord(&(lower, 1.5));
                    let slot_px = f64::from((y1 - y0).abs()).max(1.0);
                    (16.0 / slot_px).ceil().max(1.0) as usize
                } else {
                    let (x0, _) = chart.backend_coord(&(0.5, lower));
                    let (x1, _) = chart.backend_coord(&(1.5, lower));
                    let slot_px = f64::from((x1 - x0).abs()).max(1.0);
                    let max_label = label_width(fonts, categories, 13.0);
                    ((max_label + 6.0) / slot_px).ceil().max(1.0) as usize
                };
                for (index, category) in categories.iter().enumerate() {
                    if index % step != 0 {
                        continue;
                    }
                    let slot = if horizontal { (categories.len() - 1 - index) as f64 } else { index as f64 };
                    let coordinate = if horizontal {
                        (lower, slot + 0.5)
                    } else {
                        (slot + 0.5, lower)
                    };
                    let (left, top) = chart.backend_coord(&coordinate);
                    let position = if horizontal {
                        (left - 5, top)
                    } else {
                        (left, top + 8)
                    };
                    let style =
                        TextStyle::from(("sans-serif", 13).into_font()).pos(if horizontal {
                            Pos::new(HPos::Right, VPos::Center)
                        } else {
                            Pos::new(HPos::Center, VPos::Top)
                        });
                    plot_root.draw(&Text::new(category.as_str(), position, style))
                        .map_err(error)?;
                }
            }
            let mut positive = vec![0.0; categories.len()];
            let mut negative = vec![0.0; categories.len()];
            for (series_index, entry) in series.iter().enumerate() {
                let color = rgb(&entry.color);
                let projected: Vec<f64> = values[series_index].iter().map(|value| if entry.axis == Some(ChartAxis::Secondary) { project_secondary(*value) } else { *value }).collect();
                let data = &projected;
                let series_kind = if kind == ChartKind::Combo { entry.kind.unwrap_or(ChartKind::Column) } else { kind };
                let baseline = if entry.axis == Some(ChartAxis::Secondary) { project_secondary(0.0) } else { 0.0 };
                if matches!(series_kind, ChartKind::Line | ChartKind::Area | ChartKind::Scatter | ChartKind::Bubble) {
                    let coordinates: Vec<_> = data
                        .iter()
                        .enumerate()
                        .map(|(index, value)| {
                            (
                                if kind.is_xy() {
                                    categories[index].parse::<f64>().unwrap_or(0.0)
                                } else if horizontal {
                                    (categories.len() - 1 - index) as f64 + 0.5
                                } else {
                                    index as f64 + 0.5
                                },
                                *value,
                            )
                        })
                        .collect();
                    match series_kind {
                        ChartKind::Line => {
                            chart
                                .draw_series(LineSeries::new(
                                    coordinates.clone(),
                                    color.stroke_width(2),
                                ))
                                .map_err(error)?
                                .label(&entry.name)
                                .legend(move |(x, y)| {
                                    PathElement::new(
                                        vec![(x, y), (x + 12, y)],
                                        color.stroke_width(2),
                                    )
                                });
                        }
                        ChartKind::Area => {
                            chart
                                .draw_series(
                                    AreaSeries::new(coordinates.clone(), baseline, color.mix(0.4))
                                        .border_style(color),
                                )
                                .map_err(error)?
                                .label(&entry.name)
                                .legend(move |(x, y)| {
                                    Rectangle::new([(x, y - 5), (x + 10, y + 5)], color.filled())
                                });
                        }
                        _ => {
                            let maximum_size = series.iter().filter_map(|entry| entry.bubble_sizes.as_ref()).flatten().copied().fold(1.0, f64::max);
                            chart
                                .draw_series(
                                    coordinates.iter().enumerate().map(|(index, coordinate)| {
                                        let radius = entry.bubble_sizes.as_ref().map_or(4.0, |sizes| 24.0 * (sizes[index] / maximum_size).sqrt());
                                        Circle::new(*coordinate, radius, color.filled())
                                    }),
                                )
                                .map_err(error)?
                                .label(&entry.name)
                                .legend(move |(x, y)| Circle::new((x + 5, y), 4, color.filled()));
                        }
                    }
                    for (index, coordinate) in coordinates.iter().enumerate() {
                        if let Some(label) = chart_label(
                            options,
                            &entry.name,
                            &categories[index],
                            entry.values[index],
                            data[index],
                            kind.is_percent(),
                        ) {
                            chart
                                .draw_series(std::iter::once(Text::new(
                                    label,
                                    (coordinate.0, coordinate.1 + span * 0.03),
                                    ("sans-serif", 13).into_font(),
                                )))
                                .map_err(error)?;
                        }
                    }
                } else {
                    for (index, value) in data.iter().enumerate() {
                        let start = if stacked {
                            if *value >= 0.0 {
                                positive[index]
                            } else {
                                negative[index]
                            }
                        } else {
                            baseline
                        };
                        let end = if stacked { start + value } else { *value };
                        if stacked {
                            if *value >= 0.0 {
                                positive[index] = end;
                            } else {
                                negative[index] = end;
                            }
                        }
                        let fraction = if stacked {
                            0.8
                        } else {
                            0.8 / series.len() as f64
                        };
                        let slot = if horizontal { (categories.len() - 1 - index) as f64 } else { index as f64 };
                        let left = slot
                            + 0.1
                            + if stacked {
                                0.0
                            } else {
                                series_index as f64 * fraction
                            };
                        let right = left + fraction;
                        let bounds = if horizontal {
                            [(start, left), (end, right)]
                        } else {
                            [(left, start), (right, end)]
                        };
                        let drawn = chart
                            .draw_series(std::iter::once(Rectangle::new(bounds, color.filled())))
                            .map_err(error)?;
                        if index == 0 {
                            drawn.label(&entry.name).legend(move |(x, y)| {
                                Rectangle::new([(x, y - 5), (x + 10, y + 5)], color.filled())
                            });
                        }
                        if let Some(label) = chart_label(
                            options,
                            &entry.name,
                            &categories[index],
                            entry.values[index],
                            *value,
                            kind.is_percent(),
                        ) {
                            let label_value = match options.data_labels.as_ref().and_then(|labels| labels.position) {
                                Some(LabelPosition::Center) => (start + end) / 2.0,
                                Some(LabelPosition::InsideEnd) => end - value.signum() * span * 0.03,
                                _ => end + value.signum() * span * 0.02,
                            };
                            let position = if horizontal { (label_value, (left + right) / 2.0) } else { ((left + right) / 2.0, label_value) };
                            chart
                                .draw_series(std::iter::once(Text::new(
                                    label,
                                    position,
                                    ("sans-serif", 13).into_font(),
                                )))
                                .map_err(error)?;
                        }
                    }
                }
            }
            if let Some(legend_area) = legend_root {
                use plotters::style::text_anchor::{HPos, Pos, VPos};
                let ink = rgb("@dk1");
                let legend_style = TextStyle::from(("sans-serif", 12).into_font()).color(&ink).pos(Pos::new(HPos::Left, VPos::Top));
                for ((item_x, row), entry) in legend_items.into_iter().zip(series) {
                    let color = rgb(&entry.color);
                    let x = item_x as i32;
                    let y = (row as i32) * 16 + 2;
                    legend_area.draw(&Rectangle::new([(x, y + 2), (x + 10, y + 12)], color.filled())).map_err(error)?;
                    legend_area.draw(&Text::new(entry.name.as_str(), (x + 14, y), legend_style.clone())).map_err(error)?;
                }
            }
        }
        root.present().map_err(error)?;
    }
    if svg.len() > 1024 * 1024 {
        return Err(Error::Limit("static chart SVG > 1 MiB".into()));
    }
    Ok(svg)
}

#[derive(Default)]
struct HierarchyNode {
    name: String,
    value: f64,
    children: Vec<HierarchyNode>,
}

fn hierarchy_tree(paths: &[Vec<String>], values: &[f64]) -> HierarchyNode {
    let mut root = HierarchyNode::default();
    for (path, value) in paths.iter().zip(values) {
        let mut parent = &mut root;
        parent.value += value;
        for name in path {
            let position = parent.children.iter().position(|child| &child.name == name)
                .unwrap_or_else(|| {
                    parent.children.push(HierarchyNode { name: name.clone(), ..Default::default() });
                    parent.children.len() - 1
                });
            parent = &mut parent.children[position];
            parent.value += value;
        }
    }
    root
}

fn histogram_bins(options: &crate::model::chart_format::HistogramOptions) -> Vec<(String, f64)> {
    use crate::model::chart_format::{HistogramBinning, IntervalClosed};
    let minimum = options.samples.iter().copied().fold(f64::INFINITY, f64::min);
    let maximum = options.samples.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let lower = options.underflow.unwrap_or(minimum);
    let upper = options.overflow.unwrap_or(maximum).max(lower);
    let count = match options.binning {
        HistogramBinning::Count { count } => count as usize,
        HistogramBinning::Width { width } => ((upper - lower) / width).ceil().max(1.0) as usize,
    };
    let width = match options.binning {
        HistogramBinning::Width { width } => width,
        HistogramBinning::Count { .. } => if upper > lower { (upper - lower) / count as f64 } else { 1.0 },
    };
    let mut bins: Vec<_> = (0..count).map(|index| {
        let start = lower + index as f64 * width;
        let end = options.overflow.map_or(lower + (index + 1) as f64 * width, |threshold| (lower + (index + 1) as f64 * width).min(threshold));
        let left = if index == 0 { if options.underflow.is_some() { '(' } else { '[' } }
            else if options.interval_closed == IntervalClosed::Left { '[' } else { '(' };
        let right = if index + 1 == count || options.interval_closed == IntervalClosed::Right { ']' } else { ')' };
        (format!("{left}{start}, {end}{right}"), 0.0)
    }).collect();
    let mut underflow = 0.0;
    let mut overflow = 0.0;
    for sample in &options.samples {
        if options.underflow.is_some_and(|threshold| *sample <= threshold) { underflow += 1.0; continue; }
        if options.overflow.is_some_and(|threshold| *sample > threshold) { overflow += 1.0; continue; }
        let position = (sample - lower) / width;
        let index = match options.interval_closed {
            IntervalClosed::Left => position.floor(),
            IntervalClosed::Right => position.ceil() - 1.0,
        }.max(0.0) as usize;
        bins[index.min(count - 1)].1 += 1.0;
    }
    if let Some(threshold) = options.underflow { bins.insert(0, (format!("<={threshold}"), underflow)); }
    if let Some(threshold) = options.overflow { bins.push((format!(">{threshold}"), overflow)); }
    bins
}

fn sample_quantile(sorted: &[f64], fraction: f64, method: crate::model::chart_format::QuartileMethod) -> f64 {
    use crate::model::chart_format::QuartileMethod;
    let position = match method {
        QuartileMethod::Inclusive => (sorted.len() - 1) as f64 * fraction,
        QuartileMethod::Exclusive => (sorted.len() + 1) as f64 * fraction - 1.0,
    }.clamp(0.0, (sorted.len() - 1) as f64);
    let lower = position.floor() as usize;
    let upper = (lower + 1).min(sorted.len() - 1);
    sorted[lower] + (sorted[upper] - sorted[lower]) * (position - lower as f64)
}

fn projected_chart_svg(
    kind: crate::model::ChartKind,
    categories: &[String],
    series: &[crate::model::ChartSeries],
    options: &crate::model::ChartOptions,
    width: f64,
    height: f64,
    theme: &Theme,
) -> Result<String> {
    use crate::model::{ChartKind, chart_format::{LegendPosition, ParentLabelLayout}};
    use plotters::{coord::Shift, prelude::*};
    let unsupported = || Error::Unsupported(format!("static chart {kind:?}: unsupported projection options"));
    if width < 160.0 || height < 120.0 || series.iter().any(|entry| entry.trendline.is_some() || entry.error_bars.is_some())
        || [&options.primary_axis, &options.secondary_axis, &options.category_axis].iter().any(|axis| axis.major_unit.is_some() || axis.minor_unit.is_some() || axis.log_base.is_some() || axis.reverse.is_on() || axis.number_format.is_some())
        || options.data_labels.as_ref().is_some_and(|labels| labels.number_format.is_some()) {
        return Err(unsupported());
    }
    let rgb = |value: &str| {
        let value = value.strip_prefix('@').and_then(|key| theme.colors.get(key)).map_or(value, String::as_str);
        let channel = |start| u8::from_str_radix(&value[start..start + 2], 16).unwrap_or(0);
        RGBColor(channel(0), channel(2), channel(4))
    };
    let palette: Vec<_> = (1..=6).map(|index| rgb(&format!("@accent{index}"))).collect();
    let ink = rgb("@dk1");
    let shade = rgb(&series[0].color);
    let error = |value| Error::Invalid(format!("static Plotters projection: {value:?}"));
    let mut svg = String::new();
    {
        let root = SVGBackend::with_string(&mut svg, (width.ceil() as u32, height.ceil() as u32)).into_drawing_area();
        let text = |label: String, position: (i32, i32), size: u32| -> Result<()> {
            root.draw(&Text::new(label, position, ("sans-serif", size).into_font().color(&ink))).map_err(error)
        };
        let plot = [44.0, 24.0, width - 70.0, height - 84.0];
        if options.legend != Some(LegendPosition::Hidden) {
            let label = series.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>().join(" / ");
            let position = match options.legend.unwrap_or(LegendPosition::Bottom) {
                LegendPosition::Top | LegendPosition::TopRight => (44, 4),
                LegendPosition::Left => (0, 4),
                LegendPosition::Right => ((width - 120.0) as i32, 4),
                _ => (44, (height - 18.0) as i32),
            };
            text(label, position, 12)?;
        }
        match kind {
            ChartKind::Radar | ChartKind::RadarFilled => {
                let lower = options.primary_axis.min.unwrap_or(series.iter().flat_map(|entry| entry.values.iter()).copied().fold(0.0, f64::min));
                let upper = options.primary_axis.max.unwrap_or(series.iter().flat_map(|entry| entry.values.iter()).copied().fold(1.0, f64::max));
                if lower >= upper { return Err(unsupported()); }
                let center = (width / 2.0, height / 2.0);
                let radius = width.min(height) * 0.32;
                let point = |index: usize, value: f64| {
                    let angle = -std::f64::consts::FRAC_PI_2 + index as f64 * std::f64::consts::TAU / categories.len() as f64;
                    let distance = radius * ((value - lower) / (upper - lower)).clamp(0.0, 1.0);
                    ((center.0 + distance * angle.cos()) as i32, (center.1 + distance * angle.sin()) as i32)
                };
                for level in 1..=4 {
                    let value = lower + (upper - lower) * level as f64 / 4.0;
                    let mut points: Vec<_> = (0..categories.len()).map(|index| point(index, value)).collect();
                    points.push(points[0]);
                    root.draw(&PathElement::new(points, ink.mix(0.25))).map_err(error)?;
                    text(value.to_string(), point(0, value), 10)?;
                }
                for (index, category) in categories.iter().enumerate() {
                    root.draw(&PathElement::new(vec![(center.0 as i32, center.1 as i32), point(index, upper)], ink.mix(0.25))).map_err(error)?;
                    text(category.clone(), point(index, upper), 11)?;
                }
                for entry in series {
                    let color = rgb(&entry.color);
                    let mut points: Vec<_> = entry.values.iter().enumerate().map(|(index, value)| point(index, *value)).collect();
                    if kind == ChartKind::RadarFilled { root.draw(&Polygon::new(points.clone(), color.mix(0.35).filled())).map_err(error)?; }
                    points.push(points[0]);
                    root.draw(&PathElement::new(points, color.stroke_width(2))).map_err(error)?;
                    for (index, value) in entry.values.iter().enumerate() {
                        root.draw(&Circle::new(point(index, *value), 3, color.filled())).map_err(error)?;
                        if let Some(label) = chart_label(options, &entry.name, &categories[index], *value, *value, false) { text(label, point(index, *value), 11)?; }
                    }
                }
            }
            ChartKind::Funnel => {
                let values = &series[0].values;
                let maximum = values.iter().copied().fold(0.0, f64::max);
                let step = plot[3] / values.len() as f64;
                for (index, value) in values.iter().enumerate() {
                    let top_width = plot[2] * value / maximum;
                    let bottom_width = plot[2] * values.get(index + 1).unwrap_or(value) / maximum;
                    let top = plot[1] + index as f64 * step;
                    let center = plot[0] + plot[2] / 2.0;
                    let points = vec![((center - top_width / 2.0) as i32, top as i32), ((center + top_width / 2.0) as i32, top as i32), ((center + bottom_width / 2.0) as i32, (top + step) as i32), ((center - bottom_width / 2.0) as i32, (top + step) as i32)];
                    root.draw(&Polygon::new(points.clone(), shade.mix(0.7).filled())).map_err(error)?;
                    root.draw(&PathElement::new(vec![points[0], points[1]], ink.mix(0.3))).map_err(error)?;
                    text(format!("{}: {value}", categories[index]), (plot[0] as i32, (top + step / 2.0) as i32), 12)?;
                }
            }
            ChartKind::Waterfall | ChartKind::Histogram => {
                let mut accumulator = 0.0;
                let bars: Vec<(String, f64, f64, f64)> = if let Some(histogram) = &options.histogram {
                    histogram_bins(histogram).into_iter().map(|(label, count)| (label, 0.0, count, count)).collect()
                } else {
                    categories.iter().zip(&series[0].values).enumerate().map(|(index, (label, value))| {
                        let total = options.waterfall_totals.as_ref().is_some_and(|indices| indices.contains(&(index as u32)));
                        let start = if total { 0.0 } else { accumulator };
                        let end = if total { *value } else { accumulator + value };
                        accumulator = end;
                        (label.clone(), start, end, *value)
                    }).collect()
                };
                let minimum = bars.iter().flat_map(|entry| [entry.1, entry.2]).fold(0.0, f64::min);
                let maximum = bars.iter().flat_map(|entry| [entry.1, entry.2]).fold(1.0, f64::max);
                let span = (maximum - minimum).max(1.0);
                let vertical = |value| (plot[1] + (maximum - value) / span * plot[3]) as i32;
                let step = plot[2] / bars.len() as f64;
                root.draw(&PathElement::new(vec![(plot[0] as i32, vertical(0.0)), ((plot[0] + plot[2]) as i32, vertical(0.0))], ink)).map_err(error)?;
                for (index, (label, start, end, value)) in bars.iter().enumerate() {
                    let left = plot[0] + index as f64 * step;
                    root.draw(&Rectangle::new([((left + step * 0.1) as i32, vertical(start.max(*end))), ((left + step * 0.9) as i32, vertical(start.min(*end)))], shade.filled())).map_err(error)?;
                    text(format!("{label}: {value}"), (left as i32, (plot[1] + plot[3] + 8.0) as i32), 10)?;
                    text(format!("{start} -> {end}"), (left as i32, vertical(start.max(*end)) - 12), 10)?;
                }
            }
            ChartKind::BoxWhisker => {
                let statistics = options.box_whisker.as_ref().ok_or_else(unsupported)?;
                let minimum = statistics.samples.iter().flatten().copied().fold(f64::INFINITY, f64::min);
                let maximum = statistics.samples.iter().flatten().copied().fold(f64::NEG_INFINITY, f64::max);
                let padding = ((maximum - minimum) * 0.1).max(1.0);
                let vertical = |value| (plot[1] + (maximum + padding - value) / (maximum - minimum + 2.0 * padding) * plot[3]) as i32;
                let step = plot[2] / statistics.samples.len() as f64;
                let mut means = Vec::new();
                for (index, samples) in statistics.samples.iter().enumerate() {
                    let mut sorted = samples.clone();
                    sorted.sort_by(f64::total_cmp);
                    let first = sample_quantile(&sorted, 0.25, statistics.quartile_method);
                    let median = sample_quantile(&sorted, 0.5, statistics.quartile_method);
                    let third = sample_quantile(&sorted, 0.75, statistics.quartile_method);
                    let fence = (third - first) * 1.5;
                    let inside: Vec<_> = sorted.iter().copied().filter(|value| *value >= first - fence && *value <= third + fence).collect();
                    let low = inside.first().copied().unwrap_or(median);
                    let high = inside.last().copied().unwrap_or(median);
                    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
                    let center = (plot[0] + step * (index as f64 + 0.5)) as i32;
                    let half = (step * 0.25) as i32;
                    means.push((center, vertical(mean)));
                    root.draw(&PathElement::new(vec![(center, vertical(low)), (center, vertical(high))], ink)).map_err(error)?;
                    for value in [low, high] { root.draw(&PathElement::new(vec![(center - half / 2, vertical(value)), (center + half / 2, vertical(value))], ink)).map_err(error)?; }
                    root.draw(&Rectangle::new([(center - half, vertical(third)), (center + half, vertical(first).max(vertical(third) + 1))], shade.mix(0.45).filled())).map_err(error)?;
                    root.draw(&Rectangle::new([(center - half, vertical(third)), (center + half, vertical(first).max(vertical(third) + 1))], ink)).map_err(error)?;
                    root.draw(&PathElement::new(vec![(center - half, vertical(median)), (center + half, vertical(median))], ink.stroke_width(2))).map_err(error)?;
                    if statistics.mean_marker { root.draw(&Cross::new((center, vertical(mean)), 4, ink)).map_err(error)?; }
                    for value in &sorted {
                        let outside = *value < first - fence || *value > third + fence;
                        if outside && statistics.outliers || !outside && statistics.nonoutliers { root.draw(&Circle::new((center, vertical(*value)), 2, ink.filled())).map_err(error)?; }
                    }
                    text(format!("{}: median {median}; Q1 {first}; Q3 {third}; whiskers {low}..{high}", categories[index]), (center - half, (plot[1] + plot[3] + 8.0) as i32), 10)?;
                }
                if statistics.mean_line { root.draw(&PathElement::new(means, shade.stroke_width(2))).map_err(error)?; }
            }
            ChartKind::Treemap | ChartKind::Sunburst => {
                let hierarchy = options.hierarchy.as_ref().ok_or_else(unsupported)?;
                let tree = hierarchy_tree(&hierarchy.paths, &series[0].values);
                struct HierarchyPainter<'area, 'svg> {
                    root: &'area DrawingArea<SVGBackend<'svg>, Shift>,
                    palette: &'area [RGBColor],
                    ink: RGBColor,
                    labels: Option<ParentLabelLayout>,
                    sunburst: bool,
                    center: (f64, f64),
                    ring: f64,
                }
                impl HierarchyPainter<'_, '_> {
                    fn paint(&self, parent: &HierarchyNode, bounds: [f64; 4], angles: [f64; 2], depth: usize, shade: usize) -> Result<()> {
                        let error = |value| Error::Invalid(format!("static hierarchy: {value:?}"));
                        let mut offset = 0.0;
                        for (index, node) in parent.children.iter().enumerate() {
                            let fraction = node.value / parent.value;
                            let color_index = if depth == 0 { index } else { shade };
                            let color = self.palette[color_index % self.palette.len()];
                            let split_width = bounds[2] >= bounds[3];
                            let child_bounds = if split_width { [bounds[0] + bounds[2] * offset, bounds[1], bounds[2] * fraction, bounds[3]] } else { [bounds[0], bounds[1] + bounds[3] * offset, bounds[2], bounds[3] * fraction] };
                            let start = angles[0] + (angles[1] - angles[0]) * offset;
                            let end = start + (angles[1] - angles[0]) * fraction;
                            let position;
                            if self.sunburst {
                                let inner = self.ring * depth as f64 + 12.0;
                                let outer = inner + self.ring;
                                let segments = (((end - start).abs() * 40.0).ceil() as usize).max(2);
                                let point = |radius: f64, angle: f64| ((self.center.0 + radius * angle.cos()) as i32, (self.center.1 + radius * angle.sin()) as i32);
                                let mut points: Vec<_> = (0..=segments).map(|step| point(outer, start + (end - start) * step as f64 / segments as f64)).collect();
                                points.extend((0..=segments).rev().map(|step| point(inner, start + (end - start) * step as f64 / segments as f64)));
                                self.root.draw(&Polygon::new(points.clone(), color.mix(1.0 - depth as f64 * 0.15).filled())).map_err(error)?;
                                points.push(points[0]);
                                self.root.draw(&PathElement::new(points, WHITE)).map_err(error)?;
                                position = point((inner + outer) / 2.0, (start + end) / 2.0);
                            } else {
                                let [left, top, width, height] = child_bounds;
                                self.root.draw(&Rectangle::new([(left as i32, top as i32), ((left + width) as i32, (top + height) as i32)], color.filled())).map_err(error)?;
                                position = (left as i32 + 3, top as i32 + 3);
                            }
                            self.paint(node, child_bounds, [start, end], depth + 1, color_index)?;
                            if !self.sunburst {
                                let [left, top, width, height] = child_bounds;
                                self.root.draw(&Rectangle::new([(left as i32, top as i32), ((left + width) as i32, (top + height) as i32)], WHITE)).map_err(error)?;
                            }
                            if node.children.is_empty() || self.sunburst || self.labels != Some(ParentLabelLayout::None) {
                                if !self.sunburst && !node.children.is_empty() && self.labels == Some(ParentLabelLayout::Banner) {
                                    self.root.draw(&Rectangle::new([(position.0 - 2, position.1 - 2), ((child_bounds[0] + child_bounds[2]) as i32, position.1 + 12)], WHITE.mix(0.8).filled())).map_err(error)?;
                                }
                                self.root.draw(&Text::new(format!("{}: {}", node.name, node.value), position, ("sans-serif", 10).into_font().color(&self.ink))).map_err(error)?;
                            }
                            offset += fraction;
                        }
                        Ok(())
                    }
                }
                HierarchyPainter { root: &root, palette: &palette, ink, labels: hierarchy.parent_labels, sunburst: kind == ChartKind::Sunburst, center: (width / 2.0, height / 2.0), ring: (width.min(height) * 0.4 - 12.0) / hierarchy.paths[0].len() as f64 }
                    .paint(&tree, plot, [-std::f64::consts::FRAC_PI_2, std::f64::consts::TAU - std::f64::consts::FRAC_PI_2], 0, 0)?;
            }
            _ => return Err(unsupported()),
        }
        root.present().map_err(error)?;
    }
    if svg.len() > 1024 * 1024 { return Err(Error::Limit("static chart SVG > 1 MiB".into())); }
    Ok(svg)
}

fn chart_label(
    options: &crate::model::ChartOptions,
    series: &str,
    category: &str,
    value: f64,
    plotted: f64,
    percent: bool,
) -> Option<String> {
    let labels = options.data_labels.as_ref()?;
    let mut parts = Vec::new();
    if labels.show_series_name {
        parts.push(series.into());
    }
    if labels.show_category_name {
        parts.push(category.into());
    }
    if labels.show_value {
        parts.push(value.to_string());
    }
    if labels.show_percent && percent {
        parts.push(format!("{plotted:.1}%"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}
