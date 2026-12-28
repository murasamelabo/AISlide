use aislide_core::execute_request;
use serde_json::{json, Value};

fn brief(profile: &str) -> Value {
    json!({"version":1,"profile_id":profile,"title":"Source-bound briefing","audience":"Decision owners","purpose":"Choose the first remediation step","governing_message":"We should prioritize the highest measured exposure.","language":"en","evidence":[{"id":"source-a","kind":"source","reference":"Provided synthetic test fixture, not factual business data","statement":"The fixture values are 12 and 24."}],"slides":[{"id":"evidence-slide","section":"Exposure","headline":"We should prioritize the larger exposure because it doubles the baseline.","sentence_form":"causal","pattern_id":"native-part","question":"Which exposure should be addressed first?","parent_message":"governing","transition":"because","parallel_basis":"exposure","part":{"version":1,"preset":"horizontal-bar-graph/labeled","title":"Exposure by area","subtitle":"Synthetic test fixture / units","data":{"kind":"chart","categories":["Baseline","Priority"],"series":[{"name":"Units","values":[12,24]}],"x_axis":"Units","y_axis":"Area"}},"support":[{"clause":"We should prioritize the larger exposure because it doubles the baseline.","body_paths":["/data/series/0/values"],"evidence_ids":["source-a"]}],"numbers":[{"path":"/data/series/0/values/0","value":12,"evidence_id":"source-a"},{"path":"/data/series/0/values/1","value":24,"evidence_id":"source-a"}]}]})
}

fn authoring_brief(profile: &str) -> Value {
    let mut input = brief(profile);
    input["slides"][0]["headline"] = json!("Review the evidence before proceeding.");
    input["slides"][0]["support"][0]["clause"] = input["slides"][0]["headline"].clone();
    input["slides"][0]["support"][0]["body_paths"] = json!(["/data/items"]);
    input["slides"][0]["numbers"] = json!([]);
    input["slides"][0]["part"] = json!({"version":1,"preset":"list-horizontal/balanced","title":"Stages","subtitle":"Review sequence","data":{"kind":"items","items":[{"label":"Check","detail":"Review"},{"label":"Act","detail":"Proceed"}]}});
    input
}

fn part_brief(spec: Value) -> Value {
    let mut input = authoring_brief("status-report");
    input["slides"][0]["part"] = spec;
    input["slides"][0]["support"][0]["body_paths"] = json!(["/data"]);
    input
}

fn catalog_brief(preset: &str) -> Value {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let spec = catalog["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == preset).unwrap()["example"].clone();
    let mut input = part_brief(spec.clone());
    fn numbers(value: &Value, path: &str, output: &mut Vec<Value>) {
        match value {
            Value::Number(_) => output.push(json!({"path":path,"value":value,"evidence_id":"source-a"})),
            // The day of a schedule or of a milestone is a claim like a number.
            Value::String(text) if text.len() == 10 && text.bytes().enumerate().all(|(at, byte)| if at == 4 || at == 7 { byte == b'-' } else { byte.is_ascii_digit() }) => output.push(json!({"path":path,"value":value,"evidence_id":"source-a"})),
            Value::Array(values) => for (index, value) in values.iter().enumerate() { numbers(value,&format!("{path}/{index}"),output); },
            Value::Object(values) => for (key, value) in values { numbers(value,&format!("{path}/{}",key.replace('~',"~0").replace('/',"~1")),output); },
            _ => {}
        }
    }
    let mut declarations = Vec::new();
    numbers(&spec["data"],"/data",&mut declarations);
    input["slides"][0]["numbers"] = json!(declarations);
    input
}

#[test]
fn review46_data_labels_keep_the_requested_body_floor() {
    for preset in ["matrix/raci", "flow/sankey", "flow/journey", "horizontal-bar-graph/bullet", "list/agenda"] {
        let mut input = catalog_brief(preset);
        input["authoring"] = json!({"font_family":"BIZ UDPGothic","body_font_min":16});
        let created = execute_request(json!({"op":"create_guided_presentation","id":"data-label-floor","input":input})).unwrap_or_else(|error| panic!("{preset}: {error}"));
        assert_body_floor(&created["document"]["deck"]["slides"][0]["elements"][4],1.0,16.0);
        fn font_families(value: &Value) {
            match value {
                Value::Object(fields) => for (key,value) in fields {
                    if key=="font_family" && !value.is_null() {assert_eq!(value,"BIZ UDPGothic");}
                    font_families(value);
                },
                Value::Array(values) => for value in values {font_families(value);},
                _ => {}
            }
        }
        font_families(&created["document"]["deck"]["slides"][0]["elements"][4]);
        let report = execute_request(json!({"op":"preflight_presentation","document":created["document"],"options":{"min_font_size":16}})).unwrap();
        assert!(!report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "SMALL_TEXT" && finding["element_ids"].as_array().unwrap().iter().any(|id| id.as_str().is_some_and(|id| id.starts_with("guided-part-")))), "{preset}: {report}");
    }
}

#[test]
fn review46_legacy_briefing_text_keeps_the_twelve_pixel_floor() {
    for preset in ["flow/cards", "horizontal-bar-graph/bullet", "matrix/risk", "flow/swimlane"] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"legacy-label-floor","input":catalog_brief(preset)})).unwrap();
        assert_body_floor(&created["document"]["deck"]["slides"][0]["elements"][4],1.0,12.0);
    }
}

#[test]
fn review46_generated_guided_fields_use_ooxml_guid_lexical_form() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let created = execute_request(json!({"op":"create_guided_presentation","id":"guid-lexical-form","input":authoring_brief("status-report")})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let package = aislide_core::package::Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let fields = xml.descendants().filter(|node| node.tag_name().name() == "fld").collect::<Vec<_>>();
    assert_eq!(fields.len(),2);
    for field in fields {
        let id = field.attribute("id").unwrap();
        assert_eq!(id.len(),38,"DrawingML ST_Guid requires braces: {id}");
        assert!(id.starts_with('{') && id.ends_with('}'),"{id}");
        assert_eq!(id,id.to_ascii_uppercase(),"DrawingML ST_Guid requires uppercase: {id}");
        aislide_core::fields::parse_id(id).unwrap();
    }
}

#[test]
fn review46_managed_page_fields_do_not_add_cached_text_warnings() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"page-warning-scope","input":authoring_brief("status-report")})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"page-warning-native","base64":exported["base64"]})).unwrap();
    for document in [&created["document"],&reopened["document"]] {
        let deck = serde_json::from_value(document["deck"].clone()).unwrap();
        let rendered = aislide_core::render::render_slide_svg(&deck,0,false).unwrap();
        assert!(!rendered.warnings.iter().any(|warning| warning.code == "FIELD_CACHED_TEXT"),"{:?}",rendered.warnings);
        let report = execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
        assert!(!report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "FIELD_CACHED_TEXT"),"{report}");
    }
    for kind in ["datetime1","vendor_unknown"] {
        let mut deck = created["document"]["deck"].clone();
        deck["slides"][0]["elements"][3]["format"]["paragraphs"][0]["runs"][0]["field"]["kind"] = json!(kind);
        let rendered = aislide_core::render::render_slide_svg(&serde_json::from_value(deck).unwrap(),0,false).unwrap();
        assert!(rendered.warnings.iter().any(|warning| warning.code == "FIELD_CACHED_TEXT"),"cached {kind} must still warn");
    }
}

#[test]
fn review46_alt_descriptions_avoid_empty_sections_and_keep_matrix_relations() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"readable-chart-alt","input":brief("status-report")})).unwrap();
    let root = &created["document"]["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"]["description"];
    let description = root.as_str().unwrap();
    assert_eq!(description.matches("Exposure by area").count(),1,"{description}");
    assert!(!description.contains("Connections:"),"{description}");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"readable-matrix-alt","input":catalog_brief("matrix/raci")})).unwrap();
    let description = created["document"]["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"]["description"].as_str().unwrap();
    assert!(description.contains("Define requirements: Product = A/R"),"{description}");
    assert!(description.contains("Build and test: Product = C; Engineering = A/R"),"{description}");
}

#[test]
fn review46_protected_page_edits_explain_the_supported_authored_style_path() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"page-edit-guidance","input":authoring_brief("status-report")})).unwrap();
    let document = &created["document"];
    let styled = execute_request(json!({"op":"apply_operations","document":document,
        "expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
            {"op":"set_text_style","slide_id":"evidence-slide","ids":["page"],"style":{"bold":true,"font_size":14}}
        ]})).unwrap();
    let page = &styled["document"]["deck"]["slides"][0]["elements"][3];
    assert_eq!(page["font_size"].as_f64(),Some(14.0)); assert_eq!(page["bold"],true); assert_eq!(page["text"],"1 / 1");
    for index in [0,2] {
        assert_eq!(page["format"]["paragraphs"][0]["runs"][index]["field"],document["deck"]["slides"][0]["elements"][3]["format"]["paragraphs"][0]["runs"][index]["field"]);
    }
    let saved_style = execute_request(json!({"op":"export_presentation","document":styled["document"]})).unwrap();
    let reopened_style = execute_request(json!({"op":"open_presentation","id":"page-styled-native","base64":saved_style["base64"]})).unwrap();
    let page = &reopened_style["document"]["deck"]["slides"][0]["elements"][3];
    assert_eq!(page["font_size"].as_f64(),Some(14.0)); assert_eq!(page["bold"],true); assert_eq!(page["text"],"1 / 1");
    for index in [0,2] {
        assert_eq!(page["format"]["paragraphs"][0]["runs"][index]["field"],document["deck"]["slides"][0]["elements"][3]["format"]["paragraphs"][0]["runs"][index]["field"]);
    }
    let error = execute_request(json!({"op":"replace_text_content","document":document,
        "expected_revision":document["revision"],"slide_id":"evidence-slide","id":"page","text":"Manual footer"})).unwrap_err().to_string();
    assert!(error.contains("set_text_style") && error.contains("authored source") && error.contains("refresh_fields"),"{error}");
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"page-edit-guidance-native","base64":exported["base64"]})).unwrap();
    let document = &reopened["document"];
    // In an opened file the look of a text with fields may change too, and its words may not.
    let styled = execute_request(json!({"op":"apply_operations","document":document,
        "expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
            {"op":"set_text_style","slide_id":"evidence-slide","ids":["page"],"style":{"bold":true}}
        ]})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":styled["document"]})).unwrap();
    let again = execute_request(json!({"op":"open_presentation","id":"page-bold-native","base64":saved["base64"]})).unwrap();
    for changed in [&styled["document"],&again["document"]] {
        let [was,now] = [document,changed].map(|document| &document["deck"]["slides"][0]["elements"][3]);
        assert_eq!((&now["text"],&now["font_size"]),(&was["text"],&was["font_size"])); assert_eq!(now["bold"],true);
        for index in [0,2] {
            assert_eq!(now["format"]["paragraphs"][0]["runs"][index]["field"],was["format"]["paragraphs"][0]["runs"][index]["field"]);
        }
    }
    let error = execute_request(json!({"op":"replace_text_content","document":document,
        "expected_revision":document["revision"],"slide_id":"evidence-slide","id":"page","text":"Manual footer"})).unwrap_err().to_string();
    assert!(error.contains("set_text_style") && error.contains("dynamic fields") && error.contains("refresh_fields"),"{error}");
}

#[test]
fn issue38_guided_page_fields_follow_import_reorder_remove_and_native_reopen() {
    use aislide_core::{document, slide_import};
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut input = authoring_brief("status-report");
    let mut second = input["slides"][0].clone(); second["id"] = json!("second");
    input["slides"].as_array_mut().unwrap().push(second);
    let source: document::Document = serde_json::from_value(execute_request(json!({"op":"create_guided_presentation","id":"pages-source","input":input})).unwrap()["document"].clone()).unwrap();
    let target: document::Document = serde_json::from_value(execute_request(json!({"op":"create_presentation","id":"pages-target","title":"Pagination"})).unwrap()).unwrap();
    for (native_source, native_target) in [(false,false),(false,true),(true,false),(true,true)] {
    let native = |document: &document::Document, id: &str| -> document::Document {
        let exported = document::export_presentation(document).unwrap();
        serde_json::from_value(document::open_presentation(id.into(), STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap()["document"].clone()).unwrap()
    };
    let source = if native_source { native(&source,"pages-native-source") } else { source.clone() };
    let target = if native_target { native(&target,"pages-native-target") } else { target.clone() };
    if native_source {
        let before = serde_json::to_value(&target).unwrap();
        let Err(error) = slide_import::import(&target,target.revision,&target.hash,&source,
            &source.deck.slides.iter().map(|slide|slide.id.clone()).collect::<Vec<_>>(),"imported",None)
            else { panic!("native-source cross-package imports must remain unsupported"); };
        assert!(error.to_string().contains("authored source documents only"), "{error}");
        assert_eq!(serde_json::to_value(&target).unwrap(), before);
        continue;
    }
    let imported = slide_import::import(&target, target.revision, &target.hash, &source,
        &source.deck.slides.iter().map(|slide| slide.id.clone()).collect::<Vec<_>>(), "imported", None).unwrap();
    fn check(deck: &aislide_core::model::Deck, expected: &[&str]) {
        for (index, slide) in deck.slides.iter().enumerate() {
            for element in &slide.elements {
                if let aislide_core::model::Element::Text { format, .. } = element {
                    let fields = format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.field.as_ref().map(|field| (field, &run.text))).collect::<Vec<_>>();
                    if fields.iter().any(|(field, _)| field.kind == "slidenum") {
                        assert_eq!(fields.len(), 2);
                        assert_eq!(fields[0].0.kind, "slidenum"); assert_eq!(fields[0].1, &(index + 1).to_string());
                        assert_eq!(fields[1].0.kind, "aislide_slidetotal"); assert_eq!(fields[1].1, &deck.slides.len().to_string());
                        assert_ne!(fields[0].0.id, fields[1].0.id);
                    }
                }
            }
        }
        let pages: Vec<_> = deck.slides.iter().flat_map(|slide| &slide.elements).filter_map(|element| {
            if let aislide_core::model::Element::Text { text, format, .. } = element {
                if format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).any(|run| run.field.as_ref().is_some_and(|field| field.kind == "slidenum")) { return Some(text.as_str()); }
            }
            None
        }).collect();
        assert_eq!(pages, expected);
    }
    fn field_ids(deck: &aislide_core::model::Deck) -> Vec<String> {
        deck.slides.iter().flat_map(|slide| &slide.elements).filter_map(|element| match element {
            aislide_core::model::Element::Text { format, .. } => Some(format),
            _ => None,
        }).flat_map(|format| format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs))
            .filter_map(|run| run.field.as_ref().map(|field| field.id.clone())).collect()
    }
    check(&imported.document.deck, &["2 / 3", "3 / 3"]);
    let changed = document::transact(&imported.document, document::Transaction {
        expected_revision: imported.document.revision, expected_hash: imported.document.hash.clone(),
        operations: serde_json::from_value(json!([
            {"op":"move","from":"/deck/slides/2","path":"/deck/slides/0"},
            {"op":"remove","path":"/deck/slides/1"}
        ])).unwrap(),
    }).unwrap_or_else(|error| panic!("native_source={native_source}, native_target={native_target}: {error}"));
    check(&changed.document.deck, &["1 / 2", "2 / 2"]);
    let exported = document::export_presentation(&changed.document).unwrap();
    let bytes = STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap();
    let reopened: document::Document = serde_json::from_value(document::open_presentation("pages-reopened".into(), bytes.clone()).unwrap()["document"].clone()).unwrap();
    check(&reopened.deck, &["1 / 2", "2 / 2"]);
    assert_eq!(field_ids(&reopened.deck), field_ids(&changed.document.deck));
    let mut package = aislide_core::package::Package::open(bytes).unwrap();
    let paths = package.parts().keys().filter(|path| path.starts_with("ppt/slides/") && path.ends_with(".xml")).cloned().collect::<Vec<_>>();
    for path in paths {
        let mut xml = package.text(&path).unwrap().to_owned();
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        let mut ranges = parsed.descendants().filter(|node| node.tag_name().name() == "fld" && node.attribute("type") == Some("aislide_slidetotal"))
            .flat_map(|node| node.children().filter(|node| node.tag_name().name() == "t").map(|node| node.range())).collect::<Vec<_>>();
        ranges.reverse();
        for range in ranges { xml.replace_range(range, "<a:t>99</a:t>"); }
        package.replace_part(&path, xml.into_bytes()).unwrap();
    }
    let stale: document::Document = serde_json::from_value(document::open_presentation("pages-stale".into(), package.save().unwrap()).unwrap()["document"].clone()).unwrap();
    let stale_deck = serde_json::to_value(&stale.deck).unwrap();
    for slide in stale_deck["slides"].as_array().unwrap() {
        assert_eq!(slide["elements"][3]["format"]["paragraphs"][0]["runs"][2]["text"], "99");
    }
    let refreshed = aislide_core::authoring_ops::refresh_fields(&stale, stale.revision, "2026-10-24").unwrap();
    check(&refreshed.document.deck, &["1 / 2", "2 / 2"]);
    assert_eq!(field_ids(&refreshed.document.deck), field_ids(&reopened.deck));
    let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
    assert_eq!(restored.document.hash, imported.document.hash);
    }
}

fn icon_cards_brief() -> Value {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use image::ImageEncoder;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(&[20, 180, 90, 255], 1, 1, image::ExtendedColorType::Rgba8).unwrap();
    let icon = json!({"base64":STANDARD.encode(png),"mime_type":"image/png","alt":"Provided synthetic square icon"});
    part_brief(json!({"version":1,"preset":"list-horizontal/icon-cards","title":"Provided stages","data":{
        "kind":"icon_cards","cards":[{"label":"Review","detail":"Check the supplied evidence.","icon":icon},{"label":"Act","detail":"Proceed after review.","icon":icon}]
    }}))
}

#[test]
fn review_native_pagination_combines_cache_and_frame_edits_without_replacing_fields() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut input = authoring_brief("status-report");
    let mut second = input["slides"][0].clone(); second["id"] = json!("second");
    input["slides"].as_array_mut().unwrap().push(second);
    let created = execute_request(json!({"op":"create_guided_presentation","id":"combined-fields","input":input})).unwrap();
    let original = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"combined-fields-native","base64":original["base64"]})).unwrap()["document"].clone();
    let changed = execute_request(json!({"op":"transaction","document":opened,"transaction":{
        "expected_revision":opened["revision"],"expected_hash":opened["hash"],"operations":[
            {"op":"move","from":"/deck/slides/1","path":"/deck/slides/0"},
            {"op":"replace","path":"/deck/slides/0/elements/3/x","value":1092}
        ]
    }})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"combined-fields-result","base64":saved["base64"]})).unwrap();
    let footer = &reopened["document"]["deck"]["slides"][0]["elements"][3];
    assert_eq!(footer["text"], "1 / 2"); assert_eq!(footer["x"], 1092.0);
    assert_eq!(footer["format"]["paragraphs"][0]["runs"][0]["field"]["kind"], "slidenum");
    assert_eq!(footer["format"]["paragraphs"][0]["runs"][2]["field"]["kind"], "aislide_slidetotal");
    let undone = execute_request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":1,"receipt":changed["receipt"]})).unwrap();
    let restored = execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap();
    assert_eq!(STANDARD.decode(restored["base64"].as_str().unwrap()).unwrap(), STANDARD.decode(original["base64"].as_str().unwrap()).unwrap());
}

#[test]
fn review_native_field_cache_refresh_composes_with_preset_and_explicit_padding() {
    let slides = (0..2).map(|index| json!({"id":format!("page-{index}"),"title":"Field padding","background":"FFFFFF","notes":"","elements":[{
        "type":"shape","id":"counter","x":40,"y":40,"width":240,"height":120,"preset":"roundRect","fill":"FFFFFF","stroke":"000000","stroke_width":1,
        "text":format!("{} / 2",index+1),"font_size":24,"color":"000000","bold":false,"format":{
            "padding":{"left":20,"right":20,"top":16,"bottom":16},"paragraphs":[{"runs":[
                {"text":(index+1).to_string(),"field":{"id":format!("00000000-0000-4000-8000-{:012}",index*2+1),"kind":"slidenum"}},
                {"text":" / "},{"text":"2","field":{"id":format!("00000000-0000-4000-8000-{:012}",index*2+2),"kind":"aislide_slidetotal"}}
            ]}]
        }
    }]})).collect::<Vec<_>>();
    let deck = json!({"version":1,"title":"Synthetic native field padding","width":1280,"height":720,"slides":slides});
    let source = execute_request(json!({"op":"export","deck":deck})).unwrap();
    let original = execute_request(json!({"op":"open_presentation","id":"native-padding-fields","base64":source["base64"]})).unwrap()["document"].clone();
    for explicit in [false, true] {
        let mut operations = vec![
            json!({"op":"move","from":"/deck/slides/1","path":"/deck/slides/0"}),
            json!({"op":"replace","path":"/deck/slides/0/elements/0/width","value":400}),
            json!({"op":"replace","path":"/deck/slides/0/elements/0/height","value":200}),
        ];
        if explicit { operations.push(json!({"op":"replace","path":"/deck/slides/0/elements/0/format/padding","value":{"left":40,"right":24,"top":18,"bottom":20}})); }
        let changed = execute_request(json!({"op":"transaction","document":original,"transaction":{
            "expected_revision":original["revision"],"expected_hash":original["hash"],"operations":operations
        }})).unwrap();
        let saved = execute_request(json!({"op":"export_presentation","document":changed["document"]})).unwrap();
        let reopened = execute_request(json!({"op":"open_presentation","id":"native-padding-fields-reopened","base64":saved["base64"]})).unwrap();
        let before = &changed["document"]["deck"]["slides"][0]["elements"][0];
        let after = &reopened["document"]["deck"]["slides"][0]["elements"][0];
        assert_eq!(after["text"], "1 / 2");
        for side in ["left","right","top","bottom"] {
            assert!((before["format"]["padding"][side].as_f64().unwrap()-after["format"]["padding"][side].as_f64().unwrap()).abs()<0.001,
                "explicit={explicit}, {side}: expected {}, reopened {}",before["format"]["padding"][side],after["format"]["padding"][side]);
        }
        for index in [0,2] { assert_eq!(after["format"]["paragraphs"][0]["runs"][index]["field"], before["format"]["paragraphs"][0]["runs"][index]["field"]); }
    }
}

#[test]
fn issue39_guided_icons_keep_square_frames_and_native_aspect() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let input = icon_cards_brief();
    let created = execute_request(json!({"op":"create_guided_presentation","id":"icon-aspect","input":input})).unwrap();
    fn check(deck: &Value) {
        let children = deck["slides"][0]["elements"][4]["children"].as_array().unwrap();
        let pictures: Vec<_> = children.iter().filter(|element| element["type"] == "picture").collect();
        assert_eq!(pictures.len(), 2);
        for picture in pictures {
            let ratio = picture["width"].as_f64().unwrap() / picture["height"].as_f64().unwrap();
            assert!((ratio - 1.0).abs() < 0.001, "square icon was distorted to {ratio}");
            assert_eq!(picture["alt"], "Provided synthetic square icon");
        }
        let circles = children.iter().filter(|element| element["preset"] == "ellipse").collect::<Vec<_>>();
        assert_eq!(circles.len(), 2);
        for circle in circles {
            assert!((circle["width"].as_f64().unwrap() / circle["height"].as_f64().unwrap() - 1.0).abs() < 0.001, "icon marker became an oval");
        }
    }
    check(&created["document"]["deck"]);
    let preflight = execute_request(json!({"op":"preflight_presentation","document":created["document"],"options":{"page_indices":[0]}})).unwrap();
    assert!(!preflight["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "IMAGE_ASPECT_DISTORTED"));
    let saved = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"icon-reopened","base64":STANDARD.encode(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap())})).unwrap();
    check(&reopened["document"]["deck"]);
}

#[test]
fn review_guided_non_square_cover_preserves_crop_and_native_pixels() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use image::ImageEncoder;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(
        &[255,0,0,255, 0,255,0,255, 0,0,255,255, 255,255,0,255], 4, 1, image::ExtendedColorType::Rgba8).unwrap();
    let image = json!({"base64":STANDARD.encode(png),"mime_type":"image/png","alt":"Supplied synthetic color strips"});
    let input = part_brief(json!({"version":1,"preset":"flow/cards","title":"Supplied cover images","data":{
        "kind":"step_cards","steps":[{"label":"Review","image":image},{"label":"Decide","image":image},{"label":"Act","image":image}]
    }}));
    let created = execute_request(json!({"op":"create_guided_presentation","id":"cover-crop","input":input})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"cover-crop-reopened","base64":exported["base64"]})).unwrap();
    let pictures = |deck: &Value| deck["slides"][0]["elements"][4]["children"].as_array().unwrap().iter().filter(|element| element["type"]=="picture").cloned().collect::<Vec<_>>();
    let before = pictures(&created["document"]["deck"]);
    let after = pictures(&reopened["document"]["deck"]);
    assert_eq!(before.len(), 3); assert_eq!(after.len(), before.len());
    fn pixels(picture: &Value) -> Vec<u8> {
        let mut picture = picture.clone();
        let aspect = picture["width"].as_f64().unwrap()/picture["height"].as_f64().unwrap();
        picture["x"]=json!(16);picture["y"]=json!(16);picture["width"]=json!(96.0*aspect);picture["height"]=json!(96);
        let deck = serde_json::from_value(json!({"version":1,"title":"Crop pixels","width":320,"height":320,
            "slides":[{"id":"image","title":"Synthetic crop","background":"FFFFFF","notes":"","elements":[picture]}]})).unwrap();
        let output = aislide_core::export_static::export_static(&deck, &aislide_core::export_static::ExportOptions::default()).unwrap();
        image::load_from_memory(&output.artifacts[0].bytes).unwrap().into_rgba8().into_raw()
    }
    for (before, after) in before.iter().zip(&after) {
        assert!(["left","right","top","bottom"].iter().any(|side| before["crop"][side].as_f64().is_some_and(|value| value>0.1)));
        for side in ["left","right","top","bottom"] {
            assert!((before["crop"][side].as_f64().unwrap_or(0.0)-after["crop"][side].as_f64().unwrap_or(0.0)).abs()<0.00002);
        }
        assert_eq!(after["alt"], before["alt"]);
        let original=pixels(before);let restored=pixels(after);
        let difference=original.iter().zip(&restored).map(|(a,b)| (*a as f64-*b as f64).abs()).sum::<f64>()/original.len() as f64;
        assert!(difference<0.1, "native crop pixels changed by mean {difference}");
    }
}

#[test]
fn issue40_layout_parameters_do_not_require_factual_numeric_evidence() {
    let mut input = icon_cards_brief();
    input["slides"][0]["part"]["data"]["columns"] = json!(2);
    input["slides"][0]["part"]["data"]["body_size"] = json!(16);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], true, "{checked}");
    let mut factual = brief("status-report");
    factual["slides"][0]["numbers"] = json!([]);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":factual})).unwrap();
    assert_eq!(checked["ready"], false);
    assert!(checked["issues"].to_string().contains("/data/series/0/values/0"));
}

#[test]
fn issue41_labeled_charts_show_grouped_exact_values_without_mixed_units() {
    let spec = json!({"version":1,"preset":"horizontal-bar-graph/labeled","title":"Supplied test values",
        "data":{"kind":"chart","categories":["Large","Decimal","Precise"],"series":[
            {"name":"First","values":[41172,4.3,-1234.567890123]},
            {"name":"Second","values":[7497,2.2,0.00000012345]}
        ]}});
    let element = execute_request(json!({"op":"create_part","id":"exact-values","spec":spec})).unwrap();
    let strings: Vec<_> = element["children"].as_array().unwrap().iter().filter_map(|element| element["text"].as_str()).collect();
    // Each series has a column of its own in the table, so no unit has to be shared by two values.
    for expected in ["41,172", "7,497", "4.3", "2.2", "-1,234.567890123", "0.00000012345"] {
        assert_eq!(strings.iter().filter(|text| **text == expected).count(), 1, "{expected}: {strings:?}");
    }
    let deck = json!({"version":1,"title":"Synthetic exact native values","width":1280,"height":720,
        "slides":[{"id":"values","title":"Values","background":"FFFFFF","notes":"","elements":[element]}]});
    let saved = execute_request(json!({"op":"export","deck":deck})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"exact-values-reopened","base64":saved["base64"]})).unwrap();
    let before = element["children"].as_array().unwrap().iter().find(|element| element["type"] == "chart").unwrap();
    let after = reopened["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().find(|element| element["type"] == "chart").unwrap();
    assert_eq!(after["series"].as_array().unwrap().len(), before["series"].as_array().unwrap().len());
    assert_eq!(after["categories"], before["categories"]);
    for (before, after) in before["series"].as_array().unwrap().iter().zip(after["series"].as_array().unwrap()) {
        assert_eq!(after["values"], before["values"]);
    }
}

#[test]
fn issue42_guided_group_and_chart_descriptions_preserve_supplied_content() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"guided-alt","input":brief("status-report")})).unwrap();
    let document = &created["document"];
    let report = execute_request(json!({"op":"check_accessibility","document":document})).unwrap();
    assert!(!report["issues"].as_array().unwrap().iter().any(|issue| ["group_alt_missing","chart_alt_missing"].contains(&issue["code"].as_str().unwrap())), "{report}");
    let entries = &document["deck"]["slides"][0]["review"]["accessibility"];
    assert!(entries.to_string().contains("Exposure by area"));
    for text in ["Baseline", "Priority", "Units", "12", "24"] { assert!(entries.to_string().contains(text), "{text}: {entries}"); }
}

#[test]
fn issue43_guided_typography_preserves_small_explicit_diagram_headers() {
    let graph = json!({"version":1,"title":"Provided flow","show_title":false,
        "groups":[{"id":"boundary","label":"Boundary","x":24,"y":24,"width":1104,"height":440,"padding":16,"header_height":24,"header_font_size":8}],
        "nodes":[{"id":"a","label":"Review","x":64,"y":100,"width":240,"height":120,"group":"boundary"},
                 {"id":"b","label":"Act","x":760,"y":100,"width":240,"height":120,"group":"boundary"}],
        "edges":[{"id":"next","source":"a","target":"b","label":"Approved"}]});
    let mut input = part_brief(json!({"version":1,"preset":"diagram/custom","title":"Provided flow","data":{"kind":"diagram","graph":graph}}));
    input["authoring"] = json!({"font_family":"BIZ UDPGothic","body_font_min":16});
    input["slides"][0]["numbers"] = json!([
        {"path":"/data/graph/groups/0/padding","value":16,"evidence_id":"source-a"},
        {"path":"/data/graph/groups/0/header_height","value":24,"evidence_id":"source-a"},
        {"path":"/data/graph/groups/0/header_font_size","value":8,"evidence_id":"source-a"}
    ]);
    let mut without_style_evidence = input.clone();
    without_style_evidence["slides"][0]["numbers"] = json!([]);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":without_style_evidence})).unwrap();
    assert_eq!(checked["ready"], true, "{checked}");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"fixed-header","input":input})).unwrap();
    let header = created["document"]["deck"]["slides"][0]["elements"][4]["children"].as_array().unwrap().iter()
        .find(|element| element["text"] == "Boundary").unwrap();
    assert!(header["font_size"].as_f64().unwrap() < 12.0, "{header}");
    assert_eq!(header["format"]["font_family"], "BIZ UDPGothic");
    let nodes = created["document"]["deck"]["slides"][0]["elements"][4]["children"].as_array().unwrap().iter()
        .filter(|element| element["id"].as_str().is_some_and(|id| id.contains("-n-"))).collect::<Vec<_>>();
    assert_eq!(nodes.len(), 2);
    for node in nodes { assert_body_floor(node, 1.0, 16.0); }
}

#[test]
fn issue44_guided_step_badges_fit_the_requested_wide_font() {
    let mut input = part_brief(json!({"version":1,"preset":"flow/cards","title":"Provided sequence",
        "data":{"kind":"step_cards","step_label":"STEP","steps":[
            {"label":"Review","detail":"Read the evidence."},{"label":"Decide","detail":"Make a decision."},{"label":"Act","detail":"Carry it out."}
        ]}}));
    input["authoring"] = json!({"font_family":"BIZ UDPGothic","body_font_min":16});
    let created = execute_request(json!({"op":"create_guided_presentation","id":"wide-step-badges","input":input})).unwrap();
    let measured = execute_request(json!({"op":"measure_layout","deck":created["document"]["deck"]})).unwrap();
    assert!(!measured["measurements"].as_array().unwrap().iter().any(|measurement| measurement["overflow"] == true), "{measured}");
    let children = created["document"]["deck"]["slides"][0]["elements"][4]["children"].as_array().unwrap();
    for badge in children.iter().filter(|element| element["text"].as_str().is_some_and(|text| text.starts_with("STEP "))) {
        assert!(badge["font_size"].as_f64().unwrap() <= 12.0, "{badge}");
        assert_eq!(badge["format"]["font_family"], "BIZ UDPGothic");
    }
    for body in children.iter().filter(|element| element["text"].as_str().is_some_and(|text| !text.is_empty() && !text.starts_with("STEP "))) {
        assert_body_floor(body, 1.0, 16.0);
    }
}

fn assert_body_floor(element: &Value, scale: f64, floor: f64) {
    if let Some(size) = element["font_size"].as_f64() {
        assert!(size * scale + 0.001 >= floor, "effective size {} below {floor}: {element}", size * scale);
    }
    fn styles(value: &Value, scale: f64, floor: f64) {
        match value {
            Value::Object(fields) => {for (name,value) in fields {
                if name=="font_size" {if let Some(size)=value.as_f64() {assert!(size*scale+0.001>=floor,"rich/cell size {size} below effective floor {floor}");}}
                styles(value,scale,floor);
            }}
            Value::Array(values) => for value in values {styles(value,scale,floor);},
            _ => (),
        }
    }
    styles(&element["format"],scale,floor);
    if let Some(children) = element["children"].as_array() {
        let child_scale = scale * (element["width"].as_f64().unwrap() / element["view_width"].as_f64().unwrap())
            .min(element["height"].as_f64().unwrap() / element["view_height"].as_f64().unwrap());
        for child in children { assert_body_floor(child, child_scale, floor); }
    }
}

#[test]
fn guided_authoring_slide_limit_is_explicit_and_bounded() {
    let mut input=authoring_brief("status-report");
    let slide=input["slides"][0].clone();
    input["slides"]=json!((0..32).map(|index| {
        let mut slide=slide.clone();slide["id"]=json!(format!("slide-{index}"));slide
    }).collect::<Vec<_>>());
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],true);
    input["slides"]=json!((0..39).map(|index| {
        let mut slide=slide.clone();slide["id"]=json!(format!("slide-{index}"));slide
    }).collect::<Vec<_>>());
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
    input["authoring"]=json!({"slide_limit":39});
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],true,"{checked}");
    let created=execute_request(json!({"op":"create_guided_presentation","id":"bounded-slides","input":input})).unwrap();
    assert_eq!(created["document"]["deck"]["slides"].as_array().unwrap().len(),39);
    for limit in [31,38,129] {
        input["authoring"]["slide_limit"]=json!(limit);
        assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
        assert!(execute_request(json!({"op":"create_guided_presentation","id":"invalid-limit","input":input})).is_err());
    }
}

#[test]
fn guided_authoring_keyword_headlines_keep_support_and_numeric_checks() {
    let mut input=brief("consulting-decision");
    input["language"]=json!("ja");
    input["slides"][0]["headline"]=json!("Priority");
    input["slides"][0]["support"][0]["clause"]=json!("Priority");
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
    input["authoring"]=json!({"headline_style":"sentence"});
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
    input["authoring"]["headline_style"]=json!("keyword");
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],true,"{checked}");
    for (path,value,expected) in [
        ("/slides/0/support/0/clause",json!("Other"),"reconstruct"),
        ("/slides/0/support/0/body_paths",json!(["/title"]),"body evidence"),
        ("/slides/0/support/0/evidence_ids",json!(["missing"]),"missing evidence"),
        ("/slides/0/parent_message",json!("missing"),"parent"),
        ("/slides/0/numbers",json!([]),"no source"),
        ("/slides/0/numbers/0/value",json!(13),"path/value mismatch"),
        ("/evidence/0/kind",json!("unknown"),"missing or unknown"),
        ("/slides/0/sentence_form",json!("unsupported"),"unknown sentence form"),
    ] {
        let mut invalid=input.clone();*invalid.pointer_mut(path).unwrap()=value;
        let checked=execute_request(json!({"op":"validate_guided_presentation","input":invalid})).unwrap();
        assert_eq!(checked["ready"],false,"{path}: {checked}");
        assert!(checked["issues"].to_string().contains(expected),"{path}: {checked}");
        assert!(execute_request(json!({"op":"create_guided_presentation","id":"invalid-keyword","input":invalid})).is_err());
    }
}

#[test]
fn guided_authoring_validation_options_preserve_legacy_typography() {
    let input=authoring_brief("status-report");
    let original=execute_request(json!({"op":"create_guided_presentation","id":"validation-options","input":input})).unwrap();
    for settings in [json!({"headline_style":"sentence"}),json!({"headline_style":"keyword"}),json!({"slide_limit":32}),json!({"slide_limit":128,"headline_style":"keyword"}),json!({"ledger_notes":"full"}),json!({"ledger_notes":"full","slide_limit":32,"headline_style":"sentence"})] {
        let mut input=input.clone();input["authoring"]=settings;
        let created=execute_request(json!({"op":"create_guided_presentation","id":"validation-options","input":input})).unwrap();
        assert_eq!(created,original);
    }
}

#[test]
fn guided_authoring_slide_limit_rejects_invalid_types_and_accepts_upper_bound() {
    let mut input=authoring_brief("status-report");
    for settings in [json!({"headline_style":"title"}),json!({"slide_limit":0}),json!({"slide_limit":31}),json!({"slide_limit":129}),json!({"slide_limit":-1}),json!({"slide_limit":39.5}),json!({"slide_limit":"39"})] {
        input["authoring"]=settings.clone();
        let checked=execute_request(json!({"op":"validate_guided_presentation","input":input}));
        assert!(checked.as_ref().map_or(true,|value|value["ready"]==false),"{settings}: {checked:?}");
    }
    let slide=input["slides"][0].clone();
    input["authoring"]=json!({"slide_limit":128});
    input["slides"]=json!((0..128).map(|index| {
        let mut slide=slide.clone();slide["id"]=json!(format!("slide-{index}"));slide
    }).collect::<Vec<_>>());
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],true,"{checked}");
    let mut extra=slide;extra["id"]=json!("slide-128");input["slides"].as_array_mut().unwrap().push(extra);
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
}

#[test]
fn guided_authoring_keyword_only_waives_sentence_variation_in_decision_decks() {
    let mut input=brief("consulting-decision");
    input["issues"]=json!((1..=3).map(|index|json!({"id":format!("Q{index}"),"question":"Scope","requested_decision":"Approve pilot","criterion":"Evidence reviewed","owner":"Owner","due":"After approval","evidence_ids":["source-a"],"analysis_slide_ids":["evidence-slide"]})).collect::<Vec<_>>());
    let template=|id:&str,pattern:&str|json!({"id":id,"section":"Decision","headline":"Priority","sentence_form":"causal","pattern_id":pattern,"question":"What should be approved?","parent_message":"governing","transition":"therefore","parallel_basis":"decision issue","support":[{"clause":"Priority","body_paths":["/issues"],"evidence_ids":["source-a"]}],"numbers":[]});
    input["slides"]=json!([template("summary","C02"),input["slides"][0].clone(),template("closing","C03")]);
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],false);
    assert!(checked["issues"].to_string().contains("vary sentence forms"),"{checked}");
    input["authoring"]=json!({"headline_style":"keyword"});
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],true,"{checked}");
    for (path,value) in [("/issues/0/analysis_slide_ids",json!(["summary"])),("/slides/0/pattern_id",json!("C03")),("/slides/2/pattern_id",json!("C02")),("/issues",json!([]))] {
        let mut invalid=input.clone();*invalid.pointer_mut(path).unwrap()=value;
        assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":invalid})).unwrap()["ready"],false,"{path}");
    }
    let headline="12 delays across 4 teams within 30 days";
    input["slides"][1]["headline"]=json!(headline);input["slides"][1]["support"][0]["clause"]=json!(headline);
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],false);
    assert!(checked["issues"].to_string().contains("more than two numeric claims"),"{checked}");
}

