use crate::{document::Document, model::{Deck, Element, PlaceholderKind, Slide, TextAlign, TextFormat, VerticalAlign}, Error, Result};
use kurbo::{Affine, ParamCurveNearest, Point, Rect, RoundedRect, Shape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod advice;
pub use advice::Advice;

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PreflightOptions {
	pub page_indices: Option<Vec<usize>>,
	pub min_font_size: f64,
	pub include_inherited: bool,
	/// false omits the page-level info notice that the preview only comes near a chart (CHART_PREVIEW); specific chart limits and every
	/// other finding are unaffected.
	pub include_preview_notices: bool,
}

impl Default for PreflightOptions {
	fn default() -> Self { Self { page_indices: None, min_font_size: 16.0, include_inherited: true, include_preview_notices: true } }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Bounds { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }

impl From<Rect> for Bounds {
	fn from(rect: Rect) -> Self { Self { x: rect.x0, y: rect.y0, width: rect.width(), height: rect.height() } }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
	pub code: String,
	pub severity: String,
	pub evidence: String,
	pub page_index: usize,
	pub slide_id: String,
	pub affected_page_indices: Vec<usize>,
	pub affected_slide_ids: Vec<String>,
	pub element_ids: Vec<String>,
	/// IDs of the managed parts (a diagram or a briefing part) that hold the slide-owned objects of this finding. Edit them through the part
	/// (`update_part`, `update_graph`), not through their child elements. Empty for findings about other objects.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub part_ids: Vec<String>,
	pub scopes: Vec<String>,
	pub bounds: Bounds,
	pub message: String,
	pub suggestions: Vec<String>,
}

/// As many findings as one report lists. Beyond them the least severe give way, and the report says how many there are.
const FINDINGS: usize = 256;

fn none(count: &usize) -> bool { *count == 0 }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreflightReport {
	pub revision: u64,
	pub hash: String,
	pub page_indices: Vec<usize>,
	pub findings: Vec<Finding>,
	/// Findings that the full list has no room for, the least severe ones.
	#[serde(default, skip_serializing_if = "none")]
	pub findings_left_out: usize,
	pub checks: Vec<String>,
	pub limitations: Vec<String>,
	pub office_visual_parity: bool,
	pub semantic_truth_verified: bool,
	/// The whole deck's mix of managed part presets: slides and instances per preset, the longest runs of one preset, slides with a relationship
	/// diagram and slides without a part. Information for review, never a target; independent of the selected pages.
	#[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
	pub deck_composition: serde_json::Value,
	/// What would make the deck better to look at and to follow, as advice: neither an error nor a warning. First what is about the deck as a
	/// whole, whichever pages were checked, then what is about each checked page; at most 24 pieces.
	#[serde(default)]
	pub design_advice: Vec<Advice>,
	#[serde(skip)] include_inherited: bool,
	// Element IDs of the managed parts on the page being checked.
	#[serde(skip)] page_parts: BTreeSet<String>,
}

struct Object<'a> {
	id: &'a str,
	scope: String,
	// The top-level group this object sits in, so a part's own text can be told from loose text.
	owner: Option<&'a str>,
	bounds: Rect,
	frame: Rect,
	// What a line has to stay out of: the area of the text, which the padding of a shape or else its form confines, or a whole badge.
	line_frame: Rect,
	text_bounds: Rect,
	transform: Affine,
	text: bool,
	font_size: Option<f64>,
	characters: usize,
	chart: bool,
	route: Vec<Point>,
	connections: Vec<&'a str>,
	container: Option<RoundedRect>,
	container_item: bool,
	numbered_badge: bool,
	picture: bool,
	// A surface that hides what lies below it, and whether it is round.
	cover: Option<bool>,
	// A card that carries its words itself, and how large it is shown.
	card: Option<(&'a Element, f64)>,
	// A text box: it has no surface, so the page is free beside its text.
	text_box: Option<&'a Element>,
}

/// An area of the text of an element in the element's own coordinates. An element that is mirrored an odd number of times has its text
/// mirrored back about the middle of its frame.
fn text_area(area: Rect, frame: Rect, transform: Affine) -> Rect {
	if transform.determinant() < 0.0 { Rect::new(frame.x1 - area.x1, area.y0, frame.x1 - area.x0, area.y1) } else { area }
}

impl Object<'_> {
	/// An area of the text on the page.
	fn on_page(&self, area: Rect) -> Rect { self.transform.transform_rect_bbox(text_area(area, self.frame, self.transform)) }

	/// Whether the surface of the object covers a line between two points on the page.
	fn hides(&self, ends: [Point; 2]) -> bool {
		let Some(round) = self.cover else { return false; };
		let (inverse, center) = (self.transform.inverse(), self.frame.center());
		ends.iter().all(|end| {
			let away = inverse * *end - center;
			let (across, down) = (away.x.abs() / (self.frame.width() / 2.0 + 1.0), away.y.abs() / (self.frame.height() / 2.0 + 1.0));
			if round { across.hypot(down) <= 1.0 } else { across.max(down) <= 1.0 }
		})
	}
}

fn minimum_font(format: &TextFormat, base: f64) -> f64 {
	format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs)
		.filter(|run| !run.text.trim().is_empty()).map(|run| run.style.font_size.unwrap_or(base))
		.reduce(f64::min).unwrap_or(base) * format.font_scale()
}

fn collect<'a>(elements: &'a [Element], parent: Affine, scope: &str, owner: Option<&'a str>, ancestor_soft_edge: bool, objects: &mut Vec<Object<'a>>) -> Result<()> {
	for element in elements {
		if element.visual().is_some_and(|style| style.hidden) { continue; }
		if objects.len() >= 1024 { return Err(Error::Limit("visual preflight supports at most 1024 visible objects per page".into())); }
		let (id, x, y, width, height) = element.bounds();
		let visual = element.visual().cloned().unwrap_or_default();
		let soft_edge = ancestor_soft_edge || visual.soft_edge.is_some_and(|radius| radius > 0.0);
		let rotation = match element { Element::Shape { rotation, .. } => *rotation, _ => visual.rotation.unwrap_or(0.0) };
		let transform = parent * Affine::translate((x, y)) * Affine::translate((width / 2.0, height / 2.0))
			* Affine::rotate(rotation.to_radians())
			* Affine::scale_non_uniform(if visual.flip_h { -1.0 } else { 1.0 }, if visual.flip_v { -1.0 } else { 1.0 })
			* Affine::translate((-width / 2.0, -height / 2.0));
		let frame = Rect::new(0.0, 0.0, width, height);
		let bounds = transform.transform_rect_bbox(frame);
		let text_frame = match element {
			Element::Shape { .. } => {
				let [left, top, frame_width, frame_height] = element.content_frame_in(parent.determinant() < 0.0);
				text_area(Rect::new(left, top, left + frame_width, top + frame_height), frame, transform)
			}
			_ => frame,
		};
		let text_bounds = transform.transform_rect_bbox(text_frame);
		let painted_fill = visual.opacity.unwrap_or(1.0) > 0.0
			&& visual.gradient.as_ref().is_none_or(|gradient| gradient.stops().iter().any(|stop| stop.opacity > 0.0));
		let container = match element {
			Element::Shape { preset, text, fill, stroke_width, .. } if preset == "roundRect" && text.trim().is_empty() && visual.path.is_none()
				&& (fill != "none" && painted_fill || *stroke_width > 0.0) => {
				let adjustment = visual.adjustments.iter().find(|adjustment| adjustment.name == "adj").map_or(16667, |adjustment| adjustment.value);
				Some(RoundedRect::from_rect(frame, width.min(height) * f64::from(adjustment) / 100000.0))
			}
			_ => None,
		};
		let coefficients = transform.as_coeffs();
		let scale = coefficients[0].hypot(coefficients[1]).min(coefficients[2].hypot(coefficients[3]));
		let (text, font_size, characters) = match element {
			Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. } =>
				(!text.trim().is_empty(), Some(minimum_font(format, *font_size) * scale), text.chars().count()),
			Element::Table { rows, font_size, format, .. } => {
				let minimum = rows.iter().enumerate().flat_map(|(row, cells)| cells.iter().enumerate().filter_map(move |(column, text)| {
					if text.trim().is_empty() { return None; }
					Some(minimum_font(&format.cell_style(row, column).text(text), *font_size) * scale)
				})).reduce(f64::min);
				(false, minimum, rows.iter().flatten().map(|text| text.chars().count()).sum())
			}
			// The size of the labels of a chart is known when the chart has a designed look.
			Element::Chart { options, .. } => (false, options.style.as_ref().map(|style| style.text_size * scale), 0),
			_ => (false, None, 0),
		};
		let container_item = text || match element {
			Element::Rect { fill, .. } => fill != "none" && painted_fill,
			Element::Shape { fill, stroke_width, .. } | Element::Polygon { fill, stroke_width, .. } => fill != "none" && painted_fill || *stroke_width > 0.0,
			Element::Picture { .. } => painted_fill,
			Element::Table { .. } => true,
			_ => false,
		};
		let card = matches!(element, Element::Shape { preset, text, fill, stroke_width, .. } if matches!(preset.as_str(), "rect" | "roundRect") && !text.trim().is_empty()
			&& width >= 100.0 && height >= 60.0 && visual.path.is_none() && (fill != "none" && painted_fill || *stroke_width > 0.0)).then_some((element, scale));
		let opaque = visual.path.is_none() && !soft_edge && visual.opacity.unwrap_or(1.0) == 1.0
			&& visual.gradient.as_ref().is_none_or(|gradient| gradient.stops().iter().all(|stop| stop.opacity == 1.0));
		let cover = match element {
			Element::Rect { fill, .. } if opaque && fill != "none" => Some(false),
			Element::Shape { preset, fill, .. } if opaque && fill != "none" && matches!(preset.as_str(), "rect" | "roundRect" | "ellipse") => Some(preset == "ellipse"),
			_ => None,
		};
		let numbered_badge = matches!(element, Element::Shape { preset, text, fill, .. }
			if preset == "ellipse" && fill != "none" && !text.trim().is_empty() && text.trim().len() <= 3 && text.trim().bytes().all(|byte| byte.is_ascii_digit()))
			&& opaque
			&& (16.0..=64.0).contains(&bounds.width()) && (16.0..=64.0).contains(&bounds.height())
			&& (0.75..=1.34).contains(&(bounds.width() / bounds.height()));
		let line_frame = if numbered_badge && matches!(element, Element::Shape { format, .. } if format.padding.is_none()) { frame } else { text_frame };
		let (route, connections) = if let Element::Connector { routing, flip_v, start, end, .. } = element {
			let points = routing.as_ref().map(|route| route.points.clone()).unwrap_or_else(|| vec![[0.0, if *flip_v { 1.0 } else { 0.0 }], [1.0, if *flip_v { 0.0 } else { 1.0 }]]);
			(points.into_iter().map(|point| transform * Point::new(point[0] * width, point[1] * height)).collect(),
				start.iter().chain(end.iter()).map(|connection| connection.element_id.as_str()).collect())
		} else { (Vec::new(), Vec::new()) };
		objects.push(Object { id, scope: scope.into(), owner, bounds, frame, line_frame, text_bounds, transform, text, font_size, characters, chart: matches!(element, Element::Chart { .. }), route, connections, container, container_item, numbered_badge, picture: matches!(element, Element::Picture { .. }), cover, card, text_box: Some(element).filter(|element| matches!(element, Element::Text { .. })) });
		if let Element::Group { view_width, view_height, children, .. } = element {
			collect(children, transform * Affine::scale_non_uniform(width / view_width, height / view_height), scope, owner.or(Some(id)), soft_edge, objects)?;
		}
	}
	Ok(())
}

