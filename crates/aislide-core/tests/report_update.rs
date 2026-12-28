//! What a changed report leaves alone, in a new presentation and in an opened file: the slides of the sections that say the same, with everything that somebody has done to them, and the
//! slides that somebody has added. What is replaced on the others is named.
use aislide_core::{execute_request, package::Package};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

const DESIGNS: [Option<&str>; 2] = [None, Some("trust")];

fn run(request: Value) -> Value { execute_request(request).unwrap_or_else(|error| panic!("{error}")) }

fn with(mut value: Value, more: Value) -> Value { value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); value }

fn page(title: &str) -> Value { json!({"title": title, "layout": "statement", "body": [format!("What there is to say about {title}.")]}) }

fn pages(titles: &[&str]) -> Value { titles.iter().map(|title| page(title)).collect() }

fn made(sections: Value, design: Option<&str>) -> Value {
    let report = json!({"title": "Synthetic plan", "subtitle": "Synthetic example", "period": "2026", "source": "Synthetic data", "sections": sections});
    let compiled = run(json!({"op": "compile", "report": report, "options": {"design_preset": design}}));
    run(json!({"op": "new_document", "id": "report", "deck": compiled["deck"], "report": compiled["report"], "parts": compiled.get("parts").cloned().unwrap_or(json!([]))}))
}

fn save(document: &Value) -> Value { run(json!({"op": "export_presentation", "document": document}))["base64"].clone() }

fn open(base64: &Value) -> Value { run(json!({"op": "open_presentation", "id": "opened", "base64": base64}))["document"].clone() }

/// The presentation of these sections in every design of `DESIGNS`, as it was made and as its file opens.
fn all(sections: &Value) -> Vec<(String, Value)> {
    DESIGNS.into_iter().flat_map(|design| {
        let new = made(sections.clone(), design);
        let opened = open(&save(&new));
        [(format!("{design:?}, new"), new), (format!("{design:?}, opened"), opened)]
    }).collect()
}

/// The answer to the report of a document after `change`, with `more` in the request.
fn answer(document: &Value, more: Value, change: impl FnOnce(&mut Value)) -> Result<Value, String> {
    let mut report = document["report"].clone();
    change(&mut report);
    let request = json!({"op": "update_report", "document": document, "expected_revision": document["revision"], "report": report});
    execute_request(with(request, more)).map_err(|error| error.to_string())
}

fn update(document: &Value, change: impl FnOnce(&mut Value)) -> Value { answer(document, json!({}), change).unwrap_or_else(|error| panic!("{error}")) }

fn transact(document: &Value, operations: Value) -> Value {
    run(json!({"op": "transaction", "document": document, "transaction": {"expected_revision": document["revision"], "expected_hash": document["hash"], "operations": operations}}))["document"].clone()
}

fn slides(document: &Value) -> &Vec<Value> { document["deck"]["slides"].as_array().unwrap() }

fn ids(document: &Value) -> Vec<&str> { slides(document).iter().map(|slide| slide["id"].as_str().unwrap()).collect() }

/// The place of a slide and of an element of it, by the words that this begins with.
fn place(document: &Value, slide: &str, words: &str) -> (usize, usize) {
    let at = ids(document).iter().position(|id| *id == slide).unwrap();
    let list = slides(document)[at]["elements"].as_array().unwrap();
    let begins = |element: &Value| element["text"].as_str().is_some_and(|text| text.split_whitespace().collect::<Vec<_>>().join(" ").starts_with(words));
    (at, list.iter().position(begins).unwrap_or_else(|| panic!("{words} is not on {slide}")))
}

/// The document after somebody has written another text on a slide.
fn written(document: &Value, slide: &str, words: &str, text: &str) -> Value {
    let (at, element) = place(document, slide, words);
    let id = &slides(document)[at]["elements"][element]["id"];
    run(json!({"op": "replace_text_content", "document": document, "expected_revision": document["revision"], "slide_id": slide, "id": id, "text": text}))["document"].clone()
}

/// The document with a text that somebody has drawn on a slide.
fn drawn(document: &Value, slide: &str, text: &str) -> Value {
    let at = ids(document).iter().position(|id| *id == slide).unwrap();
    let element = json!({"type": "text", "id": "by-hand", "x": 80.0, "y": 600.0, "width": 400.0, "height": 30.0, "text": text, "font_size": 16.0, "color": "202525", "bold": false});
    transact(document, json!([{"op": "add", "path": format!("/deck/slides/{at}/elements/-"), "value": element}]))
}

fn inserted(document: &Value, after: &str, id: &str) -> Value {
    run(json!({"op": "edit_slides", "document": document, "expected_revision": document["revision"], "operations": [{"op": "insert", "after": after, "id": id, "title": "By hand"}]}))["document"].clone()
}

fn codes(output: &Value) -> Vec<&str> { output["issues"].as_array().unwrap().iter().map(|issue| issue["code"].as_str().unwrap()).filter(|code| *code != "FONT_PARITY_UNVERIFIED").collect() }

/// The edits that an answer names: the slide, what it was, and how it began.
fn lost(output: &Value) -> Vec<[&str; 3]> { output["overwritten"].as_array().into_iter().flatten().map(|entry| ["slide_id", "what", "was"].map(|name| entry[name].as_str().unwrap())).collect() }

