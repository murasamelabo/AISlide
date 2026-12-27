use aislide_core::execute_request;
use serde_json::{Value, json};

fn text_deck(slides: usize) -> Value {
    let report = execute_request(json!({"op":"sample"})).unwrap();
    let compiled = execute_request(json!({"op":"compile","report":report})).unwrap();
    let mut deck = compiled["deck"].clone();
    let slide = deck["slides"][0].clone();
    deck["slides"] = Value::Array((0..slides).map(|index| {
        let mut copy = slide.clone();
        copy["id"] = json!(format!("synthetic-{index}"));
        copy
    }).collect());
    deck
}

#[test]
fn large_profile_roundtrips_256_custom_identities_with_request_local_limits() {
    let mut deck = text_deck(256);
    let mut design = execute_request(json!({"op":"design_defaults"})).unwrap();
    let master = design["masters"][0].clone();
    let layout = design["layouts"][0].clone();
    design["masters"] = json!((0..8).map(|index| { let mut next = master.clone(); next["id"] = json!(format!("custom-master-{index}")); next }).collect::<Vec<_>>());
    design["layouts"] = json!((0..32).map(|index| { let mut next = layout.clone(); next["id"] = json!(format!("custom-layout-{index}")); next["master_id"] = json!(format!("custom-master-{}", index / 4)); next }).collect::<Vec<_>>());
    deck["design"] = design;
    let document = execute_request(json!({"op":"new_document","capacity_profile":"large","id":"large-256","deck":deck})).unwrap();
    assert!(execute_request(json!({"op":"verify_recovery","capacity_profile":"standard","document":document})).is_err());
    let changed = execute_request(json!({"op":"transaction","capacity_profile":"large","document":document,"transaction":{
        "expected_revision":0,"expected_hash":document["hash"],
        "operations":[{"op":"replace","path":"/deck/slides/255/title","value":"Last slide changed"}]
    }})).unwrap();
    let restored = execute_request(json!({"op":"undo_transaction","capacity_profile":"large","document":changed["document"],"expected_revision":1,"receipt":changed["receipt"]})).unwrap();
    assert_eq!(restored["document"]["hash"], document["hash"]);
    let exported = execute_request(json!({"op":"export_presentation","capacity_profile":"large","document":restored["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","capacity_profile":"large","id":"large-native","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["deck"]["slides"][255]["id"], "synthetic-255");
    assert_eq!(reopened["document"]["deck"]["design"]["masters"][7]["id"], "custom-master-7");
    assert_eq!(reopened["document"]["deck"]["design"]["layouts"][31]["id"], "custom-layout-31");
    assert!(execute_request(json!({"op":"validate","capacity_profile":"large","deck":text_deck(257)})).is_err());
    assert!(execute_request(json!({"op":"validate","capacity_profile":"legacy","deck":text_deck(33)})).is_err());
    assert!(execute_request(json!({"op":"validate","capacity_profile":"large","deck":deck})).is_ok());
}

#[test]
fn standard_accepts_64_text_slides_without_changing_the_deck_schema() {
    let result = execute_request(json!({"op":"validate","deck":text_deck(64)})).unwrap();
    assert_eq!(result["slides"], 64);
    assert!(result["deck"].get("capacity_profile").is_none());
}

#[test]
fn profiles_are_explicit_bounded_and_request_local() {
    assert!(execute_request(json!({"op":"validate","capacity_profile":"legacy","deck":text_deck(32)})).is_ok());
    assert!(execute_request(json!({"op":"validate","capacity_profile":"legacy","deck":text_deck(33)})).is_err());
    assert!(execute_request(json!({"op":"validate","capacity_profile":"standard","deck":text_deck(128)})).is_ok());
    assert!(execute_request(json!({"op":"validate","capacity_profile":"standard","deck":text_deck(129)})).is_err());
    assert!(execute_request(json!({"op":"validate","deck":text_deck(256)})).is_ok());
    for profile in [json!("unlimited"), json!(null), json!({"slides":100000})] {
        assert!(execute_request(json!({"op":"sample","capacity_profile":profile})).is_err());
    }
    assert!(execute_request(json!({"op":"validate","deck":text_deck(64)})).is_ok());
}

#[test]
fn oversized_scene_is_rejected_before_typed_deserialization() {
    let mut deck = text_deck(257);
    deck["slides"][0]["elements"][0]["unknown_field"] = json!(true);
    let error = execute_request(json!({"op":"validate","deck":deck})).unwrap_err();
    assert!(matches!(error, aislide_core::Error::Limit(_)), "{error}");
}

#[test]
fn medium_document_edits_undoes_exports_and_reopens() {
    let started = std::time::Instant::now();
    let document = execute_request(json!({"op":"new_document","id":"g38-synthetic","deck":text_deck(64)})).unwrap();
    let changed = execute_request(json!({"op":"transaction","document":document,"transaction":{
        "expected_revision":0,"expected_hash":document["hash"],
        "operations":[{"op":"replace","path":"/deck/title","value":"Synthetic G38 changed"}]
    }})).unwrap();
    let restored = execute_request(json!({"op":"undo_transaction","document":changed["document"],
        "expected_revision":1,"receipt":changed["receipt"]})).unwrap();
    assert_eq!(restored["document"]["hash"], document["hash"]);
    assert!(serde_json::to_vec(&changed["receipt"]).unwrap().len() < 1024);
    let exported = execute_request(json!({"op":"export_presentation","document":restored["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"reopened","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["deck"]["slides"].as_array().unwrap().len(), 64);
    println!("G38 synthetic64 document_bytes={} reopened_bytes={} export_encoded_bytes={} elapsed_ms={}",
        serde_json::to_vec(&document).unwrap().len(), serde_json::to_vec(&reopened["document"]).unwrap().len(),
        exported["base64"].as_str().unwrap().len(), started.elapsed().as_millis());
}

#[test]
fn repeated_images_share_media_but_charts_keep_independent_workbooks() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut buffer = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2).write_to(&mut buffer, image::ImageFormat::Png).unwrap();
    let picture = execute_request(json!({"op":"create_picture","id":"shared-picture","base64":STANDARD.encode(buffer.into_inner()),"mime_type":"image/png","alt":"Synthetic"})).unwrap();
    let chart = execute_request(json!({"op":"create_object","id":"independent-chart","kind":"chart"})).unwrap();
    let mut deck = text_deck(4);
    for slide in deck["slides"].as_array_mut().unwrap() {
        slide["elements"].as_array_mut().unwrap().extend([picture.clone(), chart.clone()]);
    }
    let exported = execute_request(json!({"op":"export","deck":deck})).unwrap();
    let package = aislide_core::package::Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(package.parts().keys().filter(|name| name.starts_with("ppt/media/")).count(), 1);
    assert_eq!(package.parts().keys().filter(|name| name.starts_with("ppt/embeddings/")).count(), 4);
    for number in 1..=4 {
        assert!(package.text(&format!("ppt/slides/_rels/slide{number}.xml.rels")).unwrap().contains("../media/image1.png"));
    }
}

#[test]
fn counts_depth_and_image_payload_remain_fail_closed() {
    let rectangle = json!({"type":"rect","id":"r","x":1,"y":1,"width":10,"height":10,"fill":"FFFFFF"});
    let mut deck = text_deck(32);
    for slide in deck["slides"].as_array_mut().unwrap() {
        slide["elements"] = json!((0..256).map(|index| { let mut item = rectangle.clone(); item["id"] = json!(format!("r{index}")); item }).collect::<Vec<_>>());
    }
    assert!(execute_request(json!({"op":"validate","deck":deck})).is_ok());
    let mut extra = deck["slides"][0].clone(); extra["id"] = json!("overflow"); extra["elements"] = json!([rectangle]);
    deck["slides"].as_array_mut().unwrap().push(extra);
    assert!(execute_request(json!({"op":"validate","deck":deck})).unwrap_err().to_string().contains("scene elements"));
    let mut nested = rectangle.clone();
    for depth in 0..=8 {
        nested = json!({"type":"group","id":format!("g{depth}"),"x":0,"y":0,"width":20,"height":20,"view_width":20,"view_height":20,"children":[nested]});
        let mut deck = text_deck(1); deck["slides"][0]["elements"] = json!([nested]);
        assert_eq!(execute_request(json!({"op":"validate","deck":deck})).is_ok(), depth < 8);
    }
    let mut deck = text_deck(1);
    deck["slides"][0]["elements"] = json!([{"type":"picture","id":"large","x":0,"y":0,"width":10,"height":10,"base64":"!".repeat(3*1024*1024+1),"mime_type":"image/png","alt":"Synthetic","crop":{}}]);
    assert!(execute_request(json!({"op":"validate","capacity_profile":"legacy","deck":deck})).unwrap_err().to_string().contains("image payload"));
    deck["slides"][0]["elements"] = json!([{"type":"picture","id":"large","x":0,"y":0,"width":10,"height":10,"base64":"!".repeat(16*1024*1024+1),"mime_type":"image/png","alt":"Synthetic","crop":{}}]);
    assert!(execute_request(json!({"op":"validate","deck":deck})).unwrap_err().to_string().contains("image payload"));
}

fn noisy_picture(seed: u32) -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut state = seed;
    let pixels = (0..536 * 536 * 3).map(|_| {
        state ^= state << 13; state ^= state >> 17; state ^= state << 5;
        state as u8
    }).collect();
    let image = image::RgbImage::from_raw(536, 536, pixels).unwrap();
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    assert!((850_000..880_000).contains(&bytes.get_ref().len()));
    json!({"type":"picture","id":"budget-picture","x":0,"y":0,"width":10,"height":10,
        "base64":STANDARD.encode(bytes.into_inner()),"mime_type":"image/png","alt":"Synthetic noise","crop":{}})
}

fn image_budget_deck() -> Value {
    let mut deck = text_deck(3);
    for slide in deck["slides"].as_array_mut().unwrap() { slide["elements"] = json!([]); }
    deck["design"] = execute_request(json!({"op":"design_defaults"})).unwrap();
    let auxiliary = json!({"name":"Synthetic auxiliary","background":"FFFFFF","theme":deck["design"]["theme"],"elements":[]});
    deck["auxiliary_design"] = json!({"width":720,"height":1280,"notes_master":auxiliary,"handout_master":auxiliary});
    deck
}

#[test]
fn issue18_repeated_payload_is_counted_once_across_all_deck_owners() {
    let picture = noisy_picture(1);
    let mut deck = image_budget_deck();
    for slide in deck["slides"].as_array_mut().unwrap() { slide["elements"] = json!([picture]); }
    for path in ["/design/masters/0/elements", "/design/layouts/0/elements", "/auxiliary_design/notes_master/elements", "/auxiliary_design/handout_master/elements"] {
        *deck.pointer_mut(path).unwrap() = json!([picture]);
    }
    let typed = serde_json::from_value(deck.clone()).unwrap();
    for limits in [&aislide_core::limits::LEGACY, &aislide_core::limits::STANDARD, &aislide_core::limits::LARGE] {
        aislide_core::preflight::deck(&typed, limits).unwrap();
    }
    aislide_core::model::validate_deck(&typed).unwrap();
    assert!(execute_request(json!({"op":"new_document","capacity_profile":"large","id":"image-budget","deck":deck})).is_ok());
    assert!(execute_request(json!({"op":"new_document","capacity_profile":"legacy","id":"image-budget","deck":deck})).is_err());
}

#[test]
fn issue18_distinct_payload_error_identifies_first_crossing_owner() {
    let pictures = [noisy_picture(1), noisy_picture(2), noisy_picture(3)];
    let total: usize = pictures.iter().map(|picture| picture["base64"].as_str().unwrap().len()).sum();
    for (path, owner) in [
        ("/slides/2/elements", "slide synthetic-2"),
        ("/design/masters/0/elements", "master master-1"),
        ("/design/layouts/0/elements", "layout blank"),
        ("/auxiliary_design/notes_master/elements", "notes_master"),
        ("/auxiliary_design/handout_master/elements", "handout_master"),
    ] {
        let mut deck = image_budget_deck();
        deck["slides"][0]["elements"] = json!([pictures[0]]);
        deck["slides"][1]["elements"] = json!([pictures[1]]);
        let mut repeated = pictures[0].clone(); repeated["id"] = json!("repeat");
        *deck.pointer_mut(path).unwrap() = json!([repeated, pictures[2]]);
        let typed = serde_json::from_value(deck).unwrap();
        let error = aislide_core::preflight::deck(&typed, &aislide_core::limits::LEGACY).unwrap_err().to_string();
        for expected in ["deck-wide", "image payload", &format!("{total}"), "3145728", "capacity_profile=legacy", owner, "budget-picture", "placements=4", "distinct_resources=3", "owner_placements=2", "reuse"] {
            assert!(error.contains(expected), "missing {expected}: {error}");
        }
        assert!(error.len() < 1024, "{error}");
        // Under standard/large profiles, 3 noisy pictures (~3.4 MiB base64) now fit within the raised image budgets.
        aislide_core::preflight::standard_deck(&typed).unwrap();
        aislide_core::model::validate_deck(&typed).unwrap();
    }
}

#[test]
fn issue18_retained_svg_is_included_in_unique_payload_identity_and_bytes() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut picture = noisy_picture(1);
    picture["svg"] = json!(STANDARD.encode("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"2\"><rect width=\"2\" height=\"2\"/></svg>"));
    let mut deck = image_budget_deck();
    deck["slides"][0]["elements"] = json!([picture]);
    deck["slides"][1]["elements"] = json!([picture]);
    let mut limits = aislide_core::limits::STANDARD;
    limits.image_encoded_bytes = picture["base64"].as_str().unwrap().len() + picture["svg"].as_str().unwrap().len();
    let typed = serde_json::from_value(deck.clone()).unwrap();
    aislide_core::preflight::deck(&typed, &limits).unwrap();
    aislide_core::model::validate_deck(&typed).unwrap();
    limits.image_encoded_bytes -= 1;
    assert!(aislide_core::preflight::deck(&typed, &limits).unwrap_err().to_string().contains("image payload"));
    limits.image_encoded_bytes = 3 * 1024 * 1024;
    limits.unique_images = 1;
    deck["slides"][1]["elements"][0]["svg"] = json!(STANDARD.encode("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"3\" height=\"2\"/>"));
    let typed = serde_json::from_value(deck).unwrap();
    assert!(aislide_core::preflight::deck(&typed, &limits).unwrap_err().to_string().contains("unique scene images"));
}

fn solid_picture(width: u32, height: u32, color: u8) -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([color, 0, 0]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    json!({"type":"picture","id":format!("solid-{color}"),"x":0,"y":0,"width":10,"height":10,
        "base64":STANDARD.encode(bytes.into_inner()),"mime_type":"image/png","alt":"Synthetic solid","crop":{}})
}

#[test]
fn issue18_duplicate_placements_still_validate_each_placement_and_asset() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let picture = noisy_picture(1);
    let mut deck = image_budget_deck();
    deck["slides"][0]["elements"] = json!([{"type":"group","id":"pictures","x":0,"y":0,"width":100,"height":100,"view_width":100,"view_height":100,
        "children":(0..4).map(|index| { let mut copy = picture.clone(); copy["id"] = json!(format!("copy-{index}")); copy["alt"] = json!(format!("Placement {index}")); copy }).collect::<Vec<_>>()}]);
    let typed = serde_json::from_value(deck.clone()).unwrap();
    aislide_core::model::validate_deck(&typed).unwrap();
    for (field, value) in [("crop", json!({"left":1})), ("alt", json!("a".repeat(501))), ("width", json!(0)),
        ("mime_type", json!("image/jpeg")), ("base64", json!("invalid!")),
        ("svg", json!(STANDARD.encode("<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>")))] {
        let mut invalid = deck.clone(); invalid["slides"][0]["elements"][0]["children"][3][field] = value;
        let typed = serde_json::from_value(invalid).unwrap();
        assert!(aislide_core::model::validate_deck(&typed).is_err(), "accepted invalid {field}");
    }
    for picture in [solid_picture(4097, 1, 0), {
        let mut oversized = solid_picture(1, 1, 0);
        oversized["base64"] = json!(STANDARD.encode(vec![0; 1024 * 1024 + 1])); oversized
    }, {
        let mut oversized = solid_picture(1, 1, 0);
        oversized["svg"] = json!(STANDARD.encode(vec![b' '; 262145])); oversized
    }] {
        let mut invalid = image_budget_deck();
        invalid["auxiliary_design"]["notes_master"]["elements"] = json!([picture]);
        invalid["auxiliary_design"]["handout_master"]["elements"] = json!([picture]);
        let typed = serde_json::from_value(invalid).unwrap();
        assert!(matches!(aislide_core::model::validate_deck(&typed), Err(aislide_core::Error::Limit(_))));
    }
}

#[test]
fn issue18_unique_resource_limit_includes_auxiliary_masters() {
    let mut deck = image_budget_deck();
    deck["slides"][0]["elements"] = json!((0..128).map(|index| solid_picture(1, 1, index)).collect::<Vec<_>>());
    deck["auxiliary_design"]["notes_master"]["elements"] = json!([solid_picture(1, 1, 0)]);
    let typed = serde_json::from_value(deck.clone()).unwrap();
    aislide_core::model::validate_deck(&typed).unwrap();
    deck["auxiliary_design"]["handout_master"]["elements"] = json!([solid_picture(1, 1, 128)]);
    let typed = serde_json::from_value(deck).unwrap();
    let error = aislide_core::preflight::standard_deck(&typed).unwrap_err().to_string();
    for expected in ["deck-wide", "unique scene images", "total=129", "limit=128", "handout_master", "solid-128", "placements=130", "distinct_resources=129"] {
        assert!(error.contains(expected), "missing {expected}: {error}");
    }
}

#[test]
fn issue18_auxiliary_raster_budget_reports_first_crossing() {
    let mut deck = image_budget_deck();
    let first = solid_picture(2049, 4096, 0);
    deck["slides"][0]["elements"] = json!([first]);
    deck["auxiliary_design"]["notes_master"]["elements"] = json!([first]);
    let typed = serde_json::from_value(deck.clone()).unwrap();
    aislide_core::preflight::deck(&typed, &aislide_core::limits::LEGACY).unwrap();
    deck["auxiliary_design"]["handout_master"]["elements"] = json!([first, solid_picture(2049, 4096, 1)]);
    let typed = serde_json::from_value(deck).unwrap();
    let error = aislide_core::preflight::deck(&typed, &aislide_core::limits::LEGACY).unwrap_err().to_string();
    for expected in ["deck-wide", "raster work", "total=67141632", "limit=67108864", "capacity_profile=legacy", "handout_master", "solid-1", "placements=4", "distinct_resources=2", "owner_placements=2"] {
        assert!(error.contains(expected), "missing {expected}: {error}");
    }
    aislide_core::preflight::standard_deck(&typed).unwrap();
}

#[test]
fn issue18_image_diagnostics_bound_unvalidated_owner_identifiers() {
    let mut deck = image_budget_deck();
    let picture = solid_picture(1, 1, 0);
    deck["slides"][0]["id"] = json!("\n\u{10ffff}".repeat(1000));
    deck["slides"][0]["elements"] = json!([picture]);
    deck["slides"][0]["elements"][0]["id"] = json!("\r\u{10ffff}".repeat(1000));
    let typed = serde_json::from_value(deck).unwrap();
    let mut limits = aislide_core::limits::STANDARD; limits.image_encoded_bytes = 0;
    let error = aislide_core::preflight::deck(&typed, &limits).unwrap_err().to_string();
    assert!(error.len() < 1024, "error length={}", error.len());
    assert!(!error.chars().any(char::is_control));
    assert!(!error.contains(picture["base64"].as_str().unwrap()));
}

#[test]
fn document_and_raw_json_allocation_budgets_are_bounded() {
    let mut deck = text_deck(128);
    for slide in deck["slides"].as_array_mut().unwrap() {
        slide["elements"] = json!((0..8).map(|index| json!({"type":"text","id":format!("t{index}"),"x":0,"y":0,"width":100,"height":100,"font_size":12,"text":"a".repeat(3000),"color":"000000","bold":false})).collect::<Vec<_>>());
    }
    let document = execute_request(json!({"op":"new_document","id":"medium-bytes","deck":deck})).unwrap();
    assert!(serde_json::to_vec(&document).unwrap().len() > 2*1024*1024);
    assert!(execute_request(json!({"op":"verify_recovery","document":document})).is_ok());
    assert!(execute_request(json!({"op":"verify_recovery","capacity_profile":"legacy","document":document})).is_err());
    for slide in deck["slides"].as_array_mut().unwrap() {
        let elements = slide["elements"].as_array().unwrap().clone();
        slide["elements"].as_array_mut().unwrap().extend(elements.clone());
        slide["elements"].as_array_mut().unwrap().extend(elements);
    }
    assert!(execute_request(json!({"op":"new_document","capacity_profile":"standard","id":"too-large","deck":deck})).unwrap_err().to_string().contains("document"));
    assert!(aislide_core::preflight::json(&vec![b' '; 96*1024*1024+1]).is_err());
    let many = format!("[{}null]", "null,".repeat(250_000));
    assert!(aislide_core::preflight::json(many.as_bytes()).unwrap_err().to_string().contains("node budget"));
    let deep = format!("{}0{}", "[".repeat(65), "]".repeat(65));
    assert!(aislide_core::preflight::json(deep.as_bytes()).unwrap_err().to_string().contains("depth"));
    assert!(aislide_core::preflight::json(br#"{"escaped":"a\"b","number":1.2,"null":null,"bool":true}"#).is_ok());
}

#[test]
fn image_resource_count_is_bounded() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut deck = text_deck(1);
    let mut pictures = Vec::new();
    for index in 0..129 {
        let image = image::RgbImage::from_pixel(1,1,image::Rgb([index as u8,0,0]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        pictures.push(json!({"type":"picture","id":format!("p{index}"),"x":0,"y":0,"width":10,"height":10,"base64":STANDARD.encode(bytes.into_inner()),"mime_type":"image/png","alt":"Synthetic","crop":{}}));
    }
    deck["slides"][0]["elements"] = json!(&pictures[..128]);
    assert!(execute_request(json!({"op":"validate","capacity_profile":"standard","deck":deck})).is_ok());
    deck["slides"][0]["elements"] = json!(pictures);
    let err = execute_request(json!({"op":"validate","capacity_profile":"standard","deck":deck})).unwrap_err().to_string();
    assert!(err.contains("unique scene images") && err.contains("capacity_profile=standard"), "{err}");
    assert!(execute_request(json!({"op":"validate","capacity_profile":"large","deck":deck})).is_ok());
}

#[tokio::test]
async fn cancelled_work_is_rejected_before_deserializing() {
    let token = aislide_core::generation::CancellationToken::new(); token.cancel();
    let error = aislide_core::protocol::execute_request_async(json!({"op":"unknown"}), token).await.unwrap_err();
    assert!(error.to_string().contains("cancelled"));
}

#[test]
fn raster_work_and_chart_part_counts_are_preflighted() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut deck = text_deck(1);
    let mut pictures = Vec::new();
    for color in [0, 1] {
        let image = image::RgbImage::from_pixel(2049,4096,image::Rgb([color,0,0]));
        let mut bytes = std::io::Cursor::new(Vec::new()); image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        pictures.push(json!({"type":"picture","id":format!("p{color}"),"x":0,"y":0,"width":10,"height":10,"base64":STANDARD.encode(bytes.into_inner()),"mime_type":"image/png","alt":"Synthetic","crop":{}}));
    }
    deck["slides"][0]["elements"] = json!(pictures);
    let typed = serde_json::from_value(deck).unwrap();
    assert!(aislide_core::preflight::deck(&typed, &aislide_core::limits::LEGACY).unwrap_err().to_string().contains("raster work"));
    aislide_core::preflight::standard_deck(&typed).unwrap();
    let mut deck = text_deck(32);
    let chart = execute_request(json!({"op":"create_object","id":"chart","kind":"chart"})).unwrap();
    for slide in deck["slides"].as_array_mut().unwrap() {
        slide["elements"] = json!((0..48).map(|index| { let mut copy=chart.clone(); copy["id"]=json!(format!("c{index}")); copy }).collect::<Vec<_>>());
    }
    let typed = serde_json::from_value(deck).unwrap();
    assert!(aislide_core::preflight::standard_deck(&typed).unwrap_err().to_string().contains("resource part"));
}

#[test]
fn changing_one_shared_picture_does_not_change_another_native_picture() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let asset = |id: &str, color: &str| execute_request(json!({"op":"create_asset","id":id,"mime_type":"image/svg+xml","alt":"Synthetic","size":32,
        "base64":STANDARD.encode(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"2\"><rect width=\"2\" height=\"2\" fill=\"{color}\"/></svg>"))})).unwrap();
    let picture = asset("picture", "red");
    let mut deck = text_deck(2);
    for slide in deck["slides"].as_array_mut().unwrap() { slide["elements"] = json!([picture]); }
    let document = execute_request(json!({"op":"new_document","id":"shared","deck":deck})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let document = execute_request(json!({"op":"open_presentation","id":"native-shared","base64":exported["base64"]})).unwrap()["document"].clone();
    let replacement = asset("picture", "blue");
    let changed = execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":0,"expected_hash":document["hash"],
        "operations":[{"op":"replace","path":"/deck/slides/0/elements/0/base64","value":replacement["base64"]},{"op":"replace","path":"/deck/slides/0/elements/0/svg","value":replacement["svg"]}]}})).unwrap();
    let output = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"changed","base64":output["base64"]})).unwrap();
    assert_eq!(opened["document"]["deck"]["slides"][0]["elements"][0]["base64"], replacement["base64"]);
    assert_eq!(opened["document"]["deck"]["slides"][1]["elements"][0]["base64"], picture["base64"]);
}

