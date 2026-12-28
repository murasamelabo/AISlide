use crate::{design::{Design, Master, SlideLayout, Theme}, model::{Bullet, Connection, Crop, Deck, Element, Placeholder, PlaceholderKind, Slide, TextAlign, TextFormat, VerticalAlign, validate_deck}, package::Package, native_color::Palette, pptx::{parse, relationship_targets, slide_paths}, reading::{self, Reading}, shape_style::{Look, Loss}, text_styles::TextStyles, Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
pub(crate) const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
pub(crate) const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub(crate) const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
pub(crate) const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
/// Marks an open freeform `p:sp` as an AISlide custom-routed connector and keeps its endpoint bindings.
pub(crate) const CONNECTOR_NS: &str = "urn:aislide:connector:v1";
const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

#[derive(Clone)]
pub(crate) struct NativePart { pub path: String, pub id: String, pub nodes: BTreeMap<String, String> }
#[derive(Clone)]
pub(crate) struct NativeDeck {
    pub deck: Deck, pub slides: Vec<NativePart>, pub masters: Vec<NativePart>, pub layouts: Vec<NativePart>, pub warnings: Vec<String>, pub metadata: Option<crate::provenance::Metadata>,
    /// Whether this is the second reading of a file that the first one reads as another deck (`reading`).
    pub differs: bool,
    /// Whether this is the first reading.
    pub first: bool,
    /// The text styles of each part that the model does not have.
    pub text_losses: BTreeMap<String, BTreeSet<crate::text_styles::Loss>>,
    /// The same for the looks of its shapes and pictures.
    pub shape_losses: BTreeMap<String, BTreeSet<Loss>>,
    /// The backgrounds that the parts state, as the deck has them, and what that leaves out.
    pub backgrounds: BTreeMap<String, (String, Option<Loss>)>,
}

pub(crate) fn child<'a>(node: Node<'a, '_>, namespace: &str, name: &str) -> Option<Node<'a, 'a>> { node.children().find(|node| node.has_tag_name((namespace, name))) }
fn number(node: Node<'_, '_>, attribute: &str, default: f64) -> f64 { node.attribute(attribute).and_then(|value| value.parse().ok()).unwrap_or(default) }
fn frame_coordinate(node: Node<'_, '_>, attribute: &str) -> Result<f64> {
    node.attribute(attribute).and_then(|value| value.parse::<i64>().ok()).map(|value| value as f64).ok_or_else(|| Error::Unsupported(format!("native frame {attribute} must be an integer EMU coordinate")))
}
pub(crate) fn properties<'a>(node: Node<'a, '_>) -> Option<Node<'a, 'a>> { node.children().find(|node| node.tag_name().namespace() == Some(P) && ["nvSpPr", "nvPicPr", "nvGraphicFramePr", "nvCxnSpPr", "nvGrpSpPr"].contains(&node.tag_name().name())).and_then(|node| child(node, P, "cNvPr")) }
pub(crate) fn transform<'a>(node: Node<'a, '_>) -> Option<Node<'a, 'a>> { child(node, P, "xfrm").or_else(|| child(node, P, if node.has_tag_name((P, "grpSp")) { "grpSpPr" } else { "spPr" }).and_then(|node| child(node, A, "xfrm"))) }
/// Whether a node stands in a later form of an object that the file keeps in several (`mc:AlternateContent`). Office writes an equation, ink, a chart of a
/// newer kind and a three-dimensional model in this way: first for the programs that know it, then as a picture for all others. Both have the same number.
pub(crate) fn in_later_form(node: Node<'_, '_>) -> bool {
    node.ancestors().filter(|form| form.parent().is_some_and(|whole| whole.has_tag_name((MC, "AlternateContent")) && crate::interactive::office::static_fallback(whole).is_none()))
        .any(|form| form.prev_siblings().skip(1).any(|earlier| earlier.is_element()))
}

/// What a warning calls something in a shape tree that is no shape.
fn stranger(node: Node<'_, '_>) -> String {
    if !node.has_tag_name((MC, "AlternateContent")) { return node.tag_name().name().into(); }
    let inside = |found: fn(Node<'_, '_>) -> bool| node.descendants().any(|node| node.is_element() && found(node));
    let name = if inside(|node| node.tag_name().namespace() == Some("http://schemas.openxmlformats.org/officeDocument/2006/math")) { "a text with an equation" }
        else if inside(|node| node.has_tag_name((crate::chart_extended::NS, "chart"))) { "a chart of a newer kind" }
        else if inside(|node| node.tag_name().name() == "contentPart") { "ink" }
        else if inside(|node| node.tag_name().namespace().is_some_and(|name| name.contains("model3d"))) { "a three-dimensional model" }
        else { "an object of a newer version of Office" };
    format!("{name}, which the file keeps in two forms")
}

pub(crate) fn is_shape(node: Node<'_, '_>) -> bool { node.tag_name().namespace() == Some(P) && ["sp", "pic", "graphicFrame", "grpSp", "cxnSp"].contains(&node.tag_name().name()) }

fn frame_bounds(node: Node<'_, '_>, scale: (f64, f64), fallback: Option<[f64; 4]>, second: bool) -> Result<[f64; 4]> {
    let Some(transform) = transform(node) else { return fallback.ok_or_else(|| Error::Unsupported("missing or unresolved inherited geometry".into())); };
    let (Some(offset), Some(extent)) = (child(transform, A, "off"), child(transform, A, "ext")) else { return fallback.ok_or_else(|| Error::Unsupported("missing or unresolved inherited geometry".into())); };
    let width = frame_coordinate(extent, "cx")?; let height = frame_coordinate(extent, "cy")?;
    let connector = node.has_tag_name((P, "cxnSp")) || connector_marker(node).is_some() || second && is_line(node);
    if width < 0.0 || height < 0.0 || (!connector && (width == 0.0 || height == 0.0)) { return Err(Error::Unsupported("native frame extents must be positive (connectors may have a zero axis)".into())); }
    let bounds = [frame_coordinate(offset, "x")? * scale.0, frame_coordinate(offset, "y")? * scale.1, if connector { (width * scale.0).max(0.01) } else { width * scale.0 }, if connector { (height * scale.1).max(0.01) } else { height * scale.1 }];
    if !bounds.iter().all(|value| value.is_finite()) || bounds[2] <= 0.0 || bounds[3] <= 0.0 { return Err(Error::Unsupported("native frame must be finite with positive extents".into())); }
    Ok(bounds)
}

fn frame_overflow(bounds: [f64; 4], canvas: (u32, u32)) -> [f64; 4] {
    let [x, y, width, height] = bounds;
    [(-x).max(0.0), (-y).max(0.0), (x + width - f64::from(canvas.0)).max(0.0), (y + height - f64::from(canvas.1)).max(0.0)]
}

fn edge_amounts(edges: [f64; 4]) -> String { format!("left={:.6}px, top={:.6}px, right={:.6}px, bottom={:.6}px", edges[0], edges[1], edges[2], edges[3]) }

pub(crate) fn connector_marker<'a>(node: Node<'a, '_>) -> Option<Node<'a, 'a>> {
    if !node.has_tag_name((P, "sp")) { return None; }
    child(node, P, "nvSpPr").and_then(|node| child(node, P, "nvPr")).and_then(|node| child(node, P, "extLst")).into_iter().flat_map(|list| list.children())
        .find(|entry| entry.has_tag_name((P, "ext")) && entry.attribute("uri") == Some(CONNECTOR_NS)).and_then(|entry| child(entry, CONNECTOR_NS, "route"))
}

fn custom_route_points(geometry: Node<'_, '_>) -> Result<Vec<[f64; 2]>> {
    let paths: Vec<_> = child(geometry, A, "pathLst").into_iter().flat_map(|node| node.children()).filter(|node| node.has_tag_name((A, "path"))).collect();
    if paths.len() != 1 { return Err(Error::Unsupported("complex connector path".into())); }
    let path = paths[0]; let path_width = number(path, "w", 0.0); let path_height = number(path, "h", 0.0);
    if !path_width.is_finite() || !path_height.is_finite() || path_width <= 0.0 || path_height <= 0.0 { return Err(Error::Unsupported("connector coordinate space".into())); }
    let mut points = Vec::new();
    for (index, command) in path.children().filter(|node| node.is_element()).enumerate() {
        if index >= 18 { return Err(Error::Limit("custom connector exceeds 18 points".into())); }
        if !command.has_tag_name((A, if index == 0 { "moveTo" } else { "lnTo" })) { return Err(Error::Unsupported("curved connector path".into())); }
        if command.children().filter(|node| node.is_element()).count() != 1 { return Err(Error::Unsupported("custom connector command requires exactly one point".into())); }
        let point = child(command, A, "pt").ok_or_else(|| Error::Unsupported("connector point".into()))?;
        let coordinate = |name| point.attribute(name).and_then(|value| value.parse::<f64>().ok()).ok_or_else(|| Error::Unsupported("formula connector path".into()));
        points.push([coordinate("x")? / path_width, coordinate("y")? / path_height]);
    }
    Ok(points)
}

fn color(node: Node<'_, '_>, default: &str) -> String {
    let Some(fill) = child(node, A, "solidFill") else { return default.into() };
    if let Some(paint) = crate::native_color::read(fill) { return paint.value(); }
    if let Some(rgb) = child(fill, A, "srgbClr").and_then(|node| node.attribute("val")) { return rgb.into(); }
    if let Some(rgb) = child(fill, A, "sysClr").and_then(|node| node.attribute("lastClr")) { return rgb.into(); }
    if let Some(slot) = child(fill, A, "schemeClr").and_then(|node| node.attribute("val")) {
        let slot = crate::design::color_slot(slot);
        if crate::design::COLOR_KEYS.contains(&slot) { return format!("@{slot}"); }
    }
    default.into()
}

pub(crate) fn bg_node<'a>(r: Node<'a, '_>) -> Option<Node<'a, 'a>> { child(r, P, "cSld").and_then(|n| child(n, P, "bg")) }

fn background(node: Node<'_, '_>) -> Option<String> {
    let b = bg_node(node);
    b.and_then(|n| child(n, P, "bgPr")).map(|n| color(n, &format!("@{}", crate::design::color_slot("bg1"))))
        .or_else(|| (b.is_none() && matches!(node.tag_name().name(), "sldMaster" | "notesMaster" | "handoutMaster")).then(|| format!("@{}", crate::design::color_slot("bg1"))))
}

fn has_non_solid_bg(root: Node<'_, '_>) -> bool {
    bg_node(root).is_some_and(|bg| child(bg, P, "bgPr").is_none_or(|pr| child(pr, A, "solidFill").is_none() || pr.children().any(|n| n.is_element() && !matches!(n.tag_name().name(), "solidFill" | "effectLst"))))
}

pub(crate) fn apply_color_map_node(map: &mut crate::design::ColorMap, node: Node<'_, '_>) -> bool {
    let mut next = *map;
    if node.children().any(|c| c.is_element()) || node.attributes().count() != crate::design::COLOR_MAP_KEYS.len() || !crate::design::COLOR_MAP_KEYS.iter().all(|k| node.attribute(*k).is_some_and(|v| next.set(k, v))) { return false; }
    *map = next; true
}

pub(crate) fn resolve_color_map(root: Node<'_, '_>, parent: crate::design::ColorMap) -> (crate::design::ColorMap, bool) {
    let (mut map, mut u) = (parent, false);
    if let Some(n) = child(root, P, "clrMap") { if !apply_color_map_node(&mut map, n) { u = true; } }
    if let Some(ovr) = child(root, P, "clrMapOvr") {
        if ovr.attributes().len() != 0 { u = true; }
        match ovr.children().filter(|n| n.is_element()).collect::<Vec<_>>().as_slice() {
            [] => {}
            [n] if n.has_tag_name((A, "masterClrMapping")) && n.attributes().len() == 0 && !n.children().any(|c| c.is_element()) => {}
            [n] if n.has_tag_name((A, "overrideClrMapping")) => if !apply_color_map_node(&mut map, *n) { u = true; },
            _ => u = true,
        }
    }
    (map, u)
}

pub(crate) fn unsupported_color_mapping(root: Node<'_, '_>) -> bool { resolve_color_map(root, Default::default()).1 }
pub(crate) fn doc<'a>(pkg: &'a Package, p: &str) -> Option<roxmltree::Document<'a>> { parse(pkg.text(p).ok()?).ok() }

