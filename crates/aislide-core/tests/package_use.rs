//! What an edit takes out of a presentation leaves the file with it: the numbers of a chart, its workbook, a picture, a comment (issue 214). So does what the file
//! says about the former slides beside them: the picture of the first one, the list of titles and the authors of comments (issue 225).

use aislide_core::{document::{self, Document}, editing::{self, SlideOperation}, execute_request, package::Package, review::{self, InspectionCategory}};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

const SECRET: &str = "731987";
const RELS: &str = "ppt/slides/_rels/slide1.xml.rels";
const PICTURE: &str = "docProps/thumbnail.jpeg";
const PROPERTIES: &str = "docProps/app.xml";
/// What PowerPoint has saved (`powerpoint_files.rs`): seven slides, of which the last one has no title.
const SAVED: &[u8] = include_bytes!("fixtures/powerpoint/saved.pptx");
const REARRANGED: &[u8] = include_bytes!("fixtures/powerpoint/rearranged.pptx");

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

/// The file with a picture of its first slide, as PowerPoint saves one.
fn with_picture(bytes: &[u8]) -> Vec<u8> {
    let bytes = edited(bytes, |path, xml| match path {
        "_rels/.rels" => xml.replace("</Relationships>", "<Relationship Id=\"picture\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail\" Target=\"docProps/thumbnail.jpeg\"/></Relationships>"),
        "[Content_Types].xml" => xml.replace("</Types>", "<Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/></Types>"),
        _ => xml,
    });
    let mut parts = Package::open(bytes).unwrap().parts().clone();
    parts.insert(PICTURE.into(), b"SYNTHETIC PICTURE".to_vec());
    Package::from_parts(parts).unwrap().save().unwrap()
}

fn has_picture(bytes: &[u8]) -> bool {
    let package = Package::open(bytes.to_vec()).unwrap();
    let there = package.part(PICTURE).is_ok();
    assert_eq!(package.text("_rels/.rels").unwrap().contains("thumbnail"), there);
    there
}

/// The headings with their counts, and the entries of the list of titles.
fn listed(bytes: &[u8]) -> (Vec<String>, Vec<String>) {
    let package = Package::open(bytes.to_vec()).unwrap();
    let parsed = roxmltree::Document::parse(package.text(PROPERTIES).unwrap()).unwrap();
    let values = |list: &str| {
        let Some(list) = parsed.descendants().find(|node| node.tag_name().name() == list) else { return Vec::new() };
        let values: Vec<_> = list.descendants().filter(|node| ["lpstr", "i4"].contains(&node.tag_name().name())).map(|node| node.text().unwrap().to_owned()).collect();
        assert_eq!(list.first_element_child().unwrap().attribute("size"), Some(values.len().to_string().as_str()));
        values
    };
    (values("HeadingPairs"), values("TitlesOfParts"))
}

fn details(document: &Document) -> Vec<String> { review::inspect_document(document).unwrap().file_details }

fn change(document: &Document, mut request: Value) -> Document {
    request["document"] = serde_json::to_value(document).unwrap();
    if request["op"] != "transaction" { request["expected_revision"] = json!(document.revision); }
    serde_json::from_value(execute_request(request).unwrap()["document"].clone()).unwrap()
}