fn page_objects(deck: &Deck, page: usize) -> Result<Vec<Object<'_>>> {
	let slide = &deck.slides[page];
	let mut objects = Vec::new();
	if let Some(design) = &deck.design {
		let layout = slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id)).or_else(|| design.layouts.first());
		if let Some(layout) = layout.filter(|_| !slide.hide_master_graphics) {
			if !layout.hides_master() {
				if let Some(master) = design.masters.iter().find(|master| master.id == layout.master_id) {
					for element in &master.elements {
						if matches!(element, Element::Text { format, .. } if format.placeholder.is_some()) { continue; }
						collect(std::slice::from_ref(element), Affine::IDENTITY, &format!("master:{}", master.id), None, false, &mut objects)?;
					}
				}
			}
			for element in &layout.elements {
				if matches!(element, Element::Text { format, .. } if format.placeholder.is_some()) { continue; }
				collect(std::slice::from_ref(element), Affine::IDENTITY, &format!("layout:{}", layout.id), None, false, &mut objects)?;
			}
		}
	}
	collect(&slide.elements, Affine::IDENTITY, "slide", None, false, &mut objects)?;
	Ok(objects)
}

pub(crate) fn visible_bounds(deck: &Deck, page: usize) -> Result<Vec<Rect>> {
	Ok(page_objects(deck, page)?.into_iter().filter(|object| object.text || object.characters > 0 || object.bounds.width() < f64::from(deck.width) || object.bounds.height() < f64::from(deck.height)).map(|object| object.bounds).collect())
}

pub(crate) fn reference_obstacles(deck: &Deck, page: usize) -> Result<Vec<(String, Rect)>> {
	Ok(page_objects(deck, page)?.into_iter().filter(|object| object.text || object.characters > 0 || object.bounds.width() < f64::from(deck.width) || object.bounds.height() < f64::from(deck.height))
		.map(|object| (format!("{}:{}", object.scope, object.id), object.bounds)).collect())
}

/// A text box in the lowest tenth of a page is a source line, a footer or a page number. It is often as wide as the page while its text is
/// short, and a reference marker may stand beside the text (issue 161). The date and the footer of a title slide stand a little higher, each
/// in a box that has room for one line and nothing else.
fn foot_line<'a>(deck: &Deck, object: &Object<'a>) -> Option<&'a Element> {
	let [foot, quarter] = [0.9, 0.75].map(|part| f64::from(deck.height) * part);
	object.text_box.filter(|element| object.bounds.y0 >= foot || object.bounds.y0 >= quarter && matches!(element, Element::Text { font_size, .. } if object.bounds.height() < font_size * 2.0))
}

/// Like `reference_obstacles`, but the lines at the foot of the page take only the place of their text. With `lines`, so do those in the lowest
/// quarter.
pub(crate) fn foot_obstacles(deck: &Deck, page: usize, lines: bool) -> Result<Vec<Rect>> {
	let slide = &deck.slides[page];
	Ok(page_objects(deck, page)?.into_iter().filter(|object| object.text || object.characters > 0 || object.bounds.width() < f64::from(deck.width) || object.bounds.height() < f64::from(deck.height)).map(|object| {
		let text = foot_line(deck, &object).filter(|_| lines || object.bounds.y0 >= f64::from(deck.height) * 0.9).and_then(|element| {
			let Element::Text { format, .. } = element else { return None; };
			let [x, y, width, height] = format.padded(object.frame.width(), object.frame.height());
			let (measured_width, measured_height) = crate::layout::text_extents(deck, slide, &[element]).pop()??;
			crate::contrast::laid_out_text(element, Rect::new(x, y, x + width, y + height), measured_width, measured_height)
		});
		text.map_or(object.bounds, |text| object.on_page(text))
	}).collect())
}

pub(crate) fn visible_reference_ids(deck: &Deck, page: usize) -> Result<BTreeSet<String>> {
	Ok(page_objects(deck, page)?.into_iter().filter(|object| object.scope == "slide" && (object.text || object.characters > 0)
		&& object.bounds.x0 >= 0.0 && object.bounds.y0 >= 0.0 && object.bounds.x1 <= f64::from(deck.width) && object.bounds.y1 <= f64::from(deck.height))
		.map(|object| object.id.to_owned()).collect())
}

// The message and repair advice for text below the floor in a node of a verified managed diagram, from the sizes the diagram drew.
// `effective` is the smallest size on the page, which fixes the scale between the diagram's own coordinates and the page.
fn node_small_text(node: &crate::graphs::ManagedNodeText, effective: f64, floor: f64) -> Option<(String, Vec<String>)> {
	let scale = effective / [node.heading, node.detail].into_iter().flatten().reduce(f64::min)?;
	let (heading, detail) = (node.heading.map(|size| size * scale), node.detail.map(|size| size * scale));
	let below = |size: Option<f64>| size.is_some_and(|size| size + 0.01 < floor);
	let (detail_below, heading_below) = (below(detail), below(heading));
	if !detail_below && !heading_below { return None; }
	let mut drawn = Vec::new();
	if detail_below { drawn.push(format!("its detail is drawn at {:.1}px", detail.unwrap_or_default())); }
	if heading_below { drawn.push(format!("its heading is drawn at {:.1}px", heading.unwrap_or_default())); }
	let requested = match node.detail_requested.map(|size| size * scale) {
		Some(size) if detail_below && detail.is_some_and(|drawn| drawn + 0.01 < size) => format!(" (the node asks for {size:.1}px {}; its detail_fit is {})",
			if node.detail_explicit { "through detail_font_size" } else { "by default" }, if node.detail_fit == crate::graphs::GraphDetailFit::Shrink { "shrink" } else { "wrap" }),
		_ => String::new(),
	};
	// A heading that asks for enough is small because it does not fit its node: a larger font_size would change nothing (issue 159).
	let heading_asks = node.heading_requested * scale;
	let asks_enough = heading_asks + 0.01 >= floor;
	let requested = if heading_below && asks_enough {
		format!("{requested} (the node asks for {heading_asks:.1}px through font_size; its label_fit is {})", if node.heading_fit == crate::graphs::GraphLabelFit::Shrink { "shrink" } else { "wrap" })
	} else { requested };
	let message = format!("Node '{}' of diagram '{}': {}, below the requested {floor}px floor{requested}", node.node_id, node.part_id, drawn.join(" and "));
	let mut suggestions = Vec::new();
	if detail_below {
		suggestions.push(format!("Widen node '{}' or shorten its detail so that the text wraps without a short last line", node.node_id));
		if node.detail_fit == crate::graphs::GraphDetailFit::Shrink { suggestions.push(format!("Set detail_fit to 'wrap' on node '{}' so that its detail keeps the size it asks for", node.node_id)); }
		if node.detail_requested.is_some_and(|size| size * scale + 0.01 < floor) { suggestions.push(format!("Raise detail_font_size on node '{}' to at least {floor}; it cannot exceed the heading font_size", node.node_id)); }
	}
	if heading_below && asks_enough { suggestions.push(format!("Make node '{}' wider or taller, or shorten its label, so that it fits at the size it asks for", node.node_id)); }
	else if heading_below { suggestions.push(format!("Raise font_size on node '{}' to at least {floor} or widen the node; label_fit 'shrink' lowers the heading down to 12px", node.node_id)); }
	suggestions.push(format!("Change it through update_part or update_graph on '{}', not by editing the node's text elements", node.part_id));
	Some((message, suggestions))
}

