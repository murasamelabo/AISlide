//! Pictures on the slides that open, divide and close a deck: in every design and at every place, from a report and from `compose_slide`, in the file,
//! exchanged for another one, and in a deck whose design was made before there were layouts for them.
use aislide_core::{execute_request, package::Package};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

const PRESETS: [&str; 7] = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];
const PLACES: [&str; 3] = ["half", "full", "band"];

fn run(request: Value) -> Value { let name = request["op"].clone(); execute_request(request).unwrap_or_else(|error| panic!("{name}: {error}")) }

fn png(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 3]) -> String {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(width, height, |x, y| image::Rgb(color(x, y))).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    STANDARD.encode(bytes.into_inner())
}

fn photo() -> String { png(1280, 800, |_, _| [90, 120, 150]) }

fn picture(base64: &str, more: Value) -> Value {
    let mut picture = json!({"base64":base64,"mime_type":"image/png","alt":"A quiet harbor"});
    picture.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    picture
}

/// A section of each kind that can have a picture.
fn sections(image: &Value) -> Value {
    let mut sections = json!([
        {"title":"問い合わせ窓口の見直し","layout":"cover"}, {"title":"見直す理由","layout":"section","body":["受け付けが分かれている"]}, {"title":"目標","layout":"section"},
        {"title":"目指す姿","layout":"statement","body":["質問した人が答えを自分で探せる"]}, {"title":"利用者の声","layout":"quote","body":["探す時間が長い","営業部門（架空の発言）"]},
        {"title":"次の一歩","layout":"closing","items":[{"label":"予算","detail":"今月の会議で決める"},{"label":"体制","detail":"担当を決める"}]}, {"title":"ありがとうございました","layout":"closing"}
    ]);
    for section in sections.as_array_mut().unwrap() { if !image.is_null() { section["image"] = image.clone(); } }
    sections
}

fn compile(preset: Option<&str>, sections: Value) -> Result<Value, String> {
    let report = json!({"title":"見本の計画","subtitle":"現状と進め方","period":"2026年12月","source":"架空の資料","sections":sections});
    execute_request(json!({"op":"compile","report":report,"options":{"design_preset":preset}})).map_err(|error| error.to_string())
}

fn document(compiled: &Value) -> Value {
    let parts = compiled.get("parts").cloned().unwrap_or(json!([]));
    run(json!({"op":"new_document","id":"pictures","deck":compiled["deck"],"report":compiled["report"],"parts":parts}))
}

fn applied(document: &Value, operations: Value) -> Value { run(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}))["document"].clone() }

fn saved(document: &Value) -> Vec<u8> { STANDARD.decode(run(json!({"op":"export_presentation","document":document}))["base64"].as_str().unwrap()).unwrap() }
fn opened(bytes: &[u8]) -> Value { let base64 = STANDARD.encode(bytes); run(json!({"op":"open_presentation","id":"opened","base64":base64})) }
fn reopened(document: &Value) -> Value { opened(&saved(document))["document"].clone() }

fn slides(document: &Value) -> &Vec<Value> { document["deck"]["slides"].as_array().unwrap() }
fn elements(slide: &Value) -> &Vec<Value> { slide["elements"].as_array().unwrap() }
fn frame(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|key| element[key].as_f64().unwrap()) }
fn ending<'a>(slide: &'a Value, name: &str) -> Option<&'a Value> { elements(slide).iter().find(|element| element["id"].as_str().unwrap().ends_with(name)) }
fn at(slide: &Value, name: &str) -> usize { elements(slide).iter().position(|element| element["id"].as_str().unwrap().ends_with(name)).unwrap() }
fn layout<'a>(document: &'a Value, id: &str) -> &'a Value { document["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["id"] == id).unwrap_or_else(|| panic!("no layout {id}")) }
fn source(deck: &Value) -> String { run(json!({"op":"design_tokens","deck":deck}))["source"].as_str().unwrap().to_owned() }
fn close(one: [f64; 4], other: [f64; 4]) -> bool { one.iter().zip(other).all(|(one, other)| (one - other).abs() < 0.6) }
fn meets([x, y, width, height]: [f64; 4], [left, top, wide, high]: [f64; 4]) -> bool { (x + width).min(left + wide) - x.max(left) > 0.5 && (y + height).min(top + high) - y.max(top) > 0.5 }

/// Whether a picture is cut to its frame and not squeezed into it.
fn whole(picture: &Value, [wide, tall]: [f64; 2]) -> bool {
    let cut = |key: &str| picture["crop"][key].as_f64().unwrap();
    let [_, _, width, height] = frame(picture);
    let shown = wide * (1.0 - cut("left") - cut("right")) / (tall * (1.0 - cut("top") - cut("bottom")));
    (shown / (width / height) - 1.0).abs() < 0.01
}

fn findings(document: &Value) -> Vec<String> {
    run(json!({"op":"preflight_presentation","document":document}))["findings"].as_array().unwrap().iter()
        .filter(|finding| finding["severity"] != "info" && !["FONT", "GLYPH"].iter().any(|part| finding["code"].as_str().unwrap().contains(part)))
        .map(|finding| format!("{} {} {}", finding["code"], finding["page_index"], finding["element_ids"])).collect()
}

fn luminance([red, green, blue]: [f64; 3]) -> f64 {
    let part = |value: f64| { let value = value / 255.0; if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) } };
    0.2126 * part(red) + 0.7152 * part(green) + 0.0722 * part(blue)
}

fn text(value: &str) -> Value { json!({"kind":"text","paragraphs":[{"runs":[{"text":value}]}]}) }
fn label(value: &str) -> Value { json!({"kind":"label","text":value}) }
fn card(value: &str) -> Value { json!({"kind":"cards","items":[{"label":value,"detail":"今月の会議で決める"}]}) }

#[test]
fn a_picture_stands_beside_behind_or_above_the_words_in_every_design() {
    let photo = photo();
    for preset in PRESETS {
        for place in PLACES {
            let compiled = compile(Some(preset), sections(&picture(&photo, json!({"arrangement":place})))).unwrap_or_else(|error| panic!("{preset} {place}: {error}"));
            let codes: Vec<&str> = compiled["issues"].as_array().unwrap().iter().map(|issue| issue["code"].as_str().unwrap()).collect();
            assert_eq!(codes, ["FONT_PARITY_UNVERIFIED"], "{preset} {place}");
            let document = document(&compiled);
            for slide in slides(&document) {
                let name = format!("{preset} {place} {}", slide["title"]);
                let picture = ending(slide, "-picture").unwrap_or_else(|| panic!("{name}: no picture"));
                let id = slide["layout_id"].as_str().unwrap();
                assert!(id.ends_with(place) || id == "preset-closing-full" && place == "band", "{name}: {id}");
                assert!(slide["hide_master_graphics"] != true && slide["inherit_background"] == true, "{name}");
                let (own, offered) = (frame(picture), frame(ending(layout(&document, id), "preset-picture").unwrap()));
                // A picture above the words ends close to the first of them, however many lines the title has.
                let words = elements(slide).iter().filter(|element| element["type"] == "text").map(|element| frame(element)[1]).fold(720.0, f64::min);
                assert!(own == offered || place == "band" && own[..3] == offered[..3] && own[3] >= 190.0 && (24.0..=48.0).contains(&(words - own[1] - own[3])), "{name}: {own:?} in {offered:?}, the words begin at {words}");
                assert!(whole(picture, [1280.0, 800.0]), "{name}: {}", picture["crop"]);
                assert_eq!(elements(slide)[0]["id"], picture["id"], "{name}: it lies under everything else");
                let veiled = id.ends_with("full");
                assert_eq!(ending(slide, "-veil").is_some(), veiled, "{name}");
                for words in elements(slide).iter().filter(|element| element["type"] == "text") {
                    assert!(veiled || !meets(own, frame(words)), "{name}: {} on the picture", words["id"]);
                    if veiled && meets(own, frame(words)) { assert_eq!(words["color"], "@lt1", "{name}: {}", words["id"]); }
                }
            }
            assert_eq!(findings(&document), Vec::<String>::new(), "{preset} {place}");
            let again = reopened(&document);
            assert_eq!([source(&document["deck"]), source(&again["deck"])], [format!("preset:{preset}"), format!("preset:{preset}")], "{place}: known in the file too");
            for (slide, was) in slides(&again).iter().zip(slides(&document)) {
                for (now, was) in elements(slide).iter().zip(elements(was)) { assert!(now["type"] == was["type"] && now["id"] == was["id"] && close(frame(now), frame(was)), "{preset} {place}: {} became {}", was["id"], now["id"]); }
            }
        }
    }
}

