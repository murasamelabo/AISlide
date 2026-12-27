//! The look that a shape, a picture or a background of an opened presentation takes from its theme (issues 171 and 172).
//!
//! A shape states its fill, its line and its effects itself (`p:spPr`), or names entries of the style matrix of the theme (`p:style` and
//! `a:fmtScheme`), with the color that stands for `phClr` in them. A line may state its width and leave its color to the style, or the
//! other way round. What neither states is not drawn (ECMA-376 part 1, 20.1.4.1 and 20.1.4.2). A background does the same with `p:bgPr`
//! and `p:bgRef`.
//!
//! The model has one plain color or one gradient for a fill, one plain color and a width for a line, and four effects. Anything else is drawn
//! with the nearest of these and named in a warning (`Loss`), and the writer keeps what is only near (`Surface::exact`).

use crate::{native::{A, P, child}, native_color::{Color, Paint, Palette}, package::Package, visual::{Glow, Gradient, GradientStop, Reflection, Shadow}};
use roxmltree::Node;
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, BTreeSet}, rc::Rc};

/// What a file states about shapes and backgrounds and the model does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Loss { Pattern, PictureFill, Gradient, LineColor, LineWidth, LineTransparency, Compound, Dash, Arrowhead, Effects, ThreeD, PictureBorder, Recolor, Placeholder, Outline, Warp, Color, BackgroundGradient, BackgroundPicture, BackgroundPattern, BackgroundTransparency, BackgroundColor }

impl Loss {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Pattern => "pattern fills", Self::PictureFill => "picture fills", Self::Gradient => "gradients with a path or many colors", Self::LineColor => "gradient lines", Self::LineWidth => "line widths",
            Self::LineTransparency => "transparent lines", Self::Compound => "compound lines", Self::Dash => "dash styles", Self::Arrowhead => "arrowheads", Self::Effects => "effects", Self::ThreeD => "3-D formats",
            Self::PictureBorder => "borders and fills of pictures", Self::Recolor => "recolored pictures", Self::Placeholder => "fills and lines of placeholders", Self::Outline => "shape geometries", Self::Warp => "text warps", Self::Color => "changed and system colors",
            Self::BackgroundGradient => "gradients", Self::BackgroundPicture => "pictures", Self::BackgroundPattern => "patterns", Self::BackgroundTransparency => "transparent colors",
            Self::BackgroundColor => "changed and system colors",
        }
    }

}

/// The EMU of a pixel.
const PIXEL: f64 = 9525.0;
/// The widest line of the model in pixels.
const WIDEST: f64 = 20.0;
/// A quarter of a point, in which Apache POI draws a line without a width (`DrawShape`). LibreOffice writes many of these.
const HAIRLINE: f64 = 3_175.0;

fn element<'a, 'input>(parent: Node<'a, 'input>, names: &[&str]) -> Option<Node<'a, 'input>> { parent.children().find(|node| node.is_element() && node.tag_name().namespace() == Some(A) && names.contains(&node.tag_name().name())) }
fn number(node: Node<'_, '_>, name: &str) -> Option<f64> { node.attribute(name)?.trim().parse::<f64>().ok().filter(|value| value.is_finite()) }
fn share(node: Node<'_, '_>, name: &str, default: f64) -> f64 {
    if node.attribute(name).is_some_and(|value| value.trim().ends_with('%')) { crate::reading::touch(); }
    crate::text_styles::percentage(node, name).map_or(default, |value| value as f64 / 100_000.0)
}
/// An angle in degrees below 360, as the model has it.
fn degrees(node: Node<'_, '_>, name: &str) -> f64 {
    let angle = number(node, name).unwrap_or(0.0);
    if !(0.0..21_600_000.0).contains(&angle) { crate::reading::touch(); }
    Some((angle / 60_000.0).rem_euclid(360.0)).filter(|angle| (angle * 60_000.0).round() < 21_600_000.0).unwrap_or(0.0)
}

#[derive(Clone, Debug)]
enum Geometry { Linear(f64), Round([f64; 2]), Other }

/// A gradient. `whole` tells that the color of every stop could be read.
#[derive(Clone, Debug)]
struct Blend { stops: Vec<(f64, Color)>, geometry: Geometry, whole: bool }

impl Blend {
    fn read(node: Node<'_, '_>) -> Self {
        let nodes: Vec<_> = child(node, A, "gsLst").into_iter().flat_map(|list| list.children()).filter(|node| node.has_tag_name((A, "gs"))).collect();
        let mut stops: Vec<_> = nodes.iter().filter_map(|node| Some((share(*node, "pos", 0.0), Color::read(*node)?))).collect();
        let whole = stops.len() == nodes.len();
        // A file may have its stops in any order.
        if stops.iter().any(|(offset, _)| !(0.0..=1.0).contains(offset)) || stops.windows(2).any(|pair| pair[0].0 > pair[1].0) {
            crate::reading::touch();
            for (offset, _) in &mut stops { *offset = offset.clamp(0.0, 1.0); }
            stops.sort_by(|one, other| one.0.total_cmp(&other.0));
        }
        let geometry = if let Some(linear) = child(node, A, "lin") { Geometry::Linear(degrees(linear, "ang")) } else {
            match child(node, A, "path").filter(|node| node.attribute("path") == Some("circle")).map(|path| child(path, A, "fillToRect")) {
                Some(Some(center)) => Geometry::Round([share(center, "l", 0.0).clamp(0.0, 1.0), share(center, "t", 0.0).clamp(0.0, 1.0)]),
                _ => Geometry::Other,
            }
        };
        Self { stops, geometry, whole }
    }

