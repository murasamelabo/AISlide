use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

/// The deck of the sample report as versions made it in which a report could be without a design.
fn sample() -> Value { serde_json::from_str(include_str!("fixtures/deck-without-design.json")).unwrap() }

#[test]
fn presentation_setup_applies_design_and_fonts_before_first_revision() {
    let defaults = execute_request(json!({"op":"design_defaults"})).unwrap();
    let mut theme = defaults["theme"].clone(); theme["colors"]["accent1"] = json!("126C72");
    let document = execute_request(json!({"op":"create_presentation","id":"setup-test","title":"Synthetic technical deck","setup":{"design_preset":"minimal","theme":theme,"font_family":"Noto Sans CJK JP"}})).unwrap();
    assert_eq!(document["revision"], 0);
    assert_eq!(document["deck"]["slides"].as_array().unwrap().len(), 1);
    assert!(document["deck"]["slides"][0]["elements"].as_array().unwrap().is_empty());
    for field in ["major", "minor", "east_asian", "complex_script"] { assert_eq!(document["deck"]["design"]["theme"]["fonts"][field], "Noto Sans CJK JP"); }
    assert_eq!(document["deck"]["design"]["theme"]["colors"]["accent1"], "126C72");
    assert_eq!(document["deck"]["slides"][0]["layout_id"], "preset-blank");
    let before = execute_request(json!({"op":"create_presentation","id":"legacy-setup","title":"Legacy"})).unwrap();
    assert_eq!(before, execute_request(json!({"op":"create_presentation","id":"legacy-setup","title":"Legacy","setup":{}})).unwrap());
    for setup in [json!({"design_preset":"missing"}), json!({"font_family":""}), json!({"font_family":"bad\nfont"}), json!({"unknown":true})] {
        assert!(execute_request(json!({"op":"create_presentation","id":"bad-setup","title":"Synthetic","setup":setup})).is_err());
    }
}

/// The words of a layout stand for the content to come. Those that stay on a slide are reported, as they show in the presentation.
#[test]
fn sample_texts_that_stay_on_a_slide_are_reported() {
    let document = execute_request(json!({"op":"create_presentation","id":"samples","title":"Samples","setup":{"design_preset":"trust"}})).unwrap();
    let document = execute_request(json!({"op":"edit_slides","document":document,"expected_revision":0,"operations":[{"op":"insert","id":"results","title":"Results","layout_id":"preset-title-content"}]})).unwrap()["document"].clone();
    let left = |document: &Value| execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[1]}})).unwrap()["findings"].as_array().unwrap().iter()
        .filter(|finding| finding["code"] == "SAMPLE_TEXT").map(|finding| (finding["severity"].clone(), finding["element_ids"].clone())).collect::<Vec<_>>();
    let body = document["deck"]["slides"][1]["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "body").unwrap();
    assert_eq!(left(&document), [(json!("warning"), json!([body["id"]]))], "the title has its words");
    for text in ["Orders grew in every region", ""] {
        let filled = execute_request(json!({"op":"replace_text_content","document":document,"expected_revision":document["revision"],"slide_id":"results","id":body["id"],"text":text})).unwrap()["document"].clone();
        assert_eq!(left(&filled), [], "{text:?}");
    }
}

#[test]
fn design_presets_define_native_layouts_typography_and_spacing() {
    let presets = execute_request(json!({"op":"design_presets"})).unwrap();
    let presets = presets.as_array().unwrap();
    assert_eq!(presets.len(), 7);
    let mut signatures = std::collections::BTreeSet::new();
    for preset in presets {
        let design = preset["design"].clone();
        assert_eq!(design["masters"].as_array().unwrap().len(), 1);
        assert_eq!(design["layouts"].as_array().unwrap().len(), 21);
        assert!(preset["rules"]["margin"].as_f64().unwrap() >= 48.0);
        assert!(preset["rules"]["gutter"].as_f64().unwrap() >= 32.0);
        assert!(!design["theme"]["fonts"]["major"].as_str().unwrap().is_empty());
        let deck = execute_request(json!({"op":"update_design","deck":sample(),"design":design})).unwrap();
        execute_request(json!({"op":"validate","deck":deck})).unwrap();
        signatures.insert(preset["design"].to_string());
        let frames = preset["rules"]["regions"].as_array().unwrap();
        assert!(frames.iter().any(|frame| frame["layout_id"] == "preset-visual-content"));
        for frame in frames {
            assert!(frame["width"].as_f64().unwrap() > 0.0);
            assert!(frame["height"].as_f64().unwrap() > 0.0);
        }
    }
    assert_eq!(signatures.len(), 7);
}