/// What lies under the words is measured in the rendered page, wherever a letter changes a pixel of it and between these places. A picture as white as
/// paper is the worst one for light words, and every second stripe is as white.
#[test]
fn words_on_a_picture_can_be_read_whatever_it_shows() {
    let pictures = [png(1280, 720, |_, _| [255; 3]), png(1280, 720, |_, _| [0; 3]), png(1280, 720, |x, _| [if x / 8 % 2 == 0 { 255 } else { 0 }; 3])];
    let accents = [None, Some("FFD54A"), Some("FFFFFF")];
    let presets = run(json!({"op":"design_presets"}));
    for (turn, preset) in PRESETS.into_iter().enumerate() {
        for (which, base64) in pictures.iter().enumerate() {
            let accent = accents[(turn + which) % accents.len()];
            let name = format!("{preset} {accent:?} picture {which}");
            let mut setup = json!({"design_preset":preset});
            if let Some(accent) = accent {
                let mut theme = presets.as_array().unwrap().iter().find(|entry| entry["id"] == preset).unwrap()["design"]["theme"].clone();
                theme["name"] = json!("Brand"); theme["colors"]["accent1"] = json!(accent);
                setup["theme"] = theme;
            }
            let new = run(json!({"op":"create_presentation","id":"read","title":"Read","setup":setup}));
            let new = run(json!({"op":"edit_slides","document":new,"expected_revision":new["revision"],"operations":[{"op":"insert","id":"last","title":"last"}]}))["document"].clone();
            let full = |alt: &str| json!({"kind":"picture","base64":base64,"mime_type":"image/png","alt":alt,"arrangement":"full"});
            let composed = applied(&new, json!([
                {"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"窓口の見直し","pattern":{"id":"structure/cover"},"slots":{"subtitle":text("現状と進め方"),"meta":label("2026年12月"),"picture":full("")}}},
                {"op":"compose_slide","slide_id":"last","id":"c","spec":{"title":"まとめ","pattern":{"id":"structure/closing","count":2},"slots":{"message":{"kind":"statement","text":"承認をお願いします"},"action-1":card("予算"),"action-2":card("体制"),"picture":full("A grid")}}}
            ]));
            assert_eq!(source(&composed["deck"]), format!("preset:{preset}"), "{name}");
            let marks = &slides(&composed)[0]["review"]["accessibility"];
            assert!(marks["c-picture"]["decorative"] == true && marks["c-veil"]["decorative"] == true, "{name}: {marks}");
            assert!(slides(&composed)[1]["review"]["accessibility"]["c-picture"].is_null(), "{name}: one with a description is no decoration");
            let operations: Vec<Value> = slides(&composed).iter().map(|slide| {
                let ids: Vec<&Value> = elements(slide).iter().filter(|element| element["type"] == "text").map(|element| &element["id"]).collect();
                json!({"op":"remove_elements","slide_id":slide["id"],"ids":ids})
            }).collect();
            let wordless = applied(&composed, json!(operations));
            for (index, slide) in slides(&composed).iter().enumerate() {
                let [written, pixels] = [&composed, &wordless].map(|document| drawn(document, index));
                assert_eq!(pixels.dimensions(), (1280, 720), "{name}");
                // On a closing slide only the words above the cards stand on the picture.
                let area = frame(ending(slide, "-picture").unwrap());
                for words in elements(slide).iter().filter(|element| element["type"] == "text" && meets(area, frame(element))) {
                    let color = words["color"].as_str().unwrap();
                    let color = color.strip_prefix('@').map_or(color.to_owned(), |slot| composed["deck"]["design"]["theme"]["colors"][slot].as_str().unwrap().to_owned());
                    let ink = luminance([0, 2, 4].map(|at| f64::from(u8::from_str_radix(&color[at..at + 2], 16).unwrap())));
                    let [left, top, right, foot] = letters(&written, &pixels, frame(words)).unwrap_or_else(|| panic!("{name}: {} shows nothing", words["id"]));
                    let mut least = f64::INFINITY;
                    for row in (top..=foot).step_by(2) {
                        for column in left..=right {
                            let ground = luminance(pixels.get_pixel(column.min(1279), row.min(719)).0.map(f64::from));
                            least = least.min((ink.max(ground) + 0.05) / (ink.min(ground) + 0.05));
                        }
                    }
                    assert!(least >= 4.5, "{name} {} {}: {least}", slide["id"], words["id"]);
                }
            }
        }
    }
}

/// One page as it is shown, in the size of the slide.
fn drawn(document: &Value, page: usize) -> image::RgbImage {
    let images = run(json!({"op":"preview_presentation","document":document,"options":{"max_dimension":1280,"page_indices":[page]}}))["images"].clone();
    image::load_from_memory(&STANDARD.decode(images[0]["base64"].as_str().unwrap()).unwrap()).unwrap().to_rgb8()
}

/// The box around the letters in a frame, from a page with its words and the same one without them.
fn letters(written: &image::RgbImage, wordless: &image::RgbImage, [x, y, width, height]: [f64; 4]) -> Option<[u32; 4]> {
    let mut found: Option<[u32; 4]> = None;
    for row in y as u32..((y + height) as u32).min(720) {
        for column in x as u32..((x + width) as u32).min(1280) {
            let differs = written.get_pixel(column, row).0.iter().zip(wordless.get_pixel(column, row).0).any(|(one, other)| one.abs_diff(other) > 12);
            if differs { found = Some(found.map_or([column, row, column, row], |[left, top, right, _]| [left.min(column), top, right.max(column), row])); }
        }
    }
    found
}

/// How dense the veil of a slide is at this distance from its left edge, in parts of its width.
fn density(slide: &Value, at: f64) -> f64 {
    let stops = ending(slide, "-veil").unwrap()["visual"]["gradient"]["stops"].as_array().unwrap();
    let part = |stop: &Value| ["offset", "opacity"].map(|key| stop[key].as_f64().unwrap());
    let after = stops.iter().position(|stop| part(stop)[0] >= at).unwrap();
    let ([from, dense], [to, next]) = (part(&stops[after.max(1) - 1]), part(&stops[after.max(1)]));
    dense + (next - dense) * ((at - from) / (to - from).max(1e-9)).clamp(0.0, 1.0)
}

/// Where the longest line on the picture ends, as the page shows it, in parts of its width.
fn words_end(document: &Value, page: usize) -> f64 {
    let slide = &slides(document)[page];
    let area = frame(ending(slide, "-picture").unwrap());
    let ids: Vec<&Value> = elements(slide).iter().filter(|element| element["type"] == "text").map(|element| &element["id"]).collect();
    let [written, wordless] = [document, &applied(document, json!([{"op":"remove_elements","slide_id":slide["id"],"ids":ids}]))].map(|document| drawn(document, page));
    f64::from(letters(&written, &wordless, area).unwrap()[2]) / 1280.0
}

/// The veil is as dense as words need up to the end of the longest line and hardly there a quarter of the page behind it.
fn follows_words(name: &str, document: &Value, page: usize) {
    let (slide, end) = (&slides(document)[page], words_end(document, page));
    let least = 0.58;
    assert!(density(slide, end) >= least && density(slide, end + 0.01) >= least, "{name}: {} at the end of the words, {end}", density(slide, end));
    assert!(end > 0.6 || density(slide, end + 0.26) < 0.08, "{name}: {} behind the words, which end at {end}", density(slide, end + 0.26));
    assert_eq!(density(slide, 1.0), 0.0, "{name}: nothing at the right edge");
}

#[test]
fn the_veil_ends_with_the_words_on_the_picture() {
    let photo = png(1280, 720, |_, _| [235, 235, 225]);
    for preset in PRESETS {
        let document = document(&compile(Some(preset), sections(&picture(&photo, json!({"arrangement":"full"})))).unwrap());
        for page in 0..slides(&document).len() {
            let name = format!("{preset} {}", slides(&document)[page]["title"]);
            follows_words(&name, &document, page);
            assert!(words_end(&document, page) < 0.75, "{name}: neither the footer nor the number stands far from the words");
        }
        // The number of a slide stands in front of its footer.
        let [number, footer] = ["-page", "-footer"].map(|name| frame(ending(&slides(&document)[3], name).unwrap()));
        assert!(number[0] + number[2] <= footer[0] && number[0] < 110.0, "{preset}: {number:?} {footer:?}");
        // A closing slide has the veil of its picture and nothing on its cards.
        assert_eq!(frame(ending(&slides(&document)[5], "-veil").unwrap()), [0.0, 0.0, 1280.0, 336.0], "{preset}");
    }
}

/// An edit makes the longest line longer or shorter, and the veil goes along. What somebody has written in PowerPoint is named until the next edit of the slide.
#[test]
fn the_veil_goes_along_with_an_edit_of_the_words() {
    let start = document(&compile(Some("trust"), sections(&picture(&photo(), json!({"arrangement":"full"})))).unwrap());
    let advice = |document: &Value| -> Vec<Value> { run(json!({"op":"preflight_presentation","document":document}))["design_advice"].as_array().unwrap().iter().filter(|piece| piece["code"] == "WORDS_BEYOND_VEIL").map(|piece| json!([piece["page_indices"][0], piece["element_ids"]])).collect() };
    for document in [&start, &reopened(&start)] {
        assert_eq!(advice(document), Vec::<Value>::new());
        let title = ending(&slides(document)[1], "-title").unwrap()["id"].clone();
        let written = |words: &str| applied(document, json!([{"op":"set_rich_text","slide_id":slides(document)[1]["id"],"id":title,"paragraphs":[{"runs":[{"text":words}]}]}]));
        let ends = ["見直す", "窓口を見直す理由と進め方"].map(|words| { let next = written(words); follows_words(words, &next, 1); assert_eq!(slides(&next)[0], slides(document)[0]); words_end(&next, 1) });
        assert!(ends[1] > ends[0], "{ends:?}");
        // The report says another title: its slide has the veil for that one.
        let mut report = document["report"].clone();
        report["sections"][1]["title"] = json!("窓口を見直す理由と進め方");
        let updated = run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report}))["document"].clone();
        follows_words("report", &updated, 1);
        // Another design, and a size that somebody chose.
        let dressed = run(json!({"op":"apply_design_preset","deck":document["deck"],"origin":document["origin"],"preset_id":"dynamic"}));
        let dressed = run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":dressed}]}}))["document"].clone();
        for page in [0, 1, 3] { follows_words("dynamic", &dressed, page); }
    }
    let mut package = Package::open(saved(&start)).unwrap();
    let xml = package.text("ppt/slides/slide2.xml").unwrap().replace("見直す理由", "窓口を見直す理由と進め方");
    package.replace_part("ppt/slides/slide2.xml", xml.into_bytes()).unwrap();
    let typed = opened(&package.save().unwrap())["document"].clone();
    let title = ending(&slides(&typed)[1], "-title").unwrap()["id"].clone();
    assert_eq!(advice(&typed), [json!([1, [title]])]);
    let subtitle = ending(&slides(&typed)[1], "-subtitle").unwrap()["id"].clone();
    let next = applied(&typed, json!([{"op":"set_text_style","slide_id":slides(&typed)[1]["id"],"ids":[subtitle],"style":{"italic":true}}]));
    follows_words("typed", &next, 1);
    assert_eq!(advice(&next), Vec::<Value>::new());
}

