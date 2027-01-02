use crate::{design::{Design, SlideLayout}, model::{Deck, Element, Slide}, native::{A, P, NativeDeck, NativePart, child, is_shape, properties, relations_path}, native_design::Topology, package::Package, pptx::parse, Error, Result};
use crate::{native_text::Way, table_origins::{Origins, Places, table_cells}, xml_meaning::{is_default_table_cell_body_pr, is_ppt_table_id_ext, meaning}};
use roxmltree::Node;
use std::{collections::{BTreeMap, BTreeSet}, ops::Range};

type Edits = Vec<(Range<usize>, String)>;

struct PartResources<'a> {
    mapping: BTreeMap<String, String>,
    hyperlinks: BTreeMap<String, String>,
    /// The elements of the managed parts, and whether the XML of the part still says what AISlide wrote (`parts::state::native_parts`). It holds
    /// nothing that the model does not know then, so a part that is drawn again gets its text and its coordinate space written anew.
    managed: BTreeMap<String, bool>,
    /// The IDs of all that stands in such a part whose XML is still what AISlide wrote. It keeps its ID when it is drawn again, also in another form.
    drawn: BTreeSet<String>,
    /// For the texts that take a part of their style from the layout and the master, `None` in the masters of the notes and the handouts, which have
    /// neither above them.
    texts: Option<crate::native_text::Surroundings<'a>>,
}

impl PartResources<'_> {
    fn own(&self, id: &str) -> bool { self.managed.get(id) == Some(&true) }

    fn reading(&self) -> crate::reading::Reading {
        use crate::reading::Reading::{First, Second};
        if self.texts.as_ref().is_some_and(|around| around.styled) { Second } else { First }
    }
}

/// How the texts of a part are written, for `patch_part_with`: whether the deck has what they inherit, the text styles that were read for
/// them, whether their parents are others than in the file or were edited, the elements that give the placeholders of the part their style, and
/// the pixels of the page.
#[derive(Clone, Copy)]
struct PartTexts<'a> { reading: crate::reading::Reading, styles: &'a crate::text_styles::TextStyles, moved: bool, templates: &'a [Element], page: (u32, u32) }

fn equal(left: &impl serde::Serialize, right: &impl serde::Serialize) -> Result<bool> { Ok(crate::canonical::bytes(left)? == crate::canonical::bytes(right)?) }

pub(crate) fn check_duplicate(document: &crate::document::Document, slide_id: &str, element: &Element) -> Result<()> {
    let Some(origin) = &document.origin else { return Ok(()) };
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("origin base64".into()))?;
    let package = Package::open(crate::native::save(bytes, crate::reading::Reading::of(origin), &document.deck, &document.parts)?)?;
    let native = crate::native::read(&package)?;
    let binding = document.deck.slides.iter().position(|slide| slide.id == slide_id).and_then(|index| native.slides.get(index))
        .or_else(|| native.slides.iter().find(|part| part.id == slide_id)).ok_or_else(|| Error::Unsupported("native individual copy source cannot be verified".into()))?;
    let fallback = crate::design::Theme::default();
    let theme = document.deck.slides.iter().find(|slide| slide.id == slide_id).and_then(|slide| crate::design::slide_theme(slide, document.deck.design.as_ref())).unwrap_or(&fallback);
    let check = || check_copy_element(&package, binding, element, theme, (9525.0, 9525.0), true);
    check().or_else(|error| {
        // The lists and the shapes of a document of an earlier version have the measures of that one.
        if crate::reading::Reading::of(origin) == crate::reading::Reading::First { let _measures = crate::rich_text::Earlier::begin(); return check().map_err(|_| error); }
        // The deck has the look of a shape that PowerPoint made, and a copy of it states that look.
        let xml = parse(package.text(&binding.path)?)?;
        let numeric = binding.nodes.get(element.bounds().0).map(String::as_str);
        let node = xml.descendants().find(|node| is_shape(*node) && numeric.is_some() && properties(*node).and_then(|node| node.attribute("id")) == numeric);
        let ids = binding.nodes.iter().map(|(id, numeric)| (numeric.clone(), id.clone())).collect();
        if node.is_some_and(|node| whole(node, element, binding, "").is_ok() && crate::native::understood(&package, &binding.path, node, &ids, theme)) { Ok(()) } else { Err(error) }
    })
}

/// Where the file has the place and the size of an object, if it states them, and the four numbers.
fn stated_frame(node: Node<'_, '_>) -> Option<([roxmltree::NodeId; 2], [i64; 4])> {
    let frame = crate::native::transform(node)?;
    let (place, size) = (child(frame, A, "off")?, child(frame, A, "ext")?);
    let number = |node: Node<'_, '_>, name: &str| node.attribute(name)?.parse().ok();
    Some(([place.id(), size.id()], [number(place, "x")?, number(place, "y")?, number(size, "cx")?, number(size, "cy")?]))
}

/// With `settings` the copy gets what the slide keeps beside its elements (`review::copy_settings`), and nothing of that is lost.
pub(crate) fn check_copy_element(package: &Package, binding: &NativePart, element: &Element, theme: &crate::design::Theme, scale: (f64, f64), settings: bool) -> Result<()> {
    let numeric = binding.nodes.get(element.bounds().0).ok_or_else(|| Error::Unsupported("native individual copy identity cannot be verified".into()))?;
    let xml = package.text(&binding.path)?; let parsed = parse(xml)?;
    let node = parsed.descendants().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric)).ok_or_else(|| Error::Invalid("native element missing".into()))?;
    whole(node, element, binding, if settings { "A copy of the group would lack it, so duplicate its slide instead" } else { "A copy of the group would lack it" })?;
    let ids = binding.nodes.iter().map(|(id, numeric)| Ok((id.as_str(), numeric.parse::<usize>().map_err(|_| Error::Invalid("native shape identity".into()))?))).collect::<Result<BTreeMap<_, _>>>()?;
    let _s = crate::native::enter_part_color_map(package, &binding.path);
    if crate::design::ColorMap::scoped().is_err() && node.descendants().any(|n| n.has_tag_name((A, "schemeClr"))) { return Err(Error::Unsupported("native color map hierarchy".into())); }
    let generated = scaled_element(&as_written(element, node), &ids, theme, scale)?;
    // A text that follows its layout may leave its place to it, and there is nothing in the file then that a copy could lose.
    let placed = !matches!(element, Element::Text { format, .. } if format.inherit_layout) || child(node, P, "spPr").is_none_or(|place| place.children().any(|child| child.is_element()));
    fn copy_value(node: Node<'_, '_>, placed: bool, settings: bool, apart: &[roxmltree::NodeId]) -> serde_json::Value {
        let kept = settings && node.has_tag_name((P, "cNvPr"));
        let attributes: BTreeMap<_, _> = node.attributes().filter(|attribute| !(kept && crate::review::is_setting(node, attribute.name()))).map(|attribute| (format!("{}:{}", attribute.namespace().unwrap_or(""), attribute.name()), if attribute.namespace() == Some(crate::native::R) { "resource" } else if node.has_tag_name((A, "schemeClr")) && attribute.namespace().is_none() && attribute.name() == "val" { crate::design::color_slot(attribute.value()) } else { attribute.value() })).collect();
        let children: Vec<_> = node.children().filter_map(|node| {
            if node.is_element() { ((placed || !node.has_tag_name((P, "spPr"))) && !(kept && crate::review::are_settings(node)) && !apart.contains(&node.id())).then(|| copy_value(node, placed, settings, apart)) }
            else if node.is_text() && !node.text().unwrap_or("").trim().is_empty() { Some(serde_json::json!(node.text())) }
            else { None }
        }).collect();
        serde_json::json!({"namespace":node.tag_name().namespace(),"name":node.tag_name().name(),"attributes":attributes,"children":children})
    }
    let copy = parse(&generated)?;
    // An object at the edge of the page is one unit over it in the file where its place and its size are both rounded up. Reading takes that off the size
    // (`native::normalize_native_frame`), so its copy is that much smaller, which nobody can see.
    let frames = [node, copy.root_element()].map(stated_frame);
    let same = matches!(&frames, [Some((_, was)), Some((_, now))] if was.iter().zip(now).all(|(was, now)| was.abs_diff(*now) <= 1));
    let [was, now] = frames.map(|frame| frame.filter(|_| same).map_or(Vec::new(), |(nodes, _)| nodes.to_vec()));
    if copy_value(node, placed, settings, &was) != copy_value(copy.root_element(), placed, settings, &now) { return Err(Error::Unsupported("native object has formatting not represented by an individual copy; duplicate its slide instead".into())); }
    for descendant in crate::model::element_list(std::slice::from_ref(element)) {
        if let Element::Text { id, format, .. } | Element::Shape { id, format, .. } = descendant {
            let numeric = binding.nodes.get(id).ok_or_else(|| Error::Invalid("native text identity missing".into()))?;
            let text_node = node.descendants().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric)).ok_or_else(|| Error::Invalid("native text missing".into()))?;
            for link in text_node.descendants().filter(|node| node.has_tag_name((A, "hlinkClick"))) {
                let relation = link.attribute((crate::native::R, "id")).ok_or_else(|| Error::Unsupported("native hyperlink identity missing".into()))?;
                let relationships = parse(package.text(&relations_path(&binding.path))?)?;
                let targets: Vec<_> = relationships.root_element().children().filter(|node| node.has_tag_name((crate::native::REL, "Relationship")) && node.attribute("Id") == Some(relation)).collect();
                if targets.len() != 1 || targets[0].attribute("TargetMode") != Some("External") || targets[0].attribute("Type") != Some(format!("{}/hyperlink", crate::native::R).as_str()) || targets[0].attribute("Target") != format.hyperlink.as_deref() {
                    return Err(Error::Unsupported("native text has hyperlink destinations not represented by an individual copy".into()));
                }
            }
        }
        if let Element::Chart { id, kind, categories, series, options, .. } = descendant {
            if !chart_is_representable(package, binding, id, *kind, categories, series, options)? { return Err(Error::Unsupported("native chart or workbook has content not represented by an individual copy; duplicate its slide instead".into())); }
        }
    }
    Ok(())
}

/// `loose` leaves out what PowerPoint has given the words of a cell and the model does not have, such as a link or the mark of a Japanese keyboard, and takes the
/// pieces of a run together that PowerPoint has made of it. A changed color of the theme is there what it is in the model, six digits.
fn normalized_table_xml_value(node: Node<'_, '_>, _parent_tag: &str, in_table_cell: bool, loose: bool) -> serde_json::Value {
    let tag = node.tag_name().name();
    let in_cell = in_table_cell || node.has_tag_name((A, "tc"));
    let characters = loose && node.has_tag_name((A, "rPr"));
    let font = loose && ["latin", "ea", "cs"].contains(&tag);
    if in_cell && is_default_table_cell_body_pr(node) {
        return serde_json::json!({"namespace":node.tag_name().namespace(),"name":"bodyPr","attributes":{},"children":[]});
    }
    let attributes: BTreeMap<_, _> = node.attributes().filter(|attribute| {
        !(node.has_tag_name((A, "rPr")) && attribute.namespace().is_none() && matches!(attribute.name(), "err" | "altLang"))
            && !(characters && !["lang", "sz", "b", "i", "u", "baseline"].contains(&attribute.name())) && !(font && attribute.name() != "typeface")
    }).map(|attribute| {
        let value = if node.has_tag_name((A, "schemeClr")) && attribute.namespace().is_none() && attribute.name() == "val" {
            crate::design::color_slot(attribute.value())
        } else {
            attribute.value()
        };
        (format!("{}:{}", attribute.namespace().unwrap_or(""), attribute.name()), value)
    }).collect();
    let mut children: Vec<_> = node.children().filter_map(|child| {
        if child.is_element() {
            if characters && !["solidFill", "highlight", "latin", "ea", "cs"].contains(&child.tag_name().name()) || loose && child.has_tag_name((A, "endParaRPr")) { return None; }
            if loose && crate::native_color::is_changed(child) {
                if let Some((paint, _)) = crate::native_color::changed(node).filter(|(paint, _)| paint.alpha == 1.0) { return Some(serde_json::json!({"namespace":A,"name":"srgbClr","attributes":{":val":paint.value()},"children":[]})); }
            }
            if child.has_tag_name((A, "extLst")) && matches!(tag, "tr" | "gridCol") {
                let remaining: Vec<_> = child.children().filter(|c| c.is_element() && !is_ppt_table_id_ext(*c, tag))
                    .map(|c| normalized_table_xml_value(c, "extLst", in_cell, loose)).collect();
                if remaining.is_empty() { return None; }
                return Some(serde_json::json!({"namespace":child.tag_name().namespace(),"name":"extLst","attributes":{},"children":remaining}));
            }
            Some(normalized_table_xml_value(child, tag, in_cell, loose))
        } else if child.is_text() && (loose && tag == "t" || !child.text().unwrap_or("").trim().is_empty()) {
            Some(serde_json::json!(child.text()))
        } else {
            None
        }
    }).collect();
    if loose && node.has_tag_name((A, "p")) {
        let run = |part: &serde_json::Value| part["name"] == "r" && part["children"].as_array().is_some_and(|children| children.len() == 2);
        let words = |run: &serde_json::Value| run.pointer("/children/1/children/0").and_then(|text| text.as_str()).unwrap_or_default().to_owned();
        let mut whole: Vec<serde_json::Value> = Vec::new();
        for part in children {
            match whole.last_mut().filter(|last| run(last) && run(&part) && last.pointer("/children/0") == part.pointer("/children/0")) {
                Some(last) => { let text = words(last) + &words(&part); last["children"][1]["children"] = serde_json::json!([text]); }
                None => whole.push(part),
            }
        }
        children = whole;
    }
    serde_json::json!({"namespace":node.tag_name().namespace(),"name":tag,"attributes":attributes,"children":children})
}

fn first_xml_diff_path(actual: &serde_json::Value, expected: &serde_json::Value, path: &str) -> Option<String> {
    if actual == expected { return None; }
    let (Some(a_obj), Some(e_obj)) = (actual.as_object(), expected.as_object()) else {
        return Some(path.to_owned());
    };
    if a_obj.get("name") != e_obj.get("name") || a_obj.get("namespace") != e_obj.get("namespace") || a_obj.get("attributes") != e_obj.get("attributes") {
        return Some(path.to_owned());
    }
    let (Some(a_children), Some(e_children)) = (a_obj.get("children").and_then(|v| v.as_array()), e_obj.get("children").and_then(|v| v.as_array())) else {
        return Some(path.to_owned());
    };
    let mut tag_counts: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, (ac, ec)) in a_children.iter().zip(e_children.iter()).enumerate() {
        let child_name = ac.get("name").and_then(|v| v.as_str()).unwrap_or("#text");
        let count = tag_counts.entry(child_name.to_owned()).or_insert(0);
        *count += 1;
        let child_path = if child_name == "#text" {
            format!("{path}/text()[{}]", idx + 1)
        } else {
            format!("{path}/a:{child_name}[{count}]")
        };
        if let Some(diff) = first_xml_diff_path(ac, ec, &child_path) {
            return Some(diff);
        }
    }
    if a_children.len() != e_children.len() {
        let extra = if a_children.len() > e_children.len() { &a_children[e_children.len()] } else { &e_children[a_children.len()] };
        let child_name = extra.get("name").and_then(|v| v.as_str()).unwrap_or("#text");
        let count = tag_counts.entry(child_name.to_owned()).or_insert(0);
        *count += 1;
        return Some(if child_name == "#text" { format!("{path}/text()") } else { format!("{path}/a:{child_name}[{count}]") });
    }
    Some(path.to_owned())
}

/// Match preserved rows or columns in order when only insertions or only deletions occurred.
/// Returns a mapping from each new index to `Some(old_index)` for preserved entries or `None` for newly inserted entries.
///
/// The deck records the resulting grid, not the index an edit named, so entries are recognized by cell text and
/// cell style alone (track sizes are not compared), each at its earliest candidate. Within a run of identical
/// entries the leading ones therefore count as preserved: removing either of two identical adjacent rows deletes
/// the second `a:tr`, and inserting a copy beside its twin adds the new `a:tr` after the run. The written table is
/// the same either way, since only a table comes here of which the file says no more than the model has. What the choice
/// decides is which PowerPoint `a16:rowId` / `a16:colId` stays, because those extensions travel with the preserved
/// `a:tr` / `a:gridCol`. An old entry is matched at most once and in order, so
/// a kept ID is never repeated, reordered or attached to an entry with other content, and inserted entries are
/// written without an ID, like every row and column of a table AISlide generates.
fn match_axis_entries<T: PartialEq>(old: &[T], new: &[T]) -> Option<Vec<Option<usize>>> {
    if new.len() < old.len() {
        // Pure deletion: every entry in `new` must match an entry in `old` in order.
        let mut mapping = Vec::with_capacity(new.len());
        let mut cursor = 0;
        for item in new {
            let found = (cursor..old.len()).find(|&i| old[i] == *item)?;
            mapping.push(Some(found));
            cursor = found + 1;
        }
        Some(mapping)
    } else if new.len() > old.len() {
        // Pure insertion: every entry in `old` must match an entry in `new` in order.
        let mut mapping = vec![None; new.len()];
        let mut cursor = 0;
        for (old_idx, item) in old.iter().enumerate() {
            let found = (cursor..new.len()).find(|&i| new[i] == *item)?;
            mapping[found] = Some(old_idx);
            cursor = found + 1;
        }
        Some(mapping)
    } else {
        None
    }
}

/// Whether an edited table says the same as the one that AISlide makes, but for the numbers that PowerPoint gives rows and columns and for the way in
/// which it writes an empty cell. `loose` is that of `normalized_table_xml_value`.
fn says_the_same(xml: &str, table: Node<'_, '_>, edits: &Edits, generated_table: Node<'_, '_>, loose: bool) -> bool {
    let Ok(edited_table) = edited_fragment(xml, table, edits.clone()) else { return false; };
    let mut ns_decls = String::new();
    let mut seen_ns = BTreeSet::new();
    for ns in table.namespaces() {
        if ns.name() == Some("xml") { continue; }
        let key = ns.name().unwrap_or("");
        if seen_ns.insert(key) {
            if key.is_empty() {
                ns_decls.push_str(&format!(" xmlns=\"{}\"", quick_xml::escape::escape(ns.uri())));
            } else {
                ns_decls.push_str(&format!(" xmlns:{key}=\"{}\"", quick_xml::escape::escape(ns.uri())));
            }
        }
    }
    let wrapped = format!("<root{ns_decls}>{edited_table}</root>");
    let Ok(candidate_doc) = parse(&wrapped) else { return false; };
    let Some(candidate_table) = candidate_doc.root_element().children().find(|n| n.is_element()) else { return false; };
    normalized_table_xml_value(candidate_table, "graphicData", false, loose) == normalized_table_xml_value(generated_table, "graphicData", false, loose)
}

#[allow(clippy::too_many_arguments)]
fn try_local_table_axis_edit<'a>(
    xml: &str,
    table: Node<'a, 'a>,
    expected: Node<'a, 'a>,
    generated: &str,
    generated_table: Node<'a, 'a>,
    rows: &[Vec<String>],
    next_rows: &[Vec<String>],
    format: &crate::table_format::TableFormat,
    next_format: &crate::table_format::TableFormat,
    theme: &crate::design::Theme,
    edits: &mut Edits,
) -> Result<bool> {
    if !format.merges.is_empty() || !next_format.merges.is_empty() { return Ok(false); }
    let old_r_count = rows.len();
    let new_r_count = next_rows.len();
    let old_c_count = rows[0].len();
    let new_c_count = next_rows[0].len();
    let row_change = old_r_count != new_r_count;
    let col_change = old_c_count != new_c_count;
    if row_change == col_change { return Ok(false); }

    let actual_trs: Vec<_> = table.children().filter(|n| n.has_tag_name((A, "tr"))).collect();
    let expected_trs: Vec<_> = expected.children().filter(|n| n.has_tag_name((A, "tr"))).collect();
    let gen_trs: Vec<_> = generated_table.children().filter(|n| n.has_tag_name((A, "tr"))).collect();
    if actual_trs.len() != old_r_count || expected_trs.len() != old_r_count || gen_trs.len() != new_r_count { return Ok(false); }

    let Some(tbl_grid) = child(table, A, "tblGrid") else { return Ok(false); };
    let actual_cols: Vec<_> = tbl_grid.children().filter(|n| n.has_tag_name((A, "gridCol"))).collect();
    let Some(gen_grid) = child(generated_table, A, "tblGrid") else { return Ok(false); };
    let gen_cols: Vec<_> = gen_grid.children().filter(|n| n.has_tag_name((A, "gridCol"))).collect();
    if actual_cols.len() != old_c_count || gen_cols.len() != new_c_count { return Ok(false); }

    let mut local_edits: Edits = Vec::new();

    if row_change {
        // Check column widths match if changed.
        for (old_col, gen_col) in actual_cols.iter().zip(gen_cols.iter()) {
            if let Some(w) = gen_col.attribute("w") {
                if old_col.attribute("w") != Some(w) { set_attribute(xml, *old_col, "w", w, &mut local_edits)?; }
            }
        }
        let row_sig = |r_list: &[Vec<String>], fmt: &crate::table_format::TableFormat| -> Vec<Vec<(String, crate::table_format::CellStyle)>> {
            (0..r_list.len()).map(|r| (0..old_c_count).map(|c| (r_list[r][c].clone(), fmt.cell_style(r, c))).collect()).collect()
        };
        let Some(mapping) = match_axis_entries(&row_sig(rows, format), &row_sig(next_rows, next_format)) else { return Ok(false); };
        let preserved_old: BTreeSet<usize> = mapping.iter().filter_map(|m| *m).collect();
        // Verify preserved rows that shifted index don't silently change default row fill/color unless safely updatable.
        for (new_r, entry) in mapping.iter().enumerate() {
            let Some(old_r) = *entry else { continue; };
            let old_tr = actual_trs[old_r];
            let exp_tr = expected_trs[old_r];
            let gen_tr = gen_trs[new_r];
            if let Some(h) = gen_tr.attribute("h") {
                if old_tr.attribute("h") != Some(h) { set_attribute(xml, old_tr, "h", h, &mut local_edits)?; }
            }
            if old_r != new_r {
                let old_tcs: Vec<_> = old_tr.children().filter(|n| n.has_tag_name((A, "tc"))).collect();
                let exp_tcs: Vec<_> = exp_tr.children().filter(|n| n.has_tag_name((A, "tc"))).collect();
                let gen_tcs: Vec<_> = gen_tr.children().filter(|n| n.has_tag_name((A, "tc"))).collect();
                if old_tcs.len() != old_c_count || exp_tcs.len() != old_c_count || gen_tcs.len() != old_c_count { return Ok(false); }
                for c in 0..old_c_count {
                    let style = format.cell_style(old_r, c);
                    let old_fill = style.fill.as_deref().unwrap_or(crate::table_format::default_fill(old_r));
                    let new_fill = style.fill.as_deref().unwrap_or(crate::table_format::default_fill(new_r));
                    let old_fg = crate::table_format::effective_default_color(old_r, style.fill.as_deref(), Some(theme));
                    let new_fg = crate::table_format::effective_default_color(new_r, style.fill.as_deref(), Some(theme));
                    if old_fill != new_fill {
                        let Some(props) = child(old_tcs[c], A, "tcPr") else { return Ok(false); };
                        let Some(exp_props) = child(exp_tcs[c], A, "tcPr") else { return Ok(false); };
                        let Some(gen_props) = child(gen_tcs[c], A, "tcPr") else { return Ok(false); };
                        let order = ["lnL","lnR","lnT","lnB","lnTlToBr","lnBlToTr","cell3D","noFill","solidFill","gradFill","blipFill","pattFill","grpFill","headers","extLst"];
                        for name in ["noFill","solidFill","gradFill","blipFill","pattFill","grpFill"] {
                            if child(props, A, name).map(xml_value) != child(exp_props, A, name).map(xml_value) { return Ok(false); }
                        }
                        for name in ["noFill","solidFill","gradFill","blipFill","pattFill","grpFill"] {
                            merge_child(xml, props, generated, gen_props, A, name, &order, &mut local_edits)?;
                        }
                    }
                    if (old_r == 0) != (new_r == 0) || old_fg != new_fg {
                        if style.text_style.as_ref().and_then(|s| s.color.as_ref()).is_none() || (old_r == 0) != (new_r == 0) {
                            let Some(body) = child(old_tcs[c], A, "txBody") else { return Ok(false); };
                            let Some(gen_body) = child(gen_tcs[c], A, "txBody") else { return Ok(false); };
                            if body.descendants().any(|n| n.has_tag_name((A, "hlinkClick")) || n.has_tag_name((A, "hlinkMouseOver"))) { return Ok(false); }
                            crate::table_format::patch_paragraphs(xml, body, generated, gen_body, &mut local_edits)?;
                        }
                    }
                }
            }
        }
        // Delete removed rows.
        for (old_r, tr) in actual_trs.iter().enumerate() {
            if !preserved_old.contains(&old_r) {
                local_edits.push((tr.range(), String::new()));
            }
        }
        // Insert added rows in groups before the next preserved row (or at end of a:tbl).
        let mut new_i = 0;
        while new_i < new_r_count {
            if mapping[new_i].is_some() { new_i += 1; continue; }
            let mut batch = String::new();
            while new_i < new_r_count && mapping[new_i].is_none() {
                batch.push_str(&fragment(generated, gen_trs[new_i]));
                new_i += 1;
            }
            let before = mapping[new_i..].iter().find_map(|m| *m).map(|old_idx| actual_trs[old_idx]);
            insert_child(xml, table, &batch, before, &mut local_edits)?;
        }
    } else {
        // Column-only insertion or deletion.
        let col_sig = |r_list: &[Vec<String>], fmt: &crate::table_format::TableFormat, c_count: usize| -> Vec<Vec<(String, crate::table_format::CellStyle)>> {
            (0..c_count).map(|c| (0..old_r_count).map(|r| (r_list[r][c].clone(), fmt.cell_style(r, c))).collect()).collect()
        };
        let Some(mapping) = match_axis_entries(&col_sig(rows, format, old_c_count), &col_sig(next_rows, next_format, new_c_count)) else { return Ok(false); };
        let preserved_old: BTreeSet<usize> = mapping.iter().filter_map(|m| *m).collect();
        // Update row heights if changed.
        for (old_tr, gen_tr) in actual_trs.iter().zip(gen_trs.iter()) {
            if let Some(h) = gen_tr.attribute("h") {
                if old_tr.attribute("h") != Some(h) { set_attribute(xml, *old_tr, "h", h, &mut local_edits)?; }
            }
        }
        // Update preserved gridCol widths, delete removed gridCols, insert added gridCols.
        for (new_c, entry) in mapping.iter().enumerate() {
            if let Some(old_c) = *entry {
                if let Some(w) = gen_cols[new_c].attribute("w") {
                    if actual_cols[old_c].attribute("w") != Some(w) { set_attribute(xml, actual_cols[old_c], "w", w, &mut local_edits)?; }
                }
            }
        }
        for (old_c, col_node) in actual_cols.iter().enumerate() {
            if !preserved_old.contains(&old_c) { local_edits.push((col_node.range(), String::new())); }
        }
        let mut new_c = 0;
        while new_c < new_c_count {
            if mapping[new_c].is_some() { new_c += 1; continue; }
            let mut batch = String::new();
            while new_c < new_c_count && mapping[new_c].is_none() {
                batch.push_str(&fragment(generated, gen_cols[new_c]));
                new_c += 1;
            }
            let before = mapping[new_c..].iter().find_map(|m| *m).map(|old_idx| actual_cols[old_idx]);
            insert_child(xml, tbl_grid, &batch, before, &mut local_edits)?;
        }
        // For each row, delete removed cells and insert added cells (preserving existing cells and a:tr/a:extLst).
        for r in 0..old_r_count {
            let old_tcs: Vec<_> = actual_trs[r].children().filter(|n| n.has_tag_name((A, "tc"))).collect();
            let gen_tcs: Vec<_> = gen_trs[r].children().filter(|n| n.has_tag_name((A, "tc"))).collect();
            if old_tcs.len() != old_c_count || gen_tcs.len() != new_c_count { return Ok(false); }
            for (old_c, tc) in old_tcs.iter().enumerate() {
                if !preserved_old.contains(&old_c) { local_edits.push((tc.range(), String::new())); }
            }
            let tr_ext = child(actual_trs[r], A, "extLst");
            let mut new_c = 0;
            while new_c < new_c_count {
                if mapping[new_c].is_some() { new_c += 1; continue; }
                let mut batch = String::new();
                while new_c < new_c_count && mapping[new_c].is_none() {
                    batch.push_str(&fragment(generated, gen_tcs[new_c]));
                    new_c += 1;
                }
                let before = mapping[new_c..].iter().find_map(|m| *m).map(|old_idx| old_tcs[old_idx]).or(tr_ext);
                insert_child(xml, actual_trs[r], &batch, before, &mut local_edits)?;
            }
        }
    }
    // Any unhandled difference (such as `a:tblPr` or surviving-cell formatting changes)
    // falls back to whole-table replacement.
    if !says_the_same(xml, table, &local_edits, generated_table, false) { return Ok(false); }
    edits.extend(local_edits);
    Ok(true)
}

