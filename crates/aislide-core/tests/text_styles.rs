//! Issue #168: a text of an opened deck states only what differs from its parents. The rest comes from the first place that states it: the
//! list style of the shape, the placeholder of the layout, the placeholder of the master, the text styles of the master and the default
//! text style of the presentation. The decks here are exports with the placeholders and the text styles of a deck made in PowerPoint.

use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const LAYOUT: &str = "ppt/slideLayouts/slideLayout2.xml";
const COVER: &str = "ppt/slideLayouts/slideLayout3.xml";
const SLIDE: &str = "ppt/slides/slide3.xml";
const PRESENTATION: &str = "ppt/presentation.xml";

const TITLE_STYLE: &str = r#"<a:lvl1pPr algn="ctr" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPct val="0"/></a:spcBef><a:buNone/><a:defRPr sz="4400" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/><a:ea typeface="+mj-ea"/><a:cs typeface="+mj-cs"/></a:defRPr></a:lvl1pPr>"#;

fn body_style() -> String {
    [(1, 228_600, 2800, 1000), (2, 685_800, 2400, 500), (3, 1_143_000, 2000, 500), (4, 1_600_200, 1800, 500), (5, 2_057_400, 1800, 500)].map(|(level, margin, size, before)| format!(
        r#"<a:lvl{level}pPr marL="{margin}" indent="-228600" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPts val="{before}"/></a:spcBef><a:buFont typeface="Arial" panose="020B0604020202020204" pitchFamily="34" charset="0"/><a:buChar char="&#x2022;"/><a:defRPr sz="{size}" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl{level}pPr>"#
    )).concat()
}

