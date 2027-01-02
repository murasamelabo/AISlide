use aislide_core::{editing::create_with_setup, execute_request, setup::Setup};
use serde_json::{json, Value};

fn document(preset: Option<&str>) -> Value {
    let setup = Setup { design_preset: Some(preset.unwrap_or("none").into()), ..Default::default() };
    serde_json::to_value(create_with_setup("pattern".into(), "Synthetic patterns".into(), &setup).unwrap()).unwrap()
}

fn compose(document: &Value, spec: Value) -> Result<Value, String> {
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
        "operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":spec}]})).map_err(|error| error.to_string())
}

fn tokens(document: &Value) -> Value { execute_request(json!({"op":"design_tokens","deck":document["deck"]})).unwrap() }

fn slide(result: &Value) -> &Value { &result["document"]["deck"]["slides"][0] }

fn element<'a>(slide: &'a Value, id: &str) -> &'a Value {
    slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap_or_else(|| panic!("missing element {id} in {}", slide["elements"]))
}

fn frame(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|key| element[key].as_f64().unwrap()) }

fn within(inner: [f64; 4], outer: [f64; 4]) -> bool {
    inner[0] >= outer[0] - 0.01 && inner[1] >= outer[1] - 0.01 && inner[0] + inner[2] <= outer[0] + outer[2] + 0.01 && inner[1] + inner[3] <= outer[1] + outer[3] + 0.01
}

/// The languages of a text. One without paragraphs is Japanese in the file: see `a_composed_text_states_a_language_only_where_an_open_text_has_another`.
fn languages(element: &Value) -> Vec<String> {
    let Some(paragraphs) = element["format"]["paragraphs"].as_array() else { return vec!["ja-JP".into()]; };
    paragraphs.iter().flat_map(|paragraph| paragraph["runs"].as_array().unwrap().iter()).filter(|run| !run["text"].as_str().unwrap().is_empty())
        .map(|run| run["style"]["language"].as_str().unwrap().to_owned()).collect()
}

fn token_frame(tokens: &Value, name: &str) -> [f64; 4] { ["x", "y", "width", "height"].map(|key| tokens["frames"][name][key].as_f64().unwrap()) }

fn no_preflight_errors(result: &Value) {
    let report = execute_request(json!({"op":"preflight_presentation","document":result["document"]})).unwrap();
    let errors: Vec<&Value> = report["findings"].as_array().unwrap().iter().filter(|finding| finding["severity"] == "error").collect();
    assert!(errors.is_empty(), "preflight errors: {errors:?}");
}

