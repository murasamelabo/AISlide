use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

fn column_spec() -> Value {
    json!({"version":1,"preset":"vertical-bar-graph/balanced","title":"Quarterly volume","subtitle":"Synthetic example","data":{"kind":"chart","categories":["Q1","Q2","Q3"],"series":[{"name":"Volume","values":[12,24,18]}],"x_axis":"Quarter","y_axis":"Units"}})
}

fn open_list_spec(preset: &str) -> Value {
    json!({"version":1,"preset":preset,"title":"Operating capabilities","subtitle":"Synthetic example","data":{"kind":"items","items":[
        {"label":"Collection","detail":"Bring the relevant signals together."},
        {"label":"Coordination","detail":"Connect decisions across teams."},
        {"label":"Judgment","detail":"Keep priorities and outcomes explicit."},
        {"label":"Learning","detail":"Use feedback to improve the next response."}
    ]}})
}

#[test]
fn issue95_set_groups_keep_one_row_pitch_so_the_nth_item_of_every_column_is_on_one_line() {
    let items = |count: usize, prefix: &str| (1..=count).map(|index| format!("{prefix}{index}")).collect::<Vec<_>>();
    for (preset, surface) in ["list-set/balanced", "list-set/labeled"].into_iter().flat_map(|preset| ["edge_line", "tint", "outline", "open", "header"].map(|surface| (preset, surface))) {
        let spec = json!({"version":1,"preset":preset,"title":"Groups","data":{"kind":"groups","groups":[
            {"label":"One","items":items(4, "a")},{"label":"Two","items":items(3, "b")},{"label":"Three","items":items(2, "c")}]}});
        let element = execute_request(json!({"op":"create_part","id":"groups","spec":spec,"look":{"surface":surface}})).unwrap();
        let children = element["children"].as_array().unwrap();
        let top_of = |text: &str| children.iter().find(|child| child["text"] == text).unwrap()["y"].as_f64().unwrap();
        for row in 1..=4 {
            let tops: Vec<f64> = [("a", 4), ("b", 3), ("c", 2)].iter().filter(|(_, count)| row <= *count).map(|(prefix, _)| top_of(&format!("{prefix}{row}"))).collect();
            assert!(tops.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 1e-9), "{preset}: item {row} is on one line across the columns: {tops:?}");
        }
        // The pitch comes from the longest column, so a shorter column ends early instead of spreading its items out.
        let pitch = top_of("a2") - top_of("a1");
        assert!((top_of("c2") - top_of("c1") - pitch).abs() < 1e-9, "{preset}");
        assert!(top_of("c2") < top_of("a4"), "{preset}");
    }
    // Columns with as many items as each other are drawn as before.
    let even = json!({"version":1,"preset":"list-set/balanced","title":"Groups","data":{"kind":"groups","groups":[
        {"label":"One","items":items(3, "a")},{"label":"Two","items":items(3, "b")}]}});
    let element = execute_request(json!({"op":"create_part","id":"groups","spec":even,"look":{"surface":"edge_line"}})).unwrap();
    let children = element["children"].as_array().unwrap();
    let top = |text: &str| children.iter().find(|child| child["text"] == text).unwrap()["y"].as_f64().unwrap();
    assert!((top("a2") - top("a1") - (400.0 - 72.0) / 3.0).abs() < 1e-9, "{}", top("a2") - top("a1"));
}

#[test]
fn comparison_panels_are_deterministic_native_columns_with_meaningful_icons() {
    let icon = execute_request(json!({"op":"create_graph_icon","base64":STANDARD.encode(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect x="4" y="4" width="16" height="16" fill="teal"/></svg>"#),"mime_type":"image/svg+xml","alt":"Synthetic indicator"})).unwrap();
    let spec = json!({"version":1,"preset":"contrast/panels","title":"Synthetic comparison","data":{"kind":"comparison_panels","transition":true,"panels":[
        {"label":"Before","fill":"F3F5FA","heading_fill":"AEBBE9","heading_color":"202525","accent":"CC3355","icon_fill":"FBE9EE","items":[{"text":"Signals are joined manually.","icon":icon},{"text":"Context is rebuilt between tools.","icon":icon}]},
        {"label":"After","fill":"EDF7F4","heading_fill":"087F73","heading_color":"FFFFFF","accent":"087F73","icon_fill":"DDF2EC","items":[{"text":"Signals are available together.","icon":icon},{"text":"Context is shared across the workflow.","icon":icon}]}
    ]}});
    let element = execute_request(json!({"op":"create_part","id":"panel-comparison","spec":spec})).unwrap();
    assert_eq!(element, execute_request(json!({"op":"create_part","id":"panel-comparison","spec":spec})).unwrap());
    let children = element["children"].as_array().unwrap();
    assert_eq!(children.iter().filter(|child| child["type"] == "picture").count(), 4);
    let area = |fill: &str| children.iter().find(|child| child["preset"] == "roundRect" && child["fill"] == fill && child["height"].as_f64().is_some_and(|height| height > 200.0)).unwrap_or_else(|| panic!("the panel in {fill}"));
    assert_eq!((&area("F3F5FA")["height"], &area("F3F5FA")["width"], &area("F3F5FA")["y"]), (&area("EDF7F4")["height"], &area("EDF7F4")["width"], &area("EDF7F4")["y"]));
    assert!(children.iter().any(|child| child["preset"] == "chevron" && child["fill"] == "087F73"));
    let statement = |text: &str| children.iter().find(|child| child["text"] == text).unwrap();
    for (left, right) in [("Signals are joined manually.", "Signals are available together."), ("Context is rebuilt between tools.", "Context is shared across the workflow.")] {
        let (left, right) = (statement(left), statement(right));
        assert_eq!((&left["format"]["alignment"], &right["format"]["alignment"]), (&json!("left"), &json!("left")));
        // Both statements of a pair stand on one line and have one size.
        assert_eq!((&left["y"], &left["height"], &left["font_size"]), (&right["y"], &right["height"], &right["font_size"]));
        assert!(left["font_size"].as_f64().unwrap() >= 18.0, "{left}");
    }
    let output = execute_request(json!({"op":"export","deck":deck(element)})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"comparison-native","base64":output["base64"]})).unwrap();
    let reopened = &opened["document"]["deck"]["slides"][0]["elements"][0]["children"];
    assert_eq!(reopened.as_array().unwrap().iter().filter(|child| child["type"] == "picture").count(), 4);
    assert!(reopened.as_array().unwrap().iter().any(|child| child["text"] == "Context is shared across the workflow."));
    let mut positioned = spec.clone();
    positioned["layout"] = json!({"x":32,"y":120,"width":1216,"height":528,"show_title":false});
    let fitted = execute_request(json!({"op":"create_part","id":"fitted-panels","spec":positioned})).unwrap();
    for child in fitted["children"].as_array().unwrap().iter().filter(|child| child["type"] == "picture" || child["preset"] == "ellipse") {
        assert!((child["width"].as_f64().unwrap() - child["height"].as_f64().unwrap()).abs() < 0.000001, "square icons and circular badges must keep their aspect ratio");
    }
    let document = execute_request(json!({"op":"new_document","id":"panel-clearance","deck":deck(fitted)})).unwrap();
    let preflight = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0],"min_font_size":10}})).unwrap();
    assert!(!preflight["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONTAINER_PADDING" || finding["code"] == "IMAGE_ASPECT_DISTORTED"), "{preflight}");
    let mut crowded = spec.clone();
    for panel in crowded["data"]["panels"].as_array_mut().unwrap() {
        panel["body_size"] = json!(28);
        for item in panel["items"].as_array_mut().unwrap() { item["text"] = json!("Repeated synthetic words. ".repeat(8)); }
    }
    assert!(execute_request(json!({"op":"create_part","id":"crowded-panels","spec":crowded})).is_err(), "panel text must not silently shrink to fit");
}

#[test]
fn open_list_presets_keep_content_without_decorative_boxes_rails_or_numbers() {
    for preset in ["list/rows", "list-horizontal/columns", "list-enumeration/grid"] {
        let spec = open_list_spec(preset);
        let rendered = execute_request(json!({"op":"create_part","id":"open-list","spec":spec})).unwrap();
        let children = rendered["children"].as_array().unwrap();
        assert!(children.iter().all(|element| element["type"] == "text"), "{preset}: decorative geometry");
        assert!(children.iter().all(|element| [json!("@dk1"), json!("@dk2")].contains(&element["color"])), "{preset}: automatic category color");
        let mut expected = vec![spec["title"].clone(), spec["subtitle"].clone()];
        for item in spec["data"]["items"].as_array().unwrap() { expected.extend([item["label"].clone(), item["detail"].clone()]); }
        assert_eq!(children.iter().map(|element| element["text"].clone()).collect::<Vec<_>>(), expected, "{preset}: content or automatic numbering");
        let labels: Vec<_> = children.iter().skip(2).step_by(2).collect();
        if preset == "list/rows" {
            assert!(labels.iter().all(|label| label["x"] == labels[0]["x"]));
            assert!(labels.windows(2).all(|pair| pair[0]["y"].as_f64().unwrap() < pair[1]["y"].as_f64().unwrap()));
        } else if preset == "list-horizontal/columns" {
            assert!(labels.iter().all(|label| label["y"] == labels[0]["y"]));
            assert!(labels.windows(2).all(|pair| pair[0]["x"].as_f64().unwrap() < pair[1]["x"].as_f64().unwrap()));
        } else {
            assert_eq!(labels[0]["y"], labels[1]["y"]);
            assert_eq!(labels[0]["x"], labels[2]["x"]);
            assert!(labels[0]["y"].as_f64().unwrap() < labels[2]["y"].as_f64().unwrap());
        }
    }
}

#[test]
fn open_list_catalog_recommends_new_compositions_and_retains_legacy_ids() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let presets = catalog["presets"].as_array().unwrap();
    assert_eq!(presets.len(), 154);
    for (category, variant) in [("list", "rows"), ("list-horizontal", "columns"), ("list-enumeration", "grid")] {
        let id = format!("{category}/{variant}");
        let entry = presets.iter().find(|entry| entry["id"] == id).unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(entry["recommended"], true);
        assert!(!entry["use_when"].as_str().unwrap().is_empty());
        assert!(!entry["avoid_when"].as_str().unwrap().is_empty());
        assert_eq!(entry["example"]["preset"], id);
        for legacy in ["balanced", "focus", "labeled"] {
            assert!(presets.iter().any(|entry| entry["id"] == format!("{category}/{legacy}")));
        }
    }
}

/// A digest of a presentation without its slide master, whose text styles are no concern of a diagram.
fn digest_without_master(saved: &Value) -> String {
    use sha2::{Digest, Sha256};
    let package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    let mut digest = Sha256::new();
    for (name, part) in package.parts().iter().filter(|(name, _)| name.as_str() != "ppt/slideMasters/slideMaster1.xml") { digest.update(name); digest.update(part); }
    format!("{:x}", digest.finalize())
}

#[test]
fn open_list_additions_preserve_all_nine_legacy_native_exports() {
    // Numerals take their accent only while it is readable on white. The default palette's fourth accent (2.96:1) falls back to @dk1,
    // which changes the four presets that number four or more items; the other five are as in their first release.
    for (preset, expected) in [
        ("list/balanced", "4cf3b22e37f3c656c73d2816724d8bb34ccc3ee04695cac3476691843be5cdf4"),
        ("list/focus", "6b6fe06f1e709f2ff8f0190ec50d60f977ce40b7b327844adfea2ccac062f52f"),
        ("list/labeled", "86b4999dbde1dbe4de0db2ed7de99e63f9326d11bf53c1b484550d03d90ba0ef"),
        ("list-horizontal/balanced", "d349b69ad994db821d8025315302f31513d9b024682c2adc47d66d2b221209d1"),
        ("list-horizontal/focus", "e2afbaa6c133eef100e7e689307d915e4fd2f478f9e87e49065e6237b0f5d0f8"),
        ("list-horizontal/labeled", "ce8d8a712a6d07d7a05da3650855d50cf607137a1fdd56c5859942ef08b7971a"),
        ("list-enumeration/balanced", "035efc6134e12f56746e5c7fd41b23f196d4f22cfe3674b714507a7dde628f44"),
        ("list-enumeration/focus", "572ad100d9322886ded06555184134a6c572c14d352a1d5a4f0a6a98e00414ac"),
        ("list-enumeration/labeled", "4a427ab9fec6d67f6d3522e65fdf582d3212d84ab6547d71c75851ec2d57712b"),
    ] {
        // The look of the parts that earlier versions drew. An update keeps it.
        let rendered = execute_request(json!({"op":"create_part","id":"legacy-list","spec":open_list_spec(preset),"look":{"surface":"edge_line"}})).unwrap();
        let saved = execute_request(json!({"op":"export","deck":deck(rendered)})).unwrap();
        assert_eq!(digest_without_master(&saved), expected, "{preset}");
    }
}

#[test]
fn open_list_native_layout_update_reopen_and_undo_preserve_editability() {
    for preset in ["list/rows", "list-horizontal/columns", "list-enumeration/grid"] {
        let mut spec = open_list_spec(preset);
        spec["layout"] = json!({"x":24,"y":36,"width":1152,"height":424,"show_title":false});
        let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
        let document = execute_request(json!({"op":"new_document","id":"open-list-native","deck":scene})).unwrap();
        let inserted = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[
            {"op":"add_part","slide_id":"slide","id":"open-list","spec":spec}
        ]})).unwrap();
        let group = &inserted["document"]["deck"]["slides"][0]["elements"][0];
        assert_eq!(group["x"], 24.0); assert_eq!(group["y"], 36.0);
        let children = group["children"].as_array().unwrap();
        assert_eq!(children.len(), 8);
        assert!(children.iter().all(|child| child["type"] == "text"));
        let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"open-list-reopened","base64":saved["base64"]})).unwrap();
        assert_eq!(opened["document"]["parts"][0]["stale"], false);
        assert_eq!(opened["document"]["parts"][0]["spec"], inserted["document"]["parts"][0]["spec"]);
        assert!(opened["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().all(|child| child["type"] == "text"));
        let unchanged = execute_request(json!({"op":"update_part","document":opened["document"],"expected_revision":0,"slide_id":"slide","id":"open-list","spec":spec})).unwrap();
        assert!(unchanged["receipt"].is_null(), "{preset}");
        assert_eq!(execute_request(json!({"op":"export_presentation","document":unchanged["document"]})).unwrap()["base64"], saved["base64"]);
        spec["data"]["items"][0]["detail"] = json!("Updated synthetic explanation.");
        let updated = execute_request(json!({"op":"update_part","document":opened["document"],"expected_revision":0,"slide_id":"slide","id":"open-list","spec":spec})).unwrap();
        assert_eq!(updated["document"]["parts"][0]["stale"], false);
        let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":1,"receipt":updated["receipt"]})).unwrap();
        assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], saved["base64"]);
        spec["layout"]["width"] = json!(1080);
        let fractional = execute_request(json!({"op":"create_part","id":"fractional-list","spec":spec})).unwrap();
        let exported = execute_request(json!({"op":"export","deck":deck(fractional.clone())})).unwrap();
        let reopened = execute_request(json!({"op":"open_presentation","id":"fractional-list","base64":exported["base64"]})).unwrap();
        let restored = &reopened["document"]["deck"]["slides"][0]["elements"][0];
        for (source, target) in fractional["children"].as_array().unwrap().iter().zip(restored["children"].as_array().unwrap()) {
            assert_eq!(source["text"], target["text"]);
            for field in ["x", "y", "width", "height"] { assert!((source[field].as_f64().unwrap() - target[field].as_f64().unwrap()).abs() <= 1.0 / 9525.0, "{preset}: {field}"); }
        }
    }
}

#[test]
fn open_list_japanese_text_and_titleless_frames_remain_measurable() {
    for preset in ["list/rows", "list-horizontal/columns", "list-enumeration/grid"] {
        for titleless in [false, true] {
            let mut spec = open_list_spec(preset);
            for item in spec["data"]["items"].as_array_mut().unwrap() {
                item["label"] = json!("人とAIの役割分担");
                item["detail"] = json!("人が優先度と成果を定義し、AIエージェントが調査と調整を担う。判断の根拠を共有し、継続的に改善する。");
            }
            if titleless { spec["layout"] = json!({"x":24,"y":36,"width":1152,"height":424,"show_title":false}); }
            let rendered = execute_request(json!({"op":"create_part","id":"open-japanese","spec":spec})).unwrap();
            let measured = execute_request(json!({"op":"measure_layout","deck":deck(rendered)})).unwrap();
            assert!(measured["measurements"].as_array().unwrap().iter().all(|entry| entry["overflow"] == false && entry["missing_glyphs"] == 0), "{preset}: {measured}");
        }
    }
}

#[test]
fn open_list_limits_reject_wrong_categories_and_excess_items() {
    for preset in ["list/columns", "list-horizontal/rows", "list-enumeration/rows", "flow/rows", "pie-chart/grid"] {
        let error = execute_request(json!({"op":"create_part","id":"invalid-open-list","spec":open_list_spec(preset)})).unwrap_err().to_string();
        assert!(error.contains("unknown part variant"), "{error}");
    }
    for (preset, maximum) in [("list/rows",8), ("list-horizontal/columns",4), ("list-enumeration/grid",8)] {
        for length in [2, maximum, maximum + 1] {
            let mut spec = open_list_spec(preset);
            spec["data"]["items"] = json!((0..length).map(|index| json!({"label":format!("Topic {}",index+1),"detail":"Short explanation."})).collect::<Vec<_>>());
            let result = execute_request(json!({"op":"create_part","id":"open-list-limit","spec":spec}));
            if length <= maximum { assert!(result.is_ok(), "{preset}: {result:?}"); }
            else { assert!(result.unwrap_err().to_string().contains(&format!("2-{maximum} items"))); }
        }
    }
}

#[test]
fn open_list_selection_policy_is_in_every_core_authoring_guide() {
    for profile_id in ["consulting-decision", "technical-explainer", "event-talk", "status-report"] {
        let guide = execute_request(json!({"op":"best_practice_guide","profile_id":profile_id})).unwrap();
        let markdown = guide["markdown"].as_str().unwrap();
        for phrase in ["Choose the information relationship before the layout", "list/rows", "list-horizontal/columns", "list-enumeration/grid", "use_when", "avoid_when", "do not randomize layouts", "Existing preset IDs retain their rendering"] {
            assert!(markdown.contains(phrase), "{profile_id}: missing {phrase}");
        }
    }
}

fn deck(element: Value) -> Value {
    json!({"version":1,"title":"Parts test","width":1280,"height":720,"slides":[{"id":"slide","title":"Parts","background":"FFFFFF","notes":"Synthetic examples","elements":[element]}]})
}

#[test]
fn issue21_incompatible_saved_part_is_unmanaged_without_losing_native_content() {
    let short = "A".repeat(18);
    let long = "A".repeat(36);
    let spec = json!({"version":1,"preset":"gantt-chart/labeled","title":"Synthetic schedule","data":{"kind":"timeline","periods":["First","Next"],"tasks":[{"label":short,"start":0,"end":2,"progress":0.5}]}});
    let mut scene = deck(json!({}));
    scene["slides"][0]["elements"] = json!([]);
    let mut second = scene["slides"][0].clone(); second["id"] = json!("second");
    scene["slides"].as_array_mut().unwrap().push(second);
    let created = execute_request(json!({"op":"new_document","id":"legacy-parts","deck":scene})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":created,"expected_revision":0,"slide_id":"slide","id":"legacy","spec":spec})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":inserted["document"],"expected_revision":1,"slide_id":"second","id":"valid","spec":column_spec()})).unwrap();
    let output = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let pristine = Package::open(STANDARD.decode(output["base64"].as_str().unwrap()).unwrap()).unwrap();
    let metadata_path = pristine.parts().keys().find(|path| path.starts_with("customXml/aislide-provenance") && path.ends_with(".xml")).unwrap().clone();
    assert!(pristine.text(&metadata_path).unwrap().contains(&short));
    for renamed in [false, true] {
        let mut entries = pristine.parts().clone();
        entries.insert(metadata_path.clone(), pristine.text(&metadata_path).unwrap().replace(&short, &long).into_bytes());
        if renamed {
            let bytes = entries.remove(&metadata_path).unwrap();
            entries.insert("customXml/item1.xml".into(), bytes);
            for path in ["[Content_Types].xml", "ppt/_rels/presentation.xml.rels"] {
                let xml = String::from_utf8(entries[path].clone()).unwrap().replace(&metadata_path, "customXml/item1.xml");
                entries.insert(path.into(), xml.into_bytes());
            }
        }
        let source = Package::from_parts(entries).unwrap().save().unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"legacy-open","base64":STANDARD.encode(&source)})).unwrap();
        let document = &opened["document"];
        assert_eq!(document["parts"].as_array().unwrap().len(), 1);
        assert_eq!(document["parts"][0]["element_id"], "valid");
        assert_eq!(document["parts"][0]["stale"], false);
        assert_eq!(document["deck"]["slides"][0]["elements"][0]["id"], "legacy");
        let warnings = opened["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
        for detail in ["PART_METADATA_UNMANAGED", "parts[0]", "slide_id=slide", "element_id=legacy", "spec.data.tasks[0].label", "36 > 32"] {
            assert!(warnings.contains(detail), "missing {detail}: {warnings}");
        }
        let unchanged = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        assert_eq!(STANDARD.decode(unchanged["base64"].as_str().unwrap()).unwrap(), source);
        let changed = execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":0,"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck/slides/1/notes","value":"Reviewed synthetic notes"}]}})).unwrap();
        let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
        let package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(package.part("ppt/slides/slide1.xml").unwrap(), pristine.part("ppt/slides/slide1.xml").unwrap());
        let restored = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":1,"receipt":changed["receipt"]})).unwrap();
        assert_eq!(restored["document"]["hash"], document["hash"]);
        let restored_bytes = execute_request(json!({"op":"export_presentation","document":restored["document"]})).unwrap();
        assert_eq!(STANDARD.decode(restored_bytes["base64"].as_str().unwrap()).unwrap(), source);
    }
    let mut invalid_new = spec; invalid_new["data"]["tasks"][0]["label"] = json!(long);
    assert!(execute_request(json!({"op":"create_part","id":"invalid-new","spec":invalid_new})).is_err());
}