    fn paints(&self, reference: Option<&Paint>) -> Vec<(f64, Paint)> { self.stops.iter().filter_map(|(offset, color)| Some((*offset, color.resolve(reference)?))).collect() }

    /// The stop nearest to the middle.
    fn middle(paints: &[(f64, Paint)]) -> Option<Paint> { paints.iter().min_by(|one, other| (one.0 - 0.5).abs().total_cmp(&(other.0 - 0.5).abs())).map(|(_, paint)| paint.clone()) }

    /// The color of the whole area: each stop with the part of the area that is nearest to it. Outside of the middle, a gradient around a
    /// point has more area.
    fn mean(&self, reference: Option<&Paint>) -> Option<Paint> {
        const STEPS: usize = 200;
        let paints = self.paints(reference);
        let around = !matches!(self.geometry, Geometry::Linear(_));
        let mut weights = vec![0.0; paints.len()];
        for step in 0..STEPS {
            let place = (step as f64 + 0.5) / STEPS as f64;
            let area = if around { place } else { 1.0 };
            let after = paints.iter().position(|(offset, _)| *offset >= place).unwrap_or(paints.len());
            if after == 0 || after == paints.len() { if let Some(weight) = weights.get_mut(after.min(paints.len().saturating_sub(1))) { *weight += area; } continue; }
            let (from, to) = (paints[after - 1].0, paints[after].0);
            let part = (place - from) / (to - from);
            weights[after - 1] += area * (1.0 - part); weights[after] += area * part;
        }
        Paint::mean(&paints.into_iter().map(|(_, paint)| paint).zip(weights).collect::<Vec<_>>())
    }
}

/// Whether two gradients run the same way as far as the model goes: at the same angle, or around the same point.
pub(crate) fn run_alike(one: Node<'_, '_>, other: Node<'_, '_>) -> bool {
    let near = |one: f64, other: f64| (one - other).abs() < 1e-6;
    match (Blend::read(one).geometry, Blend::read(other).geometry) {
        (Geometry::Linear(one), Geometry::Linear(other)) => near(one, other),
        (Geometry::Round(one), Geometry::Round(other)) => near(one[0], other[0]) && near(one[1], other[1]),
        _ => false,
    }
}

/// `duotone` has the two colors between which a picture is recolored, where it is.
#[derive(Clone, Debug)]
enum Fill { None, Solid(Option<Color>), Gradient(Blend), Picture { duotone: Vec<Color>, alpha: f64 }, Pattern { front: Option<Color>, back: Option<Color>, share: f64 } }

impl Fill {
    /// The fill that a shape, a line or a background states. No valid file has two, and the first reading looks for each kind on its own.
    fn read(parent: Node<'_, '_>) -> Option<Self> {
        const KINDS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
        let fill = element(parent, &KINDS)?;
        if fill.next_siblings().skip(1).any(|node| node.tag_name().namespace() == Some(A) && KINDS.contains(&node.tag_name().name())) { crate::reading::touch(); }
        Self::of(fill)
    }

    fn of(node: Node<'_, '_>) -> Option<Self> {
        Some(match node.tag_name().name() {
            "noFill" => Self::None,
            "solidFill" => Self::Solid(Color::read(node)),
            "gradFill" => Self::Gradient(Blend::read(node)),
            "blipFill" => {
                let effect = |name: &str| child(node, A, "blip").and_then(|blip| child(blip, A, name));
                Self::Picture { duotone: effect("duotone").map(Color::all).unwrap_or_default(), alpha: effect("alphaModFix").and_then(|node| number(node, "amt")).map_or(1.0, |value| (value / 100_000.0).clamp(0.0, 1.0)) }
            }
            "pattFill" => {
                // `pct20` colors a fifth of the area. The lines of the other patterns take about a quarter of it, the bold ones half.
                let name = node.attribute("prst").unwrap_or("");
                let bold = ["dk", "wd", "lg", "solid", "sphere"].iter().any(|bold| name.starts_with(bold));
                let share = name.strip_prefix("pct").and_then(|value| value.parse::<f64>().ok()).map_or(if bold { 0.5 } else { 0.25 }, |value| (value / 100.0).clamp(0.0, 1.0));
                Self::Pattern { front: child(node, A, "fgClr").and_then(Color::read), back: child(node, A, "bgClr").and_then(Color::read), share }
            }
            // A shape of a group may take the fill of the group, and so may a group in a group.
            "grpFill" => {
                let own = node.parent()?;
                return own.ancestors().skip(1).filter(|node| node.has_tag_name((P, "grpSp"))).filter_map(|group| child(group, P, "grpSpPr")).find(|properties| *properties != own).and_then(Self::read);
            }
            _ => return None,
        })
    }

