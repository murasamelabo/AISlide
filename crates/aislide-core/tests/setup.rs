//! What a new presentation and a changed report get when a design, a theme or a font is named, and when none is. A request with an `id` answers with the finished document.
use aislide_core::{execute_request, package::Package, setup::DEFAULT};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

/// A report without a design, saved by the version in which a report could be made so: a cover, a process, a table and two numbers.
const WITHOUT_DESIGN: &[u8] = include_bytes!("fixtures/report-without-design.pptx");

fn run(request: Value) -> Value { execute_request(request).unwrap_or_else(|error| panic!("{error}")) }

fn refused(request: Value) -> String { execute_request(request).unwrap_err().to_string() }

fn report(sections: Value) -> Value { json!({"title": "Synthetic plan", "subtitle": "", "period": "2026", "source": "Synthetic data", "sections": sections}) }

fn compiled(sections: Value, options: Value) -> Value { json!({"op": "compile", "id": "made", "report": report(sections), "options": options}) }

fn preset_theme(id: &str) -> Value { run(json!({"op": "design_presets"})).as_array().unwrap().iter().find(|preset| preset["id"] == id).unwrap()["design"]["theme"].clone() }

fn open(base64: &Value) -> Value { run(json!({"op": "open_presentation", "id": "opened", "base64": base64}))["document"].clone() }

fn saved(document: &Value) -> Value { open(&run(json!({"op": "export_presentation", "document": document}))["base64"]) }

/// The report of a document after `change`, with `more` in the request.
fn updated(document: &Value, more: Value, change: impl FnOnce(&mut Value)) -> Value {
    let mut report = document["report"].clone();
    change(&mut report);
    let mut request = json!({"op": "update_report", "document": document, "expected_revision": document["revision"], "report": report});
    request.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    request
}

fn all(document: &Value) -> Vec<&Value> { document["deck"]["slides"].as_array().unwrap().iter().flat_map(|slide| slide["elements"].as_array().unwrap()).collect() }

fn table(text: &str) -> Value { json!({"title": "Two rooms", "layout": "table", "rows": [["Room", "Team"], ["A", text]]}) }

fn source(rows: usize) -> Value {
    let cells: String = (1..=rows).map(|row| format!("Region {row},{},{row}\n", row * 3)).collect();
    run(json!({"op": "ingest", "input": {"format": "csv", "name": "synthetic.csv", "base64": STANDARD.encode(format!("Region,Revenue,Costs\n{cells}"))}}))
}

fn data(rows: usize, more: Value) -> Value {
    let mut request = json!({"op": "data_report", "source": source(rows), "mapping": {"title": "Provided values", "period": "Synthetic", "table_index": 0, "category_column": 0, "value_columns": [1, 2], "row_start": 0, "row_count": rows, "chart_kind": "column"}});
    request.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    request
}

#[test]
fn the_texts_of_a_new_report_are_measured_in_the_font_that_is_named() {
    // Narrow letters, which are as wide as all others in a typewriter font.
    let title = "ill ".repeat(24).trim().to_owned();
    let sections = json!([{"title": title, "layout": "columns", "body": ["One", "Two"]}]);
    run(compiled(sections.clone(), json!({"design_preset": "trust"})));
    let error = refused(compiled(sections, json!({"design_preset": "trust", "font_family": "Courier New"})));
    assert!(error.contains("report.sections[0].title is too long for the trust design"), "{error}");
}

