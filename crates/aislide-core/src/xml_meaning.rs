//! What the XML of a shape or of a chart says, whichever program has written it.
//!
//! PowerPoint writes every slide and every chart anew when it saves a file, also those that nobody has touched. `meaning` is the same before and after that:
//! it has no prefixes, no declarations, no order of attributes, no relationship IDs and no white space between elements, and it leaves out what
//! `is_usual`, `is_incidental` and the labels of a chart group name. These lists have what PowerPoint adds or takes away without an edit. Everything else
//! counts, also elements and attributes that AISlide does not know.

use crate::{native::{child, relations_path, A, C, P, R, REL}, package::Package, pptx::{parse, relationship_type, resolve}, Error, Result};
use roxmltree::{Attribute, Node};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const A16: &str = "http://schemas.microsoft.com/office/drawing/2014/main";
const C15: &str = "http://schemas.microsoft.com/office/drawing/2012/chart";
const C16: &str = "http://schemas.microsoft.com/office/drawing/2014/chart";
const PPT_ROW_ID_URI: &str = "{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}";
const PPT_COL_ID_URI: &str = "{9D8B030D-6E8A-4147-A177-3AD203B41FA5}";
const CREATION_ID_URI: &str = "{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}";
const UNIQUE_ID_URI: &str = "{C3380CC4-5D6E-409C-BE32-E72D297353CC}";
const LABELS_URI: &str = "{CE6537A1-D6FC-4f65-9D91-7224C49458BB}";

/// What `node` says. `resource` tells what a relationship ID stands for. The colors of the theme are read through the color map in scope.
pub(crate) fn meaning(node: Node<'_, '_>, resource: &dyn Fn(&str) -> Result<Value>) -> Result<Value> {
    read(node, node.ancestors().skip(1).any(|above| above.has_tag_name((A, "tc"))), resource)
}

fn read(node: Node<'_, '_>, in_cell: bool, resource: &dyn Fn(&str) -> Result<Value>) -> Result<Value> {
    let in_cell = in_cell || node.has_tag_name((A, "tc"));
    let (mut attributes, mut children) = (BTreeMap::new(), Vec::new());
    // PowerPoint leaves out what the body of a cell says when it is the default.
    if !(in_cell && is_default_table_cell_body_pr(node)) {
        for attribute in node.attributes().filter(|attribute| !is_usual(node, attribute)) {
            let value = match attribute.namespace() {
                // The link of an action has an empty ID.
                Some(R) if !attribute.value().is_empty() => resource(attribute.value())?,
                None if attribute.name() == "val" && node.has_tag_name((A, "schemeClr")) => json!(crate::design::color_slot(attribute.value())),
                _ => json!(attribute.value()),
            };
            attributes.insert(format!("{}:{}", attribute.namespace().unwrap_or(""), attribute.name()), value);
        }
        // White space is text only where no elements stand beside it: a separator can be a single space.
        let leaf = !node.children().any(|part| part.is_element());
        let labels_apart = is_group(node) || group_of(node).is_some();
        for part in node.children() {
            if part.is_text() {
                let text = part.text().unwrap_or("");
                if leaf || !text.trim().is_empty() { children.push(json!(text)); }
            } else if part.is_element() && !is_incidental(part) && !(labels_apart && part.has_tag_name((C, "dLbls"))) {
                children.push(read(part, in_cell, resource)?);
            }
        }
    }
    let mut value = json!({"namespace":node.tag_name().namespace(),"name":node.tag_name().name(),"attributes":attributes,"children":children});
    // PowerPoint gives every series the labels of its group and leaves the group without their format, or with labels that show nothing. So a series says
    // which labels it has in the end, and the group says nothing about them. Labels of its own that show nothing switch those of the group off.
    if let Some(group) = group_of(node) {
        let labels = child(node, C, "dLbls").or_else(|| child(group, C, "dLbls")).filter(|labels| !shows_nothing(*labels));
        value["labels"] = labels.map(|labels| read(labels, in_cell, resource)).transpose()?.unwrap_or_default();
    }
    Ok(value)
}

/// A group of series in a plot, such as `c:barChart`.
fn is_group(node: Node<'_, '_>) -> bool { node.tag_name().namespace() == Some(C) && node.tag_name().name().ends_with("Chart") && child(node, C, "ser").is_some() }