fn xml_value(node: Node<'_, '_>) -> serde_json::Value {
    xml_value_with_hyperlinks(node, false)
}

pub(crate) fn xml_value_with_hyperlinks(node: Node<'_, '_>, normalize_links: bool) -> serde_json::Value {
    let attributes: BTreeMap<_, _> = node.attributes().map(|attribute| {
        let value = if normalize_links && node.has_tag_name((A, "hlinkClick")) && attribute.namespace() == Some(crate::native::R) && attribute.name() == "id" { "hyperlink" } else if node.has_tag_name((A, "schemeClr")) && attribute.namespace().is_none() && attribute.name() == "val" { crate::design::color_slot(attribute.value()) } else { attribute.value() };
        (format!("{}:{}", attribute.namespace().unwrap_or(""), attribute.name()), value)
    }).collect();
    let children: Vec<_> = node.children().filter_map(|node| {
        if node.is_element() { Some(xml_value_with_hyperlinks(node, normalize_links)) }
        else if node.is_text() && !node.text().unwrap_or("").trim().is_empty() { Some(serde_json::json!(node.text())) }
        else { None }
    }).collect();
    serde_json::json!({"namespace":node.tag_name().namespace(),"name":node.tag_name().name(),"attributes":attributes,"children":children})
}

pub(crate) fn chart_is_representable(package: &Package, binding: &NativePart, id: &str, kind: crate::model::ChartKind, categories: &[String], series: &[crate::model::ChartSeries], options: &crate::model::ChartOptions) -> Result<bool> {
    // The regeneration guard calls this outside patch_part, so no caller scope can be assumed. Chart style parts have no color map of their own.
    let _s = crate::design::ColorMap::default().enter();
    let document = parse(package.text(&binding.path)?)?;
    let numeric = binding.nodes.get(id).ok_or_else(|| Error::Invalid("native chart identity missing".into()))?;
    let node = document.descendants().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric)).ok_or_else(|| Error::Invalid("native chart missing".into()))?;
    let namespace = if kind.is_extended() { crate::chart_extended::NS } else { crate::native::C };
    let relation = node.descendants().find(|node| node.has_tag_name((namespace, "chart"))).and_then(|node| node.attribute((crate::native::R, "id"))).ok_or_else(|| Error::Invalid("native chart relationship missing".into()))?;
    let targets = crate::pptx::relationship_targets(package, &binding.path, if kind.is_extended() { "chartEx" } else { "chart" })?;
    let path = targets.get(relation).ok_or_else(|| Error::Invalid("native chart target missing".into()))?;
    let relationships = parse(package.text(&relations_path(path))?)?;
    let entries: Vec<_> = relationships.root_element().children().filter(|node| node.is_element()).collect();
    let kinds: &[&str] = if kind.is_extended() { &["package", "chartStyle", "chartColorStyle"] } else { &["package"] };
    if !relationships.root_element().has_tag_name((crate::native::REL, "Relationships")) || relationships.root_element().attributes().len() != 0
        || entries.len() != kinds.len() || entries.iter().any(|node| !node.has_tag_name((crate::native::REL, "Relationship"))
            || node.attributes().any(|attribute| attribute.namespace().is_some() || !["Id", "Type", "Target", "TargetMode"].contains(&attribute.name()))
            || node.attribute("TargetMode").is_some_and(|mode| mode != "Internal") || node.children().any(|child| child.is_element()))
        || kinds.iter().any(|kind| entries.iter().filter(|node| node.attribute("Type") == Some(&*crate::pptx::relationship_type(kind))).count() != 1) { return Ok(false); }
    if kind.is_extended() {
        for (relation, bytes) in [("chartStyle", crate::chart_extended::style()), ("chartColorStyle", crate::chart_extended::color_style())] {
            let targets = crate::pptx::relationship_targets(package, path, relation)?;
            if targets.len() != 1 { return Ok(false); }
            let style_path = targets.values().next().ok_or_else(|| Error::Invalid("chartEx style target missing".into()))?;
            if package.part_names().contains(relations_path(style_path).as_str()) { return Ok(false); }
            let actual = parse(package.text(style_path)?)?;
            let expected = parse(std::str::from_utf8(&bytes).map_err(|_| Error::Invalid("chartEx style encoding".into()))?)?;
            if xml_value(actual.root_element()) != xml_value(expected.root_element()) { return Ok(false); }
        }
        if crate::pptx::relationship_targets(package, path, "package")?.len() != 1 { return Ok(false); }
    }
    let actual = parse(package.text(path)?)?;
    let expected = crate::charts::chart(kind, categories, series, options);
    let expected = parse(std::str::from_utf8(&expected).map_err(|_| Error::Invalid("chart XML encoding".into()))?)?;
    let resource = |_: &str| -> Result<serde_json::Value> { Ok(serde_json::json!("resource")) };
    let act_val = || crate::native::part_color_map(package, &binding.path).scope(|| meaning(actual.root_element(), &resource));
    if crate::native::try_part_color_map(package, &binding.path).is_err() && [actual.root_element(), expected.root_element()].into_iter().any(|r| r.descendants().any(|n| n.has_tag_name((A, "schemeClr")))) { return Ok(false); }
    if act_val()? != meaning(expected.root_element(), &resource)? {
        use crate::model::chart_format::{automatic_label_position, LabelPosition};
        let legacy = if kind == crate::model::ChartKind::Sunburst {
            crate::chart_extended::legacy_sunburst_chart(categories, series, options)
        } else {
            if options.data_labels.as_ref().and_then(|labels| labels.position) != Some(LabelPosition::Center) || !(automatic_label_position(kind) || series.iter().any(|entry| entry.kind.is_some_and(automatic_label_position))) { return Ok(false); }
            crate::charts::legacy_label_position_chart(kind, categories, series, options)
        };
        let legacy = parse(std::str::from_utf8(&legacy).map_err(|_| Error::Invalid("chart XML encoding".into()))?)?;
        if act_val()? != meaning(legacy.root_element(), &resource)? { return Ok(false); }
    }
    let Some(relation) = actual.descendants().find(|node| node.has_tag_name((namespace, "externalData"))).and_then(|node| node.attribute((crate::native::R, "id"))) else { return Ok(false); };
    let targets = crate::pptx::relationship_targets(package, path, "package")?;
    let Some(workbook_path) = targets.get(relation) else { return Ok(false); };
    let actual_workbook = Package::open(package.part(workbook_path)?.to_vec())?;
    let expected_workbook = Package::open(crate::charts::workbook(kind, categories, series, options)?)?;
    Ok(actual_workbook.parts() == expected_workbook.parts())
}

pub(crate) fn remap_resources(xml: String, mapping: &BTreeMap<String, String>) -> Result<String> {
    let document = parse(&xml)?; let mut edits = Vec::new();
    for node in document.descendants() { for attribute in node.attributes() {
        if attribute.namespace() == Some(crate::native::R) { if let Some(value) = mapping.get(attribute.value()) { edits.push((attribute.range_value(), quick_xml::escape::escape(value).into_owned())); } }
    } }
    String::from_utf8(apply(xml, edits)?).map_err(|_| Error::Invalid("resource XML is not UTF-8".into()))
}

pub(crate) fn encode_scheme_colors(xml: String, color_map: Result<crate::design::ColorMap>) -> Result<String> {
    if color_map.as_ref().is_ok_and(|m| *m == crate::design::ColorMap::default()) { return Ok(xml); }
    let document = parse(&xml)?; let mut edits = Vec::new();
    for attr in document.descendants().filter(|n| n.has_tag_name((A, "schemeClr"))).filter_map(|n| n.attributes().find(|a| a.namespace().is_none() && a.name() == "val")) {
        let slot = crate::design::ColorMap::default().resolve(attr.value());
        if !crate::design::COLOR_KEYS.contains(&slot) { continue; }
        let enc = match &color_map { Ok(m) => m, Err(Error::Invalid(m)) => return Err(Error::Invalid(m.clone())), Err(_) => return Err(Error::Unsupported("native color map hierarchy".into())) }.encode(slot).ok_or_else(|| Error::Unsupported("native color map cannot represent theme color slot".into()))?;
        if enc != attr.value() { edits.push((attr.range_value(), enc.into())); }
    }
    if edits.is_empty() { return Ok(xml); }
    String::from_utf8(apply(xml, edits)?).map_err(|_| Error::Invalid("resource XML is not UTF-8".into()))
}
pub(crate) fn scaled_element(element: &Element, ids: &BTreeMap<&str, usize>, theme: &crate::design::Theme, scale: (f64, f64)) -> Result<String> {
    let xml = encode_scheme_colors(crate::pptx::element_xml(element, ids[element.bounds().0], ids, theme), crate::design::ColorMap::scoped())?;
    if scale == (9525.0, 9525.0) { return Ok(xml); }
    let document = parse(&xml)?; let root = document.root_element();
    let transform = child(root, P, "xfrm").or_else(|| child(root, P, if matches!(element, Element::Group { .. }) { "grpSpPr" } else { "spPr" }).and_then(|node| child(node, A, "xfrm")));
    let mut edits = Vec::new();
    if let Some(transform) = transform {
        for (tag, horizontal, vertical) in [("off", "x", "y"), ("ext", "cx", "cy")] {
            let node = child(transform, A, tag).ok_or_else(|| Error::Invalid("generated native geometry missing".into()))?;
            for (name, factor) in [(horizontal, scale.0 / 9525.0), (vertical, scale.1 / 9525.0)] {
                let value: f64 = node.attribute(name).and_then(|value| value.parse().ok()).ok_or_else(|| Error::Invalid("generated native coordinate".into()))?;
                set_attribute(&xml, node, name, &(value * factor).round().to_string(), &mut edits)?;
            }
        }
    }
    String::from_utf8(apply(xml, edits)?).map_err(|_| Error::Invalid("native geometry XML encoding".into()))
}

pub(crate) fn resource_changes(package: &mut Package, binding: &NativePart, before: &[Element], after: &[Element], ids: &BTreeMap<&str, usize>) -> Result<BTreeMap<String, String>> {
    let old: BTreeMap<_, _> = crate::model::element_list(before).into_iter().map(|element| (element.bounds().0, element)).collect();
    let mut resources = Vec::new();
    for element in crate::model::element_list(after) {
        let previous = old.get(element.bounds().0).copied();
        let needed = match (previous, element) {
            (Some(Element::Chart { kind: old_kind, categories: old_categories, series: old_series, options: old_options, .. }), Element::Chart { kind, categories, series, options, .. }) => {
                if old_kind.is_extended() != kind.is_extended() { return Err(Error::Unsupported("native chart/chartEx conversion requires a new chart object".into())); }
                let changed = old_kind != kind || old_categories != categories || !equal(old_series, series)? || old_options != options;
                if changed && !chart_is_representable(package, binding, element.bounds().0, *old_kind, old_categories, old_series, old_options)? { return Err(Error::Unsupported("custom native chart settings or workbook changes are preserved; data/style replacement is not safely representable".into())); }
                changed
            }
            (Some(Element::Picture { base64: old_data, mime_type: old_mime, svg: old_svg, .. }), Element::Picture { base64, mime_type, svg, .. }) => old_data != base64 || old_mime != mime_type || old_svg != svg,
            (_, Element::Chart { .. } | Element::Picture { .. }) => true,
            (_, Element::Text { format, .. } | Element::Shape { format, .. }) => format.hyperlink.is_some() && previous.map(|old| equal(old, element)).transpose()?.map(|same| !same).unwrap_or(true),
            _ => false,
        };
        if needed { resources.push(element); }
    }
    if resources.is_empty() { return Ok(BTreeMap::new()); }
    let maximum = |prefix: &str| package.part_names().iter().filter_map(|name| name.strip_prefix(prefix)).filter_map(|name| name.split('.').next()?.parse::<usize>().ok()).max().unwrap_or(0);
    let mut chart_number = maximum("ppt/charts/chart").max(maximum("ppt/embeddings/chart"));
    let mut picture_number = maximum("ppt/media/image");
    if chart_number > u32::MAX as usize - 2048 || picture_number > u32::MAX as usize - 2048 { return Err(Error::Limit("native resource IDs exhausted".into())); }
    let mut parts = BTreeMap::new(); let mut types = Vec::new();
    let relationships = crate::pptx::resource_parts(&mut parts, &resources, &mut chart_number, &mut picture_number, &mut types, Some(ids), &mut crate::pptx::MediaResources::new())?;
    for (path, data) in parts {
        let data = if path.starts_with("ppt/charts/chart") && path.ends_with(".xml") { encode_scheme_colors(String::from_utf8(data).map_err(|_| Error::Invalid("chart XML encoding".into()))?, crate::design::ColorMap::scoped())?.into_bytes() } else { data };
        package.add_part(path, data)?;
    }
    let relation_path = relations_path(&binding.path);
    let xml = if package.part_names().contains(relation_path.as_str()) { package.text(&relation_path)?.to_owned() } else { format!("<Relationships xmlns=\"{}\"/>", crate::native::REL) };
    let parsed = parse(&xml)?;
    let mut taken: BTreeSet<String> = parsed.root_element().children().filter_map(|node| node.attribute("Id").map(str::to_owned)).collect();
    let mut links: BTreeMap<String, String> = parsed.root_element().children()
        .filter(|node| node.has_tag_name((crate::native::REL, "Relationship")) && node.attribute("Type") == Some(crate::pptx::relationship_type("hyperlink").as_str()) && node.attribute("TargetMode") == Some("External"))
        .filter_map(|node| Some((node.attribute("Target")?.to_owned(), node.attribute("Id")?.to_owned()))).collect();
    let mut counter = 1; let mut mapping = BTreeMap::new(); let mut extra = String::new();
    for (old_id, kind, target) in relationships {
        if kind == "hyperlink" {
            if let Some(id) = links.get(&target) { mapping.insert(old_id, id.clone()); continue; }
        }
        let id = loop { let candidate = format!("rIdAislideResource{counter}"); counter += 1; if taken.insert(candidate.clone()) { break candidate; } };
        let target = if kind == "hyperlink" { target } else { format!("/ppt/{}", target.strip_prefix("../").ok_or_else(|| Error::Invalid("generated resource target".into()))?) };
        extra.push_str(&format!("<Relationship xmlns=\"{}\" Id=\"{id}\" Type=\"{}\" Target=\"{}\"{}/>", crate::native::REL, crate::pptx::relationship_type(kind), quick_xml::escape::escape(&target), if kind == "hyperlink" { " TargetMode=\"External\"" } else { "" }));
        if kind == "hyperlink" { links.insert(target, id.clone()); }
        mapping.insert(old_id, id);
    }
    if !extra.is_empty() {
        let mut edits = Vec::new(); insert_child(&xml, parsed.root_element(), &extra, None, &mut edits)?;
        let data = apply(xml, edits)?;
        if package.part_names().contains(relation_path.as_str()) { package.replace_part(&relation_path, data)?; } else { package.add_part(relation_path, data)?; }
    }
    if !types.is_empty() {
        let xml = package.text("[Content_Types].xml")?.to_owned(); let parsed = parse(&xml)?;
        let entries = types.into_iter().map(|(path, kind)| format!("<Override xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\" PartName=\"/{path}\" ContentType=\"{}\"/>", quick_xml::escape::escape(&kind))).collect::<String>();
        let mut edits = Vec::new(); insert_child(&xml, parsed.root_element(), &entries, None, &mut edits)?; package.replace_part("[Content_Types].xml", apply(xml, edits)?)?;
    }
    Ok(mapping)
}

pub(crate) fn start_end(xml: &str, node: Node<'_, '_>) -> Result<usize> {
    let segment = &xml[node.range()];
    let mut quote = None;
    for (offset, character) in segment.char_indices() {
        if let Some(active) = quote { if character == active { quote = None; } }
        else if character == '\'' || character == '"' { quote = Some(character); }
        else if character == '>' { return Ok(node.range().start + offset); }
    }
    Err(Error::Invalid("XML start tag is incomplete".into()))
}

pub(crate) fn set_attribute(xml: &str, node: Node<'_, '_>, name: &str, value: &str, edits: &mut Edits) -> Result<()> {
    let escaped = quick_xml::escape::escape(value).into_owned();
    if let Some(attribute) = node.attributes().find(|attribute| attribute.namespace().is_none() && attribute.name() == name) { edits.push((attribute.range_value(), escaped)); }
    else {
        let end = start_end(xml, node)?;
        let position = if xml.as_bytes()[end - 1] == b'/' { end - 1 } else { end };
        edits.push((position..position, format!(" {name}=\"{escaped}\"")));
    }
    Ok(())
}

pub(crate) fn insert_child(xml: &str, node: Node<'_, '_>, fragment: &str, before: Option<Node<'_, '_>>, edits: &mut Edits) -> Result<()> {
    let end = start_end(xml, node)?;
    if xml.as_bytes()[end - 1] == b'/' {
        let qualified = &xml[node.range().start + 1..].split([' ', '\t', '\r', '\n', '/', '>']).next().ok_or_else(|| Error::Invalid("XML element name missing".into()))?;
        // An empty element has one place for all that is put into it, in the order in which it comes.
        let (range, closing) = (end - 1..end + 1, format!("</{qualified}>"));
        if let Some((_, content)) = edits.iter_mut().find(|(other, content)| *other == range && content.ends_with(&closing)) { content.insert_str(content.len() - closing.len(), fragment); }
        else { edits.push((range, format!(">{fragment}{closing}"))); }
    } else {
        let position = before.map(|node| node.range().start).unwrap_or_else(|| node.range().start + xml[node.range()].rfind("</").unwrap_or(xml[node.range()].len()));
        edits.push((position..position, fragment.into()));
    }
    Ok(())
}

pub(crate) fn fragment(xml: &str, node: Node<'_, '_>) -> String {
    let mut result = xml[node.range()].to_owned();
    let name = result[1..].split([' ', '\t', '\r', '\n', '/', '>']).next().unwrap_or("");
    let position = name.len() + 1;
    result.insert_str(position, &format!(" xmlns:p=\"{P}\" xmlns:a=\"{A}\" xmlns:r=\"{}\"", crate::native::R));
    result
}