/// The part that another one takes its look from, and the name of the root element there.
pub(crate) type Parent = Option<(String, &'static str)>;

pub(crate) fn parent_part(pkg: &Package, path: &str, tag: &str) -> Parent { parent_of(pkg, path, tag).0 }

/// The parent of a part with this root element, and the parts that say so.
fn parent_of(pkg: &Package, path: &str, tag: &str) -> (Parent, Vec<String>) {
    let question = format!("{tag} {path}");
    if let Some(known) = pkg.parents.get(&question) { return known; }
    let read = std::cell::RefCell::new(Vec::new());
    let all = |src: &str, kind| { read.borrow_mut().push(relations_path(src)); relationship_targets(pkg, src, kind).ok() };
    let rel = |src: &str, kind| all(src, kind)?.into_values().next();
    let is_master = |path: &String| { read.borrow_mut().push(path.clone()); root_name(pkg, path) == "sldMaster" };
    let parent = match tag {
        "sld" => rel(path, "slideLayout").map(|parent| (parent, "sldLayout")),
        "sldLayout" => rel(path, "slideMaster").filter(is_master)
            .or_else(|| rel("", "officeDocument").and_then(|main| all(&main, "slideMaster")).and_then(|masters| masters.into_values().find(|master| all(master, "slideLayout").is_some_and(|layouts| layouts.values().any(|layout| layout == path)))))
            .map(|parent| (parent, "sldMaster")),
        "notes" => rel(path, "notesMaster").map(|parent| (parent, "notesMaster")),
        _ => None,
    };
    let read = read.into_inner();
    pkg.parents.put(question, parent.clone(), read.clone());
    (parent, read)
}

/// The color map of a part. `own` tells whether the part itself says more about it than AISlide knows, and `unsupported` whether it or one of its
/// parents does.
#[derive(Clone, Debug)]
pub(crate) struct Mapped { root: String, map: crate::design::ColorMap, own: bool, unsupported: bool }

/// `None` for a part that cannot be read, that has another root element than `expected`, or whose parent is missing.
fn mapped(pkg: &Package, path: &str, expected: Option<&str>) -> Option<(Mapped, Vec<String>)> {
    if let Some(known) = pkg.color_maps.get(path) { return Some(known).filter(|(mapped, _)| expected.is_none_or(|root| mapped.root == root)); }
    let document = doc(pkg, path)?;
    let root = document.root_element().tag_name().name();
    if expected.is_some_and(|expected| root != expected) { return None; }
    let mut read = vec![path.to_owned()];
    let (above, unsupported) = match root {
        "sldMaster" | "notesMaster" | "handoutMaster" => (Default::default(), false),
        _ => {
            let (parent, links) = parent_of(pkg, path, root);
            let (parent, kind) = parent?;
            let (above, others) = mapped(pkg, &parent, Some(kind))?;
            read.extend(links); read.extend(others);
            (above.map, above.unsupported)
        }
    };
    let (map, own) = resolve_color_map(document.root_element(), above);
    let result = Mapped { root: root.into(), map, own, unsupported: unsupported || own };
    pkg.color_maps.put(path.into(), result.clone(), read.clone());
    Some((result, read))
}

fn color_map_step(pkg: &Package, path: &str) -> Option<(crate::design::ColorMap, bool)> { mapped(pkg, path, None).map(|(mapped, _)| (mapped.map, mapped.unsupported)) }

/// The name of the root element of a part, or nothing for one that cannot be read.
pub(crate) fn root_name(pkg: &Package, path: &str) -> String {
    pkg.color_maps.get(path).map(|(mapped, _)| mapped.root).or_else(|| doc(pkg, path).map(|document| document.root_element().tag_name().name().to_owned())).unwrap_or_default()
}

/// Whether the color maps of these parts are known and give every color the same meaning.
fn same_colors(pkg: &Package, paths: &[&str]) -> bool {
    let maps: Vec<_> = paths.iter().map(|path| mapped(pkg, path, None).map(|(mapped, _)| mapped.map)).collect();
    maps.iter().all(|map| map.is_some() && *map == maps[0])
}

pub(crate) fn try_part_color_map(pkg: &Package, path: &str) -> Result<crate::design::ColorMap> { color_map_step(pkg, path).filter(|(_, u)| !*u).map(|(m, _)| m).ok_or_else(|| Error::Unsupported("native color map hierarchy".into())) }
pub(crate) fn part_color_map(pkg: &Package, path: &str) -> crate::design::ColorMap { color_map_step(pkg, path).map(|(m, _)| m).unwrap_or_default() }
pub(crate) fn enter_part_color_map(pkg: &Package, path: &str) -> crate::design::ColorMapGuard { crate::design::ColorMap::enter_opt(color_map_step(pkg, path)) }
fn remaps(n: Node<'_, '_>, a: crate::design::ColorMap, b: crate::design::ColorMap) -> bool { n.has_tag_name((A, "schemeClr")) && n.attribute("val").is_some_and(|v| b.resolve(v) != a.resolve(v)) }

pub(crate) fn has_remapped_owned(pkg: &Package, path: &str, om: crate::design::ColorMap, cm: crate::design::ColorMap) -> bool {
    doc(pkg, &relations_path(path)).is_some_and(|d| d.root_element().children().filter(|n| n.attribute("TargetMode") != Some("External") && n.attribute("Type").and_then(|t| t.rsplit_once('/')).is_some_and(|(_, k)| matches!(k, "chart" | "chartEx") || k.starts_with("diagram"))).filter_map(|n| crate::pptx::resolve(path, n.attribute("Target")?).ok()).any(|p| doc(pkg, &p).is_some_and(|d| d.descendants().any(|n| n.tag_name().name() == "clrMapOvr" || remaps(n, om, cm)))))
}

/// Whether `root` (the part at `path`) draws artwork whose scheme colors resolve differently under `cm` than under `om`.
/// Placeholders and hidden shapes are not artwork; charts and diagrams the part owns are checked through their own parts.
fn has_remapped_shapes(package: &Package, path: &str, root: Node<'_, '_>, om: crate::design::ColorMap, cm: crate::design::ColorMap) -> bool {
    om != cm && (tree_has_remapped_artwork(root, om, cm) || has_remapped_owned(package, path, om, cm))
}

fn tree_has_remapped_artwork(root: Node<'_, '_>, om: crate::design::ColorMap, cm: crate::design::ColorMap) -> bool {
    let Some(tree) = child(root, P, "cSld").and_then(|node| child(node, P, "spTree")) else { return false };
    tree.children().filter(|node| node.is_element())
        .map(|node| crate::interactive::office::static_fallback(node).unwrap_or(node))
        .any(|top| top.descendants().filter(|shape| is_visible_artwork(*shape)).any(|shape| shape_has_own_remapped_color(shape, om, cm)))
}

fn is_hidden_shape(node: Node<'_, '_>) -> bool { properties(node).is_some_and(|props| matches!(props.attribute("hidden"), Some("1" | "true"))) }

/// A shape that is not a placeholder and is not hidden, neither itself nor through an enclosing shape.
fn is_visible_artwork(shape: Node<'_, '_>) -> bool {
    is_shape(shape) && placeholder(shape).is_none() && !shape.ancestors().filter(|ancestor| is_shape(*ancestor)).any(is_hidden_shape)
}

/// A remapped scheme color in the subtree of `shape`. A color inside a nested shape belongs to that shape, which is visited on its own.
fn shape_has_own_remapped_color(shape: Node<'_, '_>, om: crate::design::ColorMap, cm: crate::design::ColorMap) -> bool {
    shape.descendants().any(|node| remaps(node, om, cm) && !node.ancestors().take_while(|ancestor| *ancestor != shape).any(is_shape))
}

fn has_remapped_non_solid_bg(root: Node<'_, '_>, om: crate::design::ColorMap, cm: crate::design::ColorMap) -> bool { om != cm && has_non_solid_bg(root) && bg_node(root).is_some_and(|bg| bg.descendants().any(|n| remaps(n, om, cm))) }
/// Whether a slide shows the shapes of its layout and its master, or a layout those of its master.
fn show_master(r: Node<'_, '_>) -> bool { !matches!(r.attribute("showMasterSp"), Some("0" | "false")) }

pub(crate) fn layout_remaps_master_artwork(package: &Package, lp: &str, mp: &str) -> bool {
    if same_colors(package, &[lp, mp]) { return false; }
    let (Some(lx), Some(mx)) = (doc(package, lp), doc(package, mp)) else { return true };
    let (lx, mx, mm) = (lx.root_element(), mx.root_element(), resolve_color_map(mx.root_element(), Default::default()).0); let lm = resolve_color_map(lx, mm).0;
    (bg_node(lx).is_none() && has_remapped_non_solid_bg(mx, mm, lm)) || (show_master(lx) && has_remapped_shapes(package, mp, mx, mm, lm))
}

pub(crate) fn slide_remaps_ancestor_artwork(package: &Package, sp: &str, lp: &str, mp: &str) -> bool {
    if same_colors(package, &[sp, lp, mp]) { return false; }
    let (Some(sx), Some(lx), Some(mx)) = (doc(package, sp), doc(package, lp), doc(package, mp)) else { return true };
    let (sx, lx, mx, mm) = (sx.root_element(), lx.root_element(), mx.root_element(), resolve_color_map(mx.root_element(), Default::default()).0);
    let lm = resolve_color_map(lx, mm).0; let sm = resolve_color_map(sx, lm).0;
    let bg = bg_node(sx).is_none() && if bg_node(lx).is_some() { has_remapped_non_solid_bg(lx, lm, sm) } else { has_remapped_non_solid_bg(mx, mm, sm) };
    bg || show_master(sx) && (has_remapped_shapes(package, lp, lx, lm, sm) || show_master(lx) && has_remapped_shapes(package, mp, mx, mm, sm))
}

pub(crate) fn part_color_map_unsupported(pkg: &Package, path: &str) -> bool {
    let (root, own) = match mapped(pkg, path, None) {
        Some((mapped, _)) => (mapped.root, mapped.own),
        None => { let Some(document) = doc(pkg, path) else { return true }; (document.root_element().tag_name().name().to_owned(), unsupported_color_mapping(document.root_element())) }
    };
    if own { return true; }
    match root.as_str() {
        "sldLayout" => parent_part(pkg, path, "sldLayout").is_none_or(|(mp, _)| layout_remaps_master_artwork(pkg, path, &mp)),
        "sld" => parent_part(pkg, path, "sld").and_then(|(lp, _)| parent_part(pkg, &lp, "sldLayout").map(|(mp, _)| (lp, mp))).is_none_or(|(lp, mp)| slide_remaps_ancestor_artwork(pkg, path, &lp, &mp)),
        "notes" => try_part_color_map(pkg, path).is_err(),
        _ => false,
    }
}

pub(crate) fn color_mapping_warning(path: &str) -> String {
    format!("Custom native color mapping in {path} is preserved in PPTX, but unmodeled color-map extensions or remapped ancestor artwork cannot be resolved in AISlide; preview colors and diagnostics may differ from PowerPoint.")
}

pub(crate) fn synthesized_bg(pkg: &Package, path: &str) -> Option<String> {
    let d = doc(pkg, path)?;
    if bg_node(d.root_element()).is_some() || child(d.root_element(), P, "clrMapOvr").and_then(|o| child(o, A, "overrideClrMapping")).is_none() { return None; }
    let (p1, e1) = parent_part(pkg, path, d.root_element().tag_name().name())?;
    let (cm, pm) = (part_color_map(pkg, path), part_color_map(pkg, &p1));
    if cm == pm { return None; }
    let anc: Vec<_> = std::iter::successors(Some((p1, e1)), |(p, e)| (*e == "sldLayout").then(|| parent_part(pkg, p, e))?).filter_map(|(p, e)| doc(pkg, &p).filter(|d| d.root_element().tag_name().name() == e)).collect();
    let src = anc.iter().map(roxmltree::Document::root_element).find(|r| bg_node(*r).is_some());
    let eval = |m: crate::design::ColorMap| src.and_then(|r| m.scope(|| background(r))).unwrap_or_else(|| format!("@{}", m.resolve("bg1")));
    (!src.is_some_and(has_non_solid_bg)).then(|| eval(cm)).filter(|cb| cb != &eval(pm))
}

fn shape_fill(node: Node<'_, '_>) -> String {
    if let Some(stop) = child(node, A, "gradFill").and_then(|node| child(node, A, "gsLst")).and_then(|node| child(node, A, "gs")) {
        if let Ok((color, _)) = crate::visual::read_color(stop) { return color; }
    }
    if child(node, A, "noFill").is_some() { "none".into() } else { color(node, &format!("@{}", crate::design::color_slot("bg1"))) }
}

pub(crate) fn placeholder(node: Node<'_, '_>) -> Option<Placeholder> {
    let value = node.children().find(|node| node.tag_name().namespace() == Some(P) && node.tag_name().name().starts_with("nv"))
        .and_then(|node| child(node, P, "nvPr")).and_then(|node| child(node, P, "ph"))?;
    let kind = match value.attribute("type").unwrap_or("body") { "title" | "ctrTitle" => PlaceholderKind::Title, "body" | "obj" => PlaceholderKind::Body, "subTitle" => PlaceholderKind::Subtitle, "ftr" => PlaceholderKind::Footer, "dt" => PlaceholderKind::Date, "sldNum" => PlaceholderKind::SlideNumber, _ => return None };
    Some(Placeholder { kind, index: number(value, "idx", 0.0) as u32 })
}

pub(crate) fn body_text(node: Node<'_, '_>) -> String {
    node.children().filter(|node| node.has_tag_name((A, "p"))).map(|paragraph| {
        paragraph.children().filter_map(|part| {
            if part.has_tag_name((A, "br")) { Some("\n".into()) }
            else if part.has_tag_name((A, "r")) || part.has_tag_name((A, "fld")) { Some(part.children().filter(|node| node.has_tag_name((A, "t"))).filter_map(|node| node.text()).collect::<String>()) }
            else { None }
        }).collect::<String>()
    }).collect::<Vec<_>>().join("\n")
}

pub(crate) fn relations_path(part: &str) -> String { part.rsplit_once('/').map_or_else(|| format!("_rels/{part}.rels"), |(folder, name)| format!("{folder}/_rels/{name}.rels")) }

fn hyperlink(package: &Package, part: &str, id: &str) -> Result<Option<String>> {
    let document = parse(package.text(&relations_path(part))?)?;
    let target = document.root_element().children().find(|node| node.has_tag_name((REL, "Relationship")) && node.attribute("Id") == Some(id)
        && node.attribute("Type") == Some(format!("{R}/hyperlink").as_str()) && node.attribute("TargetMode") == Some("External"))
        .and_then(|node| node.attribute("Target"));
    if let Some(value) = target { crate::model::validate_hyperlink(value)?; }
    Ok(target.map(str::to_owned))
}

pub(crate) fn hyperlink_targets(package: &Package, part: &str) -> Result<BTreeMap<String, String>> {
    let path = relations_path(part);
    if !package.part_names().contains(path.as_str()) { return Ok(BTreeMap::new()); }
    let parsed = parse(package.text(&path)?)?;
    let mut targets = BTreeMap::new();
    for node in parsed.root_element().children().filter(|node| node.has_tag_name((REL, "Relationship")) && node.attribute("Type") == Some(format!("{R}/hyperlink").as_str()) && node.attribute("TargetMode") == Some("External")) {
        let id = node.attribute("Id").ok_or_else(|| Error::Invalid("native hyperlink relationship ID missing".into()))?;
        let target = node.attribute("Target").ok_or_else(|| Error::Invalid("native hyperlink relationship target missing".into()))?;
        if targets.insert(id.into(), target.into()).is_some() { return Err(Error::Invalid("duplicate native hyperlink relationship ID".into())); }
    }
    Ok(targets)
}

/// The style of a text that states it itself or has it from its layout, as every text does that AISlide wrote. `TextStyles::read` completes a
/// text that leaves more open.
pub(crate) fn text_format(package: &Package, part: &str, body: Node<'_, '_>, template: Option<&Element>) -> Result<crate::text_styles::Style> {
    let (mut size, mut shade, mut bold, mut format) = match template { Some(Element::Text { font_size, color, bold, format, .. }) => (*font_size, color.clone(), *bold, format.clone()), _ => (24.0, format!("@{}", crate::design::color_slot("tx1")), false, TextFormat::default()) };
    let inherited_style = crate::rich_text::RunStyle::frame(size, &shade, bold, &format);
    let inherited_format = format.clone(); format.paragraphs.clear();
    let list = child(body, A, "lstStyle").and_then(|node| child(node, A, "lvl1pPr"));
    let paragraph = child(body, A, "p").and_then(|node| child(node, A, "pPr"));
    for node in [list, paragraph].into_iter().flatten() {
        if let Some(alignment) = node.attribute("algn") { format.alignment = match alignment { "ctr" => TextAlign::Center, "r" => TextAlign::Right, "just" | "dist" => TextAlign::Justify, _ => TextAlign::Left }; }
        if child(node, A, "buNone").is_some() { format.bullet = Bullet::None; }
        if child(node, A, "buChar").is_some() { format.bullet = Bullet::Bullet; }
        if child(node, A, "buAutoNum").is_some() { format.bullet = Bullet::Numbered; }
    }
    if let Some(anchor) = child(body, A, "bodyPr").and_then(|node| node.attribute("anchor")) { format.vertical = match anchor { "ctr" => VerticalAlign::Middle, "b" => VerticalAlign::Bottom, _ => VerticalAlign::Top }; }
    if let Some(properties) = child(body, A, "bodyPr") {
        let mut padding = format.padding.clone().unwrap_or_default();
        let mut explicit = false;
        for (name, target) in [("lIns", &mut padding.left), ("rIns", &mut padding.right), ("tIns", &mut padding.top), ("bIns", &mut padding.bottom)] {
            if let Some(value) = properties.attribute(name) {
                *target = value.parse::<i64>().map_err(|_| Error::Unsupported("native text padding is not a coordinate".into()))? as f64 / 9525.0;
                explicit = true;
            }
        }
        if explicit { format.padding = Some(padding); }
    }
    let first_paragraph = child(body, A, "p");
    let single_run = body.descendants().filter(|node| node.has_tag_name((A, "r")) || node.has_tag_name((A, "fld"))).count() == 1;
    let first_run = body.descendants().find(|node| node.has_tag_name((A, "rPr")));
    let paragraphs = read_rich_paragraphs(body, &inherited_style, &inherited_format);
    let uniform_runs = paragraphs.as_ref().ok().is_some_and(|paragraphs| {
        let mut runs = paragraphs.iter().flat_map(|paragraph| &paragraph.runs);
        runs.next().is_some_and(|first| runs.all(|run| run.style.same_frame_style(&first.style)))
    });
    let run = (single_run || uniform_runs).then_some(first_run).flatten();
    // The versions before left out a text whose first link has an address that the model cannot have, such as that of a file.
    let link_of = |id: &str| match hyperlink(package, part, id) { Err(_) if !crate::rich_text::earlier() => { reading::touch(); Ok(None) } found => found };
    for node in [run, first_paragraph.and_then(|node| child(node, A, "endParaRPr")), list.and_then(|node| child(node, A, "defRPr")), paragraph.and_then(|node| child(node, A, "defRPr"))].into_iter().flatten() {
        size = number(node, "sz", size * 75.0) / 75.0;
        shade = color(node, &shade);
        if let Some(value) = node.attribute("b") { bold = value == "1" || value == "true"; }
        if let Some(value) = node.attribute("i") { format.italic = value == "1" || value == "true"; }
        if let Some(value) = node.attribute("u") { format.underline = value != "none"; }
        if let Some(family) = child(node, A, "latin").and_then(|node| node.attribute("typeface")) { format.font_family = Some(match family { "+mj-lt" => "@major", "+mn-lt" => "@minor", value => value }.into()); }
        if let Some(id) = child(node, A, "hlinkClick").and_then(|node| node.attribute((R, "id"))) { format.hyperlink = link_of(id)?; }
    }
    if let Some(id) = first_run.and_then(|node| child(node, A, "hlinkClick")).and_then(|node| node.attribute((R, "id"))) {
        format.hyperlink = link_of(id)?;
    }
    // The versions before took the first link in a text for that of the whole text, and one without a link had that of its layout.
    if !crate::rich_text::earlier() {
        let link = whole_link(package, part, body);
        if link != format.hyperlink { reading::touch(); format.hyperlink = link; }
    }
    format.inherit_layout = false;
    if let Ok(paragraphs) = paragraphs {
        let frame = crate::rich_text::RunStyle::frame(size, &shade, bold, &format);
        let indents = || crate::rich_text::paragraph_indents(&Default::default(), &format, size);
        let complex = |(margin, indent): (i32, i32)| !(8.0..=120.0).contains(&size) || paragraphs.iter().any(|paragraph| {
            paragraph.runs.len() != 1 || paragraph.runs.iter().any(|run| run.style != frame || run.field.is_some())
                || paragraph.alignment.is_some_and(|alignment| alignment != format.alignment)
                || paragraph.bullet.is_some_and(|bullet| bullet != format.bullet)
                || paragraph.level.is_some() || paragraph.number_start.is_some() || !paragraph.tabs.is_empty()
                || paragraph.numbering.as_deref().is_some_and(|value| value != "arabicPeriod")
                || paragraph.bullet_character.as_deref().is_some_and(|value| value != "\u{2022}") || paragraph.bullet_color.is_some()
                || paragraph.margin_left.is_some_and(|value| value != margin)
                || paragraph.indent.is_some_and(|value| value != indent)
                || paragraph.line_spacing.is_some_and(|value| value != crate::rich_text::OPEN)
                || paragraph.space_before.is_some() || paragraph.space_after.is_some()
        });
        let listed = complex(indents());
        // The versions before gave a number less room.
        if !crate::rich_text::earlier() && listed != { let _earlier = crate::rich_text::Earlier::begin(); complex(indents()) } { reading::touch(); }
        if listed {
            format.paragraphs = paragraphs;
            if !(8.0..=120.0).contains(&size) { size = inherited_style.font_size.unwrap_or(24.0).clamp(8.0, 120.0); }
        }
    }
    Ok((size, shade, bold, format))
}

/// The link that all words of a text have. The model does not have one that only some of them have, and the file keeps it.
fn whole_link(package: &Package, part: &str, body: Node<'_, '_>) -> Option<String> {
    let runs = || body.descendants().filter(|node| node.has_tag_name((A, "r")) || node.has_tag_name((A, "fld")));
    let words = |run: &Node<'_, '_>| run.children().any(|node| node.has_tag_name((A, "t")) && node.text().is_some_and(|text| !text.is_empty()));
    let empty = !runs().any(|run| words(&run));
    let mut found: Option<(&str, String)> = None;
    for run in runs().filter(|run| empty || words(run)) {
        let id = child(run, A, "rPr").and_then(|node| child(node, A, "hlinkClick")).and_then(|node| node.attribute((R, "id")))?;
        if found.as_ref().is_some_and(|(known, _)| *known == id) { continue; }
        // A link that the model has no address for is only another link: it hides no text.
        let target = hyperlink(package, part, id).ok().flatten()?;
        if found.as_ref().is_some_and(|(_, known)| *known != target) { return None; }
        found = Some((id, target));
    }
    found.map(|(_, target)| target)
}

fn rich_number<T: std::str::FromStr>(node: Node<'_, '_>, name: &str) -> Result<Option<T>> {
    node.attribute(name).map(|value| value.parse().map_err(|_| Error::Unsupported(format!("unrepresentable text {name}")))).transpose()
}

fn rich_run_style(node: Node<'_, '_>, style: &mut crate::rich_text::RunStyle) -> Result<()> {
    for (name, target) in [("b", &mut style.bold), ("i", &mut style.italic)] {
        if let Some(value) = node.attribute(name) { *target = Some(match value { "1" | "true" => true, "0" | "false" => false, _ => return Err(Error::Unsupported("native text boolean".into())) }); }
    }
    if let Some(value) = node.attribute("u") { style.underline = Some(match value { "sng" => true, "none" => false, _ => return Err(Error::Unsupported("native underline variant".into())) }); }
    if let Some(size) = rich_number::<u32>(node, "sz")? { style.font_size = Some(size as f64 / 75.0); }
    if let Some(baseline) = rich_number(node, "baseline")? { style.baseline = Some(baseline); }
    if let Some(language) = node.attribute("lang") { style.language = Some(language.into()); }
    if let Some(language) = node.attribute("altLang") { style.alternative_language = Some(language.into()); }
    if child(node, A, "solidFill").is_some() { style.color = Some(color(node, &format!("@{}", crate::design::color_slot("tx1")))); }
    if let Some(highlight) = child(node, A, "highlight") {
        style.highlight = Some(if let Some(paint) = crate::native_color::read(highlight) { paint.value() }
            else if let Some(rgb) = child(highlight, A, "srgbClr").and_then(|node| node.attribute("val")) { rgb.into() }
            else if let Some(slot) = child(highlight, A, "schemeClr").and_then(|node| node.attribute("val")) { format!("@{}", crate::design::color_slot(slot)) }
            else { return Err(Error::Unsupported("native highlight color".into())); });
    }
    if let Some(family) = child(node, A, "latin").and_then(|node| node.attribute("typeface")) { style.font_family = Some(match family { "+mj-lt" => "@major", "+mn-lt" => "@minor", value => value }.into()); }
    style.validate()
}

/// A theme or RGB color without a tint, a shade or another change.
fn plain_color(node: Node<'_, '_>) -> Option<String> {
    let color = node.children().find(|node| node.is_element()).filter(|color| !color.children().any(|child| child.is_element()))?;
    match color.tag_name().name() {
        "srgbClr" => color.attribute("val").map(str::to_owned),
        "schemeClr" => color.attribute("val").map(crate::design::color_slot).filter(|slot| crate::design::COLOR_KEYS.contains(slot)).map(|slot| format!("@{slot}")),
        _ => None,
    }
}

fn rich_spacing(node: Node<'_, '_>) -> Result<crate::rich_text::Spacing> {
    use crate::rich_text::Spacing;
    if let Some(value) = child(node, A, "spcPct").and_then(|node| node.attribute("val")) { return value.parse().map(Spacing::Percent).map_err(|_| Error::Unsupported("native percentage spacing".into())); }
    if let Some(value) = child(node, A, "spcPts").and_then(|node| node.attribute("val")) { return value.parse().map(Spacing::Points).map_err(|_| Error::Unsupported("native point spacing".into())); }
    Err(Error::Unsupported("native paragraph spacing".into()))
}

fn rich_paragraph_style(node: Node<'_, '_>, paragraph: &mut crate::rich_text::RichParagraph) -> Result<()> {
    use crate::rich_text::{TabAlign, TabStop};
    if let Some(value) = node.attribute("algn") { paragraph.alignment = Some(match value { "l" => TextAlign::Left, "ctr" => TextAlign::Center, "r" => TextAlign::Right, "just" => TextAlign::Justify, _ => return Err(Error::Unsupported("native paragraph alignment".into())) }); }
    if let Some(level) = rich_number(node, "lvl")? { paragraph.level = Some(level); }
    if let Some(margin) = rich_number(node, "marL")? { paragraph.margin_left = Some(margin); }
    if let Some(indent) = rich_number(node, "indent")? { paragraph.indent = Some(indent); }
    for (tag, target) in [("lnSpc", &mut paragraph.line_spacing), ("spcBef", &mut paragraph.space_before), ("spcAft", &mut paragraph.space_after)] { if let Some(node) = child(node, A, tag) { *target = Some(rich_spacing(node)?); } }
    // A color with a change of its own, or one that says to follow the text, stays in the file without a value here. The versions before knew no
    // color of a bullet.
    if let Some(shade) = ["buClr", "buClrTx"].into_iter().find_map(|tag| child(node, A, tag)).filter(|_| !crate::rich_text::earlier()) { reading::touch(); paragraph.bullet_color = plain_color(shade); }
    if child(node, A, "buNone").is_some() { paragraph.bullet = Some(Bullet::None); paragraph.bullet_character = None; paragraph.numbering = None; paragraph.number_start = None; }
    if let Some(bullet) = child(node, A, "buChar") { paragraph.bullet = Some(Bullet::Bullet); paragraph.bullet_character = bullet.attribute("char").map(str::to_owned); paragraph.numbering = None; paragraph.number_start = None; }
    if let Some(numbering) = child(node, A, "buAutoNum") { paragraph.bullet = Some(Bullet::Numbered); paragraph.bullet_character = None; paragraph.numbering = numbering.attribute("type").map(str::to_owned); paragraph.number_start = rich_number(numbering, "startAt")?; }
    if let Some(tabs) = child(node, A, "tabLst") {
        paragraph.tabs.clear();
        for tab in tabs.children().filter(|node| node.has_tag_name((A, "tab"))) {
            paragraph.tabs.push(TabStop { position: rich_number(tab, "pos")?.ok_or_else(|| Error::Unsupported("native tab position".into()))?, alignment: match tab.attribute("algn").unwrap_or("l") { "l" => TabAlign::Left, "ctr" => TabAlign::Center, "r" => TabAlign::Right, "dec" => TabAlign::Decimal, _ => return Err(Error::Unsupported("native tab alignment".into())) } });
        }
    }
    Ok(())
}

pub(crate) fn read_rich_paragraphs(body: Node<'_, '_>, inherited_style: &crate::rich_text::RunStyle, inherited_format: &TextFormat) -> Result<Vec<crate::rich_text::RichParagraph>> {
    read_rich_paragraphs_with_limit(body, inherited_style, inherited_format, 4000)
}

pub(crate) fn read_rich_paragraphs_with_limit(body: Node<'_, '_>, inherited_style: &crate::rich_text::RunStyle, inherited_format: &TextFormat, limit: usize) -> Result<Vec<crate::rich_text::RichParagraph>> {
    use crate::rich_text::{RichParagraph, RichRun};
    if body.descendants().any(|node| node.has_tag_name((A, "br"))) { return Err(Error::Unsupported("soft breaks are preserved as native XML".into())); }
    let mut result = Vec::new();
    for paragraph in body.children().filter(|node| node.has_tag_name((A, "p"))) {
        let properties = child(paragraph, A, "pPr");
        let level = properties.and_then(|node| node.attribute("lvl")).unwrap_or("0").parse::<u8>().map_err(|_| Error::Unsupported("native paragraph level".into()))?;
        if level > 8 { return Err(Error::Unsupported("native paragraph level".into())); }
        let list_name = format!("lvl{}pPr", level + 1);
        let list = child(body, A, "lstStyle").and_then(|node| child(node, A, &list_name));
        let mut value = RichParagraph { alignment: Some(inherited_format.alignment), bullet: Some(inherited_format.bullet), ..Default::default() };
        let mut style = inherited_style.clone();
        for properties in [list, properties].into_iter().flatten() {
            rich_paragraph_style(properties, &mut value)?;
            if let Some(default) = child(properties, A, "defRPr") { rich_run_style(default, &mut style)?; }
        }
        for run in paragraph.children().filter(|node| node.has_tag_name((A, "r")) || node.has_tag_name((A, "fld"))) {
            let mut resolved = style.clone();
            if let Some(properties) = child(run, A, "rPr") { rich_run_style(properties, &mut resolved)?; }
            let text = run.children().filter(|node| node.has_tag_name((A, "t"))).filter_map(|node| node.text()).collect();
            value.runs.push(RichRun { text, style: resolved, field: crate::fields::read_field(run)? });
        }
        if value.runs.is_empty() {
            if let Some(end) = child(paragraph, A, "endParaRPr") { rich_run_style(end, &mut style)?; }
            value.runs.push(RichRun { text: String::new(), style, field: None });
        }
        result.push(value);
    }
    crate::rich_text::validate_paragraphs_with_limit(&result, limit)?;
    Ok(result)
}

pub(crate) fn names(tree: Node<'_, '_>, aliases: Option<&crate::provenance::Identity>) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new(); let mut used = BTreeSet::new();
    for node in tree.descendants().filter(|node| is_shape(*node) && !crate::interactive::office::in_playback_choice(*node)) {
        let props = properties(node).ok_or_else(|| Error::Unsupported("native shape has no identity".into()))?;
        let numeric = props.attribute("id").ok_or_else(|| Error::Invalid("native shape ID missing".into()))?;
        // Another form of an object that is known already.
        if result.contains_key(numeric) && in_later_form(node) { continue; }
        let name = aliases.and_then(|entry| entry.objects.get(numeric)).map(String::as_str).or_else(|| props.attribute("name")).filter(|name| !name.is_empty() && name.chars().count() <= 80).unwrap_or("");
        let mut id = if name.is_empty() { format!("shape-{numeric}") } else { name.to_owned() };
        if used.contains(&id) { id = format!("shape-{numeric}"); }
        if !used.insert(id.clone()) || result.insert(numeric.into(), id).is_some() { return Err(Error::Invalid("duplicate native shape identity".into())); }
    }
    Ok(result)
}