/// A headline of several lines has lines of about the same length, wherever its picture is, and an edit sets it so again.
#[test]
fn the_lines_of_a_headline_are_about_equally_long() {
    let photo = photo();
    let (title, english) = ("社内問い合わせ窓口の見直し", "Renewing the internal help desk for everyone");
    let lines = |slide: &Value, name: &str| -> Vec<String> { ending(slide, name).unwrap_or_else(|| panic!("no {name}: {:?}", elements(slide).iter().map(|element| &element["id"]).collect::<Vec<_>>()))["text"].as_str().unwrap().split('\n').map(|line| line.trim_end().to_owned()).collect() };
    let mut divided = 0;
    for preset in PRESETS {
        for place in [None, Some("half"), Some("full"), Some("band")] {
            for words in [title, english] {
                let mut sections = json!([{"title":words,"layout":"cover"}, {"title":words,"layout":"section"}, {"title":"理由","layout":"statement","body":[words]}, {"title":words,"layout":"closing","items":[{"label":"予算","detail":"今月の会議で決める"},{"label":"体制","detail":"担当を決める"}]}]);
                if let Some(place) = place { for section in sections.as_array_mut().unwrap() { section["image"] = picture(&photo, json!({"arrangement":place})); } }
                let document = document(&compile(Some(preset), sections).unwrap());
                for (page, name) in ["-title", "-title", "-statement", "-message"].into_iter().enumerate() {
                    let lines = lines(&slides(&document)[page], name);
                    let lengths: Vec<usize> = lines.iter().map(|line| line.chars().count()).collect();
                    let [least, most] = [lengths.iter().min().unwrap(), lengths.iter().max().unwrap()];
                    // "the" stays with the next word, so that three short lines are less even than two.
                    assert!(least * 10 >= most * if lines.len() == 2 { 6 } else { 4 }, "{preset} {place:?} {name}: {lines:?}");
                    if words == title && lines.len() == 2 { assert_eq!(lines, ["社内問い合わせ", "窓口の見直し"], "{preset} {place:?} {name}"); divided += 1; }
                }
            }
        }
    }
    assert!(divided > 30, "{divided}");
    let start = document(&compile(Some("trust"), json!([{"title":"検索の刷新","layout":"cover"}])).unwrap());
    let edited = run(json!({"op":"replace_text","document":start,"expected_revision":start["revision"],"options":{"search":{"query":"検索の刷新"},"replacement":title,"replace_all":true}}))["document"].clone();
    assert_eq!(lines(&slides(&edited)[0], "-title"), ["社内問い合わせ", "窓口の見直し"]);
}

#[test]
fn the_point_that_matters_stays_in_view() {
    let photo = photo();
    for (focus, side) in [([0.0, 0.5], "left"), ([1.0, 0.5], "right")] {
        let compiled = compile(Some("trust"), sections(&picture(&photo, json!({"focus":focus})))).unwrap();
        let beside: Vec<&Value> = compiled["deck"]["slides"].as_array().unwrap().iter().filter(|slide| slide["layout_id"].as_str().unwrap().ends_with("half")).collect();
        assert_eq!(beside.len(), 6, "a picture stands beside the words unless the report says something else, but for a closing slide with cards");
        for slide in beside { assert_eq!(ending(slide, "-picture").unwrap()["crop"][side], 0.0, "{} {focus:?}", slide["title"]); }
    }
    let compiled = compile(Some("trust"), sections(&picture(&photo, json!({"arrangement":"band","focus":[0.5, 0.0]})))).unwrap();
    assert_eq!(ending(&compiled["deck"]["slides"][0], "-picture").unwrap()["crop"]["top"], 0.0);
}

