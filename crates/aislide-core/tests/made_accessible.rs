//! What the core says to somebody who does not see a slide that it has made, and what a report without a design says about texts without room.
use aislide_core::execute_request;
use serde_json::{json, Value};

const DESIGNS: [Option<&str>; 3] = [None, Some("trust"), Some("dynamic")];

fn run(request: Value) -> Value { execute_request(request).unwrap_or_else(|error| panic!("{error}")) }

fn made(sections: &Value, design: Option<&str>) -> Value {
    let report = json!({"title": "Synthetic shop", "subtitle": "", "period": "2026", "source": "Synthetic data", "sections": sections});
    let compiled = run(json!({"op": "compile", "report": report, "options": {"design_preset": design}}));
    run(json!({"op": "new_document", "id": "shop", "deck": compiled["deck"], "report": compiled["report"], "parts": compiled.get("parts").cloned().unwrap_or(json!([]))}))
}

fn reopened(document: &Value) -> Value {
    let saved = run(json!({"op": "export_presentation", "document": document}));
    run(json!({"op": "open_presentation", "id": "shop", "base64": saved["base64"]}))["document"].clone()
}

/// The answer to the report of a document after `change`.
fn update(document: &Value, change: impl FnOnce(&mut Value)) -> Value {
    let mut report = document["report"].clone();
    change(&mut report);
    run(json!({"op": "update_report", "document": document, "expected_revision": document["revision"], "report": report}))
}

fn steps(document: &Value, operations: Value) -> Value {
    run(json!({"op": "apply_operations", "document": document, "expected_revision": document["revision"], "expected_hash": document["hash"], "operations": operations}))["document"].clone()
}

fn step(document: &Value, operation: Value) -> Value { steps(document, json!([operation])) }

/// The first element of this kind on a slide.
fn element(document: &Value, slide: usize, kind: &str) -> Value {
    document["deck"]["slides"][slide]["elements"].as_array().unwrap().iter().find(|element| element["type"] == kind).unwrap_or_else(|| panic!("no {kind} on slide {slide}")).clone()
}

/// What is set for the first element of this kind.
fn said(document: &Value, slide: usize, kind: &str) -> Value {
    document["deck"]["slides"][slide]["review"]["accessibility"][element(document, slide, kind)["id"].as_str().unwrap()].clone()
}

fn core(title: &str, description: &str) -> Value { json!({"title": title, "description": description, "generated": true}) }

fn findings(document: &Value) -> Vec<String> {
    let found = run(json!({"op": "check_accessibility", "document": document}));
    found["issues"].as_array().unwrap().iter().map(|issue| issue["code"].as_str().unwrap().to_owned()).filter(|code| code.ends_with("_alt_missing") || code.starts_with("table_")).collect()
}

/// The chart of the sales with this number for the second month.
fn sales(second: f64) -> Value { json!({"title": "Sales go up", "layout": "chart", "chart": {"kind": "column", "categories": ["May", "June"], "series": [{"name": "Shops", "values": [4.5, second]}]}}) }

/// A chart, a table, and the steps of a process, which are one group without a design. With one a graph comes behind them.
fn sections(design: Option<&str>) -> Value {
    let mut sections = json!([sales(7.0), {"title": "Hours", "layout": "table", "rows": [["Team", "Hours"], ["Sales", "12"]]}, {"title": "How it goes", "layout": "process", "body": ["Ask", "Decide"]}]);
    if design.is_some() {
        sections.as_array_mut().unwrap().push(json!({"title": "The way", "layout": "diagram", "graph": {"nodes": [{"id": "a", "label": "Reader"}, {"id": "b", "label": "Index"}], "edges": [{"id": "e", "source": "a", "target": "b", "label": "asks"}]}}));
    }
    sections
}

#[test]
fn a_new_report_describes_its_charts_and_diagrams_and_names_the_headers_of_its_tables() {
    for design in DESIGNS {
        let new = made(&sections(design), design);
        for document in [&new, &reopened(&new)] {
            assert_eq!(findings(document), Vec::<String>::new(), "{design:?}");
            assert_eq!(said(document, 0, "chart"), core("Sales go up", "Sales go up. Shops: May = 4.5; June = 7"), "{design:?}");
            assert_eq!(document["deck"]["slides"][1]["review"]["table_headers"], json!({element(document, 1, "table")["id"].as_str().unwrap(): "first_row"}), "{design:?}");
            if design.is_none() { assert_eq!(said(document, 2, "group"), core("How it goes", "How it goes. Labels: Ask; Decide")); continue; }
            let way = said(document, 3, "group");
            let words = way["description"].as_str().unwrap();
            assert!(way["generated"] == true && way["title"] == "The way" && words.starts_with("The way. Labels: Reader; Index") && words.ends_with(". Connections: Reader -> Index (asks)"), "{design:?}: {way}");
        }
        // The same report changes nothing, in the new presentation and in its file.
        for document in [&new, &reopened(&new)] { assert_eq!(update(document, |_| {})["document"]["hash"], document["hash"], "{design:?}"); }
    }
}

