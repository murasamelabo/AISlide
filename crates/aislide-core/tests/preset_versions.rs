//! Decks saved with version 1 of the preset templates keep working, and applying a preset brings them to version 2. The fixture holds what
//! the core gave before version 2 was added.
use aislide_core::{execute_request, package::Package};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn fixture() -> Value { serde_json::from_str(include_str!("fixtures/design-presets-v1.json")).unwrap() }

/// Equal values, with numbers compared the way the core recognizes a template.
fn same(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(left), Value::Number(right)) => (left.as_f64().unwrap() - right.as_f64().unwrap()).abs() < 0.0001,
        (Value::Array(left), Value::Array(right)) => left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same(left, right)),
        (Value::Object(left), Value::Object(right)) => left.len() == right.len() && right.iter().all(|(key, value)| left.get(key).is_some_and(|actual| same(actual, value))),
        _ => actual == expected,
    }
}

/// A new deck with a design of the fixture.
fn document(preset: &Value) -> Value {
    let mut deck = execute_request(json!({"op":"create_presentation","id":"fixture","title":"Fixture","setup":{"design_preset":preset["id"]}})).unwrap()["deck"].clone();
    deck["design"] = preset["design"].clone();
    execute_request(json!({"op":"new_document","id":"fixture","deck":deck})).unwrap()
}

fn tokens(deck: &Value) -> Value { execute_request(json!({"op":"design_tokens","deck":deck})).unwrap() }

fn compose(document: &Value, spec: &Value) -> Value {
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
        "operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":spec}]})).unwrap()["document"].clone()
}

fn reopened(document: &Value) -> Value {
    let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    execute_request(json!({"op":"open_presentation","id":"reopened","base64":exported["base64"]})).unwrap()["document"].clone()
}

fn ids(list: &Value) -> Vec<&str> { list.as_array().unwrap().iter().map(|entry| entry["id"].as_str().unwrap()).collect() }

#[test]
fn version_1_templates_are_recognized_with_the_tokens_they_had() {
    for preset in fixture()["presets"].as_array().unwrap() {
        let tokens = tokens(&document(preset)["deck"]);
        for (key, value) in preset["tokens"].as_object().unwrap() {
            // A size for display text and the larger sizes of sparse slides were added to the scale since.
            let actual = if key == "type_scale" { let mut scale = tokens[key].clone(); for added in ["display", "steps"] { assert!(scale.as_object_mut().unwrap().remove(added).is_some()); } scale } else { tokens[key].clone() };
            if key == "card" {
                // A card has the look of its design now, whatever version its templates have, and no line along one edge.
                let room = |card: &Value| [card["padding"].as_f64(), card["band_padding"].as_f64()];
                assert_eq!(room(&actual), room(value), "{}", preset["id"]);
                assert!(actual["surface"].is_string() && actual["radius"].is_number() && actual.get("rule").is_none(), "{}: {actual}", preset["id"]);
                continue;
            }
            assert!(same(&actual, value), "{}: {key} is {actual}, was {value}", preset["id"]);
        }
        assert_eq!(tokens["template_version"], 1, "{}", preset["id"]);
    }
}

/// Left, top, right and bottom edge of all elements of a slide whose IDs begin with `prefix`.
fn bounds(slide: &Value, prefix: &str) -> [f64; 4] {
    slide["elements"].as_array().unwrap().iter().filter(|element| element["id"].as_str().unwrap().starts_with(prefix)).fold([f64::INFINITY, f64::INFINITY, 0.0, 0.0], |all, element| {
        let [x, y, width, height] = ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap());
        [all[0].min(x), all[1].min(y), all[2].max(x + width), all[3].max(y + height)]
    })
}

/// What a slide holds between its title and its last line. Both are placeholders with the templates of version 2.
fn content(slide: &Value) -> Vec<&Value> {
    slide["elements"].as_array().unwrap().iter().filter(|element| !["c-title", "c-footer", "c-page"].contains(&element["id"].as_str().unwrap())).collect()
}

