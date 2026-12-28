use aislide_core::execute_request;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

fn document() -> Value {
    execute_request(json!({"op":"create_presentation","id":"static-test","title":"Output test"})).unwrap()
}

#[test]
fn issue36_inherited_font_findings_aggregate_before_the_report_budget() {
    let mut deck = document()["deck"].clone();
    let layout_id = deck["design"]["layouts"][0]["id"].clone();
    deck["design"]["layouts"][0]["elements"] = json!((0..32).map(|index| json!({
        "type":"text","id":format!("template-note-{index}"),"x":24+index%6*200,"y":40+index/6*72,
        "width":176,"height":32,"text":"Template annotation","font_size":10,"color":"000000","bold":false,
        "format":{"font_family":"AISlide Deliberately Missing Annotation Font"}
    })).collect::<Vec<_>>());
    let mut slide = deck["slides"][0].clone();
    slide["layout_id"] = layout_id;
    slide["elements"] = json!([{"type":"text","id":"template-note-0","x":24,"y":650,"width":300,"height":32,
        "text":"Editable slide annotation","font_size":10,"color":"000000","bold":false,
        "format":{"font_family":"AISlide Deliberately Missing Annotation Font"}}]);
    deck["slides"] = json!((0..8).map(|index| {let mut slide=slide.clone();slide["id"]=json!(format!("page-{index}"));slide}).collect::<Vec<_>>());
    let document = execute_request(json!({"op":"new_document","id":"inherited-findings","deck":deck})).unwrap();
    for include_inherited in [true, false] {
        let options = if include_inherited {json!({"page_indices":[0,1,2,3,4,5,6,7]})}
            else {json!({"page_indices":[0,1,2,3,4,5,6,7],"include_inherited":false})};
        let report = execute_request(json!({"op":"preflight_presentation","document":document,"options":options})).unwrap();
        for code in ["SMALL_TEXT","FONT_FALLBACK"] {
            let findings: Vec<_> = report["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == code).collect();
            let inherited: Vec<_> = findings.iter().filter(|finding| finding["scopes"][0].as_str().is_some_and(|scope| scope.starts_with("layout:"))).collect();
            assert_eq!(inherited.len(), if include_inherited {32} else {0}, "{code}");
            for finding in inherited {
                assert_eq!(finding["severity"], "info");
                assert_eq!(finding["affected_page_indices"], json!([0,1,2,3,4,5,6,7]));
                assert_eq!(finding["affected_slide_ids"].as_array().unwrap().len(), 8);
            }
            let local: Vec<_> = findings.iter().filter(|finding| finding["scopes"] == json!(["slide"])).collect();
            assert_eq!(local.len(), 8, "{code}: slide-owned findings must remain individual");
            assert!(local.iter().all(|finding| finding["severity"] == "warning"));
        }
    }
}

#[test]
fn a_full_report_lists_the_most_severe_findings_and_counts_the_rest() {
    let slide = document()["deck"]["slides"][0].clone();
    let filled = |clipped: bool| { let mut deck = document()["deck"].clone(); deck["slides"] = json!((0..8).map(|page| {
        let mut elements: Vec<_> = (0..40).map(|index| json!({"type":"text","id":format!("note-{index}"),"x":24 + index % 8 * 150,"y":40 + index / 8 * 60,
            "width":140,"height":32,"text":"Small annotation","font_size":10,"color":"000000","bold":false,"format":{"font_family":"Arial"}})).collect();
        if clipped && page == 7 {
            elements.push(json!({"type":"shape","id":"clipped","preset":"rect","x":24,"y":500,"width":180,"height":20,"fill":"FFFFFF","stroke":"FFFFFF","stroke_width":0,
                "text":"Clipped","font_size":20,"color":"000000","bold":false,"format":{"font_family":"Arial"}}));
        }
        let mut slide = slide.clone(); slide["id"] = json!(format!("page-{page}")); slide["elements"] = json!(elements); slide
    }).collect::<Vec<_>>()); execute_request(json!({"op":"new_document","id":"full-report","deck":deck})).unwrap() };
    let report = |document: &Value, pages: Vec<usize>| execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":pages}})).unwrap();
    let document = filled(true);
    let single: Vec<_> = (0..8).map(|page| report(&document, vec![page])).collect();
    assert!(single.iter().all(|report| report.get("findings_left_out").is_none()));
    let all = report(&document, (0..8).collect());
    let findings = all["findings"].as_array().unwrap();
    let total: usize = single.iter().map(|report| report["findings"].as_array().unwrap().len()).sum();
    assert_eq!((findings.len(), all["findings_left_out"].as_u64().unwrap() as usize), (256, total - 256));
    // The error of the last page takes the place of a warning.
    assert!(findings.iter().any(|finding| finding["severity"] == "error" && finding["page_index"] == 7 && finding["element_ids"] == json!(["clipped"])));
    assert!(all["limitations"].as_array().unwrap().iter().any(|text| text.as_str().unwrap().starts_with("The list holds 256 findings; ")));
    // A delivery does not take a text that is cut off, but a long list of warnings.
    let document = filled(false);
    let delivery = execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
        "options":{"page_indices":[0,1,2,3,4,5,6,7],"preview":"none","preflight":true}})).unwrap();
    let expected = report(&document, (0..8).collect());
    assert!(expected["findings_left_out"].as_u64().unwrap() > 0);
    for field in ["findings", "findings_left_out"] { assert_eq!(delivery["manifest"]["preflight"][field], expected[field], "{field}"); }
}

#[test]
fn a_preview_carries_the_preflight_of_its_pages_where_it_is_asked_for() {
    let mut deck = document()["deck"].clone();
    let slide = deck["slides"][0].clone();
    let page = |id: &str, elements: Value| { let mut slide = slide.clone(); slide["id"] = json!(id); slide["elements"] = elements; slide };
    let small = json!([{"type":"text","id":"note","x":40,"y":40,"width":400,"height":32,"text":"Small annotation","font_size":10,"color":"000000","bold":false}]);
    deck["slides"] = json!([page("plain", json!([])), page("small", small)]);
    let document = execute_request(json!({"op":"new_document","id":"checked-preview","deck":deck})).unwrap();
    let preview = |options: Value| execute_request(json!({"op":"preview_presentation","document":document,"options":options})).unwrap();
    let plain = preview(json!({"page_indices":[1]}));
    assert!(plain.get("preflight").is_none());
    let checked = preview(json!({"page_indices":[1],"preflight":true}));
    assert_eq!(checked["preflight"], execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[1]}})).unwrap());
    assert!(checked["preflight"]["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "SMALL_TEXT"));
    assert_eq!(checked["images"], plain["images"], "the pictures are the same");
}

#[test]
fn review_inherited_only_density_is_filtered_but_mixed_density_stays_actionable() {
    let mut deck = document()["deck"].clone();
    let layout_id = deck["design"]["layouts"][0]["id"].clone();
    deck["slides"][0]["layout_id"] = layout_id;
    deck["slides"][0]["elements"] = json!([]);
    deck["design"]["layouts"][0]["elements"] = json!((0..81).map(|index| json!({
        "type":"text","id":format!("template-{index}"),"x":24+index%9*80,"y":24+index/9*64,
        "width":48,"height":32,"text":"A","font_size":20,"color":"000000","bold":false,"format":{"font_family":"Arial"}
    })).collect::<Vec<_>>());
    for local in [false, true] {
        if local {
            deck["slides"][0]["elements"] = json!([{"type":"text","id":"local","x":900,"y":650,"width":240,"height":32,
                "text":"Editable content","font_size":20,"color":"000000","bold":false,"format":{"font_family":"Arial"}}]);
        }
        let document = execute_request(json!({"op":"new_document","id":"density-owners","deck":deck})).unwrap();
        let checked = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"include_inherited":false}})).unwrap();
        assert_eq!(checked["findings"].as_array().unwrap().iter().any(|finding| finding["code"]=="DENSE_SLIDE"), local, "{checked}");
    }
}

fn issue16_document() -> Value {
    let mut deck = document()["deck"].clone();
    deck["slides"][0]["elements"] = json!([(640, 390), (520, 300), (380, 280)].into_iter().enumerate().map(|(index, (width, height))| {
        json!({"type":"shape","id":format!("soft-{index}"),"x":40 + index * 180,"y":40 + index * 120,"width":width,"height":height,"preset":"ellipse","fill":"1860C5","stroke":"1860C5","stroke_width":0,"text":"","font_size":24,"color":"000000","bold":false,"visual":{"opacity":0.4,"soft_edge":60}})
    }).collect::<Vec<_>>());
    let mut second = deck["slides"][0].clone();
    second["id"] = json!("slide-2");
    second["elements"] = json!([{"type":"text","id":"small-text","x":40,"y":40,"width":400,"height":100,"text":"Normal second page","font_size":12,"color":"000000","bold":false}]);
    deck["slides"].as_array_mut().unwrap().push(second);
    execute_request(json!({"op":"new_document","id":"effect-budget","deck":deck})).unwrap()
}

#[test]
fn issue16_prediction_limit_does_not_reject_valid_authoring() {
    let original = document();
    let mut children = (0..128).map(|index| json!({"type":"rect","id":format!("rect-{index}"),"x":0,"y":0,"width":10,"height":10,"fill":"1860C5"})).collect::<Vec<_>>();
    for depth in 0..7 {
        children = vec![json!({"type":"group","id":format!("group-{depth}"),"x":0,"y":0,"width":20,"height":20,"view_width":20,"view_height":20,"children":children,"visual":{"reflection":{"blur":0,"distance":0,"start_opacity":0.5,"end_opacity":0,"end_position":1}}})];
    }
    let added = execute_request(json!({"op":"apply_operations","document":original,"expected_revision":0,"expected_hash":original["hash"],"operations":[{"op":"add_elements","slide_id":"slide-1","elements":children}]})).unwrap();
    let actual: Vec<aislide_core::model::Element> = serde_json::from_value(added["document"]["deck"]["slides"][0]["elements"].clone()).unwrap();
    let expected: Vec<aislide_core::model::Element> = serde_json::from_value(json!(children)).unwrap();
    assert_eq!(serde_json::to_value(actual).unwrap(), serde_json::to_value(expected).unwrap());
    assert_eq!(added["render_warnings"][0]["code"], "EFFECT_ANALYSIS_UNAVAILABLE");
    let changed = execute_request(json!({"op":"apply_operations","document":added["document"],"expected_revision":1,"expected_hash":added["document"]["hash"],"operations":[{"op":"update_notes","slide_id":"slide-1","notes":"Still editable"}]})).unwrap();
    assert_eq!(changed["document"]["revision"], 2);
    assert_eq!(changed["document"]["deck"]["slides"][0]["notes"], "Still editable");
    assert_eq!(changed["render_warnings"][0]["code"], "EFFECT_ANALYSIS_UNAVAILABLE");
    let error = execute_request(json!({"op":"preview_presentation","document":changed["document"],"options":{"page_indices":[0]}})).unwrap_err();
    assert!(error.to_string().contains("8192 objects"), "{error}");
}

#[test]
fn issue16_authoring_reports_effect_budget_without_changing_effects() {
    let original = document();
    let elements = issue16_document()["deck"]["slides"][0]["elements"].clone();
    let result = execute_request(json!({"op":"apply_operations","document":original,"expected_revision":0,"expected_hash":original["hash"],"operations":[{"op":"add_elements","slide_id":"slide-1","elements":elements}]})).unwrap();
    assert_eq!(result["document"]["revision"], 1);
    assert_eq!(result["document"]["deck"]["slides"][0]["elements"], elements);
    let warnings = result["render_warnings"].as_array().expect("authoring effect warnings");
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["code"], "EFFECT_APPROXIMATION");
    assert_eq!(warnings[0]["element_id"], "soft-0");
    assert!(warnings[0]["message"].as_str().unwrap().contains("scale=1"));
    let restored = execute_request(json!({"op":"undo_transaction","document":result["document"],"expected_revision":1,"receipt":result["receipt"]})).unwrap();
    assert_eq!(restored["document"]["deck"], original["deck"]);
    assert!(restored.get("render_warnings").is_none());
}