#[test]
fn a_new_report_gets_the_theme_and_then_the_font() {
    let mut theme = preset_theme("pop");
    theme["name"] = json!("Synthetic company");
    // On this accent color white words cannot be read.
    theme["colors"]["accent1"] = json!("FFD100");
    let sections = json!([{"title": "Where we are", "layout": "section"}, table("North")]);
    let document = run(compiled(sections.clone(), json!({"design_preset": "dynamic", "theme": theme, "font_family": "Yu Gothic"})))["document"].clone();
    let own = &document["deck"]["design"];
    assert_eq!((&own["masters"][0]["name"], &own["theme"]["colors"], &own["theme"]["fonts"]["major"], &own["theme"]["fonts"]["minor"]), (&json!("Bold momentum"), &theme["colors"], &json!("Yu Gothic"), &json!("Yu Gothic")));
    let words = |document: &Value| all(document).iter().filter(|element| element["type"] == "table").flat_map(|table| table["format"]["cells"].as_array().unwrap().clone()).filter(|cell| cell["row"] == 0).map(|cell| cell["style"]["text_style"]["color"].clone()).collect::<Vec<_>>();
    let usual = run(compiled(sections.clone(), json!({"design_preset": "dynamic"})))["document"].clone();
    assert_ne!(words(&document), words(&usual), "the header stands on the accent color and has another ink there");
    // The fixed layouts have a theme too.
    if DEFAULT.is_none() {
        let plain = run(compiled(json!([table("North")]), json!({"theme": theme})))["document"].clone();
        assert_eq!((&plain["deck"]["design"]["masters"][0]["id"], &plain["deck"]["design"]["theme"]["name"]), (&json!("master-1"), &json!("Synthetic company")));
        assert!(all(&plain).iter().any(|element| element["fill"] == "@accent1"));
    }
    assert!(refused(compiled(json!([table("North")]), json!({"font_family": " "}))).contains("font_family"));
    assert!(refused(compiled(json!([table("North")]), json!({"theme": {"name": "x", "colors": {}, "fonts": theme["fonts"]}}))).contains("twelve"));
    assert!(refused(compiled(json!([table("North")]), json!({"color": "FFD100"}))).contains("unknown field"));
}

#[test]
fn only_an_empty_presentation_can_have_the_plain_design() {
    let empty = |setup: Value| run(json!({"op": "create_presentation", "id": "empty", "title": "Empty", "setup": setup}));
    let plain = empty(json!({"design_preset": "none"}));
    assert_eq!((&plain["deck"]["design"]["masters"][0]["elements"], &plain["deck"]["slides"][0]["elements"], &plain["deck"]["slides"][0]["layout_id"]), (&json!([]), &json!([]), &json!("blank")));
    assert_eq!(empty(json!({"design_preset": "none", "font_family": "Yu Gothic"}))["deck"]["design"]["theme"]["fonts"]["major"], "Yu Gothic");
    if DEFAULT.is_none() { assert_eq!(empty(json!({})), plain); }
    assert!(refused(compiled(json!([table("North")]), json!({"design_preset": "none"}))).contains("design preset none not found"));
}

#[test]
fn the_preset_of_a_new_deck_is_marked_in_the_list() {
    let presets = run(json!({"op": "design_presets"}));
    let marked: Vec<&str> = presets.as_array().unwrap().iter().filter(|preset| preset.get("default").is_some()).map(|preset| preset["id"].as_str().unwrap()).collect();
    assert_eq!(marked, DEFAULT.into_iter().collect::<Vec<_>>());
}

#[test]
fn with_an_id_a_new_report_is_a_document() {
    let steps: Value = (1..=3).map(|step| json!({"label": format!("Step {step}"), "detail": "What happens there"})).collect();
    let sections = json!([{"title": "Plan", "layout": "cover"}, {"title": "The way", "layout": "diagram", "part": {"preset": "vertical-flow/rail", "data": {"kind": "rail_steps", "steps": steps}}}]);
    let request = compiled(sections, json!({"design_preset": "trust"}));
    let answer = run(request.clone());
    let mut without = request;
    without.as_object_mut().unwrap().remove("id");
    let pieces = run(without);
    let document = run(json!({"op": "new_document", "id": "made", "deck": pieces["deck"], "report": pieces["report"], "parts": pieces["parts"]}));
    assert_eq!(answer, json!({"document": document, "issues": pieces["issues"]}));
    assert_eq!((&document["parts"][0]["spec"]["preset"], &document["parts"][0]["stale"]), (&json!("vertical-flow/rail"), &json!(false)));
}