fn merge_child(xml: &str, parent: Node<'_, '_>, generated: &str, next: Node<'_, '_>, namespace: &str, name: &str, order: &[&str], edits: &mut Edits) -> Result<()> {
    let old = child(parent, namespace, name); let new = child(next, namespace, name);
    match (old, new) {
        (Some(old), Some(new)) => edits.push((old.range(), fragment(generated, new))),
        (Some(old), None) => edits.push((old.range(), String::new())),
        (None, Some(new)) => {
            let rank = order.iter().position(|candidate| *candidate == name).unwrap_or(0);
            let before = parent.children().find(|node| node.is_element() && order.iter().position(|candidate| *candidate == node.tag_name().name()).is_some_and(|position| position > rank));
            insert_child(xml, parent, &fragment(generated, new), before, edits)?;
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn apply(xml: String, mut edits: Edits) -> Result<Vec<u8>> {
    // What is inserted at a place comes before an edit that replaces the text from there on.
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    if edits.windows(2).any(|pair| pair[0].0.end > pair[1].0.start) { return Err(Error::Conflict("overlapping native XML edits".into())); }
    let mut output = xml;
    for (range, replacement) in edits.into_iter().rev() { output.replace_range(range, &replacement); }
    parse(&output)?; Ok(output.into_bytes())
}

fn edited_fragment(xml: &str, node: Node<'_, '_>, mut edits: Edits) -> Result<String> {
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    if edits.windows(2).any(|pair| pair[0].0.end > pair[1].0.start) { return Err(Error::Conflict("overlapping native fragment edits".into())); }
    let range = node.range();
    let mut value = xml[range.clone()].to_owned();
    for (edited, replacement) in edits.into_iter().rev() {
        if edited.start < range.start || edited.end > range.end { return Err(Error::Conflict("edit outside its native container".into())); }
        value.replace_range(edited.start-range.start..edited.end-range.start, &replacement);
    }
    Ok(value)
}

fn plain_paragraphs(body: Node<'_, '_>) -> bool {
    body.children().filter(|node| node.has_tag_name((A, "p"))).all(|paragraph| {
        paragraph.children().filter(|node| node.has_tag_name((A, "r"))).count() == 1
            && paragraph.descendants().filter(|node| node.has_tag_name((A, "t"))).count() == 1
            && !paragraph.descendants().any(|node| node.has_tag_name((A, "fld")) || node.has_tag_name((A, "br")))
    })
}

fn clear_proofing_flags(paragraph: Node<'_, '_>, edits: &mut Edits) {
    for node in paragraph.descendants().filter(|node| matches!(node.tag_name().name(), "rPr" | "defRPr" | "endParaRPr")) {
        for attribute in node.attributes().filter(|attribute| attribute.namespace().is_none() && matches!(attribute.name(), "err" | "dirty")) { edits.push((attribute.range(), String::new())); }
    }
}

fn replace_text(xml: &str, body: Node<'_, '_>, text: &str, edits: &mut Edits) -> Result<()> {
    let paragraphs: Vec<_> = body.children().filter(|node| node.has_tag_name((A, "p"))).collect();
    if paragraphs.is_empty() || !plain_paragraphs(body) { return Err(Error::Unsupported("mixed-run or field text is preserved; this text change cannot be represented safely".into())); }
    let lines: Vec<_> = text.split('\n').collect();
    for (index, paragraph) in paragraphs.iter().enumerate() {
        if let Some(line) = lines.get(index) {
            let node = paragraph.descendants().find(|node| node.has_tag_name((A, "t"))).unwrap();
            edits.push((node.range(), format!("<a:t xmlns:a=\"{A}\">{}</a:t>", quick_xml::escape::escape(*line))));
            if node.text().unwrap_or("") != *line { clear_proofing_flags(*paragraph, edits); }
        } else { edits.push((paragraph.range(), String::new())); }
    }
    if lines.len() > paragraphs.len() {
        let prototype = paragraphs[paragraphs.len() - 1];
        let node = prototype.descendants().find(|node| node.has_tag_name((A, "t"))).unwrap();
        let mut added = String::new();
        for line in &lines[paragraphs.len()..] {
            let mut paragraph_edits = vec![(node.range(), format!("<a:t xmlns:a=\"{A}\">{}</a:t>", quick_xml::escape::escape(*line)))];
            clear_proofing_flags(prototype, &mut paragraph_edits);
            added.push_str(&edited_fragment(xml, prototype, paragraph_edits)?);
        }
        let position = prototype.range().end; edits.push((position..position, added));
    }
    Ok(())
}

pub(crate) fn uniform_hyperlinks(body: Node<'_, '_>, targets: &BTreeMap<String, String>) -> bool {
    let mut destination: Option<Option<&str>> = None;
    for run in body.descendants().filter(|node| node.has_tag_name((A, "r"))) {
        let link = child(run, A, "rPr").and_then(|node| child(node, A, "hlinkClick"));
        let target = if let Some(link) = link {
            let Some(id) = link.attribute((crate::native::R, "id")) else { return false; };
            let Some(target) = targets.get(id) else { return false; };
            if crate::model::validate_hyperlink(target).is_err() { return false; }
            Some(target.as_str())
        } else { None };
        if destination.is_some_and(|previous| previous != target) { return false; }
        destination = Some(target);
    }
    true
}

fn supports_style(body: Node<'_, '_>, hyperlinks: &BTreeMap<String, String>) -> bool {
    if !plain_paragraphs(body) || !uniform_hyperlinks(body, hyperlinks) { return false; }
    let allowed = ["txBody", "bodyPr", "noAutofit", "lstStyle", "lvl1pPr", "p", "pPr", "lnSpc", "spcPct", "buNone", "buChar", "buAutoNum", "r", "rPr", "defRPr", "endParaRPr", "t", "solidFill", "srgbClr", "schemeClr", "latin", "ea", "cs", "hlinkClick"];
    if body.descendants().filter(|node| node.is_element()).any(|node| !allowed.contains(&node.tag_name().name())) { return false; }
    for node in body.descendants().filter(|node| node.is_element()) {
        let attributes: &[&str] = match node.tag_name().name() {
            "bodyPr" => &["lIns", "rIns", "tIns", "bIns", "wrap", "anchor"],
            "lvl1pPr" | "pPr" => &["algn", "marL", "indent"],
            "rPr" | "defRPr" | "endParaRPr" => &["lang", "sz", "b", "i", "u", "dirty"],
            "latin" | "ea" | "cs" => &["typeface"],
            "buChar" => &["char"], "buAutoNum" => &["type"], "hlinkClick" => &["id"],
            "spcPct" | "srgbClr" | "schemeClr" => &["val"], "t" => &["space"], _ => &[],
        };
        if node.attributes().any(|attribute| !attributes.contains(&attribute.name())) { return false; }
        if node.has_tag_name((A, "buChar")) && node.attribute("char") != Some("\u{2022}") { return false; }
        if node.has_tag_name((A, "buAutoNum")) && node.attribute("type") != Some("arabicPeriod") { return false; }
    }
    let runs: Vec<_> = body.descendants().filter(|node| node.has_tag_name((A, "rPr"))).collect();
    runs.windows(2).all(|pair| {
        let left: BTreeMap<_, _> = pair[0].attributes().filter(|attr| attr.name() != "lang").map(|attr| ((attr.namespace(), attr.name()), attr.value())).collect();
        let right: BTreeMap<_, _> = pair[1].attributes().filter(|attr| attr.name() != "lang").map(|attr| ((attr.namespace(), attr.name()), attr.value())).collect();
        left == right && pair[0].children().filter(|node| node.is_element()).map(|node| xml_value_with_hyperlinks(node, true)).eq(pair[1].children().filter(|node| node.is_element()).map(|node| xml_value_with_hyperlinks(node, true)))
    })
}

fn rich_style_error(node: Node<'_, '_>, attribute: Option<&str>) -> Error {
    let prefix = if node.tag_name().namespace() == Some(P) { "p" } else { "a" };
    let location = format!("{prefix}:{}{}", node.tag_name().name(), attribute.map(|name| format!("@{name}")).unwrap_or_default());
    Error::Unsupported(format!("unrepresentable native text styles or fields are preserved; rich text edit rejected at {location}"))
}

fn validate_rich_style(body: Node<'_, '_>, hyperlinks: &BTreeMap<String, String>) -> Result<()> {
    use crate::native::R;
    // The second reading knows the changed colors of the theme as well. A text that is written anew keeps them (`kept_look`).
    let known = |node: Node<'_, '_>| matches!(node.tag_name().name(), "solidFill" | "highlight") && crate::native_color::read(node).is_some_and(|paint| paint.exact && paint.alpha == 1.0);
    for node in body.descendants().filter(|node| node.is_element() && !node.ancestors().any(known)) {
        if node != body && node.tag_name().namespace() != Some(A) { return Err(rich_style_error(node, None)); }
        let (attributes, children): (&[&str], &[&str]) = match node.tag_name().name() {
            "txBody" => (&[], &["bodyPr", "lstStyle", "p"]),
            "bodyPr" => (&["lIns", "rIns", "tIns", "bIns", "wrap", "anchor"], &["noAutofit", "normAutofit"]),
            "lstStyle" => (&[], &["defPPr", "lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr", "lvl8pPr", "lvl9pPr"]),
            "p" => (&[], &["pPr", "r", "endParaRPr"]),
            "pPr" | "lvl1pPr" | "lvl2pPr" | "lvl3pPr" | "lvl4pPr" | "lvl5pPr" | "lvl6pPr" | "lvl7pPr" | "lvl8pPr" | "lvl9pPr" => (&["algn", "marL", "indent", "lvl"], &["lnSpc", "spcBef", "spcAft", "buClrTx", "buClr", "buNone", "buChar", "buAutoNum", "tabLst", "defRPr"]),
            "r" => (&[], &["rPr", "t"]),
            "rPr" | "defRPr" | "endParaRPr" => (&["lang", "altLang", "sz", "b", "i", "u", "baseline", "dirty", "err"], &["solidFill", "highlight", "latin", "ea", "cs", "hlinkClick"]),
            "solidFill" | "highlight" | "buClr" => (&[], &["srgbClr", "schemeClr"]),
            "lnSpc" | "spcBef" | "spcAft" => (&[], &["spcPct", "spcPts"]),
            "tabLst" => (&[], &["tab"]),
            "tab" => (&["pos", "algn"], &[]),
            "buChar" => (&["char"], &[]), "buAutoNum" => (&["type", "startAt"], &[]),
            "latin" | "ea" | "cs" => (&["typeface"], &[]),
            "spcPct" | "spcPts" | "srgbClr" | "schemeClr" => (&["val"], &[]),
            "hlinkClick" => (&["id"], &[]), "t" => (&["space"], &[]),
            "noAutofit" | "buNone" | "buClrTx" => (&[], &[]), "normAutofit" => (&["fontScale", "lnSpcReduction"], &[]),
            _ => return Err(rich_style_error(node, None)),
        };
        if let Some(attribute) = node.attributes().find(|attribute| !attributes.contains(&attribute.name()) || attribute.namespace().is_some_and(|namespace| !(node.has_tag_name((A, "hlinkClick")) && attribute.name() == "id" && namespace == R) && !(node.has_tag_name((A, "t")) && attribute.name() == "space" && namespace == "http://www.w3.org/XML/1998/namespace"))) { return Err(rich_style_error(node, Some(attribute.name()))); }
        let mut seen = BTreeSet::new();
        for child in node.children().filter(|node| node.is_element()) {
            let name = child.tag_name().name();
            if !children.contains(&name) || (!matches!(name, "p" | "r" | "tab") && !seen.insert(name)) { return Err(rich_style_error(child, None)); }
        }
        if node.has_tag_name((A, "schemeClr")) && !node.attribute("val").is_some_and(|value| crate::design::COLOR_KEYS.contains(&crate::design::ColorMap::default().resolve(value))) { return Err(rich_style_error(node, Some("val"))); }
        if matches!(node.tag_name().name(), "rPr" | "defRPr" | "endParaRPr") {
            if node.attribute("u").is_some_and(|value| !["none", "sng"].contains(&value)) { return Err(rich_style_error(node, Some("u"))); }
            let latin = child(node, A, "latin").and_then(|node| node.attribute("typeface"));
            if node.tag_name().name() != "rPr" && child(node, A, "hlinkClick").is_some() { return Err(rich_style_error(node, None)); }
            let font_count = ["latin", "ea", "cs"].iter().filter(|tag| child(node, A, tag).is_some()).count();
            if font_count != 0 && font_count != 3 { return Err(rich_style_error(node, None)); }
            for (tag, major, minor) in [("ea", "+mj-ea", "+mn-ea"), ("cs", "+mj-cs", "+mn-cs")] {
                if let Some(family) = child(node, A, tag).and_then(|node| node.attribute("typeface")) {
                    if Some(family) != latin && !matches!((latin, family), (Some("+mj-lt"), value) if value == major) && !matches!((latin, family), (Some("+mn-lt"), value) if value == minor) { return Err(rich_style_error(node, None)); }
                }
            }
        }
    }
    if !uniform_hyperlinks(body, hyperlinks) { return Err(rich_style_error(body, None)); }
    Ok(())
}

pub(crate) fn check_rich_text(package: &Package, binding: &NativePart, id: &str, styles: &crate::text_styles::TextStyles) -> Result<()> {
    let Some(numeric) = binding.nodes.get(id) else { return Ok(()); };
    let xml = parse(package.text(&binding.path)?)?;
    let node = xml.descendants().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric)).ok_or_else(|| Error::Invalid("native text identity missing".into()))?;
    if let Some(body) = child(node, P, "txBody") {
        if !crate::native_text::accepts(package, &binding.path, node, body, styles)? && !crate::native_text::can_patch(body) { validate_rich_style(body, &crate::native::hyperlink_targets(package, &binding.path)?)?; }
    }
    Ok(())
}

/// Whether a save can give the body of a text another look, as it has to when the layout that the text follows gets one.
pub(crate) fn rewritable(document: &roxmltree::Document<'_>, binding: &NativePart, element: &Element, hyperlinks: &BTreeMap<String, String>) -> bool {
    let Some(numeric) = binding.nodes.get(element.bounds().0) else { return false; };
    document.descendants().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric))
        .and_then(|node| child(node, P, "txBody")).is_some_and(|body| crate::fields::has_fields(element) || validate_rich_style(body, hyperlinks).is_ok() || crate::native_text::can_patch(body))
}

/// Whether the runs of a text in the file say how large they are, which a text that follows its layout leaves to the layout.
fn repeats_look(node: Node<'_, '_>) -> bool {
    child(node, P, "txBody").is_some_and(|body| body.descendants().any(|node| node.has_tag_name((A, "rPr")) && node.attribute("sz").is_some()))
}

/// An opened text as AISlide writes one that is in the file like it. A text that follows its layout and says its look in the file all the same
/// (`design::follow_layout`) is one that says it: AISlide leaves the look out of a text that follows its layout, and would find a difference.
fn as_written<'a>(element: &'a Element, node: Node<'_, '_>) -> std::borrow::Cow<'a, Element> {
    let mut written = std::borrow::Cow::Borrowed(element);
    if matches!(element, Element::Text { format, .. } if format.inherit_layout) && repeats_look(node) {
        if let Element::Text { format, .. } = written.to_mut() { format.inherit_layout = false; }
    }
    written
}

/// A paragraph that AISlide has written for `old`, or for a new one behind it, without the line spacing that nobody has asked for: `spacing` is what AISlide
/// writes for one that the file leaves open.
pub(crate) fn without_spacing(paragraph: String, old: Node<'_, '_>, spacing: crate::rich_text::Spacing) -> Result<String> {
    let own = child(old, A, "pPr");
    let level = own.and_then(|node| node.attribute("lvl")).and_then(|level| level.parse::<u8>().ok()).unwrap_or(0).min(8);
    let list = old.parent().and_then(|body| child(body, A, "lstStyle")).and_then(|list| child(list, A, &format!("lvl{}pPr", level + 1)));
    if own.into_iter().chain(list).any(|node| child(node, A, "lnSpc").is_some()) { return Ok(paragraph); }
    let range = {
        let parsed = parse(&paragraph)?;
        child(parsed.root_element(), A, "pPr").filter(|node| crate::text_styles::level(*node).line == Some(spacing)).and_then(|node| child(node, A, "lnSpc")).map(|node| node.range())
    };
    let mut paragraph = paragraph;
    if let Some(range) = range { paragraph.replace_range(range, ""); }
    Ok(paragraph)
}

fn replace_rich_paragraphs(xml: &str, body: Node<'_, '_>, generated: &str, next_body: Node<'_, '_>, unchanged: &[bool], hyperlinks: &BTreeMap<String, String>, edits: &mut Edits) -> Result<()> {
    validate_rich_style(body, hyperlinks)?;
    crate::native::read_rich_paragraphs(body, &crate::rich_text::RunStyle::default(), &crate::model::TextFormat::default())?;
    let original: Vec<_> = body.children().filter(|node| node.has_tag_name((A, "p"))).collect();
    let next: Vec<_> = next_body.children().filter(|node| node.has_tag_name((A, "p"))).collect();
    for (index, paragraph) in original.iter().enumerate() {
        if unchanged.get(index) == Some(&true) { continue; }
        let replacement = if let Some(next) = next.get(index) {
            let mut replacement = fragment(generated, *next);
            if let Some(end) = child(*paragraph, A, "endParaRPr") {
                let parsed = parse(&replacement)?;
                let generated_end = child(parsed.root_element(), A, "endParaRPr").map(|node| node.range());
                if let Some(range) = generated_end {
                    let retained = crate::native_design::isolated_row(xml, end)?;
                    let parsed = parse(&retained)?;
                    let mut end_edits = Vec::new();
                    clear_proofing_flags(parsed.root_element(), &mut end_edits);
                    replacement.replace_range(range, &edited_fragment(&retained, parsed.root_element(), end_edits)?);
                }
            }
            replacement
        } else { String::new() };
        edits.push((paragraph.range(), replacement));
    }
    if next.len() > original.len() {
        let position = original.last().map(|node| node.range().end).unwrap_or_else(|| body.range().start + xml[body.range()].rfind("</").unwrap_or(0));
        edits.push((position..position, next[original.len()..].iter().map(|node| fragment(generated, *node)).collect::<String>()));
    }
    Ok(())
}

/// Whether the body of an opened text says everything about its look itself. What it leaves to the layout, the master or the style of its shape
/// is not in the model, which has a default there: a text written from the model would get that default.
fn states_its_style(body: Node<'_, '_>) -> Result<bool> {
    use crate::{model::{Bullet, TextAlign, TextFormat}, rich_text::RunStyle};
    // Read with two styles that have nothing in common, the text differs where it says nothing itself.
    let read = |other: bool| {
        let (size, color, font, alignment, bullet) = if other { (48.0, "FFFFFF", "Other", TextAlign::Right, Bullet::Bullet) } else { (12.0, "000000", "One", TextAlign::Left, Bullet::None) };
        let format = TextFormat { italic: other, underline: other, font_family: Some(font.into()), alignment, bullet, ..Default::default() };
        let mut paragraphs = crate::native::read_rich_paragraphs(body, &RunStyle::frame(size, color, other, &format), &format)?;
        // Of an empty paragraph only the height shows.
        for run in paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| run.text.is_empty()) { run.style = RunStyle { font_size: run.style.font_size, ..Default::default() }; }
        Ok::<_, Error>(paragraphs)
    };
    let paragraphs = read(false)?;
    // The writer adds a line spacing and the indents of a list where the model has none.
    Ok(paragraphs == read(true)? && paragraphs.iter().all(|paragraph| paragraph.line_spacing.is_some() && (paragraph.bullet == Some(Bullet::None) || (paragraph.margin_left.is_some() && paragraph.indent.is_some()))))
}

/// Writes the paragraphs from the model, and the first level of the list style, which has the frame style. For a text whose frame style changed
/// (issue 157): each run is written with its whole style, so no paragraph of the opened file can stay as it is. That is safe where the model has
/// all of it: `expected` is the text as AISlide writes it before the change. The model does not know the other levels of the list style. They
/// stay, like the body properties, and what a paragraph took from them is written on the paragraph.
fn replace_rich_content(xml: &str, body: Node<'_, '_>, generated: &str, next_body: Node<'_, '_>, expected: Node<'_, '_>, hyperlinks: &BTreeMap<String, String>, edits: &mut Edits) -> Result<()> {
    validate_rich_style(body, hyperlinks)?;
    if xml_value_with_hyperlinks(body, true) != xml_value_with_hyperlinks(expected, true) && !states_its_style(body)? {
        return Err(Error::Unsupported("the text takes a part of its style, such as its size, from the layout or the master of the opened file, and a new style of its frame would replace that part with a default; use set_rich_text and give every paragraph its alignment and every run its whole style, font_size included".into()));
    }
    let paragraph = |node: &Node<'_, '_>| node.has_tag_name((A, "p"));
    let (Some(first), Some(last)) = (body.children().find(paragraph), body.children().filter(paragraph).next_back()) else { return Err(Error::Unsupported("native text body has no paragraph".into())); };
    let mut content: String = next_body.children().filter(paragraph).map(|node| fragment(generated, node)).collect();
    match (child(body, A, "lstStyle"), child(next_body, A, "lstStyle")) {
        (Some(list), Some(next)) => merge_child(xml, list, generated, next, A, "lvl1pPr", &["lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr", "lvl8pPr", "lvl9pPr"], edits)?,
        (None, Some(next)) => content.insert_str(0, &fragment(generated, next)),
        _ => {}
    }
    edits.push((first.range().start..last.range().end, content));
    Ok(())
}

/// Whether a line without a width (axis 0) or a height (axis 1) in the file goes on without one. The model has the least there is for it, or a
/// frame of another size, in which the line still runs along one side.
fn level(element: &Element, axis: usize, stated: Option<&str>) -> bool {
    let (_, _, _, width, height) = element.bounds();
    stated == Some("0") && matches!(element, Element::Connector { routing, .. } if [width, height][axis] < 0.05 || routing.as_ref().is_some_and(|route| route.points.iter().all(|point| point[axis] == 0.0)))
}

/// The generated XML of an element with its place in `group`, where that is one. The coordinates in a group begin where the group says so: AISlide begins
/// at 0, and in a group of PowerPoint they are those of the page.
fn in_group(generated: String, element: &Element, group: Node<'_, '_>, units: (f64, f64)) -> Result<String> {
    if !group.has_tag_name((P, "grpSp")) { return Ok(generated); }
    let number = |node: Node<'_, '_>, name| node.attribute(name).and_then(|value| value.parse::<i64>().ok()).unwrap_or(0);
    let start = crate::native::transform(group).and_then(|node| child(node, A, "chOff")).map_or([0, 0], |node| ["x", "y"].map(|name| number(node, name)));
    let turned = on_side(element, units);
    if start == [0, 0] && !turned { return Ok(generated); }
    let mut edits = Vec::new();
    {
        let parsed = parse(&generated)?;
        let place = crate::native::transform(parsed.root_element()).and_then(|node| child(node, A, "off").zip(child(node, A, "ext")));
        let (offset, extent) = place.ok_or_else(|| Error::Invalid("generated place missing".into()))?;
        let [left, top, across, down] = if turned { crate::model::placed(element, units).map(|value| value.round() as i64) } else { [number(offset, "x"), number(offset, "y"), number(extent, "cx"), number(extent, "cy")] };
        for (node, name, value) in [(offset, "x", left + start[0]), (offset, "y", top + start[1]), (extent, "cx", across), (extent, "cy", down)] { set_attribute(&generated, node, name, &value.to_string(), &mut edits)?; }
    }
    String::from_utf8(apply(generated, edits)?).map_err(|_| Error::Invalid("generated element encoding".into()))
}

/// The EMU of a pixel within a group. Where the group was resized, and has the size of its frame within itself in the deck
/// (`native::units_of_frame`), there are more or fewer than elsewhere.
fn units_within(group: Node<'_, '_>, view: (f64, f64)) -> (f64, f64) {
    let extent = crate::native::transform(group).and_then(|node| child(node, A, "chExt"));
    let units = |name: &str, side: f64| extent.and_then(|node| node.attribute(name)).and_then(|value| value.parse::<f64>().ok()).map(|value| value / side)
        .filter(|units| units.is_finite() && *units > 0.0 && (units - 9525.0).abs() > 1e-3).unwrap_or(9525.0);
    (units("cx", view.0), units("cy", view.1))
}

/// Gives an object, as the file has it, the frame that it has there where its group gets another size. The insets in the file stay the same.
fn resize_with_group(element: &mut Element, scale: [f64; 2]) {
    let insets = crate::model::drawing_text_insets(element);
    crate::selection::put(element, scale, false);
    let padding = insets.and_then(|insets| crate::model::frame_text_padding(element, &insets));
    if let (Element::Shape { format, .. }, Some(padding)) = (element, padding) { format.padding = Some(padding); }
}

/// Whether an object lies on its side in a group with these units (`native::lies_on_side`).
fn on_side(element: &Element, units: (f64, f64)) -> bool { crate::native::lies_on_side(crate::model::turn(element), units) }