#[test]
fn stage_slides_composed_into_a_version_1_deck_come_out_as_before_and_the_others_like_today() {
    // The layouts of version 1 lack what the new stage slides build on. Heights, text sizes and spacing of the slides between them come
    // from the content and hold for every deck.
    const STAGES: [&str; 5] = ["structure/cover", "structure/section", "focus/statement", "text/quote", "structure/closing"];
    let fixture = fixture();
    let element = |slide: &Value, id: &str| slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).cloned();
    let (mut compared, mut redrawn) = (0, 0);
    for preset in fixture["presets"].as_array().unwrap() {
        let before = document(preset);
        let today = execute_request(json!({"op":"create_presentation","id":"today","title":"Today","setup":{"design_preset":preset["id"]}})).unwrap();
        for (name, expected) in preset["slides"].as_object().unwrap() {
            let composed = compose(&before, &fixture["specs"][name]);
            let slide = &composed["deck"]["slides"][0];
            assert!(slide["elements"].as_array().unwrap().iter().all(|element| !element["id"].as_str().unwrap().ends_with("-rule")), "{} {name}: no line along an edge", preset["id"]);
            if STAGES.contains(&name.as_str()) {
                // A quotation and the last cards had a line along one edge. What stands there now is in the same place with the same size of text.
                let drawn = |id: &str| id.starts_with("c-quote") || id.starts_with("c-action-") || id.starts_with("c-divider-");
                let others = |slide: &Value| { let mut slide = slide.clone(); slide["elements"].as_array_mut().unwrap().retain(|element| !drawn(element["id"].as_str().unwrap())); slide };
                assert!(same(&others(slide), &others(expected)), "{} {name}: {slide}\nwas {expected}", preset["id"]);
                for then in expected["elements"].as_array().unwrap().iter().filter(|element| { let id = element["id"].as_str().unwrap(); drawn(id) && !id.ends_with("-rule") }) {
                    let id = then["id"].as_str().unwrap();
                    let (now, before) = (bounds(slide, id), bounds(expected, id));
                    assert!(now[0] == before[0] && now[1] >= before[1] && now[2] <= before[2] && now[3] <= before[3], "{} {name} {id}: {now:?} was {before:?}", preset["id"]);
                    assert!(same(&element(slide, id).unwrap()["font_size"], &then["font_size"]), "{} {name} {id}", preset["id"]);
                    redrawn += 1;
                }
            } else {
                let current = compose(&today, &fixture["specs"][name])["deck"]["slides"][0].clone();
                assert_eq!((&slide["layout_id"], &current["layout_id"]), (&expected["layout_id"], &json!("preset-title-only")), "{} {name}", preset["id"]);
                assert_eq!(content(slide), content(&current), "{} {name}", preset["id"]);
                for id in ["c-title", "c-footer"] {
                    let (now, then) = (element(slide, id).unwrap_or_default(), element(expected, id).unwrap_or_default());
                    assert!(same(&now, &then), "{} {name} {id}: {now}\nwas {then}", preset["id"]);
                }
                for card in expected["elements"].as_array().unwrap().iter().filter(|element| { let id = element["id"].as_str().unwrap(); id.starts_with("c-column-") && !id.ends_with("-rule") }) {
                    let now = element(slide, card["id"].as_str().unwrap()).unwrap();
                    // Words without a box begin at the edge of their column and leave more room to the next one.
                    let (width, before) = (now["width"].as_f64().unwrap(), card["width"].as_f64().unwrap());
                    assert!(same(&now["x"], &card["x"]) && width <= before && width >= before * 0.85, "{} {name}: a column keeps its place across: {now}\nwas {card}", preset["id"]);
                    compared += 1;
                }
            }
            assert!(same(&composed["deck"]["design"], &preset["design"]), "{} {name} keeps its templates", preset["id"]);
        }
    }
    assert_eq!((compared, redrawn), (7 * 6, 7 * 4), "three cards on two slides of every preset, and the quotation and three cards of its stage slides");
}

#[test]
fn applying_a_preset_moves_a_version_1_deck_to_version_2_with_the_users_additions() {
    let fixture = fixture();
    // The gray of the thin frames is worked out from the colors of the theme, so it follows them.
    let without_gray = |slides: &Value| -> (Value, Vec<String>) {
        let (mut slides, mut grays) = (slides.clone(), Vec::new());
        for element in slides.as_array_mut().unwrap().iter_mut().flat_map(|slide| slide["elements"].as_array_mut().unwrap()).filter(|element| element["type"] == "shape") {
            if element["stroke"].as_str().is_some_and(|color| color.len() == 6) { grays.push(element["stroke"].take().as_str().unwrap().to_owned()); }
        }
        (slides, grays)
    };
    let note = json!({"type":"text","id":"company-note","x":64,"y":20,"width":400,"height":24,"text":"Company note","font_size":14,"color":"@dk1","bold":false});
    for preset in fixture["presets"].as_array().unwrap() {
        let mut before = compose(&document(preset), &fixture["specs"]["columns/3"]);
        let master = before["deck"]["design"]["masters"].as_array_mut().unwrap().iter_mut().find(|master| master["id"] == "preset-master").unwrap();
        master["elements"].as_array_mut().unwrap().push(note.clone());
        before["deck"]["design"]["layouts"].as_array_mut().unwrap().push(json!({"id":"company-layout","name":"Company layout","master_id":"preset-master","background":null,"elements":[]}));
        for target in [preset["id"].as_str().unwrap(), "public", "luxury"] {
            let after = execute_request(json!({"op":"apply_design_preset","deck":before["deck"],"preset_id":target})).unwrap();
            let tokens = tokens(&after);
            assert_eq!((tokens["source"].as_str().unwrap(), tokens["template_version"].as_u64()), (format!("preset:{target}").as_str(), Some(2)), "{} -> {target}", preset["id"]);
            let design = &after["design"];
            assert_eq!(ids(&design["masters"]), ["preset-master"], "the unused starter master goes");
            assert!(design["masters"][0]["elements"].as_array().unwrap().iter().any(|element| element["text"] == "Company note"));
            assert_eq!(ids(&design["layouts"]), ["preset-blank", "preset-cover", "preset-cover-half", "preset-cover-full", "preset-cover-band", "preset-title-only", "preset-title-content", "preset-two-columns", "preset-section", "preset-section-half", "preset-section-full", "preset-section-band",
                "preset-statement", "preset-statement-half", "preset-statement-full", "preset-statement-band", "preset-three-cards", "preset-visual-content", "preset-closing", "preset-closing-half", "preset-closing-full", "company-layout"]);
            let ((slides, grays), (had, were)) = (without_gray(&after["slides"]), without_gray(&before["deck"]["slides"]));
            assert!(same(&slides, &had), "{} -> {target} leaves the slides alone", preset["id"]);
            assert_eq!((grays.len(), were.len()), if preset["id"] == "stylish" { (3, 3) } else { (0, 0) }, "{} -> {target}", preset["id"]);
            assert!(grays.iter().zip(&were).all(|(gray, was)| (gray == was) == (preset["id"] == target)), "{} -> {target}: {were:?} {grays:?}", preset["id"]);
        }
    }
}