#[test]
fn envelope_bytes_and_legacy_template_counts_cannot_escape_the_profile() {
    let mut request = json!({"op":"sample","capacity_profile":"legacy","extra":""});
    let overhead = serde_json::to_vec(&request).unwrap().len();
    request["extra"] = json!("a".repeat(aislide_core::limits::LEGACY.request_bytes + 1 - overhead));
    assert!(matches!(execute_request(request).unwrap_err(), aislide_core::Error::Limit(_)));
    let mut deck = text_deck(8);
    let rectangle = json!({"type":"rect","id":"rect","x":0,"y":0,"width":10,"height":10,"fill":"000000"});
    for slide in deck["slides"].as_array_mut().unwrap() {
        slide["elements"] = json!((0..256).map(|index| { let mut item=rectangle.clone(); item["id"]=json!(format!("r{index}")); item }).collect::<Vec<_>>());
    }
    deck["design"] = execute_request(json!({"op":"design_defaults"})).unwrap();
    deck["design"]["masters"][0]["elements"] = json!([rectangle]);
    assert!(execute_request(json!({"op":"validate","capacity_profile":"legacy","deck":deck})).unwrap_err().to_string().contains("scene elements"));
    assert!(execute_request(json!({"op":"validate","deck":deck})).is_ok());
    assert!(aislide_core::preflight::archive_admission("YWI=", 1).is_err());
    assert!(aislide_core::preflight::archive_admission("YQ==", 1).is_ok());
}