#[test]
fn design_presets_preserve_content_and_replace_only_the_preset_templates() {
    let original = sample();
    let mut current = original.clone();
    for id in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
        current = execute_request(json!({"op":"apply_design_preset","deck":current,"preset_id":id})).unwrap();
        assert_eq!(current["slides"].as_array().unwrap().len(), original["slides"].as_array().unwrap().len());
        for (before, after) in original["slides"].as_array().unwrap().iter().zip(current["slides"].as_array().unwrap()) {
            assert_eq!(before["title"], after["title"]);
            assert_eq!(before["notes"], after["notes"]);
            let text = |slide: &Value| slide["elements"].as_array().unwrap().iter().map(|entry| (&entry["id"], &entry["text"])).map(|(id, text)| json!([id, text])).collect::<Vec<_>>();
            assert_eq!(text(before), text(after));
        }
        // The master and layouts that every new deck starts with go, because nothing was changed on them and no slide needs them.
        assert_eq!(current["design"]["masters"].as_array().unwrap().len(), 1);
        assert_eq!(current["design"]["layouts"].as_array().unwrap().len(), 21);
        assert_eq!(current["design"]["masters"][0]["id"], "preset-master");
    }
    assert!(execute_request(json!({"op":"apply_design_preset","deck":original,"preset_id":"unknown"})).is_err());
}

#[test]
fn design_presets_retain_user_added_master_elements_and_layouts() {
    let mut deck = execute_request(json!({"op":"apply_design_preset","deck":sample(),"preset_id":"public"})).unwrap();
    let custom = json!({"type":"text","id":"company-note","x":64,"y":650,"width":700,"height":30,"text":"Retained company text","font_size":14,"color":"@dk1","bold":false});
    deck["design"]["masters"][0]["elements"].as_array_mut().unwrap().push(custom.clone());
    deck["design"]["layouts"].as_array_mut().unwrap().push(json!({"id":"company-layout","name":"Company layout","master_id":"preset-master","background":null,"elements":[custom.clone()]}));
    let updated = execute_request(json!({"op":"apply_design_preset","deck":deck,"preset_id":"minimal"})).unwrap();
    assert!(updated["design"]["masters"][0]["elements"].as_array().unwrap().iter().any(|element| element["id"] == custom["id"] && element["text"] == custom["text"]));
    assert!(updated["design"]["layouts"].as_array().unwrap().iter().any(|layout| layout["id"] == "company-layout"));
}

#[test]
fn design_presets_reject_foreign_ids_and_modified_templates() {
    let mut deck = sample();
    let mut design = execute_request(json!({"op":"design_defaults"})).unwrap();
    design["masters"][0]["id"] = json!("preset-master");
    for layout in design["layouts"].as_array_mut().unwrap() { layout["master_id"] = json!("preset-master"); }
    deck["design"] = design;
    assert!(execute_request(json!({"op":"apply_design_preset","deck":deck,"preset_id":"public"})).is_err());
    let mut deck = execute_request(json!({"op":"apply_design_preset","deck":sample(),"preset_id":"public"})).unwrap();
    let cover = deck["design"]["layouts"].as_array_mut().unwrap().iter_mut().find(|layout| layout["id"] == "preset-cover").unwrap();
    cover["elements"][0]["text"] = json!("Custom master title");
    assert!(execute_request(json!({"op":"apply_design_preset","deck":deck,"preset_id":"minimal"})).is_err());
}

