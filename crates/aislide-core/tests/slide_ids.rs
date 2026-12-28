//! The ID of a removed slide goes to no other slide, for comments and other notes name a slide by its ID.
use aislide_core::{execute_request, package::Package, report::{compile_report_with, CompileOptions, ReportInput}};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

fn run(request: Value) -> Result<Value, String> { execute_request(request).map_err(|error| error.to_string()) }

fn deck(id: &str) -> Value { run(json!({"op":"create_presentation","id":id,"title":"Synthetic"})).unwrap() }

fn edit(document: &Value, operations: Value) -> Result<Value, String> {
    run(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":operations}))
}

fn edited(document: &Value, operations: Value) -> Value { edit(document, operations).unwrap()["document"].clone() }

fn transact(document: &Value, operations: Value) -> Result<Value, String> {
    run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}}))
}

fn undo(result: &Value) -> Value {
    run(json!({"op":"undo_transaction","document":result["document"],"expected_revision":result["document"]["revision"],"receipt":result["receipt"]})).unwrap()
}

fn import(document: &Value, source: &Value) -> Value {
    run(json!({"op":"import_slides","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"source":source,"source_slide_ids":["slide-1"],"prefix":"imp"})).unwrap()
}

fn ids(document: &Value) -> Vec<&str> { document["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["id"].as_str().unwrap()).collect() }

fn section_ids(document: &Value) -> Vec<&str> { document["report"]["sections"].as_array().unwrap().iter().map(|section| section["id"].as_str().unwrap()).collect() }

fn save(document: &Value) -> Value { run(json!({"op":"export_presentation","document":document})).unwrap()["base64"].clone() }

fn open(base64: &Value) -> Value { run(json!({"op":"open_presentation","id":"opened","base64":base64})).unwrap()["document"].clone() }

fn refused(result: Result<Value, String>, id: &str) {
    let message = result.expect_err(id);
    assert!(message.contains("SLIDE_ID_RETIRED") && message.contains(&format!("slide ID {id} ")), "{message}");
}

/// A deck that had a slide `slide-2`.
fn shortened() -> Value {
    let two = edited(&deck("shortened"), json!([{"op":"insert","id":"slide-2","title":"Two"}]));
    edited(&two, json!([{"op":"remove","slide_id":"slide-2"}]))
}

#[test]
fn a_removed_id_is_refused_in_every_edit_and_the_message_says_what_to_do() {
    let document = shortened();
    assert_eq!(document["ids"], json!({"last":0,"retired":["slide-2"]}));
    let error = edit(&document, json!([{"op":"insert","id":"slide-2","title":"Another"}])).unwrap_err();
    for words in ["slide ID slide-2", "was removed had it", "review comments", "Choose another ID, or leave id out", "Undo brings a removed slide back"] { assert!(error.contains(words), "{error}"); }
    refused(edit(&document, json!([{"op":"duplicate","slide_id":"slide-1","id":"slide-2"}])), "slide-2");

    let mut slide = document["deck"]["slides"][0].clone();
    slide["id"] = json!("slide-2");
    refused(transact(&document, json!([{"op":"add","path":"/deck/slides/-","value":slide}])), "slide-2");
    let mut whole = document["deck"].clone();
    whole["slides"] = json!([slide]);
    refused(transact(&document, json!([{"op":"replace","path":"/deck","value":whole}])), "slide-2");
    refused(transact(&document, json!([{"op":"replace","path":"/deck/slides/0/id","value":"slide-2"}])), "slide-2");
    assert_eq!(ids(&edited(&document, json!([{"op":"insert","id":"slide-3","title":"Another"}]))), ["slide-1", "slide-3"]);
}

#[test]
fn what_a_call_removes_is_gone_for_the_rest_of_it() {
    let document = edited(&deck("one-call"), json!([{"op":"insert","id":"two","title":"Two"}]));
    refused(edit(&document, json!([{"op":"remove","slide_id":"two"}, {"op":"insert","id":"two","title":"Another"}])), "two");
    let numbered = edited(&document, json!([{"op":"insert","id":"s4","title":"Four"}]));
    let changed = edited(&numbered, json!([{"op":"remove","slide_id":"s4"}, {"op":"insert","title":"New"}, {"op":"duplicate","slide_id":"two"}]));
    assert_eq!(ids(&changed), ["slide-1", "two", "s6", "s5"]);
}

#[test]
fn a_slide_without_an_id_gets_a_number_above_all_that_are_and_were() {
    let document = edited(&deck("minted"), json!([{"op":"insert","id":"s4","title":"Four"}, {"op":"insert","id":"i9","title":"Nine"}]));
    assert!(document.get("ids").is_none(), "nothing was removed");
    let added = edited(&document, json!([{"op":"insert","title":"Ten"}, {"op":"insert","id":null,"title":"Eleven"}]));
    assert_eq!(ids(&added), ["slide-1", "s4", "i9", "s10", "s11"]);
    let removed = edited(&added, json!([{"op":"remove","slide_id":"s11"}]));
    assert_eq!(removed["ids"], json!({"last":11}));
    assert_eq!(ids(&edited(&removed, json!([{"op":"insert","title":"Twelve"}]))).last().unwrap(), &"s12");
    // A number below the last one is refused also where no slide had it: the document does not know which were given.
    let error = edit(&removed, json!([{"op":"insert","id":"s7","title":"Seven"}])).unwrap_err();
    assert!(error.contains("SLIDE_ID_RETIRED") && error.contains("numbers up to s11"), "{error}");
    assert_eq!(ids(&edited(&removed, json!([{"op":"insert","id":"s20","title":"Twenty"}]))).last().unwrap(), &"s20");
}

#[test]
fn undo_and_redo_bring_slides_back_and_free_no_id() {
    let start = deck("undone");
    let added = edit(&start, json!([{"op":"insert","title":"New"}])).unwrap();
    assert_eq!(ids(&added["document"]), ["slide-1", "s1"]);
    let undone = undo(&added);
    // The IDs are not a part of the content: it is the same again, and the next slide still gets another one.
    assert_eq!((&undone["document"]["hash"], &undone["document"]["ids"]), (&start["hash"], &json!({"last":1})));
    assert_eq!(ids(&edited(&undone["document"], json!([{"op":"insert","title":"Next"}]))), ["slide-1", "s2"]);
    refused(edit(&undone["document"], json!([{"op":"insert","id":"s1","title":"Next"}])), "s1");
    assert_eq!(ids(&undo(&undone)["document"]), ["slide-1", "s1"]);

    let two = edited(&start, json!([{"op":"insert","id":"two","title":"Two"}]));
    let removed = edit(&two, json!([{"op":"remove","slide_id":"two"}])).unwrap();
    let back = undo(&removed);
    assert_eq!((&back["document"]["hash"], back["document"].get("ids")), (&two["hash"], None));
    let again = undo(&back);
    assert_eq!((ids(&again["document"]), &again["document"]["ids"]), (vec!["slide-1"], &json!({"last":0,"retired":["two"]})));
}

#[test]
fn an_import_with_the_same_prefix_gives_no_id_again() {
    let source = deck("source");
    let first = import(&deck("target"), &source);
    assert_eq!(ids(&first["document"]), ["slide-1", "imp-s1"]);
    let removed = edited(&first["document"], json!([{"op":"remove","slide_id":"imp-s1"}]));
    assert_eq!(ids(&import(&removed, &source)["document"]), ["slide-1", "imp-s2"], "after a removal");
    assert_eq!(ids(&import(&undo(&first)["document"], &source)["document"]), ["slide-1", "imp-s2"], "after an undo");
}

#[test]
fn a_saved_presentation_a_project_and_a_session_keep_the_ids() {
    let document = edited(&shortened(), json!([{"op":"insert","title":"New"}]));
    let document = edited(&document, json!([{"op":"remove","slide_id":"s1"}]));
    let kept = json!({"last":1,"retired":["slide-2"]});
    assert_eq!(document["ids"], kept);

    let saved = save(&document);
    let opened = open(&saved);
    assert_eq!(opened["ids"], kept);
    assert_eq!(save(&opened), saved, "a save without an edit");
    refused(edit(&opened, json!([{"op":"insert","id":"slide-2","title":"Another"}])), "slide-2");
    let again = open(&save(&edited(&opened, json!([{"op":"insert","title":"Next"}]))));
    assert_eq!((ids(&again), &again["ids"]), (vec!["slide-1", "s2"], &kept));

    let project = run(json!({"op":"export_project","document":document})).unwrap();
    assert_eq!(run(json!({"op":"open_project","base64":project["base64"],"checkpoint":project["checkpoint"]})).unwrap()["ids"], kept);

    let removed = edit(&edited(&document, json!([{"op":"insert","id":"two","title":"Two"}])), json!([{"op":"remove","slide_id":"two"}])).unwrap();
    let envelope = json!({"format":"aislide.session","version":3,"capacity_profile":"large","document":removed["document"],"past":[removed["receipt"]],"future":[],"history_boundary":null});
    assert_eq!(run(json!({"op":"verify_session_recovery","envelope":envelope})).unwrap()["document"]["ids"], json!({"last":1,"retired":["slide-2","two"]}));
}

#[test]
fn an_opened_file_whose_edits_were_undone_keeps_its_bytes() {
    // One file without a record and one that has names of removed slides already.
    for saved in [save(&deck("plain")), save(&shortened())] {
        let opened = open(&saved);
        let undone = undo(&edit(&opened, json!([{"op":"insert","id":"new","title":"New"}])).unwrap());
        assert!(undone["document"]["ids"]["retired"].as_array().unwrap().contains(&json!("new")));
        assert_eq!(save(&undone["document"]), saved);
    }
}

#[test]
fn a_slide_from_another_program_does_not_get_a_removed_id() {
    let document = edited(&shortened(), json!([{"op":"insert","id":"own","title":"Own"}]));
    let mut package = Package::open(STANDARD.decode(save(&document).as_str().unwrap()).unwrap()).unwrap();
    let path = package.parts().keys().find(|path| path.starts_with("customXml/aislide-provenance") && path.ends_with(".xml")).unwrap().clone();
    // The record does not know the second slide, as when PowerPoint has added it.
    let record = package.text(&path).unwrap().to_owned();
    assert!(record.contains("<m:number>257</m:number>"));
    package.replace_part(&path, record.replace("<m:number>257</m:number>", "<m:number>999</m:number>").into_bytes()).unwrap();
    let opened = open(&json!(STANDARD.encode(package.save().unwrap())));
    assert_eq!((ids(&opened), &opened["ids"]), (vec!["slide-1", "slide-2-native-1"], &json!({"last":0,"retired":["slide-2","own"]})));
}

#[test]
fn the_ids_are_checked_and_do_not_change_the_hash() {
    let document = deck("checked");
    let with = |ids: Value| { let mut document = document.clone(); document["ids"] = ids; run(json!({"op":"verify_recovery","document":document})) };
    let kept = with(json!({"last":3,"retired":["two"]})).unwrap();
    assert_eq!((&kept["hash"], &kept["ids"]), (&document["hash"], &json!({"last":3,"retired":["two"]})));
    assert_eq!(with(json!({"last":0})).unwrap(), document, "an empty record is left out");
    for damaged in [json!({"last":1_000_000_000u64}), json!({"last":0,"retired":vec!["name"; 1025]}), json!({"last":0,"retired":["x".repeat(81)]}), json!({"last":0,"other":1})] {
        assert!(with(damaged.clone()).is_err(), "{damaged}");
    }
    assert!(transact(&document, json!([{"op":"add","path":"/ids","value":{"last":0}}])).is_err(), "a transaction reaches the content only");
}

#[test]
fn a_report_gets_shorter_and_longer_again() {
    let report = |count: usize| -> ReportInput {
        let sections: Vec<_> = (1..=count).map(|section| json!({"title":format!("Section {section}"),"layout":"columns","items":(1..=3).map(|item| json!({"label":format!("Point {item}"),"detail":"One short sentence."})).collect::<Vec<_>>()})).collect();
        serde_json::from_value(json!({"title":"Synthetic report","subtitle":"Example","period":"2026","source":"Synthetic data","sections":sections})).unwrap()
    };
    let compiled = serde_json::to_value(compile_report_with(&report(3), &CompileOptions { design_preset: Some("trust".into()) }).unwrap()).unwrap();
    let made = run(json!({"op":"new_document","id":"report","deck":compiled["deck"],"report":report(3),"parts":compiled.get("parts").cloned().unwrap_or(json!([]))})).unwrap();
    let update = |document: &Value, sections: &[Value], remove: Value| {
        let mut report = document["report"].clone();
        report["sections"] = json!(sections);
        run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report,"remove":remove})).unwrap()["document"].clone()
    };
    let sections = made["report"]["sections"].as_array().unwrap();
    assert_eq!((ids(&made), section_ids(&made)), (vec!["s1", "s5", "s9"], vec!["s1", "s5", "s9"]));
    let short = update(&made, &sections[..2], json!(["s9"]));
    assert_eq!((ids(&short), &short["ids"]), (vec!["s1", "s5"], &json!({"last":12})));
    refused(edit(&short, json!([{"op":"insert","id":"s9","title":"Own"}])), "s9");
    // The section is a new one, whatever it says and wherever it stands, and so is its slide.
    let long = update(&short, &[&sections[..2], &[serde_json::to_value(&report(3).sections[2]).unwrap()]].concat(), json!([]));
    assert_eq!((ids(&long), &long["ids"], section_ids(&long)), (vec!["s1", "s5", "s13"], &json!({"last":12}), vec!["s1", "s5", "s13"]));
    // The slides that are added by hand end the link to the report, and get none of its ids.
    let own = edited(&long, json!([{"op":"insert","title":"Own"}]));
    assert!(ids(&own).contains(&"s17") && own["report"].is_null(), "{:?}", ids(&own));

    // A client that brings the slides together with their report does not bring the removed ones back.
    let bring = |document: &Value| transact(document, json!([{"op":"replace","path":"/deck","value":made["deck"]}, {"op":"add","path":"/report","value":made["report"]}]));
    let cut = edited(&made, json!([{"op":"remove","slide_id":"s9"}]));
    assert!(cut["report"].is_null());
    for (document, gone) in [(&short, "s9"), (&cut, "s1")] { let error = bring(document).unwrap_err(); assert!(error.contains(&format!("ID_RETIRED: \"{gone}\"")), "{error}"); }
    assert_eq!(ids(&bring(&made).unwrap()["document"]), ["s1", "s5", "s9"]);
}

fn page(title: &str) -> Value { json!({"title":title,"layout":"statement","body":[format!("What there is to say about {title}.")]}) }

fn written(sections: Value) -> Value { json!({"title":"Synthetic","subtitle":"","period":"2026","source":"Synthetic example","sections":sections}) }

/// A presentation made from these sections in this design or in none, with the report as its author wrote it.
fn reported(sections: Value, design: Option<&str>) -> Value {
    let compiled = run(json!({"op":"compile","report":written(sections.clone()),"options":{"design_preset":design}})).unwrap();
    run(json!({"op":"new_document","id":"report","deck":compiled["deck"],"report":written(sections),"parts":compiled.get("parts").cloned().unwrap_or(json!([]))})).unwrap()
}

/// The presentation after a change of its sections.
fn changed(document: &Value, change: impl FnOnce(&mut Vec<Value>)) -> Result<Value, String> {
    let mut report = document["report"].clone();
    change(report["sections"].as_array_mut().unwrap());
    run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report}))
}