    fn visible(&self) -> bool { !matches!(self, Self::None) }

    /// Whether the first reading has this fill as it is here.
    fn known(&self) -> bool { match self { Self::None | Self::Solid(Some(_)) => true, Self::Gradient(blend) => !matches!(blend.geometry, Geometry::Other), _ => false } }

    /// The one color that comes nearest to the fill.
    fn plain(&self, reference: Option<&Paint>) -> Option<Paint> {
        let part = |color: &Option<Color>| color.as_ref().and_then(|color| color.resolve(reference));
        match self {
            Self::None => None,
            Self::Solid(color) => part(color),
            Self::Gradient(blend) => Blend::middle(&blend.paints(reference)),
            Self::Picture { duotone, alpha } => {
                let mut paint = reference.cloned().or_else(|| Paint::mean(&duotone.iter().filter_map(|color| Some((color.resolve(None)?, 1.0))).collect::<Vec<_>>()))?;
                paint.alpha *= alpha;
                Some(paint)
            }
            Self::Pattern { front, back, share } => Paint::mean(&[(part(front), *share), (part(back), 1.0 - share)].into_iter().filter_map(|(paint, share)| Some((paint?, share))).collect::<Vec<_>>()),
        }
    }

    /// The fill as the model has it. `open` is the color of a fill whose own color cannot be read.
    fn surface(&self, reference: Option<&Paint>, open: &str, lost: &mut BTreeSet<Loss>) -> Surface {
        if !self.known() { crate::reading::touch(); }
        let loss = match self {
            Self::None => return Surface::plain("none".into()),
            Self::Solid(_) => None,
            Self::Picture { .. } => Some(Loss::PictureFill),
            Self::Pattern { .. } => Some(Loss::Pattern),
            Self::Gradient(blend) => {
                let paints = blend.paints(reference);
                let stops: Vec<_> = paints.iter().map(|(offset, paint)| GradientStop { offset: *offset, color: paint.value(), opacity: paint.alpha }).collect();
                let gradient = match blend.geometry { Geometry::Linear(angle) => Some(Gradient::Linear { angle, stops }), Geometry::Round(center) => Some(Gradient::Radial { center, stops }), Geometry::Other => None };
                if let Some(gradient) = gradient.filter(|_| blend.whole && (2..=16).contains(&paints.len()) && paints.len() == blend.stops.len()) {
                    let exact = paints.iter().all(|(_, paint)| paint.exact);
                    if !exact { lost.insert(Loss::Color); }
                    return Surface { exact, gradient: Some(gradient), ..Surface::plain(paints[0].1.value()) };
                }
                crate::reading::touch();
                Some(Loss::Gradient)
            }
        };
        lost.extend(loss);
        // The model has no picture in a shape. White would look like an empty page there, and hide the white words that often stand on a photo.
        let paint = self.plain(reference).or(match self { Self::Picture { alpha, .. } => Some(Paint::unknown(*alpha)), _ => None });
        if paint.as_ref().is_none_or(|paint| !paint.exact) && !matches!(self, Self::Picture { .. }) { crate::reading::touch(); lost.insert(Loss::Color); }
        let exact = loss.is_none() && paint.as_ref().is_some_and(|paint| paint.exact);
        match paint { Some(paint) => Surface { opacity: (paint.alpha < 1.0).then_some(paint.alpha), exact, ..Surface::plain(paint.value()) }, None => Surface { exact, ..Surface::plain(open.into()) } }
    }
}

/// The one color of a fill, for the places that have no more in the model: the cells of a table and the series of a chart. `None` where there
/// is no fill or its color cannot be read, and in the first reading.
pub(crate) fn plain(parent: Node<'_, '_>) -> Option<String> {
    Palette::scoped()?;
    let fill = Fill::read(parent)?;
    if !matches!(fill, Fill::None | Fill::Solid(_)) { crate::reading::touch(); }
    Some(fill.plain(None)?.value())
}

/// What one place states about a line. The rest is open.
#[derive(Clone, Debug, Default)]
struct Line { width: Option<f64>, fill: Option<Fill>, dash: Option<String>, start: Option<String>, end: Option<String>, compound: Option<String> }

impl Line {
    fn read(node: Node<'_, '_>) -> Self {
        let end = |name: &str| child(node, A, name).map(|node| node.attribute("type").unwrap_or("none").to_owned());
        Self {
            width: number(node, "w"), fill: Fill::read(node), start: end("headEnd"), end: end("tailEnd"), compound: node.attribute("cmpd").map(str::to_owned),
            dash: child(node, A, "prstDash").map(|node| node.attribute("val").unwrap_or("solid").to_owned()).or_else(|| child(node, A, "custDash").map(|_| "custom".into())),
        }
    }

