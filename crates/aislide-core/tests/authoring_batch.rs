use aislide_core::{editing, execute_request, package::Package};
use serde_json::{json, Value};

fn canonical_element(value: Value) -> Value {
    serde_json::to_value(serde_json::from_value::<aislide_core::model::Element>(value).unwrap()).unwrap()
}

fn picture() -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    execute_request(json!({"op":"create_asset","id":"picture","base64":STANDARD.encode("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"2\"><rect width=\"2\" height=\"2\" fill=\"red\"/></svg>"),"mime_type":"image/svg+xml","alt":"Synthetic square","size":40})).unwrap()
}

fn all_elements() -> Vec<Value> {
    let shape = json!({"type":"shape","id":"shape","x":40,"y":40,"width":200,"height":100,"preset":"roundRect","fill":"087F73","stroke":"202525","stroke_width":3,"rotation":15,"text":"Label","font_size":24,"color":"FFFFFF","bold":true,
        "format":{"alignment":"center","vertical":"middle"},"visual":{"flip_h":true,"opacity":0.7,"shadow":{"color":"000000","opacity":0.3,"blur":4,"distance":2,"angle":45},"adjustments":[{"name":"adj","value":10000}]}});
    let table = json!({"type":"table","id":"table","x":40,"y":40,"width":400,"height":160,"rows":[["Header",""],["One","Two"]],"font_size":20,
        "format":{"column_widths":{"unit":"absolute","values":[100,300]},"row_heights":{"unit":"absolute","values":[60,100]},"merges":[{"row":0,"column":0,"row_span":1,"col_span":2}],
        "cells":[{"row":1,"column":0,"style":{"fill":"F3F5F7","outline":{"color":"202525","width":2},"padding":{"left":4,"right":4,"top":2,"bottom":2},"text_style":{"font_size":18,"bold":true},"text_format":{"paragraphs":[{"alignment":"right","runs":[{"text":"One","style":{"font_size":16,"italic":true}}]}]}}}]}});
    let mut relative_table = table.clone();
    relative_table["id"] = json!("relative-table");
    relative_table["format"]["column_widths"] = json!({"unit":"relative","values":[1,3]});
    relative_table["format"]["row_heights"] = json!({"unit":"relative","values":[3,5]});
    let mut child = text();
    child["id"] = json!("nested-text"); child["width"] = json!(200);
    let mut child_table = table.clone();
    child_table["id"] = json!("nested-table"); child_table["x"] = json!(180); child_table["y"] = json!(130);
    vec![text(), json!({"type":"rect","id":"rect","x":40,"y":40,"width":200,"height":100,"fill":"087F73"}), shape,
        json!({"type":"polygon","id":"polygon","x":40,"y":40,"width":200,"height":100,"points":[[0,0],[1,0],[0.5,1]],"fill":"087F73","stroke":"202525","stroke_width":2}),
        table, relative_table,
        json!({"type":"chart","id":"chart","x":40,"y":40,"width":400,"height":200,"kind":"line","categories":["First","Second"],"series":[{"name":"Synthetic","values":[2,4],"color":"087F73"}],"options":{"legend":"top","primary_axis":{"min":0,"max":5},"data_labels":{"show_value":true}}}),
        picture(),
        json!({"type":"connector","id":"connector","x":40,"y":40,"width":200,"height":100,"color":"087F73","stroke_width":2,"arrow":true,"start":{"element_id":"rect","site":3},"end":{"element_id":"shape","site":1}}),
        json!({"type":"group","id":"group","x":40,"y":40,"width":600,"height":300,"view_width":600,"view_height":300,"children":[
            {"type":"group","id":"nested-group","x":20,"y":20,"width":200,"height":100,"view_width":400,"view_height":200,"children":[child]},child_table]})]
}

fn populated() -> Value {
    execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":all_elements()}]))).unwrap()["document"].clone()
}

fn element<'a>(document: &'a Value, id: &str) -> &'a Value {
    document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap()
}

fn reject_atomic(before: &Value, operation: Value, message: &str) {
    let operations = json!([{"op":"set_slide_background","slide_id":"slide-1","color":"ABCDEF"},operation]);
    let parsed: Vec<aislide_core::authoring_batch::Operation> = serde_json::from_value(operations.clone()).expect("negative case must parse as real operations");
    let document: aislide_core::document::Document = serde_json::from_value(before.clone()).unwrap();
    let snapshot = serde_json::to_value(&document).unwrap();
    let error = aislide_core::authoring_batch::apply_operations(&document, document.revision, &document.hash, &parsed).err().unwrap_or_else(|| panic!("invalid batch must fail: {message}")).to_string();
    assert!(error.contains(message), "expected {message:?}, got {error}");
    assert_eq!(serde_json::to_value(&document).unwrap(), snapshot);
    let error = execute_request(request(before, operations)).unwrap_err().to_string();
    assert!(error.contains(message), "expected {message:?}, got {error}");
    let valid = execute_request(request(before, json!([{"op":"set_slide_background","slide_id":"slide-1","color":"ABCDEF"}]))).unwrap();
    assert_eq!(valid["document"]["revision"].as_u64(), Some(document.revision + 1));
}

fn original() -> Value { serde_json::to_value(editing::create("batch".into(), "Synthetic batch".into()).unwrap()).unwrap() }

fn request(document: &Value, operations: Value) -> Value {
    json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations})
}

#[test]
fn partial_surface_and_effect_updates_preserve_rich_text_order_and_native_roundtrip() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut rich = all_elements()[2].clone();
    rich["id"] = json!("rich");
    rich["text"] = json!("Key point and normal text");
    rich["bold"] = json!(false);
    rich["format"]["paragraphs"] = json!([{"runs":[
        {"text":"Key point","style":{"bold":true,"color":"F6E162"}},
        {"text":" and normal text"}
    ]}]);
    rich["visual"]["glow"] = json!({"color":"F6E162","opacity":0.5,"radius":4});
    let generated = execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[rich,text()]}]))).unwrap()["document"].clone();
    let bytes = execute_request(json!({"op":"export_presentation","document":generated})).unwrap()["base64"].clone();
    let native = execute_request(json!({"op":"open_presentation","id":"appearance-native","base64":bytes})).unwrap()["document"].clone();
    for before in [&generated, &native] {
        let changed = execute_request(request(before, json!([
            {"op":"set_surface","slide_id":"slide-1","ids":["rich"],"surface":{"fill":"225566"}},
            {"op":"set_effects","slide_id":"slide-1","ids":["rich"],"effects":{"glow":null}}
        ]))).unwrap();
        let actual = element(&changed["document"], "rich");
        for field in ["text","font_size","bold","color","format","x","y","width","height","rotation","stroke","stroke_width"] {
            assert_eq!(actual[field], element(before,"rich")[field], "{field}");
        }
        assert_eq!(actual["fill"], "225566");
        assert!(actual["visual"].get("glow").is_none());
        for field in ["shadow","opacity","flip_h","adjustments"] { assert_eq!(actual["visual"][field], element(before,"rich")["visual"][field], "{field}"); }
        assert_eq!(changed["document"]["deck"]["slides"][0]["elements"][1]["id"], "text");
        assert_eq!(changed["document"]["deck"]["slides"][0]["review"], before["deck"]["slides"][0]["review"]);
        assert_eq!(changed["document"]["revision"].as_u64(), Some(before["revision"].as_u64().unwrap() + 1));
        let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
        let reopened = execute_request(json!({"op":"open_presentation","id":"appearance-reopened","base64":saved["base64"]})).unwrap()["document"].clone();
        assert_eq!(element(&reopened,"rich")["fill"], "225566");
        assert_eq!(element(&reopened,"rich")["format"]["paragraphs"][0]["runs"][0]["style"]["bold"], true);
        assert_eq!(element(&reopened,"rich")["format"]["paragraphs"][0]["runs"][1]["style"]["bold"], false);
        let noop = execute_request(request(&changed["document"], json!([{"op":"set_effects","slide_id":"slide-1","ids":["rich"],"effects":{"glow":null}}]))).unwrap();
        assert_eq!(noop["document"]["hash"], changed["document"]["hash"]);
        assert!(noop["receipt"].is_null());
        let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"], before["hash"]);
        if before["origin"].is_object() {
            assert_eq!(STANDARD.decode(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"].as_str().unwrap()).unwrap(), STANDARD.decode(bytes.as_str().unwrap()).unwrap());
        }
    }
}

#[test]
fn partial_appearance_updates_reject_empty_incompatible_and_invalid_batches() {
    let before = populated();
    for (operation, message) in [
        (json!({"op":"set_surface","slide_id":"slide-1","ids":["shape"],"surface":{}}), "at least one"),
        (json!({"op":"set_effects","slide_id":"slide-1","ids":["shape"],"effects":{}}), "at least one"),
        (json!({"op":"set_surface","slide_id":"slide-1","ids":["text"],"surface":{"fill":"112233"}}), "requires a filled"),
        (json!({"op":"set_surface","slide_id":"slide-1","ids":["rect"],"surface":{"stroke":"112233"}}), "outlines require"),
        (json!({"op":"set_surface","slide_id":"slide-1","ids":["shape","shape"],"surface":{"fill":"112233"}}), "distinct"),
        (json!({"op":"set_effects","slide_id":"slide-1","ids":["shape","missing"],"effects":{"glow":null}}), "not found"),
        (json!({"op":"set_surface","slide_id":"slide-1","ids":["shape"],"surface":{"opacity":-1}}), "0..=1"),
        (json!({"op":"set_effects","slide_id":"slide-1","ids":["shape"],"effects":{"soft_edge":101}}), "0..=100")
    ] { reject_atomic(&before, operation, message); }
    let cleared = execute_request(request(&before, json!([{"op":"set_surface","slide_id":"slide-1","ids":["shape"],"surface":{"opacity":null,"gradient":null}}]))).unwrap();
    assert!(element(&cleared["document"],"shape")["visual"].get("opacity").is_none());
    assert_eq!(element(&cleared["document"],"shape")["visual"]["shadow"], element(&before,"shape")["visual"]["shadow"]);
}

#[test]
fn rich_text_batch_projects_single_source_and_preserves_canonical_validation() {
    let before = populated();
    let paragraphs = json!([{"runs":[{"text":"Synthetic ","style":{"bold":true}},{"text":"\u{65e5}\u{672c}\u{8a9e}","style":{"color":"@accent1"}}]}, {"runs":[{"text":"Second paragraph"}]}]);
    let changed = execute_request(request(&before, json!([{"op":"set_rich_text","slide_id":"slide-1","id":"shape","paragraphs":paragraphs}]))).unwrap();
    let shape = element(&changed["document"], "shape");
    assert_eq!(shape["text"], "Synthetic \u{65e5}\u{672c}\u{8a9e}\nSecond paragraph");
    assert_eq!(shape["format"]["paragraphs"][0]["runs"][0]["style"]["bold"], true);
    assert_eq!(shape["font_size"], element(&before, "shape")["font_size"]);
    assert_managed_history(&before, &changed);
    let cleared = execute_request(request(&before, json!([{"op":"set_rich_text","slide_id":"slide-1","id":"shape","paragraphs":[]}]))).unwrap();
    assert_eq!(element(&cleared["document"], "shape")["text"], "");
    reject_atomic(&before, json!({"op":"set_rich_text","slide_id":"slide-1","id":"shape","paragraphs":[{"runs":[{"text":"1","field":{"id":"11111111-1111-4111-8111-111111111111","kind":"slidenum"}}]}]}), "use refresh_fields or set_design_field");
    reject_atomic(&before, json!({"op":"set_rich_text","slide_id":"slide-1","id":"rect","paragraphs":paragraphs}), "requires a text box or shape");
    reject_atomic(&before, json!({"op":"set_rich_text","slide_id":"slide-1","id":"shape","paragraphs":[{"runs":[{"text":"bad\nrun"}]}]}), "paragraph separators");
    let mut invalid = shape.clone(); invalid["id"] = json!("invalid-rich"); invalid["text"] = json!("Mismatched projection");
    assert!(execute_request(request(&before, json!([{"op":"add_elements","slide_id":"slide-1","elements":[invalid]}]))).is_err());
}

#[test]
fn text_padding_batch_is_atomic_and_preserves_font_size() {
    let before = populated();
    let padding = json!({"left":16.0,"right":16.0,"top":12.0,"bottom":12.0});
    let changed = execute_request(request(&before, json!([{"op":"set_text_padding","slide_id":"slide-1","ids":["text","shape"],"padding":padding}]))).unwrap();
    for id in ["text", "shape"] {
        assert_eq!(element(&changed["document"], id)["format"]["padding"], padding);
        assert_eq!(element(&changed["document"], id)["font_size"], element(&before, id)["font_size"]);
    }
    assert_managed_history(&before, &changed);
    reject_atomic(&before, json!({"op":"set_text_padding","slide_id":"slide-1","ids":["text","rect"],"padding":padding}), "requires text or shape");
    reject_atomic(&before, json!({"op":"set_text_padding","slide_id":"slide-1","ids":["text","text"],"padding":padding}), "distinct");
    reject_atomic(&before, json!({"op":"set_text_padding","slide_id":"slide-1","ids":["text"],"padding":{"left":600}}), "padding");
    let mut table = all_elements().into_iter().find(|element| element["id"] == "table").unwrap();
    table["id"] = json!("invalid-table-padding");
    table["format"]["cells"][0]["style"]["text_format"]["padding"] = padding;
    reject_atomic(&before, json!({"op":"add_elements","slide_id":"slide-1","elements":[table]}), "cell style.padding");
}

fn managed_fixture(count: usize) -> Value {
    let mut deck = original()["deck"].clone();
    let seed = deck["slides"][0].clone();
    deck["slides"] = json!((1..=count).map(|index| {
        let mut slide = seed.clone();
        slide["id"] = json!(format!("slide-{index}"));
        slide["title"] = json!(format!("Synthetic slide {index}"));
        slide
    }).collect::<Vec<_>>());
    execute_request(json!({"op":"new_document","id":"managed-fixture","deck":deck})).unwrap()
}

fn managed_part() -> Value {
    json!({"version":1,"preset":"list-horizontal/balanced","title":"Synthetic steps","subtitle":"Synthetic example","data":{"kind":"items","items":[{"label":"Check"},{"label":"Act"}]}})
}

fn managed_graph() -> Value {
    json!({"version":1,"title":"Synthetic path","subtitle":"Synthetic example","nodes":[
        {"id":"client","label":"Client","x":48,"y":160,"width":200,"height":96},
        {"id":"api","label":"API","x":560,"y":256,"width":220,"height":112}
    ],"edges":[{"id":"request","source":"client","target":"api","source_port":"right","target_port":"left","route":"straight"}]})
}

fn managed_layout() -> Value {
    json!({"x":40,"y":100,"width":1152,"height":424,"show_title":false})
}

#[test]
fn composition_part_is_coordinate_free_managed_and_one_undo() {
    let before = original();
    let operation = json!({"op":"compose_slide","slide_id":"slide-1","id":"composition","spec":{
        "title":"Synthetic composition","footer":"Synthetic example",
        "blocks":[{"kind":"part","spec":managed_part()}]
    }});
    let changed = execute_request(request(&before, json!([operation]))).expect("compose_slide must accept coordinate-free managed content");
    assert_eq!(changed["document"]["revision"], 1);
    assert_eq!(changed["document"]["deck"]["slides"][0]["title"], "Synthetic composition");
    let parts = changed["document"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0]["stale"], false);
    let expected = serde_json::to_value(serde_json::from_value::<aislide_core::parts::PartSpec>(managed_part()).unwrap()).unwrap();
    assert_eq!(parts[0]["spec"]["data"], expected["data"]);
    assert!(parts[0]["spec"]["layout"]["y"].as_f64().unwrap() >= 120.0);
    assert_managed_history(&before, &changed);
    let exported = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"composition-reopened","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"].as_array().unwrap().len(), 1);
    assert_eq!(reopened["document"]["parts"][0]["stale"], false);
    assert_eq!(reopened["document"]["parts"][0]["spec"]["data"], parts[0]["spec"]["data"]);
}

#[test]
fn composition_blocks_keep_padding_fonts_and_content_and_reject_overflow() {
    let before = original();
    for block in [
        json!({"kind":"cards","items":[{"label":"First","detail":"Synthetic detail"},{"label":"Second","detail":"Another detail"}]}),
        json!({"kind":"callout","text":"Synthetic note"}),
        json!({"kind":"text","paragraphs":[{"runs":[{"text":"Single source","style":{"bold":true}}]}]}),
        json!({"kind":"steps","items":[{"label":"Check"},{"label":"Act"}]}),
        json!({"kind":"graph","input":{"version":1,"title":"","show_title":false,"columns":2,"nodes":[{"id":"source","label":"Source"},{"id":"target","label":"Target"}],"edges":[{"id":"flow","source":"source","target":"target"}]}}),
        json!({"kind":"comparison","rows":["Cost","Time"],"columns":["First","Second"],"cells":[["Unknown","Unknown"],["Unmeasured","Unmeasured"]]}),
    ] {
        let changed = execute_request(request(&before, json!([{"op":"compose_slide","slide_id":"slide-1","id":"blocks","spec":{"title":"Synthetic blocks","subtitle":"Fixture, not factual data","footer":"Synthetic","blocks":[block]}}]))).unwrap();
        if block["kind"] == "graph" { assert!(changed["diagnostics"]["findings"].is_array()); }
        let elements = changed["document"]["deck"]["slides"][0]["elements"].as_array().unwrap();
        assert_eq!(elements[0]["font_size"], 40.0);
        for shape in elements.iter().filter(|element| element["type"] == "shape") {
            assert_eq!(shape["font_size"], 24.0);
            assert_eq!(shape["format"]["padding"], json!({"left":24.0,"right":24.0,"top":24.0,"bottom":24.0}));
        }
        assert_managed_history(&before, &changed);
        let exported = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
        execute_request(json!({"op":"open_presentation","id":"blocks-reopened","base64":exported["base64"]})).unwrap();
    }
    let operation = json!({"op":"compose_slide","slide_id":"slide-1","id":"blocked","spec":{"title":"Synthetic","blocks":[{"kind":"callout","text":"Note"}]}});
    reject_atomic(&populated(), operation.clone(), "new empty slide");
    let exported = execute_request(json!({"op":"export_presentation","document":before})).unwrap();
    let native = execute_request(json!({"op":"open_presentation","id":"native-blank","base64":exported["base64"]})).unwrap()["document"].clone();
    reject_atomic(&native, operation.clone(), "new empty slide");
    let mut overflow = operation.clone(); overflow["spec"]["title"] = json!("W".repeat(120));
    reject_atomic(&before, overflow, "overflows");
    let mut invalid = operation; invalid["spec"]["style"] = json!({"padding":500});
    reject_atomic(&before, invalid, "padding");
}