/// The part of a line that runs through a frame, as shares of its length.
fn crossing(start: Point, end: Point, rect: Rect) -> Option<[f64; 2]> {
	let mut low = 0.0_f64;
	let mut high = 1.0_f64;
	for (position, delta, minimum, maximum) in [(start.x, end.x - start.x, rect.x0, rect.x1), (start.y, end.y - start.y, rect.y0, rect.y1)] {
		if delta.abs() < 1e-9 {
			if position <= minimum || position >= maximum { return None; }
		} else {
			let first = (minimum - position) / delta;
			let last = (maximum - position) / delta;
			low = low.max(first.min(last));
			high = high.min(first.max(last));
			if high - low <= 1e-9 { return None; }
		}
	}
	Some([low, high])
}

fn crosses_frame(start: Point, end: Point, rect: Rect) -> bool { crossing(start, end, rect).is_some() }

fn route_crosses_badge_center(object: &Object<'_>, connector: &Object<'_>) -> bool {
	let inverse = object.transform.inverse();
	let center = object.frame.center();
	let tolerance = object.frame.width().min(object.frame.height()) * 0.15;
	connector.route.windows(2).any(|segment| {
		let start = inverse * segment[0];
		let delta = inverse * segment[1] - start;
		let length_squared = delta.hypot2();
		if length_squared <= 1e-9 { return false; }
		let position = ((center - start).dot(delta) / length_squared).clamp(0.0, 1.0);
		(start + delta * position).distance(center) <= tolerance
	})
}