#[test]
fn a_value_of_a_data_report_is_linked_to_the_element_that_shows_it() {
    for design in [None, Some("public"), Some("minimal"), Some("stylish"), Some("pop"), Some("dynamic"), Some("trust"), Some("luxury")] {
        for rows in [3, 14] {
            let options = json!({"design_preset": design});
            let answer = run(data(rows, json!({"id": "made", "options": options})));
            let document = &answer["document"];
            let links = document["bindings"].as_array().unwrap();
            assert_eq!(links.len(), 4 * 3 * rows, "{design:?}: three charts and the tables show each cell");
            assert!(links.iter().all(|link| link["stale"] == false), "{design:?}");
            let shown = |link: &Value| document["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == link["slide_id"]).unwrap()["elements"].as_array().unwrap().iter().find(|element| element["id"] == link["element_id"]).unwrap()["type"].clone();
            assert!(links.iter().all(|link| shown(link) == if link["field"].as_str().unwrap().starts_with("/rows/") { "table" } else { "chart" }), "{design:?}");
            assert_eq!((&document["sources"][0]["name"], document["report"]["sections"].as_array().unwrap().len()), (&json!("synthetic.csv"), 12));
            // Without an `id` the answer has what `new_document` makes the document from.
            let pieces = run(data(rows, json!({"options": options})));
            assert_eq!((&pieces["bindings"], &pieces["compiled"]["issues"]), (&document["bindings"], &answer["issues"]));
        }
    }
}

#[test]
fn a_report_that_is_changed_gets_another_theme_or_font_with_all_its_slides() {
    let sections = json!([{"title": "Where we are", "layout": "section"}, table("North")]);
    let new = run(compiled(sections, json!({"design_preset": "trust"})))["document"].clone();
    let new = run(json!({"op": "edit_slides", "document": new, "expected_revision": 0, "operations": [{"op": "insert", "id": "own", "title": "Added by hand", "layout_id": "preset-title-content"}]}))["document"].clone();
    for document in [saved(&new), new] {
        let theme = preset_theme("pop");
        let same = |more: Value| run(updated(&document, more, |_| ()));
        let output = same(json!({"theme": theme}));
        assert_eq!((&output["slides"]["remade"], &output["slides"]["own"]), (&json!(["s1", "s2"]), &json!(["own"])));
        assert_eq!((&output["document"]["deck"]["design"]["theme"]["colors"], &output["document"]["deck"]["design"]["masters"][0]["name"]), (&theme["colors"], &json!("Trusted report")));
        assert_eq!(saved(&output["document"])["deck"]["design"]["theme"]["colors"], theme["colors"]);
        assert_eq!(same(json!({"font_family": "Yu Gothic"}))["document"]["deck"]["design"]["theme"]["fonts"]["minor"], "Yu Gothic");
        // What the deck has already changes nothing.
        let kept = same(json!({"design_preset": "trust", "theme": document["deck"]["design"]["theme"]}));
        assert_eq!((&kept["slides"]["kept"], &kept["document"]["hash"]), (&json!(["s1", "s2"]), &document["hash"]));
        // Another design brings its own theme, unless one is named.
        let theme_with = |more: Value| same(more)["document"]["deck"]["design"]["theme"]["colors"]["accent1"].clone();
        assert_eq!(theme_with(json!({"design_preset": "pop"})), theme["colors"]["accent1"]);
        assert_eq!(theme_with(json!({"design_preset": "pop", "theme": document["deck"]["design"]["theme"]})), document["deck"]["design"]["theme"]["colors"]["accent1"]);
    }
}

/// What `apply_design_preset`, or `apply_theme` with this theme, makes of the deck of a document: `{deck,warnings}`.
fn redesigned(document: &Value, preset: Option<&str>, theme: Option<&Value>) -> Value {
    let mut request = json!({"deck": document["deck"], "origin": document.get("origin"), "parts": document.get("parts").unwrap_or(&json!([])), "include_warnings": true});
    let change = preset.map_or_else(|| json!({"op": "apply_theme", "theme": theme}), |preset| json!({"op": "apply_design_preset", "preset_id": preset}));
    request.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    run(request)
}

/// The warnings of a redesign as the issues that `update_report` makes of them, but for what is of the report.
fn told(document: &Value, answer: &Value, of_report: impl Fn(&str, &str) -> bool) -> Vec<String> {
    answer["warnings"].as_array().unwrap().iter().filter_map(|warning| {
        let slide = document["deck"]["slides"][warning["page_index"].as_u64().unwrap() as usize]["id"].as_str().unwrap();
        let element = warning["element_id"].as_str().unwrap();
        (!of_report(slide, element)).then(|| format!("{} slide_id {slide}, element {element}: {}", warning["code"].as_str().unwrap(), warning["message"].as_str().unwrap()))
    }).collect()
}

fn preset_issues(output: &Value) -> Vec<String> {
    output["issues"].as_array().unwrap().iter().filter(|issue| issue["code"].as_str().unwrap().starts_with("PRESET_")).map(|issue| format!("{} {}", issue["code"].as_str().unwrap(), issue["message"].as_str().unwrap())).collect()
}

fn duplicated(document: &Value, slide: &str) -> (Value, String) {
    let next = run(json!({"op": "edit_slides", "document": document, "expected_revision": document["revision"], "operations": [{"op": "duplicate", "slide_id": slide}]}))["document"].clone();
    let ids = |document: &Value| document["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let copy = ids(&next).into_iter().find(|id| !ids(document).contains(id)).unwrap();
    (next, copy)
}

fn on<'a>(deck: &'a Value, slide: &str) -> &'a Vec<Value> { deck["slides"].as_array().unwrap().iter().find(|entry| entry["id"] == slide).unwrap()["elements"].as_array().unwrap() }

/// On a slide that somebody has added all is theirs, and on one of the report what they have drawn there.
#[test]
fn what_somebody_has_made_gets_what_a_change_of_the_design_alone_gives_it() {
    let mut bright = preset_theme("pop");
    // Neither white words on this accent color nor words of this color on white can be read.
    bright["colors"]["accent1"] = json!("FFD100");
    let metrics = json!({"title": "Numbers", "layout": "metrics", "metrics": [{"label": "Rooms", "value": "12"}, {"label": "Teams", "value": "4"}]});
    let table = json!({"type": "table", "id": "own-table", "x": 700, "y": 480, "width": 400, "height": 80, "rows": [["Room", "Team"], ["A", "North"]], "font_size": 16});
    let text = json!({"type": "text", "id": "free", "x": 100, "y": 480, "width": 500, "height": 100, "text": "ill till fill bill ".repeat(16).trim(), "font_size": 20, "color": "@dk1", "bold": false, "format": {"font_family": "@minor"}});
    let drawn = |element: &Value| ["free", "own-table"].contains(&element["id"].as_str().unwrap());
    for preset in ["trust", "minimal"] {
        let (new, copy) = duplicated(&run(compiled(json!([metrics]), json!({"design_preset": preset})))["document"], "s1");
        let add = |slide: &str| json!({"op": "add_elements", "slide_id": slide, "elements": [text, table]});
        let new = run(json!({"op": "apply_operations", "document": new, "expected_revision": new["revision"], "expected_hash": new["hash"], "operations": [add("s1"), add(&copy)]}))["document"].clone();
        for (opened, document) in [(true, saved(&new)), (false, new)] {
            let mut wide = document["deck"]["design"]["theme"].clone();
            for slot in ["major", "minor", "east_asian", "complex_script"] { wide["fonts"][slot] = json!("Courier New"); }
            for (more, alone) in [
                (json!({"theme": bright}), redesigned(&document, None, Some(&bright))),
                (json!({"font_family": "Courier New"}), redesigned(&document, None, Some(&wide))),
                (json!({"design_preset": "pop"}), redesigned(&document, Some("pop"), None)),
            ] {
                let what = format!("{preset}, opened: {opened}, {:?}", more.as_object().unwrap().keys());
                let output = run(updated(&document, more.clone(), |_| ()));
                let deck = &output["document"]["deck"];
                assert_eq!(on(deck, &copy), on(&alone["deck"], &copy), "{what}");
                let hand = |deck: &Value| on(deck, "s1").iter().filter(|element| drawn(element)).cloned().collect::<Vec<_>>();
                assert_eq!((hand(deck).len(), hand(deck)), (2, hand(&alone["deck"])), "{what}");
                let issues = preset_issues(&output);
                assert_eq!(issues, told(&document, &alone, |slide, element| slide == "s1" && !["free", "own-table"].contains(&element)), "{what}");
                let wide = more.get("font_family").is_some();
                for slide in ["s1", copy.as_str()] { assert_eq!(issues.iter().any(|issue| issue.starts_with(&format!("PRESET_TEXT_OVERFLOW slide_id {slide}, element free: "))), wide, "{what}: {issues:?}"); }
                if more.get("theme").is_some() {
                    let inks = |slide: &str| on(deck, slide).iter().filter(|element| element["id"].as_str().unwrap().ends_with("value")).map(|element| element["color"].clone()).collect::<Vec<_>>();
                    assert_eq!((inks(&copy), inks("s1")), (vec![json!("@dk1"); 2], vec![json!("@dk1"); 2]), "{what}");
                }
            }
        }
    }
}

/// A table of the report to which somebody has given a row stays as a whole, and its header can be read on the new accent color.
#[test]
fn what_stays_of_the_report_as_somebody_has_left_it_gets_the_colors_of_another_theme() {
    let mut bright = preset_theme("pop");
    bright["colors"]["accent1"] = json!("FFD100");
    let new = run(compiled(json!([table("North")]), json!({"design_preset": "trust"})))["document"].clone();
    let own = |document: &Value| all(document).into_iter().find(|element| element["type"] == "table").unwrap().clone();
    let at = all(&new).iter().position(|element| element["type"] == "table").unwrap();
    let row = json!([{"op": "add", "path": format!("/deck/slides/0/elements/{at}/rows/-"), "value": ["B", "South"]}]);
    let new = run(json!({"op": "transaction", "document": new, "transaction": {"expected_revision": 0, "expected_hash": new["hash"], "operations": row}}))["document"].clone();
    for document in [saved(&new), new] {
        let output = run(updated(&document, json!({"theme": bright}), |_| ()));
        let now = own(&output["document"]);
        assert_eq!((&output["kept_edits"][0]["what"], &now["rows"][2]), (&json!("content"), &json!(["B", "South"])));
        assert_eq!(now, redesigned(&document, None, Some(&bright))["deck"]["slides"][0]["elements"][at]);
        assert!(now["format"]["cells"].as_array().unwrap().iter().filter(|cell| cell["row"] == 0).all(|cell| cell["style"]["text_style"]["color"] == "@dk1"), "{now}");
    }
}

#[test]
fn a_text_that_is_smaller_in_another_design_and_has_no_room_in_the_font_that_is_named_with_it_is_told_as_both() {
    let title = "全社の問い合わせ対応を一つの窓口にまとめ、回答までの時間を半分に減らして、担当者が利用者と話す時間を増やすための三年間 till fill bill ill";
    let (document, copy) = duplicated(&run(compiled(json!([{"title": title, "layout": "cover"}]), json!({"design_preset": "trust"})))["document"], "s1");
    let codes = |more: Value| preset_issues(&run(updated(&document, more, |report| report["sections"][0]["title"] = json!("Short")))).iter().map(|issue| { assert!(issue.contains(&format!("slide_id {copy}, element s1-title: ")), "{issue}"); issue.split(' ').next().unwrap().to_owned() }).collect::<Vec<_>>();
    assert_eq!(codes(json!({"design_preset": "dynamic"})), ["PRESET_TEXT_REDUCED"]);
    assert_eq!(codes(json!({"design_preset": "dynamic", "font_family": "Courier New"})), ["PRESET_TEXT_REDUCED", "PRESET_TEXT_OVERFLOW"]);
}

/// An equation is more than AISlide can write anew. Its table keeps the look that it has, on a slide that somebody has added and on one of the report.
#[test]
fn something_of_powerpoint_that_somebody_has_added_does_not_stop_another_theme() {
    let mut bright = preset_theme("pop");
    bright["colors"]["accent1"] = json!("FFD100");
    let (new, copy) = duplicated(&run(compiled(json!([table("North"), {"title": "Say", "layout": "statement", "body": ["Synthetic."]}]), json!({"design_preset": "dynamic"})))["document"], "s1");
    let drawn = json!({"type": "table", "id": "own-table", "x": 100, "y": 560, "width": 400, "height": 80, "rows": [["Room", "Team"], ["A", "North"]], "font_size": 16});
    let new = run(json!({"op": "apply_operations", "document": new, "expected_revision": new["revision"], "expected_hash": new["hash"], "operations": [{"op": "add_elements", "slide_id": "s2", "elements": [drawn]}]}))["document"].clone();
    let mut package = Package::open(STANDARD.decode(run(json!({"op": "export_presentation", "document": new}))["base64"].as_str().unwrap()).unwrap()).unwrap();
    for part in ["ppt/slides/slide2.xml", "ppt/slides/slide3.xml"] {
        let xml = package.text(part).unwrap().to_owned();
        let at = xml.find("<a:tbl>").unwrap();
        let at = at + xml[at..].find("</a:r>").unwrap() + "</a:r>".len();
        let equation = r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"/></a14:m>"#;
        package.replace_part(part, format!("{}{equation}{}", &xml[..at], &xml[at..]).into_bytes()).unwrap();
    }
    let document = open(&json!(STANDARD.encode(package.save().unwrap())));
    let output = run(updated(&document, json!({"theme": bright}), |_| ()));
    let kept = preset_issues(&output);
    let places = [(copy.as_str(), "s1-primary"), ("s2", "own-table")];
    assert!(kept.len() == 2 && kept.iter().zip(places).all(|(issue, (slide, element))| issue.starts_with(&format!("PRESET_TEXT_KEPT slide_id {slide}, element {element}: "))), "{kept:?}");
    let same = |document: &Value| places.map(|(slide, element)| on(&document["deck"], slide).iter().find(|entry| entry["id"] == element).unwrap()["format"].clone());
    assert_eq!(same(&output["document"]), same(&document));
    saved(&output["document"]);
}

#[test]
fn a_file_with_a_report_from_before_the_designs_opens_and_can_be_edited() {
    let document = open(&json!(STANDARD.encode(WITHOUT_DESIGN)));
    let slides = document["deck"]["slides"].as_array().unwrap();
    assert_eq!((slides.len(), &document["deck"]["design"]["masters"][0]["id"]), (4, &json!("master-1")));
    assert!(document["report"]["sections"].as_array().unwrap().iter().map(|section| &section["id"]).eq(slides.iter().map(|slide| &slide["id"])));
    let words = |document: &Value| document["deck"]["slides"][1]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "title").unwrap()["text"].clone();
    let edited = run(json!({"op": "replace_text_content", "document": document, "expected_revision": 0, "slide_id": "s2", "id": "title", "text": "How the morning goes"}))["document"].clone();
    let again = saved(&edited);
    assert_eq!((words(&again), &again["deck"]["slides"][0]["elements"]), (json!("How the morning goes"), &document["deck"]["slides"][0]["elements"]));

    // Its report can be changed in its own arrangement.
    let retitle = |report: &mut Value| report["sections"][3]["title"] = json!("What the day costs");
    if DEFAULT.is_none() {
        let output = run(updated(&document, json!({}), retitle));
        assert_eq!((&output["slides"]["remade"], &output["slides"]["kept"]), (&json!(["s4"]), &json!(["s1", "s2", "s3"])));
        assert_eq!(saved(&output["document"])["deck"]["slides"][3]["title"], "What the day costs");
    }
    // The boxes of the process stand in a group of the file, from which nothing can be taken out.
    let error = refused(updated(&document, json!({"design_preset": "trust"}), retitle));
    assert!(error.contains("REPORT_SLIDES_HELD") && error.contains("s2"), "{error}");
    // As a new presentation the same report gets the design, once it is without the IDs that it has got in this one.
    let mut report = document["report"].clone();
    for section in report["sections"].as_array_mut().unwrap() {
        section.as_object_mut().unwrap().remove("id");
        for metric in section["metrics"].as_array_mut().into_iter().flatten() { metric.as_object_mut().unwrap().remove("id"); }
    }
    let anew = run(json!({"op": "compile", "id": "anew", "report": report, "options": {"design_preset": "trust"}}));
    assert_eq!(anew["document"]["deck"]["design"]["masters"][0]["id"], "preset-master");
}