/// The group of a series.
fn group_of<'a, 'input>(node: Node<'a, 'input>) -> Option<Node<'a, 'input>> { node.parent_element().filter(|group| node.has_tag_name((C, "ser")) && is_group(*group)) }

/// Whether the labels of a chart show nothing and have no format either.
pub(crate) fn shows_nothing(labels: Node<'_, '_>) -> bool {
    labels.children().filter(|node| node.is_element() && !is_incidental(*node)).all(|node| node.tag_name().namespace() == Some(C) && node.tag_name().name().starts_with("show") && says(node, "0"))
}

/// Whether an element is only this value.
fn says(node: Node<'_, '_>, value: &str) -> bool { node.attributes().len() == 1 && node.attribute("val") == Some(value) && !node.children().any(|part| part.is_element()) }

/// The attributes that PowerPoint leaves out for their default, and the marks of its proofing.
fn is_usual(node: Node<'_, '_>, attribute: &Attribute<'_, '_>) -> bool {
    attribute.namespace().is_none() && matches!((node.tag_name().namespace(), node.tag_name().name(), attribute.name(), attribute.value()),
        (Some(A), "xfrm", "rot", "0") | (Some(P), "ph", "idx", "0") | (Some(A), "rPr" | "endParaRPr", "dirty" | "err", _))
}

/// The elements that PowerPoint adds to a slide or a chart, or takes out of it, without an edit.
fn is_incidental(node: Node<'_, '_>) -> bool {
    let Some(parent) = node.parent_element() else { return false; };
    match (node.tag_name().namespace(), node.tag_name().name()) {
        // The lock of a placeholder, and a run without text.
        (Some(A), "spLocks") => node.attributes().len() == 1 && node.attribute("noGrp") == Some("1") && !node.children().any(|part| part.is_element())
            && parent.parent_element().and_then(|shape| child(shape, P, "nvPr")).is_some_and(|own| child(own, P, "ph").is_some()),
        (Some(A), "r") => child(node, A, "t").is_some_and(|text| text.text().unwrap_or("").is_empty()),
        // What it reads where a chart does not say it.
        (Some(C), "date1904" | "noMultiLvlLbl" | "showDLblsOverMax") => says(node, "1"),
        (Some(C), "style") => says(node, "2"),
        (Some(C), "overlap" | "showLeaderLines") => says(node, "0"),
        (Some(C), "numFmt") => parent.has_tag_name((C, "catAx")) && node.attributes().len() == 2 && node.attribute("formatCode") == Some("General") && node.attribute("sourceLinked") == Some("0"),
        (Some(A | P | C), "ext") => parent.parent_element().is_some_and(|owner| is_added_extension(node, owner)),
        (Some(A | P | C), "extLst") => node.children().filter(|part| part.is_element()).all(is_incidental),
        _ => false,
    }
}

/// The extensions of `owner` with the numbers that PowerPoint gives rows, columns, shapes, series, points and their labels, and the one that repeats that labels have no lines.
fn is_added_extension(node: Node<'_, '_>, owner: Node<'_, '_>) -> bool {
    match (owner.tag_name().namespace(), owner.tag_name().name()) {
        (Some(A), name @ ("tr" | "gridCol")) => is_ppt_table_id_ext(node, name),
        (Some(P), "cNvPr") => extension(node, CREATION_ID_URI, (A16, "creationId")).is_some(),
        (Some(C), "ser" | "dPt" | "dLbl") => extension(node, UNIQUE_ID_URI, (C16, "uniqueId")).is_some(),
        (Some(C), "dLbls") => extension(node, LABELS_URI, (C15, "showLeaderLines")).is_some_and(|lines| says(lines, "0")),
        _ => false,
    }
}

/// What the extension with this URI holds when that is one element of this name and nothing else.
fn extension<'a, 'input>(node: Node<'a, 'input>, uri: &str, name: (&str, &str)) -> Option<Node<'a, 'input>> {
    let mut held = node.children().filter(|part| part.is_element());
    held.next().filter(|only| node.attribute("uri") == Some(uri) && only.has_tag_name(name) && held.next().is_none())
}