fn read_chart(package: &Package, part: &str, node: Node<'_, '_>, id: String, bounds: [f64; 4]) -> Result<Element> {
    let extended = node.descendants().any(|node| node.has_tag_name((crate::chart_extended::NS, "chart")));
    let namespace = if extended { crate::chart_extended::NS } else { C };
    let relationship = node.descendants().find(|node| node.has_tag_name((namespace, "chart"))).and_then(|node| node.attribute((R, "id"))).ok_or_else(|| Error::Unsupported("chart reference missing".into()))?;
    let targets = relationship_targets(package, part, if extended { "chartEx" } else { "chart" })?;
    let path = targets.get(relationship).ok_or_else(|| Error::Invalid("chart target missing".into()))?;
    let document = parse(package.text(path)?)?;
    let (kind, categories, series, mut options) = crate::charts::read(&document, color)?;
    crate::chart_style::say_order(kind, &mut options);
    let [x, y, width, height] = bounds;
    Ok(Element::Chart { id, x, y, width, height, kind, categories, series, options })
}

#[allow(clippy::too_many_arguments)]
fn read_element(package: &Package, part: &str, node: Node<'_, '_>, scale: (f64, f64), ids: &BTreeMap<String, String>, templates: &[Element], depth: usize, theme: &Theme, styles: Option<&TextStyles>, page: Option<(u32, u32)>) -> Result<Element> {
    // What the shape has from its theme. The first reading does not know it.
    let mut look = styles.and_then(|styles| styles.look(package, part, node));
    let mut element = read_element_base(package, part, node, scale, ids, templates, depth, theme, styles, page, look.as_mut())?;
    let mut visual = crate::visual::read(node, &element, look.as_ref())?;
    if let Some(look) = &look { dress(&mut element, visual.get_or_insert_with(Default::default), look); }
    if let Some(styles) = styles.filter(|_| transform(node).is_none()) { turn(&element, &mut visual, styles.spot(package, part, node)); }
    if matches!(element, Element::Shape { .. }) {
        // A shape has its turn in a field of its own.
        if let Some(style) = &mut visual { style.rotation = None; }
        let proportions = crate::visual::read_proportions(node);
        if !proportions.is_empty() { reading::touch(); visual.get_or_insert_with(Default::default).adjustments = proportions; }
    }
    if visual.as_ref() == Some(&crate::visual::VisualStyle::default()) { visual = None; }
    if let (Some(styles), Some(look)) = (styles, &look) { styles.looks.lose(part, look.losses(node)); }
    if let Some(target) = element.visual_mut() { *target = visual; }
    if styles.is_some() { fit_picture(&mut element); }
    // A text with a shadow of its own, or one that is hidden, does not follow the layout as a whole. Neither does one without the shadow or the rotation that
    // the placeholder of the layout has. The first reading knew nothing of that, and leaves the text with the shadow in the file.
    if let (Some(_), Element::Text { format, visual, .. }) = (styles, &mut element) {
        if format.inherit_layout && (visual.is_some() || !templates.iter().any(|entry| matches!(entry, Element::Text { format: other, visual: None, .. } if other.placeholder == format.placeholder))) { reading::touch(); format.inherit_layout = false; }
    }
    // bodyPr insets are relative to the preset text rectangle; the model stores frame-relative padding.
    // A tiny shape whose insets already fill its text rectangle keeps the raw insets so it stays editable.
    let converted = |element: &Element| match element { Element::Shape { format: TextFormat { padding: Some(insets), .. }, width, height, .. } => crate::model::frame_text_padding(element, insets).filter(|padding| padding.validate(*width, *height).is_ok()), _ => None };
    let padding = converted(&element);
    // The versions before knew the text areas of few presets.
    if styles.is_some() && padding != { let _first = reading::OfFirst::begin(); converted(&element) } { reading::touch(); }
    if let (Some(padding), Element::Shape { format, .. }) = (padding, &mut element) { format.padding = Some(padding); }
    Ok(element)
}

/// A crop below zero leaves a part of the frame of a picture empty, as PowerPoint writes it for a picture that is to fit into its frame. The
/// model has no such crop, so the picture gets the frame that it fills.
fn fit_picture(element: &mut Element) {
    let Element::Picture { x, y, width, height, crop, visual, .. } = element else { return };
    let mut empty = [crop.left, crop.top, crop.right, crop.bottom].map(|side| (-side).max(0.0));
    let (across, down) = (1.0 - crop.left - crop.right, 1.0 - crop.top - crop.bottom);
    if empty == [0.0; 4] || ![across, down].into_iter().all(|side| side.is_finite() && side > 0.0) { return; }
    reading::touch();
    for side in [&mut crop.left, &mut crop.top, &mut crop.right, &mut crop.bottom] { *side = side.max(0.0); }
    let style = visual.as_ref();
    // The left side of a flipped picture stands on the right, and a turned one is turned around the middle of its frame.
    if style.is_some_and(|style| style.flip_h) { empty.swap(0, 2); }
    if style.is_some_and(|style| style.flip_v) { empty.swap(1, 3); }
    let [left, top, right, bottom] = [empty[0] / across * *width, empty[1] / down * *height, empty[2] / across * *width, empty[3] / down * *height];
    let (sine, cosine) = crate::model::direction(style.and_then(|style| style.rotation).unwrap_or(0.0));
    let (aside, below) = ((left - right) / 2.0, (top - bottom) / 2.0);
    let middle = [*x + *width / 2.0 + aside * cosine - below * sine, *y + *height / 2.0 + aside * sine + below * cosine];
    *width -= left + right; *height -= top + bottom;
    *x = middle[0] - *width / 2.0; *y = middle[1] - *height / 2.0;
}

/// Whether the model has this outline of a shape.
fn known_outline(preset: &str) -> bool { crate::objects::SHAPES.iter().any(|(id, _)| *id == preset) || matches!(preset, "can" | "cloud") }

/// The outline of the model that covers nearly the same as one that it does not have. A brace, a ring or a curved arrow has none, but may have a
/// path of its own (`preset_path`).
pub(crate) fn nearest_outline(preset: &str) -> Option<&'static str> {
    Some(match preset {
        "round1Rect" | "round2SameRect" | "round2DiagRect" | "snipRoundRect" | "plaque" | "flowChartAlternateProcess" | "flowChartDelay" | "flowChartDisplay" | "flowChartOnlineStorage" | "flowChartMagneticDrum" => "roundRect",
        "snip1Rect" | "snip2SameRect" | "snip2DiagRect" | "foldedCorner" | "bevel" | "cube" | "flowChartPunchedCard" | "flowChartPunchedTape" | "flowChartManualInput" | "flowChartManualOperation" | "flowChartOffpageConnector"
            | "verticalScroll" | "horizontalScroll" | "wave" | "doubleWave" | "ribbon" | "ribbon2" | "ellipseRibbon" | "ellipseRibbon2" | "leftRightRibbon"
            | "leftArrowCallout" | "rightArrowCallout" | "upArrowCallout" | "downArrowCallout" | "leftRightArrowCallout" | "upDownArrowCallout" | "quadArrowCallout"
            | "callout1" | "callout2" | "callout3" | "accentCallout1" | "accentCallout2" | "accentCallout3" | "borderCallout1" | "borderCallout2" | "borderCallout3"
            | "accentBorderCallout1" | "accentBorderCallout2" | "accentBorderCallout3" => "rect",
        "flowChartMultidocument" => "flowChartDocument", "flowChartOr" | "flowChartSummingJunction" | "flowChartMagneticTape" | "smileyFace" | "teardrop" | "gear6" | "gear9" => "ellipse",
        "flowChartMagneticDisk" => "can", "nonIsoscelesTrapezoid" => "trapezoid", "flowChartPreparation" => "hexagon", "flowChartExtract" => "triangle", "flowChartSort" => "diamond",
        "dodecagon" => "decagon", "star7" => "star6", "star10" => "star8", "star16" | "star24" | "star32" | "irregularSeal1" | "irregularSeal2" => "star12",
        "stripedRightArrow" | "notchedRightArrow" => "rightArrow", "mathPlus" => "plus", "cloudCallout" => "cloud",
        _ => return preset.starts_with("actionButton").then_some("rect"),
    })
}

fn is_text_box(node: Node<'_, '_>) -> bool { child(node, P, "nvSpPr").and_then(|node| child(node, P, "cNvSpPr")).and_then(|node| node.attribute("txBox")) == Some("1") }

/// The outline that the deck has for a shape with this one. A text box is a rectangle where nothing else is near.
fn shown_outline(preset: &str, tx_box: bool) -> Option<&str> { if known_outline(preset) { Some(preset) } else { nearest_outline(preset).or(tx_box.then_some("rect")) } }

fn has_text(node: Node<'_, '_>) -> bool { child(node, P, "txBody").is_some_and(|body| !body_text(body).trim().is_empty()) }

/// Whether a node is a line. That is a connector, and in the second reading also a shape without a text that has the outline of one: the lines of
/// a presentation in the format before PowerPoint 2007 are shapes when it is saved as PPTX.
pub(crate) fn is_line(node: Node<'_, '_>) -> bool {
    node.has_tag_name((P, "cxnSp")) || node.has_tag_name((P, "sp"))
        && child(node, P, "spPr").and_then(|node| child(node, A, "prstGeom")).and_then(|node| node.attribute("prst")).is_some_and(|preset| matches!(preset, "line" | "straightConnector1") || preset.starts_with("bentConnector") || preset.starts_with("curvedConnector"))
        && !is_placeholder(node) && !has_text(node)
}

/// Whether the deck has only the text of a shape, because no outline of the model is near to that of the shape.
pub(crate) fn text_alone(node: Node<'_, '_>) -> bool {
    node.has_tag_name((P, "sp")) && !is_placeholder(node) && has_text(node)
        && child(node, P, "spPr").and_then(|node| child(node, A, "prstGeom")).is_some_and(|geometry| shown_outline(geometry.attribute("prst").unwrap_or("rect"), is_text_box(node)).is_none())
}

/// Whether the deck shows another outline than a shape, a picture or a connector of the file has, or the same one in other proportions.
/// `filled` tells that the shape has both a fill and a line.
pub(crate) fn outline_lost(node: Node<'_, '_>, filled: bool) -> bool {
    let Some(properties) = child(node, P, "spPr") else { return false };
    if let Some(geometry) = child(properties, A, "custGeom") {
        // A freeform has no text in the model, and the straight line that closes a filled one is not there in the file.
        return node.has_tag_name((P, "pic")) || node.has_tag_name((P, "sp")) && (has_text(node) || filled && crate::vector::is_open(geometry)) && !matches!(crate::vector::read_connection_geometry(geometry), Ok(Some(_)));
    }
    let Some(geometry) = child(properties, A, "prstGeom") else { return false };
    let preset = geometry.attribute("prst").unwrap_or("rect");
    let adjusted = child(geometry, A, "avLst").is_some_and(|list| list.children().any(|node| node.is_element()));
    if is_line(node) { return elbow(preset) != preset; }
    if node.has_tag_name((P, "pic")) { return preset != "rect" && (!matches!(preset, "ellipse" | "roundRect" | "diamond" | "hexagon") || adjusted && !crate::visual::keeps_proportions(geometry)); }
    // The path of a preset is its own. The line around the fill of an open one is closed here.
    if !has_text(node) && crate::preset_path::read(properties, [1.0, 1.0], filled).is_some() { return filled && crate::preset_path::is_open(geometry) || crate::preset_path::is_shaded(geometry); }
    !known_outline(preset) || adjusted && !matches!(preset, "rect" | "roundRect" | "chevron" | "triangle") && crate::visual::read_proportions(node).is_empty()
}

/// The elbow that runs between the same points as a curved connector.
fn elbow(preset: &str) -> &str { match preset { "curvedConnector2" => "bentConnector2", "curvedConnector3" => "bentConnector3", "curvedConnector4" => "bentConnector4", _ => preset } }

/// The parts of a look that have no field of their own in an element.
fn dress(element: &mut Element, visual: &mut crate::visual::VisualStyle, look: &Look) {
    match element {
        Element::Rect { .. } | Element::Polygon { .. } | Element::Shape { .. } => { visual.opacity = look.surface.opacity; visual.gradient = look.surface.gradient.clone(); }
        // The effects of a box that is not drawn would fall to its text.
        Element::Text { .. } if look.boxed => {
            if look.surface.visible() || visual.shadow.is_some() || visual.glow.is_some() || visual.soft_edge.is_some() || visual.reflection.is_some() { reading::touch(); }
            visual.shadow = None; visual.glow = None; visual.soft_edge = None; visual.reflection = None;
        }
        // The first reading gives a picture and a text the opacity of a fill behind them.
        _ => if look.surface.visible() { reading::touch(); }
    }
}

/// Turns a placeholder as the layout or the master turns it, where it takes its place from there. A flip does not mirror a text: one from side
/// to side does not show, and one from top to bottom turns the text upside down (Apache POI, `DrawTextShape`).
pub(crate) fn turn(element: &Element, visual: &mut Option<crate::visual::VisualStyle>, spot: Option<crate::text_styles::Spot>) {
    let Some(spot) = spot.filter(|spot| spot.rotation != 0 || spot.flip_h || spot.flip_v) else { return };
    let text = matches!(element, Element::Text { .. });
    let angle = spot.rotation as f64 / 60_000.0 + if text && spot.flip_v { 180.0 } else { 0.0 };
    if text && angle == 0.0 { return; }
    reading::touch();
    let visual = visual.get_or_insert_with(Default::default);
    visual.rotation = Some(if text && spot.flip_v { angle % 360.0 } else { angle }).filter(|angle| *angle != 0.0);
    (visual.flip_h, visual.flip_v) = if text { (false, false) } else { (spot.flip_h, spot.flip_v) };
}

/// Whether a shape is a placeholder of any kind. The model does not have all of them.
pub(crate) fn is_placeholder(node: Node<'_, '_>) -> bool { node.children().filter(|node| node.tag_name().namespace() == Some(P) && node.tag_name().name().starts_with("nv")).filter_map(|node| child(node, P, "nvPr")).any(|node| child(node, P, "ph").is_some()) }

/// Whether a shape is an empty place for a picture.
pub(crate) fn holds_picture(node: Node<'_, '_>) -> bool {
    node.has_tag_name((P, "sp")) && child(node, P, "nvSpPr").and_then(|node| child(node, P, "nvPr")).and_then(|node| child(node, P, "ph")).is_some_and(|node| node.attribute("type") == Some("pic"))
        && child(node, P, "txBody").is_none_or(|body| body_text(body).trim().is_empty())
}