/// A slide that is composed of blocks is on no layout afterwards, so what it shows does not depend on the layout that it had.
#[test]
fn a_composed_graph_is_measured_with_the_fonts_that_its_slide_gets() {
    let mut deck = original()["deck"].clone();
    let mut design = execute_request(json!({"op":"design_defaults"})).unwrap();
    let mut theme = design["theme"].clone();
    theme["fonts"]["minor"] = json!("Courier New");
    design["masters"].as_array_mut().unwrap().push(json!({"id":"second","name":"Second","background":"@lt1","elements":[],"theme":theme}));
    design["layouts"].as_array_mut().unwrap().push(json!({"id":"second-layout","name":"Second layout","master_id":"second","elements":[]}));
    deck["design"] = design;
    let composed = |layout: &str, first: &str| {
        let mut deck = deck.clone();
        deck["slides"][0]["layout_id"] = json!(layout);
        deck["design"]["layouts"].as_array_mut().unwrap().sort_by_key(|entry| entry["id"] != first);
        let document = execute_request(json!({"op":"new_document","id":"fonts","deck":deck})).unwrap();
        let changed = execute_request(request(&document, json!([{"op":"compose_slide","slide_id":"slide-1","id":"blocks","spec":{"title":"Synthetic graph","blocks":[
            {"kind":"graph","input":{"version":1,"title":"","show_title":false,"nodes":[{"id":"source","label":"Warehouse management","detail":"Illustrative inventory list"},{"id":"target","label":"Maintenance planning"}],"edges":[{"id":"flow","source":"source","target":"target","label":"Weekly"}]}}
        ]}}]))).unwrap();
        (changed["document"]["deck"]["slides"][0]["elements"].clone(), changed["document"]["parts"][0]["spec"].clone())
    };
    let first = deck["design"]["layouts"][0]["id"].as_str().unwrap();
    let usual = composed("blank", first);
    assert_eq!(composed("second-layout", first), usual);
    assert_ne!(composed("blank", "second-layout").1, usual.1, "another font needs other boxes");
}

fn sequential_managed(document: &Value, operation: &Value) -> Value {
    let mut single = operation.clone();
    single["document"] = document.clone();
    single["expected_revision"] = document["revision"].clone();
    match operation["op"].as_str().unwrap() {
        "add_part" => single["op"] = json!("insert_part"),
        "add_graph" if operation.get("layout").is_some() => {
            single["op"] = json!("insert_part");
            single.as_object_mut().unwrap().remove("layout");
            single["spec"] = json!({"version":1,"preset":"diagram/custom","title":operation["spec"]["title"],"subtitle":operation["spec"]["subtitle"],"data":{"kind":"diagram","graph":operation["spec"]},"layout":operation["layout"]});
        }
        "add_graph" => single["op"] = json!("insert_graph"),
        "update_part" | "update_graph" => {}
        _ => panic!("expected managed operation"),
    }
    execute_request(single).unwrap()["document"].clone()
}

fn assert_managed_history(before: &Value, changed: &Value) {
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    for field in ["hash", "deck", "parts", "sources", "bindings", "origin", "report"] {
        assert_eq!(undone["document"][field], before[field], "undo {field}");
    }
    let redone = execute_request(json!({"op":"undo_transaction","document":undone["document"],"expected_revision":undone["document"]["revision"],"receipt":undone["receipt"]})).unwrap();
    for field in ["hash", "deck", "parts", "sources", "bindings", "origin", "report"] {
        assert_eq!(redone["document"][field], changed["document"][field], "redo {field}");
    }
}

#[test]
fn roundtrip_metadata_batch_matches_dedicated_tools_and_keeps_one_undo() {
    let authored = execute_request(request(&managed_fixture(2), json!([
        {"op":"add_elements","slide_id":"slide-1","elements":all_elements()},
        {"op":"add_elements","slide_id":"slide-2","elements":all_elements()}
    ]))).unwrap()["document"].clone();
    let exported = execute_request(json!({"op":"export_presentation","document":authored})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"metadata-native","base64":exported["base64"]})).unwrap()["document"].clone();
    let operations = json!([
        {"op":"update_notes","slide_id":"slide-1","notes":"Synthetic speaker notes\n\u{65e5}\u{672c}\u{8a9e}"},
        {"op":"set_table_headers","slide_id":"slide-1","element_id":"table","policy":"first_row"},
        {"op":"set_accessibility","slide_id":"slide-1","element_id":"picture","metadata":{"title":"Synthetic picture","description":"Descriptive alternative text","decorative":false}},
        {"op":"update_notes","slide_id":"slide-2","notes":"Second slide notes"},
        {"op":"set_table_headers","slide_id":"slide-2","element_id":"nested-table","policy":"both"},
        {"op":"set_accessibility","slide_id":"slide-2","element_id":"shape","metadata":{"description":"Synthetic shape"}}
    ]);
    for before in [authored, opened] {
        let changed = execute_request(request(&before, operations.clone())).unwrap();
        assert_eq!(changed["document"]["revision"].as_u64(), before["revision"].as_u64().map(|revision| revision + 1));
        let mut sequential = before.clone();
        for operation in operations.as_array().unwrap() {
            let mut input = operation.clone();
            if input["op"] == "update_notes" {
                let index = sequential["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == input["slide_id"]).unwrap();
                input = json!({"op":"transaction","document":sequential,"transaction":{"expected_revision":sequential["revision"],"expected_hash":sequential["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/{index}/notes"),"value":operation["notes"]}]}});
            } else {
                input["document"] = sequential.clone();
                input["expected_revision"] = sequential["revision"].clone();
            }
            sequential = execute_request(input).unwrap()["document"].clone();
        }
        assert_eq!(changed["document"]["deck"], sequential["deck"]);
        assert_eq!(changed["document"]["hash"], sequential["hash"]);
        assert_eq!(element(&changed["document"], "picture")["alt"], "Descriptive alternative text");
        assert_eq!(changed["document"]["deck"]["slides"][1]["review"]["table_headers"]["nested-table"], "both");
        assert_managed_history(&before, &changed);
        let no_op = execute_request(request(&changed["document"], operations.clone())).unwrap();
        assert_eq!(no_op["document"], changed["document"]);
        assert!(no_op["receipt"].is_null());
        let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
        let reopened = execute_request(json!({"op":"open_presentation","id":"metadata-reopened","base64":saved["base64"]})).unwrap();
        assert_eq!(reopened["document"]["deck"]["slides"][0]["notes"], "Synthetic speaker notes\n\u{65e5}\u{672c}\u{8a9e}");
        assert_eq!(element(&reopened["document"], "picture")["alt"], "Descriptive alternative text");
    }
}

#[test]
fn roundtrip_metadata_batch_invalid_targets_and_notes_are_atomic() {
    let before = populated();
    for operation in [
        json!({"op":"set_table_headers","slide_id":"slide-1","element_id":"text","policy":"first_row"}),
        json!({"op":"set_accessibility","slide_id":"slide-1","element_id":"missing","metadata":{"description":"No target"}}),
        json!({"op":"update_notes","slide_id":"slide-1","notes":"x".repeat(8001)}),
        json!({"op":"update_notes","slide_id":"slide-1","notes":"bad\0notes"}),
    ] { reject_atomic(&before, operation, "operation 2"); }
    let with_rich_notes = execute_request(json!({"op":"update_rich_notes","document":before,"expected_revision":before["revision"],"slide_id":"slide-1","paragraphs":[{"runs":[{"text":"Rich notes","style":{"bold":true}}]}]})).unwrap()["document"].clone();
    assert!(execute_request(request(&with_rich_notes, json!([{"op":"update_notes","slide_id":"slide-1","notes":"Different plain notes"}]))).is_err());
}