#[test]
fn large_inverse_receipts_do_not_copy_unchanged_origin() {
    let document = execute_request(json!({"op":"new_document","id":"receipts","deck":text_deck(128)})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let document = execute_request(json!({"op":"open_presentation","id":"receipts-native","base64":exported["base64"]})).unwrap()["document"].clone();
    let mut deck = document["deck"].clone();
    for slide in deck["slides"].as_array_mut().unwrap() { slide["title"] = json!("Synthetic changed"); slide["notes"] = json!("Synthetic changed notes"); }
    let result = execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":0,"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}})).unwrap();
    assert_eq!(result["receipt"]["inverse"].as_array().unwrap().len(), 1);
    assert_eq!(result["receipt"]["inverse"][0]["path"], "/deck");
    let restored = execute_request(json!({"op":"undo_transaction","document":result["document"],"expected_revision":1,"receipt":result["receipt"]})).unwrap();
    assert_eq!(restored["document"]["hash"], document["hash"]);
    println!("G38 receipt_bytes={} original_document_bytes={} origin_encoded_bytes={}", serde_json::to_vec(&result["receipt"]).unwrap().len(), serde_json::to_vec(&document).unwrap().len(), document["origin"]["base64"].as_str().unwrap().len());
}

#[test]
fn svg_identity_is_part_of_the_immutable_media_key() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let asset = |id: &str, color: &str| execute_request(json!({"op":"create_asset","id":id,"mime_type":"image/svg+xml","alt":"Synthetic","size":32,
        "base64":STANDARD.encode(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"2\"><rect width=\"2\" height=\"2\" fill=\"{color}\"/></svg>"))})).unwrap();
    let first = asset("first", "red");
    let mut second = asset("second", "#ff0000");
    second["base64"] = first["base64"].clone();
    let mut third = first.clone(); third["id"] = json!("third"); third["alt"] = json!("Different description");
    let mut deck = text_deck(1); deck["slides"][0]["elements"] = json!([first, second, third]);
    let output = execute_request(json!({"op":"export","deck":deck})).unwrap();
    let package = aislide_core::package::Package::open(STANDARD.decode(output["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(package.parts().keys().filter(|name| name.starts_with("ppt/media/")).count(), 4);
    let relationships = package.text("ppt/slides/_rels/slide1.xml.rels").unwrap();
    assert_eq!(relationships.matches("../media/image1.svg").count(), 2);
    assert_eq!(relationships.matches("../media/image2.svg").count(), 1);
}

#[test]
fn zip64_remains_rejected_before_archive_expansion() {
    let mut archive = vec![0u8; 22];
    archive[..4].copy_from_slice(b"PK\x05\x06");
    archive[8..12].fill(255);
    let error = aislide_core::package::Package::open(archive).unwrap_err();
    assert!(error.to_string().contains("ZIP64"), "{error}");
}

#[test]
fn recovery_session_validates_both_receipt_chains_and_immutable_origin() {
    let document = execute_request(json!({"op":"create_presentation","id":"recovery-chain","title":"Start"})).unwrap();
    let edit = |document: &Value, title: &str| execute_request(json!({"op":"transaction","document":document,"transaction":{
        "expected_revision":document["revision"],"expected_hash":document["hash"],
        "operations":[{"op":"replace","path":"/deck/title","value":title}]
    }})).unwrap();
    let first = edit(&document, "First");
    let second = edit(&first["document"], "Second");
    let undone = execute_request(json!({"op":"undo_transaction","document":second["document"],"expected_revision":2,"receipt":second["receipt"]})).unwrap();
    let envelope = json!({"format":"aislide.session","version":2,"capacity_profile":"large","document":undone["document"],
        "past":[first["receipt"]],"future":[undone["receipt"]],"history_boundary":null});
    assert_eq!(execute_request(json!({"op":"verify_session_recovery","envelope":envelope})).unwrap(), envelope);
    for stack in ["past", "future"] {
        let mut damaged = envelope.clone(); damaged[stack][0]["after_hash"] = json!("0".repeat(64));
        assert!(execute_request(json!({"op":"verify_session_recovery","envelope":damaged})).is_err());
        let mut damaged = envelope.clone(); damaged[stack][0]["inverse"] = json!([{"op":"add","path":"/origin","value":null}]);
        assert!(execute_request(json!({"op":"verify_session_recovery","envelope":damaged})).unwrap_err().to_string().contains("receipt path"));
    }
    let mut oversized = envelope.clone(); oversized["past"] = json!(vec![first["receipt"].clone();31]);
    assert!(execute_request(json!({"op":"verify_session_recovery","envelope":oversized})).unwrap_err().to_string().contains("30"));
    let mut oversized = envelope.clone(); oversized["past"][0]["inverse"][0]["value"] = json!("界".repeat(1_400_000));
    assert!(execute_request(json!({"op":"verify_session_recovery","envelope":oversized})).unwrap_err().to_string().contains("history"));
    let mut large = envelope.clone(); large["document"]["revision"] = json!(9_007_199_254_740_991u64);
    assert!(execute_request(json!({"op":"verify_session_recovery","envelope":large})).is_ok());
}

/// A history takes 4 MiB. A receipt of more than 512 KiB names the photos that the document still has, so that a change of all slides can be undone in a deck
/// with many of them, and holds those that the edit has taken out. A shorter receipt is as it always was.
#[test]
fn what_undoes_a_change_of_all_slides_fits_in_a_history() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let mut state = 1u32;
    let mut noise = || { state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (state >> 24) as u8 };
    let photos: Vec<String> = (0..4).map(|_| {
        let (pixels, mut bytes) = (image::RgbImage::from_fn(240, 220, |_, _| image::Rgb([noise(), noise(), noise()])), std::io::Cursor::new(Vec::new()));
        image::DynamicImage::ImageRgb8(pixels).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        STANDARD.encode(bytes.into_inner())
    }).collect();
    let mut deck = text_deck(12);
    for (photo, slide) in photos.iter().zip([0, 3, 8, 11]) {
        deck["slides"][slide]["elements"].as_array_mut().unwrap().push(json!({"type":"picture","id":"photo","x":100,"y":100,"width":240,"height":220,"base64":photo,"mime_type":"image/png","alt":"Noise"}));
    }
    // One of them has a vector source beside it.
    let svg = STANDARD.encode(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"240\" height=\"220\">{}</svg>", "<rect width=\"240\" height=\"220\"/>".repeat(40)));
    deck["slides"][8]["elements"].as_array_mut().unwrap().last_mut().unwrap()["svg"] = json!(svg);
    let document = run(json!({"op":"new_document","id":"photos","deck":deck}));
    let edit = |document: &Value, operation: Value| run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[operation]}}));
    let undo = |output: &Value| run(json!({"op":"undo_transaction","document":output["document"],"expected_revision":output["document"]["revision"],"receipt":output["receipt"]}));
    // How many of these files a receipt holds, and whether it names any.
    let holds = |output: &Value| { let text = output["receipt"].to_string(); (photos.iter().chain([&svg]).filter(|file| text.contains(file.as_str())).count(), text.contains("aislide-kept:sha256:")) };
    let mut slides = document["deck"]["slides"].as_array().unwrap().clone();
    slides.reverse();
    // The slides in another order, a page of another size, a slide less, and only another title.
    let edits = [
        (edit(&document, json!({"op":"replace","path":"/deck/slides","value":slides})), (0, true)), (run(json!({"op":"resize_canvas","document":document,"expected_revision":0,"width":1600,"height":900,"mode":"scale"})), (0, true)),
        (edit(&document, json!({"op":"remove","path":"/deck/slides/3"})), (1, true)), (edit(&document, json!({"op":"replace","path":"/deck/title","value":"Photos"})), (0, false)),
    ];
    for (index, (changed, expected)) in edits.iter().enumerate() {
        assert_eq!(holds(changed), *expected, "{index}");
        assert!(changed["receipt"].to_string().len() < 512 * 1024, "{index}");
        let undone = undo(changed);
        assert_eq!((&undone["document"]["hash"], &undone["document"]["deck"]), (&document["hash"], &document["deck"]), "{index}");
        assert_eq!(undo(&undone)["document"]["hash"], changed["document"]["hash"], "{index}");
        for (output, stack) in [(changed, "past"), (&undone, "future")] {
            let mut envelope = json!({"format":"aislide.session","version":2,"capacity_profile":"large","document":output["document"],"past":[],"future":[],"history_boundary":null});
            envelope[stack] = json!([output["receipt"]]);
            assert_eq!(run(json!({"op":"verify_session_recovery","envelope":envelope})), envelope, "{index} {stack}");
        }
    }
    // The name of a photo that is nowhere, and one named so often that no document could hold all of it.
    let receipt = &edits[0].0["receipt"];
    let own = receipt.to_string().split('"').find(|text| text.starts_with("aislide-kept:sha256:")).unwrap().to_owned();
    for (name, count, reason) in [(format!("aislide-kept:sha256:{}", "0".repeat(64)), 1, "names a picture or a font that the document does not have"), (own, 200, "undo receipt exceeds 33554432 bytes")] {
        let mut other = receipt.clone();
        other["inverse"] = json!([{"op":"add","path":"/deck/other","value":vec![json!({"base64":name});count]}]);
        let error = execute_request(json!({"op":"undo_transaction","document":edits[0].0["document"],"expected_revision":1,"receipt":other})).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
}

