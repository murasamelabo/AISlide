//! The boxes of managed parts look like the cards of the deck's design, and a part keeps the look that it was made with.
use aislide_core::execute_request;
use serde_json::{json, Value};

const LOOKS: [&str; 4] = ["tint", "outline", "open", "header"];

fn request(value: Value) -> Value { execute_request(value).unwrap_or_else(|error| panic!("{error}")) }

fn catalog() -> Vec<Value> { request(json!({"op":"part_catalog"}))["presets"].as_array().unwrap().clone() }

fn drawn(spec: &Value, surface: &str) -> Value {
    let radius = if surface == "tint" { 10 } else { 0 };
    request(json!({"op":"create_part","id":"part","spec":spec,"look":{"surface":surface,"radius":radius}}))
}

fn number(element: &Value, field: &str) -> f64 { element[field].as_f64().unwrap_or_else(|| panic!("{field} in {element}")) }

/// Everything in a group, without its groups.
fn pieces(element: &Value) -> Vec<&Value> {
    element["children"].as_array().map_or_else(|| vec![element], |children| children.iter().flat_map(pieces).collect())
}

/// Lines drawn as areas: longer than 40 px and thinner than 10.
fn lines(element: &Value) -> Vec<&Value> {
    pieces(element).into_iter().filter(|piece| (piece["type"] == "rect" || piece["type"] == "shape") && number(piece, "width").min(number(piece, "height")) < 10.0 && number(piece, "width").max(number(piece, "height")) > 40.0).collect()
}

/// The native table of a part.
fn table(part: &Value) -> &Value { pieces(part).into_iter().find(|piece| piece["type"] == "table").unwrap_or_else(|| panic!("a table in {part}")) }

fn presentation(preset: &str) -> Value { request(json!({"op":"create_presentation","id":"looks","title":"Looks","setup":{"design_preset":preset}})) }

fn insert(document: &Value, id: &str, spec: &Value) -> Value {
    request(json!({"op":"insert_part","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":id,"spec":spec}))["document"].clone()
}

fn update(document: &Value, id: &str, spec: &Value) -> Value {
    request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":id,"spec":spec}))["document"].clone()
}

fn reopen(document: &Value) -> Value {
    let saved = request(json!({"op":"export_presentation","document":document}));
    request(json!({"op":"open_presentation","id":"reopened","base64":saved["base64"]}))["document"].clone()
}

fn part<'a>(document: &'a Value, id: &str) -> &'a Value { document["parts"].as_array().unwrap().iter().find(|part| part["element_id"] == id).unwrap() }

fn element<'a>(document: &'a Value, id: &str) -> &'a Value { document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap() }

/// The definition of a part whose entries have no explanations.
fn unexplained(spec: &Value) -> Value {
    let mut spec = spec.clone();
    for item in spec["data"].get_mut("items").and_then(Value::as_array_mut).into_iter().flatten() { item.as_object_mut().map(|item| item.remove("detail")); }
    spec
}

fn frame(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|field| number(element, field)) }

fn steps(y: f64) -> Value {
    let items: Vec<Value> = ["Collect", "Compare", "Decide"].iter().map(|label| json!({"label":label,"detail":format!("{label} the synthetic facts")})).collect();
    json!({"version":1,"preset":"list-horizontal/labeled","title":"Steps","data":{"kind":"items","items":items},"layout":{"x":72,"y":y,"width":1136,"height":180,"show_title":false}})
}

#[test]
fn the_catalog_names_the_presets_that_follow_the_look() {
    let mut named = [0; 3];
    for entry in catalog() {
        let (id, spec) = (entry["id"].as_str().unwrap(), &entry["example"]);
        let earlier = drawn(spec, "edge_line");
        assert_eq!(request(json!({"op":"create_part","id":"part","spec":spec})), drawn(spec, "tint"), "{id}: the look of a deck without a design");
        let marks = ["boxes", "signals", "centered"].map(|mark| entry[mark] == true);
        // Some have another place for their words only where they have no explanations.
        let short = unexplained(spec);
        let earlier_short = drawn(&short, "edge_line");
        for look in LOOKS { assert_eq!(drawn(spec, look) != earlier || drawn(&short, look) != earlier_short, marks.contains(&true), "{id} {look}"); }
        assert!(marks != [false, false, true] || LOOKS.iter().all(|look| drawn(spec, look) == drawn(spec, "tint")), "{id}: words stand in the same places in every design");
        for (named, mark) in named.iter_mut().zip(marks) { *named += usize::from(mark); }
    }
    assert_eq!(named, [29, 6, 37]);
}

#[test]
fn no_box_has_a_strong_line_at_one_of_its_edges() {
    let mut earlier = 0;
    for entry in catalog().iter().filter(|entry| entry["boxes"] == true) {
        for look in LOOKS {
            for line in lines(&drawn(&entry["example"], look)) {
                assert!(number(line, "width").min(number(line, "height")) <= 1.0 && line["visual"]["opacity"].as_f64().is_some_and(|opacity| opacity < 0.5), "{} {look}: only thin quiet lines between neighbors: {line}", entry["id"]);
            }
        }
        earlier += usize::from(!lines(&drawn(&entry["example"], "edge_line")).is_empty());
    }
    assert!(earlier >= 20, "the check sees the lines of earlier versions: {earlier}");
}