fn issue22_stale_native_document() -> Value {
    let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
    let document = execute_request(json!({"op":"new_document","id":"stale-detach","deck":scene})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"managed","spec":column_spec()})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let mut package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replace("Quarterly volume", "Manual content");
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"stale-native","base64":STANDARD.encode(bytes)})).unwrap();
    assert_eq!(opened["document"]["parts"][0]["stale"], true);
    opened["document"].clone()
}

#[test]
fn issue21_quarantine_does_not_bypass_provenance_structure_identity_or_count_limits() {
    let document = issue22_stale_native_document();
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let path = package.parts().keys().find(|path|path.starts_with("customXml/aislide-provenance") && path.ends_with(".xml")).unwrap().clone();
    let xml = package.text(&path).unwrap();
    for mode in ["bad-hash", "duplicate-id", "too-many", "malformed-xml", "unknown-field"] {
        let parsed = roxmltree::Document::parse(xml).unwrap();
        let array = parsed.descendants().find(|node|node.attribute("name")==Some("parts")).unwrap().children().find(|node|node.is_element()).unwrap();
        let record = array.children().find(|node|node.is_element()).unwrap();
        let title = record.descendants().find(|node|node.attribute("name")==Some("title")).unwrap().children().find(|node|node.is_element()).unwrap();
        let mut record_xml = xml[record.range()].to_owned();
        let range = title.range();
        record_xml.replace_range(range.start-record.range().start..range.end-record.range().start, &format!("<m:string>{}</m:string>", "A".repeat(81)));
        let replacement = match mode {
            "duplicate-id" => format!("<m:array>{record_xml}{record_xml}</m:array>"),
            "too-many" => format!("<m:array>{}</m:array>", record_xml.repeat(129)),
            "bad-hash" => {
                let mut record = record_xml.clone();
                let hash = document["parts"][0]["render_sha256"].as_str().unwrap();
                record = record.replace(hash, "invalid");
                format!("<m:array>{record}</m:array>")
            },
            "malformed-xml" => "<m:array><m:object>".into(),
            _ => format!("<m:array>{}</m:array>", record_xml.replacen("</m:object>", "<m:field name='unrecognized'><m:boolean>true</m:boolean></m:field></m:object>", 1)),
        };
        let mut changed = xml.to_owned(); changed.replace_range(array.range(), &replacement);
        let mut altered = Package::open(package.save().unwrap()).unwrap(); altered.replace_part(&path, changed.into_bytes()).unwrap();
        let bytes = altered.save().unwrap();
        assert!(execute_request(json!({"op":"open_presentation","id":"unsafe-provenance","base64":STANDARD.encode(bytes)})).is_err(), "unsafe metadata accepted: {mode}");
    }
}

#[test]
fn issue61_saved_icon_columns_follow_the_stored_part_metadata_rules() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let spec = catalog["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == "list-horizontal/icon-columns").unwrap()["example"].clone();
    let mut scene = deck(json!({}));
    scene["slides"][0]["elements"] = json!([]);
    let created = execute_request(json!({"op":"new_document","id":"legacy-columns","deck":scene})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":created,"expected_revision":0,"slide_id":"slide","id":"columns","spec":spec})).unwrap();
    let output = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let pristine = Package::open(STANDARD.decode(output["base64"].as_str().unwrap()).unwrap()).unwrap();
    let path = pristine.parts().keys().find(|path| path.starts_with("customXml/aislide-provenance") && path.ends_with(".xml")).unwrap().clone();
    let xml = pristine.text(&path).unwrap();
    let parsed = roxmltree::Document::parse(xml).unwrap();
    let items = parsed.descendants().find(|node| node.attribute("name") == Some("items")).unwrap();
    let first_item = items.descendants().find(|node| node.tag_name().name() == "object").unwrap();
    let range = first_item.range();
    let insert_at = range.start + xml[range.clone()].rfind("</").unwrap();
    let label = first_item.descendants().find(|node| node.attribute("name") == Some("label")).unwrap().children().find(|node| node.is_element()).unwrap().range();
    let with_field = |field: &str| { let mut changed = xml.to_owned(); changed.insert_str(insert_at, field); changed };
    let open = |changed: String| {
        let mut altered = Package::open(pristine.save().unwrap()).unwrap();
        altered.replace_part(&path, changed.into_bytes()).unwrap();
        execute_request(json!({"op":"open_presentation","id":"legacy-open","base64":STANDARD.encode(altered.save().unwrap())}))
    };
    let warnings = |opened: &Value| opened["warnings"].as_array().map(|list| list.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")).unwrap_or_default();

    // A legacy empty array is dropped and the part stays managed.
    let opened = open(with_field("<m:field name='detail_emphasis'><m:array/></m:field>")).unwrap();
    let document = &opened["document"];
    assert_eq!(document["parts"].as_array().unwrap().len(), 1);
    assert_eq!(document["parts"][0]["stale"], false);
    assert!(document["parts"][0]["spec"]["data"]["items"][0].get("detail_emphasis").is_none(), "legacy empty emphasis is dropped");
    assert!(!warnings(&opened).contains("PART_METADATA_UNMANAGED"), "{}", warnings(&opened));

    // A value outside the current limits quarantines only that part: the document opens and the native shapes stay.
    let mut too_long = xml.to_owned();
    too_long.replace_range(label, &format!("<m:string>{}</m:string>", "x".repeat(49)));
    let opened = open(too_long).unwrap();
    assert!(opened["document"]["parts"].as_array().is_none_or(|parts| parts.is_empty()));
    assert!(warnings(&opened).contains("PART_METADATA_UNMANAGED") && warnings(&opened).contains("icon column label exceeds 48"), "{}", warnings(&opened));

    // A value current creation rules reject quarantines only its part, as before: the legacy nonempty emphasis is one such value,
    // while an unknown field is unknown metadata structure and the file does not open.
    let unknown = open(with_field("<m:field name='unrecognized'><m:boolean>true</m:boolean></m:field>")).unwrap_err().to_string();
    assert!(unknown.contains("unrecognized"), "{unknown}");
    let opened = open(with_field("<m:field name='detail_emphasis'><m:array><m:string>phrase</m:string></m:array></m:field>")).unwrap();
    assert!(opened["document"]["parts"].as_array().is_none_or(|parts| parts.is_empty()));
    assert!(warnings(&opened).contains("PART_METADATA_UNMANAGED") && warnings(&opened).contains("icon columns do not draw detail_emphasis"), "{}", warnings(&opened));
}

#[test]
fn issue22_stale_copy_error_identifies_part_and_recovery() {
    assert!(execute_request(json!({"op":"authoring_capabilities"})).unwrap()["operations"].as_array().unwrap().contains(&json!("detach_part")));
    let document = issue22_stale_native_document();
    let error = execute_request(json!({"op":"edit_slides","document":document,"expected_revision":0,"operations":[{"op":"duplicate","slide_id":"slide","id":"copy"}]})).unwrap_err().to_string();
    for detail in ["slide_id=slide", "element_id=managed", "detach_part", "native shapes remain"] { assert!(error.contains(detail), "missing {detail}: {error}"); }
}

#[test]
fn issue22_detach_retains_figures_origin_and_undo_then_allows_duplicate() {
    let document = issue22_stale_native_document();
    let original = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let detached = execute_request(json!({"op":"detach_part","document":document,"expected_revision":0,"slide_id":"slide","id":"managed"})).unwrap();
    assert_eq!(detached["document"]["revision"], 1);
    assert!(detached["document"]["parts"].as_array().is_none_or(|parts|parts.is_empty()));
    for field in ["deck", "origin", "sources", "bindings", "references"] { assert_eq!(detached["document"][field], document[field], "changed {field}"); }
    let output = execute_request(json!({"op":"export_presentation","document":detached["document"]})).unwrap();
    let before = Package::open(STANDARD.decode(original["base64"].as_str().unwrap()).unwrap()).unwrap();
    let after = Package::open(STANDARD.decode(output["base64"].as_str().unwrap()).unwrap()).unwrap();
    for (path, bytes) in before.parts().iter().filter(|(path, _)| !path.starts_with("customXml/aislide-provenance")) { assert_eq!(after.part(path).unwrap(), bytes, "changed {path}"); }
    let restored = execute_request(json!({"op":"undo_transaction","document":detached["document"],"expected_revision":1,"receipt":detached["receipt"]})).unwrap();
    assert_eq!(restored["document"]["hash"], document["hash"]);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":restored["document"]})).unwrap()["base64"], original["base64"]);
    let copied = execute_request(json!({"op":"edit_slides","document":detached["document"],"expected_revision":1,"operations":[{"op":"duplicate","slide_id":"slide","id":"copy"}]})).unwrap();
    assert_eq!(copied["document"]["deck"]["slides"].as_array().unwrap().len(), 2);
    assert_eq!(copied["document"]["deck"]["slides"][1]["elements"], detached["document"]["deck"]["slides"][0]["elements"]);
    let saved = execute_request(json!({"op":"export_presentation","document":copied["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"detached-copy","base64":saved["base64"]})).unwrap();
    assert!(reopened["document"]["parts"].as_array().is_none_or(|parts|parts.is_empty()));
    for (revision, slide, id) in [(1, "slide", "managed"), (0, "slide", "missing"), (0, "missing", "managed")] {
        assert!(execute_request(json!({"op":"detach_part","document":document,"expected_revision":revision,"slide_id":slide,"id":id})).is_err());
    }
    assert_eq!(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"], original["base64"]);
}

#[test]
fn issue22_metadata_detach_preserves_labels_and_rejects_signed_or_protected_sources() {
    let document = issue22_stale_native_document();
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    for (kind, content_type, payload, blocked) in [
        ("label", "application/vnd.ms-office.classificationlabels+xml", "<labelList xmlns='http://schemas.microsoft.com/office/2020/mipLabelMetadata'/>", false),
        ("signature", "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml", "<ds:Signature xmlns:ds='http://www.w3.org/2000/09/xmldsig#'/>", true),
        ("edit-protection", "application/xml", "<p:modifyVerifier xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main'/>", true),
    ] {
        let mut parts = package.parts().clone();
        parts.insert("docProps/guard.xml".into(), payload.as_bytes().to_vec());
        let types = package.text("[Content_Types].xml").unwrap().replace("</Types>", &format!("<Override PartName='/docProps/guard.xml' ContentType='{content_type}'/></Types>"));
        parts.insert("[Content_Types].xml".into(), types.into_bytes());
        let bytes = Package::from_parts(parts).unwrap().save().unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"protected-detach","base64":STANDARD.encode(&bytes)})).unwrap();
        let result = execute_request(json!({"op":"detach_part","document":opened["document"],"expected_revision":0,"slide_id":"slide","id":"managed"}));
        if blocked {
            let error = match result { Ok(_) => panic!("protected detach accepted: {kind}"), Err(error) => error.to_string() };
            assert!(error.contains("metadata detach"), "{kind}: {error}");
            let raw = execute_request(json!({"op":"transaction","document":opened["document"],"transaction":{"expected_revision":0,"expected_hash":opened["document"]["hash"],"operations":[{"op":"remove","path":"/parts/0"}]}}));
            let write = raw.and_then(|changed|execute_request(json!({"op":"export_presentation","document":changed["document"]})));
            assert!(write.is_err(), "protected metadata can be rewritten via raw transaction: {kind}");
        } else {
            let changed = result.unwrap();
            let output = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
            let saved = Package::open(STANDARD.decode(output["base64"].as_str().unwrap()).unwrap()).unwrap();
            assert_eq!(saved.part("docProps/guard.xml").unwrap(), payload.as_bytes());
        }
        assert_eq!(STANDARD.decode(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"].as_str().unwrap()).unwrap(), bytes);
    }
}

fn matrix_spec(category: &str, variant: &str) -> Value {
    json!({"version":1,"preset":format!("{category}/{variant}"),"title":"Alternatives","subtitle":"Synthetic example","data":{"kind":"matrix","rows":["Speed","Control"],"columns":["Option A","Option B"],"cells":[["High","Medium"],["Shared","Dedicated"]]}})
}

fn managed_chart_with_theme_override() -> Value {
    let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
    let document = execute_request(json!({"op":"new_document","id":"chart-dependency","deck":scene})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"managed","spec":column_spec()})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    let mut entries = package.parts().clone();
    entries.insert("ppt/theme/managedOverride.xml".into(), br#"<a:themeOverride xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:fontScheme name="Synthetic override"><a:majorFont><a:latin typeface="Courier New"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Courier New"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme></a:themeOverride>"#.to_vec());
    let mut package = Package::from_parts(entries).unwrap();
    let types = package.text("[Content_Types].xml").unwrap().replace("</Types>", "<Override PartName=\"/ppt/theme/managedOverride.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.themeOverride+xml\"/></Types>");
    package.replace_part("[Content_Types].xml", types.into_bytes()).unwrap();
    let relationships = package.text("ppt/charts/_rels/chart1.xml.rels").unwrap().replace("</Relationships>", "<Relationship Id=\"rIdOverride\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/themeOverride\" Target=\"../theme/managedOverride.xml\"/></Relationships>");
    package.replace_part("ppt/charts/_rels/chart1.xml.rels", relationships.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let package = Package::open(bytes.clone()).unwrap();
    assert!(package.text("ppt/charts/_rels/chart1.xml.rels").unwrap().contains("themeOverride"));
    let reopened = execute_request(json!({"op":"open_presentation","id":"custom-managed","base64":STANDARD.encode(&bytes)})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["stale"], false);
    let unchanged = execute_request(json!({"op":"export_presentation","document":reopened["document"]})).unwrap();
    assert_eq!(STANDARD.decode(unchanged["base64"].as_str().unwrap()).unwrap(), bytes);
    reopened["document"].clone()
}

fn assert_managed_chart_dependency_rejected(batch: bool) {
    let document = managed_chart_with_theme_override();
    let snapshot = document.clone();
    let mut spec = column_spec(); spec["title"] = json!("Changed child identities");
    let operation = json!({"op":"update_part","slide_id":"slide","id":"managed","spec":spec});
    let request = if batch {
        json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[
            {"op":"set_slide_background","slide_id":"slide","color":"ABCDEF"}, operation
        ]})
    } else {
        json!({"op":"update_part","document":document,"expected_revision":0,"slide_id":"slide","id":"managed","spec":spec})
    };
    let result = execute_request(request);
    if let Ok(changed) = &result {
        let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
        let package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
        panic!("unsafe managed regeneration accepted (batch={batch}); new chart={}, old override retained but not attached to new chart={}",
            package.part("ppt/charts/chart2.xml").is_ok(),
            package.part("ppt/theme/managedOverride.xml").is_ok() && !package.text("ppt/charts/_rels/chart2.xml.rels").unwrap().contains("themeOverride"));
    }
    let error = result.unwrap_err().to_string();
    assert!(error.contains("Unsupported: custom native chart"), "{error}");
    assert_eq!(document, snapshot);
    let saved = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    assert_eq!(saved["base64"], document["origin"]["base64"]);
}

#[test]
fn managed_chart_dependency_individual_update_rejects_regeneration() {
    assert_managed_chart_dependency_rejected(false);
}

#[test]
fn managed_chart_dependency_batch_update_rejects_regeneration() {
    assert_managed_chart_dependency_rejected(true);
}

#[test]
fn managed_chart_dependency_safe_regeneration_preserves_sources_opaque_parts_and_undo() {
    let source = execute_request(json!({"op":"ingest","input":{"format":"csv","name":"synthetic.csv","base64":STANDARD.encode(b"Label,Value\nSelected,12\n")}})).unwrap();
    let marker = json!({"id":"source-marker","type":"text","x":10,"y":10,"width":120,"height":30,"text":"12","font_size":18,"color":"202426","bold":false});
    let binding = json!({"slide_id":"slide","element_id":"source-marker","field":"/text","source_id":source["id"],"source_sha256":source["sha256"],"locator":"record:2/column:2","raw_value":"12","value":"12","transform":"display_scalar","stale":false});
    let mut scene = deck(marker);
    let mut untouched = scene["slides"][0].clone(); untouched["id"] = json!("untouched"); untouched["elements"] = json!([]);
    scene["slides"].as_array_mut().unwrap().push(untouched);
    let document = execute_request(json!({"op":"new_document","id":"safe-chart","deck":scene,"sources":[source],"bindings":[binding]})).unwrap();
    let mut spec = column_spec(); spec["layout"] = json!({"x":40,"y":100,"width":576,"height":512});
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"managed","spec":spec})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let mut package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide2.xml").unwrap().replace("</p:sld>", "<p:extLst><p:ext uri=\"urn:test:chart-control\"><v:opaque xmlns:v=\"urn:test:chart-control\" value=\"keep\"/></p:ext></p:extLst></p:sld>");
    package.replace_part("ppt/slides/slide2.xml", xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let original_parts = Package::open(bytes.clone()).unwrap().parts().clone();
    let opened = execute_request(json!({"op":"open_presentation","id":"safe-reopened","base64":STANDARD.encode(&bytes)})).unwrap();
    let before = &opened["document"];
    assert_eq!(before["parts"][0]["stale"], false);
    for batch in [false, true] {
        let noop = if batch {
            json!({"op":"apply_operations","document":before,"expected_revision":0,"expected_hash":before["hash"],"operations":[{"op":"update_part","slide_id":"slide","id":"managed","spec":spec}]})
        } else { json!({"op":"update_part","document":before,"expected_revision":0,"slide_id":"slide","id":"managed","spec":spec}) };
        let noop = execute_request(noop).unwrap();
        assert_eq!(noop["document"], *before);
        assert!(noop["receipt"].is_null());
        assert_eq!(execute_request(json!({"op":"export_presentation","document":noop["document"]})).unwrap()["base64"], STANDARD.encode(&bytes));
    }
    let moved = execute_request(json!({"op":"apply_operations","document":before,"expected_revision":0,"expected_hash":before["hash"],"operations":[
        {"op":"set_frame","slide_id":"slide","id":"managed","frame":{"x":90,"y":120,"width":576,"height":512}}
    ]})).unwrap();
    let mut first = spec.clone(); first["data"]["series"][0]["values"][0] = json!(44);
    let mut second = first.clone(); second["title"] = json!("Second regeneration");
    second["layout"]["x"] = json!(90); second["layout"]["y"] = json!(120);
    let updated = execute_request(json!({"op":"apply_operations","document":moved["document"],"expected_revision":1,"expected_hash":moved["document"]["hash"],"operations":[
        {"op":"update_part","slide_id":"slide","id":"managed","spec":first},
        {"op":"update_part","slide_id":"slide","id":"managed","spec":second}
    ]})).unwrap();
    for field in ["sources", "bindings", "origin"] { assert_eq!(updated["document"][field], before[field], "{field}"); }
    assert_eq!(updated["document"]["deck"]["slides"][0]["elements"][0], before["deck"]["slides"][0]["elements"][0]);
    assert_eq!(updated["document"]["parts"][0]["spec"]["layout"]["x"], 90.0);
    assert_eq!(updated["document"]["parts"][0]["spec"]["layout"]["y"], 120.0);
    assert_eq!(updated["document"]["parts"][0]["stale"], false);
    let saved = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let output = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    for (path, content) in &original_parts {
        if ["ppt/slides/slide1.xml", "ppt/slides/_rels/slide1.xml.rels", "[Content_Types].xml"].contains(&path.as_str()) || path.starts_with("customXml/") { continue; }
        if ["ppt/charts/", "ppt/embeddings/"].iter().any(|folder| path.starts_with(folder)) { assert!(output.part(path).is_err(), "the old numbers are gone: {path}"); continue; }
        assert_eq!(output.part(path).unwrap(), content, "untouched native part {path}");
    }
    let reopened = execute_request(json!({"op":"open_presentation","id":"safe-updated","base64":saved["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["stale"], false);
    assert_eq!(reopened["document"]["parts"][0]["spec"], updated["document"]["parts"][0]["spec"]);
    for field in ["sources", "bindings"] { assert_eq!(reopened["document"][field], before[field], "reopened {field}"); }
    let undo_update = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":2,"receipt":updated["receipt"]})).unwrap();
    let undo_move = execute_request(json!({"op":"undo_transaction","document":undo_update["document"],"expected_revision":3,"receipt":moved["receipt"]})).unwrap();
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undo_move["document"]})).unwrap()["base64"], STANDARD.encode(bytes));
}

fn assert_managed_part_master_theme(batch: bool, update: bool) {
    use aislide_core::{design::{Design, Master, SlideLayout}, parts::{PartSpec, create_with_theme}};
    let mut design = Design::default();
    design.theme.fonts.minor = "Arial".into();
    let mut master_theme = design.theme.clone();
    master_theme.fonts.major = "Courier New".into();
    master_theme.fonts.minor = "Courier New".into();
    design.masters.push(Master { id: "second".into(), name: "Second".into(), background: "@lt1".into(), elements: vec![], theme: Some(master_theme.clone()) });
    design.layouts.push(SlideLayout { id: "second-layout".into(), name: "Second".into(), master_id: "second".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![] });
    for bounded in [false, true] {
        let mut spec = column_spec();
        spec["title"] = json!("i".repeat(if bounded { 40 } else { 80 }));
        if bounded { spec["layout"] = json!({"x":40,"y":100,"width":576,"height":512}); }
        let parsed: PartSpec = serde_json::from_value(spec.clone()).unwrap();
        let expected = serde_json::to_value(create_with_theme("fitted", &parsed, &master_theme).unwrap()).unwrap();
        let default = serde_json::to_value(create_with_theme("fitted", &parsed, &design.theme).unwrap()).unwrap();
        assert_ne!(expected, default, "font fixture must discriminate the effective theme (bounded={bounded})");
        let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
        scene["design"] = serde_json::to_value(&design).unwrap();
        for (layout, expected) in [(json!("second-layout"), &expected), (json!("blank"), &default), (Value::Null, &default)] {
            scene["slides"][0]["layout_id"] = layout;
            let mut document = execute_request(json!({"op":"new_document","id":"master-fit","deck":scene})).unwrap();
            if update {
                let mut seed = spec.clone(); seed["title"] = json!("Seed");
                document = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"fitted","spec":seed})).unwrap()["document"].clone();
            }
            let request = if batch {
                json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
                    {"op":if update {"update_part"} else {"add_part"},"slide_id":"slide","id":"fitted","spec":spec}
                ]})
            } else {
                json!({"op":if update {"update_part"} else {"insert_part"},"document":document,"expected_revision":document["revision"],"slide_id":"slide","id":"fitted","spec":spec})
            };
            let changed = execute_request(request).unwrap();
            assert_eq!(&changed["document"]["deck"]["slides"][0]["elements"][0], expected, "effective master fitting: batch={batch}, update={update}, bounded={bounded}");
            assert_eq!(changed["document"]["parts"][0]["stale"], false);
        }
    }
}