    /// This line with what `style` has for the rest.
    fn or(self, style: Option<&Self>) -> Self {
        let Some(style) = style else { return self };
        Self { width: self.width.or(style.width), fill: self.fill.or_else(|| style.fill.clone()), dash: self.dash.or_else(|| style.dash.clone()), start: self.start.or_else(|| style.start.clone()), end: self.end.or_else(|| style.end.clone()), compound: self.compound.or_else(|| style.compound.clone()) }
    }

    fn stroke(&self, reference: Option<&Paint>, connector: bool, lost: &mut BTreeSet<Loss>) -> Stroke {
        // The first reading has the width of a line that is not there, and none for one that leaves it out, in a shape without a text.
        let shown = self.fill.as_ref().filter(|fill| fill.visible());
        if self.fill.is_some() && if shown.is_some() { self.width.is_none() } else { self.width.is_some_and(|width| width != 0.0) } { crate::reading::touch(); }
        let Some(fill) = shown else { return Stroke::default() };
        // A line whose color cannot be read has the one that the first reading gives it.
        let paint = fill.plain(reference).unwrap_or_else(|| { crate::reading::touch(); lost.insert(Loss::Color); Paint::slot(if connector { "dk2" } else { "dk1" }) });
        let width = self.width.unwrap_or(PIXEL);
        let width = if width == 0.0 { crate::reading::touch(); HAIRLINE } else { width } / PIXEL;
        let bounded = width.clamp(if connector { 0.5 } else { 0.0 }, WIDEST);
        if paint.alpha <= 0.0 || bounded <= 0.0 { crate::reading::touch(); return Stroke::default(); }
        if bounded != width { crate::reading::touch(); if width > WIDEST { lost.insert(Loss::LineWidth); } }
        if !paint.exact { lost.insert(Loss::Color); }
        if !matches!(fill, Fill::Solid(_)) { crate::reading::touch(); lost.insert(Loss::LineColor); }
        if paint.alpha < 1.0 { lost.insert(Loss::LineTransparency); }
        if self.compound.as_deref().is_some_and(|value| value != "sng") { lost.insert(Loss::Compound); }
        let dash = self.dash.as_deref().unwrap_or("solid");
        if dash != "solid" && !(connector && dash == "dash") { crate::reading::touch(); lost.insert(Loss::Dash); }
        let mut arrow = |end: &Option<String>| {
            let kind = end.as_deref().unwrap_or("none");
            if kind != "none" && !(connector && kind == "triangle") { crate::reading::touch(); lost.insert(Loss::Arrowhead); }
            kind != "none"
        };
        Stroke { start: arrow(&self.start), end: arrow(&self.end), color: Some(paint.value()), width: bounded, dashed: dash != "solid" }
    }
}

/// The effects that one place states. `other` marks those that the model does not have.
#[derive(Clone, Debug, Default)]
struct Effects { glow: Option<(f64, Option<Color>)>, shadow: Option<([f64; 3], Option<Color>)>, soft_edge: Option<f64>, reflection: Option<Reflection>, other: bool }

impl Effects {
    /// `None` where a place says nothing about effects. An empty list says that there are none.
    fn read(parent: Node<'_, '_>) -> Option<Self> {
        let node = element(parent, &["effectLst", "effectDag"])?;
        let mut result = Self { other: node.has_tag_name((A, "effectDag")) && node.children().any(|node| node.is_element()), ..Self::default() };
        if node.has_tag_name((A, "effectDag")) { return Some(result); }
        for effect in node.children().filter(|node| node.is_element() && node.tag_name().namespace() == Some(A)) {
            let pixels = |name: &str| number(effect, name).unwrap_or(0.0) / PIXEL;
            match effect.tag_name().name() {
                "glow" => result.glow = Some((pixels("rad"), Color::read(effect))),
                "outerShdw" => {
                    result.shadow = Some(([pixels("blurRad"), pixels("dist"), degrees(effect, "dir")], Color::read(effect)));
                    // A shadow of another size or shape than its object.
                    result.other |= ["sx", "sy"].iter().any(|name| (share(effect, name, 1.0) - 1.0).abs() > 0.05) || ["kx", "ky"].iter().any(|name| number(effect, name).unwrap_or(0.0) != 0.0);
                }
                "softEdge" => result.soft_edge = Some(pixels("rad")),
                "reflection" => result.reflection = Some(Reflection { blur: pixels("blurRad"), distance: pixels("dist"), start_opacity: share(effect, "stA", 1.0), end_opacity: share(effect, "endA", 0.0), end_position: share(effect, "endPos", 1.0) }),
                _ => result.other = true,
            }
        }
        Some(result)
    }