#[test]
fn standard_profile_checks_intermediate_transactions_before_commit() {
    let document = execute_request(json!({"op":"new_document","capacity_profile":"standard","id":"local-profile","deck":text_deck(128)})).unwrap();
    let error = execute_request(json!({"op":"transaction","capacity_profile":"standard","document":document,"transaction":{
        "expected_revision":0,"expected_hash":document["hash"],"operations":[
            {"op":"add","path":"/deck/slides/-","value":text_deck(1)["slides"][0]},
            {"op":"remove","path":"/deck/slides/128"}
        ]
    }})).unwrap_err();
    assert!(error.to_string().contains("128"), "{error}");
    assert_eq!(execute_request(json!({"op":"verify_recovery","capacity_profile":"standard","document":document})).unwrap(), document);
}

#[test]
fn recovery_policy_requires_v2_consent_and_rejects_stale_generations() {
    let initial = json!({"version":2,"enabled":false,"generation":0,"consent_epoch":0,"entries":[]});
    let prepare = |state: &Value, generation: u64, action: Value, now: u64| execute_request(json!({
        "op":"prepare_recovery","state":state,"expected_generation":generation,"action":action,"now_ms":now
    }));
    let document = execute_request(json!({"op":"create_presentation","id":"stored","title":"Stored"})).unwrap();
    let envelope = json!({"format":"aislide.session","version":2,"capacity_profile":"large","document":document,"past":[],"future":[],"history_boundary":null});
    let save = json!({"op":"save","envelope":envelope,"filename":"Stored.pptx"});
    assert!(prepare(&initial, 0, save.clone(), 1000).is_err());
    let enabled = prepare(&initial, 0, json!({"op":"configure","enabled":true}), 1000).unwrap();
    let saved = prepare(&enabled["state"], 1, save.clone(), 1000).unwrap();
    assert_eq!(saved["state"]["entries"].as_array().unwrap().len(), 1);
    assert!(saved["write"]["payload"].as_str().unwrap().contains("aislide.session"));
    assert!(prepare(&saved["state"], 1, save.clone(), 1001).is_err());
    let removed = prepare(&saved["state"], 2, json!({"op":"remove","id":"stored"}), 1001).unwrap();
    assert!(prepare(&removed["state"], 2, save.clone(), 1002).is_err());
    let disabled = prepare(&saved["state"], 2, json!({"op":"configure","enabled":false}), 1001).unwrap();
    assert_eq!(disabled["state"]["entries"].as_array().unwrap().len(), 1);
    let retained = prepare(&disabled["state"], 3, json!({"op":"open"}), 1000 + 8*86400000).unwrap();
    assert_eq!(retained["state"]["entries"].as_array().unwrap().len(), 1);
    let expired = prepare(&saved["state"], 2, json!({"op":"open"}), 1000 + 8*86400000).unwrap();
    assert!(expired["state"]["entries"].as_array().unwrap().is_empty());
    assert_eq!(expired["deleted"].as_array().unwrap().len(), 1);
    let mut legacy = initial.clone(); legacy["version"] = json!(1);
    assert!(prepare(&legacy, 0, json!({"op":"open"}), 1000).is_err());
    let mut full = saved["state"].clone();
    full["entries"] = json!((0..5).map(|index| {
        let mut entry = saved["state"]["entries"][0].clone();
        entry["id"] = json!(format!("old-{index}"));
        entry["integrity"] = json!(format!("{index:064x}"));
        entry["byte_length"] = json!(20 * 1024 * 1024);
        entry["saved_at"] = json!(1000 + index);
        entry
    }).collect::<Vec<_>>());
    let bounded = prepare(&full, 2, save.clone(), 2000).unwrap();
    assert_eq!(bounded["state"]["entries"].as_array().unwrap().len(), 5);
    assert_eq!(bounded["deleted"][0], format!("{:064x}",0));
    assert!(!bounded["state"]["entries"].as_array().unwrap().iter().any(|entry|entry["id"] == "old-0"));
    full["entries"][0]["byte_length"] = json!(48 * 1024 * 1024 + 1);
    assert!(prepare(&full, 2, save, 2000).is_err());
}