/// The deck of an open session replaced as the client does it, so that saving patches the file it came from.
fn replaced(document: &Value, deck: &Value) -> Value {
    execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}})).unwrap()["document"].clone()
}

/// Most designs of version 1 have a thin line at the foot, and the first date, footer or number stands on it. The others stand beside it in any order, clear of the content
/// above them.
#[test]
fn the_fields_of_a_version_1_deck_stand_in_one_row() {
    let fixture = fixture();
    for preset in fixture["presets"].as_array().unwrap() {
        let start = compose(&document(preset), &fixture["specs"]["columns/3"])["deck"].clone();
        for order in [["date", "footer", "slide_number"], ["footer", "date", "slide_number"], ["slide_number", "date", "footer"]] {
            let deck = order.into_iter().fold(start.clone(), |deck, kind| execute_request(json!({"op":"set_design_field","deck":deck,"field":{"master_id":"preset-master","kind":kind,"text":"Own words","reference_date":"2026-12-26"}})).unwrap());
            let master = deck["design"]["masters"].as_array().unwrap().iter().find(|master| master["id"] == "preset-master").unwrap();
            for owner in [master, &deck["slides"][0]] {
                let fields = owner["elements"].as_array().unwrap().iter().filter(|element| order.iter().any(|kind| element["format"]["placeholder"]["kind"] == *kind));
                let rows: Vec<_> = fields.map(|element| (element["y"].as_f64().unwrap(), element["height"].as_f64().unwrap())).collect();
                assert_eq!(rows, [(672.0, 32.0); 3], "{} {order:?} on {}", preset["id"], owner["id"]);
            }
        }
    }
}

