//! What becomes of composed cover, section, statement, quotation and closing slides later: edits of a saved deck, another theme, another preset,
//! another page size, copies and reference markers.
use aislide_core::{execute_request, package::Package};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

const PRESETS: [&str; 7] = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];

fn request(value: Value) -> Value { let name = value["op"].clone(); execute_request(value).unwrap_or_else(|error| panic!("{name}: {error}")) }

fn applied(document: &Value, operations: Value) -> Result<Value, String> {
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}))
        .map(|answer| answer["document"].clone()).map_err(|error| error.to_string())
}

/// A deck with an empty slide for each of these.
fn empty(setup: &Value, specs: &[(&str, Value)]) -> Value {
    let new = request(json!({"op":"create_presentation","id":"stages","title":"Stages","setup":setup}));
    let mut slides: Vec<Value> = specs.iter().map(|(name, _)| json!({"op":"insert","id":name,"title":name})).collect();
    slides.push(json!({"op":"remove","slide_id":"slide-1"}));
    request(json!({"op":"edit_slides","document":new,"expected_revision":new["revision"],"operations":slides}))["document"].clone()
}

/// The slides composed on their empty pages.
fn composed(empty: &Value, specs: &[(&str, Value)]) -> Value {
    let compose: Vec<Value> = specs.iter().map(|(slide, spec)| json!({"op":"compose_slide","slide_id":slide,"id":"c","spec":spec})).collect();
    applied(empty, json!(compose)).unwrap_or_else(|error| panic!("{error}"))
}

fn deck(setup: Value, specs: &[(&str, Value)]) -> Value { composed(&empty(&setup, specs), specs) }

fn preset(id: &str) -> Value { json!({"design_preset":id}) }

/// The document with a deck that a request without a document gave back, as every client puts it in.
fn with_deck(document: &Value, deck: &Value) -> Result<Value, String> {
    execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))
        .map(|answer| answer["document"].clone()).map_err(|error| error.to_string())
}

fn file(document: &Value) -> Result<String, String> {
    execute_request(json!({"op":"export_presentation","document":document})).map(|answer| answer["base64"].as_str().unwrap().to_owned()).map_err(|error| error.to_string())
}

fn opened(base64: &str) -> Value { request(json!({"op":"open_presentation","id":"opened","base64":base64}))["document"].clone() }

fn reopened(document: &Value) -> Value { opened(&file(document).unwrap()) }

fn slides(document: &Value) -> &Vec<Value> { document["deck"]["slides"].as_array().unwrap() }

fn slide<'a>(document: &'a Value, id: &str) -> &'a Value { slides(document).iter().find(|slide| slide["id"] == id).unwrap() }

fn elements(slide: &Value) -> &Vec<Value> { slide["elements"].as_array().unwrap() }

fn element<'a>(slide: &'a Value, id: &str) -> &'a Value { elements(slide).iter().find(|element| element["id"] == id).unwrap_or_else(|| panic!("no {id} on {}", slide["id"])) }

fn frame(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|key| element[key].as_f64().unwrap()) }

fn runs(element: &Value) -> Vec<&Value> { element["format"]["paragraphs"].as_array().into_iter().flatten().flat_map(|paragraph| paragraph["runs"].as_array().unwrap()).collect() }

/// The size of the words, whether their runs say it or their frame.
fn size(element: &Value) -> f64 { runs(element).first().and_then(|run| run["style"]["font_size"].as_f64()).unwrap_or_else(|| element["font_size"].as_f64().unwrap()) }