#[test]
fn issue16_effect_budget_approximates_preview_and_keeps_other_page_diagnostics() {
    let document = issue16_document();
    let original = document.clone();
    let preview = execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0,1],"max_dimension":1280}})).unwrap();
    assert_eq!(preview["pages"].as_array().unwrap().len(), 2);
    assert!(preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "EFFECT_APPROXIMATION" && warning["page_index"] == 0 && warning["element_id"] == "soft-0"));
    let checked = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0,1]}})).unwrap();
    assert!(checked["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "EFFECT_APPROXIMATION" && finding["slide_id"] == "slide-1"));
    assert!(checked["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "SMALL_TEXT" && finding["slide_id"] == "slide-2"));
    let delivery = execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{}})).unwrap();
    assert!(delivery["files"].as_array().unwrap().iter().any(|file| file["kind"] == "pptx"));
    assert!(delivery["manifest"]["render_warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "EFFECT_APPROXIMATION"));
    assert_eq!(document, original);
}

#[test]
fn issue16_scale_specific_budget_warnings_and_strict_export_locators() {
    use aislide_core::{export_static::{export_static, ExportOptions}, render::effect_budget_warnings, Error};
    let document = issue16_document();
    let deck = serde_json::from_value(document["deck"].clone()).unwrap();
    assert!(effect_budget_warnings(&deck, 0, 0.75).unwrap().is_empty());
    assert!(effect_budget_warnings(&deck, 1, 1.0).unwrap().is_empty());
    let warnings = effect_budget_warnings(&deck, 0, 1.0).unwrap();
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].element_id, "soft-0");
    for detail in ["slide-1", "sum_bytes=", "limit_bytes=33554432", "scale=1", "edge_limit_px=8192"] {
        assert!(warnings[0].message.contains(detail), "{}", warnings[0].message);
    }
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY, 16.01] { assert!(effect_budget_warnings(&deck, 0, scale).is_err()); }
    assert!(effect_budget_warnings(&deck, 2, 1.0).is_err());
    let error = export_static(&deck, &ExportOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Limit(ref message) if message.contains("slide-1") && message.contains("soft-0") && message.contains("sum_bytes=")));
    for dimension in [960, 1280, 960] {
        let preview = execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0],"max_dimension":dimension}})).unwrap();
        assert_eq!(preview["actual_max_dimension"], dimension);
        assert_eq!(preview["quality_reduced"], dimension == 1280);
        let omitted = preview["warnings"].as_array().unwrap().iter().filter(|warning| warning["message"].as_str().unwrap().contains("omitted from the disposable")).count();
        assert_eq!(omitted, usize::from(dimension == 1280));
        assert!(!preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "PREVIEW_DOWNSCALED"));
    }
}

#[test]
fn issue16_budget_analysis_scopes_used_design_and_highest_cost() {
    use aislide_core::render::effect_budget_warnings;
    let mut value = issue16_document()["deck"].clone();
    let effects = value["slides"][0]["elements"].as_array().unwrap().clone();
    let layout_id = value["design"]["layouts"][0]["id"].clone();
    let master_id = value["design"]["layouts"][0]["master_id"].clone();
    let master = value["design"]["masters"].as_array_mut().unwrap().iter_mut().find(|master| master["id"] == master_id).unwrap();
    master["elements"] = json!([effects[0]]);
    value["design"]["layouts"][0]["elements"] = json!([effects[1]]);
    value["slides"][0]["elements"] = json!([effects[2]]);
    value["slides"][0]["layout_id"] = layout_id;
    let mut unused = value["design"]["layouts"][0].clone();
    unused["id"] = json!("unused-effects");
    unused["elements"] = json!(effects);
    value["design"]["layouts"].as_array_mut().unwrap().push(unused);
    let deck = serde_json::from_value(value.clone()).unwrap();
    let warnings = effect_budget_warnings(&deck, 0, 1.0).unwrap();
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].element_id, "soft-0");
    assert!(warnings[0].message.contains("would be omitted"));
    value["slides"][0]["hide_master_graphics"] = json!(true);
    assert!(effect_budget_warnings(&serde_json::from_value(value).unwrap(), 0, 1.0).unwrap().is_empty());
    let mut value = issue16_document()["deck"].clone();
    value["slides"][0]["elements"].as_array_mut().unwrap().reverse();
    assert_eq!(effect_budget_warnings(&serde_json::from_value(value).unwrap(), 0, 1.0).unwrap()[0].element_id, "soft-0");
}

#[test]
fn issue16_delivery_pdf_warns_and_preserves_authored_and_native_pptx_bytes() {
    use aislide_core::{delivery::{prepare_delivery, DeliveryOptions, DeliveryPreview}, export_static::{export_static, ExportFormat, ExportOptions}, Error};
    let authored = issue16_document();
    let presentation = execute_request(json!({"op":"export_presentation","document":authored})).unwrap();
    let native = execute_request(json!({"op":"open_presentation","id":"effect-native","base64":presentation["base64"]})).unwrap()["document"].clone();
    for value in [authored, native] {
        let document = serde_json::from_value(value.clone()).unwrap();
        let before = serde_json::to_vec(&document).unwrap();
        let output = prepare_delivery(&document, document.revision, &document.hash, &DeliveryOptions { pdf: true, preview: DeliveryPreview::None, preflight: false, ..Default::default() }).unwrap();
        assert_eq!(output.files.len(), 2);
        assert_eq!(output.files[0].base64, presentation["base64"].as_str().unwrap());
        assert_eq!(lopdf::Document::load_mem(&STANDARD.decode(&output.files[1].base64).unwrap()).unwrap().get_pages().len(), 2);
        assert!(output.manifest["render_warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "EFFECT_APPROXIMATION" && warning["element_id"] == "soft-0" && warning["message"].as_str().unwrap().contains("scale=2")));
        assert!(matches!(export_static(&document.deck, &ExportOptions { format: ExportFormat::Pdf, ..Default::default() }), Err(Error::Limit(message)) if message.contains("filter")));
        assert_eq!(serde_json::to_vec(&document).unwrap(), before);
        assert_eq!(execute_request(json!({"op":"export_presentation","document":value})).unwrap()["base64"], presentation["base64"]);
    }
}

#[test]
fn issue16_approximation_does_not_hide_unsupported_content_on_any_page() {
    use aislide_core::Error;
    for page in [0, 1] {
        let mut deck = issue16_document()["deck"].clone();
        deck["slides"][page]["elements"].as_array_mut().unwrap().push(json!({"type":"chart","id":"unsupported-chart","x":40,"y":560,"width":150,"height":110,"kind":"column","categories":["A"],"series":[{"name":"S","values":[1.0],"color":"2563EB"}]}));
        let document = execute_request(json!({"op":"new_document","id":"effect-unsupported","deck":deck})).unwrap();
        let typed = serde_json::from_value(document["deck"].clone()).unwrap();
        assert_eq!(aislide_core::render::effect_budget_warnings(&typed, 0, 1.0).unwrap().len(), 1);
        for request in [
            json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0,1]}}),
            json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0,1]}}),
            json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"pdf":true,"preview":"none","preflight":false}}),
        ] {
            let error = execute_request(request).unwrap_err();
            assert!(matches!(error, Error::Unsupported(ref message) if message.contains("chart unsupported-chart: static chart")), "{error}");
        }
    }
}

#[test]
fn text_bearing_card_padding_is_reported_without_flagging_small_badges() {
    for padded in [false, true] {
        let mut deck = document()["deck"].clone();
        deck["slides"][0]["elements"] = json!([
            {"type":"shape","id":"card","x":40,"y":100,"width":400,"height":240,"preset":"roundRect","fill":"EEF1FB","stroke":"000000","stroke_width":1,"text":"Synthetic card","font_size":24,"color":"000000","bold":false},
            {"type":"shape","id":"badge","x":500,"y":100,"width":40,"height":30,"preset":"roundRect","fill":"EEF1FB","stroke":"000000","stroke_width":1,"text":"1","font_size":14,"color":"000000","bold":true}
        ]);
        if padded { deck["slides"][0]["elements"][0]["format"] = json!({"padding":{"left":24,"right":24,"top":16,"bottom":16}}); }
        let document = execute_request(json!({"op":"new_document","id":"card-padding-check","deck":deck})).unwrap();
        let checked = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
        let padding: Vec<_> = checked["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "CONTAINER_PADDING").collect();
        assert_eq!(padding.len(), usize::from(!padded), "{padding:?}");
        assert!(padding.iter().all(|finding| finding["element_ids"] == json!(["card"])));
    }
}

#[test]
fn retest_fallback_warnings_merge_per_element_without_losing_requested_families() {
    let mut deck = document()["deck"].clone();
    deck["design"] = Value::Null;
    deck["slides"][0]["layout_id"] = Value::Null;
    deck["slides"][0]["elements"] = json!([{"type":"text","id":"fallback-label","x":40,"y":80,"width":1000,"height":100,"text":"AlphaBeta","font_size":24,"color":"000000","bold":false,"format":{"paragraphs":[{"runs":[{"text":"Alpha","style":{"font_family":"AISlide-Missing-Family-A"}},{"text":"Beta","style":{"font_family":"AISlide-Missing-Family-B"}}]}]}}]);
    let document = execute_request(json!({"op":"new_document","id":"fallback-aggregate","deck":deck})).unwrap();
    let preview = execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0],"max_dimension":320}})).unwrap();
    let warnings: Vec<_> = preview["warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "FONT_FALLBACK" && warning["element_id"] == "fallback-label").collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let message = warnings[0]["message"].as_str().unwrap();
    assert!(message.contains("AISlide-Missing-Family-A") && message.contains("AISlide-Missing-Family-B"));
}

#[test]
fn retest_delivery_ignores_unused_layout_fonts_but_explicit_measurement_retains_them() {
    let mut deck = document()["deck"].clone();
    for master in deck["design"]["masters"].as_array_mut().unwrap() { master["elements"] = json!([]); }
    let mut unused = deck["design"]["layouts"][0].clone();
    unused["id"] = json!("unused-font-layout");
    unused["elements"] = json!([{"type":"text","id":"unused-text","x":40,"y":80,"width":1000,"height":100,"text":"Synthetic unused layout","font_size":24,"color":"000000","bold":false,"format":{"font_family":"AISlide-Missing-Layout-Font"}}]);
    deck["slides"][0]["layout_id"] = deck["design"]["layouts"][0]["id"].clone();
    deck["design"]["layouts"][0]["elements"] = json!([]);
    deck["design"]["layouts"].as_array_mut().unwrap().push(unused);
    let measured = execute_request(json!({"op":"measure_layout","deck":deck})).unwrap();
    assert!(measured["issues"].as_array().unwrap().iter().any(|issue| issue["code"] == "FONT_FALLBACK"));
    for active in [false, true] {
        if active { deck["slides"][0]["layout_id"] = json!("unused-font-layout"); }
        let document = execute_request(json!({"op":"new_document","id":"layout-warning-scope","deck":deck})).unwrap();
        let delivery = execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"preview":"none","preflight":false}})).unwrap();
        assert_eq!(delivery["manifest"]["checks"]["layout_issues"].as_array().unwrap().iter().any(|issue| issue["code"] == "FONT_FALLBACK"), active);
    }
}