#[test]
fn retest_graph_title_visibility_cannot_be_reenabled_by_default_layout() {
    let mut graph = managed_graph();
    graph["title"] = json!("Hidden graph heading");
    graph["show_title"] = json!(false);
    for layout in [None, Some(json!({"x":64,"y":144,"width":1152,"height":512})), Some(json!({"x":64,"y":144,"width":1152,"height":512,"show_title":true})), Some(json!({"x":64,"y":144,"width":1152,"height":512,"show_title":false}))] {
        let mut operation = json!({"op":"add_graph","slide_id":"slide-1","id":"flow","spec":graph});
        if let Some(layout) = layout { operation["layout"] = layout; }
        let result = execute_request(request(&original(), json!([operation]))).unwrap();
        let children = result["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap();
        assert!(children.iter().all(|element| element["text"] != "Hidden graph heading"), "A hidden graph title must remain hidden");
    }
    let before = original();
    let result = execute_request(json!({"op":"insert_graph","document":before,"expected_revision":before["revision"],"slide_id":"slide-1","id":"flow","spec":graph})).unwrap();
    assert!(result["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().all(|element| element["text"] != "Hidden graph heading"));
}

#[test]
fn managed_batch_twenty_one_roots_match_sequential_inserts_on_thirty_nine_slides() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut deck = managed_fixture(39)["deck"].clone();
    let source = execute_request(json!({"op":"ingest","input":{"name":"synthetic.csv","format":"csv","base64":STANDARD.encode("label,value\nAlpha,28\n")}})).unwrap();
    let mut source_text = text(); source_text["text"] = json!("Alpha"); source_text["format"] = json!({});
    deck["slides"][38]["elements"] = json!([source_text]);
    let binding = json!({"slide_id":"slide-39","element_id":"text","field":"/font_size","source_id":source["id"],"source_sha256":source["sha256"],"locator":source["tables"][0]["locators"][0][1],"raw_value":source["tables"][0]["rows"][0][1],"value":28,"transform":"strict_numeric","stale":false});
    let before = execute_request(json!({"op":"new_document","id":"managed-equality","deck":deck,"sources":[source],"bindings":[binding]})).unwrap();
    let operations: Vec<_> = (0..21).map(|index| {
        let mut operation = json!({"op":if index < 17 {"add_part"} else {"add_graph"},"slide_id":format!("slide-{}",index+1),"id":format!("root-{index}"),"spec":if index < 17 {managed_part()} else {managed_graph()}});
        if index % 2 == 0 {
            if index < 17 { operation["spec"]["layout"] = managed_layout(); }
            else { operation["layout"] = managed_layout(); }
        }
        operation
    }).collect();
    let changed = execute_request(request(&before, json!(operations))).unwrap();
    let sequential = operations.iter().fold(before.clone(), |document, operation| sequential_managed(&document, operation));
    assert_eq!(changed["document"]["revision"], 1);
    assert_eq!(sequential["revision"], 21);
    for field in ["hash", "deck", "parts", "sources", "bindings"] {
        assert_eq!(changed["document"][field], sequential[field], "sequential {field}");
    }
    let parts = changed["document"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 21);
    assert_eq!(parts.iter().filter(|part| part["spec"]["preset"] == "diagram/custom").count(), 4);
    assert!(parts.iter().all(|part| part["stale"] == false));
    let slides = changed["document"]["deck"]["slides"].as_array().unwrap();
    assert_eq!(slides.len(), 39);
    for (index, operation) in operations.iter().enumerate() {
        assert_eq!(slides[index]["elements"].as_array().unwrap().len(), 1);
        let factory = execute_request(json!({"op":"create_part","id":operation["id"],"spec":parts[index]["spec"]})).unwrap();
        assert_eq!(slides[index]["elements"][0], factory, "root frame, style and content {index}");
    }
    assert_eq!(&slides[21..], &before["deck"]["slides"].as_array().unwrap()[21..]);
    assert_managed_history(&before, &changed);
    let mut updated_part = parts[0]["spec"].clone(); updated_part["data"]["items"][0]["label"] = json!("Inspect");
    let stale = execute_request(request(&changed["document"], json!([
        {"op":"update_part","slide_id":"slide-1","id":"root-0","spec":updated_part},
        {"op":"set_text_style","slide_id":"slide-39","ids":["text"],"style":{"font_size":30}}
    ]))).unwrap();
    assert_eq!(stale["document"]["sources"], before["sources"]);
    assert_eq!(stale["document"]["bindings"][0]["stale"], true);
    assert_eq!(stale["document"]["parts"][0]["stale"], false);
    assert!(execute_request(json!({"op":"export_presentation","document":stale["document"]})).unwrap_err().to_string().contains("source bindings are stale"));
    assert_managed_history(&changed["document"], &stale);
}

#[test]
fn managed_batch_add_then_update_preserves_default_and_explicit_layouts() {
    for explicit in [false, true] {
        let before = managed_fixture(2);
        let mut part = managed_part();
        if explicit { part["layout"] = managed_layout(); }
        let mut graph_add = json!({"op":"add_graph","slide_id":"slide-2","id":"graph","spec":managed_graph()});
        if explicit { graph_add["layout"] = managed_layout(); }
        let mut updated_part = part.clone(); updated_part["data"]["items"][0]["label"] = json!("Inspect");
        let mut updated_graph = managed_graph(); updated_graph["nodes"][0]["label"] = json!("Caller");
        let operations = vec![
            json!({"op":"add_part","slide_id":"slide-1","id":"steps","spec":part}), graph_add,
            json!({"op":"update_part","slide_id":"slide-1","id":"steps","spec":updated_part}),
            json!({"op":"update_graph","slide_id":"slide-2","id":"graph","spec":updated_graph}),
        ];
        let inserted = execute_request(request(&before, json!(&operations[..2]))).unwrap();
        let changed = execute_request(request(&before, json!(operations))).unwrap();
        let sequential = operations.iter().fold(before.clone(), |document, operation| sequential_managed(&document, operation));
        for field in ["hash", "deck", "parts"] { assert_eq!(changed["document"][field], sequential[field], "{field}"); }
        assert_eq!(changed["document"]["revision"], 1);
        for index in 0..2 {
            assert_eq!(changed["document"]["parts"][index]["stale"], false);
            assert_eq!(changed["document"]["parts"][index]["spec"]["layout"], inserted["document"]["parts"][index]["spec"]["layout"]);
            for field in ["x", "y", "width", "height", "view_width", "view_height"] {
                assert_eq!(changed["document"]["deck"]["slides"][index]["elements"][0][field], inserted["document"]["deck"]["slides"][index]["elements"][0][field], "{field}");
            }
        }
        assert_eq!(changed["document"]["parts"][0]["spec"]["data"]["items"][0]["label"], "Inspect");
        assert_eq!(changed["document"]["parts"][1]["spec"]["data"]["graph"]["nodes"][0]["label"], "Caller");
        assert_managed_history(&before, &changed);
    }
}

#[test]
fn managed_batch_noop_nonlast_updates_keep_root_and_metadata_order() {
    let before = managed_fixture(4);
    let operations: Vec<_> = (0..4).map(|index| json!({"op":if index % 2 == 0 {"add_part"} else {"add_graph"},"slide_id":format!("slide-{}",index+1),"id":format!("root-{index}"),"spec":if index % 2 == 0 {managed_part()} else {managed_graph()}})).collect();
    let inserted = execute_request(request(&before, json!(operations))).unwrap();
    let mut marker = text(); marker["id"] = json!("marker"); marker["y"] = json!(650); marker["height"] = json!(60);
    let marked = execute_request(request(&inserted["document"], json!([
        {"op":"add_elements","slide_id":"slide-1","elements":[marker]},
        {"op":"add_elements","slide_id":"slide-2","elements":[marker]}
    ]))).unwrap();
    let before = &marked["document"];
    let unchanged = execute_request(request(before, json!([
        {"op":"update_part","slide_id":"slide-1","id":"root-0","spec":managed_part()},
        {"op":"update_graph","slide_id":"slide-2","id":"root-1","spec":managed_graph()}
    ]))).unwrap();
    assert_eq!(unchanged["document"], *before);
    assert!(unchanged["receipt"].is_null());
    assert_eq!(unchanged["changes"], json!([]));
}

#[test]
fn managed_batch_late_invalid_specs_and_root_or_nested_collisions_are_atomic() {
    let before = managed_fixture(2);
    let mut invalid_part = managed_part(); invalid_part["data"]["items"] = json!([]);
    let mut invalid_graph = managed_graph(); invalid_graph["edges"][0]["target"] = json!("missing");
    let mut off_slide = managed_part(); off_slide["layout"] = managed_layout(); off_slide["layout"]["x"] = json!(1280);
    let mut zero_width = managed_part(); zero_width["layout"] = managed_layout(); zero_width["layout"]["width"] = json!(0);
    let mut invalid_graph_layout = managed_layout(); invalid_graph_layout["y"] = json!(720);
    for invalid in [
        json!({"op":"add_part","slide_id":"slide-2","id":"invalid","spec":invalid_part}),
        json!({"op":"add_graph","slide_id":"slide-2","id":"invalid","spec":invalid_graph}),
        json!({"op":"add_part","slide_id":"slide-2","id":"invalid","spec":off_slide}),
        json!({"op":"add_part","slide_id":"slide-2","id":"invalid","spec":zero_width}),
        json!({"op":"add_graph","slide_id":"slide-2","id":"invalid","spec":managed_graph(),"layout":invalid_graph_layout}),
        json!({"op":"add_part","slide_id":"slide-1","id":"steps","spec":managed_part()}),
        json!({"op":"update_graph","slide_id":"slide-1","id":"steps","spec":managed_graph()}),
    ] {
        let operations = json!([{"op":"add_part","slide_id":"slide-1","id":"steps","spec":managed_part()},invalid]);
        let parsed: Vec<aislide_core::authoring_batch::Operation> = serde_json::from_value(operations.clone()).unwrap();
        let document: aislide_core::document::Document = serde_json::from_value(before.clone()).unwrap();
        let snapshot = serde_json::to_value(&document).unwrap();
        assert!(aislide_core::authoring_batch::apply_operations(&document, document.revision, &document.hash, &parsed).is_err());
        assert_eq!(serde_json::to_value(&document).unwrap(), snapshot);
        assert!(execute_request(request(&before, operations)).is_err());
    }
    let seeded = execute_request(request(&before, json!([
        {"op":"add_part","slide_id":"slide-1","id":"steps","spec":managed_part()},
        {"op":"add_graph","slide_id":"slide-2","id":"graph","spec":managed_graph()}
    ]))).unwrap();
    for invalid in [
        json!({"op":"update_part","slide_id":"slide-1","id":"steps","spec":invalid_part}),
        json!({"op":"update_part","slide_id":"slide-1","id":"steps","spec":off_slide}),
        json!({"op":"update_part","slide_id":"slide-1","id":"steps","spec":zero_width}),
        json!({"op":"update_graph","slide_id":"slide-2","id":"graph","spec":invalid_graph}),
    ] {
        reject_atomic(&seeded["document"], invalid, "");
    }
    for (kind, spec) in [("add_part", managed_part()), ("add_graph", managed_graph())] {
        let added = execute_request(request(&before, json!([{"op":kind,"slide_id":"slide-1","id":"managed","spec":spec}]))).unwrap();
        let root = element(&added["document"], "managed");
        for id in [root["id"].clone(), root["children"][0]["id"].clone()] {
            let duplicate = format!("element {}: duplicate element ID", id.as_str().unwrap());
            let mut collision = text(); collision["id"] = id;
            reject_atomic(&added["document"], json!({"op":"add_elements","slide_id":"slide-1","elements":[collision]}), &duplicate);
            let container = json!({"type":"group","id":"container","x":0,"y":0,"width":1280,"height":720,"view_width":1280,"view_height":720,"children":[collision]});
            let occupied = execute_request(request(&before, json!([{"op":"add_elements","slide_id":"slide-1","elements":[container]}]))).unwrap();
            reject_atomic(&occupied["document"], json!({"op":kind,"slide_id":"slide-1","id":"managed","spec":spec}), &duplicate);
        }
        reject_atomic(&added["document"], json!({"op":kind,"slide_id":"slide-1","id":"managed","spec":spec}), "identity already exists");
    }
}

#[test]
fn managed_batch_unknown_fields_and_malformed_layouts_reject_during_parsing() {
    let before = original();
    for (kind, spec) in [("add_part", managed_part()), ("update_part", managed_part()), ("add_graph", managed_graph()), ("update_graph", managed_graph())] {
        let valid = json!({"op":kind,"slide_id":"slide-1","id":"managed","spec":spec});
        serde_json::from_value::<aislide_core::authoring_batch::Operation>(valid.clone()).unwrap();
        for pointer in ["", "/spec"] {
            let mut invalid = valid.clone(); invalid.pointer_mut(pointer).unwrap()["unexpected"] = json!(true);
            assert!(serde_json::from_value::<aislide_core::authoring_batch::Operation>(invalid.clone()).unwrap_err().to_string().contains("unknown field"));
            assert!(execute_request(request(&before, json!([invalid]))).unwrap_err().to_string().contains("unknown field"));
        }
        let layout_pointer = if kind.ends_with("part") { "/spec" } else { "" };
        for layout in [json!({"x":0,"y":0,"width":1152,"height":512,"unexpected":true}), json!({"x":0,"y":0,"width":"wide","height":512}), json!({"x":0,"y":0,"height":512})] {
            let mut invalid = valid.clone(); invalid.pointer_mut(layout_pointer).unwrap()["layout"] = layout;
            assert!(serde_json::from_value::<aislide_core::authoring_batch::Operation>(invalid.clone()).is_err(), "{kind}");
            assert!(execute_request(request(&before, json!([invalid]))).is_err(), "{kind}");
        }
    }
}

#[test]
fn managed_batch_generic_child_edits_cannot_be_overwritten_by_managed_updates() {
    for (add, update, spec) in [("add_part", "update_part", managed_part()), ("add_graph", "update_graph", managed_graph())] {
        let before = execute_request(request(&original(), json!([{"op":add,"slide_id":"slide-1","id":"managed","spec":spec}]))).unwrap()["document"].clone();
        let child = element(&before, "managed")["children"].as_array().unwrap().iter().find(|child| child["type"] == "text").unwrap();
        let edit = json!({"op":"set_text_style","slide_id":"slide-1","ids":[child["id"]],"style":{"color":"CC0000"}});
        let operation = json!({"op":update,"slide_id":"slide-1","id":"managed","spec":spec});
        let error = execute_request(request(&before, json!([edit,operation]))).unwrap_err().to_string();
        assert!(error.contains("operation 2") && error.contains("stale after an earlier edit"), "{error}");
        let edited = execute_request(request(&before, json!([edit]))).unwrap();
        assert_eq!(edited["document"]["parts"][0]["stale"], true);
        reject_atomic(&edited["document"], operation, "metadata is stale");
        let unchanged = execute_request(request(&before, json!([{"op":update,"slide_id":"slide-1","id":"managed","spec":spec}]))).unwrap();
        assert_eq!(unchanged["document"], before);
        assert!(unchanged["receipt"].is_null());
    }
}

#[test]
fn managed_batch_locked_or_hidden_roots_and_descendants_fail_closed() {
    for (add, update, spec) in [("add_part", "update_part", managed_part()), ("add_graph", "update_graph", managed_graph())] {
        let added = execute_request(request(&original(), json!([{"op":add,"slide_id":"slide-1","id":"managed","spec":spec}]))).unwrap();
        for flag in ["locked", "hidden"] {
            for suffix in ["", "/children/0"] {
                let protected = execute_request(json!({"op":"transaction","document":added["document"],"transaction":{"expected_revision":1,"expected_hash":added["document"]["hash"],"operations":[
                    {"op":"add","path":format!("/deck/slides/0/elements/0{suffix}/visual"),"value":{flag:true}}
                ]}})).unwrap();
                let before = &protected["document"];
                assert_eq!(before["deck"]["slides"][0]["elements"][0].pointer(&format!("{suffix}/visual/{flag}")), Some(&json!(true)));
                reject_atomic(before, json!({"op":update,"slide_id":"slide-1","id":"managed","spec":spec}), "stale");
                let child_id = element(before, "managed")["children"][0]["id"].clone();
                reject_atomic(before, json!({"op":"set_text_style","slide_id":"slide-1","ids":[child_id],"style":{"color":"CC0000"}}), "unlock and show");
            }
        }
    }
}

#[test]
fn managed_batch_128_slides_coalesce_patches_and_129_parts_reject_atomically() {
    let before = managed_fixture(129);
    let operations: Vec<_> = (1..=128).map(|index| json!({"op":"add_part","slide_id":format!("slide-{index}"),"id":format!("part-{index}"),"spec":managed_part()})).collect();
    let document: aislide_core::document::Document = serde_json::from_value(before.clone()).unwrap();
    let parsed: Vec<aislide_core::authoring_batch::Operation> = serde_json::from_value(json!(operations)).unwrap();
    let typed = aislide_core::authoring_batch::apply_operations(&document, document.revision, &document.hash, &parsed).unwrap();
    let changed = execute_request(request(&before, json!(operations))).unwrap();
    assert_eq!(changed, serde_json::to_value(typed).unwrap());
    assert_eq!(changed["document"]["revision"], 1);
    assert_eq!(changed["document"]["parts"].as_array().unwrap().len(), 128);
    assert!(changed["document"]["parts"].as_array().unwrap().iter().all(|part| part["stale"] == false));
    for index in 0..128 { assert_eq!(changed["document"]["deck"]["slides"][index]["elements"].as_array().unwrap().len(), 1); }
    assert_eq!(changed["document"]["deck"]["slides"][128], before["deck"]["slides"][128]);
    assert_eq!(serde_json::to_value(&document).unwrap(), before);
    assert_managed_history(&before, &changed);
    let full = &changed["document"];
    reject_atomic(full, json!({"op":"add_part","slide_id":"slide-129","id":"part-129","spec":managed_part()}), "more than 128 metadata parts");
    let almost = execute_request(request(&before, json!(&operations[..127]))).unwrap();
    let over_budget = json!([
        operations[127], {"op":"add_graph","slide_id":"slide-129","id":"graph-129","spec":managed_graph()}
    ]);
    let almost_document: aislide_core::document::Document = serde_json::from_value(almost["document"].clone()).unwrap();
    let parsed: Vec<aislide_core::authoring_batch::Operation> = serde_json::from_value(over_budget.clone()).unwrap();
    let error = aislide_core::authoring_batch::apply_operations(&almost_document, almost_document.revision, &almost_document.hash, &parsed).err().expect("129th metadata part must fail").to_string();
    assert!(error.contains("operation 2") && error.contains("more than 128 metadata parts"), "{error}");
    assert_eq!(serde_json::to_value(&almost_document).unwrap(), almost["document"]);
    let error = execute_request(request(&almost["document"], over_budget)).unwrap_err().to_string();
    assert!(error.contains("operation 2") && error.contains("more than 128 metadata parts"), "{error}");
    let completed = execute_request(request(&almost["document"], json!([operations[127]]))).unwrap();
    for field in ["hash", "deck", "parts"] { assert_eq!(completed["document"][field], full[field], "{field}"); }
}

#[test]
fn managed_batch_native_updates_preserve_untouched_package_parts_and_exact_undo() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use aislide_core::package::Package;
    let before = managed_fixture(3);
    let mut part = managed_part(); part["layout"] = managed_layout();
    let inserted = execute_request(request(&before, json!([
        {"op":"add_part","slide_id":"slide-1","id":"steps","spec":part},
        {"op":"add_elements","slide_id":"slide-3","elements":[text()]}
    ]))).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let mut package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide3.xml").unwrap().replace("</p:sld>", "<p:extLst><p:ext uri=\"urn:test:managed-batch\"><b:opaque xmlns:b=\"urn:test:managed-batch\" value=\"keep\"/></p:ext></p:extLst></p:sld>");
    package.replace_part("ppt/slides/slide3.xml", xml.into_bytes()).unwrap();
    let input_bytes = package.save().unwrap();
    let original_parts = Package::open(input_bytes.clone()).unwrap().parts().clone();
    let bytes = STANDARD.encode(input_bytes);
    let opened = execute_request(json!({"op":"open_presentation","id":"native-managed-batch","base64":bytes})).unwrap();
    let before = &opened["document"];
    assert_eq!(before["parts"][0]["stale"], false);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":before})).unwrap()["base64"], bytes);
    part["data"]["items"][0]["label"] = json!("Inspect");
    let changed = execute_request(request(before, json!([
        {"op":"update_part","slide_id":"slide-1","id":"steps","spec":part},
        {"op":"add_graph","slide_id":"slide-2","id":"graph","spec":managed_graph(),"layout":managed_layout()}
    ]))).unwrap();
    assert_eq!(changed["document"]["origin"], before["origin"]);
    let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
    let saved_package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    for (path, content) in &original_parts {
        if path == "ppt/slides/slide1.xml" || path == "ppt/slides/slide2.xml" || path.starts_with("customXml/") { continue; }
        assert!(saved_package.parts().get(path) == Some(content), "untouched native part {path}");
    }
    let reopened = execute_request(json!({"op":"open_presentation","id":"native-managed-reopened","base64":saved["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"].as_array().unwrap().len(), 2);
    for index in 0..2 {
        assert_eq!(reopened["document"]["parts"][index]["stale"], false);
        assert_eq!(reopened["document"]["parts"][index]["spec"], changed["document"]["parts"][index]["spec"]);
    }
    let mut graph = managed_graph(); graph["nodes"][0]["x"] = json!(64);
    let updated = execute_request(request(&reopened["document"], json!([{"op":"update_graph","slide_id":"slide-2","id":"graph","spec":graph}]))).unwrap();
    assert_eq!(updated["document"]["parts"][1]["spec"]["layout"], reopened["document"]["parts"][1]["spec"]["layout"]);
    assert_eq!(updated["document"]["parts"][1]["stale"], false);
    execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    assert_managed_history(before, &changed);
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], bytes);
}

#[test]
fn managed_batch_inserts_parts_and_graphs_with_metadata_and_one_undo() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let before = original();
    let spec = json!({"version":1,"preset":"list-horizontal/balanced","title":"Synthetic steps","data":{"kind":"items","items":[{"label":"Check"},{"label":"Act"}]},"layout":{"x":40,"y":160,"width":1152,"height":424,"show_title":false}});
    let graph = json!({"version":1,"title":"Synthetic path","show_title":false,"nodes":[{"id":"node","label":"Service","x":40,"y":40,"width":200,"height":100}],"edges":[]});
    let added = execute_request(request(&before, json!([
        {"op":"add_part","slide_id":"slide-1","id":"steps","spec":spec},
        {"op":"add_graph","slide_id":"slide-1","id":"graph","spec":graph,"layout":{"x":40,"y":20,"width":1152,"height":512,"show_title":false}}
    ]))).unwrap();
    assert_eq!(added["document"]["revision"], 1);
    let parts = added["document"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|part| part["stale"] == false));
    assert_eq!(parts[0]["element_id"], "steps");
    assert_eq!(parts[1]["spec"]["preset"], "diagram/custom");
    assert_eq!(parts[0]["spec"]["layout"]["y"].as_f64(), Some(160.0));
    let exported = execute_request(json!({"op":"export_presentation","document":added["document"]})).unwrap();
    assert_eq!(&STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()[..2], b"PK");
    let reopened = execute_request(json!({"op":"open_presentation","id":"managed-reopened","base64":exported["base64"]})).unwrap();
    assert!(reopened["document"]["parts"].as_array().unwrap().iter().all(|part| part["stale"] == false));
    let mut changed_spec = spec.clone(); changed_spec["data"]["items"][0]["label"] = json!("Inspect");
    let updated = execute_request(json!({"op":"update_part","document":reopened["document"],"expected_revision":reopened["document"]["revision"],"slide_id":"slide-1","id":"steps","spec":changed_spec})).unwrap();
    assert_eq!(updated["document"]["parts"][0]["spec"]["data"]["items"][0]["label"], "Inspect");
    assert_eq!(updated["document"]["parts"][0]["stale"], false);
    let undone = execute_request(json!({"op":"undo_transaction","document":added["document"],"expected_revision":1,"receipt":added["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], before["hash"]);
}

#[test]
fn typed_authoring_and_slide_import_are_discoverable_without_claiming_office_parity() {
    let capabilities = execute_request(json!({"op":"authoring_capabilities"})).unwrap();
    for operation in ["apply_operations", "import_slides"] { assert!(capabilities["operations"].as_array().unwrap().contains(&json!(operation))); }
    assert_eq!(capabilities["typed_authoring"]["batch_limit"], 128);
    assert_eq!(capabilities["typed_authoring"]["scale_fonts"], false);
    assert_eq!(capabilities["typed_authoring"]["one_undo"], true);
    let operations = capabilities["typed_authoring"]["operations"].as_array().unwrap();
    assert_eq!(operations.len(), 23);
    for operation in ["add_elements", "set_frame", "set_text_style", "set_surface", "set_effects", "set_slide_background", "set_connector", "set_picture_crop", "set_hyperlink", "set_shape_adjustment", "add_picture", "add_part", "update_part", "add_graph", "update_graph", "update_notes", "set_table_headers", "set_accessibility", "update_chart", "remove_elements"] {
        assert!(operations.contains(&json!(operation)), "missing {operation}");
    }
    assert_eq!(capabilities["typed_authoring"]["managed_parts_limit"], 128);
    assert_eq!(capabilities["typed_authoring"]["managed_metadata_persisted"], true);
    assert_eq!(capabilities["slide_import"]["source"], "authored_document_only");
    assert_eq!(capabilities["slide_import"]["office_visual_parity"], false);
}

fn text() -> Value {
    json!({"type":"text","id":"text","x":20,"y":20,"width":600,"height":100,"text":"One\nTwo","font_size":28,"color":"202525","bold":false,
        "format":{"paragraphs":[{"alignment":"right","space_after":{"kind":"points","value":600},"runs":[{"text":"One","style":{"italic":true}}]},
        {"bullet":"bullet","bullet_character":"-","runs":[{"text":"Two","style":{"color":"AA0000"}}]}]}})
}

#[test]
fn typed_batch_adds_complete_elements_and_changes_frames_without_scaling_styles() {
    let before = original();
    let result = execute_request(request(&before, json!([
        {"op":"add_elements","slide_id":"slide-1","elements":[text(),
            {"type":"connector","id":"line","x":20,"y":160,"width":400,"height":1,"color":"087F73","stroke_width":2,"arrow":true},
            {"type":"polygon","id":"custom","x":600,"y":100,"width":100,"height":100,"points":[[0,0],[1,0],[0.5,1]],"fill":"087F73","stroke":"202525","stroke_width":1}]},
        {"op":"set_frame","slide_id":"slide-1","id":"text","frame":{"x":80,"y":80,"width":300,"height":60}},
        {"op":"set_frame","slide_id":"slide-1","id":"line","frame":{"x":80,"y":180,"width":700,"height":90}},
        {"op":"set_slide_background","slide_id":"slide-1","color":"F3F5F7"}
    ]))).unwrap();
    assert_eq!(result["document"]["revision"], 1);
    let slide = &result["document"]["deck"]["slides"][0];
    assert_eq!(slide["elements"][0]["font_size"].as_f64(), Some(28.0));
    let expected: aislide_core::model::Element = serde_json::from_value(text()).unwrap();
    assert_eq!(slide["elements"][0]["format"], serde_json::to_value(expected).unwrap()["format"]);
    assert_eq!(slide["elements"][1]["stroke_width"].as_f64(), Some(2.0));
    assert_eq!(slide["background"], "F3F5F7");
    let undone = execute_request(json!({"op":"undo_transaction","document":result["document"],"expected_revision":1,"receipt":result["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], before["hash"]);
}

#[test]
fn typed_batch_partial_text_style_keeps_paragraphs_and_updates_frame_defaults() {
    let before = original();
    let result = execute_request(request(&before, json!([
        {"op":"add_elements","slide_id":"slide-1","elements":[text()]},
        {"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"font_size":12,"bold":true}}
    ]))).unwrap();
    let element = &result["document"]["deck"]["slides"][0]["elements"][0];
    assert_eq!(element["font_size"].as_f64(), Some(12.0));
    assert_eq!(element["bold"], true);
    assert_eq!(element["format"]["paragraphs"][0]["alignment"], "right");
    assert_eq!(element["format"]["paragraphs"][0]["space_after"], text()["format"]["paragraphs"][0]["space_after"]);
    assert_eq!(element["format"]["paragraphs"][0]["runs"][0]["style"]["italic"], true);
    assert_eq!(element["format"]["paragraphs"][1]["runs"][0]["style"]["color"], "AA0000");
}

#[test]
fn typed_batch_rejects_late_invalid_changes_and_stale_or_unknown_input() {
    let before = original();
    let operations = json!([
        {"op":"add_elements","slide_id":"slide-1","elements":[text()]},
        {"op":"set_frame","slide_id":"slide-1","id":"text","frame":{"x":0,"y":0,"width":-1,"height":40}}
    ]);
    assert!(execute_request(request(&before, operations)).is_err());
    let mut stale = request(&before, json!([{"op":"set_slide_background","slide_id":"slide-1","color":"000000"}]));
    stale["expected_hash"] = json!("0".repeat(64));
    assert!(execute_request(stale).is_err());
    assert!(execute_request(request(&before, json!([{"op":"execute_shell","command":"ignored"}]))).is_err());
    assert_eq!(before, original());
}

#[test]
fn typed_batch_materialized_paragraphs_preserve_plain_text_format() {
    let before = original();
    let mut plain = text();
    plain["format"] = json!({"alignment":"right","bullet":"numbered","italic":true,"underline":true,"font_family":"Arial","vertical":"middle"});
    let result = execute_request(request(&before, json!([
        {"op":"add_elements","slide_id":"slide-1","elements":[plain]},
        {"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"language":"ja-JP","baseline":12000}}
    ]))).unwrap();
    let element = &result["document"]["deck"]["slides"][0]["elements"][0];
    assert_eq!(element["text"], "One\nTwo");
    assert_eq!(element["format"]["vertical"], "middle");
    for paragraph in element["format"]["paragraphs"].as_array().unwrap() {
        assert_eq!(paragraph["alignment"], "right");
        assert_eq!(paragraph["bullet"], "numbered");
        assert_eq!(paragraph["runs"][0]["style"]["language"], "ja-JP");
        assert_eq!(paragraph["runs"][0]["style"]["baseline"], 12000);
    }
}

#[test]
fn typed_batch_full_elements_and_geometry_only_preserve_all_payloads() {
    let before = populated();
    let mut expected: Vec<_> = all_elements().into_iter().map(canonical_element).collect();
    // A new chart gets the look of the deck; nothing else of it changes.
    let chart = expected.iter_mut().find(|entry| entry["id"] == "chart").unwrap();
    chart["options"]["style"] = json!({"text_size":14.0});
    assert_eq!(before["deck"]["slides"][0]["elements"], json!(expected));
    let operations: Vec<_> = expected.iter().map(|entry| json!({"op":"set_frame","slide_id":"slide-1","id":entry["id"],"frame":{"x":80,"y":90,"width":300,"height":150}})).collect();
    let changed = execute_request(request(&before, json!(operations))).unwrap();
    assert_eq!(changed["document"]["revision"], 2);
    for mut expected in expected {
        let id = expected["id"].as_str().unwrap().to_owned();
        expected["x"] = json!(80.0); expected["y"] = json!(90.0); expected["width"] = json!(300.0); expected["height"] = json!(150.0);
        if id == "table" {
            expected["format"]["column_widths"]["values"] = json!([75.0,225.0]);
            expected["format"]["row_heights"]["values"] = json!([56.25,93.75]);
        }
        if id == "group" {
            expected["view_width"] = json!(300.0); expected["view_height"] = json!(150.0);
            let nested = &mut expected["children"][0];
            nested["x"] = json!(10.0); nested["y"] = json!(10.0); nested["width"] = json!(100.0); nested["height"] = json!(50.0);
            nested["view_width"] = json!(100.0); nested["view_height"] = json!(50.0);
            let text = &mut nested["children"][0];
            text["x"] = json!(5.0); text["y"] = json!(5.0); text["width"] = json!(50.0); text["height"] = json!(25.0);
            let table = &mut expected["children"][1];
            table["x"] = json!(90.0); table["y"] = json!(65.0); table["width"] = json!(200.0); table["height"] = json!(80.0);
            table["format"]["column_widths"]["values"] = json!([50.0,150.0]);
            table["format"]["row_heights"]["values"] = json!([30.0,50.0]);
        }
        // The chart lies on the filled rectangle now, and the look chooses the ink that reads there.
        if id == "chart" { expected["options"]["style"]["text_color"] = json!("@lt1"); }
        assert_eq!(element(&changed["document"], &id), &expected, "{id}");
    }
    let back = execute_request(request(&changed["document"], json!([{"op":"set_frame","slide_id":"slide-1","id":"chart","frame":{"x":40,"y":40,"width":400,"height":200}}]))).unwrap();
    assert_eq!(element(&back["document"], "chart"), element(&before, "chart"), "away from the rectangle the chart is what it was");
    let moved = execute_request(request(&before, json!([{"op":"set_frame","slide_id":"slide-1","id":"group","frame":{"x":100,"y":100,"width":600,"height":300}}]))).unwrap();
    assert_eq!(element(&moved["document"], "group")["children"], element(&before, "group")["children"]);
}

/// The frame of a turned object stands upright, and may begin beyond the edge of the page where the object itself does not.
#[test]
fn typed_batch_frame_of_a_turned_object_may_begin_beyond_the_edge() {
    let bar = |id: &str, rotation: f64| json!({"type":"shape","id":id,"x":400,"y":300,"width":300,"height":40,"preset":"rect","fill":"@accent1","stroke":"@dk1","stroke_width":0,"rotation":rotation,"text":"","font_size":24,"color":"@dk1","bold":false});
    let before = execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[bar("turned", 90.0), bar("upright", 0.0)]}]))).unwrap()["document"].clone();
    let frame = |id: &str, x: f64| json!({"op":"set_frame","slide_id":"slide-1","id":id,"frame":{"x":x,"y":300,"width":300,"height":40}});
    // What is drawn is 40 px wide and begins 130 px right of the frame.
    let moved = execute_request(request(&before, json!([frame("turned", -118.8)]))).unwrap();
    assert_eq!(element(&moved["document"], "turned")["x"], -118.8);
    reject_atomic(&before, frame("turned", -140.0), "x -140 is below 0");
    reject_atomic(&before, frame("upright", -118.8), "frame");
    // Within a group it is stretched along its own height, as the group is drawn.
    let children = [bar("turned", 90.0), bar("upright", 0.0)].map(|mut bar| { bar["x"] = json!(20); bar["y"] = json!(80); bar });
    let group = json!({"type":"group","id":"pair","x":40,"y":40,"width":400,"height":200,"view_width":400,"view_height":200,"children":children});
    let before = execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[group]}]))).unwrap()["document"].clone();
    let wider = execute_request(request(&before, json!([{"op":"set_frame","slide_id":"slide-1","id":"pair","frame":{"x":40,"y":40,"width":800,"height":200}}]))).unwrap();
    let frames: Vec<Value> = element(&wider["document"], "pair")["children"].as_array().unwrap().iter().map(|child| json!([child["x"], child["y"], child["width"], child["height"]])).collect();
    assert_eq!(frames, [json!([190.0, 60.0, 300.0, 80.0]), json!([40.0, 80.0, 600.0, 40.0])]);
}

