//! The designed look of new charts (`options.style`): who fills it, what the file says, what comes back and what the preview promises.
//! No test here depends on an installed font: texts are checked by what they say and where they are, never by their exact width.
use aislide_core::{editing::{create_with_setup, PresentationSetup}, execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const CX: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const KINDS: [&str; 18] = ["column", "bar", "line", "pie", "doughnut", "area", "scatter", "stacked_column", "stacked_bar", "percent_stacked_column", "percent_stacked_bar", "combo", "bubble", "radar", "radar_filled", "column3d", "bar3d", "pie3d"];
const EXTENDED: [&str; 6] = ["funnel", "waterfall", "histogram", "box_whisker", "treemap", "sunburst"];

fn new_deck(preset: Option<&str>) -> Value {
    let setup = PresentationSetup { design_preset: preset.map(String::from), ..Default::default() };
    serde_json::to_value(create_with_setup("look".into(), "Synthetic charts".into(), &setup).unwrap()).unwrap()
}

fn attempt(document: &Value, operations: Value) -> Result<Value, String> {
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations})).map(|result| result["document"].clone()).map_err(|error| error.to_string())
}
fn apply(document: &Value, operations: Value) -> Value { attempt(document, operations).unwrap() }
fn add(document: &Value, elements: Value) -> Value { apply(document, json!([{"op":"add_elements","slide_id":"slide-1","elements":elements}])) }

fn series(name: &str, values: Value) -> Value { json!({"name":name,"values":values}) }

/// A chart as an author gives it: without colors and without a style.
fn chart(kind: &str) -> Value {
    let mut entries = vec![series("Actual", json!([12, 24, 18, 30])), series("Plan", json!([18, 12, 24, 15]))];
    match kind {
        "pie" | "doughnut" | "pie3d" => entries.truncate(1),
        "combo" => { entries[0]["kind"] = json!("column"); entries[1]["kind"] = json!("line"); entries[1]["axis"] = json!("secondary"); }
        "bubble" => for entry in &mut entries { entry["bubble_sizes"] = json!([1, 2, 3, 4]); },
        _ => {}
    }
    let categories = if matches!(kind, "scatter" | "bubble") { json!(["1", "2.5", "4", "7"]) } else { json!(["Q1", "Q2", "Q3", "Q4"]) };
    json!({"type":"chart","id":"chart","x":64,"y":140,"width":1152,"height":480,"kind":kind,"categories":categories,"series":entries})
}
fn single(kind: &str) -> Value { let mut chart = chart(kind); chart["series"].as_array_mut().unwrap().truncate(1); chart }
fn with(mut chart: Value, field: &str, value: Value) -> Value { chart[field] = value; chart }

fn charts<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(fields) => { if fields.get("type").is_some_and(|kind| kind == "chart") { found.push(value); } for value in fields.values() { charts(value, found); } }
        Value::Array(entries) => for value in entries { charts(value, found); },
        _ => {}
    }
}
fn all_charts(value: &Value) -> Vec<&Value> { let mut found = Vec::new(); charts(value, &mut found); found }
fn first(document: &Value) -> &Value { all_charts(&document["deck"]["slides"][0]["elements"])[0] }
fn style(chart: &Value) -> &Value { &chart["options"]["style"] }

/// Gives the deck of a document a theme with two other accents, as a designer would.
fn repaint(document: &Value, first: &str, second: &str) -> Value { recolor(document, &[("accent1", first), ("accent2", second)]) }

/// The same deck with other colors in these places of its theme.
fn recolor(document: &Value, colors: &[(&str, &str)]) -> Value {
    let mut theme = document["deck"]["design"]["theme"].clone();
    if theme.is_null() { theme = serde_json::to_value(aislide_core::design::Theme::default()).unwrap(); }
    theme["name"] = json!("Repainted"); for (slot, color) in colors { theme["colors"][*slot] = json!(color); }
    let deck = execute_request(json!({"op":"apply_theme","deck":document["deck"],"theme":theme})).unwrap();
    execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}})).unwrap()["document"].clone()
}

fn export(document: &Value) -> Package {
    let bytes = STANDARD.decode(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"].as_str().unwrap()).unwrap();
    Package::open(bytes).unwrap()
}
/// The part of the first chart that a slide of the file shows. An edit of an opened file writes a chart to a new part and leaves the one from before in the
/// package, so a part with the number 1 does not tell what the reader of the file sees.
fn chart_xml(document: &Value) -> String {
    let package = export(document);
    let (slide, relation) = (1..).find_map(|number| {
        let slide = format!("slide{number}.xml"); let xml = roxmltree::Document::parse(package.text(&format!("ppt/slides/{slide}")).unwrap()).unwrap();
        let chart = xml.descendants().find(|node| node.has_tag_name((C, "chart")) || node.has_tag_name((CX, "chart")))?;
        Some((slide, chart.attributes().find(|attribute| attribute.name() == "id").unwrap().value().to_owned()))
    }).unwrap();
    let relations = roxmltree::Document::parse(package.text(&format!("ppt/slides/_rels/{slide}.rels")).unwrap()).unwrap();
    let target = relations.descendants().find(|node| node.attribute("Id") == Some(relation.as_str())).and_then(|node| node.attribute("Target")).unwrap();
    package.text(&format!("ppt/charts/{}", target.rsplit('/').next().unwrap())).unwrap().to_owned()
}
/// The whole answer to opening a file, with its warnings.
fn open(package: &Package) -> Value { execute_request(json!({"op":"open_presentation","id":"reopened","base64":STANDARD.encode(package.save().unwrap())})).unwrap() }
fn reopen(package: &Package) -> Value { open(package)["document"].clone() }

fn preview(chart: &Value, theme: Value) -> Value { execute_request(json!({"op":"render_element_preview","element":chart,"theme":theme})).unwrap() }
fn codes(preview: &Value) -> Vec<&str> { preview["warnings"].as_array().unwrap().iter().map(|warning| warning["code"].as_str().unwrap()).collect() }

/// The texts of a preview. Every text is drawn as outlines that carry its words as their title.
fn texts(preview: &Value) -> Vec<String> {
    let document = roxmltree::Document::parse(preview["svg"].as_str().unwrap()).unwrap();
    document.descendants().filter(|node| node.tag_name().name() == "title").filter_map(|node| node.text()).map(str::to_owned).collect()
}

/// An `update_chart` of one chart, with its whole answer.
fn update(document: &Value, id: &str, fields: Value) -> Result<Value, String> {
    let mut operation = json!({"op":"update_chart","slide_id":"slide-1","id":id}); operation.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[operation]})).map_err(|error| error.to_string())
}

/// A raw edit of the document, as Studio sends it.
fn replace(document: &Value, path: &str, value: Value) -> Value {
    execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":path,"value":value}]}})).unwrap()["document"].clone()
}

/// Puts elements of the first slide into a group.
fn group(document: &Value, ids: Value) -> Value {
    execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","operation":{"op":"group","ids":ids,"group_id":"group"}})).unwrap()["transaction"]["document"].clone()
}

fn words() -> Value { json!({"type":"text","id":"words","x":64,"y":640,"width":400,"height":60,"text":"Words","font_size":20,"color":"@dk1","bold":false}) }

/// The number formats of all elements of this name in a chart part.
fn formats<'a>(xml: &'a roxmltree::Document<'_>, parent: &str) -> Vec<&'a str> {
    xml.descendants().filter(|node| node.has_tag_name((C, parent))).filter_map(|node| node.children().find(|node| node.has_tag_name((C, "numFmt")))?.attribute("formatCode")).collect()
}

/// The value of an attribute `val` in every element of this name, in document order.
fn values<'a>(document: &'a roxmltree::Document<'_>, name: &str) -> Vec<&'a str> { document.descendants().filter(|node| node.has_tag_name((C, name))).filter_map(|node| node.attribute("val")).collect() }

/// The chart parts that the core before the look wrote for these charts. A document that has no style must keep them to the byte.
const PLAIN: [(&str, &str); 24] = [
    ("column", "9b54697caa6c7513794e9c2193e7bdba639de03de74326ee4210196c6fa398e9"),
    ("bar", "e2924dd25e67dcf3a7a0b682c7d37bba72c85ac906934920f803e9a734738d4c"),
    ("line", "546b71a67c0aa4df0fc4416c3074cd94515ca56a0e0ef27478c76faf91df77c3"),
    ("pie", "8adb3ec3aa5a6df4a78ff43171a5384d0024d8460fcfaf9ae0cbe5d9848faae4"),
    ("doughnut", "654ae552bae4bc0b1d89d7a180f93d6994f005ee57dafee9e787a01ebb2e5762"),
    ("area", "506ebc62432a46db6c7bc3cedc9a06bd8258c13fb5c7f5190ca2ddc2f05ba6b7"),
    ("scatter", "fa2f46c3a259250fb24b51c5991570d9cbf9fa52807223b528229aa602247f03"),
    ("stacked_column", "ce378f3cd5f867735aa7dd7217c8a1dd26248ca8f4cc1d8edc38760ed5849609"),
    ("stacked_bar", "6ba89dfc9aaed14d8710be94790439eedc0d77786f8dab91ea49cce4812f8022"),
    ("percent_stacked_column", "6e0f4d0777b5b065733944c6499380d21d487296cd05dfc06b085ec9b8d3aa01"),
    ("percent_stacked_bar", "94770805dda60eec3ffbeda5b48ddb9c32ee8724e87afab8619c684c6247b3c3"),
    ("combo", "7889dbfee2bdb244f983980036a823a7dac7e5df40979b16cf07a65df1f0d269"),
    ("bubble", "5de809add9f86e8047487707a61e1cba0342c9caecca5a4dd1008fa9f377200f"),
    ("radar", "9040d14417da26426f7263bfec71b3890790e2254b236cae755aec79627cd080"),
    ("radar_filled", "99907e188a59aa5b3bf94d07011a15efe48376da4ed682d5d43a62bcc65e3a82"),
    ("column3d", "7d8c101353d8a962579e66f094b3c3b7e08a24d9f6dabc82703a80dc8226ea3b"),
    ("bar3d", "5f107399c0f07fdc674236e4ff02e17c94d433e5c44343b54669dd2cf590aaa0"),
    ("pie3d", "42dca3d6da533098c4df939d274f7761cd44738f58e96b4997c5ed363b9a84d2"),
    ("single_column", "8209ae31287d66b4c848224190fec364699a9ba5abbfd4998f1d00ff5139322c"),
    ("column_labels", "57416c7a640f5ec2e29b67ede7f46865f742ca7da01a2f859d24c80466c03b56"),
    ("line_axes", "630a7add15975f5023462f1ceb642c56f0c4846c76eed105391fa576f7080676"),
    ("scatter_trend", "2fd93e3094f2f9d52a7cc1cd9768ccf76fb15ec67e28b7630a3266f88844f40e"),
    ("pie_labels", "017b80fa81f37e21ffbc1ead32db0269fb11aca387640d1e617443a1c92124ef"),
    ("stacked_labels", "9439e0604908628e4788ddabb4558e95d97f5e8116df2f84533eb23b61dba843"),
];

fn plain(name: &str) -> Value {
    let mut chart = match name {
        "single_column" => single("column"),
        "column_labels" => with(single("column"), "options", json!({"data_labels":{"show_value":true,"position":"outside_end","number_format":"#,##0.0"}})),
        "line_axes" => with(chart("line"), "options", json!({"legend":"bottom","primary_axis":{"min":0,"max":40,"major_unit":10,"number_format":"0.0"},"category_axis":{"reverse":true,"label_position":"low"}})),
        "scatter_trend" => { let mut chart = with(single("scatter"), "categories", json!(["1", "2", "3", "4"])); chart["series"][0]["trendline"] = json!({"kind":"linear","display_equation":true,"display_r_squared":true}); chart["series"][0]["error_bars"] = json!({"kind":"fixed_value","direction":"y","value":2}); chart }
        "pie_labels" => with(chart("pie"), "options", json!({"legend":"right","data_labels":{"show_percent":true,"show_category_name":true,"position":"best_fit"}})),
        "stacked_labels" => with(chart("stacked_bar"), "options", json!({"data_labels":{"show_value":true,"position":"center"}})),
        "bubble" => with(chart("bubble"), "categories", json!(["1", "2", "3", "4"])),
        kind => chart(kind),
    };
    for (entry, color) in chart["series"].as_array_mut().unwrap().iter_mut().zip(["087F73", "@accent2"]) { entry["color"] = json!(color); }
    chart
}

#[test]
fn charts_without_a_style_are_written_to_the_byte_as_before() {
    for (name, expected) in PLAIN {
        let deck = json!({"version":1,"title":"Plain charts","width":1280,"height":720,"slides":[{"id":"s1","title":"Plain","background":"FFFFFF","notes":"","elements":[plain(name)]}]});
        let result = execute_request(json!({"op":"export","deck":deck})).unwrap();
        let package = Package::open(STANDARD.decode(result["base64"].as_str().unwrap()).unwrap()).unwrap();
        let written: String = Sha256::digest(package.text("ppt/charts/chart1.xml").unwrap().as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(written, expected, "{name}");
        let element = &reopen(&package)["deck"]["slides"][0]["elements"][0];
        assert!(style(element).is_null(), "{name}: a file without the look comes back without a style");
    }
}

#[test]
fn every_kind_gets_the_look_and_comes_back_with_it() {
    for kind in KINDS {
        let document = add(&new_deck(None), json!([chart(kind)]));
        let element = first(&document);
        assert_eq!(style(element)["text_size"], 16.0, "{kind}: the caption size of the deck");
        for (index, entry) in element["series"].as_array().unwrap().iter().enumerate() { assert_eq!(entry["color"], format!("@accent{}", index + 1), "{kind}"); }

        let package = export(&document);
        let xml = package.text("ppt/charts/chart1.xml").unwrap();
        let parsed = roxmltree::Document::parse(xml).unwrap(); let root = parsed.root_element();
        let text = root.children().find(|node| node.has_tag_name((C, "txPr"))).unwrap_or_else(|| panic!("{kind}: the chart as a whole has a text format"));
        let run = text.descendants().find(|node| node.has_tag_name((A, "defRPr"))).unwrap();
        assert_eq!(run.attribute("sz"), Some("1200"), "{kind}");
        assert_eq!(run.descendants().find(|node| node.has_tag_name((A, "schemeClr"))).unwrap().attribute("val"), Some("dk2"), "{kind}");
        assert_eq!(run.children().find(|node| node.has_tag_name((A, "ea"))).unwrap().attribute("typeface"), Some("+mn-ea"), "{kind}");
        assert_eq!(values(&parsed, "roundedCorners"), ["0"], "{kind}");
        assert!(values(&parsed, "majorTickMark").iter().all(|mark| *mark == "none"), "{kind}");
        assert!(!root.descendants().any(|node| node.has_tag_name((A, "srgbClr"))), "{kind}: every color follows the theme");

        let reopened = reopen(&package); let back = first(&reopened);
        for field in ["kind", "categories", "series", "options"] { assert_eq!(back[field], element[field], "{kind} {field}"); }
        // The file is known to be the core's own, so its data can still be changed.
        let mut entries = back["series"].clone(); entries[0]["values"][3] = json!(33);
        let edited = apply(&reopened, json!([{"op":"update_chart","slide_id":"slide-1","id":"chart","series":entries}]));
        assert_eq!(first(&edited)["options"], element["options"], "{kind}: an edit of the data leaves the look alone");
        assert_eq!(first(&reopen(&export(&edited)))["series"][0]["values"][3], 33.0, "{kind}");
    }
}

/// An example chart of a chartEx kind as the product makes it.
fn example(kind: &str) -> Value { execute_request(json!({"op":"create_object","id":"chart","kind":"chart","preset":kind})).unwrap() }

#[test]
fn extended_kinds_get_the_text_and_the_colors_of_the_look_and_come_back_with_it() {
    for kind in EXTENDED {
        let element = example(kind);
        assert_eq!(style(&element)["text_size"], 16.0, "{kind}");
        let document = add(&new_deck(None), json!([element.clone()]));
        let mut options = element["options"].clone(); if kind == "waterfall" { options["style"]["fall_color"] = json!("@accent4"); }
        assert_eq!(first(&document)["options"], options, "{kind}: only the color of falling steps waits for the theme of the deck");
        let package = export(&document); let parsed = roxmltree::Document::parse(package.text("ppt/charts/chart1.xml").unwrap()).unwrap();
        let formats: Vec<_> = parsed.descendants().filter(|node| node.has_tag_name((A, "defRPr")) || node.has_tag_name((A, "endParaRPr"))).collect();
        assert!(formats.len() >= 4 && formats.iter().all(|format| format.attribute("sz") == Some("1200")), "{kind}: every text has the one size");
        assert!(parsed.root_element().children().any(|node| node.has_tag_name((CX, "txPr"))), "{kind}: the chart as a whole has a text format");
        assert!(!parsed.descendants().any(|node| node.has_tag_name((A, "srgbClr"))), "{kind}: every color follows the theme");
        let hidden = |id: &str| parsed.descendants().find(|node| node.has_tag_name((CX, "axis")) && node.attribute("id") == Some(id)).map(|axis| axis.attribute("hidden").is_some());
        assert_eq!((hidden("0"), hidden("1")), match kind { "waterfall" => (Some(false), Some(true)), "funnel" => (Some(false), None), "histogram" | "box_whisker" => (Some(false), Some(false)), _ => (None, None) }, "{kind}: names have an axis, values on the bars take the place of theirs");
        let filled = parsed.descendants().find(|node| node.has_tag_name((CX, "series"))).unwrap().children().filter(|node| node.has_tag_name((CX, "spPr"))).any(|shape| shape.children().any(|node| node.has_tag_name((A, "solidFill"))));
        assert_eq!(filled, !matches!(kind, "waterfall" | "treemap" | "sunburst"), "{kind}: the steps of a waterfall have fills of their own, and Office tells one branch from the next by color as long as the series has no fill");

        let reopened = reopen(&package); let back = first(&reopened);
        let saved = first(&document);
        for field in ["kind", "categories", "series", "options"] { assert_eq!(back[field], saved[field], "{kind} {field}"); }
        let edited = apply(&reopened, json!([{"op":"update_chart","slide_id":"slide-1","id":"chart","options":{"legend":"hidden","style":{"text_size":20,"gridlines":kind == "waterfall"}}}]));
        assert_eq!((&first(&edited)["options"]["legend"], &style(first(&edited))["text_size"]), (&json!("hidden"), &json!(20.0)), "{kind}: the file is known to be the core's own");
        let again = reopen(&export(&edited)); assert_eq!(style(first(&again))["text_size"], 20.0, "{kind}");
        // A waterfall has no legend of its own, so a hidden one reads back as not given.
        let mut kept = first(&edited)["options"].clone(); if kind == "waterfall" { kept.as_object_mut().unwrap().remove("legend"); }
        if matches!(kind, "waterfall" | "histogram" | "box_whisker") { assert_eq!(first(&again)["options"], kept, "{kind}"); }
        for size in [13.5, 11.3, 15.0, 8.0, 40.0] {
            let sized = apply(&document, json!([{"op":"update_chart","slide_id":"slide-1","id":"chart","options":{"style":{"text_size":size}}}]));
            assert_eq!(style(first(&reopen(&export(&sized))))["text_size"], size, "{kind}: the file holds hundredths of a point");
        }

        for (field, value, reason) in [("highlight", json!([0]), "needs one series"), ("series_title", json!(true), "series_title is not available")] {
            let mut styled = element.clone(); styled["options"]["style"][field] = value;
            let error = attempt(&new_deck(None), json!([{"op":"add_elements","slide_id":"slide-1","elements":[styled]}])).unwrap_err();
            assert!(error.contains(reason), "{kind}: {error}");
        }
    }
}

#[test]
fn a_chart_keeps_its_look_when_it_becomes_a_waterfall_and_back() {
    let document = add(&new_deck(None), json!([with(single("column"), "options", json!({"style":{"highlight":[1],"text_size":18}}))]));
    let update = |document: &Value, fields: Value| { let mut operation = json!({"op":"update_chart","slide_id":"slide-1","id":"chart"}); operation.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone()); apply(document, json!([operation])) };
    let turned = update(&document, json!({"kind":"waterfall","options":{"waterfall_totals":[0]}}));
    assert_eq!(style(first(&turned)), &json!({"text_size":18.0}), "a waterfall has no highlight");
    let back = update(&turned, json!({"kind":"bar"}));
    assert_eq!((style(first(&back)), &first(&back)["options"]["category_axis"]["reverse"]), (&json!({"text_size":18.0}), &json!(true)));
    // The numbers of a funnel lie on its bars. Where a bar is narrower than its number, lighter bars let one ink read on the bars and on the page.
    for (numbers, ink, faint) in [(json!([100, 80, 60, 40]), "@lt1", false), (json!([100, 40, 10, 1]), "@dk1", true)] {
        let funnel = update(&document, json!({"kind":"funnel","series":[{"name":"Leads","values":numbers,"color":"1F4E79"}]}));
        assert_eq!((&style(first(&funnel))["label_colors"], chart_xml(&funnel).contains("<a:alpha ")), (&json!([ink]), faint));
        assert_eq!(first(&reopen(&export(&funnel)))["series"], first(&funnel)["series"]);
    }
}

