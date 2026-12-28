//! What an edit takes out of a presentation leaves the file with it: the numbers of a chart, its workbook, a picture, a comment (issue 214).

use aislide_core::{document::{self, Document}, editing::{self, SlideOperation}, execute_request, package::Package, review::{self, InspectionCategory}};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

const SECRET: &str = "731987";
const RELS: &str = "ppt/slides/_rels/slide1.xml.rels";

fn png(shade: u8) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(4, 4, image::Rgb([shade, 40, 90])).write_to(&mut buffer, image::ImageFormat::Png).unwrap();
    STANDARD.encode(buffer.into_inner())
}

fn chart(id: &str, value: f64) -> Value {
    json!({"type":"chart","id":id,"x":64,"y":140,"width":500,"height":300,"kind":"column","categories":["Q1","Q2"],
        "series":[{"name":"Actual","values":[value,12],"color":"087F73"}]})
}

fn picture(id: &str, shade: u8) -> Value {
    json!({"type":"picture","id":id,"x":700,"y":140,"width":80,"height":80,"base64":png(shade),"mime_type":"image/png","alt":"Synthetic raster"})
}

fn slide(id: &str, elements: Value) -> Value { json!({"id":id,"title":id,"background":"FFFFFF","notes":"","elements":elements}) }

fn exported(slides: Value) -> Vec<u8> {
    let deck = json!({"version":1,"title":"Synthetic","width":1280,"height":720,"slides":slides});
    aislide_core::pptx::export_pptx(&serde_json::from_value(deck).unwrap()).unwrap()
}

fn open(bytes: &[u8]) -> Document {
    serde_json::from_value(document::open_presentation("opened".into(), bytes.to_vec()).unwrap()["document"].clone()).unwrap()
}

fn save(document: &Document) -> Vec<u8> {
    STANDARD.decode(document::export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap()
}

fn apply(document: &Document, operations: Value) -> Document {
    let result = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document.revision,"expected_hash":document.hash,"operations":operations})).unwrap();
    serde_json::from_value(result["document"].clone()).unwrap()
}

fn slides(document: &Document, operations: &[SlideOperation]) -> Document { editing::slides(document, document.revision, operations).unwrap().document }

fn removed(slide_id: &str) -> SlideOperation { SlideOperation::Remove { slide_id: slide_id.into() } }

/// The parts that hold `words`, also inside the workbooks of charts.
fn holding(bytes: &[u8], words: &str) -> Vec<String> {
    let package = Package::open(bytes.to_vec()).unwrap();
    let mut found = Vec::new();
    for (path, data) in package.parts() {
        if data.starts_with(b"PK") { found.extend(holding(data, words).into_iter().map(|inner| format!("{path}!{inner}"))); }
        else if data.windows(words.len()).any(|window| window == words.as_bytes()) { found.push(path.clone()); }
    }
    found
}

/// Every relationship leads to a part, and every part that is declared is there.
fn sound(bytes: &[u8]) {
    let package = Package::open(bytes.to_vec()).unwrap();
    for (path, _) in package.parts().iter().filter(|(path, _)| path.ends_with(".rels")) {
        let (folder, _) = path.split_once("_rels/").unwrap();
        for node in roxmltree::Document::parse(package.text(path).unwrap()).unwrap().descendants().filter(|node| node.has_attribute("Target") && node.attribute("TargetMode") != Some("External")) {
            let target = node.attribute("Target").unwrap();
            let mut place: Vec<&str> = if target.starts_with('/') { Vec::new() } else { folder.split('/').filter(|name| !name.is_empty()).collect() };
            for name in target.split('/').filter(|name| !name.is_empty()) { if name == ".." { place.pop().unwrap(); } else { place.push(name); } }
            assert!(package.part(&place.join("/")).is_ok(), "{path}: {target}");
        }
    }
    for node in roxmltree::Document::parse(package.text("[Content_Types].xml").unwrap()).unwrap().descendants() {
        if let Some(name) = node.attribute("PartName") { assert!(package.part(name.trim_start_matches('/')).is_ok(), "{name}"); }
    }
}

fn clean(document: &Document, categories: &[InspectionCategory]) -> Vec<u8> {
    let options = review::CleanCopyOptions { new_document_id: "clean".into(), categories: categories.iter().copied().collect(), confirmed: true };
    review::export_clean_copy(document, &options).unwrap().bytes
}

fn unused(document: &Document) -> usize {
    review::inspect_document(document).unwrap().findings.iter().find(|finding| finding.category == InspectionCategory::UnusedMedia).unwrap().count
}

fn edited(bytes: &[u8], edit: impl Fn(&str, String) -> String) -> Vec<u8> {
    let parts = Package::open(bytes.to_vec()).unwrap().parts().iter().map(|(path, data)| {
        let data = if path.ends_with(".xml") || path.ends_with(".rels") { edit(path, String::from_utf8(data.clone()).unwrap()).into_bytes() } else { data.clone() };
        (path.clone(), data)
    }).collect();
    Package::from_parts(parts).unwrap().save().unwrap()
}

