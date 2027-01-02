//! What a changed report leaves alone, in a new presentation and in an opened file: the slides of the sections that say the same, with everything that somebody has done to them, the slides that
//! somebody has added, and on the others what somebody has changed where the report says the same as before. What is replaced is named, and so is what stays although the report says something else.
use aislide_core::{execute_request, package::Package};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

const DESIGNS: [Option<&str>; 2] = [Some("trust"), Some("luxury")];

fn run(request: Value) -> Value { execute_request(request).unwrap_or_else(|error| panic!("{error}")) }

fn with(mut value: Value, more: Value) -> Value { value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); value }

fn page(title: &str) -> Value { json!({"title": title, "layout": "statement", "body": [format!("What there is to say about {title}.")]}) }

/// A section of a changed report, which has the ID that the new one has got.
fn named(section: Value) -> Value { with(section, json!({"id": "s1"})) }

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

/// The edits that an answer names in this list: the slide, what it was, and how it began.
fn edits<'a>(output: &'a Value, list: &str) -> Vec<[&'a str; 3]> { output[list].as_array().into_iter().flatten().map(|entry| ["slide_id", "what", "was"].map(|name| entry[name].as_str().unwrap())).collect() }

fn lost(output: &Value) -> Vec<[&str; 3]> { edits(output, "overwritten") }

fn kept(output: &Value) -> Vec<[&str; 3]> { edits(output, "kept_edits") }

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

        // With another title the words on the second one stay, for the report says there what it said before. So it is with one more title.
        let mut titled = document.clone();
        for title in ["The second one", "The last but two"] {
            let output = update(&titled, |report| report["sections"][1]["title"] = json!(title));
            assert_eq!((lost(&output), kept(&output), codes(&output)), (NOTHING.to_vec(), vec![["s2", "text", "Somebody says it otherwise."]], vec!["SLIDE_EDITS_KEPT"]), "{what}");
            assert!(output["issues"].to_string().contains("(text \\\"Somebody says it otherwise.\\\"). Put it into the report as well"), "{what}: {}", output["issues"]);
            place(&output["document"], "s2", title);
            place(&output["document"], "s2", "Somebody says it otherwise.");
            titled = saves(&output["document"]);
        }

        // Other words of the report for the second one replace the words on it alone, and the answer says so.
        let output = update(&document, |report| report["sections"][1]["body"] = json!(["Another sentence."]));
        assert_eq!((lost(&output), kept(&output), codes(&output)), (vec![["s2", "text", "Somebody says it otherwise."]], NOTHING.to_vec(), vec!["SLIDE_EDITS_REPLACED"]), "{what}");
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
fn what_is_drawn_and_what_is_taken_off_stays_so_on_a_changed_slide() {
    for (what, start) in all(&pages(&["One", "Two"])) {
        let (at, element) = place(&start, "s2", "What there is");
        let fewer = transact(&start, json!([{"op": "remove", "path": format!("/deck/slides/{at}/elements/{element}")}]));
        let output = update(&drawn(&fewer, "s2", "Ask the teams"), |report| report["sections"][1]["title"] = json!("The second one"));
        assert_eq!((lost(&output), kept(&output), codes(&output)), (NOTHING.to_vec(), vec![["s2", "removed", "What there is to say about Two."]], vec!["SLIDE_EDITS_KEPT"]), "{what}");
        assert!(slides(&output["document"])[1]["elements"].as_array().unwrap().iter().all(|element| !element["text"].to_string().contains("What there is")), "{what}");
        place(&saves(&output["document"]), "s2", "Ask the teams");

        // What the changed report says as well is not lost, and neither is what it does not say any more.
        let corrected = written(&start, "s2", "What there is", "Somebody says it otherwise.");
        let output = update(&corrected, |report| report["sections"][1] = json!({"id": "s2", "title": "The second one", "layout": "statement", "body": ["Somebody says it otherwise."]}));
        assert!(lost(&output) == NOTHING && codes(&output).is_empty(), "{what}: {}", output["issues"]);
        let output = update(&fewer, |report| report["sections"][1]["body"] = json!(["Another sentence."]));
        assert!(lost(&output) == NOTHING && kept(&output) == NOTHING, "{what}");
        place(&output["document"], "s2", "Another sentence.");
    }
}

/// An edit is one also where its words are a part of others, or where something else on the slide says the same.
#[test]
fn words_that_stand_elsewhere_too_stay_and_are_named() {
    let metrics = |[osaka, kobe]: [&str; 2]| json!({"title": "Sales", "layout": "metrics", "metrics": [{"label": "Osaka", "value": osaka}, {"label": "Kobe", "value": kobe}]});
    let retitled = |document: &Value, at: usize| update(document, |report| report["sections"][at]["title"] = json!("Another title"));
    for (what, start) in all(&json!([page("One"), metrics(["1280", "35"])])) {
        for number in ["128", "35"] {
            let output = retitled(&written(&start, "s2", "1280", number), 1);
            assert_eq!((lost(&output), kept(&output)), (NOTHING.to_vec(), vec![["s2", "text", number]]), "{what}");
            place(&output["document"], "s2", number);
        }
        let output = retitled(&drawn(&start, "s1", "to say about One."), 0);
        assert!(lost(&output) == NOTHING && codes(&output).is_empty(), "{what}: {}", output["issues"]);
        place(&output["document"], "s1", "to say about One.");
    }
    for (what, start) in all(&pages(&["Costs and risks"])) {
        let output = update(&written(&start, "s1", "Costs and risks", "Costs"), |report| report["sections"][0]["body"] = json!(["Another sentence."]));
        assert_eq!((lost(&output), kept(&output)), (NOTHING.to_vec(), vec![["s1", "text", "Costs"]]), "{what}");
    }
}

/// The list of the edits has an end, but the sentence about them has every slide.
#[test]
fn many_edits_are_counted_though_not_all_are_listed() {
    // Ten rows with six numbers each: those of the report, those that somebody has written, and those of the changed report.
    let rows = |from: usize| -> Value {
        let header = std::iter::once("City".to_owned()).chain((1..=6).map(|month| format!("Month {month}"))).collect::<Vec<_>>();
        let cities = (0..10).map(|row| std::iter::once(format!("City {row}")).chain((0..6).map(|column| (from + 6 * row + column).to_string())).collect::<Vec<_>>());
        json!(std::iter::once(header).chain(cities).collect::<Vec<_>>())
    };
    let start = written(&made(json!([{"title": "One", "layout": "table", "rows": rows(100)}, page("Two")]), Some("trust")), "s2", "What there is", "Somebody says it otherwise.");
    let table = slides(&start)[0]["elements"].as_array().unwrap().iter().position(|element| element["type"] == "table").unwrap();
    let corrected = transact(&start, json!([{"op": "replace", "path": format!("/deck/slides/0/elements/{table}/rows"), "value": rows(300)}]));
    let output = update(&corrected, |report| { report["sections"][0]["rows"] = rows(500); report["sections"][1]["body"] = json!(["Another sentence."]); });
    let issue = output["issues"].to_string();
    assert!(lost(&output).len() == 50 && issue.contains("and 57 more)") && issue.contains("slide 2 \\\"Two\\\" (text \\\"Somebody says it otherwise.\\\")"), "{issue}");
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
        let output = answer(&noted, json!({"design_preset": "public"}), |_| {}).unwrap_or_else(|error| panic!("{what}: {error}"));
        let after = &output["document"];
        assert_eq!((ids(after), &output["slides"]["remade"], &output["slides"]["own"]), (vec!["s1", "own", "s2"], &json!(["s1", "s2"]), &json!(["own"])), "{what}");
        let layouts: Vec<&Value> = after["deck"]["design"]["layouts"].as_array().unwrap().iter().map(|layout| &layout["id"]).collect();
        assert!(slides(after).iter().all(|slide| layouts.contains(&&slide["layout_id"])), "{what}: {layouts:?}");
        assert_eq!(slides(after)[1]["review"]["comments"][0]["id"], "one", "{what}");
        assert!(slides(after)[1]["elements"].as_array().unwrap().iter().any(|element| element["id"] == "by-hand"), "{what}");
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

fn picture(width: u32) -> Value {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(width, 180, image::Rgb([64, 112, 160]))).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    json!({"base64": STANDARD.encode(bytes.into_inner()), "mime_type": "image/png", "alt": "A page"})
}

/// The outline that the report was made from, without the IDs that it has got, is as good as the report itself: the same again changes nothing, and what is changed in it keeps its slide, its
/// element, its comments and its descriptions, in a new presentation and in an opened file.
#[test]
fn an_outline_without_ids_changes_the_presentation_that_was_made_from_it() {
    let entry = |label: &str, value: &str| json!({"label": label, "value": value});
    let outline = json!([{"title": "Synthetic plan", "layout": "cover"}, {"title": "Sales", "layout": "metrics", "metrics": [entry("Osaka", "1280"), entry("Kobe", "35"), entry("Nara", "12")]}, page("Three"), page("Four")]);
    let sent = |document: &Value, sections: &Value, more: Value| answer(document, more, |report| report["sections"] = sections.clone());
    for (what, start) in all(&outline) {
        let same = sent(&start, &outline, json!({})).unwrap();
        assert_eq!((&same["document"]["hash"], &same["slides"]["kept"]), (&start["hash"], &json!(["s1", "s2", "s6", "s7"])), "{what}");
        assert_eq!(same["adopted"], json!(["s1", "s2", "i3", "i4", "i5", "s6", "s7"]), "{what}");
        assert!(update(&start, |_| {}).get("adopted").is_none(), "{what}");

        // A comment on two slides, and a description of what shows Kobe.
        let (_, at) = place(&start, "s2", "35");
        let shown = slides(&start)[1]["elements"][at]["id"].clone();
        assert!(shown.as_str().unwrap().contains("i4"), "{what}: {shown}");
        let mut document = run(json!({"op": "set_accessibility", "document": start, "expected_revision": start["revision"], "slide_id": "s2", "element_id": shown, "metadata": {"description": "What Kobe sells"}}))["document"].clone();
        for (slide, text) in [("s2", "Is Kobe right?"), ("s6", "Say more")] {
            let comment = json!({"id": format!("on-{slide}"), "author": "Reviewer", "initials": "R", "timestamp": "2026-12-01T09:00:00Z", "text": text, "x": 10, "y": 10});
            document = run(json!({"op": "add_comment", "document": document, "expected_revision": document["revision"], "slide_id": slide, "comment": comment}))["document"].clone();
        }
        let said = |document: &Value| -> Vec<(String, String)> {
            slides(document).iter().flat_map(|slide| slide["review"]["comments"].as_array().into_iter().flatten().map(|comment| (slide["id"].as_str().unwrap().to_owned(), comment["text"].as_str().unwrap().to_owned()))).collect()
        };
        let described = |document: &Value| { let at = ids(document).iter().position(|id| *id == "s2").unwrap(); slides(document)[at]["review"]["accessibility"][shown.as_str().unwrap()]["description"] == "What Kobe sells" };
        let comments = said(&document);
        assert_eq!((comments.len(), described(&document)), (2, true), "{what}");

        // One value, one label and one title, one more slide and one more metric.
        let mut changed = outline.clone();
        changed[1]["metrics"] = json!([entry("Osaka", "1290"), entry("Kobe port", "35"), entry("Nara", "12"), entry("Kyoto", "7")]);
        changed[2]["title"] = json!("The third one");
        let longer = json!([changed[0], changed[1], changed[2], changed[3], page("Five")]);
        let output = sent(&document, &longer, json!({})).unwrap_or_else(|error| panic!("{what}: {error}"));
        let after = saves(&output["document"]);
        assert_eq!(output["slides"], json!({"kept": ["s1", "s7"], "remade": ["s2", "s6"], "added": ["s9"], "removed": [], "own": []}), "{what}");
        let metrics: Vec<&Value> = after["report"]["sections"][1]["metrics"].as_array().unwrap().iter().map(|metric| &metric["id"]).collect();
        assert_eq!(metrics, ["i3", "i4", "i5", "i8"], "{what}");
        assert_eq!((said(&after), described(&after)), (comments.clone(), true), "{what}: {}", output["issues"]);
        assert_eq!(output["adopted"], same["adopted"], "{what}");

        // What is left out and what may be another one are named, and nothing else. With their names in `remove` the rest stays what it is.
        changed[1]["metrics"] = json!([entry("Osaka", "1280"), entry("Nagoya", "50"), entry("Nara", "12")]);
        let fewer = json!([changed[0], changed[1], changed[3]]);
        let error = sent(&document, &fewer, json!({})).unwrap_err();
        assert!(error.contains("IDS_MISSING") && error.contains("nor in remove: i4 \"Kobe\"; s6 \"Three\". Give"), "{what}: {error}");
        let output = sent(&document, &fewer, json!({"remove": ["i4", "s6"]})).unwrap();
        assert_eq!(output["slides"], json!({"kept": ["s1", "s7"], "remade": ["s2"], "added": [], "removed": ["s6"], "own": []}), "{what}");
        let after = &output["document"];
        assert_eq!((&after["report"]["sections"][1]["metrics"][1]["id"], said(after).len(), described(after)), (&json!("i8"), 1, false), "{what}");
    }
}

/// An outline has its pictures, which the report of the presentation names only.
#[test]
fn a_picture_in_an_outline_is_the_one_that_the_report_names() {
    let mut outline = json!([{"title": "The page", "layout": "image", "image": picture(320)}, {"title": "The page", "layout": "image", "image": picture(300)}]);
    let start = made(outline.clone(), Some("trust"));
    for document in [open(&save(&start)), start] {
        let output = answer(&document, json!({}), |report| report["sections"] = outline.clone()).unwrap();
        assert_eq!((&output["document"]["hash"], &output["adopted"]), (&document["hash"], &json!(["s1", "s2"])));
    }
    let document = made(outline.clone(), Some("trust"));
    outline[1]["title"] = json!("The second page");
    let output = answer(&document, json!({}), |report| report["sections"] = outline.clone()).unwrap();
    assert_eq!((&output["slides"]["kept"], &output["slides"]["remade"]), (&json!(["s1"]), &json!(["s2"])));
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
    let error = answer(&document, json!({"design_preset": "minimal"}), |report| report["sections"][1] = table(json!({"id": "s2"}))).unwrap_err();
    assert!(error.contains("REPORT_SLIDES_HELD: compile the report as a new presentation, without the ids that it has got here and without the links"), "{error}");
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

/// The texts that stand on a slide by themselves, each on one line.
fn texts(document: &Value, slide: usize) -> Vec<String> {
    slides(document)[slide]["elements"].as_array().unwrap().iter().filter_map(|element| element["text"].as_str()).map(|text| text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|text| !text.is_empty()).collect()
}

/// The first slide with these elements.
fn with_elements(document: &Value, elements: Vec<Value>) -> Value { transact(document, json!([{"op": "replace", "path": "/deck/slides/0/elements", "value": elements}])) }

fn elements(document: &Value) -> &Vec<Value> { slides(document)[0]["elements"].as_array().unwrap() }

fn is_of(element: &Value, item: &str) -> bool { element["id"].as_str().unwrap().starts_with(&format!("s1-{item}.")) }

fn metrics(entries: &[[&str; 3]]) -> Value {
    json!({"title": "Sales", "layout": "metrics", "metrics": entries.iter().map(|[id, label, value]| json!({"id": id, "label": label, "value": value})).collect::<Vec<_>>()})
}

fn columns(entries: &[[&str; 3]]) -> Value {
    json!({"title": "Costs", "layout": "columns", "items": entries.iter().map(|[id, label, detail]| json!({"id": id, "label": label, "detail": detail})).collect::<Vec<_>>()})
}

/// What was corrected on one metric stays when another one gets a new value, and gives way when its own one does.
#[test]
fn a_correction_stays_as_long_as_its_item_says_the_same() {
    for (what, start) in all(&json!([metrics(&[["osaka", "Osaka", "1280"], ["kobe", "Kobe", "35"]])])) {
        let document = written(&start, "s1", "1280", "1300");
        let output = update(&document, |report| report["sections"][0]["metrics"][1]["value"] = json!("40"));
        assert_eq!((lost(&output), kept(&output)), (NOTHING.to_vec(), vec![["s1", "text", "1300"]]), "{what}");
        let found = texts(&saves(&output["document"]), 0);
        assert!(["1300", "40"].iter().all(|value| found.iter().any(|text| text == value)) && !found.iter().any(|text| text == "1280"), "{what}: {found:?}");
        let output = update(&output["document"], |report| report["sections"][0]["metrics"][0]["value"] = json!("1290"));
        assert_eq!((lost(&output), kept(&output)), (vec![["s1", "text", "1300"]], NOTHING.to_vec()), "{what}");
        let found = texts(&output["document"], 0);
        assert!(["1290", "40"].iter().all(|value| found.iter().any(|text| text == value)), "{what}: {found:?}");
    }
}

/// A card goes and comes as a whole.
#[test]
fn a_card_that_somebody_has_taken_off_stays_away_until_the_report_says_something_else_about_it() {
    let start = made(json!([columns(&[["rent", "Rent", "It goes up."], ["power", "Power", "It stays."], ["water", "Water", "It falls."]])]), Some("trust"));
    for start in [open(&save(&start)), start] {
        let fewer = with_elements(&start, elements(&start).iter().filter(|element| !is_of(element, "rent")).cloned().collect());
        let output = update(&fewer, |report| report["sections"][0]["title"] = json!("Our costs"));
        assert!(!elements(&output["document"]).iter().any(|element| is_of(element, "rent")), "{}", output["document"]["deck"]["slides"][0]);
        assert!(lost(&output) == NOTHING && kept(&output)[0][..2] == ["s1", "removed"] && codes(&output) == ["SLIDE_EDITS_KEPT"], "{}", output["issues"]);
        saves(&output["document"]);
        let output = update(&fewer, |report| report["sections"][0]["items"][0]["detail"] = json!("It goes up in May."));
        let ids = |document: &Value| elements(document).iter().filter(|element| is_of(element, "rent")).map(|element| element["id"].clone()).collect::<Vec<_>>();
        assert_eq!((ids(&output["document"]), kept(&output)), (ids(&start), NOTHING.to_vec()));
        saves(&output["document"]);
    }
}

/// What somebody has drawn stays with its comments, and is named where something new comes under it.
#[test]
fn something_drawn_stays_and_is_named_where_it_covers_something_new() {
    let two = [["rent", "Rent", "It goes up."], ["power", "Power", "It stays."]];
    let start = made(json!([columns(&two)]), Some("trust"));
    let note = json!({"type": "text", "id": "by-hand", "x": 960.0, "y": 300.0, "width": 200.0, "height": 40.0, "text": "Ask the teams", "font_size": 16.0, "color": "202525", "bold": false});
    let noted = with_elements(&start, elements(&start).iter().cloned().chain([note.clone()]).collect());
    for document in [open(&save(&noted)), noted] {
        let output = answer(&document, json!({}), |report| report["sections"][0]["title"] = json!("Our costs")).unwrap();
        assert!(lost(&output) == NOTHING && codes(&output).is_empty(), "{}", output["issues"]);
        assert!(elements(&output["document"]).iter().any(|element| element["id"] == "by-hand"));
        let output = update(&document, |report| report["sections"][0]["items"].as_array_mut().unwrap().push(json!({"label": "Water", "detail": "It falls."})));
        assert!(codes(&output) == ["SLIDE_EDITS_OVERLAP"] && output["issues"].to_string().contains("slide 1 \\\"Costs\\\" (by-hand). Look at a preview"), "{}", output["issues"]);
        assert_eq!(texts(&saves(&output["document"]), 0).iter().filter(|text| *text == "Ask the teams").count(), 1);
    }
}

/// All pieces of a card stay where somebody has moved it, also with a number of another size, or none of them does.
#[test]
fn a_moved_card_stays_together() {
    let two = [["osaka", "Osaka", "1280"], ["kobe", "Kobe", "35"]];
    let places = |document: &Value| elements(document).iter().filter(|element| is_of(element, "osaka")).map(|element| element["y"].as_f64().unwrap().round()).collect::<Vec<_>>();
    let start = made(json!([metrics(&two)]), Some("trust"));
    for start in [open(&save(&start)), start] {
        let moved = with_elements(&start, elements(&start).iter().map(|element| if is_of(element, "osaka") { with(element.clone(), json!({"y": element["y"].as_f64().unwrap() + 20.0})) } else { element.clone() }).collect());
        let output = update(&moved, |report| report["sections"][0]["metrics"][0]["value"] = json!("12,800"));
        assert_eq!((places(&output["document"]), lost(&output), kept(&output)), (places(&moved), NOTHING.to_vec(), NOTHING.to_vec()));
        saves(&output["document"]);
        // Three metrics have other places than two.
        let output = update(&moved, |report| report["sections"][0]["metrics"].as_array_mut().unwrap().push(json!({"label": "Nara", "value": "9"})));
        assert_eq!((places(&output["document"]), lost(&output)), (places(&start), vec![["s1", "look", "1280"]]));
    }
    // A color stays on another word.
    let start = made(json!([metrics(&two)]), Some("trust"));
    let (at, element) = place(&start, "s1", "Kobe");
    let colored = transact(&start, json!([{"op": "replace", "path": format!("/deck/slides/{at}/elements/{element}/color"), "value": "B3261E"}]));
    let output = update(&colored, |report| report["sections"][0]["metrics"][1]["label"] = json!("Kobe City"));
    let (at, element) = place(&output["document"], "s1", "Kobe City");
    assert_eq!((&slides(&output["document"])[at]["elements"][element]["color"], lost(&output)), (&json!("B3261E"), NOTHING.to_vec()));
}

/// Somebody can move all cards of a slide at once. They stay there, and that says nothing about the colors on another slide.
#[test]
fn a_slide_on_which_all_was_moved_is_no_other_arrangement() {
    for design in DESIGNS {
        let start = made(json!([metrics(&[["osaka", "Osaka", "1280"], ["kobe", "Kobe", "35"]]), metrics(&[["nara", "Nara", "9"], ["kyoto", "Kyoto", "7"]])]), design);
        let cards = |document: &Value| elements(document).iter().filter(|element| is_of(element, "osaka") || is_of(element, "kobe")).cloned().collect::<Vec<_>>();
        let down = |element: &Value| if is_of(element, "osaka") || is_of(element, "kobe") { with(element.clone(), json!({"y": element["y"].as_f64().unwrap() + 20.0})) } else { element.clone() };
        let moved = with_elements(&start, elements(&start).iter().map(down).collect());
        let (_, element) = place(&moved, "s2", "Nara");
        let colored = transact(&moved, json!([{"op": "replace", "path": format!("/deck/slides/1/elements/{element}/color"), "value": "B3261E"}]));
        let output = update(&colored, |report| for section in [0, 1] { report["sections"][section]["title"] = json!("Another title"); });
        let (_, element) = place(&output["document"], "s2", "Nara");
        assert_eq!((cards(&output["document"]), &slides(&output["document"])[1]["elements"][element]["color"]), (cards(&moved), &json!("B3261E")), "{design:?}");
        assert!(lost(&output) == NOTHING && kept(&output) == NOTHING && codes(&output).is_empty(), "{design:?}: {}", output["issues"]);
    }
}

/// The colors of a word and of a ground go to the new place of their card. Where the report has another look, that of the slide is gone and named.
#[test]
fn a_look_by_hand_stays_or_is_named() {
    let two = metrics(&[["osaka", "Osaka", "1280"], ["kobe", "Kobe", "35"]]);
    let set = |document: &Value, element: usize, field: &str, value: Value| transact(document, json!([{"op": "replace", "path": format!("/deck/slides/0/elements/{element}/{field}"), "value": value}]));
    let ground = |document: &Value| elements(document).iter().position(|element| is_of(element, "osaka") && element["type"] == "shape" && element["text"] == "").unwrap();
    for design in [Some("trust"), Some("public")] {
        let start = made(json!([two]), design);
        let output = update(&set(&start, ground(&start), "fill", json!("FDE7E9")), |report| report["sections"][0]["metrics"].as_array_mut().unwrap().push(json!({"label": "Nara", "value": "9"})));
        let element = &elements(&output["document"])[ground(&output["document"])];
        assert_eq!((&element["fill"], lost(&output)), (&json!("FDE7E9"), NOTHING.to_vec()), "{design:?}");
        assert!(element["width"].as_f64().unwrap() < elements(&start)[ground(&start)]["width"].as_f64().unwrap(), "{design:?}");
    }
    let start = made(json!([metrics(&[["osaka", "Osaka", "1280"], ["kobe", "Kobe", "35"], ["nara", "Nara", "9"], ["kyoto", "Kyoto", "7"]])]), Some("trust"));
    let (_, element) = place(&start, "s1", "1280");
    for (field, value) in [("color", json!("B3261E")), ("format/italic", json!(true)), ("format/alignment", json!("right"))] {
        // So many digits have a smaller size beside three others.
        let output = update(&set(&start, element, field, value), |report| report["sections"][0]["metrics"][0]["value"] = json!("1,280,000,000 yen"));
        assert_eq!((lost(&output), kept(&output)), (vec![["s1", "look", "1280"]], NOTHING.to_vec()), "{field}");
    }
    let start = made(json!([columns(&[["rent", "Rent", "It goes up."], ["power", "Power", "It stays."]])]), Some("trust"));
    let (_, element) = place(&start, "s1", "Rent");
    let color = "format/paragraphs/1/runs/0/style/color";
    let output = update(&set(&start, element, color, json!("B3261E")), |report| report["sections"][0]["items"].as_array_mut().unwrap().push(json!({"label": "Water", "detail": "It falls."})));
    let (_, element) = place(&output["document"], "s1", "Rent");
    assert_eq!((elements(&output["document"])[element].pointer(&format!("/{color}")), lost(&output)), (Some(&json!("B3261E")), NOTHING.to_vec()));
}

/// A picture of which somebody shows only the left half keeps this half in its frame as long as it is the same picture.
#[test]
fn a_cropped_picture_keeps_its_part_and_its_frame() {
    let start = made(json!([{"title": "The page", "layout": "image", "image": picture(320)}]), Some("trust"));
    let shown = |document: &Value| elements(document).iter().find(|element| element["type"] == "picture").unwrap().clone();
    let half = with(shown(&start), json!({"width": shown(&start)["width"].as_f64().unwrap() / 2.0, "crop": {"left": 0.0, "top": 0.0, "right": 0.5, "bottom": 0.0}}));
    let cropped = with_elements(&start, elements(&start).iter().map(|element| if element["type"] == "picture" { half.clone() } else { element.clone() }).collect());
    let output = update(&cropped, |report| report["sections"][0]["image"]["alt"] = json!("A page with results"));
    assert_eq!((shown(&output["document"]), lost(&output), kept(&output)), (with(half, json!({"alt": "A page with results"})), NOTHING.to_vec(), NOTHING.to_vec()));
    let output = update(&cropped, |report| report["sections"][0]["image"] = picture(300));
    let expected = made(json!([{"title": "The page", "layout": "image", "image": picture(300)}]), Some("trust"));
    let frame = |document: &Value| ["x", "width", "crop"].map(|field| shown(document)[field].clone());
    assert_eq!((frame(&output["document"]), lost(&output)), (frame(&expected), vec![["s1", "look", "picture"]]));
}

/// Something drawn can have a name that a design gives to its ornaments and its captions.
#[test]
fn something_drawn_stays_whatever_it_is_called() {
    let start = made(json!([columns(&[["rent", "Rent", "It goes up."], ["power", "Power", "It stays."]])]), Some("trust"));
    let own = [
        json!({"type": "rect", "id": "s1-line", "x": 80.0, "y": 640.0, "width": 200.0, "height": 2.0, "fill": "202525"}),
        json!({"type": "text", "id": "s1-caption", "x": 80.0, "y": 600.0, "width": 200.0, "height": 30.0, "text": "As of June", "font_size": 16.0, "color": "202525", "bold": false}),
    ];
    let output = update(&with_elements(&start, elements(&start).iter().cloned().chain(own).collect()), |report| report["sections"][0]["title"] = json!("Our costs"));
    assert!(["s1-line", "s1-caption"].iter().all(|id| elements(&output["document"]).iter().any(|element| element["id"] == *id)), "{}", slides(&output["document"])[0]);
    assert!(lost(&output) == NOTHING && codes(&output).is_empty(), "{}", output["issues"]);
}

/// The body of a section as an earlier version has set it: in the band below the content, beside the chart, or as a statement in small type. `long` is set there today. A design can break its lines anywhere,
/// so of a note only the first word is another one.
fn set_before(section: Value, long: &[&str], body: &[&str], design: &str) -> Value {
    let start = made(json!([with(section, json!({"body": long}))]), Some(design));
    let text = long.iter().zip(body).chain([(&"Nota:", &"Note:")]).fold(json!([start["deck"], start["report"], start.get("parts").cloned().unwrap_or(json!([]))]).to_string(), |text, (long, own)| text.replace(long, own));
    let [deck, report, parts]: [Value; 3] = serde_json::from_str(&text).unwrap();
    run(json!({"op": "new_document", "id": "report", "deck": deck, "report": report, "parts": parts}))
}

/// A slide that an earlier version has made has its body elsewhere. It is made anew with everything that it says there once, and with the edits by hand, and nobody is told of an edit that
/// nobody has made. Another design and another body have the arrangement of today.
#[test]
fn a_body_that_an_earlier_version_has_set_elsewhere_is_known() {
    let (conclusion, note, other) = ("One more desk cuts the wait.", "Note: preliminary figures only.", "Nota: preliminary figures only.");
    let sentence = "More people used the new desk this quarter, and replies became faster, because two teams share the queue now. At night there are still too few of us.";
    let wordy = "The second office is the slowest one, because its forms changed in April and people came twice.";
    let rows = json!([["Branch", "Days"], ["North", "1"], ["South", "4"]]);
    let two = metrics(&[["osaka", "Osaka", "1280"], ["kobe", "Kobe", "35"]]);
    let chart = json!({"title": "Waits", "layout": "chart", "chart": {"kind": "column", "categories": ["A", "B"], "series": [{"name": "Days", "values": [1, 2]}]}});
    let steps = with(columns(&[["rent", "Rent", "It goes up."], ["power", "Power", "It stays."]]), json!({"layout": "process"}));
    let graph = json!({"title": "Waits", "layout": "diagram", "graph": {"nodes": [{"id": "a", "label": "Slots"}, {"id": "b", "label": "Papers"}], "edges": [{"id": "e", "source": "a", "target": "b"}]}});
    let table = json!({"title": "Waits", "layout": "table", "rows": rows});
    let statement = json!({"title": "Waits", "layout": "statement"});
    // The section, the texts for which it is set so today, those that it has, the place of the body before, and that of the first of them in a slide that is composed today.
    let cases: [(&Value, &[&str], &[&str], &str, &str); 9] = [
        (&table, &[other], &[note], "decision", "note"), (&table, &[conclusion, other], &[conclusion, note], "decision", "decision"), (&two, &[other], &[note], "message", "note"), (&two, &[conclusion, other], &[conclusion, note], "message", "message"),
        (&steps, &[other], &[note], "message", "note"), (&graph, &[other], &[note], "message", "note"), (&chart, &[wordy], &[conclusion], "support", "lead-message"),
        (&statement, &["Ask them."], &[sentence], "statement", "body"), (&statement, &[conclusion, other], &[conclusion, note], "statement", "statement"),
    ];
    for design in ["trust", "public", "pop", "stylish", "minimal", "luxury", "dynamic"] {
        for (section, long, body, before, today) in &cases {
            let start = set_before((*section).clone(), long, body, design);
            // The long statement has the large type of a short one here, with which no file is written.
            for (how, start) in if design == "trust" && *today != "body" { vec![("new", start.clone()), ("opened", open(&save(&start)))] } else { vec![("new", start)] } {
                let case = format!("{design} {how} {before} {body:?}");
                let find = |document: &Value, name: &str| elements(document).iter().find(|element| element["id"] == format!("s1-{name}")).cloned();
                let flat = |text: &str| text.split_whitespace().collect::<String>();
                let words = |document: &Value| elements(document).iter().filter_map(|element| element["text"].as_str()).map(flat).collect::<String>();
                let once = |document: &Value| for text in *body { assert_eq!(words(document).matches(&flat(text)).count(), 1, "{case}: {text}"); };
                // As the former version had it, in another one than that of today.
                assert!(find(&start, before).is_some() && find(&start, if *today == *before { "note" } else { today }).is_none(), "{case}");
                let again = update(&start, |report| report["sections"][0]["title"] = json!("Another title"));
                assert_eq!((lost(&again), kept(&again)), (NOTHING.to_vec(), NOTHING.to_vec()), "{case}");
                once(&again["document"]);
                assert_eq!(find(&again["document"], before), find(&start, before), "{case}");
                // The color and the words that somebody has given to it. A statement takes its color from its layout.
                if *before != "statement" {
                    let (_, at) = place(&start, "s1", &body[0][..8]);
                    let colored = transact(&start, json!([{"op": "replace", "path": format!("/deck/slides/0/elements/{at}/color"), "value": "B3261E"}]));
                    let output = update(&colored, |report| report["title"] = json!("Another plan"));
                    assert_eq!((find(&output["document"], before).unwrap()["color"].clone(), lost(&output)), (json!("B3261E"), NOTHING.to_vec()), "{case}");
                }
                let own = body[0].replacen("desk", "counter", 1).replacen("figures", "numbers", 1);
                let edited = written(&start, "s1", &body[0][..8], &[&[own.as_str()][..], &body[1..]].concat().join("\n"));
                let output = update(&edited, |report| report["title"] = json!("Another plan"));
                assert!(words(&output["document"]).contains(&flat(&own)) && lost(&output) == NOTHING && kept(&output).len() == 1, "{case}: {}", output["issues"]);
                // What is composed anew has the arrangement of today. A single text has the width or the size that the other words had, which counts as an edit.
                let nothing = |output: &Value| lost(output).iter().all(|[_, what, _]| *what == "look" && ["lead-message", "body"].contains(today));
                let dressed = answer(&start, json!({"design_preset": if design == "pop" { "trust" } else { "pop" }}), |_| {}).unwrap_or_else(|error| panic!("{case}: {error}"));
                once(&dressed["document"]);
                assert!(find(&dressed["document"], today).is_some() && nothing(&dressed), "{case}: {}", dressed["issues"]);
                let reworded = update(&start, |report| report["sections"][0]["body"][0] = json!(format!("{} Nobody else.", body[0])));
                assert!(find(&reworded["document"], today).is_some() && nothing(&reworded), "{case}: {}", reworded["issues"]);
            }
        }
    }
}

/// Small print below a statement is the note of the page that the statement becomes when it grows, and the other way round.
#[test]
fn a_note_goes_with_a_statement_that_becomes_a_page() {
    let [short, long] = ["One more desk cuts the wait.", "More people used the new desk this quarter, and replies became faster, because two teams share the queue now. At night there are still too few of us, so many cases wait until the next day."];
    for (from, to, name) in [(short, long, "note"), (long, short, "statement-attribution")] {
        let start = made(json!([{"title": "Waits", "layout": "statement", "body": [from, "Note: preliminary figures only."]}]), Some("trust"));
        let output = update(&written(&start, "s1", "Note:", "Note: figures of May only."), |report| report["sections"][0]["body"][0] = json!(to));
        let note = elements(&output["document"]).iter().find(|element| element["id"] == format!("s1-{name}")).unwrap();
        assert_eq!((&note["text"], lost(&output), kept(&output)), (&json!("Note: figures of May only."), NOTHING.to_vec(), vec![["s1", "text", "Note: figures of May only."]]), "{name}");
    }
}

/// The arrow between two steps goes with a step that somebody has taken off, and comes again with that.
#[test]
fn what_leads_to_a_card_goes_and_comes_with_it() {
    let steps = with(columns(&[["rent", "Rent", "It goes up."], ["power", "Power", "It stays."], ["water", "Water", "It falls."]]), json!({"layout": "process"}));
    let start = made(json!([steps]), Some("trust"));
    let of = |document: &Value| elements(document).iter().filter(|element| is_of(element, "rent")).map(|element| element["id"].clone()).collect::<Vec<_>>();
    assert!(of(&start).contains(&json!("s1-rent.to.power")), "{:?}", of(&start));
    let fewer = with_elements(&start, elements(&start).iter().filter(|element| !is_of(element, "rent")).cloned().collect());
    let output = update(&fewer, |report| report["sections"][0]["title"] = json!("Our costs"));
    assert!(of(&output["document"]).is_empty() && lost(&output) == NOTHING && kept(&output).len() == 1, "{}", output["issues"]);
    let output = update(&fewer, |report| report["sections"][0]["items"][0]["detail"] = json!("It goes up in May."));
    assert_eq!((of(&output["document"]), lost(&output), kept(&output)), (of(&start), NOTHING.to_vec(), NOTHING.to_vec()));
}

/// Of two equal values somebody has emptied one. The other one does not bring it back.
#[test]
fn a_value_that_somebody_has_emptied_stays_empty_beside_an_equal_one() {
    for design in DESIGNS {
        let start = made(json!([metrics(&[["osaka", "Osaka", "35"], ["kobe", "Kobe", "35"]])]), design);
        let output = update(&written(&start, "s1", "35", ""), |report| report["sections"][0]["title"] = json!("Another title"));
        assert_eq!((texts(&output["document"], 0).iter().filter(|text| *text == "35").count(), lost(&output), kept(&output)), (1, NOTHING.to_vec(), vec![["s1", "removed", "35"]]), "{design:?}");
    }
}

/// A cell and a point are known by the names beside them, wherever these stand by now.
#[test]
fn a_corrected_cell_and_a_corrected_point_go_along_with_their_names() {
    let table = |rows: &[[&str; 2]]| {
        let rows = [&[["City", "Sales"]][..], rows].concat();
        json!({"title": "Sales", "layout": "table", "rows": rows})
    };
    let chart = |rows: &[[&str; 2]]| json!({"title": "Sales", "layout": "chart", "chart": {"kind": "column", "categories": rows.iter().map(|[city, _]| *city).collect::<Vec<_>>(),
        "series": [{"name": "Sales", "values": rows.iter().map(|[_, value]| value.parse::<u32>().unwrap()).collect::<Vec<_>>()}]}});
    let values = |document: &Value| -> Vec<String> {
        let element = elements(document).iter().find(|element| ["table", "chart"].contains(&element["type"].as_str().unwrap())).unwrap();
        if element["type"] == "table" { return element["rows"].as_array().unwrap()[1..].iter().map(|row| format!("{} {}", row[0].as_str().unwrap(), row[1].as_str().unwrap())).collect(); }
        element["categories"].as_array().unwrap().iter().zip(element["series"][0]["values"].as_array().unwrap()).map(|(city, value)| format!("{} {}", city.as_str().unwrap(), value.as_f64().unwrap())).collect()
    };
    let start = [["Osaka", "8"], ["Kobe", "9"]];
    let sections: [&dyn Fn(&[[&str; 2]]) -> Value; 2] = [&table, &chart];
    for (section, field, value) in [(sections[0], "rows/1/1", json!("7")), (sections[1], "series/0/values/0", json!(7))] {
        for (what, document) in all(&json!([section(&start)])) {
            let at = elements(&document).iter().position(|element| ["table", "chart"].contains(&element["type"].as_str().unwrap())).unwrap();
            let corrected = transact(&document, json!([{"op": "replace", "path": format!("/deck/slides/0/elements/{at}/{field}"), "value": value}]));
            let output = update(&corrected, |report| report["sections"][0] = named(section(&[["Nara", "3"], ["Osaka", "8"], ["Kobe", "10"]])));
            assert_eq!((values(&output["document"]), lost(&output), kept(&output)), (["Nara 3", "Osaka 7", "Kobe 10"].map(str::to_owned).to_vec(), NOTHING.to_vec(), vec![["s1", "content", "7"]]), "{what} {field}");
            saves(&output["document"]);
            let output = update(&corrected, |report| report["sections"][0] = named(section(&[["Osaka", "6"], ["Kobe", "9"]])));
            assert_eq!((values(&output["document"]), lost(&output), kept(&output)), (["Osaka 6", "Kobe 9"].map(str::to_owned).to_vec(), vec![["s1", "content", "7"]], NOTHING.to_vec()), "{what} {field}");
            // The report says by now what somebody has written.
            let output = update(&corrected, |report| report["sections"][0] = named(section(&[["Osaka", "7"], ["Kobe", "10"]])));
            assert_eq!((values(&output["document"]), lost(&output), kept(&output)), (["Osaka 7", "Kobe 10"].map(str::to_owned).to_vec(), NOTHING.to_vec(), NOTHING.to_vec()), "{what} {field}");
        }
    }
}

/// A diagram is one thing: with the same definition it stays as somebody has left it, and with another one it is drawn anew.
#[test]
fn a_diagram_that_somebody_has_changed_stays_with_its_definition() {
    let lanes = |last: &str| json!({"title": "The load", "layout": "diagram", "part": {"preset": "flow/swimlane", "data": {"kind": "swimlane", "lanes": ["Sales", "Stock"],
        "steps": [{"id": "a", "label": "Check", "lane": 0, "shape": "decision"}, {"id": "b", "label": "Refuse", "lane": 0}, {"id": "c", "label": last, "lane": 1}], "flows": [{"from": "a", "to": "b"}, {"from": "a", "to": "c"}]}}});
    let start = made(json!([lanes("Ship")]), Some("trust"));
    let at = elements(&start).iter().position(|element| element["type"] == "group").unwrap();
    let lines = |document: &Value| elements(document)[at]["children"].as_array().unwrap().iter().filter(|element| element["type"] == "connector").count();
    let line = elements(&start)[at]["children"].as_array().unwrap().iter().position(|element| element["type"] == "connector").unwrap();
    let shorter = transact(&start, json!([{"op": "remove", "path": format!("/deck/slides/0/elements/{at}/children/{line}")}]));
    assert_eq!((lines(&start), lines(&shorter)), (2, 1));
    let output = update(&shorter, |report| report["sections"][0]["title"] = json!("Our load"));
    assert_eq!((lines(&output["document"]), &output["document"]["parts"][0]["stale"], lost(&output)), (1, &json!(true), NOTHING.to_vec()));
    assert_eq!(kept(&output)[0][..2], ["s1", "look"]);
    let output = update(&shorter, |report| report["sections"][0] = named(lanes("Send")));
    assert_eq!((lines(&output["document"]), &output["document"]["parts"][0]["stale"], kept(&output)), (2, &json!(false), NOTHING.to_vec()));
    assert_eq!(lost(&output)[0][..2], ["s1", "look"]);
}

/// The slide does not show the title and the subtitle that a diagram has in its data. They are part of its definition all the same: other ones in the report win, and those by hand stay where the
/// report says the same as before. Both are named.
#[test]
fn the_titles_of_a_diagram_are_part_of_its_definition() {
    let example = run(json!({"op": "part_catalog"}))["related"][0]["example"].clone();
    let section = json!({"title": "The way", "layout": "diagram", "part": {"preset": example["preset"], "data": example["data"]}});
    let new = made(json!([section]), Some("trust"));
    let by_hand = |document: &Value, change: &dyn Fn(&mut Value)| {
        let mut spec = document["parts"][0]["spec"].clone();
        change(&mut spec);
        run(json!({"op": "update_part", "document": document, "expected_revision": document["revision"], "slide_id": "s1", "id": "s1-primary", "spec": spec}))["document"].clone()
    };
    let label = |spec: &mut Value| spec["data"]["graph"]["nodes"][0]["label"] = json!("Browser");
    let title = |spec: &mut Value| for at in ["/title", "/data/graph/title"] { *spec.pointer_mut(at).unwrap() = json!("Hand"); };
    let subtitle = |spec: &mut Value| for at in ["/subtitle", "/data/graph/subtitle"] { *spec.pointer_mut(at).unwrap() = json!("Below"); };
    let has = |document: &Value| {
        let (spec, slide) = (&document["parts"][0]["spec"], &slides(document)[0]);
        let own = ["title", "subtitle"].map(|field| spec[field].as_str().unwrap().to_owned());
        assert_eq!(own.each_ref().map(|own| json!(own)), ["title", "subtitle"].map(|field| spec["data"]["graph"][field].clone()));
        let described = slide["review"]["accessibility"]["s1-primary"]["description"].as_str().unwrap();
        assert!(described.starts_with(&format!("{}; {}. ", own[0], own[1])), "{described}");
        let [title, subtitle] = own;
        [title, subtitle, spec["data"]["graph"]["nodes"][0]["label"].as_str().unwrap().to_owned()]
    };
    let [first, below, client] = has(&new);
    let entitled = |report: &mut Value| report["sections"][0]["part"]["data"]["graph"]["title"] = json!("Report");
    let headed = |report: &mut Value| report["sections"][0]["title"] = json!("Our way");
    let sourced = |report: &mut Value| report["sections"][0]["source"] = json!("Another survey");
    for start in [open(&save(&new)), new.clone()] {
        // The report says something else.
        let output = update(&start, entitled);
        assert_eq!((has(&output["document"]), lost(&output), kept(&output)), (["Report", &below, &client].map(str::to_owned), NOTHING.to_vec(), NOTHING.to_vec()));
        let output = update(&by_hand(&start, &label), entitled);
        assert_eq!((has(&output["document"]), lost(&output), kept(&output)), (["Report", &below, &client].map(str::to_owned), vec![["s1", "text", "Browser"]], NOTHING.to_vec()));
        let output = update(&by_hand(&by_hand(&start, &label), &title), entitled);
        assert_eq!((has(&output["document"]), lost(&output), kept(&output)), (["Report", &below, &client].map(str::to_owned), vec![["s1", "content", "Hand"], ["s1", "text", "Browser"]], NOTHING.to_vec()));
        let output = update(&by_hand(&start, &title), entitled);
        assert_eq!((has(&output["document"]), lost(&output), kept(&output)), (["Report", &below, &client].map(str::to_owned), vec![["s1", "content", "Hand"]], NOTHING.to_vec()));
        // It says by now what somebody has written.
        let output = update(&by_hand(&start, &title), |report| report["sections"][0]["part"]["data"]["graph"]["title"] = json!("Hand"));
        assert_eq!((has(&output["document"]), lost(&output), kept(&output)), (["Hand", &below, &client].map(str::to_owned), NOTHING.to_vec(), NOTHING.to_vec()));
        // It says the same as before.
        for change in [&headed as &dyn Fn(&mut Value), &sourced] {
            for (edit, expected, named) in [(&title as &dyn Fn(&mut Value), ["Hand", &below, &client], "Hand"), (&subtitle, [&first, "Below", &client], "Below"), (&label, [&first, &below, "Browser"], "Browser")] {
                let output = update(&by_hand(&start, edit), change);
                assert_eq!((has(&output["document"]), lost(&output), kept(&output)), (expected.map(str::to_owned), NOTHING.to_vec(), vec![["s1", "content", named]]), "{named}");
                assert_eq!(has(&saves(&output["document"])), expected.map(str::to_owned));
            }
        }
        // A description by hand is about what the diagram shows, so it stays under another title.
        let described = run(json!({"op": "apply_operations", "document": start, "expected_revision": start["revision"], "expected_hash": start["hash"], "operations": [{"op": "set_accessibility", "slide_id": "s1", "element_id": "s1-primary", "metadata": {"description": "Said by hand."}}]}))["document"].clone();
        let output = update(&described, entitled);
        assert_eq!((&output["document"]["parts"][0]["spec"]["title"], &slides(&output["document"])[0]["review"]["accessibility"]["s1-primary"]["description"]), (&json!("Report"), &json!("Said by hand.")));
    }
}

/// A diagram with something to click has the title of its section, which is no title of its data: an edit of it stays under another one.
#[test]
fn a_part_that_is_named_after_its_section_keeps_its_edits_under_another_title() {
    let catalog = run(json!({"op": "part_catalog"}));
    let example = catalog["presets"].as_array().unwrap().iter().chain(catalog["related"].as_array().unwrap()).map(|entry| &entry["example"]).find(|example| example["preset"].as_str().unwrap().starts_with("interactive/")).unwrap();
    let start = made(json!([{"title": "The way", "layout": "diagram", "part": {"preset": example["preset"], "data": example["data"]}}]), Some("trust"));
    let mut spec = start["parts"][0]["spec"].clone();
    spec["title"] = json!("Hand");
    let edited = run(json!({"op": "update_part", "document": start, "expected_revision": 0, "slide_id": "s1", "id": start["parts"][0]["element_id"], "spec": spec}))["document"].clone();
    let output = update(&edited, |report| report["sections"][0]["title"] = json!("Our way"));
    assert_eq!((&output["document"]["parts"][0]["spec"]["title"], lost(&output), kept(&output)), (&json!("Hand"), NOTHING.to_vec(), vec![["s1", "content", "Hand"]]));
    let output = update(&start, |report| report["sections"][0]["title"] = json!("Our way"));
    assert_eq!((&output["document"]["parts"][0]["spec"]["title"], lost(&output), kept(&output)), (&json!("Our way"), NOTHING.to_vec(), NOTHING.to_vec()));
}

#[test]
fn a_correction_stays_in_another_design_and_a_title_on_the_slide() {
    for (what, start) in all(&pages(&["One", "Two"])) {
        let output = answer(&written(&start, "s2", "What there is", "Somebody says it otherwise."), json!({"design_preset": "public"}), |_| {}).unwrap_or_else(|error| panic!("{what}: {error}"));
        assert_eq!((lost(&output), kept(&output)), (NOTHING.to_vec(), vec![["s2", "text", "Somebody says it otherwise."]]), "{what}");
        place(&saves(&output["document"]), "s2", "Somebody says it otherwise.");
    }
    // The name of a slide is none of its texts.
    let start = made(pages(&["One", "Two"]), Some("trust"));
    let renamed = run(json!({"op": "edit_slides", "document": start, "expected_revision": 0, "operations": [{"op": "rename", "slide_id": "s2", "title": "By hand"}]}))["document"].clone();
    let output = update(&renamed, |report| report["sections"][1]["body"] = json!(["Another sentence."]));
    assert_eq!(slides(&output["document"])[1]["title"], "By hand");
}

/// Somebody has put a design on the slides that divides a card into other texts, or the other way round. Each name is on its slide once after a change of one card.
#[test]
fn a_slide_in_the_arrangement_of_another_design_is_not_mixed() {
    let start = [["rent", "Rent", "It goes up."], ["power", "Power", "It stays."], ["water", "Water", "It falls."]];
    for [from, to] in [["public", "dynamic"], ["dynamic", "public"], ["trust", "public"]] {
        let start = made(json!([columns(&start)]), Some(from));
        let deck = run(json!({"op": "apply_design_preset", "deck": start["deck"], "preset_id": to, "parts": [], "include_warnings": true}))["deck"].clone();
        let dressed = transact(&start, json!([{"op": "replace", "path": "/deck", "value": deck}]));
        let output = update(&dressed, |report| report["sections"][0]["items"][0]["detail"] = json!("It goes up in May."));
        let said = texts(&output["document"], 0).join(" ");
        for name in ["Rent", "Power", "Water", "It goes up in May.", "It stays.", "It falls."] { assert_eq!(said.matches(name).count(), 1, "{from} {to} {name}: {said}"); }
        // Nobody has moved anything by hand.
        let output = update(&dressed, |report| report["sections"][0]["title"] = json!("Our costs"));
        assert!(lost(&output) == NOTHING && kept(&output) == NOTHING, "{from} {to}: {}", output["issues"]);
    }
}

/// Words that have no room where the report has them by now give way, and are named.
#[test]
fn a_correction_without_room_is_named() {
    let start = made(json!([{"title": "Costs", "layout": "columns", "body": ["Rent goes up.", "Power stays."]}]), Some("trust"));
    let long = "Somebody has written here at length what the rent is for, who has to pay it, and in which month. ".repeat(3);
    for start in [open(&save(&start)), start] {
        let output = update(&written(&start, "s1", "Rent goes up.", long.trim()), |report| report["sections"][0]["body"] = json!(["Rent goes up.", "Power stays.", "Water falls.", "Heat is free."]));
        assert!(lost(&output)[0][1] == "text" && kept(&output) == NOTHING, "{}", output["issues"]);
        place(&saves(&output["document"]), "s1", "Rent goes up.");
    }
}

/// A page that is composed beside the report belongs to nobody but its author: a changed report leaves it as it is, in an opened file too.
#[test]
fn a_composed_page_stays_when_the_report_changes() {
    for (name, document) in all(&pages(&["First", "Second"])) {
        let longer = run(json!({"op": "edit_slides", "document": document, "expected_revision": document["revision"], "operations": [{"op": "insert", "id": "own", "after": ids(&document)[0], "title": "Own"}]}))["document"].clone();
        let spec = json!({"title": "A page of its own", "pattern": {"id": "focus/full"}, "slots": {"primary": {"kind": "steps", "items": [{"label": "Ask"}, {"label": "Check"}]}}});
        let composed = run(json!({"op": "apply_operations", "document": longer, "expected_revision": longer["revision"], "expected_hash": longer["hash"], "operations": [{"op": "compose_slide", "slide_id": "own", "id": "c", "spec": spec}]}))["document"].clone();
        let changed = update(&composed, |report| report["sections"][1]["title"] = json!("Another title"));
        assert_eq!(slides(&changed["document"])[1], slides(&composed)[1], "{name}");
        let read = open(&save(&changed["document"]));
        assert_eq!((ids(&read), &read["parts"][0]["stale"]), (ids(&composed), &json!(false)), "{name}");
    }
}