#[allow(clippy::too_many_arguments)]
fn read_element_base(package: &Package, part: &str, node: Node<'_, '_>, scale: (f64, f64), ids: &BTreeMap<String, String>, templates: &[Element], depth: usize, theme: &Theme, styles: Option<&TextStyles>, page: Option<(u32, u32)>, look: Option<&mut Look>) -> Result<Element> {
    if depth > 8 { return Err(Error::Limit("group nesting > 8".into())); }
    let numeric = properties(node).and_then(|node| node.attribute("id")).ok_or_else(|| Error::Invalid("shape identity".into()))?;
    let id = ids.get(numeric).ok_or_else(|| Error::Invalid("shape identity map".into()))?.clone();
    let slide = node.document().root_element().has_tag_name((P, "sld"));
    // The place that a design of AISlide has for a picture. Those of other templates are left to the file.
    let place_of_picture = !slide && id == crate::preset_stages::PRESET_PICTURE && holds_picture(node);
    let mut ph = if place_of_picture { Some(Placeholder { kind: PlaceholderKind::Picture, index: crate::preset_stages::PICTURE }) } else { placeholder(node) };
    if styles.is_some() {
        // A slide can have several placeholders with one of the great indices that stand for no placeholder of the layout. The sample text of a layout or a
        // master is on no slide, and the model could not tell it from a text that is.
        if ph.as_ref().is_some_and(|ph| ph.index > 255) {
            reading::touch();
            if !slide { return Err(Error::Unsupported("a placeholder with an index above 255".into())); }
            ph = None;
        }
        // The model has no element for the empty place of a picture, a table or a chart. It shows in an editor alone.
        if node.has_tag_name((P, "sp")) && !place_of_picture && placeholder(node).is_none() && is_placeholder(node) && (!slide || child(node, P, "txBody").is_none_or(|body| body_text(body).trim().is_empty())) {
            reading::touch();
            return Err(Error::Unsupported("the empty place of a picture, a table, a chart or another object".into()));
        }
    }
    let template = ph.as_ref().and_then(|ph| templates.iter().find(|element| matches!(element, Element::Text { format, .. } if format.placeholder.as_ref() == Some(ph))));
    let fallback = template.map(|element| { let (_, x, y, width, height) = element.bounds(); [x, y, width, height] }).or_else(|| {
        let spot = styles?.spot(package, part, node)?;
        reading::touch();
        Some(place(&spot, scale))
    });
    let xfrm = transform(node);
    if node.has_tag_name((P, "graphicFrame")) && xfrm.is_some_and(|transform| number(transform, "rot", 0.0) != 0.0 || matches!(transform.attribute("flipH"), Some("1" | "true"))) { return Err(Error::Unsupported("flipped or rotated native frame".into())); }
    let bounds = frame_bounds(node, scale, fallback, styles.is_some())?;
    let bounds = if depth > 0 && styles.is_some() { stretched(bounds, xfrm.map_or(0.0, |node| number(node, "rot", 0.0) / 60000.0), scale) } else { bounds };
    let [x, y, width, height] = bounds;
    if node.has_tag_name((P, "grpSp")) {
        let transform = xfrm.ok_or_else(|| Error::Unsupported("group transform".into()))?;
        let offset = child(transform, A, "chOff").ok_or_else(|| Error::Unsupported("group child origin".into()))?;
        let origin_x = frame_coordinate(offset, "x")? / 9525.0; let origin_y = frame_coordinate(offset, "y")? / 9525.0;
        if !origin_x.is_finite() || !origin_y.is_finite() || origin_x.abs() > 1e6 || origin_y.abs() > 1e6 { return Err(Error::Unsupported("group child origin exceeds supported range".into())); }
        let extent = child(transform, A, "chExt").ok_or_else(|| Error::Unsupported("group child extent".into()))?;
        let inside = [frame_coordinate(extent, "cx")?, frame_coordinate(extent, "cy")?];
        let known = styles.map_or(0, |styles| styles.left_out.borrow().len());
        let group = |[view_width, view_height]: [f64; 2], units: (f64, f64), origin: [f64; 2]| -> Result<Element> {
            let (mut children, mut problem) = (Vec::new(), None);
            for node in within(node) {
                let read = if is_shape(node) { read_element(package, part, node, units, ids, &[], depth + 1, theme, styles, None) } else { Err(Error::Unsupported(stranger(node))) };
                match (read, styles) {
                    (Ok(element), _) => children.push(element),
                    // The second reading shows the rest of the group and says what is missing. The first one leaves the group out as a whole.
                    (Err(error), Some(styles)) => {
                        let error = crate::model::reword(error, |message| format!("element {}: {message}", named(node, |numeric| ids.get(numeric).map(String::as_str))));
                        styles.left_out.borrow_mut().push(error.to_string());
                        if is_shape(node) { reading::touch(); }
                        problem.get_or_insert(error);
                    }
                    (Err(error), None) if is_shape(node) => return Err(error),
                    (Err(_), None) => {}
                }
            }
            if let Some(error) = problem.filter(|_| children.is_empty()) { return Err(error); }
            for element in &mut children { let (x, y, _, _) = place_of(element); *x -= origin[0]; *y -= origin[1]; }
            Ok(Element::Group { visual: None, id: id.clone(), x, y, width, height, view_width, view_height, children })
        };
        let as_stated = || group([inside[0] / 9525.0, inside[1] / 9525.0], (1.0 / 9525.0, 1.0 / 9525.0), [origin_x, origin_y]);
        let result = match styles.filter(|styles| !styles.keeps_views()).zip(units_of_frame([width, height], inside)) {
            None => as_stated(),
            Some((styles, units)) => {
                reading::touch();
                group([width, height], units, [origin_x * 9525.0 * units.0, origin_y * 9525.0 * units.1]).and_then(|own| {
                    let beyond = outside(&own);
                    if beyond == Some(0) { return Ok(own); }
                    // The same objects are missing the other way.
                    let missing = styles.left_out.borrow().len();
                    styles.keep_views(true);
                    let stated = as_stated();
                    styles.keep_views(false);
                    styles.left_out.borrow_mut().truncate(missing);
                    // One that lies outside of the group either way is left out of it, and the others are no worse for that.
                    stated.map(|stated| if beyond.zip(outside(&stated)).is_some_and(|(own, stated)| own <= stated) { own } else { stated })
                })
            }
        };
        // A group of which nothing is shown is missing itself.
        if let (Err(_), Some(styles)) = (&result, styles) { styles.left_out.borrow_mut().truncate(known); }
        return result;
    }
    if node.has_tag_name((P, "pic")) {
        let fill = child(node, P, "blipFill").ok_or_else(|| Error::Unsupported("picture fill".into()))?;
        let reference = child(fill, A, "blip").and_then(|node| node.attribute((R, "embed"))).ok_or_else(|| Error::Unsupported("external or missing image".into()))?;
        let targets = relationship_targets(package, part, "image")?; let path = targets.get(reference).ok_or_else(|| Error::Invalid("image target missing".into()))?;
        let bytes = package.part(path)?;
        let mime_type = match image::guess_format(bytes) { Ok(image::ImageFormat::Png) => "image/png", Ok(image::ImageFormat::Jpeg) => "image/jpeg", _ => return Err(Error::Unsupported("non-raster picture".into())) }.into();
        let crop = read_crop(fill);
        return Ok(Element::Picture { visual: None, svg: crate::vector::read_svg(package, part, node)?, id, x, y, width, height, base64: STANDARD.encode(bytes), mime_type, alt: properties(node).and_then(|node| node.attribute("descr")).unwrap_or("").into(), crop });
    }
    if node.has_tag_name((P, "cxnSp")) || styles.is_some() && is_line(node) {
        if node.has_tag_name((P, "sp")) { reading::touch(); }
        let properties = child(node, P, "spPr").ok_or_else(|| Error::Unsupported("connector properties".into()))?;
        let line = child(properties, A, "ln");
        let stroke = look.as_deref().map(connector_stroke).transpose()?;
        let flip_h = matches!(xfrm.and_then(|node| node.attribute("flipH")), Some("1" | "true"));
        let flip_v = matches!(xfrm.and_then(|node| node.attribute("flipV")), Some("1" | "true"));
        let angle = xfrm.filter(|_| styles.is_some()).map_or(0.0, |node| (number(node, "rot", 0.0) / 60000.0).rem_euclid(360.0));
        let connection = |name| node.descendants().find(|node| node.has_tag_name((A, name))).and_then(|node| Some(Connection { element_id: ids.get(node.attribute("id")?)?.clone(), site: number(node, "idx", 0.0) as u32 }));
        let custom = child(properties, A, "custGeom").is_some();
        let mut points = if let Some(geometry) = child(properties, A, "custGeom") {
            Some(custom_route_points(geometry)?)
        } else {
            let geometry = child(properties, A, "prstGeom").ok_or_else(|| Error::Unsupported("connector geometry".into()))?;
            let mut preset = geometry.attribute("prst").unwrap_or("");
            if styles.is_some() && elbow(preset) != preset { reading::touch(); preset = elbow(preset); }
            let allowed = match preset { "line" | "straightConnector1" | "bentConnector2" => 0, "bentConnector3" => 1, "bentConnector4" => 2, _ => return Err(Error::Unsupported("connector preset".into())) };
            let mut adjustments = BTreeMap::new();
            for guide in child(geometry, A, "avLst").into_iter().flat_map(|node| node.children()).filter(|node| node.is_element()) {
                let name = guide.attribute("name").unwrap_or("");
                let value = guide.attribute("fmla").and_then(|value| value.strip_prefix("val ")).and_then(|value| value.parse::<i64>().ok()).filter(|value| (0..=100000).contains(value));
                if !guide.has_tag_name((A, "gd")) || !["adj1", "adj2"][..allowed].contains(&name) || value.is_none() || adjustments.insert(name, value.unwrap_or_default() as f64 / 100000.0).is_some() { return Err(Error::Unsupported("connector adjustment formula".into())); }
            }
            // The plain line of the model has neither dashes nor a head at its start.
            let styled = stroke.as_ref().is_some_and(|stroke| stroke.dashed || stroke.start);
            if preset == "line" && styled { reading::touch(); }
            if preset == "line" && !flip_h && !styled && angle == 0.0 { None }
            else {
                let extent = xfrm.and_then(|node| child(node, A, "ext"));
                let right = if extent.is_some_and(|node| number(node, "cx", 0.0) == 0.0) { 0.0 } else { 1.0 };
                let bottom = if extent.is_some_and(|node| number(node, "cy", 0.0) == 0.0) { 0.0 } else { 1.0 };
                let horizontal = *adjustments.get("adj1").unwrap_or(&0.5) * right;
                let vertical = *adjustments.get("adj2").unwrap_or(&0.5) * bottom;
                Some(match preset {
                    "bentConnector2" => vec![[0.0, 0.0], [right, 0.0], [right, bottom]],
                    "bentConnector3" => vec![[0.0, 0.0], [horizontal, 0.0], [horizontal, bottom], [right, bottom]],
                    "bentConnector4" => vec![[0.0, 0.0], [horizontal, 0.0], [horizontal, vertical], [right, vertical], [right, bottom]],
                    _ => vec![[0.0, 0.0], [right, bottom]],
                })
            }
        };
        if let Some(points) = &mut points {
            if !custom { points.dedup(); }
            // An elbow without a width or a height is a straight line, as between two shapes at the same height.
            if styles.is_some() && !custom && points.len() > 2 && [0, 1].iter().any(|axis| points.iter().all(|point| point[*axis] == 0.0)) { reading::touch(); let last = points[points.len() - 1]; points.truncate(1); points.push(last); }
            for point in points { if flip_h { point[0] = ((1.0 - point[0]) * 1e6).round() / 1e6; } if flip_v { point[1] = ((1.0 - point[1]) * 1e6).round() / 1e6; } }
        }
        if custom {
            if let Some(extent) = xfrm.and_then(|node| child(node, A, "ext")) {
                for (axis, name) in [(0, "cx"), (1, "cy")] {
                    if number(extent, name, 0.0) == 0.0 { if let Some(points) = &mut points { for point in points { point[axis] = 0.0; } } }
                }
            }
        }
        let [x, y, width, height] = match &mut points { Some(points) if angle != 0.0 => turn_route(bounds, points, angle)?, _ => bounds };
        let mut routing = points.map(|points| crate::model::ConnectorRouting { points, custom, start_arrow: line.and_then(|node| child(node, A, "headEnd")).is_some_and(|node| node.attribute("type") == Some("triangle")), dashed: line.and_then(|node| child(node, A, "prstDash")).is_some_and(|node| node.attribute("val") == Some("dash")) });
        if let Some(stroke) = stroke {
            if let Some(routing) = &mut routing { routing.start_arrow = stroke.start; routing.dashed = stroke.dashed; }
            return Ok(Element::Connector { visual: None, id, x, y, width, height, color: stroke.color.clone().unwrap_or_default(), stroke_width: stroke.width, arrow: stroke.end, flip_v: routing.is_none() && flip_v, start: connection("stCxn"), end: connection("endCxn"), routing });
        }
        return Ok(Element::Connector { visual: None, id, x, y, width, height, color: line.map_or_else(|| "@dk2".into(), |node| color(node, "@dk2")), stroke_width: line.map_or(1.0, |node| number(node, "w", 9525.0) / 9525.0), arrow: line.and_then(|node| child(node, A, "tailEnd")).is_some_and(|node| node.attribute("type").is_some_and(|value| value != "none")), flip_v: routing.is_none() && flip_v, start: connection("stCxn"), end: connection("endCxn"), routing });
    }
    if node.has_tag_name((P, "graphicFrame")) {
        if node.descendants().any(|node| node.has_tag_name((crate::chart_extended::NS, "chart"))) { return read_chart(package, part, node, id, bounds); }
        if let Some(table) = node.descendants().find(|node| node.has_tag_name((A, "tbl"))) {
            let (rows, font_size, format) = crate::table_format::read_native(table, width, height, theme)?;
            // The deck is the same in both readings. What the file has for some words goes with them only in the second one.
            if let Some(styles) = styles.filter(|_| crate::table_origins::marked(table)) { styles.looks.differ(); }
            return Ok(Element::Table { id, x, y, width, height, rows, font_size, format });
        }
        return read_chart(package, part, node, id, bounds);
    }
    let properties = child(node, P, "spPr");
    let body = child(node, P, "txBody");
    if let Some(route) = connector_marker(node) {
        let properties = properties.ok_or_else(|| Error::Unsupported("connector properties".into()))?;
        let geometry = child(properties, A, "custGeom").filter(|_| body.is_none()).ok_or_else(|| Error::Unsupported("marked connector requires an open custom path without text".into()))?;
        let mut points = custom_route_points(geometry)?;
        let flip_h = matches!(xfrm.and_then(|node| node.attribute("flipH")), Some("1" | "true"));
        let flip_v = matches!(xfrm.and_then(|node| node.attribute("flipV")), Some("1" | "true"));
        for point in &mut points { if flip_h { point[0] = ((1.0 - point[0]) * 1e6).round() / 1e6; } if flip_v { point[1] = ((1.0 - point[1]) * 1e6).round() / 1e6; } }
        if let Some(extent) = xfrm.and_then(|node| child(node, A, "ext")) {
            for (axis, name) in [(0, "cx"), (1, "cy")] { if number(extent, name, 0.0) == 0.0 { for point in &mut points { point[axis] = 0.0; } } }
        }
        let line = child(properties, A, "ln");
        let end = |prefix: &str| Some(Connection { element_id: ids.get(route.attribute(prefix)?)?.clone(), site: route.attribute(format!("{prefix}Site").as_str())?.parse().ok()? });
        let mut routing = crate::model::ConnectorRouting { points, custom: true, start_arrow: line.and_then(|node| child(node, A, "headEnd")).is_some_and(|node| node.attribute("type").is_some_and(|value| value != "none")), dashed: line.and_then(|node| child(node, A, "prstDash")).is_some_and(|node| node.attribute("val") == Some("dash")) };
        if let Some(stroke) = look.as_deref().map(connector_stroke).transpose()? {
            routing.start_arrow = stroke.start; routing.dashed = stroke.dashed;
            return Ok(Element::Connector { visual: None, id, x, y, width, height, color: stroke.color.clone().unwrap_or_default(), stroke_width: stroke.width, arrow: stroke.end, flip_v: false, start: end("start"), end: end("end"), routing: Some(routing) });
        }
        return Ok(Element::Connector { visual: None, id, x, y, width, height, color: line.map_or_else(|| "@dk2".into(), |node| color(node, "@dk2")), stroke_width: line.map_or(1.0, |node| number(node, "w", 9525.0) / 9525.0), arrow: line.and_then(|node| child(node, A, "tailEnd")).is_some_and(|node| node.attribute("type").is_some_and(|value| value != "none")), flip_v: false, start: end("start"), end: end("end"), routing: Some(routing) });
    }
    let connection_geometry = properties.and_then(|node| child(node, A, "custGeom")).map(crate::vector::read_connection_geometry).transpose()?.flatten();
    let preset = connection_geometry.as_ref().map(|(preset, _, _)| preset.as_str()).or_else(|| properties.and_then(|node| child(node, A, "prstGeom")).and_then(|node| node.attribute("prst"))).unwrap_or("rect");
    let filled = properties.is_some_and(|node| child(node, A, "solidFill").is_some() || child(node, A, "gradFill").is_some());
    let line = properties.and_then(|node| child(node, A, "ln"));
    let fill = || look.as_deref().map(|look| look.surface.fill.clone());
    // Without a line, the model has one without a width.
    let outline = || look.as_deref().map(|look| look.stroke.color.clone().map_or_else(|| ("@dk1".to_owned(), 0.0), |color| (color, look.stroke.width)));
    // PowerPoint gives every freeform a text body. Without a text there is nothing in it that the model does not have.
    let written = body.filter(|body| styles.is_none() || !body_text(*body).trim().is_empty() || { reading::touch(); false });
    // A placeholder is a text whatever outline it has, and a freeform with a text is a rectangle: the text counts more than the outline.
    let written = written.is_some() || styles.is_some() && ph.is_some();
    let drawn = properties.and_then(|node| child(node, A, "custGeom")).filter(|_| connection_geometry.is_none()).filter(|_| styles.is_none() || !written || { reading::touch(); false });
    let filled_path = look.as_ref().map(|look| look.surface.visible());
    if let Some(geometry) = drawn {
        if crate::vector::native_requires_override(geometry) {
            if written { return Err(Error::Unsupported("custom path text body".into())); }
            let path = crate::vector::read_path(geometry, filled_path)?;
            let (stroke, stroke_width) = outline().unwrap_or_else(|| (line.map_or_else(|| "@dk1".into(), |node| color(node,"@dk1")), line.filter(|node| child(*node,A,"noFill").is_none()).map_or(0.0,|node| number(node,"w",9525.0)/9525.0)));
            return Ok(Element::Polygon { visual: None, id, x, y, width, height, points: path.points(), fill: fill().or_else(|| properties.map(shape_fill)).unwrap_or_else(|| "none".into()), stroke, stroke_width });
        }
        let paths: Vec<_> = child(geometry, A, "pathLst").into_iter().flat_map(|node| node.children()).filter(|node| node.has_tag_name((A, "path"))).collect();
        if paths.len() != 1 || written { return Err(Error::Unsupported("complex custom geometry".into())); }
        let path = paths[0]; let path_width = number(path, "w", 0.0); let path_height = number(path, "h", 0.0);
        if path_width <= 0.0 || path_height <= 0.0 { return Err(Error::Unsupported("custom geometry coordinate space".into())); }
        let commands: Vec<_> = path.children().filter(|node| node.is_element()).collect();
        let open = filled_path.is_some() && crate::vector::is_open(geometry);
        if !commands.first().is_some_and(|node| node.has_tag_name((A, "moveTo"))) || !open && !commands.last().is_some_and(|node| node.has_tag_name((A, "close"))) { return Err(Error::Unsupported("open custom geometry".into())); }
        let mut points = Vec::new();
        for (index, command) in commands.iter().enumerate().take(commands.len() - usize::from(!open)) {
            if !command.has_tag_name((A, if index == 0 { "moveTo" } else { "lnTo" })) { return Err(Error::Unsupported("curved custom geometry".into())); }
            let point = child(*command, A, "pt").ok_or_else(|| Error::Unsupported("custom geometry point".into()))?;
            let coordinate = |name: &str| point.attribute(name).and_then(|value| value.parse::<f64>().ok()).ok_or_else(|| Error::Unsupported("formula custom geometry".into()));
            points.push([coordinate("x")? / path_width, coordinate("y")? / path_height]);
        }
        if styles.is_some() { crate::vector::set_back(&mut points); }
        // As `vector::close` does it for curves.
        if open { reading::touch(); if filled_path == Some(false) { let back: Vec<_> = points.iter().rev().skip(1).copied().collect(); points.extend(back); } }
        let (stroke, stroke_width) = outline().unwrap_or_else(|| (line.map_or_else(|| "@dk1".into(), |node| color(node, "@dk1")), line.filter(|node| child(*node, A, "noFill").is_none()).map_or(0.0, |node| number(node, "w", 9525.0) / 9525.0)));
        return Ok(Element::Polygon { visual: None, id, x, y, width, height, points, fill: fill().or_else(|| properties.map(shape_fill)).unwrap_or_else(|| "none".into()), stroke, stroke_width });
    }
    // A preset that the model has not even nearly is drawn along its own path, which has no text in it.
    if let Some(path) = properties.filter(|_| styles.is_some() && !written).and_then(|node| crate::preset_path::read(node, [width, height], filled_path == Some(true))) {
        reading::touch();
        let (stroke, stroke_width) = outline().unwrap_or_default();
        return Ok(Element::Polygon { visual: None, id, x, y, width, height, points: path.points(), fill: fill().unwrap_or_default(), stroke, stroke_width });
    }
    let tx_box = is_text_box(node);
    // A text box and a rectangle are a text as long as nothing shows but the text. A placeholder always is one.
    let unstyled = tx_box || ph.is_some() || (!filled && preset == "rect" && connection_geometry.is_none());
    let bare = look.as_ref().map_or(unstyled, |look| is_placeholder(node) || !look.shows() && (tx_box || preset == "rect" && connection_geometry.is_none()));
    if bare != unstyled { reading::touch(); }
    // An outline that the model does not have becomes the nearest one. Where there is none, the text stays.
    let shown = Some(preset).filter(|preset| styles.is_some() && !bare && !known_outline(preset)).map(|preset| { reading::touch(); shown_outline(preset, tx_box) });
    let bare = bare || shown == Some(None) && has_text(node);
    let preset = shown.flatten().unwrap_or(preset);
    if body.is_some() || ph.is_some() {
        let body = body.ok_or_else(|| Error::Unsupported("placeholder text body missing".into()))?;
        let text = body_text(body);
        let mut plain = text_format(package, part, body, template)?;
        let mut bounds = bounds;
        if let Some(styles) = styles {
            let mut padding = styles.padding(package, part, node, body);
            // The box of any other shape would get another form.
            if let Some(page) = page.filter(|_| bare || preset == "rect" && connection_geometry.is_none()) {
                let spot = styles.spot(package, part, node).filter(|_| xfrm.is_none());
                // The frame of the layout is on the page already, and its insets gave up as much.
                let whole = spot.map(|spot| place(&spot, scale)).filter(|whole| template.is_none() || on_page(*whole, page) == Some(bounds)).unwrap_or(bounds);
                if let Some(cut) = on_page(whole, page).filter(|cut| *cut != whole && !is_turned(xfrm, spot)) {
                    reading::touch();
                    give_up(&mut padding, frame_overflow(whole, page));
                    bounds = cut;
                }
            }
            if make_room(&mut padding, bounds) { reading::touch(); }
            if plain.3.padding.as_ref().map_or(padding != crate::model::TextPadding::default(), |own| *own != padding) { reading::touch(); }
            plain.3.padding = Some(padding);
        }
        let styled = styles.and_then(|styles| styles.read(package, part, node, body, &plain, None));
        let by_styles = styled.is_some() || styles.is_some_and(TextStyles::design_differs);
        let (font_size, shade, bold, mut format) = styled.unwrap_or(plain);
        let [x, y, width, height] = bounds;
        format.placeholder = ph;
        if bare && format.padding.as_ref() == Some(&crate::model::TextPadding::default()) { format.padding = None; }
        if template.is_some() && xfrm.is_none() {
            let mut inherited = template.unwrap().clone();
            let matches = if let Element::Text { font_size: template_size, color, bold: template_bold, format: template_format, .. } = &inherited { *template_size == font_size && color == &shade && *template_bold == bold && (crate::fields::same_inherited_format(template_format, &format) || by_styles && crate::fields::same_inherited_frame(template_format, &format)) } else { false };
            if matches {
                format.inherit_layout = true;
                if let Element::Text { id: next_id, text: next_text, format: next_format, .. } = &mut inherited {
                    if next_format.hyperlink != format.hyperlink { reading::touch(); }
                    *next_id = id; *next_text = text; *next_format = format;
                }
                return Ok(inherited);
            }
        }
        if bare { return Ok(Element::Text { visual: None, id, x, y, width, height, text, font_size, color: shade, bold, format }); }
        let fill = fill().or_else(|| properties.map(shape_fill)).unwrap_or_else(|| "@lt1".into());
        let (stroke, stroke_width) = outline().unwrap_or_else(|| (line.map_or_else(|| "@dk1".into(), |node| color(node, "@dk1")), line.filter(|node| child(*node, A, "noFill").is_none()).map_or(0.0, |node| number(node, "w", 9525.0) / 9525.0)));
        return Ok(Element::Shape { visual: None, id, x, y, width, height, preset: preset.into(), fill, stroke, stroke_width, rotation: xfrm.map_or(0.0, |node| number(node, "rot", 0.0) / 60000.0), text, font_size, color: shade, bold, format });
    }
    // The rectangle of the model has a fill and no line. One that shows nothing is the frame of many icons, and in a group nothing else would
    // show without it.
    let other = look.as_ref().is_some_and(|look| look.stroke.color.is_some() || !look.surface.visible());
    if other && preset == "rect" && connection_geometry.is_none() { reading::touch(); }
    if preset != "rect" || connection_geometry.is_some() || other {
        let fill = fill().or_else(|| properties.map(shape_fill)).unwrap_or_else(|| "@lt1".into());
        let (stroke, stroke_width) = outline().unwrap_or_else(|| (line.map_or_else(|| "@dk1".into(), |node| color(node, "@dk1")), line.map_or(0.0, |node| number(node, "w", 0.0) / 9525.0)));
        return Ok(Element::Shape { visual: None, id, x, y, width, height, preset: preset.into(), fill, stroke, stroke_width, rotation: xfrm.map_or(0.0, |node| number(node, "rot", 0.0) / 60000.0), text: String::new(), font_size: 24.0, color: "@dk1".into(), bold: false, format: TextFormat::default() });
    }
    Ok(Element::Rect { visual: None, id, x, y, width, height, fill: fill().or_else(|| properties.map(shape_fill)).unwrap_or_else(|| "@lt1".into()) })
}

