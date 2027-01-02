use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};
use aislide_core::{model::Element, rich_text::{apply_range, replace_text_content, validate_element, RunStyle}};

fn deck(element: Value) -> Value {
    json!({"version":1,"title":"Rich text","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Rich text","background":"FFFFFF","notes":"","elements":[element]}]})
}

fn text_element() -> Value {
    json!({"type":"text","id":"text-1","x":40,"y":40,"width":1000,"height":600,"text":"日本😀 English","font_size":24,"color":"@dk1","bold":false})
}

#[test]
fn explicit_text_padding_is_native_and_survives_reopening() {
    let padding = json!({"left":24.0,"right":24.0,"top":16.0,"bottom":16.0});
    for shape in [false, true] {
        let mut input = text_element();
        if shape {
            input["type"] = json!("shape"); input["preset"] = json!("roundRect");
            input["fill"] = json!("EEF1FB"); input["stroke"] = json!("087F73"); input["stroke_width"] = json!(1);
        }
        input["format"] = json!({"padding":padding});
        let bytes = export_deck(deck(input));
        let package = Package::open(bytes.clone()).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap();
        // Shape insets are measured from the roundRect text rectangle (16.667% corner, 29.289% of it inset).
        let inset = if shape { (600.0_f64 * 16667.0 / 100000.0 * 29289.0 / 100000.0 * 9525.0).round() as i64 } else { 0 };
        for (name, value) in [("lIns", 228600), ("rIns", 228600), ("tIns", 152400), ("bIns", 152400)] { let attribute = format!("{name}=\"{}\"", value - inset); assert!(xml.contains(&attribute), "{attribute}"); }
        let document = open(&bytes);
        assert_eq!(document["deck"]["slides"][0]["elements"][0]["format"]["padding"], padding);
        assert_eq!(export_document(&document), bytes);
    }
}

#[test]
fn zero_padding_and_combined_native_text_edits_preserve_insets_and_unknown_properties() {
    let mut shape = text_element();
    shape["type"] = json!("shape"); shape["preset"] = json!("rect"); shape["fill"] = json!("EEEEEE"); shape["stroke"] = json!("000000"); shape["stroke_width"] = json!(1);
    let zero = json!({"left":0.0,"right":0.0,"top":0.0,"bottom":0.0});
    shape["format"] = json!({"padding":zero});
    let bytes = export_deck(deck(shape));
    assert_eq!(open(&bytes)["deck"]["slides"][0]["elements"][0]["format"]["padding"], zero);
    let bytes = body_fixture("<p:txBody><a:bodyPr lIns='152400' rIns='152400' tIns='95250' bIns='95250' rot='0'/><a:lstStyle/><a:p><a:r><a:t>Before</a:t></a:r></a:p></p:txBody>");
    let document = open(&bytes);
    let mut next = document["deck"]["slides"][0]["elements"][0].clone();
    next["text"] = json!("After");
    next["format"]["padding"] = json!({"left":24.0,"right":24.0,"top":12.0,"bottom":12.0});
    let changed = transact(&document, next.clone()).unwrap();
    let saved = export_document(&changed["document"]);
    let reopened = open(&saved);
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["text"], "After");
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["padding"], next["format"]["padding"]);
    assert!(Package::open(saved).unwrap().text("ppt/slides/slide1.xml").unwrap().contains("rot='0'"));
}

#[test]
fn inherited_native_text_and_padding_are_saved_together() {
    let original = execute_request(json!({"op":"create_presentation","id":"inherited-padding","title":"Synthetic inheritance","setup":{"design_preset":"none"}})).unwrap();
    let layout = original["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| !layout["elements"].as_array().unwrap().is_empty()).unwrap();
    let assigned = execute_request(json!({"op":"assign_layout","deck":original["deck"],"slide_id":"slide-1","layout_id":layout["id"]})).unwrap();
    let document = open(&export_deck(assigned));
    let mut next = document["deck"]["slides"][0]["elements"][0].clone();
    assert_eq!(next["format"]["inherit_layout"], true);
    next["text"] = json!("Synthetic changed title");
    next["format"]["padding"] = json!({"left":12.0,"right":12.0,"top":4.0,"bottom":4.0});
    let changed = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
        {"op":"set_text_padding","slide_id":"slide-1","ids":[next["id"]],"padding":next["format"]["padding"]},
        {"op":"set_rich_text","slide_id":"slide-1","id":next["id"],"paragraphs":[{"runs":[{"text":next["text"]}]}]}
    ]})).unwrap();
    assert_eq!(changed["document"]["deck"]["slides"][0]["elements"][0]["format"]["inherit_layout"], false);
    let reopened = open(&export_document(&changed["document"]));
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["text"], next["text"]);
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["padding"], next["format"]["padding"]);
}

#[test]
fn text_padding_controls_measurement_and_preview_content_frame() {
    for shape in [false, true] {
        let mut input = text_element();
        input["text"] = json!("Padding"); input["width"] = json!(300); input["height"] = json!(100);
        if shape {
            input["type"] = json!("shape"); input["preset"] = json!("roundRect");
            input["fill"] = json!("EEF1FB"); input["stroke"] = json!("087F73"); input["stroke_width"] = json!(1);
        }
        input["format"] = json!({"padding":{"left":24,"right":24,"top":16,"bottom":16}});
        let measured = execute_request(json!({"op":"measure_layout","deck":deck(input.clone())})).unwrap();
        assert_eq!(measured["measurements"][0]["width"].as_f64(), Some(252.0));
        assert_eq!(measured["measurements"][0]["height"].as_f64(), Some(68.0));
        let preview = execute_request(json!({"op":"render_element_preview","element":input})).unwrap();
        assert!(preview["svg"].as_str().unwrap().contains("translate(24 16)"));
    }
    for padding in [json!({"left":-1}), json!({"left":1000}), json!({"top":500,"bottom":100}), json!({"left":1,"unknown":true})] {
        let mut input = text_element(); input["format"] = json!({"padding":padding});
        assert!(execute_request(json!({"op":"export","deck":deck(input)})).is_err());
    }
}

#[test]
fn native_padding_only_edits_preserve_rich_runs_and_undo_exactly() {
    for rich in [false, true] {
        let mut input = text_element();
        input["format"] = json!({"padding":{"left":24,"right":24,"top":16,"bottom":16}});
        if rich { input["format"]["paragraphs"] = json!([{"runs":[{"text":"日本😀 ","style":{"bold":true}},{"text":"English","style":{"italic":true}}]}]); }
        let bytes = export_deck(deck(input));
        let document = open(&bytes);
        let mut next = document["deck"]["slides"][0]["elements"][0].clone();
        next["format"]["padding"] = json!({"left":32.0,"right":32.0,"top":20.0,"bottom":20.0});
        let changed = transact(&document, next.clone()).unwrap();
        let saved = export_document(&changed["document"]);
        let reopened = open(&saved);
        assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["padding"], next["format"]["padding"]);
        assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"], document["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"]);
        let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"], document["hash"]);
        assert_eq!(export_document(&undone["document"]), bytes);
    }
}

#[test]
fn mixed_runs_are_native_and_reopen_with_styles() {
    let mut element = text_element();
    element["format"] = json!({"paragraphs":[{"runs":[{"text":"日本😀 ","style":{"bold":true,"highlight":"FFFF00"}},{"text":"English","style":{"italic":true,"baseline":30000,"language":"en-US"}}]}]});
    let exported = execute_request(json!({"op":"export","deck":deck(element)})).unwrap();
    let bytes = STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap();
    let package = Package::open(bytes.clone()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap();
    assert!(xml.contains("<a:highlight>"));
    assert!(xml.contains("baseline=\"30000\""));
    let opened = execute_request(json!({"op":"open_presentation","id":"rich","base64":STANDARD.encode(bytes)})).unwrap();
    let actual = &opened["document"]["deck"]["slides"][0]["elements"][0];
    assert_eq!(actual["text"], "日本😀 English");
    assert_eq!(actual["format"]["paragraphs"][0]["runs"][0]["style"]["highlight"], "FFFF00");
    assert_eq!(actual["format"]["paragraphs"][0]["runs"][1]["style"]["baseline"], 30000);
}

fn value(element: Element) -> Value { serde_json::to_value(element).unwrap() }
fn element(input: Value) -> Element { serde_json::from_value(input).unwrap() }

#[test]
fn scalar_ranges_cross_paragraphs_preserving_partial_styles() {
    let mut original = text_element(); original["text"] = json!("日😀A\nB語Z");
    let highlighted = apply_range(element(original), 1, 6, RunStyle { highlight: Some("FFFF00".into()), baseline: Some(-25000), ..Default::default() }).unwrap();
    let result = value(apply_range(highlighted, 2, 5, RunStyle { bold: Some(true), ..Default::default() }).unwrap());
    assert_eq!(result["text"], "日😀A\nB語Z");
    let paragraphs = &result["format"]["paragraphs"];
    assert_eq!(paragraphs[0]["runs"][0]["text"], "日");
    assert_eq!(paragraphs[0]["runs"][1]["text"], "😀");
    assert_eq!(paragraphs[0]["runs"][1]["style"]["highlight"], "FFFF00");
    assert_eq!(paragraphs[0]["runs"][2]["style"]["bold"], true);
    assert_eq!(paragraphs[1]["runs"][0]["text"], "B");
    assert_eq!(paragraphs[1]["runs"][0]["style"]["baseline"], -25000);
    assert_eq!(paragraphs[1]["runs"][1]["text"], "語");
    assert_eq!(paragraphs[1]["runs"][2]["style"], json!({}));
}

#[test]
fn replacement_preserves_prefix_suffix_and_inherits_inserted_style() {
    let rich = apply_range(element(text_element()), 0, 3, RunStyle { bold: Some(true), ..Default::default() }).unwrap();
    let rich = apply_range(rich, 4, 11, RunStyle { italic: Some(true), ..Default::default() }).unwrap();
    let replaced = replace_text_content(rich, "日本X😀 English".into()).unwrap();
    let result = value(replaced.clone());
    assert_eq!(result["format"]["paragraphs"][0]["runs"][0]["text"], "日本X😀");
    assert_eq!(result["format"]["paragraphs"][0]["runs"][0]["style"]["bold"], true);
    assert_eq!(result["format"]["paragraphs"][0]["runs"][2]["text"], "English");
    assert_eq!(result["format"]["paragraphs"][0]["runs"][2]["style"]["italic"], true);
    let cleared = replace_text_content(replaced, String::new()).unwrap();
    assert_eq!(value(cleared.clone())["text"], "");
    assert!(validate_element(&cleared).is_ok());
    let inserted = replace_text_content(cleared, "新\n文\n".into()).unwrap();
    assert!(validate_element(&inserted).is_ok());
    assert_eq!(value(inserted)["format"]["paragraphs"].as_array().unwrap().len(), 3);
}

#[test]
fn empty_and_legacy_noops_do_not_add_paragraphs() {
    let original = element(text_element());
    assert_eq!(value(apply_range(original.clone(), 0, 0, RunStyle { bold: Some(true), ..Default::default() }).unwrap()), value(original.clone()));
    assert_eq!(value(replace_text_content(original.clone(), "日本😀 English".into()).unwrap()), value(original));
    let mut empty = text_element(); empty["text"] = json!("");
    assert_eq!(value(replace_text_content(element(empty.clone()), String::new()).unwrap()), value(element(empty)));
}

#[test]
fn invalid_styles_ranges_and_plain_rich_mismatches_reject() {
    let original = element(text_element());
    assert!(apply_range(original.clone(), 3, 2, RunStyle::default()).is_err());
    assert!(apply_range(original.clone(), 0, usize::MAX, RunStyle::default()).is_err());
    for style in [RunStyle { font_size: Some(f64::NAN), ..Default::default() }, RunStyle { font_size: Some(-1.0), ..Default::default() }, RunStyle { highlight: Some("bad".into()), ..Default::default() }, RunStyle { baseline: Some(100001), ..Default::default() }, RunStyle { font_family: Some("@unknown".into()), ..Default::default() }, RunStyle { language: Some("en\nUS".into()), ..Default::default() }] {
        assert!(apply_range(original.clone(), 0, 1, style).is_err());
    }
    let mut mismatched = text_element(); mismatched["format"] = json!({"paragraphs":[{"runs":[{"text":"different"}]}]});
    assert!(validate_element(&element(mismatched.clone())).is_err());
    assert!(replace_text_content(element(mismatched), "replacement".into()).is_err());
    for properties in [json!({"number_start":0,"bullet":"numbered"}), json!({"number_start":1}), json!({"margin_left":-1}), json!({"level":9}), json!({"line_spacing":{"kind":"percent","value":0}}), json!({"tabs":[{"position":10},{"position":5}]})] {
        let mut input = text_element(); input["format"] = json!({"paragraphs":[properties]});
        assert!(serde_json::from_value::<Element>(input).is_err());
    }
}

fn export_deck(input: Value) -> Vec<u8> {
    let exported = execute_request(json!({"op":"export","deck":input})).unwrap();
    STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()
}

fn open(bytes: &[u8]) -> Value {
    execute_request(json!({"op":"open_presentation","id":"rich-native","base64":STANDARD.encode(bytes)})).unwrap()["document"].clone()
}

fn transact(document: &Value, replacement: Value) -> aislide_core::Result<Value> {
    execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck/slides/0/elements/0","value":replacement}]}}))
}

fn export_document(document: &Value) -> Vec<u8> {
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()
}

#[test]
fn native_range_edit_replacement_and_undo_are_real_roundtrips() {
    let rich = apply_range(element(text_element()), 0, 3, RunStyle { bold: Some(true), ..Default::default() }).unwrap();
    let bytes = export_deck(deck(value(rich)));
    let document = open(&bytes);
    assert_eq!(export_document(&document), bytes);
    let current = element(document["deck"]["slides"][0]["elements"][0].clone());
    let next = apply_range(current, 1, 6, RunStyle { highlight: Some("@accent2".into()), baseline: Some(30000), ..Default::default() }).unwrap();
    let next = replace_text_content(next, "日本😀 Excellent".into()).unwrap();
    let changed = transact(&document, value(next)).unwrap();
    let saved = export_document(&changed["document"]);
    let reopened = open(&saved);
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["text"], "日本😀 Excellent");
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"][1]["style"]["highlight"], "@accent2");
    let old_package = Package::open(bytes.clone()).unwrap(); let new_package = Package::open(saved).unwrap();
    for (path, content) in old_package.parts().iter().filter(|(path, _)| path.as_str() != "ppt/slides/slide1.xml" && !path.starts_with("customXml/")) { assert_eq!(new_package.part(path).unwrap(), content, "unrelated part {path}"); }
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], document["hash"]);
    assert_eq!(export_document(&undone["document"]), bytes);
}