/// The columns of an author that become a waterfall with a total at its end.
fn bridge(document: &Value) -> Value {
    let orders = with(with(single("column"), "categories", json!(["Start", "New", "Lost", "End"])), "series", json!([series("Orders", json!([5700, 2400, -2600, 5500]))]));
    edit(&add(document, json!([orders])), json!({"kind":"waterfall","options":{"waterfall_totals":[3]}}))
}
fn edit(document: &Value, fields: Value) -> Value { update(document, "chart", fields).unwrap()["document"].clone() }

/// The colors that the file gives the steps of a waterfall one by one.
fn step_colors(document: &Value) -> Vec<String> {
    let xml = chart_xml(document); let parsed = roxmltree::Document::parse(&xml).unwrap();
    parsed.descendants().filter(|node| node.has_tag_name((CX, "dataPt"))).enumerate().map(|(index, step)| {
        assert_eq!(step.attribute("idx"), Some(index.to_string().as_str()), "every step has one fill, in the order of the data");
        let color = step.descendants().find(|node| node.attribute("val").is_some()).unwrap();
        format!("{}{}", if color.has_tag_name((A, "schemeClr")) { "@" } else { "" }, color.attribute("val").unwrap())
    }).collect()
}

/// The colors of the bars in a preview without a legend: they are the only rectangles in it.
fn bar_colors(preview: &Value) -> Vec<String> {
    let picture = roxmltree::Document::parse(preview["svg"].as_str().unwrap()).unwrap();
    picture.descendants().filter(|node| node.attribute("d").is_some_and(|line| line.matches('H').count() == 2 && line.ends_with('Z'))).map(|bar| bar.attribute("fill").unwrap().to_owned()).collect()
}