/// Strong lines along the left or the upper edge of a painted box, drawn as areas or as connectors, in `element` and its groups. Up to 2 px it is
/// an axis or the rule of a table.
fn edged(element: &Value) -> Vec<String> {
    let Some(children) = element["children"].as_array() else { return Vec::new() };
    let mut found: Vec<String> = children.iter().flat_map(edged).collect();
    let close = |one: f64, other: f64| (one - other).abs() <= 5.0;
    for line in children {
        let [x, y, width, height] = frame(line);
        let weight = if line["type"] == "connector" { number(line, "stroke_width") } else if line["type"] == "rect" || line["type"] == "shape" { width.min(height) } else { continue };
        if weight <= 2.0 || width.min(height) >= 10.0 || width.max(height) < 30.0 { continue; }
        for area in children.iter().filter(|area| area["fill"].as_str().is_some_and(|fill| !["none", "@lt1"].contains(&fill)) && number(area, "width").min(number(area, "height")) >= 24.0) {
            let [left, top, wide, high] = frame(area);
            let along = if height > width { close(x + width / 2.0, left) && (y + height).min(top + high) - y.max(top) > 0.7 * high } else { close(y + height / 2.0, top) && (x + width).min(left + wide) - x.max(left) > 0.7 * wide };
            if along { found.push(format!("{} along {}", line["id"], area["id"])); }
        }
    }
    found
}

/// The figures without boxes of the design (`boxes` in the catalog) paint areas too, such as the one behind an emphasized event.
#[test]
fn no_part_paints_an_area_with_one_strong_edge() {
    for entry in catalog() { assert_eq!(edged(&drawn(&entry["example"], "tint")), Vec::<String>::new(), "{}", entry["id"]); }
}

/// A word that is alone in a box stands at the middle of its height, and no box is empty.
#[test]
fn words_stand_in_the_middle_of_their_boxes() {
    let (mut alone, mut earlier) = (0, 0);
    for entry in catalog().iter().filter(|entry| entry["centered"] == true) {
        let id = entry["id"].as_str().unwrap();
        for (spec, surface) in [(entry["example"].clone(), "tint"), (unexplained(&entry["example"]), "tint"), (entry["example"].clone(), "edge_line")] {
            let part = drawn(&spec, surface);
            let pieces = pieces(&part);
            let texts: Vec<&&Value> = pieces.iter().filter(|piece| piece["type"] == "text" && piece["text"] != "").collect();
            let boxes: Vec<&&Value> = pieces.iter().filter(|piece| ["rect", "shape", "polygon"].contains(&piece["type"].as_str().unwrap()) && number(piece, "width") > 30.0 && number(piece, "height") > 24.0).collect();
            let holds = |outer: &Value, inner: &Value| {
                let ([x, y, w, h], [left, top, width, height]) = (frame(outer), frame(inner));
                left >= x - 1.0 && top >= y - 1.0 && left + width <= x + w + 1.0 && top + height <= y + h + 1.0
            };
            for holder in &boxes {
                let inside: Vec<&&&Value> = texts.iter().filter(|text| holds(holder, text)).collect();
                // The three areas of a triangle are no boxes, and neither are the two parts of a bar, of which one shows the percentage of both.
                let area = holder["points"].as_array().is_some_and(|points| points.len() == 3) || entry["category"] == "gantt-chart";
                if surface == "tint" && holder["fill"] != "@lt1" && holder["fill"] != "none" && !area { assert!(!inside.is_empty(), "{id}: an empty box: {holder}"); }
                // An explanation begins at the top of its box, and so do the names of steps beside each other. The number of a step stands at its top.
                let [text] = inside[..] else { continue };
                if ["flow", "step"].contains(&entry["category"].as_str().unwrap()) || boxes.iter().any(|other| number(other, "width") < number(holder, "width") && holds(other, text)) { continue; }
                let ([_, y, _, h], [_, top, _, height]) = (frame(holder), frame(text));
                // A number and the name of a line take one line of a frame that is hardly higher. A sheet is slanted, and its words stand near its left end.
                let middle = if text["format"]["vertical"] == "middle" { top + height / 2.0 } else { top + number(text, "font_size") * 0.6 };
                let lies = (middle - y - h / 2.0).abs() <= 5.5;
                if surface == "tint" { alone += 1; assert!(lies, "{id}: {text} in {holder}"); } else { earlier += usize::from(!lies); }
            }
        }
    }
    assert!(alone >= 60 && earlier >= 30, "{alone} words alone in a box, {earlier} of them stood higher in earlier versions");
}

/// Lines of Japanese text, whose characters are all as wide as the text is high, so that the test does not depend on installed fonts.
fn lines_of(text: &Value) -> Vec<String> {
    let padding = &text["format"]["padding"];
    let room = number(text, "width") - padding["left"].as_f64().unwrap_or(0.0) - padding["right"].as_f64().unwrap_or(0.0);
    let most = (room / number(text, "font_size") + 1e-6).floor() as usize;
    text["text"].as_str().unwrap().chars().collect::<Vec<_>>().chunks(most).map(|line| line.iter().collect()).collect()
}