#[test]
fn a_description_is_in_the_language_of_its_slide() {
    let japanese = json!({"title": "売り上げの\n移り変わり", "layout": "chart", "chart": {"kind": "column", "categories": ["5月", "6月"], "series": [{"name": "店舗", "values": [4.5, 7.0]}]}});
    for design in [None, Some("trust")] {
        let new = made(&json!([japanese, sales(7.0)]), design);
        for document in [&new, &reopened(&new)] {
            assert_eq!(said(document, 0, "chart"), core("売り上げの 移り変わり", "売り上げの 移り変わり。店舗：5月 = 4.5、6月 = 7。"), "{design:?}");
            assert_eq!(said(document, 1, "chart")["description"], "Sales go up. Shops: May = 4.5; June = 7", "{design:?}");
        }
    }
}

/// The description says what the slide shows, whoever has changed that, until somebody writes another one.
#[test]
fn a_description_of_the_core_follows_what_it_is_about() {
    for design in DESIGNS {
        let new = made(&sections(design), design);
        for document in [&new, &reopened(&new)] {
            let output = update(document, |report| report["sections"][0]["chart"]["series"][0]["values"][1] = json!(8.0));
            assert_eq!(output["slides"]["remade"], json!(["s1"]), "{design:?}");
            assert!(["SLIDE_REVIEW", "SLIDE_EDITS"].iter().all(|code| !output["issues"].to_string().contains(code)), "{design:?}: {}", output["issues"]);
            assert_eq!(said(&output["document"], 0, "chart"), core("Sales go up", "Sales go up. Shops: May = 4.5; June = 8"), "{design:?}");
        }

        // A number that somebody has corrected on the slide stays when the slide gets another title, and both are in the description.
        let chart = element(&new, 0, "chart");
        let mut series = chart["series"].clone();
        series[0]["values"][1] = json!(9.0);
        let edited = step(&new, json!({"op": "update_chart", "slide_id": "s1", "id": chart["id"], "series": series}));
        assert_eq!(said(&edited, 0, "chart"), core("Sales go up", "Sales go up. Shops: May = 4.5; June = 9"), "{design:?}");
        let output = update(&edited, |report| report["sections"][0]["title"] = json!("Sales"));
        assert_eq!(output["kept_edits"].as_array().map(Vec::len), Some(1), "{design:?}: {}", output["issues"]);
        assert_eq!(said(&output["document"], 0, "chart"), core("Sales", "Sales. Shops: May = 4.5; June = 9"), "{design:?}");

        // What somebody has set stays, on the chart and on the table.
        let own = json!({"title": "By hand", "description": "Twice as much in June"});
        let set = step(&step(&new, json!({"op": "set_accessibility", "slide_id": "s1", "element_id": chart["id"], "metadata": own})), json!({"op": "set_table_headers", "slide_id": "s2", "element_id": element(&new, 1, "table")["id"], "policy": "both"}));
        for document in [&set, &reopened(&set)] {
            let output = update(document, |report| { report["sections"][0]["title"] = json!("Sales"); report["sections"][1]["title"] = json!("Hours per week"); });
            let after = &output["document"];
            assert_eq!((said(after, 0, "chart"), &after["deck"]["slides"][1]["review"]["table_headers"]), (own.clone(), &json!({element(after, 1, "table")["id"].as_str().unwrap(): "both"})), "{design:?}");
        }
    }
}

/// Somebody who detaches a diagram has its drawing as before, and hears as much about it.
#[test]
fn a_detached_diagram_keeps_what_its_definition_said() {
    for design in ["trust", "dynamic"] {
        let new = made(&sections(Some(design)), Some(design));
        let way = said(&new, 3, "group");
        assert!(way["description"].as_str().unwrap().ends_with(". Connections: Reader -> Index (asks)"), "{design}: {way}");
        let detached = run(json!({"op": "detach_part", "document": new, "expected_revision": 0, "slide_id": "s4", "id": element(&new, 3, "group")["id"]}))["document"].clone();
        assert_eq!((said(&detached, 3, "group"), &detached["deck"]), (way.clone(), &new["deck"]), "{design}");
        let noted = step(&detached, json!({"op": "update_notes", "slide_id": "s4", "notes": "Say it twice"}));
        assert_eq!(said(&noted, 3, "group"), way, "{design}");
        let output = update(&detached, |report| report["sections"][3]["title"] = json!("Another way"));
        assert_eq!(said(&output["document"], 3, "group"), core("Another way", &way["description"].as_str().unwrap().replace("The way", "Another way")), "{design}");
    }
}