pub(crate) fn is_ppt_table_id_ext(node: Node<'_, '_>, parent_tag: &str) -> bool {
    node.has_tag_name((A, "ext")) && match parent_tag {
        "tr" => extension(node, PPT_ROW_ID_URI, (A16, "rowId")).is_some(),
        "gridCol" => extension(node, PPT_COL_ID_URI, (A16, "colId")).is_some(),
        _ => false,
    }
}

pub(crate) fn is_default_table_cell_body_pr(node: Node<'_, '_>) -> bool {
    if !node.has_tag_name((A, "bodyPr")) { return false; }
    let elems: Vec<_> = node.children().filter(|c| c.is_element()).collect();
    // PowerPoint rewrites default empty cell bodyPr as `<a:bodyPr/>`.
    if node.attributes().len() == 0 && elems.is_empty() { return true; }
    // AISlide writes `<a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0" wrap="square" anchor="t"><a:noAutofit/></a:bodyPr>`.
    let allowed_attrs = node.attributes().all(|attr| attr.namespace().is_none() && match attr.name() {
        "lIns" | "tIns" | "rIns" | "bIns" => attr.value() == "0",
        "wrap" => attr.value() == "square",
        "anchor" => attr.value() == "t",
        _ => false,
    });
    allowed_attrs && (elems.is_empty() || (elems.len() == 1 && elems[0].has_tag_name((A, "noAutofit")) && elems[0].attributes().len() == 0))
}

/// A relationship: its type, and the part that it leads to or, where `external` is set, the address.
struct Relation { kind: String, target: String, external: bool }

impl Relation {
    fn of(package: &Package, source: &str, id: &str) -> Result<Self> {
        let missing = || Error::Conflict("part resource missing".into());
        let relations = parse(package.text(&relations_path(source))?)?;
        let node = relations.root_element().children().find(|node| node.has_tag_name((REL, "Relationship")) && node.attribute("Id") == Some(id)).ok_or_else(missing)?;
        let (kind, target) = node.attribute("Type").zip(node.attribute("Target")).ok_or_else(missing)?;
        let external = node.attribute("TargetMode") == Some("External");
        Ok(Self { kind: kind.into(), target: if external { target.into() } else { resolve(source, target)? }, external })
    }

    /// The type with the address or the digest of the part. The name of a part says nothing: PowerPoint gives it another one.
    fn content(&self, package: &Package) -> Result<Value> {
        if self.external { return Ok(json!({"type":self.kind,"target":self.target})); }
        Ok(json!({"type":self.kind,"sha256":format!("{:x}", Sha256::digest(package.part(&self.target)?))}))
    }
}