fn push_finding(report: &mut PreflightReport, page: usize, slide: &str, objects: &[&Object<'_>], code: &str, severity: &str, evidence: &str, message: &str, suggestions: &[&str]) -> Result<()> {
	push(report, page, slide, objects, code, severity, evidence, message, suggestions, false)
}

// A finding that says the same about the element of the same ID on every page it applies to, such as the source line and page number that
// guided creation draws on each slide: one entry for all the selected pages, in the shape of the findings about a template's own objects.
fn push_repeated_finding(report: &mut PreflightReport, page: usize, slide: &str, objects: &[&Object<'_>], code: &str, severity: &str, evidence: &str, message: &str, suggestions: &[&str]) -> Result<()> {
	push(report, page, slide, objects, code, severity, evidence, message, suggestions, true)
}

// A finding that says the same about objects of every page, whatever their IDs are: one entry for all the selected pages, with the objects and the
// bounds that the first one has.
#[allow(clippy::too_many_arguments)]
fn push_shared_finding(report: &mut PreflightReport, page: usize, slide: &str, object: &Object<'_>, code: &str, severity: &str, evidence: &str, message: &str, suggestions: &[&str]) -> Result<()> {
	let same = report.findings.iter_mut().find(|finding| finding.code == code && finding.severity == severity && finding.evidence == evidence && finding.message == message);
	let Some(finding) = same else { return push_finding(report, page, slide, &[object], code, severity, evidence, message, suggestions) };
	if finding.page_index == page {
		let bounds = &finding.bounds;
		finding.bounds = Rect::new(bounds.x, bounds.y, bounds.x + bounds.width, bounds.y + bounds.height).union(object.bounds).into();
		finding.element_ids.push(object.id.into()); finding.scopes.push(object.scope.clone());
	} else if !finding.affected_page_indices.contains(&page) { finding.affected_page_indices.push(page); finding.affected_slide_ids.push(slide.into()); }
	Ok(())
}

// The dates, footers and slide numbers on a slide, with the smallest size in each.
fn small_print(slide: &crate::model::Slide) -> impl Iterator<Item = (&str, f64)> {
	slide.elements.iter().filter_map(|element| match element {
		Element::Text { id, text, font_size, format, .. } if !text.trim().is_empty() && format.placeholder.as_ref().is_some_and(|placeholder| matches!(placeholder.kind, PlaceholderKind::Date | PlaceholderKind::Footer | PlaceholderKind::SlideNumber)) =>
			Some((id.as_str(), minimum_font(format, *font_size))),
		_ => None,
	})
}

// One entry covers several pages for a template's own objects (the same layout or master element under every slide that uses it) and for a
// `repeated` finding. Entries join only when the code, severity, evidence, message, element IDs and scopes are all the same; the entry keeps
// the first page as `page_index` and `slide_id`, with its bounds, and lists every page in `affected_page_indices` and `affected_slide_ids`.
fn push(report: &mut PreflightReport, page: usize, slide: &str, objects: &[&Object<'_>], code: &str, severity: &str, evidence: &str, message: &str, suggestions: &[&str], repeated: bool) -> Result<()> {
	let inherited = !objects.is_empty() && objects.iter().all(|object| object.scope != "slide");
	if inherited && !report.include_inherited { return Ok(()); }
	let template = inherited && matches!(code, "SMALL_TEXT" | "FONT_FALLBACK");
	let severity = if template { "info" } else { severity };
	if template || repeated {
		if let Some(finding) = report.findings.iter_mut().find(|finding| finding.code == code && finding.severity == severity && finding.message == message && finding.evidence == evidence
			&& finding.element_ids.iter().map(String::as_str).eq(objects.iter().map(|object| object.id))
			&& finding.scopes.iter().map(String::as_str).eq(objects.iter().map(|object| object.scope.as_str())))
		{
			if !finding.affected_page_indices.contains(&page) { finding.affected_page_indices.push(page); finding.affected_slide_ids.push(slide.into()); }
			return Ok(());
		}
	}
	if report.findings.len() >= FINDINGS {
		let rank = |severity: &str| match severity { "error" => 2, "warning" => 1, _ => 0 };
		report.findings_left_out += 1;
		let least = report.findings.iter().enumerate().rev().map(|(index, finding)| (index, rank(&finding.severity))).min_by_key(|(_, rank)| *rank);
		let Some((index, _)) = least.filter(|(_, least)| *least < rank(severity)) else { return Ok(()); };
		report.findings.remove(index);
	}
	let bounds = objects.iter().map(|object| object.bounds).reduce(|first, next| first.union(next)).unwrap_or(Rect::ZERO);
	let part_ids: BTreeSet<&str> = objects.iter().filter(|object| object.scope == "slide").map(|object| object.owner.unwrap_or(object.id)).filter(|owner| report.page_parts.contains(*owner)).collect();
	report.findings.push(Finding { code: code.into(), severity: severity.into(), evidence: evidence.into(), page_index: page, slide_id: slide.into(),
		affected_page_indices: vec![page], affected_slide_ids: vec![slide.into()],
		element_ids: objects.iter().map(|object| object.id.into()).collect(), part_ids: part_ids.into_iter().map(String::from).collect(), scopes: objects.iter().map(|object| object.scope.clone()).collect(), bounds: bounds.into(),
		message: message.into(), suggestions: suggestions.iter().map(|suggestion| (*suggestion).into()).collect() });
	Ok(())
}

// The severity of a renderer warning and what to do about it.
fn renderer_advice(code: &str) -> (&'static str, &'static [&'static str]) {
	let severity = if matches!(code, "TEXT_OVERFLOW" | "MISSING_GLYPHS") { "error" } else { "warning" };
	(severity, match code {
		"EFFECT_APPROXIMATION" => &["Review the reported effect budget and preview scale", "Reduce effects only with author approval or compare the unchanged native PPTX in Office"],
		"TEXT_OVERFLOW" => &["Enlarge or reflow the text frame", "Shorten or split content only with author approval"],
		"MISSING_GLYPHS" | "FONT_FALLBACK" => &["Select an available font or explicitly supply a licensed document font"],
		"IMAGE_ASPECT_DISTORTED" => &["Use contain or cover when placing the image", "Preserve the cropped source aspect ratio or confirm intentional stretching"],
		"TAB_APPROXIMATION" => &["Use left-aligned text, a table column or separate text elements where the text after a tab must line up", "Compare the listed text in Office when its position matters"],
		"TEXT_STYLE_APPROXIMATED" => &["Compare the pages in Office where these styles matter", "Leave the texts as they are: an edit of another value keeps the styles in the PPTX"],
		"SHAPE_STYLE_APPROXIMATED" => &["Compare the pages in Office where these fills, lines and effects matter", "Leave the shapes as they are: a new fill or line replaces the one in the PPTX, and other edits keep it"],
		"BACKGROUND_APPROXIMATED" => &["Compare the pages in Office, also for the contrast of the texts on them", "Leave the background as it is: only a new background replaces the one in the PPTX"],
		"CHART_LABEL_LINE_BREAK" => &["Write the label on one line with update_chart", "Compare the chart in Office when visual parity matters"],
		_ => &["Inspect the preview and compare in Office when visual parity matters"],
	})
}

// The cell that the end of a renderer warning's element ID names, `[row,column]` counted from 0, counted from 1 as the layout check does.
fn table_cell(suffix: &str) -> Option<String> {
	let (row, column) = suffix.strip_prefix('[')?.strip_suffix(']')?.split_once(',')?;
	Some(format!("[{},{}]", row.parse::<usize>().ok()? + 1, column.parse::<usize>().ok()? + 1))
}

/// Where the words of an element stand in its frame, in its own coordinates. `None` where they cannot be measured.
fn words_in(deck: &Deck, slide: &Slide, element: &Element) -> Option<Rect> {
	let [left, top, width, height] = element.content_frame();
	let (wide, high) = crate::layout::text_extents(deck, slide, &[element]).pop().flatten()?;
	crate::contrast::laid_out_text(element, Rect::new(left, top, left + width, top + height), wide, high)
}

/// The least room between the words of a card and its edge, in pixels of its own. Where the words begin at an edge, the padding there says it, also for
/// longer words. Words in the middle stand as far from both edges as their lines leave room, whatever the padding says.
fn card_clearance(deck: &Deck, slide: &Slide, card: &Element, enough: f64) -> f64 {
	let Element::Shape { text, format, .. } = card else { return enough; };
	let declared = format.padding.as_ref().map_or([0.0; 2], |padding| [padding.left.min(padding.right), padding.top.min(padding.bottom)]);
	let centered = [crate::rich_text::shown(text, format).iter().all(|paragraph| paragraph.alignment.unwrap_or(format.alignment) == TextAlign::Center), format.vertical == VerticalAlign::Middle];
	let mut found = declared;
	if (0..2).any(|axis| declared[axis] < enough && centered[axis]) {
		if let Some(area) = words_in(deck, slide, card) {
			let (.., width, height) = card.bounds();
			let free = [area.x0.min(width - area.x1), area.y0.min(height - area.y1)];
			for axis in (0..2).filter(|axis| centered[*axis]) { found[axis] = found[axis].max(free[axis]); }
		}
	}
	found[0].min(found[1])
}

fn container_findings(report: &mut PreflightReport, deck: &Deck, page: usize, slide: &str, objects: &[Object<'_>]) -> Result<()> {
	for object in objects.iter().filter(|object| object.card.is_some_and(|(card, scale)| card_clearance(deck, &deck.slides[page], card, 8.0 / scale) * scale < 8.0)) {
		push_finding(report, page, slide, &[object], "CONTAINER_PADDING", "warning", "heuristic",
			"A text-bearing card declares less than 8 slide pixels of inner padding; inspect actual content and intended alignment",
			&["Set format.padding or use set_text_padding without reducing font size", "Use at least 16px for normal cards and preview the resulting text fit"])?;
	}
	let corners_of = |area: Rect, transform: Affine| [(area.x0, area.y0), (area.x1, area.y0), (area.x1, area.y1), (area.x0, area.y1)].map(|point| transform * Point::from(point));
	for (index, object) in objects.iter().enumerate().filter(|(_, object)| object.container_item) {
		let nearest = objects[..index].iter().filter(|container| container.container.is_some() && container.scope == object.scope).filter_map(|container| {
			let corners = corners_of(object.frame, container.transform.inverse() * object.transform);
			let local = corners.iter().skip(1).fold(Rect::from_points(corners[0], corners[0]), |bounds, point| bounds.union_pt(*point));
			if local.x0 < -0.5 || local.y0 < -0.5 || local.x1 > container.frame.x1 + 0.5 || local.y1 > container.frame.y1 + 0.5 { return None; }
			Some((container, corners, local))
		}).min_by(|(left, _, _), (right, _, _)| left.bounds.area().total_cmp(&right.bounds.area()));
		let Some((container, mut corners, _local)) = nearest else { continue; };
		let Some(rounded) = &container.container else { continue; };
		let outside = |corners: &[Point; 4]| corners.iter().any(|point| !rounded.contains(*point));
		let tight = |corners: &[Point; 4]| {
			let outline = container.transform * rounded.to_path(0.01);
			corners.iter().any(|point| outline.segments().any(|segment| segment.nearest(container.transform * *point, 0.01).distance_sq < 64.0 - 0.01))
		};
		// Nobody sees the frame of a text box, only where its words stand in it.
		if let Some(element) = object.text_box.filter(|_| object.text && (outside(&corners) || tight(&corners))) {
			if let Some(words) = words_in(deck, &deck.slides[page], element) { corners = corners_of(text_area(words, object.frame, object.transform), container.transform.inverse() * object.transform); }
		}
		if outside(&corners) {
			push_finding(report, page, slide, &[object, container], "CONTAINER_CORNER_OVERFLOW", "warning", "heuristic",
				"An element frame enters the rounded corners of a likely container; inspect the actual content and intended layering",
				&["Inset or shorten the accent to stay inside the rounded outline", "Move the label or use a rectangular container when a flush edge is intended", "Preview before applying a repair; frame corners are not painted-pixel evidence"])?;
		} else if object.text && tight(&corners) {
			push_finding(report, page, slide, &[object, container], "CONTAINER_PADDING", "warning", "heuristic",
				"A text has less than 8 slide pixels of clearance from a likely rounded container boundary",
				&["Inset the text frame without shrinking its font", "Enlarge the container or reflow the content with a preview"])?;
		}
	}
	Ok(())
}

/// How far apart the gaps of a row or a column may be before it looks uneven.
const UNEVEN: f64 = 4.0;

/// Whether numbers or icons below each other stand at even distances together with the texts beside them, as the entries of a list do that are not
/// equally long. A text belongs to the mark whose middle it covers, or else to the last one above its first line. `marks` are in their order; with
/// `across` they stand beside each other, with their texts above or below them.
fn evenly_rowed(marks: &[Rect], texts: impl Iterator<Item = Rect>, across: bool) -> bool {
	let turned = |rect: Rect| if across { Rect::new(rect.y0, rect.x0, rect.y1, rect.x1) } else { rect };
	let marks: Vec<Rect> = marks.iter().copied().map(turned).collect();
	let mut rows = marks.clone();
	for text in texts.map(turned).filter(|text| marks.iter().all(|mark| text.x0 >= mark.x1 - 1.0 || text.x1 <= mark.x0 + 1.0)) {
		let mut covered = (0..marks.len()).filter(|index| (text.y0..=text.y1).contains(&marks[*index].center().y));
		let own = match (covered.next(), covered.next()) { (None, _) => marks.iter().rposition(|mark| mark.center().y < text.y0), (own, None) => own, _ => None };
		if let Some(own) = own { rows[own] = rows[own].union(text); }
	}
	let gaps: Vec<f64> = rows.windows(2).map(|pair| pair[1].y0 - pair[0].y1).collect();
	let (least, most) = (gaps.iter().copied().fold(f64::INFINITY, f64::min), gaps.iter().copied().fold(f64::NEG_INFINITY, f64::max));
	least >= 0.0 && most - least <= UNEVEN
}

// Badges placed over pictures annotate screen positions and are intentionally irregular. So are the numbers that a managed part places, such
// as those beside the lines of a code listing, until somebody edits the part by hand.
fn numbered_sequence_findings(report: &mut PreflightReport, document: &Document, page: usize, slide: &str, objects: &[Object<'_>]) -> Result<()> {
	let pictures: Vec<Rect> = objects.iter().filter(|object| object.picture).map(|object| object.bounds).collect();
	let placed_by_part = |object: &Object<'_>| object.scope == "slide"
		&& object.owner.is_some_and(|owner| document.parts.iter().any(|part| !part.edited() && part.slide_id == slide && part.element_id == owner));
	let badges: Vec<&Object<'_>> = objects.iter()
		.filter(|object| object.numbered_badge && !placed_by_part(object) && !pictures.iter().any(|picture| picture.contains(object.bounds.center()))).collect();
	for vertical in [true, false] {
		let across = |object: &Object<'_>| if vertical { object.bounds.center().x } else { object.bounds.center().y };
		let along = |object: &Object<'_>| if vertical { object.bounds.center().y } else { object.bounds.center().x };
		let mut remaining = badges.clone();
		remaining.sort_by(|left, right| across(left).total_cmp(&across(right)));
		let mut clusters: Vec<Vec<&Object<'_>>> = Vec::new();
		for badge in remaining {
			match clusters.last_mut() {
				Some(cluster) if cluster[0].scope == badge.scope && across(badge) - across(cluster[0]) <= 8.0 => cluster.push(badge),
				_ => clusters.push(vec![badge]),
			}
		}
		for mut cluster in clusters.into_iter().filter(|cluster| cluster.len() >= 3) {
			cluster.sort_by(|left, right| along(left).total_cmp(&along(right)));
			let pitches: Vec<f64> = cluster.windows(2).map(|pair| along(pair[1]) - along(pair[0])).collect();
			let spread = pitches.iter().copied().fold(f64::NEG_INFINITY, f64::max) - pitches.iter().copied().fold(f64::INFINITY, f64::min);
			let offset = cluster.iter().map(|badge| across(badge)).fold(f64::NEG_INFINITY, f64::max) - cluster.iter().map(|badge| across(badge)).fold(f64::INFINITY, f64::min);
			let marks: Vec<Rect> = cluster.iter().map(|badge| badge.bounds).collect();
			let texts = || objects.iter().filter(|object| object.text && !object.numbered_badge && object.scope == cluster[0].scope).map(|object| object.bounds);
			if spread > UNEVEN && !evenly_rowed(&marks, texts(), !vertical) || offset > 1.5 {
				let pitches = pitches.iter().map(|pitch| format!("{pitch:.0}")).collect::<Vec<_>>().join(", ");
				push_finding(report, page, slide, &cluster, "NUMBERED_SEQUENCE_UNEVEN", "warning", "geometry",
					&format!("{} numbered badges in one {} are unevenly placed (pitches {pitches}px, misalignment {offset:.1}px)", cluster.len(), if vertical { "column" } else { "row" }),
					&["Use a managed part such as list-enumeration/screenshot-callouts, list/agenda or flow/cards instead of hand-placed numbers", "Otherwise give every numbered row one pitch and one left edge, then preview again"])?;
			}
		}
	}
	Ok(())
}

fn part_title_band_findings(report: &mut PreflightReport, document: &Document, page: usize, slide: &str, objects: &[Object<'_>]) -> Result<()> {
	for part in document.parts.iter().filter(|part| part.slide_id == slide && crate::parts::title_band_empty(&part.spec) && !crate::canvas::is_found(&document.deck, slide, &part.spec)) {
		let evidence: Vec<&Object<'_>> = objects.iter().filter(|object| object.id == part.element_id).collect();
		push_finding(report, page, slide, &evidence, "PART_TITLE_BAND_EMPTY", "warning", "geometry",
			&format!("Part {} reserves an empty title band: layout.show_title is true and the part title is blank, so the band only pushes the body down", part.element_id),
			&["Set layout.show_title to false with update_part so the body uses the band", "Or give the part a nonempty title"])?;
	}
	Ok(())
}

fn interactive_lab_frame_findings(report: &mut PreflightReport, document: &Document, page: usize, slide: &str, objects: &[Object<'_>]) -> Result<()> {
	let Some(slide_elements) = document.deck.slides.iter().find(|candidate| candidate.id == slide).map(|candidate| &candidate.elements) else { return Ok(()) };
	for part in document.parts.iter().filter(|part| part.slide_id == slide && matches!(part.spec.data, crate::parts::PartData::Interactive { .. })) {
		let Some((_, _, _, width, height)) = slide_elements.iter().map(|element| element.bounds()).find(|bounds| bounds.0 == part.element_id) else { continue };
		if crate::interactive::javascript_lab::supports_frame(width, height) { continue; }
		let evidence: Vec<&Object<'_>> = objects.iter().filter(|object| object.id == part.element_id).collect();
		push_finding(report, page, slide, &evidence, "INTERACTIVE_LAB_FRAME_TOO_SMALL", "info", "geometry",
			&format!("Interactive part {} is {width}x{height}; a JavaScript lab needs at least 960x480, although the typed export accepts 960x400 when layout.show_title is false", part.element_id),
			&["Enlarge the frame to at least 960x480 if the part may be exported as a JavaScript lab", "Otherwise leave it out of javascript_labs and export its typed content"])?;
	}
	Ok(())
}

fn part_aspect_findings(report: &mut PreflightReport, document: &Document, page: usize, slide: &str, objects: &[Object<'_>]) -> Result<()> {
	for part in document.parts.iter().filter(|part| part.slide_id == slide) {
		// A part without a recorded look was drawn on the canvas of its preset and stretched to its frame.
		let look = crate::parts::PartLook::kept(&part.spec, part.look, Default::default());
		let Some((distortion, profile)) = crate::parts::with_look(look, || crate::parts::aspect::excessive_distortion(&part.spec))? else { continue };
		let evidence: Vec<&Object<'_>> = objects.iter().filter(|object| object.id == part.element_id).collect();
		push_finding(report, page, slide, &evidence, "PART_ASPECT_DISTORTED", "warning", "geometry",
			&format!("Part {} stretches {} {distortion:.2}x more along one axis (tolerance {:.2})", part.element_id, profile.reasons.join(", "), profile.tolerance.unwrap_or(f64::INFINITY)),
			&["Set layout.fit to \"contain\" for uniform scaling", "Resolve layout_patterns with part_preset to find a slot near the part canvas aspect"])?;
	}
	Ok(())
}

// What a verified managed diagram finds about its own labels (issue 141): an edge label over a node, another label or a group border, an
// edge label that had to be broken into lines, a node label that wraps at the smallest size. The frame of an edge label is no text overlap
// for the checks above, which compare drawn glyphs, so nothing else on the page reports these. A card without its padding is left to
// CONTAINER_PADDING, which names the same shape.
fn diagram_label_findings(report: &mut PreflightReport, document: &Document, page: usize, slide: &str, objects: &[Object<'_>]) -> Result<()> {
	for (_, message, finding) in crate::graphs::managed_findings(document, slide) {
		let suggestions: &[&str] = match finding.code.as_str() {
			"GRAPH_NODE_PADDING" => continue,
			"GRAPH_LABEL_OVERLAP" => &["Move the nodes apart or reroute the edge so the label has free room", "Or set label_placement on the edge and check the result again"],
			"GRAPH_LABEL_BORDER_OVERLAP" => &["Move the nodes away from the group border, or resize the group", "Or set label_placement on the edge and check the result again"],
			"GRAPH_EDGE_THROUGH_NODE" => &["Move the node out of the way of the edge, or lead the edge around it with waypoints", "Or arrange the graph along its edges with the graph operation arrange"],
			"GRAPH_EDGE_LABEL_WRAPPED" => &["Move the two nodes apart until the label fits on one line beside the route", "Or shorten the label, or set label_placement on the edge"],
			"GRAPH_NODE_LABEL_SHRUNK" => &["Make the node taller or wider so that its label fits at the size it asks for", "Or shorten the label, or set a font_size that fits"],
			"GRAPH_NODE_DETAIL_SHRUNK" => &["Make the node taller or wider so that its detail fits at the size it asks for", "Or shorten the label or the detail"],
			_ => &["Widen the node or shorten its label"],
		};
		let evidence: Vec<&Object<'_>> = finding.element_ids.iter().filter_map(|id| objects.iter().find(|object| object.scope == "slide" && object.id == id.as_str())).collect();
		if evidence.is_empty() { continue; }
		push_finding(report, page, slide, &evidence, &finding.code, &finding.severity, "geometry", &message, suggestions)?;
	}
	Ok(())
}

/// Texts that still have the words of their layout. They are samples that stand for the content to come, and a presentation shows them. A sample
/// without words, such as the numeral of a section ("01"), may well be what the slide says itself.
fn sample_text_findings(report: &mut PreflightReport, deck: &Deck, page: usize, objects: &[Object<'_>]) -> Result<()> {
	let slide = &deck.slides[page];
	let Some(layout) = deck.design.as_ref().and_then(|design| slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id)).or_else(|| design.layouts.first())) else { return Ok(()); };
	for element in &slide.elements {
		let Element::Text { id, text, format, .. } = element else { continue; };
		let Some(placeholder) = format.placeholder.as_ref().filter(|_| crate::fields::special(element).is_none() && text.chars().any(char::is_alphabetic)) else { continue; };
		if !layout.elements.iter().any(|template| matches!(template, Element::Text { text: sample, format, .. } if format.placeholder.as_ref() == Some(placeholder) && sample == text)) { continue; }
		let evidence: Vec<_> = objects.iter().filter(|object| object.scope == "slide" && object.id == id).collect();
		push_finding(report, page, &slide.id, &evidence, "SAMPLE_TEXT", "warning", "document",
			&format!("{id} still has the sample text of its layout ({:?}), and the presentation shows it", text.chars().take(60).collect::<String>()),
			&["Replace it with the content of the slide, for example with replace_text_content", "Remove the element, or choose a layout without it, when the slide needs no such text", "Leave it when these are the words that the slide is meant to show"])?;
	}
	Ok(())
}

fn source_label(source: &crate::native_projection::EffectSource) -> String {
	if source.scope == "slide" { "on the slide itself".into() } else { format!("on {} '{}' ({})", source.scope, source.name, source.id) }
}

fn transition_message(transition: &crate::template_effects::Transition, source: &crate::native_projection::EffectSource) -> String {
	let place = if source.scope == "slide" { "set on the slide itself".to_owned() } else { format!("inherited from {} '{}' ({})", source.scope, source.name, source.id) };
	let mut message = if transition.kind == "none" { format!("This slide's slide-show transition has no visual effect ({place})") }
		else { format!("This slide shows a {}{} transition in a slide show ({place})", transition.kind, if transition.extended { " (PowerPoint 2010+ effect)" } else { "" }) };
	if let Some(milliseconds) = transition.advance_after_ms { message.push_str(&format!("; it advances by itself after {milliseconds} ms")); }
	if transition.sound == Some("stop") { message.push_str("; it stops the sound that is playing"); } else if transition.sound.is_some() { message.push_str("; it starts a sound"); }
	message.push_str("; AISlide does not play or edit transitions and the preview omits them");
	message
}

pub fn preflight_presentation(document: &Document, options: &PreflightOptions) -> Result<PreflightReport> {
	preflight_presentation_verified(crate::document::verify(document)?, options)
}

/// `preflight_presentation` for a caller that has verified the document itself.
pub(crate) fn preflight_presentation_verified(document: crate::document::Verified<'_>, options: &PreflightOptions) -> Result<PreflightReport> {
	let pages = document.document().deck.slides.len();
	let selected = options.page_indices.clone().unwrap_or_else(|| (0..pages).collect());
	if selected.is_empty() || selected.len() > 8 || selected.iter().any(|index| *index >= pages) || selected.iter().collect::<BTreeSet<_>>().len() != selected.len() {
		return Err(Error::Invalid("visual preflight requires 1-8 unique existing page indices".into()));
	}
	inspect(document, selected, options)
}

/// The preflight of every page of a deck. It lists no more findings than that of eight pages and takes about 20 ms a page, so it belongs to a
/// step that is done once, such as a delivery.
pub(crate) fn preflight_deck(document: crate::document::Verified<'_>, options: &PreflightOptions) -> Result<PreflightReport> {
	inspect(document, (0..document.document().deck.slides.len()).collect(), options)
}

fn inspect(document: crate::document::Verified<'_>, selected: Vec<usize>, options: &PreflightOptions) -> Result<PreflightReport> {
	let document = document.document();
	let deck = &document.deck;
	if !options.min_font_size.is_finite() || !(8.0..=48.0).contains(&options.min_font_size) {
		return Err(Error::Invalid("visual preflight minimum font size must be in 8..=48 pixels".into()));
	}
	let composition: Vec<crate::composition_mix::SlideParts> = deck.slides.iter().map(|slide| crate::composition_mix::SlideParts {
		id: slide.id.clone(), presets: document.parts.iter().filter(|part| part.slide_id == slide.id).map(|part| part.spec.preset.clone()).collect(),
	}).collect();
	let mut report = PreflightReport { revision: document.revision, hash: document.hash.clone(), page_indices: selected.clone(), findings: Vec::new(), findings_left_out: 0,
		deck_composition: crate::composition_mix::mix(&composition, document.parts.iter().filter(|part| part.edited()).count()), design_advice: Vec::new(),
		checks: ["renderer_warnings", "off_slide", "text_overlap", "connector_label_interference", "connector_badge_overlap", "container_clearance", "small_text", "density"].map(String::from).to_vec(),
		limitations: ["Static renderer, not Office visual parity or semantic truth verification", "Text overlap uses transformed shaped-glyph metric bounds with alignment, padding and clipping, not exact ink intersection; warped text conservatively uses its content frame", "Connector checks exclude attached endpoint nodes and verified managed graph badge/own-edge pairs; other compact opaque numbered ellipses remain informational, not an automatic visual approval", "Generic chart parity notices are summarized per page as info (include_preview_notices:false omits them); specific chart presentation limits remain individual warnings", "Container clearance infers the smallest earlier rounded rectangle in the same drawing scope; frame corners and an 8px text inset are heuristics, not clipping or ownership proof", "Density and font floors are heuristics; charts, orphan lines, contrast and full accessibility require separate review", "Unsupported renderer content fails closed; no partial all-clear report"].map(String::from).to_vec(),
		office_visual_parity: false, semantic_truth_verified: false, include_inherited: options.include_inherited, page_parts: BTreeSet::new() };
	report.limitations.push("Template-owned SMALL_TEXT and FONT_FALLBACK are informational and aggregated by owner and element before the finding limit; affected_page_indices and affected_slide_ids retain coverage. include_inherited:false omits inherited-only findings, not interactions with slide objects or unprojected native content. The SMALL_TEXT information about the source line and page number that guided creation draws at a fixed size is likewise one finding per element ID and message for all the selected pages; one that the author resized is checked on its own page.".into());
	report.limitations.push("THEME_FONT_UNSET reports text that depends on a theme font slot the template leaves empty or omits; it does not predict which font PowerPoint chooses, and a script-specific font in the font scheme (a:font script) counts as covering text of that script. It stays a warning for template-owned text; include_inherited:false omits the template's finding.".into());
	report.checks.extend(["note_reference_visibility".into(), "fixed_reference_collisions".into(), "numbered_sequence_spacing".into(), "part_aspect".into(), "part_title_band".into(), "interactive_lab_frame".into(), "diagram_labels".into()]);
	report.limitations.push("Over-budget shadow, glow, soft-edge and reflection are omitted only from the diagnostic view at scale 1, with an EFFECT_APPROXIMATION finding; native content is unchanged and other renderer failures still reject.".into());
	report.limitations.push("Reference URL detection uses normalized HTTP(S) tokens terminated by CJK prose; percent-encode CJK URL paths. Warnings do not echo private note URLs. Fixed-reference collisions require explicit repair, not automatic reflow.".into());
	let projection_warnings = crate::native_projection::warnings(document, &selected)?;
	let page_effects = crate::native_projection::effects(document, &selected)?;
	report.checks.push("slide_transitions".into());
	report.checks.push("slide_title_sync".into());
	report.checks.push("sample_text".into());
	report.checks.push("design_advice".into());
	report.limitations.push("design_advice names what a practised author might change, judged from places, sizes and words; it is neither a finding nor a measure of quality, it cannot tell what a slide means, and a good deck may leave any of it. At most 24 pieces are listed, those about the whole deck first.".into());
	let mut adviser = advice::Adviser::new(document);
	// The dates, footers and slide numbers of an opened presentation have the size of its template, which says nothing about the slides.
	let smallest_print = document.origin.as_ref().and_then(|_| selected.iter().flat_map(|page| small_print(&deck.slides[*page])).map(|(_, size)| size).reduce(f64::min));
	report.limitations.push("SLIDE_TRANSITION and SLIDE_ANIMATIONS read p:transition and p:timing from the package the document was opened from: a slide's own transition, else its layout's, else its master's. AISlide neither plays nor edits them and the preview omits them; the effect PowerPoint shows depends on its version. A transition without a visual effect is reported only when it advances the slide by itself or has a sound action (starts or stops a sound). include_inherited:false omits the ones a layout or master sets. Documents without an imported package report nothing.".into());
	for page in selected {
		let slide = &deck.slides[page];
		if crate::guided::is_guided_slide(deck, slide) {
			if let Some(headline) = crate::guided::headline(slide) {
				let expected = crate::guided::expected_slide_title(headline, &slide.title);
				if slide.title.trim() != expected {
					push_finding(&mut report, page, &slide.id, &[], "SLIDE_TITLE_MISMATCH", "info", "document",
						&format!("Slide {} title ({}) differs from its guided headline ({}); PPTX exports slide.title as p:cSld/@name", slide.id, slide.title, expected),
						&["Edit the headline text or call edit_slides rename to align slide.title with the visible headline"])?;
				}
			}
		}
		if let Some(effects) = page_effects.iter().find(|effects| effects.page_index == page) {
			if let Some((transition, source)) = &effects.transition {
				if (source.scope == "slide" || options.include_inherited) && (transition.kind != "none" || transition.advance_after_ms.is_some() || transition.sound.is_some()) {
					push_finding(&mut report, page, &slide.id, &[], "SLIDE_TRANSITION", "info", "document", &transition_message(transition, source),
						&["AISlide cannot edit transitions; set or remove them in PowerPoint", "Strip a template's transitions while importing it with import_template options.strip_transitions"])?;
				}
			}
			let animated: Vec<&crate::native_projection::EffectSource> = effects.animations.iter().filter(|source| source.scope == "slide" || options.include_inherited).collect();
			if !animated.is_empty() {
				let places = animated.iter().map(|source| source_label(source)).collect::<Vec<_>>().join("; ");
				push_finding(&mut report, page, &slide.id, &[], "SLIDE_ANIMATIONS", "info", "document",
					&format!("Animations (p:timing) are defined {places}; AISlide does not play, preview or edit them, and PowerPoint plays them in a slide show"),
					&["AISlide cannot edit animations; set or remove them in PowerPoint", "Strip a template's animations while importing it with import_template options.strip_animations"])?;
			}
		}
		let notes_only = crate::references::notes_only_count(document, page)?;
		if notes_only > 0 {
			push_finding(&mut report, page, &slide.id, &[], "SOURCE_URL_NOT_VISIBLE", "warning", "heuristic",
				&format!("{notes_only} reference URL(s) appear in speaker notes but not as slide text; slide-only PDFs omit notes"),
				&["Approve distribution-safe URLs before adding visible citations or a linked reference appendix", "Keep a readable URL as well as a hyperlink; never automatically publish private notes or file paths"])?;
		}
		let known_badges = crate::graphs::managed_badge_pairs(document, &slide.id);
		let managed_frames = crate::graphs::managed_group_frames(document, &slide.id);
		let node_text = crate::graphs::managed_node_text(document, &slide.id);
		let annotation_text = crate::graphs::managed_annotation_text(document, &slide.id);
		report.page_parts = document.parts.iter().filter(|part| part.slide_id == slide.id).map(|part| part.element_id.clone()).collect();
		let mut objects = page_objects(deck, page)?;
		// Text a managed part draws at sizes its preset fixes (tags, captions, badges) cannot be raised from the spec, so it is information;
		// a body_size the author lowered below the floor stays a warning (see parts::fixed_typography).
		let fixed_part = |object: &Object<'_>| object.owner.and_then(|owner| document.parts.iter().find(|part| part.slide_id == slide.id && part.element_id == owner)).filter(|part| !part.stale && crate::parts::fixed_typography(&part.spec, options.min_font_size));
		// The source line and page number of a guided slide keep the size guided creation fixed for them; the guided input cannot change it.
		let guided_annotation = |object: &Object<'_>| if object.scope == "slide" && object.owner.is_none() {
			slide.elements.iter().find(|element| element.bounds().0 == object.id).and_then(|element| crate::guided::fixed_annotation(deck, slide, element))
		} else { None };
		let print_ids: BTreeSet<&str> = small_print(slide).map(|(id, _)| id).collect();
		let rendered = crate::render::render_with_effect_policy(deck, page, false, 1.0, crate::render::EffectPolicy::Preflight)?;
		let text_bounds: std::collections::BTreeMap<_, _> = rendered.text.iter()
			.map(|span| ((span.scope.as_str(), span.element_id.as_str()), span.occupied_bounds())).collect();
		for object in &mut objects {
			if let Some(bounds) = text_bounds.get(&(object.scope.as_str(), object.id)) {
				object.text_bounds = bounds.map_or(Rect::ZERO, |bounds| object.on_page(bounds));
			}
		}
		adviser.page(page, &objects, &rendered.text);
		let mut chart_notices: Vec<&Object<'_>> = Vec::new(); let mut plain_charts = false;
		let mut font_notices: Vec<(&Object<'_>, String)> = Vec::new();
		let mut cell_notices: Vec<(&Object<'_>, crate::export_static::RenderWarning, Vec<String>)> = Vec::new();
		for warning in rendered.warnings.into_iter().chain(projection_warnings.iter().filter(|warning| warning.page_index == page).cloned()) {
			let object = if warning.code == "NATIVE_OBJECT_NOT_PREVIEWED" { None } else {
				objects.iter().rev().find(|object| warning.scope.as_deref().is_none_or(|scope| scope == object.scope)
					&& (warning.element_id == object.id || warning.element_id.starts_with(&format!("{}[", object.id))))
			};
			let generic_chart_notice = (warning.code == "CHART_PREVIEW" && warning.message.starts_with("Plotters chart layout; axis/legend placement is not Office parity"))
				|| (warning.code == "CHART_PRESENTATION" && warning.message.starts_with("AISlide bounded chart projection; not Office visual parity"));
			let styled_chart_notice = warning.code == "CHART_PREVIEW" && warning.message == crate::render::STYLED_CHART_NOTICE;
			if generic_chart_notice || styled_chart_notice {
				if let Some(object) = object {
					plain_charts |= generic_chart_notice;
					if !chart_notices.iter().any(|previous| std::ptr::eq(*previous, object)) { chart_notices.push(object); }
					continue;
				}
			}
			if warning.code == crate::render::THEME_FONT_UNSET {
				if let Some(object) = object {
					if !font_notices.iter().any(|(previous, _)| std::ptr::eq(*previous, object)) { font_notices.push((object, warning.message)); }
					continue;
				}
			}
			// The cells of a table that say the same are one finding: one for each cell of a large table would pass the limit of the report.
			if let Some((object, cell)) = object.and_then(|object| Some((object, table_cell(warning.element_id.strip_prefix(object.id)?)?))) {
				match cell_notices.iter_mut().find(|(previous, notice, _)| std::ptr::eq(*previous, object) && notice.code == warning.code && notice.message == warning.message) {
					Some((_, _, cells)) => cells.push(cell),
					None => cell_notices.push((object, warning, vec![cell])),
				}
				continue;
			}
			let evidence = object.into_iter().collect::<Vec<_>>();
			let (severity, suggestions) = renderer_advice(&warning.code);
			push_finding(&mut report, page, &slide.id, &evidence, &warning.code, severity, "renderer", &warning.message, suggestions)?;
			if object.is_none() && !warning.element_id.is_empty() {
				if let Some(finding) = report.findings.last_mut().filter(|finding| finding.code == warning.code && finding.message == warning.message) { finding.element_ids.push(warning.element_id); }
			}
		}
		for (object, warning, cells) in cell_notices {
			let (severity, suggestions) = renderer_advice(&warning.code);
			let more = if cells.len() > 5 { format!(" and {} more", cells.len() - 5) } else { String::new() };
			let message = format!("{} (table {}: cell {}{more})", warning.message, object.id, cells[..cells.len().min(5)].join(", "));
			push_finding(&mut report, page, &slide.id, &[object], &warning.code, severity, "renderer", &message, suggestions)?;
		}
		if !chart_notices.is_empty() && options.include_preview_notices {
			push_finding(&mut report, page, &slide.id, &chart_notices, "CHART_PREVIEW", "info", "renderer",
				// The preview of charts with a designed look follows the file, so less remains to be compared.
				&if plain_charts { format!("{} chart preview(s) use bounded rendering; axis and legend placement are not Office visual parity (exported PPTX retains editable native OOXML charts; do not replace with hand-drawn shapes)", chart_notices.len()) }
				else { format!("{} chart preview(s) draw the sizes, gaps and label places of the file; Office chooses its own axis steps, line breaks and plot size (exported PPTX retains editable native OOXML charts; do not replace with hand-drawn shapes)", chart_notices.len()) },
				&["Keep native editable charts; do not replace them with hand-drawn shapes because of preview approximation", "Compare the listed charts in Office when visual parity matters", "Review specific chart warnings separately"])?;
		}
		// A theme font the template leaves empty is one finding per page and message. Template-owned text stays a warning (unlike FONT_FALLBACK),
		// but is a separate finding, so that include_inherited:false omits only the template's.
		for inherited in [false, true] {
			let mut messages: Vec<&str> = Vec::new();
			for (_, message) in font_notices.iter().filter(|(object, _)| (object.scope != "slide") == inherited) { if !messages.contains(&message.as_str()) { messages.push(message); } }
			for message in messages {
				let texts: Vec<&Object<'_>> = font_notices.iter().filter(|(object, text)| (object.scope != "slide") == inherited && text == message).map(|(object, _)| *object).collect();
				push_finding(&mut report, page, &slide.id, &texts, crate::render::THEME_FONT_UNSET, "warning", "renderer", &format!("{message} ({} text element(s) on this page)", texts.len()),
					&["Name the missing theme font with apply_theme or set_master_theme; an explicit value is always saved, even when it equals the font AISlide drew with", "Or give the text its own font_family", "Leave the slot empty only when PowerPoint's choice for the viewer's language is acceptable"])?;
			}
		}
		container_findings(&mut report, deck, page, &slide.id, &objects)?;
		numbered_sequence_findings(&mut report, document, page, &slide.id, &objects)?;
		sample_text_findings(&mut report, deck, page, &objects)?;
		part_aspect_findings(&mut report, document, page, &slide.id, &objects)?;
		part_title_band_findings(&mut report, document, page, &slide.id, &objects)?;
		interactive_lab_frame_findings(&mut report, document, page, &slide.id, &objects)?;
		diagram_label_findings(&mut report, document, page, &slide.id, &objects)?;
		if let Some(references) = &document.references {
			let managed: BTreeSet<_> = references.elements.iter().filter(|owned| owned.slide_id == slide.id).map(|owned| owned.id.as_str()).collect();
			for object in objects.iter().filter(|object| object.scope == "slide" && managed.contains(object.id)) {
				for other in objects.iter().filter(|other| !(other.scope == "slide" && managed.contains(other.id))) {
					if !other.text && other.characters == 0 && other.bounds.width() >= f64::from(deck.width) && other.bounds.height() >= f64::from(deck.height) { continue; }
					let overlap = object.bounds.intersect(if foot_line(deck, other).is_some() { other.text_bounds } else { other.bounds });
					if overlap.width() > 2.0 && overlap.height() > 2.0 {
						push_finding(&mut report, page, &slide.id, &[object, other], "REFERENCE_COLLISION", "warning", "geometry",
							"Content overlaps a fixed reference frame; ordinary edits do not reflow references",
							&["Move the listed body element or call set_references explicitly to choose a new placement", "Preview affected pages; do not shrink body text to hide a collision"])?;
					}
				}
			}
		}
		for (index, object) in objects.iter().enumerate() {
			if object.bounds.x0 < -0.5 || object.bounds.y0 < -0.5 || object.bounds.x1 > f64::from(deck.width) + 0.5 || object.bounds.y1 > f64::from(deck.height) + 0.5 {
				push_finding(&mut report, page, &slide.id, &[object], "OFF_SLIDE", "warning", "geometry", "Transformed object extends beyond the slide", &["Move or resize the object within the slide"])?;
			}
			if (object.characters > 0 || object.chart) && object.font_size.is_some_and(|size| size + 0.01 < options.min_font_size) {
				match fixed_part(object) {
					Some(part) => push_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "info", "heuristic",
						&format!("Part {} ({}) draws this text at a fixed {:.0}px, below the requested {}px floor; its preset does not let you change the size", part.element_id, part.spec.preset, object.font_size.unwrap_or_default(), options.min_font_size),
						&["Choose a preset whose typography meets the floor, or accept the preset's fixed sizes", "Split the content across slides"])?,
					None => if let Some(role) = guided_annotation(object) {
						// The same sentence about `source` or `page` on every guided slide is one finding for all the selected pages (issue 146).
						push_repeated_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "info", "heuristic",
							&format!("Guided creation draws this {role} at a fixed {:.0}px, below the requested {}px floor; the guided input does not resize it and the body floor does not cover citations and page numbers", object.font_size.unwrap_or_default(), options.min_font_size),
							&["Keep the fixed size, or raise this element's font size yourself; it is then checked against the floor like any other text", "Keep citations short instead of shrinking them"])?;
					} else if let Some(smallest) = smallest_print.filter(|_| object.scope == "slide" && print_ids.contains(object.id)) {
						push_shared_finding(&mut report, page, &slide.id, object, "SMALL_TEXT", "info", "heuristic",
							&format!("The dates, footers and slide numbers of this presentation go down to {smallest:.1}px, below the requested {}px floor; their size is that of its template", options.min_font_size),
							&["Leave them as the template has them", "Set a larger size for these placeholders on the layouts when the audience has to read them"])?;
					} else if let Some((message, suggestions)) = node_text.get(object.id).filter(|_| object.scope == "slide")
						.and_then(|node| node_small_text(node, object.font_size.unwrap_or_default(), options.min_font_size)) {
						push_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "warning", "heuristic", &message, &suggestions.iter().map(String::as_str).collect::<Vec<_>>())?;
					} else if let Some((message, suggestions)) = annotation_text.get(object.id).filter(|_| object.scope == "slide")
						.and_then(|(part_id, annotation)| annotation.small_text(part_id, object.font_size.unwrap_or_default(), options.min_font_size)) {
						push_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "warning", "heuristic", &message, &suggestions.iter().map(String::as_str).collect::<Vec<_>>())?;
					} else if object.chart {
						push_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "warning", "heuristic", &format!("The axis, legend and data labels of this chart are {:.1}px, below the requested {}px floor", object.font_size.unwrap_or_default(), options.min_font_size),
							&["Set options.style.text_size with update_chart, or make the chart larger", "Show fewer categories or series, or split the chart across slides"])?;
					} else {
						push_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "warning", "heuristic", &format!("Effective font is {:.1}px, below the requested {}px floor", object.font_size.unwrap_or_default(), options.min_font_size), &["Increase font size and enlarge or reflow the frame", "Split dense content into another slide"])?;
					},
				}
			}
			if !object.text { continue; }
			for other in &objects[index + 1..] {
				let overlap = object.text_bounds.intersect(other.text_bounds);
				if other.text && overlap.width() > 2.0 && overlap.height() > 2.0 {
					push_finding(&mut report, page, &slide.id, &[object, other], "TEXT_OVERLAP", "warning", "renderer", "Positioned text bounds overlap; confirm whether intentional", &["Move, align or reflow the text frames", "Inspect rotated text before applying a repair"])?;
				}
			}
			for (connector_index, connector) in objects.iter().enumerate().filter(|(_, candidate)| !candidate.route.is_empty()) {
				if connector.scope == object.scope && connector.connections.contains(&object.id) { continue; }
				// A managed group frame is a drawn region whose heading is its only text, and a diagram draws its connectors above it. Every cross-lane
				// connector crosses the header band, so only a connector over the heading's own text counts.
				let crosses = if object.scope == "slide" && managed_frames.contains(object.id) {
					let heading = object.text_bounds.inflate(4.0, 4.0);
					object.text_bounds.area() > 0.0 && connector.route.windows(2).any(|segment| crosses_frame(segment[0], segment[1], heading))
				} else {
					let inverse = object.transform.inverse();
					// What a surface between the line and the words covers is no line through them: the disc below a number hides the line behind it.
					let between = objects.get(connector_index + 1..index).unwrap_or_default();
					connector.route.windows(2).any(|segment| crossing(inverse * segment[0], inverse * segment[1], object.line_frame)
						.is_some_and(|shares| { let ends = shares.map(|share| segment[0].lerp(segment[1], share)); !between.iter().any(|surface| surface.hides(ends)) }))
				};
				if crosses {
					let above = index > connector_index && object.scope == connector.scope;
					// The number of a line of a managed diagram stands on it by design, also where a small frame draws it smaller than a badge is elsewhere.
					if above && object.scope == "slide" && known_badges.contains(&(object.id.into(), connector.id.into())) { continue; }
					if above && object.numbered_badge && route_crosses_badge_center(object, connector) {
						push_finding(&mut report, page, &slide.id, &[object, connector], "CONNECTOR_BADGE_OVERLAP", "info", "heuristic", "A compact opaque numbered badge covers a connector near its center; this may be intentional", &["Keep the connector behind the badge", "Confirm that the number and nearby labels remain readable in the preview"])?;
					} else {
						push_finding(&mut report, page, &slide.id, &[object, connector], "CONNECTOR_LABEL_INTERFERENCE", "warning", "geometry", "A connector crosses a text or label frame; a label fill may hide the line", &["Place the label above, below or beside the route", "Reserve a separate label region with clearance from connectors and badges"])?;
					}
				}
			}
		}
		if objects.iter().map(|object| object.characters).sum::<usize>() > 1200 || objects.iter().filter(|object| object.text).count() > 80 {
			let contributors = objects.iter().filter(|object| object.text || object.characters > 0).collect::<Vec<_>>();
			push_finding(&mut report, page, &slide.id, &contributors, "DENSE_SLIDE", "warning", "heuristic", "Slide exceeds 1200 text scalars or 80 text frames", &["Split content into overview and detail slides", "Move supporting narrative to speaker notes"])?;
		}
		if document.bindings.iter().any(|binding| binding.stale) {
			push_finding(&mut report, page, &slide.id, &[], "SOURCE_BINDINGS_STALE", "warning", "document", "Document has stale source bindings; this report does not verify the claims", &["Undo or rebind before export"])?;
		}
	}
	report.design_advice = adviser.finish();
	if report.findings_left_out > 0 {
		report.limitations.push(format!("The list holds {FINDINGS} findings; {} more were left out, the least severe first. Select fewer pages to see them.", report.findings_left_out));
	}
	Ok(report)
}