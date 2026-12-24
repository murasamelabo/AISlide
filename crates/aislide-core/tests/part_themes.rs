//! The parts of a deck go along when it gets another design or theme: their colors follow, and they can still be updated.
use aislide_core::execute_request;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn request(value: Value) -> Value { execute_request(value).unwrap_or_else(|error| panic!("{error}")) }

fn catalog() -> Vec<Value> { request(json!({"op":"part_catalog"}))["presets"].as_array().unwrap().clone() }

fn theme(preset: &str) -> Value {
    request(json!({"op":"design_presets"})).as_array().unwrap().iter().find(|entry| entry["id"] == preset).unwrap()["design"]["theme"].clone()
}

/// The theme of `preset` with the colors of another one.
fn painted(preset: &str, colors: &Value) -> Value {
    let mut theme = theme(preset);
    theme["name"] = json!("Painted");
    theme["colors"] = colors.clone();
    theme
}

fn edited(document: &Value, operations: Value) -> Value {
    request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}}))
}

fn with_deck(document: &Value, deck: &Value) -> Value { edited(document, json!([{"op":"replace","path":"/deck","value":deck}])) }

/// The document after `op`, with the file and the parts of an opened presentation, as the SDK sends them.
fn redesigned(document: &Value, mut change: Value) -> Value {
    change["deck"] = document["deck"].clone();
    if !document["origin"].is_null() { change["origin"] = document["origin"].clone(); change["parts"] = document["parts"].clone(); }
    with_deck(document, &request(change))
}

/// A deck with one part on each of its slides after the first one.
fn deck(setup: &Value, specs: &[Value]) -> Value {
    let mut document = request(json!({"op":"create_presentation","id":"themes","title":"Themes","setup":setup}));
    let pages: Vec<Value> = (0..specs.len()).map(|page| json!({"op":"insert","id":format!("page-{page}"),"title":format!("Page {page}"),"layout_id":"preset-blank"})).collect();
    document = request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":pages}))["document"].clone();
    let parts: Vec<Value> = specs.iter().enumerate().map(|(page, spec)| json!({"op":"add_part","slide_id":format!("page-{page}"),"id":format!("part-{page}"),"spec":spec})).collect();
    request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":parts}))["document"].clone()
}

fn reopen(document: &Value) -> Value {
    let saved = request(json!({"op":"export_presentation","document":document}));
    request(json!({"op":"open_presentation","id":"reopened","base64":saved["base64"]}))["document"].clone()
}

fn part(document: &Value, page: usize) -> &Value { document["parts"].as_array().unwrap().iter().find(|part| part["element_id"] == format!("part-{page}")).unwrap() }

fn element(document: &Value, page: usize) -> &Value {
    let slide = document["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == format!("page-{page}")).unwrap();
    slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == format!("part-{page}")).unwrap()
}

fn update(document: &Value, page: usize, spec: &Value) -> Value {
    request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":format!("page-{page}"),"id":format!("part-{page}"),"spec":spec}))["document"].clone()
}

/// Everything that a drawing says, by its place. Some diagrams put a hash of their colors into the names of their pieces.
fn said(value: &Value, path: String, found: &mut BTreeMap<String, Value>) {
    match value {
        Value::Object(fields) => for (key, value) in fields { if key != "id" && key != "element_id" { said(value, format!("{path}/{key}"), found); } },
        Value::Array(entries) => for (index, value) in entries.iter().enumerate() { said(value, format!("{path}/{index}"), found); },
        value => { found.insert(path, value.clone()); }
    }
}

fn differences(left: &Value, right: &Value) -> Vec<String> {
    let [left, right] = [left, right].map(|value| { let mut found = BTreeMap::new(); said(value, String::new(), &mut found); found });
    left.keys().chain(right.keys()).filter(|path| left.get(*path) != right.get(*path)).map(|path| format!("{path}: {:?} and {:?}", left.get(path), right.get(path))).collect()
}