#[test]
fn a_long_title_takes_its_room_from_the_picture_and_the_answer_says_so() {
    let photo = photo();
    let long = "One help desk for the whole company and answers to the questions of all of our users in half";
    for preset in PRESETS {
        for place in ["half", "band"] {
            let compiled = compile(Some(preset), json!([{"title":long,"layout":"section","image":picture(&photo, json!({"arrangement":place}))}]));
            let compiled = match compiled { Ok(compiled) => compiled, Err(error) => { assert_eq!(error.contains("the arrangement band"), place == "half", "{preset} {place}: {error}"); continue; } };
            let slide = &compiled["deck"]["slides"][0];
            let (title, picture) = (ending(slide, "-title").unwrap(), ending(slide, "-picture").unwrap());
            assert!(!meets(frame(title), frame(picture)) && frame(picture)[3] >= 190.0, "{preset} {place}");
            let lines = title["format"]["paragraphs"].as_array().map_or(1, Vec::len);
            let told = long_title(&compiled);
            assert_eq!(told.is_some(), lines > 2, "{preset} {place}: {lines} lines");
            // Below a picture the lines are as long as they get.
            if let Some(message) = told { assert_eq!(message.contains("the arrangement band"), place == "half", "{preset} {place}: {message}"); }
        }
    }
}

fn long_title(compiled: &Value) -> Option<&str> { compiled["issues"].as_array().unwrap().iter().find(|issue| issue["code"] == "LONG_TITLE").map(|issue| issue["message"].as_str().unwrap()) }

/// The message of a closing slide has the width of the page only without a picture, which stands behind it also where the report says `band`.
#[test]
fn a_long_closing_message_gets_advice_that_helps() {
    let photo = photo();
    let closing = |clauses: usize, image: Option<Value>| {
        let mut section = json!({"title":"問い合わせ窓口を一つにまとめ、".repeat(clauses),"layout":"closing","items":[{"label":"予算","detail":"今月の会議で決める"},{"label":"体制","detail":"担当を決める"}]});
        if let Some(image) = image { section["image"] = image; }
        json!([section])
    };
    for (place, advice) in [("half", "the arrangement full"), ("full", "leave the picture out"), ("band", "leave the picture out")] {
        let compiled = compile(Some("trust"), closing(3, Some(picture(&photo, json!({"arrangement":place}))))).unwrap();
        assert_eq!(ending(&compiled["deck"]["slides"][0], "-message").unwrap()["format"]["paragraphs"].as_array().unwrap().len(), 3, "{place}");
        let message = long_title(&compiled).unwrap();
        assert!(message.contains(advice) && !message.contains("the arrangement band"), "{place}: {message}");
        let error = compile(Some("luxury"), closing(6, Some(picture(&photo, json!({"arrangement":place}))))).unwrap_err();
        assert!(error.contains(advice) && !error.contains("the arrangement band"), "{place}: {error}");
    }
    assert!(!long_title(&compile(Some("trust"), closing(3, None)).unwrap()).is_some_and(|message| message.contains("picture")));
    compile(Some("luxury"), closing(6, None)).unwrap();
}

/// What fits on a slide without a picture fits beside, on and below one as well. More than that is refused with the place that has the most room.
#[test]
fn the_words_below_a_title_have_room_with_a_picture() {
    let photo = photo();
    let made = |preset: &str, subtitle: &str, body: &str, place: &str| {
        let image = picture(&photo, json!({"arrangement":place}));
        let report = json!({"title":"見本の計画","subtitle":subtitle,"period":"2026年12月","source":"架空の資料","sections":[{"title":"窓口の見直し","layout":"cover","image":image},{"title":"見直す理由","layout":"section","body":[body],"image":image}]});
        execute_request(json!({"op":"compile","report":report,"options":{"design_preset":preset}})).map_err(|error| error.to_string())
    };
    let (subtitle, body) = ("質問を受け付ける窓口を一つにまとめて、答えを全員が読める場所に残すまでの進め方と費用", "受け付けが部署ごとに分かれていて、同じ質問に何度も答えている。答えは担当者の手元に残り、ほかの人は探しても見つけられない。");
    for preset in PRESETS {
        for place in PLACES {
            let compiled = made(preset, subtitle, body, place).unwrap_or_else(|error| panic!("{preset} {place}: {error}"));
            assert_eq!(findings(&document(&compiled)), Vec::<String>::new(), "{preset} {place}");
        }
    }
    let (long, longer) = (subtitle.repeat(4), body.repeat(3));
    for (place, advised) in [("half", true), ("band", true), ("full", false)] {
        for (subtitle, body, expected) in [(&long[..], body, "report.subtitle does not fit"), (subtitle, &longer[..], "report.sections[1].body has more lines than there is room for")] {
            let error = made("trust", subtitle, body, place).unwrap_err();
            assert!(error.contains(expected) && error.contains("the arrangement full") == advised, "{place}: {error}");
        }
    }
}