/// What the relationship `id` of the part at `source` leads to: what a chart says, with the digest of its workbook, and the digest of any other part.
/// The resources of a chart are not followed any further, for a chart can name itself.
pub(crate) fn target(package: &Package, source: &str, id: &str) -> Result<Value> {
    let relation = Relation::of(package, source, id)?;
    if relation.external || !["chart", "chartEx"].iter().any(|kind| relation.kind == relationship_type(kind)) { return relation.content(package); }
    let chart = parse(package.text(&relation.target)?)?;
    Ok(json!({"type":relation.kind,"chart":meaning(chart.root_element(), &|id| Relation::of(package, &relation.target, id)?.content(package))?}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an element says between the namespaces that the tests use.
    fn said(xml: &str) -> Value {
        let xml = format!(r#"<x:root xmlns:x="urn:root" xmlns:a="{A}" xmlns:p="{P}" xmlns:c="{C}" xmlns:r="{R}" xmlns:a16="{A16}" xmlns:c15="{C15}" xmlns:c16="{C16}">{xml}</x:root>"#);
        let document = parse(&xml).unwrap();
        crate::design::ColorMap::default().scope(|| meaning(document.root_element(), &|_| Ok(json!("resource"))).unwrap())
    }

    fn extended(uri: &str, content: &str) -> String { format!(r#"<a:extLst><a:ext uri="{uri}">{content}</a:ext></a:extLst>"#) }
    fn of_chart(uri: &str, content: &str) -> String { extended(uri, content).replace("a:ext", "c:ext") }

    const RUN: &str = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Words</a:t></a:r></a:p>"#;
    const LABELS: &str = r#"<c:dLbls><c:showVal val="1"/><c:showPercent val="0"/></c:dLbls>"#;
    const SILENT: &str = r#"<c:dLbls><c:showVal val="0"/><c:showPercent val="0"/></c:dLbls>"#;

    fn placeholder(attributes: &str, locks: &str, own: &str) -> String { format!("<p:sp><p:nvSpPr><p:cNvSpPr>{locks}</p:cNvSpPr><p:nvPr>{own}</p:nvPr></p:nvSpPr></p:sp>").replace("ATTRIBUTES", attributes) }
    fn bars(series: [&str; 2], group: &str) -> String { format!(r#"<c:barChart><c:ser><c:idx val="0"/>{}</c:ser><c:ser><c:idx val="1"/>{}</c:ser>{group}<c:gapWidth val="90"/></c:barChart>"#, series[0], series[1]) }

    #[test]
    fn what_powerpoint_writes_in_its_own_way_says_the_same() {
        let locks = r#"<a:spLocks noGrp="1"/>"#;
        let cell = |body: &str| format!("<a:tc><a:txBody>{body}</a:txBody></a:tc>");
        let lines = format!(r#"<c:dLbls><c:showVal val="1"/><c:showPercent val="0"/><c:showLeaderLines val="0"/>{}</c:dLbls>"#, of_chart(LABELS_URI, r#"<c15:showLeaderLines val="0"/>"#));
        let point = |name: &str, more: &str| format!(r#"<c:{name}><c:idx val="1"/>{more}</c:{name}>"#);
        let number = of_chart(UNIQUE_ID_URI, r#"<c16:uniqueId val="{0}"/>"#);
        let formatted = LABELS.replace("<c:showVal", "<c:spPr><a:noFill/></c:spPr><c:showVal");
        let cases = [
            ("order and declarations", r#"<a:off x="1" y="2"/>"#.into(), format!(r#"<b:off xmlns:b="{A}" y="2" x="1"/>"#)),
            ("white space between elements", "<a:ln><a:noFill/></a:ln>".into(), "<a:ln>\n  <a:noFill/>\n</a:ln>".into()),
            ("a relationship ID", r#"<a:blip r:embed="rIdShape3"/>"#.into(), r#"<a:blip r:embed="rId3"/>"#.into()),
            ("no rotation", r#"<a:xfrm rot="0"/>"#.into(), "<a:xfrm/>".into()),
            ("the first placeholder", placeholder(r#" idx="0""#, "", r#"<p:ph type="title"ATTRIBUTES/>"#), placeholder("", locks, r#"<p:ph type="title"/>"#)),
            ("an empty run", format!("{RUN}<a:p><a:r><a:rPr/><a:t></a:t></a:r></a:p>"), format!("{RUN}<a:p></a:p>")),
            ("the body of a cell", cell(r#"<a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0" wrap="square" anchor="t"><a:noAutofit/></a:bodyPr>"#), cell("<a:bodyPr/>")),
            ("the number of a row", r#"<a:tr h="9"/>"#.into(), format!(r#"<a:tr h="9">{}</a:tr>"#, extended(PPT_ROW_ID_URI, r#"<a16:rowId val="10000"/>"#))),
            ("the number of a column", r#"<a:gridCol w="9"/>"#.into(), format!(r#"<a:gridCol w="9">{}</a:gridCol>"#, extended(PPT_COL_ID_URI, r#"<a16:colId val="20000"/>"#))),
            ("the number of a shape", r#"<p:cNvPr id="3"/>"#.into(), format!(r#"<p:cNvPr id="3">{}</p:cNvPr>"#, extended(CREATION_ID_URI, r#"<a16:creationId id="{0}"/>"#))),
            ("proofing", RUN.into(), RUN.replace("<a:rPr", r#"<a:rPr err="1" dirty="0""#)),
            ("the defaults of a chart", "<c:chartSpace><c:chart/></c:chartSpace>".into(), r#"<c:chartSpace><c:date1904 val="1"/><c:style val="2"/><c:chart><c:showDLblsOverMax val="1"/></c:chart></c:chartSpace>"#.into()),
            ("the defaults of an axis", "<c:catAx/>".into(), r#"<c:catAx><c:numFmt formatCode="General" sourceLinked="0"/><c:noMultiLvlLbl val="1"/></c:catAx>"#.into()),
            ("no overlap", r#"<c:barChart><c:overlap val="0"/></c:barChart>"#.into(), "<c:barChart/>".into()),
            ("the number of a series", bars(["", ""], ""), bars([&number, ""], "")),
            ("the number of a point", point("dPt", ""), point("dPt", &number)),
            ("the number of a label", point("dLbl", ""), point("dLbl", &number)),
            ("the labels of a group", bars(["", ""], &formatted), bars([&formatted, &formatted], LABELS)),
            ("labels without lines", bars(["", ""], LABELS), bars([&lines, &lines], LABELS)),
            ("labels that show nothing", bars(["", ""], ""), bars(["", ""], SILENT)),
        ];
        for (name, made, saved) in cases { assert_eq!(said(&made), said(&saved), "{name}"); }
    }

    #[test]
    fn everything_else_counts_as_a_change() {
        let locks = r#"<a:spLocks noGrp="1"/>"#;
        let column = |content: &str| format!(r#"<a:gridCol w="9">{}</a:gridCol>"#, extended(PPT_COL_ID_URI, content));
        let run = |text: &str| RUN.replace("Words", text);
        let cases = [
            ("the lock of a shape", placeholder("", "", ""), placeholder("", locks, "")),
            ("another lock", placeholder("", locks, "<p:ph/>"), placeholder("", r#"<a:spLocks noGrp="1" noMove="1"/>"#, "<p:ph/>")),
            ("another placeholder", placeholder("", "", "<p:ph/>"), placeholder("", "", r#"<p:ph idx="1"/>"#)),
            ("a rotation", "<a:xfrm/>".into(), r#"<a:xfrm rot="60000"/>"#.into()),
            ("a space for a text", run(""), run(" ")),
            ("a full-width space", run(" "), run("\u{3000}")),
            ("a language", RUN.into(), RUN.replace("en-US", "ja-JP")),
            ("the separator of labels", "<c:separator> </c:separator>".into(), "<c:separator>\n</c:separator>".into()),
            ("an attribute that nobody knows", "<a:ln/>".into(), r#"<a:ln other="1"/>"#.into()),
            ("the same name in another namespace", "<a:ln/>".into(), "<c:ln/>".into()),
            ("another extension of a column", r#"<a:gridCol w="9"/>"#.into(), column(r#"<a16:colId val="1"/><a16:other/>"#)),
            ("an extension with another URI", r#"<a:gridCol w="9"/>"#.into(), column(r#"<a16:colId val="1"/>"#).replace(PPT_COL_ID_URI, "urn:other")),
            ("another extension of a point", "<c:dPt/>".into(), format!("<c:dPt>{}</c:dPt>", of_chart(UNIQUE_ID_URI, r#"<c16:uniqueId val="{0}"/><c16:other/>"#))),
            ("the number of a series at an axis", "<c:catAx/>".into(), format!("<c:catAx>{}</c:catAx>", of_chart(UNIQUE_ID_URI, r#"<c16:uniqueId val="{0}"/>"#))),
            ("the body of a text outside of a cell", r#"<a:bodyPr wrap="square"/>"#.into(), "<a:bodyPr/>".into()),
            ("the other date system", "<c:chartSpace/>".into(), r#"<c:chartSpace><c:date1904 val="0"/></c:chartSpace>"#.into()),
            ("another style", "<c:chartSpace/>".into(), r#"<c:chartSpace><c:style val="3"/></c:chartSpace>"#.into()),
            ("an overlap", "<c:barChart/>".into(), r#"<c:barChart><c:overlap val="10"/></c:barChart>"#.into()),
            ("the numbers of a value axis", "<c:valAx/>".into(), r#"<c:valAx><c:numFmt formatCode="General" sourceLinked="0"/></c:valAx>"#.into()),
            ("one series without the labels of its group", bars(["", ""], LABELS), bars(["", SILENT], LABELS)),
            ("lines to the labels", bars([LABELS, ""], ""), bars([&LABELS.replace("</c:dLbls>", r#"<c:showLeaderLines val="1"/></c:dLbls>"#), ""], "")),
        ];
        for (name, made, saved) in cases { assert_ne!(said(&made), said(&saved), "{name}"); }
    }

    /// What the relationship `id` of a slide leads to, in a file with these parts.
    fn led(parts: &[(&str, String)], id: &str) -> Result<Value> {
        let package = Package::from_parts(parts.iter().map(|(name, content)| ((*name).to_owned(), content.clone().into_bytes())).collect()).unwrap();
        crate::design::ColorMap::default().scope(|| target(&package, SLIDE, id))
    }
    const SLIDE: &str = "ppt/slides/slide1.xml";
    const RELATIONS: &str = "ppt/slides/_rels/slide1.xml.rels";
    fn relation(id: &str, kind: &str, target: &str) -> String { format!(r#"<Relationships xmlns="{REL}"><Relationship Id="{id}" Type="{}" Target="{target}"/></Relationships>"#, relationship_type(kind)) }

    #[test]
    fn a_resource_is_what_it_holds_and_not_its_name() {
        let picture = |id: &str, name: &str, content: &str| led(&[(RELATIONS, relation(id, "image", &format!("../media/{name}"))), (&format!("ppt/media/{name}"), content.into())], id).unwrap();
        assert_eq!(picture("rIdShape3", "image1.png", "one"), picture("rId7", "image4.png", "one"));
        assert_ne!(picture("rIdShape3", "image1.png", "one"), picture("rIdShape3", "image1.png", "two"));

        let link = |id: &str, address: &str| led(&[(RELATIONS, relation(id, "hyperlink", address).replace("/></", r#" TargetMode="External"/></"#))], id).unwrap();
        assert_eq!(link("rIdLink3", "https://example.com/a"), link("rId2", "https://example.com/a"));
        assert_ne!(link("rIdLink3", "https://example.com/a"), link("rIdLink3", "https://example.com/b"));

        let chart = |name: &str, id: &str, book: &str, content: &str| led(&[
            (RELATIONS, relation("rId1", "chart", &format!("../charts/{name}.xml"))),
            (&format!("ppt/charts/{name}.xml"), format!(r#"<c:chartSpace xmlns:c="{C}" xmlns:r="{R}"><c:externalData r:id="{id}"/></c:chartSpace>"#)),
            (&format!("ppt/charts/_rels/{name}.xml.rels"), relation(id, "package", &format!("../embeddings/{book}.xlsx"))),
            (&format!("ppt/embeddings/{book}.xlsx"), content.into()),
        ], "rId1").unwrap();
        assert_eq!(chart("chart1", "rIdWorkbook", "chart1", "one"), chart("chart7", "rId1", "Sheet", "one"));
        assert_ne!(chart("chart1", "rIdWorkbook", "chart1", "one"), chart("chart1", "rIdWorkbook", "chart1", "two"));
        assert!(led(&[(RELATIONS, relation("rId1", "image", "../media/image1.png"))], "rId2").is_err());
    }

    #[test]
    fn a_chart_that_names_itself_comes_to_an_end() {
        let chart = format!(r#"<c:chartSpace xmlns:c="{C}" xmlns:r="{R}"><c:externalData r:id="rId1"/></c:chartSpace>"#);
        led(&[(RELATIONS, relation("rId1", "chart", "../charts/chart1.xml")), ("ppt/charts/chart1.xml", chart), ("ppt/charts/_rels/chart1.xml.rels", relation("rId1", "chart", "chart1.xml"))], "rId1").unwrap();
    }

    #[test]
    fn colors_are_read_through_the_map_in_scope() {
        let [text, dark] = ["tx1", "dk1"].map(|name| format!(r#"<a:schemeClr xmlns:a="{A}" val="{name}"/>"#));
        let read = |xml: &str, map: crate::design::ColorMap| map.scope(|| meaning(parse(xml).unwrap().root_element(), &|_| Ok(Value::Null)).unwrap());
        let mut turned = crate::design::ColorMap::default();
        assert_eq!(read(&text, turned), read(&dark, turned));
        assert!(turned.set("tx1", "lt1"));
        assert_ne!(read(&text, turned), read(&dark, turned));
    }
}