#[test]
fn guided_authoring_graph_detail_typography_is_not_a_factual_number() {
    let mut input=authoring_brief("status-report");
    input["authoring"]=json!({"headline_style":"keyword"});
    input["slides"][0]["part"]=json!({"version":1,"preset":"diagram/custom","title":"Review","data":{"kind":"diagram","graph":{"version":1,"title":"Review","show_title":false,"nodes":[{"id":"review","label":"Review","detail":"Check evidence\nConfirm scope","detail_font_size":16,"font_size":24,"text_align":"left","x":0,"y":0,"width":360,"height":200}]}}});
    input["slides"][0]["support"][0]["body_paths"]=json!(["/data/graph/nodes/0/detail"]);
    let created=execute_request(json!({"op":"create_guided_presentation","id":"guided-detail","input":input})).unwrap();
    assert_eq!(created["validation"]["ready"],true);
    assert_eq!(created["document"]["parts"][0]["stale"],false);
    assert_eq!(created["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0]["detail_font_size"],16.0);
    let children=created["document"]["deck"]["slides"][0]["elements"][4]["children"].as_array().unwrap();
    let node=children.iter().find(|child|child["id"].as_str().unwrap().ends_with("-n-review")).unwrap();
    assert_eq!(node["text"],"Review\nCheck evidence\nConfirm scope");
    // The size asked for, scaled with the diagram into the 498px body frame (issue 143): 16 * 498 / 512.
    assert_eq!(node["format"]["paragraphs"][1]["runs"][0]["style"]["font_size"],15.5625);
    assert!(children.iter().all(|child|!child["id"].as_str().unwrap().ends_with("-nd-review")));
    assert!(children.iter().all(|child|!child["id"].as_str().unwrap().ends_with("-title")));
}

#[test]
fn guided_authoring_defaults_distinguish_reading_and_projection() {
    for (profile, floor, headline_size) in [("status-report",16.0,34.0),("technical-explainer",16.0,34.0),("consulting-decision",16.0,34.0),("event-talk",24.0,40.0)] {
        let mut input = authoring_brief(profile);
        input["authoring"] = json!({});
        let result = execute_request(json!({"op":"create_guided_presentation","id":"authoring-defaults","input":input}));
        assert!(result.is_ok(), "authoring settings should compile: {result:?}");
        let created = result.unwrap();
        let elements = created["document"]["deck"]["slides"][0]["elements"].as_array().unwrap();
        assert_eq!(elements.iter().find(|element|element["id"]=="headline").unwrap()["font_size"], headline_size);
        assert_body_floor(elements.iter().find(|element|element["id"]=="guided-part-1").unwrap(), 1.0, floor);
        assert_eq!(created["document"]["parts"][0]["stale"], false);
    }
}

#[test]
fn guided_authoring_omitted_preserves_legacy_rendering_and_notes() {
    for profile in ["status-report","event-talk"] {for double in [false,true] {
        let mut input=authoring_brief(profile);
        // A preset without boxes is still drawn in one size and fitted to the slide.
        input["slides"][0]["part"]["preset"]=json!("list/balanced");
        if double {
            input["slides"][0]["headline"]=json!("The measured baseline needs another review because current evidence does not establish the expected operational benefit.");
            input["slides"][0]["support"][0]["clause"]=input["slides"][0]["headline"].clone();
        }
        let created=execute_request(json!({"op":"create_guided_presentation","id":"legacy","input":input})).unwrap();
        let slide=&created["document"]["deck"]["slides"][0];
        let elements=slide["elements"].as_array().unwrap();
        let headline=elements.iter().find(|element|element["id"]=="headline").unwrap();
        assert_eq!(headline["font_size"],if double {29.0} else {32.0});
        assert_eq!(headline["height"],if double {86.0} else {52.0});
        assert_eq!(elements[0]["font_size"],18.0);
        assert_eq!(elements[2]["font_size"],12.0);
        let mut expected=execute_request(json!({"op":"create_part","id":"guided-part-1","spec":input["slides"][0]["part"],"theme":created["document"]["deck"]["design"]["theme"]})).unwrap();
        if expected.get("element").is_some() {expected=expected["element"].clone();}
        let height=if double {474.0} else {498.0};
        fn scale(value:&mut Value,factor:f64) {
            for field in ["y","height","view_height"] {if let Some(number)=value[field].as_f64() {value[field]=json!(number*factor);}}
            if let Some(size)=value["font_size"].as_f64() {value["font_size"]=json!((size*factor).clamp(8.0,120.0).max(12.0));}
            if let Some(size)=value["stroke_width"].as_f64().filter(|size|*size>0.0) {value["stroke_width"]=json!((size*factor).max(0.5));}
            if let Some(children)=value.get_mut("children").and_then(Value::as_array_mut) {for child in children {scale(child,factor);}}
        }
        for child in expected["children"].as_array_mut().unwrap() {
            scale(child,height/512.0);
            if profile=="event-talk" && child["type"]=="text" && child["y"].as_f64().unwrap()>70.0 && child["height"].as_f64().unwrap()>=40.0 {child["font_size"]=json!(child["font_size"].as_f64().unwrap().max(22.0));}
        }
        expected["height"]=json!(height);expected["view_height"]=json!(height);expected["y"]=json!(if double {168.0} else {144.0});
        assert_eq!(elements.iter().find(|element|element["id"]=="guided-part-1").unwrap(),&expected);
        let notes=slide["notes"].as_str().unwrap();
        assert!(!notes.contains("speaker_notes"));
        assert!(notes.ends_with("Semantic truth and Office parity require human review."));
        input["authoring"]=Value::Null;
        let null_settings=execute_request(json!({"op":"create_guided_presentation","id":"legacy","input":input})).unwrap();
        assert_eq!(created,null_settings);
    }}
}

#[test]
fn guided_authoring_overrides_are_visible_and_native_metadata_roundtrips() {
    for (profile,context,floor,headline_size) in [("status-report","projection",24.0,40.0),("event-talk","reading",16.0,34.0)] {
        let mut input=authoring_brief(profile);
        input["authoring"]=json!({"context":context});
        let created=execute_request(json!({"op":"create_guided_presentation","id":"context-override","input":input})).unwrap();
        let elements=created["document"]["deck"]["slides"][0]["elements"].as_array().unwrap();
        assert_eq!(elements[1]["font_size"],headline_size);
        assert_body_floor(&elements[4],1.0,floor);
    }
    let mut input=authoring_brief("status-report");
    input["authoring"]=json!({"body_font_min":24,"headline_font_size":48,"font_family":"Arial","density":"compact","spacing":"relaxed"});
    input["brand_color"]=json!("A12233");
    input["slides"][0]["part"]["data"]["items"][0]["detail"]=json!("Review\nThen act");
    let created=execute_request(json!({"op":"create_guided_presentation","id":"explicit-authoring","input":input})).unwrap();
    let deck=&created["document"]["deck"];
    assert_eq!(deck["design"]["theme"]["colors"]["accent1"],"A12233");
    for role in ["major","minor","east_asian","complex_script"] {assert_eq!(deck["design"]["theme"]["fonts"][role],"Arial");}
    let elements=deck["slides"][0]["elements"].as_array().unwrap();
    assert_eq!(elements[1]["font_size"],48.0);
    assert_eq!(elements[4]["x"],48.0);assert_eq!(elements[4]["width"],1184.0);
    assert_body_floor(&elements[4],1.0,24.0);
    let detail=elements[4]["children"].as_array().unwrap().iter().find(|child|child["text"]=="Review\nThen act").unwrap();
    assert_eq!(detail["format"]["font_family"],"Arial");
    assert_eq!(detail["format"]["paragraphs"][0]["line_spacing"],json!({"kind":"percent","value":108333}));
    assert_eq!(detail["format"]["paragraphs"][0]["space_after"],json!({"kind":"percent","value":0}));
    let mut comfortable=input.clone();comfortable["authoring"]["density"]=json!("comfortable");comfortable["authoring"]["spacing"]=json!("standard");
    let alternative=execute_request(json!({"op":"create_guided_presentation","id":"comfortable-authoring","input":comfortable})).unwrap();
    assert_ne!(deck["slides"][0]["elements"],alternative["document"]["deck"]["slides"][0]["elements"]);
    let standard=alternative["document"]["deck"]["slides"][0]["elements"][4]["children"].as_array().unwrap().iter().find(|child|child["text"]=="Review\nThen act").unwrap();
    assert_eq!(standard["format"]["paragraphs"][0]["line_spacing"],json!({"kind":"percent","value":95833}));
    let exported=execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"authoring-reopened","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["stale"],false);
    assert_eq!(reopened["document"]["parts"][0]["spec"],created["document"]["parts"][0]["spec"]);
    let part=reopened["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element|element["id"]=="guided-part-1").unwrap();
    assert_body_floor(part,1.0,24.0);
    assert!(part["children"].as_array().unwrap().iter().any(|child|child["type"]=="text"));
}

#[test]
fn guided_authoring_speaker_notes_append_once_and_preserve_evidence() {
    let mut input=authoring_brief("status-report");
    let original=execute_request(json!({"op":"create_guided_presentation","id":"notes","input":input})).unwrap();
    let speaker="\u{1f4ac}".repeat(4000);
    input["slides"][0]["speaker_notes"]=json!(speaker);
    let created=execute_request(json!({"op":"create_guided_presentation","id":"notes","input":input})).unwrap();
    let expected=format!("{}\nSpeaker notes:\n{speaker}",original["document"]["deck"]["slides"][0]["notes"].as_str().unwrap());
    assert_eq!(created["document"]["deck"]["slides"][0]["notes"],expected);
    assert_eq!(created["document"]["parts"],original["document"]["parts"]);
    let exported=execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"notes-reopened","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["deck"]["slides"][0]["notes"],expected);
    assert!(expected.contains("Ledger:") && expected.contains("Evidence:") && expected.contains("source-a"));
    input["slides"][0]["speaker_notes"]=json!(format!("{speaker}x"));
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
    input["slides"][0]["speaker_notes"]=json!(speaker);
    input["evidence"]=json!((0..4).map(|index|json!({"id":format!("source-{index}"),"kind":"source","reference":"Synthetic fixture","statement":"s".repeat(1200)})).collect::<Vec<_>>());
    input["slides"][0]["support"][0]["evidence_ids"]=json!(["source-0","source-1","source-2","source-3"]);
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],false);
    assert!(checked["issues"].to_string().contains("8000"),"{checked}");
}

#[test]
fn guided_ledger_notes_none_keeps_speaker_text_and_legacy_slide_geometry() {
    let mut input=authoring_brief("status-report");
    input["slides"][0]["speaker_notes"]=json!("Explain the evidence first.\nKeep the original caveat.");
    let legacy=execute_request(json!({"op":"create_guided_presentation","id":"notes-mode","input":input})).unwrap();
    input["authoring"]=json!({"ledger_notes":"none"});
    let created=execute_request(json!({"op":"create_guided_presentation","id":"notes-mode","input":input})).unwrap();
    assert_eq!(created["document"]["deck"]["slides"][0]["notes"],input["slides"][0]["speaker_notes"]);
    assert_eq!(created["document"]["deck"]["slides"][0]["elements"],legacy["document"]["deck"]["slides"][0]["elements"]);
    assert_eq!(created["document"]["parts"],legacy["document"]["parts"]);
}

#[test]
fn guided_ledger_notes_records_roundtrip_outside_presenter_notes() {
    for mode in ["summary","none"] {
        let mut input=brief("status-report");
        input["authoring"]=json!({"ledger_notes":mode});
        input["evidence"][0]["reference"]=json!("Approved synthetic & illustrative <fixture> \"reference\"");
        input["slides"][0]["speaker_notes"]=json!("Explain the synthetic comparison first.\nPause before the recommendation.");
        let created=execute_request(json!({"op":"create_guided_presentation","id":"notes-record","input":input})).unwrap();
        let document=&created["document"];
        let notes=document["deck"]["slides"][0]["notes"].as_str().unwrap();
        assert!(notes.starts_with(input["slides"][0]["speaker_notes"].as_str().unwrap()));
        assert!(!notes.contains("\"body_paths\"") && !notes.contains("\"statement\""),"{notes}");
        if mode=="summary" {assert!(notes.contains("Authoring summary") && notes.contains("source-a"),"{notes}");}
        let record=&document["guided_record"];
        assert_eq!(record["version"],1);
        assert_eq!(record["input"]["evidence"],input["evidence"]);
        assert_eq!(record["input"]["slides"][0]["support"],input["slides"][0]["support"]);
        assert_eq!(record["input"]["slides"][0]["numbers"],input["slides"][0]["numbers"]);
        assert!(record["input"]["slides"][0].get("speaker_notes").is_none());
        let exported=execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        let reopened=execute_request(json!({"op":"open_presentation","id":"notes-record-reopened","base64":exported["base64"]})).unwrap();
        assert_eq!(reopened["document"]["guided_record"],*record);
        assert_eq!(reopened["document"]["deck"]["slides"][0]["notes"],notes);
        assert_eq!(reopened["document"]["parts"][0]["stale"],false);
    }
}

#[test]
fn guided_ledger_notes_budgets_remain_independent_and_reject_invalid_modes() {
    let mut input=authoring_brief("status-report");
    let speaker="\u{1f4ac}".repeat(4000);
    input["slides"][0]["speaker_notes"]=json!(speaker);
    input["evidence"]=json!((0..4).map(|index|json!({"id":format!("source-{index}"),"kind":"source","reference":"Synthetic fixture","statement":"s".repeat(1200)})).collect::<Vec<_>>());
    input["slides"][0]["support"][0]["evidence_ids"]=json!(["source-0","source-1","source-2","source-3"]);
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
    for mode in ["summary","none"] {
        input["authoring"]=json!({"ledger_notes":mode});
        let created=execute_request(json!({"op":"create_guided_presentation","id":"notes-budgets","input":input})).unwrap();
        let notes=created["document"]["deck"]["slides"][0]["notes"].as_str().unwrap();
        assert!(notes.starts_with(&speaker) && notes.chars().count()<=8000);
        if mode=="none" {assert_eq!(notes,speaker);}
        assert_eq!(created["document"]["guided_record"]["input"]["evidence"],input["evidence"]);
        input["slides"][0]["speaker_notes"]=json!(format!("{speaker}x"));
        let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
        assert_eq!(checked["ready"],false);
        assert!(checked["issues"].to_string().contains("4000"),"{checked}");
        input["slides"][0]["speaker_notes"]=json!(speaker);
    }
    for mode in [json!("private"),json!(true),json!(1),json!({}),json!([])] {
        input["authoring"]["ledger_notes"]=mode;
        assert!(execute_request(json!({"op":"create_guided_presentation","id":"invalid-notes-mode","input":input})).is_err());
    }
    for mode in ["summary","none"] {
        let mut empty=authoring_brief("status-report");empty["authoring"]=json!({"ledger_notes":mode});
        let created=execute_request(json!({"op":"create_guided_presentation","id":"empty-speaker","input":empty})).unwrap();
        let notes=created["document"]["deck"]["slides"][0]["notes"].as_str().unwrap();
        if mode=="none" {assert_eq!(notes,"");} else {assert!(notes.starts_with("Authoring summary"));}
    }
    input["language"]=json!("ja");input["authoring"]=json!({"ledger_notes":"summary"});
    let created=execute_request(json!({"op":"create_guided_presentation","id":"japanese-notes","input":input})).unwrap();
    assert!(created["document"]["deck"]["slides"][0]["notes"].as_str().unwrap().contains("作成根拠の要約"));
}

#[test]
fn guided_ledger_notes_record_is_bounded_hashed_and_recoverable() {
    use aislide_core::document::{self,Document,SessionRecovery,Transaction};
    let mut input=authoring_brief("status-report");input["authoring"]=json!({"ledger_notes":"none"});
    let created=execute_request(json!({"op":"create_guided_presentation","id":"record-lifecycle","input":input})).unwrap();
    let original:Document=serde_json::from_value(created["document"].clone()).unwrap();
    let checkpoint=document::export(&original).unwrap();
    let restored=document::open(checkpoint["base64"].as_str().unwrap(),serde_json::from_value(checkpoint["checkpoint"].clone()).unwrap()).unwrap();
    assert_eq!(restored.hash,original.hash);
    let reopened=document::open_presentation("checkpoint-native".into(),base64::Engine::decode(&base64::engine::general_purpose::STANDARD,checkpoint["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(reopened["document"]["guided_record"],created["document"]["guided_record"]);
    let changed=document::transact(&original,Transaction{expected_revision:original.revision,expected_hash:original.hash.clone(),operations:serde_json::from_value(json!([
        {"op":"replace","path":"/deck/slides/0/notes","value":"Later human explanation"},
        {"op":"replace","path":"/guided_record/input/title","value":"Explicitly corrected creation record"},
    ])).unwrap()}).unwrap();
    let receipt=changed.receipt.clone().unwrap();
    assert_eq!(changed.document.guided_record.as_ref().unwrap().input.slides[0].headline,original.guided_record.as_ref().unwrap().input.slides[0].headline);
    document::verify_session_recovery(SessionRecovery{format:"aislide.session".into(),version:3,capacity_profile:original.capacity_profile,document:changed.document.clone(),past:vec![receipt.clone()],future:Vec::new(),history_boundary:None}).unwrap();
    let undone=document::undo(&changed.document,changed.document.revision,receipt).unwrap();
    assert_eq!(undone.document.hash,original.hash);
    let mut tampered=original.clone();tampered.guided_record.as_mut().unwrap().input.title="Tampered outside a transaction".into();
    assert!(document::verify(&tampered).is_err());
    for (path,value) in [
        ("/guided_record/version",json!(2)),
        ("/guided_record/input/slides/0/speaker_notes",json!("Duplicated human text")),
        ("/guided_record/input/title",json!("s".repeat(aislide_core::guided::MAX_RECORD_BYTES))),
    ] {
        let result=document::transact(&original,Transaction{expected_revision:original.revision,expected_hash:original.hash.clone(),operations:serde_json::from_value(json!([{"op":"add","path":path,"value":value}])).unwrap()});
        assert!(result.is_err(),"{path}");
        assert!(result.err().unwrap().to_string().contains("guided creation record"),"{path}");
        document::verify(&original).unwrap();
    }
}

fn two_page_guided_document() -> Value {
    let mut input = authoring_brief("status-report");
    let mut second = input["slides"][0].clone(); second["id"] = json!("second");
    input["slides"].as_array_mut().unwrap().push(second);
    execute_request(json!({"op":"create_guided_presentation","id":"fixed-annotations","input":input})).unwrap()["document"].clone()
}

// The SMALL_TEXT findings about an element of a slide. The fixed source lines and page numbers of guided slides are one finding for all the
// selected pages (issue #146), so a finding belongs to every slide it lists, not only to the first.
fn small_text_findings(document: &Value, options: Value, slide_id: &str, element_id: &str) -> Vec<Value> {
    let report = execute_request(json!({"op":"preflight_presentation","document":document,"options":options})).unwrap();
    report["findings"].as_array().unwrap().iter()
        .filter(|finding| finding["code"] == "SMALL_TEXT" && finding["affected_slide_ids"].as_array().unwrap().contains(&json!(slide_id)) && finding["element_ids"] == json!([element_id])).cloned().collect()
}

fn severities(document: &Value, slide_id: &str) -> Vec<Value> {
    ["source", "page"].iter().flat_map(|element| small_text_findings(document, json!({"page_indices":[0,1]}), slide_id, element)).map(|finding| finding["severity"].clone()).collect()
}

#[test]
fn issue77_guided_source_lines_and_page_numbers_are_information_for_every_selection_and_floor() {
    let document = two_page_guided_document();
    for slide in document["deck"]["slides"].as_array().unwrap() {
        let element = |id: &str| slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap().clone();
        assert_eq!((element("source")["font_size"].as_f64(), element("page")["font_size"].as_f64()), (Some(12.0), Some(12.0)));
    }
    for options in [json!({"page_indices":[0,1]}), json!({"page_indices":[0,1],"include_inherited":false}), json!({"page_indices":[0,1],"min_font_size":24})] {
        for (page, slide) in ["evidence-slide", "second"].into_iter().enumerate() {
            for (element, role) in [("source", "source line"), ("page", "page number")] {
                let findings = small_text_findings(&document, options.clone(), slide, element);
                assert_eq!(findings.len(), 1, "{options} {slide}/{element}: {findings:?}");
                assert_eq!(findings[0]["severity"], "info");
                assert_eq!((&findings[0]["affected_page_indices"], &findings[0]["affected_slide_ids"]), (&json!([0, 1]), &json!(["evidence-slide", "second"])), "page {page}: one finding for both pages");
                let message = findings[0]["message"].as_str().unwrap();
                assert!(message.contains(role) && message.contains("fixed 12px") && message.contains("guided input does not resize"), "{message}");
                assert!(!findings[0]["suggestions"].as_array().unwrap().is_empty());
            }
        }
    }
    let selected = small_text_findings(&document, json!({"page_indices":[1]}), "second", "source");
    assert_eq!(selected.len(), 1);
    assert_eq!((&selected[0]["page_index"], &selected[0]["affected_page_indices"]), (&json!(1), &json!([1])));
    assert!(small_text_findings(&document, json!({"page_indices":[1]}), "evidence-slide", "source").is_empty(), "only the selected page is reported");
    for element in ["source", "page"] {
        assert!(small_text_findings(&document, json!({"page_indices":[0,1],"min_font_size":12}), "second", element).is_empty(), "12px meets a 12px floor");
    }
}

#[test]
fn issue77_the_exemption_ends_for_text_that_is_not_the_generated_annotation() {
    let document = two_page_guided_document();
    let apply = |document: &Value, operations: Value| execute_request(json!({"op":"apply_operations","document":document,
        "expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations})).unwrap()["document"].clone();
    assert_eq!(severities(&document, "second"), [json!("info"), json!("info")]);

    // What the text says is not what the preset fixes.
    let reworded = apply(&document, json!([{"op":"set_rich_text","slide_id":"second","id":"source","paragraphs":[{"runs":[{"text":"[source-a] A different locator"}]}]}]));
    assert_eq!(severities(&reworded, "second"), [json!("info"), json!("info")]);

    // A size the author chose is theirs: below the floor it is a warning, at or above it there is nothing to report.
    for (size, expected) in [(14, Some("warning")), (16, None), (20, None), (12, Some("info"))] {
        let resized = apply(&document, json!([{"op":"set_text_style","slide_id":"second","ids":["source"],"style":{"font_size":size}}]));
        let findings = small_text_findings(&resized, json!({"page_indices":[0,1]}), "second", "source");
        assert_eq!(findings.iter().map(|finding| finding["severity"].as_str().unwrap()).collect::<Vec<_>>(), expected.into_iter().collect::<Vec<_>>(), "size {size}");
        assert_eq!(severities(&resized, "evidence-slide"), [json!("info"), json!("info")], "the other slide is untouched");
    }
    // One smaller run is enough to make the frame ordinary text again.
    let run = apply(&document, json!([{"op":"set_rich_text","slide_id":"second","id":"source","paragraphs":[{"runs":[{"text":"[source-a] "},{"text":"fine print","style":{"font_size":10}}]}]}]));
    let findings = small_text_findings(&run, json!({"page_indices":[0,1]}), "second", "source");
    assert_eq!(findings.iter().map(|finding| finding["severity"].as_str().unwrap()).collect::<Vec<_>>(), ["warning"]);
}

#[test]
fn issue77_same_named_text_outside_a_guided_slide_stays_a_warning() {
    let document = two_page_guided_document();
    // The slide leaves the guided layout: its text is no longer drawn by guided creation.
    let mut deck = document["deck"].clone();
    deck["slides"][1]["layout_id"] = Value::Null;
    let moved = execute_request(json!({"op":"new_document","id":"left-layout","deck":deck})).unwrap();
    for element in ["source", "page"] {
        assert_eq!(small_text_findings(&moved, json!({"page_indices":[0,1]}), "evidence-slide", element)[0]["severity"], "info");
        assert_eq!(small_text_findings(&moved, json!({"page_indices":[0,1]}), "second", element)[0]["severity"], "warning");
    }
    // A hand-made deck with the same IDs and sizes has nothing that guided creation drew.
    let mut plain = execute_request(json!({"op":"create_presentation","id":"plain","title":"Plain"})).unwrap()["deck"].clone();
    plain["slides"][0]["elements"] = json!([
        {"type":"text","id":"source","x":64,"y":658,"width":600,"height":30,"text":"Source: synthetic","font_size":12,"color":"000000","bold":false},
        {"type":"text","id":"page","x":1132,"y":676,"width":84,"height":26,"text":"1 / 1","font_size":12,"color":"000000","bold":false}
    ]);
    let plain = execute_request(json!({"op":"new_document","id":"plain-annotations","deck":plain})).unwrap();
    let slide_id = plain["deck"]["slides"][0]["id"].clone();
    for element in ["source", "page"] {
        let findings = small_text_findings(&plain, json!({"page_indices":[0]}), slide_id.as_str().unwrap(), element);
        assert_eq!(findings.len(), 1, "{element}");
        assert_eq!(findings[0]["severity"], "warning");
    }
    // Body text on a guided slide is not an annotation either.
    let mut body = document["deck"].clone();
    body["slides"][1]["elements"].as_array_mut().unwrap().push(json!({"type":"text","id":"footnote","x":64,"y":600,"width":600,"height":30,"text":"Small body note","font_size":12,"color":"000000","bold":false}));
    let body = execute_request(json!({"op":"new_document","id":"guided-body","deck":body})).unwrap();
    assert_eq!(small_text_findings(&body, json!({"page_indices":[0,1]}), "second", "footnote")[0]["severity"], "warning");
}

#[test]
fn issue77_the_exemption_survives_native_reopening_and_slide_duplication() {
    let document = two_page_guided_document();
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"fixed-annotations-native","base64":exported["base64"]})).unwrap()["document"].clone();
    for slide in ["evidence-slide", "second"] {
        assert_eq!(severities(&reopened, slide), [json!("info"), json!("info")], "{slide} after reopening");
    }
    let duplicated = execute_request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"duplicate","slide_id":"evidence-slide","id":"copy"}]})).unwrap();
    let copied = &duplicated["document"];
    assert_eq!(copied["deck"]["slides"][1]["id"], "copy");
    let report = execute_request(json!({"op":"preflight_presentation","document":copied,"options":{"page_indices":[0,1,2]}})).unwrap();
    for element in ["source", "page"] {
        let findings: Vec<_> = report["findings"].as_array().unwrap().iter()
            .filter(|finding| finding["code"] == "SMALL_TEXT" && finding["affected_slide_ids"].as_array().unwrap().contains(&json!("copy")) && finding["element_ids"] == json!([element])).collect();
        assert_eq!(findings.len(), 1, "{element}");
        assert_eq!(findings[0]["severity"], "info");
    }
}

fn wcag_contrast(foreground: &str, background: &str) -> f64 {
    let luminance = |color: &str| [(0, 0.2126), (2, 0.7152), (4, 0.0722)].into_iter().map(|(offset, weight)| {
        let channel = f64::from(u8::from_str_radix(&color[offset..offset + 2], 16).unwrap()) / 255.0;
        weight * if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
    }).sum::<f64>();
    let (first, second) = (luminance(foreground), luminance(background));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn theme_color(deck: &Value, color: &str) -> String {
    color.strip_prefix('@').map_or_else(|| color.to_owned(), |key| deck["design"]["theme"]["colors"][key].as_str().unwrap_or_else(|| panic!("theme color {key}")).to_owned())
}

fn collect_text(value: &Value, output: &mut Vec<Value>) {
    match value {
        Value::Array(values) => for value in values { collect_text(value, output); },
        Value::Object(object) => {
            if object.get("type").is_some_and(|kind| kind == "text") { output.push(value.clone()); }
            for child in object.values() { collect_text(child, output); }
        }
        _ => {}
    }
}

fn issue75_input() -> Value {
    json!({"version":1,"title":"Repro","language":"ja","profile_id":"technical-explainer","audience":"検証担当","purpose":"不具合の再現","governing_message":"合成データで不具合を再現する",
        "authoring":{"context":"reading","headline_style":"keyword","ledger_notes":"summary"},
        "evidence":[{"id":"E1","kind":"source","reference":"synthetic","statement":"合成データ"}],
        "slides":[{"id":"r1","section":"再現","headline":"グループの一覧","question":"何があるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"outcome","parallel_basis":"領域","transition":"終わり",
            "support":[{"clause":"グループの一覧","body_paths":["/data/groups/0/items/0"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"list-set/balanced","title":"領域ごとの項目","data":{"kind":"groups","groups":(1..=5).map(|index| json!({"label":format!("Domain {index}"),"items":["Plan","Build","Measure"]})).collect::<Vec<_>>()}}}]})
}

#[test]
fn issue75_guided_group_headings_and_annotations_are_readable_for_any_brand_color() {
    for brand in [None, Some("1976D2"), Some("FFEB3B"), Some("F5F5F5"), Some("0B1F3A"), Some("E53935")] {
        let mut input = issue75_input();
        if let Some(brand) = brand { input["brand_color"] = json!(brand); }
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue75","input":input})).unwrap_or_else(|error| panic!("{brand:?}: {error}"));
        let deck = &created["document"]["deck"];
        let mut texts = Vec::new();
        collect_text(&deck["slides"][0]["elements"], &mut texts);
        let background = theme_color(deck, deck["slides"][0]["background"].as_str().unwrap());
        let headings: Vec<_> = texts.iter().filter(|text| text["text"].as_str().is_some_and(|text| text.starts_with("Domain "))).collect();
        assert_eq!(headings.len(), 5, "{brand:?}");
        for heading in headings {
            let ratio = wcag_contrast(&theme_color(deck, heading["color"].as_str().unwrap()), &background);
            assert!(ratio >= 4.5, "{brand:?}: {} is {ratio:.2}:1 on {background}", heading["text"]);
            assert_eq!(heading["color"], "@dk1", "headings are text; the group accent stays on the rule above it");
        }
        for id in ["source", "page"] {
            let text = texts.iter().find(|text| text["id"] == id).unwrap();
            assert_eq!(text["font_size"], 12.0);
            let ratio = wcag_contrast(&theme_color(deck, text["color"].as_str().unwrap()), &background);
            assert!(ratio >= 4.5, "{brand:?}: {id} is {ratio:.2}:1");
        }
        // Decoration keeps the pale tints, so the repair does not darken the accents.
        let colors = &deck["design"]["theme"]["colors"];
        assert!(wcag_contrast(colors["accent4"].as_str().unwrap(), "FFFFFF") < 3.0 || brand == Some("0B1F3A") || brand == Some("E53935"), "{brand:?}");
        assert!(wcag_contrast(colors["dk2"].as_str().unwrap(), colors["lt2"].as_str().unwrap()) >= 4.5, "the annotation color also reads on the neutral panel");
    }
}

#[test]
fn issue75_no_guided_part_draws_text_in_a_pale_accent_tint() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut checked = 0;
    let mut pale = Vec::new();
    for entry in catalog["presets"].as_array().unwrap() {
        let preset = entry["id"].as_str().unwrap();
        let mut input = authoring_brief("status-report");
        input["slides"][0]["part"] = entry["example"].clone();
        input["slides"][0]["support"][0]["body_paths"] = json!(["/data"]);
        input["slides"][0]["numbers"] = catalog_brief(preset)["slides"][0]["numbers"].clone();
        let Ok(created) = execute_request(json!({"op":"create_guided_presentation","id":"issue75-catalog","input":input})) else { continue; };
        checked += 1;
        let deck = &created["document"]["deck"];
        let mut texts = Vec::new();
        collect_text(&deck["slides"][0]["elements"], &mut texts);
        for text in texts {
            let mut colors = vec![text["color"].as_str().unwrap()];
            if let Some(paragraphs) = text["format"]["paragraphs"].as_array() {
                for paragraph in paragraphs {
                    for run in paragraph["runs"].as_array().unwrap() {
                        if !run["text"].as_str().unwrap_or("").trim().is_empty() {
                            if let Some(run_color) = run["style"]["color"].as_str() { colors.push(run_color); }
                        }
                    }
                }
            }
            for color in colors {
                if !color.starts_with("@accent") { continue; }
                // The darker of the two light backgrounds a part draws on.
                if wcag_contrast(&theme_color(deck, color), &theme_color(deck, "@lt2")) < 3.0 {
                    pale.push(format!("{preset}: {} {color}", text["text"]));
                }
            }
        }
    }
    assert!(checked >= 40, "only {checked} presets could be checked");
    assert!(pale.is_empty(), "text in an accent that is pale on the panel color: {pale:#?}");
}

fn recolor_text(value: &mut Value, text: &str, color: &str) -> Option<String> {
    match value {
        Value::Array(values) => values.iter_mut().find_map(|value| recolor_text(value, text, color)),
        Value::Object(object) => {
            if object.get("type").is_some_and(|kind| kind == "text") && object.get("text").is_some_and(|value| value == text) {
                object.insert("color".into(), json!(color));
                return object.get("id").and_then(Value::as_str).map(str::to_owned);
            }
            object.values_mut().find_map(|child| recolor_text(child, text, color))
        }
        _ => None,
    }
}

#[test]
fn issue76_guided_deck_text_is_checked_and_a_pale_heading_is_reported() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue76","input":issue75_input()})).unwrap();
    let document = &created["document"];
    assert_eq!(document["deck"]["slides"][0]["inherit_background"], true);
    let report = execute_request(json!({"op":"check_accessibility","document":document})).unwrap();
    let low = |report: &Value| report["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "text_contrast_low").count();
    assert_eq!(low(&report), 0, "{report}");
    // 4 slide texts (section, headline, source, page) and the 21 texts of the part, all inside groups on an inherited background.
    assert_eq!((report["contrast_checked"].as_u64(), report["contrast_unsupported"].as_u64()), (Some(25), Some(0)), "{report}");
    assert!(report["issues"].as_array().unwrap().iter().all(|issue| issue["code"] != "contrast_background_unverified"), "{report}");

    // The pale tint of the report: drawn in the fourth accent again, the heading is found.
    let mut deck = document["deck"].clone();
    let id = recolor_text(&mut deck["slides"][0]["elements"], "Domain 4", "@accent4").expect("the fourth group heading");
    let expected = wcag_contrast(&theme_color(&deck, "@accent4"), &theme_color(&deck, "@lt2"));
    assert!(expected < 3.0, "the default brand's fourth accent is pale: {expected:.2}:1");
    let pale = aislide_core::review::check_accessibility(&serde_json::from_value(deck).unwrap());
    let found: Vec<_> = pale.issues.iter().filter(|issue| issue.code == "text_contrast_low").collect();
    assert_eq!(found.len(), 1, "{:?}", pale.issues);
    assert_eq!(found[0].element_id.as_deref(), Some(id.as_str()));
    assert!((found[0].contrast_ratio.unwrap() - expected).abs() < 0.01, "{:?} vs {expected}", found[0].contrast_ratio);
    assert!([Some(3.0), Some(4.5)].contains(&found[0].required_ratio), "{:?}", found[0].required_ratio);
    assert_eq!((pale.contrast_checked, pale.contrast_unsupported), (25, 0));
}

fn issue74_part(long: &[(usize, &str)]) -> Value {
    let mut rows: Vec<Value> = (0..5).map(|index| json!({"from":format!("旧方式 {index}"),"to":format!("新方式 {index}"),"detail":"説明"})).collect();
    for (row, field) in long { rows[*row][*field] = json!(if *field == "detail" { "説明".repeat(100) } else { "あ".repeat(48) }); }
    json!({"version":1,"preset":"before-after/shift","title":"変更点","data":{"kind":"shift_rows","from_label":"前","to_label":"後",
        "message":{"text":"選定の基準を統一した","detail":"全体の説明は別の資料にある"},"rows":rows}})
}

fn issue74_slide(id: &str, transition: &str, part: Value) -> Value {
    json!({"id":id,"section":"再現","headline":format!("変更点 {id}"),"question":"何が変わるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"outcome","parallel_basis":"変更","transition":transition,
        "support":[{"clause":format!("変更点 {id}"),"body_paths":["/data/rows/0/from","/data/rows/0/to"],"evidence_ids":["E1"]}],"part":part})
}

fn issue74_input(slides: Vec<Value>) -> Value {
    let mut input = issue75_input();
    input["slides"] = json!(slides);
    input
}

fn issue74_diagnostics(checked: &Value) -> Vec<(String, String, Option<String>)> {
    checked["diagnostics"].as_array().map_or_else(Vec::new, |list| list.iter().map(|entry| (entry["code"].as_str().unwrap().to_owned(), entry["slide_id"].as_str().unwrap().to_owned(), entry["path"].as_str().map(str::to_owned))).collect())
}

#[test]
fn issue74_validation_reports_every_text_that_does_not_fit_with_its_slide_and_field() {
    let first = issue75_input()["slides"][0].clone();
    let slides = vec![
        first,
        issue74_slide("r2", "次へ", issue74_part(&[(0, "from"), (2, "detail")])),
        issue74_slide("r3", "終わり", issue74_part(&[(1, "to"), (3, "from")])),
    ];
    let input = issue74_input(slides);
    // The two shift parts really do not fit: the single-error `create_part` still reports the first text only.
    let single = execute_request(json!({"op":"create_part","id":"single","spec":input["slides"][1]["part"]})).unwrap_err().to_string();
    assert!(single.contains("does not fit at its fixed font size") && single.contains("rows[0].from"), "{single}");

    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], false, "{checked}");
    let found = issue74_diagnostics(&checked);
    let shown: Vec<_> = found.iter().map(|(_, slide, path)| (slide.as_str(), path.as_deref().unwrap_or(""))).collect();
    assert_eq!(shown, [("r2", "/data/rows/0/from"), ("r2", "/data/rows/2/detail"), ("r3", "/data/rows/1/to"), ("r3", "/data/rows/3/from")], "{checked}");
    assert!(found.iter().all(|(code, ..)| ["PART_TEXT_OVERFLOW", "PART_MISSING_GLYPHS"].contains(&code.as_str())), "{found:?}");
    for entry in checked["diagnostics"].as_array().unwrap() {
        assert_eq!(entry["preset"], "before-after/shift");
        if entry["code"] == "PART_TEXT_OVERFLOW" { assert!(entry["measured_px"].as_u64().unwrap() > entry["available_px"].as_u64().unwrap(), "{entry}"); }
    }
    // Every problem is also a sentence, led by the input's slide ID and the spec path, in the same order.
    let issues: Vec<_> = checked["issues"].as_array().unwrap().iter().map(|issue| issue.as_str().unwrap()).collect();
    assert_eq!(issues.len(), 4, "{checked}");
    for (issue, (slide, path)) in issues.iter().zip(&shown) { assert!(issue.starts_with(&format!("{slide} / {path}: before-after/shift text ")), "{issue}"); }

    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue74","input":input})).unwrap_err().to_string();
    assert!(created.contains("r2 / /data/rows/0/from") && created.contains("r3 / /data/rows/3/from"), "{created}");

    // Moving a slide moves its diagnostics with it; the slide ID never comes from the element number.
    let mut swapped = input.clone();
    swapped["slides"].as_array_mut().unwrap().swap(1, 2);
    swapped["slides"][1]["transition"] = json!("次へ");
    swapped["slides"][2]["transition"] = json!("終わり");
    let after = issue74_diagnostics(&execute_request(json!({"op":"validate_guided_presentation","input":swapped})).unwrap());
    let slide_ids: Vec<_> = after.iter().map(|(_, slide, _)| slide.as_str()).collect();
    assert_eq!(slide_ids, ["r3", "r3", "r2", "r2"], "{after:?}");

    // Once every text fits, the input is ready again and nothing is reported.
    let fixed = issue74_input(vec![issue75_input()["slides"][0].clone(), issue74_slide("r2", "次へ", issue74_part(&[])), issue74_slide("r3", "終わり", issue74_part(&[]))]);
    let ready = execute_request(json!({"op":"validate_guided_presentation","input":fixed})).unwrap();
    assert_eq!(ready["ready"], true, "{ready}");
    assert!(ready.get("diagnostics").is_none() && ready["issues"].as_array().unwrap().is_empty(), "{ready}");
    execute_request(json!({"op":"create_guided_presentation","id":"issue74-fixed","input":fixed})).unwrap();
}

