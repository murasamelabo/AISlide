//! Decks whose page is not the usual one of 1280 x 720 px: designs, objects, pictures and parts come to it with the share that they have of the usual one.
use aislide_core::execute_request;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

/// 1058 x 595 px has sides that do not come back exactly when they are divided.
const PAGES: [[u32; 2]; 5] = [[960, 540], [960, 720], [1058, 595], [1920, 1080], [2560, 1440]];

fn request(value: Value) -> Value { execute_request(value).unwrap_or_else(|error| panic!("{error}")) }

fn created(setup: Value) -> Value { request(json!({"op":"create_presentation","id":"pages","title":"Pages","setup":setup})) }

fn resized(document: &Value, [width, height]: [u32; 2]) -> Value {
    request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":width,"height":height,"mode":"scale"}))["document"].clone()
}

fn applied(document: &Value, operations: Value) -> Result<Value, String> {
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations})).map(|answer| answer["document"].clone()).map_err(|error| error.to_string())
}

/// The deck in another design, and what is said about it.
fn designed(document: &Value, preset: &str) -> (Value, Value) {
    let answer = request(json!({"op":"apply_design_preset","deck":document["deck"],"origin":document["origin"],"parts":document.get("parts").unwrap_or(&json!([])),"preset_id":preset,"include_warnings":true}));
    let operations = json!([{"op":"replace","path":"/deck","value":answer["deck"]}]);
    let changed = request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}}));
    (changed["document"].clone(), answer["warnings"].clone())
}

fn reopened(document: &Value) -> Value {
    let saved = request(json!({"op":"export_presentation","document":document}));
    request(json!({"op":"open_presentation","id":"reopened","base64":saved["base64"]}))["document"].clone()
}

fn element<'a>(document: &'a Value, slide: usize, id: &str) -> &'a Value {
    document["deck"]["slides"][slide]["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap_or_else(|| panic!("no {id}"))
}

fn number(value: &Value, field: &str) -> f64 { value[field].as_f64().unwrap_or_else(|| panic!("{field} in {value}")) }

fn frame(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|field| number(element, field)) }

/// What differs between two values by more than a rounding.
fn differences(left: &Value, right: &Value, path: &str) -> Vec<String> {
    match (left, right) {
        (Value::Object(one), Value::Object(other)) => one.keys().chain(other.keys().filter(|key| !one.contains_key(*key))).flat_map(|key| differences(&left[key], &right[key], &format!("{path}/{key}"))).collect(),
        (Value::Array(one), Value::Array(other)) if one.len() == other.len() => one.iter().zip(other).enumerate().flat_map(|(at, (one, other))| differences(one, other, &format!("{path}/{at}"))).collect(),
        (Value::Number(one), Value::Number(other)) if (one.as_f64().unwrap() - other.as_f64().unwrap()).abs() < 0.03 => Vec::new(),
        // Margins and indents are whole EMU.
        (Value::Number(one), Value::Number(other)) if one.as_i64().zip(other.as_i64()).is_some_and(|(one, other)| one.abs() > 9525 && one.abs_diff(other) == 1) => Vec::new(),
        _ if left == right => Vec::new(),
        _ => vec![format!("{path}: {left} and {right}")],
    }
}

fn paragraph(text: &str) -> Value { json!({"kind":"text","paragraphs":[{"runs":[{"text":text}]}]}) }

/// Words and a line that somebody put on a slide, with sizes that no design has.
fn own() -> Value {
    json!([{"type":"text","id":"own","x":101.25,"y":652.5,"width":321.75,"height":33.25,"text":"Own words","font_size":17.5,"color":"336699","bold":false},
        {"type":"connector","id":"own-line","x":101.25,"y":690.0,"width":300.0,"height":1.0,"color":"@accent2","stroke_width":1.5,"arrow":false}])
}

/// A cover, cards and a sentence, composed in a design.
fn composed(design: &str) -> Value {
    let document = created(json!({"design_preset":design}));
    let document = request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"insert","id":"slide-2","title":"Cards"},{"op":"insert","id":"slide-3","title":"Sentence"}]}))["document"].clone();
    let card = |label: &str, detail: &str| json!({"kind":"cards","items":[{"label":label,"detail":detail}]});
    applied(&document, json!([
        {"op":"compose_slide","slide_id":"slide-1","id":"a","spec":{"title":"配送の遅れを減らす三つの対策","pattern":{"id":"structure/cover"},"slots":{"subtitle":paragraph("進め方と費用の見通し")}}},
        {"op":"compose_slide","slide_id":"slide-2","id":"b","spec":{"title":"三つの対策","pattern":{"id":"columns/3"},"slots":{"column-1":card("積み込み","出発の前日に荷物を並べる"),"column-2":card("経路","混む時間を避けた順路をつくる"),"column-3":card("連絡","遅れそうなときに先に知らせる")}}},
        {"op":"compose_slide","slide_id":"slide-3","id":"c","spec":{"title":"結論","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":"遅れは出発前の準備で半分に減らせる"}}}},
        {"op":"add_elements","slide_id":"slide-2","elements":own()}
    ])).unwrap()
}