/// A footer that was composed for version 1 reaches up to where a date has its place in version 2, above the row of the footer. That row is free on such a slide.
#[test]
fn a_date_and_a_number_of_a_version_1_deck_are_clear_of_its_footers_in_the_next_design() {
    let fixture = fixture();
    let designs = fixture["presets"].as_array().unwrap();
    let with = |document: &Value, kind: &str| replaced(document, &execute_request(json!({"op":"set_design_field","deck":document["deck"],"field":{"master_id":"preset-master","kind":kind,"text":"","reference_date":"2026-12-26"}})).unwrap());
    let dressed = |document: &Value, preset: &Value| replaced(document, &execute_request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":preset["id"]})).unwrap());
    let frame = |element: &Value| ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap());
    // The row of one design begins 2 px above the end of these footers.
    let meet = |one: &Value, other: &Value| { let ([x, y, width, height], [left, top, across, down]) = (frame(one), frame(other)); x + 0.5 < left + across && left + 0.5 < x + width && y + 2.5 < top + down && top + 2.5 < y + height };
    let of_kind = |element: &Value, kind: &str| element["format"]["placeholder"]["kind"] == kind;
    // Of the templates too: their owner, their place, and the size, the color and the alignment of their words, which a file states for each paragraph and run.
    let fields = |document: &Value| {
        let deck = &document["deck"];
        let owners = [&deck["design"]["masters"], &deck["design"]["layouts"], &deck["slides"]].into_iter().flat_map(|owners| owners.as_array().unwrap());
        owners.flat_map(|owner| owner["elements"].as_array().unwrap().iter().filter(|element| ["date", "slide_number", "footer"].iter().any(|kind| of_kind(element, kind))).map(|element| {
            let paragraph = &element["format"]["paragraphs"][0];
            let [size, color, alignment] = [(&paragraph["runs"][0]["style"]["font_size"], &element["font_size"]), (&paragraph["runs"][0]["style"]["color"], &element["color"]), (&paragraph["alignment"], &element["format"]["alignment"])]
                .map(|(own, frame)| if own.is_null() { frame.clone() } else { own.clone() });
            ([&owner["id"], &element["id"]].map(|id| id.as_str().unwrap().to_owned()), format!("{:?} {} {color} {alignment}", frame(element).map(f64::round), size.as_f64().unwrap().round()))
        })).collect::<BTreeMap<_, _>>()
    };
    let differing = |one: &BTreeMap<[String; 2], String>, other: &BTreeMap<[String; 2], String>| one.keys().chain(other.keys()).filter(|key| one.get(*key) != other.get(*key)).map(|key| format!("{key:?}: {:?} {:?}", one.get(key), other.get(key))).collect::<BTreeSet<_>>();
    for (at, from) in designs.iter().enumerate() {
        let start = compose(&document(from), &fixture["specs"]["columns/3"]);
        let both = |document: &Value| with(&with(document, "slide_number"), "date");
        let added = both(&start);
        let [next, last] = [1, 2].map(|step| &designs[(at + step) % designs.len()]);
        for to in [from, next] {
            for (when, document) in [("before", dressed(&added, to)), ("before, in a file", dressed(&reopened(&added), to)), ("after", both(&dressed(&start, to)))] {
                let name = format!("{} -> {}, added {when}", from["id"], to["id"]);
                let deck = &document["deck"];
                for owner in deck["slides"].as_array().unwrap().iter().chain(deck["design"]["layouts"].as_array().unwrap()) {
                    // A picture that fills the page is the ground of the words. Beside it and on it they have a column of their own: beside it the number stands at the end of that, and on it at the start.
                    let texts: Vec<&Value> = owner["elements"].as_array().unwrap().iter().filter(|element| element["type"] == "text" && !(element["id"] == "preset-picture" && frame(element) == [0.0, 0.0, 1280.0, 720.0])).collect();
                    let column = texts.iter().find(|element| of_kind(element, "title")).filter(|_| ["-half", "-full"].iter().any(|place| owner["id"].as_str().unwrap().ends_with(place))).map(|title| { let [x, _, width, _] = frame(title); x + width });
                    for kind in ["date", "slide_number"] {
                        // Version 2 has a number, but not on its cover.
                        let Some(own) = texts.iter().copied().rfind(|element| of_kind(element, kind)) else { assert!(kind == "slide_number" && when == "after", "{name} {}: no {kind}", owner["id"]); continue; };
                        let under: Vec<&Value> = texts.iter().copied().filter(|other| !of_kind(other, kind) && meet(own, other)).map(|other| &other["id"]).collect();
                        assert!(under.is_empty(), "{name} {}: {kind} {:?} on {under:?}", owner["id"], frame(own));
                        let [x, _, width, _] = frame(own);
                        // The words beside a picture fill the row of the date, so that it stands wherever that row is free, also below the picture.
                        let placed = match column { Some(end) => kind == "date" || x > 640.0 || x + width <= end + 0.5, None => (x > 640.0) == (kind == "slide_number") };
                        assert!(placed, "{name} {}: {kind} {:?}", owner["id"], frame(own));
                    }
                }
                let other = differing(&fields(&reopened(&document)), &fields(&document));
                assert!(other.is_empty(), "{name}: in the file {other:#?}");
            }
        }
        // They go along with the deck, by way of another design and of files too. With a footer beside it the date has its place in the row.
        for added in [&added, &with(&added, "footer")] {
            let direct = fields(&dressed(added, last));
            for by_file in [false, true] {
                let kept = |document: &Value| if by_file { reopened(document) } else { document.clone() };
                let other = differing(&fields(&dressed(&kept(&dressed(&kept(added), next)), last)), &direct);
                assert!(other.is_empty(), "{} -> {} -> {}, by way of files {by_file}: {other:#?}", from["id"], next["id"], last["id"]);
            }
        }
    }
}