/// A document of an earlier version gets the size and the turn of a shape with every new place, as that version wrote it.
#[allow(clippy::too_many_arguments)]
fn geometry(xml: &str, node: Node<'_, '_>, generated: &str, next: Node<'_, '_>, old: &Element, new: &Element, scale: (f64, f64), reading: crate::reading::Reading, edits: &mut Edits) -> Result<()> {
    let styled = reading == crate::reading::Reading::Second;
    let inherited = matches!(new, Element::Text { format, .. } if format.inherit_layout);
    let parent = child(node, P, if matches!(old, Element::Group { .. }) { "grpSpPr" } else { "spPr" });
    let xfrm = child(node, P, "xfrm").or_else(|| parent.and_then(|node| child(node, A, "xfrm")));
    let (_, x, y, width, height) = new.bounds();
    if inherited {
        if let Some(xfrm) = xfrm { edits.push((xfrm.range(), String::new())); }
        return Ok(());
    }
    if let Some(xfrm) = xfrm {
        let offset = child(xfrm, A, "off"); let extent = child(xfrm, A, "ext");
        if let (Some(offset), Some(extent)) = (offset, extent) {
            let (_, old_x, old_y, old_width, old_height) = old.bounds();
            let original = |name| offset.attribute(name).and_then(|value| value.parse::<f64>().ok()).filter(|value| value.is_finite()).ok_or_else(|| Error::Unsupported("native origin coordinate".into()));
            let native_dimension = |axis, name, value| {
                if matches!(new, Element::Connector { routing: Some(route), .. } if route.custom && route.points.iter().all(|point| point[axis] == 0.0)) && extent.attribute(name).and_then(|value| value.parse::<f64>().ok()) == Some(0.0) { 0.0 } else { value }
            };
            // An object on its side in a group that was stretched more one way than the other has its width in the units of the height.
            let within = node.parent().is_some_and(|parent| parent.has_tag_name((P, "grpSp")));
            let turned = within && on_side(old, scale) != on_side(new, scale);
            let ([right, below], across, down) = if turned || within && on_side(new, scale) {
                let ([left, top, _, _], [next_left, next_top, across, down]) = (crate::model::placed(old, scale), crate::model::placed(new, scale));
                ([next_left - left, next_top - top], across, down)
            } else { ([(x-old_x) * scale.0, (y-old_y) * scale.1], width * scale.0, height * scale.1) };
            for (node, name, value, changed) in [
                (offset, "x", original("x")? + right, true), (offset, "y", original("y")? + below, true),
                (extent, "cx", native_dimension(0, "cx", across), turned || width != old_width && !level(new, 0, extent.attribute("cx"))),
                (extent, "cy", native_dimension(1, "cy", down), turned || height != old_height && !level(new, 1, extent.attribute("cy"))),
            ] { if changed || !styled { set_attribute(xml, node, name, &value.round().to_string(), edits)?; } }
        } else { return Err(Error::Unsupported("partial inherited transforms are preserved; detach using a supported layout".into())); }
        if let Element::Shape { rotation, .. } = new {
            if !styled || !matches!(old, Element::Shape { rotation: before, .. } if before == rotation) { set_attribute(xml, xfrm, "rot", &((*rotation * 60000.0).round()).to_string(), edits)?; }
        }
        if let Element::Connector { flip_v, routing: None, .. } = new {
            if !styled || !matches!(old, Element::Connector { flip_v: before, routing: None, .. } if before == flip_v) { set_attribute(xml, xfrm, "flipV", if *flip_v { "1" } else { "0" }, edits)?; }
        }
    } else {
        let parent = parent.ok_or_else(|| Error::Unsupported("shape properties missing".into()))?;
        let generated_parent = child(next, P, "spPr").ok_or_else(|| Error::Invalid("generated shape properties".into()))?;
        merge_child(xml, parent, generated, generated_parent, A, "xfrm", crate::visual::ORDER, edits)?;
    }
    Ok(())
}

fn text_padding_changes(xml: &str, body: Node<'_, '_>, element: &Element, edits: &mut Edits) -> Result<()> {
    let properties = child(body, A, "bodyPr").ok_or_else(|| Error::Unsupported("native body properties missing".into()))?;
    let padding = crate::model::drawing_text_insets(element).unwrap_or_default();
    for (name, value) in [("lIns", padding.left), ("rIns", padding.right), ("tIns", padding.top), ("bIns", padding.bottom)] {
        set_attribute(xml, properties, name, &(value * 9525.0).round().to_string(), edits)?;
    }
    Ok(())
}

fn text_changes(xml: &str, node: Node<'_, '_>, generated: &str, next: Node<'_, '_>, previous: Node<'_, '_>, old: &Element, new: &Element, resources: &PartResources, edits: &mut Edits) -> Result<()> {
    let start = edits.len();
    let done = own_text_changes(xml, node, generated, next, previous, old, new, resources, edits);
    // Written anew, a text of AISlide would lose what PowerPoint has given it since, such as a shadow behind its words. What the edit changes goes
    // into the text as it stands, as it does in a file of PowerPoint.
    let around = resources.texts.as_ref().filter(|_| !resources.own(new.bounds().0));
    if let (Err(Error::Unsupported(_)), Some(around), Some(body)) = (&done, around, child(node, P, "txBody")) {
        edits.truncate(start);
        if patched(edits, |edits| crate::native_text::patch(xml, node, body, previous, next, old, new, around, &resources.hyperlinks, Way::Refused, edits)) { return Ok(()); }
    }
    done
}

/// Whether `write` has put an edit into the XML as it stands. If not, nothing of it stays among the edits.
fn patched(edits: &mut Edits, write: impl FnOnce(&mut Edits) -> Result<bool>) -> bool {
    let start = edits.len();
    let done = matches!(write(edits), Ok(true));
    if !done { edits.truncate(start); }
    done
}

#[allow(clippy::too_many_arguments)]
fn own_text_changes(xml: &str, node: Node<'_, '_>, generated: &str, next: Node<'_, '_>, previous: Node<'_, '_>, old: &Element, new: &Element, resources: &PartResources, edits: &mut Edits) -> Result<()> {
    let hyperlinks = &resources.hyperlinks;
    crate::rich_text::validate_element(new)?;
    let (old_text, old_size, old_color, old_bold, old_format) = match old { Element::Text { text, font_size, color, bold, format, .. } | Element::Shape { text, font_size, color, bold, format, .. } => (text, font_size, color, bold, format), _ => return Ok(()) };
    let (text, size, color, bold, format) = match new { Element::Text { text, font_size, color, bold, format, .. } | Element::Shape { text, font_size, color, bold, format, .. } => (text, font_size, color, bold, format), _ => return Err(Error::Unsupported("native object type change".into())) };
    // A resized preset moves its text rectangle, so frame-relative padding needs new DrawingML insets.
    let padding_changed = old_format.padding != format.padding || (format.padding.is_some() && crate::model::preset_text_inset(old) != crate::model::preset_text_inset(new));
    let mut padded_format = old_format.clone(); padded_format.padding = format.padding.clone(); padded_format.inherit_layout = format.inherit_layout;
    let style_changed = !equal(&(old_size, old_color, old_bold, &padded_format), &(size, color, bold, format))?;
    let rich = !old_format.paragraphs.is_empty() || !format.paragraphs.is_empty();
    // The layout got another look, and the file repeats the old one in the runs of a text that follows it.
    let repeated = !rich && style_changed && old_format.inherit_layout && format.inherit_layout && repeats_look(node);
    let unchanged = old_text == text && !padding_changed && (!style_changed || (!rich && !repeated && old_format.inherit_layout && format.inherit_layout));
    let around = resources.texts.as_ref().filter(|_| !resources.own(new.bounds().0));
    // On another layout a text that stays as it is may have to state what it had from the old one.
    if unchanged && (around.is_none_or(|around| !around.moved) || child(node, P, "txBody").is_none()) { return Ok(()); }
    // A shape of another program may have no text body. It gets one with its words, or with the size that a scaled group or page gives it.
    let Some(body) = child(node, P, "txBody") else { return merge_child(xml, node, generated, next, P, "txBody", &["nvSpPr", "spPr", "style", "txBody", "extLst"], edits); };
    if let Some(around) = around {
        // What only the parents of the text changed is in the file already. So is a date or a number whose deck says the same in another way, as
        // after a change of its master and back: its style could not be written.
        let edited = old_format.placeholder != format.placeholder;
        if (around.styled && (around.moved || crate::fields::has_fields(old) && crate::fields::has_fields(new)) || edited) && crate::native_text::shows(node, body, old, new, around, edited) { return Ok(()); }
        if crate::native_text::patch(xml, node, body, previous, next, old, new, around, hyperlinks, Way::Taken, edits)? || unchanged { return Ok(()); }
    }
    if unchanged { return Ok(()); }
    if repeated && validate_rich_style(body, hyperlinks).is_ok() {
        let next_body = child(next, P, "txBody").ok_or_else(|| Error::Invalid("generated text body missing".into()))?;
        edits.push((body.range(), fragment(generated, next_body)));
        return Ok(());
    }
    if padding_changed && old_text == text && !style_changed { return text_padding_changes(xml, body, new, edits); }
    if resources.own(new.bounds().0) {
        let next_body = child(next, P, "txBody").ok_or_else(|| Error::Invalid("generated text body missing".into()))?;
        edits.push((body.range(), fragment(generated, next_body)));
        return Ok(());
    }
    if crate::fields::patch_text_cache(xml, node, old, new, edits)? {
        if padding_changed { text_padding_changes(xml, body, new, edits)?; }
        return Ok(());
    }
    if rich {
        let next_body = child(next, P, "txBody").ok_or_else(|| Error::Invalid("generated text body missing".into()))?;
        let fields = crate::fields::has_fields(old);
        if fields && child(previous, P, "txBody").is_some_and(|expected| without_fields(body) == without_fields(expected)) {
            // AISlide has written this text itself. The fields go into it behind this (`fields::write_part`).
            edits.push((body.range(), fragment(generated, next_body)));
            return Ok(());
        }
        if equal(&(old_size, old_color, old_bold, old_format.italic, old_format.underline, &old_format.font_family, old_format.alignment, old_format.bullet), &(size, color, bold, format.italic, format.underline, &format.font_family, format.alignment, format.bullet))? {
            let unchanged: Vec<_> = old_format.paragraphs.iter().enumerate().map(|(index, paragraph)| old_format.hyperlink == format.hyperlink && format.paragraphs.get(index) == Some(paragraph)).collect();
            replace_rich_paragraphs(xml, body, generated, next_body, &unchanged, hyperlinks, edits)?;
        } else if old_format.inherit_layout && format.inherit_layout && (validate_rich_style(body, hyperlinks).is_ok() || crate::fields::has_fields(new)) {
            // As above, for a text with paragraphs of its own: its layout got another look.
            edits.push((body.range(), fragment(generated, next_body)));
            return Ok(());
        } else if fields {
            return Err(Error::Unsupported("the styles of native field-bearing text are protected: use set_text_style on the authored source before native export; refresh_fields updates display caches without changing field identity".into()));
        } else {
            let expected = child(previous, P, "txBody").ok_or_else(|| Error::Invalid("previous text body missing".into()))?;
            replace_rich_content(xml, body, generated, next_body, expected, hyperlinks, edits)?;
        }
        if padding_changed { text_padding_changes(xml, body, new, edits)?; }
        if old_format.vertical != format.vertical {
            let properties = child(body, A, "bodyPr").ok_or_else(|| Error::Unsupported("native body properties missing".into()))?;
            set_attribute(xml, properties, "anchor", match format.vertical { crate::model::VerticalAlign::Top => "t", crate::model::VerticalAlign::Middle => "ctr", crate::model::VerticalAlign::Bottom => "b" }, edits)?;
        }
        return Ok(());
    }
    if style_changed && !(old_format.inherit_layout && format.inherit_layout) {
        let expected = child(previous, P, "txBody").ok_or_else(|| Error::Invalid("previous text body missing".into()))?;
        if !supports_style(body, hyperlinks) || xml_value_with_hyperlinks(body, true) != xml_value_with_hyperlinks(expected, true) { return Err(Error::Unsupported("complex native text formatting is preserved; only its supported text/geometry fields are writable".into())); }
        let next_body = child(next, P, "txBody").ok_or_else(|| Error::Invalid("generated text body".into()))?;
        edits.push((body.range(), fragment(generated, next_body)));
    } else {
        if padding_changed { text_padding_changes(xml, body, new, edits)?; }
        if old_text != text { replace_text(xml, body, text, edits)?; }
    }
    Ok(())
}

/// What a text body states, with its fields as the plain runs that the writer of elements makes of them first. What a field has beside its ID and its kind stays, for the model does not have it.
fn without_fields(body: Node<'_, '_>) -> serde_json::Value {
    fn plain(value: &mut serde_json::Value) {
        if value["name"] == "fld" {
            value["name"] = "r".into();
            if let Some(attributes) = value["attributes"].as_object_mut() { attributes.retain(|name, _| ![":id", ":type"].contains(&name.as_str())); }
        }
        // The words of a node are a string among its children.
        if let Some(children) = value.get_mut("children").and_then(serde_json::Value::as_array_mut) { children.iter_mut().for_each(plain); }
    }
    let mut value = xml_value_with_hyperlinks(body, true);
    plain(&mut value);
    value
}

thread_local! { static REFUSED: std::cell::RefCell<Option<Vec<(String, String)>>> = const { std::cell::RefCell::new(None) }; }

/// Runs `save` and returns the texts and tables that it could not write, each by its slide and its ID. They do not end the save here.
pub(crate) fn with_refused_texts<T>(save: impl FnOnce() -> T) -> (T, Vec<(String, String)>) {
    let outer = REFUSED.with(|refused| refused.replace(Some(Vec::new())));
    let value = save();
    let refused = REFUSED.with(|refused| refused.replace(outer)).unwrap_or_default();
    (value, refused)
}

/// Notes a text or a table that cannot be written, while `with_refused_texts` runs.
fn refuse(slide: &str, id: &str) -> bool {
    REFUSED.with(|refused| refused.borrow_mut().as_mut().map(|refused| refused.push((slide.to_owned(), id.to_owned()))).is_some())
}

/// Whether an element has the same frame, rotation and insets as before.
fn same_place(old: &Element, new: &Element) -> bool {
    let place = |element: &Element| {
        let (_, x, y, width, height) = element.bounds();
        let style = element.visual();
        let padding = match element { Element::Text { format, .. } | Element::Shape { format, .. } => format.padding.clone(), _ => None };
        // The frame of a picture belongs to its crop.
        let crop = match element { Element::Picture { crop, .. } => Some([crop.left, crop.top, crop.right, crop.bottom]), _ => None };
        (crop, [x, y, width, height], if let Element::Shape { rotation, .. } = element { Some(*rotation) } else { style.and_then(|style| style.rotation) }, style.is_some_and(|style| style.flip_h), style.is_some_and(|style| style.flip_v), padding)
    };
    place(old) == place(new)
}

/// Writes what changed in a table: its rows and columns, its words, and the look of its cells. Whatever else the file says about them stays with them, also
/// at the other place that a row or a column has now (`places`).
fn table_changes(xml: &str, node: Node<'_, '_>, generated: &str, next: Node<'_, '_>, previous: Node<'_, '_>, [old, new]: [&Element; 2], places: &Places, theme: &crate::design::Theme, binding: &NativePart, resources: &PartResources, edits: &mut Edits) -> Result<()> {
    let (Element::Table { rows, font_size, format, .. }, Element::Table { rows: next_rows, font_size: next_size, format: next_format, .. }) = (old, new) else { return Ok(()); };
    let (old_bounds, new_bounds) = (old.bounds(), new.bounds());
    // As for a text (`text_changes`), what PowerPoint has given the words of a cell stays in the file.
    let around = resources.texts.as_ref().filter(|_| !resources.own(new_bounds.0));
    let table = node.descendants().find(|node| node.has_tag_name((A, "tbl"))).ok_or_else(|| Error::Unsupported("table missing".into()))?;
    let expected = previous.descendants().find(|node| node.has_tag_name((A, "tbl"))).ok_or_else(|| Error::Invalid("previous table missing".into()))?;
    let generated_table = next.descendants().find(|node| node.has_tag_name((A, "tbl"))).ok_or_else(|| Error::Invalid("generated table missing".into()))?;
    let same_size = rows.len() == next_rows.len() && rows[0].len() == next_rows[0].len();
    let as_expected = |loose: bool| normalized_table_xml_value(table, "graphicData", false, loose) == normalized_table_xml_value(expected, "graphicData", false, loose);
    // Nothing gets lost where the file says no more than AISlide does.
    if !same_size && as_expected(false) {
        if font_size != next_size || !try_local_table_axis_edit(xml, table, expected, generated, generated_table, rows, next_rows, format, next_format, theme, edits)? { edits.push((table.range(), fragment(generated, generated_table))); }
        return Ok(());
    }
    let grid = |table, rows: &[Vec<String>]| Some(table_cells(table)).filter(|cells| cells.iter().map(Vec::len).eq(rows.iter().map(Vec::len))).ok_or_else(|| Error::Unsupported("native table grid mismatch".into()));
    let (actual_cells, expected_cells, generated_cells) = (grid(table, rows)?, grid(expected, rows)?, grid(generated_table, next_rows)?);
    // Writes the words and the look that a cell has after the edit, at the place where it is then.
    let change_cell = |[row, column]: [usize; 2], [next_row, next_column]: [usize; 2], edits: &mut Edits| -> Result<()> {
        let (cell, previous_cell, next_cell) = (actual_cells[row][column], expected_cells[row][column], generated_cells[next_row][next_column]);
        let (before, after) = (&rows[row][column], &next_rows[next_row][next_column]);
        let (old_style, style) = (format.cell_style(row, column), next_format.cell_style(next_row, next_column));
        // Lines that are single ones before and after the edit need no word about it. The rest of the look counts.
        let respaced = old_style.is_single() != style.is_single();
        let (old_style, style) = (old_style.without_single_lines(), style.without_single_lines());
        let body = child(cell, A, "txBody").ok_or_else(|| Error::Unsupported("table cell text missing".into()))?;
        let rich = [&old_style.text_format,&style.text_format].iter().any(|format| format.as_ref().is_some_and(|format| !format.paragraphs.is_empty()));
        let default_color_changed = crate::table_format::effective_default_color(row, old_style.fill.as_deref(), Some(theme))
            != crate::table_format::effective_default_color(next_row, style.fill.as_deref(), Some(theme))
            && style.text_style.as_ref().and_then(|s| s.color.as_ref()).is_none()
            && style.text_format.as_ref().is_none_or(|f| f.paragraphs.is_empty());
        // The words of the first row are bold.
        let style_changed = old_style.text_style != style.text_style || old_style.text_format != style.text_format || respaced || font_size != next_size || default_color_changed || (row == 0) != (next_row == 0);
        if style_changed || (before != after && rich) {
            let refusal = match validate_rich_style(body, &resources.hyperlinks) {
                Err(error) => Some(format!("slide_id {}, element {}, cell ({row}, {column}): {error}", binding.id, new_bounds.0)),
                Ok(()) if body.descendants().any(|node| node.has_tag_name((A,"hlinkClick")) || node.has_tag_name((A,"hlinkMouseOver"))) => Some("native cell hyperlinks are preserved; text style replacement is unsupported".into()),
                Ok(()) => None,
            };
            if let Some(refusal) = refusal {
                let (was, now) = (crate::table_format::cell_text(rows, *font_size, format, [row, column], theme), crate::table_format::cell_text(next_rows, *next_size, next_format, [next_row, next_column], theme));
                if !patched(edits, |edits| around.map_or(Ok(false), |around| crate::native_text::patch(xml, node, body, previous_cell, next_cell, &was, &now, around, &resources.hyperlinks, Way::Cell, edits))) { return Err(Error::Unsupported(refusal)); }
            } else {
                let next_body = child(next_cell,A,"txBody").ok_or_else(|| Error::Invalid("generated table text missing".into()))?;
                crate::table_format::patch_paragraphs(xml,body,generated,next_body,edits)?;
            }
        } else if before != after { replace_text(xml,body,after,edits)?; }
        let (before_flags, after_flags) = (crate::table_format::merge_flags(format,row,column), crate::table_format::merge_flags(next_format,next_row,next_column));
        if before_flags != after_flags {
            if around.is_none() || !crate::native_text::can_patch(body) {
                validate_rich_style(body, &resources.hyperlinks).map_err(|error| Error::Unsupported(format!("slide_id {}, element {}, cell ({row}, {column}): {error}", binding.id, new_bounds.0)))?;
            }
            for name in ["gridSpan","rowSpan","hMerge","vMerge"] {
                match (cell.attribute(name),next_cell.attribute(name)) {
                    (Some(old),Some(new)) if old != new => set_attribute(xml,cell,name,new,edits)?,
                    (None,Some(new)) => set_attribute(xml,cell,name,new,edits)?,
                    (Some(_),None) => if let Some(attribute) = cell.attributes().find(|attribute| attribute.namespace().is_none() && attribute.name() == name) { edits.push((attribute.range(),String::new())); },
                    _ => {}
                }
            }
        }
        // Lines that only get another width keep whatever else the file says about them.
        let mut old_style = old_style;
        if let (Some(was), Some(now), Some(properties)) = (&mut old_style.outline, &style.outline, child(cell, A, "tcPr")) {
            if was.width != now.width && was.color == now.color && was.width > 0.0 && now.width > 0.0 {
                for line in ["lnL", "lnR", "lnT", "lnB"].into_iter().filter_map(|name| child(properties, A, name)) { set_attribute(xml, line, "w", &(now.width * 9525.0).round().to_string(), edits)?; }
                was.width = now.width;
            }
        }
        // At another place a cell without a fill of its own can have another one.
        let filled = |style: &crate::table_format::CellStyle, row: usize| style.fill.clone().unwrap_or_else(|| crate::table_format::default_fill(row).into());
        let fill_changed = if row == next_row { old_style.fill != style.fill } else { filled(&old_style, row) != filled(&style, next_row) };
        if fill_changed || old_style.outline != style.outline || old_style.padding != style.padding || old_style.vertical != style.vertical {
            let mut property_edits = Vec::new();
            let properties = child(cell,A,"tcPr").ok_or_else(|| Error::Unsupported("native cell properties missing".into()))?;
            let next_properties = child(next_cell,A,"tcPr").ok_or_else(|| Error::Invalid("generated cell properties missing".into()))?;
            let previous_properties = child(previous_cell,A,"tcPr").ok_or_else(|| Error::Invalid("previous cell properties missing".into()))?;
            for (changed,names) in [(old_style.padding != style.padding,&["marL","marR","marT","marB"][..]),(old_style.vertical != style.vertical,&["anchor"][..])] {
                if changed { for name in names {
                    let value = next_properties.attribute(*name).unwrap_or("t");
                    if properties.attribute(*name) != Some(value) { set_attribute(xml,properties,name,value,&mut property_edits)?; }
                } }
            }
            let order = ["lnL","lnR","lnT","lnB","lnTlToBr","lnBlToTr","cell3D","noFill","solidFill","gradFill","blipFill","pattFill","grpFill","headers","extLst"];
            for (changed,names) in [(old_style.outline != style.outline,&["lnL","lnR","lnT","lnB"][..]),(fill_changed,&["noFill","solidFill","gradFill","blipFill","pattFill","grpFill"][..])] {
                if changed {
                    // An edit replaces the fill, or all four lines. The second reading takes that also where the cell has more than the
                    // model, such as a gradient or a changed color of the theme.
                    let whole = resources.texts.as_ref().is_some_and(|around| around.styled);
                    for name in names.iter().filter(|_| !whole) {
                        if child(properties,A,name).map(xml_value) != child(previous_properties,A,name).map(xml_value) { return Err(Error::Unsupported("custom native cell fill or outline is preserved; replacement is not safely representable".into())); }
                    }
                    for name in names { merge_child(xml,properties,generated,next_properties,A,name,&order,&mut property_edits)?; }
                }
            }
            property_edits.sort_by_key(|(range,_)| (range.start,range.end));
            edits.extend(property_edits);
        }
        Ok(())
    };
    // The rows and the columns at their places, each with all that the file says about it. The result is compared with the table that AISlide makes, which tells
    // nothing where the two were different before.
    let moved = || match places {
        Places::Moved { origins, .. } if as_expected(true) => rearranged(xml, table, generated, generated_table, origins, &change_cell).ok().filter(|moved| !moved.is_empty() && says_the_same(xml, table, moved, generated_table, true)),
        _ => None,
    };
    let in_place = match places { Places::Still => true, Places::Moved { apart, .. } => !apart, Places::Unclear => false };
    if same_size && (in_place || as_expected(false)) {
        // A cell that keeps its color to the eye would keep the one that the file has at its place.
        if let Some(moved) = matches!(places, Places::Moved { recolored: true, .. }).then(&moved).flatten() { edits.extend(moved); return Ok(()); }
        for row in 0..rows.len() { for column in 0..rows[0].len() { change_cell([row, column], [row, column], edits)?; } }
        for (changed,tag,attribute) in [(old_bounds.3 != new_bounds.3 || format.column_widths != next_format.column_widths,"gridCol","w"),(old_bounds.4 != new_bounds.4 || format.row_heights != next_format.row_heights,"tr","h")] {
            if changed {
                let nodes: Vec<_> = table.descendants().filter(|node| node.has_tag_name((A,tag))).collect();
                let next_nodes: Vec<_> = generated_table.descendants().filter(|node| node.has_tag_name((A,tag))).collect();
                if nodes.len() != next_nodes.len() { return Err(Error::Unsupported("native table dimension count mismatch".into())); }
                for (node,next_node) in nodes.into_iter().zip(next_nodes) { set_attribute(xml,node,attribute,next_node.attribute(attribute).ok_or_else(|| Error::Invalid("generated table dimension missing".into()))?,edits)?; }
            }
        }
        return Ok(());
    }
    if let Some(moved) = moved() { edits.extend(moved); return Ok(()); }
    let why = if matches!(places, Places::Unclear) { "it cannot be told to which rows and columns of the edited table it belongs; give those that look the same different words, or change words and rows in separate steps, and export and open the presentation again after each step".into() } else {
        let [actual, expected] = [table, expected].map(|table| normalized_table_xml_value(table, "graphicData", false, false));
        format!("structural replacement is not safely representable (first difference at {})", first_xml_diff_path(&actual, &expected, "a:tbl").unwrap_or_else(|| "a:tbl".into()))
    };
    Err(Error::Unsupported(format!("custom native table formatting is preserved; {why}")))
}