#[test]
fn managed_part_master_theme_individual_insert_matches_factory() {
    assert_managed_part_master_theme(false, false);
}

#[test]
fn managed_part_master_theme_individual_update_matches_factory() {
    assert_managed_part_master_theme(false, true);
}

#[test]
fn managed_part_master_theme_batch_insert_matches_factory() {
    assert_managed_part_master_theme(true, false);
}

#[test]
fn managed_part_master_theme_batch_update_matches_factory() {
    assert_managed_part_master_theme(true, true);
}

#[test]
fn matrix_corner_label_empty_preserves_legacy_serialization_ids_and_native_bytes() {
    use sha2::{Digest, Sha256};
    let mut failures = Vec::new();
    for category in ["matrix", "contrast"] {
        for variant in ["balanced", "focus", "labeled"] {
            let legacy = matrix_spec(category, variant);
            let parsed: aislide_core::parts::PartSpec = serde_json::from_value(legacy.clone()).unwrap();
            assert_eq!(serde_json::to_value(parsed).unwrap(), legacy);
            // The table has another look by now, and the words of the others another place. A part that was made with this one keeps it.
            let look = json!({"surface":"edge_line"});
            let original = execute_request(json!({"op":"create_part","id":"legacy-matrix","spec":legacy,"look":look})).unwrap();
            let identity = format!("{:x}", Sha256::digest(serde_json::to_vec(&legacy).unwrap()));
            assert_eq!(original["children"][0]["id"], format!("legacy-matrix-{}-0", &identity[..10]));
            let saved = execute_request(json!({"op":"export","deck":deck(original.clone())})).unwrap();
            let legacy_sha256 = match (category, variant) {
                ("matrix", "balanced") => "1ce0105f25b9172ed9eae62901629b459791472d885b2c63f6fa9c56ff8a192e",
                ("matrix", "focus") => "33d436a1630ab3300ccecb68607103874a2be1ee62ba78224043d90c7f7895c9",
                ("matrix", "labeled") => "09a8f1abdfcda61145cf89277ceff7ce574bc45cb564846ebecbd6618078088b",
                ("contrast", "balanced") => "15f83d9e73f8b74685b201fb92214c4ea4063b45ca90c05b5303be432cc514f2",
                ("contrast", "focus") => "fdfdf30005ef7fe12f3702b17677aabfc44c4588b078ed9dac4ceba2c1fa136f",
                ("contrast", "labeled") => "70fd7d6b82470808e35ca9de7b941eaf08c3f8d82742ddad96871c2c30b8b7db",
                _ => unreachable!(),
            };
            assert_eq!(digest_without_master(&saved), legacy_sha256, "{category}/{variant}");
            let mut explicit = legacy.clone(); explicit["data"]["corner_label"] = json!("");
            let parsed = match serde_json::from_value::<aislide_core::parts::PartSpec>(explicit.clone()) {
                Ok(parsed) => parsed,
                Err(error) => { failures.push(format!("{category}/{variant}: {error}")); continue; }
            };
            assert_eq!(serde_json::to_value(parsed).unwrap(), legacy);
            let blank = execute_request(json!({"op":"create_part","id":"legacy-matrix","spec":explicit,"look":look})).unwrap();
            assert_eq!(blank, original);
            assert_eq!(execute_request(json!({"op":"export","deck":deck(blank)})).unwrap()["base64"], saved["base64"]);
            let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
            let document = execute_request(json!({"op":"new_document","id":"legacy-matrix","deck":scene})).unwrap();
            let omitted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"legacy-matrix","spec":legacy})).unwrap();
            let explicit = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"legacy-matrix","spec":explicit})).unwrap();
            assert_eq!(omitted, explicit);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn matrix_corner_labels_are_editable_native_headers_without_overlap() {
    for category in ["matrix", "contrast"] {
        for variant in ["balanced", "focus", "labeled"] {
            let mut spec = matrix_spec(category, variant);
            let blank = execute_request(json!({"op":"create_part","id":"heading","spec":spec})).unwrap();
            for label in ["Criterion", "\u{89b3}\u{70b9}"] {
                spec["data"]["corner_label"] = json!(label);
                let element = execute_request(json!({"op":"create_part","id":"heading","spec":spec})).unwrap();
                let children = element["children"].as_array().unwrap();
                if variant == "labeled" {
                    assert_eq!(children.len(), blank["children"].as_array().unwrap().len());
                    let table = children.iter().find(|child| child["type"] == "table").unwrap();
                    assert_eq!(table["rows"], json!([[label,"Option A","Option B"],["Speed","High","Medium"],["Control","Shared","Dedicated"]]));
                } else {
                    assert_eq!(children.len(), blank["children"].as_array().unwrap().len() + 1);
                    let heading = children.iter().find(|child| child["type"] == "text" && child["text"] == label).unwrap();
                    for (field, expected) in [("x",24.0),("y",90.0),("width",180.0),("height",52.0)] { assert_eq!(heading[field], expected, "{field}"); }
                    assert_eq!(heading["bold"], true);
                    assert_eq!(heading["format"]["alignment"], "left");
                    for other in children.iter().filter(|child| child["id"] != heading["id"]) {
                        let left = other["x"].as_f64().unwrap(); let top = other["y"].as_f64().unwrap();
                        let right = left + other["width"].as_f64().unwrap(); let bottom = top + other["height"].as_f64().unwrap();
                        assert!(!(left < 204.0 && right > 24.0 && top < 142.0 && bottom > 90.0), "{category}/{variant}: {} overlaps corner", other["id"]);
                    }
                }
                let measured = execute_request(json!({"op":"measure_layout","deck":deck(element.clone())})).unwrap();
                assert!(measured["issues"].as_array().unwrap().iter().all(|issue| issue["severity"] != "error"), "{}", measured["issues"]);
                let exported = execute_request(json!({"op":"export","deck":deck(element)})).unwrap();
                let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
                assert!(package.text("ppt/slides/slide1.xml").unwrap().contains(&format!("<a:t>{label}</a:t>")));
                assert!(!package.parts().keys().any(|path| path.starts_with("ppt/media/")));
            }
        }
    }
}

#[test]
fn matrix_corner_label_is_a_bounded_xml_safe_string() {
    for category in ["matrix", "contrast"] {
        for variant in ["balanced", "focus", "labeled"] {
            let mut spec = matrix_spec(category, variant);
            for label in ["i".repeat(48), "\u{e9}".repeat(48), "A <&> B".into()] {
                spec["data"]["corner_label"] = json!(label);
                execute_request(json!({"op":"create_part","id":"valid-corner","spec":spec})).unwrap();
            }
            for label in ["i".repeat(49), "\u{89b3}".repeat(49)] {
                spec["data"]["corner_label"] = json!(label);
                let error = execute_request(json!({"op":"create_part","id":"long-corner","spec":spec})).unwrap_err();
                assert!(error.to_string().contains("text exceeds 48 characters"), "{error}");
            }
            for label in [json!("bad\u{0}text"), json!("bad\u{8}text"), json!("bad\u{fffe}text"), Value::Null, json!(42), json!({})] {
                spec["data"]["corner_label"] = label;
                assert!(execute_request(json!({"op":"create_part","id":"invalid-corner","spec":spec})).is_err(), "{spec}");
            }
        }
    }
    let mut invalid = column_spec(); invalid["data"]["corner_label"] = json!("Criterion");
    assert!(execute_request(json!({"op":"create_part","id":"wrong-kind","spec":invalid})).is_err());
}

#[test]
fn matrix_corner_labels_survive_bounded_native_update_reopen_and_undo() {
    for category in ["matrix", "contrast"] {
        for variant in ["balanced", "focus", "labeled"] {
            let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
            let document = execute_request(json!({"op":"new_document","id":"corner-state","deck":scene})).unwrap();
            let mut spec = matrix_spec(category, variant);
            spec["layout"] = json!({"x":40.0,"y":100.0,"width":1152.0,"height":424.0,"show_title":false});
            spec["data"]["corner_label"] = json!("Criterion");
            let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"corner","spec":spec})).unwrap();
            let factory = execute_request(json!({"op":"create_part","id":"corner","spec":spec})).unwrap();
            assert_eq!(inserted["document"]["deck"]["slides"][0]["elements"][0], factory);
            let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
            let reopened = execute_request(json!({"op":"open_presentation","id":"corner-native","base64":saved["base64"]})).unwrap();
            assert_eq!(reopened["document"]["parts"][0]["spec"], inserted["document"]["parts"][0]["spec"]);
            assert_eq!(reopened["document"]["parts"][0]["stale"], false);
            assert_eq!(execute_request(json!({"op":"export_presentation","document":reopened["document"]})).unwrap()["base64"], saved["base64"]);
            spec["data"]["corner_label"] = json!("\u{89b3}\u{70b9}");
            let updated = execute_request(json!({"op":"update_part","document":reopened["document"],"expected_revision":0,"slide_id":"slide","id":"corner","spec":spec})).unwrap();
            assert_eq!(updated["document"]["parts"][0]["spec"], spec);
            assert_eq!(updated["document"]["parts"][0]["stale"], false);
            let updated_saved = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
            let updated_opened = execute_request(json!({"op":"open_presentation","id":"corner-updated","base64":updated_saved["base64"]})).unwrap();
            assert_eq!(updated_opened["document"]["parts"][0]["spec"], spec);
            assert_eq!(updated_opened["document"]["parts"][0]["stale"], false);
            let package = Package::open(STANDARD.decode(updated_saved["base64"].as_str().unwrap()).unwrap()).unwrap();
            assert!(package.text("ppt/slides/slide1.xml").unwrap().contains("<a:t>\u{89b3}\u{70b9}</a:t>"));
            let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":1,"receipt":updated["receipt"]})).unwrap();
            for field in ["deck", "parts"] { assert_eq!(undone["document"][field], reopened["document"][field], "{field}"); }
            assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], saved["base64"]);
            spec["data"]["corner_label"] = json!("");
            let cleared = execute_request(json!({"op":"update_part","document":updated_opened["document"],"expected_revision":0,"slide_id":"slide","id":"corner","spec":spec})).unwrap();
            assert!(cleared["document"]["parts"][0]["spec"]["data"].get("corner_label").is_none());
            assert_eq!(cleared["document"]["parts"][0]["stale"], false);
            let factory = execute_request(json!({"op":"create_part","id":"corner","spec":spec})).unwrap();
            assert_eq!(cleared["document"]["deck"]["slides"][0]["elements"][0], factory);
            let restored = execute_request(json!({"op":"undo_transaction","document":inserted["document"],"expected_revision":1,"receipt":inserted["receipt"]})).unwrap();
            for field in ["deck", "parts"] { assert_eq!(restored["document"][field], document[field], "{field}"); }
        }
    }
}

#[test]
fn absent_part_layout_preserves_legacy_serialization_and_native_bytes() {
    let legacy = column_spec();
    let spec: aislide_core::parts::PartSpec = serde_json::from_value(legacy.clone()).unwrap();
    #[derive(serde::Serialize)]
    struct LegacyPartSpec<'a> {
        version: u32, preset: &'a str, title: &'a str, subtitle: &'a str, data: &'a aislide_core::parts::PartData,
    }
    let old = LegacyPartSpec { version: spec.version, preset: &spec.preset, title: &spec.title, subtitle: &spec.subtitle, data: &spec.data };
    assert_eq!(serde_json::to_vec(&spec).unwrap(), serde_json::to_vec(&old).unwrap());
    let mut explicit = legacy.clone();
    explicit["layout"] = Value::Null;
    let first = execute_request(json!({"op":"create_part","id":"legacy","spec":legacy})).unwrap();
    let second = execute_request(json!({"op":"create_part","id":"legacy","spec":explicit})).unwrap();
    assert_eq!(first, second);
    use sha2::{Digest, Sha256};
    let identity = format!("{:x}", Sha256::digest(serde_json::to_vec(&legacy).unwrap()));
    assert_eq!(first["children"][0]["id"], format!("legacy-{}-0", &identity[..10]));
    let first = execute_request(json!({"op":"export","deck":deck(first)})).unwrap();
    let second = execute_request(json!({"op":"export","deck":deck(second)})).unwrap();
    assert_eq!(first["base64"], second["base64"]);
}

#[test]
fn bounded_part_layout_removes_only_headers_and_preserves_body_font_sizes() {
    let mut spec = column_spec();
    spec["preset"] = json!("pie-chart/focus");
    let legacy = execute_request(json!({"op":"create_part","id":"frame","spec":spec})).unwrap();
    spec["layout"] = json!({"x":24,"y":36,"width":1152,"height":424,"show_title":false});
    let bounded = execute_request(json!({"op":"create_part","id":"frame","spec":spec})).unwrap();
    for (field, expected) in [("x",24.0),("y",36.0),("width",1152.0),("height",424.0),("view_width",1152.0),("view_height",424.0)] {
        assert_eq!(bounded[field].as_f64().unwrap(), expected, "{field}");
    }
    let original = legacy["children"].as_array().unwrap();
    let children = bounded["children"].as_array().unwrap();
    assert_eq!(children.len(), original.len() - 2);
    for (before, after) in original[2..].iter().zip(children) {
        assert_eq!(after["type"], before["type"]);
        assert_eq!(after["x"], before["x"]);
        assert_eq!(after["y"].as_f64().unwrap(), before["y"].as_f64().unwrap() - 88.0);
        assert_eq!(after["width"], before["width"]);
        assert_eq!(after["height"], before["height"]);
        assert_eq!(after["font_size"], before["font_size"]);
        assert_ne!(after["id"], before["id"]);
    }
}

#[test]
fn parts_create_deterministic_native_column_charts_from_metadata() {
    let request = json!({"op":"create_part","id":"part-probe","spec":column_spec()});
    let first = execute_request(request.clone()).unwrap();
    assert_eq!(first, execute_request(request).unwrap());
    assert_eq!(first["type"], "group");
    let chart = first["children"].as_array().unwrap().iter().find(|element| element["type"] == "chart").unwrap();
    assert_eq!(chart["kind"], "column");
    assert_eq!(chart["series"][0]["values"], json!([12.0,24.0,18.0]));
    let exported = execute_request(json!({"op":"export","deck":deck(first)})).unwrap();
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert!(package.text("ppt/charts/chart1.xml").unwrap().contains("<c:barChart"));
    assert!(package.part("ppt/embeddings/chart1.xlsx").is_ok());
    assert!(!package.parts().keys().any(|path| path.starts_with("ppt/media/")));
}

#[test]
fn bounded_part_geometry_scales_without_blindly_scaling_text_or_strokes() {
    let mut spec = json!({"version":1,"preset":"gantt-chart/balanced","title":"Synthetic schedule","data":{"kind":"timeline","periods":["First","Next"],"tasks":[{"label":"Draft","start":0,"end":1,"progress":0.5},{"label":"Review","start":1,"end":2,"progress":0.0}]}});
    let original = execute_request(json!({"op":"create_part","id":"scaled","spec":spec})).unwrap();
    spec["layout"] = json!({"x":0,"y":0,"width":576,"height":512});
    let parsed: aislide_core::parts::PartSpec = serde_json::from_value(spec.clone()).unwrap();
    assert!(parsed.layout.as_ref().unwrap().show_title);
    let scaled = execute_request(json!({"op":"create_part","id":"scaled","spec":spec})).unwrap();
    assert_eq!(scaled["view_width"], 576.0);
    for (before, after) in original["children"].as_array().unwrap().iter().zip(scaled["children"].as_array().unwrap()) {
        assert_eq!(after["x"].as_f64().unwrap(), before["x"].as_f64().unwrap() / 2.0);
        assert_eq!(after["width"].as_f64().unwrap(), before["width"].as_f64().unwrap() / 2.0);
        for field in ["y", "height", "font_size", "stroke_width", "format"] { assert_eq!(after[field], before[field], "{field}"); }
    }
    spec["layout"] = json!({"x":2000,"y":2000,"width":1152,"height":512});
    let large = execute_request(json!({"op":"create_part","id":"large","spec":spec})).unwrap();
    assert_eq!(large["x"], 2000.0);
    assert!(execute_request(json!({"op":"validate","deck":deck(large)})).is_err());
    spec["layout"] = json!({"x":0,"y":0,"width":4096,"height":4096});
    assert!(execute_request(json!({"op":"create_part","id":"maximum","spec":spec})).is_ok());
}

