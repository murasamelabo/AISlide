//! The entries of a list that a part draws have IDs, and what is drawn for an entry is called by its ID. So a comment, a description or an edit by hand stays with the same
//! entry when its words change and when others come and go.
use aislide_core::execute_request;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const KINDS: [(&str, &str, &str); 5] = [("list/icon-rows", "icon_rows", "rows"), ("list/agenda", "agenda", "items"), ("flow/open-steps", "open_steps", "steps"), ("vertical-flow/rail", "rail_steps", "steps"), ("flow/milestones", "milestones", "events")];

fn run(request: Value) -> Result<Value, String> { execute_request(request).map_err(|error| error.to_string()) }

fn deck() -> Value { run(json!({"op":"create_presentation","id":"entries","title":"Synthetic","setup":{"design_preset":"none"}})).unwrap() }

fn edit(document: &Value, operations: Value) -> Result<Value, String> {
    run(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}))
}

fn add(id: &str, spec: &Value) -> Value { json!({"op":"add_part","slide_id":"slide-1","id":id,"spec":spec}) }

fn update(id: &str, spec: &Value) -> Value { json!({"op":"update_part","slide_id":"slide-1","id":id,"spec":spec}) }

fn describe(id: &str) -> Value { json!({"op":"set_accessibility","slide_id":"slide-1","element_id":id,"metadata":{"description":format!("About {id}")}}) }

/// A list with these entries, written as `i2:Plan`, or `Plan` for one without an ID.
fn list(preset: &str, entries: &str) -> Value {
    let (_, kind, field) = KINDS.into_iter().find(|(own, ..)| *own == preset).unwrap();
    let entries: Vec<Value> = entries.split_whitespace().map(|entry| {
        let (id, label) = entry.split_once(':').map_or((None, entry), |(id, label)| (Some(id), label));
        let mut entry = json!({"label": label});
        if let Some(id) = id { entry["id"] = json!(id); }
        if kind == "milestones" { entry["date"] = json!("Q1"); }
        entry
    }).collect();
    json!({"version":1,"preset":preset,"title":"What we do","subtitle":"","data":{"kind":kind,field:entries},"layout":{"x":64,"y":104,"width":1152,"height":512,"show_title":false}})
}

fn agenda(entries: &str) -> Value { list("list/agenda", entries) }

/// The IDs of the entries that a part of the document has, by their order.
fn entries(document: &Value, id: &str) -> String {
    let spec = &document["parts"].as_array().unwrap().iter().find(|part| part["element_id"] == id).unwrap_or_else(|| panic!("no part {id}"))["spec"];
    let (_, _, field) = KINDS.into_iter().find(|(preset, ..)| spec["preset"] == *preset).unwrap();
    spec["data"][field].as_array().unwrap().iter().map(|entry| entry["id"].as_str().unwrap()).collect::<Vec<_>>().join(" ")
}

fn group<'a>(document: &'a Value, id: &str) -> &'a Value { document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap_or_else(|| panic!("no element {id}")) }

fn names(group: &Value) -> Vec<&str> { group["children"].as_array().unwrap().iter().map(|child| child["id"].as_str().unwrap()).collect() }

/// What an element of a part says.
fn text<'a>(document: &'a Value, id: &str) -> &'a str {
    let children = group(document, id.split_once('.').unwrap().0)["children"].as_array().unwrap();
    children.iter().find(|child| child["id"] == id).unwrap_or_else(|| panic!("no element {id}"))["text"].as_str().unwrap()
}

fn review(document: &Value) -> &Value { &document["deck"]["slides"][0]["review"]["accessibility"] }

/// What the answer of an edit says about the entries, as code and message.
fn said(answer: &Value) -> Vec<[String; 2]> {
    let warnings = answer["render_warnings"].as_array().into_iter().flatten().filter(|warning| warning["code"].as_str().unwrap().starts_with("PART_ENTR"));
    warnings.map(|warning| ["code", "message"].map(|field| warning[field].as_str().unwrap().to_owned())).collect()
}

fn dropped(answer: &Value) -> Vec<&str> { answer["dropped_review"].as_array().into_iter().flatten().map(|entry| entry["element_id"].as_str().unwrap()).collect() }