/// The entry in the list of copies for a payload, with the hash and the length that belong to it.
fn recovery_entry(document: &Value, payload: &str) -> Value {
    use sha2::{Digest, Sha256};
    json!({"id":document["id"],"filename":"Stored.pptx","hash":document["hash"],"revision":document["revision"],"saved_at":1000,
        "byte_length":payload.len(),"integrity":format!("{:x}", Sha256::digest(payload.as_bytes()))})
}

/// A copy of unsaved work may be of any shape in another version. The answer has to come before anything reads it.
#[test]
fn a_session_copy_of_another_version_is_refused_with_the_way_out() {
    let document = execute_request(json!({"op":"create_presentation","id":"stored","title":"Stored"})).unwrap();
    let envelope = json!({"format":"aislide.session","version":2,"capacity_profile":"large","document":document,"past":[],"future":[],"history_boundary":null});
    let answers = |envelope: &Value| {
        let payload = envelope.to_string();
        [json!({"op":"verify_session_recovery","envelope":envelope}), json!({"op":"verify_recovery_record","entry":recovery_entry(&document, &payload),"payload":payload})]
            .map(|request| execute_request(request).map_err(|error| error.to_string()))
    };
    for answer in answers(&envelope) { assert_eq!(answer.unwrap(), envelope); }
    let mut earlier = envelope.clone();
    earlier["version"] = json!(1);
    let mut unknown = earlier.clone();
    unknown["document"] = json!({"version":1,"id":"stored","field_of_that_time":{"any":"thing"}});
    unknown["another_field"] = json!(true);
    for copy in [&earlier, &unknown] {
        for answer in answers(copy) {
            let error = answer.unwrap_err();
            assert!(error.contains("SESSION_FROM_EARLIER_VERSION") && error.contains("open the copy with the version that saved it"), "{error}");
        }
    }
    let mut later = unknown.clone();
    later["version"] = json!(3);
    for answer in answers(&later) {
        let error = answer.unwrap_err();
        assert!(error.contains("SESSION_FROM_LATER_VERSION"), "{error}");
    }
    for (field, value) in [("version", json!("2")), ("version", json!(null)), ("version", json!(0)), ("format", json!("aislide.project"))] {
        let mut other = envelope.clone();
        other[field] = value;
        for answer in answers(&other) {
            let error = answer.unwrap_err();
            assert!(error.contains("not a copy of unsaved AISlide work"), "{error}");
        }
    }
}