#[test]
fn paragraph_properties_roundtrip_and_edit_without_flattening() {
    let mut input = text_element(); input["text"] = json!("One\n二\n");
    input["format"] = json!({"paragraphs":[
        {"alignment":"right","bullet":"numbered","numbering":"romanUcPeriod","number_start":4,"level":2,"margin_left":400000,"indent":-200000,"line_spacing":{"kind":"percent","value":125000},"space_before":{"kind":"points","value":600},"space_after":{"kind":"percent","value":50000},"tabs":[{"position":800000,"alignment":"decimal"}],"runs":[{"text":"One","style":{"language":"en-US"}}]},
        {"alignment":"center","bullet":"bullet","bullet_character":"◆","line_spacing":{"kind":"points","value":2400},"runs":[{"text":"二","style":{"font_size":32,"font_family":"Yu Gothic","color":"@accent1","underline":true}}]},
        {"runs":[{"text":"","style":{"italic":true}}]}
    ]});
    let document = open(&export_deck(deck(input)));
    let current = &document["deck"]["slides"][0]["elements"][0];
    let properties = &current["format"]["paragraphs"][0];
    assert_eq!(properties["number_start"], 4); assert_eq!(properties["level"], 2);
    assert_eq!(properties["indent"], -200000); assert_eq!(properties["tabs"][0]["alignment"], "decimal");
    let replaced = replace_text_content(element(current.clone()), "One\n日本\n".into()).unwrap();
    let changed = transact(&document, value(replaced)).unwrap();
    let reopened = open(&export_document(&changed["document"]));
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0], *properties);
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["text"], "One\n日本\n");
}

/// A line that goes on with the paragraph before it is a line break of that paragraph in the file, and comes back as one.
#[test]
fn a_line_break_is_written_into_its_paragraph() {
    let broken = |lines: Value| {
        let mut input = text_element();
        input["text"] = json!(lines.as_array().unwrap().iter().map(|line| line["runs"].as_array().unwrap().iter().map(|run| run["text"].as_str().unwrap()).collect::<String>()).collect::<Vec<_>>().join("\n"));
        input["format"] = json!({"paragraphs":lines});
        input
    };
    let after = json!({"kind":"points","value":600});
    let list = json!([
        {"bullet":"numbered","space_after":after,"runs":[{"text":"One"}]},
        {"continued":true,"runs":[{"text":"goes "},{"text":"on","style":{"bold":true}}]},
        {"continued":true,"runs":[{"text":""}]},
        {"bullet":"numbered","space_after":after,"runs":[{"text":"Two"}]}
    ]);
    let bytes = export_deck(deck(broken(list.clone())));
    let package = Package::open(bytes.clone()).unwrap();
    let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let body = xml.descendants().find(|node| node.tag_name().name() == "txBody").unwrap();
    let parts: Vec<Vec<&str>> = body.children().filter(|node| node.tag_name().name() == "p").map(|node| node.children().map(|node| if node.tag_name().name() == "r" { node.descendants().find_map(|node| node.text()).unwrap_or("") } else { node.tag_name().name() }).collect()).collect();
    assert_eq!(parts, [vec!["pPr", "One", "br", "goes ", "on", "br", "", "endParaRPr"], vec!["pPr", "Two", "endParaRPr"]]);
    let document = open(&bytes);
    let element = document["deck"]["slides"][0]["elements"][0].clone();
    assert_eq!(element["text"], "One\ngoes on\n\nTwo");
    assert_eq!(element["format"]["paragraphs"].as_array().unwrap().iter().map(|line| line["continued"] == true).collect::<Vec<_>>(), [false, true, true, false]);
    let picture = |element: &Value| execute_request(json!({"op":"render_element_preview","element":element})).unwrap()["svg"].clone();
    assert_eq!(picture(&broken(list.clone())), picture(&element));
    assert_eq!(export_document(&document), bytes);
    // An edit of the words keeps the lines together. A line that is added is a paragraph of its own, as in every other text.
    let write = |text: &str| {
        let changed = transact(&document, value(replace_text_content(self::element(element.clone()), text.into()).unwrap())).unwrap()["document"].clone();
        let reopened = open(&export_document(&changed))["deck"]["slides"][0]["elements"][0].clone();
        assert_eq!(picture(&reopened), picture(&changed["deck"]["slides"][0]["elements"][0]), "{text}");
        assert_eq!(reopened["text"], text);
        reopened["format"]["paragraphs"].as_array().unwrap().iter().map(|line| if line["continued"] == true { '-' } else { '1' }).collect::<String>()
    };
    assert_eq!(write("One\nmoves on\n\nTwo"), "1--1");
    assert_eq!(write("One\ngoes on\n\nTwo\nThree"), "1--11");
    // The words went behind the break, and what stood there starts a paragraph.
    assert_eq!(write("One\nand more\ngoes on\n\nTwo"), "1-1-1");
    assert_eq!(write("goes on\n\nTwo"), "1-1");
    // The number of a slide can stand behind a break, and beside an empty line.
    let field = json!({"id":"{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}","kind":"slidenum"});
    let numbered = broken(json!([{"runs":[{"text":"Page"}]},{"continued":true,"runs":[{"text":"1","style":{"bold":true},"field":field}]},{"continued":true,"runs":[{"text":""}]},{"runs":[{"text":""}]}]));
    let bytes = export_deck(deck(numbered.clone()));
    let document = open(&bytes);
    let element = &document["deck"]["slides"][0]["elements"][0];
    assert_eq!((picture(element), &element["format"]["paragraphs"][1]["runs"][0]["field"]), (picture(&numbered), &field));
    assert_eq!(export_document(&document), bytes);
    // What cannot be written is refused.
    let refused = |element: Value| execute_request(json!({"op":"export","deck":deck(element)})).unwrap_err().to_string();
    let first = refused(broken(json!([{"continued":true,"runs":[{"text":"One"}]}])));
    assert!(first.contains("continued"), "{first}");
    let table = json!({"type":"table","id":"table-1","x":40,"y":40,"width":600,"height":200,"rows":[["One\nmore"]],"font_size":16,"format":{"cells":[{"row":0,"column":0,"style":{"text_format":{"paragraphs":[{"runs":[{"text":"One"}]},{"continued":true,"runs":[{"text":"more"}]}]}}}]}});
    let cell = refused(table);
    assert!(cell.contains("table cells"), "{cell}");
}