#[test]
fn a_chart_part_is_laid_out_for_its_frame_and_not_squeezed_into_it() {
    let mut spec = column_spec();
    spec["preset"] = json!("pie-chart/focus");
    let of = |part: &Value, kind: &str| -> Vec<Value> { part["children"].as_array().unwrap().iter().filter(|child| child["type"] == kind).cloned().collect() };
    let original = execute_request(json!({"op":"create_part","id":"ring","spec":spec})).unwrap();
    spec["layout"] = json!({"x":0,"y":0,"width":576,"height":512});
    let narrow = execute_request(json!({"op":"create_part","id":"ring","spec":spec})).unwrap();
    assert_eq!(narrow["view_width"], 576.0);
    let (before, after) = (of(&original, "chart").remove(0), of(&narrow, "chart").remove(0));
    assert_eq!(before["options"]["style"]["highlight"], after["options"]["style"]["highlight"]);
    assert!(after["width"].as_f64().unwrap() > before["width"].as_f64().unwrap() / 2.0 + 40.0, "half the width of the part leaves the pie more than half of its own: {before} {after}");
    assert!(after["options"]["style"]["text_size"].as_f64().unwrap() >= 12.0, "{after}");
    let texts: Vec<_> = of(&narrow, "text"); let (left, right) = (after["x"].as_f64().unwrap(), after["x"].as_f64().unwrap() + after["width"].as_f64().unwrap());
    assert!(left >= -0.5 && right <= 576.5, "{left} {right}");
    for text in texts { let end = text["x"].as_f64().unwrap() + text["width"].as_f64().unwrap(); assert!(text["x"].as_f64().unwrap() >= -0.5 && end <= 576.5 && text["font_size"].as_f64().unwrap() >= 12.0, "{text}"); }
}

#[test]
fn a_chart_part_fits_the_cards_and_columns_of_a_slide_and_scales_evenly() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    // Japanese names break differently. Native text is refused without a font that has its glyphs, so they are drawn only where one is installed.
    let mut words = vec![["North America", "Europe", "Asia Pacific", "Other regions"]]; let japanese = ["首都圏", "関西", "中部", "九州・沖縄"];
    let mut probe = catalog["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "pie-chart/balanced").unwrap()["example"].clone(); probe["data"]["categories"] = json!(japanese);
    match execute_request(json!({"op":"create_part","id":"probe","spec":probe})) { Ok(_) => words.push(japanese), Err(error) => assert!(error.to_string().contains("unavailable glyphs"), "{error}") }
    let mut drawn = 0;
    for preset in catalog["presets"].as_array().unwrap() {
        let id = preset["id"].as_str().unwrap(); let kind = &preset["example"]["data"]["kind"];
        if kind != "chart" && kind != "waterfall" { continue; }
        for (words, frame, fit) in [([400.0, 300.0], "stretch"), ([480.0, 360.0], "stretch"), ([360.0, 500.0], "stretch"), ([580.0, 400.0], "stretch"), ([800.0, 400.0], "contain"), ([600.0, 320.0], "contain")].iter().flat_map(|(frame, fit)| words.iter().map(move |words| (words, frame, fit))) {
            let mut spec = preset["example"].clone();
            if kind == "chart" && spec["data"]["categories"].as_array().unwrap().len() == 4 && !id.starts_with("scatter") { spec["data"]["categories"] = json!(words); }
            spec["layout"] = json!({"x": 40.0, "y": 120.0, "width": frame[0], "height": frame[1], "show_title": true, "fit": fit});
            let part = execute_request(json!({"op":"create_part","id":"small","spec":spec})).unwrap_or_else(|error| panic!("{id} {frame:?} {fit}: {error}"));
            for child in part["children"].as_array().unwrap() {
                let of = |name: &str| child[name].as_f64().unwrap();
                assert!(of("x") >= 0.0 && of("y") >= 0.0 && of("x") + of("width") <= frame[0] + 0.1 && of("y") + of("height") <= frame[1] + 0.1, "{id} {frame:?} {fit}: {child}");
                if child["type"] == "text" { assert!(of("font_size") >= 12.0, "{id} {frame:?} {fit}: {child}"); }
                if child["type"] == "chart" { assert!(of("width") >= 90.0 && of("height") >= 60.0 && child["options"]["style"]["text_size"].as_f64().unwrap() >= 12.0, "{id} {frame:?} {fit}: {child}"); }
            }
            drawn += 1;
        }
    }
    assert!(drawn >= 150 * words.len(), "{drawn}");
    let mut spec = preset_with_rows(&catalog, 24); spec["layout"] = json!({"x": 0.0, "y": 0.0, "width": 360.0, "height": 240.0, "show_title": true});
    let error = execute_request(json!({"op":"create_part","id":"small","spec":spec})).unwrap_err().to_string();
    assert!(error.contains("do not fit the part frame") && error.contains("enlarge the frame"), "{error}");
}

#[test]
fn the_heading_of_a_table_beside_a_chart_breaks_before_its_unit() {
    let texts = |name: &str, layout: Option<Value>| -> Vec<String> {
        let mut spec = json!({"version":1,"preset":"vertical-bar-graph/labeled","title":"Synthetic","data":{"kind":"chart","categories":["A","B"],"series":[{"name":name,"values":[12, 9]},{"name":"Plan","values":[10, 11]}],"x_axis":"Group","y_axis":"Units"}});
        if let Some(layout) = layout { spec["layout"] = layout; }
        let part = execute_request(json!({"op":"create_part","id":"part","spec":spec})).unwrap();
        part["children"].as_array().unwrap().iter().filter_map(|child| child["text"].as_str().map(str::to_owned)).collect()
    };
    let card = || Some(json!({"x":0.0,"y":0.0,"width":480.0,"height":360.0,"show_title":true}));
    for layout in [None, card()] { let found = texts("Orders (USD million)", layout); assert!(found.iter().any(|text| text == "Orders\n(USD million)"), "{found:?}"); }
    for (name, layout) in [("Orders (t)", None), ("Net", card()), ("(t)", None)] { let found = texts(name, layout); assert!(found.iter().any(|text| text == name), "{name}: {found:?}"); }
}

#[test]
fn a_long_table_beside_a_chart_leaves_the_chart_room() {
    let part = |rows: usize, series: usize, unit: &str| execute_request(json!({"op":"create_part","id":"part","spec":{"version":1,"preset":"vertical-bar-graph/labeled","title":"Synthetic","data":{"kind":"chart","categories":(0..rows).map(|row| format!("Category name {row}")).collect::<Vec<_>>(),"series":(0..series).map(|line| json!({"name":format!("Series {line}{unit}"),"values":(0..rows).map(|row| 1234 + row * 37 + line).collect::<Vec<_>>()})).collect::<Vec<_>>(),"x_axis":"Group","y_axis":"Units"}}}));
    for (rows, series, unit) in [(6, 4, " (USD million)"), (12, 4, " (USD million)"), (16, 4, " (USD million)"), (20, 4, " (USD million)"), (24, 4, " (t)")] {
        let part = part(rows, series, unit).unwrap_or_else(|error| panic!("{rows} rows, {series} series: {error}")); let children = part["children"].as_array().unwrap();
        let chart = children.iter().find(|child| child["type"] == "chart").unwrap();
        assert!(chart["width"].as_f64().unwrap() >= 384.0, "{rows} rows, {series} series: {chart}");
        assert!(children.iter().filter(|child| child["type"] == "text").all(|text| text["font_size"].as_f64().unwrap() >= 12.0), "{rows} rows, {series} series: {part}");
    }
    let error = part(32, 4, " (USD million)").unwrap_err().to_string();
    assert!(error.contains("the chart and its table do not fit"), "{error}");
}

/// The part with a table beside its chart, with so many rows.
fn preset_with_rows(catalog: &Value, rows: usize) -> Value {
    let mut spec = catalog["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "vertical-bar-graph/labeled").unwrap()["example"].clone();
    spec["data"]["categories"] = (0..rows).map(|row| format!("Item {row}")).collect(); spec["data"]["series"] = json!([{"name":"Units","values":(0..rows).map(|row| row as f64 + 1.0).collect::<Vec<_>>()}]);
    spec
}

#[test]
fn the_figure_beside_a_chart_has_the_color_of_the_mark_it_speaks_of() {
    let part = |preset: &str, data: Value| execute_request(json!({"op":"create_part","id":"part","spec":{"version":1,"preset":preset,"title":"Synthetic","data":data}})).unwrap();
    // The label on the bar can have the same words; the figure is the large one.
    let color = |part: &Value, figure: &str| part["children"].as_array().unwrap().iter().find(|child| child["text"] == figure && child["font_size"].as_f64() > Some(30.0)).unwrap_or_else(|| panic!("{figure}: {part}"))["color"].clone();
    let shares = |values: Value| json!({"kind":"chart","categories":["A","B","C","D"],"series":[{"name":"Share","values":values}],"x_axis":"Group","y_axis":"Units"});
    assert_eq!(color(&part("pie-chart/focus", shares(json!([60, 20, 10, 10]))), "60%"), "@accent1");
    assert_eq!(color(&part("pie-chart/focus", shares(json!([20, 60, 10, 10]))), "60%"), "@accent2", "the first accent is the color of another slice");
    assert_eq!(color(&part("pie-chart/focus", shares(json!([20, 10, 10, 60]))), "60%"), "@dk1", "the fourth accent of this theme is too pale for text on the page");
    let steps = json!({"kind":"waterfall","unit":"Units","steps":[{"label":"Start","value":80,"total":true},{"label":"More","value":25},{"label":"End","value":105,"total":true}]});
    assert_eq!(color(&part("water-fall/focus", steps), "105"), "@dk1", "a total is drawn in ink");
}

#[test]
fn a_share_in_a_part_never_reads_zero_for_a_value_that_is_not() {
    let texts = |preset: &str, data: Value| -> Vec<String> {
        let part = execute_request(json!({"op":"create_part","id":"part","spec":{"version":1,"preset":preset,"title":"Synthetic","data":data}})).unwrap();
        part["children"].as_array().unwrap().iter().filter_map(|child| child["text"].as_str().map(str::to_owned)).collect()
    };
    let chart = |categories: [&str; 4], values: Value| json!({"kind":"chart","categories":categories,"series":[{"name":"Share","values":values}],"x_axis":"Group","y_axis":"Units"});
    let steps = json!({"kind":"waterfall","unit":"Units","steps":[{"label":"Start","value":100_000,"total":true},{"label":"More","value":3},{"label":"End","value":100_003,"total":true}]});
    for (preset, data, wanted) in [
        ("pie-chart/labeled", chart(["A", "B", "C", "D"], json!([900, 95, 4, 1])), &["90.0%", "9.5%", "0.4%", "0.1%", "100.0%"][..]),
        ("pie-chart/labeled", chart(["A", "B", "C", "D"], json!([90_000, 8_999.5, 1_000, 0.5])), &["90%", "9%", "1%", "<0.01%", "100%"]),
        ("pie-chart/labeled", chart(["A", "B", "C", "D"], json!([50, 30, 20, 0])), &["50%", "30%", "20%", "0%", "100%"]),
        ("pie-chart/focus", chart(["A", "B", "C", "D"], json!([900, 95, 4, 1])), &["90.0%"]),
        ("scatter/focus", chart(["1", "2", "3", "4"], json!([10, 11, 10.1, 10.2])), &["R² = 0.007"]),
        ("water-fall/focus", steps, &["+3 (<0.01%)"]),
    ] {
        let found = texts(preset, data.clone());
        for text in wanted { assert!(found.iter().any(|found| found == text), "{preset} {data}: {text} in {found:?}"); }
    }
}

#[test]
fn bounded_part_layout_rejects_invalid_frames_and_nonfinite_geometry() {
    for layout in [
        json!({"x":-1,"y":0,"width":1152,"height":512}),
        json!({"x":0,"y":-1,"width":1152,"height":512}),
        json!({"x":0,"y":0,"width":0,"height":512}),
        json!({"x":0,"y":0,"width":1152,"height":0}),
        json!({"x":0,"y":0,"width":4097,"height":512}),
        json!({"x":3000,"y":0,"width":1152,"height":512}),
        json!({"x":0,"y":4000,"width":1152,"height":512}),
        json!({"x":0,"y":0,"width":1152,"height":512,"clip":true}),
        json!({"x":0,"y":0,"width":20,"height":20}),
    ] {
        let mut spec = column_spec(); spec["layout"] = layout;
        assert!(execute_request(json!({"op":"create_part","id":"invalid","spec":spec})).is_err(), "{spec}");
    }
    let mut spec = column_spec();
    spec["layout"] = json!({"x":0,"y":0,"width":1152,"height":424,"show_title":false});
    execute_request(json!({"op":"create_part","id":"titleless","spec":spec})).unwrap();
    let mut parsed: aislide_core::parts::PartSpec = serde_json::from_value(spec).unwrap();
    for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        parsed.layout.as_mut().unwrap().width = invalid;
        assert!(aislide_core::parts::create("nonfinite", &parsed).is_err());
    }
}

#[test]
fn bounded_custom_graph_layout_handles_both_original_title_modes() {
    let mut graph = json!({"version":1,"title":"Services","subtitle":"Synthetic","nodes":[
        {"id":"api","label":"API","detail":"Receives requests","font_size":24,"detail_font_size":16,"text_align":"left","heading_bold":false,"x":40,"y":120,"width":320,"height":160},
        {"id":"data","label":"Data","x":600,"y":120,"width":320,"height":160}
    ],"edges":[{"id":"call","source":"api","target":"data"}],"groups":[]});
    let mut spec = json!({"version":1,"preset":"diagram/custom","title":"Services","subtitle":"Synthetic","data":{"kind":"diagram","graph":graph},"layout":{"x":10,"y":20,"width":1152,"height":424,"show_title":false}});
    let element = execute_request(json!({"op":"create_part","id":"graph-frame","spec":spec})).unwrap();
    let children = element["children"].as_array().unwrap();
    assert!(!children.iter().any(|child| child["text"] == "Services" || child["text"] == "Synthetic"));
    let node = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-n-api")).unwrap();
    assert_eq!(node["y"], 32.0);
    assert_eq!(node["text"], "API\nReceives requests");
    let [heading, detail] = [0, 1].map(|index| &node["format"]["paragraphs"][index]);
    assert_eq!(heading["runs"][0]["text"], "API");
    assert_eq!(heading["runs"][0]["style"]["font_size"], 24.0);
    assert_eq!(heading["runs"][0]["style"]["bold"], false);
    assert_eq!(heading["alignment"], "left");
    assert_eq!(detail["runs"][0]["text"], "Receives requests");
    assert_eq!(detail["runs"][0]["style"]["font_size"], 16.0);
    let connector = children.iter().find(|child| child["type"] == "connector").unwrap();
    assert_eq!(connector["start"]["element_id"], node["id"]);
    let mut shifted = spec.clone(); shifted["layout"]["x"] = json!(30);
    let shifted = execute_request(json!({"op":"create_part","id":"graph-frame","spec":shifted})).unwrap();
    assert_ne!(shifted["children"][0]["id"], element["children"][0]["id"]);
    graph["show_title"] = json!(false);
    graph["nodes"][0]["y"] = json!(0);
    graph["nodes"][1]["y"] = json!(400);
    graph["nodes"][1]["height"] = json!(80);
    graph["edges"] = json!([]);
    spec["data"]["graph"] = graph.clone();
    spec["layout"]["height"] = json!(512);
    let untitled = execute_request(json!({"op":"create_part","id":"untitled","spec":spec})).unwrap();
    for (id, expected) in [("api",0.0),("data",400.0)] {
        let node = untitled["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().unwrap().ends_with(&format!("-n-{id}"))).unwrap();
        assert_eq!(node["y"], expected);
    }
    let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
    let document = execute_request(json!({"op":"new_document","id":"graph-metadata","deck":scene})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"untitled","spec":spec})).unwrap();
    assert_eq!(inserted["document"]["parts"][0]["spec"]["data"]["graph"]["show_title"], false);
    assert_eq!(inserted["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][1]["y"], 400.0);
    assert_eq!(inserted["document"]["parts"][0]["stale"], false);
    spec["layout"]["show_title"] = json!(true);
    let still_untitled = execute_request(json!({"op":"create_part","id":"reserved-band","spec":spec})).unwrap();
    assert!(!still_untitled["children"].as_array().unwrap().iter().any(|child| child["text"] == "Services" || child["text"] == "Synthetic"));
    spec["data"]["graph"]["show_title"] = json!(true);
    assert!(execute_request(json!({"op":"create_part","id":"reserved-band","spec":spec})).is_err());
}

#[test]
fn bounded_parts_preserve_metadata_sources_markers_and_frames_through_update_undo_and_native_reopen() {
    let source = execute_request(json!({"op":"ingest","input":{"format":"csv","name":"selected.csv","base64":STANDARD.encode(b"Label,Value\nSelected,12\n")}})).unwrap();
    let marker = json!({"id":"source-marker","type":"text","x":10,"y":10,"width":120,"height":30,"text":"12","font_size":18,"color":"202426","bold":false});
    let binding = json!({"slide_id":"slide","element_id":"source-marker","field":"/text","source_id":source["id"],"source_sha256":source["sha256"],"locator":"record:2/column:2","raw_value":"12","value":"12","transform":"display_scalar","stale":false});
    let document = aislide_core::document::create("bounded-state".into(), serde_json::from_value(deck(marker)).unwrap(), vec![serde_json::from_value(source).unwrap()], vec![serde_json::from_value(binding).unwrap()], None).unwrap();
    let document = serde_json::to_value(document).unwrap();
    let mut spec = column_spec(); spec["layout"] = json!({"x":40,"y":100,"width":576,"height":512});
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"bounded","spec":spec})).unwrap();
    let factory = execute_request(json!({"op":"create_part","id":"bounded","spec":spec})).unwrap();
    assert_eq!(inserted["document"]["deck"]["slides"][0]["elements"][1], factory);
    let moved = execute_request(json!({"op":"transaction","document":inserted["document"],"transaction":{"expected_revision":1,"expected_hash":inserted["document"]["hash"],"operations":[
        {"op":"replace","path":"/deck/slides/0/elements/1/x","value":90},
        {"op":"replace","path":"/deck/slides/0/elements/1/y","value":120},
        {"op":"replace","path":"/deck/slides/0/elements/1/width","value":768}
    ]}})).unwrap();
    assert_eq!(moved["document"]["parts"][0]["stale"], false);
    spec["title"] = json!("Updated"); spec["data"]["series"][0]["values"][0] = json!(44);
    let updated = execute_request(json!({"op":"update_part","document":moved["document"],"expected_revision":2,"slide_id":"slide","id":"bounded","spec":spec})).unwrap();
    let stored = &updated["document"]["parts"][0]["spec"];
    assert_eq!(stored["layout"]["x"], 90.0);
    assert_eq!(stored["layout"]["y"], 120.0);
    assert_eq!(stored["layout"]["width"], 768.0);
    assert_eq!(updated["document"]["parts"][0]["stale"], false);
    let regenerated = execute_request(json!({"op":"create_part","id":"bounded","spec":stored})).unwrap();
    assert_eq!(updated["document"]["deck"]["slides"][0]["elements"][1], regenerated);
    for field in ["sources", "bindings"] { assert_eq!(updated["document"][field], document[field], "{field}"); }
    assert_eq!(updated["document"]["deck"]["slides"][0]["elements"][0], document["deck"]["slides"][0]["elements"][0]);
    let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":3,"receipt":updated["receipt"]})).unwrap();
    for field in ["deck", "parts", "sources", "bindings"] { assert_eq!(undone["document"][field], moved["document"][field], "{field}"); }
    spec = stored.clone(); spec["layout"]["x"] = json!(250); spec["layout"]["width"] = json!(576);
    let reframed = execute_request(json!({"op":"update_part","document":updated["document"],"expected_revision":3,"slide_id":"slide","id":"bounded","spec":spec})).unwrap();
    let factory = execute_request(json!({"op":"create_part","id":"bounded","spec":spec})).unwrap();
    assert_eq!(reframed["document"]["deck"]["slides"][0]["elements"][1], factory);
    let mut invalid = spec.clone(); invalid["layout"]["height"] = json!(1);
    assert!(execute_request(json!({"op":"update_part","document":reframed["document"],"expected_revision":4,"slide_id":"slide","id":"bounded","spec":invalid})).is_err());
    let saved = execute_request(json!({"op":"export_presentation","document":reframed["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"bounded-native","base64":saved["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["stale"], false);
    assert_eq!(reopened["document"]["parts"][0]["spec"], reframed["document"]["parts"][0]["spec"]);
    for field in ["sources", "bindings"] { assert_eq!(reopened["document"][field], document[field], "{field}"); }
    assert_eq!(reopened["document"]["deck"]["slides"][0]["elements"][0]["text"], "12");
    assert_eq!(execute_request(json!({"op":"export_presentation","document":reopened["document"]})).unwrap()["base64"], saved["base64"]);
    spec["title"] = json!("Native edit");
    let native_update = execute_request(json!({"op":"update_part","document":reopened["document"],"expected_revision":0,"slide_id":"slide","id":"bounded","spec":spec})).unwrap();
    assert_eq!(native_update["document"]["parts"][0]["stale"], false);
    assert_eq!(native_update["document"]["bindings"], document["bindings"]);
    let restored = execute_request(json!({"op":"undo_transaction","document":native_update["document"],"expected_revision":1,"receipt":native_update["receipt"]})).unwrap();
    assert_eq!(restored["document"]["deck"], reopened["document"]["deck"]);
}

#[test]
fn explicit_part_layout_bypasses_automatic_visual_region_resizing() {
    let mut design = aislide_core::design::Design::default();
    design.layouts[0].id = "preset-visual-content".into();
    design.layouts[0].elements.push(serde_json::from_value(json!({"id":"preset-visual-region","type":"rect","x":100,"y":100,"width":700,"height":400,"fill":"FFFFFF"})).unwrap());
    let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
    scene["design"] = serde_json::to_value(design).unwrap();
    scene["slides"][0]["layout_id"] = json!("preset-visual-content");
    let document = execute_request(json!({"op":"new_document","id":"explicit-region","deck":scene})).unwrap();
    let mut spec = column_spec(); spec["preset"] = json!("pie-chart/focus");
    spec["layout"] = json!({"x":24,"y":36,"width":1152,"height":424,"show_title":false});
    let factory = execute_request(json!({"op":"create_part","id":"explicit","spec":spec})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"explicit","spec":spec})).unwrap();
    assert_eq!(inserted["document"]["deck"]["slides"][0]["elements"][0], factory);
    assert_eq!(inserted["document"]["parts"][0]["stale"], false);
    let updated = execute_request(json!({"op":"update_part","document":inserted["document"],"expected_revision":1,"slide_id":"slide","id":"explicit","spec":spec})).unwrap();
    assert_eq!(updated["document"]["deck"], inserted["document"]["deck"]);
}