/// The number of a section stands clear of the first line of its title, however many lines that has, and is smaller than the title below a picture.
#[test]
fn a_section_number_is_clear_of_its_title() {
    let photo = photo();
    for preset in PRESETS {
        for place in [None, Some("half"), Some("full"), Some("band")] {
            for title in ["見直す理由", "問い合わせ窓口を一つにまとめて答えを残す"] {
                let mut sections = json!([{"title":title,"layout":"section"}, {"title":"目標","layout":"section"}]);
                if let Some(place) = place { sections[0]["image"] = picture(&photo, json!({"arrangement":place})); }
                let compiled = compile(Some(preset), sections).unwrap_or_else(|error| panic!("{preset} {place:?}: {error}"));
                let slide = &compiled["deck"]["slides"][0];
                let (number, title) = (ending(slide, "-number").unwrap(), ending(slide, "-title").unwrap());
                let size = |element: &Value| element["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64().or(element["font_size"].as_f64()).unwrap();
                let ([_, y, _, height], [_, top, _, tall]) = (frame(title), frame(number));
                let first = y + height - title["format"]["padding"]["bottom"].as_f64().unwrap_or(0.0) - title["format"]["paragraphs"].as_array().map_or(1, Vec::len) as f64 * size(title) * 1.2;
                assert!(top + tall <= first - 11.0, "{preset} {place:?}: the number ends at {}, the title begins at {first}", top + tall);
                if place == Some("band") { assert!(size(number) <= 40.0 && size(number) <= size(title), "{preset}: {} above {}", size(number), size(title)); }
            }
        }
    }
}

/// Somebody who gives a slide one of these layouts types a title of a few words into it, which takes two lines at most of the places. Neither that nor
/// what a layout says by itself may stand in the way of an export, in any design, on any page, in any typeface.
#[test]
fn a_layout_has_room_for_its_own_words_and_for_a_title_that_somebody_types() {
    let presets = run(json!({"op":"design_presets"}));
    let overflows = |deck: &Value| -> Vec<String> {
        run(json!({"op":"measure_layout","deck":deck}))["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "TEXT_OVERFLOW").map(|issue| issue["message"].as_str().unwrap().to_owned()).collect()
    };
    let mut found = Vec::new();
    for preset in presets.as_array().unwrap() {
        let layouts: Vec<&Value> = preset["design"]["layouts"].as_array().unwrap().iter().filter(|layout| ["cover", "section", "statement", "closing"].iter().any(|kind| layout["id"].as_str().unwrap().starts_with(&format!("preset-{kind}")))).collect();
        assert_eq!(layouts.len(), 15, "{}", preset["id"]);
        for font in [None, Some("Noto Sans JP"), Some("Yu Mincho"), Some("Meiryo"), Some("Segoe UI"), Some("Bahnschrift"), Some("Verdana")] {
            let mut setup = json!({"design_preset":preset["id"]});
            if let Some(font) = font { setup["font_family"] = json!(font); }
            let new = run(json!({"op":"create_presentation","id":"words","title":"Words","setup":setup}));
            // The names of the layouts are up to three lines long in a wider typeface than that of the design.
            let typed = json!("問い合わせ窓口の見直しについて");
            let slides: Vec<Value> = layouts.iter().flat_map(|layout| [&typed, &layout["name"]].into_iter().take(if font.is_none() { 2 } else { 1 }).enumerate().map(|(at, title)| json!({"op":"insert","id":format!("{}-{at}", layout["id"].as_str().unwrap()),"title":title,"layout_id":layout["id"]})).collect::<Vec<_>>()).collect();
            let usual = run(json!({"op":"edit_slides","document":new,"expected_revision":new["revision"],"operations":slides}))["document"].clone();
            let narrow = run(json!({"op":"resize_canvas","document":usual,"expected_revision":usual["revision"],"width":960,"height":720,"mode":"scale"}))["document"].clone();
            for (page, document) in [("16:9", &usual), ("4:3", &narrow)] {
                let named = overflows(&document["deck"]);
                if named.is_empty() && font.is_none() { saved(document); }
                found.extend(named.into_iter().map(|message| format!("{} {font:?} {page}: {message}", preset["id"])));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_picture_with_too_few_pixels_is_named_with_its_numbers() {
    let compiled = compile(Some("trust"), json!([{"title":"Plan","layout":"cover","image":picture(&png(320, 200, |_, _| [90; 3]), json!({"arrangement":"full"}))}])).unwrap();
    let message = compiled["issues"].as_array().unwrap().iter().find(|issue| issue["code"] == "PICTURE_ENLARGED").unwrap()["message"].as_str().unwrap();
    assert!(message.contains("320 x 180 pixels of the picture (320 x 200) in a frame of 1280 x 720, 4.0 times"), "{message}");
}

#[test]
fn what_a_picture_on_these_slides_cannot_be_is_refused() {
    let photo = photo();
    let cover = |more: Value| json!([{"title":"Plan","layout":"cover","image":picture(&photo, more)}]);
    for (preset, sections, expected) in [
        (Some("trust"), cover(json!({"caption":"Harbor"})), "shows no caption"),
        (Some("trust"), cover(json!({"focus":[1.2, 0.5]})), "each from 0 to 1"),
        (None, cover(json!({})), "a picture needs a design"),
        (Some("trust"), json!([{"title":"Plan","layout":"columns","body":["A","B"],"image":picture(&photo, json!({}))}]), "shows no picture"),
        (Some("trust"), json!([{"title":"Plan","layout":"image","image":picture(&photo, json!({"arrangement":"full"}))}]), "arrangement and focus are for"),
        (Some("trust"), json!([{"title":"Plan","layout":"image","image":picture(&photo, json!({"alt":""}))}]), "say what the picture shows"),
        (Some("trust"), json!([{"title":"Plan","layout":"cover","image":picture(&png(4000, 2200, |_, _| [90; 3]), json!({}))}]), "4000 x 2200 pixels"),
    ] {
        let error = compile(preset, sections).unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
    }
    let new = run(json!({"op":"create_presentation","id":"new","title":"New","setup":{"design_preset":"trust"}}));
    let wrong = json!({"title":"Plan","pattern":{"id":"focus/full"},"slots":{"picture":{"kind":"picture","base64":photo,"mime_type":"image/png"}}});
    let error = execute_request(json!({"op":"apply_operations","document":new,"expected_revision":new["revision"],"expected_hash":new["hash"],"operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":wrong}]})).unwrap_err().to_string();
    assert!(error.contains("structure/cover") && error.contains("image block"), "{error}");
}

/// A deck without a preset has no layouts for these slides, so the picture is drawn with everything else on the slide, on any page.
#[test]
fn a_deck_without_a_preset_and_another_page_have_the_pictures_too() {
    // One of them has the shape of the page, so that nothing of it is cut off before the page gets another one.
    for (place, tall) in PLACES.into_iter().flat_map(|place| [(place, 800), (place, 720)]) {
        let photo = png(1280, tall, |_, _| [90, 120, 150]);
        let new = run(json!({"op":"create_presentation","id":"plain","title":"Plain","setup":{}}));
        let block = json!({"kind":"picture","base64":photo,"mime_type":"image/png","alt":"A harbor","arrangement":place});
        let plain = applied(&new, json!([{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"見直す理由","pattern":{"id":"structure/section"},"slots":{"number":label("01"),"picture":block}}}]));
        assert_eq!(findings(&plain), Vec::<String>::new(), "{place}");
        let trusted = document(&compile(Some("trust"), sections(&picture(&photo, json!({"arrangement":place})))).unwrap());
        for (name, document) in [("no preset", plain), ("trust", trusted)] {
            let narrow = run(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":1024,"height":768,"mode":"scale"}))["document"].clone();
            for slide in slides(&narrow) { assert!(whole(ending(slide, "-picture").unwrap(), [1280.0, f64::from(tall)]), "{name} {place} {tall} {}: the picture is cut and not squeezed", slide["title"]); }
            assert!(slides(&reopened(&narrow)).iter().all(|slide| ending(slide, "-picture").is_some()), "{name} {place}");
        }
    }
}

#[test]
fn another_picture_takes_the_place_of_the_former_one() {
    let (photo, other) = (photo(), png(900, 1200, |_, _| [40, 90, 60]));
    let start = document(&compile(Some("pop"), sections(&picture(&photo, json!({})))).unwrap());
    for document in [&start, &reopened(&start)] {
        let page = &slides(document)[1];
        let edited = applied(document, json!([{"op":"set_text_style","slide_id":page["id"],"ids":[ending(page, "-title").unwrap()["id"]],"style":{"color":"C00000"}}]));
        // In the report: only its slide is made anew.
        let mut report = edited["report"].clone();
        report["sections"][0]["image"] = picture(&other, json!({}));
        let updated = run(json!({"op":"update_report","document":edited,"expected_revision":edited["revision"],"report":report}))["document"].clone();
        let shown = ending(&slides(&updated)[0], "-picture").unwrap();
        assert!(shown["base64"] == json!(other) && whole(shown, [900.0, 1200.0]), "{}", shown["crop"]);
        assert_eq!(slides(&updated)[1..], slides(&edited)[1..], "the other slides stay as somebody has left them");
        // On the slide, as the Studio does it.
        let slide = &slides(&edited)[2];
        let was = ending(slide, "-picture").unwrap();
        let answer = run(json!({"op":"apply_image_edit","document":edited,"expected_revision":edited["revision"],"slide_id":slide["id"],"id":was["id"],"image":{"base64":other,"mime_type":"image/png","width":900,"height":1200}}))["document"].clone();
        let now = ending(&slides(&answer)[2], "-picture").unwrap();
        assert!(now["base64"] == json!(other) && close(frame(was), frame(now)) && whole(now, [900.0, 1200.0]) && now["visual"] == was["visual"], "{}", now["crop"]);
        saved(&answer);
    }
}

fn exchanged(document: &Value, slide: usize, other: &str, [width, height]: [u32; 2]) -> Value {
    let slide = &slides(document)[slide];
    run(json!({"op":"apply_image_edit","document":document,"expected_revision":document["revision"],"slide_id":slide["id"],"id":ending(slide, "-picture").unwrap()["id"],"image":{"base64":other,"mime_type":"image/png","width":width,"height":height}}))["document"].clone()
}

#[test]
fn a_picture_with_the_shape_of_its_frame_makes_room_for_one_of_another_shape() {
    let start = document(&compile(Some("trust"), sections(&picture(&png(1280, 720, |_, _| [90, 120, 150]), json!({"arrangement":"full"})))).unwrap());
    let was = ending(&slides(&start)[0], "-picture").unwrap();
    assert!(["left", "top", "right", "bottom"].iter().all(|side| was["crop"][side].as_f64().unwrap().abs() < 1e-9), "nothing is cut off: {}", was["crop"]);
    let next = exchanged(&start, 0, &png(900, 1200, |_, _| [40, 90, 60]), [900, 1200]);
    let now = ending(&slides(&next)[0], "-picture").unwrap();
    assert!(frame(now) == frame(was) && whole(now, [900.0, 1200.0]), "{}", now["crop"]);
}

/// An ordinary picture gives its frame and its look to another one as those of these slides do, also where somebody has stretched it.
#[test]
fn an_ordinary_picture_is_exchanged_within_its_frame() {
    let start = run(json!({"op":"create_presentation","id":"exchange","title":"見本の計画"}));
    let page = slides(&start)[0]["id"].clone();
    let look = json!({"picture_mask":"round_rect","adjustments":[{"name":"adj","value":12000}]});
    let had = |width: f64, crop: Value| {
        let mut picture = run(json!({"op":"create_picture","id":"harbor","base64":photo(),"mime_type":"image/png","alt":"A quiet harbor"}));
        for (key, value) in [("x", json!(80)), ("y", json!(120)), ("width", json!(width)), ("height", json!(400)), ("crop", crop), ("visual", look.clone())] { picture[key] = value; }
        applied(&start, json!([{"op":"add_elements","slide_id":page,"elements":[picture]}]))
    };
    let exchange = |document: &Value, base64: &str, mime_type: &str, [width, height]: [u32; 2]| {
        let image = json!({"base64":base64,"mime_type":mime_type,"width":width,"height":height});
        let next = run(json!({"op":"apply_image_edit","document":document,"expected_revision":document["revision"],"slide_id":page,"id":"harbor","image":image}))["document"].clone();
        ending(&slides(&next)[0], "harbor").unwrap().clone()
    };
    let cut = json!({"left":0.1,"right":0.2,"top":0.0,"bottom":0.0});
    for width in [448.0, 700.0] {
        let document = had(width, cut.clone());
        let was = ending(&slides(&document)[0], "harbor").unwrap();
        let now = exchange(&document, &png(900, 1200, |_, _| [40, 90, 60]), "image/png", [900, 1200]);
        assert!(frame(&now) == frame(was) && now["visual"] == was["visual"] && whole(&now, [900.0, 1200.0]), "{}", now["crop"]);
        // A small copy has the shape of its picture as nearly as whole pixels can, and what was cut off stays off.
        assert_eq!(exchange(&document, &png(9, 6, |_, _| [90, 120, 150]), "image/png", [9, 6])["crop"], was["crop"]);
        // A preset photo keeps its own point in view, also after one of the same shape.
        let [first, second] = ["photo:meeting", "photo:desk"].map(|name| exchange(&document, name, "image/jpeg", [1920, 1280]));
        for (photo, name) in [(&first, "meeting"), (&second, "desk")] {
            let focus = aislide_core::photos::catalog().photos.iter().find(|photo| photo.name == name).unwrap().focus;
            let side = |key: &str| photo["crop"][key].as_f64().unwrap();
            let seen = [("left", "right", focus[0]), ("top", "bottom", focus[1])].iter().all(|(near, far, at)| side(near) <= at + 1e-9 && 1.0 - side(far) >= at - 1e-9);
            assert!(seen && whole(photo, [1920.0, 1280.0]), "{name}: {}", photo["crop"]);
        }
    }
}

/// A picture for the mood alone gets words, in every way in which that can happen: it is a decoration no longer, also in the file.
#[test]
fn a_picture_with_words_is_no_decoration() {
    let start = document(&compile(Some("trust"), sections(&picture(&photo(), json!({"alt":""})))).unwrap());
    let page = slides(&start)[0]["id"].as_str().unwrap().to_owned();
    let id = ending(&slides(&start)[0], "-picture").unwrap()["id"].as_str().unwrap().to_owned();
    let state = |document: &Value| {
        let slide = &slides(document)[0];
        (ending(slide, "-picture").unwrap()["alt"].as_str().unwrap().to_owned(), slide["review"]["accessibility"][&id]["decorative"] == true)
    };
    let edit = |document: &Value, more: Value| {
        let mut request = json!({"document":document,"expected_revision":document["revision"]});
        request.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        run(request)["document"].clone()
    };
    let transaction = |document: &Value, operations: Value| run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}}))["document"].clone();
    let set = |metadata: Value| json!({"op":"set_accessibility","slide_id":page,"element_id":id,"metadata":metadata});
    let at = at(&slides(&start)[0], "-picture");
    let alt = |words: &str| json!([{"op":"replace","path":format!("/deck/slides/0/elements/{at}/alt"),"value":words}]);
    let whole_deck = |document: &Value| { let mut deck = document["deck"].clone(); deck["slides"][0]["elements"][at]["alt"] = json!("A quiet harbor"); json!([{"op":"replace","path":"/deck","value":deck}]) };
    let reported = |document: &Value| { let mut report = document["report"].clone(); report["sections"][0]["image"]["alt"] = json!("A quiet harbor"); edit(document, json!({"op":"update_report","report":report})) };
    for document in [start.clone(), reopened(&start)] {
        assert_eq!(state(&document), (String::new(), true));
        for (way, now) in [
            ("a field", transaction(&document, alt("A quiet harbor"))), ("a deck", transaction(&document, whole_deck(&document))), ("the report", reported(&document)),
            ("set_accessibility", edit(&document, set(json!({"description":"A quiet harbor"})))), ("apply_operations", applied(&document, json!([set(json!({"description":"A quiet harbor"}))]))),
        ] {
            for now in [&now, &reopened(&now)] { assert_eq!(state(now), ("A quiet harbor".into(), false), "{way}"); }
            assert!(!run(json!({"op":"check_accessibility","document":now}))["issues"].as_array().unwrap().iter().any(|issue| issue["element_id"] == json!(id)), "{way}");
            // An empty text sets no mark, and one that is set beside the words stays through edits of something else.
            assert_eq!(state(&transaction(&now, alt(""))), (String::new(), false), "{way}");
        }
        for marked in [edit(&document, set(json!({"description":"A quiet harbor","decorative":true}))), applied(&document, json!([set(json!({"description":"A quiet harbor","decorative":true}))]))] {
            assert_eq!(state(&marked), ("A quiet harbor".into(), true));
            assert_eq!(state(&transaction(&marked, json!([{"op":"replace","path":"/deck/slides/1/title","value":"見直す理由と時期"}]))), ("A quiet harbor".into(), true));
            assert_eq!(state(&transaction(&marked, alt("Boats in a harbor"))), ("Boats in a harbor".into(), false));
        }
    }
}

