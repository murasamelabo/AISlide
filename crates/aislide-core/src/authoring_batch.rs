use crate::{document::{self, Document, Transaction, TransactionResult}, model::{Connection, ConnectorRouting, Crop, Deck, Element}, rich_text::{RichParagraph, RichRun, RunStyle}, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }

impl Frame {
    /// The frame for `element`. That of a turned one stands upright, and may reach over the edge where the element does not. The check of the deck knows it.
    fn validate(&self, element: &Element) -> Result<()> {
        let least = if crate::model::turn(element) == 0.0 { 0.0 } else { -4096.0 };
        if [self.x, self.y].iter().any(|value| !(least..=4096.0).contains(value)) || [self.width, self.height].iter().any(|value| !(0.0..=4096.0).contains(value)) || self.width <= 0.0 || self.height <= 0.0 {
            return Err(Error::Invalid("frame requires finite nonnegative coordinates and positive dimensions within 4096px".into()));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PictureFit { Contain, Cover, #[default] Stretch }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectorSettings {
    pub color: String,
    pub stroke_width: f64,
    pub arrow: bool,
    #[serde(default)] pub flip_v: bool,
    #[serde(default)] pub start: Option<Connection>,
    #[serde(default)] pub end: Option<Connection>,
    #[serde(default)] pub routing: Option<ConnectorRouting>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    ComposeSlide { slide_id: String, id: String, spec: crate::composition::CompositionSpec },
    AddElements { slide_id: String, elements: Vec<Element> },
    AddPart { slide_id: String, id: String, spec: crate::parts::PartSpec },
    UpdatePart { slide_id: String, id: String, spec: crate::parts::PartSpec },
    AddGraph { slide_id: String, id: String, spec: crate::graphs::GraphSpec, #[serde(default)] layout: Option<crate::parts::PartLayout> },
    UpdateGraph { slide_id: String, id: String, spec: crate::graphs::GraphSpec },
    SetFrame { slide_id: String, id: String, frame: Frame },
    SetTextStyle { slide_id: String, ids: Vec<String>, style: RunStyle },
    SetSurface { slide_id: String, ids: Vec<String>, surface: crate::proofing::SurfacePatch },
    SetEffects { slide_id: String, ids: Vec<String>, effects: crate::proofing::EffectsPatch },
    SetRichText { slide_id: String, id: String, paragraphs: Vec<RichParagraph> },
    SetTextPadding { slide_id: String, ids: Vec<String>, #[serde(deserialize_with = "Option::deserialize")] padding: Option<crate::model::TextPadding> },
    SetSlideBackground { slide_id: String, color: String },
    UpdateNotes { slide_id: String, notes: String },
    SetTableHeaders { slide_id: String, element_id: String, policy: crate::review::TableHeaders },
    SetAccessibility { slide_id: String, element_id: String, #[serde(deserialize_with = "Option::deserialize")] metadata: Option<crate::review::ElementAccessibility> },
    SetConnector { slide_id: String, id: String, connector: ConnectorSettings, #[serde(default)] frame: Option<Frame> },
    SetPictureCrop { slide_id: String, id: String, crop: Crop },
    SetHyperlink { slide_id: String, id: String, #[serde(deserialize_with = "Option::deserialize")] link: Option<String> },
    SetShapeAdjustment { slide_id: String, id: String, adjustment: crate::visual::ShapeAdjustment },
    AddPicture { slide_id: String, id: String, base64: String, mime_type: String, alt: String, #[serde(default)] frame: Option<Frame>, #[serde(default)] crop: Crop, #[serde(default)] fit: PictureFit },
    UpdateChart {
        slide_id: String,
        id: String,
        #[serde(default)] kind: Option<crate::model::ChartKind>,
        #[serde(default)] categories: Option<Vec<String>>,
        #[serde(default)] series: Option<Vec<crate::model::ChartSeries>>,
        #[serde(default)] options: Option<crate::model::ChartOptions>,
        #[serde(default)] replace_options: bool,
        #[serde(default)] frame: Option<Frame>,
    },
    RemoveElements { slide_id: String, ids: Vec<String> },
}

fn target<'a>(elements: &'a mut [Element], id: &str) -> Result<&'a mut Element> {
    for element in elements {
        let contains = element.bounds().0 == id || matches!(element, Element::Group { children, .. } if crate::model::element_list(children).iter().any(|child| child.bounds().0 == id));
        if !contains { continue; }
        if element.visual().is_some_and(|visual| visual.locked || visual.hidden) { return Err(Error::Unsupported("unlock and show the target and its parent groups before editing".into())); }
        if element.bounds().0 == id { return Ok(element); }
        if let Element::Group { children, .. } = element { return target(children, id); }
    }
    Err(Error::Invalid(format!("element not found: {id}")))
}

/// Gives an element another frame. `opened` tells that the deck shows a file as PowerPoint does: its shapes keep the insets of their texts.
fn frame(element: &mut Element, destination: &Frame, opened: bool) -> Result<()> {
    destination.validate(element)?;
    if element.visual().is_some_and(|visual| visual.locked || visual.hidden) { return Err(Error::Unsupported("unlock and show the target and its parent groups before editing".into())); }
    let (_, previous_x, previous_y, previous_width, previous_height) = element.bounds();
    if [previous_x, previous_y, previous_width, previous_height] == [destination.x, destination.y, destination.width, destination.height] { return Ok(()); }
    match element {
        Element::Text { format, .. } => format.inherit_layout = false,
        Element::Group { width, height, view_width, view_height, children, .. } if *width != destination.width || *height != destination.height => {
            let scale = (destination.width / *view_width, destination.height / *view_height);
            for child in children {
                let (_, x, y, width, height) = child.bounds();
                let [x, y, width, height] = if crate::native::lies_on_side(crate::model::turn(child), scale) { crate::model::placed(child, scale) }
                    else { [x * destination.width / *view_width, y * destination.height / *view_height, width * destination.width / *view_width, height * destination.height / *view_height] };
                frame(child, &Frame { x, y, width, height }, opened)?;
            }
            *view_width = destination.width; *view_height = destination.height;
        }
        Element::Table { format, .. } => format.follow_frame(destination.width, destination.height),
        _ => {}
    }
    let before = (opened && matches!(element, Element::Shape { .. })).then(|| element.clone());
    match element {
        Element::Text { x, y, width, height, .. } | Element::Rect { x, y, width, height, .. }
        | Element::Polygon { x, y, width, height, .. } | Element::Shape { x, y, width, height, .. }
        | Element::Table { x, y, width, height, .. } | Element::Chart { x, y, width, height, .. }
        | Element::Picture { x, y, width, height, .. } | Element::Connector { x, y, width, height, .. }
        | Element::Group { x, y, width, height, .. } => {
            *x = destination.x; *y = destination.y; *width = destination.width; *height = destination.height;
        }
    }
    if let Some(before) = &before { crate::selection::keep_insets(before, element); }
    Ok(())
}

fn position_picture(element: &mut Element, destination: Option<&Frame>, crop: &Crop, fit: PictureFit) -> Result<()> {
    crop.validate()?;
    let (_, x, y, width, height) = element.bounds();
    let mut destination = destination.cloned().unwrap_or(Frame { x, y, width, height });
    destination.validate(element)?;
    let visible_width = width * (1.0 - crop.left - crop.right);
    let visible_height = height * (1.0 - crop.top - crop.bottom);
    let mut fitted_crop = crop.clone();
    match fit {
        PictureFit::Stretch => {}
        PictureFit::Contain => {
            let scale = (destination.width / visible_width).min(destination.height / visible_height);
            let fitted_width = visible_width * scale;
            let fitted_height = visible_height * scale;
            destination.x += (destination.width - fitted_width) / 2.0;
            destination.y += (destination.height - fitted_height) / 2.0;
            destination.width = fitted_width;
            destination.height = fitted_height;
        }
        PictureFit::Cover => {
            let source_ratio = visible_width / visible_height;
            let frame_ratio = destination.width / destination.height;
            if source_ratio > frame_ratio {
                let inset = (1.0 - crop.left - crop.right) * (1.0 - frame_ratio / source_ratio) / 2.0;
                fitted_crop.left += inset; fitted_crop.right += inset;
            } else {
                let inset = (1.0 - crop.top - crop.bottom) * (1.0 - source_ratio / frame_ratio) / 2.0;
                fitted_crop.top += inset; fitted_crop.bottom += inset;
            }
        }
    }
    fitted_crop.validate()?;
    // A picture has no text.
    frame(element, &destination, false)?;
    if let Element::Picture { crop: current, .. } = element { *current = fitted_crop; }
    Ok(())
}

fn text_style(element: &mut Element, style: &RunStyle) -> Result<()> {
    style.validate()?;
    let (text, font_size, color, bold, format) = match element {
        Element::Text { text, font_size, color, bold, format, .. } | Element::Shape { text, font_size, color, bold, format, .. } => (text, font_size, color, bold, format),
        _ => return Err(Error::Unsupported("partial text style requires a text box or shape".into())),
    };
    if let Some(value) = style.font_size { *font_size = value; }
    if let Some(value) = &style.color { *color = value.clone(); }
    if let Some(value) = style.bold { *bold = value; }
    if let Some(value) = style.italic { format.italic = value; }
    if let Some(value) = style.underline { format.underline = value; }
    if let Some(value) = &style.font_family { format.font_family = Some(value.clone()); }
    if format.paragraphs.is_empty() && (style.baseline.is_some() || style.highlight.is_some() || style.language.is_some() || style.alternative_language.is_some()) {
        format.paragraphs = text.split('\n').map(|line| RichParagraph { runs: vec![RichRun { text: line.into(), style: style.clone(), field: None }], alignment: Some(format.alignment), bullet: Some(format.bullet), ..Default::default() }).collect();
    } else {
        for paragraph in &mut format.paragraphs { for run in &mut paragraph.runs { run.style.overlay(style); } }
    }
    format.inherit_layout = false;
    Ok(())
}

fn prune_elements(elements: &mut Vec<Element>, removed: &mut BTreeSet<String>) -> bool {
    let mut changed = false;
    elements.retain_mut(|element| {
        let drop = removed.contains(element.bounds().0)
            || matches!(element, Element::Connector { start, end, .. } if [start.as_ref(), end.as_ref()].into_iter().flatten().any(|c| removed.contains(&c.element_id)));
        if drop {
            for item in crate::model::element_list(std::slice::from_ref(element)) { changed |= removed.insert(item.bounds().0.to_owned()); }
            return false;
        }
        if let Element::Group { children, .. } = element { changed |= prune_elements(children, removed); }
        true
    });
    changed
}

fn merge_axis(current: &mut crate::model::chart_format::AxisOptions, patch: &crate::model::chart_format::AxisOptions) {
    if patch.min.is_some() { current.min = patch.min; }
    if patch.max.is_some() { current.max = patch.max; }
    if patch.major_unit.is_some() { current.major_unit = patch.major_unit; }
    if patch.minor_unit.is_some() { current.minor_unit = patch.minor_unit; }
    if patch.log_base.is_some() { current.log_base = patch.log_base; }
    if patch.reverse.told().is_some() { current.reverse = patch.reverse; }
    if patch.number_format.is_some() { current.number_format = patch.number_format.clone(); }
    if patch.label_position.is_some() { current.label_position = patch.label_position; }
}

/// What the slide of an operation offers its charts, for an operation that adds or changes one. The caption size of the deck is looked up only for a
/// chart that has no text size yet: to recognise the design takes longer than most edits.
fn chart_page(deck: &Deck, slide: &crate::model::Slide, operation: &Operation, caption: &mut crate::chart_style::Caption) -> Result<Option<crate::chart_style::Page>> {
    let open = |options: &crate::model::ChartOptions| options.style.as_ref().is_none_or(|style| style.text_size == 0.0);
    let charts = |elements: &[Element]| crate::model::element_list(elements).into_iter().filter_map(|element| if let Element::Chart { id, options, .. } = element { Some((id.clone(), open(options))) } else { None }).collect::<Vec<_>>();
    let open = match operation {
        Operation::AddElements { elements, .. } => { let charts = charts(elements); if charts.is_empty() { return Ok(None); } charts.iter().any(|(_, open)| *open) }
        // A chart without a look stays without one unless this call gives it one.
        Operation::UpdateChart { id, options, .. } => options.as_ref().is_some_and(|options| options.style.is_some() && open(options)) && charts(&slide.elements).contains(&(id.clone(), true)),
        _ => return Ok(None),
    };
    let page = crate::chart_style::Page::of(deck, slide);
    Ok(Some(if open { page.with(caption.of(deck)?) } else { page }))
}

fn hides_axis(options: &crate::model::ChartOptions) -> bool { options.primary_axis.label_position == Some(crate::model::chart_format::AxisLabelPosition::Hidden) }

/// The charts that these operations name, each with whether the operation hides its value axis.
fn named_charts(operations: &[Operation]) -> impl Iterator<Item = ((String, String), bool)> + '_ {
    operations.iter().flat_map(|operation| match operation {
        Operation::UpdateChart { slide_id, id, options, .. } => vec![((slide_id.clone(), id.clone()), options.as_ref().is_some_and(hides_axis))],
        Operation::AddElements { slide_id, elements } => crate::model::element_list(elements).into_iter().filter_map(|element| match element { Element::Chart { id, options, .. } => Some(((slide_id.clone(), id.clone()), hides_axis(options))), _ => None }).collect(),
        _ => Vec::new(),
    })
}

fn merge_chart_options(current: &mut crate::model::ChartOptions, patch: &crate::model::ChartOptions) {
    if patch.legend.is_some() { current.legend = patch.legend; }
    merge_axis(&mut current.primary_axis, &patch.primary_axis);
    merge_axis(&mut current.secondary_axis, &patch.secondary_axis);
    merge_axis(&mut current.category_axis, &patch.category_axis);
    if patch.data_labels.is_some() { current.data_labels = patch.data_labels.clone(); }
    if patch.waterfall_totals.is_some() { current.waterfall_totals = patch.waterfall_totals.clone(); }
    if patch.histogram.is_some() { current.histogram = patch.histogram.clone(); }
    if patch.box_whisker.is_some() { current.box_whisker = patch.box_whisker.clone(); }
    if patch.hierarchy.is_some() { current.hierarchy = patch.hierarchy.clone(); }
    if let Some(style) = &patch.style { crate::chart_style::merge(&mut current.style, style); }
}

fn slide_of(operation: &Operation) -> &String {
    match operation {
        Operation::ComposeSlide { slide_id, .. } | Operation::AddElements { slide_id, .. } | Operation::SetFrame { slide_id, .. } | Operation::SetTextStyle { slide_id, .. } | Operation::SetRichText { slide_id, .. } | Operation::SetTextPadding { slide_id, .. }
        | Operation::SetSurface { slide_id, .. } | Operation::SetEffects { slide_id, .. }
        | Operation::AddPart { slide_id, .. } | Operation::UpdatePart { slide_id, .. } | Operation::AddGraph { slide_id, .. } | Operation::UpdateGraph { slide_id, .. }
        | Operation::UpdateNotes { slide_id, .. } | Operation::SetTableHeaders { slide_id, .. } | Operation::SetAccessibility { slide_id, .. }
        | Operation::SetSlideBackground { slide_id, .. } | Operation::SetConnector { slide_id, .. } | Operation::SetPictureCrop { slide_id, .. }
        | Operation::SetHyperlink { slide_id, .. } | Operation::SetShapeAdjustment { slide_id, .. } | Operation::AddPicture { slide_id, .. }
        | Operation::UpdateChart { slide_id, .. } | Operation::RemoveElements { slide_id, .. } => slide_id,
    }
}

/// Keeps the texts and tables of a slide that an operation has composed, and the tables that one has given their look, as they are then. Operations that
/// follow in the same call may change what their lines and columns go by.
fn remember(made: &mut Vec<crate::model::Slide>, slide: &mut crate::model::Slide, operation: &Operation) {
    let new = |element: &Element| match operation {
        Operation::ComposeSlide { .. } => matches!(element, Element::Text { .. } | Element::Shape { .. } | Element::Table { .. }),
        Operation::AddElements { elements, .. } => matches!(element, Element::Table { id, .. } if elements.iter().any(|added| added.bounds().0 == id)),
        _ => false,
    };
    let sketch = crate::model::sketch(slide, new);
    let Some(known) = made.iter_mut().find(|known| known.id == sketch.id) else { made.push(sketch); return; };
    known.elements.retain(|element| !sketch.elements.iter().any(|new| new.bounds().0 == element.bounds().0));
    known.elements.extend(sketch.elements);
}

fn apply(
    deck: &mut Deck,
    parts: &mut Vec<crate::parts::state::PartInstance>,
    bindings: &mut Vec<crate::data_report::SourceBinding>,
    operation: &Operation,
    native_guard: &mut crate::parts::state::NativeRegenerationGuard<'_>,
    removals: &mut Vec<crate::document::RemovedElements>,
    dropped_review: &mut Vec<crate::document::DroppedReview>,
    part_warnings: &mut Vec<crate::export_static::RenderWarning>,
    caption: &mut crate::chart_style::Caption,
) -> Result<usize> {
    let slide_id = slide_of(operation);
    let index = deck.slides.iter().position(|slide| slide.id == *slide_id).ok_or_else(|| Error::Invalid(format!("slide not found: {slide_id}")))?;
    let page = chart_page(deck, &deck.slides[index], operation, caption)?;
    let tables = matches!(operation, Operation::AddElements { elements, .. } if crate::composition_table::plain(elements))
        .then(|| (crate::design::slide_theme(&deck.slides[index], deck.design.as_ref()).cloned().unwrap_or_default(), deck.height as f64 / 720.0));
    let canvas = crate::layout_patterns::Canvas { width: deck.width, height: deck.height };
    let slide = &mut deck.slides[index];
    let opened = native_guard.second_reading();
    match operation {
        Operation::ComposeSlide { id, spec, .. } => crate::composition::compose(deck, parts, slide_id, id, spec, native_guard)?,
        Operation::AddElements { elements, .. } => {
            if elements.is_empty() || elements.len() > 128 { return Err(Error::Limit("add_elements requires 1-128 roots".into())); }
            for element in crate::model::element_list(elements) {
                let Element::Chart { id, categories, series, options, .. } = element else { continue; };
                crate::model::chart_format::require_one_line(&format!("chart {id}"), crate::model::chart_format::labels(categories, series, options))?;
            }
            let mut added = elements.clone();
            if let Some(page) = &page { page.dress(&slide.elements, &mut added); }
            if let Some((theme, vertical)) = &tables { crate::composition_table::dress(&mut added, theme, *vertical); }
            slide.elements.extend(added);
        }
        Operation::AddPart { id, spec, .. } | Operation::UpdatePart { id, spec, .. } => {
            let update = matches!(operation, Operation::UpdatePart { .. });
            let placed = (!update).then(|| crate::canvas::placed(deck, slide_id, spec));
            let (d, w) = crate::parts::state::change_in_deck(deck, parts, slide_id, id, placed.as_ref().unwrap_or(spec), update, native_guard)?;
            dropped_review.extend(d); part_warnings.extend(w);
        }
        Operation::AddGraph { id, spec, layout, .. } => {
            let part = crate::parts::PartSpec { version: 1, preset: "diagram/custom".into(), title: spec.title.clone(), subtitle: spec.subtitle.clone(), data: crate::parts::PartData::Diagram { graph: spec.clone() }, layout: layout.clone().or_else(|| crate::canvas::place_of_part(deck, slide_id)) };
            let (d, w) = crate::parts::state::change_in_deck(deck, parts, slide_id, id, &part, false, native_guard)?;
            dropped_review.extend(d); part_warnings.extend(w);
        }
        Operation::UpdateGraph { id, spec, .. } => {
            let layout = parts.iter().find(|part| part.slide_id == *slide_id && part.element_id == *id && part.spec.preset == "diagram/custom")
                .ok_or_else(|| Error::Invalid("managed graph metadata not found".into()))?.spec.layout.clone();
            let part = crate::parts::PartSpec { version: 1, preset: "diagram/custom".into(), title: spec.title.clone(), subtitle: spec.subtitle.clone(), data: crate::parts::PartData::Diagram { graph: spec.clone() }, layout };
            let (d, w) = crate::parts::state::change_in_deck(deck, parts, slide_id, id, &part, true, native_guard)?;
            dropped_review.extend(d); part_warnings.extend(w);
        }
        Operation::SetFrame { id, frame: destination, .. } => frame(target(&mut slide.elements, id)?, destination, opened)?,
        Operation::SetTextStyle { ids, style, .. } => {
            if ids.is_empty() || ids.len() > 128 || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() { return Err(Error::Limit("set_text_style requires 1-128 distinct IDs".into())); }
            if *style == RunStyle::default() { return Err(Error::Invalid("set_text_style requires at least one supplied property".into())); }
            for id in ids { text_style(target(&mut slide.elements, id)?, style)?; }
        }
        Operation::SetSurface { ids, surface, .. } => {
            if ids.is_empty() || ids.len() > 128 || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() { return Err(Error::Limit("set_surface requires 1-128 distinct IDs".into())); }
            for id in ids { surface.apply(target(&mut slide.elements, id)?)?; }
        }
        Operation::SetEffects { ids, effects, .. } => {
            if ids.is_empty() || ids.len() > 128 || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() { return Err(Error::Limit("set_effects requires 1-128 distinct IDs".into())); }
            for id in ids { effects.apply(target(&mut slide.elements, id)?)?; }
        }
        Operation::SetRichText { id, paragraphs, .. } => {
            let element = target(&mut slide.elements, id)?;
            *element = crate::rich_text::replace_paragraphs(element.clone(), paragraphs.clone())?;
        }
        Operation::SetTextPadding { ids, padding, .. } => {
            if ids.is_empty() || ids.len() > 128 || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() { return Err(Error::Limit("set_text_padding requires 1-128 distinct IDs".into())); }
            for id in ids {
                let element = target(&mut slide.elements, id)?;
                let (_, _, _, width, height) = element.bounds();
                if let Some(padding) = padding { padding.validate(width, height)?; }
                match element {
                    Element::Text { format, .. } | Element::Shape { format, .. } => {
                        if format.padding != *padding { format.padding = padding.clone(); format.inherit_layout = false; }
                    }
                    _ => return Err(Error::Unsupported("set_text_padding requires text or shape".into())),
                }
            }
        }
        Operation::SetSlideBackground { color, .. } => {
            crate::model::valid_color(color)?;
            slide.background = color.clone(); slide.inherit_background = false;
        }
        Operation::UpdateNotes { notes, .. } => {
            crate::model::valid_text(notes, 8000)?;
            slide.notes = notes.clone();
        }
        Operation::SetTableHeaders { element_id, policy, .. } => crate::review::set_table_headers_on_slide(slide, element_id, *policy)?,
        Operation::SetAccessibility { element_id, metadata, .. } => crate::review::set_client_accessibility_on_slide(slide, element_id, metadata.clone())?,
        Operation::SetConnector { id, connector, frame: destination, .. } => {
            let element = target(&mut slide.elements, id)?;
            let Element::Connector { color, stroke_width, arrow, flip_v, start, end, routing, .. } = element else { return Err(Error::Unsupported("set_connector requires a connector".into())); };
            *color = connector.color.clone(); *stroke_width = connector.stroke_width; *arrow = connector.arrow; *flip_v = connector.flip_v;
            *start = connector.start.clone(); *end = connector.end.clone(); *routing = connector.routing.clone();
            if let Some(destination) = destination { frame(element, destination, opened)?; }
        }
        Operation::SetPictureCrop { id, crop, .. } => {
            let Element::Picture { crop: current, .. } = target(&mut slide.elements, id)? else { return Err(Error::Unsupported("set_picture_crop requires a picture".into())); };
            *current = crop.clone();
        }
        Operation::SetHyperlink { id, link, .. } => {
            if let Some(link) = link { crate::model::validate_hyperlink(link)?; }
            match target(&mut slide.elements, id)? {
                Element::Text { format, .. } | Element::Shape { format, .. } => {
                    if format.hyperlink != *link { format.hyperlink = link.clone(); format.inherit_layout = false; }
                }
                _ => return Err(Error::Unsupported("set_hyperlink requires a text box or shape".into())),
            }
        }
        Operation::SetShapeAdjustment { id, adjustment, .. } => {
            let element = target(&mut slide.elements, id)?;
            if !matches!(element, Element::Shape { .. }) { return Err(Error::Unsupported("set_shape_adjustment requires a shape".into())); }
            let before = opened.then(|| element.clone());
            let visual = element.visual_mut().ok_or_else(|| Error::Unsupported("shape visual properties".into()))?.get_or_insert_with(Default::default);
            match visual.adjustments.iter_mut().find(|entry| entry.name == adjustment.name) {
                Some(entry) => entry.value = adjustment.value,
                None => visual.adjustments.push(adjustment.clone()),
            }
            if let Some(before) = &before { crate::selection::keep_insets(before, element); }
        }
        Operation::AddPicture { id, base64, mime_type, alt, frame: destination, crop, fit, .. } => {
            let mut element = crate::media::create_picture(id, base64.clone(), mime_type, alt)?;
            if destination.is_none() { crate::canvas::place_picture(&mut element, Some(canvas))?; }
            position_picture(&mut element, destination.as_ref(), crop, *fit)?;
            slide.elements.push(element);
        }
        Operation::UpdateChart { id, kind, categories, series, options, replace_options, frame: destination, .. } => {
            if kind.is_none() && categories.is_none() && series.is_none() && options.is_none() && !*replace_options && destination.is_none() {
                return Err(Error::Invalid("update_chart requires at least one of kind, categories, series, options, replace_options or frame".into()));
            }
            for part in parts.iter().filter(|part| part.slide_id == *slide_id) {
                let owns = part.element_id == *id || slide.elements.iter().find(|el| el.bounds().0 == part.element_id)
                    .is_some_and(|root| crate::model::element_list(std::slice::from_ref(root)).iter().any(|c| c.bounds().0 == id));
                if owns {
                    let (label, tool) = if part.spec.preset == "diagram/custom" { ("graph", "update_graph") } else { ("part", "update_part") };
                    return Err(Error::Invalid(format!("element {id} belongs to managed {label} {}; use {tool}", part.element_id)));
                }
            }
            native_guard.check(slide, id)?;
            let ground = page.as_ref().map(|page| page.ground(&slide.elements, id).to_owned());
            // target() enforces visual.locked || visual.hidden on the chart and all ancestor groups.
            let element = target(&mut slide.elements, id)?;
            let (.., width, height) = element.bounds();
            match element {
                Element::Chart { kind: current_kind, categories: current_categories, series: current_series, options: current_options, .. } => {
                    // An opened chart may have a line break in a label: the request may leave that one as it is.
                    let before: BTreeSet<String> = crate::model::chart_format::labels(current_categories, current_series, current_options).into_iter().map(|(_, label)| label.to_owned()).collect();
                    let colors: Vec<_> = current_series.iter().map(|entry| entry.color.clone()).collect();
                    let chosen = crate::chart_style::Chosen::of(*current_kind, current_categories, current_series, current_options, [width, height]);
                    // Other data are judged by the frame that the same call gives.
                    let room = destination.as_ref().filter(|_| kind.is_some() || categories.is_some() || series.is_some()).map_or([width, height], |frame| [frame.width, frame.height]);
                    let mut left_out = Vec::new();
                    if let Some(next_kind) = kind.filter(|next| *next != *current_kind) {
                        // Before the series and options of this call come: a setting among those that the new kind cannot have is refused below.
                        let former = crate::chart_kind::Former::of(*current_kind, current_categories, current_series, current_options);
                        former.turn(next_kind, current_series, current_options);
                        left_out = former.left_out(current_series, current_options)?;
                        // Nobody misses what the same call gives anew. The look stays when the options are replaced, unless the call brings its own.
                        let given = |name: &str| if name.starts_with("series[") { series.is_some() }
                            else if *replace_options { !name.starts_with("style.") || options.as_ref().is_some_and(|options| options.style.is_some()) }
                            else { options.as_ref().is_some_and(|options| crate::chart_kind::gives(options, name)) };
                        left_out.retain(|name| !given(name));
                        *current_kind = next_kind;
                    }
                    if let Some(next_categories) = categories { *current_categories = next_categories.clone(); }
                    if let Some(next_series) = series { *current_series = next_series.clone(); }
                    // A highlight that the chart can no longer have goes, so that a call which does not mention it never fails because of it.
                    let lost = current_options.style.as_mut().and_then(|style| crate::chart_style::fit(*current_kind, current_categories.len(), current_series.len(), style));
                    let look = current_options.style.clone();
                    // What the look chose by itself follows the new kind and data first, so that the options of this call come over it.
                    crate::chart_style::follow(&chosen, *current_kind, current_categories, current_series, current_options, room);
                    if *replace_options {
                        *current_options = options.clone().unwrap_or_default();
                        if look.is_some() { crate::chart_style::from_the_top(*current_kind, current_options); }
                        // The look stays unless the call brings its own; its size and text color stay in any case.
                        if let Some(look) = look {
                            let style = current_options.style.get_or_insert_with(|| look.clone());
                            if style.text_size == 0.0 { style.text_size = look.text_size; }
                            if style.text_color.is_none() { style.text_color = look.text_color; }
                        }
                    }
                    else if let Some(next_options) = options { merge_chart_options(current_options, next_options); }
                    if !options.as_ref().is_some_and(hides_axis) { crate::chart_style::reveal(&chosen, current_options); }
                    if let Some((page, ground)) = page.as_ref().zip(ground.as_deref()) { crate::chart_style::refresh(*current_kind, current_categories, &colors, current_series, current_options, [width, height], &page.setting(ground)); }
                    crate::model::chart_format::validate(*current_kind, current_categories, current_series, current_options)?;
                    crate::model::chart_format::require_one_line(&format!("chart {id}"), crate::model::chart_format::labels(current_categories, current_series, current_options).into_iter().filter(|(_, label)| !before.contains(*label)))?;
                    // Who gives another highlight, or another style in place of the old one, knows that the old one is gone.
                    let told = options.as_ref().and_then(|options| options.style.as_ref()).is_some_and(|style| *replace_options || style.highlight.is_some());
                    let notice = |code: &str, message: String| crate::export_static::RenderWarning { code: code.into(), page_index: index, element_id: id.clone(), element_ids: Vec::new(), scope: Some("slide".into()), message };
                    if let Some(message) = lost.filter(|_| !told) { part_warnings.push(notice("CHART_HIGHLIGHT_DROPPED", message)); }
                    if !left_out.is_empty() {
                        let kind = serde_json::to_value(*current_kind)?;
                        part_warnings.push(notice("CHART_SETTINGS_LEFT_OUT", format!("The chart has the kind {} now. These settings of its former kind do not hold there and are left out: {}", kind.as_str().unwrap_or_default(), left_out.join(", "))));
                    }
                }
                _ => return Err(Error::Unsupported("update_chart requires a chart element".into())),
            }
            if kind.is_some() || categories.is_some() || series.is_some() || options.is_some() || *replace_options {
                for binding in bindings.iter_mut().filter(|b| b.slide_id == *slide_id && b.element_id == *id) { binding.stale = true; }
            }
            if let Some(destination) = destination { frame(element, destination, opened)?; }
        }
        Operation::RemoveElements { ids, .. } => {
            if ids.is_empty() || ids.len() > 128 || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
                return Err(Error::Limit("remove_elements requires 1-128 distinct IDs".into()));
            }
            let explicit_roots: BTreeSet<String> = ids.iter().cloned().collect();
            let mut removed = BTreeSet::new();
            for id in ids {
                if !slide.elements.iter().any(|element| element.bounds().0 == id) {
                    if crate::model::element_list(&slide.elements).iter().any(|element| element.bounds().0 == id) {
                        return Err(Error::Invalid(format!("element {id} is inside a group or managed part; remove the top-level element or use update_part/update_graph")));
                    }
                    return Err(Error::Invalid(format!("element not found: {id}")));
                }
                removed.insert(id.clone());
            }
            let mut candidate = slide.elements.clone();
            while prune_elements(&mut candidate, &mut removed) {}
            for root in &slide.elements {
                let root_id = root.bounds().0;
                let subtree = crate::model::element_list(std::slice::from_ref(root));
                if !subtree.iter().any(|el| removed.contains(el.bounds().0)) { continue; }
                native_guard.check(slide, root_id)?;
                if !explicit_roots.contains(root_id) && parts.iter().any(|part| part.slide_id == *slide_id && part.element_id == root_id) {
                    return Err(Error::Conflict(format!("removing target would detach a connector inside managed part {root_id}; update or remove the managed part explicitly")));
                }
                if subtree.iter().any(|el| el.visual().is_some_and(|visual| visual.locked || visual.hidden)) {
                    return Err(Error::Unsupported("unlock and show the target and its parent groups before editing".into()));
                }
            }
            // Connectors attached to a removed element, and the children of a removed group, go with it; report them so that the caller sees the full extent.
            let cascaded = crate::model::element_list(&slide.elements).into_iter().map(|element| element.bounds().0)
                .filter(|id| removed.contains(*id) && !explicit_roots.contains(*id)).map(str::to_owned).collect();
            removals.push(crate::document::RemovedElements { slide_id: slide_id.clone(), requested: ids.clone(), cascaded });
            slide.elements = candidate;
            // The slides of an opened presentation are further checked by native_save::patch_elements
            // during document::transact for retained XML spid/timing/animation and stCxn/endCxn references;
            // references::refresh also rejects removal of owned citation elements.
            parts.retain(|part| part.slide_id != *slide_id || !removed.contains(&part.element_id));
            bindings.retain(|binding| binding.slide_id != *slide_id || !removed.contains(&binding.element_id));
            if let Some(review) = &mut slide.review {
                review.table_headers.retain(|key, _| !removed.contains(key));
                review.accessibility.retain(|key, _| !removed.contains(key));
                review.reading_order.retain(|key| !removed.contains(key));
                if *review == crate::review::SlideReview::default() { slide.review = None; }
            }
        }
    }
    Ok(index)
}

fn admit(document: &Document, expected_revision: u64, expected_hash: &str, operations: &[Operation]) -> Result<()> {
    if operations.is_empty() || operations.len() > 128 { return Err(Error::Limit("apply_operations requires 1-128 operations".into())); }
    if document.revision != expected_revision || document.hash != expected_hash { return Err(Error::Conflict("stale document revision or content hash".into())); }
    Ok(())
}

pub fn apply_operations(document: &Document, expected_revision: u64, expected_hash: &str, operations: &[Operation]) -> Result<TransactionResult> {
    // A stale or empty request is refused before the document is read in full.
    admit(document, expected_revision, expected_hash, operations)?;
    apply_operations_verified(document::verify(document)?, expected_revision, expected_hash, operations)
}

/// `apply_operations` for a caller that has verified the document itself.
pub(crate) fn apply_operations_verified(verified: document::Verified<'_>, expected_revision: u64, expected_hash: &str, operations: &[Operation]) -> Result<TransactionResult> {
    let _phase = crate::timing::span(crate::timing::Phase::Edit);
    let document = verified.document();
    admit(document, expected_revision, expected_hash, operations)?;
    let mut deck = document.deck.clone();
    let mut parts = document.parts.clone();
    let mut bindings = document.bindings.clone();
    let mut native_guard = crate::parts::state::NativeRegenerationGuard::new(document);
    let mut metadata_changed = operations.iter().any(|operation| matches!(operation, Operation::ComposeSlide { .. } | Operation::AddPart { .. } | Operation::UpdatePart { .. } | Operation::AddGraph { .. } | Operation::UpdateGraph { .. }));
    let mut changed = BTreeSet::new();
    let mut made = Vec::new();
    let mut removals = Vec::new();
    let mut dropped_review = Vec::new();
    let mut part_warnings = Vec::new();
    let mut caption = crate::chart_style::Caption::default();
    let _asked = crate::chart_style::Asked::note(named_charts(operations));
    for (index, operation) in operations.iter().enumerate() {
        if matches!(operation, Operation::ComposeSlide { .. }) && document.origin.is_some() {
            return Err(Error::Unsupported("compose_slide requires a new empty slide in a generated document; use explicit edits for imported presentations".into()));
        }
        let context = match operation {
            Operation::SetRichText { slide_id, id, .. } => format!("operation {}, slide_id {slide_id}, element {id}", index + 1),
            _ => format!("operation {}", index + 1),
        };
        if let Operation::SetRichText { slide_id, id, paragraphs } = operation {
            if let Some(slide) = deck.slides.iter().find(|slide| slide.id == *slide_id) {
                let unchanged = slide.elements.iter().find(|element| element.bounds().0 == id).is_some_and(|element| {
                    matches!(element, Element::Text { text, format, .. } | Element::Shape { text, format, .. } if format.paragraphs == *paragraphs && *text == crate::rich_text::plain_text(paragraphs))
                });
                if !unchanged { native_guard.check_rich_text(slide.native_source_id.as_deref().unwrap_or(slide_id), id).map_err(|error| Error::Invalid(format!("{context}: {error}")))?; }
            }
        }
        let page = apply(&mut deck, &mut parts, &mut bindings, operation, &mut native_guard, &mut removals, &mut dropped_review, &mut part_warnings, &mut caption).map_err(|error| Error::Invalid(format!("{context}: {error}")))?;
        changed.insert(page);
        if matches!(operation, Operation::ComposeSlide { .. } | Operation::AddElements { .. }) && operations[index + 1..].iter().any(|later| slide_of(later) == slide_of(operation)) { remember(&mut made, &mut deck.slides[page], operation); }
        crate::preflight::check_deck(&deck, document.capacity_profile, document.origin.is_some())?;
    }
    if !made.is_empty() {
        // They follow the later operations as they would in a call of its own.
        crate::model::measurable(&deck)?;
        let made = crate::model::sketched(&deck, made);
        crate::composition_stage::follow_size(&made, &mut deck);
        crate::line_ends::follow(&made, &mut deck)?;
        crate::composition_table::follow(&made, &mut deck);
    }
    if crate::canonical::bytes(&parts)? != crate::canonical::bytes(&document.parts)? { metadata_changed = true; }
    let bindings_changed = crate::canonical::bytes(&bindings)? != crate::canonical::bytes(&document.bindings)?;
    let page_indices: Vec<_> = changed.iter().copied().collect();
    let mut patches: Vec<_> = if metadata_changed && changed.len() == 128 {
        vec![json!({"op":"replace","path":"/deck/slides","value":deck.slides})]
    } else { changed.into_iter().map(|index| json!({"op":"replace","path":format!("/deck/slides/{index}"),"value":deck.slides[index]})).collect() };
    if metadata_changed { patches.push(json!({"op":"add","path":"/parts","value":parts})); }
    if bindings_changed { patches.push(json!({"op":"add","path":"/bindings","value":bindings})); }
    let mut result = document::transact_verified(verified, Transaction { expected_revision, expected_hash: expected_hash.into(), operations: serde_json::from_value(json!(patches))? })?;
    result.removed = removals;
    result.dropped_review = dropped_review;
    result.render_warnings = crate::render::validated_authoring_effect_warnings(&result.document.deck, &page_indices)?;
    result.render_warnings.extend(part_warnings);
    let mut targets: BTreeSet<_> = operations.iter().filter_map(|operation| match operation {
        Operation::AddGraph { slide_id, id, .. } | Operation::UpdateGraph { slide_id, id, .. } => Some((slide_id.clone(), id.clone())),
        Operation::AddPart { slide_id, id, spec } | Operation::UpdatePart { slide_id, id, spec } if matches!(spec.data, crate::parts::PartData::Diagram { .. }) => Some((slide_id.clone(), id.clone())),
        _ => None,
    }).collect();
    for operation in operations {
        if let Operation::ComposeSlide { slide_id, id, spec } = operation {
            for element_id in spec.diagram_ids(id) { targets.insert((slide_id.clone(), element_id)); }
        }
    }
    targets.retain(|(slide_id, element_id)| result.document.deck.slides.iter().any(|slide| slide.id == *slide_id && crate::model::element_list(&slide.elements).iter().any(|element| element.bounds().0 == element_id)));
    Ok(crate::graphs::annotate_transaction(result, &targets))
}