#[test]
fn editable_polygons_and_transparent_shapes_round_trip_as_native_geometry() {
    let polygon = json!({"id":"region","type":"polygon","x":120,"y":150,"width":400,"height":300,"points":[[0,0.5],[0.4,0],[1,0.3],[0.8,1]],"fill":"@accent2","stroke":"@dk1","stroke_width":1});
    let mut scene = deck(polygon.clone());
    let mut outline = execute_request(json!({"op":"create_object","id":"outline","kind":"shape","preset":"ellipse"})).unwrap();
    outline["fill"] = json!("none");
    scene["slides"][0]["elements"].as_array_mut().unwrap().push(outline);
    let exported = execute_request(json!({"op":"export","deck":scene})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"polygon","base64":exported["base64"]})).unwrap();
    assert_eq!(opened["document"]["deck"]["slides"][0]["elements"][0]["points"], json!([[0.0,0.5],[0.4,0.0],[1.0,0.3],[0.8,1.0]]));
    assert_eq!(opened["document"]["deck"]["slides"][0]["elements"][1]["fill"], "none");
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert!(package.text("ppt/slides/slide1.xml").unwrap().contains("<a:custGeom>"));
    let mut invalid = polygon;
    invalid["points"][0][0] = json!(-1);
    assert!(execute_request(json!({"op":"export","deck":deck(invalid)})).is_err());
}

#[test]
fn every_legacy_category_has_three_distinct_bounded_native_presets() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let presets: Vec<_> = catalog["presets"].as_array().unwrap().iter()
        .filter(|preset| preset["category"] != "interactive" && preset["recommended"] != true).collect();
    assert_eq!(presets.len(), 108);
    let mut categories = std::collections::BTreeMap::<String, Vec<Value>>::new();
    let mut failures = Vec::new();
    for preset in presets {
        let element = match execute_request(json!({"op":"create_part","id":"example","spec":preset["example"]})) { Ok(element) => element, Err(error) => { failures.push(format!("{}: {error}",preset["id"])); continue; } };
        let scene = deck(element.clone());
        execute_request(json!({"op":"validate","deck":scene})).unwrap();
        let measured = execute_request(json!({"op":"measure_layout","deck":scene})).unwrap();
        let errors: Vec<_> = measured["issues"].as_array().unwrap().iter().filter(|issue| issue["severity"] == "error").collect();
        if !errors.is_empty() { failures.push(format!("{}: {errors:?}",preset["id"])); }
        let exported = execute_request(json!({"op":"export","deck":scene})).unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"preset","base64":exported["base64"]})).unwrap();
        assert_eq!(opened["document"]["deck"]["slides"][0]["elements"][0]["type"], "group", "{}", preset["id"]);
        assert_eq!(opened["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().len(), element["children"].as_array().unwrap().len(), "{}", preset["id"]);
        let layouts = categories.entry(preset["category"].as_str().unwrap().into()).or_default();
        if layouts.contains(&element) { failures.push(format!("duplicate recipe: {}",preset["id"])); }
        layouts.push(element);
    }
    assert!(failures.is_empty(), "{}",failures.join("\n"));
    assert_eq!(categories.len(), 36);
    assert!(categories.values().all(|presets| presets.len() == 3));
}

#[test]
fn part_data_is_validated_before_geometry_is_generated() {
    let mut invalid = column_spec();
    invalid["data"]["series"][0]["values"] = json!([1]);
    assert!(execute_request(json!({"op":"create_part","id":"bad","spec":invalid})).is_err());
    for category in ["100-add-vertical-bar-graph", "pie-chart"] {
        let mut invalid = column_spec(); invalid["preset"] = json!(format!("{category}/balanced")); invalid["data"]["series"][0]["values"] = json!([0,-1,1]);
        assert!(execute_request(json!({"op":"create_part","id":"bad","spec":invalid})).is_err());
    }
    for input in [
        json!({"kind":"items","items":[{"label":"TAM","value":10},{"label":"SAM","value":20},{"label":"SOM","value":5}]}),
        json!({"kind":"items","items":[{"label":"TAM","value":0},{"label":"SAM","value":0},{"label":"SOM","value":0}]})
    ] {
        assert!(execute_request(json!({"op":"create_part","id":"bad","spec":{"version":1,"preset":"grow/balanced","title":"Markets","data":input}})).is_err());
    }
}

#[test]
fn all_catalog_parts_keep_text_frames_separate_and_inside_their_canvas() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut failures = Vec::new();
    for preset in catalog["presets"].as_array().unwrap() {
        let element = execute_request(json!({"op":"create_part","id":"geometry","spec":preset["example"]})).unwrap();
        let text: Vec<_> = element["children"].as_array().unwrap().iter().filter(|child| child["type"] == "text" && !child["text"].as_str().unwrap().is_empty()).collect();
        for (index, first) in text.iter().enumerate() {
            let rectangle = |value:&Value| [value["x"].as_f64().unwrap(),value["y"].as_f64().unwrap(),value["width"].as_f64().unwrap(),value["height"].as_f64().unwrap()];
            let [left, top, width, height] = rectangle(first);
            if left < 0.0 || top < 0.0 || left + width > 1152.5 || top + height > 512.5 { failures.push(format!("{}: text outside canvas: {}",preset["id"],first["text"])); }
            for second in &text[index + 1..] {
                let [other_left, other_top, other_width, other_height] = rectangle(second);
                if left < other_left + other_width - 0.5 && other_left < left + width - 0.5 && top < other_top + other_height - 0.5 && other_top < top + height - 0.5 {
                    failures.push(format!("{}: {} overlaps {}",preset["id"],first["text"],second["text"]));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The widths of these words, each alone on one line.
fn word_widths(words: &[(&str, &Value)]) -> Vec<f64> {
    words.chunks(200).flat_map(|words| {
        let elements: Vec<Value> = words.iter().enumerate().map(|(index, (word, of))| json!({"type":"text","id":format!("word-{index}"),"x":0,"y":0,"width":1200,"height":200,"text":word,"font_size":of["font_size"],"color":"000000","bold":of["bold"],"format":{"font_family":of["format"]["font_family"]}})).collect();
        let mut deck = deck(elements[0].clone());
        deck["slides"][0]["elements"] = json!(elements);
        let measured = execute_request(json!({"op":"measure_layout","deck":deck})).unwrap()["measurements"].as_array().unwrap().clone();
        (0..words.len()).map(|index| measured.iter().find(|entry| entry["element_id"] == format!("word-{index}")).unwrap()["measured_width"].as_f64().unwrap()).collect::<Vec<_>>()
    }).collect()
}

/// The text engine divides a word that is wider than its frame wherever the line ends: "Discove / r".
#[test]
fn diagrams_in_narrow_frames_make_a_word_smaller_before_they_divide_it() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut divided = Vec::new();
    for preset in catalog["presets"].as_array().unwrap().iter().filter(|preset| ["items", "tree", "network", "matrix", "groups", "timeline", "map"].contains(&preset["example"]["data"]["kind"].as_str().unwrap())) {
        for [width, height] in [[560, 448], [400, 430]] {
            let mut spec = preset["example"].clone();
            spec["layout"] = json!({"x":40,"y":200,"width":width,"height":height,"show_title":false});
            let Ok(part) = execute_request(json!({"op":"create_part","id":"narrow","spec":spec,"look":{"surface":"edge_line","radius":0}})) else { continue; };
            let texts: Vec<&Value> = part["children"].as_array().unwrap().iter().filter(|child| child["text"].is_string() && child["format"]["paragraphs"].as_array().is_none_or(Vec::is_empty)).collect();
            let words: Vec<(&str, &Value)> = texts.iter().flat_map(|text| text["text"].as_str().unwrap().split_whitespace().filter(|word| word.len() > 1 && word.is_ascii()).map(move |word| (word, *text))).collect();
            if words.is_empty() { continue; }
            for ((word, text), taken) in words.iter().zip(word_widths(&words)) {
                let padding = |side: &str| text["format"]["padding"][side].as_f64().unwrap_or(0.0);
                let (room, size) = (text["width"].as_f64().unwrap() - padding("left") - padding("right"), text["font_size"].as_f64().unwrap());
                // A word that has no room at 12 px either is divided as ever.
                if taken > room + 0.5 && size * room / taken >= 12.1 { divided.push(format!("{} {width}x{height}: {word} at {size} px takes {taken:.0} of {room:.0}", preset["id"])); }
            }
        }
    }
    assert!(divided.is_empty(), "{}", divided.join("\n"));
}

#[test]
fn an_address_in_a_diagram_does_not_make_its_other_words_small() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let example = &catalog["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "tree/balanced").unwrap()["example"];
    let sizes = |label: &str, width: u32| {
        let mut spec = example.clone();
        spec["layout"] = json!({"x":40,"y":200,"width":width,"height":448,"show_title":false});
        spec["data"]["nodes"][1]["label"] = json!(label);
        let part = execute_request(json!({"op":"create_part","id":"narrow","spec":spec})).unwrap();
        part["children"].as_array().unwrap().iter().filter(|child| child["text"].as_str().is_some_and(|text| !text.is_empty())).map(|text| text["font_size"].as_f64().unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(sizes("intranet.example/teams/product", 1152), sizes("Product", 1152));
    let (usual, long) = (sizes("Product", 900), sizes("Internationalization", 900));
    assert!(long.iter().zip(&usual).all(|(long, usual)| long < usual), "{long:?} {usual:?}");
}

#[test]
fn metadata_parts_are_revisioned_undoable_and_do_not_override_external_xml() {
    let mut scene=deck(json!({"id":"label","type":"text","x":64,"y":20,"width":900,"height":60,"text":"Parts","font_size":28,"color":"202426","bold":true}));
    scene["slides"][0]["elements"]=json!([]);
    let document=execute_request(json!({"op":"new_document","id":"parts","deck":scene})).unwrap();
    let inserted=execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"metric-part","spec":column_spec()})).unwrap();
    assert_eq!(inserted["document"]["revision"],1);
    assert_eq!(inserted["document"]["parts"][0]["stale"],false);
    let mut spec=column_spec(); spec["title"]=json!("Updated volume");spec["data"]["series"][0]["values"][0]=json!(44);
    let updated=execute_request(json!({"op":"update_part","document":inserted["document"],"expected_revision":1,"slide_id":"slide","id":"metric-part","spec":spec})).unwrap();
    assert_eq!(updated["document"]["parts"][0]["spec"]["title"],"Updated volume");
    let undone=execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":2,"receipt":updated["receipt"]})).unwrap();
    assert_eq!(undone["document"]["deck"],inserted["document"]["deck"]);
    let saved=execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"reopen","base64":saved["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["stale"],false);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":reopened["document"]})).unwrap()["base64"],saved["base64"]);
    let mut next_spec=spec.clone();next_spec["title"]=json!("Reopened edit");
    execute_request(json!({"op":"update_part","document":reopened["document"],"expected_revision":0,"slide_id":"slide","id":"metric-part","spec":next_spec})).unwrap();
    let mut package=Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml=package.text("ppt/slides/slide1.xml").unwrap().replace("Updated volume","Edited outside AISlide");
    package.replace_part("ppt/slides/slide1.xml",xml.into_bytes()).unwrap();
    let external=execute_request(json!({"op":"open_presentation","id":"external","base64":STANDARD.encode(package.save().unwrap())})).unwrap();
    assert_eq!(external["document"]["parts"][0]["stale"],true);
    let result=execute_request(json!({"op":"update_part","document":external["document"],"expected_revision":0,"slide_id":"slide","id":"metric-part","spec":spec}));
    assert!(result.unwrap_err().to_string().contains("stale"));
    assert!(external["document"]["deck"].to_string().contains("Edited outside AISlide"));
}

#[test]
fn long_part_labels_are_fitted_or_rejected_before_insertion() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut spec=catalog["presets"].as_array().unwrap().iter().find(|preset|preset["id"]=="flow/balanced").unwrap()["example"].clone();
    spec["data"]["items"]=json!((0..6).map(|_|json!({"label":"A long label that must fit within each stage","detail":""})).collect::<Vec<_>>());
    let element=execute_request(json!({"op":"create_part","id":"long","spec":spec})).unwrap();
    let measured=execute_request(json!({"op":"measure_layout","deck":deck(element)})).unwrap();
    assert!(measured["issues"].as_array().unwrap().iter().all(|issue|issue["severity"]!="error"),"{}",measured["issues"]);
    let mut invalid=column_spec();
    invalid["title"]=json!("W".repeat(80));
    let result=execute_request(json!({"op":"create_part","id":"fit","spec":invalid}));
    if let Ok(element)=result {let measured=execute_request(json!({"op":"measure_layout","deck":deck(element)})).unwrap();assert!(measured["issues"].as_array().unwrap().iter().all(|issue|issue["severity"]!="error"));}
}

#[test]
fn process_diagrams_use_filled_geometry_with_safe_separate_labels() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    for preset in catalog["presets"].as_array().unwrap().iter().filter(|preset| preset["recommended"] != true && matches!(preset["category"].as_str(), Some("flow" | "vertical-flow" | "tree" | "cycle"))) {
        let element = execute_request(json!({"op":"create_part","id":"visual","spec":preset["example"]})).unwrap();
        let children = element["children"].as_array().unwrap();
        let labels = preset["example"]["data"]["items"].as_array().or_else(|| preset["example"]["data"]["nodes"].as_array()).unwrap();
        for item in labels {
            let label = children.iter().find(|child| child["type"] == "text" && child["text"] == item["label"]).unwrap();
            let left = label["x"].as_f64().unwrap(); let top = label["y"].as_f64().unwrap();
            let right = left + label["width"].as_f64().unwrap(); let bottom = top + label["height"].as_f64().unwrap();
            let contained = children.iter().any(|shape| {
                if !matches!(shape["type"].as_str(), Some("rect" | "polygon" | "shape")) || matches!(shape["fill"].as_str(), None | Some("none" | "@lt1" | "FFFFFF")) { return false; }
                let shape_left = shape["x"].as_f64().unwrap(); let shape_top = shape["y"].as_f64().unwrap();
                let width = shape["width"].as_f64().unwrap(); let height = shape["height"].as_f64().unwrap();
                let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
                if !corners.iter().all(|point| point[0] > shape_left && point[0] < shape_left + width && point[1] > shape_top && point[1] < shape_top + height) { return false; }
                if shape["preset"] == "chevron" { return left > shape_left + width.min(height) / 2.0 && right < shape_left + width - width.min(height) / 2.0; }
                if shape["type"] != "polygon" { return true; }
                let points = shape["points"].as_array().unwrap();
                corners.iter().all(|point| {
                    let horizontal = (point[0] - shape_left) / width; let vertical = (point[1] - shape_top) / height;
                    let mut inside = false;
                    for index in 0..points.len() {
                        let start = &points[index]; let end = &points[(index + 1) % points.len()];
                        let start_x = start[0].as_f64().unwrap(); let start_y = start[1].as_f64().unwrap();
                        let end_x = end[0].as_f64().unwrap(); let end_y = end[1].as_f64().unwrap();
                        if (start_y > vertical) != (end_y > vertical) && horizontal < (end_x - start_x) * (vertical - start_y) / (end_y - start_y) + start_x { inside = !inside; }
                    }
                    inside
                })
            });
            assert!(contained, "{}: label {} must fit inside its filled node, away from arrow notches", preset["id"], item["label"]);
        }
        let text: Vec<_> = children.iter().filter(|child| child["type"] == "text" && !child["text"].as_str().unwrap().is_empty()).collect();
        for (index, first) in text.iter().enumerate() {
            for second in &text[index + 1..] {
                let overlaps = first["x"].as_f64().unwrap() < second["x"].as_f64().unwrap() + second["width"].as_f64().unwrap() - 0.5
                    && second["x"].as_f64().unwrap() < first["x"].as_f64().unwrap() + first["width"].as_f64().unwrap() - 0.5
                    && first["y"].as_f64().unwrap() < second["y"].as_f64().unwrap() + second["height"].as_f64().unwrap() - 0.5
                    && second["y"].as_f64().unwrap() < first["y"].as_f64().unwrap() + first["height"].as_f64().unwrap() - 0.5;
                assert!(!overlaps, "{}: text frames {} and {} overlap", preset["id"], first["text"], second["text"]);
            }
        }
    }
}

#[test]
fn deleting_parts_removes_metadata_and_undo_restores_both() {
    let mut scene=deck(json!({}));scene["slides"][0]["elements"]=json!([]);
    let document=execute_request(json!({"op":"new_document","id":"delete-part","deck":scene})).unwrap();
    let inserted=execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"part","spec":column_spec()})).unwrap();
    let saved=execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"delete-reopened","base64":saved["base64"]})).unwrap();
    for document in [inserted["document"].clone(),reopened["document"].clone()] {
        let removed=execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"remove","path":"/deck/slides/0/elements/0"}]}})).unwrap();
        assert!(removed["document"]["parts"].as_array().is_none_or(|parts|parts.is_empty()));
        let undone=execute_request(json!({"op":"undo_transaction","document":removed["document"],"expected_revision":removed["document"]["revision"],"receipt":removed["receipt"]})).unwrap();
        assert_eq!(undone["document"]["parts"],document["parts"]);
        assert_eq!(undone["document"]["deck"],document["deck"]);
        let exported=execute_request(json!({"op":"export_presentation","document":removed["document"]})).unwrap();
        let empty=execute_request(json!({"op":"open_presentation","id":"empty","base64":exported["base64"]})).unwrap();
        assert!(empty["document"]["parts"].as_array().is_none_or(|parts|parts.is_empty()));
        if document["origin"].is_null() {
            let replaced=execute_request(json!({"op":"insert_part","document":removed["document"],"expected_revision":removed["document"]["revision"],"slide_id":"slide","id":"part","spec":column_spec()})).unwrap();
            assert_eq!(replaced["document"]["parts"][0]["stale"],false);
        }
    }
}