/// Slides without a preset are composed on a page of any size, with their title, a source and the slide number. On a narrow page the text is as large as
/// its width allows.
#[test]
fn a_slide_is_composed_on_a_page_of_any_size() {
    let card = |label: &str| json!({"kind":"cards","items":[{"label":label,"detail":"A short text"}]});
    let start = created(json!({}));
    for (page, scale) in [([960, 540], 0.75), ([1280, 720], 1.0), ([960, 720], 1.0), ([1920, 1080], 1.5), ([2048, 1152], 1.6), ([2560, 1440], 2.0), ([3840, 2160], 3.0), ([4096, 3072], 4.2667), ([1080, 1350], 1.125), ([1080, 1920], 1.125), ([720, 1280], 0.75), ([2480, 3508], 2.5833)] {
        let document = resized(&start, page);
        let [width, height] = page.map(f64::from);
        let tokens = request(json!({"op":"design_tokens","deck":document["deck"]}));
        let sizes = |name: &str| number(&tokens["type_scale"], name);
        assert!((sizes("title") - 36.0 * scale).abs() < 1.01 && (sizes("body") - 20.0 * scale).abs() < 1.01, "{page:?}: {}", tokens["type_scale"]);
        let [title, body, footer] = ["title", "body", "footer"].map(|name| frame(&tokens["frames"][name]));
        assert!(title[3] >= sizes("title") * 1.15 && footer[3] >= sizes("caption") * 1.15, "{page:?}: a line fits: {}", tokens["frames"]);
        assert!(title[1] + title[3] <= body[1] && body[1] + body[3] <= footer[1] && footer[1] + footer[3] <= height, "{page:?}: {}", tokens["frames"]);
        assert!(body[3] > height * 0.6, "{page:?}: {}", tokens["frames"]);
        for (pattern, slots) in [("text/reading", json!({"body":paragraph("A few words")})), ("stack/1-1", json!({"top":card("One"),"bottom":card("Two")}))] {
            let name = format!("{pattern} on {page:?}");
            let made = applied(&document, json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"A short title","footer":"Source: own","pattern":{"id":pattern},"slots":slots}}])).unwrap_or_else(|error| panic!("{name}: {error}"));
            for id in ["c-title", "c-footer", "c-page"] {
                let [x, y, wide, high] = frame(element(&made, 0, id));
                assert!(x >= 0.0 && y >= 0.0 && x + wide <= width && y + high <= height, "{name}: {id}");
            }
            assert!((number(element(&made, 0, "c-title"), "font_size") - sizes("title")).abs() < 0.01 || sizes("title") > 120.0, "{name}");
            reopened(&made);
        }
        // Frames of the briefing profile follow the page, and its text the same scale.
        let styles = request(json!({"op":"component_styles","deck":document["deck"],"profile":"technical_briefing"}));
        assert!((number(&styles["roles"]["title"], "font_size") - 40.0 * scale).abs() < 0.1, "{page:?}: {}", styles["roles"]["title"]);
    }
}

/// Slides without the sizes that words repeat of their frame. A frame says 120 px at most, so words that were larger on another page have a size of their own since.
fn said_once(slides: &Value) -> Value {
    match slides {
        Value::Object(fields) => {
            let mut fields: serde_json::Map<_, _> = fields.iter().map(|(name, value)| (name.clone(), said_once(value))).collect();
            let size = fields.get("font_size").cloned();
            for paragraph in fields.get_mut("format").and_then(|format| format.get_mut("paragraphs")).and_then(Value::as_array_mut).into_iter().flatten() {
                for run in paragraph["runs"].as_array_mut().unwrap() { if size.is_some() && run["style"].get("font_size") == size.as_ref() { run["style"].as_object_mut().unwrap().remove("font_size"); } }
            }
            Value::Object(fields)
        }
        Value::Array(entries) => entries.iter().map(said_once).collect(),
        other => other.clone(),
    }
}

/// Text of a layout stops at 120 px. The page that the deck had before has it as it was, so the preset is still known as this one.
#[test]
fn a_deck_that_comes_back_from_another_page_has_its_design_again() {
    let bare = created(json!({}));
    let presets = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"].map(|preset| (preset, composed(preset)));
    for (name, start) in presets.into_iter().chain([("no preset", bare)]) {
        // The way back from a page in portrait format leaves the texts of a slide a third of their size, which is less than a text can have.
        for page in PAGES.into_iter().chain([[3840, 2160]]).chain((name == "no preset").then_some([1080, 1920])) {
            let back = resized(&resized(&start, page), [1280, 720]);
            assert_eq!(back["deck"]["design"], start["deck"]["design"], "{name} over {page:?}");
            // On a page of other proportions the text takes the smaller factor, and there is no saying afterwards what it was before.
            if page[0] * 9 == page[1] * 16 && page[1] < 2160 { assert_eq!(differences(&said_once(&back["deck"]["slides"]), &said_once(&start["deck"]["slides"]), ""), Vec::<String>::new(), "{name} over {page:?}"); }
        }
        // One way or two ways make no difference either.
        let (over, straight) = (resized(&resized(&start, [2560, 1440]), [960, 720]), resized(&start, [960, 720]));
        assert_eq!(over["deck"]["design"], straight["deck"]["design"], "{name}");
        designed(&over, "stylish");
    }
}