const NOTHING: [[&str; 3]; 0] = [];

fn is_page(slide: &Value, element: &Value) -> bool { element["id"] == "page" || element["id"] == json!(format!("{}-page", slide["id"].as_str().unwrap())) }

/// The numbers that the slides of the report show.
fn numbers(document: &Value) -> Vec<u32> {
    slides(document).iter().filter_map(|slide| slide["elements"].as_array().unwrap().iter().find(|element| is_page(slide, element))).map(|element| element["text"].as_str().unwrap().trim().parse().unwrap()).collect()
}

/// A slide without the number that it shows.
fn unnumbered(slide: &Value) -> Value {
    let mut other = slide.clone();
    other["elements"].as_array_mut().unwrap().retain(|element| !is_page(slide, element));
    other
}

/// The document as its file opens, which has all slides, the report and current parts.
fn saves(document: &Value) -> Value {
    let again = open(&save(document));
    assert_eq!((ids(&again), &again["report"]["sections"]), (ids(document), &document["report"]["sections"]));
    assert!(again["parts"].as_array().into_iter().flatten().all(|part| part["stale"] == false), "{}", again["parts"]);
    again
}

#[test]
fn a_slide_whose_section_says_the_same_stays_as_it_is() {
    for (what, start) in all(&pages(&["One", "Two", "Three", "Four"])) {
        let document = drawn(&written(&start, "s2", "What there is", "Somebody says it otherwise."), "s3", "Ask the teams");
        let output = update(&document, |report| report["sections"][3]["title"] = json!("The last one"));
        let after = &output["document"];
        assert_eq!((&slides(after)[..3], &output["slides"]), (&slides(&document)[..3], &json!({"kept": ["s1", "s2", "s3"], "remade": ["s4"], "added": [], "removed": [], "own": []})), "{what}");
        assert!(lost(&output) == NOTHING && codes(&output).is_empty(), "{what}: {}", output["issues"]);
        let again = saves(after);
        assert_eq!(update(&again, |_| {})["document"]["hash"], again["hash"], "{what}");

        // Another title for the second one replaces the words on it alone, and says so.
        let output = update(&document, |report| report["sections"][1]["title"] = json!("The second one"));
        assert_eq!((lost(&output), codes(&output)), (vec![["s2", "text", "Somebody says it otherwise."]], vec!["SLIDE_EDITS_REPLACED"]), "{what}");
        let issue = output["issues"].to_string();
        assert!(issue.contains("slide 2 \\\"Two\\\" (text \\\"Somebody says it otherwise.\\\"). Undo brings it back"), "{what}: {issue}");
        assert_eq!(slides(&output["document"])[2], slides(&document)[2], "{what}");
        saves(&output["document"]);

        // An undo and a redo lead to the same contents.
        let undo = |document: &Value, receipt: &Value| run(json!({"op": "undo_transaction", "document": document, "expected_revision": document["revision"], "receipt": receipt}));
        let undone = undo(&output["document"], &output["receipt"]);
        assert_eq!(undone["document"]["hash"], document["hash"], "{what}");
        assert_eq!(undo(&undone["document"], &undone["receipt"])["document"]["hash"], output["document"]["hash"], "{what}");
    }
}

#[test]
fn what_is_added_and_what_is_taken_off_a_changed_slide_is_named() {
    for (what, start) in all(&pages(&["One", "Two"])) {
        let (at, element) = place(&start, "s2", "What there is");
        let fewer = transact(&start, json!([{"op": "remove", "path": format!("/deck/slides/{at}/elements/{element}")}]));
        let output = update(&drawn(&fewer, "s2", "Ask the teams"), |report| report["sections"][1]["title"] = json!("The second one"));
        assert_eq!(lost(&output), [["s2", "added", "Ask the teams"], ["s2", "removed", "What there is to say about Two."]], "{what}");

        // What the changed report says as well is not lost, and neither is what it does not say any more.
        let corrected = written(&start, "s2", "What there is", "Somebody says it otherwise.");
        let output = update(&corrected, |report| report["sections"][1] = json!({"id": "s2", "title": "The second one", "layout": "statement", "body": ["Somebody says it otherwise."]}));
        assert!(lost(&output) == NOTHING && codes(&output).is_empty(), "{what}: {}", output["issues"]);
        let output = update(&fewer, |report| report["sections"][1]["body"] = json!(["Another sentence."]));
        assert_eq!(lost(&output), NOTHING, "{what}");
    }
}

/// An edit is not kept because its words are a part of others, or because something else on the slide says the same.
#[test]
fn words_that_stand_elsewhere_too_are_named() {
    let metrics = |[osaka, kobe]: [&str; 2]| json!({"title": "Sales", "layout": "metrics", "metrics": [{"label": "Osaka", "value": osaka}, {"label": "Kobe", "value": kobe}]});
    let retitled = |document: &Value, at: usize| update(document, |report| report["sections"][at]["title"] = json!("Another title"));
    for (what, start) in all(&json!([page("One"), metrics(["1280", "35"])])) {
        assert_eq!(lost(&retitled(&written(&start, "s2", "1280", "128"), 1)), [["s2", "text", "128"]], "{what}");
        assert_eq!(lost(&retitled(&written(&start, "s2", "1280", "35"), 1)), [["s2", "text", "35"]], "{what}");
        assert_eq!(lost(&retitled(&drawn(&start, "s1", "to say about One."), 0)), [["s1", "added", "to say about One."]], "{what}");
    }
    for (what, start) in all(&pages(&["Costs and risks"])) {
        let output = update(&written(&start, "s1", "Costs and risks", "Costs"), |report| report["sections"][0]["body"] = json!(["Another sentence."]));
        assert_eq!(lost(&output), [["s1", "text", "Costs"]], "{what}");
    }
}