/// Texts that nobody could read or that do not fit.
fn faults(document: &Value) -> Vec<String> {
    let mut found: Vec<String> = request(json!({"op":"check_accessibility","document":document}))["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "text_contrast_low").map(|issue| format!("contrast {} {} {}", issue["slide_id"], issue["element_id"], issue["contrast_ratio"])).collect();
    for start in (0..slides(document).len()).step_by(8) {
        let pages: Vec<usize> = (start..slides(document).len().min(start + 8)).collect();
        found.extend(request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":pages}}))["findings"].as_array().unwrap().iter()
            .filter(|finding| ["OVERLAP", "OVERFLOW", "COLLISION", "OFF_SLIDE"].iter().any(|part| finding["code"].as_str().unwrap().contains(part))).map(|finding| format!("{} {} {}", finding["code"], finding["page_index"], finding["element_ids"])));
    }
    found
}

fn text(value: &str) -> Value { json!({"kind":"text","paragraphs":[{"runs":[{"text":value}]}]}) }
fn label(value: &str) -> Value { json!({"kind":"label","text":value}) }
fn card(head: &str, detail: &str) -> Value { json!({"kind":"cards","items":[{"label":head,"detail":detail}]}) }

fn cover([title, subtitle, date, footer]: [&str; 4]) -> Value { json!({"title":title,"footer":footer,"pattern":{"id":"structure/cover"},"slots":{"subtitle":text(subtitle),"meta":label(date)}}) }
fn section([number, title, subtitle, footer]: [&str; 4]) -> Value { json!({"title":title,"footer":footer,"pattern":{"id":"structure/section"},"slots":{"number":label(number),"subtitle":text(subtitle)}}) }
fn statement([title, sentence, source]: [&str; 3]) -> Value { json!({"title":title,"pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"quote","text":sentence,"attribution":source}}}) }
fn quote([title, sentence, source, footer]: [&str; 4]) -> Value { json!({"title":title,"footer":footer,"pattern":{"id":"text/quote"},"slots":{"quote":{"kind":"quote","text":sentence,"attribution":source}}}) }
fn closing([title, message, footer]: [&str; 3]) -> Value {
    let mut spec = json!({"title":title,"footer":footer,"pattern":{"id":"structure/closing","count":3},"slots":{"message":{"kind":"statement","text":message}}});
    for index in 1..=3 { spec["slots"][format!("action-{index}")] = card("予算の承認", "今月の会議で決める"); }
    spec
}
fn columns([title, footer]: [&str; 2]) -> Value { json!({"title":title,"footer":footer,"pattern":{"id":"columns/3"},"slots":{"column-1":card("置き場所", "四つに分かれている"),"column-2":card("名前", "揃っていない"),"column-3":card("権限", "申請に二日かかる")}}) }

fn short() -> Vec<(&'static str, Value)> {
    vec![
        ("cover", cover(["検索の刷新計画", "進め方と判断事項", "2027年4月12日", "社外秘"])),
        ("section", section(["01", "現状と課題", "時間がかかる理由", "社外秘"])),
        ("statement", statement(["目指す状態", "三十秒でたどり着ける", "推進室"])),
        ("quote", quote(["利用者の声", "探す時間が長い", "営業部門", "社外秘"])),
        ("closing", closing(["まとめ", "承認をお願いします", "社外秘"])),
        ("columns", columns(["三つの理由", "社外秘"])),
    ]
}

/// Titles of three and four lines, a headline that needs the smallest size of the design, and a date line of two.
fn long() -> Vec<(&'static str, Value)> {
    vec![
        ("cover", cover(["問い合わせ対応を一つの窓口にまとめ、回答までの時間を半分に減らす刷新計画のご説明", "経営会議での承認をお願いする内容", "2027年4月12日 情報システム部 業務改革推進室", "社外秘 情報システム部"])),
        ("section", section(["第一部", "問い合わせの現状と、時間がかかっている三つの原因", "調査は十月に行った", "社外秘"])),
        ("statement", statement(["目指す状態", "利用者が答えに早くたどり着けるようにし、担当者が考える時間を取り戻し、管理者が次の一手を決められるようにする", "推進室"])),
        ("quote", quote(["利用者の声", "探す時間が減ったので、その分だけお客様と話せるようになった", "営業部門", "社外秘"])),
        ("closing", closing(["まとめ", "三つの施策を同時に進めるため、来年度の予算と体制の承認をお願いします", "社外秘"])),
        ("columns", columns(["三つの理由", "社外秘"])),
    ]
}

fn english() -> Vec<(&'static str, Value)> {
    vec![
        ("cover", cover(["One help desk for the whole company and answers in half the time", "For approval by the executive board", "April 12, 2027", "Confidential"])),
        ("section", section(["01", "Why answers take so long today", "Based on the survey of October", "Confidential"])),
        ("quote", quote(["What users say", "I spend less time searching, so I have more time for our customers", "Head of sales", "Confidential"])),
        ("columns", columns(["Three measures", "Confidential"])),
    ]
}

/// The texts of a slide except its number, whose field nothing but a field operation changes.
fn texts(slide: &Value) -> Vec<&Value> { elements(slide).iter().filter(|element| element["type"] == "text" && element["format"]["placeholder"]["kind"] != "slide_number").collect() }

#[test]
fn a_text_of_a_saved_deck_takes_the_edits_that_it_took_before() {
    for specs in [short(), english()] {
        let specs: Vec<_> = specs.into_iter().filter(|(name, _)| ["cover", "quote", "columns"].contains(name)).collect();
        let document = reopened(&deck(preset("trust"), &specs));
        for page in slides(&document) {
            let id = page["id"].as_str().unwrap();
            for own in texts(page).into_iter().filter(|text| !text["format"]["placeholder"].is_null()) {
                let name = own["id"].as_str().unwrap();
                let one = |operation: Value| applied(&document, json!([operation]));
                let selection = |operation: Value, clipboard: Option<Value>| -> Result<Value, String> {
                    let mut call = json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":id,"operation":operation});
                    if let Some(clipboard) = clipboard { call["clipboard"] = clipboard; }
                    execute_request(call).map_err(|error| error.to_string())
                };
                let [x, y, width, height] = frame(own);
                let copy = selection(json!({"op":"copy","ids":[name],"format":"keep_source_formatting"}), None).unwrap()["clipboard"].clone();
                let edits = [
                    ("color", one(json!({"op":"set_text_style","slide_id":id,"ids":[name],"style":{"color":"C00000"}}))),
                    ("size", one(json!({"op":"set_text_style","slide_id":id,"ids":[name],"style":{"font_size":14}}))),
                    ("font", one(json!({"op":"set_text_style","slide_id":id,"ids":[name],"style":{"font_family":"Arial"}}))),
                    ("words", one(json!({"op":"set_rich_text","slide_id":id,"id":name,"paragraphs":[{"runs":[{"text":"新しい","style":{"bold":true}},{"text":"文"}]}]}))),
                    ("link", one(json!({"op":"set_hyperlink","slide_id":id,"id":name,"link":"https://example.com/"}))),
                    ("frame", one(json!({"op":"set_frame","slide_id":id,"id":name,"frame":{"x":x + 4.0,"y":y - 4.0,"width":width - 8.0,"height":height}}))),
                    ("move", selection(json!({"op":"translate","ids":[name],"dx":4,"dy":-4}), None).map(|answer| answer["transaction"]["document"].clone())),
                    ("resize", selection(json!({"op":"resize","ids":[name],"x":x,"y":y,"width":width * 0.98,"height":height}), None).map(|answer| answer["transaction"]["document"].clone())),
                    ("align", selection(json!({"op":"align","ids":[name],"alignment":"center","relative_to":"page"}), None).map(|answer| answer["transaction"]["document"].clone())),
                    ("paste", selection(json!({"op":"paste","id_prefix":"copy","dx":8,"dy":-8}), Some(copy)).map(|answer| answer["transaction"]["document"].clone())),
                ];
                for (edit, result) in edits {
                    let edited = result.unwrap_or_else(|error| panic!("{id} {name} {edit}: {error}"));
                    file(&edited).unwrap_or_else(|error| panic!("{id} {name} {edit} is not saved: {error}"));
                }
            }
        }
        // Another layout for a slide without a number.
        for layout in ["preset-blank", "preset-section"] {
            let next = request(json!({"op":"assign_layout","deck":document["deck"],"slide_id":"cover","layout_id":layout}));
            file(&with_deck(&document, &next).unwrap_or_else(|error| panic!("{layout}: {error}"))).unwrap();
        }
    }
}

#[test]
fn a_composed_text_states_a_language_only_where_an_open_text_has_another() {
    let japanese = deck(preset("trust"), &short());
    for (page, name) in [("cover", "c-subtitle"), ("cover", "c-meta"), ("columns", "c-title"), ("columns", "c-footer")] { assert_eq!(element(slide(&japanese, page), name)["format"].get("paragraphs"), None, "{page} {name}"); }
    let made = deck(preset("trust"), &english());
    // PowerPoint proofs an English text as English after a visit to the file and an edit too.
    let saved = reopened(&made);
    let edited = applied(&saved, json!([{"op":"set_text_style","slide_id":"cover","ids":["c-subtitle"],"style":{"color":"C00000"}}])).unwrap();
    for document in [&made, &saved, &edited, &reopened(&edited)] {
        let own = element(slide(document, "cover"), "c-subtitle");
        assert!(!runs(own).is_empty() && runs(own).iter().all(|run| run["style"]["language"] == "en-US"), "{own}");
    }
    assert_eq!(element(slide(&reopened(&edited), "cover"), "c-subtitle")["color"], "C00000");
}

/// The preset with another accent.
fn brand(id: &str, accent: &str) -> Value {
    let presets = request(json!({"op":"design_presets"}));
    let mut theme = presets.as_array().unwrap().iter().find(|preset| preset["id"] == id).unwrap()["design"]["theme"].clone();
    theme["name"] = json!("Brand"); theme["colors"]["accent1"] = json!(accent);
    theme
}

#[test]
fn words_on_a_brand_color_can_be_read() {
    let specs: Vec<_> = short().into_iter().filter(|(name, _)| *name != "columns").collect();
    for id in PRESETS {
        for accent in ["00A3E0", "F28C28", "7AB800", "FFD54F"] {
            let document = deck(json!({"design_preset":id,"theme":brand(id, accent)}), &specs);
            assert_eq!(faults(&document), Vec::<String>::new(), "{id} {accent}");
            assert_eq!(request(json!({"op":"design_tokens","deck":document["deck"]}))["source"], format!("preset:{id}"), "{accent}");
        }
    }
}

#[test]
fn another_theme_gives_words_on_the_accent_another_ink() {
    let specs: Vec<_> = short().into_iter().filter(|(name, _)| *name != "columns").collect();
    for setup in [preset("trust"), preset("dynamic"), json!({"design_preset":"none"})] {
        let document = deck(setup.clone(), &specs);
        let theme = document["deck"]["design"]["masters"][0]["theme"].clone();
        let theme = if theme.is_null() { document["deck"]["design"]["theme"].clone() } else { theme };
        let mut light = theme.clone(); light["colors"]["accent1"] = json!("FFD54F");
        let title = |document: &Value| element(slide(document, "section"), "c-title")["color"].clone();
        assert_eq!(title(&document), "@lt1", "{setup}");
        for document in [&document, &reopened(&document)] {
            let next = with_deck(document, &request(json!({"op":"apply_theme","deck":document["deck"],"theme":light}))).unwrap();
            assert_eq!((title(&next), faults(&next)), (json!("@dk1"), vec![]), "{setup}");
            file(&next).unwrap();
            let back = with_deck(&next, &request(json!({"op":"apply_theme","deck":next["deck"],"theme":theme}))).unwrap();
            assert_eq!((title(&back), faults(&back)), (json!("@lt1"), vec![]), "{setup}");
        }
        // The colors of one master alone, and a design that a client sends back.
        let master = document["deck"]["design"]["masters"][0]["id"].clone();
        let next = with_deck(&document, &request(json!({"op":"set_master_theme","deck":document["deck"],"master_id":master,"theme":light}))).unwrap();
        assert_eq!((title(&next), faults(&next)), (json!("@dk1"), vec![]), "{setup}");
        let mut design = document["deck"]["design"].clone();
        design["theme"] = light.clone();
        for master in design["masters"].as_array_mut().unwrap() { if !master["theme"].is_null() { master["theme"] = light.clone(); } }
        let next = with_deck(&document, &request(json!({"op":"update_design","deck":document["deck"],"design":design}))).unwrap();
        assert_eq!((title(&next), faults(&next)), (json!("@dk1"), vec![]), "{setup}");
    }
}

#[test]
fn the_names_on_filled_heads_follow_another_theme() {
    let specs: Vec<_> = short().into_iter().filter(|(name, _)| ["closing", "columns"].contains(name)).collect();
    let document = deck(preset("dynamic"), &specs);
    let [theme, light] = ["C92D32", "FFD54F"].map(|accent| brand("dynamic", accent));
    let names = |document: &Value| [("closing", "c-action-1-head"), ("columns", "c-column-1-head")].map(|(name, id)| { let head = element(slide(document, name), id); (head["fill"].clone(), head["color"].clone()) });
    let words = |color: &str| [0, 1].map(|_| (json!("@accent1"), json!(color)));
    assert_eq!(names(&document), words("@lt1"));
    for document in [&document, &reopened(&document)] {
        let next = with_deck(document, &request(json!({"op":"apply_theme","deck":document["deck"],"theme":light}))).unwrap();
        assert_eq!((names(&next), faults(&next)), (words("@dk1"), vec![]));
        let back = with_deck(&next, &request(json!({"op":"apply_theme","deck":next["deck"],"theme":theme}))).unwrap();
        assert_eq!((names(&back), faults(&back)), (words("@lt1"), vec![]));
    }
}

#[test]
fn a_color_that_somebody_chose_stays_with_another_theme() {
    let document = deck(preset("trust"), &short());
    let document = applied(&document, json!([{"op":"set_text_style","slide_id":"section","ids":["c-title"],"style":{"color":"FFEE00"}}])).unwrap();
    let next = request(json!({"op":"apply_theme","deck":document["deck"],"theme":brand("trust", "FFD54F")}));
    let next = with_deck(&document, &next).unwrap();
    assert_eq!(element(slide(&next, "section"), "c-title")["color"], "FFEE00");
    assert_eq!(element(slide(&next, "section"), "c-number")["color"], "@dk1");
}

/// The deck with another preset, and what the answer says about its texts. The file of an opened deck goes along, as the clients send it.
fn restyled(document: &Value, id: &str) -> (Value, Vec<Value>) {
    let answer = request(json!({"op":"apply_design_preset","deck":document["deck"],"origin":document["origin"],"parts":document.get("parts").unwrap_or(&json!([])),"preset_id":id,"include_warnings":true}));
    (with_deck(document, &answer["deck"]).unwrap_or_else(|error| panic!("{id}: {error}")), answer["warnings"].as_array().unwrap().clone())
}

/// Where each text stands and what it looks like. A file rounds places a little. Cards keep the look that they were composed with, and those
/// of a design without areas are texts, so they are left out.
fn look(document: &Value) -> Vec<String> {
    let card = |text: &&Value| ["c-action-", "c-column-"].iter().any(|prefix| text["id"].as_str().unwrap().starts_with(prefix));
    slides(document).iter().flat_map(|slide| texts(slide).into_iter().filter(move |text| !card(text)).map(move |text| {
        let [x, y, width, height] = frame(text).map(f64::round);
        format!("{} {} at {x},{y} {width}x{height}, {} px, {}, follows {}: {}", slide["id"], text["id"], size(text), text["color"], text["format"]["inherit_layout"] == true, text["text"])
    })).collect()
}

#[test]
fn another_preset_sets_these_slides_as_composing_does() {
    for specs in [short(), long()] {
        let expected: Vec<Value> = PRESETS.iter().map(|id| deck(preset(id), &specs)).collect();
        for (from, start) in expected.iter().enumerate() {
            let stored = reopened(start);
            for (to, id) in PRESETS.iter().enumerate().filter(|(to, _)| *to != from) {
                for (document, way) in [(start, "in the session"), (&stored, "from a file")] {
                    // Two presets later the whole deck is as if it had been made with the last one.
                    if way == "from a file" && (from + to) % 3 != 0 { continue; }
                    let (next, warnings) = restyled(document, id);
                    assert_eq!((look(&next), warnings), (look(&expected[to]), vec![]), "{} -> {id} {way}", PRESETS[from]);
                    assert_eq!(faults(&next), Vec::<String>::new(), "{} -> {id} {way}", PRESETS[from]);
                    if way == "from a file" { assert_eq!(look(&reopened(&next)), look(&expected[to]), "{} -> {id} after saving", PRESETS[from]); }
                }
            }
        }
    }
}

#[test]
fn what_somebody_changed_on_these_slides_stays_with_another_preset() {
    let document = deck(preset("trust"), &short());
    let [x, y, width, height] = frame(element(slide(&document, "cover"), "c-title"));
    let edited = applied(&document, json!([
        {"op":"set_text_style","slide_id":"cover","ids":["c-title"],"style":{"color":"C00000"}},
        {"op":"set_frame","slide_id":"cover","id":"c-title","frame":{"x":x + 40.0,"y":y - 60.0,"width":width - 80.0,"height":height}},
        {"op":"set_text_style","slide_id":"cover","ids":["c-subtitle"],"style":{"font_size":20,"italic":true}},
        {"op":"remove_elements","slide_id":"cover","ids":["c-meta"]},
        {"op":"set_hyperlink","slide_id":"quote","id":"c-attribution","link":"https://example.com/"},
        {"op":"set_rich_text","slide_id":"quote","id":"c-quote","paragraphs":[{"runs":[{"text":"探す"},{"text":"時間","style":{"color":"C00000"}},{"text":"が長い"}]}]},
        {"op":"update_notes","slide_id":"cover","notes":"話すこと"},
        {"op":"set_accessibility","slide_id":"cover","element_id":"c-title","metadata":{"description":"題名"}}
    ]));
    let edited = edited.unwrap();
    let (next, warnings) = restyled(&edited, "dynamic");
    let fresh = deck(preset("dynamic"), &short());
    assert_eq!(warnings, Vec::<Value>::new());
    let (page, new) = (slide(&next, "cover"), slide(&fresh, "cover"));
    let title = element(page, "c-title");
    assert_eq!((title["color"].as_str(), size(title)), (Some("C00000"), size(element(new, "c-title"))), "the size of the new preset in the color that was chosen");
    let place = frame(title);
    assert!((place[0] - x - 40.0).abs() < 1.0 && (place[2] - width + 80.0).abs() < 1.0 && (place[1] + place[3] - y - height + 60.0).abs() < 1.0, "where it was put: {place:?}");
    let subtitle = element(page, "c-subtitle");
    assert_eq!((size(subtitle), subtitle["format"]["italic"].as_bool(), &subtitle["color"], frame(subtitle)), (20.0, Some(true), &element(new, "c-subtitle")["color"], frame(element(new, "c-subtitle"))));
    assert!(elements(page).iter().all(|element| element["id"] != "c-meta"), "what was removed does not come back");
    assert_eq!(element(page, "c-footer")["color"], element(new, "c-footer")["color"]);
    assert_eq!((&page["notes"], &page["review"]), (&slide(&edited, "cover")["notes"], &slide(&edited, "cover")["review"]));
    let order = |document: &Value| -> Vec<Vec<Value>> { slides(document).iter().map(|slide| elements(slide).iter().map(|element| element["id"].clone()).collect()).collect() };
    assert_eq!(order(&next), order(&edited));
    let source = element(slide(&next, "quote"), "c-attribution");
    assert_eq!((&source["format"]["hyperlink"], frame(source)), (&json!("https://example.com/"), frame(element(slide(&fresh, "quote"), "c-attribution"))));
    let colored: Vec<&Value> = runs(element(slide(&next, "quote"), "c-quote")).into_iter().filter(|run| run["style"]["color"] == "C00000").collect();
    assert_eq!(colored.iter().map(|run| run["text"].as_str().unwrap()).collect::<String>(), "時間");
}

/// Footer, number and title stand in placeholders of their layout, which a text does not follow any more once somebody changed it.
#[test]
fn a_changed_text_in_a_placeholder_takes_the_rest_from_the_next_preset() {
    let names = ["quote", "closing", "columns"];
    let specs: Vec<_> = short().into_iter().filter(|(name, _)| names.contains(name)).collect();
    let mut edits = vec![json!({"op":"set_text_style","slide_id":"columns","ids":["c-title"],"style":{"color":"C00000"}})];
    for name in names {
        edits.push(json!({"op":"set_text_style","slide_id":name,"ids":["c-footer"],"style":{"font_size":17}}));
        edits.push(json!({"op":"set_text_style","slide_id":name,"ids":["c-page"],"style":{"italic":true}}));
    }
    // The page of a quotation is dark in this preset and light in the others.
    let edited = applied(&deck(preset("stylish"), &specs), json!(edits)).unwrap();
    for to in PRESETS.into_iter().filter(|to| *to != "stylish") {
        let (next, warnings) = restyled(&edited, to);
        assert_eq!(warnings, Vec::<Value>::new(), "{to}");
        let fresh = deck(preset(to), &specs);
        for name in names {
            let [footer, number] = ["c-footer", "c-page"].map(|id| (element(slide(&next, name), id), element(slide(&fresh, name), id)));
            assert_eq!((size(footer.0), &footer.0["color"], frame(footer.0)), (17.0, &footer.1["color"], frame(footer.1)), "{to} {name}");
            assert_eq!((number.0["format"]["italic"].as_bool(), &number.0["color"], size(number.0), frame(number.0)), (Some(true), &number.1["color"], size(number.1), frame(number.1)), "{to} {name}");
            assert_eq!(runs(number.0)[0]["field"], runs(number.1)[0]["field"], "{to} {name}: still the number of the slide");
        }
        let (title, new) = (element(slide(&next, "columns"), "c-title"), element(slide(&fresh, "columns"), "c-title"));
        assert_eq!((title["color"].as_str(), size(title), frame(title)), (Some("C00000"), size(new), frame(new)), "{to}");
        assert_eq!(faults(&next), Vec::<String>::new(), "{to}");
        // What was changed is still a change for the preset after that. A text may follow its layout again and say only its size.
        let (back, _) = restyled(&next, "stylish");
        let shown = |document: &Value| look(document).into_iter().map(|line| line.replace(", follows true", "").replace(", follows false", "")).collect::<Vec<_>>();
        assert_eq!(shown(&back), shown(&edited), "{to} and back");
    }
}

/// The next preset divides the words of a title into other lines. Those that begin with the words of a line with a bullet have it.
#[test]
fn a_bullet_with_a_character_of_its_own_stays_at_the_start_of_its_paragraph() {
    let mut specs = long();
    specs.iter_mut().find(|(id, _)| *id == "section").unwrap().1["title"] = json!("部門ごとの問い合わせ窓口の現状と、回答までが長くなる三つの主な原因");
    let start = deck(preset("trust"), &specs);
    let lines = element(slide(&start, "section"), "c-title")["format"]["paragraphs"].as_array().unwrap().clone();
    let words = |line: &Value| line["runs"].as_array().unwrap().iter().map(|run| run["text"].as_str().unwrap()).collect::<String>();
    for marked in [1, lines.len()] {
        let mut own = lines.clone();
        // A line behind a line break has no bullet, so each of these is a paragraph.
        for line in &mut own[..marked] { line["bullet"] = json!("bullet"); line["bullet_character"] = json!("\u{2013}"); line.as_object_mut().unwrap().remove("continued"); }
        let edited = applied(&start, json!([{"op":"set_rich_text","slide_id":"section","id":"c-title","paragraphs":own}])).unwrap();
        let (next, _) = restyled(&edited, "dynamic");
        let title = element(slide(&next, "section"), "c-title");
        let now = title["format"]["paragraphs"].as_array().unwrap();
        assert!(lines.len() > 1 && now.len() > lines.len(), "{title}");
        for line in now {
            let begins = own[..marked].iter().any(|own| words(own).starts_with(&words(line)));
            let shown = if line["bullet"].is_null() { &title["format"]["bullet"] } else { &line["bullet"] };
            assert_eq!((shown == "bullet", line["bullet_character"] == "\u{2013}"), (begins, begins), "{marked}: {line}");
        }
    }
}

/// A shadow that PowerPoint gave to words is in the file and not in the model, and a save does not write such a text anew.
/// Texts of a composed deck to which somebody gives something in PowerPoint.
const TOUCHED: [(usize, &str); 4] = [(0, "c-title"), (0, "c-footer"), (1, "c-title"), (3, "c-quote")];

/// The composed deck with `addition` in the first run of each of these texts, or behind it, opened again.
fn touched(addition: &str, behind: bool) -> Value {
    let mut package = Package::open(STANDARD.decode(file(&deck(preset("trust"), &short())).unwrap()).unwrap()).unwrap();
    for (page, name) in TOUCHED {
        let part = format!("ppt/slides/slide{}.xml", page + 1);
        let xml = package.text(&part).unwrap().to_owned();
        let shape = xml.find(&format!("name=\"{name}\"")).unwrap();
        let start = shape + xml[shape..].find("<a:rPr").unwrap();
        let end = start + xml[start..].find('>').unwrap();
        let open = xml[start..end].trim_end_matches('/');
        let closed = if xml[..end].ends_with('/') { "</a:rPr>" } else { "" };
        let run = start + xml[start..].find("</a:r>").unwrap() + "</a:r>".len();
        let changed = if behind { format!("{}{addition}{}", &xml[..run], &xml[run..]) } else { format!("{}{open}>{addition}{closed}{}", &xml[..start], &xml[end + 1..]) };
        package.replace_part(&part, changed.into_bytes()).unwrap();
    }
    opened(&STANDARD.encode(package.save().unwrap()))
}

/// How often the slides of a deck have `words` in their XML.
fn written(document: &Value, words: &str) -> usize {
    let package = Package::open(STANDARD.decode(file(document).unwrap()).unwrap()).unwrap();
    (1..=6).map(|page| package.text(&format!("ppt/slides/slide{page}.xml")).unwrap().matches(words).count()).sum()
}

/// A shadow behind the words is nothing that AISlide knows. The text gets the look of the next design or theme all the same, and keeps the shadow.
#[test]
fn a_text_with_a_shadow_of_powerpoint_gets_the_next_design() {
    let document = touched("<a:effectLst><a:outerShdw blurRad=\"38100\" dist=\"38100\" dir=\"2700000\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>", false);
    let shadows = |document: &Value| written(document, "<a:outerShdw");
    assert_eq!(shadows(&document), TOUCHED.len());
    for target in ["dynamic", "luxury"] {
        let (next, warnings) = restyled(&document, target);
        assert!(warnings.iter().all(|warning| warning["code"] != "PRESET_TEXT_KEPT"), "{target}: {warnings:?}");
        let fresh = deck(preset(target), &short());
        for (index, page) in slides(&next).iter().enumerate() {
            for text in texts(page) {
                let new = element(&slides(&fresh)[index], text["id"].as_str().unwrap());
                assert_eq!((&text["color"], size(text)), (&new["color"], size(new)), "{target} {index} {}", text["id"]);
            }
        }
        assert_eq!(shadows(&next), TOUCHED.len(), "{target}");
        assert_eq!(look(&reopened(&next)), look(&next), "{target}: the file says what the deck says");
        assert_eq!(faults(&next), Vec::<String>::new(), "{target}");
    }
    let mut theme = document["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("FFD54F");
    let next = with_deck(&document, &request(json!({"op":"apply_theme","deck":document["deck"],"origin":document["origin"],"theme":theme}))).unwrap();
    assert_eq!(element(&slides(&next)[1], "c-title")["color"], "@dk1");
    assert_eq!(shadows(&next), TOUCHED.len());
}

/// An equation among the words is more than AISlide can write.
#[test]
fn a_text_that_cannot_be_written_anew_does_not_stop_another_design() {
    let shaded = TOUCHED;
    let document = touched("<a14:m xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\"><m:oMath xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"><m:r><m:t>x</m:t></m:r></m:oMath></a14:m>", true);
    let shadows = |document: &Value| written(document, "<m:oMath");
    assert_eq!(shadows(&document), shaded.len());
    let was = |page: usize, id: &str| element(&slides(&document)[page], id);

    let answer = request(json!({"op":"apply_design_preset","deck":document["deck"],"origin":document["origin"],"preset_id":"luxury","include_warnings":true}));
    let next = with_deck(&document, &answer["deck"]).unwrap();
    let fresh = deck(preset("luxury"), &short());
    for (index, page) in slides(&next).iter().enumerate() {
        for text in texts(page) {
            let id = text["id"].as_str().unwrap();
            if shaded.contains(&(index, id)) { assert_eq!(text, was(index, id), "{index} {id} stays as it is in the file"); }
            else { let new = element(&slides(&fresh)[index], id); assert_eq!((&text["color"], size(text)), (&new["color"], size(new)), "{index} {id}"); }
        }
    }
    let kept: Vec<_> = answer["warnings"].as_array().unwrap().iter().map(|warning| (warning["code"].as_str().unwrap(), warning["page_index"].as_u64().unwrap() as usize, warning["element_id"].as_str().unwrap())).collect();
    assert_eq!(kept, shaded.map(|(page, id)| ("PRESET_TEXT_KEPT", page, id)));
    assert_eq!(shadows(&next), shaded.len());

    // The words on a light accent get a dark ink, and this one stays white.
    let mut theme = document["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("FFD54F");
    let next = with_deck(&document, &request(json!({"op":"apply_theme","deck":document["deck"],"origin":document["origin"],"theme":theme}))).unwrap();
    assert_eq!((element(&slides(&next)[1], "c-title"), &element(&slides(&next)[1], "c-number")["color"]), (was(1, "c-title"), &json!("@dk1")));
    assert_eq!(shadows(&next), shaded.len());
}

#[test]
fn a_text_without_room_in_the_next_preset_gets_smaller_and_the_answer_says_so() {
    let mut specs = long();
    specs[0].1["title"] = json!("全社の問い合わせ対応を一つの窓口にまとめ、回答までの時間を半分に減らして、担当者が利用者と話す時間を増やすための三年間の刷新計画のご説明");
    specs[5].1["title"] = json!("問い合わせ対応を一つの窓口にまとめるための三つの施策");
    let document = deck(preset("trust"), &specs);
    for document in [&document, &reopened(&document)] {
        let (next, warnings) = restyled(document, "dynamic");
        assert_eq!(faults(&next), Vec::<String>::new());
        let mut named: Vec<(u64, &str, &str)> = warnings.iter().map(|warning| (warning["page_index"].as_u64().unwrap(), warning["element_id"].as_str().unwrap(), warning["code"].as_str().unwrap())).collect();
        named.sort_unstable();
        for (page, id) in [(0, "c-title"), (5, "c-title")] {
            assert!(named.contains(&(page, id, "PRESET_TEXT_REDUCED")), "{named:?}");
            let (before, after) = (size(element(&slides(document)[page as usize], id)), size(element(&slides(&next)[page as usize], id)));
            assert!((24.0..80.0).contains(&after), "{before} -> {after}");
        }
        assert!(warnings.iter().all(|warning| warning["message"].as_str().unwrap().contains("px")), "{warnings:?}");
        // Nothing is lost: the preset that has the room gives them their size again.
        let (back, warnings) = restyled(&next, "trust");
        assert_eq!((look(&back), warnings), (look(document), vec![]));
    }
    // A client that does not ask gets the deck alone.
    let plain = request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":"dynamic"}));
    assert_eq!(plain, request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":"dynamic","include_warnings":true}))["deck"]);
}

/// PowerPoint notes on every word that is typed with a Japanese keyboard how it is to be set in vertical text. The model does not know that.
#[test]
fn a_text_typed_in_powerpoint_takes_edits_and_the_next_preset() {
    let mut package = Package::open(STANDARD.decode(file(&deck(preset("trust"), &long())).unwrap()).unwrap()).unwrap();
    for page in 1..=6 {
        let part = format!("ppt/slides/slide{page}.xml");
        let xml = package.text(&part).unwrap().replace("<a:rPr lang=\"ja-JP\"", "<a:rPr kumimoji=\"1\" lang=\"ja-JP\"");
        package.replace_part(&part, xml.into_bytes()).unwrap();
    }
    let document = opened(&STANDARD.encode(package.save().unwrap()));
    let marks = |document: &Value| Package::open(STANDARD.decode(file(document).unwrap()).unwrap()).unwrap().text("ppt/slides/slide1.xml").unwrap().matches("kumimoji=\"1\"").count();
    let edited = applied(&document, json!([{"op":"set_text_style","slide_id":slides(&document)[0]["id"],"ids":[elements(&slides(&document)[0])[0]["id"]],"style":{"color":"C00000"}}])).unwrap();
    assert_eq!(marks(&edited), marks(&document));
    let (next, _) = restyled(&document, "pop");
    let color = |document: &Value| texts(&slides(document)[0]).iter().map(|text| text["color"].clone()).collect::<Vec<_>>();
    assert_eq!(color(&next), color(&deck(preset("pop"), &long())));
    assert_eq!(faults(&next), Vec::<String>::new());
    assert!(marks(&next) > 0);
}

#[test]
fn a_large_numeral_takes_another_page_size() {
    // Somebody wants the digits as high as a third of the page.
    let document = applied(&deck(json!({}), &short()), json!([
        {"op":"set_frame","slide_id":"section","id":"c-number","frame":{"x":48,"y":100,"width":640,"height":184}},
        {"op":"set_rich_text","slide_id":"section","id":"c-number","paragraphs":[{"runs":[{"text":"01","style":{"font_size":184}}],"line_spacing":{"kind":"points","value":13800}}]}
    ])).unwrap();
    let number = |document: &Value| size(element(slide(document, "section"), "c-number"));
    assert!(number(&document) > 120.0, "larger than a frame can say");
    for (width, height, factor) in [(1024, 768, 0.8), (960, 540, 0.75), (1920, 1080, 1.5)] {
        let answer = execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":width,"height":height,"mode":"scale"})).unwrap_or_else(|error| panic!("{width}x{height}: {error}"));
        assert!((number(&answer["document"]) - number(&document) * factor).abs() < 0.51, "{width}x{height}: {}", number(&answer["document"]));
        file(&answer["document"]).unwrap();
    }
    let own = element(slide(&document, "section"), "c-number");
    let [x, y, width, height] = frame(own);
    let resized = |document: &Value, factor: f64| request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"section","operation":{"op":"resize","ids":["c-number"],"x":x,"y":y,"width":width * factor,"height":height * factor}}))["transaction"]["document"].clone();
    for document in [&document, &reopened(&document)] {
        let larger = resized(document, 1.1);
        assert!((number(&larger) - number(document) * 1.1).abs() < 0.51);
        assert!((number(&reopened(&larger)) - number(&larger)).abs() < 0.51);
    }
    // A run stops at the largest size that one can have.
    let huge = applied(&document, json!([{"op":"set_rich_text","slide_id":"section","id":"c-number","paragraphs":[{"runs":[{"text":"0","style":{"font_size":390}}]}]}])).unwrap();
    assert_eq!(number(&resized(&huge, 1.2)), 400.0);
}

#[test]
fn a_whole_slide_can_be_copied_without_a_preset() {
    let mut specs = short();
    specs.push(("target", columns(["三つの条件", "社外秘"])));
    let made = applied(&deck(json!({}), &specs), json!(specs[..5].iter().flat_map(|(name, _)| [
        json!({"op":"add_elements","slide_id":name,"elements":[{"type":"rect","id":"mark","x":1200,"y":0,"width":80,"height":20,"fill":"@accent2"}]}),
        json!({"op":"set_accessibility","slide_id":name,"element_id":"mark","metadata":{"decorative":true}}),
    ]).collect::<Vec<_>>())).unwrap();
    let decorations = |document: &Value, page: &str, prefix: &str| slide(document, page)["review"]["accessibility"].as_object().map_or(0, |settings| settings.iter().filter(|(id, setting)| id.starts_with(prefix) && setting["decorative"] == true).count());
    for (state, document) in [("new", made.clone()), ("opened", reopened(&made))] {
        for (name, _) in &specs[..5] {
            let ids: Vec<&Value> = elements(slide(&document, name)).iter().map(|element| &element["id"]).collect();
            let copy = request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":name,"operation":{"op":"copy","ids":ids,"format":"keep_source_formatting"}}));
            assert!(!copy["clipboard"].to_string().contains("\"@"), "{state} {name}: a copy takes no color of another theme: {}", copy["clipboard"]);
            let pasted = request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"target","operation":{"op":"paste","id_prefix":"p","dx":0,"dy":0},"clipboard":copy["clipboard"]}))["transaction"]["document"].clone();
            assert_eq!(elements(slide(&pasted, "target")).len(), elements(slide(&document, "target")).len() + ids.len(), "{state} {name}");
            // The mark of a decoration on the slide is on its copy too.
            assert_eq!((decorations(&document, name, "mark"), decorations(&reopened(&pasted), "target", "p-")), (1, 1), "{state} {name}");
        }
    }
}

/// The slide keeps a description, the mark of a decoration and the headers of a table, and its copy has them all the same.
#[test]
fn a_copy_has_the_settings_of_its_original() {
    let table = request(json!({"op":"create_object","id":"table","kind":"table","rows":2,"columns":2}));
    let made = applied(&deck(json!({}), &short()), json!([
        {"op":"add_elements","slide_id":"cover","elements":[table, {"type":"rect","id":"c-band","x":1200,"y":0,"width":80,"height":80,"fill":"@accent1"}]},
        {"op":"set_accessibility","slide_id":"cover","element_id":"c-band","metadata":{"decorative":true}},
        {"op":"set_table_headers","slide_id":"cover","element_id":"table","policy":"first_row"},
        {"op":"set_accessibility","slide_id":"cover","element_id":"c-title","metadata":{"title":"題名","description":"計画の名前"}}
    ])).unwrap();
    let settings = |document: &Value, page: &str, id: &str| { let review = &slide(document, page)["review"]; (review["accessibility"][id].clone(), review["table_headers"][id].clone()) };
    for (state, document) in [("new", made.clone()), ("opened", reopened(&made))] {
        let names = ["c-band", "c-title", "table"];
        let operations: Vec<Value> = names.iter().map(|name| json!({"op":"duplicate","id":name,"new_id":format!("copy-{name}")})).collect();
        let doubled = request(json!({"op":"edit_elements","document":document,"expected_revision":document["revision"],"slide_id":"cover","operations":operations}))["document"].clone();
        let copy = request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"cover","operation":{"op":"copy","ids":names,"format":"keep_source_formatting"}}));
        let pasted = request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"quote","operation":{"op":"paste","id_prefix":"p","dx":0,"dy":0},"clipboard":copy["clipboard"]}));
        let map = &pasted["effects"]["id_map"];
        for name in names {
            let own = settings(&document, "cover", name);
            assert_ne!(own, (Value::Null, Value::Null), "{state} {name}");
            assert_eq!(settings(&reopened(&doubled), "cover", &format!("copy-{name}")), own, "{state} {name}: duplicate");
            assert_eq!(settings(&reopened(&pasted["transaction"]["document"]), "quote", map[name].as_str().unwrap()), own, "{state} {name}: paste");
        }
        // After a cut nothing says any more what the settings were, and the answer names that.
        let cut = request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"cover","operation":{"op":"cut","ids":names,"format":"keep_source_formatting"}}));
        let left = &cut["transaction"]["document"];
        let moved = request(json!({"op":"edit_selection","document":left,"expected_revision":left["revision"],"slide_id":"quote","operation":{"op":"paste","id_prefix":"p","dx":0,"dy":0},"clipboard":cut["clipboard"]}));
        assert!(moved["effects"]["warnings"].to_string().contains("decoration mark"), "{state}: {}", moved["effects"]["warnings"]);
        file(&moved["transaction"]["document"]).unwrap();
    }
}