/// The page and the design of a deck can be changed in any order, also when the design is the one that the deck has.
#[test]
fn a_design_comes_to_a_page_of_any_size_as_to_the_usual_one() {
    let plain = applied(&created(json!({})), json!([{"op":"add_elements","slide_id":"slide-1","elements":own()}])).unwrap();
    for (start, page_of_own, targets) in [(composed("trust"), 1, vec!["luxury", "trust", "dynamic"]), (composed("minimal"), 1, vec!["minimal", "pop"]), (plain, 0, vec!["stylish"])] {
        for target in targets {
            let usual = designed(&start, target).0;
            for page in PAGES {
                let name = format!("{target} on {page:?}");
                let (mut small, expected) = (resized(&start, page), resized(&usual, page));
                for saved in [false, true] {
                    if saved { small = reopened(&small); }
                    let (changed, warnings) = designed(&small, target);
                    assert_eq!(warnings, json!([]), "{name}, saved {saved}");
                    // A file says more about its texts than a new deck does.
                    if !saved { assert_eq!(differences(&changed["deck"], &expected["deck"], ""), Vec::<String>::new(), "{name}"); }
                    let frames = |document: &Value| -> Vec<Value> { document["deck"]["slides"].as_array().unwrap().iter().flat_map(|slide| slide["elements"].as_array().unwrap()).map(|element| json!(frame(element))).collect() };
                    assert_eq!(differences(&json!(frames(&changed)), &json!(frames(&expected)), ""), Vec::<String>::new(), "{name}, saved {saved}");
                    // What somebody put there stays as it was. Only words without a typeface get that of the theme.
                    let own = |document: &Value, id: &str| {
                        let mut own = element(document, page_of_own, id).clone();
                        let family = own.as_object_mut().unwrap().remove("format").map_or(Value::Null, |format| format["font_family"].clone());
                        (own, family)
                    };
                    for id in ["own", "own-line"] {
                        let ((now, family), (was, before)) = (own(&changed, id), own(&small, id));
                        assert_eq!(differences(&now, &was, ""), Vec::<String>::new(), "{name}, saved {saved}");
                        if id == "own" { assert_eq!(family, if before.is_null() { json!("@minor") } else { before }, "{name}, saved {saved}"); }
                    }
                    // The deck is known as one of this design again, also after it was saved.
                    let (next, _) = designed(&if saved { changed } else { reopened(&changed) }, "public");
                    let ids = |list: &Value| list.as_array().unwrap().iter().map(|entry| entry["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
                    assert_eq!((ids(&next["deck"]["design"]["masters"]), next["deck"]["design"]["layouts"].as_array().unwrap().len()), (vec!["preset-master".to_owned()], 10), "{name}, saved {saved}");
                }
            }
        }
    }
}

/// An object is made for the usual page. On a smaller one it has the same share of each side and its text keeps its size; on a larger one all of it is
/// larger.
#[test]
fn a_new_object_takes_its_share_of_the_page() {
    for input in [json!({"kind":"text"}), json!({"kind":"shape","preset":"rect"}), json!({"kind":"table","rows":4,"columns":3}), json!({"kind":"table","rows":12,"columns":8}), json!({"kind":"chart","preset":"column"}), json!({"kind":"line"}), json!({"kind":"arrow"})] {
        let make = |page: Option<[u32; 2]>| {
            let mut value = input.clone();
            value["op"] = json!("create_object");
            value["id"] = json!("new");
            if let Some([width, height]) = page { value["page"] = json!({"width":width,"height":height}); }
            request(value)
        };
        let usual = make(None);
        assert_eq!(make(Some([1280, 720])), usual, "{input}");
        for page in PAGES.into_iter().chain([[720, 1280], [1920, 800]]) {
            let (made, name) = (make(Some(page)), format!("{input} on {page:?}"));
            let [across, down] = [f64::from(page[0]) / 1280.0, f64::from(page[1]) / 720.0];
            let larger = across.min(down).max(1.0);
            let share = if larger > 1.0 { [larger, larger] } else { [across.min(1.0), down.min(1.0)] };
            let ([x, y, width, height], [left, top, wide, high]) = (frame(&made), frame(&usual));
            for (now, was, share) in [(x, left, share[0]), (y, top, share[1]), (width, wide, share[0])] { assert!((now - was * share).abs() < 0.01, "{name}: {now} of {was}"); }
            assert!(x + width <= f64::from(page[0]) + 0.01 && y + height <= f64::from(page[1]) + 0.01, "{name}");
            // The rows of a table and the thickness of a line are no share of the page.
            let own = matches!(usual["type"].as_str().unwrap(), "table" | "connector");
            if larger > 1.0 || !own { assert!((height - high * share[1]).abs() < 0.01, "{name}: {height} of {high}"); }
            if usual["font_size"].is_number() { assert!((number(&made, "font_size") - number(&usual, "font_size") * larger).abs() < 0.01, "{name}"); }
            if usual["stroke_width"].is_number() { assert!((number(&made, "stroke_width") - number(&usual, "stroke_width") * larger).abs() < 0.01, "{name}"); }
            let document = resized(&created(json!({})), page);
            applied(&document, json!([{"op":"add_elements","slide_id":"slide-1","elements":[made]}])).unwrap_or_else(|error| panic!("{name}: {error}"));
        }
    }
}

/// A picture has the size that was asked for wherever the page has room for it.
#[test]
fn a_new_picture_lies_on_the_page() {
    let picture = |width: u32, height: u32| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(width, height, image::Rgb([51, 102, 153]))).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        STANDARD.encode(bytes.into_inner())
    };
    for (width, height) in [(80, 40), (60, 60), (30, 120)] {
        let base64 = picture(width, height);
        for page in PAGES.into_iter().chain([[1280, 720], [400, 400]]) {
            for size in [320, 640] {
                let made = request(json!({"op":"create_asset","id":"new","base64":base64,"mime_type":"image/png","alt":"A plain area","size":size,"page":{"width":page[0],"height":page[1]}}));
                let ([x, y, wide, high], name) = (frame(&made), format!("{width}x{height} at {size} on {page:?}"));
                assert!(x >= 0.0 && y >= 0.0 && x + wide <= f64::from(page[0]) + 0.01 && y + high <= f64::from(page[1]) + 0.01, "{name}: {made}");
                assert!((wide / high - f64::from(width) / f64::from(height)).abs() < 0.01, "{name}");
                assert!(wide.max(high) <= f64::from(size) + 0.01, "{name}");
                if f64::from(page[0].min(page[1])) >= f64::from(size) { assert!((wide.max(high) - f64::from(size)).abs() < 0.01, "{name}: {wide} x {high}"); }
            }
        }
    }
}