/// The list of the edits has an end, but the sentence about them has every slide.
#[test]
fn many_edits_are_counted_though_not_all_are_listed() {
    let start = drawn(&made(pages(&["One", "Two"]), Some("trust")), "s2", "Ask the teams");
    let boxes = (1..=51).map(|number| json!({"op": "add", "path": "/deck/slides/0/elements/-", "value": {"type": "text", "id": format!("note-{number}"), "x": 80.0, "y": 600.0, "width": 400.0, "height": 30.0,
        "text": format!("Note {number}."), "font_size": 16.0, "color": "202525", "bold": false}}));
    let output = update(&transact(&start, boxes.collect()), |report| for at in [0, 1] { report["sections"][at]["title"] = json!(format!("Another title {at}")); });
    let issue = output["issues"].to_string();
    assert!(lost(&output).len() == 50 && issue.contains("and 48 more)") && issue.contains("slide 2 \\\"Two\\\" (added \\\"Ask the teams\\\")"), "{issue}");
}

/// A date that was brought up to date is no edit of the slide.
#[test]
fn a_field_with_another_value_is_no_edit() {
    let start = made(pages(&["One"]), Some("trust"));
    let deck = run(json!({"op": "set_design_field", "deck": start["deck"], "field": {"master_id": "preset-master", "kind": "date", "reference_date": "2026-12-26", "text": ""}}));
    let dated = transact(&start, json!([{"op": "replace", "path": "/deck", "value": deck}]));
    let later = run(json!({"op": "refresh_fields", "document": dated, "expected_revision": dated["revision"], "reference_date": "2027-01-15"}))["document"].clone();
    assert_ne!(later["hash"], dated["hash"]);
    let output = update(&later, |report| report["sections"][0]["title"] = json!("The first one"));
    assert!(lost(&output) == NOTHING && codes(&output).is_empty(), "{}", output["issues"]);
}

#[test]
fn only_the_numbers_of_the_slides_behind_a_new_one_change() {
    for (what, document) in all(&pages(&["One", "Two", "Three", "Four"])) {
        let output = update(&document, |report| report["sections"].as_array_mut().unwrap().insert(1, page("Between")));
        let after = &output["document"];
        assert_eq!((&output["slides"]["kept"], &output["slides"]["added"], ids(after)), (&json!(["s1", "s2", "s3", "s4"]), &json!(["s5"]), vec!["s1", "s5", "s2", "s3", "s4"]), "{what}");
        assert_eq!(numbers(after), [1, 2, 3, 4, 5], "{what}");
        for (was, now) in [(0, 0), (1, 2), (2, 3), (3, 4)] { assert_eq!(unnumbered(&slides(after)[now]), unnumbered(&slides(&document)[was]), "{what}: {was}"); }
        saves(after);
    }
}

/// The number is an ordinary text without a design. A slide that comes to another place has the number of that, whatever it said before.
#[test]
fn fixed_numbers_stay_right_among_slides_that_somebody_has_added() {
    let in_front = |document: &Value, id: &str| {
        let more = inserted(document, "s1", id);
        run(json!({"op": "edit_slides", "document": more, "expected_revision": more["revision"], "operations": [{"op": "move", "slide_id": id, "index": 0}]}))["document"].clone()
    };
    let one = in_front(&made(pages(&["One", "Two", "Three"]), None), "own");
    let output = update(&one, |report| report["sections"][2]["title"] = json!("The third one"));
    assert_eq!(numbers(&output["document"]), [1, 2, 4], "only the slide that was made anew has another number");
    let two = in_front(&output["document"], "front");
    let output = update(&two, |report| report["sections"].as_array_mut().unwrap().insert(1, page("Between")));
    let after = &output["document"];
    assert_eq!((ids(after), numbers(after)), (vec!["front", "own", "s1", output["slides"]["added"][0].as_str().unwrap(), "s2", "s3"], vec![1, 4, 5, 6]));
}

/// What a slide shows of the rest of the report belongs to what it says: the title of the report at its foot, the number of a chapter and the list of the chapters.
#[test]
fn a_slide_that_shows_something_from_elsewhere_changes_with_that() {
    for (what, document) in all(&json!([{"title": "Synthetic plan", "layout": "cover"}, page("One")])) {
        let output = update(&document, |report| report["title"] = json!("Synthetic plan, second edition"));
        assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], &output["document"]["deck"]["title"]), (&json!(["s1"]), &json!(["s2"]), &json!("Synthetic plan, second edition")), "{what}");
    }
    let chapter = |title: &str| json!({"title": title, "layout": "section"});
    let start = made(json!([{"title": "Contents", "layout": "agenda"}, chapter("Start"), page("One"), chapter("End")]), Some("trust"));
    for document in [open(&save(&start)), start] {
        let output = update(&document, |report| report["sections"].as_array_mut().unwrap().insert(1, chapter("Before")));
        assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], &output["slides"]["added"]), (&json!(["s3"]), &json!(["s1", "s2", "s4"]), &json!(["s5"])));
        assert_eq!(output["document"]["parts"][0]["spec"]["data"]["items"].as_array().unwrap().len(), 3);
        saves(&output["document"]);
    }
}