#[test]
fn typed_batch_group_resize_respects_descendant_locks_and_visibility() {
    for flag in ["locked", "hidden"] {
        let mut deck = populated()["deck"].clone();
        deck["slides"][0]["elements"][9]["children"][0]["children"][0]["visual"] = json!({flag:true});
        let before = execute_request(json!({"op":"new_document","id":"locked-child","deck":deck})).unwrap();
        reject_atomic(&before, json!({"op":"set_frame","slide_id":"slide-1","id":"group","frame":{"x":40,"y":40,"width":300,"height":150}}), "unlock and show");
        // Another place changes nothing in the group.
        let moved = execute_request(request(&before, json!([{"op":"set_frame","slide_id":"slide-1","id":"group","frame":{"x":100,"y":80,"width":600,"height":300}}]))).unwrap();
        assert_eq!((&element(&moved["document"], "group")["x"], &element(&moved["document"], "group")["children"]), (&json!(100.0), &element(&before, "group")["children"]), "{flag}");
    }
}

/// A group that is larger than it is within itself is drawn so. Where another frame leaves the size of such a group in it as it is, it keeps what it has.
#[test]
fn typed_batch_frame_leaves_a_group_alone_that_keeps_its_size() {
    let text = json!({"type":"text","id":"words","x":20,"y":20,"width":120,"height":40,"text":"Words","font_size":24,"color":"@dk1","bold":false});
    let inner = json!({"type":"group","id":"inner","x":10,"y":10,"width":80,"height":40,"view_width":160,"view_height":80,"children":[text]});
    let group = json!({"type":"group","id":"outer","x":40,"y":40,"width":400,"height":200,"view_width":200,"view_height":100,"children":[inner]});
    let mut deck = original()["deck"].clone();
    deck["slides"][0]["elements"].as_array_mut().unwrap().push(group);
    let before = execute_request(json!({"op":"new_document","id":"uneven","deck":deck})).unwrap();
    let framed = |width: f64, height: f64| element(&execute_request(request(&before, json!([{"op":"set_frame","slide_id":"slide-1","id":"outer","frame":{"x":60,"y":50,"width":width,"height":height}}]))).unwrap()["document"], "outer").clone();
    let same = framed(200.0, 100.0);
    assert_eq!((&same["view_width"], &same["children"]), (&json!(200.0), &element(&before, "outer")["children"]));
    // With another size it takes that within itself as well, and its text keeps its own.
    let wider = &framed(400.0, 100.0)["children"][0];
    assert_eq!(["x", "width", "height", "view_width", "view_height"].map(|field| wider[field].as_f64().unwrap()), [20.0, 160.0, 40.0, 160.0, 40.0]);
    let words = &wider["children"][0];
    assert_eq!(["x", "y", "width", "height", "font_size"].map(|field| words[field].as_f64().unwrap()), [20.0, 10.0, 120.0, 20.0, 24.0]);
}

#[test]
fn typed_batch_frame_and_link_detach_inheritance_only_on_change() {
    let deck = aislide_core::design::assign_layout(editing::create("seed".into(), "Frame".into()).unwrap().deck, "slide-1", "title-content").unwrap();
    let before = execute_request(json!({"op":"new_document","id":"inherited-frame","deck":deck})).unwrap();
    let same = execute_request(request(&before, json!([{"op":"set_frame","slide_id":"slide-1","id":"title","frame":{"x":64,"y":80,"width":1152,"height":120}}]))).unwrap();
    assert_eq!(same["document"], before);
    assert!(same["receipt"].is_null());
    let changed = execute_request(request(&before, json!([{"op":"set_frame","slide_id":"slide-1","id":"title","frame":{"x":80,"y":90,"width":1000,"height":120}}]))).unwrap();
    assert_eq!(element(&changed["document"], "title")["format"]["inherit_layout"], false);
    assert_eq!(element(&changed["document"], "title")["text"], element(&before, "title")["text"]);
    assert_eq!(element(&changed["document"], "title")["font_size"], element(&before, "title")["font_size"]);
    assert_eq!(element(&changed["document"], "body"), element(&before, "body"));
    let same = execute_request(request(&before, json!([{"op":"set_hyperlink","slide_id":"slide-1","id":"title","link":null}]))).unwrap();
    assert_eq!(same["document"], before); assert!(same["receipt"].is_null());
    let linked = execute_request(request(&before, json!([{"op":"set_hyperlink","slide_id":"slide-1","id":"title","link":"https://example.test/"}]))).unwrap();
    let mut expected = element(&before, "title").clone();
    expected["format"]["hyperlink"] = json!("https://example.test/"); expected["format"]["inherit_layout"] = json!(false);
    assert_eq!(element(&linked["document"], "title"), &expected);
    assert_eq!(element(&linked["document"], "body"), element(&before, "body"));
}

#[test]
fn typed_batch_hyperlink_requires_key_but_accepts_explicit_null() {
    let unlinked = execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[text()]}]))).unwrap();
    let linked = execute_request(request(&unlinked["document"], json!([{"op":"set_hyperlink","slide_id":"slide-1","id":"text","link":"https://example.test/"}]))).unwrap();
    let before = &linked["document"];
    assert_eq!(element(before, "text")["format"]["hyperlink"], "https://example.test/");
    let snapshot = before.clone();
    let error = execute_request(request(before, json!([
        {"op":"set_slide_background","slide_id":"slide-1","color":"ABCDEF"},
        {"op":"set_hyperlink","slide_id":"slide-1","id":"text"}
    ]))).unwrap_err().to_string();
    assert!(error.contains("missing field `link`"), "{error}");
    assert_eq!(*before, snapshot);
    let changed = execute_request(request(before, json!([{"op":"set_slide_background","slide_id":"slide-1","color":"ABCDEF"}]))).unwrap();
    assert_eq!(changed["document"]["revision"].as_u64(), Some(before["revision"].as_u64().unwrap() + 1));
    assert_eq!(changed["document"]["deck"]["slides"][0]["background"], "ABCDEF");
    assert_eq!(element(&changed["document"], "text"), element(before, "text"));
    let clear = json!({"op":"set_hyperlink","slide_id":"slide-1","id":"text","link":null});
    let typed: aislide_core::authoring_batch::Operation = serde_json::from_value(clear.clone()).unwrap();
    assert_eq!(serde_json::to_value(typed).unwrap(), clear);
    let cleared = execute_request(request(before, json!([clear]))).unwrap();
    assert!(element(&cleared["document"], "text")["format"]["hyperlink"].is_null());
    assert_eq!(cleared["document"]["hash"], unlinked["document"]["hash"]);
}

#[test]
fn typed_batch_links_clear_and_reject_unsafe_destinations_atomically() {
    let before = populated();
    for link in ["https://example.test/path?q=one&next=two", "http://example.test/", "mailto:reader@example.test"] {
        let linked = execute_request(request(&before, json!([
            {"op":"set_hyperlink","slide_id":"slide-1","id":"text","link":link},
            {"op":"set_hyperlink","slide_id":"slide-1","id":"shape","link":link}
        ]))).unwrap();
        for id in ["text", "shape"] {
            let mut expected = element(&before, id).clone(); expected["format"]["hyperlink"] = json!(link);
            assert_eq!(element(&linked["document"], id), &expected);
        }
        let cleared = execute_request(request(&linked["document"], json!([
            {"op":"set_hyperlink","slide_id":"slide-1","id":"text","link":null},
            {"op":"set_hyperlink","slide_id":"slide-1","id":"shape","link":null}
        ]))).unwrap();
        assert_eq!(cleared["document"]["hash"], before["hash"]);
    }
    for link in ["javascript:alert(1)", "file:///C:/private", "data:text/html,ignored", "https://user:secret@example.test/", "https://example.test/\npath"] {
        reject_atomic(&before, json!({"op":"set_hyperlink","slide_id":"slide-1","id":"text","link":link}), "hyperlink");
    }
    reject_atomic(&before, json!({"op":"set_hyperlink","slide_id":"slide-1","id":"rect","link":null}), "requires a text box or shape");
}

#[test]
fn typed_batch_rounding_preserves_other_visual_properties() {
    let before = populated();
    for value in [0, 25000, 50000] {
        let changed = execute_request(request(&before, json!([{"op":"set_shape_adjustment","slide_id":"slide-1","id":"shape","adjustment":{"name":"adj","value":value}}]))).unwrap();
        let mut expected = element(&before, "shape").clone();
        expected["visual"]["adjustments"] = json!([{"name":"adj","value":value}]);
        assert_eq!(element(&changed["document"], "shape"), &expected);
        let same = execute_request(request(&changed["document"], json!([{"op":"set_shape_adjustment","slide_id":"slide-1","id":"shape","adjustment":{"name":"adj","value":value}}]))).unwrap();
        assert_eq!(same["document"], changed["document"]); assert!(same["receipt"].is_null());
    }
    for adjustment in [json!({"name":"adj","value":-1}), json!({"name":"adj","value":50001}), json!({"name":"other","value":100})] {
        reject_atomic(&before, json!({"op":"set_shape_adjustment","slide_id":"slide-1","id":"shape","adjustment":adjustment}), "adjustment");
    }
    reject_atomic(&before, json!({"op":"set_shape_adjustment","slide_id":"slide-1","id":"rect","adjustment":{"name":"adj","value":100}}), "requires a shape");
}

#[test]
fn typed_batch_connector_settings_routes_and_references_are_atomic() {
    let before = populated();
    let settings = json!({"color":"CF5847","stroke_width":4,"arrow":false,"flip_v":false,"start":{"element_id":"shape","site":2},"end":{"element_id":"picture","site":0},"routing":{"points":[[0,0],[0.25,0],[0.25,1],[1,1]],"start_arrow":true,"dashed":true}});
    let operation = json!({"op":"set_connector","slide_id":"slide-1","id":"connector","connector":settings,"frame":{"x":100,"y":120,"width":300,"height":160}});
    let changed = execute_request(request(&before, json!([operation]))).unwrap();
    let mut expected = element(&before, "connector").clone();
    for (key, value) in settings.as_object().unwrap() { expected[key] = value.clone(); }
    expected["x"] = json!(100.0); expected["y"] = json!(120.0); expected["width"] = json!(300.0); expected["height"] = json!(160.0);
    assert_eq!(element(&changed["document"], "connector"), &canonical_element(expected));
    let cleared = execute_request(request(&changed["document"], json!([{"op":"set_connector","slide_id":"slide-1","id":"connector","connector":{"color":"087F73","stroke_width":2,"arrow":true,"flip_v":true}}]))).unwrap();
    let line = element(&cleared["document"], "connector");
    assert!(line["start"].is_null()); assert!(line["end"].is_null()); assert!(line["routing"].is_null()); assert_eq!(line["flip_v"], true);
    assert_eq!(line["width"].as_f64(), Some(300.0));
    for target in ["missing", "connector", "table", "nested-text", "group"] {
        let mut invalid = operation.clone(); invalid["connector"]["start"]["element_id"] = json!(target);
        reject_atomic(&before, invalid, "connector target");
    }
    for (pointer, value, message) in [
        ("/connector/end/site", json!(4), "connector target"),
        ("/connector/flip_v", json!(true), "without flip_v"),
        ("/connector/stroke_width", json!(0), "connector stroke"),
        ("/connector/routing/points", json!([[0,0],[0.4,0.6],[1,1]]), "connector route"),
        ("/id", json!("text"), "requires a connector")
    ] {
        let mut invalid = operation.clone(); *invalid.pointer_mut(pointer).unwrap() = value;
        reject_atomic(&before, invalid, message);
    }
}

