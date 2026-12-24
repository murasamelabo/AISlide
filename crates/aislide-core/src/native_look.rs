//! Writes an edited fill, line or effect into the XML that it was read from, for a shape that may take a part of its look from the theme
//! (`shape_style`).
//!
//! A fill is one thing: an edit of its color or its gradient replaces it, whatever the file has there. A line is several: its color, its
//! width, its dashes and its heads are written where the edit changed them, and the rest stays as the shape or its style states it. Each
//! effect is replaced on its own. What a shape states comes before its style, so `p:style` stays as it is. An edit that would have to write
//! out what the reader only approximated is refused, such as the opacity of a pattern.

use crate::{model::Element, native::{A, P, child}, native_save::fragment, native_text::{Changes, Edits, rebuilt}, shape_style::{Look, Stroke}, visual::{ORDER, VisualStyle, replace}, Error, Result};
use roxmltree::Node;

const FILLS: &[&str] = &["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
const LINE: &[&str] = &["noFill", "solidFill", "gradFill", "pattFill", "prstDash", "custDash", "round", "bevel", "miter", "headEnd", "tailEnd", "extLst"];
const EFFECTS: &[&str] = &["blur", "fillOverlay", "glow", "innerShdw", "outerShdw", "prstShdw", "reflection", "softEdge"];
const OPACITY: &[&str] = &["alpha", "alphaMod", "alphaOff"];

/// The first child of `parent` with one of these names as AISlide writes it.
fn piece(generated: &str, parent: Node<'_, '_>, names: &[&str]) -> Option<String> {
    parent.children().find(|node| node.tag_name().namespace() == Some(A) && names.contains(&node.tag_name().name())).map(|node| fragment(generated, node))
}

fn element<'a, 'input>(parent: Node<'a, 'input>) -> Option<Node<'a, 'input>> { parent.children().find(|node| node.is_element()) }

fn fill(element: &Element) -> Option<&String> { match element { Element::Rect { fill, .. } | Element::Polygon { fill, .. } | Element::Shape { fill, .. } => Some(fill), _ => None } }

/// The line of an element. The model has a shape without a line as one without a width.
fn stroke(element: &Element) -> Option<Stroke> {
    Some(match element {
        Element::Shape { stroke, stroke_width, .. } | Element::Polygon { stroke, stroke_width, .. } => Stroke { color: Some(stroke.clone()).filter(|_| *stroke_width > 0.0), width: *stroke_width, ..Default::default() },
        Element::Connector { color, stroke_width, arrow, routing, .. } => Stroke { color: Some(color.clone()), width: *stroke_width, dashed: routing.as_ref().is_some_and(|route| route.dashed), start: routing.as_ref().is_some_and(|route| route.start_arrow), end: *arrow },
        _ => return None,
    })
}

/// Whether two connectors run along the same path. One without a route goes from corner to corner.
pub(crate) fn same_path(old: &Element, new: &Element) -> bool {
    let route = |element: &Element| match element {
        Element::Connector { routing: Some(route), .. } => (route.points.clone(), route.custom),
        Element::Connector { flip_v, .. } => (if *flip_v { vec![[0.0, 1.0], [1.0, 0.0]] } else { vec![[0.0, 0.0], [1.0, 1.0]] }, false),
        _ => Default::default(),
    };
    route(old) == route(new)
}

/// Writes what changed between the looks of `old` and `new`. `look` is that of `node` in the file, `properties` its `p:spPr` or `p:grpSpPr`, and
/// `next` the same of `new` as AISlide writes it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn patch(xml: &str, node: Node<'_, '_>, properties: Node<'_, '_>, generated: &str, next: Node<'_, '_>, old: &Element, new: &Element, look: &Look, edits: &mut Edits) -> Result<()> {
    let default = VisualStyle::default();
    let (before, after) = (old.visual().unwrap_or(&default), new.visual().unwrap_or(&default));
    if fill(new).is_some() {
        let none = |element: &Element| fill(element).is_some_and(|fill| fill == "none");
        // The outline of an open freeform depends on its fill (`vector::close`).
        let open = child(properties, A, "custGeom").is_some_and(crate::vector::is_open) || child(properties, A, "prstGeom").is_some_and(crate::preset_path::is_open);
        if none(old) != none(new) && open { return Err(Error::Unsupported("the outline of this freeform is open, so its fill can be changed but neither added nor removed; the shape is preserved".into())); }
        if fill(old) != fill(new) || before.gradient != after.gradient { replace(xml, properties, FILLS, &piece(generated, next, FILLS).ok_or_else(|| Error::Invalid("generated fill missing".into()))?, ORDER, edits)?; }
        else if before.opacity != after.opacity { opacity(xml, node, properties, generated, next, look, after.opacity, edits)?; }
    }
    if let (Some(was), Some(want)) = (stroke(old), stroke(new)) { if was != want { line(xml, properties, generated, next, look, &was, &want, edits)?; } }
    if (&before.shadow, &before.glow, before.soft_edge, &before.reflection) != (&after.shadow, &after.glow, after.soft_edge, &after.reflection) {
        if look.boxed { return Err(Error::Unsupported("the fill or the line of this text is not drawn here, and its effects belong to them; they are preserved".into())); }
        effects(xml, properties, generated, next, look, before, after, edits)?;
    }
    Ok(())
}