#[test]
fn notes_that_somebody_has_written_stay_unless_their_section_says_something_else() {
    for (what, start) in all(&pages(&["One", "Two", "Three"])) {
        let document = transact(&start, json!([{"op": "replace", "path": "/deck/slides/1/notes", "value": "Speak slowly here."}]));
        let notes = |document: &Value, slide: usize| slides(document)[slide]["notes"].as_str().unwrap().to_owned();
        let output = update(&document, |report| report["source"] = json!("Another survey"));
        let after = &output["document"];
        assert_eq!((&output["slides"]["kept"], notes(after, 1)), (&json!(["s1", "s2", "s3"]), "Speak slowly here.".to_owned()), "{what}");
        assert!([0, 2].iter().all(|slide| notes(after, *slide).ends_with("Source: Another survey")), "{what}: {}", notes(after, 0));
        assert!(lost(&output) == NOTHING && codes(&output) == ["SLIDE_NOTES_KEPT"], "{what}: {}", output["issues"]);
        assert!(output["issues"].to_string().contains("slide 2 \\\"Two\\\""), "{what}: {}", output["issues"]);
        assert_eq!(notes(&saves(after), 1), "Speak slowly here.", "{what}");

        // Other notes in the report are a later word, also on a slide that stays. With another title alone the slide keeps those that it has.
        let output = update(&document, |report| report["sections"][1]["notes"] = json!("Say it quickly."));
        assert_eq!((&output["slides"]["remade"], lost(&output)), (&json!([]), vec![["s2", "notes", "Speak slowly here."]]), "{what}");
        assert!(notes(&output["document"], 1).starts_with("Say it quickly."), "{what}");
        saves(&output["document"]);
        let output = update(&document, |report| report["sections"][1]["title"] = json!("The second one"));
        assert_eq!((notes(&output["document"], 1), lost(&output)), ("Speak slowly here.".to_owned(), NOTHING.to_vec()), "{what}");
    }
}

/// PowerPoint divides a line of the notes where the writing system changes. The changed report writes the line anew.
#[test]
fn notes_with_several_runs_in_a_line_can_be_written_anew() {
    let mut package = unpacked(&save(&made(pages(&["One", "Two"]), Some("trust"))));
    let notes = package.parts().iter().filter(|(path, _)| path.starts_with("ppt/notesSlides/notesSlide")).map(|(path, xml)| (path.clone(), String::from_utf8(xml.clone()).unwrap()));
    let (path, xml) = notes.into_iter().find(|(_, xml)| xml.contains("about Two.")).unwrap();
    let (whole, parts) = ("What there is to say about Two.</a:t></a:r>", "What there is </a:t></a:r><a:r><a:rPr lang=\"en-US\"/><a:t>to say about Two.</a:t></a:r>");
    assert!(xml.contains(whole), "{xml}");
    package.replace_part(&path, xml.replace(whole, parts).into_bytes()).unwrap();
    let document = open(&packed(&package));
    let output = update(&document, |report| report["sections"][1]["notes"] = json!("Say it quickly."));
    assert_eq!(lost(&output), NOTHING);
    assert!(slides(&saves(&output["document"]))[1]["notes"].as_str().unwrap().starts_with("Say it quickly."));
}

#[test]
fn a_slide_that_somebody_has_added_goes_with_the_one_that_it_stands_behind() {
    for (what, start) in all(&pages(&["One", "Two", "Three"])) {
        let document = inserted(&start, "s2", "own");
        let own = |document: &Value| slides(document).iter().find(|slide| slide["id"] == "own").cloned().unwrap();
        let moved = update(&document, |report| report["sections"].as_array_mut().unwrap().swap(1, 2))["document"].clone();
        assert_eq!((ids(&moved), own(&moved)), (vec!["s1", "s3", "s2", "own"], own(&document)), "{what}");
        let output = answer(&moved, json!({"remove": ["s2"]}), |report| { report["sections"].as_array_mut().unwrap().pop(); }).unwrap();
        assert_eq!((ids(&output["document"]), &output["slides"]["own"], &output["slides"]["removed"]), (vec!["s1", "s3", "own"], &json!(["own"]), &json!(["s2"])), "{what}");
        // Without any of those before it, it stands in front.
        let output = answer(&document, json!({"remove": ["s1", "s2"]}), |report| { report["sections"].as_array_mut().unwrap().drain(..2); }).unwrap();
        assert_eq!(ids(&output["document"]), ["own", "s3"], "{what}");
        let again = saves(&output["document"]);
        assert_eq!(update(&again, |report| report["sections"][0]["title"] = json!("The third one"))["slides"]["remade"], json!(["s3"]), "{what}");
    }
}