/// Somebody has exchanged the picture on the slide, and then the report arranges the slide in another way. The picture stays and goes along.
#[test]
fn a_picture_exchanged_on_the_slide_goes_along_with_the_arrangement() {
    let (photo, other) = (photo(), png(900, 1200, |_, _| [40, 90, 60]));
    let long = "問い合わせ窓口を一つにまとめて、答えを全員が読める場所に残すための進め方";
    for (from, to, title) in [("half", "full", "見直す理由"), ("full", "half", "見直す理由"), ("half", "band", "見直す理由"), ("band", "band", long)] {
        let start = document(&compile(Some("pop"), sections(&picture(&photo, json!({"arrangement":from})))).unwrap());
        for document in [&start, &reopened(&start)] {
            let edited = exchanged(document, 1, &other, [900, 1200]);
            let mut report = edited["report"].clone();
            (report["sections"][1]["title"], report["sections"][1]["image"]) = (json!(title), picture(&photo, json!({"arrangement":to})));
            let updated = run(json!({"op":"update_report","document":edited,"expected_revision":edited["revision"],"report":report}))["document"].clone();
            let mut anew = sections(&picture(&photo, json!({"arrangement":to})));
            anew[1]["title"] = json!(title);
            let anew = compile(Some("pop"), anew).unwrap();
            let (slide, expected) = (&slides(&updated)[1], &anew["deck"]["slides"][1]);
            let (shown, made) = (ending(slide, "-picture").unwrap(), ending(expected, "-picture").unwrap());
            assert!(shown["base64"] == json!(other) && whole(shown, [900.0, 1200.0]), "{from} to {to}: {}", shown["crop"]);
            assert!(close(frame(shown), frame(made)) && shown["visual"] == made["visual"], "{from} to {to}: {:?}, composed anew {:?}", frame(shown), frame(made));
            assert_eq!(ending(slide, "-veil").is_some(), to == "full", "{from} to {to}");
        }
    }
}