#[test]
fn process_diagrams_handle_boundary_counts_and_reject_unreadable_trees() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    for category in ["flow","vertical-flow","cycle","tree"] {
        for variant in ["balanced","focus","labeled"] {
            let id=format!("{category}/{variant}");
            let example=&catalog["presets"].as_array().unwrap().iter().find(|preset|preset["id"]==id).unwrap()["example"];
            for count in if category=="tree" {vec![2,8]} else if category=="vertical-flow" {vec![2,5]} else if category=="cycle" {vec![3,6]} else {vec![2,6]} {
                let mut spec=example.clone();
                spec["title"]=json!("日本語の境界条件");
                if category=="tree" {spec["data"]=json!({"kind":"tree","nodes":(0..count).map(|index|json!({"id":format!("node-{index}"),"label":format!("項目{index}"),"parent":if index==0 {None} else {Some("node-0")}})).collect::<Vec<_>>()});}
                else {spec["data"]=json!({"kind":"items","center":"共通目的","items":(0..count).map(|index|json!({"label":format!("工程{index}"),"detail":"担当が確認"})).collect::<Vec<_>>()});}
                let element=execute_request(json!({"op":"create_part","id":"boundary","spec":spec})).unwrap_or_else(|error|panic!("{id} / {count}: {error}"));
                let measured=execute_request(json!({"op":"measure_layout","deck":deck(element.clone())})).unwrap();
                assert!(measured["issues"].as_array().unwrap().iter().all(|issue|issue["severity"]!="error"),"{id} / {count}: {measured}");
                let text:Vec<_>=element["children"].as_array().unwrap().iter().filter(|child|child["type"]=="text" && child["text"].as_str().is_some_and(|text|text.starts_with("項目") || text.starts_with("工程"))).collect();
                for (index,first) in text.iter().enumerate() {for second in &text[index+1..] {
                    let separated=first["x"].as_f64().unwrap()+first["width"].as_f64().unwrap()<=second["x"].as_f64().unwrap()
                        || second["x"].as_f64().unwrap()+second["width"].as_f64().unwrap()<=first["x"].as_f64().unwrap()
                        || first["y"].as_f64().unwrap()+first["height"].as_f64().unwrap()<=second["y"].as_f64().unwrap()
                        || second["y"].as_f64().unwrap()+second["height"].as_f64().unwrap()<=first["y"].as_f64().unwrap();
                    assert!(separated,"{id} / {count}: labels overlap");
                }}
            }
        }
    }
    let dense=json!({"version":1,"preset":"tree/focus","title":"Dense tree","data":{"kind":"tree","nodes":(0..12).map(|index|json!({"id":format!("node-{index}"),"label":"Review ownership","parent":if index==0 {None} else {Some("node-0")}})).collect::<Vec<_>>()}});
    assert!(execute_request(json!({"op":"create_part","id":"dense","spec":dense})).unwrap_err().to_string().contains("sibling branches"));
}

#[test]
fn large_waterfall_totals_cannot_hide_material_reconciliation_errors() {
    let spec=json!({"version":1,"preset":"water-fall/balanced","title":"Totals","data":{"kind":"waterfall","steps":[{"label":"Start","value":1e15,"total":true},{"label":"Finish","value":1e15-100.0,"total":true}]}});
    assert!(execute_request(json!({"op":"create_part","id":"bad-total","spec":spec})).is_err());
}

#[test]
fn external_part_extensions_and_workbook_changes_remain_stale_after_save() {
    let mut scene=deck(json!({"id":"unused","type":"rect","x":0,"y":0,"width":1,"height":1,"fill":"FFFFFF"}));scene["slides"][0]["elements"]=json!([]);
    let document=execute_request(json!({"op":"new_document","id":"native-guards","deck":scene})).unwrap();
    let inserted=execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"part","spec":column_spec()})).unwrap();
    let exported=execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let bytes=STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap();
    for case in ["extension","workbook","missing-fingerprint"] {
        let mut package=Package::open(bytes.clone()).unwrap();
        if case=="workbook" {
            let mut workbook=Package::open(package.part("ppt/embeddings/chart1.xlsx").unwrap().to_vec()).unwrap();
            let sheet=workbook.text("xl/worksheets/sheet1.xml").unwrap().replace("<v>12</v>","<v>999</v>");
            workbook.replace_part("xl/worksheets/sheet1.xml",sheet.into_bytes()).unwrap();package.replace_part("ppt/embeddings/chart1.xlsx",workbook.save().unwrap()).unwrap();
        } else {
            let xml=package.text("ppt/slides/slide1.xml").unwrap().replace("</p:grpSp>","<p:extLst><p:ext uri=\"urn:foreign\"><v:foreign xmlns:v=\"urn:vendor\"/></p:ext></p:extLst></p:grpSp>");
            package.replace_part("ppt/slides/slide1.xml",xml.into_bytes()).unwrap();
            if case=="missing-fingerprint" {
                let path=package.parts().keys().find(|path|path.starts_with("customXml/aislide-provenance")).unwrap().clone();let mut xml=package.text(&path).unwrap().to_owned();let parsed=roxmltree::Document::parse(&xml).unwrap();let range=parsed.descendants().find(|node|node.attribute("name")==Some("native_sha256")).unwrap().range();xml.replace_range(range,"");package.replace_part(&path,xml.into_bytes()).unwrap();
            }
        }
        let external_bytes=package.save().unwrap();
        let opened=execute_request(json!({"op":"open_presentation","id":"outside","base64":STANDARD.encode(&external_bytes)})).unwrap();
        assert_eq!(opened["document"]["parts"][0]["stale"],true,"{case}");
        let saved=execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap();
        assert_eq!(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap(),external_bytes,"{case}");
        let reopened=execute_request(json!({"op":"open_presentation","id":"again","base64":saved["base64"]})).unwrap();
        assert_eq!(reopened["document"]["parts"][0]["stale"],true,"{case}");
        assert!(execute_request(json!({"op":"update_part","document":reopened["document"],"expected_revision":0,"slide_id":"slide","id":"part","spec":column_spec()})).is_err());
    }
}

#[test]
fn percentage_focus_uses_share_and_equal_ranking_values_share_rank() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let presets=catalog["presets"].as_array().unwrap();
    let mut spec=presets.iter().find(|preset|preset["id"]=="100-add-vertical-bar-graph/focus").unwrap()["example"].clone();
    spec["data"]["categories"]=json!(["A","B"]);spec["data"]["series"]=json!([{"name":"Primary","values":[25,25]},{"name":"Secondary","values":[75,75]}]);
    let element=execute_request(json!({"op":"create_part","id":"share","spec":spec})).unwrap();
    assert!(element["children"].as_array().unwrap().iter().any(|element|element["text"]=="25%"));
    let mut rank=presets.iter().find(|preset|preset["id"]=="ranking/focus").unwrap()["example"].clone();
    rank["data"]["items"][1]["value"]=rank["data"]["items"][0]["value"].clone();
    let element=execute_request(json!({"op":"create_part","id":"rank","spec":rank})).unwrap();
    assert_eq!(element["children"].as_array().unwrap().iter().filter(|element|element["text"]=="#01").count(),2);
}

#[test]
fn three_set_venn_labels_do_not_cross_circle_outlines() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let spec=&catalog["presets"].as_array().unwrap().iter().find(|preset|preset["id"]=="venn/focus").unwrap()["example"];
    let element=execute_request(json!({"op":"create_part","id":"venn","spec":spec})).unwrap();
    let children=element["children"].as_array().unwrap();
    for text in children.iter().filter(|child|child["type"]=="text" && child["y"].as_f64().unwrap()>=80.0) {
        let left=text["x"].as_f64().unwrap();let right=left+text["width"].as_f64().unwrap();
        let top=text["y"].as_f64().unwrap();let bottom=top+text["height"].as_f64().unwrap();
        for circle in children.iter().filter(|child|child["preset"]=="ellipse") {
            let radius_x=circle["width"].as_f64().unwrap()/2.0;let radius_y=circle["height"].as_f64().unwrap()/2.0;
            let center_x=circle["x"].as_f64().unwrap()+radius_x;let center_y=circle["y"].as_f64().unwrap()+radius_y;
            let distance=|horizontal:f64,vertical:f64|((horizontal-center_x)/radius_x).powi(2)+((vertical-center_y)/radius_y).powi(2);
            let nearest=distance(center_x.clamp(left,right),center_y.clamp(top,bottom));
            let furthest=[distance(left,top),distance(left,bottom),distance(right,top),distance(right,bottom)].into_iter().fold(0.0,f64::max);
            assert!(nearest>1.0 || furthest<1.0,"circle outline crosses {}",text["text"]);
        }
    }
    let mut japanese=spec.clone();japanese["data"]["center"]=json!("共通の目的");
    let element=execute_request(json!({"op":"create_part","id":"venn-ja","spec":japanese})).unwrap();
    let label=element["children"].as_array().unwrap().iter().find(|child|child["text"]=="共通の目的").unwrap();
    assert!(label["width"].as_f64().unwrap()>=5.0*label["font_size"].as_f64().unwrap()+8.0,"Japanese center label should not leave a one-character line");
}

fn chart_spec(preset: &str, x_axis: &str, y_axis: &str, show_title: bool) -> Value {
    // A scatter plot reads its categories as numeric X coordinates.
    let categories = if preset.starts_with("scatter/") { json!(["10", "20", "30"]) } else { json!(["Q1", "Q2", "Q3"]) };
    json!({"version":1,"preset":preset,"title":"chart",
        "layout":{"x":64,"y":144,"width":1152,"height":if show_title { 512 } else { 424 },"show_title":show_title},
        "data":{"kind":"chart","categories":categories,"series":[{"name":"Rows","values":[1,2,3]}],"x_axis":x_axis,"y_axis":y_axis}})
}

fn text_elements(part: &Value) -> Vec<&Value> { part["children"].as_array().unwrap().iter().filter(|child| child["type"] == "text").collect() }

#[test]
fn issue17_charts_without_axis_labels_can_drop_the_title_band() {
    // Axis labels are optional; an empty one must not leave a text element in the removed 88px title band.
    // 100-add-vertical-bar-graph always prints its fixed "Share (%)" unit and is covered by the next-but-one test.
    for preset in ["line-graph/balanced", "horizontal-bar-graph/labeled", "vertical-bar-graph/balanced", "add-vertical-bar-graph/focus", "area-graph/balanced", "scatter/balanced", "pie-chart/balanced"] {
        let part = execute_request(json!({"op":"create_part","id":"c","spec":chart_spec(preset, "", "", false)}))
            .unwrap_or_else(|error| panic!("{preset} without axis labels must accept show_title:false: {error}"));
        let empty: Vec<_> = text_elements(&part).into_iter().filter(|text| text["text"] == "").collect();
        assert!(empty.is_empty(), "{preset} must not draw empty text elements: {empty:?}");
    }
}

#[test]
fn issue17_waterfall_without_a_unit_can_drop_the_title_band() {
    let spec = json!({"version":1,"preset":"water-fall/balanced","title":"steps","layout":{"x":64,"y":144,"width":1152,"height":424,"show_title":false},
        "data":{"kind":"waterfall","unit":"","steps":[{"label":"Start","value":10,"total":true},{"label":"Gain","value":4,"total":false},{"label":"End","value":14,"total":true}]}});
    let part = execute_request(json!({"op":"create_part","id":"w","spec":spec})).expect("an empty unit draws nothing and must not cross the title band");
    assert!(text_elements(&part).iter().all(|text| text["text"] != ""), "no empty unit text");
}

#[test]
fn issue17_nonempty_units_remain_visible_without_a_title_band() {
    for (preset, unit) in [("line-graph/balanced", "Units"), ("100-add-vertical-bar-graph/balanced", "Share (%)")] {
        let part = execute_request(json!({"op":"create_part","id":"c","spec":chart_spec(preset, "Time", unit, false)})).unwrap();
        let children = part["children"].as_array().unwrap();
        let label = children.iter().find(|element| element["text"] == unit).expect("unit must not be dropped");
        let chart = children.iter().find(|element| element["type"] == "chart").unwrap();
        assert!(label["y"].as_f64().unwrap() >= 0.0);
        assert!(label["y"].as_f64().unwrap() + label["height"].as_f64().unwrap() <= chart["y"].as_f64().unwrap());
        assert!(children.iter().any(|element| element["text"] == "Time"));
    }
    execute_request(json!({"op":"create_part","id":"c","spec":chart_spec("line-graph/balanced", "", "Units", true)})).unwrap();
    let mut spec = json!({"version":1,"preset":"water-fall/balanced","title":"steps","layout":{"x":64,"y":144,"width":1152,"height":424,"show_title":false},
        "data":{"kind":"waterfall","unit":"Units","steps":[{"label":"Start","value":10,"total":true},{"label":"Gain","value":4,"total":false},{"label":"End","value":14,"total":true}]}});
    execute_request(json!({"op":"create_part","id":"w","spec":spec})).unwrap();
    spec["layout"]["show_title"] = json!(true);
    spec["layout"]["height"] = json!(512);
    execute_request(json!({"op":"create_part","id":"w","spec":spec})).unwrap();
}

#[test]
fn pr21_titleless_waterfall_units_do_not_overlap_value_labels() {
    for variant in ["balanced", "focus", "labeled"] {
        for (titleless, unit) in [(true, "Units"), (true, ""), (false, "Units")] {
            let document = execute_request(json!({"op":"create_presentation","id":"waterfall-overlap","title":"Synthetic"})).unwrap();
            let spec = json!({"version":1,"preset":format!("water-fall/{variant}"),"title":"Synthetic",
                "layout":{"x":64,"y":144,"width":1152,"height":if titleless {424} else {512},"show_title":!titleless},
                "data":{"kind":"waterfall","unit":unit,"steps":[
                    {"label":"Start","value":10,"total":true},{"label":"Gain","value":20,"total":false},{"label":"End","value":30,"total":true}]}});
            let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"waterfall","spec":spec})).unwrap();
            let part = &inserted["document"]["deck"]["slides"][0]["elements"][0];
            let values = text_elements(part);
            if !unit.is_empty() { assert!(values.iter().any(|text| text["text"] == unit)); }
            let report = execute_request(json!({"op":"preflight_presentation","document":inserted["document"]})).unwrap();
            assert!(!report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "TEXT_OVERLAP"),
                "{variant}, titleless={titleless}, unit={unit}: {report}");
        }
    }
}

/// The panels as earlier versions drew them, which those of such a version stay when they are updated. `part_looks.rs` tests the present ones.
fn earlier_panels(spec: Value) -> aislide_core::Result<Value> {
    execute_request(json!({"op":"create_part","id":"p","spec":spec,"look":{"surface":"edge_line","radius":0}}))
}

/// The frame maps the 1152x424 content area at scale 1.0, so heading bands keep their authored 42px height.
fn panel_spec(before_label: &str, after_label: &str, row: &str) -> Value {
    json!({"version":1,"preset":"contrast/panels","title":"panels","layout":{"x":64,"y":144,"width":1152,"height":424,"show_title":false},
        "data":{"kind":"comparison_panels","panels":[
            {"label":before_label,"items":[{"text":row}]},
            {"label":after_label,"items":[{"text":row}]}]}})
}

/// The roundRect heading band of a panel: the shape whose height is 42px on the 512px canvas.
fn heading_bands(part: &Value) -> Vec<&Value> {
    part["children"].as_array().unwrap().iter().filter(|child| child["preset"] == "roundRect" && (child["height"].as_f64().unwrap() - 42.0).abs() < 0.5).collect()
}

#[test]
fn issue16_long_panel_headings_fit_without_shrinking() {
    for (before, after) in [("Before (until 2026-09-23)", "After (from 2026-09-23)"), ("旧（2026-09-23 より前）", "新（2026-09-23 から）")] {
        let part = earlier_panels(panel_spec(before, after, "Short row"))
            .unwrap_or_else(|error| panic!("{before}: a heading that fits the panel must not fail: {error}"));
        for label in [before, after] {
            let heading = part["children"].as_array().unwrap().iter().find(|child| child["text"] == label).unwrap_or_else(|| panic!("heading {label} missing"));
            assert_eq!(heading["font_size"], 18.0, "{label} keeps its 18px heading size");
        }
        let bands = heading_bands(&part);
        assert_eq!(bands.len(), 2, "one heading band per panel");
        for band in bands {
            assert!(band["width"].as_f64().unwrap() <= 480.0 + 0.5, "the band must stay inside the panel: {band}");
        }
    }
}

#[test]
fn issue16_the_issue_report_frame_also_succeeds() {
    // The frame from the report: 1152x512 with the title band removed.
    let mut spec = panel_spec("Before (until 2026-09-23)", "After (from 2026-09-23)", "Short row");
    spec["layout"]["height"] = json!(512);
    earlier_panels(spec).expect("the reported frame must succeed");
}

#[test]
fn issue16_short_panel_headings_keep_their_compact_band() {
    let part = earlier_panels(panel_spec("Before", "After", "Short row")).unwrap();
    let bands = heading_bands(&part);
    assert_eq!(bands.len(), 2);
    for band in bands { assert!((band["width"].as_f64().unwrap() - 216.0).abs() < 0.5, "a short heading keeps the 216px band: {band}"); }
}

#[test]
fn issue16_the_band_grows_with_the_heading() {
    let width = |label: &str| {
        let part = earlier_panels(panel_spec(label, label, "Short row")).unwrap();
        heading_bands(&part)[0]["width"].as_f64().unwrap()
    };
    let (short, medium, long) = (width("Before"), width("Before (until 2026-09-23)"), width("Quarterly operating review before"));
    assert!(short <= medium && medium <= long, "{short} {medium} {long}");
    assert!(medium > short, "a 25-character heading needs a wider band than a short one");
}

#[test]
fn issue16_errors_name_the_panel_and_the_field_that_does_not_fit() {
    let too_long = "A".repeat(64);
    let error = earlier_panels(panel_spec(&too_long, "After", "Short row")).unwrap_err().to_string();
    assert!(error.contains("panels[0].label"), "{error}");
    assert!(!error.contains("p-"), "no internal element id in the message: {error}");
    // Five rows leave 67px per row, so a long body cannot keep its fixed 28px size (the unframed part, as in the crowded-panels test).
    let crowded = "Repeated synthetic words. ".repeat(8);
    let rows = |long_at: Option<usize>| -> Vec<Value> { (0..5).map(|row| json!({"text": if Some(row) == long_at { crowded.as_str() } else { "Short row" }})).collect() };
    let spec = |first: Vec<Value>, second: Vec<Value>| json!({"version":1,"preset":"contrast/panels","title":"panels","data":{"kind":"comparison_panels","panels":[
        {"label":"Before","body_size":28,"items":first},{"label":"After","body_size":28,"items":second}]}});
    for present in [false, true] {
        let make = |spec: Value| if present { execute_request(json!({"op":"create_part","id":"p","spec":spec})) } else { earlier_panels(spec) };
        make(spec(rows(None), rows(None))).expect("short rows fit");
        let error = make(spec(rows(Some(2)), rows(None))).unwrap_err().to_string();
        assert!(error.contains("panels[0].items[2].text"), "the row, not the heading, is at fault: {error}");
        assert!(!error.contains("p-"), "{error}");
        let error = make(spec(rows(None), rows(Some(1)))).unwrap_err().to_string();
        assert!(error.contains("panels[1].items[1].text"), "{error}");
        assert!(error.contains("shorten") && error.contains("split"), "the message keeps its recovery advice: {error}");
    }
}

#[test]
fn issue16_heading_band_is_always_inside_the_panel_and_holds_the_text_on_one_line() {
    // The band is measured, so assert properties rather than character counts that depend on the installed font.
    let mut previous = 0.0;
    for label in ["Hi", "Before", "Before (until 2026-09-23)", "Quarterly operating review before", "Quarterly operating review before it", "旧（2026-09-23 より前）"] {
        let Ok(part) = earlier_panels(panel_spec(label, "After", "Short row")) else { continue };
        let band = heading_bands(&part)[0]["width"].as_f64().unwrap();
        assert!((216.0..=480.0).contains(&band), "{label}: the band {band} must stay between 216 and 480px");
        let text = part["children"].as_array().unwrap().iter().find(|child| child["text"] == label).unwrap();
        assert!((text["width"].as_f64().unwrap() - (band - 40.0)).abs() < 0.01, "{label}: the text box follows the band");
        assert_eq!(text["font_size"], 18.0, "{label}");
        if label.is_ascii() { assert!(band >= previous, "{label}: the band must not shrink as the heading grows ({band} < {previous})"); previous = band; }
    }
}

#[test]
fn issue16_a_heading_that_cannot_fit_is_rejected_at_its_field() {
    for label in ["A".repeat(64), "あ".repeat(40)] {
        let error = earlier_panels(panel_spec(&label, "After", "Short row")).unwrap_err().to_string();
        assert!(error.contains("panels[0].label"), "{error}");
        assert!(error.contains("shorten"), "{error}");
        assert!(!error.contains("p-"), "no element id: {error}");
    }

}