/// The hash of the payload is in the same store as the payload, so whoever changes one can change the other. The document has to pass its own checks.
#[test]
fn a_changed_recovery_payload_is_refused_although_its_integrity_was_made_anew() {
    fn verify(document: &Value, entry: impl Fn(&str) -> Value) -> Result<Value, String> {
        let payload = json!({"format":"aislide.session","version":2,"capacity_profile":"large","document":document,"past":[],"future":[],"history_boundary":null}).to_string();
        execute_request(json!({"op":"verify_recovery_record","entry":entry(&payload),"payload":payload})).map_err(|error| error.to_string())
    }
    let document = execute_request(json!({"op":"create_presentation","id":"forged","title":"Stored"})).unwrap();
    assert!(verify(&document, |payload| recovery_entry(&document, payload)).is_ok());
    let mut changed = document.clone();
    changed["deck"]["title"] = json!("Changed in the store");
    let error = verify(&changed, |payload| recovery_entry(&changed, payload)).unwrap_err();
    assert!(error.contains("document content has changed"), "{error}");
    // A sound document that is not the one of the entry.
    for (field, value) in [("id", json!("other")), ("hash", json!("f".repeat(64))), ("revision", json!(7))] {
        let error = verify(&document, |payload| { let mut entry = recovery_entry(&document, payload); entry[field] = value.clone(); entry }).unwrap_err();
        assert!(error.contains("identity mismatch"), "{field}: {error}");
    }
}