#[test]
fn another_design_makes_all_slides_of_the_report_anew_and_dresses_the_others() {
    for (what, start) in all(&pages(&["One", "Two"])) {
        let noted = drawn(&inserted(&start, "s1", "own"), "own", "Ask the teams");
        let comment = json!({"id": "one", "author": "Reviewer", "initials": "R", "timestamp": "2026-12-01T09:00:00Z", "text": "Please check", "x": 10, "y": 10});
        let noted = run(json!({"op": "add_comment", "document": noted, "expected_revision": noted["revision"], "slide_id": "own", "comment": comment}))["document"].clone();
        let output = answer(&noted, json!({"design_preset": "public", "successors": true}), |_| {}).unwrap_or_else(|error| panic!("{what}: {error}"));
        let after = &output["document"];
        assert_eq!((ids(after), &output["slides"]["remade"], &output["slides"]["own"]), (vec!["s1", "own", "s2"], &json!(["s1", "s2"]), &json!(["own"])), "{what}");
        let layouts: Vec<&Value> = after["deck"]["design"]["layouts"].as_array().unwrap().iter().map(|layout| &layout["id"]).collect();
        assert!(slides(after).iter().all(|slide| layouts.contains(&&slide["layout_id"])), "{what}: {layouts:?}");
        assert_eq!((&slides(after)[1]["review"]["comments"][0]["id"], &output["successors"]["own"]["elements"]["by-hand"]), (&json!("one"), &json!("by-hand")), "{what}");
        // The name of the design that the deck has by now is no other one.
        let same = answer(after, json!({"design_preset": "public"}), |_| {}).unwrap();
        assert_eq!(same["document"]["hash"], after["hash"], "{what}");
        saves(after);
    }
}

/// A title that has no room in a layout that somebody has changed gives the slides that are made anew the plain arrangement. The others stay.
#[test]
fn a_text_without_room_makes_no_other_slide_anew() {
    let two = json!({"title": "Two", "layout": "columns", "items": [{"label": "Rent", "detail": "One short sentence."}, {"label": "Power", "detail": "One short sentence."}]});
    let start = made(json!([page("One"), two]), Some("trust"));
    let mut design = start["deck"]["design"].clone();
    let layout = design["layouts"].as_array_mut().unwrap().iter_mut().find(|layout| layout["id"] == "preset-title-only").unwrap();
    layout["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["format"]["placeholder"]["kind"] == "title").unwrap()["font_size"] = json!(60.0);
    let deck = run(json!({"op": "update_design", "deck": start["deck"], "design": design}));
    let document = written(&transact(&start, json!([{"op": "replace", "path": "/deck", "value": deck}])), "s1", "What there is", "Somebody says it otherwise.");
    let output = update(&document, |report| report["sections"][1]["title"] = json!("Three measures that all warehouses start by next April to halve late deliveries, and what they cost"));
    assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], codes(&output)), (&json!(["s1"]), &json!(["s2"]), vec!["DESIGN_ARRANGEMENT_PLAIN"]));
    assert_eq!(slides(&output["document"])[0], slides(&document)[0]);
    let output = update(&output["document"], |report| report["sections"][1]["title"] = json!("Two again"));
    assert!(output["slides"]["kept"] == json!(["s1"]) && codes(&output).is_empty(), "{}", output["issues"]);
}

/// The slides of a deck that was made without a design keep their places when somebody puts one on them. Only those of changed sections come to its arrangement.
#[test]
fn a_design_that_somebody_has_applied_makes_no_other_slide_anew() {
    let start = made(pages(&["One", "Two", "Three"]), None);
    let deck = run(json!({"op": "apply_design_preset", "deck": start["deck"], "preset_id": "trust", "parts": [], "include_warnings": true}))["deck"].clone();
    let dressed = transact(&start, json!([{"op": "replace", "path": "/deck", "value": deck}]));
    for document in [open(&save(&dressed)), dressed] {
        let document = written(&document, "s1", "What there is", "Somebody says it otherwise.");
        let output = update(&document, |report| report["sections"][1]["title"] = json!("The second one"));
        let after = &output["document"];
        assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], lost(&output)), (&json!(["s1", "s3"]), &json!(["s2"]), NOTHING.to_vec()));
        assert_eq!([&slides(after)[0], &slides(after)[2]], [&slides(&document)[0], &slides(&document)[2]]);
        for after in [saves(after), after.clone()] {
            // Nothing on the third slide was written by hand, whatever the arrangement of the second one is.
            let output = update(&after, |report| report["sections"][2]["title"] = json!("The third one"));
            assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], lost(&output)), (&json!(["s1", "s2"]), &json!(["s3"]), NOTHING.to_vec()));
            // The slides at their former places show the period, and say something else with another one.
            let output = update(&after, |report| report["period"] = json!("2027"));
            assert!(["s1", "s3"].iter().all(|id| output["slides"]["remade"].as_array().unwrap().contains(&json!(id))), "{}", output["slides"]);
        }
    }
}