#[test]
fn a_slide_of_a_report_keeps_its_id_and_its_comment_behind_a_new_one() {
    for design in [None, Some("trust")] {
        let made = reported(json!([page("Costs"), page("Team")]), design);
        assert_eq!(ids(&made), ["s1", "s2"], "{design:?}");
        let comment = json!({"id":"one","author":"Reviewer","initials":"R","timestamp":"2026-12-01T09:00:00Z","text":"Please check","x":10,"y":10});
        let noted = run(json!({"op":"add_comment","document":made,"expected_revision":0,"slide_id":"s1","comment":comment})).unwrap()["document"].clone();
        let output = changed(&noted, |sections| sections.insert(0, page("Dates"))).unwrap();
        let document = &output["document"];
        assert_eq!((ids(document), &document["deck"]["slides"][1]["title"]), (vec!["s3", "s1", "s2"], &json!("Costs")), "{design:?}");
        assert_eq!(document["deck"]["slides"][1]["review"]["comments"][0]["id"], "one", "{design:?}");
        let undone = undo(&output);
        assert_eq!((ids(&undone["document"]), &undone["document"]["hash"]), (vec!["s1", "s2"], &noted["hash"]), "{design:?}");
    }
}

#[test]
fn the_name_of_a_section_is_the_id_of_its_slide() {
    // The second name can be taken for what stands in the names of a diagram.
    let named = |id: &str, title: &str| { let mut section = page(title); section["id"] = json!(id); section };
    let made = reported(json!([named("costs-2027", "Costs"), named("q-2026010203", "Team")]), Some("trust"));
    assert_eq!(ids(&made), ["costs-2027", "q-2026010203"]);
    assert!(elements(&made, 0).contains(&"costs-2027-title") && elements(&made, 1).contains(&"q-2026010203-statement"), "{:?} {:?}", elements(&made, 0), elements(&made, 1));
    let described = run(json!({"op":"set_accessibility","document":made,"expected_revision":0,"slide_id":"q-2026010203","element_id":"q-2026010203-statement","metadata":{"description":"Who is there"}})).unwrap()["document"].clone();
    let turned = changed(&described, |sections| sections.reverse()).unwrap()["document"].clone();
    assert_eq!((ids(&turned), &turned["deck"]["slides"][0]["review"]), (vec!["q-2026010203", "costs-2027"], &described["deck"]["slides"][1]["review"]));
}