/// The edits that bring the rows and the columns of a table to other places, each with all that the file says about it. The new ones are those of AISlide.
fn rearranged(xml: &str, table: Node<'_, '_>, generated: &str, next: Node<'_, '_>, [rows, columns]: &[Origins; 2], change_cell: impl Fn([usize; 2], [usize; 2], &mut Edits) -> Result<()>) -> Result<Edits> {
    fn named<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Vec<Node<'a, 'input>> { node.children().filter(|node| node.has_tag_name((A, name))).collect() }
    let sized = |node: Node<'_, '_>, next: Node<'_, '_>, name: &str, mut edits: Edits| {
        if let Some(value) = next.attribute(name).filter(|value| node.attribute(name) != Some(value)) { set_attribute(xml, node, name, value, &mut edits)?; }
        edited_fragment(xml, node, edits)
    };
    let mut edits = Edits::new();
    let (Some(grid), Some(next_grid)) = (child(table, A, "tblGrid"), child(next, A, "tblGrid")) else { return Ok(edits) };
    let (tracks, next_tracks) = (named(grid, "gridCol"), named(next_grid, "gridCol"));
    if tracks.len() != table_cells(table)[0].len() || next_tracks.len() != columns.len() { return Ok(edits); }
    let pieces = next_tracks.iter().zip(columns).map(|(next, origin)| origin.map_or_else(|| Ok(fragment(generated, *next)), |origin| sized(tracks[origin], *next, "w", Edits::new()))).collect::<Result<Vec<_>>>()?;
    refill(&tracks, pieces, &mut edits);
    let (cells, next_cells) = (table_cells(table), table_cells(next));
    let (lines, next_lines) = (named(table, "tr"), named(next, "tr"));
    let mut pieces = Vec::new();
    for (row, (next, origin)) in next_lines.iter().zip(rows).enumerate() {
        let Some(origin) = *origin else { pieces.push(fragment(generated, *next)); continue };
        let line = columns.iter().enumerate().map(|(column, across)| {
            let Some(across) = *across else { return Ok(fragment(generated, next_cells[row][column])) };
            let mut own = Edits::new();
            change_cell([origin, across], [row, column], &mut own)?;
            edited_fragment(xml, cells[origin][across], own)
        }).collect::<Result<Vec<_>>>()?;
        let mut own = Edits::new();
        refill(&cells[origin], line, &mut own);
        pieces.push(sized(lines[origin], *next, "h", own)?);
    }
    refill(&lines, pieces, &mut edits);
    Ok(edits)
}

/// Puts other pieces to the places of `nodes`, in their order. Where there are more of them, the last place takes the rest.
fn refill(nodes: &[Node<'_, '_>], pieces: Vec<String>, edits: &mut Edits) {
    let mut pieces = pieces.into_iter();
    for (index, node) in nodes.iter().enumerate() {
        edits.push((node.range(), if index + 1 < nodes.len() { pieces.next().unwrap_or_default() } else { pieces.by_ref().collect() }));
    }
}

fn patch_element(xml: &str, node: Node<'_, '_>, old: &Element, new: &Element, ids: &BTreeMap<&str, usize>, theme: &crate::design::Theme, binding: &NativePart, resources: &PartResources, scale: (f64, f64), edits: &mut Edits) -> Result<()> {
    let texts = resources.texts.as_ref();
    let around = texts.filter(|around| around.styled);
    // A text that did not change can show something else in the file, where it takes its style from another layout or master now. A group can
    // have one.
    let moved = texts.filter(|around| around.moved);
    if equal(old, new)? && moved.is_none_or(|around| match new { Element::Group { .. } => !around.styled, _ => child(node, P, "txBody").is_none() || crate::native_text::settled(node, new, around, scale) }) { return Ok(()); }
    // An edit of the place starts from what the file has, where the deck shows it otherwise.
    let whole = around.filter(|_| !same_place(old, new)).and_then(|around| crate::native::as_in_file(around.package, around.path, node, old, (1.0 / scale.0, 1.0 / scale.1), around.styles));
    let old = whole.as_ref().unwrap_or(old);
    let exchanged = crate::design_presets::exchanged(&binding.id, old, new);
    let another = std::mem::discriminant(old) != std::mem::discriminant(new);
    // An object of a managed part that has another form or another way by now. Nothing of its XML is unknown, so all of it is written anew.
    let rerouted = match (old, new) {
        (Element::Connector { routing: before, .. }, Element::Connector { routing: after, .. }) => !equal(before, after)? && ![before, after].iter().all(|route| route.as_ref().is_some_and(|route| route.custom)) && !crate::native_look::same_path(old, new),
        _ => false,
    };
    let anew = (another || rerouted) && resources.drawn.contains(new.bounds().0);
    // A shape of another kind is another shape in the place of the former one, and keeps nothing of its look.
    if another && !exchanged && !anew {
        let written = new_element(new, ids, theme, resources, scale)?;
        edits.push((node.range(), match node.parent() { Some(group) => in_group(written, new, group, scale)?, None => written }));
        return Ok(());
    }
    // An earlier reading writes the cells of a table where they stand, as long as there are as many of them.
    let resized = matches!((old, new), (Element::Table { rows, .. }, Element::Table { rows: next, .. }) if [rows.len(), rows[0].len()] != [next.len(), next[0].len()]);
    let places = if texts.is_some_and(|around| around.styled || resized) { Places::of(node, old, new) } else { Places::Still };
    let generated = crate::kept_look::keep(node, remap_resources(scaled_element(new, ids, theme, scale)?, &resources.mapping)?, &places)?;
    if exchanged { edits.push((node.range(), generated)); return Ok(()); }
    if anew {
        edits.push((node.range(), match node.parent() { Some(group) => in_group(generated, new, group, scale)?, None => generated }));
        return Ok(());
    }
    // A line may be written as a whole.
    let generated = match node.parent().filter(|_| matches!(new, Element::Connector { .. })) { Some(group) => in_group(generated, new, group, scale)?, None => generated };
    // Earlier exports kept custom routes in p:cxnSp, which PowerPoint cannot open; an edited route is rewritten as the marked freeform.
    if matches!(new, Element::Connector { routing: Some(route), .. } if route.custom) && crate::native::is_line(node) {
        edits.push((node.range(), generated));
        return Ok(());
    }
    let parsed = parse(&generated)?; let next = parsed.root_element();
    let previous = {
        let _measures = crate::reading::of_first().then(crate::rich_text::Earlier::begin);
        scaled_element(&as_written(old, node), ids, theme, scale)?
    };
    let previous = parse(&previous)?; let previous = previous.root_element();
    if let (Element::Text { format: before, .. }, Element::Text { format: after, .. }) = (old, new) {
        if before.placeholder != after.placeholder {
            let parent = child(node, P, "nvSpPr").and_then(|node| child(node, P, "nvPr")).ok_or_else(|| Error::Unsupported("native placeholder properties missing".into()))?;
            let next_parent = child(next, P, "nvSpPr").and_then(|node| child(node, P, "nvPr")).ok_or_else(|| Error::Invalid("generated placeholder properties".into()))?;
            merge_child(xml, parent, &generated, next_parent, P, "ph", &["ph", "audioCd", "wavAudioFile", "audioFile", "videoFile", "quickTimeFile", "custDataLst", "extLst"], edits)?;
        }
    }
    let old_bounds = old.bounds(); let new_bounds = new.bounds();
    let in_place = || resources.texts.as_ref().is_some_and(|around| crate::native_text::keeps_position(node, previous, old, new, around, scale));
    // The writer of `native_text` has the texts but for those of the managed parts.
    let written = texts.filter(|_| !resources.own(new_bounds.0));
    let displaced = || written.is_some_and(|around| crate::native_text::displaced(node, old, new, around, scale));
    // A text that has its place from the layout cannot be turned without a frame of its own.
    let unplaced = || around.is_some() && child(node, P, "spPr").is_some_and(|node| child(node, A, "xfrm").is_none()) && crate::native::placed_at(old) != crate::native::placed_at(new);
    if old_bounds != new_bounds || unplaced() || displaced() || matches!((old, new), (Element::Text { format: old, .. }, Element::Text { format: new, .. }) if old.inherit_layout != new.inherit_layout && !in_place())
        || matches!((old, new), (Element::Shape { rotation: old, .. }, Element::Shape { rotation: new, .. }) if old != new) {
        if crate::native::turned_connector(node) && around.is_some() {
            // AISlide writes the route as it stands, without a turn.
            let (parent, next_parent) = child(node, P, "spPr").zip(child(next, P, "spPr")).ok_or_else(|| Error::Invalid("connector properties missing".into()))?;
            for name in ["xfrm", "prstGeom"] { merge_child(xml, parent, &generated, next_parent, A, name, crate::visual::ORDER, edits)?; }
        } else if written.is_some_and(|around| crate::native_text::inherits_position(node, old, new, around, scale)) {
            // A text at the place that its edited layout, or another one, gives it needs none of its own.
            edits.extend(child(node, P, "spPr").and_then(|node| child(node, A, "xfrm")).map(|node| (node.range(), String::new())));
        } else { geometry(xml, node, &generated, next, old, new, scale, resources.reading(), edits)?; }
    }
    let before = edits.len();
    text_changes(xml, node, &generated, next, previous, old, new, resources, edits).or_else(|error| match error {
        Error::Unsupported(_) if refuse(&binding.id, new.bounds().0) => { edits.truncate(before); Ok(()) }
        Error::Unsupported(message) => Err(Error::Unsupported(format!("slide_id {}, element {}: {message}", binding.id, new.bounds().0))),
        error => Err(error),
    })?;
    // The look of the shape in the file, where the deck has what a shape takes from its theme.
    let look = around.and_then(|around| around.styles.look(around.package, around.path, node));
    crate::visual::patch(xml, node, &generated, next, previous, old, new, look.as_ref(), edits)?;
    match (old, new) {
        (Element::Group { children: old, view_width, view_height, .. }, Element::Group { children: new, view_width: next_width, view_height: next_height, .. }) => {
            let mut units = units_within(node, (*view_width, *view_height));
            let mut before = std::borrow::Cow::Borrowed(old);
            if view_width != next_width || view_height != next_height {
                let unseen = unseen(node, old, binding);
                if unseen.is_empty() {
                    let extent = child(node, P, "grpSpPr").and_then(|node| child(node, A, "xfrm")).and_then(|node| child(node, A, "chExt")).ok_or_else(|| Error::Unsupported("partial native group canvas".into()))?;
                    for (name, value) in [("cx", next_width * units.0), ("cy", next_height * units.1)] { set_attribute(xml, extent, name, &value.round().to_string(), edits)?; }
                } else {
                    // What the deck does not have keeps its place in the group. The group then keeps its own measure, and the next reading gives it the size of
                    // its frame within itself. A managed part and a group with a table are read as the file has them (`native::outside`).
                    let refused = if resources.managed.contains_key(new_bounds.0) { "The group can be resized after detach_part, which removes its record as a managed part" }
                        else if new.iter().any(|child| matches!(child, Element::Table { .. })) { "The group cannot be resized with a table in it" }
                        else if (new_bounds.3 - next_width).abs().max((new_bounds.4 - next_height).abs()) > crate::native::EVEN { "The group and its content can only be resized together" }
                        else { "" };
                    if !refused.is_empty() { return Err(held(new_bounds.0, &unseen, binding, refused)); }
                    for child in before.to_mut() { resize_with_group(child, [next_width / view_width, next_height / view_height]); }
                    units = units_within(node, (*next_width, *next_height));
                }
            }
            patch_elements(xml, node, &before, new, ids, theme, binding, resources, units, edits)?;
        }
        (Element::Table { .. }, Element::Table { .. }) => {
            let before = edits.len();
            table_changes(xml, node, &generated, next, previous, [old, new], &places, theme, binding, resources, edits).or_else(|error| match error {
                Error::Unsupported(_) if refuse(&binding.id, new_bounds.0) => { edits.truncate(before); Ok(()) }
                error => Err(error),
            })?;
        }
        (Element::Chart { kind, categories, series, options, .. }, Element::Chart { kind: next_kind, categories: next_categories, series: next_series, options: next_options, .. }) => {
            if kind != next_kind || categories != next_categories || !equal(series, next_series)? || options != next_options {
                let namespace = if kind.is_extended() { crate::chart_extended::NS } else { crate::native::C };
                let chart = node.descendants().find(|node| node.has_tag_name((namespace, "chart"))).ok_or_else(|| Error::Invalid("chart reference missing".into()))?;
                let attribute = chart.attributes().find(|attribute| attribute.namespace() == Some(crate::native::R) && attribute.name() == "id").ok_or_else(|| Error::Invalid("chart relationship missing".into()))?;
                let relation = resources.mapping.get(&format!("rIdShape{}", ids[new.bounds().0])).ok_or_else(|| Error::Invalid("new chart resource missing".into()))?;
                edits.push((attribute.range_value(), relation.clone()));
            }
        }
        (Element::Picture { alt, crop, .. }, Element::Picture { alt: next_alt, crop: next_crop, .. }) => {
            if alt != next_alt { set_attribute(xml, properties(node).unwrap(), "descr", next_alt, edits)?; }
            if !equal(crop, next_crop)? { let fill = child(node, P, "blipFill").unwrap(); merge_child(xml, fill, &generated, child(next, P, "blipFill").unwrap(), A, "srcRect", &["blip", "srcRect", "tile", "stretch"], edits)?; }
        }
        (Element::Connector { color, stroke_width, arrow, start, end, flip_v, routing, .. }, Element::Connector { color: next_color, stroke_width: next_width, arrow: next_arrow, start: next_start, end: next_end, flip_v: next_flip, routing: next_routing, .. }) => {
            let routing_changed = !equal(routing, next_routing)?;
            let custom_edit = routing.as_ref().is_some_and(|route| route.custom) && next_routing.as_ref().is_some_and(|route| route.custom);
            let restyled = look.is_some() && crate::native_look::same_path(old, new);
            if routing_changed && !custom_edit && !restyled { return Err(Error::Unsupported("native connector path replacement requires graph metadata editing".into())); }
            let parent = child(node, P, "spPr").unwrap(); let next_parent = child(next, P, "spPr").unwrap();
            // The two presets of a straight line are the same path. The model tells them apart by the route.
            if restyled && routing.is_some() != next_routing.is_some() {
                if let Some(geometry) = child(parent, A, "prstGeom") { set_attribute(xml, geometry, "prst", if next_routing.is_some() { "straightConnector1" } else { "line" }, edits)?; }
            }
            if look.is_none() && !custom_edit && (color != next_color || stroke_width != next_width || arrow != next_arrow) { merge_child(xml, parent, &generated, next_parent, A, "ln", &["xfrm", "prstGeom", "ln", "extLst"], edits)?; }
            if flip_v != next_flip && old_bounds == new_bounds { geometry(xml, node, &generated, next, old, new, scale, resources.reading(), edits)?; }
            if !equal(&(start, end), &(next_start, next_end))? {
                if node.has_tag_name((P, "cxnSp")) {
                    let parent = child(node, P, "nvCxnSpPr").and_then(|node| child(node, P, "cNvCxnSpPr")).unwrap(); let next_parent = child(next, P, "nvCxnSpPr").and_then(|node| child(node, P, "cNvCxnSpPr")).unwrap();
                    for tag in ["stCxn", "endCxn"] { merge_child(xml, parent, &generated, next_parent, A, tag, &["cxnSpLocks", "stCxn", "endCxn", "extLst"], edits)?; }
                } else {
                    if crate::native::connector_marker(node).is_none() { return Err(Error::Unsupported("this line is a shape in the file and cannot be connected to another one; the line is preserved, and a new connector can take its place".into())); }
                    let parent = child(node, P, "nvSpPr").and_then(|node| child(node, P, "nvPr")).ok_or_else(|| Error::Unsupported("custom connector properties missing".into()))?;
                    let next_parent = child(next, P, "nvSpPr").and_then(|node| child(node, P, "nvPr")).ok_or_else(|| Error::Invalid("generated connector properties".into()))?;
                    merge_child(xml, parent, &generated, next_parent, P, "extLst", &["ph", "audioCd", "wavAudioFile", "audioFile", "videoFile", "quickTimeFile", "custDataLst", "extLst"], edits)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn selection_parents<'element>(elements: &'element [Element], parent: Option<&'element str>, result: &mut BTreeMap<&'element str, Option<&'element str>>) {
    for element in elements {
        result.insert(element.bounds().0, parent);
        if let Element::Group { id, children, .. } = element { selection_parents(children, Some(id), result); }
    }
}

fn selection_fragment(xml: &str, node: Node<'_, '_>, edits: Edits) -> Result<String> {
    let mut value = edited_fragment(xml, node, edits)?;
    let end = start_end(xml, node)?;
    let header = &xml[node.range().start..=end];
    let mut reader = quick_xml::Reader::from_str(header);
    let declarations: BTreeSet<_> = match reader.read_event().map_err(|_| Error::Invalid("native selection start tag".into()))? {
        quick_xml::events::Event::Start(start) | quick_xml::events::Event::Empty(start) => start.attributes().map(|attribute| attribute.map(|attribute| attribute.key.as_ref().to_vec()).map_err(|_| Error::Invalid("native namespace declaration".into()))).collect::<Result<_>>()?,
        _ => return Err(Error::Invalid("native selection start tag missing".into())),
    };
    let mut namespaces = String::new();
    for namespace in node.namespaces() {
        let name = namespace.name().map(|prefix| format!("xmlns:{prefix}")).unwrap_or_else(|| "xmlns".into());
        if !declarations.contains(name.as_bytes()) {
            namespaces.push_str(&format!(" {name}=\"{}\"", quick_xml::escape::escape(namespace.uri())));
        }
    }
    let position = value[1..].find([' ', '\t', '\r', '\n', '/', '>']).ok_or_else(|| Error::Invalid("native selection element name".into()))? + 1;
    value.insert_str(position, &namespaces);
    parse(&value)?;
    Ok(value)
}

/// The turn and the flips of an element. In the file they are attributes of the transform that also has its place.
fn turn_of(element: &Element) -> (f64, bool, Option<(Option<f64>, bool, bool)>) {
    let (rotation, flipped) = match element { Element::Shape { rotation, .. } => (*rotation, false), Element::Connector { flip_v, .. } => (0.0, *flip_v), _ => (0.0, false) };
    (rotation, flipped, element.visual().map(|visual| (visual.rotation, visual.flip_h, visual.flip_v)).filter(|turn| *turn != (None, false, false)))
}

#[allow(clippy::too_many_arguments)]
fn selection_transform(xml: &str, node: Node<'_, '_>, old: &Element, element: &Element, scale: (f64, f64), normalize_group: bool, reading: crate::reading::Reading, edits: &mut Edits) -> Result<()> {
    let Some(transform) = child(node, P, "xfrm").or_else(|| child(node, P, if matches!(element, Element::Group { .. }) { "grpSpPr" } else { "spPr" }).and_then(|parent| child(parent, A, "xfrm"))) else {
        if matches!(element, Element::Text { format, .. } if !format.inherit_layout) { return Ok(()); }
        return Err(Error::Unsupported("reparenting inherited native geometry requires an explicit transform".into()));
    };
    // The place that was written before is not that in the new container. A turn that the same save brings stays as it is.
    let (whole, start) = (transform.range(), start_end(xml, transform)?);
    let turned = turn_of(old) != turn_of(element);
    edits.retain(|(range, _)| range.end <= whole.start || range.start >= whole.end || turned && range.start > whole.start && range.end <= start);
    let (_, x, y, width, height) = element.bounds();
    for (tag, places) in [("off", [("x", x * scale.0), ("y", y * scale.1)]), ("ext", [("cx", width * scale.0), ("cy", height * scale.1)])] {
        let child = child(transform, A, tag).ok_or_else(|| Error::Unsupported("partial native selection transform".into()))?;
        for (axis, (name, value)) in places.into_iter().enumerate() {
            if !(reading == crate::reading::Reading::Second && tag == "ext" && level(element, axis, child.attribute(name))) { set_attribute(xml, child, name, &value.round().to_string(), edits)?; }
        }
    }
    if let (Element::Group { view_width, view_height, .. }, true) = (element, normalize_group) {
        for (tag, horizontal, vertical, values) in [("chOff", "x", "y", (0.0, 0.0)), ("chExt", "cx", "cy", (view_width * 9525.0, view_height * 9525.0))] {
            let child = child(transform, A, tag).ok_or_else(|| Error::Unsupported("partial native group canvas".into()))?;
            set_attribute(xml, child, horizontal, &values.0.round().to_string(), edits)?;
            set_attribute(xml, child, vertical, &values.1.round().to_string(), edits)?;
        }
    }
    Ok(())
}

/// What a group of the file holds besides the `children` that the deck has of it: objects that the model cannot have, which a warning named when the file was
/// opened, and whatever else stands there. Its place is among the coordinates of the group, and no edit rewrites it.
fn unseen<'a, 'input>(group: Node<'a, 'input>, children: &[Element], binding: &NativePart) -> Vec<Node<'a, 'input>> {
    let known: BTreeSet<_> = children.iter().filter_map(|child| binding.nodes.get(child.bounds().0)).map(String::as_str).collect();
    crate::native::within(group).filter(|node| !is_shape(*node) || !properties(*node).and_then(|own| own.attribute("id")).is_some_and(|numeric| known.contains(numeric))).collect()
}

/// Refuses an edit of a group that would lose or move what it holds unseen. `refused` says what cannot be done.
fn held(id: &str, unseen: &[Node<'_, '_>], binding: &NativePart, refused: &str) -> Error {
    Error::Unsupported(format!("group {id} holds {}, which AISlide cannot show and keeps in the PPTX. {refused}", listed(unseen, binding)))
}

/// What a message calls these objects of the file.
fn listed(unseen: &[Node<'_, '_>], binding: &NativePart) -> String {
    let mut names: Vec<_> = unseen.iter().take(3).map(|node| crate::native::named(*node, |numeric| binding.nodes.iter().find(|(_, other)| *other == numeric).map(|(id, _)| id.as_str()))).collect();
    if unseen.len() > names.len() { names.push(format!("{} more", unseen.len() - names.len())); }
    names.join(", ")
}

/// What a slide of the file holds besides `elements`, which the deck had of it when it was opened.
pub(crate) fn unseen_on(package: &Package, binding: &NativePart, elements: &[Element]) -> Result<Option<String>> {
    let document = parse(package.text(&binding.path)?)?;
    let tree = child(document.root_element(), P, "cSld").and_then(|node| child(node, P, "spTree")).ok_or_else(|| Error::Invalid("native shape tree missing".into()))?;
    let shown = |id: &str| elements.iter().any(|element| binding.nodes.get(element.bounds().0).is_some_and(|numeric| numeric == id));
    // What has an alternative for other programs is known by the first object in it, as when it is read.
    let unseen: Vec<_> = unseen(tree, elements, binding).into_iter()
        .filter(|node| is_shape(*node) || !node.descendants().find(|node| is_shape(*node)).and_then(properties).and_then(|own| own.attribute("id")).is_some_and(shown)).collect();
    Ok((!unseen.is_empty()).then(|| listed(&unseen, binding)))
}

/// Refuses a copy of a group that holds something unseen, at any depth. `refused` is as in `held`.
fn whole(node: Node<'_, '_>, element: &Element, binding: &NativePart, refused: &str) -> Result<()> {
    let Element::Group { id, children, .. } = element else { return Ok(()) };
    let unseen = unseen(node, children, binding);
    if !unseen.is_empty() { return Err(held(id, &unseen, binding, refused)); }
    for child in children {
        let numeric = binding.nodes.get(child.bounds().0).map(String::as_str);
        if let Some(node) = node.children().find(|node| is_shape(*node) && numeric.is_some() && properties(*node).and_then(|own| own.attribute("id")) == numeric) { whole(node, child, binding, refused)?; }
    }
    Ok(())
}

fn selection_group_shell(element: &Element) -> Element {
    let mut shell = element.clone();
    if let Element::Group { children, .. } = &mut shell { children.clear(); }
    shell
}

fn selection_scaled_style(xml: &str, node: Node<'_, '_>, old: &Element, next: &Element, edits: &mut Edits) -> Result<bool> {
    if !matches!(old, Element::Text { .. } | Element::Shape { .. } | Element::Polygon { .. } | Element::Connector { .. }) { return Ok(false); }
    let (_, old_x, old_y, old_width, old_height) = old.bounds();
    let (_, x, y, width, height) = next.bounds();
    let scale = [width / old_width, height / old_height];
    if scale == [1.0, 1.0] { return Ok(false); }
    let mut expected = old.clone();
    // A frame that got smaller without its text may be too small for a scaled one.
    if crate::selection::transform(&mut expected, [old_x, old_y], [x, y], scale).is_err() { return Ok(false); }
    let insets = |element: &Element| match element { Element::Text { format, .. } | Element::Shape { format, .. } => format.padding.clone(), _ => None };
    // They are written from the result (below), whatever they are.
    if let Element::Text { format, .. } | Element::Shape { format, .. } = &mut expected { format.padding = insets(next); }
    if !equal(&expected, next)? { return Ok(false); }
    let scalar = scale[0].min(scale[1]);
    // Preset text rectangles do not always scale linearly, and a text may have its insets from its parents, so a padding is written from the result.
    let padded = crate::model::drawing_text_insets(next).is_some() || insets(old) != insets(next);
    if let Some(body) = child(node, P, "txBody").filter(|_| padded) { text_padding_changes(xml, body, next, edits)?; }
    // A line of the file may be thinner or thicker than one of the model, which has the end of its range for it. The line is scaled from there, and stops at
    // the ends of that range too. The model does not have the line around a text.
    let ((thinnest, widest), own) = (crate::scaling::strokes(next), child(node, P, "spPr").filter(|_| !matches!(next, Element::Text { .. })));
    let bounded = |width: f64| width.clamp(thinnest * 9525.0, widest * 9525.0);
    for current in node.descendants().filter(|current| current.tag_name().namespace() == Some(A) && !current.ancestors().take_while(|ancestor| *ancestor != node).any(|ancestor| ancestor.tag_name().name() == "extLst")) {
        if ["r", "fld"].contains(&current.tag_name().name()) && child(current, A, "rPr").and_then(|properties| properties.attribute("sz")).is_none() {
            return Err(Error::Unsupported("scaled native ungroup requires explicit run font sizes".into()));
        }
        for attribute in current.attributes().filter(|attribute| attribute.namespace().is_none()) {
            let factor = match (current.tag_name().name(), attribute.name()) {
                ("bodyPr", "lIns" | "rIns" | "tIns" | "bIns") if padded => continue,
                ("rPr" | "defRPr" | "endParaRPr", "sz" | "kern" | "spc") | ("spcPts", "val") | ("ln", "w") | ("pPr", "marL" | "marR" | "indent") | ("tab", "pos") => scalar,
                ("bodyPr", "lIns" | "rIns") => scale[0],
                ("bodyPr", "tIns" | "bIns") => scale[1],
                _ => continue,
            };
            let value = attribute.value().parse::<f64>().ok().filter(|value| value.is_finite()).ok_or_else(|| Error::Unsupported("native group style dimension".into()))?;
            let value = if attribute.name() == "w" && current.parent() == own { bounded(bounded(value) * factor) } else { value * factor };
            if !value.is_finite() || value.abs() > i32::MAX as f64 { return Err(Error::Limit("native group style dimension overflow".into())); }
            // As the model has it: a run stops at the largest size that one can have, and exact spacing at the ends of its range (`Spacing::scaled`).
            let value = match attribute.name() {
                "sz" => value.min(400.0 * 75.0),
                "val" => value.clamp(if current.parent().is_some_and(|parent| parent.has_tag_name((A, "lnSpc"))) { 1.0 } else { 0.0 }, 158_400.0),
                _ => value,
            };
            edits.push((attribute.range_value(), value.round().to_string()));
        }
    }
    Ok(true)
}

/// Whether the model has detached this end of a connector, or attached it to another element, since the file was opened. The same save writes
/// the end anew, so the opened XML does not hold its former target any more (issue 157).
fn end_moved(connection: Node<'_, '_>, before: Option<&Element>, after: Option<&Element>) -> bool {
    let target = |element: Option<&Element>| match element {
        Some(Element::Connector { start, end, .. }) => (if connection.has_tag_name((A, "stCxn")) { start } else { end }).as_ref().map(|end| end.element_id.clone()),
        _ => None,
    };
    let before = target(before);
    before.is_some() && after.is_some() && before != target(after)
}

fn numbered<'element>(elements: &'element [Element], ids: &BTreeMap<&str, usize>, numeric: usize) -> Option<&'element Element> {
    crate::model::element_list(elements).into_iter().find(|element| ids.get(element.bounds().0) == Some(&numeric))
}

fn selection_connection_containers(tree: Node<'_, '_>, after: &[Element], originals: &BTreeMap<&str, (&Element, Node<'_, '_>)>, ids: &BTreeMap<&str, usize>) -> Result<()> {
    let mut parents = BTreeMap::new(); selection_parents(after, None, &mut parents);
    let remaining: BTreeSet<_> = parents.keys().copied().collect();
    let mut previous = BTreeMap::new();
    for node in tree.descendants().filter(|node| is_shape(*node)) {
        if let Some(numeric) = properties(node).and_then(|node| node.attribute("id")).and_then(|id| id.parse::<usize>().ok()) {
            let parent = node.parent().filter(|node| is_shape(*node)).and_then(properties).and_then(|node| node.attribute("id")).and_then(|id| id.parse::<usize>().ok());
            previous.insert(numeric, parent);
        }
    }
    let mut current = previous.clone();
    for id in originals.keys().filter(|id| !remaining.contains(**id)) { current.remove(&ids[*id]); }
    for (id, parent) in parents { current.insert(ids[id], parent.map(|parent| ids[parent])); }
    for connection in tree.descendants().filter(|node| node.has_tag_name((A, "stCxn")) || node.has_tag_name((A, "endCxn"))) {
        let owner = connection.ancestors().find(|node| is_shape(*node)).and_then(properties).and_then(|node| node.attribute("id")).and_then(|id| id.parse::<usize>().ok()).ok_or_else(|| Error::Unsupported("raw native connector owner missing".into()))?;
        let Some(owner_parent) = current.get(&owner) else { continue; };
        let target = connection.attribute("id").and_then(|id| id.parse::<usize>().ok()).ok_or_else(|| Error::Unsupported("raw native connector target missing".into()))?;
        if current.get(&owner) != previous.get(&owner) || current.get(&target) != previous.get(&target) {
            let connector = originals.iter().find(|(id, _)| ids[**id] == owner).map(|(_, (element, _))| *element);
            if end_moved(connection, connector, numbered(after, ids, owner)) { continue; }
            if current.get(&target) != Some(owner_parent) { return Err(Error::Unsupported("native connector reference would cross the new group container".into())); }
        }
    }
    Ok(())
}

struct NativeSelection<'context, 'node, 'input> {
    xml: &'input str,
    originals: BTreeMap<&'context str, (&'context Element, Node<'node, 'input>)>,
    /// The objects that the edited deck has here.
    remaining: BTreeSet<&'context str>,
    ids: &'context BTreeMap<&'context str, usize>,
    theme: &'context crate::design::Theme,
    binding: &'context NativePart,
    resources: &'context PartResources<'context>,
}