#[test]
fn a_bullet_keeps_its_own_color_through_saving_editing_and_the_format_painter() {
    let mut input = text_element(); input["text"] = json!("One\nTwo\nThree");
    input["format"] = json!({"paragraphs":[
        {"bullet":"bullet","bullet_color":"@accent2","line_spacing":{"kind":"percent","value":125000},"runs":[{"text":"One"}]},
        {"bullet":"numbered","bullet_color":"AA3300","runs":[{"text":"Two"}]},
        {"bullet":"bullet","runs":[{"text":"Three"}]}
    ]});
    let bytes = export_deck(deck(input.clone()));
    // PowerPoint repairs a file whose paragraph properties come in another order than spacing, color, bullet.
    let package = Package::open(bytes.clone()).unwrap();
    let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let names: Vec<Vec<&str>> = xml.descendants().filter(|node| node.tag_name().name() == "pPr").map(|node| node.children().map(|child| child.tag_name().name()).filter(|name| ["lnSpc", "buClr", "buChar", "buAutoNum"].contains(name)).collect()).collect();
    assert_eq!(names[names.len() - 3..], [vec!["lnSpc", "buClr", "buChar"], vec!["lnSpc", "buClr", "buAutoNum"], vec!["lnSpc", "buChar"]]);

    let colors = |document: &Value, id: &str| -> Vec<Value> {
        let elements = document["deck"]["slides"][0]["elements"].as_array().unwrap();
        elements.iter().find(|element| element["id"] == id).unwrap()["format"]["paragraphs"].as_array().unwrap().iter().map(|paragraph| paragraph["bullet_color"].clone()).collect()
    };
    let document = open(&bytes);
    assert_eq!(colors(&document, "text-1"), [json!("@accent2"), json!("AA3300"), Value::Null]);
    let current = element(document["deck"]["slides"][0]["elements"][0].clone());
    let changed = transact(&document, value(replace_text_content(current, "One\nTwo more\nThree".into()).unwrap())).unwrap();
    let reopened = open(&export_document(&changed["document"]));
    assert_eq!(colors(&reopened, "text-1"), [json!("@accent2"), json!("AA3300"), Value::Null]);

    let mut both = deck(input);
    let mut plain = text_element(); plain["id"] = json!("text-2"); plain["text"] = json!("Target");
    both["slides"][0]["elements"].as_array_mut().unwrap().push(plain);
    let document = execute_request(json!({"op":"new_document","id":"painter","deck":both})).unwrap();
    let style = execute_request(json!({"op":"copy_format","document":document,"slide_id":"slide-1","id":"text-1","paragraph_index":0,"run_index":0})).unwrap();
    let painted = execute_request(json!({"op":"apply_format","document":document,"expected_revision":0,"slide_id":"slide-1","ids":["text-2"],"style":style})).unwrap();
    assert_eq!(colors(&painted["document"], "text-2"), [json!("@accent2")]);

    for color in ["red", "@accent9"] {
        let mut invalid = text_element();
        invalid["format"] = json!({"paragraphs":[{"bullet":"bullet","bullet_color":color,"runs":[{"text":invalid["text"]}]}]});
        assert!(execute_request(json!({"op":"export","deck":deck(invalid)})).is_err(), "{color}");
    }
}

#[test]
fn a_bullet_color_with_a_change_of_its_own_stays_in_the_file() {
    for (shade, shown) in [("<a:buClr><a:schemeClr val='accent1'><a:lumMod val='75000'/></a:schemeClr></a:buClr>", json!("065F56")), ("<a:buClrTx/>", Value::Null)] {
        let bytes = body_fixture(&format!("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr>{shade}<a:buChar char='•'/></a:pPr><a:r><a:rPr lang='en-US'/><a:t>Lorem ipsum</a:t></a:r></a:p></p:txBody>"));
        let document = open(&bytes);
        // The deck has the color with its change. Only the file knows how it is made.
        assert_eq!(document["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["bullet_color"], shown, "{shade}");
        // The frame of the text can still be changed, and the color is still there afterwards.
        let mut moved = document["deck"]["slides"][0]["elements"][0].clone();
        moved["x"] = json!(80);
        let saved = Package::open(export_document(&transact(&document, moved).unwrap()["document"])).unwrap();
        assert!(saved.text("ppt/slides/slide1.xml").unwrap().contains(shade), "{shade}");
    }
}

fn body_fixture(body: &str) -> Vec<u8> {
    let mut package = Package::open(export_deck(deck(text_element()))).unwrap();
    let path = "ppt/slides/slide1.xml"; let mut xml = package.text(path).unwrap().to_owned();
    let parsed = roxmltree::Document::parse(&xml).unwrap();
    let range = parsed.descendants().find(|node| node.tag_name().name() == "txBody").unwrap().range();
    xml.replace_range(range, body); package.replace_part(path, xml.into_bytes()).unwrap(); package.save().unwrap()
}

#[test]
fn native_office_proofing_flags_do_not_block_rich_replacement() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang='en-US' err='1' dirty='1'/><a:t>Lorem ipsum dolor</a:t></a:r></a:p></p:txBody>");
    let document = open(&bytes);
    assert_eq!(export_document(&document), bytes);
    let changed = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
        {"op":"set_rich_text","slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[{"text":"Updated wording","style":{"bold":true,"language":"en-US"}}]}]}
    ]})).expect("Office proofing flags must not reject a supported rich-text replacement");
    let saved = export_document(&changed["document"]);
    let package = Package::open(saved.clone()).unwrap();
    let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert!(xml.descendants().filter(|node| node.tag_name().name() == "rPr").all(|node| node.attribute("err").is_none()));
    assert_eq!(open(&saved)["deck"]["slides"][0]["elements"][0]["text"], "Updated wording");
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    assert_eq!(export_document(&undone["document"]), bytes);
}

#[test]
fn native_office_alternative_language_survives_rich_edits() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang='en-US' altLang='ja-JP'/><a:t>Lorem ipsum</a:t></a:r></a:p></p:txBody>");
    let document = open(&bytes);
    assert_eq!(export_document(&document), bytes);
    let current = element(document["deck"]["slides"][0]["elements"][0].clone());
    let next = apply_range(current, 0, 5, RunStyle { bold: Some(true), ..Default::default() }).unwrap();
    let changed = transact(&document, value(next)).expect("Office alternative language must not reject a supported rich-text edit");
    let saved = export_document(&changed["document"]);
    let package = Package::open(saved.clone()).unwrap();
    let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let runs: Vec<_> = xml.descendants().filter(|node| node.tag_name().name() == "rPr").collect();
    assert!(!runs.is_empty());
    assert!(runs.iter().all(|node| node.attribute("altLang") == Some("ja-JP")));
    let reopened = open(&saved);
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["text"], "Lorem ipsum");
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    assert_eq!(export_document(&undone["document"]), bytes);
}

#[test]
fn native_office_alternative_language_and_end_properties_survive_two_edit_cycles() {
    let bytes = body_fixture("<p:txBody><a:bodyPr lIns='100'/><a:lstStyle/><a:p><a:r><a:rPr lang='en-US' altLang='ja-JP'/><a:t>Lorem ipsum</a:t></a:r><a:endParaRPr lang='fr-FR' altLang='ja-JP' sz='3300' baseline='-10000'/></a:p></p:txBody>");
    let original = open(&bytes);
    assert_eq!(export_document(&original), bytes);
    let mut document = original.clone();
    let mut source = bytes.clone();
    for style in [RunStyle { bold: Some(true), ..Default::default() }, RunStyle { italic: Some(true), ..Default::default() }] {
        let current = element(document["deck"]["slides"][0]["elements"][0].clone());
        let next = apply_range(current, 0, 5, style).unwrap();
        let changed = transact(&document, value(next)).expect("rich editing must remain valid after export and reopen");
        let saved = export_document(&changed["document"]);
        let package = Package::open(saved.clone()).unwrap();
        let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
        let runs: Vec<_> = xml.descendants().filter(|node| node.tag_name().name() == "rPr").collect();
        assert!(!runs.is_empty());
        assert!(runs.iter().all(|node| node.attribute("altLang") == Some("ja-JP")));
        let ends: Vec<_> = xml.descendants().filter(|node| node.tag_name().name() == "endParaRPr").collect();
        assert_eq!(ends.len(), 1);
        for (name, expected) in [("lang", "fr-FR"), ("altLang", "ja-JP"), ("sz", "3300"), ("baseline", "-10000")] {
            assert_eq!(ends[0].attribute(name), Some(expected), "{name}");
        }
        let old_package = Package::open(source.clone()).unwrap();
        for (path, content) in old_package.parts().iter().filter(|(path, _)| path.as_str() != "ppt/slides/slide1.xml" && !path.starts_with("customXml/")) {
            assert_eq!(package.part(path).unwrap(), content, "unrelated part {path}");
        }
        let reopened = open(&saved);
        assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["text"], "Lorem ipsum");
        assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"][0]["style"]["bold"], true);
        assert_eq!(export_document(&reopened), saved);
        assert_eq!(export_document(&document), source);
        let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"], document["hash"]);
        assert_eq!(export_document(&undone["document"]), source);
        document = reopened; source = saved;
    }
    assert_eq!(export_document(&original), bytes);
}

#[test]
fn native_office_alternative_language_survives_paragraph_replacement() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang='en-US' altLang='ja-JP'/><a:t>Lorem </a:t></a:r><a:r><a:rPr lang='fr-FR' altLang='ja-JP'/><a:t>ipsum</a:t></a:r></a:p></p:txBody>");
    let document = open(&bytes);
    for (replacement, expected) in [
        (json!({"runs":[{"text":"New ","style":{"bold":true}},{"text":"title","style":{"italic":true}}]}), ["ja-JP", "ja-JP"]),
        (json!({"runs":[{"text":"New ","style":{"alternative_language":"ko-KR"}},{"text":"title"}]}), ["ko-KR", "ja-JP"]),
        (json!({"runs":[{"text":"New ","style":{"alternative_language":"ko-KR"}},{"text":"title","style":{"alternative_language":"de-DE"}}]}), ["ko-KR", "de-DE"]),
    ] {
        let changed = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[replacement]})).unwrap();
        let saved = export_document(&changed["document"]);
        let package = Package::open(saved.clone()).unwrap();
        let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
        let languages: Vec<_> = xml.descendants().filter(|node| node.tag_name().name() == "rPr").map(|node| node.attribute("altLang").unwrap()).collect();
        assert_eq!(languages, expected);
        let reopened = open(&saved);
        assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["text"], "New title");
        for (index, language) in expected.iter().enumerate() {
            assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"][index]["style"]["alternative_language"], *language);
        }
        let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"], document["hash"]);
        assert_eq!(export_document(&undone["document"]), bytes);
    }
    assert_eq!(export_document(&document), bytes);
}

#[test]
fn review19_mixed_office_languages_inherit_alternatives_from_unique_primary_language() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang='en-US' altLang='ja-JP'/><a:t>Azure </a:t></a:r><a:r><a:rPr lang='ja-JP' altLang='en-US'/><a:t>\u{306e}\u{5c0e}\u{5165}</a:t></a:r></a:p></p:txBody>");
    let document = open(&bytes);
    for batch in [false, true] {
        let paragraphs = json!([{"runs":[{"text":"Azure ","style":{"language":"en-US","bold":true}},{"text":"\u{306e}\u{66f4}\u{65b0}","style":{"language":"ja-JP"}}]}]);
        let request = if batch { json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"set_rich_text","slide_id":"slide-1","id":"text-1","paragraphs":paragraphs}]}) }
            else { json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":paragraphs}) };
        let changed = execute_request(request).unwrap();
        let reopened = open(&export_document(&changed["document"]));
        let runs = &reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"];
        assert_eq!(runs[0]["style"]["alternative_language"], "ja-JP");
        assert_eq!(runs[1]["style"]["alternative_language"], "en-US");
        assert_eq!(runs[0]["style"]["language"], "en-US");
        assert_eq!(runs[1]["style"]["language"], "ja-JP");
        let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(export_document(&undone["document"]), bytes);
    }
    for style in [json!({}), json!({"language":"de-DE"})] {
        let error = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[{"text":"Changed","style":style}]}]})).unwrap_err().to_string();
        for pair in ["(en-US, ja-JP)", "(ja-JP, en-US)"] { assert!(error.contains(pair), "{error}"); }
        assert!(error.len() < 2048, "diagnostics must stay bounded");
    }
    let explicit = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[{"text":"Changed","style":{"language":"en-US","alternative_language":"ko-KR"}}]}]})).unwrap();
    assert_eq!(open(&export_document(&explicit["document"]))["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"][0]["style"]["alternative_language"], "ko-KR");
    assert_eq!(export_document(&document), bytes);
}