#[test]
fn a_duplicate_of_a_title_is_an_ordinary_text_with_its_look() {
    for setup in [preset("trust"), json!({"design_preset":"none"})] {
        let document = deck(setup.clone(), &short());
        for (page, name) in [("cover", "c-title"), ("columns", "c-title"), ("columns", "c-footer"), ("columns", "c-page")] {
            let copied = request(json!({"op":"edit_elements","document":document,"expected_revision":document["revision"],"slide_id":page,"operations":[{"op":"duplicate","id":name,"new_id":"copy"}]}))["document"].clone();
            let (own, copy) = (element(slide(&copied, page), name), element(slide(&copied, page), "copy"));
            assert_eq!((&copy["format"]["placeholder"], copy["format"]["inherit_layout"] == true), (&Value::Null, false), "{setup} {name}");
            assert_eq!((&copy["text"], &copy["color"], size(copy), &frame(copy)[2..]), (&own["text"], &own["color"], size(own), &frame(own)[2..]), "{setup} {name}");
            assert_eq!(own, element(slide(&document, page), name), "the title of the slide stays what it was");
            assert_eq!(elements(slide(&reopened(&copied), page)).len(), elements(slide(&copied, page)).len());
        }
    }
}

#[test]
fn a_slot_takes_as_many_characters_as_its_capacity_says() {
    let fill = |count: usize| "利用者が答えに早くたどり着けるようにし担当者が考える時間を取り戻し管理者が次の一手を決められるようにする".chars().cycle().take(count).collect::<String>();
    let slots: [(&str, &str, fn(&str) -> Value); 7] = [
        ("structure/cover", "title", |words| cover([words, "進め方", "", ""])),
        ("structure/cover", "subtitle", |words| cover(["刷新計画", words, "", ""])),
        ("structure/section", "title", |words| section(["01", words, "", ""])),
        ("structure/section", "subtitle", |words| section(["01", "現状と課題", words, ""])),
        ("focus/statement", "statement", |words| json!({"title":"目標","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":words}}})),
        ("text/quote", "quote", |words| quote(["利用者の声", words, "営業部門", ""])),
        ("structure/closing", "message", |words| closing(["まとめ", words, ""])),
    ];
    for setup in PRESETS.map(preset).into_iter().chain([json!({"design_preset":"none"})]) {
        let design = request(json!({"op":"create_presentation","id":"empty","title":"Empty","setup":setup}))["deck"]["design"].clone();
        for (pattern, slot, spec) in slots {
            // Without a design the answer holds in all of them.
            for own in [Some(&design), None] {
                let mut call = json!({"op":"resolve_layout_pattern","pattern_id":pattern,"canvas":{"width":1280,"height":720}});
                if let Some(design) = own { call["design"] = design.clone(); }
                let answer = request(call);
                let capacity = &answer["slots"].as_array().unwrap().iter().find(|entry| entry["id"] == slot).unwrap()["capacity"];
                let count = capacity["cjk_chars_per_line"].as_u64().unwrap() * capacity["lines"].as_u64().unwrap();
                let mut composed = spec(&fill(count as usize));
                composed["slots"].as_object_mut().unwrap().retain(|_, block| block["text"] != "" && block["paragraphs"][0]["runs"][0]["text"] != "");
                let new = request(json!({"op":"create_presentation","id":"empty","title":"Empty","setup":setup}));
                if let Err(error) = applied(&new, json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":composed}])) { panic!("{setup} {pattern} {slot} {count}: {error}"); }
            }
        }
    }
}