impl NativeSelection<'_, '_, '_> {
    /// Writes a scaled shape as any other edit does. A width or a size that it takes from its style or from the master is not in its XML, so it
    /// is not enough to scale what stands there. The answer is false for a text that can only be scaled that way.
    fn patched(&self, node: Node<'_, '_>, old: &Element, element: &Element, scale: (f64, f64), edits: &mut Edits) -> Result<bool> {
        let mut changes = Vec::new();
        match patch_element(self.xml, node, old, element, self.ids, self.theme, self.binding, self.resources, scale, &mut changes) {
            Ok(()) => { edits.append(&mut changes); Ok(true) }
            Err(Error::Unsupported(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Writes a connector that is turned in the file as it stands, without the turn, as `patch_element` does. In another container its frame
    /// has other numbers, also where the edit gave it none.
    fn stand(&self, node: Node<'_, '_>, element: &Element, scale: (f64, f64), edits: &mut Edits) -> Result<()> {
        let generated = scaled_element(element, self.ids, self.theme, scale)?;
        let parsed = parse(&generated)?;
        let (parent, next) = child(node, P, "spPr").zip(child(parsed.root_element(), P, "spPr")).ok_or_else(|| Error::Invalid("connector properties missing".into()))?;
        for name in ["xfrm", "prstGeom"] {
            if let Some(old) = child(parent, A, name) { edits.retain(|(range, _)| range.end <= old.range().start || range.start >= old.range().end); }
            merge_child(self.xml, parent, &generated, next, A, name, crate::visual::ORDER, edits)?;
        }
        Ok(())
    }

    /// Whether no object of the file came into the group `old`, or into another group within it, or went out of one. New ones do not count, nor those
    /// that the deck does not have any more.
    fn settled(&self, old: &Element, element: &Element) -> bool {
        let (mut before, mut after) = (BTreeMap::new(), BTreeMap::new());
        selection_parents(std::slice::from_ref(old), None, &mut before); selection_parents(std::slice::from_ref(element), None, &mut after);
        after.iter().all(|(id, parent)| before.get(id).map_or(!self.originals.contains_key(id), |was| was == parent)) && before.keys().all(|id| after.contains_key(id) || !self.remaining.contains(id))
    }

    fn render(&self, element: &Element, scale: (f64, f64)) -> Result<String> {
        // A shape of another kind takes the place of the former one as a new one, also in another group.
        let Some((old, node)) = self.originals.get(element.bounds().0).filter(|(old, _)| std::mem::discriminant(*old) == std::mem::discriminant(element)) else {
            if let Element::Group { children, .. } = element {
                let shell = scaled_element(&selection_group_shell(element), self.ids, self.theme, scale)?;
                let parsed = parse(&shell)?;
                let mut edits = Vec::new();
                let content = children.iter().map(|child| self.render(child, (9525.0, 9525.0))).collect::<Result<Vec<_>>>()?.concat();
                insert_child(&shell, parsed.root_element(), &content, None, &mut edits)?;
                return String::from_utf8(apply(shell, edits)?).map_err(|_| Error::Invalid("native group encoding".into()));
            }
            return new_element(element, self.ids, self.theme, self.resources, scale);
        };
        let mut edits = Vec::new();
        let styled = self.resources.reading() == crate::reading::Reading::Second;
        if let (Element::Group { id, children: before, view_width, view_height, .. }, Element::Group { children: after, view_width: next_width, view_height: next_height, .. }) = (old, element) {
            // A group that gets or loses an object is written with coordinates of its own, which what is unseen in it does not follow.
            let unseen = unseen(*node, before, self.binding);
            let settled = !unseen.is_empty() && self.settled(old, element);
            if settled || view_width == next_width && view_height == next_height && equal(before, after)? {
                patch_element(self.xml, *node, old, element, self.ids, self.theme, self.binding, self.resources, scale, &mut edits)?;
                selection_transform(self.xml, *node, old, element, scale, false, self.resources.reading(), &mut edits)?;
                return selection_fragment(self.xml, *node, edits);
            }
            if !unseen.is_empty() { return Err(held(id, &unseen, self.binding, "No object can be moved into the group or out of it")); }
        }
        if let (Element::Group { .. }, Element::Group { children: after, .. }) = (old, element) {
            let old_shell = selection_group_shell(old);
            let mut next_shell = selection_group_shell(element);
            if let (Element::Group { view_width, view_height, .. }, Element::Group { view_width: next_width, view_height: next_height, .. }) = (&old_shell, &mut next_shell) {
                *next_width = *view_width; *next_height = *view_height;
            }
            patch_element(self.xml, *node, &old_shell, &next_shell, self.ids, self.theme, self.binding, self.resources, scale, &mut edits)?;
            let mut fragments = after.iter().map(|child| self.render(child, (9525.0, 9525.0))).collect::<Result<Vec<_>>>()?.into_iter();
            for child in node.children().filter(|child| is_shape(*child)) { edits.push((child.range(), fragments.next().unwrap_or_default())); }
            let extra = fragments.collect::<String>();
            if !extra.is_empty() { insert_child(self.xml, *node, &extra, child(*node, P, "extLst"), &mut edits)?; }
        } else if !(styled && self.patched(*node, old, element, scale, &mut edits)?) && !selection_scaled_style(self.xml, *node, old, element, &mut edits)? {
            patch_element(self.xml, *node, old, element, self.ids, self.theme, self.binding, self.resources, scale, &mut edits)?;
        }
        if styled && crate::native::turned_connector(*node) { self.stand(*node, element, scale, &mut edits)?; }
        else { selection_transform(self.xml, *node, old, element, scale, true, self.resources.reading(), &mut edits)?; }
        selection_fragment(self.xml, *node, edits)
    }
}

fn patch_selection_topology(xml: &str, tree: Node<'_, '_>, before: &[Element], after: &[Element], ids: &BTreeMap<&str, usize>, theme: &crate::design::Theme, binding: &NativePart, resources: &PartResources, scale: (f64, f64), edits: &mut Edits) -> Result<()> {
    let mut nodes = BTreeMap::new();
    let mut raw_ids = BTreeSet::new();
    for node in tree.descendants().filter(|node| node.has_tag_name((P, "cNvPr"))) {
        let numeric: usize = node.attribute("id").and_then(|id| id.parse().ok()).ok_or_else(|| Error::Invalid("native shape identity".into()))?;
        if !raw_ids.insert(numeric) && !crate::native::in_later_form(node) { return Err(Error::Conflict("duplicate raw native shape ID".into())); }
    }
    for node in tree.descendants().filter(|node| is_shape(*node)) {
        if let Some(numeric) = properties(node).and_then(|node| node.attribute("id")) { nodes.insert(numeric, node); }
    }
    let mut originals = BTreeMap::new();
    let mut anchors = BTreeMap::new();
    let root_nodes: Vec<_> = tree.children().filter(|node| node.is_element()).collect();
    for element in before {
        let numeric = binding.nodes.get(element.bounds().0).ok_or_else(|| Error::Conflict("native selection identity missing".into()))?;
        let root = nodes.get(numeric.as_str()).ok_or_else(|| Error::Conflict("native selection node missing".into()))?;
        let anchor = root_nodes.iter().position(|node| node == root).ok_or_else(|| Error::Conflict("native selection container mismatch".into()))?;
        for descendant in crate::model::element_list(std::slice::from_ref(element)) {
            let numeric = binding.nodes.get(descendant.bounds().0).ok_or_else(|| Error::Conflict("native descendant identity missing".into()))?;
            let node = nodes.get(numeric.as_str()).ok_or_else(|| Error::Conflict("native descendant node missing".into()))?;
            originals.insert(descendant.bounds().0, (descendant, *node));
            anchors.insert(descendant.bounds().0, anchor);
        }
    }
    let remaining: BTreeSet<_> = crate::model::element_list(after).iter().map(|element| element.bounds().0).collect();
    let groups: BTreeSet<_> = crate::model::element_list(after).into_iter().filter(|element| matches!(element, Element::Group { .. })).map(|element| element.bounds().0).collect();
    for (id, (element, node)) in &originals {
        let Element::Group { children, .. } = element else { continue };
        // One that is gone with everything in it is not taken apart. An object of another kind that has its ID does not hold what it held.
        if !groups.contains(id) && crate::model::element_list(children).iter().any(|child| remaining.contains(child.bounds().0)) {
            let unseen = unseen(*node, children, binding);
            if !unseen.is_empty() { return Err(held(id, &unseen, binding, "The group cannot be taken apart")); }
            let shell = scaled_element(&selection_group_shell(element), ids, theme, scale)?;
            let expected = parse(&shell)?;
            if child(*node, P, "nvGrpSpPr").map(xml_value) != child(expected.root_element(), P, "nvGrpSpPr").map(xml_value) {
                return Err(Error::Unsupported("ungroup would discard unmodeled native group metadata".into()));
            }
            if node.children().filter(|node| node.is_element()).any(|node| !is_shape(node) && !node.has_tag_name((P,"nvGrpSpPr")) && !node.has_tag_name((P,"grpSpPr"))) {
                return Err(Error::Unsupported("ungroup would discard unmodeled native group content".into()));
            }
            let properties = child(*node, P, "grpSpPr").ok_or_else(|| Error::Unsupported("group properties missing".into()))?;
            if properties.children().filter(|node| node.is_element()).any(|node| !node.has_tag_name((A,"xfrm"))) {
                return Err(Error::Unsupported("ungroup would discard native group effects".into()));
            }
            let transform = child(properties, A, "xfrm").ok_or_else(|| Error::Unsupported("group transform missing".into()))?;
            if ["rot", "flipH", "flipV"].iter().any(|name| transform.attribute(*name).is_some_and(|value| value != "0" && value != "false")) {
                return Err(Error::Unsupported("rotated or flipped native group cannot be ungrouped safely".into()));
            }
        }
    }
    for element in crate::model::element_list(after) {
        if !originals.contains_key(element.bounds().0) && raw_ids.contains(&ids[element.bounds().0]) { return Err(Error::Conflict("new selection ID collides with retained native XML".into())); }
    }
    selection_connection_containers(tree, after, &originals, ids)?;
    let context = NativeSelection { xml, originals, remaining, ids, theme, binding, resources };
    let mut replacements: BTreeMap<usize, String> = BTreeMap::new();
    let mut last_anchor = 0;
    for element in after {
        let source_anchors: BTreeSet<_> = if let Some(anchor) = anchors.get(element.bounds().0) { BTreeSet::from([*anchor]) } else {
            crate::model::element_list(std::slice::from_ref(element)).iter().filter_map(|child| anchors.get(child.bounds().0).copied()).collect()
        };
        let anchor = source_anchors.first().copied().ok_or_else(|| Error::Unsupported("combine native reparenting and insertion in separate transactions".into()))?;
        if anchor < last_anchor { return Err(Error::Unsupported("native reparenting cannot reorder unrelated intervals".into())); }
        last_anchor = anchor;
        if source_anchors.len() > 1 && source_anchors.last().unwrap() - anchor + 1 != source_anchors.len() { return Err(Error::Unsupported("native grouping must select one contiguous interval without opaque siblings".into())); }
        let rendered = if let Some((old, node)) = context.originals.get(element.bounds().0).filter(|(_, node)| node.parent() == Some(tree)) {
            if equal(old, element)? { xml[node.range()].to_owned() } else { context.render(element, scale)? }
        } else { context.render(element, scale)? };
        replacements.entry(anchor).or_default().push_str(&rendered);
    }
    for element in before {
        let anchor = anchors[element.bounds().0];
        edits.push((root_nodes[anchor].range(), replacements.remove(&anchor).unwrap_or_default()));
    }
    Ok(())
}

fn patch_elements(xml: &str, tree: Node<'_, '_>, before: &[Element], after: &[Element], ids: &BTreeMap<&str, usize>, theme: &crate::design::Theme, binding: &NativePart, resources: &PartResources, scale: (f64, f64), edits: &mut Edits) -> Result<()> {
    // An animation can name a part of what it moves, such as a series or a paragraph. An object of another kind has other parts, except for text boxes and shapes among themselves.
    let is_shape_like = |element: &Element| matches!(element, Element::Text { .. } | Element::Shape { .. } | Element::Rect { .. } | Element::Polygon { .. });
    let next: BTreeMap<_, _> = crate::model::element_list(after).into_iter().map(|element| (element.bounds().0, element)).collect();
    let turned = |old: &Element| next.get(old.bounds().0).is_some_and(|new| std::mem::discriminant(old) != std::mem::discriminant(*new) && !(is_shape_like(old) && is_shape_like(new)));
    let turned: BTreeSet<_> = crate::model::element_list(before).into_iter().filter(|old| turned(old)).filter_map(|old| ids.get(old.bounds().0).copied()).collect();
    if tree.has_tag_name((P, "spTree")) {
        let mut reserved = BTreeSet::new();
        for node in tree.descendants().filter(|node| node.has_tag_name((P, "cNvPr"))) {
            let numeric = node.attribute("id").and_then(|id| id.parse::<usize>().ok()).ok_or_else(|| Error::Invalid("native selection ID".into()))?;
            if !reserved.insert(numeric) && !crate::native::in_later_form(node) { return Err(Error::Conflict("duplicate raw native shape ID".into())); }
        }
        let old: BTreeSet<_> = crate::model::element_list(before).iter().map(|element| element.bounds().0).collect();
        let mut allocated = BTreeSet::new();
        for element in crate::model::element_list(after) {
            let numeric = *ids.get(element.bounds().0).ok_or_else(|| Error::Conflict("native ID allocation missing".into()))?;
            if numeric <= 1 || numeric > u32::MAX as usize || !allocated.insert(numeric) || (!old.contains(element.bounds().0) && reserved.contains(&numeric)) {
                return Err(Error::Conflict("native selection ID collides with retained XML".into()));
            }
        }
        let mut removed: BTreeSet<_> = old.iter().filter_map(|id| ids.get(*id)).filter(|numeric| !allocated.contains(numeric)).copied().collect();
        // What a group holds unseen goes with it. An earlier version did not look whether anything still names that, and its documents have to be saved.
        if resources.reading() == crate::reading::Reading::Second {
            let number = |node: Node<'_, '_>| node.attribute("id").and_then(|id| id.parse::<usize>().ok());
            let gone: Vec<_> = tree.descendants().filter(|node| node.has_tag_name((P, "grpSp")) && properties(*node).and_then(number).is_some_and(|numeric| removed.contains(&numeric) || turned.contains(&numeric))).collect();
            removed.extend(gone.into_iter().flat_map(|group| group.descendants()).filter(|node| node.has_tag_name((P, "cNvPr"))).filter_map(number).filter(|numeric| !allocated.contains(numeric)));
        }
        let lost: BTreeSet<_> = removed.union(&turned).copied().collect();
        if !lost.is_empty() {
            for node in tree.document().root_element().descendants().filter(|node| node.is_element()) {
                let referenced = node.attributes().any(|attribute| attribute.name().eq_ignore_ascii_case("spid") && attribute.value().parse::<usize>().is_ok_and(|target| lost.contains(&target)));
                let owner = node.ancestors().find(|node| is_shape(*node)).and_then(properties).and_then(|node| node.attribute("id")).and_then(|id| id.parse::<usize>().ok());
                if referenced && owner.is_none_or(|owner| !lost.contains(&owner)) {
                    return Err(Error::Unsupported("native removal would leave a retained shape reference without its target".into()));
                }
            }
            for connection in tree.descendants().filter(|node| node.has_tag_name((A,"stCxn")) || node.has_tag_name((A,"endCxn"))) {
                let owner = connection.ancestors().find(|node| is_shape(*node)).and_then(properties).and_then(|node| node.attribute("id")).and_then(|id| id.parse::<usize>().ok());
                let target = connection.attribute("id").and_then(|id| id.parse::<usize>().ok());
                if let Some(owner) = owner.filter(|owner| !removed.contains(owner) && target.is_some_and(|target| removed.contains(&target))) {
                    if end_moved(connection, numbered(before, ids, owner), numbered(after, ids, owner)) { continue; }
                    return Err(Error::Unsupported("native cut/delete would leave a retained connector without its target".into()));
                }
            }
        }
    }
    let mut old_parents = BTreeMap::new(); let mut new_parents = BTreeMap::new();
    selection_parents(before, None, &mut old_parents); selection_parents(after, None, &mut new_parents);
    // One of another kind takes the place of the former one and was not moved into a group or out of it.
    if old_parents.iter().any(|(id, parent)| new_parents.get(id).is_some_and(|next| next != parent) && !ids.get(id).is_some_and(|numeric| turned.contains(numeric))) {
        return patch_selection_topology(xml, tree, before, after, ids, theme, binding, resources, scale, edits);
    }
    let new_element = |element: &Element| in_group(new_element(element, ids, theme, resources, scale)?, element, tree, scale);
    let old_order: Vec<_> = before.iter().map(|element| element.bounds().0).collect();
    let new_order: Vec<_> = after.iter().map(|element| element.bounds().0).collect();
    let kept: Vec<_> = old_order.iter().copied().filter(|id| new_order.contains(id)).collect();
    // Shapes that only went or came on top leave all the others where they are.
    if old_order != new_order && !new_order.starts_with(&kept) {
        let mut fragments = Vec::new();
        for next in after {
            if let Some(old) = before.iter().find(|old| old.bounds().0 == next.bounds().0) {
                let numeric = binding.nodes.get(old.bounds().0).ok_or_else(|| Error::Conflict("native object identity missing".into()))?;
                let node = tree.children().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric)).ok_or_else(|| Error::Conflict("native object moved outside its container".into()))?;
                let mut local = Vec::new();
                patch_element(xml, node, old, next, ids, theme, binding, resources, scale, &mut local)?;
                fragments.push(edited_fragment(xml, node, local)?);
            } else {
                fragments.push(new_element(next)?);
            }
        }
        return stacked(xml, tree, binding, &old_order, &new_order, fragments, edits);
    }
    for old in before {
        let numeric = binding.nodes.get(old.bounds().0).ok_or_else(|| Error::Conflict("native object identity missing".into()))?;
        let node = tree.children().find(|node| is_shape(*node) && properties(*node).and_then(|node| node.attribute("id")) == Some(numeric)).ok_or_else(|| Error::Conflict("native object moved outside its container".into()))?;
        if let Some(new) = after.iter().find(|element| element.bounds().0 == old.bounds().0) { patch_element(xml, node, old, new, ids, theme, binding, resources, scale, edits)?; }
        else { edits.push((node.range(), String::new())); }
    }
    let mut inserted = String::new();
    for element in after.iter().filter(|element| !before.iter().any(|old| old.bounds().0 == element.bounds().0)) {
        inserted.push_str(&new_element(element)?);
    }
    if !inserted.is_empty() { insert_child(xml, tree, &inserted, child(tree, P, "extLst"), edits)?; }
    Ok(())
}

/// Writes the shapes of a slide or a group in another order. `fragments` has the XML of each one in `new`. The deck does not have everything that stands
/// between them, such as SmartArt or an equation. That goes on standing on the shape that it stood on, or on the next one below that was not moved. If all of
/// them were moved, as many as before are below it, but none that it was below and that was not moved.
fn stacked(xml: &str, tree: Node<'_, '_>, binding: &NativePart, old: &[&str], new: &[&str], fragments: Vec<String>, edits: &mut Edits) -> Result<()> {
    let places: Vec<_> = tree.children().filter(|node| node.is_element() && !["nvGrpSpPr", "grpSpPr", "extLst"].iter().any(|name| node.has_tag_name((P, *name)))).collect();
    if places.is_empty() { return insert_child(xml, tree, &fragments.concat(), child(tree, P, "extLst"), edits); }
    let steady = steady(old, new);
    let known = |node: Node<'_, '_>| properties(node).filter(|_| is_shape(node)).and_then(|node| node.attribute("id")).and_then(|numeric| old.iter().copied().find(|id| binding.nodes.get(*id).is_some_and(|id| id == numeric)));
    let lowest = new.iter().position(|id| steady.contains(id)).unwrap_or(0);
    // The places that those shapes have now that are left, from the lowest one.
    let mut slots = new.iter().enumerate().filter(|(_, id)| old.contains(id)).map(|(place, _)| place);
    // What the deck does not have, by the number of shapes that it stands on.
    let mut unread = vec![String::new(); new.len() + 1];
    let (mut below, mut stands) = (0, false);
    for node in &places {
        let Some(id) = known(*node) else { unread[below].push_str(&xml[node.range()]); continue; };
        let Some(place) = new.iter().position(|other| *other == id) else { continue; };
        let slot = slots.next().unwrap_or(place);
        if steady.contains(id) { (below, stands) = (place + 1, true); } else if !stands { below = lowest.min(slot + 1); }
    }
    let pieces = std::iter::once(String::new()).chain(fragments).zip(unread).map(|(shape, above)| shape + &above).collect();
    refill(&places, pieces, edits);
    Ok(())
}

/// The shapes that were not moved, so that they kept their order among each other. The others are as few as possible. If there is a choice, a shape between two that
/// changed places was not moved, and of two neighbours that did it is the upper one that went down: what stands on both of them stays on top then.
fn steady<'a>(old: &[&'a str], new: &[&str]) -> BTreeSet<&'a str> {
    let kept: Vec<_> = old.iter().filter_map(|id| new.iter().position(|other| other == id).map(|place| (*id, place))).collect();
    // One more shape counts more than any number of those that have as many below them as before.
    let worth: Vec<_> = kept.iter().enumerate().map(|(index, (_, place))| kept.len() + 1 + usize::from(kept.iter().filter(|(_, other)| other < place).count() == index)).collect();
    // What a shape and those above it come to at most, if the shape itself was not moved.
    let mut most = worth.clone();
    for index in (0..kept.len()).rev() {
        most[index] += (index + 1..kept.len()).filter(|above| kept[*above].1 > kept[index].1).map(|above| most[above]).max().unwrap_or(0);
    }
    let (mut left, mut last) = (most.iter().copied().max().unwrap_or(0), None);
    kept.iter().enumerate().filter(|(index, (_, place))| {
        let stays = most[*index] == left && last.is_none_or(|last| *place > last);
        if stays { left -= worth[*index]; last = Some(*place); }
        stays
    }).map(|(_, (id, _))| *id).collect()
}

