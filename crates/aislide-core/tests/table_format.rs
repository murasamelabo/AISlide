use aislide_core::model::Element;
use serde_json::{json, Value};
use aislide_core::table_format::{self, Dimensions, DimensionUnit, MergeRegion, TableFormatPatch};
use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};

fn table() -> Value {
    json!({"type":"table","id":"table-1","x":40.0,"y":100.0,"width":600.0,"height":180.0,"font_size":20.0,"rows":[["Header", "", "C"],["", "", "F"],["G", "H", "I"]]})
}

#[test]
fn optional_format_json_is_backwards_compatible() {
    let old: Element = serde_json::from_value(table()).unwrap();
    assert!(serde_json::to_value(old).unwrap().get("format").is_none());
    let mut input = table();
    input["format"] = json!({"column_widths":{"unit":"relative","values":[1.0,2.0,3.0]},"row_heights":{"unit":"absolute","values":[40.0,60.0,80.0]},"merges":[{"row":0,"column":0,"row_span":2,"col_span":2}]});
    let parsed: Element = serde_json::from_value(input.clone()).expect("table format must be accepted");
    assert_eq!(serde_json::to_value(parsed).unwrap(), input);
}

fn element() -> Element { serde_json::from_value(table()).unwrap() }

fn valid(value: Value) -> bool {
    let deck = json!({"version":1,"title":"Tables","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Tables","background":"FFFFFF","notes":"","elements":[value]}]});
    serde_json::from_value(deck).ok().is_some_and(|deck| aislide_core::model::validate_deck(&deck).is_ok())
}

#[test]
fn dimensions_are_positive_bounded_and_sum_to_the_frame() {
    let dimensions = Dimensions { unit: DimensionUnit::Relative, values: vec![1.0, 2.0, 3.0] };
    assert_eq!(dimensions.resolve(3, 600.0).unwrap(), vec![100.0,200.0,300.0]);
    for (unit, values) in [("relative",json!([0,1,2])),("relative",json!([1,2])),("relative",json!([1e100,1,1])),("absolute",json!([100,200,299])),("absolute",json!([-1,1,600]))] {
        let mut value = table(); value["format"] = json!({"column_widths":{"unit":unit,"values":values}});
        assert!(!valid(value), "{unit} {values}");
    }
    assert!(Dimensions { unit: DimensionUnit::Relative, values: vec![f64::NAN] }.resolve(1,600.0).is_err());
    assert!(Dimensions { unit: DimensionUnit::Relative, values: vec![f64::INFINITY] }.resolve(1,600.0).is_err());
    let mut value = table(); value["format"] = json!({"row_heights":{"unit":"absolute","values":[40,60,80]}}); assert!(valid(value));
}

/// Dragging a table, or typing its size, changes nothing but its frame.
#[test]
fn absolute_tracks_follow_a_table_that_gets_another_frame() {
    let mut sized = table();
    sized["format"] = json!({"column_widths":{"unit":"absolute","values":[300,200,100]},"row_heights":{"unit":"absolute","values":[40,60,80]},"cells":[{"row":2,"column":0,"style":{"padding":{"left":12,"right":12,"top":4,"bottom":4}}}]});
    let mut grouped = sized.clone();
    grouped["id"] = json!("inside"); grouped["x"] = json!(0); grouped["y"] = json!(0);
    let group = json!({"type":"group","id":"group","x":700,"y":100,"width":600,"height":180,"view_width":600,"view_height":180,"children":[grouped]});
    let deck = json!({"version":1,"title":"Tables","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Tables","background":"FFFFFF","notes":"","elements":[sized, group]}]});
    let mut deck = deck; deck["slides"][0]["elements"][1]["x"] = json!(660);
    let made = execute_request(json!({"op":"new_document","id":"tables","deck":deck})).unwrap();
    let opened = open(&export_document(&made));
    for document in [&made, &opened] {
        let edit = |operations: Value| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}})).unwrap();
        let tracks = |document: &Value, path: &str| ["column_widths", "row_heights"].map(|name| document["deck"]["slides"][0]["elements"].pointer(path).unwrap()["format"][name]["values"].clone());
        let changed = edit(json!([{"op":"replace","path":"/deck/slides/0/elements/0/width","value":450},{"op":"replace","path":"/deck/slides/0/elements/0/height","value":360}]));
        assert_eq!(tracks(&changed["document"], "/0"), [json!([225.0,150.0,75.0]), json!([80.0,120.0,160.0])]);
        assert_eq!(tracks(&open(&export_document(&changed["document"])), "/0"), [json!([225.0,150.0,75.0]), json!([80.0,120.0,160.0])]);
        let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(undone["document"]["deck"], document["deck"]);
        let inside = edit(json!([{"op":"replace","path":"/deck/slides/0/elements/1/children/0/width","value":300}]));
        assert_eq!(tracks(&inside["document"], "/1/children/0"), [json!([150.0,100.0,50.0]), json!([40.0,60.0,80.0])]);
        // Tracks that somebody states are checked as they are.
        let stated = json!([{"op":"replace","path":"/deck/slides/0/elements/0/width","value":450},{"op":"replace","path":"/deck/slides/0/elements/0/format/column_widths/values","value":[300,200,50]}]);
        assert!(execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":stated}})).is_err());
        let resized = execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"operation":{"op":"resize","ids":["table-1"],"x":40,"y":100,"width":300,"height":180}})).unwrap()["transaction"]["document"].clone();
        for resized in [&resized, &open(&export_document(&resized))] {
            assert_eq!(tracks(resized, "/0"), [json!([150.0,100.0,50.0]), json!([40.0,60.0,80.0])]);
            assert_eq!(resized["deck"]["slides"][0]["elements"][0]["font_size"], 10.0);
            assert_eq!(resized["deck"]["slides"][0]["elements"][0]["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == 2 && cell["column"] == 0).unwrap()["style"]["padding"], json!({"left":6.0,"right":6.0,"top":4.0,"bottom":4.0}));
        }
    }
}

#[test]
fn merged_grid_requires_disjoint_bounded_regions_and_empty_followers() {
    let region = json!({"row":0,"column":0,"row_span":2,"col_span":2});
    let mut value = table(); value["format"] = json!({"merges":[region]}); assert!(valid(value.clone()));
    value["rows"][1][1] = json!("do not discard"); assert!(!valid(value));
    for regions in [json!([region,region]),json!([{"row":0,"column":0,"row_span":0,"col_span":2}]),json!([{"row":2,"column":2,"row_span":2,"col_span":2}]),json!([{"row":0,"column":0,"row_span":1,"col_span":1}]),json!([{"row":18446744073709551615_u64,"column":0,"row_span":2,"col_span":2}])] {
        let mut value = table(); value["format"] = json!({"merges":regions}); assert!(!valid(value));
    }
}

#[test]
fn cell_styles_validate_unicode_fonts_rich_text_and_limits() {
    let mut value = table(); value["rows"][0][0] = json!("日本😀e\u{301}");
    value["format"] = json!({"cells":[{"row":0,"column":0,"style":{"fill":"@accent2","outline":{"color":"112233","width":1.5},"padding":{"left":2,"right":3,"top":4,"bottom":5},"vertical":"middle","text_style":{"font_family":"Yu Gothic","color":"FF0000","bold":false},"text_format":{"paragraphs":[{"runs":[{"text":"日本😀e\u{301}","style":{"italic":true,"font_size":28}}]}]}}}]});
    assert!(valid(value.clone()));
    for (field, invalid) in [("fill",json!("red")),("padding",json!({"left":-1,"right":0,"top":0,"bottom":0})),("outline",json!({"width":21,"color":"FFFFFF"})),("text_style",json!({"font_family":"\n"})),("text_style",json!({"font_size":401})),("text_format",json!({"hyperlink":"https://example.invalid"})),("text_format",json!({"paragraphs":[{"runs":[{"text":"mismatch"}]}]}))] {
        let mut bad = value.clone(); bad["format"]["cells"][0]["style"][field] = invalid; assert!(!valid(bad), "{field}");
    }
    let mut bad = value.clone(); bad["format"]["cells"][0]["row"] = json!(12); assert!(!valid(bad));
    let mut bad = value.clone(); bad["format"]["cells"] = json!([value["format"]["cells"][0], value["format"]["cells"][0]]); assert!(!valid(bad));
    let mut bad = table(); bad["rows"][0][0] = json!("x".repeat(201)); assert!(!valid(bad));
    let mut bad = table(); bad["rows"][0][0] = json!("\u{0}"); assert!(!valid(bad));
}

#[test]
fn functional_merge_split_and_axis_edits_preserve_anchors() {
    let original = element();
    let merged = table_format::merge_cells(original.clone(), MergeRegion { row:0,column:0,row_span:2,col_span:2 }).unwrap();
    assert!(table_format::insert_row(merged.clone(),1,vec![String::new();3]).is_err());
    assert!(table_format::remove_column(merged.clone(),0).is_err());
    let shifted = table_format::insert_row(merged.clone(),0,vec![String::new();3]).unwrap();
    if let Element::Table { format, .. } = &shifted { assert_eq!(format.merges[0].row,1); }
    let restored = table_format::remove_row(shifted,0).unwrap();
    assert_eq!(serde_json::to_value(restored).unwrap(),serde_json::to_value(&merged).unwrap());
    let split = table_format::split_cell(merged,1,1).unwrap();
    assert_eq!(serde_json::to_value(split).unwrap(),serde_json::to_value(&original).unwrap());
    let mut format = TableFormatPatch::default(); format.column_widths = Some(Some(Dimensions {unit:DimensionUnit::Relative,values:vec![1.0,2.0,3.0]}));
    let formatted = table_format::update_format(original,format).unwrap();
    let inserted = table_format::insert_column(formatted,1,vec![String::new();3]).unwrap();
    assert!(table_format::validate_element(&inserted).is_ok());
    assert!(table_format::validate_element(&table_format::remove_column(inserted,1).unwrap()).is_ok());
}

/// As in PowerPoint, a new row or column looks like the one beside it. Its words are its own, and so are the look of the headings and that of the
/// names.
#[test]
fn a_new_row_or_column_looks_like_its_neighbor() {
    let cell = |row: usize, column: usize, style: Value| json!({"row":row,"column":column,"style":style});
    let table: Element = serde_json::from_value(json!({"type":"table","id":"table-1","x":40,"y":100,"width":600,"height":180,"font_size":20,"rows":[["Region","Orders"],["North","120"],["South","64"]],"format":{"cells":[
        cell(0, 0, json!({"fill":"@accent2","text_style":{"bold":true}})), cell(0, 1, json!({"fill":"@accent2","text_style":{"bold":true}})),
        cell(1, 0, json!({"padding":{"left":12,"right":12,"top":4,"bottom":4},"text_style":{"bold":true}})),
        cell(1, 1, json!({"vertical":"middle","text_format":{"paragraphs":[{"alignment":"right","runs":[{"text":"120","style":{"color":"C62828","highlight":"FFF59D"}}]}]}})),
        cell(2, 1, json!({"fill":"@lt2","text_format":{"alignment":"right"}}))]}})).unwrap();
    let style = |element: &Element, row: usize, column: usize| { let Element::Table { format, .. } = element else { unreachable!() }; serde_json::to_value(format.cells.iter().find(|cell| (cell.row, cell.column) == (row, column)).map(|cell| &cell.style)).unwrap() };
    let words = |count: usize| vec!["9".to_owned(); count];
    let row = |index: usize| table_format::insert_row(table.clone(), index, words(2)).unwrap();
    let column = |index: usize| table_format::insert_column(table.clone(), index, words(3)).unwrap();
    // Behind the last row: like the last row. A cell without a look of its own gets none.
    assert_eq!((style(&row(3), 3, 0), style(&row(3), 3, 1)["fill"].clone(), style(&row(3), 3, 1)["text_format"]["alignment"].clone()), (Value::Null, json!("@lt2"), json!("right")));
    // Below the headings: like the first row of the body. The look of its words comes along, a highlight and the words do not.
    let second = row(1);
    assert_eq!(style(&second, 1, 0), json!({"padding":{"left":12.0,"right":12.0,"top":4.0,"bottom":4.0},"text_style":{"bold":true}}));
    assert_eq!((style(&second, 1, 1)["text_style"].clone(), style(&second, 1, 1)["text_format"]["alignment"].clone(), style(&second, 1, 1)["text_format"].get("paragraphs").is_none()), (json!({"color":"C62828"}), json!("right"), true));
    assert_eq!(style(&second, 2, 1)["text_format"]["paragraphs"][0]["runs"][0]["text"], "120", "the row that was there keeps its words");
    // In front of the headings: like them.
    assert_eq!((style(&row(0), 0, 0), style(&row(0), 0, 1)), (json!({"fill":"@accent2","text_style":{"bold":true}}), json!({"fill":"@accent2","text_style":{"bold":true}})));
    // Columns: at the end like the last one, behind the names like the first of the amounts, in front like the names.
    for index in [1, 2] { assert_eq!((style(&column(index), 2, index)["text_format"]["alignment"].clone(), style(&column(index), 0, index)["fill"].clone()), (json!("right"), json!("@accent2")), "column {index}"); }
    assert_eq!(style(&column(0), 1, 0)["text_style"]["bold"], true);
    for (made, index) in [(row(1), 1), (row(3), 3)] { assert_eq!(serde_json::to_value(table_format::remove_row(made, index).unwrap()).unwrap(), serde_json::to_value(&table).unwrap()); }
    // A merged cell has its look at its first place, and a table without looks stays without.
    let merged = table_format::merge_cells(serde_json::from_value(json!({"type":"table","id":"m","x":40,"y":100,"width":600,"height":180,"font_size":20,"rows":[["A","B"],["C",""]],"format":{"cells":[cell(1, 0, json!({"fill":"@lt2"}))]}})).unwrap(), MergeRegion { row: 1, column: 0, row_span: 1, col_span: 2 }).unwrap();
    let below = table_format::insert_row(merged, 2, words(2)).unwrap();
    assert_eq!((style(&below, 2, 0), style(&below, 2, 1)), (json!({"fill":"@lt2"}), json!({"fill":"@lt2"})));
    let Element::Table { format, .. } = table_format::insert_row(element(), 3, words(3)).unwrap() else { unreachable!() };
    assert!(format.cells.is_empty());
}