#[test]
fn the_old_numbers_of_a_chart_leave_the_file() {
    let bytes = exported(json!([slide("one", json!([chart("trend", 731987.0), picture("logo", 10)])), slide("two", json!([]))]));
    let opened = open(&bytes);
    assert_eq!(holding(&bytes, SECRET).len(), 2, "the chart and its workbook have the number");
    let id = opened.deck.slides[0].id.clone();
    for (name, document) in [
        ("other values", apply(&opened, json!([{"op":"update_chart","slide_id":id,"id":"trend","series":[{"name":"Actual","values":[3,12],"color":"087F73"}]}]))),
        ("chart removed", apply(&opened, json!([{"op":"remove_elements","slide_id":id,"ids":["trend"]}]))),
        ("slide removed", slides(&opened, &[removed(&id)])),
        ("copy edited, first slide removed", {
            let copied = slides(&opened, &[SlideOperation::Duplicate { slide_id: id.clone(), id: Some("copy".into()) }]);
            let trend = copied.deck.slides.iter().find(|slide| slide.id == "copy").unwrap().elements.iter().map(|element| serde_json::to_value(element).unwrap()).find(|element| element["type"] == "chart").unwrap()["id"].clone();
            slides(&apply(&copied, json!([{"op":"update_chart","slide_id":"copy","id":trend,"series":[{"name":"Actual","values":[3,12],"color":"087F73"}]}])), &[removed(&id)])
        }),
    ] {
        let saved = save(&document);
        assert_eq!(holding(&saved, SECRET), Vec::<String>::new(), "{name}");
        sound(&saved);
        assert_eq!(unused(&document), 0, "{name}");
        assert_eq!(holding(&clean(&document, &[InspectionCategory::UnusedMedia]), SECRET), Vec::<String>::new(), "{name}, clean copy");
        assert_eq!(save(&open(&saved)), saved, "{name}");
    }
    assert_eq!(save(&opened), bytes, "without an edit the file stays as it is");
}

#[test]
fn what_another_slide_still_uses_stays() {
    // Both slides show the same chart part and the same picture, as PowerPoint may write them.
    let bytes = exported(json!([slide("one", json!([chart("trend", 731987.0), picture("logo", 10)])), slide("two", json!([chart("trend", 731987.0), picture("logo", 10)]))]));
    let shared = edited(&bytes, |path, xml| if path == "ppt/slides/_rels/slide2.xml.rels" { xml.replace("chart2.xml", "chart1.xml") } else { xml });
    let opened = open(&shared);
    let id = opened.deck.slides[0].id.clone();
    for document in [apply(&opened, json!([{"op":"remove_elements","slide_id":id,"ids":["trend","logo"]}])), slides(&opened, &[removed(&id)])] {
        let saved = save(&document);
        let package = Package::open(saved.clone()).unwrap();
        for path in ["ppt/charts/chart1.xml", "ppt/embeddings/chart1.xlsx"] { assert!(package.part(path).is_ok(), "{path}"); }
        assert_eq!(package.parts().keys().filter(|path| path.starts_with("ppt/media/")).count(), 1);
        sound(&saved);
        let last = open(&saved).deck.slides.last().unwrap().elements.len();
        assert_eq!(last, 2);
    }
}

#[test]
fn pictures_and_comments_leave_with_what_showed_them() {
    let bytes = exported(json!([slide("one", json!([picture("logo", 10)])), slide("two", json!([]))]));
    let opened = open(&bytes);
    let id = opened.deck.slides[0].id.clone();
    let media = |bytes: &[u8]| Package::open(bytes.to_vec()).unwrap().parts().iter().filter(|(path, _)| path.starts_with("ppt/media/")).map(|(_, data)| STANDARD.encode(data)).collect::<Vec<_>>();
    assert_eq!(media(&bytes), [png(10)]);
    let mut deck = serde_json::to_value(&opened.deck).unwrap();
    deck["slides"][0]["elements"][0]["base64"] = json!(png(200));
    let replaced = execute_request(json!({"op":"transaction","document":opened,"transaction":{"expected_revision":opened.revision,"expected_hash":opened.hash,"operations":[{"op":"replace","path":"/deck","value":deck}]}})).unwrap();
    assert_eq!(media(&save(&serde_json::from_value(replaced["document"].clone()).unwrap())), [png(200)]);
    assert!(media(&save(&apply(&opened, json!([{"op":"remove_elements","slide_id":id,"ids":["logo"]}])))).is_empty());
    assert!(media(&save(&slides(&opened, &[removed(&id)]))).is_empty());

    let comment = serde_json::from_value(json!({"id":"note","author":"Synthetic reviewer","initials":"SR","timestamp":"2026-09-17T10:15:00Z","text":"CONFIDENTIAL REMARK","x":20,"y":40})).unwrap();
    let bytes = aislide_core::pptx::export_pptx(&aislide_core::comments::add(&opened.deck, &id, comment).unwrap()).unwrap();
    assert_eq!(holding(&bytes, "CONFIDENTIAL REMARK").len(), 1);
    let opened = open(&bytes);
    let saved = save(&slides(&opened, &[removed(&opened.deck.slides[0].id)]));
    assert_eq!(holding(&saved, "CONFIDENTIAL REMARK"), Vec::<String>::new());
    sound(&saved);
}