#[test]
fn only_the_slides_of_its_sections_belong_to_a_report() {
    let made = reported(json!([page("Costs"), page("Team")]), Some("trust"));
    // Its author has not given ids. It gets those that its slides have.
    assert_eq!(section_ids(&made), ["s1", "s2"]);
    assert!(changed(&made, |_| {}).is_ok());
    let mut turned = made["deck"].clone();
    turned["slides"].as_array_mut().unwrap().swap(0, 1);
    for (deck, report) in [(deck("other")["deck"].clone(), written(json!([page("Costs")]))), (turned, made["report"].clone())] {
        let document = run(json!({"op":"new_document","id":"other","deck":deck,"report":report})).unwrap();
        let error = changed(&document, |_| {}).unwrap_err();
        assert!(error.contains("this presentation was not made from a report, or an earlier version of AISlide made it"), "{error}");
    }
    // Slides of another origin do not come with other words for the report.
    let mut other = made["report"].clone();
    other["sections"][0]["title"] = json!("All costs");
    let error = transact(&made, json!([{"op":"replace","path":"/deck","value":deck("own")["deck"]}, {"op":"replace","path":"/report","value":other}])).unwrap_err();
    assert!(error.contains("REPORT_SECTIONS_ALONE") && error.contains("a report with slides of its own becomes a new document"), "{error}");
}