#[test]
fn the_picture_of_the_first_slide_goes_when_it_shows_something_else() {
    let shape = |id: &str| json!({"type":"rect","id":id,"x":40,"y":180,"width":300,"height":150,"fill":"008800"});
    let mut first = slide("one", json!([shape("box"), picture("logo", 10)]));
    first["notes"] = json!("Synthetic notes");
    let bytes = with_picture(&exported(json!([first, slide("two", json!([shape("other"), shape("third")]))])));
    let opened = open(&bytes);
    let ids: Vec<String> = opened.deck.slides.iter().map(|slide| slide.id.clone()).collect();
    assert_eq!(save(&opened), bytes, "without an edit the file stays as it is");
    assert_eq!(details(&opened), ["thumbnail"]);
    let comment = json!({"id":"note","author":"Synthetic reviewer","initials":"SR","timestamp":"2026-09-17T10:15:00Z","text":"Synthetic remark"});
    let replaced = |path: &str, value: &str| change(&opened, json!({"op":"transaction","transaction":{"expected_revision":opened.revision,"expected_hash":opened.hash,"operations":[{"op":"replace","path":path,"value":value}]}}));
    for (name, document, stays) in [
        ("another slide", apply(&opened, json!([{"op":"remove_elements","slide_id":ids[1],"ids":["other"]}])), true),
        ("the notes", apply(&opened, json!([{"op":"update_notes","slide_id":ids[0],"notes":"Other notes"}])), true),
        ("a comment", change(&opened, json!({"op":"add_comment","slide_id":ids[0],"comment":comment})), true),
        ("the last slide removed", slides(&opened, &[removed(&ids[1])]), true),
        ("an object", apply(&opened, json!([{"op":"remove_elements","slide_id":ids[0],"ids":["box"]}])), false),
        ("another first slide", slides(&opened, &[SlideOperation::Move { slide_id: ids[1].clone(), index: 0 }]), false),
        ("the first slide removed", slides(&opened, &[removed(&ids[0])]), false),
        ("the theme", replaced("/deck/design/theme/colors/accent1", "112233"), false),
        ("the layout", replaced("/deck/design/layouts/0/background", "112233"), false),
        ("the size of the page", change(&opened, json!({"op":"resize_canvas","width":1600,"height":900,"mode":"keep"})), false),
    ] {
        let saved = save(&document);
        assert_eq!(has_picture(&saved), stays, "{name}");
        assert_eq!(details(&document).contains(&"thumbnail".to_owned()), stays, "{name}");
        sound(&saved);
        assert_eq!(save(&open(&saved)), saved, "{name}");
    }
    let cleaned = clean(&opened, &[InspectionCategory::Definition]);
    assert!(!has_picture(&cleaned), "a clean copy never has it");
    sound(&cleaned);
}

#[test]
fn the_list_of_titles_has_those_of_the_slides() {
    let saved = open(SAVED);
    assert_eq!(details(&saved), ["slide_titles"]);
    let own = |numbers: &[usize]| {
        let all = ["1 手順（このスライドは触らない）", "2 動かすスライド", "3 消すスライド", "4 複製するスライド", "5 題名を直すスライド", "6 触らないスライド（グラフ）"];
        numbers.iter().map(|number| all[number - 1].to_owned()).collect::<Vec<_>>()
    };
    let with = |mut titles: Vec<String>, at: usize, title: &str| { titles.insert(at, title.into()); titles };
    let retitled = json!([{"op":"set_rich_text","slide_id":"slide-5","id":"s5-title","paragraphs":[{"runs":[{"text":"5 新しい <題名>"}]},{"runs":[{"text":"その続き"}]}]}]);
    for (name, bytes, titles) in [
        ("slide removed", save(&slides(&saved, &[removed("slide-3")])), with(own(&[1, 2, 4, 5, 6]), 5, "Slide 6")),
        ("slide moved", save(&slides(&saved, &[SlideOperation::Move { slide_id: "slide-2".into(), index: 6 }])), with(own(&[1, 3, 4, 5, 6, 2]), 5, "Slide 6")),
        ("title changed", save(&apply(&saved, retitled)), with(with(own(&[1, 2, 3, 4, 6]), 4, "5 新しい <題名> その続き"), 6, "Slide 7")),
        ("clean copy", clean(&saved, &[InspectionCategory::Definition]), with(own(&[1, 2, 3, 4, 5, 6]), 6, "Slide 7")),
    ] {
        assert_eq!(listed(&bytes), (vec!["スライド タイトル".to_owned(), titles.len().to_string()], titles), "{name}: no fonts and themes either");
        sound(&bytes);
        let again = open(&bytes);
        assert_eq!(save(&again), bytes, "{name}");
        // The list that AISlide writes has a form that it knows.
        let last = again.deck.slides.last().unwrap().id.clone();
        assert_eq!(listed(&save(&slides(&again, &[removed(&last)]))).1.len(), again.deck.slides.len() - 1, "{name}");
    }
    let rearranged = open(REARRANGED);
    assert_eq!(listed(&clean(&rearranged, &[InspectionCategory::Definition])).1[..5], listed(REARRANGED).1[3..8], "the titles are those that PowerPoint lists");
}