#[test]
fn retest_image_aspect_warning_distinguishes_stretch_from_contain_and_cover() {
    let image = image::RgbImage::from_pixel(200, 100, image::Rgb([30, 150, 110]));
    let mut output = std::io::Cursor::new(Vec::new());
    image.write_to(&mut output, image::ImageFormat::Png).unwrap();
    let base64 = STANDARD.encode(output.into_inner());
    for fit in ["stretch", "contain", "cover"] {
        let document = document();
        let document = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"add_picture","slide_id":"slide-1","id":"aspect-image","base64":base64,"mime_type":"image/png","alt":"Synthetic aspect","frame":{"x":40,"y":80,"width":300,"height":200},"fit":fit}]})).unwrap()["document"].clone();
        let preview = execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0],"max_dimension":320}})).unwrap();
        assert_eq!(preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "IMAGE_ASPECT_DISTORTED" && warning["element_id"] == "aspect-image"), fit == "stretch");
        let delivery = execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"page_indices":[0],"max_dimension":320,"preflight":false}})).unwrap();
        assert_eq!(delivery["manifest"]["render_warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "IMAGE_ASPECT_DISTORTED"), fit == "stretch");
    }
}

#[test]
fn delivery_preparation_is_read_only_and_hashes_requested_artifacts() {
    use sha2::{Digest, Sha256};
    let capabilities=execute_request(json!({"op":"authoring_capabilities"})).unwrap();
    assert!(capabilities["operations"].as_array().unwrap().contains(&json!("prepare_delivery")));
    assert_eq!(capabilities["delivery"]["output_bytes"],32*1024*1024);
    assert_eq!(capabilities["delivery"]["notes_opt_in"],true);
    let mut deck=document()["deck"].clone();
    deck["slides"][0]["notes"]=json!("Explicit synthetic speaker notes.");
    let document=execute_request(json!({"op":"new_document","id":"delivery-core","deck":deck})).unwrap();
    let result=execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"pdf":true,"preview":"contact_sheet","notes":true,"source_report":true,"preflight":true,"max_dimension":320}})).unwrap();
    assert_eq!(result["manifest"]["format"],"aislide.delivery");
    let git_commit = result["manifest"]["producer"]["git_commit"].as_str().expect("producer.git_commit must be present");
    assert!(git_commit == "unknown" || (git_commit.len() >= 7 && git_commit.bytes().all(|b| b.is_ascii_hexdigit())), "unexpected git_commit: {git_commit}");
    assert_eq!(result["manifest"]["document"]["hash"],document["hash"]);
    assert_eq!(result["manifest"]["checks"]["office_visual_parity"],false);
    assert_eq!(result["manifest"]["checks"]["source_authenticity_verified"],false);
    assert_eq!(result["manifest"]["checks"]["preflight_page_indices"],json!([0]));
    let files=result["files"].as_array().unwrap();assert_eq!(files.len(),5);
    for file in files {
        let bytes=STANDARD.decode(file["base64"].as_str().unwrap()).unwrap();
        assert_eq!(file["byte_length"],bytes.len());
        assert_eq!(file["sha256"],format!("{:x}",Sha256::digest(&bytes)));
        assert_eq!(file["page_indices"],json!([0]));
        match file["kind"].as_str().unwrap() {
            "pptx"=>assert_eq!(file["base64"],execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"]),
            "pdf"=>assert_eq!(lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(),1),
            "preview"=>assert!(image::load_from_memory(&bytes).is_ok()),
            "notes"=>{let text=std::str::from_utf8(&bytes).unwrap();assert!(text.starts_with('\u{feff}'));assert!(text.contains("Explicit synthetic speaker notes."));},
            "source_report"=>{let report:Value=serde_json::from_slice(&bytes).unwrap();assert_eq!(report["sources"],json!([]));assert_eq!(report["source_authenticity_verified"],false);},
            other=>panic!("unexpected artifact {other}"),
        }
    }
    assert_eq!(execute_request(json!({"op":"verify_recovery","document":document})).unwrap(),document);
}

#[test]
fn delivery_preparation_bounds_selection_and_rejects_stale_or_unknown_options() {
    let mut deck=document()["deck"].clone();
    let first=deck["slides"][0].clone();
    deck["slides"]=json!((0..9).map(|index|{let mut slide=first.clone();slide["id"]=json!(format!("page-{index}"));slide}).collect::<Vec<_>>());
    let document=execute_request(json!({"op":"new_document","id":"delivery-selection","deck":deck})).unwrap();
    let request=json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"page_indices":[8,0],"preview":"pages","max_dimension":320}});
    let result=execute_request(request.clone()).unwrap();
    assert_eq!(result["files"][0]["page_indices"],json!((0..9).collect::<Vec<_>>()));
    assert_eq!(result["files"][1]["page_indices"],json!([8]));
    assert_eq!(result["files"][2]["page_indices"],json!([0]));
    assert!(!result["files"].as_array().unwrap().iter().any(|file|file["kind"]=="notes" || file["kind"]=="source_report"));
    for options in [json!({}),json!({"page_indices":[]}),json!({"page_indices":[0,0]}),json!({"page_indices":[9]}),json!({"page_indices":[0],"max_output_bytes":1}),json!({"page_indices":[0],"max_output_bytes":33554433}),json!({"page_indices":[0],"path":"outside"})] {
        let mut invalid=request.clone();invalid["options"]=options;
        assert!(execute_request(invalid).is_err());
    }
    assert_eq!(document["deck"]["slides"].as_array().unwrap().len(), 9);
    let delivery_error = execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{}})).unwrap_err().to_string();
    assert_eq!(delivery_error, "Invalid input: delivery visual selection requires 1-8 unique existing page indices (use options.page_indices); PPTX always contains the whole deck");
    let preview_error = execute_request(json!({"op":"preview_presentation","document":document,"options":{}})).unwrap_err().to_string();
    assert_eq!(preview_error, "Invalid input: preview requires 1-8 unique existing page indices; select a smaller batch with options.page_indices");
    for (field,value) in [("expected_revision",json!(1)),("expected_hash",json!("0".repeat(64)))] {
        let mut invalid=request.clone();invalid[field]=value;assert!(execute_request(invalid).is_err());
    }
    let mut pptx_only=request;
    pptx_only["options"]=json!({"preview":"none","preflight":false});
    let output=execute_request(pptx_only).unwrap();
    assert_eq!(output["files"].as_array().unwrap().len(),1);
    assert_eq!(output["manifest"]["checks"]["preflight_page_indices"],json!([]));
}

#[test]
fn a_delivery_can_inspect_more_pages_than_it_draws() {
    let mut deck = document()["deck"].clone();
    let first = deck["slides"][0].clone();
    // The words of the last page are too small, and nobody would see that on a sheet of the first eight.
    deck["slides"] = json!((0..11).map(|index| {
        let mut slide = first.clone();
        slide["id"] = json!(format!("page-{index}"));
        slide["elements"] = json!([{"type": "text", "id": "words", "x": 100, "y": 100, "width": 900, "height": 60, "text": "Words of a page", "font_size": if index == 10 { 9 } else { 28 }, "color": "202525", "bold": false}]);
        slide
    }).collect::<Vec<_>>());
    let document = execute_request(json!({"op":"new_document","id":"delivery-scope","deck":deck})).unwrap();
    let deliver = |options: Value| execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":options}));
    let every = json!((0..11).collect::<Vec<_>>());
    let small = |output: &Value| output["manifest"]["preflight"]["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "SMALL_TEXT" && finding["severity"] == "warning").map(|finding| finding["page_index"].as_u64().unwrap()).collect::<Vec<_>>();

    let checked = deliver(json!({"preflight_scope": "all", "preview": "none"})).unwrap();
    assert_eq!(checked["manifest"]["checks"]["preflight_page_indices"], every);
    assert_eq!(checked["manifest"]["checks"]["static_render_page_indices"], json!([]));
    assert_eq!(checked["manifest"]["options"]["preflight_scope"], "all");
    assert_eq!(small(&checked), [10]);

    let drawn = deliver(json!({"preflight_scope": "all", "page_indices": [3, 1], "max_dimension": 320})).unwrap();
    assert_eq!((&drawn["manifest"]["checks"]["preflight_page_indices"], &drawn["manifest"]["checks"]["static_render_page_indices"]), (&every, &json!([3, 1])));
    assert_eq!(small(&drawn), [10]);

    // Drawing stays bounded, and so does the preflight of a selection.
    let selected = deliver(json!({"page_indices": [3, 1], "preview": "none"})).unwrap();
    assert_eq!((&selected["manifest"]["checks"]["preflight_page_indices"], &selected["manifest"]["options"]["preflight_scope"]), (&json!([3, 1]), &json!("selected")));
    assert_eq!(small(&selected), Vec::<u64>::new());
    for refused in [json!({"preflight_scope": "all"}), json!({"preflight_scope": "all", "preview": "none", "pdf": true}), json!({"preview": "none"})] {
        assert!(deliver(refused).unwrap_err().to_string().contains("requires 1-8 unique existing page indices"));
    }
    // Without a preflight its scope says nothing.
    assert_eq!(deliver(json!({"preflight": false, "preflight_scope": "all", "preview": "none"})).unwrap()["manifest"]["checks"]["preflight_page_indices"], json!([]));
}

#[test]
fn delivery_preparation_reports_source_metadata_without_raw_data_and_rejects_stale_bindings() {
    let sentinel="private-fixture-cell-not-for-source-report";
    let source=execute_request(json!({"op":"ingest","input":{"name":"supplied.csv","format":"csv","base64":STANDARD.encode(format!("Label\n{sentinel}\n"))}})).unwrap();
    let mut deck=document()["deck"].clone();
    deck["slides"][0]["elements"]=json!([{"type":"text","id":"bound-text","x":40,"y":50,"width":1000,"height":80,"text":sentinel,"font_size":24,"color":"000000","bold":false}]);
    let binding=json!({"slide_id":"slide-1","element_id":"bound-text","field":"/text","source_id":source["id"],"source_sha256":source["sha256"],"locator":source["tables"][0]["locators"][0][0],"value":sentinel,"raw_value":sentinel,"transform":"display_scalar"});
    let document=execute_request(json!({"op":"new_document","id":"delivery-private-source","deck":deck,"sources":[source],"bindings":[binding]})).unwrap();
    let options=json!({"preview":"none","preflight":false,"source_report":true});
    let prepared=execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":options})).unwrap();
    let report=prepared["files"].as_array().unwrap().iter().find(|file|file["kind"]=="source_report").unwrap();
    let bytes=STANDARD.decode(report["base64"].as_str().unwrap()).unwrap();
    assert!(!std::str::from_utf8(&bytes).unwrap().contains(sentinel));
    let data:Value=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data["sources"][0]["sha256"],source["sha256"]);
    assert!(data["sources"][0].get("tables").is_none());
    assert!(data["bindings"][0].get("value").is_none());
    assert!(data["bindings"][0].get("raw_value").is_none());
    assert_eq!(prepared["manifest"]["checks"]["source_authenticity_verified"],false);
    let stale=execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck/slides/0/elements/0/text","value":"manually changed"}]}})).unwrap()["document"].clone();
    let error=execute_request(json!({"op":"prepare_delivery","document":stale,"expected_revision":stale["revision"],"expected_hash":stale["hash"],"options":options})).unwrap_err();
    assert!(error.to_string().contains("stale"),"{error}");
}

#[test]
fn visual_authoring_capabilities_publish_bounded_shared_contracts() {
    let capabilities=execute_request(json!({"op":"authoring_capabilities"})).unwrap();
    for operation in ["preview_presentation","preflight_presentation","preview_slide_revision","apply_slide_revision"] {
        assert!(capabilities["operations"].as_array().unwrap().contains(&json!(operation)));
    }
    assert_eq!(capabilities["visual_authoring"]["preview_pages"],8);
    assert_eq!(capabilities["visual_authoring"]["preview_max_dimension"],1600);
    assert_eq!(capabilities["visual_authoring"]["revision_edits"],16);
    assert!(capabilities["visual_authoring"]["revision_edit_schema"].is_object());
}