#[test]
fn a_reference_marker_finds_a_place_on_every_slide_of_a_preset() {
    for id in PRESETS {
        let mut document = deck(preset(id), &short());
        document = request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"insert","id":"plain","title":"Plain","layout_id":"preset-title-content"}]}))["document"].clone();
        let pages: Vec<&Value> = slides(&document).iter().map(|slide| &slide["id"]).collect();
        for placement in ["auto", "appendix"] {
            let answer = execute_request(json!({"op":"set_references","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"entries":[{"id":"r1","name":"Reference","url":"https://example.com/docs","slide_ids":pages,"publish":true}],"placement":placement,"title":"References","font_size":16}}));
            let marked = answer.unwrap_or_else(|error| panic!("{id} {placement}: {error}"))["document"].clone();
            for page in slides(&document) { assert!(elements(slide(&marked, page["id"].as_str().unwrap())).iter().any(|element| element["id"].as_str().unwrap().starts_with("aislide-ref-")), "{id} {placement} {}", page["id"]); }
            assert_eq!(faults(&marked), Vec::<String>::new(), "{id} {placement}");
        }
    }
}

#[test]
fn without_a_preset_these_slides_bring_the_color_of_their_page() {
    let specs = short();
    for (setup, expected) in [(json!({"design_preset":"none"}), ["@lt1", "@accent1", "@lt2", "@lt2", "FFF4E0", "FFF4E0"]), (preset("trust"), [""; 6])] {
        let colored: Vec<Value> = specs.iter().map(|(name, _)| json!({"op":"set_slide_background","slide_id":name,"color":"FFF4E0"})).collect();
        let document = composed(&applied(&empty(&setup, &specs), json!(colored)).unwrap(), &specs);
        for ((name, _), color) in specs.iter().zip(expected) {
            let page = slide(&document, name);
            if color.is_empty() { assert_eq!(page["inherit_background"], true, "{name} has the page of its layout"); }
            else { assert_eq!((&page["background"], page["inherit_background"] == true), (&json!(color), false), "{name}"); }
        }
    }
}

fn metric(label: &str, value: &str, detail: &str) -> Value { json!({"kind":"metric","label":label,"value":value,"detail":detail}) }

/// The numbers of the tiles on each slide: how large each of their characters is.
fn numbers(document: &Value) -> Vec<Vec<Vec<f64>>> {
    slides(document).iter().map(|slide| elements(slide).iter().filter(|element| element["id"].as_str().unwrap().ends_with("-value")).map(|element| {
        let usual = element["font_size"].as_f64().unwrap();
        let own: Vec<f64> = runs(element).iter().flat_map(|run| { let size = run["style"]["font_size"].as_f64().unwrap_or(usual); run["text"].as_str().unwrap().chars().map(move |_| size) }).collect();
        if own.is_empty() { element["text"].as_str().unwrap().chars().map(|_| usual).collect() } else { own }
    }).collect()).collect()
}

/// A value on two lines is read as two values. So a long one gets smaller where another typeface runs wider, its neighbors get smaller with it, and
/// all of them have their size again in the first design.
#[test]
fn a_long_number_stays_on_one_line_with_every_design() {
    let specs = [
        ("three", json!({"title":"効果の見込み","pattern":{"id":"columns/3"},"slots":{"column-1":metric("削減額", "1,234,567,890 千円", "三年間の累計"),"column-2":metric("空いた時間", "約 45,900 時間", "全部門の合計"),"column-3":metric("回答率", "98.76% → 99.95%", "窓口の実績")}})),
        ("two", json!({"title":"効果の見込み","pattern":{"id":"split/1-1"},"slots":{"left":metric("売上", "JPY 1,234,567,890", "見込み"),"right":metric("短縮", "3 時間 45 分短縮", "一人あたり")}})),
    ];
    let check = |document: &Value, name: &str| {
        let measured = request(json!({"op":"measure_layout","deck":document["deck"]}));
        for value in measured["measurements"].as_array().unwrap().iter().filter(|entry| entry["element_id"].as_str().unwrap().ends_with("-value")) { assert_eq!((&value["lines"], &value["overflow"]), (&json!(1), &json!(false)), "{name}: {value}"); }
        for row in numbers(document) {
            let largest: Vec<f64> = row.iter().map(|value| value.iter().copied().fold(0.0, f64::max)).collect();
            assert!(largest.len() > 1 && largest.iter().all(|size| *size == largest[0]), "{name}: {largest:?}");
        }
        assert_eq!(faults(document), Vec::<String>::new(), "{name}");
    };
    for (from, id) in PRESETS.iter().enumerate() {
        let start = deck(preset(id), &specs);
        check(&start, id);
        let stored = reopened(&start);
        for (to, next) in PRESETS.iter().enumerate().filter(|(to, _)| *to != from) {
            for (document, way) in [(&start, "in the session"), (&stored, "from a file")] {
                if way == "from a file" && (from + to) % 3 != 0 { continue; }
                let name = format!("{id} -> {next} {way}");
                let (there, _) = restyled(document, next);
                check(&there, &name);
                assert_eq!(numbers(&restyled(&there, id).0), numbers(&start), "{name} -> {id}");
            }
        }
    }
}

/// Another value for a tile: the number keeps the size of the number and the words around it theirs, wherever they stand.
#[test]
fn a_new_value_keeps_the_sizes_of_the_number_and_its_words() {
    let values = [("約 120 億円", "98 億円"), ("年約 45,900 時間", "1,200 件"), ("月 130 件", "12,400 件"), ("130 件", "約 130 件")];
    let cells = ["cell-1-1", "cell-1-2", "cell-2-1", "cell-2-2"];
    let slots: serde_json::Map<String, Value> = cells.iter().zip(values).map(|(cell, (value, _))| ((*cell).to_owned(), metric("指標", value, ""))).collect();
    let mut document = deck(preset("trust"), &[("values", json!({"title":"主要な指標","pattern":{"id":"grid/2x2"},"slots":slots}))]);
    let before = numbers(&document)[0].clone();
    for (index, (was, next)) in values.iter().enumerate() {
        let sizes = |value: &str, own: &[f64], digits: bool| -> Vec<f64> { value.chars().zip(own).filter(|(character, _)| !character.is_whitespace() && (character.is_ascii_digit() || *character == ',') == digits).map(|(_, size)| *size).collect() };
        let [number, words] = [true, false].map(|digits| sizes(was, &before[index], digits)[0]);
        assert!(words < number, "{was}: {:?}", before[index]);
        document = request(json!({"op":"replace_text_content","document":document,"expected_revision":document["revision"],"slide_id":"values","id":format!("c-{}-value", cells[index]),"text":next}))["document"].clone();
        let now = &numbers(&document)[0][index];
        assert!(sizes(next, now, true).iter().all(|size| *size == number) && sizes(next, now, false).iter().all(|size| *size == words), "{was} -> {next}: {now:?}");
    }
    file(&document).unwrap();
}

/// The statement of a slide may be several sentences, each a paragraph of its own.
#[test]
fn a_statement_of_several_paragraphs_comes_back_as_it_was() {
    let specs = [("statement", json!({"title":"目指す状態","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":"探す時間を半分にする\n問い合わせを三割減らす\n来年四月に始める"}}}))];
    let paragraphs = |document: &Value| element(slide(document, "statement"), "c-statement")["format"]["paragraphs"].as_array().map_or(0, Vec::len);
    for (from, id) in PRESETS.iter().enumerate() {
        let start = deck(preset(id), &specs);
        for next in PRESETS.iter().enumerate().filter(|(to, _)| *to != from).map(|(_, next)| next) {
            let there = restyled(&start, next).0;
            assert_eq!((paragraphs(&there), faults(&there)), (3, vec![]), "{id} -> {next}");
            assert_eq!(slides(&restyled(&there, id).0), slides(&start), "{id} -> {next} -> {id}");
        }
    }
}