#[test]
fn pr21_small_panel_frames_report_public_field_in_floor_errors() {
    for (width, height) in [(576, 212), (288, 106)] {
        let mut spec = panel_spec("Before", "After", "Short row");
        spec["layout"]["width"] = json!(width);
        spec["layout"]["height"] = json!(height);
        let error = earlier_panels(spec).unwrap_err().to_string();
        assert!(error.contains("panels[0].label"), "{width}x{height}: {error}");
        assert!(error.contains("12px") && error.contains("shorten"), "{error}");
        assert!(!error.contains("p-"), "internal identity must not leak in the diagnostic: {error}");
    }
}

#[test]
fn map_labels_stay_on_the_canvas_at_the_supported_latitude_limits() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let maps: Vec<&Value> = catalog["presets"].as_array().unwrap().iter().filter(|entry| entry["example"]["data"]["kind"] == "map").collect();
    assert!(!maps.is_empty());
    for entry in maps {
        for latitude in [-85.0, -80.0, 0.0, 85.0] {
            let mut spec = entry["example"].clone();
            for point in spec["data"]["points"].as_array_mut().unwrap() { point["latitude"] = json!(latitude); }
            if let Err(error) = execute_request(json!({"op":"create_part","id":"map","spec":spec})) { panic!("{} at latitude {latitude}: {error}", entry["id"]); }
        }
    }
}

#[test]
fn issue99_matrix_labeled_declares_table_headers_rehomes_on_update_and_reports_dropped_settings() {
    let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
    let document = execute_request(json!({"op":"new_document","id":"issue99","deck":scene})).unwrap();
    for corner in ["", "観点"] {
        let mut spec = matrix_spec("matrix", "labeled");
        if !corner.is_empty() { spec["data"]["corner_label"] = json!(corner); }
        let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"mx","spec":spec})).unwrap();
        assert!(inserted.get("dropped_review").is_none(), "{inserted}");
        let table_id = inserted["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap()
            .iter().find(|child| child["type"] == "table").unwrap()["id"].as_str().unwrap().to_owned();
        assert_eq!(inserted["document"]["deck"]["slides"][0]["review"]["table_headers"][&table_id], "both", "corner={corner:?}");
        let report = execute_request(json!({"op":"check_accessibility","document":inserted["document"]})).unwrap();
        let table_issues: Vec<_> = report["issues"].as_array().unwrap().iter()
            .filter(|issue| issue["element_id"] == table_id).collect();
        if corner.is_empty() {
            assert_eq!(table_issues.len(), 1, "empty corner_label keeps Both and reports empty header rather than unknown: {table_issues:?}");
            assert_eq!(table_issues[0]["code"], "table_declared_header_empty");
        } else {
            assert!(table_issues.is_empty(), "corner={corner:?}: {table_issues:?}");
        }

        // Updating a cell generates a new table element ID and preserves the header setting automatically.
        spec["data"]["cells"][0][0] = json!("Updated");
        let updated = execute_request(json!({"op":"update_part","document":inserted["document"],"expected_revision":1,"slide_id":"slide","id":"mx","spec":spec})).unwrap();
        assert!(updated.get("dropped_review").is_none(), "{updated}");
        let new_table_id = updated["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap()
            .iter().find(|child| child["type"] == "table").unwrap()["id"].as_str().unwrap().to_owned();
        assert_ne!(new_table_id, table_id);
        assert_eq!(updated["document"]["deck"]["slides"][0]["review"]["table_headers"][&new_table_id], "both");
        assert!(updated["document"]["deck"]["slides"][0]["review"]["table_headers"].get(&table_id).is_none());

        // An explicit caller override (`first_row`) is preserved across updates rather than overwritten with the default `both`.
        let overridden = execute_request(json!({"op":"set_table_headers","document":updated["document"],"expected_revision":2,"slide_id":"slide","element_id":new_table_id,"policy":"first_row"})).unwrap();
        spec["data"]["cells"][1][1] = json!("Again");
        let kept_override = execute_request(json!({"op":"update_part","document":overridden["document"],"expected_revision":3,"slide_id":"slide","id":"mx","spec":spec})).unwrap();
        let third_table_id = kept_override["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap()
            .iter().find(|child| child["type"] == "table").unwrap()["id"].as_str().unwrap().to_owned();
        assert_eq!(kept_override["document"]["deck"]["slides"][0]["review"]["table_headers"][&third_table_id], "first_row");

        // Replacing the table preset with a non-table preset drops the table header setting and discloses it in `dropped_review`.
        let non_table = matrix_spec("matrix", "balanced");
        let dropped = execute_request(json!({"op":"update_part","document":kept_override["document"],"expected_revision":4,"slide_id":"slide","id":"mx","spec":non_table})).unwrap();
        let entries = dropped["dropped_review"].as_array().expect("dropped table header setting is disclosed");
        assert_eq!(entries.len(), 1, "{dropped}");
        assert_eq!((entries[0]["slide_id"].as_str(), entries[0]["part_id"].as_str(), entries[0]["element_id"].as_str(), entries[0]["kind"].as_str()),
            (Some("slide"), Some("mx"), Some(third_table_id.as_str()), Some("table_headers")));

        // `apply_slide_revision` with `UpdatePart` also forwards `dropped_review` rather than discarding it.
        let edits = json!([{"op":"update_part","id":"mx","spec":non_table}]);
        let preview = execute_request(json!({"op":"preview_slide_revision","document":kept_override["document"],"expected_revision":4,"expected_hash":kept_override["document"]["hash"],"slide_id":"slide","edits":edits})).unwrap();
        let rev_applied = execute_request(json!({"op":"apply_slide_revision","document":kept_override["document"],"expected_revision":4,"expected_hash":kept_override["document"]["hash"],"slide_id":"slide","edits":edits,"candidate_hash":preview["candidate_hash"]})).unwrap();
        assert_eq!(rev_applied["dropped_review"].as_array().map(Vec::len), Some(1), "{rev_applied}");
    }

    // A manual `both` table with an empty actual column header (`rows[0][1]`) or row header (`rows[1][0]`) still reports `table_declared_header_empty`.
    for bad_rows in [json!([["", "", "Col B"], ["Row 1", "a", "b"]]), json!([["", "Col A", "Col B"], ["", "a", "b"]])] {
        let mut manual = deck(json!({"type":"table","id":"t","x":40,"y":120,"width":600,"height":200,"rows":bad_rows,"font_size":18}));
        manual["slides"][0]["review"] = json!({"table_headers":{"t":"both"}});
        let manual_doc = execute_request(json!({"op":"new_document","id":"bad-both","deck":manual})).unwrap();
        let report = execute_request(json!({"op":"check_accessibility","document":manual_doc})).unwrap();
        assert!(report["issues"].as_array().unwrap().iter().any(|issue| issue["code"] == "table_declared_header_empty"), "{bad_rows}: {report}");
    }
}

#[test]
fn issue100_layoutless_and_updated_parts_reject_table_cell_overflow_with_cell_location_and_deficit() {
    // A row with more lines gets more height, so it takes 24 of them.
    let tall = ('A'..='X').map(String::from).collect::<Vec<_>>().join("\n");
    let overflowing_spec = || json!({"version":1,"preset":"matrix/labeled","title":"比較","data":{
        "kind":"matrix",
        "rows":["行 1","行 2","行 3","行 4"],
        "columns":["列 A","列 B","列 C"],
        "corner_label":"観点",
        "cells":[
            ["値 1A","値 1B","値 1C"],
            [tall,"値 2B","値 2C"],
            ["値 3A","値 3B","値 3C"],
            ["値 4A","値 4B","値 4C"]
        ]
    }});
    let direct_err = execute_request(json!({"op":"create_part","id":"mx","spec":overflowing_spec()})).unwrap_err().to_string();
    assert!(direct_err.contains("table[3,2] (cells[1][0])") && direct_err.contains("over by "), "{direct_err}");

    let mut with_layout = overflowing_spec();
    with_layout["layout"] = json!({"x":64,"y":144,"width":1152,"height":498,"show_title":true});
    let layout_err = execute_request(json!({"op":"create_part","id":"mx","spec":with_layout})).unwrap_err().to_string();
    assert!(layout_err.contains("does not fit without clipping (table[3,2] (cells[1][0])") && layout_err.contains("over by "), "{layout_err}");

    let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
    let document = execute_request(json!({"op":"new_document","id":"issue100","deck":scene})).unwrap();
    let add_err = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"mx","spec":overflowing_spec()})).unwrap_err().to_string();
    assert!(add_err.contains("table[3,2] (cells[1][0])") && add_err.contains("over by "), "{add_err}");

    // Updating a valid layoutless part (such as one created on a slide without `layout`) to overflowing cells rejects without mutating revision or content.
    let valid_spec = matrix_spec("matrix", "labeled");
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"mx","spec":valid_spec})).unwrap();
    let update_err = execute_request(json!({"op":"update_part","document":inserted["document"],"expected_revision":1,"slide_id":"slide","id":"mx","spec":overflowing_spec()})).unwrap_err().to_string();
    assert!(update_err.contains("table[3,2] (cells[1][0])") && update_err.contains("over by "), "{update_err}");
}

#[test]
fn issue111_chart_parts_accept_up_to_32_categories_preserve_all_points_and_render_cleanly() {
    let hourly_cats: Vec<String> = (0..24).map(|h| h.to_string()).collect();
    let mut hourly_vals = vec![10.0; 24];
    hourly_vals[14] = 95.0; // isolated single-hour peak
    let spec24 = json!({"version":1,"preset":"line-graph/balanced","title":"Hourly load (synthetic)",
        "data":{"kind":"chart","categories":hourly_cats,"series":[{"name":"Requests","values":hourly_vals}],"x_axis":"Hour","y_axis":"Count"}});
    let part24 = execute_request(json!({"op":"create_part","id":"hourly","spec":spec24})).unwrap();
    let chart = part24["children"].as_array().unwrap().iter().find(|c| c["type"] == "chart").unwrap();
    assert_eq!(chart["categories"].as_array().unwrap().len(), 24);
    assert_eq!(chart["series"][0]["values"][14], 95.0);
    let rendered = execute_request(json!({"op":"preview_presentation","document":execute_request(json!({"op":"new_document","id":"h24","deck":deck(part24.clone())})).unwrap(),"options":{"page_indices":[0]}})).unwrap();
    assert_eq!(rendered["pages"].as_array().unwrap().len(), 1);

    // Labeled (variant 2) ledger also fits 24 points cleanly in two columns without text overflow.
    let mut spec24_ledger = spec24.clone();
    spec24_ledger["preset"] = json!("line-graph/labeled");
    let ledger = execute_request(json!({"op":"create_part","id":"hourly-ledger","spec":spec24_ledger})).unwrap();
    let measured = execute_request(json!({"op":"measure_layout","deck":deck(ledger)})).unwrap();
    assert!(measured["issues"].as_array().unwrap().iter().all(|i| i["severity"] != "error"), "{measured}");

    // 32 categories succeeds; 33 categories and mismatched series lengths are rejected clearly.
    let cats32: Vec<String> = (0..32).map(|i| format!("P{i}")).collect();
    let vals32: Vec<f64> = (0..32).map(|i| (i * 3) as f64).collect();
    let spec32 = json!({"version":1,"preset":"vertical-bar-graph/balanced","title":"32 points (synthetic)",
        "data":{"kind":"chart","categories":cats32,"series":[{"name":"S1","values":vals32}]}});
    let part32 = execute_request(json!({"op":"create_part","id":"c32","spec":spec32})).unwrap();
    let chart32 = part32["children"].as_array().unwrap().iter().find(|c| c["type"] == "chart").unwrap();
    assert_eq!(chart32["categories"].as_array().unwrap().len(), 32);

    let cats33: Vec<String> = (0..33).map(|i| format!("P{i}")).collect();
    let vals33: Vec<f64> = vec![1.0; 33];
    let spec33 = json!({"version":1,"preset":"line-graph/balanced","title":"Too many",
        "data":{"kind":"chart","categories":cats33,"series":[{"name":"S1","values":vals33}]}});
    let err33 = execute_request(json!({"op":"create_part","id":"c33","spec":spec33})).unwrap_err().to_string();
    assert!(err33.contains("1-32"), "{err33}");

    let mismatch = json!({"version":1,"preset":"line-graph/balanced","title":"Mismatch",
        "data":{"kind":"chart","categories":["A","B","C"],"series":[{"name":"S1","values":[1.0,2.0]}]}});
    let err_m = execute_request(json!({"op":"create_part","id":"cm","spec":mismatch})).unwrap_err().to_string();
    assert!(err_m.contains("2") && err_m.contains("3"), "{err_m}");
}

/// A square PNG of noise, which does not compress: at 536 px a side it is about 860 KB, so two inline copies pass 2 MiB.
fn issue123_noise_png(seed: u32, side: u32) -> String {
    let mut state = seed;
    let pixels = (0..side * side * 3).map(|_| { state ^= state << 13; state ^= state >> 17; state ^= state << 5; state as u8 }).collect();
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_raw(side, side, pixels).unwrap().write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    STANDARD.encode(bytes.into_inner())
}

fn issue123_screenshot(base64: &str, label: &str) -> Value {
    json!({"version":1,"preset":"list-enumeration/screenshot-callouts","title":"Settings","data":{"kind":"screenshot_callouts",
        "image":{"base64":base64,"mime_type":"image/png","alt":"Synthetic settings screen"},
        "callouts":[{"x":0.25,"y":0.2,"label":label,"detail":"Turn the synthetic feature on."},{"x":0.7,"y":0.6,"label":"Save","detail":"Keep the change."}]}})
}

/// One slide per image, each with a screenshot part `shot-N` on slide `slide-N`.
fn issue123_document(images: &[String]) -> Value {
    let slides: Vec<Value> = (0..images.len()).map(|index| json!({"id":format!("slide-{index}"),"title":"Screens","background":"FFFFFF","notes":"Synthetic examples","elements":[]})).collect();
    let mut document = execute_request(json!({"op":"new_document","id":"screens","deck":{"version":1,"title":"Screens","width":1280,"height":720,"slides":slides}})).unwrap();
    for (index, image) in images.iter().enumerate() {
        let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":index,"slide_id":format!("slide-{index}"),"id":format!("shot-{index}"),"spec":issue123_screenshot(image, "Enable")})).unwrap();
        document = inserted["document"].clone();
    }
    document
}

fn issue123_provenance(base64: &Value) -> (Package, String, String) {
    let package = Package::open(STANDARD.decode(base64.as_str().unwrap()).unwrap()).unwrap();
    let path = package.parts().keys().find(|path| path.starts_with("customXml/aislide-provenance") && path.ends_with(".xml")).unwrap().clone();
    let xml = package.text(&path).unwrap().to_owned();
    (package, path, xml)
}

fn issue123_reference(base64: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("aislide-media:sha256:{:x}", Sha256::digest(STANDARD.decode(base64).unwrap()))
}