/// The pixels of an EMU within a group that was resized (`a:ext` is not `a:chExt`), where the group is as large within itself as its frame. PowerPoint
/// stretches the frames of the objects in such a group with it, and texts, lines and insets keep the size that the file gives them. Apache POI does the
/// same: `DrawGroupShape` puts the frames alone through the transform of the group. `None` for a group that was not resized. Its size within itself is
/// that of the file then, as it always is in the first reading, where a preview scales the group with everything in it.
fn units_of_frame([width, height]: [f64; 2], inside: [f64; 2]) -> Option<(f64, f64)> {
    let resized = [width, height].iter().zip(inside).any(|(side, inside)| (side - inside / 9525.0).abs() > EVEN);
    (resized && inside.iter().all(|side| *side > 0.0) && [width, height].iter().all(|side| (1.0..=4096.0).contains(side))).then(|| (width / inside[0], height / inside[1]))
}

/// The pixels by which the size of a group within itself may differ from its frame without a meaning.
pub(crate) const EVEN: f64 = 0.01;

/// How many objects of a group do not lie in it. An object that stands askew can leave one that was stretched more one way than the other. `None` with
/// a table in the group: it has columns and rows besides its frame, and PowerPoint takes none into a group.
fn outside(group: &Element) -> Option<usize> {
    let Element::Group { view_width, view_height, children, .. } = group else { return None };
    (!children.iter().any(|child| matches!(child, Element::Table { .. }))).then(|| children.iter().filter(|child| !crate::model::lies_on(child, (*view_width, *view_height))).count())
}

/// What stands in a group: its objects, and whatever else the file has there.
pub(crate) fn within<'a, 'input>(group: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> { group.children().filter(|node| node.is_element() && !["nvGrpSpPr", "grpSpPr", "extLst"].iter().any(|name| node.has_tag_name((P, *name)))) }

/// How a message calls something that stands in a group: by its ID in the deck, which `id` has for the number in the file, or else by the name that it has
/// there, or by its kind.
pub(crate) fn named<'a>(node: Node<'_, '_>, id: impl Fn(&str) -> Option<&'a str>) -> String {
    let own = node.descendants().find(|node| node.has_tag_name((P, "cNvPr")));
    let name = own.and_then(|own| own.attribute("id").and_then(id).map(str::to_owned).or_else(|| own.attribute("name").map(str::to_owned)));
    name.filter(|name| !name.is_empty()).unwrap_or_else(|| node.tag_name().name().into())
}

/// The frame of an object of a group with these units that is turned by `angle`. One that lies on its side is stretched along its own height where the
/// group gets wider (Apache POI, bug 53176).
fn stretched([x, y, width, height]: [f64; 4], angle: f64, units: (f64, f64)) -> [f64; 4] {
    if !lies_on_side(angle, units) { return [x, y, width, height]; }
    let (across, down) = (width * units.1 / units.0, height * units.0 / units.1);
    [x + (width - across) / 2.0, y + (height - down) / 2.0, across, down]
}

/// Whether an object that is turned by `angle` stands on its side, that is, nearer to it than to upright.
pub(crate) fn on_its_side(angle: f64) -> bool { (45.0..135.0).contains(&angle.rem_euclid(180.0)) }

/// Whether an object that is turned by `angle` has its own width along the other side of its group, and that makes a difference with these units.
pub(crate) fn lies_on_side(angle: f64, units: (f64, f64)) -> bool { (units.0 / units.1 - 1.0).abs() > 1e-9 && on_its_side(angle) }

/// Where the layout or the master has a placeholder, in pixels.
fn place(spot: &crate::text_styles::Spot, scale: (f64, f64)) -> [f64; 4] { let [x, y, width, height] = spot.frame.map(|value| value as f64); [x * scale.0, y * scale.1, width * scale.0, height * scale.1] }

/// The part of a frame that is on the page, and `None` where nothing of it is.
fn on_page([x, y, width, height]: [f64; 4], page: (u32, u32)) -> Option<[f64; 4]> {
    let edges = frame_overflow([x, y, width, height], page);
    if edges == [0.0; 4] { return Some([x, y, width, height]); }
    let (left, top) = (x.max(0.0), y.max(0.0));
    Some([left, top, (x + width).min(f64::from(page.0)) - left, (y + height).min(f64::from(page.1)) - top]).filter(|frame| frame[2] > 0.0 && frame[3] > 0.0)
}

/// The frame that a text of the deck has at a place of its layout or its master: on the page, but for a turned one. `scale` has the pixels of
/// an EMU.
pub(crate) fn frame_at(spot: crate::text_styles::Spot, scale: (f64, f64), page: (u32, u32)) -> [f64; 4] {
    let whole = place(&spot, scale);
    on_page(whole, page).filter(|_| !is_turned(None, Some(spot))).unwrap_or(whole)
}

/// Whether an element stands where a text has its place from its layout or its master, to an EMU, and as that is turned. `scale` has the EMU of
/// a pixel.
pub(crate) fn stands_at(element: &Element, spot: crate::text_styles::Spot, scale: (f64, f64), page: (u32, u32)) -> bool {
    let (bounds, rotation, flip_h, flip_v) = placed_at(element);
    let mut turned = None;
    turn(element, &mut turned, Some(spot));
    let turned = turned.unwrap_or_default();
    (turned.rotation.unwrap_or(0.0), turned.flip_h, turned.flip_v) == (rotation, flip_h, flip_v)
        && frame_at(spot, (1.0 / scale.0, 1.0 / scale.1), page).into_iter().zip(bounds).zip([scale.0, scale.1, scale.0, scale.1]).all(|((there, here), scale)| ((there - here) * scale).abs() <= 1.0)
}

/// The insets of a text give up what its frame loses at the edges of the page, so that the text stays where it is.
fn give_up(padding: &mut crate::model::TextPadding, [left, top, right, bottom]: [f64; 4]) {
    for (inset, lost) in [(&mut padding.left, left), (&mut padding.top, top), (&mut padding.right, right), (&mut padding.bottom, bottom)] { *inset = (*inset - lost).max(0.0); }
}

/// Insets that take up the whole of a thin frame, as the usual ones of a line of a few pixels do, are not there. Its text goes over the frame.
fn make_room(padding: &mut crate::model::TextPadding, [_, _, width, height]: [f64; 4]) -> bool {
    let (across, down) = (padding.left + padding.right >= width, padding.top + padding.bottom >= height);
    if across { padding.left = 0.0; padding.right = 0.0; }
    if down { padding.top = 0.0; padding.bottom = 0.0; }
    across || down
}

/// Whether the frame of a text is turned or upside down: that of its parents at `spot`, or its own one.
fn is_turned(own: Option<Node<'_, '_>>, spot: Option<crate::text_styles::Spot>) -> bool {
    spot.map_or_else(|| own.is_some_and(|node| number(node, "rot", 0.0) != 0.0 || matches!(node.attribute("flipV"), Some("1" | "true"))), |spot| spot.rotation != 0 || spot.flip_v)
}

/// How the file has a text that the deck has set back at the edge of the page. The insets of an upright text box and of a rectangle gave up as
/// much as their frame goes over the left, the top, the right and the bottom edge, which is the second value, in pixels. Those of any other
/// one belong to its whole frame, and the first value is the text in it. The frame is the own one of `node`, or that of its parents at `spot`.
pub(crate) fn before_cut(node: Option<Node<'_, '_>>, spot: Option<crate::text_styles::Spot>, element: &Element, scale: (f64, f64)) -> (Option<Element>, [f64; 4]) {
    let scale = (1.0 / scale.0, 1.0 / scale.1);
    let frame = match node {
        // An object of a group has its place in the group.
        Some(node) => Some(node).filter(|node| node.parent().is_some_and(|parent| parent.has_tag_name((P, "spTree")))).and_then(|node| frame_bounds(node, scale, None, true).ok()),
        None => spot.map(|spot| place(&spot, scale)),
    };
    let Some([left, top, width, height]) = frame else { return (None, [0.0; 4]) };
    let (_, x, y, across, down) = element.bounds();
    let lost = [x - left, y - top, left + width - x - across, top + height - y - down];
    // A frame that has another place in the deck was not cut.
    if lost.iter().any(|lost| *lost < -1e-6) || lost.iter().all(|lost| *lost <= 1e-6) { return (None, [0.0; 4]); }
    if matches!(element, Element::Shape { preset, .. } if preset != "rect") || is_turned(node.and_then(transform), spot) {
        let mut whole = element.clone();
        let (x, y, across, down) = place_of(&mut whole);
        (*x, *y, *across, *down) = (left, top, width, height);
        return (Some(whole), [0.0; 4]);
    }
    (None, lost.map(|lost| if lost > 1e-6 { lost } else { 0.0 }))
}

/// The insets that the deck has for a text with these in the file, from the left, the right, the top and the bottom, as `read_element` reads them.
pub(crate) fn shown_insets(element: &Element, insets: [i64; 4], overhang: [f64; 4]) -> crate::model::TextPadding {
    let [left, right, top, bottom] = insets.map(|value| value as f64 / 9525.0);
    let mut padding = crate::model::TextPadding { left, right, top, bottom };
    let (_, x, y, width, height) = element.bounds();
    if overhang != [0.0; 4] { give_up(&mut padding, overhang); }
    make_room(&mut padding, [x, y, width, height]);
    let converted = if matches!(element, Element::Shape { .. }) { crate::model::frame_text_padding(element, &padding).filter(|padding| padding.validate(width, height).is_ok()) } else { None };
    converted.unwrap_or(padding)
}

/// Whether a copy of an object of the file that AISlide writes shows what the object shows: nothing of it is drawn only nearly, and it has
/// nothing that the deck does not say, such as a link of a part of its text or an equation. What the slide keeps beside its elements, such as an
/// alternative text, comes with the copy (`review::copy_settings`). A placeholder has no copy, and neither has a text with a date or a number that is a word for the
/// model (`fields::known`).
pub(crate) fn understood(package: &Package, path: &str, node: Node<'_, '_>, ids: &BTreeMap<String, String>, theme: &Theme) -> bool {
    let Ok(links) = hyperlink_targets(package, path) else { return false };
    let silent = |shape: Node<'_, '_>| {
        let body = child(shape, P, "txBody");
        let settings = body.and_then(|body| child(body, A, "bodyPr"));
        let usual = |name: &str, value: &str| match name {
            "lIns" | "rIns" | "tIns" | "bIns" | "anchor" | "compatLnSpc" | "forceAA" => true,
            "wrap" => value == "square", "vert" => value == "horz", "numCol" => value == "1", "vertOverflow" | "horzOverflow" => value == "overflow",
            _ => matches!(value, "0" | "false"),
        };
        let linked = |own: Node<'_, '_>| own.children().any(|node| node.has_tag_name((A, "hlinkClick")) || node.has_tag_name((A, "hlinkHover")));
        !shape.has_tag_name((P, "graphicFrame")) && !is_placeholder(shape)
            && properties(shape).is_some_and(|own| !linked(own))
            && settings.is_none_or(|node| node.attributes().all(|attribute| attribute.namespace().is_some() || usual(attribute.name(), attribute.value())))
            && body.is_none_or(|body| { let mut fields = BTreeSet::new(); body.descendants().filter(|node| node.has_tag_name((A, "fld"))).all(|node| crate::fields::known(node, &mut fields).is_some()) })
            && body.is_none_or(|body| crate::native_save::uniform_hyperlinks(body, &links) && body.children().filter(|node| node.has_tag_name((A, "p"))).all(|paragraph| crate::native_text::check_content(paragraph).is_ok()))
    };
    if !node.descendants().filter(|node| is_shape(*node)).all(silent) { return false; }
    let styles = TextStyles::default();
    let _colors = enter_part_color_map(package, path);
    let _palette = Palette::enter_opt(Some(styles.looks.palette(package, path, theme)));
    read_element(package, path, node, (1.0 / 9525.0, 1.0 / 9525.0), ids, &[], 0, theme, Some(&styles), None).is_ok() && styles.losses().is_empty() && styles.looks.losses().is_empty()
}

/// What of the place of an element stands otherwise in the file than in the deck, which has every frame on its page and room between the
/// insets of a text: the element with the values of the file, or `None` where they are the same. An edit of the place starts from it.
pub(crate) fn as_in_file(package: &Package, path: &str, node: Node<'_, '_>, element: &Element, scale: (f64, f64), styles: &TextStyles) -> Option<Element> {
    let mut stated = element.clone();
    let (_, x, y, width, height) = element.bounds();
    let near = |one: [f64; 4], other: [f64; 4]| one.iter().zip(other).all(|(one, other)| (one - other).abs() < 1e-6);
    let mut same = true;
    // An object of a group has its place in the group.
    let outer = node.parent().is_some_and(|parent| parent.has_tag_name((P, "spTree")));
    let frame = frame_bounds(node, scale, styles.spot(package, path, node).map(|spot| place(&spot, scale)), true).ok().filter(|frame| outer && !near(*frame, [x, y, width, height]));
    if let Some([left, top, across, down]) = frame {
        same = false;
        let (x, y, width, height) = place_of(&mut stated);
        (*x, *y, *width, *height) = (left, top, across, down);
    }
    let body = child(node, P, "txBody");
    let insets = body.filter(|_| matches!(element, Element::Text { .. } | Element::Shape { .. })).map(|body| styles.padding(package, path, node, body));
    if let Some(insets) = insets {
        let converted = crate::model::frame_text_padding(&stated, &insets);
        if let Element::Text { format, .. } | Element::Shape { format, .. } = &mut stated {
            let shown = format.padding.clone().unwrap_or_default();
            let raw = converted.unwrap_or(insets);
            if !near([shown.left, shown.right, shown.top, shown.bottom], [raw.left, raw.right, raw.top, raw.bottom]) { same = false; format.padding = Some(raw); }
        }
    }
    if let Element::Picture { crop, .. } = &mut stated {
        let whole = read_crop(child(node, P, "blipFill")?);
        if frame.is_some() && !near([crop.left, crop.top, crop.right, crop.bottom], [whole.left, whole.top, whole.right, whole.bottom]) { *crop = whole; }
    }
    (!same).then_some(stated)
}

fn place_of(element: &mut Element) -> (&mut f64, &mut f64, &mut f64, &mut f64) {
    match element {
        Element::Text { x, y, width, height, .. } | Element::Rect { x, y, width, height, .. } | Element::Polygon { x, y, width, height, .. } | Element::Shape { x, y, width, height, .. } | Element::Picture { x, y, width, height, .. } | Element::Group { x, y, width, height, .. } | Element::Connector { x, y, width, height, .. } | Element::Table { x, y, width, height, .. } | Element::Chart { x, y, width, height, .. } => (x, y, width, height)
    }
}

/// Where an element stands and how it is turned there.
pub(crate) fn placed_at(element: &Element) -> ([f64; 4], f64, bool, bool) {
    let (_, x, y, width, height) = element.bounds();
    let visual = element.visual();
    ([x, y, width, height], visual.and_then(|visual| visual.rotation).unwrap_or(0.0), visual.is_some_and(|visual| visual.flip_h), visual.is_some_and(|visual| visual.flip_v))
}

/// Leaves an element without a frame.
pub(crate) fn take_place(element: &mut Element) { let (x, y, width, height) = place_of(element); (*x, *y, *width, *height) = (0.0, 0.0, 0.0, 0.0); }

fn read_crop(fill: Node<'_, '_>) -> Crop {
    child(fill, A, "srcRect").map(|node| Crop { left: number(node, "l", 0.0) / 100000.0, top: number(node, "t", 0.0) / 100000.0, right: number(node, "r", 0.0) / 100000.0, bottom: number(node, "b", 0.0) / 100000.0 }).unwrap_or_default()
}

