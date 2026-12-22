use crate::{model::{Deck, Element, Issue, TextFormat, Bullet, validate_deck}, design::Theme, Error, Result};
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, Wrap};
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
    if INSTALLED.get() != Some(&(std::ptr::from_ref(fonts) as usize)) { return None; }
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
}

#[derive(Serialize)]
pub struct LayoutReport { pub engine: String, pub office_parity_verified: bool, pub measurements: Vec<Measurement>, pub fonts: Vec<String>, pub issues: Vec<Issue> }

fn measure(fonts: &mut FontSystem, slide: &str, id: &str, text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Measurement {
    if !format.paragraphs.is_empty() || format.bullet != Bullet::None { return measure_rich(fonts, slide, id, text, width, height, size, bold, format, theme); }
    measure_plain(fonts, slide, id, text, width, height, size, bold, format, theme).0
}

fn measure_plain(fonts: &mut FontSystem, slide: &str, id: &str, text: &str, width: f64, height: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> (Measurement, bool) {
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
    (Measurement { slide_id: slide.into(), element_id: id.into(), width, height, measured_width, measured_height, lines,
        overflow: !text.is_empty() && (measured_width as f64 > width + 1.0 || measured_height as f64 > height + 1.0), missing_glyphs: missing, requested_family: family.into(), fonts: used.into_iter().collect() }, soft_cjk_orphan)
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
            let (Element::Text { text, font_size, bold, format, .. } | Element::Shape { text, font_size, bold, format, .. }) = element else { return None; };
            crate::rich_text::validate_element(element).ok()?;
            let (id, _, _, width, height) = element.bounds();
            let frame = format.content_frame(width, height, matches!(element, Element::Shape { .. }));
            let measurement = measure(fonts, &slide.id, id, text, frame[2], frame[3], *font_size, *bold, format, theme);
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
    let paragraphs = crate::rich_text::paragraphs(text, format);
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let runs = crate::rich_text::paragraph_runs(paragraph, format, index);
        let styles: Vec<_> = runs.iter().map(|run| { let mut style = RunStyle::frame(size, "@dk1", bold, format); style.overlay(&run.style); style }).collect();
        let families: Vec<_> = runs.iter().zip(&styles).map(|(run, style)| crate::fonts::requested_family(&run.text, style.font_family.as_deref(), theme).to_owned()).collect();
        if requested.is_empty() { requested = families.first().cloned().unwrap_or_else(|| theme.fonts.minor.clone()); }
        let (maximum_size, line_height) = crate::rich_text::paragraph_metrics(&styles, size, paragraph.line_spacing);
        let (wrap_inset, _) = crate::rich_text::paragraph_insets(paragraph, format, size);
        let tab_reserve = if runs.iter().any(|run| run.text.contains('\t')) { paragraph.tabs.last().map_or(maximum_size * 4.0, |tab| tab.position as f64 / 9525.0) } else { 0.0 };
        let inset = wrap_inset + tab_reserve;
        let available = width - inset;
        exhausted_width |= available <= 0.0;
        let default_attrs = Attrs::new().family(Family::Name(&requested));
        let mut buffer = Buffer::new(fonts, Metrics::new(maximum_size as f32, line_height as f32));
        buffer.set_size(Some(available.max(1.0) as f32), None); buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_rich_text(runs.iter().zip(&styles).zip(&families).map(|((run, style), family)| {
            let attrs = Attrs::new().family(Family::Name(family)).weight(crate::fonts::weight(fonts, family, style.bold.unwrap_or(bold), style.italic.unwrap_or(false))).style(if style.italic.unwrap_or(false) { Style::Italic } else { Style::Normal }).metrics(Metrics::new(style.font_size.unwrap_or(size) as f32, line_height as f32));
            (run.text.as_str(), attrs)
        }), &default_attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
        let mut paragraph_height = line_height as f32;
        for run in buffer.layout_runs() {
            measured_width = measured_width.max(run.line_w + inset as f32); paragraph_height = paragraph_height.max(run.line_top + run.line_height); lines += 1;
            for glyph in run.glyphs {
                if glyph.glyph_id == 0 { missing += 1; }
                if let Some(face) = fonts.db().face(glyph.font_id) { if let Some((name, _)) = face.families.iter().find(|(name, _)| families.iter().any(|family| name.eq_ignore_ascii_case(family))).or_else(|| face.families.first()) { used.insert(name.clone()); } }
            }
        }
        let raise = styles.iter().map(|style| style.baseline.unwrap_or(0).max(0) as f64 * style.font_size.unwrap_or(size) / 100000.0).fold(0.0, f64::max);
        let lower = styles.iter().map(|style| -style.baseline.unwrap_or(0).min(0) as f64 * style.font_size.unwrap_or(size) / 100000.0).fold(0.0, f64::max);
        let before = paragraph.space_before.map_or(0.0, |spacing| spacing_pixels(spacing, maximum_size));
        let after = paragraph.space_after.map_or(0.0, |spacing| spacing_pixels(spacing, maximum_size));
        measured_height += paragraph_height + (raise + lower + before + after) as f32;
    }
    Measurement { slide_id: slide.into(), element_id: id.into(), width, height, measured_width, measured_height, lines,
        overflow: !text.is_empty() && (exhausted_width || measured_width as f64 > width + 1.0 || measured_height as f64 > height + 1.0), missing_glyphs: missing, requested_family: requested, fonts: used.into_iter().collect() }
}

fn visit(fonts: &mut FontSystem, slide: &str, elements: &[Element], measurements: &mut Vec<Measurement>, characters: &mut usize, theme: &Theme, visible_only: bool) -> Result<()> {
    for element in elements {
    if visible_only && element.visual().is_some_and(|visual| visual.hidden) { continue; }
        let (id, _, _, width, height) = element.bounds();
        match element {
            Element::Text { text, font_size, bold, format, .. } | Element::Shape { text, font_size, bold, format, .. } => {
                crate::rich_text::validate_element(element)?;
                *characters += text.chars().count();
                if *characters > 200_000 { return Err(Error::Limit("layout measurement > 200000 characters".into())); }
                let bounds = format.content_frame(width, height, matches!(element, Element::Shape { .. }));
                measurements.push(measure(fonts, slide, id, text, bounds[2], bounds[3], *font_size, *bold, format, theme));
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
                    if !text.is_empty() && (text_width <= 0.0 || text_height <= 0.0) { measurement.overflow = true; }
                    measurements.push(measurement);
                } }
            }
            Element::Group { children, .. } => visit(fonts, slide, children, measurements, characters, theme, visible_only)?,
            _ => {}
        }
    }
    Ok(())
}