#[test]
fn issue123_part_images_that_slides_draw_are_stored_by_reference_and_reopen_managed() {
    let images = [issue123_noise_png(1, 536), issue123_noise_png(2, 536)];
    assert!(images.iter().all(|image| image.len() > 1_100_000));
    let document = issue123_document(&images);
    // Inline, the record held both screenshots a second time and the export failed with "provenance XML > 2 MiB".
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let (_, path, xml) = issue123_provenance(&exported["base64"]);
    assert!(xml.len() < 64 * 1024, "{path}: {} bytes", xml.len());
    for image in &images { assert!(xml.contains(&issue123_reference(image)) && !xml.contains(&image[..64])); }
    // Reopened, each definition has its image back, byte for byte, and both parts are still managed.
    let opened = execute_request(json!({"op":"open_presentation","id":"screens-open","base64":exported["base64"]})).unwrap();
    let reopened = &opened["document"];
    assert!(!opened["warnings"].to_string().contains("PART_METADATA_UNMANAGED"), "{}", opened["warnings"]);
    assert_eq!(reopened["parts"].as_array().unwrap().len(), 2);
    for (index, image) in images.iter().enumerate() {
        assert_eq!(reopened["parts"][index]["stale"], false);
        assert_eq!(reopened["parts"][index]["spec"]["data"]["image"]["base64"].as_str().unwrap(), image.as_str());
    }
    assert_eq!(execute_request(json!({"op":"export_presentation","document":reopened})).unwrap()["base64"], exported["base64"]);
    // update_part draws the part again from the restored image, and the new record refers to it again.
    let updated = execute_request(json!({"op":"update_part","document":reopened,"expected_revision":0,"slide_id":"slide-1","id":"shot-1","spec":issue123_screenshot(&images[1], "Turn on")})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let (_, _, xml) = issue123_provenance(&saved["base64"]);
    assert!(xml.contains("Turn on") && xml.contains(&issue123_reference(&images[1])) && xml.len() < 64 * 1024);
}

#[test]
fn issue123_inline_records_still_open_and_unmatched_references_leave_the_part_unmanaged() {
    let image = issue123_noise_png(3, 160);
    let exported = execute_request(json!({"op":"export_presentation","document":issue123_document(std::slice::from_ref(&image))})).unwrap();
    let (package, path, xml) = issue123_provenance(&exported["base64"]);
    let reference = issue123_reference(&image);
    assert!(xml.contains(&reference));
    let with_record = |record: String| {
        let mut entries = package.parts().clone();
        entries.insert(path.clone(), record.into_bytes());
        json!(STANDARD.encode(Package::from_parts(entries).unwrap().save().unwrap()))
    };
    // Files written before references keep the image inline; they open, export unchanged and update as before.
    let inline = with_record(xml.replace(&reference, &image));
    let opened = execute_request(json!({"op":"open_presentation","id":"inline-open","base64":inline})).unwrap();
    assert!(!opened["warnings"].to_string().contains("PART_METADATA_UNMANAGED"), "{}", opened["warnings"]);
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    assert_eq!(opened["document"]["parts"][0]["spec"]["data"]["image"]["base64"].as_str().unwrap(), image);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"], inline);
    let updated = execute_request(json!({"op":"update_part","document":opened["document"],"expected_revision":0,"slide_id":"slide-0","id":"shot-0","spec":issue123_screenshot(&image, "Turn on")})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let (_, _, rewritten) = issue123_provenance(&saved["base64"]);
    assert!(rewritten.contains("Turn on") && rewritten.contains(&reference) && !rewritten.contains(&image[..64]));
    // A reference that no image on the slides matches any more (the picture was replaced or recompressed in another editor) cannot be
    // drawn again: the part becomes unmanaged, its native geometry stays, and an unchanged export keeps the record as it was.
    let unmatched = with_record(xml.replace(&reference, &format!("aislide-media:sha256:{}", "0".repeat(64))));
    let opened = execute_request(json!({"op":"open_presentation","id":"unmatched-open","base64":unmatched})).unwrap();
    assert_eq!(opened["document"]["parts"].as_array().map_or(0, Vec::len), 0);
    assert_eq!(opened["document"]["deck"]["slides"][0]["elements"][0]["id"], "shot-0");
    let warnings = opened["warnings"].to_string();
    for detail in ["PART_METADATA_UNMANAGED", "parts[0]", "slide_id=slide-0", "element_id=shot-0", "spec.data.image.base64", "embedded media"] {
        assert!(warnings.contains(detail), "missing {detail}: {warnings}");
    }
    assert_eq!(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"], unmatched);
}

#[test]
fn issue123_oversized_records_name_the_largest_parts_and_clean_copies_do_not_stop_at_them() {
    let images = [issue123_noise_png(4, 536), issue123_noise_png(5, 536)];
    let document = issue123_document(&images);
    // Replacing each screenshot on its slide leaves the definitions stale, holding images that no slide draws, so they stay inline.
    let replacement = issue123_noise_png(6, 16);
    let operations: Vec<Value> = (0..2).map(|index| {
        let children = document["deck"]["slides"][index]["elements"][0]["children"].as_array().unwrap();
        let picture = children.iter().position(|child| child["type"] == "picture").unwrap();
        json!({"op":"replace","path":format!("/deck/slides/{index}/elements/0/children/{picture}/base64"),"value":replacement})
    }).collect();
    let changed = execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":2,"expected_hash":document["hash"],"operations":operations}})).unwrap();
    let changed = &changed["document"];
    assert!(changed["parts"].as_array().unwrap().iter().all(|part| part["stale"] == true), "{}", changed["parts"]);
    let error = execute_request(json!({"op":"export_presentation","document":changed})).unwrap_err().to_string();
    for detail in ["provenance XML > 2 MiB", "limit 2097152", "largest of 2 part definitions", "slide_id=slide-0, element_id=shot-0, preset=list-enumeration/screenshot-callouts: ", "slide_id=slide-1, element_id=shot-1", "detach_part", "export_clean_copy"] {
        assert!(error.contains(detail), "missing {detail}: {error}");
    }
    // A clean copy never keeps stale definitions, and removing custom XML drops every definition, so neither stops at the record that
    // the document itself cannot write.
    for (category, warning) in [("custom_xml", "removed"), ("comments", "2 stale managed part definition(s) were detached")] {
        let clean = execute_request(json!({"op":"export_clean_copy","document":changed,"options":{"new_document_id":"screens-clean","categories":[category],"confirmed":true}}))
            .unwrap_or_else(|error| panic!("{category}: {error}"));
        assert_eq!(clean["document"]["parts"].as_array().map_or(0, Vec::len), 0, "{category}");
        assert!(clean["warnings"].to_string().contains(warning), "{category}: {}", clean["warnings"]);
        let reopened = execute_request(json!({"op":"open_presentation","id":"screens-clean-open","base64":clean["base64"]})).unwrap();
        assert_eq!(reopened["document"]["deck"]["slides"][1]["elements"][0]["id"], "shot-1", "{category}");
    }
    // Detaching the largest definitions, as the error suggests, lets the presentation export.
    let detached = execute_request(json!({"op":"detach_part","document":changed,"expected_revision":3,"slide_id":"slide-0","id":"shot-0"})).unwrap();
    assert!(execute_request(json!({"op":"export_presentation","document":detached["document"]})).is_ok());
}

/// The base64 of the pictures that the element `id` on the first slide of `document` draws.
fn issue123_pictures(document: &Value, id: &str) -> Vec<Value> {
    let element = document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap();
    element["children"].as_array().unwrap().iter().filter(|child| child["type"] == "picture").map(|child| child["base64"].clone()).collect()
}

/// The presentation `base64` with `edit` applied to its package parts, as another editor might change it.
fn issue123_edited(base64: &Value, edit: impl FnOnce(&mut std::collections::BTreeMap<String, Vec<u8>>)) -> Value {
    let mut entries = Package::open(STANDARD.decode(base64.as_str().unwrap()).unwrap()).unwrap().parts().clone();
    edit(&mut entries);
    json!(STANDARD.encode(Package::from_parts(entries).unwrap().save().unwrap()))
}

/// A guided presentation that keeps its creation record (notes `summary`): one slide `screen`, whose screenshot part is `guided-part-1`.
fn issue123_guided(image: &str) -> Value {
    issue147_guided(&[("screen", "Review the evidence before proceeding.", image)])
}

/// The same with one slide for each of `screens`: its ID, its headline and its screenshot.
fn issue147_guided(screens: &[(&str, &str, &str)]) -> Value {
    let slides: Vec<Value> = screens.iter().map(|(id, headline, image)| json!({"id":id,"section":"Exposure","headline":headline,"sentence_form":"causal","pattern_id":"native-part","question":"Which exposure should be addressed first?","parent_message":"governing","transition":"because","parallel_basis":"exposure",
        "part":issue123_screenshot(image, "Enable"),"support":[{"clause":headline,"body_paths":["/data"],"evidence_ids":["source-a"]}],"numbers":[]})).collect();
    let input = json!({"version":1,"profile_id":"status-report","title":"Source-bound briefing","audience":"Decision owners","purpose":"Choose the first remediation step","governing_message":"We should prioritize the highest measured exposure.","language":"en","authoring":{"ledger_notes":"summary"},
        "evidence":[{"id":"source-a","kind":"source","reference":"Provided synthetic test fixture, not factual business data","statement":"The fixture values are 12 and 24."}],
        "slides":slides});
    let created = execute_request(json!({"op":"create_guided_presentation","id":"guided-screens","input":input})).unwrap();
    assert!(created["document"].is_object(), "{}", created["review"]);
    created["document"].clone()
}

#[test]
fn issue123_references_match_only_pictures_that_a_slide_embeds() {
    let image = issue123_noise_png(7, 160);
    let exported = execute_request(json!({"op":"export_presentation","document":issue123_document(std::slice::from_ref(&image))})).unwrap();
    let (package, _, xml) = issue123_provenance(&exported["base64"]);
    assert!(xml.contains(&issue123_reference(&image)));
    // Another editor points the slide's picture at new media and leaves the old relationship and media in the package. The slide no longer
    // draws the old picture, so the reference does not match it, and the part leaves management as when the media is gone.
    let slide = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
    assert_eq!(slide.matches("r:embed=\"").count(), 1, "{slide}");
    let id = slide.split("r:embed=\"").nth(1).unwrap().split('"').next().unwrap().to_owned();
    let relations = package.text("ppt/slides/_rels/slide1.xml.rels").unwrap().to_owned();
    assert!(relations.contains(&format!("Id=\"{id}\"")), "{relations}");
    let replacement = issue123_noise_png(8, 16);
    let replaced = issue123_edited(&exported["base64"], |entries| {
        entries.insert("ppt/slides/slide1.xml".into(), slide.replace(&format!("r:embed=\"{id}\""), "r:embed=\"rIdReplaced\"").into_bytes());
        entries.insert("ppt/slides/_rels/slide1.xml.rels".into(), relations.replace("</Relationships>", "<Relationship Id=\"rIdReplaced\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/replaced.png\"/></Relationships>").into_bytes());
        entries.insert("ppt/media/replaced.png".into(), STANDARD.decode(&replacement).unwrap());
    });
    let opened = execute_request(json!({"op":"open_presentation","id":"replaced-open","base64":replaced})).unwrap();
    assert_eq!(opened["document"]["parts"].as_array().map_or(0, Vec::len), 0, "{}", opened["document"]["parts"]);
    let warnings = opened["warnings"].to_string();
    assert!(warnings.contains("PART_METADATA_UNMANAGED parts[0]") && warnings.contains("spec.data.image.base64"), "{warnings}");
    assert_eq!(issue123_pictures(&opened["document"], "shot-0"), [json!(replacement)]);
}

#[test]
fn issue123_guided_record_slide_parts_store_images_by_reference_and_drop_unmatched_ones() {
    let image = issue123_noise_png(9, 360);
    let document = issue123_guided(&image);
    assert_eq!(document["guided_record"]["input"]["slides"][0]["part"]["data"]["image"]["base64"].as_str().unwrap(), image);
    // The creation record's copy of the part definition refers to the picture that the slide draws, as the definition does, instead of
    // holding the screenshot inline a second time.
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let (package, _, xml) = issue123_provenance(&exported["base64"]);
    assert!(xml.len() < 64 * 1024, "{} bytes", xml.len());
    assert_eq!(xml.matches(&issue123_reference(&image)).count(), 2);
    assert!(!xml.contains(&image[..64]));
    // Reopened, the record has the image back and equals the record that creation stored; an unchanged export writes the same bytes.
    let opened = execute_request(json!({"op":"open_presentation","id":"guided-open","base64":exported["base64"]})).unwrap();
    assert!(!opened["warnings"].to_string().contains("PART_METADATA_UNMANAGED"), "{}", opened["warnings"]);
    assert_eq!(opened["document"]["guided_record"], document["guided_record"]);
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"], exported["base64"]);
    // Once another editor replaces the picture, neither copy can be drawn again: the definition leaves management and the record keeps the
    // slide without its part, each with a warning, while an unchanged export keeps the file as it was.
    let drawn = STANDARD.decode(&image).unwrap();
    let media = package.parts().iter().find(|(name, bytes)| name.starts_with("ppt/media/") && **bytes == drawn).unwrap().0.clone();
    let replacement = issue123_noise_png(10, 16);
    let replaced = issue123_edited(&exported["base64"], |entries| { entries.insert(media, STANDARD.decode(&replacement).unwrap()); });
    let opened = execute_request(json!({"op":"open_presentation","id":"guided-replaced","base64":replaced})).unwrap();
    let reopened = &opened["document"];
    assert_eq!(reopened["parts"].as_array().map_or(0, Vec::len), 0);
    assert!(reopened["guided_record"]["input"]["slides"][0]["part"].is_null(), "{}", reopened["guided_record"]);
    assert_eq!(reopened["guided_record"]["input"]["evidence"], document["guided_record"]["input"]["evidence"]);
    let warnings = opened["warnings"].to_string();
    for detail in ["PART_METADATA_UNMANAGED parts[0]", "PART_METADATA_UNMANAGED guided_record.input.slides[0] (slide_id=screen): part.data.image.base64", "the creation record keeps this slide without its part definition"] {
        assert!(warnings.contains(detail), "missing {detail}: {warnings}");
    }
    assert_eq!(issue123_pictures(reopened, "guided-part-1"), [json!(replacement)]);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":reopened})).unwrap()["base64"], replaced);
}

#[test]
fn issue123_opening_puts_part_images_back_only_within_what_the_capacity_profile_leaves() {
    // The legacy profile allows a 2 MiB document. The deck holds this screenshot twice (on the slide and in the definition) within it, but
    // reopened, the archive kept as origin holds it a third time. The definition leaves management instead of the presentation failing to
    // open; the default profile has room and keeps it managed.
    let image = issue123_noise_png(11, 440);
    let document = issue123_document(std::slice::from_ref(&image));
    let exported = execute_request(json!({"op":"export_presentation","document":document,"capacity_profile":"legacy"})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"legacy-open","base64":exported["base64"],"capacity_profile":"legacy"})).unwrap();
    assert_eq!(opened["document"]["parts"].as_array().map_or(0, Vec::len), 0);
    let warnings = opened["warnings"].to_string();
    for detail in ["PART_METADATA_UNMANAGED parts[0]", "spec.data.image.base64", "capacity profile"] { assert!(warnings.contains(detail), "missing {detail}: {warnings}"); }
    assert_eq!(issue123_pictures(&opened["document"], "shot-0"), [json!(image)]);
    // An unchanged export in the same profile keeps the file as it was.
    assert_eq!(execute_request(json!({"op":"export_presentation","document":opened["document"],"capacity_profile":"legacy"})).unwrap()["base64"], exported["base64"]);
    let opened = execute_request(json!({"op":"open_presentation","id":"large-open","base64":exported["base64"]})).unwrap();
    assert!(!opened["warnings"].to_string().contains("PART_METADATA_UNMANAGED"), "{}", opened["warnings"]);
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    assert_eq!(opened["document"]["parts"][0]["spec"]["data"]["image"]["base64"].as_str().unwrap(), image);
}

#[test]
fn issue123_clean_copies_leave_out_the_creation_record_parts_of_stale_slides_from_the_start() {
    let image = issue123_noise_png(12, 450);
    let document = issue123_guided(&image);
    // A large table source, and another picture on the slide: the definition is stale, and the screenshot that no slide draws any more is
    // inline again in the definition and in the creation record, so the presentation cannot write its record.
    let row = vec!["x".repeat(137); 32].join(",");
    let csv = std::iter::once((0..32).map(|column| format!("c{column}")).collect::<Vec<_>>().join(",")).chain(std::iter::repeat(row).take(250)).collect::<Vec<_>>().join("\n");
    let source = execute_request(json!({"op":"ingest","input":{"name":"synthetic.csv","format":"csv","base64":STANDARD.encode(csv)}})).unwrap();
    let elements = document["deck"]["slides"][0]["elements"].as_array().unwrap();
    let part = elements.iter().position(|element| element["id"] == "guided-part-1").unwrap();
    let picture = elements[part]["children"].as_array().unwrap().iter().position(|child| child["type"] == "picture").unwrap();
    let operations = json!([{"op":"add","path":"/sources/-","value":source},{"op":"replace","path":format!("/deck/slides/0/elements/{part}/children/{picture}/base64"),"value":issue123_noise_png(13, 16)}]);
    let changed = execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}})).unwrap();
    let changed = &changed["document"];
    assert_eq!(changed["parts"][0]["stale"], true);
    let error = execute_request(json!({"op":"export_presentation","document":changed})).unwrap_err().to_string();
    assert!(error.contains("provenance XML > 2 MiB"), "{error}");
    // Leaving out the stale definition alone is not enough: the creation record keeps its own inline copy of the screenshot.
    let detached = execute_request(json!({"op":"detach_part","document":changed,"expected_revision":changed["revision"],"slide_id":"screen","id":"guided-part-1"})).unwrap();
    let error = execute_request(json!({"op":"export_presentation","document":detached["document"]})).unwrap_err().to_string();
    for detail in ["provenance XML > 2 MiB", "largest of 0 part definitions: none", "other metadata: guided_record "] { assert!(error.contains(detail), "missing {detail}: {error}"); }
    // A clean copy that keeps the source and the record detaches the stale definition and the record's part of its slide. The export that
    // it starts from already leaves both out, so the record that the document cannot write does not stop it.
    let clean = execute_request(json!({"op":"export_clean_copy","document":changed,"options":{"new_document_id":"guided-clean","categories":["comments"],"confirmed":true}})).unwrap();
    assert_eq!(clean["document"]["parts"].as_array().map_or(0, Vec::len), 0);
    assert!(clean["document"]["guided_record"]["input"]["slides"][0]["part"].is_null(), "{}", clean["document"]["guided_record"]);
    assert_eq!(clean["document"]["sources"].as_array().map_or(0, Vec::len), 1);
    assert!(clean["warnings"].to_string().contains("1 stale managed part definition(s) were detached"), "{}", clean["warnings"]);
}

#[test]
fn issue123_clean_copies_do_not_keep_definitions_that_opening_left_out() {
    // Another editor replaced the screenshot, so opening leaves the definition, and the creation record's part, out of the document. An
    // unchanged export keeps the file as it was, record included. A clean copy writes the record again, without that pre-edit text, even
    // when it removes nothing else: comments when there are none, or custom XML while the creation record keeps the provenance part.
    let replaced = |document: Value, replacement: &str| {
        let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        let (package, _, xml) = issue123_provenance(&exported["base64"]);
        assert!(xml.contains("list-enumeration/screenshot-callouts") && xml.contains("aislide-media:sha256:"));
        let picture = package.parts().iter().find(|(name, _)| name.starts_with("ppt/media/")).unwrap().0.clone();
        issue123_edited(&exported["base64"], |entries| { entries.insert(picture, STANDARD.decode(replacement).unwrap()); })
    };
    let cases = [
        ("comments", replaced(issue123_document(&[issue123_noise_png(14, 120)]), &issue123_noise_png(15, 16))),
        ("custom_xml", replaced(issue123_guided(&issue123_noise_png(16, 120)), &issue123_noise_png(17, 16))),
    ];
    for (category, base64) in cases {
        let opened = execute_request(json!({"op":"open_presentation","id":"replaced-open","base64":base64})).unwrap();
        assert_eq!(opened["document"]["parts"].as_array().map_or(0, Vec::len), 0, "{category}");
        assert!(opened["warnings"].to_string().contains("PART_METADATA_UNMANAGED parts[0]"), "{category}: {}", opened["warnings"]);
        assert_eq!(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"], base64, "{category}");
        let clean = execute_request(json!({"op":"export_clean_copy","document":opened["document"],"options":{"new_document_id":"replaced-clean","categories":[category],"confirmed":true}})).unwrap();
        let (_, _, xml) = issue123_provenance(&clean["base64"]);
        assert!(!xml.contains("list-enumeration/screenshot-callouts") && !xml.contains("aislide-media:sha256:") && !xml.contains("Turn the synthetic feature on."), "{category}: {xml}");
        assert_eq!(xml.contains("Source-bound briefing"), category == "custom_xml", "{category}: {xml}");
        let reopened = execute_request(json!({"op":"open_presentation","id":"replaced-clean-open","base64":clean["base64"]})).unwrap();
        assert!(!reopened["warnings"].to_string().contains("PART_METADATA_UNMANAGED"), "{category}: {}", reopened["warnings"]);
    }
}

/// Issue #147: the limit of the creation record counted the pictures of parts as base64. One picture of 800 KB, or one of 700 KB on two
/// slides, was refused, although a saved file keeps only a reference to each.
#[test]
fn issue147_guided_decks_take_large_and_repeated_pictures_and_can_be_saved_without_their_slides() {
    let (large, shared) = (issue123_noise_png(21, 520), issue123_noise_png(22, 480));
    assert!(large.len() > 1024 * 1024 && shared.len() * 2 > 1024 * 1024);
    let document = issue147_guided(&[("large", "Review the first screen before proceeding.", &large), ("one", "Review the second screen before proceeding.", &shared), ("two", "Review the third screen before proceeding.", &shared), ("small", "Review the last screen before proceeding.", &issue123_noise_png(23, 32))]);
    let slides = document["guided_record"]["input"]["slides"].as_array().unwrap();
    assert!(slides[0]["part"]["data"]["image"]["base64"] == large.as_str() && slides[2]["part"]["data"]["image"]["base64"] == shared.as_str());
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let (_, _, xml) = issue123_provenance(&exported["base64"]);
    assert!(xml.len() < 128 * 1024, "{} bytes", xml.len());
    let opened = execute_request(json!({"op":"open_presentation","id":"large-open","base64":exported["base64"]})).unwrap();
    assert!(!opened["warnings"].to_string().contains("PART_METADATA_UNMANAGED"), "{}", opened["warnings"]);
    assert!(opened["document"]["guided_record"] == document["guided_record"]);
    assert!(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"] == exported["base64"]);
    // Without the first three slides nothing draws their pictures any more. The record has no room for them, and the presentation is saved
    // without the two that take most; what fits stays.
    let remaining = |document: &Value| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
        {"op":"remove","path":"/deck/slides/2"},{"op":"remove","path":"/deck/slides/1"},{"op":"remove","path":"/deck/slides/0"}]}})).unwrap()["document"].clone();
    for document in [&document, &opened["document"]] {
        let exported = execute_request(json!({"op":"export_presentation","document":remaining(document)})).unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"remaining-open","base64":exported["base64"]})).unwrap();
        let slides = opened["document"]["guided_record"]["input"]["slides"].as_array().unwrap();
        assert_eq!(slides.iter().map(|slide| slide["part"].is_object()).collect::<Vec<bool>>(), [false, false, true, true]);
        let warnings = opened["warnings"].to_string();
        assert!(warnings.contains("guided_record.input.slides[0] (slide_id=large)") && warnings.contains("guided_record.input.slides[1] (slide_id=one)") && !warnings.contains("guided_record.input.slides[2]"), "{warnings}");
        assert!(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"] == exported["base64"]);
    }
}

/// Issue #163: a title or subtitle that does not fit was refused with the ID of a text box that only AISlide knows and with advice about the
/// labels and the number of items ("part text part-…-1 does not fit at 12px; shorten the label or reduce item count").
#[test]
fn issue163_a_title_or_subtitle_that_does_not_fit_is_named_by_its_field() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let presets = catalog["presets"].as_array().unwrap();
    assert!(presets.len() > 100);
    let mut refused = [0, 0];
    let mut unclear = Vec::new();
    for preset in presets {
        let lines = "First line\nsecond line\nthird line".to_owned();
        for (field, text) in [("title", "あ".repeat(80)), ("title", lines.clone()), ("subtitle", "あ".repeat(120)), ("subtitle", lines)] {
            let mut spec = preset["example"].clone();
            spec[field] = json!(text);
            let Err(error) = execute_request(json!({"op":"create_part","id":"figure","spec":spec})) else { continue; };
            let message = error.to_string();
            // Some presets allow a title of one line only and say that instead.
            if message.contains("must be one line") { continue; }
            let named = message.contains(&format!("/{field}")) || message.contains(&format!("{field}: measured"));
            if !named || !message.contains("shorten") || message.contains("part text") || message.contains("item count") { unclear.push(format!("{}: {field}: {message}", preset["id"])); }
            refused[usize::from(field == "subtitle")] += 1;
        }
    }
    assert!(unclear.is_empty(), "{unclear:#?}");
    assert!(refused[0] > 100 && refused[1] > 100, "{refused:?}");
    // In a part that is too small for its title, a shorter title does not help.
    let mut small = presets.iter().find(|preset| preset["id"] == "list/rows").unwrap()["example"].clone();
    small["layout"] = json!({"x":64,"y":144,"width":240,"height":80});
    let message = execute_request(json!({"op":"create_part","id":"figure","spec":small})).unwrap_err().to_string();
    assert!(message.contains("at /title does not fit at 12px") && message.contains("enlarge the part"), "{message}");
    // One that is longer than a part takes is named as well.
    for (field, length) in [("title", 81), ("subtitle", 121)] {
        let mut spec = presets[0]["example"].clone();
        spec[field] = json!("a".repeat(length));
        let message = execute_request(json!({"op":"create_part","id":"figure","spec":spec})).unwrap_err().to_string();
        assert!(message.contains(&format!("part {field}: text exceeds {} characters", length - 1)), "{message}");
    }
}