#[test]
fn everything_that_a_list_draws_has_a_name_of_its_own() {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(32, 32, image::Rgb([64, 112, 160]))).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let icon = json!({"base64":STANDARD.encode(bytes.into_inner()),"mime_type":"image/png","alt":"An icon"});
    let catalog = run(json!({"op":"part_catalog"})).unwrap();
    let example = |preset: &str| catalog["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == preset).unwrap()["example"].clone();
    let mut specs: Vec<(String, Value)> = KINDS.iter().map(|(preset, ..)| ((*preset).to_owned(), example(preset))).collect();
    let mut rows = example("list/icon-rows");
    rows["data"]["message"] = json!({"text":"All of it is watched."});
    for row in rows["data"]["rows"].as_array_mut().unwrap() { row["icon"] = icon.clone(); }
    specs.push(("rows with icons and a message".into(), rows.clone()));
    rows["data"]["boxed"] = json!(true);
    specs.push(("rows in boxes".into(), rows));
    let mut events = example("flow/milestones");
    for (at, event) in events["data"]["events"].as_array_mut().unwrap().iter_mut().enumerate() { event["emphasis"] = json!(at == 1); }
    specs.push(("an event that is emphasized".into(), events));
    let mut roles = BTreeSet::new();
    for (case, mut spec) in specs {
        let draw = |spec: &Value| run(json!({"op":"create_part","id":"p","spec":spec})).unwrap_or_else(|error| panic!("{case}: {error}"));
        let element = draw(&spec);
        let names = names(&element);
        assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len(), "{case}: {names:?}");
        for name in &names {
            let own: Vec<&str> = name.strip_prefix("p.").unwrap_or_else(|| panic!("{case}: {name}")).split('.').collect();
            let known = match own[..] {
                [role] => ["title", "subtitle", "band", "message", "axis"].contains(&role),
                [entry, role] => entry.starts_with('i') && ["text", "disc", "icon", "box", "pill", "rule", "line"].contains(&role),
                [from, "to", to] => from.starts_with('i') && to.starts_with('i'),
                _ => false,
            };
            assert!(known, "{case}: {name}");
            roles.insert(if own.contains(&"to") { "to" } else { own[own.len() - 1] }.to_owned());
        }
        // Without IDs the entries are counted from 1.
        let (_, _, field) = KINDS.into_iter().find(|(preset, ..)| spec["preset"] == *preset).unwrap();
        for (at, entry) in spec["data"][field].as_array_mut().unwrap().iter_mut().enumerate() { entry["id"] = json!(format!("i{}", at + 1)); }
        assert_eq!(draw(&spec), element, "{case}");
    }
    assert_eq!(roles.iter().map(String::as_str).collect::<Vec<_>>(), ["axis", "band", "box", "disc", "icon", "line", "message", "pill", "rule", "subtitle", "text", "title", "to"]);
}

#[test]
fn what_is_set_on_an_entry_stays_with_it() {
    for (preset, ..) in KINDS {
        let document = edit(&deck(), json!([add("p", &list(preset, "Plan Build Check")), describe("p.i2.text")])).unwrap()["document"].clone();
        assert_eq!((entries(&document, "p"), text(&document, "p.i1.text").contains("Plan")), ("i1 i2 i3".to_owned(), true), "{preset}");
        let change = |entries: &str| edit(&document, json!([update("p", &list(preset, entries))])).unwrap_or_else(|error| panic!("{preset} {entries}: {error}"));
        for (now, ids, words) in [
            // One more in front, other words, one less, and another order.
            ("Order i1:Plan i2:Build i3:Check", "i4 i1 i2 i3", "Build"), ("i1:Plan i2:Make i3:Check", "i1 i2 i3", "Make"), ("i2:Build i3:Check", "i2 i3", "Build"), ("i3:Check i2:Build i1:Plan", "i3 i2 i1", "Build"),
            // Without IDs an entry is known by its words.
            ("Plan Build Check", "i1 i2 i3", "Build"), ("Check Build", "i3 i2", "Build"), ("Order Plan Build Check", "i4 i1 i2 i3", "Build"),
        ] {
            let answer = change(now);
            let after = &answer["document"];
            assert_eq!((entries(after, "p").as_str(), text(after, "p.i2.text").contains(words)), (ids, true), "{preset} {now}");
            assert_eq!((review(after), dropped(&answer), said(&answer)), (review(&document), vec![], vec![]), "{preset} {now}");
        }
        // The same entries draw the same part, whether they have their IDs or not.
        assert_eq!(names(group(&change("i1:Plan i2:Make i3:Check")["document"], "p")), names(group(&document, "p")), "{preset}");
        let same = change("Plan Build Check");
        assert_eq!((&same["document"]["deck"], &same["document"]["parts"]), (&document["deck"], &document["parts"]), "{preset}");
        // Other words without an ID are another entry, and the answer names both.
        let answer = change("Plan Make Check");
        assert_eq!((entries(&answer["document"], "p").as_str(), dropped(&answer)), ("i1 i4 i3", vec!["p.i2.text"]), "{preset}");
        let notes = said(&answer);
        assert!(notes.len() == 1 && notes[0][0] == "PART_ENTRIES_NEW" && notes[0][1].contains("i2 \"Build\"") && notes[0][1].contains("i4 \"Make\""), "{preset}: {notes:?}");
        // Numbers that were given anew leave everything on other entries.
        let notes = said(&change("i1:Order i2:Plan i3:Build Check"));
        assert!(notes.len() == 1 && notes[0][0] == "PART_ENTRY_IDS_MOVED" && notes[0][1].contains("'Build' was i2 and is i3"), "{preset}: {notes:?}");
    }
}

