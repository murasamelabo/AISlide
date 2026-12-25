use crate::{model::{Deck, Element, Issue, TextFormat, Bullet, validate_deck}, design::Theme, Error, Result};
use cosmic_text::{Attrs, Buffer, Family, FontSystem, LayoutGlyph, Metrics, Shaping, Style, Wrap};
use serde::Serialize;
use std::{cell::RefCell, collections::{BTreeSet, HashMap}, sync::{Mutex, OnceLock}};

static FONTS: OnceLock<Mutex<FontSystem>> = OnceLock::new();
/// Where the installed fonts of `FONTS` are, which is how a measurement knows that it reads them and not a deck's own fonts.
static INSTALLED: OnceLock<usize> = OnceLock::new();

fn lock_installed() -> std::sync::LockResult<std::sync::MutexGuard<'static, FontSystem>> {
    let fonts = FONTS.get_or_init(|| Mutex::new(crate::fonts::system())).lock();
    if let Ok(fonts) = &fonts { INSTALLED.get_or_init(|| std::ptr::from_ref::<FontSystem>(fonts) as usize); }
    fonts
}

/// What `measure_plain` and `measure_rich` answered on this thread, by everything that they read. A text that is measured again with the
/// same fonts, size and frame is then not shaped again: creating a guided deck measures about half of its texts more than once (while
/// fitting them, then for the layout report). Only measurements with the installed fonts are kept. A deck that carries its own fonts is
/// measured with a font system of its own, and nothing here could tell that one from another deck's.
struct Remembered { entries: HashMap<String, (Measurement, bool)>, bytes: usize }

/// The keys and answers that one thread keeps; beyond this it starts again from nothing.
const MAX_REMEMBERED_BYTES: usize = 4 * 1024 * 1024;

thread_local! {
    static REMEMBERED: RefCell<Remembered> = RefCell::new(Remembered { entries: HashMap::new(), bytes: 0 });
}