#[test]
fn review19_alternative_language_mapping_ignores_tag_case_and_preserves_source_spelling() {
    for (body, style, expected) in [
        ("<a:r><a:rPr lang='en-US' altLang='ja-JP'/><a:t>First</a:t></a:r><a:r><a:rPr lang='EN-us' altLang='JA-jp'/><a:t>Second</a:t></a:r>", json!({}), "ja-JP"),
        ("<a:r><a:rPr lang='en-US' altLang='ja-JP'/><a:t>First</a:t></a:r><a:r><a:rPr lang='ja-JP' altLang='en-US'/><a:t>Second</a:t></a:r><a:r><a:rPr lang='JA-jp' altLang='EN-us'/><a:t>Third</a:t></a:r>", json!({"language":"ja-jp"}), "en-US"),
    ] {
        let bytes = body_fixture(&format!("<p:txBody><a:bodyPr/><a:lstStyle/><a:p>{body}</a:p></p:txBody>"));
        let document = open(&bytes);
        let changed = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[{"text":"Changed","style":style}]}]})).unwrap();
        let reopened = open(&export_document(&changed["document"]));
        assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"][0]["style"]["alternative_language"], expected);
        assert_eq!(export_document(&document), bytes);
    }
}

#[test]
fn native_office_mixed_alternative_languages_require_every_replacement_run_to_be_explicit() {
    for second_language in ["altLang='ko-KR'", ""] {
        let bytes = body_fixture(&format!("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang='en-US' altLang='ja-JP'/><a:t>First</a:t></a:r><a:r><a:rPr lang='en-US' {second_language}/><a:t>Second</a:t></a:r></a:p></p:txBody>"));
        let document = open(&bytes);
        let paragraphs = &document["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"];
        let unchanged = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":paragraphs})).unwrap();
        assert_eq!(export_document(&unchanged["document"]), bytes);
        for runs in [
            json!([{"text":"New title"}]),
            json!([{"text":"New title","style":{"language":"en-US"}}]),
            json!([{"text":"New ","style":{"alternative_language":"de-DE"}},{"text":"title"}]),
            json!([{"text":"New "},{"text":"title","style":{"alternative_language":"de-DE"}}]),
        ] {
            let error = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":runs}]})).unwrap_err();
            assert!(matches!(error, aislide_core::Error::Unsupported(_)), "{error}");
            assert!(error.to_string().contains("mixed native alternative languages require explicit alternative_language"), "{error}");
            assert_eq!(export_document(&document), bytes);
        }
        let changed = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[
            {"text":"New ","style":{"alternative_language":"de-DE"}},
            {"text":"title","style":{"alternative_language":"es-ES"}}
        ]}]})).unwrap();
        let reopened = open(&export_document(&changed["document"]));
        let runs = &reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"];
        assert_eq!(runs.as_array().unwrap().len(), 2);
        assert_eq!(runs[0]["style"]["alternative_language"], "de-DE");
        assert_eq!(runs[1]["style"]["alternative_language"], "es-ES");
        let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(export_document(&undone["document"]), bytes);
        assert_eq!(export_document(&document), bytes);
    }
}

#[test]
fn native_office_rich_edits_clear_only_modified_paragraph_end_proofing_flags() {
    let untouched = "<a:p><a:r><a:rPr lang='en-US' altLang='ja-JP' err='1' dirty='0'/><a:t>Untouched</a:t></a:r><a:endParaRPr lang='de-DE' altLang='ko-KR' sz='2400' err='0' dirty='1'/></a:p>";
    let bytes = body_fixture(&format!("<p:txBody><a:bodyPr lIns='100'/><a:lstStyle/><a:p><a:r><a:rPr lang='en-US' altLang='ja-JP' err='1' dirty='1'/><a:t>Lorem ipsum</a:t></a:r><a:endParaRPr lang='fr-FR' altLang='ja-JP' sz='3300' baseline='-10000' i='1' err='1' dirty='0'/></a:p>{untouched}</p:txBody>"));
    let document = open(&bytes);
    assert_eq!(export_document(&document), bytes);
    for text_changed in [false, true] {
        let mut paragraphs = document["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"].clone();
        if text_changed { paragraphs[0]["runs"][0]["text"] = json!("Edited wording"); }
        else { paragraphs[0]["runs"][0]["style"]["bold"] = json!(true); }
        let changed = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":paragraphs})).unwrap();
        let saved = export_document(&changed["document"]);
        let package = Package::open(saved.clone()).unwrap();
        let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
        let ends: Vec<_> = xml.descendants().filter(|node| node.tag_name().name() == "endParaRPr").collect();
        assert_eq!(ends.len(), 2);
        for name in ["err", "dirty"] { assert_eq!(ends[0].attribute(name), None, "modified paragraph end {name}"); }
        for (name, expected) in [("lang", "fr-FR"), ("altLang", "ja-JP"), ("sz", "3300"), ("baseline", "-10000"), ("i", "1")] {
            assert_eq!(ends[0].attribute(name), Some(expected), "preserved paragraph end {name}");
        }
        assert_eq!(ends[1].attribute("err"), Some("0"));
        assert_eq!(ends[1].attribute("dirty"), Some("1"));
        assert!(package.text("ppt/slides/slide1.xml").unwrap().contains(untouched));
        assert!(package.text("ppt/slides/slide1.xml").unwrap().contains("lIns='100'"));
        let reopened = open(&saved);
        assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["text"], if text_changed { "Edited wording\nUntouched" } else { "Lorem ipsum\nUntouched" });
        let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(export_document(&undone["document"]), bytes);
        assert_eq!(export_document(&document), bytes);
    }
}

#[test]
fn native_office_batch_error_identifies_operation_element_and_attribute() {
    let mut source = deck(text_element());
    let mut second = text_element(); second["id"] = json!("blocked-text");
    source["slides"][0]["elements"].as_array_mut().unwrap().push(second);
    let mut package = Package::open(export_deck(source)).unwrap();
    let mut xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
    let parsed = roxmltree::Document::parse(&xml).unwrap();
    let position = parsed.descendants().filter(|node| node.tag_name().name() == "r").last().unwrap().range().end;
    xml.insert_str(position, r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"/></a14:m>"#);
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let document = open(&bytes);
    let error = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
        {"op":"set_rich_text","slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[{"text":"First update"}]}]},
        {"op":"set_rich_text","slide_id":"slide-1","id":"blocked-text","paragraphs":[{"runs":[{"text":"Blocked update"}]}]}
    ]})).unwrap_err().to_string();
    for expected in ["operation 2", "slide-1", "blocked-text", "a:m"] { assert!(error.contains(expected), "{expected}: {error}"); }
    assert_eq!(export_document(&document), bytes);
}

#[test]
fn native_office_noop_keeps_unrepresented_styles_byte_identical() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr b='1' kern='1200'/><a:t>First</a:t></a:r><a:r><a:rPr i='1'/><a:t>Second</a:t></a:r></a:p></p:txBody>");
    let document = open(&bytes);
    let paragraphs = &document["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"];
    assert!(paragraphs.is_array());
    let unchanged = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
        {"op":"set_rich_text","slide_id":"slide-1","id":"text-1","paragraphs":paragraphs}
    ]})).unwrap();
    assert_eq!(export_document(&unchanged["document"]), bytes);
}

#[test]
fn native_office_table_cell_retains_alternative_language_on_text_edit() {
    let table = json!({"type":"table","id":"table-1","x":40,"y":100,"width":600,"height":160,"rows":[["Before"]],"font_size":24});
    let mut package = Package::open(export_deck(deck(table))).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen("<a:rPr ", "<a:rPr altLang='ja-JP' err='1' ", 1);
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let document = open(&bytes);
    let current = element(document["deck"]["slides"][0]["elements"][0].clone());
    let edited = aislide_core::table_format::replace_cell_text(current, 0, 0, "After".into()).unwrap();
    let changed = transact(&document, value(edited)).unwrap();
    let saved = export_document(&changed["document"]);
    let reopened = open(&saved);
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["rows"][0][0], "After");
    let package = Package::open(saved).unwrap();
    let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert!(xml.descendants().filter(|node| node.tag_name().name() == "rPr").all(|node| node.attribute("altLang") == Some("ja-JP") && node.attribute("err").is_none()));
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    assert_eq!(export_document(&undone["document"]), bytes);
}

#[test]
fn fields_and_unknown_styles_preserve_original_and_reject_lossy_edits() {
    // A text that takes a part of its style from its master is written value by value (issue #168): what the model does not have stays with both
    // halves of the run.
    for (content, kept) in [
        ("<a:r><a:rPr kumimoji='1'/><a:t>unknown</a:t></a:r>", "kumimoji='1'"),
        ("<a:r><a:rPr u='dbl'/><a:t>double underline</a:t></a:r>", "u='dbl'"),
        ("<a:r><a:rPr><a:latin typeface='Arial'/></a:rPr><a:t>partial font</a:t></a:r>", "<a:latin typeface='Arial'/>"),
        ("<a:r><a:rPr><a:solidFill><a:srgbClr val='000000'><a:alpha val='50000'/></a:srgbClr></a:solidFill></a:rPr><a:t>transparent</a:t></a:r>", "<a:solidFill><a:srgbClr val='000000'><a:alpha val='50000'/></a:srgbClr></a:solidFill>"),
    ] {
        let bytes = body_fixture(&format!("<p:txBody><a:bodyPr/><a:lstStyle/><a:p>{content}</a:p></p:txBody>"));
        let document = open(&bytes); assert_eq!(export_document(&document), bytes);
        let current = element(document["deck"]["slides"][0]["elements"][0].clone());
        let edited = apply_range(current, 0, 1, RunStyle { bold: Some(true), ..Default::default() }).unwrap();
        let package = Package::open(export_document(&transact(&document, value(edited)).unwrap()["document"])).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap();
        assert_eq!(xml.matches("<a:r>").count(), 2, "{xml}");
        assert_eq!(xml.matches(kept).count(), 2, "{xml}");
        // The first half is bold, and nothing else is new.
        assert_eq!(xml.matches(" b=\"1\"").count(), 1, "{xml}");
        let body = &xml[xml.find("<p:txBody>").unwrap()..xml.find("</p:txBody>").unwrap()];
        for other in ["sz=", " i=", "algn=", "lnSpc", "buNone"] { assert!(!body.contains(other), "{other}: {body}"); }
        assert_eq!(export_document(&document), bytes);
    }
}