/// Studio opens a compiled report as a new presentation where the core says `ID_RETIRED`.
#[test]
fn slides_do_not_get_the_ids_of_a_report_that_did_not_make_the_ones_before() {
    let made = reported(json!([page("Costs"), page("Team")]), Some("trust"));
    let mut before = made["deck"].clone();
    for (at, id) in ["slide-1", "slide-2"].into_iter().enumerate() { before["slides"][at]["id"] = json!(id); }
    let document = run(json!({"op":"new_document","id":"before","deck":before,"report":made["report"]})).unwrap();
    refused(transact(&document, json!([{"op":"replace","path":"/deck","value":made["deck"]}, {"op":"add","path":"/report","value":made["report"]}])), "s1");
}

#[test]
fn a_transaction_can_bring_slides_with_a_report_that_has_no_ids() {
    let report = written(json!([page("Costs"), page("Team")]));
    let compiled = run(json!({"op":"compile","report":report})).unwrap();
    let bring = |document: &Value| transact(document, json!([{"op":"replace","path":"/deck","value":compiled["deck"]}, {"op":"add","path":"/report","value":report}]));
    let brought = bring(&deck("brought")).unwrap()["document"].clone();
    assert_eq!((ids(&brought), &brought["report"]), (vec!["s1", "s2"], &compiled["report"]));
    assert_eq!(ids(&changed(&brought, |sections| sections.insert(0, page("Dates"))).unwrap()["document"]), ["s3", "s1", "s2"]);
    // Where one of these slides was removed, they do not come again.
    let error = bring(&edited(&brought, json!([{"op":"remove","slide_id":"s2"}]))).unwrap_err();
    assert!(error.contains("ID_RETIRED") && error.contains("make a new document"), "{error}");
}

#[test]
fn a_saved_report_without_a_design_opens_with_the_ids_of_its_sections() {
    let saved = save(&reported(json!([page("Costs"), page("Team")]), None));
    let opened = open(&saved);
    assert_eq!((ids(&opened), opened.get("ids")), (vec!["s1", "s2"], None));
    assert_eq!(save(&opened), saved, "a save without an edit");
}