/// The lines in a new diagram end where a reader pauses, wherever the part stands. The text engine alone leaves half a word on the last line.
#[test]
fn lines_in_a_diagram_end_at_a_pause() {
    let names = ["現状の把握", "方針の決定", "試験運用", "全社への展開"];
    let mut divided = 0;
    for (preset, count, layout) in [("flow/balanced", 4, None), ("flow/labeled", 4, Some([72.0, 200.0, 1136.0, 400.0])), ("puzzle/balanced", 4, None), ("radiation/balanced", 4, None), ("venn/labeled", 2, None), ("triangle/balanced", 3, Some([72.0, 200.0, 1136.0, 440.0]))] {
        // A line in the triangle has room for eight characters.
        let details = if count == 3 { ["利用状況と課題を数字でそろえる", "対象と基準を合意する", "部署ごとに手順を確かめる", ""] } else { ["利用状況と課題を数字でそろえる", "対象と判断の基準を合意する", "二つの部署で手順を確かめる", "研修と窓口を用意して広げる"] };
        let items: Vec<Value> = (0..count).map(|at| json!({"label":names[at],"detail":details[at]})).collect();
        let mut spec = json!({"version":1,"preset":preset,"title":"進め方","data":{"kind":"items","items":items,"center":"成果の共有"}});
        if let Some([x, y, width, height]) = layout { spec["layout"] = json!({"x":x,"y":y,"width":width,"height":height,"show_title":false}); }
        let document = insert(&presentation("trust"), "plan", &spec);
        let part = element(&document, "plan");
        for text in pieces(part).into_iter().filter(|piece| piece["type"] == "text" && details[..count].iter().any(|detail| piece["text"] == *detail)) {
            let lines = lines_of(text);
            divided += usize::from(lines.len() > 1);
            for line in &lines[..lines.len() - 1] { assert!(line.ends_with(['を', 'で', 'と', 'の', 'て']), "{preset}: {lines:?}"); }
        }
        // Drawn on its own it is the same. In a place that its author gave it the text may be larger.
        if layout.is_some() { continue; }
        let alone = request(json!({"op":"create_part","id":"plan","spec":spec,"theme":document["deck"]["design"]["masters"][0]["theme"],"look":self::part(&document, "plan")["look"]}));
        let paddings = |part: &Value| -> Vec<Value> { pieces(part).into_iter().filter(|piece| piece["type"] == "text").map(|piece| piece["format"]["padding"].clone()).collect() };
        assert_eq!(paddings(&alone), paddings(part), "{preset}");
    }
    assert!(divided >= 10, "{divided} texts on two lines");
}

/// The file was saved by the version before words stood at the middle of their boxes.
#[test]
fn words_of_an_earlier_part_stay_where_they_were() {
    let saved: Value = serde_json::from_str(include_str!("fixtures/parts-with-high-words.json")).unwrap();
    let opened = request(json!({"op":"open_presentation","id":"earlier","base64":saved["parts"]}))["document"].clone();
    // Everything but the words that are changed. A file has whole units of 1/9525 px, and lines that are not thinner than a hundredth.
    let places = |document: &Value, id: &str| -> Vec<(Value, [f64; 4])> { pieces(element(document, id)).into_iter().map(|piece| (json!([piece["type"], piece["format"]["vertical"], piece["fill"]]), frame(piece))).collect() };
    let alike = |one: &[(Value, [f64; 4])], other: &[(Value, [f64; 4])]| one.len() == other.len() && one.iter().zip(other).all(|(one, other)| one.0 == other.0 && one.1.iter().zip(other.1).all(|(one, other)| (one - other).abs() < 0.02));
    for (id, field) in [("tree", "/data/nodes/1/label"), ("steps", "/data/items/1/label"), ("choice", "/data/cells/0/0"), ("hub", "/data/items/1/label")] {
        assert_eq!((part(&opened, id)["stale"] == false, part(&opened, id)["look"].is_null()), (true, true), "{id}");
        let mut spec = part(&opened, id)["spec"].clone();
        *spec.pointer_mut(field).unwrap() = json!("Try");
        let updated = update(&opened, id, &spec);
        assert!(part(&updated, id)["look"].is_null() && part(&updated, id)["stale"] == false, "{id}");
        assert!(alike(&places(&updated, id), &places(&opened, id)), "{id}: an update changes what the definition changes: {:?} {:?}", places(&updated, id), places(&opened, id));
        assert_eq!(part(&reopen(&updated), id)["stale"], false, "{id}");
        // The same definition in a new part.
        let new = insert(&updated, "new", &spec);
        assert!(part(&new, "new")["look"].is_object() && !alike(&places(&new, "new"), &places(&updated, id)), "{id}");
    }
}

/// The file was saved by the version before the boxes had looks.
#[test]
fn a_part_of_an_earlier_version_keeps_its_look_beside_a_new_one() {
    let saved: Value = serde_json::from_str(include_str!("fixtures/parts-with-edge-lines.json")).unwrap();
    let opened = request(json!({"op":"open_presentation","id":"earlier","base64":saved["parts"]}))["document"].clone();
    let fills = |part: &Value| -> Vec<Value> { pieces(part).into_iter().map(|piece| piece["fill"].clone()).collect() };
    for (id, strips) in [("cards", 3), ("figures", 2), ("table", 0), ("heat", 0), ("panels", 2)] {
        assert_eq!((part(&opened, id)["stale"] == false, part(&opened, id)["look"].is_null()), (true, true), "{id}");
        assert_eq!(lines(element(&opened, id)).len(), strips, "{id}");
        let mut spec = part(&opened, id)["spec"].clone();
        let (field, value) = match id { "cards" => ("/data/items/0/detail", json!("Collect more facts")), "figures" => ("/data/cards/0/value", json!("14")), "heat" => ("/data/rows/0/values/0", json!(93)), "panels" => ("/data/panels/0/items/0/text", json!("Joined by hand every week")), _ => ("/data/cells/0/0", json!("125")) };
        *spec.pointer_mut(field).unwrap() = value;
        let updated = update(&opened, id, &spec);
        assert!(part(&updated, id)["look"].is_null() && part(&updated, id)["stale"] == false, "{id}");
        assert_eq!(lines(element(&updated, id)).len(), strips, "{id}: an update changes what the definition changes");
        assert_eq!(lines(element(&reopen(&updated), id)).len(), strips, "{id}");
        if id == "table" { assert!(table(element(&updated, id))["format"].get("column_widths").is_none_or(Value::is_null), "the columns of an earlier table stay as wide as each other"); }
        if id == "panels" { for fill in ["F3F5FA", "AEBBE9", "EDF7F4", "087F73"] { assert!(fills(element(&updated, id)).contains(&json!(fill)), "the panels keep the colors that they had"); } }
        if id == "heat" {
            assert_eq!(fills(element(&updated, id)), fills(element(&opened, id)), "good and bad values keep the colors that they had");
            let anew = insert(&opened, "anew", &spec);
            assert_eq!(part(&anew, "anew")["look"], json!({"surface":"tint","radius":6.0}));
            assert_ne!(fills(element(&anew, "anew")), fills(element(&updated, id)));
        }
    }
    let added = insert(&opened, "added", &steps(520.0));
    assert_eq!(part(&added, "added")["look"], json!({"surface":"tint","radius":6.0}));
    assert!(lines(element(&added, "added")).is_empty());
    assert_eq!(element(&added, "cards"), element(&opened, "cards"));
}