    fn apply(&self, reference: Option<&Paint>, look: &mut Look) {
        let mut near = BTreeSet::new();
        let paint = |color: &Option<Color>, near: &mut BTreeSet<Loss>| {
            let paint = color.as_ref().and_then(|color| color.resolve(reference));
            if paint.as_ref().is_none_or(|paint| !paint.exact) { crate::reading::touch(); near.insert(Loss::Color); }
            paint.map_or_else(|| ("000000".into(), 1.0), |paint| (paint.value(), paint.alpha))
        };
        let bounded = |value: f64, most: f64, near: &mut BTreeSet<Loss>| { if !(0.0..=most).contains(&value) { crate::reading::touch(); near.insert(Loss::Effects); } value.clamp(0.0, most) };
        if let Some((radius, color)) = &self.glow { let (color, opacity) = paint(color, &mut near); look.glow = Some(Glow { color, opacity, radius: bounded(*radius, 100.0, &mut near) }); }
        if let Some(([blur, distance, angle], color)) = &self.shadow {
            let (color, opacity) = paint(color, &mut near);
            look.shadow = Some(Shadow { color, opacity, blur: bounded(*blur, 100.0, &mut near), distance: bounded(*distance, 200.0, &mut near), angle: *angle });
        }
        look.soft_edge = self.soft_edge.map(|radius| bounded(radius, 100.0, &mut near));
        look.reflection = self.reflection.as_ref().map(|reflection| Reflection {
            blur: bounded(reflection.blur, 100.0, &mut near), distance: bounded(reflection.distance, 200.0, &mut near), start_opacity: bounded(reflection.start_opacity, 1.0, &mut near),
            end_opacity: bounded(reflection.end_opacity, 1.0, &mut near), end_position: bounded(reflection.end_position, 1.0, &mut near),
        });
        if self.other { near.insert(Loss::Effects); }
        look.exact_effects = near.is_empty();
        look.lost.extend(near);
    }
}

/// Whether a place gives a shape a depth that shows. A scene with the camera in front and no bevel does not.
fn three_d(parent: Node<'_, '_>) -> Option<bool> {
    let body = child(parent, A, "sp3d"); let scene = child(parent, A, "scene3d");
    if body.is_none() && scene.is_none() { return None; }
    let deep = body.is_some_and(|node| ["extrusionH", "contourW"].iter().any(|name| number(node, name).unwrap_or(0.0) > 0.0) || ["bevelT", "bevelB"].iter().any(|name| child(node, A, name).is_some_and(|bevel| number(bevel, "w") != Some(0.0) && number(bevel, "h") != Some(0.0))));
    let turned = scene.and_then(|node| child(node, A, "camera")).is_some_and(|camera| camera.attribute("prst").is_some_and(|preset| preset != "orthographicFront") || child(camera, A, "rot").is_some_and(|node| ["lat", "lon", "rev"].iter().any(|name| number(node, name).unwrap_or(0.0) != 0.0)));
    Some(deep || turned)
}

/// The style matrix of a theme: fills, lines and effects for shapes, and fills for backgrounds.
#[derive(Default)]
pub(crate) struct Scheme { fills: Vec<Fill>, lines: Vec<Line>, effects: Vec<(Effects, bool)>, backgrounds: Vec<Fill> }

impl Scheme {
    fn read(scheme: Node<'_, '_>) -> Self {
        let entries = |name: &str| child(scheme, A, name).into_iter().flat_map(|node| node.children()).filter(|node| node.is_element());
        let fills = |name: &str| entries(name).map(|node| Fill::of(node).unwrap_or(Fill::None)).collect();
        Self {
            fills: fills("fillStyleLst"), backgrounds: fills("bgFillStyleLst"), lines: entries("lnStyleLst").map(Line::read).collect(),
            effects: entries("effectStyleLst").map(|node| (Effects::read(node).unwrap_or_default(), three_d(node).unwrap_or(false))).collect(),
        }
    }

    /// The fill of `fillRef` or `bgRef`: from 1 on one of the fills, from 1001 on one of the backgrounds. 0 and 1000 name none.
    fn fill(&self, index: usize) -> Option<&Fill> { if index > 1000 { self.backgrounds.get(index - 1001) } else { self.fills.get(index.checked_sub(1)?) } }
}

/// An entry of the style matrix and the color that a shape gives it.
struct Reference { index: usize, paint: Option<Paint> }

fn reference(style: Option<Node<'_, '_>>, name: &str) -> Option<Reference> {
    let node = style.and_then(|style| child(style, A, name))?;
    let index = node.attribute("idx").and_then(|value| value.trim().parse().ok()).unwrap_or(0);
    Some(Reference { index, paint: Color::read(node).and_then(|color| color.resolve(None)) })
}

/// A fill as the model has it. `exact` tells whether that is all the file says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Surface { pub fill: String, pub opacity: Option<f64>, pub gradient: Option<Gradient>, pub exact: bool }

impl Surface {
    fn plain(fill: String) -> Self { Self { fill, opacity: None, gradient: None, exact: true } }
    pub(crate) fn visible(&self) -> bool { self.fill != "none" }
}

/// A line as the model has it. Without a color there is none.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Stroke { pub color: Option<String>, pub width: f64, pub dashed: bool, pub start: bool, pub end: bool }