fn assert_round_trip(result: &Value) {
    let undone = execute_request(json!({"op":"undo_transaction","document":result["document"],"expected_revision":result["document"]["revision"],"receipt":result["receipt"]})).unwrap();
    assert!(undone["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().is_empty());
    let exported = execute_request(json!({"op":"export_presentation","document":result["document"]})).unwrap();
    execute_request(json!({"op":"open_presentation","id":"pattern-reopened","base64":exported["base64"]})).unwrap();
}

fn png(width: u32, height: u32) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let image = image::RgbImage::from_fn(width, height, |x, y| image::Rgb([(x * 255 / width) as u8, (y * 255 / height) as u8, 160]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(image).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
    STANDARD.encode(bytes)
}

fn card(label: &str, detail: &str) -> Value { json!({"kind":"cards","items":[{"label":label,"detail":detail}]}) }

#[test]
fn columns_keep_master_decorations_token_sizes_and_language_tags_in_english_and_japanese() {
    for (language, title, items) in [
        ("en-US", "Three pillars of the synthetic plan", [("Clarity", "One message per slide."), ("Evidence", "Every number names its source."), ("Action", "Close with a decision and owner.")]),
        ("ja-JP", "\u{8a08}\u{753b}\u{3092}\u{652f}\u{3048}\u{308b}\u{4e09}\u{3064}\u{306e}\u{67f1}", [("\u{660e}\u{78ba}\u{3055}", "1\u{679a}\u{306b}1\u{30e1}\u{30c3}\u{30bb}\u{30fc}\u{30b8}\u{3002}"), ("\u{6839}\u{62e0}", "\u{6570}\u{5024}\u{306b}\u{306f}\u{51fa}\u{5178}\u{3092}\u{793a}\u{3059}\u{3002}"), ("\u{884c}\u{52d5}", "\u{6c7a}\u{5b9a}\u{3068}\u{62c5}\u{5f53}\u{3067}\u{7d50}\u{3076}\u{3002}")]),
    ] {
        let before = document(Some("trust"));
        let tokens = tokens(&before);
        let spec = json!({"title":title,"footer":"Synthetic example","pattern":{"id":"columns/3"},"slots":{
            "column-1":card(items[0].0, items[0].1),"column-2":card(items[1].0, items[1].1),"column-3":card(items[2].0, items[2].1)}});
        let result = compose(&before, spec).unwrap();
        let composed = slide(&result);
        assert_eq!(composed["layout_id"], "preset-title-only");
        assert!(composed.get("hide_master_graphics").is_none_or(|value| value == false), "preset decorations stay visible");
        assert_eq!(composed["title"], title);
        let heading = element(composed, "c-title");
        assert_eq!(heading["font_size"], tokens["type_scale"]["title"]);
        assert_eq!(frame(heading), token_frame(&tokens, "title"));
        let body = token_frame(&tokens, "body");
        // Three cards with a line each may take one of the larger sizes of the design, and their padding grows with it.
        let (size, scale) = (element(composed, "c-column-1")["font_size"].clone(), &tokens["type_scale"]);
        assert!(size == scale["body"] || scale["steps"].as_array().unwrap().contains(&size), "{language}: {size}");
        for index in 1..=3 {
            let column = element(composed, &format!("c-column-{index}"));
            assert_eq!(column["type"], "shape");
            assert_eq!(column["font_size"], size, "all slots of a slide have one text size");
            assert_eq!(column["fill"], "@lt2");
            assert!(within(frame(column), body), "column {index} stays in the token body");
            let (padding, least) = (column["format"]["padding"]["left"].as_f64().unwrap(), tokens["card"]["padding"].as_f64().unwrap());
            assert!(padding >= least && padding <= least * 1.5, "{language}: {padding}");
            assert_eq!(languages(column), vec![language; 2], "card runs carry {language}");
            assert_eq!((column["preset"].as_str(), column["stroke_width"].as_f64()), (Some("roundRect"), Some(0.0)), "a pale area with round corners");
        }
        assert!(composed["elements"].as_array().unwrap().iter().all(|element| !element["id"].as_str().unwrap().ends_with("-rule")), "and no line along its edge");
        let gap = frame(element(composed, "c-column-2"))[0] - (frame(element(composed, "c-column-1"))[0] + frame(element(composed, "c-column-1"))[2]);
        assert_eq!(gap, tokens["gaps"]["support"].as_f64().unwrap(), "columns use the preset support gap");
        assert_eq!(languages(heading), vec![language]);
        assert_eq!(element(composed, "c-footer")["font_size"], tokens["type_scale"]["caption"]);
        no_preflight_errors(&result);
        assert_round_trip(&result);
    }
}

#[test]
fn visual_metric_quote_and_flow_patterns_fill_slots_from_tokens() {
    let chart = json!({"kind":"chart","chart":{"kind":"column","categories":["Q1","Q2","Q3"],"series":[{"name":"\u{5408}\u{6210}\u{30c7}\u{30fc}\u{30bf}","values":[3,5,4],"color":"@accent1"}]}});
    let support = json!({"kind":"text","paragraphs":[{"runs":[{"text":"\u{5408}\u{6210}\u{30c7}\u{30fc}\u{30bf}\u{306e}\u{4f8b}\u{3067}\u{3059}\u{3002}"}]}]});
    let result = compose(&document(Some("minimal")), json!({"title":"\u{56db}\u{534a}\u{671f}\u{3054}\u{3068}\u{306e}\u{63a8}\u{79fb}","pattern":{"id":"split/2-1"},"slots":{"primary":chart,"support":support}})).unwrap();
    let composed = slide(&result);
    assert_eq!(element(composed, "c-primary")["type"], "chart");
    assert_eq!(languages(element(composed, "c-support")), vec!["ja-JP"]);
    assert!(frame(element(composed, "c-primary"))[2] > frame(element(composed, "c-support"))[2] * 1.8, "2:1 split");
    no_preflight_errors(&result);

    let before = document(Some("pop"));
    let tokens = tokens(&before);
    let result = compose(&before, json!({"title":"One synthetic number","pattern":{"id":"focus/kpi-hero"},"slots":{
        "metric":{"kind":"metric","value":"42%","label":"Synthetic adoption"},
        "context":{"kind":"text","paragraphs":[{"runs":[{"text":"Share of sample teams using the template."}]}]},
        "evidence":{"kind":"text","paragraphs":[{"runs":[{"text":"Illustrative value; not a measured result."}]}]}}})).unwrap();
    let composed = slide(&result);
    let value = element(composed, "c-metric-value");
    assert_eq!(value["color"], "@accent1");
    assert!(value["font_size"].as_f64().unwrap() > tokens["type_scale"]["body"].as_f64().unwrap());
    assert!(within(frame(value), frame(element(composed, "c-metric"))));
    assert_eq!(languages(element(composed, "c-metric-label")), vec!["en-US"]);
    no_preflight_errors(&result);

    let result = compose(&document(Some("luxury")), json!({"title":"\u{5f15}\u{7528}","pattern":{"id":"text/quote"},"slots":{
        "quote":{"kind":"quote","text":"\u{826f}\u{3044}\u{8cc7}\u{6599}\u{306f}\u{3001}\u{7d50}\u{8ad6}\u{304b}\u{3089}\u{59cb}\u{307e}\u{308b}\u{3002}","attribution":"Synthetic interview, 2026"}}})).unwrap();
    let composed = slide(&result);
    assert_eq!(element(composed, "c-attribution")["text"], "Synthetic interview, 2026", "attribution fills the pattern's attribution slot");
    assert_eq!(languages(element(composed, "c-quote")), vec!["ja-JP"]);
    assert_eq!(composed["layout_id"], "preset-statement", "the layout has the mark of a quotation");
    assert!(compose(&document(Some("luxury")), json!({"title":"Quote","pattern":{"id":"text/quote"},"slots":{"quote":{"kind":"quote","text":"Unattributed words."}}})).unwrap_err().contains("attribution"));

    let result = compose(&document(Some("stylish")), json!({"title":"Synthetic flow","pattern":{"id":"sequence/steps-h"},"slots":{
        "step-1":card("Collect", "Record the source."),"step-2":card("Check", "Reconcile totals."),"step-3":card("Share", "State uncertainty.")}})).unwrap();
    let composed = slide(&result);
    for index in 1..=2 {
        let arrow = element(composed, &format!("c-connector-{index}"));
        assert_eq!(arrow["preset"], "rightArrow");
        assert!(frame(arrow)[0] > frame(element(composed, &format!("c-step-{index}")))[0]);
    }
    assert!(composed["elements"].as_array().unwrap().iter().all(|element| element["id"] != "c-connector-3"), "count is inferred from the supplied steps");
    no_preflight_errors(&result);

    let result = compose(&document(Some("trust")), json!({"title":"\u{624b}\u{9806}","pattern":{"id":"sequence/steps-v","count":3},"slots":{
        "step-1":{"kind":"text","paragraphs":[{"runs":[{"text":"\u{53ce}\u{96c6}\u{3059}\u{308b}"}]}]},"step-2":{"kind":"text","paragraphs":[{"runs":[{"text":"\u{78ba}\u{8a8d}\u{3059}\u{308b}"}]}]},"step-3":{"kind":"text","paragraphs":[{"runs":[{"text":"\u{5171}\u{6709}\u{3059}\u{308b}"}]}]}}})).unwrap();
    let composed = slide(&result);
    for index in 1..=3 {
        let badge = element(composed, &format!("c-marker-{index}"));
        assert_eq!((badge["preset"].as_str(), badge["text"].as_str()), (Some("ellipse"), Some(index.to_string().as_str())));
    }
    no_preflight_errors(&result);
}

#[test]
fn arrows_point_from_each_slot_to_the_next_when_patterns_are_mirrored() {
    let image = png(64, 48);
    let screen = |alt: &str| json!({"kind":"image","base64":image,"mime_type":"image/png","alt":alt});
    let cases = [
        ("split/1-arrow-1", json!({"before":card("Before", "First state"),"after":card("After", "Next state")}), vec![("arrow", "before", "after")]),
        ("sequence/steps-h", json!({"step-1":card("Collect", "Record the source."),"step-2":card("Check", "Reconcile totals."),"step-3":card("Share", "State uncertainty.")}),
            vec![("connector-1", "step-1", "step-2"), ("connector-2", "step-2", "step-3")]),
        ("media/image-steps", json!({"image-1":screen("Synthetic first screen"),"step-1":card("Open", "Start the sample."),"image-2":screen("Synthetic second screen"),"step-2":card("Save", "Keep the result.")}),
            vec![("connector-1", "step-1", "step-2")]),
    ];
    for (pattern, slots, arrows) in &cases {
        for mirror in [false, true] {
            let result = compose(&document(Some("trust")), json!({"title":"Synthetic direction","pattern":{"id":pattern,"mirror":mirror},"slots":slots})).unwrap();
            let composed = slide(&result);
            let center = |id: &str| { let bounds = frame(element(composed, &format!("c-{id}"))); bounds[0] + bounds[2] / 2.0 };
            for (arrow, from, to) in arrows {
                assert_eq!(center(from) > center(to), mirror, "{pattern} mirror={mirror} orders {from} and {to}");
                assert!(center(arrow) > center(from).min(center(to)) && center(arrow) < center(from).max(center(to)), "{pattern} {arrow} sits between {from} and {to}");
                let shape = element(composed, &format!("c-{arrow}"));
                let expected = if mirror { "leftArrow" } else { "rightArrow" };
                assert_eq!((shape["preset"].as_str(), shape["rotation"].as_f64()), (Some(expected), Some(0.0)), "{pattern} mirror={mirror} {arrow} must point from {from} to {to}");
            }
            no_preflight_errors(&result);
            if mirror { assert_round_trip(&result); }
        }
    }
}

#[test]
fn tables_images_bands_and_full_page_patterns_compose_natively() {
    let rows = json!([["\u{9805}\u{76ee}","\u{73fe}\u{72b6}","\u{5bfe}\u{5fdc}"],["\u{54c1}\u{8cea}","\u{672a}\u{6e2c}\u{5b9a}","\u{8a08}\u{6e2c}\u{3059}\u{308b}"],["\u{901f}\u{5ea6}","\u{4e0d}\u{660e}","\u{6bd4}\u{8f03}\u{3059}\u{308b}"]]);
    let result = compose(&document(Some("dynamic")), json!({"title":"\u{6bd4}\u{8f03}","pattern":{"id":"compare/table-full"},"slots":{
        "table":{"kind":"table","rows":rows},"decision":{"kind":"callout","text":"\u{307e}\u{305a}\u{54c1}\u{8cea}\u{3092}\u{8a08}\u{6e2c}\u{3059}\u{308b}\u{3002}"}}})).unwrap();
    let composed = slide(&result);
    assert_eq!(element(composed, "c-table")["type"], "table");
    let decision = element(composed, "c-decision");
    assert_eq!((decision["fill"].as_str(), decision["color"].as_str(), decision["bold"].as_bool()), (Some("@dk1"), Some("@lt1"), Some(true)), "the message of this design is a dark band");
    no_preflight_errors(&result);

    let images = [png(64, 48), png(48, 64), png(64, 64)];
    let slots = json!({
        "image-1":{"kind":"image","base64":images[0],"mime_type":"image/png","alt":"Synthetic landscape gradient"},
        "image-2":{"kind":"image","base64":images[1],"mime_type":"image/png","alt":"Synthetic portrait gradient","fit":"cover"},
        "image-3":{"kind":"image","base64":images[2],"mime_type":"image/png","alt":"Synthetic square gradient"},
        "caption-1":{"kind":"label","text":"Landscape"},"caption-2":{"kind":"label","text":"Portrait, cropped"},"caption-3":{"kind":"label","text":"\u{6b63}\u{65b9}\u{5f62}"}});
    let result = compose(&document(Some("public")), json!({"title":"Synthetic gallery","pattern":{"id":"media/gallery-3"},"slots":slots})).unwrap();
    let composed = slide(&result);
    let contained = frame(element(composed, "c-image-1"));
    assert!((contained[2] / contained[3] - 64.0 / 48.0).abs() < 0.01, "contain keeps the image aspect");
    let covered = element(composed, "c-image-2");
    assert!(covered["crop"]["top"].as_f64().unwrap() > 0.0 && covered["crop"]["bottom"].as_f64().unwrap() > 0.0, "cover crops the long axis");
    assert_eq!(languages(element(composed, "c-caption-3")), vec!["ja-JP"]);
    no_preflight_errors(&result);
    assert!(compose(&document(Some("public")), json!({"title":"Gallery","pattern":{"id":"focus/image-caption"},"slots":{"image":{"kind":"image","base64":images[0],"mime_type":"image/png","alt":" "},"caption":{"kind":"label","text":"Caption"}}})).unwrap_err().contains("alt"));

    let result = compose(&document(Some("trust")), json!({"title":"Synthetic alternatives","pattern":{"id":"split/1-1","message_band":true},"slots":{
        "left":card("Option A", "Lower cost, slower."),"right":card("Option B", "Higher cost, faster."),"message":{"kind":"callout","text":"Choose after measuring the baseline."}}})).unwrap();
    assert!(frame(element(slide(&result), "c-message"))[1] > frame(element(slide(&result), "c-left"))[1]);

    let before = document(Some("trust"));
    let tokens = tokens(&before);
    let result = compose(&before, json!({"title":"\u{7b2c}2\u{7ae0} \u{691c}\u{8a3c}","pattern":{"id":"structure/section"},"slots":{"number":{"kind":"label","text":"02"}}})).unwrap();
    let composed = slide(&result);
    let title = element(composed, "c-title");
    let layout = before["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["id"] == composed["layout_id"]).unwrap();
    assert_eq!(title["font_size"], element(layout, "title")["font_size"], "a section title has the size of its layout");
    assert!(title["font_size"].as_f64().unwrap() > tokens["type_scale"]["display"].as_f64().unwrap(), "it is larger than other display text, because it has the page for itself");
    assert!(within(frame(title), token_frame(&tokens, "full_page")));
    assert_eq!(composed["elements"].as_array().unwrap().iter().filter(|element| element["id"] == "c-title").count(), 1);

    let plain = document(None);
    let result = compose(&plain, json!({"title":"Neutral design","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":"Defaults apply without a preset."}}})).unwrap();
    let composed = slide(&result);
    assert_eq!(composed["layout_id"], "blank");
    assert_eq!(composed["hide_master_graphics"], true, "unknown masters stay hidden as in block mode");
    let tokens = self::tokens(&plain);
    assert_eq!(element(composed, "c-statement")["font_size"], 80.0, "the statement is the headline of its slide and has the page for itself");
    assert!(element(composed, "c-title")["font_size"].as_f64().unwrap() * 2.0 < tokens["type_scale"]["display"].as_f64().unwrap(), "and the title the label above it");
    assert_round_trip(&result);
}

#[test]
fn managed_parts_and_graphs_fill_pattern_slots_with_advised_fit() {
    let graph = json!({"kind":"graph","input":{"version":1,"title":"","show_title":false,"columns":2,"nodes":[{"id":"source","label":"Source"},{"id":"target","label":"Target"}],"edges":[{"id":"flow","source":"source","target":"target"}]}});
    let result = compose(&document(Some("trust")), json!({"title":"Synthetic architecture","pattern":{"id":"focus/full-band"},"slots":{
        "primary":graph,"message":{"kind":"callout","text":"Synthetic topology for layout testing."}}})).unwrap();
    assert!(result["diagnostics"]["findings"].is_array(), "composed diagrams report graph diagnostics");
    let parts = result["document"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0]["element_id"], "c-primary");
    let layout = &parts[0]["spec"]["layout"];
    let tokens = tokens(&document(Some("trust")));
    assert_eq!(layout["x"], tokens["frames"]["body"]["x"]);
    let result = compose(&document(Some("trust")), json!({"title":"Synthetic steps","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"steps","items":[{"label":"Check"},{"label":"Act"}]}}})).unwrap();
    assert_eq!(result["document"]["parts"][0]["spec"]["preset"], "list-horizontal/labeled");
    assert_round_trip(&result);
}

#[test]
fn pattern_mode_rejects_ambiguous_or_unfitting_input_atomically() {
    let before = document(Some("trust"));
    let base = |pattern: Value, slots: Value| json!({"title":"Synthetic","pattern":pattern,"slots":slots});
    let three = json!({"column-1":card("A","a"),"column-2":card("B","b"),"column-3":card("C","c")});
    let mut extra = three.clone(); extra["column-4"] = card("D", "d");
    let mut missing = three.clone(); missing.as_object_mut().unwrap().remove("column-3");
    let long = "止まらずに続いていく見本の文。".repeat(20);
    for (spec, message) in [
        (base(json!({"id":"columns/3"}), extra), "has no slot column-4"),
        (base(json!({"id":"columns/3"}), missing), "requires slots column-3"),
        (base(json!({"id":"sequence/steps-h"}), json!({"step-1":card("A","a"),"step-2":card("B","b"),"connector-1":card("X","x")})), "marker slot"),
        (base(json!({"id":"focus/full"}), json!({"primary":card("A","a")})), "accepting"),
        (base(json!({"id":"no/such-pattern"}), three.clone()), "unknown layout pattern"),
        (base(json!({"id":"focus/statement"}), json!({"statement":{"kind":"statement","text":long}})), "overflows"),
        (json!({"title":"Synthetic","subtitle":"No","pattern":{"id":"columns/3"},"slots":three}), "no subtitle"),
        (json!({"title":"Synthetic","style":{"body_size":30},"pattern":{"id":"columns/3"},"slots":three}), "omit style"),
        (json!({"title":"Synthetic","pattern":{"id":"columns/3"},"slots":three,"blocks":[{"kind":"callout","text":"x"}]}), "omit blocks"),
        (json!({"title":"Synthetic","slots":three}), "require a pattern"),
        (json!({"title":"Synthetic","blocks":[{"kind":"statement","text":"Legacy blocks stack only"}]}), "require a pattern"),
        (base(json!({"id":"columns/3"}), json!({"column-1":{"kind":"cards","items":[{"label":"A"},{"label":"B"}]},"column-2":card("B","b"),"column-3":card("C","c")})), "holds one card"),
        (json!({"title":"","pattern":{"id":"columns/3"},"slots":three}), "title requires text"),
    ] {
        let error = compose(&before, spec.clone()).expect_err(&format!("expected failure for {spec}"));
        assert!(error.contains(message), "expected {message:?}, got {error}");
    }
    let luxury = document(Some("luxury"));
    let steps: serde_json::Map<String, Value> = (1..=5).map(|index| (format!("step-{index}"), card("Step", "Synthetic"))).collect();
    let error = compose(&luxury, base(json!({"id":"sequence/steps-h"}), Value::Object(steps))).unwrap_err();
    assert!(error.contains("does not fit the design body") && error.contains("sequence/steps-v"), "undersized slots name the fallback: {error}");
    let error = compose(&before, base(json!({"id":"focus/statement"}), json!({"statement":{"kind":"statement","text":long}}))).unwrap_err();
    assert!(error.contains("font sizes are not reduced"), "{error}");
}

#[test]
fn issue60_compose_slide_part_blocks_support_show_title_in_block_and_pattern_modes() {
    let base = document(Some("trust"));
    let six_cards = json!({
        "version": 1,
        "preset": "list-horizontal/icon-cards",
        "title": "Part Heading",
        "subtitle": "Part Subtitle",
        "data": {
            "kind": "icon_cards",
            "columns": 3,
            "message": { "text": "People set direction; automation extends reach.", "detail": "Keep human review at decision boundaries." },
            "cards": (1..=6).map(|index| json!({
                "label": format!("Capability {index}"),
                "caption": "Operating boundary",
                "detail": "Signals, context and controls are managed together across every stage of the workflow.",
                "tag": format!("Stage {index}")
            })).collect::<Vec<_>>()
        }
    });

    // With show_title omitted it defaults to true because the title is nonempty, so the 88px band is reserved and the cards overflow.
    let overflow_with_title = compose(&base, json!({
        "title": "Slide Title",
        "subtitle": "Slide Subtitle",
        "blocks": [{ "kind": "part", "spec": six_cards }]
    })).unwrap_err();
    assert!(overflow_with_title.contains("list-horizontal/icon-cards") && overflow_with_title.contains("does not fit at its fixed font size"), "{overflow_with_title}");

    // A whitespace-only title counts as empty, so no title band is reserved by default and the same cards fit.
    let mut blank_title_cards = six_cards.clone();
    blank_title_cards["title"] = json!("   ");
    let blank_title_composed = compose(&base, json!({
        "title": "Slide Title",
        "subtitle": "Slide Subtitle",
        "blocks": [{ "kind": "part", "spec": blank_title_cards }]
    })).unwrap();
    assert_eq!(blank_title_composed["document"]["parts"][0]["spec"]["layout"]["show_title"], false);

    // Pattern mode derives the same default from the trimmed title.
    let small_part = |title: &str| json!({
        "version": 1,
        "preset": "list-horizontal/icon-cards",
        "title": title,
        "data": { "kind": "icon_cards", "cards": [{ "label": "One", "detail": "First card." }, { "label": "Two", "detail": "Second card." }] }
    });
    for (title, expected) in [("   ", false), ("Part Heading", true)] {
        let composed = compose(&base, json!({
            "title": "Slide Title",
            "pattern": { "id": "focus/full" },
            "slots": { "primary": { "kind": "part", "spec": small_part(title) } }
        })).unwrap();
        assert_eq!(composed["document"]["parts"][0]["spec"]["layout"]["show_title"], expected, "pattern title {title:?}");
    }
    // An explicit show_title: false omits the 88px band, so the same cards fit and spec.title is retained.
    let block_composed = compose(&base, json!({
        "title": "Slide Title",
        "subtitle": "Slide Subtitle",
        "blocks": [{ "kind": "part", "show_title": false, "spec": six_cards }]
    })).unwrap();
    let stored_part = &block_composed["document"]["parts"][0];
    assert_eq!(stored_part["spec"]["title"], "Part Heading");
    assert_eq!(stored_part["spec"]["layout"]["show_title"], false);

    // Updating the composed part from its stored spec preserves show_title: false.
    let mut updated_cards = stored_part["spec"].clone();
    updated_cards["data"]["cards"][0]["label"] = json!("Updated Capability 1");
    let updated = execute_request(json!({
        "op": "update_part",
        "document": block_composed["document"],
        "expected_revision": block_composed["document"]["revision"],
        "slide_id": "slide-1",
        "id": "c-b0",
        "spec": updated_cards
    })).unwrap();
    assert_eq!(updated["document"]["parts"][0]["spec"]["layout"]["show_title"], false);

    // Interactive and custom-diagram parts keep their title when the band is hidden.
    let interactive_spec = json!({
        "version": 1,
        "preset": "interactive/summary",
        "title": "Interactive Summary",
        "subtitle": "",
        "data": {
            "kind": "interactive",
            "spec": {
                "version": 1,
                "template": "summary",
                "source": "Synthetic source",
                "groups": [],
                "dimensions": [],
                "items": [
                    { "id": "item-1", "label": "Item 1", "detail": "First item detail.", "action": "Review item 1" },
                    { "id": "item-2", "label": "Item 2", "detail": "Second item detail.", "action": "Review item 2" }
                ],
                "initial_state": { "selected_id": "item-1", "dimension": 0, "scale": "linear" }
            }
        }
    });
    let diagram_spec = json!({
        "version": 1,
        "preset": "diagram/custom",
        "title": "Custom Flow",
        "subtitle": "",
        "data": {
            "kind": "diagram",
            "graph": {
                "version": 1,
                "title": "Custom Flow",
                "subtitle": "",
                "nodes": [
                    { "id": "n1", "label": "Source", "x": 64.0, "y": 120.0, "width": 200.0, "height": 88.0 },
                    { "id": "n2", "label": "Target", "x": 360.0, "y": 120.0, "width": 200.0, "height": 88.0 }
                ],
                "edges": [{ "id": "e1", "source": "n1", "target": "n2" }]
            }
        }
    });

    for candidate in [&interactive_spec, &diagram_spec] {
        let block_res = compose(&base, json!({
            "title": "Slide Title",
            "blocks": [{ "kind": "part", "show_title": false, "spec": candidate }]
        })).unwrap();
        assert_eq!(block_res["document"]["parts"][0]["spec"]["layout"]["show_title"], false);
        assert_eq!(block_res["document"]["parts"][0]["spec"]["title"], candidate["title"]);

        let pattern_res = compose(&base, json!({
            "title": "Slide Title",
            "pattern": { "id": "focus/full" },
            "slots": { "primary": { "kind": "part", "show_title": false, "spec": candidate } }
        })).unwrap();
        assert_eq!(pattern_res["document"]["parts"][0]["spec"]["layout"]["show_title"], false);
        assert_eq!(pattern_res["document"]["parts"][0]["spec"]["title"], candidate["title"]);
        if candidate["preset"] == "interactive/summary" {
            // The design body is shorter than the titled interactive minimum (480), so this placement relies on the 400 minimum.
            let height = pattern_res["document"]["parts"][0]["spec"]["layout"]["height"].as_f64().unwrap();
            assert!((400.0..480.0).contains(&height), "{height}");
        }
    }

    // Interactive parts still require a nonempty title when the band is hidden.
    let mut untitled_interactive = interactive_spec.clone();
    untitled_interactive["title"] = json!("");
    for spec in [
        json!({ "title": "Slide Title", "blocks": [{ "kind": "part", "show_title": false, "spec": untitled_interactive }] }),
        json!({ "title": "Slide Title", "pattern": { "id": "focus/full" }, "slots": { "primary": { "kind": "part", "show_title": false, "spec": untitled_interactive } } }),
    ] {
        let error = compose(&base, spec).unwrap_err();
        assert!(error.contains("interactive.title: nonempty text is required"), "{error}");
    }

    // Explicit show_title: true with an empty title is rejected in both block and pattern modes.
    let mut empty_title_part = six_cards;
    empty_title_part["title"] = json!("   ");
    for spec in [
        json!({ "title": "Slide Title", "blocks": [{ "kind": "part", "show_title": true, "spec": empty_title_part }] }),
        json!({ "title": "Slide Title", "pattern": { "id": "focus/full" }, "slots": { "primary": { "kind": "part", "show_title": true, "spec": empty_title_part } } }),
    ] {
        let error = compose(&base, spec).unwrap_err();
        assert!(error.contains("show_title:true requires a nonempty part title"), "{error}");
    }
}

/// A page in a file that was opened again is the one that the presentation gets before it is saved, whether its slide was in the file already or not. It can be taken off
/// and made once more.
#[test]
fn a_page_of_an_opened_file_is_that_of_a_new_presentation() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let reopened = |document: &Value| { let file = run(json!({"op":"export_presentation","document":document})); run(json!({"op":"open_presentation","id":"opened","base64":file["base64"]}))["document"].clone() };
    let edit = |document: &Value, operations: Value| run(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}));
    let with_slides = |document: &Value| run(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"insert","id":"figures","title":"New"},{"op":"insert","id":"steps","title":"New"}]}))["document"].clone();
    let pages = |more: &str| json!([
        {"op":"compose_slide","slide_id":"figures","id":"f","spec":{"title":format!("Orders grew{more}"),"footer":"Synthetic data","pattern":{"id":"split/1-1"},"slots":{
            "left":{"kind":"chart","chart":{"kind":"column","categories":["Q1","Q2"],"series":[{"name":"Orders","values":[3,5]}]}},"right":{"kind":"image","base64":png(96, 64),"mime_type":"image/png","alt":"A synthetic picture"}}}},
        {"op":"compose_slide","slide_id":"steps","id":"s","spec":{"title":format!("What comes next{more}"),"pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"steps","items":[{"label":"Ask"},{"label":"Check"}]}}}},
        {"op":"update_notes","slide_id":"steps","notes":"What to say here."}
    ]);
    // A page number states in a file what its layout gives it.
    let added = |document: &Value| document["deck"]["slides"].as_array().unwrap()[1..].iter().map(|slide| {
        let mut elements = slide["elements"].clone();
        for element in elements.as_array_mut().unwrap().iter_mut().filter(|element| element["id"].as_str().unwrap().ends_with("-page")) { element["format"]["paragraphs"] = Value::Null; }
        elements
    }).collect::<Vec<_>>();
    let places = |document: &Value| added(document).iter().flat_map(|elements| elements.as_array().unwrap()).map(|element| (element["id"].clone(), element["type"].clone(), element["text"].clone(), frame(element).map(f64::round))).collect::<Vec<_>>();
    let current = |document: &Value| document["parts"].as_array().unwrap().iter().map(|part| (part["slide_id"].clone(), part["element_id"].clone(), part["stale"].clone())).collect::<Vec<_>>();
    // A date and a footer that are switched on for the deck are on each of its slides.
    let dated = |preset| [("date", ""), ("footer", "Harbor office")].into_iter().fold(document(preset), |document, (kind, text)| {
        let field = json!({"master_id":document["deck"]["design"]["masters"][0]["id"],"kind":kind,"reference_date":"2026-12-29","text":text});
        run(json!({"op":"new_document","id":"pattern","deck":run(json!({"op":"set_design_field","deck":document["deck"],"field":field}))}))
    });
    let kinds = |document: &Value, at: usize| document["deck"]["slides"][at]["elements"].as_array().unwrap().iter().filter_map(|element| Some((element["format"]["placeholder"]["kind"].as_str()?.to_owned(), element["text"].clone()))).collect::<Vec<_>>();
    for preset in [None, Some("trust"), Some("dynamic")] {
        let new = with_slides(&dated(preset));
        let expected = edit(&new, pages(""))["document"].clone();
        for text in [("date", "12/29/2026"), ("footer", "Harbor office")] { assert!(kinds(&expected, 2).contains(&(text.0.into(), json!(text.1))), "{preset:?}"); }
        for start in [with_slides(&reopened(&dated(preset))), reopened(&new)] {
            let result = edit(&start, pages(""))["document"].clone();
            for at in [1, 2] { assert_eq!((kinds(&result, at), kinds(&reopened(&result), at)), (kinds(&expected, at), kinds(&expected, at)), "{preset:?}, {at}"); }
        }
    }
    for preset in [None, Some("trust"), Some("dynamic")] {
        let new = with_slides(&document(preset));
        let expected = edit(&new, pages(""))["document"].clone();
        for (case, start) in [("a new slide", with_slides(&reopened(&document(preset)))), ("a slide of the file", reopened(&new))] {
            let result = edit(&start, pages(""));
            assert_eq!(added(&result["document"]), added(&expected), "{preset:?}, {case}");
            assert!(!result["render_warnings"].to_string().contains("DESIGN_ARRANGEMENT_PLAIN"), "{preset:?}, {case}");
            let undone = run(json!({"op":"undo_transaction","document":result["document"],"expected_revision":result["document"]["revision"],"receipt":result["receipt"]}));
            assert_eq!(undone["document"]["hash"], start["hash"], "{preset:?}, {case}");
            let again = reopened(&result["document"]);
            assert_eq!((places(&again), current(&again)), (places(&expected), vec![(json!("steps"), json!("s-primary"), json!(false))]), "{preset:?}, {case}");
            assert_eq!(again["deck"]["slides"][2]["notes"], "What to say here.");
            let spec = again["parts"][0]["spec"].clone();
            edit(&again, json!([{"op":"update_part","slide_id":"steps","id":"s-primary","spec":spec}]));
            // Every page is taken off and made again, with the same names.
            let names = |at: usize| again["deck"]["slides"][at]["elements"].as_array().unwrap().iter().map(|element| element["id"].clone()).collect::<Value>();
            let bare = edit(&again, json!([{"op":"remove_elements","slide_id":"figures","ids":names(1)},{"op":"remove_elements","slide_id":"steps","ids":names(2)}]))["document"].clone();
            let second = edit(&bare, pages(" again"))["document"].clone();
            let read = reopened(&second);
            assert_eq!((places(&read), current(&read)), (places(&second), current(&again)), "{preset:?}, {case}, again");
        }
    }
}