#[test]
fn a_line_between_two_steps_belongs_to_both() {
    for preset in ["flow/open-steps", "vertical-flow/rail"] {
        let document = edit(&deck(), json!([add("p", &list(preset, "Plan Build Check")), describe("p.i1.to.i2"), describe("p.i2.to.i3")])).unwrap()["document"].clone();
        let answer = edit(&document, json!([update("p", &list(preset, "i1:Plan Order i2:Build i3:Check"))])).unwrap();
        let drawn: Vec<&str> = names(group(&answer["document"], "p")).into_iter().filter(|name| name.contains(".to.")).collect();
        assert_eq!((drawn, dropped(&answer)), (vec!["p.i1.to.i4", "p.i4.to.i2", "p.i2.to.i3"], vec!["p.i1.to.i2"]), "{preset}");
        assert_eq!(review(&answer["document"]), &json!({"p.i2.to.i3":{"description":"About p.i2.to.i3"}}), "{preset}");
        // The steps are the same ones beside one another and below one another.
        let other = if preset == "flow/open-steps" { "vertical-flow/rail" } else { "flow/open-steps" };
        let answer = edit(&document, json!([update("p", &list(other, "Plan Build Check"))])).unwrap();
        assert_eq!((entries(&answer["document"], "p").as_str(), review(&answer["document"]), dropped(&answer)), ("i1 i2 i3", review(&document), vec![]), "{preset}");
    }
}

/// What is said about an entry elsewhere names it by its ID, so no other one gets the ID of one that is gone.
#[test]
fn the_number_of_an_entry_that_is_gone_is_not_given_again() {
    let undo = |answer: &Value| run(json!({"op":"undo_transaction","document":answer["document"],"expected_revision":answer["document"]["revision"],"receipt":answer["receipt"]})).unwrap()["document"].clone();
    let first = edit(&deck(), json!([add("p", &agenda("Plan Build Check"))])).unwrap()["document"].clone();
    let change = |document: &Value, now: &str| edit(document, json!([update("p", &agenda(now))])).unwrap();
    let shorter = change(&first, "i1:Plan i2:Build")["document"].clone();
    assert_eq!(shorter["ids"]["last"], 3);
    let longer = change(&shorter, "i1:Plan i2:Build Order");
    assert_eq!(entries(&longer["document"], "p"), "i1 i2 i4");
    let undone = undo(&longer);
    assert_eq!(entries(&change(&undone, "i1:Plan i2:Build Order")["document"], "p"), "i1 i2 i5");
    // An undo brings the entry back with its ID.
    assert_eq!(entries(&undo(&change(&first, "i1:Plan i2:Build")), "p"), "i1 i2 i3");
    // Another part counts on from there. Numbers of a definition that was taken from elsewhere are not its own, and names are.
    let both = edit(&longer["document"], json!([add("q", &agenda("i2:Plan rent:Rent Costs"))])).unwrap()["document"].clone();
    assert_eq!((entries(&both, "p").as_str(), entries(&both, "q").as_str()), ("i1 i2 i4", "i5 rent i6"));
}

#[test]
fn an_id_that_the_part_does_not_have_is_refused() {
    let document = edit(&deck(), json!([add("p", &agenda("Plan Build"))])).unwrap()["document"].clone();
    for (now, code) in [("i1:Plan i9:Build", "ID_UNKNOWN: the part has no entry \"i9\""), ("i2:Plan i2:Build", "ID_REPEATED: \"i2\""), ("to:Plan i2:Build", "ID_INVALID"), ("aaaaaaaaaaaaaaaaa:Plan i2:Build", "ID_INVALID")] {
        let error = edit(&document, json!([update("p", &agenda(now))])).unwrap_err();
        assert!(error.contains(code), "{now}: {error}");
    }
    for (now, code) in [("rent:Rent rent:Costs", "ID_REPEATED"), ("to:Rent Costs", "ID_INVALID")] {
        let error = edit(&document, json!([add("q", &agenda(now))])).unwrap_err();
        assert!(error.contains(code), "{now}: {error}");
    }
    let schema = run(json!({"op":"part_catalog"})).unwrap()["schema"]["$defs"].clone();
    for name in ["IconRow", "AgendaItem", "EditorialStep", "MilestoneEvent"] { assert_eq!(schema[name]["properties"]["id"]["maxLength"], 16, "{name}"); }
}