/// How a shape, a connector or a picture looks.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    pub surface: Surface, pub stroke: Stroke,
    pub shadow: Option<Shadow>, pub glow: Option<Glow>, pub soft_edge: Option<f64>, pub reflection: Option<Reflection>,
    /// Whether the fill is the color that the style of the shape names, as it is.
    pub referenced: bool,
    /// Whether the effects of the model are all that the shape has.
    pub exact_effects: bool,
    /// Whether this is a placeholder with a fill or a line of its own or from its layout and its master. Its text has none in the model.
    pub boxed: bool,
    pub lost: BTreeSet<Loss>,
}

impl Look {
    /// The look of `shape`, which belongs to a part with this style matrix. The palette and the color map of the part are active.
    pub(crate) fn of(shape: Node<'_, '_>, scheme: &Scheme) -> Self {
        let properties = child(shape, P, "spPr");
        let style = child(shape, P, "style");
        let connector = crate::native::is_line(shape) || crate::native::connector_marker(shape).is_some();
        let (mut lost, mut referenced) = (BTreeSet::new(), false);
        let open = format!("@{}", crate::design::color_slot("bg1"));
        let surface = match properties.and_then(Fill::read) {
            fill if connector => { if fill.is_some() { crate::reading::touch(); } Surface::plain("none".into()) }
            Some(fill) => {
                let mut surface = fill.surface(None, &open, &mut lost);
                // A fill that states its opacity has one in the model, 100% too.
                if surface.opacity.is_none() && surface.gradient.is_none() && surface.visible() && properties.and_then(|node| child(node, A, "solidFill")).is_some_and(|fill| fill.descendants().any(|node| node.has_tag_name((A, "alpha")))) { surface.opacity = Some(1.0); }
                surface
            }
            None => {
                crate::reading::touch();
                match reference(style, "fillRef").and_then(|reference| Some((scheme.fill(reference.index)?, reference.paint))) {
                    Some((fill, paint)) => { referenced = matches!(fill, Fill::Solid(Some(color)) if color.is_reference()); fill.surface(paint.as_ref(), &open, &mut lost) }
                    None => Surface::plain("none".into()),
                }
            }
        };
        let own = properties.and_then(|node| child(node, A, "ln")).map(Line::read).unwrap_or_default();
        let line = reference(style, "lnRef").and_then(|reference| Some((scheme.lines.get(reference.index.checked_sub(1)?)?, reference.paint)));
        // The first reading gives a line without a color the one of the text, and knows no style.
        if line.is_some() || properties.and_then(|node| child(node, A, "ln")).is_some() && own.fill.is_none() { crate::reading::touch(); }
        let stroke = own.or(line.as_ref().map(|(line, _)| *line)).stroke(line.as_ref().and_then(|(_, paint)| paint.as_ref()), connector, &mut lost);
        let mut look = Self { surface, stroke, shadow: None, glow: None, soft_edge: None, reflection: None, referenced, exact_effects: true, boxed: false, lost };
        let effect = reference(style, "effectRef").and_then(|reference| Some((scheme.effects.get(reference.index.checked_sub(1)?)?, reference.paint)));
        match (properties.and_then(Effects::read), &effect) {
            (Some(effects), _) => effects.apply(None, &mut look),
            (None, Some(((effects, _), paint))) => { crate::reading::touch(); effects.apply(paint.as_ref(), &mut look); }
            (None, None) => {}
        }
        if properties.and_then(three_d).or(effect.map(|((_, deep), _)| *deep)).unwrap_or(false) { look.lost.insert(Loss::ThreeD); }
        look
    }

    /// Whether anything of a shape shows but its text.
    pub(crate) fn shows(&self) -> bool { self.surface.visible() || self.stroke.color.is_some() }

    /// What of this look the element of the model that stands for `shape` does not have.
    pub(crate) fn losses(&self, shape: Node<'_, '_>) -> BTreeSet<Loss> {
        const OF_BOX: [Loss; 9] = [Loss::Pattern, Loss::PictureFill, Loss::Gradient, Loss::LineColor, Loss::LineWidth, Loss::LineTransparency, Loss::Compound, Loss::Dash, Loss::Arrowhead];
        let mut lost = self.lost.clone();
        if shape.has_tag_name((P, "pic")) {
            lost.retain(|loss| !OF_BOX.contains(loss));
            if self.shows() { lost.insert(Loss::PictureBorder); }
            let blip = child(shape, P, "blipFill").and_then(|fill| child(fill, A, "blip"));
            if blip.is_some_and(|blip| blip.children().any(|node| node.is_element() && !node.has_tag_name((A, "alphaModFix")) && !node.has_tag_name((A, "extLst")))) { lost.insert(Loss::Recolor); }
        } else if shape.has_tag_name((P, "sp")) && crate::native::is_placeholder(shape) {
            // The placeholders of a layout and a master show on no slide.
            if !shape.document().root_element().has_tag_name((P, "sld")) { return BTreeSet::new(); }
            lost.retain(|loss| !OF_BOX.contains(loss));
            if self.boxed { lost.insert(Loss::Placeholder); }
            return lost;
        }
        // The outline of a text shows only with a fill or a line.
        if (shape.has_tag_name((P, "pic")) || self.shows()) && crate::native::outline_lost(shape, self.surface.visible() && self.stroke.color.is_some()) { lost.insert(Loss::Outline); }
        if crate::visual::adjusted_warp(shape) { lost.insert(Loss::Warp); }
        lost
    }

