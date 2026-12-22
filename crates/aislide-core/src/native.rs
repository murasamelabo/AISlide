use crate::{design::{Design, Master, SlideLayout, Theme}, model::{Bullet, Connection, Crop, Deck, Element, Placeholder, PlaceholderKind, Slide, TextAlign, TextFormat, VerticalAlign, validate_deck}, package::Package, pptx::{parse, relationship_targets, slide_paths}, Error, Result};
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

#[derive(Clone)]
pub(crate) struct NativePart { pub path: String, pub id: String, pub nodes: BTreeMap<String, String> }
#[derive(Clone)]
pub(crate) struct NativeDeck { pub deck: Deck, pub slides: Vec<NativePart>, pub masters: Vec<NativePart>, pub layouts: Vec<NativePart>, pub warnings: Vec<String>, pub metadata: Option<crate::provenance::Metadata> }

pub(crate) fn child<'a>(node: Node<'a, '_>, namespace: &str, name: &str) -> Option<Node<'a, 'a>> { node.children().find(|node| node.has_tag_name((namespace, name))) }
fn number(node: Node<'_, '_>, attribute: &str, default: f64) -> f64 { node.attribute(attribute).and_then(|value| value.parse().ok()).unwrap_or(default) }
fn frame_coordinate(node: Node<'_, '_>, attribute: &str) -> Result<f64> {
    node.attribute(attribute).and_then(|value| value.parse::<i64>().ok()).map(|value| value as f64).ok_or_else(|| Error::Unsupported(format!("native frame {attribute} must be an integer EMU coordinate")))
}
pub(crate) fn properties<'a>(node: Node<'a, '_>) -> Option<Node<'a, 'a>> { node.children().find(|node| node.tag_name().namespace() == Some(P) && ["nvSpPr", "nvPicPr", "nvGraphicFramePr", "nvCxnSpPr", "nvGrpSpPr"].contains(&node.tag_name().name())).and_then(|node| child(node, P, "cNvPr")) }
fn transform<'a>(node: Node<'a, '_>) -> Option<Node<'a, 'a>> { child(node, P, "xfrm").or_else(|| child(node, P, if node.has_tag_name((P, "grpSp")) { "grpSpPr" } else { "spPr" }).and_then(|node| child(node, A, "xfrm"))) }
pub(crate) fn is_shape(node: Node<'_, '_>) -> bool { node.tag_name().namespace() == Some(P) && ["sp", "pic", "graphicFrame", "grpSp", "cxnSp"].contains(&node.tag_name().name()) }