#[test]
fn the_pages_of_references_come_again() {
    let references = |document: &Value, entries: Value| run(json!({"op":"set_references","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"placement":"appendix","entries":entries}})).unwrap()["document"].clone();
    let entries = json!([{"id":"learn","name":"Example","url":"https://example.com/","slide_ids":["slide-1"],"publish":true}]);
    let document = deck("references");
    let set = references(&document, entries.clone());
    assert_eq!(set["deck"]["slides"].as_array().unwrap().len(), 2);
    let cleared = references(&set, json!([]));
    assert_eq!((ids(&cleared), cleared.get("ids")), (vec!["slide-1"], None));
    assert_eq!(ids(&references(&cleared, entries)), ids(&set));
}

#[test]
fn a_template_and_a_document_made_from_it_do_not_name_removed_slides() {
    let export = |document: &Value| run(json!({"op":"export_template","document":document,"kind":"potx"})).unwrap()["base64"].clone();
    let import = |base64: &Value, options: Value| run(json!({"op":"import_template","id":"made","kind":"potx","base64":base64,"options":options})).unwrap();
    let removed = shortened();
    let template = export(&removed);
    let package = Package::open(STANDARD.decode(template.as_str().unwrap()).unwrap()).unwrap();
    assert!(package.parts().values().all(|part| !String::from_utf8_lossy(part).contains("slide-2")));
    // A file that is still as it was opened gives a template without them too.
    for template in [template, export(&open(&save(&removed)))] {
        for options in [Value::Null, json!({"include_sample_slides":false})] {
            let made = import(&template, options);
            assert_eq!((ids(&made), made.get("ids"), open(&save(&made)).get("ids")), (vec!["slide-1"], None, None));
            assert_eq!(ids(&edited(&made, json!([{"op":"insert","id":"slide-2","title":"Two"}]))), ["slide-1", "slide-2"]);
        }
    }

    let two = edited(&deck("first"), json!([{"op":"insert","id":"two","title":"Two"}]));
    let first = edited(&two, json!([{"op":"remove","slide_id":"slide-1"}]));
    assert_eq!(ids(&import(&export(&first), json!({"include_sample_slides":false}))), ["slide-1"]);
}

#[test]
fn a_clean_copy_does_not_name_removed_slides() {
    let opened = open(&save(&shortened()));
    let clean = run(json!({"op":"export_clean_copy","document":opened,"options":{"new_document_id":"clean","categories":["unused_media"],"confirmed":true}})).unwrap();
    let copy = open(&clean["base64"]);
    assert!(copy.get("ids").is_none(), "{}", copy["ids"]);
}

fn unpacked(base64: &Value) -> Package { Package::open(STANDARD.decode(base64.as_str().unwrap()).unwrap()).unwrap() }

fn packed(package: &Package) -> Value { json!(STANDARD.encode(package.save().unwrap())) }

/// The opened document, and what the answer says of slides that are gone.
fn opened(base64: &Value) -> (Value, Vec<String>) {
    let answer = run(json!({"op":"open_presentation","id":"opened","base64":base64})).unwrap();
    let warnings = answer["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|warning| warning.starts_with("SLIDES_REMOVED_ELSEWHERE")).map(str::to_owned).collect();
    (answer["document"].clone(), warnings)
}

/// The managed parts, as `slide/element`.
fn parts(document: &Value) -> Vec<String> {
    let mut parts: Vec<_> = document["parts"].as_array().into_iter().flatten().map(|part| format!("{}/{}", part["slide_id"].as_str().unwrap(), part["element_id"].as_str().unwrap())).collect();
    parts.sort();
    parts
}

fn elements(document: &Value, slide: usize) -> Vec<&str> { document["deck"]["slides"][slide]["elements"].as_array().unwrap().iter().map(|element| element["id"].as_str().unwrap()).collect() }

/// `slide-1`, `two`, `three` and one with the ID `last`, which a new file gives the numbers 256 to 259. The last three have a text and a managed part.
fn four_slides(last: &str) -> Value {
    let mut document = edited(&deck("four"), json!([{"op":"insert","id":"two","title":"Two"}, {"op":"insert","id":"three","title":"Three"}, {"op":"insert","id":last,"title":"Four"}]));
    let example = run(json!({"op":"part_catalog"})).unwrap()["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "list/icon-rows").unwrap()["example"].clone();
    let text = json!({"type":"text","id":"note","x":80,"y":660,"width":400,"height":40,"text":"12","font_size":18,"color":"202426","bold":false});
    for (index, slide) in ["two", "three", last].into_iter().enumerate() {
        document = transact(&document, json!([{"op":"add","path":format!("/deck/slides/{}/elements/-", index + 1),"value":text}])).unwrap()["document"].clone();
        document = run(json!({"op":"insert_part","document":document,"expected_revision":document["revision"],"slide_id":slide,"id":"rows","spec":example})).unwrap()["document"].clone();
    }
    document
}

/// `xml` without the elements that `gone` names.
fn without(xml: &str, gone: &dyn Fn(&roxmltree::Node) -> bool) -> String {
    let parsed = roxmltree::Document::parse(xml).unwrap();
    let mut ranges: Vec<_> = parsed.descendants().filter(|node| gone(node)).map(|node| node.range()).collect();
    ranges.reverse();
    let mut left = xml.to_owned();
    for range in ranges { left.replace_range(range, ""); }
    left
}

/// A slide with the creation ID that PowerPoint writes into it.
fn with_creation(xml: &str, creation: u32) -> String {
    assert!(xml.contains("</p:cSld>"));
    xml.replacen("</p:cSld>", &format!("<p:extLst><p:ext uri=\"{{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}}\"><p14:creationId xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" val=\"{creation}\"/></p:ext></p:extLst></p:cSld>"), 1)
}

/// What PowerPoint makes of a new file of AISlide whose slides were moved, copied and deleted there: the parts are named by the places of the slides, and
/// the slides keep their numbers. `order` has the number that each slide had and the one that it has now. Two different ones are those of a copy, which has
/// a creation ID and no notes. PowerPoint also writes the XML of the shapes anew, which this leaves as it is: that a part is current here does not show that it
/// is after a save there.
fn by_powerpoint(base64: &Value, order: &[(usize, usize)]) -> Value {
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let before = unpacked(base64).parts().clone();
    let text = |path: &str| String::from_utf8(before[path].clone()).unwrap();
    let mut parts = before.clone();
    parts.retain(|path, _| !path.starts_with("ppt/slides/"));
    let mut gone = Vec::new();
    for place in (1..).take_while(|place| before.contains_key(&format!("ppt/slides/slide{place}.xml"))).filter(|place| !order.contains(&(place + 255, place + 255))) {
        parts.remove(&format!("ppt/notesSlides/_rels/notesSlide{place}.xml.rels")).unwrap();
        gone.push(format!("ppt/notesSlides/notesSlide{place}.xml"));
        parts.remove(gone.last().unwrap()).unwrap();
    }
    let (mut rows, mut relations, mut types) = (String::new(), String::new(), String::new());
    for (index, (from, to)) in order.iter().enumerate() {
        let (old, new) = (from - 255, index + 1);
        let mut xml = text(&format!("ppt/slides/slide{old}.xml"));
        let mut slide_relations = text(&format!("ppt/slides/_rels/slide{old}.xml.rels"));
        if from == to {
            let path = format!("ppt/notesSlides/_rels/notesSlide{old}.xml.rels");
            let notes = text(&path).replace(&format!("slides/slide{old}.xml"), &format!("slides/slide{new}.xml"));
            parts.insert(path, notes.into_bytes());
        } else {
            xml = with_creation(&xml, 421787907);
            slide_relations = without(&slide_relations, &|node| node.attribute("Type").is_some_and(|kind| kind.ends_with("/notesSlide")));
        }
        parts.insert(format!("ppt/slides/slide{new}.xml"), xml.into_bytes());
        parts.insert(format!("ppt/slides/_rels/slide{new}.xml.rels"), slide_relations.into_bytes());
        rows.push_str(&format!("<p:sldId id=\"{to}\" r:id=\"rIdPlace{new}\"/>"));
        relations.push_str(&format!("<Relationship Id=\"rIdPlace{new}\" Type=\"{OFFICE}/slide\" Target=\"slides/slide{new}.xml\"/>"));
        types.push_str(&format!("<Override PartName=\"/ppt/slides/slide{new}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>"));
    }
    let main = text("ppt/presentation.xml");
    let list = roxmltree::Document::parse(&main).unwrap().descendants().find(|node| node.tag_name().name() == "sldIdLst").unwrap().range();
    parts.insert("ppt/presentation.xml".into(), format!("{}<p:sldIdLst>{rows}</p:sldIdLst>{}", &main[..list.start], &main[list.end..]).into_bytes());
    let main_relations = without(&text("ppt/_rels/presentation.xml.rels"), &|node| node.attribute("Type").is_some_and(|kind| kind.ends_with("/slide")));
    parts.insert("ppt/_rels/presentation.xml.rels".into(), main_relations.replace("</Relationships>", &format!("{relations}</Relationships>")).into_bytes());
    let left = without(&text("[Content_Types].xml"), &|node| node.attribute("PartName").is_some_and(|name| name.starts_with("/ppt/slides/") || gone.iter().any(|path| name.trim_start_matches('/') == path)));
    parts.insert("[Content_Types].xml".into(), left.replace("</Types>", &format!("{types}</Types>")).into_bytes());
    packed(&Package::from_parts(parts).unwrap())
}

/// The numbers of the slides in the order of the file.
fn numbers(package: &Package) -> Vec<u32> {
    roxmltree::Document::parse(package.text("ppt/presentation.xml").unwrap()).unwrap().descendants().filter(|node| node.tag_name().name() == "sldId").map(|node| node.attribute("id").unwrap().parse().unwrap()).collect()
}

fn record(package: &Package) -> String {
    let path = package.parts().keys().find(|path| path.starts_with("customXml/aislide-provenance") && path.ends_with(".xml")).unwrap();
    package.text(path).unwrap().to_owned()
}

/// A slide is moved, one is copied and one is deleted.
const REARRANGED: [(usize, usize); 4] = [(256, 256), (258, 258), (258, 260), (257, 257)];

#[test]
fn slides_keep_ids_and_parts_where_powerpoint_names_their_files_anew() {
    let mut package = unpacked(&save(&four_slides("four")));
    let path = "ppt/slides/slide2.xml";
    let xml = package.text(path).unwrap().to_owned();
    assert!(xml.contains("name=\"note\""));
    package.replace_part(path, xml.replace("name=\"note\"", "name=\"Renamed\"").into_bytes()).unwrap();
    let file = by_powerpoint(&packed(&package), &REARRANGED);
    let (document, warnings) = opened(&file);
    assert_eq!((ids(&document), &document["ids"]), (vec!["slide-1", "three", "slide-3", "two"], &json!({"last":0,"retired":["four"]})));
    assert_eq!(parts(&document), ["three/rows", "two/rows"]);
    assert!(document["parts"].as_array().unwrap().iter().all(|part| part["stale"] == false));
    assert!(elements(&document, 3).contains(&"note") && !elements(&document, 3).contains(&"Renamed"));
    assert!(matches!(&warnings[..], [warning] if warning.contains("parts four/rows") && !warning.contains("bindings") && !warning.contains("references")), "{warnings:?}");
    assert_eq!(save(&document), file, "a save without an edit");

    // The record of an edited file names the slides that the file has.
    let saved = save(&edited(&document, json!([{"op":"rename","slide_id":"slide-3","title":"A copy"}])));
    assert_eq!(record(&unpacked(&saved)).matches("<m:string>four</m:string>").count(), 1, "only as the ID of a removed slide");
    let (again, warnings) = opened(&saved);
    assert_eq!((ids(&again), &again["ids"], parts(&again), warnings), (ids(&document), &document["ids"], parts(&document), vec![]));
    assert_eq!(elements(&again, 3), elements(&document, 3));
    refused(edit(&again, json!([{"op":"insert","id":"four","title":"Another"}])), "four");
}

#[test]
fn what_belongs_to_a_slide_that_powerpoint_deleted_leaves_the_document() {
    let four = four_slides("four");
    let source = run(json!({"op":"ingest","input":{"name":"synthetic.csv","format":"csv","base64":STANDARD.encode("Label,Value\nOne,12\n")}})).unwrap();
    let binding = json!({"slide_id":"four","element_id":"note","field":"/text","source_id":source["id"],"source_sha256":source["sha256"],"locator":source["tables"][0]["locators"][0][1],"raw_value":"12","value":"12","transform":"display_scalar","stale":false});
    let bound = run(json!({"op":"new_document","id":"bound","deck":four["deck"],"parts":four["parts"],"sources":[source],"bindings":[binding]})).unwrap();
    let file = by_powerpoint(&save(&bound), &REARRANGED);
    let (document, warnings) = opened(&file);
    assert!(document["bindings"].as_array().is_none_or(|bindings| bindings.is_empty()));
    assert_eq!(document["sources"].as_array().unwrap().len(), 1);
    assert!(matches!(&warnings[..], [warning] if warning.contains("source bindings of four")), "{warnings:?}");
    assert_eq!(save(&document), file, "a save without an edit");
    let (again, warnings) = opened(&save(&edited(&document, json!([{"op":"rename","slide_id":"two","title":"Second"}]))));
    assert_eq!((ids(&again), warnings), (vec!["slide-1", "three", "slide-3", "two"], vec![]));

    // The managed references go with their page.
    let start = deck("cited");
    let cited = run(json!({"op":"set_references","document":start,"expected_revision":start["revision"],"expected_hash":start["hash"],"options":{"placement":"appendix","entries":[{"id":"learn","name":"Example","url":"https://example.com/","slide_ids":["slide-1"],"publish":true}]}})).unwrap()["document"].clone();
    let page = cited["references"]["slides"][0].as_str().unwrap();
    let file = by_powerpoint(&save(&cited), &[(256, 256)]);
    let (document, warnings) = opened(&file);
    assert_eq!((ids(&document), document.get("ids"), document["references"].is_null()), (vec!["slide-1"], None, true));
    assert!(matches!(&warnings[..], [warning] if warning.contains("the managed references") && warning.contains(page)), "{warnings:?}");
    assert_eq!(save(&document), file, "a save without an edit");
    assert_eq!(opened(&save(&edited(&document, json!([{"op":"rename","slide_id":"slide-1","title":"First"}])))).1, Vec::<String>::new());
}

#[test]
fn new_references_come_after_the_pages_that_powerpoint_left_are_deleted() {
    let entries: Vec<_> = (1..=12).map(|number| json!({"id":format!("entry-{number}"),"name":format!("Example {number}"),"url":format!("https://example.com/{number}"),"slide_ids":["slide-1"],"publish":true})).collect();
    let cite = |document: &Value| run(json!({"op":"set_references","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"placement":"appendix","entries":entries}})).map(|result| result["document"].clone());
    let cited = cite(&deck("pages")).unwrap();
    let pages = ids(&cited).len() - 1;
    assert!(pages > 1);
    // The last page is deleted.
    let kept: Vec<_> = (256..256 + pages).map(|number| (number, number)).collect();
    let (document, warnings) = opened(&by_powerpoint(&save(&cited), &kept));
    assert_eq!((ids(&document), document["references"].is_null()), (ids(&cited)[..pages].to_vec(), true));
    assert!(matches!(&warnings[..], [warning] if warning.contains(ids(&cited)[pages]) && warning.contains("their other pages")), "{warnings:?}");

    let marker = elements(&document, 0).iter().position(|id| *id == "aislide-ref-marker").unwrap();
    let unmarked = transact(&document, json!([{"op":"remove","path":format!("/deck/slides/0/elements/{marker}")}])).unwrap()["document"].clone();
    assert!(cite(&unmarked).unwrap_err().contains("reference appendix ID already exists"));
    let left: Vec<_> = ids(&unmarked)[1..].iter().map(|id| json!({"op":"remove","slide_id":id})).collect();
    assert_eq!(ids(&cite(&edited(&unmarked, json!(left))).unwrap()), ids(&cited));
}

#[test]
fn a_new_slide_with_the_number_of_an_empty_one_does_not_get_its_id() {
    let mut package = unpacked(&save(&edited(&deck("empty"), json!([{"op":"insert","id":"two","title":"Two"}]))));
    let path = "ppt/slides/slide2.xml";
    let empty = with_creation(package.text(path).unwrap(), 7);
    package.replace_part(path, empty.clone().into_bytes()).unwrap();
    let (document, warnings) = opened(&packed(&package));
    assert_eq!((ids(&document), document.get("ids"), warnings), (vec!["slide-1", "two"], None, vec![]), "both have no shapes");

    let shape = "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title 1\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"762000\" y=\"762000\"/><a:ext cx=\"3810000\" cy=\"381000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>New</a:t></a:r></a:p></p:txBody></p:sp></p:spTree>";
    assert!(empty.contains("</p:spTree>"));
    package.replace_part(path, empty.replace("</p:spTree>", shape).into_bytes()).unwrap();
    let file = packed(&package);
    let (document, _) = opened(&file);
    assert_eq!((ids(&document), &document["ids"]), (vec!["slide-1", "slide-2"], &json!({"last":0,"retired":["two"]})));
    assert_eq!(save(&document), file, "a save without an edit");
}

#[test]
fn a_number_that_went_to_another_slide_does_not_bring_the_id_along() {
    let saved = save(&four_slides("four"));
    // The number of the deleted slide is that of a copy of the first one now.
    let (document, warnings) = opened(&by_powerpoint(&saved, &[(256, 256), (257, 257), (258, 258), (256, 259)]));
    assert_eq!((ids(&document), &document["ids"]), (vec!["slide-1", "two", "three", "slide-4"], &json!({"last":0,"retired":["four"]})));
    assert_eq!((parts(&document), warnings.len()), (vec!["three/rows".to_owned(), "two/rows".to_owned()], 1));

    // PowerPoint gives the slides that it has saved creation IDs. They stay the same slides.
    let mut package = unpacked(&saved);
    let path = "ppt/slides/slide4.xml";
    let xml = with_creation(package.text(path).unwrap(), 7);
    package.replace_part(path, xml.into_bytes()).unwrap();
    let file = packed(&package);
    let (document, warnings) = opened(&file);
    assert_eq!((ids(&document), document.get("ids"), warnings), (vec!["slide-1", "two", "three", "four"], None, vec![]));
    assert_eq!(save(&document), file, "a save without an edit");
    // A copy that AISlide makes has the creation ID too.
    let copied = save(&edited(&document, json!([{"op":"duplicate","slide_id":"four","id":"again"}])));
    assert_eq!(unpacked(&copied).parts().values().filter(|part| String::from_utf8_lossy(part).contains("creationId")).count(), 2);
    let (document, warnings) = opened(&copied);
    assert_eq!((ids(&document), document.get("ids"), warnings), (vec!["slide-1", "two", "three", "four", "again"], None, vec![]));
    assert_eq!(parts(&document), ["again/rows", "four/rows", "three/rows", "two/rows"]);
}

#[test]
fn a_new_slide_gets_a_number_that_the_record_does_not_name() {
    let (document, _) = opened(&by_powerpoint(&save(&four_slides("four")), &[(256, 256), (257, 257)]));
    let added = edited(&document, json!([{"op":"insert","id":"new","title":"New"}]));
    let text = json!({"type":"text","id":"own-text","x":80,"y":80,"width":400,"height":40,"text":"Own","font_size":18,"color":"202426","bold":false});
    let saved = save(&transact(&added, json!([{"op":"add","path":"/deck/slides/2/elements/-","value":text}])).unwrap()["document"]);
    assert_eq!(numbers(&unpacked(&saved)), [256, 257, 260]);
    let (again, warnings) = opened(&saved);
    assert_eq!((ids(&again), warnings), (vec!["slide-1", "two", "new"], vec![]));
    assert!(elements(&again, 2).contains(&"own-text"));
}

#[test]
fn slides_with_one_number_open_by_their_places() {
    let mut package = unpacked(&save(&four_slides("four")));
    let path = "ppt/presentation.xml";
    let xml = package.text(path).unwrap().replace("id=\"259\"", "id=\"258\"");
    package.replace_part(path, xml.into_bytes()).unwrap();
    let file = packed(&package);
    let (document, warnings) = opened(&file);
    assert_eq!((ids(&document), parts(&document), warnings.len()), (vec!["slide-1", "two", "slide-3", "slide-4"], vec!["two/rows".to_owned()], 1));
    assert_eq!(save(&document), file, "a save without an edit");
}

#[test]
fn a_template_of_a_file_from_powerpoint_does_not_name_deleted_slides() {
    let (document, _) = opened(&by_powerpoint(&save(&four_slides("gone-slide")), &REARRANGED));
    let template = run(json!({"op":"export_template","document":document,"kind":"potx"})).unwrap()["base64"].clone();
    for (path, part) in unpacked(&template).parts() { assert!(!String::from_utf8_lossy(part).contains("gone-slide"), "{path}"); }
    let made = run(json!({"op":"import_template","id":"made","kind":"potx","base64":template,"options":null})).unwrap();
    assert_eq!((ids(&made), made.get("ids"), parts(&made)), (ids(&document), None, parts(&document)));
}