/// PowerPoint says of each run that it was checked. AISlide does not write that, and cannot write such a field anew.
#[test]
fn the_fields_of_a_version_1_deck_that_powerpoint_has_saved_take_the_next_design() {
    let fixture = fixture();
    let designs = fixture["presets"].as_array().unwrap();
    for (at, from) in designs.iter().enumerate() {
        let to = &designs[(at + 1) % designs.len()]["id"];
        let mut own = compose(&document(from), &fixture["specs"]["columns/3"]);
        for kind in ["slide_number", "date"] {
            own = replaced(&own, &execute_request(json!({"op":"set_design_field","deck":own["deck"],"field":{"master_id":"preset-master","kind":kind,"text":"","reference_date":"2026-12-26"}})).unwrap());
        }
        let mut package = Package::open(STANDARD.decode(execute_request(json!({"op":"export_presentation","document":own})).unwrap()["base64"].as_str().unwrap()).unwrap()).unwrap();
        let written: Vec<String> = package.parts().keys().filter(|name| name.starts_with("ppt/slide") && name.ends_with(".xml")).cloned().collect();
        for name in written {
            let xml = package.text(&name).unwrap().replace("<a:rPr ", "<a:rPr dirty=\"0\" ");
            package.replace_part(&name, xml.into_bytes()).unwrap();
        }
        let opened = execute_request(json!({"op":"open_presentation","id":"saved","base64":STANDARD.encode(package.save().unwrap())})).unwrap()["document"].clone();
        let answer = execute_request(json!({"op":"apply_design_preset","deck":opened["deck"],"preset_id":to,"include_warnings":true,"origin":opened["origin"]})).unwrap();
        let next = replaced(&opened, &answer["deck"]);
        let field = |document: &Value, kind: &str| document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == kind).unwrap().clone();
        let frame = |element: &Value| ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap().round());
        let direct = execute_request(json!({"op":"apply_design_preset","deck":own["deck"],"preset_id":to})).unwrap();
        let name = format!("{} -> {to}", from["id"]);
        for document in [&next, &reopened(&next)] {
            assert_eq!(frame(&field(document, "slide_number")), frame(&field(&json!({"deck":direct}), "slide_number")), "{name}");
            // The date would leave the place that its layout has for it. It stays where it was.
            assert_eq!(frame(&field(document, "date")), frame(&field(&own, "date")), "{name}");
        }
        assert_ne!(frame(&field(&next, "slide_number")), frame(&field(&own, "slide_number")), "{name}");
        let kept: Vec<&Value> = answer["warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "PRESET_TEXT_KEPT").map(|warning| &warning["element_id"]).collect();
        assert_eq!(kept, [&field(&next, "date")["id"]], "{name}");
    }
}

/// The numbers of tiles have no placeholder. They have room in version 2 also on the slides of a deck that comes to it from version 1.
#[test]
fn numbers_of_a_version_1_deck_have_room_in_the_next_design() {
    let metric = |value: &str, label: &str| json!({"kind":"metric","value":value,"label":label,"detail":""});
    let spec = json!({"title":"数字で見る","pattern":{"id":"columns/3"},"slots":{"column-1":metric("1,200万円", "節約した額"),"column-2":metric("94%", "見つかった割合"),"column-3":metric("45,900 時間", "減った時間")}});
    let fixture = fixture();
    let designs = fixture["presets"].as_array().unwrap();
    for from in designs {
        let start = compose(&document(from), &spec);
        for to in designs {
            let name = format!("{} -> {}", from["id"], to["id"]);
            let answer = execute_request(json!({"op":"apply_design_preset","deck":start["deck"],"preset_id":to["id"],"include_warnings":true})).unwrap();
            let next = replaced(&start, &answer["deck"]);
            let measured = execute_request(json!({"op":"measure_layout","deck":next["deck"]})).unwrap();
            let over: Vec<&Value> = measured["measurements"].as_array().unwrap().iter().filter(|entry| entry["overflow"] == true).collect();
            assert!(over.is_empty(), "{name}: {over:?}");
            assert!(answer["warnings"].as_array().unwrap().iter().all(|warning| warning["code"] == "PRESET_TEXT_REDUCED"), "{name}: {}", answer["warnings"]);
            reopened(&next);
        }
    }
}

#[test]
fn both_versions_are_recognized_after_the_file_was_opened_again() {
    let fixture = fixture();
    let spec = &fixture["specs"]["columns/3"];
    for preset in fixture["presets"].as_array().unwrap() {
        let id = preset["id"].as_str().unwrap();
        let first = reopened(&compose(&document(preset), spec));
        assert_eq!(tokens(&first["deck"])["template_version"], 1, "{id}");
        assert_eq!(tokens(&first["deck"])["source"], format!("preset:{id}"));
        let made = execute_request(json!({"op":"create_presentation","id":"current","title":"Current","setup":{"design_preset":id}})).unwrap();
        assert_eq!(tokens(&made["deck"])["template_version"], 2, "{id}");
        let second = reopened(&compose(&made, spec));
        assert_eq!(tokens(&second["deck"])["template_version"], 2, "{id}");
        assert_eq!(tokens(&second["deck"])["source"], format!("preset:{id}"));
        // The deck that came back from a file moves to another preset, and the file saved from it is recognized again.
        for (document, target) in [(&first, "pop"), (&second, "pop"), (&second, "trust"), (&second, "stylish"), (&second, "luxury")] {
            let applied = execute_request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":target})).unwrap();
            let again = reopened(&replaced(document, &applied));
            assert_eq!(tokens(&again["deck"])["source"], format!("preset:{target}"), "{id} -> {target}");
            assert_eq!(tokens(&again["deck"])["template_version"], 2, "{id} -> {target}");
        }
    }
}