/// A slide of one design with a text that somebody gave a look: the next design finds that look at this text and at no other.
#[test]
fn a_look_that_one_text_got_stays_with_it() {
    let specs = [("cover", cover(["Plan", "One place for all files", "April 2027", "Synthetic"])), ("section", section(["Part 2", "What we found", "In the survey", "Synthetic"]))];
    let start = deck(preset("trust"), &specs);
    let look = |element: &Value| { let run = runs(element).first().map_or(Value::Null, |run| run["style"].clone()); json!([size(element), run.get("color").filter(|color| !color.is_null()).unwrap_or(&element["color"]), run["italic"] == true || element["format"]["italic"] == true, element["bold"]]) };
    let looks = |document: &Value| -> Vec<(String, Value)> { slides(document).iter().flat_map(|slide| texts(slide).into_iter().map(|text| (format!("{} {}", slide["id"], text["id"]), look(text)))).collect() };
    for next in ["minimal", "dynamic", "luxury"] {
        let plain = looks(&restyled(&start, next).0);
        for (page, id) in [("cover", "c-subtitle"), ("cover", "c-meta"), ("section", "c-number"), ("section", "c-subtitle")] {
            for (style, field, value) in [(json!({"font_size":23}), 0, json!(23.0)), (json!({"color":"C00000"}), 1, json!("C00000")), (json!({"italic":true}), 2, json!(true))] {
                let edited = applied(&start, json!([{"op":"set_text_style","slide_id":page,"ids":[id],"style":style}])).unwrap();
                for (document, way) in [(&edited, "in the session"), (&reopened(&edited), "from a file")] {
                    for ((name, own), (_, usual)) in looks(&restyled(document, next).0).iter().zip(&plain) {
                        if *name == format!("\"{page}\" \"{id}\"") { assert_eq!(own[field], value, "{next} {name} {style} {way}"); } else { assert_eq!(own, usual, "{next} {name} beside {id} with {style} {way}"); }
                    }
                }
            }
        }
    }
}