#[test]
fn issue74_slides_are_checked_independently_of_each_other_and_of_other_input_problems() {
    let mut broken = issue75_input()["slides"][0].clone();
    broken["part"]["data"]["groups"] = json!([{"label":"Only one","items":["Plan"]}]);
    let slides = vec![broken, issue74_slide("r2", "次へ", issue74_part(&[(0, "from")])), issue74_slide("r3", "終わり", issue74_part(&[(1, "to")]))];
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":issue74_input(slides.clone())})).unwrap();
    let found = issue74_diagnostics(&checked);
    let shown: Vec<_> = found.iter().map(|(code, slide, path)| (code.as_str(), slide.as_str(), path.as_deref())).collect();
    assert_eq!(shown[0], ("PART_INVALID", "r1", None), "{checked}");
    assert_eq!(shown[1..].iter().map(|(_, slide, path)| (*slide, *path)).collect::<Vec<_>>(), [("r2", Some("/data/rows/0/from")), ("r3", Some("/data/rows/1/to"))], "{checked}");

    // An input that fails its other checks still gets the diagnostics of its parts, after those checks.
    let mut unchecked = issue74_input(slides);
    unchecked["audience"] = json!("");
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":unchecked})).unwrap();
    let issues: Vec<_> = checked["issues"].as_array().unwrap().iter().map(|issue| issue.as_str().unwrap()).collect();
    assert!(issues[0].starts_with("audience:"), "{issues:?}");
    assert!(issues.iter().any(|issue| issue.starts_with("r2 / /data/rows/0/from: ")) && issues.iter().any(|issue| issue.starts_with("r3 / /data/rows/1/to: ")), "{issues:?}");
    assert_eq!(checked["ready"], false);
}

#[test]
fn issue74_a_response_that_has_to_be_cut_says_how_much_was_left_out() {
    let all = [(0, "from"), (0, "to"), (0, "detail"), (1, "from"), (1, "to"), (1, "detail"), (2, "from"), (2, "to"), (2, "detail"), (3, "from"), (3, "to"), (3, "detail"), (4, "from"), (4, "to"), (4, "detail")];
    let slides: Vec<_> = (1..=32).map(|index| issue74_slide(&format!("s{index:02}"), if index == 32 { "終わり" } else { "次へ" }, issue74_part(&all))).collect();
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":issue74_input(slides)})).unwrap();
    assert_eq!(checked["diagnostics"].as_array().unwrap().len(), 200, "the list is cut at 200");
    let issues = checked["issues"].as_array().unwrap();
    let last = issues.last().unwrap().as_str().unwrap();
    assert!(last.contains("more problems in the slides are not listed"), "{last}");
    assert_eq!(issues.len(), 201);
    let omitted: usize = last.split(' ').next().unwrap().parse().unwrap();
    assert!(omitted > 0 && omitted + 200 <= 480, "{omitted}");
}

#[test]
fn issue74_a_layout_that_does_not_fit_is_still_reported_next_to_the_slides_that_do_not_compile() {
    let matrix = |transition: &str| {
        let mut slide = issue74_slide("m1", transition, json!({"version":1,"preset":"matrix/labeled","title":"Review","subtitle":"Decisions","data":{"kind":"matrix","rows":["Now","Next"],"columns":["A","B"],"cells":[["A\nB\nC\nD\nE\nF\nG\nH\nI\nJ\nK\nL","No"],["No","Yes"]]}}));
        slide["support"][0]["body_paths"] = json!(["/data/cells"]);
        slide
    };
    let authoring = json!({"body_font_min":28,"spacing":"relaxed","font_family":"Arial","headline_style":"keyword","ledger_notes":"summary"});
    let mut input = issue74_input(vec![issue74_slide("r2", "次へ", issue74_part(&[(0, "from")])), matrix("終わり")]);
    input["authoring"] = authoring.clone();
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], false, "{checked}");
    let found = issue74_diagnostics(&checked);
    assert_eq!(found[0], ("PART_TEXT_OVERFLOW".to_owned(), "r2".to_owned(), Some("/data/rows/0/from".to_owned())), "{checked}");
    assert!(found.len() > 1 && found[1..].iter().all(|(code, slide, _)| code == "LAYOUT_TEXT_OVERFLOW" && slide == "m1"), "the compiled slide keeps its layout check, as diagnostics of its own: {found:?}");
    let issues: Vec<_> = checked["issues"].as_array().unwrap().iter().map(|issue| issue.as_str().unwrap()).collect();
    assert_eq!(issues.len(), found.len(), "{checked}");
    assert!(issues[0].starts_with("r2 / /data/rows/0/from: "), "{issues:?}");
    assert!(issues[1..].iter().all(|issue| issue.starts_with("m1 / /data/cells/0/0: matrix/labeled text ") && !issue.contains("guided layout does not fit")), "{issues:?}");
    assert!(!issues.iter().any(|issue| issue.contains("r2") && issue.contains("does not fit on the finished slide")), "the slide that did not compile is not measured: {issues:?}");

    // The problems follow the order of the slides, whether they were found in a part or on the finished slide.
    let mut reversed = issue74_input(vec![matrix("次へ"), issue74_slide("r2", "終わり", issue74_part(&[(0, "from")]))]);
    reversed["authoring"] = authoring;
    let order: Vec<_> = issue74_diagnostics(&execute_request(json!({"op":"validate_guided_presentation","input":reversed})).unwrap()).into_iter().map(|(code, slide, _)| (code, slide)).collect();
    assert!(order.len() > 1 && order[..order.len() - 1].iter().all(|(code, slide)| code == "LAYOUT_TEXT_OVERFLOW" && slide == "m1"), "{order:?}");
    assert_eq!(order.last(), Some(&("PART_TEXT_OVERFLOW".to_owned(), "r2".to_owned())), "{order:?}");
}

const ISSUE89_REFERENCES: [(&str, &str); 5] = [
    ("E2", "Synthetic design note A §3.1・§3.2（検証環境での実測、2026-11-06、読み取りのクエリで実行）https://example.com/docs/synthetic/design-note-a"),
    ("E3", "Synthetic vendor documentation: Overview of the example normalization model https://example.com/docs/synthetic/overview-of-the-example-normalization-model（2026-11-06 確認）"),
    ("E4", "Synthetic repository: Parsers/ExampleSchema/Parsers/ExampleParserVendorProduct.yaml（0.6.2）と CHANGELOG（2026-11-06 確認）"),
    ("E5", "Synthetic known issues page https://example.com/docs/synthetic/normalization-known-issues（2026-11-07 確認）と検証環境での再確認（design note A §3.4）"),
    ("E6", "Synthetic received document 080（データモデル概要、用語集、index のマクロと tag の一覧）"),
];

fn issue89_rows_slide(id: &str, rows: Value, evidence_ids: &[&str]) -> Value {
    json!({"id":id,"section":"再現","headline":"判断の理由","question":"なぜか","parent_message":"governing","pattern_id":"native-part","sentence_form":"causal","parallel_basis":"理由","transition":"終わり",
        "support":[{"clause":"判断の理由","body_paths":["/data/rows/0/label"],"evidence_ids":evidence_ids}],
        "part":{"version":1,"preset":"list/icon-rows","title":"理由","data":{"kind":"icon_rows","rows":rows}}})
}

fn issue89_cited_input(notes: &str, labels: bool) -> Value {
    let mut input = issue75_input();
    for (id, reference) in ISSUE89_REFERENCES {
        let mut entry = json!({"id":id,"kind":"source","reference":reference,"statement":"合成データ"});
        if labels { entry["label"] = json!(format!("設計メモ {}", &id[1..])); }
        input["evidence"].as_array_mut().unwrap().push(entry);
    }
    input["authoring"]["ledger_notes"] = json!(notes);
    input["slides"] = json!([issue89_rows_slide("r2", json!([{"label":"理由 1","detail":"説明 1"},{"label":"理由 2","detail":"説明 2"}]), &["E2", "E3", "E4", "E5", "E6"])]);
    input
}

fn source_text(created: &Value, slide: usize) -> String {
    created["document"]["deck"]["slides"][slide]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "source").unwrap()["text"].as_str().unwrap().to_owned()
}

fn find_text(value: &Value, text: &str) -> Option<Value> {
    if value["text"] == text { return Some(value.clone()); }
    ["elements", "children"].iter().filter_map(|key| value[key].as_array()).flatten().find_map(|child| find_text(child, text))
}

fn assert_nothing_overflows(created: &Value, context: &str) {
    let report = execute_request(json!({"op":"measure_layout","deck":created["document"]["deck"]})).unwrap();
    let overflowing: Vec<_> = report["measurements"].as_array().unwrap().iter().filter(|measurement| measurement["overflow"] == true).map(|measurement| measurement["element_id"].clone()).collect();
    assert!(overflowing.is_empty(), "{context}: {overflowing:?}");
}

#[test]
fn issue89_a_layout_that_does_not_fit_is_a_diagnostic_with_the_slide_and_the_field_to_change() {
    let rows = json!([{"label":"理由 1","detail":"説明 1"},{"label":"理由 2","detail":"説明 2 ".repeat(20)},{"label":"理由 3","detail":"説明 3"}]);
    let mut input = issue74_input(vec![issue89_rows_slide("r2", rows, &["E1"])]);
    input["authoring"]["body_font_min"] = json!(30);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], false, "{checked}");
    let diagnostics = checked["diagnostics"].as_array().expect("the layout check reports in diagnostics");
    assert_eq!(diagnostics.len(), 1, "{checked}");
    let entry = &diagnostics[0];
    assert_eq!((entry["code"].as_str(), entry["slide_id"].as_str(), entry["path"].as_str(), entry["preset"].as_str()), (Some("LAYOUT_TEXT_OVERFLOW"), Some("r2"), Some("/data/rows/1"), Some("list/icon-rows")), "{entry}");
    assert!(entry["measured_px"].as_u64().unwrap() > entry["available_px"].as_u64().unwrap(), "{entry}");
    let issues: Vec<_> = checked["issues"].as_array().unwrap().iter().map(|issue| issue.as_str().unwrap()).collect();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].starts_with("r2 / /data/rows/1: list/icon-rows text \"理由 2 説明 2"), "{issues:?}");
    assert!(issues[0].contains("authoring.body_font_min"), "the way out for text that the authoring settings raised: {issues:?}");
    assert!(!issues[0].contains("guided layout does not fit") && !issues[0].contains("guided-part") && !issues[0].contains("{\""), "no embedded JSON and no generated element ID: {issues:?}");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue89","input":input})).unwrap_err().to_string();
    assert!(created.contains("r2 / /data/rows/1: list/icon-rows text"), "{created}");

    // The part's own title is named too, and a lower floor lets the same text fit.
    let mut titled = input.clone();
    titled["authoring"]["body_font_min"] = json!(40);
    titled["slides"][0]["part"]["data"]["rows"][1]["detail"] = json!("説明");
    let paths: Vec<_> = issue74_diagnostics(&execute_request(json!({"op":"validate_guided_presentation","input":titled})).unwrap()).into_iter().map(|(_, _, path)| path).collect();
    assert!(paths.contains(&Some("/title".to_owned())), "{paths:?}");
    input["authoring"]["body_font_min"] = json!(16);
    let ready = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(ready["ready"], true, "{ready}");
    assert!(ready.get("diagnostics").is_none(), "{ready}");
}

#[test]
fn issue89_the_headline_overflow_is_named_by_its_field() {
    let mut input = issue74_input(vec![issue74_slide("r1", "終わり", issue74_part(&[]))]);
    let headline = "長い見出し".repeat(18);
    input["slides"][0]["headline"] = json!(headline);
    input["slides"][0]["support"][0]["clause"] = json!(headline);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], false, "{checked}");
    let entry = &checked["diagnostics"][0];
    assert_eq!((entry["code"].as_str(), entry["slide_id"].as_str(), entry["field"].as_str()), (Some("LAYOUT_TEXT_OVERFLOW"), Some("r1"), Some("headline")), "{entry}");
    assert!(entry.get("path").is_none() && entry.get("preset").is_none(), "{entry}");
    assert!(checked["issues"][0].as_str().unwrap().starts_with("r1 / headline: the headline does not fit on the finished slide"), "{checked}");
}

#[test]
fn issue89_the_texts_of_a_decision_slide_are_reported_with_the_slide() {
    let mut input = authoring_brief("consulting-decision");
    input["issues"] = json!((1..=3).map(|index| json!({"id":format!("Q{index}"),"question":if index == 1 { "Scope approval ".repeat(6) } else { "Scope".into() },"requested_decision":"Approve pilot","criterion":"Review evidence","owner":"Owner","due":"After approval","evidence_ids":["source-a"],"analysis_slide_ids":["evidence-slide"]})).collect::<Vec<_>>());
    let template = |id: &str, pattern: &str, headline: &str, form: &str| json!({"id":id,"section":"Decision","headline":headline,"sentence_form":form,"pattern_id":pattern,"question":"What should be approved?","parent_message":"governing","transition":"therefore","parallel_basis":"decision issue","support":[{"clause":headline,"body_paths":["/issues"],"evidence_ids":["source-a"]}],"numbers":[]});
    input["slides"] = json!([template("summary", "C02", "Approve the pilot.", "proposal"), input["slides"][0].clone(), template("closing", "C03", "Confirm the conditions.", "conditional")]);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], false, "{checked}");
    let found = issue74_diagnostics(&checked);
    assert!(!found.is_empty() && found.iter().all(|(code, slide, path)| code == "LAYOUT_TEXT_OVERFLOW" && ["summary", "closing"].contains(&slide.as_str()) && path.is_none()), "{found:?}");
    let issue = checked["issues"][0].as_str().unwrap();
    assert!(issue.starts_with("summary: decision slide text \"Q1: Scope approval") && issue.contains("authoring.body_font_min"), "{issue}");
}

#[test]
fn issue89_a_source_line_that_does_not_fit_names_the_evidence_it_lists() {
    // With the notes off, the references are nowhere else, so the line is not shortened: the author is told which evidence is the long one.
    let input = issue89_cited_input("none", false);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], false, "{checked}");
    let entry = &checked["diagnostics"][0];
    assert_eq!((entry["code"].as_str(), entry["slide_id"].as_str(), entry["field"].as_str()), (Some("LAYOUT_TEXT_OVERFLOW"), Some("r2"), Some("source")), "{entry}");
    assert_eq!(entry["evidence_ids"], json!(["E2", "E3", "E4", "E5", "E6"]), "{entry}");
    assert!(entry["measured_px"].as_u64().unwrap() > entry["available_px"].as_u64().unwrap(), "{entry}");
    let issue = checked["issues"][0].as_str().unwrap();
    assert!(issue.starts_with("r2 / source: the source line (evidence E2, E3, E4, E5, E6) does not fit on the finished slide") && issue.contains("short label"), "{issue}");
    assert_eq!(checked["diagnostics"].as_array().unwrap().len(), 1, "{checked}");
}

#[test]
fn issue93_a_long_source_line_falls_back_to_the_evidence_ids_and_the_notes_keep_the_references() {
    for notes in ["summary", "full"] {
        let input = issue89_cited_input(notes, false);
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
        assert_eq!(checked["ready"], true, "{notes}: {checked}");
        assert!(checked["issues"].as_array().unwrap().is_empty() && checked.get("diagnostics").is_none(), "{notes}: {checked}");
        let warnings = checked["warnings"].as_array().expect("the shortened line is reported");
        assert_eq!(warnings.len(), 1, "{checked}");
        assert_eq!((warnings[0]["code"].as_str(), warnings[0]["slide_id"].as_str(), warnings[0]["field"].as_str()), (Some("SOURCE_LINE_SHORTENED"), Some("r2"), Some("source")), "{}", warnings[0]);
        assert_eq!(warnings[0]["evidence_ids"], json!(["E2", "E3", "E4", "E5", "E6"]));
        assert!(warnings[0]["message"].as_str().unwrap().contains("short label"), "{}", warnings[0]);

        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue93","input":input})).unwrap();
        assert_eq!(source_text(&created, 0), "[E2] [E3] [E4] [E5] [E6] （詳細はノート）");
        assert_eq!(created["validation"]["warnings"], checked["warnings"]);
        let notes_text = created["document"]["deck"]["slides"][0]["notes"].as_str().unwrap();
        for (id, reference) in ISSUE89_REFERENCES { assert!(notes_text.contains(reference), "{notes}: the notes keep {id} whole"); }
        assert_nothing_overflows(&created, notes);
        let exported = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
        execute_request(json!({"op":"open_presentation","id":"issue93-reopened","base64":exported["base64"]})).unwrap();
    }
    let mut english = issue89_cited_input("summary", false);
    english["language"] = json!("en");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue93-en","input":english})).unwrap();
    assert_eq!(source_text(&created, 0), "[E2] [E3] [E4] [E5] [E6] (details in the notes)");
}

#[test]
fn issue93_an_evidence_label_is_what_the_source_line_shows() {
    let input = issue89_cited_input("summary", true);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], true, "{checked}");
    assert!(checked.get("warnings").is_none() && checked.get("diagnostics").is_none(), "a label that fits is not a problem: {checked}");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue93-label","input":input})).unwrap();
    assert_eq!(source_text(&created, 0), "[E2] 設計メモ 2; [E3] 設計メモ 3; [E4] 設計メモ 4; [E5] 設計メモ 5; [E6] 設計メモ 6");
    let notes_text = created["document"]["deck"]["slides"][0]["notes"].as_str().unwrap();
    for (_, reference) in ISSUE89_REFERENCES { assert!(notes_text.contains(reference), "the notes keep the reference, not the label"); }
    // The label also makes a line fit with the notes off, where the references have nowhere else to go and are not shortened.
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":issue89_cited_input("none", true)})).unwrap()["ready"], true);
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":issue89_cited_input("none", false)})).unwrap()["ready"], false);

    for (label, expected) in [(json!(""), "evidence label"), (json!("a\nb"), "evidence label must be one line"), (json!("あ".repeat(61)), "evidence label"), (json!("あ".repeat(60)), "")] {
        let mut changed = input.clone();
        changed["evidence"][1]["label"] = label.clone();
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":changed})).unwrap();
        if expected.is_empty() { assert_eq!(checked["ready"], true, "{checked}"); continue; }
        assert_eq!(checked["ready"], false, "{label}: {checked}");
        assert!(checked["issues"].as_array().unwrap().iter().any(|issue| issue.as_str().unwrap().starts_with(expected)), "{label}: {checked}");
    }
}

fn issue92_graph(sizes: [u32; 3]) -> Value {
    json!({"version":1,"title":"流れ",
        "nodes":[
            {"id":"n1","kind":"rounded_rectangle","label":"入力","detail":"合成の説明文。二行になるように少し長くする","font_size":20,"detail_font_size":15,"x":24,"y":96,"width":280,"height":150},
            {"id":"n2","kind":"rounded_rectangle","label":"変換","detail":"合成の説明文。二行になるように少し長くする","font_size":20,"detail_font_size":16,"x":436,"y":96,"width":280,"height":150},
            {"id":"n3","kind":"rounded_rectangle","label":"出力","detail":"合成の説明文。二行になるように少し長くする","font_size":20,"detail_font_size":16,"x":848,"y":96,"width":280,"height":150},
            {"id":"n4","kind":"rounded_rectangle","label":"検査","detail":"合成の説明文","font_size":20,"detail_font_size":16,"x":848,"y":346,"width":280,"height":150}],
        "edges":[
            {"id":"e1","label":"渡す","label_font_size":sizes[0],"source":"n1","source_port":"right","target":"n2","target_port":"left"},
            {"id":"e2","label":"渡す","label_font_size":sizes[1],"source":"n2","source_port":"right","target":"n3","target_port":"left"},
            {"id":"e3","label":"確認","label_font_size":sizes[2],"source":"n4","source_port":"top","target":"n3","target_port":"bottom"}]})
}

fn issue92_input(graph: Value) -> Value {
    let mut input = issue75_input();
    input["slides"] = json!([{"id":"g1","section":"再現","headline":"処理の流れ","question":"どう流れるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"処理の順","transition":"終わり",
        "support":[{"clause":"処理の流れ","body_paths":["/data/graph/nodes/0/label"],"evidence_ids":["E1"]}],
        "part":{"version":1,"preset":"diagram/custom","title":"流れ","data":{"kind":"diagram","graph":graph}}}]);
    input
}

fn element_id_ending(value: &Value, suffix: &str) -> Option<String> {
    if value["id"].as_str().is_some_and(|id| id.ends_with(suffix)) { return value["id"].as_str().map(str::to_owned); }
    ["slides", "elements", "children"].iter().filter_map(|key| value[key].as_array()).flatten().find_map(|child| element_id_ending(child, suffix))
}

/// The font size that the advice of a SMALL_TEXT finding asks for: the number after "to about".
fn advised_size(message: &str) -> u32 {
    message.split("to about ").nth(1).unwrap().split(|character: char| !character.is_ascii_digit()).next().unwrap().parse().unwrap()
}

/// What the advice says about the frame that the asked-for size needs, from "That size needs {field} of at least N (it is M).": `(N, M)`.
fn frame_needed(message: &str, field: &str) -> Option<(u32, u32)> {
    let rest = message.split(&format!("That size needs {field} of at least ")).nth(1)?;
    let (needed, rest) = rest.split_once(" (it is ")?;
    Some((needed.parse().unwrap(), rest.split(')').next().unwrap().parse().unwrap()))
}

#[test]
fn issue91_a_diagram_outside_the_canvas_is_reported_with_the_node_or_group_that_is_out() {
    let validate = |input: &Value| execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    let mut graph = issue92_graph([18, 18, 18]);
    assert_eq!(validate(&issue92_input(graph.clone()))["ready"], true);
    graph["nodes"][2]["y"] = json!(24);
    let checked = validate(&issue92_input(graph.clone()));
    assert_eq!(checked["ready"], false, "{checked}");
    let entry = &checked["diagnostics"][0];
    assert_eq!((entry["code"].as_str(), entry["slide_id"].as_str(), entry["path"].as_str(), entry["preset"].as_str()), (Some("PART_INVALID"), Some("g1"), Some("/data/graph/nodes/2"), Some("diagram/custom")), "{entry}");
    let message = entry["message"].as_str().unwrap();
    assert!(message.contains("graph node 'n3' does not fit the 1152x512 canvas") && message.contains("y 24 is above the content top 88") && message.contains("title band"), "{message}");
    assert!(checked["issues"][0].as_str().unwrap().starts_with("g1 / /data/graph/nodes/2: graph node 'n3'"), "{checked}");

    graph["nodes"][2]["y"] = json!(96);
    graph["groups"] = json!([{"id":"zone","label":"Zone","x":0,"y":10,"width":300,"height":200}]);
    let group = validate(&issue92_input(graph.clone()));
    assert_eq!(group["diagnostics"][0]["path"], "/data/graph/groups/0", "{group}");

    // A diagram that is wrong in another way has no position to give.
    graph["groups"] = json!([]);
    graph["nodes"][0]["id"] = json!("n 1");
    let other = validate(&issue92_input(graph));
    assert_eq!(other["diagnostics"][0]["code"], "PART_INVALID", "{other}");
    assert!(other["diagnostics"][0].get("path").is_none(), "{other}");
}

#[test]
fn issue92_edge_labels_below_the_floor_are_reported_with_their_size_by_validate_create_and_preflight() {
    let input = issue92_input(issue92_graph([16, 17, 18]));
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], true, "a warning does not stop creation: {checked}");
    assert!(checked["issues"].as_array().unwrap().is_empty() && checked.get("diagnostics").is_none(), "{checked}");
    let warnings = checked["warnings"].as_array().expect("the labels below the floor are reported");
    let shown: Vec<_> = warnings.iter().map(|warning| (warning["code"].as_str().unwrap(), warning["slide_id"].as_str().unwrap(), warning["path"].as_str().unwrap())).collect();
    assert_eq!(shown, [("SMALL_TEXT", "g1", "/data/graph/edges/0/label_font_size"), ("SMALL_TEXT", "g1", "/data/graph/edges/1/label_font_size")], "label_font_size 18 meets the floor: {checked}");
    let recommended = |message: &str| message.split("to about ").nth(1).unwrap().split(|character: char| !character.is_ascii_digit()).next().unwrap().parse::<u32>().unwrap();
    for (warning, edge, size) in [(&warnings[0], "e1", 16), (&warnings[1], "e2", 17)] {
        let message = warning["message"].as_str().unwrap();
        assert!(message.starts_with(&format!("Edge '{edge}' of diagram 'guided-part-1': its label is drawn at ")) && message.contains("below the requested 16px floor") && message.contains(&format!("label_font_size {size}")), "{message}");
        assert!(recommended(message) >= 17 && recommended(message) <= 20, "{message}");
        assert_eq!(warning["preset"], "diagram/custom");
    }

    // Creation carries the same warnings, and preflight says the same about the finished slide, with the size to ask for.
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue92","input":input})).unwrap();
    assert_eq!(created["validation"]["warnings"], checked["warnings"]);
    let document = &created["document"];
    let label = |edge: &str| element_id_ending(&document["deck"], &format!("-et-{edge}")).unwrap();
    for (index, (edge, size)) in [("e1", 16), ("e2", 17)].into_iter().enumerate() {
        let findings = small_text_findings(document, json!({"page_indices":[0]}), "g1", &label(edge));
        assert_eq!(findings.len(), 1, "{edge}: {findings:?}");
        assert_eq!(findings[0]["severity"], "warning");
        let message = findings[0]["message"].as_str().unwrap();
        assert!(message.starts_with(&format!("Edge '{edge}' of diagram 'guided-part-1': its label is drawn at ")) && message.contains(&format!("label_font_size {size}")), "{message}");
        let advice = findings[0]["suggestions"][0].as_str().unwrap();
        assert_eq!(recommended(advice), recommended(warnings[index]["message"].as_str().unwrap()), "validate and preflight ask for the same size");
    }
    assert!(small_text_findings(document, json!({"page_indices":[0]}), "g1", &label("e3")).is_empty(), "an 18px label meets the floor");

    // Asking for the size that was named clears the warning.
    let (first, second) = (recommended(warnings[0]["message"].as_str().unwrap()), recommended(warnings[1]["message"].as_str().unwrap()));
    let fixed = issue92_input(issue92_graph([first, second, 18]));
    let rechecked = execute_request(json!({"op":"validate_guided_presentation","input":fixed})).unwrap();
    assert_eq!(rechecked["ready"], true, "{rechecked}");
    assert!(rechecked.get("warnings").is_none(), "{rechecked}");
    let recreated = execute_request(json!({"op":"create_guided_presentation","id":"issue92-fixed","input":fixed})).unwrap();
    for edge in ["e1", "e2"] {
        let id = element_id_ending(&recreated["document"]["deck"], &format!("-et-{edge}")).unwrap();
        assert!(small_text_findings(&recreated["document"], json!({"page_indices":[0]}), "g1", &id).is_empty(), "{edge}");
    }

    // A floor that nothing but a bigger label can meet is also reported for labels left at their default, and the generic message has a value.
    let mut defaulted = issue92_graph([16, 17, 18]);
    for edge in defaulted["edges"].as_array_mut().unwrap() { edge.as_object_mut().unwrap().remove("label_font_size"); }
    let by_default = execute_request(json!({"op":"validate_guided_presentation","input":issue92_input(defaulted)})).unwrap();
    assert_eq!(by_default["warnings"].as_array().unwrap().len(), 3, "{by_default}");
    assert!(by_default["warnings"][0]["message"].as_str().unwrap().contains("label_font_size 16 by default"), "{by_default}");
}

#[test]
fn issue92_group_headings_are_reported_like_edge_labels() {
    let graph = |header: Option<u32>| {
        let mut group = json!({"id":"zone","label":"境界","x":24,"y":24,"width":1104,"height":440,"padding":16,"header_height":40});
        if let Some(size) = header { group["header_font_size"] = json!(size); }
        json!({"version":1,"title":"流れ","show_title":false,"groups":[group],
            "nodes":[{"id":"a","label":"入力","x":64,"y":100,"width":240,"height":120,"group":"zone"},{"id":"b","label":"出力","x":760,"y":100,"width":240,"height":120,"group":"zone"}],
            "edges":[{"id":"next","source":"a","target":"b"}]})
    };
    // The heading is drawn at 0.92 of its size, as the rest of the diagram is in this body frame (since issue 143 the size written on its
    // run follows the fit, like an edge label). At the default 18px it is drawn at 16.6px and meets the 16px floor; 14px does not.
    for header in [None, Some(18)] {
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":issue92_input(graph(header))})).unwrap();
        assert_eq!(checked["ready"], true, "{header:?}: {checked}");
        assert!(checked.get("warnings").is_none(), "{header:?}: {checked}");
    }
    let input = issue92_input(graph(Some(14)));
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], true, "a warning does not stop creation: {checked}");
    let warnings = checked["warnings"].as_array().expect("the heading below the floor is reported");
    assert_eq!(warnings.len(), 1, "{checked}");
    assert_eq!((warnings[0]["code"].as_str(), warnings[0]["path"].as_str(), warnings[0]["slide_id"].as_str()), (Some("SMALL_TEXT"), Some("/data/graph/groups/0/header_font_size"), Some("g1")), "{}", warnings[0]);
    let message = warnings[0]["message"].as_str().unwrap();
    assert!(message.starts_with("Group 'zone' of diagram 'guided-part-1': its heading is drawn at 12.9px, below the requested 16px floor (header_font_size 14, "), "{message}");
    assert!(message.contains("to about 18"), "the size to ask for: {message}");
    assert!(frame_needed(message, "header_height").is_none(), "a band of 40px holds an 18px heading, so the advice leaves it out: {message}");

    // Preflight says the same about the finished slide.
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue92-heading","input":input})).unwrap();
    assert_eq!(created["validation"]["warnings"], checked["warnings"]);
    let heading = element_id_ending(&created["document"]["deck"], "-g-zone").unwrap();
    let findings = small_text_findings(&created["document"], json!({"page_indices":[0]}), "g1", &heading);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert!(findings[0]["message"].as_str().unwrap().starts_with("Group 'zone' of diagram 'guided-part-1': its heading is drawn at 12.9px"), "{}", findings[0]);
    assert!(findings[0]["suggestions"][0].as_str().unwrap().contains("Set header_font_size on group 'zone' to about 18"), "{}", findings[0]);
}

#[test]
fn issue92_the_advice_for_a_heading_or_a_badge_names_the_frame_that_its_size_needs() {
    let validate = |input: &Value| execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();

    // A heading sits in the header band of its group, and `validate` rejects a font that the band cannot hold.
    let heading = |size: u32, band: u32| {
        let graph = json!({"version":1,"title":"流れ","show_title":false,
            "groups":[{"id":"zone","label":"境界","x":24,"y":24,"width":1104,"height":440,"padding":16,"header_height":band,"header_font_size":size}],
            "nodes":[{"id":"a","label":"入力","x":64,"y":100,"width":240,"height":120,"group":"zone"},{"id":"b","label":"出力","x":760,"y":100,"width":240,"height":120,"group":"zone"}],
            "edges":[{"id":"next","source":"a","target":"b"}]});
        issue92_input(graph)
    };
    let checked = validate(&heading(14, 30));
    assert_eq!(checked["ready"], true, "{checked}");
    assert_eq!(checked["warnings"].as_array().unwrap().len(), 1, "{checked}");
    let message = checked["warnings"][0]["message"].as_str().unwrap();
    let size = advised_size(message);
    let band = (f64::from(size) * 1.25 + 12.0).ceil() as u32;
    assert!(band > 30, "the test needs a band that the asked-for size outgrows: {message}");
    assert_eq!(frame_needed(message, "header_height"), Some((band, 30)), "{message}");

    let alone = validate(&heading(size, 30));
    assert_eq!(alone["ready"], false, "the size alone is rejected, which is why the advice names the band: {alone}");
    assert_eq!(alone["diagnostics"][0]["code"], "PART_INVALID", "{alone}");
    assert!(alone["diagnostics"][0]["message"].as_str().unwrap().contains("padding/header"), "{alone}");
    let both = validate(&heading(size, band));
    assert_eq!(both["ready"], true, "{both}");
    assert!(both.get("warnings").is_none(), "the size and the band that the advice names leave nothing below the floor: {both}");

    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue92-band","input":heading(14, 30)})).unwrap();
    let id = element_id_ending(&created["document"]["deck"], "-g-zone").unwrap();
    let findings = small_text_findings(&created["document"], json!({"page_indices":[0]}), "g1", &id);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert!(findings[0]["suggestions"][0].as_str().unwrap().contains(&format!("That size needs header_height of at least {band} (it is 30).")), "{}", findings[0]);

    // A badge is a disc with the number in it. `validate` holds the font to the size of the badge, and the layout check of the finished slide asks
    // for more, because the number has the square inside the circle, so the advice names what both accept.
    let badge = |size: u32, font: Option<u32>| {
        let mut graph = issue92_graph([18, 18, 18]);
        graph["edges"][0]["badge"] = json!({"number":12,"position":0.5,"size":size});
        if let Some(font) = font { graph["edges"][0]["badge"]["font_size"] = json!(font); }
        let mut input = issue92_input(graph);
        input["slides"][0]["numbers"] = json!([
            {"path":"/data/graph/edges/0/badge/number","value":12,"evidence_id":"E1"},
            {"path":"/data/graph/edges/0/badge/position","value":0.5,"evidence_id":"E1"},
            {"path":"/data/graph/edges/0/badge/size","value":size,"evidence_id":"E1"}]);
        input
    };
    let checked = validate(&badge(30, None));
    assert_eq!(checked["ready"], true, "{checked}");
    assert_eq!(checked["warnings"].as_array().unwrap().len(), 1, "{checked}");
    assert_eq!(checked["warnings"][0]["path"], "/data/graph/edges/0/badge/font_size", "{checked}");
    let message = checked["warnings"][0]["message"].as_str().unwrap();
    assert!(message.starts_with("Edge 'e1' of diagram 'guided-part-1': the number in its badge is drawn at "), "{message}");
    let size = advised_size(message);
    let (disc, held) = frame_needed(message, "badge.size").unwrap_or_else(|| panic!("{message}"));
    assert_eq!(held, 30, "{message}");
    assert!(f64::from(disc) >= (2.0 * f64::from(size) * 0.65 * std::f64::consts::SQRT_2).ceil() && disc <= 64, "two digits in the square inside the circle: {message}");

    let alone = validate(&badge(30, Some(size)));
    assert_eq!(alone["ready"], false, "the size alone is rejected, which is why the advice names the badge size: {alone}");
    assert!(alone["diagnostics"][0]["message"].as_str().unwrap().contains("badge"), "{alone}");
    let both = validate(&badge(disc, Some(size)));
    assert_eq!(both["ready"], true, "{both}");
    assert!(both.get("warnings").is_none(), "the size and the badge size that the advice names leave nothing below the floor: {both}");
}

#[test]
fn issue92_warnings_beyond_the_listed_maximum_are_counted_not_dropped() {
    // Three labels and three badges below the floor on each of 34 slides: 204 warnings, of which 200 are listed.
    let base = issue92_input(issue92_graph([16, 16, 16]));
    let slides: Vec<Value> = (1..=34).map(|index| {
        let mut slide = base["slides"][0].clone();
        let mut numbers = Vec::new();
        for edge in 0..3 {
            slide["part"]["data"]["graph"]["edges"][edge]["badge"] = json!({"number":1,"position":0.25,"size":24});
            for (field, value) in [("number", json!(1)), ("position", json!(0.25)), ("size", json!(24))] {
                numbers.push(json!({"path":format!("/data/graph/edges/{edge}/badge/{field}"),"value":value,"evidence_id":"E1"}));
            }
        }
        slide["numbers"] = json!(numbers);
        slide["id"] = json!(format!("g{index}"));
        slide["headline"] = json!(format!("処理の流れ {index}"));
        slide["support"][0]["clause"] = slide["headline"].clone();
        slide
    }).collect();
    let mut input = base;
    input["slides"] = json!(slides);
    input["authoring"]["slide_limit"] = json!(64);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], true, "{}", checked["issues"]);
    let warnings = checked["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 200);
    assert_eq!(checked["warnings_omitted"], 4, "34 slides of 6 warnings leave 4 past the 200 that are listed");
    assert_eq!(warnings[199]["slide_id"], "g34", "the warnings are listed in slide order, so the last slide is the one that is cut");
    assert!(warnings.iter().all(|warning| warning["code"] == "SMALL_TEXT"));

    // Nothing is left out of a review that lists every warning.
    let few = execute_request(json!({"op":"validate_guided_presentation","input":issue92_input(issue92_graph([16, 17, 18]))})).unwrap();
    assert_eq!(few["warnings"].as_array().unwrap().len(), 2);
    assert!(few.get("warnings_omitted").is_none(), "{few}");
}

fn issue90_slide(id: &str, from_label: &str, to_label: &str, transition: &str) -> Value {
    let mut slide = issue74_slide(id, transition, json!({"version":1,"preset":"before-after/shift","title":"対応","data":{"kind":"shift_rows","from_label":from_label,"to_label":to_label,
        "rows":[{"from":"旧 1","to":"新 1","detail":"説明"},{"from":"旧 2","to":"新 2","detail":"説明"}]}}));
    slide["support"][0]["body_paths"] = json!(["/data/rows/0/to"]);
    slide
}

#[test]
fn issue90_shift_column_headings_follow_the_text_size_that_authoring_sets() {
    let slides = ["Vendor（ABC）", "Source（XYZ）", "旧方式（第一版）"].iter().enumerate()
        .map(|(index, label)| issue90_slide(&format!("r{}", index + 1), label, "B", if index == 2 { "終わり" } else { "次へ" })).collect::<Vec<_>>();
    for floor in [None, Some(20), Some(24), Some(30)] {
        let mut input = issue74_input(slides.clone());
        if let Some(floor) = floor { input["authoring"]["body_font_min"] = json!(floor); }
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue90","input":input})).unwrap_or_else(|error| panic!("{floor:?}: {error}"));
        assert_eq!(created["validation"]["ready"], true, "{floor:?}");
        assert_nothing_overflows(&created, &format!("{floor:?}"));
    }

    // A column heading that wraps gets a taller pill, and a label as long as the schema allows still fits.
    let long = "あ".repeat(24);
    let input = issue74_input(vec![issue90_slide("r1", &long, &long, "終わり")]);
    let height_at = |floor: u32| -> f64 {
        let mut input = input.clone();
        input["authoring"]["body_font_min"] = json!(floor);
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue90-long","input":input})).unwrap_or_else(|error| panic!("{floor}: {error}"));
        assert_nothing_overflows(&created, &format!("{floor}"));
        find_text(&created["document"]["deck"]["slides"][0], &long).unwrap()["height"].as_f64().unwrap()
    };
    let (small, large) = (height_at(16), height_at(30));
    assert!(large > small * 1.5, "the pill grows with the raised text: {small} -> {large}");

    // A heading of two lines is two paragraphs: the pill holds both and the gap that authoring puts between them.
    for floor in [16, 24, 30] {
        let mut input = issue74_input(vec![issue90_slide("r1", "旧方式\n第一版", "新方式\n第二版", "終わり")]);
        input["authoring"]["body_font_min"] = json!(floor);
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue90-lines","input":input})).unwrap_or_else(|error| panic!("{floor}: {error}"));
        assert_nothing_overflows(&created, &format!("two lines at {floor}"));
    }
}