/// The number of a slide is a field. It takes another look like any text and stays a field, and its words are not for an edit to write.
#[test]
fn a_field_takes_another_look_and_no_other_words() {
    let field = "<a:fld id='{00000000-0000-0000-0000-000000000001}' type='slidenum'><a:rPr/><a:t>7</a:t></a:fld>";
    let bytes = body_fixture(&format!("<p:txBody><a:bodyPr/><a:lstStyle/><a:p>{field}</a:p></p:txBody>"));
    let document = open(&bytes);
    assert_eq!(export_document(&document), bytes);
    let current = document["deck"]["slides"][0]["elements"][0].clone();
    let edited = apply_range(element(current.clone()), 0, 1, RunStyle { bold: Some(true), ..Default::default() }).unwrap();
    let saved = export_document(&transact(&document, value(edited)).unwrap()["document"]);
    let xml = Package::open(saved.clone()).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
    let body = roxmltree::Document::parse(&xml).unwrap();
    let written = body.descendants().find(|node| node.tag_name().name() == "fld").unwrap();
    assert_eq!((written.attribute("id"), written.attribute("type")), (Some("{00000000-0000-0000-0000-000000000001}"), Some("slidenum")));
    let look = written.children().find(|node| node.tag_name().name() == "rPr").unwrap();
    assert_eq!((look.attribute("b"), written.descendants().find(|node| node.tag_name().name() == "t").and_then(|node| node.text())), (Some("1"), Some("7")));
    let again = open(&saved)["deck"]["slides"][0]["elements"][0].clone();
    assert_eq!(again["format"]["paragraphs"][0]["runs"][0]["field"], current["format"]["paragraphs"][0]["runs"][0]["field"]);
    let mut other = current;
    other["text"] = json!("8");
    other["format"]["paragraphs"][0]["runs"][0]["text"] = json!("8");
    other["format"]["paragraphs"][0]["runs"][0].as_object_mut().unwrap().remove("field");
    assert!(matches!(transact(&document, other), Err(aislide_core::Error::Unsupported(_))));
    assert_eq!(export_document(&document), bytes);
}

#[test]
fn simple_uniform_native_frame_stays_legacy_and_byte_identical() {
    let bytes = export_deck(deck(text_element())); let document = open(&bytes);
    assert!(document["deck"]["slides"][0]["elements"][0]["format"].get("paragraphs").is_none());
    assert_eq!(export_document(&document), bytes);
}

#[test]
fn rich_measurement_uses_run_sizes_and_reports_missing_glyphs() {
    let mut input = text_element(); input["text"] = json!("Small BIG"); input["height"] = json!(45);
    let rich = apply_range(element(input), 6, 9, RunStyle { font_size: Some(120.0), ..Default::default() }).unwrap();
    let measured = execute_request(json!({"op":"measure_layout","deck":deck(value(rich))})).unwrap();
    assert_eq!(measured["measurements"][0]["overflow"], true);
    assert!(measured["measurements"][0]["measured_height"].as_f64().unwrap() >= 120.0);
    let mut input = text_element(); input["text"] = json!("a\u{10ffff}");
    let rich = apply_range(element(input), 1, 2, RunStyle { font_family: Some("No Such AISlide Font".into()), ..Default::default() }).unwrap();
    let measured = execute_request(json!({"op":"measure_layout","deck":deck(value(rich))})).unwrap();
    assert!(measured["measurements"][0]["missing_glyphs"].as_u64().unwrap() > 0);
    assert_eq!(measured["office_parity_verified"], false);
}

#[test]
fn rich_rendering_uses_actual_run_sizes_not_larger_frame_defaults() {
    let mut input = text_element();
    input["text"] = json!("First line\nSecond line");
    input["width"] = json!(260);
    input["height"] = json!(40);
    input["format"] = json!({"paragraphs":[
        {"runs":[{"text":"First line","style":{"font_size":12}}]},
        {"runs":[{"text":"Second line","style":{"font_size":12}}]}
    ]});
    let source = deck(input.clone());
    let measured = execute_request(json!({"op":"measure_layout","deck":source})).unwrap();
    assert_eq!(measured["measurements"][0]["overflow"], false);
    assert!((measured["measurements"][0]["measured_height"].as_f64().unwrap() - 27.6).abs() < 0.01);
    let preview = execute_request(json!({"op":"render_element_preview","element":input})).unwrap();
    assert!(!preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "TEXT_OVERFLOW"), "{preview}");
}

/// A percentage counts in single lines of 1.2 times the text size: two lines of 24px at 115% need 66.24px, and not 55.2px.
#[test]
fn issue169_two_lines_at_115_overflow_55px() {
    for (height, overflow) in [(55.2, true), (66.24, false)] {
        let mut input = text_element();
        input["text"] = json!("One\nTwo");
        input["height"] = json!(height);
        let lines = ["One", "Two"].map(|text| json!({"line_spacing":{"kind":"percent","value":115000},"runs":[{"text":text}]}));
        input["format"] = json!({"paragraphs":lines});
        let measured = execute_request(json!({"op":"measure_layout","deck":deck(input.clone())})).unwrap();
        assert!((measured["measurements"][0]["measured_height"].as_f64().unwrap() - 66.24).abs() < 0.01, "{measured}");
        assert_eq!(measured["measurements"][0]["overflow"], overflow, "{measured}");
        let preview = execute_request(json!({"op":"render_element_preview","element":input})).unwrap();
        assert_eq!(preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "TEXT_OVERFLOW"), overflow, "{preview}");
    }
}

/// The file of a text without a line spacing says the one that stands for it. When it is opened again, the text says the same or nothing, and has the same lines.
#[test]
fn a_text_without_a_line_spacing_says_it_in_its_file_and_keeps_its_lines() {
    let mut rich = text_element();
    rich["id"] = json!("text-2");
    rich["format"] = json!({"paragraphs":[{"runs":[{"text":rich["text"],"style":{"bold":true}}]}]});
    for input in [text_element(), rich] {
        let bytes = export_deck(deck(input.clone()));
        let xml = Package::open(bytes.clone()).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
        assert_eq!((xml.matches("<a:spcPct ").count(), xml.contains("<a:lnSpc><a:spcPct val=\"95833\"/></a:lnSpc>")), (xml.matches("<a:spcPct val=\"95833\"/>").count(), true), "{xml}");
        let document = open(&bytes);
        let heights: Vec<f64> = [&deck(input), &document["deck"]].into_iter().map(|deck| execute_request(json!({"op":"measure_layout","deck":deck})).unwrap()["measurements"][0]["measured_height"].as_f64().unwrap()).collect();
        assert!(heights.iter().all(|height| (height - 27.6).abs() < 0.001) && heights[0] == heights[1], "{heights:?}");
        let read = &document["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["line_spacing"];
        assert!(read.is_null() || *read == json!({"kind":"percent","value":95833}), "{read}");
        assert_eq!(export_document(&document), bytes);
    }
}

/// Somebody has added a text to a deck of AISlide in PowerPoint. It says nothing about its lines, which are single ones, and other words leave it so.
#[test]
fn a_text_that_somebody_added_in_powerpoint_keeps_its_lines_without_a_word_about_them() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang='en-US'/><a:t>Lorem ipsum</a:t></a:r></a:p></p:txBody>");
    let document = open(&bytes);
    let height = |document: &Value| execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap()["measurements"][0]["measured_height"].as_f64().unwrap();
    assert!((height(&document) - 28.8).abs() < 0.001, "{}", height(&document));
    assert_eq!(export_document(&document), bytes);
    let operation = |operation: Value| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[operation]}})).unwrap()["document"].clone();
    let replaced = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[{"text":"Other words"}]}]})).unwrap()["document"].clone();
    for changed in [operation(json!({"op":"replace","path":"/deck/slides/0/elements/0/text","value":"Other words"})), replaced] {
        let saved = export_document(&changed);
        let xml = Package::open(saved.clone()).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
        assert!(xml.contains("Other words") && !xml.contains("lnSpc"), "{xml}");
        for document in [&changed, &open(&saved)] { assert!((height(document) - 28.8).abs() < 0.001, "{}", height(document)); }
    }
}

/// PowerPoint leaves a text box without words with no more than a size. The words that come into it have single lines, and the file says nothing about them.
#[test]
fn words_in_an_empty_text_box_have_single_lines_without_a_word_about_them() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang='en-US' sz='1800'/></a:p></p:txBody>");
    let document = open(&bytes);
    assert_eq!(export_document(&document), bytes);
    let typed = json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck/slides/0/elements/0/text","value":"Hello"}]}});
    let replaced = json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[{"text":"Hello"}]}]});
    for request in [typed, replaced] {
        let changed = execute_request(request).unwrap()["document"].clone();
        let saved = export_document(&changed);
        let xml = Package::open(saved.clone()).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
        assert!(xml.contains("Hello") && !xml.contains("lnSpc"), "{xml}");
        for document in [&changed, &open(&saved)] {
            let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
            assert!((measured["measurements"][0]["measured_height"].as_f64().unwrap() - 28.8).abs() < 0.001, "{measured}");
        }
    }
}

