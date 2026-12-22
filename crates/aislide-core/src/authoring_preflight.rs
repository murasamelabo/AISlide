use crate::{document::Document, model::{Deck, Element, TextFormat}, Error, Result};
use kurbo::{Affine, ParamCurveNearest, Point, Rect, RoundedRect, Shape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PreflightOptions {
	pub page_indices: Option<Vec<usize>>,
	pub min_font_size: f64,
	pub include_inherited: bool,
	/// false omits the page-level info notices about preview approximation (SHAPE_APPROXIMATION and the generic chart parity notices);
	/// specific chart limits and every other finding are unaffected.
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreflightReport {
	pub revision: u64,
	pub hash: String,
	pub page_indices: Vec<usize>,
	pub findings: Vec<Finding>,
	pub checks: Vec<String>,
	pub limitations: Vec<String>,
	pub office_visual_parity: bool,
	pub semantic_truth_verified: bool,
	/// The whole deck's mix of managed part presets: slides and instances per preset, the longest runs of one preset, slides with a relationship
	/// diagram and slides without a part. Information for review, never a target; independent of the selected pages.
	#[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
	pub deck_composition: serde_json::Value,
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
	// Declared text area: a shape's explicit padding confines its text, otherwise the whole frame.
	text_frame: Rect,
	text_bounds: Rect,
	transform: Affine,
	text: bool,
	font_size: Option<f64>,
	characters: usize,
	route: Vec<Point>,
	connections: Vec<&'a str>,
	container: Option<RoundedRect>,
	container_item: bool,
	numbered_badge: bool,
	picture: bool,
	own_text_padding: Option<f64>,
}

fn minimum_font(format: &TextFormat, base: f64) -> f64 {
	format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs)
		.filter(|run| !run.text.trim().is_empty()).map(|run| run.style.font_size.unwrap_or(base))
		.reduce(f64::min).unwrap_or(base)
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
			Element::Shape { format, .. } if format.padding.is_some() => {
				let [left, top, frame_width, frame_height] = format.content_frame(width, height, true);
				Rect::new(left, top, left + frame_width, top + frame_height)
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
			_ => (false, None, 0),
		};
		let container_item = text || match element {
			Element::Rect { fill, .. } => fill != "none" && painted_fill,
			Element::Shape { fill, stroke_width, .. } | Element::Polygon { fill, stroke_width, .. } => fill != "none" && painted_fill || *stroke_width > 0.0,
			Element::Picture { .. } => painted_fill,
			Element::Table { .. } => true,
			_ => false,
		};
		let own_text_padding = match element {
			Element::Shape { preset, text, fill, stroke_width, format, .. } if matches!(preset.as_str(), "rect" | "roundRect") && !text.trim().is_empty()
				&& width >= 100.0 && height >= 60.0 && visual.path.is_none() && (fill != "none" && painted_fill || *stroke_width > 0.0) =>
				Some(format.padding.as_ref().map_or(0.0, |padding| padding.left.min(padding.right).min(padding.top).min(padding.bottom)) * scale),
			_ => None,
		};
		let numbered_badge = matches!(element, Element::Shape { preset, text, fill, .. }
			if preset == "ellipse" && fill != "none" && !text.trim().is_empty() && text.trim().len() <= 3 && text.trim().bytes().all(|byte| byte.is_ascii_digit()))
			&& visual.path.is_none() && !soft_edge && visual.opacity.unwrap_or(1.0) == 1.0
			&& visual.gradient.as_ref().is_none_or(|gradient| gradient.stops().iter().all(|stop| stop.opacity == 1.0))
			&& (16.0..=64.0).contains(&bounds.width()) && (16.0..=64.0).contains(&bounds.height())
			&& (0.75..=1.34).contains(&(bounds.width() / bounds.height()));
		let (route, connections) = if let Element::Connector { routing, flip_v, start, end, .. } = element {
			let points = routing.as_ref().map(|route| route.points.clone()).unwrap_or_else(|| vec![[0.0, if *flip_v { 1.0 } else { 0.0 }], [1.0, if *flip_v { 0.0 } else { 1.0 }]]);
			(points.into_iter().map(|point| transform * Point::new(point[0] * width, point[1] * height)).collect(),
				start.iter().chain(end.iter()).map(|connection| connection.element_id.as_str()).collect())
		} else { (Vec::new(), Vec::new()) };
		objects.push(Object { id, scope: scope.into(), owner, bounds, frame, text_frame, text_bounds, transform, text, font_size, characters, route, connections, container, container_item, numbered_badge, picture: matches!(element, Element::Picture { .. }), own_text_padding });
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
		if let Some(layout) = layout {
			if !slide.hide_master_graphics {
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
	let message = format!("Node '{}' of diagram '{}': {}, below the requested {floor}px floor{requested}", node.node_id, node.part_id, drawn.join(" and "));
	let mut suggestions = Vec::new();
	if detail_below {
		suggestions.push(format!("Widen node '{}' or shorten its detail so that the text wraps without a short last line", node.node_id));
		if node.detail_fit == crate::graphs::GraphDetailFit::Shrink { suggestions.push(format!("Set detail_fit to 'wrap' on node '{}' so that its detail keeps the size it asks for", node.node_id)); }
		if node.detail_requested.is_some_and(|size| size * scale + 0.01 < floor) { suggestions.push(format!("Raise detail_font_size on node '{}' to at least {floor}; it cannot exceed the heading font_size", node.node_id)); }
	}
	if heading_below { suggestions.push(format!("Raise font_size on node '{}' to at least {floor} or widen the node; label_fit 'shrink' lowers the heading down to 12px", node.node_id)); }
	suggestions.push(format!("Change it through update_part or update_graph on '{}', not by editing the node's text elements", node.part_id));
	Some((message, suggestions))
}

fn crosses_frame(start: Point, end: Point, rect: Rect) -> bool {
	let mut low = 0.0_f64;
	let mut high = 1.0_f64;
	for (position, delta, minimum, maximum) in [(start.x, end.x - start.x, rect.x0, rect.x1), (start.y, end.y - start.y, rect.y0, rect.y1)] {
		if delta.abs() < 1e-9 {
			if position <= minimum || position >= maximum { return false; }
		} else {
			let first = (minimum - position) / delta;
			let last = (maximum - position) / delta;
			low = low.max(first.min(last));
			high = high.min(first.max(last));
			if high - low <= 1e-9 { return false; }
		}
	}
	true
}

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

// One entry covers several pages for a template's own objects (the same layout or master element under every slide that uses it) and for a
// `repeated` finding. Entries join only when the code, severity, evidence, message, element IDs and scopes are all the same; the entry keeps
// the first page as `page_index` and `slide_id`, with its bounds, and lists every page in `affected_page_indices` and `affected_slide_ids`.
fn push(report: &mut PreflightReport, page: usize, slide: &str, objects: &[&Object<'_>], code: &str, severity: &str, evidence: &str, message: &str, suggestions: &[&str], repeated: bool) -> Result<()> {
	let inherited = !objects.is_empty() && objects.iter().all(|object| object.scope != "slide");
	if inherited && !report.include_inherited { return Ok(()); }
	let template = inherited && matches!(code, "SMALL_TEXT" | "FONT_FALLBACK" | "SHAPE_APPROXIMATION");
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
	if report.findings.len() >= 256 { return Err(Error::Limit("visual preflight exceeds 256 findings; select fewer pages or resolve reported density".into())); }
	let bounds = objects.iter().map(|object| object.bounds).reduce(|first, next| first.union(next)).unwrap_or(Rect::ZERO);
	let part_ids: BTreeSet<&str> = objects.iter().filter(|object| object.scope == "slide").map(|object| object.owner.unwrap_or(object.id)).filter(|owner| report.page_parts.contains(*owner)).collect();
	report.findings.push(Finding { code: code.into(), severity: severity.into(), evidence: evidence.into(), page_index: page, slide_id: slide.into(),
		affected_page_indices: vec![page], affected_slide_ids: vec![slide.into()],
		element_ids: objects.iter().map(|object| object.id.into()).collect(), part_ids: part_ids.into_iter().map(String::from).collect(), scopes: objects.iter().map(|object| object.scope.clone()).collect(), bounds: bounds.into(),
		message: message.into(), suggestions: suggestions.iter().map(|suggestion| (*suggestion).into()).collect() });
	Ok(())
}

fn container_findings(report: &mut PreflightReport, page: usize, slide: &str, objects: &[Object<'_>]) -> Result<()> {
	for object in objects.iter().filter(|object| object.own_text_padding.is_some_and(|padding| padding < 8.0)) {
		push_finding(report, page, slide, &[object], "CONTAINER_PADDING", "warning", "heuristic",
			"A text-bearing card declares less than 8 slide pixels of inner padding; inspect actual content and intended alignment",
			&["Set format.padding or use set_text_padding without reducing font size", "Use at least 16px for normal cards and preview the resulting text fit"])?;
	}
	for (index, object) in objects.iter().enumerate().filter(|(_, object)| object.container_item) {
		let nearest = objects[..index].iter().filter(|container| container.container.is_some() && container.scope == object.scope).filter_map(|container| {
			let transform = container.transform.inverse() * object.transform;
			let frame = object.frame;
			let corners = [(frame.x0, frame.y0), (frame.x1, frame.y0), (frame.x1, frame.y1), (frame.x0, frame.y1)].map(|point| transform * Point::from(point));
			let local = corners.iter().skip(1).fold(Rect::from_points(corners[0], corners[0]), |bounds, point| bounds.union_pt(*point));
			if local.x0 < -0.5 || local.y0 < -0.5 || local.x1 > container.frame.x1 + 0.5 || local.y1 > container.frame.y1 + 0.5 { return None; }
			Some((container, corners, local))
		}).min_by(|(left, _, _), (right, _, _)| left.bounds.area().total_cmp(&right.bounds.area()));
		let Some((container, corners, _local)) = nearest else { continue; };
		let Some(rounded) = &container.container else { continue; };
		if corners.iter().any(|point| !rounded.contains(*point)) {
			push_finding(report, page, slide, &[object, container], "CONTAINER_CORNER_OVERFLOW", "warning", "heuristic",
				"An element frame enters the rounded corners of a likely container; inspect the actual content and intended layering",
				&["Inset or shorten the accent to stay inside the rounded outline", "Move the label or use a rectangular container when a flush edge is intended", "Preview before applying a repair; frame corners are not painted-pixel evidence"])?;
		} else if object.text {
			let outline = container.transform * rounded.to_path(0.01);
			if corners.iter().any(|point| outline.segments().any(|segment| segment.nearest(container.transform * *point, 0.01).distance_sq < 64.0 - 0.01)) {
				push_finding(report, page, slide, &[object, container], "CONTAINER_PADDING", "warning", "heuristic",
					"A text frame has less than 8 slide pixels of clearance from a likely rounded container boundary",
					&["Inset the text frame without shrinking its font", "Enlarge the container or reflow the content with a preview"])?;
			}
		}
	}
	Ok(())
}

// Badges placed over pictures annotate screen positions and are intentionally irregular.
fn numbered_sequence_findings(report: &mut PreflightReport, page: usize, slide: &str, objects: &[Object<'_>]) -> Result<()> {
	let pictures: Vec<Rect> = objects.iter().filter(|object| object.picture).map(|object| object.bounds).collect();
	let badges: Vec<&Object<'_>> = objects.iter().filter(|object| object.numbered_badge && !pictures.iter().any(|picture| picture.contains(object.bounds.center()))).collect();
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
			if spread > 4.0 || offset > 1.5 {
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
	for part in document.parts.iter().filter(|part| part.slide_id == slide && crate::parts::title_band_empty(&part.spec)) {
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
		let Some((distortion, profile)) = crate::parts::aspect::excessive_distortion(&part.spec)? else { continue };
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
			"GRAPH_EDGE_LABEL_WRAPPED" => &["Move the two nodes apart until the label fits on one line beside the route", "Or shorten the label, or set label_placement on the edge"],
			_ => &["Widen the node or shorten its label"],
		};
		let evidence: Vec<&Object<'_>> = finding.element_ids.iter().filter_map(|id| objects.iter().find(|object| object.scope == "slide" && object.id == id.as_str())).collect();
		if evidence.is_empty() { continue; }
		push_finding(report, page, slide, &evidence, &finding.code, &finding.severity, "geometry", &message, suggestions)?;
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
	let document = document.document();
	let deck = &document.deck;
	let selected = options.page_indices.clone().unwrap_or_else(|| (0..deck.slides.len()).collect());
	if selected.is_empty() || selected.len() > 8 || selected.iter().any(|index| *index >= deck.slides.len()) || selected.iter().collect::<BTreeSet<_>>().len() != selected.len() {
		return Err(Error::Invalid("visual preflight requires 1-8 unique existing page indices".into()));
	}
	if !options.min_font_size.is_finite() || !(8.0..=48.0).contains(&options.min_font_size) {
		return Err(Error::Invalid("visual preflight minimum font size must be in 8..=48 pixels".into()));
	}
	let composition: Vec<crate::composition_mix::SlideParts> = deck.slides.iter().map(|slide| crate::composition_mix::SlideParts {
		id: slide.id.clone(), presets: document.parts.iter().filter(|part| part.slide_id == slide.id).map(|part| part.spec.preset.clone()).collect(),
	}).collect();
	let mut report = PreflightReport { revision: document.revision, hash: document.hash.clone(), page_indices: selected.clone(), findings: Vec::new(),
		deck_composition: crate::composition_mix::mix(&composition, document.parts.iter().filter(|part| part.stale).count()),
		checks: ["renderer_warnings", "off_slide", "text_overlap", "connector_label_interference", "connector_badge_overlap", "container_clearance", "small_text", "density"].map(String::from).to_vec(),
		limitations: ["Static renderer, not Office visual parity or semantic truth verification", "Text overlap uses transformed shaped-glyph metric bounds with alignment, padding and clipping, not exact ink intersection; warped text conservatively uses its content frame", "Connector checks exclude attached endpoint nodes and verified managed graph badge/own-edge pairs; other compact opaque numbered ellipses remain informational, not an automatic visual approval", "Generic chart parity notices and SHAPE_APPROXIMATION preview notices are summarized per page as info (include_preview_notices:false omits them); specific chart presentation limits remain individual warnings", "Container clearance infers the smallest earlier rounded rectangle in the same drawing scope; frame corners and an 8px text inset are heuristics, not clipping or ownership proof", "Density and font floors are heuristics; charts, orphan lines, contrast and full accessibility require separate review", "Unsupported renderer content fails closed; no partial all-clear report"].map(String::from).to_vec(),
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
	report.limitations.push("SLIDE_TRANSITION and SLIDE_ANIMATIONS read p:transition and p:timing from the package the document was opened from: a slide's own transition, else its layout's, else its master's. AISlide neither plays nor edits them and the preview omits them; the effect PowerPoint shows depends on its version. A transition without a visual effect is reported only when it advances the slide by itself or has a sound action (starts or stops a sound). include_inherited:false omits the ones a layout or master sets. Documents without an imported package report nothing.".into());
	for page in selected {
		let slide = &deck.slides[page];
		if crate::guided::is_guided_slide(deck, slide) {
			if let Some(headline) = crate::guided::headline_text(slide) {
				let expected = crate::guided::expected_slide_title(headline);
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
		let rendered = crate::render::render_with_effect_policy(deck, page, false, 1.0, crate::render::EffectPolicy::Preflight)?;
		let text_bounds: std::collections::BTreeMap<_, _> = rendered.text.iter()
			.map(|span| ((span.scope.as_str(), span.element_id.as_str()), span.occupied_bounds())).collect();
		for object in &mut objects {
			if let Some(bounds) = text_bounds.get(&(object.scope.as_str(), object.id)) {
				object.text_bounds = bounds.map_or(Rect::ZERO, |bounds| object.transform.transform_rect_bbox(bounds));
			}
		}
		let mut chart_notices: Vec<&Object<'_>> = Vec::new();
		let mut shape_notices: Vec<(&Object<'_>, String)> = Vec::new();
		let mut font_notices: Vec<(&Object<'_>, String)> = Vec::new();
		for warning in rendered.warnings.into_iter().chain(projection_warnings.iter().filter(|warning| warning.page_index == page).cloned()) {
			let object = if warning.code == "NATIVE_OBJECT_NOT_PREVIEWED" { None } else {
				objects.iter().rev().find(|object| warning.scope.as_deref().is_none_or(|scope| scope == object.scope)
					&& (warning.element_id == object.id || warning.element_id.starts_with(&format!("{}[", object.id))))
			};
			let generic_chart_notice = (warning.code == "CHART_PREVIEW" && warning.message.starts_with("Plotters chart layout; axis/legend placement is not Office parity"))
				|| (warning.code == "CHART_PRESENTATION" && warning.message.starts_with("AISlide bounded chart projection; not Office visual parity"));
			if generic_chart_notice {
				if let Some(object) = object {
					if !chart_notices.iter().any(|previous| std::ptr::eq(*previous, object)) { chart_notices.push(object); }
					continue;
				}
			}
			if warning.code == crate::render::SHAPE_APPROXIMATION {
				if let Some(object) = object {
					if !shape_notices.iter().any(|(previous, _)| std::ptr::eq(*previous, object)) { shape_notices.push((object, crate::render::approximated_preset(&warning.message).to_owned())); }
					continue;
				}
			}
			if warning.code == crate::render::THEME_FONT_UNSET {
				if let Some(object) = object {
					if !font_notices.iter().any(|(previous, _)| std::ptr::eq(*previous, object)) { font_notices.push((object, warning.message)); }
					continue;
				}
			}
			let evidence = object.into_iter().collect::<Vec<_>>();
			let severity = if matches!(warning.code.as_str(), "TEXT_OVERFLOW" | "MISSING_GLYPHS") { "error" } else { "warning" };
			let suggestions: &[&str] = match warning.code.as_str() {
				"EFFECT_APPROXIMATION" => &["Review the reported effect budget and preview scale", "Reduce effects only with author approval or compare the unchanged native PPTX in Office"],
				"TEXT_OVERFLOW" => &["Enlarge or reflow the text frame", "Shorten or split content only with author approval"],
				"MISSING_GLYPHS" | "FONT_FALLBACK" => &["Select an available font or explicitly supply a licensed document font"],
				"IMAGE_ASPECT_DISTORTED" => &["Use contain or cover when placing the image", "Preserve the cropped source aspect ratio or confirm intentional stretching"],
				_ => &["Inspect the preview and compare in Office when visual parity matters"],
			};
			push_finding(&mut report, page, &slide.id, &evidence, &warning.code, severity, "renderer", &warning.message, suggestions)?;
			if object.is_none() && !warning.element_id.is_empty() {
				if let Some(finding) = report.findings.last_mut() { finding.element_ids.push(warning.element_id); }
			}
		}
		if !chart_notices.is_empty() && options.include_preview_notices {
			push_finding(&mut report, page, &slide.id, &chart_notices, "CHART_PREVIEW", "info", "renderer",
				&format!("{} chart preview(s) use bounded rendering; axis and legend placement are not Office visual parity (exported PPTX retains editable native OOXML charts; do not replace with hand-drawn shapes)", chart_notices.len()),
				&["Keep native editable charts; do not replace them with hand-drawn shapes because of preview approximation", "Compare the listed charts in Office when visual parity matters", "Review specific chart warnings separately"])?;
		}
		// Slide-owned shapes and template-owned ones are separate findings, so that include_inherited:false omits only the template's.
		for inherited in [false, true].into_iter().filter(|_| options.include_preview_notices) {
			let group: Vec<&(&Object<'_>, String)> = shape_notices.iter().filter(|(object, _)| (object.scope != "slide") == inherited).collect();
			if group.is_empty() { continue; }
			let shapes: Vec<&Object<'_>> = group.iter().map(|(object, _)| *object).collect();
			let presets: BTreeSet<&str> = group.iter().map(|(_, preset)| preset.as_str()).collect();
			push_finding(&mut report, page, &slide.id, &shapes, crate::render::SHAPE_APPROXIMATION, "info", "renderer", &crate::render::shape_approximation_summary(shapes.len(), &presets),
				&["Keep the preset shapes; the preview only approximates their geometry and the exported PPTX keeps the preset", "Compare the listed shapes in Office when exact geometry matters"])?;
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
		container_findings(&mut report, page, &slide.id, &objects)?;
		numbered_sequence_findings(&mut report, page, &slide.id, &objects)?;
		part_aspect_findings(&mut report, document, page, &slide.id, &objects)?;
		part_title_band_findings(&mut report, document, page, &slide.id, &objects)?;
		interactive_lab_frame_findings(&mut report, document, page, &slide.id, &objects)?;
		diagram_label_findings(&mut report, document, page, &slide.id, &objects)?;
		if let Some(references) = &document.references {
			let managed: BTreeSet<_> = references.elements.iter().filter(|owned| owned.slide_id == slide.id).map(|owned| owned.id.as_str()).collect();
			for object in objects.iter().filter(|object| object.scope == "slide" && managed.contains(object.id)) {
				for other in objects.iter().filter(|other| !(other.scope == "slide" && managed.contains(other.id))) {
					if !other.text && other.characters == 0 && other.bounds.width() >= f64::from(deck.width) && other.bounds.height() >= f64::from(deck.height) { continue; }
					let overlap = object.bounds.intersect(other.bounds);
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
			if object.characters > 0 && object.font_size.is_some_and(|size| size + 0.01 < options.min_font_size) {
				match fixed_part(object) {
					Some(part) => push_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "info", "heuristic",
						&format!("Part {} ({}) draws this text at a fixed {:.0}px, below the requested {}px floor; its preset does not let you change the size", part.element_id, part.spec.preset, object.font_size.unwrap_or_default(), options.min_font_size),
						&["Choose a preset whose typography meets the floor, or accept the preset's fixed sizes", "Split the content across slides"])?,
					None => if let Some(role) = guided_annotation(object) {
						// The same sentence about `source` or `page` on every guided slide is one finding for all the selected pages (issue 146).
						push_repeated_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "info", "heuristic",
							&format!("Guided creation draws this {role} at a fixed {:.0}px, below the requested {}px floor; the guided input does not resize it and the body floor does not cover citations and page numbers", object.font_size.unwrap_or_default(), options.min_font_size),
							&["Keep the fixed size, or raise this element's font size yourself; it is then checked against the floor like any other text", "Keep citations short instead of shrinking them"])?;
					} else if let Some((message, suggestions)) = node_text.get(object.id).filter(|_| object.scope == "slide")
						.and_then(|node| node_small_text(node, object.font_size.unwrap_or_default(), options.min_font_size)) {
						push_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "warning", "heuristic", &message, &suggestions.iter().map(String::as_str).collect::<Vec<_>>())?;
					} else if let Some((message, suggestions)) = annotation_text.get(object.id).filter(|_| object.scope == "slide")
						.and_then(|(part_id, annotation)| annotation.small_text(part_id, object.font_size.unwrap_or_default(), options.min_font_size)) {
						push_finding(&mut report, page, &slide.id, &[object], "SMALL_TEXT", "warning", "heuristic", &message, &suggestions.iter().map(String::as_str).collect::<Vec<_>>())?;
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
					connector.route.windows(2).any(|segment| crosses_frame(inverse * segment[0], inverse * segment[1], object.text_frame))
				};
				if crosses {
					if object.numbered_badge && index > connector_index && object.scope == connector.scope && route_crosses_badge_center(object, connector) {
						if object.scope == "slide" && known_badges.contains(&(object.id.into(), connector.id.into())) { continue; }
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
	Ok(report)
}