#[test]
fn issue90_a_part_that_guided_creation_does_not_raise_keeps_its_heading_pill() {
    let mut input = issue74_input(vec![issue90_slide("r1", "Vendor（ABC）", "B", "終わり")]);
    input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"summary"});
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue90-legacy","input":input})).unwrap();
    assert_eq!(created["validation"]["ready"], true);
    let heading = find_text(&created["document"]["deck"]["slides"][0], "Vendor（ABC）").unwrap();
    assert!(heading["height"].as_f64().unwrap() < 28.0 + 0.001 && heading["height"].as_f64().unwrap() > 20.0, "the legacy pill is 28px in the part, scaled with it: {heading}");
    let direct = execute_request(json!({"op":"create_part","id":"direct","spec":input["slides"][0]["part"]})).unwrap();
    assert_eq!(find_text(&direct, "Vendor（ABC）").unwrap()["height"], 28.0, "{direct}");
}

#[test]
fn issue80_guided_parts_record_the_pictures_their_definition_declares_decorative() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><rect width="32" height="16" fill="#008080"/></svg>"##;
    let asset = execute_request(json!({"op":"create_asset","id":"icon","base64":STANDARD.encode(svg),"mime_type":"image/svg+xml","alt":"Synthetic icon","size":48})).unwrap();
    let icon = |decorative: bool| { let mut icon = json!({"base64":asset["base64"],"mime_type":asset["mime_type"],"alt":""}); if decorative { icon["decorative"] = json!(true); } icon };
    let mut slide = issue74_slide("rows", "終わり", json!({"version":1,"preset":"list/icon-rows","title":"Rows","data":{"kind":"icon_rows","rows":[
        {"label":"First","detail":"Decorative icon","icon":icon(true)},{"label":"Second","detail":"Described later","icon":icon(false)}]}}));
    slide["support"][0]["body_paths"] = json!(["/data/rows/0/label"]);
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue80-guided","input":issue74_input(vec![slide])})).unwrap();
    let document = &created["document"];
    let mut pictures = Vec::new();
    collect_pictures(&document["deck"]["slides"][0]["elements"], &mut pictures);
    assert_eq!(pictures.len(), 2);
    let entries = &document["deck"]["slides"][0]["review"]["accessibility"];
    assert_eq!(entries[&pictures[0]]["decorative"], true, "{entries}");
    assert!(entries.get(&pictures[1]).is_none(), "an icon that does not declare it is not decorative: {entries}");
    let report = execute_request(json!({"op":"check_accessibility","document":document})).unwrap();
    let missing: Vec<_> = report["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "image_alt_missing").map(|issue| issue["element_id"].as_str().unwrap().to_owned()).collect();
    assert_eq!(missing, [pictures[1].clone()], "{report}");
}

fn collect_pictures(value: &Value, output: &mut Vec<String>) {
    match value {
        Value::Array(values) => for value in values { collect_pictures(value, output); },
        Value::Object(object) => {
            if object.get("type").is_some_and(|kind| kind == "picture") { output.push(object["id"].as_str().unwrap().to_owned()); }
            for child in object.values() { collect_pictures(child, output); }
        }
        _ => {}
    }
}

#[test]
fn guided_record_is_inspected_and_removed_by_explicit_clean_copy() {
    for mode in ["summary","none"] {
        let mut input=brief("status-report");
        input["authoring"]=json!({"ledger_notes":mode});
        input["evidence"][0]["statement"]=json!("The fixture values are 12 and 24. Contact synthetic.reviewer@example.com.");
        let created=execute_request(json!({"op":"create_guided_presentation","id":"record-inspection","input":input})).unwrap();
        let document=&created["document"];
        assert!(!document["deck"]["slides"][0]["notes"].as_str().unwrap().contains("@example.com"));
        let found=|inspection:&serde_json::Value,scope:&str|inspection["candidates"].as_array().unwrap().iter().any(|candidate|candidate["rule"]=="email_candidate" && candidate["surface"]=="guided_record" && candidate["scope"]==scope);
        let inspection=execute_request(json!({"op":"inspect_document","document":document})).unwrap();
        assert!(found(&inspection,"current_deck"),"{inspection}");
        assert!(!inspection.to_string().contains("synthetic.reviewer"));
        let exported=execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        let reopened=execute_request(json!({"op":"open_presentation","id":"record-inspection-native","base64":exported["base64"]})).unwrap();
        let native=execute_request(json!({"op":"inspect_document","document":reopened["document"]})).unwrap();
        assert!(found(&native,"current_deck") && found(&native,"embedded_origin"),"{native}");
        for category in ["definition","notes"] {
            let clean=execute_request(json!({"op":"export_clean_copy","document":document,"options":{"new_document_id":"record-clean","categories":[category],"confirmed":true}})).unwrap();
            assert!(clean["document"].get("guided_record").is_none(),"{category}");
            let opened=execute_request(json!({"op":"open_presentation","id":"record-clean-reopened","base64":clean["base64"]})).unwrap();
            assert!(opened["document"].get("guided_record").is_none(),"{category}");
            let rescanned=execute_request(json!({"op":"inspect_document","document":opened["document"]})).unwrap();
            assert!(!found(&rescanned,"current_deck") && !found(&rescanned,"embedded_origin"),"{category}: {rescanned}");
        }
        let kept=execute_request(json!({"op":"export_clean_copy","document":document,"options":{"new_document_id":"record-kept","categories":["comments"],"confirmed":true}})).unwrap();
        assert_eq!(kept["document"]["guided_record"],document["guided_record"]);
    }
}

#[test]
fn guided_record_rejects_xml_escaping_beyond_provenance_limit_at_creation() {
    let mut input=authoring_brief("status-report");
    let id="'".repeat(40);
    input["evidence"]=json!([{"id":id,"kind":"source","reference":"Synthetic escaping fixture","statement":"Synthetic fixture for XML escaping only."}]);
    let template=input["slides"][0].clone();
    input["slides"]=json!((0..96).map(|index| {
        let mut slide=template.clone();
        slide["id"]=json!(format!("slide-{index}"));
        slide["question"]=json!("'".repeat(240));
        slide["transition"]=json!("'".repeat(80));
        slide["parallel_basis"]=json!("'".repeat(80));
        slide["support"]=json!(["Review","the","evidence","before","proceeding."].iter().map(|clause|json!({"clause":clause,"body_paths":["/data/items"],"evidence_ids":vec![id.clone();16]})).collect::<Vec<_>>());
        slide
    }).collect::<Vec<_>>());
    input["authoring"]=json!({"slide_limit":96,"ledger_notes":"summary"});
    assert!(serde_json::to_vec(&input).unwrap().len()<aislide_core::guided::MAX_RECORD_BYTES);
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],false);
    assert!(checked["issues"].to_string().contains("provenance XML"),"{checked}");
    assert!(execute_request(json!({"op":"create_guided_presentation","id":"escaping-record","input":input})).is_err());
    input["authoring"]["ledger_notes"]=json!("full");
    let created=execute_request(json!({"op":"create_guided_presentation","id":"escaping-full","input":input})).unwrap();
    assert!(execute_request(json!({"op":"export_presentation","document":created["document"]})).is_ok());
}

#[test]
fn guided_record_edits_are_structural_and_do_not_rerun_creation_checks() {
    use aislide_core::document::{self,Document,Transaction};
    let mut input=authoring_brief("status-report");input["authoring"]=json!({"ledger_notes":"summary"});
    let created=execute_request(json!({"op":"create_guided_presentation","id":"record-structure","input":input})).unwrap();
    let original:Document=serde_json::from_value(created["document"].clone()).unwrap();
    let changed=document::transact(&original,Transaction{expected_revision:original.revision,expected_hash:original.hash.clone(),operations:serde_json::from_value(json!([
        {"op":"replace","path":"/guided_record/input/slides/0/support","value":[]},
    ])).unwrap()}).unwrap().document;
    let exported=execute_request(json!({"op":"export_presentation","document":changed})).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"record-structure-reopened","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["guided_record"]["input"]["slides"][0]["support"],json!([]));
    let checkpoint=document::export(&changed).unwrap();
    assert_eq!(document::open(checkpoint["base64"].as_str().unwrap(),serde_json::from_value(checkpoint["checkpoint"].clone()).unwrap()).unwrap().hash,changed.hash);
}

#[test]
fn guided_record_rejects_values_the_pptx_reader_cannot_reopen() {
    use aislide_core::document::{self,Document,Transaction};
    for mode in ["summary","none"] {
        let mut input=authoring_brief("status-report");input["authoring"]=json!({"ledger_notes":mode});
        input["slides"][0]["support"][0]["clause"]=json!("Review the evidence before proceeding.\u{b}");
        let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
        assert_eq!(checked["ready"],false,"{checked}");
        let error=execute_request(json!({"op":"create_guided_presentation","id":"record-control","input":input})).unwrap_err().to_string();
        assert!(error.contains("guided creation record") && error.contains("XML 1.0"),"{error}");
    }
    let mut input=authoring_brief("status-report");input["authoring"]=json!({"ledger_notes":"summary"});
    let created=execute_request(json!({"op":"create_guided_presentation","id":"record-storable","input":input})).unwrap();
    let original:Document=serde_json::from_value(created["document"].clone()).unwrap();
    let nested=|levels:usize|(0..levels).fold(json!("leaf"),|value,_|json!([value]));
    let number=|value:Value|json!({"op":"add","path":"/guided_record/input/slides/0/numbers/-","value":{"path":"/data/items/0","value":value,"evidence_id":"source-a"}});
    let edit=|operation:Value|document::transact(&original,Transaction{expected_revision:original.revision,expected_hash:original.hash.clone(),operations:serde_json::from_value(json!([operation])).unwrap()});
    for operation in [
        json!({"op":"replace","path":"/guided_record/input/title","value":"Before\u{0}After"}),
        json!({"op":"replace","path":"/guided_record/input/audience","value":"Before\u{fffe}After"}),
        number(json!({"bad\u{1}key":1})),
        number(nested(24)),
    ] {
        let error=edit(operation.clone()).err().unwrap_or_else(||panic!("{operation}")).to_string();
        assert!(error.contains("guided creation record"),"{operation}: {error}");
    }
    let deepest=edit(number(nested(23))).unwrap().document;
    let exported=execute_request(json!({"op":"export_presentation","document":deepest})).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"record-deepest","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["guided_record"],serde_json::to_value(&deepest.guided_record).unwrap());
}

#[test]
fn guided_record_preserves_carriage_returns_and_attribute_whitespace_exactly() {
    use aislide_core::document::{self,Document,Transaction};
    let mut input=authoring_brief("status-report");input["authoring"]=json!({"ledger_notes":"summary"});
    input["audience"]=json!("Before\rAfter");
    input["evidence"][0]["statement"]=json!("Line one\r\nLine two\n\rLine three\r");
    let created=execute_request(json!({"op":"create_guided_presentation","id":"record-newlines","input":input})).unwrap();
    assert_eq!(created["document"]["guided_record"]["input"]["audience"],"Before\rAfter");
    let original:Document=serde_json::from_value(created["document"].clone()).unwrap();
    let changed=document::transact(&original,Transaction{expected_revision:original.revision,expected_hash:original.hash.clone(),operations:serde_json::from_value(json!([
        {"op":"add","path":"/guided_record/input/slides/0/numbers/-","value":{"path":"/data/items/0","value":{"tab\tline\nreturn\r end":"value\r\n\t kept"},"evidence_id":"source-a"}},
    ])).unwrap()}).unwrap().document;
    let record=serde_json::to_value(&changed.guided_record).unwrap();
    let exported=execute_request(json!({"op":"export_presentation","document":changed})).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"record-newlines-reopened","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["guided_record"],record);
    let checkpoint=document::export(&changed).unwrap();
    let restored=document::open(checkpoint["base64"].as_str().unwrap(),serde_json::from_value(checkpoint["checkpoint"].clone()).unwrap()).unwrap();
    assert_eq!(restored.hash,changed.hash);
    let native=execute_request(json!({"op":"open_presentation","id":"record-newlines-checkpoint","base64":checkpoint["base64"]})).unwrap();
    assert_eq!(native["document"]["guided_record"],record);
}

#[test]
fn guided_record_removed_from_native_document_stays_removed_in_project_export() {
    use aislide_core::document::{self,Document,Transaction};
    let mut input=authoring_brief("status-report");input["authoring"]=json!({"ledger_notes":"none"});
    let created=execute_request(json!({"op":"create_guided_presentation","id":"record-removal","input":input})).unwrap();
    let exported=execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let opened=execute_request(json!({"op":"open_presentation","id":"record-removal-native","base64":exported["base64"]})).unwrap();
    let native:Document=serde_json::from_value(opened["document"].clone()).unwrap();
    assert!(native.guided_record.is_some() && native.origin.is_some());
    let removed=document::transact(&native,Transaction{expected_revision:native.revision,expected_hash:native.hash.clone(),operations:serde_json::from_value(json!([{"op":"remove","path":"/guided_record"}])).unwrap()}).unwrap().document;
    let presentation=document::export_presentation(&removed).unwrap();
    let project=document::export(&removed).unwrap();
    for (label,base64) in [("presentation",&presentation["base64"]),("project",&project["base64"])] {
        let reopened=execute_request(json!({"op":"open_presentation","id":"record-removal-reopened","base64":base64})).unwrap();
        assert!(reopened["document"].get("guided_record").is_none(),"{label}");
    }
    let restored=document::open(project["base64"].as_str().unwrap(),serde_json::from_value(project["checkpoint"].clone()).unwrap()).unwrap();
    assert_eq!(restored.hash,removed.hash);
    assert!(restored.guided_record.is_none());
    let unchanged=document::export(&native).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"record-removal-unchanged","base64":unchanged["base64"]})).unwrap();
    assert_eq!(reopened["document"]["guided_record"],opened["document"]["guided_record"]);
}

fn plain_pptx()->Vec<u8> {
    aislide_core::pptx::export_pptx(&serde_json::from_value(json!({"version":1,"title":"Synthetic custom XML fixture","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Synthetic","background":"FFFFFF","notes":"","elements":[
        {"type":"text","id":"title","x":40,"y":40,"width":1000,"height":80,"text":"Synthetic fixture","font_size":20,"color":"333333","bold":false},
    ]}]})).unwrap()).unwrap()
}

fn with_custom_xml(bytes:Vec<u8>,path:&str,xml:Vec<u8>)->Vec<u8> {
    use aislide_core::package::Package;
    let mut parts=Package::open(bytes).unwrap().parts().clone();
    let relations="ppt/_rels/presentation.xml.rels";
    let text=String::from_utf8(parts[relations].clone()).unwrap().replace("</Relationships>",&format!("<Relationship Id=\"rIdSyntheticCustom\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml\" Target=\"/{path}\"/></Relationships>"));
    parts.insert(relations.into(),text.into_bytes());
    let types=String::from_utf8(parts["[Content_Types].xml"].clone()).unwrap().replace("</Types>",&format!("<Override PartName=\"/{path}\" ContentType=\"application/xml\"/></Types>"));
    parts.insert("[Content_Types].xml".into(),types.into_bytes());
    parts.insert(path.into(),xml);
    Package::from_parts(parts).unwrap().save().unwrap()
}

#[test]
fn unrelated_custom_xml_stays_opaque_for_project_export_and_native_open() {
    use aislide_core::{document::{self,Document},package::Package};
    use base64::{Engine,engine::general_purpose::STANDARD};
    let plain=plain_pptx();
    let vendor=format!("<v:data xmlns:v=\"urn:synthetic:vendor\">{}</v:data>","x".repeat(2*1024*1024+64)).into_bytes();
    let bytes=with_custom_xml(plain,"customXml/vendor1.xml",vendor.clone());
    let imported:Document=serde_json::from_value(document::open_presentation("vendor-plain".into(),bytes).unwrap()["document"].clone()).unwrap();
    assert!(imported.guided_record.is_none());
    let project=document::export(&imported).unwrap();
    let restored=document::open(project["base64"].as_str().unwrap(),serde_json::from_value(project["checkpoint"].clone()).unwrap()).unwrap();
    assert_eq!(restored.hash,imported.hash);
    assert_eq!(Package::open(STANDARD.decode(project["base64"].as_str().unwrap()).unwrap()).unwrap().part("customXml/vendor1.xml").unwrap(),vendor.as_slice());

    let mut input=authoring_brief("status-report");input["authoring"]=json!({"ledger_notes":"none"});
    let created=execute_request(json!({"op":"create_guided_presentation","id":"vendor-record","input":input})).unwrap();
    let exported=STANDARD.decode(execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap()["base64"].as_str().unwrap()).unwrap();
    let opened=document::open_presentation("vendor-native".into(),with_custom_xml(exported,"customXml/vendor1.xml",vendor.clone())).unwrap();
    assert_eq!(opened["document"]["guided_record"],created["document"]["guided_record"]);
    let native:Document=serde_json::from_value(opened["document"].clone()).unwrap();
    let project=document::export(&native).unwrap();
    assert_eq!(document::open(project["base64"].as_str().unwrap(),serde_json::from_value(project["checkpoint"].clone()).unwrap()).unwrap().hash,native.hash);
    assert_eq!(Package::open(STANDARD.decode(project["base64"].as_str().unwrap()).unwrap()).unwrap().part("customXml/vendor1.xml").unwrap(),vendor.as_slice());
}

#[test]
fn invalid_aislide_owned_custom_xml_is_still_rejected() {
    use aislide_core::document;
    let plain=plain_pptx();
    let oversized=|namespace:&str|format!("<m:provenance xmlns:m=\"{namespace}\"><m:null/>{}</m:provenance>"," ".repeat(2*1024*1024)).into_bytes();
    for (path,xml,message) in [
        ("customXml/item1.xml",oversized("urn:aislide:provenance:3"),"2 MiB"),
        ("customXml/item1.xml",oversized("urn:aislide:provenance:&#51;"),"2 MiB"),
        ("customXml/item1.xml",oversized("&#x75;rn:aislide:provenance:3"),"2 MiB"),
        ("customXml/aislide-provenance1.xml",b"not xml".to_vec(),""),
    ] {
        let bytes=with_custom_xml(plain.clone(),path,xml);
        let error=document::open_presentation("owned-invalid".into(),bytes).unwrap_err().to_string();
        assert!(error.contains(message),"{path}: {error}");
    }
}

#[test]
fn aislide_namespace_written_with_character_references_is_still_restored() {
    use aislide_core::{document,package::Package};
    use base64::{Engine,engine::general_purpose::STANDARD};
    let mut input=authoring_brief("status-report");input["authoring"]=json!({"ledger_notes":"none"});
    let created=execute_request(json!({"op":"create_guided_presentation","id":"namespace-spelling","input":input})).unwrap();
    let bytes=STANDARD.decode(execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap()["base64"].as_str().unwrap()).unwrap();
    let expected=document::open_presentation("namespace-plain".into(),bytes.clone()).unwrap()["document"].clone();
    assert!(expected["guided_record"].is_object() && !expected["parts"].as_array().unwrap().is_empty());
    let mut parts=Package::open(bytes).unwrap().parts().clone();
    let path=parts.keys().find(|path|path.starts_with("customXml/aislide-provenance")).unwrap().clone();
    let original=String::from_utf8(parts[&path].clone()).unwrap();
    let declaration="xmlns:m=\"urn:aislide:provenance:3\"";
    assert!(original.contains(declaration),"{original:.200}");
    for spelling in ["urn:aislide:provenance:&#51;","urn:aislide:provenance:&#x33;","&#x75;rn&#58;aislide:provenance:3"] {
        parts.insert(path.clone(),original.replacen(declaration,&format!("xmlns:m=\"{spelling}\""),1).into_bytes());
        let opened=document::open_presentation("namespace-reference".into(),Package::from_parts(parts.clone()).unwrap().save().unwrap()).unwrap()["document"].clone();
        for field in ["guided_record","parts","references"] {assert_eq!(opened[field],expected[field],"{spelling}: {field}");}
        let ids=|document:&Value|document["deck"]["slides"].as_array().unwrap().iter().map(|slide|slide["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids(&opened),ids(&expected),"{spelling}");
    }
}

#[test]
fn guided_authoring_invalid_settings_reject_without_fallback() {
    for settings in [json!({"context":"screen"}),json!({"density":"dense"}),json!({"spacing":"wide"}),json!({"extra":true}),json!({"body_font_min":11.99}),json!({"body_font_min":40.01}),json!({"headline_font_size":27.99}),json!({"headline_font_size":64.01}),json!({"font_family":""}),json!({"font_family":" "}),json!({"font_family":"a".repeat(101)}),json!({"font_family":"bad\nfont"}),json!({"body_font_min":"24"})] {
        let mut input=authoring_brief("status-report");input["authoring"]=settings.clone();
        let checked=execute_request(json!({"op":"validate_guided_presentation","input":input}));
        assert!(checked.as_ref().map_or(true,|value|value["ready"]==false),"{settings}: {checked:?}");
        assert!(execute_request(json!({"op":"create_guided_presentation","id":"invalid-settings","input":input})).is_err(),"{settings}");
    }
}

#[test]
fn guided_authoring_table_cells_keep_effective_floor_and_native_editability() {
    let mut input=authoring_brief("status-report");
    input["authoring"]=json!({"context":"projection","body_font_min":28,"font_family":"Arial","spacing":"relaxed"});
    input["slides"][0]["part"]=json!({"version":1,"preset":"matrix/labeled","title":"Review","subtitle":"Decisions","data":{"kind":"matrix","rows":["Now","Next"],"columns":["A","B"],"cells":[["Yes","No"],["No","Yes"]]}});
    input["slides"][0]["support"][0]["body_paths"]=json!(["/data/cells"]);
    let result=execute_request(json!({"op":"create_guided_presentation","id":"table-authoring","input":input})).unwrap();
    let part=&result["document"]["deck"]["slides"][0]["elements"][4];
    assert_body_floor(part,1.0,28.0);
    let table=part["children"].as_array().unwrap().iter().find(|child|child["type"]=="table").unwrap();
    let cells=table["format"]["cells"].as_array().unwrap();assert_eq!(cells.len(),9);
    for cell in cells {assert_eq!(cell["style"]["text_style"]["font_family"],"Arial");assert_eq!(cell["style"]["text_format"]["paragraphs"][0]["line_spacing"]["value"],108333);}
    let exported=execute_request(json!({"op":"export_presentation","document":result["document"]})).unwrap();
    let reopened=execute_request(json!({"op":"open_presentation","id":"table-authoring-reopened","base64":exported["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["stale"],false);
    let part=&reopened["document"]["deck"]["slides"][0]["elements"][4];
    assert_body_floor(part,1.0,28.0);
    assert!(part["children"].as_array().unwrap().iter().any(|child|child["type"]=="table"));
}

#[test]
fn guided_authoring_rejects_rich_table_overflow_without_shrinking() {
    let mut input=authoring_brief("status-report");
    input["authoring"]=json!({"body_font_min":28,"spacing":"relaxed","font_family":"Arial"});
    input["slides"][0]["part"]=json!({"version":1,"preset":"matrix/labeled","title":"Review","subtitle":"Decisions","data":{"kind":"matrix","rows":["Now","Next"],"columns":["A","B"],"cells":[["A\nB\nC\nD\nE\nF\nG\nH\nI\nJ\nK\nL","No"],["No","Yes"]]}});
    input["slides"][0]["support"][0]["body_paths"]=json!(["/data/cells"]);
    let checked=execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"],false,"relaxed cell typography must be measured: {checked}");
    assert!(checked["diagnostics"].to_string().contains("LAYOUT_TEXT_OVERFLOW"),"{checked}");
    assert!(checked["issues"].as_array().unwrap().iter().any(|issue|issue.as_str().unwrap().contains("matrix/labeled text \"A B C D")),"the cell is named by what it says: {checked}");
    assert!(execute_request(json!({"op":"create_guided_presentation","id":"overflow","input":input})).is_err());
}

#[test]
fn guided_authoring_schema_exposes_only_the_locked_settings() {
    let guide=execute_request(json!({"op":"best_practice_guide","profile_id":"status-report"})).unwrap();
    let schema=&guide["input_schema"];
    let definitions=schema.get("$defs").or_else(||schema.get("definitions")).unwrap();
    let settings=&definitions["Authoring"];
    assert_eq!(settings["additionalProperties"],false);
    assert_eq!(settings["properties"].as_object().unwrap().len(),9);
    assert_eq!(settings["properties"]["slide_limit"]["minimum"],32);
    assert_eq!(settings["properties"]["slide_limit"]["maximum"],128);
    assert_eq!(definitions["HeadlineStyle"]["enum"],json!(["sentence","keyword"]));
    assert_eq!(definitions["LedgerNotes"]["enum"],json!(["full","summary","none"]));
    assert_eq!(guide["limits"]["slides"],32);
    assert_eq!(guide["limits"]["maximum_slides"],128);
    assert_eq!(guide["limits"]["speaker_notes_scalars"],4000);
    assert_eq!(guide["limits"]["slide_notes_scalars"],8000);
    assert_eq!(guide["limits"]["guided_record_bytes"],1048576);
    assert!(guide["markdown"].as_str().unwrap().contains("not privacy redaction"));
    assert_eq!(settings["properties"]["body_font_min"]["minimum"],12);
    assert_eq!(settings["properties"]["body_font_min"]["maximum"],40);
    assert_eq!(settings["properties"]["headline_font_size"]["minimum"],28);
    assert_eq!(settings["properties"]["headline_font_size"]["maximum"],64);
    assert_eq!(settings["properties"]["font_family"]["maxLength"],100);
    assert_eq!(definitions["GuidedSlide"]["properties"]["speaker_notes"]["maxLength"],4000);
    // The one-line rule of an evidence label is in the schema as well as in the checks, for clients that read only the schema.
    let label=&definitions["Evidence"]["properties"]["label"];
    assert_eq!((label["minLength"].as_u64(),label["maxLength"].as_u64(),label["pattern"].as_str()),(Some(1),Some(60),Some(r"^[^\r\n]*$")),"{label}");
}

#[test]
fn best_practice_profiles_expose_english_guidance_and_honest_pattern_capabilities() {
    let catalog = execute_request(json!({"op":"best_practice_profiles"})).unwrap();
    assert_eq!(catalog["profiles"].as_array().unwrap().len(), 4);
    for id in ["consulting-decision", "technical-explainer", "event-talk", "status-report"] {
        let guide = execute_request(json!({"op":"best_practice_guide","profile_id":id})).unwrap();
        assert_eq!(guide["language"], "en");
        assert!(guide["markdown"].as_str().unwrap().contains("Claim"));
        assert!(guide["markdown"].as_str().unwrap().contains("unknown"));
        assert!(guide["input_schema"].is_object());
        assert!(guide["semantic_truth_verified"] == false);
        if id == "consulting-decision" {
            assert_eq!(guide["patterns"].as_array().unwrap().len(), 48);
            assert!(guide["patterns"].as_array().unwrap().iter().any(|pattern|pattern["id"]=="C03" && pattern["capability"]=="native-template"));
            assert!(guide["patterns"].as_array().unwrap().iter().any(|pattern|pattern["capability"]=="guidance-only"));
            assert_eq!(guide["automatic_patterns"],json!(["native-part","C02","C03"]));
        } else {
            assert_eq!(guide["automatic_patterns"],json!(["native-part"]));
        }
    }
    assert!(execute_request(json!({"op":"best_practice_guide","profile_id":"../../secret"})).is_err());
}

#[test]
fn guided_creation_preserves_values_and_requires_numeric_and_clause_evidence() {
    for profile in ["consulting-decision", "technical-explainer", "event-talk", "status-report"] {
        let input = brief(profile);
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
        assert_eq!(checked["ready"], true, "{checked}");
        assert_eq!(checked["semantic_truth_verified"], false);
        let created = execute_request(json!({"op":"create_guided_presentation","id":"guided","input":input})).unwrap();
        assert_eq!(created["document"]["parts"].as_array().unwrap().len(), 1);
        assert_eq!(created["document"]["parts"][0]["spec"]["data"]["series"][0]["values"], json!([12.0,24.0]));
        assert!(created["document"]["deck"]["slides"][0]["notes"].as_str().unwrap().contains("source-a"));
        let exported = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"reopened","base64":exported["base64"]})).unwrap();
        assert_eq!(opened["document"]["parts"][0]["stale"], false);
    }
    for case in ["missing-number", "wrong-number", "missing-support", "title-as-evidence", "empty-evidence", "unknown-reference", "unsupported-pattern", "invalid-geometry"] {
        let mut input = brief("status-report");
        match case {
            "missing-number" => input["slides"][0]["numbers"] = json!([]),
            "wrong-number" => input["slides"][0]["numbers"][0]["value"] = json!(999),
            "missing-support" => input["slides"][0]["support"] = json!([]),
            "title-as-evidence" => input["slides"][0]["support"][0]["body_paths"] = json!(["/title"]),
            "empty-evidence" => { input["slides"][0]["support"][0]["body_paths"] = json!(["/data/series"]); input["slides"][0]["part"]["data"]["series"] = json!([]); },
            "unknown-reference" => input["slides"][0]["numbers"][0]["evidence_id"] = json!("missing"),
            "unsupported-pattern" => input["slides"][0]["pattern_id"] = json!("unimplemented-special-chart"),
            _ => input["slides"][0]["part"]["data"]["series"][0]["values"] = json!([1]),
        }
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
        assert_eq!(checked["ready"], false, "{case}: {checked}");
        assert!(execute_request(json!({"op":"create_guided_presentation","id":"rejected","input":input})).is_err(), "{case}");
    }
}

#[test]
fn decision_templates_recover_the_same_issues_with_timing_and_criteria() {
    for count in [3,6] {
        let mut input=brief("consulting-decision");
        input["issues"]=json!((1..=count).map(|index|json!({"id":format!("Q{index}"),"question":"Scope approval","requested_decision":"Approve the scoped pilot","criterion":"Evidence reviewed","owner":"Review owner","due":"After approval","evidence_ids":["source-a"],"analysis_slide_ids":["evidence-slide"]})).collect::<Vec<_>>());
        let template=|id:&str,pattern:&str,headline:&str,form:&str|json!({"id":id,"section":"Decision","headline":headline,"sentence_form":form,"pattern_id":pattern,"question":"What should be approved?","parent_message":"governing","transition":"therefore","parallel_basis":"decision issue","support":[{"clause":headline,"body_paths":["/issues"],"evidence_ids":["source-a"]}],"numbers":[]});
        input["slides"]=json!([template("summary","C02","We should approve the scoped pilot before committing to rollout.","proposal"),input["slides"][0].clone(),template("closing","C03","We can proceed if owners confirm the evidence and acceptance criteria.","conditional")]);
        let created=execute_request(json!({"op":"create_guided_presentation","id":"decisions","input":input})).unwrap();
        let slides=created["document"]["deck"]["slides"].as_array().unwrap();
        for index in [0,2] {
            let table=slides[index]["elements"].as_array().unwrap().iter().find(|element|element["id"]=="decision-table").unwrap();
            assert_eq!(table["type"],"group","Decision templates need purpose-sized columns, not equal-width cells");
            let children=table["children"].as_array().unwrap();
            let heading=children.iter().find(|element|element["text"]=="Issue").unwrap();
            assert!(heading["height"].as_f64().unwrap()<=40.0);
            assert_eq!(children.iter().filter(|element|element["type"]=="text").count(),(count+1)*4);
            for issue in 1..=count {assert!(children.iter().any(|element|element["text"].as_str().is_some_and(|text|text.starts_with(&format!("Q{issue}:")))));}
            if index==0 {
                let evidence=children.iter().find(|element|element["text"]=="Evidence").unwrap();
                let pages=children.iter().find(|element|element["text"]=="Analysis pages").unwrap();
                assert!(evidence["width"].as_f64().unwrap()>pages["width"].as_f64().unwrap()*2.0);
            }
        }
        assert!(slides[0]["elements"].to_string().contains("The fixture values are 12 and 24."), "The summary must show evidence, not only an opaque reference id");
        assert!(slides[2].to_string().contains("Immediate execution schedule"));
        assert!(slides[2].to_string().contains("Evidence reviewed"));
        let exported=execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
        let reopened=execute_request(json!({"op":"open_presentation","id":"decisions-reopened","base64":exported["base64"]})).unwrap();
        assert_eq!(reopened["document"]["deck"]["slides"].as_array().unwrap().len(),3);
        for target in ["missing", "summary", "closing"] {
            let mut invalid=input.clone();invalid["issues"][0]["analysis_slide_ids"]=json!([target]);
            assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":invalid})).unwrap()["ready"],false,"{target} is not analysis evidence");
        }
    }
}

#[test]
fn unknown_quantities_remain_text_and_cannot_justify_a_numeric_chart() {
    let mut input=brief("status-report");
    input["evidence"][0]["kind"]=json!("unknown");
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
    input["slides"][0]["part"]=json!({"version":1,"preset":"list-horizontal/balanced","title":"Outstanding measurements","subtitle":"Values are not yet supplied","data":{"kind":"items","items":[{"label":"Volume","detail":"xx"},{"label":"Timing","detail":"xx"}]}});
    input["slides"][0]["numbers"]=json!([]);
    input["slides"][0]["support"][0]["body_paths"]=json!(["/data/items"]);
    let result=execute_request(json!({"op":"create_guided_presentation","id":"unknown-values","input":input})).unwrap();
    assert!(result["document"]["deck"]["slides"][0].to_string().contains("xx"));
    assert_eq!(result["document"]["parts"][0]["spec"]["data"]["items"][0]["value"],Value::Null);
    input["slides"][0]["support"][0]["clause"]=json!("Only half of the headline");
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
}

#[test]
fn guided_authoring_decision_bodies_reserve_citations_with_large_headlines() {
    let mut input=authoring_brief("consulting-decision");
    input["authoring"]=json!({"headline_font_size":48,"body_font_min":12});
    input["issues"]=json!((1..=3).map(|index|json!({"id":format!("Q{index}"),"question":"Scope","requested_decision":"Approve pilot","criterion":"Review evidence","owner":"Owner","due":"After approval","evidence_ids":["source-a"],"analysis_slide_ids":["evidence-slide"]})).collect::<Vec<_>>());
    let template=|id:&str,pattern:&str,headline:&str,form:&str|json!({"id":id,"section":"Decision","headline":headline,"sentence_form":form,"pattern_id":pattern,"question":"What should be approved?","parent_message":"governing","transition":"therefore","parallel_basis":"decision issue","support":[{"clause":headline,"body_paths":["/issues"],"evidence_ids":["source-a"]}],"numbers":[]});
    input["slides"]=json!([template("summary","C02","Approve the pilot.","proposal"),input["slides"][0].clone(),template("closing","C03","Confirm the conditions.","conditional")]);
    let result=execute_request(json!({"op":"create_guided_presentation","id":"large-decisions","input":input})).unwrap();
    for index in [0,2] {for element in result["document"]["deck"]["slides"][index]["elements"].as_array().unwrap().iter().skip(4) {
        assert!(element["y"].as_f64().unwrap()+element["height"].as_f64().unwrap()<=642.01,"body overlaps citation region: {element}");
    }}
}

#[test]
fn guided_headline_numbers_are_bounded_and_small_labels_keep_the_font_floor() {
    let mut input=brief("status-report");
    let headline="The measured baseline needs another review because current evidence does not establish the expected operational benefit.";
    input["slides"][0]["headline"]=json!(headline);input["slides"][0]["support"][0]["clause"]=json!(headline);
    input["slides"][0]["part"]["preset"]=json!("cycle/labeled");
    input["slides"][0]["part"]["data"]=json!({"kind":"items","center":"Review","items":[{"label":"Measure","detail":"Check the result"},{"label":"Assess","detail":"Confirm the context"},{"label":"Change","detail":"Agree the next step"}]});
    input["slides"][0]["support"][0]["body_paths"]=json!(["/data/items"]);input["slides"][0]["numbers"]=json!([]);
    let created=execute_request(json!({"op":"create_guided_presentation","id":"font-floor","input":input})).unwrap();
    fn check(elements:&[Value]) {for element in elements {if let Some(size)=element["font_size"].as_f64() {assert!(size>=12.0,"{element}");}if let Some(children)=element["children"].as_array(){check(children);}}}
    check(created["document"]["deck"]["slides"][0]["elements"].as_array().unwrap());
    input["profile_id"]=json!("consulting-decision");
    input["slides"][0]["headline"]=json!("We should address 12 delays across 4 teams within 30 days.");
    input["slides"][0]["support"][0]["clause"]=input["slides"][0]["headline"].clone();
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"],false);
}

#[test]
fn issue97_guided_diagram_overflow_points_to_node_label_or_detail_with_measured_and_available_heights() {
    let label_graph = json!({"version":1,"title":"流れ","show_title":false,
        "nodes":[{"id":"n1","label":"見出しがとても長く狭い箱の高さに入りきらない合成テキストです","detail":"短い","font_size":20,"detail_font_size":12,"x":40,"y":40,"width":110,"height":80}],
        "edges":[]});
    let checked_label = execute_request(json!({"op":"validate_guided_presentation","input":issue92_input(label_graph)})).unwrap();
    assert_eq!(checked_label["ready"], false, "{checked_label}");
    let diag = &checked_label["diagnostics"][0];
    assert_eq!((diag["code"].as_str(), diag["slide_id"].as_str(), diag["path"].as_str()), (Some("PART_TEXT_OVERFLOW"), Some("g1"), Some("/data/graph/nodes/0/label")), "{diag}");
    assert!(diag["measured_px"].as_u64().unwrap() > diag["available_px"].as_u64().unwrap(), "{diag}");

    let detail_graph = json!({"version":1,"title":"流れ","show_title":false,
        "nodes":[{"id":"n1","label":"短い","detail":"説明文がとても長く狭い箱の残りの高さに入りきらない合成テキストです。さらに行を増やします","font_size":15,"detail_font_size":14,"x":40,"y":40,"width":130,"height":90}],
        "edges":[]});
    let checked_detail = execute_request(json!({"op":"validate_guided_presentation","input":issue92_input(detail_graph)})).unwrap();
    assert_eq!(checked_detail["ready"], false, "{checked_detail}");
    let diag = &checked_detail["diagnostics"][0];
    assert_eq!((diag["code"].as_str(), diag["slide_id"].as_str(), diag["path"].as_str()), (Some("PART_TEXT_OVERFLOW"), Some("g1"), Some("/data/graph/nodes/0/detail")), "{diag}");
    assert!(diag["measured_px"].as_u64().unwrap() > diag["available_px"].as_u64().unwrap(), "{diag}");
}

#[test]
fn issue98_guided_diagram_restores_padding_floor_and_never_recommends_smaller_node_height() {
    let graph = json!({"version":1,"title":"流れ","show_title":false,
        "groups":[{"id":"g1","label":"グループ","header_font_size":15,"x":10,"y":10,"width":370,"height":490}],
        "nodes":[
            {"id":"a","label":"製品 A","detail":"フォワーダー（型 B）","font_size":16,"detail_font_size":13,"kind":"rounded_rectangle","group":"g1","x":18,"y":55,"width":354,"height":80},
            {"id":"b","label":"製品 B","detail":"標準のコネクタ","font_size":16,"detail_font_size":13,"kind":"rounded_rectangle","group":"g1","x":18,"y":150,"width":354,"height":80}
        ],
        "edges":[{"id":"e1","source":"a","target":"b"}]});
    let mut input = issue92_input(graph);
    input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"none"});
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue98","input":input})).unwrap();
    let document = &created["document"];
    let preflight = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
    let padding_findings: Vec<_> = preflight["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "CONTAINER_PADDING").collect();
    assert!(padding_findings.is_empty(), "{padding_findings:?}");

    // Both a no-op put_node and a content update keep padding >= 8px and emit no GRAPH_NODE_PADDING or CONTAINER_PADDING.
    let node_a = document["parts"][0]["spec"]["data"]["graph"]["nodes"][0].clone();
    let noop = execute_request(json!({"op":"apply_graph","document":document,"expected_revision":document["revision"],"slide_id":"g1","id":"guided-part-1","operations":[{"op":"put_node","node":node_a}]})).unwrap();
    assert!(noop["diagnostics"]["findings"].as_array().unwrap().iter().all(|finding| finding["code"] != "GRAPH_NODE_PADDING"), "{noop}");
    let mut edited_node = document["parts"][0]["spec"]["data"]["graph"]["nodes"][0].clone();
    edited_node["detail"] = json!("フォワーダー（改訂版）");
    let edited = execute_request(json!({"op":"apply_graph","document":document,"expected_revision":document["revision"],"slide_id":"g1","id":"guided-part-1","operations":[{"op":"put_node","node":edited_node}]})).unwrap();
    assert!(edited["diagnostics"]["findings"].as_array().unwrap().iter().all(|finding| finding["code"] != "GRAPH_NODE_PADDING"), "{edited}");
    let post_preflight = execute_request(json!({"op":"preflight_presentation","document":edited["document"],"options":{"page_indices":[0]}})).unwrap();
    assert!(post_preflight["findings"].as_array().unwrap().iter().all(|finding| finding["code"] != "CONTAINER_PADDING"), "{post_preflight}");

    // When a node genuinely cannot hold 8px top/bottom padding on the scaled slide, the advised height exceeds the current node height and fixes both warnings.
    let mut cramped_node = edited["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0].clone();
    cramped_node["height"] = json!(62);
    cramped_node["font_size"] = json!(17);
    cramped_node["detail_font_size"] = json!(17);
    let cramped = execute_request(json!({"op":"apply_graph","document":edited["document"],"expected_revision":edited["document"]["revision"],"slide_id":"g1","id":"guided-part-1","operations":[{"op":"put_node","node":cramped_node.clone()}]})).unwrap();
    let warning = cramped["diagnostics"]["findings"].as_array().unwrap().iter().find(|finding| finding["code"] == "GRAPH_NODE_PADDING").expect("cramped 62px node warns");
    let advised: f64 = warning["message"].as_str().unwrap().split("at least ").nth(1).unwrap().split("px").next().unwrap().parse().unwrap();
    assert!(advised > 62.0, "{warning}");
    cramped_node["height"] = json!(advised);
    let fixed = execute_request(json!({"op":"apply_graph","document":cramped["document"],"expected_revision":cramped["document"]["revision"],"slide_id":"g1","id":"guided-part-1","operations":[{"op":"put_node","node":cramped_node}]})).unwrap();
    assert!(fixed["diagnostics"]["findings"].as_array().unwrap().iter().all(|finding| finding["code"] != "GRAPH_NODE_PADDING"), "{fixed}");
    let fixed_preflight = execute_request(json!({"op":"preflight_presentation","document":fixed["document"],"options":{"page_indices":[0]}})).unwrap();
    assert!(fixed_preflight["findings"].as_array().unwrap().iter().all(|finding| finding["code"] != "CONTAINER_PADDING"), "{fixed_preflight}");

    // Centered (`VerticalAlign::Middle`, no `detail`) card nodes also advise a height that fully clears both GRAPH_NODE_PADDING and CONTAINER_PADDING.
    let middle_card = json!({"id":"mid","label":"二行に折り返して中央に入る見出しの合成文字列","font_size":18,"kind":"rounded_rectangle","x":420,"y":55,"width":220,"height":60});
    let mid_cramped = execute_request(json!({"op":"apply_graph","document":fixed["document"],"expected_revision":fixed["document"]["revision"],"slide_id":"g1","id":"guided-part-1","operations":[{"op":"put_node","node":middle_card.clone()}]})).unwrap();
    if let Some(mid_warn) = mid_cramped["diagnostics"]["findings"].as_array().unwrap().iter().find(|f| f["code"] == "GRAPH_NODE_PADDING" && f["entity_id"] == "mid") {
        let mid_advised: f64 = mid_warn["message"].as_str().unwrap().split("at least ").nth(1).unwrap().split("px").next().unwrap().parse().unwrap();
        assert!(mid_advised > 60.0, "{mid_warn}");
        let mut mid_fixed_node = middle_card;
        mid_fixed_node["height"] = json!(mid_advised);
        let mid_fixed = execute_request(json!({"op":"apply_graph","document":mid_cramped["document"],"expected_revision":mid_cramped["document"]["revision"],"slide_id":"g1","id":"guided-part-1","operations":[{"op":"put_node","node":mid_fixed_node}]})).unwrap();
        assert!(mid_fixed["diagnostics"]["findings"].as_array().unwrap().iter().all(|f| f["code"] != "GRAPH_NODE_PADDING"), "{mid_fixed}");
        let mid_preflight = execute_request(json!({"op":"preflight_presentation","document":mid_fixed["document"],"options":{"page_indices":[0]}})).unwrap();
        assert!(mid_preflight["findings"].as_array().unwrap().iter().all(|f| f["code"] != "CONTAINER_PADDING"), "{mid_preflight}");
    }
}

#[test]
fn issue99_and_100_guided_matrix_sets_table_headers_and_rejects_overflowing_part_updates() {
    let mut input = issue75_input();
    input["slides"] = json!([{"id":"m1","section":"比較","headline":"方式の比較","question":"何が違うか","parent_message":"governing","pattern_id":"native-part","sentence_form":"comparison","parallel_basis":"方式","transition":"終わり",
        "support":[{"clause":"方式の比較","body_paths":["/data/cells"],"evidence_ids":["E1"]}],
        "part":{"version":1,"preset":"matrix/labeled","title":"比較","data":{"kind":"matrix","rows":["行 1","行 2"],"columns":["列 A","列 B"],"corner_label":"観点","cells":[["短 A","短 B"],["短 C","短 D"]]}}}]);
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue99-100","input":input})).unwrap();
    let document = &created["document"];
    let report = execute_request(json!({"op":"check_accessibility","document":document})).unwrap();
    assert!(report["issues"].as_array().unwrap().iter().all(|issue| issue["code"] != "table_headers_unknown"), "{report}");

    // Updating a cell preserves table_headers without needing set_table_headers again.
    let mut updated_spec = document["parts"][0]["spec"].clone();
    updated_spec["data"]["cells"][0][0] = json!("更新 A");
    let updated = execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"m1","id":"guided-part-1","spec":updated_spec})).unwrap();
    let post_report = execute_request(json!({"op":"check_accessibility","document":updated["document"]})).unwrap();
    assert!(post_report["issues"].as_array().unwrap().iter().all(|issue| issue["code"] != "table_headers_unknown"), "{post_report}");

    // Updating the guided layoutless table to overflowing 4x3 content is rejected instead of clipping silently. A row with more lines gets more
    // height, so it takes 24 of them.
    let tall = ('A'..='X').map(String::from).collect::<Vec<_>>().join("\n");
    let mut overflowing = updated["document"]["parts"][0]["spec"].clone();
    overflowing["data"] = json!({
        "kind":"matrix","rows":["行 1","行 2","行 3","行 4"],"columns":["列 A","列 B","列 C"],"corner_label":"観点",
        "cells":[["値 1A","値 1B","値 1C"],[tall,"値 2B","値 2C"],["値 3A","値 3B","値 3C"],["値 4A","値 4B","値 4C"]]
    });
    let err = execute_request(json!({"op":"update_part","document":updated["document"],"expected_revision":updated["document"]["revision"],"slide_id":"m1","id":"guided-part-1","spec":overflowing})).unwrap_err().to_string();
    assert!(err.contains("table[3,2] (cells[1][0])") && err.contains("over by "), "{err}");
}