#[test]
fn what_the_file_already_did_not_use_is_found_and_left_out_of_a_clean_copy() {
    // The version before left the old chart in the file and its relationship on the slide. Nothing shows it.
    let bytes = exported(json!([slide("one", json!([{"type":"rect","id":"box","x":40,"y":180,"width":300,"height":150,"fill":"008800"}, chart("trend", 731987.0), chart("other", 5.0)]))]));
    let left = edited(&bytes, |path, xml| {
        if path != "ppt/slides/slide1.xml" { return xml; }
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        let frame = parsed.descendants().find(|node| node.tag_name().name() == "graphicFrame").unwrap().range();
        format!("{}{}", &xml[..frame.start], &xml[frame.end..])
    });
    let opened = open(&left);
    assert_eq!(holding(&left, SECRET).len(), 2);
    assert_eq!(unused(&opened), 4, "the chart and its workbook, in the deck of today and in the file as opened");
    let id = opened.deck.slides[0].id.clone();
    let moved = save(&apply(&opened, json!([{"op":"remove_elements","slide_id":id,"ids":["box"]}])));
    assert_eq!(holding(&moved, SECRET).len(), 2, "an edit of something else leaves alone what it did not take out");
    let cleaned = clean(&opened, &[InspectionCategory::UnusedMedia]);
    assert_eq!(holding(&cleaned, SECRET), Vec::<String>::new());
    assert!(Package::open(cleaned.clone()).unwrap().text(RELS).unwrap().contains("chart2.xml"), "the chart that is shown stays");
    sound(&cleaned);
    assert_eq!(unused(&open(&cleaned)), 0);
}

#[test]
fn a_clean_copy_without_the_objects_beside_the_slide_has_no_data_of_them() {
    let mut beside = chart("trend", 731987.0);
    beside["x"] = json!(100);
    let bytes = exported(json!([slide("one", json!([beside, chart("other", 5.0)]))]));
    // Only the first chart is put beside the slide.
    let bytes = edited(&bytes, |path, xml| if path == "ppt/slides/slide1.xml" { xml.replace("x=\"952500\"", "x=\"20000000\"") } else { xml });
    let cleaned = clean(&open(&bytes), &[InspectionCategory::OffSlide]);
    assert_eq!(holding(&cleaned, SECRET), Vec::<String>::new());
    assert!(!holding(&cleaned, "Actual").is_empty(), "the chart on the slide stays");
    sound(&cleaned);
}

#[test]
fn a_relationship_that_cannot_be_followed_does_not_stop_an_edit() {
    let bytes = exported(json!([slide("one", json!([chart("trend", 731987.0)]))]));
    let odd = edited(&bytes, |path, xml| if path == RELS { xml.replace("</Relationships>", "<Relationship Id=\"odd\" Type=\"urn:vendor:odd\" Target=\"../media/a%20b.bin\"/></Relationships>") } else { xml });
    let opened = open(&odd);
    let id = opened.deck.slides[0].id.clone();
    let saved = save(&apply(&opened, json!([{"op":"remove_elements","slide_id":id,"ids":["trend"]}])));
    assert_eq!(holding(&saved, SECRET), Vec::<String>::new());
    assert!(Package::open(saved).unwrap().text(RELS).unwrap().contains("urn:vendor:odd"));
}

#[test]
fn a_chart_with_more_values_than_can_be_read_stops_nothing() {
    let bytes = exported(json!([slide("one", json!([chart("trend", 731987.0), chart("other", 5.0)]))]));
    let points: String = (0..40_000).map(|index| format!("<c:pt idx=\"{index}\"><c:v>1</c:v></c:pt>")).collect();
    let large = edited(&bytes, |path, xml| if path == "ppt/charts/chart2.xml" { xml.replacen("</c:numCache>", &format!("{points}</c:numCache>"), 1) } else { xml });
    let opened = open(&large);
    let id = opened.deck.slides[0].id.clone();
    assert_eq!(unused(&opened), 0);
    clean(&opened, &[InspectionCategory::CustomXml]);
    let copied = slides(&opened, &[SlideOperation::Duplicate { slide_id: id.clone(), id: Some("copy".into()) }]);
    let saved = save(&slides(&copied, &[removed(&id)]));
    sound(&saved);
    let package = Package::open(saved).unwrap();
    let kept = package.parts().iter().filter(|(_, data)| data.windows(18).any(|window| window == b"<c:pt idx=\"39999\">")).count();
    assert_eq!(kept, 1, "the copy has its chart, the removed slide has none");
}
