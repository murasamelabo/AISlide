//! Managed parts in a file that PowerPoint has saved. It writes every slide and every chart anew, also those that nobody has touched. `resaved` does to an
//! export of AISlide what such a save does. PowerPoint itself has no part in these tests.

use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const SLIDE: &str = "ppt/slides/slide1.xml";
const CHART: &str = "ppt/charts/chart7.xml";
const WORKBOOK: &str = "ppt/embeddings/Microsoft_Excel_Worksheet.xlsx";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NAMES: [(&str, &str); 7] = [
    ("a", A), ("p", "http://schemas.openxmlformats.org/presentationml/2006/main"), ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
    ("c", "http://schemas.openxmlformats.org/drawingml/2006/chart"), ("a16", "http://schemas.microsoft.com/office/drawing/2014/main"),
    ("c15", "http://schemas.microsoft.com/office/drawing/2012/chart"), ("c16", "http://schemas.microsoft.com/office/drawing/2014/chart"),
];

// ---------------------------------------------------------------- XML that can be changed

/// An element, or a text without a name.
#[derive(Clone)]
struct Xml { namespace: String, name: String, attributes: Vec<(String, String, String)>, text: String, content: Vec<Xml> }

impl Xml {
    fn read(node: roxmltree::Node<'_, '_>) -> Self {
        Self {
            namespace: node.tag_name().namespace().unwrap_or("").into(), name: node.tag_name().name().into(),
            attributes: node.attributes().map(|attribute| (attribute.namespace().unwrap_or("").into(), attribute.name().into(), attribute.value().into())).collect(),
            text: if node.is_text() { node.text().unwrap_or("").into() } else { String::new() },
            content: node.children().filter(|node| node.is_element() || node.is_text()).map(Self::read).collect(),
        }
    }
    fn parse(xml: &str) -> Self { Self::read(roxmltree::Document::parse(xml).unwrap().root_element()) }
    /// One element with the usual prefixes.
    fn new(xml: &str) -> Self {
        let names: String = NAMES.iter().map(|(prefix, namespace)| format!(r#" xmlns:{prefix}="{namespace}""#)).collect();
        Self::parse(&format!("<x{names}>{xml}</x>")).content.remove(0)
    }

    fn has(&self, name: &str) -> bool { self.content.iter().any(|part| part.name == name) }
    fn attribute(&self, name: &str) -> Option<&str> { self.attributes.iter().find(|(_, own, _)| own == name).map(|(_, _, value)| value.as_str()) }
    fn set(&mut self, name: &str, value: &str) { self.attributes.retain(|(_, own, _)| own != name); self.attributes.push((String::new(), name.into(), value.into())); }
    fn child(&mut self, name: &str) -> Option<&mut Xml> { self.content.iter_mut().find(|part| part.name == name) }
    fn seek(&mut self, wanted: &dyn Fn(&Xml) -> bool) -> Option<&mut Xml> {
        if wanted(self) { return Some(self); }
        self.content.iter_mut().find_map(|part| part.seek(wanted))
    }
    fn find(&mut self, name: &str) -> &mut Xml { self.seek(&|part| part.name == name).unwrap_or_else(|| panic!("no {name}")) }
    fn each(&mut self, change: &mut dyn FnMut(&mut Xml)) {
        for part in &mut self.content { part.each(change); }
        change(self);
    }
    /// Puts an element before the first one of these names, or at the end.
    fn insert(&mut self, element: Xml, before: &[&str]) {
        let place = self.content.iter().position(|part| before.contains(&part.name.as_str())).unwrap_or(self.content.len());
        self.content.insert(place, element);
    }
    fn extend(&mut self, prefix: &str, uri: &str, content: &str) {
        if !self.has("extLst") { self.content.push(Self::new(&format!("<{prefix}:extLst/>"))); }
        self.child("extLst").unwrap().content.push(Self::new(&format!(r#"<{prefix}:ext uri="{uri}">{content}</{prefix}:ext>"#)));
    }

    fn namespaces<'a>(&'a self, found: &mut BTreeSet<&'a str>) {
        found.insert(&self.namespace);
        found.extend(self.attributes.iter().map(|(namespace, _, _)| namespace.as_str()));
        for part in &self.content { part.namespaces(found); }
    }
    /// The XML with all the declarations at its root and the attributes of every element the other way round.
    fn written(&self) -> Vec<u8> {
        let mut found = BTreeSet::new();
        self.namespaces(&mut found);
        let mut names: Vec<(String, &str)> = NAMES.iter().map(|(prefix, namespace)| ((*prefix).to_owned(), *namespace)).collect();
        for namespace in found { if !namespace.is_empty() && !names.iter().any(|(_, known)| *known == namespace) { names.push((format!("n{}", names.len()), namespace)); } }
        let mut result = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        self.write(&names, true, &mut result);
        result.into_bytes()
    }
    fn write(&self, names: &[(String, &str)], root: bool, result: &mut String) {
        if self.name.is_empty() { result.push_str(&escaped(&self.text)); return; }
        let full = |namespace: &str, name: &str| if namespace.is_empty() { name.to_owned() } else { format!("{}:{name}", names.iter().find(|(_, known)| *known == namespace).unwrap().0) };
        let name = full(&self.namespace, &self.name);
        result.push_str(&format!("<{name}"));
        if root { for (prefix, namespace) in names { result.push_str(&format!(r#" xmlns:{prefix}="{namespace}""#)); } }
        for (namespace, name, value) in self.attributes.iter().rev() { result.push_str(&format!(r#" {}="{}""#, full(namespace, name), escaped(value))); }
        if self.content.is_empty() { result.push_str("/>"); return; }
        result.push('>');
        for part in &self.content { part.write(names, false, result); }
        result.push_str(&format!("</{name}>"));
    }
}

fn escaped(text: &str) -> String { text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\n', "&#10;").replace('\t', "&#9;") }

// ---------------------------------------------------------------- a save in PowerPoint

fn resaved_slide(slide: &mut Xml) {
    let mut number = 0;
    slide.each(&mut |node| {
        number += 1;
        match node.name.as_str() {
            "xfrm" if node.namespace == A => node.attributes.retain(|(_, name, value)| !(name == "rot" && value == "0")),
            "ph" => node.attributes.retain(|(_, name, value)| !(name == "idx" && value == "0")),
            "nvSpPr" => if node.child("nvPr").is_some_and(|own| own.has("ph")) {
                let locks = node.child("cNvSpPr").unwrap();
                if !locks.has("spLocks") { locks.content.push(Xml::new(r#"<a:spLocks noGrp="1"/>"#)); }
            },
            "p" => node.content.retain(|run| !(run.name == "r" && run.content.iter().any(|text| text.name == "t" && text.content.is_empty()))),
            "rPr" | "endParaRPr" => node.set("dirty", "0"),
            "tc" => if let Some(body) = node.child("txBody").and_then(|body| body.child("bodyPr")) {
                let default = |(_, name, value): &(String, String, String)| matches!((name.as_str(), value.as_str()), ("lIns" | "tIns" | "rIns" | "bIns", "0") | ("wrap", "square") | ("anchor", "t"));
                if body.attributes.iter().all(default) && body.content.iter().all(|fit| fit.name == "noAutofit") { body.attributes.clear(); body.content.clear(); }
            },
            "gridCol" => node.extend("a", "{9D8B030D-6E8A-4147-A177-3AD203B41FA5}", &format!(r#"<a16:colId val="{number}"/>"#)),
            "tr" => node.extend("a", "{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}", &format!(r#"<a16:rowId val="{number}"/>"#)),
            "cNvPr" if !node.has("extLst") => node.extend("a", "{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}", &format!(r#"<a16:creationId id="{{{number:08X}-0000-4000-8000-000000000000}}"/>"#)),
            _ => {}
        }
    });
}

fn resaved_chart(space: &mut Xml) {
    space.content.insert(0, Xml::new(r#"<c:date1904 val="1"/>"#));
    space.insert(Xml::new(r#"<c:style val="2"/>"#), &["clrMapOvr", "pivotSource", "protection", "chart"]);
    let chart = space.child("chart").unwrap();
    chart.insert(Xml::new(r#"<c:showDLblsOverMax val="1"/>"#), &["extLst"]);
    for axis in chart.child("plotArea").unwrap().content.iter_mut().filter(|part| part.name == "catAx") {
        if !axis.has("numFmt") { axis.insert(Xml::new(r#"<c:numFmt formatCode="General" sourceLinked="0"/>"#), &["majorTickMark"]); }
        axis.insert(Xml::new(r#"<c:noMultiLvlLbl val="1"/>"#), &["extLst"]);
    }
    for group in chart.child("plotArea").unwrap().content.iter_mut().filter(|part| part.name.ends_with("Chart")) {
        let of_group = group.child("dLbls").cloned();
        let mut number = 0;
        for series in group.content.iter_mut().filter(|part| part.name == "ser") {
            if let Some(labels) = of_group.as_ref().filter(|_| !series.has("dLbls")) { series.insert(labels.clone(), &["trendline", "errBars", "cat", "xVal", "val", "yVal"]); }
            if let Some(labels) = series.child("dLbls").filter(|labels| !labels.has("showLeaderLines")) {
                labels.insert(Xml::new(r#"<c:showLeaderLines val="0"/>"#), &["leaderLines", "extLst"]);
                labels.extend("c", "{CE6537A1-D6FC-4f65-9D91-7224C49458BB}", r#"<c15:showLeaderLines val="0"/>"#);
            }
            series.each(&mut |part| if matches!(part.name.as_str(), "ser" | "dPt" | "dLbl") {
                part.extend("c", "{C3380CC4-5D6E-409C-BE32-E72D297353CC}", &format!(r#"<c16:uniqueId val="{{{number:08X}-0000-4000-8000-000000000000}}"/>"#));
                number += 1;
            });
        }
        if let Some(labels) = group.child("dLbls") { labels.content.retain(|part| part.name == "dLblPos" || part.name.starts_with("show")); }
        else {
            let silent = ["showLegendKey", "showVal", "showCatName", "showSerName", "showPercent", "showBubbleSize"].map(|name| format!(r#"<c:{name} val="0"/>"#)).concat();
            let last = group.content.iter().rposition(|part| part.name == "ser").unwrap();
            group.content.insert(last + 1, Xml::new(&format!("<c:dLbls>{silent}</c:dLbls>")));
        }
        group.content.retain(|part| !(part.name == "overlap" && part.attribute("val") == Some("0")));
    }
}

/// The file as PowerPoint writes it without an edit: other names for parts and relationships, the attributes in another order, what is the default left out, and
/// what it adds of its own.
fn resaved(bytes: &[u8]) -> Vec<u8> {
    let renamed = |text: &str| text.replace("rIdShape", "rId90").replace("chart1.xml", "chart7.xml").replace("chart1.xlsx", "Microsoft_Excel_Worksheet.xlsx");
    let parts = Package::open(bytes.to_vec()).unwrap().parts().iter().map(|(name, data)| {
        let text = || renamed(std::str::from_utf8(data).unwrap());
        let data = if name.starts_with("ppt/slides/slide") { let mut xml = Xml::parse(&text()); resaved_slide(&mut xml); xml.written() }
            else if name.starts_with("ppt/charts/chart") { let mut xml = Xml::parse(&text()); resaved_chart(&mut xml); xml.written() }
            else if name.ends_with(".rels") || name == "[Content_Types].xml" { text().into_bytes() }
            else { data.clone() };
        (renamed(name), data)
    }).collect();
    Package::from_parts(parts).unwrap().save().unwrap()
}

// ---------------------------------------------------------------- the parts

fn graph() -> Value {
    json!({"version":1,"title":"Service topology","nodes":[
        {"id":"client","label":"Client","kind":"rectangle","x":48,"y":160,"width":200,"height":96},
        {"id":"api","label":"API","kind":"rounded_rectangle","x":560,"y":256,"width":220,"height":112}
    ],"edges":[{"id":"request","source":"client","target":"api","label":"HTTPS","source_port":"right","target_port":"left","route":"straight"}],"groups":[]})
}
fn matrix() -> Value {
    json!({"version":1,"preset":"matrix/labeled","title":"Alternatives","subtitle":"Synthetic example","data":{"kind":"matrix","rows":["Speed","Control"],"columns":["Option A","Option B"],"cells":[["High","Medium"],["Shared","Dedicated"]]}})
}
fn columns(preset: &str, series: Value) -> Value {
    json!({"version":1,"preset":format!("vertical-bar-graph/{preset}"),"title":"Quarterly volume","subtitle":"Synthetic example","data":{"kind":"chart","categories":["Q1","Q2","Q3"],"series":series,"x_axis":"Quarter","y_axis":"Units"}})
}
fn one_series() -> Value { json!([{"name":"Volume","values":[12,24,18]}]) }
fn two_series() -> Value { json!([{"name":"Volume","values":[12,24,18]},{"name":"Plan","values":[15,20,22]}]) }

fn export(document: &Value) -> Vec<u8> { STANDARD.decode(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"].as_str().unwrap()).unwrap() }
fn open(bytes: &[u8]) -> Value { execute_request(json!({"op":"open_presentation","id":"opened","base64":STANDARD.encode(bytes)})).unwrap()["document"].clone() }

/// `insert` or `update` for the only part of a document.
fn put(act: &str, document: &Value, spec: &Value) -> Value {
    let kind = if spec["nodes"].is_array() { "graph" } else { "part" };
    execute_request(json!({"op":format!("{act}_{kind}"),"document":document,"expected_revision":document["revision"],"slide_id":"slide","id":"managed","spec":spec})).unwrap()["document"].clone()
}

/// A file of AISlide with one managed part.
fn made(spec: &Value) -> Vec<u8> {
    let deck = json!({"version":1,"title":"Saved again","width":1280,"height":720,"slides":[{"id":"slide","title":"Parts","background":"FFFFFF","notes":"","elements":[]}]});
    export(&put("insert", &execute_request(json!({"op":"new_document","id":"made","deck":deck})).unwrap(), spec))
}

fn stale(document: &Value) -> bool {
    assert_eq!(document["parts"].as_array().unwrap().len(), 1);
    document["parts"][0]["stale"].as_bool().unwrap()
}

fn edited(bytes: &[u8], name: &str, change: &dyn Fn(&mut Xml)) -> Vec<u8> {
    let mut package = Package::open(bytes.to_vec()).unwrap();
    let mut xml = Xml::parse(package.text(name).unwrap());
    change(&mut xml);
    package.replace_part(name, xml.written()).unwrap();
    package.save().unwrap()
}

// ---------------------------------------------------------------- the tests

#[test]
fn a_save_in_powerpoint_leaves_a_part_current_and_it_can_be_updated() {
    for (name, spec, place, label) in [
        ("a diagram without a subtitle", graph(), "/nodes/0/label", "Visitor"),
        ("a table", matrix(), "/data/cells/0/0", "Highest"),
        ("a chart with labels", columns("balanced", one_series()), "/data/categories/0", "Start"),
        ("a chart with a highlight", columns("focus", one_series()), "/data/categories/0", "Start"),
        ("a chart with two series", columns("balanced", two_series()), "/data/categories/0", "Start"),
    ] {
        let first = made(&spec);
        assert!(!stale(&open(&first)), "{name}");
        let saved = resaved(&first);
        if name == "a chart with a highlight" {
            let package = Package::open(saved.clone()).unwrap();
            for own in ["<c:dPt>", "<c:dLbl>"] { assert!(package.text(CHART).unwrap().contains(own), "{own}"); }
        }
        let document = open(&saved);
        assert!(!stale(&document), "{name}: after a save in PowerPoint");
        assert!(export(&document) == saved, "{name}: a save without an edit");

        let mut changed = spec.clone();
        *changed.pointer_mut(place).unwrap() = json!(label);
        let again = open(&export(&put("update", &document, &changed)));
        assert!(!stale(&again), "{name}: after an update");
        assert!(again["deck"].to_string().contains(label), "{name}");
    }
}

/// The properties of the first shape of a part that has a fill.
fn filled(slide: &mut Xml) -> &mut Xml { slide.find("grpSp").seek(&|part| part.name == "spPr" && part.has("solidFill")).unwrap() }
fn first_series(chart: &mut Xml) -> &mut Xml { chart.find("ser") }

#[test]
fn an_edit_in_powerpoint_makes_a_part_stale() {
    let [diagram, chart] = [graph(), columns("balanced", one_series())].map(|spec| resaved(&made(&spec)));
    let edits: [(&str, &[u8], &str, fn(&mut Xml)); 11] = [
        ("another fill", &diagram, SLIDE, |slide| *filled(slide).find("solidFill") = Xml::new(r#"<a:solidFill><a:srgbClr val="123456"/></a:solidFill>"#)),
        ("a shadow", &diagram, SLIDE, |slide| filled(slide).content.push(Xml::new(r#"<a:effectLst><a:outerShdw blurRad="50800" dist="38100"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>"#))),
        ("an attribute that AISlide does not know", &diagram, SLIDE, |slide| filled(slide).set("bwMode", "gray")),
        ("an extension that AISlide does not know", &diagram, SLIDE, |slide| slide.find("grpSp").find("cNvPr").extend("a", "{00000000-0000-4000-8000-000000000000}", r#"<a16:creationId id="{00000000-0000-4000-8000-000000000001}"/>"#)),
        ("another word", &diagram, SLIDE, |slide| *slide.find("grpSp").seek(&|part| part.name == "t" && !part.content.is_empty()).unwrap() = Xml::new("<a:t>Another</a:t>")),
        ("a rotation", &diagram, SLIDE, |slide| filled(slide).find("xfrm").set("rot", "60000")),
        ("a value", &chart, CHART, |chart| *first_series(chart).find("val").find("v") = Xml::new("<c:v>99</c:v>")),
        ("bars instead of columns", &chart, CHART, |chart| chart.find("barDir").set("val", "bar")),
        ("another color of a series", &chart, CHART, |chart| *first_series(chart).find("spPr").find("solidFill") = Xml::new(r#"<a:solidFill><a:srgbClr val="123456"/></a:solidFill>"#)),
        ("a series without its labels", &chart, CHART, |chart| {
            let shown = first_series(chart).find("dLbls").find("showVal");
            assert_eq!(shown.attribute("val"), Some("1"));
            shown.set("val", "0");
        }),
        ("another style", &chart, CHART, |chart| chart.child("style").unwrap().set("val", "3")),
    ];
    for (name, bytes, part, change) in edits { assert!(stale(&open(&edited(bytes, part, &change))), "{name}"); }

    let mut package = Package::open(chart).unwrap();
    let mut workbook = Package::open(package.part(WORKBOOK).unwrap().to_vec()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let cells = workbook.text(sheet).unwrap().to_owned();
    assert!(cells.contains("<v>24</v>"));
    workbook.replace_part(sheet, cells.replace("<v>24</v>", "<v>25</v>").into_bytes()).unwrap();
    package.replace_part(WORKBOOK, workbook.save().unwrap()).unwrap();
    assert!(stale(&open(&package.save().unwrap())), "a cell of the workbook");
}

/// The file still says what the former definition drew, and the record has the new one. The former drawing is not taken for that of the new definition.
#[test]
fn a_former_drawing_put_back_by_hand_does_not_become_the_drawing_of_another_definition() {
    let document = open(&made(&graph()));
    let mut changed = graph();
    changed["nodes"][0]["label"] = json!("Visitor");
    let updated = put("update", &document, &changed);
    let restored = execute_request(json!({"op":"transaction","document":updated,"transaction":{"expected_revision":updated["revision"],"expected_hash":updated["hash"],"operations":[
        {"op":"replace","path":"/deck/slides/0/elements/0","value":document["deck"]["slides"][0]["elements"][0]}
    ]}})).unwrap()["document"].clone();
    assert!(stale(&restored));
    let again = open(&export(&restored));
    assert_eq!(again["parts"][0]["spec"]["data"]["graph"]["nodes"][0]["label"], "Visitor");
    assert!(stale(&again));
}
