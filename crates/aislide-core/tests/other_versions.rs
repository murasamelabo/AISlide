//! Presentations with a record of another version of AISlide: they open like any other presentation, and that record goes with the first edit.
use aislide_core::{document::Document, execute_request, package::Package, review};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

const FAMILY: &str = "urn:aislide:provenance:";
const CODE: &str = "PROVENANCE_FROM_OTHER_VERSION";
/// Words that only the record has.
const SECRET: &str = "Synthetic confidential source";

fn run(request: Value) -> Value { execute_request(request).unwrap() }

fn decoded(answer: &Value) -> Vec<u8> { STANDARD.decode(answer["base64"].as_str().unwrap()).unwrap() }

fn opened(bytes: &[u8]) -> Value { run(json!({"op":"open_presentation","id":"other","base64":STANDARD.encode(bytes)})) }

fn exported(document: &Value) -> Vec<u8> { decoded(&run(json!({"op":"export_presentation","document":document}))) }

fn changed(document: &Value, operations: Value) -> Value {
    run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}}))["document"].clone()
}

/// The parts of the package that are records, with their namespaces.
fn records(package: &Package) -> Vec<(String, String)> {
    package.parts().iter().filter(|(path, _)| path.starts_with("customXml/")).filter_map(|(path, bytes)| {
        let xml = std::str::from_utf8(bytes).ok()?;
        let start = xml.find("urn:aislide:provenance")?;
        Some((path.clone(), xml[start..].split('"').next().unwrap().to_owned()))
    }).collect()
}

/// A deck of this version with everything that its record can have but a creation record, and the presentation of it.
fn made() -> (Value, Package) {
    let source = run(json!({"op":"ingest","input":{"name":format!("{SECRET}.csv"),"format":"csv","base64":STANDARD.encode("Label,Value\nOne,12\n")}}));
    let created = run(json!({"op":"create_presentation","id":"made","title":"Made","setup":{}}));
    let example = run(json!({"op":"part_catalog"}))["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "list/icon-rows").unwrap()["example"].clone();
    let document = run(json!({"op":"insert_part","document":created,"expected_revision":created["revision"],"slide_id":created["deck"]["slides"][0]["id"],"id":"rows","spec":example}))["document"].clone();
    let document = changed(&document, json!([{"op":"replace","path":"/sources","value":[source]}]));
    let document = run(json!({"op":"set_references","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{
        "placement":"appendix_only","title":"References","entries":[{"id":"ref-a","name":"Source A","url":"https://example.com/a","slide_ids":[document["deck"]["slides"][0]["id"]],"publish":true}]}}))["document"].clone();
    let package = Package::open(exported(&document)).unwrap();
    (document, package)
}

/// The presentation with its record as another version wrote it.
fn written_by(package: &Package, rewrite: &dyn Fn(&str) -> String) -> Vec<u8> {
    let [(path, _)] = &records(package)[..] else { panic!("one record") };
    let mut package = package.clone();
    let xml = rewrite(package.text(path).unwrap());
    package.replace_part(path, xml.into_bytes()).unwrap();
    package.save().unwrap()
}