/// Turns the route of a connector as its frame is turned, and gives the frame that it runs through then. PowerPoint turns the frame of an
/// elbow by a quarter where the elbow starts upwards or downwards.
fn turn_route([x, y, width, height]: [f64; 4], points: &mut [[f64; 2]], angle: f64) -> Result<[f64; 4]> {
    reading::touch();
    if angle % 90.0 != 0.0 && points.len() > 2 { return Err(Error::Unsupported("an elbow connector that stands askew".into())); }
    let (sine, cosine) = crate::model::direction(angle);
    let turned: Vec<[f64; 2]> = points.iter().map(|point| {
        let (aside, below) = ((point[0] - 0.5) * width, (point[1] - 0.5) * height);
        [x + width / 2.0 + aside * cosine - below * sine, y + height / 2.0 + aside * sine + below * cosine]
    }).collect();
    let low = [0, 1].map(|axis| turned.iter().map(|point| point[axis]).fold(f64::INFINITY, f64::min));
    let extent = [0, 1].map(|axis| turned.iter().map(|point| point[axis]).fold(f64::NEG_INFINITY, f64::max) - low[axis]);
    // A flat line has a frame of a hundredth of a pixel, and runs at the start of it.
    for (point, turned) in points.iter_mut().zip(&turned) {
        for axis in 0..2 { point[axis] = if extent[axis] < 0.0101 { 0.0 } else { ((turned[axis] - low[axis]) / extent[axis] * 1e6).round() / 1e6 }; }
    }
    Ok([low[0], low[1], extent[0].max(0.01), extent[1].max(0.01)])
}

/// Whether the frame of a connector is turned in the file. The deck has its route as it stands.
pub(crate) fn turned_connector(node: Node<'_, '_>) -> bool { is_line(node) && transform(node).is_some_and(|node| number(node, "rot", 0.0) != 0.0) }

/// The line of a connector, or an error where nothing of it shows.
fn connector_stroke(look: &Look) -> Result<crate::shape_style::Stroke> {
    if look.stroke.color.is_none() { reading::touch(); return Err(Error::Unsupported("a line without a color".into())); }
    Ok(look.stroke.clone())
}

#[derive(Debug)]
struct NativeFrameProjection { edges: [f64; 4], read_only: bool, text: bool }

/// The pixels by which an object that cannot be cut may stand out of the page and still be shown: it is set back or made smaller by them.
const NEAR: f64 = 4.0;

/// The clockwise quarter turns of an element, and `None` where it stands at another angle.
fn quarters(element: &Element) -> Option<usize> {
    let angle = match element { Element::Shape { rotation, .. } => *rotation, _ => element.visual().and_then(|style| style.rotation).unwrap_or(0.0) };
    (angle % 90.0 == 0.0).then(|| (angle.rem_euclid(360.0) / 90.0) as usize)
}

/// `supports_native_frame_clip` for the second reading, which knows what a shape has from its style. A rectangle that covers the page and a
/// picture behind everything often stand out a little, with the line and the shadow that their style gives them.
fn can_be_cut(element: &Element, node: Node<'_, '_>) -> bool {
    let plain = |name: &str| child(node, P, "spPr").and_then(|node| child(node, A, name)).is_none_or(|geometry| geometry.attribute("prst") == Some("rect") && !geometry.descendants().any(|node| node.has_tag_name((A, "gd"))));
    let upright = quarters(element).is_some() && element.visual().is_none_or(|style| style.text_warp.is_none() && style.picture_mask.is_none());
    let picture = || {
        let fill = child(node, P, "blipFill").filter(|fill| child(*fill, A, "blip").is_some_and(|blip| blip.attribute((R, "link")).is_none()));
        fill.and_then(|fill| child(fill, A, "stretch")).is_some_and(|stretch| child(stretch, A, "fillRect").is_none_or(|rect| rect.attributes().all(|attribute| attribute.value().parse::<i64>() == Ok(0))))
    };
    plain("prstGeom") && upright && match element {
        Element::Rect { .. } => true,
        Element::Shape { preset, text, .. } => preset == "rect" && text.trim().is_empty(),
        Element::Picture { svg: None, .. } => picture(),
        _ => false,
    }
}

/// Cuts a straight line at the edges of the page, and `None` where nothing of it stands on the page. The direction of the line stays, so its
/// route does too.
fn cut_line(element: &Element, canvas: (u32, u32)) -> Option<[f64; 4]> {
    let Element::Connector { x, y, width, height, flip_v, routing, .. } = element else { return None };
    let route = match routing { Some(route) if route.points.len() == 2 => [route.points[0], route.points[1]], Some(_) => return None, None if *flip_v => [[0.0, 1.0], [1.0, 0.0]], None => [[0.0, 0.0], [1.0, 1.0]] };
    let [mut start, mut end] = route.map(|point| [x + point[0] * width, y + point[1] * height]);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (axis, most) in [f64::from(canvas.0), f64::from(canvas.1)].into_iter().enumerate() {
        let length = end[axis] - start[axis];
        // A flat line that is less than a pixel off the page is set back to its edge.
        if length.abs() < 1e-9 { if start[axis] <= -1.0 || start[axis] >= most + 1.0 { return None; } start[axis] = start[axis].clamp(0.0, most); end[axis] = start[axis]; continue; }
        let mut limits = [-start[axis] / length, (most - start[axis]) / length];
        limits.sort_by(f64::total_cmp);
        from = from.max(limits[0]); to = to.min(limits[1]);
    }
    if to - from <= 1e-9 { return None; }
    let [start, end] = [from, to].map(|part| [0, 1].map(|axis| start[axis] + (end[axis] - start[axis]) * part));
    let low = |axis: usize| start[axis].min(end[axis]).max(0.0);
    let extent = |axis: usize| (start[axis] - end[axis]).abs().max(0.01);
    Some([low(0).min(f64::from(canvas.0)), low(1).min(f64::from(canvas.1)), extent(0), extent(1)])
}

fn supports_native_frame_clip(element: &Element, node: Node<'_, '_>) -> bool {
    if !matches!(element, Element::Rect { .. } | Element::Picture { svg: None, .. }) || child(node, P, "txBody").is_some() || child(node, P, "style").is_some() { return false; }
    let mut visual = element.visual().cloned().unwrap_or_default();
    visual.hidden = false; visual.locked = false; visual.opacity = None;
    if visual != crate::visual::VisualStyle::default() { return false; }
    let Some(properties) = child(node, P, "spPr") else { return false; };
    if properties.attributes().len() != 0 || properties.children().filter(|node| node.is_element()).any(|node| node.tag_name().namespace() != Some(A) || !["xfrm", "prstGeom", "solidFill", "noFill", "ln"].contains(&node.tag_name().name())) { return false; }
    if child(properties, A, "ln").is_some_and(|line| child(line, A, "noFill").is_none() || line.children().filter(|node| node.is_element()).any(|node| !node.has_tag_name((A, "noFill")))) { return false; }
    if child(properties, A, "prstGeom").is_some_and(|geometry| geometry.attribute("prst") != Some("rect") || geometry.children().filter(|node| node.is_element()).any(|node| !node.has_tag_name((A, "avLst")) || node.children().any(|node| node.is_element()))) { return false; }
    if let Some(transform) = child(properties, A, "xfrm") {
        if transform.children().filter(|node| node.is_element()).any(|node| !node.has_tag_name((A, "off")) && !node.has_tag_name((A, "ext"))) || transform.attributes().any(|attribute| !["rot", "flipH", "flipV"].contains(&attribute.name())) { return false; }
    }
    if let Element::Picture { .. } = element {
        if child(properties, A, "solidFill").is_some() { return false; }
        let Some(fill) = child(node, P, "blipFill") else { return false; };
        if fill.children().filter(|node| node.is_element()).any(|node| !["blip", "srcRect", "stretch"].iter().any(|name| node.has_tag_name((A, *name)))) { return false; }
        let Some(blip) = child(fill, A, "blip") else { return false; };
        if blip.attribute((R, "link")).is_some() || blip.children().filter(|node| node.is_element()).any(|node| !node.has_tag_name((A, "alphaModFix"))) { return false; }
        let Some(stretch) = child(fill, A, "stretch") else { return false; };
        let Some(rect) = child(stretch, A, "fillRect") else { return false; };
        if stretch.children().filter(|node| node.is_element()).any(|node| !node.has_tag_name((A, "fillRect"))) || rect.children().any(|node| node.is_element()) || rect.attributes().any(|attribute| !["l", "t", "r", "b"].contains(&attribute.name()) || attribute.value().parse::<i64>() != Ok(0)) { return false; }
    }
    true
}

fn normalize_native_frame(element: &mut Element, node: Node<'_, '_>, canvas: (u32, u32), second: bool) -> Result<Option<NativeFrameProjection>> {
    let (_, x, y, width, height) = element.bounds();
    if ![x, y, width, height].iter().all(|value| value.is_finite()) || width <= 0.0 || height <= 0.0 { return Err(Error::Unsupported("native frame must be finite with positive extents".into())); }
    let canvas_width = f64::from(canvas.0); let canvas_height = f64::from(canvas.1);
    // A turned element is on the page where its upright frame is, as in the first reading, or else where what it covers is (`model::covered`).
    let covered = crate::model::covered(element);
    let upright = frame_overflow([x, y, width, height], canvas);
    let turned = second && covered != [x, y, width, height];
    if turned && upright != [0.0; 4] { reading::touch(); }
    // The model allows a frame as much over the edge, which the last digits of a sum need, and it takes an object on its side where its frame lies so.
    let laid = crate::model::laid(element).filter(|_| turned).map(|frame| frame_overflow(frame, canvas));
    if turned && [Some(upright), laid].into_iter().flatten().any(|edges| edges.iter().all(|amount| *amount <= 0.01)) { return Ok(None); }
    let edges = if turned { frame_overflow(covered, canvas) } else { upright };
    // A flat line has an extent of a hundredth of a pixel, also on the edge of the page.
    let line = matches!(element, Element::Connector { .. });
    if edges.iter().all(|amount| *amount <= if line { 0.01 + 1e-9 } else if turned { 1e-6 } else { 0.0 }) { return Ok(None); }
    if second { reading::touch(); }
    let overflow = edge_amounts(edges);
    let cut = second && can_be_cut(element, node);
    let near = second && !line && !cut && edges.iter().all(|amount| *amount <= NEAR);
    let read_only = !near && edges.iter().any(|amount| *amount >= 1.0);
    if turned && near {
        if edges[0] > 0.0 && edges[2] > 0.0 || edges[1] > 0.0 && edges[3] > 0.0 { return Err(Error::Unsupported(format!("native overflow ({overflow}); a turned object that is greater than the page is retained without preview"))); }
        let (x, y, _, _) = place_of(element);
        *x += edges[0] - edges[2]; *y += edges[1] - edges[3];
        return Ok(Some(NativeFrameProjection { edges, read_only, text: false }));
    }
    if let Some([left, top, across, down]) = cut_line(element, canvas) {
        if let Element::Connector { x, y, width, height, visual, .. } = element { *x = left; *y = top; *width = across; *height = down; if read_only { visual.get_or_insert_with(Default::default).locked = true; } }
        return Ok(Some(NativeFrameProjection { edges, read_only, text: false }));
    }
    if read_only && line { return Err(Error::Unsupported(format!("native overflow ({overflow}); only a straight line is cut at the edge of the page; retained without preview"))); }
    if read_only && second && !cut { return Err(Error::Unsupported(format!("native overflow ({overflow}); clipping requires a rectangle without a text or a stretched PNG/JPEG that stands upright or is turned by 90, 180 or 270 degrees; other geometry is retained without preview"))); }
    if read_only && !second && (!supports_native_frame_clip(element, node) || width > 4096.0 || height > 4096.0) { return Err(Error::Unsupported(format!("native overflow ({overflow}); clipping requires a flat axis-aligned rectangle or stretched PNG/JPEG within 4096px; rotated, warped, grouped or otherwise unsupported geometry retained without preview"))); }
    let [x, y, width, height] = if turned { covered } else { [x, y, width, height] };
    let clipped_x = x.max(0.0); let clipped_y = y.max(0.0);
    let clipped_width = (x + width).min(canvas_width) - clipped_x; let clipped_height = (y + height).min(canvas_height) - clipped_y;
    if clipped_width <= 0.0 || clipped_height <= 0.0 { return Err(Error::Unsupported(format!("native overflow ({overflow}) leaves no visible frame; retained without preview"))); }
    let turns = if second { quarters(element).unwrap_or(0) } else { 0 };
    if let Element::Picture { crop, visual, .. } = element {
        crop.validate()?;
        let visible_width = 1.0 - crop.left - crop.right; let visible_height = 1.0 - crop.top - crop.bottom;
        // The parts that the page cuts off, clockwise from its left edge. The sides of a turned picture stand at other edges.
        let page = [(clipped_x - x) / width, (clipped_y - y) / height, (x + width - clipped_x - clipped_width) / width, (y + height - clipped_y - clipped_height) / height];
        let mut own: [f64; 4] = std::array::from_fn(|side| page[(side + turns) % 4]);
        // The left side of a flipped picture shows its right side.
        if second { if let Some(style) = visual { if style.flip_h { own.swap(0, 2); } if style.flip_v { own.swap(1, 3); } } }
        crop.left += visible_width * own[0]; crop.top += visible_height * own[1]; crop.right += visible_width * own[2]; crop.bottom += visible_height * own[3];
        crop.validate()?;
    }
    // The frame of a turned element stands upright around the same middle.
    let frame = if turns % 2 == 1 { [clipped_x + (clipped_width - clipped_height) / 2.0, clipped_y + (clipped_height - clipped_width) / 2.0, clipped_height, clipped_width] } else { [clipped_x, clipped_y, clipped_width, clipped_height] };
    let (target_x, target_y, target_width, target_height) = place_of(element);
    [*target_x, *target_y, *target_width, *target_height] = frame;
    if read_only { if let Some(visual) = element.visual_mut() { visual.get_or_insert_with(Default::default).locked = true; } }
    Ok(Some(NativeFrameProjection { edges, read_only, text: false }))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn read_part(package: &Package, path: &str, id: String, scale: (f64, f64), templates: &[Element], warnings: &mut Vec<String>, record: Option<&crate::provenance::Record<'_>>, canvas: (u32, u32), theme: &Theme, styles: Option<&TextStyles>) -> Result<(String, Option<String>, Vec<Element>, NativePart)> {
    let color_map = part_color_map(package, path);
    let tag = root_name(package, path);
    if part_color_map_unsupported(package, path) { warnings.push(color_mapping_warning(path)); }
    let mapped = match (!templates.is_empty(), parent_part(package, path, &tag)) {
        (true, Some((p1, e1))) if part_color_map(package, &p1) != color_map => {
            let m_el = if e1 == "sldLayout" {
                let (mp, _) = parent_part(package, &p1, e1).ok_or_else(|| Error::Invalid("slide master missing".into()))?;
                read_part_with_map(package, &mp, String::new(), scale, &[], color_map, &mut Vec::new(), record, canvas, theme, styles)?.2
            } else { Vec::new() };
            Some(read_part_with_map(package, &p1, String::new(), scale, &m_el, color_map, &mut Vec::new(), record, canvas, theme, styles)?.2)
        }
        _ => None,
    };
    let (name, bg, mut elements, binding) = read_part_with_map(package, path, id, scale, mapped.as_deref().unwrap_or(templates), color_map, warnings, record, canvas, theme, styles)?;
    if mapped.is_some() {
        for e in &mut elements { if let Element::Text { color, format, .. } = e { if format.inherit_layout && !templates.iter().any(|o| matches!(o, Element::Text { color: c, format: f, .. } if f.placeholder == format.placeholder && c == color)) { format.inherit_layout = false; } } }
    }
    Ok((name, bg.or_else(|| synthesized_bg(package, path)), elements, binding))
}

/// `read_part` for a slide on this layout. `follows` is whether its texts can follow it: with the templates of version 1 they have a look of their own.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_slide(package: &Package, path: &str, id: String, scale: (f64, f64), layout: &SlideLayout, follows: bool, warnings: &mut Vec<String>, record: Option<&crate::provenance::Record<'_>>, canvas: (u32, u32), theme: &Theme, styles: Option<&TextStyles>) -> Result<(String, Option<String>, Vec<Element>, NativePart)> {
    let (name, background, mut elements, binding) = read_part(package, path, id, scale, &layout.elements, warnings, record, canvas, theme, styles)?;
    // The versions before read such a text as one with a look of its own.
    if let Some(styles) = styles.filter(|_| follows) {
        let xml = parse(package.text(path)?)?;
        let hyperlinks = hyperlink_targets(package, path)?;
        let before = crate::canonical::bytes(&elements)?;
        crate::design::follow_layout(&mut elements, layout, |element| crate::native_save::rewritable(&xml, &binding, element, &hyperlinks))?;
        if crate::canonical::bytes(&elements)? != before { styles.looks.differ(); }
    }
    Ok((name, background, elements, binding))
}

/// The pixels of an EMU on a page of this size.
pub(crate) fn page_scale(package: &Package, main: &str, canvas: (u32, u32)) -> Result<(f64, f64)> {
    let presentation = parse(package.text(main)?)?;
    let size = child(presentation.root_element(), P, "sldSz").ok_or_else(|| Error::Invalid("native slide dimensions missing".into()))?;
    Ok((f64::from(canvas.0) / number(size, "cx", 0.0), f64::from(canvas.1) / number(size, "cy", 0.0)))
}

/// An element of a part as the deck gets it: on the page and valid. Otherwise what the warning says about it.
#[allow(clippy::too_many_arguments)]
fn project(package: &Package, path: &str, node: Node<'_, '_>, scale: (f64, f64), ids: &BTreeMap<String, String>, templates: &[Element], theme: &Theme, styles: Option<&TextStyles>, canvas: (u32, u32)) -> std::result::Result<(Element, Option<NativeFrameProjection>), String> {
    let read = if is_shape(node) { read_element(package, path, node, scale, ids, templates, 0, theme, styles, Some(canvas)) } else { Err(Error::Unsupported(stranger(node))) };
    let mut element = read.map_err(|error| {
        let overflow = frame_bounds(node, scale, None, styles.is_some()).ok().map(|bounds| frame_overflow(bounds, canvas)).filter(|edges| edges.iter().any(|amount| *amount > 0.0)).map(|edges| format!("; native overflow ({})", edge_amounts(edges))).unwrap_or_default();
        format!("retained unsupported object ({error}){overflow}")
    })?;
    if !node.document().root_element().has_tag_name((P, "sld")) { if let Element::Text { format, .. } = &mut element { format.inherit_layout = false; } }
    // The first reading leaves a line that the model cannot have to the check of the whole deck, which refuses the file.
    let line = matches!(element, Element::Connector { .. });
    if line && styles.is_none() { return Ok((element, None)); }
    let mut projection = normalize_native_frame(&mut element, node, canvas, styles.is_some()).map_err(|error| format!("retained unsupported object ({error})"))?;
    // A text that stands out of the page was cut when it was read. The parent of a placeholder says it for the text that has its place from there.
    if let (None, Some(_), Element::Text { x, y, width, height, .. } | Element::Shape { x, y, width, height, .. }) = (&projection, styles, &element) {
        if let Some(whole) = frame_bounds(node, scale, None, true).ok().filter(|whole| *whole != [*x, *y, *width, *height]) { projection = Some(NativeFrameProjection { edges: frame_overflow(whole, canvas), read_only: false, text: true }); }
    }
    if let (Some(_), Element::Group { children, .. }) = (styles, &mut element) { if !release_connections(children).is_empty() { reading::touch(); } }
    checked(&mut element, (f64::from(canvas.0), f64::from(canvas.1)), 0, styles).map_err(|error| {
        if line { reading::touch(); }
        let overflow = projection.as_ref().map(|projection| format!("; native overflow ({})", edge_amounts(projection.edges))).unwrap_or_default();
        format!("retained unsupported object ({error}){overflow}; no editing projection")
    })?;
    Ok((element, projection))
}

/// The check that the deck makes of an element. The second reading takes the objects out of a group that fail it for themselves, at every depth, and the
/// rest of the group stays. Where that does not make a group of it, the element fails with the error that it had as a whole.
fn checked(element: &mut Element, canvas: (f64, f64), depth: usize, styles: Option<&TextStyles>) -> Result<()> {
    // The other objects beside a line are not known here, so its ends are looked at later.
    let ends = if let Element::Connector { start, end, .. } = &mut *element { Some((start.take(), end.take())) } else { None };
    let check = |element: &Element| crate::model::validate_elements(std::slice::from_ref(element), canvas, depth, &mut BTreeSet::new(), &mut 0, &mut 0);
    let result = check(element);
    if let (Some(ends), Element::Connector { start, end, .. }) = (ends, &mut *element) { (*start, *end) = ends; }
    let (Err(_), Some(styles), Element::Group { view_width, view_height, children, .. }) = (&result, styles, &mut *element) else { return result };
    let (view, known) = ((*view_width, *view_height), styles.left_out.borrow().len());
    children.retain_mut(|child| checked(child, view, depth + 1, Some(styles)).map_err(|error| styles.left_out.borrow_mut().push(error.to_string())).is_ok());
    release_connections(children);
    if styles.left_out.borrow().len() > known && check(element).is_ok() { reading::touch(); return Ok(()); }
    styles.left_out.borrow_mut().truncate(known);
    result
}