#[test]
fn authoring_capabilities_point_to_the_part_and_graph_catalogs_and_stay_below_the_structured_content_limit() {
    let capabilities=execute_request(json!({"op":"authoring_capabilities"})).unwrap();
    let schema=&capabilities["visual_authoring"]["revision_edit_schema"];
    let definitions=schema["$defs"].as_object().unwrap();
    for embedded in ["PartSpec","PartData","GraphSpec","GraphNode","GraphEdge","GraphGroup"] {
        assert!(!definitions.contains_key(embedded),"{embedded} is published by part_catalog and graph_catalog, not repeated here");
    }
    let variants=schema["oneOf"].as_array().unwrap();
    for (op,catalog) in [("update_part","part_catalog"),("update_graph","graph_catalog")] {
        let variant=variants.iter().find(|variant| variant["properties"]["op"]["const"]==op).unwrap();
        let spec=&variant["properties"]["spec"];
        assert_eq!(spec["type"],"object","{op}");
        assert!(spec["description"].as_str().unwrap().contains(catalog),"{op}: {spec}");
        assert!(variant["required"].as_array().unwrap().contains(&json!("spec")),"{op} still requires spec");
    }
    for catalog in ["part_catalog","graph_catalog"] {
        assert!(execute_request(json!({"op":catalog})).unwrap()["schema"].is_object(),"{catalog} publishes the schema the pointer names");
    }
    // MCP's full tool profile duplicates a response into structuredContent only up to 64 KiB (tools/mcp.mjs). Three quarters of that
    // leaves room for the catalogs to grow without dropping structuredContent again.
    let bytes=serde_json::to_vec(&capabilities).unwrap().len();
    assert!(bytes<=48*1024,"authoring_capabilities is {bytes} bytes");
}

#[test]
fn chart_parity_notices_are_summarized_without_hiding_specific_preview_limits() {
    let mut scene = document()["deck"].clone();
    scene["slides"][0]["elements"] = json!((0..3).map(|index| json!({
        "type":"chart","id":format!("chart-{index}"),"x":24+index*400,"y":100,"width":380,"height":280,"kind":"line",
        "categories":["One","Two","Three"],"series":[{"name":"Synthetic","values":[1,2,3],"color":"1976D2"}],
        "options":{"primary_axis":{"number_format":"invalid-format"}}
    })).collect::<Vec<_>>());
    let state = execute_request(json!({"op":"new_document","id":"chart-notice-summary","deck":scene})).unwrap();
    let report = execute_request(json!({"op":"preflight_presentation","document":state})).unwrap();
    let findings = report["findings"].as_array().unwrap();
    let notices: Vec<_> = findings.iter().filter(|finding| finding["code"] == "CHART_PREVIEW").collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["severity"], "info");
    assert_eq!(notices[0]["element_ids"].as_array().unwrap().len(), 3);
    assert!(notices[0]["message"].as_str().unwrap().contains("not Office"));
    assert!(findings.iter().any(|finding| finding["code"] == "CHART_PRESENTATION" && finding["severity"] == "warning" && finding["message"].as_str().unwrap().contains("Unsupported number format")));
    assert_eq!(report["office_visual_parity"], false);
}

#[test]
fn preset_shapes_are_drawn_from_their_definitions_and_need_no_notice() {
    let mut deck = document()["deck"].clone();
    for master in deck["design"]["masters"].as_array_mut().unwrap() { master["elements"] = json!([]); }
    let layout_id = deck["design"]["layouts"][0]["id"].clone();
    let shape = |id: &str, preset: &str, x: u32| json!({"type":"shape","id":id,"preset":preset,"x":x,"y":120,"width":100,"height":80,
        "fill":"FFFFFF","stroke":"087F73","stroke_width":1,"text":"","font_size":16,"color":"000000","bold":false});
    deck["design"]["layouts"][0]["elements"] = json!([shape("template-badge", "hexagon", 1000)]);
    deck["slides"][0]["layout_id"] = layout_id;
    deck["slides"][0]["elements"] = json!([shape("rounded", "roundRect", 24), shape("cloud", "cloud", 144), shape("star", "star5", 264), shape("callout", "wedgeEllipseCallout", 384)]);
    let document = execute_request(json!({"op":"new_document","id":"shape-notices","deck":deck})).unwrap();
    let report = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
    assert_eq!(report["findings"], json!([]));
    let preview = execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0],"max_dimension":320}})).unwrap();
    assert_eq!(preview["warnings"], json!([]));
    let delivery = execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
        "options":{"page_indices":[0],"max_dimension":320,"pdf":true,"preflight":false}})).unwrap();
    assert_eq!(delivery["manifest"]["render_warnings"], json!([]));
}

#[test]
fn authoring_preflight_reports_renderer_clipping_and_connector_label_interference() {
    let elements = json!([
        {"type":"rect","id":"background","x":0,"y":0,"width":640,"height":360,"fill":"FFFFFF"},
        {"type":"connector","id":"route","x":100,"y":180,"width":300,"height":1,"color":"000000","stroke_width":2,"arrow":true},
        {"type":"shape","id":"label","preset":"rect","x":180,"y":166,"width":90,"height":28,"fill":"FFFFFF","stroke":"FFFFFF","stroke_width":0,"text":"route","font_size":16,"color":"000000","bold":false},
        {"type":"shape","id":"clipped","preset":"rect","x":30,"y":30,"width":180,"height":14,"fill":"FFFFFF","stroke":"FFFFFF","stroke_width":0,"text":"Clipped","font_size":16,"color":"000000","bold":false},
        {"type":"text","id":"small","x":30,"y":260,"width":200,"height":40,"text":"Too small for projection","font_size":12,"color":"000000","bold":false}
    ]);
    let deck = json!({"version":1,"title":"Diagnostic fixture","width":640,"height":360,"slides":[{"id":"slide-1","title":"Fixture","background":"FFFFFF","notes":"","elements":elements}]});
    let document = execute_request(json!({"op":"new_document","id":"preflight-test","deck":deck})).unwrap();
    let result = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"min_font_size":24}})).unwrap();
    let findings = result["findings"].as_array().unwrap();
    for (code, id) in [("TEXT_OVERFLOW","clipped"),("CONNECTOR_LABEL_INTERFERENCE","label"),("SMALL_TEXT","small")] {
        let finding = findings.iter().find(|finding| finding["code"] == code && finding["element_ids"].as_array().unwrap().contains(&json!(id))).expect(code);
        assert_eq!(finding["slide_id"], "slide-1");
        assert!(finding["bounds"]["width"].as_f64().unwrap() > 0.0);
        assert!(!finding["suggestions"].as_array().unwrap().is_empty());
    }
    assert!(!findings.iter().any(|finding| finding["code"] == "TEXT_OVERLAP" && finding["element_ids"].as_array().unwrap().contains(&json!("background"))));
    assert_eq!(result["office_visual_parity"], false);
    assert_eq!(result["semantic_truth_verified"], false);
    assert_eq!(execute_request(json!({"op":"verify_recovery","document":document})).unwrap(), document);
}

#[test]
fn authoring_preflight_checks_rounded_container_corners_and_safe_padding() {
    let mut deck = document()["deck"].clone();
    deck["slides"][0]["elements"] = json!([
        {"type":"shape","id":"card","preset":"roundRect","x":40,"y":40,"width":400,"height":240,"fill":"FFFFFF","stroke":"087F73","stroke_width":2,"text":"","font_size":16,"color":"000000","bold":false},
        {"type":"rect","id":"accent","x":40,"y":40,"width":8,"height":240,"fill":"087F73"},
        {"type":"text","id":"corner-title","x":46,"y":46,"width":220,"height":32,"text":"Corner label","font_size":16,"color":"000000","bold":false},
        {"type":"text","id":"tight-curve","x":52,"y":52,"width":220,"height":32,"text":"Too close to the curve","font_size":16,"color":"000000","bold":false},
        {"type":"text","id":"tight-padding","x":42,"y":140,"width":200,"height":32,"text":"Too close to the edge","font_size":16,"color":"000000","bold":false},
        {"type":"text","id":"safe-title","x":92,"y":90,"width":260,"height":32,"text":"Safe title","font_size":16,"color":"000000","bold":false},
        {"type":"polygon","id":"outline-accent","x":40,"y":40,"width":8,"height":240,"fill":"none","stroke":"087F73","stroke_width":2,"points":[[0,0],[1,0],[1,1],[0,1]]},
        {"type":"text","id":"outside","x":500,"y":46,"width":160,"height":32,"text":"Separate label","font_size":16,"color":"000000","bold":false}
    ]);
    let document = execute_request(json!({"op":"new_document","id":"container-clearance","deck":deck})).unwrap();
    let result = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
    let findings = result["findings"].as_array().unwrap();
    for (code, id) in [("CONTAINER_CORNER_OVERFLOW", "accent"), ("CONTAINER_CORNER_OVERFLOW", "outline-accent"), ("CONTAINER_CORNER_OVERFLOW", "corner-title"), ("CONTAINER_PADDING", "tight-padding"), ("CONTAINER_PADDING", "tight-curve")] {
        let finding = findings.iter().find(|finding| finding["code"] == code && finding["element_ids"] == json!([id, "card"])).expect(id);
        assert_eq!(finding["severity"], "warning");
        assert_eq!(finding["evidence"], "heuristic");
        assert!(!finding["suggestions"].as_array().unwrap().is_empty());
    }
    assert!(!findings.iter().any(|finding| finding["code"].as_str().unwrap().starts_with("CONTAINER_") && finding["element_ids"].as_array().unwrap().iter().any(|id| id == "safe-title" || id == "outside")));
    assert_eq!(execute_request(json!({"op":"verify_recovery","document":document})).unwrap(), document);
}

#[test]
fn authoring_preflight_container_clearance_respects_transforms_visibility_and_nearest_frame() {
    // The group is mirrored and its words are not: at the right end of their frame they stand beside the edge of the card, and at the left end far from it.
    for (case, scale, rotation, gap, hidden, transparent, alignment, expected) in [
        ("scaled-clear", 2.0, 0.0, 6.0, false, false, "right", false),
        ("scaled-tight", 2.0, 0.0, 2.0, false, false, "right", true),
        ("scaled-far", 2.0, 0.0, 2.0, false, false, "left", false),
        ("rotated-tight", 1.0, 30.0, 2.0, false, false, "right", true),
        ("hidden", 1.0, 0.0, 2.0, true, false, "right", false),
        ("transparent", 1.0, 0.0, 2.0, false, true, "right", false),
    ] {
        let mut card = json!({"type":"shape","id":"card","preset":"roundRect","x":0,"y":0,"width":300,"height":200,"fill":"FFFFFF","stroke":"000000","stroke_width":0,"text":"","font_size":16,"color":"000000","bold":false});
        if hidden { card["visual"] = json!({"hidden":true}); }
        if transparent { card["visual"] = json!({"gradient":{"kind":"linear","angle":0,"stops":[{"offset":0,"color":"FFFFFF","opacity":0},{"offset":1,"color":"FFFFFF","opacity":0}]}}); }
        let label = json!({"type":"text","id":"label","x":gap,"y":80,"width":180,"height":32,"text":"Readable label","font_size":16,"color":"000000","bold":false,"format":{"alignment":alignment}});
        let mut deck = document()["deck"].clone();
        deck["slides"][0]["elements"] = json!([{"type":"group","id":"group","x":100,"y":100,"width":300.0 * scale,"height":200.0 * scale,"view_width":300,"view_height":200,"visual":{"rotation":rotation,"flip_h":true},"children":[card,label]}]);
        let document = execute_request(json!({"op":"new_document","id":format!("container-{case}"),"deck":deck})).unwrap();
        let result = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
        let findings: Vec<_> = result["findings"].as_array().unwrap().iter().filter(|finding| finding["code"].as_str().unwrap().starts_with("CONTAINER_")).collect();
        assert_eq!(findings.len(), usize::from(expected), "{case}: {result}");
        if expected { assert_eq!(findings[0]["code"], "CONTAINER_PADDING"); }
    }
    let mut deck = document()["deck"].clone();
    let outer = json!({"type":"shape","id":"outer","preset":"roundRect","x":40,"y":40,"width":500,"height":400,"fill":"FFFFFF","stroke":"000000","stroke_width":1,"text":"","font_size":16,"color":"000000","bold":false});
    let inner = json!({"type":"shape","id":"inner","preset":"roundRect","x":100,"y":100,"width":300,"height":200,"fill":"FFFFFF","stroke":"000000","stroke_width":1,"text":"","font_size":16,"color":"000000","bold":false});
    deck["slides"][0]["elements"] = json!([outer,inner,{"type":"text","id":"label","x":102,"y":180,"width":180,"height":32,"text":"Inner label","font_size":16,"color":"000000","bold":false}]);
    let document = execute_request(json!({"op":"new_document","id":"nearest-container","deck":deck})).unwrap();
    let result = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
    let finding = result["findings"].as_array().unwrap().iter().find(|finding| finding["code"] == "CONTAINER_PADDING").unwrap();
    assert_eq!(finding["element_ids"], json!(["label","inner"]));
}