#[test]
fn a_part_takes_the_look_of_its_deck_and_keeps_it() {
    for (preset, look) in [("public", json!({"surface":"tint","radius":10.0})), ("trust", json!({"surface":"tint","radius":6.0})), ("pop", json!({"surface":"tint","radius":24.0})), ("stylish", json!({"surface":"outline","radius":2.0})),
        ("minimal", json!({"surface":"open","radius":0.0})), ("luxury", json!({"surface":"open","radius":0.0})), ("dynamic", json!({"surface":"header","radius":0.0}))] {
        let document = insert(&presentation(preset), "steps", &steps(220.0));
        assert_eq!(part(&document, "steps")["look"], look, "{preset}");
        let opened = reopen(&document);
        assert_eq!((&part(&opened, "steps")["look"], part(&opened, "steps")["stale"] == false), (&look, true), "{preset}: a file keeps the look");
        // The deck gets another design. The part has the colors of that, and the boxes that it was made with.
        let next = if preset == "dynamic" { "trust" } else { "dynamic" };
        let deck = request(json!({"op":"apply_design_preset","deck":opened["deck"],"origin":opened["origin"],"parts":opened["parts"],"preset_id":next}));
        let changed = request(json!({"op":"transaction","document":opened,"transaction":{"expected_revision":opened["revision"],"expected_hash":opened["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))["document"].clone();
        let mut spec = steps(220.0);
        spec["data"]["items"][0]["label"] = json!("Gather");
        let updated = update(&changed, "steps", &spec);
        assert_eq!(part(&updated, "steps")["look"], look, "{preset} in {next}");
        // A part that is added now looks like the cards of the new design.
        assert_ne!(part(&insert(&updated, "more", &steps(440.0)), "more")["look"], look, "{next}");
    }
}

/// The labeled matrix is a table like those of content slides, in every design.
#[test]
fn a_matrix_is_a_table_like_any_other() {
    let spec = json!({"version":1,"preset":"matrix/labeled","title":"Comparison","data":{"kind":"matrix","rows":["Cost","Time to the first result"],"columns":["Now","Next year"],"cells":[["1,200","860"],["14","9"]],"corner_label":"Criterion"},
        "layout":{"x":72,"y":220,"width":1136,"height":440,"show_title":false}});
    for preset in ["public", "stylish", "dynamic", "luxury"] {
        let document = insert(&presentation(preset), "comparison", &spec);
        let table = table(element(&document, "comparison"));
        let tracks = |field: &str| -> Vec<f64> { table["format"][field]["values"].as_array().unwrap().iter().map(|value| value.as_f64().unwrap()).collect() };
        let (widths, heights) = (tracks("column_widths"), tracks("row_heights"));
        assert!(widths[0] > widths[1] && (widths.iter().sum::<f64>() - number(table, "width")).abs() < 0.01, "{preset}: {widths:?}");
        // Rows are as high as each other, and no higher than their words can fill.
        assert!((heights[1] - heights[2]).abs() < 0.01 && heights[1] <= 100.0 && (heights.iter().sum::<f64>() - number(table, "height")).abs() < 0.01, "{preset}: {heights:?}");
        for cell in table["format"]["cells"].as_array().unwrap() {
            let (row, column, style) = (cell["row"].as_u64().unwrap(), cell["column"].as_u64().unwrap(), &cell["style"]);
            assert_eq!((style["vertical"] == "middle", style["text_style"]["bold"] == true, style["text_format"]["alignment"] == "right"), (true, row == 0 || column == 0, column > 0), "{preset} {row}, {column}");
        }
        // It says which cells are headings.
        let headers = document["deck"]["slides"][0]["review"]["table_headers"].as_object().unwrap();
        assert_eq!(headers.get(table["id"].as_str().unwrap()), Some(&json!("both")), "{preset}");
    }
}

#[test]
fn a_look_is_read_with_care() {
    let spec = steps(220.0);
    for look in [json!({"surface":"striped"}), json!({"surface":"tint","radius":-1}), json!({"surface":"tint","radius":65}), json!({"surface":"tint","shadow":true}), json!({"radius":4})] {
        assert!(execute_request(json!({"op":"create_part","id":"part","spec":spec,"look":look})).is_err(), "{look}");
    }
    assert_eq!(request(json!({"op":"create_part","id":"part","spec":spec,"look":{"surface":"open"}})), drawn(&spec, "open"));
}

/// Earlier versions drew these parts for one size and scaled them, so that they fitted any frame.
#[test]
fn a_small_frame_takes_every_part_that_it_took_before() {
    let mut taken = 0;
    for entry in catalog().iter().filter(|entry| entry["boxes"] == true) {
        for [width, height] in [[1200.0, 190.0], [400.0, 430.0], [420.0, 240.0], [320.0, 430.0]] {
            let mut spec = entry["example"].clone();
            spec["layout"] = json!({"x":40,"y":40,"width":width,"height":height,"show_title":false});
            let made = |surface: &str| execute_request(json!({"op":"create_part","id":"part","spec":spec,"look":{"surface":surface,"radius":0}}));
            if made("edge_line").is_err() { continue; }
            for look in LOOKS {
                let part = made(look).unwrap_or_else(|error| panic!("{} {look} in {width} x {height}: {error}", entry["id"]));
                // It is drawn for this frame: nothing gets wider or flatter.
                assert!((number(&part, "width") / number(&part, "view_width") - number(&part, "height") / number(&part, "view_height")).abs() < 1e-6, "{} {look} in {width} x {height}", entry["id"]);
                for piece in pieces(&part) {
                    let [x, y, w, h] = ["x", "y", "width", "height"].map(|field| number(piece, field));
                    assert!(x >= -0.5 && y >= -0.5 && x + w <= number(&part, "view_width") + 0.5 && y + h <= number(&part, "view_height") + 0.5, "{} {look} in {width} x {height}: {piece}", entry["id"]);
                }
            }
            taken += 1;
        }
    }
    assert!(taken >= 90, "{taken}");
}

/// A cycle has two to six steps, and its numbers stand at other places in each. None leads out of the part, whatever design and frame it has.
#[test]
fn a_cycle_takes_every_number_of_steps() {
    let items: Vec<Value> = ["計画", "実行", "確認", "改善", "共有", "定着"].iter().map(|label| json!({"label":label,"detail":""})).collect();
    let spec = |preset: &str, steps: usize, [width, height]: [f64; 2]| json!({"version":1,"preset":preset,"title":"","subtitle":"","data":{"kind":"items","items":items[..steps]},"layout":{"x":40,"y":40,"width":width,"height":height,"show_title":false}});
    let mut smallest = f64::INFINITY;
    for (preset, steps, size) in ["cycle/balanced", "cycle/focus", "cycle/labeled"].iter().flat_map(|preset| (2..=6).flat_map(move |steps| [[1136.0, 448.0], [544.0, 448.0], [700.0, 300.0], [360.0, 448.0]].map(|size| (preset, steps, size)))) {
        for look in LOOKS {
            let part = execute_request(json!({"op":"create_part","id":"part","spec":spec(preset, steps, size),"look":{"surface":look,"radius":0}})).unwrap_or_else(|error| panic!("{preset} with {steps} steps, {look}, {size:?}: {error}"));
            let numbers: Vec<&Value> = pieces(&part).into_iter().filter(|piece| piece["text"].as_str().is_some_and(|text| text.parse::<usize>().is_ok())).collect();
            // The steps are numbered on the ring, and in some looks in their boxes as well.
            assert!(numbers.len() >= steps, "{preset} {look} {size:?}: {}", numbers.len());
            // A line of a font with high letters needs one and a half times its size.
            for number_of in numbers { assert!(number(number_of, "height") >= 1.5 * number(number_of, "font_size"), "{preset} with {steps} steps, {look}, {size:?}: {number_of}"); smallest = smallest.min(number(number_of, "height")); }
        }
    }
    assert!(smallest < 24.0, "some of the rings are small: {smallest}");
    // The pattern that is made for a cycle.
    for design in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
        let document = presentation(design);
        for steps in [2, 3, 5, 6] {
            let mut part = spec("cycle/balanced", steps, [1.0, 1.0]);
            part.as_object_mut().unwrap().remove("layout");
            let slide = json!({"title":"改善の回し方","pattern":{"id":"sequence/cycle"},"slots":{"cycle":{"kind":"part","show_title":false,"spec":part},"explanation":{"kind":"text","paragraphs":[{"runs":[{"text":"一年で回す。"}]}]}}});
            execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":slide}]})).unwrap_or_else(|error| panic!("{design} with {steps} steps: {error}"));
        }
    }
}

fn panels(rows: usize, more: [Value; 2]) -> Value {
    let statement = |side: &str, row: usize| json!({"text":format!("{side} statement {} says what happens to the synthetic records of a week", row + 1)});
    let panel = |side: &str, more: &Value| {
        let mut panel = json!({"label":format!("{side} way"),"items":(0..rows).map(|row| statement(side, row)).collect::<Vec<_>>()});
        for (field, value) in more.as_object().into_iter().flatten() { panel[field] = value.clone(); }
        panel
    };
    json!({"version":1,"preset":"contrast/panels","title":"","data":{"kind":"comparison_panels","panels":[panel("First", &more[0]), panel("Second", &more[1])]}})
}

fn shown<'a>(part: &'a Value, text: &str) -> &'a Value { pieces(part).into_iter().find(|piece| piece["text"].as_str().is_some_and(|shown| shown.starts_with(text))).unwrap_or_else(|| panic!("{text} in {part}")) }

/// Earlier versions drew the panels in one size and in colors of their own, and refused them where the body of a design was narrower.
#[test]
fn two_panels_fit_every_design_and_their_statements_are_pairs() {
    for preset in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
        let tokens = request(json!({"op":"design_tokens","deck":presentation(preset)["deck"]}));
        for (rows, transition) in [(1, false), (3, true), (5, false)] {
            let mut spec = panels(rows, [json!({}), json!({})]);
            spec["data"]["transition"] = json!(transition);
            let document = presentation(preset);
            let slide = json!({"title":"Two ways","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"part","spec":spec}}});
            let composed = request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":slide}]}))["document"].clone();
            let part = composed["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["type"] == "group").unwrap();
            let scale = number(part, "width") / number(part, "view_width");
            for row in 1..=rows {
                let pair = ["First", "Second"].map(|side| shown(part, &format!("{side} statement {row}")));
                assert_eq!(["y", "height", "font_size"].map(|field| number(pair[0], field)), ["y", "height", "font_size"].map(|field| number(pair[1], field)), "{preset} {rows}");
                let size = number(pair[0], "font_size") * scale;
                assert!(size >= 18.0 && size <= tokens["type_scale"]["body"].as_f64().unwrap() + 0.1, "{preset} {rows}: {size}");
            }
            assert_eq!(pieces(part).iter().filter(|piece| piece["preset"] == "chevron").count(), usize::from(transition), "{preset}");
            assert!(pieces(part).iter().all(|piece| ["fill", "stroke", "color"].iter().all(|field| piece[field].as_str().is_none_or(|color| !["F3F5FA", "AEBBE9", "CC3355", "EDF7F4", "087F73"].contains(&color)))), "{preset}: the colors of the design");
            let report = request(json!({"op":"preflight_presentation","document":composed}));
            assert!(report["findings"].as_array().unwrap().iter().all(|finding| finding["severity"] == "info" || finding["code"] == "FONT_FALLBACK"), "{preset} {rows}: {}", report["findings"]);
        }
    }
}

#[test]
fn panels_keep_the_colors_and_the_size_that_an_author_gives() {
    let first = json!({"fill":"FFF4E5","heading_fill":"8A4B00","heading_color":"FFF9F0","accent":"8A4B00","icon_fill":"FFE0B2","body_size":19});
    for look in LOOKS {
        let part = drawn(&panels(3, [first.clone(), json!({"body_size":19})]), look);
        let scale = number(&part, "width") / number(&part, "view_width");
        let fills: Vec<&Value> = pieces(&part).into_iter().map(|piece| &piece["fill"]).collect();
        for fill in ["FFF4E5", "8A4B00"] { assert!(fills.contains(&&json!(fill)), "{look}: {fill} in {fills:?}"); }
        assert_eq!(shown(&part, "First way")["color"], "FFF9F0", "{look}");
        for row in 1..=3 { assert!((number(shown(&part, &format!("First statement {row}")), "font_size") * scale - 19.0).abs() < 0.01, "{look}"); }
    }
    // A size that was asked for is never reduced: a text that does not fit at it is refused by its place.
    let mut spec = panels(5, [json!({"body_size":28}), json!({})]);
    spec["data"]["panels"][0]["items"][3]["text"] = json!("Repeated synthetic words. ".repeat(9));
    let refused = |spec: &Value| execute_request(json!({"op":"create_part","id":"part","spec":spec})).unwrap_err().to_string();
    assert!(refused(&spec).contains("panels[0].items[3].text"), "{}", refused(&spec));
    spec["data"]["panels"][0].as_object_mut().unwrap().remove("body_size");
    let part = request(json!({"op":"create_part","id":"part","spec":spec}));
    assert!(number(shown(&part, "Repeated"), "font_size") < 28.0);
}

#[test]
fn panels_stand_below_each_other_where_they_are_narrow() {
    for (width, height, beside) in [(1152, 448, true), (420, 560, false)] {
        for look in LOOKS {
            let mut spec = panels(2, [json!({}), json!({})]);
            spec["data"]["transition"] = json!(true);
            spec["layout"] = json!({"x":40,"y":40,"width":width,"height":height,"show_title":false});
            let part = drawn(&spec, look);
            let [first, second] = ["First way", "Second way"].map(|name| shown(&part, name));
            assert_eq!(number(first, "y") == number(second, "y"), beside, "{look} {width}");
            assert_eq!(number(first, "x") == number(second, "x"), !beside, "{look} {width}");
            let arrow = pieces(&part).into_iter().find(|piece| piece["preset"] == if beside { "chevron" } else { "downArrow" }).unwrap_or_else(|| panic!("{look} {width}: an arrow"));
            // It leads from the first to the second and touches neither.
            let [axis, extent] = if beside { ["x", "width"] } else { ["y", "height"] };
            let last = pieces(&part).into_iter().filter(|piece| piece["text"].as_str().is_some_and(|text| text.starts_with("First"))).map(|piece| number(piece, axis) + number(piece, extent)).fold(0.0, f64::max);
            assert!(number(arrow, axis) >= last - 0.5 && number(arrow, axis) + number(arrow, extent) <= number(second, axis) + 0.5, "{look} {width}");
        }
    }
}

/// The size of the name and of the explanation of the first entry on the finished slide.
fn sizes(part: &Value) -> [f64; 2] {
    let scale = number(part, "width") / number(part, "view_width");
    ["Collect", "Collect the synthetic facts"].map(|text| number(pieces(part).into_iter().find(|piece| piece["text"] == text).unwrap(), "font_size") * scale)
}

/// A name has two lines at most, but a sentence may take more. So one long sentence neither makes the words of a figure smaller nor takes its
/// columns away.
#[test]
fn a_long_sentence_takes_more_lines_and_keeps_its_size() {
    let words = "Every team keeps its own list and compares it with the others by hand once a month, which takes two days and leaves a few open questions. ".repeat(2);
    let said = |length: usize| json!(words[..length].trim());
    for length in [40, 80, 120] {
        let mut spec = steps(0.0);
        spec.as_object_mut().unwrap().remove("layout");
        spec["data"]["items"][0]["detail"] = said(length);
        let part = drawn(&spec, "tint");
        let details = ["Every team", "Compare the", "Decide the"].map(|text| shown(&part, text));
        assert_eq!(details.map(|detail| number(detail, "font_size")), [20.0; 3], "{length}");
        assert!(details.iter().all(|detail| detail["y"] == details[0]["y"]), "the three stay side by side with {length} characters");
    }
    for length in [80, 120, 240] {
        let mut spec = panels(1, [json!({}), json!({})]);
        spec["data"]["panels"][0]["items"][0]["text"] = said(length);
        assert_eq!(number(shown(&drawn(&spec, "tint"), "Every team"), "font_size"), 20.0, "{length}");
    }
}

#[test]
fn the_text_of_boxes_follows_the_slide_and_its_size() {
    // On a slide of its own the part takes the size of the text of the design, and beside smaller text it stays as small.
    let mut spec = steps(220.0);
    spec.as_object_mut().unwrap().remove("layout"); spec["title"] = json!("");
    let compose = |profile: Option<&str>| {
        let document = presentation("trust");
        let mut slide = json!({"title":"Three steps","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"part","spec":spec}}});
        if let Some(profile) = profile { slide["component_profile"] = json!(profile); }
        let composed = request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":slide}]}));
        sizes(composed["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["type"] == "group").unwrap())
    };
    let [name, detail] = compose(None);
    assert!(detail > 20.0 && detail <= 26.0 && name <= 26.0 * 1.35, "{name} {detail}");
    let [small_name, small] = compose(Some("technical_briefing"));
    assert!(small <= 18.0 && small_name <= 18.0 * 1.35 + 0.1 && small >= 14.0, "{small_name} {small}");
    // A part of a large page is as large as one of a usual page looks on the same screen.
    let framed = |scale: f64| {
        let mut spec = steps(0.0);
        spec["layout"] = json!({"x":0,"y":0,"width":1152.0 * scale,"height":448.0 * scale,"show_title":false});
        let part = request(json!({"op":"create_part","id":"part","spec":spec}));
        assert!((number(&part, "width") / number(&part, "view_width") - number(&part, "height") / number(&part, "view_height")).abs() < 1e-6, "nothing is distorted");
        sizes(&part)
    };
    let ([_, usual], [_, large]) = (framed(1.0), framed(3.0));
    assert!(large >= usual * 2.0, "{usual} {large}");
}

/// The percentage of a task stands in the larger one of the two parts of its bar, in the middle of its height. In a part of an earlier version it stands
/// where it stood.
#[test]
fn the_progress_of_a_task_stands_where_its_bar_has_room() {
    let shares = [1.0, 0.7, 0.35, 0.0];
    let tasks: Vec<Value> = shares.iter().enumerate().map(|(at, share)| json!({"label":format!("Task {at}"),"start":at,"end":at + 2,"progress":share})).collect();
    let spec = |label: &str| json!({"version":1,"preset":"gantt-chart/focus","title":label,"data":{"kind":"timeline","periods":["Jan","Feb","Mar","Apr","May"],"tasks":tasks}});
    let part = drawn(&spec("Plan"), "tint");
    let bars: Vec<[f64; 4]> = pieces(&part).into_iter().filter(|piece| piece["type"] == "rect" && piece["fill"] == "@lt2" && number(piece, "width") > 2.0).map(frame).collect();
    assert_eq!(bars.len(), shares.len());
    for (share, [x, y, width, height]) in shares.into_iter().zip(bars) {
        let text = shown(&part, &format!("{}%", (share * 100.0_f64).round()));
        let [left, top, across, down] = frame(text);
        let (from, to) = if share >= 0.5 { (x, x + width * share) } else { (x + width * share, x + width) };
        assert!(left >= from - 0.5 && left + across <= to + 0.5, "{share}: {left} to {} in {from} to {to}", left + across);
        assert_eq!((top, down, &text["format"]["vertical"]), (y, height, &json!("middle")), "{share}");
    }
    // The file was saved by a version before that. An update leaves the percentages where they were.
    let saved: Value = serde_json::from_str(include_str!("fixtures/parts-with-earlier-charts.json")).unwrap();
    let opened = request(json!({"op":"open_presentation","id":"earlier","base64":saved["parts"]}))["document"].clone();
    let places = |part: &Value| -> Vec<(Value, [f64; 4])> { pieces(part).into_iter().filter(|piece| piece["text"].as_str().is_some_and(|text| text.ends_with('%'))).map(|piece| (piece["text"].clone(), frame(piece))).collect() };
    let had = places(element(&opened, "plan"));
    let mut changed = self::part(&opened, "plan")["spec"].clone();
    changed["data"]["tasks"][0]["label"] = json!("Prepare");
    let updated = update(&opened, "plan", &changed);
    let has = places(element(&updated, "plan"));
    assert_eq!((had.len(), self::part(&updated, "plan")["stale"] == false), (4, true));
    for (had, has) in had.iter().zip(&has) { assert!(had.0 == has.0 && had.1.iter().zip(has.1).all(|(had, has)| (had - has).abs() < 0.02), "{had:?} {has:?}"); }
    let new = insert(&updated, "new", &changed);
    assert!(places(element(&new, "new")).iter().zip(&has).any(|(new, has)| (new.1[0] - has.1[0]).abs() > 1.0 || (new.1[1] - has.1[1]).abs() > 1.0));
}

/// Neither part of a short bar has room for a percentage with decimals. It stands on one line behind the bar then, or before one that ends with the last
/// period.
#[test]
fn a_percentage_stands_beside_a_bar_that_is_too_short_for_it() {
    let tasks = [(0, 1, 0.3333), (4, 5, 0.505), (11, 12, 0.6667), (2, 9, 0.505), (6, 7, 1.0)];
    let entries: Vec<Value> = tasks.iter().enumerate().map(|(at, (start, end, share))| json!({"label":format!("Task {at}"),"start":start,"end":end,"progress":share})).collect();
    let spec = json!({"version":1,"preset":"gantt-chart/focus","title":"Plan","data":{"kind":"timeline","periods":(1..=12).map(|month| format!("{month}月")).collect::<Vec<_>>(),"tasks":entries}});
    let part = drawn(&spec, "tint");
    let bars: Vec<[f64; 4]> = pieces(&part).into_iter().filter(|piece| piece["type"] == "rect" && piece["fill"] == "@lt2" && number(piece, "width") > 2.0).map(frame).collect();
    let texts: Vec<&Value> = pieces(&part).into_iter().filter(|piece| piece["text"].as_str().is_some_and(|text| text.ends_with('%'))).collect();
    assert_eq!((bars.len(), texts.len()), (tasks.len(), tasks.len()));
    let side = |text: &Value, bar: [f64; 4]| { let [left, _, across, _] = frame(text); if left >= bar[0] + bar[2] { "behind" } else if left + across <= bar[0] { "before" } else { "in" } };
    let looks: Vec<(&str, &str, Value)> = texts.iter().zip(&bars).map(|(text, bar)| (text["text"].as_str().unwrap(), side(text, *bar), text["format"]["alignment"].clone())).collect();
    assert_eq!(looks, [("33.33%", "behind", json!("left")), ("50.50%", "behind", json!("left")), ("66.67%", "before", json!("right")), ("50.50%", "in", json!("center")), ("100%", "in", json!("center"))]);
    // Each is as high as its bar, and on one line.
    let mut deck = presentation("trust")["deck"].clone();
    deck["slides"][0]["elements"] = json!([part]);
    let measured = request(json!({"op":"measure_layout","deck":deck}));
    for (text, bar) in texts.iter().zip(&bars) {
        assert_eq!([frame(text)[1], frame(text)[3]], [bar[1], bar[3]], "{}", text["text"]);
        let entry = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == text["id"]).unwrap_or_else(|| panic!("{} in {measured}", text["id"]));
        assert_eq!(entry["lines"], 1, "{}", text["text"]);
    }
}

/// Earlier versions took a line break in the label of a chart, where PowerPoint shows none. Such a part can still be changed, and a new break is refused.
#[test]
fn a_chart_with_a_broken_label_from_an_earlier_version_can_be_changed() {
    let saved: Value = serde_json::from_str(include_str!("fixtures/parts-with-earlier-charts.json")).unwrap();
    let opened = request(json!({"op":"open_presentation","id":"earlier","base64":saved["parts"]}))["document"].clone();
    let spec = part(&opened, "sales")["spec"].clone();
    assert!(spec["data"]["categories"][0] == "First\nhalf" && spec["data"]["series"][0]["name"] == "Sales\n(k)");
    let chart = |document: &Value| pieces(element(document, "sales")).into_iter().find(|piece| piece["type"] == "chart").unwrap().clone();
    let attempt = |document: &Value, id: &str, spec: &Value, name: &str| {
        execute_request(json!({"op":name,"document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":id,"spec":spec})).map(|answer| answer["document"].clone()).map_err(|error| error.to_string())
    };
    let mut changed = spec.clone();
    changed["title"] = json!("Another title");
    let titled = attempt(&opened, "sales", &changed, "update_part").unwrap();
    assert_eq!((chart(&titled)["categories"][0].clone(), part(&titled, "sales")["stale"].clone()), (json!("First\nhalf"), json!(false)));
    // It follows another theme like any other part.
    let mut theme = request(json!({"op":"design_presets"})).as_array().unwrap().iter().find(|entry| entry["id"] == "trust").unwrap()["design"]["theme"].clone();
    theme["name"] = json!("Brand");
    theme["colors"]["accent1"] = json!("7A2E8C");
    let deck = request(json!({"op":"apply_theme","deck":titled["deck"],"origin":titled["origin"],"parts":titled["parts"],"theme":theme}));
    let themed = request(json!({"op":"transaction","document":titled,"transaction":{"expected_revision":titled["revision"],"expected_hash":titled["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))["document"].clone();
    assert_eq!(part(&themed, "sales")["stale"], false);
    assert_eq!(part(&reopen(&themed), "sales")["stale"], false);
    // A break that was not there is one that a text of a chart cannot have, and a new part has none from before.
    changed["data"]["categories"][1] = json!("Second\nhalf");
    for (name, id, label) in [("update_part", "sales", "Second / half"), ("insert_part", "new", "First / half")] {
        let refused = attempt(&titled, id, &changed, name).unwrap_err();
        assert!(refused.contains("must be one line") && refused.contains(label), "{name}: {refused}");
    }
}

/// Parts as they are drawn are no findings of the check: neither the room around the number in a circle nor lines that end behind a box.
#[test]
fn the_check_finds_nothing_wrong_with_parts_as_they_are_drawn() {
    for preset in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
        for id in ["step/focus", "cross/balanced", "matrix/heatmap"] {
            let mut spec = catalog().iter().find(|entry| entry["id"] == id).unwrap()["example"].clone();
            spec.as_object_mut().unwrap().remove("layout");
            let document = insert(&presentation(preset), "part", &spec);
            let report = request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}}));
            let found: Vec<&Value> = report["findings"].as_array().unwrap().iter().filter(|finding| !["SMALL_TEXT", "FONT_FALLBACK"].contains(&finding["code"].as_str().unwrap())).collect();
            assert!(found.is_empty(), "{preset} {id}: {found:?}");
        }
    }
}