/// The lines of a composed sentence are as far apart as its size asks for. The distance that somebody chose stays.
#[test]
fn the_distance_of_composed_lines_follows_another_size() {
    let document = deck(preset("trust"), &long());
    let spacing = |document: &Value, page: &str, id: &str| -> Vec<f64> { element(slide(document, page), id)["format"]["paragraphs"].as_array().into_iter().flatten().filter_map(|paragraph| paragraph["line_spacing"]["value"].as_f64()).collect() };
    let resized = |document: &Value, page: &str, id: &str, size: f64| applied(document, json!([{"op":"set_text_style","slide_id":page,"ids":[id],"style":{"font_size":size}}])).unwrap();
    for (page, id) in [("cover", "c-title"), ("statement", "c-statement")] {
        let (was, own) = (size(element(slide(&document, page), id)), spacing(&document, page, id));
        assert!(!own.is_empty() && own.iter().all(|value| *value > 1000.0), "{page} {id}: {own:?}");
        let half = (was / 2.0).round();
        let smaller = spacing(&resized(&document, page, id, half), page, id);
        assert!(smaller.len() == own.len() && smaller.iter().zip(&own).all(|(value, own)| (value - own * half / was).abs() <= 1.0), "{page} {id}: {smaller:?} after {own:?}");
        let chosen = applied(&document, json!([{"op":"set_rich_text","slide_id":page,"id":id,"paragraphs":[{"line_spacing":{"kind":"points","value":4000},"runs":[{"text":"A distance of its own"}]}]}])).unwrap();
        assert_eq!(spacing(&resized(&chosen, page, id, 20.0), page, id), [4000.0], "{page} {id}");
    }
}