/// A picture and a process of which nobody has said how large they shall be take as much room on every page, and all of it in proportion.
#[test]
fn a_fitted_picture_and_a_process_take_as_much_room_as_on_the_usual_page() {
    let base64 = |width: u32, height: u32| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(width, height, image::Rgb([51, 102, 153]))).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        STANDARD.encode(bytes.into_inner())
    };
    let steps = |count: usize| json!(["Collect", "Verify", "Publish", "Measure", "Improve", "Repeat"][..count]);
    let picture = |width, height| json!({"op":"create_picture","base64":base64(width, height),"mime_type":"image/png","alt":"A plain area"});
    for input in [picture(160, 90), picture(64, 64), picture(60, 90), json!({"op":"create_diagram","steps":steps(2)}), json!({"op":"create_diagram","steps":steps(6)})] {
        let make = |page: Option<[u32; 2]>| { let mut value = input.clone(); value["id"] = json!("new"); if let Some([width, height]) = page { value["page"] = json!({"width":width,"height":height}); } request(value) };
        let usual = make(None);
        assert_eq!(make(Some([1280, 720])), usual);
        for page in PAGES.into_iter().chain([[720, 1280], [1080, 1080], [1920, 800], [400, 400]]) {
            let (made, name) = (make(Some(page)), format!("{} on {page:?}", usual["type"]));
            let [across, down] = [f64::from(page[0]) / 1280.0, f64::from(page[1]) / 720.0];
            let even = across.min(down);
            let [across, down] = if even > 1.0 { [even, even] } else { [across.min(1.0), down.min(1.0)] };
            let ([x, y, width, height], [left, top, wide, high]) = (frame(&made), frame(&usual));
            assert!((x - left * across).abs() < 0.01 && (y - top * down).abs() < 0.01 && x + width <= f64::from(page[0]) && y + height <= f64::from(page[1]), "{name}: {:?}", frame(&made));
            if usual["type"] == "picture" { assert!((width - wide * even).abs() < 0.01 && (height - high * even).abs() < 0.01, "{name}: {width} x {height}"); }
            else {
                assert!((width - wide * across).abs() < 0.01 && made["view_width"] == made["width"] && made["view_height"] == made["height"], "{name}");
                for (child, before) in made["children"].as_array().unwrap().iter().zip(usual["children"].as_array().unwrap()).filter(|(child, _)| child["type"] == "text") { assert!((number(child, "font_size") - (number(before, "font_size") * even).max(8.0)).abs() < 0.01, "{name}: {child}"); }
            }
            let document = resized(&created(json!({})), page);
            let changed = applied(&document, json!([{"op":"add_elements","slide_id":"slide-1","elements":[made]}])).unwrap_or_else(|error| panic!("{name}: {error}"));
            let found = request(json!({"op":"preflight_presentation","document":changed,"options":{"page_indices":[0]}}))["findings"].clone();
            assert!(found.as_array().unwrap().iter().all(|finding| finding["code"] != "TEXT_OVERFLOW" && finding["code"] != "OFF_SLIDE"), "{name}: {found}");
            if usual["type"] != "picture" { continue; }
            let mut operation = input.clone();
            for (field, value) in [("op", "add_picture"), ("slide_id", "slide-1"), ("id", "new")] { operation[field] = json!(value); }
            assert_eq!(element(&applied(&document, json!([operation])).unwrap(), 0, "new"), element(&changed, 0, "new"), "{name}");
        }
    }
}

