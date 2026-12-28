//! Words in an accent color, and words on it, can be read whatever the colors of a brand are: on composed slides, in tables and in parts, when they are
//! made and after a change of the theme, there and back.
use aislide_core::{execute_request, package::Package};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const DESIGNS: [Option<&str>; 8] = [None, Some("public"), Some("minimal"), Some("stylish"), Some("pop"), Some("dynamic"), Some("trust"), Some("luxury")];

fn request(value: Value) -> Value { let name = value["op"].clone(); execute_request(value).unwrap_or_else(|error| panic!("{name}: {error}")) }

fn applied(document: &Value, operations: Value) -> Value {
    request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}))["document"].clone()
}

/// A pale yellow, a bright orange, and light words on a dark page.
fn palettes() -> [(&'static str, Value); 3] {
    let colors = |[dk1, lt1, dk2, lt2]: [&str; 4], accents: [&str; 6]| {
        let mut colors = json!({"dk1":dk1,"lt1":lt1,"dk2":dk2,"lt2":lt2,"hlink":"1A73E8","folHlink":"6A1B9A"});
        for (index, accent) in accents.iter().enumerate() { colors[format!("accent{}", index + 1)] = json!(accent); }
        colors
    };
    [
        ("pale", colors(["222222", "FFFFFF", "555555", "F2F2F2"], ["FFD54F", "B2EBF2", "FFCCBC", "FFF59D", "DCEDC8", "E1BEE7"])),
        ("bright", colors(["1F1F1F", "FFFFFF", "595959", "F5F5F5"], ["F57C00", "FFB300", "00897B", "3949AB", "8D6E63", "546E7A"])),
        ("dark", colors(["F4F6F8", "10151C", "B8C4D0", "1D2733"], ["6CB8FF", "5FD3A8", "FF9BA3", "F2C14E", "B7D96A", "D5A6E6"])),
    ]
}

/// The theme of a design, or the one that a deck has without any, and the same with other colors.
fn theme(design: Option<&str>) -> Value {
    let Some(design) = design else { let found = request(json!({"op":"design_defaults"})); return found.get("theme").cloned().unwrap_or(found); };
    request(json!({"op":"design_presets"})).as_array().unwrap().iter().find(|entry| entry["id"] == design).unwrap()["design"]["theme"].clone()
}

fn painted(design: Option<&str>, colors: &Value) -> Value { let mut theme = theme(design); theme["name"] = json!("Brand"); theme["colors"] = colors.clone(); theme }

fn setup(design: Option<&str>, theme: Value) -> Value { let mut setup = json!({"theme":theme}); if let Some(design) = design { setup["design_preset"] = json!(design); } setup }

fn card(name: &str, detail: &str) -> Value { json!({"kind":"cards","items":[{"label":name,"detail":detail}]}) }
fn label(text: &str) -> Value { json!({"kind":"label","text":text}) }
fn text(value: &str) -> Value { json!({"kind":"text","paragraphs":[{"runs":[{"text":value}]}]}) }
fn number(value: &str, name: &str) -> Value { json!({"kind":"metric","value":value,"label":name,"detail":"前の年と比べた値"}) }

/// Slides with everything that composing sets in an accent color or on one.
fn slides() -> Vec<(&'static str, Value)> {
    let columns = |message: Value| json!({"title":"三つの改善","pattern":{"id":"columns/3","message_band":true},"slots":{
        "column-1":card("申請", "画面から入れる"),
        "column-2":{"kind":"text","paragraphs":[{"runs":[{"text":"承認","style":{"bold":true}}]},{"runs":[{"text":"上長が見る"}]}]},
        "column-3":number("42%", "利用率"),"message":message}});
    let sentence = |style: &str| columns(json!({"kind":"emphasis","paragraphs":[{"runs":[{"text":"来月から全部門で使う"}]}],"emphasis":{"style":style}}));
    let table = |highlight: Value| json!({"title":"三つの案","pattern":{"id":"compare/table-full"},"slots":{"decision":text("案Aで進める"),
        "table":{"kind":"table","rows":[["観点","案A","案B"],["費用","320万円","1,280万円"],["期間","三か月","六か月"]],"highlight":highlight}}});
    let mut briefing = sentence("rule");
    briefing["component_profile"] = json!("technical_briefing");
    let mut tiles = json!({"title":"八つの項目","pattern":{"id":"grid/4x2"},"slots":{}});
    for (row, column) in (1..=2).flat_map(|row| (1..=4).map(move |column| (row, column))) { tiles["slots"][format!("cell-{row}-{column}")] = label("短い語"); }
    let mut marked = columns(text(""));
    marked["slots"]["message"]["paragraphs"][0]["runs"] = json!([{"text":"来月から"},{"text":"全部門","style":{"bold":true}},{"text":"で使う"}]);
    vec![
        ("cards", columns(text("来月から全部門で使う"))), ("marked", marked), ("rule", sentence("rule")), ("tint", sentence("tint")), ("solid", sentence("solid")), ("briefing", briefing),
        ("table", table(Value::Null)), ("highlight", table(json!(2))), ("tiles", tiles),
        ("steps", json!({"title":"申請の流れ","pattern":{"id":"sequence/steps-h","count":3},"slots":{"step-1":card("申請", "画面から入れる"),"step-2":card("承認", "上長が見る"),"step-3":card("記録", "台帳に残る")}})),
        ("lanes", json!({"title":"担当ごとの流れ","pattern":{"id":"sequence/swimlane","count":2},"slots":{"lane-1":label("申請する部門"),"lane-2":label("情報システム"),
            "canvas":{"kind":"graph","input":{"version":1,"title":"流れ","columns":2,"nodes":[{"id":"a","label":"申請"},{"id":"b","label":"承認"}],"edges":[{"id":"e","source":"a","target":"b"}]}}}})),
        ("closing", json!({"title":"まとめ","pattern":{"id":"structure/closing","count":2},"slots":{"message":{"kind":"statement","text":"承認をお願いします"},"action-1":card("予算", "今月の会議で決める"),"action-2":card("体制", "来月に決める")}})),
    ]
}

fn composed(setup: Value) -> Value {
    let new = request(json!({"op":"create_presentation","id":"brand","title":"Brand","setup":setup}));
    let mut pages: Vec<Value> = slides().iter().map(|(name, _)| json!({"op":"insert","id":name,"title":name})).collect();
    pages.push(json!({"op":"remove","slide_id":"slide-1"}));
    let empty = request(json!({"op":"edit_slides","document":new,"expected_revision":new["revision"],"operations":pages}))["document"].clone();
    applied(&empty, slides().into_iter().map(|(name, spec)| json!({"op":"compose_slide","slide_id":name,"id":"c","spec":spec})).collect())
}

/// The document after a change of its design, with its file and its parts as the clients send them.
fn redesigned(document: &Value, mut change: Value) -> (Value, Vec<Value>) {
    change["deck"] = document["deck"].clone();
    if !document["origin"].is_null() { change["origin"] = document["origin"].clone(); change["parts"] = document["parts"].clone(); }
    let answer = request(change);
    let (deck, warnings) = if answer.get("deck").is_some() { (&answer["deck"], answer["warnings"].as_array().cloned().unwrap_or_default()) } else { (&answer, Vec::new()) };
    let operations = json!([{"op":"replace","path":"/deck","value":deck}]);
    (request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}}))["document"].clone(), warnings)
}