/// A section that needs a design gives its own slide the plain arrangement. The others stay at the places of a report without a design, also when that section is gone again.
#[test]
fn a_section_that_needs_a_design_makes_no_other_slide_anew() {
    let start = made(pages(&["One", "Two", "Three"]), None);
    let deck = run(json!({"op": "set_design_field", "deck": start["deck"], "field": {"master_id": "master-1", "kind": "date", "reference_date": "2026-12-26", "text": ""}}));
    let dated = transact(&start, json!([{"op": "replace", "path": "/deck", "value": deck}]));
    for (what, document) in [("opened", open(&save(&start))), ("with a date", dated)] {
        let document = written(&document, "s2", "What there is", "Somebody says it otherwise.");
        let cards = json!({"id": "s1", "title": "One", "layout": "columns", "items": [{"label": "Rent", "detail": "It goes up."}, {"label": "Power", "detail": "It stays."}]});
        let output = update(&document, |report| report["sections"][0] = cards);
        let after = &output["document"];
        assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], lost(&output), codes(&output)), (&json!(["s2", "s3"]), &json!(["s1"]), NOTHING.to_vec(), vec!["DESIGN_ARRANGEMENT_PLAIN"]), "{what}");
        assert_eq!(slides(after)[1..], slides(&document)[1..], "{what}");
        for after in [saves(after), after.clone()] {
            let output = update(&after, |report| report["sections"][2]["title"] = json!("The third one"));
            assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], lost(&output)), (&json!(["s1", "s2"]), &json!(["s3"]), NOTHING.to_vec()), "{what}");
            let gone: Vec<&Value> = after["report"]["sections"][0]["items"].as_array().unwrap().iter().map(|item| &item["id"]).collect();
            let output = answer(&after, json!({"remove": gone}), |report| report["sections"][0] = with(page("One"), json!({"id": "s1"}))).unwrap_or_else(|error| panic!("{what}: {error}"));
            assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], lost(&output)), (&json!(["s2", "s3"]), &json!(["s1"]), NOTHING.to_vec()), "{what}");
            saves(&output["document"]);
        }
    }
}

fn picture(width: u32) -> Value {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(width, 180, image::Rgb([64, 112, 160]))).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    json!({"base64": STANDARD.encode(bytes.into_inner()), "mime_type": "image/png", "alt": "A page"})
}