fn example(id: &str) -> Value { request(json!({"op":"part_catalog"}))["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == id).unwrap()["example"].clone() }

fn inserted(document: &Value, spec: &Value) -> Value {
    request(json!({"op":"insert_part","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"part","spec":spec}))["document"].clone()
}

/// A new part on a larger page is what it would be on the usual one, only larger. On a smaller page it is drawn for the share that it gets there.
#[test]
fn a_part_is_as_large_as_its_page_and_can_be_changed_there() {
    for id in ["flow/balanced", "matrix/labeled", "flow/swimlane", "correlation/c4-container", "vertical-bar-graph/balanced", "list-horizontal/labeled"] {
        for design in [None, Some("trust")] {
            let start = created(design.map_or(json!({}), |design| json!({"design_preset":design})));
            let spec = example(id);
            let usual = inserted(&start, &spec);
            for page in PAGES {
                let name = format!("{id} in {design:?} on {page:?}");
                let made = inserted(&resized(&start, page), &spec);
                let [across, down] = [f64::from(page[0]) / 1280.0, f64::from(page[1]) / 720.0];
                if across.min(down) > 1.0 {
                    assert_eq!(differences(element(&made, 0, "part"), element(&resized(&usual, page), 0, "part"), ""), Vec::<String>::new(), "{name}");
                } else {
                    assert_eq!(differences(&json!(frame(element(&made, 0, "part"))), &json!([64.0 * across, 144.0 * down, 1152.0 * across, 512.0 * down]), ""), Vec::<String>::new(), "{name}");
                }
                assert_eq!(made["parts"][0]["stale"], false, "{name}");
                for document in [&made, &reopened(&made)] {
                    let mut spec = document["parts"][0]["spec"].clone();
                    spec["title"] = json!("Another title");
                    let changed = request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"part","spec":spec}))["document"].clone();
                    assert_eq!(differences(&json!(frame(element(&changed, 0, "part"))), &json!(frame(element(&made, 0, "part"))), ""), Vec::<String>::new(), "{name}");
                    assert_eq!(changed["parts"][0]["stale"], false, "{name}");
                    // Nothing in it is smaller than before.
                    let sizes = |document: &Value| -> Vec<f64> { fn all(element: &Value, found: &mut Vec<f64>) { found.extend(element["font_size"].as_f64()); for child in element["children"].as_array().into_iter().flatten() { all(child, found); } } let mut found = Vec::new(); all(element(document, 0, "part"), &mut found); found };
                    let least = |sizes: Vec<f64>| sizes.into_iter().fold(f64::MAX, f64::min);
                    assert!((least(sizes(&changed)) - least(sizes(&made))).abs() < 0.03, "{name}");
                }
            }
        }
    }
}

/// A frame that no slide of the usual size could hold.
#[test]
fn a_part_takes_a_frame_of_its_own_on_a_larger_page() {
    let layout = json!({"x":96,"y":216,"width":1728,"height":768,"show_title":true});
    let nodes = json!([{"id":"a","label":"Alpha","x":40,"y":120,"width":320,"height":160},{"id":"b","label":"Beta","x":730,"y":120,"width":320,"height":160}]);
    let graph = json!({"version":1,"title":"Path","show_title":false,"nodes":nodes,"edges":[{"id":"e","source":"a","target":"b"}]});
    let arranged = request(json!({"op":"layout_graph","input":{"version":1,"title":"Path","nodes":[{"id":"a","label":"Alpha"},{"id":"b","label":"Beta"},{"id":"c","label":"Gamma"}],"edges":[{"id":"ab","source":"a","target":"b"},{"id":"bc","source":"b","target":"c"}]}}));
    let mut operations: Vec<_> = [graph, arranged].into_iter().map(|graph| json!({"op":"add_graph","slide_id":"slide-1","id":"part","layout":layout,"spec":graph})).collect();
    for id in ["flow/balanced", "flow/swimlane", "correlation/c4-container", "matrix/labeled"] {
        let mut spec = example(id);
        spec["layout"] = layout.clone();
        operations.push(json!({"op":"add_part","slide_id":"slide-1","id":"part","spec":spec}));
    }
    let start = created(json!({}));
    let large = resized(&start, [1920, 1080]);
    for operation in operations {
        let name = operation["spec"]["preset"].clone();
        let made = applied(&large, json!([operation])).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(frame(element(&made, 0, "part")), [96.0, 216.0, 1728.0, 768.0], "{name}");
        assert_eq!(reopened(&made)["parts"][0]["stale"], false, "{name}");
        let refused = applied(&start, json!([operation])).unwrap_err();
        assert!(refused.contains("part"), "{name}: {refused}");
    }
}

/// A frame says sizes up to 120 px. What gets larger than that with its page says it in its words, as far as 400 px, and has its size again on the page that it
/// had before.
#[test]
fn a_large_text_takes_a_larger_page_and_the_first_one_again() {
    let size = |element: &Value| element["format"]["paragraphs"].as_array().into_iter().flatten().flat_map(|paragraph| paragraph["runs"].as_array().unwrap()).filter_map(|run| run["style"]["font_size"].as_f64()).fold(number(element, "font_size"), f64::max);
    let text = |id: &str, [x, y]: [f64; 2], words: &str, size: f64| json!({"type":"text","id":id,"x":x,"y":y,"width":560.0,"height":150.0,"text":words,"font_size":size,"color":"@dk1","bold":false});
    let shape = json!({"type":"shape","id":"shape","preset":"rect","x":660.0,"y":60.0,"width":560.0,"height":150.0,"fill":"@lt2","stroke":"@dk1","stroke_width":1.0,"text":"45","font_size":110.0,"color":"@dk1","bold":true});
    let group = json!({"type":"group","id":"group","x":660.0,"y":260.0,"width":560.0,"height":150.0,"view_width":560.0,"view_height":150.0,"children":[text("inside", [0.0, 0.0], "94%", 104.0)]});
    let start = applied(&created(json!({})), json!([{"op":"add_elements","slide_id":"slide-1","elements":[text("number", [60.0, 60.0], "1,200", 100.0), shape, group, text("empty", [60.0, 460.0], "", 110.0)]}])).unwrap();
    let texts = |document: &Value| [element(document, 0, "number").clone(), element(document, 0, "shape").clone(), element(document, 0, "group")["children"][0].clone()];
    let sizes = |document: &Value| texts(document).map(|text| size(&text));
    let near = |left: [f64; 3], right: [f64; 3]| left.iter().zip(right).all(|(left, right)| (left - right).abs() < 0.7);
    for (page, factor) in [([1920, 1080], 1.5), ([2560, 1440], 2.0), ([3840, 2160], 3.0)] {
        let large = resized(&start, page);
        for document in [&large, &reopened(&large)] {
            assert!(near(sizes(document), [100.0, 110.0, 104.0].map(|size| size * factor)), "{page:?}: {:?}", sizes(document));
            assert!(texts(document).iter().all(|text| number(text, "font_size") <= 120.0), "{page:?}");
            let back = resized(document, [1280, 720]);
            assert!(near(sizes(&back), [100.0, 110.0, 104.0]), "{page:?} and back: {:?}", sizes(&back));
            reopened(&back);
        }
        assert_eq!(number(element(&large, 0, "empty"), "font_size"), 120.0, "{page:?}: without words there is nothing to say it");
    }
    // A corner that somebody drags makes the words larger in the same way.
    let operation = json!({"op":"resize","ids":["number"],"x":60.0,"y":60.0,"width":840.0,"height":225.0});
    let dragged = request(json!({"op":"edit_selection","document":start,"expected_revision":start["revision"],"slide_id":"slide-1","operation":operation}))["transaction"]["document"].clone();
    assert!(near(sizes(&dragged), [150.0, 110.0, 104.0]), "{:?}", sizes(&dragged));
    // The words of a table have one size, which its frame says.
    let table = json!({"type":"table","id":"table","x":60.0,"y":60.0,"width":1100.0,"height":400.0,"font_size":100.0,"rows":[["A","B"],["1","2"]]});
    let start = applied(&created(json!({})), json!([{"op":"add_elements","slide_id":"slide-1","elements":[table]}])).unwrap();
    let refused = execute_request(json!({"op":"resize_canvas","document":start,"expected_revision":start["revision"],"width":1920,"height":1080,"mode":"scale"})).unwrap_err().to_string();
    assert!(refused.contains("table") && refused.contains("150px"), "{refused}");
}

/// A line gets thinner and thicker with its page, as far as a line can.
#[test]
fn a_line_stops_at_the_widths_that_it_can_have() {
    let line = |id: &str, y: f64, width: f64| json!({"type":"connector","id":id,"x":100.0,"y":y,"width":400.0,"height":1.0,"color":"@dk1","stroke_width":width,"arrow":false});
    let shape = |id: &str, y: f64, width: f64| json!({"type":"shape","id":id,"preset":"rect","x":100.0,"y":y,"width":400.0,"height":100.0,"fill":"@lt2","stroke":"@dk1","stroke_width":width,"text":"","font_size":18,"color":"@dk1","bold":false});
    let start = applied(&created(json!({})), json!([{"op":"add_elements","slide_id":"slide-1","elements":[line("thin", 100.0, 0.75), line("thick", 140.0, 14.0), shape("fine", 200.0, 0.75), shape("strong", 360.0, 14.0)]}])).unwrap();
    for (page, expected) in [([640, 360], [0.5, 7.0, 0.375, 7.0]), ([2560, 1440], [1.5, 20.0, 1.5, 20.0])] {
        let changed = resized(&start, page);
        assert_eq!(["thin", "thick", "fine", "strong"].map(|id| number(element(&changed, 0, id), "stroke_width")), expected, "{page:?}");
        reopened(&changed);
    }
}

/// A page number is a field of the file. A deck with one is saved as often as somebody wants, on this page and on another, and the field stays.
#[test]
fn a_page_number_stays_a_field_when_its_deck_is_resized_and_saved_again() {
    let numbers = |document: &Value| -> Vec<Value> {
        document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().flat_map(|element| element["format"]["paragraphs"].as_array().cloned().unwrap_or_default())
            .flat_map(|paragraph| paragraph["runs"].as_array().cloned().unwrap_or_default()).filter(|run| !run["field"].is_null()).map(|run| json!([run["text"], run["field"]["kind"]])).collect()
    };
    let card = |label: &str| json!({"kind":"cards","items":[{"label":label,"detail":"説明の文"}]});
    for setup in [json!({}), json!({"design_preset":"trust"}), json!({"design_preset":"minimal"})] {
        let spec = json!({"title":"三つの対策","footer":"社外秘","page_number":true,"pattern":{"id":"columns/3"},"slots":{"column-1":card("積み込み"),"column-2":card("経路"),"column-3":card("連絡")}});
        let mut document = applied(&created(setup.clone()), json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":spec}])).unwrap();
        let expected = numbers(&document);
        assert_eq!(expected, [json!(["1", "slidenum"])], "{setup}");
        for page in [[960, 540], [1280, 720], [1920, 1080]] {
            document = reopened(&resized(&reopened(&document), page));
            assert_eq!(numbers(&document), expected, "{setup} {page:?}");
        }
    }
}


/// The colors of an element and of all that is in it, in their order.
fn colors(element: &Value) -> Vec<String> {
    match element {
        Value::Object(fields) => fields.values().flat_map(colors).collect(),
        Value::Array(entries) => entries.iter().flat_map(colors).collect(),
        Value::String(text) if text.starts_with('@') || text.len() == 6 && text.bytes().all(|byte| byte.is_ascii_hexdigit()) => vec![text.clone()],
        _ => Vec::new(),
    }
}

/// Whether the part is stale, and how many times as wide and as high as its definition it is, in hundredths.
fn state(document: &Value, part: usize) -> (bool, Option<[i64; 2]>) {
    let part = &document["parts"][part];
    (part["stale"].as_bool().unwrap(), part.get("scaled").map(|scaled| ["across", "down"].map(|side| (number(scaled, side) * 100.0).round() as i64)))
}

fn renamed(document: &Value, part: usize) -> Result<Value, String> {
    let part = &document["parts"][part];
    let mut spec = part["spec"].clone();
    spec["title"] = json!("Another title");
    execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":part["slide_id"],"id":part["element_id"],"spec":spec})).map(|answer| answer["document"].clone()).map_err(|error| error.to_string())
}

fn drawing(document: &Value, part: usize) -> &Value {
    let part = &document["parts"][part];
    let slide = document["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == part["slide_id"]).unwrap();
    element(document, slide, part["element_id"].as_str().unwrap())
}

/// A diagram that came to another page with its slide is what it was, only larger or smaller. It has the colors of another design as on the usual page, and back
/// there it can be changed again, also when the file was saved and opened on the way.
#[test]
fn a_diagram_goes_to_another_page_and_back_with_its_definition() {
    let pages = [([1920, 1080], [150, 150]), ([960, 540], [75, 75]), ([1366, 768], [107, 107]), ([960, 720], [75, 100])];
    for (index, id) in ["flow/cards", "list-horizontal/icon-cards", "cycle/labeled", "matrix/swot", "tree/org-chart", "list/agenda"].into_iter().enumerate() {
        let made = inserted(&created(json!({"design_preset":"public"})), &example(id));
        let expected = colors(drawing(&designed(&made, "pop").0, 0));
        // The first one goes to all pages, and the others to one of them each.
        for (page, factors) in pages.into_iter().enumerate().filter(|(at, _)| index == 0 || index % pages.len() == *at).map(|(_, page)| page) {
            let place = format!("{id} {page:?}");
            let there = resized(&made, page);
            assert_eq!(state(&there, 0), (true, Some(factors)), "{place}");
            // On a page of other proportions the way back would make the texts of the deck smaller, so nobody is sent there.
            let refused = renamed(&there, 0).unwrap_err();
            assert!(refused.contains("part metadata is stale") && refused.contains("a page of 1280 x 720") == (page != [960, 720]) && refused.contains("a page of other proportions") == (page == [960, 720]), "{place}: {refused}");
            let colored = designed(&there, "pop").0;
            assert_eq!(colors(drawing(&colored, 0)), expected, "{place}");
            // This one has nothing but colors of the theme, which are the same words in every design.
            assert!(id == "cycle/labeled" || colors(drawing(&there, 0)) != expected, "{place}");
            for (name, document) in [("there", &there), ("saved", &reopened(&there)), ("colored", &colored), ("saved twice", &reopened(&reopened(&colored)))] {
                assert_eq!(state(document, 0), state(&there, 0), "{place} {name}");
                let back = resized(document, [1280, 720]);
                assert_eq!(state(&back, 0), (false, None), "{place} {name}");
                let changed = renamed(&back, 0).unwrap_or_else(|error| panic!("{place} {name}: {error}"));
                assert_eq!(state(&changed, 0), (false, None), "{place} {name}");
                if name == "there" && matches!(page, [1920, 1080] | [960, 540]) { assert_eq!(differences(drawing(&back, 0), drawing(&made, 0), ""), Vec::<String>::new(), "{place}"); }
            }
            // What somebody has changed by hand stays theirs.
            let mut own = drawing(&there, 0).clone();
            own["children"][0]["width"] = json!(number(&own["children"][0], "width") - 1.0);
            let at = there["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element| element["id"] == own["id"]).unwrap();
            let operations = json!([{"op":"replace","path":format!("/deck/slides/0/elements/{at}"),"value":own}]);
            let answer = request(json!({"op":"transaction","document":there,"transaction":{"expected_revision":there["revision"],"expected_hash":there["hash"],"operations":operations}}));
            let edited = &answer["document"];
            let back = resized(edited, [1280, 720]);
            for document in [edited, &back] {
                assert_eq!(state(document, 0), (true, None), "{place}");
                assert!(renamed(document, 0).unwrap_err().contains("Undo that edit"), "{place}");
            }
            let undone = request(json!({"op":"undo_transaction","document":edited,"expected_revision":edited["revision"],"receipt":answer["receipt"]}))["document"].clone();
            assert_eq!(undone["parts"], there["parts"], "{place}");
        }
    }
}

/// None of the steps that follow an edit changes a diagram that goes along with its page.
#[test]
fn every_diagram_keeps_its_definition_on_another_page() {
    const SLIDES: usize = 22;
    let one = created(json!({"design_preset":"trust"}));
    let copies: Vec<_> = (2..=SLIDES).map(|slide| json!({"op":"duplicate","slide_id":"slide-1","id":format!("slide-{slide}")})).collect();
    let start = request(json!({"op":"edit_slides","document":one,"expected_revision":one["revision"],"operations":copies}))["document"].clone();
    for presets in request(json!({"op":"part_catalog"}))["presets"].as_array().unwrap().chunks(SLIDES) {
        // One on each slide, for a deck takes about as long as its diagrams together.
        let added: Vec<_> = presets.iter().enumerate().map(|(slide, preset)| json!({"op":"add_part","slide_id":format!("slide-{}", slide + 1),"id":"part","spec":preset["example"]})).collect();
        let made = applied(&start, json!(added)).unwrap();
        for (name, document) in [("made", &made), ("opened", &reopened(&made))] {
            let there = resized(document, [1920, 1080]);
            let back = resized(&there, [1280, 720]);
            for (part, preset) in presets.iter().enumerate() {
                assert_eq!([&there, &back].map(|document| state(document, part)), [(true, Some([150, 150])), (false, None)], "{} {name}", preset["id"]);
            }
        }
    }
}

/// Copies of a diagram on another page are managed parts too, wherever they come from, and an edit of its words says what it does to the part.
#[test]
fn a_diagram_on_another_page_is_copied_with_its_definition() {
    let made = inserted(&created(json!({"design_preset":"public"})), &example("flow/cards"));
    let there = resized(&made, [1920, 1080]);
    let id = there["parts"][0]["element_id"].clone();
    let ask = |document: &Value, mut value: Value| { value["document"] = document.clone(); value["expected_revision"] = document["revision"].clone(); execute_request(value) };
    let element = json!({"op":"edit_elements","slide_id":"slide-1","operations":[{"op":"duplicate","id":id,"new_id":"second"}]});
    let slide = json!({"op":"edit_slides","operations":[{"op":"duplicate","slide_id":"slide-1","id":"second"}]});
    let clipboard = ask(&there, json!({"op":"edit_selection","slide_id":"slide-1","operation":{"op":"copy","ids":[id],"format":"keep_source_formatting"}})).unwrap()["clipboard"].clone();
    let paste = json!({"op":"edit_selection","slide_id":"slide-1","operation":{"op":"paste","id_prefix":"second","dx":0,"dy":0},"clipboard":clipboard});
    for (name, copy) in [("element", &element), ("slide", &slide), ("clipboard", &paste)] {
        let answer = ask(&there, copy.clone()).unwrap_or_else(|error| panic!("{name}: {error}"));
        let copied = answer.get("transaction").unwrap_or(&answer)["document"].clone();
        assert_eq!([state(&copied, 0), state(&copied, 1)], [(true, Some([150, 150])); 2], "{name}");
        let back = resized(&copied, [1280, 720]);
        for part in 0..2 { assert_eq!(state(&renamed(&back, part).unwrap(), part), (false, None), "{name}"); }
    }
    // Slides of the usual page come to a presentation with a larger one, as `import_slides` says that they can.
    let target = resized(&created(json!({"design_preset":"trust"})), [1920, 1080]);
    let imported = ask(&target, json!({"op":"import_slides","expected_hash":target["hash"],"source":there,"source_slide_ids":["slide-1"],"prefix":"in"})).unwrap()["document"].clone();
    assert_eq!(state(&imported, 0), (true, Some([150, 150])));
    assert_eq!(state(&renamed(&resized(&imported, [1280, 720]), 0).unwrap(), 0), (false, None));
    let word = made["parts"][0]["spec"]["data"]["steps"][0]["label"].as_str().unwrap();
    let replaced = ask(&there, json!({"op":"replace_text","options":{"search":{"query":word},"replacement":"New","replace_all":true}})).unwrap();
    assert!(replaced["render_warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "MANAGED_PART_STALE"), "{}", replaced["render_warnings"]);
    assert_eq!(state(&replaced["document"], 0), (true, None));
}

/// A version that does not know the size of a part passes over it and takes the part for one that was changed by hand, as it always did.
#[test]
fn the_size_of_a_diagram_does_not_keep_an_earlier_version_from_opening_the_file() {
    let there = resized(&inserted(&created(json!({"design_preset":"public"})), &example("flow/cards")), [1920, 1080]);
    let saved = STANDARD.decode(request(json!({"op":"export_presentation","document":there}))["base64"].as_str().unwrap()).unwrap();
    let mut package = aislide_core::package::Package::open(saved).unwrap();
    let path = package.parts().keys().find(|path| path.starts_with("customXml/aislide-provenance")).unwrap().clone();
    let record = package.text(&path).unwrap().to_owned();
    let (before, scaled) = record.split_once(" scaled=\"").unwrap();
    let (scaled, after) = scaled.split_once('"').unwrap();
    assert!(scaled.contains("render_sha256") && !record.contains("name=\"scaled\""), "{scaled}");
    package.replace_part(&path, format!("{before}{after}").into_bytes()).unwrap();
    let opened = request(json!({"op":"open_presentation","id":"earlier","base64":STANDARD.encode(package.save().unwrap())}))["document"].clone();
    assert_eq!(state(&opened, 0), (true, None));
    assert!(renamed(&opened, 0).unwrap_err().contains("Undo that edit"));
}


/// Somebody can keep the deck of before, or the diagram alone, and put it back into a presentation whose page got another size since. It is what the definition
/// draws, and the presentation can be worked with.
#[test]
fn a_diagram_that_is_put_back_is_what_its_definition_draws() {
    let made = inserted(&created(json!({"design_preset":"public"})), &example("flow/cards"));
    let there = resized(&made, [1920, 1080]);
    let at = there["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "part").unwrap();
    for (name, path, value) in [("the deck", "/deck".to_owned(), &made["deck"]), ("the diagram", format!("/deck/slides/0/elements/{at}"), drawing(&made, 0))] {
        let answer = request(json!({"op":"transaction","document":there,"transaction":{"expected_revision":there["revision"],"expected_hash":there["hash"],"operations":[{"op":"replace","path":path,"value":value}]}}));
        let back = answer["document"].clone();
        assert_eq!((state(&back, 0), state(&reopened(&back), 0)), ((false, None), (false, None)), "{name}");
        request(json!({"op":"export_project","document":back}));
        assert_eq!(state(&renamed(&back, 0).unwrap(), 0), (false, None), "{name}");
        let undone = request(json!({"op":"undo_transaction","document":back,"expected_revision":back["revision"],"receipt":answer["receipt"]}))["document"].clone();
        assert_eq!((&undone["deck"], &undone["parts"]), (&there["deck"], &there["parts"]), "{name}");
    }
}

/// By how much a text may be higher than its frame, for other fonts and roundings, grows with the page. What has room on the usual page has it on a larger one.
#[test]
fn a_text_with_room_on_the_usual_page_has_it_on_a_larger_one() {
    let overflows = |document: &Value| request(json!({"op":"measure_layout","deck":document["deck"]}))["measurements"].as_array().unwrap().iter().find(|text| text["element_id"] == "line").unwrap()["overflow"].as_bool().unwrap();
    // A line of 20 px is 23 px high, in whatever font.
    for (missing, expected) in [(0.0, false), (0.8, false), (1.5, true)] {
        let line = json!({"type":"text","id":"line","x":100.0,"y":100.0,"width":300.0,"height":23.0 - missing,"text":"One line","font_size":20.0,"color":"@dk1","bold":false,"format":{"padding":{"left":0,"right":0,"top":0,"bottom":0}}});
        let usual = applied(&created(json!({})), json!([{"op":"add_elements","slide_id":"slide-1","elements":[line]}])).unwrap();
        assert_eq!(overflows(&usual), expected, "{missing}");
        for page in [[1920, 1080], [3840, 2160]] { assert_eq!(overflows(&resized(&usual, page)), expected, "{missing} {page:?}"); }
    }
}

/// A file has its sizes in hundredths of a point, and those of the levels in halves of one. The presentation is known by them on the page that it was saved on, so
/// all levels go along with it from there.
#[test]
fn a_file_with_rounded_sizes_takes_all_its_levels_to_another_page() {
    let levels = |document: &Value| -> Vec<f64> {
        let saved = STANDARD.decode(request(json!({"op":"export_presentation","document":document}))["base64"].as_str().unwrap()).unwrap();
        let package = aislide_core::package::Package::open(saved).unwrap();
        let master = package.text("ppt/slideMasters/slideMaster1.xml").unwrap();
        let body = master.split_once("<p:bodyStyle>").unwrap().1.split_once("</p:bodyStyle>").unwrap().0;
        body.split("<a:defRPr").skip(1).filter_map(|level| level.split_once('>')?.0.split_once(" sz=\"")?.1.split_once('"')?.0.parse().ok()).collect()
    };
    // With words in a star the file is one of those that are read with all that their texts take from the master. A plain one shows the same without that.
    let star = json!({"type":"shape","id":"star","preset":"star5","x":100,"y":200,"width":400,"height":200,"fill":"@accent1","stroke":"@accent1","stroke_width":1,"text":"Words","font_size":20,"color":"@lt1","bold":false});
    let plain = created(json!({"design_preset":"trust"}));
    let starred = applied(&plain, json!([{"op":"add_elements","slide_id":"slide-1","elements":[star]}])).unwrap();
    for (made, reading) in [(&plain, Value::Null), (&starred, json!(2))] {
        let usual = levels(made);
        assert!(usual.len() > 2, "{usual:?}");
        for page in [[960, 540], [1000, 700], [1058, 595]] {
            let there = reopened(&resized(made, page));
            assert_eq!(there["origin"]["reading"], reading, "{page:?}");
            for (target, factor) in [([1280, 720], 1.0), ([1920, 1080], 1.5)] {
                for (now, usual) in levels(&resized(&there, target)).into_iter().zip(&usual) { assert!((now - usual * factor).abs() < 90.0, "{page:?} {target:?}: {now} for {}", usual * factor); }
            }
        }
    }
}