fn themed(document: &Value, theme: &Value) -> Value { redesigned(document, json!({"op":"apply_theme","theme":theme})).0 }

fn saved(document: &Value) -> Vec<u8> { STANDARD.decode(request(json!({"op":"export_presentation","document":document}))["base64"].as_str().unwrap()).unwrap() }

fn opened(bytes: &[u8]) -> Value { request(json!({"op":"open_presentation","id":"opened","base64":STANDARD.encode(bytes)}))["document"].clone() }

/// Texts that are hard to read.
fn pale(document: &Value) -> Vec<String> {
    let found = request(json!({"op":"check_accessibility","document":document}));
    assert!(found["contrast_checked"].as_u64().unwrap() > 20, "{found}");
    found["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "text_contrast_low").map(|issue| format!("{} {} {:.2}", issue["slide_id"], issue["element_id"], issue["contrast_ratio"].as_f64().unwrap())).collect()
}

fn element<'a>(document: &'a Value, slide: &str, id: &str) -> &'a Value {
    let slide = document["deck"]["slides"].as_array().unwrap().iter().find(|entry| entry["id"] == slide).unwrap();
    slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap_or_else(|| panic!("no {id} on {}", slide["id"]))
}

/// Everything that differs between two decks, by its place, but for what stays as it was composed: whether the words of the second voice are gray, which can
/// be read either way, and the color of the words that an arrow has not.
fn differences(left: &Value, right: &Value) -> Vec<String> {
    fn said(value: &Value, path: String, found: &mut BTreeMap<String, Value>) {
        match value {
            Value::Object(fields) => for (key, value) in fields { said(value, format!("{path}/{key}"), found); },
            Value::Array(entries) => for (index, value) in entries.iter().enumerate() { said(value, format!("{path}/{}", value["id"].as_str().map_or(index.to_string(), String::from)), found); },
            value => { found.insert(path, value.clone()); }
        }
    }
    let [left, right] = [left, right].map(|document| { let mut found = BTreeMap::new(); said(&document["deck"]["slides"], String::new(), &mut found); found });
    left.keys().chain(right.keys().filter(|path| !left.contains_key(*path))).filter(|path| left.get(*path) != right.get(*path)).map(|path| format!("{path}: {:?} and {:?}", left.get(path), right.get(path)))
        .filter(|found| !found.contains("-connector-") && (!found.contains("@dk2") || found.contains("@accent") || found.contains("@lt1"))).collect()
}