/// Writes the opacity of a fill whose color stays. The color goes on naming the theme color that it is made from.
#[allow(clippy::too_many_arguments)]
fn opacity(xml: &str, node: Node<'_, '_>, properties: Node<'_, '_>, generated: &str, next: Node<'_, '_>, look: &Look, value: Option<f64>, edits: &mut Edits) -> Result<()> {
    let colored = |color: Node<'_, '_>| rebuilt(xml, color, color.tag_name().name(), OPACITY, Changes { children: vec![(OPACITY, value.map(|value| format!("<a:alpha xmlns:a=\"{A}\" val=\"{}\"/>", (value * 100_000.0).round())))], ..Default::default() });
    let stated = properties.children().any(|node| node.tag_name().namespace() == Some(A) && FILLS.contains(&node.tag_name().name()));
    let referenced = || child(node, P, "style").and_then(|style| child(style, A, "fillRef")).filter(|_| !stated && look.referenced).and_then(element);
    if let Some(color) = child(properties, A, "solidFill").and_then(element) { edits.push((color.range(), colored(color)?)); return Ok(()); }
    if let Some(color) = referenced() { return replace(xml, properties, FILLS, &format!("<a:solidFill xmlns:a=\"{A}\">{}</a:solidFill>", colored(color)?), ORDER, edits); }
    if !look.surface.exact { return Err(Error::Unsupported("the fill of this shape is drawn only nearly, so its opacity cannot be written; the fill is preserved, and a new color or gradient replaces it".into())); }
    replace(xml, properties, FILLS, &piece(generated, next, FILLS).ok_or_else(|| Error::Invalid("generated fill missing".into()))?, ORDER, edits)
}

#[allow(clippy::too_many_arguments)]
fn line(xml: &str, properties: Node<'_, '_>, generated: &str, next: Node<'_, '_>, look: &Look, was: &Stroke, want: &Stroke, edits: &mut Edits) -> Result<()> {
    let next = child(next, A, "ln").ok_or_else(|| Error::Invalid("generated line missing".into()))?;
    // A line that the file does not show has to state everything that shows it.
    let hidden = look.stroke.color.is_none();
    let mut changes = Changes::default();
    if want.color.is_none() { changes.children.push((FILLS, Some(format!("<a:noFill xmlns:a=\"{A}\"/>")))); }
    else {
        if hidden || was.color != want.color { changes.children.push((FILLS, Some(piece(generated, next, FILLS).ok_or_else(|| Error::Invalid("generated line color missing".into()))?))); }
        if hidden || was.width != want.width { changes.attributes.push(("w", next.attribute("w").map(str::to_owned))); }
        if was.dashed != want.dashed { changes.children.push((&["prstDash", "custDash"], Some(format!("<a:prstDash xmlns:a=\"{A}\" val=\"{}\"/>", if want.dashed { "dash" } else { "solid" })))); }
        for (names, was, want) in [(&["headEnd"][..], was.start, want.start), (&["tailEnd"][..], was.end, want.end)] {
            if was != want { changes.children.push((names, Some(format!("<a:{} xmlns:a=\"{A}\" type=\"{}\"/>", names[0], if want { "triangle" } else { "none" })))); }
        }
    }
    match child(properties, A, "ln") {
        Some(line) => { edits.push((line.range(), rebuilt(xml, line, "ln", LINE, changes)?)); Ok(()) }
        None => replace(xml, properties, &["ln"], &crate::native_text::composed("ln", LINE, changes)?, ORDER, edits),
    }
}

#[allow(clippy::too_many_arguments)]
fn effects(xml: &str, properties: Node<'_, '_>, generated: &str, next: Node<'_, '_>, look: &Look, before: &VisualStyle, after: &VisualStyle, edits: &mut Edits) -> Result<()> {
    let next = child(next, A, "effectLst");
    if let Some(list) = child(properties, A, "effectLst") {
        let mut changes = Changes::default();
        for (names, changed) in [(&["glow"][..], before.glow != after.glow), (&["outerShdw"][..], before.shadow != after.shadow), (&["reflection"][..], before.reflection != after.reflection), (&["softEdge"][..], before.soft_edge != after.soft_edge)] {
            if changed { changes.children.push((names, next.and_then(|next| piece(generated, next, names)))); }
        }
        edits.push((list.range(), rebuilt(xml, list, "effectLst", EFFECTS, changes)?));
        return Ok(());
    }
    // An empty list says that the shape has none of the effects of its style.
    let none = after.shadow.is_none() && after.glow.is_none() && after.soft_edge.is_none() && after.reflection.is_none();
    if !none && !look.exact_effects {
        let shown = before.shadow.is_some() || before.glow.is_some() || before.soft_edge.is_some() || before.reflection.is_some();
        return Err(Error::Unsupported(format!("the effects of this shape are drawn only nearly, so another one cannot be added; they are preserved{}", if shown { ", and can be removed as a whole" } else { ". Change them in PowerPoint" })));
    }
    let list = next.map(|next| fragment(generated, next)).unwrap_or_else(|| format!("<a:effectLst xmlns:a=\"{A}\"/>"));
    replace(xml, properties, &["effectLst", "effectDag"], &list, ORDER, edits)
}