/// A picture that is nowhere any more tells nothing about the other slides.
#[test]
fn a_lost_picture_makes_only_its_own_slide_anew() {
    let start = made(json!([{"title": "The page", "layout": "image", "image": picture(320)}, page("Two")]), Some("trust"));
    let mut deck = start["deck"].clone();
    let element = deck["slides"][0]["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["type"] == "picture").unwrap();
    element["base64"] = picture(300)["base64"].clone();
    // The report has only the name of the picture that stood there.
    let replaced = run(json!({"op": "new_document", "id": "replaced", "deck": deck, "report": start["report"]}));
    for document in [open(&save(&replaced)), replaced] {
        let document = written(&document, "s2", "What there is", "Somebody says it otherwise.");
        let error = answer(&document, json!({}), |_| {}).unwrap_err();
        assert!(error.contains("report.sections[0].image.base64 names a picture that neither"), "{error}");
        let output = update(&document, |report| report["sections"][0]["image"] = picture(280));
        assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"], codes(&output)), (&json!(["s2"]), &json!(["s1"]), vec!["SLIDE_EDITS_UNKNOWN"]));
        assert!(slides(&output["document"])[1] == slides(&document)[1] && output["issues"].to_string().contains("slide 1 \\\"The page\\\""), "{}", output["issues"]);
    }
}

/// The links to the cells of a file belong to their slide, and one that stays keeps them as they are.
#[test]
fn a_link_on_a_slide_that_stays_is_the_same() {
    let source = run(json!({"op": "ingest", "input": {"name": "cities.csv", "format": "csv", "base64": STANDARD.encode("City,Sales\nOsaka,8\n")}}));
    let table = &source["tables"][0];
    let sections = json!([{"title": "Sales", "layout": "metrics", "metrics": [{"label": "Osaka", "value": "8"}, {"label": "Kobe", "value": "9"}]}, page("Two")]);
    for design in DESIGNS {
        let start = made(sections.clone(), design);
        let binding = json!({"slide_id": "s1", "element_id": "s1-i2.value", "field": "/text", "source_id": source["id"], "source_sha256": source["sha256"], "locator": table["locators"][0][1], "value": "8",
            "raw_value": table["rows"][0][1], "transform": "display_scalar"});
        let document = run(json!({"op": "new_document", "id": "linked", "deck": start["deck"], "sources": [source], "bindings": [binding], "report": start["report"]}));
        for document in [open(&save(&document)), document] {
            let output = update(&document, |report| report["sections"][1]["title"] = json!("The second one"));
            assert!(output["document"]["bindings"] == document["bindings"] && codes(&output).is_empty(), "{design:?}: {}", output["issues"]);
            saves(&output["document"]);
        }
    }
}

/// What stands at one place can be a text, a table, a diagram or a chart, one after the other, also in a file.
#[test]
fn a_section_can_show_something_of_another_kind_in_an_opened_file() {
    let of = |more: Value| with(json!({"id": "s1", "title": "Costs"}), more);
    let sections = [
        of(json!({"layout": "table", "rows": [["City", "Costs"], ["Osaka", "8"]]})),
        of(json!({"layout": "diagram", "part": {"preset": "list/agenda", "data": {"kind": "agenda", "items": [{"label": "Rent"}, {"label": "Power"}]}}})),
        of(json!({"layout": "chart", "chart": {"kind": "column", "categories": ["Osaka", "Kobe"], "series": [{"name": "Costs", "values": [8, 9]}]}})),
        of(json!({"layout": "columns", "items": [{"label": "Rent", "detail": "It goes up."}, {"label": "Power", "detail": "It stays."}]})),
        of(json!({"layout": "statement", "body": ["Everything costs more."]})),
    ];
    let kinds = |document: &Value| slides(document)[0]["elements"].as_array().unwrap().iter().map(|element| [element["id"].clone(), element["type"].clone()]).collect::<Vec<_>>();
    let mut document = open(&save(&made(json!([{"title": "Costs", "layout": "statement", "body": ["Rent goes up."]}, page("Two")]), Some("trust"))));
    for section in sections {
        let was = &document["report"]["sections"][0];
        let gone: Vec<Value> = [&was["items"], &was["part"]["data"]["items"]].into_iter().filter_map(Value::as_array).flatten().map(|item| item["id"].clone()).collect();
        let output = answer(&document, json!({"remove": gone}), |report| report["sections"][0] = section.clone()).unwrap_or_else(|error| panic!("{section}: {error}"));
        assert_eq!((&output["slides"]["remade"], lost(&output)), (&json!(["s1"]), NOTHING.to_vec()), "{section}");
        assert!(output["document"]["parts"].as_array().into_iter().flatten().all(|part| part["stale"] == false), "{section}");
        let again = saves(&output["document"]);
        assert_eq!((kinds(&again), &slides(&again)[1]["title"]), (kinds(&output["document"]), &json!("Two")), "{section}");
        document = again;
    }
}

/// An element that somebody gives another kind is another shape under the same ID, by itself and in a group. What is set on it stays.
#[test]
fn an_element_of_a_file_can_become_another_kind_of_shape() {
    let two = drawn(&made(pages(&["One"]), Some("trust")), "s1", "Ask the teams");
    let beside = with(slides(&two)[0]["elements"].as_array().unwrap().last().unwrap().clone(), json!({"id": "beside", "x": 520.0, "text": "And the board"}));
    let both = transact(&two, json!([{"op": "add", "path": "/deck/slides/0/elements/-", "value": beside}]));
    let metadata = json!({"description": "What to do next"});
    let start = open(&save(&run(json!({"op": "set_accessibility", "document": both, "expected_revision": both["revision"], "slide_id": "s1", "element_id": "by-hand", "metadata": metadata}))["document"]));
    let shape = |x: f64, y: f64, height: f64| json!({"type": "shape", "id": "by-hand", "x": x, "y": y, "width": 300.0, "height": height, "preset": "rect", "fill": "EAF3EF", "stroke": "202525", "stroke_width": 1.0, "text": "Ask them all",
        "font_size": 16.0, "color": "202525", "bold": false});
    let is_turned = |document: &Value, path: &str| {
        let element = document.pointer(path).unwrap();
        assert_eq!((&element["type"], &element["text"]), (&json!("shape"), &json!("Ask them all")), "{element}");
        assert_eq!(slides(document)[0]["review"]["accessibility"]["by-hand"], metadata);
    };
    let (at, element) = place(&start, "s1", "Ask the teams");
    let path = format!("/deck/slides/{at}/elements/{element}");
    let alone = transact(&start, json!([{"op": "replace", "path": path, "value": shape(80.0, 580.0, 60.0)}]));
    is_turned(&open(&save(&alone)), &path);

    let answer = run(json!({"op": "edit_selection", "document": start, "expected_revision": 0, "slide_id": "s1", "operation": {"op": "group", "ids": ["by-hand", "beside"], "group_id": "both"}}));
    let grouped = answer.pointer("/transaction/document").unwrap_or(&answer["document"]).clone();
    let group = slides(&grouped)[0]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "both").unwrap();
    let child = slides(&grouped)[0]["elements"][group]["children"].as_array().unwrap().iter().position(|element| element["id"] == "by-hand").unwrap();
    let path = format!("/deck/slides/0/elements/{group}/children/{child}");
    // A child has to lie inside its group.
    let [x, y, height] = ["x", "y", "height"].map(|side| grouped.pointer(&path).unwrap()[side].as_f64().unwrap());
    let turned = transact(&grouped, json!([{"op": "replace", "path": path, "value": shape(x, y, height)}]));
    is_turned(&open(&save(&turned)), &path);
}

fn unpacked(base64: &Value) -> Package { Package::open(STANDARD.decode(base64.as_str().unwrap()).unwrap()).unwrap() }

fn packed(package: &Package) -> Value { json!(STANDARD.encode(package.save().unwrap())) }

const SECOND: &str = "ppt/slides/slide2.xml";

/// The file with a transition on its second slide and an animation of the element with this ID there.
fn animated(base64: &Value, id: &str) -> Value {
    let mut package = unpacked(base64);
    let xml = package.text(SECOND).unwrap().to_owned();
    let numeric = {
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        let own = parsed.descendants().find(|node| node.tag_name().name() == "cNvPr" && node.attribute("name") == Some(id)).unwrap_or_else(|| panic!("{id} is not in {xml}"));
        own.attribute("id").unwrap().to_owned()
    };
    let steps = "<p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"/></p:par></p:tnLst>";
    let timing = format!("<p:transition><p:fade/></p:transition><p:timing>{steps}<p:bldLst><p:bldP spid=\"{numeric}\" grpId=\"0\"/></p:bldLst></p:timing></p:sld>");
    package.replace_part(SECOND, xml.replace("</p:sld>", &timing).into_bytes()).unwrap();
    packed(&package)
}