/// The color of the first words of a text, or of a cell in the header of a table.
fn color(element: &Value) -> Value { let own = &element["format"]["paragraphs"][0]["runs"][0]["style"]["color"]; if own.is_null() { element["color"].clone() } else { own.clone() } }
fn header(table: &Value, column: usize) -> Value {
    let cell = table["format"]["cells"].as_array().into_iter().flatten().find(|cell| cell["row"] == 0 && cell["column"] == column).cloned().unwrap_or_default();
    let said = ["/style/text_format/paragraphs/0/runs/0/style/color", "/style/text_style/color"].into_iter().find_map(|path| cell.pointer(path).cloned());
    said.unwrap_or(json!("@lt1"))
}

#[test]
fn every_word_can_be_read_in_the_colors_of_any_brand_and_gets_its_own_back() {
    for design in DESIGNS {
        let made = composed(setup(design, theme(design)));
        assert_eq!(pale(&made), Vec::<String>::new(), "{design:?}");
        for (name, colors) in palettes() {
            let brand = painted(design, &colors);
            let fresh = composed(setup(design, brand.clone()));
            assert_eq!(pale(&fresh), Vec::<String>::new(), "{design:?} {name}");
            // Another theme does to the slides what composing would have done in it.
            let next = themed(&made, &brand);
            assert_eq!(differences(&next, &fresh), Vec::<String>::new(), "{design:?} {name}");
            assert_eq!(differences(&themed(&next, &theme(design)), &made), Vec::<String>::new(), "{design:?} {name} and back");
        }
    }
}

#[test]
fn a_color_that_somebody_chose_stays_in_a_pale_theme() {
    let [(_, colors), ..] = palettes();
    for design in [Some("trust"), Some("luxury")] {
        let made = composed(setup(design, theme(design)));
        let mut rows = element(&made, "table", "c-table").clone();
        rows["format"]["cells"].as_array_mut().unwrap().iter_mut().find(|cell| cell["row"] == 0 && cell["column"] == 1).unwrap()["style"]["text_style"]["color"] = json!("@accent4");
        let own = applied(&made, json!([
            {"op":"set_text_style","slide_id":"cards","ids":["c-column-3-value"],"style":{"color":"@accent3"}},
            {"op":"set_text_style","slide_id":"cards","ids":["c-message"],"style":{"color":"B00020"}},
        ]));
        let at = own["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == "table").unwrap();
        let place = own["deck"]["slides"][at]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "c-table").unwrap();
        let own = request(json!({"op":"transaction","document":own,"transaction":{"expected_revision":own["revision"],"expected_hash":own["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/{at}/elements/{place}"),"value":rows}]}}))["document"].clone();
        let next = themed(&own, &painted(design, &colors));
        assert_eq!([color(element(&next, "cards", "c-column-3-value")), color(element(&next, "cards", "c-message"))], [json!("@accent3"), json!("B00020")], "{design:?}");
        assert_eq!([0, 1, 2].map(|column| header(element(&next, "table", "c-table"), column)), [json!("@dk1"), json!("@accent4"), json!("@dk1")], "{design:?}");
    }
}

