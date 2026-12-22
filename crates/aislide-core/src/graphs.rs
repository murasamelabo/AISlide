use crate::{design::Theme, model::{Connection, Element, TextAlign, TextFormat, VerticalAlign, valid_color, valid_text, validate_elements}, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use geo::Intersects;
use std::collections::{BTreeMap, BTreeSet};

pub const WIDTH: f64 = 1152.0;
pub const HEIGHT: f64 = 512.0;
pub const CONTENT_TOP: f64 = 88.0;
pub const MAX_GROUPS: usize = 16;
pub const MAX_GROUP_DEPTH: usize = 4;
pub const MAX_NODES: usize = 48;
pub const MAX_EDGES: usize = 64;
pub const MAX_WAYPOINTS: usize = 16;
/// Longest `GraphIcon.alt` in Unicode scalars; every validator and the schema share it.
pub const ICON_ALT_MAX: usize = 500;
/// Text limits in Unicode scalars and the ID length in bytes; the validator, the schema and the catalog share them.
pub const ID_MAX: usize = 24;
pub const TITLE_MAX: usize = 80;
pub const SUBTITLE_MAX: usize = 120;
pub const NODE_LABEL_MAX: usize = 160;
pub const DETAIL_MAX: usize = 240;
pub const EDGE_LABEL_MAX: usize = 64;
pub const GROUP_LABEL_MAX: usize = 64;
/// Smallest node or group. A left or top edge may not exceed the canvas minus this size, so the shape still fits.
pub const MIN_WIDTH: f64 = 64.0;
pub const MIN_HEIGHT: f64 = 40.0;
const MAX_X: f64 = WIDTH - MIN_WIDTH;
const MAX_Y: f64 = HEIGHT - MIN_HEIGHT;
const RENDER_LAYOUT_VERSION: u32 = 3;
// The card padding floor of visual preflight (CONTAINER_PADDING). Node text gains it only where the measured text still fits.
pub(crate) const MINIMUM_PADDING: f64 = 8.0;

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphSpec {
    #[schemars(range(min = 1, max = 1))] pub version: u32,
    #[schemars(length(max = TITLE_MAX))] pub title: String,
    #[serde(default)]
    #[schemars(length(max = SUBTITLE_MAX))] pub subtitle: String,
    #[serde(default = "enabled", skip_serializing_if = "is_true")] pub show_title: bool,
    #[schemars(length(min = 1, max = MAX_NODES))] pub nodes: Vec<GraphNode>,
    #[serde(default)]
    #[schemars(length(max = MAX_EDGES))] pub edges: Vec<GraphEdge>,
    #[serde(default)]
    #[schemars(length(max = MAX_GROUPS))] pub groups: Vec<GraphGroup>,
}

impl GraphSpec {
    fn content_top(&self) -> f64 { if self.show_title { CONTENT_TOP } else { 0.0 } }
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphLayoutInput {
    pub version: u32,
    pub title: String,
    #[serde(default)] pub subtitle: String,
    #[serde(default = "enabled")] pub show_title: bool,
    #[serde(default = "grid_columns")]
    #[schemars(range(min = 1, max = 8))] pub columns: usize,
    #[schemars(length(min = 1, max = MAX_NODES))] pub nodes: Vec<GraphLayoutNode>,
    #[serde(default)]
    #[schemars(length(max = MAX_EDGES))] pub edges: Vec<GraphEdge>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphLayoutNode {
    pub id: String, pub label: String,
    #[serde(default)] pub detail: Option<String>,
    #[serde(default)] pub detail_font_size: Option<f64>,
    #[serde(default)] pub detail_fit: GraphDetailFit,
    #[serde(default)] pub text_align: Option<GraphTextAlign>,
    #[serde(default = "enabled")] pub heading_bold: bool,
    #[serde(default)] pub label_fit: GraphLabelFit,
    #[serde(default)] pub kind: NodeKind,
    #[serde(default)] pub presentation: GraphPresentation,
    #[serde(default = "node_width")] pub width: f64,
    #[serde(default = "node_height")] pub height: f64,
    #[serde(default = "paper")] pub fill: String,
    #[serde(default = "accent")] pub stroke: String,
    #[serde(default = "ink")] pub color: String,
    #[serde(default = "font_size")] pub font_size: f64,
    #[serde(default)] pub icon: Option<GraphIcon>,
}

fn grid_columns() -> usize { 3 }

pub fn layout_graph(input: &GraphLayoutInput) -> Result<GraphSpec> {
    if input.nodes.is_empty() || input.nodes.len() > MAX_NODES || input.edges.len() > MAX_EDGES {
        return Err(Error::Limit("graph requires 1-48 nodes and at most 64 edges".into()));
    }
    if !(1..=8).contains(&input.columns) { return Err(Error::Invalid("grid layout requires 1-8 columns".into())); }
    let spec = GraphSpec {
        version: input.version, title: input.title.clone(), subtitle: input.subtitle.clone(), show_title: input.show_title,
        nodes: input.nodes.iter().map(|node| GraphNode {
            id: node.id.clone(), label: node.label.clone(), detail: node.detail.clone(), detail_font_size: node.detail_font_size, detail_fit: node.detail_fit,
            text_align: node.text_align, heading_bold: node.heading_bold, label_fit: node.label_fit, kind: node.kind, presentation: node.presentation,
            x: 0.0, y: if input.show_title { CONTENT_TOP } else { 0.0 }, width: node.width, height: node.height,
            fill: node.fill.clone(), stroke: node.stroke.clone(), color: node.color.clone(), font_size: node.font_size,
            group: None, icon: node.icon.clone(),
        }).collect(),
        edges: input.edges.clone(), groups: Vec::new(),
    };
    transform(&spec, &[GraphOperation::Layout { columns: input.columns }])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GraphTextAlign { Left, Center, Right }

impl GraphTextAlign {
    fn alignment(self) -> TextAlign {
        match self { Self::Left => TextAlign::Left, Self::Center => TextAlign::Center, Self::Right => TextAlign::Right }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind { #[default] Rectangle, RoundedRectangle, Ellipse, Diamond, Cylinder, Cloud }
impl NodeKind {
    pub fn preset(self) -> &'static str {
        match self { Self::Rectangle => "rect", Self::RoundedRectangle => "roundRect", Self::Ellipse => "ellipse", Self::Diamond => "diamond", Self::Cylinder => "can", Self::Cloud => "cloud" }
    }
    /// The share of a node's width and of its height that stays free on each side of its label, so that the text keeps inside the outline.
    pub(crate) fn label_inset(self) -> f64 {
        match self { Self::Diamond => 0.24, Self::Ellipse | Self::Cloud => 0.18, _ => 0.1 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GraphPresentation { #[default] Card, Icon }
impl GraphPresentation {
    fn is_card(&self) -> bool { *self == Self::Card }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Port { #[default] Auto, Top, Left, Bottom, Right }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Route { #[default] Straight, Elbow, Manual }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Alignment { Left, Center, Right, Top, Middle, Bottom }

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum GraphOperation {
    PutNode { node: GraphNode },
    PutEdge { edge: GraphEdge },
    PutGroup { group: GraphGroup },
    Move { ids: Vec<String>, dx: f64, dy: f64 },
    Remove { ids: Vec<String> },
    Align { ids: Vec<String>, alignment: Alignment },
    Layout { columns: usize },
}

fn node_width() -> f64 { 176.0 }
fn node_height() -> f64 { 80.0 }
fn font_size() -> f64 { 18.0 }
fn paper() -> String { "@lt1".into() }
fn ink() -> String { "@dk1".into() }
fn accent() -> String { "@accent1".into() }
fn muted() -> String { "@dk2".into() }
fn surface() -> String { "@lt2".into() }
fn arrow() -> bool { true }
fn enabled() -> bool { true }
fn is_true(value: &bool) -> bool { *value }
fn midpoint() -> f64 { 0.5 }
fn label_gap() -> f64 { 8.0 }
fn badge_size() -> f64 { 24.0 }
fn badge_font_size() -> f64 { 12.0 }

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GraphLabelSide { #[default] Above, Below }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GraphLabelOverlap { #[default] Warn, Error }
impl GraphLabelOverlap {
    fn is_warn(&self) -> bool { *self == Self::Warn }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GraphLabelFit { #[default] Wrap, Shrink }
impl GraphLabelFit {
    fn is_wrap(&self) -> bool { *self == Self::Wrap }
}

/// How a node's `detail` meets a short last line. `wrap` (default) keeps the detail size and accepts the short line; `shrink` may reduce
/// the size by 0.5px steps, down to 12px, until the last line is no longer short, and reports `GRAPH_NODE_DETAIL_SHRUNK` when it did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GraphDetailFit { #[default] Wrap, Shrink }
impl GraphDetailFit {
    fn is_wrap(&self) -> bool { *self == Self::Wrap }
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphLabelPlacement {
    #[schemars(range(min = 0, max = 1))] pub position: f64,
    #[serde(default)] pub side: GraphLabelSide,
    #[serde(default = "label_gap")]
    #[schemars(range(min = 0, max = 128))] pub offset: f64,
    #[serde(default, skip_serializing_if = "GraphLabelOverlap::is_warn")] pub on_overlap: GraphLabelOverlap,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphBadge {
    #[schemars(range(min = 1, max = 99))] pub number: u16,
    #[serde(default = "midpoint")]
    #[schemars(range(min = 0, max = 1))] pub position: f64,
    #[serde(default = "badge_size")]
    #[schemars(range(min = 16, max = 64))] pub size: f64,
    #[serde(default = "badge_font_size")]
    #[schemars(range(min = 8, max = 32))] pub font_size: f64,
    #[serde(default = "paper")] pub fill: String,
    #[serde(default = "ink")] pub color: String,
}

/// Prepared PNG or JPEG icon or image as inline data.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphIcon {
    #[schemars(length(min = 1, max = crate::media::MAX_IMAGE_BASE64_LEN))] pub base64: String,
    #[schemars(extend("enum" = ["image/png", "image/jpeg"]))] pub mime_type: String,
    #[serde(default)] #[schemars(length(max = ICON_ALT_MAX))] pub alt: String,
    /// `true` marks the picture drawn from this icon decorative, which add_part, update_part, add_graph and update_graph record on the
    /// picture's accessibility settings each time the part is drawn. A decorative picture has no description, so `alt` must be empty.
    /// An empty `alt` without `decorative` is still reported by check_accessibility as `image_alt_missing`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub decorative: bool,
}

pub fn create_icon(base64: String, mime_type: &str, alt: &str) -> Result<GraphIcon> {
    valid_text(alt, ICON_ALT_MAX)?;
    let (base64, mime_type) = crate::media::icon_raster(base64, mime_type)?;
    Ok(GraphIcon { base64, mime_type, alt: alt.into(), decorative: false })
}

/// The checks every part applies to an icon or image of its definition.
pub(crate) fn validate_icon(icon: &GraphIcon) -> Result<()> {
    valid_text(&icon.alt, ICON_ALT_MAX)?;
    if icon.decorative && !icon.alt.trim().is_empty() { return Err(Error::Invalid("icon decorative:true requires an empty alt; a decorative picture has no description".into())); }
    Ok(())
}

thread_local! { static DECORATIVE: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) }; }

/// Runs `render` and returns the IDs of the pictures it drew from icons that declare `decorative`.
pub(crate) fn with_decorative_pictures<T>(render: impl FnOnce() -> T) -> (T, Vec<String>) {
    let outer = DECORATIVE.with(|records| records.replace(Some(Vec::new())));
    let value = render();
    let records = DECORATIVE.with(|records| records.replace(outer)).unwrap_or_default();
    (value, records)
}

/// The picture of an icon or image of a part definition, noted when the definition declares it decorative.
pub(crate) fn icon_element(id: &str, icon: &GraphIcon) -> Result<Element> {
    let picture = crate::media::create_picture(id, icon.base64.clone(), &icon.mime_type, &icon.alt)?;
    if icon.decorative { DECORATIVE.with(|records| if let Some(records) = records.borrow_mut().as_mut() { records.push(id.into()); }); }
    Ok(picture)
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphNode {
    #[schemars(length(min = 1, max = ID_MAX))] pub id: String,
    #[schemars(length(max = NODE_LABEL_MAX))] pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = DETAIL_MAX))] pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 12, max = 40))] pub detail_font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "GraphDetailFit::is_wrap")] pub detail_fit: GraphDetailFit,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub text_align: Option<GraphTextAlign>,
    #[serde(default = "enabled", skip_serializing_if = "is_true")] pub heading_bold: bool,
    #[serde(default, skip_serializing_if = "GraphLabelFit::is_wrap")] pub label_fit: GraphLabelFit,
    #[serde(default)] pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "GraphPresentation::is_card")] pub presentation: GraphPresentation,
    /// Left edge; `x + width` may not exceed the canvas width of 1152.
    #[schemars(range(min = 0, max = MAX_X))] pub x: f64,
    /// Top edge; at least 88 (the title band) unless `show_title` is false, and `y + height` may not exceed the canvas height of 512.
    #[schemars(range(min = 0, max = MAX_Y))] pub y: f64,
    #[serde(default = "node_width")]
    #[schemars(range(min = MIN_WIDTH, max = WIDTH))] pub width: f64,
    #[serde(default = "node_height")]
    #[schemars(range(min = MIN_HEIGHT, max = HEIGHT))] pub height: f64,
    #[serde(default = "paper")] pub fill: String,
    #[serde(default = "accent")] pub stroke: String,
    #[serde(default = "ink")] pub color: String,
    #[serde(default = "font_size")]
    #[schemars(range(min = 12, max = 40))] pub font_size: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub icon: Option<GraphIcon>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphEdge {
    #[schemars(length(min = 1, max = ID_MAX))] pub id: String,
    pub source: String, pub target: String,
    #[serde(default)] pub source_port: Port,
    #[serde(default)] pub target_port: Port,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -0.5, max = 0.5))] pub source_offset: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -0.5, max = 0.5))] pub target_offset: Option<f64>,
    #[serde(default)]
    #[schemars(length(max = EDGE_LABEL_MAX))] pub label: String,
    #[serde(default)] pub route: Route,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(schema_with = "waypoints_schema")] pub waypoints: Vec<[f64; 2]>,
    #[serde(default = "muted")] pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.5, max = 12))] pub stroke_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub label_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 8, max = 40))] pub label_font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub label_placement: Option<GraphLabelPlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub badge: Option<GraphBadge>,
    #[serde(default = "arrow")] pub arrow: bool,
    #[serde(default)] pub start_arrow: bool,
    #[serde(default)] pub dashed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GraphGroup {
    #[schemars(length(min = 1, max = ID_MAX))] pub id: String,
    #[schemars(length(max = GROUP_LABEL_MAX))] pub label: String,
    /// Left edge; `x + width` may not exceed the canvas width of 1152.
    #[schemars(range(min = 0, max = MAX_X))] pub x: f64,
    /// Top edge; at least 88 (the title band) unless `show_title` is false, and `y + height` may not exceed the canvas height of 512.
    #[schemars(range(min = 0, max = MAX_Y))] pub y: f64,
    #[schemars(range(min = MIN_WIDTH, max = WIDTH))] pub width: f64,
    #[schemars(range(min = MIN_HEIGHT, max = HEIGHT))] pub height: f64,
    #[serde(default = "surface")] pub fill: String,
    #[serde(default = "muted")] pub stroke: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 64))] pub padding: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 20, max = 128))] pub header_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 8, max = 32))] pub header_font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub header_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub icon: Option<GraphIcon>,
}

impl GraphGroup {
    fn padding(&self) -> f64 { self.padding.unwrap_or(8.0) }
    fn header_height(&self) -> f64 { self.header_height.unwrap_or(40.0) }
    fn header_font_size(&self) -> f64 { self.header_font_size.unwrap_or(18.0) }
}

/// Manual route points in graph coordinates: x within the canvas width and y within the canvas height (from 88 while the title band is shown).
fn waypoints_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "array", "maxItems": MAX_WAYPOINTS,
        "items": {
            "type": "array", "minItems": 2, "maxItems": 2, "items": false,
            "prefixItems": [{"type": "number", "minimum": 0, "maximum": WIDTH}, {"type": "number", "minimum": 0, "maximum": HEIGHT}]
        }
    })
}

fn identity(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > ID_MAX || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) {
        return Err(Error::Invalid("graph IDs require 1-24 ASCII letters, digits, hyphens or underscores".into()));
    }
    Ok(())
}

/// Why a frame does not fit the 1152x512 canvas, with the values it was given; `None` when it fits. Every violated condition is named.
fn bounds_violation(x: f64, y: f64, width: f64, height: f64, content_top: f64) -> Option<String> {
    if [x, y, width, height].iter().any(|value| !value.is_finite()) { return Some("x, y, width and height must be finite numbers".into()); }
    let mut found = Vec::new();
    if x < 0.0 { found.push(format!("x {x} is left of the canvas (x must be at least 0)")); }
    if y < content_top { found.push(format!("y {y} is above the content top {content_top}{}", if content_top > 0.0 { " (the title band covers y 0-88; set show_title to false to start at 0)" } else { "" })); }
    if width < MIN_WIDTH { found.push(format!("width {width} is below the minimum {MIN_WIDTH}")); }
    if height < MIN_HEIGHT { found.push(format!("height {height} is below the minimum {MIN_HEIGHT}")); }
    if x + width > WIDTH { found.push(format!("x + width = {} exceeds the canvas width {WIDTH}", x + width)); }
    if y + height > HEIGHT { found.push(format!("y + height = {} exceeds the canvas height {HEIGHT}", y + height)); }
    (!found.is_empty()).then(|| found.join("; "))
}

fn bounds_message(kind: &str, id: &str, frame: [f64; 4], content_top: f64) -> Option<String> {
    bounds_violation(frame[0], frame[1], frame[2], frame[3], content_top).map(|reason| format!("graph {kind} '{id}' does not fit the 1152x512 canvas: {reason}"))
}

fn bounds(kind: &str, id: &str, frame: [f64; 4], content_top: f64) -> Result<()> {
    bounds_message(kind, id, frame, content_top).map_or(Ok(()), |message| Err(Error::Invalid(message)))
}

/// The first group or node, in the order `validate` checks them, whose frame does not fit the canvas: where it is in the graph (a JSON
/// Pointer such as `/nodes/0`) and the message that `validate` reports for it.
pub(crate) fn first_frame_violation(spec: &GraphSpec) -> Option<(String, String)> {
    let top = spec.content_top();
    spec.groups.iter().enumerate().map(|(index, group)| (format!("/groups/{index}"), "group", &group.id, [group.x, group.y, group.width, group.height]))
        .chain(spec.nodes.iter().enumerate().map(|(index, node)| (format!("/nodes/{index}"), "node", &node.id, [node.x, node.y, node.width, node.height])))
        .find_map(|(pointer, kind, id, frame)| bounds_message(kind, id, frame, top).map(|message| (pointer, message)))
}

fn group_ancestors<'a>(spec: &'a GraphSpec, mut parent: Option<&'a str>) -> Result<Vec<usize>> {
    let mut ancestors = Vec::new();
    while let Some(id) = parent {
        let index = spec.groups.iter().position(|group| group.id == id).ok_or_else(|| Error::Invalid("unknown graph parent group".into()))?;
        if ancestors.contains(&index) { return Err(Error::Invalid("graph group parent cycle".into())); }
        ancestors.push(index);
        if ancestors.len() > MAX_GROUP_DEPTH { return Err(Error::Limit("graph group depth exceeds 4".into())); }
        parent = spec.groups[index].parent.as_deref();
    }
    Ok(ancestors)
}

fn ordered_group_indices(spec: &GraphSpec) -> Result<Vec<usize>> {
    let mut indices = spec.groups.iter().enumerate().map(|(index, group)| Ok((index, group_ancestors(spec, Some(&group.id))?.len()))).collect::<Result<Vec<_>>>()?;
    indices.sort_by_key(|entry| entry.1);
    Ok(indices.into_iter().map(|entry| entry.0).collect())
}

fn contains(region: &GraphGroup, rect: [f64; 4]) -> bool {
    let [x, y, width, height] = rect;
    x >= region.x + region.padding() && y >= region.y + region.header_height() && x + width <= region.x + region.width - region.padding() && y + height <= region.y + region.height - region.padding()
}

fn containment_error(kind: &str, id: &str, region: &GraphGroup, rect: [f64; 4]) -> Error {
    let [x, y, width, height] = rect;
    let owner = if kind == "node" { "group" } else { "parent" };
    Error::Invalid(format!(
        "graph {kind} must fit inside its {owner} below the group label: '{id}' in group '{}'; required x >= {}, y >= {}, right <= {}, bottom <= {}; actual x={x}, y={y}, width={width}, height={height}; padding={}, header_height={}",
        region.id, region.x + region.padding(), region.y + region.header_height(),
        region.x + region.width - region.padding(), region.y + region.height - region.padding(),
        region.padding(), region.header_height()
    ))
}

// The height reserved for the text of an icon node under its icon. Each line of the label and the detail counts 1.25 times its size, and a
// label without detail two such lines. With a theme, a heading or a detail that wraps by itself at the width of the node counts what it
// measures where that is more (issue 143): the lines of the spec alone gave a wrapped text the room of one line and the icon the rest. A
// heading that `label_fit: "shrink"` keeps on one line is not measured at the size it is asked at.
fn icon_text_height(node: &GraphNode, theme: Option<&Theme>) -> f64 {
    let Some(detail) = &node.detail else { return node.font_size * 2.5; };
    let measured = |text: &str, size: f64, bold: bool| theme.and_then(|theme| crate::layout::graph_text_metrics(text, node.width - 8.0, 4096.0, size, bold, theme).ok()).map_or(0.0, |(metrics, _)| f64::from(metrics.measured_height));
    let shrunk_to_one_line = node.label_fit == GraphLabelFit::Shrink && !node.label.contains('\n') && !node.label.contains('\r');
    let heading = (node.font_size * 1.25 * node.label.lines().count().max(1) as f64).max(if shrunk_to_one_line { 0.0 } else { measured(&node.label, node.font_size, node.heading_bold) });
    heading + 8.0 + (detail_size(node) * 1.25 * detail.lines().count().max(1) as f64).max(measured(detail, detail_size(node), false))
}

// Without a theme this is the height from the lines of the spec, which `validate` requires to be positive. With one, the icon gives way to
// text that wraps, down to 24px (or to the height from the lines where that is less): below that the icon is no longer legible, and the
// text is reported as not fitting instead.
fn icon_height(node: &GraphNode, theme: Option<&Theme>) -> f64 {
    let available = |text_height: f64| (node.height * 0.55).min(node.height - 16.0 - text_height).min(96.0);
    let by_lines = available(icon_text_height(node, None));
    if theme.is_none() { by_lines } else { available(icon_text_height(node, theme)).max(by_lines.min(24.0)) }
}

fn detail_size(node: &GraphNode) -> f64 { node.detail_font_size.unwrap_or((node.font_size * 0.8).max(12.0)) }

pub fn validate(spec: &GraphSpec) -> Result<()> {
    if spec.version != 1 { return Err(Error::Unsupported("graph version".into())); }
    valid_text(&spec.title, TITLE_MAX)?; valid_text(&spec.subtitle, SUBTITLE_MAX)?;
    if spec.nodes.is_empty() || spec.nodes.len() > MAX_NODES || spec.edges.len() > MAX_EDGES || spec.groups.len() > MAX_GROUPS { return Err(Error::Limit("graph requires 1-48 nodes, at most 64 edges and 16 groups".into())); }
    if spec.nodes.iter().filter_map(|node| node.icon.as_ref()).chain(spec.groups.iter().filter_map(|group| group.icon.as_ref())).fold(0usize, |total, icon| total.saturating_add(icon.base64.len())) > 3 * 1024 * 1024 {
        return Err(Error::Limit("graph icon data exceeds the 3 MiB encoded image budget".into()));
    }
    let mut ids = BTreeSet::new();
    for region in &spec.groups {
        identity(&region.id)?; valid_text(&region.label, GROUP_LABEL_MAX)?;
        if !ids.insert(&region.id) { return Err(Error::Invalid("duplicate graph ID".into())); }
        bounds("group", &region.id, [region.x, region.y, region.width, region.height], spec.content_top())?;
        valid_color(&region.fill)?; valid_color(&region.stroke)?;
        if let Some(color) = &region.header_color { valid_color(color)?; }
        if !region.padding().is_finite() || !(0.0..=64.0).contains(&region.padding())
            || !region.header_height().is_finite() || !(20.0..=128.0).contains(&region.header_height())
            || !region.header_font_size().is_finite() || !(8.0..=32.0).contains(&region.header_font_size())
            || region.padding() * 2.0 + 8.0 >= region.width
            || (region.padding.is_some() || region.header_height.is_some()) && region.header_height() + region.padding() >= region.height
            || region.header_font_size() * 1.25 > region.header_height() - 12.0 {
            return Err(Error::Invalid("graph group padding/header must be finite, in range, and leave room for its label and content".into()));
        }
    }
    ordered_group_indices(spec)?;
    for region in &spec.groups {
        if let Some(parent) = &region.parent {
            let ancestor = spec.groups.iter().find(|group| &group.id == parent).ok_or_else(|| Error::Invalid("unknown graph parent group".into()))?;
            if !contains(ancestor, [region.x, region.y, region.width, region.height]) { return Err(containment_error("group", &region.id, ancestor, [region.x, region.y, region.width, region.height])); }
        }
        if let Some(icon) = &region.icon {
            validate_icon(icon)?;
            crate::media::inspect_raster(&icon.base64, &icon.mime_type)?;
        }
    }
    for node in &spec.nodes {
        identity(&node.id)?; valid_text(&node.label, NODE_LABEL_MAX)?;
        if !ids.insert(&node.id) { return Err(Error::Invalid("duplicate graph ID".into())); }
        bounds("node", &node.id, [node.x, node.y, node.width, node.height], spec.content_top())?;
        valid_color(&node.fill)?; valid_color(&node.stroke)?; valid_color(&node.color)?;
        if !node.font_size.is_finite() || !(12.0..=40.0).contains(&node.font_size) { return Err(Error::Invalid("graph font size must be 12-40".into())); }
        if let Some(detail) = &node.detail {
            valid_text(detail, DETAIL_MAX)?;
            if detail.trim().is_empty() { return Err(Error::Invalid("graph detail must be nonempty when supplied".into())); }
        }
        if let Some(size) = node.detail_font_size {
            if node.detail.is_none() || !size.is_finite() || !(12.0..=40.0).contains(&size) || size > node.font_size {
                return Err(Error::Invalid("graph detail_font_size requires detail and must be finite, 12-40 and no larger than font_size".into()));
            }
        }
        if node.presentation == GraphPresentation::Icon && (node.icon.is_none() || icon_height(node, None) <= 0.0) { return Err(Error::Invalid("icon presentation requires an icon and room for an image, gap and two-line label".into())); }
        if let Some(icon) = &node.icon {
            validate_icon(icon)?;
            crate::media::inspect_raster(&icon.base64, &icon.mime_type)?;
        }
        if let Some(parent) = &node.group {
            let region = spec.groups.iter().find(|region| &region.id == parent).ok_or_else(|| Error::Invalid("unknown graph group".into()))?;
            if !contains(region, [node.x, node.y, node.width, node.height]) { return Err(containment_error("node", &node.id, region, [node.x, node.y, node.width, node.height])); }
        }
    }
    for edge in &spec.edges {
        identity(&edge.id)?; valid_text(&edge.label, EDGE_LABEL_MAX)?; valid_color(&edge.color)?;
        if let Some(color) = &edge.label_color { valid_color(color)?; }
        if edge.stroke_width.is_some_and(|value| !value.is_finite() || !(0.5..=12.0).contains(&value)) {
            return Err(Error::Invalid("graph edge stroke_width must be finite and 0.5-12".into()));
        }
        if edge.label_font_size.is_some_and(|value| !value.is_finite() || !(8.0..=40.0).contains(&value)) {
            return Err(Error::Invalid("graph edge label_font_size must be finite and 8-40".into()));
        }
        if let Some(placement) = &edge.label_placement {
            if edge.label.is_empty() || !placement.position.is_finite() || !(0.0..=1.0).contains(&placement.position)
                || !placement.offset.is_finite() || !(0.0..=128.0).contains(&placement.offset) {
                return Err(Error::Invalid("graph label_placement requires a label, position 0-1 and offset 0-128".into()));
            }
        }
        if let Some(badge) = &edge.badge {
            valid_color(&badge.fill)?; valid_color(&badge.color)?;
            if !(1..=99).contains(&badge.number) || !badge.position.is_finite() || !(0.0..=1.0).contains(&badge.position)
                || !badge.size.is_finite() || !(16.0..=64.0).contains(&badge.size)
                || !badge.font_size.is_finite() || !(8.0..=32.0).contains(&badge.font_size)
                || badge.font_size * 1.25 + 4.0 > badge.size
                || badge.number.to_string().len() as f64 * badge.font_size * 0.65 + 8.0 > badge.size {
                return Err(Error::Invalid("graph badge requires number 1-99, position 0-1, size 16-64 and fitting font 8-32".into()));
            }
        }
        if !ids.insert(&edge.id) { return Err(Error::Invalid("duplicate graph ID".into())); }
        if edge.source == edge.target || !spec.nodes.iter().any(|node| node.id == edge.source) || !spec.nodes.iter().any(|node| node.id == edge.target) { return Err(Error::Invalid("graph edges require distinct existing node endpoints".into())); }
        for (node_id, offset) in [(&edge.source, edge.source_offset), (&edge.target, edge.target_offset)] {
            if let Some(offset) = offset {
                if !offset.is_finite() || !(-0.5..=0.5).contains(&offset) { return Err(Error::Invalid("graph port offset must be finite and -0.5 to 0.5 of the side length".into())); }
                if offset != 0.0 && spec.nodes.iter().any(|node| &node.id == node_id && matches!(node.kind, NodeKind::Cylinder | NodeKind::Cloud)) {
                    return Err(Error::Unsupported("graph port offsets require rectangle, rounded_rectangle, ellipse or diamond nodes".into()));
                }
            }
        }
        if edge.waypoints.len() > MAX_WAYPOINTS || (edge.route == Route::Manual) == edge.waypoints.is_empty()
            || edge.waypoints.iter().any(|point| !point[0].is_finite() || !point[1].is_finite() || !(0.0..=WIDTH).contains(&point[0]) || !(spec.content_top()..=HEIGHT).contains(&point[1])) {
            return Err(Error::Invalid("graph manual route requires 1-16 finite waypoints inside the content area; other routes cannot have waypoints".into()));
        }
        if edge.route == Route::Manual {
            let source = spec.nodes.iter().find(|node| node.id == edge.source).ok_or_else(|| Error::Invalid("unknown source node".into()))?;
            let target = spec.nodes.iter().find(|node| node.id == edge.target).ok_or_else(|| Error::Invalid("unknown target node".into()))?;
            if edge_points(source, target, edge).windows(2).any(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]) < 1e-6) {
                return Err(Error::Invalid("graph manual route cannot have collapsed consecutive segments".into()));
            }
        }
    }
    Ok(())
}

fn text(id: String, rect: [f64; 4], label: &str, size: f64, color: &str, alignment: TextAlign, bold: bool) -> Element {
    let [x, y, width, height] = rect;
    Element::Text { visual: None, id, x, y, width, height, text: label.into(), font_size: size, color: color.into(), bold, format: TextFormat { alignment, vertical: VerticalAlign::Middle, font_family: Some("@minor".into()), ..Default::default() } }
}

fn node_text(children: &mut Vec<Element>, prefix: &str, node: &GraphNode, content: [f64; 4], theme: &Theme) -> Result<()> {
    let alignment = node.text_align.unwrap_or(if node.detail.is_some() { GraphTextAlign::Left } else { GraphTextAlign::Center });
    let heading_id = format!("{prefix}-nt-{}", node.id);
    let Some(detail) = &node.detail else {
        children.push(text(heading_id, content, &node.label, node.font_size, &node.color, alignment.alignment(), node.heading_bold));
        return Ok(());
    };
    let [left, top, width, height] = content;
    if (height - 8.0) / 2.0 < 15.0 { return Err(Error::Invalid("graph detail requires room for a heading, 8px gap and body at 12px".into())); }
    let measured_heading = crate::layout::graph_text_metrics(&node.label, width, 4096.0, node.font_size, node.heading_bold, theme)
        .map(|(metrics, _)| f64::from(metrics.measured_height)).unwrap_or(node.font_size * 1.25 * node.label.lines().count().max(1) as f64);
    let heading_height = measured_heading.clamp(15.0, (height - 23.0).max(15.0));
    let detail_height = (height - heading_height - 8.0).max(15.0);
    let mut heading = text(heading_id, [left, top, width, heading_height], &node.label, node.font_size, &node.color, alignment.alignment(), node.heading_bold);
    let mut body = text(format!("{prefix}-nd-{}", node.id), [left, top + heading_height + 8.0, width, detail_height], detail, detail_size(node), &node.color, alignment.alignment(), false);
    for element in [&mut heading, &mut body] {
        if let Element::Text { format, .. } = element { format.vertical = VerticalAlign::Top; }
    }
    children.push(heading); children.push(body);
    Ok(())
}

fn shape(id: String, rect: [f64; 4], preset: &str, fill: &str, stroke: &str) -> Element {
    let [x, y, width, height] = rect;
    Element::Shape { visual: None, id, x, y, width, height, preset: preset.into(), fill: fill.into(), stroke: stroke.into(), stroke_width: 1.5, rotation: 0.0, text: String::new(), font_size: 18.0, color: "@dk1".into(), bold: false, format: Default::default() }
}

// Returns elements with bounds in the caller's coordinate space, descending into nested groups.
fn placed(elements: &[Element]) -> Vec<(&Element, [f64; 4])> {
    let mut result = Vec::new();
    for element in elements {
        if let Element::Group { x, y, width, height, view_width, view_height, children, .. } = element {
            let scale = [width / view_width, height / view_height];
            result.extend(placed(children).into_iter().map(|(child, [left, top, child_width, child_height])| (child, [x + left * scale[0], y + top * scale[1], child_width * scale[0], child_height * scale[1]])));
        } else {
            let (_, left, top, width, height) = element.bounds();
            result.push((element, [left, top, width, height]));
        }
    }
    result
}

fn text_frame(element: &Element, bounds: [f64; 4]) -> Option<[f64; 4]> {
    let Element::Shape { text, format, width, height, .. } = element else { return None; };
    if text.is_empty() { return None; }
    let [left, top, frame_width, frame_height] = format.content_frame(*width, *height, true);
    let scale = [bounds[2] / width, bounds[3] / height];
    Some([bounds[0] + left * scale[0], bounds[1] + top * scale[1], frame_width * scale[0], frame_height * scale[1]])
}

fn take_text(children: &mut Vec<Element>, id: &str) -> Option<Element> {
    let index = children.iter().position(|element| matches!(element, Element::Text { .. }) && element.bounds().0 == id)?;
    Some(children.remove(index))
}

fn paragraphs_of(element: &Element) -> Vec<crate::rich_text::RichParagraph> {
    use crate::rich_text::{RichParagraph, RichRun, RunStyle};
    let Element::Text { text, font_size, color, bold, format, .. } = element else { return Vec::new(); };
    let style = RunStyle { font_size: Some(*font_size), color: Some(color.clone()), bold: Some(*bold), ..Default::default() };
    text.replace("\r\n", "\n").replace('\r', "\n").split('\n').map(|line| RichParagraph {
        runs: vec![RichRun { text: line.into(), style: style.clone(), field: None }], alignment: Some(format.alignment), ..Default::default()
    }).collect()
}

// Moves label text boxes into their shape so the label follows the shape when it is moved or resized in PowerPoint.
fn embed_labels(children: &mut Vec<Element>, shape_id: &str, labels: Vec<Element>, theme: &Theme) -> Result<()> {
    let labels: Vec<_> = labels.into_iter().filter(|label| matches!(label, Element::Text { text, .. } if !text.is_empty())).collect();
    let Some(Element::Shape { x, y, width, height, text, font_size, color, bold, format, .. }) = children.iter_mut().find(|element| element.bounds().0 == shape_id) else {
        return Err(Error::Invalid(format!("graph label target {shape_id} is missing")));
    };
    let Some(Element::Text { font_size: heading_size, color: heading_color, bold: heading_bold, format: heading_format, .. }) = labels.first() else { return Ok(()); };
    let frames: Vec<_> = labels.iter().map(|label| { let (_, left, top, width, height) = label.bounds(); [left, top, left + width, top + height] }).collect();
    let left = frames.iter().map(|frame| frame[0]).fold(f64::INFINITY, f64::min); let top = frames.iter().map(|frame| frame[1]).fold(f64::INFINITY, f64::min);
    let right = frames.iter().map(|frame| frame[2]).fold(f64::NEG_INFINITY, f64::max); let bottom = frames.iter().map(|frame| frame[3]).fold(f64::NEG_INFINITY, f64::max);
    let mut paragraphs = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        let mut block = paragraphs_of(label);
        if index > 0 {
            let gap = (frames[index][1] - frames[index - 1][3]).max(0.0);
            if let Some(first) = block.first_mut() { first.space_before = Some(crate::rich_text::Spacing::Points((gap * 75.0).round() as u32)); }
        }
        paragraphs.extend(block);
    }
    let padding = crate::model::TextPadding { left: (left - *x).max(0.0), top: (top - *y).max(0.0), right: (*x + *width - right).max(0.0), bottom: (*y + *height - bottom).max(0.0) };
    *format = TextFormat { alignment: heading_format.alignment, vertical: heading_format.vertical, font_family: heading_format.font_family.clone(), padding: Some(padding), paragraphs, ..Default::default() };
    *text = crate::rich_text::plain_text(&format.paragraphs);
    *font_size = *heading_size; *color = heading_color.clone(); *bold = *heading_bold;
    if let Some(target) = children.iter_mut().find(|element| element.bounds().0 == shape_id) {
        raise_shape_padding_floor(target, theme)?;
    }
    Ok(())
}

/// A painted box that holds text: the shapes whose padding preflight checks (`CONTAINER_PADDING`).
fn painted_card(element: &Element) -> bool {
    matches!(element, Element::Shape { width, height, preset, fill, stroke_width, .. } if matches!(preset.as_str(), "rect" | "roundRect") && *width >= 100.0 && *height >= 60.0 && (fill != "none" || *stroke_width > 0.0))
}

fn raise_shape_padding_floor(element: &mut Element, theme: &Theme) -> Result<()> {
    let card = painted_card(element);
    let Element::Shape { width, height, text, font_size, bold, format, .. } = element else { return Ok(()); };
    if text.trim().is_empty() { return Ok(()); }
    let Some(mut padding) = format.padding.clone() else { return Ok(()); };
    if card && padding.left.min(padding.right) < MINIMUM_PADDING {
        let next_left = padding.left.max(MINIMUM_PADDING);
        let next_right = padding.right.max(MINIMUM_PADDING);
        let next_width = *width - next_left - next_right;
        let frame_height = *height - padding.top - padding.bottom;
        if next_width >= 16.0 && frame_height > 0.0 {
            let check = crate::layout::graph_rich_metrics(text, next_width, frame_height, *font_size, *bold, format, theme)?;
            if !check.overflow { padding.left = next_left; padding.right = next_right; }
        }
    }
    let shortfall = MINIMUM_PADDING - padding.top.min(padding.bottom);
    if shortfall > 0.0 && (format.vertical == VerticalAlign::Middle || card && format.vertical == VerticalAlign::Top) {
        let frame_width = *width - padding.left - padding.right;
        let frame_height = *height - padding.top - padding.bottom;
        if frame_width > 0.0 && frame_height > 0.0 {
            let needed = f64::from(crate::layout::graph_rich_metrics(text, frame_width, frame_height, *font_size, *bold, format, theme)?.measured_height);
            if format.vertical == VerticalAlign::Middle {
                // Equal growth on both sides keeps the centered text where the separate text box placed it.
                let growth = shortfall.min(((frame_height - needed) / 2.0 - 1.0).max(0.0));
                padding.top += growth; padding.bottom += growth;
                // A group header sits in a top band while `padding.bottom` spans the group body: shift the band down by any remaining scaling shortfall.
                if card && padding.top < MINIMUM_PADDING && padding.bottom > padding.top + 32.0 {
                    let shift = MINIMUM_PADDING - padding.top;
                    if padding.bottom - shift >= MINIMUM_PADDING { padding.top = MINIMUM_PADDING; padding.bottom -= shift; }
                }
            } else if frame_height - needed - (MINIMUM_PADDING - padding.top).max(0.0) - (MINIMUM_PADDING - padding.bottom).max(0.0) >= 1.0 {
                // Text with a detail hangs from the top of a painted card (the cards preflight checks). Each side rises only to the floor, and only
                // while the measured text still fits; otherwise the padding stays as laid out and diagnostics reports the shortfall.
                padding.top = padding.top.max(MINIMUM_PADDING); padding.bottom = padding.bottom.max(MINIMUM_PADDING);
            }
        }
    }
    format.padding = Some(padding);
    Ok(())
}

/// Restores the `MINIMUM_PADDING` floor on diagram cards and group frames after `resize_canvas` scaled the group slightly below 1152x512
/// (such as fitting a layoutless guided diagram into the 498px body region), whenever the final text still fits.
pub(crate) fn restore_scaled_padding(element: &mut Element, theme: &Theme) -> Result<()> {
    match element {
        Element::Shape { .. } => raise_shape_padding_floor(element, theme),
        Element::Group { children, .. } => children.iter_mut().try_for_each(|child| restore_scaled_padding(child, theme)),
        _ => Ok(()),
    }
}

/// The same for a part that is not a diagram (issue 144), under the same rule: a card whose text still fits gets the floor back, another
/// keeps the padding it has. Only the painted cards are touched, such as the row boxes of `before-after/shift`. They are the boxes that
/// preflight checks, and a preset draws them with the floor, so a part that was not scaled stays exactly as it was drawn. The small
/// shapes of such a part (number badges, matrix cells) are drawn with less padding than the floor on purpose and keep it.
pub(crate) fn restore_scaled_card_padding(element: &mut Element, theme: &Theme) -> Result<()> {
    match element {
        Element::Shape { .. } if painted_card(element) => raise_shape_padding_floor(element, theme),
        Element::Group { children, .. } => children.iter_mut().try_for_each(|child| restore_scaled_card_padding(child, theme)),
        _ => Ok(()),
    }
}

/// Restores the padding floor of a part that was scaled into a frame: `restore_scaled_padding` for a diagram, as before, and
/// `restore_scaled_card_padding` for every other kind of part.
pub(crate) fn restore_part_padding(element: &mut Element, diagram: bool, theme: &Theme) -> Result<()> {
    if diagram { restore_scaled_padding(element, theme) } else { restore_scaled_card_padding(element, theme) }
}

pub(crate) fn embed_text(id: &str, spec: &GraphSpec, children: &mut Vec<Element>, theme: &Theme) -> Result<()> {
    let prefix = render_prefix(id, spec)?;
    for region in &spec.groups {
        let frame_id = format!("{prefix}-g-{}", region.id);
        let header = take_text(children, &format!("{prefix}-gt-{}", region.id));
        embed_labels(children, &frame_id, header.into_iter().collect(), theme)?;
        let icon_id = format!("{prefix}-gi-{}", region.id);
        let Some(icon_index) = children.iter().position(|element| element.bounds().0 == icon_id) else { continue; };
        let icon = children.remove(icon_index);
        let index = children.iter().position(|element| element.bounds().0 == frame_id).ok_or_else(|| Error::Invalid("graph group frame is missing".into()))?;
        let frame = children.remove(index);
        let (_, x, y, width, height) = frame.bounds();
        let members = [frame, icon].into_iter().map(|mut member| {
            if let Element::Shape { x: left, y: top, .. } | Element::Picture { x: left, y: top, .. } = &mut member { *left -= x; *top -= y; }
            member
        }).collect();
        children.insert(index, Element::Group { visual: None, id: format!("{prefix}-gg-{}", region.id), x, y, width, height, view_width: width, view_height: height, children: members });
    }
    for node in &spec.nodes {
        let labels = ["nt", "nd"].iter().filter_map(|role| take_text(children, &format!("{prefix}-{role}-{}", node.id))).collect();
        embed_labels(children, &format!("{prefix}-n-{}", node.id), labels, theme)?;
    }
    Ok(())
}

fn icon_picture(id: &str, icon: &GraphIcon, rect: [f64; 4]) -> Result<Element> {
    let [left, top, box_width, box_height] = rect;
    let mut picture = icon_element(id, icon)?;
    if let Element::Picture { x, y, width, height, .. } = &mut picture {
        let scale = (box_width / *width).min(box_height / *height);
        *width *= scale; *height *= scale;
        *x = left + (box_width - *width) / 2.0;
        *y = top + (box_height - *height) / 2.0;
    }
    Ok(picture)
}

fn resolved_port(node: &GraphNode, port: Port, other: &GraphNode) -> Port {
    if port == Port::Auto {
        let horizontal = other.x + other.width / 2.0 - node.x - node.width / 2.0;
        let vertical = other.y + other.height / 2.0 - node.y - node.height / 2.0;
        if horizontal.abs() >= vertical.abs() { if horizontal >= 0.0 { Port::Right } else { Port::Left } }
        else if vertical >= 0.0 { Port::Bottom } else { Port::Top }
    } else { port }
}

pub fn endpoint(node: &GraphNode, port: Port, other: &GraphNode) -> (f64, f64, u32) {
    let index = match resolved_port(node, port, other) { Port::Top => 0, Port::Left => 1, Port::Bottom => 2, Port::Right | Port::Auto => 3 };
    let sites = match node.kind { NodeKind::Ellipse => [0,2,4,6], NodeKind::Cylinder => [1,2,3,4], NodeKind::Cloud => [3,2,1,0], _ => [0,1,2,3] };
    let positions = if node.kind == NodeKind::Cloud { [[0.5,1235.0/21600.0],[67.0/21600.0,0.5],[0.5,21577.0/21600.0],[21582.0/21600.0,0.5]] } else { [[0.5,0.0],[0.0,0.5],[0.5,1.0],[1.0,0.5]] };
    (node.x + positions[index][0] * node.width, node.y + positions[index][1] * node.height, sites[index])
}

fn offset_endpoint(node: &GraphNode, port: Port, other: &GraphNode, offset: Option<f64>) -> (f64, f64, u32) {
    let original = endpoint(node, port, other);
    let offset = offset.unwrap_or(0.0);
    if offset == 0.0 { return original; }
    let port = resolved_port(node, port, other);
    let along_horizontal = matches!(port, Port::Top | Port::Bottom);
    let inset = match node.kind {
        NodeKind::Ellipse => (1.0 - (1.0 - 4.0 * offset * offset).max(0.0).sqrt()) / 2.0,
        NodeKind::Diamond => offset.abs(),
        NodeKind::RoundedRectangle => {
            let radius = node.width.min(node.height) * 16667.0 / 100000.0;
            let length = if along_horizontal { node.width } else { node.height };
            let perpendicular = if along_horizontal { node.height } else { node.width };
            let coordinate = (0.5 + offset) * length;
            let corner_distance = (radius - coordinate).max(coordinate - length + radius).max(0.0);
            (radius - (radius * radius - corner_distance * corner_distance).max(0.0).sqrt()) / perpendicular
        }
        _ => 0.0,
    };
    let point = match port {
        Port::Top => [0.5 + offset, inset], Port::Bottom => [0.5 + offset, 1.0 - inset],
        Port::Left => [inset, 0.5 + offset], Port::Right | Port::Auto => [1.0 - inset, 0.5 + offset],
    };
    // The position along the side is scaled unrounded: rounding it first moved a point by up to half a millionth of the side, so a point
    // offset to face another node's center (issue 127) missed it by a fraction of a pixel. Connection sites keep their own rounding.
    (node.x + point[0] * node.width, node.y + point[1] * node.height, original.2)
}

/// The smallest width or height of a connector frame. A straight or elbow route keeps to the frame's corners and edges only when the
/// endpoints are this far apart on each axis or exactly aligned on it, so `edge_points` aligns endpoints that are closer than this.
const MIN_CONNECTOR_EXTENT: f64 = 0.01;

pub fn edge_points(source: &GraphNode, target: &GraphNode, edge: &GraphEdge) -> Vec<[f64; 2]> {
    let start = offset_endpoint(source, edge.source_port, target, edge.source_offset);
    let mut end = offset_endpoint(target, edge.target_port, source, edge.target_offset);
    // Endpoints less than the frame floor apart on an axis are aligned on it (issue 127): the gap is floating-point or rounding residue of
    // an offset meant to face the other node, and widening the frame to the floor would leave the route off its corners, which no
    // straight or bent DrawingML connector draws. A manual route is drawn as a freeform line and keeps its endpoints.
    if edge.route != Route::Manual {
        if (end.0 - start.0).abs() < MIN_CONNECTOR_EXTENT { end.0 = start.0; }
        if (end.1 - start.1).abs() < MIN_CONNECTOR_EXTENT { end.1 = start.1; }
    }
    let mut points = vec![[start.0, start.1]];
    if edge.route == Route::Manual { points.extend(edge.waypoints.iter().copied()); }
    if edge.route == Route::Elbow && start.0 != end.0 && start.1 != end.1 {
        let start_horizontal = matches!(resolved_port(source, edge.source_port, target), Port::Left | Port::Right);
        let end_horizontal = matches!(resolved_port(target, edge.target_port, source), Port::Left | Port::Right);
        if start_horizontal && end_horizontal { let middle = (start.0 + end.0) / 2.0; points.extend([[middle, start.1], [middle, end.1]]); }
        else if !start_horizontal && !end_horizontal { let middle = (start.1 + end.1) / 2.0; points.extend([[start.0, middle], [end.0, middle]]); }
        else if start_horizontal { points.push([end.0, start.1]); }
        else { points.push([start.0, end.1]); }
    }
    points.push([end.0, end.1]);
    points
}

fn route_anchor(points: &[[f64; 2]], position: f64) -> Result<([f64; 2], [f64; 2])> {
    let length = |segment: &[[f64; 2]]| (segment[1][0] - segment[0][0]).hypot(segment[1][1] - segment[0][1]);
    let total: f64 = points.windows(2).map(length).sum();
    if !total.is_finite() || total <= 0.0 { return Err(Error::Invalid("graph edge annotations require a nonempty path".into())); }
    let mut distance = total * position;
    for segment in points.windows(2) {
        let segment_length = length(segment);
        if segment_length <= 0.0 { continue; }
        if distance <= segment_length + 1e-9 {
            let ratio = (distance / segment_length).min(1.0);
            let horizontal = segment[1][0] - segment[0][0]; let vertical = segment[1][1] - segment[0][1];
            let mut normal = [-vertical / segment_length, horizontal / segment_length];
            if normal[1] > 0.0 || normal[1].abs() < 1e-9 && normal[0] < 0.0 { normal = [-normal[0], -normal[1]]; }
            return Ok(([segment[0][0] + horizontal * ratio, segment[0][1] + vertical * ratio], normal));
        }
        distance -= segment_length;
    }
    Err(Error::Invalid("graph annotation position does not lie on the route".into()))
}

fn annotation_bounds(spec: &GraphSpec, center: [f64; 2], width: f64, height: f64) -> Result<[f64; 4]> {
    let rect = [center[0] - width / 2.0, center[1] - height / 2.0, width, height];
    if rect[0] < 0.0 || rect[1] < spec.content_top() || rect[0] + width > WIDTH || rect[1] + height > HEIGHT {
        return Err(Error::Invalid("explicit graph edge annotation must fit inside the graph content area".into()));
    }
    Ok(rect)
}

fn relationship_label_bounds(spec: &GraphSpec, edge: &GraphEdge, points: &[[f64; 2]], width: f64, size: f64, obstacles: &[(String, [f64; 4])], theme: &Theme) -> Result<([f64; 4], f64)> {
    let source = spec.nodes.iter().find(|node| node.id == edge.source).ok_or_else(|| Error::Invalid("unknown graph source".into()))?;
    let target = spec.nodes.iter().find(|node| node.id == edge.target).ok_or_else(|| Error::Invalid("unknown graph target".into()))?;
    let source_groups = group_ancestors(spec, source.group.as_deref())?;
    let target_groups = group_ancestors(spec, target.group.as_deref())?;
    let common = source_groups.iter().find(|index| target_groups.contains(index)).map(|index| &spec.groups[*index]);
    let region = common.map_or([0.0, spec.content_top(), WIDTH, HEIGHT - spec.content_top()], |group| {
        [group.x + group.padding(), group.y + group.header_height(), group.width - 2.0 * group.padding(), group.height - group.header_height() - group.padding()]
    });
    let rectangle = |bounds: [f64; 4], padding: f64| geo::Rect::new(
        (bounds[0] - padding, bounds[1] - padding), (bounds[0] + bounds[2] + padding, bounds[1] + bounds[3] + padding));
    let routes: Vec<_> = spec.edges.iter().flat_map(|edge| {
        let source = spec.nodes.iter().find(|node| node.id == edge.source).expect("validated graph source");
        let target = spec.nodes.iter().find(|node| node.id == edge.target).expect("validated graph target");
        let route = edge_points(source, target, edge);
        route.windows(2).map(|segment| geo::Line::new((segment[0][0], segment[0][1]), (segment[1][0], segment[1][1]))).collect::<Vec<_>>()
    }).collect();
    let mut segments: Vec<_> = points.windows(2).collect();
    segments.sort_by(|left, right| {
        let length = |segment: &[[f64; 2]]| (segment[1][0] - segment[0][0]).hypot(segment[1][1] - segment[0][1]);
        length(right).total_cmp(&length(left))
    });
    let minimum = if size < 12.0 { size } else { 12.0 };
    let explicit_lines = edge.label.lines().count().max(1);
    // The side of a segment that counts as above it, and the distance from the segment to the middle of a frame that keeps 8px from it.
    let across = |segment: &[[f64; 2]], candidate_width: f64, height: f64| {
        let horizontal = segment[1][0] - segment[0][0]; let vertical = segment[1][1] - segment[0][1];
        let length = horizontal.hypot(vertical);
        let mut normal = if length < 0.01 { [0.0, -1.0] } else { [-vertical / length, horizontal / length] };
        if normal[1] > 0.0 || normal[1].abs() < 0.000001 && normal[0] < 0.0 { normal = [-normal[0], -normal[1]]; }
        (normal, (normal[0].abs() * candidate_width + normal[1].abs() * height) / 2.0 + 8.0)
    };
    // A frame `extra` further than that from the point at `fraction` of a segment, on one side, and how far the region moved it. `None`
    // when the region moved it by more than 16px.
    let place = |segment: &[[f64; 2]], extra: f64, fraction: f64, side: f64, candidate_width: f64, height: f64| {
        let horizontal = segment[1][0] - segment[0][0]; let vertical = segment[1][1] - segment[0][1];
        let (normal, clearance) = across(segment, candidate_width, height);
        let left = segment[0][0] + horizontal * fraction + normal[0] * (clearance + extra) * side - candidate_width / 2.0;
        let top = segment[0][1] + vertical * fraction + normal[1] * (clearance + extra) * side - height / 2.0;
        let candidate = [left.clamp(region[0], region[0] + region[2] - candidate_width), top.clamp(region[1], region[1] + region[3] - height), candidate_width, height];
        let moved = (candidate[0] - left).hypot(candidate[1] - top);
        (moved <= 16.0).then_some((candidate, moved))
    };
    // How many route segments (the label's own included) and obstacles a frame touches when `padding` is kept free around it. The search
    // asks for 3px; 0px is the overlap that `diagnostics` reports.
    let touched = |candidate: [f64; 4], padding: f64| {
        let area = rectangle(candidate, padding);
        (routes.iter().filter(|line| line.intersects(&area)).count(), obstacles.iter().filter(|(_, bounds)| label_overlap(candidate, *bounds, padding)).count())
    };
    // More positions for a frame that does not break the label (issue 141), tried before any narrower frame: every 5 % of the four longest
    // segments, the middle first, at the three usual distances or, with `far`, further out in 8px steps. The far steps end where the
    // edge's own nodes end across the segment (240px at most), which is as far as a label has to go to pass the node beside it. The
    // nearest distance that is clear wins. With the margin asked for, the frames that are not clear are ranked as well, by the key of the
    // fallback below (`lines` is how many lines the frame breaks the label into): the best of them is the second value, so that a frame
    // out here that touches only what no frame can avoid is not passed over for a smaller size at a usual position.
    const STEPS: [f64; 19] = [0.5, 0.45, 0.55, 0.4, 0.6, 0.35, 0.65, 0.3, 0.7, 0.25, 0.75, 0.2, 0.8, 0.15, 0.85, 0.1, 0.9, 0.05, 0.95];
    let wider = |candidate_width: f64, height: f64, lines: usize, far: bool, padding: f64| -> (Option<[f64; 4]>, Option<([f64; 7], [f64; 4])>) {
        let mut ranked: Option<([f64; 7], [f64; 4])> = None;
        let searched = &segments[..segments.len().min(4)];
        let reach = |segment: &[[f64; 2]]| {
            let (normal, _) = across(segment, candidate_width, height);
            if far { (normal[0].abs() * source.width.max(target.width) + normal[1].abs() * source.height.max(target.height)).min(240.0) } else { 16.0 }
        };
        // Only what lies where a frame of this segment can end up is compared with each frame.
        let nearby: Vec<_> = searched.iter().map(|segment| {
            let ((normal, clearance), reach) = (across(segment, candidate_width, height), reach(segment));
            let spread = [normal[0].abs() * (clearance + reach) + candidate_width / 2.0 + 16.0 + padding, normal[1].abs() * (clearance + reach) + height / 2.0 + 16.0 + padding];
            let (left, top) = (segment[0][0].min(segment[1][0]) - spread[0], segment[0][1].min(segment[1][1]) - spread[1]);
            let zone = [left, top, segment[0][0].max(segment[1][0]) + spread[0] - left, segment[0][1].max(segment[1][1]) + spread[1] - top];
            let area = rectangle(zone, 0.0);
            (obstacles.iter().map(|(_, bounds)| *bounds).filter(|bounds| label_overlap(zone, *bounds, 0.0)).collect::<Vec<_>>(), routes.iter().filter(|line| line.intersects(&area)).collect::<Vec<_>>())
        }).collect();
        let mut extra = if far { 24.0 } else { 0.0 };
        while extra <= searched.iter().map(|segment| reach(segment)).fold(0.0, f64::max) {
            for (segment, (blocks, crossed)) in searched.iter().zip(&nearby) {
                if extra > reach(segment) { continue; }
                for fraction in STEPS {
                    for side in [1.0, -1.0] {
                        let Some((candidate, moved)) = place(segment, extra, fraction, side, candidate_width, height) else { continue; };
                        // What lies near the segment is all that a frame of it can touch, so these counts are the ones of `touched`.
                        let touching = |padding: f64| {
                            let area = rectangle(candidate, padding);
                            (crossed.iter().filter(|line| line.intersects(&area)).count(), blocks.iter().filter(|bounds| label_overlap(candidate, **bounds, padding)).count())
                        };
                        let (route_crossings, overlaps) = touching(padding);
                        if route_crossings == 0 && overlaps == 0 { return (Some(candidate), ranked); }
                        if padding > 0.0 {
                            let (real_crossings, real_overlaps) = touching(0.0);
                            let key = [real_crossings as f64, real_overlaps as f64, lines.saturating_sub(explicit_lines) as f64, 0.0, route_crossings as f64, overlaps as f64, extra + moved];
                            if ranked.is_none_or(|(best, _)| key < best) { ranked = Some((key, candidate)); }
                        }
                    }
                }
            }
            extra += 8.0;
        }
        (None, ranked)
    };
    let mut best = None;
    // The fallback when no frame is clear: fewest real overlaps (routes, then obstacles), then fewest lines beyond those the author broke,
    // then the largest of the three sizes, then fewest things within the 3px margin, then nearest. A narrower frame or a smaller size used
    // to win whenever it had less within the margin, although the margin is not an overlap.
    let mut best_key = [f64::INFINITY; 7];
    for (round, candidate_size) in [size, (size + minimum) / 2.0, minimum].into_iter().enumerate() {
        let mut frames = Vec::new();
        for candidate_width in [width, width * 0.75, width * 0.5, candidate_size.max(12.0)] {
            let candidate_width = candidate_width.min(region[2]);
            let (metrics, _) = crate::layout::graph_text_metrics(&edge.label, candidate_width, region[3], candidate_size, false, theme)?;
            let height = (candidate_size * 1.75).max(f64::from(metrics.measured_height) + 4.0);
            if metrics.overflow || metrics.missing_glyphs > 0 || metrics.lines > 4 || height > region[3] { continue; }
            frames.push((candidate_width, height, metrics.lines));
        }
        // A frame with more lines than the widest has broken the label by itself.
        let fewest = frames.iter().map(|frame| frame.2).min().unwrap_or(0);
        // The usual positions of one frame: the middle and the quarters of every segment, on both sides, at three distances. The first that
        // is clear with the margin is taken; the others compete for the fallback.
        let mut usual = |(candidate_width, height, lines): (f64, f64, usize)| -> Option<[f64; 4]> {
            for extra in [0.0, 8.0, 16.0] {
                for segment in &segments {
                    for fraction in [0.5, 0.25, 0.75] {
                        for side in [1.0, -1.0] {
                            let Some((candidate, moved)) = place(segment, extra, fraction, side, candidate_width, height) else { continue; };
                            let (route_crossings, overlaps) = touched(candidate, 3.0);
                            if route_crossings == 0 && overlaps == 0 { return Some(candidate); }
                            let (real_crossings, real_overlaps) = touched(candidate, 0.0);
                            let key = [real_crossings as f64, real_overlaps as f64, lines.saturating_sub(explicit_lines) as f64, round as f64, route_crossings as f64, overlaps as f64, extra + moved];
                            if key < best_key { best = Some((candidate, candidate_size)); best_key = key; }
                        }
                    }
                }
            }
            None
        };
        // The order for one size: the frames that keep the label whole at their usual positions, as before; then, at the size that was asked
        // for, the same frames at more positions, first beside the route with the margin and without it, then further out; and only then
        // the frames that break the label. A position without the margin is still not an overlap in `diagnostics`.
        for frame in frames.iter().filter(|frame| frame.2 == fewest) {
            if let Some(candidate) = usual(*frame) { return Ok((candidate, candidate_size)); }
        }
        let mut further: Vec<([f64; 7], [f64; 4])> = Vec::new();
        if round == 0 {
            for (far, padding) in [(false, 3.0), (false, 0.0), (true, 3.0), (true, 0.0)] {
                for frame in frames.iter().filter(|frame| frame.2 == fewest) {
                    let (clear, ranked) = wider(frame.0, frame.1, frame.2, far, padding);
                    if let Some(candidate) = clear { return Ok((candidate, candidate_size)); }
                    further.extend(ranked);
                }
            }
        }
        for frame in frames.iter().filter(|frame| frame.2 != fewest) {
            if let Some(candidate) = usual(*frame) { return Ok((candidate, candidate_size)); }
        }
        // The frames further out compete for the fallback with the usual positions of every size; at the same key the usual one stays.
        for (key, candidate) in further {
            if key < best_key { best = Some((candidate, candidate_size)); best_key = key; }
        }
    }
    best.ok_or_else(|| Error::Invalid(format!("graph edge '{}' label has no fitting frame near its route inside {}; shorten or reflow the label, increase node spacing or revise label_placement", edge.id, common.map_or("the graph content area", |group| group.id.as_str()))))
}

fn label_obstacles(prefix: &str, spec: &GraphSpec, elements: &[Element]) -> Vec<(String, [f64; 4])> {
    let elements = placed(elements);
    let mut ids = BTreeSet::new();
    let mut framed = BTreeSet::new();
    for node in &spec.nodes {
        if node.presentation == GraphPresentation::Icon {
            for role in ["ni", "nt", "nd"] { ids.insert(format!("{prefix}-{role}-{}", node.id)); }
            framed.insert(format!("{prefix}-n-{}", node.id));
        } else { ids.insert(format!("{prefix}-n-{}", node.id)); }
    }
    for edge in &spec.edges {
        ids.insert(format!("{prefix}-et-{}", edge.id));
        ids.insert(format!("{prefix}-eb-{}", edge.id));
    }
    let mut obstacles: Vec<_> = elements.iter().filter_map(|(element, bounds)| {
        let id = element.bounds().0;
        // An icon node's anchor spans the icon too; only its embedded label frame blocks edge labels.
        if framed.contains(id) { return text_frame(element, *bounds).map(|frame| (id.to_owned(), frame)); }
        if !ids.contains(id) || matches!(element, Element::Text { text, .. } if text.is_empty()) { return None; }
        Some((id.to_owned(), *bounds))
    }).collect();
    for group in &spec.groups {
        let group_id = format!("{prefix}-g-{}", group.id);
        if let Some((element, [left, top, width, height])) = elements.iter().find(|(element, _)| element.bounds().0 == group_id) {
            let (left, top, width, height) = (*left, *top, *width, *height);
            if !group.label.is_empty() || group.icon.is_some() {
                let role = if group.label.is_empty() { "gi" } else { "gt" };
                obstacles.push((format!("{prefix}-{role}-{}", group.id), [left, top, width, group.header_height() * height / group.height]));
            }
            if let Element::Shape { stroke, stroke_width, .. } = element {
                let stroke_width = *stroke_width;
                if stroke_width > 0.0 && stroke != "none" {
                    let half = stroke_width / 2.0;
                    for border in [
                        [left - half, top - half, width + stroke_width, stroke_width],
                        [left - half, top + height - half, width + stroke_width, stroke_width],
                        [left - half, top - half, stroke_width, height + stroke_width],
                        [left + width - half, top - half, stroke_width, height + stroke_width],
                    ] { obstacles.push((group_id.clone(), border)); }
                }
            }
        }
    }
    obstacles
}

fn label_overlap(left: [f64; 4], right: [f64; 4], padding: f64) -> bool {
    left[2] > 0.0 && left[3] > 0.0 && right[2] > 0.0 && right[3] > 0.0
        && left[0] < right[0] + right[2] + padding && left[0] + left[2] + padding > right[0]
        && left[1] < right[1] + right[3] + padding && left[1] + left[3] + padding > right[1]
}

fn check_label_overlap(prefix: &str, edge: &GraphEdge, label_id: &str, bounds: [f64; 4], obstacles: &[(String, [f64; 4])]) -> Result<()> {
    let conflicts: BTreeSet<_> = obstacles.iter().filter(|(id, obstacle)| id != label_id && label_overlap(bounds, *obstacle, 0.0)).map(|(id, _)| reported_id(prefix, id)).collect();
    if conflicts.is_empty() { return Ok(()); }
    Err(Error::Invalid(format!("graph edge '{}' label overlaps {}; reduce label_font_size, reflow the label, increase offset or revise label_placement", edge.id, conflicts.into_iter().collect::<Vec<_>>().join(", "))))
}

// Node and group labels are embedded in their frame shapes, so findings name the shape that holds the text.
fn reported_id(prefix: &str, id: &str) -> String {
    for (role, frame) in [("nt", "n"), ("nd", "n"), ("gt", "g")] {
        if let Some(entity) = id.strip_prefix(&format!("{prefix}-{role}-")) { return format!("{prefix}-{frame}-{entity}"); }
    }
    id.into()
}

// Fitting runs on internal label frames; errors name the embedding shape that exists in the output.
pub(crate) fn public_label_error(id: &str, spec: &GraphSpec, error: Error) -> Error {
    let Ok(prefix) = render_prefix(id, spec) else { return error; };
    let public = |message: String| [("nt", "n"), ("nd", "n"), ("gt", "g")].iter().fold(message, |message, (role, frame)| message.replace(&format!("{prefix}-{role}-"), &format!("{prefix}-{frame}-")));
    match error {
        Error::Invalid(message) => Error::Invalid(public(message)),
        Error::Limit(message) => Error::Limit(public(message)),
        error => error,
    }
}

pub(crate) fn render_prefix(id: &str, spec: &GraphSpec) -> Result<String> {
    Ok(format!("{id}-{}", &format!("{:x}", Sha256::digest(crate::canonical::bytes(&(RENDER_LAYOUT_VERSION, spec))?))[..10]))
}

/// How a managed diagram names what it draws: `{prefix}-{role}-{entity}`, from its own spec. A node, an edge and a group each have fixed
/// roles, so an element's role and entity say what it is in the diagram whatever the prefix, which hashes the whole spec.
pub(crate) struct ManagedNames { prefix: String, nodes: BTreeSet<String>, edges: BTreeSet<String>, groups: BTreeSet<String> }

const NODE_ROLES: [&str; 4] = ["n", "ni", "nt", "nd"];
const EDGE_ROLES: [&str; 3] = ["e", "et", "eb"];
const GROUP_ROLES: [&str; 4] = ["g", "gg", "gi", "gt"];

impl ManagedNames {
    /// What `id` is in this diagram: its role and the node, edge or group it belongs to. `None` for any other ID.
    pub(crate) fn classify(&self, id: &str) -> Option<(&'static str, String)> {
        let rest = id.strip_prefix(self.prefix.as_str())?.strip_prefix('-')?;
        if let Some(title) = ["title", "subtitle"].into_iter().find(|name| *name == rest) { return Some((title, String::new())); }
        let (role, entity) = rest.split_once('-')?;
        let find = |roles: &[&'static str], entities: &BTreeSet<String>| roles.iter().copied().find(|candidate| *candidate == role && entities.contains(entity));
        find(&NODE_ROLES, &self.nodes).or_else(|| find(&EDGE_ROLES, &self.edges)).or_else(|| find(&GROUP_ROLES, &self.groups)).map(|role| (role, entity.to_owned()))
    }

    pub(crate) fn id(&self, role: &str, entity: &str) -> String {
        if entity.is_empty() { format!("{}-{role}", self.prefix) } else { format!("{}-{role}-{entity}", self.prefix) }
    }
}

/// The naming of the diagram that `spec` draws for the part `id`; `None` when the part is not a managed diagram.
pub(crate) fn managed_names(id: &str, spec: &crate::parts::PartSpec) -> Option<ManagedNames> {
    if !matches!(spec.data, crate::parts::PartData::Diagram { .. }) { return None; }
    let (render_id, graph, _) = crate::parts::graph_render_context(id, spec).ok()?;
    let prefix = render_prefix(&render_id, &graph).ok()?;
    Some(ManagedNames { prefix, nodes: graph.nodes.iter().map(|node| node.id.clone()).collect(), edges: graph.edges.iter().map(|edge| edge.id.clone()).collect(), groups: graph.groups.iter().map(|group| group.id.clone()).collect() })
}

/// The icons a diagram draws as pictures, with the role (`ni` for a node, `gi` for a group) and entity of each.
pub(crate) fn diagram_icons(spec: &crate::parts::PartSpec) -> Vec<(&'static str, &str, &GraphIcon)> {
    let crate::parts::PartData::Diagram { graph } = &spec.data else { return Vec::new(); };
    graph.nodes.iter().filter_map(|node| node.icon.as_ref().map(|icon| ("ni", node.id.as_str(), icon)))
        .chain(graph.groups.iter().filter_map(|group| group.icon.as_ref().map(|icon| ("gi", group.id.as_str(), icon)))).collect()
}

pub(crate) fn validate_label_overlaps(id: &str, spec: &GraphSpec, children: &[Element]) -> Result<()> {
    let prefix = render_prefix(id, spec)?;
    let obstacles = label_obstacles(&prefix, spec, children);
    for edge in spec.edges.iter().filter(|edge| !edge.label.is_empty() && edge.label_placement.as_ref().is_some_and(|placement| placement.on_overlap == GraphLabelOverlap::Error)) {
        let label_id = format!("{prefix}-et-{}", edge.id);
        let element = children.iter().find(|element| element.bounds().0 == label_id)
            .ok_or_else(|| Error::Invalid("graph edge label is missing".into()))?;
        let (_, left, top, width, height) = element.bounds();
        check_label_overlap(&prefix, edge, &label_id, [left, top, width, height], &obstacles)?;
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GraphFinding {
    pub code: String,
    pub severity: String,
    pub graph_id: String,
    pub entity_id: String,
    pub element_ids: Vec<String>,
    pub bounds: [f64; 4],
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub slide_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub lines: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")] pub font_size: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GraphDiagnostics {
    pub status: String,
    pub findings: Vec<GraphFinding>,
}

impl Default for GraphDiagnostics {
    fn default() -> Self { Self { status: "complete".into(), findings: Vec::new() } }
}

impl GraphDiagnostics {
    pub(crate) fn push(&mut self, finding: GraphFinding) {
        if self.findings.len() >= 64 { self.status = "partial".into(); return; }
        self.findings.push(finding);
        if serde_json::to_vec(self).map_or(true, |bytes| bytes.len() > 32700) {
            self.findings.pop();
            self.status = "partial".into();
        }
    }
}

pub(crate) fn diagnostics(id: &str, spec: &GraphSpec, element: &Element, theme: &Theme, shrinks: &[DetailShrink]) -> GraphDiagnostics {
    let mut report = GraphDiagnostics::default();
    let Element::Group { children, .. } = element else { report.status = "unavailable".into(); return report; };
    let Ok(prefix) = render_prefix(id, spec) else { report.status = "unavailable".into(); return report; };
    let obstacles = label_obstacles(&prefix, spec, children);
    let group_ids: BTreeSet<_> = spec.groups.iter().map(|group| format!("{prefix}-g-{}", group.id)).collect();
    for edge in spec.edges.iter().filter(|edge| !edge.label.is_empty()) {
        let label_id = format!("{prefix}-et-{}", edge.id);
        let Some(label) = children.iter().find(|element| element.bounds().0 == label_id) else { report.status = "partial".into(); continue; };
        let (_, left, top, width, height) = label.bounds();
        let bounds = [left, top, width, height];
        for border in [false, true] {
            let conflicts: BTreeSet<_> = obstacles.iter().filter(|(other, frame)| *other != label_id && group_ids.contains(other) == border && label_overlap(bounds, *frame, 0.0)).map(|(other, _)| reported_id(&prefix, other)).collect();
            if conflicts.is_empty() { continue; }
            let mut element_ids = vec![label_id.clone()];
            if conflicts.len() > 12 { report.status = "partial".into(); }
            element_ids.extend(conflicts.into_iter().take(12));
            report.push(GraphFinding {
                code: if border { "GRAPH_LABEL_BORDER_OVERLAP" } else { "GRAPH_LABEL_OVERLAP" }.into(), severity: "warning".into(),
                graph_id: id.into(), entity_id: edge.id.clone(), element_ids, bounds,
                message: if border { "Label crosses a group border; increase spacing or revise label_placement." } else { "Label overlaps visible graph content; adjust placement, badge position or node spacing." }.into(),
                slide_id: None, lines: None, font_size: None,
            });
        }
        // A label that found no position for its one-line frame was put into a narrower one, which breaks it wherever the line ends, in the
        // middle of a word too (issue 141). Lines that the author broke are not counted, as for a node label. A label with
        // `label_placement` is not reported: the search did not narrow it, and the advice would be what the author already did.
        if edge.label_placement.is_some() { continue; }
        let Element::Text { text, font_size, bold, .. } = label else { report.status = "partial".into(); continue; };
        let Ok((metrics, _)) = crate::layout::graph_text_metrics(text, width, 4096.0, *font_size, *bold, theme) else { report.status = "partial".into(); continue; };
        if metrics.lines > edge.label.lines().count().max(1) {
            report.push(GraphFinding {
                code: "GRAPH_EDGE_LABEL_WRAPPED".into(), severity: "info".into(), graph_id: id.into(), entity_id: edge.id.clone(), element_ids: vec![label_id], bounds,
                message: format!("Edge label wraps into {} lines because no free position near its route holds it on one line; move the nodes it connects apart, shorten the label or place it with label_placement.", metrics.lines),
                slide_id: None, lines: Some(metrics.lines), font_size: Some(*font_size),
            });
        }
    }
    let placed_children = placed(children);
    for node in &spec.nodes {
        let shape_id = format!("{prefix}-n-{}", node.id);
        let Some(&(element, bounds)) = placed_children.iter().find(|(element, _)| element.bounds().0 == shape_id) else { report.status = "partial".into(); continue; };
        let Element::Shape { preset, fill: shape_fill, stroke_width: shape_stroke, text: shape_text, width: shape_width, height: shape_height, font_size: shape_font_size, bold: shape_bold, format, .. } = element else { report.status = "partial".into(); continue; };
        // Cards of the kind and size that preflight's CONTAINER_PADDING checks; text that could not keep the floor was left as laid out (see embed_labels).
        if let Some(padding) = format.padding.as_ref().filter(|padding| padding.top.min(padding.bottom) < MINIMUM_PADDING - 0.01) {
            if matches!(preset.as_str(), "rect" | "roundRect") && !shape_text.trim().is_empty() && *shape_width >= 100.0 && *shape_height >= 60.0 && (shape_fill != "none" || *shape_stroke > 0.0) {
                match crate::layout::graph_rich_metrics(shape_text, shape_width - padding.left - padding.right, shape_height - padding.top - padding.bottom, *shape_font_size, *shape_bold, format, theme) {
                    Ok(metrics) => {
                        let needed = f64::from(metrics.measured_height);
                        let scale_y = (*shape_height / node.height).max(0.01);
                        let slack = if format.vertical == VerticalAlign::Middle { 2.0 } else { 1.0 };
                        let min_height = (((needed + 2.0 * MINIMUM_PADDING + slack) / scale_y).ceil()).max(node.height.ceil() + 1.0);
                        report.push(GraphFinding {
                            code: "GRAPH_NODE_PADDING".into(), severity: "warning".into(), graph_id: id.into(), entity_id: node.id.clone(), element_ids: vec![shape_id.clone()], bounds,
                            message: format!("Node text is {needed:.0}px tall, so this {shape_height:.0}px node cannot keep the {MINIMUM_PADDING:.0}px top and bottom padding; make the node at least {min_height:.0}px tall, widen it so the text wraps less, or shorten the text."),
                            slide_id: None, lines: None, font_size: None,
                        });
                    }
                    Err(_) => report.status = "partial".into(),
                }
            }
        }
        for shrink in shrinks.iter().filter(|shrink| shrink.node_id == node.id) {
            let origin = if node.detail_font_size.is_some() { "specifies detail_font_size" } else { "uses the default detail size" };
            report.push(GraphFinding {
                code: "GRAPH_NODE_DETAIL_SHRUNK".into(), severity: "info".into(), graph_id: id.into(), entity_id: node.id.clone(), element_ids: vec![shape_id.clone()], bounds,
                message: format!("Node detail was reduced from {:.1}px to {:.1}px so that its last line is not a short fragment, because detail_fit is shrink; the node {origin} {:.1}px. Set detail_fit to wrap to keep the size, or widen the node or shorten the detail.", shrink.from, shrink.to, detail_size(node)),
                slide_id: None, lines: None, font_size: Some(shrink.to),
            });
        }
        let heading_lines = node.label.replace("\r\n", "\n").replace('\r', "\n").split('\n').count();
        let Some(heading) = format.paragraphs.get(..heading_lines).filter(|_| !node.label.is_empty()) else { continue; };
        let Some(style) = heading.first().and_then(|paragraph| paragraph.runs.first()).map(|run| &run.style) else { report.status = "partial".into(); continue; };
        let (Some(font_size), Some(bold)) = (style.font_size, style.bold) else { report.status = "partial".into(); continue; };
        let Some([x, y, width, height]) = text_frame(element, bounds) else { continue; };
        let text = crate::rich_text::plain_text(heading);
        let Ok((metrics, _)) = crate::layout::graph_text_metrics(&text, width, height, font_size, bold, theme) else { report.status = "partial".into(); continue; };
        let single_line = !node.label.contains('\n') && !node.label.contains('\r');
        let shrunk_heading = node.label_fit == GraphLabelFit::Shrink && single_line && font_size + 1e-9 < node.font_size;
        let capped_detail = shrunk_heading && node.detail.is_some() && detail_size(node) > font_size + 1e-9;
        let detail_note = if capped_detail {
            let origin = if node.detail_font_size.is_some() { format!("detail_font_size {:.1}px", detail_size(node)) } else { format!("default detail size {:.1}px", detail_size(node)) };
            format!(" Node detail ({origin}) was capped to {font_size:.1}px so it does not exceed the heading.")
        } else { String::new() };
        if metrics.lines > node.label.lines().count().max(1) {
            let shrink_limit = node.label_fit == GraphLabelFit::Shrink && single_line;
            report.push(GraphFinding {
                code: if shrink_limit { "GRAPH_NODE_LABEL_SHRINK_LIMIT" } else { "GRAPH_NODE_LABEL_WRAPPED" }.into(),
                severity: if shrink_limit { "warning" } else { "info" }.into(), graph_id: id.into(), entity_id: node.id.clone(),
                element_ids: vec![shape_id], bounds: [x, y, width, height],
                message: if shrink_limit { format!("A single line does not fit at the 12px floor; retained wrapping.{detail_note} Widen the node or shorten the label.") } else { "Node label wraps into additional lines; widen the node or opt into label_fit:shrink.".into() },
                slide_id: None, lines: Some(metrics.lines), font_size: Some(font_size),
            });
        } else if shrunk_heading {
            report.push(GraphFinding {
                code: "GRAPH_NODE_LABEL_SHRUNK".into(), severity: "info".into(), graph_id: id.into(), entity_id: node.id.clone(),
                element_ids: vec![shape_id], bounds: [x, y, width, height],
                message: format!("Node label was reduced from {:.1}px to {font_size:.1}px to fit a single line, because label_fit is shrink.{detail_note} Set label_fit to wrap to keep the size, or widen the node or shorten the label.", node.font_size),
                slide_id: None, lines: Some(metrics.lines), font_size: Some(font_size),
            });
        }
    }
    report
}

pub(crate) fn annotate_transaction(mut result: crate::document::TransactionResult, targets: &BTreeSet<(String, String)>) -> crate::document::TransactionResult {
    if targets.is_empty() { return result; }
    let mut report = GraphDiagnostics::default();
    for (slide_id, id) in targets {
        let Some(part) = result.document.parts.iter().find(|part| part.slide_id == *slide_id && part.element_id == *id) else { continue; };
        if !matches!(part.spec.data, crate::parts::PartData::Diagram { .. }) { continue; }
        let Some(slide) = result.document.deck.slides.iter().find(|slide| slide.id == *slide_id) else { report.status = "partial".into(); continue; };
        let Some(element) = slide.elements.iter().find(|element| element.bounds().0 == id) else { report.status = "partial".into(); continue; };
        if part.stale || !crate::parts::state::render_matches(element, &part.render_sha256) { report.status = "partial".into(); continue; }
        let Ok((render_id, spec, _)) = crate::parts::graph_render_context(id, &part.spec) else { report.status = "partial".into(); continue; };
        let fallback = Theme::default();
        let theme = crate::design::slide_theme(slide, result.document.deck.design.as_ref()).unwrap_or(&fallback);
        // Only a new render shows which details the widow fit reduced, so a diagram that does not allow it is not rendered again.
        let shrinks = if spec.nodes.iter().any(|node| node.detail.is_some() && node.detail_fit == GraphDetailFit::Shrink) {
            match with_detail_shrinks(|| crate::parts::create_with_theme(id, &part.spec, theme)) {
                (Ok(rendered), shrinks) if crate::parts::state::render_matches(&rendered, &part.render_sha256) => shrinks,
                _ => { report.status = "partial".into(); Vec::new() }
            }
        } else { Vec::new() };
        let found = diagnostics(&render_id, &spec, element, theme, &shrinks);
        if found.status != "complete" { report.status = "partial".into(); }
        for mut finding in found.findings {
            finding.graph_id = id.clone(); finding.slide_id = Some(slide_id.clone());
            report.push(finding);
        }
    }
    result.diagnostics = Some(report);
    result
}

/// The code of a finding that an author is told wherever the diagram is checked: among the warnings of guided validation and creation and in
/// preflight, not only in the diagnostics of the transaction that drew the diagram (issue 141). These are the findings of warning severity
/// and, of the info findings, the edge label that wraps, which nothing but a preview shows otherwise. `None` for every other finding.
pub(crate) fn author_code(finding: &GraphFinding) -> Option<&'static str> {
    ["GRAPH_LABEL_OVERLAP", "GRAPH_LABEL_BORDER_OVERLAP", "GRAPH_EDGE_LABEL_WRAPPED", "GRAPH_NODE_LABEL_SHRINK_LIMIT", "GRAPH_NODE_PADDING"].into_iter().find(|code| *code == finding.code)
}

/// Such a finding in words that stand alone: outside the diagram's own diagnostics nothing else says which diagram and which of its nodes
/// or edges the finding is about.
pub(crate) fn author_message(part_id: &str, finding: &GraphFinding) -> String {
    format!("{} '{}' of diagram '{part_id}': {}", if finding.code.starts_with("GRAPH_NODE_") { "Node" } else { "Edge" }, finding.entity_id, finding.message)
}

/// The field of the graph that such a finding is about, as a pointer below the graph.
pub(crate) fn author_pointer(spec: &GraphSpec, finding: &GraphFinding) -> Option<String> {
    match finding.code.as_str() {
        "GRAPH_NODE_PADDING" => spec.nodes.iter().position(|node| node.id == finding.entity_id).map(|index| format!("/nodes/{index}")),
        "GRAPH_NODE_LABEL_SHRINK_LIMIT" => spec.nodes.iter().position(|node| node.id == finding.entity_id).map(|index| format!("/nodes/{index}/label")),
        _ => spec.edges.iter().position(|edge| edge.id == finding.entity_id).map(|index| format!("/edges/{index}/label")),
    }
}

/// Those findings for the verified managed diagrams of a slide, each with the ID of its part and its standalone message.
pub(crate) fn managed_findings(document: &crate::document::Document, slide_id: &str) -> Vec<(String, String, GraphFinding)> {
    let Some(slide) = document.deck.slides.iter().find(|slide| slide.id == slide_id) else { return Vec::new(); };
    let fallback = Theme::default();
    let theme = crate::design::slide_theme(slide, document.deck.design.as_ref()).unwrap_or(&fallback);
    let mut findings = Vec::new();
    for part in document.parts.iter().filter(|part| part.slide_id == slide.id && !part.stale) {
        let crate::parts::PartData::Diagram { .. } = &part.spec.data else { continue; };
        let Some(element) = slide.elements.iter().find(|element| element.bounds().0 == part.element_id) else { continue; };
        if !crate::parts::state::render_matches(element, &part.render_sha256) { continue; }
        let Ok((id, spec, _)) = crate::parts::graph_render_context(&part.element_id, &part.spec) else { continue; };
        for finding in diagnostics(&id, &spec, element, theme, &[]).findings {
            if author_code(&finding).is_some() { findings.push((part.element_id.clone(), author_message(&part.element_id, &finding), finding)); }
        }
    }
    findings
}

// Managed diagrams whose element still is what their record rendered: the part is not stale and the render hash matches.
fn verified_diagrams<'a>(document: &'a crate::document::Document, slide: &'a crate::model::Slide) -> Vec<(&'a Element, String, GraphSpec, f64)> {
    let mut diagrams = Vec::new();
    for part in document.parts.iter().filter(|part| part.slide_id == slide.id && !part.stale) {
        let crate::parts::PartData::Diagram { .. } = &part.spec.data else { continue; };
        let Some(element) = slide.elements.iter().find(|element| element.bounds().0 == part.element_id) else { continue; };
        if !crate::parts::state::render_matches(element, &part.render_sha256) { continue; }
        let Ok((id, spec, content_height)) = crate::parts::graph_render_context(&part.element_id, &part.spec) else { continue; };
        let Ok(prefix) = render_prefix(&id, &spec) else { continue; };
        diagrams.push((element, prefix, spec, content_height));
    }
    diagrams
}

/// The IDs of the group frames in verified managed diagrams. Such a frame is a drawn region with its heading as text, not a label box:
/// the diagram draws connectors above it, so only the heading's own text can collide with one.
pub(crate) fn managed_group_frames(document: &crate::document::Document, slide_id: &str) -> BTreeSet<String> {
    let Some(slide) = document.deck.slides.iter().find(|slide| slide.id == slide_id) else { return BTreeSet::new(); };
    verified_diagrams(document, slide).into_iter()
        .flat_map(|(_, prefix, spec, _)| spec.groups.iter().map(|group| format!("{prefix}-g-{}", group.id)).collect::<Vec<_>>()).collect()
}

/// What a verified managed diagram says about the text of one node, so that a SMALL_TEXT finding can name the node and say what to change.
pub(crate) struct ManagedNodeText {
    pub part_id: String,
    pub node_id: String,
    /// The smallest drawn size of the heading and of the detail, in the coordinates of the diagram's children.
    pub heading: Option<f64>,
    pub detail: Option<f64>,
    /// The detail size the node asks for: its `detail_font_size`, or the default.
    pub detail_requested: Option<f64>,
    pub detail_explicit: bool,
    pub detail_fit: GraphDetailFit,
}

/// The text sizes of the node shapes of verified managed diagrams on a slide, by shape ID. A node is identified by the shape ID that the
/// diagram's own prefix and the node ID produce, never by taking an ID apart.
pub(crate) fn managed_node_text(document: &crate::document::Document, slide_id: &str) -> BTreeMap<String, ManagedNodeText> {
    let mut nodes = BTreeMap::new();
    let Some(slide) = document.deck.slides.iter().find(|slide| slide.id == slide_id) else { return nodes; };
    for (element, prefix, spec, _) in verified_diagrams(document, slide) {
        let Element::Group { id: part_id, children, .. } = element else { continue; };
        let placed_children = placed(children);
        for node in &spec.nodes {
            let shape_id = format!("{prefix}-n-{}", node.id);
            let Some((Element::Shape { font_size, format, .. }, _)) = placed_children.iter().find(|(element, _)| element.bounds().0 == shape_id) else { continue; };
            let heading_lines = if node.label.is_empty() { 0 } else { node.label.replace("\r\n", "\n").replace('\r', "\n").split('\n').count() };
            let (heading, detail) = format.paragraphs.split_at(heading_lines.min(format.paragraphs.len()));
            let smallest = |paragraphs: &[crate::rich_text::RichParagraph]| paragraphs.iter().flat_map(|paragraph| &paragraph.runs)
                .filter(|run| !run.text.trim().is_empty()).map(|run| run.style.font_size.unwrap_or(*font_size)).reduce(f64::min);
            nodes.insert(shape_id, ManagedNodeText {
                part_id: part_id.clone(), node_id: node.id.clone(), heading: smallest(heading), detail: node.detail.as_ref().and_then(|_| smallest(detail)),
                detail_requested: node.detail.as_ref().map(|_| detail_size(node)), detail_explicit: node.detail_font_size.is_some(), detail_fit: node.detail_fit,
            });
        }
    }
    nodes
}

/// Which text of a diagram a `ManagedAnnotation` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AnnotationKind { EdgeLabel, EdgeBadge, GroupHeader }

impl AnnotationKind {
    fn owner(self) -> &'static str { if self == Self::GroupHeader { "group" } else { "edge" } }
    fn text(self) -> &'static str { match self { Self::EdgeLabel => "its label", Self::EdgeBadge => "the number in its badge", Self::GroupHeader => "its heading" } }
    fn field(self) -> &'static str { match self { Self::EdgeLabel => "label_font_size", Self::EdgeBadge => "badge.font_size", Self::GroupHeader => "header_font_size" } }
    fn maximum(self) -> f64 { match self { Self::EdgeLabel => 40.0, Self::EdgeBadge | Self::GroupHeader => 32.0 } }
    /// The field that the text has to fit, with the largest value `validate` accepts for it: the size of a badge, the height of a group's
    /// header band. `validate` ties it to the font size. A label has no such frame.
    fn extent_field(self) -> Option<(&'static str, f64)> { match self { Self::EdgeLabel => None, Self::EdgeBadge => Some(("badge.size", 64.0)), Self::GroupHeader => Some(("header_height", 128.0)) } }
}

/// A text of a diagram that guided creation keeps at the size the diagram draws it, so the body floor does not raise it: the label or the
/// badge of an edge, or the heading of a group. It says which text it is and where the spec sets its size.
#[derive(Clone, Debug)]
pub(crate) struct ManagedAnnotation {
    pub element_id: String,
    pub kind: AnnotationKind,
    /// The ID of the edge or group that the text belongs to.
    pub owner_id: String,
    /// The size the spec asks for in the diagram's own coordinates: `label_font_size` (16 when omitted), `badge.font_size` or
    /// `header_font_size` (18 when omitted).
    pub requested: f64,
    pub explicit: bool,
    /// Where the size is set, as a JSON Pointer into the graph (`/edges/0/label_font_size`).
    pub pointer: String,
    /// The value of `AnnotationKind::extent_field`: the `badge.size` or the `header_height` that the font has to fit; 0 for a label.
    pub extent: f64,
    /// The digits of the number in a badge, which the badge has to be wide enough for; 0 for the other texts.
    pub digits: usize,
}

impl ManagedAnnotation {
    /// The value of `extent_field` that a font of `font` px needs when the diagram is drawn at `scale`. A group's band needs what `validate`
    /// requires. A badge needs that too, and what the layout check of the finished slide requires: the check takes the text insets of a shape
    /// (12px across, 8px down, see `TextFormat::content_frame`) off the badge as drawn, and the insets do not scale with the diagram, so a badge
    /// needs `inset / scale` beyond the text, which is more than `validate` asks.
    fn extent_needed(&self, font: f64, scale: f64) -> f64 {
        match self.kind {
            AnnotationKind::EdgeLabel => 0.0,
            AnnotationKind::EdgeBadge => {
                let across = self.digits as f64 * font * 0.65;
                (font * 1.25 + 4.0).max(across + 8.0).max(font * 1.25 + 8.0 / scale).max(across + 12.0 / scale)
            }
            AnnotationKind::GroupHeader => font * 1.25 + 12.0,
        }
    }

    /// The message and repair advice for this text drawn at `effective` px on the page, below `floor`; `None` when it is not below.
    /// The size to ask for is the floor divided by the scale that the diagram is drawn at, an estimate because the scale follows the frame.
    /// Where `validate` ties the size to a frame that the text has to fit, the advice names the size that frame needs as well.
    pub(crate) fn small_text(&self, part_id: &str, effective: f64, floor: f64) -> Option<(String, Vec<String>)> {
        if !effective.is_finite() || effective <= 0.0 || effective + 0.01 >= floor { return None; }
        let scale = effective / self.requested;
        let (owner, field, maximum) = (self.kind.owner(), self.kind.field(), self.kind.maximum());
        let asked = format!("{field} {}{}", self.requested, if self.explicit { "" } else { " by default" });
        let message = format!("{} '{}' of diagram '{part_id}': {} is drawn at {effective:.1}px, below the requested {floor}px floor ({asked}, drawn at {scale:.2} of its size on this slide)",
            if self.kind == AnnotationKind::GroupHeader { "Group" } else { "Edge" }, self.owner_id, self.kind.text());
        let recommended = (floor / scale).ceil();
        let frame = self.kind.extent_field().map(|(extent_field, largest)| (extent_field, largest, self.extent_needed(recommended, scale).ceil()));
        let advice = match frame {
            _ if recommended > maximum => format!("{field} on {owner} '{}' allows at most {maximum}, which does not reach {floor}px at the scale {scale:.2}; shorten the diagram's content so that the part is drawn larger, or accept this size", self.owner_id),
            Some((extent_field, largest, needed)) if needed > largest => format!("{field} on {owner} '{}' would have to be about {recommended} to reach {floor}px at the scale {scale:.2}, which needs {extent_field} of at least {needed}, and {extent_field} allows at most {largest}; shorten the diagram's content so that the part is drawn larger, or accept this size", self.owner_id),
            _ => {
                let held = match frame {
                    Some((extent_field, _, needed)) if needed > self.extent + 1e-9 => format!(" That size needs {extent_field} of at least {needed} (it is {}).", self.extent),
                    _ => String::new(),
                };
                format!("Set {field} on {owner} '{}' to about {recommended}: {floor}px divided by the scale {scale:.2}.{held} The scale follows the part's frame, so check the preview", self.owner_id)
            }
        };
        let suggestions = vec![advice, format!("Change it through update_part or update_graph on '{part_id}', not by editing the text element")];
        Some((message, suggestions))
    }
}

/// The group headings, edge labels and edge badges of a graph that carry text, drawn under `prefix` (see `render_prefix`): the texts that
/// `fixed_annotation_ids` lists. A group's heading is the text of its frame.
fn annotations_under(prefix: &str, spec: &GraphSpec) -> Vec<ManagedAnnotation> {
    let mut found = Vec::new();
    for (index, group) in spec.groups.iter().enumerate().filter(|(_, group)| !group.label.is_empty()) {
        found.push(ManagedAnnotation { element_id: format!("{prefix}-g-{}", group.id), kind: AnnotationKind::GroupHeader, owner_id: group.id.clone(),
            requested: group.header_font_size(), explicit: group.header_font_size.is_some(), pointer: format!("/groups/{index}/header_font_size"), extent: group.header_height(), digits: 0 });
    }
    for (index, edge) in spec.edges.iter().enumerate() {
        if !edge.label.is_empty() {
            found.push(ManagedAnnotation { element_id: format!("{prefix}-et-{}", edge.id), kind: AnnotationKind::EdgeLabel, owner_id: edge.id.clone(),
                requested: edge.label_font_size.unwrap_or(16.0), explicit: edge.label_font_size.is_some(), pointer: format!("/edges/{index}/label_font_size"), extent: 0.0, digits: 0 });
        }
        if let Some(badge) = &edge.badge {
            found.push(ManagedAnnotation { element_id: format!("{prefix}-eb-{}", edge.id), kind: AnnotationKind::EdgeBadge, owner_id: edge.id.clone(),
                requested: badge.font_size, explicit: true, pointer: format!("/edges/{index}/badge/font_size"), extent: badge.size, digits: badge.number.to_string().len() });
        }
    }
    found
}

/// The group headings, edge labels and edge badges of the graph drawn as part `id`.
pub(crate) fn managed_annotations(id: &str, spec: &GraphSpec) -> Result<Vec<ManagedAnnotation>> { Ok(annotations_under(&render_prefix(id, spec)?, spec)) }

/// The smallest size at which the text of the element `id` inside `element` is drawn, in the coordinates of `element`'s children.
pub(crate) fn drawn_size(element: &Element, id: &str) -> Option<f64> {
    crate::model::element_list(std::slice::from_ref(element)).into_iter().find_map(|candidate| match candidate {
        Element::Text { id: candidate, font_size, format, .. } | Element::Shape { id: candidate, font_size, format, .. } if candidate == id => Some(
            format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter(|run| !run.text.trim().is_empty())
                .map(|run| run.style.font_size.unwrap_or(*font_size)).reduce(f64::min).unwrap_or(*font_size)),
        _ => None,
    })
}

/// What `managed_annotations` says about the verified managed diagrams of a slide, by the ID of the text it names, with the diagram's ID.
pub(crate) fn managed_annotation_text(document: &crate::document::Document, slide_id: &str) -> BTreeMap<String, (String, ManagedAnnotation)> {
    let mut found = BTreeMap::new();
    let Some(slide) = document.deck.slides.iter().find(|slide| slide.id == slide_id) else { return found; };
    for (element, prefix, spec, _) in verified_diagrams(document, slide) {
        let Element::Group { id: part_id, .. } = element else { continue; };
        for annotation in annotations_under(&prefix, &spec) { found.insert(annotation.element_id.clone(), (part_id.clone(), annotation)); }
    }
    found
}

pub(crate) fn managed_badge_pairs(document: &crate::document::Document, slide_id: &str) -> BTreeSet<(String, String)> {
    let mut pairs = BTreeSet::new();
    let Some(slide) = document.deck.slides.iter().find(|slide| slide.id == slide_id) else { return pairs; };
    for (element, prefix, spec, content_height) in verified_diagrams(document, slide) {
        let Element::Group { view_width, view_height, children, .. } = element else { continue; };
        let scale = [view_width / WIDTH, view_height / content_height];
        for edge in spec.edges.iter().filter(|edge| edge.badge.is_some()) {
            let badge_id = format!("{prefix}-eb-{}", edge.id);
            let edge_id = format!("{prefix}-e-{}", edge.id);
            let Some(badge) = children.iter().find(|element| element.bounds().0 == badge_id) else { continue; };
            let Some(connector) = children.iter().find(|element| element.bounds().0 == edge_id) else { continue; };
            if badge_pair_matches(&prefix, &spec, edge, badge, connector, scale) { pairs.insert((badge_id, edge_id)); }
        }
    }
    pairs
}

fn badge_pair_matches(prefix: &str, spec: &GraphSpec, edge: &GraphEdge, element: &Element, connector: &Element, scale: [f64; 2]) -> bool {
    let Some(badge) = &edge.badge else { return false; };
    let Some(source) = spec.nodes.iter().find(|node| node.id == edge.source) else { return false; };
    let Some(target) = spec.nodes.iter().find(|node| node.id == edge.target) else { return false; };
    let points = edge_points(source, target, edge);
    let Ok((center, _)) = route_anchor(&points, badge.position) else { return false; };
    let Element::Shape { preset, text, fill, stroke, color, bold, rotation, format, .. } = element else { return false; };
    if preset != "ellipse" || text != &badge.number.to_string() || fill != &badge.fill || stroke != &edge.color || color != &badge.color
        || !bold || *rotation != 0.0 || format.alignment != TextAlign::Center || format.vertical != VerticalAlign::Middle
        || !format.paragraphs.is_empty() || format.italic || format.underline
        || element.visual().is_some() || connector.visual().is_some() { return false; }
    let (_, left, top, width, height) = element.bounds();
    let expected = [(center[0] - badge.size / 2.0) * scale[0], (center[1] - badge.size / 2.0) * scale[1], badge.size * scale[0], badge.size * scale[1]];
    let tolerance = 1.0 / 9525.0 + WIDTH.max(HEIGHT) * scale[0].max(scale[1]) * 0.000001;
    if [left, top, width, height].iter().zip(expected).any(|(actual, expected)| (actual - expected).abs() > tolerance) { return false; }
    let Element::Connector { x, y, width, height, color, arrow, flip_v, start, end, routing: Some(routing), .. } = connector else { return false; };
    if color != &edge.color || *arrow != edge.arrow || *flip_v || routing.start_arrow != edge.start_arrow || routing.dashed != edge.dashed
        || routing.custom != (edge.route == Route::Manual) || routing.points.len() != points.len()
        || start.as_ref().is_none_or(|binding| binding.element_id != format!("{prefix}-n-{}", source.id))
        || end.as_ref().is_none_or(|binding| binding.element_id != format!("{prefix}-n-{}", target.id)) { return false; }
    routing.points.iter().zip(points).all(|(actual, expected)|
        (x + actual[0] * width - expected[0] * scale[0]).abs() <= tolerance
        && (y + actual[1] * height - expected[1] * scale[1]).abs() <= tolerance)
}

pub(crate) fn small_annotation_ids(id: &str, spec: &GraphSpec) -> Result<BTreeSet<String>> {
    let prefix = render_prefix(id, spec)?;
    let mut ids = BTreeSet::new();
    for edge in &spec.edges {
        if edge.label_font_size.is_some_and(|size| size < 12.0) { ids.insert(format!("{prefix}-et-{}", edge.id)); }
        if edge.badge.as_ref().is_some_and(|badge| badge.font_size < 12.0) { ids.insert(format!("{prefix}-eb-{}", edge.id)); }
    }
    for group in &spec.groups {
        if group.header_font_size.is_some_and(|size| size < 12.0) { ids.insert(format!("{prefix}-gt-{}", group.id)); }
    }
    Ok(ids)
}

pub(crate) fn fixed_annotation_ids(id: &str, spec: &GraphSpec) -> Result<BTreeSet<String>> {
    let prefix = render_prefix(id, spec)?;
    Ok(spec.groups.iter().map(|group| format!("{prefix}-g-{}", group.id))
        .chain(spec.edges.iter().flat_map(|edge| [format!("{prefix}-et-{}", edge.id), format!("{prefix}-eb-{}", edge.id)])).collect())
}

pub(crate) fn cap_detail_fonts(id: &str, spec: &GraphSpec, children: &mut [Element]) -> Result<()> {
    let prefix = render_prefix(id, spec)?;
    for node in spec.nodes.iter().filter(|node| node.detail.is_some()) {
        let heading_id = format!("{prefix}-nt-{}", node.id);
        let heading_size = children.iter().find_map(|element| match element {
            Element::Text { id, font_size, .. } if id == &heading_id => Some(*font_size), _ => None,
        }).ok_or_else(|| Error::Invalid("graph detail heading is missing".into()))?;
        let detail_id = format!("{prefix}-nd-{}", node.id);
        for element in children.iter_mut() {
            if let Element::Text { id, font_size, .. } = element {
                if id == &detail_id { *font_size = font_size.min(heading_size); }
            }
        }
    }
    Ok(())
}

pub(crate) fn fit_node_labels(id: &str, spec: &GraphSpec, children: &mut [Element], theme: &Theme) -> Result<()> {
    let prefix = render_prefix(id, spec)?;
    for node in spec.nodes.iter().filter(|node| node.label_fit == GraphLabelFit::Shrink && !node.label.contains('\n') && !node.label.contains('\r')) {
        let heading_id = format!("{prefix}-nt-{}", node.id);
        for child in children.iter_mut() {
            let Element::Text { id, text, width, height, font_size, bold, .. } = child else { continue; };
            if id != &heading_id { continue; }
            let mut size = *font_size;
            loop {
                let (metrics, _) = crate::layout::graph_text_metrics(text, *width, *height, size, *bold, theme)?;
                if metrics.lines <= 1 && !metrics.overflow && metrics.missing_glyphs == 0 { *font_size = size; break; }
                if size <= 12.0 { break; }
                size = (size - 0.5).max(12.0);
            }
        }
    }
    Ok(())
}

/// A node detail that `fit_detail_widows` reduced, with the sizes it started and ended at.
#[derive(Clone, Debug)]
pub(crate) struct DetailShrink { pub node_id: String, pub from: f64, pub to: f64 }

thread_local! { static DETAIL_SHRINKS: std::cell::RefCell<Option<Vec<DetailShrink>>> = const { std::cell::RefCell::new(None) }; }

/// Runs `render` and returns which details `fit_detail_widows` reduced while it ran, so diagnostics can report them.
pub(crate) fn with_detail_shrinks<T>(render: impl FnOnce() -> T) -> (T, Vec<DetailShrink>) {
    let outer = DETAIL_SHRINKS.with(|records| records.replace(Some(Vec::new())));
    let value = render();
    let records = DETAIL_SHRINKS.with(|records| records.replace(outer)).unwrap_or_default();
    (value, records)
}

pub(crate) fn fit_detail_widows(id: &str, spec: &GraphSpec, children: &mut [Element], theme: &Theme) -> Result<()> {
    let prefix = render_prefix(id, spec)?;
    // Only a node that asked for detail_fit:"shrink" may have its detail reduced; wrapping keeps the size and accepts a short last line.
    for node in spec.nodes.iter().filter(|node| node.detail.is_some() && node.detail_fit == GraphDetailFit::Shrink) {
        let detail_id = format!("{prefix}-nd-{}", node.id);
        for child in children.iter_mut() {
            let Element::Text { id, text, width, height, font_size, bold, .. } = child else { continue; };
            if id != &detail_id { continue; }
            let (_, orphan) = crate::layout::graph_text_metrics(text, *width, *height, *font_size, *bold, theme)?;
            if !orphan { continue; }
            let mut size = *font_size;
            while size > 12.0 {
                size = (size - 0.5).max(12.0);
                let (metrics, orphan) = crate::layout::graph_text_metrics(text, *width, *height, size, *bold, theme)?;
                if !metrics.overflow && metrics.missing_glyphs == 0 && !orphan {
                    let previous = *font_size;
                    DETAIL_SHRINKS.with(|records| if let Some(records) = records.borrow_mut().as_mut() {
                        if let Some(existing) = records.iter_mut().find(|entry| entry.node_id == node.id) { existing.to = size; }
                        else { records.push(DetailShrink { node_id: node.id.clone(), from: previous, to: size }); }
                    });
                    *font_size = size; break;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn detail_node_text_ids(id: &str, spec: &GraphSpec) -> Result<BTreeSet<String>> {
    let prefix = render_prefix(id, spec)?;
    Ok(spec.nodes.iter().filter(|node| node.detail.is_some())
        .flat_map(|node| [format!("{prefix}-nt-{}", node.id), format!("{prefix}-nd-{}", node.id)]).collect())
}

pub(crate) fn node_locations(id: &str, spec: &GraphSpec) -> Result<crate::parts::TextLocations> {
    let prefix = render_prefix(id, spec)?;
    Ok(spec.nodes.iter().enumerate().map(|(index, node)| {
        (format!("{prefix}-n-{}", node.id), crate::parts::TextLocation {
            place: format!("node '{}' (nodes[{index}])", node.id),
            pointer: format!("/data/graph/nodes/{index}"),
        })
    }).collect())
}

struct DetailNodePartition {
    heading_size: f64,
    heading_box: f64,
    detail_size: f64,
    detail_box: f64,
    gap: f64,
}

#[allow(clippy::too_many_arguments)]
fn measure_detail_node(
    prefix: &str,
    index: usize,
    node: &GraphNode,
    detail: &str,
    width: f64,
    total_height: f64,
    gap: f64,
    detail_cap: f64,
    theme: &Theme,
    diagram_pointers: bool,
) -> Result<std::result::Result<DetailNodePartition, crate::parts::PartOverflow>> {
    let mut heading_size = node.font_size;
    if node.label_fit == GraphLabelFit::Shrink && !node.label.contains('\n') && !node.label.contains('\r') {
        let mut candidate = heading_size;
        loop {
            let (metrics, _) = crate::layout::graph_text_metrics(&node.label, width, total_height, candidate, node.heading_bold, theme)?;
            if metrics.lines <= 1 && !metrics.overflow && metrics.missing_glyphs == 0 { heading_size = candidate; break; }
            if candidate <= 12.0 { heading_size = 12.0; break; }
            candidate = (candidate - 0.5).max(12.0);
        }
    }
    let (heading_metrics, _) = crate::layout::graph_text_metrics(&node.label, width, 4096.0, heading_size, node.heading_bold, theme)?;
    if heading_metrics.missing_glyphs > 0 {
        return Ok(Err(crate::parts::PartOverflow {
            pointer: diagram_pointers.then(|| format!("/data/graph/nodes/{index}/label")),
            message: format!("graph node '{}' ({prefix}-n-{}) label contains unavailable glyphs", node.id, node.id),
            missing_glyphs: true, measured: None, available: None,
        }));
    }
    let effective_detail_size = detail_cap.min(detail_size(node)).min(heading_size);
    let (detail_metrics, _) = crate::layout::graph_text_metrics(detail, width, 4096.0, effective_detail_size, false, theme)?;
    if detail_metrics.missing_glyphs > 0 {
        return Ok(Err(crate::parts::PartOverflow {
            pointer: diagram_pointers.then(|| format!("/data/graph/nodes/{index}/detail")),
            message: format!("graph node '{}' ({prefix}-n-{}) detail contains unavailable glyphs", node.id, node.id),
            missing_glyphs: true, measured: None, available: None,
        }));
    }
    let heading_needed = f64::from(heading_metrics.measured_height);
    let detail_needed = f64::from(detail_metrics.measured_height);
    let heading_box = heading_needed.max(15.0);
    let heading_wide = f64::from(heading_metrics.measured_width) > width + 1.0;
    let detail_wide = f64::from(detail_metrics.measured_width) > width + 1.0;
    if !heading_wide && !detail_wide && heading_box + gap + detail_needed <= total_height + 1.0 {
        return Ok(Ok(DetailNodePartition {
            heading_size,
            heading_box,
            detail_size: effective_detail_size,
            detail_box: (total_height - heading_box - gap).max(detail_needed),
            gap,
        }));
    }
    let detail_one_line = (effective_detail_size * 1.15).ceil().max(15.0);
    if heading_wide || heading_box + gap + detail_one_line > total_height + 1.0 {
        let (measured_px, available_px, axis) = if heading_wide && heading_box + gap + detail_one_line <= total_height + 1.0 {
            (heading_metrics.measured_width.ceil() as u32, width.floor().max(0.0) as u32, "width ")
        } else {
            (heading_needed.ceil() as u32, (total_height - gap - detail_one_line).floor().max(0.0) as u32, "")
        };
        Ok(Err(crate::parts::PartOverflow {
            pointer: diagram_pointers.then(|| format!("/data/graph/nodes/{index}/label")),
            message: format!("graph node '{}' ({prefix}-n-{}) label does not fit at {heading_size}px ({axis}measured {measured_px}px > available {available_px}px before {gap:.0}px gap and detail); enlarge the node, widen it, shorten the label or set label_fit to shrink", node.id, node.id),
            missing_glyphs: false, measured: Some(measured_px), available: Some(available_px),
        }))
    } else {
        let available_px = (total_height - heading_box - gap).floor().max(0.0) as u32;
        let (measured_px, available_px, axis) = if detail_wide && detail_needed <= total_height - heading_box - gap + 1.0 {
            (detail_metrics.measured_width.ceil() as u32, width.floor().max(0.0) as u32, "width ")
        } else {
            (detail_needed.ceil() as u32, available_px, "")
        };
        Ok(Err(crate::parts::PartOverflow {
            pointer: diagram_pointers.then(|| format!("/data/graph/nodes/{index}/detail")),
            message: format!("graph node '{}' ({prefix}-n-{}) detail does not fit at {effective_detail_size}px ({axis}measured {measured_px}px > available {available_px}px after {:.0}px label and {gap:.0}px gap); enlarge the node, widen it or shorten the detail", node.id, node.id, heading_box.ceil()),
            missing_glyphs: false, measured: Some(measured_px), available: Some(available_px),
        }))
    }
}

/// Sizes and partitions every node's heading (`-nt-`) and detail (`-nd-`) inside the node's current content box, and runs non-detail text
/// fitting and label-overlap checks. With `label_fit: "wrap"` (default), a node's heading keeps `node.font_size`, wraps across lines, and
/// leaves the remaining height after the gap to `detail`. Only `label_fit: "shrink"` reduces a single-line heading down to 12px.
pub(crate) fn finish_fitted_graph(id: &str, spec: &GraphSpec, children: &mut [Element], theme: &Theme, diagram_pointers: bool) -> std::result::Result<(), crate::parts::PartFailure> {
    let prefix = render_prefix(id, spec)?;
    let small = small_annotation_ids(id, spec)?;
    let skip = detail_node_text_ids(id, spec)?;
    if let Err(error) = crate::layout::fit_part_text_except(children, theme, &small, &skip) {
        if let Error::Invalid(message) = &error {
            for (index, node) in spec.nodes.iter().enumerate().filter(|(_, node)| node.detail.is_none()) {
                let heading_id = format!("{prefix}-nt-{}", node.id);
                if let Some(reason) = message.strip_prefix(&format!("part text {heading_id} ")) {
                    let frame = children.iter().find(|child| child.bounds().0 == heading_id);
                    let (width, available) = frame.map_or((0.0, 0), |child| { let (_, _, _, w, h) = child.bounds(); (w, h.floor().max(0.0) as u32) });
                    let missing_glyphs = reason.contains("unavailable glyphs");
                    let measured = crate::layout::graph_text_metrics(&node.label, width, 4096.0, 12.0, node.heading_bold, theme).ok().map(|(m, _)| m.measured_height.ceil() as u32);
                    let text_message = if missing_glyphs {
                        format!("graph node '{}' ({prefix}-n-{}) label contains unavailable glyphs", node.id, node.id)
                    } else {
                        let detail = measured.map_or_else(|| format!("available {available}px"), |need| format!("measured {need}px > available {available}px"));
                        format!("graph node '{}' ({prefix}-n-{}) label does not fit at 12px ({detail}); enlarge the node, widen it or shorten the label", node.id, node.id)
                    };
                    return Err(crate::parts::PartFailure::Overflow(vec![crate::parts::PartOverflow {
                        pointer: diagram_pointers.then(|| format!("/data/graph/nodes/{index}/label")),
                        message: text_message,
                        missing_glyphs,
                        measured,
                        available: Some(available),
                    }]));
                }
            }
        }
        return Err(public_label_error(id, spec, error).into());
    }
    fit_node_labels(id, spec, children, theme)?;
    let mut overflows = Vec::new();
    for (index, node) in spec.nodes.iter().enumerate() {
        let Some(detail) = &node.detail else { continue; };
        let heading_id = format!("{prefix}-nt-{}", node.id);
        let detail_id = format!("{prefix}-nd-{}", node.id);
        let Some(heading_index) = children.iter().position(|child| child.bounds().0 == heading_id) else {
            return Err(Error::Invalid("graph detail heading is missing".into()).into());
        };
        let Some(detail_index) = children.iter().position(|child| child.bounds().0 == detail_id) else {
            return Err(Error::Invalid("graph detail body is missing".into()).into());
        };
        let (_, _, top, width, old_heading_height) = children[heading_index].bounds();
        let (_, _, old_detail_top, _, old_detail_height) = children[detail_index].bounds();
        let total_height = (old_detail_top + old_detail_height - top).max(0.0);
        let gap = (old_detail_top - (top + old_heading_height)).clamp(4.0, 8.0);
        match measure_detail_node(&prefix, index, node, detail, width, total_height, gap, f64::INFINITY, theme, diagram_pointers)? {
            Ok(part) => {
                if let Element::Text { y, height, font_size, .. } = &mut children[heading_index] {
                    *y = top; *height = part.heading_box; *font_size = part.heading_size;
                }
                if let Element::Text { y, height, font_size, .. } = &mut children[detail_index] {
                    *y = top + part.heading_box + part.gap; *height = part.detail_box; *font_size = part.detail_size;
                }
            }
            Err(overflow) => overflows.push(overflow),
        }
    }
    if !overflows.is_empty() { return Err(crate::parts::PartFailure::Overflow(overflows)); }
    fit_detail_widows(id, spec, children, theme)?;
    validate_label_overlaps(id, spec, children).map_err(|error| public_label_error(id, spec, error))?;
    Ok(())
}

pub fn create(id: &str, spec: &GraphSpec, theme: &Theme) -> Result<Element> {
    create_detailed(id, spec, theme, false).map(|(element, _)| element).map_err(crate::parts::PartFailure::into_error)
}

pub(crate) fn create_detailed(id: &str, spec: &GraphSpec, theme: &Theme, diagram_pointers: bool) -> std::result::Result<(Element, crate::parts::TextLocations), crate::parts::PartFailure> {
    let mut result = create_with_label_boxes_fitted(id, spec, theme, diagram_pointers)?;
    if let Element::Group { children, .. } = &mut result {
        embed_text(id, spec, children, theme).map_err(|error| public_label_error(id, spec, error))?;
    }
    validate_elements(std::slice::from_ref(&result), (1280.0, 720.0), 0, &mut BTreeSet::new(), &mut 0, &mut 0)?;
    let locations = if diagram_pointers { node_locations(id, spec)? } else { crate::parts::TextLocations::new() };
    Ok((result, locations))
}

pub(crate) fn create_with_label_boxes_fitted(id: &str, spec: &GraphSpec, theme: &Theme, diagram_pointers: bool) -> std::result::Result<Element, crate::parts::PartFailure> {
    let mut result = create_with_label_boxes_unfitted(id, spec, theme).map_err(|error| public_label_error(id, spec, error))?;
    if let Element::Group { children, .. } = &mut result {
        finish_fitted_graph(id, spec, children, theme, diagram_pointers)?;
    }
    Ok(result)
}

/// Prepares `detail` nodes on a `PartLayout` that widens horizontally (`scale_x > 1.0`) while compressing vertically (`scale_y < 1.0`):
/// partitions each `detail` node at its widened width and uncompressed height (`total_height / scale_y`) and scales the resulting heading/gap/detail
/// bands by `scale_y`, so widening a vertically compressed diagram applies the exact same vertical-compression fitting rules without regressing.
pub(crate) fn prepare_widened_compressed_nodes(id: &str, spec: &GraphSpec, children: &mut [Element], theme: &Theme, diagram_pointers: bool, scale_y: f64) -> std::result::Result<(), crate::parts::PartFailure> {
    let prefix = render_prefix(id, spec)?;
    let mut overflows = Vec::new();
    for (index, node) in spec.nodes.iter().enumerate() {
        let Some(detail) = &node.detail else { continue; };
        let heading_id = format!("{prefix}-nt-{}", node.id);
        let detail_id = format!("{prefix}-nd-{}", node.id);
        let (Some(heading_index), Some(detail_index)) = (
            children.iter().position(|child| child.bounds().0 == heading_id),
            children.iter().position(|child| child.bounds().0 == detail_id),
        ) else { continue; };
        let (_, _, top, width, old_heading_height) = children[heading_index].bounds();
        let (_, _, old_detail_top, _, old_detail_height) = children[detail_index].bounds();
        let total_height = (old_detail_top + old_detail_height - top).max(0.0);
        let scaled_gap = (old_detail_top - (top + old_heading_height)).max(0.0);
        let unscaled_gap = (scaled_gap / scale_y).clamp(4.0, 8.0);
        match measure_detail_node(&prefix, index, node, detail, width, total_height / scale_y, unscaled_gap, f64::INFINITY, theme, diagram_pointers)? {
            Ok(part) => {
                let final_gap = part.gap * scale_y;
                let min_band = ((node.font_size * 1.25).ceil() * scale_y).min((total_height - final_gap - 15.0).max(0.0));
                let scaled_heading = (part.heading_box * scale_y).max(min_band);
                let scaled_detail = (total_height - scaled_heading - final_gap).max(0.01);
                if let Element::Text { y, height, font_size, .. } = &mut children[heading_index] {
                    *y = top; *height = scaled_heading; *font_size = part.heading_size;
                }
                if let Element::Text { y, height, font_size, .. } = &mut children[detail_index] {
                    *y = top + scaled_heading + final_gap; *height = scaled_detail; *font_size = part.detail_size;
                }
            }
            Err(overflow) => overflows.push(overflow),
        }
    }
    if !overflows.is_empty() { return Err(crate::parts::PartFailure::Overflow(overflows)); }
    Ok(())
}

/// Reflows `detail` nodes after `PartLayout` narrows or vertically compresses a diagram while leaving nodes that still fit their scaled
/// boxes untouched, preserving #97's `wrap` vs `shrink` semantics and structured overflow messages when vertical height was not compressed.
pub(crate) fn reflow_post_layout_nodes(id: &str, spec: &GraphSpec, children: &mut [Element], theme: &Theme, diagram_pointers: bool, scale_y: f64) -> std::result::Result<BTreeSet<String>, crate::parts::PartFailure> {
    let vertical_compressed = scale_y + 1e-6 < 1.0;
    let prefix = render_prefix(id, spec)?;
    let mut handled = BTreeSet::new();
    let mut overflows = Vec::new();
    for (index, node) in spec.nodes.iter().enumerate() {
        let Some(detail) = &node.detail else { continue; };
        let heading_id = format!("{prefix}-nt-{}", node.id);
        let detail_id = format!("{prefix}-nd-{}", node.id);
        let (Some(heading_index), Some(detail_index)) = (
            children.iter().position(|child| child.bounds().0 == heading_id),
            children.iter().position(|child| child.bounds().0 == detail_id),
        ) else { continue; };
        let (_, _, top, width, mut old_heading_height) = children[heading_index].bounds();
        let (_, _, mut old_detail_top, _, mut old_detail_height) = children[detail_index].bounds();
        if vertical_compressed {
            let total_height = (old_detail_top + old_detail_height - top).max(0.0);
            let raw_gap = (old_detail_top - (top + old_heading_height)).max(0.0);
            let min_band = ((node.font_size * 1.25).ceil() * scale_y).min((total_height - raw_gap - 15.0).max(0.0));
            if old_heading_height + 1e-6 < min_band {
                old_heading_height = min_band;
                old_detail_top = top + old_heading_height + raw_gap;
                old_detail_height = (total_height - old_heading_height - raw_gap).max(0.01);
                if let Element::Text { height, .. } = &mut children[heading_index] { *height = old_heading_height; }
                if let Element::Text { y, height, .. } = &mut children[detail_index] { *y = old_detail_top; *height = old_detail_height; }
            }
        }
        let Element::Text { font_size: current_heading_size, .. } = &children[heading_index] else { continue; };
        let Element::Text { font_size: current_detail_size, .. } = &children[detail_index] else { continue; };
        let current_detail_cap = *current_detail_size;
        let (cur_h, _) = crate::layout::graph_text_metrics(&node.label, width, old_heading_height, *current_heading_size, node.heading_bold, theme)?;
        let (cur_d, _) = crate::layout::graph_text_metrics(detail, width, old_detail_height, current_detail_cap, false, theme)?;
        let single_line_shrink = node.label_fit == GraphLabelFit::Shrink && !node.label.contains('\n') && !node.label.contains('\r') && cur_h.lines > 1;
        if !cur_h.overflow && !cur_d.overflow && !single_line_shrink { continue; }
        if vertical_compressed && !single_line_shrink { continue; }

        handled.insert(heading_id);
        handled.insert(detail_id);
        let total_height = (old_detail_top + old_detail_height - top).max(0.0);
        let gap = (old_detail_top - (top + old_heading_height)).clamp(4.0, 8.0);
        match measure_detail_node(&prefix, index, node, detail, width, total_height, gap, current_detail_cap, theme, diagram_pointers)? {
            Ok(part) => {
                if let Element::Text { y, height, font_size, .. } = &mut children[heading_index] {
                    *y = top; *height = part.heading_box; *font_size = part.heading_size;
                }
                if let Element::Text { y, height, font_size, .. } = &mut children[detail_index] {
                    *y = top + part.heading_box + part.gap; *height = part.detail_box; *font_size = part.detail_size;
                }
            }
            Err(overflow) => overflows.push(overflow),
        }
    }
    if !overflows.is_empty() { return Err(crate::parts::PartFailure::Overflow(overflows)); }
    Ok(handled)
}

// Labels stay separate text boxes here so layout scaling and fitting can size each one; `embed_text` moves them into their shapes afterwards.
pub(crate) fn create_with_label_boxes_unfitted(id: &str, spec: &GraphSpec, theme: &Theme) -> Result<Element> {
    valid_text(id, 40)?;
    if id.is_empty() { return Err(Error::Invalid("graph root ID is required".into())); }
    validate(spec)?; crate::design::validate_theme(theme)?;
    let prefix = render_prefix(id, spec)?;
    let mut sites_by_node = BTreeMap::new();
    let mut site_indices = BTreeMap::new();
    for node in &spec.nodes {
        if !spec.edges.iter().any(|edge| edge.source == node.id && edge.source_offset.is_some_and(|offset| offset != 0.0)
            || edge.target == node.id && edge.target_offset.is_some_and(|offset| offset != 0.0)) { continue; }
        let mut sites = Vec::new();
        for edge in &spec.edges {
            let (other_id, port, offset) = if edge.source == node.id { (&edge.target, edge.source_port, edge.source_offset) }
                else if edge.target == node.id { (&edge.source, edge.target_port, edge.target_offset) } else { continue; };
            let other = spec.nodes.iter().find(|other| &other.id == other_id).ok_or_else(|| Error::Invalid("unknown connected node".into()))?;
            let point = offset_endpoint(node, port, other, offset);
            let angle = match resolved_port(node, port, other) { Port::Top => 270.0, Port::Left => 180.0, Port::Bottom => 90.0, _ => 0.0 };
            site_indices.insert((node.id.as_str(), edge.id.as_str()), sites.len() as u32);
            sites.push(crate::visual::ConnectionSite { x: ((point.0 - node.x) / node.width * 1e6).round() / 1e6, y: ((point.1 - node.y) / node.height * 1e6).round() / 1e6, angle });
        }
        sites_by_node.insert(node.id.as_str(), sites);
    }
    let mut children = if spec.show_title { vec![text(format!("{prefix}-title"), [16.0, 0.0, 1120.0, 40.0], &spec.title, 28.0, "@dk1", TextAlign::Left, true), text(format!("{prefix}-subtitle"), [16.0, 44.0, 1120.0, 26.0], &spec.subtitle, 16.0, "@dk2", TextAlign::Left, false)] } else { Vec::new() };
    for index in ordered_group_indices(spec)? {
        let region = &spec.groups[index];
        children.push(shape(format!("{prefix}-g-{}", region.id), [region.x, region.y, region.width, region.height], "rect", &region.fill, &region.stroke));
        let inset = region.padding() + 4.0;
        let offset = if let Some(icon) = &region.icon {
            let size = ((region.width - inset * 2.0) / 3.0).min(32.0).min(region.header_height() - 8.0);
            children.push(icon_picture(&format!("{prefix}-gi-{}", region.id), icon, [region.x + inset, region.y + 4.0, size, region.header_height() - 8.0])?);
            size + 8.0
        } else { 0.0 };
        children.push(text(format!("{prefix}-gt-{}", region.id), [region.x + inset + offset, region.y + 8.0, region.width - inset * 2.0 - offset, region.header_height() - 12.0], &region.label, region.header_font_size(), region.header_color.as_deref().unwrap_or("@dk1"), TextAlign::Left, true));
    }
    for edge in &spec.edges {
        let source = spec.nodes.iter().find(|node| node.id == edge.source).ok_or_else(|| Error::Invalid("unknown source node".into()))?;
        let target = spec.nodes.iter().find(|node| node.id == edge.target).ok_or_else(|| Error::Invalid("unknown target node".into()))?;
        let start = offset_endpoint(source, edge.source_port, target, edge.source_offset);
        let end = offset_endpoint(target, edge.target_port, source, edge.target_offset);
        let points = edge_points(source, target, edge);
        let left = points.iter().map(|point| point[0]).fold(f64::INFINITY, f64::min); let top = points.iter().map(|point| point[1]).fold(f64::INFINITY, f64::min);
        let width = (points.iter().map(|point| point[0]).fold(f64::NEG_INFINITY, f64::max) - left).max(MIN_CONNECTOR_EXTENT); let height = (points.iter().map(|point| point[1]).fold(f64::NEG_INFINITY, f64::max) - top).max(MIN_CONNECTOR_EXTENT);
        let points = points.into_iter().map(|point| [((point[0] - left) / width * 1e6).round() / 1e6, ((point[1] - top) / height * 1e6).round() / 1e6]).collect();
        children.push(Element::Connector { visual: None, id: format!("{prefix}-e-{}", edge.id), x: left, y: top, width, height, color: edge.color.clone(), stroke_width: edge.stroke_width.unwrap_or(2.0), arrow: edge.arrow, flip_v: false,
            start: Some(Connection { element_id: format!("{prefix}-n-{}", source.id), site: site_indices.get(&(source.id.as_str(), edge.id.as_str())).copied().unwrap_or(start.2) }), end: Some(Connection { element_id: format!("{prefix}-n-{}", target.id), site: site_indices.get(&(target.id.as_str(), edge.id.as_str())).copied().unwrap_or(end.2) }), routing: Some(crate::model::ConnectorRouting { points, custom: edge.route == Route::Manual, start_arrow: edge.start_arrow, dashed: edge.dashed }) });
    }
    for node in &spec.nodes {
        if node.presentation == GraphPresentation::Icon {
            let mut anchor = shape(format!("{prefix}-n-{}", node.id), [node.x, node.y, node.width, node.height], node.kind.preset(), "none", "@dk1");
            if let Element::Shape { stroke_width, .. } = &mut anchor { *stroke_width = 0.0; }
            children.push(anchor);
            let height = icon_height(node, Some(theme));
            let width = (node.width - 8.0).min(96.0);
            let icon = node.icon.as_ref().ok_or_else(|| Error::Invalid("icon presentation requires an icon".into()))?;
            children.push(icon_picture(&format!("{prefix}-ni-{}", node.id), icon, [node.x + (node.width - width) / 2.0, node.y + 4.0, width, height])?);
            node_text(&mut children, &prefix, node, [node.x + 4.0, node.y + 12.0 + height, node.width - 8.0, node.height - 16.0 - height], theme)?;
            // A label without detail starts under the icon, as a heading above a detail does, instead of sitting in the middle of the room
            // that the icon leaves (issue 143): the distance from the icon to the text is then the same for both.
            if node.detail.is_none() { if let Some(Element::Text { format, .. }) = children.last_mut() { format.vertical = VerticalAlign::Top; } }
            continue;
        }
        children.push(shape(format!("{prefix}-n-{}", node.id), [node.x, node.y, node.width, node.height], node.kind.preset(), &node.fill, &node.stroke));
        let inset = node.kind.label_inset();
        let mut content = [node.x + node.width * inset, node.y + node.height * inset, node.width * (1.0 - 2.0 * inset), node.height * (1.0 - 2.0 * inset)];
        if node.kind == NodeKind::Cylinder {
            content[1] = node.y + node.height * 0.3 + 2.0;
            content[3] = node.height * 0.6 - 2.0;
        }
        if let Some(icon) = &node.icon {
            let mut picture = icon_element(&format!("{prefix}-ni-{}", node.id), icon)?;
            let size = (content[2] / 4.0).min(content[3]).min(48.0);
            if let Element::Picture { x, y, width, height, .. } = &mut picture {
                let scale = size / width.max(*height);
                *width *= scale; *height *= scale;
                *x = content[0] + (size - *width) / 2.0;
                *y = content[1] + (content[3] - *height) / 2.0;
            }
            children.push(picture);
            let offset = size + 8.0_f64.min(content[2] / 8.0);
            content[0] += offset; content[2] -= offset;
        }
        node_text(&mut children, &prefix, node, content, theme)?;
    }
    for (node_id, connection_sites) in sites_by_node {
        let node_id = format!("{prefix}-n-{node_id}");
        for child in &mut children {
            if let Element::Shape { id, visual, .. } = child {
                if id == &node_id { *visual = Some(crate::visual::VisualStyle { connection_sites: connection_sites.clone(), ..Default::default() }); }
            }
        }
    }
    for edge in &spec.edges {
        let Some(badge) = &edge.badge else { continue; };
        let source = spec.nodes.iter().find(|node| node.id == edge.source).ok_or_else(|| Error::Invalid("unknown source node".into()))?;
        let target = spec.nodes.iter().find(|node| node.id == edge.target).ok_or_else(|| Error::Invalid("unknown target node".into()))?;
        let (center, _) = route_anchor(&edge_points(source, target, edge), badge.position)?;
        let bounds = annotation_bounds(spec, center, badge.size, badge.size)?;
        let mut element = shape(format!("{prefix}-eb-{}", edge.id), bounds, "ellipse", &badge.fill, &edge.color);
        if let Element::Shape { text, font_size, color, bold, format, .. } = &mut element {
            *text = badge.number.to_string(); *font_size = badge.font_size; *color = badge.color.clone(); *bold = true;
            *format = TextFormat { alignment: TextAlign::Center, vertical: VerticalAlign::Middle, font_family: Some("@minor".into()), ..Default::default() };
        }
        children.push(element);
    }
    for edge in &spec.edges {
        if edge.label.is_empty() { continue; }
        let source = spec.nodes.iter().find(|node| node.id == edge.source).ok_or_else(|| Error::Invalid("unknown source node".into()))?;
        let target = spec.nodes.iter().find(|node| node.id == edge.target).ok_or_else(|| Error::Invalid("unknown target node".into()))?;
        let size = edge.label_font_size.unwrap_or(16.0);
        let width = (edge.label.chars().map(|character| if character.is_ascii() { 9.0 } else { 16.0 }).sum::<f64>() * size / 16.0 + 8.0).clamp(48.0, 280.0);
        let points = edge_points(source, target, edge);
        let obstacles = label_obstacles(&prefix, spec, &children);
        let (bounds, size) = if let Some(placement) = &edge.label_placement {
            let (center, normal) = route_anchor(&points, placement.position)?;
            let direction = match placement.side { GraphLabelSide::Above => 1.0, GraphLabelSide::Below => -1.0 };
            let distance = (normal[0].abs() * width + normal[1].abs() * size * 1.75) / 2.0 + placement.offset;
            (annotation_bounds(spec, [center[0] + normal[0] * distance * direction, center[1] + normal[1] * distance * direction], width, size * 1.75)?, size)
        } else { relationship_label_bounds(spec, edge, &points, width, size, &obstacles, theme)? };
        children.push(text(format!("{prefix}-et-{}", edge.id), bounds, &edge.label, size, edge.label_color.as_deref().unwrap_or("@dk1"), TextAlign::Center, false));
    }
    let result = Element::Group { visual: None, id: id.into(), x: 64.0, y: 144.0, width: WIDTH, height: HEIGHT, view_width: WIDTH, view_height: HEIGHT, children };
    validate_elements(std::slice::from_ref(&result), (1280.0, 720.0), 0, &mut BTreeSet::new(), &mut 0, &mut 0)?;
    Ok(result)
}

/// The editable example graphs of `graph_catalog`; `part_catalog` offers the first as the example of `diagram/custom`.
pub(crate) fn catalog_examples() -> [Value; 3] {
    [
        json!({"id":"service","name":"Service architecture","spec":{"version":1,"title":"Service architecture","subtitle":"Editable example","nodes":[{"id":"user","label":"Client","kind":"rounded_rectangle","x":40,"y":220},{"id":"api","label":"API service","kind":"rectangle","x":390,"y":220},{"id":"data","label":"Database","kind":"cylinder","x":780,"y":220}],"edges":[{"id":"request","source":"user","target":"api","label":"HTTPS"},{"id":"query","source":"api","target":"data","label":"Query"}],"groups":[]}}),
        json!({"id":"approval","name":"Approval flow","spec":{"version":1,"title":"Approval flow","subtitle":"Editable example","nodes":[{"id":"input","label":"Request","x":40,"y":220},{"id":"review","label":"Review","kind":"diamond","x":390,"y":190,"width":200,"height":140},{"id":"approve","label":"Approved","kind":"rounded_rectangle","x":830,"y":120},{"id":"revise","label":"Revise","x":830,"y":340}],"edges":[{"id":"submit","source":"input","target":"review"},{"id":"yes","source":"review","target":"approve","label":"Yes"},{"id":"no","source":"review","target":"revise","label":"No"}],"groups":[]}}),
        json!({"id":"boundary","name":"Network boundary","spec":{"version":1,"title":"Network boundary","subtitle":"Editable example","nodes":[{"id":"client","label":"Client","x":40,"y":210},{"id":"app","label":"Application","x":430,"y":210,"group":"private"},{"id":"store","label":"Storage","kind":"cylinder","x":800,"y":210,"group":"private"}],"edges":[{"id":"access","source":"client","target":"app","label":"Authorized"},{"id":"data","source":"app","target":"store"}],"groups":[{"id":"private","label":"Private network","x":370,"y":120,"width":680,"height":300}]}}),
    ]
}

pub fn catalog() -> Value {
    let examples = catalog_examples();
    json!({"version":1,"shapes":["rectangle","rounded_rectangle","ellipse","diamond","cylinder","cloud"],"ports":["auto","top","left","bottom","right"],"routes":["straight","elbow","manual"],"limits":{"nodes":MAX_NODES,"edges":MAX_EDGES,"groups":MAX_GROUPS,"group_depth":MAX_GROUP_DEPTH,"rendered_elements":256,"waypoints_per_edge":MAX_WAYPOINTS},"canvas":{"width":WIDTH,"height":HEIGHT,"content_top":CONTENT_TOP,"content_top_without_title":0.0},"node_text":{"detail_max_length":DETAIL_MAX,"detail_font_size_min":12,"detail_font_size_max":40,"detail_font_size_default":"max(12, font_size * 0.8)","detail_font_size_ceiling":"font_size","detail_fit":{"values":["wrap","shrink"],"default":"wrap","wrap":"keeps the detail size and accepts a short last line","shrink":"reduces the detail by 0.5px steps, down to 12px, to avoid a short last line, and reports GRAPH_NODE_DETAIL_SHRUNK"},"text_align":["left","center","right"],"default_alignment":"left with detail, center without detail","heading_bold_default":true},"edge_layout":{"position":"fraction of path length from semantic source to target","label_side":"above/below the segment; right/left for vertical segments","offset":"source_offset/target_offset are -0.5..0.5 of side length from center, increasing right/down","offset_shapes":["rectangle","rounded_rectangle","ellipse","diamond"],"manual":"1-16 graph-coordinate waypoints, including diagonal segments; nodes are not moved","move":"waypoints move with both endpoints, or when the edge itself is selected; otherwise intermediate points stay fixed"},"schema":schemars::schema_for!(GraphSpec),"operation_schema":schemars::schema_for!(GraphOperation),"examples":examples})
}

/// The part that a graph is managed as. An update keeps the layout of the part it replaces.
fn graph_part(document: &crate::document::Document, slide_id: &str, id: &str, spec: &GraphSpec, update: bool) -> Result<crate::parts::PartSpec> {
    let layout = if update {
        document.parts.iter().find(|part| part.slide_id == slide_id && part.element_id == id && part.spec.preset == "diagram/custom")
            .ok_or_else(|| Error::Invalid("managed graph metadata not found".into()))?.spec.layout.clone()
    } else { None };
    Ok(crate::parts::PartSpec { version: 1, preset: "diagram/custom".into(), title: spec.title.clone(), subtitle: spec.subtitle.clone(), data: crate::parts::PartData::Diagram { graph: spec.clone() }, layout })
}

pub fn change(document: &crate::document::Document, expected_revision: u64, slide_id: &str, id: &str, spec: &GraphSpec, update: bool) -> Result<crate::document::TransactionResult> {
    let part = graph_part(document, slide_id, id, spec, update)?;
    crate::parts::state::change(document, expected_revision, slide_id, id, &part, update)
}

fn selected<'a>(spec: &GraphSpec, ids: &'a [String]) -> Result<BTreeSet<&'a str>> {
    if ids.is_empty() || ids.len() > 120 { return Err(Error::Limit("select 1-120 graph entities".into())); }
    let selection: BTreeSet<_> = ids.iter().map(String::as_str).collect();
    if selection.len() != ids.len() || selection.iter().any(|id| !spec.nodes.iter().any(|node| node.id == *id) && !spec.groups.iter().any(|group| group.id == *id) && !spec.edges.iter().any(|edge| edge.id == *id)) { return Err(Error::Invalid("selection contains duplicate or unknown graph IDs".into())); }
    Ok(selection)
}

fn move_entities(spec: &mut GraphSpec, selection: &BTreeSet<&str>, dx: f64, dy: f64) -> Result<()> {
    let mut moved_groups = BTreeSet::new();
    for group in &spec.groups {
        if group_ancestors(spec, Some(&group.id))?.iter().any(|index| selection.contains(spec.groups[*index].id.as_str())) { moved_groups.insert(group.id.clone()); }
    }
    let mut moved_nodes = BTreeSet::new();
    for node in &mut spec.nodes {
        if selection.contains(node.id.as_str()) || node.group.as_ref().is_some_and(|id| moved_groups.contains(id)) { node.x += dx; node.y += dy; moved_nodes.insert(node.id.clone()); }
    }
    for group in &mut spec.groups { if moved_groups.contains(&group.id) { group.x += dx; group.y += dy; } }
    for edge in &mut spec.edges {
        if selection.contains(edge.id.as_str()) || moved_nodes.contains(&edge.source) && moved_nodes.contains(&edge.target) {
            for point in &mut edge.waypoints { point[0] += dx; point[1] += dy; }
        }
    }
    Ok(())
}

pub fn transform(spec: &GraphSpec, operations: &[GraphOperation]) -> Result<GraphSpec> {
    validate(spec)?;
    if operations.is_empty() || operations.len() > 128 { return Err(Error::Limit("graph edit requires 1-128 operations".into())); }
    let mut next = spec.clone();
    for operation in operations {
        match operation {
            GraphOperation::PutNode { node } => {
                if let Some(index) = next.nodes.iter().position(|entry| entry.id == node.id) { next.nodes[index] = node.clone(); }
                else { next.nodes.push(node.clone()); }
            }
            GraphOperation::PutEdge { edge } => {
                if let Some(index) = next.edges.iter().position(|entry| entry.id == edge.id) { next.edges[index] = edge.clone(); }
                else { next.edges.push(edge.clone()); }
            }
            GraphOperation::PutGroup { group } => {
                if let Some(index) = next.groups.iter().position(|entry| entry.id == group.id) {
                    let old = &next.groups[index]; let dx = group.x - old.x; let dy = group.y - old.y;
                    move_entities(&mut next, &BTreeSet::from([group.id.as_str()]), dx, dy)?;
                    next.groups[index] = group.clone();
                } else { next.groups.push(group.clone()); }
            }
            GraphOperation::Move { ids, dx, dy } => {
                if !dx.is_finite() || !dy.is_finite() { return Err(Error::Invalid("graph movement must be finite".into())); }
                let selection = selected(&next, ids)?;
                move_entities(&mut next, &selection, *dx, *dy)?;
            }
            GraphOperation::Remove { ids } => {
                let selection = selected(&next, ids)?;
                let parents = next.groups.iter().map(|group| {
                    let parent = group_ancestors(&next, Some(&group.id))?.into_iter().find(|index| !selection.contains(next.groups[*index].id.as_str())).map(|index| next.groups[index].id.clone());
                    Ok((group.id.clone(), parent))
                }).collect::<Result<std::collections::BTreeMap<_, _>>>()?;
                for node in &mut next.nodes { if let Some(parent) = &node.group { node.group = parents.get(parent).cloned().flatten(); } }
                for group in &mut next.groups { if let Some(parent) = &group.parent { group.parent = parents.get(parent).cloned().flatten(); } }
                next.nodes.retain(|node| !selection.contains(node.id.as_str()));
                next.groups.retain(|group| !selection.contains(group.id.as_str()));
                next.edges.retain(|edge| !selection.contains(edge.id.as_str()) && next.nodes.iter().any(|node| node.id == edge.source) && next.nodes.iter().any(|node| node.id == edge.target));
            }
            GraphOperation::Align { ids, alignment } => {
                let selection = selected(&next, ids)?;
                let nodes: Vec<_> = next.nodes.iter().filter(|node| selection.contains(node.id.as_str())).collect();
                if nodes.len() < 2 || nodes.len() != ids.len() { return Err(Error::Invalid("alignment requires at least two nodes".into())); }
                let left = nodes.iter().map(|node| node.x).fold(f64::INFINITY, f64::min); let right = nodes.iter().map(|node| node.x + node.width).fold(f64::NEG_INFINITY, f64::max);
                let top = nodes.iter().map(|node| node.y).fold(f64::INFINITY, f64::min); let bottom = nodes.iter().map(|node| node.y + node.height).fold(f64::NEG_INFINITY, f64::max);
                for node in next.nodes.iter_mut().filter(|node| selection.contains(node.id.as_str())) {
                    match alignment { Alignment::Left => node.x = left, Alignment::Center => node.x = (left + right - node.width) / 2.0, Alignment::Right => node.x = right - node.width, Alignment::Top => node.y = top, Alignment::Middle => node.y = (top + bottom - node.height) / 2.0, Alignment::Bottom => node.y = bottom - node.height }
                }
            }
            GraphOperation::Layout { columns } => {
                if next.groups.iter().any(|group| group.parent.is_some()) { return Err(Error::Unsupported("automatic grid layout for nested graph groups; use explicit coordinates or move operations".into())); }
                if !(1..=8).contains(columns) { return Err(Error::Invalid("grid layout requires 1-8 columns".into())); }
                let place = |nodes: &mut Vec<&mut GraphNode>, area: [f64; 4]| -> Result<()> {
                    if nodes.is_empty() { return Ok(()); }
                    let columns = (*columns).min(nodes.len()); let rows = nodes.len().div_ceil(columns);
                    let cell_width = area[2] / columns as f64; let cell_height = area[3] / rows as f64;
                    for (index, node) in nodes.iter_mut().enumerate() {
                        if node.width + 16.0 > cell_width || node.height + 16.0 > cell_height { return Err(Error::Invalid("grid does not fit existing node sizes; use fewer nodes, more space or smaller nodes".into())); }
                        node.x = area[0] + (index % columns) as f64 * cell_width + (cell_width - node.width) / 2.0;
                        node.y = area[1] + (index / columns) as f64 * cell_height + (cell_height - node.height) / 2.0;
                    }
                    Ok(())
                };
                if next.groups.is_empty() {
                    let top = next.content_top();
                    place(&mut next.nodes.iter_mut().collect(), [0.0, top, WIDTH, HEIGHT - top])?;
                }
                else {
                    if next.nodes.iter().any(|node| node.group.is_none()) { return Err(Error::Invalid("grid with groups requires all nodes to belong to a group".into())); }
                    for group in &next.groups { place(&mut next.nodes.iter_mut().filter(|node| node.group.as_deref() == Some(&group.id)).collect(), [group.x + group.padding(), group.y + group.header_height(), group.width - group.padding() * 2.0, group.height - group.header_height() - group.padding()])?; }
                }
            }
        }
        if next.nodes.len() > MAX_NODES || next.edges.len() > MAX_EDGES || next.groups.len() > MAX_GROUPS { return Err(Error::Limit("graph entity count exceeded".into())); }
    }
    validate(&next)?;
    Ok(next)
}

pub fn apply(document: &crate::document::Document, expected_revision: u64, slide_id: &str, id: &str, operations: &[GraphOperation]) -> Result<crate::document::TransactionResult> {
    let verified = crate::document::verify(document)?;
    let part = document.parts.iter().find(|part| part.slide_id == slide_id && part.element_id == id && part.spec.preset == "diagram/custom").ok_or_else(|| Error::Invalid("managed graph metadata not found".into()))?;
    let crate::parts::PartData::Diagram { graph } = &part.spec.data else { return Err(Error::Invalid("graph data missing".into())); };
    let next = transform(graph, operations)?;
    if crate::canonical::bytes(graph)? == crate::canonical::bytes(&next)? {
        if part.stale { return Err(Error::Conflict("part metadata is stale; retain manual edits or insert a new part".into())); }
        let current = document.deck.slides.iter().find(|slide| slide.id == slide_id).and_then(|slide| slide.elements.iter().find(|element| element.bounds().0 == id)).ok_or_else(|| Error::Conflict("part element missing".into()))?;
        if crate::model::element_list(std::slice::from_ref(current)).iter().any(|element| element.visual().is_some_and(|visual| visual.locked || visual.hidden)) {
            return Err(Error::Unsupported("unlock and show the managed part before updating".into()));
        }
        let result = crate::document::transact_verified(verified, crate::document::Transaction { expected_revision, expected_hash: document.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":document.deck}]))? })?;
        return Ok(annotate_transaction(result, &BTreeSet::from([(slide_id.into(), id.into())])));
    }
    let part = graph_part(document, slide_id, id, &next, true)?;
    crate::parts::state::change_verified(verified, expected_revision, slide_id, id, &part, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn annotation(kind: AnnotationKind, requested: f64, extent: f64, digits: usize) -> ManagedAnnotation {
        ManagedAnnotation { element_id: "x".into(), kind, owner_id: "owner".into(), requested, explicit: true, pointer: "/p".into(), extent, digits }
    }

    /// The first suggestion for `annotation` drawn at `scale` of its size and below `floor`: the size to ask for and the frame it needs.
    fn advice(annotation: &ManagedAnnotation, scale: f64, floor: f64) -> String {
        annotation.small_text("part", annotation.requested * scale, floor).expect("the text is below the floor").1.remove(0)
    }

    #[test]
    fn a_group_heading_is_advised_the_band_that_validate_requires_for_the_size() {
        let heading = |band: f64| annotation(AnnotationKind::GroupHeader, 14.0, band, 0);
        assert!(advice(&heading(30.0), 1.0, 16.0).contains("to about 16: 16px divided by the scale 1.00. That size needs header_height of at least 32 (it is 30)."), "16px needs 16 * 1.25 + 12");
        assert!(!advice(&heading(40.0), 1.0, 16.0).contains("That size needs"), "a band that holds the size is not mentioned");
        assert!(advice(&heading(40.0), 0.25, 16.0).contains("allows at most 32"), "a size beyond the largest font has no frame to name");
    }

    #[test]
    fn a_badge_is_advised_the_size_that_the_finished_slide_needs_for_the_number() {
        // At the scale 0.924 the 8px and 12px text insets of the shape are 8.66 and 12.99 in the diagram's own units, and they come on top of the text.
        let badge = |extent: f64, digits: usize| annotation(AnnotationKind::EdgeBadge, 12.0, extent, digits);
        let one = advice(&badge(24.0, 1), 0.924, 16.0);
        assert!(one.contains("to about 18") && one.contains("That size needs badge.size of at least 32 (it is 24)."), "18 * 1.25 + 8 / 0.924 = 31.2 where validate asks 26.5: {one}");
        let two = advice(&badge(30.0, 2), 0.924, 16.0);
        assert!(two.contains("That size needs badge.size of at least 37 (it is 30)."), "two digits add 2 * 18 * 0.65 + 12 / 0.924 = 36.4: {two}");
        assert!(!advice(&badge(40.0, 2), 0.924, 16.0).contains("That size needs"), "a badge that holds the number is not mentioned");
        let unreachable = advice(&badge(30.0, 2), 0.5, 16.0);
        assert!(unreachable.contains("to reach 16px") && unreachable.contains("badge.size of at least 66, and badge.size allows at most 64"), "{unreachable}");
        assert!(advice(&badge(24.0, 1), 0.25, 16.0).contains("badge.font_size on edge 'owner' allows at most 32"));
    }

    #[test]
    fn a_label_has_no_frame_to_name_and_text_at_the_floor_has_no_advice() {
        let label = annotation(AnnotationKind::EdgeLabel, 16.0, 0.0, 0);
        assert!(advice(&label, 0.924, 16.0).contains("to about 18") && !advice(&label, 0.924, 16.0).contains("That size needs"));
        assert!(label.small_text("part", 16.0, 16.0).is_none() && label.small_text("part", 15.995, 16.0).is_none());
    }
}