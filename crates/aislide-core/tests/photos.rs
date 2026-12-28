//! The photos that come with AISlide: the catalog and its files, and a photo by name on the slides of a report, in the saved file and where no picture
//! belongs.
use aislide_core::{execute_request, photos};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const PRESETS: [&str; 7] = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];

/// Each photo as it came into the catalog: `fingerprint`, by which a name keeps its picture, its focus and its words.
const FROZEN: [(&str, &str); 24] = [
    ("meeting", "f3a9408e74318e24"), ("team", "e7849d0224684944"), ("desk", "9e858200814f802a"), ("office", "61708201f599ae0d"), ("city", "c2a4b7f01f82bb64"),
    ("technology", "6b6b44797edb5beb"), ("finance", "1dc39f7afcfa7a25"), ("logistics", "1bac0026c549f39a"), ("factory", "03bdbd77b4167379"), ("construction", "a0bac9e2261494fb"),
    ("shop", "e302b87876305a0f"), ("cafe", "0bc5354dd104639d"), ("energy", "f47eff808def6e2b"), ("health", "32a5cbcaef08fa0a"), ("sky", "b74ef1c0904018f7"),
    ("stars", "b47834fd843e2a74"), ("sea", "79026e4d41bd55e3"), ("mountain", "16344ca09becd27b"), ("forest", "29e62fa971d3fa7f"), ("morning", "0a16c23d574a169e"),
    ("road", "d01461403d46b416"), ("books", "d5031d68a930085c"), ("community", "33c01f8acd28dec3"), ("food", "88f435965f9215f0"),
];

fn run(request: Value) -> Value { let name = request["op"].clone(); execute_request(request).unwrap_or_else(|error| panic!("{name}: {error}")) }
fn refused(request: Value) -> String { execute_request(request).unwrap_err().to_string() }
fn hash(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }
fn fingerprint(photo: &photos::Photo) -> String { hash(format!("{}|{}|{:?}|{}|{}", photo.name, photo.sha256, photo.focus, photo.shows.en, photo.shows.ja).as_bytes())[..16].to_owned() }
fn named(name: &str) -> Value { json!({"base64":format!("photo:{name}"),"mime_type":"image/jpeg","alt":""}) }

fn compiled(preset: &str, sections: Value) -> Result<Value, String> {
    let report = json!({"title":"見本の計画","subtitle":"現状と進め方","period":"2026年12月","source":"架空の資料","sections":sections});
    execute_request(json!({"op":"compile","report":report,"options":{"design_preset":preset}})).map_err(|error| error.to_string())
}
fn document(compiled: &Value) -> Value { run(json!({"op":"new_document","id":"photos","deck":compiled["deck"],"report":compiled["report"]})) }
fn pictures(document: &Value) -> Vec<&Value> { document["deck"]["slides"].as_array().unwrap().iter().flat_map(|slide| slide["elements"].as_array().unwrap()).filter(|element| element["type"] == "picture").collect() }
fn shown(picture: &Value) -> String { hash(&STANDARD.decode(picture["base64"].as_str().unwrap()).unwrap()) }
fn known(name: &str) -> &'static photos::Photo { photos::catalog().photos.iter().find(|photo| photo.name == name).unwrap() }

#[test]
fn the_catalog_describes_every_file_and_no_other() {
    let catalog = photos::catalog();
    let folder: BTreeSet<String> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/photos")).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).filter(|name| name != "photos.json").collect();
    assert_eq!(folder, catalog.photos.iter().map(|photo| format!("{}.jpg", photo.name)).collect::<BTreeSet<_>>());
    assert_eq!(catalog.photos.len(), FROZEN.len());
    let (mut total, mut different) = (0, BTreeSet::new());
    for photo in &catalog.photos {
        let name = &photo.name;
        let bytes = photos::file(name).unwrap_or_else(|| panic!("{name} is not in the program"));
        assert_eq!(hash(bytes), photo.sha256, "{name}");
        assert!(bytes.len() < 400_000 && different.insert(&photo.sha256), "{name}: {} bytes", bytes.len());
        total += bytes.len();
        let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).unwrap();
        assert_eq!([picture.width(), picture.height()], photos::SIZE, "{name}");
        for marker in [b"Exif".as_slice(), b"http://ns.adobe.com", b"ICC_PROFILE", b"Photoshop"] { assert!(!bytes.windows(marker.len()).any(|part| part == marker), "{name} has metadata"); }
        assert!(name.bytes().all(|letter| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == b'-') && name.len() <= 48, "{name}");
        for text in [&photo.subject.en, &photo.subject.ja, &photo.shows.en, &photo.shows.ja] { assert!(!text.trim().is_empty() && text.chars().count() <= 160, "{name}: {text:?}"); }
        assert!(photo.shows.en.is_ascii() && !photo.shows.ja.is_ascii(), "{name}: both languages");
        assert!(["business", "general"].contains(&photo.group.as_str()) && ["calm", "warm", "serious", "lively"].contains(&photo.mood.as_str()) && ["left", "right", "top", "none"].contains(&photo.calm.as_str()), "{name}");
        let (light, color) = photo.tone.split_once(' ').unwrap();
        assert!(["light", "medium", "dark"].contains(&light) && ["cool", "neutral", "warm"].contains(&color), "{name}: {}", photo.tone);
        assert!(photo.focus.iter().all(|part| (0.0..=1.0).contains(part)), "{name}");
    }
    assert!(total < 8_000_000, "{total} bytes in all");
    assert_eq!(run(json!({"op":"preset_photos"})), serde_json::to_value(catalog).unwrap());
}