pub fn measure_layout(deck: &Deck) -> Result<LayoutReport> {
    measure_layout_scope(deck, false)
}

pub(crate) fn measure_visible_layout(deck: &Deck) -> Result<LayoutReport> {
    measure_layout_scope(deck, true)
}

fn measure_layout_scope(deck: &Deck, visible_only: bool) -> Result<LayoutReport> {
    let _phase = crate::timing::span(crate::timing::Phase::Layout);
    validate_deck(deck)?;
    let mut fonts = lock_installed().map_err(|_| Error::Invalid("font measurement state unavailable".into()))?;
    let mut document_fonts = crate::fonts::document_system(&fonts, deck)?;
    let fonts = document_fonts.as_mut().unwrap_or(&mut fonts);
    if fonts.db().faces().next().is_none() { return Err(Error::Unsupported("no installed fonts available for measurement".into())); }
    let mut measurements = Vec::new(); let mut characters = 0;
    let fallback = Theme::default();
    for slide in &deck.slides { visit(fonts, &slide.id, &slide.elements, &mut measurements, &mut characters, crate::design::slide_theme(slide, deck.design.as_ref()).unwrap_or(&fallback), visible_only)?; }
    if let Some(design) = &deck.design {
        let mut active_layouts = BTreeSet::new();
        let mut active_masters = BTreeSet::new();
        for slide in &deck.slides {
            if let Some(layout) = slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id)).or_else(|| design.layouts.first()) {
                active_layouts.insert(&layout.id);
                if !slide.hide_master_graphics { active_masters.insert(&layout.master_id); }
            }
        }
        for master in &design.masters {
            if visible_only && !active_masters.contains(&master.id) { continue; }
            for element in &master.elements {
                if visible_only && matches!(element, Element::Text { format, .. } if format.placeholder.is_some()) { continue; }
                visit(fonts, &format!("master:{}", master.id), std::slice::from_ref(element), &mut measurements, &mut characters, crate::design::master_theme(design, &master.id), visible_only)?;
            }
        }
        for layout in &design.layouts {
            if visible_only && !active_layouts.contains(&layout.id) { continue; }
            for element in &layout.elements {
                if visible_only && matches!(element, Element::Text { format, .. } if format.placeholder.is_some()) { continue; }
                visit(fonts, &format!("layout:{}", layout.id), std::slice::from_ref(element), &mut measurements, &mut characters, crate::design::master_theme(design, &layout.master_id), visible_only)?;
            }
        }
    }
    let mut issues = vec![Issue { code: "OFFICE_PARITY_UNVERIFIED".into(), severity: "warning".into(), message: "Measurements use installed fonts and cosmic-text, not Office's text engine. Charts and images require separate visual review.".into() }];
    let mut used = BTreeSet::new();
    for measurement in &measurements {
        used.extend(measurement.fonts.iter().cloned());
        if measurement.overflow { issues.push(Issue { code: "TEXT_OVERFLOW".into(), severity: "error".into(), message: format!("{} / {} needs {:.1}px height in a {:.1}px frame", measurement.slide_id, measurement.element_id, measurement.measured_height, measurement.height) }); }
        if measurement.missing_glyphs > 0 { issues.push(Issue { code: "MISSING_GLYPHS".into(), severity: "error".into(), message: format!("{} / {} has {} unresolved glyphs", measurement.slide_id, measurement.element_id, measurement.missing_glyphs) }); }
        if !measurement.fonts.is_empty() && !measurement.fonts.contains(&measurement.requested_family) { issues.push(Issue { code: "FONT_FALLBACK".into(), severity: "warning".into(), message: format!("{} / {} requested {}, used {}", measurement.slide_id, measurement.element_id, measurement.requested_family, measurement.fonts.join(", ")) }); }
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

/// Height the text needs at the given width and size.
pub(crate) fn text_height(text: &str, width: f64, size: f64, bold: bool, format: &TextFormat, theme: &Theme) -> Result<f64> {
    let mut fonts = installed_fonts()?;
    Ok(f64::from(measure(&mut fonts, "fit", "text", text, width, 4096.0, size, bold, format, theme).measured_height))
}

/// ID of the first text frame (including table cells and group children) that overflows.
pub(crate) fn first_overflow(elements: &[Element], theme: &Theme) -> Result<Option<String>> {
    let mut fonts = installed_fonts()?;
    let (mut measurements, mut characters) = (Vec::new(), 0);
    visit(&mut fonts, "probe", elements, &mut measurements, &mut characters, theme, false)?;
    Ok(measurements.into_iter().find(|measurement| measurement.overflow).map(|measurement| measurement.element_id))
}

pub(crate) fn fit_part_text(elements: &mut [Element], theme: &Theme) -> Result<()> {
    fit_part_text_with_small_annotations(elements, theme, &BTreeSet::new())
}

pub(crate) fn fit_part_text_with_small_annotations(elements: &mut [Element], theme: &Theme, small_annotations: &BTreeSet<String>) -> Result<()> {
    fit_part_text_except(elements, theme, small_annotations, &BTreeSet::new())
}

pub(crate) fn fit_part_text_except(elements: &mut [Element], theme: &Theme, small_annotations: &BTreeSet<String>, skip_ids: &BTreeSet<String>) -> Result<()> {
    let mut fonts=lock_installed().map_err(|_|Error::Invalid("font measurement state unavailable".into()))?;
    if fonts.db().faces().next().is_none() {return Err(Error::Unsupported("installed fonts are required for part fitting".into()));}
    fn fit(fonts:&mut FontSystem,elements:&mut [Element],theme:&Theme,small_annotations:&BTreeSet<String>,skip_ids:&BTreeSet<String>)->Result<()> {
        for element in elements {
            match element {
                Element::Text {id,text,width,height,font_size,bold,format,..} | Element::Shape {id,text,width,height,font_size,bold,format,..} => {
                    if skip_ids.contains(id) {continue;}
                    let mut size=*font_size;
                    let minimum=if small_annotations.contains(id) {8.0} else {12.0};
                    let bounds = if format.padding.is_some() { format.content_frame(*width, *height, false) } else { [0.0, 0.0, *width, *height] };
                    loop {
                        let result=measure(fonts,"part",id,text,bounds[2],bounds[3],size,*bold,format,theme);
                        if result.missing_glyphs>0 {return Err(Error::Invalid(format!("part text {id} contains unavailable glyphs")));}
                        if !result.overflow {*font_size=size;break;}
                        size-=1.0;
                        if size<minimum {return Err(Error::Invalid(format!("part text {id} does not fit at {minimum}px; shorten the label or reduce item count")));}
                    }
                }
                Element::Group {children,..} => fit(fonts,children,theme,small_annotations,skip_ids)?,
                _ => {}
            }
        }
        Ok(())
    }
    fit(&mut fonts,elements,theme,small_annotations,skip_ids)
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
        let measurement = Measurement { slide_id: String::new(), element_id: String::new(), width: 1.0, height: 1.0, measured_width: 1.0, measured_height: 1.0, lines: 1, overflow: false, missing_glyphs: 0, requested_family: String::new(), fonts: Vec::new() };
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
        fit_part_text(&mut padded, &Theme::default()).unwrap();
        let mut fonts = FontSystem::new();
        let mut measurements = Vec::new();
        visit(&mut fonts, "slide", &padded, &mut measurements, &mut 0, &Theme::default(), false).unwrap();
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