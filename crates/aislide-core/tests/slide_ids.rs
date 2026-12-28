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
    let envelope = json!({"format":"aislide.session","version":2,"capacity_profile":"large","document":removed["document"],"past":[removed["receipt"]],"future":[],"history_boundary":null});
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
    assert!(record.contains("ppt/slides/slide2.xml"));
    package.replace_part(&path, record.replace("ppt/slides/slide2.xml", "ppt/slides/other.xml").into_bytes()).unwrap();
    let opened = open(&json!(STANDARD.encode(package.save().unwrap())));
    assert_eq!(ids(&opened), ["slide-1", "slide-2-native-1"]);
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
    let named = |document: &Value| document["report"]["sections"].as_array().unwrap().iter().map(|section| section["id"].clone()).collect::<Vec<_>>();
    assert_eq!(named(&made), ["s1", "s5", "s9"]);
    let short = update(&made, &sections[..2], json!(["s9"]));
    assert_eq!((ids(&short), &short["ids"]), (vec!["slide-1", "slide-2"], &json!({"last":12,"retired":["slide-3"]})));
    refused(edit(&short, json!([{"op":"insert","id":"slide-3","title":"Own"}])), "slide-3");
    // The section is a new one, though its slide has the name that goes by the place.
    let long = update(&short, &[&sections[..2], &[serde_json::to_value(&report(3).sections[2]).unwrap()]].concat(), json!([]));
    assert_eq!((ids(&long), &long["ids"], named(&long)), (vec!["slide-1", "slide-2", "slide-3"], &json!({"last":12}), vec![json!("s1"), json!("s5"), json!("s13")]));
    // The slides that are added by hand end the link to the report, and get none of its ids.
    let own = edited(&long, json!([{"op":"insert","title":"Own"}]));
    assert!(ids(&own).contains(&"s17") && own["report"].is_null(), "{:?}", ids(&own));

    // A client can bring the slides together with their report. It is the same while the presentation has the slides of its report, and only then.
    let bring = |document: &Value| transact(document, json!([{"op":"replace","path":"/deck","value":made["deck"]}, {"op":"add","path":"/report","value":made["report"]}]));
    assert_eq!(ids(&bring(&short).unwrap()["document"]), ["slide-1", "slide-2", "slide-3"]);
    let cut = edited(&made, json!([{"op":"remove","slide_id":"slide-3"}]));
    assert!(cut["report"].is_null());
    refused(bring(&cut), "slide-3");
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