/// A size that somebody has given a title is not one of those among which composing chooses.
#[test]
fn another_design_keeps_the_size_that_somebody_gave_a_title() {
    let mut sections = sections(&picture(&photo(), json!({"arrangement":"half"})));
    sections[1]["title"] = json!("受け付けを一つにまとめて答えを残すための進め方");
    let mut deck = compile(Some("trust"), sections).unwrap()["deck"].clone();
    let own = at(&deck["slides"][1], "-title");
    let sizes = |title: &Value| -> Vec<Value> { title["format"]["paragraphs"].as_array().unwrap().iter().flat_map(|line| line["runs"].as_array().unwrap()).map(|run| run["style"]["font_size"].clone()).map(|size| if size.is_null() { title["font_size"].clone() } else { size }).collect() };
    for line in deck["slides"][1]["elements"][own]["format"]["paragraphs"].as_array_mut().unwrap() { for run in line["runs"].as_array_mut().unwrap() { run["style"]["font_size"] = json!(64.0); } }
    let answer = run(json!({"op":"apply_design_preset","deck":deck,"preset_id":"pop","include_warnings":true}));
    let title = ending(&answer["deck"]["slides"][1], "-title").unwrap();
    assert!(sizes(title).iter().all(|size| *size == 64.0), "{:?}", sizes(title));
    assert!(answer["warnings"].as_array().unwrap().iter().all(|warning| warning["element_id"] != title["id"]), "{}", answer["warnings"]);
}

#[test]
fn another_design_takes_the_picture_along() {
    let photo = photo();
    for place in PLACES {
        let image = picture(&photo, json!({"arrangement":place,"focus":[0.2, 0.5]}));
        let start = compile(Some("trust"), sections(&image)).unwrap()["deck"].clone();
        let mut moved = start.clone();
        let own = at(&moved["slides"][2], "-picture");
        moved["slides"][2]["elements"][own]["width"] = json!(300.0);
        for preset in ["pop", "minimal"] {
            let dressed = |deck: &Value| json!({"deck":run(json!({"op":"apply_design_preset","deck":deck,"preset_id":preset}))});
            let fresh = compile(Some(preset), sections(&image)).unwrap();
            for (slide, expected) in slides(&dressed(&start)).iter().zip(slides(&fresh)) {
                for name in ["-picture", "-veil"] {
                    let (Some(own), Some(made)) = (ending(slide, name), ending(expected, name)) else { assert!(ending(slide, name).is_none() && ending(expected, name).is_none()); continue; };
                    assert!(close(frame(own), frame(made)) && own["visual"] == made["visual"], "{preset} {place} {} {name}: {:?} {}, composed anew {:?} {}", slide["title"], frame(own), own["visual"], frame(made), made["visual"]);
                }
                let left = |slide: &Value| ending(slide, "-picture").unwrap()["crop"]["left"].as_f64().unwrap();
                assert!((left(slide) - left(expected)).abs() < 0.1, "{preset} {place}: the same part of the picture");
            }
            assert_eq!(ending(&slides(&dressed(&moved))[2], "-picture").unwrap()["width"], 300.0, "{preset} {place}: what somebody has moved stays");
        }
    }
}