#[test]
fn design_presets_remove_previous_style_artwork_on_every_switch() {
    let ids = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];
    for source in ids {
        let previous = execute_request(json!({"op":"apply_design_preset","deck":sample(),"preset_id":source})).unwrap();
        for target in ids {
            let actual = execute_request(json!({"op":"apply_design_preset","deck":previous,"preset_id":target})).unwrap();
            let expected = execute_request(json!({"op":"apply_design_preset","deck":sample(),"preset_id":target})).unwrap();
            assert_eq!(actual["design"], expected["design"], "{source} -> {target}");
        }
    }
}

#[test]
fn design_presets_reject_capacity_before_appending_templates() {
    let mut deck = sample();
    let mut design = execute_request(json!({"op":"design_defaults"})).unwrap();
    for index in 1..8 {
        design["masters"].as_array_mut().unwrap().push(json!({"id":format!("company-{index}"),"name":"Company master","background":"@lt1","elements":[]}));
        design["layouts"].as_array_mut().unwrap().push(json!({"id":format!("company-layout-{index}"),"name":"Company layout","master_id":format!("company-{index}"),"background":null,"elements":[]}));
    }
    deck["design"] = design;
    let fitted = execute_request(json!({"op":"apply_design_preset","deck":deck,"preset_id":"public"})).unwrap();
    assert_eq!(fitted["design"]["masters"].as_array().unwrap().len(), 8, "the untouched starter master makes room for the preset");
    deck["design"]["masters"][0]["name"] = json!("Own master");
    let error = execute_request(json!({"op":"apply_design_preset","deck":deck,"preset_id":"public"})).unwrap_err();
    assert!(error.to_string().contains("capacity"));
}