/// What opening a file says about the colors of single bars.
fn told_of_colors(answer: &Value) -> usize { answer["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|warning| warning.contains("other colors")).count() }

#[test]
fn a_waterfall_has_the_colors_of_the_waterfall_part_in_every_theme() {
    let steps = json!([{"label":"Start","value":5700},{"label":"New","value":2400},{"label":"Lost","value":-2600},{"label":"End","value":5500,"total":true}]);
    let part = json!({"version":1,"preset":"water-fall/balanced","title":"Orders","data":{"kind":"waterfall","unit":"Orders","steps":steps}});
    let mut decks = std::collections::BTreeMap::new();
    for preset in ["trust", "public", "minimal", "stylish", "pop", "dynamic", "luxury"] {
        // The parts are drawn for a light page.
        let document = page(&bridge(&new_deck(Some(preset))), "FFFFFF"); let colors = step_colors(&document);
        let both = apply(&document, json!([{"op":"add_part","slide_id":"slide-1","id":"part","spec":part}]));
        let drawn = both["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "part").unwrap()["children"].as_array().unwrap();
        assert_eq!(drawn.iter().filter(|child| child["type"] == "rect").map(|bar| bar["fill"].as_str().unwrap()).collect::<Vec<_>>(), colors, "{preset}");
        assert_eq!([&colors[0], &colors[1], &colors[3]], ["@accent1", "@accent1", "@dk1"], "{preset}: rises, and the total in ink");
        let theme = &document["deck"]["design"]["theme"];
        assert_eq!(bar_colors(&preview(first(&document), theme.clone())), colors.iter().map(|color| format!("#{}", theme["colors"][&color[1..]].as_str().unwrap())).collect::<Vec<_>>(), "{preset}: the preview shows the file");
        decks.insert(preset, (colors[2].clone(), document));
    }
    let (other, _) = decks.values().find(|(fall, _)| *fall != decks["trust"].0).expect("the themes do not all have the same accent for falls");
    for (preset, (fall, document)) in &decks {
        let deck = execute_request(json!({"op":"apply_design_preset","deck":decks["trust"].1["deck"],"preset_id":preset})).unwrap();
        assert_eq!(step_colors(&replace(&decks["trust"].1, "/deck", deck))[2], *fall, "trust, then {preset}");
        // The format painter brings the look, not the accent of the other theme.
        let format = execute_request(json!({"op":"copy_format","document":decks["trust"].1,"slide_id":"slide-1","id":"chart"})).unwrap();
        let painted = execute_request(json!({"op":"apply_format","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","ids":["chart"],"style":format})).unwrap()["document"].clone();
        assert_eq!(step_colors(&painted)[2], *fall, "the look of trust in {preset}, where some have {other}");
    }
}

#[test]
fn the_steps_of_a_waterfall_follow_their_values_their_totals_and_their_page() {
    // What the file says comes back, and nothing in it calls for a word about its colors.
    let steps = |document: &Value| {
        let answer = open(&export(document));
        assert_eq!((&first(&answer["document"])["options"], told_of_colors(&answer)), (&first(document)["options"], 0));
        step_colors(document)
    };
    let values = |values: Value| json!({"series":[series("Orders", values)]});
    let document = bridge(&new_deck(None)); let fall = style(first(&document))["fall_color"].as_str().unwrap();
    assert_eq!(steps(&document), ["@accent1", "@accent1", fall, "@dk1"]);
    let xml = chart_xml(&document); let parsed = roxmltree::Document::parse(&xml).unwrap();
    let entry = parsed.descendants().find(|node| node.has_tag_name((CX, "series"))).unwrap();
    assert_eq!(entry.children().map(|node| node.tag_name().name()).collect::<Vec<_>>(), ["tx", "dataPt", "dataPt", "dataPt", "dataPt", "dataLabels", "dataId", "layoutPr"], "the order of the schema");
    assert!(!parsed.descendants().any(|node| node.has_tag_name((CX, "legend"))), "the direction and the number of a step say what it is");

    let turned = edit(&document, json!({"series":[series("Orders", json!([5700, -2400, 2600, 5900]))],"options":{"waterfall_totals":[0, 3]}}));
    assert_eq!(steps(&turned), ["@dk1", fall, "@accent1", "@dk1"], "other signs and another total");
    let rising = edit(&turned, values(json!([5700, 2400, 2600, 10_700])));
    assert_eq!((steps(&rising), &style(first(&rising))["fall_color"]), (["@dk1", "@accent1", "@accent1", "@dk1"].map(String::from).to_vec(), &Value::Null), "nothing goes down");
    assert_eq!(steps(&edit(&rising, values(json!([5700, -2400, 2600, 5900])))), ["@dk1", fall, "@accent1", "@dk1"]);
    assert_eq!(steps(&edit(&reopen(&export(&document)), values(json!([5700, -2400, 2600, 5700])))), ["@accent1", fall, "@accent1", "@dk1"], "a file of the core can still be changed");
    assert_eq!(steps(&page(&document, "202525")), ["@accent1", "@accent1", fall, "@lt1"], "the ink of a dark page is the light one");
    assert_eq!(steps(&page(&page(&document, "202525"), "FFFFFF")), ["@accent1", "@accent1", fall, "@dk1"]);

    // A legend that somebody asks for has the colors of the steps. A color for the series is the color of all of them, and columns have no use for that of falls.
    let named = edit(&document, json!({"options":{"legend":"top"}})); let shown = preview(first(&named), Value::Null);
    assert!(["Increase", "Decrease", "Total"].iter().all(|name| texts(&shown).iter().any(|text| text == name)));
    let mut keys = bar_colors(&shown); let bars = keys.split_off(3); assert_eq!(keys, [&bars[0], &bars[2], &bars[3]].map(String::clone), "rises, falls and totals");
    let own = edit(&document, json!({"series":[{"name":"Orders","values":[5700, 2400, -2600, 5500],"color":"1F4E79"}]}));
    assert_eq!((steps(&own).len(), &style(first(&own))["fall_color"], bar_colors(&preview(first(&own), Value::Null))), (0, &Value::Null, vec!["#1F4E79".to_owned(); 4]));
    assert_eq!(style(first(&edit(&document, json!({"kind":"column"})))), &json!({"text_size":16.0}));
}

#[test]
fn what_falls_in_a_theme_of_one_color_is_seen_on_light_and_on_dark_pages() {
    let one = ["accent1", "accent2", "accent3", "accent4", "accent5", "accent6"].map(|slot| (slot, "5B9BD5"));
    let deck = recolor(&new_deck(None), &[&one[..], &[("dk2", "1F3864")]].concat()); let fall = |document: &Value| step_colors(document)[2].clone();
    let light = bridge(&deck); let dark = page(&light, "@dk2");
    assert_eq!([fall(&light), fall(&dark), fall(&page(&dark, "FFFFFF"))], ["@dk2", "C0392B", "@dk2"], "the secondary text has the color of the dark page");
    assert_eq!(fall(&bridge(&page(&deck, "@dk2"))), "C0392B", "a chart that was made on the dark page");
    let answer = open(&export(&dark)); assert_eq!((&first(&answer["document"])["options"], told_of_colors(&answer)), (&first(&dark)["options"], 0));
    assert_eq!(fall(&page(&answer["document"], "FFFFFF")), "@dk2", "the page of the file becomes light");
    assert_eq!(fall(&page(&edit(&light, json!({"options":{"style":{"fall_color":"C00000"}}})), "@dk2")), "C00000", "a color of somebody's own");
    // A copy takes the color for the page where it arrives.
    let both = with_dark_slide(&light);
    let copied = execute_request(json!({"op":"edit_selection","document":both,"expected_revision":both["revision"],"slide_id":"slide-1","operation":{"op":"copy","ids":["chart"],"format":"keep_source_formatting"}})).unwrap()["clipboard"].clone();
    let pasted = execute_request(json!({"op":"edit_selection","document":both,"expected_revision":both["revision"],"slide_id":"dark","operation":{"op":"paste","id_prefix":"copy","dx":0,"dy":0},"clipboard":copied})).unwrap()["transaction"]["document"].clone();
    let there = all_charts(&pasted["deck"]["slides"][1]); assert_eq!(there[0]["options"]["style"]["fall_color"], "C0392B");
}

#[test]
fn a_color_that_somebody_gives_the_falling_steps_stays() {
    let document = edit(&bridge(&new_deck(None)), json!({"options":{"style":{"fall_color":"C00000"}}}));
    let values = json!({"series":[series("Orders", json!([5700, 2400, -2700, 5400]))]});
    let colors = ["@accent1", "@accent1", "C00000", "@dk1"];
    for (what, document) in [
        ("as given", document.clone()), ("other values", edit(&document, values.clone())), ("larger text", edit(&document, json!({"options":{"style":{"text_size":20}}}))),
        ("another theme", repaint(&document, "0B6E4F", "F4B000")), ("a reopened file", edit(&reopen(&export(&document)), values)),
    ] { assert_eq!(step_colors(&document), colors, "{what}"); }
    // The same color in the file of a chart whose falls the look had painted: somebody has changed all of them there.
    let mut package = export(&bridge(&new_deck(None))); let xml = package.text("ppt/charts/chart1.xml").unwrap().replace("<a:schemeClr val=\"accent4\"/>", "<a:srgbClr val=\"C00000\"/>");
    package.replace_part("ppt/charts/chart1.xml", xml.into_bytes()).unwrap();
    let answer = open(&package); assert_eq!((&style(first(&answer["document"]))["fall_color"], told_of_colors(&answer)), (&json!("C00000"), 0));
    assert_eq!(step_colors(&repaint(&answer["document"], "0B6E4F", "F4B000")), colors);
}

#[test]
fn other_colors_of_single_bars_are_told_and_stay_in_the_file() {
    let waterfall = bridge(&new_deck(None)); let tree = add(&new_deck(None), json!([example("treemap")]));
    let mut bare = first(&waterfall).clone(); bare["options"] = json!({"waterfall_totals":[3]});
    let bare = replace(&new_deck(None), "/deck/slides/0/elements", json!([bare]));
    let red = |point: usize| format!("<cx:dataPt idx=\"{point}\"><cx:spPr><a:solidFill><a:srgbClr val=\"C00000\"/></a:solidFill></cx:spPr></cx:dataPt>");
    let rise = "<cx:dataPt idx=\"1\"><cx:spPr><a:solidFill><a:schemeClr val=\"accent1\"/></a:solidFill></cx:spPr></cx:dataPt>";
    let faint = rise.replace("<a:schemeClr val=\"accent1\"/>", "<a:schemeClr val=\"accent1\"><a:alpha val=\"50000\"/></a:schemeClr>");
    let outlined = rise.replace("</cx:spPr>", "<a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"C00000\"/></a:solidFill></a:ln></cx:spPr>");
    let unpainted = |xml: &str| { let (start, rest) = xml.split_once("<cx:dataPt ").unwrap(); format!("{start}{}", &rest[rest.rfind("</cx:dataPt>").unwrap() + "</cx:dataPt>".len()..]) };
    type Change<'a> = &'a dyn Fn(&str) -> String;
    let cases: [(&str, &Value, Change<'_>); 7] = [
        ("another color for one rise", &waterfall, &|xml| xml.replace(rise, &red(1))),
        ("a paler rise", &waterfall, &|xml| xml.replace(rise, &faint)),
        ("an outline", &waterfall, &|xml| xml.replace(rise, &outlined)),
        ("a rise without a color", &waterfall, &|xml| xml.replace(rise, "")),
        ("no colors at all", &waterfall, &unpainted),
        ("one branch of a treemap", &tree, &|xml| xml.replace("<cx:dataLabels", &format!("{}<cx:dataLabels", red(0)))),
        ("a step of a chart without a look", &bare, &|xml| xml.replace("<cx:dataId", &format!("{}<cx:dataId", red(2)))),
    ];
    for (name, document, change) in cases {
        let mut package = export(document); assert_eq!(told_of_colors(&open(&package)), 0, "{name}: not in the file as it was saved");
        let xml = package.text("ppt/charts/chart1.xml").unwrap().to_owned(); let changed = change(&xml); assert_ne!(xml, changed, "{name}");
        package.replace_part("ppt/charts/chart1.xml", changed.clone().into_bytes()).unwrap();
        let answer = open(&package); let opened = &answer["document"];
        assert_eq!((all_charts(&opened["deck"]).len(), told_of_colors(&answer)), (1, 1), "{name}: {}", answer["warnings"]);
        assert_eq!(first(opened)["kind"], first(document)["kind"], "{name}");
        for document in [opened, &add(opened, json!([words()])), &repaint(opened, "0B6E4F", "F4B000")] { assert_eq!(chart_xml(document), changed, "{name}: the file keeps its chart to the byte"); }
        let error = update(opened, "chart", json!({"series":[series("Orders", first(document)["series"][0]["values"].clone())]})).unwrap_err();
        assert!(error.contains("custom native chart"), "{name}: {error}");
    }
}

#[test]
fn a_copy_of_a_waterfall_or_a_treemap_keeps_the_colors_of_its_parts() {
    for document in [bridge(&new_deck(Some("trust"))), add(&new_deck(Some("trust")), json!([example("treemap")]))] {
        let request = |operation: Value, clipboard: Value| execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","operation":operation,"clipboard":clipboard})).unwrap();
        let copied = request(json!({"op":"copy","ids":["chart"],"format":"keep_source_formatting"}), Value::Null)["clipboard"].clone();
        let pasted = request(json!({"op":"paste","id_prefix":"copy","dx":0,"dy":0}), copied)["transaction"]["document"].clone();
        let charts = all_charts(&pasted["deck"]["slides"][0]); assert_eq!(charts.len(), 2);
        assert_eq!((&charts[0]["series"], &charts[0]["options"]), (&charts[1]["series"], &charts[1]["options"]));
    }
}

#[test]
fn an_extended_chart_that_office_changed_is_still_read_but_not_written_again() {
    let mut package = export(&add(&new_deck(None), json!([example("waterfall")])));
    let xml = package.text("ppt/charts/chart1.xml").unwrap().to_owned();
    // Another place for the labels, and text formats that stand in only one of their two places.
    let changed: String = xml.replacen("pos=\"outEnd\"", "pos=\"inEnd\"", 1).split("<a:defRPr").enumerate().map(|(index, part)| if index == 0 { part.to_owned() } else { format!("<a:defRPr/>{}", part.split_once("</a:defRPr>").unwrap().1) }).collect();
    package.replace_part("ppt/charts/chart1.xml", changed.into_bytes()).unwrap();
    let opened = reopen(&package);
    assert_eq!((&first(&opened)["kind"], &style(first(&opened))["text_size"]), (&json!("waterfall"), &json!(16.0)));
    let error = attempt(&opened, json!([{"op":"update_chart","slide_id":"slide-1","id":"chart","options":{"legend":"top"}}])).unwrap_err();
    assert!(error.contains("custom native chart"), "{error}");
}

#[test]
fn an_extended_chart_with_another_font_is_still_a_chart() {
    let fonts = |xml: &str| xml.replace("typeface=\"+mn-lt\"", "typeface=\"Synthetic Sans\"").replace("typeface=\"+mn-ea\"", "typeface=\"Synthetic Sans\"");
    for kind in EXTENDED {
        let document = add(&new_deck(None), json!([example(kind)])); let mut package = export(&document);
        let changed = fonts(package.text("ppt/charts/chart1.xml").unwrap()); package.replace_part("ppt/charts/chart1.xml", changed.clone().into_bytes()).unwrap();
        let opened = reopen(&package); let charts = all_charts(&opened["deck"]);
        assert_eq!(charts.iter().map(|chart| &chart["kind"]).collect::<Vec<_>>(), [kind], "a chart, not an object that nobody can read");
        assert_eq!((&charts[0]["series"], style(charts[0])), (&first(&document)["series"], style(first(&document))), "{kind}");
        for document in [&opened, &add(&opened, json!([words()]))] { assert_eq!(chart_xml(document), changed, "{kind}: the font stays"); }
        assert!(update(&opened, "chart", json!({"options":{"legend":"bottom"}})).unwrap_err().contains("custom native chart"), "{kind}: an edit would write the chart without it");
    }
    // Text formats alone do not make the look: Office writes only the font that somebody chose.
    let mut plain = example("waterfall"); plain["options"].as_object_mut().unwrap().remove("style");
    let mut package = export(&replace(&new_deck(None), "/deck/slides/0/elements", json!([plain])));
    let format = "<cx:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"1200\"/></a:pPr><a:endParaRPr lang=\"en-US\" sz=\"1200\"><a:latin typeface=\"Synthetic Sans\"/></a:endParaRPr></a:p></cx:txPr>";
    let changed = package.text("ppt/charts/chart1.xml").unwrap().replace("</cx:chart>", &format!("</cx:chart>{format}")); assert!(changed.contains(format));
    package.replace_part("ppt/charts/chart1.xml", changed.into_bytes()).unwrap();
    assert_eq!((&first(&reopen(&package))["kind"], &first(&reopen(&package))["options"]["style"]), (&json!("waterfall"), &Value::Null));
}

#[test]
fn legend_and_heading_follow_the_number_of_series() {
    let one = chart_xml(&add(&new_deck(None), json!([single("line")])));
    let one = roxmltree::Document::parse(&one).unwrap();
    assert!(!one.descendants().any(|node| node.has_tag_name((C, "legend"))), "one series needs no legend");
    let title = one.descendants().find(|node| node.has_tag_name((C, "title"))).expect("the name of the only series stands over the plot");
    assert_eq!(title.descendants().find(|node| node.has_tag_name((C, "f"))).unwrap().text(), Some("Sheet1!$B$1"), "and follows its cell");
    assert_eq!(title.descendants().find(|node| node.has_tag_name((C, "v"))).unwrap().text(), Some("Actual"));
    assert_eq!(values(&one, "autoTitleDeleted"), ["0"]);

    let two = chart_xml(&add(&new_deck(None), json!([chart("line")])));
    let two = roxmltree::Document::parse(&two).unwrap();
    assert_eq!(values(&two, "legendPos"), ["t"]);
    assert_eq!(values(&two, "autoTitleDeleted"), ["1"]);

    for (options, titled, legend) in [(json!({"style":{"series_title":false}}), false, false), (json!({"legend":"bottom"}), false, true), (json!({"legend":"bottom","style":{"series_title":true}}), true, true), (json!({"legend":"hidden"}), false, false)] {
        let document = add(&new_deck(None), json!([with(single("line"), "options", options.clone())]));
        let xml = chart_xml(&document); let parsed = roxmltree::Document::parse(&xml).unwrap();
        assert_eq!(parsed.descendants().any(|node| node.has_tag_name((C, "title"))), titled, "{options}");
        assert_eq!(parsed.descendants().any(|node| node.has_tag_name((C, "legend"))), legend, "{options}");
        assert_eq!(first(&reopen(&export(&document)))["options"], first(&document)["options"], "{options}");
    }
}

#[test]
fn a_highlight_keeps_the_color_of_the_named_categories() {
    for kind in ["column", "bar", "line", "pie", "doughnut", "column3d", "bar3d", "pie3d"] {
        let document = add(&new_deck(None), json!([with(single(kind), "options", json!({"style":{"highlight":[3]}}))]));
        let package = export(&document); let parsed = roxmltree::Document::parse(package.text("ppt/charts/chart1.xml").unwrap()).unwrap();
        let polar = matches!(kind, "pie" | "doughnut" | "pie3d");
        let points: Vec<_> = parsed.descendants().filter(|node| node.has_tag_name((C, "dPt"))).collect();
        let faint = |node: roxmltree::Node<'_, '_>| node.descendants().any(|node| node.has_tag_name((A, "alpha")));
        assert_eq!(points.len(), if polar { 4 } else { 1 }, "{kind}");
        for point in &points { let index = point.children().find(|node| node.has_tag_name((C, "idx"))).unwrap().attribute("val").unwrap(); assert_eq!(faint(*point), index != "3", "{kind} {index}"); }
        if !polar {
            let entry = parsed.descendants().find(|node| node.has_tag_name((C, "ser"))).unwrap(); let of = |name: &str| entry.children().find(|node| node.has_tag_name((C, name)));
            assert!(faint(of("spPr").unwrap()), "{kind}: the other marks step back");
            // A transparent line would show through a transparent marker, so only the highlighted point has one.
            let symbol = |node: roxmltree::Node<'_, '_>| node.descendants().find(|node| node.has_tag_name((C, "symbol"))).unwrap().attribute("val").map(str::to_owned);
            if kind == "line" { assert_eq!((symbol(of("marker").unwrap()).as_deref(), symbol(points[0]).as_deref()), (Some("none"), Some("circle"))); }
        }
        // Without labels of its own the chart writes the value of the highlighted category, and only that one.
        let labels: Vec<_> = parsed.descendants().filter(|node| node.has_tag_name((C, "dLbl"))).collect();
        assert_eq!(labels.len(), 1, "{kind}");
        assert_eq!(labels[0].children().find(|node| node.has_tag_name((C, "idx"))).unwrap().attribute("val"), Some("3"), "{kind}");
        assert_eq!(labels[0].children().find(|node| node.has_tag_name((C, if polar { "showPercent" } else { "showVal" }))).unwrap().attribute("val"), Some("1"), "{kind}");
        assert_eq!(first(&reopen(&package))["options"], first(&document)["options"], "{kind}");
    }
}

#[test]
fn a_style_that_does_not_fit_the_chart_is_refused_with_the_reason() {
    for (chart, style, reason) in [
        (chart("column"), json!({"highlight":[0]}), "needs one series"), (single("area"), json!({"highlight":[0]}), "needs one series"), (single("scatter"), json!({"highlight":[0]}), "needs one series"),
        (single("column"), json!({"highlight":[4]}), "names category 4, but the chart has 4"), (single("column"), json!({"highlight":[1,1]}), "names a category twice"),
        (single("column"), json!({"text_size":7}), "8 to 40 pixels"), (single("column"), json!({"text_size":41}), "8 to 40 pixels"), (single("column"), json!({"text_color":"red"}), "color"),
    ] {
        let error = attempt(&new_deck(None), json!([{"op":"add_elements","slide_id":"slide-1","elements":[with(chart, "options", json!({"style":style}))]}])).unwrap_err();
        assert!(error.contains(reason), "{style}: {error}");
    }
    // The look in raw data has to be complete; only the calls that make a new chart fill one in.
    let deck = |chart: Value| json!({"version":1,"title":"Raw","width":1280,"height":720,"slides":[{"id":"s1","title":"Raw","background":"FFFFFF","notes":"","elements":[chart]}]});
    let raw = |chart: Value| execute_request(json!({"op":"new_document","id":"raw","deck":deck(chart)})).map_err(|error| error.to_string());
    let mut open = plain("column"); open["options"] = json!({"style":{"gridlines":false}});
    assert!(raw(open).unwrap_err().contains("8 to 40 pixels"));
}

#[test]
fn what_an_author_says_stays_and_an_edit_changes_only_what_it_names() {
    let given = json!({"style":{"text_size":20.0,"text_color":"@accent3","gridlines":false,"series_title":false,"highlight":[1]},"category_axis":{"label_position":"low"}});
    let document = add(&new_deck(None), json!([with(single("column"), "options", given.clone())]));
    assert_eq!(first(&document)["options"]["style"], given["style"]);
    // A size alone says nothing about the rest, which the look still fills.
    let bars = add(&new_deck(None), json!([with(single("bar"), "options", json!({"style":{"text_size":20}}))]));
    assert_eq!((&first(&bars)["options"]["category_axis"]["reverse"], &style(first(&bars))["text_size"]), (&json!(true), &json!(20.0)));
    let update = |document: &Value, options: Value| apply(document, json!([{"op":"update_chart","slide_id":"slide-1","id":"chart","options":options}]));
    let changed = update(&document, json!({"style":{"text_size":18}}));
    assert_eq!(*style(first(&changed)), json!({"text_size":18.0,"text_color":"@accent3","gridlines":false,"series_title":false,"highlight":[1]}));
    let cleared = update(&changed, json!({"style":{"highlight":[]}}));
    assert!(style(first(&cleared))["highlight"].is_null());

    // A chart that has no style, like every chart of an older document, stays as it is until a call sets one.
    let deck = json!({"version":1,"title":"Older","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Older","background":"FFFFFF","notes":"","elements":[with(plain("column"), "id", json!("chart"))]}]});
    let older = execute_request(json!({"op":"new_document","id":"older","deck":deck})).unwrap();
    let edited = update(&older, json!({"legend":"bottom"}));
    assert!(style(first(&edited)).is_null());
    let entries = json!([series("Actual", json!([1, 2, 3, 4])), series("Plan", json!([4, 3, 2, 1]))]);
    let edited = apply(&edited, json!([{"op":"update_chart","slide_id":"slide-1","id":"chart","series":entries}]));
    assert!(style(first(&edited)).is_null());
    assert_eq!([&first(&edited)["series"][0]["color"], &first(&edited)["series"][1]["color"]], ["087F73", "@accent2"], "a series without a color keeps the one at its place");
    let styled = update(&edited, json!({"style":{}}));
    assert_eq!(style(first(&styled))["text_size"], 16.0, "a call can give an older chart the look");
}

#[test]
fn a_series_without_a_color_takes_an_accent_that_no_other_series_has() {
    let mut element = chart("column"); element["series"] = json!([series("One", json!([1, 2, 3, 4])), {"name":"Two","values":[1,2,3,4],"color":"@accent1"}, series("Three", json!([1, 2, 3, 4])), {"name":"Four","values":[1,2,3,4],"color":"416CA5"}, series("Five", json!([1, 2, 3, 4]))]);
    let document = add(&new_deck(None), json!([element]));
    let colors: Vec<_> = first(&document)["series"].as_array().unwrap().iter().map(|entry| entry["color"].as_str().unwrap()).collect();
    // 416CA5 is what the third accent looks like in this theme.
    assert_eq!(colors, ["@accent2", "@accent1", "@accent4", "416CA5", "@accent5"]);
}

#[test]
fn two_marks_of_a_chart_do_not_get_accents_that_look_the_same() {
    // The fifth accent of this palette is the first one a shade darker.
    let blank = new_deck(Some("luxury")); let of = |document: &Value| first(document)["series"].as_array().unwrap().iter().map(|entry| entry["color"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let lines = |count: usize| json!({"type":"chart","id":"chart","x":80,"y":140,"width":800,"height":420,"kind":"line","categories":["A","B"],"series":(1..=count).map(|index| series(&format!("Series {index}"), json!([index, index + 1]))).collect::<Vec<_>>()});
    assert_eq!(of(&add(&blank, json!([lines(5)]))), ["@accent1", "@accent2", "@accent3", "@accent4", "@accent6"]);
    assert_eq!(of(&add(&blank, json!([lines(6)])))[5], "@accent5", "with six series there is no other one left");
    let pie = json!({"type":"chart","id":"chart","x":80,"y":140,"width":800,"height":420,"kind":"pie","categories":["A","B","C","D","E"],"series":[series("Share", json!([30, 25, 20, 15, 10]))]});
    let xml = chart_xml(&add(&blank, json!([pie]))); let document = roxmltree::Document::parse(&xml).unwrap();
    let slices: Vec<_> = document.descendants().filter(|node| node.has_tag_name((C, "dPt"))).map(|point| point.descendants().find(|node| node.tag_name().name() == "schemeClr").and_then(|node| node.attribute("val")).unwrap().to_owned()).collect();
    assert_eq!(slices, ["accent1", "accent2", "accent3", "accent4", "accent6"], "the last slice lies beside the first");
    let ring = json!({"type":"chart","id":"chart","x":80,"y":140,"width":800,"height":420,"kind":"doughnut","categories":["A","B","C","D","E","F","G"],"series":[series("Share", json!([28, 20, 16, 12, 10, 8, 6]))]});
    let document = add(&blank, json!([ring])); let xml = chart_xml(&document);
    for shade in ["<a:schemeClr val=\"accent5\"><a:lumMod val=\"75000\"/></a:schemeClr>", "<a:schemeClr val=\"accent1\"><a:lumMod val=\"50000\"/></a:schemeClr>"] { assert!(xml.contains(shade), "{shade}: the sixth and the seventh slice are darker"); }
    assert_eq!(first(&reopen(&export(&document)))["options"], first(&document)["options"]);
}

#[test]
fn raw_data_may_leave_out_a_color_too_and_gets_nothing_else() {
    let chosen = |document: &Value| (first(document)["series"].as_array().unwrap().iter().map(|entry| entry["color"].as_str().unwrap().to_owned()).collect::<Vec<_>>(), style(first(document)).is_null());
    let deck = json!({"version":1,"title":"Raw","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Raw","background":"FFFFFF","notes":"","elements":[{"type":"group","id":"group","x":0,"y":0,"width":1280,"height":720,"view_width":1280,"view_height":720,"children":[chart("column")]}]}]});
    let expected = (vec!["@accent1".to_owned(), "@accent2".to_owned()], true);
    let document = execute_request(json!({"op":"new_document","id":"raw","deck":deck})).unwrap();
    assert_eq!(chosen(&document), expected, "a new document fills the colors in and keeps the plain look");
    let checked = execute_request(json!({"op":"validate","deck":deck})).unwrap();
    assert_eq!(all_charts(&checked["deck"])[0]["series"][1]["color"], "@accent2");
    assert!(execute_request(json!({"op":"export","deck":deck})).is_ok() && execute_request(json!({"op":"measure_layout","deck":deck})).is_ok());
    let blank = new_deck(None);
    let moved = execute_request(json!({"op":"transaction","document":blank,"transaction":{"expected_revision":blank["revision"],"expected_hash":blank["hash"],"operations":[{"op":"add","path":"/deck/slides/0/elements/-","value":chart("bar")}]}})).unwrap();
    assert_eq!(chosen(&moved["document"]), expected);
    let undone = execute_request(json!({"op":"undo_transaction","document":moved["document"],"expected_revision":moved["document"]["revision"],"receipt":moved["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], blank["hash"]);
    let shown = preview(&chart("line"), Value::Null)["svg"].as_str().unwrap().to_uppercase();
    assert!(shown.contains("#087F73") && shown.contains("#CF5847"), "the preview shows the first two accents");
}

#[test]
fn raw_data_with_a_look_gets_readable_labels_and_a_chart_without_data_is_refused() {
    let look = |kind: &str, series: Value| json!({"type":"chart","id":"chart","x":80,"y":140,"width":800,"height":420,"kind":kind,"categories":["A","B"],"series":series,"options":{"style":{"text_size":16},"data_labels":{"show_value":true}}});
    let deck = |chart: Value| json!({"version":1,"title":"Raw","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Raw","background":"FFFFFF","notes":"","elements":[chart]}]});
    let stack = look("stacked_column", json!([{"name":"Pale","values":[4.3, 6],"color":"FFF2CC"},{"name":"Dark","values":[5.7, 3],"color":"1F4E79"}]));
    let document = execute_request(json!({"op":"new_document","id":"raw","deck":deck(stack.clone())})).unwrap();
    assert_eq!(style(first(&document))["label_colors"], json!(["@dk1", "@lt1"]));
    assert_eq!(all_charts(&execute_request(json!({"op":"validate","deck":deck(stack.clone())})).unwrap()["deck"])[0]["options"]["style"]["label_colors"], json!(["@dk1", "@lt1"]));
    let ink = |svg: &str, label: &str| { let document = roxmltree::Document::parse(svg).unwrap(); let node = document.descendants().find(|node| node.is_element() && node.children().any(|child| child.has_tag_name(("http://www.w3.org/2000/svg", "title")) && child.text() == Some(label))).unwrap(); node.descendants().find_map(|node| ["fill", "stroke"].into_iter().filter_map(|name| node.attribute(name)).find(|color| color.starts_with('#')).map(str::to_uppercase)).unwrap() };
    let picture = preview(&stack, Value::Null); let svg = picture["svg"].as_str().unwrap();
    assert_eq!((ink(svg, "4.3").as_str(), ink(svg, "5.7").as_str()), ("#202525", "#FFFFFF"), "the preview of raw data chooses the same inks");
    let blank = new_deck(None);
    for kind in KINDS.into_iter().chain(EXTENDED) {
        let empty = look(kind, json!([]));
        let refused = |answer: Result<Value, aislide_core::Error>, route: &str| { let error = answer.expect_err(route).to_string(); assert!(!error.is_empty(), "{kind} {route}"); };
        refused(execute_request(json!({"op":"new_document","id":"raw","deck":deck(empty.clone())})), "new_document");
        refused(execute_request(json!({"op":"render_element_preview","element":empty.clone()})), "preview");
        refused(execute_request(json!({"op":"transaction","document":blank,"transaction":{"expected_revision":blank["revision"],"expected_hash":blank["hash"],"operations":[{"op":"add","path":"/deck/slides/0/elements/-","value":empty.clone()}]}})), "transaction");
        assert!(attempt(&blank, json!([{"op":"add_elements","slide_id":"slide-1","elements":[empty]}])).is_err(), "{kind} add_elements");
    }
    // The gaps between slices are dark behind light text, also when that is no color of the theme.
    let mut ring = look("doughnut", json!([{"name":"Share","values":[4, 6]}])); ring["options"]["style"]["text_color"] = json!("DDE6E4");
    assert!(chart_xml(&execute_request(json!({"op":"new_document","id":"raw","deck":deck(ring)})).unwrap()).contains("<a:ln w=\"19050\"><a:solidFill><a:schemeClr val=\"dk1\"/>"));
}

#[test]
fn horizontal_bars_read_from_the_top() {
    let document = add(&new_deck(None), json!([single("bar")]));
    assert_eq!(first(&document)["options"]["category_axis"]["reverse"], true);
    let xml = chart_xml(&document); let parsed = roxmltree::Document::parse(&xml).unwrap();
    assert_eq!(parsed.descendants().find(|node| node.has_tag_name((C, "catAx"))).unwrap().descendants().find(|node| node.has_tag_name((C, "orientation"))).unwrap().attribute("val"), Some("maxMin"));
}

/// Bars are read from the top unless their author says that they are not, in a new chart as in an edit.
#[test]
fn whoever_wants_the_first_bar_at_the_bottom_gets_it() {
    let up = json!({"category_axis":{"reverse":false}});
    let order = |document: &Value| {
        let xml = chart_xml(document); let parsed = roxmltree::Document::parse(&xml).unwrap();
        parsed.descendants().find(|node| node.has_tag_name((C, "catAx"))).unwrap().descendants().find(|node| node.has_tag_name((C, "orientation"))).unwrap().attribute("val").unwrap().to_owned()
    };
    for kind in ["bar", "stacked_bar", "percent_stacked_bar"] {
        let (bars, turned) = (add(&new_deck(None), json!([chart(kind)])), add(&new_deck(None), json!([with(chart(kind), "options", up.clone())])));
        assert_eq!((order(&bars).as_str(), order(&turned).as_str()), ("maxMin", "minMax"), "{kind}");
        assert_eq!(first(&turned)["options"]["category_axis"], json!({"reverse":false}), "{kind}");
        assert_eq!(order(&edit(&turned, json!({"options":{"legend":"top"}}))), "minMax", "{kind}: another edit");
        let columns = add(&new_deck(None), json!([chart("column")]));
        for (document, fields, expected) in [
            (&bars, json!({"options":up}), "minMax"), (&bars, json!({"options":up,"replace_options":true}), "minMax"), (&bars, json!({"options":{"legend":"top"},"replace_options":true}), "maxMin"),
            (&turned, json!({"options":{"category_axis":{"reverse":true}}}), "maxMin"), (&columns, json!({"kind":kind,"options":up}), "minMax"), (&columns, json!({"kind":kind,"options":up,"replace_options":true}), "minMax"),
            (&columns, json!({"kind":kind}), "maxMin"),
        ] {
            assert_eq!(order(&edit(document, fields.clone())), expected, "{kind}: {fields}");
        }
    }
}

/// What a caller reads and gives back is the same chart: the look would turn bars that say nothing about their order.
#[test]
fn bars_that_were_read_and_put_in_again_keep_their_order() {
    let said = |chart: &Value| chart["options"]["category_axis"].clone();
    let bottom = json!({"reverse":false});
    for kind in ["bar", "stacked_bar", "percent_stacked_bar", "bar3d"] {
        let made = add(&new_deck(None), json!([with(chart(kind), "options", json!({"category_axis":bottom}))]));
        // Raw data say what the file has, which begins at the bottom unless they turn the axis.
        let raw = with(chart(kind), "series", json!([{"name":"Actual","values":[12, 24, 18, 30],"color":"2F6DB5"}]));
        let deck = json!({"version":1,"title":"Raw","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Raw","background":"FFFFFF","notes":"","elements":[raw]}]});
        let written = execute_request(json!({"op":"new_document","id":"raw","deck":deck})).unwrap();
        for (route, document) in [("made", made.clone()), ("opened", reopen(&export(&made))), ("raw", written.clone()), ("raw and opened", reopen(&export(&written)))] {
            assert_eq!(said(first(&document)), bottom, "{kind}, {route}");
            let again = add(&document, json!([with(first(&document).clone(), "id", json!("again"))]));
            let charts = all_charts(&again["deck"]["slides"][0]["elements"]);
            assert_eq!([said(charts[0]), said(charts[1])], [bottom.clone(), bottom.clone()], "{kind}, {route}, put in again");
            assert_eq!(chart_xml(&again).matches("maxMin").count(), 0, "{kind}, {route}");
        }
        // Columns stand in the usual order without a word about it.
        let columns = edit(&made, json!({"kind":"column"}));
        assert_eq!(said(first(&columns)), Value::Null, "{kind} as columns");
    }
    let columns = add(&new_deck(None), json!([with(chart("column"), "options", json!({"category_axis":bottom,"primary_axis":bottom,"legend":"top"}))]));
    let options = &first(&columns)["options"];
    assert_eq!([&options["category_axis"], &options["primary_axis"], &options["legend"]], [&Value::Null, &Value::Null, &json!("top")]);
}

/// A document of an earlier version leaves out that its bars begin at the bottom. It is the same document: its hash holds, and so do its edits and their receipts.
#[test]
fn a_document_that_leaves_the_order_of_its_bars_out_is_the_same_document() {
    let document = add(&new_deck(None), json!([with(chart("bar"), "options", json!({"category_axis":{"reverse":false}})), words()]));
    let mut older = document.clone();
    older["deck"]["slides"][0]["elements"][0]["options"].as_object_mut().unwrap().remove("category_axis").unwrap();
    let request = |document: &Value| {
        let edit = json!([{"op":"set_text_style","slide_id":"slide-1","ids":["words"],"style":{"bold":true}}]);
        execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":edit})).unwrap()
    };
    let (now, before) = (request(&document), request(&older));
    assert_eq!(before, now);
    assert_eq!(first(&before["document"])["options"]["category_axis"], json!({"reverse":false}));
    let undone = execute_request(json!({"op":"undo_transaction","document":before["document"],"expected_revision":before["document"]["revision"],"receipt":before["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], older["hash"]);
    // To say it is no change of such a chart.
    let same = execute_request(json!({"op":"apply_operations","document":older,"expected_revision":older["revision"],"expected_hash":older["hash"],"operations":[{"op":"update_chart","slide_id":"slide-1","id":"chart","options":{"category_axis":{"reverse":false}}}]})).unwrap();
    assert_eq!((&same["document"]["hash"], &same["document"]["revision"]), (&older["hash"], &older["revision"]));
}

#[test]
fn the_text_follows_the_deck_and_shrinks_only_in_small_frames() {
    for (preset, width, height, expected) in [(None, 1152, 480, 16.0), (None, 1152, 160, 11.0), (None, 400, 300, 14.0), (None, 379, 258, 13.0), (None, 300, 200, 11.0), (Some("luxury"), 1152, 480, f64::NAN)] {
        let document = new_deck(preset);
        let caption = execute_request(json!({"op":"design_tokens","deck":document["deck"]})).unwrap()["type_scale"]["caption"].as_f64().unwrap();
        let document = add(&document, json!([with(with(chart("column"), "width", json!(width)), "height", json!(height))]));
        assert_eq!(style(first(&document))["text_size"].as_f64().unwrap(), if expected.is_nan() { caption } else { expected }, "{preset:?} {width} x {height}");
    }
}

#[test]
fn a_chart_on_a_dark_page_or_card_uses_light_ink() {
    let dark = apply(&new_deck(None), json!([{"op":"set_slide_background","slide_id":"slide-1","color":"202525"}]));
    let document = add(&dark, json!([chart("column")]));
    assert_eq!(style(first(&document))["text_color"], "@lt2");
    let xml = chart_xml(&document); let parsed = roxmltree::Document::parse(&xml).unwrap();
    let whole = parsed.root_element().children().find(|node| node.has_tag_name((C, "txPr"))).unwrap();
    assert_eq!(whole.descendants().find(|node| node.has_tag_name((A, "schemeClr"))).unwrap().attribute("val"), Some("lt2"));
    // A dark card under the chart counts like a dark page; one beside it does not.
    let card = |x: u32| json!({"type":"rect","id":"card","x":x,"y":120,"width":1180,"height":520,"fill":"@dk1"});
    assert_eq!(style(first(&add(&new_deck(None), json!([card(50), chart("column")]))))["text_color"], "@lt2");
    assert!(style(first(&add(&new_deck(None), json!([card(90), chart("column")]))))["text_color"].is_null());
}

#[test]
fn labels_on_filled_parts_follow_the_theme_of_the_deck() {
    let options = json!({"data_labels":{"show_value":true}});
    let document = add(&new_deck(None), json!([with(chart("stacked_column"), "options", options)]));
    assert_eq!(style(first(&document))["label_colors"], json!(["@lt1", "@lt1"]), "white reads better than ink on both colors");
    let repainted = repaint(&document, "FFE08A", "5B2333");
    assert_eq!(style(first(&repainted))["label_colors"], json!(["@dk1", "@lt1"]));
}

#[test]
fn a_value_that_hangs_below_its_bar_keeps_clear_of_the_name_under_it() {
    let labels = json!({"data_labels":{"show_value":true}});
    for (numbers, options, distance) in [(json!([4, -3, 2, 1]), labels.clone(), "200"), (json!([4, -3, 2, 1]), json!({}), "100"), (json!([4, 3, 2, 1]), labels, "100")] {
        let mut element = with(single("column"), "options", options); element["series"][0]["values"] = numbers;
        let package = export(&add(&new_deck(None), json!([element])));
        assert_eq!(values(&roxmltree::Document::parse(package.text("ppt/charts/chart1.xml").unwrap()).unwrap(), "lblOffset"), [distance]);
        let edited = attempt(&reopen(&package), json!([{"op":"update_chart","slide_id":"slide-1","id":"chart","series":[series("Actual", json!([4, 3, -2, 1]))]}]));
        assert!(edited.is_ok(), "the file is known to be the core's own: {edited:?}");
    }
    // The first name of an area stands below the corner of the plot, close to the lowest number of the axis.
    for (options, distance) in [(json!({}), "200"), (json!({"primary_axis":{"label_position":"hidden"}}), "100")] {
        let xml = chart_xml(&add(&new_deck(None), json!([with(single("area"), "options", options)])));
        assert_eq!(values(&roxmltree::Document::parse(&xml).unwrap(), "lblOffset"), [distance]);
    }
}

#[test]
fn the_numbers_of_an_axis_fit_what_it_spans() {
    let axis = |kind: &str, entries: Value| {
        let mut chart = with(chart(kind), "categories", json!(["A", "B"])); chart["series"] = entries;
        let xml = chart_xml(&add(&new_deck(None), json!([chart]))); let xml = roxmltree::Document::parse(&xml).unwrap();
        let axis = xml.descendants().find(|node| node.has_tag_name((C, "valAx"))).unwrap();
        axis.children().find(|node| node.has_tag_name((C, "numFmt"))).unwrap().attribute("formatCode").unwrap().to_owned()
    };
    let close = json!([series("Share", json!([0.91, 0.95]))]);
    assert_eq!(axis("column", close.clone()), "0.0", "bars start at zero, and steps of a tenth need one decimal");
    assert_eq!(axis("line", close), "0.000", "the axis of a line may span a few hundredths");
    let two = |first: f64, second: f64| json!([series("One", json!([first, first / 2.0])), series("Two", json!([second, second / 2.0]))]);
    assert_eq!([axis("column", two(600.0, 700.0)), axis("stacked_column", two(600.0, 700.0))], ["General", "#,##0"], "a stack reaches as far as its parts together");
    assert!(!axis("bar", two(6e6, 7e6)).contains('M') && axis("stacked_bar", two(6e6, 7e6)).contains('M'));
}

#[test]
fn the_preview_fits_its_labels_or_says_which_it_left_out() {
    let theme = json!(null);
    let document = add(&new_deck(None), json!([single("column")]));
    let shown = preview(first(&document), theme.clone());
    assert!(shown["svg"].as_str().unwrap().contains("<path"));
    assert_eq!(codes(&shown).iter().filter(|code| **code == "CHART_PREVIEW").count(), 1);
    assert!(!codes(&shown).contains(&"CHART_LABEL_LAYOUT"), "{:?}", codes(&shown));
    // Thirty-two long names under narrow columns cannot all be read.
    let names: Vec<_> = (0..32).map(|index| format!("Extraordinarily long department name {index}")).collect();
    let crowded = json!({"type":"chart","id":"chart","x":0,"y":0,"width":600,"height":300,"kind":"column","categories":names,"series":[{"name":"Actual","values":(1..=32).collect::<Vec<_>>()}]});
    let document = add(&new_deck(None), json!([crowded]));
    let shown = preview(first(&document), theme);
    assert!(codes(&shown).contains(&"CHART_LABEL_LAYOUT"), "{:?}", codes(&shown));
}

/// The points of the paths of a preview for which `which` holds.
fn lines(preview: &Value, which: impl Fn(roxmltree::Node<'_, '_>) -> bool) -> Vec<Vec<[f64; 2]>> {
    let document = roxmltree::Document::parse(preview["svg"].as_str().unwrap()).unwrap();
    document.descendants().filter(|node| node.tag_name().name() == "path" && which(*node)).map(|node| {
        let numbers: Vec<f64> = node.attribute("d").unwrap().split(|character: char| character.is_ascii_alphabetic() || character == ' ').filter_map(|part| part.parse().ok()).collect();
        numbers.chunks_exact(2).map(|pair| [pair[0], pair[1]]).collect()
    }).collect()
}

#[test]
fn a_trend_line_stays_in_the_plot_and_meets_its_marks() {
    let names = ["Q1", "Q2", "Q3", "Q4", "Q5"];
    let make = |kind: &str, trend: Value| {
        let mut element = with(single(kind), "categories", json!(names));
        element["series"][0]["values"] = json!([10, 20, 30, 40, 50]); element["series"][0]["trendline"] = json!({"kind":"linear"});
        element["series"][0]["trendline"].as_object_mut().unwrap().extend(trend.as_object().unwrap().clone());
        element["width"] = json!(604); element["height"] = json!(330); element
    };
    for kind in ["column", "bar", "line", "area"] { for reverse in [false, true] { for trend in [json!({}), json!({"forward":2,"backward":1}), json!({"forward":0.5}), json!({"forward":40})] {
        let element = with(make(kind, trend.clone()), "options", json!({"category_axis":{"reverse":reverse}}));
        let shown = preview(first(&add(&new_deck(None), json!([element]))), Value::Null); let place = format!("{kind} {trend} reverse {reverse}");
        let dashed = lines(&shown, |node| node.attribute("stroke-dasharray").is_some()); assert_eq!(dashed.len(), 1, "{place}");
        assert!(dashed[0].iter().all(|[x, y]| (0.0..=604.0).contains(x) && (0.0..=330.0).contains(y)), "{place}: {:?} to {:?}", dashed[0].first(), dashed[0].last());
        let written = texts(&shown);
        if trend["forward"] != 40 { assert!(names.iter().all(|name| written.iter().any(|text| text == name)), "{place}: {written:?}"); }
        // The line goes through the values, which lie on it.
        if kind == "area" || kind == "line" {
            let marks = lines(&shown, |node| node.attribute("stroke-dasharray").is_none() && node.attribute("stroke-width") == Some(if kind == "area" { "2" } else { "3" }));
            for [x, y] in &marks[0][..5] { assert!(dashed[0].windows(2).any(|pair| { let share = (x - pair[0][0]) / (pair[1][0] - pair[0][0]); (-1e-6..=1.0 + 1e-6).contains(&share) && (pair[0][1] + share * (pair[1][1] - pair[0][1]) - y).abs() < 0.6 }), "{place}: {x} {y}"); }
        }
    } } }
    // Whole categories without a name make the room for it: two and a half of seven and a half lie behind the last bar here.
    let bars = |trend: Value| lines(&preview(first(&add(&new_deck(None), json!([make("column", trend)]))), Value::Null), |node| node.attribute("fill").is_some_and(|fill| fill != "none") && node.attribute("stroke").is_none() && node.attribute("d").is_some_and(|path| path.contains('H') && path.contains('V')));
    let distance = |bars: &[Vec<[f64; 2]>]| bars[1][0][0] - bars[0][0][0];
    let share = distance(&bars(json!({"forward":2}))) / distance(&bars(json!({})));
    assert!((share - 5.0 / 7.0).abs() < 0.01, "{share}");
}

#[test]
fn a_bubble_chart_on_a_logarithmic_axis_shows_the_powers_around_its_values() {
    let make = |options: Value| { let mut element = with(with(single("bubble"), "categories", json!(["1", "10", "100", "1000"])), "options", options); element["series"][0]["values"] = json!([1, 10, 100, 1000]); element };
    for options in [json!({"primary_axis":{"log_base":10}}), json!({"category_axis":{"log_base":10}}), json!({"primary_axis":{"log_base":10},"category_axis":{"log_base":10}})] {
        let shown = texts(&preview(first(&add(&new_deck(None), json!([make(options.clone())]))), Value::Null));
        assert!(shown.len() < 20 && ["1", "10", "100"].iter().all(|power| shown.iter().any(|text| text == power)), "{options}: {shown:?}");
        assert!(!shown.iter().any(|text| text.contains("e-") || text.contains("E-")), "{options}: {shown:?}");
    }
    // The axis ends at the largest value, and half of its bubble lies beyond it, but never beside the chart.
    for options in [json!({}), json!({"primary_axis":{"log_base":10}}), json!({"category_axis":{"log_base":10}}), json!({"primary_axis":{"log_base":10},"category_axis":{"log_base":10}}), json!({"primary_axis":{"min":0,"max":1000},"category_axis":{"min":1,"max":1000}})] {
        for (width, height) in [(604.0, 330.0), (330.0, 604.0), (1152.0, 300.0)] {
            let mut element = make(options.clone()); for (key, value) in [("x", 20.0), ("y", 20.0), ("width", width), ("height", height)] { element[key] = json!(value); } element["series"][0]["bubble_sizes"] = json!([4, 1, 2, 4]);
            let shown = preview(first(&add(&new_deck(None), json!([element]))), Value::Null);
            // A bubble is a path of two arcs: its leftmost point and its radius.
            let bubbles: Vec<[f64; 3]> = lines(&shown, |node| node.attribute("d").is_some_and(|path| path.contains('a'))).iter().map(|path| [path[0][0] + path[1][0], path[0][1], path[1][0]]).collect();
            assert!(bubbles.len() >= 2, "{options} {width} x {height}: {bubbles:?}");
            for [x, y, radius] in bubbles { assert!(x - radius >= -0.5 && x + radius <= width + 0.5 && y - radius >= -0.5 && y + radius <= height + 0.5, "{options} {width} x {height}: {x} {y} {radius}"); }
        }
    }
}

#[test]
fn a_format_that_the_preview_does_not_know_leaves_the_numbers_as_they_are() {
    let make = |code: &str| { let mut element = with(with(single("column"), "categories", json!(["2024", "2025"])), "options", json!({"data_labels":{"show_value":true,"number_format":code},"primary_axis":{"number_format":code}})); element["series"][0]["values"] = json!([12_300_000, 24_500_000]); element };
    for (code, known, label) in [("$#,##0.0,,\"M\"", false, "24500000"), ("[$¥-411]#,##0,", false, "24500000"), ("#,##0.0,,\"M\"", true, "24.5M")] {
        let shown = preview(first(&add(&new_deck(None), json!([make(code)]))), Value::Null); let written = texts(&shown);
        assert!(written.iter().any(|text| text == label), "{code}: {written:?}");
        let told: Vec<_> = shown["warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "CHART_PRESENTATION").map(|warning| warning["message"].as_str().unwrap()).collect();
        assert_eq!(told.is_empty(), known, "{code}: {told:?}");
        assert!(told.iter().all(|message| message.contains("does not know")), "{code}: {told:?}");
    }
}

#[test]
fn the_numbers_of_a_level_axis_have_room_and_a_point_beyond_its_limits_has_no_label() {
    let make = |categories: Value, options: Value| { let mut element = with(with(single("scatter"), "categories", categories), "options", options); element["series"][0]["values"] = json!([10, 20, 30, 25]); element["width"] = json!(604); element["height"] = json!(330); element };
    let shown = |element: Value| texts(&preview(first(&add(&new_deck(None), json!([element]))), Value::Null));
    let large = shown(make(json!(["150000000", "220000000", "310000000", "420000000"]), json!({})));
    let numbers = large.iter().filter(|text| text.contains("00000")).count();
    assert!((2..=6).contains(&numbers), "{large:?}");
    // The author can choose steps that are too close for their numbers. Then some of these stay away.
    let close = shown(make(json!(["150000000", "220000000", "310000000", "420000000"]), json!({"category_axis":{"min":0,"max":500_000_000,"major_unit":10_000_000}})));
    let numbers = close.iter().filter(|text| text.contains("000000")).count();
    assert!((2..=8).contains(&numbers), "{close:?}");
    let limited = shown(make(json!(["1", "2", "3", "12"]), json!({"category_axis":{"min":0,"max":8},"primary_axis":{"min":0,"max":100,"major_unit":50},"data_labels":{"show_value":true}})));
    assert!(["10", "20", "30"].iter().all(|label| limited.iter().any(|text| text == label)) && !limited.iter().any(|text| text == "25"), "{limited:?}");
}

#[test]
fn every_kind_draws_through_the_one_renderer() {
    for kind in KINDS {
        let document = add(&new_deck(None), json!([chart(kind)]));
        let shown = preview(first(&document), json!(null));
        assert!(codes(&shown).contains(&"CHART_PREVIEW"), "{kind}");
        assert_eq!(codes(&shown).contains(&"CHART_3D_PROJECTED"), kind.ends_with("3d"), "{kind}");
        let svg = roxmltree::Document::parse(shown["svg"].as_str().unwrap()).unwrap();
        assert!(!svg.descendants().any(|node| node.tag_name().name() == "text"), "{kind}: glyphs are outlines, so the page looks the same everywhere");
        assert!(svg.descendants().filter(|node| node.tag_name().name() == "path").count() > 6, "{kind}");
    }
    for kind in EXTENDED {
        let shown = preview(&example(kind), json!(null));
        assert!(codes(&shown).contains(&"CHART_PREVIEW") && !codes(&shown).contains(&"CHART_LABEL_LAYOUT"), "{kind}: every label has its room: {:?}", codes(&shown));
        let svg = roxmltree::Document::parse(shown["svg"].as_str().unwrap()).unwrap();
        let fills: std::collections::BTreeSet<_> = svg.descendants().filter(|node| node.tag_name().name() == "path").filter_map(|node| node.attribute("fill")).collect();
        let theme = aislide_core::design::Theme::default(); let used = (1..=6).filter(|index| fills.contains(format!("#{}", theme.colors[&format!("accent{index}")]).as_str())).count();
        assert_eq!(used, match kind { "waterfall" | "treemap" | "sunburst" => 2, _ => 1 }, "{kind}: {fills:?}");
    }
}

#[test]
fn small_text_in_a_chart_is_reported_like_any_other_small_text() {
    let document = add(&new_deck(None), json!([with(with(single("column"), "width", json!(300)), "height", json!(200))]));
    let report = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
    let findings = report["findings"].as_array().unwrap();
    let small = findings.iter().find(|finding| finding["code"] == "SMALL_TEXT").unwrap_or_else(|| panic!("{findings:?}"));
    assert!(small["message"].as_str().unwrap().contains("chart"), "{small}");
    let large = execute_request(json!({"op":"preflight_presentation","document":add(&new_deck(None), json!([single("column")]))})).unwrap();
    assert!(!large["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "SMALL_TEXT"), "{large}");
}

#[test]
fn a_new_chart_gets_the_look_on_every_route() {
    let bare = |kind: &str| json!({"kind":kind,"categories":["North","South","East"],"series":[series("Orders", json!([4, 9, 6]))]});
    let check = |route: &str, value: &Value, direct: bool| {
        let charts = all_charts(value); assert!(!charts.is_empty(), "{route}");
        for chart in charts {
            assert!(style(chart)["text_size"].as_f64().is_some_and(|size| size >= 11.0), "{route}: {}", chart["options"]);
            for entry in chart["series"].as_array().unwrap() { assert!(entry["color"].as_str().is_some_and(|color| !color.is_empty()), "{route}"); }
            if direct && chart["kind"] == "column" { assert_eq!((&chart["options"]["data_labels"]["show_value"], &chart["options"]["primary_axis"]["label_position"]), (&json!(true), &json!("hidden")), "{route}: the values stand on the bars in place of an axis"); }
        }
    };
    check("add_elements", &add(&new_deck(None), json!([single("column")]))["deck"], false);
    assert!(first(&add(&new_deck(None), json!([single("column")])))["options"]["data_labels"].is_null(), "add_elements leaves out what the author left out");
    check("create_object", &execute_request(json!({"op":"create_object","id":"chart","kind":"chart","preset":"column"})).unwrap(), false);
    let compose = |spec: Value| apply(&new_deck(None), json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":spec}]));
    check("compose_slide, pattern", &compose(json!({"title":"Orders by region","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"chart","chart":bare("column")}}}))["deck"], true);
    check("add_part", &apply(&new_deck(None), json!([{"op":"add_part","slide_id":"slide-1","id":"part","spec":{"version":1,"preset":"vertical-bar-graph/balanced","title":"Orders","data":{"kind":"chart","categories":["North","South"],"series":[series("Orders", json!([4, 9]))]}}}]))["deck"], true);
    for options in [json!({}), json!({"design_preset":"trust"})] {
        let report = json!({"title":"Synthetic report","subtitle":"","period":"","source":"Synthetic inputs","sections":[{"title":"Orders by region","layout":"chart","chart":bare("column")}]});
        check("compile", &execute_request(json!({"op":"compile","report":report,"options":options})).unwrap()["deck"], true);
    }
    let source = execute_request(json!({"op":"ingest","input":{"format":"csv","name":"orders.csv","base64":STANDARD.encode(b"Region,Orders\nNorth,4\nSouth,9\nEast,6\n")}})).unwrap();
    let mapping = json!({"title":"Orders","period":"Synthetic","table_index":0,"category_column":0,"value_columns":[1],"row_start":0,"row_count":3,"chart_kind":"column"});
    check("data_report", &execute_request(json!({"op":"data_report","source":source,"mapping":mapping})).unwrap()["compiled"]["deck"], true);
}

#[test]
fn percentages_and_shares_stand_on_the_parts_when_the_product_makes_the_chart() {
    let compose = |chart: Value| { let document = apply(&new_deck(None), json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"Shares","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"chart","chart":chart}}}}])); first(&document).clone() };
    let pie = compose(json!({"kind":"pie","categories":["One","Two","Three"],"series":[series("Share", json!([50, 30, 20]))]}));
    assert_eq!((&pie["options"]["data_labels"]["show_percent"], &pie["options"]["data_labels"]["show_value"]), (&json!(true), &json!(false)));
    // The ring and its legend stay together: the frame is as wide as both need, in the middle of the slot.
    let (x, width) = (pie["x"].as_f64().unwrap(), pie["width"].as_f64().unwrap());
    assert!(width < 900.0 && (x + width / 2.0 - 640.0).abs() < 2.0, "{x} {width}");
    assert_eq!(style(&pie)["label_colors"].as_array().unwrap().len(), 3);
    let whole = compose(json!({"kind":"percent_stacked_column","categories":["2026","2027"],"series":[series("Yes", json!([60, 72])), series("No", json!([40, 28]))]}));
    assert_eq!(whole["options"]["data_labels"]["number_format"], "0\"%\"");
    // Values that do not add up to a hundred are not percentages, so nothing may say that they are.
    let parts = compose(json!({"kind":"percent_stacked_column","categories":["2026","2027"],"series":[series("Yes", json!([6, 7])), series("No", json!([4, 9]))]}));
    assert!(parts["options"]["data_labels"].is_null());
    // On bars that are narrower or lower than the numbers these would run over the edges, so the axis tells the shares. Whole numbers need less room.
    let months = |kind: &str, count: usize, first: f64| {
        let values = |share: f64| (0..count).map(|month| share + (month % 5) as f64 * if share < 50.0 { -1.0 } else { 1.0 }).collect::<Vec<_>>();
        let made = compose(json!({"kind":kind,"categories":(1..=count).map(|month| format!("{month}")).collect::<Vec<_>>(),"series":[series("Yes", json!(values(first))), series("No", json!(values(100.0 - first)))]}));
        let told = (made["options"]["data_labels"]["show_value"] == true, made["options"]["primary_axis"]["label_position"] == "hidden");
        let left_out = codes(&preview(&made, Value::Null)).contains(&"CHART_LABEL_LAYOUT");
        (told, left_out)
    };
    for (kind, few, many) in [("percent_stacked_column", 12, 32), ("percent_stacked_bar", 8, 24)] {
        assert_eq!(months(kind, few, 62.0), ((true, true), false), "{kind}: {few}");
        assert_eq!(months(kind, many, 62.0), ((false, false), false), "{kind}: {many}");
    }
    assert_eq!((months("percent_stacked_column", 20, 62.0).0, months("percent_stacked_column", 20, 62.5).0), ((true, true), (false, false)));
}

#[test]
fn the_look_chooses_again_when_the_kind_or_the_data_of_a_chart_changes() {
    let compose = |chart: Value| apply(&new_deck(None), json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"Orders by region","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"chart","chart":chart}}}}]));
    let update = |document: &Value, fields: Value| { let mut operation = json!({"op":"update_chart","slide_id":"slide-1","id":first(document)["id"]}); for (name, value) in fields.as_object().unwrap() { operation[name] = value.clone(); } attempt(document, json!([operation])) };
    let state = |document: &Value| { let options = &first(document)["options"]; (options["data_labels"]["show_value"] == true, options["data_labels"]["show_percent"] == true, options["primary_axis"]["label_position"] == "hidden", options["category_axis"]["reverse"] == true) };
    let columns = compose(json!({"kind":"column","categories":["North","South","East"],"series":[series("Orders", json!([4, 9, 6]))]}));
    assert_eq!(state(&columns), (true, false, true, false), "values on the bars in place of an axis");
    // A pie has no axes and columns have no native percentages: what the look chose for one kind must not keep a chart from becoming another.
    let pie = update(&columns, json!({"kind":"pie"})).unwrap();
    assert_eq!(state(&pie), (false, true, false, false));
    let bars = update(&pie, json!({"kind":"bar"})).unwrap();
    assert_eq!(state(&bars), (true, false, true, true), "bars are read from the top");
    let line = update(&bars, json!({"kind":"line"})).unwrap();
    assert_eq!(state(&line), (false, false, false, false), "a line has its axis, and its points run from left to right");
    // What the call says comes over what the look chooses.
    let labelled = update(&bars, json!({"kind":"line","options":{"data_labels":{"show_value":true},"category_axis":{"reverse":true}}})).unwrap();
    assert_eq!(state(&labelled), (true, false, false, true));
    assert_eq!(state(&update(&labelled, json!({"kind":"area"})).unwrap()), (true, false, false, true), "settings of the author stay");
    assert_eq!(state(&update(&labelled, json!({"kind":"pie"})).unwrap()), (true, false, false, false), "but not where the new kind cannot have them");
    assert!(update(&labelled, json!({"kind":"pie","options":{"category_axis":{"reverse":true}}})).unwrap_err().contains("no axes"), "a call that asks for them is refused");
    let reset = update(&bars, json!({"options":{},"replace_options":true})).unwrap();
    assert_eq!((state(&reset), &style(first(&reset))["text_size"]), ((false, false, false, true), &style(first(&bars))["text_size"]));

    // More bars than their numbers have room for bring the axis back, and more names than have room beside a pie go below it.
    let regions = |count: usize| json!({"categories":(1..=count).map(|region| format!("Region {region}")).collect::<Vec<_>>(),"series":[series("Orders", json!((1..=count).map(|region| region * 7 % 11 + 2).collect::<Vec<_>>()))]});
    let many = update(&columns, regions(30)).unwrap();
    assert_eq!(state(&many), (false, false, false, false));
    assert_eq!(state(&update(&many, regions(5)).unwrap()), (false, false, false, false), "an axis stays, for nobody can tell whether somebody wanted it");
    assert_eq!(state(&update(&update(&columns, json!({"options":{"data_labels":{"show_value":true,"position":"inside_end"}}})).unwrap(), regions(30)).unwrap()), (true, false, true, false), "labels of the author stay");
    let legend = |document: &Value| first(document)["options"]["legend"].clone();
    let round = compose(json!({"kind":"pie","categories":["North","South","East"],"series":[series("Orders", json!([4, 9, 6]))]}));
    let slices = update(&round, regions(24)).unwrap();
    assert_eq!((state(&slices), legend(&round), legend(&slices)), ((false, false, false, false), Value::Null, json!("bottom")));
    // The frame of a pie is as wide as the pie with its names beside it. They stay there while they have room, also when the pie becomes a ring.
    for fields in [regions(5), json!({"kind":"doughnut"})] { assert_eq!(legend(&update(&round, fields.clone()).unwrap()), Value::Null, "{fields}"); }

    // Labels may call values percentages only while every category adds up to a hundred.
    let whole = compose(json!({"kind":"percent_stacked_bar","categories":["2026","2027"],"series":[series("Yes", json!([60, 72])), series("No", json!([40, 28]))]}));
    assert_eq!(first(&whole)["options"]["data_labels"]["number_format"], "0\"%\"");
    let finer = update(&whole, json!({"series":[series("Yes", json!([60.5, 72])), series("No", json!([39.5, 28]))]})).unwrap();
    assert_eq!(first(&finer)["options"]["data_labels"]["number_format"], "0.0\"%\"");
    let counts = update(&whole, json!({"series":[series("Yes", json!([6, 7])), series("No", json!([4, 9]))]})).unwrap();
    assert_eq!(state(&counts), (false, false, false, true));
    // The same holds for a raw edit of the document, and an undo gives back exactly what was there.
    let path = |document: &Value| { let elements = document["deck"]["slides"][0]["elements"].as_array().unwrap(); format!("/deck/slides/0/elements/{}", elements.iter().position(|element| element["type"] == "chart").unwrap()) };
    let raw = |document: &Value, field: &str, value: Value| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":format!("{}/{field}", path(document)),"value":value}]}})).unwrap();
    for (document, field, value, expected) in [(&whole, "series/0/values/0", json!(35.0), (false, false, false, true)), (&columns, "kind", json!("doughnut"), (false, true, false, false))] {
        let edited = raw(document, field, value);
        assert_eq!(state(&edited["document"]), expected, "{field}");
        let undone = execute_request(json!({"op":"undo_transaction","document":edited["document"],"expected_revision":edited["document"]["revision"],"receipt":edited["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"], document["hash"], "{field}");
    }
}

#[test]
fn columns_that_stand_closer_than_their_numbers_are_wide_keep_their_axis() {
    let (millions, thousands) = (json!([1234567, 1198450, 1305220, 1420980, 1388000, 1502340, 1611870, 1700450]), json!([1234, 1198, 1305, 1420, 1388, 1502, 1611, 1700]));
    let bare = |kind: &str, values: &Value| json!({"kind":"chart","chart":{"kind":kind,"categories":["Apr","May","Jun","Jul","Aug","Sep","Oct","Nov"],"series":[series("Orders", values.clone())]}});
    let compose = |pattern: &str, slots: Value| apply(&new_deck(None), json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"Orders by month","pattern":{"id":pattern},"slots":slots}}]));
    let half = |kind: &str, values: &Value| compose("split/1-1", json!({"left":bare(kind, values),"right":{"kind":"text","paragraphs":[{"runs":[{"text":"Words"}]}]}}));
    for (document, expected, case) in [
        (half("column", &millions), (false, false), "seven digits in half of a page"),
        (half("column", &thousands), (true, true), "four digits in half of a page"),
        (half("bar", &millions), (true, true), "numbers below one another"),
        (compose("focus/full", json!({"primary":bare("column", &millions)})), (true, true), "seven digits on the whole page"),
    ] {
        assert_eq!(labels_and_axis(first(&document)), expected, "{case}");
        let shown = preview(first(&document), json!(null)); assert!(!codes(&shown).contains(&"CHART_LABEL_LAYOUT"), "{case}: {:?}", codes(&shown));
    }
    // The look chooses again when the numbers grow.
    let small = half("column", &thousands); let id = first(&small)["id"].as_str().unwrap();
    let grown = update(&small, id, json!({"series":[series("Orders", millions)]})).unwrap();
    assert_eq!(labels_and_axis(first(&grown["document"])), (false, false));
}

#[test]
fn the_format_painter_carries_the_look_but_not_the_highlight() {
    let second = with(with(single("bar"), "id", json!("target")), "y", json!(400));
    let source = with(single("column"), "options", json!({"style":{"text_size":20,"text_color":"@accent3","highlight":[2]}}));
    let document = add(&new_deck(None), json!([with(source, "height", json!(240)), with(second, "height", json!(240))]));
    let copied = execute_request(json!({"op":"copy_format","document":document,"slide_id":"slide-1","id":"chart"})).unwrap();
    let painted = execute_request(json!({"op":"apply_format","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","ids":["target"],"style":copied})).unwrap();
    let target = all_charts(&painted["document"]["deck"])[1];
    assert_eq!((style(target)["text_size"].as_f64(), style(target)["text_color"].as_str(), style(target)["highlight"].is_null()), (Some(20.0), Some("@accent3"), true));
}

#[test]
fn a_chart_that_office_changed_keeps_its_file_and_its_label_colors() {
    let document = add(&new_deck(None), json!([with(chart("stacked_column"), "options", json!({"data_labels":{"show_value":true}}))]));
    let mut package = export(&document);
    let xml = package.text("ppt/charts/chart1.xml").unwrap().to_owned();
    let gap = xml.find("<c:gapWidth val=\"").unwrap() + "<c:gapWidth val=\"".len();
    let changed = format!("{}37{}", &xml[..gap], &xml[gap + xml[gap..].find('"').unwrap()..]);
    package.replace_part("ppt/charts/chart1.xml", changed.clone().into_bytes()).unwrap();
    let opened = reopen(&package);
    assert_eq!(style(first(&opened))["text_size"], 16.0, "the chart is still read");
    let entries = json!([series("Actual", json!([1, 2, 3, 4])), series("Plan", json!([4, 3, 2, 1]))]);
    let error = attempt(&opened, json!([{"op":"update_chart","slide_id":"slide-1","id":"chart","series":entries}])).unwrap_err();
    assert!(error.contains("custom native chart"), "{error}");
    // Another theme would choose other label colors. The chart cannot be written again, so it keeps its own and the theme still goes in.
    let repainted = repaint(&opened, "FFE08A", "5B2333");
    assert_eq!(style(first(&repainted))["label_colors"], json!(["@lt1", "@lt1"]));
    assert_eq!(chart_xml(&repainted), changed);
}

#[test]
fn a_resized_selection_takes_the_text_of_its_charts_along() {
    let document = add(&new_deck(None), json!([chart("column")]));
    let resized = execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","operation":{"op":"resize","ids":["chart"],"x":64,"y":140,"width":864,"height":360}})).unwrap()["transaction"]["document"].clone();
    assert_eq!((first(&resized)["width"].as_f64(), style(first(&resized))["text_size"].as_f64()), (Some(864.0), Some(12.0)), "the text of a selection is resized with it");
}

#[test]
fn a_resized_canvas_takes_the_text_of_its_charts_along() {
    let document = add(&new_deck(None), json!([chart("column"), words()]));
    for (document, grouped) in [(document.clone(), false), (group(&document, json!(["chart", "words"])), true)] {
        let resize = |width: u32, height: u32, mode: &str| execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":width,"height":height,"mode":mode})).unwrap()["document"].clone();
        for (width, height, beside, text) in [(640, 360, 10.0, 8.0), (960, 540, 15.0, 12.0), (2560, 1440, 40.0, 32.0), (3840, 2160, 60.0, 40.0)] {
            let resized = resize(width, height, "scale");
            let elements = &resized["deck"]["slides"][0]["elements"]; let elements = if grouped { &elements[0]["children"] } else { elements };
            let words = elements.as_array().unwrap().iter().find(|element| element["id"] == "words").unwrap();
            assert_eq!((words["font_size"].as_f64(), style(first(&resized))["text_size"].as_f64()), (Some(beside), Some(text)), "{width} x {height}, grouped {grouped}: like the text beside it, from 8 to 40 pixels");
        }
        assert_eq!(style(first(&resize(1920, 1080, "keep")))["text_size"], 16.0, "a canvas that only grows leaves the text alone");
    }
}

#[test]
fn a_label_never_reads_zero_for_a_value_that_is_not_and_the_preview_says_what_the_file_says() {
    let labelled = |numbers: &Value| { let mut element = with(with(single("column"), "categories", json!(["A", "B", "C"])), "options", json!({"data_labels":{"show_value":true}})); element["series"][0]["values"] = numbers.clone(); element };
    for (numbers, code, labels) in [
        (json!([12e6, 4e4, 0]), "#,##0.00,,\"M\";-#,##0.00,,\"M\";0", ["12.00M", "0.04M", "0"]),
        (json!([12e6, 4e3, -5e6]), "#,##0", ["12,000,000", "4,000", "-5,000,000"]),
        (json!([3e14, 1.2e14, 6e13]), "#,##0,,,,\"T\";-#,##0,,,,\"T\";0", ["300T", "120T", "60T"]),
        (json!([0.91, 0.5, 0.004]), "0.000", ["0.910", "0.500", "0.004"]),
        (json!([1.2e-7, 3e-8, 0]), "0.0E+00;-0.0E+00;0", ["1.2E-07", "3.0E-08", "0"]),
    ] {
        let document = add(&new_deck(None), json!([labelled(&numbers)])); let package = export(&document);
        assert_eq!(formats(&roxmltree::Document::parse(package.text("ppt/charts/chart1.xml").unwrap()).unwrap(), "dLbls"), [code], "{numbers}");
        let drawn = texts(&preview(first(&document), Value::Null));
        for label in labels { assert!(drawn.iter().any(|text| text == label), "{numbers}: {label} in {drawn:?}"); }
        assert_eq!(first(&reopen(&package))["options"], first(&document)["options"], "{numbers}: the format is the look's own, not one of the author");
        // The numbers along the axis all differ, and only its foot reads 0.
        let document = add(&new_deck(None), json!([with(labelled(&numbers), "options", json!({"style":{"series_title":false}}))]));
        let mut ticks = texts(&preview(first(&document), Value::Null)); ticks.retain(|text| !["A", "B", "C"].contains(&text.as_str()));
        let distinct: std::collections::BTreeSet<_> = ticks.iter().collect();
        let nothing = ticks.iter().filter(|text| !text.contains(['1', '2', '3', '4', '5', '6', '7', '8', '9'])).count();
        assert!(ticks.len() > 3 && distinct.len() == ticks.len() && nothing == 1, "{numbers}: {ticks:?}");
    }
    // Readers of Japanese have a word for a million and one for a million millions; what lies between them is counted in millions.
    for (numbers, code) in [(json!([250_000_000, 300_000, 80_000_000]), "#,##0.0,,\"百万\""), (json!([1.2e14, 3e14, 9e13]), "#,##0,,,,\"兆\""), (json!([9e11, 8e11, 7e11]), "#,##0,,\"百万\"")] {
        let document = add(&new_deck(None), json!([with(labelled(&numbers), "categories", json!(["第1期", "第2期", "第3期"]))]));
        assert_eq!(formats(&roxmltree::Document::parse(&chart_xml(&document)).unwrap(), "dLbls"), [format!("{code};-{code};0")], "{numbers}");
    }
}

#[test]
fn the_labels_on_each_axis_of_a_combined_chart_have_a_format_of_their_own() {
    let mut element = with(chart("combo"), "options", json!({"data_labels":{"show_value":true}}));
    element["series"][0]["values"] = json!([12e6, 24e6, 18e6, 30e6]); element["series"][1]["values"] = json!([0.12, 0.2, 0.15, 0.3]);
    let document = add(&new_deck(None), json!([element])); let package = export(&document);
    let xml = roxmltree::Document::parse(package.text("ppt/charts/chart1.xml").unwrap()).unwrap();
    assert_eq!(formats(&xml, "dLbls"), ["#,##0.0,,\"M\";-#,##0.0,,\"M\";0", "0.00"]);
    let drawn = texts(&preview(first(&document), Value::Null));
    for label in ["24.0M", "0.20"] { assert!(drawn.iter().any(|text| text == label), "{label} in {drawn:?}"); }
    let reopened = reopen(&package);
    assert_eq!(first(&reopened)["options"], first(&document)["options"]);
    assert!(update(&reopened, "chart", json!({"options":{"legend":"bottom"}})).is_ok(), "the file is known to be the core's own");
    // A format of the author holds for both.
    let document = add(&new_deck(None), json!([with(chart("combo"), "options", json!({"data_labels":{"show_value":true,"number_format":"0.0"}}))]));
    assert_eq!(first(&reopen(&export(&document)))["options"], first(&document)["options"]);
}

#[test]
fn a_pie_with_value_and_percentage_shows_both_as_the_file_writes_them() {
    let pie = |numbers: Value, labels: Value| { let mut pie = with(chart("pie"), "options", json!({"data_labels":labels})); pie["series"][0]["values"] = numbers; add(&new_deck(None), json!([pie])) };
    for (numbers, code, labels) in [(json!([1200, 2400, 1800, 3000]), "#,##0", ["1,200 14%", "2,400 29%"]), (json!([12e6, 24e6, 18e6, 30e6]), "#,##0.0,,\"M\";-#,##0.0,,\"M\";0", ["12.0M 14%", "24.0M 29%"])] {
        let document = pie(numbers, json!({"show_value":true,"show_percent":true}));
        assert_eq!(formats(&roxmltree::Document::parse(&chart_xml(&document)).unwrap(), "dLbls")[0], code);
        let drawn = texts(&preview(first(&document), Value::Null));
        for label in labels { assert!(drawn.iter().any(|text| text == label), "{label} in {drawn:?}"); }
    }
    // A thin slice says how thin it is, and an empty one says nothing.
    let document = pie(json!([600, 397, 3, 0]), json!({"show_percent":true}));
    let xml = chart_xml(&document); let xml = roxmltree::Document::parse(&xml).unwrap();
    assert_eq!(formats(&xml, "dLbls")[0], "0.0%");
    let index = |label: roxmltree::Node<'_, '_>| label.children().find(|node| node.has_tag_name((C, "idx"))).unwrap().attribute("val").unwrap().to_owned();
    let gone: Vec<_> = xml.descendants().filter(|node| node.has_tag_name((C, "dLbl")) && node.children().any(|node| node.has_tag_name((C, "delete")))).map(index).collect();
    assert_eq!(gone, ["3"]);
    let drawn = texts(&preview(first(&document), Value::Null));
    assert!(drawn.iter().any(|text| text == "0.3%") && !drawn.iter().any(|text| text == "0.0%" || text == "0%"), "{drawn:?}");
    assert_eq!(first(&reopen(&export(&document)))["options"], first(&document)["options"]);
}

#[test]
fn a_chart_that_was_changed_elsewhere_opens_without_the_part_of_its_look_that_no_longer_fits() {
    let highlighted = |kind: &str| with(single(kind), "options", json!({"style":{"highlight":[3]},"data_labels":{"show_value":true}}));
    let shorter = |xml: &str| xml.replace("<c:ptCount val=\"4\"/>", "<c:ptCount val=\"3\"/>").replace("<c:pt idx=\"3\"><c:v>Q4</c:v></c:pt>", "").replace("<c:pt idx=\"3\"><c:v>30</c:v></c:pt>", "").replace("$5", "$4");
    let stacked = |xml: &str| xml.replace("<c:grouping val=\"clustered\"/>", "<c:grouping val=\"stacked\"/>").replace("<c:overlap val=\"0\"/>", "<c:overlap val=\"100\"/>");
    let huge = |xml: &str| xml.replace("sz=\"1200\"", "sz=\"4400\"");
    let tiny = |xml: &str| xml.replace("sz=\"1200\"", "sz=\"500\"");
    let red = |xml: &str| xml.replace("<a:schemeClr val=\"dk2\"/>", "<a:srgbClr val=\"C00000\"/>");
    let untitled = |xml: &str| { let (start, rest) = xml.split_once("<c:title>").unwrap(); format!("{start}{}", rest.split_once("</c:title>").unwrap().1) };
    let puzzling = |xml: &str| xml.replace("textSize=\"16\"", "textSize=\"large\" gridlines=\"maybe\" labelColors=\"red\"").replace(" highlight=\"3\"", " highlight=\"x 3\"");
    type Change<'a> = &'a dyn Fn(&str) -> String;
    let cases: [(&str, Value, Change<'_>, &str, Value, bool); 9] = [
        ("a category is gone", highlighted("column"), &shorter, "column", json!({"text_size":16.0}), true),
        ("a slice is gone", with(single("pie"), "options", json!({"style":{"highlight":[3]}})), &shorter, "pie", Value::Null, true),
        ("the columns are stacked", highlighted("column"), &stacked, "stacked_column", Value::Null, true),
        ("text of 44 points", highlighted("column"), &huge, "column", json!({"text_size":40.0,"highlight":[3]}), false),
        ("text of 5 points", highlighted("line"), &tiny, "line", json!({"text_size":8.0,"highlight":[3]}), false),
        ("red text", highlighted("bar"), &red, "bar", json!({"text_size":16.0,"text_color":"C00000","highlight":[3]}), false),
        ("no heading", highlighted("column"), &untitled, "column", json!({"text_size":16.0,"highlight":[3],"series_title":false}), false),
        ("a mark of the look that nobody can read", highlighted("column"), &puzzling, "column", json!({"text_size":16.0,"highlight":[3]}), false),
        ("a waterfall with text of 44 points", example("waterfall"), &huge, "waterfall", Value::Null, false),
    ];
    for (name, element, change, kind, expected, lost) in cases {
        let mut package = export(&add(&new_deck(None), json!([element]))); let xml = package.text("ppt/charts/chart1.xml").unwrap().to_owned(); let changed = change(&xml);
        assert_ne!(xml, changed, "{name}");
        package.replace_part("ppt/charts/chart1.xml", changed.clone().into_bytes()).unwrap();
        let answer = execute_request(json!({"op":"open_presentation","id":"changed","base64":STANDARD.encode(package.save().unwrap())})).unwrap(); let opened = &answer["document"];
        let charts = all_charts(&opened["deck"]); assert_eq!(charts.len(), 1, "{name}: {}", answer["warnings"]);
        assert_eq!(charts[0]["kind"], kind, "{name}");
        if !expected.is_null() { assert_eq!(*style(charts[0]), expected, "{name}"); }
        let told: Vec<_> = answer["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|warning| warning.contains("highlight")).collect();
        assert_eq!(told.len(), usize::from(lost), "{name}: only a highlight that is gone is worth a word: {told:?}");
        // The file keeps its chart to the byte, also when something else on the slide changes.
        assert_eq!(chart_xml(opened), changed, "{name}");
        assert_eq!(chart_xml(&add(opened, json!([words()]))), changed, "{name}");
        assert!(codes(&preview(charts[0], Value::Null)).contains(&"CHART_PREVIEW"), "{name}");
    }
}

/// A slide with a chart that the product makes: its values stand on the bars in place of an axis.
fn composed() -> Value { json!({"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"Orders by region","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"chart","chart":{"kind":"column","categories":["North","South"],"series":[series("Orders", json!([4, 9]))]}}}}}) }
/// Whether the labels of a chart tell its values, and whether its value axis is hidden.
fn labels_and_axis(chart: &Value) -> (bool, bool) { (chart["options"]["data_labels"]["show_value"] == true, chart["options"]["primary_axis"]["label_position"] == "hidden") }

#[test]
fn the_value_axis_comes_back_when_an_edit_takes_the_labels_that_stood_in_for_it() {
    let columns = apply(&new_deck(None), json!([composed()])); let id = first(&columns)["id"].as_str().unwrap().to_owned();
    assert_eq!(labels_and_axis(first(&columns)), (true, true));
    let after = |document: &Value, options: Value| labels_and_axis(first(&update(document, &id, json!({"options":options})).unwrap()["document"]));
    let (gone, without) = ((false, false), json!({"data_labels":{"show_value":false}}));
    assert_eq!(after(&columns, without.clone()), gone, "update_chart");
    assert_eq!(after(&columns, json!({"data_labels":{"show_category_name":true}})), gone, "names are no values");
    let formatted = update(&columns, &id, json!({"options":{"data_labels":{"show_value":true,"number_format":"0.0"},"primary_axis":{"max":12}}})).unwrap()["document"].clone();
    assert_eq!(labels_and_axis(first(&formatted)), (true, true));
    assert_eq!(after(&formatted, without.clone()), gone, "a format and a limit of the author change nothing about it");
    let edit = json!({"op":"update_chart","slide_id":"slide-1","id":id,"options":without});
    assert_eq!(labels_and_axis(first(&apply(&new_deck(None), json!([composed(), edit])))), gone, "in the request that makes the chart");

    // The format of a chart that has an axis and no labels, with the look and without it.
    let beside = add(&columns, json!([with(with(single("column"), "y", json!(560)), "height", json!(140))]));
    let place = |document: &Value, id: &str| document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element| element["id"] == id).unwrap();
    for source in [beside.clone(), replace(&beside, &format!("/deck/slides/0/elements/{}/options", place(&beside, "chart")), json!({}))] {
        let format = execute_request(json!({"op":"copy_format","document":source,"slide_id":"slide-1","id":"chart"})).unwrap();
        let painted = execute_request(json!({"op":"apply_format","document":source,"expected_revision":source["revision"],"slide_id":"slide-1","ids":[id],"style":format})).unwrap()["document"].clone();
        assert_eq!(labels_and_axis(&painted["deck"]["slides"][0]["elements"][place(&painted, &id)]), gone, "the format painter");
    }

    let path = format!("/deck/slides/0/elements/{}/options", place(&columns, &id));
    let mut options = first(&columns)["options"].clone(); options["data_labels"]["show_value"] = json!(false);
    assert_eq!(labels_and_axis(first(&replace(&columns, &path, options))), gone, "a raw edit of the document");
}

#[test]
fn the_order_of_bars_goes_with_them_in_a_raw_edit_too() {
    let turned = |document: &Value, kind: &str| replace(document, "/deck/slides/0/elements/0/kind", json!(kind));
    let reversed = |document: &Value| first(document)["options"]["category_axis"]["reverse"] == true;
    let bars = add(&new_deck(None), json!([single("bar")])); let line = turned(&bars, "line");
    assert!(reversed(&bars) && !reversed(&line), "the points of a line run from left to right");
    assert!(!reversed(&turned(&line, "pie")), "a pie has no axis that could be reversed");
    assert!(reversed(&turned(&line, "bar")), "bars are read from the top again");
    // An order that somebody has given stays, in a later raw edit and in the call that changes the kind.
    let own = edit(&line, json!({"options":{"category_axis":{"reverse":true}}})); assert!(reversed(&turned(&own, "column")));
    assert!(reversed(&edit(&bars, json!({"kind":"line","options":{"category_axis":{"reverse":true}}}))));
    let mut below = first(&line).clone(); below["kind"] = json!("bar"); below["options"]["category_axis"] = json!({"reverse":false});
    assert!(!reversed(&replace(&line, "/deck/slides/0/elements/0", below)), "an edit that says it gets it");
}

/// The settings of a chart without its look, and without the parts of its labels that are off.
fn settings(chart: &Value) -> Value {
    let Some(mut fields) = chart["options"].as_object().cloned() else { return json!({}); };
    fields.remove("style");
    if let Some(labels) = fields.get_mut("data_labels").and_then(Value::as_object_mut) { labels.retain(|_, shown| *shown != json!(false)); }
    Value::Object(fields)
}

/// What the first series of a chart has besides its name, its color and its values.
fn extras(chart: &Value) -> Vec<&str> {
    let mut names: Vec<_> = chart["series"][0].as_object().unwrap().keys().map(String::as_str).filter(|name| !["name", "color", "values"].contains(name)).collect();
    names.sort_unstable(); names
}

/// The settings that the one notice of an answer names, none without a notice.
fn left_out(answer: &Value) -> Vec<String> {
    let notices: Vec<_> = answer["render_warnings"].as_array().into_iter().flatten().filter(|warning| warning["code"] == "CHART_SETTINGS_LEFT_OUT").collect();
    assert!(notices.len() < 2, "{notices:?}");
    let Some(notice) = notices.first() else { return Vec::new(); };
    assert_eq!((&notice["element_id"], &notice["page_index"]), (&json!("chart"), &json!(0)));
    let mut names: Vec<_> = notice["message"].as_str().unwrap().rsplit_once(": ").unwrap().1.split(", ").map(str::to_owned).collect();
    names.sort_unstable(); names
}

/// A chart whose first series has these fields too.
fn fitted(mut chart: Value, fields: Value) -> Value { chart["series"][0].as_object_mut().unwrap().extend(fields.as_object().unwrap().clone()); chart }

const FIRST: &str = "/deck/slides/0/elements/0";

#[test]
fn a_chart_of_another_kind_leaves_behind_what_that_kind_does_not_have() {
    let trend = json!({"trendline":{"kind":"linear"}});
    let measured = |direction: &str| json!({"trendline":{"kind":"linear"},"error_bars":{"kind":"fixed_value","value":1,"direction":direction}});
    let own = json!({"primary_axis":{"label_position":"hidden"},"data_labels":{"show_value":true}});
    let paths = json!([["North","Q1"],["North","Q2"],["South","Q3"],["South","Q4"]]);
    let tree = |options: Value| with(single("treemap"), "options", options);
    // A chart, its new kind, the settings and the first series that it has then, and what the notice of `update_chart` names.
    let cases = [
        // A pie has no axes.
        (with(single("bar"), "options", json!({"category_axis":{"reverse":false},"primary_axis":{"min":0},"legend":"right"})), "doughnut", json!({"legend":"right"}), vec![], vec!["category_axis.reverse", "primary_axis.min"]),
        (fitted(with(single("line"), "options", json!({"primary_axis":{"max":50},"data_labels":{"show_value":true,"position":"center"}})), measured("y")), "pie",
            json!({"data_labels":{"show_value":true,"position":"center"}}), vec![], vec!["primary_axis.max", "series[0].error_bars", "series[0].trendline"]),
        // The look takes back the labels and the hidden axis that it has chosen itself, and no notice names them. Those of other charts are of the author.
        (with(single("column"), "options", own.clone()), "pie", json!({"data_labels":{"show_percent":true}}), vec![], vec![]),
        (with(single("pie"), "options", json!({"data_labels":{"show_percent":true}})), "column", own.clone(), vec![], vec![]),
        (with(single("line"), "options", own.clone()), "pie", json!({"data_labels":{"show_value":true}}), vec![], vec!["primary_axis.label_position"]),
        (fitted(with(single("column"), "options", own.clone()), trend.clone()), "pie", json!({"data_labels":{"show_value":true}}), vec![], vec!["primary_axis.label_position", "series[0].trendline"]),
        // Only a slice has a share of the whole, and each kind has its own places for its labels.
        (with(single("pie"), "options", json!({"data_labels":{"show_percent":true,"show_value":true,"number_format":"0.0%","position":"best_fit"}})), "column",
            json!({"data_labels":{"show_value":true}}), vec![], vec!["data_labels.number_format", "data_labels.position", "data_labels.show_percent"]),
        (with(single("pie"), "options", json!({"data_labels":{"show_percent":true,"show_value":true,"number_format":"#,##0","position":"outside_end"}})), "bar",
            json!({"category_axis":{"reverse":true},"data_labels":{"show_value":true,"number_format":"#,##0","position":"outside_end"}}), vec![], vec!["data_labels.show_percent"]),
        (with(single("pie"), "options", json!({"data_labels":{"show_percent":true,"show_category_name":true},"legend":"right"})), "line", json!({"data_labels":{"show_category_name":true},"legend":"right"}), vec![], vec!["data_labels.show_percent"]),
        (with(single("doughnut"), "options", json!({"data_labels":{"show_percent":true,"number_format":"0.0%"},"legend":"top"})), "area", json!({"legend":"top"}), vec![], vec!["data_labels"]),
        (with(single("pie"), "options", json!({"data_labels":{"show_percent":true,"position":"outside_end"}})), "doughnut", json!({"data_labels":{"show_percent":true}}), vec![], vec!["data_labels.position"]),
        (with(chart("column"), "options", json!({"data_labels":{"show_value":true,"position":"outside_end"}})), "stacked_column", json!({"data_labels":{"show_value":true}}), vec![], vec!["data_labels.position"]),
        (with(chart("column"), "options", json!({"data_labels":{"show_value":true,"position":"center"}})), "area", json!({"data_labels":{"show_value":true,"position":"center"}}), vec![], vec![]),
        // The axis of a stack of shares ends at 100 %, and that of amounts does not.
        (with(chart("column"), "options", json!({"primary_axis":{"min":0,"max":200,"number_format":"#,##0","label_position":"low"}})), "percent_stacked_column",
            json!({"primary_axis":{"label_position":"low"}}), vec![], vec!["primary_axis.max", "primary_axis.min", "primary_axis.number_format"]),
        (with(chart("percent_stacked_column"), "options", json!({"primary_axis":{"max":1,"number_format":"0%"}})), "stacked_column", json!({}), vec![], vec!["primary_axis.max", "primary_axis.number_format"]),
        // A funnel has neither axes nor labels nor a title that somebody can set.
        (with(single("column"), "options", json!({"primary_axis":{"label_position":"hidden"},"data_labels":{"show_value":true},"legend":"top","style":{"series_title":false}})), "funnel", json!({"legend":"top"}), vec![], vec!["style.series_title"]),
        // The axis below points counts. The one below columns names them, and it still runs the way that somebody has set.
        (fitted(with(chart("scatter"), "options", json!({"category_axis":{"min":0,"max":10,"major_unit":2,"minor_unit":1,"reverse":true,"number_format":"0.0"},"primary_axis":{"max":40}})), measured("x")), "column",
            json!({"category_axis":{"reverse":true,"number_format":"0.0"},"primary_axis":{"max":40.0}}), vec!["trendline"],
            vec!["category_axis.major_unit", "category_axis.max", "category_axis.min", "category_axis.minor_unit", "series[0].error_bars"]),
        (fitted(with(chart("bubble"), "options", json!({"category_axis":{"log_base":10,"label_position":"low"}})), measured("y")), "line",
            json!({"category_axis":{"label_position":"low"}}), vec!["error_bars", "trendline"], vec!["category_axis.log_base", "series[0].bubble_sizes", "series[1].bubble_sizes"]),
        (with(chart("bubble"), "options", json!({"category_axis":{"min":0,"max":10}})), "scatter", json!({"category_axis":{"min":0.0,"max":10.0}}), vec![], vec!["series[0].bubble_sizes", "series[1].bubble_sizes"]),
        // Without the lines of a combination nothing stands on the second axis.
        (fitted(with(chart("combo"), "options", json!({"primary_axis":{"max":50},"secondary_axis":{"min":0}})), trend.clone()), "column",
            json!({"primary_axis":{"max":50.0}}), vec!["trendline"], vec!["secondary_axis.min", "series[0].kind", "series[1].axis", "series[1].kind"]),
        // The data of a family stay behind, and those that two kinds share go along.
        (with(single("waterfall"), "options", json!({"waterfall_totals":[0, 3],"legend":"top"})), "column", json!({"legend":"top"}), vec![], vec!["waterfall_totals"]),
        (tree(json!({"hierarchy":{"paths":paths,"parent_labels":"banner"}})), "sunburst", json!({"hierarchy":{"paths":paths}}), vec![], vec!["hierarchy.parent_labels"]),
        (tree(json!({"hierarchy":{"paths":paths},"legend":"right"})), "pie", json!({"legend":"right"}), vec![], vec!["hierarchy"]),
    ];
    for (start, kind, expected, series, named) in cases {
        let (name, document) = (format!("{} to {kind}: {}", start["kind"], start["options"]), add(&new_deck(None), json!([start])));
        let answer = update(&document, "chart", json!({"kind":kind})).unwrap_or_else(|error| panic!("{name}: {error}"));
        for (route, turned) in [("update_chart", &answer["document"]), ("a raw edit", &replace(&document, &format!("{FIRST}/kind"), json!(kind)))] {
            assert_eq!((settings(first(turned)), extras(first(turned))), (expected.clone(), series.clone()), "{name}, {route}");
        }
        assert_eq!(left_out(&answer), named, "{name}");
        // Every other kind that needs no data of its own takes the chart as well.
        for kind in ["bar", "area", "percent_stacked_column", "column3d", "radar", "pie", "funnel"] {
            if start["kind"] == kind || start["series"].as_array().unwrap().len() > 1 && ["pie", "funnel"].contains(&kind) { continue; }
            update(&document, "chart", json!({"kind":kind})).unwrap_or_else(|error| panic!("{name}, then {kind}: {error}"));
            assert_eq!(first(&replace(&document, &format!("{FIRST}/kind"), json!(kind)))["kind"], kind, "{name}");
        }
    }
}

#[test]
fn what_somebody_gives_with_another_kind_is_meant_for_it() {
    let shares = add(&new_deck(None), json!([with(chart("percent_stacked_column"), "options", json!({"primary_axis":{"min":0.2,"max":1,"number_format":"0%"}}))]));
    let given = json!({"primary_axis":{"min":0.2,"max":500,"number_format":"#,##0"}});
    let answer = update(&shares, "chart", json!({"kind":"column","options":given})).unwrap();
    assert_eq!((settings(first(&answer["document"])), left_out(&answer)), (json!({"primary_axis":{"min":0.2,"max":500.0,"number_format":"#,##0"}}), Vec::new()), "the call says all of it");
    // A document that somebody has written does not tell a limit that was given again from one that was left there.
    let mut amounts = first(&shares).clone(); amounts["kind"] = json!("column"); amounts["options"]["primary_axis"] = given["primary_axis"].clone();
    assert_eq!(settings(first(&replace(&shares, FIRST, amounts))), json!({"primary_axis":{"max":500.0,"number_format":"#,##0"}}));

    // A call that names what the new kind cannot have is refused, and one that replaces the old settings needs no word about them.
    let line = add(&new_deck(None), json!([fitted(with(single("line"), "options", json!({"primary_axis":{"max":50}})), json!({"trendline":{"kind":"linear"}}))]));
    let entry = |fields: Value| json!([fitted(single("column"), fields)["series"][0]]);
    for (fields, reason) in [
        (json!({"kind":"pie","options":{"primary_axis":{"max":40}}}), "no axes"), (json!({"kind":"pie","series":entry(json!({"trendline":{"kind":"linear"}}))}), "unstacked 2D"),
        (json!({"kind":"column","series":entry(json!({"bubble_sizes":[1, 2, 3, 4]}))}), "requires bubble"), (json!({"kind":"column","series":entry(json!({"kind":"line"}))}), "requires combo"),
        (json!({"kind":"funnel","options":{"data_labels":{"show_value":true}}}), "data labels"), (json!({"kind":"funnel","options":{"style":{"series_title":true}}}), "series_title"),
    ] {
        let error = update(&line, "chart", fields.clone()).unwrap_err(); assert!(error.contains(reason), "{fields}: {error}");
    }
    let answer = update(&line, "chart", json!({"kind":"pie","series":entry(json!({})),"options":{"legend":"right"},"replace_options":true})).unwrap();
    assert_eq!((settings(first(&answer["document"])), left_out(&answer)), (json!({"legend":"right"}), Vec::new()));
    let answer = update(&add(&new_deck(None), json!([with(chart("combo"), "options", json!({"secondary_axis":{"min":0}}))])), "chart", json!({"kind":"pie","series":entry(json!({}))})).unwrap();
    assert_eq!(left_out(&answer), ["secondary_axis.min"], "the call gives the series anew");
    let untitled = add(&new_deck(None), json!([with(single("column"), "options", json!({"style":{"series_title":false}}))]));
    for fields in [json!({"kind":"funnel","replace_options":true}), json!({"kind":"funnel","replace_options":true,"options":{"legend":"bottom"}})] {
        assert_eq!(left_out(&update(&untitled, "chart", fields.clone()).unwrap()), ["style.series_title"], "{fields}: the look stays when the options are replaced");
    }

    // Bars that somebody wants to begin at the bottom do so, also where the look has to choose their labels again.
    for start in [chart("combo"), with(single("pie"), "options", json!({"data_labels":{"show_percent":true}}))] {
        let document = add(&new_deck(None), json!([start])); let mut bars = first(&document).clone(); bars["kind"] = json!("bar"); bars["options"]["category_axis"] = json!({"reverse":false});
        assert_eq!(first(&replace(&document, FIRST, bars))["options"]["category_axis"], json!({"reverse":false}), "{}", start["kind"]);
    }
}

#[test]
fn a_chart_without_a_look_or_in_a_group_becomes_another_kind_too() {
    let round = add(&new_deck(None), json!([single("pie")]));
    let plain = replace(&round, &format!("{FIRST}/options"), json!({"data_labels":{"show_percent":true}}));
    let answer = update(&plain, "chart", json!({"kind":"column"})).unwrap();
    assert_eq!((settings(first(&answer["document"])), left_out(&answer)), (json!({}), vec!["data_labels".to_owned()]), "nobody chooses other labels for it");
    assert_eq!(settings(first(&replace(&plain, &format!("{FIRST}/kind"), json!("column")))), json!({}));

    let grouped = group(&add(&new_deck(None), json!([chart("combo"), words()])), json!(["chart", "words"]));
    let place = grouped["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().position(|child| child["type"] == "chart").unwrap();
    let columns = replace(&grouped, &format!("{FIRST}/children/{place}/kind"), json!("column"));
    assert_eq!((first(&columns)["kind"].as_str(), extras(first(&columns))), (Some("column"), Vec::new()));
}

#[test]
fn whoever_hides_the_labels_and_the_axis_gets_neither() {
    let columns = apply(&new_deck(None), json!([composed()])); let id = first(&columns)["id"].as_str().unwrap().to_owned();
    let (both, neither) = ((false, true), json!({"data_labels":{"show_value":false},"primary_axis":{"label_position":"hidden"}}));
    for fields in [json!({"options":neither}), json!({"options":neither,"replace_options":true})] { assert_eq!(labels_and_axis(first(&update(&columns, &id, fields).unwrap()["document"])), both, "a call that names both"); }
    let shown = add(&new_deck(None), json!([with(single("column"), "options", json!({"data_labels":{"show_value":true}}))]));
    let mut options = first(&shown)["options"].clone(); options["data_labels"]["show_value"] = json!(false); options["primary_axis"] = json!({"label_position":"hidden"});
    let hidden = replace(&shown, "/deck/slides/0/elements/0/options", options);
    assert_eq!(labels_and_axis(first(&hidden)), both, "a raw edit that hides both");
    assert_eq!(labels_and_axis(first(&update(&hidden, "chart", json!({"options":{"legend":"bottom"}})).unwrap()["document"])), both, "later edits leave it so");
    let new = with(single("column"), "options", json!({"primary_axis":{"label_position":"hidden"}}));
    assert_eq!(labels_and_axis(first(&add(&new_deck(None), json!([new])))), both, "a new chart");
    // The new chart may have the name of one that the same request removes.
    let swapped = apply(&columns, json!([{"op":"remove_elements","slide_id":"slide-1","ids":[id]}, {"op":"add_elements","slide_id":"slide-1","elements":[with(new, "id", json!(id))]}]));
    assert_eq!(labels_and_axis(first(&swapped)), both);
}

#[test]
fn an_edit_never_fails_because_of_a_highlight_that_it_does_not_mention() {
    let document = add(&new_deck(None), json!([with(single("column"), "options", json!({"style":{"highlight":[1, 3]}}))]));
    let two = json!([series("Actual", json!([12, 24, 18, 30])), series("Plan", json!([18, 12, 24, 15]))]); let three = json!([series("Actual", json!([1, 2, 3]))]);
    let told = |answer: &Value| answer["render_warnings"].as_array().into_iter().flatten().filter(|warning| warning["code"] == "CHART_HIGHLIGHT_DROPPED").map(|warning| {
        assert_eq!((&warning["element_id"], &warning["page_index"]), (&json!("chart"), &json!(0))); warning["message"].as_str().unwrap().to_owned()
    }).collect::<Vec<_>>();
    for (name, fields, left, words) in [
        ("a second series", json!({"series":two}), Value::Null, "category 1, 3"), ("a category less", json!({"categories":["Q1","Q2","Q3"],"series":three}), json!([1]), "category 3"),
        ("an area", json!({"kind":"area"}), Value::Null, "one series of"), ("a stack", json!({"kind":"stacked_column"}), Value::Null, "one series of"), ("a radar", json!({"kind":"radar"}), Value::Null, "one series of"), ("a funnel", json!({"kind":"funnel"}), Value::Null, "one series of"),
        ("no options", json!({"series":two,"replace_options":true}), Value::Null, "one series of"), ("other options", json!({"series":two,"replace_options":true,"options":{"legend":"bottom"}}), Value::Null, "one series of"),
        ("null", json!({"series":two,"options":{"style":{"highlight":null}}}), Value::Null, "one series of"), ("another text size", json!({"series":two,"options":{"style":{"text_size":18}}}), Value::Null, "one series of"),
    ] {
        let answer = update(&document, "chart", fields).unwrap_or_else(|error| panic!("{name}: {error}"));
        let look = style(first(&answer["document"])); assert_eq!(look["highlight"], left, "{name}");
        assert!(look["text_size"].as_f64().is_some_and(|size| size >= 16.0), "{name}: the rest of the look stays");
        let told = told(&answer); assert!(told.len() == 1 && told[0].contains(words), "{name}: {told:?}");
    }
    // An edit that says something about the highlight, or leaves the chart one, needs no word about it.
    for (name, fields, left) in [
        ("taken away", json!({"series":two,"options":{"style":{"highlight":[]}}}), Value::Null), ("another one", json!({"categories":["Q1","Q2","Q3"],"series":three,"options":{"style":{"highlight":[2]}}}), json!([2])),
        ("another style", json!({"series":two,"replace_options":true,"options":{"style":{"text_size":18}}}), Value::Null), ("other values", json!({"series":[series("Actual", json!([4, 3, 2, 1]))]}), json!([1, 3])), ("bars", json!({"kind":"bar"}), json!([1, 3])),
    ] {
        let answer = update(&document, "chart", fields).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!((&style(first(&answer["document"]))["highlight"], told(&answer)), (&left, Vec::new()), "{name}");
    }
    // Asking for one that the chart cannot have is still refused, with the way out.
    for fields in [json!({"series":two,"options":{"style":{"highlight":[0]}}}), json!({"kind":"area","options":{"style":{"highlight":[3]}}}), json!({"options":{"style":{"highlight":[7]}}}), json!({"replace_options":true,"options":{"style":{"highlight":[7]}}})] {
        let error = update(&document, "chart", fields.clone()).unwrap_err(); assert!(error.contains("highlight: []"), "{fields}: {error}");
    }
    // The same for a raw edit of the document, as long as it leaves the highlight as it was.
    let mut entries = first(&document)["series"].clone(); entries.as_array_mut().unwrap().push(json!({"name":"Plan","values":[18, 12, 24, 15],"color":"@accent2"}));
    assert!(style(first(&replace(&document, "/deck/slides/0/elements/0/series", entries)))["highlight"].is_null());
}

fn page(document: &Value, color: &str) -> Value { apply(document, json!([{"op":"set_slide_background","slide_id":"slide-1","color":color}])) }
/// The text color of the first chart, `@dk2` when its style leaves it out.
fn ink(document: &Value) -> &str { style(all_charts(&document["deck"]["slides"][0])[0])["text_color"].as_str().unwrap_or("@dk2") }

#[test]
fn the_text_of_a_chart_follows_the_page_it_lies_on() {
    let written = |document: &Value| { let xml = chart_xml(document); let xml = roxmltree::Document::parse(&xml).unwrap(); let text = xml.root_element().children().find(|node| node.tag_name().name() == "txPr").unwrap(); let color = text.descendants().find(|node| node.has_tag_name((A, "schemeClr"))).unwrap().attribute("val").unwrap().to_owned(); color };
    for (name, element) in [("columns", chart("column")), ("a pie", chart("pie")), ("a waterfall", example("waterfall")), ("a treemap", example("treemap"))] {
        let light = add(&new_deck(None), json!([element])); let dark = page(&light, "202525"); let again = page(&dark, "FFFFFF");
        assert_eq!([ink(&light), ink(&dark), ink(&again)], ["@dk2", "@lt2", "@dk2"], "{name}: the page becomes dark, and light again");
        assert_eq!([written(&light), written(&dark), written(&again)], ["dk2", "lt2", "dk2"], "{name}: so does the file");
        assert_eq!(first(&again)["options"], first(&light)["options"], "{name}");
        assert_eq!(first(&reopen(&export(&dark)))["options"], first(&dark)["options"], "{name}");
    }
    let made = add(&page(&new_deck(None), "202525"), json!([chart("column")]));
    assert_eq!([ink(&made), ink(&page(&made, "FFFFFF"))], ["@lt2", "@dk2"], "a chart that was made on a dark page");

    // The card under a chart counts, also when both are in a group.
    let card = |fill: &str| json!({"type":"rect","id":"card","x":50,"y":120,"width":1180,"height":520,"fill":fill});
    let document = add(&new_deck(None), json!([card("@lt1"), chart("column")]));
    for (document, card) in [(document.clone(), "/deck/slides/0/elements/0"), (group(&document, json!(["card", "chart"])), "/deck/slides/0/elements/0/children/0")] {
        assert_eq!(ink(&page(&document, "202525")), "@dk2", "{card}: the page is dark, the card is not");
        let dark = replace(&document, &format!("{card}/fill"), json!("@dk1")); assert_eq!(ink(&dark), "@lt2", "{card}");
        let edited = update(&dark, "chart", json!({"series":[series("Actual", json!([1, 2, 3, 4])), series("Plan", json!([4, 3, 2, 1]))]})).unwrap()["document"].clone();
        assert_eq!(ink(&edited), "@lt2", "{card}: an edit of the data looks at the card too");
        assert_eq!(ink(&replace(&dark, &format!("{card}/fill"), json!("@lt1"))), "@dk2", "{card}");
    }
    let document = add(&new_deck(None), json!([card("@dk1"), chart("column")]));
    assert_eq!([ink(&document), ink(&apply(&document, json!([{"op":"remove_elements","slide_id":"slide-1","ids":["card"]}])))], ["@lt2", "@dk2"], "the card is gone");
}

/// A second slide, dark and without elements.
fn with_dark_slide(document: &Value) -> Value {
    let inserted = execute_request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"insert","id":"dark","title":"Dark"}]})).unwrap()["document"].clone();
    let at = inserted["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == "dark").unwrap(); assert_eq!(at, 1);
    let mut slide = inserted["deck"]["slides"][1].clone(); slide["elements"] = json!([]);
    apply(&replace(&inserted, "/deck/slides/1", slide), json!([{"op":"set_slide_background","slide_id":"dark","color":"202525"}]))
}

#[test]
fn a_copy_of_a_chart_or_of_its_look_takes_the_text_color_of_the_page_where_it_arrives() {
    let on = |document: &Value, slide: usize, id: &str| all_charts(&document["deck"]["slides"][slide]).into_iter().find(|chart| chart["id"] == id).unwrap()["options"]["style"]["text_color"].clone();
    let there = |chart: Value, id: &str| with(chart, "id", json!(id));
    let document = with_dark_slide(&add(&new_deck(None), json!([chart("column")])));
    let document = apply(&document, json!([{"op":"add_elements","slide_id":"dark","elements":[there(chart("column"), "other")]}]));
    assert_eq!((on(&document, 0, "chart"), on(&document, 1, "other")), (Value::Null, json!("@lt2")));
    let paste = |document: &Value, from: &str, to: &str, id: &str| {
        let copied = execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":from,"operation":{"op":"copy","ids":[id],"format":"keep_source_formatting"}})).unwrap()["clipboard"].clone();
        execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":to,"operation":{"op":"paste","id_prefix":"copy","dx":0,"dy":0},"clipboard":copied})).unwrap()["transaction"]["document"].clone()
    };
    let paint = |document: &Value, from: (&str, &str), to: (&str, &str)| {
        let format = execute_request(json!({"op":"copy_format","document":document,"slide_id":from.0,"id":from.1})).unwrap();
        execute_request(json!({"op":"apply_format","document":document,"expected_revision":document["revision"],"slide_id":to.0,"ids":[to.1],"style":format})).unwrap()["document"].clone()
    };
    assert_eq!(on(&paste(&document, "slide-1", "dark", "chart"), 1, "copy-1"), "@lt2", "from a light page to a dark one");
    assert_eq!(on(&paste(&document, "dark", "slide-1", "other"), 0, "copy-1"), Value::Null, "from a dark page to a light one");
    assert_eq!(on(&paint(&document, ("slide-1", "chart"), ("dark", "other")), 1, "other"), "@lt2", "the format painter leaves the dark page its light text");
    assert_eq!(on(&paint(&document, ("dark", "other"), ("slide-1", "chart")), 0, "chart"), Value::Null, "and the light page its dark text");
    // A chart that had no look before gets the ink of its page with it.
    let plain = replace(&document, "/deck/slides/1/elements/0/options", json!({}));
    assert_eq!(on(&paint(&plain, ("slide-1", "chart"), ("dark", "other")), 1, "other"), "@lt2");
    // A color that somebody has chosen goes with the copy.
    let red = update(&document, "chart", json!({"options":{"style":{"text_color":"C00000"}}})).unwrap()["document"].clone();
    assert_eq!((on(&paste(&red, "slide-1", "dark", "chart"), 1, "copy-1"), on(&paint(&red, ("slide-1", "chart"), ("dark", "other")), 1, "other")), (json!("C00000"), json!("C00000")));
}

#[test]
fn a_text_color_that_somebody_set_stays_whatever_the_page_becomes() {
    for (chosen, start) in [("@accent3", "FFFFFF"), ("C00000", "FFFFFF"), ("@dk1", "FFFFFF"), ("@dk2", "FFFFFF"), ("@lt1", "202525"), ("FFD54F", "202525")] {
        let document = add(&page(&new_deck(None), start), json!([with(chart("column"), "options", json!({"style":{"text_color":chosen}}))]));
        let turned = page(&document, if start == "FFFFFF" { "202525" } else { "FFFFFF" });
        for document in [&document, &turned, &page(&turned, start)] { assert_eq!(style(first(document))["text_color"], chosen, "from {start}"); }
    }
}

/// How well the text of the first chart reads on its page, which has the color of the slide or of its layout: the contrast ratio of the two.
fn legible(document: &Value) -> f64 {
    let (slide, design) = (&document["deck"]["slides"][0], &document["deck"]["design"]);
    let layout = design["layouts"].as_array().unwrap().iter().find(|layout| layout["id"] == slide["layout_id"]).unwrap();
    let page = if slide["inherit_background"] == true { layout["background"].as_str().or(design["masters"][0]["background"].as_str()) } else { slide["background"].as_str() }.unwrap();
    let light = |color: &str| {
        let color = color.strip_prefix('@').map_or(color, |slot| design["theme"]["colors"][slot].as_str().unwrap());
        [0.2126, 0.7152, 0.0722].iter().enumerate().map(|(at, share)| { let part = f64::from(u8::from_str_radix(&color[at * 2..at * 2 + 2], 16).unwrap()) / 255.0; share * if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) } }).sum::<f64>() + 0.05
    };
    let (page, text) = (light(page), light(ink(document))); page.max(text) / page.min(text)
}

#[test]
fn the_text_of_a_chart_follows_another_layout_preset_and_theme() {
    let request = |document: &Value, request: Value| replace(document, "/deck", execute_request(request).unwrap());
    let assign = |document: &Value, layout: &Value| request(document, json!({"op":"assign_layout","deck":document["deck"],"slide_id":"slide-1","layout_id":layout}));
    let document = add(&new_deck(Some("trust")), json!([with(with(chart("column"), "width", json!(800)), "height", json!(300))]));
    let mut inks = std::collections::BTreeMap::new();
    for layout in document["deck"]["design"]["layouts"].as_array().unwrap() {
        let moved = assign(&document, &layout["id"]); assert!(legible(&moved) >= 4.5, "{}: {} reads with {}", layout["id"], ink(&moved), legible(&moved));
        assert_eq!(ink(&assign(&moved, &document["deck"]["slides"][0]["layout_id"])), "@dk2", "{} and back", layout["id"]);
        inks.insert(ink(&moved).to_owned(), moved);
    }
    assert!(inks.len() > 1 && inks.contains_key("@dk2"), "one of the layouts is dark: {:?}", inks.keys());
    for (start, document) in &inks { for preset in ["public", "minimal", "stylish", "pop", "dynamic", "luxury"] {
        let changed = request(document, json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":preset}));
        assert!(legible(&changed) >= 4.5, "{start}, then {preset}: {} reads with {}", ink(&changed), legible(&changed));
    } }
    let mut theme = document["deck"]["design"]["theme"].clone(); theme["name"] = json!("Night");
    for (slot, color) in [("lt1", "101828"), ("lt2", "1D2939"), ("dk1", "FFFFFF"), ("dk2", "E4E7EC")] { theme["colors"][slot] = json!(color); }
    assert_eq!(ink(&request(&document, json!({"op":"apply_theme","deck":document["deck"],"theme":theme}))), "@dk2", "in a dark theme the usual ink is the light one");
}

#[test]
fn a_chart_in_a_managed_part_follows_the_page_and_its_part_stays_managed() {
    let part = |values: Value| json!({"version":1,"preset":"vertical-bar-graph/balanced","title":"Orders","data":{"kind":"chart","categories":["North","South"],"series":[series("Orders", values)]}});
    let light = apply(&new_deck(None), json!([{"op":"add_part","slide_id":"slide-1","id":"part","spec":part(json!([4, 9]))}])); let dark = page(&light, "202525");
    assert_eq!([ink(&light), ink(&dark)], ["@dk2", "@lt2"]);
    let update = json!([{"op":"update_part","slide_id":"slide-1","id":"part","spec":part(json!([7, 3]))}]);
    let updated = apply(&dark, update.clone());
    assert_eq!((ink(&updated), &all_charts(&updated["deck"])[0]["series"][0]["values"]), ("@lt2", &json!([7.0, 3.0])), "the color is no manual edit of the part");
    // A color that somebody gives the chart in the part is one.
    let at = dark["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().position(|element| element["type"] == "chart").unwrap();
    let painted = replace(&dark, &format!("/deck/slides/0/elements/0/children/{at}/options/style/text_color"), json!("C00000"));
    assert!(attempt(&painted, update).is_err());
}

#[test]
fn a_chart_in_a_guided_deck_keeps_the_text_floor_of_its_context() {
    let headline = "We should plan the fourth quarter first because it needs the most hours.";
    let numbers: Vec<_> = [12, 24, 18, 30].iter().enumerate().map(|(index, value)| json!({"path":format!("/data/series/0/values/{index}"),"value":value,"evidence_id":"source-a"})).collect();
    let input = |context: &str| json!({"version":1,"profile_id":"status-report","title":"Synthetic hours","audience":"Decision owners","purpose":"Choose the first step","governing_message":"We should plan the busiest quarter first.","language":"en",
        "authoring":{"context":context,"ledger_notes":"none"},
        "evidence":[{"id":"source-a","kind":"source","reference":"Synthetic inputs of this test","statement":"The hours are 12, 24, 18 and 30."}],
        "slides":[{"id":"hours","section":"Hours","headline":headline,"sentence_form":"causal","pattern_id":"native-part","question":"Which quarter should be planned first?","parent_message":"governing","transition":"because","parallel_basis":"hours",
            "part":{"version":1,"preset":"vertical-bar-graph/labeled","title":"Hours by quarter","data":{"kind":"chart","categories":["Q1","Q2","Q3","Q4"],"series":[{"name":"Hours","values":[12,24,18,30]}],"x_axis":"Quarter","y_axis":"Hours"}},
            "support":[{"clause":headline,"body_paths":["/data/series/0/values"],"evidence_ids":["source-a"]}],"numbers":numbers}]});
    for (context, floor) in [("reading", 16.0), ("projection", 24.0)] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"guided-look","input":input(context)})).unwrap_or_else(|error| panic!("{context}: {error}"));
        let slide = &created["document"]["deck"]["slides"][0];
        let part = slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-1").unwrap();
        let scale = part["width"].as_f64().unwrap() / part["view_width"].as_f64().unwrap();
        let chart = all_charts(part)[0];
        assert!(style(chart)["text_size"].as_f64().unwrap() * scale.min(1.0) >= floor - 0.6, "{context}: {} at {scale}", style(chart));
    }
}

/// Beside a pie its names stand below each other. Where they have no room there they stand below it, and none of them gets lost.
#[test]
fn the_names_of_a_pie_stand_where_all_of_them_have_room() {
    let document = new_deck(Some("trust"));
    let teams = ["営業", "製造", "物流", "開発", "人事", "経理", "広報", "法務"];
    for kind in ["pie", "doughnut"] {
        for [width, height] in [[520, 400], [520, 220], [400, 300]] {
            for (more, legend) in [("", Value::Null), ("（地域ごとの合計を含む）", json!("bottom"))] {
                let names: Vec<String> = teams.iter().map(|team| format!("{team}{more}")).collect();
                let drawn = first(&add(&document, json!([{"type":"chart","id":"share","x":64,"y":140,"width":width,"height":height,"kind":kind,"categories":names,"series":[series("Share", json!([30, 25, 20, 10, 6, 4, 3, 2]))]}]))).clone();
                assert_eq!(drawn["options"]["legend"], legend, "{kind} {width}x{height}{more}");
                let preview = preview(&drawn, document["deck"]["design"]["theme"].clone());
                for name in &names { assert!(texts(&preview).contains(name), "{kind} {width}x{height}: {name} in {:?}", texts(&preview)); }
                assert!(!codes(&preview).iter().any(|code| code.starts_with("CHART_L")), "{kind} {width}x{height}{more}: {:?}", codes(&preview));
            }
        }
    }
}


/// The first slice of a pie begins at the top and goes to the right, as the file says. Of two equal parts it is the right half.
#[test]
fn a_pie_begins_at_the_top() {
    let theme = serde_json::to_value(aislide_core::design::Theme::default()).unwrap();
    for kind in ["pie", "doughnut"] {
        let halves = json!({"type":"chart","id":"chart","x":64,"y":140,"width":600,"height":400,"kind":kind,"categories":["First","Second"],"series":[{"name":"Share","values":[1,1]}]});
        let preview = preview(&halves, theme.clone());
        let document = roxmltree::Document::parse(preview["svg"].as_str().unwrap()).unwrap();
        let side = |accent: &str| {
            let fill = format!("#{}", theme["colors"][accent].as_str().unwrap());
            let slice = document.descendants().find(|node| node.tag_name().name() == "polygon" && node.attribute("fill") == Some(fill.as_str())).unwrap_or_else(|| panic!("{kind} {accent}"));
            let across: Vec<f64> = slice.attribute("points").unwrap().split_whitespace().map(|point| point.split_once(',').unwrap().0.parse().unwrap()).collect();
            [across.iter().copied().fold(f64::MAX, f64::min), across.iter().copied().fold(f64::MIN, f64::max)]
        };
        let ([left, _], [_, right]) = (side("accent1"), side("accent2"));
        assert!(right <= left + 1.0, "{kind}: the first part begins at {left} and the second ends at {right}");
    }
}

/// A chart of another application is drawn with what AISlide knows of it. What the drawing leaves out is said when the file is opened, and the file keeps it.
#[test]
fn what_the_drawing_of_a_foreign_chart_leaves_out_is_said() {
    let title = r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/>"#;
    let labels = |shown: u8| format!(r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="{shown}"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls><c:cat>"#);
    let point = |accent: u8| format!(r#"<c:dPt><c:idx val="1"/><c:invertIfNegative val="0"/><c:bubble3D val="0"/><c:spPr><a:solidFill><a:schemeClr val="accent{accent}"/></a:solidFill></c:spPr></c:dPt><c:cat>"#);
    for (kind, from, to, missing) in [
        ("column", "", String::new(), ""), ("column", r#"<c:autoTitleDeleted val="1"/>"#, title.to_owned(), "its title"),
        ("column", "<c:cat>", labels(1), "its data labels"), ("column", "<c:cat>", labels(0), ""),
        // A point in the color of its series looks as the drawing has it.
        ("column", "<c:cat>", point(4), "the colors of single points"), ("column", "<c:cat>", point(1), ""),
        ("pie", "", String::new(), ""), ("pie", r#"<c:firstSliceAng val="0"/>"#, r#"<c:firstSliceAng val="90"/>"#.to_owned(), "the turn of its slices"), ("pie", r#"<c:firstSliceAng val="0"/>"#, r#"<c:firstSliceAng val="360"/>"#.to_owned(), ""),
    ] {
        let mut plain = chart(kind);
        for (index, entry) in plain["series"].as_array_mut().unwrap().iter_mut().enumerate() { entry["color"] = json!(format!("@accent{}", index + 1)); }
        let mut package = export(&replace(&new_deck(None), "/deck/slides/0/elements", json!([plain])));
        let own = package.text("ppt/charts/chart1.xml").unwrap().to_owned();
        assert!(own.contains(from), "{kind}: {from}");
        let changed = own.replacen(from, &to, 1);
        package.replace_part("ppt/charts/chart1.xml", changed.clone().into_bytes()).unwrap();
        let opened = open(&package);
        let said: Vec<_> = opened["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|line| line.contains("the chart is drawn without")).collect();
        if missing.is_empty() { assert!(said.is_empty(), "{kind} {to}: {said:?}"); } else { assert!(said.len() == 1 && said[0].contains(&format!("element chart: the chart is drawn without {missing}, which the PPTX keeps")), "{kind} {to}: {said:?}"); }
        // Other edits leave the chart as it is.
        assert_eq!(chart_xml(&add(&opened["document"], json!([words()]))), changed, "{kind} {to}");
    }
}

#[test]
fn a_batch_says_nothing_about_a_chart_that_it_removes() {
    let document = add(&new_deck(None), json!([with(single("column"), "options", json!({"style":{"highlight":[1]},"primary_axis":{"max":50}}))]));
    let codes = |operations: Value| execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations})).unwrap()["render_warnings"]
        .as_array().into_iter().flatten().map(|warning| warning["code"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let pie = json!({"op":"update_chart","slide_id":"slide-1","id":"chart","kind":"pie"});
    let area = json!({"op":"update_chart","slide_id":"slide-1","id":"chart","kind":"area"});
    assert_eq!(codes(json!([area, pie])), ["CHART_HIGHLIGHT_DROPPED", "CHART_SETTINGS_LEFT_OUT"]);
    let removed = json!({"op":"remove_elements","slide_id":"slide-1","ids":["chart"]});
    assert_eq!(codes(json!([area, pie, removed])), [""; 0]);
    // A new chart may have the name of the removed one. Only what happens to the new one is said.
    let new = |chart: Value| json!({"op":"add_elements","slide_id":"slide-1","elements":[chart]});
    assert_eq!(codes(json!([area, pie, removed, new(single("column"))])), [""; 0]);
    assert_eq!(codes(json!([removed, new(with(single("column"), "options", json!({"style":{"highlight":[1]}}))), area])), ["CHART_HIGHLIGHT_DROPPED"]);
}