/// A report that is sent again must not change its slides, so a better picture, another focus or other words need a new name.
#[test]
fn a_name_keeps_its_picture_its_focus_and_its_words() {
    let now: Vec<(&str, String)> = photos::catalog().photos.iter().map(|photo| (photo.name.as_str(), fingerprint(photo))).collect();
    let was: Vec<(&str, String)> = FROZEN.iter().map(|(name, print)| (*name, (*print).to_owned())).collect();
    assert_eq!(now, was, "give a changed photo a new name, such as meeting-2, and add a new one at its end");
}

#[test]
fn every_photo_is_a_real_one_with_its_author_and_license() {
    let hexadecimal = |text: &str| text.len() == 64 && text.bytes().all(|letter| letter.is_ascii_hexdigit());
    let missing: Vec<&str> = photos::catalog().photos.iter()
        .filter(|photo| photo.author.trim().is_empty() || !photo.source.starts_with("https://") || photo.evidence.trim().is_empty() || !hexadecimal(&photo.original_sha256))
        .map(|photo| photo.name.as_str()).collect();
    assert!(missing.is_empty(), "these photos have no author, page, evidence of the license or hash of the original: {}", missing.join(", "));
}

#[test]
fn a_name_gives_a_picture_on_each_of_these_slides_in_every_design() {
    let sections = json!([
        {"title":"物流の見直し","layout":"cover","image":named("logistics")}, {"title":"見直す理由","layout":"section","image":named("city")},
        {"title":"目指す姿","layout":"statement","body":["在庫を半分にする"],"image":named("sky")}, {"title":"現場の声","layout":"quote","body":["探す時間が長い","倉庫の担当者（架空の発言）"],"image":named("forest")},
        {"title":"ありがとうございました","layout":"closing","image":named("sea")}
    ]);
    let names = ["logistics", "city", "sky", "forest", "sea"];
    for preset in PRESETS {
        let document = document(&compiled(preset, sections.clone()).unwrap());
        assert!(!document.to_string().contains("photo:"), "{preset}: a deck holds pictures, not names");
        let saved = run(json!({"op":"export_presentation","document":document}))["base64"].clone();
        let opened = run(json!({"op":"open_presentation","id":"opened","base64":saved}))["document"].clone();
        for (kind, deck) in [("made", &document), ("opened", &opened)] {
            let pictures = pictures(deck);
            assert_eq!(pictures.iter().map(|picture| shown(picture)).collect::<Vec<_>>(), names.map(|name| known(name).sha256.clone()), "{preset} {kind}");
            for picture in pictures { assert!(picture["mime_type"] == "image/jpeg" && picture["alt"] == "", "{preset} {kind}"); }
            // The same names once more: nothing is made anew.
            let mut report = deck["report"].clone();
            for (section, name) in report["sections"].as_array_mut().unwrap().iter_mut().zip(names) { section["image"] = named(name); }
            let again = run(json!({"op":"update_report","document":deck,"expected_revision":deck["revision"],"report":report}));
            assert_eq!(again["document"]["deck"]["slides"], deck["deck"]["slides"], "{preset} {kind}");
        }
    }
}

#[test]
fn another_name_exchanges_the_picture_of_its_slide_alone() {
    let start = document(&compiled("trust", json!([{"title":"計画","layout":"cover","image":named("sea")}, {"title":"理由","layout":"section","image":named("road")}])).unwrap());
    let mut report = start["report"].clone();
    report["sections"][0]["image"] = named("mountain");
    let changed = run(json!({"op":"update_report","document":start,"expected_revision":start["revision"],"report":report}))["document"].clone();
    assert_eq!(pictures(&changed).into_iter().map(shown).collect::<Vec<_>>(), [known("mountain").sha256.as_str(), known("road").sha256.as_str()]);
    assert_eq!(changed["deck"]["slides"][1], start["deck"]["slides"][1]);
}