#[test]
fn typed_batch_picture_placement_crop_and_add_are_one_transaction() {
    let before = original();
    let asset = picture();
    let operation = json!({"op":"add_picture","slide_id":"slide-1","id":"photo","base64":asset["base64"],"mime_type":"image/png","alt":"Synthetic placement","frame":{"x":200,"y":100,"width":300,"height":150},"crop":{"left":0.1,"right":0.2,"top":0.05,"bottom":0.15}});
    let added = execute_request(request(&before, json!([operation]))).unwrap();
    assert_eq!(added["document"]["revision"], 1);
    let photo = element(&added["document"], "photo");
    assert_eq!(photo["base64"], asset["base64"]); assert_eq!(photo["alt"], "Synthetic placement");
    for (key, value) in operation["frame"].as_object().unwrap() { assert_eq!(photo[key].as_f64(), value.as_f64()); }
    assert_eq!(photo["crop"], operation["crop"]);
    let changed = execute_request(request(&added["document"], json!([
        {"op":"set_picture_crop","slide_id":"slide-1","id":"photo","crop":{"left":0.2}},
        {"op":"set_frame","slide_id":"slide-1","id":"photo","frame":{"x":20,"y":30,"width":200,"height":80}}
    ]))).unwrap();
    assert_eq!(changed["document"]["revision"], 2);
    let photo = element(&changed["document"], "photo");
    assert_eq!(photo["crop"], json!({"left":0.2,"top":0.0,"right":0.0,"bottom":0.0}));
    assert_eq!(photo["base64"], asset["base64"]); assert_eq!(photo["alt"], "Synthetic placement");
    let undone = execute_request(json!({"op":"undo_transaction","document":added["document"],"expected_revision":1,"receipt":added["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], before["hash"]);
    for crop in [json!({"left":0.5,"right":0.5}), json!({"top":-0.1}), json!({"bottom":1.0})] {
        let mut invalid = operation.clone(); invalid["crop"] = crop.clone();
        reject_atomic(&before, invalid, "crop");
        reject_atomic(&added["document"], json!({"op":"set_picture_crop","slide_id":"slide-1","id":"photo","crop":crop}), "crop");
    }
    let mut invalid = operation.clone(); invalid["base64"] = json!("not-an-image");
    reject_atomic(&before, invalid, "image");
    reject_atomic(&added["document"], operation, "element photo: duplicate element ID");
    let populated = populated();
    reject_atomic(&populated, json!({"op":"set_picture_crop","slide_id":"slide-1","id":"text","crop":{}}), "requires a picture");
}

#[test]
fn retest_picture_fit_preserves_aspect_crop_and_source_bytes() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    for (width, height) in [(200, 100), (100, 200)] {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([30, 140, 100]));
        let mut output = std::io::Cursor::new(Vec::new());
        image.write_to(&mut output, image::ImageFormat::Png).unwrap();
        let base64 = STANDARD.encode(output.into_inner());
        for crop in [json!({"left":0.0,"top":0.0,"right":0.0,"bottom":0.0}), json!({"left":0.1,"top":0.05,"right":0.2,"bottom":0.15})] {
            for fit in ["contain", "cover", "stretch"] {
                let before = original();
                let operation = json!({"op":"add_picture","slide_id":"slide-1","id":"fitted","base64":base64,"mime_type":"image/png","alt":"Synthetic image","frame":{"x":100,"y":100,"width":300,"height":200},"crop":crop,"fit":fit});
                let result = execute_request(request(&before, json!([operation]))).unwrap();
                let fitted = element(&result["document"], "fitted");
                assert_eq!(fitted["base64"], base64);
                let visible_ratio = f64::from(width) * (1.0 - fitted["crop"]["left"].as_f64().unwrap() - fitted["crop"]["right"].as_f64().unwrap())
                    / (f64::from(height) * (1.0 - fitted["crop"]["top"].as_f64().unwrap() - fitted["crop"]["bottom"].as_f64().unwrap()));
                let frame_width = fitted["width"].as_f64().unwrap();
                let frame_height = fitted["height"].as_f64().unwrap();
                if fit == "contain" {
                    assert_eq!(fitted["crop"], crop);
                    assert!(frame_width <= 300.0 + 1e-9 && frame_height <= 200.0 + 1e-9);
                    assert!((fitted["x"].as_f64().unwrap() - (100.0 + (300.0 - frame_width) / 2.0)).abs() < 1e-9);
                    assert!((fitted["y"].as_f64().unwrap() - (100.0 + (200.0 - frame_height) / 2.0)).abs() < 1e-9);
                } else {
                    assert_eq!(frame_width, 300.0);
                    assert_eq!(frame_height, 200.0);
                }
                if fit != "stretch" { assert!((visible_ratio - frame_width / frame_height).abs() < 1e-9); }
                else { assert_eq!(fitted["crop"], crop); }
                assert_managed_history(&before, &result);
                let saved = execute_request(json!({"op":"export_presentation","document":result["document"]})).unwrap();
                let reopened = execute_request(json!({"op":"open_presentation","id":"fitted-native","base64":saved["base64"]})).unwrap();
                let native = element(&reopened["document"], "fitted");
                assert_eq!(native["base64"], base64);
                for key in ["x", "y", "width", "height"] { assert!((native[key].as_f64().unwrap() - fitted[key].as_f64().unwrap()).abs() < 0.001); }
                for key in ["left", "top", "right", "bottom"] { assert!((native["crop"][key].as_f64().unwrap() - fitted["crop"][key].as_f64().unwrap()).abs() < 0.00002); }
            }
        }
    }
}

#[test]
fn typed_batch_bounds_types_and_unknown_fields_fail_without_mutation() {
    let before = populated();
    let valid = json!({"op":"set_frame","slide_id":"slide-1","id":"text","frame":{"x":0,"y":0,"width":300,"height":100}});
    assert!(execute_request(request(&before, json!([valid]))).is_ok());
    for (pointer, value, message) in [
        ("/frame/width", json!(0), "frame requires"), ("/frame/height", json!(-1), "frame requires"),
        ("/frame/x", json!(-1), "frame requires"), ("/frame/width", json!(4097), "frame requires"),
        ("/frame/x", json!(1280), "invalid element geometry: x + width"), ("/frame/y", json!(720), "invalid element geometry: y + height"),
        ("/id", json!("missing"), "element not found"), ("/slide_id", json!("missing"), "slide not found")
    ] {
        let mut invalid = valid.clone(); *invalid.pointer_mut(pointer).unwrap() = value;
        reject_atomic(&before, invalid, message);
    }
    reject_atomic(&before, json!({"op":"set_frame","slide_id":"slide-1","id":"nested-text","frame":{"x":350,"y":0,"width":100,"height":100}}), "element nested-text: invalid element geometry: x + width");
    reject_atomic(&before, json!({"op":"set_slide_background","slide_id":"slide-1","color":"red"}), "color");
    for size in [1, 7, 121, 400] {
        reject_atomic(&before, json!({"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"font_size":size}}), "font size");
    }
    for size in [8, 120] {
        let changed = execute_request(request(&before, json!([{"op":"set_text_style","slide_id":"slide-1","ids":["text","shape"],"style":{"font_size":size}}]))).unwrap();
        assert_eq!(element(&changed["document"], "text")["font_size"].as_f64(), Some(f64::from(size)));
    }
    reject_atomic(&before, json!({"op":"set_text_style","slide_id":"slide-1","ids":["text","table"],"style":{"bold":true}}), "requires a text box or shape");
    reject_atomic(&before, json!({"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{}}), "at least one");
    let unknowns = [
        json!({"op":"set_frame","slide_id":"slide-1","id":"text","frame":{"x":0,"y":0,"width":300,"height":100},"typo":true}),
        json!({"op":"set_frame","slide_id":"slide-1","id":"text","frame":{"x":0,"y":0,"width":300,"height":100,"typo":true}}),
        json!({"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"bold":true,"typo":true}}),
        json!({"op":"set_connector","slide_id":"slide-1","id":"connector","connector":{"color":"087F73","stroke_width":2,"arrow":true,"typo":true}}),
        json!({"op":"set_picture_crop","slide_id":"slide-1","id":"picture","crop":{"typo":true}})
    ];
    for invalid in unknowns {
        let mut valid = invalid.clone();
        valid.as_object_mut().unwrap().remove("typo");
        for key in ["frame", "style", "connector", "crop"] { if let Some(value) = valid.get_mut(key).and_then(Value::as_object_mut) { value.remove("typo"); } }
        assert!(execute_request(request(&before, json!([valid]))).is_ok());
        let error = execute_request(request(&before, json!([invalid]))).unwrap_err().to_string();
        assert!(error.contains("unknown field"), "{error}");
    }
}

#[test]
fn typed_batch_target_and_parent_locks_and_hidden_are_enforced() {
    for flag in ["locked", "hidden"] {
        for index in [0, 2, 7, 8, 9] {
            let mut deck = populated()["deck"].clone();
            deck["slides"][0]["elements"][index]["visual"][flag] = json!(true);
            let before = execute_request(json!({"op":"new_document","id":"protected-target","deck":deck})).unwrap();
            let id = before["deck"]["slides"][0]["elements"][index]["id"].as_str().unwrap();
            reject_atomic(&before, json!({"op":"set_frame","slide_id":"slide-1","id":id,"frame":{"x":80,"y":90,"width":300,"height":150}}), "unlock and show");
            if index == 0 || index == 2 || index == 9 {
                let target = if index == 9 { "nested-text" } else { id };
                reject_atomic(&before, json!({"op":"set_text_style","slide_id":"slide-1","ids":[target],"style":{"bold":true}}), "unlock and show");
                reject_atomic(&before, json!({"op":"set_hyperlink","slide_id":"slide-1","id":target,"link":null}), "unlock and show");
            }
            if index == 2 { reject_atomic(&before, json!({"op":"set_shape_adjustment","slide_id":"slide-1","id":id,"adjustment":{"name":"adj","value":20000}}), "unlock and show"); }
            if index == 7 { reject_atomic(&before, json!({"op":"set_picture_crop","slide_id":"slide-1","id":id,"crop":{}}), "unlock and show"); }
            if index == 8 { reject_atomic(&before, json!({"op":"set_connector","slide_id":"slide-1","id":id,"connector":{"color":"087F73","stroke_width":2,"arrow":true}}), "unlock and show"); }
            if index == 9 { reject_atomic(&before, json!({"op":"set_frame","slide_id":"slide-1","id":"nested-text","frame":{"x":0,"y":0,"width":100,"height":50}}), "unlock and show"); }
        }
    }
}

#[test]
fn typed_batch_operation_root_and_style_counts_are_bounded() {
    let before = original();
    for count in [0, 1, 128, 129] {
        let operations = vec![json!({"op":"set_slide_background","slide_id":"slide-1","color":"ABCDEF"}); count];
        let result = execute_request(request(&before, json!(operations)));
        if count == 1 || count == 128 {
            let result = result.unwrap(); assert_eq!(result["document"]["revision"], 1); assert!(!result["receipt"].is_null());
        } else { assert!(result.unwrap_err().to_string().contains("1-128 operations")); }
        let elements: Vec<_> = (0..count).map(|index| json!({"type":"text","id":format!("text-{index}"),"x":0,"y":0,"width":100,"height":50,"text":"Synthetic","font_size":20,"color":"202525","bold":false})).collect();
        let result = execute_request(request(&before, json!([{"op":"add_elements","slide_id":"slide-1","elements":elements}])));
        if count == 1 || count == 128 {
            let added = result.unwrap();
            assert_eq!(added["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().len(), count);
            let ids: Vec<_> = (0..count).map(|index| format!("text-{index}")).collect();
            let styled = execute_request(request(&added["document"], json!([{"op":"set_text_style","slide_id":"slide-1","ids":ids,"style":{"bold":true}}]))).unwrap();
            assert!(styled["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().all(|element| element["bold"] == true));
        } else { assert!(result.unwrap_err().to_string().contains("1-128 roots")); }
    }
    let before = populated();
    for ids in [json!([]), json!(["text","text"]), json!(vec!["text";129])] {
        reject_atomic(&before, json!({"op":"set_text_style","slide_id":"slide-1","ids":ids,"style":{"bold":true}}), "1-128 distinct IDs");
    }
}

#[test]
fn typed_batch_partial_style_preserves_rich_fields_and_paragraph_metadata() {
    let mut rich = text();
    rich["format"]["hyperlink"] = json!("https://example.test/reference");
    rich["format"]["paragraphs"][0]["runs"][0]["field"] = json!({"id":"11111111-1111-4111-8111-111111111111","kind":"slidenum"});
    rich["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"] = json!(1);
    rich["format"]["paragraphs"][1]["runs"][0]["style"]["font_size"] = json!(400);
    rich["format"]["paragraphs"][1]["level"] = json!(2);
    rich["format"]["paragraphs"][1]["margin_left"] = json!(24000);
    rich["format"]["paragraphs"][1]["indent"] = json!(-12000);
    rich["format"]["paragraphs"][1]["line_spacing"] = json!({"kind":"percent","value":120000});
    rich["format"]["paragraphs"][1]["tabs"] = json!([{"position":30000,"alignment":"decimal"}]);
    let before = execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[rich]}]))).unwrap()["document"].clone();
    let style = json!({"bold":true,"italic":false,"underline":true,"color":"@accent2","font_family":"Arial","baseline":10000,"highlight":"FFFF00","language":"en-US"});
    let changed = execute_request(request(&before, json!([{"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":style}]))).unwrap();
    let mut expected = element(&before, "text").clone();
    expected["bold"] = json!(true); expected["color"] = json!("@accent2");
    expected["format"]["italic"] = json!(false); expected["format"]["underline"] = json!(true); expected["format"]["font_family"] = json!("Arial");
    for paragraph in expected["format"]["paragraphs"].as_array_mut().unwrap() {
        for run in paragraph["runs"].as_array_mut().unwrap() { for (key, value) in style.as_object().unwrap() { run["style"][key] = value.clone(); } }
    }
    assert_eq!(element(&changed["document"], "text"), &expected);
    let same = execute_request(request(&changed["document"], json!([{"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":style}]))).unwrap();
    assert_eq!(same["document"], changed["document"]); assert!(same["receipt"].is_null());
    for (style, message) in [(json!({"font_family":""}), "font family"), (json!({"baseline":100001}), "baseline"), (json!({"highlight":"red"}), "color"), (json!({"language":"en_US"}), "language")] {
        reject_atomic(&before, json!({"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":style}), message);
    }
}

#[test]
fn typed_batch_multislide_undo_redo_and_noop_have_exact_content_hashes() {
    let added = execute_request(json!({"op":"edit_slides","document":populated(),"expected_revision":1,"operations":[{"op":"insert","id":"second","title":"Second"}]})).unwrap();
    let before = &added["document"];
    let operations = json!([
        {"op":"set_slide_background","slide_id":"slide-1","color":"F3F5F7"},
        {"op":"set_slide_background","slide_id":"second","color":"202525"},
        {"op":"set_text_style","slide_id":"slide-1","ids":["text","shape"],"style":{"bold":true,"font_size":24}},
        {"op":"set_frame","slide_id":"slide-1","id":"text","frame":{"x":60,"y":80,"width":600,"height":100}},
        {"op":"set_hyperlink","slide_id":"slide-1","id":"text","link":"https://example.test/"},
        {"op":"set_shape_adjustment","slide_id":"slide-1","id":"shape","adjustment":{"name":"adj","value":25000}},
        {"op":"set_connector","slide_id":"slide-1","id":"connector","connector":{"color":"CF5847","stroke_width":3,"arrow":false}},
        {"op":"set_picture_crop","slide_id":"slide-1","id":"picture","crop":{"left":0.1}}
    ]);
    let changed = execute_request(request(before, operations.clone())).unwrap();
    assert_eq!(changed["document"]["revision"], 3);
    assert_eq!(changed["changes"].as_array().unwrap().len(), 2);
    let same = execute_request(request(&changed["document"], operations.clone())).unwrap();
    assert_eq!(same["document"], changed["document"]); assert!(same["receipt"].is_null()); assert_eq!(same["changes"], json!([]));
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":3,"receipt":changed["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], before["hash"]); assert_eq!(undone["document"]["deck"], before["deck"]);
    let redone = execute_request(json!({"op":"undo_transaction","document":undone["document"],"expected_revision":4,"receipt":undone["receipt"]})).unwrap();
    assert_eq!(redone["document"]["hash"], changed["document"]["hash"]); assert_eq!(redone["document"]["revision"], 5);
    let mut stale = request(&redone["document"], operations.clone()); stale["expected_revision"] = json!(3);
    assert!(execute_request(stale).unwrap_err().to_string().contains("stale"));
    let mut invalid = operations.as_array().unwrap().clone();
    invalid.push(json!({"op":"set_frame","slide_id":"second","id":"missing","frame":{"x":0,"y":0,"width":100,"height":50}}));
    let error = execute_request(request(before, json!(invalid))).unwrap_err().to_string();
    assert!(error.contains("operation 9") && error.contains("element not found"), "{error}");
    assert_eq!(execute_request(request(before, operations)).unwrap()["document"], changed["document"]);
}

#[test]
fn typed_batch_preserves_source_hashes_bindings_and_rejects_forgery() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let source = execute_request(json!({"op":"ingest","input":{"name":"synthetic.csv","format":"csv","base64":STANDARD.encode("label,value\nAlpha,28\n")}})).unwrap();
    let mut text = text(); text["text"] = json!("Alpha"); text["format"] = json!({});
    let mut deck = original()["deck"].clone(); deck["slides"][0]["elements"] = json!([text]);
    let binding = json!({"slide_id":"slide-1","element_id":"text","field":"/font_size","source_id":source["id"],"source_sha256":source["sha256"],"locator":source["tables"][0]["locators"][0][1],"raw_value":source["tables"][0]["rows"][0][1],"value":28,"transform":"strict_numeric","stale":false});
    let before = execute_request(json!({"op":"new_document","id":"source-batch","deck":deck,"sources":[source],"bindings":[binding]})).unwrap();
    let changed = execute_request(request(&before, json!([
        {"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"bold":true}},
        {"op":"set_frame","slide_id":"slide-1","id":"text","frame":{"x":80,"y":100,"width":600,"height":100}}
    ]))).unwrap();
    assert_eq!(changed["document"]["sources"], before["sources"]); assert_eq!(changed["document"]["bindings"], before["bindings"]);
    let exported = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"source-reopened","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["sources"], before["sources"]); assert_eq!(reopened["document"]["bindings"], before["bindings"]);
    let stale = execute_request(request(&before, json!([{"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"font_size":30}}]))).unwrap();
    assert_eq!(stale["document"]["bindings"][0]["stale"], true); assert_eq!(stale["document"]["sources"], before["sources"]);
    assert!(execute_request(json!({"op":"export_presentation","document":stale["document"]})).unwrap_err().to_string().contains("source bindings are stale"));
    for pointer in ["/sources/0/sha256", "/bindings/0/source_sha256"] {
        let mut forged = before.clone(); *forged.pointer_mut(pointer).unwrap() = json!("0".repeat(64));
        let error = execute_request(request(&forged, json!([{"op":"set_slide_background","slide_id":"slide-1","color":"ABCDEF"}]))).unwrap_err().to_string();
        assert!(error.contains("source"), "{error}");
    }
    let mut forged = before.clone(); forged["deck"]["slides"][0]["background"] = json!("ABCDEF");
    assert!(execute_request(request(&forged, json!([{"op":"set_slide_background","slide_id":"slide-1","color":"000000"}]))).unwrap_err().to_string().contains("outside a transaction"));
}

#[test]
fn typed_batch_native_unsupported_text_fails_closed_and_original_parts_survive() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use aislide_core::package::Package;
    let mut deck = original()["deck"].clone(); deck["slides"][0]["elements"] = json!([text()]);
    let exported = execute_request(json!({"op":"export","deck":deck})).unwrap();
    let mut package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
    assert!(xml.contains("<a:bodyPr"));
    let xml = xml.replace("<a:bodyPr", "<a:bodyPr compatLnSpc=\"1\"").replace("</p:sld>", "<p:extLst><p:ext uri=\"urn:test:batch\"><b:opaque xmlns:b=\"urn:test:batch\" value=\"keep\"/></p:ext></p:extLst></p:sld>");
    // What the model does not have stays where it is, and the words get another style.
    package.replace_part("ppt/slides/slide1.xml", xml.clone().into_bytes()).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"opaque-body","base64":STANDARD.encode(package.save().unwrap())})).unwrap()["document"].clone();
    let marked = execute_request(request(&opened, json!([{"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"highlight":"FFFF00"}}]))).unwrap()["document"].clone();
    let saved = Package::open(STANDARD.decode(execute_request(json!({"op":"export_presentation","document":marked})).unwrap()["base64"].as_str().unwrap()).unwrap()).unwrap();
    for kept in ["compatLnSpc=\"1\"", "<a:highlight><a:srgbClr val=\"FFFF00\"/></a:highlight>", "<b:opaque xmlns:b=\"urn:test:batch\" value=\"keep\"/>"] { assert!(saved.text("ppt/slides/slide1.xml").unwrap().contains(kept), "{kept}"); }
    // An object among the words would lose its place.
    let xml = xml.replacen("</a:r>", "</a:r><a14:m xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\"><m:oMath xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"/></a14:m>", 1);
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let original_parts = package.parts().clone();
    let bytes = STANDARD.encode(package.save().unwrap());
    let opened = execute_request(json!({"op":"open_presentation","id":"opaque-batch","base64":bytes})).unwrap();
    let before = &opened["document"];
    assert_eq!(execute_request(json!({"op":"export_presentation","document":before})).unwrap()["base64"], bytes);
    reject_atomic(before, json!({"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"highlight":"FFFF00"}}), "unrepresentable native text");
    let changed = execute_request(request(before, json!([
        {"op":"set_frame","slide_id":"slide-1","id":"text","frame":{"x":80,"y":80,"width":600,"height":100}},
        {"op":"set_slide_background","slide_id":"slide-1","color":"F3F5F7"}
    ]))).unwrap();
    assert_eq!(changed["document"]["origin"], before["origin"]);
    let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
    let saved_package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    for (path, content) in &original_parts {
        if path == "ppt/slides/slide1.xml" || path.starts_with("customXml/") { continue; }
        assert_eq!(saved_package.parts().get(path), Some(content), "original part {path}");
    }
    let saved_xml = saved_package.text("ppt/slides/slide1.xml").unwrap();
    assert!(saved_xml.contains("compatLnSpc=\"1\"")); assert!(saved_xml.contains("<b:opaque xmlns:b=\"urn:test:batch\" value=\"keep\"/>"));
    let reopened = execute_request(json!({"op":"open_presentation","id":"opaque-reopened","base64":saved["base64"]})).unwrap();
    assert_eq!(element(&reopened["document"], "text")["x"].as_f64(), Some(80.0));
    assert_eq!(element(&reopened["document"], "text")["format"], element(before, "text")["format"]);
    reject_atomic(&reopened["document"], json!({"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"highlight":"FFFF00"}}), "unrepresentable native text");
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":1,"receipt":changed["receipt"]})).unwrap();
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], bytes);
}

#[test]
fn typed_batch_native_supported_operations_survive_export_reopen() {
    let mut deck = populated()["deck"].clone();
    deck["slides"][0]["elements"].as_array_mut().unwrap().retain(|entry| entry["type"] != "group");
    let exported = execute_request(json!({"op":"export","deck":deck})).unwrap();
    let before = execute_request(json!({"op":"open_presentation","id":"native-batch","base64":exported["base64"]})).unwrap()["document"].clone();
    reject_atomic(&before, json!({"op":"set_connector","slide_id":"slide-1","id":"connector","connector":{"color":"CF5847","stroke_width":4,"arrow":false,"routing":{"points":[[0,0],[0.25,0],[0.25,1],[1,1]],"start_arrow":true,"dashed":true}}}), "requires graph metadata editing");
    let operations = json!([
        {"op":"set_text_style","slide_id":"slide-1","ids":["text"],"style":{"highlight":"FFFF00","baseline":1000,"language":"en-US","font_size":24,"bold":true}},
        {"op":"set_hyperlink","slide_id":"slide-1","id":"text","link":"https://example.test/"},
        {"op":"set_shape_adjustment","slide_id":"slide-1","id":"shape","adjustment":{"name":"adj","value":25000}},
        {"op":"set_picture_crop","slide_id":"slide-1","id":"picture","crop":{"left":0.1}},
        {"op":"set_connector","slide_id":"slide-1","id":"connector","connector":{"color":"CF5847","stroke_width":4,"arrow":false,"start":{"element_id":"shape","site":2},"end":{"element_id":"picture","site":0},"routing":element(&before,"connector")["routing"]}},
        {"op":"set_frame","slide_id":"slide-1","id":"table","frame":{"x":80,"y":100,"width":800,"height":320}}
    ]);
    let changed = execute_request(request(&before, operations)).unwrap();
    assert_eq!(changed["document"]["origin"], before["origin"]); assert_eq!(changed["document"]["revision"], 1);
    let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"native-batch-reopened","base64":saved["base64"]})).unwrap();
    let after = &reopened["document"];
    assert_eq!(element(after, "text")["format"]["hyperlink"], "https://example.test/");
    assert_eq!(element(after, "text")["format"]["paragraphs"][0]["alignment"], "right");
    assert_eq!(element(after, "text")["format"]["paragraphs"][0]["runs"][0]["style"]["highlight"], "FFFF00");
    assert_eq!(element(after, "text")["format"]["paragraphs"][0]["runs"][0]["style"]["baseline"], 1000);
    assert_eq!(element(after, "text")["format"]["paragraphs"][0]["runs"][0]["style"]["language"], "en-US");
    // The size and the weight of a text that is rich in the opened file are written with its runs (issue #157).
    assert_eq!((element(after, "text")["font_size"].as_f64(), &element(after, "text")["bold"]), (Some(24.0), &json!(true)));
    for run in element(after, "text")["format"]["paragraphs"].as_array().unwrap().iter().flat_map(|paragraph| paragraph["runs"].as_array().unwrap()) {
        assert_eq!((run["style"]["font_size"].as_f64(), &run["style"]["bold"]), (Some(24.0), &json!(true)), "{run}");
    }
    assert_eq!(element(after, "shape")["visual"]["adjustments"], json!([{"name":"adj","value":25000}]));
    assert_eq!(element(after, "shape")["visual"]["shadow"], element(&before, "shape")["visual"]["shadow"]);
    assert_eq!(element(after, "picture")["crop"]["left"].as_f64(), Some(0.1));
    assert_eq!(element(after, "picture")["base64"], element(&before, "picture")["base64"]);
    for field in ["color", "stroke_width", "arrow", "start", "end", "routing"] { assert_eq!(element(after, "connector")[field], element(&changed["document"], "connector")[field], "{field}"); }
    assert_eq!(element(after, "table")["width"].as_f64(), Some(800.0));
    assert_eq!(element(after, "table")["rows"], element(&before, "table")["rows"]);
    assert_eq!(element(after, "chart"), element(&before, "chart"));
}

/// Issue #157: the edits of an opened presentation are written as the difference from its file, so a frame style and rich paragraphs on the same
/// text were refused together, in either order, with the advice to use the API that had been used. The file now gets what the same edits
/// give on a deck that was not saved in between.
#[test]
fn issue157_frame_styles_and_rich_text_combine_on_a_reopened_text() {
    let reopen = |document: &Value| {
        let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        execute_request(json!({"op":"open_presentation","id":"issue157","base64":exported["base64"]})).unwrap()["document"].clone()
    };
    let style = |style: Value| json!({"op":"set_text_style","slide_id":"slide-1","ids":["target"],"style":style});
    let rich = |paragraphs: Value| json!({"op":"set_rich_text","slide_id":"slide-1","id":"target","paragraphs":paragraphs});
    let one = json!([{"runs":[{"text":"一段落目"}]}]);
    let two = json!([{"alignment":"center","runs":[{"text":"通常と"},{"text":"強調","style":{"bold":false,"color":"CF5847"}}]},{"bullet":"bullet","runs":[{"text":"二つ目"}]}]);
    let every = json!({"font_size":30,"color":"087F73","italic":true,"underline":true,"font_family":"Yu Gothic"});
    let text = json!({"type":"text","id":"target","x":40,"y":40,"width":600,"height":260,"text":"一行目\n二行目","font_size":18,"color":"@dk1","bold":false});
    let mut rich_text = text.clone();
    rich_text["format"] = json!({"paragraphs":[{"runs":[{"text":"一行目","style":{"italic":true}}]},{"runs":[{"text":"二行目"}]}]});
    let mut bold_text = text.clone();
    bold_text["format"] = json!({"paragraphs":[{"runs":[{"text":"一行目","style":{"bold":true}}]},{"runs":[{"text":"二行目","style":{"bold":true}}]}]});
    let shape = json!({"type":"shape","id":"target","x":40,"y":40,"width":600,"height":260,"preset":"roundRect","fill":"F3F5F7","stroke":"202525","stroke_width":1,"rotation":0,"text":"図形の文字","font_size":18,"color":"202525","bold":false,"format":{"alignment":"center","vertical":"middle"}});
    for (kind, target) in [("text", &text), ("rich text", &rich_text), ("bold runs", &bold_text), ("shape", &shape)] {
        let fresh = execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[target]}]))).unwrap()["document"].clone();
        for (name, operations) in [
            ("style, then text", vec![style(json!({"bold":true})), rich(one.clone())]),
            ("text, then style", vec![rich(one.clone()), style(json!({"bold":true}))]),
            ("a run with its own style", vec![style(json!({"bold":true,"font_size":22})), rich(two.clone())]),
            ("every frame style", vec![rich(two.clone()), style(every.clone())]),
            ("only the style", vec![style(every.clone())]),
            ("a style that the runs may have", vec![style(json!({"bold":true}))]),
        ] {
            let context = format!("{kind}: {name}");
            // One request for each edit, as a client sends them.
            let edit = |document: Value| operations.iter().fold(document, |document, operation| execute_request(request(&document, json!([operation]))).unwrap_or_else(|error| panic!("{context}: {error}"))["document"].clone());
            let (expected, edited) = (reopen(&edit(fresh.clone())), reopen(&edit(reopen(&fresh))));
            assert_eq!(element(&edited, "target"), element(&expected, "target"), "{context}");
            // The same two edits in one batch.
            let opened = reopen(&fresh);
            let batch = execute_request(request(&opened, json!(operations))).unwrap_or_else(|error| panic!("{context}: batch: {error}"))["document"].clone();
            assert_eq!(element(&reopen(&batch), "target"), element(&expected, "target"), "{context}: batch");
        }
    }
    // A font replacement changes the frame alone where the runs have fonts of their own.
    let mut fonts = text.clone();
    fonts["format"] = json!({"font_family":"Arial","paragraphs":[{"runs":[{"text":"一行目","style":{"font_family":"Consolas"}}]},{"runs":[{"text":"二行目","style":{"font_family":"Consolas"}}]}]});
    let fresh = execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[fonts]}]))).unwrap()["document"].clone();
    let replace = |document: Value| execute_request(json!({"op":"replace_font","document":document,"expected_revision":document["revision"],"from":"Arial","to":"Yu Gothic"})).unwrap()["document"].clone();
    let (expected, edited) = (reopen(&replace(fresh.clone())), reopen(&replace(reopen(&fresh))));
    assert_eq!(element(&edited, "target"), element(&expected, "target"));
    assert_eq!(element(&edited, "target")["format"]["font_family"], "Yu Gothic");
    assert_eq!(element(&edited, "target")["format"]["paragraphs"][0]["runs"][0]["style"]["font_family"], "Consolas");
}

#[test]
fn a_treemap_and_a_sunburst_become_each_other_with_the_levels_that_both_have() {
    let paths = json!([["North", "A"], ["North", "B"], ["South", "C"]]);
    let treemap = execute_request(request(&populated(), json!([
        {"op":"add_elements","slide_id":"slide-1","elements":[{"type":"chart","id":"levels","x":40,"y":280,"width":400,"height":200,"kind":"treemap","categories":["A","B","C"],"series":[{"name":"Score","color":"1F4E8C","values":[5,3,2]}],"options":{"hierarchy":{"paths":paths,"parent_labels":"banner"}}}]}
    ]))).unwrap()["document"].clone();
    let turned = |document: &Value, kind: &str| execute_request(request(document, json!([{"op":"update_chart","slide_id":"slide-1","id":"levels","kind":kind}]))).unwrap()["document"].clone();
    // The names above the parts belong to a treemap only.
    let sunburst = turned(&treemap, "sunburst");
    assert_eq!(element(&sunburst, "levels")["options"]["hierarchy"], json!({"paths": paths}));
    assert_eq!(element(&turned(&sunburst, "treemap"), "levels")["options"]["hierarchy"], json!({"paths": paths}));
    assert_eq!(element(&turned(&treemap, "column"), "levels")["options"].get("hierarchy"), None);
    reject_atomic(&treemap, json!({
        "op":"update_chart","slide_id":"slide-1","id":"levels","kind":"sunburst","options":{"hierarchy":{"paths":paths,"parent_labels":"banner"}}
    }), "parent_labels applies only to treemap");
}

#[test]
fn issue58_update_chart_remove_elements_and_chartex_validation_guidance() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let before = execute_request(request(&populated(), json!([
        {"op":"set_accessibility","slide_id":"slide-1","element_id":"chart","metadata":{"title":"Original chart","description":"Synthetic"}},
        {"op":"set_table_headers","slide_id":"slide-1","element_id":"table","policy":"first_row"}
    ]))).unwrap()["document"].clone();

    // Update chart kind, categories, series and options in place while preserving frame, unpassed options.primary_axis, and accessibility metadata.
    let updated = execute_request(request(&before, json!([
        {"op":"update_chart","slide_id":"slide-1","id":"chart","kind":"bar","categories":["Cat A","Cat B"],"options":{"legend":"hidden","data_labels":{"show_value":true,"position":"outside_end"}}}
    ]))).unwrap()["document"].clone();
    let chart = element(&updated, "chart");
    assert_eq!(chart["kind"], "bar");
    assert_eq!(chart["categories"], json!(["Cat A", "Cat B"]));
    assert_eq!(chart["options"]["primary_axis"], json!({"min": 0.0, "max": 5.0}));
    assert_eq!(chart["x"], element(&before, "chart")["x"]);
    assert_eq!(chart["width"], element(&before, "chart")["width"]);
    assert_eq!(updated["deck"]["slides"][0]["review"]["accessibility"]["chart"]["title"], "Original chart");

    // Switching to waterfall with unsupported data_labels or missing waterfall_totals gives actionable guidance.
    let cleared_axis = execute_request(request(&before, json!([
        {"op":"add_elements","slide_id":"slide-1","elements":[{"type":"chart","id":"wf-chart","x":40,"y":280,"width":400,"height":200,"kind":"column","categories":["Start","Delta","Total"],"series":[{"name":"Score","color":"1F4E8C","values":[19,49,68]}]}]}
    ]))).unwrap()["document"].clone();
    reject_atomic(&cleared_axis, json!({
        "op":"update_chart","slide_id":"slide-1","id":"wf-chart","kind":"waterfall",
        "options":{"data_labels":{"show_value":true},"waterfall_totals":[0,1]}
    }), "waterfall_totals");
    reject_atomic(&cleared_axis, json!({
        "op":"update_chart","slide_id":"slide-1","id":"wf-chart","kind":"waterfall",
        "options":{"legend":"hidden","waterfall_totals":[0,5]}
    }), "zero-based category indices");
    reject_atomic(&updated, json!({"op":"update_chart","slide_id":"slide-1","id":"rect","kind":"bar"}), "requires a chart element");

    // Valid standard <-> waterfall (chartEx) conversion on an authored deck exports and reopens cleanly;
    // replace_options: true resets options (e.g. clearing reverse or min/max).
    let with_reverse = execute_request(request(&updated, json!([
        {"op":"update_chart","slide_id":"slide-1","id":"chart","options":{"primary_axis":{"reverse":true}}}
    ]))).unwrap()["document"].clone();
    assert_eq!(element(&with_reverse, "chart")["options"]["primary_axis"]["reverse"], true);
    assert_eq!(element(&with_reverse, "chart")["options"]["primary_axis"]["min"], 0.0);
    let reset_opts = execute_request(request(&with_reverse, json!([
        {"op":"update_chart","slide_id":"slide-1","id":"chart","replace_options":true,"options":{"legend":"bottom"}}
    ]))).unwrap()["document"].clone();
    assert!(element(&reset_opts, "chart")["options"].get("primary_axis").is_none());
    assert_eq!(element(&reset_opts, "chart")["options"]["legend"], "bottom");

    // on a reopened native deck, same-family update_chart succeeds while chart<->chartEx conversion is rejected by NativeRegenerationGuard.
    let waterfall = execute_request(request(&cleared_axis, json!([
        {"op":"update_chart","slide_id":"slide-1","id":"wf-chart","kind":"waterfall",
         "options":{"legend":"hidden","waterfall_totals":[0,2]}}
    ]))).unwrap()["document"].clone();
    assert_eq!(element(&waterfall, "wf-chart")["kind"], "waterfall");
    let exported_wf = execute_request(json!({"op":"export_presentation","document":waterfall})).unwrap();
    let reopened_wf = execute_request(json!({"op":"open_presentation","id":"wf-reopen","base64":exported_wf["base64"]})).unwrap()["document"].clone();
    assert_eq!(element(&reopened_wf, "wf-chart")["kind"], "waterfall");
    reject_atomic(&reopened_wf, json!({
        "op":"update_chart","slide_id":"slide-1","id":"wf-chart","kind":"column",
        "categories":["A","B"],"series":[{"name":"Score","color":"1F4E8C","values":[10,20]}],
        "options":{"legend":"bottom"}
    }), "native chart/chartEx conversion requires a new chart object");
    let back_to_col = execute_request(request(&waterfall, json!([
        {"op":"update_chart","slide_id":"slide-1","id":"wf-chart","kind":"column",
         "categories":["A","B"],"series":[{"name":"Score","color":"1F4E8C","values":[10,20]}],
         "options":{"legend":"bottom"}}
    ]))).unwrap()["document"].clone();
    let exported_col = execute_request(json!({"op":"export_presentation","document":back_to_col})).unwrap();
    let reopened_col = execute_request(json!({"op":"open_presentation","id":"col-reopen","base64":exported_col["base64"]})).unwrap()["document"].clone();
    assert_eq!(element(&reopened_col, "wf-chart")["kind"], "column");

    // Source-bound chart: update_chart changing series/categories marks binding stale; remove_elements prunes bindings.
    let source = execute_request(json!({"op":"ingest","input":{"name":"metrics.csv","format":"csv","base64":STANDARD.encode("Category,Value\nStart,19\nDelta,49\nTotal,68\n")}})).unwrap();
    let binding = json!({
        "slide_id":"slide-1","element_id":"wf-chart","field":"/series/0/values/0",
        "source_id":source["id"],"source_sha256":source["sha256"],
        "locator":source["tables"][0]["locators"][0][1],"raw_value":source["tables"][0]["rows"][0][1],
        "value":19,"transform":"strict_numeric","stale":false
    });
    let bound_doc = execute_request(json!({
        "op":"new_document","id":"bound-chart","deck":waterfall["deck"],"sources":[source],"bindings":[binding]
    })).unwrap();
    let stale_after_update = execute_request(request(&bound_doc, json!([
        {"op":"update_chart","slide_id":"slide-1","id":"wf-chart","series":[{"name":"Score","color":"1F4E8C","values":[20,49,69]}]}
    ]))).unwrap();
    assert_eq!(stale_after_update["document"]["bindings"][0]["stale"], true);

    // Imported native chart with unrepresentable foreign attribute is protected by NativeRegenerationGuard for both update_chart and remove_elements.
    let mut pkg = aislide_core::package::Package::open(STANDARD.decode(exported_col["base64"].as_str().unwrap()).unwrap()).unwrap();
    let chart_xml = pkg.text("ppt/charts/chart1.xml").unwrap().replacen("<c:plotArea>", "<c:plotArea unknown=\"retained\">", 1);
    pkg.replace_part("ppt/charts/chart1.xml", chart_xml.into_bytes()).unwrap();
    let unrepresentable = execute_request(json!({"op":"open_presentation","id":"unrep","base64":STANDARD.encode(pkg.save().unwrap())})).unwrap()["document"].clone();
    reject_atomic(&unrepresentable, json!({"op":"update_chart","slide_id":"slide-1","id":"chart","kind":"bar"}), "cannot be regenerated");
    reject_atomic(&unrepresentable, json!({"op":"remove_elements","slide_id":"slide-1","ids":["chart"]}), "cannot be regenerated");

    // Imported native slide with retained XML spid reference rejects remove_elements; clean native slide allows remove_elements and exports cleanly.
    let mut spid_pkg = aislide_core::package::Package::open(STANDARD.decode(exported_col["base64"].as_str().unwrap()).unwrap()).unwrap();
    let slide_xml = spid_pkg.text("ppt/slides/slide1.xml").unwrap().replacen("</p:sld>", "<p:timing><p:tnLst><p:par><p:spTgt spid=\"2\"/></p:par></p:tnLst></p:timing></p:sld>", 1);
    spid_pkg.replace_part("ppt/slides/slide1.xml", slide_xml.into_bytes()).unwrap();
    let spid_doc = execute_request(json!({"op":"open_presentation","id":"spid-doc","base64":STANDARD.encode(spid_pkg.save().unwrap())})).unwrap()["document"].clone();
    let first_native_id = spid_doc["deck"]["slides"][0]["elements"][0]["id"].as_str().unwrap().to_owned();
    reject_atomic(&spid_doc, json!({"op":"remove_elements","slide_id":"slide-1","ids":[first_native_id]}), "retained shape reference");
    let native_removed = execute_request(request(&reopened_col, json!([{"op":"remove_elements","slide_id":"slide-1","ids":["rect"]}]))).unwrap()["document"].clone();
    assert!(execute_request(json!({"op":"export_presentation","document":native_removed})).is_ok());

    // Managed part with internal chart (pareto) rejects direct update_chart and child remove_elements, but allows root remove_elements + Undo.
    let pareto_example = execute_request(json!({"op":"part_catalog"})).unwrap()["presets"].as_array().unwrap().iter().find(|p| p["id"] == "vertical-bar-graph/pareto").unwrap()["example"].clone();
    let with_part = execute_request(request(&bound_doc, json!([
        {"op":"add_part","slide_id":"slide-1","id":"pareto-part","spec":pareto_example}
    ]))).unwrap()["document"].clone();
    let pareto_group = element(&with_part, "pareto-part");
    let internal_chart_id = pareto_group["children"].as_array().unwrap().iter().find(|c| c["type"] == "chart").unwrap()["id"].as_str().unwrap().to_owned();
    reject_atomic(&with_part, json!({"op":"update_chart","slide_id":"slide-1","id":internal_chart_id,"kind":"bar"}), "managed part");
    reject_atomic(&with_part, json!({"op":"remove_elements","slide_id":"slide-1","ids":[internal_chart_id]}), "managed part");

    // Locked or hidden elements (or groups with locked/hidden ancestors, or locked attached connectors) reject remove_elements and update_chart.
    for flag in ["locked", "hidden"] {
        let mut locked_deck = with_part["deck"].clone();
        locked_deck["slides"][0]["elements"][2]["visual"][flag] = json!(true);
        let chart_val = locked_deck["slides"][0]["elements"][6].clone();
        locked_deck["slides"][0]["elements"][9]["visual"][flag] = json!(true);
        locked_deck["slides"][0]["elements"][9]["children"].as_array_mut().unwrap().push(chart_val);
        locked_deck["slides"][0]["elements"].as_array_mut().unwrap().remove(6);
        let locked_doc = execute_request(json!({"op":"new_document","id":"locked-chart","deck":locked_deck})).unwrap();
        reject_atomic(&locked_doc, json!({"op":"update_chart","slide_id":"slide-1","id":"chart","kind":"bar"}), "unlock and show");
        reject_atomic(&locked_doc, json!({"op":"remove_elements","slide_id":"slide-1","ids":["shape"]}), "unlock and show");
        reject_atomic(&locked_doc, json!({"op":"remove_elements","slide_id":"slide-1","ids":["group"]}), "unlock and show");

        let mut locked_conn_deck = with_part["deck"].clone();
        locked_conn_deck["slides"][0]["elements"][8]["visual"] = json!({flag: true});
        let locked_conn_doc = execute_request(json!({"op":"new_document","id":"locked-conn","deck":locked_conn_deck})).unwrap();
        reject_atomic(&locked_conn_doc, json!({"op":"remove_elements","slide_id":"slide-1","ids":["rect"]}), "unlock and show");
    }

    // remove_elements handles chained ["shape", "connector"] in one operation, cleans up parts/metadata/bindings/reviews, and supports Undo.
    reject_atomic(&with_part, json!({"op":"remove_elements","slide_id":"slide-1","ids":["rect","does-not-exist"]}), "element not found: does-not-exist");
    let removed_res = execute_request(request(&with_part, json!([
        {"op":"remove_elements","slide_id":"slide-1","ids":["shape","connector","table","chart","wf-chart","pareto-part"]}
    ]))).unwrap();
    let removed = &removed_res["document"];
    let remaining_ids: Vec<&str> = removed["deck"]["slides"][0]["elements"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap()).collect();
    for gone in ["shape", "connector", "table", "chart", "wf-chart", "pareto-part"] {
        assert!(!remaining_ids.contains(&gone), "{gone} must be removed: {remaining_ids:?}");
    }
    assert!(removed["parts"].is_null(), "managed part entry must be removed");
    assert!(removed["bindings"].as_array().unwrap().is_empty(), "bindings for removed chart must be cleaned up");
    assert!(removed["deck"]["slides"][0]["review"].is_null(), "slide review entries for removed elements must be cleaned up");
    let undone = execute_request(json!({"op":"undo_transaction","document":removed,"expected_revision":removed["revision"],"receipt":removed_res["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], with_part["hash"]);
}

#[test]
fn issue58_remove_elements_reports_group_children_and_attached_connectors() {
    let before = populated();
    let remaining = |result: &Value| -> Vec<String> {
        result["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().map(|element| element["id"].as_str().unwrap().to_owned()).collect()
    };

    // A connector attached to a removed element goes with it, and the result names it instead of leaving the removal silent.
    let attached = execute_request(request(&before, json!([{"op":"remove_elements","slide_id":"slide-1","ids":["rect"]}]))).unwrap();
    assert_eq!(attached["removed"], json!([{"slide_id":"slide-1","requested":["rect"],"cascaded":["connector"]}]));
    assert!(!remaining(&attached).contains(&"connector".to_owned()));
    let restored = execute_request(json!({"op":"undo_transaction","document":attached["document"],"expected_revision":attached["document"]["revision"],"receipt":attached["receipt"]})).unwrap();
    assert_eq!(restored["document"]["hash"], before["hash"], "Undo restores the cascaded connector with its target");

    // A removed group takes its descendants with it: listed in document order, without the requested root.
    let group = execute_request(request(&before, json!([{"op":"remove_elements","slide_id":"slide-1","ids":["group"]}]))).unwrap();
    assert_eq!(group["removed"], json!([{"slide_id":"slide-1","requested":["group"],"cascaded":["nested-group","nested-text","nested-table"]}]));
    for gone in ["group", "nested-group", "nested-text", "nested-table"] {
        assert!(!remaining(&group).contains(&gone.to_owned()), "{gone} must be removed");
    }

    // One entry per operation; naming a connector explicitly leaves nothing to cascade, so it is requested rather than cascaded.
    let batch = execute_request(request(&before, json!([
        {"op":"remove_elements","slide_id":"slide-1","ids":["shape","connector"]},
        {"op":"remove_elements","slide_id":"slide-1","ids":["group"]}
    ]))).unwrap();
    assert_eq!(batch["removed"], json!([
        {"slide_id":"slide-1","requested":["shape","connector"],"cascaded":[]},
        {"slide_id":"slide-1","requested":["group"],"cascaded":["nested-group","nested-text","nested-table"]}
    ]));

    // A connector between two removed elements is reported once.
    let both_ends = execute_request(request(&before, json!([{"op":"remove_elements","slide_id":"slide-1","ids":["rect","shape"]}]))).unwrap();
    assert_eq!(both_ends["removed"][0]["cascaded"], json!(["connector"]));

    // Operations that remove nothing carry no removal report.
    let untouched = execute_request(request(&before, json!([{"op":"set_slide_background","slide_id":"slide-1","color":"ABCDEF"}]))).unwrap();
    assert!(untouched.get("removed").is_none());
}

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn exported_package(document: &Value) -> Package {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap()
}

fn reopened(package: &Package) -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    execute_request(json!({"op":"open_presentation","id":"native-chart","base64":STANDARD.encode(package.save().unwrap())})).unwrap()["document"].clone()
}

// Resolves a relationship target against the directory of the part that owns the relationship.
fn related_part(package: &Package, source: &str, id: &str) -> String {
    let (directory, name) = source.rsplit_once('/').unwrap();
    let relationships = roxmltree::Document::parse(package.text(&format!("{directory}/_rels/{name}.rels")).unwrap()).unwrap();
    let target = relationships.descendants().find(|node| node.attribute("Id") == Some(id)).unwrap().attribute("Target").unwrap();
    if let Some(absolute) = target.strip_prefix('/') { return absolute.to_owned(); }
    let mut path: Vec<&str> = directory.split('/').collect();
    for segment in target.split('/') {
        match segment { ".." => { path.pop(); } "." => {} segment => path.push(segment) }
    }
    path.join("/")
}

// The chart XML and embedded workbook that the first slide actually references; replaced chart parts may remain in the package unreferenced.
fn first_chart(package: &Package) -> (String, Package) {
    let slide = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let chart_id = slide.descendants().find(|node| node.tag_name().name() == "chart" && node.attribute((RELATIONSHIPS, "id")).is_some()).unwrap().attribute((RELATIONSHIPS, "id")).unwrap();
    let chart = related_part(package, "ppt/slides/slide1.xml", chart_id);
    let xml = package.text(&chart).unwrap().to_owned();
    let workbook_id = roxmltree::Document::parse(&xml).unwrap().descendants().find(|node| node.tag_name().name() == "externalData").unwrap().attribute((RELATIONSHIPS, "id")).unwrap().to_owned();
    let workbook = related_part(package, &chart, &workbook_id);
    (xml, Package::open(package.part(&workbook).unwrap().to_vec()).unwrap())
}

fn chart_cache(xml: &str, container: &str) -> Vec<String> {
    let document = roxmltree::Document::parse(xml).unwrap();
    let container = document.descendants().find(|node| node.tag_name().name() == container).unwrap();
    container.descendants().filter(|node| node.tag_name().name() == "v").map(|node| node.text().unwrap().to_owned()).collect()
}

fn workbook_column(workbook: &Package, column: &str, rows: std::ops::RangeInclusive<usize>) -> Vec<String> {
    let sheet = roxmltree::Document::parse(workbook.text("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    rows.map(|row| {
        let reference = format!("{column}{row}");
        let cell = sheet.descendants().find(|node| node.attribute("r") == Some(reference.as_str())).unwrap();
        cell.children().find(|node| node.tag_name().name() == "v").unwrap().text().unwrap().to_owned()
    }).collect()
}

#[test]
fn issue58_update_chart_on_imported_native_deck_rewrites_chart_and_workbook_and_roundtrips() {
    let series = |values: Value| json!([{"name":"Revenue","color":"1F4E8C","values":values}]);
    let values = |document: &Value| -> Vec<f64> { element(document, "revenue")["series"][0]["values"].as_array().unwrap().iter().map(|value| value.as_f64().unwrap()).collect() };
    let authored = execute_request(request(&original(), json!([
        {"op":"add_elements","slide_id":"slide-1","elements":[{"type":"chart","id":"revenue","x":40,"y":120,"width":600,"height":320,"kind":"column","categories":["Q1","Q2","Q3"],"series":series(json!([10, 20, 30]))}]}
    ]))).unwrap()["document"].clone();
    let native = reopened(&exported_package(&authored));
    assert_eq!(values(&native), [10.0, 20.0, 30.0]);

    // Same-kind update of the imported chart: more categories and different values, applied to the imported package rather than a regenerated deck.
    let updated = execute_request(request(&native, json!([
        {"op":"update_chart","slide_id":"slide-1","id":"revenue","categories":["Q1","Q2","Q3","Q4"],"series":series(json!([11, 22, 33, 44]))}
    ]))).unwrap()["document"].clone();
    let package = exported_package(&updated);
    let (chart, workbook) = first_chart(&package);
    assert_eq!(chart_cache(&chart, "cat"), ["Q1", "Q2", "Q3", "Q4"]);
    assert_eq!(chart_cache(&chart, "val"), ["11", "22", "33", "44"]);
    assert_eq!(workbook_column(&workbook, "B", 2..=5), ["11", "22", "33", "44"], "the embedded workbook must carry the same data as the chart cache");

    // Reopening the exported deck yields the updated model, so nothing was lost between update, export and import.
    let roundtrip = reopened(&package);
    assert_eq!(element(&roundtrip, "revenue")["categories"], json!(["Q1", "Q2", "Q3", "Q4"]));
    assert_eq!(values(&roundtrip), [11.0, 22.0, 33.0, 44.0]);
    assert_eq!(element(&roundtrip, "revenue")["x"], element(&native, "revenue")["x"]);
    assert_eq!(element(&roundtrip, "revenue")["width"], element(&native, "revenue")["width"]);

    // A second update on the reopened deck is only allowed when the chart and workbook written by the first one can be regenerated from the model.
    let again = execute_request(request(&roundtrip, json!([
        {"op":"update_chart","slide_id":"slide-1","id":"revenue","series":series(json!([12, 22, 33, 44]))}
    ]))).unwrap()["document"].clone();
    let (chart, workbook) = first_chart(&exported_package(&again));
    assert_eq!(chart_cache(&chart, "val"), ["12", "22", "33", "44"]);
    assert_eq!(workbook_column(&workbook, "B", 2..=5), ["12", "22", "33", "44"]);
}

fn orders(id: &str, [x, y, width, height]: [f64; 4], format: Value) -> Value {
    canonical_element(json!({"type":"table","id":id,"x":x,"y":y,"width":width,"height":height,"font_size":16,"format":format,"rows":[
        ["Region","Orders","Share","Comment"],["North","1,200","48%","Grew with the two shops that opened in spring"],["South","640","26%","Unchanged"],["Online","650","26%","First full year"]]}))
}

/// The style of one cell, by its row and column.
fn cell(table: &Value, row: usize, column: usize) -> &Value {
    &table["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == row && cell["column"] == column).unwrap_or_else(|| panic!("cell {row}, {column} of {table}"))["style"]
}

fn tracks(table: &Value, field: &str) -> Vec<f64> { table["format"][field]["values"].as_array().unwrap().iter().map(|value| value.as_f64().unwrap()).collect() }

fn overflowing(element: &Value) -> bool {
    let mut deck = original()["deck"].clone();
    deck["slides"][0]["elements"] = json!([element]);
    execute_request(json!({"op":"measure_layout","deck":deck})).unwrap()["measurements"].as_array().unwrap().iter().any(|measured| measured["overflow"] == true)
}

/// A table that comes without a look of its own reads like the tables that the core composes: what it says decides how wide its columns are,
/// amounts stand at the right edge, and names are bold.
#[test]
fn a_plain_table_gets_the_look_of_composed_tables() {
    let add = |elements: Value| execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":elements}]))).unwrap()["document"].clone();
    let given = orders("plain", [64.0, 120.0, 800.0, 240.0], json!({}));
    let document = add(json!([given]));
    let plain = element(&document, "plain");
    for field in ["x", "y", "width", "height", "font_size", "rows"] { assert_eq!(plain[field], given[field], "{field} stays as it was given"); }
    let widths = tracks(plain, "column_widths");
    assert!((widths.iter().sum::<f64>() - 800.0).abs() < 0.001 && widths[3] > 2.0 * widths[1] && widths[3] > 2.0 * widths[2], "{widths:?}");
    assert!(plain["format"].get("row_heights").is_none_or(Value::is_null), "rows that have room are as high as each other");
    for (row, column) in (0..4).flat_map(|row| (0..4).map(move |column| (row, column))) {
        let style = cell(plain, row, column);
        assert_eq!((&style["vertical"], style["text_style"]["bold"] == true), (&json!("middle"), row == 0 || column == 0), "{row}, {column}");
        assert_eq!(style["text_format"]["alignment"] == "right", column == 1 || column == 2, "{row}, {column}: amounts at the right, with their heading");
        assert!(style.get("fill").is_none_or(Value::is_null), "the fills are those of every table");
    }
    assert!(!overflowing(plain));
    // The file has it too.
    let read = reopened(&exported_package(&document));
    let amount = cell(element(&read, "plain"), 1, 1);
    assert_eq!((&amount["text_format"]["paragraphs"][0]["alignment"], &amount["vertical"]), (&json!("right"), &json!("middle")));

    // What somebody has decided stays.
    let set = |id: &str, format: Value| { let given = orders(id, [64.0, 120.0, 800.0, 240.0], format); (given.clone(), element(&add(json!([given])), id).clone()) };
    let (given, columns) = set("columns", json!({"column_widths":{"unit":"relative","values":[1,1,1,3]},"row_heights":{"unit":"relative","values":[1,2,2,2]}}));
    assert_eq!((&columns["format"]["column_widths"], &columns["format"]["row_heights"]), (&given["format"]["column_widths"], &given["format"]["row_heights"]));
    assert_eq!(cell(&columns, 1, 1)["text_format"]["alignment"], "right");
    let (given, own) = set("own", json!({"cells":[{"row":0,"column":0,"style":{"text_style":{"bold":true}}}]}));
    assert_eq!(own, given, "a table with a cell of its own has the look that it says");
    let mut merged = orders("merged", [64.0, 120.0, 800.0, 240.0], json!({"merges":[{"row":3,"column":1,"row_span":1,"col_span":2}]}));
    merged["rows"][3][2] = json!("");
    let merged = element(&add(json!([merged])), "merged").clone();
    assert_eq!(merged["format"]["cells"].as_array().unwrap().len(), 15, "a covered cell has no look");
    assert!(merged["format"].get("column_widths").is_none_or(Value::is_null));
    let group = json!({"type":"group","id":"group","x":64,"y":120,"width":800,"height":240,"view_width":800,"view_height":240,"children":[orders("inside", [0.0, 0.0, 800.0, 240.0], json!({}))]});
    assert_eq!(element(&add(json!([group])), "group"), &canonical_element(group), "a group is what somebody has drawn");
}

/// The room of a table decides about its rows, and a table never loses the room for a text to its look.
#[test]
fn a_table_has_room_for_its_texts_with_the_look_wherever_it_had_it_without() {
    let add = |given: &Value| element(&execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[given]}]))).unwrap()["document"], "plain").clone();
    let (mut dressed, mut plain, mut filled) = (0, 0, 0);
    for width in [150.0, 220.0, 300.0, 420.0, 560.0, 800.0] {
        for height in [80.0, 110.0, 140.0, 180.0, 240.0, 400.0] {
            let given = orders("plain", [64.0, 120.0, width, height], json!({}));
            let added = add(&given);
            assert!(!overflowing(&added) || overflowing(&given), "{width} x {height}");
            if added == given { plain += 1; continue; }
            dressed += 1;
            if let Some(heights) = added["format"]["row_heights"]["values"].as_array() {
                let heights: Vec<f64> = heights.iter().map(|value| value.as_f64().unwrap()).collect();
                assert!((heights.iter().sum::<f64>() - height).abs() < 0.001 && heights[1] > heights[2], "{width} x {height}: the long comment has the higher row: {heights:?}");
                filled += 1;
            }
        }
    }
    assert!(dressed > 15 && plain > 0 && filled > 0, "{dressed} dressed, {plain} plain, {filled} with rows of different heights");
}

/// Issue #163: a refusal says which element, entity, cell or field it is about and what to do. A request may hold hundreds of elements, and
/// "invalid element geometry or ID" or "duplicate graph ID" left the caller to look for the one that was meant.
#[test]
fn issue163_a_refusal_names_its_place_and_a_next_step() {
    let empty = original();
    let refused = |document: &Value, operation: Value| execute_request(request(document, json!([operation]))).unwrap_err().to_string();
    let elements = |elements: Value| refused(&empty, json!({"op":"add_elements","slide_id":"slide-1","elements":elements}));
    let part = |preset: &str, data: Value| refused(&empty, json!({"op":"add_part","slide_id":"slide-1","id":"figure","spec":{"version":1,"preset":preset,"title":"Figure","data":data}}));
    let graph = |change: &dyn Fn(&mut Value)| {
        let mut graph = json!({"version":1,"title":"Figure","show_title":false,"nodes":[{"id":"a","label":"A","x":40,"y":40,"width":200,"height":80},{"id":"b","label":"B","x":800,"y":40,"width":200,"height":80}],
            "groups":[{"id":"zone","label":"Zone","x":20,"y":200,"width":400,"height":200}],"edges":[{"id":"e","source":"a","target":"b","label":"next"}]});
        change(&mut graph);
        part("diagram/custom", json!({"kind":"diagram","graph":graph}))
    };
    let frame = |id: &str, x: f64, y: f64| json!({"type":"rect","id":id,"x":x,"y":y,"width":200,"height":50,"fill":"087F73"});
    let chart = |values: Value| elements(json!([{"type":"chart","id":"revenue","x":40,"y":40,"width":600,"height":320,"kind":"column","categories":["Q1","Q2","Q3"],"series":[{"name":"Plan","values":[1,2,3],"color":"1F4E8C"},{"name":"Sales","values":values,"color":"087F73"}]}]));
    let table = |rows: Value, format: Value| elements(json!([{"type":"table","id":"prices","x":40,"y":40,"width":600,"height":200,"rows":rows,"font_size":16,"format":format}]));
    let single = |kind: &str, categories: Value, values: Value| elements(json!([{"type":"chart","id":"share","x":40,"y":40,"width":600,"height":320,"kind":kind,"categories":categories,"series":[{"name":"Share","values":values,"color":"1F4E8C"}]}]));
    let items = json!({"kind":"items","items":[{"label":"One","detail":"First"},{"label":"Two","detail":"Second"}]});

    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("an edge from a node to itself", graph(&|graph| graph["edges"][0]["target"] = json!("a")), vec!["graph edge 'e' (edges[0])", "source and target are both 'a'", "connect two different nodes"]),
        ("an edge to nowhere", graph(&|graph| graph["edges"][0]["target"] = json!("missing")), vec!["graph edge 'e' (edges[0]) target", "'missing' is not a node", "use one of a, b"]),
        ("an edge to a group", graph(&|graph| graph["edges"][0]["source"] = json!("zone")), vec!["graph edge 'e' (edges[0]) source", "'zone' is a group", "use one of a, b"]),
        ("two nodes with one ID", graph(&|graph| graph["nodes"][1]["id"] = json!("a")), vec!["graph node 'a' (nodes[1]) id", "nodes[0] has already", "give this one another"]),
        ("a node in an unknown group", graph(&|graph| graph["nodes"][0]["group"] = json!("area")), vec!["graph node 'a' (nodes[0]) group", "'area'", "use one of zone"]),
        ("a color that is none", graph(&|graph| graph["nodes"][1]["fill"] = json!("blue")), vec!["graph node 'b' (nodes[1]) fill"]),
        ("an edge label above the diagram", graph(&|graph| graph["edges"][0]["label_placement"] = json!({"position":0.5,"side":"above","offset":128})), vec!["graph edge 'e' (edges[0]) label_placement", "x 0-1152", "Reduce label_placement.offset"]),
        ("a badge above the diagram", graph(&|graph| { graph["nodes"][0]["y"] = json!(0); graph["nodes"][1]["y"] = json!(0); graph["nodes"][0]["height"] = json!(40); graph["nodes"][1]["height"] = json!(40); graph["edges"][0]["badge"] = json!({"number":1,"position":0.5,"size":64}); }), vec!["graph edge 'e' (edges[0]) badge", "Change badge.position or badge.size"]),
        ("an icon node without an icon", graph(&|graph| graph["nodes"][0]["presentation"] = json!("icon")), vec!["graph node 'a' (nodes[0])", "add icon", "or leave presentation out"]),
        ("a merge over a cell with text", table(json!([["Item","Price in yen"],["One","1"]]), json!({"merges":[{"row":0,"column":0,"row_span":1,"col_span":2}]})), vec!["slide slide-1, element prices", "rows[0][1] holds \"Price in yen\"", "merges[0]", "Clear that cell, or move its text to rows[0][0]"]),
        ("a merge outside the table", table(json!([["Item",""],["One","1"]]), json!({"merges":[{"row":0,"column":0,"row_span":3,"col_span":1}]})), vec!["element prices", "merges[0]", "2 rows and 2 columns"]),
        ("a table with an uneven row", table(json!([["Item","Price"],["One"]]), json!({})), vec!["element prices", "rows[1] has 1 cells and rows[0] 2"]),
        ("a series with a value too few", chart(json!([1, 2])), vec!["slide slide-1, element revenue", "series[1] \"Sales\"", "2 values for 3 categories", "one value for every category"]),
        ("a value that is too large", chart(json!([1, 2e16, 3])), vec!["element revenue", "series[1] \"Sales\"", "for category 2", "use another unit"]),
        ("a negative value in a pie", single("pie", json!(["A","B"]), json!([3, -1])), vec!["element share", "series[0] \"Share\" has -1 for category 2", "a column or bar chart takes such data"]),
        ("a doughnut of zeros", single("doughnut", json!(["A","B"]), json!([0, 0])), vec!["element share", "every value is 0"]),
        ("a category without a total in a 100% stack", single("percent_stacked_column", json!(["A","B"]), json!([3, 0])), vec!["element share", "the values of category 2 add up to 0", "a stacked_column or stacked_bar chart"]),
        ("a scatter chart with words for its x values", single("scatter", json!(["1","B"]), json!([3, 1])), vec!["element share", "categories[1] is \"B\"", "x values from the categories", "use a line chart"]),
        ("a funnel with a zero", single("funnel", json!(["A","B"]), json!([3, 0])), vec!["element share", "series[0] \"Share\" has 0 for category 2", "a bar chart"]),
        ("a treemap without its options", single("treemap", json!(["A","B"]), json!([3, 1])), vec!["element share", "treemap and sunburst take options.hierarchy"]),
        ("a category that is too long", single("column", json!(["A", "b".repeat(81)]), json!([3, 1])), vec!["element share", "categories[1]: text exceeds 80 characters"]),
        ("a frame beside the slide", elements(json!([frame("inside", 40.0, 40.0), frame("outside", 1200.0, 40.0)])), vec!["slide slide-1, element outside", "x + width = 1400", "1280x720 canvas", "move or resize it"]),
        ("a frame without a width", elements(json!([{"type":"rect","id":"thin","x":40,"y":40,"width":0,"height":50,"fill":"087F73"}])), vec!["element thin", "width 0 is not above 0"]),
        ("a frame beside its group", elements(json!([{"type":"group","id":"box","x":40,"y":40,"width":300,"height":300,"view_width":100,"view_height":100,"children":[frame("child", 10.0, 10.0)]}])), vec!["slide slide-1, element child", "x + width = 210", "100x100 coordinate space of its group"]),
        ("one ID for two elements", elements(json!([frame("twice", 40.0, 40.0), frame("twice", 40.0, 200.0)])), vec!["slide slide-1, element twice", "duplicate element ID", "give this one another"]),
        ("an element without an ID", elements(json!([frame("first", 40.0, 40.0), frame("", 40.0, 200.0)])), vec!["slide slide-1, element 2 of its list", "has no ID"]),
        ("a font size out of range", elements(json!([{"type":"text","id":"tiny","x":40,"y":40,"width":200,"height":50,"text":"Tiny","font_size":4,"color":"000000","bold":false}])), vec!["slide slide-1, element tiny", "8-120 pixels, not 4"]),
        ("a diagram with another title", graph(&|graph| graph["title"] = json!("Flow")), vec!["the title of the part is \"Figure\"", "that of data.graph is \"Flow\"", "the same text in both"]),
        ("an unknown variant", part("list/columns", items.clone()), vec!["\"list/columns\"", "list/balanced", "list/agenda", "part_catalog"]),
        ("an unknown category", part("lists/balanced", items.clone()), vec!["\"lists/balanced\"", "part_catalog"]),
        ("a preset without a variant", part("list", items.clone()), vec!["\"list\"", "category/variant", "part_catalog"]),
    ];
    let unclear: Vec<_> = cases.iter().flat_map(|(name, message, expected)| expected.iter().filter(|fragment| !message.contains(**fragment)).map(move |fragment| format!("{name}: expected {fragment:?} in {message}"))).collect();
    assert!(unclear.is_empty(), "{unclear:#?}");

    // A part that was scaled after it was drawn: the message says how a part gets another size.
    let spec = json!({"version":1,"preset":"list/balanced","title":"Figure","data":items});
    let scaled = execute_request(request(&empty, json!([
        {"op":"add_part","slide_id":"slide-1","id":"figure","spec":spec}, {"op":"set_frame","slide_id":"slide-1","id":"figure","frame":{"x":64,"y":64,"width":700,"height":400}}
    ]))).unwrap()["document"].clone();
    let mut changed = spec.clone();
    changed["title"] = json!("Another title");
    let update = json!({"op":"update_part","slide_id":"slide-1","id":"figure","spec":changed});
    let message = refused(&scaled, update.clone());
    for fragment in ["part metadata is stale: figure on slide slide-1", "Undo that edit", "insert a new part", "update it with a new layout"] { assert!(message.contains(fragment), "expected {fragment:?} in {message}"); }
    let drawn = execute_request(request(&empty, json!([{"op":"add_part","slide_id":"slide-1","id":"figure","spec":spec}]))).unwrap()["document"].clone();
    let message = execute_request(request(&drawn, json!([{"op":"set_frame","slide_id":"slide-1","id":"figure","frame":{"x":64,"y":64,"width":700,"height":400}}, update]))).unwrap_err().to_string();
    for fragment in ["operation 2", "stale after an earlier edit in this batch: figure on slide slide-1", "before that edit"] { assert!(message.contains(fragment), "expected {fragment:?} in {message}"); }
    // The way that the messages name works.
    let mut resized = spec.clone();
    resized["layout"] = json!({"x":64,"y":64,"width":700,"height":400});
    assert!(execute_request(request(&drawn, json!([{"op":"update_part","slide_id":"slide-1","id":"figure","spec":resized}]))).is_ok());

    // Of several IDs in one call, the one that is not there.
    let two = execute_request(request(&empty, json!([{"op":"add_elements","slide_id":"slide-1","elements":[frame("first", 40.0, 40.0)]}]))).unwrap()["document"].clone();
    let message = refused(&two, json!({"op":"set_effects","slide_id":"slide-1","ids":["first","second"],"effects":{"glow":null}}));
    assert!(message.contains("not found: second"), "{message}");
}

/// A gradient begins with the color of its shape. Another color alone takes its place, and what does not go together is refused in words.
#[test]
fn another_fill_takes_the_place_of_a_gradient() {
    let shape = json!({"type":"shape","id":"shade","x":100,"y":100,"width":300,"height":180,"preset":"rect","fill":"123456","stroke":"000000","stroke_width":2,"rotation":0,"text":"","font_size":24,"color":"000000","bold":false,
        "visual":{"gradient":{"kind":"linear","angle":60,"stops":[{"offset":0,"color":"123456","opacity":1},{"offset":1,"color":"ABCDEF","opacity":0.4}]}}});
    let surface = |document: &Value, surface: Value| execute_request(request(document, json!([{"op":"set_surface","slide_id":"slide-1","ids":["shade"],"surface":surface}]))).map(|answer| answer["document"].clone()).map_err(|error| error.to_string());
    let made = execute_request(request(&original(), json!([{"op":"add_elements","slide_id":"slide-1","elements":[shape]}]))).unwrap()["document"].clone();
    let reopened = |document: &Value| execute_request(json!({"op":"open_presentation","id":"again","base64":execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"]})).unwrap()["document"].clone();
    for document in [&made, &reopened(&made)] {
        assert_eq!(element(document, "shade")["visual"]["gradient"]["stops"].as_array().unwrap().len(), 2);
        for patch in [json!({"fill":"12AB34"}), json!({"fill":"12AB34","gradient":null}), json!({"fill":"@accent1"})] {
            let changed = surface(document, patch.clone()).unwrap_or_else(|error| panic!("{patch}: {error}"));
            for shown in [&changed, &reopened(&changed)] {
                assert_eq!((element(shown, "shade")["fill"].clone(), element(shown, "shade")["visual"]["gradient"].clone()), (patch["fill"].clone(), Value::Null), "{patch}");
            }
        }
        // The same color again changes nothing, and an outline has no part in it.
        for patch in [json!({"fill":"123456"}), json!({"stroke":"FF0000"})] {
            assert_eq!(element(&surface(document, patch.clone()).unwrap(), "shade")["visual"]["gradient"], element(document, "shade")["visual"]["gradient"], "{patch}");
        }
        let other = json!({"kind":"linear","angle":60,"stops":[{"offset":0,"color":"654321","opacity":1},{"offset":1,"color":"ABCDEF","opacity":1}]});
        let error = surface(document, json!({"gradient":other})).unwrap_err();
        assert!(error.contains("first color of a gradient (654321)") && error.contains("(123456)") && error.contains("leave the gradient out"), "{error}");
        assert_eq!(element(&surface(document, json!({"fill":"654321","gradient":other})).unwrap(), "shade")["fill"], "654321");
        let error = surface(document, json!({"opacity":0.5})).unwrap_err();
        assert!(error.contains("a gradient has the opacity of its stops"), "{error}");
    }
}