/// A cover of version 1 and an arrow with words, whose frame the versions before read otherwise. Such a file takes every other preset like one without the
/// arrow, and its title looks the same in both.
#[test]
fn a_version_1_cover_beside_what_is_read_anew_takes_another_preset() {
    let arrow = json!({"type":"shape","id":"arrow","x":100,"y":600,"width":200,"height":60,"preset":"rightArrow","fill":"@accent1","stroke":"@accent1","stroke_width":1,"rotation":0,"text":"Go","font_size":16,"color":"@lt1","bold":false});
    let designs = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];
    for (index, preset) in fixture()["presets"].as_array().unwrap().iter().enumerate() {
        assert_eq!(preset["id"], designs[index]);
        let layout = preset["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["id"] == "preset-cover").unwrap();
        let mut texts: Vec<Value> = layout["elements"].as_array().unwrap().iter().filter(|element| !element["format"]["placeholder"].is_null()).cloned().collect();
        for (index, (text, words)) in texts.iter_mut().zip(["A title", "Words below"]).enumerate() { text["id"] = json!(format!("own-{index}")); text["text"] = json!(words); }
        assert_eq!(texts.len(), 2);
        let opened = |arrow: Option<&Value>| {
            let mut deck = document(preset)["deck"].clone();
            deck["slides"][0]["layout_id"] = json!("preset-cover");
            deck["slides"][0]["elements"] = texts.iter().chain(arrow).cloned().collect();
            reopened(&execute_request(json!({"op":"new_document","id":"cover","deck":deck})).unwrap())
        };
        let [plain, read] = [opened(None), opened(Some(&arrow))];
        assert_eq!((&plain["origin"]["reading"], &read["origin"]["reading"]), (&Value::Null, &json!(2)), "{}", preset["id"]);
        // Each design comes to two others, and two come to each.
        for target in [1, 4].map(|step| designs[(index + step) % designs.len()]) {
            let [plain, read] = [&plain, &read].map(|document| {
                let answer = execute_request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":target,"include_warnings":true,"origin":document["origin"]})).unwrap();
                reopened(&replaced(document, &answer["deck"]))
            });
            assert_eq!(tokens(&read["deck"])["source"], format!("preset:{target}"), "{} -> {target}", preset["id"]);
            for index in 0..2 { assert!(same(&read["deck"]["slides"][0]["elements"][index], &plain["deck"]["slides"][0]["elements"][index]), "{} -> {target}: {}\nwithout the arrow {}", preset["id"], read["deck"]["slides"][0]["elements"][index], plain["deck"]["slides"][0]["elements"][index]); }
        }
    }
}