/// The connections of a diagram name its nodes and lines as the drawing does, also where somebody has written another label there.
#[test]
fn a_label_written_into_a_diagram_is_in_its_connections_too() {
    let graph = json!({"nodes": [{"id": "a", "label": "Reader"}, {"id": "b", "label": "Index", "detail": "Finds a book"}], "edges": [{"id": "e", "source": "a", "target": "b", "label": "asks"}]});
    let new = made(&json!([{"title": "The way", "layout": "diagram", "graph": graph}]), Some("trust"));
    let part = element(&new, 0, "group");
    let node = part["children"].as_array().unwrap().iter().find(|child| child["text"].as_str().is_some_and(|text| text.starts_with("Index"))).unwrap();
    let mut paragraphs = node["format"]["paragraphs"].clone();
    paragraphs[0]["runs"][0]["text"] = json!("Shelf");
    let edited = step(&new, json!({"op": "set_rich_text", "slide_id": "s1", "id": node["id"], "paragraphs": paragraphs}));
    let words = said(&edited, 0, "group");
    let text = words["description"].as_str().unwrap();
    assert!(words["generated"] == true && text.contains("Shelf Finds a book") && !text.contains("Index") && text.ends_with(". Connections: Reader -> Shelf (asks)"), "{words}");
}

/// The corner above the names of the rows is often empty. A column without a header is told.
#[test]
fn an_empty_corner_of_a_table_is_no_finding() {
    for design in DESIGNS {
        for (head, found) in [(["", "2025"], vec![]), (["Team", ""], vec!["table_declared_header_empty".to_owned()]), (["", ""], vec!["table_declared_header_empty".to_owned()])] {
            let new = made(&json!([{"title": "Sales", "layout": "table", "rows": [head, ["Sales", "3"]]}]), design);
            assert_eq!(new["deck"]["slides"][0]["review"]["table_headers"], json!({element(&new, 0, "table")["id"].as_str().unwrap(): "first_row"}), "{design:?} {head:?}");
            assert_eq!(findings(&new), found, "{design:?} {head:?}");
        }
    }
}

/// What a call composes and changes at once is described as it is in the end.
#[test]
fn a_slide_that_is_composed_and_changed_in_one_call_is_described_as_it_ends_up() {
    let document = run(json!({"op": "create_presentation", "id": "composed", "title": "Synthetic"}));
    let chart = json!({"kind": "chart", "chart": sales(7.0)["chart"]});
    let compose = json!({"op": "compose_slide", "slide_id": "slide-1", "id": "c", "spec": {"title": "Sales go up", "pattern": {"id": "split/1-1"}, "slots": {"left": chart, "right": {"kind": "table", "rows": [["Team", "Hours"], ["Sales", "12"]]}}}});
    let composed = step(&document, compose.clone());
    let drawn = element(&composed, 0, "chart");
    let change = |second: f64| {
        let mut series = drawn["series"].clone();
        series[0]["values"][1] = json!(second);
        json!({"op": "update_chart", "slide_id": "slide-1", "id": drawn["id"], "series": series})
    };
    let both = steps(&document, json!([compose, change(9.0)]));
    assert_eq!(said(&both, 0, "chart"), core("Sales go up", "Sales go up. Shops: May = 4.5; June = 9"));
    assert_eq!(said(&step(&both, change(10.0)), 0, "chart"), core("Sales go up", "Sales go up. Shops: May = 4.5; June = 10"));
    let own = json!({"op": "set_accessibility", "slide_id": "slide-1", "element_id": drawn["id"], "metadata": {"title": "By hand", "description": "Twice as much in June"}});
    assert_eq!(said(&steps(&document, json!([compose, own, change(9.0)])), 0, "chart"), own["metadata"]);
}