/// The XML of an element that the part does not have yet.
fn new_element(element: &Element, ids: &BTreeMap<&str, usize>, theme: &crate::design::Theme, resources: &PartResources, scale: (f64, f64)) -> Result<String> {
    let xml = remap_resources(scaled_element(element, ids, theme, scale)?, &resources.mapping)?;
    match &resources.texts { Some(around) => crate::native_text::compose(xml, element, around), None => Ok(xml) }
}

pub(crate) fn patch_part(package: &mut Package, binding: &NativePart, before: &[Element], after: &[Element], theme: &crate::design::Theme, name: Option<&str>, background: Option<Option<&str>>, scale: (f64, f64)) -> Result<()> {
    patch_part_with(package, binding, before, after, theme, name, background, scale, BTreeMap::new(), None)
}

fn patch_part_with(package: &mut Package, binding: &NativePart, before: &[Element], after: &[Element], theme: &crate::design::Theme, name: Option<&str>, background: Option<Option<&str>>, scale: (f64, f64), managed: BTreeMap<String, bool>, texts: Option<PartTexts<'_>>) -> Result<()> {
    let xml = package.text(&binding.path)?.to_owned(); let document = parse(&xml)?;
    let common = child(document.root_element(), P, "cSld").ok_or_else(|| Error::Invalid("common slide data missing".into()))?;
    let tree = child(common, P, "spTree").ok_or_else(|| Error::Invalid("shape tree missing".into()))?;
    let mut maximum = binding.nodes.values().filter_map(|value| value.parse::<usize>().ok()).max().unwrap_or(1);
    let mut ids: BTreeMap<&str, usize> = binding.nodes.iter().map(|(id, value)| value.parse().map(|number| (id.as_str(), number)).map_err(|_| Error::Invalid("shape ID is not numeric".into()))).collect::<Result<_>>()?;
    for element in crate::model::element_list(after) { if !ids.contains_key(element.bounds().0) { maximum = maximum.checked_add(1).filter(|value| *value <= u32::MAX as usize).ok_or_else(|| Error::Limit("native shape IDs exhausted".into()))?; ids.insert(element.bounds().0, maximum); } }
    let _scope = crate::native::enter_part_color_map(package, &binding.path);
    let _palette = crate::native_color::Palette::enter_opt(texts.as_ref().filter(|texts| texts.reading == crate::reading::Reading::Second).map(|texts| texts.styles.looks.palette(package, &binding.path, theme)));
    let mapping = resource_changes(package, binding, before, after, &ids)?;
    let texts = texts.map(|texts| crate::native_text::Surroundings { styles: texts.styles, package: &*package, path: &binding.path, scale, page: texts.page, styled: texts.reading == crate::reading::Reading::Second, moved: texts.moved, templates: texts.templates });
    let drawn = before.iter().filter(|element| managed.get(element.bounds().0) == Some(&true)).flat_map(|element| crate::model::element_list(std::slice::from_ref(element))).map(|element| element.bounds().0.to_owned()).collect();
    let resources = PartResources { mapping, hyperlinks: crate::native::hyperlink_targets(package, &binding.path)?, managed, drawn, texts };
    let mut edits = Vec::new();
    if let Some(name) = name { set_attribute(&xml, common, "name", name, &mut edits)?; }
    if let Some(background) = background {
        let old = child(common, P, "bg");
        if let Some(shade) = background {
            let generated = crate::pptx::xml("p:bg", |writer| { writer.start_element("p:bgPr"); crate::pptx::color(writer, shade); crate::pptx::empty(writer, "a:effectLst", &[]); writer.end_element(); });
            let generated = encode_scheme_colors(String::from_utf8(generated).map_err(|_| Error::Invalid("background XML".into()))?, crate::design::ColorMap::scoped())?;
            if let Some(old) = old { edits.push((old.range(), generated)); } else { insert_child(&xml, common, &generated, Some(tree), &mut edits)?; }
        } else if crate::native::synthesized_bg(package, &binding.path).is_some() {
            return Err(Error::Unsupported("native color map override remaps the inherited background".into()));
        } else if let Some(old) = old { edits.push((old.range(), String::new())); }
    }
    patch_elements(&xml, tree, before, after, &ids, theme, binding, &resources, scale, &mut edits)?;
    if !edits.is_empty() { package.replace_part(&binding.path, apply(xml, edits)?)?; }
    Ok(())
}

pub(crate) fn patch_theme(package: &mut Package, path: &str, before: &crate::design::Theme, after: &crate::design::Theme) -> Result<()> {
    if equal(before, after)? { return Ok(()); }
    let xml = package.text(path)?.to_owned(); let document = parse(&xml)?; let root = document.root_element(); let mut edits = Vec::new();
    if before.name != after.name { set_attribute(&xml, root, "name", &after.name, &mut edits)?; }
    let elements = child(root, A, "themeElements").ok_or_else(|| Error::Unsupported("theme elements missing".into()))?;
    let scheme = child(elements, A, "clrScheme").ok_or_else(|| Error::Unsupported("theme colors missing".into()))?;
    for key in crate::design::COLOR_KEYS {
        if before.colors[key] != after.colors[key] {
            let parent = child(scheme, A, key).ok_or_else(|| Error::Unsupported("theme color missing".into()))?;
            let entry = parent.children().find(|node| node.is_element()).ok_or_else(|| Error::Unsupported("theme color missing".into()))?;
            // `lastClr` of a system color only says what its name stood for when the file was saved: the name counts. What the file changes of the old
            // color (`a:lumMod`) would change the new one too. How opaque it is stays: the deck does not say that.
            let opacity = |node: &Node<'_, '_>| node.tag_name().namespace() == Some(A) && matches!(node.tag_name().name(), "alpha" | "alphaMod" | "alphaOff");
            if entry.has_tag_name((A, "srgbClr")) && entry.children().all(|node| !node.is_element() || opacity(&node)) {
                set_attribute(&xml, entry, "val", &after.colors[key], &mut edits)?;
            } else {
                let kept: String = entry.children().filter(opacity).map(|node| &xml[node.range()]).collect();
                let end = if kept.is_empty() { "/>".to_owned() } else { format!(">{kept}</a:srgbClr>") };
                edits.push((entry.range(), format!("<a:srgbClr xmlns:a=\"{A}\" val=\"{}\"{end}", after.colors[key])));
            }
        }
    }
    if !equal(&before.fonts, &after.fonts)? {
        use crate::theme_fonts::{FontGroup, FontScript, UnsetFont};
        let scheme = child(elements, A, "fontScheme").ok_or_else(|| Error::Unsupported("theme font scheme missing".into()))?;
        for group in FontGroup::ALL {
            let collection = child(scheme, A, group.element()).ok_or_else(|| Error::Unsupported("theme font collection missing".into()))?;
            let mut missing: Vec<(FontScript, &str)> = Vec::new();
            for script in FontScript::ALL {
                let (was, state) = (before.fonts.unset.state(group, script), after.fonts.unset.state(group, script));
                let (old, new) = (before.fonts.family(group, script), after.fonts.family(group, script));
                // A name that changed is written, and so is one an edit gave to a slot the file leaves unspecified, even when it is the name
                // AISlide showed for it. A slot the deck still lists as unspecified keeps the file's own empty or missing element, and a
                // font the file specifies is never emptied.
                if old == new && !(was.is_some() && state == Some(UnsetFont::Written)) { continue; }
                match child(collection, A, script.element()) {
                    Some(font) => {
                        set_attribute(&xml, font, "typeface", new, &mut edits)?;
                        // These say how the former typeface looks, for a program that does not have it and takes a similar one.
                        for attribute in font.attributes().filter(|attribute| matches!(attribute.name(), "panose" | "pitchFamily" | "charset")) { edits.push((attribute.range(), String::new())); }
                    }
                    None => missing.push((script, new)),
                }
            }
            if missing.is_empty() { continue; }
            let prefix = collection.lookup_prefix(A).unwrap_or("");
            let fragment = |script: FontScript, text: &str| {
                let name = if prefix.is_empty() { script.element().to_owned() } else { format!("{prefix}:{}", script.element()) };
                format!("<{name} typeface=\"{}\"/>", quick_xml::escape::escape(text))
            };
            if collection.children().all(|node| !node.is_element()) {
                // A collection without children is expanded once, which one edit per slot would overlap.
                let children: String = missing.iter().map(|(script, text)| fragment(*script, text)).collect();
                insert_child(&xml, collection, &children, None, &mut edits)?;
                continue;
            }
            for (script, text) in missing {
                // a font collection lists latin, ea and cs in this order, then script-specific fonts and extensions
                let next = collection.children().find(|node| node.is_element() && (match script {
                    FontScript::Latin => node.has_tag_name((A, "ea")) || node.has_tag_name((A, "cs")),
                    FontScript::EastAsian => node.has_tag_name((A, "cs")),
                    FontScript::ComplexScript => false,
                } || node.has_tag_name((A, "font")) || node.has_tag_name((A, "extLst"))));
                insert_child(&xml, collection, &fragment(script, text), next, &mut edits)?;
            }
        }
    }
    package.replace_part(path, apply(xml, edits)?)
}

/// Writes the title into the properties of the file, and answers whether these have one.
pub(crate) fn rename_presentation(package: &mut Package, title: &str) -> Result<bool> {
    let paths: Vec<_> = package.parts().keys().filter(|path| path.starts_with("docProps/") && path.ends_with(".xml")).cloned().collect();
    for path in paths {
        let xml = package.text(&path)?.to_owned(); let parsed = parse(&xml)?;
        if let Some(node) = parsed.descendants().find(|node| node.has_tag_name(("http://purl.org/dc/elements/1.1/", "title"))) {
            if node.children().any(|child| child.is_element()) { return Err(Error::Unsupported("complex native title metadata".into())); }
            let mut edits = Vec::new(); let mut written = false;
            for text in node.children().filter(|child| child.is_text()) { edits.push((text.range(), if written { String::new() } else { written = true; quick_xml::escape::escape(title).into_owned() })); }
            if !written { insert_child(&xml, node, &quick_xml::escape::escape(title), None, &mut edits)?; }
            package.replace_part(&path, apply(xml, edits)?)?;
            return Ok(true);
        }
    }
    Ok(false)
}

fn unused_notes_path(package: &Package, stem: &str) -> Result<String> {
    let types = parse(package.text("[Content_Types].xml")?)?;
    let mut taken: BTreeSet<_> = package.part_names().into_iter().map(str::to_ascii_lowercase).collect();
    taken.extend(types.root_element().children().filter_map(|node| node.attribute("PartName").map(|name| name.trim_start_matches('/').to_ascii_lowercase())));
    for number in 1..=taken.len() + 1 {
        let path = format!("{stem}{number}.xml");
        if !taken.contains(&path.to_ascii_lowercase()) && !taken.contains(&relations_path(&path).to_ascii_lowercase()) { return Ok(path); }
    }
    Err(Error::Limit("native notes part names exhausted".into()))
}

fn add_notes_type(package: &mut Package, path: &str, kind: &str) -> Result<()> {
    let xml = package.text("[Content_Types].xml")?.to_owned(); let parsed = parse(&xml)?;
    let mut edits = Vec::new();
    insert_child(&xml, parsed.root_element(), &format!("<Override xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\" PartName=\"/{}\" ContentType=\"{kind}\"/>", quick_xml::escape::escape(path)), None, &mut edits)?;
    package.replace_part("[Content_Types].xml", apply(xml, edits)?)
}

fn add_notes_relation(package: &mut Package, source: &str, kind: &str, target: &str) -> Result<String> {
    let path = relations_path(source);
    let exists = package.part_names().contains(path.as_str());
    let xml = if exists { package.text(&path)?.to_owned() } else { format!("<Relationships xmlns=\"{}\"/>", crate::native::REL) };
    let parsed = parse(&xml)?;
    let taken: BTreeSet<_> = parsed.root_element().children().filter_map(|node| node.attribute("Id")).collect();
    let id = (1..=taken.len() + 1).map(|number| format!("rIdAislideNotes{number}")).find(|id| !taken.contains(id.as_str())).ok_or_else(|| Error::Limit("native notes relationship IDs exhausted".into()))?;
    let mut edits = Vec::new();
    insert_child(&xml, parsed.root_element(), &format!("<Relationship xmlns=\"{}\" Id=\"{id}\" Type=\"{}/{kind}\" Target=\"/{}\"/>", crate::native::REL, crate::native::R, quick_xml::escape::escape(target)), None, &mut edits)?;
    let data = apply(xml, edits)?;
    if exists { package.replace_part(&path, data)?; } else { package.add_part(path, data)?; }
    Ok(id)
}

fn notes_template(slide: &crate::model::Slide, deck: &Deck) -> Result<Package> {
    let blank = crate::model::Slide { elements: Vec::new(), layout_id: None, native_source_id: None, review: None, ..slide.clone() };
    let mut pkg = Package::open(crate::pptx::export_pptx(&Deck { slides: vec![blank], design: None, ..deck.clone() })?)?;
    if let Ok(xml) = pkg.text("ppt/notesSlides/notesSlide1.xml").map(str::to_owned) { pkg.replace_part("ppt/notesSlides/notesSlide1.xml", encode_scheme_colors(xml, crate::design::ColorMap::scoped())?.into_bytes())?; }
    Ok(pkg)
}

fn ensure_notes_master(package: &mut Package, main: &str, generated: &Package) -> Result<String> {
    let masters = crate::pptx::relationship_targets(package, main, "notesMaster")?;
    if masters.len() > 1 { return Err(Error::Unsupported("multiple native notes masters are preserved".into())); }
    let master = if let Some(master) = masters.into_values().next() { master } else {
        let path = unused_notes_path(package, "ppt/notesMasters/aislide-notes-master-")?;
        let theme = unused_notes_path(package, "ppt/theme/aislide-notes-theme-")?;
        package.add_part(path.clone(), generated.part("ppt/notesMasters/notesMaster1.xml")?.to_vec())?;
        package.add_part(theme.clone(), generated.part("ppt/theme/theme2.xml")?.to_vec())?;
        add_notes_type(package, &path, "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml")?;
        add_notes_type(package, &theme, "application/vnd.openxmlformats-officedocument.theme+xml")?;
        add_notes_relation(package, &path, "theme", &theme)?;
        let relation = add_notes_relation(package, main, "notesMaster", &path)?;
        let xml = package.text(main)?.to_owned(); let parsed = parse(&xml)?; let root = parsed.root_element();
        let entry = format!("<p:notesMasterId xmlns:p=\"{P}\" xmlns:r=\"{}\" r:id=\"{relation}\"/>", crate::native::R);
        let mut edits = Vec::new();
        if let Some(list) = child(root, P, "notesMasterIdLst") {
            if list.children().any(|node| node.has_tag_name((P, "notesMasterId"))) { return Err(Error::Unsupported("unresolved native notes master identity".into())); }
            insert_child(&xml, list, &entry, None, &mut edits)?;
        } else {
            let before = root.children().find(|node| node.is_element() && !node.has_tag_name((P, "sldMasterIdLst")));
            insert_child(&xml, root, &format!("<p:notesMasterIdLst xmlns:p=\"{P}\">{entry}</p:notesMasterIdLst>"), before, &mut edits)?;
        }
        package.replace_part(main, apply(xml, edits)?)?;
        path
    };
    Ok(master)
}

fn create_notes(package: &mut Package, main: &str, slide_path: &str, slide: &crate::model::Slide, deck: &Deck) -> Result<()> {
    let generated = notes_template(slide, deck)?;
    let master = ensure_notes_master(package, main, &generated)?;
    let path = unused_notes_path(package, "ppt/notesSlides/aislide-notes-")?;
    package.add_part(path.clone(), generated.part("ppt/notesSlides/notesSlide1.xml")?.to_vec())?;
    add_notes_type(package, &path, "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml")?;
    add_notes_relation(package, &path, "notesMaster", &master)?;
    add_notes_relation(package, &path, "slide", slide_path)?;
    add_notes_relation(package, slide_path, "notesSlide", &path)?;
    Ok(())
}

fn notes_paragraph(xml: &str, paragraph: Node<'_, '_>, text: &str) -> Result<String> {
    let mut edits = Vec::new();
    let runs: Vec<_> = paragraph.children().filter(|node| node.has_tag_name((A, "r"))).collect();
    if let Some((run, others)) = runs.split_first() {
        // PowerPoint begins another run where the writing system changes. The line has the look of its first one.
        edits.extend(others.iter().map(|other| (other.range(), String::new())));
        let node = child(*run, A, "t").ok_or_else(|| Error::Unsupported("native notes run has no text".into()))?;
        let escaped = quick_xml::escape::escape(text);
        let mut written = false;
        for child in node.children().filter(|node| node.is_text()) {
            edits.push((child.range(), if written { String::new() } else { written = true; escaped.to_string() }));
        }
        if !written { insert_child(xml, node, &escaped, None, &mut edits)?; }
    } else {
        let run = format!("<a:r xmlns:a=\"{A}\"><a:t>{}</a:t></a:r>", quick_xml::escape::escape(text));
        insert_child(xml, paragraph, &run, child(paragraph, A, "endParaRPr"), &mut edits)?;
    }
    edited_fragment(xml, paragraph, edits)
}

fn replace_notes_text(xml: &str, body: Node<'_, '_>, text: &str, edits: &mut Edits) -> Result<()> {
    let paragraphs: Vec<_> = body.children().filter(|node| node.has_tag_name((A, "p"))).collect();
    let lines: Vec<_> = text.split('\n').collect();
    for paragraph in &paragraphs {
        let runs: Vec<_> = paragraph.children().filter(|node| node.has_tag_name((A, "r"))).collect();
        let texts = paragraph.descendants().filter(|node| node.has_tag_name((A, "t"))).count();
        // Only what says how the words look can go with a run.
        let more = |run: &Node<'_, '_>| run.descendants().skip(1).filter(|node| node.is_element()).any(|node| node.has_tag_name((A, "hlinkClick")) || node.has_tag_name((A, "hlinkMouseOver")) || node.has_tag_name((A, "extLst")) || node.parent() == Some(*run) && !node.has_tag_name((A, "rPr")) && !node.has_tag_name((A, "t")));
        if runs.len() > 1 && runs.iter().any(more) || texts != runs.len()
            || runs.iter().any(|run| child(*run, A, "t").is_none_or(|node| node.children().any(|child| child.is_element())))
            || paragraph.children().filter(|node| node.is_element()).any(|node| node.tag_name().namespace() != Some(A) || !["pPr", "r", "endParaRPr"].contains(&node.tag_name().name()))
            || paragraph.descendants().any(|node| node.has_tag_name((A, "fld")) || node.has_tag_name((A, "br"))) {
            return Err(Error::Unsupported("mixed-run or field notes are preserved; this text change cannot be represented safely".into()));
        }
    }
    if lines.len() != paragraphs.len() && paragraphs.iter().any(|paragraph| paragraph.descendants().filter(|node| node.is_element()).any(|node| node.tag_name().namespace() != Some(A) || node.has_tag_name((A, "extLst")))) {
        return Err(Error::Unsupported("notes paragraph extensions are preserved; paragraph count changes are not supported".into()));
    }
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let said: String = paragraph.descendants().filter(|node| node.has_tag_name((A, "t"))).filter_map(|node| node.text()).collect();
        if lines.get(index) == Some(&said.as_str()) { continue; }
        edits.push((paragraph.range(), if let Some(line) = lines.get(index) { notes_paragraph(xml, *paragraph, line)? } else { String::new() }));
    }
    let mut added = String::new();
    for line in lines.iter().skip(paragraphs.len()) {
        if let Some(prototype) = paragraphs.last() { added.push_str(&notes_paragraph(xml, *prototype, line)?); }
        else { added.push_str(&format!("<a:p xmlns:a=\"{A}\"><a:r><a:t>{}</a:t></a:r></a:p>", quick_xml::escape::escape(*line))); }
    }
    if !added.is_empty() {
        if let Some(last) = paragraphs.last() { let position = last.range().end; edits.push((position..position, added)); }
        else { insert_child(xml, body, &added, None, edits)?; }
    }
    Ok(())
}