#[test]
fn authoring_preflight_measures_perpendicular_clearance_after_nested_anisotropic_scaling() {
    let mut deck = document()["deck"].clone();
    deck["slides"][0]["elements"] = json!([{
        "type":"group","id":"scaled","x":100,"y":100,"width":800,"height":400,"view_width":400,"view_height":400,"children":[{
            "type":"group","id":"rotated","x":50,"y":50,"width":300,"height":200,"view_width":300,"view_height":200,"visual":{"rotation":45},"children":[
                {"type":"shape","id":"card","preset":"roundRect","x":0,"y":0,"width":300,"height":200,"fill":"FFFFFF","stroke":"000000","stroke_width":1,"text":"","font_size":16,"color":"000000","bold":false},
                {"type":"text","id":"label","x":6,"y":80,"width":180,"height":32,"text":"Perpendicular clearance","font_size":16,"color":"000000","bold":false}
            ]
        }]
    }]);
    let document = execute_request(json!({"op":"new_document","id":"skew-clearance","deck":deck})).unwrap();
    let result = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
    assert!(result["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONTAINER_PADDING" && finding["element_ids"] == json!(["label","card"])), "{result}");
}

#[test]
fn authoring_preflight_distinguishes_numbered_badges_without_hiding_real_label_interference() {
    for (case, text, fill, opacity, foreground_route, vertical_offset, expected) in [
        ("badge", "2", "087F73", 1.0, false, 0.0, "CONNECTOR_BADGE_OVERLAP"),
        ("transparent", "2", "087F73", 0.5, false, 0.0, "CONNECTOR_LABEL_INTERFERENCE"),
        ("unfilled", "2", "none", 1.0, false, 0.0, "CONNECTOR_LABEL_INTERFERENCE"),
        ("label", "X", "087F73", 1.0, false, 0.0, "CONNECTOR_LABEL_INTERFERENCE"),
        ("foreground", "2", "087F73", 1.0, true, 0.0, "CONNECTOR_LABEL_INTERFERENCE"),
        ("grazing", "2", "087F73", 1.0, false, 12.0, "CONNECTOR_LABEL_INTERFERENCE"),
        ("soft-edge", "2", "087F73", 1.0, false, 0.0, "CONNECTOR_LABEL_INTERFERENCE"),
        ("ancestor-soft-edge", "2", "087F73", 1.0, false, 0.0, "CONNECTOR_LABEL_INTERFERENCE"),
    ] {
        let route = json!({"type":"connector","id":"route","x":100,"y":216.0 + vertical_offset,"width":220,"height":0.01,"color":"000000","stroke_width":2,"arrow":true});
        let mut badge = json!({"type":"shape","id":"badge","preset":"ellipse","x":200,"y":200,"width":32,"height":32,"fill":fill,"stroke":"087F73","stroke_width":1,"text":text,"font_size":12,"color":"FFFFFF","bold":true});
        if opacity < 1.0 { badge["visual"] = json!({"opacity":opacity}); }
        if case == "soft-edge" { badge["visual"] = json!({"soft_edge":10}); }
        let mut deck = document()["deck"].clone();
        deck["slides"][0]["elements"] = if foreground_route { json!([badge, route]) } else { json!([route, badge]) };
        if case == "ancestor-soft-edge" {
            let badge = deck["slides"][0]["elements"].as_array_mut().unwrap().pop().unwrap();
            deck["slides"][0]["elements"].as_array_mut().unwrap().push(json!({"type":"group","id":"blurred","x":0,"y":0,"width":400,"height":300,"view_width":400,"view_height":300,"visual":{"soft_edge":10},"children":[badge]}));
        }
        let document = execute_request(json!({"op":"new_document","id":format!("badge-{case}"),"deck":deck})).unwrap();
        let result = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
        let findings: Vec<_> = result["findings"].as_array().unwrap().iter().filter(|finding| finding["code"].as_str().unwrap().starts_with("CONNECTOR_")).collect();
        assert_eq!(findings.len(), 1, "{case}: {result}");
        assert_eq!(findings[0]["code"], expected, "{case}");
        assert_eq!(findings[0]["severity"], if case == "badge" { "info" } else { "warning" });
        assert_eq!(findings[0]["element_ids"], json!(["badge", "route"]));
        assert_eq!(execute_request(json!({"op":"verify_recovery","document":document})).unwrap(), document);
    }
}

#[test]
fn authoring_preflight_uses_group_transforms_and_rejects_unbounded_requests() {
    let label = json!({"type":"text","id":"nested","x":20,"y":20,"width":100,"height":40,"text":"Label","font_size":12,"color":"000000","bold":false});
    let deck = json!({"version":1,"title":"Groups","width":640,"height":360,"slides":[{"id":"slide-1","title":"Groups","background":"FFFFFF","notes":"","elements":[
        {"type":"group","id":"group","x":100,"y":100,"width":300,"height":200,"view_width":150,"view_height":100,"children":[label]},
        {"type":"text","id":"peer","x":160,"y":150,"width":140,"height":50,"text":"Overlap","font_size":24,"color":"000000","bold":false}
    ]}]});
    let document = execute_request(json!({"op":"new_document","id":"group-test","deck":deck})).unwrap();
    let result = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"min_font_size":20}})).unwrap();
    let findings = result["findings"].as_array().unwrap();
    let overlap = findings.iter().find(|finding| finding["code"] == "TEXT_OVERLAP").unwrap();
    assert!(overlap["element_ids"].as_array().unwrap().contains(&json!("nested")));
    assert!(!findings.iter().any(|finding| finding["code"] == "SMALL_TEXT" && finding["element_ids"].as_array().unwrap().contains(&json!("nested"))));
    for options in [json!({"page_indices":[]}),json!({"page_indices":[0,0]}),json!({"page_indices":[1]}),json!({"min_font_size":0}),json!({"fetch_fonts":true})] {
        assert!(execute_request(json!({"op":"preflight_presentation","document":document,"options":options})).is_err());
    }
}