/// PowerPoint has fitted a text of AISlide into its frame. It leaves its line spacing open as before, and keeps the distance of its lines with other words.
#[test]
fn a_text_of_aislide_that_powerpoint_fits_stays_open() {
    let path = "ppt/slides/slide1.xml";
    let mut package = Package::open(export_deck(deck(text_element()))).unwrap();
    let xml = package.text(path).unwrap().replace("<a:noAutofit/>", "<a:normAutofit/>");
    assert!(xml.contains("<a:normAutofit/>"), "{xml}");
    package.replace_part(path, xml.into_bytes()).unwrap();
    let document = open(&package.save().unwrap());
    let changed = execute_request(json!({"op":"update_paragraphs","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"text-1","paragraphs":[{"runs":[{"text":"Other words"}]}]})).unwrap()["document"].clone();
    let saved = export_document(&changed);
    let xml = Package::open(saved.clone()).unwrap().text(path).unwrap().to_owned();
    assert_eq!((xml.matches("<a:lnSpc>").count(), xml.matches("<a:spcPct val=\"95833\"/>").count()), (1, 1), "{xml}");
    for document in [&document, &changed, &open(&saved)] {
        assert!(document["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["line_spacing"].is_null());
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        assert!((measured["measurements"][0]["measured_height"].as_f64().unwrap() - 27.6).abs() < 0.001, "{measured}");
    }
}

/// A file can state another distance where AISlide writes the one of an open text. Its texts have that distance, and without an edit it is saved as it was.
#[test]
fn a_file_with_another_distance_in_place_of_the_open_one_keeps_it() {
    let mut own = text_element();
    own["height"] = json!(200);
    let mut source = deck(own);
    source["slides"][0]["notes"] = json!("Say this");
    source["slides"][0]["elements"].as_array_mut().unwrap().push(json!({"type":"table","id":"table-1","x":40,"y":300,"width":600,"height":200,"rows":[["One","Two"],["Three","Four"]],"font_size":20}));
    let mut package = Package::open(export_deck(source)).unwrap();
    let written = package.parts().keys().filter(|name| name.starts_with("ppt/slides/slide") || name.starts_with("ppt/notesSlides/notesSlide")).cloned().collect::<Vec<_>>();
    assert_eq!(written.len(), 2, "{written:?}");
    for name in written {
        let xml = package.text(&name).unwrap().replace("<a:lnSpc><a:spcPct val=\"95833\"/></a:lnSpc>", "<a:lnSpc><a:spcPct val=\"115000\"/></a:lnSpc>");
        assert!(xml.contains("115000") && !xml.contains("95833"), "{name}");
        package.replace_part(&name, xml.into_bytes()).unwrap();
    }
    let bytes = package.save().unwrap();
    let document = open(&bytes);
    let slide = &document["deck"]["slides"][0];
    let cells = slide["elements"][1]["format"]["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 4);
    for format in cells.iter().map(|cell| &cell["style"]["text_format"]).chain([&slide["elements"][0]["format"]]) { assert_eq!(format["paragraphs"][0]["line_spacing"], json!({"kind":"percent","value":115000})); }
    assert_eq!((&slide["elements"][1]["rows"], &slide["notes"]), (&json!([["One","Two"],["Three","Four"]]), &json!("Say this")));
    let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
    assert!((measured["measurements"][0]["measured_height"].as_f64().unwrap() - 33.12).abs() < 0.01, "{measured}");
    assert_eq!(export_document(&document), bytes);
}

#[test]
fn rich_bullet_markers_use_the_same_line_height_in_measurement_and_rendering() {
    // The bullet is as large as its text, whatever the size of the text element: only the larger one is higher than the element.
    for (size, height) in [(12, 13.8), (30, 34.5)] {
        for bullet in ["bullet", "numbered"] {
            let mut input = text_element();
            input["text"] = json!("Item");
            input["width"] = json!(260);
            input["height"] = json!(20);
            input["font_size"] = json!(40);
            input["format"] = json!({"paragraphs":[{"bullet":bullet,"runs":[{"text":"Item","style":{"font_size":size}}]}]});
            let measured = execute_request(json!({"op":"measure_layout","deck":deck(input.clone())})).unwrap();
            let preview = execute_request(json!({"op":"render_element_preview","element":input})).unwrap();
            let rendered_overflow = preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "TEXT_OVERFLOW");
            assert_eq!(rendered_overflow, size == 30, "{bullet}: {preview}");
            assert_eq!(measured["measurements"][0]["overflow"], rendered_overflow, "{bullet}: {measured}");
            assert!((measured["measurements"][0]["measured_height"].as_f64().unwrap() - height).abs() < 0.01, "{bullet}: {measured}");
        }
    }
}

/// The preview places bullets and levels by these numbers, so PowerPoint gets all of them, also where a paragraph states none.
#[test]
fn default_list_indents_are_written_to_the_file_and_read_back() {
    let mut input = text_element();
    input["text"] = json!("One\nTwo\nThree\nFour\nFive\nSix");
    input["font_size"] = json!(20);
    input["format"] = json!({"paragraphs":[
        {"bullet":"bullet","runs":[{"text":"One"}]},
        {"bullet":"bullet","level":1,"runs":[{"text":"Two"}]},
        {"bullet":"numbered","level":2,"runs":[{"text":"Three"}]},
        {"level":1,"runs":[{"text":"Four"}]},
        {"bullet":"numbered","margin_left":95250,"runs":[{"text":"Five"}]},
        {"runs":[{"text":"Six"}]}
    ]});
    let bytes = export_deck(deck(input.clone()));
    let package = Package::open(bytes.clone()).unwrap();
    let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let places: Vec<_> = xml.descendants().filter(|node| node.tag_name().name() == "pPr").map(|node| (node.attribute("lvl"), node.attribute("marL"), node.attribute("indent"))).collect();
    assert_eq!(places, [
        (None, Some("190500"), Some("-133350")),
        (Some("1"), Some("476250"), Some("-133350")),
        (Some("2"), Some("857250"), Some("-285750")),
        (Some("1"), Some("285750"), Some("0")),
        (None, Some("95250"), Some("-95250")),
        (None, None, None),
    ]);
    let reopened = open(&bytes);
    let before = execute_request(json!({"op":"render_element_preview","element":input})).unwrap();
    let after = execute_request(json!({"op":"render_element_preview","element":reopened["deck"]["slides"][0]["elements"][0]})).unwrap();
    assert_eq!(before["svg"], after["svg"], "the opened list is drawn where the authored one was");
    // A text whose lines are all alike stays a plain text with a bullet.
    for bullet in ["bullet", "numbered"] {
        let mut input = text_element();
        input["text"] = json!("One\nTwo");
        input["format"] = json!({"bullet":bullet});
        let opened = open(&export_deck(deck(input)))["deck"]["slides"][0]["elements"][0]["format"].clone();
        assert_eq!(opened["bullet"], bullet);
        assert!(opened["paragraphs"].as_array().is_none_or(Vec::is_empty), "{bullet}: {opened}");
    }
}

#[test]
fn review31_default_bullets_keep_wrapping_and_fit_after_native_reopen() {
    for bullet in ["bullet", "numbered"] {
        for (width, height) in [(240,120),(360,120),(240,600),(360,600)] {
            let text = std::iter::repeat_n("Synthetic word", if height == 120 { 24 } else { 8 }).collect::<Vec<_>>().join(" ");
            for rich in [false, true] {
                let mut input = text_element();
                input["text"] = json!(text);
                input["width"] = json!(width);
                input["height"] = json!(height);
                input["format"] = json!({"bullet":bullet,"padding":{"left":0,"right":0,"top":0,"bottom":0}});
                if rich { input["format"]["paragraphs"] = json!([{"bullet":bullet,"runs":[{"text":text}]}]); }
                let preview = execute_request(json!({"op":"render_element_preview","element":input.clone()})).unwrap();
                assert!(!preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "INDENT_APPROXIMATION"));
                let original = deck(input);
                let reopened = open(&export_deck(original.clone()));
                let before = execute_request(json!({"op":"measure_layout","deck":original})).unwrap();
                let after = execute_request(json!({"op":"measure_layout","deck":reopened["deck"]})).unwrap();
                let before = &before["measurements"][0];
                let after = &after["measurements"][0];
                assert_eq!(before["overflow"], height == 120, "{bullet}, width={width}, height={height}: {before}");
                assert_eq!(before["overflow"], preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "TEXT_OVERFLOW"));
                assert_eq!(before["lines"], after["lines"], "{bullet}, width={width}, rich={rich}: {before} -> {after}");
                assert_eq!(before["overflow"], after["overflow"]);
                assert!((before["measured_height"].as_f64().unwrap() - after["measured_height"].as_f64().unwrap()).abs() < 0.02);
                assert!((before["measured_width"].as_f64().unwrap() - after["measured_width"].as_f64().unwrap()).abs() < 0.02);
            }
        }
    }
}

#[test]
fn review31_narrow_bullet_frames_report_overflow_without_aborting_preview() {
    for bullet in ["bullet", "numbered"] {
        for rich in [false, true] {
            let mut input = text_element();
            input["text"] = json!("Item");
            input["width"] = json!(10);
            input["height"] = json!(100);
            input["font_size"] = json!(40);
            input["format"] = json!({"bullet":bullet});
            if rich { input["format"]["paragraphs"] = json!([{"runs":[{"text":"Item"}]}]); }
            let measured = execute_request(json!({"op":"measure_layout","deck":deck(input.clone())})).unwrap();
            let preview = execute_request(json!({"op":"render_element_preview","element":input})).unwrap();
            assert_eq!(measured["measurements"][0]["overflow"], true);
            assert!(preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "TEXT_OVERFLOW"));
        }
    }
}

#[test]
fn review31_hanging_bullets_reserve_continuation_margin_before_export() {
    let text = "Quarterly performance review for the regional team with a long title that wraps onto several lines";
    let mut reference = text_element();
    reference["text"] = json!(text);
    reference["width"] = json!(236);
    reference["height"] = json!(150);
    reference["format"] = json!({"padding":{"left":0,"right":0,"top":0,"bottom":0}});
    let reference = execute_request(json!({"op":"measure_layout","deck":deck(reference)})).unwrap();
    let reference = &reference["measurements"][0];
    assert_eq!(reference["overflow"], true, "{reference}");
    for bullet in ["bullet", "numbered"] {
        for rich in [false, true] {
            let mut input = text_element();
            input["text"] = json!(text);
            input["width"] = json!(260);
            input["height"] = json!(150);
            input["format"] = json!({"bullet":bullet,"padding":{"left":0,"right":0,"top":0,"bottom":0}});
            if rich { input["format"]["paragraphs"] = json!([{"bullet":bullet,"runs":[{"text":text}]}]); }
            let original = deck(input.clone());
            let measured = execute_request(json!({"op":"measure_layout","deck":original})).unwrap();
            assert_eq!(measured["measurements"][0]["overflow"], true, "{bullet}, rich={rich}: {measured}");
            assert!(measured["measurements"][0]["lines"].as_u64().unwrap() >= reference["lines"].as_u64().unwrap());
            let preview = execute_request(json!({"op":"render_element_preview","element":input})).unwrap();
            assert!(preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "TEXT_OVERFLOW"));
            let document = execute_request(json!({"op":"new_document","id":"conservative-bullet-export","deck":original})).unwrap();
            let checked = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
            assert!(checked["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "TEXT_OVERFLOW"));
            let error = execute_request(json!({"op":"export_presentation","document":document})).unwrap_err().to_string();
            assert!(error.contains("export blocked by TEXT_OVERFLOW"), "{error}");
        }
    }
}

#[test]
fn review31_bullet_wrap_is_not_wider_than_the_continuation_margin_reference() {
    for size in [16,24,40] {
        for width in [200,260,360,640] {
            for words in [3,12,24,30] {
                for count in [1,3] {
                    let line = std::iter::repeat_n("Regional", words).collect::<Vec<_>>().join(" ");
                    let text = std::iter::repeat_n(line.clone(), count).collect::<Vec<_>>().join("\n");
                    let mut reference = text_element();
                    reference["text"] = json!(text);
                    reference["font_size"] = json!(size);
                    reference["width"] = json!(width-size);
                    reference["height"] = json!(600);
                    let measured = execute_request(json!({"op":"measure_layout","deck":deck(reference)})).unwrap();
                    let minimum_lines = measured["measurements"][0]["lines"].as_u64().unwrap();
                    for bullet in ["bullet", "numbered"] {
                        for rich in [false,true] {
                            let mut input = text_element();
                            input["text"] = json!(text);
                            input["font_size"] = json!(size);
                            input["width"] = json!(width);
                            input["height"] = json!(600);
                            input["format"] = json!({"bullet":bullet});
                            if rich { input["format"]["paragraphs"] = json!(std::iter::repeat_n(json!({"runs":[{"text":line}]}), count).collect::<Vec<_>>()); }
                            let actual = execute_request(json!({"op":"measure_layout","deck":deck(input)})).unwrap();
                            assert!(actual["measurements"][0]["lines"].as_u64().unwrap() >= minimum_lines,
                                "size={size}, width={width}, words={words}, paragraphs={count}, {bullet}, rich={rich}: {actual}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn review31_exhausted_continuation_width_is_overflow_even_for_small_runs() {
    for margin in [50.0_f64, 50.5] {
        let mut input = text_element();
        input["text"] = json!("i");
        input["font_size"] = json!(8);
        input["width"] = json!(50);
        input["height"] = json!(100);
        input["format"] = json!({"paragraphs":[{
            "margin_left":(margin*9525.0).round() as i32,"indent":-190500,
            "runs":[{"text":"i","style":{"font_size":1}}]
        }]});
        let measured = execute_request(json!({"op":"measure_layout","deck":deck(input.clone())})).unwrap();
        let preview = execute_request(json!({"op":"render_element_preview","element":input.clone()})).unwrap();
        assert!(preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "TEXT_OVERFLOW"));
        assert_eq!(measured["measurements"][0]["overflow"], true, "{measured}");
        let document = execute_request(json!({"op":"new_document","id":"exhausted-continuation","deck":deck(input)})).unwrap();
        let error = execute_request(json!({"op":"export_presentation","document":document})).unwrap_err().to_string();
        assert!(error.contains("export blocked by TEXT_OVERFLOW"), "{error}");
    }
}

#[test]
fn rich_frame_defaults_and_text_fit_survive_native_roundtrip() {
    let mut input = text_element();
    input["text"] = json!("1  step\nHeading text\nBody text that wraps onto a second line here");
    input["width"] = json!(260);
    input["height"] = json!(130);
    input["font_size"] = json!(16);
    input["color"] = json!("112233");
    input["format"] = json!({"padding":{"left":0,"right":0,"top":0,"bottom":0},"paragraphs":[
        {"space_after":{"kind":"points","value":300},"runs":[
            {"text":"1","style":{"font_size":40,"bold":true,"color":"F6E162"}},
            {"text":"  step","style":{"font_size":15}}
        ]},
        {"space_after":{"kind":"points","value":300},"runs":[{"text":"Heading text","style":{"font_size":19,"bold":true}}]},
        {"runs":[{"text":"Body text that wraps onto a second line here"}]}
    ]});
    let source = deck(input);
    let bytes = export_deck(source.clone());
    let reopened = open(&bytes);
    let actual = &reopened["deck"]["slides"][0]["elements"][0];
    assert_eq!(actual["font_size"].as_f64(), Some(16.0));
    assert_eq!(actual["bold"], false);
    assert_eq!(actual["color"], "112233");
    let original = execute_request(json!({"op":"new_document","id":"rich-fit","deck":source})).unwrap();
    let mut heights = Vec::new();
    for document in [&original, &reopened] {
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        assert_eq!(measured["measurements"][0]["overflow"], false, "{measured}");
        heights.push(measured["measurements"][0]["measured_height"].as_f64().unwrap());
        let preview = execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
        assert!(!preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "TEXT_OVERFLOW"), "{preview}");
        let checked = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
        assert!(!checked["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "TEXT_OVERFLOW"), "{checked}");
    }
    assert!((heights[0] - heights[1]).abs() < 0.05, "{heights:?}");
    assert_eq!(export_document(&reopened), bytes);
}

#[test]
fn rich_native_base_size_uses_paragraph_defaults_not_first_run() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz='3000' b='1'/><a:t>1</a:t></a:r><a:r><a:rPr sz='1200'/><a:t> body</a:t></a:r><a:endParaRPr sz='1200'/></a:p></p:txBody>");
    let document = open(&bytes);
    let actual = &document["deck"]["slides"][0]["elements"][0];
    assert_eq!(actual["font_size"].as_f64(), Some(16.0));
    assert_eq!(actual["bold"], false);
    assert_eq!(actual["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64(), Some(40.0));
    assert_eq!(actual["format"]["paragraphs"][0]["runs"][1]["style"]["font_size"].as_f64(), Some(16.0));
}

#[test]
fn uniform_rich_frames_remain_legacy_and_copyable_after_native_reopen() {
    let mut input = text_element();
    input["format"] = json!({"paragraphs":[{"runs":[{"text":"日本😀 English"}]}]});
    let bytes = export_deck(deck(input));
    let document = open(&bytes);
    assert!(document["deck"]["slides"][0]["elements"][0]["format"].get("paragraphs").is_none());
    let style = execute_request(json!({"op":"copy_format","document":document,"slide_id":"slide-1","id":"text-1"})).unwrap();
    assert_eq!(style["run"]["font_size"].as_f64(), Some(24.0));
    assert_eq!(export_document(&document), bytes);
}

#[test]
fn uniform_multiline_native_text_preserves_plain_frame_editing() {
    let mut input = text_element();
    input["text"] = json!("Quarterly performance\nMultiline heading");
    input["font_size"] = json!(42);
    input["bold"] = json!(true);
    input["color"] = json!("123456");
    let document = open(&export_deck(deck(input)));
    let current = &document["deck"]["slides"][0]["elements"][0];
    assert_eq!(current["bold"], true);
    assert_eq!(current["color"], "123456");
    assert!(current["format"].get("paragraphs").is_none());
    let mut next = current.clone();
    next["text"] = json!("Updated heading\nStill plain text");
    let edited = transact(&document, next).unwrap();
    assert_eq!(open(&export_document(&edited["document"]))["deck"]["slides"][0]["elements"][0]["text"], "Updated heading\nStill plain text");
}

#[test]
fn rich_text_mismatch_errors_show_newline_joining_and_bounded_expected_text() {
    let mut input = text_element();
    input["text"] = json!("First Second");
    input["format"] = json!({"paragraphs":[{"runs":[{"text":"First"}]},{"runs":[{"text":"Second"}]}]});
    let error = execute_request(json!({"op":"export","deck":deck(input.clone())})).unwrap_err().to_string();
    for hint in ["newline (\\n)", "\"First\\nSecond\"", "set_rich_text"] { assert!(error.contains(hint), "{error}"); }
    input["text"] = json!("First\nSecond");
    assert!(execute_request(json!({"op":"export","deck":deck(input.clone())})).is_ok());
    input["text"] = json!("wrong");
    input["format"]["paragraphs"] = json!([{"runs":[{"text":"😀".repeat(400)}]}]);
    let error = execute_request(json!({"op":"export","deck":deck(input)})).unwrap_err().to_string();
    assert!(error.contains("(truncated)"));
    assert_eq!(error.matches('😀').count(), 160);
    assert!(error.chars().count() < 500);
}

#[test]
fn native_empty_paragraphs_accept_rich_insertions() {
    for paragraph in ["<a:p/>", "<a:p><a:pPr/><a:endParaRPr lang='en-US' sz='1800'/></a:p>"] {
        let bytes = body_fixture(&format!("<p:txBody><a:bodyPr/><a:lstStyle/>{paragraph}</p:txBody>"));
        let document = open(&bytes);
        let current = element(document["deck"]["slides"][0]["elements"][0].clone());
        let changed = replace_text_content(current, "new 日本".into()).unwrap();
        let changed = apply_range(changed, 0, 6, RunStyle { underline: Some(true), ..Default::default() }).unwrap();
        let result = transact(&document, value(changed)).unwrap();
        assert_eq!(open(&export_document(&result["document"]))["deck"]["slides"][0]["elements"][0]["text"], "new 日本");
    }
}

#[test]
fn inherited_run_defaults_do_not_bleed_from_first_run() {
    let bytes = body_fixture("<p:txBody><a:bodyPr/><a:lstStyle><a:lvl2pPr algn='r'><a:defRPr sz='2400' i='1'/></a:lvl2pPr></a:lstStyle><a:p><a:pPr lvl='1' marL='1000' indent='-500'/><a:r><a:rPr b='1'/><a:t>日</a:t></a:r><a:r><a:t>A</a:t></a:r></a:p></p:txBody>");
    let document = open(&bytes); let current = &document["deck"]["slides"][0]["elements"][0];
    let runs = &current["format"]["paragraphs"][0]["runs"];
    assert_eq!(runs[0]["style"]["bold"], true); assert_eq!(runs[1]["style"]["bold"], false);
    assert_eq!(runs[1]["style"]["font_size"].as_f64(), Some(32.0)); assert_eq!(runs[1]["style"]["italic"], true);
    let next = apply_range(element(current.clone()), 1, 2, RunStyle { highlight: Some("FF0000".into()), ..Default::default() }).unwrap();
    let changed = transact(&document, value(next)).unwrap();
    let reopened = open(&export_document(&changed["document"]));
    assert_eq!(reopened["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"][1]["style"]["bold"], false);
}

#[test]
fn inserting_into_empty_styled_paragraph_keeps_its_insertion_style() {
    let mut input = text_element(); input["text"] = json!("First\n");
    input["format"] = json!({"paragraphs":[{"runs":[{"text":"First","style":{"bold":true}}]},{"alignment":"right","runs":[{"text":"","style":{"italic":true,"highlight":"FFFF00"}}]}]});
    let result = value(replace_text_content(element(input), "First\nNew".into()).unwrap());
    assert_eq!(result["format"]["paragraphs"][1]["alignment"], "right");
    assert_eq!(result["format"]["paragraphs"][1]["runs"][0]["style"]["italic"], true);
    assert_eq!(result["format"]["paragraphs"][1]["runs"][0]["style"]["highlight"], "FFFF00");
}

#[test]
fn paragraph_end_properties_survive_rich_edits() {
    let bytes = body_fixture("<p:txBody><a:bodyPr lIns='100'/><a:lstStyle/><a:p><a:r><a:rPr b='1'/><a:t>A</a:t></a:r><a:r><a:rPr i='1'/><a:t>B</a:t></a:r><a:endParaRPr lang='fr-FR' sz='3300' baseline='-10000'/></a:p></p:txBody>");
    let document = open(&bytes); let current = element(document["deck"]["slides"][0]["elements"][0].clone());
    let next = apply_range(current, 0, 1, RunStyle { color: Some("@accent3".into()), ..Default::default() }).unwrap();
    let changed = transact(&document, value(next)).unwrap();
    let saved = Package::open(export_document(&changed["document"])).unwrap();
    let xml = roxmltree::Document::parse(saved.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let end = xml.descendants().find(|node| node.tag_name().name() == "endParaRPr").unwrap();
    assert_eq!(end.attribute("lang"), Some("fr-FR")); assert_eq!(end.attribute("baseline"), Some("-10000"));
    let body = xml.descendants().find(|node| node.tag_name().name() == "bodyPr").unwrap(); assert_eq!(body.attribute("lIns"), Some("100"));
}

#[test]
fn rich_run_size_bounds_do_not_escape_legacy_frame_bounds() {
    for size in [1.0, 400.0] {
        let mut input = text_element(); input["text"] = json!("A");
        let rich = apply_range(element(input), 0, 1, RunStyle { font_size: Some(size), ..Default::default() }).unwrap();
        let document = open(&export_deck(deck(value(rich))));
        let current = &document["deck"]["slides"][0]["elements"][0];
        assert_eq!(current["text"], "A");
        assert_eq!(current["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64(), Some(size));
        let next = apply_range(element(current.clone()), 0, 1, RunStyle { bold: Some(true), ..Default::default() }).unwrap();
        let changed = transact(&document, value(next)).unwrap();
        assert_eq!(open(&export_document(&changed["document"]))["deck"]["slides"][0]["elements"][0]["text"], "A");
    }
}

#[test]
fn issue104_replace_text_content_preserves_paragraph_styles_and_attributes_without_matching_edges() {
    let fixture = || {
        let mut input = text_element();
        input["text"] = json!("見出しA\nhttps://example.com/a");
        input["format"] = json!({"paragraphs":[
            {"alignment":"left","space_after":{"kind":"points","value":400},"runs":[{"text":"見出しA","style":{"bold":true,"color":"1F2933","font_size":20}}]},
            {"alignment":"right","runs":[{"text":"https://example.com/a","style":{"bold":false,"color":"6B7280","font_size":14}}]}
        ]});
        input
    };
    let assert_two_styles = |result: &Value, expected_heading: &str, expected_url: &str| {
        assert_eq!(result["text"], format!("{expected_heading}\n{expected_url}"));
        let paragraphs = result["format"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 2, "{result}");
        assert_eq!(paragraphs[0]["alignment"], "left");
        assert_eq!(paragraphs[0]["space_after"]["value"], 400);
        let first = &paragraphs[0]["runs"][0]["style"];
        assert_eq!((first["bold"].as_bool(), first["color"].as_str(), first["font_size"].as_f64()), (Some(true), Some("1F2933"), Some(20.0)), "{paragraphs:?}");
        assert_eq!(paragraphs[1]["alignment"], "right");
        for run in paragraphs[1]["runs"].as_array().unwrap() {
            let style = &run["style"];
            assert_eq!((style["bold"].as_bool(), style["color"].as_str(), style["font_size"].as_f64()), (Some(false), Some("6B7280"), Some(14.0)), "{paragraphs:?}");
        }
    };

    // Exact issue reproduction: neither prefix nor suffix matches (`t1`), and zero-character overlap anywhere (`ftp://...`), match `t2`.
    let t1 = value(replace_text_content(element(fixture()), "別の見出しB\nhttps://example.org/b".into()).unwrap());
    assert_two_styles(&t1, "別の見出しB", "https://example.org/b");
    let disjoint = value(replace_text_content(element(fixture()), "完全な別タイトル\nftp://other.invalid/z".into()).unwrap());
    assert_two_styles(&disjoint, "完全な別タイトル", "ftp://other.invalid/z");
    let t2 = value(replace_text_content(element(fixture()), "見出しA\nhttps://example.org/b".into()).unwrap());
    assert_two_styles(&t2, "見出しA", "https://example.org/b");

    // Native PPTX roundtrip and preview_slide_revision keep the second paragraph's style too.
    let document = open(&export_deck(deck(fixture())));
    let slide_id = document["deck"]["slides"][0]["id"].as_str().unwrap().to_owned();
    let target_id = document["deck"]["slides"][0]["elements"][0]["id"].as_str().unwrap().to_owned();
    let edits = json!([{"op":"replace_text","id":target_id,"text":"別の見出しB\nhttps://example.org/b"}]);
    let preview = execute_request(json!({"op":"preview_slide_revision","document":document,"expected_revision":0,"expected_hash":document["hash"],"slide_id":slide_id,"edits":edits})).unwrap();
    let applied = execute_request(json!({"op":"apply_slide_revision","document":document,"expected_revision":0,"expected_hash":document["hash"],"slide_id":slide_id,"edits":edits,"candidate_hash":preview["candidate_hash"]})).unwrap();
    let reopened = open(&export_document(&applied["document"]));
    assert_two_styles(&reopened["deck"]["slides"][0]["elements"][0], "別の見出しB", "https://example.org/b");

    // Multi-run paragraph keeps unchanged inner runs while paragraph 2 keeps its own style.
    let mut multi = text_element();
    multi["text"] = json!("前置き 強調 結び\n次段落");
    multi["format"] = json!({"paragraphs":[
        {"runs":[
            {"text":"前置き ","style":{"color":"111111","font_size":18}},
            {"text":"強調","style":{"bold":true,"color":"AA0000","font_size":18}},
            {"text":" 結び","style":{"color":"111111","font_size":18}}
        ]},
        {"runs":[{"text":"次段落","style":{"italic":true,"color":"445566","font_size":13}}]}
    ]});
    let replaced_multi = value(replace_text_content(element(multi), "差し替え 強調 結び\n別の次段落".into()).unwrap());
    assert_eq!(replaced_multi["format"]["paragraphs"][0]["runs"][1]["text"], "強調");
    assert_eq!(replaced_multi["format"]["paragraphs"][0]["runs"][1]["style"]["color"], "AA0000");
    assert_eq!(replaced_multi["format"]["paragraphs"][1]["runs"][0]["style"]["color"], "445566");
    assert_eq!(replaced_multi["format"]["paragraphs"][1]["runs"][0]["style"]["italic"], true);

    // Different paragraph counts: splitting paragraph 0 keeps paragraph 1's style on the last line; growing 2 -> 3 with no matching edges
    // maps line 0 to paragraph 0 and lines 1..=2 to paragraph 1 rather than bleeding paragraph 0's heading style onto later lines.
    let split = value(replace_text_content(element(fixture()), "見出し\n後半\nhttps://example.com/a".into()).unwrap());
    assert_eq!(split["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"], 20.0);
    assert_eq!(split["format"]["paragraphs"][1]["runs"][0]["style"]["font_size"], 20.0);
    assert_eq!(split["format"]["paragraphs"][2]["runs"][0]["style"]["font_size"], 14.0);
    let grown = value(replace_text_content(element(fixture()), "新見出し\n補足行\nftp://other.invalid/path".into()).unwrap());
    assert_eq!(grown["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"], 20.0);
    assert_eq!(grown["format"]["paragraphs"][1]["runs"][0]["style"]["font_size"], 14.0);
    assert_eq!(grown["format"]["paragraphs"][1]["runs"][0]["style"]["bold"], false);
    assert_eq!(grown["format"]["paragraphs"][2]["runs"][0]["style"]["font_size"], 14.0);
    assert_eq!(grown["format"]["paragraphs"][2]["runs"][0]["style"]["color"], "6B7280");

    // Leading empty paragraphs keep their own paragraph attributes and run styles when paragraph count changes.
    let mut leading_empty = text_element();
    leading_empty["text"] = json!("\n本文1\n本文2");
    leading_empty["format"] = json!({"paragraphs":[
        {"alignment":"center","runs":[{"text":"","style":{"font_size":24,"color":"AA1122","bold":true}}]},
        {"alignment":"left","runs":[{"text":"本文1","style":{"font_size":14,"color":"333333","bold":false}}]},
        {"alignment":"right","runs":[{"text":"本文2","style":{"font_size":12,"color":"666666","bold":false}}]}
    ]});
    let trimmed_tail = value(replace_text_content(element(leading_empty), "\n本文1".into()).unwrap());
    assert_eq!(trimmed_tail["format"]["paragraphs"][0]["alignment"], "center");
    assert_eq!(trimmed_tail["format"]["paragraphs"][0]["runs"][0]["style"]["color"], "AA1122");
    assert_eq!(trimmed_tail["format"]["paragraphs"][1]["alignment"], "left");

    let mut middle_empty = text_element();
    middle_empty["text"] = json!("見出し\n\n本文");
    middle_empty["format"] = json!({"paragraphs":[
        {"alignment":"left","runs":[{"text":"見出し","style":{"font_size":28,"color":"111111","bold":true}}]},
        {"alignment":"center","runs":[{"text":"","style":{"font_size":13,"color":"778899","bold":false}}]},
        {"alignment":"right","runs":[{"text":"本文","style":{"font_size":15,"color":"223344","bold":false}}]}
    ]});
    let dropped_first = value(replace_text_content(element(middle_empty), "\n本文".into()).unwrap());
    assert_eq!(dropped_first["format"]["paragraphs"][0]["alignment"], "center");
    assert_eq!(dropped_first["format"]["paragraphs"][0]["runs"][0]["style"]["color"], "778899");
    assert_eq!(dropped_first["format"]["paragraphs"][1]["alignment"], "right");
}

#[test]
fn issue112_single_paragraph_diff_preserves_run_styles_and_warns_on_ambiguous_span() {
    let fixture = || {
        let mut el = text_element();
        el["text"] = json!("前半の説明文で、指標Aは条件Bのもとで、強調する語は途中まで同じで、後半は消える部分（補足の説明。条件は別紙）。結びの文は 約 3 件");
        el["format"] = json!({"paragraphs":[{"runs":[
            {"text":"前半の説明文で、指標Aは条件Bのもとで、","style":{"bold":false,"color":"@dk2","font_size":16}},
            {"text":"強調する語は途中まで同じで、後半は消える部分","style":{"bold":true,"color":"@accent2","font_size":16}},
            {"text":"（補足の説明。条件は別紙）。結びの文は 約 3 件","style":{"bold":false,"color":"@dk2","font_size":16}}
        ]}]});
        el
    };

    // Case t3: replacing only brackets in the trailing normal run preserves normal style on brackets and inner text, with ZERO warnings!
    let doc = execute_request(json!({"op":"new_document","id":"issue112","deck":deck(fixture())})).unwrap();
    let slide_id = doc["deck"]["slides"][0]["id"].as_str().unwrap().to_owned();
    let target_id = doc["deck"]["slides"][0]["elements"][0]["id"].as_str().unwrap().to_owned();
    let t3 = execute_request(json!({
        "op":"replace_text_content","document":doc,"expected_revision":0,"slide_id":slide_id,"id":target_id,
        "text":"前半の説明文で、指標Aは条件Bのもとで、強調する語は途中まで同じで、後半は消える部分［補足の説明。条件は別紙］。結びの文は 約 3 件"
    })).unwrap();
    assert!(t3.get("render_warnings").is_none() || t3["render_warnings"].as_array().unwrap().is_empty(), "t3 must not emit style warning: {t3}");
    let t3_runs = t3["document"]["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"].as_array().unwrap();
    assert_eq!(t3_runs.len(), 3, "{t3_runs:?}");
    assert_eq!(t3_runs[1]["text"], "強調する語は途中まで同じで、後半は消える部分");
    assert_eq!(t3_runs[1]["style"]["bold"], true);
    assert_eq!(t3_runs[1]["style"]["color"], "@accent2");
    assert_eq!(t3_runs[2]["text"], "［補足の説明。条件は別紙］。結びの文は 約 3 件");
    assert_eq!(t3_runs[2]["style"]["bold"], false);
    assert_eq!(t3_runs[2]["style"]["color"], "@dk2");

    // Case t1: rewriting across emphasis run + normal run keeps matched normal substring normal AND emits RICH_TEXT_STYLE_INHERITED warning for the ambiguous span!
    let t1 = execute_request(json!({
        "op":"replace_text_content","document":doc,"expected_revision":0,"slide_id":slide_id,"id":target_id,
        "text":"前半の説明文で、指標Aは条件Bのもとで、強調する語は途中まで同じだった。通常の書式で書き直した補足の説明と、結びの文は 約 3 件"
    })).unwrap();
    let t1_runs = t1["document"]["deck"]["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"].as_array().unwrap();
    // "補足の説明と、結びの文は 約 3 件" stays normal (@dk2, bold=false)!
    let trailing = t1_runs.last().unwrap();
    assert!(trailing["text"].as_str().unwrap().contains("補足の説明と、結びの文は 約 3 件"), "{t1_runs:?}");
    assert_eq!(trailing["style"]["bold"], false);
    assert_eq!(trailing["style"]["color"], "@dk2");
    let warnings = t1["render_warnings"].as_array().expect("ambiguous cross-run edit must emit warning");
    assert!(warnings.iter().any(|w| w["code"] == "RICH_TEXT_STYLE_INHERITED" && w["message"].as_str().unwrap().contains("@accent2")), "{warnings:?}");
}