    /// The effects of a group. Its fill belongs to the shapes in it that ask for it.
    pub(crate) fn of_group(group: Node<'_, '_>) -> Self {
        let mut look = Self { surface: Surface::plain("none".into()), stroke: Stroke::default(), shadow: None, glow: None, soft_edge: None, reflection: None, referenced: false, exact_effects: true, boxed: false, lost: BTreeSet::new() };
        let properties = child(group, P, "grpSpPr");
        if properties.is_some_and(|node| element(node, &["solidFill", "gradFill", "blipFill", "pattFill"]).is_some()) { crate::reading::touch(); }
        if let Some(effects) = properties.and_then(Effects::read) { effects.apply(None, &mut look); }
        look
    }
}

/// Whether a placeholder states a fill and a line that show, or that there are none. The placeholders of a layout and its master give theirs
/// to the text of a slide.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Outside { fill: Option<bool>, line: Option<bool> }

impl Outside {
    pub(crate) fn read(shape: Node<'_, '_>) -> Self {
        let properties = child(shape, P, "spPr");
        let named = |name: &str| child(shape, P, "style").and_then(|style| child(style, A, name)).map(|node| node.attribute("idx").is_some_and(|index| index.trim() != "0"));
        Self {
            fill: properties.and_then(Fill::read).map(|fill| fill.visible()).or_else(|| named("fillRef")),
            line: properties.and_then(|node| child(node, A, "ln")).and_then(Fill::read).map(|fill| fill.visible()).or_else(|| named("lnRef")),
        }
    }

    pub(crate) fn or(self, parent: Self) -> Self { Self { fill: self.fill.or(parent.fill), line: self.line.or(parent.line) } }
    pub(crate) fn visible(self) -> bool { self.fill == Some(true) || self.line == Some(true) }
}

/// The background that a part states: one color for the whole page, and what that leaves out. The contrast checks go by it.
pub(crate) fn background(root: Node<'_, '_>, scheme: &Scheme) -> Option<(String, Option<Loss>)> {
    let node = crate::native::bg_node(root)?;
    let open = format!("@{}", crate::design::color_slot("bg1"));
    let (fill, paint) = if let Some(properties) = child(node, P, "bgPr") { (Fill::read(properties)?, None) } else {
        let reference = child(node, P, "bgRef")?;
        let index = reference.attribute("idx").and_then(|value| value.trim().parse().ok()).unwrap_or(0);
        crate::reading::touch();
        let Some(fill) = scheme.fill(index) else { return Some((open, None)) };
        (fill.clone(), Color::read(reference).and_then(|color| color.resolve(None)))
    };
    let named = |paint: Option<Paint>| paint.map_or_else(|| open.clone(), |paint| paint.value());
    let lost = |paint: Option<&Paint>| paint.and_then(|paint| if paint.alpha < 1.0 { Some(Loss::BackgroundTransparency) } else { (!paint.exact).then_some(Loss::BackgroundColor) });
    Some(match &fill {
        Fill::None => (open, None),
        Fill::Solid(color) => { let color = color.as_ref().and_then(|color| color.resolve(paint.as_ref())); let lost = lost(color.as_ref()); (named(color), lost) }
        Fill::Gradient(blend) => {
            let paints = blend.paints(paint.as_ref());
            // A stop whose color is not known may have any.
            let known = blend.whole && paints.len() == blend.stops.len();
            let even = known && paints.windows(2).all(|pair| pair[0].1.value() == pair[1].1.value() && pair[0].1.alpha == pair[1].1.alpha);
            (named(blend.mean(paint.as_ref())), if even { lost(paints.first().map(|(_, paint)| paint)) } else { Some(Loss::BackgroundGradient) })
        }
        Fill::Picture { .. } => (fill.surface(paint.as_ref(), &open, &mut BTreeSet::new()).fill, Some(Loss::BackgroundPicture)),
        Fill::Pattern { .. } => (fill.surface(paint.as_ref(), &open, &mut BTreeSet::new()).fill, Some(Loss::BackgroundPattern)),
    })
}

/// The theme of a part: its style matrix and the colors that the part redefines.
struct PartTheme { scheme: Rc<Scheme>, overrides: Vec<String> }

/// What is known of the themes of a presentation while it is read or written, and what of its shapes the model does not have.
#[derive(Default)]
pub(crate) struct Looks {
    schemes: RefCell<BTreeMap<String, Rc<Scheme>>>,
    parts: RefCell<BTreeMap<String, Rc<PartTheme>>>,
    lost: RefCell<BTreeMap<String, BTreeSet<Loss>>>,
    backgrounds: RefCell<BTreeMap<String, (String, Option<Loss>)>>,
    differs: Cell<bool>,
}