#[test]
fn issue118_profile_image_budgets_scale_and_over_budget_imports_warn_and_block_growth() {
    // Build a 4-slide presentation with 4 distinct noisy PNGs (~3.4 MB base64 total, > 3 MiB legacy limit).
    let mut deck = text_deck(4);
    for (index, slide) in deck["slides"].as_array_mut().unwrap().iter_mut().enumerate() {
        let mut pic = noisy_picture((index + 1) as u32);
        pic["id"] = json!(format!("img-{index}"));
        slide["elements"] = json!([
            {"type":"text","id":format!("txt-{index}"),"x":40,"y":20,"width":400,"height":40,"text":"Before","font_size":18,"color":"202426","bold":false},
            pic
        ]);
    }
    // Under large and standard profiles, creation and PPTX export/reopen succeed cleanly without image-budget warnings.
    let doc_large = execute_request(json!({"op":"new_document","capacity_profile":"large","id":"issue118-large","deck":deck})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","capacity_profile":"large","document":doc_large})).unwrap();
    let reopened_large = execute_request(json!({"op":"open_presentation","capacity_profile":"large","id":"reopen-large","base64":exported["base64"]})).unwrap();
    assert!(!reopened_large["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap_or("").contains("image budget")), "{reopened_large}");

    // Under legacy profile (3 MiB image_encoded_bytes, 3 MiB-1024 archive_bytes), use 3 noisy PNGs (~2.57 MiB raw PPTX, ~3.4 MiB base64)
    // so archive fits in legacy while base64 exceeds legacy's 3 MiB image_encoded_bytes.
    let mut deck3 = text_deck(3);
    for (index, slide) in deck3["slides"].as_array_mut().unwrap().iter_mut().enumerate() {
        let mut pic = noisy_picture((index + 10) as u32);
        pic["id"] = json!(format!("img-{index}"));
        slide["elements"] = json!([
            {"type":"text","id":format!("txt-{index}"),"x":40,"y":20,"width":400,"height":40,"text":"Original","font_size":18,"color":"202426","bold":false},
            pic
        ]);
    }
    // Under legacy profile, validate rejects 3 noisy PNGs (~3.4 MiB base64 > 3 MiB legacy image_encoded_bytes) and names capacity_profile=legacy.
    let validate_err = execute_request(json!({"op":"validate","capacity_profile":"legacy","deck":deck3})).unwrap_err().to_string();
    assert!(validate_err.contains("capacity_profile=legacy") && validate_err.contains("image payload"), "{validate_err}");
    // Under standard profile, creating a new document with 5 large-dimension PNGs (~168 MiB RGBA > 128 MiB standard raster_work_bytes) fails closed.
    let mut raster_deck = text_deck(5);
    for (index, slide) in raster_deck["slides"].as_array_mut().unwrap().iter_mut().enumerate() {
        let mut pic = solid_picture(2049, 4096, (index + 1) as u8);
        pic["id"] = json!(format!("big-{index}"));
        slide["elements"] = json!([
            {"type":"text","id":format!("txt-{index}"),"x":40,"y":20,"width":400,"height":40,"text":"Original","font_size":18,"color":"202426","bold":false},
            pic
        ]);
    }
    let new_err = execute_request(json!({"op":"new_document","capacity_profile":"standard","id":"issue118-std-new","deck":raster_deck})).unwrap_err().to_string();
    assert!(new_err.contains("capacity_profile=standard") && new_err.contains("raster work"), "{new_err}");

    // 5 * 2049 * 4096 * 4 = 167,854,080 bytes (> 128 MiB standard, < 256 MiB large).
    let raster_large = execute_request(json!({"op":"new_document","capacity_profile":"large","id":"raster-large","deck":raster_deck})).unwrap();
    let raster_pptx = execute_request(json!({"op":"export_presentation","capacity_profile":"large","document":raster_large})).unwrap();
    // open_presentation and import_document under standard succeed with an over-budget warning naming capacity_profile=standard and crossing location.
    let opened = execute_request(json!({"op":"open_presentation","capacity_profile":"standard","id":"raster-std","base64":raster_pptx["base64"]})).unwrap();
    assert!(opened["warnings"].as_array().unwrap().iter().any(|w| {
        let s = w.as_str().unwrap_or("");
        s.contains("image budget") && s.contains("capacity_profile=standard") && s.contains("big-3")
    }), "{opened}");
    let imported = execute_request(json!({"op":"import_document","capacity_profile":"standard","id":"raster-imp","base64":raster_pptx["base64"]})).unwrap();
    assert!(imported["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap_or("").contains("image budget")), "{imported}");

    // Text edits on the over-budget opened presentation succeed because image usage does not increase.
    let text_edited = execute_request(json!({"op":"transaction","capacity_profile":"standard","document":opened["document"],"transaction":{
        "expected_revision":0,"expected_hash":opened["document"]["hash"],
        "operations":[{"op":"replace","path":"/deck/slides/0/elements/0/text","value":"Updated text"}]
    }})).unwrap();
    assert_eq!(text_edited["document"]["revision"], 1);

    // Adding a new distinct image that increases raster work while over budget is rejected without mutating the document.
    let extra = solid_picture(2049, 4096, 99);
    let grow_err = execute_request(json!({"op":"transaction","capacity_profile":"standard","document":text_edited["document"],"transaction":{
        "expected_revision":1,"expected_hash":text_edited["document"]["hash"],
        "operations":[{"op":"add","path":"/deck/slides/0/elements/-","value":extra}]
    }})).unwrap_err().to_string();
    assert!(grow_err.contains("increased while over standard profile budget"), "{grow_err}");

    // Removing one image reduces usage and succeeds.
    let reduced = execute_request(json!({"op":"transaction","capacity_profile":"standard","document":text_edited["document"],"transaction":{
        "expected_revision":1,"expected_hash":text_edited["document"]["hash"],
        "operations":[{"op":"remove","path":"/deck/slides/4/elements/1"}]
    }})).unwrap();
    assert_eq!(reduced["document"]["revision"], 2);
}