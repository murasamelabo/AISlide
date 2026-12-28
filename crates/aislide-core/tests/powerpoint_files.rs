//! Two files that PowerPoint itself has saved. AISlide made the presentation, with invented content: seven slides, of which the last one has a managed
//! diagram. `saved.pptx` was opened in PowerPoint and saved without an edit. For `rearranged.pptx` slide 2 was moved to the end, slide 3 deleted and
//! slide 4 duplicated there, and the title of slide 5 got two more letters. The name of the author and the label of the organization were taken out
//! afterwards. The record of AISlide (`customXml/item1.xml`), which PowerPoint keeps byte for byte, is the one that AISlide writes for this presentation:
//! where the version of the record changes, export the presentation again and put its record in.

use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

const SAVED: &[u8] = include_bytes!("fixtures/powerpoint/saved.pptx");
const REARRANGED: &[u8] = include_bytes!("fixtures/powerpoint/rearranged.pptx");

fn run(request: Value) -> Value { execute_request(request).unwrap_or_else(|error| panic!("{error}")) }
fn open(file: &[u8]) -> Value { run(json!({"op":"open_presentation","id":"opened","base64":STANDARD.encode(file)})) }
fn export(document: &Value) -> Vec<u8> { STANDARD.decode(run(json!({"op":"export_presentation","document":document}))["base64"].as_str().unwrap()).unwrap() }

/// Each slide with its first element.
fn slides(opened: &Value) -> Vec<(String, String)> {
    let own = |value: &Value| value["id"].as_str().unwrap().to_owned();
    opened["document"]["deck"]["slides"].as_array().unwrap().iter().map(|slide| (own(slide), own(&slide["elements"][0]))).collect()
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> { expected.iter().map(|(slide, element)| (slide.to_string(), element.to_string())).collect() }

/// Gives the second box of the diagram another word, saves and opens the file again.
fn change_the_diagram(opened: &Value) {
    let document = &opened["document"];
    assert_eq!((document["parts"].as_array().unwrap().len(), &document["parts"][0]["stale"]), (1, &json!(false)));
    let slide = document["parts"][0]["slide_id"].as_str().unwrap();
    assert_eq!((slide, &document["parts"][0]["element_id"]), ("s10", &json!("flow-b0")));
    let mut node = document["parts"][0]["spec"]["data"]["graph"]["nodes"][1].clone();
    node["label"] = json!("承認");
    let updated = run(json!({"op":"apply_graph","document":document,"expected_revision":document["revision"],"slide_id":slide,"id":"flow-b0","operations":[{"op":"put_node","node":node}]}));
    let again = open(&export(&updated["document"]));
    assert_eq!(slides(&again), slides(opened));
    assert_eq!((&again["document"]["parts"][0]["stale"], &again["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][1]["label"]), (&json!(false), &json!("承認")));
}

#[test]
fn a_file_that_powerpoint_saved_without_an_edit_is_as_before() {
    let opened = open(SAVED);
    assert_eq!(slides(&opened), pairs(&[("slide-1", "s1-title"), ("slide-2", "s2-title"), ("slide-3", "s3-title"), ("slide-4", "s4-title"), ("slide-5", "s5-title"), ("slide-6", "s6-title"), ("s10", "flow-title")]));
    assert!(!opened["warnings"].to_string().contains("SLIDES_REMOVED_ELSEWHERE"), "{}", opened["warnings"]);
    assert!(export(&opened["document"]) == SAVED, "an unedited save gives the bytes of the file back");
    change_the_diagram(&opened);
}

#[test]
fn slides_that_were_rearranged_in_powerpoint_are_the_same_ones() {
    let opened = open(REARRANGED);
    let mut found = slides(&opened);
    // The copy is a new slide, whose shapes have the names of those that they were copied from.
    let copy = found.remove(2);
    assert_eq!(copy.1, "s4-title");
    assert!(!(1..=6).any(|number| copy.0 == format!("slide-{number}")) && copy.0 != "s10", "{}", copy.0);
    assert_eq!(found, pairs(&[("slide-1", "s1-title"), ("slide-4", "s4-title"), ("slide-5", "s5-title"), ("slide-6", "s6-title"), ("s10", "flow-title"), ("slide-2", "s2-title")]));
    assert_eq!(opened["document"]["deck"]["slides"][3]["elements"][0]["text"].as_str().unwrap().chars().last(), Some('た'));
    assert!(export(&opened["document"]) == REARRANGED, "an unedited save gives the bytes of the file back");
    change_the_diagram(&opened);
}

#[test]
fn the_files_name_nobody() {
    for file in [SAVED, REARRANGED] {
        let package = Package::open(file.to_vec()).unwrap();
        for part in package.parts().keys() {
            assert!(!part.starts_with("docMetadata/"), "{part}");
            if part.starts_with("docProps/") { let text = package.text(part).unwrap(); assert!(!text.contains("lastModifiedBy") && !text.contains("creator") && !text.contains("<Company>") && !text.contains("<Manager>"), "{part}"); }
        }
    }
}