#[test]
fn partial_format_edits_preserve_omitted_cells_merges_and_tracks() {
    let original = open(&export_table(formatted()));
    let before = current(&original)["format"].clone();
    let edited = execute_request(json!({"op":"edit_table","document":original,"expected_revision":0,
        "slide_id":original["deck"]["slides"][0]["id"],"id":"table-1",
        "operations":[{"op":"update_format","format":{"column_widths":{"unit":"relative","values":[2,1,1]}}}]})).unwrap();
    let after = current(&edited["document"])["format"].clone();
    assert_eq!(after["column_widths"]["values"], json!([2.0,1.0,1.0]));
    for field in ["row_heights", "cells", "merges"] { assert_eq!(after[field], before[field], "{field}"); }
    let reopened = open(&export_document(&edited["document"]));
    assert_eq!(current(&reopened)["format"]["merges"], before["merges"]);
    assert_eq!(current(&reopened)["format"]["cells"], before["cells"]);
    let undone = execute_request(json!({"op":"undo_transaction","document":edited["document"],
        "expected_revision":1,"receipt":edited["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], original["hash"]);
}

#[test]
fn partial_formats_distinguish_omission_null_empty_arrays_and_replacement() {
    let original: Element = serde_json::from_value(formatted()).unwrap();
    let patch = |value| serde_json::from_value::<TableFormatPatch>(value).unwrap();
    let unchanged = table_format::update_format(original.clone(), patch(json!({}))).unwrap();
    assert_eq!(serde_json::to_value(&unchanged).unwrap(), serde_json::to_value(&original).unwrap());
    let cleared = table_format::update_format(original.clone(), patch(json!({"column_widths":null,"cells":[]}))).unwrap();
    let cleared = serde_json::to_value(cleared).unwrap();
    assert!(cleared["format"].get("column_widths").is_none());
    assert!(cleared["format"].get("cells").is_none());
    assert_eq!(cleared["format"]["merges"], formatted()["format"]["merges"]);
    let replaced = table_format::replace_format(original, Default::default()).unwrap();
    assert!(serde_json::to_value(replaced).unwrap().get("format").is_none());
    for invalid in [json!({"cells":null}), json!({"merges":null}), json!({"unknown":true})] {
        assert!(serde_json::from_value::<TableFormatPatch>(invalid).is_err());
    }
}

fn export_table(element: Value) -> Vec<u8> {
    let deck = serde_json::from_value(json!({"version":1,"title":"Tables","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Tables","background":"FFFFFF","notes":"","elements":[element]}]})).unwrap();
    aislide_core::pptx::export_pptx(&deck).unwrap()
}

fn open(bytes: &[u8]) -> Value { execute_request(json!({"op":"open_presentation","id":"table-native","base64":STANDARD.encode(bytes)})).unwrap()["document"].clone() }
fn current(document: &Value) -> Value { document["deck"]["slides"][0]["elements"][0].clone() }
fn export_document(document: &Value) -> Vec<u8> { STANDARD.decode(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"].as_str().unwrap()).unwrap() }
fn transact(document: &Value, replacement: Value) -> aislide_core::Result<Value> {
    execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck/slides/0/elements/0","value":replacement}]}}))
}

fn formatted() -> Value {
    let mut value = table(); value["rows"][0][0] = json!("日本😀 & English");
    value["format"] = json!({
        "column_widths":{"unit":"relative","values":[1,2,3]},
        "row_heights":{"unit":"absolute","values":[40,60,80]},
        "merges":[{"row":0,"column":0,"row_span":2,"col_span":2}],
        "cells":[{"row":0,"column":0,"style":{
            "fill":"ABCDEF","outline":{"color":"102030","width":2},"padding":{"left":2,"right":3,"top":4,"bottom":5},"vertical":"middle",
            "text_format":{"paragraphs":[{"alignment":"center","runs":[{"text":"日本😀 & ","style":{"font_family":"Yu Gothic","font_size":28,"color":"FF0000"}},{"text":"English","style":{"font_family":"Aptos","italic":true,"language":"en-US"}}]}]}
        }}]
    }); value
}

#[test]
fn native_table_xml_has_full_merge_grid_dimensions_and_styles() {
    let bytes = export_table(formatted()); let package = Package::open(bytes.clone()).unwrap();
    let parsed = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let named = |name| parsed.descendants().filter(move |node| node.tag_name().name() == name).collect::<Vec<_>>();
    let columns = named("gridCol"); assert_eq!(columns.iter().map(|node| node.attribute("w").unwrap()).collect::<Vec<_>>(),vec!["952500","1905000","2857500"]);
    assert_eq!(named("tr").iter().map(|node| node.attribute("h").unwrap()).collect::<Vec<_>>(),vec!["381000","571500","762000"]);
    let cells = named("tc"); assert_eq!(cells.len(),9);
    assert_eq!(cells[0].attribute("gridSpan"),Some("2")); assert_eq!(cells[0].attribute("rowSpan"),Some("2"));
    assert_eq!(cells[1].attribute("hMerge"),Some("1")); assert_eq!(cells[1].attribute("rowSpan"),Some("2"));
    assert_eq!(cells[3].attribute("vMerge"),Some("1")); assert_eq!(cells[3].attribute("gridSpan"),Some("2"));
    assert_eq!(cells[4].attribute("hMerge"),Some("1")); assert_eq!(cells[4].attribute("vMerge"),Some("1"));
    let properties = named("tcPr"); assert_eq!(properties[0].attribute("anchor"),Some("ctr")); assert_eq!(properties[0].attribute("marR"),Some("28575"));
    assert_eq!(named("lnL")[0].attribute("w"),Some("19050"));
    let actual = current(&open(&bytes));
    assert_eq!(actual["rows"], formatted()["rows"]);
    assert_eq!(actual["format"]["merges"],formatted()["format"]["merges"]);
    assert_eq!(actual["format"]["column_widths"]["values"],json!([100.0,200.0,300.0]));
    let style = &actual["format"]["cells"][0]["style"];
    assert_eq!(style["fill"],"ABCDEF"); assert_eq!(style["outline"]["width"],2.0); assert_eq!(style["vertical"],"middle");
    assert_eq!(style["text_format"]["paragraphs"][0]["runs"][0]["style"]["font_family"],"Yu Gothic");
    assert_eq!(style["text_format"]["paragraphs"][0]["runs"][1]["style"]["italic"],true);
}

#[test]
fn legacy_native_table_does_not_grow_format_defaults() {
    let bytes = export_table(table()); let document = open(&bytes);
    assert!(current(&document).get("format").is_none(),"{}",current(&document));
    assert_eq!(export_document(&document),bytes);
}

#[test]
fn malformed_native_merge_flags_are_rejected() {
    let mut package = Package::open(export_table(table())).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen("<a:tc>","<a:tc hMerge=\"1\">",1);
    package.replace_part("ppt/slides/slide1.xml",xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let result = execute_request(json!({"op":"open_presentation","id":"invalid-merge","base64":STANDARD.encode(&bytes)})).unwrap();
    assert!(result["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().is_empty());
    assert!(result["warnings"].as_array().unwrap().iter().any(|warning| warning.as_str().unwrap().contains("merge grid")));
    assert_eq!(export_document(&result["document"]),bytes);
}

#[test]
fn native_partial_style_dimensions_split_and_undo_preserve_unknowns() {
    let mut package = Package::open(export_table(formatted())).unwrap();
    let sentinel = "<vendor:keep xmlns:vendor=\"urn:table-test\" value=\"42\"/>";
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen("<a:tbl>","<a:tbl xmlns:v=\"urn:table-test\" v:keep=\"table\">",1).replacen("<a:gridCol ","<a:gridCol v:keep=\"column\" ",1).replacen("<a:tr ","<a:tr v:keep=\"row\" ",1).replacen("<a:tc ","<a:tc v:keep=\"cell\" ",1).replacen("<a:tcPr ","<a:tcPr v:keep=\"properties\" ",1).replacen("</a:tcPr>",&format!("{sentinel}</a:tcPr>"),1);
    package.replace_part("ppt/slides/slide1.xml",xml.into_bytes()).unwrap();
    let original = package.save().unwrap(); let document = open(&original);
    let mut next = current(&document);
    next["format"]["column_widths"] = json!({"unit":"relative","values":[3,2,1]});
    next["format"]["row_heights"] = json!({"unit":"absolute","values":[50,70,60]});
    next["format"]["merges"] = json!([]);
    next["format"]["cells"][0]["style"]["fill"] = json!("FEDCBA");
    next["format"]["cells"][0]["style"]["vertical"] = json!("bottom");
    next["format"]["cells"][0]["style"]["padding"]["left"] = json!(8);
    next["rows"][2][2] = json!("Updated & 日本");
    let changed = transact(&document,next).unwrap(); let saved = export_document(&changed["document"]);
    let result = Package::open(saved.clone()).unwrap(); let xml = result.text("ppt/slides/slide1.xml").unwrap();
    for value in [sentinel,"v:keep=\"table\"","v:keep=\"column\"","v:keep=\"row\"","v:keep=\"cell\"","v:keep=\"properties\""] { assert!(xml.contains(value),"{value}"); }
    for (part,bytes) in package.parts().iter().filter(|(part,_)| part.as_str() != "ppt/slides/slide1.xml" && !part.starts_with("customXml/")) { assert_eq!(result.part(part).unwrap(),bytes,"non-target {part}"); }
    let actual = current(&open(&saved));
    assert!(actual["format"].get("merges").is_none());
    assert_eq!(actual["format"]["column_widths"]["values"],json!([300.0,200.0,100.0]));
    assert_eq!(actual["format"]["row_heights"]["values"],json!([50.0,70.0,60.0]));
    assert_eq!(actual["format"]["cells"][0]["style"]["fill"],"FEDCBA");
    assert_eq!(actual["format"]["cells"][0]["style"]["vertical"],"bottom");
    assert_eq!(actual["rows"][2][2],"Updated & 日本");
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    assert_eq!(export_document(&undone["document"]),original);
}

#[test]
fn native_rich_cell_edits_and_merge_keep_native_content() {
    let bytes = export_table(formatted()); let document = open(&bytes);
    let mut next = current(&document);
    next["format"]["cells"][0]["style"]["text_format"]["paragraphs"][0]["runs"][1]["style"]["underline"] = json!(true);
    let changed = transact(&document,next).unwrap();
    let actual = current(&open(&export_document(&changed["document"])));
    assert_eq!(actual["format"]["cells"][0]["style"]["text_format"]["paragraphs"][0]["runs"][1]["style"]["underline"],true);
    let simple = open(&export_table(table()));
    let merged = table_format::merge_cells(serde_json::from_value(current(&simple)).unwrap(),MergeRegion {row:0,column:0,row_span:2,col_span:2}).unwrap();
    let changed = transact(&simple,serde_json::to_value(merged).unwrap()).unwrap();
    assert_eq!(current(&open(&export_document(&changed["document"]))) ["format"]["merges"][0]["row_span"],2);
}

#[test]
fn fields_of_cells_fail_closed_and_what_only_the_words_have_stays() {
    for (fragment, stays) in [("field",None),("unknown-run",Some("custom=\"keep\"")),("independent-font",Some("<a:ea typeface=\"Different font\"/>"))] {
        let mut package = Package::open(export_table(table())).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap();
        let xml = match fragment {
            "field" => xml.replacen("<a:r>","<a:fld id=\"{00000000-0000-0000-0000-000000000001}\" type=\"slidenum\">",1).replacen("</a:r>","</a:fld>",1),
            "unknown-run" => xml.replacen("<a:rPr ","<a:rPr custom=\"keep\" ",1),
            _ => xml.replacen("<a:ea typeface=\"+mn-ea\"/>","<a:ea typeface=\"Different font\"/>",1),
        };
        package.replace_part("ppt/slides/slide1.xml",xml.into_bytes()).unwrap();
        let bytes = package.save().unwrap(); assert_ne!(bytes,export_table(table()),"{fragment}"); let document = open(&bytes); let mut next = current(&document);
        next["format"] = json!({"cells":[{"row":0,"column":0,"style":{"text_style":{"italic":true}}}]});
        let result = transact(&document,next);
        assert_eq!(export_document(&document),bytes);
        let Some(stays) = stays else { assert!(result.is_err(),"must preserve {fragment}"); continue; };
        let saved = export_document(&result.unwrap()["document"]);
        let xml = Package::open(saved.clone()).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
        assert_eq!((xml.matches(stays).count(),xml.matches(" i=\"1\"").count()),(1,1),"{fragment}");
        let table = current(&open(&saved)); let cell = table["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == 0 && cell["column"] == 0).unwrap();
        assert!(cell["style"].to_string().contains("\"italic\":true"),"{fragment}: {cell}");
    }
}

/// PowerPoint has given a cell of an own table a pattern, which the deck does not have. The pattern stays with every other edit, and a new fill takes its
/// place, as in any table of PowerPoint.
#[test]
fn a_new_fill_takes_the_place_of_a_pattern() {
    let mut package = Package::open(export_table(table())).unwrap();
    let pattern = "<a:pattFill prst=\"pct50\"><a:fgClr><a:schemeClr val=\"accent1\"/></a:fgClr></a:pattFill>";
    let plain = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
    let xml = plain.replacen("<a:solidFill><a:schemeClr val=\"accent1\"/></a:solidFill></a:tcPr>",&format!("{pattern}</a:tcPr>"),1);
    assert_ne!(xml,plain);
    package.replace_part("ppt/slides/slide1.xml",xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap(); let document = open(&bytes);
    assert_eq!(export_document(&document),bytes);
    let after = |style: Value| {
        let mut next = current(&document); next["format"] = json!({"cells":[{"row":0,"column":0,"style":style}]});
        let xml = Package::open(export_document(&transact(&document,next).unwrap()["document"])).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
        (xml.matches(pattern).count(),xml.matches("val=\"123456\"").count(),xml.matches(" i=\"1\"").count())
    };
    assert_eq!(after(json!({"text_style":{"italic":true}})),(1,0,1));
    assert_eq!(after(json!({"fill":"123456"})),(0,1,0));
}

/// A theme color with a change of its own is a color that the deck has, so it can get another one.
#[test]
fn a_cell_with_an_adjusted_theme_color_takes_another_fill() {
    let mut package = Package::open(export_table(table())).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen("<a:schemeClr val=\"accent1\"/>","<a:schemeClr val=\"accent1\"><a:lumMod val=\"50000\"/></a:schemeClr>",1);
    package.replace_part("ppt/slides/slide1.xml",xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap(); let document = open(&bytes);
    let fill = |table: &Value| table["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == 0 && cell["column"] == 0).unwrap()["style"]["fill"].clone();
    assert_eq!(fill(&current(&document)),"04403A");
    assert_eq!(export_document(&document),bytes);
    let mut next = current(&document);
    next["format"] = json!({"cells":[{"row":0,"column":0,"style":{"fill":"123456"}}]});
    assert_eq!(fill(&current(&open(&export_document(&transact(&document,next).unwrap()["document"])))),"123456");
}

#[test]
fn native_axis_edit_rejects_custom_structure_and_accepts_plain_generated_grid() {
    let bytes = export_table(table()); let document = open(&bytes);
    let added = table_format::insert_row(serde_json::from_value(current(&document)).unwrap(),3,vec!["J".into(),"K".into(),"L".into()]).unwrap();
    let changed = transact(&document,serde_json::to_value(&added).unwrap()).unwrap();
    assert_eq!(current(&open(&export_document(&changed["document"]))) ["rows"].as_array().unwrap().len(),4);
    let mut package = Package::open(bytes).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen("<a:tr ","<a:tr custom=\"keep\" ",1);
    package.replace_part("ppt/slides/slide1.xml",xml.into_bytes()).unwrap();
    let document = open(&package.save().unwrap());
    assert!(transact(&document,serde_json::to_value(added).unwrap()).is_err());
}

#[test]
fn grid_limits_cr_and_padding_nonfinite_are_checked() {
    let mut maximum = table(); maximum["rows"] = json!(vec![vec!["";8];12]); assert!(valid(maximum.clone()));
    let parsed: Element = serde_json::from_value(maximum.clone()).unwrap();
    assert!(table_format::insert_row(parsed.clone(),12,vec![String::new();8]).is_err());
    assert!(table_format::insert_column(parsed.clone(),8,vec![String::new();12]).is_err());
    assert!(table_format::remove_row(parsed.clone(),usize::MAX).is_err());
    assert!(table_format::merge_cells(parsed,MergeRegion {row:0,column:0,row_span:12,col_span:8}).is_ok());
    maximum["rows"] = json!(vec![vec!["";8];13]); assert!(!valid(maximum));
    let mut value = table(); value["rows"][0][0] = json!("before\rafter"); assert!(!valid(value));
    let style = table_format::CellStyle { padding:Some(table_format::CellPadding {left:f64::NAN,right:0.0,top:0.0,bottom:0.0}),..Default::default() };
    assert!(table_format::set_cell_style(element(),0,0,style).is_err());
}

#[test]
fn native_cell_style_add_remove_and_relative_resize_roundtrip() {
    let original = open(&export_table(table()));
    let style = table_format::CellStyle {
        fill:Some("none".into()),outline:Some(table_format::CellOutline {color:"223344".into(),width:1.0}),
        text_style:Some(aislide_core::rich_text::RunStyle {font_family:Some("Aptos".into()),font_size:Some(30.0),underline:Some(true),language:Some("en-US".into()),..Default::default()}),..Default::default()
    };
    let next = table_format::set_cell_style(serde_json::from_value(current(&original)).unwrap(),2,2,style).unwrap();
    let changed = transact(&original,serde_json::to_value(next).unwrap()).unwrap();
    let reopened = open(&export_document(&changed["document"]));
    let value = current(&reopened);
    let style = &value["format"]["cells"][0]["style"];
    assert_eq!(style["fill"],"none"); assert_eq!(style["outline"]["width"],1.0);
    assert_eq!(style["text_style"]["font_family"],"Aptos"); assert_eq!(style["text_style"]["font_size"],30.0);
    let next = table_format::set_cell_style(serde_json::from_value(value).unwrap(),2,2,Default::default()).unwrap();
    let changed = transact(&reopened,serde_json::to_value(next).unwrap()).unwrap();
    assert!(current(&open(&export_document(&changed["document"]))).get("format").is_none());
    let mut next = current(&original); next["width"] = json!(900.0); next["height"] = json!(240.0);
    next["format"] = json!({"column_widths":{"unit":"relative","values":[1,2,3]},"row_heights":{"unit":"relative","values":[1,1,2]}});
    let changed = transact(&original,next).unwrap();
    let actual = current(&open(&export_document(&changed["document"])));
    assert_eq!(actual["format"]["column_widths"]["values"],json!([150.0,300.0,450.0]));
    assert_eq!(actual["format"]["row_heights"]["values"],json!([60.0,60.0,120.0]));
}

#[test]
fn issue116_powerpoint_resaved_table_supports_local_row_col_edits_and_reports_custom_diff_path() {
    // Export a formatted 4x2 table and inject the exact PowerPoint resave artifacts:
    // a16:rowId on each a:tr, a16:colId on each a:gridCol, and empty <a:bodyPr/> on cells.
    let mut tbl = table();
    tbl["rows"] = json!([["区分","内容"],["検証","合成の行1"],["訂正","合成の行2"],["検証","合成の行3"]]);
    tbl["format"] = json!({"cells":[
        {"row":0,"column":0,"style":{"fill":"1F3A5F","text_style":{"bold":true,"color":"FFFFFF"}}},
        {"row":0,"column":1,"style":{"fill":"1F3A5F","text_style":{"bold":true,"color":"FFFFFF"}}},
        {"row":1,"column":0,"style":{"fill":"E2F0D9","text_style":{"bold":true,"color":"1E5E20"}}},
        {"row":2,"column":0,"style":{"fill":"FBE3E0","text_style":{"bold":true,"color":"8E2B22"}}},
        {"row":3,"column":0,"style":{"fill":"E2F0D9","text_style":{"bold":true,"color":"1E5E20"}}}
    ]});
    let mut pkg = Package::open(export_table(tbl)).unwrap();
    let mut xml = pkg.text("ppt/slides/slide1.xml").unwrap().to_owned();
    let a16 = "http://schemas.microsoft.com/office/drawing/2014/main";
    // Add a16:colId to every a:gridCol
    let mut col_idx = 0u32;
    let mut col_from = 0;
    while let Some(rel) = xml[col_from..].find("<a:gridCol ") {
        let pos = col_from + rel;
        let end = xml[pos..].find("/>").unwrap() + pos;
        col_idx += 1;
        let replacement = format!("{}><a:extLst><a:ext uri=\"{{9D8B030D-6E8A-4147-A177-3AD203B41FA5}}\"><a16:colId xmlns:a16=\"{a16}\" val=\"{}\"/></a:ext></a:extLst></a:gridCol>", &xml[pos..end], 1000 + col_idx);
        let next_pos = pos + replacement.len();
        xml.replace_range(pos..end + 2, &replacement);
        col_from = next_pos;
    }
    assert_eq!(col_idx, 2);
    // Add a16:rowId to every a:tr
    let mut row_idx = 0u32;
    let mut search_from = 0;
    while let Some(rel) = xml[search_from..].find("</a:tr>") {
        let pos = search_from + rel;
        row_idx += 1;
        let ext = format!("<a:extLst><a:ext uri=\"{{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}}\"><a16:rowId xmlns:a16=\"{a16}\" val=\"{}\"/></a:ext></a:extLst>", 2000 + row_idx);
        xml.insert_str(pos, &ext);
        search_from = pos + ext.len() + "</a:tr>".len();
    }
    assert_eq!(row_idx, 4);
    // Rewrite default bodyPr to empty <a:bodyPr/>
    xml = xml.replace("<a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" wrap=\"square\" anchor=\"t\"><a:noAutofit/></a:bodyPr>", "<a:bodyPr/>");
    pkg.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let resaved = pkg.save().unwrap();
    let doc = open(&resaved);

    // 1. remove_row succeeds and preserves surviving a16:rowId / a16:colId without overwriting them.
    let removed = table_format::remove_row(serde_json::from_value(current(&doc)).unwrap(), 3).unwrap();
    let changed = transact(&doc, serde_json::to_value(&removed).unwrap()).unwrap();
    let out_bytes = export_document(&changed["document"]);
    let out_xml = Package::open(out_bytes.clone()).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
    assert!(out_xml.contains("val=\"2001\"") && out_xml.contains("val=\"2002\"") && out_xml.contains("val=\"2003\""), "surviving rowIds kept");
    assert!(!out_xml.contains("val=\"2004\""), "deleted rowId removed");
    assert!(out_xml.contains("val=\"1001\"") && out_xml.contains("val=\"1002\""), "colIds kept");
    assert_eq!(current(&open(&out_bytes))["rows"].as_array().unwrap().len(), 3);

    // 2. insert_row succeeds and preserves existing rowIds while adding a new row cleanly.
    let added = table_format::insert_row(serde_json::from_value(current(&doc)).unwrap(), 4, vec!["検証".into(), "合成の行4".into()]).unwrap();
    let changed2 = transact(&doc, serde_json::to_value(&added).unwrap()).unwrap();
    let out_bytes2 = export_document(&changed2["document"]);
    let out_xml2 = Package::open(out_bytes2.clone()).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
    for id in ["2001", "2002", "2003", "2004", "1001", "1002"] { assert!(out_xml2.contains(&format!("val=\"{id}\"")), "missing {id}"); }
    assert_eq!(current(&open(&out_bytes2))["rows"].as_array().unwrap().len(), 5);

    // 3. insert_column and remove_column also succeed and preserve surviving colIds and rowIds.
    let col_added = table_format::insert_column(serde_json::from_value(current(&doc)).unwrap(), 2, vec!["備考".into(), "A".into(), "B".into(), "C".into()]).unwrap();
    let changed3 = transact(&doc, serde_json::to_value(&col_added).unwrap()).unwrap();
    let out_xml3 = Package::open(export_document(&changed3["document"])).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned();
    for id in ["2001", "2002", "2003", "2004", "1001", "1002"] { assert!(out_xml3.contains(&format!("val=\"{id}\"")), "missing {id}"); }

    // 4. Genuine unknown custom extension is still rejected with the first differing XML path!
    let mut unknown_pkg = Package::open(resaved).unwrap();
    let bad_xml = unknown_pkg.text("ppt/slides/slide1.xml").unwrap().replacen("<a:tr ", "<a:tr custom=\"keep\" ", 1);
    unknown_pkg.replace_part("ppt/slides/slide1.xml", bad_xml.into_bytes()).unwrap();
    let bad_doc = open(&unknown_pkg.save().unwrap());
    let err = transact(&bad_doc, serde_json::to_value(&removed).unwrap()).unwrap_err().to_string();
    assert!(err.contains("first difference at a:tbl/a:tr[1]"), "{err}");
}

#[test]
fn issue117_set_cell_style_and_update_format_cells_patch_and_replace_warns() {
    let mut tbl = table();
    tbl["rows"] = json!([["区分","内容"],["検証","合成の行1"],["訂正","合成の行2"],["検証","合成の行3"]]);
    tbl["format"] = json!({"cells":[
        {"row":0,"column":0,"style":{"fill":"1F3A5F","text_style":{"bold":true,"color":"FFFFFF"}}},
        {"row":0,"column":1,"style":{"fill":"1F3A5F","text_style":{"bold":true,"color":"FFFFFF"}}},
        {"row":1,"column":0,"style":{"fill":"E2F0D9","text_style":{"bold":true,"color":"1E5E20"}}},
        {"row":2,"column":0,"style":{"fill":"FBE3E0","text_style":{"bold":true,"color":"8E2B22"}}},
        {"row":3,"column":0,"style":{"fill":"E2F0D9","text_style":{"bold":true,"color":"1E5E20"}}}
    ]});
    let doc = open(&export_table(tbl));
    let slide_id = doc["deck"]["slides"][0]["id"].as_str().unwrap().to_owned();

    // 1. set_cell_style with alignment + vertical preserves fill and text_style (bold + color).
    let aligned = execute_request(json!({"op":"edit_table","document":doc,"expected_revision":0,"slide_id":slide_id,"id":"table-1","operations":[
        {"op":"set_cell_style","row":1,"column":0,"style":{"text_format":{"alignment":"center"},"vertical":"middle"}}
    ]})).unwrap();
    assert!(aligned.get("render_warnings").is_none() || aligned["render_warnings"].as_array().unwrap().is_empty());
    let aligned_tbl = current(&aligned["document"]);
    let cells = aligned_tbl["format"]["cells"].as_array().unwrap();
    let r1c0 = cells.iter().find(|c| c["row"] == 1 && c["column"] == 0).unwrap();
    assert_eq!(r1c0["style"]["fill"], "E2F0D9");
    assert_eq!(r1c0["style"]["text_style"]["bold"], true);
    assert_eq!(r1c0["style"]["text_style"]["color"], "1E5E20");
    assert_eq!(r1c0["style"]["text_format"]["alignment"], "center");
    assert_eq!(r1c0["style"]["vertical"], "middle");

    // 2. Nested partial patch (italic: true, bold: false) keeps color; explicit null clears fill.
    let nested = execute_request(json!({"op":"edit_table","document":aligned["document"],"expected_revision":1,"slide_id":slide_id,"id":"table-1","operations":[
        {"op":"set_cell_style","row":1,"column":0,"style":{"fill":null,"text_style":{"bold":false,"italic":true}}}
    ]})).unwrap();
    let nested_tbl = current(&nested["document"]);
    let r1c0_after = nested_tbl["format"]["cells"].as_array().unwrap().iter().find(|c| c["row"] == 1 && c["column"] == 0).unwrap();
    assert!(r1c0_after["style"].get("fill").is_none());
    assert_eq!(r1c0_after["style"]["text_style"]["bold"], false);
    assert_eq!(r1c0_after["style"]["text_style"]["italic"], true);
    assert_eq!(r1c0_after["style"]["text_style"]["color"], "1E5E20");

    // 3. update_format with nonempty cells merges per-(row,column) and keeps all other cells intact.
    let merged = execute_request(json!({"op":"edit_table","document":aligned["document"],"expected_revision":1,"slide_id":slide_id,"id":"table-1","operations":[
        {"op":"update_format","format":{"cells":[{"row":3,"column":0,"style":{"vertical":"middle"}}]}}
    ]})).unwrap();
    let merged_tbl = current(&merged["document"]);
    let merged_cells = merged_tbl["format"]["cells"].as_array().unwrap();
    assert_eq!(merged_cells.len(), 5);
    let r3c0 = merged_cells.iter().find(|c| c["row"] == 3 && c["column"] == 0).unwrap();
    assert_eq!(r3c0["style"]["fill"], "E2F0D9");
    assert_eq!(r3c0["style"]["text_style"]["color"], "1E5E20");
    assert_eq!(r3c0["style"]["vertical"], "middle");

    // 4. replace_cell_style explicitly replaces the cell and reports cleared properties in render_warnings.
    let replaced = execute_request(json!({"op":"edit_table","document":aligned["document"],"expected_revision":1,"slide_id":slide_id,"id":"table-1","operations":[
        {"op":"replace_cell_style","row":2,"column":0,"style":{"vertical":"middle"}}
    ]})).unwrap();
    let replaced_tbl = current(&replaced["document"]);
    let r2c0 = replaced_tbl["format"]["cells"].as_array().unwrap().iter().find(|c| c["row"] == 2 && c["column"] == 0).unwrap();
    assert!(r2c0["style"].get("fill").is_none());
    assert!(r2c0["style"].get("text_style").is_none());
    let warnings = replaced["render_warnings"].as_array().expect("replace_cell_style must report cleared properties");
    assert_eq!(warnings[0]["code"], "TABLE_STYLE_CLEARED");
    assert_eq!(warnings[0]["element_id"], "table-1[2,0]");
    assert!(warnings[0]["message"].as_str().unwrap().contains("fill") && warnings[0]["message"].as_str().unwrap().contains("text_style"));

    // 5. Unsupported text_format.vertical is rejected cleanly by CellTextFormatPatch deserialization.
    assert!(execute_request(json!({"op":"edit_table","document":aligned["document"],"expected_revision":1,"slide_id":slide_id,"id":"table-1","operations":[
        {"op":"set_cell_style","row":2,"column":0,"style":{"text_format":{"alignment":"center","vertical":"middle"}}}
    ]})).is_err());
}

#[test]
fn pr121_combined_axis_and_format_edit_in_one_edit_table_survives_export_and_reopen() {
    let mut tbl = table();
    tbl["rows"] = json!([["区分","内容"],["検証","合成の行1"],["訂正","合成の行2"],["検証","合成の行3"]]);
    tbl["format"] = json!({"cells":[
        {"row":0,"column":0,"style":{"fill":"1F3A5F","text_style":{"bold":true,"color":"FFFFFF"}}},
        {"row":0,"column":1,"style":{"fill":"1F3A5F","text_style":{"bold":true,"color":"FFFFFF"}}},
        {"row":1,"column":0,"style":{"fill":"E2F0D9","text_style":{"bold":true,"color":"1E5E20"}}}
    ]});
    let mut pkg = Package::open(export_table(tbl)).unwrap();
    let mut xml = pkg.text("ppt/slides/slide1.xml").unwrap().to_owned();
    let a16 = "http://schemas.microsoft.com/office/drawing/2014/main";
    let mut row_idx = 0u32;
    let mut search_from = 0;
    while let Some(rel) = xml[search_from..].find("</a:tr>") {
        let pos = search_from + rel;
        row_idx += 1;
        let ext = format!("<a:extLst><a:ext uri=\"{{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}}\"><a16:rowId xmlns:a16=\"{a16}\" val=\"{}\"/></a:ext></a:extLst>", 3000 + row_idx);
        xml.insert_str(pos, &ext);
        search_from = pos + ext.len() + "</a:tr>".len();
    }
    xml = xml.replace("<a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" wrap=\"square\" anchor=\"t\"><a:noAutofit/></a:bodyPr>", "<a:bodyPr/>");
    pkg.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let doc = open(&pkg.save().unwrap());
    let slide_id = doc["deck"]["slides"][0]["id"].as_str().unwrap().to_owned();

    // Combine remove_row + set_cell_style + update_format (column_widths) in a single edit_table call.
    let combined_row = execute_request(json!({"op":"edit_table","document":doc,"expected_revision":0,"slide_id":slide_id,"id":"table-1","operations":[
        {"op":"remove_row","index":3},
        {"op":"set_cell_style","row":1,"column":0,"style":{"fill":"DDEEFF","text_format":{"alignment":"center"},"vertical":"middle"}},
        {"op":"update_format","format":{"column_widths":{"unit":"relative","values":[1,3]}}}
    ]})).unwrap();
    let reopened_row = current(&open(&export_document(&combined_row["document"])));
    assert_eq!(reopened_row["rows"].as_array().unwrap().len(), 3);
    let r1c0 = reopened_row["format"]["cells"].as_array().unwrap().iter().find(|c| c["row"] == 1 && c["column"] == 0).unwrap();
    assert_eq!(r1c0["style"]["fill"], "DDEEFF");
    assert_eq!(r1c0["style"]["vertical"], "middle");
    assert_eq!(r1c0["style"]["text_format"]["paragraphs"][0]["alignment"], "center");
    assert_eq!(r1c0["style"]["text_format"]["paragraphs"][0]["runs"][0]["style"]["color"], "1E5E20");
    assert_eq!(r1c0["style"]["text_format"]["paragraphs"][0]["runs"][0]["style"]["bold"], true);
    let widths = reopened_row["format"]["column_widths"]["values"].as_array().unwrap();
    assert!((widths[1].as_f64().unwrap() / widths[0].as_f64().unwrap() - 3.0).abs() < 0.01, "{widths:?}");

    // Combine insert_column + set_cell_style on a surviving cell + row_heights in a single edit_table call.
    let combined_col = execute_request(json!({"op":"edit_table","document":doc,"expected_revision":0,"slide_id":slide_id,"id":"table-1","operations":[
        {"op":"insert_column","index":2,"values":["備考","メモ1","メモ2","メモ3"]},
        {"op":"set_cell_style","row":0,"column":1,"style":{"fill":"224466"}},
        {"op":"update_format","format":{"row_heights":{"unit":"relative","values":[2,1,1,1]}}}
    ]})).unwrap();
    let reopened_col = current(&open(&export_document(&combined_col["document"])));
    assert_eq!(reopened_col["rows"][0].as_array().unwrap().len(), 3);
    assert_eq!(reopened_col["rows"][1][2], "メモ1");
    let r0c1 = reopened_col["format"]["cells"].as_array().unwrap().iter().find(|c| c["row"] == 0 && c["column"] == 1).unwrap();
    assert_eq!(r0c1["style"]["fill"], "224466");
    let heights = reopened_col["format"]["row_heights"]["values"].as_array().unwrap();
    assert!((heights[0].as_f64().unwrap() / heights[1].as_f64().unwrap() - 2.0).abs() < 0.01, "{heights:?}");
}

/// Rewrites an exported table the way PowerPoint does when it saves the file: every `a:gridCol` gets an
/// `a16:colId` (`col_base + 1`, ...), every `a:tr` an `a16:rowId` (`row_base + 1`, ...), and each default
/// cell `a:bodyPr` becomes empty.
fn resaved_by_powerpoint(element: Value, row_base: u32, col_base: u32) -> Vec<u8> {
    const A16: &str = "http://schemas.microsoft.com/office/drawing/2014/main";
    let mut package = Package::open(export_table(element)).unwrap();
    let source = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
    let mut xml = String::new();
    let mut columns = 0;
    for (index, piece) in source.split("<a:gridCol ").enumerate() {
        if index == 0 { xml.push_str(piece); continue; }
        let (attributes, rest) = piece.split_once("/>").unwrap();
        columns += 1;
        xml.push_str(&format!("<a:gridCol {attributes}><a:extLst><a:ext uri=\"{{9D8B030D-6E8A-4147-A177-3AD203B41FA5}}\"><a16:colId xmlns:a16=\"{A16}\" val=\"{}\"/></a:ext></a:extLst></a:gridCol>{rest}", col_base + columns));
    }
    let source = xml;
    let mut xml = String::new();
    let mut rows = 0;
    let mut pieces = source.split("</a:tr>").peekable();
    while let Some(piece) = pieces.next() {
        xml.push_str(piece);
        if pieces.peek().is_none() { break; }
        rows += 1;
        xml.push_str(&format!("<a:extLst><a:ext uri=\"{{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}}\"><a16:rowId xmlns:a16=\"{A16}\" val=\"{}\"/></a:ext></a:extLst></a:tr>", row_base + rows));
    }
    let default_body = "<a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" wrap=\"square\" anchor=\"t\"><a:noAutofit/></a:bodyPr>";
    assert!(columns > 0 && rows > 0 && xml.contains(default_body), "the fixture needs a generated grid, rows and default cell bodies");
    package.replace_part("ppt/slides/slide1.xml", xml.replace(default_body, "<a:bodyPr/>").into_bytes()).unwrap();
    package.save().unwrap()
}

/// The `a16:rowId` of every `a:tr` and the `a16:colId` of every `a:gridCol`, in document order (`None` where absent).
fn axis_ids(bytes: &[u8]) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let package = Package::open(bytes.to_vec()).unwrap();
    let parsed = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let ids = |track: &str, id: &str| parsed.descendants().filter(|node| node.tag_name().name() == track)
        .map(|node| node.descendants().find(|child| child.tag_name().name() == id).map(|child| child.attribute("val").unwrap().parse().unwrap()))
        .collect::<Vec<Option<u32>>>();
    (ids("tr", "rowId"), ids("gridCol", "colId"))
}

/// Replaces the opened table with `next`, exports the document and returns the row and column IDs of the saved table.
/// The saved table must read back exactly as a fresh export of the edited table does.
fn saved_axis_ids(document: &Value, next: Element) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let changed = transact(document, serde_json::to_value(&next).unwrap()).unwrap();
    let saved = export_document(&changed["document"]);
    assert_eq!(current(&open(&saved)), current(&open(&export_table(current(&changed["document"])))));
    axis_ids(&saved)
}

#[test]
fn pr121_local_axis_edits_keep_the_ids_of_remaining_tracks_at_every_index() {
    // The formatted table covers a row that becomes or stops being the header, banded default fills that shift
    // with the row index, and a rich cell.
    let mut formatted = table();
    formatted["rows"] = json!([["区分","内容"],["検証","合成の行1"],["訂正","合成の行2"],["検証","合成の行3"]]);
    formatted["format"] = json!({"cells":[
        {"row":0,"column":0,"style":{"fill":"1F3A5F","text_style":{"bold":true,"color":"FFFFFF"}}},
        {"row":1,"column":0,"style":{"fill":"E2F0D9","text_style":{"bold":true,"color":"1E5E20"}}},
        {"row":2,"column":1,"style":{"text_format":{"paragraphs":[{"alignment":"center","runs":[{"text":"合成の","style":{"italic":true}},{"text":"行2","style":{"color":"FF0000"}}]}]}}}
    ]});
    let mut plain = table();
    plain["rows"] = json!([["A","B"],["C","D"],["E","F"],["G","H"]]);
    for element in [formatted, plain] {
        let document = open(&resaved_by_powerpoint(element, 2000, 1000));
        let opened = || -> Element { serde_json::from_value(current(&document)).unwrap() };
        let rows: Vec<_> = (2001..=2004).map(Some).collect();
        let columns: Vec<_> = (1001..=1002).map(Some).collect();
        for index in 0..4 {
            let mut remaining = rows.clone(); remaining.remove(index);
            assert_eq!(saved_axis_ids(&document, table_format::remove_row(opened(), index).unwrap()), (remaining, columns.clone()), "remove_row {index}");
        }
        for index in 0..=4 {
            let mut widened = rows.clone(); widened.insert(index, None);
            assert_eq!(saved_axis_ids(&document, table_format::insert_row(opened(), index, vec!["新".into(), "行".into()]).unwrap()), (widened, columns.clone()), "insert_row {index}");
        }
        for index in 0..2 {
            let mut remaining = columns.clone(); remaining.remove(index);
            assert_eq!(saved_axis_ids(&document, table_format::remove_column(opened(), index).unwrap()), (rows.clone(), remaining), "remove_column {index}");
        }
        for index in 0..=2 {
            let mut widened = columns.clone(); widened.insert(index, None);
            assert_eq!(saved_axis_ids(&document, table_format::insert_column(opened(), index, vec!["新".into(), "列1".into(), "列2".into(), "列3".into()]).unwrap()), (rows.clone(), widened), "insert_column {index}");
        }
    }
}

#[test]
fn pr121_axis_edits_among_identical_rows_or_columns_keep_the_leading_ids() {
    // Rows 1-2 and columns 1-2 have the same text and formatting. The document does not record which of two
    // identical tracks an edit named, so the leading tracks of the run keep their IDs whichever index was edited:
    // no ID moves to a track with other content or repeats, and the added track has none.
    let twin_style = || -> table_format::CellStyle { serde_json::from_value(json!({"fill":"E2F0D9","text_style":{"bold":true}})).unwrap() };
    let mut element = table();
    element["rows"] = json!([["区分","同じ列","同じ列","備考"],["検証","同じ","同じ","A"],["検証","同じ","同じ","A"],["訂正","別","別","B"]]);
    element["format"] = json!({"cells":[{"row":1,"column":0,"style":twin_style()},{"row":2,"column":0,"style":twin_style()}]});
    let document = open(&resaved_by_powerpoint(element, 2000, 1000));
    let opened = || -> Element { serde_json::from_value(current(&document)).unwrap() };
    let rows: Vec<_> = (2001..=2004).map(Some).collect();
    let columns: Vec<_> = (1001..=1004).map(Some).collect();
    for index in [1, 2] {
        assert_eq!(saved_axis_ids(&document, table_format::remove_row(opened(), index).unwrap()), (vec![Some(2001), Some(2002), Some(2004)], columns.clone()), "remove_row {index}");
        assert_eq!(saved_axis_ids(&document, table_format::remove_column(opened(), index).unwrap()), (rows.clone(), vec![Some(1001), Some(1002), Some(1004)]), "remove_column {index}");
    }
    for index in [1, 2, 3] {
        let twin_row = table_format::insert_row(opened(), index, vec!["検証".into(), "同じ".into(), "同じ".into(), "A".into()]).unwrap();
        let twin_row = table_format::set_cell_style(twin_row, index, 0, twin_style()).unwrap();
        assert_eq!(saved_axis_ids(&document, twin_row), (vec![Some(2001), Some(2002), Some(2003), None, Some(2004)], columns.clone()), "insert_row {index}");
        let twin_column = table_format::insert_column(opened(), index, vec!["同じ列".into(), "同じ".into(), "同じ".into(), "別".into()]).unwrap();
        assert_eq!(saved_axis_ids(&document, twin_column), (rows.clone(), vec![Some(1001), Some(1002), Some(1003), None, Some(1004)]), "insert_column {index}");
    }
}

#[test]
fn pr121_axis_edit_together_with_a_cell_change_rewrites_the_table_without_ids() {
    // A grid change that comes with another change to the remaining cells is written from the document as a whole
    // table. No ID is kept then, rather than some staying on tracks they may not belong to.
    let mut element = table();
    element["rows"] = json!([["A","B"],["C","D"],["E","F"],["G","H"]]);
    let document = open(&resaved_by_powerpoint(element, 2000, 1000));
    let removed = table_format::remove_row(serde_json::from_value(current(&document)).unwrap(), 1).unwrap();
    let next = table_format::replace_cell_text(removed, 2, 1, "変更".into()).unwrap();
    assert_eq!(saved_axis_ids(&document, next), (vec![None; 3], vec![None; 2]));
}

#[test]
fn pr121_edits_that_keep_the_grid_size_leave_every_id_in_place() {
    // Without a change of the grid size the cells are patched where they are, so every `a:tr` and `a:gridCol` keeps
    // its ID. That includes a row removed and another added since the file was opened: the IDs stay with the positions.
    let mut element = table();
    element["rows"] = json!([["A","B"],["C","D"],["E","F"],["G","H"]]);
    let document = open(&resaved_by_powerpoint(element, 2000, 1000));
    let opened = || -> Element { serde_json::from_value(current(&document)).unwrap() };
    let ids = ((2001..=2004).map(Some).collect::<Vec<_>>(), (1001..=1002).map(Some).collect::<Vec<_>>());
    assert_eq!(saved_axis_ids(&document, table_format::replace_cell_text(opened(), 2, 1, "変更".into()).unwrap()), ids);
    let exchanged = table_format::insert_row(table_format::remove_row(opened(), 1).unwrap(), 3, vec!["I".into(), "J".into()]).unwrap();
    assert_eq!(saved_axis_ids(&document, exchanged), ids);
}


/// Four rows and three columns, each cell with a color of its own, so that a look that moves to another cell is seen. The first row is the tallest:
/// a file whose rows have one height says nothing of them.
fn colored() -> Value {
    let color = |row: usize, column: usize| format!("{:02X}{:02X}FF", 0x40 + row * 0x20, 0x40 + column * 0x20);
    let cells: Vec<Value> = (0..4).flat_map(|row| (0..3).map(move |column| json!({"row":row,"column":column,"style":{"fill":color(row, column)}}))).collect();
    json!({"type":"table","id":"table-1","x":40,"y":100,"width":600,"height":240,"font_size":18,"rows":[["Region", "Sales", "Growth"], ["Tokyo", "1,200", "+12%"], ["Osaka", "800", "+3%"], ["Nagoya", "450", "-4%"]],
        "format":{"column_widths":{"unit":"absolute","values":[300, 180, 120]},"row_heights":{"unit":"absolute","values":[78, 54, 54, 54]},"cells":cells}})
}

fn fill(table: &Value, row: usize, column: usize) -> Option<String> {
    table["format"]["cells"].as_array()?.iter().find(|cell| cell["row"] == row && cell["column"] == column)?["style"]["fill"].as_str().map(String::from)
}

/// Whoever writes only the words of a table, as an editor does that knows nothing of its looks, means the looks too: each stays with its row and column.
#[test]
fn a_table_that_gets_other_rows_keeps_the_looks_of_its_cells() {
    let start = colored();
    let rows = |change: &dyn Fn(&mut Vec<Vec<String>>)| -> Value { let mut rows: Vec<Vec<String>> = serde_json::from_value(start["rows"].clone()).unwrap(); change(&mut rows); json!(rows) };
    // For every row and column of the new table the one whose look it has.
    let cases: Vec<(&str, Value, Vec<usize>, Vec<usize>)> = vec![
        ("a row at the end", rows(&|rows| rows.push(vec![String::new(); 3])), vec![0, 1, 2, 3, 3], vec![0, 1, 2]),
        ("a row among the others", rows(&|rows| rows.insert(2, vec!["Kyoto".into(), "600".into(), "+1%".into()])), vec![0, 1, 1, 2, 3], vec![0, 1, 2]),
        ("a row less", rows(&|rows| { rows.remove(2); }), vec![0, 1, 3], vec![0, 1, 2]),
        ("the last row less", rows(&|rows| { rows.pop(); }), vec![0, 1, 2], vec![0, 1, 2]),
        ("a column at the end", rows(&|rows| for row in rows { row.push(String::new()); }), vec![0, 1, 2, 3], vec![0, 1, 2, 2]),
        ("a column less", rows(&|rows| for row in rows { row.remove(1); }), vec![0, 1, 2, 3], vec![0, 2]),
        ("a row less and another word", rows(&|rows| { rows.remove(1); rows[2][0] = "Nagoya and Gifu".into(); }), vec![0, 2, 3], vec![0, 1, 2]),
        ("another word", rows(&|rows| rows[1][0] = "Tokyo and Yokohama".into()), vec![0, 1, 2, 3], vec![0, 1, 2]),
    ];
    let bytes = export_table(start.clone());
    let opened = open(&bytes);
    let made = execute_request(json!({"op":"new_document","id":"rows","deck":opened["deck"]})).unwrap();
    for document in [&opened, &made] {
        for (name, rows, down, across) in &cases {
            let mut next = current(document);
            next["rows"] = rows.clone();
            let changed = transact(document, next).unwrap_or_else(|error| panic!("{name}: {error}"));
            for (document, way) in [(changed["document"].clone(), "after the edit"), (open(&export_document(&changed["document"])), "from its file")] {
                let table = current(&document);
                assert_eq!(table["rows"], *rows, "{name} {way}");
                for (row, was) in down.iter().enumerate() {
                    for (column, had) in across.iter().enumerate() { assert_eq!(fill(&table, row, column), fill(&start, *was, *had), "{name} {way}: {row} {column}"); }
                }
                let tracks = |field: &str| table["format"][field]["values"].as_array().unwrap().iter().map(|value| value.as_f64().unwrap()).collect::<Vec<_>>();
                assert_eq!((tracks("row_heights").len(), tracks("column_widths").len()), (down.len(), across.len()), "{name} {way}");
                assert!((tracks("column_widths").iter().sum::<f64>() - table["width"].as_f64().unwrap()).abs() < 0.01 && (tracks("row_heights").iter().sum::<f64>() - table["height"].as_f64().unwrap()).abs() < 0.01, "{name} {way}: {table}");
            }
            let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
            assert_eq!(undone["document"]["deck"], document["deck"], "{name}");
        }
        // Whoever names the looks as well means what is written, and a look of a cell that is gone is a mistake.
        let mut wrong = current(document);
        wrong["rows"] = rows(&|rows| { rows.pop(); });
        wrong["format"]["cells"].as_array_mut().unwrap().pop();
        let error = transact(document, wrong).unwrap_err().to_string();
        assert!(error.contains("table-1"), "{error}");
    }
}

/// Two rows with the same words are told apart by their neighbors, or it does not matter which of them goes. Words with a format of their own keep it.
#[test]
fn rows_that_are_alike_and_words_with_a_format_stay_what_they_are() {
    let mut table = colored();
    table["rows"] = json!([["Region", "Sales", "Growth"], ["Open", "0", ""], ["Open", "0", ""], ["Total", "2,450", "+6%"]]);
    table["format"]["cells"][9]["style"]["text_format"] = json!({"paragraphs":[{"runs":[{"text":"Tot","style":{"bold":true}},{"text":"al"}]}]});
    let document = open(&export_table(table.clone()));
    let mut next = current(&document);
    next["rows"] = json!([["Region", "Sales", "Growth"], ["Open", "0", ""], ["Total", "2,450", "+6%"]]);
    let changed = transact(&document, next).unwrap();
    for document in [changed["document"].clone(), open(&export_document(&changed["document"]))] {
        let now = current(&document);
        assert_eq!((fill(&now, 0, 0), fill(&now, 2, 0)), (fill(&table, 0, 0), fill(&table, 3, 0)));
        assert!([fill(&table, 1, 0), fill(&table, 2, 0)].contains(&fill(&now, 1, 0)));
        let cell = now["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == 2 && cell["column"] == 0).unwrap();
        assert_eq!((&cell["style"]["text_format"]["paragraphs"][0]["runs"][0]["text"], &cell["style"]["text_format"]["paragraphs"][0]["runs"][0]["style"]["bold"]), (&json!("Tot"), &json!(true)));
    }
}

/// Whoever names the cells, the rows and the columns that change is taken at the word, whatever the words look like afterwards. Only for somebody who writes
/// all the words anew they tell which row is which.
#[test]
fn an_edit_that_names_its_rows_and_columns_leaves_the_looks_where_they_are() {
    let marked = json!({"type":"table","id":"table-1","x":40,"y":100,"width":600,"height":240,"font_size":18,"rows":[["Region", "Sales"], ["Tokyo", "1,200"], ["Osaka", "800"]],"format":{"cells":[{"row":1,"column":0,"style":{"fill":"FF4040"}}]}});
    let text = |row: usize, column: usize, text: &str| json!({"op":"set_cell_text","row":row,"column":column,"text":text});
    // The operations, the words that they give, and where a look is that follows the words. What is new looks like what is beside it.
    let cases = [
        ("a row less", json!([text(1, 0, "Osaka"), text(1, 1, "800"), {"op":"remove_row","index":2}]), json!([["Region", "Sales"], ["Osaka", "800"]]), vec![]),
        ("a row more", json!([text(1, 0, "Kyoto"), text(1, 1, "600"), text(2, 0, "Tokyo"), text(2, 1, "1,200"), {"op":"insert_row","index":3,"values":["Osaka", "800"]}]), json!([["Region", "Sales"], ["Kyoto", "600"], ["Tokyo", "1,200"], ["Osaka", "800"]]), vec![(1, 0), (2, 0)]),
        ("a column less", json!([text(0, 0, "Sales"), text(1, 0, "1,200"), text(2, 0, "800"), {"op":"remove_column","index":1}]), json!([["Sales"], ["1,200"], ["800"]]), vec![]),
        ("a column more", json!([text(0, 0, "Area"), text(1, 0, "East"), text(2, 0, "West"), text(0, 1, "Region"), text(1, 1, "Tokyo"), text(2, 1, "Osaka"), {"op":"insert_column","index":2,"values":["Sales", "1,200", "800"]}]),
            json!([["Area", "Region", "Sales"], ["East", "Tokyo", "1,200"], ["West", "Osaka", "800"]]), vec![(1, 0), (1, 1)]),
    ];
    let opened = open(&export_table(marked));
    let made = execute_request(json!({"op":"new_document","id":"rows","deck":opened["deck"]})).unwrap();
    let looks = |document: &Value| current(document)["format"]["cells"].as_array().into_iter().flatten().filter(|cell| cell["style"]["fill"] == "FF4040").map(|cell| (cell["row"].as_u64().unwrap(), cell["column"].as_u64().unwrap())).collect::<std::collections::BTreeSet<_>>();
    for document in [&opened, &made] {
        for (name, operations, rows, followed) in &cases {
            let edited = execute_request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"id":current(document)["id"],"operations":operations})).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut next = current(document);
            next["rows"] = rows.clone();
            let rewritten = transact(document, next).unwrap_or_else(|error| panic!("{name}: {error}"));
            for (changed, expected, kind) in [(&edited["document"], &vec![(1, 0)], "named"), (&rewritten["document"], followed, "written anew")] {
                for (document, way) in [(changed.clone(), "after the edit"), (open(&export_document(changed)), "from its file")] {
                    assert_eq!((&current(&document)["rows"], looks(&document)), (rows, expected.iter().copied().collect()), "{name}, {kind}, {way}");
                }
            }
        }
    }
}

/// The file of a table after somebody gave the words of some cells more in PowerPoint than the deck knows, such as `strike="sngStrike"`.
fn marked(element: &Value, marks: &[(usize, usize, &str)]) -> Vec<u8> { with_marks(export_table(element.clone()), marks) }
fn with_marks(file: Vec<u8>, marks: &[(usize, usize, &str)]) -> Vec<u8> {
    let mut package = Package::open(file).unwrap();
    let mut xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
    for (row, column, mark) in marks {
        let place = {
            let parsed = roxmltree::Document::parse(&xml).unwrap();
            let row = parsed.descendants().filter(|node| node.tag_name().name() == "tr").nth(*row).unwrap();
            let cell = row.children().filter(|node| node.tag_name().name() == "tc").nth(*column).unwrap();
            cell.descendants().find(|node| node.tag_name().name() == "rPr").unwrap().range().start + "<a:rPr".len()
        };
        xml.insert_str(place, &format!(" {mark}"));
    }
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    package.save().unwrap()
}
const STRUCK: &str = "strike=\"sngStrike\"";

/// The words that are struck through in a saved file.
fn struck(bytes: &[u8]) -> Vec<String> {
    let package = Package::open(bytes.to_vec()).unwrap();
    let parsed = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    parsed.descendants().filter(|node| node.attribute("strike") == Some("sngStrike")).map(|node| node.next_siblings().find(|node| node.tag_name().name() == "t").and_then(|node| node.text()).unwrap().to_owned()).collect()
}

/// Each group of operations is one call of `edit_table`.
fn edit_table(document: &Value, calls: &[Value]) -> aislide_core::Result<Value> {
    calls.iter().try_fold(document.clone(), |document, operations| {
        let request = json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":document["deck"]["slides"][0]["id"],"id":current(&document)["id"],"operations":operations});
        Ok(execute_request(request)?["document"].clone())
    })
}

/// Saves a document. Its table has to read back like one that AISlide writes anew.
fn saved_table(document: &Value, step: &str) -> Vec<u8> {
    let bytes = export_document(document);
    assert_eq!(current(&open(&bytes)), current(&open(&export_table(current(document)))), "{step}");
    bytes
}

fn goods() -> Value {
    json!({"type":"table","id":"table-1","x":40,"y":100,"width":600,"height":240,"font_size":18,"rows":[["Item", "Price", "Note"], ["Apple", "1", "old"], ["Pear", "2", "gone"], ["Plum", "3", "new"]]})
}

/// The deck does not know that words are struck through. They stay so in the file, and at the other place that their row or column has after an edit.
#[test]
fn what_only_the_file_says_goes_with_its_row_and_its_column() {
    let document = open(&marked(&goods(), &[(2, 0, STRUCK), (2, 1, STRUCK)]));
    // Only a file with such marks says that an earlier version would leave them where they are.
    assert_eq!((&document["origin"]["reading"], open(&marked(&goods(), &[]))["origin"].get("reading")), (&json!(2), None));
    let text = |row: usize, column: usize, text: &str| json!({"op":"set_cell_text","row":row,"column":column,"text":text});
    let row = |index: usize, values: &[&str]| json!({"op":"insert_row","index":index,"values":values});
    let column = |index: usize, values: &[&str]| json!({"op":"insert_column","index":index,"values":values});
    let without_row = |index: usize| json!({"op":"remove_row","index":index});
    let without_column = |index: usize| json!({"op":"remove_column","index":index});
    let kiwi = ["Kiwi", "4", "new"];
    let cases: Vec<(&str, Vec<Value>, Value, &[&str])> = vec![
        ("a row more", vec![row(1, &kiwi)], json!([["Item", "Price", "Note"], ["Kiwi", "4", "new"], ["Apple", "1", "old"], ["Pear", "2", "gone"], ["Plum", "3", "new"]]), &["Pear", "2"]),
        ("a row less", vec![without_row(1)], json!([["Item", "Price", "Note"], ["Pear", "2", "gone"], ["Plum", "3", "new"]]), &["Pear", "2"]),
        ("the struck row less", vec![without_row(2)], json!([["Item", "Price", "Note"], ["Apple", "1", "old"], ["Plum", "3", "new"]]), &[]),
        // The table has as many rows as before.
        ("one row less and another more", vec![without_row(1), row(3, &kiwi)], json!([["Item", "Price", "Note"], ["Pear", "2", "gone"], ["Plum", "3", "new"], ["Kiwi", "4", "new"]]), &["Pear", "2"]),
        ("the struck row less and another more", vec![without_row(2), row(3, &kiwi)], json!([["Item", "Price", "Note"], ["Apple", "1", "old"], ["Plum", "3", "new"], ["Kiwi", "4", "new"]]), &[]),
        ("another row above", vec![row(1, &kiwi), without_row(4)], json!([["Item", "Price", "Note"], ["Kiwi", "4", "new"], ["Apple", "1", "old"], ["Pear", "2", "gone"]]), &["Pear", "2"]),
        // The rows of a table are sorted by writing all of its words.
        ("two rows change their places", vec![text(1, 0, "Pear"), text(1, 1, "2"), text(1, 2, "gone"), text(2, 0, "Apple"), text(2, 1, "1"), text(2, 2, "old")], json!([["Item", "Price", "Note"], ["Pear", "2", "gone"], ["Apple", "1", "old"], ["Plum", "3", "new"]]), &["Pear", "2"]),
        ("the first row less", vec![without_row(0)], json!([["Apple", "1", "old"], ["Pear", "2", "gone"], ["Plum", "3", "new"]]), &["Pear", "2"]),
        ("the struck row becomes the first one", vec![without_row(0), without_row(0)], json!([["Pear", "2", "gone"], ["Plum", "3", "new"]]), &["Pear", "2"]),
        ("a column more", vec![column(1, &["Kind", "a", "b", "c"])], json!([["Item", "Kind", "Price", "Note"], ["Apple", "a", "1", "old"], ["Pear", "b", "2", "gone"], ["Plum", "c", "3", "new"]]), &["Pear", "2"]),
        ("a column less", vec![without_column(0)], json!([["Price", "Note"], ["1", "old"], ["2", "gone"], ["3", "new"]]), &["2"]),
        ("one column less and another more", vec![without_column(0), column(2, &["Kind", "a", "b", "c"])], json!([["Price", "Note", "Kind"], ["1", "old", "a"], ["2", "gone", "b"], ["3", "new", "c"]]), &["2"]),
        ("a row and a column more", vec![row(1, &kiwi), column(0, &["No.", "1", "2", "3", "4"])], json!([["No.", "Item", "Price", "Note"], ["1", "Kiwi", "4", "new"], ["2", "Apple", "1", "old"], ["3", "Pear", "2", "gone"], ["4", "Plum", "3", "new"]]), &["Pear", "2"]),
        // Other words in the same edit.
        ("a row less and other words", vec![without_row(1), text(2, 2, "newer")], json!([["Item", "Price", "Note"], ["Pear", "2", "gone"], ["Plum", "3", "newer"]]), &["Pear", "2"]),
        ("a row more and another price", vec![row(1, &kiwi), text(3, 1, "20")], json!([["Item", "Price", "Note"], ["Kiwi", "4", "new"], ["Apple", "1", "old"], ["Pear", "20", "gone"], ["Plum", "3", "new"]]), &["Pear", "20"]),
        ("only other words", vec![text(1, 0, "Quince"), text(3, 2, "newer")], json!([["Item", "Price", "Note"], ["Quince", "1", "old"], ["Pear", "2", "gone"], ["Plum", "3", "newer"]]), &["Pear", "2"]),
    ];
    for (name, operations, rows, expected) in cases {
        let calls: Vec<_> = operations.iter().map(|operation| json!([operation])).collect();
        for (calls, way) in [(vec![json!(operations)], "in one call"), (calls, "in a call each")] {
            let edited = edit_table(&document, &calls).unwrap_or_else(|error| panic!("{name}, {way}: {error}"));
            assert_eq!(current(&edited)["rows"], rows, "{name}, {way}");
            assert_eq!(struck(&saved_table(&edited, name)), expected, "{name}, {way}");
        }
    }
}

/// Somebody gives a cell and its words a darker color of the theme in PowerPoint. The deck has the digits of these colors. In the file they go on naming the
/// theme, wherever the cell is after an edit, and a new cell beside it that looks like it has the digits.
#[test]
fn the_changed_theme_colors_of_a_cell_go_with_its_row_and_its_column() {
    let mut painted = goods();
    painted["format"] = json!({"cells":[{"row":2,"column":1,"style":{"fill":"ABCDEF","text_style":{"color":"FEDCBA"}}}]});
    let mut package = Package::open(export_table(painted)).unwrap();
    let darker = |name: &str| format!("<a:schemeClr val=\"{name}\"><a:lumMod val=\"50000\"/></a:schemeClr>");
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replace("<a:srgbClr val=\"ABCDEF\"/>", &darker("accent1")).replace("<a:srgbClr val=\"FEDCBA\"/>", &darker("accent2"));
    assert_eq!(xml.matches("lumMod").count(), 2);
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let document = open(&package.save().unwrap());
    let look = |table: &Value, row: usize, column: usize| table["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == row && cell["column"] == column).unwrap()["style"].clone();
    let colors = look(&current(&document), 2, 1);
    assert_eq!(colors["fill"], "04403A");
    let row = |index: usize| json!({"op":"insert_row","index":index,"values":["Kiwi", "4", "new"]});
    let column = |index: usize| json!({"op":"insert_column","index":index,"values":["Kind", "a", "b", "c"]});
    let without_row = |index: usize| json!({"op":"remove_row","index":index});
    let without_column = |index: usize| json!({"op":"remove_column","index":index});
    let restyled = json!({"op":"set_cell_style","row":2,"column":1,"style":{"text_style":{"italic":true}}});
    for (operations, place) in [
        (vec![row(1)], (3, 1)), (vec![row(3)], (2, 1)), (vec![without_row(1)], (1, 1)), (vec![without_row(3)], (2, 1)), (vec![column(0)], (2, 2)), (vec![column(2)], (2, 1)), (vec![without_column(0)], (2, 0)), (vec![without_column(2)], (2, 1)),
        (vec![without_row(1), row(3)], (1, 1)), (vec![without_column(0), column(2)], (2, 0)), (vec![without_row(1), json!({"op":"insert_column","index":0,"values":["Kind", "a", "b"]})], (1, 2)), (vec![without_row(0), without_row(0)], (0, 1)), (vec![restyled, row(1)], (3, 1)),
    ] {
        let step = json!(operations).to_string();
        let edited = edit_table(&document, &[json!(operations)]).unwrap_or_else(|error| panic!("{step}: {error}"));
        let now = look(&current(&edited), place.0, place.1);
        assert_eq!((&now["fill"], &now["text_style"]["color"]), (&colors["fill"], &colors["text_style"]["color"]), "{step}");
        let bytes = saved_table(&edited, &step);
        let package = Package::open(bytes).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap();
        let parsed = roxmltree::Document::parse(xml).unwrap();
        let named = |node: roxmltree::Node<'_, '_>, name: &str| node.descendants().any(|node| node.tag_name().name() == name);
        let cells: Vec<_> = parsed.descendants().filter(|node| node.tag_name().name() == "tc" && named(*node, "lumMod")).collect();
        assert_eq!(cells.len(), 1, "{step}");
        let cell = &xml[cells[0].range()];
        assert!(cell.contains(">2</a:t>") && cell.contains(&darker("accent1")) && cell.contains(&darker("accent2")), "{step}: {cell}");
    }
}

/// Some words of a row change when it moves, or later. The writer sees both at once, because it compares the deck with the file as it was opened.
#[test]
fn a_row_that_moved_is_known_by_the_words_that_it_has_left() {
    let text = |row: usize, column: usize, text: &str| json!({"op":"set_cell_text","row":row,"column":column,"text":text});
    let swap = || vec![text(1, 0, "Pear"), text(1, 1, "2"), text(1, 2, "gone"), text(2, 0, "Apple"), text(2, 1, "1"), text(2, 2, "old")];
    let to_the_end = || vec![json!({"op":"remove_row","index":2}), json!({"op":"insert_row","index":3,"values":["Pear", "2", "gone"]})];
    let column_to_the_end = || vec![json!({"op":"remove_column","index":1}), json!({"op":"insert_column","index":2,"values":["Price", "1", "2", "3"]})];
    let cases = [
        ("another price", swap(), vec![text(1, 1, "20")], json!([["Item", "Price", "Note"], ["Pear", "20", "gone"], ["Apple", "1", "old"], ["Plum", "3", "new"]]), ["Pear", "20"]),
        ("another price in the other row", swap(), vec![text(2, 1, "10")], json!([["Item", "Price", "Note"], ["Pear", "2", "gone"], ["Apple", "10", "old"], ["Plum", "3", "new"]]), ["Pear", "2"]),
        ("only the name is left", to_the_end(), vec![text(3, 1, "20"), text(3, 2, "sold")], json!([["Item", "Price", "Note"], ["Apple", "1", "old"], ["Plum", "3", "new"], ["Pear", "20", "sold"]]), ["Pear", "20"]),
        ("another name", to_the_end(), vec![text(3, 0, "Quince")], json!([["Item", "Price", "Note"], ["Apple", "1", "old"], ["Plum", "3", "new"], ["Quince", "2", "gone"]]), ["Quince", "2"]),
        ("another heading", column_to_the_end(), vec![text(0, 2, "Cost")], json!([["Item", "Note", "Cost"], ["Apple", "old", "1"], ["Pear", "gone", "2"], ["Plum", "new", "3"]]), ["Pear", "2"]),
    ];
    // In a table where every other row has a color, the words move and the colors stay.
    let painted: Vec<_> = [1, 3].iter().flat_map(|row| (0..3).map(move |column| json!({"row":row,"column":column,"style":{"fill":"E8F0FE"}}))).collect();
    let mut striped = goods();
    striped["format"] = json!({"cells":painted});
    for (table, looks) in [(goods(), "plain"), (striped, "striped")] {
        let document = open(&marked(&table, &[(2, 0, STRUCK), (2, 1, STRUCK)]));
        for (name, moved, changed, rows, expected) in &cases {
            let together: Vec<_> = moved.iter().chain(changed).collect();
            for (calls, way) in [(vec![json!(together)], "in one call"), (vec![json!(moved), json!(changed)], "one after the other")] {
                let edited = edit_table(&document, &calls).unwrap_or_else(|error| panic!("{name}, {way}, {looks}: {error}"));
                assert_eq!(&current(&edited)["rows"], rows, "{name}, {way}, {looks}");
                assert_eq!(struck(&saved_table(&edited, name)), expected, "{name}, {way}, {looks}");
            }
        }
    }
}

/// PowerPoint notes in which words somebody has typed. This says nothing about the table, and its rows and columns come and go as before. A link goes with
/// its cell.
#[test]
fn rows_and_columns_come_and_go_beside_a_note_of_powerpoint_and_a_link() {
    const LINK: &str = r#"<a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=nextslide"/>"#;
    let noted = |note: &str| marked(&goods(), &[(2, 0, note)]);
    let mut package = Package::open(noted("dirty=\"0\"")).unwrap();
    let mut xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
    let at = xml.find("dirty=\"0\"").unwrap();
    xml.insert_str(at + xml[at..].find("</a:rPr>").unwrap(), LINK);
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let linked = package.save().unwrap();
    for (bytes, own, reading) in [(noted("dirty=\"0\""), "dirty=\"0\"", None), (noted("kumimoji=\"1\""), "kumimoji=\"1\"", None), (linked, LINK, Some(&json!(2)))] {
        let document = open(&bytes);
        assert_eq!(document["origin"].get("reading"), reading, "{own}");
        for (operation, count) in [
            (json!({"op":"insert_row","index":1,"values":["Kiwi", "4", "new"]}), [5, 3]), (json!({"op":"insert_row","index":4,"values":["Kiwi", "4", "new"]}), [5, 3]), (json!({"op":"remove_row","index":1}), [3, 3]),
            (json!({"op":"insert_column","index":0,"values":["Kind", "a", "b", "c"]}), [4, 4]), (json!({"op":"remove_column","index":2}), [4, 2]),
        ] {
            let edited = edit_table(&document, &[json!([operation])]).unwrap_or_else(|error| panic!("{own}, {operation}: {error}"));
            let package = Package::open(saved_table(&edited, own)).unwrap();
            let xml = package.text("ppt/slides/slide1.xml").unwrap();
            let parsed = roxmltree::Document::parse(xml).unwrap();
            let cells: Vec<_> = parsed.descendants().filter(|node| node.tag_name().name() == "tc").map(|cell| &xml[cell.range()]).collect();
            assert_eq!(cells.len(), count[0] * count[1], "{own}, {operation}");
            let with: Vec<_> = cells.into_iter().filter(|cell| cell.contains(own)).collect();
            assert!(with.len() == 1 && with[0].contains("<a:t>Pear</a:t>"), "{own}, {operation}: {with:?}");
        }
    }
}

/// Two rows look the same in the deck, and one of them is struck through in the file. When one goes, the deck does not tell which.
#[test]
fn it_is_not_guessed_which_of_two_equal_rows_an_edit_means() {
    let mut twins = goods();
    twins["rows"] = json!([["Item", "Price", "Note"], ["Pear", "2", "gone"], ["Pear", "2", "gone"], ["Plum", "3", "new"]]);
    let remove = |index: usize| json!([{"op":"remove_row","index":index}]);
    let copy = json!([{"op":"insert_row","index":1,"values":["Pear", "2", "gone"]}]);
    for marks in [&[(1, 0, STRUCK)][..], &[(2, 0, STRUCK)]] {
        let document = open(&marked(&twins, marks));
        for operations in [remove(1), remove(2), copy.clone()] {
            let error = edit_table(&document, &[operations.clone()]).unwrap_err().to_string();
            assert!(error.contains("cannot be told to which rows") && error.contains("export and open the presentation again"), "{marks:?} {operations}: {error}");
        }
        // Where nothing of them moves, there is no question.
        let edited = edit_table(&document, &[json!([{"op":"insert_row","index":4,"values":["Kiwi", "4", "new"]}, {"op":"set_cell_text","row":3,"column":2,"text":"newer"}])]).unwrap();
        assert_eq!(struck(&saved_table(&edited, "a row at the end")), ["Pear"]);
        let edited = edit_table(&document, &[json!([{"op":"set_cell_text","row":marks[0].0,"column":0,"text":"Quince"}])]).unwrap();
        assert_eq!(struck(&saved_table(&edited, "other words")), ["Quince"]);
    }
    // It makes no difference where the file says the same of both, or nothing.
    for (marks, left) in [(&[(1, 0, STRUCK), (2, 0, STRUCK)][..], 1), (&[(3, 0, STRUCK)], 0)] {
        let document = open(&marked(&twins, marks));
        for index in [1, 2] {
            let bytes = saved_table(&edit_table(&document, &[remove(index)]).unwrap(), "a twin less");
            assert_eq!(struck(&bytes).iter().filter(|text| *text == "Pear").count(), left, "{marks:?} {index}");
        }
    }
    // A copy of a struck row is not struck, and it is not known which of the two is the copy.
    let document = open(&marked(&goods(), &[(2, 0, STRUCK)]));
    assert!(edit_table(&document, &[copy]).is_err());
}

/// The file of a table with one color in some of its cells, which is a darker one of the theme in the first of them and the digits of it in the others.
fn painted(rows: Value, place: &str, cells: &[(usize, usize)], of_the_theme: usize) -> Vec<u8> {
    let darker = "<a:schemeClr val=\"accent1\"><a:lumMod val=\"50000\"/></a:schemeClr>";
    let mut table = goods();
    let style = if place == "fill" { json!({"fill":"04403A"}) } else { json!({"text_style":{"color":"04403A"}}) };
    table["rows"] = rows;
    let styled: Vec<_> = cells.iter().map(|(row, column)| json!({"row":row,"column":column,"style":style})).collect();
    table["format"] = json!({"cells":styled});
    let mut package = Package::open(export_table(table)).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen("<a:srgbClr val=\"04403A\"/>", darker, of_the_theme);
    assert_eq!((xml.matches(darker).count(), xml.matches("04403A").count()), (of_the_theme, cells.len() - of_the_theme), "{place}");
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    package.save().unwrap()
}

/// The words of the cells that have the color of the theme in the saved file.
fn themed(document: &Value, step: &str) -> Vec<String> {
    let package = Package::open(saved_table(document, step)).unwrap();
    let parsed = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let cells = parsed.descendants().filter(|node| node.tag_name().name() == "tc" && node.descendants().any(|node| node.tag_name().name() == "lumMod"));
    cells.map(|cell| cell.descendants().find(|node| node.tag_name().name() == "t").and_then(|node| node.text()).unwrap().to_owned()).collect()
}

/// Two rows look the same in the deck. In the file, one has a darker color of the theme and the other the digits of it, in the fill of a cell or in its words.
/// When one of them goes, the deck does not tell whether the color of the one that is left follows the theme.
#[test]
fn it_is_not_guessed_which_of_two_equal_rows_has_a_changed_color_of_the_theme() {
    let painted = |rows, place, cells: &[(usize, usize)], of_the_theme| open(&painted(rows, place, cells, of_the_theme));
    let twins = || json!([["Item", "Price", "Note"], ["Pear", "2", "gone"], ["Pear", "2", "gone"], ["Plum", "3", "new"]]);
    let row = |index: usize, values: [&str; 3]| json!({"op":"insert_row","index":index,"values":values});
    let without = |index: usize| json!({"op":"remove_row","index":index});
    let text = |row: usize, column: usize, text: &str| json!({"op":"set_cell_text","row":row,"column":column,"text":text});
    for place in ["fill", "words"] {
        let mixed = painted(twins(), place, &[(1, 0), (2, 0)], 1);
        let looks: Vec<Value> = current(&mixed)["format"]["cells"].as_array().unwrap().iter().filter(|cell| cell["column"] == 0 && cell["row"] != 0).map(|cell| cell["style"].clone()).collect();
        assert!(looks.len() >= 2 && looks[0] == looks[1], "{place}: the rows look the same: {looks:?}");
        for operations in [json!([without(1)]), json!([without(2)]), json!([without(2), text(1, 0, "Quince"), text(1, 1, "7"), text(1, 2, "sold")])] {
            let error = edit_table(&mixed, &[operations.clone()]).unwrap_err().to_string();
            assert!(error.contains("cannot be told to which rows") && error.contains("give those that look the same different words"), "{place} {operations}: {error}");
        }
        // Nothing of them moves here, or both have the color of the theme, and a copy of the one has digits.
        assert_eq!(themed(&edit_table(&mixed, &[json!([row(4, ["Kiwi", "4", "new"]), text(3, 2, "newer")])]).unwrap(), "a row at the end"), ["Pear"]);
        let both = painted(twins(), place, &[(1, 0), (2, 0)], 2);
        for index in [1, 2] { assert_eq!(themed(&edit_table(&both, &[json!([without(index)])]).unwrap(), "a twin less"), ["Pear"], "{place}"); }
        let one = painted(goods()["rows"].clone(), place, &[(2, 0)], 1);
        assert_eq!(themed(&edit_table(&one, &[json!([row(2, ["Pear", "2", "gone"])])]).unwrap(), "a copy"), ["Pear"], "{place}");
    }
    // A table in which every other row has a color of the theme gets other data, and one row less. The rows are known by their look.
    let rows = json!([["Item", "Price", "Note"], ["Apple", "1", "old"], ["Pear", "2", "gone"], ["Plum", "3", "new"], ["Quince", "4", "new"], ["Kiwi", "5", "new"]]);
    let striped: Vec<_> = [1, 3, 5].iter().flat_map(|row| (0..3).map(move |column| (*row, column))).collect();
    let document = painted(rows, "fill", &striped, 9);
    let words: Vec<_> = (1..5).flat_map(|row| (0..3).map(move |column| json!({"op":"set_cell_text","row":row,"column":column,"text":format!("{row}{column}")}))).collect();
    let cases: [(usize, &[&str]); 2] = [(5, &["10", "11", "12", "30", "31", "32"]), (2, &["10", "11", "12", "20", "21", "22", "40", "41", "42"])];
    for (removed, expected) in cases {
        let operations: Vec<_> = std::iter::once(without(removed)).chain(words.iter().cloned()).collect();
        for calls in [vec![json!(operations)], operations.iter().map(|operation| json!([operation])).collect()] {
            assert_eq!(themed(&edit_table(&document, &calls).unwrap(), "other data"), expected, "row {removed} less, in {} calls", calls.len());
        }
    }
}

/// Some cells show one color, which the theme has in one of them and digits in the others. When rows or columns change their places in the grid, the eye sees
/// no difference at these places. Each color goes with its words all the same.
#[test]
fn a_changed_color_of_the_theme_goes_along_where_the_place_shows_the_same_one() {
    // All words of a table anew, as an assistant writes them that sorts its rows.
    let words = |rows: &[&[&str]]| json!(rows.iter().enumerate().flat_map(|(row, texts)| texts.iter().enumerate().map(move |(column, text)| json!({"op":"set_cell_text","row":row,"column":column,"text":text}))).collect::<Vec<_>>());
    let [head, apple, pear, plum]: [&[&str]; 4] = [&["Item", "Price", "Note"], &["Apple", "1", "old"], &["Pear", "2", "gone"], &["Plum", "3", "new"]];
    for place in ["fill", "words"] {
        let document = open(&painted(goods()["rows"].clone(), place, &[(1, 0), (2, 0), (3, 0)], 1));
        assert_eq!(themed(&document, place), ["Apple"]);
        for rows in [[pear, apple, plum], [pear, plum, apple], [plum, pear, apple]] {
            let edited = edit_table(&document, &[words(&[head, rows[0], rows[1], rows[2]])]).unwrap();
            assert_eq!(themed(&edited, place), ["Apple"], "{place}: {rows:?}");
        }
        let document = open(&painted(goods()["rows"].clone(), place, &[(1, 0), (1, 1)], 1));
        let edited = edit_table(&document, &[words(&[&["Price", "Item", "Note"], &["1", "Apple", "old"], &["2", "Pear", "gone"], &["3", "Plum", "new"]])]).unwrap();
        assert_eq!(themed(&edited, place), ["Apple"], "{place}: columns");
    }
    // Every other row has the color, and it stays there while the words are sorted: in the file of AISlide, where a word is struck through, and where the last
    // of these rows has the digits.
    let [quince, kiwi]: [&[&str]; 2] = [&["Quince", "4", "new"], &["Kiwi", "5", "new"]];
    let striped: Vec<_> = [1, 3, 5].iter().flat_map(|row| (0..3).map(move |column| (*row, column))).collect();
    let rows = || json!([head, apple, pear, plum, quince, kiwi]);
    let sorted = words(&[head, pear, apple, kiwi, quince, plum]);
    for (of_the_theme, marks, expected) in [(9, &[][..], ["Pear", "Kiwi", "Plum"]), (9, &[(2, 0, STRUCK)], ["Pear", "Kiwi", "Plum"])] {
        let document = open(&with_marks(painted(rows(), "fill", &striped, of_the_theme), marks));
        let edited = edit_table(&document, &[sorted.clone()]).unwrap();
        assert_eq!(struck(&export_document(&edited)).len(), marks.len());
        assert_eq!(themed(&edited, "sorted").iter().step_by(3).collect::<Vec<_>>(), expected.iter().collect::<Vec<_>>(), "{marks:?}");
    }
    let document = open(&painted(rows(), "fill", &striped, 6));
    assert_eq!(themed(&document, "as opened"), ["Apple", "1", "old", "Plum", "3", "new"]);
    assert_eq!(themed(&edit_table(&document, &[sorted]).unwrap(), "sorted"), ["Pear", "2", "gone", "Plum", "3", "new"]);
    // A new row does not bring a color along. The one of its place stays, as it does where nothing else in the table moves.
    let another = words(&[head, &["Fig", "6", "sold"], apple, kiwi, pear, quince]);
    assert_eq!(themed(&edit_table(&document, &[another]).unwrap(), "another row"), ["Fig", "6", "sold"]);
}

/// PowerPoint writes a table with a style, and AISlide has only what is in the cells. Rows can be taken from such a table and put into it only in PowerPoint.
/// Whoever sorts its words does not leave the marks of one line to another.
#[test]
fn the_marks_of_a_table_with_a_style_do_not_get_to_other_words() {
    let mut package = Package::open(marked(&goods(), &[(2, 0, STRUCK)])).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replacen("<a:tblPr ", "<a:tblPr bandCol=\"1\" ", 1);
    assert!(xml.contains("bandCol"));
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let document = open(&package.save().unwrap());
    let words = |rows: [[&str; 3]; 2]| json!(rows.iter().enumerate().flat_map(|(row, texts)| texts.iter().enumerate().map(move |(column, text)| json!({"op":"set_cell_text","row":row + 1,"column":column,"text":text}))).collect::<Vec<_>>());
    let error = edit_table(&document, &[words([["Pear", "2", "gone"], ["Apple", "1", "old"]])]).unwrap_err().to_string();
    assert!(error.contains("custom native table formatting is preserved"), "{error}");
    let edited = edit_table(&document, &[words([["Apple", "10", "old"], ["Pear", "20", "sold"]])]).unwrap();
    assert_eq!(struck(&saved_words(&edited)), ["Pear"]);
}
/// Saves a table whose own format is not that of AISlide. Only its words have to read back.
fn saved_words(document: &Value) -> Vec<u8> {
    let bytes = export_document(document);
    assert_eq!(current(&open(&bytes))["rows"], current(document)["rows"]);
    bytes
}

/// A table that cannot be measured is refused with its place, whoever sends it and wherever it stands.
#[test]
fn a_table_without_a_grid_or_a_size_is_refused_with_its_place() {
    let document = execute_request(json!({"op":"create_presentation","id":"bad","title":"Bad","setup":{"design_preset":"trust"}})).unwrap();
    let add = |document: &Value, element: Value| execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"add_elements","slide_id":"slide-1","elements":[element]}]}));
    let good = add(&document, table()).unwrap()["document"].clone();
    let at = good["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "table-1").unwrap();
    for (field, value) in [("rows", json!([])), ("rows", json!([[]])), ("rows", json!([["A", "B", "C"], ["D"], ["G", "H", "I"]])), ("font_size", json!(0)), ("font_size", json!(4)), ("font_size", json!(-20)), ("width", json!(0)), ("height", json!(-10))] {
        let mut bad = table(); bad[field] = value.clone();
        let mut inside = bad.clone(); inside["x"] = json!(0); inside["y"] = json!(0);
        let group = json!({"type":"group","id":"group","x":40,"y":100,"width":600,"height":180,"view_width":600,"view_height":180,"children":[inside]});
        let edit = execute_request(json!({"op":"transaction","document":good,"transaction":{"expected_revision":good["revision"],"expected_hash":good["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/0/elements/{at}"),"value":bad}]}}));
        for (way, answer) in [("added", add(&document, bad.clone())), ("in a group", add(&document, group)), ("changed", edit)] {
            let error = answer.map(|_| ()).unwrap_err().to_string();
            assert!(error.contains("slide-1") && error.contains("table-1"), "{way} {field} {value}: {error}");
        }
        // The same in a layout, whose texts are measured too.
        let mut deck = document["deck"].clone();
        deck["design"]["layouts"][0]["elements"].as_array_mut().unwrap().push(bad);
        assert!(execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}})).is_err(), "{field} {value}");
    }
}