/// What the warning about a group says of the objects in it that are not shown.
fn missing(left_out: &[String]) -> String {
    let named: String = left_out.iter().take(3).map(|problem| format!(" ({problem})")).collect();
    let more = if left_out.len() > 3 { format!(" and {} more", left_out.len() - 3) } else { String::new() };
    let objects = if left_out.len() == 1 { "unsupported object".into() } else { format!("{} unsupported objects", left_out.len()) };
    format!("retained {objects}{named}{more}; the rest of the group is shown")
}

/// Takes the ends of lines away that the model cannot have: at an object that is not shown or stands in another group, or at a place that
/// the shape does not have here. The answer says of each of them whether its object is shown beside it.
fn release_connections(elements: &mut [Element]) -> Vec<bool> {
    let mut released = Vec::new();
    for index in 0..elements.len() {
        if let Element::Group { children, .. } = &mut elements[index] { released.extend(release_connections(children)); continue; }
        let Element::Connector { id, start, end, .. } = &elements[index] else { continue };
        let kept = [start, end].map(|connection| connection.as_ref().is_none_or(|connection| crate::model::connects(elements, id, connection)));
        released.extend([start, end].into_iter().zip(kept).filter(|(_, kept)| !kept).filter_map(|(connection, _)| connection.as_ref()).map(|connection| elements.iter().any(|other| other.bounds().0 == connection.element_id)));
        if let Element::Connector { start, end, .. } = &mut elements[index] { if !kept[0] { *start = None; } if !kept[1] { *end = None; } }
    }
    released
}

#[allow(clippy::too_many_arguments)]
fn read_part_with_map(package: &Package, path: &str, id: String, scale: (f64, f64), templates: &[Element], color_map: crate::design::ColorMap, warnings: &mut Vec<String>, record: Option<&crate::provenance::Record<'_>>, canvas: (u32, u32), theme: &Theme, styles: Option<&TextStyles>) -> Result<(String, Option<String>, Vec<Element>, NativePart)> {
    let document = parse(package.text(path)?)?;
    let _scope = color_map.enter();
    let common = child(document.root_element(), P, "cSld").ok_or_else(|| Error::Invalid("native common slide data missing".into()))?;
    let tree = child(common, P, "spTree").ok_or_else(|| Error::Invalid("native shape tree missing".into()))?;
    let entry = record.and_then(|record| record.entry(path));
    let ids = names(tree, entry)?;
    let mut elements = Vec::new();
    let root = document.root_element();
    // The managed parts of the slide. One is compared with what its definition draws, so it keeps the size that the file gives it within itself.
    let recorded = || record.map(|record| {
        let slide = entry.map_or(id.as_str(), |entry| entry.id.as_str());
        record.metadata.parts.iter().filter(|part| part.slide_id == slide).map(|part| part.element_id.as_str()).collect()
    }).unwrap_or_default();
    let managed: BTreeSet<&str> = match styles.and_then(|styles| styles.managed.as_ref()) { Some(parts) => parts.iter().filter(|(part, _)| part == path).map(|(_, id)| id.as_str()).collect(), None => recorded() };
    let _palette = Palette::enter_opt(styles.map(|styles| styles.looks.palette(package, path, theme)));
    let scope = match root.tag_name().name() { "sld" => "slide", "sldMaster" => "master", "sldLayout" => "layout", _ => "part" };
    let mut indices = BTreeSet::new();
    for node in tree.children().filter(|node| node.is_element() && !["nvGrpSpPr", "grpSpPr", "extLst"].contains(&node.tag_name().name())) {
        let node=if let Some(fallback)=crate::interactive::office::static_fallback(node) {
            warnings.push(format!("{path}: AISlide content add-in shown using its inert native fallback; HTML was not executed. Playback exports are read-only in AISlide; edit the static source and export again."));
            fallback
        } else { node };
        let own = if is_shape(node) { Some(node) } else { node.descendants().find(|node| is_shape(*node)) };
        let element_id = own.and_then(properties).and_then(|node| node.attribute("id")).and_then(|numeric| ids.get(numeric)).map(String::as_str).unwrap_or("unknown");
        let context = format!("{scope} {id}, {path}, element {element_id}");
        let read = |styles: Option<&TextStyles>| project(package, path, node, scale, &ids, templates, theme, styles, canvas);
        if let Some(styles) = styles { styles.keep_views(managed.contains(element_id)); }
        let ((result, touched), lost) = crate::chart_style::watch(|| reading::touching(|| read(styles)));
        if let Some(styles) = styles { styles.keep_views(false); }
        let left_out = styles.map(|styles| styles.left_out.take()).unwrap_or_default();
        warnings.extend(lost.into_iter().map(|message| format!("{context}: {message}")));
        if let Some(styles) = styles.filter(|styles| touched && !styles.looks.differs()) {
            let _first = (Palette::enter_opt(None), crate::rich_text::Earlier::begin());
            let same = match (&result, read(None)) { (Ok((second, _)), Ok((first, _))) => crate::canonical::bytes(second)? == crate::canonical::bytes(&first)?, (Err(_), Err(_)) => true, _ => false };
            if !same { styles.looks.differ(); }
        }
        match result {
            Ok((mut element, projection)) => {
                if !left_out.is_empty() { warnings.push(format!("{context}: {}", missing(&left_out))); }
                if let Some(projection) = projection {
                    let mode = if projection.read_only { "clipped read-only frame (locked until explicit unlock)" } else if projection.text { "frame of a text cut at the edge of the page" } else if projection.edges.iter().any(|amount| *amount >= 1.0) { "frame set back to the edge of the page" } else { "subpixel frame normalized" };
                    warnings.push(format!("{context}: {mode} in disposable projection ({}); original XML retained", edge_amounts(projection.edges)));
                }
                // The model tells placeholders apart by their index.
                if let (Some(styles), Element::Text { format, .. }) = (styles, &mut element) {
                    if let Some(index) = format.placeholder.as_ref().map(|placeholder| placeholder.index).filter(|index| !indices.insert(*index)) {
                        styles.looks.differ();
                        // On a slide it is a text of its own. The sample text of a layout or a master would be on every slide as one.
                        if scope != "slide" { warnings.push(format!("{context}: retained unsupported object (another placeholder with the index {index})")); continue; }
                        format.placeholder = None; format.inherit_layout = false;
                    }
                }
                elements.push(element);
            }
            // It is there for whoever edits the slide in PowerPoint, and nobody sees it in a show.
            Err(_) if scope == "slide" && holds_picture(node) => {}
            Err(problem) => warnings.push(format!("{context}: {problem}")),
        }
    }
    if let Some(styles) = styles {
        for shown in release_connections(&mut elements) {
            styles.looks.differ();
            warnings.push(format!("{path}: {}", if shown { "a line ends at a point of a shape that AISlide does not know; it stays where it is, and the PPTX keeps the connection" } else { "connection to an unpreviewed object retained in source" }));
        }
    }
    let available: BTreeSet<_> = elements.iter().map(|element| element.bounds().0.to_owned()).collect();
    for element in &mut elements {
        if let Element::Connector { start, end, .. } = element {
            for connection in [start, end] { if connection.as_ref().is_some_and(|connection| !available.contains(&connection.element_id)) { *connection = None; warnings.push(format!("{path}: connection to an unpreviewed object retained in source")); } }
        }
    }
    let first = || { let _first = Palette::enter_opt(None); background(root) };
    let background = match styles {
        Some(styles) => { let background = styles.looks.background(package, path, root); if background != first() { styles.looks.differ(); } background }
        None => first(),
    };
    Ok((common.attribute("name").unwrap_or(&id).chars().take(100).collect(), background, elements, NativePart { path: path.into(), id, nodes: ids.into_iter().map(|(numeric, id)| (id, numeric)).collect() }))
}

/// `second` reads the colors of a theme in every way in which a file can name them, with the changes that it makes to them (`a:lumMod`). The first
/// reading refuses the file for some names, and takes a changed color as it is without the change.
pub(crate) fn read_theme(package: &Package, path: &str, second: bool) -> Result<Theme> { read_theme_telling(package, path, second, &mut Vec::new()) }

/// `read_theme`, which tells in `warnings` which colors the theme has only nearly.
pub(crate) fn read_theme_telling(package: &Package, path: &str, second: bool, warnings: &mut Vec<String>) -> Result<Theme> {
    let document = parse(package.text(path)?)?;
    let root = document.root_element();
    let elements = child(root, A, "themeElements").ok_or_else(|| Error::Unsupported("theme elements missing".into()))?;
    let scheme = child(elements, A, "clrScheme").ok_or_else(|| Error::Unsupported("theme colors missing".into()))?;
    let mut theme = Theme::default(); theme.name = root.attribute("name").unwrap_or("Imported theme").chars().take(80).collect();
    let (mut nearly, mut guessed) = (Vec::new(), false);
    for key in crate::design::COLOR_KEYS {
        let entry = child(scheme, A, key).ok_or_else(|| Error::Unsupported("theme color slot missing".into()))?;
        let system = child(entry, A, "sysClr");
        let digits = child(entry, A, "srgbClr").map(|node| (node, "val")).or_else(|| system.map(|node| (node, "lastClr"))).filter(|(node, _)| !second || !node.children().any(|node| node.is_element()));
        let rgb = match digits.and_then(|(node, name)| node.attribute(name)) {
            Some(rgb) => rgb.to_owned(),
            None => {
                let color = second.then(|| crate::native_color::Color::read(entry)).flatten();
                let (color, paint) = color.and_then(|color| color.resolve(None).map(|paint| (color, paint))).ok_or_else(|| Error::Unsupported("theme color representation".into()))?;
                if color.is_guess() { nearly.push(format!("{key} is {}", system.and_then(|node| node.attribute("val")).unwrap_or_default())); guessed = true; }
                else if !paint.exact { nearly.push(format!("{key} has a change that AISlide does not know")); }
                if paint.alpha < 1.0 { nearly.push(format!("{key} is not opaque")); }
                paint.value()
            }
        };
        theme.colors.insert(key.into(), rgb);
    }
    if !nearly.is_empty() {
        let system = if guessed { ". A color of the system without the value that it had is drawn as Windows has it by default, while PowerPoint takes that of the computer" } else { "" };
        let warning = format!("THEME_COLORS_APPROXIMATED: {path} has colors that AISlide shows only nearly ({}){system}; the file keeps them as they are", nearly.join(", "));
        if !warnings.contains(&warning) { warnings.push(warning); }
    }
    theme.fonts = crate::theme_fonts::Scheme::read(child(elements, A, "fontScheme")).fonts();
    crate::design::validate_theme(&theme)?; Ok(theme)
}

#[cfg(test)]
thread_local! {
    /// How many packages this thread has read as a deck, and how many decks it has written into one, so that a test can count them.
    pub(crate) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn read(package: &Package) -> Result<NativeDeck> { read_second(package, &TextStyles::default()) }

/// What a warning says of a file that opens in the first reading because the second one would go over a limit.
pub(crate) fn without_styles(limit: &str) -> String { format!("The presentation is shown without what its texts and shapes take from the theme and the layouts, because a document has no room for all of that ({limit}). The PPTX keeps everything.") }

/// The second reading shows more objects than the first: lines, dates at the edge of a page, and groups or the rest of one. A file that is near the
/// number that a deck can have may be over it then. The first reading opens it as before.
fn read_second(package: &Package, styles: &TextStyles) -> Result<NativeDeck> {
    read_as(package, Some(styles)).or_else(|error| {
        let Error::Limit(message) = error else { return Err(error) };
        let Ok(mut native) = read_first(package) else { return Err(Error::Limit(message)) };
        native.warnings.push(without_styles(&message));
        Ok(native)
    })
}

/// `read` for a file that gets its record only now, of `document`: what the record says of a managed part has to be what the next reading finds.
pub(crate) fn read_for(package: &Package, document: &crate::document::Document) -> Result<NativeDeck> {
    let paths = slide_paths(package)?;
    let of = |part: &crate::parts::state::PartInstance| Some((paths.get(document.deck.slides.iter().position(|slide| slide.id == part.slide_id)?)?.clone(), part.element_id.clone()));
    read_second(package, &TextStyles::with_parts(document.parts.iter().filter_map(of).collect()))
}

/// The first reading (`reading`). A document that an earlier version opened holds that deck, and what it changed since shows only against the
/// same reading.
pub(crate) fn read_first(package: &Package) -> Result<NativeDeck> { read_as(package, None) }

/// `styles` has what texts, shapes and backgrounds take from the theme, the master and the layout, and is `None` for the first reading.
fn read_as(package: &Package, styles: Option<&TextStyles>) -> Result<NativeDeck> {
    // Lists and shapes have the measures of the versions whose reading this is.
    let _measures = crate::rich_text::Earlier::set(styles.is_none());
    #[cfg(test)]
    READS.with(|count| count.set(count.get() + 1));
    // As stored: the record names slides and objects here, and opening puts part images back within its own budget.
    let metadata = crate::provenance::read_stored(package)?.map(|(_, value)| value);
    let main = relationship_targets(package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    let design_identities = crate::native_design::read_identities(package, &main)?;
    let record = metadata.as_ref().map(|metadata| crate::provenance::Record::of(package, metadata)).transpose()?;
    let identity = |path: &str, fallback: String| {
        if let Some(entry) = record.as_ref().and_then(|record| record.entry(path)) { return entry.id.clone(); }
        // The design metadata has only numbers. A part that is another one than the record has under its number does not have the ID there either.
        let named = design_identities.as_ref().filter(|_| record.as_ref().is_none_or(|record| !record.another(path)));
        if let Some(id) = named.and_then(|identities| identities.identity(path)) { return id.to_owned(); }
        let mut id = fallback.clone(); let mut suffix = 1;
        // A slide that another program has added does not get the ID of one that was removed before.
        while metadata.as_ref().is_some_and(|metadata| metadata.ids.gone(&id) || metadata.identities.iter().any(|entry| entry.id == id)) || design_identities.as_ref().is_some_and(|identities| identities.has(&id)) { id = format!("{fallback}-native-{suffix}"); suffix += 1; }
        id
    };
    let roots = relationship_targets(package, "", "officeDocument")?;
    if roots.len() != 1 { return Err(Error::Invalid("expected one presentation part".into())); }
    let main = roots.values().next().unwrap();
    let types = parse(package.text("[Content_Types].xml")?)?;
    let content_type = types.root_element().children().find(|node| node.has_tag_name((CT, "Override")) && node.attribute("PartName") == Some(format!("/{main}").as_str())).and_then(|node| node.attribute("ContentType"));
    if content_type != Some("application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml") || package.parts().keys().any(|name| name.to_ascii_lowercase().ends_with("vbaproject.bin")) { return Err(Error::Unsupported("only non-macro Open XML PPTX presentations are supported".into())); }
    let presentation = parse(package.text(main)?)?;
    let size = child(presentation.root_element(), P, "sldSz").ok_or_else(|| Error::Unsupported("expected Transitional Open XML PPTX slide size".into()))?;
    let width = number(size, "cx", 0.0); let height = number(size, "cy", 0.0);
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 { return Err(Error::Invalid("invalid native slide dimensions".into())); }
    let (canvas, scaled) = crate::canvas::native_size(package, main, styles.is_some())?;
    if let Some(styles) = styles { if crate::canvas::native_size(package, main, false).ok().is_none_or(|(first, _)| first != canvas) { styles.looks.differ(); } }
    let scale = (f64::from(canvas.0) / width, f64::from(canvas.1) / height);
    let master_targets = relationship_targets(package, main, "slideMaster")?;
    let master_list = child(presentation.root_element(), P, "sldMasterIdLst").ok_or_else(|| Error::Unsupported("master list missing".into()))?;
    let mut masters = Vec::new(); let mut layouts = Vec::new(); let mut master_parts = Vec::new(); let mut layout_parts = Vec::new(); let mut warnings = Vec::new(); let mut theme = None;
    if !crate::provenance::other_versions(package)?.is_empty() { warnings.push(crate::provenance::OTHER_VERSION.to_owned()); }
    for node in master_list.children().filter(|node| node.has_tag_name((P, "sldMasterId"))) {
        let path = node.attribute((R, "id")).and_then(|id| master_targets.get(id)).ok_or_else(|| Error::Invalid("master relationship missing".into()))?;
        let master_id = identity(path, format!("master-{}", masters.len() + 1));
        let theme_targets = relationship_targets(package, path, "theme")?;
        let theme_path = theme_targets.values().next().ok_or_else(|| Error::Unsupported("master theme missing".into()))?;
        let (current_theme, other) = reading::touching(|| read_theme_telling(package, theme_path, styles.is_some(), &mut warnings));
        let current_theme = current_theme?;
        if let Some(styles) = styles.filter(|_| other) { styles.looks.differ(); }
        let (name, background, elements, binding) = read_part(package, path, master_id.clone(), scale, &[], &mut warnings, record.as_ref(), canvas, &current_theme, styles)?;
        if theme.is_none() { theme = Some(current_theme.clone()); }
        let override_theme = if crate::canonical::bytes(&theme)? != crate::canonical::bytes(&Some(&current_theme))? { Some(current_theme.clone()) } else { None };
        let master_xml = parse(package.text(path)?)?;
        let layout_list = child(master_xml.root_element(), P, "sldLayoutIdLst").ok_or_else(|| Error::Unsupported("master layout list missing".into()))?;
        let targets = relationship_targets(package, path, "slideLayout")?;
        for layout in layout_list.children().filter(|node| node.has_tag_name((P, "sldLayoutId"))) {
            let path = layout.attribute((R, "id")).and_then(|id| targets.get(id)).ok_or_else(|| Error::Invalid("layout relationship missing".into()))?;
            let id = identity(path, format!("layout-{}", layouts.len() + 1));
            let (name, background, elements, binding) = read_part(package, path, id.clone(), scale, &elements, &mut warnings, record.as_ref(), canvas, &current_theme, styles)?;
            let hide_master_graphics = matches!(parse(package.text(path)?)?.root_element().attribute("showMasterSp"), Some("0" | "false")).then_some(true);
            layouts.push(SlideLayout { id, name, master_id: master_id.clone(), source_id: Some(path.clone()), background, hide_master_graphics, elements }); layout_parts.push(binding);
        }
        masters.push(Master { id: master_id, name, background: background.unwrap_or_else(|| "@lt1".into()), elements, theme: override_theme }); master_parts.push(binding);
    }
    if let Some(identities) = &design_identities { identities.order(&mut layouts, &mut layout_parts); }
    let design = Design { theme: theme.unwrap_or_default(), masters, layouts };
    let paths = slide_paths(package)?;
    let mut slides = Vec::new(); let mut slide_parts = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let targets = relationship_targets(package, path, "slideLayout")?;
        let layout = targets.values().next().and_then(|path| layout_parts.iter().position(|entry| &entry.path == path)).map(|position| &design.layouts[position]).ok_or_else(|| Error::Unsupported("slide layout unavailable".into()))?;
        let id = identity(path, format!("slide-{}", index + 1));
        let slide_theme = crate::design::master_theme(&design, &layout.master_id);
        let (name, background, elements, binding) = read_slide(package, path, id.clone(), scale, layout, crate::design_presets::is_second(layout), &mut warnings, record.as_ref(), canvas, slide_theme, styles)?;
        let xml = parse(package.text(path)?)?;
        let note_targets = relationship_targets(package, path, "notesSlide")?;
        let mut notes_paragraphs = Vec::new();
        let notes = if let Some(path) = note_targets.values().next() {
            let document = parse(package.text(path)?)?;
            if part_color_map_unsupported(package, path) { warnings.push(color_mapping_warning(path)); }
            let _notes_scope = part_color_map(package, path).enter();
            let bodies: Vec<_> = document.descendants().filter(|node| node.has_tag_name((P, "sp")) && placeholder(*node).is_some_and(|ph| ph.kind == PlaceholderKind::Body)).filter_map(|node| child(node, P, "txBody")).collect();
            if note_targets.len() == 1 && bodies.len() == 1 {
                let body = bodies[0];
                let has_text = body.descendants().any(|node| node.has_tag_name((A, "t")) && node.text().is_some_and(|value| !value.is_empty()));
                let rich = body.children().filter(|node| node.has_tag_name((A, "p"))).any(|paragraph| paragraph.children().filter(|node| node.has_tag_name((A, "r"))).count() > 1)
                    || body.descendants().any(|node| node.has_tag_name((A, "fld")) || node.has_tag_name((A, "tabLst")) || node.has_tag_name((A, "buAutoNum")) || node.has_tag_name((A, "buChar")) || node.attribute("b") == Some("1") || node.attribute("i") == Some("1") || node.attribute("u") == Some("sng") || node.attribute("baseline").is_some() || node.has_tag_name((A, "highlight")));
                let rich = rich || body.descendants().any(|node| node.attribute("sz").is_some_and(|size| size != "1200")
                    || node.has_tag_name((A, "srgbClr")) && node.attribute("val") != Some("202525")
                    || node.has_tag_name((A, "schemeClr"))
                    || node.has_tag_name((A, "latin")) && node.attribute("typeface").is_some_and(|family| !["+mn-lt", "Aptos"].contains(&family))
                    || has_text && node.attribute("lang").is_some_and(|language| language != "ja-JP")
                    || has_text && ["marL", "indent", "lvl"].iter().any(|name| node.attribute(*name).is_some_and(|value| value != "0"))
                    || node.attribute("algn").is_some_and(|alignment| alignment != "l")
                    || node.has_tag_name((A, "spcBef")) || node.has_tag_name((A, "spcAft"))
                    || has_text && node.has_tag_name((A, "spcPts"))
                    || node.has_tag_name((A, "spcPct")) && node.attribute("val").and_then(|value| value.parse::<u32>().ok()) != Some(crate::rich_text::OPEN_PERCENT));
                if rich { match read_rich_paragraphs_with_limit(body, &Default::default(), &Default::default(), 8000) { Ok(value) => notes_paragraphs = value, Err(error) => warnings.push(format!("{path}: rich notes retained ({error})")) } }
            }
            bodies.into_iter().map(body_text).collect::<Vec<_>>().join("\n")
        } else { String::new() };
        let review = crate::review::read_slide(package, &binding, &elements)?;
        let hide_master_graphics = match styles { Some(_) => !show_master(xml.root_element()), None => xml.root_element().attribute("showMasterSp") == Some("0") };
        if let Some(styles) = styles.filter(|_| hide_master_graphics && xml.root_element().attribute("showMasterSp") != Some("0")) { styles.looks.differ(); }
        slides.push(Slide { id, title: name, background: background.clone().unwrap_or_else(|| "@lt1".into()), elements, notes, notes_paragraphs, layout_id: Some(layout.id.clone()), inherit_background: background.is_none(), hide_master_graphics, native_source_id: None, review });
        slide_parts.push(binding);
    }
    let title = package.parts().iter().filter(|(path, _)| path.starts_with("docProps/") && path.ends_with(".xml")).find_map(|(_, value)| std::str::from_utf8(value).ok().and_then(|value| parse(value).ok()).and_then(|document| document.descendants().find(|node| node.has_tag_name(("http://purl.org/dc/elements/1.1/", "title"))).and_then(|node| node.text()).map(str::to_owned)))
        .unwrap_or_else(|| slides.first().map(|slide| slide.title.clone()).unwrap_or_else(|| "Presentation".into()));
    let (embedded_fonts, font_inventory) = crate::fonts::read_native(package, main)?;
    if !font_inventory.is_empty() { warnings.push("Embedded fonts are retained. Only supported full fonts can be loaded, after license acknowledgement; other font encodings remain opaque.".into()); }
    let auxiliary_design = crate::native_design::read_auxiliary(package, main, &mut warnings, styles)?;
    let deck = Deck { version: 1, title: title.chars().take(120).collect(), width: canvas.0, height: canvas.1, slides, design: Some(design), embedded_fonts, auxiliary_design };
    warnings.extend(crate::fields::evaluation_warnings(&deck, None, "en-US"));
    validate_deck(&deck)?;
    warnings.insert(0, "Opened from standard PPTX XML. Unknown content is retained; unsupported edits are rejected. Preview is not Office visual parity.".into());
    let mut native = NativeDeck { deck, slides: slide_parts, masters: master_parts, layouts: layout_parts, warnings, metadata, differs: false, first: styles.is_none(), text_losses: BTreeMap::new(), shape_losses: BTreeMap::new(), backgrounds: BTreeMap::new() };
    if let Some(styles) = styles {
        native.differs = styles.looks.differs(); native.text_losses = styles.losses(); native.shape_losses = styles.looks.losses(); native.backgrounds = styles.looks.backgrounds();
        if !scaled { native.warnings.push(crate::canvas::scale_message(canvas, (width, height))); }
        let messages = crate::native_projection::approximations(&native)?;
        native.warnings.extend(messages);
    }
    Ok(native)
}

/// `after` has the elements of the part in the edited deck, once for every copy of it, and with them what the file shows there under the themes
/// and the layouts of that deck, where that is something else: a new color of the theme is no edit of a locked object.
#[allow(clippy::too_many_arguments)]
fn prepare_clipped_projection_edits(package: &Package, binding: &NativePart, before: &mut [Element], after: &[(&[Element], Option<&[Element]>)], scale: (f64, f64), canvas: (u32, u32), theme: &Theme, styles: Option<&TextStyles>) -> Result<()> {
    fn find<'a>(elements: &'a [Element], id: &str) -> Option<&'a Element> { elements.iter().find(|element| element.bounds().0 == id) }
    if after.is_empty() || !out_of_reach(before) { return Ok(()); }
    let _scope = part_color_map(package, &binding.path).enter();
    let _palette = Palette::enter_opt(styles.map(|styles| styles.looks.palette(package, &binding.path, theme)));
    let xml = parse(package.text(&binding.path)?)?;
    let ids = binding.nodes.iter().map(|(id, numeric)| (numeric.clone(), id.clone())).collect();
    for old in before {
        let (locked, hidden) = old.visual().map(|style| (style.locked, style.hidden)).unwrap_or_default();
        if (!locked && !hidden) || !matches!(old, Element::Rect { .. } | Element::Picture { .. }) && !(styles.is_some() && matches!(old, Element::Shape { .. } | Element::Connector { .. })) { continue; }
        let id = old.bounds().0.to_owned();
        let candidates = after.iter().map(|(elements, _)| find(elements, &id)).collect::<Vec<_>>();
        let mut unchanged = !candidates.is_empty();
        for (candidate, (_, shown)) in candidates.iter().zip(after) {
            match candidate { Some(new) => unchanged &= crate::canonical::bytes(shown.and_then(|shown| find(shown, &id)).unwrap_or(&*old))? == crate::canonical::bytes(new)?, None => unchanged = false }
        }
        if unchanged { continue; }
        let numeric = binding.nodes.get(&id).ok_or_else(|| Error::Invalid("native clipped projection identity missing".into()))?;
        let node = xml.descendants().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric.as_str())).ok_or_else(|| Error::Invalid("native clipped projection node missing".into()))?;
        let native = read_element(package, &binding.path, node, scale, &ids, &[], 0, theme, styles, None)?;
        let mut projected = native.clone();
        if normalize_native_frame(&mut projected, node, canvas, styles.is_some())?.is_none() { continue; }
        if candidates.is_empty() || candidates.iter().any(|candidate| candidate.is_none_or(|new| new.visual().is_some_and(|style| locked && style.locked || hidden && style.hidden))) { return Err(Error::Unsupported(format!("{}: normalized native projection {id} is locked or hidden; explicitly unlock/unhide before editing or removing it", binding.path))); }
        if candidates.len() != 1 { return Err(Error::Unsupported("explicit unlock of a clipped projection shared by native slide copies is not representable".into())); }
        *old = native;
    }
    Ok(())
}