/// Tables whose columns composing made as wide as their amounts, dates and short words need.
fn tables() -> [(&'static str, Value); 3] {
    let page = |rows: Value| json!({"title":"費用と期間","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"table","rows":rows}}});
    [
        ("options", page(json!([["案", "特徴", "費用", "期間"], ["A", "既存の仕組みを拡張し、部門ごとに段階的に移行していく", "1,200万円", "六か月"], ["B", "新しい仕組みへ一度に切り替え、古い資料は検索だけに残す", "2,600万円", "三か月"]]))),
        ("plan", page(json!([["段階", "担当部門", "主な作業の内容", "期限", "費用"], ["設計", "情報システム部", "要件をまとめ、試作品で利用者の声を確かめる", "2027/06/30", "300万円"], ["構築", "情報システム部", "環境を用意し、古い資料を新しい検索へ移す", "2027/09/30", "1,200万円"], ["展開", "各部門の窓口", "使い方を伝え、問い合わせの多い点を直す", "2028/03/31", "450万円"]]))),
        ("english", page(json!([["Option", "What it means", "Cost", "Time"], ["A", "Extend the current system and move one department after the other", "$1,200,000", "6 months"], ["B", "Switch to the new system at once and keep the old documents for search", "$2,600,000", "3 months"]]))),
    ]
}

/// The cells with an amount, a date or a short word that stand on more than one line, and those that run out of their row.
fn broken_cells(document: &Value) -> Vec<String> {
    let measured = request(json!({"op":"measure_layout","deck":document["deck"]}));
    measured["measurements"].as_array().unwrap().iter().filter_map(|entry| {
        let (table, address) = entry["element_id"].as_str()?.strip_suffix(']')?.split_once('[')?;
        let (row, column) = address.split_once(',')?;
        let words = element(slide(document, entry["slide_id"].as_str()?), table)["rows"][row.parse::<usize>().ok()? - 1][column.parse::<usize>().ok()? - 1].as_str()?;
        let short = words.chars().count() <= 7 || words.contains(|character: char| character.is_ascii_digit());
        (entry["overflow"] == true || short && entry["lines"] != 1).then(|| format!("{} {words}: {} lines, overflow {}", entry["slide_id"], entry["lines"], entry["overflow"]))
    }).collect()
}

/// An amount on two lines is read as two amounts. The columns make room for it again after every change of the look, and the deck can be saved.
#[test]
fn amounts_and_dates_in_a_table_stay_on_one_line_with_every_design_and_page() {
    let specs = tables();
    for (from, id) in PRESETS.iter().enumerate() {
        let start = deck(preset(id), &specs);
        assert_eq!(broken_cells(&start), Vec::<String>::new(), "{id}");
        let stored = reopened(&start);
        for (to, next) in PRESETS.iter().enumerate().filter(|(to, _)| *to != from) {
            let there = restyled(if (from + to) % 2 == 0 { &stored } else { &start }, next).0;
            assert_eq!(broken_cells(&there), Vec::<String>::new(), "{id} -> {next}");
            file(&there).unwrap_or_else(|error| panic!("{id} -> {next}: {error}"));
        }
        for [width, height] in [[960, 540], [960, 720], [1600, 900], [794, 1123]] {
            let other = request(json!({"op":"resize_canvas","document":start,"expected_revision":start["revision"],"width":width,"height":height,"mode":"scale"}))["document"].clone();
            assert_eq!(broken_cells(&other), Vec::<String>::new(), "{id} on {width}x{height}");
            file(&other).unwrap_or_else(|error| panic!("{id} on {width}x{height}: {error}"));
        }
    }
}

/// The same after an edit that makes an amount, a date or a short word longer.
#[test]
fn a_longer_amount_gets_the_width_it_needs() {
    for id in PRESETS {
        let start = deck(preset(id), &tables());
        for document in [&start, &reopened(&start)] {
            for (page, [row, column], words) in [("options", [1, 2], "12,000万円"), ("options", [1, 3], "十二か月"), ("plan", [2, 4], "11,200万円"), ("plan", [1, 3], "2027/10/30"), ("english", [2, 2], "$12,600,000")] {
                let edited = request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":page,"id":"c-primary","operations":[{"op":"set_cell_text","row":row,"column":column,"text":words}]}))["document"].clone();
                assert_eq!(element(slide(&edited, page), "c-primary")["rows"][row][column], words);
                assert_eq!(broken_cells(&edited), Vec::<String>::new(), "{id} {words}");
                file(&edited).unwrap_or_else(|error| panic!("{id} {words}: {error}"));
            }
        }
    }
}

/// Whoever composes a slide and changes it at once gets what two steps would give.
#[test]
fn one_batch_makes_what_two_would() {
    let detail = "問い合わせの内容を担当者が確認し、三営業日以内に回答する仕組みへ切り替える。";
    let [options, ..] = tables();
    let specs = [
        ("cover", json!({"title":"社内ナレッジ検索を刷新し、回答までの時間を半分に減らす提案","pattern":{"id":"structure/cover"},"slots":{"subtitle":text("2027年度の計画と費用、体制、移行の手順をまとめて情報システム部門から報告する")}})),
        ("statement", json!({"title":"結論","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":"検索の刷新で、探す時間を一人あたり週に二時間減らし、その時間を顧客への対応に使う。"}}})),
        ("cards", json!({"title":"三つの段階で進める","pattern":{"id":"columns/3"},"slots":{"column-1":card("受付の一本化", detail),"column-2":card("回答の再利用", "過去の回答を検索できるようにし、同じ質問への対応を減らす。"),"column-3":card("利用状況の公開", "部門ごとの利用状況を毎月公開し、改善の優先順位を決める。")}})),
        options,
    ];
    let size = |page: &str, id: &str, size: f64| json!({"op":"set_text_style","slide_id":page,"ids":[id],"style":{"font_size":size}});
    for id in ["trust", "luxury", "dynamic"] {
        let empty = empty(&preset(id), &specs);
        let whole = composed(&empty, &specs);
        let framed = |page: &str, id: &str, width: f64| { let [x, y, _, height] = frame(element(slide(&whole, page), id)); json!({"op":"set_frame","slide_id":page,"id":id,"frame":{"x":x,"y":y,"width":width,"height":height}}) };
        for change in [size("cover", "c-title", 34.0), size("cover", "c-subtitle", 18.0), size("statement", "c-statement", 28.0), size("cards", "c-column-1", 18.0), size("options", "c-primary", 24.0), framed("statement", "c-statement", 700.0), framed("options", "c-primary", 900.0)] {
            let compose: Vec<Value> = specs.iter().map(|(slide, spec)| json!({"op":"compose_slide","slide_id":slide,"id":"c","spec":spec})).chain([change.clone()]).collect();
            let (once, twice) = (applied(&empty, json!(compose)), applied(&whole, json!([change])));
            match (once, twice) {
                (Ok(once), Ok(twice)) => { assert_eq!(slides(&once), slides(&twice), "{id} {change}"); assert_ne!(slides(&twice), slides(&whole), "{id} {change}"); }
                (once, twice) => assert_eq!(once.map(|_| "made").map_err(|error| error.len() > 20), twice.map(|_| "made").map_err(|error| error.len() > 20), "{id} {change}"),
            }
        }
    }
}

/// The texts that need more room than their frame has.
fn without_room(document: &Value) -> Vec<String> {
    request(json!({"op":"measure_layout","deck":document["deck"]}))["measurements"].as_array().unwrap().iter().filter(|entry| entry["overflow"] == true).map(|entry| entry["element_id"].as_str().unwrap().to_owned()).collect()
}

fn on_page(document: &Value, [width, height]: [u32; 2], mode: &str) -> Value {
    request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":width,"height":height,"mode":mode}))["document"].clone()
}

fn measures() -> Vec<(&'static str, Value)> {
    vec![("measures", json!({"title":"数字で見る","pattern":{"id":"columns/3"},"slots":{"column-1":metric("節約した額", "1,200万円", ""),"column-2":metric("見つかった割合", "94%", ""),"column-3":metric("減った時間", "45,900 時間", "")}}))]
}

/// The largest size in each number of the first slide.
fn largest(document: &Value) -> Vec<f64> { numbers(document)[0].iter().map(|value| value.iter().copied().fold(0.0, f64::max)).collect() }

/// The numbers of tiles follow no placeholder. They have room in the next design on a page of any size, also where they were composed there, and in a deck
/// that had no design before. A warning names the sizes that a text has on that page.
#[test]
fn numbers_have_room_in_the_next_design_on_every_page() {
    let (specs, large) = (measures(), [1920, 1080]);
    // The typefaces of all designs run wider than this one, whichever of them the machine has.
    let mut narrow = brand("trust", "1D5093");
    for key in ["major", "minor", "east_asian"] { narrow["fonts"][key] = json!("Times New Roman"); }
    let [usual, plain, narrow] = [preset("trust"), json!({}), json!({"design_preset":"trust","theme":narrow})].map(|setup| deck(setup, &specs));
    let decks = [
        ("scaled", on_page(&usual, large, "scale")), ("kept", on_page(&usual, large, "keep")), ("small", on_page(&usual, [960, 540], "scale")),
        ("composed there", composed(&on_page(&empty(&preset("trust"), &specs), large, "scale"), &specs)), ("no design", plain.clone()), ("no design, scaled", on_page(&plain, large, "scale")),
        ("narrow", on_page(&narrow, large, "scale")),
    ];
    for (name, document) in &decks {
        assert_eq!(without_room(document), Vec::<String>::new(), "{name}");
        for next in PRESETS {
            let (there, warnings) = restyled(document, next);
            assert_eq!(without_room(&there), Vec::<String>::new(), "{name} -> {next}");
            file(&there).unwrap_or_else(|error| panic!("{name} -> {next}: {error}"));
            let (now, was) = (largest(&there), largest(document));
            assert!(now.iter().all(|size| *size == now[0]), "{name} -> {next}: {now:?}");
            for warning in &warnings {
                let id = warning["element_id"].as_str().unwrap();
                assert!(warning["code"] == "PRESET_TEXT_REDUCED" && id.ends_with("-value"), "{name} -> {next}: {warning}");
                assert!(warning["message"].as_str().unwrap().contains(&format!("at {}px, so it is {}px now", was[0], now[0])), "{name} -> {next}: {warning}, {was:?} and {now:?}");
            }
            assert_eq!(warnings.len(), if now[0] < was[0] { 3 } else { 0 }, "{name} -> {next}: {warnings:?}");
            assert!(*name != "narrow" || now[0] < was[0], "{next}: {was:?} and {now:?}");
        }
    }
}

/// Another typeface of the theme needs more room as well, however it comes into the design. The numbers of a row get smaller together, a text that somebody
/// has put there keeps its size, and the answer names them all where a client asks for it.
#[test]
fn another_typeface_of_the_theme_names_the_texts_without_room() {
    let note = json!({"type":"text","id":"note","x":72,"y":600,"width":470,"height":34,"text":"1,200万円 (前年比 -12.5%) / Q3 FY2027","font_size":24,"color":"@dk1","bold":false});
    for id in ["trust", "luxury"] {
        let start = applied(&deck(preset(id), &measures()), json!([{"op":"add_elements","slide_id":"measures","elements":[note]}])).unwrap();
        assert_eq!(without_room(&start), Vec::<String>::new(), "{id}");
        let mut wide = brand(id, "1D5093");
        for key in ["major", "minor", "east_asian"] { wide["fonts"][key] = json!("Verdana"); }
        for document in [&start, &reopened(&start)] {
            let mut design = document["deck"]["design"].clone();
            let master = design["masters"].as_array().unwrap().last().unwrap()["id"].clone();
            for own in std::iter::once("/theme".to_owned()).chain((0..design["masters"].as_array().unwrap().len()).map(|at| format!("/masters/{at}/theme"))) {
                if let Some(theme) = design.pointer_mut(&own).filter(|theme| !theme.is_null()) { *theme = wide.clone(); }
            }
            for change in [json!({"op":"apply_theme","theme":wide}), json!({"op":"set_master_theme","master_id":master,"theme":wide}), json!({"op":"update_design","design":design})] {
                let name = format!("{id} {}", change["op"]);
                let answer = |told: bool| {
                    let mut change = change.clone();
                    change["deck"] = document["deck"].clone();
                    for field in ["origin", "parts"] { if let Some(value) = document.get(field) { change[field] = value.clone(); } }
                    if told { change["include_warnings"] = json!(true); }
                    request(change)
                };
                let told = answer(true);
                assert_eq!(told["deck"], answer(false), "{name}: the deck alone, as before");
                let next = with_deck(document, &told["deck"]).unwrap_or_else(|error| panic!("{name}: {error}"));
                let (now, was) = (largest(&next), largest(document));
                assert!(now[0] < was[0] && now.iter().all(|size| *size == now[0]), "{name}: {was:?} and {now:?}");
                assert_eq!((size(element(slide(&next, slides(document)[0]["id"].as_str().unwrap()), "note")), without_room(&next)), (24.0, vec!["note".to_owned()]), "{name}");
                let mut named: Vec<(&str, &str)> = told["warnings"].as_array().unwrap().iter().map(|warning| (warning["element_id"].as_str().unwrap(), warning["code"].as_str().unwrap())).collect();
                named.sort_unstable();
                assert_eq!(named, [("c-column-1-value", "PRESET_TEXT_REDUCED"), ("c-column-2-value", "PRESET_TEXT_REDUCED"), ("c-column-3-value", "PRESET_TEXT_REDUCED"), ("note", "PRESET_TEXT_OVERFLOW")], "{name}");
            }
        }
        let colors = request(json!({"op":"apply_theme","deck":start["deck"],"theme":brand(id, "FFD54F"),"include_warnings":true}));
        assert_eq!(colors["warnings"], json!([]), "{id}: other colors need no more room");
    }
}

/// Every word is wider or narrower in another typeface of the theme. The columns of a composed table follow it: amounts, dates and short words stay
/// on one line, and the deck can be saved.
#[test]
fn composed_tables_follow_another_typeface() {
    for id in ["trust", "luxury", "dynamic"] {
        let document = deck(preset(id), &tables());
        for font in ["Meiryo", "Yu Gothic", "Segoe UI", "Verdana"] {
            let mut theme = brand(id, "1D5093");
            for key in ["major", "minor", "east_asian"] { theme["fonts"][key] = json!(font); }
            let answer = request(json!({"op":"apply_theme","deck":document["deck"],"origin":document["origin"],"parts":[],"theme":theme}));
            let changed = with_deck(&document, &answer).unwrap_or_else(|error| panic!("{id} {font}: {error}"));
            assert_eq!(broken_cells(&changed), Vec::<String>::new(), "{id} {font}");
            let saved = file(&changed).unwrap_or_else(|error| panic!("{id} {font}: {error}"));
            assert_eq!(broken_cells(&opened(&saved)), Vec::<String>::new(), "{id} {font} opened again");
        }
    }
}