fn version(number: &'static str) -> impl Fn(&str) -> String { move |xml| xml.replace(&format!("{FAMILY}3"), &format!("{FAMILY}{number}")) }

#[test]
fn a_presentation_of_another_version_opens_like_any_other() {
    let (document, package) = made();
    assert_eq!(records(&package).iter().map(|(_, namespace)| namespace.as_str()).collect::<Vec<_>>(), [format!("{FAMILY}3")]);
    let own = opened(&package.save().unwrap());
    assert!(!own["warnings"].to_string().contains(CODE));
    for field in ["parts", "sources"] { assert_eq!(own["document"][field].as_array().unwrap().len(), 1, "{field}"); }
    assert!(own["document"]["references"].is_object());
    let rewrites: [(&str, Box<dyn Fn(&str) -> String>); 5] = [
        ("the version before", Box::new(version("2"))),
        ("a later one", Box::new(version("4"))),
        ("its namespace in another spelling", Box::new(version("&#49;"))),
        // Whatever such a record has, and whether it can be read at all.
        ("unknown fields", Box::new(|xml| version("1")(xml).replacen("<m:object>", "<m:object><m:field name=\"unknown\"><m:list/></m:field>", 1))),
        ("no end", Box::new(|xml| version("1")(xml).replace("</m:provenance>", ""))),
    ];
    for (what, rewrite) in &rewrites {
        let bytes = written_by(&package, rewrite);
        let answer = opened(&bytes);
        let warnings: Vec<_> = answer["warnings"].as_array().unwrap().iter().filter(|warning| warning.as_str().unwrap().starts_with(CODE)).collect();
        assert_eq!(warnings.len(), 1, "{what}: {}", answer["warnings"]);
        let document_opened = &answer["document"];
        for field in ["parts", "sources", "bindings"] { assert!(document_opened[field].as_array().is_none_or(|entries| entries.is_empty()), "{what}: {field}"); }
        for field in ["references", "guided_record"] { assert!(document_opened[field].is_null(), "{what}: {field}"); }
        let pages = |document: &Value| document["deck"]["slides"].as_array().unwrap().iter().map(|slide| (slide["title"].clone(), slide["elements"].as_array().unwrap().len())).collect::<Vec<_>>();
        assert_eq!(pages(document_opened), pages(&document), "{what}");
        assert!(exported(document_opened) == bytes, "{what}: a save without an edit");
    }
}

/// What an edited presentation says is in its slides. The record of another version is not brought up to date, and must not stay beside them.
#[test]
fn the_first_edit_removes_the_record_of_another_version() {
    let (_, package) = made();
    let bytes = written_by(&package, &version("1"));
    assert!(Package::open(bytes.clone()).unwrap().parts().values().any(|part| String::from_utf8_lossy(part).contains(SECRET)));
    let document = opened(&bytes)["document"].clone();
    let slide = document["deck"]["slides"][0]["id"].clone();
    let example = run(json!({"op":"part_catalog"}))["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "flow/cards").unwrap()["example"].clone();
    let source = run(json!({"op":"ingest","input":{"name":"new.csv","format":"csv","base64":STANDARD.encode("Label,Value\nOne,1\n")}}));
    let own = format!("{FAMILY}3");
    for (what, edited, left) in [
        ("another title", changed(&document, json!([{"op":"replace","path":"/deck/slides/0/title","value":"Edited"}])), vec![]),
        ("another theme", changed(&document, json!([{"op":"replace","path":"/deck/design/theme/colors/accent1","value":"123456"}])), vec![]),
        ("a new part", run(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":slide,"id":"new","spec":example}))["document"].clone(), vec![own.as_str()]),
        // The slides stay as they are here: only the record has something to say.
        ("a new source", changed(&document, json!([{"op":"replace","path":"/sources","value":[source]}])), vec![own.as_str()]),
    ] {
        let saved = exported(&edited);
        let package = Package::open(saved.clone()).unwrap();
        assert_eq!(records(&package).iter().map(|(_, namespace)| namespace.as_str()).collect::<Vec<_>>(), left, "{what}");
        for (path, part) in package.parts() { assert!(!String::from_utf8_lossy(part).contains(SECRET), "{what}: {path}"); }
        for path in ["ppt/_rels/presentation.xml.rels", "[Content_Types].xml"] { assert_eq!(package.text(path).unwrap().matches("aislide-provenance").count(), left.len(), "{what}: {path}"); }
        let again = opened(&saved);
        assert!(!again["warnings"].to_string().contains(CODE), "{what}: {}", again["warnings"]);
        // The file of a project stays as it was opened while its slides do: what else is new is in the other file.
        if what == "a new source" { continue; }
        let project = run(json!({"op":"export_project","document":edited}));
        assert!(records(&Package::open(decoded(&project)).unwrap()).iter().all(|(_, namespace)| *namespace == own), "{what}: project");
    }
}

/// PowerPoint gives every Custom XML part a part with its properties. That of the record goes with it, and that of another program's part stays.
#[test]
fn the_properties_of_the_record_go_with_it() {
    let (_, package) = made();
    let mut parts = Package::open(written_by(&package, &version("1"))).unwrap().parts().clone();
    let record = parts.keys().find(|path| path.starts_with("customXml/aislide-provenance") && path.ends_with(".xml")).unwrap().trim_start_matches("customXml/").to_owned();
    const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    parts.insert("customXml/vendor.xml".into(), b"<v:data xmlns:v=\"urn:vendor\"/>".to_vec());
    for (item, number) in [(record.as_str(), 1), ("vendor.xml", 2)] {
        parts.insert(format!("customXml/_rels/{item}.rels"), format!("<Relationships xmlns=\"{REL}\"><Relationship Id=\"rId1\" Type=\"{OFFICE}/customXmlProps\" Target=\"itemProps{number}.xml\"/></Relationships>").into_bytes());
        parts.insert(format!("customXml/itemProps{number}.xml"), b"<ds:datastoreItem xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\"/>".to_vec());
    }
    let mut insert = |path: &str, end: &str, text: String| { let xml = String::from_utf8(parts[path].clone()).unwrap().replace(end, &format!("{text}{end}")); parts.insert(path.into(), xml.into_bytes()); };
    insert("ppt/_rels/presentation.xml.rels", "</Relationships>", format!("<Relationship Id=\"rIdVendor\" Type=\"{OFFICE}/customXml\" Target=\"../customXml/vendor.xml\"/>"));
    insert("[Content_Types].xml", "</Types>", (1..=2).map(|number| format!("<Override PartName=\"/customXml/itemProps{number}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.customXmlProperties+xml\"/>")).collect());
    let document = opened(&Package::from_parts(parts).unwrap().save().unwrap())["document"].clone();
    let saved = Package::open(exported(&changed(&document, json!([{"op":"replace","path":"/deck/slides/0/title","value":"Edited"}])))).unwrap();
    let left: Vec<_> = saved.parts().keys().filter(|path| path.starts_with("customXml/")).cloned().collect();
    assert_eq!(left.iter().collect::<std::collections::BTreeSet<_>>(), ["customXml/_rels/vendor.xml.rels", "customXml/itemProps2.xml", "customXml/vendor.xml"].map(str::to_owned).iter().collect());
    assert!(!saved.text("[Content_Types].xml").unwrap().contains("itemProps1.xml"));
}

#[test]
fn a_clean_copy_never_has_the_record_of_another_version() {
    let (_, package) = made();
    let document: Document = serde_json::from_value(opened(&written_by(&package, &version("1")))["document"].clone()).unwrap();
    let found = review::inspect_document(&document).unwrap();
    let definition = found.findings.iter().find(|finding| finding.category == review::InspectionCategory::Definition).unwrap();
    assert_eq!((definition.aislide_provenance, definition.managed_parts), (true, 0));
    assert!(found.limitations.iter().any(|limit| limit.contains("another version of AISlide")));
    for category in [review::InspectionCategory::Comments, review::InspectionCategory::Definition, review::InspectionCategory::CustomXml] {
        let copy = review::export_clean_copy(&document, &review::CleanCopyOptions { new_document_id: "clean".into(), categories: [category].into(), confirmed: true }).unwrap();
        assert!(copy.warnings.iter().any(|warning| warning.contains("another version of AISlide")), "{:?}", copy.warnings);
        let copy = Package::open(copy.bytes).unwrap();
        assert!(records(&copy).is_empty() && copy.parts().values().all(|part| !String::from_utf8_lossy(part).contains(SECRET)), "{category:?}");
    }
}

/// A template takes over nothing of what another version recorded about the slides that it leaves out.
#[test]
fn a_template_of_another_version_comes_without_its_record() {
    let (_, package) = made();
    let own = format!("{FAMILY}3");
    let deck: Document = serde_json::from_value(opened(&package.save().unwrap())["document"].clone()).unwrap();
    let template = Package::open(aislide_core::templates::export_potx(&deck).unwrap()).unwrap();
    assert_eq!(records(&template).len(), 1, "a template of this version keeps the record");
    let bytes = written_by(&template, &version("1"));
    for include_sample_slides in [true, false] {
        let options = aislide_core::templates::TemplateImportOptions { include_sample_slides, ..Default::default() };
        let imported = aislide_core::templates::load_potx_with_options("template".into(), bytes.clone(), &options).unwrap();
        let saved = Package::open(exported(&serde_json::to_value(&imported).unwrap())).unwrap();
        assert!(records(&saved).iter().all(|(_, namespace)| *namespace == own), "{include_sample_slides}: {:?}", records(&saved));
        if !include_sample_slides { assert!(saved.parts().values().all(|part| !String::from_utf8_lossy(part).contains(SECRET))); }
    }
}