/// A client can write a definition into the document itself. Where it has no IDs, the part is drawn with numbers from 1, and those are its IDs from the next update on.
#[test]
fn a_definition_without_ids_in_the_document_is_counted() {
    let document = edit(&deck(), json!([add("p", &agenda("Plan Build"))])).unwrap()["document"].clone();
    let bare = agenda("Plan Build")["data"]["items"].clone();
    let written = run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/parts/0/spec/data/items","value":bare}]}})).unwrap()["document"].clone();
    for (now, ids) in [("Order Plan Build", "i3 i1 i2"), ("i1:Plan i2:Make", "i1 i2")] {
        let answer = edit(&written, json!([update("p", &agenda(now))])).unwrap();
        assert_eq!((entries(&answer["document"], "p").as_str(), said(&answer)), (ids, vec![]), "{now}");
    }
}

/// An entry of a definition without IDs is on the slide under its number, so what is said about it does not go to a new one when it is gone.
#[test]
fn the_number_of_an_entry_that_never_had_an_id_is_used_up_too() {
    let drawn = edit(&deck(), json!([add("p", &agenda("Plan Build Check"))])).unwrap()["document"].clone();
    let mut parts = drawn["parts"].clone();
    for item in parts[0]["spec"]["data"]["items"].as_array_mut().unwrap() { item.as_object_mut().unwrap().remove("id"); }
    let document = run(json!({"op":"new_document","id":"bare","deck":drawn["deck"],"parts":parts})).unwrap();
    assert_eq!((text(&document, "p.i3.text").contains("Check"), document["ids"].get("last").and_then(Value::as_u64).unwrap_or(0)), (true, 0));
    let shorter = edit(&document, json!([update("p", &agenda("Plan Build"))])).unwrap()["document"].clone();
    assert_eq!((entries(&shorter, "p").as_str(), &shorter["ids"]["last"]), ("i1 i2", &json!(3)));
    let longer = edit(&shorter, json!([update("p", &agenda("i1:Plan i2:Build Order"))])).unwrap()["document"].clone();
    assert_eq!(entries(&longer, "p"), "i1 i2 i4");
}