#[test]
fn a_composed_slide_describes_its_diagrams_as_well() {
    let document = run(json!({"op": "create_presentation", "id": "composed", "title": "Synthetic"}));
    let graph = json!({"kind": "graph", "input": {"version": 1, "title": "", "show_title": false, "nodes": [{"id": "a", "label": "Reader"}, {"id": "b", "label": "Index"}], "edges": [{"id": "e", "source": "a", "target": "b", "label": "asks"}]}});
    let table = json!({"kind": "table", "rows": [["Team", "Hours"], ["Sales", "12"]]});
    for (spec, headers) in [
        (json!({"title": "The way", "blocks": [graph]}), 0),
        (json!({"title": "The way", "pattern": {"id": "split/1-1"}, "slots": {"left": graph, "right": table}}), 1),
    ] {
        let composed = step(&document, json!({"op": "compose_slide", "slide_id": "slide-1", "id": "c", "spec": spec}));
        assert_eq!(findings(&composed), Vec::<String>::new(), "{spec}");
        let part = composed["parts"][0].clone();
        assert!(said(&composed, 0, "group")["description"].as_str().unwrap().starts_with("The way. Labels: Reader; Index"), "{spec}");
        assert_eq!(composed["deck"]["slides"][0]["review"]["table_headers"].as_object().map_or(0, |headers| headers.len()), headers, "{spec}");
        // The diagram takes its description along when its definition changes, also from a file.
        for document in [&composed, &reopened(&composed)] {
            let mut definition = part["spec"].clone();
            definition["data"]["graph"]["nodes"][1]["label"] = json!("Shelf");
            let changed = step(document, json!({"op": "update_part", "slide_id": document["deck"]["slides"][0]["id"], "id": part["element_id"], "spec": definition}));
            let words = said(&changed, 0, "group");
            assert!(words["generated"] == true && words["description"].as_str().unwrap().ends_with(". Connections: Reader -> Shelf (asks)"), "{spec}: {words}");
        }
    }
}

/// The messages of an answer about texts without room.
fn cramped(output: &Value) -> Vec<&str> { output["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "TEXT_OVERFLOW").map(|issue| issue["message"].as_str().unwrap()).collect() }

#[test]
fn a_report_without_a_design_names_the_texts_without_room() {
    let long = "what a team has to do before it can open a new shop ".repeat(4);
    let mut rows = vec![["Team".to_owned(), "Hours".to_owned()], ["Sales".to_owned(), long[..150].to_owned()]];
    rows.extend((1..10).map(|number| [format!("Team {number}"), "12".to_owned()]));
    let sections = json!([
        {"title": "WWWW ".repeat(19).trim(), "layout": "columns", "body": ["Short", long.trim(), "Short too", "The last one"]},
        {"title": "Hours", "layout": "table", "rows": rows},
        {"title": "Yes", "layout": "statement", "body": ["We start in May."]}
    ]);
    let report = |sections: &Value| json!({"title": "Synthetic shop", "subtitle": "", "period": "2026", "source": "Synthetic data", "sections": sections});
    let output = run(json!({"op": "compile", "report": report(&sections)}));
    let told = cramped(&output);
    let fields: Vec<&str> = told.iter().map(|message| message.split(" has no room").next().unwrap()).collect();
    assert_eq!(fields, ["report.sections[0].title", "report.sections[0].body[1]", "report.sections[1].rows[1][1]"], "{told:?}");
    assert!(output["issues"].as_array().unwrap().iter().all(|issue| (issue["code"] == "TEXT_OVERFLOW") == (issue["severity"] == "error")), "{}", output["issues"]);

    // It is there all the same, and a change of another slide says nothing about it.
    let document = run(json!({"op": "new_document", "id": "shop", "deck": output["deck"], "report": output["report"]}));
    assert!(execute_request(json!({"op": "export_presentation", "document": document})).unwrap_err().to_string().contains("TEXT_OVERFLOW"));
    let other = update(&document, |report| report["sections"][2]["body"][0] = json!("We start in June."));
    assert_eq!((other["slides"]["remade"].clone(), cramped(&other)), (json!(["s3"]), Vec::new()));
    let still = update(&document, |report| report["sections"][0]["title"] = json!("What to do"));
    assert!(matches!(&cramped(&still)[..], [one] if one.starts_with("report.sections[0].body[1] has no room")), "{:?}", cramped(&still));
    let better = update(&still["document"], |report| report["sections"][0]["body"][1] = json!("What a team does"));
    assert_eq!(cramped(&better), Vec::<&str>::new());
}

/// A text without room that somebody has written on the slide is none of the report.
#[test]
fn a_text_by_hand_without_room_is_not_said_of_the_report() {
    let long = "what a team has to do before it can open a new shop ".repeat(4);
    let new = made(&json!([{"title": "What to do", "layout": "columns", "body": ["Short", "Two", "Three", "Four"]}]), None);
    let cards = new["deck"]["slides"][0]["elements"].as_array().unwrap();
    let card = &cards.iter().find(|element| element["text"] == "Two").unwrap()["id"];
    let edited = step(&new, json!({"op": "set_rich_text", "slide_id": "s1", "id": card, "paragraphs": [{"runs": [{"text": long.trim()}]}]}));
    let output = update(&edited, |report| report["sections"][0]["title"] = json!("What a team does"));
    let told = cramped(&output);
    assert!(matches!(&told[..], [one] if one.starts_with(&format!("{} on the slide s1 has no room", card.as_str().unwrap())) && one.contains("somebody has changed it on the slide") && !one.contains("report.sections")), "{told:?}");
}