impl Looks {
    /// Whether an element, a background or a page is not what the first reading gives.
    pub(crate) fn differs(&self) -> bool { self.differs.get() }
    pub(crate) fn differ(&self) { self.differs.set(true); }

    pub(crate) fn lose(&self, path: &str, losses: impl IntoIterator<Item = Loss>) {
        let mut losses = losses.into_iter().peekable();
        if losses.peek().is_some() { self.lost.borrow_mut().entry(path.into()).or_default().extend(losses); }
    }
    pub(crate) fn losses(&self) -> BTreeMap<String, BTreeSet<Loss>> { self.lost.borrow().clone() }

    /// The background that the part at `path` states. A master that states none has the first background of its color map.
    pub(crate) fn background(&self, package: &Package, path: &str, root: Node<'_, '_>) -> Option<String> {
        let Some((value, loss)) = background(root, &self.scheme(package, path)) else {
            return (crate::native::bg_node(root).is_none() && root.has_tag_name((P, "sldMaster"))).then(|| format!("@{}", crate::design::color_slot("bg1")));
        };
        self.backgrounds.borrow_mut().insert(path.into(), (value.clone(), loss));
        Some(value)
    }
    pub(crate) fn backgrounds(&self) -> BTreeMap<String, (String, Option<Loss>)> { self.backgrounds.borrow().clone() }

    /// The overrides of the part itself come first, then those of its layout. The theme is that of the master.
    fn theme(&self, package: &Package, path: &str) -> Rc<PartTheme> { self.theme_below(package, path, 0) }

    fn theme_below(&self, package: &Package, path: &str, depth: usize) -> Rc<PartTheme> {
        if let Some(theme) = self.parts.borrow().get(path) { return Rc::clone(theme); }
        let target = |kind: &str| crate::pptx::relationship_targets(package, path, kind).ok().and_then(|targets| targets.into_values().next());
        let own = theme_override(package, path);
        let parent = crate::native::parent_part(package, path, &crate::native::root_name(package, path)).filter(|_| depth < 4);
        let above = match &parent {
            Some((parent, _)) => self.theme_below(package, parent, depth + 1),
            None => Rc::new(PartTheme { scheme: target("theme").and_then(|path| self.scheme_of(package, &path)).unwrap_or_default(), overrides: Vec::new() }),
        };
        let theme = match own {
            Some(own) => Rc::new(PartTheme { scheme: self.scheme_of(package, &own).unwrap_or_else(|| Rc::clone(&above.scheme)), overrides: std::iter::once(own).chain(above.overrides.iter().cloned()).collect() }),
            None => above,
        };
        self.parts.borrow_mut().insert(path.into(), Rc::clone(&theme));
        theme
    }

    fn scheme_of(&self, package: &Package, path: &str) -> Option<Rc<Scheme>> {
        if let Some(scheme) = self.schemes.borrow().get(path) { return Some(Rc::clone(scheme)); }
        let document = crate::native::doc(package, path)?;
        let root = document.root_element();
        let scheme = child(root, A, "themeElements").and_then(|node| child(node, A, "fmtScheme")).or_else(|| child(root, A, "fmtScheme"))?;
        let scheme = Rc::new(Scheme::read(scheme));
        self.schemes.borrow_mut().insert(path.into(), Rc::clone(&scheme));
        Some(scheme)
    }

    /// The style matrix that applies to a part.
    pub(crate) fn scheme(&self, package: &Package, path: &str) -> Rc<Scheme> { Rc::clone(&self.theme(package, path).scheme) }

    /// The colors that apply to a part. `theme` is that of its master.
    pub(crate) fn palette(&self, package: &Package, path: &str, theme: &crate::design::Theme) -> Palette {
        self.theme(package, path).overrides.iter().rev().fold(Palette::of(theme), |palette, path| recolored(package, path, palette))
    }
}

/// The theme override of the part itself. Few parts have one, and the others need no look into their relationships.
fn theme_override(package: &Package, path: &str) -> Option<String> {
    if !package.text(&crate::native::relations_path(path)).is_ok_and(|links| links.contains("themeOverride")) { return None; }
    crate::pptx::relationship_targets(package, path, "themeOverride").ok()?.into_values().next()
}

/// `palette` with the colors of the theme override at `path`.
fn recolored(package: &Package, path: &str, palette: Palette) -> Palette {
    let document = crate::native::doc(package, path);
    match document.as_ref().and_then(|document| child(document.root_element(), A, "clrScheme")) { Some(scheme) => palette.overridden(scheme), None => palette }
}

/// The colors of a part under other parents, which give it `palette`.
pub(crate) fn palette_under(package: &Package, path: &str, palette: Palette) -> Palette {
    theme_override(package, path).map_or(palette, |own| recolored(package, &own, palette))
}