/// The entries of a list that a report has made are changed with the report. A copy is not in the report, so it is changed on the slide as any other list.
#[test]
fn a_copy_of_a_list_from_a_report_is_changed_on_its_own() {
    let section = json!({"title":"What we do","layout":"agenda","items":[{"label":"Plan"},{"label":"Build"},{"label":"Check"}]});
    let report = json!({"title":"Synthetic","subtitle":"Synthetic example","period":"2026","source":"Synthetic data","sections":[section]});
    let compiled = run(json!({"op":"compile","report":report,"options":{"design_preset":"trust"}})).unwrap();
    let document = run(json!({"op":"new_document","id":"report","deck":compiled["deck"],"report":compiled["report"],"parts":compiled["parts"]})).unwrap();
    let root = document["parts"][0]["element_id"].as_str().unwrap();
    assert_eq!(entries(&document, root), "i2 i3 i4");
    // The slide has the ID of its section.
    let update = |id: &str, spec: &Value| { let mut operation = update(id, spec); operation["slide_id"] = json!("s1"); operation };
    let copied = run(json!({"op":"edit_elements","document":document,"expected_revision":document["revision"],"slide_id":"s1","operations":[{"op":"duplicate","id":root,"new_id":"copy"}]})).unwrap()["document"].clone();
    assert_eq!((entries(&copied, "copy").as_str(), copied["report"].is_object()), ("i2 i3 i4", true));
    let mut other = document["parts"][0]["spec"].clone();
    other["data"]["items"][1] = json!({"label":"Make"});
    let catalog = run(json!({"op":"part_catalog"})).unwrap();
    let mut another_kind = catalog["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == "list/balanced").unwrap()["example"].clone();
    another_kind["layout"] = agenda("Plan Build")["layout"].clone();
    for (spec, gone) in [(&other, "not in the part: i3 \"Build\". Give"), (&another_kind, "not in the part: i2 \"Plan\", i3 \"Build\", i4 \"Check\". Give")] {
        let error = edit(&copied, json!([update(root, spec)])).unwrap_err();
        assert!(error.contains("IDS_MISSING") && error.contains(gone) && error.contains("update_report"), "{error}");
        edit(&copied, json!([update("copy", spec)])).unwrap();
    }
    let answer = edit(&copied, json!([update("copy", &other)])).unwrap();
    assert_eq!((entries(&answer["document"], "copy").as_str(), entries(&answer["document"], root).as_str()), ("i2 i5 i4", "i2 i3 i4"));
    let notes = said(&answer);
    assert!(notes.len() == 1 && notes[0][0] == "PART_ENTRIES_NEW", "{notes:?}");
}

/// The copy of a list has names of its own, as if it had been drawn under its ID, so an update of either finds what somebody has set in it.
#[test]
fn a_copied_list_keeps_what_is_set_in_it_when_it_changes() {
    let document = edit(&deck(), json!([add("p", &agenda("Plan Build Check"))])).unwrap()["document"].clone();
    let step = |more: Value| { let mut request = json!({"document":document,"expected_revision":document["revision"],"slide_id":"slide-1"}); request.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); run(request).unwrap() };
    let clipboard = step(json!({"op":"edit_selection","operation":{"op":"copy","ids":["p"],"format":"keep_source_formatting"}}))["clipboard"].clone();
    let pasted = step(json!({"op":"edit_selection","operation":{"op":"paste","id_prefix":"pasted","dx":0,"dy":0},"clipboard":clipboard}))["transaction"]["document"].clone();
    let duplicated = step(json!({"op":"edit_elements","operations":[{"op":"duplicate","id":"p","new_id":"copy"}]}))["document"].clone();
    for (id, document) in [("copy", duplicated), ("pasted-1", pasted)] {
        let own: Vec<String> = names(group(&document, "p")).iter().map(|name| name.replacen("p.", &format!("{id}."), 1)).collect();
        assert_eq!(names(group(&document, id)), own);
        let target = format!("{id}.i2.text");
        let answer = edit(&document, json!([describe(&target), update(id, &agenda("Order i1:Plan i2:Make i3:Check"))])).unwrap();
        let after = &answer["document"];
        assert_eq!((entries(after, id).as_str(), entries(after, "p").as_str(), text(after, &target).contains("Make"), dropped(&answer)), ("i4 i1 i2 i3", "i1 i2 i3", true, vec![]));
        assert_eq!(review(after)[&target]["description"], format!("About {target}"));
    }
}

/// What a list has left on the slide keeps its names, so another part there needs an ID of its own.
#[test]
fn a_list_that_was_taken_apart_leaves_its_names_in_use() {
    let titled = |entries: &str| { let mut spec = agenda(entries); spec["layout"]["show_title"] = json!(true); spec };
    let mut document = edit(&deck(), json!([add("p", &titled("Plan Build"))])).unwrap()["document"].clone();
    for more in [json!({"op":"detach_part","id":"p"}), json!({"op":"edit_selection","operation":{"op":"ungroup","ids":["p"]}})] {
        let mut request = json!({"document":document,"expected_revision":document["revision"],"slide_id":"slide-1"});
        request.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let answer = run(request).unwrap();
        document = answer.pointer("/transaction/document").unwrap_or(&answer["document"]).clone();
    }
    let error = edit(&document, json!([add("p", &titled("Rent Costs"))])).unwrap_err();
    assert!(error.contains("duplicate element ID"), "{error}");
    edit(&document, json!([add("q", &titled("Rent Costs"))])).unwrap();
}

#[test]
fn a_saved_list_has_its_ids_again() {
    let document = edit(&deck(), json!([add("p", &agenda("Plan rent:Rent Costs"))])).unwrap()["document"].clone();
    let document = edit(&document, json!([update("p", &agenda("Order i1:Plan rent:Rent i2:Costs"))])).unwrap()["document"].clone();
    let saved = run(json!({"op":"export_presentation","document":document})).unwrap()["base64"].clone();
    let opened = run(json!({"op":"open_presentation","id":"opened","base64":saved})).unwrap()["document"].clone();
    assert_eq!((entries(&opened, "p").as_str(), &opened["parts"][0]["stale"]), ("i3 i1 rent i2", &json!(false)));
    assert_eq!(names(group(&opened, "p")), names(group(&document, "p")));
    let answer = edit(&opened, json!([describe("p.rent.text"), update("p", &agenda("i3:Order i1:Plan rent:Lease i2:Costs"))])).unwrap();
    assert_eq!((text(&answer["document"], "p.rent.text").contains("Lease"), dropped(&answer)), (true, vec![]));
}