/// The corners of a picture have a radius of their own in the file.
#[test]
fn rounded_corners_are_saved_and_can_be_changed_in_an_opened_file() {
    let start = document(&compile(Some("pop"), sections(&picture(&photo(), json!({})))).unwrap());
    let own = ending(&slides(&start)[0], "-picture").unwrap()["visual"].clone();
    assert_eq!((&own["picture_mask"], &own["adjustments"][0]["name"]), (&json!("round_rect"), &json!("adj")));
    let bytes = saved(&start);
    let opened = opened(&bytes)["document"].clone();
    assert_eq!(ending(&slides(&opened)[0], "-picture").unwrap()["visual"], own);
    assert!(saved(&opened) == bytes, "an unedited save changes nothing");
    let path = format!("/deck/slides/0/elements/{}/visual/adjustments/0/value", at(&slides(&opened)[0], "-picture"));
    let changed = run(json!({"op":"transaction","document":opened,"transaction":{"expected_revision":opened["revision"],"expected_hash":opened["hash"],"operations":[{"op":"replace","path":path,"value":2000}]}}))["document"].clone();
    let package = Package::open(saved(&changed)).unwrap();
    assert!(package.text("ppt/slides/slide1.xml").unwrap().contains(r#"<a:gd name="adj" fmla="val 2000"/>"#));
}

/// PowerPoint offers the place of a picture on a slide that gets the layout. As long as nobody has used it there is nothing to see and nothing to report.
#[test]
fn the_layouts_have_a_place_for_a_picture() {
    let new = run(json!({"op":"create_presentation","id":"places","title":"Places","setup":{"design_preset":"trust"}}));
    let laid = run(json!({"op":"assign_layout","deck":new["deck"],"slide_id":slides(&new)[0]["id"],"layout_id":"preset-cover-half"}));
    assert!(elements(&laid["slides"][0]).iter().all(|element| element["format"]["placeholder"]["kind"] != "picture"), "the place stays on the layout");
    let made = run(json!({"op":"new_document","id":"places","deck":laid}));
    let mut package = Package::open(saved(&made)).unwrap();
    let parts: Vec<String> = package.parts().keys().filter(|path| path.starts_with("ppt/slideLayouts/") && path.ends_with(".xml")).cloned().collect();
    assert_eq!(parts.iter().filter(|path| package.text(path).unwrap().contains(r#"<p:ph type="pic" idx="15"/>"#)).count(), 11);
    let empty = r#"<p:sp><p:nvSpPr><p:cNvPr id="90" name="Picture Placeholder 9"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="pic" idx="15"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp></p:spTree>"#;
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replace("</p:spTree>", empty);
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let answer = opened(&bytes);
    assert!(!answer["warnings"].to_string().contains("Picture Placeholder"), "{}", answer["warnings"]);
    assert!(saved(&answer["document"]) == bytes, "an unedited save changes nothing");
    let checked = run(json!({"op":"preflight_presentation","document":answer["document"]}));
    assert!(!checked["findings"].to_string().contains("NATIVE_OBJECT_NOT_PREVIEWED"), "{}", checked["findings"]);
    // Nobody can put one on a slide, because no file would come back with it.
    let mut deck = laid.clone();
    let place = ending(layout(&made, "preset-cover-half"), "preset-picture").unwrap().clone();
    deck["slides"][0]["elements"].as_array_mut().unwrap().push(place);
    assert!(execute_request(json!({"op":"new_document","id":"wrong","deck":deck})).is_err());
}

fn with_slides(document: &Value) -> Value {
    let operations: Vec<Value> = ["section", "columns", "pictured"].map(|id| json!({"op":"insert","id":id,"title":id})).into();
    run(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":operations}))["document"].clone()
}

/// The design of a preset as an earlier version made it, with a drawing on each of these slides. The rest of it is as it is today.
fn earlier(preset: &str) -> Value {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/design-presets-v2.json")).unwrap();
    let drawn = fixture["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == preset).unwrap()["layouts"].as_array().unwrap().clone();
    let mut deck = run(json!({"op":"create_presentation","id":"earlier","title":"Earlier","setup":{"design_preset":preset}}))["deck"].clone();
    let layouts = deck["design"]["layouts"].as_array_mut().unwrap();
    layouts.retain(|layout| !["-half", "-full", "-band"].iter().any(|place| layout["id"].as_str().unwrap().ends_with(place)));
    for layout in layouts { if let Some(drawn) = drawn.iter().find(|drawn| drawn["id"] == layout["id"]) { *layout = drawn.clone(); } }
    with_slides(&run(json!({"op":"new_document","id":"earlier","deck":deck})))
}

#[test]
fn a_deck_from_before_these_layouts_keeps_its_design_and_can_get_the_new_look() {
    let block = json!({"kind":"picture","base64":photo(),"mime_type":"image/png","alt":"A harbor"});
    let cover = json!({"title":"窓口の見直し","pattern":{"id":"structure/cover"},"slots":{"subtitle":text("現状と進め方"),"meta":label("2026年12月")}});
    let mut pictured = cover.clone();
    pictured["slots"]["picture"] = block;
    let operations = json!([
        {"op":"compose_slide","slide_id":"slide-1","id":"c","spec":cover},
        {"op":"compose_slide","slide_id":"section","id":"c","spec":{"title":"見直す理由","pattern":{"id":"structure/section"},"slots":{"number":label("01"),"subtitle":text("現状と進め方")}}},
        {"op":"compose_slide","slide_id":"columns","id":"c","spec":{"title":"三つの理由","pattern":{"id":"columns/3"},"slots":{"column-1":card("一つ目"),"column-2":card("二つ目"),"column-3":card("三つ目")}}},
        {"op":"compose_slide","slide_id":"pictured","id":"c","spec":pictured}
    ]);
    for (turn, preset) in PRESETS.into_iter().enumerate() {
        let made = applied(&earlier(preset), operations.clone());
        let new = applied(&with_slides(&run(json!({"op":"create_presentation","id":"new","title":"New","setup":{"design_preset":preset}}))), operations.clone());
        for document in [&made, &reopened(&made)] {
            assert_eq!(source(&document["deck"]), format!("preset:{preset}"));
            let ids: Vec<&Value> = slides(document).iter().map(|slide| &slide["layout_id"]).collect();
            assert_eq!(ids, ["preset-cover", "preset-section", "preset-title-only", "preset-cover"], "{preset}");
            // The slide with a picture leaves the drawing of its layout out.
            assert!(slides(document)[3]["hide_master_graphics"] == true && ending(&slides(document)[3], "-picture").is_some(), "{preset}");
            assert!(slides(document)[..3].iter().all(|slide| slide["hide_master_graphics"] != true), "{preset}");
            assert_eq!(findings(document), Vec::<String>::new(), "{preset}");
            // The same design again brings the slides to the new look, and another one does as well.
            for next in [preset, PRESETS[(turn + 1) % PRESETS.len()]] {
                let dressed = run(json!({"op":"apply_design_preset","deck":document["deck"],"origin":document["origin"],"preset_id":next}));
                assert_eq!(source(&dressed), format!("preset:{next}"), "{preset} -> {next}");
                let layouts = dressed["design"]["layouts"].as_array().unwrap();
                assert_eq!(layouts.len(), 21, "{preset} -> {next}");
                let left: Vec<&Value> = layouts.iter().filter(|layout| ["preset-cover", "preset-section", "preset-statement"].iter().any(|id| layout["id"].as_str().unwrap().starts_with(id))).flat_map(elements).filter(|element| element["type"] != "text").collect();
                assert!(left.is_empty(), "{preset} -> {next}: {left:?}");
                // Also in the file that the deck came from, where the drawings go and the new layouts come.
                let patched = run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":dressed}]}}))["document"].clone();
                let again = reopened(&patched);
                assert_eq!((source(&again["deck"]), again["deck"]["design"]["layouts"].as_array().unwrap().len()), (format!("preset:{next}"), 21), "{preset} -> {next}, in the file");
                assert_eq!(slides(&again).iter().map(|slide| &slide["layout_id"]).collect::<Vec<_>>(), slides(&patched).iter().map(|slide| &slide["layout_id"]).collect::<Vec<_>>(), "{preset} -> {next}, in the file");
                if next != preset { continue; }
                for (slide, expected) in dressed["slides"].as_array().unwrap()[..2].iter().zip(slides(&new)) {
                    for (own, made) in elements(slide).iter().zip(elements(expected)) { assert!(own["id"] == made["id"] && close(frame(own), frame(made)), "{preset} {}: {:?}, composed anew {:?}", own["id"], frame(own), frame(made)); }
                }
            }
        }
        // A layout of today that somebody has edited is not one from before.
        let mut edited = new["deck"].clone();
        let which = edited["design"]["layouts"].as_array().unwrap().iter().position(|layout| layout["id"] == "preset-cover-band").unwrap();
        let title = at(&edited["design"]["layouts"][which], "title");
        let y = edited["design"]["layouts"][which]["elements"][title]["y"].as_f64().unwrap();
        edited["design"]["layouts"][which]["elements"][title]["y"] = json!(y - 8.0);
        let error = execute_request(json!({"op":"apply_design_preset","deck":edited,"preset_id":"pop"})).unwrap_err().to_string();
        assert!(error.contains("templates were edited"), "{preset}: {error}");
    }
}

/// Another accent gives a title that cannot be read in it the ink of the theme, and the next one gives the accent back. The design is known all the while.
#[test]
fn a_title_in_the_accent_color_follows_the_theme() {
    let start = document(&compile(Some("trust"), sections(&Value::Null)).unwrap());
    let title = |document: &Value| ending(&slides(document)[0], "-title").unwrap()["color"].clone();
    assert_eq!(title(&start), "@accent1");
    let theme = start["deck"]["design"]["theme"].clone();
    let mut light = theme.clone();
    light["colors"]["accent1"] = json!("FFD54F");
    let apply = |deck: &Value, theme: &Value| json!({"deck":run(json!({"op":"apply_theme","deck":deck,"theme":theme}))});
    for document in [&start, &reopened(&start)] {
        let next = apply(&document["deck"], &light);
        assert_eq!((title(&next), source(&next["deck"])), (json!("@dk1"), "preset:trust".to_owned()));
        let back = apply(&next["deck"], &theme);
        assert_eq!((title(&back), source(&back["deck"])), (json!("@accent1"), "preset:trust".to_owned()));
        // Whoever changes the color in PowerPoint leaves the words as they are, and the design is the same one.
        let mut changed = document["deck"].clone();
        changed["design"]["theme"]["colors"]["accent1"] = json!("FFD54F");
        assert_eq!(source(&changed), "preset:trust");
    }
}