#[test]
fn a_layout_leaves_out_the_shapes_of_its_master_on_screen_and_in_the_file() {
    // Dark text on a master that covers the page in black: only a layout that hides it leaves the text readable.
    let blank = execute_request(json!({"op":"create_presentation","id":"plain","title":"Plain","setup":{"design_preset":"none"}})).unwrap()["deck"].clone();
    let issues = |hidden: Value| -> Vec<String> {
        let mut deck = blank.clone();
        deck["design"]["masters"][0]["elements"] = json!([{"type":"rect","id":"cover","x":0,"y":0,"width":1280,"height":720,"fill":"000000"}]);
        deck["design"]["layouts"][0]["hide_master_graphics"] = hidden;
        deck["slides"][0]["elements"] = json!([{"type":"text","id":"words","x":64,"y":64,"width":400,"height":40,"text":"Words","font_size":20,"color":"@dk1","bold":false}]);
        let document = execute_request(json!({"op":"new_document","id":"plain","deck":deck})).unwrap();
        execute_request(json!({"op":"check_accessibility","document":document})).unwrap()["issues"].as_array().unwrap().iter().filter(|issue| issue["element_id"] == "words").map(|issue| issue["code"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!((issues(Value::Null), issues(json!(false)), issues(json!(true))), (vec!["text_contrast_low".to_owned()], vec!["text_contrast_low".to_owned()], Vec::new()));

    let hiding = |document: &Value| -> Vec<String> { document["deck"]["design"]["layouts"].as_array().unwrap().iter().filter(|layout| layout["hide_master_graphics"] == true).map(|layout| layout["id"].as_str().unwrap().to_owned()).collect() };
    let made = execute_request(json!({"op":"create_presentation","id":"flag","title":"Flag","setup":{"design_preset":"trust"}})).unwrap();
    let usual = ["cover", "section", "statement"].map(|kind| ["", "-half", "-full", "-band"].map(|place| format!("preset-{kind}{place}"))).concat();
    assert_eq!(hiding(&made), usual);
    let opened = reopened(&made);
    assert_eq!(hiding(&opened), hiding(&made), "a new file carries it");
    let mut deck = opened["deck"].clone();
    for layout in deck["design"]["layouts"].as_array_mut().unwrap() {
        if layout["id"] == "preset-blank" { layout["hide_master_graphics"] = json!(true); }
        if layout["id"] == "preset-cover" { layout["hide_master_graphics"] = json!(false); }
    }
    assert_eq!(hiding(&reopened(&replaced(&opened, &deck))), std::iter::once("preset-blank".to_owned()).chain(usual[1..].iter().cloned()).collect::<Vec<_>>(), "an opened file takes the change");
    // Also where all layouts show these shapes by now, whether somebody says so or takes the setting away.
    for shown in [Some(json!(false)), None] {
        let mut deck = opened["deck"].clone();
        for layout in deck["design"]["layouts"].as_array_mut().unwrap() {
            let layout = layout.as_object_mut().unwrap();
            match &shown { Some(shown) => { layout.insert("hide_master_graphics".into(), shown.clone()); } None => { layout.remove("hide_master_graphics"); } }
        }
        let edited = replaced(&opened, &deck);
        assert_eq!((hiding(&edited), hiding(&reopened(&edited))), (Vec::new(), Vec::new()), "{shown:?}");
        // An edit after that brings nothing back, and an undo brings back all of it.
        let title = |document: &Value| { let mut deck = document["deck"].clone(); deck["slides"][0]["title"] = json!("Another one"); replaced(document, &deck) };
        assert!(hiding(&reopened(&title(&edited))).is_empty(), "{shown:?}");
    }
}

/// A cover whose title somebody edited in PowerPoint: as AISlide made it, as it opens, and as it opens after it got another preset.
fn edited_cover(from: &str, to: &str) -> (Value, Value, Value) {
    const SLIDE: &str = "ppt/slides/slide1.xml";
    let spec = json!({"title":"検索の刷新計画","pattern":{"id":"structure/cover"},"slots":{"subtitle":{"kind":"text","paragraphs":[{"runs":[{"text":"進め方"}]}]},"meta":{"kind":"label","text":"企画グループ"}}});
    let made = compose(&execute_request(json!({"op":"create_presentation","id":"edited","title":"Edited","setup":{"design_preset":"minimal"}})).unwrap(), &spec);
    let exported = execute_request(json!({"op":"export_presentation","document":made})).unwrap();
    let mut package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text(SLIDE).unwrap().to_owned();
    assert!(xml.contains(from), "{from}");
    package.replace_part(SLIDE, xml.replacen(from, to, 1).into_bytes()).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"edited","base64":STANDARD.encode(package.save().unwrap())})).unwrap()["document"].clone();
    let deck = execute_request(json!({"op":"apply_design_preset","deck":opened["deck"],"preset_id":"pop"})).unwrap();
    let saved = reopened(&replaced(&opened, &deck));
    assert_eq!(tokens(&saved["deck"])["source"], "preset:pop");
    (made, opened, saved)
}

/// Whether each text of the first slide follows its layout.
fn follows(document: &Value) -> Vec<bool> { document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().map(|element| element["format"]["inherit_layout"] == true).collect() }