#[test]
fn issue101_structural_and_placement_numbers_do_not_require_evidence_and_stay_synced_with_docs() {
    let mut input = issue75_input();
    input["slides"] = json!([
        {"id":"s1","section":"再現","headline":"担当ごとの流れ","question":"どう進むか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"手順","transition":"次へ",
            "support":[{"clause":"担当ごとの流れ","body_paths":["/data/steps/0/label"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"flow/swimlane","title":"手順","data":{"kind":"swimlane","lanes":["担当 A","担当 B"],
                "steps":[{"id":"a","label":"受付","lane":0},{"id":"b","label":"確認","lane":1,"column":1},{"id":"c","label":"完了","lane":0}],
                "flows":[{"from":"a","to":"b"},{"from":"b","to":"c"}]}}},
        {"id":"s2","section":"再現","headline":"接続の位置","question":"どう結ぶか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"接続","transition":"次へ",
            "support":[{"clause":"接続の位置","body_paths":["/data/graph/nodes/0/label"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"diagram/custom","title":"接続","data":{"kind":"diagram","graph":{"version":1,"title":"接続","show_title":false,
                "nodes":[{"id":"n1","label":"送信元","x":60,"y":120,"width":220,"height":100},{"id":"n2","label":"宛先","x":640,"y":120,"width":220,"height":100}],
                "edges":[{"id":"e1","source":"n1","target":"n2","source_offset":0.25,"target_offset":-0.25,"label":"送信",
                    "label_placement":{"position":0.3,"side":"above","offset":8},"badge":{"number":1,"position":0.5,"size":28}}]}}}},
        {"id":"s3","section":"再現","headline":"段階ごとの体験","question":"どこに注目するか","parent_message":"governing","pattern_id":"native-part","sentence_form":"outcome","parallel_basis":"段階","transition":"終わり",
            "support":[{"clause":"段階ごとの体験","body_paths":["/data/rows/0/cells"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"flow/journey","title":"体験","data":{"kind":"journey","stages":["認知","導入","定着"],
                "rows":[{"label":"行動","cells":["知る","試す","続ける"]}],"highlight":1}}}
    ]);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], true, "{}", checked["issues"]);
    assert!(execute_request(json!({"op":"create_guided_presentation","id":"issue101","input":input})).is_ok());

    // Quantitative values in journey (`emotions`) still require `numbers` declarations, and out-of-range structural indices still fail validation.
    let mut with_emotions = input.clone();
    with_emotions["slides"][2]["part"]["data"]["emotions"] = json!([1, -1, 2]);
    let missing_emotion = execute_request(json!({"op":"validate_guided_presentation","input":with_emotions})).unwrap();
    assert_eq!(missing_emotion["ready"], false, "{missing_emotion}");
    assert!(missing_emotion["issues"].as_array().unwrap().iter().any(|issue| issue.as_str().unwrap().contains("/data/emotions/0 has no source or assumption")), "{missing_emotion}");

    let mut invalid_lane = input.clone();
    invalid_lane["slides"][0]["part"]["data"]["steps"][0]["lane"] = json!(5);
    assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":invalid_lane})).unwrap()["ready"], false);

    // Every excluded key and part path in core appears in both `best_practice_guide` and `docs/authoring/README.md`.
    let guide = execute_request(json!({"op":"best_practice_guide","profile_id":"technical-explainer"})).unwrap();
    let guide_md = guide["markdown"].as_str().unwrap();
    let readme_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/authoring/README.md");
    let readme = std::fs::read_to_string(&readme_path).unwrap();
    for key in aislide_core::guided::EXCLUDED_NUMERIC_KEYS {
        assert!(guide_md.contains(key), "guide missing excluded key {key}");
        assert!(readme.contains(&format!("`{key}`")), "README missing excluded key {key}");
    }
    // The same for the paths that need a declaration although their key or their type would leave them out.
    for (kinds, segments) in aislide_core::guided::EXCLUDED_NUMERIC_PATHS.iter().chain(aislide_core::guided::BOUND_PATHS) {
        let path = format!("/data/{}", segments.join("/"));
        let kinds_joined = kinds.join("|");
        assert!(guide_md.contains(&format!("{kinds_joined} {path}")), "guide missing {kinds_joined} {path}");
        assert!(readme.contains(&format!("`{path}`")), "README missing {path}");
        assert!(readme.contains(&format!("`{kinds_joined}`")), "README missing kinds {kinds_joined}");
    }
}

#[test]
fn issue102_icon_rows_detail_emphasis_uses_readable_color_on_plain_and_boxed_rows() {
    for boxed in [false, true] {
        for brand in [None, Some("0F6CBD"), Some("FFEB3B"), Some("0B1F3A")] {
            let mut input = issue75_input();
            input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"none"});
            if let Some(brand) = brand { input["brand_color"] = json!(brand); }
            input["slides"] = json!([{"id":"r1","section":"再現","headline":"強調の確認","question":"読めるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"項目","transition":"終わり",
                "support":[{"clause":"強調の確認","body_paths":["/data/rows/0/detail"],"evidence_ids":["E1"]}],
                "part":{"version":1,"preset":"list/icon-rows","title":"項目","data":{"kind":"icon_rows","boxed":boxed,"rows":[
                    {"label":"項目 1","detail":"通常の説明と強調する語句を含む文","detail_emphasis":["強調する語句"]},
                    {"label":"項目 2","detail":"強調のない説明"}
                ]}}}]);
            let created = execute_request(json!({"op":"create_guided_presentation","id":"issue102","input":input})).unwrap();
            let report = execute_request(json!({"op":"check_accessibility","document":created["document"]})).unwrap();
            let low: Vec<_> = report["issues"].as_array().unwrap().iter()
                .filter(|issue| issue["code"] == "text_contrast_low" && (brand != Some("FFEB3B") || issue["element_id"] != "section"))
                .collect();
            assert!(low.is_empty(), "boxed={boxed} brand={brand:?}: {low:?}");
            let mut texts = Vec::new();
            collect_text(&created["document"]["deck"]["slides"][0]["elements"], &mut texts);
            let row_text = texts.iter().find(|t| t["text"].as_str().is_some_and(|s| s.contains("強調する語句"))).unwrap();
            let runs = row_text["format"]["paragraphs"][1]["runs"].as_array().unwrap();
            assert_eq!(runs.len(), 3, "{runs:?}");
            assert_eq!(runs[1]["text"], "強調する語句");
            assert_eq!(runs[1]["style"]["bold"], true);
            if brand == Some("0B1F3A") {
                assert_eq!(runs[1]["style"]["color"], "@accent2", "a dark accent2 that meets WCAG keeps @accent2");
            } else {
                assert_eq!(runs[1]["style"]["color"], "@dk1", "pale @accent2 falls back to @dk1");
            }
        }
    }

    // Sibling part text call sites (`icon_cards` numbered, `shift_rows` headings, `variance`, `fishbone` focus, `c4-container` boundary header)
    // also pass `check_accessibility` with zero `text_contrast_low` on the default guided palette.
    let sibling_parts = [
        ("cards", "/data/cards/0/label", json!({"version":1,"preset":"list-horizontal/icon-cards","title":"カード","data":{"kind":"icon_cards","numbered":true,"body_size":14,"cards":[
            {"label":"項目 A","detail":"説明 A","tag":"分類 A"},{"label":"項目 B","detail":"説明 B","tag":"分類 B"}]}})),
        ("shift", "/data/rows/0/to", json!({"version":1,"preset":"before-after/shift","title":"前後","data":{"kind":"shift_rows","from_label":"従来","to_label":"変更後","accent":"@accent4","rows":[
            {"from":"手作業","to":"自動検査","caption":"補足","detail":"説明 1"},{"from":"個別確認","to":"共通基盤","caption":"補足","detail":"説明 2"}]}})),
        ("fish", "/data/effect", json!({"version":1,"preset":"tree/fishbone","title":"要因","data":{"kind":"fishbone","effect":"遅延の発生","categories":[
            {"label":"体制","causes":[{"text":"担当の重複","focus":true},{"text":"手順の分散"}]},
            {"label":"環境","causes":[{"text":"設定の差異","focus":true}]}]}})),
        ("arch", "/data/system", json!({"version":1,"preset":"correlation/c4-container","title":"構成","data":{"kind":"architecture","system":"対象システム",
            "elements":[{"id":"u","label":"利用者","detail":"ブラウザ","kind":"person"},{"id":"api","label":"API","detail":"検証と応答","kind":"container"},{"id":"db","label":"DB","detail":"記録","kind":"database"}],
            "relations":[{"from":"u","to":"api","label":"HTTPS"},{"from":"api","to":"db","label":"SQL"}]}})),
    ];
    for (id, body_path, part) in sibling_parts {
        let mut input = issue75_input();
        input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"none"});
        input["slides"] = json!([{"id":id,"section":"検証","headline":"配色の確認","question":"読めるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"要素","transition":"終わり",
            "support":[{"clause":"配色の確認","body_paths":[body_path],"evidence_ids":["E1"]}],"part":part}]);
        let created = execute_request(json!({"op":"create_guided_presentation","id":format!("issue102-{id}"),"input":input})).unwrap();
        let report = execute_request(json!({"op":"check_accessibility","document":created["document"]})).unwrap();
        let low: Vec<_> = report["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "text_contrast_low").collect();
        assert!(low.is_empty(), "{id}: {low:?}");
    }
    let mut var_input = issue75_input();
    var_input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"none"});
    var_input["slides"] = json!([{"id":"var","section":"検証","headline":"差異の確認","question":"読めるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"項目","transition":"終わり",
        "support":[{"clause":"差異の確認","body_paths":["/data/rows"],"evidence_ids":["E1"]}],
        "numbers":[
            {"path":"/data/rows/0/plan","value":10,"evidence_id":"E1"},{"path":"/data/rows/0/actual","value":8,"evidence_id":"E1"},
            {"path":"/data/rows/1/plan","value":10,"evidence_id":"E1"},{"path":"/data/rows/1/actual","value":13,"evidence_id":"E1"}
        ],
        "part":{"version":1,"preset":"water-fall/variance","title":"差異","data":{"kind":"variance","unit":"件","rows":[
            {"label":"項目 1","plan":10.0,"actual":8.0},{"label":"項目 2","plan":10.0,"actual":13.0}]}}}]);
    let var_created = execute_request(json!({"op":"create_guided_presentation","id":"issue102-var","input":var_input})).unwrap();
    let var_report = execute_request(json!({"op":"check_accessibility","document":var_created["document"]})).unwrap();
    let var_low: Vec<_> = var_report["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "text_contrast_low").collect();
    assert!(var_low.is_empty(), "variance: {var_low:?}");
}

#[test]
fn issue103_summary_ledger_notes_follow_deck_language_including_caution_and_keep_kind_tokens() {
    let mut input = issue75_input();
    input["language"] = json!("ja");
    input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"summary"});
    input["evidence"] = json!([
        {"id":"S1","kind":"source","reference":"合成の参照情報","statement":"合成データ"},
        {"id":"A1","kind":"assumption","reference":"合成の仮定条件","statement":"合成の仮定"},
        {"id":"U1","kind":"unknown","reference":"未確認の範囲","statement":"未確認"}
    ]);
    input["slides"][0]["speaker_notes"] = json!("合成のスピーカーノート");
    input["slides"][0]["support"][0]["evidence_ids"] = json!(["S1","A1","U1"]);
    let ja_created = execute_request(json!({"op":"create_guided_presentation","id":"issue103-ja","input":input})).unwrap();
    let ja_notes = ja_created["document"]["deck"]["slides"][0]["notes"].as_str().unwrap();
    assert!(ja_notes.starts_with("合成のスピーカーノート\n\n---\n作成根拠の要約\n問い: "), "{ja_notes}");
    assert!(ja_notes.ends_with("\n内容の正しさと PowerPoint での表示は、人が確認してください。"), "{ja_notes}");
    assert!(!ja_notes.contains("Semantic truth and Office parity"), "{ja_notes}");
    for expected in ["[S1] 合成の参照情報 (source)", "[A1] 合成の仮定条件 (assumption)", "[U1] 未確認の範囲 (unknown)"] {
        assert!(ja_notes.contains(expected), "{expected} missing in {ja_notes}");
    }

    // Without speaker_notes, Japanese summary starts directly at the localized heading and ends with the localized caution.
    input["slides"][0].as_object_mut().unwrap().remove("speaker_notes");
    let ja_no_speaker = execute_request(json!({"op":"create_guided_presentation","id":"issue103-ja-nospeaker","input":input})).unwrap();
    let notes_no_speaker = ja_no_speaker["document"]["deck"]["slides"][0]["notes"].as_str().unwrap();
    assert!(notes_no_speaker.starts_with("作成根拠の要約\n") && notes_no_speaker.ends_with("内容の正しさと PowerPoint での表示は、人が確認してください。"), "{notes_no_speaker}");

    // English summary and `full` mode keep the English caution unchanged.
    let mut en_input = authoring_brief("status-report");
    en_input["authoring"] = json!({"ledger_notes":"summary"});
    let en_created = execute_request(json!({"op":"create_guided_presentation","id":"issue103-en","input":en_input})).unwrap();
    assert!(en_created["document"]["deck"]["slides"][0]["notes"].as_str().unwrap().ends_with("Semantic truth and Office parity require human review."));
}

#[test]
fn issue107_guided_headline_edits_sync_slide_title_and_preflight_detects_mismatch() {
    let mut input = issue75_input();
    input["language"] = json!("ja");
    input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"none"});
    input["slides"] = json!([
        {"id":"s1","section":"構成","headline":"旧い見出し（合成）","question":"見出しが変わるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"項目","transition":"次へ",
            "support":[{"clause":"旧い見出し（合成）","body_paths":["/data/rows/0/label"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"list/icon-rows","title":"項目","data":{"kind":"icon_rows","rows":[{"label":"見本 A","detail":"説明 A"},{"label":"見本 B","detail":"説明 B"}]}}}
    ]);
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue107","input":input})).unwrap();
    assert_eq!(created["document"]["deck"]["slides"][0]["title"], "旧い見出し（合成）");

    // 1. replace_text updates both headline and slide.title, and exported PPTX p:cSld/@name matches!
    let replaced = execute_request(json!({"op":"replace_text","document":created["document"],"expected_revision":created["document"]["revision"],"options":{
        "search":{"query":"旧い見出し（合成）","include_notes":false},"replacement":"新しい見出し（合成）","replace_all":true
    }})).unwrap();
    assert_eq!(replaced["document"]["deck"]["slides"][0]["title"], "新しい見出し（合成）");
    let exported = execute_request(json!({"op":"export_presentation","document":replaced["document"]})).unwrap();
    use base64::{Engine, engine::general_purpose::STANDARD};
    let pkg = aislide_core::package::Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert!(pkg.text("ppt/slides/slide1.xml").unwrap().contains("<p:cSld name=\"新しい見出し（合成）\">"));

    // 2. replace_text_content, update_paragraphs, set_rich_text, and apply_slide_revision also sync slide.title.
    let r2 = execute_request(json!({"op":"replace_text_content","document":replaced["document"],"expected_revision":replaced["document"]["revision"],"slide_id":"s1","id":"headline","text":"第2見出し（合成）"})).unwrap();
    assert_eq!(r2["document"]["deck"]["slides"][0]["title"], "第2見出し（合成）");

    let r3 = execute_request(json!({"op":"update_paragraphs","document":r2["document"],"expected_revision":r2["document"]["revision"],"slide_id":"s1","id":"headline","paragraphs":[{"runs":[{"text":"第3見出し（合成）"}]}]})).unwrap();
    assert_eq!(r3["document"]["deck"]["slides"][0]["title"], "第3見出し（合成）");

    let r4 = execute_request(json!({"op":"apply_operations","document":r3["document"],"expected_revision":r3["document"]["revision"],"expected_hash":r3["document"]["hash"],"operations":[
        {"op":"set_rich_text","slide_id":"s1","id":"headline","paragraphs":[{"runs":[{"text":"第4見出し（合成）"}]}]}
    ]})).unwrap();
    assert_eq!(r4["document"]["deck"]["slides"][0]["title"], "第4見出し（合成）");

    let edits = json!([{"op":"replace_text","id":"headline","text":"第5見出し（合成）"}]);
    let preview = execute_request(json!({"op":"preview_slide_revision","document":r4["document"],"expected_revision":r4["document"]["revision"],"expected_hash":r4["document"]["hash"],"slide_id":"s1","edits":edits})).unwrap();
    let r5 = execute_request(json!({"op":"apply_slide_revision","document":r4["document"],"expected_revision":r4["document"]["revision"],"expected_hash":r4["document"]["hash"],"slide_id":"s1","edits":edits,"candidate_hash":preview["candidate_hash"]})).unwrap();
    assert_eq!(r5["document"]["deck"]["slides"][0]["title"], "第5見出し（合成）");

    // 3. Explicit rename sets a custom slide.title (without changing headline), and preflight flags SLIDE_TITLE_MISMATCH (info).
    let renamed = execute_request(json!({"op":"edit_slides","document":r5["document"],"expected_revision":r5["document"]["revision"],"operations":[
        {"op":"rename","slide_id":"s1","title":"別の題名"}
    ]})).unwrap();
    assert_eq!(renamed["document"]["deck"]["slides"][0]["title"], "別の題名");
    let preflight = execute_request(json!({"op":"preflight_presentation","document":renamed["document"]})).unwrap();
    let mismatch = preflight["findings"].as_array().unwrap().iter().find(|f| f["code"] == "SLIDE_TITLE_MISMATCH").expect("expected SLIDE_TITLE_MISMATCH");
    assert_eq!(mismatch["severity"], "info");

    // 4. Formatting-only edit on headline does NOT overwrite the explicitly renamed slide.title.
    let fmt_only = execute_request(json!({"op":"format_text","document":renamed["document"],"expected_revision":renamed["document"]["revision"],"slide_id":"s1","id":"headline","start":0,"end":2,"style":{"italic":true}})).unwrap();
    assert_eq!(fmt_only["document"]["deck"]["slides"][0]["title"], "別の題名");

    // 5. Ordinary (non-guided) slide with an element named "headline" does NOT auto-sync slide.title.
    let plain = execute_request(json!({"op":"create_presentation","id":"plain-107","title":"Plain"})).unwrap();
    let with_hl = execute_request(json!({"op":"apply_operations","document":plain,"expected_revision":0,"expected_hash":plain["hash"],"operations":[
        {"op":"add_elements","slide_id":"slide-1","elements":[{"type":"text","id":"headline","x":64,"y":64,"width":800,"height":60,"text":"Before","font_size":28,"color":"@dk1","bold":true}]}
    ]})).unwrap();
    let plain_edited = execute_request(json!({"op":"replace_text_content","document":with_hl["document"],"expected_revision":with_hl["document"]["revision"],"slide_id":"slide-1","id":"headline","text":"After"})).unwrap();
    assert_eq!(plain_edited["document"]["deck"]["slides"][0]["title"], plain["deck"]["slides"][0]["title"]);
}

#[test]
fn issue108_replace_text_reports_changes_overflow_and_stale_parts_and_supports_skip_and_error() {
    let mut input = issue75_input();
    input["language"] = json!("ja");
    input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"none"});
    input["slides"] = json!([
        {"id":"s1","section":"一覧","headline":"一覧の見出し（合成）","question":"一覧か","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"項目","transition":"次へ",
            "support":[{"clause":"一覧の見出し（合成）","body_paths":["/data/rows/0/label"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"list/icon-rows","title":"一覧","data":{"kind":"icon_rows","rows":[{"label":"見本 A","detail":"説明 A"},{"label":"見本 B","detail":"説明 B"}]}}},
        {"id":"s2","section":"比較","headline":"比較の見出し（合成）","question":"比較か","parent_message":"governing","pattern_id":"native-part","sentence_form":"comparison","parallel_basis":"比較","transition":"終わり",
            "support":[{"clause":"比較の見出し（合成）","body_paths":["/data/panels/0/label"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"contrast/panels","title":"比較","data":{"kind":"comparison_panels","panels":[
                {"label":"見本","items":[{"text":"行 A"}]},
                {"label":"対照","items":[{"text":"行 B"}]}]}}}
    ]);
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue108","input":input})).unwrap();
    let doc = &created["document"];

    // 1. replace_all replaces 3 occurrences, returns replacement_count=3, changes, stale_parts, and TEXT_OVERFLOW warning.
    let long_label = &"見本（合成の長いラベルをここまで足した）".repeat(3);
    let replaced = execute_request(json!({"op":"replace_text","document":doc,"expected_revision":doc["revision"],"options":{
        "search":{"query":"見本","include_notes":false},"replacement":long_label,"replace_all":true
    }})).unwrap();
    assert_eq!(replaced["text_replace"]["replacement_count"], 3);
    assert_eq!(replaced["text_replace"]["changes"].as_array().unwrap().len(), 3);
    assert_eq!(replaced["text_replace"]["stale_parts"].as_array().unwrap().len(), 2);
    let warnings = replaced["render_warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|w| w["code"] == "TEXT_OVERFLOW" && w["page_index"] == 1), "{warnings:?}");
    assert!(warnings.iter().any(|w| w["code"] == "MANAGED_PART_STALE"), "{warnings:?}");

    // 2. on_overflow="error" rejects atomically without modifying the document.
    let err = execute_request(json!({"op":"replace_text","document":doc,"expected_revision":doc["revision"],"options":{
        "search":{"query":"見本","include_notes":false},"replacement":long_label,"replace_all":true,"on_overflow":"error"
    }})).unwrap_err().to_string();
    assert!(err.contains("TEXT_OVERFLOW"), "{err}");

    // 3. skip_managed_parts=true skips matches inside managed parts so parts stay non-stale and update_part still works!
    let skipped = execute_request(json!({"op":"replace_text","document":doc,"expected_revision":doc["revision"],"options":{
        "search":{"query":"見本","include_notes":false},"replacement":"置換後","replace_all":true,"skip_managed_parts":true
    }})).unwrap();
    assert_eq!(skipped["text_replace"]["replacement_count"], 0);
    assert_eq!(skipped["document"]["revision"], doc["revision"]);
    assert!(skipped["document"]["parts"].as_array().unwrap().iter().all(|p| p["stale"] == false));

    // 4. replace_text_content and update_paragraphs also report TEXT_OVERFLOW warnings on edited elements.
    let panel_heading_id = doc["deck"]["slides"][1]["elements"][4]["children"].as_array().unwrap()
        .iter().find(|c| c["text"] == "見本").unwrap()["id"].as_str().unwrap().to_owned();
    let rtc = execute_request(json!({"op":"replace_text_content","document":doc,"expected_revision":doc["revision"],"slide_id":"s2","id":panel_heading_id,"text":long_label})).unwrap();
    assert!(rtc["render_warnings"].as_array().unwrap().iter().any(|w| w["code"] == "TEXT_OVERFLOW" && w["element_id"] == panel_heading_id), "{rtc}");
    assert!(rtc["render_warnings"].as_array().unwrap().iter().any(|w| w["code"] == "MANAGED_PART_STALE"), "{rtc}");
}

/// A guided deck whose first slide draws a list part and whose second draws a chart part; the core describes both (`generated`).
fn issue109_input() -> Value {
    let mut input = issue75_input();
    input["language"] = json!("ja");
    input["authoring"] = json!({"headline_style":"keyword","ledger_notes":"none"});
    input["slides"] = json!([
        {"id":"s1","section":"一覧","headline":"行の見出し（合成）","question":"更新されるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"項目","transition":"次へ",
            "support":[{"clause":"行の見出し（合成）","body_paths":["/data/rows/0/detail"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"list/icon-rows","title":"見本の行","data":{"kind":"icon_rows","rows":[{"label":"項目 A","detail":"古い説明 A"},{"label":"項目 B","detail":"古い説明 B"}]}}},
        {"id":"s2","section":"推移","headline":"推移の見出し（合成）","question":"グラフは更新されるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"推移","transition":"終わり",
            "support":[{"clause":"推移の見出し（合成）","body_paths":["/data/series"],"evidence_ids":["E1"]}],
            "numbers":[
                {"path":"/data/series/0/values/0","value":10,"evidence_id":"E1"},
                {"path":"/data/series/0/values/1","value":20,"evidence_id":"E1"},
                {"path":"/data/series/0/values/2","value":30,"evidence_id":"E1"}
            ],
            "part":{"version":1,"preset":"line-graph/balanced","title":"古いグラフの題","data":{"kind":"chart","categories":["甲","乙","丙"],"series":[{"name":"系列","values":[10,20,30]}],"x_axis":"区分","y_axis":"値"}}}
    ]);
    input
}

#[test]
fn issue109_update_part_rebuilds_guided_alt_text_and_chart_alt_while_preserving_user_alt() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue109","input":issue109_input()})).unwrap();
    let doc = &created["document"];

    // Initial check_accessibility has no chart_alt_missing.
    let initial_a11y = execute_request(json!({"op":"check_accessibility","document":doc})).unwrap();
    assert!(!initial_a11y["issues"].as_array().unwrap().iter().any(|i| i["code"] == "chart_alt_missing"), "{initial_a11y}");

    // 1. update_part on s1 rebuilds the auto-generated root description (old text removed, new text present) and emits PART_ACCESSIBILITY_REBUILT.
    let mut s1_spec = doc["parts"][0]["spec"].clone();
    s1_spec["data"]["rows"][0]["detail"] = json!("新しい説明 A");
    s1_spec["data"]["rows"][1]["detail"] = json!("新しい説明 B");
    let u1 = execute_request(json!({"op":"update_part","document":doc,"expected_revision":doc["revision"],"slide_id":"s1","id":"guided-part-1","spec":s1_spec})).unwrap();
    let s1_alt = u1["document"]["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"]["description"].as_str().unwrap();
    assert!(s1_alt.contains("新しい説明 A") && !s1_alt.contains("古い説明 A"), "{s1_alt}");
    assert!(u1["render_warnings"].as_array().unwrap().iter().any(|w| w["code"] == "PART_ACCESSIBILITY_REBUILT"), "{u1}");

    // 2. update_part on s2 rebuilds both root and chart child alt text under the new chart element ID, with ZERO chart_alt_missing and ZERO false dropped_review!
    let mut s2_spec = doc["parts"][1]["spec"].clone();
    s2_spec["title"] = json!("新しいグラフの題");
    s2_spec["data"]["series"][0]["values"] = json!([40, 50, 60]);
    let u2 = execute_request(json!({"op":"update_part","document":u1["document"],"expected_revision":u1["document"]["revision"],"slide_id":"s2","id":"guided-part-2","spec":s2_spec})).unwrap();
    assert!(u2.get("dropped_review").is_none() || u2["dropped_review"].as_array().unwrap().is_empty(), "chart alt must not be falsely dropped: {u2}");
    let s2_root_alt = &u2["document"]["deck"]["slides"][1]["review"]["accessibility"]["guided-part-2"];
    assert_eq!(s2_root_alt["title"], "新しいグラフの題");
    let new_chart_id = u2["document"]["deck"]["slides"][1]["elements"][4]["children"].as_array().unwrap()
        .iter().find(|c| c["type"] == "chart").unwrap()["id"].as_str().unwrap().to_owned();
    let chart_alt = &u2["document"]["deck"]["slides"][1]["review"]["accessibility"][&new_chart_id];
    assert_eq!(chart_alt["title"], "新しいグラフの題");
    assert!(chart_alt["description"].as_str().unwrap().contains("甲 = 40") && chart_alt["description"].as_str().unwrap().contains("丙 = 60"), "{chart_alt}");
    let a11y_after = execute_request(json!({"op":"check_accessibility","document":u2["document"]})).unwrap();
    assert!(!a11y_after["issues"].as_array().unwrap().iter().any(|i| i["code"] == "chart_alt_missing"), "{a11y_after}");

    // 3. Explicit user-authored set_accessibility is preserved on the root and rehomed onto the new chart element ID!
    let custom_root = execute_request(json!({"op":"set_accessibility","document":u2["document"],"expected_revision":u2["document"]["revision"],"slide_id":"s1","element_id":"guided-part-1","metadata":{"title":"手動タイトル","description":"利用者が書いた説明"}})).unwrap();
    let custom_chart = execute_request(json!({"op":"set_accessibility","document":custom_root["document"],"expected_revision":custom_root["document"]["revision"],"slide_id":"s2","element_id":new_chart_id,"metadata":{"title":"手動グラフ","description":"利用者が書いたグラフ説明"}})).unwrap();
    s1_spec["data"]["rows"][0]["detail"] = json!("さらに新しい説明 A");
    let u3 = execute_request(json!({"op":"update_part","document":custom_chart["document"],"expected_revision":custom_chart["document"]["revision"],"slide_id":"s1","id":"guided-part-1","spec":s1_spec})).unwrap();
    assert_eq!(u3["document"]["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"]["description"], "利用者が書いた説明");
    s2_spec["data"]["series"][0]["values"] = json!([70, 80, 90]);
    let u4 = execute_request(json!({"op":"update_part","document":u3["document"],"expected_revision":u3["document"]["revision"],"slide_id":"s2","id":"guided-part-2","spec":s2_spec})).unwrap();
    let third_chart_id = u4["document"]["deck"]["slides"][1]["elements"][4]["children"].as_array().unwrap()
        .iter().find(|c| c["type"] == "chart").unwrap()["id"].as_str().unwrap().to_owned();
    assert_ne!(third_chart_id, new_chart_id);
    assert_eq!(u4["document"]["deck"]["slides"][1]["review"]["accessibility"][&third_chart_id]["description"], "利用者が書いたグラフ説明");
    assert!(u4["render_warnings"].as_array().unwrap().iter().any(|w| w["code"] == "PART_ACCESSIBILITY_REHOMED"), "{u4}");

    // 4. After PPTX export and reopen (where `generated` flag is not stored in OOXML), auto-generated alt text is STILL recognized and rebuilt on update_part!
    let exported = execute_request(json!({"op":"export_presentation","document":u2["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"issue109-reopen","base64":exported["base64"]})).unwrap();
    s1_spec["data"]["rows"][0]["detail"] = json!("再読込後の説明 A");
    let u5 = execute_request(json!({"op":"update_part","document":reopened["document"],"expected_revision":0,"slide_id":"s1","id":"guided-part-1","spec":s1_spec})).unwrap();
    let reopened_alt = u5["document"]["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"]["description"].as_str().unwrap();
    assert!(reopened_alt.contains("再読込後の説明 A") && !reopened_alt.contains("新しい説明 A"), "{reopened_alt}");
}

#[test]
fn issue125_a_client_write_keeps_generated_only_on_the_descriptions_that_it_leaves_as_they_were() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue125","input":issue109_input()})).unwrap();
    let doc = created["document"].clone();
    let entry = |document: &Value, slide: usize, id: &str| document["deck"]["slides"][slide]["review"]["accessibility"][id].clone();
    let chart_id = doc["deck"]["slides"][1]["elements"][4]["children"].as_array().unwrap()
        .iter().find(|c| c["type"] == "chart").unwrap()["id"].as_str().unwrap().to_owned();
    let root = entry(&doc, 0, "guided-part-1");
    assert_eq!(root["generated"], true, "{root}");
    assert_eq!(entry(&doc, 1, &chart_id)["generated"], true);
    let transaction = |document: &Value, operations: Value| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}})).unwrap();

    // 1. The deck as the document holds it (what MCP get_deck returns), sent back unchanged: nothing changes.
    let same = transaction(&doc, json!([{"op":"replace","path":"/deck","value":doc["deck"]}]));
    assert_eq!((&same["document"]["revision"], &same["document"]["hash"]), (&doc["revision"], &doc["hash"]));

    // 2. One description changed in the whole deck is the user's; the descriptions that the write left as they were stay the core's.
    let mut deck = doc["deck"].clone();
    deck["slides"][0]["review"]["accessibility"]["guided-part-1"]["description"] = json!("利用者が書いた説明");
    let edited = transaction(&doc, json!([{"op":"replace","path":"/deck","value":deck}]));
    assert_eq!(entry(&edited["document"], 0, "guided-part-1"), json!({"title":root["title"],"description":"利用者が書いた説明"}));
    assert_eq!(entry(&edited["document"], 1, &chart_id), entry(&doc, 1, &chart_id));

    // 3. update_part keeps the user's description instead of writing it again; Undo gives the core's description back with its mark.
    let mut spec = doc["parts"][0]["spec"].clone();
    spec["data"]["rows"][0]["detail"] = json!("新しい説明 A");
    let updated = execute_request(json!({"op":"update_part","document":edited["document"],"expected_revision":edited["document"]["revision"],"slide_id":"s1","id":"guided-part-1","spec":spec})).unwrap();
    assert_eq!(entry(&updated["document"], 0, "guided-part-1")["description"], "利用者が書いた説明");
    let undone = execute_request(json!({"op":"undo_transaction","document":edited["document"],"expected_revision":edited["document"]["revision"],"receipt":edited["receipt"]})).unwrap();
    assert_eq!(entry(&undone["document"], 0, "guided-part-1"), root);

    // 4. A patch of one field, and a new entry that the client marks as the core's: both are the user's.
    let plain = doc["deck"]["slides"][0]["elements"].as_array().unwrap().iter().map(|element| element["id"].as_str().unwrap().to_owned())
        .find(|id| entry(&doc, 0, id).is_null()).unwrap();
    let patched = transaction(&doc, json!([
        {"op":"replace","path":format!("/deck/slides/1/review/accessibility/{chart_id}/description"),"value":"利用者が書いたグラフの説明"},
        {"op":"add","path":format!("/deck/slides/0/review/accessibility/{plain}"),"value":{"description":"利用者が書いた見出しの説明","generated":true}}
    ]));
    assert_eq!(entry(&patched["document"], 1, &chart_id).get("generated"), None);
    assert_eq!(entry(&patched["document"], 0, &plain), json!({"description":"利用者が書いた見出しの説明"}));
    assert_eq!(entry(&patched["document"], 0, "guided-part-1"), root);

    // 5. set_accessibility and its apply_operations variant: the core's description sent back as it is changes nothing; changed, it is the user's.
    let chart = entry(&doc, 1, &chart_id);
    let unchanged = execute_request(json!({"op":"set_accessibility","document":doc,"expected_revision":doc["revision"],"slide_id":"s2","element_id":chart_id,"metadata":chart})).unwrap();
    assert_eq!(unchanged["document"]["hash"], doc["hash"]);
    let mut renamed = chart.clone();
    renamed["title"] = json!("利用者が書いたグラフの題");
    let set = execute_request(json!({"op":"set_accessibility","document":doc,"expected_revision":doc["revision"],"slide_id":"s2","element_id":chart_id,"metadata":renamed})).unwrap();
    let batch = execute_request(json!({"op":"apply_operations","document":doc,"expected_revision":doc["revision"],"expected_hash":doc["hash"],"operations":[{"op":"set_accessibility","slide_id":"s2","element_id":chart_id,"metadata":renamed}]})).unwrap();
    for result in [&set, &batch] {
        assert_eq!(entry(&result["document"], 1, &chart_id), json!({"title":"利用者が書いたグラフの題","description":chart["description"]}));
    }

    // 6. The core's own steps keep what their part updates write: a slide revision that updates the part rebuilds the core's description.
    let edits = json!([{"op":"update_part","id":"guided-part-1","spec":spec}]);
    let preview = execute_request(json!({"op":"preview_slide_revision","document":doc,"expected_revision":doc["revision"],"expected_hash":doc["hash"],"slide_id":"s1","edits":edits})).unwrap();
    let revised = execute_request(json!({"op":"apply_slide_revision","document":doc,"expected_revision":doc["revision"],"expected_hash":doc["hash"],"slide_id":"s1","edits":edits,"candidate_hash":preview["candidate_hash"]})).unwrap();
    let rebuilt = entry(&revised["document"], 0, "guided-part-1");
    assert_eq!(rebuilt["generated"], true, "{rebuilt}");
    assert!(rebuilt["description"].as_str().unwrap().contains("新しい説明 A"), "{rebuilt}");
}

/// PR #126 review: a description that a client writes back to the core's text is still the user's, so `update_part` keeps it. Only
/// opening a presentation, whose PPTX does not store the mark, tells the core's descriptions by their text.
#[test]
fn pr126_a_description_written_back_to_the_core_text_stays_the_users_and_opening_restores_the_mark_of_the_core_text() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"pr126","input":issue109_input()})).unwrap();
    let doc = created["document"].clone();
    let entry = |document: &Value, slide: usize, id: &str| document["deck"]["slides"][slide]["review"]["accessibility"][id].clone();
    let chart_of = |document: &Value| document["deck"]["slides"][1]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-2").unwrap()["children"]
        .as_array().unwrap().iter().find(|child| child["type"] == "chart").unwrap()["id"].as_str().unwrap().to_owned();
    let chart_id = chart_of(&doc);
    let (root, chart) = (entry(&doc, 0, "guided-part-1"), entry(&doc, 1, &chart_id));
    assert_eq!((&root["generated"], &chart["generated"]), (&json!(true), &json!(true)));
    let unmarked = |metadata: &Value| { let mut metadata = metadata.clone(); metadata.as_object_mut().unwrap().remove("generated"); metadata };
    let set = |document: &Value, metadata: Value| execute_request(json!({"op":"set_accessibility","document":document,"expected_revision":document["revision"],"slide_id":"s1","element_id":"guided-part-1","metadata":metadata})).unwrap()["document"].clone();
    let path = format!("/deck/slides/1/review/accessibility/{chart_id}/description");
    let transaction = |document: &Value, value: &Value| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":path,"value":value}]}})).unwrap()["document"].clone();
    let update = |document: &Value, slide: &str, id: &str, spec: &Value| execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":slide,"id":id,"spec":spec})).unwrap();
    let codes = |result: &Value| result["render_warnings"].as_array().into_iter().flatten().map(|warning| warning["code"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let mut s1_spec = doc["parts"][0]["spec"].clone();
    s1_spec["data"]["rows"][0]["detail"] = json!("新しい説明 A");
    let mut s2_spec = doc["parts"][1]["spec"].clone();
    s2_spec["data"]["series"][0]["values"] = json!([40, 50, 60]);

    // 1. The user changes both descriptions and then writes the core's text back, without the mark as MCP set_accessibility sends it:
    // set_accessibility for the root, a transaction for the chart. Both are the user's now.
    let changed = transaction(&set(&doc, json!({"title":root["title"],"description":"利用者が書いた説明"})), &json!("利用者が書いたグラフの説明"));
    let reverted = transaction(&set(&changed, unmarked(&root)), &chart["description"]);
    assert_eq!((entry(&reverted, 0, "guided-part-1"), entry(&reverted, 1, &chart_id)), (unmarked(&root), unmarked(&chart)));

    // 2. update_part keeps both: the root's text stays, and the chart's moves to the chart drawn again.
    let u1 = update(&reverted, "s1", "guided-part-1", &s1_spec);
    assert_eq!(entry(&u1["document"], 0, "guided-part-1"), unmarked(&root));
    assert!(!codes(&u1).contains(&"PART_ACCESSIBILITY_REBUILT".to_owned()), "{u1}");
    let u2 = update(&u1["document"], "s2", "guided-part-2", &s2_spec);
    let rehomed = chart_of(&u2["document"]);
    assert_ne!(rehomed, chart_id);
    assert_eq!(entry(&u2["document"], 1, &rehomed), unmarked(&chart));
    assert!(codes(&u2).contains(&"PART_ACCESSIBILITY_REHOMED".to_owned()) && !codes(&u2).contains(&"PART_ACCESSIBILITY_REBUILT".to_owned()), "{u2}");

    // 3. Opening a PPTX gives the mark back to each description that is the core's text, and not to the user's text.
    let reopen = |document: &Value, id: &str| {
        let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        execute_request(json!({"op":"open_presentation","id":id,"base64":exported["base64"]})).unwrap()["document"].clone()
    };
    let core = reopen(&doc, "pr126-core");
    assert_eq!((entry(&core, 0, "guided-part-1"), entry(&core, 1, &chart_of(&core))), (root.clone(), chart.clone()));
    let user = reopen(&changed, "pr126-user");
    assert_eq!(entry(&user, 0, "guided-part-1"), json!({"title":root["title"],"description":"利用者が書いた説明"}));
    assert_eq!(entry(&user, 1, &chart_of(&user)), json!({"title":chart["title"],"description":"利用者が書いたグラフの説明"}));

    // 4. After opening, update_part writes the core's descriptions again and keeps the user's.
    let rebuilt = update(&core, "s2", "guided-part-2", &s2_spec);
    let chart_rebuilt = entry(&rebuilt["document"], 1, &chart_of(&rebuilt["document"]));
    assert_eq!(chart_rebuilt["generated"], true, "{chart_rebuilt}");
    assert!(chart_rebuilt["description"].as_str().unwrap().contains("甲 = 40"), "{chart_rebuilt}");
    let kept = update(&update(&user, "s1", "guided-part-1", &s1_spec)["document"], "s2", "guided-part-2", &s2_spec);
    assert_eq!(entry(&kept["document"], 0, "guided-part-1")["description"], "利用者が書いた説明");
    assert_eq!(entry(&kept["document"], 1, &chart_of(&kept["document"]))["description"], "利用者が書いたグラフの説明");
}

/// PR #126 review: the PPTX does not store the marks that opening gives back, so they are not an edit of the file. A signed or
/// edit-protected guided PPTX opens with them and exports its own bytes unchanged, while a changed description is still refused.
#[test]
fn pr126_restored_marks_are_not_an_edit_of_a_signed_or_protected_guided_pptx() {
    use aislide_core::package::Package;
    use base64::{Engine, engine::general_purpose::STANDARD};
    let created = execute_request(json!({"op":"create_guided_presentation","id":"pr126-protected","input":issue109_input()})).unwrap();
    let root = created["document"]["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"].clone();
    assert_eq!(root["generated"], true, "{root}");
    let exported = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap();
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    for (kind, content_type, payload) in [
        ("signature", "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml", "<ds:Signature xmlns:ds='http://www.w3.org/2000/09/xmldsig#'/>"),
        ("edit-protection", "application/xml", "<p:modifyVerifier xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main'/>"),
    ] {
        let mut parts = package.parts().clone();
        parts.insert("docProps/guard.xml".into(), payload.as_bytes().to_vec());
        let types = package.text("[Content_Types].xml").unwrap().replace("</Types>", &format!("<Override PartName='/docProps/guard.xml' ContentType='{content_type}'/></Types>"));
        parts.insert("[Content_Types].xml".into(), types.into_bytes());
        let bytes = Package::from_parts(parts).unwrap().save().unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"pr126-protected-native","base64":STANDARD.encode(&bytes)}))
            .unwrap_or_else(|error| panic!("{kind}: an unchanged protected guided PPTX must open: {error}"))["document"].clone();
        assert_eq!(opened["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"], root, "{kind}");
        let saved = execute_request(json!({"op":"export_presentation","document":opened})).unwrap_or_else(|error| panic!("{kind}: {error}"));
        assert_eq!(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap(), bytes, "{kind}");
        let changed = execute_request(json!({"op":"set_accessibility","document":opened,"expected_revision":opened["revision"],"slide_id":"s1","element_id":"guided-part-1","metadata":{"title":root["title"],"description":"利用者が書いた説明"}}))
            .and_then(|changed| execute_request(json!({"op":"export_presentation","document":changed["document"]})));
        let error = match changed { Ok(_) => panic!("{kind}: a changed description of a protected PPTX was written"), Err(error) => error.to_string() };
        assert!(error.contains("native editing rejected"), "{kind}: {error}");
    }
}