#[test]
fn a_preset_replaces_the_starter_master_only_when_nobody_uses_it() {
    let apply = |deck: &Value| execute_request(json!({"op":"apply_design_preset","deck":deck,"preset_id":"minimal"})).unwrap();
    let ids = |deck: &Value| deck["design"]["masters"].as_array().unwrap().iter().map(|master| master["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let new = execute_request(json!({"op":"create_presentation","id":"starter","title":"Starter","setup":{"design_preset":"none"}})).unwrap()["deck"].clone();
    assert_eq!(ids(&apply(&new)), ["preset-master"]);
    let mut edited = new.clone();
    edited["design"]["masters"][0]["background"] = json!("@lt2");
    let mut extended = new.clone();
    extended["design"]["layouts"].as_array_mut().unwrap().push(json!({"id":"own","name":"Own layout","master_id":"master-1","background":null,"elements":[]}));
    for (deck, what) in [(edited, "a master with another page color"), (extended, "a layout of the user on it")] {
        let after = apply(&deck);
        assert_eq!(ids(&after), ["master-1", "preset-master"], "{what} is kept");
        assert_eq!(after["slides"][0]["layout_id"], "preset-blank");
    }
}

#[test]
fn native_masters_layouts_and_theme_are_editable_package_parts() {
    let mut design = execute_request(json!({"op":"design_defaults"})).unwrap();
    design["theme"]["name"] = json!("Company theme");
    design["theme"]["colors"]["accent1"] = json!("B53055");
    design["theme"]["fonts"]["major"] = json!("Arial");
    design["masters"][0]["elements"] = json!([{"type":"text","id":"company-footer","x":64,"y":665,"width":700,"height":30,"text":"Company master","font_size":14,"color":"@accent1","bold":false}]);
    let deck = execute_request(json!({"op":"update_design","deck":sample(),"design":design})).unwrap();
    let deck = execute_request(json!({"op":"assign_layout","deck":deck,"slide_id":"s1","layout_id":"title-content"})).unwrap();
    let exported = execute_request(json!({"op":"export","deck":deck})).unwrap();
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert!(package.text("ppt/slideMasters/slideMaster1.xml").unwrap().contains("Company master"));
    assert!(package.parts().keys().filter(|name| name.starts_with("ppt/slideLayouts/slideLayout") && name.ends_with(".xml")).count() >= 4);
    let theme = package.text("ppt/theme/theme1.xml").unwrap();
    assert!(theme.contains("B53055")); assert!(theme.contains("Arial"));
    assert!(package.text("ppt/slides/slide1.xml").unwrap().contains("<p:ph"));
    assert!(package.text("ppt/slides/_rels/slide1.xml.rels").unwrap().contains("../slideLayouts/slideLayout2.xml"));
}

#[test]
fn layout_geometry_and_theme_binding_propagate_without_changing_text() {
    let design = execute_request(json!({"op":"design_defaults"})).unwrap();
    let deck = execute_request(json!({"op":"update_design","deck":sample(),"design":design})).unwrap();
    let mut deck = execute_request(json!({"op":"assign_layout","deck":deck,"slide_id":"s1","layout_id":"title-content"})).unwrap();
    let text = deck["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "title").unwrap()["text"].clone();
    let mut design = deck["design"].clone();
    design["layouts"][1]["elements"][0]["x"] = json!(120);
    design["theme"]["colors"]["dk1"] = json!("112233");
    deck = execute_request(json!({"op":"update_design","deck":deck,"design":design})).unwrap();
    let title = deck["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "title").unwrap();
    assert_eq!(title["x"], 120.0); assert_eq!(title["text"], text);
    assert_eq!(title["color"], "@dk1");
    assert_eq!(title["format"]["inherit_layout"], true);
}

/// A slide that names no layout has the first one, so its texts follow the placeholders there and are free once those are gone.
#[test]
fn a_slide_that_names_no_layout_follows_the_first_one() {
    let design = execute_request(json!({"op":"design_defaults"})).unwrap();
    let deck = execute_request(json!({"op":"update_design","deck":sample(),"design":design})).unwrap();
    let mut deck = execute_request(json!({"op":"assign_layout","deck":deck,"slide_id":"s1","layout_id":"title-content"})).unwrap();
    deck["design"]["layouts"].as_array_mut().unwrap().swap(0, 1);
    deck["slides"][0]["layout_id"] = json!(null);
    let find = |deck: &Value, id: &Value| deck["slides"][0]["elements"].as_array().unwrap().iter().find(|element| &element["id"] == id).unwrap().clone();
    let body = deck["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "body").unwrap()["id"].clone();
    let mut design = deck["design"].clone();
    design["layouts"][0]["elements"][0]["x"] = json!(120);
    let moved = execute_request(json!({"op":"update_design","deck":deck,"design":design})).unwrap();
    let title = find(&moved, &json!("title"));
    assert_eq!(title["x"], 120.0);
    assert_eq!(title["format"]["inherit_layout"], true);
    assert_eq!(title["text"], find(&deck, &json!("title"))["text"]);
    design["layouts"][0]["elements"].as_array_mut().unwrap().truncate(1);
    let freed = execute_request(json!({"op":"update_design","deck":moved,"design":design})).unwrap();
    assert!(find(&freed, &body)["format"]["placeholder"].is_null());
    assert_eq!(find(&freed, &body)["text"], find(&deck, &body)["text"]);
    assert_eq!(find(&freed, &json!("title")), title);
}

#[test]
fn invalid_designs_fail_before_publication() {
    let mut design = execute_request(json!({"op":"design_defaults"})).unwrap();
    design["theme"]["colors"]["accent1"] = json!("red");
    assert!(execute_request(json!({"op":"update_design","deck":sample(),"design":design})).is_err());
    let mut design = execute_request(json!({"op":"design_defaults"})).unwrap();
    design["layouts"][0]["master_id"] = json!("missing");
    assert!(execute_request(json!({"op":"update_design","deck":sample(),"design":design})).is_err());
}

#[test]
fn applying_a_theme_binds_existing_palette_colors_and_preserves_unrelated_colors() {
    let mut deck = sample();
    deck["slides"][0]["elements"][0]["fill"] = json!("123456");
    let mut theme = execute_request(json!({"op":"design_defaults"})).unwrap()["theme"].clone();
    theme["colors"]["accent1"] = json!("B53055");
    let updated = execute_request(json!({"op":"apply_theme","deck":deck,"theme":theme})).unwrap();
    assert_eq!(updated["slides"][0]["elements"][0]["fill"], "123456");
    let bound = |slide: usize, field: &str| updated["slides"][slide]["elements"].as_array().unwrap().iter().any(|element| element[field] == "@accent1");
    assert!(bound(0, "color") && bound(1, "fill"));
    assert_eq!(updated["design"]["theme"]["colors"]["accent1"], "B53055");
}

/// The colors of single words, of bullets and of the cells of a table are colors of the theme as much as those of a whole text or a shape.
#[test]
fn a_theme_binds_the_colors_of_words_and_cells() {
    let mut deck = sample();
    let elements = deck["slides"][0]["elements"].as_array_mut().unwrap();
    let at = elements.len();
    elements.push(json!({"type":"text","id":"own-words","x":100,"y":560,"width":400,"height":60,"text":"One two","font_size":20,"color":"202525","bold":false,"format":{"paragraphs":[
        {"bullet":"bullet","bullet_color":"416CA5","runs":[{"text":"One ","style":{"color":"087f73"}},{"text":"two","style":{"color":"123456","highlight":"CF5847"}}]}]}}));
    elements.push(json!({"type":"table","id":"own-table","x":600,"y":500,"width":400,"height":120,"font_size":18,"rows":[["Region","Orders"],["North","120"]],"format":{"cells":[
        {"row":1,"column":0,"style":{"fill":"087F73","outline":{"color":"C68B19","width":1},"text_style":{"color":"EDF3F0"}}},
        {"row":1,"column":1,"style":{"fill":"123456","text_format":{"paragraphs":[{"runs":[{"text":"120","style":{"color":"CF5847"}}]}]}}}]}}));
    let mut theme = execute_request(json!({"op":"design_defaults"})).unwrap()["theme"].clone();
    theme["colors"]["accent1"] = json!("B53055");
    let updated = execute_request(json!({"op":"apply_theme","deck":deck,"theme":theme})).unwrap();
    let said = |element: usize, paths: &[&str]| paths.iter().map(|path| updated["slides"][0]["elements"][at + element].pointer(path).cloned().unwrap_or_default()).collect::<Vec<_>>();
    assert_eq!(said(0, &["/color", "/format/paragraphs/0/bullet_color", "/format/paragraphs/0/runs/0/style/color", "/format/paragraphs/0/runs/1/style/color", "/format/paragraphs/0/runs/1/style/highlight"]),
        ["@dk1", "@accent3", "@accent1", "123456", "@accent2"]);
    assert_eq!(said(1, &["/format/cells/0/style/fill", "/format/cells/0/style/outline/color", "/format/cells/0/style/text_style/color", "/format/cells/1/style/fill", "/format/cells/1/style/text_format/paragraphs/0/runs/0/style/color"]),
        ["@accent1", "@accent4", "@lt2", "123456", "@accent2"]);
}

/// The words of a cell can be read after a change of the theme: a white or a dark that somebody wrote in digits stays, and the fill behind it with it, and
/// the ink of the theme changes with a fill that follows.
#[test]
fn the_words_of_a_cell_fit_its_fill_in_another_theme() {
    let mut deck = sample();
    let elements = deck["slides"][0]["elements"].as_array_mut().unwrap();
    let at = elements.len();
    let cell = |column: usize, fill: &str, words: &str| json!({"row":1,"column":column,"style":{"fill":fill,"text_style":{"color":words}}});
    elements.push(json!({"type":"table","id":"own-table","x":600,"y":500,"width":400,"height":120,"font_size":18,"rows":[["A","B","C"],["1","2","3"]],
        "format":{"cells":[cell(0, "FFFFFF", "202525"), cell(1, "087F73", "FFFFFF"), cell(2, "087F73", "@lt1")]}}));
    let mut theme = execute_request(json!({"op":"design_defaults"})).unwrap()["theme"].clone();
    theme["colors"]["accent1"] = json!("FFD54F");
    let updated = execute_request(json!({"op":"apply_theme","deck":deck,"theme":theme})).unwrap();
    let cells = updated["slides"][0]["elements"][at]["format"]["cells"].as_array().unwrap();
    let said: Vec<_> = (0..3).map(|column| cells.iter().find(|cell| cell["row"] == 1 && cell["column"] == column).unwrap()).map(|cell| (cell["style"]["fill"].clone(), cell["style"]["text_style"]["color"].clone())).collect();
    assert_eq!(said, [("FFFFFF", "202525"), ("087F73", "FFFFFF"), ("@accent1", "@dk1")].map(|(fill, words)| (json!(fill), json!(words))));
}