fn frame_bounds(node: Node<'_, '_>, scale: (f64, f64), fallback: Option<[f64; 4]>) -> Result<[f64; 4]> {
    let Some(transform) = transform(node) else { return fallback.ok_or_else(|| Error::Unsupported("missing or unresolved inherited geometry".into())); };
    let (Some(offset), Some(extent)) = (child(transform, A, "off"), child(transform, A, "ext")) else { return fallback.ok_or_else(|| Error::Unsupported("missing or unresolved inherited geometry".into())); };
    let width = frame_coordinate(extent, "cx")?; let height = frame_coordinate(extent, "cy")?;
    let connector = node.has_tag_name((P, "cxnSp")) || connector_marker(node).is_some();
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

fn parent_part(pkg: &Package, path: &str, tag: &str) -> Option<(String, &'static str)> {
    let rel = |src: &str, kind| relationship_targets(pkg, src, kind).ok()?.into_values().next();
    match tag {
        "sld" => Some((rel(path, "slideLayout")?, "sldLayout")),
        "sldLayout" => Some((rel(path, "slideMaster").filter(|p| doc(pkg, p).is_some_and(|d| d.root_element().tag_name().name() == "sldMaster")).or_else(|| rel("", "officeDocument").and_then(|main| relationship_targets(pkg, &main, "slideMaster").ok()).and_then(|ms| ms.into_values().find(|m| relationship_targets(pkg, m, "slideLayout").ok().is_some_and(|l| l.values().any(|p| p == path)))))?, "sldMaster")),
        "notes" => Some((rel(path, "notesMaster")?, "notesMaster")),
        _ => None,
    }
}

fn color_map_step(pkg: &Package, p: &str, exp: Option<&str>, depth: u8) -> Option<(crate::design::ColorMap, bool)> {
    let d = (depth <= 2).then(|| doc(pkg, p)).flatten()?;
    let tag = d.root_element().tag_name().name();
    if exp.is_some_and(|e| tag != e) { return None; }
    let (m, pu) = match tag {
        "sldMaster" | "notesMaster" | "handoutMaster" => (Default::default(), false),
        _ => { let (t, e) = parent_part(pkg, p, tag)?; color_map_step(pkg, &t, Some(e), depth + 1)? }
    };
    let (map, u) = resolve_color_map(d.root_element(), m);
    Some((map, pu || u))
}

pub(crate) fn try_part_color_map(pkg: &Package, path: &str) -> Result<crate::design::ColorMap> { color_map_step(pkg, path, None, 0).filter(|(_, u)| !*u).map(|(m, _)| m).ok_or_else(|| Error::Unsupported("native color map hierarchy".into())) }
pub(crate) fn part_color_map(pkg: &Package, path: &str) -> crate::design::ColorMap { color_map_step(pkg, path, None, 0).map(|(m, _)| m).unwrap_or_default() }
pub(crate) fn enter_part_color_map(pkg: &Package, path: &str) -> crate::design::ColorMapGuard { crate::design::ColorMap::enter_opt(color_map_step(pkg, path, None, 0)) }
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
fn show_master(r: Node<'_, '_>) -> bool { !matches!(r.attribute("showMasterSp"), Some("0" | "false")) }

pub(crate) fn layout_remaps_master_artwork(package: &Package, lp: &str, mp: &str) -> bool {
    let (Some(lx), Some(mx)) = (doc(package, lp), doc(package, mp)) else { return true };
    let (lx, mx, mm) = (lx.root_element(), mx.root_element(), resolve_color_map(mx.root_element(), Default::default()).0); let lm = resolve_color_map(lx, mm).0;
    (bg_node(lx).is_none() && has_remapped_non_solid_bg(mx, mm, lm)) || (show_master(lx) && has_remapped_shapes(package, mp, mx, mm, lm))
}

pub(crate) fn slide_remaps_ancestor_artwork(package: &Package, sp: &str, lp: &str, mp: &str) -> bool {
    let (Some(sx), Some(lx), Some(mx)) = (doc(package, sp), doc(package, lp), doc(package, mp)) else { return true };
    let (sx, lx, mx, mm) = (sx.root_element(), lx.root_element(), mx.root_element(), resolve_color_map(mx.root_element(), Default::default()).0);
    let lm = resolve_color_map(lx, mm).0; let sm = resolve_color_map(sx, lm).0;
    let bg = bg_node(sx).is_none() && if bg_node(lx).is_some() { has_remapped_non_solid_bg(lx, lm, sm) } else { has_remapped_non_solid_bg(mx, mm, sm) };
    bg || has_remapped_shapes(package, lp, lx, lm, sm) || (show_master(sx) && show_master(lx) && has_remapped_shapes(package, mp, mx, mm, sm))
}

pub(crate) fn part_color_map_unsupported(pkg: &Package, path: &str) -> bool {
    let Some(d) = doc(pkg, path) else { return true };
    if unsupported_color_mapping(d.root_element()) { return true; }
    match d.root_element().tag_name().name() {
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

fn text_format(package: &Package, part: &str, body: Node<'_, '_>, template: Option<&Element>) -> Result<(f64, String, bool, TextFormat)> {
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
    for node in [run, first_paragraph.and_then(|node| child(node, A, "endParaRPr")), list.and_then(|node| child(node, A, "defRPr")), paragraph.and_then(|node| child(node, A, "defRPr"))].into_iter().flatten() {
        size = number(node, "sz", size * 75.0) / 75.0;
        shade = color(node, &shade);
        if let Some(value) = node.attribute("b") { bold = value == "1" || value == "true"; }
        if let Some(value) = node.attribute("i") { format.italic = value == "1" || value == "true"; }
        if let Some(value) = node.attribute("u") { format.underline = value != "none"; }
        if let Some(family) = child(node, A, "latin").and_then(|node| node.attribute("typeface")) { format.font_family = Some(match family { "+mj-lt" => "@major", "+mn-lt" => "@minor", value => value }.into()); }
        if let Some(id) = child(node, A, "hlinkClick").and_then(|node| node.attribute((R, "id"))) { format.hyperlink = hyperlink(package, part, id)?; }
    }
    if let Some(id) = first_run.and_then(|node| child(node, A, "hlinkClick")).and_then(|node| node.attribute((R, "id"))) {
        format.hyperlink = hyperlink(package, part, id)?;
    }
    format.inherit_layout = false;
    if let Ok(paragraphs) = paragraphs {
        let frame = crate::rich_text::RunStyle::frame(size, &shade, bold, &format);
        let complex = !(8.0..=120.0).contains(&size) || paragraphs.iter().any(|paragraph| {
            paragraph.runs.len() != 1 || paragraph.runs.iter().any(|run| run.style != frame || run.field.is_some())
                || paragraph.alignment.is_some_and(|alignment| alignment != format.alignment)
                || paragraph.bullet.is_some_and(|bullet| bullet != format.bullet)
                || paragraph.level.is_some() || paragraph.number_start.is_some() || !paragraph.tabs.is_empty()
                || paragraph.numbering.as_deref().is_some_and(|value| value != "arabicPeriod")
                || paragraph.bullet_character.as_deref().is_some_and(|value| value != "\u{2022}")
                || paragraph.margin_left.is_some_and(|value| value != if format.bullet == Bullet::None { 0 } else { (size * 9525.0).round() as i32 })
                || paragraph.indent.is_some_and(|value| value != if format.bullet == Bullet::None { 0 } else { (-size * 0.7 * 9525.0).round() as i32 })
                || paragraph.line_spacing.is_some_and(|value| value != crate::rich_text::Spacing::Percent(115000))
                || paragraph.space_before.is_some() || paragraph.space_after.is_some()
        });
        if complex {
            format.paragraphs = paragraphs;
            if !(8.0..=120.0).contains(&size) { size = inherited_style.font_size.unwrap_or(24.0).clamp(8.0, 120.0); }
        }
    }
    Ok((size, shade, bold, format))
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
        style.highlight = Some(if let Some(rgb) = child(highlight, A, "srgbClr").and_then(|node| node.attribute("val")) { rgb.into() }
            else if let Some(slot) = child(highlight, A, "schemeClr").and_then(|node| node.attribute("val")) { format!("@{}", crate::design::color_slot(slot)) }
            else { return Err(Error::Unsupported("native highlight color".into())); });
    }
    if let Some(family) = child(node, A, "latin").and_then(|node| node.attribute("typeface")) { style.font_family = Some(match family { "+mj-lt" => "@major", "+mn-lt" => "@minor", value => value }.into()); }
    style.validate()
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

fn names(tree: Node<'_, '_>, aliases: Option<&crate::provenance::Identity>) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new(); let mut used = BTreeSet::new();
    for node in tree.descendants().filter(|node| is_shape(*node) && !crate::interactive::office::in_playback_choice(*node)) {
        let props = properties(node).ok_or_else(|| Error::Unsupported("native shape has no identity".into()))?;
        let numeric = props.attribute("id").ok_or_else(|| Error::Invalid("native shape ID missing".into()))?;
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
    let (kind, categories, series, options) = crate::charts::read(&document, color)?;
    let [x, y, width, height] = bounds;
    Ok(Element::Chart { id, x, y, width, height, kind, categories, series, options })
}

fn read_element(package: &Package, part: &str, node: Node<'_, '_>, scale: (f64, f64), ids: &BTreeMap<String, String>, templates: &[Element], depth: usize, theme: &Theme) -> Result<Element> {
    let mut element = read_element_base(package, part, node, scale, ids, templates, depth, theme)?;
    let mut visual = crate::visual::read(node)?;
    if matches!(element, Element::Shape { .. }) {
        if let Some(style) = &mut visual { style.rotation = None; }
        if visual.as_ref() == Some(&crate::visual::VisualStyle::default()) { visual = None; }
    }
    if let Some(target) = element.visual_mut() { *target = visual; }
    // bodyPr insets are relative to the preset text rectangle; the model stores frame-relative padding.
    // A tiny shape whose insets already fill its text rectangle keeps the raw insets so it stays editable.
    let converted = match &element { Element::Shape { format: crate::model::TextFormat { padding: Some(insets), .. }, width, height, .. } => crate::model::frame_text_padding(&element, insets).filter(|padding| padding.validate(*width, *height).is_ok()), _ => None };
    if let (Some(converted), Element::Shape { format, .. }) = (converted, &mut element) { format.padding = Some(converted); }
    Ok(element)
}

fn read_element_base(package: &Package, part: &str, node: Node<'_, '_>, scale: (f64, f64), ids: &BTreeMap<String, String>, templates: &[Element], depth: usize, theme: &Theme) -> Result<Element> {
    if depth > 8 { return Err(Error::Limit("group nesting > 8".into())); }
    let numeric = properties(node).and_then(|node| node.attribute("id")).ok_or_else(|| Error::Invalid("shape identity".into()))?;
    let id = ids.get(numeric).ok_or_else(|| Error::Invalid("shape identity map".into()))?.clone();
    let ph = placeholder(node);
    let template = ph.as_ref().and_then(|ph| templates.iter().find(|element| matches!(element, Element::Text { format, .. } if format.placeholder.as_ref() == Some(ph))));
    let fallback = template.map(|element| { let (_, x, y, width, height) = element.bounds(); [x, y, width, height] });
    let xfrm = transform(node);
    if node.has_tag_name((P, "graphicFrame")) && xfrm.is_some_and(|transform| number(transform, "rot", 0.0) != 0.0 || matches!(transform.attribute("flipH"), Some("1" | "true"))) { return Err(Error::Unsupported("flipped or rotated native frame".into())); }
    let bounds = frame_bounds(node, scale, fallback)?;
    let [x, y, width, height] = bounds;
    if node.has_tag_name((P, "grpSp")) {
        let transform = xfrm.ok_or_else(|| Error::Unsupported("group transform".into()))?;
        let offset = child(transform, A, "chOff").ok_or_else(|| Error::Unsupported("group child origin".into()))?;
        let origin_x = frame_coordinate(offset, "x")? / 9525.0; let origin_y = frame_coordinate(offset, "y")? / 9525.0;
        if !origin_x.is_finite() || !origin_y.is_finite() || origin_x.abs() > 1e6 || origin_y.abs() > 1e6 { return Err(Error::Unsupported("group child origin exceeds supported range".into())); }
        let extent = child(transform, A, "chExt").ok_or_else(|| Error::Unsupported("group child extent".into()))?;
        let mut children = node.children().filter(|node| is_shape(*node)).map(|node| read_element(package, part, node, (1.0 / 9525.0, 1.0 / 9525.0), ids, &[], depth + 1, theme)).collect::<Result<Vec<_>>>()?;
        for element in &mut children {
            let (x,y) = match element {
                Element::Text {x,y,..} | Element::Rect {x,y,..} | Element::Polygon {x,y,..} | Element::Shape {x,y,..} | Element::Picture {x,y,..} | Element::Group {x,y,..} | Element::Connector {x,y,..} | Element::Table {x,y,..} | Element::Chart {x,y,..} => (x,y),
            };
            *x -= origin_x; *y -= origin_y;
        }
        return Ok(Element::Group { visual: None, id, x, y, width, height, view_width: frame_coordinate(extent, "cx")? / 9525.0, view_height: frame_coordinate(extent, "cy")? / 9525.0, children });
    }
    if node.has_tag_name((P, "pic")) {
        let fill = child(node, P, "blipFill").ok_or_else(|| Error::Unsupported("picture fill".into()))?;
        let reference = child(fill, A, "blip").and_then(|node| node.attribute((R, "embed"))).ok_or_else(|| Error::Unsupported("external or missing image".into()))?;
        let targets = relationship_targets(package, part, "image")?; let path = targets.get(reference).ok_or_else(|| Error::Invalid("image target missing".into()))?;
        let bytes = package.part(path)?;
        let mime_type = match image::guess_format(bytes) { Ok(image::ImageFormat::Png) => "image/png", Ok(image::ImageFormat::Jpeg) => "image/jpeg", _ => return Err(Error::Unsupported("non-raster picture".into())) }.into();
        let crop = child(fill, A, "srcRect").map(|node| Crop { left: number(node, "l", 0.0) / 100000.0, top: number(node, "t", 0.0) / 100000.0, right: number(node, "r", 0.0) / 100000.0, bottom: number(node, "b", 0.0) / 100000.0 }).unwrap_or_default();
        return Ok(Element::Picture { visual: None, svg: crate::vector::read_svg(package, part, node)?, id, x, y, width, height, base64: STANDARD.encode(bytes), mime_type, alt: properties(node).and_then(|node| node.attribute("descr")).unwrap_or("").into(), crop });
    }
    if node.has_tag_name((P, "cxnSp")) {
        let properties = child(node, P, "spPr").ok_or_else(|| Error::Unsupported("connector properties".into()))?;
        let line = child(properties, A, "ln");
        let flip_h = matches!(xfrm.and_then(|node| node.attribute("flipH")), Some("1" | "true"));
        let flip_v = matches!(xfrm.and_then(|node| node.attribute("flipV")), Some("1" | "true"));
        let connection = |name| node.descendants().find(|node| node.has_tag_name((A, name))).and_then(|node| Some(Connection { element_id: ids.get(node.attribute("id")?)?.clone(), site: number(node, "idx", 0.0) as u32 }));
        let custom = child(properties, A, "custGeom").is_some();
        let mut points = if let Some(geometry) = child(properties, A, "custGeom") {
            Some(custom_route_points(geometry)?)
        } else {
            let geometry = child(properties, A, "prstGeom").ok_or_else(|| Error::Unsupported("connector geometry".into()))?;
            let preset = geometry.attribute("prst").unwrap_or("");
            let allowed = match preset { "line" | "straightConnector1" | "bentConnector2" => 0, "bentConnector3" => 1, "bentConnector4" => 2, _ => return Err(Error::Unsupported("connector preset".into())) };
            let mut adjustments = BTreeMap::new();
            for guide in child(geometry, A, "avLst").into_iter().flat_map(|node| node.children()).filter(|node| node.is_element()) {
                let name = guide.attribute("name").unwrap_or("");
                let value = guide.attribute("fmla").and_then(|value| value.strip_prefix("val ")).and_then(|value| value.parse::<i64>().ok()).filter(|value| (0..=100000).contains(value));
                if !guide.has_tag_name((A, "gd")) || !["adj1", "adj2"][..allowed].contains(&name) || value.is_none() || adjustments.insert(name, value.unwrap_or_default() as f64 / 100000.0).is_some() { return Err(Error::Unsupported("connector adjustment formula".into())); }
            }
            if preset == "line" && !flip_h { None }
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
            for point in points { if flip_h { point[0] = ((1.0 - point[0]) * 1e6).round() / 1e6; } if flip_v { point[1] = ((1.0 - point[1]) * 1e6).round() / 1e6; } }
        }
        if custom {
            if let Some(extent) = xfrm.and_then(|node| child(node, A, "ext")) {
                for (axis, name) in [(0, "cx"), (1, "cy")] {
                    if number(extent, name, 0.0) == 0.0 { if let Some(points) = &mut points { for point in points { point[axis] = 0.0; } } }
                }
            }
        }
        let routing = points.map(|points| crate::model::ConnectorRouting { points, custom, start_arrow: line.and_then(|node| child(node, A, "headEnd")).is_some_and(|node| node.attribute("type") == Some("triangle")), dashed: line.and_then(|node| child(node, A, "prstDash")).is_some_and(|node| node.attribute("val") == Some("dash")) });
        return Ok(Element::Connector { visual: None, id, x, y, width, height, color: line.map_or_else(|| "@dk2".into(), |node| color(node, "@dk2")), stroke_width: line.map_or(1.0, |node| number(node, "w", 9525.0) / 9525.0), arrow: line.and_then(|node| child(node, A, "tailEnd")).is_some_and(|node| node.attribute("type").is_some_and(|value| value != "none")), flip_v: routing.is_none() && flip_v, start: connection("stCxn"), end: connection("endCxn"), routing });
    }
    if node.has_tag_name((P, "graphicFrame")) {
        if node.descendants().any(|node| node.has_tag_name((crate::chart_extended::NS, "chart"))) { return read_chart(package, part, node, id, bounds); }
        if let Some(table) = node.descendants().find(|node| node.has_tag_name((A, "tbl"))) {
            let (rows, font_size, format) = crate::table_format::read_native(table, width, height, theme)?;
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
        let routing = crate::model::ConnectorRouting { points, custom: true, start_arrow: line.and_then(|node| child(node, A, "headEnd")).is_some_and(|node| node.attribute("type").is_some_and(|value| value != "none")), dashed: line.and_then(|node| child(node, A, "prstDash")).is_some_and(|node| node.attribute("val") == Some("dash")) };
        return Ok(Element::Connector { visual: None, id, x, y, width, height, color: line.map_or_else(|| "@dk2".into(), |node| color(node, "@dk2")), stroke_width: line.map_or(1.0, |node| number(node, "w", 9525.0) / 9525.0), arrow: line.and_then(|node| child(node, A, "tailEnd")).is_some_and(|node| node.attribute("type").is_some_and(|value| value != "none")), flip_v: false, start: end("start"), end: end("end"), routing: Some(routing) });
    }
    let connection_geometry = properties.and_then(|node| child(node, A, "custGeom")).map(crate::vector::read_connection_geometry).transpose()?.flatten();
    let preset = connection_geometry.as_ref().map(|(preset, _, _)| preset.as_str()).or_else(|| properties.and_then(|node| child(node, A, "prstGeom")).and_then(|node| node.attribute("prst"))).unwrap_or("rect");
    let filled = properties.is_some_and(|node| child(node, A, "solidFill").is_some() || child(node, A, "gradFill").is_some());
    let line = properties.and_then(|node| child(node, A, "ln"));
    if let Some(geometry) = properties.and_then(|node| child(node, A, "custGeom")).filter(|_| connection_geometry.is_none()) {
        if crate::vector::native_requires_override(geometry) {
            if body.is_some() { return Err(Error::Unsupported("custom path text body".into())); }
            let path = crate::vector::read_path(geometry)?;
            return Ok(Element::Polygon { visual: None, id, x, y, width, height, points: path.points(), fill: properties.map(shape_fill).unwrap_or_else(|| "none".into()), stroke: line.map_or_else(|| "@dk1".into(), |node| color(node,"@dk1")), stroke_width: line.filter(|node| child(*node,A,"noFill").is_none()).map_or(0.0,|node| number(node,"w",9525.0)/9525.0) });
        }
        let paths: Vec<_> = child(geometry, A, "pathLst").into_iter().flat_map(|node| node.children()).filter(|node| node.has_tag_name((A, "path"))).collect();
        if paths.len() != 1 || body.is_some() { return Err(Error::Unsupported("complex custom geometry".into())); }
        let path = paths[0]; let path_width = number(path, "w", 0.0); let path_height = number(path, "h", 0.0);
        if path_width <= 0.0 || path_height <= 0.0 { return Err(Error::Unsupported("custom geometry coordinate space".into())); }
        let commands: Vec<_> = path.children().filter(|node| node.is_element()).collect();
        if !commands.first().is_some_and(|node| node.has_tag_name((A, "moveTo"))) || !commands.last().is_some_and(|node| node.has_tag_name((A, "close"))) { return Err(Error::Unsupported("open custom geometry".into())); }
        let mut points = Vec::new();
        for (index, command) in commands.iter().enumerate().take(commands.len() - 1) {
            if !command.has_tag_name((A, if index == 0 { "moveTo" } else { "lnTo" })) { return Err(Error::Unsupported("curved custom geometry".into())); }
            let point = child(*command, A, "pt").ok_or_else(|| Error::Unsupported("custom geometry point".into()))?;
            let coordinate = |name: &str| point.attribute(name).and_then(|value| value.parse::<f64>().ok()).ok_or_else(|| Error::Unsupported("formula custom geometry".into()));
            points.push([coordinate("x")? / path_width, coordinate("y")? / path_height]);
        }
        return Ok(Element::Polygon { visual: None, id, x, y, width, height, points, fill: properties.map(shape_fill).unwrap_or_else(|| "none".into()), stroke: line.map_or_else(|| "@dk1".into(), |node| color(node, "@dk1")), stroke_width: line.filter(|node| child(*node, A, "noFill").is_none()).map_or(0.0, |node| number(node, "w", 9525.0) / 9525.0) });
    }
    let tx_box = child(node, P, "nvSpPr").and_then(|node| child(node, P, "cNvSpPr")).and_then(|node| node.attribute("txBox")) == Some("1");
    if body.is_some() || ph.is_some() {
        let body = body.ok_or_else(|| Error::Unsupported("placeholder text body missing".into()))?;
        let text = body_text(body);
        let (font_size, shade, bold, mut format) = text_format(package, part, body, template)?;
        format.placeholder = ph;
        if (tx_box || format.placeholder.is_some() || (!filled && preset == "rect" && connection_geometry.is_none())) && format.padding.as_ref() == Some(&crate::model::TextPadding::default()) {
            format.padding = None;
        }
        if template.is_some() && xfrm.is_none() {
            let mut inherited = template.unwrap().clone();
            let matches = if let Element::Text { font_size: template_size, color, bold: template_bold, format: template_format, .. } = &inherited { *template_size == font_size && color == &shade && *template_bold == bold && crate::fields::same_inherited_format(template_format, &format) } else { false };
            if matches {
                format.inherit_layout = true;
                if let Element::Text { id: next_id, text: next_text, format: next_format, .. } = &mut inherited { *next_id = id; *next_text = text; *next_format = format; }
                return Ok(inherited);
            }
        }
        if tx_box || format.placeholder.is_some() || (!filled && preset == "rect" && connection_geometry.is_none()) {
            return Ok(Element::Text { visual: None, id, x, y, width, height, text, font_size, color: shade, bold, format });
        }
        return Ok(Element::Shape { visual: None, id, x, y, width, height, preset: preset.into(), fill: properties.map(shape_fill).unwrap_or_else(|| "@lt1".into()), stroke: line.map_or_else(|| "@dk1".into(), |node| color(node, "@dk1")), stroke_width: line.filter(|node| child(*node, A, "noFill").is_none()).map_or(0.0, |node| number(node, "w", 9525.0) / 9525.0), rotation: xfrm.map_or(0.0, |node| number(node, "rot", 0.0) / 60000.0), text, font_size, color: shade, bold, format });
    }
    if preset != "rect" || connection_geometry.is_some() { return Ok(Element::Shape { visual: None, id, x, y, width, height, preset: preset.into(), fill: properties.map(shape_fill).unwrap_or_else(|| "@lt1".into()), stroke: line.map_or_else(|| "@dk1".into(), |node| color(node, "@dk1")), stroke_width: line.map_or(0.0, |node| number(node, "w", 0.0) / 9525.0), rotation: xfrm.map_or(0.0, |node| number(node, "rot", 0.0) / 60000.0), text: String::new(), font_size: 24.0, color: "@dk1".into(), bold: false, format: TextFormat::default() }); }
    Ok(Element::Rect { visual: None, id, x, y, width, height, fill: properties.map(shape_fill).unwrap_or_else(|| "@lt1".into()) })
}

struct NativeFrameProjection { edges: [f64; 4], read_only: bool }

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

fn normalize_native_frame(element: &mut Element, node: Node<'_, '_>, canvas: (u32, u32)) -> Result<Option<NativeFrameProjection>> {
    let (_, x, y, width, height) = element.bounds();
    if ![x, y, width, height].iter().all(|value| value.is_finite()) || width <= 0.0 || height <= 0.0 { return Err(Error::Unsupported("native frame must be finite with positive extents".into())); }
    let canvas_width = f64::from(canvas.0); let canvas_height = f64::from(canvas.1);
    let edges = frame_overflow([x, y, width, height], canvas);
    if edges.iter().all(|amount| *amount == 0.0) { return Ok(None); }
    let overflow = edge_amounts(edges);
    let read_only = edges.iter().any(|amount| *amount >= 1.0);
    if read_only && (!supports_native_frame_clip(element, node) || width > 4096.0 || height > 4096.0) { return Err(Error::Unsupported(format!("native overflow ({overflow}); clipping requires a flat axis-aligned rectangle or stretched PNG/JPEG within 4096px; rotated, warped, grouped or otherwise unsupported geometry retained without preview"))); }
    let clipped_x = x.max(0.0); let clipped_y = y.max(0.0);
    let clipped_width = (x + width).min(canvas_width) - clipped_x; let clipped_height = (y + height).min(canvas_height) - clipped_y;
    if clipped_width <= 0.0 || clipped_height <= 0.0 { return Err(Error::Unsupported(format!("native overflow ({overflow}) leaves no visible frame; retained without preview"))); }
    if let Element::Picture { crop, .. } = element {
        crop.validate()?;
        let visible_width = 1.0 - crop.left - crop.right; let visible_height = 1.0 - crop.top - crop.bottom;
        crop.left += visible_width * (clipped_x - x) / width;
        crop.right += visible_width * (x + width - clipped_x - clipped_width) / width;
        crop.top += visible_height * (clipped_y - y) / height;
        crop.bottom += visible_height * (y + height - clipped_y - clipped_height) / height;
        crop.validate()?;
    }
    let (target_x, target_y, target_width, target_height) = match element {
        Element::Text { x, y, width, height, .. } | Element::Rect { x, y, width, height, .. } | Element::Polygon { x, y, width, height, .. } | Element::Shape { x, y, width, height, .. } | Element::Picture { x, y, width, height, .. } | Element::Group { x, y, width, height, .. } | Element::Connector { x, y, width, height, .. } | Element::Table { x, y, width, height, .. } | Element::Chart { x, y, width, height, .. } => (x, y, width, height),
    };
    *target_x = clipped_x; *target_y = clipped_y; *target_width = clipped_width; *target_height = clipped_height;
    if read_only { if let Some(visual) = element.visual_mut() { visual.get_or_insert_with(Default::default).locked = true; } }
    Ok(Some(NativeFrameProjection { edges, read_only }))
}

pub(crate) fn read_part(package: &Package, path: &str, id: String, scale: (f64, f64), templates: &[Element], warnings: &mut Vec<String>, metadata: Option<&crate::provenance::Metadata>, canvas: (u32, u32), theme: &Theme) -> Result<(String, Option<String>, Vec<Element>, NativePart)> {
    let tag = doc(package, path).map(|d| d.root_element().tag_name().name().to_owned()).unwrap_or_default();
    let color_map = part_color_map(package, path);
    if part_color_map_unsupported(package, path) { warnings.push(color_mapping_warning(path)); }
    let mapped = match (!templates.is_empty(), parent_part(package, path, &tag)) {
        (true, Some((p1, e1))) if part_color_map(package, &p1) != color_map => {
            let m_el = if e1 == "sldLayout" {
                let (mp, _) = parent_part(package, &p1, e1).ok_or_else(|| Error::Invalid("slide master missing".into()))?;
                read_part_with_map(package, &mp, String::new(), scale, &[], color_map, &mut Vec::new(), metadata, canvas, theme)?.2
            } else { Vec::new() };
            Some(read_part_with_map(package, &p1, String::new(), scale, &m_el, color_map, &mut Vec::new(), metadata, canvas, theme)?.2)
        }
        _ => None,
    };
    let (name, bg, mut elements, binding) = read_part_with_map(package, path, id, scale, mapped.as_deref().unwrap_or(templates), color_map, warnings, metadata, canvas, theme)?;
    if mapped.is_some() {
        for e in &mut elements { if let Element::Text { color, format, .. } = e { if format.inherit_layout && !templates.iter().any(|o| matches!(o, Element::Text { color: c, format: f, .. } if f.placeholder == format.placeholder && c == color)) { format.inherit_layout = false; } } }
    }
    Ok((name, bg.or_else(|| synthesized_bg(package, path)), elements, binding))
}

fn read_part_with_map(package: &Package, path: &str, id: String, scale: (f64, f64), templates: &[Element], color_map: crate::design::ColorMap, warnings: &mut Vec<String>, metadata: Option<&crate::provenance::Metadata>, canvas: (u32, u32), theme: &Theme) -> Result<(String, Option<String>, Vec<Element>, NativePart)> {
    let document = parse(package.text(path)?)?;
    let _scope = color_map.enter();
    let common = child(document.root_element(), P, "cSld").ok_or_else(|| Error::Invalid("native common slide data missing".into()))?;
    let tree = child(common, P, "spTree").ok_or_else(|| Error::Invalid("native shape tree missing".into()))?;
    let ids = names(tree, metadata.and_then(|metadata| metadata.identities.iter().find(|identity| identity.part == path)))?;
    let mut elements = Vec::new();
    let scope = match document.root_element().tag_name().name() { "sld" => "slide", "sldMaster" => "master", "sldLayout" => "layout", _ => "part" };
    for node in tree.children().filter(|node| node.is_element() && !["nvGrpSpPr", "grpSpPr", "extLst"].contains(&node.tag_name().name())) {
        let node=if let Some(fallback)=crate::interactive::office::static_fallback(node) {
            warnings.push(format!("{path}: AISlide content add-in shown using its inert native fallback; HTML was not executed. Playback exports are read-only in AISlide; edit the static source and export again."));
            fallback
        } else { node };
        let element_id = properties(node).and_then(|node| node.attribute("id")).and_then(|numeric| ids.get(numeric)).map(String::as_str).unwrap_or("unknown");
        let context = format!("{scope} {id}, {path}, element {element_id}");
        let result = if is_shape(node) { read_element(package, path, node, scale, &ids, templates, 0, theme) } else { Err(Error::Unsupported(node.tag_name().name().into())) };
        match result {
            Ok(mut element) => {
                if !document.root_element().has_tag_name((P, "sld")) { if let Element::Text { format, .. } = &mut element { format.inherit_layout = false; } }
                let mut projection = None;
                if !matches!(element, Element::Connector { .. }) {
                    match normalize_native_frame(&mut element, node, canvas) {
                        Ok(value) => projection = value,
                        Err(error) => { warnings.push(format!("{context}: retained unsupported object ({error})")); continue; }
                    }
                    if let Err(error) = crate::model::validate_elements(std::slice::from_ref(&element), (f64::from(canvas.0), f64::from(canvas.1)), 0, &mut BTreeSet::new(), &mut 0, &mut 0) {
                        let overflow = projection.as_ref().map(|projection| format!("; native overflow ({})", edge_amounts(projection.edges))).unwrap_or_default();
                        warnings.push(format!("{context}: retained unsupported object ({error}){overflow}; no editing projection")); continue;
                    }
                }
                if let Some(projection) = projection {
                    let mode = if projection.read_only { "clipped read-only frame (locked until explicit unlock)" } else { "subpixel frame normalized" };
                    warnings.push(format!("{context}: {mode} in disposable projection ({}); original XML retained", edge_amounts(projection.edges)));
                }
                elements.push(element);
            }
            Err(error) => {
                let overflow = frame_bounds(node, scale, None).ok().map(|bounds| frame_overflow(bounds, canvas)).filter(|edges| edges.iter().any(|amount| *amount > 0.0)).map(|edges| format!("; native overflow ({})", edge_amounts(edges))).unwrap_or_default();
                warnings.push(format!("{context}: retained unsupported object ({error}){overflow}"));
            }
        }
    }
    let available: BTreeSet<_> = elements.iter().map(|element| element.bounds().0.to_owned()).collect();
    for element in &mut elements {
        if let Element::Connector { start, end, .. } = element {
            for connection in [start, end] { if connection.as_ref().is_some_and(|connection| !available.contains(&connection.element_id)) { *connection = None; warnings.push(format!("{path}: connection to an unpreviewed object retained in source")); } }
        }
    }
    Ok((common.attribute("name").unwrap_or(&id).chars().take(100).collect(), background(document.root_element()), elements, NativePart { path: path.into(), id, nodes: ids.into_iter().map(|(numeric, id)| (id, numeric)).collect() }))
}

pub(crate) fn read_theme(package: &Package, path: &str) -> Result<Theme> {
    let document = parse(package.text(path)?)?;
    let root = document.root_element();
    let elements = child(root, A, "themeElements").ok_or_else(|| Error::Unsupported("theme elements missing".into()))?;
    let scheme = child(elements, A, "clrScheme").ok_or_else(|| Error::Unsupported("theme colors missing".into()))?;
    let mut theme = Theme::default(); theme.name = root.attribute("name").unwrap_or("Imported theme").chars().take(80).collect();
    for key in crate::design::COLOR_KEYS {
        let entry = child(scheme, A, key).ok_or_else(|| Error::Unsupported("theme color slot missing".into()))?;
        let rgb = child(entry, A, "srgbClr").and_then(|node| node.attribute("val")).or_else(|| child(entry, A, "sysClr").and_then(|node| node.attribute("lastClr"))).ok_or_else(|| Error::Unsupported("theme color representation".into()))?;
        theme.colors.insert(key.into(), rgb.into());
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

pub(crate) fn read(package: &Package) -> Result<NativeDeck> {
    #[cfg(test)]
    READS.with(|count| count.set(count.get() + 1));
    // As stored: the record names slides and objects here, and opening puts part images back within its own budget.
    let metadata = crate::provenance::read_stored(package)?.map(|(_, value)| value);
    let main = relationship_targets(package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    let design_identities = crate::native_design::read_identities(package, &main)?;
    let identity = |path: &str, fallback: String| {
        if let Some(id) = design_identities.as_ref().and_then(|metadata| metadata.identity(path)) { return id.to_owned(); }
        if let Some(entry) = metadata.as_ref().and_then(|metadata| metadata.identities.iter().find(|entry| entry.part == path)) { return entry.id.clone(); }
        let mut id = fallback.clone(); let mut suffix = 1;
        while metadata.as_ref().is_some_and(|metadata| metadata.identities.iter().any(|entry| entry.id == id)) { id = format!("{fallback}-native-{suffix}"); suffix += 1; }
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
    let canvas = crate::canvas::native_size(package, main)?;
    let scale = (f64::from(canvas.0) / width, f64::from(canvas.1) / height);
    let master_targets = relationship_targets(package, main, "slideMaster")?;
    let master_list = child(presentation.root_element(), P, "sldMasterIdLst").ok_or_else(|| Error::Unsupported("master list missing".into()))?;
    let mut masters = Vec::new(); let mut layouts = Vec::new(); let mut master_parts = Vec::new(); let mut layout_parts = Vec::new(); let mut warnings = Vec::new(); let mut theme = None;
    for node in master_list.children().filter(|node| node.has_tag_name((P, "sldMasterId"))) {
        let path = node.attribute((R, "id")).and_then(|id| master_targets.get(id)).ok_or_else(|| Error::Invalid("master relationship missing".into()))?;
        let master_id = identity(path, format!("master-{}", masters.len() + 1));
        let theme_targets = relationship_targets(package, path, "theme")?;
        let theme_path = theme_targets.values().next().ok_or_else(|| Error::Unsupported("master theme missing".into()))?;
        let current_theme = read_theme(package, theme_path)?;
        let (name, background, elements, binding) = read_part(package, path, master_id.clone(), scale, &[], &mut warnings, metadata.as_ref(), canvas, &current_theme)?;
        if theme.is_none() { theme = Some(current_theme.clone()); }
        let override_theme = if crate::canonical::bytes(&theme)? != crate::canonical::bytes(&Some(&current_theme))? { Some(current_theme.clone()) } else { None };
        let master_xml = parse(package.text(path)?)?;
        let layout_list = child(master_xml.root_element(), P, "sldLayoutIdLst").ok_or_else(|| Error::Unsupported("master layout list missing".into()))?;
        let targets = relationship_targets(package, path, "slideLayout")?;
        for layout in layout_list.children().filter(|node| node.has_tag_name((P, "sldLayoutId"))) {
            let path = layout.attribute((R, "id")).and_then(|id| targets.get(id)).ok_or_else(|| Error::Invalid("layout relationship missing".into()))?;
            let id = identity(path, format!("layout-{}", layouts.len() + 1));
            let (name, background, elements, binding) = read_part(package, path, id.clone(), scale, &elements, &mut warnings, metadata.as_ref(), canvas, &current_theme)?;
            layouts.push(SlideLayout { id, name, master_id: master_id.clone(), source_id: Some(path.clone()), background, elements }); layout_parts.push(binding);
        }
        masters.push(Master { id: master_id, name, background: background.unwrap_or_else(|| "@lt1".into()), elements, theme: override_theme }); master_parts.push(binding);
    }
    if let Some(identities) = &design_identities { identities.order(&master_parts, &mut layouts, &mut layout_parts)?; }
    let design = Design { theme: theme.unwrap_or_default(), masters, layouts };
    let paths = slide_paths(package)?;
    let mut slides = Vec::new(); let mut slide_parts = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let targets = relationship_targets(package, path, "slideLayout")?;
        let layout = targets.values().next().and_then(|path| layout_parts.iter().position(|entry| &entry.path == path)).map(|position| &design.layouts[position]).ok_or_else(|| Error::Unsupported("slide layout unavailable".into()))?;
        let id = identity(path, format!("slide-{}", index + 1));
        let slide_theme = design.masters.iter().find(|m| m.id == layout.master_id).and_then(|m| m.theme.as_ref()).unwrap_or(&design.theme);
        let (name, background, elements, binding) = read_part(package, path, id.clone(), scale, &layout.elements, &mut warnings, metadata.as_ref(), canvas, slide_theme)?;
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
                    || node.has_tag_name((A, "spcPct")) && node.attribute("val") != Some("115000"));
                if rich { match read_rich_paragraphs_with_limit(body, &Default::default(), &Default::default(), 8000) { Ok(value) => notes_paragraphs = value, Err(error) => warnings.push(format!("{path}: rich notes retained ({error})")) } }
            }
            bodies.into_iter().map(body_text).collect::<Vec<_>>().join("\n")
        } else { String::new() };
        let review = crate::review::read_slide(package, &binding, &elements)?;
        slides.push(Slide { id, title: name, background: background.clone().unwrap_or_else(|| "@lt1".into()), elements, notes, notes_paragraphs, layout_id: Some(layout.id.clone()), inherit_background: background.is_none(), hide_master_graphics: xml.root_element().attribute("showMasterSp") == Some("0"), native_source_id: None, review });
        slide_parts.push(binding);
    }
    let title = package.parts().iter().filter(|(path, _)| path.starts_with("docProps/") && path.ends_with(".xml")).find_map(|(_, value)| std::str::from_utf8(value).ok().and_then(|value| parse(value).ok()).and_then(|document| document.descendants().find(|node| node.has_tag_name(("http://purl.org/dc/elements/1.1/", "title"))).and_then(|node| node.text()).map(str::to_owned)))
        .unwrap_or_else(|| slides.first().map(|slide| slide.title.clone()).unwrap_or_else(|| "Presentation".into()));
    let (embedded_fonts, font_inventory) = crate::fonts::read_native(package, main)?;
    if !font_inventory.is_empty() { warnings.push("Embedded fonts are retained. Only supported full fonts can be loaded, after license acknowledgement; other font encodings remain opaque.".into()); }
    let auxiliary_design = crate::native_design::read_auxiliary(package, main, &mut warnings)?;
    let deck = Deck { version: 1, title: title.chars().take(120).collect(), width: canvas.0, height: canvas.1, slides, design: Some(design), embedded_fonts, auxiliary_design };
    warnings.extend(crate::fields::evaluation_warnings(&deck, None, "en-US"));
    validate_deck(&deck)?;
    warnings.insert(0, "Opened from standard PPTX XML. Unknown content is retained; unsupported edits are rejected. Preview is not Office visual parity.".into());
    Ok(NativeDeck { deck, slides: slide_parts, masters: master_parts, layouts: layout_parts, warnings, metadata })
}

fn prepare_clipped_projection_edits(package: &Package, binding: &NativePart, before: &mut [Element], after: &[&[Element]], scale: (f64, f64), canvas: (u32, u32)) -> Result<()> {
    if after.is_empty() || !before.iter().any(|element| element.visual().is_some_and(|style| style.locked || style.hidden)) { return Ok(()); }
    let _scope = part_color_map(package, &binding.path).enter();
    let xml = parse(package.text(&binding.path)?)?;
    let ids = binding.nodes.iter().map(|(id, numeric)| (numeric.clone(), id.clone())).collect();
    for old in before {
        let (locked, hidden) = old.visual().map(|style| (style.locked, style.hidden)).unwrap_or_default();
        if (!locked && !hidden) || !matches!(old, Element::Rect { .. } | Element::Picture { .. }) { continue; }
        let id = old.bounds().0.to_owned();
        let candidates = after.iter().map(|elements| elements.iter().find(|element| element.bounds().0 == id)).collect::<Vec<_>>();
        let mut unchanged = !candidates.is_empty();
        for candidate in &candidates { match candidate { Some(new) => unchanged &= crate::canonical::bytes(&*old)? == crate::canonical::bytes(new)?, None => unchanged = false } }
        if unchanged { continue; }
        let numeric = binding.nodes.get(&id).ok_or_else(|| Error::Invalid("native clipped projection identity missing".into()))?;
        let node = xml.descendants().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric.as_str())).ok_or_else(|| Error::Invalid("native clipped projection node missing".into()))?;
        let native = read_element(package, &binding.path, node, scale, &ids, &[], 0, &Theme::default())?;
        let mut projected = native.clone();
        if normalize_native_frame(&mut projected, node, canvas)?.is_none() { continue; }
        if candidates.is_empty() || candidates.iter().any(|candidate| candidate.is_none_or(|new| new.visual().is_some_and(|style| locked && style.locked || hidden && style.hidden))) { return Err(Error::Unsupported(format!("{}: normalized native projection {id} is locked or hidden; explicitly unlock/unhide before editing or removing it", binding.path))); }
        if candidates.len() != 1 { return Err(Error::Unsupported("explicit unlock of a clipped projection shared by native slide copies is not representable".into())); }
        *old = native;
    }
    Ok(())
}

pub(crate) fn save(bytes: Vec<u8>, deck: &Deck) -> Result<Vec<u8>> {
    save_origin(&crate::origin_cache::Origin::new(bytes), deck).map(std::sync::Arc::unwrap_or_clone)
}

/// `save` for a decoded origin. The package is opened and read once for a request, and the deck saved last is remembered with its
/// result (see `origin_cache`): saving is a function of the package and the deck alone.
pub(crate) fn save_origin(origin: &crate::origin_cache::Origin, deck: &Deck) -> Result<std::sync::Arc<Vec<u8>>> {
    let _phase = crate::timing::span(crate::timing::Phase::Save);
    validate_deck(deck)?;
    let (mut package, read) = origin.native()?;
    crate::native_projection::remember(origin.sha256(), &package, &read)?;
    let original = &*read;
    let mut compatible = deck.clone();
    if compatible.auxiliary_design.is_none() { compatible.auxiliary_design = original.deck.auxiliary_design.clone(); }
    // A deck saved before font markers existed has none, and a marker on a slot the file specifies means nothing: compare what an edit changed.
    crate::theme_fonts::align_with_file(&mut compatible, &original.deck);
    for slide in &mut compatible.slides {
        let source = slide.native_source_id.as_deref().unwrap_or(&slide.id);
        if let Some(before) = original.deck.slides.iter().find(|before| before.id == source) {
            if slide.notes_paragraphs.is_empty() && slide.notes == before.notes { slide.notes_paragraphs = before.notes_paragraphs.clone(); }
        }
        // The PPTX does not store `generated` (see `review::ElementAccessibility`), so the mark alone is no edit of the file.
        if let Some(review) = slide.review.as_mut() { for metadata in review.accessibility.values_mut() { metadata.generated = false; } }
    }
    // Two canonical forms are equal when their digests are; the digest of the deck as read is kept with the origin.
    let unchanged = origin.native_deck_sha256(original)?;
    let changed = crate::origin_cache::digest(&crate::canonical::bytes(&compatible)?);
    if unchanged == changed { return Ok(std::sync::Arc::clone(origin.bytes())); }
    if let Some(saved) = origin.saved(true, &changed) { return Ok(saved); }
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
    let main = relationship_targets(&package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    let presentation = parse(package.text(&main)?)?;
    let size = child(presentation.root_element(), P, "sldSz").ok_or_else(|| Error::Invalid("native slide dimensions missing".into()))?;
    let scale = (f64::from(original.deck.width) / number(size, "cx", 0.0), f64::from(original.deck.height) / number(size, "cy", 0.0));
    let canvas = (original.deck.width, original.deck.height);
    if let (Some(before), Some(after)) = (original.deck.design.as_mut(), compatible.design.as_ref()) {
        for binding in &original.masters {
            if let Some(master) = before.masters.iter_mut().find(|master| master.id == binding.id) {
                let candidates: Vec<&[Element]> = after.masters.iter().filter(|master| master.id == binding.id).map(|master| master.elements.as_slice()).collect();
                prepare_clipped_projection_edits(&package, binding, &mut master.elements, &candidates, scale, canvas)?;
            }
        }
        for binding in &original.layouts {
            if let Some(layout) = before.layouts.iter_mut().find(|layout| layout.id == binding.id) {
                let candidates: Vec<&[Element]> = after.layouts.iter().filter(|layout| layout.id == binding.id).map(|layout| layout.elements.as_slice()).collect();
                prepare_clipped_projection_edits(&package, binding, &mut layout.elements, &candidates, scale, canvas)?;
            }
        }
    }
    for binding in &original.slides {
        if let Some(slide) = original.deck.slides.iter_mut().find(|slide| slide.id == binding.id) {
            let candidates: Vec<&[Element]> = compatible.slides.iter().filter(|slide| slide.native_source_id.as_deref().unwrap_or(&slide.id) == binding.id).map(|slide| slide.elements.as_slice()).collect();
            prepare_clipped_projection_edits(&package, binding, &mut slide.elements, &candidates, scale, canvas)?;
        }
    }
    let saved = std::sync::Arc::new(crate::native_save::save(&mut package, &original, &compatible)?);
    origin.remember_saved(true, changed, &saved);
    Ok(saved)
}