/// White that somebody wrote into the header of a table is told from the white that the header has by itself, which gets dark on a pale accent. So it is after
/// another theme with a strong accent.
#[test]
fn a_white_header_that_somebody_chose_stays_white_in_a_pale_theme() {
    let [(_, colors), ..] = palettes();
    for design in [None, Some("trust")] {
        let made = composed(setup(design, theme(design)));
        let mut deck = made["deck"].clone();
        let slide = deck["slides"].as_array_mut().unwrap().iter_mut().find(|slide| slide["id"] == "table").unwrap();
        let table = slide["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["id"] == "c-table").unwrap();
        table["format"]["cells"].as_array_mut().unwrap().iter_mut().find(|cell| cell["row"] == 0 && cell["column"] == 1).unwrap()["style"]["text_style"]["color"] = json!("FFFFFF");
        let own = request(json!({"op":"transaction","document":made,"transaction":{"expected_revision":made["revision"],"expected_hash":made["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))["document"].clone();
        let strong = themed(&own, &painted(design, &theme(Some("public"))["colors"]));
        assert_eq!([0, 1, 2].map(|column| header(element(&strong, "table", "c-table"), column)), [json!("@lt1"), json!("FFFFFF"), json!("@lt1")], "{design:?}");
        for document in [&own, &strong] {
            let next = themed(document, &painted(design, &colors));
            assert_eq!(next["deck"]["design"]["theme"]["colors"]["lt1"], "FFFFFF");
            assert_eq!([0, 1, 2].map(|column| header(element(&next, "table", "c-table"), column)), [json!("@dk1"), json!("FFFFFF"), json!("@dk1")], "{design:?}");
        }
    }
}

/// The name on a card has the ink where a pale accent cannot be read, and the accent again in a strong theme. The same dark color in digits is a choice, and stays.
#[test]
fn a_dark_name_that_somebody_chose_stays_dark_in_a_strong_theme() {
    let [(_, colors), ..] = palettes();
    let design = Some("minimal");
    let made = composed(setup(design, painted(design, &colors)));
    let name = |document: &Value| color(element(&themed(document, &theme(design)), "cards", "c-column-1"));
    assert_eq!(name(&made), "@accent1");
    let mut deck = made["deck"].clone();
    let slide = deck["slides"].as_array_mut().unwrap().iter_mut().find(|slide| slide["id"] == "cards").unwrap();
    let card = slide["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["id"] == "c-column-1").unwrap();
    card["format"]["paragraphs"][0]["runs"][0]["style"]["color"] = colors["dk1"].clone();
    let own = request(json!({"op":"transaction","document":made,"transaction":{"expected_revision":made["revision"],"expected_hash":made["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))["document"].clone();
    assert_eq!(name(&own), colors["dk1"]);
}

/// The master of a new deck can have a pale theme of its own. A preset takes its slides to another master, whose accent is strong.
#[test]
fn a_header_gets_white_again_when_a_preset_takes_its_slide_from_a_pale_master() {
    let [(_, colors), ..] = palettes();
    let made = composed(setup(None, theme(None)));
    let headers = |document: &Value| [0, 1, 2].map(|column| header(element(document, "table", "c-table"), column));
    let own = redesigned(&made, json!({"op":"set_master_theme","master_id":"master-1","theme":painted(None, &colors)})).0;
    assert_eq!(headers(&own), ["@dk1", "@dk1", "@dk1"]);
    let next = redesigned(&own, json!({"op":"apply_design_preset","preset_id":"trust"})).0;
    assert_eq!(headers(&next), ["@lt1", "@lt1", "@lt1"]);
}

/// A number, the number of a step and the name on a card have the accent. The dark ink that somebody gives them instead stays when a pale accent comes, for
/// which composing would choose the same ink, and when a strong one comes back.
#[test]
fn the_ink_that_somebody_chose_stays_when_an_accent_can_be_read_again() {
    let [(_, colors), ..] = palettes();
    // The number of a step has the accent where it stands on a disc on the head of its card, and a name where cards have no area.
    for (design, texts) in [(Some("trust"), vec![("cards", "c-column-3-value")]), (Some("minimal"), vec![("cards", "c-column-3-value"), ("cards", "c-column-1")]), (Some("luxury"), vec![("cards", "c-column-3-value"), ("cards", "c-column-1")]),
        (Some("dynamic"), vec![("cards", "c-column-3-value"), ("steps", "c-step-1-number")])] {
        let made = composed(setup(design, theme(design)));
        let inks = |document: &Value| -> Vec<Value> { texts.iter().map(|(slide, id)| color(element(document, slide, id))).collect() };
        assert_eq!(inks(&made), vec![json!("@accent1"); texts.len()], "{design:?}");
        let own = applied(&made, texts.iter().map(|(slide, id)| json!({"op":"set_text_style","slide_id":slide,"ids":[id],"style":{"color":"@dk1"}})).collect());
        let pale = themed(&own, &painted(design, &colors));
        let back = themed(&pale, &theme(design));
        for document in [&own, &pale, &back] { assert_eq!(inks(document), vec![json!("@dk1"); texts.len()], "{design:?}"); }
        // What nobody has touched has the accent again. So has a number whose unit alone has another color.
        assert_eq!(inks(&themed(&themed(&made, &painted(design, &colors)), &theme(design))), inks(&made), "{design:?}");
        let mut unit = made["deck"].clone();
        let slide = unit["slides"].as_array_mut().unwrap().iter_mut().find(|slide| slide["id"] == "cards").unwrap();
        let number = slide["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["id"] == "c-column-3-value").unwrap();
        let runs = number["format"]["paragraphs"][0]["runs"].as_array_mut().unwrap();
        let mut percent = runs[0].clone(); runs[0]["text"] = json!("42"); percent["text"] = json!("%"); percent["style"]["color"] = json!("B00020"); runs.push(percent);
        let unit = request(json!({"op":"transaction","document":made,"transaction":{"expected_revision":made["revision"],"expected_hash":made["hash"],"operations":[{"op":"replace","path":"/deck","value":unit}]}}))["document"].clone();
        let back = themed(&themed(&unit, &painted(design, &colors)), &theme(design));
        let number = element(&back, "cards", "c-column-3-value");
        assert_eq!((color(number), &number["format"]["paragraphs"][0]["runs"][1]["style"]["color"]), (json!("@accent1"), &json!("B00020")), "{design:?}");
    }
}

#[test]
fn an_opened_presentation_takes_a_pale_theme_and_another_one() {
    let [(_, colors), ..] = palettes();
    for design in [Some("trust"), Some("dynamic"), Some("luxury")] {
        let made = composed(setup(design, theme(design)));
        let next = themed(&opened(&saved(&made)), &painted(design, &colors));
        assert_eq!(pale(&next), Vec::<String>::new(), "{design:?}");
        let again = opened(&saved(&next));
        assert_eq!(pale(&again), Vec::<String>::new(), "{design:?}");
        for document in [&next, &again] {
            let back = themed(document, &theme(design));
            assert_eq!(pale(&back), Vec::<String>::new(), "{design:?}");
            saved(&back);
            // Every word of a file says its color, so the ink of a name could be anybody's. A number and the header of a table have one place each.
            assert_eq!((color(element(&back, "cards", "c-column-3-value")), header(element(&back, "table", "c-table"), 0)), (json!("@accent1"), json!("@lt1")), "{design:?}");
        }
    }
}

/// A table without cells of its own, as earlier versions made it, has a white header, and one with cells keeps whatever else they say.
#[test]
fn the_header_of_any_table_follows_the_accent() {
    let [(_, colors), (_, bright), _] = palettes();
    let (own, brand) = (theme(Some("trust")), painted(Some("trust"), &colors));
    let mut deck = composed(setup(Some("trust"), own.clone()));
    let at = deck["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == "tiles").unwrap();
    let rows = json!([["Name", "Cost"], ["North", "12"], ["South", "9"]]);
    let tables = json!([
        {"type":"table","id":"bare","x":100,"y":100,"width":400,"height":120,"rows":rows,"font_size":18},
        {"type":"table","id":"said","x":100,"y":260,"width":400,"height":120,"rows":rows,"font_size":18,"format":{"cells":[
            {"row":0,"column":0,"style":{"fill":"@lt2","text_style":{"color":"@dk1"}}},
            {"row":0,"column":1,"style":{"text_format":{"paragraphs":[{"runs":[{"text":"Co","style":{"color":"@lt1"}},{"text":"st","style":{"italic":true}}]}]}}},
            {"row":2,"column":1,"style":{"fill":"@accent1","text_style":{"color":"@lt1","bold":true}}},
            {"row":2,"column":0,"style":{"fill":"@accent1"}}]}},
    ]);
    deck = request(json!({"op":"transaction","document":deck,"transaction":{"expected_revision":deck["revision"],"expected_hash":deck["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/{at}/elements"),"value":tables}]}}))["document"].clone();
    let slide = |document: &Value| document["deck"]["slides"][at]["elements"].clone();
    for brand in [brand, painted(Some("trust"), &bright)] {
        let next = themed(&deck, &brand);
        let cells = |id: &str| -> Vec<Value> {
            element(&next, "tiles", id)["format"]["cells"].as_array().unwrap().iter()
                .map(|cell| json!([cell["row"], cell["column"], cell["style"]["fill"], cell["style"]["text_style"], cell["style"]["text_format"]["paragraphs"][0]["runs"]])).collect()
        };
        let dark = json!({"color":"@dk1"});
        assert_eq!(cells("bare"), [json!([0, 0, null, dark, null]), json!([0, 1, null, dark, null])]);
        assert_eq!(cells("said"), [json!([0, 0, "@lt2", dark, null]), json!([0, 1, null, dark, [{"text":"Co","style":dark},{"text":"st","style":{"italic":true}}]]),
            json!([2, 0, "@accent1", null, null]), json!([2, 1, "@accent1", {"color":"@dk1","bold":true}, null])]);
        assert_eq!(pale(&next), Vec::<String>::new());
        let back = themed(&next, &own);
        assert_eq!(element(&back, "tiles", "bare")["format"].get("cells").and_then(Value::as_array).map_or(0, Vec::len), 0);
        assert_eq!([header(element(&back, "tiles", "said"), 0), header(element(&back, "tiles", "said"), 1)], [json!("@dk1"), json!("@lt1")]);
        assert_eq!(pale(&back), pale(&deck));
        assert_eq!(slide(&back).as_array().unwrap().len(), 2);
    }
}

/// A shadow that PowerPoint gave to the words of a header stays with them in another theme. An equation among the words is in the file and not in the
/// model, and a save does not write such a cell anew: its table keeps the look it had.
#[test]
fn a_table_that_powerpoint_has_changed_does_not_stop_another_theme() {
    let made = composed(setup(Some("trust"), theme(Some("trust"))));
    let page = slides().iter().position(|(name, _)| *name == "table").unwrap();
    let part = format!("ppt/slides/slide{}.xml", page + 1);
    let changed = |write: &dyn Fn(&str) -> (usize, String)| {
        let mut package = Package::open(saved(&made)).unwrap();
        let xml = package.text(&part).unwrap().to_owned();
        let table = xml.find("<a:tbl>").unwrap();
        let (at, addition) = write(&xml[table..]);
        package.replace_part(&part, format!("{}{addition}{}", &xml[..table + at], &xml[table + at..]).into_bytes()).unwrap();
        opened(&package.save().unwrap())
    };
    let [(_, colors), ..] = palettes();
    let brand = painted(Some("trust"), &colors);

    // A shadow stands behind the fill and in front of the fonts.
    let shaded = changed(&|table| (table.find("<a:latin").unwrap(), "<a:effectLst><a:outerShdw blurRad=\"38100\" dist=\"38100\" dir=\"2700000\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>".into()));
    let next = themed(&shaded, &brand);
    for column in 0..3 { assert_eq!(header(element(&next, "table", "c-table"), column), "@dk1", "column {column}"); }
    let file = saved(&next);
    assert!(Package::open(file.clone()).unwrap().text(&part).unwrap().contains("<a:outerShdw"));
    for column in 0..3 { assert_eq!(header(element(&opened(&file), "table", "c-table"), column), "@dk1", "column {column} of the file"); }

    let formula = changed(&|table| (table.find("</a:r>").unwrap() + "</a:r>".len(), "<a14:m xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\"><m:oMath xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"/></a14:m>".into()));
    let next = themed(&formula, &brand);
    assert_eq!(element(&next, "table", "c-table"), element(&formula, "table", "c-table"), "it stays as it is in the file");
    assert_eq!(header(element(&next, "highlight", "c-table"), 2), "@dk1");
    assert!(Package::open(saved(&next)).unwrap().text(&part).unwrap().contains("<m:oMath"));
    let (_, warnings) = redesigned(&formula, json!({"op":"apply_design_preset","preset_id":"dynamic","include_warnings":true}));
    assert!(warnings.iter().all(|warning| warning["code"] != "PRESET_TEXT_KEPT" || warning["message"].as_str().unwrap().contains("the text of this table")), "{warnings:?}");
}

/// The gray of a thin frame is worked out from the colors of a theme. What else PowerPoint gave to such a line stays.
#[test]
fn the_frame_of_a_card_follows_another_theme() {
    let made = composed(setup(Some("stylish"), theme(Some("stylish"))));
    let [.., (_, colors)] = palettes();
    let brand = painted(Some("stylish"), &colors);
    let expected = element(&composed(setup(Some("stylish"), brand.clone())), "cards", "c-column-1")["stroke"].clone();
    let had = element(&made, "cards", "c-column-1")["stroke"].clone();
    let frames = |document: &Value| -> Vec<Value> { ["c-column-1", "c-column-2", "c-column-3"].map(|id| element(document, "cards", id)["stroke"].clone()).to_vec() };
    assert_ne!(had, expected);
    let next = themed(&opened(&saved(&made)), &brand);
    assert_eq!(frames(&next), vec![expected.clone(); 3]);
    assert_eq!(frames(&themed(&opened(&saved(&next)), &theme(Some("stylish")))), vec![had.clone(); 3]);

    let mut package = Package::open(saved(&made)).unwrap();
    let part = "ppt/slides/slide1.xml";
    let xml = package.text(part).unwrap().to_owned();
    let shape = xml.find("name=\"c-column-2\"").unwrap();
    let end = shape + xml[shape..].find("</a:ln>").unwrap();
    package.replace_part(part, format!("{}<a:prstDash val=\"dash\"/>{}", &xml[..end], &xml[end..]).into_bytes()).unwrap();
    let next = themed(&opened(&package.save().unwrap()), &brand);
    assert_eq!((frames(&next), pale(&next)), (vec![expected; 3], vec![]));
    assert!(Package::open(saved(&next)).unwrap().text(part).unwrap().contains("<a:prstDash val=\"dash\"/>"));
}

#[test]
fn every_part_can_be_read_in_the_colors_of_any_brand() {
    let mut catalog = request(json!({"op":"part_catalog"}))["presets"].as_array().unwrap().clone();
    // The rich look of the interactive parts needs the whole page.
    for entry in catalog.clone().iter().filter(|entry| entry["category"] == "interactive") {
        let mut entry = entry.clone();
        let spec = &mut entry["example"]["data"]["spec"];
        spec["appearance"] = json!("showcase");
        for item in spec["items"].as_array_mut().unwrap() { item["metrics"] = json!([{"label":"Requests","value":"42","qualifier":"example"}]); }
        entry["example"]["layout"] = json!({"x":40,"y":0,"width":1200,"height":720,"show_title":false});
        catalog.push(entry);
    }
    for (name, colors) in palettes() {
        let mut found = Vec::new();
        for entries in catalog.chunks(100) {
            let mut document = request(json!({"op":"create_presentation","id":"parts","title":"Parts","setup":setup(Some("trust"), painted(Some("trust"), &colors))}));
            let pages: Vec<Value> = (0..entries.len()).map(|page| json!({"op":"insert","id":format!("page-{page}"),"title":format!("Page {page}"),"layout_id":"preset-blank"})).collect();
            document = request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":pages}))["document"].clone();
            let parts: Vec<Value> = entries.iter().enumerate().map(|(page, entry)| {
                let mut spec = entry["example"].clone();
                if spec["data"]["spec"]["appearance"] != "showcase" { spec["layout"] = json!({"x":72,"y":80,"width":1136,"height":505,"show_title":false,"fit":"contain"}); }
                json!({"op":"add_part","slide_id":format!("page-{page}"),"id":format!("part-{page}"),"spec":spec})
            }).collect();
            document = applied(&document, json!(parts));
            let issues = request(json!({"op":"check_accessibility","document":document}));
            found.extend(issues["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "text_contrast_low").map(|issue| {
                let page: usize = issue["slide_id"].as_str().unwrap()["page-".len()..].parse().unwrap();
                format!("{} {} {:.2}", entries[page]["id"].as_str().unwrap(), issue["element_id"], issue["contrast_ratio"].as_f64().unwrap())
            }));
        }
        assert_eq!(found, Vec::<String>::new(), "{name}");
    }
}