#[test]
fn the_caller_decides_about_the_words_and_the_point_in_view() {
    let photo = known("meeting");
    let crop = |image: Value| {
        let document = document(&compiled("trust", json!([{"title":"計画","layout":"cover","image":image}])).unwrap());
        let picture = pictures(&document)[0].clone();
        (picture["crop"].clone(), picture["alt"].clone())
    };
    let with = |more: Value| { let mut image = named("meeting"); image.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); image };
    assert_eq!(crop(named("meeting")), crop(with(json!({"focus":photo.focus}))), "without a focus the photo has its own");
    assert_eq!(crop(with(json!({"focus":[0.0, 0.5]}))).0["left"], 0.0);
    assert_ne!(crop(with(json!({"focus":[0.0, 0.5]}))).0, crop(named("meeting")).0);
    assert_eq!(crop(with(json!({"alt":photo.shows.ja}))).1, json!(photo.shows.ja));
    assert_eq!(crop(with(json!({"mime_type":"image/png"}))), crop(named("meeting")), "the type is that of the photo");
}

#[test]
fn an_unknown_name_is_refused_with_its_place_and_all_names() {
    let error = compiled("trust", json!([{"title":"計画","layout":"cover"}, {"title":"倉庫","layout":"section","image":named("warehouse")}])).unwrap_err();
    assert!(error.contains("report.sections[1].image: there is no preset photo \"warehouse\""), "{error}");
    for photo in &photos::catalog().photos { assert!(error.contains(&photo.name), "{}: {error}", photo.name); }
    let error = refused(json!({"op":"inspect_raster","base64":"photo:","mime_type":"image/jpeg"}));
    assert!(error.contains("picture: there is no preset photo \"\""), "{error}");
}

#[test]
fn a_name_works_wherever_a_picture_goes_in() {
    let photo = known("sea");
    let info = run(json!({"op":"inspect_raster","base64":"photo:sea","mime_type":"image/jpeg"}));
    assert_eq!([&info["sha256"], &info["width"], &info["height"]], [&json!(photo.sha256), &json!(1920), &json!(1280)]);
    let new = run(json!({"op":"create_presentation","id":"new","title":"New","setup":{"design_preset":"trust"}}));
    let part = json!({"version":1,"preset":"list-horizontal/image-columns","title":"Places","data":{"kind":"image_columns","items":[{"image":named("sea"),"label":"Coast"},{"image":named("road"),"label":"Road"}]}});
    let operations = json!([
        {"op":"add_picture","slide_id":"slide-1","id":"one","base64":"photo:sea","mime_type":"image/jpeg","alt":"A calm sea","fit":"cover","frame":{"x":100,"y":100,"width":300,"height":200}},
        {"op":"add_part","slide_id":"slide-1","id":"two","spec":part}
    ]);
    let edited = run(json!({"op":"apply_operations","document":new,"expected_revision":new["revision"],"expected_hash":new["hash"],"operations":operations}))["document"].clone();
    assert!(!edited.to_string().contains("photo:") && edited.to_string().matches(&STANDARD.encode(photos::file("sea").unwrap())).count() >= 2);
}

#[test]
fn a_name_is_no_font_archive_evidence_or_stored_picture() {
    for request in [
        json!({"op":"ingest","input":{"name":"sea.csv","format":"csv","base64":"photo:sea"}}), json!({"op":"inspect_font","base64":"photo:sea"}),
        json!({"op":"inspect_pptx_fonts","base64":"photo:sea"}), json!({"op":"open_presentation","id":"a","base64":"photo:sea"}),
    ] {
        let error = refused(request.clone());
        assert!(!error.contains("unknown field") && !error.contains("preset photo"), "{}: {error}", request["op"]);
    }
    // A stored document has a hash over what it holds, so a name in it is not looked up.
    let mut stored = document(&compiled("trust", json!([{"title":"計画","layout":"cover","image":named("sea")}])).unwrap());
    let slide = stored["deck"]["slides"][0]["elements"].as_array_mut().unwrap();
    slide.iter_mut().find(|element| element["type"] == "picture").unwrap()["base64"] = json!("photo:warehouse");
    let error = refused(json!({"op":"export_presentation","document":stored}));
    assert!(!error.contains("preset photo"), "{error}");
}

/// The room is counted before a picture is put in, so a small request cannot become a very large one.
#[test]
fn too_many_photos_are_refused_by_the_first_that_has_no_room() {
    let size = |name: &str| photos::file(name).unwrap().len().div_ceil(3) * 4;
    let request = || json!({"images":[named("sea"), named("sea"), named("road")]});
    let mut fits = request();
    photos::resolve(&mut fits, 2 * size("sea") + size("road")).unwrap();
    assert_eq!(fits["images"][2]["base64"], json!(STANDARD.encode(photos::file("road").unwrap())));
    let error = photos::resolve(&mut request(), 2 * size("sea") + size("road") - 1).unwrap_err().to_string();
    assert!(error.contains("images[2]: the request has no room"), "{error}");
}