/// Whether an object of a part is locked or hidden, as what is cut at the edge of the page is.
fn out_of_reach(elements: &[Element]) -> bool { elements.iter().any(|element| element.visual().is_some_and(|style| style.locked || style.hidden)) }

fn design_out_of_reach(design: &Design) -> bool { design.masters.iter().any(|master| out_of_reach(&master.elements)) || design.layouts.iter().any(|layout| out_of_reach(&layout.elements)) }

/// Keeps the two decks apart that say nowhere whether a layout leaves out the shapes of its master (`compared`). In one that was opened before layouts had
/// this setting, the file still has it. The first edit that sets it for some layout brings that of the others along. In any other deck somebody has taken it
/// away, and then one layout says that it shows these shapes.
pub(crate) fn settle_hidden(origin: &crate::document::ImportedOrigin, before: &Deck, deck: &mut Deck) -> Result<()> {
    let (Some(was), Some(now)) = (&before.design, deck.design.as_mut()) else { return Ok(()); };
    let says = |design: &Design| design.layouts.iter().any(|layout| layout.hide_master_graphics.is_some());
    match (says(was), says(now)) {
        (true, false) => {
            let shown = now.layouts.iter().position(|layout| was.layouts.iter().any(|before| before.id == layout.id && before.hides_master())).unwrap_or(0);
            if let Some(layout) = now.layouts.get_mut(shown) { layout.hide_master_graphics = Some(false); }
        }
        (false, true) => {
            let decoded = crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("invalid imported origin".into()))?);
            let (_, read) = decoded.native_for(Reading::of(origin))?;
            for layout in now.layouts.iter_mut().filter(|layout| layout.hide_master_graphics.is_none()) {
                layout.hide_master_graphics = read.deck.design.iter().flat_map(|design| &design.layouts).find(|before| before.id == layout.id).and_then(|before| before.hide_master_graphics);
            }
        }
        _ => {}
    }
    Ok(())
}

/// A deck as it compares with the one that its file reads as (`original`): what an earlier version did not know, and what the file does not
/// hold, is no edit of it.
fn compared(mut compatible: Deck, original: &Deck) -> Deck {
    if compatible.auxiliary_design.is_none() { compatible.auxiliary_design = original.auxiliary_design.clone(); }
    // A deck saved before font markers existed has none, and a marker on a slot the file specifies means nothing: compare what an edit changed.
    crate::theme_fonts::align_with_file(&mut compatible, original);
    // A deck opened before layouts carried `hide_master_graphics` has it nowhere, which is no edit of the file either (`settle_hidden`).
    if let (Some(design), Some(read)) = (compatible.design.as_mut(), original.design.as_ref()) {
        if design.layouts.iter().all(|layout| layout.hide_master_graphics.is_none()) {
            for layout in &mut design.layouts { layout.hide_master_graphics = read.layouts.iter().find(|before| before.id == layout.id).and_then(|before| before.hide_master_graphics); }
        }
    }
    for slide in &mut compatible.slides {
        let source = slide.native_source_id.as_deref().unwrap_or(&slide.id);
        if let Some(before) = original.slides.iter().find(|before| before.id == source) {
            if slide.notes_paragraphs.is_empty() && slide.notes == before.notes { slide.notes_paragraphs = before.notes_paragraphs.clone(); }
        }
        // The PPTX does not store `generated` (see `review::ElementAccessibility`), so the mark alone is no edit of the file.
        if let Some(review) = slide.review.as_mut() { for metadata in review.accessibility.values_mut() { metadata.generated = false; } }
    }
    compatible
}

/// `page_scale` for a deck that was read from this package.
pub(crate) fn deck_scale(package: &Package, deck: &Deck) -> Result<(f64, f64)> {
    let main = relationship_targets(package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    page_scale(package, &main, (deck.width, deck.height))
}

/// `prepare_clipped_projection_edits` for the masters and the layouts. `read` is the design as it was read, and `shown` as the file shows it
/// under the themes and the masters of the edited deck, where that is something else.
fn prepare_clipped_design_edits(package: &Package, original: &mut NativeDeck, design: Option<&Design>, shown: Option<&Design>, read: &Design, scale: (f64, f64), looks: Option<&TextStyles>) -> Result<()> {
    let canvas = (original.deck.width, original.deck.height);
    let (Some(before), Some(after)) = (original.deck.design.as_mut(), design) else { return Ok(()) };
    for binding in &original.masters {
        if let Some(master) = before.masters.iter_mut().find(|master| master.id == binding.id) {
            let now = shown.and_then(|shown| shown.masters.iter().find(|now| now.id == binding.id)).map(|now| now.elements.as_slice());
            let candidates: Vec<_> = after.masters.iter().filter(|master| master.id == binding.id).map(|master| (master.elements.as_slice(), now)).collect();
            prepare_clipped_projection_edits(package, binding, &mut master.elements, &candidates, scale, canvas, crate::design::master_theme(read, &binding.id), looks)?;
        }
    }
    for binding in &original.layouts {
        if let Some(layout) = before.layouts.iter_mut().find(|layout| layout.id == binding.id) {
            let now = shown.and_then(|shown| shown.layouts.iter().find(|now| now.id == binding.id)).map(|now| now.elements.as_slice());
            let candidates: Vec<_> = after.layouts.iter().filter(|layout| layout.id == binding.id).map(|layout| (layout.elements.as_slice(), now)).collect();
            prepare_clipped_projection_edits(package, binding, &mut layout.elements, &candidates, scale, canvas, crate::design::master_theme(read, &layout.master_id), looks)?;
        }
    }
    Ok(())
}

/// The design of a deck without its slides, whose pictures can be large. One empty slide stays: a deck has at least one.
fn design_only(deck: &Deck) -> Deck {
    let slides = deck.slides.iter().take(1).map(|slide| Slide {
        id: slide.id.clone(), title: slide.title.clone(), background: slide.background.clone(), elements: Vec::new(), notes: String::new(), notes_paragraphs: Vec::new(),
        layout_id: None, inherit_background: false, hide_master_graphics: false, native_source_id: None, review: None,
    }).collect();
    Deck { version: deck.version, title: deck.title.clone(), width: deck.width, height: deck.height, slides, design: deck.design.clone(), embedded_fonts: Vec::new(), auxiliary_design: deck.auxiliary_design.clone() }
}

/// The package of an origin with the masters and layouts of an edited deck, as a save writes them. It shows what the texts of the slides take
/// from them before the deck is saved.
pub(crate) struct DesignDraft { pub package: Package, original: NativeDeck, reading: Reading, pub parts: crate::native_save::DesignParts }

impl DesignDraft {
    /// The draft with the masters of the deck after an edit that has left the page as it was, and `before` is the deck before it. Its layouts are still those of
    /// the origin, but for new ones.
    pub(crate) fn masters(origin: &crate::origin_cache::Origin, reading: Reading, before: &Deck, deck: &Deck) -> Result<Self> {
        let (mut package, source) = origin.native_for(reading)?;
        let mut original = NativeDeck {
            deck: design_only(&source.deck), slides: Vec::new(), masters: source.masters.clone(), layouts: source.layouts.clone(), warnings: Vec::new(), metadata: None,
            differs: source.differs, first: source.first, text_losses: BTreeMap::new(), shape_losses: BTreeMap::new(), backgrounds: BTreeMap::new(),
        };
        let next = compared(design_only(deck), &original.deck);
        let scale = deck_scale(&package, &original.deck)?;
        let looks = (reading == Reading::Second).then(TextStyles::default);
        let read = original.deck.design.clone().unwrap_or_default();
        // As in `save_origin`, but for the slides. They count for what is remembered of it.
        let shown = if reading == Reading::Second { crate::environment::shown(origin, &source, deck)? } else { None };
        let designs = Deck { slides: Vec::new(), ..next.clone() };
        let expected = match shown.as_ref().filter(|_| design_out_of_reach(&read)) {
            Some(shown) => { let mut now = original.clone(); shown.expect(&mut now, &source, &designs)?; now.deck.design }
            None => None,
        };
        prepare_clipped_design_edits(&package, &mut original, next.design.as_ref(), expected.as_ref(), &read, scale, looks.as_ref())?;
        if let Some(shown) = shown { shown.expect(&mut original, &source, &designs)?; }
        let same_page = (deck.width, deck.height) == (original.deck.width, original.deck.height);
        let factor = before.design.as_ref().zip(next.design.as_ref()).map(|(before, after)| crate::canvas::text_factor_since(&read, before, after, same_page));
        let parts = crate::native_save::save_masters(&mut package, &original, &next, reading, factor)?;
        Ok(Self { package, original, reading, parts })
    }

    /// Writes the layouts, which may take values from the masters since.
    pub(crate) fn layouts(&mut self, deck: &Deck) -> Result<()> {
        let next = compared(design_only(deck), &self.original.deck);
        crate::native_save::save_layouts(&mut self.package, &self.original, &next, &self.parts, self.reading)
    }
}

pub(crate) fn save(bytes: Vec<u8>, reading: Reading, deck: &Deck, parts: &[crate::parts::state::PartInstance]) -> Result<Vec<u8>> {
    save_origin(&crate::origin_cache::Origin::new(bytes), reading, deck, parts).map(std::sync::Arc::unwrap_or_clone)
}

/// `save` for a decoded origin. The package is opened and read once for a request, and the deck saved last is remembered with its
/// result (see `origin_cache`): saving is a function of the package, the deck and which managed parts of the package are still as AISlide
/// wrote them.
pub(crate) fn save_origin(origin: &crate::origin_cache::Origin, reading: Reading, deck: &Deck, parts: &[crate::parts::state::PartInstance]) -> Result<std::sync::Arc<Vec<u8>>> {
    let _phase = crate::timing::span(crate::timing::Phase::Save);
    validate_deck(deck)?;
    let (mut package, source) = origin.native_for(reading)?;
    let _first = source.first.then(reading::OfFirst::begin);
    crate::native_projection::remember(origin.sha256(), reading, &package, &source)?;
    let original = &*source;
    let compatible = compared(deck.clone(), &original.deck);
    // Two canonical forms are equal when their digests are; the digest of the deck as read is kept with the origin.
    let unchanged = origin.native_deck_sha256(original)?;
    let mut changed = crate::origin_cache::digest(&crate::canonical::bytes(&compatible)?);
    if unchanged == changed { return Ok(std::sync::Arc::clone(origin.bytes())); }
    let managed = crate::parts::state::native_parts(parts, &package, original);
    if !managed.is_empty() || reading != Reading::First { changed = crate::origin_cache::digest(format!("{changed}{managed:?}{reading:?}").as_bytes()); }
    if let Some(saved) = origin.saved(&changed) { return Ok(saved); }
    #[cfg(test)]
    WRITES.with(|count| count.set(count.get() + 1));
    // Writing prepares the deck as read for the edits, so it works on its own copy.
    let mut original = NativeDeck::clone(original);
    for name in package.part_names().iter().filter(|name|name.starts_with("ppt/slides/") && name.ends_with(".xml")) {
        let xml=parse(package.text(name)?)?;
        if xml.descendants().any(|node|crate::interactive::office::static_fallback(node).is_some()) {
            return Err(Error::Unsupported("PowerPoint playback exports are read-only in AISlide; edit the static source PPTX and explicitly export its content add-ins again".into()));
        }
    }
    crate::review::ensure_native_write(&package, "native editing")?;
    let scale = deck_scale(&package, &original.deck)?;
    let canvas = (original.deck.width, original.deck.height);
    let looks = (reading == Reading::Second).then(TextStyles::default);
    let read = original.deck.design.clone().unwrap_or_default();
    // What the parts of the file show in this deck because of its themes and layouts is no edit of theirs.
    let shown = if reading == Reading::Second { crate::environment::shown(origin, &source, &compatible)? } else { None };
    let cut = design_out_of_reach(&read) || original.deck.slides.iter().any(|slide| out_of_reach(&slide.elements));
    let expected = match shown.as_ref().filter(|_| cut) {
        Some(shown) => { let mut now = original.clone(); let slides = shown.expect(&mut now, &source, &compatible)?; Some((now.deck.design.unwrap_or_default(), slides)) }
        None => None,
    };
    prepare_clipped_design_edits(&package, &mut original, compatible.design.as_ref(), expected.as_ref().map(|(design, _)| design), &read, scale, looks.as_ref())?;
    for binding in &original.slides {
        if let Some(slide) = original.deck.slides.iter_mut().find(|slide| slide.id == binding.id) {
            let now = |id: &str| expected.as_ref().and_then(|(_, slides)| slides.get(id)).map(|slide| slide.elements.as_slice());
            let candidates: Vec<_> = compatible.slides.iter().filter(|slide| slide.native_source_id.as_deref().unwrap_or(&slide.id) == binding.id).map(|slide| (slide.elements.as_slice(), now(&slide.id))).collect();
            let theme = crate::design::slide_theme(slide, Some(&read)).cloned().unwrap_or_default();
            prepare_clipped_projection_edits(&package, binding, &mut slide.elements, &candidates, scale, canvas, &theme, looks.as_ref())?;
        }
    }
    let slides = match shown { Some(shown) => shown.expect(&mut original, &source, &compatible)?, None => BTreeMap::new() };
    let saved = std::sync::Arc::new(crate::native_save::save(&mut package, &original, &slides, &compatible, &managed, reading)?);
    origin.remember_saved(changed, &saved);
    Ok(saved)
}