#[test]
fn authoring_preflight_uses_positioned_text_in_labelled_containers() {
    for (vertical, body_y, label_y) in [("top", 120, 48), ("middle", 80, 160), ("bottom", 80, 274)] {
        let mut scene = document()["deck"].clone();
        scene["slides"][0]["elements"] = json!([
            {"type":"shape","id":"container","preset":"roundRect","x":40,"y":40,"width":400,"height":260,
                "fill":"EEF1FB","stroke":"087F73","stroke_width":1,"text":"Container label","font_size":18,"color":"000000","bold":false,
                "format":{"vertical":vertical,"padding":{"top":8,"bottom":8,"left":12,"right":12}}},
            {"type":"text","id":"body","x":60,"y":body_y,"width":300,"height":30,"text":"Contained text","font_size":18,"color":"000000","bold":false}
        ]);
        let state = execute_request(json!({"op":"new_document","id":"labelled-container","deck":scene})).unwrap();
        let checked = execute_request(json!({"op":"preflight_presentation","document":state})).unwrap();
        assert!(!checked["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "TEXT_OVERLAP"), "{vertical}: {checked}");
        scene["slides"][0]["elements"][1]["y"] = json!(label_y);
        let state = execute_request(json!({"op":"new_document","id":"label-collision","deck":scene})).unwrap();
        let checked = execute_request(json!({"op":"preflight_presentation","document":state})).unwrap();
        assert!(checked["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "TEXT_OVERLAP"), "{vertical}: {checked}");
    }
}

#[test]
fn static_api_exports_files_and_metadata_without_mutation() {
    let mut document = document();
    let first = document["deck"]["slides"][0].clone();
    let mut second = first.clone();
    second["id"] = json!("second");
    second["background"] = json!("FF0000");
    second["inherit_background"] = json!(false);
    let mut deck = document["deck"].clone();
    deck["slides"] = json!([first,second]);
    document = execute_request(json!({"op":"new_document","id":"static-test","deck":deck})).unwrap();
    let before = document.clone();
    for (format, mime, magic, count) in [("png", "image/png", &b"\x89PNG"[..], 2),
        ("jpeg", "image/jpeg", &b"\xff\xd8\xff"[..], 2), ("pdf", "application/pdf", &b"%PDF-"[..], 1)] {
        let result = execute_request(json!({"op":"export_static","document":document,
            "options":{"format":format,"page_indices":[1,0]}})).unwrap();
        let files = result["files"].as_array().unwrap();
        assert_eq!(files.len(), count);
        for file in files {
            let bytes = STANDARD.decode(file["base64"].as_str().unwrap()).unwrap();
            assert!(bytes.starts_with(magic));
            assert_eq!(file["mime_type"], mime);
            assert_eq!(file["byte_length"], bytes.len());
            assert_eq!(file["width"], document["deck"]["width"]);
            assert_eq!(file["height"], document["deck"]["height"]);
            if format == "pdf" {
                assert_eq!(lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(), 2);
                assert_eq!(file["page_indices"], json!([1,0]));
                assert_eq!(file["filename"], "report.pdf");
            }
        }
        if format != "pdf" {
            assert_eq!(files[0]["page_indices"], json!([1]));
            assert_eq!(files[1]["page_indices"], json!([0]));
            assert!(files[0]["filename"].as_str().unwrap().contains("002"));
            let bytes = STANDARD.decode(files[0]["base64"].as_str().unwrap()).unwrap();
            let pixels = image::load_from_memory(&bytes).unwrap().into_rgb8();
            assert!(pixels.get_pixel(0, 0)[0] > 250);
            assert!(pixels.get_pixel(0, 0)[1] < 5);
        }
        assert_eq!(result["office_parity_verified"], false);
        assert_eq!(result["pdf_rasterized"], false);
        assert_eq!(result["pdf_text_outlined"], format == "pdf");
        assert_eq!(result["pdf_tagged"], format == "pdf");
        assert_eq!(result["pdf_searchable_text"], format == "pdf");
        assert_eq!(result["pdf_selectable_text"], format == "pdf");
        assert_eq!(result["pdf_semantic_overlay"], format == "pdf");
        assert_eq!(result["pdf_editable_text"], false);
        assert_eq!(result["pdf_ua_certified"], false);
        assert!(result["warnings"].is_array());
    }
    assert_eq!(document, before);
}

#[test]
fn authoring_preview_handles_minimum_contact_sheets_and_strict_output_budgets() {
    let slides: Vec<Value> = (0..8).map(|index| json!({"id":format!("page-{index}"),"title":"Preview","background":"FFFFFF","notes":"","elements":[]})).collect();
    let document = execute_request(json!({"op":"new_document","id":"preview-bounds","deck":{"version":1,"title":"Preview","width":4096,"height":4096,"slides":slides}})).unwrap();
    for (layout, count) in [("contact_sheet", 1), ("pages", 8)] {
        let result = execute_request(json!({"op":"preview_presentation","document":document,"options":{"layout":layout,"max_dimension":160}})).unwrap();
        assert_eq!(result["images"].as_array().unwrap().len(), count);
        for image in result["images"].as_array().unwrap() {
            let bytes = STANDARD.decode(image["base64"].as_str().unwrap()).unwrap();
            let pixels = image::load_from_memory(&bytes).unwrap();
            assert!(pixels.width() <= 160 && pixels.height() <= 160);
            assert_eq!(image["byte_length"], bytes.len());
        }
    }
    for options in [json!({"max_output_bytes":1}),json!({"max_output_bytes":2097153}),json!({"max_dimension":159}),json!({"max_dimension":1601}),json!({"page_indices":[0,0]}),json!({"path":"outside"})] {
        assert!(execute_request(json!({"op":"preview_presentation","document":document,"options":options})).is_err());
    }
}

#[test]
fn authoring_preflight_matches_fill_opacity_visibility_and_connected_nodes() {
    let deck = json!({"version":1,"title":"Visibility","width":360,"height":640,"slides":[{"id":"portrait","title":"Visibility","background":"FFFFFF","notes":"","elements":[
        {"type":"shape","id":"transparent-text","preset":"rect","x":30,"y":30,"width":180,"height":14,"fill":"FFFFFF","stroke":"FFFFFF","stroke_width":0,"text":"Visible text","font_size":16,"color":"000000","bold":false,"visual":{"opacity":0}},
        {"type":"text","id":"rotated","x":0,"y":10,"width":200,"height":50,"text":"Rotated","font_size":24,"color":"000000","bold":false,"visual":{"rotation":45}},
        {"type":"shape","id":"endpoint","preset":"rect","x":50,"y":300,"width":100,"height":80,"fill":"FFFFFF","stroke":"000000","stroke_width":1,"text":"Node","font_size":20,"color":"000000","bold":false},
        {"type":"connector","id":"attached","x":100,"y":330,"width":180,"height":1,"color":"000000","stroke_width":2,"arrow":true,"start":{"element_id":"endpoint","site":1}},
        {"type":"text","id":"hidden","x":10,"y":440,"width":60,"height":8,"text":"Hidden overflow","font_size":24,"color":"000000","bold":false,"visual":{"hidden":true}}
    ]}]});
    let document = execute_request(json!({"op":"new_document","id":"visibility","deck":deck})).unwrap();
    let result = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
    let findings = result["findings"].as_array().unwrap();
    let clipped = findings.iter().find(|finding| finding["code"] == "TEXT_OVERFLOW" && finding["element_ids"].as_array().unwrap().contains(&json!("transparent-text"))).unwrap();
    assert!(clipped["bounds"]["width"].as_f64().unwrap() > 0.0);
    assert!(findings.iter().any(|finding| finding["code"] == "OFF_SLIDE" && finding["element_ids"].as_array().unwrap().contains(&json!("rotated"))));
    assert!(!findings.iter().any(|finding| finding["code"] == "CONNECTOR_LABEL_INTERFERENCE" && finding["element_ids"].as_array().unwrap().contains(&json!("endpoint"))));
    assert!(!findings.iter().any(|finding| finding["element_ids"].as_array().unwrap().contains(&json!("hidden"))));
}

#[test]
fn authoring_preflight_ignores_unrendered_master_and_layout_placeholders() {
    let mut deck=document()["deck"].clone();
    let placeholder=json!({"type":"text","id":"phantom","x":20,"y":20,"width":200,"height":40,"text":"Not rendered","font_size":8,"color":"000000","bold":false,"format":{"placeholder":{"kind":"title","index":0}}});
    deck["design"]["masters"][0]["elements"]=json!([placeholder]);
    deck["slides"][0]["elements"]=json!([{"type":"text","id":"visible","x":20,"y":20,"width":200,"height":40,"text":"Visible","font_size":24,"color":"000000","bold":false}]);
    let document=execute_request(json!({"op":"new_document","id":"placeholder-preflight","deck":deck})).unwrap();
    let result=execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
    assert!(!result["findings"].as_array().unwrap().iter().any(|finding|finding["element_ids"].as_array().unwrap().contains(&json!("phantom"))),"{result}");
}

#[test]
fn slide_revision_preview_is_scoped_and_native_apply_is_one_exact_undo() {
    let mut deck = document()["deck"].clone();
    deck["slides"][0]["elements"] = json!([{ "type":"text","id":"label","x":50,"y":50,"width":280,"height":60,"text":"Before","font_size":24,"color":"000000","bold":false }]);
    let mut second = deck["slides"][0].clone();
    second["id"] = json!("untouched");
    second["elements"][0]["id"] = json!("other-label");
    deck["slides"].as_array_mut().unwrap().push(second);
    let authored = execute_request(json!({"op":"new_document","id":"revision-author","deck":deck})).unwrap();
    let source = execute_request(json!({"op":"export_presentation","document":authored})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"revision-native","base64":source["base64"]})).unwrap();
    let document = opened["document"].clone();
    let slide_id = document["deck"]["slides"][0]["id"].clone();
    let element_id = document["deck"]["slides"][0]["elements"][0]["id"].clone();
    let edits = json!([
        {"op":"set_text_frame","id":element_id,"x":60,"y":80,"width":400,"height":80},
        {"op":"replace_text","id":element_id,"text":"After"}
    ]);
    let request = json!({"op":"preview_slide_revision","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"slide_id":slide_id,"edits":edits,"max_dimension":640});
    let preview = execute_request(request.clone()).unwrap();
    assert_eq!(preview["base_hash"], document["hash"]);
    assert_ne!(preview["candidate_hash"], document["hash"]);
    assert_ne!(preview["before"]["images"][0]["sha256"], preview["after"]["images"][0]["sha256"]);
    assert_eq!(preview["before"]["pages"][0]["slide_id"], slide_id);
    assert_eq!(preview["affected_ids"], json!([element_id]));
    assert!(preview.get("document").is_none());
    let mut apply = request.clone();
    apply["op"] = json!("apply_slide_revision");
    apply.as_object_mut().unwrap().remove("max_dimension");
    apply["candidate_hash"] = preview["candidate_hash"].clone();
    let changed = execute_request(apply.clone()).unwrap();
    assert_eq!(changed["document"]["revision"], document["revision"].as_u64().unwrap() + 1);
    assert_eq!(changed["document"]["deck"]["slides"][1], document["deck"]["slides"][1]);
    assert_eq!(changed["document"]["origin"], document["origin"]);
    assert_eq!(changed["document"]["deck"]["slides"][0]["elements"][0]["font_size"], document["deck"]["slides"][0]["elements"][0]["font_size"]);
    let restored = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
    assert_eq!(execute_request(json!({"op":"export_presentation","document":restored["document"]})).unwrap()["base64"], source["base64"]);
    for field in ["expected_hash", "candidate_hash"] {
        let mut invalid = apply.clone(); invalid[field] = json!("0".repeat(64));
        assert!(execute_request(invalid).is_err());
    }
    apply["document"] = changed["document"].clone();
    assert!(execute_request(apply).is_err());
    assert_eq!(execute_request(json!({"op":"verify_recovery","document":document})).unwrap(), document);
}

#[test]
fn slide_revision_rejects_unknown_locked_or_out_of_scope_edits() {
    let mut deck = document()["deck"].clone();
    deck["slides"][0]["elements"] = json!([{ "type":"text","id":"locked","x":50,"y":50,"width":280,"height":60,"text":"Before","font_size":24,"color":"000000","bold":false,"visual":{"locked":true} }]);
    let document = execute_request(json!({"op":"new_document","id":"revision-locked","deck":deck})).unwrap();
    for edits in [json!([]), json!([{"op":"replace_text","id":"missing","text":"No"}]),json!([{"op":"replace_text","id":"locked","text":"No"}]),json!([{"op":"remove","id":"locked"}]),json!([{"op":"set_text_frame","id":"locked","x":0,"y":0,"width":300,"height":100}])] {
        assert!(execute_request(json!({"op":"preview_slide_revision","document":document,"expected_revision":0,"expected_hash":document["hash"],"slide_id":"slide-1","edits":edits})).is_err());
    }
}

#[test]
fn slide_revision_managed_updates_keep_metadata_and_reject_manual_changes() {
    let part=json!({"version":1,"preset":"list-horizontal/balanced","title":"Steps","data":{"kind":"items","items":[{"label":"Check","detail":"Review"},{"label":"Act","detail":"Proceed"}]}});
    let graph=json!({"version":1,"title":"Route","nodes":[{"id":"first","label":"Start","x":100,"y":140},{"id":"second","label":"End","x":620,"y":140}],"edges":[{"id":"link","source":"first","target":"second","label":"Next"}]});
    for (insert,update,spec) in [("insert_part","update_part",part),("insert_graph","update_graph",graph)] {
        let base=document();
        let document=execute_request(json!({"op":insert,"document":base,"expected_revision":0,"slide_id":"slide-1","id":"managed","spec":spec})).unwrap()["document"].clone();
        let mut revised=spec.clone();revised["title"]=json!("Revised");
        let edits=json!([{"op":update,"id":"managed","spec":revised}]);
        let preview=execute_request(json!({"op":"preview_slide_revision","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"slide_id":"slide-1","edits":edits,"max_dimension":320})).unwrap();
        assert_eq!(preview["stale_part_ids"],json!([]));
        let changed=execute_request(json!({"op":"apply_slide_revision","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"slide_id":"slide-1","edits":edits,"candidate_hash":preview["candidate_hash"]})).unwrap();
        assert_eq!(changed["document"]["parts"][0]["stale"],false);
        let undo=execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]})).unwrap();
        assert_eq!(undo["document"]["hash"],document["hash"]);
        let root=&document["deck"]["slides"][0]["elements"][0];
        let (child_index,child)=root["children"].as_array().unwrap().iter().enumerate().find(|(_,element)|element.get("text").is_some()).unwrap();
        let manual=execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/0/elements/0/children/{child_index}/text"),"value":format!("{} changed",child["text"].as_str().unwrap())}]}})).unwrap()["document"].clone();
        assert_eq!(manual["parts"][0]["stale"],true);
        let error=execute_request(json!({"op":"preview_slide_revision","document":manual,"expected_revision":manual["revision"],"expected_hash":manual["hash"],"slide_id":"slide-1","edits":edits})).unwrap_err();
        assert!(error.to_string().contains("stale"),"{error}");
    }
}

#[test]
fn static_api_and_recovery_reject_untrusted_content_and_options() {
    let document = document();
    assert_eq!(execute_request(json!({"op":"verify_recovery","document":document})).unwrap(), document);
    for options in [json!({"format":"svg"}), json!({"path":"outside"}), json!({"page_indices":[]}),
        json!({"page_indices":[0,0]}), json!({"scale":16}), json!({"max_output_bytes":1}),
        json!({"max_output_bytes":33554433})] {
        assert!(execute_request(json!({"op":"export_static","document":document,"options":options})).is_err());
    }
    for field in ["hash", "shape", "origin"] {
        let mut tampered = document.clone();
        match field {
            "hash" => tampered["hash"] = json!("0".repeat(64)),
            "shape" => tampered["deck"]["slides"][0]["elements"] = json!([{"type":"script"}]),
            _ => tampered["origin"] = json!({"base64":"0M8R4KGxGuE=","sha256":"0".repeat(64),"native":true}),
        }
        for op in ["verify_recovery", "export_static"] {
            let mut request = json!({"op":op,"document":tampered});
            if op == "export_static" { request["options"] = json!({}); }
            assert!(execute_request(request).is_err());
        }
    }
    assert!(execute_request(json!({"op":"verify_recovery","document":document,"trust_hash":true})).is_err());
    assert!(execute_request(json!({"op":"export_static","document":document,"options":{},"path":"outside"})).is_err());
    assert!(execute_request(json!({"op":"verify_recovery","document":"x".repeat(4*1024*1024)})).is_err());
    let schema = serde_json::to_value(schemars::schema_for!(aislide_core::export_static::ExportOptions)).unwrap();
    assert_eq!(schema["additionalProperties"], false);
}

#[test]
fn static_api_rejects_a_valid_bundle_exceeding_the_json_response_budget() {
    let mut seed = 17u32;
    let pixels = image::RgbImage::from_fn(512, 512, |_column, _row| {
        let mut channels = [0u8; 3];
        for channel in &mut channels {
            seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
            *channel = seed as u8;
        }
        image::Rgb(channels)
    });
    let mut image_bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut image_bytes, 45).encode_image(&pixels).unwrap();
    let base64 = STANDARD.encode(image_bytes);
    let slides: Vec<Value> = (0..5).map(|index| json!({"id":format!("page-{index}"),"title":"Noise","background":"FFFFFF","notes":"",
        "elements":[{"type":"picture","id":format!("image-{index}"),"x":0,"y":0,"width":512,"height":512,"base64":base64,"mime_type":"image/jpeg","alt":"Synthetic noise","crop":{}}]})).collect();
    let document = execute_request(json!({"op":"new_document","id":"large-bundle","deck":{"version":1,"title":"Noise","width":512,"height":512,"slides":slides}})).unwrap();
    let deck = serde_json::from_value(document["deck"].clone()).unwrap();
    let raw = aislide_core::export_static::export_static(&deck, &Default::default()).unwrap();
    assert!(raw.artifacts.iter().map(|file| file.bytes.len()).sum::<usize>() > aislide_core::limits::LEGACY.request_bytes * 3 / 4);
    let failure = execute_request(json!({"op":"export_static","document":document,"options":{"format":"png"}})).unwrap_err();
    assert!(failure.to_string().contains("4 MiB JSON protocol"), "{failure}");
    assert_eq!(execute_request(json!({"op":"verify_recovery","document":document})).unwrap(), document);
}

#[test]
fn static_api_selects_any_32_pages_from_128_without_modifying_document() {
    let mut deck = json!({"version":1,"title":"Static selection","width":320,"height":320,"slides":[]});
    deck["width"] = json!(320);
    deck["height"] = json!(320);
    deck["slides"] = Value::Array((0..128).map(|index| json!({"id":format!("page-{index}"),"title":"Selected","background":"FFFFFF","notes":"","elements":[]})).collect());
    let document = execute_request(json!({"op":"new_document","id":"static-128","deck":deck})).unwrap();
    for pages in [vec![127,64,0], (96..128).rev().collect()] {
        let output = execute_request(json!({"op":"export_static","document":document,"options":{"format":"pdf","page_indices":pages}})).unwrap();
        assert_eq!(output["files"][0]["page_indices"], json!(pages));
        let bytes = STANDARD.decode(output["files"][0]["base64"].as_str().unwrap()).unwrap();
        assert_eq!(lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(), pages.len());
    }
    for options in [json!({"format":"pdf"}), json!({"format":"pdf","page_indices":(0..33).collect::<Vec<_>>()})] {
        let error = execute_request(json!({"op":"export_static","document":document,"options":options})).unwrap_err();
        assert!(error.to_string().contains("1-32 pages"), "{error}");
    }
    assert_eq!(execute_request(json!({"op":"verify_recovery","document":document})).unwrap(), document);
}

/// A deck with these elements on its first slide and a small text, which preflight reports, on the second.
fn two_slides(elements: Value) -> Value {
    let mut deck = document()["deck"].clone();
    deck["slides"][0]["elements"] = elements;
    let mut second = deck["slides"][0].clone();
    second["id"] = json!("second");
    second["elements"] = json!([{"type":"text","id":"small","x":64,"y":64,"width":400,"height":40,"text":"Another slide","font_size":9,"color":"000000","bold":false}]);
    deck["slides"].as_array_mut().unwrap().push(second);
    execute_request(json!({"op":"new_document","id":"two-slides","deck":deck})).unwrap()
}

fn reopened(document: &Value) -> Value {
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    execute_request(json!({"op":"open_presentation","id":"opened","base64":exported["base64"]})).unwrap()["document"].clone()
}

/// Checks, previews and delivers both slides of the deck and gives the findings back.
fn checked_and_delivered(document: &Value) -> Vec<Value> {
    let checked = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0,1]}})).unwrap();
    let preview = execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0,1],"max_dimension":640}})).unwrap();
    assert_eq!(preview["pages"].as_array().unwrap().len(), 2);
    let delivery = execute_request(json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"pdf":true,"preview":"none","preflight":false}})).unwrap();
    assert!(delivery["files"].as_array().unwrap().iter().any(|file| file["kind"] == "pdf"), "{}", delivery["status"]);
    let findings = checked["findings"].as_array().unwrap().clone();
    assert!(findings.iter().any(|finding| finding["code"] == "SMALL_TEXT" && finding["slide_id"] == "second"), "the other slide is checked as well: {findings:?}");
    findings
}