fn guided_pages(count: usize, authoring: Value) -> Value {
    let mut input = authoring_brief("status-report");
    if !authoring.is_null() { input["authoring"] = authoring; }
    let first = input["slides"][0].clone();
    input["slides"] = (0..count).map(|index| { let mut slide = first.clone(); slide["id"] = json!(format!("p{}", index + 1)); slide }).collect();
    input
}

fn preflight(document: &Value, options: Value) -> Value {
    execute_request(json!({"op":"preflight_presentation","document":document,"options":options})).unwrap()
}

fn findings_of(report: &Value, code: &str, element: &str) -> Vec<Value> {
    report["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == code && finding["element_ids"] == json!([element])).cloned().collect()
}

/// Issue #146: the source line and page number that guided creation draws at a fixed size are one finding each for all the selected
/// pages, as the findings about a template's own text are; a source line that the author resized is checked on its own page.
#[test]
fn issue146_fixed_guided_annotations_are_one_finding_for_all_the_selected_pages() {
    let document = execute_request(json!({"op":"create_guided_presentation","id":"issue146","input":guided_pages(8, Value::Null)})).unwrap()["document"].clone();
    let slide_ids: Vec<String> = (1..=8).map(|index| format!("p{index}")).collect();
    let report = preflight(&document, json!({"include_preview_notices":false}));
    for (element, role) in [("source", "source line"), ("page", "page number")] {
        let findings = findings_of(&report, "SMALL_TEXT", element);
        assert_eq!(findings.len(), 1, "{element}: {findings:?}");
        assert_eq!(findings[0]["severity"], "info");
        assert_eq!(findings[0]["affected_page_indices"], json!([0, 1, 2, 3, 4, 5, 6, 7]));
        assert_eq!(findings[0]["affected_slide_ids"], json!(slide_ids));
        assert_eq!((&findings[0]["page_index"], &findings[0]["slide_id"], &findings[0]["scopes"]), (&json!(0), &json!("p1"), &json!(["slide"])));
        assert!(findings[0]["message"].as_str().unwrap().starts_with(&format!("Guided creation draws this {role} at a fixed 12px")), "{}", findings[0]);
    }
    let guided: Vec<_> = report["findings"].as_array().unwrap().iter().filter(|finding| finding["message"].as_str().unwrap().starts_with("Guided creation draws this")).collect();
    assert_eq!(guided.len(), 2, "8 pages give 2 findings, not 16: {guided:?}");

    // Only the selected pages are listed, and the finding is reported on the first of them.
    let report = preflight(&document, json!({"page_indices":[2, 5]}));
    for element in ["source", "page"] {
        let findings = findings_of(&report, "SMALL_TEXT", element);
        assert_eq!(findings.len(), 1, "{element}: {findings:?}");
        assert_eq!((&findings[0]["affected_page_indices"], &findings[0]["affected_slide_ids"], &findings[0]["page_index"], &findings[0]["slide_id"]), (&json!([2, 5]), &json!(["p3", "p6"]), &json!(2), &json!("p3")));
    }

    // A source line that the author resized is ordinary text again: below the floor it is a warning on its own page, and the
    // finding for the fixed source lines no longer lists that page. The page numbers are still one finding for every page.
    let resize = |size: u32| execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
        "operations":[{"op":"set_text_style","slide_id":"p3","ids":["source"],"style":{"font_size":size}}]})).unwrap()["document"].clone();
    let others = json!([0, 1, 3, 4, 5, 6, 7]);
    let report = preflight(&resize(14), json!({}));
    let findings = findings_of(&report, "SMALL_TEXT", "source");
    assert_eq!(findings.len(), 2, "{findings:?}");
    let (fixed, own) = (findings.iter().find(|finding| finding["severity"] == "info").unwrap(), findings.iter().find(|finding| finding["severity"] == "warning").unwrap());
    assert_eq!(fixed["affected_page_indices"], others);
    assert_eq!((&own["affected_page_indices"], &own["affected_slide_ids"], &own["page_index"]), (&json!([2]), &json!(["p3"]), &json!(2)));
    assert!(own["message"].as_str().unwrap().starts_with("Effective font is 14.0px"), "{own}");
    assert_eq!(findings_of(&report, "SMALL_TEXT", "page")[0]["affected_page_indices"], json!([0, 1, 2, 3, 4, 5, 6, 7]));
    let report = preflight(&resize(20), json!({}));
    let findings = findings_of(&report, "SMALL_TEXT", "source");
    assert_eq!(findings.len(), 1, "a source line at or above the floor is not reported: {findings:?}");
    assert_eq!(findings[0]["affected_page_indices"], others);
}

fn section_label(document: &Value) -> Value {
    document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "section").unwrap().clone()
}

fn section_frame(document: &Value) -> [f64; 5] {
    let label = section_label(document);
    ["x", "y", "width", "height", "font_size"].map(|field| label[field].as_f64().unwrap())
}

/// Issue #142: with a body floor above 18px (projection), guided creation draws the section label at the floor, so a preflight at the
/// same floor has nothing to report for it. An 18px-or-lower floor changes nothing.
#[test]
fn issue142_the_section_label_is_drawn_at_a_body_floor_above_18px() {
    let create = |profile: &str, authoring: Value| {
        let mut input = authoring_brief(profile);
        if !authoring.is_null() { input["authoring"] = authoring; }
        execute_request(json!({"op":"create_guided_presentation","id":"issue142","input":input})).map(|created| created["document"].clone())
    };
    for (profile, authoring) in [("status-report", Value::Null), ("status-report", json!({})), ("status-report", json!({"context":"reading"})), ("status-report", json!({"body_font_min":18})), ("status-report", json!({"body_font_min":12})), ("event-talk", Value::Null)] {
        let document = create(profile, authoring.clone()).unwrap();
        assert_eq!(section_frame(&document), [64.0, 24.0, 1152.0, 28.0, 18.0], "{profile} {authoring}: an 18px-or-lower floor leaves the label as it was");
    }
    for (profile, authoring) in [("status-report", json!({"context":"projection"})), ("event-talk", json!({})), ("status-report", json!({"body_font_min":24}))] {
        let document = create(profile, authoring.clone()).unwrap();
        assert_eq!(section_frame(&document), [64.0, 24.0, 1152.0, 28.0, 24.0], "{profile} {authoring}: one 24px line fits the frame the label already has");
        assert_eq!((&section_label(&document)["bold"], &section_label(&document)["color"]), (&json!(true), &json!("@accent1")));
        let report = preflight(&document, json!({"page_indices":[0],"min_font_size":24}));
        let about_section: Vec<_> = report["findings"].as_array().unwrap().iter().filter(|finding| finding["element_ids"].as_array().unwrap().contains(&json!("section"))).collect();
        assert!(about_section.is_empty(), "{profile} {authoring}: {about_section:?}");
        for element in ["source", "page"] { assert_eq!(findings_of(&report, "SMALL_TEXT", element)[0]["severity"], "info", "{element}"); }
    }
    // The label follows the floor only while it fits above the headline and stays smaller than it: at most three quarters of the
    // headline size, and at most 34px. Its frame grows upwards and ends above the headline.
    for (authoring, size) in [
        (json!({"body_font_min":20}), 20.0),
        (json!({"context":"projection","body_font_min":30}), 30.0),
        (json!({"body_font_min":30}), 25.0),
        (json!({"body_font_min":32,"headline_font_size":28}), 21.0),
        (json!({"body_font_min":36,"headline_font_size":64}), 34.0),
    ] {
        let mut input = authoring_brief("status-report");
        input["authoring"] = authoring.clone();
        // The title of the part does not fit a slide at a 36px floor; the label is what is checked here, so the part goes without one.
        if size == 34.0 { input["slides"][0]["part"] = json!({"version":1,"preset":"list-horizontal/balanced","title":"","data":{"kind":"items","items":[{"label":"Check","detail":"Review"},{"label":"Act","detail":"Proceed"}]}}); }
        let document = execute_request(json!({"op":"create_guided_presentation","id":"issue142","input":input})).unwrap_or_else(|error| panic!("{authoring}: {error}"))["document"].clone();
        let [x, y, width, height, font_size] = section_frame(&document);
        assert_eq!(font_size, size, "{authoring}");
        assert_eq!((x, width), (64.0, 1152.0), "{authoring}");
        assert!(height >= font_size * 1.15 && y >= 16.0 && y + height <= 56.0, "{authoring}: one line fits between the top margin and the headline: y {y}, height {height}");
        let headline = document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "headline").unwrap().clone();
        assert!(font_size < headline["font_size"].as_f64().unwrap() && y + height < headline["y"].as_f64().unwrap(), "{authoring}: {headline}");
        let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
        assert!(measured["measurements"].as_array().unwrap().iter().filter(|entry| entry["element_id"] == "section").all(|entry| entry["overflow"] == false), "{authoring}: {measured}");
    }
}

fn issue144_input(authoring: Value) -> Value {
    json!({"version":1,"profile_id":"technical-explainer","title":"合成の再現","audience":"検証者","purpose":"before-after/shift の余白の所見を再現する","governing_message":"変更前の項目と変更後の列の対応","language":"ja",
        "authoring":authoring,
        "evidence":[{"id":"synthetic","kind":"assumption","label":"合成データ","reference":"合成データ","statement":"再現のための合成の対応表"}],
        "slides":[{"id":"s1","section":"合成","headline":"変更前の項目と変更後の列の対応","sentence_form":"explanation","pattern_id":"native-part","question":"どの項目がどの列になるか","parent_message":"governing","transition":"おわり","parallel_basis":"項目の並び",
            "support":[{"clause":"変更前の項目と変更後の列の対応","body_paths":["/data/rows/0/to","/data/rows/1/to"],"evidence_ids":["synthetic"]}],
            "part":{"version":1,"preset":"before-after/shift","title":"対応の一覧","data":{"kind":"shift_rows","from_label":"変更前","to_label":"変更後","rows":[
                {"from":"項目アルファ","to":"列アルファ","caption":"そのまま入れる","detail":"合成の説明の文です"},
                {"from":"項目ベータ","to":"列ベータ","caption":"必ず入れる","detail":"合成の説明の文です"},
                {"from":"項目ガンマ","to":"列ガンマ","caption":"そのまま入れる","detail":"合成の説明の文です"},
                {"from":"項目デルタ","to":"列デルタ","caption":"そのまま入れる","detail":"合成の説明の文です"},
                {"from":"項目イプシロン","to":"列イプシロン","caption":"任意","detail":"合成の説明の文です"}]}}}]})
}

fn padding_codes(document: &Value) -> Vec<Value> {
    preflight(document, json!({"page_indices":[0],"include_preview_notices":false}))["findings"].as_array().unwrap().iter()
        .filter(|finding| ["CONTAINER_PADDING", "GRAPH_NODE_PADDING"].contains(&finding["code"].as_str().unwrap())).cloned().collect()
}

// The text-bearing cards that preflight's CONTAINER_PADDING checks, with the smallest side of their padding.
fn card_paddings(element: &Value, output: &mut Vec<(String, f64)>) {
    if element["type"] == "shape" && ["rect", "roundRect"].contains(&element["preset"].as_str().unwrap_or("")) && !element["text"].as_str().unwrap_or("").trim().is_empty()
        && element["width"].as_f64().unwrap() >= 100.0 && element["height"].as_f64().unwrap() >= 60.0 && (element["fill"] != "none" || element["stroke_width"].as_f64().unwrap_or(0.0) > 0.0) {
        let padding = &element["format"]["padding"];
        output.push((element["id"].as_str().unwrap().to_owned(), ["left", "right", "top", "bottom"].iter().map(|side| padding[side].as_f64().unwrap_or(0.0)).fold(f64::INFINITY, f64::min)));
    }
    for child in element["children"].as_array().into_iter().flatten() { card_paddings(child, output); }
}

/// Issue #144: fitting a part into the body frame scaled the 8px top and bottom padding of the rows of before-after/shift to 7.39px,
/// and the core's own preflight reported CONTAINER_PADDING twice per row. The floor comes back after the fit, and after update_part.
#[test]
fn issue144_guided_shift_rows_keep_the_padding_floor_after_the_part_is_fitted() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue144","input":issue144_input(json!({"context":"reading","font_family":"Yu Gothic","headline_style":"keyword","ledger_notes":"none"}))})).unwrap();
    let document = &created["document"];
    let part = |document: &Value| document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-1").unwrap().clone();
    assert!(part(document)["height"].as_f64().unwrap() < 512.0, "the part is scaled into the body frame: {}", part(document)["height"]);
    let check = |document: &Value, context: &str| {
        let mut cards = Vec::new();
        card_paddings(&part(document), &mut cards);
        assert_eq!(cards.len(), 10, "{context}: the before and after boxes of five rows: {cards:?}");
        assert!(cards.iter().all(|(_, padding)| *padding >= 8.0), "{context}: {cards:?}");
        assert_eq!(padding_codes(document), Vec::<Value>::new(), "{context}");
    };
    check(document, "created");
    let mut spec = document["parts"][0]["spec"].clone();
    spec["data"]["rows"][4]["caption"] = json!("あとで決める");
    let updated = execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"s1","id":"guided-part-1","spec":spec})).unwrap();
    check(&updated["document"], "after update_part");
}

/// The indents of a part get smaller with its text when guided creation fits it to the slide, and by no more than the text does: a text that the body floor
/// brings back to its old size, or beyond it, keeps them.
#[test]
fn an_indent_follows_the_text_size_that_the_body_floor_leaves() {
    let bullets = |part: &Value| -> Vec<[f64; 3]> {
        part["children"].as_array().unwrap().iter().flat_map(|child| child["format"]["paragraphs"].as_array().into_iter().flatten()).filter(|paragraph| paragraph["bullet"] == "bullet")
            .map(|paragraph| [&paragraph["margin_left"], &paragraph["indent"], &paragraph["runs"][0]["style"]["font_size"]].map(|value| value.as_f64().unwrap())).collect()
    };
    // The points of a roadmap are drawn at 16px. Those of a SWOT have at most 22px, and at least a size that stays above 12px here.
    for (preset, floor, drawn) in [("flow/roadmap", 12.0, Some(16.0)), ("flow/roadmap", 15.0, Some(16.0)), ("flow/roadmap", 16.0, Some(16.0)), ("matrix/swot", 12.0, None), ("matrix/swot", 24.0, None)] {
        let mut input = catalog_brief(preset);
        input["authoring"] = json!({"body_font_min":floor});
        let created = execute_request(json!({"op":"create_guided_presentation","id":"indents","input":input})).unwrap_or_else(|error| panic!("{preset} {floor}: {error}"));
        let part = &created["document"]["deck"]["slides"][0]["elements"][4];
        let fit = (part["width"].as_f64().unwrap() / 1152.0).min(part["height"].as_f64().unwrap() / 512.0);
        assert!(fit < 15.0 / 16.0, "{preset} {floor}: the part gets smaller: {fit}");
        let factor = match drawn { Some(size) => fit.max(floor / size), None if floor == 24.0 => 1.0, None => fit };
        let found = bullets(part);
        assert!(found.len() >= 4, "{preset} {floor}: {found:?}");
        for [margin, indent, size] in found {
            assert_eq!([margin, indent], [(171450.0 * factor).round(), -(171450.0 * factor).round()], "{preset} {floor}: {size}px");
            if let Some(drawn) = drawn { assert!((size - drawn * factor).abs() < 1e-6, "{preset} {floor}: {size}px"); } else { assert!(if floor == 24.0 { size == floor } else { size > floor }, "{preset} {floor}: {size}px"); }
        }
    }
}

// Catalog examples that guided creation rejects in a context because their text does not fit the slide at that context's sizes ("does
// not fit on the finished slide"), so there is no slide to check. That is not about padding: the examples are written for the 1152x512
// part canvas at the preset's own sizes, and a 24px floor is more than small-label diagrams and dense cards hold on a slide. The chart
// presets lay their texts out at the size of the context and are not listed. Since issue #140 the step boxes of flow/swimlane and the time pill of list/agenda follow the raised text: the swimlane example
// is created in the reading context and the agenda example in both, while the 24px of projection is still more than the decision
// diamond and the event ellipses of the swimlane example hold in three lanes. An example is skipped only when it is listed here and
// rejected for that reason; a listed example that is created is checked like the others.
const ISSUE144_READING_OVERFLOW: &[&str] = &["venn/focus", "matrix/risk", "correlation/c4-container"];
const ISSUE144_PROJECTION_OVERFLOW: &[&str] = &[
    "horizontal-bar-graph/bullet", "water-fall/variance", "map/balanced", "map/focus", "map/labeled", "puzzle/balanced", "puzzle/focus", "puzzle/labeled",
    "radiation/balanced", "radiation/labeled", "venn/balanced", "venn/focus", "venn/labeled", "step/balanced", "step/focus", "step/labeled", "contrast/panels", "list-horizontal/icon-cards",
    "before-after/shift", "flow/cards", "list-enumeration/screenshot-callouts", "flow/roadmap", "matrix/raci", "matrix/risk", "tree/fishbone", "flow/swimlane", "flow/journey", "correlation/c4-container",
];

fn issue144_catalog_padding(context: &str, authoring: impl Fn(&str) -> Value, overflowing: &[&str]) {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let presets: Vec<String> = catalog["presets"].as_array().unwrap().iter().map(|entry| entry["id"].as_str().unwrap().to_owned()).collect();
    assert!(presets.len() > 60, "{}", presets.len());
    let (mut problems, mut checked, mut skipped) = (Vec::new(), 0, Vec::new());
    for preset in &presets {
        let mut input = catalog_brief(preset);
        let authoring = authoring(preset);
        if !authoring.is_null() { input["authoring"] = authoring; }
        let created = match execute_request(json!({"op":"create_guided_presentation","id":"issue144-catalog","input":input})) {
            Ok(created) => created,
            Err(error) if overflowing.contains(&preset.as_str()) && error.to_string().contains("does not fit on the finished slide") => { skipped.push(preset.as_str()); continue; }
            Err(error) => { problems.push(format!("{preset}: not created: {error}")); continue; }
        };
        checked += 1;
        let document = &created["document"];
        let found = padding_codes(document);
        if !found.is_empty() { problems.push(format!("{preset} created: {found:?}")); }
        let spec = document["parts"][0]["spec"].clone();
        let update = |document: &Value, spec: &Value| execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"evidence-slide","id":"guided-part-1","spec":spec}));
        // Issue #155: the definition that the part has changes nothing.
        match update(document, &spec) {
            Ok(unchanged) if unchanged["document"] == *document && unchanged["receipt"].is_null() => {}
            Ok(_) => problems.push(format!("{preset}: an unchanged definition changed the document")),
            Err(error) => problems.push(format!("{preset}: unchanged definition: {error}")),
        }
        // Drawn again, for another title and then for the one that it had, the part is what creation drew: with the text sizes of the context
        // (issues #148 and #155), and without the scaled padding. A diagram also reports its nodes in the response.
        let mut renamed = spec.clone();
        renamed["title"] = json!("T");
        match update(document, &renamed).and_then(|renamed| update(&renamed["document"], &spec)) {
            Ok(updated) => {
                let part = |document: &Value| document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-1").unwrap().clone();
                let (before, after) = (part(document), part(&updated["document"]));
                if before != after {
                    let changed = before["children"].as_array().into_iter().flatten().zip(after["children"].as_array().into_iter().flatten()).find(|(before, after)| before != after);
                    problems.push(format!("{preset}: update_part does not draw what creation drew: {changed:?}"));
                }
                let found = padding_codes(&updated["document"]);
                if !found.is_empty() { problems.push(format!("{preset} after update_part: {found:?}")); }
                let nodes: Vec<_> = updated["diagnostics"]["findings"].as_array().into_iter().flatten().filter(|finding| finding["code"] == "GRAPH_NODE_PADDING").collect();
                if !nodes.is_empty() { problems.push(format!("{preset} after update_part: {nodes:?}")); }
            }
            Err(error) => problems.push(format!("{preset}: update_part: {error}")),
        }
    }
    assert!(problems.is_empty(), "{context}: {} presets checked, skipped {skipped:?}\n{}", checked, problems.join("\n"));
    assert!(checked > 0 && checked + skipped.len() == presets.len(), "{context}: {checked} checked, {} skipped", skipped.len());
}

/// Issue #144, request 3: no catalog preset that guided creation fits into the body frame gets a padding warning from the core's own
/// preflight, and none comes back with `update_part`: here with the typography of an input without settings. `ledger_notes:"none"`
/// keeps that typography and keeps the images of the examples out of the notes, which would not hold them.
#[test]
fn issue144_no_catalog_preset_gets_a_padding_warning_from_guided_creation() {
    issue144_catalog_padding("legacy", |_| json!({"ledger_notes":"none"}), &[]);
}

/// The same in the reading context (a 16px body floor).
#[test]
fn issue144_no_catalog_preset_gets_a_padding_warning_in_the_reading_context() {
    issue144_catalog_padding("reading", |_| json!({"context":"reading","ledger_notes":"none"}), ISSUE144_READING_OVERFLOW);
}

/// The same in the projection context (a 24px body floor), for the examples that fit a slide there.
#[test]
fn issue144_no_catalog_preset_gets_a_padding_warning_in_the_projection_context() {
    issue144_catalog_padding("projection", |_| json!({"context":"projection","ledger_notes":"none"}), ISSUE144_PROJECTION_OVERFLOW);
}

// The reproduction of issue #138: nodes `c` and `d` and edges `e1` and `e2` have no label.
fn issue138_graph() -> Value {
    json!({"version":1,"title":"つながり","show_title":false,
        "nodes":[
            {"id":"a","label":"利用者","x":40,"y":40,"width":200,"height":80},
            {"id":"b","label":"アプリ","x":640,"y":40,"width":200,"height":80},
            {"id":"c","label":"","x":108,"y":300,"width":64,"height":40},
            {"id":"d","label":"","x":708,"y":300,"width":64,"height":40}],
        "edges":[
            {"id":"e1","source":"a","target":"b"},
            {"id":"e2","source":"a","target":"c","dashed":true,"arrow":false},
            {"id":"e3","source":"c","target":"d","label":"開く"}]})
}

// Every combination of a labeled or unlabeled source, target and edge.
fn issue138_forms_graph() -> Value {
    let mut graph = issue138_graph();
    graph["edges"] = json!([
        {"id":"e1","source":"a","target":"b","label":"開く"},
        {"id":"e2","source":"b","target":"a"},
        {"id":"e3","source":"a","target":"c","label":"預ける"},
        {"id":"e4","source":"c","target":"b","label":"届く"},
        {"id":"e5","source":"c","target":"d","label":"渡す"},
        {"id":"e6","source":"a","target":"c","dashed":true,"arrow":false},
        {"id":"e7","source":"d","target":"c"},
        {"id":"e8","source":"d","target":"b"}]);
    graph
}

fn issue138_input(language: &str, ledger_notes: &str, graph: Value) -> Value {
    let mut input = issue92_input(graph);
    input["language"] = json!(language);
    input["authoring"] = json!({"context":"reading","headline_style":"keyword","ledger_notes":ledger_notes});
    input["slides"][0]["part"]["title"] = json!("つながり");
    input
}

fn issue138_description(document: &Value) -> Value {
    document["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"].clone()
}

const ISSUE138_ENGLISH: &str = "つながり. Labels: 利用者; アプリ; 開く. Connections: 利用者 -> アプリ; 開く";
const ISSUE138_JAPANESE: &str = "つながり。ラベル：利用者、アプリ、開く。つながり：1. 利用者からアプリへ。2. 開く。";

/// Issue #138: the generated description of a diagram leaves out what has no label, and a Japanese deck gets it as Japanese text.
#[test]
fn issue138_diagram_descriptions_leave_out_empty_labels_and_follow_the_deck_language() {
    for (language, expected) in [("en", ISSUE138_ENGLISH), ("ja", ISSUE138_JAPANESE)] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue138","input":issue138_input(language, "full", issue138_graph())})).unwrap();
        let entry = issue138_description(&created["document"]);
        assert_eq!((entry["description"].as_str().unwrap(), &entry["title"], &entry["generated"]), (expected, &json!("つながり"), &json!(true)), "{language}");

        // Every combination: no `()` for an unlabeled edge, no arrow into or out of an unlabeled node, and no item without both
        // endpoints or a label.
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue138-forms","input":issue138_input(language, "full", issue138_forms_graph())})).unwrap();
        let description = issue138_description(&created["document"])["description"].as_str().unwrap().to_owned();
        let connections = if language == "ja" { description.split_once("つながり：").unwrap().1 } else { description.split_once(". Connections: ").unwrap().1 };
        assert_eq!(connections, if language == "ja" { "1. 利用者からアプリへ：開く。2. アプリから利用者へ。3. 利用者から：預ける。4. アプリへ：届く。5. 渡す。" }
            else { "利用者 -> アプリ (開く); アプリ -> 利用者; from 利用者 (預ける); to アプリ (届く); 渡す" }, "{language}: {description}");

        // No item left: no section, as for a diagram without edges.
        let mut graph = issue138_graph();
        graph["edges"] = json!([{"id":"e2","source":"a","target":"c","dashed":true,"arrow":false}, {"id":"e7","source":"d","target":"c"}]);
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue138-none","input":issue138_input(language, "full", graph)})).unwrap();
        assert_eq!(issue138_description(&created["document"])["description"], if language == "ja" { "つながり。ラベル：利用者、アプリ。" } else { "つながり. Labels: 利用者; アプリ" }, "{language}");
    }
}

/// Issue #138 through `update_part`, as the issue reproduces it: the description is written again from the new definition, in the
/// language of the deck, and the response says so.
#[test]
fn issue138_update_part_rebuilds_the_description_without_empty_items() {
    let simple = json!({"version":1,"title":"つながり","show_title":false,
        "nodes":[{"id":"a","label":"利用者","x":40,"y":40,"width":200,"height":80}, {"id":"b","label":"アプリ","x":640,"y":40,"width":200,"height":80}],
        "edges":[{"id":"e1","source":"a","target":"b","label":"使う"}]});
    for (language, ledger_notes, before, after) in [
        ("en", "full", "つながり. Labels: 利用者; アプリ; 使う. Connections: 利用者 -> アプリ (使う)", ISSUE138_ENGLISH),
        ("ja", "full", "つながり。ラベル：利用者、アプリ、使う。つながり：1. 利用者からアプリへ：使う。", ISSUE138_JAPANESE),
        ("ja", "none", "つながり。ラベル：利用者、アプリ、使う。つながり：1. 利用者からアプリへ：使う。", ISSUE138_JAPANESE),
    ] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue138-update","input":issue138_input(language, ledger_notes, simple.clone())})).unwrap();
        let document = &created["document"];
        assert_eq!(issue138_description(document)["description"], before, "{language} {ledger_notes}");
        let mut spec = document["parts"][0]["spec"].clone();
        spec["data"]["graph"] = issue138_graph();
        let updated = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
            "operations":[{"op":"update_part","slide_id":"g1","id":"guided-part-1","spec":spec}]})).unwrap();
        assert!(updated["render_warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "PART_ACCESSIBILITY_REBUILT"), "{language} {ledger_notes}: {updated}");
        let entry = issue138_description(&updated["document"]);
        assert_eq!((entry["description"].as_str().unwrap(), &entry["generated"]), (after, &json!(true)), "{language} {ledger_notes}");
    }
}