/// The key of a measurement: every input of the two measuring functions but the slide and element names, which they only copy into their
/// answer. The format and the theme fonts are written out whole, so a field added to either is part of the key without a change here.
/// `None` for fonts other than the installed ones.
fn measurement_key(fonts: &FontSystem, rich: bool, text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Option<String> {
    #[cfg(test)]
    if tests::FORGETFUL.with(std::cell::Cell::get) { return None; }
    if INSTALLED.get() != Some(&(std::ptr::from_ref(fonts) as usize)) || crate::rich_text::earlier() { return None; }
    // The text comes last, so that nothing in it can be read as another part of the key.
    Some(format!("{}\u{0}{:x}\u{0}{:x}\u{0}{:x}\u{0}{bold}\u{0}{format:?}\u{0}{:?}\u{0}{text}", u8::from(rich), width.to_bits(), height.to_bits(), size.to_bits(), theme.fonts))
}

fn recall(key: &str, slide: &str, id: &str) -> Option<(Measurement, bool)> {
    REMEMBERED.with(|remembered| remembered.borrow().entries.get(key).map(|(measurement, orphan)| (Measurement { slide_id: slide.into(), element_id: id.into(), ..measurement.clone() }, *orphan)))
}

fn remember(key: String, measurement: &Measurement, orphan: bool) {
    let bytes = key.len() + measurement.requested_family.len() + measurement.fonts.iter().map(|font| font.len() + 24).sum::<usize>() + 160;
    if bytes > MAX_REMEMBERED_BYTES / 4 { return; }
    REMEMBERED.with(|remembered| {
        let mut remembered = remembered.borrow_mut();
        if remembered.bytes + bytes > MAX_REMEMBERED_BYTES { remembered.entries.clear(); remembered.bytes = 0; }
        let kept = Measurement { slide_id: String::new(), element_id: String::new(), ..measurement.clone() };
        if remembered.entries.insert(key, (kept, orphan)).is_none() { remembered.bytes += bytes; }
    });
}

#[derive(Clone, Serialize)]
pub struct Measurement {
    pub slide_id: String, pub element_id: String, pub width: f64, pub height: f64,
    pub measured_width: f32, pub measured_height: f32, pub lines: usize, pub overflow: bool,
    pub missing_glyphs: usize, pub requested_family: String, pub fonts: Vec<String>,
    /// Whether a paragraph has no width left beside its indents.
    #[serde(skip)] exhausted: bool,
}

impl Measurement {
    /// Whether the text is wider or higher than its frame by more than `spare` pixels.
    fn exceeds(&self, spare: f64) -> bool { f64::from(self.measured_width) > self.width + spare || f64::from(self.measured_height) > self.height + spare }
}

/// By how many pixels a text may exceed its frame on the usual page, for other fonts and roundings.
const SPARE: f64 = 1.0;

/// The same on the page of a deck. What has room on the usual page has it on a larger one as well.
fn spare(deck: &Deck) -> f64 { let (across, down) = crate::canvas::from_usual((deck.width, deck.height)); SPARE * across.min(down).max(1.0) }

#[derive(Serialize)]
pub struct LayoutReport { pub engine: String, pub office_parity_verified: bool, pub measurements: Vec<Measurement>, pub fonts: Vec<String>, pub issues: Vec<Issue> }

/// Whether a text is measured with its paragraphs and bullets.
fn rich(format: &TextFormat) -> bool { !format.paragraphs.is_empty() || format.bullet != Bullet::None }

fn measure(fonts: &mut FontSystem, slide: &str, id: &str, text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Measurement {
    if rich(format) { return measure_rich(fonts, slide, id, text, width, height, size, bold, format, theme); }
    measure_plain(fonts, slide, id, text, width, height, size, bold, format, theme).0
}

fn measure_plain(fonts: &mut FontSystem, slide: &str, id: &str, text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> (Measurement, bool) {
    // Tab stops belong to paragraphs, which only the rich measurement knows.
    if text.contains('\t') { return (measure_rich(fonts, slide, id, text, width, height, size, bold, format, theme), false); }
    let _phase = crate::timing::span(crate::timing::Phase::Measure);
    let key = measurement_key(fonts, false, text, width, height, size, bold, format, theme);
    if let Some(known) = key.as_ref().and_then(|key| recall(key, slide, id)) { return known; }
    let measured = shape_plain(fonts, slide, id, text, width, height, size, bold, format, theme);
    if let Some(key) = key { remember(key, &measured.0, measured.1); }
    measured
}

fn shape_plain(fonts: &mut FontSystem, slide: &str, id: &str, text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> (Measurement, bool) {
    #[cfg(test)]
    tests::SHAPED.with(|shaped| shaped.set(shaped.get() + 1));
    let family = crate::fonts::requested_family(text, format.font_family.as_deref(), theme);
    let available_width = width - if format.bullet == Bullet::None { 0.0 } else { size };
    let mut buffer = Buffer::new(fonts, Metrics::new(size as f32, (size * 1.15) as f32));
    buffer.set_size(Some(available_width.max(1.0) as f32), None);
    buffer.set_wrap(Wrap::WordOrGlyph);
    buffer.set_text(text, &Attrs::new().family(Family::Name(family)).weight(crate::fonts::weight(fonts, family, bold, format.italic)).style(if format.italic { Style::Italic } else { Style::Normal }), Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    let mut measured_width = 0.0f32; let mut measured_height = 0.0f32; let mut lines = 0; let mut missing = 0;
    let mut used = BTreeSet::new();
    let mut previous_line = None;
    let mut soft_cjk_orphan = false;
    let mut runs = buffer.layout_runs().peekable();
    while let Some(run) = runs.next() {
        measured_width = measured_width.max(run.line_w); measured_height = measured_height.max(run.line_top + run.line_height); lines += 1;
        if previous_line == Some(run.line_i) && runs.peek().is_none_or(|next| next.line_i != run.line_i) {
            let logical_text = buffer.lines[run.line_i].text();
            let clusters: BTreeSet<_> = run.glyphs.iter().filter(|glyph| logical_text.get(glyph.start..glyph.end).is_some_and(|cluster| !cluster.chars().all(char::is_whitespace))).map(|glyph| (glyph.start, glyph.end)).collect();
            soft_cjk_orphan |= clusters.len() == 1 && clusters.iter().any(|&(start, end)| {
                logical_text.get(start..end).is_some_and(|cluster| cluster.chars().any(|character| matches!(character, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')))
            });
        }
        previous_line = Some(run.line_i);
        for glyph in run.glyphs {
            if glyph.glyph_id == 0 { missing += 1; }
            if let Some(face) = fonts.db().face(glyph.font_id) { if let Some((name, _)) = face.families.iter().find(|(name, _)| name.eq_ignore_ascii_case(family)).or_else(|| face.families.first()) { used.insert(name.clone()); } }
        }
    }
    let mut measurement = Measurement { slide_id: slide.into(), element_id: id.into(), width, height, measured_width, measured_height, lines, overflow: false,
        missing_glyphs: missing, requested_family: family.into(), fonts: used.into_iter().collect(), exhausted: false };
    measurement.overflow = !text.is_empty() && measurement.exceeds(SPARE);
    (measurement, soft_cjk_orphan)
}

pub(crate) fn graph_text_metrics(text: &str, width: f64, height: f64, size: f64, bold: bool, theme: &Theme) -> Result<(Measurement, bool)> {
    let mut fonts = lock_installed().map_err(|_| Error::Invalid("font measurement state unavailable".into()))?;
    if fonts.db().faces().next().is_none() { return Err(Error::Unsupported("installed fonts are required for graph text fitting".into())); }
    Ok(measure_plain(&mut fonts, "graph", "text", text, width, height, size, bold, &TextFormat::default(), theme))
}

pub(crate) fn graph_rich_metrics(text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Result<Measurement> {
    let mut fonts = lock_installed().map_err(|_| Error::Invalid("font measurement state unavailable".into()))?;
    if fonts.db().faces().next().is_none() { return Err(Error::Unsupported("installed fonts are required for graph text fitting".into())); }
    Ok(measure(&mut fonts, "graph", "text", text, width, height, size, bold, format, theme))
}

/// The width and height the laid-out text of each element takes inside its content frame, in order. `None` where it cannot be
/// measured: no installed fonts, text that does not validate, or an element without text.
pub(crate) fn text_extents(deck: &Deck, slide: &crate::model::Slide, elements: &[&Element]) -> Vec<Option<(f64, f64)>> {
    let measured = || -> Option<Vec<Option<(f64, f64)>>> {
        let mut fonts = lock_installed().ok()?;
        let mut document_fonts = crate::fonts::document_system(&fonts, deck).ok()?;
        let fonts = document_fonts.as_mut().unwrap_or(&mut fonts);
        if fonts.db().faces().next().is_none() { return None; }
        let fallback = Theme::default();
        let theme = crate::design::slide_theme(slide, deck.design.as_ref()).unwrap_or(&fallback);
        Some(elements.iter().map(|element| {
            let element = &*crate::autofit::drawn(element);
            let (Element::Text { text, font_size, bold, format, .. } | Element::Shape { text, font_size, bold, format, .. }) = element else { return None; };
            crate::rich_text::validate_element(element).ok()?;
            let frame = element.content_frame();
            let measurement = measure(fonts, &slide.id, element.bounds().0, text, frame[2], frame[3], *font_size, *bold, format, theme);
            Some((f64::from(measurement.measured_width), f64::from(measurement.measured_height)))
        }).collect())
    };
    measured().unwrap_or_else(|| vec![None; elements.len()])
}

fn measure_rich(fonts: &mut FontSystem, slide: &str, id: &str, text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Measurement {
    let _phase = crate::timing::span(crate::timing::Phase::Measure);
    let key = measurement_key(fonts, true, text, width, height, size, bold, format, theme);
    if let Some((known, _)) = key.as_ref().and_then(|key| recall(key, slide, id)) { return known; }
    let measured = shape_rich(fonts, slide, id, text, width, height, size, bold, format, theme);
    if let Some(key) = key { remember(key, &measured, false); }
    measured
}

fn shape_rich(fonts: &mut FontSystem, slide: &str, id: &str, text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Measurement {
    use crate::rich_text::{RunStyle, Spacing};
    #[cfg(test)]
    tests::SHAPED.with(|shaped| shaped.set(shaped.get() + 1));
    let mut measured_width = 0.0f32; let mut measured_height = 0.0f32; let mut lines = 0; let mut missing = 0;
    let mut exhausted_width = false;
    let mut used = BTreeSet::new(); let mut requested = String::new();
    let spacing_pixels = |spacing: Spacing, size: f64| match spacing { Spacing::Percent(value) => size * value as f64 / 100000.0, Spacing::Points(value) => value as f64 / 75.0 };
    let paragraphs = crate::rich_text::shown(text, format);
    let frame = RunStyle::frame(size, "@dk1", bold, format);
    for (index, (paragraph, marker)) in paragraphs.iter().zip(crate::rich_text::markers(&paragraphs, format)).enumerate() {
        let laid_out = crate::paragraph_lines::Lines::new(fonts, paragraph, marker.as_deref(), format, &frame, size, width, None, theme);
        let crate::paragraph_lines::Lines { styles, families, .. } = &laid_out;
        let (maximum_size, line_height) = (laid_out.size, laid_out.line_height);
        if requested.is_empty() { requested = families.first().unwrap_or(&theme.fonts.minor).clone(); }
        exhausted_width |= laid_out.exhausted;
        let mut paragraph_height = line_height as f32;
        let mut count = |glyph: &LayoutGlyph, families: &[String]| {
            if glyph.glyph_id == 0 { missing += 1; }
            if let Some(face) = fonts.db().face(glyph.font_id) { if let Some((name, _)) = face.families.iter().find(|(name, _)| families.iter().any(|family| name.eq_ignore_ascii_case(family))).or_else(|| face.families.first()) { used.insert(name.clone()); } }
        };
        for run in laid_out.buffer.layout_runs() {
            measured_width = measured_width.max(run.line_w + laid_out.margin as f32); paragraph_height = paragraph_height.max(run.line_top + run.line_height); lines += 1;
            for glyph in run.glyphs.iter().filter(|glyph| glyph.metadata != crate::paragraph_lines::INDENT) { count(glyph, families); }
        }
        if let Some(marker) = &laid_out.marker { for glyph in &marker.glyphs { count(glyph, std::slice::from_ref(&marker.family)); } }
        let raise = styles.iter().map(|style| style.baseline.unwrap_or(0).max(0) as f64 * style.font_size.unwrap_or(size) / 100000.0).fold(0.0, f64::max);
        let lower = styles.iter().map(|style| -style.baseline.unwrap_or(0).min(0) as f64 * style.font_size.unwrap_or(size) / 100000.0).fold(0.0, f64::max);
        // The space above the first paragraph and below the last one counts for nothing (`render`).
        let before = paragraph.space_before.filter(|_| index > 0).map_or(0.0, |spacing| spacing_pixels(spacing, maximum_size));
        let after = paragraph.space_after.filter(|_| index + 1 < paragraphs.len()).map_or(0.0, |spacing| spacing_pixels(spacing, maximum_size));
        measured_height += paragraph_height + (raise + lower + before + after) as f32;
    }
    let mut measurement = Measurement { slide_id: slide.into(), element_id: id.into(), width, height, measured_width, measured_height, lines, overflow: false,
        missing_glyphs: missing, requested_family: requested, fonts: used.into_iter().collect(), exhausted: exhausted_width };
    measurement.overflow = !text.is_empty() && (exhausted_width || measurement.exceeds(SPARE));
    measurement
}

fn visit(fonts: &mut FontSystem, slide: &str, elements: &[Element], measurements: &mut Vec<Measurement>, characters: &mut usize, theme: &Theme, visible_only: bool, spare: f64) -> Result<()> {
    let allowed = |measurement: &mut Measurement| measurement.overflow &= measurement.exhausted || measurement.exceeds(spare);
    for element in elements {
    if visible_only && element.visual().is_some_and(|visual| visual.hidden) { continue; }
        let element = &*if matches!(element, Element::Group { .. }) { std::borrow::Cow::Borrowed(element) } else { crate::autofit::drawn(element) };
        let (id, _, _, width, height) = element.bounds();
        match element {
            Element::Text { text, font_size, bold, format, .. } | Element::Shape { text, font_size, bold, format, .. } => {
                crate::rich_text::validate_element(element)?;
                *characters += text.chars().count();
                if *characters > 200_000 { return Err(Error::Limit("layout measurement > 200000 characters".into())); }
                let bounds = element.content_frame();
                let mut measurement = measure(fonts, slide, id, text, bounds[2], bounds[3], *font_size, *bold, format, theme);
                allowed(&mut measurement);
                if measurement.overflow && crate::preset_shapes::holds(element, [f64::from(measurement.measured_width), f64::from(measurement.measured_height)]) { measurement.overflow = false; }
                measurements.push(measurement);
            }
            Element::Table { rows, font_size, format, .. } => {
                let columns = crate::table_format::tracks(format.column_widths.as_ref(), rows[0].len(), width)?;
                let heights = crate::table_format::tracks(format.row_heights.as_ref(), rows.len(), height)?;
                for (row_index, row) in rows.iter().enumerate() { for (column, text) in row.iter().enumerate() {
                    let merge = format.merge_at(row_index, column);
                    if merge.is_some_and(|region| (region.row, region.column) != (row_index, column)) { continue; }
                    let cell_width = columns[column..column + merge.map_or(1, |region| region.col_span)].iter().sum::<f64>();
                    let cell_height = heights[row_index..row_index + merge.map_or(1, |region| region.row_span)].iter().sum::<f64>();
                    let style = format.cell_style(row_index, column);
                    let padding = style.padding.clone().unwrap_or(crate::table_format::CellPadding { left: 6.0, right: 6.0, top: 6.0, bottom: 6.0 });
                    let text_width = cell_width - padding.left - padding.right;
                    let text_height = cell_height - padding.top - padding.bottom;
                    *characters += text.chars().count();
                    if *characters > 200_000 { return Err(Error::Limit("layout measurement > 200000 characters".into())); }
                    let mut measurement = measure(fonts, slide, &format!("{id}[{},{}]", row_index + 1, column + 1), text, text_width, text_height, *font_size, row_index == 0, &style.text(text), theme);
                    allowed(&mut measurement);
                    if !text.is_empty() && (text_width <= 0.0 || text_height <= 0.0) { measurement.overflow = true; }
                    measurements.push(measurement);
                } }
            }
            Element::Group { children, .. } => visit(fonts, slide, children, measurements, characters, theme, visible_only, spare)?,
            _ => {}
        }
    }
    Ok(())
}

pub fn measure_layout(deck: &Deck) -> Result<LayoutReport> {
    measure_layout_scope(deck, false, spare(deck))
}

pub(crate) fn measure_visible_layout(deck: &Deck) -> Result<LayoutReport> {
    measure_layout_scope(deck, true, spare(deck))
}

/// Measures what is drawn for the usual page, on a page of any size that only holds it.
pub(crate) fn measure_drawing(deck: &Deck) -> Result<LayoutReport> {
    measure_layout_scope(deck, false, SPARE)
}

fn measure_layout_scope(deck: &Deck, visible_only: bool, spare: f64) -> Result<LayoutReport> {
    let _phase = crate::timing::span(crate::timing::Phase::Layout);
    validate_deck(deck)?;
    let mut fonts = lock_installed().map_err(|_| Error::Invalid("font measurement state unavailable".into()))?;
    let mut document_fonts = crate::fonts::document_system(&fonts, deck)?;
    let fonts = document_fonts.as_mut().unwrap_or(&mut fonts);
    if fonts.db().faces().next().is_none() { return Err(Error::Unsupported("no installed fonts available for measurement".into())); }
    let mut measurements = Vec::new(); let mut characters = 0;
    let fallback = Theme::default();
    for slide in &deck.slides { visit(fonts, &slide.id, &slide.elements, &mut measurements, &mut characters, crate::design::slide_theme(slide, deck.design.as_ref()).unwrap_or(&fallback), visible_only, spare)?; }
    if let Some(design) = &deck.design {
        let mut active_layouts = BTreeSet::new();
        let mut active_masters = BTreeSet::new();
        for slide in &deck.slides {
            if let Some(layout) = slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id)).or_else(|| design.layouts.first()) {
                if slide.hide_master_graphics { continue; }
                active_layouts.insert(&layout.id);
                if !layout.hides_master() { active_masters.insert(&layout.master_id); }
            }
        }
        for master in &design.masters {
            if visible_only && !active_masters.contains(&master.id) { continue; }
            for element in &master.elements {
                if visible_only && matches!(element, Element::Text { format, .. } if format.placeholder.is_some()) { continue; }
                visit(fonts, &format!("master:{}", master.id), std::slice::from_ref(element), &mut measurements, &mut characters, crate::design::master_theme(design, &master.id), visible_only, spare)?;
            }
        }
        for layout in &design.layouts {
            if visible_only && !active_layouts.contains(&layout.id) { continue; }
            for element in &layout.elements {
                if visible_only && matches!(element, Element::Text { format, .. } if format.placeholder.is_some()) { continue; }
                visit(fonts, &format!("layout:{}", layout.id), std::slice::from_ref(element), &mut measurements, &mut characters, crate::design::master_theme(design, &layout.master_id), visible_only, spare)?;
            }
        }
    }
    let mut issues = vec![Issue { code: "OFFICE_PARITY_UNVERIFIED".into(), severity: "warning".into(), message: "Measurements use installed fonts and cosmic-text, not Office's text engine. Charts and images require separate visual review.".into() }];
    let mut used = BTreeSet::new();
    let numbers: BTreeSet<(&str, &str)> = deck.slides.iter().flat_map(|slide| slide.elements.iter()
        .filter(|element| matches!(element, Element::Text { format, .. } if crate::fields::is_slide_number(format))).map(move |element| (slide.id.as_str(), element.bounds().0))).collect();
    for measurement in &measurements {
        used.extend(measurement.fonts.iter().cloned());
        if measurement.overflow { issues.push(Issue { code: "TEXT_OVERFLOW".into(), severity: "error".into(), message: format!("{} / {} needs {:.1}px height in a {:.1}px frame", measurement.slide_id, measurement.element_id, measurement.measured_height, measurement.height) }); }
        if measurement.missing_glyphs > 0 { issues.push(Issue { code: "MISSING_GLYPHS".into(), severity: "error".into(), message: format!("{} / {} has {} unresolved glyphs", measurement.slide_id, measurement.element_id, measurement.missing_glyphs) }); }
        if !measurement.fonts.is_empty() && !measurement.fonts.contains(&measurement.requested_family) && !numbers.contains(&(measurement.slide_id.as_str(), measurement.element_id.as_str())) { issues.push(Issue { code: "FONT_FALLBACK".into(), severity: "warning".into(), message: format!("{} / {} requested {}, used {}", measurement.slide_id, measurement.element_id, measurement.requested_family, measurement.fonts.join(", ")) }); }
    }
    Ok(LayoutReport { engine: "cosmic-text".into(), office_parity_verified: false, measurements, fonts: used.into_iter().collect(), issues })
}

pub(crate) fn fit_metric_size(text: &str, width: f64, height: f64) -> Result<f64> {
    let mut fonts = lock_installed().map_err(|_| Error::Invalid("font measurement state unavailable".into()))?;
    if fonts.db().faces().next().is_none() { return Err(Error::Unsupported("installed fonts are required for metric fitting".into())); }
    for size in [56.0, 52.0, 48.0, 44.0, 40.0, 36.0, 32.0, 28.0, 24.0] {
        let measured = measure(&mut fonts, "metric", "value", text, width, height, size, true, &TextFormat::default(), &Theme::default());
        if !measured.overflow { return Ok(size); }
    }
    Err(Error::Invalid("metric value does not fit its minimum font size".into()))
}

fn installed_fonts() -> Result<std::sync::MutexGuard<'static, FontSystem>> {
    let fonts = lock_installed().map_err(|_| Error::Invalid("font measurement state unavailable".into()))?;
    if fonts.db().faces().next().is_none() { return Err(Error::Unsupported("installed fonts are required for text fitting".into())); }
    Ok(fonts)
}

/// Whether a family is installed where AISlide runs, which is what its preview and measurements can use; `None` when it cannot tell.
pub(crate) fn font_installed(family: &str) -> Option<bool> {
    let fonts = installed_fonts().ok()?;
    Some(fonts.db().query(&cosmic_text::fontdb::Query { families: &[Family::Name(family)], ..Default::default() }).is_some())
}

/// Largest size from `maximum` down to `minimum` in 2px steps at which the text fits the frame.
pub(crate) fn fit_size(text: &str, width: f64, height: f64, range: [f64; 2], bold: bool, format: &TextFormat, theme: &Theme) -> Result<Option<f64>> {
    let mut fonts = installed_fonts()?;
    let [maximum, minimum] = range;
    let mut size = maximum;
    while size >= minimum - 1e-9 {
        if !measure(&mut fonts, "fit", "text", text, width, height, size, bold, format, theme).overflow { return Ok(Some(size)); }
        size -= 2.0;
    }
    Ok(None)
}

/// A frame in which every text stays on one line.
const ENDLESS: [f64; 2] = [100_000.0, 4096.0];

/// Width of a text on one line at the given size.
pub(crate) fn text_width(text: &str, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Result<f64> {
    let mut fonts = installed_fonts()?;
    Ok(f64::from(measure(&mut fonts, "fit", "text", text, ENDLESS[0], ENDLESS[1], size, bold, format, theme).measured_width))
}

/// Gives the width of many texts that are all set alike, as `text_width` does. The part of the key that they share is written once. That takes
/// longer than finding a width that is known, and the search for good line ends asks for hundreds of them.
pub(crate) struct Ruler<'a> { size: f64, bold: bool, format: &'a TextFormat, theme: &'a Theme, key: Option<String> }

impl<'a> Ruler<'a> {
    pub(crate) fn new(size: f64, bold: bool, format: &'a TextFormat, theme: &'a Theme) -> Self {
        let key = installed_fonts().ok().and_then(|fonts| measurement_key(&fonts, rich(format), "", ENDLESS[0], ENDLESS[1], size, bold, format, theme));
        Self { size, bold, format, theme, key }
    }

    pub(crate) fn width(&self, text: &str) -> Result<f64> {
        // A text with a tab is measured with its paragraphs, whatever its format says, so it has another key.
        let known = self.key.as_ref().filter(|_| !text.contains('\t')).and_then(|key| {
            let key = [key.as_str(), text].concat();
            REMEMBERED.with(|remembered| remembered.borrow().entries.get(&key).map(|(measurement, _)| measurement.measured_width))
        });
        match known { Some(width) => Ok(f64::from(width)), None => text_width(text, self.size, self.bold, self.format, self.theme) }
    }
}

/// Height the text needs at the given width and size.
pub(crate) fn text_height(text: &str, width: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Result<f64> {
    let mut fonts = installed_fonts()?;
    Ok(f64::from(measure(&mut fonts, "fit", "text", text, width, 4096.0, size, bold, format, theme).measured_height))
}

/// The cells of a table without merged ones as they are measured, row after row.
pub(crate) fn cells(table: &Element, theme: &Theme) -> Result<Vec<Measurement>> {
    let mut fonts = installed_fonts()?;
    let (mut measurements, mut characters) = (Vec::new(), 0);
    visit(&mut fonts, "probe", std::slice::from_ref(table), &mut measurements, &mut characters, theme, false, SPARE)?;
    Ok(measurements)
}

/// ID of the first text frame (including table cells and group children) that overflows.
pub(crate) fn first_overflow(elements: &[Element], theme: &Theme) -> Result<Option<String>> {
    let mut fonts = installed_fonts()?;
    let (mut measurements, mut characters) = (Vec::new(), 0);
    visit(&mut fonts, "probe", elements, &mut measurements, &mut characters, theme, false, SPARE)?;
    Ok(measurements.into_iter().find(|measurement| measurement.overflow).map(|measurement| measurement.element_id))
}

/// A text of a part that does not fit its frame at `minimum`, the smallest size that its part may give it, or that the font cannot draw.
pub(crate) struct Misfit { pub minimum: f64, pub text: crate::parts::LayoutOverflow }

pub(crate) fn fit_part_text(elements: &mut [Element], theme: &Theme) -> Result<Option<Misfit>> {
    fit_part_text_with_small_annotations(elements, theme, &BTreeSet::new())
}

pub(crate) fn fit_part_text_with_small_annotations(elements: &mut [Element], theme: &Theme, small_annotations: &BTreeSet<String>) -> Result<Option<Misfit>> {
    fit_part_text_except(elements, theme, small_annotations, &BTreeSet::new())
}

/// Reduces the size of every text that does not fit its frame. Answers with the first one that does not fit at the smallest size either: only
/// the caller knows what that text is called in the input.
pub(crate) fn fit_part_text_except(elements: &mut [Element], theme: &Theme, small_annotations: &BTreeSet<String>, skip_ids: &BTreeSet<String>) -> Result<Option<Misfit>> {
    let mut fonts=lock_installed().map_err(|_|Error::Invalid("font measurement state unavailable".into()))?;
    if fonts.db().faces().next().is_none() {return Err(Error::Unsupported("installed fonts are required for part fitting".into()));}
    fn fit(fonts:&mut FontSystem,elements:&mut [Element],theme:&Theme,small_annotations:&BTreeSet<String>,skip_ids:&BTreeSet<String>)->Option<Misfit> {
        for element in elements {
            match element {
                Element::Text {id,text,width,height,font_size,bold,format,..} | Element::Shape {id,text,width,height,font_size,bold,format,..} => {
                    if skip_ids.contains(id) {continue;}
                    let mut size=*font_size;
                    let minimum=if small_annotations.contains(id) {8.0} else {12.0};
                    let bounds = format.padded(*width, *height);
                    loop {
                        let result=measure(fonts,"part",id,text,bounds[2],bounds[3],size,*bold,format,theme);
                        if result.missing_glyphs==0 && !result.overflow {*font_size=size;break;}
                        size-=1.0;
                        if result.missing_glyphs>0 || size<minimum {return Some(Misfit{minimum,text:crate::parts::LayoutOverflow {
                            element_id:id.clone(),text:text.replace('\n'," ").chars().take(40).collect(),missing_glyphs:result.missing_glyphs>0,
                            measured_height:result.measured_height.ceil() as u32,available_height:result.height,measured_width:result.measured_width.ceil() as u32,available_width:result.width,
                        }});}
                    }
                }
                Element::Group {children,..} => if let Some(misfit)=fit(fonts,children,theme,small_annotations,skip_ids) {return Some(misfit);},
                _ => {}
            }
        }
        None
    }
    Ok(fit(&mut fonts,elements,theme,small_annotations,skip_ids))
}

/// A plain text of a part and the width that its words have.
struct Worded<'a> { text: &'a str, size: &'a mut f64, bold: bool, format: &'a TextFormat, room: f64 }

/// The plain texts of a drawing in the order in which they are drawn.
fn worded<'a>(elements: &'a mut [Element], found: &mut Vec<Worded<'a>>) {
    for element in elements {
        match element {
            Element::Text { text, width, height, font_size, bold, format, .. } | Element::Shape { text, width, height, font_size, bold, format, .. } if format.paragraphs.is_empty() && !text.trim().is_empty() => {
                let room = format.padded(*width, *height)[2] - if format.bullet == Bullet::None { 0.0 } else { *font_size };
                found.push(Worded { text, size: font_size, bold: *bold, format, room });
            }
            Element::Group { children, .. } => worded(children, found),
            _ => {}
        }
    }
}

/// Makes the texts of a part smaller that have a word wider than their frame, which the engine would divide wherever the line ends. Texts of one size
/// and weight keep one size, and none becomes larger than the text above it was. A word without the room at 12 px either is divided as ever, and so
/// is one that is longer than any word of a language, such as an address: the whole diagram would get small for it.
pub(crate) fn keep_words_whole(elements: &mut [Element], theme: &Theme) -> Result<()> {
    /// Another font may run a little wider than this one.
    const SPARE: f64 = 1.02;
    const SMALLEST: f64 = 12.0;
    const LONGEST: usize = 24;
    let mut texts = Vec::new();
    worded(elements, &mut texts);
    let mut fonts = lock_installed().map_err(|_| Error::Invalid("font measurement state unavailable".into()))?;
    if fonts.db().faces().next().is_none() { return Ok(()); }
    let before: Vec<(f64, bool)> = texts.iter().map(|text| (*text.size, text.bold)).collect();
    let mut sizes: Vec<f64> = before.iter().map(|(size, _)| *size).collect();
    let together = |sizes: &mut Vec<f64>, of: (f64, bool), size: f64| { for (own, before) in sizes.iter_mut().zip(&before) { if *before == of { *own = own.min(size); } } };
    for text in &texts {
        let (size, mut fitting) = (*text.size, f64::INFINITY);
        let family = crate::fonts::requested_family(text.text, text.format.font_family.as_deref(), theme);
        let format = TextFormat { font_family: Some(family.to_owned()), italic: text.format.italic, ..Default::default() };
        for piece in crate::parts::lines::pieces(text.text) {
            let length = piece.chars().count();
            // Hardly a letter is wider than its size.
            if length > LONGEST || length as f64 * size * 1.1 <= text.room { continue; }
            let width = f64::from(measure(&mut fonts, "part", "word", piece, 100_000.0, 4096.0, size, text.bold, &format, theme).measured_width);
            let most = size * text.room / width.max(1.0);
            if width * SPARE > text.room && most >= SMALLEST { fitting = fitting.min(most); }
        }
        if fitting.is_finite() { together(&mut sizes, (size, text.bold), (fitting / SPARE).floor().max(SMALLEST)); }
    }
    // What stands below a heading is no larger than the heading.
    while let Some(at) = (1..texts.len()).find(|at| before[at - 1].0 >= before[*at].0 && sizes[at - 1] < sizes[*at] && sizes[*at] > SMALLEST) {
        let size = sizes[at - 1].max(SMALLEST);
        together(&mut sizes, before[at], size);
    }
    for (text, size) in texts.into_iter().zip(sizes) { *text.size = size; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// Set by a test to measure without what is remembered, as before measurements were remembered.
        pub(super) static FORGETFUL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// How often a text was shaped.
        pub(super) static SHAPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn forget() { REMEMBERED.with(|remembered| { let mut remembered = remembered.borrow_mut(); remembered.entries.clear(); remembered.bytes = 0; }); }

    #[test]
    fn a_text_measured_again_is_not_shaped_again_and_answers_the_same() {
        let deck = crate::report::compile_report(&crate::report::sample_report()).unwrap().deck;
        let report = |forgetful: bool| {
            FORGETFUL.with(|flag| flag.set(forgetful));
            let report = serde_json::to_string(&measure_layout(&deck).unwrap()).unwrap();
            FORGETFUL.with(|flag| flag.set(false));
            report
        };
        let shaped = || SHAPED.with(std::cell::Cell::get);
        forget();
        let start = shaped();
        let plain = report(true);
        let texts = shaped() - start;
        assert!(texts > 4 && plain.contains("\"measured_width\""), "{texts}");
        // The first report with the memo shapes every text that is not on the deck twice, the second none; all three are the same bytes.
        assert_eq!(report(false), plain);
        let first = shaped() - start - texts;
        assert!(first > 0 && first <= texts, "{first} {texts}");
        assert_eq!(report(false), plain);
        assert_eq!(shaped() - start - texts, first, "a report of texts that were all measured before shaped some again");
        assert_eq!(report(true), plain);
        assert_eq!(shaped() - start - texts, first + texts);

        // The names are the caller's, and a frame of another height or width is a measurement of its own.
        let theme = Theme::default();
        let measure = |slide: &str, id: &str, text: &str, width: f64, height: f64, size: f64, format: &TextFormat| {
            let mut fonts = lock_installed().unwrap();
            serde_json::to_value(super::measure(&mut fonts, slide, id, text, width, height, size, false, format, &theme)).unwrap()
        };
        let rich: TextFormat = serde_json::from_value(serde_json::json!({"bullet":"bullet"})).unwrap();
        for format in [TextFormat::default(), rich] {
            forget();
            let before = shaped();
            let one = measure("a", "one", "Measured twice, shaped once", 200.0, 20.0, 18.0, &format);
            let two = measure("b", "two", "Measured twice, shaped once", 200.0, 20.0, 18.0, &format);
            assert_eq!(shaped() - before, 1);
            assert_eq!((one["slide_id"].as_str(), one["element_id"].as_str(), two["slide_id"].as_str(), two["element_id"].as_str()), (Some("a"), Some("one"), Some("b"), Some("two")));
            let mut renamed = one.clone();
            renamed["slide_id"] = "b".into(); renamed["element_id"] = "two".into();
            assert_eq!(renamed, two);
            assert_eq!(one["overflow"], true, "{one}");
            let tall = measure("a", "one", "Measured twice, shaped once", 200.0, 400.0, 18.0, &format);
            let wide = measure("a", "one", "Measured twice, shaped once", 2000.0, 400.0, 18.0, &format);
            let large = measure("a", "one", "Measured twice, shaped once", 2000.0, 400.0, 36.0, &format);
            assert_eq!(shaped() - before, 4);
            assert_eq!(tall["overflow"], false, "{tall}");
            assert!(wide["lines"].as_u64() < tall["lines"].as_u64() && large["measured_height"].as_f64() > wide["measured_height"].as_f64(), "{tall} {wide} {large}");
            FORGETFUL.with(|flag| flag.set(true));
            let again = [measure("a", "one", "Measured twice, shaped once", 200.0, 20.0, 18.0, &format), measure("a", "one", "Measured twice, shaped once", 200.0, 400.0, 18.0, &format),
                measure("a", "one", "Measured twice, shaped once", 2000.0, 400.0, 18.0, &format), measure("a", "one", "Measured twice, shaped once", 2000.0, 400.0, 36.0, &format)];
            FORGETFUL.with(|flag| flag.set(false));
            assert_eq!(again, [one, tall, wide, large]);
        }
    }

    #[test]
    fn a_ruler_answers_what_a_measurement_of_each_text_answers() {
        let theme = Theme::default();
        let bullet: TextFormat = serde_json::from_value(serde_json::json!({"bullet":"bullet"})).unwrap();
        let named = TextFormat { font_family: Some("@major".into()), ..Default::default() };
        forget();
        for format in [&TextFormat::default(), &bullet, &named] {
            for (size, bold) in [(18.0, false), (18.0, true), (40.0, false)] {
                let ruler = Ruler::new(size, bold, format, &theme);
                let texts = ["検索", "検索基盤の刷新", "Approve it", "n n", "nn", "1,200 万円", "one\ttwo", ""];
                let first: Vec<f64> = texts.iter().map(|text| ruler.width(text).unwrap()).collect();
                let shaped = SHAPED.with(std::cell::Cell::get);
                assert_eq!(texts.iter().map(|text| ruler.width(text).unwrap()).collect::<Vec<_>>(), first);
                assert_eq!(texts.iter().map(|text| text_width(text, size, bold, format, &theme).unwrap()).collect::<Vec<_>>(), first);
                assert_eq!(SHAPED.with(std::cell::Cell::get), shaped, "a width that was known is measured again");
                FORGETFUL.with(|flag| flag.set(true));
                let anew: Vec<f64> = texts.iter().map(|text| Ruler::new(size, bold, format, &theme).width(text).unwrap()).collect();
                FORGETFUL.with(|flag| flag.set(false));
                assert_eq!(anew, first);
                assert!(first[1] > first[0] && first[0] > 0.0, "{first:?}");
            }
        }
    }

    #[test]
    fn only_the_installed_fonts_are_remembered_and_a_plain_and_a_rich_measurement_are_kept_apart() {
        let theme = Theme::default();
        let format = TextFormat::default();
        let installed = lock_installed().unwrap();
        let key = |fonts: &FontSystem, rich: bool, text: &str, theme: &Theme| measurement_key(fonts, rich, text, 100.0, 50.0, 18.0, false, &format, theme);
        let installed: &FontSystem = &installed;
        let plain = key(installed, false, "text", &theme).expect("the installed fonts are remembered");
        assert_ne!(Some(&plain), key(installed, true, "text", &theme).as_ref());
        assert_ne!(Some(&plain), key(installed, false, "text ", &theme).as_ref());
        let mut other = theme.clone();
        other.fonts.minor.push_str(" Other");
        assert_ne!(Some(&plain), key(installed, false, "text", &other).as_ref());
        // A font system of a deck with its own fonts is another object, wherever it lies.
        let own = FontSystem::new_with_locale_and_db("en-US".into(), cosmic_text::fontdb::Database::new());
        assert_eq!(key(&own, false, "text", &theme), None);
        // What is kept stays within its bound: a full memo starts again.
        forget();
        let measurement = Measurement { slide_id: String::new(), element_id: String::new(), width: 1.0, height: 1.0, measured_width: 1.0, measured_height: 1.0, lines: 1, overflow: false, missing_glyphs: 0, requested_family: String::new(), fonts: Vec::new(), exhausted: false };
        let long = "x".repeat(MAX_REMEMBERED_BYTES / 8);
        for index in 0..20 { remember(format!("{index}{long}"), &measurement, false); }
        REMEMBERED.with(|remembered| {
            let remembered = remembered.borrow();
            assert!(remembered.bytes <= MAX_REMEMBERED_BYTES && (1..8).contains(&remembered.entries.len()), "{} {}", remembered.bytes, remembered.entries.len());
        });
        remember("x".repeat(MAX_REMEMBERED_BYTES / 2), &measurement, false);
        assert!(recall(&"x".repeat(MAX_REMEMBERED_BYTES / 2), "a", "b").is_none(), "one answer may not take most of the room");
        forget();
    }

    #[test]
    fn part_fitting_respects_explicit_text_padding() {
        let element: Element = serde_json::from_value(serde_json::json!({"type":"text","id":"padded-part","x":0,"y":0,"width":240,"height":80,"text":"Synthetic content with several words","font_size":28,"color":"@dk1","bold":false,"format":{"padding":{"left":48,"right":48,"top":12,"bottom":12}}})).unwrap();
        let mut padded = vec![element];
        assert!(fit_part_text(&mut padded, &Theme::default()).unwrap().is_none());
        let mut fonts = FontSystem::new();
        let mut measurements = Vec::new();
        visit(&mut fonts, "slide", &padded, &mut measurements, &mut 0, &Theme::default(), false, SPARE).unwrap();
        assert!(!measurements[0].overflow);
        assert_eq!(measurements[0].width, 144.0);
        assert_eq!(measurements[0].height, 56.0);
    }

    #[test]
    fn review_cjk_metrics_only_accumulate_soft_tails_at_hard_paragraph_ends() {
        let theme = Theme::default();
        let (glyph, _) = graph_text_metrics("ア", 200.0, 200.0, 16.0, false, &theme).unwrap();
        assert_eq!(glyph.missing_glyphs, 0);
        let glyph_width = f64::from(glyph.measured_width);
        for (text, width, expected) in [
            ("アイウ\nOK", glyph_width * 2.1, true),
            ("OK\nアイウ", glyph_width * 2.1, true),
            ("アイウOK", glyph_width * 1.1, false),
            ("アイ\nク", glyph_width * 2.1, false),
        ] {
            let (metrics, orphan) = graph_text_metrics(text, width, 200.0, 16.0, false, &theme).unwrap();
            assert!(!metrics.overflow); assert_eq!(metrics.missing_glyphs, 0);
            assert_eq!(orphan, expected, "{text}: {} lines", metrics.lines);
            if text == "アイウOK" { assert!(metrics.lines >= 4, "fixture must have intermediate single-glyph wraps"); }
        }
    }
}