#[test]
fn a_list_of_titles_in_another_form_goes() {
    for (name, from, to) in [
        ("another number of slides", "<vt:i4>7</vt:i4>", "<vt:i4>6</vt:i4>"),
        ("no number", "<vt:i4>7</vt:i4>", "<vt:lpstr>many</vt:lpstr>"),
        ("one list alone", "HeadingPairs>", "Synthetic>"),
    ] {
        let file = edited(SAVED, |path, xml| if path == PROPERTIES { xml.replace(from, to) } else { xml });
        let opened = open(&file);
        assert_eq!(save(&opened), file, "{name}");
        for bytes in [save(&slides(&opened, &[removed("slide-3")])), clean(&opened, &[InspectionCategory::Definition])] {
            assert_eq!(listed(&bytes), (Vec::new(), Vec::new()), "{name}");
            assert!(Package::open(bytes.clone()).unwrap().text(PROPERTIES).unwrap().contains("<Application>Microsoft Office PowerPoint</Application>"), "{name}");
            sound(&bytes);
            assert_eq!(details(&open(&bytes)), Vec::<String>::new(), "{name}");
        }
    }
    let unread = edited(SAVED, |path, xml| if path == PROPERTIES { "3 消すスライド".into() } else { xml });
    let bytes = save(&slides(&open(&unread), &[removed("slide-3")]));
    assert!(Package::open(bytes.clone()).unwrap().part(PROPERTIES).is_err());
    sound(&bytes);
}

#[test]
fn the_list_of_link_addresses_goes() {
    const ADDRESS: &str = "https://example.com/former-address";
    let links = format!("<HLinks><vt:vector size=\"6\" baseType=\"variant\">{}<vt:variant><vt:lpwstr>{ADDRESS}</vt:lpwstr></vt:variant><vt:variant><vt:lpwstr/></vt:variant></vt:vector></HLinks>", "<vt:variant><vt:i4>0</vt:i4></vt:variant>".repeat(4));
    let beside = edited(SAVED, |path, xml| if path == PROPERTIES { xml.replace("</TitlesOfParts>", &format!("</TitlesOfParts>{links}")) } else { xml });
    let alone = edited(&beside, |path, xml| match (path == PROPERTIES, xml.find("<HeadingPairs>"), xml.find("<HLinks>")) {
        (true, Some(start), Some(end)) => format!("{}{}", &xml[..start], &xml[end..]),
        _ => xml,
    });
    for (name, file, titles) in [("beside the titles", beside, [6, 7]), ("alone", alone, [0, 0])] {
        let opened = open(&file);
        assert_eq!((save(&opened), holding(&file, ADDRESS)), (file.clone(), vec![PROPERTIES.to_owned()]), "{name}");
        for (bytes, titles) in [save(&slides(&opened, &[removed("slide-3")])), clean(&opened, &[InspectionCategory::Definition])].into_iter().zip(titles) {
            assert_eq!(holding(&bytes, ADDRESS), Vec::<String>::new(), "{name}");
            assert_eq!(listed(&bytes).1.len(), titles, "{name}");
            sound(&bytes);
            assert_eq!(save(&open(&bytes)), bytes, "{name}");
        }
    }
}