/// Issue #156: one tab anywhere stopped the preview, the preflight and the delivery of the whole deck. Text that is aligned to the left is
/// drawn as PowerPoint draws it; elsewhere a warning names the element.
#[test]
fn issue156_a_tab_does_not_stop_the_check_and_the_delivery_of_a_deck() {
    let text = |id: &str, y: f64, format: Value| json!({"type":"text","id":id,"x":64,"y":y,"width":500,"height":50,"text":"Total\t120","font_size":20,"color":"000000","bold":false,"format":format});
    let source = two_slides(json!([
        text("left", 64.0, json!({})), text("centred", 120.0, json!({"alignment":"center"})),
        {"type":"shape","id":"shape","x":600,"y":64,"width":400,"height":60,"preset":"rect","fill":"FFFFFF","stroke":"000000","stroke_width":1,"text":"Name\tRole","font_size":20,"color":"000000","bold":false,"format":{"alignment":"left"}},
        {"type":"table","id":"table","x":600,"y":150,"width":400,"height":120,"rows":[["Item","Amount\tyen"],["One","1"]],"font_size":16},
        {"type":"chart","id":"chart","x":64,"y":300,"width":600,"height":300,"kind":"column","categories":["Q1\t2026","Q2"],"series":[{"name":"Sales\tplan","values":[12,42],"color":"FF0000"}]}
    ]));
    for (name, document) in [("authored", source.clone()), ("opened", reopened(&source))] {
        let findings = checked_and_delivered(&document);
        let tabs: Vec<_> = findings.iter().filter(|finding| finding["code"] == "TAB_APPROXIMATION").collect();
        let mut elements: Vec<_> = tabs.iter().map(|finding| finding["element_ids"][0].as_str().unwrap()).collect();
        elements.sort_unstable();
        assert_eq!(elements, ["centred", "chart", "table"], "{name}: {tabs:?}");
        assert!(tabs.iter().all(|finding| finding["severity"] == "warning" && finding["suggestions"].to_string().contains("tab")), "{name}: {tabs:?}");
        assert!(tabs.iter().any(|finding| finding["message"].as_str().unwrap().contains("cell [1,2]")), "{name}: {tabs:?}");
        assert!(tabs.iter().any(|finding| finding["message"].as_str().unwrap().contains("categories[0], series[0].name")), "{name}: {tabs:?}");
        assert!(!findings.iter().any(|finding| finding["severity"] == "error"), "{name}: {findings:?}");
        assert_eq!(document["deck"]["slides"][0]["elements"][0]["text"], "Total\t120", "{name}: the deck and the file keep the tab");
    }
}

/// Issue #156: the tab stops that a presentation from elsewhere sets are used, and the ones that are not drawn exactly are reported.
#[test]
fn issue156_an_opened_presentation_with_its_own_tab_stops_is_drawn_and_checked() {
    let source = two_slides(json!([{"type":"text","id":"text","x":64,"y":64,"width":600,"height":60,"text":"A\tB","font_size":20,"color":"000000","bold":false}]));
    let exported = execute_request(json!({"op":"export_presentation","document":source})).unwrap();
    let distance = |stops: &str| {
        let mut package = aislide_core::package::Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        let run = parsed.descendants().find(|node| node.tag_name().name() == "t" && node.text() == Some("A\tB")).unwrap();
        let paragraph = run.ancestors().find(|node| node.tag_name().name() == "p").unwrap();
        let list = format!("<a:tabLst>{stops}</a:tabLst>");
        let mut changed = xml.clone();
        match paragraph.children().find(|node| node.tag_name().name() == "pPr") {
            Some(node) if xml[node.range()].ends_with("/>") => changed.replace_range(node.range().end - 2..node.range().end, &format!(">{list}</a:pPr>")),
            Some(node) => changed.insert_str(node.range().end - "</a:pPr>".len(), &list),
            None => changed.insert_str(paragraph.range().start + xml[paragraph.range()].find('>').unwrap() + 1, &format!("<a:pPr>{list}</a:pPr>")),
        }
        package.replace_part("ppt/slides/slide1.xml", changed.into_bytes()).unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"stops","base64":STANDARD.encode(package.save().unwrap())})).unwrap()["document"].clone();
        let findings = checked_and_delivered(&opened);
        // The columns of the picture where a letter starts: ink after at least four columns without.
        let preview = execute_request(json!({"op":"preview_presentation","document":opened,"options":{"page_indices":[0],"max_dimension":1280}})).unwrap();
        let picture = image::load_from_memory(&STANDARD.decode(preview["images"][0]["base64"].as_str().unwrap()).unwrap()).unwrap().into_luma8();
        assert_eq!(picture.width(), 1280);
        let inked: Vec<u32> = (64..664).filter(|column| (64..124).any(|row| picture.get_pixel(*column, row).0[0] < 128)).collect();
        let starts: Vec<u32> = inked.iter().copied().filter(|column| !(1..=4).any(|step| inked.contains(&(column - step)))).collect();
        assert_eq!(starts.len(), 2, "{stops}: {starts:?}");
        (i64::from(starts[1] - starts[0]), findings.iter().any(|finding| finding["code"] == "TAB_APPROXIMATION"))
    };
    let (inch, reported) = distance("");
    assert!((92..=100).contains(&inch) && !reported, "{inch}, {reported}");
    for (position, expected) in [(1905000, 200), (285750, 30)] {
        let (distance, reported) = distance(&format!("<a:tab pos=\"{position}\" algn=\"l\"/>"));
        assert!((distance - inch - (expected - 96)).abs() <= 1 && !reported, "{position}: {distance} and {inch}, {reported}");
    }
    assert!(distance("<a:tab pos=\"1905000\" algn=\"r\"/>").1, "text that ends at a stop is reported");
}