fn patch_notes(package: &mut Package, main: &str, slide_path: &str, slide: &crate::model::Slide, deck: &Deck) -> Result<()> {
    let targets = crate::pptx::relationship_targets(package, slide_path, "notesSlide")?;
    if targets.len() > 1 { return Err(Error::Unsupported("multiple native notes parts are preserved".into())); }
    let Some(path) = targets.values().next() else { return create_notes(package, main, slide_path, slide, deck); };
    for other in crate::pptx::slide_paths(package)?.iter().filter(|other| other.as_str() != slide_path) {
        if crate::pptx::relationship_targets(package, other, "notesSlide")?.values().any(|target| target == path) {
            return Err(Error::Unsupported("shared notes parts are preserved; editing one slide must not change another".into()));
        }
    }
    let xml = package.text(path)?.to_owned();
    let parsed = parse(&xml)?;
    let placeholders = parsed.descendants().filter(|node| node.has_tag_name((P, "sp")))
        .filter(|node| child(*node, P, "nvSpPr").and_then(|node| child(node, P, "nvPr")).and_then(|node| child(node, P, "ph")).is_some_and(|node| node.attribute("type") == Some("body")))
        .collect::<Vec<_>>();
    if placeholders.len() > 1 { return Err(Error::Unsupported("notes require at most one body placeholder".into())); }
    let mut edits = Vec::new();
    if let Some(body) = placeholders.first().and_then(|node| child(*node, P, "txBody")) {
        if slide.notes_paragraphs.is_empty() { replace_notes_text(&xml, body, &slide.notes, &mut edits)?; }
        else {
            let previous = crate::native::read_rich_paragraphs_with_limit(body, &Default::default(), &Default::default(), 8000)?;
            let generated = notes_template(slide, deck)?;
            let template = generated.text("ppt/notesSlides/notesSlide1.xml")?;
            let parsed = parse(template)?;
            let next_body = parsed.descendants().find(|node| node.has_tag_name((P, "txBody"))).ok_or_else(|| Error::Invalid("generated rich notes missing".into()))?;
            let originals: Vec<_> = body.children().filter(|node| node.has_tag_name((A, "p"))).collect();
            let next: Vec<_> = next_body.children().filter(|node| node.has_tag_name((A, "p"))).collect();
            // A paragraph of which neither the file nor the edit says how far its lines are apart stays so.
            let open = |index: usize| slide.notes_paragraphs.get(index).is_some_and(|paragraph| paragraph.line_spacing.is_none());
            let written = |paragraph: String, index: usize, old: Option<&Node<'_, '_>>| match old.filter(|_| open(index)) { Some(old) => without_spacing(paragraph, *old, crate::rich_text::OPEN), None => Ok(paragraph) };
            for (index, paragraph) in originals.iter().enumerate() {
                if previous.get(index) == slide.notes_paragraphs.get(index) { continue; }
                if let (Some(previous), Some(next)) = (previous.get(index), slide.notes_paragraphs.get(index)) {
                    if crate::fields::patch_paragraph_cache(&xml, *paragraph, previous, next, &mut edits)? { continue; }
                }
                if validate_rich_style(*paragraph, &BTreeMap::new()).is_err() || paragraph.descendants().any(|node| node.has_tag_name((A, "hlinkClick"))) { return Err(Error::Unsupported("notes paragraph fields, links or unmodeled styles are preserved".into())); }
                let replacement = if let Some(next) = next.get(index) {
                    let mut replacement = fragment(template, *next);
                    if let Some(end) = child(*paragraph, A, "endParaRPr") {
                        let parsed = parse(&replacement)?;
                        let range = child(parsed.root_element(), A, "endParaRPr").map(|node| node.range());
                        if let Some(range) = range { replacement.replace_range(range, &crate::native_design::isolated_row(&xml, end)?); }
                    }
                    written(replacement, index, Some(paragraph))?
                } else { String::new() };
                edits.push((paragraph.range(), replacement));
            }
            if next.len() > originals.len() {
                let added = next.iter().enumerate().skip(originals.len()).map(|(index, node)| written(fragment(template, *node), index, originals.last())).collect::<Result<String>>()?;
                if let Some(last) = originals.last() { let position = last.range().end; edits.push((position..position, added)); }
                else { insert_child(&xml, body, &added, None, &mut edits)?; }
            }
        }
    } else {
        let generated = notes_template(slide, deck)?;
        let template = generated.text("ppt/notesSlides/notesSlide1.xml")?; let document = parse(template)?;
        let shape = document.descendants().find(|node| node.has_tag_name((P, "sp"))).ok_or_else(|| Error::Invalid("generated notes placeholder missing".into()))?;
        if let Some(placeholder) = placeholders.first() {
            let body = child(shape, P, "txBody").ok_or_else(|| Error::Invalid("generated notes body missing".into()))?;
            insert_child(&xml, *placeholder, &fragment(template, body), child(*placeholder, P, "extLst"), &mut edits)?;
        } else {
            let tree = child(parsed.root_element(), P, "cSld").and_then(|node| child(node, P, "spTree")).ok_or_else(|| Error::Unsupported("native notes shape tree missing".into()))?;
            let maximum = parsed.descendants().filter(|node| node.has_tag_name((P, "cNvPr"))).filter_map(|node| node.attribute("id").and_then(|id| id.parse::<u32>().ok())).max().unwrap_or(1);
            let id = maximum.checked_add(1).ok_or_else(|| Error::Limit("native notes shape IDs exhausted".into()))?;
            let shape = fragment(template, shape); let document = parse(&shape)?;
            let mut local = Vec::new(); set_attribute(&shape, properties(document.root_element()).ok_or_else(|| Error::Invalid("generated notes identity missing".into()))?, "id", &id.to_string(), &mut local)?;
            let shape = edited_fragment(&shape, document.root_element(), local)?;
            insert_child(&xml, tree, &shape, child(tree, P, "extLst"), &mut edits)?;
        }
    }
    package.replace_part(path, apply(xml, edits)?)
}

/// What a save has made of the design: the path of the presentation part, the EMU of a pixel, and the parts of the masters and layouts. `levels` has how many times as
/// large their texts are on another page (`canvas::text_factor`), and the masters that give more of it to their texts than the model has.
pub(crate) struct DesignParts { pub main: String, pub scale: (f64, f64), pub topology: Topology, levels: (f64, BTreeSet<String>) }

fn designs<'a>(original: &'a NativeDeck, deck: &'a Deck) -> Result<(&'a Design, &'a Design)> {
    let old = original.deck.design.as_ref().ok_or_else(|| Error::Unsupported("native design missing".into()))?;
    let design = deck.design.as_ref().ok_or_else(|| Error::Unsupported("native design cannot be detached".into()))?;
    Ok((old, design))
}

/// `managed` names the managed parts, by the slide and the element that they are in `original`, and tells whether their XML may be written anew.
/// `slides` has those slides of `deck` that the file shows otherwise than `original` does, as they are before their edits (`environment`).
pub(crate) fn save(package: &mut Package, original: &NativeDeck, slides: &BTreeMap<String, Slide>, deck: &Deck, managed: &BTreeMap<(String, String), bool>, reading: crate::reading::Reading) -> Result<Vec<u8>> {
    let parts = save_masters(package, original, deck, reading, None)?;
    save_layouts(package, original, deck, &parts, reading)?;
    save_slides(package, original, slides, deck, &parts, managed, reading)?;
    crate::provenance::remove_other_versions(package)?;
    package.save()
}

/// The first step of `save`: the page, the masters with their themes, and the parts of new layouts. `factor` says how large their texts are on this page,
/// where the caller knows it better than the deck shows it (`canvas::text_factor`).
pub(crate) fn save_masters(package: &mut Package, original: &NativeDeck, deck: &Deck, reading: crate::reading::Reading, factor: Option<f64>) -> Result<DesignParts> {
    let (old, design) = designs(original, deck)?;
    if !equal(old, design)? { crate::review::ensure_unprotected(package)?; }
    let main = crate::pptx::relationship_targets(package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
    let main = main.as_str();
    let presentation = parse(package.text(main)?)?;
    let size = child(presentation.root_element(), P, "sldSz").ok_or_else(|| Error::Invalid("slide size missing".into()))?;
    let scale = (size.attribute("cx").and_then(|value| value.parse::<f64>().ok()).unwrap_or(12192000.0) / f64::from(original.deck.width), size.attribute("cy").and_then(|value| value.parse::<f64>().ok()).unwrap_or(6858000.0) / f64::from(original.deck.height));
    if deck.width != original.deck.width || deck.height != original.deck.height { crate::canvas::write_page(package, main, deck.width, deck.height, scale)?; }
    if deck.title != original.deck.title && !rename_presentation(package, &deck.title)? { return Err(Error::Unsupported("native title metadata is missing".into())); }
    crate::native_design::patch_auxiliary(package, original, deck, main)?;
    let topology = crate::native_design::prepare(package, original, deck, main)?;
    crate::native_design::patch_themes(package, design, &topology.masters, !original.first)?;
    let same_page = (deck.width, deck.height) == (original.deck.width, original.deck.height);
    // Where both readings show a file alike, no text of it takes its look from the text styles that AISlide writes. They go along with the page there too.
    let alike = reading == crate::reading::Reading::First && !original.first;
    let follow = reading == crate::reading::Reading::Second || alike && !same_page;
    let mut levels = (if follow { factor.unwrap_or_else(|| crate::canvas::text_factor(old, design, same_page)) } else { 1.0 }, BTreeSet::new());
    for (after, binding) in design.masters.iter().zip(&topology.masters) {
        let before = old.masters.iter().find(|before| before.id == after.id);
        // Then the text of the master takes another style than the file was read with, as that of a layout does with another master.
        let moved = levels.0 != 1.0 && before.is_some() && crate::native_text::scale_levels(package, &binding.path, levels.0, alike)?;
        if moved { levels.1.insert(after.id.clone()); }
        // The text styles are read anew for each part here: the masters and the layouts change on the way.
        let styles = crate::text_styles::TextStyles::default();
        patch_part_with(package, binding, before.map(|before| before.elements.as_slice()).unwrap_or(&[]), &after.elements, crate::design::master_theme(design, &after.id), before.is_some_and(|before| before.name != after.name).then_some(after.name.as_str()), before.is_some_and(|before| before.background != after.background).then_some(Some(after.background.as_str())), scale, BTreeMap::new(), Some(PartTexts { reading, styles: &styles, moved, templates: &[], page: (deck.width, deck.height) }))?;
        crate::fields::write_part(package, &binding.path, &after.elements, Some(binding))?;
    }
    Ok(DesignParts { main: main.to_owned(), scale, topology, levels })
}

/// The second step of `save`: the layouts.
pub(crate) fn save_layouts(package: &mut Package, original: &NativeDeck, deck: &Deck, parts: &DesignParts, reading: crate::reading::Reading) -> Result<()> {
    let DesignParts { topology, scale, .. } = parts; let scale = *scale;
    let (old, design) = designs(original, deck)?;
    let masters = if reading == crate::reading::Reading::Second { crate::design::restyled_masters(Some(old), design)? } else { BTreeSet::new() };
    for (after, binding) in design.layouts.iter().zip(&topology.layouts) {
        let before = old.layouts.iter().find(|before| before.id == after.id);
        let styles = crate::text_styles::TextStyles::default();
        let scaled = before.is_some_and(|before| parts.levels.1.contains(&before.master_id));
        if scaled { crate::native_text::scale_levels(package, &binding.path, parts.levels.0, false)?; }
        // With another master, or with one that was edited, a text of the layout takes another style than the file was read with.
        let moved = scaled || reading == crate::reading::Reading::Second && before.is_some_and(|before| before.master_id != after.master_id || masters.contains(&after.master_id));
        let templates = design.master_of(after).filter(|_| moved).map_or(&[][..], |master| &master.elements);
        patch_part_with(package, binding, before.map(|before| before.elements.as_slice()).unwrap_or(&[]), &after.elements, crate::design::master_theme(design, &after.master_id), before.is_some_and(|before| before.name != after.name).then_some(after.name.as_str()), before.is_some_and(|before| before.background != after.background).then_some(after.background.as_deref()), scale, BTreeMap::new(), Some(PartTexts { reading, styles: &styles, moved, templates, page: (deck.width, deck.height) }))?;
        crate::fields::write_part(package, &binding.path, &after.elements, Some(binding))?;
        // A layout this save adds was generated with the setting.
        if before.is_some_and(|before| before.hides_master() != after.hides_master()) {
            let xml = package.text(&binding.path)?.to_owned(); let document = parse(&xml)?; let mut edits = Vec::new(); set_attribute(&xml, document.root_element(), "showMasterSp", if after.hides_master() { "0" } else { "1" }, &mut edits)?; package.replace_part(&binding.path, apply(xml, edits)?)?;
        }
    }
    Ok(())
}

/// The last step of `save`: the slides, and what the edits leave behind.
fn save_slides(package: &mut Package, original: &NativeDeck, slides: &BTreeMap<String, Slide>, deck: &Deck, parts: &DesignParts, managed: &BTreeMap<(String, String), bool>, reading: crate::reading::Reading) -> Result<()> {
    let DesignParts { main, scale, topology, .. } = parts; let scale = *scale;
    let (old, design) = designs(original, deck)?;
    if let Some(slide) = deck.slides.iter().find(|slide| !slide.notes.is_empty() && slide.native_source_id.is_none() && !original.slides.iter().any(|binding| binding.id == slide.id)) {
        ensure_notes_master(package, main, &crate::design::ColorMap::default().scope(|| notes_template(slide, deck))?)?;
    }
    for (after, binding) in design.layouts.iter().zip(&topology.layouts) {
        if (after.background.is_none() && crate::native::synthesized_bg(package, &binding.path).is_some())
            || (master_artwork_changed(old, design, &after.master_id)
                && topology.masters.iter().find(|m| m.id == after.master_id).is_some_and(|master| crate::native::layout_remaps_master_artwork(package, &binding.path, &master.path))) {
            return Err(Error::Unsupported("native color map override remaps the inherited background or artwork".into()));
        }
        if after.background.is_some() && lacks_own_background(package, &binding.path) && master_background_changed(old, design, &after.master_id) {
            patch_part(package, binding, &after.elements, &after.elements, crate::design::master_theme(design, &after.master_id), None, Some(after.background.as_deref()), scale)?;
        }
    }
    let bindings = crate::native_slides::prepare(package, original, deck, main, scale, &topology.layouts, reading)?;
    let styles = crate::text_styles::TextStyles::default();
    let restyled = if reading == crate::reading::Reading::Second { crate::design::restyled_layouts(Some(old), Some(design))? } else { BTreeSet::new() };
    for (after, binding) in deck.slides.iter().zip(&bindings) {
        let source = after.native_source_id.as_deref().unwrap_or(&after.id);
        let Some(before) = slides.get(&after.id).or_else(|| original.deck.slides.iter().find(|slide| slide.id == source)) else { continue };
        // Whoever reads the refusal has to know which slide it is about.
        let at = |error: Error| match error {
            Error::Unsupported(message) if !message.starts_with("slide_id ") => Error::Unsupported(format!("slide_id {}: {message}", after.id)),
            error => error,
        };
        let layout = design.layout_or_first(after.layout_id.as_deref());
        let lid = layout.map(|layout| &layout.id);
        if before.layout_id != after.layout_id {
            let path = lid.and_then(|id| topology.layouts.iter().find(|part| &part.id == id)).map(|part| &part.path).ok_or_else(|| Error::Unsupported("native slide layout missing".into()))?;
            place_slide(package, binding, &before.elements, path).map_err(at)?;
        }
        if before.notes != after.notes || before.notes_paragraphs != after.notes_paragraphs {
            let _notes_scope = crate::pptx::relationship_targets(package, &binding.path, "notesSlide")?.into_values().next().or_else(|| crate::pptx::relationship_targets(package, main, "notesMaster").ok()?.into_values().next()).map_or_else(|| crate::design::ColorMap::default().enter(), |p| crate::native::enter_part_color_map(package, &p));
            patch_notes(package, main, &binding.path, after, deck).map_err(at)?;
        }
        let background_changed = before.background != after.background || before.inherit_background != after.inherit_background
            || (!after.inherit_background && lacks_own_background(package, &binding.path) && (before.layout_id != after.layout_id || layout_background_changed(old, design, lid)));
        let background = background_changed.then_some(if after.inherit_background { None } else { Some(after.background.as_str()) });
        let managed = before.elements.iter().filter_map(|element| Some((element, *managed.get(&(before.id.clone(), element.bounds().0.into()))?)))
            .flat_map(|(element, own)| crate::model::element_list(std::slice::from_ref(element)).into_iter().map(move |element| (element.bounds().0.into(), own))).collect();
        patch_part_with(package, binding, &before.elements, &after.elements, crate::design::slide_theme(after, Some(design)).unwrap_or(&design.theme), (before.title != after.title).then_some(after.title.as_str()), background, scale, managed, Some(PartTexts { reading, styles: &styles, moved: before.layout_id != after.layout_id || lid.is_some_and(|id| restyled.contains(id)), templates: layout.map_or(&[], |layout| layout.elements.as_slice()), page: (deck.width, deck.height) })).map_err(at)?;
        if before.hide_master_graphics != after.hide_master_graphics {
            let xml = package.text(&binding.path)?.to_owned(); let document = parse(&xml)?; let mut edits = Vec::new(); set_attribute(&xml, document.root_element(), "showMasterSp", if after.hide_master_graphics { "0" } else { "1" }, &mut edits)?; package.replace_part(&binding.path, apply(xml, edits)?)?;
        }
        if (after.inherit_background && crate::native::synthesized_bg(package, &binding.path).is_some()) || slide_inherits_remapped_artwork(package, binding, before, after, old, design, topology, lid) {
            return Err(Error::Unsupported("native color map override remaps the inherited background or artwork".into()));
        }
    }
    crate::native_design::remove_deleted(package, original, topology)?;
    crate::review::save_end(package, original, deck, &bindings)?;
    crate::fonts::write_native(package, main, &original.deck.embedded_fonts, deck)?;
    crate::former_content::settle(package, false)
}

/// Whether the part at `path` has no `p:bg` of its own, so its background is inherited from an ancestor.
fn lacks_own_background(package: &Package, path: &str) -> bool {
    !crate::native::doc(package, path).is_some_and(|document| crate::native::bg_node(document.root_element()).is_some())
}

fn master_background_changed(old: &Design, new: &Design, master_id: &str) -> bool {
    old.masters.iter().find(|m| m.id == master_id).zip(new.masters.iter().find(|m| m.id == master_id))
        .is_some_and(|(before, after)| before.background != after.background)
}

/// A master that is unmatched or whose background or elements differ counts as changed, so callers fail closed.
fn master_artwork_changed(old: &Design, new: &Design, master_id: &str) -> bool {
    old.masters.iter().find(|m| m.id == master_id).zip(new.masters.iter().find(|m| m.id == master_id))
        .is_none_or(|(before, after)| before.background != after.background || !equal(&before.elements, &after.elements).unwrap_or(false))
}

/// A layout that is new, or whose master, background, elements or view of its master differ, counts as changed.
fn layout_artwork_changed(old: &Design, layout: &SlideLayout) -> bool {
    old.layouts.iter().find(|l| l.id == layout.id)
        .is_none_or(|before| (&before.master_id, &before.background, before.hides_master()) != (&layout.master_id, &layout.background, layout.hides_master()) || !equal(&before.elements, &layout.elements).unwrap_or(false))
}

/// Whether the background of the slide's layout, or of that layout's master, differs from before this save.
fn layout_background_changed(old: &Design, new: &Design, layout_id: Option<&String>) -> bool {
    layout_id.and_then(|id| old.layouts.iter().find(|l| &l.id == id).zip(new.layouts.iter().find(|l| &l.id == id)))
        .is_some_and(|(before, after)| before.background != after.background || master_background_changed(old, new, &after.master_id))
}

fn slide_inheritance(slide: &Slide) -> (Option<&String>, bool, bool) { (slide.layout_id.as_ref(), slide.inherit_background, slide.hide_master_graphics) }

/// Whether this save changes what the slide inherits (its layout, background or master-graphics setting, or the layout or master artwork)
/// while the slide's color map remaps that inherited artwork. The saved colors would then differ from the model, so the save is rejected.
fn slide_inherits_remapped_artwork(package: &Package, binding: &NativePart, before: &Slide, after: &Slide, old: &Design, design: &Design, topology: &Topology, layout_id: Option<&String>) -> bool {
    let Some((layout, layout_part)) = layout_id.and_then(|id| design.layouts.iter().find(|l| &l.id == id).zip(topology.layouts.iter().find(|l| &l.id == id))) else { return false };
    (slide_inheritance(before) != slide_inheritance(after) || layout_artwork_changed(old, layout) || master_artwork_changed(old, design, &layout.master_id))
        && topology.masters.iter().find(|m| m.id == layout.master_id)
            .is_some_and(|master_part| crate::native::slide_remaps_ancestor_artwork(package, &binding.path, &layout_part.path, &master_part.path))
}

/// Puts a slide of the file on the layout at `path`. `elements` are those of the slide in the deck.
pub(crate) fn place_slide(package: &mut Package, binding: &NativePart, elements: &[Element], path: &str) -> Result<()> {
    rebase_slide_color_map(package, binding, elements, crate::native::try_part_color_map(package, path)?)?;
    let relation_path = relations_path(&binding.path); let xml = package.text(&relation_path)?.to_owned(); let document = parse(&xml)?;
    let relation = document.root_element().children().find(|node| node.attribute("Type") == Some(format!("{}/slideLayout", crate::native::R).as_str())).ok_or_else(|| Error::Invalid("slide layout relationship missing".into()))?;
    let mut edits = Vec::new(); set_attribute(&xml, relation, "Target", &format!("/{path}"), &mut edits)?;
    package.replace_part(&relation_path, apply(xml, edits)?)
}

fn rebase_slide_color_map(package: &mut Package, binding: &NativePart, elements: &[Element], new_parent_map: crate::design::ColorMap) -> Result<()> {
    let old_map = crate::native::try_part_color_map(package, &binding.path)?;
    let xml = package.text(&binding.path)?.to_owned(); let parsed = parse(&xml)?;
    let (new_map, _) = crate::native::resolve_color_map(parsed.root_element(), new_parent_map);
    if new_map == old_map { return Ok(()); }
    let common = child(parsed.root_element(), P, "cSld").ok_or_else(|| Error::Invalid("common slide data missing".into()))?;
    let proj: BTreeSet<_> = crate::model::element_list(elements).into_iter().filter_map(|e| binding.nodes.get(e.bounds().0).map(String::as_str)).collect();
    if parsed.root_element().descendants().any(|s| s.has_tag_name((A, "schemeClr")) && s.attribute("val").is_some_and(|v| new_map.resolve(v) != old_map.resolve(v)) && !(s.ancestors().any(|a| a.has_tag_name((P, "bg"))) || s.ancestors().find(|a| is_shape(*a)).and_then(properties).and_then(|p| p.attribute("id")).is_some_and(|id| proj.contains(id)))) || crate::native::has_remapped_owned(package, &binding.path, old_map, new_map) {
        return Err(Error::Unsupported("slide layout change would alter unmodeled native scheme colors".into()));
    }
    let mut edits = Vec::new();
    for attr in common.descendants().filter(|n| n.has_tag_name((A, "schemeClr"))).filter_map(|n| n.attributes().find(|a| a.namespace().is_none() && a.name() == "val")) {
        let s = old_map.resolve(attr.value());
        if new_map.resolve(attr.value()) != s { edits.push((attr.range_value(), new_map.encode(s).ok_or_else(|| Error::Unsupported("target layout color map cannot represent slide scheme color".into()))?.into())); }
    }
    if !edits.is_empty() { package.replace_part(&binding.path, apply(xml, edits)?)?; }
    Ok(())
}