fn other_style() -> String {
    (1..=9).map(|level| format!(r#"<a:lvl{level}pPr marL="{}" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:defRPr sz="1800" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl{level}pPr>"#, (level - 1) * 457_200)).collect()
}

/// The parts of a deck that these tests change. The defaults are those of a new presentation in PowerPoint.
#[derive(Clone)]
struct Deck { title_style: String, body_style: String, other_style: String, default_style: String, master: String, layout: String, cover: String, slide: String, color_map: String }

/// A shape of a slide, a layout or a master. `placeholder` holds the attributes of `p:ph`.
fn shape(id: u32, name: &str, placeholder: Option<&str>, frame: Option<[i64; 4]>, list: &str, text: &str) -> String {
    let placeholder = placeholder.map(|attributes| format!("<p:ph {attributes}/>")).unwrap_or_default();
    let kind = if placeholder.is_empty() { r#"<p:cNvSpPr txBox="1"/>"# } else { r#"<p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr>"# };
    let frame = frame.map(|[x, y, width, height]| format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{width}" cy="{height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#)).unwrap_or_default();
    let list = if list.is_empty() { "<a:lstStyle/>".to_owned() } else { format!("<a:lstStyle>{list}</a:lstStyle>") };
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/>{kind}<p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:spPr>{frame}</p:spPr><p:txBody><a:bodyPr/>{list}{text}</p:txBody></p:sp>"#)
}

fn run(text: &str) -> String { format!(r#"<a:r><a:rPr lang="en-US" dirty="0"/><a:t>{text}</a:t></a:r>"#) }
fn paragraph(level: usize, text: &str) -> String { format!("<a:p>{}{}</a:p>", if level == 0 { String::new() } else { format!(r#"<a:pPr lvl="{level}"/>"#) }, run(text)) }

const TITLE: Option<[i64; 4]> = Some([838_200, 365_125, 10_515_600, 1_325_563]);
const BODY: Option<[i64; 4]> = Some([838_200, 1_825_625, 10_515_600, 4_351_338]);
const SAMPLE: &str = r#"<a:p><a:pPr lvl="0"/><a:r><a:rPr lang="en-US"/><a:t>Click to edit text</a:t></a:r></a:p><a:p><a:pPr lvl="1"/><a:r><a:rPr lang="en-US"/><a:t>Second level</a:t></a:r></a:p>"#;

/// How far the lines of the title and the content are apart, in text sizes: 90 % of a single line, which is 1.2 times the text size.
const LINE: f64 = 0.9 * 1.2;

fn body_text() -> String { [paragraph(0, "First level"), paragraph(1, "Second level"), paragraph(2, "Third level"), paragraph(0, "First again")].concat() }

impl Default for Deck {
    fn default() -> Self {
        Self {
            title_style: TITLE_STYLE.into(), body_style: body_style(), other_style: other_style(), default_style: other_style(),
            master: [shape(2, "Title Placeholder 1", Some(r#"type="title""#), TITLE, "", &paragraph(0, "Click to edit")), shape(3, "Text Placeholder 2", Some(r#"type="body" idx="1""#), BODY, "", SAMPLE)].concat(),
            layout: [shape(2, "Title 1", Some(r#"type="title""#), None, "", &paragraph(0, "Click to edit")), shape(3, "Content Placeholder 2", Some(r#"idx="1""#), None, "", SAMPLE)].concat(),
            cover: [
                shape(2, "Title 1", Some(r#"type="ctrTitle""#), Some([1_524_000, 1_122_363, 9_144_000, 2_387_600]), "", &paragraph(0, "Click to edit")),
                shape(3, "Subtitle 2", Some(r#"type="subTitle" idx="1""#), Some([1_524_000, 3_602_038, 9_144_000, 1_655_762]), "", &paragraph(0, "Click to edit")),
            ].concat(),
            slide: [
                shape(2, "Title", Some(r#"type="title""#), None, "", &paragraph(0, "Quarterly review")),
                shape(3, "Content", Some(r#"idx="1""#), None, "", &body_text()),
                shape(4, "Note", None, Some([838_200, 6_200_000, 5_000_000, 400_000]), "", &paragraph(0, "A text box")),
            ].concat(),
            color_map: String::new(),
        }
    }
}

/// `xml` with what stands between two marks replaced.
fn between(xml: &str, from: &str, to: &str, value: &str) -> String {
    let start = xml.find(from).unwrap_or_else(|| panic!("{from}")) + from.len();
    let end = start + xml[start..].find(to).unwrap_or_else(|| panic!("{to}"));
    format!("{}{value}{}", &xml[..start], &xml[end..])
}

fn exported() -> &'static [u8] {
    static EXPORT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    EXPORT.get_or_init(|| {
        // The deck of the sample report as versions made it in which a report could be without a design.
        let mut deck: Value = serde_json::from_str(include_str!("fixtures/deck-without-design.json")).unwrap();
        deck["design"] = execute_request(json!({"op":"design_defaults"})).unwrap();
        let deck = execute_request(json!({"op":"assign_layout","deck":deck,"slide_id":"s3","layout_id":"title-content"})).unwrap();
        STANDARD.decode(execute_request(json!({"op":"export","deck":deck})).unwrap()["base64"].as_str().unwrap()).unwrap()
    })
}

impl Deck {
    fn bytes(&self) -> Vec<u8> {
        let mut package = Package::open(exported().to_vec()).unwrap();
        let mut change = |path: &str, change: &dyn Fn(String) -> String| { let xml = change(package.text(path).unwrap().to_owned()); roxmltree::Document::parse(&xml).unwrap(); package.replace_part(path, xml.into_bytes()).unwrap(); };
        let shapes = |xml: String, shapes: &str| between(&xml, "</p:grpSpPr>", "</p:spTree>", shapes);
        change(MASTER, &|xml| between(&shapes(xml, &self.master), "<p:txStyles>", "</p:txStyles>", &format!("<p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle>", self.title_style, self.body_style, self.other_style)));
        change(LAYOUT, &|xml| shapes(xml, &self.layout));
        change(COVER, &|xml| shapes(xml, &self.cover));
        change(SLIDE, &|xml| shapes(xml, &self.slide).replace("</p:cSld>", &format!("</p:cSld>{}", self.color_map)));
        change(PRESENTATION, &|xml| xml.replace("</p:presentation>", &format!("<p:defaultTextStyle>{}</p:defaultTextStyle></p:presentation>", self.default_style)));
        package.save().unwrap()
    }

    fn open(&self) -> Value { opened(&self.bytes()) }
}

fn opened(bytes: &[u8]) -> Value { open_result(bytes)["document"].clone() }
fn open_result(bytes: &[u8]) -> Value { execute_request(json!({"op":"open_presentation","id":"styles","base64":STANDARD.encode(bytes)})).unwrap() }
fn index(document: &Value) -> usize { document["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == "slide-3").unwrap() }
fn slide(document: &Value) -> &Value { &document["deck"]["slides"][index(document)] }
fn position(slide: &Value, id: &str) -> usize { slide["elements"].as_array().unwrap().iter().position(|element| element["id"] == id).unwrap_or_else(|| panic!("{id}")) }
fn text<'a>(document: &'a Value, id: &str) -> &'a Value { let slide = slide(document); &slide["elements"][position(slide, id)] }
fn layout<'a>(document: &'a Value, source: &str) -> &'a Value { document["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["source_id"] == source).unwrap() }

/// How a paragraph of a text of the model looks: an open value is that of the text element.
#[derive(Clone, Debug, PartialEq)]
struct Shown { size: f64, color: String, bold: bool, italic: bool, font: String, alignment: String, bullet: String, character: String, margin: i64, indent: i64, line: Value, before: Value, after: Value }

fn shown(element: &Value) -> Vec<Shown> {
    let format = &element["format"];
    let open = json!({ "runs": [{}] });
    let paragraphs = format["paragraphs"].as_array().filter(|paragraphs| !paragraphs.is_empty()).cloned().unwrap_or_else(|| vec![open; element["text"].as_str().unwrap().split('\n').count()]);
    let mut lines: Vec<Shown> = paragraphs.iter().map(|paragraph| {
        let first = |values: &[&Value]| values.iter().find(|value| !value.is_null()).map(|value| (*value).clone()).unwrap_or(Value::Null);
        let style = &paragraph["runs"][0]["style"];
        let bullet = first(&[&paragraph["bullet"], &format["bullet"], &json!("none")]).as_str().unwrap().to_owned();
        // A bullet has a room as wide as the font size, a number one and a half times as wide, and each level starts that much further in.
        let emu = |steps: f64| (element["font_size"].as_f64().unwrap() * steps * 9525.0).round() as i64;
        let (room, hanging) = match bullet.as_str() { "none" => (0.0, 0.0), "numbered" => (1.5, -1.5), _ => (1.0, -0.7) };
        let margin = paragraph["margin_left"].as_i64().unwrap_or_else(|| emu(room + 1.5 * paragraph["level"].as_f64().unwrap_or(0.0)));
        let spacing = |value: &Value| if value.is_null() || value["value"] == 0 { Value::Null } else { value.clone() };
        Shown {
            size: first(&[&style["font_size"], &element["font_size"]]).as_f64().unwrap(), color: first(&[&style["color"], &element["color"]]).as_str().unwrap().into(),
            bold: first(&[&style["bold"], &element["bold"]]).as_bool().unwrap(), italic: first(&[&style["italic"], &format["italic"], &json!(false)]).as_bool().unwrap(),
            font: first(&[&style["font_family"], &format["font_family"], &json!("@minor")]).as_str().unwrap().into(),
            alignment: first(&[&paragraph["alignment"], &format["alignment"], &json!("left")]).as_str().unwrap().into(),
            character: if bullet == "bullet" { first(&[&paragraph["bullet_character"], &json!("\u{2022}")]).as_str().unwrap().into() } else { String::new() },
            margin, indent: paragraph["indent"].as_i64().unwrap_or_else(|| emu(hanging).max(-margin)),
            line: paragraph["line_spacing"].clone(), before: spacing(&paragraph["space_before"]), after: spacing(&paragraph["space_after"]), bullet,
        }
    }).collect();
    // A line behind a line break has the look of its paragraph, but no bullet and no space before it. The space after the paragraph follows it.
    for index in 1..lines.len() {
        if paragraphs[index]["continued"] != true { continue; }
        let (above, line) = (lines[index - 1].clone(), lines[index].clone());
        lines[index - 1].after = Value::Null;
        lines[index] = Shown { size: line.size, color: line.color, bold: line.bold, italic: line.italic, font: line.font, bullet: "none".into(), character: String::new(), indent: 0, before: Value::Null, ..above };
    }
    lines
}

fn points(size: f64) -> f64 { size / 0.75 }
fn percent(value: u32) -> Value { json!({"kind":"percent","value":value}) }

fn request(document: &Value, mut request: Value) -> Result<Value, String> {
    request["document"] = document.clone(); request["expected_revision"] = document["revision"].clone();
    // The edits of the words of one text go by the revision alone.
    if !["format_text", "replace_text_content"].contains(&request["op"].as_str().unwrap()) { request["expected_hash"] = document["hash"].clone(); }
    execute_request(request).map_err(|error| error.to_string())
}
fn edit(document: &Value, operations: Value) -> Value { request(document, json!({"op":"apply_operations","operations":operations})).unwrap()["document"].clone() }
fn transaction(document: &Value, operations: Value) -> Value {
    execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}})).unwrap()
}
fn saved(document: &Value) -> Vec<u8> { STANDARD.decode(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"].as_str().unwrap()).unwrap() }

/// The text body of a shape in a part of a saved deck.
fn body(bytes: &[u8], path: &str, name: &str) -> String {
    let package = Package::open(bytes.to_vec()).unwrap();
    let xml = package.text(path).unwrap();
    let document = roxmltree::Document::parse(xml).unwrap();
    let shape = document.descendants().find(|node| node.has_tag_name((P, "sp")) && node.descendants().any(|node| node.has_tag_name((P, "cNvPr")) && node.attribute("name") == Some(name))).unwrap_or_else(|| panic!("{name}"));
    let body = shape.children().find(|node| node.has_tag_name((P, "txBody"))).unwrap();
    assert_eq!(body.lookup_namespace_uri(Some("a")), Some(A));
    xml[body.range()].to_owned()
}

fn level(number: usize, properties: &str, content: &str, characters: &str) -> String { format!("<a:lvl{number}pPr {properties}>{content}<a:defRPr {characters}</a:lvl{number}pPr>") }

/// Every placeholder of a new presentation in PowerPoint states nothing itself.
#[test]
fn placeholders_take_their_look_from_the_text_styles_of_the_master() {
    let result = open_result(&Deck::default().bytes());
    assert_eq!(result["warnings"].as_array().unwrap().len(), 1, "{}", result["warnings"]);
    let document = &result["document"];
    let title = Shown { size: points(44.0), color: "@dk1".into(), bold: false, italic: false, font: "@major".into(), alignment: "center".into(), bullet: "none".into(), character: String::new(), margin: 0, indent: 0, line: percent(90000), before: Value::Null, after: Value::Null };
    let item = |size: f64, margin: i64, before: u32| Shown { size: points(size), color: "@dk1".into(), bold: false, italic: false, font: "@minor".into(), alignment: "left".into(), bullet: "bullet".into(), character: "\u{2022}".into(), margin, indent: -228_600, line: percent(90000), before: json!({"kind":"points","value":before}), after: Value::Null };
    assert_eq!(shown(text(document, "Title")), [title]);
    assert_eq!(shown(text(document, "Content")), [item(28.0, 228_600, 1000), item(24.0, 685_800, 500), item(20.0, 1_143_000, 500), item(28.0, 228_600, 1000)]);
    // The text element itself has the style of the first level, and a text follows its layout.
    assert_eq!((&text(document, "Title")["font_size"], &text(document, "Content")["font_size"]), (&json!(points(44.0)), &json!(points(28.0))));
    for id in ["Title", "Content"] { assert_eq!(text(document, id)["format"]["inherit_layout"], true, "{id}"); }
    let note = Shown { size: points(18.0), color: "@dk1".into(), bold: false, italic: false, font: "@minor".into(), alignment: "left".into(), bullet: "none".into(), character: String::new(), margin: 0, indent: 0, line: percent(100_000), before: Value::Null, after: Value::Null };
    assert_eq!(shown(text(document, "Note")), [note]);
    // The layouts and the masters show the same: a template is read by the same code.
    let layout = layout(document, LAYOUT);
    let size = |elements: &Value, id: &str| elements.as_array().unwrap().iter().find(|element| element["id"] == id).unwrap()["font_size"].clone();
    assert_eq!((size(&layout["elements"], "Title 1"), size(&layout["elements"], "Content Placeholder 2")), (json!(points(44.0)), json!(points(28.0))));
    let master = &document["deck"]["design"]["masters"][0]["elements"];
    assert_eq!((size(master, "Title Placeholder 1"), size(master, "Text Placeholder 2")), (json!(points(44.0)), json!(points(28.0))));
    assert_eq!(saved(document), Deck::default().bytes());
}

/// Measuring, previews and the checks go by the sizes that show.
#[test]
fn measures_previews_and_checks_use_the_inherited_size() {
    // 44 pt in a title that is high enough for a line of 18 pt.
    let small = |size: u32| {
        let mut deck = Deck::default();
        deck.title_style = deck.title_style.replace("4400", &size.to_string());
        deck.layout = deck.layout.replacen("<p:spPr></p:spPr>", r#"<p:spPr><a:xfrm><a:off x="838200" y="365125"/><a:ext cx="10515600" cy="400000"/></a:xfrm></p:spPr>"#, 1);
        deck.open()
    };
    let checks = |document: &Value| {
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        let title = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-3" && entry["element_id"] == "Title").unwrap().clone();
        let options = json!({"page_indices":[index(document)]});
        let codes = |report: &Value, key: &str| -> Vec<String> { report[key].as_array().unwrap().iter().filter(|finding| finding["element_id"] == "Title" || finding["element_ids"].as_array().is_some_and(|ids| ids.contains(&json!("Title")))).map(|finding| finding["code"].as_str().unwrap().into()).collect() };
        let preview = execute_request(json!({"op":"preview_presentation","document":document,"options":options})).unwrap();
        let report = execute_request(json!({"op":"preflight_presentation","document":document,"options":options})).unwrap();
        (title, codes(&preview, "warnings"), codes(&report, "findings"))
    };
    let (title, preview, report) = checks(&small(4400));
    assert_eq!(title["overflow"], true, "{title}");
    assert!((title["measured_height"].as_f64().unwrap() - points(44.0) * LINE).abs() < 1.0, "{title}");
    assert!(preview.contains(&"TEXT_OVERFLOW".into()) && report.contains(&"TEXT_OVERFLOW".into()), "{preview:?} {report:?}");
    let (title, preview, report) = checks(&small(1800));
    assert_eq!(title["overflow"], false, "{title}");
    assert!(!preview.contains(&"TEXT_OVERFLOW".into()) && !report.contains(&"TEXT_OVERFLOW".into()), "{preview:?} {report:?}");
    let (_, _, report) = checks(&small(800));
    assert!(report.contains(&"SMALL_TEXT".into()), "{report:?}");
}

/// A text for which nobody states a line spacing has single lines, as PowerPoint shows it, and one that states it has what it says. Other words change nothing
/// of that in the file.
#[test]
fn a_file_says_how_far_lines_are_apart_or_they_are_single_ones() {
    for (stated, height) in [(None, 28.8), (Some(90_000), 25.92), (Some(95_833), 27.6), (Some(115_000), 33.12)] {
        let spacing = stated.map(|value| format!(r#"<a:pPr><a:lnSpc><a:spcPct val="{value}"/></a:lnSpc></a:pPr>"#)).unwrap_or_default();
        let mut deck = Deck::default();
        deck.slide = deck.slide.replace(&paragraph(0, "A text box"), &format!("<a:p>{spacing}{}</a:p>", run("A text box")));
        let document = deck.open();
        // A paragraph that says no line spacing in the deck has the one that stands for it.
        let line = shown(text(&document, "Note"))[0].line.clone();
        assert_eq!(if line.is_null() { percent(95_833) } else { line }, percent(stated.unwrap_or(100_000)));
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        let note = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-3" && entry["element_id"] == "Note").unwrap();
        assert!((note["measured_height"].as_f64().unwrap() - height).abs() < 0.01, "18 pt are 24 px, {stated:?}: {note}");
        assert_eq!(saved(&document), deck.bytes());
        let typed = request(&document, json!({"op":"replace_text_content","slide_id":"slide-3","id":"Note","text":"Other words"})).unwrap()["document"].clone();
        let bytes = saved(&typed);
        assert_eq!(body(&bytes, SLIDE, "Note"), bare(&format!("<a:p>{spacing}{}</a:p>", run("Other words").replace(r#" dirty="0""#, ""))), "{stated:?}");
        assert_eq!(shown(text(&opened(&bytes), "Note")), shown(text(&typed, "Note")), "{stated:?}");
    }
}

/// A line feed within a run makes two lines of one paragraph. They are single ones as well where nobody states a line spacing, whether the text looks as it
/// says itself or takes its color from the master.
#[test]
fn a_line_feed_within_a_run_leaves_single_lines() {
    for color in ["tx1", "accent2"] {
        let mut deck = Deck { other_style: other_style().replace(r#"<a:schemeClr val="tx1"/>"#, &format!(r#"<a:schemeClr val="{color}"/>"#)), ..Default::default() };
        deck.slide = deck.slide.replace("A text box", "One\ntwo");
        let document = deck.open();
        assert_eq!(text(&document, "Note")["text"], "One\ntwo");
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        let note = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-3" && entry["element_id"] == "Note").unwrap();
        assert!((note["measured_height"].as_f64().unwrap() - 57.6).abs() < 0.01, "{color}: {note}");
        assert_eq!(saved(&document), deck.bytes(), "{color}");
    }
}

/// The values that one place of the chain states in the next test: every place has its own.
#[derive(Clone, Copy)]
struct Stated { size: u32, alignment: &'static str, margin: i64, character: char, color: &'static str, bold: u8, before: u32 }

const PLACES: [Stated; 5] = [
    Stated { size: 2100, alignment: "r", margin: 110_000, character: '-', color: "110000", bold: 1, before: 100 },
    Stated { size: 2200, alignment: "ctr", margin: 220_000, character: '*', color: "220000", bold: 0, before: 200 },
    Stated { size: 2300, alignment: "l", margin: 330_000, character: '+', color: "330000", bold: 1, before: 300 },
    Stated { size: 2400, alignment: "just", margin: 440_000, character: '>', color: "440000", bold: 0, before: 400 },
    Stated { size: 2500, alignment: "r", margin: 550_000, character: '#', color: "550000", bold: 1, before: 500 },
];

impl Stated {
    /// The level of a list style. The second level has a margin and a size of its own.
    fn level(&self, number: usize) -> String {
        level(number, &format!(r#"marL="{}" indent="-50000" algn="{}""#, self.margin * number as i64, self.alignment), &format!(r#"<a:spcBef><a:spcPts val="{}"/></a:spcBef><a:buChar char="{}"/>"#, self.before, quick_escape(self.character)),
            &format!(r#"sz="{}" b="{}"><a:solidFill><a:srgbClr val="{}"/></a:solidFill></a:defRPr>"#, self.size - 100 * (number as u32 - 1), self.bold, self.color))
    }

    fn shown(&self, number: usize) -> Shown {
        Shown { size: points(f64::from(self.size - 100 * (number as u32 - 1)) / 100.0), color: self.color.into(), bold: self.bold == 1, italic: false, font: "@minor".into(), alignment: match self.alignment { "l" => "left", "ctr" => "center", "r" => "right", _ => "justify" }.into(), bullet: "bullet".into(), character: self.character.into(), margin: self.margin * number as i64, indent: -50_000, line: percent(100_000), before: json!({"kind":"points","value":self.before}), after: Value::Null }
    }
}

fn quick_escape(character: char) -> String { if character == '>' { "&gt;".into() } else { character.into() } }

/// A deck whose slide has a title, a content placeholder and a text box, each with a paragraph of the first and of the second level, and
/// where `list` gives each place of the chain its list style.
fn chained(list: impl Fn(&str, usize) -> String) -> Value {
    let text = [paragraph(0, "One"), paragraph(1, "Two")].concat();
    let frame = |index: i64| Some([838_200, 365_125 + index * 1_900_000, 10_515_600, 1_800_000]);
    Deck {
        title_style: list("title", 3), body_style: list("body", 3), other_style: list("other", 3), default_style: list("default", 4),
        master: [shape(2, "Title Placeholder 1", Some(r#"type="title""#), frame(0), &list("title", 2), SAMPLE), shape(3, "Text Placeholder 2", Some(r#"type="body" idx="1""#), frame(1), &list("body", 2), SAMPLE)].concat(),
        layout: [shape(2, "Title 1", Some(r#"type="title""#), None, &list("title", 1), SAMPLE), shape(3, "Content Placeholder 2", Some(r#"idx="1""#), None, &list("body", 1), SAMPLE)].concat(),
        slide: [shape(2, "Title", Some(r#"type="title""#), None, &list("title", 0), &text), shape(3, "Content", Some(r#"idx="1""#), None, &list("body", 0), &text), shape(4, "Note", None, frame(2), &list("other", 0), &text)].concat(),
        ..Default::default()
    }.open()
}

/// The list style of the shape, the placeholder of the layout, the placeholder of the master, the text style of the master and the default of
/// the presentation, in this order and for each level.
#[test]
fn each_value_comes_from_the_first_place_that_states_it() {
    let levels = |place: usize| (1..=2).map(|number| PLACES[place].level(number)).collect::<String>();
    for first in 0..PLACES.len() {
        let document = chained(|_, place| if place < first { String::new() } else { levels(place) });
        for id in ["Title", "Content", "Note"] {
            // A text box has no placeholder in the layout or the master.
            let place = if id == "Note" && (1..3).contains(&first) { 3 } else { first };
            assert_eq!(shown(text(&document, id)), [PLACES[place].shown(1), PLACES[place].shown(2)], "{id} from place {first}");
        }
    }
    // Only the second level is stated nearby: the first one keeps what is farther away.
    let document = chained(|_, place| if place == 0 { PLACES[0].level(2) } else { levels(place) });
    assert_eq!(shown(text(&document, "Title")), [PLACES[1].shown(1), PLACES[0].shown(2)]);
    // Each place states one value, and the text shows all of them.
    let one = |place: usize| (1..=2).map(|number| match place {
        0 => level(number, r#"algn="ctr""#, "", "/>"), 1 => level(number, r#"marL="70000""#, "", "/>"), 2 => level(number, "", r#"<a:buChar char="@"/>"#, "/>"),
        3 => level(number, "", "", r#"sz="3300"/>"#), _ => level(number, r#"algn="r" marL="1" indent="7""#, r#"<a:buNone/>"#, r#"sz="1000" i="1"/>"#),
    }).collect::<String>();
    let document = chained(|_, place| one(place));
    for id in ["Title", "Content"] {
        for shown in shown(text(&document, id)) {
            assert_eq!((shown.alignment.as_str(), shown.margin, shown.indent, shown.character.as_str(), shown.size, shown.italic), ("center", 70_000, 7, "@", points(33.0), true), "{id}");
        }
    }
}

/// What a paragraph and its runs state comes before everything else, and an adjusted or a missing value of one place does not hide the next.
#[test]
fn paragraphs_and_runs_come_before_their_parents() {
    let deck = |text: String| Deck { slide: shape(2, "Title", Some(r#"type="title""#), None, "", &text), ..Default::default() };
    let document = deck(r#"<a:p><a:pPr algn="r"/><a:r><a:rPr lang="en-US" sz="3000" i="1"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill><a:latin typeface="Arial"/></a:rPr><a:t>Run</a:t></a:r></a:p><a:p><a:r><a:rPr lang="en-US"/><a:t>None</a:t></a:r></a:p>"#.into()).open();
    let title = shown(text(&document, "Title"));
    assert_eq!((title[0].size, title[0].alignment.as_str(), title[0].italic, title[0].color.as_str(), title[0].font.as_str()), (points(30.0), "right", true, "C00000", "Arial"));
    assert_eq!((title[1].size, title[1].alignment.as_str(), title[1].italic, title[1].color.as_str(), title[1].font.as_str()), (points(44.0), "center", false, "@dk1", "@major"));
    // The default properties of a paragraph stand between its runs and its parents.
    let document = deck(r#"<a:p><a:pPr><a:defRPr sz="2600" b="1"/></a:pPr><a:r><a:rPr lang="en-US" b="0"/><a:t>Default</a:t></a:r></a:p>"#.into()).open();
    let title = shown(text(&document, "Title"));
    assert_eq!((title[0].size, title[0].bold), (points(26.0), false));
}

/// The kind of the placeholder decides which text style of the master applies.
#[test]
fn the_kind_of_the_placeholder_chooses_the_text_style() {
    let style = |size: u32| level(1, "", "", &format!(r#"sz="{size}"/>"#));
    let kinds = [("title", "4000"), ("ctrTitle", "4000"), ("subTitle", "3000"), ("body", "3000"), ("obj", "3000"), ("", "3000"), ("dt", "2000"), ("ftr", "2000"), ("sldNum", "2000")];
    for (kind, size) in kinds {
        let attributes = if kind.is_empty() { r#"idx="7""#.to_owned() } else { format!(r#"type="{kind}" idx="7""#) };
        let document = Deck {
            title_style: style(4000), body_style: style(3000), other_style: style(2000), default_style: style(1000), master: String::new(),
            layout: shape(2, "Layout", Some(&attributes), TITLE, "", &paragraph(0, "Sample")),
            slide: [shape(2, "Text", Some(&attributes), None, "", &paragraph(0, "Text")), shape(3, "Box", None, BODY, "", &paragraph(0, "Text"))].concat(), ..Default::default()
        }.open();
        assert_eq!(shown(text(&document, "Text"))[0].size, points(size.parse::<f64>().unwrap() / 100.0), "{kind}");
        assert_eq!(shown(text(&document, "Box"))[0].size, points(20.0), "{kind}");
    }
}

/// A slide with a color map of its own shows the scheme colors of its parents with it, in a text as in its background.
#[test]
fn inherited_colors_go_through_the_color_map_of_the_slide() {
    let mapping = r#"<p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>"#;
    let title = level(1, "", "", r#"sz="4400"><a:solidFill><a:schemeClr val="tx2"/></a:solidFill></a:defRPr>"#);
    for (map, second, first) in [("", "@dk2", "@dk1"), (mapping, "@lt2", "@lt1")] {
        let document = Deck { color_map: map.into(), title_style: title.clone(), ..Default::default() }.open();
        for (id, color) in [("Title", second), ("Content", first), ("Note", first)] { assert!(shown(text(&document, id)).iter().all(|shown| shown.color == color), "{id}: {map}"); }
    }
}

/// The XML of a text that states nothing.
fn bare(paragraphs: &str) -> String { format!("<p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody>") }

/// Saves `document`, compares one text with `expected`, and checks that the file shows every text as the document does and that the other
/// texts of the slide have the XML they had.
fn check_saved(document: &Value, id: &str, expected: &str, step: &str) -> Value {
    let bytes = saved(document);
    assert_eq!(body(&bytes, SLIDE, id), expected, "{step}");
    let again = opened(&bytes);
    for other in ["Title", "Content", "Note"] {
        assert_eq!(shown(text(&again, other)), shown(text(document, other)), "{step}: {other}");
        assert_eq!(text(&again, other)["text"], text(document, other)["text"], "{step}: {other}");
        if other != id { assert_eq!(body(&bytes, SLIDE, other), body(&Deck::default().bytes(), SLIDE, other), "{step}: {other}"); }
    }
    let package = |bytes: &[u8]| Package::open(bytes.to_vec()).unwrap();
    for path in [MASTER, LAYOUT, COVER, PRESENTATION] { assert_eq!(package(&bytes).text(path).unwrap(), package(&Deck::default().bytes()).text(path).unwrap(), "{step}: {path}"); }
    again
}

/// An edit of one value writes that value. The size, the alignment and the bullets that the text inherits stay with the master.
#[test]
fn a_new_style_writes_only_what_it_changes() {
    let document = Deck::default().open();
    let style = |id: &str, style: Value| edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":[id],"style":style}]));
    // An edited paragraph also loses the marks of PowerPoint's proofing.
    let title = |properties: &str| bare(&format!(r#"<a:p><a:r><a:rPr lang="en-US"{properties}<a:t>Quarterly review</a:t></a:r></a:p>"#));
    let untouched = title(r#" dirty="0"/>"#);
    for (change, properties) in [
        (json!({"bold":true}), r#" b="1"/>"#), (json!({"font_size":40}), r#" sz="3000"/>"#), (json!({"italic":true,"underline":true}), r#" i="1" u="sng"/>"#),
        (json!({"color":"C00000"}), r#"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr>"#), (json!({"color":"@accent2"}), r#"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:rPr>"#),
        (json!({"font_family":"Arial"}), r#"><a:latin typeface="Arial"/><a:ea typeface="Arial"/><a:cs typeface="Arial"/></a:rPr>"#),
        // What the text inherits already is no change.
        (json!({"bold":false}), r#" dirty="0"/>"#), (json!({"font_size":4400.0 / 75.0,"font_family":"@major"}), r#" dirty="0"/>"#),
    ] { check_saved(&style("Title", change.clone()), "Title", &title(properties), &change.to_string()); }
    // Each paragraph of a list keeps its level, its bullet and its size.
    let list = |properties: &str| bare(&body_text().replace(r#" dirty="0"/>"#, properties));
    check_saved(&style("Content", json!({"italic":true})), "Content", &list(r#" i="1"/>"#), "italic list");
    check_saved(&style("Content", json!({"font_size":24})), "Content", &list(r#" sz="1800"/>"#), "list of one size");
    // The second level has this size from the master. The text element has it all the same when the file is opened again.
    let sized = |text: String| text.replace(r#" dirty="0"/>"#, r#" sz="2400"/>"#);
    let lines = [sized(paragraph(0, "First level")), paragraph(1, "Second level"), sized(paragraph(2, "Third level")), sized(paragraph(0, "First again"))].concat();
    assert_eq!(text(&check_saved(&style("Content", json!({"font_size":32})), "Content", &bare(&lines), "size of the second level"), "Content")["font_size"], 32.0);
    check_saved(&style("Note", json!({"bold":true})), "Note", &bare(r#"<a:p><a:r><a:rPr lang="en-US" b="1"/><a:t>A text box</a:t></a:r></a:p>"#), "text box");
    // Taken back in the same document or in the saved one, nothing of it is left.
    let bold = style("Title", json!({"bold":true}));
    let plain = |document: &Value| edit(document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Title"],"style":{"bold":false}}]));
    assert_eq!(body(&saved(&plain(&bold)), SLIDE, "Title"), untouched);
    assert_eq!(body(&saved(&plain(&opened(&saved(&bold)))), SLIDE, "Title"), title("/>"));
}

/// New paragraphs keep the inherited size, alignment and bullets where they do not state others.
#[test]
fn new_paragraphs_keep_what_they_do_not_state() {
    let document = Deck::default().open();
    let rich = |id: &str, paragraphs: Value| edit(&document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":id,"paragraphs":paragraphs}]));
    let new = |text: &str| format!(r#"<a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r>"#);
    let changed = rich("Title", json!([{"runs":[{"text":"Changed"}]}]));
    assert_eq!(shown(text(&changed, "Title")), shown(text(&document, "Title")));
    check_saved(&changed, "Title", &bare(&format!("<a:p>{}</a:p>", new("Changed"))), "title");
    let changed = rich("Content", json!([
        {"runs":[{"text":"One"}]}, {"level":2,"runs":[{"text":"Three"}]}, {"level":1,"alignment":"center","runs":[{"text":"Two "},{"text":"red","style":{"color":"C00000","font_size":40}}]},
        {"bullet":"none","runs":[{"text":"No bullet"}]}, {"bullet":"numbered","runs":[{"text":"Number"}]},
    ]));
    let items = shown(text(&changed, "Content"));
    assert_eq!(items.iter().map(|item| (item.size, item.margin, item.bullet.as_str(), item.alignment.as_str())).collect::<Vec<_>>(), [
        (points(28.0), 228_600, "bullet", "left"), (points(20.0), 1_143_000, "bullet", "left"), (points(24.0), 685_800, "bullet", "center"), (points(28.0), 0, "none", "left"), (points(28.0), 533_400, "numbered", "left"),
    ]);
    assert!(items.iter().all(|item| item.line == percent(90000)));
    check_saved(&changed, "Content", &bare(&[
        format!("<a:p>{}</a:p>", new("One")), format!(r#"<a:p><a:pPr lvl="2"/>{}</a:p>"#, new("Three")),
        format!(r#"<a:p><a:pPr lvl="1" algn="ctr"/>{}<a:r><a:rPr lang="en-US" sz="3000"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr><a:t>red</a:t></a:r></a:p>"#, new("Two ")),
        format!(r#"<a:p><a:pPr marL="0" indent="0"><a:buNone/></a:pPr>{}</a:p>"#, new("No bullet")),
        format!(r#"<a:p><a:pPr marL="533400" indent="-533400"><a:buAutoNum type="arabicPeriod"/></a:pPr>{}</a:p>"#, new("Number")),
    ].concat()), "list");
}

/// A client that changes the text alone, as Studio does, keeps the look of each line. A new line looks like the last one.
#[test]
fn a_new_text_keeps_the_look_of_its_lines() {
    let document = Deck::default().open();
    let at = |id: &str| format!("/deck/slides/{}/elements/{}/text", index(&document), position(slide(&document), id));
    let change = |id: &str, value: &str| transaction(&document, json!([{"op":"replace","path":at(id),"value":value}]));
    let new = |level: usize, text: &str| paragraph(level, text).replace(r#" dirty="0""#, "");
    let changed = change("Title", "Yearly review");
    check_saved(&changed["document"], "Title", &bare(&new(0, "Yearly review")), "title");
    let changed = change("Content", "First level\nChanged\nThird level\nFirst again\nAdded");
    assert_eq!(shown(text(&changed["document"], "Content"))[4], shown(text(&document, "Content"))[3]);
    check_saved(&changed["document"], "Content", &bare(&[paragraph(0, "First level"), new(1, "Changed"), paragraph(2, "Third level"), paragraph(0, "First again"), new(0, "Added")].concat()), "list");
    // Undo brings back the document as it was, and with it the file.
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], document["hash"]);
    assert_eq!(saved(&undone["document"]), Deck::default().bytes());
}

fn find_slide<'a>(document: &'a Value, id: &str) -> &'a Value { document["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == id).unwrap_or_else(|| panic!("{id}")) }
fn find_text<'a>(slide: &'a Value, kind: &str) -> &'a Value { slide["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == kind).unwrap_or_else(|| panic!("{kind}")) }

/// The part of a slide, by its place in the presentation.
fn slide_part(bytes: &[u8], index: usize) -> String {
    let package = Package::open(bytes.to_vec()).unwrap();
    let presentation = package.text(PRESENTATION).unwrap().to_owned();
    let relations = package.text("ppt/_rels/presentation.xml.rels").unwrap();
    let presentation = roxmltree::Document::parse(&presentation).unwrap();
    let id = presentation.descendants().filter(|node| node.has_tag_name((P, "sldId"))).nth(index).unwrap().attribute(("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "id")).unwrap();
    let relations = roxmltree::Document::parse(relations).unwrap();
    let target = relations.descendants().find(|node| node.attribute("Id") == Some(id)).unwrap().attribute("Target").unwrap();
    format!("ppt/{}", target.trim_start_matches("/ppt/"))
}

/// A slide that AISlide adds with a layout of PowerPoint, and a slide that gets one, take their look from the layout as every other slide does.
#[test]
fn new_slides_and_new_layouts_leave_the_style_to_the_layout() {
    let document = Deck::default().open();
    let content = layout(&document, LAYOUT)["id"].clone();
    let cover = layout(&document, COVER)["id"].clone();
    let inserted = execute_request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"insert","id":"new","after":"slide-3","title":"A new slide","layout_id":content}]})).unwrap()["document"].clone();
    let new = find_slide(&inserted, "new");
    assert_eq!(shown(find_text(new, "title")), shown(text(&document, "Title")));
    // The words of the layout are a prompt, so the slide starts without them. Each line of its text is one of the first level then.
    let empty = find_text(new, "body");
    assert_eq!(empty["text"], "");
    let filled = request(&inserted, json!({"op":"replace_text_content","slide_id":"new","id":empty["id"],"text":"One\nTwo\nThree"})).unwrap()["document"].clone();
    for (document, lines) in [(&inserted, 1), (&filled, 3)] {
        let new = find_slide(document, "new");
        assert_eq!(shown(find_text(new, "body")).iter().map(|line| (line.size, line.margin, line.bullet.as_str())).collect::<Vec<_>>(), vec![(points(28.0), 228_600, "bullet"); lines]);
        let bytes = saved(document);
        let path = slide_part(&bytes, index(document) + 1);
        let package = Package::open(bytes.clone()).unwrap();
        let xml = package.text(&path).unwrap();
        for stated in ["sz=", "algn=", "marL=", "buChar", "buNone", "lnSpc", "spcBef", "solidFill", "<a:latin", " b=", "Click to edit"] { assert!(!xml.contains(stated), "{stated}: {xml}"); }
        let again = opened(&bytes);
        let read = &again["deck"]["slides"][index(document) + 1];
        for kind in ["title", "body"] { assert_eq!(shown(find_text(read, kind)), shown(find_text(new, kind)), "{kind}"); }
    }

    // Another layout for the slide that is open: the texts take the style that its placeholders have.
    let mut deck = Deck::default();
    deck.cover = deck.cover.replacen("<a:lstStyle/>", &format!("<a:lstStyle>{}</a:lstStyle>", level(1, r#"algn="r""#, "", r#"sz="6000"/>"#)), 1);
    let document = deck.open();
    let assigned = execute_request(json!({"op":"assign_layout","deck":document["deck"],"slide_id":"slide-3","layout_id":cover})).unwrap();
    let moved = transaction(&document, json!([{"op":"replace","path":format!("/deck/slides/{}", index(&document)),"value":assigned["slides"][index(&document)]}]))["document"].clone();
    let title = &shown(find_text(slide(&moved), "title"))[0];
    assert_eq!((title.size, title.alignment.as_str(), title.line.clone()), (points(60.0), "right", percent(90000)));
    assert_eq!(find_text(slide(&moved), "subtitle")["text"], "");
    let bytes = saved(&moved);
    let again = opened(&bytes);
    assert_eq!(shown(find_text(slide(&again), "title")), shown(find_text(slide(&moved), "title")));
    assert_eq!(body(&bytes, SLIDE, "Title"), bare(&paragraph(0, "Quarterly review")));
}

/// A new style of a placeholder on a layout goes into its list style, where the texts of the slides take it from.
#[test]
fn a_new_style_of_a_layout_reaches_its_slides() {
    let document = Deck::default().open();
    let mut design = document["deck"]["design"].clone();
    let at = design["layouts"].as_array().unwrap().iter().position(|layout| layout["source_id"] == LAYOUT).unwrap();
    for element in design["layouts"][at]["elements"].as_array_mut().unwrap() {
        if element["format"]["placeholder"]["kind"] == "title" { element["font_size"] = json!(48); element["format"]["alignment"] = json!("left"); }
        else { element["color"] = json!("@accent1"); }
    }
    let updated = execute_request(json!({"op":"update_design","deck":document["deck"],"design":design})).unwrap();
    let mut operations = vec![json!({"op":"replace","path":"/deck/design","value":updated["design"]})];
    operations.push(json!({"op":"replace","path":format!("/deck/slides/{}", index(&document)),"value":updated["slides"][index(&document)]}));
    let changed = transaction(&document, json!(operations))["document"].clone();
    let title = &shown(text(&changed, "Title"))[0];
    assert_eq!((title.size, title.alignment.as_str()), (48.0, "left"));
    let bytes = saved(&changed);
    let again = opened(&bytes);
    for id in ["Title", "Content", "Note"] {
        assert_eq!(shown(text(&again, id)), shown(text(&changed, id)), "{id}");
        assert_eq!(body(&bytes, SLIDE, id), body(&Deck::default().bytes(), SLIDE, id), "{id}");
    }
    assert!(body(&bytes, LAYOUT, "Title 1").starts_with(r#"<p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr algn="l"><a:defRPr sz="3600"/></a:lvl1pPr></a:lstStyle>"#), "{}", body(&bytes, LAYOUT, "Title 1"));
    // Every level had the color of the first one.
    assert_eq!(body(&bytes, LAYOUT, "Content Placeholder 2").matches("accent1").count(), 9);
}

/// The findings of one code in a preview and in a preflight of the first eight slides, which are all that one request takes.
fn found(document: &Value, code: &str) -> [Vec<String>; 2] {
    let options = json!({"page_indices":(0..document["deck"]["slides"].as_array().unwrap().len().min(8)).collect::<Vec<_>>()});
    [("preview_presentation", "warnings"), ("preflight_presentation", "findings")].map(|(op, key)| {
        execute_request(json!({"op":op,"document":document,"options":options})).unwrap()[key].as_array().unwrap().iter().filter(|entry| entry["code"] == code).map(|entry| entry["message"].as_str().unwrap().to_owned()).collect()
    })
}

/// What the model does not have is drawn as near as it can be, named once for the deck, and kept in the file.
#[test]
fn styles_without_a_model_are_named_once_and_kept() {
    let mut deck = Deck::default();
    deck.body_style = deck.body_style.replace(r#"<a:buChar char="&#x2022;"/>"#, r#"<a:buClr><a:srgbClr val="C00000"><a:lumMod val="75000"/></a:srgbClr></a:buClr><a:buSzPct val="60000"/><a:buFont typeface="Wingdings"/><a:buChar char="§"/>"#).replace(r#"<a:buFont typeface="Arial" panose="020B0604020202020204" pitchFamily="34" charset="0"/>"#, "");
    deck.title_style = deck.title_style.replace(r#"kern="1200""#, r#"kern="1200" cap="all" spc="300""#);
    let result = open_result(&deck.bytes());
    let named = |warnings: &Value| -> Vec<String> { warnings.as_array().unwrap().iter().map(|warning| warning.as_str().unwrap().to_owned()).filter(|warning| warning.contains("TEXT_STYLE_APPROXIMATED")).collect() };
    let warnings = named(&result["warnings"]);
    assert_eq!(warnings.len(), 1, "{}", result["warnings"]);
    for name in ["bullets of a symbol font", "bullet sizes", "capitals", "letter spacing"] { assert!(warnings[0].contains(name), "{name}: {}", warnings[0]); }
    for name in ["picture bullets", "adjusted bullet colors", "strikethrough", "text outlines"] { assert!(!warnings[0].contains(name), "{name}: {}", warnings[0]); }
    let document = &result["document"];
    assert!(shown(text(document, "Content")).iter().all(|item| item.character == "\u{25aa}"));
    // A color with a change is one of the model.
    assert!(text(document, "Content")["format"]["paragraphs"].as_array().unwrap().iter().all(|paragraph| paragraph["bullet_color"] == "900000"), "{}", text(document, "Content"));
    for messages in found(document, "TEXT_STYLE_APPROXIMATED") { assert_eq!(messages.len(), 1, "{messages:?}"); }
    // A new paragraph has the bullet of its neighbours, and nothing of it is written.
    let changed = edit(document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":[{"runs":[{"text":"One"}]},{"runs":[{"text":"Two"}]}]}]));
    assert_eq!(body(&saved(&changed), SLIDE, "Content"), bare(r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>One</a:t></a:r></a:p><a:p><a:r><a:rPr lang="en-US"/><a:t>Two</a:t></a:r></a:p>"#));
    assert_eq!(shown(text(&opened(&saved(&changed)), "Content")), shown(text(&changed, "Content")));
    // Another bullet than the inherited one comes in the font of the text: a dash of Wingdings is a pencil.
    let changed = edit(document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":[{"bullet":"bullet","bullet_character":"-","runs":[{"text":"One"}]}]}]));
    assert_eq!(body(&saved(&changed), SLIDE, "Content"), bare(r#"<a:p><a:pPr><a:buFontTx/><a:buChar char="-"/></a:pPr><a:r><a:rPr lang="en-US"/><a:t>One</a:t></a:r></a:p>"#));
    // A deck without such styles has no finding.
    let document = Deck::default().open();
    for messages in found(&document, "TEXT_STYLE_APPROXIMATED") { assert!(messages.is_empty(), "{messages:?}"); }
}

/// The model has one direction, one column and one way to break lines. The names of what it lacks come from the text itself or from its parents, and
/// what the text states in the plain way counts first.
#[test]
fn directions_columns_and_text_that_does_not_wrap_are_named() {
    let named = |deck: &Deck| -> Vec<String> {
        let result = open_result(&deck.bytes());
        assert_eq!(saved(&result["document"]), deck.bytes());
        let warnings: Vec<_> = result["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str().unwrap().strip_prefix("TEXT_STYLE_APPROXIMATED: ")).collect();
        assert!(warnings.len() < 2, "{warnings:?}");
        warnings.first().map_or(Vec::new(), |warning| warning.split_once('(').unwrap().1.split_once(')').unwrap().0.split(", ").map(str::to_owned).collect())
    };
    let note = |attributes: &str, text: &str| { let mut deck = Deck::default(); deck.slide = shape(4, "Note", None, Some([838_200, 6_200_000, 5_000_000, 400_000]), "", text).replace("<a:bodyPr/>", &format!("<a:bodyPr {attributes}/>")); deck };
    let words = paragraph(0, "A text box");
    for (attributes, names) in [
        (r#"vert="eaVert""#, vec!["vertical text"]), (r#"vert="vert270" wrap="none""#, vec!["vertical text"]), (r#"rot="2700000""#, vec!["text turned in its shape"]), (r#"numCol="2" spcCol="180000""#, vec!["text columns"]),
        (r#"vert="horz" rot="0" numCol="1" wrap="square""#, vec![]), (r#"rot="21600000""#, vec![]), (r#"wrap="none""#, vec![]),
    ] {
        assert_eq!(named(&note(attributes, &words)), names, "{attributes}");
        // Nothing of an empty text shows.
        assert_eq!(named(&note(attributes, "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>")), Vec::<String>::new(), "{attributes}");
    }
    // Words that are longer than their shape run out of it in PowerPoint.
    let long = paragraph(0, &"A text box that goes on. ".repeat(5));
    assert_eq!(named(&note(r#"wrap="none""#, &long)), ["text that does not wrap"]);
    assert_eq!(named(&note(r#"wrap="square""#, &long)), Vec::<String>::new());
    // A placeholder has the direction of its layout, unless it states another one.
    let mut deck = Deck::default();
    deck.layout = deck.layout.replacen("<a:bodyPr/>", r#"<a:bodyPr vert="eaVert"/>"#, 1);
    assert_eq!(named(&deck), ["vertical text"]);
    deck.slide = deck.slide.replacen("<a:bodyPr/>", r#"<a:bodyPr vert="horz"/>"#, 1);
    assert_eq!(named(&deck), Vec::<String>::new());
    // The sample text of a layout shows on no slide.
    deck.slide = shape(4, "Note", None, Some([838_200, 6_200_000, 5_000_000, 400_000]), "", &words);
    assert_eq!(named(&deck), Vec::<String>::new());
}

/// A bullet has the color of its parents, that of its text or the one that its paragraph says, in the file and in the model.
#[test]
fn a_bullet_has_the_color_of_its_parents_unless_its_paragraph_says_another_one() {
    let item = |properties: &str, text: &str| format!("<a:p>{}{}</a:p>", if properties.is_empty() { String::new() } else { format!("<a:pPr>{properties}</a:pPr>") }, run(text));
    let color = |value: &str| format!(r#"<a:buClr><a:{}/></a:buClr>"#, if value.len() == 6 { format!(r#"srgbClr val="{value}""#) } else { format!(r#"schemeClr val="{value}""#) });
    let mut deck = Deck::default();
    deck.body_style = deck.body_style.replace(r#"<a:buFont typeface="Arial""#, &format!(r#"{}<a:buFont typeface="Arial""#, color("accent2")));
    deck.slide = shape(3, "Content", Some(r#"idx="1""#), None, "", &[item("", "Parents"), item(&color("AA0000"), "Own"), item("<a:buClrTx/>", "Text"), paragraph(1, "Below"), item("<a:buNone/>", "None")].concat());
    let document = deck.open();
    let colors = |document: &Value| text(document, "Content")["format"]["paragraphs"].as_array().unwrap().iter().map(|paragraph| paragraph["bullet_color"].as_str().unwrap_or("").to_owned()).collect::<Vec<_>>();
    // Where the parents give a color, a bullet that follows its text has the color of the text in the model.
    assert_eq!(colors(&document), ["@accent2", "AA0000", "@dk1", "@accent2", ""]);
    assert_eq!(saved(&document), deck.bytes());
    for messages in found(&document, "TEXT_STYLE_APPROXIMATED") { assert!(messages.is_empty(), "{messages:?}"); }

    let content = |document: &Value| body(&saved(document), SLIDE, "Content");
    let at = |field: &str| format!("/deck/slides/{}/elements/{}/{field}", index(&document), position(slide(&document), "Content"));
    let change = |operations: Value| {
        let changed = transaction(&document, operations)["document"].clone();
        assert_eq!(colors(&opened(&saved(&changed))), colors(&changed));
        changed
    };
    // Other words leave the colors as they are.
    let changed = change(json!([{"op":"replace","path":at("text"),"value":"Parents\nOther\nWords\nBelow\nNone"}]));
    assert_eq!(colors(&changed), colors(&document));
    let words = |text: &str| run(text).replace(r#" dirty="0""#, "");
    assert_eq!(content(&changed), content(&document).replace(&run("Own"), &words("Other")).replace(&run("Text"), &words("Words")));
    // The file says a color where it is not the one of the parents, and nothing where it is.
    let changed = change(json!([
        {"op":"add","path":at("format/paragraphs/0/bullet_color"),"value":"@accent3"},
        {"op":"replace","path":at("format/paragraphs/1/bullet_color"),"value":"@accent2"},
        {"op":"remove","path":at("format/paragraphs/2/bullet_color")},
        {"op":"replace","path":at("format/paragraphs/3/bullet_color"),"value":"00AA00"},
    ]));
    assert_eq!(colors(&changed), ["@accent3", "@accent2", "@accent2", "00AA00", ""]);
    let written = content(&changed);
    assert_eq!((written.matches("buClr").count(), written.contains("buClrTx")), (4, false), "{written}");
    assert!(written.contains(&format!("{}</a:pPr>{}", color("accent3"), words("Parents"))) && written.contains(&format!("{}</a:pPr>{}", color("00AA00"), words("Below"))), "{written}");
    // A new list takes the color of its parents.
    let changed = edit(&document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":[{"runs":[{"text":"One"}]},{"bullet":"numbered","runs":[{"text":"Two"}]},{"bullet":"none","runs":[{"text":"Three"}]}]}]));
    assert_eq!(colors(&changed), ["@accent2", "@accent2", ""]);
    // The third item stands in the paragraph that followed its text. Without a bullet that shows nowhere, so it stays.
    let written = content(&changed);
    assert_eq!((written.matches("<a:buClr>").count(), written.matches("<a:buClrTx/><a:buNone/>").count(), written.matches("buClrTx").count()), (0, 1, 1), "{written}");
}

/// A line break within a paragraph is one line of the model, and stays a line break in the file while the text keeps its lines.
#[test]
fn a_line_break_stays_within_its_paragraph() {
    let run = |properties: &str, text: &str| format!(r#"<a:r><a:rPr lang="en-US"{properties}/><a:t>{text}</a:t></a:r>"#);
    let source = |first: &str, second: &str, properties: &str| format!(r#"<a:p>{}<a:br><a:rPr lang="en-US"/></a:br>{}</a:p>{}"#, run(properties, first), run(properties, second), paragraph(1, "Next"));
    let deck = Deck { slide: shape(3, "Content", Some(r#"idx="1""#), None, "", &source("One", "two", "")), ..Default::default() };
    let document = deck.open();
    let items = shown(text(&document, "Content"));
    assert_eq!(text(&document, "Content")["text"], "One\ntwo\nNext");
    // The line behind the break has nothing but its words.
    let lines = text(&document, "Content")["format"]["paragraphs"].clone();
    assert_eq!((lines[1]["continued"].as_bool(), lines[1].as_object().unwrap().len()), (Some(true), 2), "{lines}");
    assert!(lines[0].get("continued").is_none() && lines[2].get("continued").is_none(), "{lines}");
    assert_eq!(items.iter().map(|item| (item.size, item.bullet.as_str(), item.margin, item.before["value"].as_u64())).collect::<Vec<_>>(), [
        (points(28.0), "bullet", 228_600, Some(1000)), (points(28.0), "none", 228_600, None), (points(24.0), "bullet", 685_800, Some(500)),
    ]);
    assert_eq!(saved(&document), deck.bytes());
    let bold = edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Content"],"style":{"bold":true}}]));
    assert_eq!(body(&saved(&bold), SLIDE, "Content"), bare(&source("One", "two", r#" b="1""#).replace(r#" dirty="0"/>"#, r#" b="1"/>"#)));
    let at = format!("/deck/slides/{}/elements/{}/text", index(&document), position(slide(&document), "Content"));
    let changed = transaction(&document, json!([{"op":"replace","path":at,"value":"One\nthree\nNext"}]))["document"].clone();
    assert_eq!(body(&saved(&changed), SLIDE, "Content"), bare(&source("One", "three", "")));
    assert_eq!(shown(text(&opened(&saved(&changed)), "Content")), shown(text(&changed, "Content")));
}

/// `Deck` with these paragraphs in its text box, and the two addresses that their links may name.
fn linked(paragraphs: &str) -> Value {
    let slide = shape(4, "Note", None, Some([838_200, 838_200, 5_000_000, 2_400_000]), "", paragraphs);
    let mut package = Package::open(Deck { slide, ..Deck::default() }.bytes()).unwrap();
    let path = "ppt/slides/_rels/slide3.xml.rels";
    let links = ["docs", "terms"].map(|id| format!(r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/{id}" TargetMode="External"/>"#)).concat();
    let relations = package.text(path).unwrap().replace("</Relationships>", &format!("{links}</Relationships>"));
    package.replace_part(path, relations.into_bytes()).unwrap();
    opened(&package.save().unwrap())
}

/// Paragraphs of the file from lines with `[words](docs)` for a link and `~words~` for a strike-through.
fn marked(lines: &[&str]) -> String {
    lines.iter().map(|line| {
        let mut result = String::from("<a:p>");
        let mut rest = *line;
        let mut write = |text: &str, attributes: &str, content: &str| if !text.is_empty() { result.push_str(&format!(r#"<a:r><a:rPr lang="en-US"{attributes}>{content}</a:rPr><a:t>{text}</a:t></a:r>"#)); };
        while let Some(at) = rest.find(['[', '~']) {
            write(&rest[..at], "", "");
            let struck = rest[at..].starts_with('~');
            let end = at + 1 + rest[at + 1..].find(if struck { '~' } else { ']' }).unwrap();
            let words = &rest[at + 1..end];
            if struck { write(words, r#" strike="sngStrike""#, ""); rest = &rest[end + 1..]; continue; }
            let close = end + rest[end..].find(')').unwrap();
            write(words, "", &format!(r#"<a:hlinkClick r:id="{}"/>"#, &rest[end + 2..close]));
            rest = &rest[close + 1..];
        }
        write(rest, "", "");
        result + "</a:p>"
    }).collect()
}

/// The lines of the text box in the saved file, as `marked` takes them.
fn marks(document: &Value) -> Vec<String> {
    let bytes = saved(document);
    let xml = body(&bytes, SLIDE, "Note").replacen("<p:txBody", &format!(r#"<p:txBody xmlns:p="{P}" xmlns:a="{A}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#), 1);
    let parsed = roxmltree::Document::parse(&xml).unwrap();
    assert_eq!(shown(text(&opened(&bytes), "Note")), shown(text(document, "Note")));
    parsed.descendants().filter(|node| node.has_tag_name((A, "p"))).map(|paragraph| paragraph.children().filter(|node| node.has_tag_name((A, "r"))).map(|run| {
        let part = |name: &str| run.descendants().find(|node| node.has_tag_name((A, name)));
        let mut words = part("t").and_then(|node| node.text()).unwrap_or_default().to_owned();
        if part("rPr").and_then(|node| node.attribute("strike")).is_some_and(|value| value != "noStrike") { words = format!("~{words}~"); }
        match part("hlinkClick") { Some(link) => format!("[{words}]({})", link.attribute(("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "id")).unwrap()), None => words }
    }).collect()).collect()
}

/// The model has no link and no strike-through for a part of a text. An edit leaves them with their words, wherever these go, and takes them
/// away with the words.
#[test]
fn links_and_strike_through_stay_with_their_words() {
    let lines = ["See [docs](docs) for details", "Second line of words"];
    let document = linked(&marked(&lines));
    let bold = |document: &Value, start: usize, end: usize| request(document, json!({"op":"format_text","slide_id":"slide-3","id":"Note","start":start,"end":end,"style":{"bold":true}})).unwrap()["document"].clone();
    let write = |document: &Value, lines: &[&str]| request(document, json!({"op":"replace_text_content","slide_id":"slide-3","id":"Note","text":lines.join("\n")})).unwrap()["document"].clone();
    // An edit of another line, or of other words of the line.
    assert_eq!(marks(&bold(&document, 36, 41)), lines[..1].iter().copied().chain(["Second line of words"]).collect::<Vec<_>>());
    assert_eq!(marks(&bold(&document, 0, 3)), lines);
    assert_eq!(marks(&bold(&document, 5, 7)), ["See [d](docs)[oc](docs)[s](docs) for details", lines[1]]);
    assert_eq!(marks(&write(&document, &["See docs for more", lines[1]])), ["See [docs](docs) for more", lines[1]]);
    assert_eq!(marks(&write(&document, &["Now see our new docs for details", lines[1]])), ["Now see our new [docs](docs) for details", lines[1]]);
    assert_eq!(marks(&write(&document, &["See doc pages for details", lines[1]])), ["See [doc pages](docs) for details", lines[1]]);
    assert_eq!(marks(&write(&document, &["Nothing of it", lines[1]])), ["Nothing of it", lines[1]]);
    for (before, text, after) in [
        ("[Docs](docs) have the details", "Docs have all details", "[Docs](docs) have all details"),
        ("Read [docs](docs) and [terms](terms) first", "Read docs and terms now", "Read [docs](docs) and [terms](terms) now"),
        ("~100~ now 80 dollars", "100 now 70 dollars", "~100~ now 70 dollars"),
        // A text that is a link as a whole stays one, with the words that are new in it.
        ("[Read the docs](docs)", "Read all of the docs", "[Read all of the docs](docs)"),
    ] { assert_eq!(marks(&write(&linked(&marked(&[before])), &[text])), [after], "{before}"); }

    // Lines that go, come and move.
    let lines = ["Alpha", "~Old price 100~", "[Read the docs](docs)", "Gamma", "Delta"];
    let document = linked(&marked(&lines));
    let rich = |lines: &[&str]| edit(&document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Note","paragraphs":lines.iter().map(|line| json!({"runs":[{"text":line}]})).collect::<Vec<_>>()}]));
    let [alpha, price, docs, gamma, delta] = ["Alpha", "Old price 100", "Read the docs", "Gamma", "Delta"];
    for (text, expected) in [
        (vec![alpha, docs, gamma, delta], vec![alpha, lines[2], gamma, delta]),
        (vec![alpha, docs, gamma, delta, "Epsilon"], vec![alpha, lines[2], gamma, delta, "Epsilon"]),
        (vec![alpha, gamma, price, docs, delta], vec![alpha, gamma, lines[1], lines[2], delta]),
        (vec![alpha, "Beta", price, docs, gamma, "Last"], vec![alpha, "Beta", lines[1], lines[2], gamma, "Last"]),
        (vec!["First", alpha, "Old price 90", docs, gamma, delta], vec!["First", alpha, "~Old price 90~", lines[2], gamma, delta]),
    ] {
        assert_eq!(marks(&rich(&text)), expected, "{text:?}");
        assert_eq!(marks(&write(&document, &text)), expected, "{text:?}");
    }
}

/// Some programs write a line feed into the text of a run. The model starts a new line there, and an edited paragraph has a line break.
/// The numbers of a list go on behind a line break. Edits keep the break in its paragraph, set one, or make a paragraph of the line.
#[test]
fn a_list_goes_on_behind_a_line_break() {
    let numbered = r#"<a:pPr marL="514350" indent="-514350"><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr>"#;
    let item = |lines: &[&str]| format!("<a:p>{numbered}{}</a:p>", lines.iter().map(|line| run(line)).collect::<Vec<_>>().join(r#"<a:br><a:rPr lang="en-US" dirty="0"/></a:br>"#));
    let deck = |items: &[&[&str]]| Deck { slide: shape(3, "Content", Some(r#"idx="1""#), None, "", &items.iter().map(|lines| item(lines)).collect::<String>()), ..Default::default() };
    let source = deck(&[&["One"], &["Two", "with more"], &["Three"]]);
    let document = source.open();
    let height = |document: &Value| {
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-3" && entry["element_id"] == "Content").unwrap()["measured_height"].as_f64().unwrap()
    };
    // The break adds a line and no space before it.
    let line = height(&document) - height(&deck(&[&["One"], &["Two"], &["Three"]]).open());
    assert!((line - points(28.0) * LINE).abs() < 0.5, "{line}");
    let lines = |document: &Value| shown(text(document, "Content")).into_iter().map(|line| (line.bullet, line.margin, line.indent)).collect::<Vec<_>>();
    let (number, below) = (("numbered".to_owned(), 514_350, -514_350), ("none".to_owned(), 514_350, 0));
    assert_eq!(lines(&document), [number.clone(), number.clone(), below.clone(), number.clone()]);
    assert_eq!(agrees(&document, "opened"), source.bytes());
    let xml = |document: &Value, step: &str| body(&agrees(document, step), SLIDE, "Content");
    // Words that were written anew lose the mark of the spelling check, the break before them keeps its own.
    let paragraph = |lines: &[&str]| item(lines).replace(r#"<a:r><a:rPr lang="en-US" dirty="0"/>"#, r#"<a:r><a:rPr lang="en-US"/>"#);
    let write = |lines: &str| request(&document, json!({"op":"replace_text_content","slide_id":"slide-3","id":"Content","text":lines})).unwrap()["document"].clone();
    let words = xml(&write("One\nTwo\nwith other words\nThree"), "words");
    assert_eq!(words, bare(&[item(&["One"]), paragraph(&["Two", "with other words"]), item(&["Three"])].concat()));
    let added = write("One\nTwo\nwith more\nNew\nThree");
    assert_eq!(lines(&added), [number.clone(), number.clone(), below.clone(), number.clone(), number.clone()]);
    assert_eq!(xml(&added, "added"), bare(&[item(&["One"]), item(&["Two", "with more"]), paragraph(&["New"]), item(&["Three"])].concat()));
    // A client sets and takes away a break with the lines of the text.
    let rich = |flags: &[(&str, bool)]| {
        let look = text(&document, "Content")["format"]["paragraphs"][0].clone();
        let lines: Vec<_> = flags.iter().map(|(words, continued)| if *continued { json!({"continued":true,"runs":[{"text":words}]}) } else { let mut line = look.clone(); line["runs"] = json!([{"text":words}]); line }).collect();
        edit(&document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":lines}]))
    };
    let apart = rich(&[("One", false), ("Two", false), ("with more", false), ("Three", false)]);
    assert_eq!(lines(&apart), vec![number.clone(); 4]);
    assert_eq!(xml(&apart, "apart"), bare(&[item(&["One"]), paragraph(&["Two"]), paragraph(&["with more"]), item(&["Three"])].concat()));
    let together = rich(&[("One", false), ("Two", true), ("with more", true), ("Three", false)]);
    assert_eq!(lines(&together), [number.clone(), below.clone(), below.clone(), number.clone()]);
    let joined = xml(&together, "together");
    assert_eq!((joined.matches("<a:p>").count(), joined.matches("<a:br>").count(), joined.matches("<a:buAutoNum").count()), (2, 2, 2), "{joined}");
    let longer = rich(&[("One", false), ("Two", false), ("with more", true), ("and more", true), ("Three", true)]);
    let longer = xml(&longer, "longer");
    assert_eq!((longer.matches("<a:p>").count(), longer.matches("<a:br>").count()), (2, 3), "{longer}");
    // A style of the whole text reaches the lines and the breaks between them.
    let bold = edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Content"],"style":{"bold":true}}]));
    assert_eq!(shown(text(&bold, "Content")).iter().filter(|line| line.bold).count(), 4);
    agrees(&bold, "bold");
}

#[test]
fn a_line_feed_within_a_run_is_a_line_of_the_text() {
    let document = linked("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>One\ntwo</a:t></a:r></a:p><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>Three</a:t></a:r></a:p>");
    assert_eq!(text(&document, "Note")["text"], "One\ntwo\nThree");
    let write = |lines: &str| request(&document, json!({"op":"replace_text_content","slide_id":"slide-3","id":"Note","text":lines})).unwrap()["document"].clone();
    let run = |text: &str| format!(r#"<a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r>"#);
    let paragraphs = |document: &Value| { let xml = body(&saved(document), SLIDE, "Note"); xml[xml.find("<a:p>").unwrap()..xml.find("</p:txBody>").unwrap()].to_owned() };
    assert_eq!(paragraphs(&write("One\ntwo\nFour")), format!("<a:p>{}</a:p><a:p>{}</a:p>", run("One\ntwo"), run("Four")));
    assert_eq!(paragraphs(&write("One\nand two\nThree")), format!("<a:p>{}<a:br><a:rPr lang=\"en-US\"/></a:br>{}</a:p><a:p>{}</a:p>", run("One"), run("and two"), run("Three")));
}

/// A text keeps its look and its place on a layout that has no placeholder for it. The file states then what the old layout gave it.
#[test]
fn a_text_without_its_placeholder_states_its_look() {
    let source = Deck::default();
    let document = source.open();
    let blank = document["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["elements"].as_array().unwrap().is_empty()).unwrap()["id"].clone();
    let at = format!("/deck/slides/{}", index(&document));
    let assign = |document: &Value, layout: &Value| {
        let assigned = execute_request(json!({"op":"assign_layout","deck":document["deck"],"slide_id":"slide-3","layout_id":layout})).unwrap();
        transaction(document, json!([{"op":"replace","path":at,"value":assigned["slides"][index(document)]}]))["document"].clone()
    };
    let moved = assign(&document, &blank);
    let again = opened(&saved(&moved));
    for id in ["Title", "Content", "Note"] {
        let [before, model, file] = [&document, &moved, &again].map(|document| text(document, id));
        assert_eq!(shown(model), shown(before), "{id}");
        assert_eq!(shown(file), shown(model), "{id}");
        for key in ["x", "y", "width", "height"] { assert!((file[key].as_f64().unwrap() - before[key].as_f64().unwrap()).abs() < 0.01, "{id}: {key}"); }
        for key in ["vertical", "padding"] { assert_eq!(file["format"][key], before["format"][key], "{id}: {key}"); }
        assert!(file["format"]["placeholder"].is_null(), "{id}");
    }
    // Another edit after that writes no more than itself, and the way back leaves nothing of it.
    let bold = edit(&moved, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Title"],"style":{"bold":true}}]));
    assert_eq!(shown(text(&opened(&saved(&bold)), "Title")), shown(text(&bold, "Title")));
}

/// A composed slide takes its page number to a layout that has no place for one. The number stays a field and looks as it did.
#[test]
fn a_page_number_goes_to_a_layout_without_one() {
    let created = execute_request(json!({"op":"create_presentation","id":"numbers","title":"Numbers","setup":{"design_preset":"trust"}})).unwrap();
    let created = created.get("document").unwrap_or(&created).clone();
    let added = execute_request(json!({"op":"edit_slides","document":created,"expected_revision":created["revision"],"operations":[{"op":"insert","id":"measures","title":"Measures"}]})).unwrap()["document"].clone();
    let card = |label: &str| json!({"kind":"cards","items":[{"label":label,"detail":"Widens the scope."}]});
    let composed = edit(&added, json!([{"op":"compose_slide","slide_id":"measures","id":"c","spec":{"title":"Three measures","footer":"Internal","pattern":{"id":"columns/3"},
        "slots":{"column-1":card("First"),"column-2":card("Second"),"column-3":card("Third")}}}]));
    let document = opened(&saved(&composed));
    let at = document["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == "measures").unwrap();
    let number = |document: &Value| { let slide = &document["deck"]["slides"][at]; slide["elements"][position(slide, "c-page")].clone() };
    let before = number(&document);
    assert_eq!(before["format"]["placeholder"]["kind"], "slide_number");
    for layout in ["preset-cover", "preset-section"] {
        let assigned = execute_request(json!({"op":"assign_layout","deck":document["deck"],"slide_id":"measures","layout_id":layout})).unwrap();
        let moved = transaction(&document, json!([{"op":"replace","path":format!("/deck/slides/{at}"),"value":assigned["slides"][at]}]))["document"].clone();
        let after = number(&opened(&saved(&moved)));
        assert!(after["format"]["placeholder"].is_null(), "{layout}");
        assert_eq!(place(&after), place(&before), "{layout}");
        assert_eq!(shown(&after), shown(&before).into_iter().map(|line| Shown { line: percent(95_833), ..line }).collect::<Vec<_>>(), "{layout}");
        assert_eq!(after["format"]["paragraphs"][0]["runs"][0]["field"], before["format"]["paragraphs"][0]["runs"][0]["field"], "{layout}");
    }
}

/// A change of the design as the clients send it: with the slides that `update_design` gives them.
fn redesign(document: &Value, change: impl Fn(&mut Value)) -> Value {
    let mut design = document["deck"]["design"].clone();
    change(&mut design);
    let updated = execute_request(json!({"op":"update_design","deck":document["deck"],"design":design})).unwrap();
    transaction(document, json!([{"op":"replace","path":"/deck/design","value":updated["design"]},{"op":"replace","path":"/deck/slides","value":updated["slides"]}]))["document"].clone()
}

fn assign(document: &Value, layout: &Value) -> Value {
    let assigned = execute_request(json!({"op":"assign_layout","deck":document["deck"],"slide_id":"slide-3","layout_id":layout})).unwrap();
    transaction(document, json!([{"op":"replace","path":format!("/deck/slides/{}", index(document)),"value":assigned["slides"][index(document)]}]))["document"].clone()
}

/// The text of a placeholder of a layout (by the path of its part) or of the master.
fn sample<'a>(design: &'a mut Value, source: &str, kind: &str) -> &'a mut Value {
    let parts = if source == MASTER { &mut design["masters"] } else { &mut design["layouts"] };
    let part = parts.as_array_mut().unwrap().iter_mut().find(|part| part["source_id"] == source || source == MASTER).unwrap();
    part["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["format"]["placeholder"]["kind"] == kind).unwrap_or_else(|| panic!("{kind}"))
}

fn place(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|key| (element[key].as_f64().unwrap() * 100.0).round() / 100.0) }

/// Saves a deck and checks that the file shows the texts of the open slide, its layouts and its master as the deck does.
fn agrees(document: &Value, step: &str) -> Vec<u8> {
    let bytes = saved(document);
    let again = opened(&bytes);
    let texts = |elements: &Value| elements.as_array().unwrap().iter().filter(|element| element["type"] == "text").cloned().collect::<Vec<_>>();
    let compare = |left: &Value, right: &Value, part: &str| {
        let (left, right) = (texts(left), texts(right));
        assert_eq!(left.len(), right.len(), "{step}: {part}");
        for (left, right) in left.iter().zip(&right) {
            let id = &left["id"];
            // An open line spacing is 95.833 % in the model, and the file says so.
            let looks = |element: &Value| shown(element).into_iter().map(|line| Shown { line: if line.line.is_null() { percent(95_833) } else { line.line.clone() }, ..line }).collect::<Vec<_>>();
            assert_eq!(looks(left), looks(right), "{step}: {part}, {id}");
            assert_eq!(place(left), place(right), "{step}: {part}, {id}");
            for key in ["vertical", "padding", "hyperlink", "placeholder"] { assert_eq!(left["format"][key], right["format"][key], "{step}: {part}, {id}, {key}"); }
        }
    };
    compare(&slide(document)["elements"], &slide(&again)["elements"], "slide");
    for kind in ["layouts", "masters"] {
        for (left, right) in document["deck"]["design"][kind].as_array().unwrap().iter().zip(again["deck"]["design"][kind].as_array().unwrap()) { compare(&left["elements"], &right["elements"], left["name"].as_str().unwrap()); }
    }
    bytes
}

const OWN_PLACE: Option<[i64; 4]> = Some([952_500, 952_500, 9_525_000, 952_500]);

/// A text that has a place or a style of its own takes the rest from the layout. An edit of the layout or of its master changes that rest, and
/// the deck shows it as the file does. The XML of the text stays as it was.
#[test]
fn an_edit_of_the_design_reaches_texts_with_a_style_of_their_own() {
    let mut deck = Deck::default();
    let mixed = [paragraph(0, "First level"), format!(r#"<a:p><a:pPr lvl="1"/><a:r><a:rPr lang="en-US" i="1"/><a:t>Second </a:t></a:r>{}</a:p>"#, run("level"))].concat();
    deck.slide = [shape(2, "Title", Some(r#"type="title""#), OWN_PLACE, "", &paragraph(0, "Quarterly review")), shape(3, "Content", Some(r#"idx="1""#), None, "", &mixed), shape(4, "Note", None, BODY, "", &paragraph(0, "A text box"))].concat();
    let document = deck.open();
    let own = place(text(&document, "Title"));
    for source in [LAYOUT, MASTER] {
        let changed = redesign(&document, |design| {
            let title = sample(design, source, "title");
            title["font_size"] = json!(48); title["format"]["alignment"] = json!("right"); title["y"] = json!(80);
            let body = sample(design, source, "body");
            body["font_size"] = json!(30); body["y"] = json!(210); body["height"] = json!(440);
        });
        let title = text(&changed, "Title");
        assert_eq!((shown(title)[0].size, shown(title)[0].alignment.as_str(), place(title)), (48.0, "right", own), "{source}");
        let content = text(&changed, "Content");
        assert_eq!(shown(content).iter().map(|line| (line.size, line.italic)).collect::<Vec<_>>(), [(30.0, false), (points(24.0), true)], "{source}");
        assert_eq!(content["format"]["paragraphs"][1]["runs"][1]["style"]["italic"].as_bool(), None, "{source}");
        assert_eq!((content["y"].clone(), content["height"].clone()), (json!(210.0), json!(440.0)), "{source}");
        let bytes = agrees(&changed, source);
        let slide = |bytes: &[u8]| Package::open(bytes.to_vec()).unwrap().text(SLIDE).unwrap().to_owned();
        assert_eq!(slide(&bytes), slide(&deck.bytes()), "{source}");
        // A client that sends the design alone gets the same.
        let design = json!([{"op":"replace","path":"/deck/design","value":changed["deck"]["design"]}]);
        let alone = transaction(&document, design);
        assert_eq!(alone["document"]["deck"], changed["deck"], "{source}");
        let undone = execute_request(json!({"op":"undo_transaction","document":alone["document"],"expected_revision":alone["document"]["revision"],"receipt":alone["receipt"]})).unwrap();
        assert_eq!(saved(&undone["document"]), deck.bytes(), "{source}");
        // What is written after that takes the edited style, level by level.
        let lines = json!([{"runs":[{"text":"New"}]},{"level":1,"runs":[{"text":"Below"}]}]);
        let next = edit(&changed, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":lines}]));
        assert_eq!(shown(text(&next, "Content")).iter().map(|line| line.size).collect::<Vec<_>>(), [30.0, points(24.0)], "{source}");
        agrees(&next, source);
    }
}

/// The layouts take from the master what they leave open. A layout that gets back the look that it had before an edit of the master states it.
#[test]
fn a_layout_shows_what_its_edited_master_gives_it() {
    let mut deck = Deck::default();
    deck.cover = deck.cover.replacen("<a:lstStyle/>", &format!("<a:lstStyle>{}</a:lstStyle>", level(1, "", "", r#"sz="6000"/>"#)), 1);
    let document = deck.open();
    let size = |document: &Value, source: &str| shown(layout(document, source)["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "title").unwrap())[0].size;
    let small = redesign(&document, |design| { let title = sample(design, MASTER, "title"); title["font_size"] = json!(36); title["color"] = json!("@accent2"); });
    assert_eq!((size(&small, LAYOUT), size(&small, COVER)), (36.0, points(60.0)));
    assert_eq!(shown(layout(&small, COVER)["elements"].as_array().unwrap().first().unwrap())[0].color, "@accent2");
    let bytes = agrees(&small, "master");
    for path in [LAYOUT, COVER] { assert_eq!(Package::open(bytes.clone()).unwrap().text(path).unwrap(), Package::open(deck.bytes()).unwrap().text(path).unwrap(), "{path}"); }
    let back = redesign(&small, |design| sample(design, LAYOUT, "title")["font_size"] = json!(points(44.0)));
    assert_eq!((size(&back, LAYOUT), shown(text(&back, "Title"))[0].size), (points(44.0), points(44.0)));
    let bytes = agrees(&back, "layout");
    assert!(body(&bytes, LAYOUT, "Title 1").contains(r#"<a:defRPr sz="4400"/>"#), "{}", body(&bytes, LAYOUT, "Title 1"));
}

/// On another layout a text takes the place and the style of its new placeholder, but for what it states itself: that is how PowerPoint shows
/// it. The same layout once more takes its own style away.
#[test]
fn another_layout_leaves_a_text_its_own_style() {
    let link = |bytes: Vec<u8>| {
        let mut package = Package::open(bytes).unwrap();
        let relations = "ppt/slides/_rels/slide3.xml.rels";
        let xml = package.text(relations).unwrap().replace("</Relationships>", r#"<Relationship Id="rId90" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/></Relationships>"#);
        package.replace_part(relations, xml.into_bytes()).unwrap(); package.save().unwrap()
    };
    let title = format!(r#"<a:p><a:r><a:rPr lang="en-US" sz="6000"><a:hlinkClick xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId90"/></a:rPr><a:t>Quarterly review</a:t></a:r></a:p>"#);
    let mut deck = Deck::default();
    deck.slide = [shape(2, "Title", Some(r#"type="title""#), OWN_PLACE, "", &title), shape(3, "Content", Some(r#"idx="1""#), None, "", &body_text())].concat();
    deck.cover = deck.cover.replacen("<a:lstStyle/>", &format!("<a:lstStyle>{}</a:lstStyle>", level(1, r#"algn="r""#, "", r#"sz="5400" b="1"/>"#)), 1);
    let document = opened(&link(deck.bytes()));
    let cover = layout(&document, COVER)["id"].clone();
    let moved = assign(&document, &cover);
    let bytes = agrees(&moved, "cover");
    let element = text(&moved, "Title");
    let look = &shown(element)[0];
    assert_eq!((look.size, look.bold, look.alignment.as_str(), element["format"]["hyperlink"].as_str()), (points(60.0), true, "right", Some("https://example.com/")));
    assert_eq!(place(element), [160.0, 117.83, 960.0, 250.67]);
    assert_eq!(body(&bytes, SLIDE, "Title"), bare(&title));
    let again = assign(&moved, &cover);
    assert_eq!(shown(text(&again, "Title"))[0].size, points(54.0));
    assert_eq!(text(&again, "Title")["format"]["hyperlink"], "https://example.com/");
    agrees(&again, "cover again");
}

/// What the model does not have stays with a text whose layout was edited or exchanged: nothing of the text is written.
#[test]
fn a_text_of_more_than_the_model_has_stays_on_an_edited_layout() {
    let title = r#"<a:p><a:r><a:rPr lang="en-US" cap="all" strike="sngStrike"/><a:t>Page </a:t></a:r><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-US" cap="all"/><a:t>3</a:t></a:fld></a:p>"#;
    let equation = r#"<a:p><a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>x</m:t></m:r></m:oMath></a14:m></a:p>"#;
    let mut deck = Deck::default();
    deck.slide = [shape(2, "Title", Some(r#"type="title""#), None, "", title), shape(3, "Content", Some(r#"idx="1""#), None, "", &format!("{}{equation}", paragraph(0, "First level")))].concat();
    deck.cover = [shape(2, "Title 1", Some(r#"type="title""#), OWN_PLACE, &level(1, "", "", r#"sz="5400"/>"#), &paragraph(0, "Click to edit")), shape(3, "Content Placeholder 2", Some(r#"idx="1""#), Some([1_905_000, 2_857_500, 7_620_000, 2_857_500]), "", SAMPLE)].concat();
    let document = deck.open();
    let changed = redesign(&document, |design| { sample(design, LAYOUT, "title")["font_size"] = json!(40); sample(design, LAYOUT, "body")["color"] = json!("@accent1"); });
    assert_eq!((shown(text(&changed, "Title"))[0].size, shown(text(&changed, "Content"))[0].color.as_str()), (40.0, "@accent1"));
    let moved = assign(&document, &layout(&document, COVER)["id"]);
    assert_eq!((shown(text(&moved, "Title"))[0].size, place(text(&moved, "Content"))), (points(54.0), [200.0, 300.0, 800.0, 300.0]));
    for (step, document) in [("edited", &changed), ("exchanged", &moved)] {
        let bytes = agrees(document, step);
        assert_eq!(body(&bytes, SLIDE, "Title"), bare(title), "{step}");
        assert_eq!(body(&bytes, SLIDE, "Content"), bare(&format!("{}{equation}", paragraph(0, "First level"))), "{step}");
    }
}

/// The layouts of a design preset have one style for all of a text. What its levels had from the master of the file goes, and what the text
/// states for a part of itself stays.
#[test]
fn a_design_preset_gives_all_levels_its_style() {
    let mut deck = Deck::default();
    deck.slide = deck.slide.replace(&run("Third level"), r#"<a:r><a:rPr lang="en-US" b="1"/><a:t>Third level</a:t></a:r>"#);
    let document = deck.open();
    let applied = execute_request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":"public"})).unwrap();
    let preset = |deck: &Value| transaction(&document, json!([{"op":"replace","path":"/deck/design","value":deck["design"]},{"op":"replace","path":"/deck/slides","value":deck["slides"]}]))["document"].clone();
    let applied = preset(&applied);
    let content = applied["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["id"] == "preset-title-content").unwrap().clone();
    let moved = assign(&applied, &content["id"]);
    agrees(&moved, "preset");
    let template = content["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "body").unwrap();
    let lines = shown(text(&moved, "Content"));
    assert_eq!(lines.iter().map(|line| (line.size, line.bold)).collect::<Vec<_>>(), [false, false, true, false].map(|bold| (template["font_size"].as_f64().unwrap(), bold)));
    // The way back gives the levels their styles again.
    let back = assign(&moved, &layout(&document, LAYOUT)["id"]);
    agrees(&back, "back");
    assert_eq!(shown(text(&back, "Content")), shown(text(&document, "Content")));
}

/// A line break has the height of an empty line, which the size of the text changes as well.
#[test]
fn line_breaks_take_a_new_size() {
    let broken = |properties: &str| bare(&format!(r#"<a:p><a:r><a:rPr lang="en-US"{properties}/><a:t>First</a:t></a:r><a:br><a:rPr lang="en-US"{properties}/></a:br><a:br><a:rPr lang="en-US"{properties}/></a:br><a:r><a:rPr lang="en-US"{properties}/><a:t>Third</a:t></a:r></a:p>"#));
    for before in ["", r#" sz="2800""#] {
        let mut deck = Deck::default();
        let inner = broken(before);
        deck.slide = deck.slide.replace(&body_text(), &inner[inner.find("<a:p>").unwrap()..inner.find("</p:txBody>").unwrap()]);
        let sized = edit(&deck.open(), json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Content"],"style":{"font_size":20}}]));
        let xml = body(&agrees(&sized, before), SLIDE, "Content");
        // A break behind words keeps what it leaves open: the words give the line its height.
        let expected = if before.is_empty() { broken(r#" sz="1500""#).replacen(r#"<a:br><a:rPr lang="en-US" sz="1500"/>"#, r#"<a:br><a:rPr lang="en-US"/>"#, 1) } else { broken(r#" sz="1500""#) };
        assert_eq!(xml, expected, "{before}");
    }
}

/// The model takes 256 paragraphs with a style of their own. A text of more has the style of its element, and its other edits go on.
#[test]
fn a_text_of_many_lines_takes_edits() {
    let mut deck = Deck::default();
    deck.slide = deck.slide.replace(&body_text(), &(0..300).map(|line| paragraph(line % 2, &format!("Line {line}"))).collect::<String>());
    let document = deck.open();
    let placed = edit(&document, json!([{"op":"set_frame","slide_id":"slide-3","id":"Content","frame":{"x":100,"y":200,"width":1000,"height":400}}]));
    assert_eq!(body(&agrees(&placed, "place"), SLIDE, "Content"), body(&deck.bytes(), SLIDE, "Content"));
    edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Content"],"style":{"color":"C00000"}}]));
}

/// A paragraph that gets another level takes the style of that one, but for what it states itself.
#[test]
fn a_paragraph_takes_the_style_of_its_new_level() {
    let mut deck = Deck::default();
    deck.slide = deck.slide.replace(&run("First again"), r#"<a:r><a:rPr lang="en-US" sz="3200" dirty="0"/><a:t>First again</a:t></a:r>"#);
    let document = deck.open();
    let mut paragraphs = text(&document, "Content")["format"]["paragraphs"].clone();
    for (index, level) in [(0, json!(1)), (2, Value::Null), (3, json!(2))] { if level.is_null() { paragraphs[index].as_object_mut().unwrap().remove("level"); } else { paragraphs[index]["level"] = level; } }
    let changed = edit(&document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":paragraphs}]));
    agrees(&changed, "levels");
    let lines = shown(text(&changed, "Content"));
    assert_eq!(lines.iter().map(|line| (line.size, line.margin)).collect::<Vec<_>>(), [(points(24.0), 685_800), (points(24.0), 685_800), (points(28.0), 228_600), (points(32.0), 1_143_000)]);
}

/// A paragraph cannot say that it is without the tab stops of its layout. An edit that wants no more than that is refused, not passed over.
#[test]
fn inherited_tab_stops_are_not_taken_away_silently() {
    let mut deck = Deck::default();
    let stop = r#"<a:tabLst><a:tab pos="1828800" algn="l"/></a:tabLst>"#;
    deck.layout = [shape(2, "Title 1", Some(r#"type="title""#), None, "", &paragraph(0, "Click to edit")), shape(3, "Content Placeholder 2", Some(r#"idx="1""#), None, &format!("<a:lvl1pPr>{stop}</a:lvl1pPr>"), SAMPLE)].concat();
    let document = deck.open();
    let without = |words: &str| { let mut paragraphs = text(&document, "Content")["format"]["paragraphs"].clone(); for paragraph in paragraphs.as_array_mut().unwrap() { paragraph.as_object_mut().unwrap().remove("tabs"); } paragraphs[0]["runs"][0]["text"] = json!(words); paragraphs };
    let write = |words: &str| request(&document, json!({"op":"apply_operations","operations":[{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":without(words)}]}));
    let refused = write("First level").unwrap_err();
    assert!(refused.contains("tab stops"), "{refused}");
    let words = write("Other words").unwrap()["document"].clone();
    assert_eq!(text(&words, "Content")["format"]["paragraphs"][0]["tabs"][0]["position"], 1_828_800);
    agrees(&words, "words");
}

/// A text that PowerPoint shrank to fit its frame keeps its sizes in the model. What draws, measures or checks it goes by the scale.
#[test]
fn a_text_that_powerpoint_shrank_is_drawn_and_checked_with_its_scale() {
    let deck = |fit: &str| {
        let mut deck = Deck::default();
        deck.slide = deck.slide.replacen(&format!("<a:bodyPr/><a:lstStyle/>{}", body_text()), &format!("<a:bodyPr>{fit}</a:bodyPr><a:lstStyle/>{}", body_text()), 1);
        deck
    };
    let shrunk = deck(r#"<a:normAutofit fontScale="40000" lnSpcReduction="20000"/>"#);
    let (document, whole) = (shrunk.open(), deck("<a:normAutofit/>").open());
    assert_eq!(text(&document, "Content")["format"]["autofit"], json!({"font_scale":40_000,"line_reduction":20_000}));
    assert_eq!(text(&whole, "Content")["format"]["autofit"], json!({"font_scale":100_000,"line_reduction":0}));
    assert_eq!(shown(text(&document, "Content")), shown(text(&whole, "Content")));
    assert_eq!(text(&document, "Content")["format"]["inherit_layout"], true);
    let height = |document: &Value| {
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-3" && entry["element_id"] == "Content").unwrap()["measured_height"].as_f64().unwrap()
    };
    // The spacing around the paragraphs is 1000, 500, 500 and 1000 in hundredths of a point and does not shrink. The first of these is not shown, because
    // nothing stands above it.
    let spacing = points(20.0);
    let sizes = points(28.0 + 24.0 + 20.0 + 28.0);
    assert!((height(&whole) - spacing - sizes * LINE).abs() < 2.0, "{}", height(&whole));
    assert!((height(&document) - spacing - sizes * 0.4 * (LINE - 0.2 * 1.2)).abs() < 2.0, "{}", height(&document));
    let options = json!({"page_indices":[index(&document)]});
    let small = |document: &Value| execute_request(json!({"op":"preflight_presentation","document":document,"options":options})).unwrap()["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "SMALL_TEXT").map(|finding| finding["message"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert!(small(&document).iter().any(|message| message.contains("10.7px")), "{:?}", small(&document));
    assert!(small(&whole).is_empty(), "{:?}", small(&whole));
    // Nothing of it changes in the file while the text keeps its words, its sizes and its frame.
    assert_eq!(saved(&document), shrunk.bytes());
    let red = edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Content"],"style":{"color":"C00000"}}]));
    assert!(body(&saved(&red), SLIDE, "Content").starts_with(r#"<p:txBody><a:bodyPr><a:normAutofit fontScale="40000" lnSpcReduction="20000"/></a:bodyPr>"#));
}

/// An edit that changes how much room such a text needs gives it the next scale, as PowerPoint does: no text comes out of its frame, and
/// none stays small without a reason.
#[test]
fn an_edited_text_gets_the_scale_that_fits_it() {
    let lines = |count: usize| (0..count).map(|line| paragraph(0, &format!("Line {line}"))).collect::<String>();
    let deck = |fit: &str, count: usize| Deck { slide: shape(3, "Content", Some(r#"idx="1""#), None, "", &lines(count)).replace("<a:bodyPr/>", &format!("<a:bodyPr>{fit}</a:bodyPr>")), ..Default::default() };
    let document = deck(r#"<a:normAutofit fontScale="70000" lnSpcReduction="20000"/>"#, 14).open();
    let rich = |document: &Value, count: usize| edit(document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":(0..count).map(|line| json!({"runs":[{"text":format!("Changed {line}")}]})).collect::<Vec<_>>()}]));
    let scale = |document: &Value| text(document, "Content")["format"]["autofit"]["font_scale"].as_u64();
    let written = |document: &Value| { let body = body(&saved(document), SLIDE, "Content"); body[..body.find("<a:lstStyle/>").unwrap()].to_owned() };
    // The same number of lines keeps the scale, more lines need a smaller one, and few lines need none.
    assert_eq!(scale(&rich(&document, 14)), Some(70_000));
    let longer = rich(&document, 18);
    assert!(scale(&longer).is_some_and(|scale| scale < 70_000 && scale % 7_500 == 2_500), "{:?}", scale(&longer));
    assert_eq!(written(&longer), format!(r#"<p:txBody><a:bodyPr><a:normAutofit fontScale="{}" lnSpcReduction="20000"/></a:bodyPr>"#, scale(&longer).unwrap()));
    let shorter = rich(&document, 4);
    assert_eq!(scale(&shorter), Some(100_000));
    assert_eq!(written(&shorter), "<p:txBody><a:bodyPr><a:normAutofit/></a:bodyPr>");
    // The words that come back make it small again. PowerPoint takes a fifth of the space between the lines with the size.
    let again = rich(&shorter, 18);
    assert!(scale(&again).is_some_and(|scale| scale < 70_000 && scale % 7_500 == 2_500), "{:?}", scale(&again));
    assert_eq!(text(&again, "Content")["format"]["autofit"]["line_reduction"], 20_000);
    assert_eq!(scale(&rich(&opened(&saved(&shorter)), 18)), scale(&again));
    assert_eq!(scale(&opened(&saved(&longer))), scale(&longer));
    // A frame of half the height takes half the text.
    let frame = |height: f64| edit(&document, json!([{"op":"set_frame","slide_id":"slide-3","id":"Content","frame":{"x":88,"y":192,"width":1104,"height":height}}]));
    assert!(scale(&frame(228.0)).is_some_and(|scale| scale < 55_000), "{:?}", scale(&frame(228.0)));
    // A frame too low for any step says nothing about how much of a text fits.
    let low = frame(120.0);
    assert_eq!(scale(&low), Some(25_000));
    let high = edit(&low, json!([{"op":"set_frame","slide_id":"slide-3","id":"Content","frame":{"x":88,"y":192,"width":1104,"height":456.8}}]));
    assert!(scale(&high).is_some_and(|scale| (40_000..=70_000).contains(&scale)), "{:?}", scale(&high));
    // A size that the user chooses is the size that shows, where it fits.
    let sized = edit(&rich(&document, 5), json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Content"],"style":{"font_size":24}}]));
    assert_eq!((scale(&sized), text(&sized, "Content")["font_size"].as_f64()), (Some(100_000), Some(24.0)));
    // A scale that an edit states itself stays.
    let at = format!("/deck/slides/{}/elements/{}", index(&document), position(slide(&document), "Content"));
    let stated = transaction(&document, json!([{"op":"replace","path":format!("{at}/format/autofit/font_scale"),"value":50_000}]))["document"].clone();
    assert_eq!(scale(&stated), Some(50_000));
    assert_eq!(written(&stated), r#"<p:txBody><a:bodyPr><a:normAutofit fontScale="50000" lnSpcReduction="20000"/></a:bodyPr>"#);
    // Without a scale a text no longer says that it shrinks.
    let without = transaction(&document, json!([{"op":"remove","path":format!("{at}/format/autofit")}]))["document"].clone();
    assert_eq!(written(&without), "<p:txBody><a:bodyPr></a:bodyPr>");
    assert_eq!(text(&opened(&saved(&without)), "Content")["format"].get("autofit"), None);
    // Undo brings the old scale back.
    let result = request(&document, json!({"op":"apply_operations","operations":[{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":[{"runs":[{"text":"One line"}]}]}]})).unwrap();
    let undone = execute_request(json!({"op":"undo_transaction","document":result["document"],"expected_revision":result["document"]["revision"],"receipt":result["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], document["hash"]);
}

/// The content of the open slide with this text body, as many lines and one of the scales that PowerPoint gives.
fn shrinking(properties: &str, fit: &str, count: usize) -> Deck {
    let lines = (0..count).map(|line| paragraph(0, &format!("Line {line}"))).collect::<String>();
    Deck { slide: shape(3, "Content", Some(r#"idx="1""#), None, "", &lines).replace("<a:bodyPr/>", &format!("<a:bodyPr{properties}>{fit}</a:bodyPr>")), ..Default::default() }
}

fn rich_lines(count: usize) -> Value { (0..count).map(|line| json!({"runs":[{"text":format!("Changed {line}")}]})).collect() }

fn content_height(deck: &Value) -> [f64; 2] {
    let measured = execute_request(json!({"op":"measure_layout","deck":deck})).unwrap();
    let entry = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-3" && entry["element_id"] == "Content").unwrap();
    ["measured_height", "height"].map(|key| entry[key].as_f64().unwrap())
}

/// An edit that somebody takes back by another one leaves such a text as large as it was: its scale depends on what it says and on its frame, and not on
/// how often it was edited.
#[test]
fn a_shrunk_text_gets_its_scale_back_with_its_words_and_its_frame() {
    let fit = |document: &Value| text(document, "Content")["format"]["autofit"].clone();
    let mut checked = 0;
    for count in [11, 12, 13, 14, 16] {
        // The scale that PowerPoint would have given it, if it set its lines as AISlide does.
        let open = shrinking("", "<a:normAutofit/>", count).open();
        let at = format!("/slides/{}/elements/{}/format/autofit", index(&open), position(slide(&open), "Content"));
        let fits = |scale: u32| { let mut deck = open["deck"].clone(); *deck.pointer_mut(&at).unwrap() = json!({"font_scale":scale,"line_reduction":20_000}); let [needs, has] = content_height(&deck); needs <= has };
        let Some(scale) = (0..9).map(|step| 92_500 - step * 7_500).find(|scale| fits(*scale)) else { continue };
        let document = shrinking("", &format!(r#"<a:normAutofit fontScale="{scale}" lnSpcReduction="20000"/>"#), count).open();
        let first = text(&document, "Content")["format"]["paragraphs"].as_array().unwrap().clone(); assert_eq!(first.len(), count);
        let lines = |document: &Value, count: usize| edit(document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":first.iter().cycle().take(count).collect::<Vec<_>>()}]));
        let frame = |document: &Value, height: f64| { let element = text(document, "Content").clone(); edit(document, json!([{"op":"set_frame","slide_id":"slide-3","id":"Content","frame":{"x":element["x"],"y":element["y"],"width":element["width"],"height":height}}])) };
        let height = text(&document, "Content")["height"].as_f64().unwrap();
        let mut edited = document.clone();
        for more in [1, 2, 1, 4, 3] {
            edited = lines(&edited, count + more);
            assert!(fit(&edited)["font_scale"].as_u64() <= Some(scale.into()), "{count} + {more}: {}", fit(&edited));
            edited = lines(&edited, count);
            assert_eq!(fit(&edited), fit(&document), "{count} + {more}");
            edited = frame(&edited, height - 30.0 * more as f64);
            let [needs, has] = content_height(&edited["deck"]); assert!(needs <= has + 0.5, "{count}, {more}: {needs} in {has}");
            edited = frame(&edited, height);
            assert_eq!(fit(&edited), fit(&document), "{count}, a lower frame and the old one, {more}");
        }
        checked += 1;
    }
    assert!(checked > 2, "{checked}");
}

/// AISlide measures a text in one column of lines that wrap. The scale of a text that the file sets otherwise is left to PowerPoint.
#[test]
fn a_text_in_columns_keeps_the_scale_that_powerpoint_gave_it() {
    let scale = |document: &Value| text(document, "Content")["format"]["autofit"]["font_scale"].as_u64();
    let words = |document: &Value| edit(document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":rich_lines(24)}]));
    let whole = "<a:normAutofit/>";
    assert!(scale(&words(&shrinking("", whole, 24).open())).is_some_and(|scale| scale < 100_000));
    for properties in [r#" numCol="2" spcCol="360000""#, r#" wrap="none""#, r#" vert="eaVert""#, r#" rot="5400000""#] {
        let edited = words(&shrinking(properties, whole, 24).open());
        assert_eq!(scale(&edited), Some(100_000), "{properties}");
        assert!(body(&saved(&edited), SLIDE, "Content").starts_with(&format!("<p:txBody><a:bodyPr{properties}>{whole}</a:bodyPr>")), "{properties}");
    }
    // The layout can say it too.
    let mut inherited = shrinking("", whole, 24);
    inherited.layout = inherited.layout.replace("<a:bodyPr/>", r#"<a:bodyPr numCol="2"/>"#);
    assert_eq!(scale(&words(&inherited.open())), Some(100_000));
}

/// PowerPoint takes from the space between the lines before it takes from the size.
#[test]
fn a_text_that_lost_only_the_space_between_its_lines_keeps_its_size() {
    let fit = r#"<a:normAutofit lnSpcReduction="10000"/>"#;
    for count in [5, 9, 10] {
        let document = shrinking("", fit, count).open();
        let edited = edit(&document, json!([{"op":"set_rich_text","slide_id":"slide-3","id":"Content","paragraphs":rich_lines(count)}]));
        let kept = &text(&edited, "Content")["format"]["autofit"];
        assert_eq!(kept["font_scale"], 100_000, "{count} lines: {kept}");
        if count > 5 { assert_eq!(kept, &text(&document, "Content")["format"]["autofit"], "{count} lines"); assert_eq!(body(&saved(&edited), SLIDE, "Content").matches(fit).count(), 1); }
    }
}

/// The check whether new words fit goes by the scale that they get, and not by the one that the old words had.
#[test]
fn a_replacement_in_a_text_that_shrinks_is_checked_with_its_new_scale() {
    let document = shrinking("", "<a:normAutofit/>", 9).open();
    let words = "with a much longer explanation that needs a second line in this frame, as it does not fit in only one of them any more";
    let replace = |document: &Value, policy: &str| execute_request(json!({"op":"replace_text","document":document,"expected_revision":document["revision"],"options":{"search":{"query":"Line","case_sensitive":true},"replacement":words,"replace_all":true,"on_overflow":policy}}));
    for policy in ["error", "warn"] {
        let result = replace(&document, policy).unwrap_or_else(|error| panic!("{policy}: {error}"));
        assert!(!result["render_warnings"].to_string().contains("TEXT_OVERFLOW"), "{policy}: {}", result["render_warnings"]);
        let [needs, has] = content_height(&result["document"]["deck"]); assert!(needs <= has, "{policy}: {needs} in {has}");
        assert!(text(&result["document"], "Content")["format"]["autofit"]["font_scale"].as_u64() < Some(100_000));
    }
    // A text that does not shrink is refused as before.
    let fixed = shrinking("", "<a:noAutofit/>", 9).open();
    let refused = replace(&fixed, "error").unwrap_err().to_string();
    assert!(refused.contains("TEXT_OVERFLOW"), "{refused}");
    assert!(replace(&fixed, "warn").unwrap()["render_warnings"].to_string().contains("TEXT_OVERFLOW"));
}

/// A text that shrinks can come into a deck that AISlide made, by a copy or by an edit that says so. It goes on shrinking there.
#[test]
fn a_shrinking_text_goes_on_shrinking_in_a_deck_of_aislide() {
    // A text box with sizes of its own can be copied alone.
    let words = (0..22).map(|line| paragraph(0, &format!("Line {line}"))).collect::<String>().replace(r#"dirty="0""#, r#"dirty="0" sz="2800""#);
    let slide = shape(3, "Content", None, BODY, "", &words).replace("<a:bodyPr/>", r#"<a:bodyPr wrap="square"><a:normAutofit fontScale="40000" lnSpcReduction="20000"/></a:bodyPr>"#);
    let source = Deck { slide, ..Default::default() }.open();
    let own = execute_request(json!({"op":"create_presentation","id":"own","title":"Own deck","setup":{"design_preset":"none"}})).unwrap();
    let own = if own["document"].is_null() { own } else { own["document"].clone() };
    let slide = own["deck"]["slides"][0]["id"].clone();
    let copied = execute_request(json!({"op":"edit_selection","document":source,"expected_revision":source["revision"],"slide_id":"slide-3","operation":{"op":"copy","ids":["Content"],"format":"keep_source_formatting"}})).unwrap();
    let clipboard = if copied["clipboard"].is_null() { &copied["bundle"] } else { &copied["clipboard"] };
    let pasted = execute_request(json!({"op":"edit_selection","document":own,"expected_revision":own["revision"],"slide_id":slide,"operation":{"op":"paste","id_prefix":"p","dx":0,"dy":0},"clipboard":clipboard})).unwrap();
    let pasted = if pasted["transaction"].is_null() { pasted } else { pasted["transaction"].clone() };
    let last = |document: &Value| document["deck"]["slides"][0]["elements"].as_array().unwrap().last().unwrap().clone();
    let element = last(&pasted["document"]);
    assert_eq!(element["format"]["autofit"], json!({"font_scale":40_000,"line_reduction":20_000}));
    for (count, whole) in [(3, true), (40, false)] {
        let edited = edit(&pasted["document"], json!([{"op":"set_rich_text","slide_id":slide,"id":element["id"],"paragraphs":rich_lines(count)}]));
        let scale = last(&edited)["format"]["autofit"]["font_scale"].as_u64().unwrap();
        assert_eq!((scale == 100_000, scale < 40_000), (whole, !whole), "{count} lines: {scale}");
        // A text that comes out of its frame would stop the export.
        saved(&edited);
    }
}

/// Another font of the theme changes how much room a text needs as well as a font of its own does.
#[test]
fn a_shrunk_text_gets_another_scale_with_another_font_of_the_theme() {
    let words = |line: usize| format!("Line {line} has quite some words so that a wide font needs a second line in the frame that this text has here");
    let text_of = (0..12).map(|line| paragraph(0, &words(line))).collect::<String>();
    let mut deck = shrinking("", r#"<a:normAutofit fontScale="62500" lnSpcReduction="20000"/>"#, 1);
    deck.slide = between(&deck.slide, "<a:lstStyle/>", "</p:txBody>", &text_of);
    let document = deck.open();
    let fit = |document: &Value| text(document, "Content")["format"]["autofit"].clone();
    for font in ["Courier New", "Arial Narrow", "Consolas"] {
        let themed = redesign(&document, |design| { let mut theme = design["theme"].clone(); theme["fonts"]["minor"] = json!(font); for master in design["masters"].as_array_mut().unwrap() { if !master["theme"].is_null() { master["theme"]["fonts"]["minor"] = json!(font); } } design["theme"] = theme; });
        let styled = edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Content"],"style":{"font_family":font}}]));
        let [needs, has] = content_height(&themed["deck"]);
        assert!(needs <= has + 0.5 || fit(&themed)["font_scale"] == 25_000, "{font}: {needs} in {has} with {}", fit(&themed));
        assert!((needs - content_height(&styled["deck"])[0]).abs() < 0.5 || fit(&styled) != fit(&themed), "{font}");
    }
    // Another color of the theme changes no scale.
    let colored = redesign(&document, |design| design["theme"]["colors"]["accent2"] = json!("123456"));
    assert_eq!(fit(&colored), fit(&document));
}

/// `document` with another font for all the texts that follow the theme.
fn in_font(document: &Value, font: &str) -> Value {
    redesign(document, |design| {
        for theme in std::iter::once("/theme".to_owned()).chain((0..design["masters"].as_array().unwrap().len()).map(|master| format!("/masters/{master}/theme"))) {
            if let Some(theme) = design.pointer_mut(&theme).filter(|theme| !theme.is_null()) { theme["fonts"]["major"] = json!(font); theme["fonts"]["minor"] = json!(font); }
        }
    })
}

/// Two fonts can set a title alike at the scale that it has, and only one of them needs that scale.
#[test]
fn a_shrunk_title_gets_its_size_back_with_a_font_that_needs_less_room() {
    // One line of it has room in the frame at its full size, and two lines have not.
    let title = |words: usize, run: &str| {
        let shape = shape(2, "Title", Some(r#"type="title""#), Some([838_200, 365_125, 10_515_600, 762_000]), "", &paragraph(0, &["lilt"; 32][..words].join(" ")));
        Deck { slide: shape.replace("<a:bodyPr/>", "<a:bodyPr><a:normAutofit/></a:bodyPr>").replace(r#" dirty="0"/>"#, &format!(r#" dirty="0">{run}</a:rPr>"#)), ..Default::default() }.open()
    };
    let at = |document: &Value| format!("/slides/{}/elements/{}/format/autofit", index(document), position(slide(document), "Title"));
    let scaled = |document: &Value, scale: u32| transaction(document, json!([{"op":"add","path":format!("/deck{}", at(document)),"value":{"font_scale":scale,"line_reduction":0}}]))["document"].clone();
    let fits = |document: &Value, scale: u32| {
        let mut deck = document["deck"].clone(); *deck.pointer_mut(&at(document)).unwrap() = json!({"font_scale":scale,"line_reduction":0});
        let measured = execute_request(json!({"op":"measure_layout","deck":deck})).unwrap();
        let entry = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-3" && entry["element_id"] == "Title").unwrap();
        entry["measured_height"].as_f64().unwrap() <= entry["height"].as_f64().unwrap()
    };
    let scale = |document: &Value| text(document, "Title")["format"]["autofit"]["font_scale"].as_u64().unwrap();
    // All letters of the first font are as wide as its widest one. Where neither is installed, both are the same font, and nothing changes.
    let [wide, narrow] = ["Courier New", "Arial"];
    let Some((words, document)) = (4..=32).map(|words| (words, in_font(&title(words, ""), wide))).find(|(_, document)| fits(document, 62_500) && !fits(document, 70_000)) else { panic!("no title fits its frame at 62.5% and not at 70%") };
    if !fits(&in_font(&document, narrow), 100_000) { return; }
    let shrunk = scaled(&document, 62_500);
    let whole = in_font(&shrunk, narrow);
    assert_eq!((scale(&shrunk), scale(&whole)), (62_500, 100_000), "{words} words");
    assert_eq!(scale(&in_font(&whole, wide)), 62_500, "{words} words");
    // A title with a font of its own shows the same with every theme.
    let own = scaled(&in_font(&title(words, &format!(r#"<a:latin typeface="{wide}"/>"#)), wide), 55_000);
    assert_eq!(scale(&in_font(&own, narrow)), 55_000);
}

/// A shape without a padding has its text in the text rectangle of its form, which can change while the frame stays.
#[test]
fn a_shrinking_text_gets_another_scale_with_another_form_of_its_shape() {
    let own = execute_request(json!({"op":"create_presentation","id":"own","title":"Own deck","setup":{"design_preset":"none"}})).unwrap();
    let slide = own["deck"]["slides"][0]["id"].clone();
    let words = "A long text that needs quite some lines in the narrow middle of this arrow ".repeat(6);
    let arrow = json!({"type":"shape","id":"arrow","x":80,"y":200,"width":630,"height":210,"preset":"chevron","fill":"EEF1FB","stroke":"2F6DB5","stroke_width":1,"rotation":0,"text":words.trim_end(),"font_size":24,"color":"112233","bold":false,"format":{"autofit":{"font_scale":100_000}}});
    let document = edit(&own, json!([{"op":"add_elements","slide_id":slide,"elements":[arrow]}]));
    let place = document["deck"]["slides"][0]["elements"].as_array().unwrap().len() - 1;
    let shown = |document: &Value| document["deck"]["slides"][0]["elements"][place].clone();
    assert_eq!((&shown(&document)["id"], &shown(&document)["format"]["padding"]), (&json!("arrow"), &Value::Null));
    let scale = |document: &Value| shown(document)["format"]["autofit"]["font_scale"].as_u64().unwrap();
    let pointed = |document: &Value, value: i32| edit(document, json!([{"op":"set_shape_adjustment","slide_id":slide,"id":"arrow","adjustment":{"name":"adj","value":value}}]));
    let blunt = pointed(&document, 5_000);
    let sharp = pointed(&blunt, 90_000);
    assert!(scale(&sharp) < scale(&blunt), "{} and {}", scale(&sharp), scale(&blunt));
    for document in [&blunt, &sharp] {
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        let entry = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == "arrow").unwrap();
        assert_eq!(entry["overflow"], false, "{entry}");
    }
    assert_eq!(scale(&pointed(&sharp, 5_000)), scale(&blunt));
    // Another form, with the same frame.
    let plain = transaction(&sharp, json!([{"op":"replace","path":format!("/deck/slides/0/elements/{place}/preset"),"value":"rect"},{"op":"remove","path":format!("/deck/slides/0/elements/{place}/visual")}]))["document"].clone();
    assert!(scale(&plain) > scale(&sharp), "{} and {}", scale(&plain), scale(&sharp));
    // Another place changes nothing.
    let moved = edit(&sharp, json!([{"op":"set_frame","slide_id":slide,"id":"arrow","frame":{"x":120,"y":200,"width":630,"height":210}}]));
    assert_eq!(scale(&moved), scale(&sharp));
}

/// The preview of a single element, with which the editor shows a warped text, draws it as the slide does.
#[test]
fn the_preview_of_one_element_goes_by_its_scale() {
    let element = |size: f64, format: Value| json!({"type":"text","id":"t","x":10,"y":10,"width":600,"height":120,"text":"Shrunk words","font_size":size,"color":"112233","bold":false,"format":format});
    let picture = |element: &Value| execute_request(json!({"op":"render_element_preview","element":element})).unwrap()["svg"].clone();
    let paragraphs = |size: f64| json!([{"runs":[{"text":"Shrunk words","style":{"font_size":size}}],"margin_left":0,"indent":0}]);
    let shrunk = element(40.0, json!({"paragraphs":paragraphs(40.0),"autofit":{"font_scale":50_000}}));
    assert_eq!(picture(&shrunk), picture(&element(20.0, json!({"paragraphs":paragraphs(20.0)}))));
    assert_ne!(picture(&shrunk), picture(&element(40.0, json!({"paragraphs":paragraphs(40.0)}))));
}

/// A deck that AISlide exported states the style of its texts and is read without this. The document says which of the two it is.
#[test]
fn only_a_deck_from_elsewhere_is_read_with_its_text_styles() {
    let own = open_result(exported());
    assert_eq!(own["document"]["origin"].get("reading"), None);
    assert!(!own["warnings"].to_string().contains("TEXT_STYLE_APPROXIMATED"), "{}", own["warnings"]);
    assert_eq!(Deck::default().open()["origin"]["reading"], 2);
}

/// A text that gets a place of its own, or that has a fill of its own, takes its style from the layout and the master as before.
#[test]
fn a_place_and_a_fill_of_its_own_leave_the_style_to_the_master() {
    let document = Deck::default().open();
    let moved = edit(&document, json!([{"op":"set_frame","slide_id":"slide-3","id":"Title","frame":{"x":100,"y":60,"width":900,"height":120}}]));
    assert_eq!(shown(text(&moved, "Title")), shown(text(&document, "Title")));
    let again = check_saved(&moved, "Title", &bare(&paragraph(0, "Quarterly review")), "frame");
    assert_eq!((&text(&again, "Title")["x"], &text(&again, "Title")["height"]), (&json!(100.0), &json!(120.0)));

    let mut deck = Deck::default();
    deck.slide = deck.slide.replacen("<p:spPr></p:spPr>", r#"<p:spPr><a:solidFill><a:srgbClr val="EEF1FB"/></a:solidFill></p:spPr>"#, 1);
    let filled = deck.open();
    assert_eq!(shown(text(&filled, "Title")), shown(text(&document, "Title")));
    assert_eq!(saved(&filled), deck.bytes());
    let bold = edit(&filled, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Title"],"style":{"bold":true}}]));
    assert_eq!(body(&saved(&bold), SLIDE, "Title"), bare(&paragraph(0, "Quarterly review").replace(r#" dirty="0""#, r#" b="1""#)));

    // The insets and the curve of a text both stand in its body properties, and one edit may change both.
    let at = format!("/deck/slides/{}/elements/{}", index(&document), position(slide(&document), "Note"));
    let curved = transaction(&document, json!([{"op":"add","path":format!("{at}/visual"),"value":{"text_warp":"wave1"}},{"op":"add","path":format!("{at}/format/padding"),"value":{"left":8,"right":8,"top":4,"bottom":4}}]))["document"].clone();
    let note = body(&saved(&curved), SLIDE, "Note");
    assert!(note.starts_with(r#"<p:txBody><a:bodyPr lIns="76200" rIns="76200" tIns="38100" bIns="38100"><a:prstTxWarp "#), "{note}");
    assert!(note.ends_with(&format!("<a:lstStyle/>{}</p:txBody>", paragraph(0, "A text box"))), "{note}");
}

/// The contrast that a text needs follows from its size, and both its size and its color may come from the master.
#[test]
fn contrast_goes_by_the_inherited_color_and_size() {
    let low = |size: u32| {
        let mut deck = Deck::default();
        deck.title_style = deck.title_style.replace("4400", &size.to_string()).replace(r#"<a:schemeClr val="tx1"/>"#, r#"<a:srgbClr val="808080"/>"#);
        let report = execute_request(json!({"op":"check_accessibility","document":deck.open()})).unwrap();
        report["issues"].as_array().unwrap().iter().filter(|issue| issue["slide_id"] == "slide-3" && issue["element_id"] == "Title" && issue["code"] == "text_contrast_low").map(|issue| issue["required_ratio"].as_f64().unwrap()).collect::<Vec<_>>()
    };
    // Gray on white has a ratio of 3.95: enough for a large text.
    assert_eq!((low(4400), low(1200)), (vec![], vec![4.5]));
}

/// PowerPoint draws the bullet of a paragraph in the style of its first run, and so does the model, whose paragraphs need nothing for it.
#[test]
fn a_bullet_has_the_style_of_the_text_it_stands_before() {
    let small = r#"<a:p><a:r><a:rPr lang="en-US" sz="1200"/><a:t>Small</a:t></a:r></a:p>"#;
    let deck = Deck { slide: shape(3, "Content", Some(r#"idx="1""#), None, "", &[small.to_owned(), paragraph(0, "Large")].concat()), ..Default::default() };
    let document = deck.open();
    let content = text(&document, "Content");
    assert_eq!(content["font_size"], json!(points(28.0)));
    let paragraphs = content["format"]["paragraphs"].as_array().unwrap();
    assert_eq!((paragraphs[0].get("level"), paragraphs[1].get("level")), (None, None));
    let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
    let height = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-3" && entry["element_id"] == "Content").unwrap()["measured_height"].as_f64().unwrap();
    // Both lines, and 10 pt between them. Those before the first one are not shown.
    assert!((height - points(12.0 + 28.0) * LINE - points(10.0)).abs() < 1.0, "{height}");
    assert_eq!(saved(&document), deck.bytes());
}

/// A template is read by the same code: its layouts show the sizes of its master, and so does a slide that is made with one of them.
#[test]
fn a_template_shows_the_styles_of_its_master() {
    let mut package = Package::open(Deck::default().bytes()).unwrap();
    let types = package.text("[Content_Types].xml").unwrap().replace("presentationml.presentation.main+xml", "presentationml.template.main+xml");
    package.replace_part("[Content_Types].xml", types.into_bytes()).unwrap();
    let template = STANDARD.encode(package.save().unwrap());
    let names: Vec<_> = Deck::default().open()["deck"]["design"]["layouts"].as_array().unwrap().iter().filter(|layout| layout["source_id"] == LAYOUT).map(|layout| layout["name"].clone()).collect();
    for options in [Value::Null, json!({"include_sample_slides":false,"layout_names":names})] {
        let mut request = json!({"op":"import_template","id":"template","kind":"potx","base64":template});
        if !options.is_null() { request["options"] = options.clone(); }
        let document = execute_request(request).unwrap();
        let layout = document["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| names.contains(&layout["name"])).unwrap_or_else(|| panic!("{options}"));
        for (kind, look) in [("title", (points(44.0), "center", "none")), ("body", (points(28.0), "left", "bullet"))] {
            let shown = &shown(find_text(layout, kind))[0];
            assert_eq!((shown.size, shown.alignment.as_str(), shown.bullet.as_str()), look, "{options}");
        }
        let after = document["deck"]["slides"].as_array().unwrap().last().unwrap()["id"].clone();
        let inserted = execute_request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"insert","id":"new","after":after,"title":"A new slide","layout_id":layout["id"]}]})).unwrap()["document"].clone();
        let title = &shown(find_text(find_slide(&inserted, "new"), "title"))[0];
        assert_eq!((title.size, title.alignment.as_str()), (points(44.0), "center"), "{options}");
    }
}

/// The texts of a managed part state their whole style, in a deck from PowerPoint as in one of AISlide. The part stays managed, also where the
/// master gives text boxes a space before each paragraph.
#[test]
fn a_managed_part_stays_managed_in_a_deck_from_elsewhere() {
    let deck = Deck { other_style: other_style().replace("<a:defRPr", r#"<a:spcBef><a:spcPts val="600"/></a:spcBef><a:defRPr"#), slide: shape(2, "Title", Some(r#"type="title""#), None, "", &paragraph(0, "Quarterly review")), ..Default::default() };
    let document = deck.open();
    let phase = |label: &str| json!({"label":label,"period":"Now","detail":"Start with the highest-impact gaps.","points":["Confirm owners","Check exposure"],"outcome":"Baseline agreed"});
    let mut spec = json!({"version":1,"preset":"flow/roadmap","title":"Phase roadmap","subtitle":"Synthetic example","data":{"kind":"roadmap","phases":[phase("Measure"),phase("Build"),phase("Improve")]}});
    let added = edit(&document, json!([{"op":"add_part","slide_id":"slide-3","id":"part","spec":spec}]));
    let bytes = saved(&added);
    let again = opened(&bytes);
    assert_eq!((again["parts"].as_array().unwrap().len(), &again["parts"][0]["stale"]), (1, &json!(false)));
    // The file states the line spacing that the model leaves open.
    let looks = |element: &Value| { let mut looks = shown(element); for look in &mut looks { if look.line.is_null() { look.line = percent(95_833); } } looks };
    let part = |document: &Value| { let slide = slide(document); slide["elements"][position(slide, "part")]["children"].as_array().unwrap().iter().filter(|child| child["text"].is_string()).map(|child| (child["text"].clone(), looks(child))).collect::<Vec<_>>() };
    assert_eq!(part(&again), part(&added));
    assert_eq!(saved(&again), bytes);
    spec["data"]["phases"][0]["points"][0] = json!("Name the owners");
    let updated = edit(&again, json!([{"op":"update_part","slide_id":"slide-3","id":"part","spec":spec}]));
    let last = opened(&saved(&updated));
    assert_eq!(last["parts"][0]["stale"], false);
    assert_eq!(part(&last), part(&updated));
    assert_eq!(shown(text(&last, "Title")), shown(text(&document, "Title")));
}

/// The style of a text element is in the file where AISlide writes it: in the list style of the text and at the ends of its paragraphs. A new
/// style of the text is written there too, also after someone else worked on the text, and a paragraph that is added later has it.
#[test]
fn a_new_style_of_a_text_box_is_that_of_its_element_again() {
    let deck = Deck::default();
    let boxed = |id: &str, y: u32, paragraphs: Value| json!({"type":"text","id":id,"x":100,"y":y,"width":600,"height":80,"text":"One\nTwo","font_size":24,"color":"@dk1","bold":false,"format":{"paragraphs":paragraphs}});
    let mixed = json!([{"runs":[{"text":"One"}]},{"runs":[{"text":"Two","style":{"font_size":16}}]}]);
    let added = edit(&deck.open(), json!([{"op":"add_elements","slide_id":"slide-3","elements":[boxed("plain", 480, json!([])), boxed("mixed", 580, mixed)]}]));
    let bytes = saved(&added);
    let mut package = Package::open(bytes.clone()).unwrap();
    let marked = package.text(SLIDE).unwrap().replace(r#"<a:endParaRPr lang="ja-JP" sz="1800"/>"#, r#"<a:endParaRPr lang="ja-JP" sz="1800" dirty="0"/>"#);
    assert_eq!(marked.matches(r#"sz="1800" dirty="0"/>"#).count(), 4);
    package.replace_part(SLIDE, marked.into_bytes()).unwrap();
    for bytes in [bytes, package.save().unwrap()] {
        let document = opened(&bytes);
        for id in ["plain", "mixed"] {
            let styled = edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":[id],"style":{"font_size":36,"color":"@accent1"}}]));
            let again = opened(&saved(&styled));
            let element = text(&again, id);
            assert_eq!((&element["font_size"], &element["color"]), (&json!(36.0), &json!("@accent1")), "{id}");
            assert_eq!(shown(element).iter().map(|line| (line.size, line.color.clone())).collect::<Vec<_>>(), vec![(36.0, "@accent1".to_owned()); 2], "{id}");
            let longer = edit(&again, json!([{"op":"set_rich_text","slide_id":"slide-3","id":id,"paragraphs":[{"runs":[{"text":"One"}]},{"runs":[{"text":"Two"}]},{"runs":[{"text":"Three"}]}]}]));
            assert_eq!(shown(text(&opened(&saved(&longer)), id)).iter().map(|line| line.size).collect::<Vec<_>>(), [36.0; 3], "{id}");
        }
    }
}

/// A slide number is a field. It shows the style of its placeholders in the layout and the master, and keeps its field.
#[test]
fn a_field_shows_the_style_it_inherits() {
    let number = |id: u32, name: &str, frame, list: &str| shape(id, name, Some(r#"type="sldNum" sz="quarter" idx="12""#), frame, list, r#"<a:p><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-US"/><a:t>3</a:t></a:fld></a:p>"#);
    let mut deck = Deck::default();
    deck.master.push_str(&number(6, "Slide Number Placeholder 5", Some([8_610_600, 6_356_350, 2_743_200, 365_125]), r#"<a:lvl1pPr algn="r"><a:defRPr sz="1200"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:defRPr></a:lvl1pPr>"#).replace(r#"idx="12""#, r#"idx="4""#));
    deck.layout.push_str(&number(6, "Slide Number Placeholder 5", Some([8_610_600, 6_356_350, 2_743_200, 365_125]), ""));
    deck.slide.push_str(&number(5, "Number", None, ""));
    let document = deck.open();
    let number = text(&document, "Number");
    let look = &shown(number)[0];
    assert_eq!((look.size, look.alignment.as_str(), look.color.as_str()), (points(12.0), "right", "@accent1"));
    assert_eq!((number["x"].as_f64(), number["width"].as_f64()), (Some(904.0), Some(288.0)));
    assert_eq!(saved(&document), deck.bytes());
    let bold = edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":["Title"],"style":{"bold":true}}]));
    assert_eq!(body(&saved(&bold), SLIDE, "Number"), body(&deck.bytes(), SLIDE, "Number"));
}


/// The names in the one warning about looks that the model lacks. The file stays as it is while nobody edits it.
fn lost(deck: &Deck) -> Vec<String> {
    let result = open_result(&deck.bytes());
    assert_eq!(saved(&result["document"]), deck.bytes());
    let warnings: Vec<_> = result["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str().unwrap().strip_prefix("TEXT_STYLE_APPROXIMATED: ")).collect();
    assert!(warnings.len() < 2, "{warnings:?}");
    warnings.first().map_or(Vec::new(), |warning| warning.split_once('(').unwrap().1.split_once(')').unwrap().0.split(", ").map(str::to_owned).collect())
}

/// One text box with these attributes for its whole text.
fn note(attributes: &str, text: &str) -> Deck {
    Deck { slide: shape(4, "Note", None, Some([838_200, 3_200_000, 5_000_000, 1_400_000]), "", text).replace("<a:bodyPr/>", &format!("<a:bodyPr {attributes}/>")), ..Deck::default() }
}

const FORMULA: &str = r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>x</m:t></m:r></m:oMath></a14:m>"#;

/// What PowerPoint shows and the model cannot is named, and what shows nowhere is not.
#[test]
fn symbols_equations_and_looks_of_a_whole_text_are_named_where_they_show() {
    let one = |paragraph: &str, characters: &str, words: &str| format!(r#"<a:p>{paragraph}<a:r><a:rPr lang="en-US"{characters}</a:rPr><a:t>{words}</a:t></a:r></a:p>"#);
    let words = one("", ">", "Words");
    let symbol = |font: &str, words: &str| one("", &format!(r#"><a:latin typeface="Arial"/><a:sym typeface="{font}"/>"#), words);
    let space = |before: u32, after: u32| one(&format!(r#"<a:pPr><a:spcBef><a:spcPts val="{before}"/></a:spcBef><a:spcAft><a:spcPts val="{after}"/></a:spcAft></a:pPr>"#), ">", "Words");
    let (symbols, centered, edges) = ("characters of a symbol font", "text blocks centered in their shape", "the space above the first and below the last paragraph");
    for (attributes, text, name) in [
        ("", symbol("Wingdings", "Plan \u{e0} Build"), symbols), ("", symbol("Wingdings", "Plan \u{f0e0} Build"), symbols),
        // Plain letters have the other font of their run, and every character has it where the font for symbols is a usual one.
        ("", symbol("Wingdings", "Plan - Build"), ""), ("", symbol("Arial", "Plan \u{e0} Build"), ""),
        ("", words.replace("</a:p>", &format!("{FORMULA}</a:p>")), "equations and other objects among the words"),
        (r#"anchorCtr="1""#, words.clone(), centered), (r#"anchorCtr="0""#, words.clone(), ""), (r#"anchorCtr="1""#, one(r#"<a:pPr algn="ctr"/>"#, ">", "Words"), ""),
        // The space above a text shows unless the text stands at the bottom, and the space below it only there and in the middle.
        (r#"spcFirstLastPara="1""#, space(1200, 0), edges), (r#"spcFirstLastPara="1""#, space(0, 1200), ""), (r#"spcFirstLastPara="1" anchor="b""#, space(0, 1200), edges), (r#"spcFirstLastPara="1" anchor="b""#, space(1200, 0), ""),
        (r#"spcFirstLastPara="1""#, words.clone(), ""), (r#"spcFirstLastPara="0""#, space(1200, 1200), ""),
        // Some programs write a tiny spacing for every text.
        ("", one("", r#" spc="-9">"#, "Words"), ""), ("", one("", r#" spc="10">"#, "Words"), "letter spacing"),
    ] { assert_eq!(lost(&note(attributes, &text)), if name.is_empty() { vec![] } else { vec![name.to_owned()] }, "{attributes} {text}"); }
    // Text that stays upright shows it in a turned shape alone.
    for (attributes, turn, named) in [(r#"upright="1""#, "2700000", true), (r#"upright="1""#, "21600000", false), (r#"upright="1""#, "0", false), (r#"upright="0""#, "2700000", false)] {
        let mut deck = note(attributes, &words);
        deck.slide = deck.slide.replacen("<a:xfrm>", &format!(r#"<a:xfrm rot="{turn}">"#), 1);
        assert_eq!(lost(&deck), if named { vec!["text that stays upright in a turned shape".to_owned()] } else { vec![] }, "{attributes} {turn}");
    }
}

/// Three texts in Georgia: a date, a number, and a number among words.
fn with_fields() -> Deck {
    let field = |kind: &str, words: &str| format!(r#"<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="{kind}"><a:rPr lang="en-US"><a:latin typeface="Georgia"/></a:rPr><a:t>{words}</a:t></a:fld>"#);
    let words = |words: &str| format!(r#"<a:r><a:rPr lang="en-US"><a:latin typeface="Georgia"/></a:rPr><a:t>{words}</a:t></a:r>"#);
    let at = |id: u32, name: &str, x: i64, text: String| shape(id, name, None, Some([x, 6_356_350, 2_743_200, 365_125]), "", &format!("<a:p>{text}</a:p>"));
    let mut deck = Deck::default();
    deck.slide.push_str(&at(5, "Date", 838_200, field("datetime1", "5/5/2026")));
    deck.slide.push_str(&at(6, "Mixed", 4_400_000, words("Page ") + &field("slidenum", "3") + &words(" of 9")));
    deck.slide.push_str(&at(7, "Number", 8_610_600, field("slidenum", "3")));
    deck
}

/// The fields of a text in a saved file, each with its kind, its number and its words.
fn fields(bytes: &[u8], name: &str) -> Vec<[String; 3]> {
    let xml = body(bytes, SLIDE, name).replacen("<p:txBody", &format!(r#"<p:txBody xmlns:p="{P}" xmlns:a="{A}""#), 1);
    let parsed = roxmltree::Document::parse(&xml).unwrap_or_else(|error| panic!("{error}: {xml}"));
    parsed.descendants().filter(|node| node.has_tag_name((A, "fld"))).map(|node| [node.attribute("type").unwrap().to_owned(), node.attribute("id").unwrap().to_owned(), node.descendants().find(|node| node.has_tag_name((A, "t"))).and_then(|node| node.text()).unwrap_or_default().to_owned()]).collect()
}

/// Dates and numbers of an opened deck take every look that other texts take: a style, the scale of another page, another font and another design. They stay
/// fields with their numbers, and the words around them stay words.
#[test]
fn dates_and_numbers_of_an_opened_deck_take_looks_and_stay_fields() {
    let deck = with_fields();
    let document = deck.open();
    const NAMES: [&str; 3] = ["Date", "Mixed", "Number"];
    let before = NAMES.map(|name| fields(&deck.bytes(), name));
    assert_eq!(before.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 1]);
    assert_eq!(saved(&document), deck.bytes());
    let revision = &document["revision"];
    let asked = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let designed = asked(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":"trust","include_warnings":true}));
    let font = asked(json!({"op":"replace_font","document":document,"expected_revision":revision,"from":"Georgia","to":"Verdana"}));
    assert!(font["render_warnings"].as_array().is_none_or(|warnings| warnings.iter().all(|warning| warning["code"] != "FONT_TEXT_KEPT")), "{}", font["render_warnings"]);
    for (step, edited, font, size) in [
        ("a style", edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":NAMES,"style":{"bold":true,"font_size":20,"color":"AA0000"}}])), "Georgia", 20.0),
        ("another page", asked(json!({"op":"resize_canvas","document":document,"expected_revision":revision,"width":960,"height":540,"mode":"scale"}))["document"].clone(), "Georgia", 18.0),
        ("another font", font["document"].clone(), "Verdana", 24.0),
        ("another design", transaction(&document, json!([{"op":"replace","path":"/deck","value":designed["deck"]}]))["document"].clone(), "", 24.0),
    ] {
        let bytes = saved(&edited);
        let again = opened(&bytes);
        for (name, before) in NAMES.iter().zip(&before) {
            assert_eq!(fields(&bytes, name), *before, "{step}: {name}");
            let look = shown(text(&edited, name));
            assert_eq!(shown(text(&again, name)), look, "{step}: {name}");
            assert!(look[0].size == size && (font.is_empty() || look[0].font == font), "{step}: {name}: {look:?}");
            assert_eq!(text(&again, name)["text"], text(&document, name)["text"], "{step}: {name}");
        }
    }
    // Other words around a number would have to say which of them is the number, so they are refused with the name of the text.
    let named = |name: &str, at: &str| format!("/deck/slides/{}/elements/{}/{at}", index(&document), position(slide(&document), name));
    let run = format!("{}/0", named("Mixed", "format/paragraphs/0/runs"));
    let mut words = text(&document, "Mixed")["format"]["paragraphs"][0]["runs"][0].clone();
    words["text"] = json!("3 / Page ");
    let error = execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],
        "operations":[{"op":"replace","path":named("Mixed", "text"),"value":"3 / Page 3 of 9"},{"op":"replace","path":run,"value":words}]}})).unwrap_err().to_string();
    assert!(error.contains("slide_id slide-3, element Mixed") && error.contains("a:fld"), "{error}");
}

/// Another font goes to every text that can be written. A text with more in it than AISlide can write keeps its font, stays as the file has it, and is named with
/// its place.
#[test]
fn a_font_is_replaced_everywhere_but_in_a_text_that_cannot_be_written() {
    let words = |words: &str, more: &str| format!(r#"<a:p><a:r><a:rPr lang="en-US"><a:latin typeface="Georgia"/></a:rPr><a:t>{words}</a:t></a:r>{more}</a:p>"#);
    let at = |id: u32, name: &str, y: i64, text: String| shape(id, name, None, Some([838_200, y, 5_000_000, 600_000]), "", &text);
    let deck = Deck {
        slide: at(4, "Words", 1_000_000, words("Words", "")) + &at(5, "Formula", 2_000_000, words("Area ", FORMULA)) + &at(6, "Last", 3_000_000, words("Last", "")),
        layout: Deck::default().layout + &at(9, "Motto", 5_500_000, words("Motto ", FORMULA)), ..Deck::default()
    };
    let document = deck.open();
    let result = execute_request(json!({"op":"replace_font","document":document,"expected_revision":document["revision"],"from":"Georgia","to":"Verdana"})).unwrap();
    let mut kept: Vec<_> = result["render_warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "FONT_TEXT_KEPT").map(|warning| ["element_id", "page_index", "scope", "message"].map(|key| warning[key].clone())).collect();
    kept.sort_by_key(|warning| warning[0].to_string());
    let page = slide(&document)["layout_id"].as_str().unwrap();
    let place = format!("'{}' ({page})", document["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["id"] == page).unwrap()["name"].as_str().unwrap());
    let said = |name: &str, at: &str| format!("PowerPoint gave the text of {name} {at} formatting that AISlide cannot write anew, so it keeps the font Georgia; change it in PowerPoint");
    assert_eq!(kept, [
        [json!("Formula"), json!(index(&document)), json!("slide"), json!(said("Formula", &format!("on slide {}", index(&document) + 1)))],
        [json!("Motto"), json!(0), json!(format!("layout:{page}")), json!(said("Motto", &format!("on layout {place}")))],
    ]);
    let bytes = saved(&result["document"]);
    let fonts = |name: &str| ["Georgia", "Verdana"].map(|font| body(&bytes, SLIDE, name).contains(&format!(r#"typeface="{font}""#)));
    assert_eq!((fonts("Words"), fonts("Last")), ([false, true], [false, true]));
    assert_eq!(body(&bytes, SLIDE, "Formula"), body(&deck.bytes(), SLIDE, "Formula"));
    assert_eq!(shown(text(&opened(&bytes), "Formula")), shown(text(&result["document"], "Formula")));
    // The size of that text is as little for an edit to write, and the refusal names the text.
    let error = request(&document, json!({"op":"apply_operations","operations":[{"op":"set_text_style","slide_id":"slide-3","ids":["Formula"],"style":{"font_size":30}}]})).unwrap_err();
    assert!(error.contains("slide_id slide-3, element Formula"), "{error}");
}

/// A field of a kind that AISlide does not know, one without a kind and one without a value are fields as well: another style and another page
/// leave them in the file with their kind and their value.
#[test]
fn fields_of_any_kind_stay_fields() {
    let field = |kind: &str, value: &str| format!(r#"<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}"{kind}><a:rPr lang="en-US"/>{value}</a:fld>"#);
    let words = |words: &str| format!(r#"<a:r><a:rPr lang="en-US"/><a:t>{words}</a:t></a:r>"#);
    let texts = [
        ("Figure", field(r#" type="datetimeFigureOut""#, "<a:t>5/5/2026</a:t>"), "5/5/2026"), ("Internal", words("For ") + &field(r#" type="footer""#, "<a:t>Sales</a:t>"), "Sales"),
        ("Chapter", field(r#" type="x-chapter""#, "<a:t>Two</a:t>"), "Two"), ("Empty", words("Page ") + &field(r#" type="slidenum""#, "<a:t></a:t>"), ""),
        ("Bare", words("Page ") + &field(r#" type="slidenum""#, ""), ""), ("Untyped", words("See ") + &field("", "<a:t>there</a:t>"), "there"),
    ];
    let mut deck = Deck::default();
    for (index, (name, text, _)) in texts.iter().enumerate() { deck.slide.push_str(&shape(5 + index as u32, name, None, Some([838_200, 1_000_000 + index as i64 * 600_000, 5_000_000, 500_000]), "", &format!("<a:p>{text}</a:p>"))); }
    let document = deck.open();
    // The kind and the value of the only field of a text.
    let kept = |bytes: &[u8], name: &str| {
        let xml = body(bytes, SLIDE, name).replacen("<p:txBody", &format!(r#"<p:txBody xmlns:p="{P}" xmlns:a="{A}""#), 1);
        let parsed = roxmltree::Document::parse(&xml).unwrap_or_else(|error| panic!("{error}: {xml}"));
        let fields: Vec<_> = parsed.descendants().filter(|node| node.has_tag_name((A, "fld"))).collect();
        assert_eq!(fields.len(), 1, "{name}: {xml}");
        (fields[0].attribute("type").map(str::to_owned), fields[0].descendants().find(|node| node.has_tag_name((A, "t"))).and_then(|node| node.text()).unwrap_or_default().to_owned())
    };
    let resized = execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":960,"height":540,"mode":"scale"})).unwrap()["document"].clone();
    let names: Vec<&str> = texts.iter().map(|(name, _, _)| *name).collect();
    let styled = edit(&document, json!([{"op":"set_text_style","slide_id":"slide-3","ids":names,"style":{"bold":true,"font_size":20}}]));
    for (step, edited, size) in [("another page", resized, None), ("a style", styled, Some(20.0))] {
        let bytes = saved(&edited);
        let again = opened(&bytes);
        for (name, _, value) in &texts {
            assert_eq!(kept(&bytes, name), kept(&deck.bytes(), name), "{step}: {name}");
            assert_eq!(kept(&bytes, name).1, *value, "{step}: {name}");
            assert_eq!(text(&again, name)["text"], text(&document, name)["text"], "{step}: {name}");
            assert!(size.is_none_or(|size| shown(text(&again, name)).iter().all(|run| run.size == size && run.bold)), "{step}: {name}");
        }
    }
}

/// Somebody goes on with a deck of AISlide in PowerPoint and gives a text a shadow, strikes it out or picks a font. AISlide knows none of it, but it can
/// change everything else about the text, and what PowerPoint has given it stays in the file.
#[test]
fn a_text_of_an_own_deck_that_powerpoint_has_changed_takes_edits() {
    const SHADOW: &str = r#"<a:effectLst><a:outerShdw blurRad="38100" dist="38100" dir="2700000"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>"#;
    const DETAILS: &str = r#" panose="020B0604020202020204" pitchFamily="34" charset="0""#;
    type Change = (&'static str, fn(&str) -> String, &'static str);
    let changes: [Change; 6] = [
        ("shadow", |run| run.replacen("<a:latin ", &format!("{SHADOW}<a:latin "), 1), SHADOW),
        ("strike", |run| run.replacen("<a:rPr ", r#"<a:rPr strike="sngStrike" "#, 1), r#"strike="sngStrike""#),
        ("spacing", |run| run.replacen("<a:rPr ", r#"<a:rPr spc="300" "#, 1), r#"spc="300""#),
        ("outline", |run| run.replacen('>', r#"><a:ln w="9525"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#, 1), r#"<a:ln w="9525">"#),
        ("clean", |run| run.replacen("<a:rPr ", r#"<a:rPr smtClean="0" "#, 1), r#"smtClean="0""#),
        ("details", |run| run.replacen(r#"typeface="Arial""#, &format!(r#"typeface="Arial"{DETAILS}"#), 1), DETAILS),
    ];
    let words = |id: &str, y: u32, runs: Value| json!({"type":"text","id":id,"x":80,"y":y,"width":520,"height":80,"text":"Words of this text","font_size":24,"color":"202525","bold":false,"format":{"font_family":"Arial","paragraphs":runs}});
    let two = json!([{"runs":[{"text":"Words of "},{"text":"this text","style":{"bold":true}}]}]);
    for setup in [json!({"design_preset":"none"}), json!({"design_preset":"trust"})] {
        let created = execute_request(json!({"op":"create_presentation","id":"own","title":"Own","setup":setup})).unwrap();
        let made = edit(&created, json!([{"op":"add_elements","slide_id":"slide-1","elements":[words("plain", 200, json!([])), words("runs", 320, two.clone())]}]));
        let bytes = saved(&made);
        for (kind, change, mark) in &changes {
            let mut package = Package::open(bytes.clone()).unwrap();
            let mut xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
            // The first run of each of the two texts.
            for name in ["plain", "runs"] {
                let from = xml.find(&format!(r#"name="{name}""#)).unwrap();
                let start = from + xml[from..].find("<a:rPr ").unwrap();
                let end = start + xml[start..].find("</a:rPr>").unwrap();
                let run = change(&xml[start..end]);
                assert_ne!(run, xml[start..end], "{kind}");
                xml.replace_range(start..end, &run);
            }
            package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
            let document = opened(&package.save().unwrap());
            let marks = |bytes: &[u8]| Package::open(bytes.to_vec()).unwrap().text("ppt/slides/slide1.xml").unwrap().matches(mark).count();
            assert_eq!(marks(&saved(&document)), 2, "{kind}: the file as it is");
            let texts = |document: &Value| ["plain", "runs"].map(|name| shown(document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == name).unwrap()));
            let was = texts(&document);
            let ids = json!(["plain", "runs"]);
            let style = |style: Value| edit(&document, json!([{"op":"set_text_style","slide_id":"slide-1","ids":ids,"style":style}]));
            let page = execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":960,"height":540,"mode":"scale"})).unwrap()["document"].clone();
            let font = execute_request(json!({"op":"replace_font","document":document,"expected_revision":document["revision"],"from":"Arial","to":"Verdana"})).unwrap();
            assert_eq!(font["render_warnings"].as_array().map_or(0, Vec::len), 0, "{kind}: {}", font["render_warnings"]);
            for (step, edited, expected) in [
                ("size", style(json!({"font_size":30})), [Some(30.0), None]), ("color", style(json!({"color":"123456"})), [None, None]), ("page", page, [Some(18.0), None]), ("font", font["document"].clone(), [None, Some(1.0)]),
            ] {
                let place = format!("{setup} {kind} {step}");
                let bytes = saved(&edited);
                let [now, again] = [texts(&edited), texts(&opened(&bytes))];
                assert_eq!(now, again, "{place}: the file says what the deck says");
                assert_ne!(now, was, "{place}");
                for (now, was) in now.iter().flatten().zip(was.iter().flatten()) {
                    assert_eq!(now.size, expected[0].unwrap_or(was.size), "{place}");
                    assert_eq!((now.bold, now.font == was.font), (was.bold, expected[1].is_none()), "{place}");
                    assert_eq!(now.color == was.color, step != "color", "{place}");
                }
                // Another font has other details.
                assert_eq!(marks(&bytes), if *kind == "details" && step == "font" { 0 } else { 2 }, "{place}: what PowerPoint has given the text");
            }
        }
    }
}

/// As above for the cells of a table: what an edit changes goes into a cell as PowerPoint has left it. Rows and columns come and go beside such cells.
#[test]
fn cells_of_an_own_table_that_powerpoint_has_changed_take_edits() {
    let created = execute_request(json!({"op":"create_presentation","id":"own","title":"Own","setup":{"design_preset":"trust"}})).unwrap();
    let rows = json!([["案","特徴","費用"],["A","既存の仕組みを段階的に移行する","1,200万円"],["B","新しい仕組みへ一度に切り替える","2,600万円"]]);
    let made = edit(&created, json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"費用と期間","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"table","rows":rows}}}}]));
    let mut package = Package::open(saved(&made)).unwrap();
    let mut xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
    let mut touch = |words: &str, change: &dyn Fn(&str) -> String| {
        let at = xml.find(words).unwrap();
        let (start, end) = (xml[..at].rfind("<a:r>").unwrap(), at + xml[at..].find("</a:r>").unwrap() + "</a:r>".len());
        let run = change(&xml[start..end]);
        assert_ne!(run, xml[start..end]);
        xml.replace_range(start..end, &run);
    };
    // PowerPoint marks what is typed with a Japanese keyboard, and makes pieces of the run around it.
    let typed = |run: &str| run.replacen("<a:rPr ", r#"<a:rPr kumimoji="1" altLang="en-US" dirty="0" "#, 1);
    touch("1,200万円", &|run| typed(run).replace("1,200万円", "1,200") + &typed(run).replace("1,200万円", "万円"));
    touch("特徴", &|run| run.replacen("<a:rPr ", r#"<a:rPr strike="sngStrike" "#, 1));
    touch("既存の", &|run| run.replacen("<a:latin ", r#"<a:effectLst><a:outerShdw blurRad="38100" dist="38100" dir="2700000"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst><a:latin "#, 1));
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let document = opened(&package.save().unwrap());
    let table = |document: &Value| document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["type"] == "table").unwrap().clone();
    let marks = |document: &Value| { let package = Package::open(saved(document)).unwrap(); ["kumimoji=", "strike=\"sng", "<a:outerShdw"].map(|mark| package.text("ppt/slides/slide1.xml").unwrap().contains(mark)) };
    // The words of each cell with their look, whichever way the table says it. PowerPoint divides words where somebody has typed.
    let drawn = |document: &Value| -> Vec<Vec<(String, Vec<(String, String, bool, String, f64)>)>> {
        let table = table(document);
        let style = |row: usize, column: usize| table["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == row && cell["column"] == column).map(|cell| cell["style"].clone()).unwrap_or_default();
        table["rows"].as_array().unwrap().iter().enumerate().flat_map(|(row, cells)| cells.as_array().unwrap().iter().enumerate().map(|(column, words)| (style(row, column), words.as_str().unwrap().to_owned(), row)).collect::<Vec<_>>()).map(|(style, words, row)| {
            let lines = style["text_format"]["paragraphs"].as_array().filter(|lines| !lines.is_empty()).cloned().unwrap_or_else(|| words.split('\n').map(|line| json!({"runs":[{"text":line}]})).collect());
            lines.iter().map(|line| {
                let alignment = [&line["alignment"], &style["text_format"]["alignment"]].into_iter().find_map(|value| value.as_str()).unwrap_or("left").to_owned();
                let runs = line["runs"].as_array().unwrap().iter().map(|run| {
                    let own = |name: &str| [&run["style"][name], &style["text_style"][name]].into_iter().find(|value| !value.is_null()).cloned();
                    let size = own("font_size").and_then(|size| size.as_f64()).unwrap_or_else(|| table["font_size"].as_f64().unwrap());
                    let word = |name: &str, usual: &str| own(name).and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_else(|| usual.to_owned());
                    (run["text"].as_str().unwrap().to_owned(), word("color", if row == 0 { "@lt1" } else { "@dk1" }), own("bold").map_or(row == 0, |bold| bold == true), word("font_family", "@minor"), (size * 10.0).round() / 10.0)
                }).fold(Vec::<(String, String, bool, String, f64)>::new(), |mut runs, run| {
                    match runs.last_mut().filter(|last| (&last.1, last.2, &last.3, last.4) == (&run.1, run.2, &run.3, run.4)) { Some(last) => last.0.push_str(&run.0), None => runs.push(run) }
                    runs
                });
                (alignment, runs)
            }).collect()
        }).collect()
    };
    assert_eq!(marks(&document), [true; 3]);
    assert_eq!(drawn(&document), drawn(&made));

    let id = table(&document)["id"].clone();
    let change = |operations: Value| execute_request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":id,"operations":operations})).unwrap()["document"].clone();
    let paint = |row: usize, column: usize| json!([{"op":"set_cell_style","row":row,"column":column,"style":{"text_style":{"color":"C00000"}}}]);
    // The file has sizes in hundredths of a point, and one and a half times each size here is such a one.
    let page = execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":1920,"height":1080,"mode":"scale"})).unwrap()["document"].clone();
    for (step, edited, kept, words) in [
        ("the words of a cell", change(json!([{"op":"set_cell_text","row":1,"column":2,"text":"1,300万円"}])), [true; 3], "1,300万円"),
        ("a line more in it", change(json!([{"op":"set_cell_text","row":1,"column":2,"text":"1,200万円\n年内"}])), [true; 3], "1,200万円\n年内"),
        ("the color of a cell", change(paint(1, 2)), [true; 3], "1,200万円"),
        ("the color of the header", change(paint(0, 1)), [true; 3], "1,200万円"),
        ("the color of the shadowed words", change(paint(1, 1)), [true; 3], "1,200万円"),
        ("another page", page, [true; 3], "1,200万円"),
        ("the font of a cell", change(json!([{"op":"set_cell_style","row":1,"column":2,"style":{"text_style":{"font_family":"Meiryo"}}}])), [true; 3], "1,200万円"),
        ("a row at the end", change(json!([{"op":"insert_row","index":3,"values":["C","何もしない","0円"]}])), [true; 3], "1,200万円"),
        ("a row before it", change(json!([{"op":"insert_row","index":1,"values":["C","何もしない","0円"]}])), [true; 3], "0円"),
        // The old header is a row like the others then, and its words are still struck through.
        ("another header", change(json!([{"op":"insert_row","index":0,"values":["x","y","z"]}])), [true; 3], "費用"),
        ("another row less", change(json!([{"op":"remove_row","index":2}])), [true; 3], "1,200万円"),
        ("its row gone", change(json!([{"op":"remove_row","index":1}])), [false, true, false], "2,600万円"),
        ("a column more", change(json!([{"op":"insert_column","index":3,"values":["期間","6か月","3か月"]}])), [true; 3], "1,200万円"),
        ("a column less", change(json!([{"op":"remove_column","index":0}])), [true; 3], ""),
        ("cells made one", change(json!([{"op":"set_cell_text","row":0,"column":2,"text":""},{"op":"merge","region":{"row":0,"column":1,"row_span":1,"col_span":2}}])), [true; 3], "1,200万円"),
    ] {
        assert_eq!(marks(&edited), kept, "{step}: what PowerPoint has given the words");
        assert_ne!(table(&edited), table(&document), "{step}");
        let again = opened(&saved(&edited));
        assert_eq!(table(&again)["rows"], table(&edited)["rows"], "{step}");
        assert_eq!(drawn(&again), drawn(&edited), "{step}: the file says what the deck says");
        if !words.is_empty() { assert_eq!(table(&edited)["rows"][1][2], words, "{step}"); }
    }
}