/// Issue #138: a PPTX does not store which descriptions the core wrote, so opening recognises them by their text, in the form of either language.
/// `update_part` then writes the description again.
#[test]
fn issue138_descriptions_of_an_opened_file_are_recognised_and_rebuilt() {
    let reopen = |document: &Value| {
        let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        execute_request(json!({"op":"open_presentation","id":"issue138-reopened","base64":exported["base64"]})).unwrap()["document"].clone()
    };
    let rewrite = |document: &Value, description: &str| execute_request(json!({"op":"set_accessibility","document":document,"expected_revision":document["revision"],"slide_id":"g1","element_id":"guided-part-1",
        "metadata":{"title":"つながり","description":description}})).unwrap()["document"].clone();
    let update = |document: &Value| {
        let mut spec = document["parts"][0]["spec"].clone();
        spec["data"]["graph"]["nodes"][1]["label"] = json!("社内アプリ");
        execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"g1","id":"guided-part-1","spec":spec})).unwrap()
    };
    let english = "つながり. Labels: 利用者; 社内アプリ; 開く. Connections: 利用者 -> 社内アプリ; 開く";
    let japanese = "つながり。ラベル：利用者、社内アプリ、開く。つながり：1. 利用者から社内アプリへ。2. 開く。";
    for (language, ledger_notes, stored, rebuilt) in [
        // Without a creation record nothing says which language the deck is in, so the description stays in the language it is in.
        ("ja", "full", ISSUE138_JAPANESE, japanese),
        ("en", "full", ISSUE138_ENGLISH, english),
        // With one the deck says it, whatever the description is in.
        ("en", "summary", ISSUE138_JAPANESE, english),
        ("ja", "none", ISSUE138_ENGLISH, japanese),
    ] {
        let context = format!("{language} {ledger_notes} {stored}");
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue138-forms","input":issue138_input(language, ledger_notes, issue138_graph())})).unwrap();
        // Written by a client, the text is the user's; only opening a presentation gives the mark back.
        let written = rewrite(&created["document"], stored);
        assert_eq!(issue138_description(&written), json!({"title":"つながり","description":stored}), "{context}");
        let reopened = reopen(&written);
        assert_eq!(issue138_description(&reopened), json!({"title":"つながり","description":stored,"generated":true}), "{context}");
        let updated = update(&reopened);
        assert!(updated["render_warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "PART_ACCESSIBILITY_REBUILT"), "{context}: {updated}");
        assert_eq!(issue138_description(&updated["document"]), json!({"title":"つながり","description":rebuilt,"generated":true}), "{context}");
    }
    // A description that is none of them is the user's and stays.
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue138-user","input":issue138_input("ja", "full", issue138_graph())})).unwrap();
    let reopened = reopen(&rewrite(&created["document"], "利用者がアプリを開く流れ"));
    assert_eq!(issue138_description(&reopened), json!({"title":"つながり","description":"利用者がアプリを開く流れ"}));
    assert_eq!(issue138_description(&update(&reopened)["document"])["description"], "利用者がアプリを開く流れ");
}

/// Issue #144: the padding floor is restored after a part was scaled into a frame. A part that keeps its canvas size is not changed
/// by that: `update_part`, which fits the part to the frame it has, draws every catalog preset exactly as `insert_part` drew it. The
/// definition goes by way of another title, because an unchanged one is not drawn again (issue #155).
#[test]
fn issue144_update_part_draws_an_unscaled_part_as_insert_part_drew_it() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut problems = Vec::new();
    for entry in catalog["presets"].as_array().unwrap() {
        let (preset, spec) = (entry["id"].as_str().unwrap(), entry["example"].clone());
        let document = execute_request(json!({"op":"create_presentation","id":"issue144-unscaled","title":"Synthetic"})).unwrap();
        let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"part","spec":spec})).unwrap_or_else(|error| panic!("{preset}: {error}"));
        let update = |result: &Value, spec: &Value| execute_request(json!({"op":"update_part","document":result["document"],"expected_revision":result["document"]["revision"],"slide_id":"slide-1","id":"part","spec":spec})).unwrap_or_else(|error| panic!("{preset}: {error}"));
        let mut renamed = spec.clone();
        renamed["title"] = json!("T");
        let updated = update(&update(&inserted, &renamed), &spec);
        let part = |result: &Value| result["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "part").unwrap().clone();
        let (before, after) = (part(&inserted), part(&updated));
        if before != after {
            let changed = before["children"].as_array().into_iter().flatten().zip(after["children"].as_array().into_iter().flatten()).find(|(before, after)| before != after);
            problems.push(format!("{preset}: {changed:?}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn issue148_input(context: &str) -> Value {
    let node = |id: &str, label: &str, x: u32| json!({"id":id,"label":label,"font_size":16,"x":x,"y":200,"width":240,"height":120});
    let edge = |id: &str, source: &str, target: &str| json!({"id":id,"source":source,"source_port":"right","target":target,"target_port":"left"});
    let mut input = issue92_input(json!({"version":1,"title":"流れ","subtitle":"合成の副題","nodes":[node("a", "入力", 24), node("b", "変換", 456), node("c", "出力", 888)],"edges":[edge("ab", "a", "b"), edge("bc", "b", "c")]}));
    input["slides"][0]["part"]["subtitle"] = json!("合成の副題");
    input["authoring"] = json!({"context":context,"font_family":"Yu Gothic","ledger_notes":"none"});
    input
}

fn reopened(document: &Value) -> Value {
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    execute_request(json!({"op":"open_presentation","id":"reopened","base64":exported["base64"]})).unwrap()["document"].clone()
}

fn update_first_part(document: &Value, spec: &Value) -> aislide_core::Result<Value> {
    let part = &document["parts"][0];
    execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":part["slide_id"],"id":part["element_id"],"spec":spec}))
}

fn first_part(document: &Value) -> Value {
    let part = &document["parts"][0];
    let slide = document["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == part["slide_id"]).unwrap();
    slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == part["element_id"]).unwrap().clone()
}

/// Issues #148 and #155: `update_part` drew a part of a guided deck at the sizes of its preset scaled into the body frame, so the subtitle of
/// this diagram went from the 16px of the reading context to 14.8px although nothing had been changed, and preflight reported small text.
/// The deck does not keep its settings with `ledger_notes: none`; the part does, in the document and in the saved presentation.
#[test]
fn issue148_update_part_keeps_the_text_sizes_of_the_authored_context() {
    for (context, floor) in [("reading", 16.0), ("projection", 24.0)] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue148","input":issue148_input(context)})).unwrap()["document"].clone();
        let small_text = |document: &Value| preflight(document, json!({"page_indices":[0],"min_font_size":floor}))["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "SMALL_TEXT").count();
        assert_body_floor(&first_part(&created), 1.0, floor);
        for (name, document) in [("in memory", created.clone()), ("reopened", reopened(&created))] {
            let spec = document["parts"][0]["spec"].clone();
            let same = update_first_part(&document, &spec).unwrap();
            assert_eq!((&same["document"], same["receipt"].is_null()), (&document, true), "{context}, {name}: an unchanged definition changes nothing");
            // A batch answers the same.
            let batch = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
                "operations":[{"op":"update_part","slide_id":"g1","id":"guided-part-1","spec":spec}]})).unwrap();
            assert_eq!((&batch["document"], batch["receipt"].is_null()), (&document, true), "{context}, {name}: in a batch");

            let mut changed = spec.clone();
            changed["data"]["graph"]["nodes"][1]["label"] = json!("変換と検査");
            let updated = update_first_part(&document, &changed).unwrap()["document"].clone();
            assert_body_floor(&first_part(&updated), 1.0, floor);
            assert_eq!(small_text(&updated), small_text(&created), "{context}, {name}: no small text that creation did not have");
            let frame = |document: &Value| { let part = first_part(document); ["x", "y", "width", "height"].map(|field| part[field].as_f64().unwrap()) };
            assert_eq!(frame(&updated), frame(&document), "{context}, {name}: the part stays where it was");
            // Written to the file and read again, the part has the changed text at the same sizes and is still managed.
            let again = reopened(&updated);
            assert_eq!(again["parts"][0]["stale"], false, "{context}, {name}");
            assert_eq!(again["parts"][0]["text_finish"], created["parts"][0]["text_finish"], "{context}, {name}");
            assert_body_floor(&first_part(&again), 1.0, floor);
            assert!(first_part(&again).to_string().contains("変換と検査"), "{context}, {name}");
        }
    }
}

/// Issue #155: every kind of part of a guided deck can be updated after saving and opening. The text of `interactive/*`, whose elements keep
/// their IDs, was refused with "rich native text must be edited through the rich text API".
#[test]
fn issue155_update_part_works_on_a_reopened_guided_deck() {
    for preset in ["interactive/summary", "interactive/dashboard", "interactive/timeline", "interactive/comparison", "interactive/map", "matrix/labeled", "flow/sequence", "list-horizontal/icon-cards"] {
        let mut input = catalog_brief(preset);
        input["authoring"] = json!({"context":"reading","ledger_notes":"none"});
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue155","input":input})).unwrap_or_else(|error| panic!("{preset}: {error}"))["document"].clone();
        let opened = reopened(&created);
        assert_eq!(opened["parts"][0]["stale"], false, "{preset}");
        let spec = opened["parts"][0]["spec"].clone();
        let same = update_first_part(&opened, &spec).unwrap_or_else(|error| panic!("{preset}: unchanged: {error}"));
        assert_eq!((&same["document"], same["receipt"].is_null()), (&opened, true), "{preset}: an unchanged definition changes nothing");
        // A text that every preset shows: the first label, title or cell of its content.
        fn first_text(value: &mut Value) -> Option<&mut Value> {
            match value {
                Value::Object(fields) => fields.iter_mut().filter(|(key, _)| !["kind", "template", "icon", "id"].contains(&key.as_str())).find_map(|(key, value)| if key == "label" { Some(value) } else { first_text(value) }),
                Value::Array(values) => if values.first().is_some_and(Value::is_string) { values.first_mut() } else { values.iter_mut().find_map(first_text) },
                _ => None,
            }
        }
        let mut changed = spec.clone();
        let text = if preset.starts_with("interactive/") { changed.pointer_mut("/data/spec/items/0/label") } else { first_text(&mut changed["data"]) };
        *text.unwrap_or_else(|| panic!("{preset}: {spec}")) = json!("Revised");
        let updated = update_first_part(&opened, &changed).unwrap_or_else(|error| panic!("{preset}: changed: {error}"));
        assert_body_floor(&first_part(&updated["document"]), 1.0, 16.0);
        // The same change without the file in between gives the same drawing: texts, sizes and frames (to the unit of the file).
        let direct = update_first_part(&created, &changed).unwrap()["document"].clone();
        let again = reopened(&updated["document"]);
        assert_eq!((&again["parts"][0]["stale"], &again["parts"][0]["spec"]), (&json!(false), &direct["parts"][0]["spec"]), "{preset}");
        let mut texts = [Vec::new(), Vec::new()];
        collect_text(&first_part(&again), &mut texts[0]);
        collect_text(&first_part(&direct), &mut texts[1]);
        assert_eq!(texts[0].len(), texts[1].len(), "{preset}");
        for (saved, direct) in texts[0].iter().zip(&texts[1]) {
            assert_eq!(saved["text"], direct["text"], "{preset}");
            // A presentation stores a hundredth of a point.
            assert!((saved["font_size"].as_f64().unwrap() - direct["font_size"].as_f64().unwrap()).abs() < 0.02, "{preset}: {saved} {direct}");
        }
        assert!(first_part(&again).to_string().contains("Revised"), "{preset}");
        // One Undo gives the bytes of the opened file back.
        let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":updated["document"]["revision"],"receipt":updated["receipt"]})).unwrap();
        assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], execute_request(json!({"op":"export_presentation","document":opened})).unwrap()["base64"], "{preset}");
    }
}

/// Issue #155: a changed definition whose text does not fit at the size of the deck is refused as creation refuses it, with the place in the
/// definition and the measured height, and the document stays as it was. It was drawn with smaller text before.
#[test]
fn issue155_an_update_that_does_not_fit_is_refused_in_the_words_of_creation() {
    let mut rows = issue74_part(&[]);
    rows["data"].as_object_mut().unwrap().remove("message");
    let matrix = json!({"version":1,"preset":"matrix/labeled","title":"比較","data":{"kind":"matrix","rows":["行 1","行 2"],"columns":["列 A","列 B"],"corner_label":"観点","cells":[["短 A","短 B"],["短 C","短 D"]]}});
    // Both texts fit at the size of the preset and not at the 24px of the projection context.
    for (part, path, long) in [(rows, "/data/rows/2/detail", "説明".repeat(25)), (matrix, "/data/cells/1/0", (1..=16).map(|line| line.to_string()).collect::<Vec<_>>().join("\n"))] {
        let mut slide = issue74_slide("s1", "終わり", part);
        slide["support"][0]["body_paths"] = json!([path]);
        let mut input = issue74_input(vec![slide]);
        input["authoring"] = json!({"context":"projection","ledger_notes":"none"});
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue155-overflow","input":input})).unwrap()["document"].clone();
        let mut spec = created["parts"][0]["spec"].clone();
        *spec.pointer_mut(path).unwrap() = json!(long);
        *input["slides"][0]["part"].pointer_mut(path).unwrap() = json!(long);
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
        let diagnostic = checked["diagnostics"].as_array().unwrap().iter().find(|diagnostic| diagnostic["code"] == "LAYOUT_TEXT_OVERFLOW").unwrap_or_else(|| panic!("{path}: {checked}"));
        assert_eq!(diagnostic["path"], path, "{checked}");
        let said = diagnostic["message"].as_str().unwrap().split("; ").next().unwrap();
        for document in [&created, &reopened(&created)] {
            let error = update_first_part(document, &spec).unwrap_err().to_string();
            assert!(error.contains(&format!("s1 / {path}: {said}")), "{error}\n{said}");
            assert!(error.contains("over by ") && error.contains("shorten the text"), "{error}");
        }
    }
}

/// Issue #155: a part whose record does not say how its text was finished opens. An unchanged definition changes nothing; a changed one is drawn at the
/// sizes of its preset, because nothing says what the deck had.
#[test]
fn issue155_a_part_without_a_stored_text_finish_opens_and_updates() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue155-older","input":issue148_input("reading")})).unwrap()["document"].clone();
    let exported = execute_request(json!({"op":"export_presentation","document":created})).unwrap();
    let edited = |change: &dyn Fn(&str) -> String| {
        let mut package = aislide_core::package::Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
        let path = package.parts().keys().find(|path| path.starts_with("customXml/aislide-provenance")).unwrap().clone();
        let xml = change(package.text(&path).unwrap());
        assert_ne!(xml, package.text(&path).unwrap());
        package.replace_part(&path, xml.into_bytes()).unwrap();
        execute_request(json!({"op":"open_presentation","id":"older","base64":STANDARD.encode(package.save().unwrap())}))
    };
    let without = |xml: &str| {
        let parsed = roxmltree::Document::parse(xml).unwrap();
        let range = parsed.descendants().find(|node| node.attribute("name") == Some("text_finish")).unwrap().range();
        format!("{}{}", &xml[..range.start], &xml[range.end..])
    };
    let older = edited(&without).unwrap()["document"].clone();
    assert_eq!((&older["parts"][0]["stale"], older["parts"][0].get("text_finish")), (&json!(false), None));
    let mut spec = older["parts"][0]["spec"].clone();
    assert_eq!(update_first_part(&older, &spec).unwrap()["document"], older);
    spec["data"]["graph"]["nodes"][1]["label"] = json!("変換と検査");
    let updated = update_first_part(&older, &spec).unwrap()["document"].clone();
    assert_eq!((&updated["parts"][0]["stale"], updated["parts"][0].get("text_finish")), (&json!(false), None));
    assert!(first_part(&updated).to_string().contains("変換と検査"));
    // Sizes that the settings cannot give are not taken from a file.
    assert!(edited(&|xml| xml.replace("name=\"body_floor\"><m:number>16", "name=\"body_floor\"><m:number>4")).is_err());
}

/// Issue #155: a part of a guided deck gets another size through the `layout` of its definition. Its text keeps the floor of the deck there
/// too, in the document and in a file that was opened.
#[test]
fn issue155_a_new_layout_resizes_a_guided_part_with_the_text_sizes_of_the_deck() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue155-layout","input":issue148_input("reading")})).unwrap()["document"].clone();
    for document in [created.clone(), reopened(&created)] {
        let mut spec = document["parts"][0]["spec"].clone();
        spec["layout"] = json!({"x":100,"y":180,"width":1040,"height":440,"show_title":true});
        // The nodes of the example are placed for the full width.
        for (index, x) in [24, 400, 776].into_iter().enumerate() { spec["data"]["graph"]["nodes"][index]["x"] = json!(x); }
        let updated = update_first_part(&document, &spec).unwrap()["document"].clone();
        let part = first_part(&updated);
        assert_eq!(["x", "y", "width", "height"].map(|field| part[field].as_f64().unwrap()), [100.0, 180.0, 1040.0, 440.0]);
        assert_body_floor(&part, 1.0, 16.0);
        assert_eq!(reopened(&updated)["parts"][0]["stale"], false);
    }
}

/// Issue #155: the 22px that the event-talk profile gives its body text without typography settings come back after `update_part` as well.
#[test]
fn issue155_update_part_keeps_the_body_size_of_the_event_talk_profile() {
    for (profile, body) in [("event-talk", 22.0), ("status-report", 12.0)] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue155-event","input":authoring_brief(profile)})).unwrap()["document"].clone();
        let sizes = |document: &Value| { let mut texts = Vec::new(); collect_text(&first_part(document), &mut texts); texts.iter().map(|text| text["font_size"].as_f64().unwrap()).collect::<Vec<_>>() };
        assert!(sizes(&created).iter().any(|size| *size >= body), "{profile}: {:?}", sizes(&created));
        let mut spec = created["parts"][0]["spec"].clone();
        spec["data"]["items"][1]["detail"] = json!("Continue");
        let updated = update_first_part(&created, &spec).unwrap()["document"].clone();
        assert_eq!(sizes(&updated), sizes(&created), "{profile}");
    }
}

/// Issue #141: an edge label that wraps for want of a one-line position, and a label that the author placed over a node, are named in the
/// warnings of validate and create and in preflight. They were only in the result of an edit of the diagram, which guided creation is not.
#[test]
fn issue141_guided_warnings_and_preflight_name_the_edge_label_findings_of_a_diagram() {
    // `wrapped`: the nodes fill the height and leave 40px between them, less than the one-line frame of the 27px label. `placed`: the
    // author's placement puts the label on the corner of its source node.
    let graph = json!({"version":1,"title":"流れ","show_title":false,"nodes":[
        {"id":"a","label":"利用者","x":8,"y":8,"width":128,"height":496},
        {"id":"b","label":"アプリ","x":176,"y":8,"width":176,"height":496},
        {"id":"c","label":"保存先","x":600,"y":8,"width":176,"height":496}],
        "edges":[
            {"id":"wrapped","source":"a","target":"b","source_port":"right","target_port":"left","label":"使う","label_font_size":27},
            {"id":"placed","source":"b","target":"c","source_port":"right","target_port":"left","label":"書き込む","label_font_size":27,"label_placement":{"position":0.0,"side":"above","offset":0}}]});
    let input = issue92_input(graph);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], true, "a warning does not stop creation: {checked}");
    let warnings = checked["warnings"].as_array().unwrap_or_else(|| panic!("the label findings are reported: {checked}"));
    let shown: Vec<_> = warnings.iter().map(|warning| (warning["code"].as_str().unwrap(), warning["slide_id"].as_str().unwrap(), warning["path"].as_str().unwrap(), warning["preset"].as_str().unwrap())).collect();
    assert_eq!(shown, [("GRAPH_EDGE_LABEL_WRAPPED", "g1", "/data/graph/edges/0/label", "diagram/custom"), ("GRAPH_LABEL_OVERLAP", "g1", "/data/graph/edges/1/label", "diagram/custom")], "{checked}");
    let wrapped = warnings[0]["message"].as_str().unwrap();
    assert!(wrapped.starts_with("Edge 'wrapped' of diagram 'guided-part-1': ") && wrapped.contains("2 lines") && wrapped.contains("label_placement"), "{wrapped}");
    assert!(warnings[1]["message"].as_str().unwrap().starts_with("Edge 'placed' of diagram 'guided-part-1': "), "{}", warnings[1]["message"]);

    // Creation carries the same warnings, and preflight says the same about the finished slide.
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue141","input":input})).unwrap();
    assert_eq!(created["validation"]["warnings"], checked["warnings"]);
    let document = &created["document"];
    let report = preflight(document, json!({"page_indices":[0]}));
    assert!(report["checks"].as_array().unwrap().contains(&json!("diagram_labels")), "{}", report["checks"]);
    for (code, severity, edge, others) in [("GRAPH_EDGE_LABEL_WRAPPED", "info", "wrapped", 0), ("GRAPH_LABEL_OVERLAP", "warning", "placed", 1)] {
        let label = element_id_ending(&document["deck"], &format!("-et-{edge}")).unwrap();
        let findings: Vec<_> = report["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == code).collect();
        assert_eq!(findings.len(), 1, "{code}: {report}");
        let finding = findings[0];
        assert_eq!((finding["severity"].as_str(), finding["element_ids"][0].as_str(), finding["element_ids"].as_array().unwrap().len()), (Some(severity), Some(label.as_str()), 1 + others), "{finding}");
        assert_eq!(finding["part_ids"], json!(["guided-part-1"]), "{finding}");
        assert!(finding["message"].as_str().unwrap().starts_with(&format!("Edge '{edge}' of diagram 'guided-part-1': ")), "{finding}");
    }

    // Moving the nodes apart, as the wrap finding advises, and placing the other label beside its route clears both.
    let mut fixed = input.clone();
    let nodes = &mut fixed["slides"][0]["part"]["data"]["graph"]["nodes"];
    nodes[1]["x"] = json!(216); nodes[2]["x"] = json!(640);
    fixed["slides"][0]["part"]["data"]["graph"]["edges"][1]["label_placement"]["position"] = json!(0.5);
    let rechecked = execute_request(json!({"op":"validate_guided_presentation","input":fixed})).unwrap();
    assert!(rechecked["ready"] == true && rechecked.get("warnings").is_none(), "{rechecked}");
}

/// Issue #143: fitting a diagram into the body frame scales the sizes written on the runs of its node text, and the point spacing between
/// a heading and its detail, with the frame. They kept the size of the 1152x512 drawing while the boxes shrank, so that `update_part`
/// rejected an icon node whose heading and detail had fit before the diagram was fitted.
#[test]
fn issue143_fitting_a_diagram_scales_run_sizes_and_point_spacing_with_its_frame() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let card = json!({"version":1,"title":"流れ","show_title":false,"nodes":[{"id":"card","label":"入力","detail":"合成の説明文","font_size":27,"detail_font_size":27,"x":24,"y":96,"width":280,"height":150}],"edges":[]});
    let mut input = issue92_input(card);
    input["authoring"]["context"] = json!("projection");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue143","input":input})).unwrap();
    let document = &created["document"];
    let part = |document: &Value| document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-1").unwrap().clone();
    let factor = part(document)["height"].as_f64().unwrap() / 512.0;
    assert!(factor < 0.95 && part(document)["width"] == 1152.0, "the projection body frame is lower than the drawing: {factor}");
    // Heading and detail are both asked at 27px: every run is drawn at the size of its shape, and the 8px before the detail shrink alike.
    let scaled = |element: &Value, node: &str| {
        let shape = element["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().unwrap().ends_with(&format!("-n-{node}"))).unwrap().clone();
        let drawn = shape["font_size"].as_f64().unwrap();
        assert!((drawn - 27.0 * factor).abs() < 1e-6, "{drawn}");
        let paragraphs = shape["format"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 2, "{shape}");
        for run in paragraphs.iter().flat_map(|paragraph| paragraph["runs"].as_array().unwrap()) {
            assert!((run["style"]["font_size"].as_f64().unwrap() - drawn).abs() < 1e-6, "a run keeps the size of the unfitted drawing: {shape}");
        }
        assert_eq!(paragraphs[1]["space_before"], json!({"kind":"points","value":(600.0 * factor).round() as u64}), "{shape}");
    };
    scaled(&part(document), "card");

    // The report's node: 240x132 with an icon, heading and detail at 27px. It was rejected with "measured 71px > available 67px".
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="#007a4d"/></svg>"##;
    let icon = execute_request(json!({"op":"create_graph_icon","base64":STANDARD.encode(svg),"mime_type":"image/svg+xml","alt":"Synthetic service"})).unwrap();
    let spec = json!({"version":1,"preset":"diagram/custom","title":"流れ","data":{"kind":"diagram","graph":{"version":1,"title":"流れ","show_title":false,
        "nodes":[{"id":"idp","label":"サインイン窓口","detail":"ID プロバイダー","presentation":"icon","icon":icon,"x":568,"y":176,"width":240,"height":132,"font_size":27,"detail_font_size":27}],"edges":[]}}});
    let updated = execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"g1","id":"guided-part-1","spec":spec})).unwrap();
    scaled(&part(&updated["document"]), "idp");
}

// The swimlane of issue #140: three lanes, one step per column, a chain of flows and a label on the last flow.
fn issue140_swimlane(labels: &[&str], flow_label: &str) -> Value {
    let steps: Vec<Value> = labels.iter().enumerate().map(|(index, label)| { let lane = [0, 1, 0, 2, 0, 2, 1][index]; json!({"id":format!("s{index}"),"label":label,"lane":lane,"column":index}) }).collect();
    let mut flows: Vec<Value> = (1..labels.len()).map(|index| json!({"from":format!("s{}", index - 1),"to":format!("s{index}")})).collect();
    if !flow_label.is_empty() { let last = flows.len() - 1; flows[last]["label"] = json!(flow_label); }
    json!({"version":1,"preset":"flow/swimlane","title":"流れ","data":{"kind":"swimlane","lanes":["利用者","アプリ","認証"],"steps":steps,"flows":flows}})
}

fn issue140_input(part: Value, body_path: &str, authoring: Value) -> Value {
    let mut slide = issue74_slide("s3", "終わり", part);
    slide["support"][0]["body_paths"] = json!([body_path]);
    let mut input = issue74_input(vec![slide]);
    input["authoring"] = authoring;
    input
}

fn issue140_part(created: &Value) -> Value {
    created["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-1").unwrap().clone()
}

// The shape of a swimlane step, by the step's ID.
fn issue140_step(part: &Value, step: &str) -> Value {
    part["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().unwrap().ends_with(&format!("-n-{step}"))).unwrap_or_else(|| panic!("{step}: {part}")).clone()
}

fn issue140_measurement(created: &Value, element_id: &str) -> Value {
    let report = execute_request(json!({"op":"measure_layout","deck":created["document"]["deck"]})).unwrap();
    report["measurements"].as_array().unwrap().iter().find(|measurement| measurement["element_id"] == element_id).unwrap_or_else(|| panic!("{element_id}: {report}")).clone()
}

const ISSUE140_PROJECTION: &str = r#"{"context":"projection","headline_style":"keyword","ledger_notes":"summary"}"#;

/// Issue #140: the projection context raises the step names of flow/swimlane to 24px, but the task boxes kept the height chosen for
/// 14px, so a name of more than one line (three full-width characters at seven columns) was rejected. The boxes now take the height
/// the raised names need, up to the free height of the lane.
#[test]
fn issue140_projection_swimlane_step_boxes_take_the_height_the_raised_step_names_need() {
    let authoring: Value = serde_json::from_str(ISSUE140_PROJECTION).unwrap();
    let create = |labels: [&str; 7]| execute_request(json!({"op":"create_guided_presentation","id":"issue140","input":issue140_input(issue140_swimlane(&labels, ""), "/data/steps/0/label", authoring.clone())})).unwrap_or_else(|error| panic!("{labels:?}: {error}"));
    let heights = |created: &Value| -> (f64, Vec<f64>) {
        let part = issue140_part(created);
        let factor = part["height"].as_f64().unwrap() / 512.0;
        assert!(factor < 0.95 && part["width"] == 1152.0, "the projection body frame is lower than the drawing: {factor}");
        (factor, (0..7).map(|index| {
            let step = issue140_step(&part, &format!("s{index}"));
            assert_eq!(step["font_size"], 24.0, "{step}");
            step["height"].as_f64().unwrap()
        }).collect())
    };
    // The step names of the report: six, four and two full-width characters. Three fit a line of a box at seven columns.
    let created = create(["アプリを開く", "転送", "入力する", "確認", "承認する", "発行", "表示"]);
    assert_eq!(created["validation"]["ready"], true);
    assert_nothing_overflows(&created, "two lines");
    let (factor, tall) = heights(&created);
    assert!(tall.iter().all(|height| (height - tall[0]).abs() < 0.01), "the task boxes of a swimlane share one height: {tall:?}");
    assert!(tall[0] >= 2.0 * 24.0 * 1.15 + 16.0 && tall[0] <= 107.34 * factor, "two lines at 24px and the 8px padding of a card, within the lane: {tall:?}");
    let step = issue140_step(&issue140_part(&created), "s0");
    assert_eq!(issue140_measurement(&created, step["id"].as_str().unwrap())["lines"], 2, "{step}");
    assert!(["top", "bottom"].iter().all(|side| step["format"]["padding"][side].as_f64().unwrap() >= 8.0), "{step}");
    assert_eq!(padding_codes(&created["document"]), Vec::<Value>::new());

    // Names of one line keep the 58px box of the preset, scaled with the part.
    let created = create(["開く", "転送", "入力", "確認", "承認", "発行", "表示"]);
    assert_nothing_overflows(&created, "one line");
    let (factor, short) = heights(&created);
    assert!(short.iter().all(|height| (height - 58.0 * factor).abs() < 0.01), "{short:?}");
    assert!(tall[0] > short[0] + 20.0, "{tall:?} {short:?}");
}

/// Issue #140: the frame of a flow label was sized for 12px text and held 「トークン」 at 24px only on two lines, which its height
/// did not hold. The frame is now sized for the text as it ends up.
#[test]
fn issue140_projection_swimlane_flow_label_frame_follows_the_raised_text() {
    let authoring: Value = serde_json::from_str(ISSUE140_PROJECTION).unwrap();
    for labels in [["アプリを開く", "転送", "入力する", "確認", "承認する", "発行", "表示"], ["開く", "転送", "入力", "確認", "承認", "発行", "表示"]] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue140-flow","input":issue140_input(issue140_swimlane(&labels, "トークン"), "/data/steps/0/label", authoring.clone())})).unwrap_or_else(|error| panic!("{labels:?}: {error}"));
        assert_nothing_overflows(&created, &format!("{labels:?}"));
        let label = find_text(&issue140_part(&created), "トークン").unwrap();
        assert!((label["font_size"].as_f64().unwrap() - 24.0).abs() < 1e-6, "{label}");
        assert!(label["width"].as_f64().unwrap() >= 4.0 * 24.0, "four full-width characters at 24px: {label}");
        let measured = issue140_measurement(&created, label["id"].as_str().unwrap());
        assert_eq!((measured["lines"].as_u64(), measured["overflow"].as_bool()), (Some(1), Some(false)), "{measured}");
    }
}

/// Issue #140: a step name that still does not fit said only "shorten the text". The report now says where the name is in the input
/// and how much a box of that swimlane holds at the raised size, from the same measurement as the check.
#[test]
fn issue140_a_step_name_that_cannot_fit_reports_what_its_box_holds() {
    let authoring: Value = serde_json::from_str(ISSUE140_PROJECTION).unwrap();
    // Three lanes leave a box two lines at 24px; its width follows the number of columns, up to 190px at four columns or fewer.
    for (columns, characters) in [(7, 3), (6, 4), (5, 5), (4, 6)] {
        let mut labels = vec!["本人を確かめ、多要素認証を求める"];
        labels.resize(columns, "確認");
        let input = issue140_input(issue140_swimlane(&labels, ""), "/data/steps/0/label", authoring.clone());
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
        assert_eq!(checked["ready"], false, "{columns}: {checked}");
        let found = checked["diagnostics"].as_array().unwrap();
        assert_eq!(found.len(), 1, "{columns}: {checked}");
        assert_eq!((found[0]["code"].as_str(), found[0]["path"].as_str(), found[0]["preset"].as_str()), (Some("LAYOUT_TEXT_OVERFLOW"), Some("/data/steps/0/label"), Some("flow/swimlane")), "{columns}: {checked}");
        let message = found[0]["message"].as_str().unwrap();
        assert!(message.starts_with("flow/swimlane text \"本人を確かめ、多要素認証を求める\" does not fit on the finished slide (steps[0].label: measured "), "{columns}: {message}");
        assert!(message.contains(&format!("at 24px a task box of this swimlane (3 lanes, {columns} columns) holds 2 lines of about {characters} full-width characters")), "{columns}: {message}");
        assert!(message.contains("shorten the step name") && message.contains("diagram/custom") && message.contains("lower authoring.body_font_min"), "{columns}: {message}");
        assert_eq!(message.contains("fewer columns"), columns > 4, "boxes are widest at four columns: {message}");
        // The capacity is what creation accepts: that many characters on each line fit, and one more line does not.
        let fits = "あ".repeat(2 * characters);
        for (name, ready) in [(fits.clone(), true), (format!("{fits}あ"), false)] {
            let mut labels = vec![name.as_str()];
            labels.resize(columns, "確認");
            let checked = execute_request(json!({"op":"validate_guided_presentation","input":issue140_input(issue140_swimlane(&labels, ""), "/data/steps/0/label", authoring.clone())})).unwrap();
            assert_eq!(checked["ready"], ready, "{columns} {name}: {checked}");
        }
    }
    // The other kinds of step are named as what they are, and so is a frame that holds nothing at that size: five lanes leave a diamond
    // less than a line at 24px, which no shorter name changes.
    for (lanes, shape, name, said) in [
        (3, "decision", "確かめる", "at 24px a decision diamond of this swimlane (3 lanes, 5 columns) holds 1 line of about 3 full-width characters; shorten the step name, use fewer columns for wider boxes, use fewer lanes for taller boxes, draw the flow as diagram/custom or, where"),
        (3, "event", "本人を確かめる手順", "at 24px an event ellipse of this swimlane (3 lanes, 5 columns) holds 2 lines of about 3 full-width characters; shorten the step name"),
        (5, "decision", "確認", "a decision diamond of this swimlane (5 lanes, 5 columns) holds no line of text at the size the text ends up with; make the step a task, use fewer columns for wider boxes, use fewer lanes for taller boxes, draw the flow as diagram/custom or, where"),
    ] {
        let mut part = issue140_swimlane(&[name, "確認", "確認", "確認", "確認"], "");
        part["data"]["lanes"] = json!(["利用者", "アプリ", "認証", "監査", "運用"][..lanes]);
        part["data"]["steps"][0]["shape"] = json!(shape);
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":issue140_input(part, "/data/steps/0/label", authoring.clone())})).unwrap();
        let found = checked["diagnostics"].as_array().unwrap();
        assert_eq!((found.len(), found[0]["code"].as_str(), found[0]["path"].as_str()), (1, Some("LAYOUT_TEXT_OVERFLOW"), Some("/data/steps/0/label")), "{lanes} {shape}: {checked}");
        assert!(found[0]["message"].as_str().unwrap().contains(said), "{lanes} {shape}: {}", found[0]["message"]);
    }
    // Another preset keeps the general advice.
    let rows = json!([{"label":"理由 1","detail":"説明 1"},{"label":"理由 2","detail":"説明 2 ".repeat(20)},{"label":"理由 3","detail":"説明 3"}]);
    let mut input = issue74_input(vec![issue89_rows_slide("r2", rows, &["E1"])]);
    input["authoring"]["body_font_min"] = json!(30);
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    let message = checked["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.starts_with("list/icon-rows text ") && message.ends_with("); shorten the text, split the slide or, where authoring raises the text size, lower authoring.body_font_min"), "{message}");
}

/// Issue #140, the same pattern in list/agenda: the pill of an item's time was 28px high for 13px text, about 25px after the part was
/// fitted, and 24px text needs 27.6px. The pill is now sized for the text as it ends up.
#[test]
fn issue140_projection_agenda_time_pill_follows_the_raised_text() {
    let authoring: Value = serde_json::from_str(ISSUE140_PROJECTION).unwrap();
    let part = json!({"version":1,"preset":"list/agenda","title":"進め方","data":{"kind":"agenda","items":[
        {"label":"背景","detail":"なぜ変えるのか","meta":"5 分"},{"label":"全体像","meta":"4 分"},{"label":"進め方","detail":"三つの段階","meta":"7 分"},{"label":"質疑","meta":"10:00-10:30"}]}});
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue140-agenda","input":issue140_input(part, "/data/items/0/label", authoring)})).unwrap();
    assert_eq!(created["validation"]["ready"], true);
    assert_nothing_overflows(&created, "agenda");
    let part = issue140_part(&created);
    assert!(part["height"].as_f64().unwrap() / 512.0 < 0.95, "{}", part["height"]);
    let pills: Vec<Value> = ["5 分", "4 分", "7 分", "10:00-10:30"].iter().map(|text| find_text(&part, text).unwrap()).collect();
    for pill in &pills {
        assert_eq!(pill["font_size"], 24.0, "{pill}");
        assert!(pill["height"].as_f64().unwrap() >= 24.0 * 1.15, "one line at 24px: {pill}");
        assert_eq!(issue140_measurement(&created, pill["id"].as_str().unwrap())["lines"], 1, "{pill}");
    }
    assert!(pills.iter().all(|pill| pill["width"] == pills[0]["width"] && pill["x"] == pills[0]["x"]), "the pills share one column: {pills:?}");
}

/// Issue #140: a part that nobody raises is drawn as before. The rectangles are those of the drawing before the fix.
#[test]
fn issue140_parts_without_typography_settings_keep_their_step_boxes_flow_labels_and_time_pills() {
    let near = |element: &Value, expected: [f64; 4], size: f64, factor: f64| {
        let actual = ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap());
        let scaled = [expected[0], expected[1] * factor, expected[2], expected[3] * factor];
        assert!(actual.iter().zip(scaled).all(|(actual, expected)| (actual - expected).abs() < 0.01), "{actual:?} != {scaled:?}: {element}");
        // Guided creation keeps text that the fit would take below 12px at 12px.
        assert!((element["font_size"].as_f64().unwrap() - (size * factor).max(12.0)).abs() < 0.01, "{element}");
    };
    let mut swimlane = issue140_swimlane(&["アプリを開く", "転送", "入力する", "確認", "承認する", "発行", "表示"], "トークン");
    swimlane["data"]["steps"][3]["shape"] = json!("decision");
    swimlane["data"]["steps"][6]["shape"] = json!("event");
    let agenda = json!({"version":1,"preset":"list/agenda","title":"進め方","data":{"kind":"agenda","items":[{"label":"背景","detail":"なぜ変えるのか","meta":"5 分"},{"label":"全体像","meta":"10:00-10:30"},{"label":"進め方","detail":"三つの段階"}]}});
    let check = |swimlane: &Value, agenda: &Value, factor: f64| {
        near(&issue140_step(swimlane, "s0"), [148.0, 135.67, 104.0, 58.0], 14.0, factor);
        near(&issue140_step(swimlane, "s3"), [580.0, 413.33, 104.0, 76.0], 14.0, factor);
        near(&issue140_step(swimlane, "s5"), [868.0, 422.33, 104.0, 58.0], 14.0, factor);
        near(&issue140_step(swimlane, "s6"), [1016.0, 284.0, 96.0, 48.0], 14.0, factor);
        near(&find_text(swimlane, "トークン").unwrap(), [1002.0, 404.9975, 56.0, 21.0], 12.0, factor);
        near(&find_text(agenda, "5 分").unwrap(), [1028.48, 144.6667, 123.52, 28.0], 13.0, factor);
        near(&find_text(agenda, "10:00-10:30").unwrap(), [1028.48, 286.0, 123.52, 28.0], 13.0, factor);
    };
    let direct = |spec: &Value| execute_request(json!({"op":"create_part","id":"direct","spec":spec})).unwrap();
    check(&direct(&swimlane), &direct(&agenda), 1.0);
    // Guided creation without typography settings fits the same drawing into its body frame and raises nothing.
    let legacy = json!({"headline_style":"keyword","ledger_notes":"summary"});
    let guided = |spec: &Value, path: &str| issue140_part(&execute_request(json!({"op":"create_guided_presentation","id":"issue140-legacy","input":issue140_input(spec.clone(), path, legacy.clone())})).unwrap());
    let (swimlane, agenda) = (guided(&swimlane, "/data/steps/0/label"), guided(&agenda, "/data/items/0/label"));
    let factor = swimlane["height"].as_f64().unwrap() / 512.0;
    assert!(factor < 1.0 && factor > 0.95, "{factor}");
    check(&swimlane, &agenda, factor);
}

