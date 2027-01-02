//! Issues #171, #172 and #173: what a presentation made in PowerPoint takes from its theme, its master and its layout, and how an edit of it is
//! saved. The decks here are exports of AISlide whose parts are written anew in the way PowerPoint writes them. PowerPoint had no part in
//! these tests: what they expect follows from the text of ECMA-376, and for the colors from the color menus of Office.

use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet}, sync::OnceLock};

const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const THEME: &str = "ppt/theme/theme1.xml";
/// The theme of the second master.
const OTHER_THEME: &str = "ppt/theme/theme3.xml";
const PRESENTATION: &str = "ppt/presentation.xml";
const CHART: &str = "ppt/charts/chart1.xml";
fn slide_part(number: usize) -> String { format!("ppt/slides/slide{number}.xml") }
fn layout_part(number: usize) -> String { format!("ppt/slideLayouts/slideLayout{number}.xml") }

// ---------------------------------------------------------------- XML as PowerPoint writes it

/// A color with its changes: `accent1 lumMod=75000` is the first accent a quarter darker.
fn color(text: &str) -> String {
    let mut words = text.split(' ');
    let name = words.next().unwrap();
    let changes: String = words.map(|word| { let (kind, value) = word.split_once('=').unwrap(); format!(r#"<a:{kind} val="{value}"/>"#) }).collect();
    let kind = if name.len() == 6 && name.bytes().all(|byte| byte.is_ascii_hexdigit()) { "srgbClr" } else { "schemeClr" };
    format!(r#"<a:{kind} val="{name}">{changes}</a:{kind}>"#)
}
fn solid(text: &str) -> String { format!("<a:solidFill>{}</a:solidFill>", color(text)) }
fn line(width: &str, content: &str) -> String { format!("<a:ln{}>{content}</a:ln>", if width.is_empty() { String::new() } else { format!(r#" w="{width}""#) }) }
fn gradient(stops: &[(u32, &str)], shape: &str) -> String { format!(r#"<a:gradFill rotWithShape="1"><a:gsLst>{}</a:gsLst>{shape}</a:gradFill>"#, stops.iter().map(|(place, paint)| format!(r#"<a:gs pos="{place}">{}</a:gs>"#, color(paint))).collect::<String>()) }
const DOWN: &str = r#"<a:lin ang="5400000" scaled="0"/>"#;

/// What a shape names of the theme: a line, a fill and effects by their numbers, each with a color, and the font and the color of its text.
fn style(line: &str, fill: &str, effects: &str, font: &str) -> String {
    let part = |name: &str, value: &str| { let (index, paint) = value.split_once(' ').unwrap(); format!(r#"<a:{name} idx="{index}">{}</a:{name}>"#, color(paint)) };
    format!("<p:style>{}{}{}{}</p:style>", part("lnRef", line), part("fillRef", fill), part("effectRef", effects), part("fontRef", font))
}
/// The style of a shape from "Insert > Shapes".
fn usual() -> String { style("2 accent1 shade=50000", "1 accent1", "0 accent1", "minor lt1") }

/// A frame in pixels.
fn frame([x, y, width, height]: [i64; 4]) -> String { format!(r#"<a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>"#, x * 9525, y * 9525, width * 9525, height * 9525) }
fn preset(name: &str) -> String { format!(r#"<a:prstGeom prst="{name}"><a:avLst/></a:prstGeom>"#) }
fn boxed(at: [i64; 4]) -> String { frame(at) + &preset("rect") }

/// A paragraph whose text has these properties: attributes, and what stands in `a:rPr`.
fn paragraph(attributes: &str, content: &str, text: &str) -> String { format!(r#"<a:p><a:r><a:rPr lang="en-US"{attributes}>{content}</a:rPr><a:t>{text}</a:t></a:r></a:p>"#) }
fn plain(text: &str) -> String { paragraph("", "", text) }
fn body(paragraphs: &str) -> String { if paragraphs.is_empty() { String::new() } else { format!("<p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody>") } }

fn shape(id: u32, name: &str, properties: &str, style: &str, paragraphs: &str) -> String {
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{properties}</p:spPr>{style}{}</p:sp>"#, body(paragraphs))
}
fn text_box(id: u32, name: &str, properties: &str, paragraphs: &str) -> String { shape(id, name, properties, "", paragraphs).replace("<p:cNvSpPr/>", r#"<p:cNvSpPr txBox="1"/>"#) }
/// A placeholder with the attributes of its `p:ph`.
fn placeholder(id: u32, name: &str, attributes: &str, properties: &str, paragraphs: &str) -> String {
    let paragraphs = if paragraphs.is_empty() { r#"<a:p><a:endParaRPr lang="en-US"/></a:p>"# } else { paragraphs };
    shape(id, name, properties, "", paragraphs).replace("<p:cNvSpPr/><p:nvPr/>", &format!(r#"<p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {attributes}/></p:nvPr>"#))
}
fn connector(id: u32, name: &str, properties: &str, style: &str) -> String {
    format!(r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>{properties}</p:spPr>{style}</p:cxnSp>"#)
}
/// A group whose objects have coordinates of their own, which begin at the first two of `inner` and are as many as the other two.
fn group(id: u32, name: &str, at: [i64; 4], inner: [i64; 4], properties: &str, shapes: &str) -> String {
    let [x, y, width, height] = inner.map(|value| value * 9525);
    let place = frame(at).replace("</a:xfrm>", &format!(r#"<a:chOff x="{x}" y="{y}"/><a:chExt cx="{width}" cy="{height}"/></a:xfrm>"#));
    format!(r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{place}{properties}</p:grpSpPr>{shapes}</p:grpSp>"#)
}
/// A picture of the first slide.
fn picture(id: u32, name: &str, crop: &str, properties: &str, style: &str) -> String {
    format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="{name}" descr="A picture"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdShape2"/>{crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{properties}</p:spPr>{style}</p:pic>"#)
}
/// A table of one row with two cells. `cell` is what `a:tcPr` of the first one holds, and `paint` the fill of its text.
fn table(id: u32, name: &str, [x, y, width, height]: [i64; 4], cell: &str, paint: &str) -> String {
    let column = width * 9525 / 2;
    let one = |text: &str, paint: &str, fill: &str| format!(r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{}</a:txBody><a:tcPr>{fill}</a:tcPr></a:tc>"#, paragraph("", paint, text));
    format!(r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="{name}"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="{column}"/><a:gridCol w="{column}"/></a:tblGrid><a:tr h="{}">{}{}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        x * 9525, y * 9525, width * 9525, height * 9525, height * 9525, one("First", paint, cell), one("Second", "", ""))
}

const TITLE: [i64; 4] = [96, 48, 1088, 120];
const BODY: [i64; 4] = [96, 192, 1088, 432];
const DATE: [i64; 4] = [96, 656, 288, 40];
const FOOTER: [i64; 4] = [424, 656, 432, 40];
const NUMBER: [i64; 4] = [896, 656, 288, 40];
fn number(text: &str) -> String { format!(r#"<a:p><a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="slidenum"><a:rPr lang="en-US"/><a:t>{text}</a:t></a:fld><a:endParaRPr lang="en-US"/></a:p>"#) }

/// The date, the footer and the number as a layout or a slide of PowerPoint has them: numbered from 10 on, with no frame of their own.
fn footers(first: u32, words: &str, page: &str) -> String {
    placeholder(first, "Date Placeholder", r#"type="dt" sz="half" idx="10""#, "", &plain("5 May 2026"))
        + &placeholder(first + 1, "Footer Placeholder", r#"type="ftr" sz="quarter" idx="11""#, "", &if words.is_empty() { String::new() } else { plain(words) })
        + &placeholder(first + 2, "Slide Number Placeholder", r#"type="sldNum" sz="quarter" idx="12""#, "", &number(page))
}

// ---------------------------------------------------------------- the decks

const COLORS: [(&str, &str); 12] = [
    ("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "1F2A44"), ("lt2", "E8ECF2"), ("accent1", "2F6DB5"), ("accent2", "D9722E"),
    ("accent3", "5E8C31"), ("accent4", "8B4BA0"), ("accent5", "2A9D8F"), ("accent6", "C0392B"), ("hlink", "0563C1"), ("folHlink", "954F72"),
];

/// A style matrix as the themes of Office have one: plain, light and dark fills, three widths, effects for the third style, and backgrounds.
fn matrix() -> String {
    let lines: String = [9525, 19050, 28575].map(|width| line(&width.to_string(), &format!(r#"{}<a:prstDash val="solid"/>"#, solid("phClr")))).concat();
    format!("<a:fillStyleLst>{}{}{}</a:fillStyleLst><a:lnStyleLst>{lines}</a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst>{}</a:effectLst></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst>{}{}{}</a:bgFillStyleLst>",
        solid("phClr"), gradient(&[(0, "phClr tint=50000"), (100_000, "phClr")], DOWN), gradient(&[(0, "phClr shade=50000"), (60_000, "phClr"), (100_000, "phClr tint=50000")], DOWN),
        format_args!(r#"<a:outerShdw blurRad="57150" dist="19050" dir="5400000" algn="ctr" rotWithShape="0">{}</a:outerShdw>"#, color("000000 alpha=40000")),
        solid("phClr"), solid("phClr tint=95000"), gradient(&[(0, "phClr tint=50000"), (100_000, "phClr")], DOWN))
}

/// `xml` with what stands between two marks replaced.
fn between(xml: &str, from: &str, to: &str, value: &str) -> String {
    let start = xml.find(from).unwrap_or_else(|| panic!("{from}")) + from.len();
    let end = start + xml[start..].find(to).unwrap_or_else(|| panic!("{to}"));
    format!("{}{value}{}", &xml[..start], &xml[end..])
}

/// An export of AISlide with two masters, five layouts and three slides on the first of them. The first slide has a picture and the third a
/// chart. The fifth layout belongs to the second master.
fn shell() -> &'static Package {
    static SHELL: OnceLock<Package> = OnceLock::new();
    SHELL.get_or_init(|| {
        let mut design = execute_request(json!({"op":"design_defaults"})).unwrap();
        let first = design["masters"][0]["id"].clone();
        let mut theme = design["theme"].clone();
        theme["colors"]["accent1"] = json!("C2410C");
        design["masters"].as_array_mut().unwrap().push(json!({"id":"second","name":"Second","background":"@lt1","elements":[],"theme":theme}));
        design["layouts"] = ["Content", "Picture", "Blank", "Section", "Other"].iter().enumerate().map(|(index, name)| json!({"id":format!("l{}", index + 1),"name":name,"master_id":if index == 4 { json!("second") } else { first.clone() },"elements":[]})).collect();
        let image = json!({"type":"picture","id":"Photo","x":40,"y":450,"width":220,"height":160,"base64":PNG,"mime_type":"image/png","alt":"A picture"});
        let chart = json!({"type":"chart","id":"Sales","x":100,"y":100,"width":600,"height":400,"kind":"bar","categories":["A","B"],"series":[{"name":"One","values":[1,2]},{"name":"Two","values":[2,3]}]});
        let slides: Vec<_> = [vec![image], vec![], vec![chart]].into_iter().enumerate().map(|(index, elements)| json!({"id":format!("slide-{}", index + 1),"title":format!("Slide {}", index + 1),"background":"@lt1","inherit_background":true,"layout_id":"l1","notes":"","elements":elements})).collect();
        let deck = json!({"version":1,"title":"A presentation","width":1280,"height":720,"design":design,"slides":slides});
        Package::open(STANDARD.decode(execute_request(json!({"op":"export","deck":deck})).unwrap()["base64"].as_str().unwrap()).unwrap()).unwrap()
    })
}
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAFklEQVR4nGP8z8DAwMDAxMDAwMDAAAANHQEDasKb6QAAAABJRU5ErkJggg==";

/// The parts of a deck that a test has changed.
#[derive(Clone)]
struct Deck(BTreeMap<String, String>);

impl Deck {
    /// The master and its layouts have the placeholders of a presentation from PowerPoint, and the slides are empty.
    fn new() -> Self {
        let colors: String = COLORS.iter().map(|(name, value)| format!("<a:{name}>{}</a:{name}>", color(value))).collect();
        let level = |size: u32, font: &str| format!(r#"<a:lvl1pPr algn="l"><a:defRPr sz="{size}">{}<a:latin typeface="{font}"/></a:defRPr></a:lvl1pPr>"#, solid("tx1"));
        let shapes = [
            placeholder(2, "Title Placeholder", r#"type="title""#, &boxed(TITLE), &plain("Click to edit")), placeholder(3, "Text Placeholder", r#"type="body" idx="1""#, &boxed(BODY), &plain("Click to edit")),
            placeholder(4, "Date Placeholder", r#"type="dt" sz="half" idx="2""#, &boxed(DATE), &plain("5 May 2026")), placeholder(5, "Footer Placeholder", r#"type="ftr" sz="quarter" idx="3""#, &boxed(FOOTER), ""),
            placeholder(6, "Slide Number Placeholder", r#"type="sldNum" sz="quarter" idx="4""#, &boxed(NUMBER), &number("‹#›")),
        ].concat();
        let title = placeholder(2, "Title", r#"type="title""#, "", &plain("Click to edit"));
        Self(BTreeMap::new())
            .with(THEME, |xml| between(&between(&xml, r#"<a:clrScheme name="Report">"#, "</a:clrScheme>", &colors), r#"<a:fmtScheme name="Report">"#, "</a:fmtScheme>", &matrix()))
            .with(OTHER_THEME, |xml| between(&between(&xml, r#"<a:clrScheme name="Report">"#, "</a:clrScheme>", &colors.replace("2F6DB5", "C2410C")), r#"<a:fmtScheme name="Report">"#, "</a:fmtScheme>", &matrix().replace(r#"w="19050""#, r#"w="57150""#)))
            .with(MASTER, |xml| between(&xml, "<p:txStyles>", "</p:txStyles>", &format!("<p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle>", level(4400, "+mj-lt"), level(2800, "+mn-lt"), level(1800, "+mn-lt"))))
            .page(MASTER, r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#).on(MASTER, &shapes)
            .on(&layout_part(1), &(title.clone() + &placeholder(3, "Content", r#"idx="1""#, "", &plain("Click to edit")) + &footers(4, "", "‹#›")))
            .on(&layout_part(2), &(title + &placeholder(3, "Picture Placeholder", r#"type="pic" idx="13""#, &boxed([800, 200, 300, 220]), "") + &footers(4, "", "‹#›")))
            .on(&slide_part(1), "").on(&slide_part(3), "")
    }

    fn with(mut self, path: &str, change: impl FnOnce(String) -> String) -> Self {
        let xml = change(self.0.remove(path).unwrap_or_else(|| shell().text(path).unwrap().to_owned()));
        roxmltree::Document::parse(&xml).unwrap_or_else(|error| panic!("{path}: {error}\n{xml}"));
        self.0.insert(path.into(), xml);
        self
    }
    fn replace(self, path: &str, from: &str, to: &str) -> Self { self.with(path, |xml| { assert!(xml.contains(from), "{path}: {from}"); xml.replacen(from, to, 1) }) }
    /// Puts shapes on a slide, a layout or a master.
    fn on(self, path: &str, shapes: &str) -> Self { self.with(path, |xml| between(&xml, "</p:grpSpPr>", "</p:spTree>", shapes)) }
    /// Gives a slide, a layout or a master a background, `p:bg`.
    fn page(self, path: &str, background: &str) -> Self {
        self.with(path, |xml| { let bare = xml.split_once("<p:bg>").map_or(xml.clone(), |(before, rest)| format!("{before}{}", rest.split_once("</p:bg>").unwrap().1)); bare.replacen("<p:spTree>", &format!("{background}<p:spTree>"), 1) })
    }
    /// Puts a slide on another layout.
    fn laid_out(self, slide: usize, layout: usize) -> Self { self.with(&format!("ppt/slides/_rels/slide{slide}.xml.rels"), |xml| between(&xml, "slideLayouts/slideLayout", ".xml", &layout.to_string())) }

    fn bytes(&self) -> Vec<u8> {
        let mut package = shell().clone();
        if self.0.keys().all(|path| package.parts().contains_key(path)) {
            for (path, xml) in &self.0 { package.replace_part(path, xml.clone().into_bytes()).unwrap(); }
            return package.save().unwrap();
        }
        // A part that the shell does not have.
        let mut parts = package.parts().clone();
        parts.extend(self.0.iter().map(|(path, xml)| (path.clone(), xml.clone().into_bytes())));
        Package::from_parts(parts).unwrap().save().unwrap()
    }
    fn open(&self) -> Value { opened(&self.bytes()) }
}

fn open_result(bytes: &[u8]) -> Value { execute_request(json!({"op":"open_presentation","id":"looks","base64":STANDARD.encode(bytes)})).unwrap() }
fn opened(bytes: &[u8]) -> Value { open_result(bytes)["document"].clone() }
fn saved(document: &Value) -> Vec<u8> { STANDARD.decode(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"].as_str().unwrap()).unwrap() }

fn request(document: &Value, mut request: Value) -> Result<Value, String> {
    request["document"] = document.clone(); request["expected_revision"] = document["revision"].clone();
    if !["resize_canvas", "refresh_fields", "edit_elements", "replace_text_content"].iter().any(|op| request["op"] == *op) { request["expected_hash"] = document["hash"].clone(); }
    execute_request(request).map_err(|error| error.to_string())
}
fn edit(document: &Value, operations: Value) -> Value { request(document, json!({"op":"apply_operations","operations":operations})).unwrap_or_else(|error| panic!("{error}"))["document"].clone() }
fn refused(document: &Value, operations: Value) -> String { request(document, json!({"op":"apply_operations","operations":operations})).unwrap_err() }
fn transaction(document: &Value, operations: Value) -> Value {
    execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}})).unwrap_or_else(|error| panic!("{error}"))
}
/// The deck that a request makes of the deck of `document`, as an edit of it.
fn with_deck(document: &Value, mut change: Value) -> Value { change["deck"] = document["deck"].clone(); let deck = execute_request(change).unwrap_or_else(|error| panic!("{error}")); transaction(document, json!([{"op":"replace","path":"/deck","value":deck}])) }
fn slides(document: &Value, operations: Value) -> Value {
    execute_request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":operations})).unwrap_or_else(|error| panic!("{error}"))["document"].clone()
}

/// Puts elements of the first slide into a group, scales it, and takes it apart. Each time the file has to read as the deck. Answers the first two.
fn grouped(document: &Value, ids: &[&str], scale: f64) -> [Value; 2] {
    let select = |document: &Value, operation: Value| execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"operation":operation})).unwrap_or_else(|error| panic!("{operation}: {error}"))["transaction"]["document"].clone();
    let group = select(document, json!({"op":"group","ids":ids,"group_id":"Group of a test"}));
    kept(&group, "a group");
    let [x, y, width, height] = place(element(&group, 1, "Group of a test"));
    let scaled = select(&group, json!({"op":"resize","ids":["Group of a test"],"x":x,"y":y,"width":width * scale,"height":height * scale}));
    for (group, step) in [(&scaled, "a scaled group"), (&select(&group, json!({"op":"ungroup","ids":["Group of a test"]})), "a group taken apart"), (&select(&scaled, json!({"op":"ungroup","ids":["Group of a test"]})), "a scaled group taken apart")] { kept(group, step); }
    [group, scaled]
}

fn find<'a>(elements: &'a Value, id: &str) -> Option<&'a Value> { elements.as_array()?.iter().find_map(|element| if element["id"] == id { Some(element) } else { find(&element["children"], id) }) }
/// An element of a slide, counted from 1.
fn element<'a>(document: &'a Value, slide: usize, id: &str) -> &'a Value { find(&document["deck"]["slides"][slide - 1]["elements"], id).unwrap_or_else(|| panic!("no {id} on slide {slide}: {}", document["deck"]["slides"][slide - 1]["elements"])) }
fn layout(document: &Value, number: usize) -> &Value { document["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["source_id"] == layout_part(number)).unwrap() }

/// How an element looks: its kind, its fill, and its line with its width where it has one.
fn look(element: &Value) -> Value {
    let width = element["stroke_width"].as_f64().unwrap_or(0.0);
    json!([element["type"], element["fill"], if width > 0.0 { element.get("stroke").or(element.get("color")).cloned().unwrap_or_default() } else { Value::Null }, width])
}
/// The color of a text: that of its first run, or else that of the text.
fn ink(element: &Value) -> &Value { let run = &element["format"]["paragraphs"][0]["runs"][0]["style"]["color"]; if run.is_null() { &element["color"] } else { run } }
fn place(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|name| (element[name].as_f64().unwrap() * 100.0).round() / 100.0) }
fn pixels(frame: [i64; 4]) -> [f64; 4] { frame.map(|value| value as f64) }

/// The paragraphs of a text with all that they show, whether they state it or take it from the text.
fn paragraphs(element: &Value) -> Vec<Value> {
    let format = &element["format"];
    let or = |value: &Value, other: Value| if value.is_null() { other } else { value.clone() };
    let frame = json!({"font_size":element["font_size"],"color":element["color"],"bold":element["bold"] == true,"italic":format["italic"] == true,"underline":format["underline"] == true,"font_family":or(&format["font_family"], json!("@minor"))});
    let stated = format["paragraphs"].as_array().filter(|paragraphs| !paragraphs.is_empty()).cloned().unwrap_or_else(|| element["text"].as_str().unwrap().split('\n').map(|text| json!({"runs":[{"text":text}]})).collect());
    stated.into_iter().map(|mut paragraph| {
        for (key, value) in [("alignment", or(&format["alignment"], json!("left"))), ("bullet", or(&format["bullet"], json!("none"))), ("line_spacing", json!({"kind":"percent","value":95_833}))] { if paragraph[key].is_null() { paragraph[key] = value; } }
        // A bullet stands so far in front of its words where the paragraph does not say it: seven tenths of the size, as long as the margin leaves so much.
        // A page of another size rounds the margin and the indent each for itself.
        if let (true, Some(margin), Some(size), Some(indent)) = (paragraph["bullet"] == "bullet", paragraph["margin_left"].as_f64(), element["font_size"].as_f64(), paragraph["indent"].as_f64()) {
            if (indent - (size * -0.7 * 9525.0).round().max(-margin)).abs() <= 2.0 { paragraph["indent"] = Value::Null; }
        }
        let runs: Vec<_> = paragraph["runs"].as_array().unwrap().iter().filter(|run| run["text"] != "" || !run["field"].is_null()).map(|run| {
            let mut style = frame.clone();
            // Japanese is what a text of the model has that names no language.
            for (key, value) in run["style"].as_object().into_iter().flatten().filter(|(_, value)| !value.is_null() && **value != "ja-JP") { style[key] = value.clone(); }
            json!({"text":run["text"],"field":run["field"],"style":style})
        }).collect();
        paragraph["runs"] = json!(runs);
        paragraph
    }).collect()
}

/// What a deck shows, without the ways to write the same: rounded numbers, and nothing for what is left out.
fn shown(document: &Value) -> Value {
    fn tidy(value: &Value) -> Value {
        let mut value = value.clone();
        if value["text"].is_string() && value["font_size"].is_number() {
            let paragraphs = paragraphs(&value);
            // The runs have the look of the text now, wherever it stood. A text of a deck may follow its layout and state a size of its own, and
            // the reader takes that for a text that does not follow.
            if paragraphs.iter().any(|paragraph| paragraph["runs"] != json!([])) {
                for key in ["font_size", "color", "bold"] { value[key] = Value::Null; }
                for key in ["italic", "underline", "font_family", "alignment", "bullet"] { value["format"][key] = Value::Null; }
            }
            // A shape that has no text body in the file states no font. The body that it gets for its words has that of the theme.
            if value["text"] == "" && value["format"]["font_family"] == "@minor" { value["format"]["font_family"] = Value::Null; }
            value["format"]["paragraphs"] = json!(paragraphs); value["format"]["inherit_layout"] = Value::Null;
            if ["left", "right", "top", "bottom"].iter().all(|side| value["format"]["padding"][side] == json!(0.0)) { value["format"]["padding"] = Value::Null; }
        }
        if value["stroke_width"] == json!(0.0) { value["stroke"] = Value::Null; }
        // The first level is the one of a paragraph that names none.
        if value["level"] == json!(0) { value["level"] = Value::Null; }
        match &value {
            Value::Object(fields) => Value::Object(fields.iter().filter(|(key, _)| !["native_source_id", "source_id", "base64"].contains(&key.as_str())).map(|(key, value)| (key.clone(), tidy(value))).filter(|(_, value)| !value.is_null() && *value != json!({}) && *value != json!([]) && *value != json!(false)).collect()),
            Value::Array(items) => items.iter().map(tidy).collect(),
            Value::Number(number) => json!((number.as_f64().unwrap() * 100.0).round() / 100.0),
            other => other.clone(),
        }
    }
    // A slide that takes the background of its layout shows that one, whatever its own field says.
    let part = |part: &Value| json!([if part["inherit_background"] == true { json!("inherited") } else { tidy(&part["background"]) }, tidy(&part["elements"]), part["hide_master_graphics"] == json!(true)]);
    let deck = &document["deck"];
    let parts = |parts: &Value| parts.as_array().unwrap().iter().map(part).collect::<Vec<_>>();
    // The first master has the theme of the deck, or one of its own.
    let colors: Vec<_> = deck["design"]["masters"].as_array().unwrap().iter().map(|master| if master["theme"].is_null() { &deck["design"]["theme"] } else { &master["theme"] }["colors"].clone()).collect();
    json!({"size": [deck["width"], deck["height"]], "slides": parts(&deck["slides"]), "layouts": parts(&deck["design"]["layouts"]), "masters": parts(&deck["design"]["masters"]), "colors": colors})
}

/// The parts that two files have differently. The record that AISlide keeps in a file changes with every edit and does not count.
fn changed(before: &[u8], after: &[u8]) -> Vec<String> {
    let [before, after] = [before, after].map(|bytes| Package::open(bytes.to_vec()).unwrap());
    let names: BTreeSet<_> = before.parts().keys().chain(after.parts().keys()).collect();
    names.into_iter().filter(|name| !name.starts_with("customXml/") && before.part(name).ok() != after.part(name).ok()).cloned().collect()
}

/// Saves a document, and checks that the file reads as the document shows. Answers the saved file.
fn kept(document: &Value, step: &str) -> Vec<u8> { kept_within(document, step, 0.0) }
/// The same for a step that scales something: a file has whole units, and hundredths of a point for a text.
fn kept_scaled(document: &Value, step: &str) -> Vec<u8> { kept_within(document, step, 0.011) }
fn kept_within(document: &Value, step: &str, loss: f64) -> Vec<u8> {
    let bytes = saved(document);
    let (left, right) = (shown(&opened(&bytes)), shown(document));
    let apart = difference(&left, &right, loss, String::new());
    if left != right && (loss == 0.0 || !apart.is_empty()) { panic!("{step}: the saved file reads otherwise\n{apart}"); }
    bytes
}
fn difference(left: &Value, right: &Value, loss: f64, path: String) -> String {
    match (left, right) {
        (Value::Object(one), Value::Object(other)) => one.keys().chain(other.keys()).collect::<BTreeSet<_>>().into_iter().filter(|key| one.get(*key) != other.get(*key)).map(|key| difference(&left[key], &right[key], loss, format!("{path}.{key}"))).collect(),
        (Value::Array(one), Value::Array(other)) if one.len() == other.len() => (0..one.len()).filter(|index| one[*index] != other[*index]).map(|index| difference(&one[index], &other[index], loss, format!("{path}[{index}]"))).collect(),
        // Margins and the distances between paragraphs are whole units. A page of another size rounds them, in the deck otherwise than in its file.
        (Value::Number(one), Value::Number(other)) if (one.as_f64().unwrap() - other.as_f64().unwrap()).abs() <= if [".margin_left", ".indent", ".value"].iter().any(|unit| path.ends_with(unit)) { loss * 200.0 } else { loss } => String::new(),
        _ => format!("{path}: file {left}\n{}deck {right}\n", " ".repeat(path.len() + 2)),
    }
}

/// XML in one form: without the namespaces that AISlide repeats on what it writes, and with one way to write an empty element.
fn written(xml: &str) -> String {
    const SPACES: [(&str, &str); 3] = [("a", "http://schemas.openxmlformats.org/drawingml/2006/main"), ("p", "http://schemas.openxmlformats.org/presentationml/2006/main"), ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships")];
    fn write(node: roxmltree::Node<'_, '_>, result: &mut String) {
        if node.is_text() { result.push_str(node.text().unwrap()); }
        if !node.is_element() { return; }
        let named = |space: Option<&str>, name: &str| match SPACES.iter().find(|(_, uri)| space == Some(*uri)) { Some((prefix, _)) => format!("{prefix}:{name}"), None => name.to_owned() };
        let name = named(node.tag_name().namespace(), node.tag_name().name());
        result.push_str(&format!("<{name}"));
        for attribute in node.attributes() { result.push_str(&format!(r#" {}="{}""#, named(attribute.namespace(), attribute.name()), attribute.value())); }
        if !node.has_children() { return result.push_str("/>"); }
        result.push('>');
        for child in node.children() { write(child, result); }
        result.push_str(&format!("</{name}>"));
    }
    let wrapped = format!("<x {}>{xml}</x>", SPACES.map(|(prefix, uri)| format!(r#"xmlns:{prefix}="{uri}""#)).join(" "));
    let document = roxmltree::Document::parse(&wrapped).unwrap_or_else(|error| panic!("{error}: {xml}"));
    let mut result = String::new();
    for node in document.root_element().children() { write(node, &mut result); }
    result
}

/// The XML of a shape in a saved file.
fn xml_of(bytes: &[u8], path: &str, name: &str) -> String {
    let package = Package::open(bytes.to_vec()).unwrap();
    let xml = package.text(path).unwrap();
    let document = roxmltree::Document::parse(xml).unwrap();
    let named = document.descendants().find(|node| node.tag_name().name() == "cNvPr" && node.attribute("name") == Some(name)).unwrap_or_else(|| panic!("{name} in {path}"));
    written(&xml[named.ancestors().nth(2).unwrap().range()])
}

/// The findings of one code in a preview and in a preflight.
fn found(document: &Value, code: &str) -> [Vec<String>; 2] {
    let options = json!({"page_indices":(0..document["deck"]["slides"].as_array().unwrap().len().min(8)).collect::<Vec<_>>()});
    [("preview_presentation", "warnings"), ("preflight_presentation", "findings")].map(|(op, key)| {
        execute_request(json!({"op":op,"document":document,"options":options})).unwrap()[key].as_array().unwrap().iter().filter(|entry| entry["code"] == code).map(|entry| entry["message"].as_str().unwrap().to_owned()).collect()
    })
}
fn named(warnings: &Value, code: &str) -> Vec<String> { warnings.as_array().unwrap().iter().filter_map(Value::as_str).filter(|warning| warning.starts_with(code)).map(str::to_owned).collect() }

// ---------------------------------------------------------------- colors

const LIGHT: &str = "accent1 lumMod=20000 lumOff=80000";

/// Changed colors of the theme in every place that has one: a fill, a line, a text, a gradient, a shadow, a table, a background and a chart.
fn colored() -> Deck {
    let shadow = format!(r#"<a:effectLst><a:outerShdw blurRad="50800" dist="38100" dir="2700000" algn="tl" rotWithShape="0">{}</a:outerShdw></a:effectLst>"#, color("accent1 lumMod=50000 alpha=40000"));
    Deck::new()
        .on(&slide_part(1), &[
            shape(2, "Box", &[boxed([40, 40, 300, 120]), solid(LIGHT), line("19050", &solid("accent1 shade=50000"))].concat(), "", &paragraph("", &solid("accent1 lumMod=50000"), "Text")),
            shape(3, "Blend", &[boxed([400, 40, 300, 120]), gradient(&[(0, "accent1 tint=50000"), (100_000, "accent1")], DOWN), shadow].concat(), "", ""),
            table(4, "Table", [40, 220, 600, 80], &solid(LIGHT), &solid("accent1 lumMod=50000")),
        ].concat())
        .page(&slide_part(2), &format!("<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>", solid("accent1 lumMod=75000")))
        .with(&slide_part(3), |_| shell().text(&slide_part(3)).unwrap().to_owned())
        .replace(CHART, r#"<a:schemeClr val="accent1"/>"#, &color("accent1 lumMod=75000"))
}

/// Where these colors stand in the deck, and what they are with the accents 2F6DB5 and C2410C.
const PLACES: [(&str, &str, &str); 11] = [
    ("/slides/0/elements/0/fill", "D2E2F3", "FBD5C6"), ("/slides/0/elements/0/stroke", "204E84", "8E2D06"),
    ("/slides/0/elements/1/fill", "BEC8DE", "E3C0BC"), ("/slides/0/elements/1/visual/gradient/stops/0/color", "BEC8DE", "E3C0BC"), ("/slides/0/elements/1/visual/gradient/stops/1/color", "@accent1", "@accent1"),
    ("/slides/0/elements/1/visual/shadow/color", "18375B", "612106"), ("/slides/0/elements/2/format/cells/0/style/fill", "D2E2F3", "FBD5C6"), ("/slides/0/elements/2/format/cells/0/style/text_style/color", "18375B", "612106"),
    ("/slides/1/background", "235288", "923109"), ("/slides/2/elements/0/series/0/color", "235288", "923109"), ("/slides/2/elements/0/series/1/color", "@accent2", "@accent2"),
];
fn paints(document: &Value) -> Vec<String> { PLACES.iter().map(|(path, ..)| document["deck"].pointer(path).and_then(Value::as_str).unwrap_or("nothing").to_owned()).collect() }

/// ECMA-376 part 1, 20.1.2.3: the changes of a color apply in their order. The file goes on naming the theme color, so these colors follow the
/// theme of the deck, and Undo brings back the document and the file as they were.
#[test]
fn changed_theme_colors_show_and_follow_the_theme() {
    let deck = colored();
    let document = deck.open();
    assert_eq!(paints(&document), PLACES.map(|(_, before, _)| before));
    assert_eq!(ink(element(&document, 1, "Box")), "18375B");
    assert_eq!(element(&document, 1, "Blend")["visual"]["shadow"]["opacity"], 0.4);
    assert!(kept(&document, "unchanged") == deck.bytes());

    let mut theme = document["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("C2410C");
    let result = with_deck(&document, json!({"op":"set_master_theme","master_id":document["deck"]["design"]["masters"][0]["id"],"theme":theme}));
    assert_eq!(paints(&result["document"]), PLACES.map(|(.., after)| after));
    assert_eq!(ink(element(&result["document"], 1, "Box")), "612106");
    let bytes = kept(&result["document"], "another accent");
    assert_eq!(changed(&deck.bytes(), &bytes), [THEME]);
    let back = transaction(&result["document"], result["receipt"]["inverse"].clone())["document"].clone();
    assert_eq!(back["hash"], document["hash"]);
    assert!(saved(&back) == deck.bytes());

    // What the same edit gives an element stays, and so does what an earlier edit gave it.
    let filled = edit(&document, json!([{"op":"set_surface","slide_id":document["deck"]["slides"][0]["id"],"ids":["Box"],"surface":{"stroke":"D2E2F3"}}]));
    let mut changed_deck = execute_request(json!({"op":"set_master_theme","deck":filled["deck"],"master_id":document["deck"]["design"]["masters"][0]["id"],"theme":theme})).unwrap();
    changed_deck["slides"][0]["elements"][0]["fill"] = json!("@accent3");
    let both = transaction(&filled, json!([{"op":"replace","path":"/deck","value":changed_deck}]))["document"].clone();
    assert_eq!(look(element(&both, 1, "Box")), json!(["shape", "@accent3", "D2E2F3", 2.0]));
    assert_eq!(element(&both, 1, "Blend")["fill"], "E3C0BC");
    kept(&both, "a theme and a fill in one edit");
    // An edit of something else leaves the colors to the theme.
    let moved = edit(&document, json!([{"op":"set_frame","slide_id":document["deck"]["slides"][0]["id"],"id":"Blend","frame":{"x":420,"y":60,"width":200,"height":100}}]));
    let later = with_deck(&moved, json!({"op":"set_master_theme","master_id":document["deck"]["design"]["masters"][0]["id"],"theme":theme}));
    assert_eq!(paints(&later["document"]), PLACES.map(|(.., after)| after));
    kept(&later["document"], "another accent after a move");
}

/// In many themes one accent is a tint of another. Digits that somebody chose become the theme color with the same digits when the deck gets
/// another theme, but a tint goes on naming the color that it is a tint of.
#[test]
fn a_changed_theme_color_does_not_become_another_color_with_the_same_digits() {
    let digits = shape(9, "Digits", &[boxed([40, 400, 300, 120]), solid("D2E2F3")].concat(), "", "");
    let deck = colored().replace(&slide_part(1), "</p:spTree>", &format!("{digits}</p:spTree>"));
    // The theme gets the digits of three of these colors, for the second accent, the third one and the links.
    let mut theme = deck.open()["deck"]["design"]["theme"].clone();
    let names = [("accent3", "D2E2F3"), ("accent4", "235288"), ("hlink", "204E84")];
    let deck = names.iter().fold(deck, |deck, (name, value)| { let old = theme["colors"][*name].as_str().unwrap(); let tag = |value: &str| format!("<a:{name}>{}</a:{name}>", color(value)); deck.replace(THEME, &tag(old), &tag(value)) });
    let document = deck.open();
    assert_eq!(paints(&document), PLACES.map(|(_, before, _)| before));
    for (name, value) in names { assert_eq!(document["deck"]["design"]["theme"]["colors"][name], value); }

    theme["colors"]["accent1"] = json!("C2410C");
    let themed = with_deck(&document, json!({"op":"apply_theme","origin":document["origin"],"theme":theme}))["document"].clone();
    assert_eq!(paints(&themed), PLACES.map(|(.., after)| after));
    assert_eq!(element(&themed, 1, "Digits")["fill"], "@accent3");
    let bytes = kept(&themed, "another theme");
    let box_xml = xml_of(&bytes, &slide_part(1), "Box");
    assert!(box_xml.contains(&written(&solid(LIGHT))) && box_xml.contains(&written(&solid("accent1 shade=50000"))), "{box_xml}");
    assert!(xml_of(&bytes, &slide_part(1), "Digits").contains(&written(&solid("accent3"))));
    // The next theme finds them as they were.
    let again = opened(&bytes);
    theme["colors"]["accent1"] = json!("2F6DB5");
    let back = with_deck(&again, json!({"op":"apply_theme","origin":again["origin"],"theme":theme}))["document"].clone();
    assert_eq!(paints(&back), PLACES.map(|(_, before, _)| before));

    // One with a color that somebody gave the shape before.
    let filled = edit(&document, json!([{"op":"set_surface","slide_id":document["deck"]["slides"][0]["id"],"ids":["Box"],"surface":{"fill":"204E84"}}]));
    let themed = with_deck(&filled, json!({"op":"apply_theme","origin":filled["origin"],"theme":theme}))["document"].clone();
    assert_eq!(look(element(&themed, 1, "Box")), json!(["shape", "@hlink", "204E84", 2.0]));
    // Other words in the shape leave its colors to the theme.
    let slide = document["deck"]["slides"][0]["id"].clone();
    theme["colors"]["accent1"] = json!("C2410C");
    let worded = edit(&document, json!([{"op":"set_rich_text","slide_id":slide,"id":"Box","paragraphs":[{"runs":[{"text":"One "},{"text":"two","style":{"color":"C00000"}}]},{"runs":[{"text":"Three"}]}]}]));
    let themed = with_deck(&worded, json!({"op":"apply_theme","origin":worded["origin"],"theme":theme}))["document"].clone();
    assert_eq!(look(element(&themed, 1, "Box")), json!(["shape", "FBD5C6", "8E2D06", 2.0]));
    // A preset is another theme too.
    let styled = with_deck(&document, json!({"op":"apply_design_preset","origin":document["origin"],"preset_id":"trust"}))["document"].clone();
    for (path, before, _) in PLACES { let now = styled["deck"].pointer(path).and_then(Value::as_str).unwrap_or("nothing"); assert!(before.starts_with('@') || !now.starts_with('@'), "{path}: {before} became {now}"); }
    assert!(xml_of(&saved(&styled), &slide_part(1), "Box").contains(&written(&solid(LIGHT))));
}

/// An edit of a table writes the cell that it changes. The other colors go on naming the theme.
#[test]
fn a_table_keeps_the_changed_colors_that_an_edit_leaves_alone() {
    let deck = colored();
    let document = deck.open();
    let slide = document["deck"]["slides"][0]["id"].clone();
    let table = |operation: Value| execute_request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":slide,"id":"Table","operations":[operation]})).unwrap_or_else(|error| panic!("{error}"))["document"].clone();
    let cells = |bytes: &[u8]| xml_of(bytes, &slide_part(1), "Table").split("<a:tc>").skip(1).map(str::to_owned).collect::<Vec<_>>();
    let before = cells(&deck.bytes());
    let (fill, ink) = (written(&solid(LIGHT)), written(&solid("accent1 lumMod=50000")));
    assert!(before[0].contains(&fill) && before[0].contains(&ink));

    let worded = table(json!({"op":"set_cell_text","row":0,"column":0,"text":"Other"}));
    let after = cells(&kept(&worded, "another text of a cell"));
    assert!(after[0].contains("Other") && after[0].contains(&fill) && after[0].contains(&ink) && after[1] == before[1], "{after:?}");
    let filled = table(json!({"op":"set_cell_style","row":0,"column":0,"style":{"fill":"@accent3"}}));
    let after = cells(&kept(&filled, "another fill of a cell"));
    assert_eq!(after, [before[0].replace(&fill, &written(&solid("accent3"))), before[1].clone()]);
    let slanted = table(json!({"op":"set_cell_style","row":0,"column":0,"style":{"text_style":{"italic":true}}}));
    let after = cells(&kept(&slanted, "a cell in italics"));
    assert!(after[0].contains(&fill) && after[0].contains(&ink) && after[0].contains(r#" i="1""#) && after[1] == before[1], "{after:?}");

    let mut theme = document["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("C2410C");
    let themed = with_deck(&worded, json!({"op":"set_master_theme","master_id":document["deck"]["design"]["masters"][0]["id"],"theme":theme}));
    assert_eq!(paints(&themed["document"]), PLACES.map(|(.., after)| after));
    kept(&themed["document"], "another accent after an edit of a cell");
}

/// A cell that says nothing about its lines has single ones, in the deck as well. No edit of something else writes that into the file.
#[test]
fn the_lines_of_a_table_from_elsewhere_are_single_ones_without_a_word_about_it() {
    let deck = colored();
    let document = deck.open();
    let lines = |document: &Value| element(document, 1, "Table")["format"]["cells"].as_array().unwrap().iter().map(|cell| cell["style"]["text_format"]["paragraphs"][0]["line_spacing"].clone()).collect::<Vec<_>>();
    let single = vec![json!({"kind":"percent","value":100_000}); 2];
    assert_eq!(lines(&document), single);
    assert!(kept(&document, "unchanged") == deck.bytes());
    let italic = json!({"op":"set_cell_style","row":0,"column":1,"style":{"text_style":{"italic":true}}});
    for operations in [json!([{"op":"set_cell_text","row":0,"column":1,"text":"Other"}]), json!([italic]), json!([{"op":"set_cell_text","row":0,"column":1,"text":"One\nTwo"}, italic])] {
        let edited = execute_request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"id":"Table","operations":operations})).unwrap_or_else(|error| panic!("{operations}: {error}"))["document"].clone();
        assert_eq!(lines(&edited), single, "{operations}");
        let xml = xml_of(&kept(&edited, &operations.to_string()), &slide_part(1), "Table");
        assert!(!xml.contains("lnSpc"), "{operations}: {xml}");
    }
}

/// A cell without a word about its lines keeps single ones when its look is replaced or cleared, and that is no loss that anybody has to hear of.
#[test]
fn another_look_leaves_the_lines_of_a_cell_from_elsewhere_alone() {
    let document = colored().open();
    let cells = element(&document, 1, "Table")["format"]["cells"].clone();
    let line = |cell: &Value| cell["style"]["text_format"]["paragraphs"][0]["line_spacing"].clone();
    let bare = |cell: &Value| { let mut cell = cell.clone(); cell["style"].as_object_mut().unwrap().remove("text_format"); cell };
    let (first, mut second) = (bare(&cells[0]), bare(&cells[1]));
    second["style"]["fill"] = json!("123456");
    for operations in [
        json!([{"op":"replace_cell_style","row":0,"column":1,"style":second["style"]}]),
        json!([{"op":"replace_format","format":{"cells":[first,second]}}]),
        json!([{"op":"set_cell_style","row":0,"column":1,"style":{"fill":"123456","text_format":null}}]),
        json!([{"op":"update_format","format":{"cells":[{"row":0,"column":1,"style":{"fill":"123456","text_format":{"paragraphs":null}}}]}}]),
        json!([{"op":"update_format","format":{"cells":[]}}]),
    ] {
        let result = execute_request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"id":"Table","operations":operations})).unwrap_or_else(|error| panic!("{operations}: {error}"));
        assert!(!result["render_warnings"].to_string().contains("TABLE_STYLE_CLEARED"), "{operations}: {}", result["render_warnings"]);
        let edited = &result["document"];
        let after = element(edited, 1, "Table")["format"]["cells"].as_array().unwrap();
        assert_eq!(after.iter().map(line).collect::<Vec<_>>(), vec![json!({"kind":"percent","value":100_000}); 2], "{operations}");
        if operations[0]["format"]["cells"] == json!([]) { continue; }
        assert_eq!((&after[0], &after[1]["style"]["fill"]), (&cells[0], &json!("123456")), "{operations}");
        let xml = xml_of(&kept(edited, &operations.to_string()), &slide_part(1), "Table");
        assert!(!xml.contains("lnSpc"), "{operations}: {xml}");
    }
}

/// The format painter brings the look of a cell to a table from elsewhere. A cell that has none to bring leaves the other one as it is.
#[test]
fn a_painted_table_from_elsewhere_keeps_its_lines_and_its_plain_cells() {
    let deck = Deck::new().on(&slide_part(1), &(table(4, "Table", [40, 220, 600, 80], &solid(LIGHT), &solid("accent1 lumMod=50000")) + &table(5, "Target", [40, 400, 600, 80], "", "")));
    let document = deck.open();
    let slide = &document["deck"]["slides"][0]["id"];
    let style = execute_request(json!({"op":"copy_format","document":document,"slide_id":slide,"id":"Table"})).unwrap();
    assert!(!style.to_string().contains("line_spacing"), "{style}");
    let painted = execute_request(json!({"op":"apply_format","document":document,"expected_revision":document["revision"],"slide_id":slide,"ids":["Target"],"style":style})).unwrap()["document"].clone();
    let cells = |document: &Value, id: &str| element(document, 1, id)["format"]["cells"].clone();
    assert_eq!(cells(&painted, "Target"), cells(&document, "Table"));
    assert_eq!(cells(&painted, "Target")[1], cells(&document, "Target")[1]);
    let xml = xml_of(&kept(&painted, "a painted table"), &slide_part(1), "Target");
    assert!(!xml.contains("lnSpc"), "{xml}");
}

/// A changed color of the theme belongs to the place that names it. The digits that it shows are a color of their own wherever else somebody writes
/// them, also right beside it in what the same edit writes anew.
#[test]
fn the_digits_of_a_changed_theme_color_are_a_color_of_their_own_at_another_place() {
    let slide = |document: &Value| document["deck"]["slides"][0]["id"].clone();
    let table = |document: &Value, operation: Value| execute_request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":slide(document),"id":"Table","operations":[operation]})).unwrap_or_else(|error| panic!("{error}"))["document"].clone();
    let cells = |bytes: &[u8]| xml_of(bytes, &slide_part(1), "Table").split("<a:tc>").skip(1).map(str::to_owned).collect::<Vec<_>>();
    let (fill, ink) = (written(&solid(LIGHT)), written(&solid("accent1 lumMod=50000")));

    // In another cell. With another accent, only the first cell changes.
    let deck = colored();
    let before = cells(&deck.bytes());
    let bytes = kept(&table(&deck.open(), json!({"op":"set_cell_style","row":0,"column":1,"style":{"fill":"D2E2F3","text_style":{"color":"18375B"}}})), "the digits in another cell");
    let after = cells(&bytes);
    assert!(after[0] == before[0] && after[1].contains(&written(&solid("D2E2F3"))) && after[1].contains(&written(&solid("18375B"))), "{after:?}");
    let document = opened(&bytes);
    let mut theme = document["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("C2410C");
    let themed = with_deck(&document, json!({"op":"set_master_theme","master_id":document["deck"]["design"]["masters"][0]["id"],"theme":theme}))["document"].clone();
    let colors = [0, 1].map(|cell| ["fill", "text_style/color"].map(|path| element(&themed, 1, "Table").pointer(&format!("/format/cells/{cell}/style/{path}")).cloned().unwrap_or_default()));
    assert_eq!(json!(colors), json!([["FBD5C6", "612106"], ["D2E2F3", "18375B"]]));

    // In another line of the cell. Words that were one run keep its color where they become two.
    let deck = colored().replace(&slide_part(1), "<a:t>First</a:t></a:r></a:p>", &format!("<a:t>First</a:t></a:r></a:p>{}", paragraph("", &solid("C00000"), "More")));
    let document = deck.open();
    let run = |text: &str, italic: bool| json!({"text":text,"style":{"color":"18375B","italic":italic}});
    let dressed = json!({"fill":"D2E2F3","text_format":{"paragraphs":[{"runs":[run("Fi", false), run("rst", true)]}, {"runs":[run("More", false)]}]}});
    let lines = |bytes: &[u8]| cells(bytes)[0].split("<a:p>").skip(1).map(str::to_owned).collect::<Vec<_>>();
    let bytes = kept(&table(&document, json!({"op":"set_cell_style","row":0,"column":0,"style":dressed})), "the digits in another line");
    let after = lines(&bytes);
    assert!(after.len() == 2 && after[0].matches(&ink).count() == 2 && !after[0].contains("srgbClr") && after[1].contains(&written(&solid("18375B"))) && after[1].contains(&fill), "{after:?}");
    // Its words take it along when they go to another line.
    let mut paragraphs = document["deck"]["slides"][0]["elements"][2]["format"]["cells"][0]["style"]["text_format"]["paragraphs"].as_array().unwrap().clone();
    paragraphs.reverse();
    let cell = "/deck/slides/0/elements/2";
    let moved = transaction(&document, json!([{"op":"replace","path":format!("{cell}/rows/0/0"),"value":"More\nFirst"}, {"op":"replace","path":format!("{cell}/format/cells/0/style/text_format/paragraphs"),"value":paragraphs}]))["document"].clone();
    let after = lines(&kept(&moved, "words that move"));
    assert!(after.len() == 2 && after[0].contains("More") && after[0].contains(&written(&solid("C00000"))) && after[1].contains("First") && after[1].contains(&ink), "{after:?}");

    // At the other end of a gradient. A stop that is moved is still the same.
    let blend = |operations: Value, step: &str| xml_of(&kept(&transaction(&document, operations)["document"], step), &slide_part(1), "Blend");
    let stops = "/deck/slides/0/elements/1/visual/gradient/stops";
    for (operation, place, last, step) in [
        (json!({"op":"replace","path":format!("{stops}/1/color"),"value":"BEC8DE"}), 0, r#"<a:gs pos="100000"><a:srgbClr val="BEC8DE">"#, "the digits at the other end of a gradient"),
        (json!({"op":"replace","path":format!("{stops}/0/offset"),"value":0.25}), 25_000, r#"<a:gs pos="100000"><a:schemeClr val="accent1">"#, "a stop that is moved"),
    ] {
        let xml = blend(json!([operation]), step);
        assert!(xml.contains(&written(&format!(r#"<a:gs pos="{place}">{}</a:gs>"#, color("accent1 tint=50000")))) && xml.contains(last), "{step}: {xml}");
    }

    // A line that is written as a whole still has the color that its style gives it.
    let deck = Deck::new().on(&slide_part(1), &connector(2, "Line", &(frame([40, 300, 200, 100]) + &preset("line")), &style("1 accent1 shade=50000", "0 accent1", "0 accent1", "minor tx1")));
    let document = deck.open();
    let route = json!({"color":"204E84","stroke_width":1,"arrow":false,"routing":{"points":[[0.0,0.0],[0.25,0.75],[1.0,1.0]],"custom":true,"start_arrow":false,"dashed":false}});
    let xml = xml_of(&kept(&edit(&document, json!([{"op":"set_connector","slide_id":slide(&document),"id":"Line","connector":route}])), "a route of its own"), &slide_part(1), "Line");
    assert!(xml.contains(&written(&solid("accent1 shade=50000"))) && !xml.contains("srgbClr"), "{xml}");
}

/// The names of theme colors that one edit has kept are there for the next one, which writes them again.
#[test]
fn a_cell_with_a_changed_theme_color_can_be_edited_again_and_again() {
    let mut bytes = colored().bytes();
    for property in ["italic", "underline", "italic"] {
        let document = opened(&bytes);
        let mut style = json!({"fill":"D2E2F3","text_style":{"color":"18375B","bold":false}});
        style["text_style"][property] = json!(true);
        let edited = execute_request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"id":"Table","operations":[{"op":"set_cell_style","row":0,"column":0,"style":style}]})).unwrap_or_else(|error| panic!("{property}: {error}"));
        bytes = kept(&edited["document"], property);
        let xml = xml_of(&bytes, &slide_part(1), "Table");
        assert!(xml.contains(&written(&solid(LIGHT))) && xml.contains(&written(&solid("accent1 lumMod=50000"))) && !xml.contains("srgbClr"), "{property}: {xml}");
    }
}

/// A slide or a layout on another master has the colors, the lines and the effects of the theme there.
#[test]
fn a_slide_and_a_layout_show_what_another_master_gives_them() {
    let deck = colored();
    let deck = deck.clone().on(&layout_part(1), &(footers(4, "", "‹#›") + &shape(9, "Band", &[boxed([0, 0, 1280, 20]), solid(LIGHT)].concat(), "", "")))
        .on(&slide_part(2), &shape(2, "Styled", &boxed([100, 100, 200, 100]), &usual(), &plain("Text")));
    let document = deck.open();
    assert_eq!(look(element(&document, 2, "Styled")), json!(["shape", "@accent1", "204E84", 2.0]));
    let other = layout(&document, 5)["id"].clone();
    let moved = with_deck(&with_deck(&document, json!({"op":"assign_layout","slide_id":document["deck"]["slides"][0]["id"],"layout_id":other}))["document"], json!({"op":"assign_layout","slide_id":document["deck"]["slides"][1]["id"],"layout_id":other}))["document"].clone();
    assert_eq!(look(element(&moved, 1, "Box")), json!(["shape", "FBD5C6", "8E2D06", 2.0]));
    assert_eq!(look(element(&moved, 2, "Styled")), json!(["shape", "@accent1", "8E2D06", 6.0]));
    let bytes = kept(&moved, "slides on another master");
    assert_eq!(xml_of(&bytes, &slide_part(1), "Box"), xml_of(&deck.bytes(), &slide_part(1), "Box"));
    assert_eq!(xml_of(&bytes, &slide_part(2), "Styled"), xml_of(&deck.bytes(), &slide_part(2), "Styled"));

    let at = document["deck"]["design"]["layouts"].as_array().unwrap().iter().position(|entry| entry["id"] == layout(&document, 1)["id"]).unwrap();
    let result = transaction(&document, json!([{"op":"replace","path":format!("/deck/design/layouts/{at}/master_id"),"value":layout(&document, 5)["master_id"]}]));
    let moved = &result["document"];
    assert_eq!(find(&layout(moved, 1)["elements"], "Band").unwrap()["fill"], "FBD5C6");
    assert_eq!((look(element(moved, 1, "Box")), look(element(moved, 2, "Styled"))), (json!(["shape", "FBD5C6", "8E2D06", 2.0]), json!(["shape", "@accent1", "8E2D06", 6.0])));
    kept(moved, "a layout on another master");
    let back = transaction(moved, result["receipt"]["inverse"].clone())["document"].clone();
    assert!(saved(&back) == deck.bytes());
}

// ---------------------------------------------------------------- the style of a shape

/// ECMA-376 part 1, 20.1.4.2: the numbers of a style name an entry of the matrix of the theme, and its color stands for `phClr` there.
#[test]
fn a_shape_takes_its_fill_its_line_and_its_effects_from_the_theme() {
    let at = |index: i64| preset("roundRect").replace("<a:prstGeom", &format!("{}<a:prstGeom", frame([40 + 200 * index, 60, 160, 90])));
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Usual", &at(0), &usual(), &plain("Text")),
        shape(3, "Light", &at(1), &style("1 accent2", "2 accent1", "1 accent1", "minor dk1"), &plain("Text")),
        shape(4, "Dark", &at(2), &style("3 accent2", "3 accent1", "3 accent1", "minor lt1"), &plain("Text")),
        shape(5, "Plain", &at(3), &style("0 accent1", "1 accent3", "0 accent1", "minor lt1"), &plain("Text")),
        shape(6, "Empty", &at(4), &style("0 accent1", "0 accent1", "0 accent1", "minor accent1"), &plain("Text")),
        shape(7, "Background", &at(5), &style("0 accent1", "1002 lt2", "0 accent1", "minor dk1"), &plain("Text")),
    ].concat());
    let document = deck.open();
    let slide = |id: &str| element(&document, 1, id);
    assert_eq!(look(slide("Usual")), json!(["shape", "@accent1", "204E84", 2.0]));
    assert_eq!((ink(slide("Usual")), &slide("Usual")["visual"]["gradient"]), (&json!("@lt1"), &Value::Null));
    assert_eq!(look(slide("Light")), json!(["shape", "BEC8DE", "@accent2", 1.0]));
    assert_eq!(slide("Light")["visual"]["gradient"], json!({"kind":"linear","angle":90.0,"stops":[{"offset":0.0,"color":"BEC8DE","opacity":1.0},{"offset":1.0,"color":"@accent1","opacity":1.0}]}));
    assert_eq!(look(slide("Dark")), json!(["shape", "204E84", "@accent2", 3.0]));
    assert_eq!(slide("Dark")["visual"]["gradient"]["stops"].as_array().unwrap().iter().map(|stop| (stop["offset"].as_f64().unwrap(), stop["color"].as_str().unwrap())).collect::<Vec<_>>(), [(0.0, "204E84"), (0.6, "@accent1"), (1.0, "BEC8DE")]);
    assert_eq!(slide("Dark")["visual"]["shadow"], json!({"color":"000000","opacity":0.4,"blur":6.0,"distance":2.0,"angle":90.0}));
    assert_eq!(look(slide("Plain")), json!(["shape", "@accent3", null, 0.0]));
    // Without a fill and a line only the text of a rounded rectangle shows.
    assert_eq!((look(slide("Empty")), ink(slide("Empty"))), (json!(["shape", "none", null, 0.0]), &json!("@accent1")));
    assert_eq!(look(slide("Background")), json!(["shape", "E9EDF3", null, 0.0]));
    assert!(kept(&document, "unchanged") == deck.bytes());
}

/// What a shape states itself comes before its style, and a line that states only its width or only its color has the rest from it.
#[test]
fn what_a_shape_states_comes_before_its_style() {
    let at = |index: i64| boxed([40 + 150 * (index % 8), 60 + 150 * (index / 8), 120, 90]);
    let shadowed = style("2 accent1 shade=50000", "1 accent1", "3 accent1", "minor lt1");
    let cases = [
        ("Width", line("38100", ""), usual(), json!(["shape", "@accent1", "204E84", 4.0])),
        ("Color", line("", &solid("accent2")), usual(), json!(["shape", "@accent1", "@accent2", 2.0])),
        ("No line", line("38100", "<a:noFill/>"), usual(), json!(["shape", "@accent1", null, 0.0])),
        ("No fill", "<a:noFill/>".into(), usual(), json!(["shape", "none", "204E84", 2.0])),
        ("Fill", solid("FFCC00"), usual(), json!(["shape", "FFCC00", "204E84", 2.0])),
        ("No effects", "<a:effectLst/>".into(), shadowed.clone(), json!(["shape", "@accent1", "204E84", 2.0])),
        // Nothing names a color for this line, and nothing a fill or a line for this text.
        ("Width alone", solid("accent1") + &line("25400", ""), String::new(), json!(["shape", "@accent1", null, 0.0])),
        ("Nothing", String::new(), String::new(), json!(["text", null, null, 0.0])),
    ];
    let shapes: String = cases.iter().enumerate().map(|(index, (name, properties, style, _))| shape(index as u32 + 2, name, &(at(index as i64) + properties), style, &plain("Text"))).collect();
    let deck = Deck::new().on(&slide_part(1), &(shapes + &shape(20, "Shadow", &at(9), &shadowed, &plain("Text"))));
    let document = deck.open();
    for (name, _, _, expected) in &cases { assert_eq!(look(element(&document, 1, name)), *expected, "{name}"); }
    assert_eq!((&element(&document, 1, "No effects")["visual"]["shadow"], &element(&document, 1, "Shadow")["visual"]["shadow"]["color"]), (&Value::Null, &json!("000000")));
    assert!(kept(&document, "unchanged") == deck.bytes());
}

/// ECMA-376 part 1, 20.1.4.1.17: the font of a style stands between the list style of the shape and the text styles of the master.
#[test]
fn the_font_of_a_style_reaches_a_text_that_states_none() {
    let font = |slot: &str| style("0 accent1", "1 accent1", "0 accent1", slot);
    let listed = shape(3, "Listed", &boxed([240, 60, 160, 90]), &font("minor accent2"), &plain("Text")).replace("<a:lstStyle/>", &format!("<a:lstStyle><a:lvl1pPr><a:defRPr>{}</a:defRPr></a:lvl1pPr></a:lstStyle>", solid("accent3")));
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Styled", &boxed([40, 60, 160, 90]), &font("major accent2"), &plain("Text")), listed,
        shape(4, "Stated", &boxed([440, 60, 160, 90]), &font("minor accent2"), &paragraph("", &solid("accent4"), "Text")),
        shape(5, "Default", &boxed([640, 60, 160, 90]), "", &plain("Text")),
    ].concat());
    let document = deck.open();
    assert_eq!(["Styled", "Listed", "Stated", "Default"].map(|id| ink(element(&document, 1, id)).clone()), ["@accent2", "@accent3", "@accent4", "@dk1"]);
    let family = |id: &str| { let element = element(&document, 1, id); let run = &element["format"]["paragraphs"][0]["runs"][0]["style"]["font_family"]; if run.is_null() { element["format"]["font_family"].clone() } else { run.clone() } };
    assert_eq!((family("Styled"), family("Listed")), (json!("@major"), json!("@minor")));
    assert!(kept(&document, "unchanged") == deck.bytes());
}

#[test]
fn connectors_pictures_and_groups_take_their_style_too() {
    let straight = |at: [i64; 4], rest: &str| frame(at) + &preset("line") + rest;
    let group = group(8, "Group", [600, 60, 400, 200], [600, 60, 400, 200], &solid("accent5"),
        &(shape(9, "Child", &boxed([620, 80, 150, 100]), &usual(), &plain("Text")) + &shape(10, "Filled", &(boxed([800, 80, 150, 100]) + "<a:grpFill/>"), "", &plain("Text"))));
    let deck = Deck::new().on(&slide_part(1), &[
        connector(2, "Styled", &straight([40, 60, 300, 100], ""), &style("1 accent2", "0 accent1", "0 accent1", "minor tx1")),
        connector(3, "Wide", &straight([40, 200, 300, 100], &line("38100", r#"<a:tailEnd type="triangle"/>"#)), &style("1 accent1 shade=50000", "0 accent1", "0 accent1", "minor tx1")),
        connector(4, "Stated", &straight([40, 340, 300, 100], &line("", &solid("accent4 lumMod=75000"))), &style("3 accent1", "0 accent1", "0 accent1", "minor tx1")),
        picture(5, "Photo", "", &boxed([40, 460, 200, 150]), &style("2 accent1", "1 accent1", "3 accent1", "minor lt1")), group,
    ].concat());
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    let stroke = |id: &str| { let connector = element(document, 1, id); (connector["color"].as_str().unwrap(), connector["stroke_width"].as_f64().unwrap(), connector["arrow"] == true) };
    assert_eq!([stroke("Styled"), stroke("Wide"), stroke("Stated")], [("@accent2", 1.0, false), ("204E84", 4.0, true), ("683878", 3.0, false)]);
    assert_eq!((look(element(document, 1, "Child")), look(element(document, 1, "Filled"))), (json!(["shape", "@accent1", "204E84", 2.0]), json!(["shape", "@accent5", null, 0.0])));
    // A picture of the model has effects, but no line around it.
    assert_eq!(element(document, 1, "Photo")["visual"]["shadow"]["blur"], 6.0);
    let warnings = named(&result["warnings"], "SHAPE_STYLE_APPROXIMATED");
    assert!(warnings.len() == 1 && warnings[0].contains("(borders and fills of pictures)"), "{warnings:?}");
    assert!(kept(document, "unchanged") == deck.bytes());
}

/// A text box or a rectangle is a text of the model where nothing but its text shows, and a shape with its text where it has a fill or a line.
#[test]
fn a_text_box_with_a_fill_or_a_line_is_a_shape() {
    let at = |index: i64| boxed([40 + 200 * (index % 6), 60 + 150 * (index / 6), 160, 90]);
    let edge = line("12700", &solid("accent2"));
    let deck = Deck::new().on(&slide_part(1), &[
        text_box(2, "Plain", &(at(0) + "<a:noFill/>"), &plain("Text")), text_box(3, "Filled", &(at(1) + &solid("accent1 lumMod=75000")), &plain("Text")), text_box(4, "Framed", &(at(2) + "<a:noFill/>" + &edge), &plain("Text")),
        shape(5, "Area", &(at(3) + &solid("accent1")), "", ""), shape(6, "Edged", &(at(4) + &solid("accent1") + &edge), "", ""), shape(7, "Outline", &(at(5) + "<a:noFill/>" + &edge), "", ""),
        placeholder(8, "Title", r#"type="title""#, &solid("accent1"), &plain("A title")),
    ].concat());
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    let expected = [
        ("Plain", json!(["text", null, null, 0.0])), ("Filled", json!(["shape", "235288", null, 0.0])), ("Framed", json!(["shape", "none", "@accent2", 12700.0 / 9525.0])),
        ("Area", json!(["rect", "@accent1", null, 0.0])), ("Edged", json!(["shape", "@accent1", "@accent2", 12700.0 / 9525.0])), ("Outline", json!(["shape", "none", "@accent2", 12700.0 / 9525.0])),
        // A placeholder follows its layout, and only a text can.
        ("Title", json!(["text", null, null, 0.0])),
    ];
    for (name, expected) in &expected { assert_eq!(look(element(document, 1, name)), *expected, "{name}"); }
    assert_eq!((&element(document, 1, "Filled")["preset"], &element(document, 1, "Filled")["text"]), (&json!("rect"), &json!("Text")));
    let warnings = named(&result["warnings"], "SHAPE_STYLE_APPROXIMATED");
    assert!(warnings.len() == 1 && warnings[0].contains("on 1 slide have") && warnings[0].contains("(fills and lines of placeholders)"), "{warnings:?}");
    assert!(kept(document, "unchanged") == deck.bytes());
}

// ---------------------------------------------------------------- backgrounds

/// Many icons have an object that shows nothing as their frame. Nothing of such a group was shown, because the rectangle of the model has a fill.
#[test]
fn an_object_that_shows_nothing_is_a_shape() {
    let nothing = |at: [i64; 4]| boxed(at) + "<a:noFill/><a:ln><a:noFill/></a:ln>";
    let icon = shape(3, "Frame", &nothing([200, 200, 100, 100]), "", "") + &shape(4, "Icon", &(frame([220, 220, 60, 60]) + &preset("ellipse") + &solid("accent2")), "", "");
    let deck = Deck::new().on(&slide_part(1), &(shape(2, "Alone", &boxed([600, 200, 100, 100]), "", "") + &group(5, "Group", [200, 200, 100, 100], [200, 200, 100, 100], "", &icon)));
    let document = deck.open();
    for id in ["Alone", "Frame"] { assert_eq!(look(element(&document, 1, id)), json!(["shape", "none", null, 0.0]), "{id}"); }
    assert_eq!(look(element(&document, 1, "Icon"))[1], "@accent2");
    assert!(kept(&document, "unchanged") == deck.bytes());
    let slide = &document["deck"]["slides"][0]["id"];
    kept(&edit(&document, json!([{"op":"set_surface","slide_id":slide,"ids":["Frame"],"surface":{"stroke":"@accent1","stroke_width":2}}, {"op":"set_frame","slide_id":slide,"id":"Alone","frame":{"x":700,"y":300,"width":200,"height":100}}])), "a line and another place");
}

fn reference(index: u32, paint: &str) -> String { format!(r#"<p:bg><p:bgRef idx="{index}">{}</p:bgRef></p:bg>"#, color(paint)) }
fn stated(fill: &str) -> String { format!("<p:bg><p:bgPr>{fill}<a:effectLst/></p:bgPr></p:bg>") }

/// ECMA-376 part 1, 19.3.1.3: a background by reference is a fill of the theme for backgrounds, with the color of the reference. The page has
/// one color in the model, so a gradient, a picture and a pattern have the nearest one and are named, and so is a color that lets something through.
#[test]
fn a_background_by_reference_is_the_one_of_the_theme() {
    let map = r#"bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2""#;
    let dark = Deck::new().replace(MASTER, map, r#"bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2""#)
        .on(&slide_part(1), &placeholder(2, "Title", r#"type="title""#, "", &plain("A title"))).page(&slide_part(2), &reference(1002, "bg2")).page(&layout_part(4), &reference(1, "accent1 lumMod=50000")).laid_out(3, 4);
    let result = open_result(&dark.bytes());
    let deck = &result["document"]["deck"];
    assert_eq!((&deck["design"]["masters"][0]["background"], &deck["slides"][0]["inherit_background"]), (&json!("@dk1"), &json!(true)));
    assert_eq!(ink(element(&result["document"], 1, "Title")), "@lt1");
    // 95% of the dark blue 1F2A44 in linear light, and the first fill of the theme on the layout of the third slide.
    assert_eq!((&deck["slides"][1]["background"], &layout(&result["document"], 4)["background"], &deck["slides"][2]["inherit_background"]), (&json!("474C5B"), &json!("18375B"), &json!(true)));
    assert!(named(&result["warnings"], "BACKGROUND_APPROXIMATED").is_empty(), "{}", result["warnings"]);
    assert!(kept(&result["document"], "unchanged") == dark.bytes());

    let halves = gradient(&[(0, "FF0000"), (100_000, "0000FF")], DOWN);
    let pattern = format!(r#"<a:pattFill prst="pct50"><a:fgClr>{}</a:fgClr><a:bgClr>{}</a:bgClr></a:pattFill>"#, color("000000"), color("FFFFFF"));
    let image = r#"<a:blipFill><a:blip r:embed="rIdShape2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#;
    let fading = gradient(&[(0, "FF0000 alpha=0"), (100_000, "FF0000")], DOWN);
    let veiled = gradient(&[(0, "FF0000 alpha=40000"), (100_000, "FF0000 alpha=40000")], DOWN);
    let unknown = gradient(&[(0, "FF0000"), (100_000, "nothing")], DOWN);
    let system = r#"<a:solidFill><a:sysClr val="btnFace"/></a:solidFill>"#;
    for (background, expected, name) in [
        (stated(&halves), "800080", "gradients"), (stated(&pattern), "808080", "patterns"), (stated(image), "757575", "pictures"), (reference(1003, "accent1"), "769ACA", "gradients"),
        (stated(&fading), "FF0000", "gradients"), (stated(&veiled), "FF0000", "transparent colors"), (stated(&unknown), "FF0000", "gradients"),
        (stated(&solid("FF0000 alpha=40000")), "FF0000", "transparent colors"), (reference(1001, "FF0000 alpha=40000"), "FF0000", "transparent colors"),
        (stated(system), "F0F0F0", "changed and system colors"), (stated(&solid("FF0000 gamma=1")), "FF0000", "changed and system colors"),
    ] {
        let result = open_result(&Deck::new().page(&slide_part(1), &background).bytes());
        assert_eq!(result["document"]["deck"]["slides"][0]["background"], expected, "{name}");
        let warnings = named(&result["warnings"], "BACKGROUND_APPROXIMATED");
        assert!(warnings.len() == 1 && warnings[0].contains(name) && warnings[0].contains("1 slide"), "{name}: {warnings:?}");
        assert_eq!(found(&result["document"], "BACKGROUND_APPROXIMATED").map(|messages| messages.len()), [1, 1]);
    }
    // A gradient between two equal colors that let nothing through is one plain color.
    let even = open_result(&Deck::new().page(&slide_part(1), &stated(&gradient(&[(0, "FF0000"), (100_000, "FF0000 alpha=100000")], DOWN))).bytes());
    assert_eq!((&even["document"]["deck"]["slides"][0]["background"], named(&even["warnings"], "BACKGROUND_APPROXIMATED")), (&json!("FF0000"), Vec::<String>::new()));
}

/// The last value of a color of the system is optional (ECMA-376 part 1, 20.1.2.3.33). A theme that names one without it does not keep the
/// presentation closed: the color is drawn nearly, one warning for each theme says so, and the file keeps the name.
#[test]
fn a_system_color_without_its_value_is_shown_nearly() {
    let system = r#"<a:sysClr val="btnFace"/>"#;
    let slot = |name: &str, color: &str| format!("<a:{name}>{color}</a:{name}>");
    let named_so = |deck: Deck, path: &str, before: &str| deck.replace(path, &slot("accent1", &color(before)), &slot("accent1", system)).replace(path, &slot("accent6", &color("C0392B")), &slot("accent6", r#"<a:sysClr val="highlight"/>"#));
    let shapes = shape(2, "Panel", &(boxed([100, 100, 200, 100]) + &solid("accent1")), "", "") + &shape(3, "Button", &(boxed([400, 100, 200, 100]) + r#"<a:solidFill><a:sysClr val="highlight"/></a:solidFill>"#), "", "");
    let deck = named_so(Deck::new(), THEME, "2F6DB5").on(&slide_part(1), &shapes);
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    let colors = &document["deck"]["design"]["theme"]["colors"];
    assert_eq!((&colors["accent1"], &colors["accent6"], look(element(document, 1, "Panel"))[1].as_str(), look(element(document, 1, "Button"))[1].as_str()), (&json!("F0F0F0"), &json!("0078D7"), Some("@accent1"), Some("0078D7")));
    let warnings = named(&result["warnings"], "THEME_COLORS_APPROXIMATED");
    assert!(warnings.len() == 1 && warnings[0].contains(THEME) && warnings[0].contains("(accent1 is btnFace, accent6 is highlight)"), "{warnings:?}");
    let warnings = named(&result["warnings"], "SHAPE_STYLE_APPROXIMATED");
    assert!(warnings.len() == 1 && warnings[0].contains("on 1 slide have") && warnings[0].contains("changed and system colors"), "{warnings:?}");
    assert!(kept(document, "unchanged") == deck.bytes());

    // Another color of the theme leaves the names as they are, and a new value takes the place of one.
    let theme = |document: &Value| Package::open(saved(document)).unwrap().text(THEME).unwrap().to_owned();
    let other = theme(&transaction(document, json!([{"op":"replace","path":"/deck/design/theme/colors/accent2","value":"123456"}]))["document"]);
    assert!(other.contains(&slot("accent1", system)) && other.contains(r#"<a:sysClr val="highlight"/>"#) && other.contains("123456"), "{other}");
    let new = theme(&transaction(document, json!([{"op":"replace","path":"/deck/design/theme/colors/accent1","value":"123456"}]))["document"]);
    assert!(!new.contains(system) && new.contains(r#"<a:sysClr val="highlight"/>"#) && new.contains("123456"), "{new}");

    // Each theme is named once. With the last values nothing is only near.
    let both = named_so(deck, OTHER_THEME, "C2410C");
    assert_eq!(named(&open_result(&both.bytes())["warnings"], "THEME_COLORS_APPROXIMATED").len(), 2);
    let exact = both.with(THEME, |xml| xml.replace(r#"val="btnFace""#, r#"val="btnFace" lastClr="ECE9D8""#).replace(r#"val="highlight""#, r#"val="highlight" lastClr="316AC5""#));
    let result = open_result(&exact.bytes());
    assert_eq!(result["document"]["deck"]["design"]["theme"]["colors"]["accent1"], "ECE9D8");
    let warnings = named(&result["warnings"], "THEME_COLORS_APPROXIMATED");
    assert!(warnings.len() == 1 && warnings[0].contains(OTHER_THEME), "{warnings:?}");
}

/// The paper and the ink are colors of the system as well: a contrast theme of Windows changes both. White and black stand for them when a file has
/// only their names, and the warnings say so wherever one of them is drawn.
#[test]
fn the_paper_and_the_ink_of_the_system_are_shown_nearly_too() {
    let (paper, ink) = (r#"<a:sysClr val="window"/>"#, r#"<a:sysClr val="windowText"/>"#);
    let slot = |name: &str, color: &str| format!("<a:{name}>{color}</a:{name}>");
    let words = paragraph("", &format!("<a:solidFill>{ink}</a:solidFill>"), "Synthetic");
    let shapes = shape(2, "Panel", &(boxed([100, 100, 200, 100]) + &format!("<a:solidFill>{paper}</a:solidFill>")), "", "") + &shape(3, "Words", &boxed([400, 100, 200, 100]), "", &words);
    let page = format!("<p:bg><p:bgPr><a:solidFill>{ink}</a:solidFill><a:effectLst/></p:bgPr></p:bg>");
    let deck = Deck::new().replace(THEME, &slot("accent1", &color("2F6DB5")), &slot("accent1", ink)).replace(THEME, &slot("accent6", &color("C0392B")), &slot("accent6", paper)).page(&slide_part(1), &page).on(&slide_part(1), &shapes);
    let codes = ["THEME_COLORS_APPROXIMATED", "SHAPE_STYLE_APPROXIMATED", "BACKGROUND_APPROXIMATED", "TEXT_STYLE_APPROXIMATED"];
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    let colors = &document["deck"]["design"]["theme"]["colors"];
    assert_eq!((&colors["accent1"], &colors["accent6"], look(element(document, 1, "Panel"))[1].as_str(), &document["deck"]["slides"][0]["background"]), (&json!("000000"), &json!("FFFFFF"), Some("FFFFFF"), &json!("000000")));
    for code in codes { assert_eq!(named(&result["warnings"], code).len(), 1, "{code}: {}", result["warnings"]); }
    let warnings = named(&result["warnings"], "THEME_COLORS_APPROXIMATED");
    assert!(warnings[0].contains("(accent1 is windowText, accent6 is window)"), "{warnings:?}");
    assert!(kept(document, "unchanged") == deck.bytes());

    // With the values that they had, as PowerPoint writes them, nothing is only near.
    let known = |xml: String| xml.replace(r#"val="window""#, r#"val="window" lastClr="FFFFFF""#).replace(r#"val="windowText""#, r#"val="windowText" lastClr="000000""#);
    let result = open_result(&deck.with(THEME, known).with(&slide_part(1), known).bytes());
    for code in codes { assert!(named(&result["warnings"], code).is_empty(), "{code}: {}", result["warnings"]); }
    assert_eq!(result["document"]["deck"]["slides"][0]["background"], "000000");
}

/// A layout can give the slides on it other colors of the theme (`a:themeOverride`). The theme has nothing to say of one that is known only nearly, so
/// every slide says it that takes the color for a shape, a text or its background.
#[test]
fn what_takes_a_color_that_a_layout_overrides_says_that_it_is_only_near() {
    let shapes = shape(2, "Panel", &(boxed([100, 100, 200, 100]) + &solid("accent1")), "", "") + &shape(3, "Words", &boxed([400, 100, 200, 100]), "", &paragraph("", &solid("accent1"), "Synthetic"));
    let page = format!("<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>", solid("accent1"));
    let codes = ["SHAPE_STYLE_APPROXIMATED", "BACKGROUND_APPROXIMATED", "TEXT_STYLE_APPROXIMATED"];
    for (own, shown, count) in [(r#"<a:sysClr val="btnFace"/>"#, "F0F0F0", 1), (r#"<a:sysClr val="btnFace" lastClr="112233"/>"#, "112233", 0), (r#"<a:srgbClr val="112233"/>"#, "112233", 0)] {
        const OVERRIDE: &str = "ppt/theme/themeOverride1.xml";
        let mut deck = Deck::new().page(&slide_part(1), &page).on(&slide_part(1), &shapes)
            .replace("ppt/slideLayouts/_rels/slideLayout1.xml.rels", "</Relationships>", r#"<Relationship Id="rIdOverride" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/themeOverride" Target="../theme/themeOverride1.xml"/></Relationships>"#)
            .replace("[Content_Types].xml", "</Types>", &format!(r#"<Override PartName="/{OVERRIDE}" ContentType="application/vnd.openxmlformats-officedocument.themeOverride+xml"/></Types>"#));
        let colors: String = COLORS.iter().map(|(name, value)| format!("<a:{name}>{}</a:{name}>", if *name == "accent1" { own.to_owned() } else { color(value) })).collect();
        deck.0.insert(OVERRIDE.into(), format!(r#"<a:themeOverride xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:clrScheme name="Other">{colors}</a:clrScheme></a:themeOverride>"#));
        let result = open_result(&deck.bytes());
        let document = &result["document"];
        assert_eq!((look(element(document, 1, "Panel"))[1].as_str(), ink(element(document, 1, "Words")).as_str(), document["deck"]["slides"][0]["background"].as_str()), (Some(shown), Some(shown), Some(shown)), "{own}");
        for code in codes { assert_eq!(named(&result["warnings"], code).len(), count, "{own}, {code}: {}", result["warnings"]); }
        assert!(named(&result["warnings"], "THEME_COLORS_APPROXIMATED").is_empty(), "{own}: {}", result["warnings"]);
        assert!(kept(document, "unchanged") == deck.bytes(), "{own}");
    }
}

/// A theme can change a color that it names, as a shape can (ECMA-376 part 1, 20.1.2.3). The color is what comes out of that, and a new one takes the place
/// of all of it: what was changed of the old color would change the new one too. The deck does not say how opaque a color of the theme is, so that stays.
#[test]
fn a_changed_color_of_a_theme_is_shown_as_it_is_and_replaced_with_its_changes() {
    let slot = |name: &str, color: &str| format!("<a:{name}>{color}</a:{name}>");
    let shapes = shape(2, "Panel", &(boxed([100, 100, 200, 100]) + &solid("accent1")), "", "") + &shape(3, "Shade", &(boxed([400, 100, 200, 100]) + &solid("accent1 lumMod=50000")), "", "");
    let theme = |document: &Value| Package::open(saved(document)).unwrap().text(THEME).unwrap().to_owned();
    let clear = "(accent1 is not opaque)";
    for (stated, shown, shade, said, still) in [
        (color("FF0000 lumMod=50000"), "800000", "400000", None, None), (color("FF0000 shade=50000"), "BC0000", "5E0000", None, None), (color("FF0000 lumMod=100000"), "FF0000", "800000", None, None),
        (r#"<a:sysClr val="btnFace" lastClr="FF0000"><a:lumMod val="50000"/></a:sysClr>"#.into(), "800000", "400000", None, None),
        (color("FF0000 gamma=1"), "FF0000", "800000", Some("(accent1 has a change that AISlide does not know)"), None),
        (color("FF0000 alpha=40000"), "FF0000", "800000", Some(clear), Some(clear)), (color("FF0000 alpha=40000 lumMod=50000"), "800000", "400000", Some(clear), Some(clear)),
        (r#"<a:sysClr val="window" lastClr="FFFFFF"><a:alpha val="40000"/></a:sysClr>"#.into(), "FFFFFF", "808080", Some(clear), Some(clear)),
    ] {
        let deck = Deck::new().replace(THEME, &slot("accent1", &color("2F6DB5")), &slot("accent1", &stated)).on(&slide_part(1), &shapes);
        let result = open_result(&deck.bytes());
        let document = &result["document"];
        assert_eq!((&document["deck"]["design"]["theme"]["colors"]["accent1"], look(element(document, 1, "Panel"))[1].as_str(), look(element(document, 1, "Shade"))[1].as_str()), (&json!(shown), Some("@accent1"), Some(shade)), "{stated}");
        let warnings = named(&result["warnings"], "THEME_COLORS_APPROXIMATED");
        assert!(warnings.len() == usize::from(said.is_some()) && warnings.iter().all(|warning| warning.contains(THEME) && warning.contains(said.unwrap()) && !warning.contains("system")), "{stated}: {warnings:?}");
        assert!(kept(document, "unchanged") == deck.bytes(), "{stated}");

        // Another color of the theme leaves this one as the file states it.
        let recolored = |name: &str| transaction(document, json!([{"op":"replace","path":format!("/deck/design/theme/colors/{name}"),"value":"123456"}]))["document"].clone();
        let other = theme(&recolored("accent2"));
        assert!(other.contains(&slot("accent1", &stated)) && other.contains("123456"), "{stated}: {other}");
        let new = recolored("accent1");
        let xml = theme(&new);
        let own = xml.split_once("<a:accent1>").unwrap().1.split_once("</a:accent1>").unwrap().0;
        let end = if still.is_some() { r#"val="123456"><a:alpha val="40000"/></a:srgbClr>"# } else { r#"val="123456"/>"# };
        assert!(own.starts_with("<a:srgbClr ") && own.ends_with(end), "{stated}: {own}");
        let again = open_result(&saved(&new));
        assert_eq!(again["document"]["deck"]["design"]["theme"]["colors"]["accent1"], "123456", "{stated}");
        let warnings = named(&again["warnings"], "THEME_COLORS_APPROXIMATED");
        assert!(warnings.len() == usize::from(still.is_some()) && warnings.iter().all(|warning| warning.contains(still.unwrap())), "{stated}: {warnings:?}");
    }
}

/// Only a new background replaces the one of the file.
#[test]
fn a_new_background_replaces_the_reference() {
    let deck = Deck::new().page(&slide_part(1), &reference(1003, "accent1")).on(&slide_part(1), &shape(2, "Box", &(boxed([40, 40, 200, 100]) + &solid("accent1")), "", ""));
    let document = deck.open();
    assert_eq!(document["deck"]["slides"][0]["background"], "769ACA");
    let id = &document["deck"]["slides"][0]["id"];
    let bytes = kept(&edit(&document, json!([{"op":"set_surface","slide_id":id,"ids":["Box"],"surface":{"fill":"@accent2"}}])), "another edit");
    assert!(Package::open(bytes).unwrap().text(&slide_part(1)).unwrap().contains(&reference(1003, "accent1")));
    let bytes = kept(&edit(&document, json!([{"op":"set_slide_background","slide_id":id,"color":"@accent2"}])), "a new background");
    let package = Package::open(bytes.clone()).unwrap();
    let xml = package.text(&slide_part(1)).unwrap();
    assert!(!xml.contains("bgRef") && xml.contains(r#"<p:bgPr><a:solidFill><a:schemeClr val="accent2"/></a:solidFill><a:effectLst/></p:bgPr>"#), "{xml}");
    assert_eq!(changed(&deck.bytes(), &bytes), [slide_part(1)]);
    // The background of the master is one of its own as well.
    let bytes = kept(&transaction(&document, json!([{"op":"replace","path":"/deck/design/masters/0/background","value":"F0F0F0"}]))["document"], "the background of the master");
    assert_eq!(changed(&deck.bytes(), &bytes), [MASTER]);
}

// ---------------------------------------------------------------- placeholders, dates, footers and numbers

/// A text, a picture, a date and a number keep the place and the size that they had from their layout or its master where another one gives
/// them others, or none. The file did not have to state them before.
#[test]
fn what_a_layout_or_a_master_gave_stays_where_another_one_does_not_give_it() {
    const SECOND: &str = "ppt/slideMasters/slideMaster2.xml";
    let level = |size: u32, alignment: &str| format!(r#"<a:lvl1pPr algn="{alignment}"><a:defRPr sz="{size}">{}<a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr>"#, solid("tx1"));
    let title = |place: &str| placeholder(2, "Title", r#"type="title""#, place, &plain("Click to edit"));
    let deck = Deck::new().laid_out(1, 2)
        .with(SECOND, |xml| between(&xml, "<p:txStyles>", "</p:txStyles>", &format!("<p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle>", level(2400, "r"), level(1400, "ctr"), level(1000, "ctr"))))
        .on(SECOND, &(title(&boxed([200, 60, 900, 90])) + &placeholder(3, "Date", r#"type="dt" idx="2""#, &boxed([900, 20, 300, 30]), &plain("5 May 2026"))))
        .on(&layout_part(5), &title(""))
        .on(&slide_part(1), &[
            placeholder(2, "Title", r#"type="title""#, "", &paragraph(r#" sz="2000""#, "", "A title")), footers(4, "A footer", "1"), text_box(7, "Note", &boxed([40, 200, 300, 60]), &plain("A note")),
            picture(3, "Photo", "", "", "").replace("<p:nvPr/>", r#"<p:nvPr><p:ph type="pic" idx="13"/></p:nvPr>"#),
        ].concat())
        .on(&slide_part(2), &(placeholder(2, "Title", r#"type="title""#, "", &plain("A title")) + &placeholder(3, "Content", r#"idx="1""#, "", &(plain("A text") + &plain("Another one")))));
    let document = deck.open();
    let sizes = |document: &Value, slide: usize, ids: &[&str]| ids.iter().map(|id| { let element = element(document, slide, id); (place(element), paragraphs(element)[0]["runs"][0]["style"]["font_size"].as_f64().map(f64::round), paragraphs(element)[0]["alignment"].clone()) }).collect::<Vec<_>>();
    let all = ["Title", "Date Placeholder", "Footer Placeholder", "Slide Number Placeholder", "Note"];
    let before = sizes(&document, 1, &all);
    assert_eq!(before.iter().map(|(place, size, _)| (*place, size.unwrap())).collect::<Vec<_>>(), [(pixels(TITLE), 27.0), (pixels(DATE), 24.0), (pixels(FOOTER), 24.0), (pixels(NUMBER), 24.0), (pixels([40, 200, 300, 60]), 24.0)]);
    let photo = |document: &Value| place(element(document, 1, "Photo"));
    assert_eq!(photo(&document), [800.0, 200.0, 300.0, 220.0]);

    // The third layout has no place for anything. The one of the other master has one for the title, which goes there.
    let on = |target: usize| with_deck(&document, json!({"op":"assign_layout","slide_id":document["deck"]["slides"][0]["id"],"layout_id":layout(&document, target)["id"]}))["document"].clone();
    let bare = on(3);
    assert_eq!((sizes(&bare, 1, &all), photo(&bare)), (before.clone(), photo(&document)));
    kept(&bare, "a slide on a layout without places");
    let other = on(5);
    assert_eq!((sizes(&other, 1, &all[1..]), photo(&other)), (before[1..].to_vec(), photo(&document)));
    assert_eq!((place(element(&other, 1, "Title")), &sizes(&other, 1, &["Title"])[0].1), ([200.0, 60.0, 900.0, 90.0], &before[0].1));
    let bytes = kept(&other, "a slide on a layout of another master");
    assert!(xml_of(&bytes, &slide_part(1), "Slide Number Placeholder").contains(r#"<a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-US" sz="1800""#));

    // The layouts themselves under the other master, with the slides that follow them: what a text leaves open comes from there, and a place that
    // the other master does not give stays.
    let moved = |place: [i64; 4], size: f64, alignment: &str| (pixels(place), Some(size), json!(alignment));
    let of_the_other = [200, 60, 900, 90];
    let first = [moved(of_the_other, 27.0, "right"), moved([900, 20, 300, 30], 13.0, "center"), moved(FOOTER, 13.0, "center"), moved(NUMBER, 13.0, "center"), before[4].clone()].to_vec();
    let second = [moved(of_the_other, 32.0, "right"), moved(BODY, 19.0, "center")].to_vec();
    for (number, expected) in [(1, (before.clone(), second)), (2, (first, sizes(&document, 2, &["Title", "Content"])))] {
        let at = document["deck"]["design"]["layouts"].as_array().unwrap().iter().position(|entry| entry["id"] == layout(&document, number)["id"]).unwrap();
        let result = transaction(&document, json!([{"op":"replace","path":format!("/deck/design/layouts/{at}/master_id"),"value":layout(&document, 5)["master_id"]}]));
        let under = &result["document"];
        assert_eq!((sizes(under, 1, &all), sizes(under, 2, &["Title", "Content"])), expected, "layout {number}");
        assert_eq!(photo(under), photo(&document));
        kept(under, "a layout under another master");
        assert!(saved(&transaction(under, result["receipt"]["inverse"].clone())["document"]) == deck.bytes());
    }
}

/// A placeholder of a slide has the one of its number on the layout for a parent, or else the only one of its kind, and that has the one of its
/// kind on the master. The date, the footer and the number of a slide have a place of their own on the master alone.
#[test]
fn a_placeholder_takes_its_place_and_its_look_from_its_parents() {
    let small = format!(r#"<a:lstStyle><a:lvl1pPr algn="r"><a:defRPr sz="1200">{}</a:defRPr></a:lvl1pPr></a:lstStyle>"#, solid("tx1 tint=75000"));
    let two = placeholder(2, "Title", r#"type="ctrTitle""#, &boxed([96, 40, 1088, 90]), &plain("Click to edit")) + &placeholder(3, "Left", r#"type="body" idx="21""#, &boxed([96, 192, 500, 300]), &plain("Click to edit"))
        + &placeholder(4, "Right", r#"type="body" idx="22""#, &boxed([684, 192, 500, 300]), &plain("Click to edit")) + &placeholder(5, "Picture", r#"type="pic" idx="23""#, &boxed([96, 510, 200, 120]), "") + &footers(6, "", "‹#›");
    let deck = Deck::new().with(MASTER, |xml| { let (before, after) = xml.split_once(r#"name="Date Placeholder""#).unwrap(); format!(r#"{before}name="Date Placeholder"{}"#, after.replacen("<a:lstStyle/>", &small, 1)) })
        .on(&layout_part(4), &two).laid_out(2, 4)
        .on(&slide_part(1), &(placeholder(2, "Title", r#"type="title""#, "", &plain("A title")) + &placeholder(3, "Content", r#"idx="1""#, "", &plain("A text")) + &footers(4, "A footer", "1")))
        .on(&slide_part(2), &(placeholder(2, "Title", r#"type="title""#, "", &plain("A title")) + &placeholder(3, "Second", r#"type="body" idx="22""#, "", &plain("A text")) + &placeholder(4, "Unknown", r#"type="body" idx="99""#, "", &plain("A text"))
            + &placeholder(5, "Date", r#"type="dt" idx="77""#, "", &plain("5 May 2026"))))
        .on(&slide_part(3), "");
    let pictured = deck.clone().with("ppt/slides/_rels/slide2.xml.rels", |xml| xml.replace("</Relationships>", r#"<Relationship Id="rIdShape2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#))
        .with(&slide_part(2), |xml| xml.replace("</p:spTree>", &(picture(9, "Photo", "", "", "").replace("<p:nvPr/>", r#"<p:nvPr><p:ph type="pic" idx="23"/></p:nvPr>"#) + "</p:spTree>")));
    let document = pictured.open();
    for (id, expected) in [("Title", TITLE), ("Content", BODY), ("Date Placeholder", DATE), ("Footer Placeholder", FOOTER), ("Slide Number Placeholder", NUMBER)] { assert_eq!(place(element(&document, 1, id)), pixels(expected), "{id}"); }
    for (id, expected) in [("Title", [96, 40, 1088, 90]), ("Second", [684, 192, 500, 300]), ("Unknown", BODY), ("Date", DATE), ("Photo", [96, 510, 200, 120])] { assert_eq!(place(element(&document, 2, id)), pixels(expected), "{id}"); }
    let date = element(&document, 1, "Date Placeholder");
    assert_eq!((date["font_size"].as_f64().unwrap(), ink(date), &date["format"]["alignment"]), (16.0, &json!("898989"), &json!("right")));
    let words = |id: &str| element(&document, 1, id)["text"].as_str().unwrap().to_owned();
    assert_eq!([words("Date Placeholder"), words("Footer Placeholder"), words("Slide Number Placeholder")], ["5 May 2026", "A footer", "1"]);
    assert!(kept(&document, "unchanged") == pictured.bytes());
    // What is turned leaves its layout, and states its place then.
    let turn = |slide: usize, at: usize| [json!({"op":"add","path":format!("/deck/slides/{slide}/elements/{at}/visual"),"value":{"rotation":10}})];
    let turned = transaction(&document, json!([[json!({"op":"add","path":"/deck/slides/0/elements/0/format/inherit_layout","value":false})], turn(0, 0), turn(1, 4)].concat()))["document"].clone();
    let bytes = kept(&turned, "a turned title and a turned picture");
    for (slide, id, at) in [(1, "Title", TITLE), (2, "Photo", [96, 510, 200, 120])] { assert!(xml_of(&bytes, &slide_part(slide), id).contains(&frame(at).replacen("<a:xfrm>", r#"<a:xfrm rot="600000">"#, 1)), "{id}"); }

    // A flip of the place does not mirror the text: from side to side it does not show, and from top to bottom it turns the text.
    for (attributes, expected) in [(r#"flipH="1""#, Value::Null), (r#"flipV="1""#, json!({"rotation":180.0})), (r#"rot="10800000" flipV="1""#, Value::Null), (r#"rot="10800000" flipH="1""#, json!({"rotation":180.0}))] {
        let flipped = boxed([96, 40, 1088, 90]).replacen("<a:xfrm>", &format!("<a:xfrm {attributes}>"), 1);
        let deck = Deck::new().on(&layout_part(1), &placeholder(2, "Title", r#"type="title""#, &flipped, &plain("Click to edit"))).on(&slide_part(1), &placeholder(2, "Title", r#"type="title""#, "", &plain("A title")));
        let document = deck.open();
        assert_eq!(element(&document, 1, "Title")["visual"], expected, "{attributes}");
        assert!(kept(&document, attributes) == deck.bytes());
        kept(&edit(&document, json!([{"op":"set_frame","slide_id":document["deck"]["slides"][0]["id"],"id":"Title","frame":{"x":100,"y":60,"width":800,"height":90}}])), attributes);
    }
}

/// What a slide shows of a date, a footer and a number, by the words of each.
fn foot(document: &Value, slide: usize) -> Vec<String> {
    document["deck"]["slides"][slide - 1]["elements"].as_array().unwrap().iter().filter(|element| ["date", "footer", "slide_number"].contains(&element["format"]["placeholder"]["kind"].as_str().unwrap_or(""))).map(|element| element["text"].as_str().unwrap().to_owned()).collect()
}

/// A slide of PowerPoint has the date, the footer and the number that its author switched on for it. A new one has those of the slide before it,
/// at the start those of the slide behind it, and every number is that of its slide.
#[test]
fn a_new_slide_shows_the_date_the_footer_and_the_number_of_its_neighbour() {
    let deck = Deck::new().on(&slide_part(2), &(placeholder(2, "Title", r#"type="title""#, "", &plain("A title")) + &footers(3, "A footer", "2"))).on(&slide_part(3), &placeholder(2, "Slide Number Placeholder", r#"type="sldNum" sz="quarter" idx="12""#, "", &number("3")));
    let document = deck.open();
    assert_eq!([1, 2, 3].map(|slide| foot(&document, slide)), [vec![], vec!["5 May 2026".to_owned(), "A footer".into(), "2".into()], vec!["3".into()]]);
    let ids: Vec<_> = document["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["id"].clone()).collect();
    let content = layout(&document, 1)["id"].clone();
    let all = |page: &str| vec!["5 May 2026".to_owned(), "A footer".into(), page.into()];

    let after = slides(&document, json!([{"op":"insert","id":"new","after":ids[1],"title":"New","layout_id":content}]));
    assert_eq!([1, 2, 3, 4].map(|slide| foot(&after, slide)), [vec![], all("2"), all("3"), vec!["4".to_owned()]]);
    assert_eq!(place(&after["deck"]["slides"][2]["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "slide_number").unwrap().clone()), pixels(NUMBER));
    let bytes = kept(&after, "a slide after one with a footer");
    assert_eq!([1, 2, 3, 4].map(|slide| foot(&opened(&bytes), slide)), [vec![], all("2"), all("3"), vec!["4".to_owned()]]);
    let none = slides(&document, json!([{"op":"insert","id":"new","after":ids[0],"title":"New","layout_id":content}]));
    assert_eq!([1, 2, 3, 4].map(|slide| foot(&none, slide)), [vec![], vec![], all("3"), vec!["4".to_owned()]]);
    kept(&none, "a slide after one without a footer");
    let first = slides(&document, json!([{"op":"move","slide_id":ids[1],"index":0},{"op":"insert","id":"new","title":"New","layout_id":content},{"op":"move","slide_id":"new","index":0}]));
    kept(&first, "a slide at the start");
    let front = slides(&slides(&document, json!([{"op":"move","slide_id":ids[1],"index":0}])), json!([{"op":"remove","slide_id":ids[0]}]));
    assert_eq!([1, 2].map(|slide| foot(&front, slide)), [all("1"), vec!["2".to_owned()]]);
    kept(&front, "a moved and a removed slide");
    // A number goes on counting where it has a place and insets of its own.
    let number = json!([{"op":"set_frame","slide_id":ids[1],"id":"Slide Number Placeholder","frame":{"x":40,"y":40,"width":200,"height":40}},{"op":"set_text_padding","slide_id":ids[1],"ids":["Slide Number Placeholder"],"padding":null}]);
    let front = slides(&edit(&document, number), json!([{"op":"move","slide_id":ids[1],"index":0}]));
    assert_eq!((foot(&front, 1), place(element(&front, 1, "Slide Number Placeholder"))), (all("1"), [40.0, 40.0, 200.0, 40.0]));
    kept(&front, "a moved number on a moved slide");
    // The deck gets a number on every slide by one edit. A typed one stands in the way until it is removed.
    let switch = |document: &Value| execute_request(json!({"op":"set_design_field","deck":document["deck"],"field":{"master_id":layout(document, 1)["master_id"],"kind":"slide_number","reference_date":"2026-12-23"}})).map_err(|error| error.to_string());
    let numbered = transaction(&document, json!([{"op":"replace","path":"/deck","value":switch(&document).unwrap()}]))["document"].clone();
    assert_eq!([1, 2, 3].map(|slide| foot(&numbered, slide)), [vec!["1".to_owned()], all("2"), vec!["3".to_owned()]]);
    kept(&numbered, "a number on every slide");
    let typed = deck.clone().on(&slide_part(3), &placeholder(2, "Slide Number Placeholder", r#"type="sldNum" sz="quarter" idx="12""#, "", &plain("3"))).open();
    let error = switch(&typed).unwrap_err();
    assert!(error.contains("Slide Number Placeholder") && error.contains("typed text"), "{error}");
    let cleared = edit(&typed, json!([{"op":"remove_elements","slide_id":ids[2],"ids":["Slide Number Placeholder"]}]));
    let numbered = transaction(&cleared, json!([{"op":"replace","path":"/deck","value":switch(&cleared).unwrap()}]))["document"].clone();
    assert_eq!([1, 2, 3].map(|slide| foot(&numbered, slide)), [vec!["1".to_owned()], all("2"), vec!["3".to_owned()]]);
    kept(&numbered, "a field in the place of a typed number");
    // An edit of something else gives no slide a footer.
    let titled = edit(&document, json!([{"op":"set_slide_background","slide_id":ids[0],"color":"@accent1"}]));
    assert_eq!([1, 2, 3].map(|slide| foot(&titled, slide)), [vec![], all("2"), vec!["3".to_owned()]]);
}

/// Somebody has pressed Enter behind a date or a number. The empty line has nothing in the file but the end of its paragraph, and no edit fails for it,
/// on whichever page it stands.
#[test]
fn an_empty_line_beside_a_date_or_a_number_leaves_a_deck_open_to_edits() {
    let empty = r#"<a:p><a:endParaRPr lang="en-US"/></a:p>"#;
    let own = |lines: &str| placeholder(2, "Title", r#"type="title""#, "", &plain("A title")) + &placeholder(3, "Content", r#"idx="1""#, "", lines);
    let numbered = |page: &str| placeholder(4, "Slide Number Placeholder", r#"type="sldNum" sz="quarter" idx="12""#, "", &(number(page) + empty));
    let dated = format!("{}{empty}{}", plain("Status on ").replace("</a:p>", &format!("{}</a:p>", today(""))), plain("All well"));
    for (name, deck) in [
        ("a slide", Deck::new().on(&slide_part(1), &(own(&dated) + &numbered("1")))),
        ("a layout", Deck::new().on(&slide_part(1), &own(&plain("A text"))).with(&layout_part(1), |xml| xml.replacen(&number("‹#›"), &(number("‹#›") + empty), 1))),
        ("a master", Deck::new().on(&slide_part(1), &own(&plain("A text"))).with(MASTER, |xml| xml.replacen(&number("‹#›"), &(number("‹#›") + empty), 1))),
    ] {
        let document = deck.open();
        assert!(kept(&document, name) == deck.bytes(), "{name}");
        let slide = &document["deck"]["slides"][0]["id"];
        let moved = edit(&document, json!([{"op":"set_frame","slide_id":slide,"id":"Title","frame":{"x":100,"y":60,"width":800,"height":90}}]));
        assert_eq!(changed(&deck.bytes(), &kept(&moved, name)), [slide_part(1)], "{name}");
        // The number counts on where its slide moves, and the empty line stays.
        let last = slides(&document, json!([{"op":"move","slide_id":slide,"index":2}]));
        let bytes = kept(&last, name);
        if name == "a slide" {
            assert_eq!(foot(&last, 3), ["3\n"]);
            assert!(xml_of(&bytes, &slide_part(1), "Slide Number Placeholder").contains(&written(&(number("3") + empty))), "{}", xml_of(&bytes, &slide_part(1), "Slide Number Placeholder"));
            let bold = edit(&document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Content"],"style":{"bold":true}}]));
            kept(&bold, "a bold text with a date and an empty line");
        }
    }
}

/// The date of today as a field with these properties of its own.
fn today(attributes: &str) -> String { format!(r#"<a:fld id="{{5BCAD085-E8A6-8845-BD4E-CB4CCA059FC4}}" type="datetime1"><a:rPr lang="en-US"{attributes}/><a:t>5/5/2026</a:t></a:fld>"#) }

/// A name and behind a line break the date, as they stand under the title of a talk: one paragraph, whose words and whose date have a look of their own. Both
/// keep it in every edit, whether it is one of the text or of what the text takes its look from.
#[test]
fn a_date_behind_a_line_break_keeps_its_look_and_that_of_the_words() {
    let words = format!(r#"<a:p><a:r><a:rPr lang="en-US" sz="2000">{}</a:rPr><a:t>A. Person</a:t></a:r><a:br><a:rPr lang="en-US"/></a:br>{}</a:p>"#, solid("accent2"), today(r#" b="1""#));
    let title = placeholder(2, "Title", r#"type="title""#, "", &plain("A title"));
    let look = |element: &Value| paragraphs(element).iter().map(|line| { let run = &line["runs"][0]; json!([line["continued"] == true, run["text"], run["field"]["kind"], run["style"]["font_size"], run["style"]["color"], run["style"]["bold"]]) }).collect::<Vec<_>>();
    for (name, text) in [("a placeholder", placeholder(3, "Content", r#"idx="1""#, "", &words)), ("a text box", text_box(3, "Content", &boxed([100, 300, 400, 80]), &words))] {
        let deck = Deck::new().on(&slide_part(1), &(title.clone() + &text));
        let (document, bytes) = (deck.open(), deck.bytes());
        let (slide, content) = (&document["deck"]["slides"][0]["id"], element(&document, 1, "Content"));
        let own = content["font_size"].as_f64().unwrap();
        assert_eq!(look(content), [json!([false, "A. Person", null, 2000.0 / 75.0, "@accent2", false]), json!([true, "5/5/2026", "datetime1", own, "@dk1", true])], "{name}");
        assert!(kept(&document, name) == bytes, "{name}");
        let xml = |bytes: &[u8]| { let xml = xml_of(bytes, &slide_part(1), "Content"); xml[xml.find("<a:p>").unwrap()..].to_owned() };
        let red = kept(&edit(&document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Content"],"style":{"color":"FF0000"}}])), "another color");
        assert_eq!(xml(&red), xml(&bytes).replace(&written(&solid("accent2")), &written(&solid("FF0000"))).replace(r#"b="1"/>"#, &format!(r#"b="1">{}</a:rPr>"#, written(&solid("FF0000")))), "{name}");
        // Its layout and its master get other looks, and the words and the date have none of them.
        let other = with_deck(&document, json!({"op":"assign_layout","slide_id":slide,"layout_id":layout(&document, 2)["id"]}))["document"].clone();
        assert_eq!(xml(&kept(&other, "another layout")).matches("<a:br").count(), 1, "{name}");
        assert_eq!(look(element(&other, 1, "Content"))[0], look(content)[0], "{name}");
        let masters = &document["deck"]["design"]["masters"][0]["elements"];
        let body = masters.as_array().unwrap().iter().position(|element| element["format"]["placeholder"]["kind"] == "body").unwrap();
        let larger = transaction(&document, json!([{"op":"replace","path":format!("/deck/design/masters/0/elements/{body}/font_size"),"value":30}]))["document"].clone();
        assert_eq!(changed(&bytes, &kept(&larger, "a larger text on the master")), [MASTER], "{name}");
        // On a smaller page all of it is as much smaller.
        let page = request(&document, json!({"op":"resize_canvas","width":960,"height":540,"mode":"scale"})).unwrap()["document"].clone();
        assert_eq!(look(element(&page, 1, "Content")), [json!([false, "A. Person", null, 20.0, "@accent2", false]), json!([true, "5/5/2026", "datetime1", own * 0.75, "@dk1", true])], "{name}");
        kept_scaled(&page, "a smaller page");
        // The date is one still, and goes on alone.
        let later = request(&document, json!({"op":"refresh_fields","reference_date":"2026-12-24"})).unwrap()["document"].clone();
        assert_eq!(xml(&kept(&later, "another day")), xml(&bytes).replace("5/5/2026", "12/24/2026"), "{name}");
        if name == "a text box" {
            let copied = request(&document, json!({"op":"edit_elements","slide_id":slide,"operations":[{"op":"duplicate","id":"Content","new_id":"Copy"}]})).unwrap()["document"].clone();
            assert_eq!(look(element(&copied, 1, "Copy")), look(content));
            kept(&copied, "a copy");
        }
    }
}

/// Two fields of a text can have one ID, and a field one that is none. The model has them as words, and they keep their look and stay in the file.
#[test]
fn a_field_that_cannot_be_told_from_another_one_stays_in_the_file() {
    let styled = |fields: &str| format!(r#"<a:p><a:r><a:rPr lang="en-US" sz="2000">{}</a:rPr><a:t>Pages </a:t></a:r>{fields}</a:p>"#, solid("accent2"));
    let twice = today(r#" b="1""#) + r#"<a:r><a:rPr lang="en-US"/><a:t> and </a:t></a:r>"# + &today(r#" i="1""#);
    for (name, fields, known) in [("one ID twice", twice.clone(), 1), ("no ID", today(r#" b="1""#).replace("{5BCAD085-E8A6-8845-BD4E-CB4CCA059FC4}", "5BCAD085"), 0)] {
        let deck = Deck::new().on(&slide_part(1), &text_box(3, "Content", &boxed([100, 300, 600, 80]), &styled(&fields)));
        let (document, bytes) = (deck.open(), deck.bytes());
        let (slide, content) = (&document["deck"]["slides"][0]["id"], element(&document, 1, "Content"));
        let runs = content["format"]["paragraphs"][0]["runs"].as_array().unwrap();
        assert_eq!(runs.iter().filter(|run| !run["field"].is_null()).count(), known, "{name}");
        assert_eq!(runs[0]["style"]["color"], "@accent2", "{name}");
        assert!(kept(&document, name) == bytes, "{name}");
        let count = |bytes: &[u8]| xml_of(bytes, &slide_part(1), "Content").matches("<a:fld ").count();
        for step in [
            edit(&document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Content"],"style":{"color":"FF0000"}}])),
            request(&document, json!({"op":"resize_canvas","width":960,"height":540,"mode":"scale"})).unwrap()["document"].clone(),
            slides(&document, json!([{"op":"move","slide_id":slide,"index":2}])),
        ] { assert_eq!(count(&kept_scaled(&step, name)), count(&bytes), "{name}"); }
        // Only one of the dates could have another day, and a copy would have a word in the place of the field.
        assert!(request(&document, json!({"op":"refresh_fields","reference_date":"2026-12-24"})).is_err(), "{name}");
        assert!(request(&document, json!({"op":"edit_elements","slide_id":slide,"operations":[{"op":"duplicate","id":"Content","new_id":"Copy"}]})).is_err(), "{name}");
    }
}

/// PowerPoint leaves a shape without words with nothing but the size that somebody has chosen for them. The words that come into it have the color of its style.
#[test]
fn words_in_an_empty_shape_have_the_color_of_its_style() {
    for (name, empty) in [("a size alone", r#"<a:p><a:endParaRPr lang="en-US" sz="2000"/></a:p>"#), ("nothing", r#"<a:p><a:endParaRPr lang="en-US"/></a:p>"#)] {
        let document = Deck::new().on(&slide_part(1), &shape(3, "Box", &boxed([100, 300, 300, 120]), &usual(), empty)).open();
        let typed = request(&document, json!({"op":"replace_text_content","slide_id":document["deck"]["slides"][0]["id"],"id":"Box","text":"New words"})).unwrap()["document"].clone();
        assert_eq!(ink(element(&typed, 1, "Box")), "@lt1", "{name}");
        kept(&typed, name);
    }
}

/// The master has a size, a margin and a distance for each level of a body, and a layout may have others. On a page of another size all of them go along, also those
/// that no text of the master and the layout shows: the slides that are there keep their proportions without saying anything themselves, and new ones have the same.
#[test]
fn a_page_of_another_size_brings_every_level_of_a_body_along() {
    let level = |number: usize, size: u32, margin: u32, before: u32| format!(r#"<a:lvl{number}pPr marL="{margin}" indent="-228600"><a:spcBef><a:spcPts val="{before}"/></a:spcBef><a:buChar char="•"/><a:defRPr sz="{size}">{}<a:latin typeface="+mn-lt"/></a:defRPr></a:lvl{number}pPr>"#, solid("tx1"));
    let levels = [level(1, 2800, 228_600, 1000), level(2, 2400, 685_800, 500), level(3, 2000, 1_143_000, 500)].concat();
    let words: String = ["One", "Two", "Three"].iter().enumerate().map(|(level, text)| plain(text).replacen("<a:p>", &format!(r#"<a:p><a:pPr lvl="{level}"/>"#), 1)).collect();
    let body = |paragraphs: &str| placeholder(3, "Content", r#"idx="1""#, "", paragraphs);
    let title = placeholder(2, "Title", r#"type="title""#, "", &plain("Click to edit"));
    // The second layout has a second level of its own.
    let own = body(&plain("Click to edit")).replace("<a:lstStyle/>", r#"<a:lstStyle><a:lvl2pPr><a:defRPr sz="1800"/></a:lvl2pPr></a:lstStyle>"#);
    let deck = Deck::new().with(MASTER, |xml| between(&xml, "<p:bodyStyle>", "</p:bodyStyle>", &levels)).on(&layout_part(2), &(title + &own)).on(&slide_part(1), &body(&words));
    let (document, bytes) = (deck.open(), deck.bytes());
    let resized = |document: &Value, [width, height]: [u32; 2]| request(document, json!({"op":"resize_canvas","width":width,"height":height,"mode":"scale"})).unwrap()["document"].clone();
    // What each paragraph shows: its size, its margin and the space before it.
    let look = |element: &Value| paragraphs(element).iter().map(|paragraph| [paragraph["runs"][0]["style"]["font_size"].as_f64().unwrap() * 0.75, paragraph["margin_left"].as_f64().unwrap_or(0.0), paragraph["space_before"]["value"].as_f64().unwrap_or(0.0)]).collect::<Vec<_>>();
    let there = resized(&document, [960, 720]);
    let and_back = resized(&there, [1280, 720]);
    assert_eq!(and_back["deck"]["width"], document["deck"]["width"]);
    let odd = resized(&document, [1058, 595]);
    let and_on = resized(&odd, [1366, 768]);
    let at = document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "Content").unwrap();
    let title = document["deck"]["design"]["masters"][0]["elements"].as_array().unwrap().iter().position(|element| element["format"]["placeholder"]["kind"] == "title").unwrap();
    for (name, page, factor) in [("4:3", there, 0.75), ("4:3 and back", and_back, 0.75), ("larger", resized(&document, [1920, 1080]), 1.5), ("odd", odd, 595.0 / 720.0), ("odd and on", and_on, 768.0 / 720.0)] {
        assert_eq!(xml_of(&kept_scaled(&page, name), &slide_part(1), "Content"), xml_of(&bytes, &slide_part(1), "Content"), "{name}");
        // A paragraph that somebody moves to another level looks as those of that one do.
        let moved = transaction(&page, json!([{"op":"replace","path":format!("/deck/slides/0/elements/{at}/format/paragraphs/1/level"),"value":2}]))["document"].clone();
        let levels = look(element(&moved, 1, "Content"));
        assert!(levels[1].iter().zip(levels[2]).all(|(one, other)| (one - other).abs() <= 2.0) && (levels[1][0] - levels[2][0]).abs() < 0.011, "{name}: {levels:?}");
        kept_scaled(&moved, name);
        // An edit of one text of the master says nothing about the page: the words on the slides stay as large as they are, in the deck and in its file.
        let retitled = transaction(&page, json!([{"op":"replace","path":format!("/deck/design/masters/0/elements/{title}/font_size"),"value":45}]))["document"].clone();
        let [was, is] = [&page, &retitled].map(|document| look(element(document, 1, "Content")));
        assert!(was.len() == is.len() && was.iter().zip(&is).all(|(one, other)| (one[0] - other[0]).abs() < 0.011 && (1..3).all(|at| (one[at] - other[at]).abs() <= 2.0)), "{name}: {was:?} {is:?}");
        kept_scaled(&retitled, name);
        for (number, second) in [(1, 24.0), (2, 18.0)] {
            let new = slides(&page, json!([{"op":"insert","id":"new","title":"New","layout_id":layout(&page, number)["id"]}]));
            let at = new["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == "new").unwrap() + 1;
            let id = new["deck"]["slides"][at - 1]["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "body").unwrap()["id"].as_str().unwrap().to_owned();
            let paragraphs: Vec<_> = (0..3).map(|level| json!({"level":level,"runs":[{"text":format!("Level {level}"),"style":{}}]})).collect();
            let filled = edit(&new, json!([{"op":"set_rich_text","slide_id":"new","id":id,"paragraphs":paragraphs}]));
            let again = opened(&kept_scaled(&filled, name));
            for (state, document) in [("in the deck", &filled), ("in the file", &again)] {
                for (shown, wanted) in look(element(document, at, &id)).into_iter().zip([[28.0, 228_600.0, 1000.0], [second, 685_800.0, 500.0], [20.0, 1_143_000.0, 500.0]]) {
                    for (shown, wanted) in shown.into_iter().zip(wanted) { assert!((shown - wanted * factor).abs() <= 0.51_f64.max(shown * 1e-4), "{name}, layout {number}, {state}: {shown} for {wanted}"); }
                }
            }
        }
    }
    // A larger text on the master alone is an edit of that text: the other levels stay.
    let at = document["deck"]["design"]["masters"][0]["elements"].as_array().unwrap().iter().position(|element| element["format"]["placeholder"]["kind"] == "body").unwrap();
    let larger = transaction(&document, json!([{"op":"replace","path":format!("/deck/design/masters/0/elements/{at}/font_size"),"value":44}]))["document"].clone();
    let master = Package::open(kept(&larger, "a larger text on the master")).unwrap().text(MASTER).unwrap().to_owned();
    assert!(master.contains(&level(2, 2400, 685_800, 500)) && master.contains(r#"sz="3300""#), "{master}");
}

/// A new slide says only what it has of its own. A changed color of the theme that its layout gives it is not repeated, so that it follows the
/// theme there too. Beside a slide with a typed number it has its own, and a text without insets says so.
#[test]
fn a_new_slide_says_only_what_it_has_of_its_own() {
    let list = format!("<a:lstStyle><a:lvl1pPr><a:defRPr>{}</a:defRPr></a:lvl1pPr></a:lstStyle>", solid("tx1 lumMod=65000 lumOff=35000"));
    let numbered = r#"type="sldNum" sz="quarter" idx="12""#;
    let pale = [placeholder(2, "Title", r#"type="title""#, "", &plain("Click to edit")), placeholder(3, "Content", r#"idx="1""#, "", &plain("Click to edit")), placeholder(4, "Number", numbered, "", &number("‹#›"))].concat().replace("<a:lstStyle/>", &list);
    let document = Deck::new().on(&layout_part(1), &pale).on(&slide_part(1), &placeholder(2, "Number", numbered, "", &plain("1"))).open();
    let new = slides(&document, json!([{"op":"insert","id":"new","after":document["deck"]["slides"][0]["id"],"title":"New","layout_id":layout(&document, 1)["id"]}]));
    assert_eq!([1, 2].map(|slide| foot(&new, slide)), [["1"], ["2"]]);
    let added = |bytes: Vec<u8>| Package::open(bytes).unwrap().text("ppt/slides/aislide-added-1.xml").unwrap().to_owned();
    let xml = added(kept(&new, "a new slide"));
    assert!(xml.contains(r#"type="slidenum""#) && ["srgbClr", "schemeClr", "lIns", " sz=\""].iter().all(|own| !xml.split_once("</p:grpSpPr>").unwrap().1.contains(own)), "{xml}");
    let title = &new["deck"]["slides"][1]["elements"][0];
    assert_eq!((title["format"]["placeholder"]["kind"].as_str(), ink(title)), (Some("title"), ink(&layout(&new, 1)["elements"][0])));
    let bare = edit(&new, json!([{"op":"set_text_padding","slide_id":"new","ids":[title["id"]],"padding":null}]));
    assert!(added(kept(&bare, "a text without insets")).contains(r#"lIns="0""#));
}

/// Some themes write the date along the side of the page. A new slide has it there too, and so has a slide that gets such a layout.
#[test]
fn a_date_along_the_side_of_the_page_is_there_on_other_slides_too() {
    let side = [1000, 250, 284, 40];
    let date = |properties: &str| placeholder(3, "Date Placeholder", r#"type="dt" sz="half" idx="10""#, properties, &plain("5 May 2026"));
    let turned = date(&(frame(side).replacen("<a:xfrm", r#"<a:xfrm rot="5400000""#, 1) + &preset("rect")));
    let deck = Deck::new().on(&layout_part(3), &(placeholder(2, "Title", r#"type="title""#, "", &plain("Click to edit")) + &turned)).laid_out(2, 3).on(&slide_part(1), &date("")).on(&slide_part(2), &date(""));
    let document = deck.open();
    let stands = |slide: &Value| { let date = slide["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "date").unwrap(); (place(date), date["visual"]["rotation"].clone()) };
    let [upright, along] = [(pixels(DATE), Value::Null), (pixels(side), json!(90.0))];
    let places = |document: &Value| document["deck"]["slides"].as_array().unwrap().iter().filter(|slide| slide["elements"].as_array().unwrap().iter().any(|element| element["format"]["placeholder"]["kind"] == "date")).map(stands).collect::<Vec<_>>();
    assert_eq!(places(&document), [upright.clone(), along.clone()]);
    let ids: Vec<_> = document["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["id"].clone()).collect();
    let blank = layout(&document, 3)["id"].clone();
    let inserted = slides(&document, json!([{"op":"insert","id":"new","after":ids[1],"title":"New","layout_id":blank}]));
    assert_eq!(places(&opened(&kept(&inserted, "a new slide"))), [upright.clone(), along.clone(), along.clone()]);
    let assigned = with_deck(&document, json!({"op":"assign_layout","slide_id":ids[0],"layout_id":blank}))["document"].clone();
    assert_eq!(places(&opened(&kept(&assigned, "another layout"))), [along.clone(), along.clone()]);
    let back = with_deck(&document, json!({"op":"assign_layout","slide_id":ids[1],"layout_id":layout(&document, 1)["id"]}))["document"].clone();
    assert_eq!(places(&opened(&kept(&back, "a layout with an upright date"))), [upright.clone(), upright]);
}

/// A theme may decorate its blank layout. It is still the one for a slide that brings its own content.
#[test]
fn a_new_slide_gets_the_decorated_blank_layout_of_the_theme() {
    let band = shape(2, "Band", &(boxed([0, 0, 1280, 24]) + &solid("accent1 lumMod=75000")), "", "");
    let deck = [2, 4, 5].iter().fold(Deck::new(), |deck, number| deck.on(&layout_part(*number), &placeholder(2, "Title", r#"type="title""#, &boxed(TITLE), &plain("Click to edit")))).on(&layout_part(3), &(band + &footers(3, "", "‹#›")));
    let document = deck.open();
    let blank = &layout(&document, 3)["id"];
    let result = slides(&document, json!([{"op":"insert","id":"new","after":document["deck"]["slides"][0]["id"],"title":"New"}]));
    assert_eq!(&result["deck"]["slides"][1]["layout_id"], blank);
    kept(&result, "a slide without a layout of its own choice");
}

// ---------------------------------------------------------------- the page and its edges

/// A page that the model can have is read as it is: a text of 24 pt has the same part of it as in the file. Another one keeps the factor of the
/// earlier versions and is named.
#[test]
fn a_page_is_read_in_its_own_size() {
    let sized = |width: i64, height: i64| Deck::new().on(&slide_part(1), &text_box(2, "Text", &boxed([96, 48, 192, 48]), &plain("Text").replace("<a:rPr lang=\"en-US\">", "<a:rPr lang=\"en-US\" sz=\"2400\">")))
        .on(MASTER, "").on(&layout_part(1), "").on(&layout_part(2), "").replace(PRESENTATION, r#"cx="12192000" cy="6858000" type="screen16x9""#, &format!(r#"cx="{width}" cy="{height}""#));
    for (width, height, page) in [(9_144_000, 5_143_500, [960, 540]), (9_144_000, 6_858_000, [960, 720]), (12_192_000, 6_858_000, [1280, 720]), (6_858_000, 12_192_000, [720, 1280]), (10_691_813, 7_559_675, [1123, 794])] {
        let deck = sized(width, height);
        let result = open_result(&deck.bytes());
        let document = &result["document"];
        assert_eq!([&document["deck"]["width"], &document["deck"]["height"]], [&json!(page[0]), &json!(page[1])]);
        let near = |found: [f64; 4], expected: [f64; 4]| assert!(found.iter().zip(expected).all(|(one, other)| (one - other).abs() < 0.1), "{width} x {height}: {found:?}");
        near(place(element(document, 1, "Text")), [96.0, 48.0, 192.0, 48.0]);
        assert_eq!(element(document, 1, "Text")["font_size"].as_f64(), Some(32.0));
        assert!(named(&result["warnings"], "PAGE_SIZE_APPROXIMATED").is_empty());
        assert!(kept(document, "unchanged") == deck.bytes());
        let moved = edit(document, json!([{"op":"set_frame","slide_id":document["deck"]["slides"][0]["id"],"id":"Text","frame":{"x":100,"y":50,"width":200,"height":60}}]));
        let bytes = kept(&moved, "moved");
        near(place(element(&opened(&bytes), 1, "Text")), [100.0, 50.0, 200.0, 60.0]);
        if width % 9525 == 0 && height % 9525 == 0 { assert!(xml_of(&bytes, &slide_part(1), "Text").contains(r#"<a:off x="952500" y="476250"/><a:ext cx="1905000" cy="571500"/>"#)); }
        // A part and a diagram without a place of their own have the same share of a smaller page.
        let slide = &document["deck"]["slides"][0]["id"];
        let share = |standard: [f64; 4]| if page[0] == 1280 { standard } else { let (across, down) = (f64::from(page[0]) / 1280.0, (f64::from(page[1]) / 720.0).min(1.0)); [standard[0] * across, standard[1] * down, standard[2] * across, standard[3] * down] };
        let part = json!({"version":1,"preset":"vertical-bar-graph/balanced","title":"Volume","data":{"kind":"chart","categories":["Q1","Q2","Q3"],"series":[{"name":"Volume","values":[12,24,18]}]}});
        let graph = json!({"version":1,"title":"Two","nodes":[{"id":"a","label":"A","x":100,"y":200,"width":200,"height":80},{"id":"b","label":"B","x":700,"y":200,"width":200,"height":80}],"edges":[{"id":"e","source":"a","target":"b"}]});
        let inserted = |op: &str, spec: &Value| execute_request(json!({"op":op,"document":document,"expected_revision":document["revision"],"slide_id":slide,"id":"new","spec":spec})).unwrap_or_else(|error| panic!("{op}, {width} x {height}: {error}"))["document"].clone();
        for document in [
            inserted("insert_part", &part), inserted("insert_graph", &graph),
            edit(document, json!([{"op":"add_part","slide_id":slide,"id":"new","spec":part}])), edit(document, json!([{"op":"add_graph","slide_id":slide,"id":"new","spec":graph}])),
        ] {
            near(place(element(&document, 1, "new")), share([64.0, 144.0, 1152.0, 512.0]));
            saved(&document);
        }
    }
    // A banner of 56 inches and a card of 2 inches.
    for (width, height, page, look) in [(51_206_400, 28_803_600, [1280, 720], "larger"), (1_828_800, 1_371_600, [1280, 960], "smaller")] {
        let result = open_result(&sized(width, height).on(&slide_part(1), "").bytes());
        assert_eq!([&result["document"]["deck"]["width"], &result["document"]["deck"]["height"]], [&json!(page[0]), &json!(page[1])]);
        let warnings = named(&result["warnings"], "PAGE_SIZE_APPROXIMATED");
        assert!(warnings.len() == 1 && warnings[0].contains(look), "{:?}", result["warnings"]);
    }
}

/// A frame in EMU.
fn exact([x, y, width, height]: [i64; 4]) -> String { format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{width}" cy="{height}"/></a:xfrm>"#) }

/// A line that leaves the page is drawn up to its edge, and less than a pixel is a matter of rounding. No element keeps a file from opening.
#[test]
fn a_line_beyond_the_page_is_cut_at_its_edge() {
    let ruled = |at: [i64; 4]| exact(at) + &preset("line") + &line("12700", &solid("accent2"));
    let deck = Deck::new().on(&slide_part(1), &[
        connector(2, "Beyond", &ruled([6_096_000, 952_500, 6_286_500, 0]), ""), connector(3, "Slanted", &ruled([11_239_500, 1_905_000, 1_905_000, 952_500]), ""), connector(4, "Rounded", &ruled([-4_000, 3_810_000, 12_198_000, 0]), ""),
        connector(5, "Elbow", &ruled([11_239_500, 4_762_500, 1_905_000, 952_500]).replace(r#"prst="line""#, r#"prst="bentConnector3""#), ""), shape(6, "Box", &(boxed([40, 400, 100, 100]) + &solid("accent1")), "", ""),
    ].concat());
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    let near = |id: &str, expected: [f64; 4]| { let found = place(element(document, 1, id)); assert!(found.iter().zip(expected).all(|(one, other)| (one - other).abs() <= 0.02), "{id}: {found:?}"); };
    near("Beyond", [640.0, 100.0, 640.0, 0.0]); near("Slanted", [1180.0, 200.0, 100.0, 50.0]); near("Rounded", [0.0, 400.0, 1280.0, 0.0]);
    assert_eq!((&element(document, 1, "Beyond")["visual"]["locked"], &element(document, 1, "Box")["visual"]), (&json!(true), &Value::Null));
    assert!(find(&document["deck"]["slides"][0]["elements"], "Elbow").is_none());
    let mentioned = |name: &str| result["warnings"].as_array().unwrap().iter().filter(|warning| warning.as_str().unwrap().contains(&format!("element {name}:"))).count();
    assert_eq!(["Beyond", "Slanted", "Rounded", "Elbow", "Box"].map(mentioned), [1, 1, 1, 1, 0], "{}", result["warnings"]);
    assert!(kept(document, "unchanged") == deck.bytes());
    // The rest of the slide can be edited, and the line stays as long as it is.
    let bytes = kept(&edit(document, json!([{"op":"set_surface","slide_id":document["deck"]["slides"][0]["id"],"ids":["Box"],"surface":{"fill":"@accent3"}}])), "another element");
    assert_eq!(xml_of(&bytes, &slide_part(1), "Beyond"), xml_of(&deck.bytes(), &slide_part(1), "Beyond"));
}

/// An area that covers more than the page is cut at its edges with its style, also where it is turned by a quarter, and so is a text that
/// stands out by a little. A turned object stays as it is while what it covers is on the page.
#[test]
fn an_area_a_text_and_a_turned_date_at_the_edge_of_the_page() {
    let turn = |frame: String, angle: &str| frame.replacen("<a:xfrm", &format!(r#"<a:xfrm rot="{angle}""#), 1);
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Bleed", &(exact([-190_500, -95_250, 12_573_000, 1_047_750]) + &preset("rect")), &usual(), ""), shape(3, "Turned", &(turn(exact([5_524_500, 1_905_000, 1_905_000, 11_430_000]), "5400000") + &preset("rect") + &solid("accent2") + &line("", "<a:noFill/>")), "", ""),
        text_box(4, "Heading", &(exact([-19_050, 1_143_000, 5_915_025, 952_500]) + &preset("rect")), &plain("A heading")), placeholder(5, "Date Placeholder", r#"type="dt" sz="half" idx="10""#, &(turn(exact([10_425_113, 2_381_250, 2_705_100, 381_000]), "5400000") + &preset("rect")), &plain("5 May 2026")),
    ].concat());
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    assert_eq!((look(element(document, 1, "Bleed")), place(element(document, 1, "Bleed"))), (json!(["shape", "@accent1", "204E84", 2.0]), [0.0, 0.0, 1280.0, 100.0]));
    assert_eq!(element(document, 1, "Bleed")["visual"]["locked"], true);
    // The file has it 200 px wide and 1200 px high, turned around its middle (680, 800): it covers 1200 x 200 px from (80, 700) on, and 20 px of
    // these are on the page. The model has the frame before the turn.
    let turned = element(document, 1, "Turned");
    assert_eq!((turned["type"].clone(), turned["fill"].clone(), place(turned), turned["visual"]["rotation"].clone()), (json!("rect"), json!("@accent2"), [670.0, 110.0, 20.0, 1200.0], json!(90.0)));
    assert_eq!((place(element(document, 1, "Heading")), &element(document, 1, "Heading")["text"]), ([0.0, 120.0, 619.0, 100.0], &json!("A heading")));
    let date = element(document, 1, "Date Placeholder");
    assert_eq!((place(date), &date["visual"]["rotation"]), ([1094.5, 250.0, 284.0, 40.0], &json!(90.0)));
    assert!(kept(document, "unchanged") == deck.bytes());
    // The text of what is cut can be edited, and its frame stays in the file.
    let bytes = kept(&edit(document, json!([{"op":"set_text_style","slide_id":document["deck"]["slides"][0]["id"],"ids":["Heading"],"style":{"bold":true}}])), "the text of a cut frame");
    assert!(xml_of(&bytes, &slide_part(1), "Heading").contains(r#"<a:off x="-19050" y="1143000"/><a:ext cx="5915025" cy="952500"/>"#));
    // Another color of the theme shows in what is cut, and is no edit of it.
    let mut theme = document["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("C2410C");
    let themed = with_deck(document, json!({"op":"set_master_theme","master_id":document["deck"]["design"]["masters"][0]["id"],"theme":theme}))["document"].clone();
    assert_eq!(look(element(&themed, 1, "Bleed")), json!(["shape", "@accent1", "8E2D06", 2.0]));
    assert_eq!(changed(&deck.bytes(), &kept(&themed, "a cut area under another theme")), [THEME]);
    let unlocked = transaction(&themed, json!([{"op":"remove","path":"/deck/slides/0/elements/0/visual"}]))["document"].clone();
    let bytes = kept(&unlocked, "an area that was cut");
    let xml = xml_of(&bytes, &slide_part(1), "Bleed");
    assert!(xml.contains(&(boxed([0, 0, 1280, 100]) + "</p:spPr>" + &written(&usual()))), "{xml}");
    // A turned object may stand out of the page where its upright frame does not. The second one ends at the lower edge, in the last digits below it.
    for frame in [json!({"x":448,"y":70,"width":519,"height":368}), json!({"x":904,"y":6_492_875.0 / 9525.0,"width":144,"height":365_125.0 / 9525.0})] {
        kept(&edit(document, json!([{"op":"set_frame","slide_id":document["deck"]["slides"][0]["id"],"id":"Date Placeholder","frame":frame}])), "a turned date in another place");
    }
    // The date goes back to its layout, without its frame and its turn.
    let followed = with_deck(document, json!({"op":"assign_layout","slide_id":document["deck"]["slides"][0]["id"],"layout_id":layout(document, 1)["id"]}))["document"].clone();
    let date = element(&followed, 1, "Date Placeholder");
    assert_eq!((place(date), &date["visual"], &date["format"]["inherit_layout"]), (pixels(DATE), &Value::Null, &json!(true)));
    assert!(!xml_of(&kept(&followed, "a turned date back on its layout"), &slide_part(1), "Date Placeholder").contains("<a:xfrm"));
}

/// The insets of a text give up as much as its frame in the file goes over the edge of the page, so that the text stays where it is. With other
/// parents too, they are those of the file: for a frame of its own, for that of its layout, and for a new text there.
#[test]
fn a_text_at_the_edge_keeps_its_insets_on_another_layout() {
    let out = |[y, width, height]: [i64; 3]| exact([-19_050, y * 9525, width * 9525, height * 9525]) + &preset("rect");
    let title = |frame: &str, words: &str| placeholder(2, "Title", r#"type="title""#, frame, &plain(words));
    let disc = exact([-19_050, 500 * 9525, 400 * 9525, 100 * 9525]) + &preset("ellipse");
    let turned = exact([-19_050, 610 * 9525, 400 * 9525, 40 * 9525]).replacen("<a:xfrm", r#"<a:xfrm rot="10800000""#, 1) + &preset("rect");
    let deck = Deck::new().on(&layout_part(2), &(title(&out([48, 1088, 120]), "Click to edit") + &footers(4, "", "‹#›")))
        .on(&slide_part(1), &(title("", "A title") + &text_box(3, "Heading", &out([300, 621, 100]), &plain("A heading")) + &shape(4, "Label", &out([450, 300, 40]), &usual(), &plain("A label")) + &shape(5, "Disc", &disc, &usual(), &plain("A disc")) + &shape(6, "Turned", &turned, &usual(), &plain("Turned"))));
    let document = deck.open();
    let slide = document["deck"]["slides"][0]["id"].clone();
    let other = with_deck(&document, json!({"op":"assign_layout","slide_id":slide,"layout_id":layout(&document, 2)["id"]}))["document"].clone();
    let bytes = kept(&other, "texts at the edge on another layout");
    for name in ["Title", "Heading", "Label"] {
        let text = element(&other, 1, name);
        assert_eq!((&text["x"], (text["format"]["padding"]["left"].as_f64().unwrap() * 100.0).round() / 100.0), (&json!(0.0), 7.6), "{name}");
        assert!(!xml_of(&bytes, &slide_part(1), name).contains("Ins="), "{name}");
    }
    // The insets of an ellipse and of a turned text are counted from the whole frame.
    for name in ["Disc", "Turned"] { assert!(!xml_of(&bytes, &slide_part(1), name).contains("Ins="), "{name}"); }
    let new = slides(&document, json!([{"op":"insert","id":"new","after":slide,"title":"New","layout_id":layout(&document, 2)["id"]}]));
    assert_eq!(place(element(&new, 2, "Title")), [0.0, 48.0, 1086.0, 120.0]);
    kept(&new, "a new title at the edge");
}

/// PowerPoint turns the frame of an elbow that starts upwards or downwards. The model has the route as it stands.
#[test]
fn a_turned_connector_runs_where_it_stands() {
    let turned = |kind: &str, at: [i64; 4]| frame(at).replacen("<a:xfrm", r#"<a:xfrm rot="5400000""#, 1) + &preset(kind) + &line("19050", &(solid("accent2") + r#"<a:tailEnd type="triangle"/>"#));
    let deck = Deck::new().on(&slide_part(1), &(connector(2, "Elbow", &turned("bentConnector3", [300, 200, 100, 300]), "") + &connector(3, "Straight", &turned("straightConnector1", [800, 200, 100, 300]), "")));
    let document = deck.open();
    // The frame of 100 x 300 px around (350, 350) lies there as 300 x 100 px. The elbow starts at the right above and runs down first.
    let elbow = element(&document, 1, "Elbow");
    assert_eq!((place(elbow), &elbow["routing"]["points"]), ([200.0, 300.0, 300.0, 100.0], &json!([[1.0, 0.0], [1.0, 0.5], [0.0, 0.5], [0.0, 1.0]])));
    let straight = element(&document, 1, "Straight");
    assert_eq!((place(straight), &straight["routing"]["points"]), ([700.0, 300.0, 300.0, 100.0], &json!([[1.0, 0.0], [0.0, 1.0]])));
    assert!(kept(&document, "unchanged") == deck.bytes());
    let slide = &document["deck"]["slides"][0]["id"];
    // Another color leaves the turn in the file, and another place writes the route as it stands.
    let recolored = kept(&edit(&document, json!([{"op":"set_connector","slide_id":slide,"id":"Elbow","connector":{"color":"@accent4","stroke_width":2,"arrow":true,"routing":elbow["routing"]}}])), "another color");
    assert!(xml_of(&recolored, &slide_part(1), "Elbow").contains(r#"<a:xfrm rot="5400000">"#));
    let moved = kept(&edit(&document, json!([{"op":"set_frame","slide_id":slide,"id":"Elbow","frame":{"x":100,"y":100,"width":400,"height":200}}])), "another place");
    assert!(!xml_of(&moved, &slide_part(1), "Elbow").contains("rot="));
    // A group is another place too, whatever the numbers there.
    assert!(!xml_of(&saved(&grouped(&document, &["Elbow", "Straight"], 0.75)[0]), &slide_part(1), "Elbow").contains("rot="));

    // The objects of a group from PowerPoint have the coordinates of the page, and an edited line keeps to them.
    let shapes = connector(2, "Elbow", &turned("bentConnector3", [300, 200, 100, 300]), "") + &connector(3, "Straight", &turned("straightConnector1", [500, 200, 100, 300]), "") + &shape(4, "Box", &boxed([200, 200, 600, 300]), "", "");
    let document = Deck::new().on(&slide_part(1), &group(5, "Group", [200, 200, 600, 300], [200, 200, 600, 300], "", &shapes)).open();
    let slide = &document["deck"]["slides"][0]["id"];
    assert_eq!([place(element(&document, 1, "Elbow")), place(element(&document, 1, "Straight"))], [[0.0, 100.0, 300.0, 100.0], [200.0, 100.0, 300.0, 100.0]]);
    let mut route = element(&document, 1, "Straight")["routing"].clone();
    route["points"] = json!([[0.0, 0.0], [0.25, 1.0], [0.5, 0.0], [1.0, 1.0]]); route["custom"] = json!(true);
    let edited = kept(&edit(&document, json!([
        {"op":"set_frame","slide_id":slide,"id":"Elbow","frame":{"x":20,"y":50,"width":400,"height":200}},
        {"op":"set_connector","slide_id":slide,"id":"Straight","connector":{"color":"@accent4","stroke_width":2,"arrow":true,"routing":route}},
    ])), "edited lines in a group");
    for (id, [x, y]) in [("Elbow", [220, 250]), ("Straight", [400, 300])] { assert!(xml_of(&edited, &slide_part(1), id).contains(&format!(r#"<a:off x="{}" y="{}"/>"#, x * 9525, y * 9525)), "{id}: {}", xml_of(&edited, &slide_part(1), id)); }
}

// ---------------------------------------------------------------- outlines and pictures

fn freeform(size: [i64; 2], commands: &str) -> String { format!(r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="{}" h="{}">{commands}</a:path></a:pathLst></a:custGeom>"#, size[0], size[1]) }
fn point(kind: &str, points: &[[i64; 2]]) -> String { format!("<a:{kind}>{}</a:{kind}>", points.iter().map(|[x, y]| format!(r#"<a:pt x="{x}" y="{y}"/>"#)).collect::<String>()) }

/// The control points of a curve may stand outside the frame while the curve does not, an open line has no area, and an outline that the model
/// does not have is drawn with the nearest one and named.
#[test]
fn outlines_that_the_model_has_only_nearly() {
    let wave = freeform([100, 100], &(point("moveTo", &[[0, 60]]) + &point("cubicBezTo", &[[20, -20], [80, -20], [100, 60]]) + &point("lnTo", &[[100, 100]]) + &point("lnTo", &[[0, 100]]) + "<a:close/>"));
    let open = freeform([100, 100], &(point("moveTo", &[[0, 0]]) + &point("lnTo", &[[50, 100]]) + &point("lnTo", &[[100, 0]])));
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Wave", &(frame([40, 40, 200, 200]) + &wave + &solid("accent1")), "", ""), shape(3, "Open", &(frame([300, 40, 200, 200]) + &open + "<a:noFill/>" + &line("19050", &solid("accent2"))), "", ""),
        shape(4, "Plaque", &(frame([560, 40, 200, 200]) + &preset("plaque") + &solid("accent1")), "", &plain("Text")), shape(5, "Card", &(frame([820, 40, 200, 100]) + &preset("snip1Rect") + &solid("accent1")), "", ""),
        text_box(6, "Rounded", &(frame([40, 300, 200, 60]) + &preset("snip1Rect")), &plain("Text")),
    ].concat());
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    let kinds = ["Wave", "Open", "Plaque", "Card", "Rounded"].map(|id| { let element = element(document, 1, id); (element["type"].as_str().unwrap().to_owned(), element["preset"].as_str().unwrap_or("").to_owned()) });
    assert_eq!(kinds[4].0, "text", "{kinds:?}");
    // The highest point of the curve is its middle, at a quarter of 60 and three quarters of -20: it touches the frame there. The model has no
    // points outside of the frame, so it has the curve in two halves.
    fn points(value: &Value) -> Vec<[f64; 2]> {
        match value {
            Value::Array(items) => match items[..] { [Value::Number(ref x), Value::Number(ref y)] => vec![[x.as_f64().unwrap(), y.as_f64().unwrap()]], _ => items.iter().flat_map(points).collect() },
            Value::Object(fields) => fields.values().flat_map(points).collect(),
            _ => Vec::new(),
        }
    }
    let wave = element(document, 1, "Wave");
    let outline = points(&wave["visual"]["path"]);
    assert_eq!(place(wave), [40.0, 40.0, 200.0, 200.0]);
    assert!(outline.iter().flatten().all(|value| (0.0..=1.0).contains(value)) && outline.iter().any(|[x, y]| (x - 0.5).abs() < 1e-6 && y.abs() < 1e-6), "{outline:?}");
    assert_eq!(look(element(document, 1, "Open"))[2], "@accent2");
    let warnings = named(&result["warnings"], "SHAPE_STYLE_APPROXIMATED");
    assert!(warnings.len() == 1 && warnings[0].contains("(shape geometries)"), "{warnings:?} {kinds:?}");
    assert!(kept(document, "unchanged") == deck.bytes());
    // The fill of the plaque is one of its own, and its outline stays in the file.
    let slide = &document["deck"]["slides"][0]["id"];
    let bytes = kept(&edit(document, json!([{"op":"set_surface","slide_id":slide,"ids":["Plaque"],"surface":{"fill":"@accent3"}},{"op":"set_surface","slide_id":slide,"ids":["Open"],"surface":{"stroke":"@accent4"}}])), "other colors");
    assert!(xml_of(&bytes, &slide_part(1), "Plaque").contains(r#"<a:prstGeom prst="plaque">"#));
    assert!(refused(document, json!([{"op":"set_surface","slide_id":slide,"ids":["Open"],"surface":{"fill":"@accent3"}}])).contains("the outline of this freeform is open"));
}

/// A ring, a brace or a bent arrow has no outline in the model, nor one that is near. Without a text it is drawn along the path of its preset.
#[test]
fn outlines_without_a_near_one_are_paths() {
    let adjusted = |name: &str, values: &str| preset(name).replace("<a:avLst/>", &format!("<a:avLst>{values}</a:avLst>"));
    let brace = |id: u32, name: &str, x: i64, fill: &str| shape(id, name, &(frame([x, 40, 40, 200]) + &preset("leftBrace") + fill + &line("19050", &solid("accent2"))), "", "");
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Ring", &(frame([40, 40, 200, 200]) + &preset("donut") + &solid("accent1")), "", &paragraph("", "", "").replace("<a:t></a:t>", "<a:t/>")),
        shape(3, "Frame", &(frame([300, 40, 200, 100]) + &adjusted("frame", r#"<a:gd name="adj1" fmla="val 20000"/>"#) + &solid("accent1")), "", ""),
        brace(4, "Brace", 560, "<a:noFill/>"), brace(5, "Filled brace", 620, &solid("accent1")),
        shape(6, "Arrow", &(frame([700, 40, 200, 100]) + &preset("bentUpArrow") + &solid("accent1")), "", ""), shape(7, "Named ring", &(frame([960, 40, 200, 200]) + &preset("donut") + &solid("accent1")), "", &plain("Text")),
        shape(8, "Square bracket", &(frame([700, 200, 20, 200]) + &adjusted("leftBracket", r#"<a:gd name="adj" fmla="val 0"/>"#) + "<a:noFill/>" + &line("19050", &solid("accent2"))), "", ""),
    ].concat());
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    let outline = |id: &str| { let element = element(document, 1, id); assert_eq!(element["type"], "polygon", "{id}: {element}"); element["points"].clone() };
    // The ring is a quarter of the frame wide, and the edge of the frame a fifth of its shorter side.
    let ring = outline("Ring");
    assert_eq!([&ring[0], &ring[3], &ring[13], &ring[16]], [&json!([0.0, 0.5]), &json!([0.5, 0.0]), &json!([0.25, 0.5]), &json!([0.5, 0.75])]);
    assert_eq!(outline("Frame"), json!([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.1, 0.2], [0.1, 0.8], [0.9, 0.8], [0.9, 0.2]]));
    assert_eq!(outline("Arrow"), json!([[0.0, 0.75], [0.8125, 0.75], [0.8125, 0.25], [0.75, 0.25], [0.875, 0.0], [1.0, 0.25], [0.9375, 0.25], [0.9375, 1.0], [0.0, 1.0]]));
    // The line of a brace is open. The model has it there and back, and with a fill closed.
    let [open, filled] = ["Brace", "Filled brace"].map(|id| outline(id).as_array().unwrap().clone());
    assert_eq!([&open[0], &open[open.len() - 1], &filled[0], &filled[filled.len() - 1]], [&json!([1.0, 1.0]), &json!([1.0, 1.0]), &json!([1.0, 1.0]), &json!([1.0, 0.0])]);
    assert!(open.contains(&json!([0.0, 0.5])) && look(element(document, 1, "Brace")) == json!(["polygon", "none", "@accent2", 2.0]), "{open:?}");
    assert_eq!(outline("Square bracket").as_array().unwrap()[..4], [json!([1.0, 1.0]), json!([0.0, 1.0]), json!([0.0, 0.0]), json!([1.0, 0.0])]);
    assert_eq!(element(document, 1, "Named ring")["type"], "text");
    // The hole of the ring shows the page.
    let slide = &document["deck"]["slides"][0]["id"];
    assert_eq!([[140, 140], [60, 140]].map(|[x, y]| execute_request(json!({"op":"sample_slide_pixel","document":document,"slide_id":slide,"x":x,"y":y})).unwrap()["color"].clone()), ["FFFFFF", "2F6DB5"]);
    assert_eq!(named(&result["warnings"], "SHAPE_STYLE_APPROXIMATED").len(), 1);
    assert!(kept(document, "unchanged") == deck.bytes());
    // Another color leaves the preset in the file. So does another size, unless the outline is another one in it: the deck keeps the one that it has.
    let surface = |id: &str, surface: Value| json!([{"op":"set_surface","slide_id":slide,"ids":[id],"surface":surface}]);
    let sized = |width: u32, height: u32| json!([{"op":"set_frame","slide_id":slide,"id":"Ring","frame":{"x":40,"y":260,"width":width,"height":height}}]);
    for (operations, preset) in [(surface("Ring", json!({"fill":"@accent3"})), true), (sized(300, 300), true), (sized(300, 200), false)] {
        let step = operations.to_string();
        let xml = xml_of(&kept(&edit(document, operations), &step), &slide_part(1), "Ring");
        assert_eq!((xml.contains(r#"prst="donut""#), xml.contains("<a:custGeom>")), (preset, !preset), "{step}: {xml}");
    }
    assert!(refused(document, surface("Brace", json!({"fill":"@accent3"}))).contains("is open"));
}

/// All presets that have a path of their own, in a wide and in a high frame, with a fill or with a line alone.
#[test]
fn every_preset_with_a_path_can_be_shown_and_saved() {
    const NAMES: [&str; 38] = ["donut", "noSmoking", "pie", "chord", "arc", "blockArc", "pieWedge", "frame", "halfFrame", "corner", "diagStripe", "lightningBolt", "moon", "sun", "leftBracket", "rightBracket", "bracketPair", "leftBrace", "rightBrace", "bracePair",
        "bentUpArrow", "leftUpArrow", "leftRightUpArrow", "quadArrow", "bentArrow", "uturnArrow", "curvedRightArrow", "curvedLeftArrow", "curvedUpArrow", "curvedDownArrow", "circularArrow", "mathMinus", "mathMultiply", "mathDivide", "mathEqual", "mathNotEqual", "flowChartCollate", "flowChartMerge"];
    for look in [solid("accent1"), "<a:noFill/>".to_owned() + &line("19050", &solid("accent2"))] {
        let shapes: String = NAMES.iter().enumerate().flat_map(|(index, name)| { let look = &look; [[120, 60], [40, 70]].into_iter().enumerate().map(move |(kind, [width, height])| {
            let at = [20 + (index % 10) as i64 * 126, 20 + (index / 10) as i64 * 170 + kind as i64 * 80, width, height];
            shape((index * 2 + kind + 2) as u32, &format!("{name} {kind}"), &(frame(at) + &preset(name) + look), "", "")
        }) }).collect();
        let deck = Deck::new().on(&slide_part(1), &shapes);
        let result = open_result(&deck.bytes());
        let document = &result["document"];
        for name in NAMES { for kind in 0..2 { assert_eq!(element(document, 1, &format!("{name} {kind}"))["type"], "polygon", "{name}"); } }
        assert!(kept(document, "unchanged") == deck.bytes());
        execute_request(json!({"op":"export_static","document":document,"options":{"format":"png","page_indices":[0]}})).unwrap();
        // PowerPoint draws the back of a curved arrow darker.
        assert!(named(&result["warnings"], "SHAPE_STYLE_APPROXIMATED")[0].contains("shape geometries"));
        // The two lines of a pair have a ring each, and one with a fill is a shape.
        let rings = |id: &str| element(document, 1, id)["visual"]["path"]["commands"].as_array().unwrap().iter().filter(|command| command["op"] == "close").count();
        assert_eq!(["bracketPair 0", "bracePair 1", "circularArrow 0"].map(rings), if look.contains("noFill") { [2, 2, 1] } else { [1, 1, 1] });
    }
}

/// The lines of a presentation in the format before PowerPoint 2007 are shapes when it is saved as PPTX. A line without a width is a hairline.
#[test]
fn a_line_that_is_a_shape_is_a_connector() {
    let elbow = frame([300, 200, 100, 300]).replacen("<a:xfrm", r#"<a:xfrm rot="5400000""#, 1) + &preset("bentConnector3") + &line("19050", &(solid("accent2") + r#"<a:tailEnd type="triangle"/>"#));
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Level", &(frame([40, 100, 400, 0]) + &preset("line") + &line("19050", &solid("accent2"))), &style("1 accent1", "1 accent1", "0 accent1", "minor tx1"), r#"<a:p><a:endParaRPr lang="en-US"/></a:p>"#),
        shape(3, "Elbow", &elbow, "", ""), shape(4, "Named", &(frame([600, 100, 200, 100]) + &preset("line") + &line("", &solid("accent1"))), "", &plain("A name")),
        shape(5, "Thin", &(boxed([600, 300, 200, 100]) + "<a:noFill/>" + &line("0", &solid("accent1"))), "", ""),
    ].concat());
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    let level = element(document, 1, "Level");
    assert_eq!((level["type"].clone(), place(level), level["color"].clone(), level["stroke_width"].clone(), level["routing"].clone()), (json!("connector"), [40.0, 100.0, 400.0, 0.01], json!("@accent2"), json!(2.0), Value::Null));
    let elbow = element(document, 1, "Elbow");
    assert_eq!((place(elbow), &elbow["routing"]["points"], &elbow["arrow"]), ([200.0, 300.0, 300.0, 100.0], &json!([[1.0, 0.0], [1.0, 0.5], [0.0, 0.5], [0.0, 1.0]]), &json!(true)));
    assert_eq!(element(document, 1, "Named")["type"], "text");
    let thin = element(document, 1, "Thin");
    assert_eq!((&thin["stroke"], (thin["stroke_width"].as_f64().unwrap() * 3.0).round()), (&json!("@accent1"), 1.0));
    assert!(kept(document, "unchanged") == deck.bytes());
    let slide = &document["deck"]["slides"][0]["id"];
    let edited = edit(document, json!([{"op":"set_connector","slide_id":slide,"id":"Level","connector":{"color":"@accent4","stroke_width":3,"arrow":true}},{"op":"set_frame","slide_id":slide,"id":"Elbow","frame":{"x":100,"y":300,"width":400,"height":200}},
        {"op":"set_surface","slide_id":slide,"ids":["Thin"],"surface":{"stroke":"@accent3"}}]));
    let bytes = kept(&edited, "edited lines");
    let level = xml_of(&bytes, &slide_part(1), "Level");
    assert!(level.starts_with("<p:sp>") && level.contains(&written(&line("28575", &(solid("accent4") + r#"<a:tailEnd type="triangle"/>"#)))), "{level}");
    assert!(xml_of(&bytes, &slide_part(1), "Thin").contains(&written(&line("0", &solid("accent3")))));
    kept(&slides(&edited, json!([{"op":"duplicate","slide_id":slide,"id":"copy"}])), "a copy of the lines");
    // A route that is drawn freely takes the place of the line, as it does with a connector.
    let free = json!({"color":"@accent4","stroke_width":2,"arrow":true,"routing":{"points":[[0.0,0.0],[0.25,0.75],[1.0,1.0]],"custom":true,"start_arrow":false,"dashed":false}});
    let drawn = kept(&edit(document, json!([{"op":"set_connector","slide_id":slide,"id":"Elbow","connector":free}])), "a free route");
    assert!(xml_of(&drawn, &slide_part(1), "Elbow").contains("<a:custGeom>"));
    // The file has no place for the ends of a line that is a shape.
    let connected = execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"add","path":"/deck/slides/0/elements/0/end","value":{"element_id":"Thin","site":1}}]}}));
    assert!(connected.unwrap_err().to_string().contains("cannot be connected"));
}

/// A picture that is set back in its frame leaves a part of it empty.
#[test]
fn a_picture_with_a_negative_crop_is_smaller_than_its_frame() {
    let deck = Deck::new().on(&slide_part(1), &(picture(2, "Photo", r#"<a:srcRect t="10000" b="-10000"/>"#, &boxed([100, 100, 200, 200]), "") + &picture(3, "Mirrored", r#"<a:srcRect l="-25000"/>"#, &boxed([400, 100, 200, 200]).replacen("<a:xfrm", r#"<a:xfrm flipH="1""#, 1), "")));
    let document = deck.open();
    // A tenth is cut at the top, and what is left is as high as nine tenths of the frame.
    let photo = element(&document, 1, "Photo");
    assert_eq!((place(photo), photo["crop"]["top"].as_f64(), photo["crop"]["bottom"].as_f64()), ([100.0, 100.0, 200.0, 180.0], Some(0.1), Some(0.0)));
    // The empty fifth on its left stands on the right of the mirrored one.
    assert_eq!(place(element(&document, 1, "Mirrored")), [400.0, 100.0, 160.0, 200.0]);
    assert!(kept(&document, "unchanged") == deck.bytes());
}

/// A shadow of the theme is no choice of the author. A page with more of them than can be drawn goes out without them, and says so.
#[test]
fn a_page_with_too_many_shadows_of_the_theme_is_exported_without_them() {
    let shadowed = style("0 accent1", "1 accent1", "3 accent1", "minor tx1");
    let deck = Deck::new().on(&slide_part(1), &(2..5).map(|id| shape(id, &format!("Area {id}"), &boxed([40, 40, 1200, 640]), &shadowed, &plain("Text"))).collect::<String>());
    let document = deck.open();
    assert_eq!(element(&document, 1, "Area 2")["visual"]["shadow"]["opacity"], 0.4);
    for format in ["png", "jpeg", "pdf"] {
        let output = execute_request(json!({"op":"export_static","document":document,"options":{"format":format,"page_indices":[0]}})).unwrap_or_else(|error| panic!("{format}: {error}"));
        let codes: Vec<_> = output["warnings"].as_array().unwrap().iter().map(|warning| warning["code"].as_str().unwrap()).collect();
        assert!(codes.contains(&"EFFECT_APPROXIMATION"), "{format}: {codes:?}");
    }
    execute_request(json!({"op":"sample_slide_pixel","document":document,"slide_id":document["deck"]["slides"][0]["id"],"x":60,"y":60})).unwrap();
}

// ---------------------------------------------------------------- edits

/// Only what an edit changed goes into the file. The rest stays with the style of the shape, and a color of the theme goes on naming it.
#[test]
fn an_edit_writes_only_what_it_changed() {
    let shadowed = style("2 accent1 shade=50000", "1 accent1", "3 accent1", "minor lt1");
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Box", &boxed([40, 40, 200, 100]), &shadowed, &plain("Text")), shape(3, "Light", &(boxed([300, 40, 200, 100]) + &solid(LIGHT)), &usual(), &plain("Text")),
        connector(4, "Line", &(frame([40, 300, 200, 100]) + &preset("line")), &style("1 accent2", "0 accent1", "0 accent1", "minor tx1")),
        connector(5, "Level", &(frame([40, 450, 200, 0]) + &preset("line")), &style("1 accent2", "0 accent1", "0 accent1", "minor tx1")),
        connector(6, "Straight", &(frame([300, 450, 200, 0]) + &preset("straightConnector1")), &style("1 accent2", "0 accent1", "0 accent1", "minor tx1")),
    ].concat());
    let document = deck.open();
    let slide = &document["deck"]["slides"][0]["id"];
    let start = boxed([40, 40, 200, 100]);
    let cases = [
        (json!({"op":"set_surface","slide_id":slide,"ids":["Box"],"surface":{"fill":"@accent3"}}), "Box", start.clone() + &solid("accent3")),
        (json!({"op":"set_surface","slide_id":slide,"ids":["Box"],"surface":{"stroke":"C00000"}}), "Box", start.clone() + &line("", &solid("C00000"))),
        (json!({"op":"set_surface","slide_id":slide,"ids":["Box"],"surface":{"stroke_width":4}}), "Box", start.clone() + &line("38100", "")),
        (json!({"op":"set_surface","slide_id":slide,"ids":["Box"],"surface":{"stroke_width":0}}), "Box", start.clone() + &line("", "<a:noFill/>")),
        (json!({"op":"set_effects","slide_id":slide,"ids":["Box"],"effects":{"shadow":null}}), "Box", start.clone() + "<a:effectLst/>"),
        (json!({"op":"set_surface","slide_id":slide,"ids":["Box"],"surface":{"opacity":0.5}}), "Box", start.clone() + &solid("accent1 alpha=50000")),
        (json!({"op":"set_frame","slide_id":slide,"id":"Box","frame":{"x":50,"y":60,"width":300,"height":200}}), "Box", boxed([50, 60, 300, 200])),
        (json!({"op":"set_surface","slide_id":slide,"ids":["Light"],"surface":{"opacity":0.5}}), "Light", boxed([300, 40, 200, 100]) + &solid("accent1 lumMod=20000 lumOff=80000 alpha=50000")),
        (json!({"op":"set_connector","slide_id":slide,"id":"Line","connector":{"color":"@accent2","stroke_width":3,"arrow":false}}), "Line", frame([40, 300, 200, 100]) + &preset("line") + &line("28575", "")),
        (json!({"op":"set_frame","slide_id":slide,"id":"Level","frame":{"x":60,"y":470,"width":200,"height":element(&document, 1, "Level")["height"]}}), "Level", frame([60, 470, 200, 0]) + &preset("line")),
    ];
    for (operation, name, expected) in cases {
        let step = operation.to_string();
        let bytes = kept(&edit(&document, json!([operation])), &step);
        assert_eq!(changed(&deck.bytes(), &bytes), [slide_part(1)], "{step}");
        assert_eq!(xml_of(&bytes, &slide_part(1), name), between(&xml_of(&deck.bytes(), &slide_part(1), name), "<p:spPr>", "</p:spPr>", &written(&expected)), "{step}");
        for other in ["Box", "Light", "Line", "Level"] { if other != name { assert_eq!(xml_of(&bytes, &slide_part(1), other), xml_of(&deck.bytes(), &slide_part(1), other), "{step}: {other}"); } }
    }
    // A turn stays with an element that the same save puts into a group. The place of a group is that of its content.
    for (path, value, expected) in [("rotation", json!(30.0), r#"rot="1800000""#), ("visual/flip_h", json!(true), r#"flipH="1""#)] {
        let turned = transaction(&document, json!([{"op":"add","path":format!("/deck/slides/0/elements/0/{path}"),"value":value}]))["document"].clone();
        let xml = xml_of(&saved(&grouped(&turned, &["Box", "Light"], 1.25)[0]), &slide_part(1), "Box");
        assert!(xml.contains(expected), "{xml}");
    }
    // A scaled group scales the lines and the texts of its shapes too, which have their width and their size from the style and the master.
    let [group, scaled] = grouped(&document, &["Box", "Light", "Line", "Level"], 1.25);
    assert_eq!([&group, &scaled].map(|document| (look(element(document, 1, "Box"))[3].as_f64(), look(element(document, 1, "Line"))[3].as_f64())), [(Some(2.0), Some(1.0)), (Some(2.5), Some(1.25))]);
    assert!(xml_of(&saved(&group), &slide_part(1), "Level").contains(r#"cy="0""#));
    // A straight connector without a height runs along the top of a higher frame, and is as level in the file as before.
    let higher = edit(&document, json!([{"op":"set_frame","slide_id":slide,"id":"Straight","frame":{"x":300,"y":450,"width":200,"height":60}}]));
    assert_eq!(element(&higher, 1, "Straight")["routing"]["points"], json!([[0.0, 0.0], [1.0, 0.0]]));
    assert!(changed(&deck.bytes(), &saved(&higher)).is_empty());
    // The text of a shape is written as any other text, and its look stays.
    let bytes = kept(&edit(&document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Box"],"style":{"bold":true}}])), "bold");
    assert_eq!(xml_of(&bytes, &slide_part(1), "Box"), xml_of(&deck.bytes(), &slide_part(1), "Box").replace(r#"<a:rPr lang="en-US"/>"#, r#"<a:rPr lang="en-US" b="1"/>"#));
}

/// A part of what is drawn only nearly cannot be changed, and all of it can be replaced.
#[test]
fn what_is_drawn_only_nearly_is_replaced_as_a_whole() {
    let pattern = format!(r#"<a:pattFill prst="pct20"><a:fgClr>{}</a:fgClr><a:bgClr>{}</a:bgClr></a:pattFill>"#, color("accent1"), color("bg1"));
    let striped = line("38100", &gradient(&[(0, "accent1"), (100_000, "accent2")], DOWN));
    let inner = format!(r#"<a:effectLst><a:innerShdw blurRad="63500" dist="50800" dir="2700000">{}</a:innerShdw></a:effectLst>"#, color("000000 alpha=50000"));
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Pattern", &(boxed([40, 40, 200, 100]) + &pattern + &line("", "<a:noFill/>")), "", &plain("Text")), shape(3, "Stripe", &(boxed([300, 40, 200, 100]) + &solid("accent3") + &striped), "", &plain("Text")),
        shape(4, "Inner", &(boxed([560, 40, 200, 100]) + &solid("accent3") + &line("", "<a:noFill/>") + &inner), "", &plain("Text")),
    ].concat());
    let result = open_result(&deck.bytes());
    let document = &result["document"];
    // The middle between half of 2F6DB5 and all of it for a recolored picture, and a gray for one whose colors are not known.
    let photo = |effect: &str| boxed([40, 200, 200, 100]) + &format!(r#"<a:blipFill><a:blip r:embed="rIdShape2">{effect}</a:blip><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#);
    let recolored = format!("<a:duotone>{}{}</a:duotone>", color("accent1 lumMod=50000"), color("accent1"));
    for (effect, fill, opacity) in [("", "757575", None), (r#"<a:alphaModFix amt="60000"/>"#, "757575", Some(0.6)), (recolored.as_str(), "235288", None)] {
        let photo = Deck::new().on(&slide_part(1), &shape(2, "Photo", &photo(effect), &usual(), &plain("Text"))).open();
        assert_eq!((&look(element(&photo, 1, "Photo"))[1], element(&photo, 1, "Photo")["visual"]["opacity"].as_f64()), (&json!(fill), opacity), "{effect}");
        let slide = &photo["deck"]["slides"][0]["id"];
        let bytes = kept(&edit(&photo, json!([{"op":"set_surface","slide_id":slide,"ids":["Photo"],"surface":{"stroke":"@accent2"}}])), "the line around a picture");
        assert!(xml_of(&bytes, &slide_part(1), "Photo").contains("<a:blipFill>"));
        let bytes = kept(&edit(&photo, json!([{"op":"set_surface","slide_id":slide,"ids":["Photo"],"surface":{"fill":"@accent2"}}])), "a color instead of a picture");
        assert!(!xml_of(&bytes, &slide_part(1), "Photo").contains("blipFill"));
    }
    // A fifth of 2F6DB5 and four fifths of white.
    assert_eq!((look(element(document, 1, "Pattern")), look(element(document, 1, "Stripe"))[3].as_f64()), (json!(["shape", "D5E2F0", null, 0.0]), Some(4.0)));
    let warnings = named(&result["warnings"], "SHAPE_STYLE_APPROXIMATED");
    assert!(warnings.len() == 1 && ["pattern fills", "gradient lines", "effects"].iter().all(|name| warnings[0].contains(name)), "{warnings:?}");
    assert_eq!(found(document, "SHAPE_STYLE_APPROXIMATED").map(|messages| messages.len()), [1, 1]);

    let slide = &document["deck"]["slides"][0]["id"];
    let surface = |id: &str, surface: Value| json!([{"op":"set_surface","slide_id":slide,"ids":[id],"surface":surface}]);
    assert!(refused(document, surface("Pattern", json!({"opacity":0.5}))).contains("drawn only nearly"));
    let bytes = kept(&edit(document, surface("Pattern", json!({"fill":"@accent2"}))), "a new fill");
    assert!(!xml_of(&bytes, &slide_part(1), "Pattern").contains("pattFill"));
    let bytes = kept(&edit(document, surface("Stripe", json!({"stroke_width":2}))), "the width of a gradient line");
    assert!(xml_of(&bytes, &slide_part(1), "Stripe").contains(r#"<a:ln w="19050"><a:gradFill rotWithShape="1">"#));
    let bytes = kept(&edit(document, surface("Stripe", json!({"stroke":"@accent2"}))), "the color of a gradient line");
    assert_eq!(xml_of(&bytes, &slide_part(1), "Stripe").matches("gradFill").count(), 0);
    let bytes = kept(&edit(document, json!([{"op":"set_effects","slide_id":slide,"ids":["Inner"],"effects":{"shadow":{"color":"000000","opacity":0.3,"blur":4,"distance":2,"angle":90}}}])), "another effect");
    assert!(xml_of(&bytes, &slide_part(1), "Inner").contains("innerShdw") && xml_of(&bytes, &slide_part(1), "Inner").contains("outerShdw"));
}

/// The deck has the colors and the direction of a gradient, and not whether it turns with its shape. It has the size and the color of a shadow, and not that it is
/// slanted. An edit of one of these values leaves everything else as PowerPoint wrote it. Two other values make another shadow.
#[test]
fn an_edit_of_a_gradient_or_a_shadow_keeps_what_only_the_file_says_about_it() {
    const OPEN: &str = r#"<a:gradFill flip="none" rotWithShape="0">"#;
    let filled = |way: &str| format!(r#"{OPEN}<a:gsLst><a:gs pos="0">{}</a:gs><a:gs pos="100000">{}</a:gs></a:gsLst>{way}</a:gradFill>"#, color("accent1"), color("accent2"));
    let slanting = r#"<a:lin ang="2700000" scaled="0"/><a:tileRect/>"#;
    let round = r#"<a:path path="circle"><a:fillToRect l="100000" t="100000"/></a:path><a:tileRect r="-100000" b="-100000"/>"#;
    let shadow = |size: &str, paint: &str| format!(r#"<a:outerShdw {size} sx="103000" sy="23000" kx="-1200000" algn="bl" rotWithShape="0">{}</a:outerShdw>"#, color(paint));
    let size = r#"blurRad="76200" dist="38100" dir="8100000""#;
    let mirror = r#"<a:reflection blurRad="6350" stA="52000" endA="300" endPos="35000" dist="19050" dir="5400000" sy="-100000" algn="bl" rotWithShape="0"/>"#;
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Slanting", &(boxed([40, 40, 400, 200]) + &filled(slanting)), "", ""), shape(3, "Round", &(boxed([480, 40, 400, 200]) + &filled(round)), "", ""),
        shape(4, "Shadow", &(boxed([40, 300, 200, 100]) + &solid("accent3") + "<a:effectLst>" + &shadow(size, "000000 alpha=40000") + "</a:effectLst>"), "", ""),
        shape(5, "Mirror", &(boxed([300, 300, 200, 100]) + &solid("accent3") + "<a:effectLst>" + mirror + "</a:effectLst>"), "", ""),
    ].concat());
    let document = deck.open();
    let edited = |name: &str, changes: Value| {
        let at = document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element| element["id"] == name).unwrap();
        let operations: Vec<_> = changes.as_object().unwrap().iter().map(|(path, value)| json!({"op":"replace","path":format!("/deck/slides/0/elements/{at}/visual/{path}"),"value":value})).collect();
        let step = format!("{name}: {changes}");
        let xml = xml_of(&kept(&transaction(&document, json!(operations))["document"], &step), &slide_part(1), name);
        assert_ne!(xml, xml_of(&deck.bytes(), &slide_part(1), name), "{step}");
        xml
    };
    for (name, way) in [("Slanting", slanting), ("Round", round)] {
        // The color of a stop, and its place.
        for (path, value) in [("gradient/stops/1/color", json!("C00000")), ("gradient/stops/0/offset", json!(0.2))] {
            let xml = edited(name, json!({path: value}));
            assert!(xml.contains(OPEN) && xml.contains(&(written(way) + "</a:gradFill>")), "{xml}");
        }
    }
    // A gradient that runs another way is the one of AISlide.
    let xml = edited("Slanting", json!({"gradient/angle":90.0}));
    assert!(xml.contains(r#"<a:gradFill rotWithShape="1">"#) && xml.contains(r#"<a:lin ang="5400000" scaled="1"/></a:gradFill>"#), "{xml}");
    let xml = edited("Round", json!({"gradient/center":[0.5, 0.5]}));
    assert!(xml.contains(r#"<a:gradFill rotWithShape="1">"#) && !xml.contains("tileRect"), "{xml}");

    let of = |xml: &str, name: &str| -> BTreeMap<String, String> {
        let wrapped = format!(r#"<x xmlns:a="a" xmlns:p="p" xmlns:r="r">{xml}</x>"#);
        let parsed = roxmltree::Document::parse(&wrapped).unwrap();
        let node = parsed.descendants().find(|node| node.tag_name().name() == name).unwrap();
        let attributes = node.attributes().map(|attribute| (attribute.name().to_owned(), attribute.value().to_owned())).collect();
        attributes
    };
    let with = |xml: &str, name: &str, changes: &[(&str, &str)]| { let mut all = of(xml, name); for (name, value) in changes { all.insert((*name).into(), (*value).into()); } all };
    let slanted = shadow(size, "accent1");
    assert_eq!(of(&edited("Shadow", json!({"shadow/color":"C00000"})), "outerShdw"), of(&slanted, "outerShdw"));
    assert_eq!(of(&edited("Shadow", json!({"shadow/blur":10.0})), "outerShdw"), with(&slanted, "outerShdw", &[("blurRad", "95250")]));
    assert_eq!(of(&edited("Mirror", json!({"reflection/start_opacity":0.3})), "reflection"), with(mirror, "reflection", &[("stA", "30000")]));
    // Another shadow is not slanted. This is also so where it happens to have the size of the old one, as the usual one of Studio has here after the
    // old one was taken off.
    let usual = json!({"color":"000000","opacity":0.3,"blur":8.0,"distance":4.0,"angle":45.0});
    for (changes, size) in [(json!({"shadow/blur":10.0, "shadow/angle":90.0}), ["95250", "5400000"]), (json!({"shadow":usual}), ["76200", "2700000"])] {
        assert_eq!(json!(of(&edited("Shadow", changes), "outerShdw")), json!({"algn":"ctr","blurRad":size[0],"dir":size[1],"dist":"38100","rotWithShape":"1"}));
    }
    let plain = of(&edited("Mirror", json!({"reflection/blur":2.0, "reflection/distance":8.0})), "reflection");
    assert_eq!([&plain["blurRad"], &plain["dist"], &plain["stPos"]], ["19050", "76200", "0"]);
}

/// SmartArt and an equation are not in the deck. They stay above the panel on which they stand, whatever else goes to another place.
#[test]
fn what_the_deck_does_not_have_stays_on_the_shape_that_it_stands_on() {
    let block = |id: u32, name: &str, paint: &str| shape(id, name, &(boxed([150, 180, 700, 400]) + &solid(paint)), "", "");
    let shapes = |foreign: String| [block(3, "Title", "accent1"), block(4, "Panel", "accent3"), foreign, block(5, "Label", "accent4")].concat();
    // From the lowest to the highest.
    let order = |bytes: &[u8], container: &str| {
        let package = Package::open(bytes.to_vec()).unwrap();
        let parsed = roxmltree::Document::parse(package.text(&slide_part(1)).unwrap()).unwrap();
        let tree = parsed.descendants().find(|node| node.tag_name().name() == container).unwrap();
        let named = |node: roxmltree::Node<'_, '_>| node.descendants().find(|node| node.tag_name().name() == "cNvPr").and_then(|node| node.attribute("name")).map(str::to_owned);
        tree.children().filter(|node| !["nvGrpSpPr", "grpSpPr", "extLst"].contains(&node.tag_name().name())).filter_map(named).collect::<Vec<_>>().join(" ")
    };
    let cases: [(&str, &[&str], &str); 9] = [
        ("the first one goes", &["Panel", "Label"], "Panel Foreign Label"),
        ("the panel goes", &["Title", "Label"], "Title Foreign Label"),
        ("the last one goes to the back", &["Label", "Title", "Panel"], "Label Title Panel Foreign"),
        ("the first one goes to the front", &["Panel", "Label", "Title"], "Panel Foreign Label Title"),
        // This is also what is left when the label goes below the panel. Nothing gets lost under a panel.
        ("the panel goes to the front", &["Title", "Label", "Panel"], "Title Label Panel Foreign"),
        ("the panel goes to the back", &["Panel", "Title", "Label"], "Panel Title Foreign Label"),
        ("another one comes between", &["Title", "New", "Panel", "Label"], "Title New Panel Foreign Label"),
        ("another one comes on top", &["Title", "Panel", "Label", "New"], "Title Panel Foreign Label New"),
        ("only another one is left", &["New"], "Foreign New"),
    ];
    let at = [200, 220, 600, 300];
    for foreign in [diagram(20, "Foreign", at), equation(20, "Foreign", at)] {
        let alone = Deck::new().on(&slide_part(1), &shapes(foreign.clone())).open();
        let within = Deck::new().on(&slide_part(1), &group(2, "Group", [100, 100, 800, 500], [100, 100, 800, 500], "", &shapes(foreign))).open();
        for (document, path, container) in [(&alone, "/slides/0/elements", "spTree"), (&within, "/slides/0/elements/0/children", "grpSp")] {
            assert_eq!(order(&kept(document, "unchanged"), container), "Title Panel Foreign Label");
            let elements = document["deck"].pointer(path).unwrap().as_array().unwrap();
            for (step, names, expected) in &cases {
                let next: Vec<_> = names.iter().map(|name| elements.iter().find(|element| element["id"] == *name).cloned().unwrap_or_else(|| { let mut new = elements[0].clone(); new["id"] = json!(name); new })).collect();
                let edited = transaction(document, json!([{"op":"replace","path":format!("/deck{path}"),"value":next}]))["document"].clone();
                assert_eq!(order(&kept(&edited, step), container), *expected, "{step}, {container}");
            }
        }
    }
}

/// A copy of a shape looks as the shape does, and a copy of a slide keeps the references to the theme.
#[test]
fn copies_keep_their_look() {
    let blend = gradient(&[(0, "accent2"), (100_000, "accent4")], DOWN);
    let deck = Deck::new().on(&slide_part(1), &[
        shape(2, "Box", &boxed([40, 40, 200, 100]), &usual(), &plain("Text")), shape(3, "Light", &(boxed([300, 40, 200, 100]) + &solid(LIGHT)), &style("3 accent2", "2 accent1", "3 accent1", "minor dk1"), &plain("Text")),
        shape(4, "Blend", &(boxed([560, 40, 200, 100]) + &blend), "", &plain("Text")),
    ].concat());
    let document = deck.open();
    let slide = &document["deck"]["slides"][0]["id"];
    let copied = execute_request(json!({"op":"edit_elements","document":document,"expected_revision":document["revision"],"slide_id":slide,"operations":[{"op":"duplicate","id":"Box","new_id":"Copy"},{"op":"duplicate","id":"Light","new_id":"Second"}]})).unwrap()["document"].clone();
    for (copy, source) in [("Copy", "Box"), ("Second", "Light")] {
        assert_eq!((look(element(&copied, 1, copy)), ink(element(&copied, 1, copy))), (look(element(&copied, 1, source)), ink(element(&copied, 1, source))));
        assert_eq!(element(&copied, 1, copy)["visual"], element(&copied, 1, source)["visual"]);
    }
    let bytes = kept(&copied, "copies of shapes");
    for name in ["Box", "Light"] { assert_eq!(xml_of(&bytes, &slide_part(1), name), xml_of(&deck.bytes(), &slide_part(1), name)); }
    // The clipboard has the colors of the theme as they are here. The first one of a gradient is that of the fill.
    let select = |slide: &Value, operation: Value, clipboard: &Value| execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":slide,"operation":operation,"clipboard":clipboard})).unwrap();
    let clipboard = select(slide, json!({"op":"copy","ids":["Blend"],"format":"keep_source_formatting"}), &Value::Null)["clipboard"].clone();
    let pasted = select(&document["deck"]["slides"][1]["id"], json!({"op":"paste","id_prefix":"p-","dx":0,"dy":0}), &clipboard)["transaction"]["document"].clone();
    let blend = pasted["deck"]["slides"][1]["elements"].as_array().unwrap().last().unwrap();
    assert_eq!((&blend["fill"], &blend["visual"]["gradient"]["stops"][0]["color"], &blend["visual"]["gradient"]["stops"][1]["color"]), (&json!("D9722E"), &json!("D9722E"), &json!("8B4BA0")));
    kept(&pasted, "a gradient on another slide");
    let copied = slides(&document, json!([{"op":"duplicate","slide_id":slide,"id":"copy"}]));
    let bytes = kept(&copied, "a copy of a slide");
    let package = Package::open(bytes).unwrap();
    assert_eq!(package.parts().iter().filter(|(path, _)| path.starts_with("ppt/slides/") && path.ends_with(".xml")).filter(|(path, _)| package.text(path).unwrap().contains(&usual())).count(), 2);
    // Both follow the theme.
    let mut theme = document["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("C2410C");
    let themed = with_deck(&copied, json!({"op":"set_master_theme","master_id":document["deck"]["design"]["masters"][0]["id"],"theme":theme}))["document"].clone();
    assert_eq!([1, 2].map(|slide| look(element(&themed, slide, "Light"))), [json!(["shape", "FBD5C6", "@accent2", 3.0]), json!(["shape", "FBD5C6", "@accent2", 3.0])]);
    kept(&themed, "a copy under another theme");
}

/// A link is that of a text and no part of the style that the text takes from its layout.
#[test]
fn a_text_with_a_link_follows_its_layout() {
    let run = |text: &str| format!(r#"<a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r>"#);
    let web = r#"<Relationship Id="rIdWeb" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.invalid/more" TargetMode="External"/></Relationships>"#;
    let link = r#"<a:hlinkClick r:id="rIdWeb"/>"#;
    let deck = Deck::new().with("ppt/slides/_rels/slide1.xml.rels", |xml| xml.replace("</Relationships>", web))
        .on(&slide_part(1), &(placeholder(2, "Title", r#"type="title""#, "", &paragraph("", link, "Linked")) + &placeholder(3, "Content", r#"idx="1""#, "", &(paragraph("", link, "First") + &paragraph(r#" b="1""#, link, "Second")))));
    let document = deck.open();
    for id in ["Title", "Content"] { let format = &element(&document, 1, id)["format"]; assert_eq!((&format["inherit_layout"], &format["hyperlink"]), (&json!(true), &json!("https://example.invalid/more")), "{id}"); }
    assert!(kept(&document, "unchanged") == deck.bytes());
    // It goes to another layout with the text, and takes the style from there.
    let moved = with_deck(&document, json!({"op":"assign_layout","slide_id":document["deck"]["slides"][0]["id"],"layout_id":layout(&document, 2)["id"]}))["document"].clone();
    assert_eq!((&element(&moved, 1, "Title")["format"]["hyperlink"], &element(&moved, 1, "Title")["format"]["inherit_layout"]), (&json!("https://example.invalid/more"), &json!(true)));
    kept(&moved, "another layout");
    let bytes = kept(&edit(&document, json!([{"op":"set_hyperlink","slide_id":document["deck"]["slides"][0]["id"],"id":"Title","link":null}])), "no link");
    assert_eq!(xml_of(&bytes, &slide_part(1), "Title"), xml_of(&deck.bytes(), &slide_part(1), "Title").replace(&written(link), "").replace("></a:rPr>", "/>"));

    // Where one word has a link, the text has none. The word keeps it when the others change, and in another layout.
    let runs = [run("See "), run("docs").replace("/><a:t>", &format!(">{link}</a:rPr><a:t>")), run(" for details")].concat();
    let deck = Deck::new().with("ppt/slides/_rels/slide1.xml.rels", |xml| xml.replace("</Relationships>", web)).on(&slide_part(1), &placeholder(3, "Content", r#"idx="1""#, "", &format!("<a:p>{runs}</a:p>")));
    let document = deck.open();
    assert_eq!((&element(&document, 1, "Content")["format"]["inherit_layout"], &element(&document, 1, "Content")["format"]["hyperlink"]), (&json!(true), &Value::Null));
    let mut paragraphs = element(&document, 1, "Content")["format"]["paragraphs"].clone();
    paragraphs[0]["runs"][2]["text"] = json!(" for more");
    let slide = &document["deck"]["slides"][0]["id"];
    let bytes = kept(&edit(&document, json!([{"op":"set_rich_text","slide_id":slide,"id":"Content","paragraphs":paragraphs}])), "other words");
    assert_eq!(xml_of(&bytes, &slide_part(1), "Content"), xml_of(&deck.bytes(), &slide_part(1), "Content").replace("for details", "for more"));
    let moved = with_deck(&document, json!({"op":"assign_layout","slide_id":slide,"layout_id":layout(&document, 2)["id"]}))["document"].clone();
    // That one has no place for it, so the text states the size that it had.
    let words = xml_of(&kept(&moved, "a word in another layout"), &slide_part(1), "Content");
    let linked: Vec<_> = words.split("<a:r>").skip(1).map(|run| (between_tags(run), run.contains(&written(link)))).collect();
    assert_eq!(linked, [("See ", false), ("docs", true), (" for details", false)], "{words}");
}
/// The text of a run.
fn between_tags(run: &str) -> &str { &run[run.find("<a:t>").unwrap() + 5..run.find("</a:t>").unwrap()] }

/// The template gives the date, the footer and the number their size on every slide, so that is said once and as information. The same texts in a deck
/// that AISlide made are checked one by one.
#[test]
fn small_dates_and_footers_of_an_opened_deck_are_one_finding() {
    let small = |id: u32, name: &str, attributes: &str| placeholder(id, name, attributes, "", &paragraph(r#" sz="900""#, "", "Small print"));
    let foot = |first: u32| small(first, "Date", r#"type="dt" sz="half" idx="10""#) + &small(first + 1, "Footer", r#"type="ftr" sz="quarter" idx="11""#);
    let deck = Deck::new().on(&slide_part(1), &(foot(4) + &text_box(9, "Note", &boxed([40, 40, 300, 60]), &paragraph(r#" sz="1000""#, "", "Small words")))).on(&slide_part(3), &foot(14));
    let document = deck.open();
    let check = |document: &Value| { let report = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0, 1, 2]}})).unwrap(); report["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "SMALL_TEXT").cloned().collect::<Vec<_>>() };
    let findings = check(&document);
    let [shared, own] = [0, 1].map(|index| findings.iter().find(|finding| (finding["severity"] == "warning") == (index == 1)).unwrap_or_else(|| panic!("{findings:?}")));
    assert_eq!(findings.len(), 2, "{findings:?}");
    assert_eq!((&shared["severity"], &shared["element_ids"], &shared["affected_page_indices"], &shared["page_index"]), (&json!("info"), &json!(["Date", "Footer"]), &json!([0, 2]), &json!(0)));
    assert!(shared["message"].as_str().unwrap().contains("go down to 12.0px, below the requested 16px floor"), "{shared}");
    assert_eq!(own["element_ids"], json!(["Note"]));
    // The bounds hold both: from the date to the footer.
    assert_eq!((shared["bounds"]["x"].as_f64(), shared["bounds"]["width"].as_f64()), (Some(DATE[0] as f64), Some((FOOTER[0] + FOOTER[2] - DATE[0]) as f64)));
}

// ---------------------------------------------------------------- groups that were resized

/// A shape that is turned clockwise about its middle.
fn turned(xml: &str, degrees: i64) -> String { assert!(xml.contains("<a:xfrm>")); xml.replacen("<a:xfrm>", &format!(r#"<a:xfrm rot="{}">"#, degrees * 60_000), 1) }

/// A group as PowerPoint leaves it when it was made half again as wide and half as high: the coordinates in it still begin at 1000, 1000. There are a
/// box, a line, words, a box that lies on its side, and a group that was resized before.
fn resized() -> Deck { resized_with("") }
fn resized_with(more: &str) -> Deck {
    let inner = group(10, "Inner", [1000, 1200, 200, 200], [0, 0, 100, 100], "", &shape(11, "Deep", &boxed([10, 20, 50, 40]), &usual(), &plain("Deep")));
    Deck::new().on(&slide_part(1), &group(8, "Group", [100, 100, 600, 200], [1000, 1000, 400, 400], "", &([
        shape(9, "Box", &boxed([1000, 1000, 200, 100]), &usual(), &plain("Text")), inner, text_box(12, "Words", &boxed([1200, 1300, 200, 100]), &plain("Words")),
        shape(13, "Side", &turned(&boxed([1250, 1075, 100, 50]), 90), &usual(), ""), connector(14, "Line", &(frame([1000, 1120, 400, 40]) + &preset("line")), &style("1 accent2", "0 accent1", "0 accent1", "minor tx1")),
    ].concat() + more)))
}
/// The size of a group within itself.
fn view(element: &Value) -> [f64; 2] { ["view_width", "view_height"].map(|name| (element[name].as_f64().unwrap() * 100.0).round() / 100.0) }
fn size(element: &Value) -> f64 { element["font_size"].as_f64().unwrap() }
fn selected(document: &Value, operation: Value) -> Value {
    execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"operation":operation})).unwrap_or_else(|error| panic!("{operation}: {error}"))["transaction"]["document"].clone()
}

/// PowerPoint stretches the frames in a group that is resized, at every depth, and leaves the texts and the lines in it as they are. An object
/// that lies on its side is stretched along its own height where the group gets wider. Apache POI draws such a file that way; PowerPoint was not
/// there to compare.
#[test]
fn a_resized_group_has_the_size_of_its_frame_within_itself() {
    let deck = resized();
    let document = deck.open();
    let at = |id: &str| place(element(&document, 1, id));
    assert_eq!((at("Group"), view(element(&document, 1, "Group"))), ([100.0, 100.0, 600.0, 200.0], [600.0, 200.0]));
    assert_eq!((at("Inner"), view(element(&document, 1, "Inner"))), ([0.0, 100.0, 300.0, 100.0], [300.0, 100.0]));
    assert_eq!([at("Box"), at("Deep"), at("Words"), at("Line")], [[0.0, 0.0, 300.0, 50.0], [30.0, 20.0, 150.0, 40.0], [300.0, 150.0, 300.0, 50.0], [0.0, 60.0, 600.0, 20.0]]);
    assert_eq!((at("Side"), element(&document, 1, "Side")["rotation"].as_f64()), ([425.0, 12.5, 50.0, 75.0], Some(90.0)));
    assert_eq!((["Box", "Deep", "Words"].map(|id| size(element(&document, 1, id))), look(element(&document, 1, "Box"))[3].as_f64(), look(element(&document, 1, "Line"))[3].as_f64()), ([24.0; 3], Some(2.0), Some(1.0)));
    assert!(kept(&document, "unchanged") == deck.bytes());

    // Each frame goes back among the coordinates of its group, and nothing else changes.
    let slide = &document["deck"]["slides"][0]["id"];
    let moved = |id: &str, [x, y, width, height]: [f64; 4]| json!([{"op":"set_frame","slide_id":slide,"id":id,"frame":{"x":x,"y":y,"width":width,"height":height}}]);
    for (name, to, expected) in [
        ("Box", [30.0, 10.0, 330.0, 60.0], boxed([1020, 1020, 220, 120])), ("Deep", [60.0, 30.0, 150.0, 50.0], boxed([20, 30, 50, 50])),
        ("Side", [410.0, 12.5, 80.0, 75.0], turned(&boxed([1220, 1075, 160, 50]), 90)), ("Side", [440.0, 22.5, 50.0, 75.0], turned(&boxed([1260, 1095, 100, 50]), 90)),
        ("Line", [30.0, 60.0, 570.0, 20.0], frame([1020, 1120, 380, 40]) + &preset("line")),
    ] {
        let bytes = kept(&edit(&document, moved(name, to)), name);
        assert_eq!(changed(&deck.bytes(), &bytes), [slide_part(1)], "{name}");
        let was = xml_of(&deck.bytes(), &slide_part(1), name);
        assert_eq!(xml_of(&bytes, &slide_part(1), "Group"), xml_of(&deck.bytes(), &slide_part(1), "Group").replace(&was, &between(&was, "<p:spPr>", "</p:spPr>", &written(&expected))), "{name}");
    }
    let bytes = kept(&edit(&document, moved("Group", [120.0, 110.0, 600.0, 200.0])), "a moved group");
    assert_eq!(xml_of(&bytes, &slide_part(1), "Group"), xml_of(&deck.bytes(), &slide_part(1), "Group").replacen(r#"<a:off x="952500" y="952500"/>"#, r#"<a:off x="1143000" y="1047750"/>"#, 1));

    // A turn from its side to upright and back. The frame that the model has stays, and the file gets the one that shows the same.
    let upright = transaction(&document, json!([{"op":"replace","path":"/deck/slides/0/elements/0/children/3/rotation","value":0.0}]))["document"].clone();
    assert_eq!(place(element(&upright, 1, "Side")), [425.0, 12.5, 50.0, 75.0]);
    kept(&transaction(&upright, json!([{"op":"replace","path":"/deck/slides/0/elements/0/children/3/rotation","value":90.0}]))["document"], "turned back");
    kept(&upright, "an upright object");
}

/// What PowerPoint does to a group with a table, an object that is turned askew, or a side of no length is not known, and one that was stretched
/// more one way than the other can lose an object that stands askew at its edge. Such a group stays as large within itself as in the file.
#[test]
fn a_resized_group_that_does_not_hold_its_content_is_drawn_scaled() {
    for (name, shapes, holds) in [
        ("a box askew in the middle", shape(9, "Askew", &turned(&boxed([1150, 1150, 100, 100]), 30), &usual(), ""), true),
        ("a box askew that is longer than the group", shape(9, "Askew", &turned(&boxed([990, 1190, 420, 20]), 30), &usual(), ""), false),
        ("one that lies on its side", shape(9, "Askew", &turned(&boxed([990, 1190, 420, 20]), 60), &usual(), ""), true),
        ("a table", table(9, "Table", [1000, 1000, 400, 100], "", ""), false),
        // One that lies outside of the group either way is not shown, and no reason to draw the others scaled.
        ("a box outside of the group", shape(9, "Askew", &boxed([1390, 1000, 60, 40]), &usual(), ""), true),
        ("an object that is not known", linked(9, "Askew", [1100, 1000, 100, 100]), true),
    ] {
        let deck = Deck::new().on(&slide_part(1), &group(8, "Group", [100, 100, 600, 200], [1000, 1000, 400, 400], "", &(shapes + &text_box(12, "Words", &boxed([1000, 1300, 200, 100]), &plain("Words")))));
        let document = deck.open();
        assert_eq!((view(element(&document, 1, "Group")), place(element(&document, 1, "Words"))), if holds { ([600.0, 200.0], [0.0, 150.0, 300.0, 50.0]) } else { ([400.0, 400.0], [0.0, 300.0, 200.0, 100.0]) }, "{name}");
        assert!(kept(&document, name) == deck.bytes(), "{name}");
        let words = edit(&document, json!([{"op":"set_text_style","slide_id":document["deck"]["slides"][0]["id"],"ids":["Words"],"style":{"bold":true}}]));
        kept(&words, name);
    }
}

/// A new object of a group stands among the coordinates that the group has in the file, also where the group was not resized: those of PowerPoint
/// begin where the group stands on the page.
#[test]
fn a_new_object_of_a_group_stands_where_the_deck_has_it() {
    let even = Deck::new().on(&slide_part(1), &group(8, "Group", [100, 100, 600, 200], [100, 100, 600, 200], "", &shape(9, "Box", &boxed([100, 100, 200, 100]), &usual(), &plain("Text"))));
    for (deck, start, scale) in [(even, [100, 100], [1.0, 1.0]), (resized(), [1000, 1000], [1.5, 0.5])] {
        let document = deck.open();
        let new = |id: &str, kind: &str| {
            let mut element = execute_request(json!({"op":"create_object","id":id,"kind":kind,"preset":if kind == "shape" { json!("rect") } else { Value::Null }})).unwrap();
            for (name, value) in [("x", 60.0), ("y", 50.0), ("width", 150.0), ("height", 40.0)] { element[name] = json!(value); }
            if kind != "line" { element["format"]["font_family"] = json!("@minor"); }
            element
        };
        for kind in ["shape", "text", "line"] {
            let added = transaction(&document, json!([{"op":"add","path":"/deck/slides/0/elements/0/children/-","value":new("New", kind)}]))["document"].clone();
            let bytes = kept(&added, kind);
            let [x, y] = [start[0] * 9525 + (60.0 / scale[0] * 9525.0) as i64, start[1] * 9525 + (50.0 / scale[1] * 9525.0) as i64];
            let package = Package::open(bytes).unwrap();
            assert!(package.text(&slide_part(1)).unwrap().contains(&format!(r#"<a:off x="{x}" y="{y}""#)), "{kind}: {x} {y}\n{}", package.text(&slide_part(1)).unwrap());
        }
        // Objects of the file go, and stand in another order, without a place of another one changing.
        let children = document["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().clone();
        let mut turned = children.clone();
        turned.push(new("New", "shape"));
        turned.reverse();
        for (name, next) in [("one less", children[1..].to_vec()), ("another order", turned)] {
            if next.is_empty() { continue; }
            let changed = transaction(&document, json!([{"op":"replace","path":"/deck/slides/0/elements/0/children","value":next}]))["document"].clone();
            let bytes = kept(&changed, name);
            for id in next.iter().map(|element| element["id"].as_str().unwrap()).filter(|id| *id != "New") { assert_eq!(xml_of(&bytes, &slide_part(1), id), xml_of(&deck.bytes(), &slide_part(1), id), "{name}: {id}"); }
        }
    }
}

/// Studio changes the frame of a group alone when its corner is dragged, and so does a patch. Everything in the group goes with it then, as with the
/// `resize` of a selection, and one undo gives all of it back.
#[test]
fn an_edit_of_the_frame_of_a_group_scales_what_is_in_it() {
    let drag = |document: &Value, path: &str, width: f64, height: f64| transaction(document, json!([{"op":"replace","path":format!("{path}/width"),"value":width},{"op":"replace","path":format!("{path}/height"),"value":height}]));
    let undone = |result: &Value| execute_request(json!({"op":"undo_transaction","document":result["document"],"expected_revision":result["document"]["revision"],"receipt":result["receipt"]})).unwrap()["document"].clone();
    let deck = resized();
    let document = deck.open();
    for (width, height, text) in [(900.0, 300.0, 36.0), (900.0, 200.0, 24.0), (450.0, 150.0, 18.0)] {
        let result = drag(&document, "/deck/slides/0/elements/0", width, height);
        assert_eq!(result["document"]["deck"], selected(&document, json!({"op":"resize","ids":["Group"],"x":100,"y":100,"width":width,"height":height}))["deck"], "{width}x{height}");
        assert_eq!((view(element(&result["document"], 1, "Group")), view(element(&result["document"], 1, "Inner")), size(element(&result["document"], 1, "Deep"))), ([width, height], [width / 2.0, height / 2.0], text));
        kept_scaled(&result["document"], "a dragged group");
        assert_eq!(undone(&result)["deck"], document["deck"]);
    }
    // The group in the group alone, and both at once.
    let result = drag(&document, "/deck/slides/0/elements/0/children/1", 150.0, 50.0);
    assert_eq!((view(element(&result["document"], 1, "Group")), view(element(&result["document"], 1, "Inner")), place(element(&result["document"], 1, "Deep")), size(element(&result["document"], 1, "Deep"))), ([600.0, 200.0], [150.0, 50.0], [15.0, 10.0, 75.0, 20.0], 12.0));
    kept_scaled(&result["document"], "a group in a group");

    // A text that would become too small keeps its size, and the frames alone change.
    let result = drag(&document, "/deck/slides/0/elements/0", 150.0, 50.0);
    assert_eq!((view(element(&result["document"], 1, "Group")), place(element(&result["document"], 1, "Box")), size(element(&result["document"], 1, "Box"))), ([150.0, 50.0], [0.0, 0.0, 75.0, 12.5], 24.0));
    kept_scaled(&result["document"], "a small group");
    assert_eq!(undone(&result)["deck"], document["deck"]);

    // So does every text of a group with one that the file protects, here for an equation. The number of a slide is no such text.
    let number = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Page </a:t></a:r><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-US"/><a:t>1</a:t></a:fld></a:p>"#;
    let equation = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Area </a:t></a:r><a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>x</m:t></m:r></m:oMath></a14:m></a:p>"#;
    for (first, text) in [(number, 12.0), (equation, 24.0)] {
        let document = Deck::new().on(&slide_part(1), &group(8, "Group", [100, 100, 600, 200], [100, 100, 600, 200], "", &(text_box(9, "First", &boxed([100, 100, 300, 100]), first) + &text_box(10, "Words", &boxed([400, 200, 300, 100]), &plain("Words"))))).open();
        let result = drag(&document, "/deck/slides/0/elements/0", 300.0, 100.0);
        assert_eq!((view(element(&result["document"], 1, "Group")), place(element(&result["document"], 1, "Words")), ["First", "Words"].map(|id| size(element(&result["document"], 1, id)))), ([300.0, 100.0], [150.0, 50.0, 150.0, 50.0], [text; 2]), "{first}");
        kept_scaled(&result["document"], first);
        assert_eq!(undone(&result)["deck"], document["deck"]);
    }

    // The same in a deck that AISlide made, where a group that nobody resizes keeps the size that it has within itself.
    let words = json!({"type":"text","id":"Words","x":20,"y":20,"width":300,"height":60,"text":"Words","font_size":24,"color":"202020","bold":false});
    let made = |x: i64, view: [i64; 2]| json!({"type":"group","id":format!("Group {x}"),"x":x,"y":100,"width":400,"height":200,"view_width":view[0],"view_height":view[1],"children":[words.as_object().unwrap().iter().map(|(key, value)| (key.clone(), if key == "id" { json!(format!("Words {x}")) } else { value.clone() })).collect::<serde_json::Map<_, _>>()]});
    let created = execute_request(json!({"op":"create_presentation","id":"made","title":"Made here","setup":{"design_preset":"none"}})).unwrap();
    let document = transaction(&created, json!([{"op":"add","path":"/deck/slides/0/elements/-","value":made(40, [400, 200])},{"op":"add","path":"/deck/slides/0/elements/-","value":made(500, [800, 400])}]))["document"].clone();
    let index = document["deck"]["slides"][0]["elements"].as_array().unwrap().len() - 2;
    let result = drag(&document, &format!("/deck/slides/0/elements/{index}"), 200.0, 100.0);
    assert_eq!([40, 500].map(|x| (view(element(&result["document"], 1, &format!("Group {x}"))), size(element(&result["document"], 1, &format!("Words {x}"))))), [([200.0, 100.0], 12.0), ([800.0, 400.0], 24.0)]);
    assert_eq!(undone(&result)["deck"], document["deck"]);
}

/// An object that stands on its side has its width along the height of its group. However the group is stretched, it gets wider as it is drawn where the
/// group does, and the file has it in the way of PowerPoint, which exchanges the sides of such an object as well.
#[test]
fn an_object_on_its_side_follows_a_group_that_is_stretched() {
    let document = resized().open();
    let slide = document["deck"]["slides"][0]["id"].clone();
    let side = |document: &Value| place(element(document, 1, "Side"));
    // It covers 75 by 50 px from 412.5, 25 on.
    assert_eq!(side(&document), [425.0, 12.5, 50.0, 75.0]);
    let wider = |width: f64| json!([{"op":"replace","path":"/deck/slides/0/elements/0/width","value":width}]);
    for (step, document) in [
        ("dragged", transaction(&document, wider(900.0))["document"].clone()),
        ("resized", selected(&document, json!({"op":"resize","ids":["Group"],"x":100,"y":100,"width":900,"height":200}))),
        ("with another frame", edit(&document, json!([{"op":"set_frame","slide_id":slide,"id":"Group","frame":{"x":100,"y":100,"width":900,"height":200}}]))),
    ] {
        assert_eq!((view(element(&document, 1, "Group")), side(&document)), ([900.0, 200.0], [650.0, -6.25, 50.0, 112.5]), "{step}");
        kept_scaled(&document, step);
    }
    // Here the texts would become too small, and the frames alone change.
    let narrow = transaction(&document, wider(150.0))["document"].clone();
    assert_eq!((view(element(&narrow, 1, "Group")), side(&narrow), size(element(&narrow, 1, "Box"))), ([150.0, 200.0], [87.5, 40.63, 50.0, 18.75], 24.0));
    kept_scaled(&narrow, "a narrow group");
    // A group with a table keeps the size of the file. Taken apart it leaves the object where it was drawn, and where it is without the table.
    let scaled = resized_with(&table(15, "Table", [1000, 1350, 200, 50], "", "")).open();
    assert_eq!((view(element(&scaled, 1, "Group")), side(&scaled)), ([400.0, 400.0], [250.0, 75.0, 100.0, 50.0]));
    let loose = selected(&scaled, json!({"op":"ungroup","ids":["Group"]}));
    assert_eq!(side(&loose), [525.0, 112.5, 50.0, 75.0]);
    kept_scaled(&loose, "a group taken apart");
}

/// PowerPoint measures a group by the frames of its objects, and that of an object on its side with its sides exchanged. What such an object covers may reach
/// over the edge of its group then, and over that of the page where the group stands there. A theme of Office has such groups.
#[test]
fn an_object_on_its_side_lies_where_its_frame_does_with_exchanged_sides() {
    // It has 20 by 200 px at its place. Its frame begins 90 px to the left of that, and it covers 41 px in width.
    let pencil = |id: u32, name: &str, left: i64, top: i64| shape(id, name, &turned(&boxed([left - 90, top + 90, 200, 20]), 84), &usual(), "");
    let content = pencil(10, "Pencil", 0, 0) + &shape(11, "Box", &boxed([100, 50, 200, 100]), &usual(), &plain("Text"));
    let deck = Deck::new().on(&slide_part(1), &(pencil(8, "Edge", 0, 400) + &group(9, "Group", [100, 100, 300, 200], [0, 0, 300, 200], "", &content)));
    let result = open_result(&deck.bytes());
    assert!(!result["warnings"].to_string().contains(&slide_part(1)), "{}", result["warnings"]);
    let document = &result["document"];
    let at = |document: &Value, id: &str| place(element(document, 1, id));
    assert_eq!([at(document, "Edge"), at(document, "Group"), at(document, "Pencil")], [[-90.0, 490.0, 200.0, 20.0], [100.0, 100.0, 300.0, 200.0], [-90.0, 90.0, 200.0, 20.0]]);
    assert!(kept(document, "unchanged") == deck.bytes());
    let slide = &document["deck"]["slides"][0]["id"];
    let framed = |id: &str, [x, y, width, height]: [f64; 4]| json!([{"op":"set_frame","slide_id":slide,"id":id,"frame":{"x":x,"y":y,"width":width,"height":height}}]);
    let bytes = kept(&edit(document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Box"],"style":{"bold":true}}])), "a text beside it");
    assert_eq!(xml_of(&bytes, &slide_part(1), "Pencil"), xml_of(&deck.bytes(), &slide_part(1), "Pencil"));
    // Out of the group it lies on the page in the same way.
    for (left, to) in [(100.0, 10.0), (0.0, -90.0)] {
        let loose = selected(&edit(document, framed("Group", [left, 100.0, 300.0, 200.0])), json!({"op":"ungroup","ids":["Group"]}));
        assert_eq!(at(&loose, "Pencil"), [to, 190.0, 200.0, 20.0]);
        kept(&loose, "a group taken apart");
    }
    kept(&edit(document, framed("Edge", [-90.0, 600.0, 200.0, 20.0])), "a move along the edge");
    assert!(refused(document, framed("Edge", [-92.0, 490.0, 200.0, 20.0])).contains("x -92 is below 0"));
}

/// A picture that the file only links to, and SmartArt. The model has neither.
fn linked(id: u32, name: &str, at: [i64; 4]) -> String { picture(id, name, "", &boxed(at), "").replace("r:embed=", "r:link=") }
fn diagram(id: u32, name: &str, at: [i64; 4]) -> String { between(&table(id, name, at, "", ""), "<a:graphicData uri=\"", "</a:graphicData>", "http://schemas.openxmlformats.org/drawingml/2006/diagram\">") }

/// A group with three objects that the model cannot have: a picture that is only linked, one that lies outside of the group, and SmartArt in a group within it.
/// Two boxes stand beside it.
fn partly(at: [i64; 4]) -> Deck {
    let inner = group(12, "Inner", [300, 20, 200, 160], [0, 0, 200, 160], "", &(diagram(13, "Diagram", [0, 0, 100, 80]) + &shape(14, "Deep", &boxed([20, 90, 160, 60]), &usual(), &plain("Deep"))));
    let objects = [shape(9, "Box", &(frame([0, 0, 120, 80]) + &preset("roundRect")), &usual(), &plain("Text")), linked(10, "Linked", [140, 0, 100, 80]), text_box(11, "Words", &boxed([0, 100, 280, 60]), &plain("Words")), inner, shape(15, "Far", &boxed([580, 20, 60, 40]), &usual(), "")].concat();
    let beside = |id: u32, name: &str, left: i64| shape(id, name, &boxed([left, 400, 200, 100]), &usual(), &plain(name));
    Deck::new().on(&slide_part(1), &(group(8, "Group", at, [0, 0, 600, 200], "", &objects) + &beside(16, "Left", 100) + &beside(17, "Right", 400)))
}

/// The names of what stands in a group of the first slide, in the order of the file.
fn standing(bytes: &[u8], name: &str) -> Vec<String> {
    let package = Package::open(bytes.to_vec()).unwrap();
    let document = roxmltree::Document::parse(package.text(&slide_part(1)).unwrap()).unwrap();
    let named = |node: roxmltree::Node<'_, '_>| node.descendants().find(|node| node.tag_name().name() == "cNvPr").map(|node| node.attribute("name").unwrap().to_owned());
    let group = document.descendants().find(|node| node.tag_name().name() == "grpSp" && named(*node).as_deref() == Some(name)).unwrap();
    group.children().filter(|node| !["nvGrpSpPr", "grpSpPr"].contains(&node.tag_name().name())).filter_map(named).collect()
}
fn unselected(document: &Value, operation: Value) -> String {
    execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"operation":operation})).map(|_| String::new()).unwrap_or_else(|error| error.to_string())
}

/// PowerPoint measures the insets of a text from the text rectangle of its form. A shape that gets another size or another form keeps them in the file,
/// however small it gets, and the padding that the deck measures from the frame goes with the form.
#[test]
fn a_shape_keeps_the_insets_of_its_text_in_another_size() {
    const KINDS: [&str; 9] = ["ellipse", "roundRect", "hexagon", "chevron", "homePlate", "rightArrow", "triangle", "diamond", "rect"];
    let settings = ["<a:bodyPr/>", r#"<a:bodyPr lIns="0" tIns="19050" rIns="38100" bIns="0" anchor="ctr"/>"#];
    let own = |bytes: &[u8], name: &str| { let xml = xml_of(bytes, &slide_part(1), name); xml[xml.find("<a:bodyPr").unwrap()..xml.find("<a:p>").unwrap()].to_owned() };
    for settings in settings {
        let shapes: String = KINDS.iter().enumerate().map(|(at, kind)| shape(8 + at as u32, kind, &(frame([20 + 245 * (at as i64 % 5), 20 + 180 * (at as i64 / 5), 230, 150]) + &preset(kind)), &usual(), &plain("Go")).replace("<a:bodyPr/>", settings)).collect();
        let deck = Deck::new().on(&slide_part(1), &shapes);
        let (document, bytes) = (deck.open(), deck.bytes());
        let slide = &document["deck"]["slides"][0]["id"];
        let padding = |document: &Value, kind: &str| ["left", "right", "top", "bottom"].map(|side| element(document, 1, kind)["format"]["padding"][side].as_f64().unwrap());
        for size in [[460, 300], [230, 60], [92, 150], [115, 75], [46, 30]] {
            let [width, height] = size;
            let framed = edit(&document, json!(KINDS.map(|kind| json!({"op":"set_frame","slide_id":slide,"id":kind,"frame":{"x":40,"y":340,"width":width,"height":height}}))));
            let dragged = transaction(&document, json!((0..KINDS.len()).flat_map(|at| [("x", 40), ("y", 340), ("width", width), ("height", height)].map(|(name, value)| json!({"op":"replace","path":format!("/deck/slides/0/elements/{at}/{name}"),"value":value}))).collect::<Vec<_>>()))["document"].clone();
            assert_eq!(framed["deck"], dragged["deck"], "{size:?}");
            let saved = kept(&framed, "another size");
            for kind in KINDS { assert_eq!(own(&saved, kind), own(&bytes, kind), "{kind} {size:?}"); }
        }
        // The text rectangle of a triangle begins at a quarter of its width.
        let larger = edit(&document, json!([{"op":"set_frame","slide_id":slide,"id":"triangle","frame":{"x":40,"y":340,"width":460,"height":300}}]));
        assert!((padding(&larger, "triangle")[0] - padding(&document, "triangle")[0] - 57.5).abs() < 0.01, "{:?}", padding(&larger, "triangle"));
        assert_eq!(padding(&larger, "ellipse"), padding(&document, "ellipse"));

        // So does one with another form, and with rounder corners.
        let formed = transaction(&document, json!([{"op":"replace","path":"/deck/slides/0/elements/8/preset","value":"ellipse"}]))["document"].clone();
        let rounder = edit(&document, json!([{"op":"set_shape_adjustment","slide_id":slide,"id":"roundRect","adjustment":{"name":"adj","value":50000}}]));
        for (edited, kind) in [(&formed, "rect"), (&rounder, "roundRect")] {
            assert_eq!(own(&kept(edited, kind), kind), own(&bytes, kind), "{kind}");
            assert!(padding(edited, kind)[0] > padding(&document, kind)[0] + 1.0, "{kind}: {:?}", padding(edited, kind));
        }

        // A padding that the same call sets is the one that counts, also where it is the old one.
        let old = &element(&document, 1, "ellipse")["format"]["padding"];
        let set = edit(&document, json!([{"op":"set_frame","slide_id":slide,"id":"ellipse","frame":{"x":40,"y":340,"width":460,"height":300}},{"op":"set_text_padding","slide_id":slide,"ids":["ellipse"],"padding":old}]));
        assert_eq!(padding(&set, "ellipse"), padding(&document, "ellipse"));
        assert_ne!(own(&kept(&set, "a padding"), "ellipse"), own(&bytes, "ellipse"));

        // In a group the frames go alone where the words would get too small.
        let [group, _] = grouped(&document, &["hexagon", "chevron"], 1.5);
        let at = group["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element| element["type"] == "group").unwrap();
        let small = transaction(&group, json!([{"op":"replace","path":format!("/deck/slides/0/elements/{at}/width"),"value":120},{"op":"replace","path":format!("/deck/slides/0/elements/{at}/height"),"value":30}]))["document"].clone();
        let saved = kept_scaled(&small, "a small group");
        for kind in ["hexagon", "chevron"] { assert_eq!(own(&saved, kind), own(&bytes, kind), "{kind} in a group"); }
    }
}

/// One object that the model cannot have is no reason to hide the others of its group. A single line names what is missing, the file keeps it where it is, and
/// it goes with the group when that gets another size.
#[test]
fn a_group_shows_the_rest_where_the_model_cannot_have_an_object() {
    for (at, view) in [([100, 100, 600, 200], [600.0, 200.0]), ([100, 100, 900, 200], [900.0, 200.0])] {
        let deck = partly(at);
        let result = open_result(&deck.bytes());
        let document = &result["document"];
        let ids = |document: &Value, group: &str| element(document, 1, group)["children"].as_array().unwrap().iter().map(|child| child["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!((ids(document, "Group"), ids(document, "Inner"), view_of(document)), (vec!["Box".to_owned(), "Words".into(), "Inner".into()], vec!["Deep".to_owned()], view));
        let lines: Vec<_> = result["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|line| line.contains("slide1.xml") && line.contains("retained")).collect();
        let [line] = lines.as_slice() else { panic!("{lines:?}") };
        for part in ["element Group: retained 3 unsupported objects (", "(Unsupported: element Linked: external or missing image)", "element Diagram: ", "element Far: invalid element geometry: x + width = ", "; the rest of the group is shown"] { assert!(line.contains(part), "{part}: {line}"); }
        for findings in found(document, "NATIVE_OBJECT_NOT_PREVIEWED") { let findings = findings.join(" "); assert!(["Linked", "Diagram", "Far"].iter().all(|name| findings.contains(name)), "{findings}"); }
        assert!(kept(document, "unchanged") == deck.bytes());

        // What is missing stays as it is, on what it stands on, whatever happens to the others.
        let slide = &document["deck"]["slides"][0]["id"];
        let children = element(document, 1, "Group")["children"].as_array().unwrap().clone();
        let mut new = children[0].clone();
        new["id"] = json!("New"); new["x"] = json!(150.0);
        let path = "/deck/slides/0/elements/0/children";
        let turned = json!([children[2], children[1], children[0]]);
        let resize = |width: f64, height: f64| selected(document, json!({"op":"resize","ids":["Group"],"x":100,"y":100,"width":width,"height":height}));
        for (name, edited, order) in [
            ("a text", edit(document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Words","Deep"],"style":{"bold":true}}])), ["Box", "Linked", "Words", "Inner", "Far"].as_slice()),
            ("a frame", edit(document, json!([{"op":"set_frame","slide_id":slide,"id":"Box","frame":{"x":30,"y":10,"width":90,"height":60}}])), &["Box", "Linked", "Words", "Inner", "Far"]),
            // The lowest one and the highest one change places. The missing ones stay below and above the words, which are where they were.
            ("another order", transaction(document, json!([{"op":"replace","path":path,"value":turned}]))["document"].clone(), &["Inner", "Linked", "Words", "Far", "Box"]),
            ("one less", transaction(document, json!([{"op":"remove","path":format!("{path}/1")}]))["document"].clone(), &["Box", "Linked", "Inner", "Far"]),
            ("one more", transaction(document, json!([{"op":"add","path":format!("{path}/-"),"value":new}]))["document"].clone(), &["Box", "Linked", "Words", "Inner", "Far", "New"]),
            ("a larger group", resize(view[0] * 1.2, 240.0), &["Box", "Linked", "Words", "Inner", "Far"]),
            ("a wider group", resize(view[0] * 1.25, 200.0), &["Box", "Linked", "Words", "Inner", "Far"]),
            ("a dragged group", transaction(document, json!([{"op":"replace","path":"/deck/slides/0/elements/0/width","value":450}]))["document"].clone(), &["Box", "Linked", "Words", "Inner", "Far"]),
            // The words would get too small, so the frames alone are stretched.
            ("a small group", transaction(document, json!([{"op":"replace","path":"/deck/slides/0/elements/0/width","value":150},{"op":"replace","path":"/deck/slides/0/elements/0/height","value":60}]))["document"].clone(), &["Box", "Linked", "Words", "Inner", "Far"]),
        ] {
            let bytes = kept_scaled(&edited, name);
            assert_eq!(standing(&bytes, "Group"), order, "{name}");
            for hidden in ["Linked", "Diagram", "Far"] { assert_eq!(xml_of(&bytes, &slide_part(1), hidden), xml_of(&deck.bytes(), &slide_part(1), hidden), "{name}: {hidden}"); }
            // The coordinates in the group stay those of the file, so its objects are stretched with its frame.
            for (group, inside) in [("Group", r#"<a:chExt cx="5715000" cy="1905000"/>"#), ("Inner", r#"<a:chExt cx="1905000" cy="1524000"/>"#)] { assert!(xml_of(&bytes, &slide_part(1), group).contains(inside), "{name}: {group}"); }
        }
        kept(&slides(document, json!([{"op":"duplicate","slide_id":slide,"id":"copy"}])), "a copy of the slide");
    }
}
fn view_of(document: &Value) -> [f64; 2] { view(element(document, 1, "Group")) }

/// The group is grouped with others and removed as a whole. It cannot be taken apart or copied, and no object comes into it or goes out of it, because what is
/// missing in the deck would be lost or stand elsewhere.
#[test]
fn a_group_that_misses_an_object_stays_together() {
    for at in [[100, 100, 600, 200], [100, 100, 900, 200]] {
        let deck = partly(at);
        let document = deck.open();
        let slide = &document["deck"]["slides"][0]["id"];
        let hidden = |bytes: &[u8], name: &str| for hidden in ["Linked", "Diagram", "Far"] { assert_eq!(xml_of(bytes, &slide_part(1), hidden), xml_of(&deck.bytes(), &slide_part(1), hidden), "{name}: {hidden}"); };
        for group in grouped(&document, &["Group", "Left"], 1.2) { hidden(&kept(&group, "a group around it"), "a group around it"); }
        // Other objects are grouped after an edit in this group: the slide is written anew then, and the group is patched in it.
        let bold = edit(&document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Words","Deep"],"style":{"bold":true}}]));
        let both = selected(&bold, json!({"op":"group","ids":["Left","Right"],"group_id":"Both"}));
        hidden(&kept(&both, "a group beside it"), "a group beside it");
        let wider = selected(&selected(&bold, json!({"op":"resize","ids":["Group"],"x":100,"y":100,"width":1080,"height":240})), json!({"op":"group","ids":["Left","Right"],"group_id":"Both"}));
        hidden(&kept_scaled(&wider, "a wider group with one beside it"), "a wider group with one beside it");

        let holds = "group Group holds Linked, Far, which AISlide cannot show and keeps in the PPTX. ";
        let apart = format!("{holds}The group cannot be taken apart");
        let copy = format!("{holds}A copy of the group would lack it, so duplicate its slide instead");
        for (operation, sentence) in [
            (json!({"op":"ungroup","ids":["Group"]}), &apart), (json!({"op":"copy","ids":["Group"],"format":"keep_source_formatting"}), &copy), (json!({"op":"cut","ids":["Group"],"format":"keep_source_formatting"}), &copy),
        ] { let error = unselected(&document, operation.clone()); assert!(error.contains(sentence.as_str()), "{operation}: {error}"); }
        let error = execute_request(json!({"op":"edit_elements","document":document,"expected_revision":document["revision"],"slide_id":slide,"operations":[{"op":"duplicate","id":"Group","new_id":"Copy"}]})).unwrap_err().to_string();
        assert!(error.contains(&copy), "{error}");
        // The group within it holds the SmartArt.
        let elements = "/deck/slides/0/elements";
        let moved = |from: &str, to: &str| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
            {"op":"replace","path":format!("{elements}/1/y"),"value":50}, {"op":"move","from":from,"path":to},
        ]}})).unwrap_err().to_string();
        for (from, to) in [("/1", "/0/children/0"), ("/0/children/0", "/1"), ("/0/children/2", "/1")] {
            let error = moved(&format!("{elements}{from}"), &format!("{elements}{to}"));
            assert!(error.contains(&format!("{holds}No object can be moved into the group or out of it")), "{from}: {error}");
        }

        // It can go while others are grouped.
        let alone = transaction(&document, json!([{"op":"replace","path":elements,"value":[element(&selected(&document, json!({"op":"group","ids":["Left","Right"],"group_id":"Both"})), 1, "Both")]}]));
        assert!(!Package::open(kept(&alone["document"], "a group instead of it")).unwrap().text(&slide_part(1)).unwrap().contains("Linked"));

        // Without the group nothing of it is left, unless something names what it holds.
        let gone = |document: &Value| request(document, json!({"op":"apply_operations","operations":[{"op":"remove_elements","slide_id":slide,"ids":["Group"]}]}));
        let bytes = kept(&gone(&document).unwrap()["document"], "without the group");
        assert!(!Package::open(bytes).unwrap().text(&slide_part(1)).unwrap().contains("Linked"));
        let timing = |shape: u32| format!(r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:set><p:cBhvr><p:cTn id="2" dur="1" fill="hold"/><p:tgtEl><p:spTgt spid="{shape}"/></p:tgtEl></p:cBhvr></p:set></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing></p:sld>"#);
        for (shape, stays) in [(10, true), (13, true), (17, false)] {
            let animated = deck.clone().replace(&slide_part(1), "</p:sld>", &timing(shape)).open();
            assert_eq!(gone(&animated).err().is_some_and(|error| error.contains("would leave a retained shape reference without its target")), stays, "{shape}");
        }
    }
}

/// The file keeps the measure of such a group for what is missing. So the group has that measure or the size of its frame within itself, whichever the next reading
/// gives it. With a table, and as a managed part, it is the measure, and the group is drawn scaled in another frame. An edit that asks for anything else is refused.
#[test]
fn a_group_that_misses_an_object_has_one_of_two_sizes_within_itself() {
    let resize = |id: &str, document: &Value| { let [x, y, width, height] = place(element(document, 1, id)); json!({"op":"resize","ids":[id],"x":x,"y":y,"width":width * 1.2,"height":height * 1.2}) };
    let drag = |document: &Value, at: usize, side: &str, value: f64| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/0/elements/{at}/{side}"),"value":value}]}}));
    let holds = |id: &str| format!("group {id} holds Linked, which AISlide cannot show and keeps in the PPTX. ");
    let with = |objects: &str| Deck::new().on(&slide_part(1), &group(8, "Group", [100, 100, 600, 200], [0, 0, 600, 200], "", &(linked(10, "Linked", [320, 0, 100, 80]) + objects))).open();

    let document = with(&(table(9, "Table", [0, 0, 300, 100], "", "") + &shape(11, "Box", &boxed([0, 120, 200, 60]), &usual(), &plain("Text"))));
    let error = unselected(&document, resize("Group", &document));
    assert!(error.contains(&(holds("Group") + "The group cannot be resized with a table in it")), "{error}");
    let dragged = drag(&document, 0, "width", 450.0).unwrap()["document"].clone();
    assert_eq!((place(element(&dragged, 1, "Group")), view_of(&dragged)), ([100.0, 100.0, 450.0, 200.0], [600.0, 200.0]));
    kept(&dragged, "a dragged group with a table");

    // This one would leave a group that gets lower. Drawn scaled it does not, but the file cannot have the size that another edit gave the group before.
    let document = with(&turned(&shape(9, "Turned", &boxed([100, 0, 200, 160]), &usual(), ""), 90));
    let lower = drag(&document, 0, "height", 180.0).unwrap()["document"].clone();
    assert_eq!((place(element(&lower, 1, "Group")), view_of(&lower)), ([100.0, 100.0, 600.0, 180.0], [600.0, 200.0]));
    kept(&lower, "a lower group");
    let larger = selected(&document, resize("Group", &document));
    kept_scaled(&larger, "a larger group");
    let error = drag(&larger, 0, "height", 216.0).unwrap_err().to_string();
    assert!(error.contains(&(holds("Group") + "The group and its content can only be resized together")), "{error}");

    let document = Deck::new().on(&slide_part(1), &shape(2, "Box", &boxed([40, 640, 200, 40]), &usual(), &plain("Text"))).open();
    let slide = document["deck"]["slides"][0]["id"].clone();
    let spec = json!({"version":1,"title":"A path","nodes":[{"id":"client","label":"Client","x":48,"y":160,"width":200,"height":96},{"id":"api","label":"API","x":560,"y":256,"width":220,"height":112}],"edges":[]});
    let mut package = Package::open(saved(&edit(&document, json!([{"op":"add_graph","slide_id":slide,"id":"path","spec":spec,"layout":{"x":64,"y":144,"width":800,"height":360}}])))).unwrap();
    let xml = package.text(&slide_part(1)).unwrap().to_owned();
    let (before, after) = xml.rsplit_once("</p:grpSp>").unwrap();
    package.replace_part(&slide_part(1), format!("{before}{}</p:grpSp>{after}", linked(900, "Linked", [10, 10, 40, 40])).into_bytes()).unwrap();
    let document = opened(&package.save().unwrap());
    let error = unselected(&document, resize("path", &document));
    assert!(error.contains(&(holds("path") + "The group can be resized after detach_part, which removes its record as a managed part")), "{error}");
    let dragged = drag(&document, 1, "width", 600.0).unwrap()["document"].clone();
    assert_eq!((place(element(&dragged, 1, "path")), view(element(&dragged, 1, "path"))), ([64.0, 144.0, 600.0, 360.0], [800.0, 360.0]));
    kept(&dragged, "a dragged part");
    let loose = execute_request(json!({"op":"detach_part","document":document,"expected_revision":document["revision"],"slide_id":slide,"id":"path"})).unwrap()["document"].clone();
    kept_scaled(&selected(&loose, resize("path", &loose)), "a larger group that was a part");
}

/// A group of which the model has nothing is not shown, as before, and neither is one with more objects than a deck has room for.
#[test]
fn a_group_without_anything_to_show_stays_hidden() {
    let inner = group(12, "Inner", [300, 20, 200, 160], [0, 0, 200, 160], "", &diagram(13, "Diagram", [0, 0, 100, 80]));
    let deck = Deck::new().on(&slide_part(1), &(group(8, "Group", [100, 100, 600, 200], [0, 0, 600, 200], "", &(linked(10, "Linked", [140, 0, 100, 80]) + &inner)) + &shape(16, "Left", &boxed([100, 400, 200, 100]), &usual(), "")));
    let result = open_result(&deck.bytes());
    assert_eq!(result["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().len(), 1);
    let lines: Vec<_> = result["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|line| line.contains("slide1.xml") && line.contains("retained")).collect();
    assert!(matches!(lines.as_slice(), [line] if line.ends_with("element Group: retained unsupported object (Unsupported: element Linked: external or missing image)")), "{lines:?}");
    assert!(kept(&result["document"], "a hidden group") == deck.bytes());

    // A slide has room for 256 objects. With one more the file opens in the first reading, which does not have the group.
    let many = |count: u32| (0..count).map(|index| shape(100 + index, &format!("Box {index}"), &boxed([i64::from(index % 40 * 30), i64::from(index / 40 * 20), 20, 10]), "", "")).collect::<String>();
    for (count, shown, reading) in [(253, 254, json!(2)), (254, 254, Value::Null)] {
        let deck = Deck::new().on(&slide_part(1), &(many(count) + &group(8, "Group", [100, 400, 600, 200], [0, 0, 600, 200], "", &(linked(9, "Linked", [140, 0, 100, 80]) + &shape(10, "One", &boxed([0, 0, 100, 80]), &usual(), "") + &shape(11, "Two", &boxed([300, 0, 100, 80]), &usual(), "")))));
        let result = open_result(&deck.bytes());
        assert_eq!((result["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().len(), &result["document"]["origin"]["reading"]), (shown, &reading), "{count}");
        assert_eq!(result["warnings"].to_string().contains("a document has no room for all of that"), reading.is_null(), "{count}");
        assert!(saved(&result["document"]) == deck.bytes(), "{count}");
    }
}

/// A shape needs no text body in a file, and those of other programs often have none. Moving one leaves it so. Words, a style or another size of its
/// text have to stand somewhere, so an edit that brings them writes a body, behind the style of the shape.
#[test]
fn a_shape_without_a_text_body_gets_one_when_it_needs_it() {
    let inside = shape(10, "Inside", &boxed([400, 100, 200, 100]), &usual(), "") + &text_box(11, "Words", &boxed([600, 200, 200, 100]), &plain("Words"));
    let bare = shape(9, "Bare", &boxed([100, 100, 200, 100]), &usual(), "").replace("</p:sp>", r#"<p:extLst><p:ext uri="{00000000-0000-0000-0000-000000000001}"/></p:extLst></p:sp>"#);
    let deck = Deck::new().on(&slide_part(1), &(bare + &group(8, "Group", [400, 100, 400, 200], [400, 100, 400, 200], "", &inside)));
    let document = deck.open();
    let slide = &document["deck"]["slides"][0]["id"];
    assert!(kept(&document, "unchanged") == deck.bytes());
    let has_body = |bytes: &[u8]| ["Bare", "Inside"].map(|name| xml_of(bytes, &slide_part(1), name).contains("</p:style><p:txBody>"));
    let moved = edit(&document, json!([{"op":"set_frame","slide_id":slide,"id":"Bare","frame":{"x":120,"y":100,"width":240,"height":80}}]));
    assert_eq!(has_body(&kept(&moved, "another place")), [false, false]);
    for (step, edited, bodies) in [
        ("words", edit(&document, json!([{"op":"set_rich_text","slide_id":slide,"id":"Bare","paragraphs":[{"runs":[{"text":"New words"}]}]}])), [true, false]),
        ("a style", edit(&document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Bare","Inside"],"style":{"bold":true}}])), [true, true]),
        ("a larger group", selected(&document, json!({"op":"resize","ids":["Group"],"x":400,"y":100,"width":600,"height":300})), [false, true]),
    ] { assert_eq!(has_body(&kept_scaled(&edited, step)), bodies, "{step}"); }
}

/// The definition of a managed part draws it in its own size, and a check compares the two. So a part whose corner was dragged keeps the size that it
/// has within itself, in the deck, in the file and when that is opened again, and it goes on as a part.
#[test]
fn a_managed_part_keeps_its_own_size_in_a_group_that_was_resized() {
    let document = Deck::new().on(&slide_part(1), &shape(2, "Box", &boxed([40, 640, 200, 40]), &usual(), &plain("Text"))).open();
    let mut spec = json!({"version":1,"title":"A path","nodes":[{"id":"client","label":"Client","x":48,"y":160,"width":200,"height":96},{"id":"api","label":"API","x":560,"y":256,"width":220,"height":112}],"edges":[]});
    let slide = |document: &Value| document["deck"]["slides"][0]["id"].clone();
    let state = |document: &Value| { let part = element(document, 1, "path"); let [_, _, width, height] = place(part); ([width, height], view(part), document["parts"][0]["stale"] == true) };
    let added = edit(&document, json!([{"op":"add_graph","slide_id":slide(&document),"id":"path","spec":spec,"layout":{"x":64,"y":144,"width":800,"height":360}}]));
    let dragged = transaction(&added, json!([{"op":"replace","path":"/deck/slides/0/elements/1/width","value":600}]))["document"].clone();
    assert_eq!([&added, &dragged].map(state), [([800.0, 360.0], [800.0, 360.0], false), ([600.0, 360.0], [800.0, 360.0], false)]);
    // The file is read as a file with this part before it gets the record that names the part.
    let bytes = kept(&dragged, "a dragged part");
    let reopened = opened(&bytes);
    assert_eq!(state(&reopened), state(&dragged));
    assert!(kept(&reopened, "a part unchanged") == bytes);
    spec["nodes"][0]["label"] = json!("Browser");
    let updated = edit(&reopened, json!([{"op":"update_graph","slide_id":slide(&reopened),"id":"path","spec":spec}]));
    assert_eq!((state(&updated).0, state(&updated).2), ([600.0, 360.0], false));
    assert_eq!(state(&opened(&kept_scaled(&updated, "an updated part"))), state(&updated));
    // A group that is no part any more has the size of its frame, as any other.
    let loose = execute_request(json!({"op":"detach_part","document":reopened,"expected_revision":reopened["revision"],"slide_id":slide(&reopened),"id":"path"})).unwrap()["document"].clone();
    assert_eq!((state(&loose).0, state(&loose).1, loose["parts"].as_array().map_or(0, Vec::len)), ([600.0, 360.0], [600.0, 360.0], 0));
    kept_scaled(&loose, "a part that is none any more");
}

// ---------------------------------------------------------------- background graphics, and what stays as it was

/// `showMasterSp="0"` on a slide hides what stands on its layout and its master, and on a layout what stands on the master. Apache POI reads it
/// that way; PowerPoint was not there to compare.
#[test]
fn a_slide_without_background_graphics_shows_those_of_its_layout_neither() {
    let red = shape(20, "Red", &(boxed([0, 0, 200, 200]) + &solid("FF0000") + &line("", "<a:noFill/>")), "", "");
    let blue = shape(21, "Blue", &(boxed([400, 0, 200, 200]) + &solid("0000FF") + &line("", "<a:noFill/>")), "", "");
    let hidden = r#"<p:sld showMasterSp="0" "#;
    let deck = Deck::new().with(MASTER, |xml| xml.replace("</p:spTree>", &(red + "</p:spTree>"))).on(&layout_part(1), &blue).on(&layout_part(4), &blue).replace(&layout_part(4), "<p:sldLayout ", r#"<p:sldLayout showMasterSp="0" "#)
        .replace(&slide_part(2), "<p:sld ", hidden).laid_out(3, 4);
    let document = deck.open();
    assert_eq!([0, 1, 2].map(|slide| document["deck"]["slides"][slide]["hide_master_graphics"] == true), [false, true, false]);
    let pixels = |slide: usize| {
        let result = execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[slide],"max_dimension":1280}})).unwrap();
        let bytes = STANDARD.decode(result["images"][0]["base64"].as_str().unwrap()).unwrap();
        let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
        [image.get_pixel(100, 100).0, image.get_pixel(500, 100).0]
    };
    let (red, blue, white) = ([255, 0, 0], [0, 0, 255], [255, 255, 255]);
    assert_eq!([0, 1, 2].map(pixels), [[red, blue], [white, white], [white, blue]]);
    assert!(kept(&document, "unchanged") == deck.bytes());
}

/// So the slides that AISlide makes without background graphics must not stand on a layout that has some. The places of a layout do not count:
/// a slide has what stands in them itself.
#[test]
fn no_slide_of_aislide_hides_a_layout_with_shapes() {
    let presets: Vec<Value> = execute_request(json!({"op":"design_presets"})).unwrap().as_array().unwrap().iter().map(|preset| preset["id"].clone()).collect();
    let mut hiding = 0;
    for setup in std::iter::once(json!({"design_preset":"none"})).chain(presets.into_iter().map(|id| json!({"design_preset":id}))) {
        let document = execute_request(json!({"op":"create_presentation","id":"own","title":"Own","setup":setup})).unwrap();
        let document = slides(&document, json!([{"op":"insert","id":"blocks","title":"Blocks"},{"op":"insert","id":"pattern","title":"Pattern"},{"op":"insert","id":"source","title":"Source"}]));
        let document = edit(&document, json!([
            {"op":"compose_slide","slide_id":"blocks","id":"a","spec":{"title":"Blocks","blocks":[{"kind":"callout","text":"Note"}]}},
            {"op":"compose_slide","slide_id":"pattern","id":"b","spec":{"title":"Pattern","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":"One sentence"}}}},
            {"op":"add_elements","slide_id":"source","elements":[{"type":"text","id":"words","x":96,"y":96,"width":600,"height":80,"text":"Words","font_size":24,"color":"@dk1","bold":false}]},
        ]));
        for slide in document["deck"]["slides"].as_array().unwrap().iter().filter(|slide| slide["hide_master_graphics"] == true) {
            hiding += 1;
            let layouts = document["deck"]["design"]["layouts"].as_array().cloned().unwrap_or_default();
            let layout = layouts.iter().find(|layout| layout["id"] == slide["layout_id"]).or(layouts.first());
            let shapes = layout.map_or(0, |layout| layout["elements"].as_array().unwrap().iter().filter(|element| element["format"]["placeholder"].is_null()).count());
            assert_eq!(shapes, 0, "{setup} {}", slide["id"]);
        }
    }
    assert!(hiding > 0);
}

/// The document says which reading of its file it has, where that makes a difference. AISlide states everything it writes, so its own files
/// have no such mark and are read as before.
#[test]
fn only_a_file_from_elsewhere_carries_the_mark_of_the_second_reading() {
    let own = open_result(&shell().clone().save().unwrap());
    assert_eq!(own["document"]["origin"].get("reading"), None);
    for code in ["SHAPE_STYLE_APPROXIMATED", "BACKGROUND_APPROXIMATED", "PAGE_SIZE_APPROXIMATED"] { assert!(named(&own["warnings"], code).is_empty(), "{}", own["warnings"]); }
    let mut document = Deck::new().open();
    assert_eq!(document["origin"]["reading"], 2);
    document["origin"]["reading"] = json!(4);
    let error = execute_request(json!({"op":"export_presentation","document":document})).unwrap_err().to_string();
    assert!(error.contains("open it with the version that saved it"), "{error}");
}


/// An object in two forms, as Office writes what older programs do not know: the object itself, and what they show instead of it. Both have one number.
fn two_forms(needs: &str, space: &str, own: &str, other: &str) -> String {
    format!(r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:{needs}="{space}" Requires="{needs}">{own}</mc:Choice><mc:Fallback>{other}</mc:Fallback></mc:AlternateContent>"#)
}
fn equation(id: u32, name: &str, at: [i64; 4]) -> String {
    let formula = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Area </a:t></a:r><a14:m><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>x</m:t></m:r></m:oMath></a14:m></a:p>"#;
    two_forms("a14", "http://schemas.microsoft.com/office/drawing/2010/main", &text_box(id, name, &boxed(at), formula), &text_box(id, name, &boxed(at), &plain(" ")))
}
fn ink_of(id: u32, name: &str, at: [i64; 4]) -> String {
    let strokes = format!(r#"<p:contentPart p14:bwMode="auto" r:id="rIdShape2"><p14:nvContentPartPr><p14:cNvPr id="{id}" name="{name}"/><p14:cNvContentPartPr/><p14:nvPr/></p14:nvContentPartPr>{}</p:contentPart>"#, frame(at).replace("a:xfrm", "p14:xfrm"));
    two_forms("p14", "http://schemas.microsoft.com/office/powerpoint/2010/main", &strokes, &picture(id, name, "", &boxed(at), ""))
}
fn newer_chart(id: u32, name: &str, at: [i64; 4]) -> String {
    let chart = between(&table(id, name, at, "", ""), "<a:graphicData uri=\"", "</a:graphicData>", r#"http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:chart xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex" r:id="rIdShape2"/>"#);
    two_forms("cx1", "http://schemas.microsoft.com/office/drawing/2015/9/8/chartex", &chart, &picture(id, name, "", &boxed(at), ""))
}
/// What the first slide of a file has in two forms, as it is written there.
fn forms(bytes: &[u8]) -> Vec<String> {
    let package = Package::open(bytes.to_vec()).unwrap();
    let xml = package.text(&slide_part(1)).unwrap();
    let document = roxmltree::Document::parse(xml).unwrap();
    document.descendants().filter(|node| node.tag_name().name() == "AlternateContent").map(|node| xml[node.range()].to_owned()).collect()
}

/// An equation, ink and a chart of a newer kind stay in the file as they are, and everything around them can be edited. The preview and the change of the page
/// name them.
#[test]
fn an_object_in_two_forms_stays_and_leaves_the_rest_of_its_slide_to_edits() {
    let beside = shape(8, "Left", &boxed([100, 400, 200, 100]), &usual(), &plain("Left")) + &text_box(9, "Right", &boxed([400, 400, 300, 60]), &plain("Right"));
    let place = [700, 100, 300, 120];
    for (kind, objects, names) in [
        ("a text with an equation", equation(20, "Formula", place), vec!["Formula"]), ("ink", ink_of(21, "Strokes", place), vec!["Strokes"]), ("a chart of a newer kind", newer_chart(22, "Boxes", place), vec!["Boxes"]),
        ("ink", equation(20, "Formula", [100, 100, 300, 120]) + &ink_of(21, "Strokes", place) + &newer_chart(22, "Boxes", [700, 300, 300, 200]), vec!["Formula", "Strokes", "Boxes"]),
    ] {
        let deck = Deck::new().on(&slide_part(1), &(beside.clone() + &objects));
        let bytes = deck.bytes();
        let result = open_result(&bytes);
        let document = &result["document"];
        assert!(result["warnings"].as_array().unwrap().iter().any(|line| line.as_str().unwrap().contains(&format!("retained unsupported object (Unsupported: {kind}, which the file keeps in two forms)"))), "{}", result["warnings"]);
        for findings in found(document, "NATIVE_OBJECT_NOT_PREVIEWED") { let findings = findings.join(" "); assert!(names.iter().all(|name| findings.contains(name)), "{names:?}: {findings}"); }
        assert_eq!(kept(document, "unchanged"), bytes);
        let same = forms(&bytes);
        assert_eq!(same.len(), names.len());

        let slide = document["deck"]["slides"][0]["id"].clone();
        let mut new = element(document, 1, "Left").clone();
        new["id"] = json!("New"); new["y"] = json!(560);
        let resized = |mode: &str| execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":960,"height":540,"mode":mode})).unwrap();
        let font = document["deck"]["design"]["theme"]["fonts"]["minor"].clone();
        let asked = |mut request: Value| { request["document"] = document.clone(); request["expected_revision"] = document["revision"].clone(); execute_request(request).unwrap_or_else(|error| panic!("{error}"))["document"].clone() };
        for (step, edited) in [
            ("words", asked(json!({"op":"replace_text_content","slide_id":slide,"id":"Right","text":"Other words"}))),
            ("a frame", edit(document, json!([{"op":"set_frame","slide_id":slide,"id":"Left","frame":{"x":120,"y":420,"width":220,"height":110}}]))),
            ("one less", edit(document, json!([{"op":"remove_elements","slide_id":slide,"ids":["Left"]}]))),
            ("one more", edit(document, json!([{"op":"add_elements","slide_id":slide,"elements":[new]}]))),
            ("another font", asked(json!({"op":"replace_font","from":font,"to":"Verdana"}))),
            ("another page", resized("scale")["document"].clone()),
            ("a copy of the slide", slides(document, json!([{"op":"duplicate","slide_id":slide,"id":"copy"}]))),
        ] { assert_eq!(forms(&kept_scaled(&edited, step)), same, "{kind}: {step}"); }
        // The other design brings a master and layouts of its own.
        let other = saved(&with_deck(document, json!({"op":"apply_design_preset","preset_id":"trust"}))["document"]);
        assert_eq!((forms(&other), &element(&opened(&other), 1, "Right")["text"]), (same.clone(), &json!("Right")), "{kind}: another design");
        for group in grouped(document, &["Left", "Right"], 1.5) { assert_eq!(forms(&saved(&group)), same, "{kind}: a group"); }

        let left: Vec<Value> = resized("scale")["render_warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "NATIVE_OBJECT_NOT_RESIZED" && warning["scope"] == "slide").cloned().collect();
        let [warning] = left.as_slice() else { panic!("{kind}: {left:?}") };
        let message = warning["message"].as_str().unwrap();
        assert!(warning["page_index"] == 0 && warning["scope"] == "slide" && message.contains(" on slide 1 ") && names.iter().all(|name| message.contains(name)), "{warning}");
        assert!(resized("keep")["render_warnings"].as_array().is_none_or(|warnings| warnings.iter().all(|warning| warning["code"] != "NATIVE_OBJECT_NOT_RESIZED")), "{kind}: a page that grows around its content moves nothing");
    }
}

/// An object of a layout or a master is on all of its slides. The change of the page names it once, with the place where PowerPoint has it.
#[test]
fn what_keeps_its_size_on_a_layout_or_a_master_is_named_with_its_place() {
    let more = |path: &str, deck: Deck, objects: &str| deck.with(path, |xml| xml.replace("</p:spTree>", &format!("{objects}</p:spTree>")));
    let deck = more(&layout_part(1), Deck::new().on(&slide_part(3), &equation(20, "Formula", [700, 100, 300, 120])), &equation(40, "Mark", [900, 20, 200, 60]));
    let deck = more(MASTER, deck, &(equation(41, "Seal", [20, 20, 200, 60]) + &equation(42, "Sign", [240, 20, 200, 60])));
    let document = deck.open();
    let id = |value: &Value| value["id"].as_str().unwrap().to_owned();
    let (layout, master) = (id(layout(&document, 1)), &document["deck"]["design"]["masters"][0]);
    let named = |name: &str, kind: &str, id: &str| format!("on {kind} '{name}' ({id})");
    let one = "is not read by AISlide, so it keeps the place and the size that it had; move and resize it in PowerPoint";
    let page = request(&document, json!({"op":"resize_canvas","width":960,"height":540,"mode":"scale"})).unwrap();
    let said: Vec<_> = page["render_warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "NATIVE_OBJECT_NOT_RESIZED").map(|warning| ["page_index", "element_id", "scope", "message"].map(|key| warning[key].clone())).collect();
    assert_eq!(said, [
        [json!(0), json!("Mark"), json!(format!("layout:{layout}")), json!(format!("Mark {} {one}", named("Content", "layout", &layout)))],
        [json!(0), json!(""), json!(format!("master:{}", id(master))), json!(format!("Seal, Sign {} are not read by AISlide, so they keep the places and the sizes that they had; move and resize them in PowerPoint", named(master["name"].as_str().unwrap(), "master", &id(master))))],
        [json!(2), json!("Formula"), json!("slide"), json!(format!("Formula on slide 3 {one}"))],
        // No slide uses the other layout, which has a place for a picture.
        [json!(0), json!("Picture Placeholder"), json!("layout:layout-2"), json!(format!("Picture Placeholder {}, which no slide uses, {one}", named("Picture", "layout", "layout-2")))],
    ]);
}

/// The page changes for a layout and a master that no slide uses as well, and somebody may take the layout later.
#[test]
fn what_keeps_its_size_on_an_unused_layout_or_master_is_named_as_well() {
    let more = |path: &str, deck: Deck, objects: &str| deck.with(path, |xml| xml.replace("</p:spTree>", &format!("{objects}</p:spTree>")));
    let deck = more(&layout_part(2), Deck::new().laid_out(1, 1), &equation(40, "Mark", [900, 20, 200, 60]));
    let deck = more("ppt/slideMasters/slideMaster2.xml", deck, &equation(41, "Seal", [20, 20, 200, 60]));
    let document = deck.open();
    let (unused, master) = (layout(&document, 2), &document["deck"]["design"]["masters"][1]);
    assert!(document["deck"]["slides"].as_array().unwrap().iter().all(|slide| slide["layout_id"] != unused["id"]));
    let page = request(&document, json!({"op":"resize_canvas","width":960,"height":540,"mode":"scale"})).unwrap();
    let said: Vec<_> = page["render_warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "NATIVE_OBJECT_NOT_RESIZED").map(|warning| ["page_index", "element_id", "scope", "message"].map(|key| warning[key].clone())).collect();
    let (one, more) = ("is not read by AISlide, so it keeps the place and the size that it had; move and resize it in PowerPoint", "are not read by AISlide, so they keep the places and the sizes that they had; move and resize them in PowerPoint");
    let [layout_id, master_id] = [unused, master].map(|value| value["id"].as_str().unwrap());
    assert_eq!(said, [
        [json!(0), json!(""), json!(format!("layout:{layout_id}")), json!(format!("Mark, Picture Placeholder on layout '{}' ({layout_id}), which no slide uses, {more}", unused["name"].as_str().unwrap()))],
        [json!(0), json!("Seal"), json!(format!("master:{master_id}")), json!(format!("Seal on master '{}' ({master_id}), which no slide uses, {one}", master["name"].as_str().unwrap()))],
    ]);
}

/// The second master has a theme of its own, and its slides take their fonts from there.
#[test]
fn another_font_goes_to_the_themes_of_all_masters() {
    let document = Deck::new().laid_out(2, 5).open();
    let fonts = |document: &Value| [&document["deck"]["design"]["theme"], &document["deck"]["design"]["masters"][1]["theme"]].map(|theme| theme["fonts"]["minor"].clone());
    let [font, second] = fonts(&document);
    assert_eq!(font, second);
    let edited = execute_request(json!({"op":"replace_font","document":document,"expected_revision":document["revision"],"from":font,"to":"Verdana"})).unwrap()["document"].clone();
    assert_eq!(fonts(&edited), ["Verdana", "Verdana"]);
    let package = Package::open(kept(&edited, "another font of both themes")).unwrap();
    for path in [THEME, OTHER_THEME] { assert!(package.text(path).unwrap().contains(r#"typeface="Verdana""#), "{path}"); }
}

/// The same within a group, which shows its other objects and scales all of them.
#[test]
fn a_group_with_an_object_in_two_forms_shows_the_rest() {
    let inside = shape(9, "Box", &boxed([0, 0, 200, 100]), &usual(), &plain("Text")) + &equation(20, "Formula", [250, 0, 300, 100]);
    let deck = Deck::new().on(&slide_part(1), &group(8, "Group", [100, 100, 600, 200], [0, 0, 600, 200], "", &inside));
    let bytes = deck.bytes();
    let document = deck.open();
    assert_eq!(element(&document, 1, "Group")["children"].as_array().unwrap().iter().map(|child| child["id"].as_str().unwrap()).collect::<Vec<_>>(), ["Box"]);
    assert_eq!(kept(&document, "unchanged"), bytes);
    let slide = document["deck"]["slides"][0]["id"].clone();
    let larger = selected(&document, json!({"op":"resize","ids":["Group"],"x":100,"y":100,"width":900,"height":300}));
    let page = execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":960,"height":540,"mode":"scale"})).unwrap();
    assert!(page["render_warnings"].as_array().is_none_or(|warnings| warnings.iter().all(|warning| warning["code"] != "NATIVE_OBJECT_NOT_RESIZED" || warning["scope"] != "slide")), "the group scales it: {}", page["render_warnings"]);
    for (step, edited) in [("words", edit(&document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Box"],"style":{"bold":true}}]))), ("a larger group", larger), ("another page", page["document"].clone())] {
        assert_eq!(forms(&kept_scaled(&edited, step)), forms(&bytes), "{step}");
    }
}

/// LibreOffice gives the title and the outline of a layout no index, so both have the first one. The model has one placeholder for each index: the second is left
/// out with a word about it, stays in the file, and its slides are read and edited all the same.
#[test]
fn placeholders_that_share_an_index_and_very_high_ones_do_not_keep_a_file_closed() {
    for (index, reason) in [("", "another placeholder with the index 0"), (r#"idx="1001""#, "a placeholder with an index above 255"), (r#"idx="4294967295""#, "a placeholder with an index above 255")] {
        let title = placeholder(2, "Title", r#"type="title""#, "", &plain("Click to edit"));
        let outline = |properties: &str, text: &str| placeholder(3, "Outline", index, properties, text);
        let deck = Deck::new().on(&layout_part(1), &(title.clone() + &outline(&boxed(BODY), &plain("Click to edit the outline"))))
            .on(&slide_part(1), &(placeholder(2, "Title", r#"type="title""#, "", &plain("The title")) + &outline("", &(plain("One") + &plain("Two")))));
        let bytes = deck.bytes();
        let result = open_result(&bytes);
        let document = &result["document"];
        assert!(result["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).any(|line| line.contains("slideLayout1.xml") && line.contains("Outline") && line.contains(reason)), "{index}: {}", result["warnings"]);
        assert_eq!((&element(document, 1, "Title")["text"], &element(document, 1, "Outline")["text"], place(element(document, 1, "Outline"))), (&json!("The title"), &json!("One\nTwo"), pixels(BODY)), "{index}");
        assert_eq!(kept(document, "unchanged"), bytes);
        let slide = document["deck"]["slides"][0]["id"].clone();
        for (step, edited) in [
            ("a style", edit(document, json!([{"op":"set_text_style","slide_id":slide,"ids":["Outline"],"style":{"bold":true}}]))),
            ("another page", execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":960,"height":540,"mode":"scale"})).unwrap()["document"].clone()),
        ] { kept_scaled(&edited, step); }
        let other = opened(&saved(&with_deck(document, json!({"op":"apply_design_preset","preset_id":"trust"}))["document"]));
        assert_eq!((&element(&other, 1, "Title")["text"], &element(&other, 1, "Outline")["text"]), (&json!("The title"), &json!("One\nTwo")), "{index}: another design");
    }
}

// ---------------------------------------------------------------- composed pages

/// A page that is composed in a presentation from elsewhere, or in one that was made from a template, has its colors and its fonts, and nothing else in the file changes. On a
/// master with a dark page it has a light one of its own, on which its texts can be read.
#[test]
fn a_page_is_composed_in_a_presentation_from_elsewhere() {
    let dark = Deck::new().replace(MASTER, r#"bg1="lt1" tx1="dk1""#, r#"bg1="dk1" tx1="lt1""#);
    let small = Deck::new().on(MASTER, "").on(&layout_part(1), "").on(&layout_part(2), "").replace(PRESENTATION, r#"cx="12192000" cy="6858000" type="screen16x9""#, r#"cx="9144000" cy="6858000""#);
    let template = Deck::new().replace("[Content_Types].xml", "presentationml.presentation.main+xml", "presentationml.template.main+xml");
    let template = execute_request(json!({"op":"import_template","id":"looks","kind":"potx","base64":STANDARD.encode(template.bytes())})).unwrap();
    let chart = json!({"kind":"column","categories":["Q1","Q2"],"series":[{"name":"Orders","values":[3,5]}]});
    let figures = json!({"title":"Orders grew","footer":"Synthetic data","pattern":{"id":"split/1-1"},"slots":{"left":{"kind":"chart","chart":chart},"right":{"kind":"image","base64":PNG,"mime_type":"image/png","alt":"A picture"}}});
    let steps = json!({"title":"What comes next","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"steps","items":[{"label":"Ask"},{"label":"Check"}]}}});
    let words = json!({"title":"In words","blocks":[{"kind":"text","paragraphs":[{"runs":[{"text":"One line."}]}]}]});
    for (case, document) in [("a wide page", Deck::new().open()), ("a dark page", dark.open()), ("4:3", small.open()), ("a template", template)] {
        let blank = &layout(&document, 3)["id"];
        let start = slides(&document, json!([{"op":"insert","id":"figures","title":"New"},{"op":"insert","id":"steps","title":"New","layout_id":blank},{"op":"insert","id":"words","title":"New","layout_id":blank}]));
        let filled = [("figures", &figures), ("steps", &steps), ("words", &words)].map(|(slide, spec)| json!({"op":"compose_slide","slide_id":slide,"id":format!("c-{slide}"),"spec":spec}));
        let mut operations = filled.to_vec();
        operations.push(json!({"op":"update_notes","slide_id":"figures","notes":"What to say here."}));
        let result = request(&start, json!({"op":"apply_operations","operations":operations})).unwrap_or_else(|error| panic!("{case}: {error}"));
        let plain: Vec<_> = result["render_warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "DESIGN_ARRANGEMENT_PLAIN").map(|warning| warning["page_index"].clone()).collect();
        assert_eq!(plain, [json!(3), json!(4)], "{case}");
        let made = &result["document"];
        let pages: Vec<_> = made["deck"]["slides"].as_array().unwrap()[3..].iter().map(|slide| (slide["background"].as_str().unwrap(), slide["inherit_background"] == true)).collect();
        let inherits = case != "a dark page";
        assert_eq!(pages, [("@lt1", false), ("@lt1", inherits), ("@lt1", inherits)], "{case}");
        let undone = execute_request(json!({"op":"undo_transaction","document":made,"expected_revision":made["revision"],"receipt":result["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"], start["hash"], "{case}");
        // What a part draws is read with the insets that it has by default, so the two other pages are compared.
        kept_scaled(&slides(made, json!([{"op":"remove","slide_id":"steps"}])), case);
        let file = saved(made);
        assert_eq!(opened(&file)["parts"].as_array().unwrap().iter().map(|part| (&part["element_id"], &part["stale"])).collect::<Vec<_>>(), [(&json!("c-steps-primary"), &json!(false))], "{case}");
        // The file gets parts, and only its lists of them change.
        let before = Package::open(saved(&document)).unwrap();
        let changed: Vec<_> = changed(&saved(&document), &file).into_iter().filter(|name| before.parts().contains_key(name)).collect();
        assert_eq!(changed, ["[Content_Types].xml", "ppt/_rels/presentation.xml.rels", PRESENTATION], "{case}");
    }
}

/// A slide with nothing but the footer and the number that its author gave it, or with placeholders without words, is an empty one. It keeps the first two with their words. A
/// page gets the light color of the theme where its own background is too dark for the texts, and keeps another one.
#[test]
fn a_page_is_composed_on_a_slide_with_what_its_layout_gave_it() {
    let filled = |color: &str| format!(r#"<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>"#, solid(color));
    let foot = |words: &str, page: &str| footers(4, words, page).split_inclusive("</p:sp>").skip(1).collect::<String>();
    let deck = Deck::new().on(&layout_part(3), &foot("", "‹#›")).laid_out(2, 3).on(&slide_part(2), &foot("Company confidential", "2")).page(&slide_part(3), &filled("0B0C12"))
        .on(&slide_part(1), &(placeholder(2, "Title", r#"type="title""#, "", "") + &placeholder(3, "Content", r#"idx="1""#, "", "")));
    let document = deck.open();
    let page = |slide: &str| json!({"op":"compose_slide","slide_id":slide,"id":format!("c{}", &slide[slide.len() - 1..]),"spec":{"title":"Next","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"steps","items":[{"label":"Ask"},{"label":"Check"}]}}}});
    let start = slides(&document, json!([{"op":"insert","id":"page-4","title":"New","after":"slide-2","layout_id":layout(&document, 3)["id"]}]));
    let ids: Vec<&str> = start["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["id"].as_str().unwrap()).collect();
    let made = edit(&start, ids.iter().map(|slide| page(slide)).collect());
    for document in [&made, &opened(&saved(&made))] {
        let shown = |at: usize| document["deck"]["slides"][at]["elements"].as_array().unwrap().iter().filter(|element| !element["format"]["placeholder"].is_null()).map(|element| element["text"].as_str().unwrap()).collect::<Vec<_>>();
        assert_eq!([shown(1), shown(2)], [["Company confidential", "2"], ["Company confidential", "3"]]);
        assert!(document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().all(|element| element["id"] != "Title" && element["id"] != "Content"));
        assert_eq!(document["deck"]["slides"][3]["background"], "@lt1");
    }
    // The page can go to another layout, which numbers its placeholders in its own way.
    let other = deck.clone().laid_out(2, 1).on(&layout_part(3), &foot("", "‹#›").replace("idx=\"1", "idx=\"2")).open();
    let read = opened(&saved(&edit(&other, json!([page("slide-2")]))));
    let foot: Vec<_> = read["deck"]["slides"][1]["elements"].as_array().unwrap().iter().filter(|element| !element["format"]["placeholder"].is_null()).map(|element| (element["text"].clone(), element["format"]["placeholder"]["index"].clone())).collect();
    assert_eq!(foot, [(json!("Company confidential"), json!(21)), (json!("2"), json!(22))]);
    let pale = deck.clone().page(&slide_part(3), &filled("E8F0FF")).open();
    assert_eq!(edit(&pale, json!([page("slide-3")]))["deck"]["slides"][2]["background"], "E8F0FF");
    let moved = deck.on(&slide_part(2), &placeholder(5, "Footer", r#"type="ftr" sz="quarter" idx="11""#, &boxed([96, 40, 432, 40]), &plain("Draft"))).open();
    assert!(refused(&moved, json!([page("slide-2")])).contains("slide slide-2 holds Footer; take off what is not needed with remove_elements"));
    // A recipe goes by the same rule, also on a copy of a slide of the file.
    let copied = slides(&document, json!([{"op":"duplicate","slide_id":"slide-2","id":"copy"}]));
    let input = json!({"version":1,"title":"Two peers","source_caption":"Synthetic.","takeaway":"Both.","data":{"kind":"peer_concepts","peers":[{"label":"Collect"},{"label":"Act"}]}});
    execute_request(json!({"op":"preview_recipe","document":copied,"slide_id":"copy","id":"r","variant":"icon-rows","input":input})).unwrap();
}

/// An empty page of the file can be filled, and one on which only the file has something is not empty.
#[test]
fn a_page_with_something_unseen_is_not_composed() {
    let at = [96, 192, 600, 300];
    let page = |slide: &Value| json!([{"op":"compose_slide","slide_id":slide,"id":"c","spec":{"title":"Next","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"chart","chart":{"kind":"bar","categories":["A","B"],"series":[{"name":"One","values":[1,2]}]}}}}}]);
    let words = shape(21, "Words", &boxed(TITLE), &usual(), &plain("Words"));
    let document = Deck::new().on(&slide_part(1), &diagram(20, "Foreign", at)).on(&slide_part(3), &(words + &diagram(20, "Foreign", at))).open();
    let slide = |at: usize| &document["deck"]["slides"][at]["id"];
    assert_eq!(document["deck"]["slides"][0]["elements"], json!([]));
    kept(&edit(&document, page(slide(1))), "an empty page of the file");
    assert!(refused(&document, page(slide(2))).contains("existing content is never replaced"));
    let bare = edit(&document, json!([{"op":"remove_elements","slide_id":slide(2),"ids":["Words"]}]));
    for (document, slide) in [(&document, slide(0)), (&bare, slide(2))] {
        let error = refused(document, page(slide));
        assert!(error.contains("holds Foreign, which AISlide cannot show"), "{error}");
    }
}