#[test]
fn an_author_goes_with_the_last_comment() {
    const NAMES: [&str; 2] = ["Synthetic Reviewer A", "Synthetic Reviewer B"];
    let deck = open(&exported(json!([slide("one", json!([])), slide("two", json!([]))]))).deck;
    let id = deck.slides[0].id.clone();
    let (mut legacy, mut modern) = (deck.clone(), deck);
    for (index, name) in NAMES.iter().enumerate() {
        let comment = json!({"id":format!("note-{index}"),"author":name,"initials":"SR","timestamp":"2026-09-17T10:15:00Z","text":"Synthetic remark"});
        legacy = aislide_core::comments::add(&legacy, &id, serde_json::from_value(comment).unwrap()).unwrap();
        let thread = json!({"type":"create","anchor":{"kind":"unknown"},"draft":{"author_name":name,"created":"2026-09-17T10:15:00Z","body":[{"runs":[{"text":"Synthetic remark"}]}]}});
        modern = aislide_core::comments::modern::apply(&modern, &id, serde_json::from_value(thread).unwrap()).unwrap();
    }
    for (kind, deck) in [("legacy", legacy), ("modern", modern)] {
        let bytes = aislide_core::pptx::export_pptx(&deck).unwrap();
        let mut document = open(&bytes);
        assert_eq!(details(&document), ["comment_authors"], "{kind}");
        for (index, name) in NAMES.iter().enumerate() {
            assert_eq!(holding(&save(&document), name).len(), 1, "{kind}");
            let review = document.deck.slides[0].review.clone().unwrap();
            document = match review.modern_threads {
                Some(threads) => change(&document, json!({"op":"modern_comment","slide_id":id,"operation":{"type":"remove","comment_id":threads[0].id}})),
                None => change(&document, json!({"op":"remove_comment","slide_id":id,"comment_id":review.comments[0].id})),
            };
            let saved = save(&document);
            assert_eq!(holding(&saved, name), Vec::<String>::new(), "{kind}");
            sound(&saved);
            let again = open(&saved);
            assert_eq!(save(&again), saved, "{kind}");
            let left = again.deck.slides[0].review.as_ref().map_or(0, |review| review.comments.len() + review.modern_threads.as_ref().map_or(0, Vec::len));
            assert_eq!(left, NAMES.len() - 1 - index, "{kind}");
        }
        let saved = save(&document);
        let package = Package::open(saved.clone()).unwrap();
        assert!(!package.parts().keys().any(|path| path.to_ascii_lowercase().contains("author") || path.starts_with("ppt/comments/")), "{kind}");
        assert!(!package.text("ppt/slides/slide1.xml").unwrap().contains("commentRel"), "{kind}");
        assert_eq!(details(&document), Vec::<String>::new(), "{kind}");
        // Somebody can comment again.
        let comment = json!({"id":"again","author":NAMES[0],"initials":"SR","timestamp":"2026-09-17T10:15:00Z","text":"Synthetic remark"});
        assert_eq!(holding(&save(&change(&open(&saved), json!({"op":"add_comment","slide_id":id,"comment":comment}))), NAMES[0]).len(), 1, "{kind}");
    }
}

#[test]
fn authors_that_the_file_already_had_without_a_comment_go_with_an_edit_and_a_clean_copy() {
    let deck = open(&exported(json!([slide("one", json!([picture("logo", 10)])), slide("two", json!([]))]))).deck;
    let id = deck.slides[0].id.clone();
    let comment = serde_json::from_value(json!({"id":"note","author":"Synthetic Reviewer","initials":"SR","timestamp":"2026-09-17T10:15:00Z","text":"Synthetic remark"})).unwrap();
    let bytes = aislide_core::pptx::export_pptx(&aislide_core::comments::add(&deck, &id, comment).unwrap()).unwrap();
    let left = edited(&bytes, |path, xml| match (path.starts_with("ppt/comments/"), xml.find("<p:cm "), xml.rfind("</p:cm>")) {
        (true, Some(start), Some(end)) => format!("{}{}", &xml[..start], &xml[end + "</p:cm>".len()..]),
        _ => xml,
    });
    let opened = open(&left);
    assert_eq!((save(&opened), details(&opened)), (left.clone(), vec!["comment_authors".to_owned()]));
    for bytes in [clean(&opened, &[InspectionCategory::Definition]), save(&apply(&opened, json!([{"op":"remove_elements","slide_id":id,"ids":["logo"]}])))] {
        assert_eq!(holding(&bytes, "Synthetic Reviewer"), Vec::<String>::new());
        sound(&bytes);
        open(&bytes);
    }
    let kept = clean(&open(&bytes), &[InspectionCategory::Definition]);
    assert_eq!(holding(&kept, "Synthetic Reviewer").len(), 1, "the author of a comment that stays is named");
}