#[test]
fn a_text_with_more_than_the_model_knows_keeps_that_and_gets_the_look_of_the_next_preset() {
    // The model has no field for the space between letters.
    let (made, opened, saved) = edited_cover("<a:rPr lang=\"ja-JP\"", "<a:rPr lang=\"ja-JP\" spc=\"300\"");
    assert_eq!((follows(&reopened(&made)), follows(&opened), follows(&saved)), (vec![true; 3], vec![true; 3], vec![true; 3]));
    // The title has the look of the next preset like the page behind it.
    let title = &saved["deck"]["slides"][0]["elements"][0];
    let layout = saved["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["id"] == "preset-cover").unwrap();
    let template = layout["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "title").unwrap();
    for key in ["x", "y", "width", "height", "font_size", "color"] { assert_eq!(title[key], template[key], "{key}"); }
    let exported = execute_request(json!({"op":"export_presentation","document":saved})).unwrap();
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert!(package.text("ppt/slides/slide1.xml").unwrap().contains("spc=\"300\""));
}

/// The lines of this title have an exact height, which no scale makes smaller.
#[test]
fn a_title_that_powerpoint_shrinks_follows_the_next_preset_and_gets_no_smaller() {
    for (fit, scale) in [("<a:normAutofit fontScale=\"90000\"/>", json!(90_000)), ("<a:normAutofit/>", json!(100_000))] {
        let (_, opened, saved) = edited_cover("<a:noAutofit/>", fit);
        let title = |document: &Value| document["deck"]["slides"][0]["elements"][0].clone();
        assert_eq!(title(&opened)["format"]["autofit"]["font_scale"], scale);
        assert_eq!((follows(&opened), follows(&saved)), (vec![true, true, true], vec![true, true, true]), "{fit}");
        let (before, after) = (title(&opened)["font_size"].as_f64().unwrap(), title(&saved)["font_size"].as_f64().unwrap());
        assert!(after > before, "{fit}: {before} -> {after}");
        assert_eq!(title(&saved)["format"]["autofit"]["font_scale"], 100_000, "{fit}: the title fits its new frame in its whole size");
        // PowerPoint goes on shrinking it when it gets longer.
        let exported = execute_request(json!({"op":"export_presentation","document":saved})).unwrap();
        let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
        assert!(package.text("ppt/slides/slide1.xml").unwrap().contains("<a:normAutofit/>"), "{fit}");
    }
}

#[test]
fn stage_slides_follow_the_next_preset() {
    const PRESETS: [&str; 7] = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];
    let words = |text: &str| json!({"kind":"text","paragraphs":[{"runs":[{"text":text}]}]});
    let specs = [
        json!({"title":"検索の刷新計画","pattern":{"id":"structure/cover"},"slots":{"subtitle":words("進め方"),"meta":{"kind":"label","text":"企画グループ"}}}),
        json!({"title":"現状と課題","pattern":{"id":"structure/section"},"slots":{"number":{"kind":"label","text":"01"},"subtitle":words("時間がかかる理由")}}),
        json!({"title":"目指す状態","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":"三十秒で探せる"}}}),
        json!({"title":"まとめ","pattern":{"id":"structure/closing","count":2},"slots":{"message":{"kind":"statement","text":"承認をお願いします"},"action-1":{"kind":"cards","items":[{"label":"予算","detail":"今月決める"}]},"action-2":{"kind":"cards","items":[{"label":"体制","detail":"来月決める"}]}}}),
    ];
    // Placeholder and look of every text, and whether it follows its layout.
    let look = |document: &Value| -> Vec<(Value, Value, Value, bool)> { document["deck"]["slides"].as_array().unwrap().iter().flat_map(|slide| slide["elements"].as_array().unwrap()).filter(|element| !element["format"]["placeholder"].is_null()).map(|element| (element["format"]["placeholder"].clone(), element["color"].clone(), element["x"].clone(), element["format"]["inherit_layout"] == true)).collect() };
    // The number of a section and its title have a place that goes with the lines of the title.
    let astray = |document: &Value| -> Vec<Value> { document["deck"]["slides"].as_array().unwrap().iter().flat_map(|slide| {
        let index = |element: &Value| element["format"]["placeholder"]["index"].as_u64();
        let texts = slide["elements"].as_array().unwrap();
        let numbered = texts.iter().any(|element| index(element) == Some(14));
        texts.iter().filter(move |element| index(element).is_some_and(|index| (element["format"]["inherit_layout"] == true) == (numbered && [0, 14].contains(&index))))
    }).cloned().collect() };
    let findings = |document: &Value| -> Vec<Value> { execute_request(json!({"op":"preflight_presentation","document":document})).unwrap()["findings"].as_array().unwrap().iter().filter(|finding| finding["severity"] != "info" && !["FONT", "GLYPH"].iter().any(|part| finding["code"].as_str().unwrap().contains(part))).cloned().collect() };
    let made = |preset: &str| {
        let mut document = execute_request(json!({"op":"create_presentation","id":"stages","title":"Stages","setup":{"design_preset":preset}})).unwrap();
        for (index, spec) in specs.iter().enumerate() {
            let id = format!("stage-{index}");
            document = execute_request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"insert","id":id,"title":id}]})).unwrap()["document"].clone();
            document = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"compose_slide","slide_id":id,"id":"c","spec":spec}]})).unwrap()["document"].clone();
        }
        document
    };
    let expected: Vec<_> = PRESETS.map(made).into();
    for (from, start) in expected.iter().enumerate() {
        let opened = reopened(start);
        for to in [(from + 1) % PRESETS.len(), (from + 2) % PRESETS.len(), PRESETS.len() - 1] {
            for (document, way) in [(start, "in the session"), (&opened, "from a file")] {
                let deck = execute_request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":PRESETS[to]})).unwrap();
                let switched = replaced(document, &deck);
                assert_eq!(astray(&switched), Vec::<Value>::new(), "{} -> {} {way}", PRESETS[from], PRESETS[to]);
                assert_eq!(look(&switched), look(&expected[to]), "{} -> {} {way}", PRESETS[from], PRESETS[to]);
                if way == "from a file" { assert_eq!(look(&reopened(&switched)), look(&expected[to]), "{} -> {} after saving", PRESETS[from], PRESETS[to]); }
                else { assert_eq!(findings(&switched), Vec::<Value>::new(), "{} -> {}", PRESETS[from], PRESETS[to]); }
            }
        }
    }
}
