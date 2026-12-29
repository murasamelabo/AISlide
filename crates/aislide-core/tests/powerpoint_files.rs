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

/// The file with a report in its record: a section for the slide with the diagram, and one for a slide that is not there.
fn with_a_report(file: &[u8]) -> Vec<u8> {
    let field = |name: &str, value: &str| format!("<m:field name=\"{name}\">{value}</m:field>");
    let object = |fields: &[String]| format!("<m:object>{}</m:object>", fields.concat());
    let string = |name: &str, value: &str| field(name, &format!("<m:string>{value}</m:string>"));
    let sections = [("s10", "Ten"), ("s20", "Twenty")].map(|(id, title)| object(&[string("id", id), string("title", title), string("layout", "statement"), field("body", "<m:array><m:string>One sentence.</m:string></m:array>")])).concat();
    let input = object(&[string("title", "Synthetic"), string("subtitle", ""), string("period", ""), string("source", "Synthetic data"), field("sections", &format!("<m:array>{sections}</m:array>"))]);
    let report = field("report", &object(&[field("version", "<m:number>1</m:number>"), field("input", &input)]));
    let mut package = Package::open(file.to_vec()).unwrap();
    let path = "customXml/item1.xml";
    let mut xml = package.text(path).unwrap().to_owned();
    xml.insert_str(xml.rfind("</m:object>").unwrap(), &report);
    package.replace_part(path, xml.into_bytes()).unwrap();
    package.save().unwrap()
}

#[test]
fn a_report_follows_the_slides_that_powerpoint_has_saved() {
    for file in [SAVED, REARRANGED] {
        let file = with_a_report(file);
        let opened = open(&file);
        let sections: Vec<_> = opened["document"]["report"]["sections"].as_array().unwrap().iter().map(|section| section["id"].as_str().unwrap()).collect();
        assert_eq!((sections, &opened["document"]["ids"]["last"]), (vec!["s10"], &json!(20)));
        let told: Vec<_> = opened["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|warning| warning.starts_with("REPORT_")).collect();
        assert!(matches!(&told[..], [warning] if warning.starts_with("REPORT_SECTIONS_REMOVED") && warning.contains("s20 \"Twenty\"") && !warning.contains("s10")), "{told:?}");
        assert!(export(&opened["document"]) == file, "an unedited save gives the bytes of the file back");
        change_the_diagram(&opened);
    }
}

#[test]
fn a_changed_section_changes_its_own_slide_in_a_file_of_powerpoint() {
    for file in [SAVED, REARRANGED] {
        let opened = open(&with_a_report(file));
        let document = &opened["document"];
        let update = |document: &Value, title: &str| {
            let mut report = document["report"].clone();
            report["sections"][0]["title"] = json!(title);
            run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report}))
        };
        let same = update(document, "Ten");
        assert_eq!((&same["document"]["hash"], &same["slides"]["kept"]), (&document["hash"], &json!(["s10"])));
        let changed = update(document, "Ten of them");
        assert_eq!((&changed["slides"]["remade"], changed["slides"]["own"].as_array().unwrap().len()), (&json!(["s10"]), slides(&opened).len() - 1));
        // The report has never had the diagram that stands there, so it stays, and the sentence that the report has was never on the slide.
        let slide = changed["document"]["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == "s10").unwrap();
        assert!(changed.get("overwritten").is_none() && slide["elements"].as_array().unwrap().iter().any(|element| element["id"] == "flow-b0"), "{}", changed["overwritten"]);
        let kept = changed["kept_edits"].as_array().unwrap();
        assert!(kept.iter().all(|entry| entry["slide_id"] == "s10" && entry["what"] == "removed") && kept.iter().any(|entry| entry["was"] == "One sentence."), "{kept:?}");
        let bytes = export(&changed["document"]);
        let [was, now] = [export(document), bytes.clone()].map(|file| Package::open(file).unwrap());
        let parts = |package: &Package| package.parts().keys().filter(|path| path.starts_with("ppt/slides/slide")).cloned().collect::<Vec<_>>();
        assert_eq!((parts(&was), parts(&now).iter().filter(|path| was.part(path).unwrap() != now.part(path).unwrap()).count()), (parts(&now), 1));
        let again = open(&bytes);
        assert_eq!(again["document"]["deck"]["slides"].as_array().unwrap().len(), slides(&opened).len());
        assert_eq!(update(&again["document"], "Ten of them")["document"]["hash"], again["document"]["hash"]);
    }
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

/// PowerPoint writes the layouts of a design in its own way. A page that is composed there stands on them like those that were made before.
#[test]
fn a_page_is_composed_on_the_layouts_that_powerpoint_saved() {
    for file in [SAVED, REARRANGED] {
        let opened = open(file);
        let document = &opened["document"];
        let longer = run(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"insert","id":"page","title":"New"}]}))["document"].clone();
        let spec = json!({"title":"次の手順","footer":"見本","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"steps","items":[{"label":"確認"},{"label":"承認"}]}}});
        let result = run(json!({"op":"apply_operations","document":longer,"expected_revision":longer["revision"],"expected_hash":longer["hash"],"operations":[{"op":"compose_slide","slide_id":"page","id":"c","spec":spec}]}));
        assert!(!result["render_warnings"].to_string().contains("DESIGN_ARRANGEMENT_PLAIN"), "{}", result["render_warnings"]);
        let again = open(&export(&result["document"]));
        let pages = again["document"]["deck"]["slides"].as_array().unwrap();
        let [other, page] = ["s2-title", "c-title"].map(|title| pages.iter().find(|slide| slide["elements"][0]["id"] == title).unwrap());
        for field in ["layout_id", "inherit_background", "hide_master_graphics"] { assert_eq!(page[field], other[field], "{field}"); }
        for field in ["x", "y", "width", "height", "font_size", "color"] { assert_eq!(page["elements"][0][field], other["elements"][0][field], "{field}"); }
        // The design tokens and the layout patterns describe this page.
        let tokens = run(json!({"op":"design_tokens","deck":document["deck"]}));
        let slot = run(json!({"op":"resolve_layout_pattern","pattern_id":"focus/full","design":document["deck"]["design"]}))["slots"][0]["frame"].clone();
        let part = page["elements"].as_array().unwrap().iter().find(|element| element["id"] == "c-primary").unwrap();
        for field in ["x", "y", "width", "height"] {
            assert_eq!(page["elements"][0][field].as_f64().map(f64::round), tokens["frames"]["title"][field].as_f64().map(f64::round), "{field}");
            assert_eq!(part[field].as_f64().map(f64::round), slot[field].as_f64(), "{field}");
        }
        assert!(again["document"]["parts"].as_array().unwrap().iter().all(|part| part["stale"] == false));
    }
}