/// Issue #158: a table whose rows are smaller than the padding of their cells stopped the preflight and the preview of the whole deck without
/// saying where. It is a finding of its own now, one for the table and not one for each of its 96 cells.
#[test]
fn issue158_a_table_without_room_for_its_padding_is_one_finding_and_the_other_slides_are_checked() {
    let rows: Vec<Vec<String>> = (0..12).map(|row| (0..8).map(|column| format!("{row}-{column}")).collect()).collect();
    let table = |id: &str, y: f64, height: f64| json!({"type":"table","id":id,"x":64,"y":y,"width":200,"height":height,"rows":rows,"font_size":16});
    let document = two_slides(json!([table("tiny", 100.0, 60.0)]));
    let checked = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0,1]}})).unwrap();
    let findings = checked["findings"].as_array().unwrap();
    let overflow: Vec<_> = findings.iter().filter(|finding| finding["code"] == "TEXT_OVERFLOW").collect();
    assert_eq!(overflow.len(), 1, "{overflow:?}");
    assert_eq!((&overflow[0]["element_ids"], &overflow[0]["severity"], &overflow[0]["slide_id"]), (&json!(["tiny"]), &json!("error"), &json!("slide-1")));
    let message = overflow[0]["message"].as_str().unwrap();
    for part in ["smaller than its padding", "table tiny", "cell [1,1]", "and 91 more"] { assert!(message.contains(part), "{part}: {message}"); }
    assert!(findings.iter().any(|finding| finding["code"] == "SMALL_TEXT" && finding["slide_id"] == "second"), "{findings:?}");
    assert!(execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0,1],"max_dimension":640}})).is_ok());

    // Three tables with too little room for their text came to more findings than a report holds, one for each cell.
    let document = two_slides(json!([table("first", 20.0, 180.0), table("middle", 240.0, 180.0), table("third", 460.0, 180.0)]));
    let checked = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0,1]}})).unwrap();
    let overflow: Vec<_> = checked["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "TEXT_OVERFLOW").map(|finding| finding["element_ids"][0].as_str().unwrap()).collect();
    assert_eq!(overflow, ["first", "middle", "third"]);
}

/// Issue #158: a line break in a chart label passed the authoring and came out as a text overflow that did not say where. Authoring refuses
/// it at its place; an opened chart that has one is drawn with a space, and a warning says so.
#[test]
fn issue158_a_line_break_in_a_chart_label_is_refused_where_it_is_written_and_reported_where_it_is_opened() {
    let part = |pointer: &str, value: &str| {
        let mut spec = json!({"version":1,"preset":"vertical-bar-graph/balanced","title":"Column chart","subtitle":"Synthetic example","data":{"kind":"chart","categories":["Q1","Q2","Q3","Q4"],"series":[{"name":"Primary","values":[12,24,18,30]}],"x_axis":"Quarter","y_axis":"Units"}});
        *spec.pointer_mut(pointer).unwrap() = json!(value);
        spec
    };
    let base = document();
    let apply = |document: &Value, operation: Value| execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[operation]}));
    for (pointer, place) in [("/data/categories/1", "categories[1]"), ("/data/series/0/name", "series[0].name"), ("/data/x_axis", "x_axis"), ("/data/y_axis", "y_axis")] {
        for preset in ["vertical-bar-graph/balanced", "horizontal-bar-graph/focus", "line-graph/labeled"] {
            let mut spec = part(pointer, "Two\nlines");
            spec["preset"] = json!(preset);
            for error in [execute_request(json!({"op":"create_part","id":"p1","spec":spec})).unwrap_err(), apply(&base, json!({"op":"add_part","slide_id":"slide-1","id":"p1","spec":spec})).unwrap_err()] {
                let error = error.to_string();
                assert!(error.contains(&format!("{preset} {place} must be one line")) && error.contains("Two / lines"), "{error}");
            }
        }
    }
    let added = apply(&base, json!({"op":"add_part","slide_id":"slide-1","id":"p1","spec":part("/data/categories/1", "Q2 2026")})).unwrap()["document"].clone();
    assert!(apply(&added, json!({"op":"update_part","slide_id":"slide-1","id":"p1","spec":part("/data/categories/1", "Q2\r\n2026")})).unwrap_err().to_string().contains("categories[1] must be one line"));

    let chart = |label: &str| json!({"type":"chart","id":"chart","x":64,"y":100,"width":600,"height":300,"kind":"column","categories":["Q1",label],"series":[{"name":"Sales","values":[12,42],"color":"FF0000"}]});
    let group = json!({"type":"group","id":"group","x":64,"y":100,"width":600,"height":300,"view_width":1280,"view_height":720,"children":[chart("Q2\n2026")]});
    for element in [chart("Q2\n2026"), group] {
        let error = apply(&base, json!({"op":"add_elements","slide_id":"slide-1","elements":[element]})).unwrap_err().to_string();
        assert!(error.contains("chart chart categories[1] must be one line"), "{error}");
    }

    // A deck that has one already, as a presentation from elsewhere may, opens, is drawn and can be edited.
    let source = two_slides(json!([chart("Q2\n2026")]));
    let opened = reopened(&source);
    let chart_of = |document: &Value| document["deck"]["slides"][0]["elements"][0].clone();
    assert_eq!(chart_of(&opened)["categories"][1], "Q2\n2026");
    for document in [&source, &opened] {
        let findings = checked_and_delivered(document);
        let found: Vec<_> = findings.iter().filter(|finding| finding["code"] == "CHART_LABEL_LINE_BREAK").collect();
        assert!(found.len() == 1 && found[0]["severity"] == "warning" && found[0]["message"].as_str().unwrap().contains("categories[1]"), "{findings:?}");
        assert!(!findings.iter().any(|finding| finding["code"] == "TEXT_OVERFLOW"), "{findings:?}");
    }
    let id = chart_of(&opened)["id"].clone();
    let options = apply(&opened, json!({"op":"update_chart","slide_id":"slide-1","id":id,"options":{"legend":"hidden"}})).unwrap()["document"].clone();
    assert_eq!(chart_of(&options)["categories"], chart_of(&opened)["categories"]);
    let renamed = apply(&opened, json!({"op":"update_chart","slide_id":"slide-1","id":id,"categories":["First","Q2\n2026"]})).unwrap()["document"].clone();
    assert_eq!(chart_of(&renamed)["categories"], json!(["First","Q2\n2026"]));
    let error = apply(&opened, json!({"op":"update_chart","slide_id":"slide-1","id":id,"categories":["Fir\nst","Q2\n2026"]})).unwrap_err().to_string();
    assert!(error.contains("categories[0] must be one line"), "{error}");
}

/// The page and the element of each warning of an answer with this code.
fn warned(answer: &Value, code: &str) -> Vec<(u64, String)> {
    answer["render_warnings"].as_array().into_iter().flatten().filter(|warning| warning["code"] == code)
        .map(|warning| (warning["page_index"].as_u64().unwrap(), warning["element_id"].as_str().unwrap().to_owned())).collect()
}

/// A request that edits this document as it is.
fn edited(document: &Value, op: &str, fields: Value) -> Value {
    let mut request = json!({"op":op,"document":document,"expected_revision":document["revision"]});
    request.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    execute_request(request).unwrap_or_else(|error| panic!("{op}: {error}"))
}

const LONG: &str = "Synthetic words that need several lines in a narrow frame, and far more height than one of them has";

/// A slide with a text in a frame that has room for one line.
fn one_line() -> Value {
    let mut deck = document()["deck"].clone();
    deck["slides"][0]["elements"] = json!([{"type":"text","id":"words","x":40,"y":40,"width":240,"height":40,"text":"Short","font_size":24,"color":"000000","bold":false}]);
    execute_request(json!({"op":"new_document","id":"one-line","deck":deck})).unwrap()
}

#[test]
fn a_revision_reports_only_what_its_last_step_leaves() {
    let document = one_line();
    let long = json!({"op":"replace_text","id":"words","text":LONG});
    let tall = json!({"op":"set_text_frame","id":"words","x":40,"y":40,"width":800,"height":400});
    let low = json!({"op":"set_text_frame","id":"words","x":40,"y":40,"width":240,"height":40});
    for (edits, overflow) in [(json!([long]), 1), (json!([long, tall]), 0), (json!([tall, long]), 0), (json!([tall, long, low]), 1), (json!([long, long]), 1)] {
        let at = json!({"expected_hash":document["hash"],"slide_id":"slide-1","edits":edits});
        let preview = edited(&document, "preview_slide_revision", at.clone());
        let mut fields = at; fields["candidate_hash"] = preview["candidate_hash"].clone();
        let applied = edited(&document, "apply_slide_revision", fields);
        assert_eq!(warned(&applied, "TEXT_OVERFLOW"), vec![(0_u64, "words".to_owned()); overflow], "{edits}");
        assert_eq!(preview["render_warnings"], applied["render_warnings"], "{edits}: the preview says it before");
    }
}

#[test]
fn a_batch_reports_the_room_of_new_words_as_it_leaves_them() {
    let document = one_line();
    let words = json!({"op":"set_rich_text","slide_id":"slide-1","id":"words","paragraphs":[{"runs":[{"text":LONG}]}]});
    let tall = json!({"op":"set_frame","slide_id":"slide-1","id":"words","frame":{"x":40,"y":40,"width":800,"height":400}});
    let gone = json!({"op":"remove_elements","slide_id":"slide-1","ids":["words"]});
    for (operations, overflow) in [(json!([words]), 1), (json!([words, tall]), 0), (json!([words, gone]), 0)] {
        let answer = edited(&document, "apply_operations", json!({"expected_hash":document["hash"],"operations":operations}));
        assert_eq!(warned(&answer, "TEXT_OVERFLOW"), vec![(0_u64, "words".to_owned()); overflow], "{operations}");
    }
}

#[test]
fn every_edit_of_a_part_says_that_it_went_stale() {
    let spec = json!({"version":1,"preset":"list-horizontal/balanced","title":"Steps","data":{"kind":"items","items":[{"label":"Check","detail":"Review"},{"label":"Act","detail":"Proceed"}]}});
    let inserted = edited(&document(), "insert_part", json!({"slide_id":"slide-1","id":"managed","spec":spec}));
    assert!(warned(&inserted, "MANAGED_PART_STALE").is_empty());
    let document = &inserted["document"];
    let (index, child) = document["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().enumerate()
        .find(|(_, child)| child["text"].as_str().is_some_and(|text| !text.is_empty())).unwrap();
    let color = json!({"slide_id":"slide-1","id":child["id"],"start":0,"end":1,"style":{"color":"AA0000"}});
    let written = execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
        {"op":"replace","path":format!("/deck/slides/0/elements/0/children/{index}/text"),"value":format!("{} changed", child["text"].as_str().unwrap())}]}})).unwrap();
    let formatted = edited(document, "format_text", color.clone());
    let framed = edited(document, "apply_operations", json!({"expected_hash":document["hash"],"operations":[{"op":"set_frame","slide_id":"slide-1","id":"managed","frame":{"x":80,"y":120,"width":600,"height":240}}]}));
    for (name, answer) in [("words that a client writes", &written), ("a look of its text", &formatted), ("another size", &framed)] {
        assert_eq!(answer["document"]["parts"][0]["stale"], true, "{name}");
        assert_eq!(warned(answer, "MANAGED_PART_STALE"), vec![(0_u64, "managed".to_owned())], "{name}");
    }
    // Only the edit that did it says so.
    assert!(warned(&edited(&formatted["document"], "format_text", { let mut other = color; other["style"]["color"] = json!("00AA00"); other }), "MANAGED_PART_STALE").is_empty());
    let undone = edited(&formatted["document"], "undo_transaction", json!({"receipt":formatted["receipt"]}));
    assert!(warned(&edited(&undone["document"], "undo_transaction", json!({"receipt":undone["receipt"]})), "MANAGED_PART_STALE").is_empty(), "a redo repeats no warning");
    let mut other = spec; other["title"] = json!("Other steps");
    assert!(warned(&edited(document, "update_part", json!({"slide_id":"slide-1","id":"managed","spec":other})), "MANAGED_PART_STALE").is_empty());
}