/// Guided creation of the catalog example of list/agenda without typography settings failed with "exported part cannot be reopened"
/// whenever the notes were not the full ledger: creation then writes its record, which exports the deck and opens it again. With the
/// full ledger the document was created, and exporting it failed the same way. The 44px number circle of an item is 42.796875px in the
/// 498px body frame. The text insets of an ellipse are written relative to the text rectangle inside it, which was computed from the
/// unrounded size when writing and from the size in whole EMU when reading; here the two rounded to different EMU, the zero padding of
/// the circle came back as -1 EMU, and the reader dropped the part with it.
#[test]
fn agenda_reopen_guided_catalog_example_is_created_and_exported_with_every_notes_mode() {
    for notes in ["none", "summary", "full"] {
        let mut input = catalog_brief("list/agenda");
        input["authoring"] = json!({"ledger_notes":notes});
        let created = execute_request(json!({"op":"create_guided_presentation","id":"agenda-reopen","input":input})).unwrap_or_else(|error| panic!("{notes}: {error}"));
        let circle = find_text(&created["document"]["deck"]["slides"][0], "01").unwrap();
        assert_eq!((circle["preset"].as_str(), circle["width"].as_f64(), circle["format"]["padding"]["left"].as_f64()), (Some("ellipse"), Some(42.796875), Some(0.0)), "{notes}: {circle}");
        let exported = execute_request(json!({"op":"export_presentation","document":created["document"]})).unwrap_or_else(|error| panic!("{notes}: export: {error}"));
        let reopened = execute_request(json!({"op":"open_presentation","id":"agenda-reopened","base64":exported["base64"]})).unwrap();
        let part = reopened["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-1").unwrap_or_else(|| panic!("{notes}: the part is reopened as a group"));
        let circle = find_text(part, "01").unwrap();
        assert_eq!(circle["format"]["padding"], json!({"left":0.0,"top":0.0,"right":0.0,"bottom":0.0}), "{notes}: the padding comes back as written");
        assert_eq!(reopened["document"]["parts"].as_array().unwrap().len(), 1, "{notes}: the part stays managed");
    }
}

/// The same for any circle or diamond whose size is not a whole number of EMU: the padding that is written comes back, at every size.
#[test]
fn agenda_reopen_padding_of_shapes_with_an_inner_text_rectangle_survives_export_at_any_size() {
    let shapes: Vec<Value> = (0..240).map(|index| {
        let (size, preset) = (30.0 + index as f64 * 0.137, ["ellipse", "diamond", "roundRect"][index % 3]);
        json!({"type":"shape","id":format!("shape-{index}"),"x":8.0 + (index % 24) as f64 * 50.0,"y":8.0 + (index / 24) as f64 * 70.0,"width":size,"height":size * 1.1,"preset":preset,
            "fill":"@accent1","stroke":"@accent1","stroke_width":1.0,"rotation":0.0,"text":"01","font_size":12.0,"color":"@lt1","bold":true,
            "format":{"alignment":"center","vertical":"middle","padding":{"left":0.0,"top":0.0,"right":0.0,"bottom":0.0}}})
    }).collect();
    let deck = json!({"version":1,"title":"Insets","width":1280,"height":720,"slides":[{"id":"s1","title":"Insets","background":"FFFFFF","notes":"Synthetic","elements":shapes}]});
    let exported = execute_request(json!({"op":"export","deck":deck})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"insets","base64":exported["base64"]})).unwrap();
    let elements = reopened["document"]["deck"]["slides"][0]["elements"].as_array().unwrap();
    assert_eq!(elements.len(), 240, "every shape is read");
    let changed: Vec<_> = elements.iter().filter(|element| element["format"]["padding"] != json!({"left":0.0,"top":0.0,"right":0.0,"bottom":0.0})).map(|element| format!("{} {} {}", element["id"], element["width"], element["format"]["padding"])).collect();
    assert!(changed.is_empty(), "{changed:?}");
}




// Issue 139: flow/sequence in guided creation.
fn issue139_sequence(participants: &[(&str, &str)], messages: Value) -> Value {
    json!({"version":1,"preset":"flow/sequence","title":"サインインの流れ","data":{"kind":"sequence","participants":participants.iter().map(|(id, label)| json!({"id":id,"label":label})).collect::<Vec<_>>(),"messages":messages}})
}

const ISSUE139_PARTICIPANTS: [(&str, &str); 3] = [("user", "利用者"), ("app", "社内アプリ"), ("idp", "認証基盤")];

// The exchange of the issue: three participants and eight messages, four of them past the lifeline in the middle.
fn issue139_sign_in() -> Value {
    issue139_sequence(&ISSUE139_PARTICIPANTS, json!([
        {"from":"user","to":"app","label":"アプリを開く"},
        {"from":"app","to":"idp","label":"認証基盤へ転送"},
        {"from":"idp","to":"user","label":"サインイン画面を表示","reply":true},
        {"from":"user","to":"idp","label":"資格情報を入力"},
        {"from":"idp","to":"user","label":"多要素認証を要求","reply":true},
        {"from":"user","to":"idp","label":"確認コードを送信"},
        {"from":"idp","to":"app","label":"トークンを発行","reply":true},
        {"from":"app","to":"user","label":"ホーム画面を表示","reply":true}
    ]))
}

fn issue139_input(part: Value, authoring: Value) -> Value { issue140_input(part, "/data/messages/0/label", authoring) }

/// The findings of preflight for the slide, without the ones that are information and without the fonts that this machine lacks,
/// which are not the part's.
fn issue139_findings(document: &Value) -> Vec<Value> {
    preflight(document, json!({"page_indices":[0]}))["findings"].as_array().unwrap().iter().filter(|finding| finding["severity"] != "info" && finding["code"] != "FONT_FALLBACK").cloned().collect()
}

fn issue139_children<'a>(part: &'a Value, kind: &str) -> Vec<&'a Value> { part["children"].as_array().unwrap().iter().filter(|child| child["type"] == kind).collect() }

const ISSUE139_CONTEXTS: [(&str, &str); 3] = [
    ("no settings", r#"{"headline_style":"keyword","ledger_notes":"summary"}"#),
    ("reading", r#"{"context":"reading","headline_style":"keyword","ledger_notes":"summary"}"#),
    ("projection", r#"{"context":"projection","headline_style":"keyword","ledger_notes":"summary"}"#),
];

/// Issue #139: guided creation draws the sequence of the issue (three participants, eight messages) and the catalog example in every
/// context. Where it raises the text, the boxes and the rows have the height that the raised text needs: every label is one line in
/// its frame above its own arrow, a box keeps 8px around its name, and preflight has nothing to warn about. The part stays managed
/// through saving, opening and `update_part`.
#[test]
fn issue139_sequence_is_sized_for_the_text_as_guided_creation_finishes_it() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let example = catalog["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == "flow/sequence").unwrap()["example"].clone();
    for (context, authoring) in ISSUE139_CONTEXTS {
        let authoring: Value = serde_json::from_str(authoring).unwrap();
        for (name, spec) in [("sign-in", issue139_sign_in()), ("catalog example", example.clone())] {
            let context = format!("{context}, {name}");
            let created = execute_request(json!({"op":"create_guided_presentation","id":"issue139","input":issue139_input(spec.clone(), authoring.clone())})).unwrap_or_else(|error| panic!("{context}: {error}"));
            let document = &created["document"];
            let part = issue140_part(&created);
            let factor = part["height"].as_f64().unwrap() / 512.0;
            // The size the text ends up with: the preset's 16px fitted to the body frame, raised to the floor of the context.
            let size = if authoring["context"] == "projection" { 24.0 } else if authoring["context"] == "reading" { 16.0 } else { 16.0 * factor };
            let (boxes, connectors) = (issue139_children(&part, "shape"), issue139_children(&part, "connector"));
            let labels: Vec<&Value> = issue139_children(&part, "text").into_iter().filter(|text| text["y"].as_f64().unwrap() > 80.0 * factor).collect();
            let arrows: Vec<&&Value> = connectors.iter().filter(|connector| connector["arrow"] == true).collect();
            let messages = spec["data"]["messages"].as_array().unwrap();
            assert_eq!((boxes.len(), connectors.len() - arrows.len(), arrows.len(), labels.len()), (3, 3, messages.len(), messages.len()), "{context}");
            let report = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
            let measured = |element: &Value| report["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == element["id"]).unwrap_or_else(|| panic!("{context}: {element}")).clone();
            for shape in &boxes {
                let run = shape["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64().unwrap();
                assert!((run - size).abs() < 0.01, "{context}: {shape}");
                let padding = &shape["format"]["padding"];
                assert!(["left", "top", "right", "bottom"].iter().all(|side| padding[*side].as_f64().unwrap() >= 8.0), "{context}: a box keeps 8px around its name: {padding}");
                assert_eq!(measured(shape)["overflow"], false, "{context}: {shape}");
            }
            let mut previous = 0.0;
            for (label, arrow) in labels.iter().zip(&arrows) {
                let run = label["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64().unwrap();
                assert!((run - size).abs() < 0.01, "{context}: {label}");
                let entry = measured(label);
                assert_eq!((entry["overflow"].as_bool(), entry["lines"].as_u64()), (Some(false), Some(1)), "{context}: {entry}");
                // The label ends above its own arrow and starts below the arrow before it.
                let (top, bottom, line) = (label["y"].as_f64().unwrap(), label["y"].as_f64().unwrap() + label["height"].as_f64().unwrap(), arrow["y"].as_f64().unwrap());
                assert!(top > previous && bottom < line && line - bottom < 4.0, "{context}: {label} {arrow}");
                previous = line + if arrow["routing"]["custom"] == true { arrow["height"].as_f64().unwrap() } else { 0.0 };
            }
            assert!(previous <= part["height"].as_f64().unwrap(), "{context}");
            assert_eq!(issue139_findings(document), Vec::<Value>::new(), "{context}");
            // Saved and opened, the part is the one that was drawn.
            let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap_or_else(|error| panic!("{context}: export: {error}"));
            let reopened = execute_request(json!({"op":"open_presentation","id":"issue139-reopened","base64":exported["base64"]})).unwrap();
            assert_eq!(reopened["document"]["parts"][0]["stale"], false, "{context}");
            // Drawn again in the frame it has, by way of another title, it still fits and still has nothing to warn about.
            let update = |document: &Value, spec: &Value| execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"s3","id":"guided-part-1","spec":spec})).unwrap_or_else(|error| panic!("{context}: update_part: {error}"));
            let mut renamed = document["parts"][0]["spec"].clone();
            renamed["title"] = json!("T");
            let updated = update(&update(document, &renamed)["document"], &document["parts"][0]["spec"]);
            assert_eq!(updated["document"]["parts"][0]["stale"], false, "{context}");
            assert_eq!(issue140_part(&updated), part, "{context}: update_part draws the sequence as creation did");
            assert_eq!(issue139_findings(&updated["document"]), Vec::<Value>::new(), "{context}: after update_part");
        }
    }
}

/// Issue #139: what the projection context cannot hold is refused with the capacity and the place in the input. Messages beyond the
/// height: `PART_TEXT_OVERFLOW` at the first message without room, with how many fit at 24px. A label longer than the gap between
/// two lifelines, or a name longer than two lines of its box: `LAYOUT_TEXT_OVERFLOW` at that text, with how many full-width
/// characters it holds with this many participants. The numbers are the ones creation accepts.
#[test]
fn issue139_projection_sequence_that_cannot_fit_reports_capacity_at_a_pointer() {
    let authoring: Value = serde_json::from_str(ISSUE139_CONTEXTS[2].1).unwrap();
    let validate = |part: Value| execute_request(json!({"op":"validate_guided_presentation","input":issue139_input(part, authoring.clone())})).unwrap();
    let one = |part: Value| -> Value {
        let checked = validate(part);
        assert_eq!(checked["ready"], false, "{checked}");
        let found = checked["diagnostics"].as_array().unwrap();
        assert_eq!(found.len(), 1, "{checked}");
        assert_eq!(found[0]["preset"], "flow/sequence", "{checked}");
        found[0].clone()
    };
    // Nine messages fit below one-line names at 24px; the tenth has no room.
    let mut part = issue139_sign_in();
    part["data"]["messages"].as_array_mut().unwrap().push(json!({"from":"user","to":"app","label":"設定を開く"}));
    assert_eq!(validate(part.clone())["ready"], true);
    part["data"]["messages"].as_array_mut().unwrap().push(json!({"from":"app","to":"user","label":"設定を表示","reply":true}));
    let found = one(part.clone());
    assert_eq!((found["code"].as_str(), found["path"].as_str()), (Some("PART_TEXT_OVERFLOW"), Some("/data/messages/9")), "{found}");
    let message = found["message"].as_str().unwrap();
    assert!(message.contains("flow/sequence messages do not fit: at 24px this frame holds 9 of the 10 messages below the participants, and at 24px a message label of this sequence (3 participants) holds one line of about 15 full-width characters, the room between two neighbouring lifelines; use at most 9 messages, split the sequence across slides"), "{message}");
    assert!(message.contains("lower authoring.body_font_min"), "{message}");
    let error = execute_request(json!({"op":"create_guided_presentation","id":"issue139-tall","input":issue139_input(part, authoring.clone())})).unwrap_err().to_string();
    assert!(error.contains("this frame holds 9 of the 10 messages"), "{error}");

    // The label between two neighbouring lifelines, by the number of participants.
    let names = ["利用者", "アプリ", "認証", "決済", "配送", "通知"];
    for (count, characters) in [(2, 23), (3, 15), (4, 11), (5, 8), (6, 7)] {
        let participants: Vec<(String, &str)> = names[..count].iter().enumerate().map(|(index, name)| (format!("p{index}"), *name)).collect();
        let participants: Vec<(&str, &str)> = participants.iter().map(|(id, name)| (id.as_str(), *name)).collect();
        let with = |length: usize| issue139_sequence(&participants, json!([{"from":"p0","to":"p1","label":"開く"}, {"from":"p1","to":"p0","label":"あ".repeat(length),"reply":true}]));
        assert_eq!(validate(with(characters))["ready"], true, "{count}: {characters} full-width characters fit");
        let found = one(with(characters + 1));
        assert_eq!((found["code"].as_str(), found["path"].as_str()), (Some("LAYOUT_TEXT_OVERFLOW"), Some("/data/messages/1/label")), "{count}: {found}");
        let message = found["message"].as_str().unwrap();
        assert!(message.contains("does not fit on the finished slide (messages[1].label: measured "), "{count}: {message}");
        assert!(message.contains(&format!("at 24px a message label of this sequence ({count} participants) holds one line of about {characters} full-width characters, the room between two neighbouring lifelines; shorten the label")), "{count}: {message}");
        assert_eq!(message.contains("use fewer participants for wider gaps"), count > 2, "{count}: {message}");
        assert!(message.ends_with("where authoring raises the text size, lower authoring.body_font_min"), "{count}: {message}");
    }

    // A name takes two lines of its box; with six participants a line of a box holds six full-width characters at 24px.
    let six: Vec<(String, String)> = (0..6).map(|index| (format!("p{index}"), if index == 1 { "あ".repeat(12) } else { format!("参加{index}") })).collect();
    let six: Vec<(&str, &str)> = six.iter().map(|(id, name)| (id.as_str(), name.as_str())).collect();
    let mut named = issue139_sequence(&six, json!([{"from":"p0","to":"p1","label":"開く"}]));
    assert_eq!(validate(named.clone())["ready"], true, "two lines of six fit");
    named["data"]["participants"][1]["label"] = json!("あ".repeat(13));
    let found = one(named);
    assert_eq!((found["code"].as_str(), found["path"].as_str()), (Some("LAYOUT_TEXT_OVERFLOW"), Some("/data/participants/1/label")), "{found}");
    let message = found["message"].as_str().unwrap();
    assert!(message.contains("(participants[1].label: measured ") && message.ends_with("at 24px the box of a participant of this sequence (6 participants) holds 2 lines of about 6 full-width characters; shorten the name, use fewer participants for wider boxes or, where authoring raises the text size, lower authoring.body_font_min"), "{message}");
}

/// Issue #139: a reply of a participant to itself is drawn as a dashed loop, and the description says that it is a reply, as it does
/// for a reply between two participants.
#[test]
fn issue139_sequence_description_marks_a_reply_of_a_participant_to_itself() {
    let part = issue139_sequence(&ISSUE139_PARTICIPANTS, json!([
        {"from":"user","to":"app","label":"アプリを開く"},
        {"from":"app","to":"app","label":"権限を確かめる"},
        {"from":"app","to":"app","label":"結果を受け取る","reply":true}
    ]));
    for (language, expected) in [
        ("ja", "サインインの流れ。参加者：利用者、社内アプリ、認証基盤。メッセージ：1. 利用者から社内アプリへ：アプリを開く。2. 社内アプリの内部処理：権限を確かめる。3. 社内アプリの内部処理（応答）：結果を受け取る。"),
        ("en", "サインインの流れ. Participants: 利用者; 社内アプリ; 認証基盤. Messages: 1. 利用者 -> 社内アプリ (アプリを開く); 2. 社内アプリ -> itself (権限を確かめる); 3. 社内アプリ -> itself, reply (結果を受け取る)"),
    ] {
        let mut input = issue139_input(part.clone(), json!({"context":"reading","headline_style":"keyword","ledger_notes":"summary"}));
        input["language"] = json!(language);
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue139-self-reply","input":input})).unwrap();
        let entry = created["document"]["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"].clone();
        assert_eq!((entry["description"].as_str().unwrap(), &entry["generated"]), (expected, &json!(true)), "{language}");
        // The dashed loop is the last arrow of the part.
        let part = issue140_part(&created);
        let arrows: Vec<&Value> = issue139_children(&part, "connector").into_iter().filter(|connector| connector["arrow"] == true).collect();
        assert_eq!((arrows[1]["routing"]["dashed"].as_bool(), arrows[2]["routing"]["dashed"].as_bool(), arrows[2]["routing"]["custom"].as_bool()), (Some(false), Some(true), Some(true)), "{language}");
    }
}

/// Issue #139: a sequence in a frame of its own that guided creation stretches more in width than in height. With six participants in
/// a 660px frame, a name of five full-width characters takes two lines at 24px, and its box then comes out about square; a small square
/// shape is fitted by the smaller factor on both axes, which left the name lines half as long as the ones it was measured on, and
/// creation refused it. The box is drawn taller than square instead, and is stretched like every other box.
#[test]
fn issue139_participant_boxes_that_come_out_square_are_still_sized_for_their_names() {
    let names = [("p0", "利用者端末"), ("p1", "社内アプリ"), ("p2", "認証基盤群"), ("p3", "決済基盤群"), ("p4", "配送基盤群"), ("p5", "通知基盤群")];
    let mut part = issue139_sequence(&names, json!([{"from":"p0","to":"p1","label":"開く"}, {"from":"p1","to":"p0","label":"表示","reply":true}]));
    part["layout"] = json!({"x":64,"y":144,"width":660,"height":512,"show_title":false});
    let input = issue139_input(part, json!({"context":"projection","headline_style":"keyword","ledger_notes":"summary"}));
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input.clone()})).unwrap();
    assert_eq!(checked["ready"], true, "{checked}");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue139-square","input":input})).unwrap();
    let part = issue140_part(&created);
    let boxes = issue139_children(&part, "shape");
    assert_eq!(boxes.len(), 6);
    let report = execute_request(json!({"op":"measure_layout","deck":created["document"]["deck"]})).unwrap();
    for shape in boxes {
        let entry = report["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == shape["id"]).unwrap_or_else(|| panic!("{shape}"));
        assert_eq!((entry["overflow"].as_bool(), entry["lines"].as_u64()), (Some(false), Some(2)), "{entry}");
        let (width, height) = (shape["width"].as_f64().unwrap(), shape["height"].as_f64().unwrap());
        // 86px of the 660px frame, stretched to the body with the rest of the part.
        assert!(width > 140.0 && height < width, "{width} x {height}");
        assert!(["left", "top", "right", "bottom"].iter().all(|side| shape["format"]["padding"][*side].as_f64().unwrap() >= 8.0), "{shape}");
    }
    assert_eq!(issue139_findings(&created["document"]), Vec::<Value>::new());
}

fn issue139_described() -> Value {
    issue139_sequence(&ISSUE139_PARTICIPANTS, json!([
        {"from":"user","to":"app","label":"アプリを開く"},
        {"from":"app","to":"idp","label":"認証基盤へ転送"},
        {"from":"idp","to":"app","label":"トークンを発行","reply":true},
        {"from":"app","to":"app","label":"権限を確かめる"}
    ]))
}

fn issue139_description(document: &Value) -> Value { document["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"].clone() }

const ISSUE139_JAPANESE: &str = "サインインの流れ。参加者：利用者、社内アプリ、認証基盤。メッセージ：1. 利用者から社内アプリへ：アプリを開く。2. 社内アプリから認証基盤へ：認証基盤へ転送。3. 認証基盤から社内アプリへ（応答）：トークンを発行。4. 社内アプリの内部処理：権限を確かめる。";
const ISSUE139_ENGLISH: &str = "サインインの流れ. Participants: 利用者; 社内アプリ; 認証基盤. Messages: 1. 利用者 -> 社内アプリ (アプリを開く); 2. 社内アプリ -> 認証基盤 (認証基盤へ転送); 3. 認証基盤 -> 社内アプリ, reply (トークンを発行); 4. 社内アプリ -> itself (権限を確かめる)";

/// Issue #139: the generated description of a sequence names the participants and then the messages in the order they are sent, each
/// with its number, sender, receiver and label, in the language of the deck. A reply is marked and a message of a participant to
/// itself names it once. Opening a presentation recognises the text in either language, and `update_part` writes it again.
#[test]
fn issue139_sequence_description_lists_the_messages_in_order_and_is_rebuilt() {
    let authoring = |ledger_notes: &str| json!({"context":"reading","headline_style":"keyword","ledger_notes":ledger_notes});
    let input = |language: &str, ledger_notes: &str| { let mut input = issue139_input(issue139_described(), authoring(ledger_notes)); input["language"] = json!(language); input };
    let reopen = |document: &Value| {
        let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        execute_request(json!({"op":"open_presentation","id":"issue139-reopened","base64":exported["base64"]})).unwrap()["document"].clone()
    };
    for (language, expected) in [("ja", ISSUE139_JAPANESE), ("en", ISSUE139_ENGLISH)] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue139-described","input":input(language, "summary")})).unwrap();
        let entry = issue139_description(&created["document"]);
        assert_eq!((entry["description"].as_str().unwrap(), &entry["title"], &entry["generated"]), (expected, &json!("サインインの流れ"), &json!(true)), "{language}");
        // A PPTX does not store which descriptions the core wrote; opening recognises this one by its text.
        let reopened = reopen(&created["document"]);
        assert_eq!(issue139_description(&reopened), json!({"title":"サインインの流れ","description":expected,"generated":true}), "{language}");
        // `update_part` writes it again from the new definition: a message more, a reply less.
        let mut spec = reopened["parts"][0]["spec"].clone();
        spec["data"]["messages"][2]["reply"] = json!(false);
        spec["data"]["messages"].as_array_mut().unwrap().push(json!({"from":"app","to":"user","label":"ホーム画面を表示","reply":true}));
        let updated = execute_request(json!({"op":"apply_operations","document":reopened,"expected_revision":reopened["revision"],"expected_hash":reopened["hash"],
            "operations":[{"op":"update_part","slide_id":"s3","id":"guided-part-1","spec":spec}]})).unwrap();
        assert!(updated["render_warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "PART_ACCESSIBILITY_REBUILT"), "{language}: {updated}");
        let entry = issue139_description(&updated["document"]);
        let rebuilt = if language == "ja" { ISSUE139_JAPANESE.replace("へ（応答）：トークンを発行", "へ：トークンを発行") + "5. 社内アプリから利用者へ（応答）：ホーム画面を表示。" }
            else { ISSUE139_ENGLISH.replace(", reply (トークンを発行)", " (トークンを発行)") + "; 5. 社内アプリ -> 利用者, reply (ホーム画面を表示)" };
        assert_eq!((entry["description"].as_str().unwrap(), &entry["generated"]), (rebuilt.as_str(), &json!(true)), "{language}");
    }
    // The text of the other language is recognised too, and without a creation record (`ledger_notes: full`) it stays in that language.
    let rewrite = |document: &Value, description: &str| execute_request(json!({"op":"set_accessibility","document":document,"expected_revision":document["revision"],"slide_id":"s3","element_id":"guided-part-1",
        "metadata":{"title":"サインインの流れ","description":description}})).unwrap()["document"].clone();
    for (language, ledger_notes, stored, rebuilt_in_japanese) in [("ja", "full", ISSUE139_ENGLISH, false), ("en", "full", ISSUE139_JAPANESE, true), ("ja", "summary", ISSUE139_ENGLISH, true)] {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"issue139-forms","input":input(language, ledger_notes)})).unwrap();
        let reopened = reopen(&rewrite(&created["document"], stored));
        assert_eq!(issue139_description(&reopened), json!({"title":"サインインの流れ","description":stored,"generated":true}), "{language} {ledger_notes}");
        let mut spec = reopened["parts"][0]["spec"].clone();
        spec["data"]["messages"].as_array_mut().unwrap().truncate(1);
        let updated = execute_request(json!({"op":"update_part","document":reopened,"expected_revision":reopened["revision"],"slide_id":"s3","id":"guided-part-1","spec":spec})).unwrap();
        assert_eq!(issue139_description(&updated["document"])["description"], if rebuilt_in_japanese { "サインインの流れ。参加者：利用者、社内アプリ、認証基盤。メッセージ：1. 利用者から社内アプリへ：アプリを開く。" }
            else { "サインインの流れ. Participants: 利用者; 社内アプリ; 認証基盤. Messages: 1. 利用者 -> 社内アプリ (アプリを開く)" }, "{language} {ledger_notes}");
    }
    // A description that is neither is the user's and stays.
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue139-user","input":input("ja", "summary")})).unwrap();
    let reopened = reopen(&rewrite(&created["document"], "利用者がサインインする流れ"));
    assert_eq!(issue139_description(&reopened), json!({"title":"サインインの流れ","description":"利用者がサインインする流れ"}));
}

/// Issue #158: the validation of a guided input called a chart with a line break in a label ready.
#[test]
fn issue158_a_line_break_in_a_chart_label_is_a_diagnostic_with_its_path() {
    for (path, place) in [("/data/categories/1", "categories[1]"), ("/data/series/0/name", "series[0].name"), ("/data/x_axis", "x_axis"), ("/data/y_axis", "y_axis")] {
        let mut input = catalog_brief("vertical-bar-graph/balanced");
        input["authoring"] = json!({"context":"reading","ledger_notes":"none"});
        assert_eq!(execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["ready"], true);
        *input["slides"][0]["part"].pointer_mut(path).unwrap() = json!("Two\nlines");
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
        assert_eq!(checked["ready"], false, "{checked}");
        let found = checked["diagnostics"].as_array().unwrap();
        assert_eq!((found[0]["code"].as_str(), found[0]["path"].as_str()), (Some("PART_INVALID"), Some(path)), "{checked}");
        assert!(found[0]["message"].as_str().unwrap().contains(&format!("{place} must be one line")), "{checked}");
        assert!(execute_request(json!({"op":"create_guided_presentation","id":"issue158","input":input})).is_err());
    }
}

/// Issue #159: the checks of guided creation name the node whose label is drawn smaller than its `font_size`, with the field as path. The
/// fit of the diagram to the body of the slide scales every text and is no reduction.
#[test]
fn issue159_guided_checks_name_the_node_whose_label_is_drawn_smaller() {
    let node = |id: &str, x: u32, width: u32, height: u32| json!({"id":id,"label":"OpenTelemetryCollectorExporter","font_size":40,"x":x,"y":100,"width":width,"height":height});
    let input = issue92_input(json!({"version":1,"title":"流れ","nodes":[node("wide", 24, 700, 120), node("narrow", 800, 300, 90)],"edges":[]}));
    let checked = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap();
    assert_eq!(checked["ready"], true, "{checked}");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"issue159","input":input})).unwrap();
    for (name, warnings) in [("validate", &checked["warnings"]), ("create", &created["validation"]["warnings"])] {
        let shown: Vec<_> = warnings.as_array().unwrap_or_else(|| panic!("{name}: {checked}")).iter().map(|warning| (warning["code"].as_str().unwrap(), warning["path"].as_str().unwrap_or_default())).collect();
        assert_eq!(shown, [("GRAPH_NODE_LABEL_SHRUNK", "/data/graph/nodes/1/font_size")], "{name}");
        let message = warnings[0]["message"].as_str().unwrap();
        assert!(message.starts_with("Node 'narrow' of diagram 'guided-part-1': Node label is drawn at ") && message.contains("instead of 40.0px (") && message.contains("at the scale of the part)"), "{message}");
    }
}

/// Issue #163: guided validation points at the title or subtitle of a part that does not fit, as it does at any other text of the part.
#[test]
fn issue163_a_part_subtitle_that_does_not_fit_is_a_diagnostic_with_its_path() {
    let diagram = json!({"version":1,"preset":"diagram/custom","title":"Flow","subtitle":"あ".repeat(120),"data":{"kind":"diagram","graph":{"version":1,"title":"Flow","subtitle":"あ".repeat(120),
        "nodes":[{"id":"a","label":"Check","x":40,"y":140,"width":240,"height":100},{"id":"b","label":"Act","x":600,"y":140,"width":240,"height":100}],"edges":[{"id":"e","source":"a","target":"b"}]}}});
    let mut gantt = execute_request(json!({"op":"part_catalog"})).unwrap()["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == "gantt-chart/balanced").unwrap()["example"].clone();
    gantt["subtitle"] = json!("First line\nsecond line\nthird line");
    for (name, spec) in [("diagram", diagram), ("gantt", gantt)] {
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":part_brief(spec)})).unwrap();
        let found = checked["diagnostics"].as_array().unwrap().iter().find(|diagnostic| diagnostic["code"] == "PART_TEXT_OVERFLOW").unwrap_or_else(|| panic!("{name}: {checked}"));
        assert_eq!(found["path"], "/subtitle", "{name}: {found}");
        assert!(found["measured_px"].as_u64().unwrap() > found["available_px"].as_u64().unwrap(), "{name}: {found}");
        assert!(found["message"].as_str().unwrap().contains("shorten it"), "{name}: {found}");
    }
}


/// The diagram of a guided slide keeps the text sizes of its deck on another page. With another design it has the colors there that it has on the usual page.
#[test]
fn a_guided_diagram_takes_the_colors_of_a_design_on_another_page() {
    let asked = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let resized = |document: &Value, width: u32, height: u32| asked(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":width,"height":height,"mode":"scale"}))["document"].clone();
    let designed = |document: &Value| {
        let deck = asked(json!({"op":"apply_design_preset","deck":document["deck"],"origin":document["origin"],"parts":document["parts"],"preset_id":"pop","include_warnings":true}))["deck"].clone();
        asked(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))["document"].clone()
    };
    let shape = |document: &Value| { let mut fills = Vec::new(); collect_fills(&first_part(document), &mut fills); fills };
    let created = execute_request(json!({"op":"create_guided_presentation","id":"guided-page","input":issue148_input("reading")})).unwrap()["document"].clone();
    let there = resized(&created, 1920, 1080);
    let (usual, large) = (designed(&created), designed(&there));
    assert_eq!(shape(&large), shape(&usual));
    assert_ne!(large["deck"]["design"]["theme"], there["deck"]["design"]["theme"]);
    assert_eq!((&large["parts"][0]["stale"], &large["parts"][0]["scaled"]["across"], &large["parts"][0]["text_finish"]), (&json!(true), &json!(1.5), &created["parts"][0]["text_finish"]));
    let back = resized(&large, 1280, 720);
    let mut spec = back["parts"][0]["spec"].clone();
    spec["data"]["graph"]["nodes"][1]["label"] = json!("変換と検査");
    assert_eq!(update_first_part(&back, &spec).unwrap()["document"]["parts"][0]["stale"], false);
}

fn collect_fills(element: &Value, fills: &mut Vec<Value>) {
    for field in ["fill", "stroke", "color"] { if let Some(color) = element.get(field) { fills.push(color.clone()); } }
    for child in element["children"].as_array().into_iter().flatten() { collect_fills(child, fills); }
}


/// Guided creation fits a part to the body of its slide, which may have another shape than the frame that the part was drawn for. The lines of a diagram go with
/// its small circles there too, with their numbers, and so does an icon in a circle.
#[test]
fn the_lines_of_a_diagram_go_with_its_circles_into_the_body_of_a_guided_slide() {
    let node = |id: &str, label: &str, x: i32, y: i32| json!({"id":id,"label":label,"kind":"ellipse","x":x,"y":y,"width":110,"height":110,"font_size":14});
    let mut marked = node("d", "済", 900, 100);
    marked["icon"] = json!({"base64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==","mime_type":"image/png","alt":"Synthetic mark"});
    let graph = json!({"version":1,"title":"流れ","show_title":false,"nodes":[node("a", "受付", 100, 100), node("b", "確認", 100, 360), node("c", "送付", 500, 100), marked],
        "edges":[{"id":"down","source":"a","target":"b"},{"id":"across","source":"a","target":"c","source_port":"top","target_port":"bottom","route":"straight","badge":{"number":1,"position":0.3}},{"id":"bent","source":"b","target":"c","route":"elbow","source_port":"right","target_port":"bottom"}]});
    for (name, settings) in ISSUE139_CONTEXTS.iter().take(2) {
        for (width, height) in [(1152, 512), (900, 512), (760, 480)] {
            let part = json!({"version":1,"preset":"diagram/custom","title":"流れ","data":{"kind":"diagram","graph":graph},"layout":{"x":64,"y":144,"width":width,"height":height,"show_title":false}});
            let created = execute_request(json!({"op":"create_guided_presentation","id":"circles","input":issue140_input(part, "/data/graph/nodes/0/label", serde_json::from_str(settings).unwrap())})).unwrap_or_else(|error| panic!("{name} {width}x{height}: {error}"));
            let part = issue140_part(&created);
            let field = |element: &Value, name: &str| element[name].as_f64().unwrap();
            let lines = issue139_children(&part, "connector");
            assert_eq!(lines.len(), 3);
            for line in lines {
                let points = line["routing"]["points"].as_array().unwrap();
                for (end, point) in [("start", &points[0]), ("end", points.last().unwrap())] {
                    let circle = part["children"].as_array().unwrap().iter().find(|child| child["id"] == line[end]["element_id"]).unwrap();
                    let away = |at: usize, start: &str, extent: &str| (field(line, start) + point[at].as_f64().unwrap() * field(line, extent) - field(circle, start)) / field(circle, extent) * 2.0 - 1.0;
                    let reach = away(0, "x", "width").hypot(away(1, "y", "height"));
                    assert!((reach - 1.0).abs() < 0.01, "{name} {width}x{height}: {} {end} is {reach:.3} of the way to the outline", line["id"]);
                }
            }
            let named = |ending: &str| part["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().unwrap().ends_with(ending)).unwrap();
            let middle = |element: &Value| [field(element, "x") + field(element, "width") / 2.0, field(element, "y") + field(element, "height") / 2.0];
            let (line, number) = (named("-e-across"), middle(named("-eb-across")));
            let [start, end] = [0, 1].map(|index| { let point = &line["routing"]["points"][index]; [field(line, "x") + point[0].as_f64().unwrap() * field(line, "width"), field(line, "y") + point[1].as_f64().unwrap() * field(line, "height")] });
            let way = [end[0] - start[0], end[1] - start[1]];
            let beside = (way[0] * (number[1] - start[1]) - way[1] * (number[0] - start[0])).abs() / way[0].hypot(way[1]);
            assert!(beside < 0.05, "{name} {width}x{height}: the number is {beside:.2} beside its line");
            let (circle, icon) = (named("-n-d"), named("-ni-d"));
            let corners = [0.0, 1.0].into_iter().flat_map(|right| [0.0, 1.0].map(|below| [field(icon, "x") + field(icon, "width") * right, field(icon, "y") + field(icon, "height") * below]));
            let radius = field(circle, "width") / 2.0;
            assert!(corners.into_iter().all(|corner| (corner[0] - middle(circle)[0]).hypot(corner[1] - middle(circle)[1]) < radius), "{name} {width}x{height}: the icon is not in its circle");
        }
    }
}

/// Each drawing of a part gives its chart another ID, and only the last of them is in the document.
#[test]
fn a_part_that_a_batch_draws_twice_is_reported_as_it_leaves_it() {
    let created = execute_request(json!({"op":"create_guided_presentation","id":"drawn-twice","input":issue109_input()})).unwrap();
    let document = &created["document"];
    let operations: Vec<_> = [40, 70].map(|value| {
        let mut spec = document["parts"][1]["spec"].clone();
        spec["data"]["series"][0]["values"] = json!([value, 50, 60]);
        json!({"op":"update_part","slide_id":"s2","id":"guided-part-2","spec":spec})
    }).into();
    let answer = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations})).unwrap();
    let chart = answer["document"]["deck"]["slides"][1]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-2").unwrap()["children"]
        .as_array().unwrap().iter().find(|child| child["type"] == "chart").unwrap()["id"].as_str().unwrap();
    let named: Vec<_> = answer["render_warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "PART_ACCESSIBILITY_REBUILT" && warning["element_id"] != "guided-part-2")
        .map(|warning| warning["element_id"].as_str().unwrap()).collect();
    assert_eq!(named, [chart]);
}

/// The entries of a list get IDs above the numbers of the slides, in the document alone: the record of the input is what its author wrote.
#[test]
fn the_entries_of_a_guided_list_have_ids() {
    let spec = json!({"version":1,"preset":"list/icon-rows","title":"Reasons","data":{"kind":"icon_rows","rows":[{"label":"Order","detail":"Everything has its place."},{"label":"Access","detail":"Everybody finds it."}]}});
    let mut input = part_brief(spec);
    input["slides"][0]["id"] = json!("s2");
    input["authoring"]["ledger_notes"] = json!("none");
    let created = execute_request(json!({"op":"create_guided_presentation","id":"entries","input":input})).unwrap();
    let document = &created["document"];
    let rows = document["parts"][0]["spec"]["data"]["rows"].as_array().unwrap();
    assert_eq!(rows.iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>(), ["i3", "i4"]);
    let children = document["deck"]["slides"][0]["elements"][4]["children"].as_array().unwrap();
    assert!(children.iter().any(|child| child["id"] == "guided-part-1.i3.text"), "{:?}", children.iter().map(|child| &child["id"]).collect::<Vec<_>>());
    assert!(document["guided_record"]["input"]["slides"][0]["part"]["data"]["rows"].as_array().unwrap().iter().all(|row| row.get("id").is_none()));
    assert_eq!(document["parts"][0]["stale"], false);
}