fn placed(entry: &Value) -> Value {
    let mut spec = entry["example"].clone();
    spec["layout"] = json!({"x":72,"y":80,"width":1136,"height":505,"show_title":false,"fit":"contain"});
    spec
}

/// The digits of all colors that name no slot of the theme. A line without a width has none that anybody sees, and a file says nothing about it.
fn fixed(element: &Value) -> Vec<String> {
    fn drop_unseen(value: &mut Value) {
        if value["stroke_width"] == 0.0 { value.as_object_mut().unwrap().remove("stroke"); }
        for child in value["children"].as_array_mut().into_iter().flatten() { drop_unseen(child); }
    }
    let (mut seen, mut found) = (element.clone(), BTreeMap::new());
    drop_unseen(&mut seen);
    said(&seen, String::new(), &mut found);
    found.into_iter().filter(|(path, value)| !path.ends_with("/text") && value.as_str().is_some_and(|value| value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))).map(|(_, value)| value.as_str().unwrap().to_owned()).collect()
}

#[test]
fn every_part_has_the_colors_that_it_would_have_been_made_with() {
    // With the same fonts and boxes a part differs in nothing else from one that was made with these colors.
    let red = theme("dynamic")["colors"].clone();
    let mut bright = theme("trust")["colors"].clone();
    bright["accent1"] = json!("FFD54F");
    for (batch, entries) in catalog().chunks(50).enumerate() {
        let specs: Vec<Value> = entries.iter().map(placed).collect();
        let made = deck(&json!({"design_preset":"trust"}), &specs);
        // The red design comes after the bright one, so that words that turned dark have to turn white again.
        let mut document = made.clone();
        for colors in [&bright, &red] {
            let theme = painted("trust", colors);
            let changed = redesigned(&document, json!({"op":"apply_theme","theme":theme}));
            let undone = request(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":changed["document"]["revision"],"receipt":changed["receipt"]}));
            assert_eq!((&undone["document"]["deck"], &undone["document"]["parts"]), (&document["deck"], &document["parts"]), "{batch}");
            document = changed["document"].clone();
            let anew = deck(&json!({"design_preset":"trust","theme":theme}), &specs);
            for (page, spec) in specs.iter().enumerate() {
                let name = &spec["preset"];
                assert_eq!(part(&document, page)["stale"], false, "{name}");
                assert_eq!(differences(element(&document, page), element(&anew, page)), Vec::<String>::new(), "{name}");
                assert_eq!(part(&document, page)["look"], part(&anew, page)["look"], "{name}");
            }
        }
    }
}

/// The six kinds whose colors were worked out in different ways, and one without any.
fn kinds() -> Vec<Value> {
    let catalog = catalog();
    ["list-horizontal/kpi-cards", "matrix/heatmap", "matrix/raci", "tree/org-chart", "list-horizontal/icon-cards", "flow/swimlane", "cycle/balanced"].iter()
        .map(|id| placed(catalog.iter().find(|entry| entry["id"] == *id).unwrap())).collect()
}

#[test]
fn a_part_can_be_updated_after_a_change_of_the_design() {
    let specs = kinds();
    let made = deck(&json!({"design_preset":"trust"}), &specs);
    for opened in [false, true] {
        let before = if opened { reopen(&made) } else { made.clone() };
        let mut document = redesigned(&before, json!({"op":"apply_design_preset","preset_id":"dynamic"}))["document"].clone();
        for (page, spec) in specs.iter().enumerate() {
            let name = format!("{} opened {opened}", spec["preset"]);
            assert_eq!((&part(&document, page)["stale"], &part(&document, page)["look"]), (&json!(false), &part(&before, page)["look"]), "{name}");
            // Nothing is left of the pale blue areas of the first design, and the reds and greens of the new one were not there before.
            let (had, has) = (fixed(element(&before, page)), fixed(element(&document, page)));
            assert_eq!(had.len(), has.len(), "{name}");
            assert_eq!(had.is_empty(), page == 6, "{name}: {had:?}");
            assert!(has.iter().zip(&had).filter(|(now, was)| now != was).count() * 2 >= has.len().min(2), "{name}: {had:?} {has:?}");
            let mut spec = spec.clone();
            spec["title"] = json!("Another title");
            document = update(&document, page, &spec);
            let expected = request(json!({"op":"insert_part","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"anew","spec":spec}))["document"].clone();
            assert_eq!(fixed(element(&document, page)).len(), has.len(), "{name}");
            if part(&document, page)["look"].is_null() {
                let anew = expected["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "anew").unwrap();
                assert_eq!(fixed(element(&document, page)), fixed(anew), "{name}");
            }
        }
        let again = reopen(&document);
        for page in 0..specs.len() { assert_eq!(part(&again, page)["stale"], false, "{} saved, opened {opened}", specs[page]["preset"]); }
    }
}

#[test]
fn other_fonts_alone_leave_a_part_as_it_is() {
    let specs = kinds();
    let made = deck(&json!({"design_preset":"trust"}), &specs);
    let mut theme = theme("trust");
    theme["name"] = json!("Other fonts");
    theme["fonts"]["major"] = json!("Noto Sans JP");
    let document = redesigned(&made, json!({"op":"apply_theme","theme":theme}))["document"].clone();
    for page in 0..specs.len() {
        assert_eq!((element(&document, page), part(&document, page)), (element(&made, page), part(&made, page)), "{}", specs[page]["preset"]);
    }
}

#[test]
fn a_part_that_was_changed_by_hand_keeps_its_colors() {
    let specs = kinds();
    let made = deck(&json!({"design_preset":"trust"}), &specs[1..2]);
    let children = element(&made, 0)["children"].as_array().unwrap();
    let cell = children.iter().position(|child| child["type"] == "shape" && fixed(child).len() == 1).unwrap();
    let place = made["deck"]["slides"][1]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "part-0").unwrap();
    let hand = json!({"op":"replace","path":format!("/deck/slides/1/elements/{place}/children/{cell}/fill"),"value":"FFEE00"});
    let theme = painted("trust", &theme("dynamic")["colors"]);
    // First by an edit of its own, then together with the new theme.
    let edited_before = edited(&made, json!([hand]))["document"].clone();
    assert_eq!(part(&edited_before, 0)["stale"], true);
    let after = redesigned(&edited_before, json!({"op":"apply_theme","theme":theme}))["document"].clone();
    let recolored = request(json!({"op":"apply_theme","deck":made["deck"],"theme":theme}));
    let together = edited(&made, json!([{"op":"replace","path":"/deck","value":recolored}, hand]))["document"].clone();
    for document in [&after, &together] {
        assert_eq!(part(document, 0)["stale"], true);
        let now = fixed(element(document, 0));
        assert!(now.contains(&"FFEE00".to_owned()));
        assert_eq!(now.iter().filter(|color| *color != "FFEE00").collect::<Vec<_>>(), fixed(element(&edited_before, 0)).iter().filter(|color| *color != "FFEE00").collect::<Vec<_>>());
    }
    // A part that is only moved is still the one that was drawn.
    let mut moved = recolored.clone();
    moved["slides"][1]["elements"][place]["x"] = json!(80);
    let moved = with_deck(&made, &moved)["document"].clone();
    assert_eq!((&part(&moved, 0)["stale"], &element(&moved, 0)["x"]), (&json!(false), &json!(80.0)));
    assert_ne!(fixed(element(&moved, 0)), fixed(element(&made, 0)));
}

/// The date so many days after the first of April 2027.
fn day(mut offset: u32) -> String {
    let (mut year, mut month) = (2027, 4);
    loop {
        let days = match month { 4 | 6 | 9 | 11 => 30, 2 => if year % 4 == 0 { 29 } else { 28 }, _ => 31 };
        if offset < days { return format!("{year}-{month:02}-{:02}", offset + 1); }
        (offset, month) = (offset - days, month + 1);
        if month > 12 { (year, month) = (year + 1, 1); }
    }
}

/// The colors of a schedule fall together in one design and not in the next one. With an earlier version the bars of these three had colors of the first
/// design in the second one.
#[test]
fn a_part_follows_one_design_after_another() {
    let names = ["Collect requirements", "Choose a supplier", "Set up the pilot", "Run the pilot", "Train the teams", "Move the first site"];
    let states = ["done", "done", "active", "planned"];
    for (count, long, placed) in [(4, 7, true), (6, 14, false), (6, 60, true)] {
        let tasks: Vec<Value> = names[..count].iter().enumerate().map(|(at, name)| {
            let start = at as u32 * long;
            json!({"label":name,"start":day(start),"end":day(start + (f64::from(long) * 1.6).round() as u32),"status":states[at.min(3)]})
        }).collect();
        let mut spec = json!({"version":1,"preset":"gantt-chart/schedule","title":"Plan of the move","data":{"kind":"schedule","tasks":tasks,"milestones":[{"label":"Decision","date":day(long * 3)}],"today":day(long * 2 + 3)}});
        if placed { spec["layout"] = json!({"x":60,"y":150,"width":760,"height":480,"show_title":false}); }
        // The deck has no design at first.
        let document = request(json!({"op":"create_presentation","id":"plan","title":"Plan","setup":{}}));
        let document = request(json!({"op":"insert_part","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"plan","spec":spec}))["document"].clone();
        let colors = |document: &Value| -> Vec<String> { fixed(document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "plan").unwrap()) };
        let first = redesigned(&document, json!({"op":"apply_design_preset","preset_id":"trust"}))["document"].clone();
        let second = redesigned(&first, json!({"op":"apply_design_preset","preset_id":"dynamic"}))["document"].clone();
        let had = colors(&first);
        assert!(!had.is_empty() && had != colors(&document), "{count} {long}");
        let kept: Vec<String> = colors(&second).into_iter().filter(|color| had.contains(color)).collect();
        assert_eq!(kept, Vec::<String>::new(), "{count} tasks of {long} days");
    }
}

/// The ink of a header is a part of the look of a table, and no hand changed it when a theme did.
#[test]
fn the_header_of_a_table_in_a_part_follows_a_pale_accent_and_comes_back() {
    let catalog = catalog();
    let specs: Vec<Value> = ["matrix/labeled", "contrast/labeled"].iter().map(|id| placed(catalog.iter().find(|entry| entry["id"] == *id).unwrap())).collect();
    let own = theme("trust");
    let mut colors = own["colors"].clone();
    colors["accent1"] = json!("FFD54F");
    let pale = painted("trust", &colors);
    fn header(element: &Value, found: &mut Vec<Value>) {
        for child in element["children"].as_array().into_iter().flatten() { header(child, found); }
        for cell in element["format"]["cells"].as_array().into_iter().flatten().filter(|cell| cell["row"] == 0) { found.push(cell["style"]["text_style"]["color"].clone()); }
    }
    let made = deck(&json!({"design_preset":"trust"}), &specs);
    for saved in [false, true] {
        let mut document = if saved { reopen(&made) } else { made.clone() };
        for (theme, ink) in [(&pale, json!("@dk1")), (&own, Value::Null), (&pale, json!("@dk1"))] {
            document = redesigned(&document, json!({"op":"apply_theme","theme":theme}))["document"].clone();
            if saved { document = reopen(&document); }
            for (page, spec) in specs.iter().enumerate() {
                let mut found = Vec::new();
                header(element(&document, page), &mut found);
                assert!(found.len() >= 2 && found.iter().all(|color| *color == ink), "{} saved {saved}: {found:?}", spec["preset"]);
                assert_eq!(part(&document, page)["stale"], false, "{} saved {saved}", spec["preset"]);
            }
        }
        for (page, spec) in specs.iter().enumerate() {
            let mut spec = spec.clone();
            spec["title"] = json!("Another title");
            document = update(&document, page, &spec);
            let mut found = Vec::new();
            header(element(&document, page), &mut found);
            assert!(found.iter().all(|color| color == "@dk1"), "{} saved {saved}: {found:?}", spec["preset"]);
        }
    }
}

/// The theme of the design trust in one typeface.
fn typeface(name: &str) -> Value {
    let mut theme = theme("trust");
    theme["name"] = json!(name);
    for slot in ["major", "minor"] { theme["fonts"][slot] = json!(name); }
    theme
}

/// The pages of `deck` with a text that has no room, and how the message about it names that text.
fn crowded(deck: &Value) -> BTreeMap<usize, String> {
    let measured = request(json!({"op":"measure_layout","deck":deck}));
    measured["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "TEXT_OVERFLOW").map(|issue| {
        let (slide, text) = issue["message"].as_str().unwrap().split_once(" needs ").unwrap().0.split_once(" / ").unwrap();
        (deck["slides"].as_array().unwrap().iter().position(|entry| entry["id"] == slide).unwrap(), text.to_owned())
    }).collect()
}

#[test]
fn a_part_with_a_text_that_has_no_room_in_another_typeface_is_drawn_again() {
    let catalog = catalog();
    let names = ["puzzle/balanced", "triangle/focus", "flow/milestones", "list-horizontal/icon-columns", "list-horizontal/icon-cards", "cycle/balanced", "matrix/labeled", "tree/fishbone"];
    let specs: Vec<Value> = names.iter().map(|id| placed(catalog.iter().find(|entry| entry["id"] == *id).unwrap())).collect();
    let made = deck(&json!({"design_preset":"trust","theme":typeface("Arial")}), &specs);
    let anew = deck(&json!({"design_preset":"trust","theme":typeface("Courier New")}), &specs);
    assert_eq!((crowded(&made["deck"]), crowded(&anew["deck"])), (BTreeMap::new(), BTreeMap::new()));
    for opened in [false, true] {
        let before = if opened { reopen(&made) } else { made.clone() };
        let answered = request(json!({"op":"apply_theme","deck":before["deck"],"theme":typeface("Courier New")}));
        // Page 0 of the deck is its first slide.
        let without_room: Vec<usize> = crowded(&answered).into_keys().map(|page| page - 1).collect();
        assert!(without_room.len() > 2 && without_room.len() < specs.len(), "{without_room:?}");
        let changed = with_deck(&before, &answered);
        let document = changed["document"].clone();
        assert_eq!(crowded(&document["deck"]), BTreeMap::new(), "opened {opened}");
        for page in 0..specs.len() {
            let name = format!("{} opened {opened}", names[page]);
            assert_eq!(part(&document, page)["stale"], false, "{name}");
            for side in ["x", "y", "width", "height"] { assert_eq!(element(&document, page)[side], element(&before, page)[side], "{name}"); }
            if !without_room.contains(&page) { assert_eq!(element(&document, page), element(&before, page), "{name}"); }
            else if !opened { assert_eq!(differences(element(&document, page), element(&anew, page)), Vec::<String>::new(), "{name}"); }
            let again = update(&document, page, &part(&document, page)["spec"].clone());
            assert_eq!(element(&again, page), element(&document, page), "{name}");
        }
        let undone = request(json!({"op":"undo_transaction","document":document,"expected_revision":document["revision"],"receipt":changed["receipt"]}))["document"].clone();
        assert_eq!((&undone["deck"], &undone["parts"]), (&before["deck"], &before["parts"]), "opened {opened}");
        assert_eq!(crowded(&reopen(&document)["deck"]), BTreeMap::new(), "opened {opened}");

        // A document of an earlier version can have a part without room. An update with the same definition draws it again.
        if opened { continue; }
        let crowded_before = request(json!({"op":"new_document","id":"earlier","deck":answered,"parts":before["parts"]}));
        let page = without_room[0];
        let updated = update(&crowded_before, page, &part(&crowded_before, page)["spec"].clone());
        assert_eq!(differences(element(&updated, page), element(&anew, page)), Vec::<String>::new());
        assert_eq!(crowded(&updated["deck"]).into_keys().map(|page| page - 1).collect::<Vec<_>>(), without_room[1..]);
    }
}

#[test]
fn a_change_of_the_design_names_the_groups_that_have_no_room_and_are_not_drawn_again() {
    let catalog = catalog();
    // The first four have words that need more room in any typeface that is wider than Times New Roman.
    let specs: Vec<Value> = ["scatter/focus", "list-horizontal/labeled", "list-horizontal/icon-cards", "flow/milestones", "cycle/balanced", "cycle/balanced"].iter()
        .map(|id| placed(catalog.iter().find(|entry| entry["id"] == *id).unwrap())).collect();
    let mut made = deck(&json!({"design_preset":"trust","theme":typeface("Times New Roman")}), &specs);
    let label = |id: &str, width: f64, height: f64| json!({"type":"text","id":id,"x":0,"y":0,"width":width,"height":height,"text":"Responsibilities of every department","font_size":24,"color":"@dk1","bold":false,
        "format":{"font_family":"@minor","padding":{"left":0,"right":0,"top":0,"bottom":0}}});
    let group = |id: &str, y: f64, width: f64, height: f64| json!({"type":"group","id":id,"x":72,"y":y,"width":width,"height":height,"view_width":width,"view_height":height,"children":[label(&format!("{id}-words"), width, height)]});
    let mut probe = made["deck"].clone();
    probe["slides"].as_array_mut().unwrap().truncate(1);
    probe["slides"][0]["elements"] = json!([label("words", 1000.0, 60.0)]);
    let width = request(json!({"op":"measure_layout","deck":probe}))["measurements"][0]["measured_width"].as_f64().unwrap().ceil() + 1.0;
    // The first slide has two groups, one with just enough room for its words and one with more. Somebody adds words with just enough room to the last part.
    let hand = made["deck"]["slides"][6]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "part-5").unwrap();
    made = edited(&made, json!([{"op":"add","path":"/deck/slides/0/elements/-","value":group("tight", 200.0, width, 30.0)}, {"op":"add","path":"/deck/slides/0/elements/-","value":group("wide", 300.0, 1000.0, 80.0)},
        {"op":"add","path":format!("/deck/slides/6/elements/{hand}/children/-"),"value":label("added", width, 30.0)}]))["document"].clone();
    assert_eq!((crowded(&made["deck"]), &part(&made, 5)["stale"]), (BTreeMap::new(), &json!(true)));

    let answer = |parts: &Value| {
        let answer = request(json!({"op":"apply_design_preset","deck":made["deck"],"preset_id":"public","include_warnings":true,"parts":parts}));
        let told: Vec<(usize, String)> = answer["warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "PRESET_TEXT_OVERFLOW")
            .map(|warning| (warning["page_index"].as_u64().unwrap() as usize, warning["element_id"].as_str().unwrap().to_owned())).collect();
        (answer["deck"].clone(), told)
    };
    let (deck, told) = answer(&made["parts"]);
    assert_eq!(told, [(0, "tight".to_owned()), (6, "part-5".to_owned())], "the other parts are drawn again");
    let without_room: Vec<usize> = crowded(&deck).into_keys().collect();
    assert!(without_room.len() > 3 && without_room[0] == 0 && without_room.ends_with(&[6]), "{without_room:?}");
    let document = with_deck(&made, &deck)["document"].clone();
    assert_eq!(crowded(&document["deck"]).into_keys().collect::<Vec<_>>(), [0, 6]);
    // Without the parts nobody can know which of the groups will be drawn again.
    assert_eq!(answer(&json!([])).1.into_iter().map(|(page, _)| page).collect::<Vec<_>>(), without_room);
}