#[test]
fn a_slide_of_a_file_keeps_its_transition_and_its_animations_when_it_is_made_anew() {
    let saved = save(&made(pages(&["One", "Two"]), Some("trust")));
    let document = open(&animated(&saved, "s2-title"));
    let output = update(&document, |report| report["sections"][1]["title"] = json!("The second one"));
    let package = unpacked(&save(&output["document"]));
    let xml = package.text(SECOND).unwrap();
    assert!(xml.contains("<p:fade/>") && xml.contains("<p:bldP ") && xml.contains("The second one"), "{xml}");

    // The statement gives way to a table, and its animation would have nothing to move.
    let document = open(&animated(&saved, "s2-statement"));
    let table = |more: Value| with(json!({"title": "Two", "layout": "table", "rows": [["City", "Costs"], ["Osaka", "8"]]}), more);
    let error = answer(&document, json!({}), |report| report["sections"][1] = table(json!({"id": "s2"}))).unwrap_err();
    assert!(error.contains("REPORT_SLIDES_HELD") && error.contains("slide_id s2: native removal") && error.contains("Slides made anew: s2."), "{error}");
    let output = answer(&document, json!({"remove": ["s2"]}), |report| report["sections"][1] = table(json!({}))).unwrap();
    assert_eq!(ids(&saves(&output["document"])), ["s1", "s3"]);

    // A chart gives way to a table of the same name, which has none of the series that an animation can move.
    let chart = json!({"title": "Two", "layout": "chart", "chart": {"kind": "column", "categories": ["Osaka", "Kobe"], "series": [{"name": "Costs", "values": [8, 9]}]}});
    let document = open(&animated(&save(&made(json!([page("One"), chart]), Some("trust"))), "s2-primary"));
    let error = answer(&document, json!({}), |report| report["sections"][1] = table(json!({"id": "s2"}))).unwrap_err();
    assert!(error.contains("REPORT_SLIDES_HELD") && error.contains("slide_id s2: native removal"), "{error}");
}

/// An object of another kind has other parts than the one that an animation moves, whatever the presentation was made with.
#[test]
fn an_animated_chart_does_not_become_a_table() {
    let chart = json!({"type": "chart", "id": "by-hand", "x": 80.0, "y": 300.0, "width": 400.0, "height": 240.0, "kind": "column", "categories": ["Osaka", "Kobe"], "series": [{"name": "Costs", "values": [8.0, 9.0], "color": "117C71"}]});
    let table = json!({"type": "table", "id": "by-hand", "x": 80.0, "y": 300.0, "width": 400.0, "height": 240.0, "rows": [["City", "Costs"], ["Osaka", "8"]], "font_size": 16.0});
    for design in DESIGNS {
        let start = transact(&made(pages(&["One", "Two"]), design), json!([{"op": "add", "path": "/deck/slides/1/elements/-", "value": chart}]));
        for (file, held) in [(save(&start), false), (animated(&save(&start), "by-hand"), true)] {
            let document = open(&file);
            let last = slides(&document)[1]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "by-hand").unwrap();
            let operations = json!([{"op": "replace", "path": format!("/deck/slides/1/elements/{last}"), "value": table}]);
            let changed = execute_request(json!({"op": "transaction", "document": document, "transaction": {"expected_revision": 0, "expected_hash": document["hash"], "operations": operations}}));
            assert_eq!(changed.err().map(|error| error.to_string().contains("native removal")), held.then_some(true), "{design:?}");
        }
    }
}

/// A group that PowerPoint has made has a creation ID, and what the report has in it cannot be taken out.
#[test]
fn cards_that_somebody_has_grouped_in_powerpoint_hold_their_slide() {
    let cards = json!({"title": "Two", "layout": "columns", "items": [{"label": "Rent", "detail": "It goes up."}, {"label": "Power", "detail": "It stays."}]});
    let start = made(json!([page("One"), cards]), Some("trust"));
    let own = ["Rent", "Power"].map(|words| { let (at, element) = place(&start, "s2", words); slides(&start)[at]["elements"][element]["id"].clone() });
    let answer = run(json!({"op": "edit_selection", "document": start, "expected_revision": 0, "slide_id": "s2", "operation": {"op": "group", "ids": own, "group_id": "both"}}));
    let mut package = unpacked(&save(answer.pointer("/transaction/document").unwrap_or(&answer["document"])));
    let xml = package.text(SECOND).unwrap().to_owned();
    let created = "name=\"both\"><a:extLst><a:ext uri=\"{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}\"><a16:creationId xmlns:a16=\"http://schemas.microsoft.com/office/drawing/2014/main\" id=\"{00000000-0000-4000-8000-000000000001}\"/></a:ext></a:extLst></p:cNvPr>";
    assert!(xml.contains("name=\"both\"/>"), "{xml}");
    package.replace_part(SECOND, xml.replace("name=\"both\"/>", created).into_bytes()).unwrap();
    let document = open(&packed(&package));
    let error = self::answer(&document, json!({}), |report| report["sections"][1]["title"] = json!("The second one")).unwrap_err();
    assert!(error.contains("REPORT_SLIDES_HELD") && error.contains("slide_id s2: ungroup would discard"), "{error}");
    assert_eq!(update(&document, |report| report["sections"][0]["title"] = json!("The first one"))["slides"]["kept"], json!(["s2"]));
}
