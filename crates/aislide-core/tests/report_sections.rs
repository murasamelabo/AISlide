//! Report sections that a design preset has room for: items, dates, highlights, diagrams, pictures, dividers and the ways out where a text is too
//! long for the first way to set it.
use aislide_core::{execute_request, report::{compile_report_with, CompileOptions, ReportInput}};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

const PRESETS: [&str; 7] = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];

fn encoded(pixels: image::RgbImage) -> Value {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(pixels).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    json!({"base64": STANDARD.encode(bytes.into_inner()), "mime_type": "image/png"})
}

/// A picture in one color, of a size of its own so that no two pictures of a report are the same.
fn picture(width: u32, height: u32) -> Value { encoded(image::RgbImage::from_pixel(width, height, image::Rgb([64, 112, 160]))) }

/// A picture that does not get smaller when it is compressed.
fn noise(width: u32, height: u32) -> Value {
    let mut state = 1u32;
    let mut next = || { state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (state >> 24) as u8 };
    encoded(image::RgbImage::from_fn(width, height, |_, _| image::Rgb([next(), next(), next()])))
}

fn with(mut value: Value, more: Value) -> Value { value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); value }

fn icon(size: u32) -> Value { with(picture(size, size), json!({"decorative": true})) }

fn item(label: &str, detail: &str) -> Value { json!({"label": label, "detail": detail}) }

fn items(count: usize, detail: &str) -> Vec<Value> { (1..=count).map(|index| item(&format!("Point {index}"), detail)).collect() }

fn report(sections: Value) -> ReportInput {
    serde_json::from_value(json!({"title": "Search at work", "subtitle": "Synthetic example", "period": "2026", "source": "Synthetic data", "sections": sections})).unwrap()
}

fn compile(sections: Value, preset: &str) -> Result<Value, String> {
    compile_report_with(&report(sections), &CompileOptions { design_preset: Some(preset.into()) }).map(|compiled| serde_json::to_value(&compiled).unwrap()).map_err(|error| error.to_string())
}

fn compiled(sections: Value, preset: &str) -> Value { compile(sections, preset).unwrap_or_else(|error| panic!("{preset}: {error}")) }

fn refusal(section: Value) -> String { compile(json!([section]), "trust").unwrap_err() }

fn elements(slide: &Value) -> Vec<&Value> {
    fn collect<'a>(list: &'a Value, all: &mut Vec<&'a Value>) { for element in list.as_array().into_iter().flatten() { all.push(element); collect(&element["children"], all); } }
    let mut all = Vec::new();
    collect(&slide["elements"], &mut all);
    all
}

fn element<'a>(slide: &'a Value, id: &str) -> &'a Value { elements(slide).into_iter().find(|element| element["id"] == id).unwrap_or_else(|| panic!("{id} is not among {:?}", ids(slide))) }

fn ids(slide: &Value) -> Vec<String> { elements(slide).iter().map(|element| element["id"].as_str().unwrap().to_owned()).collect() }

fn words(slide: &Value) -> String {
    elements(slide).iter().flat_map(|element| [element["text"].as_str().map(String::from), element["rows"].as_array().map(|rows| rows.iter().flat_map(|row| row.as_array().unwrap()).filter_map(|cell| cell.as_str()).collect::<Vec<_>>().join("\n"))]).flatten().collect::<Vec<_>>().join("\n")
}

fn codes(output: &Value) -> Vec<&str> { output["issues"].as_array().unwrap().iter().map(|issue| issue["code"].as_str().unwrap()).filter(|code| *code != "FONT_PARITY_UNVERIFIED").collect() }

fn document(output: &Value, report: &ReportInput) -> Value {
    execute_request(json!({"op":"new_document","id":"report","deck":output["deck"],"report":report,"parts":output.get("parts").cloned().unwrap_or(json!([]))})).unwrap()
}

/// An author writes "Access: who may see what" as readily as two lines or an item. All of them give the same slide.
#[test]
fn a_string_with_its_heading_before_a_colon_says_what_an_item_says() {
    let section = |layout: &str, more: Value| with(json!({"title": "A slide", "layout": layout}), more);
    let slides = |layout: &str, entries: &[[&str; 2]]| -> Vec<Value> {
        let strings = |between: &str| section(layout, json!({"body": entries.iter().map(|entry| entry.join(between)).collect::<Vec<_>>()}));
        let items = section(layout, json!({"items": entries.iter().map(|[label, detail]| json!({"label": label, "detail": detail})).collect::<Vec<_>>()}));
        let [beside, above] = if entries[0][0].is_ascii() { [": ", ":\n"] } else { ["：", "：\n"] };
        [items, strings("\n"), strings(beside), strings(above)].into_iter().map(|section| {
            let mut slide = compiled(json!([section]), "trust")["deck"]["slides"][0].clone();
            slide["notes"] = json!("");
            slide
        }).collect()
    };
    for (layout, entries) in [("columns", vec![["Access", "Who may see what."], ["Search", "It covers the attachments, too: all of them."]]), ("columns", vec![["本文まで探せる", "題名だけでなく、本文も対象にする。"], ["権限を守る", "閲覧できない資料は出さない。"], ["運用が続く", "月二時間の手入れで保てる。"]]),
        ("process", vec![["Measure", "Agree on a base line."], ["Try", "One team for a month."], ["Decide", "Compare the time."]]), ("process", vec![["測定", "基準を決める。"], ["試行", "一部門で試す。"]])] {
        let slides = slides(layout, &entries);
        for slide in &slides[1..] { assert_eq!(slide["elements"], slides[0]["elements"], "{layout} {entries:?}"); }
    }
    // A string without a heading among them, a time, an address, half a sentence and a step that is only numbered stay as they are.
    for (layout, body) in [("columns", ["Access: who may see what", "Everything else follows"]), ("columns", ["10：30 開始", "11：30 終了"]), ("columns", ["https://example.com/a", "https://example.com/b"]), ("columns", ["検討したのは、次の案：既存の拡張", "残ったのは、次の案：新しい基盤"]), ("process", ["Step 1: measure", "Step 2: try"])] {
        let said = words(&compiled(json!([section(layout, json!({"body": body}))]), "trust")["deck"]["slides"][0]);
        for entry in body { assert!(said.replace('\n', "").contains(entry), "{entry}\n{said}"); }
    }
}

/// Every layout in the forms that have a slide of their own.
fn sections() -> Value {
    let chart = |kind: &str, values: Value| json!({"kind": kind, "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{"name": "Searches", "values": values}]});
    json!([
        {"title": "Search at work", "layout": "cover"},
        {"title": "Agenda", "layout": "agenda"},
        {"title": "Today", "layout": "section", "body": ["What gets in the way"]},
        {"title": "Three reasons", "layout": "columns", "items": [with(item("Storage", "Files are in many places."), json!({"icon": icon(40)})), with(item("Names", "Versions look alike."), json!({"icon": icon(41)})), with(item("Access", "Requests take two days."), json!({"icon": icon(42)}))], "body": ["Storage comes first"]},
        {"title": "Four needs", "layout": "columns", "items": items(4, "One short sentence says why.")},
        {"title": "Five wishes", "layout": "columns", "items": items(5, "One short sentence says why.")},
        {"title": "Six teams", "layout": "columns", "items": items(6, "One short sentence says why.")},
        {"title": "Four stages", "layout": "process", "items": items(4, "What happens in it.")},
        {"title": "Six stages", "layout": "process", "items": items(6, "What happens in it.")},
        {"title": "The effect", "layout": "metrics", "metrics": [{"label": "Time per search", "value": "4.2 min", "detail": "9.8 min before", "icon": icon(43)}, {"label": "Found at all", "value": "87%", "detail": "of 100 tasks", "icon": icon(44)}]},
        {"title": "Use grows", "layout": "metrics", "metrics": [{"label": "Users", "value": "1,280"}, {"label": "Questions", "value": "42"}], "chart": chart("column", json!([820, 1240, 1910, 2480])), "highlight": 3},
        {"title": "Options", "layout": "section"},
        {"title": "The bought service starts first", "layout": "table", "rows": [["", "No change", "Service", "Own build"], ["Start", "none", "3 months", "12 months"], ["Cost", "$90k", "$150k", "$110k"]], "highlight": 2, "body": ["Try the service with a cost limit"]},
        {"title": "The third quarter stands out", "layout": "chart", "chart": chart("column", json!([12, 14, 31, 18])), "highlight": 2, "items": items(2, "A finding in one sentence.")},
        {"title": "From decision to rollout", "layout": "timeline", "items": [{"label": "Decide", "date": "2026-09"}, {"label": "Try", "detail": "120 people", "date": "2026-11"}, {"label": "Roll out", "date": "2027-04"}], "highlight": 1},
        {"title": "The result page", "layout": "image", "image": with(picture(320, 180), json!({"alt": "A page with results", "caption": "Prototype"})), "body": ["Author and date stand above each result."]},
        {"title": "On the phone", "layout": "image", "image": with(picture(180, 180), json!({"alt": "A small page"})), "items": items(2, "What to notice.")},
        {"title": "Strengths and weaknesses", "layout": "diagram", "part": {"preset": "matrix/swot", "data": {"kind": "swot", "panels": [{"heading": "Strengths", "points": ["Starts at once"]}, {"heading": "Weaknesses", "points": ["Yearly fees"]}, {"heading": "Opportunities", "points": ["Other work"]}, {"heading": "Threats", "points": ["Prices"]}]}}},
        {"title": "Three parts", "layout": "diagram", "graph": {"nodes": [{"id": "a", "label": "Documents"}, {"id": "b", "label": "Index"}, {"id": "c", "label": "Search page"}], "edges": [{"id": "ab", "source": "a", "target": "b"}, {"id": "bc", "source": "b", "target": "c"}]}, "body": ["Permissions are checked twice"]},
        {"title": "A voice", "layout": "quote", "body": ["I spend the time with my customers now.", "Invented statement"]},
        {"title": "Conclusion", "layout": "statement", "body": ["One place for documents and a search that reads them."]},
        {"title": "Next steps", "layout": "closing", "items": [{"label": "Teams", "detail": "Choose two.", "date": "by Sep 10"}, {"label": "Budget", "detail": "Set the limit.", "date": "by Sep 17"}], "body": ["With a decision in September we start in November"]},
        {"title": "Thank you", "layout": "closing", "body": ["Questions are welcome"]}
    ])
}

#[test]
fn every_layout_has_a_slide_in_every_preset() {
    for preset in PRESETS {
        let input = report(sections());
        let output = compiled(sections(), preset);
        assert!(codes(&output).is_empty(), "{preset} {:?}", output["issues"]);
        let slides = output["deck"]["slides"].as_array().unwrap();
        let has = |slide: usize, id: &str| { element(&slides[slide], id); };
        // The dividers count themselves and give the agenda its chapters.
        assert!(words(&slides[1]).contains("Today") && words(&slides[1]).contains("Options"), "{preset}: {}", words(&slides[1]));
        assert!(words(&slides[2]).contains("01") && words(&slides[2]).contains("What gets in the way") && words(&slides[11]).contains("02"), "{preset}");
        for slide in [2, 11, 22] { assert!(!words(&slides[slide]).contains("Search at work"), "{preset}: a page between chapters has no line at its foot"); }
        has(3, "s4-column-3"); has(3, "s4-message"); has(6, "s7-cell-2-3"); has(7, "s8-step-4");
        // Six stages stand below each other, in rows where the type of the design is large.
        assert!(ids(&slides[8]).iter().any(|id| id == "s9-step-6" || id == "s9-label-6"), "{preset} {:?}", ids(&slides[8]));
        assert!(elements(&slides[3]).iter().filter(|element| element["type"] == "picture").count() == 3, "{preset} shows the icons");
        assert!(words(&slides[9]).contains("9.8 min before"), "{preset}");
        assert_eq!(element(&slides[10], "s11-chart")["options"]["style"]["highlight"], json!([3]), "{preset}");
        assert_eq!(element(&slides[13], if ids(&slides[13]).contains(&"s14-primary".into()) { "s14-primary" } else { "s14-chart" })["options"]["style"]["highlight"], json!([2]), "{preset}");
        assert!(words(&slides[14]).contains("Roll out") && words(&slides[15]).contains("Prototype"), "{preset}");
        assert_eq!(elements(&slides[16]).iter().filter(|element| element["type"] == "picture").count(), 1, "{preset}");
        assert!(words(&slides[21]).contains("by Sep 10") && words(&slides[22]).contains("Questions are welcome"), "{preset}");

        let measured = execute_request(json!({"op":"measure_layout","deck":output["deck"]})).unwrap();
        let overflow: Vec<&Value> = measured["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "TEXT_OVERFLOW").collect();
        assert!(overflow.is_empty(), "{preset} {overflow:?}");

        // The diagrams keep their definitions, in the document and in the file.
        let made = document(&output, &input);
        let parts = made["parts"].as_array().unwrap();
        let presets: Vec<&str> = parts.iter().map(|part| part["spec"]["preset"].as_str().unwrap()).collect();
        for expected in ["list/agenda", "flow/milestones", "matrix/swot", "diagram/custom"] { assert!(presets.contains(&expected), "{preset} {presets:?}"); }
        assert!(parts.iter().all(|part| part.get("stale").is_none_or(|stale| stale == false)), "{preset}");
        let saved = execute_request(json!({"op":"export_presentation","document":made})).unwrap();
        let opened = execute_request(json!({"op":"open_presentation","id":"again","base64":saved["base64"]})).unwrap();
        assert_eq!(opened["document"]["parts"].as_array().unwrap().iter().map(|part| part["spec"]["preset"].as_str().unwrap()).collect::<Vec<_>>(), presets, "{preset}");
    }
}

#[test]
fn a_refusal_names_the_field_and_what_to_do() {
    let section = |layout: &str, more: Value| with(json!({"title": "A slide", "layout": layout}), more);
    let chart = json!({"kind": "column", "categories": ["A", "B"], "series": [{"name": "N", "values": [1, 2], "color": "3366AA"}]});
    for (value, expected) in [
        (section("columns", json!({"items": items(7, "")})), "report.sections[0].items: a columns section takes 2-6 items; actual=7"),
        (section("statement", json!({"body": ["Yes"], "items": items(2, "")})), "report.sections[0].items: a statement section shows no items"),
        (section("columns", json!({"items": [{"label": "A", "date": "2026-09"}, {"label": "B"}]})), "report.sections[0].items[0].date: a columns section shows no dates"),
        (section("timeline", json!({"items": [{"label": "A", "date": "2026-09"}, {"label": "B"}]})), "report.sections[0].items[1].date: an event of a timeline requires its date"),
        (section("timeline", json!({})), "report.sections[0].items: a timeline requires 2-8 items"),
        (section("agenda", json!({})), "report.sections[0].items: an agenda lists 2-7 items, or takes the titles of the section slides, of which this report has 0"),
        (section("table", json!({"rows": [["A", "B"], ["1", "2"]], "highlight": 0})), "report.sections[0].highlight: column 0 names the rows"),
        (section("table", json!({"rows": [["A", "B"], ["1", "2"]], "highlight": 2})), "report.sections[0].highlight: 2 is not one of the 2 columns"),
        (section("statement", json!({"body": ["Yes"], "highlight": 0})), "report.sections[0].highlight: it names a column of a table"),
        (section("chart", json!({"chart": with(chart.clone(), json!({"options": {"style": {"highlight": [0]}}})), "highlight": 0})), "report.sections[0].highlight: chart.options.style.highlight says it too"),
        (section("metrics", json!({"metrics": [{"label": "L", "value": "1"}], "chart": chart})), "report.sections[0].metrics: 2-4 metrics stand above a chart"),
        (section("diagram", json!({})), "report.sections[0]: a diagram section requires part"),
        (section("columns", json!({"items": items(2, ""), "graph": {"nodes": [{"id": "a", "label": "A"}]}})), "report.sections[0].graph: a columns section shows no diagram"),
        (section("diagram", json!({"part": {"preset": "no/such", "data": {"kind": "items", "items": [{"label": "A"}]}}})), "report.sections[0]: "),
        (section("image", json!({})), "report.sections[0].image: an image section requires a picture"),
        (section("image", json!({"image": with(picture(20, 20), json!({"alt": " "}))})), "report.sections[0].image.alt: say what the picture shows"),
        (section("quote", json!({"body": ["Only the words"]})), "report.sections[0].body: a quote has two strings"),
        (section("statement", json!({"body": ["Yes"], "source": "A source\nin two lines"})), "report.sections[0].source: the source is one line"),
        (section("statement", json!({"body": ["Yes"], "source": "W".repeat(180)})), "report.sections[0].source does not fit the foot of the slide"),
    ] {
        let error = refusal(value.clone());
        assert!(error.contains(expected), "{value}\n{error}\n{expected}");
    }
    // The fixed layouts say which design they lack.
    for (value, expected) in [
        (section("timeline", json!({"items": [{"label": "A", "date": "1"}, {"label": "B", "date": "2"}]})), "report.sections[0].layout: a timeline section needs a design; set design_preset"),
        (section("columns", json!({"items": items(2, "")})), "report.sections[0].items: a list of items needs a design"),
        (section("metrics", json!({"metrics": [{"label": "L", "value": "1", "detail": "D"}]})), "report.sections[0].metrics[0]: a metric with a detail or an icon needs a design"),
    ] {
        let error = execute_request(json!({"op":"compile","report":report(json!([value]))})).unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_title_that_is_too_long_says_how_long_it_may_be() {
    let error = compile(json!([{"title": "三つの案の比較では、市販サービスが最も早く始められる", "layout": "columns", "items": items(3, "")}]), "dynamic").unwrap_err();
    assert!(error.contains("report.sections[0].title is too long for the dynamic design: it has 26 characters, and about ") && error.ends_with(" fit; shorten it"), "{error}");
}

fn pictured(count: usize, detail: &str) -> Vec<Value> { items(count, detail).into_iter().enumerate().map(|(index, item)| with(item, json!({"icon": icon(40 + index as u32)}))).collect() }

fn number(value: &Value) -> f64 { value.as_f64().unwrap_or_else(|| panic!("{value} is no number")) }

/// Left, top, right and bottom edge.
fn edges(element: &Value) -> [f64; 4] { let [x, y, width, height] = ["x", "y", "width", "height"].map(|field| number(&element[field])); [x, y, x + width, y + height] }

/// Where the words of a card begin. A card without an area is nothing but its words.
fn start(card: &Value) -> [f64; 2] {
    let ([left, top, ..], padding) = (edges(card), |side: &str| card["format"]["padding"][side].as_f64().unwrap_or(0.0));
    [left + padding("left"), top + padding("top")]
}

#[test]
fn a_few_words_make_a_tile_with_its_picture_in_the_middle() {
    for preset in PRESETS {
        let slide = |section: Value| compiled(json!([section]), preset)["deck"]["slides"][0].clone();
        for (count, name) in [(2, "left"), (3, "column-1"), (4, "cell-1-1"), (5, "item-1"), (6, "cell-1-1")] {
            let words = slide(json!({"title": "What counts", "layout": "columns", "items": items(count, "")}));
            assert_eq!(element(&words, &format!("s1-{name}"))["format"]["alignment"], "center", "{preset} {count}");
            let slide = slide(json!({"title": "What counts", "layout": "columns", "items": pictured(count, "")}));
            let (card, disc) = (element(&slide, &format!("s1-{name}")), element(&slide, &format!("s1-{name}-icon-disc")));
            let ([left, top, right, _], [from, above, to, below]) = (edges(card), edges(disc));
            assert!(((left + right) - (from + to)).abs() <= 2.0 && (card["type"] == "text" || top < above) && below <= start(card)[1], "{preset} {count}: {card} {disc}");
        }
        // With an explanation it is a card to read.
        assert_eq!(element(&slide(json!({"title": "What counts", "layout": "columns", "items": items(3, "One short sentence says why.")})), "s1-column-1")["format"]["alignment"], "left", "{preset}");
    }
}

#[test]
fn five_names_take_the_arrangement_that_has_room_for_them() {
    let shown = |labels: [&str; 5], preset: &str| ids(&compiled(json!([{"title": "What it is for", "layout": "columns", "items": labels.map(|label| json!({"label": label}))}]), preset)["deck"]["slides"][0]);
    let holds = |ids: &[String], id: &str| ids.iter().any(|other| other == id);
    for preset in PRESETS {
        assert!(holds(&shown(["Quality", "Time", "Cost", "Safety", "Environment"], preset), "s1-item-5"), "{preset}: one row");
        assert!(holds(&shown(["Draft documents", "Summarize meetings", "Translate", "Generate ideas", "Write formulas and code"], preset), "s1-cell-2-2"), "{preset}: three above two");
        let sentences = shown(["Keep data that names a customer out of every tool", "Use the tools of the company", "Check every answer", "Name the source", "Ask the service desk"], preset);
        assert!(!holds(&sentences, "s1-item-1") && !holds(&sentences, "s1-cell-1-1"), "{preset}: a list {sentences:?}");
    }
}

#[test]
fn no_word_of_a_tile_is_divided() {
    let labels = ["Receive the request", "Check it", "Approve it", "Tell the user", "Keep a record"];
    for preset in PRESETS {
        let deck = compiled(json!([{"title": "From request to review", "layout": "process", "items": labels.map(|label| json!({"label": label}))}]), preset)["deck"].clone();
        for (index, label) in labels.iter().enumerate() {
            for word in label.split(' ') {
                let mut alone = deck.clone();
                let step = alone["slides"][0]["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["id"] == format!("s1-step-{}", index + 1)).unwrap();
                step["text"] = json!(word);
                for paragraph in step["format"]["paragraphs"].as_array_mut().unwrap() { paragraph["runs"].as_array_mut().unwrap().truncate(1); paragraph["runs"][0]["text"] = json!(word); }
                let measured = execute_request(json!({"op":"measure_layout","deck":alone})).unwrap();
                let own = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == format!("s1-step-{}", index + 1)).unwrap();
                assert_eq!(own["lines"], 1, "{preset}: {word} of {label:?} {own}");
            }
        }
    }
}

/// The lines of a card or a text without a box, by paragraph. Each character of these texts is as wide as the text is tall.
fn card_lines(element: &Value) -> Vec<Vec<String>> {
    let padding = |side: &str| element["format"]["padding"][side].as_f64().unwrap_or(0.0);
    let across = number(&element["width"]) - padding("left") - padding("right");
    let mut paragraphs: Vec<Vec<String>> = Vec::new();
    for paragraph in element["format"]["paragraphs"].as_array().unwrap() {
        let runs = paragraph["runs"].as_array().unwrap();
        let characters: Vec<char> = runs.iter().flat_map(|run| run["text"].as_str().unwrap().chars()).collect();
        let room = (across / runs[0]["style"]["font_size"].as_f64().unwrap_or_else(|| number(&element["font_size"])) + 0.01) as usize;
        if paragraph["continued"] != true { paragraphs.push(Vec::new()); }
        let mut start = 0;
        while start < characters.len() {
            let mut end = (start + room).min(characters.len());
            while end < characters.len() && "、。".contains(characters[end]) { end -= 1; }
            paragraphs.last_mut().unwrap().push(characters[start..end].iter().collect());
            start = end;
        }
    }
    paragraphs
}

#[test]
fn the_sentences_on_cards_end_their_lines_between_words() {
    let columns = [("本文まで探せる", "題名だけでなく、本文と添付ファイルも対象にする"), ("権限を守る", "閲覧できない資料は、結果にも出さない"), ("運用が続く", "月二時間以内の手入れで保てる")];
    let steps = [("測定", "基準になる値を決める。"), ("試行", "総務部門で一か月試す。"), ("評価", "検索にかかる時間を比べる。"), ("展開", "担当者が一人立ちできるようにする。")];
    let words = ["題名", "本文", "添付", "ファイル", "対象", "閲覧", "資料", "結果", "二時間", "以内", "手入れ", "基準", "決める", "総務", "部門", "一か月", "試す", "検索", "時間", "比べる", "担当者", "一人立ち", "ように"];
    let named = |entries: &[(&str, &str)]| entries.iter().map(|(label, detail)| item(label, detail)).collect::<Vec<_>>();
    let deck = compiled(json!([{"title":"条件","layout":"columns","items":named(&columns)},{"title":"進め方","layout":"process","items":named(&steps)}]), "trust")["deck"].clone();
    let measured = execute_request(json!({"op":"measure_layout","deck":deck})).unwrap();
    let mut seen = 0;
    for (slide, (label, detail)) in columns.iter().map(|entry| (0, entry)).chain(steps.iter().map(|entry| (1, entry))) {
        let slide = &deck["slides"][slide];
        let card = elements(slide).into_iter().find(|element| element["text"].as_str().is_some_and(|text| text.starts_with(label) && text.contains(&detail[detail.len() - 6..]))).unwrap_or_else(|| panic!("no card about {label}"));
        let paragraphs = card_lines(card);
        let own = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == slide["id"] && entry["element_id"] == card["id"]).unwrap();
        assert_eq!(own["lines"], paragraphs.iter().map(Vec::len).sum::<usize>(), "{paragraphs:?} {own}");
        let lines = paragraphs.last().unwrap();
        assert_eq!(lines.concat(), *detail);
        let mut at = 0;
        for (line, next) in lines.iter().zip(&lines[1..]) {
            at += line.len();
            assert!(!words.iter().any(|word| detail.match_indices(word).any(|(start, _)| (start + 1..start + word.len()).contains(&at))), "a line ends inside a word: {lines:?}");
            assert!(!next.starts_with(['を', 'が', 'に', 'で', 'は', 'も', 'と', 'の', 'し']), "a line begins with a particle: {lines:?}");
            seen += 1;
        }
    }
    assert!(seen >= 7, "{seen} line ends");
}

/// On lines of 36 characters the second paragraph would end its first line inside "受けた", and needs a third one not to.
#[test]
fn running_text_has_room_for_the_lines_that_keep_its_words_whole() {
    let body = ["必要な資料がどこにあるのかを人に尋ねて回ることがなくなり、午前中に提案書の下書きまで終えられる日が増えました。同じ資料を作り直すこともほとんどありません。",
        "閲覧の権限は文書の種類と所属の組み合わせで決まり、例外は部門長の承認を受けたうえで期限を付けて記録し、期限が来たら自動で元に戻す決まりとする。"];
    for preset in ["trust", "public"] {
        let output = compiled(json!([{"title":"前提","layout":"statement","body":body}]), preset);
        let text = element(&output["deck"]["slides"][0], "s1-body");
        let lines = card_lines(text);
        assert_eq!(lines.iter().map(|lines| lines.concat()).collect::<Vec<_>>(), body, "{preset}");
        assert_eq!(lines[1], ["閲覧の権限は文書の種類と所属の組み合わせで決まり、例外は部門長の", "承認を受けたうえで期限を付けて記録し、期限が来たら自動で元に戻す", "決まりとする。"], "{preset}");
        let measured = execute_request(json!({"op":"measure_layout","deck":output["deck"]})).unwrap();
        let own = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == text["id"]).unwrap();
        assert_eq!(own["lines"], lines.iter().map(Vec::len).sum::<usize>(), "{preset}: {lines:?} {own}");
        assert!(measured["issues"].as_array().unwrap().iter().all(|issue| issue["code"] != "TEXT_OVERFLOW"), "{preset}: {}", measured["issues"]);
    }
}

#[test]
fn icons_stay_where_the_cards_have_room_for_them() {
    for preset in PRESETS {
        for section in [
            json!({"title": "Six teams", "layout": "columns", "items": pictured(6, "One short sentence."), "body": ["A last word below them"]}),
            json!({"title": "Four stages", "layout": "process", "items": pictured(4, "One short line.")}),
        ] {
            let output = compiled(json!([section]), preset);
            assert!(codes(&output).is_empty(), "{preset} {:?}", output["issues"]);
            let slide = &output["deck"]["slides"][0];
            for disc in elements(slide).iter().filter(|element| element["id"].as_str().unwrap().ends_with("-icon-disc")) {
                let card = element(slide, disc["id"].as_str().unwrap().trim_end_matches("-icon-disc"));
                let ([left, top, right, bottom], [from, above, to, below]) = (edges(card), edges(disc));
                let [across, down] = start(card);
                assert!(card["type"] == "text" || left < from && to < right && top < above && below < bottom, "{preset}: {disc} leaves {card}");
                assert!(to <= across || below <= down, "{preset}: {disc} covers the words of {card}");
            }
        }
    }
}

#[test]
fn a_color_of_the_theme_stays_and_any_other_gives_way_to_the_design() {
    let section = json!({"title": "Two years", "layout": "chart", "chart": {"kind": "column", "categories": ["A", "B"], "series": [
        {"name": "One", "values": [1, 2], "color": "C00000"}, {"name": "Two", "values": [2, 3], "color": "@accent3"}, {"name": "Three", "values": [2, 1]}]}});
    let output = compiled(json!([section]), "trust");
    let slide = &output["deck"]["slides"][0];
    let chart = elements(slide).into_iter().find(|element| element["type"] == "chart").unwrap();
    let colors: Vec<&str> = chart["series"].as_array().unwrap().iter().map(|series| series["color"].as_str().unwrap()).collect();
    assert_eq!(colors[..2], ["@accent1", "@accent3"]);
    assert!(colors[2].starts_with("@accent") && !colors[..2].contains(&colors[2]), "{colors:?}");
    assert_eq!(codes(&output), ["SERIES_COLOR_REPLACED"]);
    assert!(output["issues"].as_array().unwrap().iter().any(|issue| issue["message"].as_str().unwrap().contains("report.sections[0].chart.series[0].color")), "{}", output["issues"]);
}

#[test]
fn everything_that_explains_a_single_number_stands_beside_it() {
    let output = compiled(json!([{"title": "Six hours", "layout": "metrics", "metrics": [{"label": "Time saved", "value": "6 h"}], "body": ["An estimate for three searches a day.", "Based on 120 people."]}]), "trust");
    let slide = &output["deck"]["slides"][0];
    let text = element(slide, "s1-right")["text"].as_str().unwrap();
    assert!(text.contains("three searches a day") && text.contains("120 people"), "{text}");
    assert_eq!(edges(element(slide, "s1-left"))[1], edges(element(slide, "s1-right"))[1]);
}

#[test]
fn the_names_of_an_agenda_are_headings() {
    let size = |detail: &str| {
        let output = compiled(json!([{"title": "Agenda", "layout": "agenda", "items": items(4, detail)}]), "trust");
        fn walk(elements: &Value, scale: f64, found: &mut Vec<(String, f64)>) {
            for element in elements.as_array().into_iter().flatten() {
                if element["type"] == "group" { walk(&element["children"], scale * element["width"].as_f64().unwrap() / element["view_width"].as_f64().unwrap(), found); }
                else if let Some(text) = element["text"].as_str() { found.push((text.to_owned(), scale * element["font_size"].as_f64().unwrap())); }
            }
        }
        let mut found = Vec::new();
        walk(&output["deck"]["slides"][0]["elements"], 1.0, &mut found);
        found.into_iter().find(|(text, _)| text.starts_with("Point 1")).unwrap().1
    };
    assert!(size("") >= size("One line.") - 0.5, "{} against {}", size(""), size("One line."));
}

#[test]
fn a_text_that_is_too_long_for_one_form_gets_another() {
    let long = "This explanation goes on for a while because the matter has several sides, and each of them deserves a clause of its own before the reader moves on to another.";
    let pictured = |count: usize, detail: &str| -> Vec<Value> { (0..count).map(|index| with(item(&format!("Point {}", index + 1), detail), json!({"icon": icon(40 + index as u32)}))).collect() };
    // Short steps stand side by side with their icons, long ones below one another without them: as a list, with the explanation beside the name,
    // and at last on a rail with small text.
    let short = compiled(json!([{"title": "Steps", "layout": "process", "items": pictured(3, "One line.")}]), "trust");
    assert!(codes(&short).is_empty() && elements(&short["deck"]["slides"][0]).iter().any(|element| element["type"] == "picture"));
    for (count, length, id) in [(3, 156, "s1-step-3"), (5, 70, "s1-step-5"), (5, 120, "s1-detail-5"), (6, 120, "s1-detail-6"), (5, 156, "s1-primary")] {
        let tall = compiled(json!([{"title": "Steps", "layout": "process", "items": pictured(count, &long[..length])}]), "trust");
        let slide = &tall["deck"]["slides"][0];
        assert_eq!(codes(&tall), ["SECTION_ICONS_LEFT_OUT"], "{count} {length}");
        assert!(ids(slide).iter().any(|found| found == id), "{count} {length}: {:?}", ids(slide));
        assert!(elements(slide).iter().all(|element| element["type"] != "picture") && words(slide).matches("goes on for a while").count() == count, "{count} {length}");
    }
    // What a layout does not show is named, and never dropped in silence.
    let unused = compiled(json!([{"title": "Yes", "layout": "statement", "body": ["Yes"], "metrics": [{"label": "L", "value": "1"}], "rows": [["A"], ["1"]]}]), "trust");
    assert_eq!(codes(&unused), ["SECTION_FIELD_UNUSED"; 2]);
    // One way takes 400 characters and the next one more.
    let told = compiled(json!([{"title": "Yes", "layout": "statement", "body": [long, long, long]}]), "trust");
    assert!(ids(&told["deck"]["slides"][0]).iter().any(|id| id == "s1-body"));
    // No way out: the section is too long in every form.
    let error = compile(json!([{"title": "Six", "layout": "columns", "items": items(6, &long.repeat(2)[..240])}]), "luxury").unwrap_err();
    assert!(error.contains("report.sections[0] does not fit the luxury design at its type sizes") && error.contains("shorten the text or split the section"), "{error}");
}

#[test]
fn the_source_stands_at_the_foot_and_the_notes_say_what_the_author_wrote() {
    let output = compiled(json!([
        {"title": "Yes", "layout": "statement", "body": ["Yes"], "source": "Survey 2026, n=120", "notes": "Pause here."},
        {"title": "利用者の声", "layout": "statement", "body": ["はい"], "source": "利用者調査（2026年）"},
        {"title": "Own word", "layout": "statement", "body": ["Yes"], "source": "Source: the survey"},
        {"title": "None", "layout": "columns", "items": items(2, "")}
    ]), "minimal");
    let slides = output["deck"]["slides"].as_array().unwrap();
    let foot = |index: usize| element(&slides[index], &format!("s{}-footer", index + 1))["text"].as_str().unwrap();
    assert_eq!([foot(0), foot(1), foot(2), foot(3)], ["Source: Survey 2026, n=120", "出典: 利用者調査（2026年）", "Source: the survey", "Search at work"]);
    let notes: Vec<&str> = slides.iter().map(|slide| slide["notes"].as_str().unwrap()).collect();
    assert_eq!(notes, ["Pause here.\n\nSource: Survey 2026, n=120", "はい\n\nSource: 利用者調査（2026年）", "Yes\n\nSource: Source: the survey", "Source: Synthetic data"]);
    // Both work in the fixed layouts too.
    let fixed = execute_request(json!({"op":"compile","report":report(json!([{"title": "Yes", "layout": "statement", "body": ["Yes"], "source": "Survey 2026", "notes": "Pause here."}]))})).unwrap();
    assert!(words(&fixed["deck"]["slides"][0]).contains("Source: Survey 2026") && fixed["deck"]["slides"][0]["notes"] == "Pause here.\n\nSource: Survey 2026");
}

#[test]
fn a_document_names_the_pictures_of_its_report_and_can_be_made_anew() {
    let sections = json!([
        {"title": "Three reasons", "layout": "columns", "items": [with(item("Storage", "Many places."), json!({"icon": icon(40)})), item("Names", "Look alike."), item("Access", "Takes days.")]},
        {"title": "The page", "layout": "image", "image": with(picture(320, 180), json!({"alt": "A page"})), "body": ["Results"]},
        {"title": "Dates", "layout": "timeline", "items": [{"label": "Decide", "date": "2026-09"}, {"label": "Try", "date": "2026-11"}]}
    ]);
    let input = report(sections.clone());
    let made = document(&compiled(sections, "pop"), &input);
    let kept = made["report"].clone();
    for path in ["/sections/0/items/0/icon/base64", "/sections/1/image/base64"] { assert!(kept.pointer(path).unwrap().as_str().unwrap().starts_with("aislide-media:sha256:"), "{path}"); }
    // Such a report is of use only within its document.
    let error = execute_request(json!({"op":"compile","report":kept,"options":{"design_preset":"pop"}})).unwrap_err().to_string();
    assert!(error.contains("report.sections[0].items[0].icon.base64 names a picture of the presentation"), "{error}");

    // Another brand color stays when the report changes, and the diagrams keep their definitions.
    let mut theme = made["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("7A1FA2");
    let deck = execute_request(json!({"op":"apply_theme","deck":made["deck"],"theme":theme})).unwrap();
    let recolored = execute_request(json!({"op":"transaction","document":made,"transaction":{"expected_revision":0,"expected_hash":made["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}})).unwrap()["document"].clone();
    let mut changed = kept.clone();
    changed["title"] = json!("Search, second edition");
    changed["sections"][2]["items"].as_array_mut().unwrap().push(json!({"label": "Roll out", "date": "2027-04"}));
    let request = |document: &Value, revision: u64, report: &Value| execute_request(json!({"op":"update_report","document":document,"expected_revision":revision,"report":report}));
    let updated = request(&recolored, 1, &changed).unwrap();
    let after = &updated["document"];
    assert_eq!((&after["deck"]["title"], &after["deck"]["design"]["theme"]["colors"]["accent1"], &after["revision"]), (&json!("Search, second edition"), &json!("7A1FA2"), &json!(2)));
    assert!(words(&after["deck"]["slides"][2]).contains("Roll out"));
    assert_eq!(after["report"]["sections"][1]["image"], kept["sections"][1]["image"]);
    assert!(element(&after["deck"]["slides"][1], "s2-primary")["base64"].as_str().is_some_and(|bytes| !bytes.starts_with("aislide-media:")));
    let parts = after["parts"].as_array().unwrap();
    assert!(parts.len() == 1 && parts[0]["spec"]["data"]["events"].as_array().unwrap().len() == 3 && parts[0].get("stale").is_none_or(|stale| stale == false));
    let undone = execute_request(json!({"op":"undo_transaction","document":after,"expected_revision":2,"receipt":updated["receipt"]})).unwrap()["document"].clone();
    assert_eq!((&undone["deck"], &undone["parts"], &undone["report"]), (&recolored["deck"], &recolored["parts"], &recolored["report"]));

    assert!(request(&recolored, 0, &changed).unwrap_err().to_string().contains("stale document revision"));
    let plain = execute_request(json!({"op":"create_presentation","id":"plain","title":"Plain"})).unwrap();
    assert!(request(&plain, 0, &changed).unwrap_err().to_string().contains("was not made from a report"));
}

#[test]
fn a_report_can_be_made_anew_in_another_design() {
    let run = |request: Value| execute_request(request).map_err(|error| error.to_string());
    let sections = json!([
        {"title": "Three reasons", "layout": "columns", "items": items(3, "One short sentence.")},
        {"title": "The effect", "layout": "metrics", "metrics": [{"label": "Found at all", "value": "87%"}, {"label": "Users", "value": "1,280"}]}
    ]);
    let made = document(&compiled(sections.clone(), "pop"), &report(sections.clone()));
    let update = |document: &Value, preset: Option<&str>| {
        // A presentation whose slides were added or removed has no report of its own any more.
        let report = [&document["report"], &made["report"]].into_iter().find(|report| !report.is_null()).unwrap();
        let mut request = json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report});
        if let Some(preset) = preset { request["design_preset"] = json!(preset); }
        run(request)
    };
    // Somebody has put a mark on the master and has chosen another accent.
    let mut design = made["deck"]["design"].clone();
    design["masters"][0]["elements"].as_array_mut().unwrap().push(json!({"type":"rect","id":"mark","x":1180.0,"y":24.0,"width":40.0,"height":24.0,"fill":"@accent2"}));
    design["theme"]["colors"]["accent1"] = json!("7A1FA2");
    let deck = run(json!({"op":"update_design","deck":made["deck"],"design":design})).unwrap();
    let edited = run(json!({"op":"transaction","document":made,"transaction":{"expected_revision":0,"expected_hash":made["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}})).unwrap()["document"].clone();
    let look = |document: &Value| {
        let design = &document["deck"]["design"];
        assert!(design["masters"][0]["elements"].as_array().unwrap().iter().any(|element| element["id"] == "mark"));
        [&design["masters"][0]["name"], &design["theme"]["colors"]["accent1"]].map(|value| value.as_str().unwrap().to_owned())
    };
    // The design that the deck has stays as it was changed, whether it is named or not. Another one brings its colors.
    for (preset, expected) in [(None, ["Color play", "7A1FA2"]), (Some("pop"), ["Color play", "7A1FA2"]), (Some("trust"), ["Trusted report", "1D5093"])] {
        let output = update(&edited, preset).unwrap();
        assert_eq!(look(&output["document"]), expected, "{preset:?}");
        assert!(output["issues"][0]["code"] == "FONT_PARITY_UNVERIFIED" && codes(&output).is_empty(), "{preset:?} {}", output["issues"]);
        if preset == Some("trust") { assert_eq!(output["document"]["deck"]["slides"], compiled(sections.clone(), "trust")["deck"]["slides"]); }
    }
    // A report without a design gets one.
    let fixed = json!([{"title": "Two ways", "layout": "columns", "body": ["Search everywhere", "Search in one place"]}]);
    let plain = document(&run(json!({"op":"compile","report":report(fixed.clone())})).unwrap(), &report(fixed.clone()));
    assert!(plain["deck"].get("design").is_none_or(Value::is_null));
    let designed = update(&plain, Some("trust")).unwrap()["document"]["deck"].clone();
    assert_eq!((&designed["slides"], &designed["design"]), (&compiled(fixed.clone(), "trust")["deck"]["slides"], &compiled(fixed, "trust")["deck"]["design"]));

    assert!(update(&edited, Some("unknown")).unwrap_err().contains("design preset unknown not found"));
    // On a page of another size these are the slides that a presentation in that design has there.
    let small = |document: &Value| run(json!({"op":"resize_canvas","document":document,"expected_revision":0,"width":960,"height":540,"mode":"scale"})).unwrap()["document"].clone();
    let (updated, expected) = (update(&small(&made), Some("trust")).unwrap()["document"]["deck"].clone(), small(&document(&compiled(sections.clone(), "trust"), &report(sections.clone())))["deck"].clone());
    assert_eq!((&updated["width"], &updated["slides"], &updated["design"]), (&json!(960), &expected["slides"], &expected["design"]));
    let designed = update(&small(&plain), Some("trust")).unwrap()["document"]["deck"].clone();
    assert_eq!((&designed["slides"], &designed["design"]), (&small(&document(&compiled(plain["report"]["sections"].clone(), "trust"), &report(plain["report"]["sections"].clone())))["deck"]["slides"], &expected["design"]));
    let longer = run(json!({"op":"edit_slides","document":made,"expected_revision":0,"operations":[{"op":"insert","id":"extra","title":"Extra"}]})).unwrap()["document"].clone();
    assert!(update(&longer, None).unwrap_err().contains("or its slides were added, moved or removed since"));
    // It is the same in a transaction, unless that brings a report of its own. An undo brings back the report too.
    let slides = |document: &Value, operations: Value| run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}})).unwrap();
    let mut own = made["deck"]["slides"][1].clone();
    own["id"] = json!("own");
    for (index, operations) in [
        json!([{"op":"add","path":"/deck/slides/-","value":own}]), json!([{"op":"remove","path":"/deck/slides/0"}]), json!([{"op":"move","from":"/deck/slides/1","path":"/deck/slides/0"}]),
    ].into_iter().enumerate() {
        let changed = slides(&made, operations.clone());
        assert!(changed["document"]["report"].is_null() && update(&changed["document"], None).unwrap_err().contains("or its slides were added, moved or removed since"), "{index}");
        let undone = run(json!({"op":"undo_transaction","document":changed["document"],"expected_revision":1,"receipt":changed["receipt"]})).unwrap()["document"].clone();
        assert_eq!((&undone["hash"], &undone["report"]), (&made["hash"], &made["report"]), "{index}");
        let mut brought = operations;
        brought.as_array_mut().unwrap().push(json!({"op":"replace","path":"/report","value":made["report"]}));
        assert_eq!(slides(&made, brought)["document"]["report"], made["report"], "{index}");
    }
    assert_eq!(slides(&made, json!([{"op":"replace","path":"/deck/slides/0/title","value":"Another title"}]))["document"]["report"], made["report"]);
    let references = |document: &Value, entries: Value| run(json!({"op":"set_references","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"title":"References","entries":entries}})).unwrap()["document"].clone();
    let cited = references(&made, json!([{"id":"one","name":"Synthetic source","url":"https://example.com/source","slide_ids":["slide-1"],"publish":true}]));
    assert!(update(&cited, None).unwrap_err().contains("clear them with set_references and entries: []"));
    assert!(update(&references(&cited, json!([])), None).is_ok());
    // The pages for the references end nothing, but those that are ordinary slides by now do.
    assert!(cited["deck"]["slides"].as_array().unwrap().len() > made["deck"]["slides"].as_array().unwrap().len() && cited["report"] == made["report"]);
    let detached = run(json!({"op":"set_references","document":cited,"expected_revision":cited["revision"],"expected_hash":cited["hash"],"options":{"entries":[],"detach_managed":true}})).unwrap()["document"].clone();
    assert!(detached["report"].is_null() && update(&detached, None).unwrap_err().contains("or its slides were added, moved or removed since"));
}

/// The report of a presentation names its pictures in a few bytes, and each slide made from it holds the picture itself. A small report could ask for
/// slides of any size that way, so it is refused before they are made.
#[test]
fn a_report_that_names_a_large_picture_many_times_is_refused() {
    let run = |request: Value| execute_request(with(request, json!({"capacity_profile": "legacy"}))).map_err(|error| error.to_string());
    let sections = json!([{"title": "Page 1", "layout": "image", "image": with(noise(300, 300), json!({"alt": "Noise"}))}]);
    let made = run(json!({"op":"new_document","id":"report","deck":compiled(sections.clone(), "trust")["deck"],"report":report(sections),"parts":[]})).unwrap();
    let update = |pages: usize| {
        let mut report = made["report"].clone();
        report["sections"] = (1..=pages).map(|page| with(report["sections"][0].clone(), json!({"title": format!("Page {page}")}))).collect();
        assert!(report.to_string().len() < 4000);
        run(json!({"op":"update_report","document":made,"expected_revision":0,"report":report}))
    };
    assert_eq!(update(4).unwrap()["document"]["deck"]["slides"].as_array().unwrap().len(), 4);
    for pages in [8, 12] { let error = update(pages).unwrap_err(); assert!(error.contains("the pictures that the report names would take") && error.contains("show them in fewer sections"), "{error}"); }
}

/// The slides of a design are made for the usual page and come to that of the presentation as `resize_canvas` brings them there.
#[test]
fn a_designed_report_is_made_anew_for_the_page_of_its_presentation() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let resized = |document: &Value, [width, height]: [u32; 2], mode: &str| run(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":width,"height":height,"mode":mode}))["document"].clone();
    let update = |document: &Value| run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":document["report"]}));
    for preset in ["trust", "dynamic", "luxury"] {
        let made = document(&compiled(sections(), preset), &report(sections()));
        for (page, mode) in [([960, 540], "scale"), ([1280, 960], "scale"), ([1920, 1080], "scale"), ([1920, 1080], "keep")] {
            let before = resized(&made, page, mode);
            let output = update(&before);
            let after = &output["document"];
            let place = format!("{preset} {page:?} {mode}");
            for (index, (after, before)) in after["deck"]["slides"].as_array().unwrap().iter().zip(before["deck"]["slides"].as_array().unwrap()).enumerate() { assert_eq!(after, before, "{place} {index}"); }
            assert_eq!((&after["deck"]["design"], &after["deck"]["width"], &after["deck"]["height"]), (&before["deck"]["design"], &json!(page[0]), &json!(page[1])), "{place}");
            // A diagram that was scaled is not what its definition draws.
            let parts = after["parts"].as_array().unwrap();
            assert!(!parts.is_empty() && parts.iter().all(|part| part["stale"].as_bool().unwrap_or(false) == (mode == "scale")), "{place}");
            assert_eq!(codes(&output).contains(&"PARTS_SCALED"), mode == "scale", "{place}");
        }
        let back = update(&resized(&resized(&made, [1920, 1080], "scale"), [1280, 720], "scale"));
        assert_eq!((&back["document"]["deck"], &back["document"]["parts"]), (&made["deck"], &made["parts"]), "{preset}");
        assert!(!codes(&back).contains(&"PARTS_SCALED"));
    }
}

/// Somebody may give a layout a lower title or take an ornament away. The slides keep the arrangement of the design then, around what was changed.
#[test]
fn a_design_with_changed_layouts_keeps_its_arrangement() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    // Six stages stand beside each other only as long as they have all the room below the usual title.
    let mut own = sections();
    own.as_array_mut().unwrap().retain(|section| section["title"] != "Six stages");
    let made = document(&compiled(own.clone(), "trust"), &report(own));
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut design = made["deck"]["design"].clone();
        change(&mut design);
        let deck = run(json!({"op":"update_design","deck":made["deck"],"design":design}));
        run(json!({"op":"transaction","document":made,"transaction":{"expected_revision":0,"expected_hash":made["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))["document"].clone()
    };
    fn list<'a>(design: &'a mut Value, id: &str) -> &'a mut Vec<Value> { design["layouts"].as_array_mut().unwrap().iter_mut().find(|layout| layout["id"] == id).unwrap()["elements"].as_array_mut().unwrap() }
    fn placeholder<'a>(design: &'a mut Value, id: &str, kind: &str) -> &'a mut Value { list(design, id).iter_mut().find(|element| element["format"]["placeholder"]["kind"] == kind).unwrap() }
    let update = |document: &Value| run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":document["report"]}));
    // The shapes within a diagram have names that go by its frame.
    let names = |document: &Value| document["deck"]["slides"].as_array().unwrap().iter().map(|slide| (slide["layout_id"].clone(), slide["elements"].as_array().unwrap().iter().map(|element| element["id"].clone()).collect::<Vec<_>>())).collect::<Vec<_>>();
    let lower = |design: &mut Value| { let title = placeholder(design, "preset-title-only", "title"); title["y"] = json!(number(&title["y"]) + 16.0); };
    let changes: [&dyn Fn(&mut Value); 5] = [
        &lower,
        &|design| { let title = placeholder(design, "preset-title-only", "title"); title["font_size"] = json!(36.0); },
        &|design| { let title = placeholder(design, "preset-cover", "title"); title["y"] = json!(number(&title["y"]) - 24.0); },
        &|design| list(design, "preset-section").retain(|element| element["type"] == "text"),
        &|design| design["masters"][0]["background"] = json!("F7F9FC"),
    ];
    for (index, change) in changes.into_iter().enumerate() {
        let edited = changed(change);
        let output = update(&edited);
        assert!(!codes(&output).contains(&"DESIGN_ARRANGEMENT_PLAIN"), "{index}");
        assert_eq!((names(&output["document"]), &output["document"]["deck"]["design"]), (names(&made), &edited["deck"]["design"]), "{index}");
    }
    // What stands below the title goes along with it.
    let title = |document: &Value| edges(element(&document["deck"]["slides"][4], "s5-title"));
    let first = |document: &Value| document["deck"]["slides"][4]["elements"].as_array().unwrap().iter().filter(|element| element["format"]["placeholder"].is_null()).map(|element| number(&element["y"])).fold(f64::INFINITY, f64::min);
    let edited = update(&changed(&lower))["document"].clone();
    assert!(title(&edited)[1] == title(&made)[1] + 16.0 && first(&edited) >= title(&edited)[3] && first(&edited) > first(&made), "{} {}", first(&edited), first(&made));
    // On another page the slides are arranged for the usual one too.
    let wide = run(json!({"op":"resize_canvas","document":changed(&lower),"expected_revision":1,"width":1920,"height":1080,"mode":"scale"}))["document"].clone();
    let output = update(&wide);
    assert!(names(&output["document"]) == names(&made) && title(&output["document"])[1] == title(&edited)[1] * 1.5);

    // Without a number on the layout the slides have none. A master that is somebody else's has the plain arrangement, and the answer says so.
    let numbered = |document: &Value| document["deck"]["slides"].as_array().unwrap().iter().filter(|slide| slide["layout_id"] == "preset-title-only" && elements(slide).iter().any(|element| element["format"]["placeholder"]["kind"] == "slide_number")).count();
    let unnumbered = update(&changed(&|design| { list(design, "preset-title-only").retain(|element| element["format"]["placeholder"]["kind"] != "slide_number"); design["masters"][0]["elements"].as_array_mut().unwrap().retain(|element| element["format"]["placeholder"]["kind"] != "slide_number"); }));
    assert!(numbered(&made) > 0 && numbered(&unnumbered["document"]) == 0);
    let foreign = update(&changed(&|design| { design["masters"][0]["name"] = json!("Our template"); lower(design); }));
    assert!(codes(&foreign).contains(&"DESIGN_ARRANGEMENT_PLAIN") && names(&foreign["document"]) != names(&made));
    // With another name alone it is known by its layouts.
    let named = update(&changed(&|design| design["masters"][0]["name"] = json!("Our template")));
    assert!(!codes(&named).contains(&"DESIGN_ARRANGEMENT_PLAIN") && names(&named["document"]) == names(&made));
}

/// A long title may have no room in a layout that somebody has changed. The report is not refused for that: its slides have the plain arrangement, and the answer
/// says why.
#[test]
fn a_report_without_room_in_changed_layouts_has_the_plain_arrangement() {
    let run = |request: Value| execute_request(request).map_err(|error| error.to_string());
    let bare = |text: &str| text.split_whitespace().collect::<String>();
    for title in ["Three measures that all warehouses start by next April to halve late deliveries, and what they cost", "配送の遅れを減らすために来年の四月までに全国の倉庫で始める三つの対策と費用の見通し"] {
        let sections = json!([{"title": "Deliveries", "layout": "cover"}, {"title": title, "layout": "columns", "items": items(3, "One short sentence.")}]);
        let made = document(&compiled(sections.clone(), "trust"), &report(sections));
        for (field, value) in [("width", 700.0), ("font_size", 60.0)] {
            let mut design = made["deck"]["design"].clone();
            let layout = design["layouts"].as_array_mut().unwrap().iter_mut().find(|layout| layout["id"] == "preset-title-only").unwrap();
            layout["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["format"]["placeholder"]["kind"] == "title").unwrap()[field] = json!(value);
            let deck = run(json!({"op":"update_design","deck":made["deck"],"design":design})).unwrap();
            let edited = run(json!({"op":"transaction","document":made,"transaction":{"expected_revision":0,"expected_hash":made["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}})).unwrap()["document"].clone();
            let update = |report: &Value| run(json!({"op":"update_report","document":edited,"expected_revision":1,"report":report}));
            let output = update(&edited["report"]).unwrap_or_else(|error| panic!("{field}: {error}"));
            let issue = output["issues"].as_array().unwrap().iter().find(|issue| issue["code"] == "DESIGN_ARRANGEMENT_PLAIN").unwrap_or_else(|| panic!("{field}: {}", output["issues"]));
            assert!(issue["message"].as_str().unwrap().contains("(report.sections[1].title is too long for the trust design"), "{field}: {issue}");
            assert!(bare(&words(&output["document"]["deck"]["slides"][1])).contains(&bare(title)), "{field}");
            // What is wrong in any arrangement is said as it is for the design.
            let mut wrong = edited["report"].clone();
            wrong["sections"][1] = json!({"title": "Hours", "layout": "table"});
            assert_eq!(update(&wrong).unwrap_err(), run(json!({"op":"update_report","document":made,"expected_revision":0,"report":wrong})).unwrap_err(), "{field}");
        }
    }
}

/// Comments belong to a slide, and settings to what it shows. When the slides are made anew, both go to where that is now.
#[test]
fn comments_and_settings_stay_with_what_they_are_about() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let sections = json!([
        {"title": "The effect", "layout": "metrics", "metrics": [{"label": "Found at all", "value": "87%"}, {"label": "Users", "value": "1,280"}]},
        {"title": "Hours", "layout": "table", "rows": [["Team", "Hours"], ["Sales", "12"], ["Support", "18"]]},
        {"title": "Growth", "layout": "chart", "chart": {"kind": "column", "categories": ["Q1", "Q2"], "series": [{"name": "Users", "values": [4, 7]}]}},
        {"title": "The page", "layout": "image", "image": with(picture(320, 180), json!({"alt": "A page with results"}))},
        {"title": "Yes", "layout": "statement", "body": ["We start in November."]}
    ]);
    let made = document(&compiled(sections.clone(), "trust"), &report(sections.clone()));
    let of = |document: &Value, slide: usize, kind: &str| elements(&document["deck"]["slides"][slide]).into_iter().find(|element| element["type"] == kind).unwrap_or_else(|| panic!("no {kind} on slide {slide}"))["id"].as_str().unwrap().to_owned();
    let step = |document: &Value, more: Value| { let request = with(json!({"document":document,"expected_revision":document["revision"]}), more); run(request)["document"].clone() };
    let comment = |id: &str| json!({"id":id,"author":"Reviewer","initials":"R","timestamp":"2026-12-01T09:00:00Z","text":"Please check","x":10,"y":10});
    let mut noted = made.clone();
    for (index, id) in ["one", "two", "three", "four", "five"].into_iter().enumerate() { noted = step(&noted, json!({"op":"add_comment","slide_id":format!("slide-{}", index + 1),"comment":comment(id)})); }
    noted = step(&noted, json!({"op":"modern_comment","slide_id":"slide-2","operation":{"type":"create","draft":{"author_name":"Reviewer","created":"2026-12-01T09:00:00Z","body":[{"runs":[{"text":"Is this per week?"}]}]},"anchor":{"kind":"unknown"}}}));
    noted = step(&noted, json!({"op":"set_table_headers","slide_id":"slide-2","element_id":of(&made, 1, "table"),"policy":"both"}));
    for (slide, kind) in [(1, "table"), (2, "chart"), (3, "picture")] { noted = step(&noted, json!({"op":"set_accessibility","slide_id":format!("slide-{}", slide + 1),"element_id":of(&made, slide, kind),"metadata":{"description":format!("What the {kind} shows")}})); }
    let mut order: Vec<Value> = made["deck"]["slides"][3]["elements"].as_array().unwrap().iter().map(|element| element["id"].clone()).collect();
    order.reverse();
    noted = step(&noted, json!({"op":"set_reading_order","slide_id":"slide-4","order":order}));

    let update = |document: &Value, sections: &Value, preset: Option<&str>| {
        let mut request = json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report(sections.clone())});
        if let Some(preset) = preset { request["design_preset"] = json!(preset); }
        run(request)
    };
    // The same report leaves everything where it is.
    let same = update(&noted, &sections, None);
    assert_eq!((&same["document"]["deck"], codes(&same)), (&noted["deck"], Vec::new()));
    // Another description in the report is a later word about the picture than the one that was set.
    let mut described = sections.clone();
    described[3]["image"]["alt"] = json!("A page with twelve results");
    let output = update(&noted, &described, None);
    assert_eq!((&element(&output["document"]["deck"]["slides"][3], &of(&output["document"], 3, "picture"))["alt"], codes(&output)), (&json!("A page with twelve results"), Vec::new()));

    let review = |document: &Value, slide: usize| document["deck"]["slides"][slide]["review"].clone();
    let said = |document: &Value, slide: usize| review(document, slide)["comments"].as_array().into_iter().flatten().map(|comment| comment["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    // Another slide comes first, the table has one more row, and the statement is a list by now.
    let mut changed = sections.clone();
    changed[1]["rows"].as_array_mut().unwrap().push(json!(["Finance", "9"]));
    changed[4] = json!({"title": "Yes", "layout": "columns", "items": items(3, "One short sentence.")});
    changed.as_array_mut().unwrap().insert(0, json!({"title": "Search at work", "layout": "cover"}));
    let output = update(&noted, &changed, None);
    let after = &output["document"];
    assert_eq!((0..6).map(|slide| said(after, slide)).collect::<Vec<_>>(), [vec![], vec!["one".to_owned()], vec!["two".to_owned()], vec!["three".to_owned()], vec!["four".to_owned()], vec!["five".to_owned()]]);
    assert_eq!(review(after, 2)["modern_threads"], review(&noted, 1)["modern_threads"]);
    // The headers are those of the table with its new row, but its description may not be true any more.
    assert_eq!(review(after, 2)["table_headers"], json!({of(after, 2, "table"): "both"}));
    assert!(review(after, 2)["accessibility"][of(after, 2, "table")].is_null());
    assert_eq!(review(after, 3)["accessibility"][of(after, 3, "chart")]["description"], "What the chart shows");
    // The description of a picture is a part of it, and the elements stand in the order in which they are read.
    assert_eq!(element(&after["deck"]["slides"][4], &of(after, 4, "picture"))["alt"], "What the picture shows");
    let standing: Vec<Value> = after["deck"]["slides"][4]["elements"].as_array().unwrap().iter().map(|element| element["id"].clone()).collect();
    assert_eq!((review(after, 4)["reading_order"].clone(), standing.len()), (json!(standing), noted["deck"]["slides"][3]["elements"].as_array().unwrap().len()));
    assert_eq!(codes(&output), ["SLIDE_REVIEW_REMOVED"]);
    assert!(output["issues"].as_array().unwrap().iter().any(|issue| issue["message"].as_str().unwrap().contains(&format!("the description of {} on slide 2; set again", of(&made, 1, "table")))), "{}", output["issues"]);
    // In another design a chart has another ID, and it is the only one of its slide.
    let other = update(&noted, &sections, Some("stylish"));
    assert_eq!(review(&other["document"], 2)["accessibility"][of(&other["document"], 2, "chart")]["description"], "What the chart shows");
    // Two slides less take their comments with them.
    let shorter = json!([sections[0], sections[1], sections[2]]);
    let output = update(&noted, &shorter, None);
    let message = output["issues"].as_array().unwrap().iter().find(|issue| issue["code"] == "SLIDE_REVIEW_REMOVED").unwrap()["message"].as_str().unwrap().to_owned();
    assert!(["1 comment on slide 4", "the reading order on slide 4 and 1 more"].iter().all(|part| message.contains(part)), "{message}");
    // An undo brings back all of it.
    let undone = run(json!({"op":"undo_transaction","document":output["document"],"expected_revision":output["document"]["revision"],"receipt":output["receipt"]}))["document"].clone();
    assert_eq!(undone["deck"], noted["deck"]);
    // Studio sets the description of a picture in the picture itself. It stays as well, also where nothing else was set on any slide.
    let at = made["deck"]["slides"][3]["elements"].as_array().unwrap().iter().position(|element| element["type"] == "picture").unwrap();
    let own = run(json!({"op":"transaction","document":made,"transaction":{"expected_revision":0,"expected_hash":made["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/3/elements/{at}/alt"),"value":"Two results"}]}}))["document"].clone();
    let alt = |output: &Value| element(&output["document"]["deck"]["slides"][3], &of(&output["document"], 3, "picture"))["alt"].clone();
    let mut later = sections.clone();
    later[4]["body"] = json!(["We start in December."]);
    let mut other = sections.clone();
    other[3]["image"] = with(picture(300, 200), json!({"alt": "Another page"}));
    for (name, document, sections, expected, said) in [("later", &own, &later, "Two results", vec![]), ("described", &own, &described, "A page with twelve results", vec![]), ("other", &own, &other, "Another page", vec!["SLIDE_REVIEW_REMOVED"]), ("the words of the report", &made, &other, "Another page", vec![])] {
        let output = update(document, sections, None);
        assert_eq!((alt(&output), codes(&output)), (json!(expected), said), "{name}");
    }
}

/// Several slides can be as much like one of the new ones as like another. They stay in their order then, also when a slide comes in front of them.
#[test]
fn comments_stay_in_the_order_of_slides_that_are_alike() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let numbers = |first: u32| json!({"title": "Results", "layout": "metrics", "metrics": [{"label": "Sales", "value": first.to_string()}, {"label": "Costs", "value": (first + 10).to_string()}]});
    let said = |first: u32| json!({"title": "Yes", "layout": "statement", "body": [format!("We start in week {first}.")]});
    let cover = json!({"title": "Search at work", "layout": "cover"});
    for (name, section) in [("numbers", &numbers as &dyn Fn(u32) -> Value), ("statements", &said as &dyn Fn(u32) -> Value)] {
        for count in 2..=4 {
            let before: Vec<Value> = (0..count).map(|index| section(11 + index)).collect();
            let mut noted = document(&compiled(json!(before), "trust"), &report(json!(before)));
            for index in 1..=count {
                let comment = json!({"id":format!("c{index}"),"author":"Reviewer","initials":"R","timestamp":"2026-12-01T09:00:00Z","text":"Please check","x":10,"y":10});
                noted = run(json!({"op":"add_comment","document":noted,"expected_revision":noted["revision"],"slide_id":format!("slide-{index}"),"comment":comment}))["document"].clone();
            }
            let after: Vec<Value> = std::iter::once(cover.clone()).chain((0..count).map(|index| section(31 + index))).collect();
            let output = run(json!({"op":"update_report","document":noted,"expected_revision":noted["revision"],"report":report(json!(after))}));
            let found: Vec<&Value> = output["document"]["deck"]["slides"].as_array().unwrap().iter().map(|slide| &slide["review"]["comments"][0]["id"]).collect();
            let expected: Vec<Value> = std::iter::once(Value::Null).chain((1..=count).map(|index| json!(format!("c{index}")))).collect();
            assert_eq!(found, expected.iter().collect::<Vec<_>>(), "{name} {count}");
        }
    }
}

/// A comment is about the subject of its slide. It goes along where that stands at another place, has another title or another form, or is told in other
/// words. Where the subject is gone, the comment is named as lost, and it does not go to a slide that only looks alike.
#[test]
fn a_comment_goes_with_the_subject_of_its_slide() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let (cover, end) = (json!({"title": "Search at work", "layout": "cover"}), json!({"title": "Yes", "layout": "statement", "body": ["We start in November."]}));
    let quarters = |title: &str, name: &str, first: u32| json!({"title": title, "layout": "chart", "chart": {"kind": "column", "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{"name": name, "values": [first, first + 2, first + 3, first + 5]}]}});
    let table = |title: &str, rows: Value| json!({"title": title, "layout": "table", "rows": rows});
    let prices = |title: &str| table(title, json!([["Item", "Price in euros"], ["Bread", "3"], ["Milk", "1"]]));
    let hours = table("Hours", json!([["Day", "Open"], ["Monday", "8-18"], ["Sunday", "-"]]));
    let staff = table("Staff", json!([["Shop", "People"], ["North", "3"], ["South", "9"]]));
    let results = |quarter: u32| json!({"title": format!("Results of quarter {quarter}"), "layout": "metrics", "metrics": [{"label": "Sales in thousands of euros", "value": (quarter * 11).to_string()}, {"label": "Costs in thousands of euros", "value": (quarter * 7).to_string()}]});
    let other = json!({"title": "Our offices", "layout": "statement", "body": ["Two of them are new."]});
    let decided = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
    let departments = |title: &str, name: &str, values: [u32; 5]| json!({"title": title, "layout": "chart", "chart": {"kind": "bar", "categories": ["Sales and marketing", "Research and development", "Customer support", "Finance and controlling", "Purchasing and logistics"], "series": [{"name": name, "values": values}]}});
    let budget = departments("Budget of the departments", "Budget", [120, 80, 64, 27, 40]);
    let effect = |title: &str, label: &str, value: &str| json!({"title": title, "layout": "metrics", "metrics": [{"label": label, "value": "87%"}, {"label": "Total", "value": value}]});
    for (case, before, after, slide, expected) in [
        ("another chart comes later", json!([cover, quarters("Revenue by quarter", "Revenue", 11), end]), json!([cover, end, quarters("Sick days by quarter", "Sick days", 30)]), 2, None),
        ("a table for a chart", json!([cover, quarters("Revenue by quarter", "Revenue", 11), end]), json!([cover, table("Revenue by quarter", json!([["Quarter", "Revenue"], ["First", "11"]])), quarters("Sick days by quarter", "Sick days", 30), end]), 2, Some(2)),
        ("tables with one number in common", json!([cover, prices("Prices"), hours, end]), json!([cover, hours, staff, end]), 2, None),
        ("another title at another place", json!([cover, prices("Prices"), hours, end]), json!([cover, hours, end, prices("What it costs")]), 2, Some(4)),
        ("another subject and another form at the same place", json!([cover, prices("Prices"), end]), json!([cover, other, end]), 2, None),
        ("the first of a row goes, another one comes", json!([cover, results(1), results(2), results(3)]), json!([cover, results(2), results(3), results(4)]), 2, None),
        ("the second of that row", json!([cover, results(1), results(2), results(3)]), json!([cover, results(2), results(3), results(4)]), 3, Some(2)),
        ("another language", json!([cover, decided("Decision", "We start in November."), decided("Next", "Each team names one person.")]), json!([{"title": "社内検索", "layout": "cover"}, decided("決定", "11 月に始めます。"), decided("次の一歩", "各チームが 1 人を決めます。")]), 3, Some(3)),
        // At the same place and in the same layout, with other slides around it that have stayed.
        ("other words", json!([cover, decided("Decision", "We start in November."), other]), json!([cover, decided("What we decided", "The start is in November."), other]), 2, Some(2)),
        ("another statement", json!([cover, decided("Decision", "We start in November."), other]), json!([cover, decided("Costs", "Licenses are paid for each user."), other]), 2, None),
        ("another statement with the same grammar", json!([cover, decided("体制", "担当者を増やしています。"), end]), json!([cover, decided("予算", "費用を減らしています。"), end]), 2, None),
        ("another statement in a report of two", json!([cover, other]), json!([cover, decided("Costs", "Licenses are paid for each user.")]), 2, None),
        ("another chart of the same quarters", json!([cover, quarters("Revenue by quarter", "Revenue", 11), end]), json!([cover, quarters("Sick days by quarter", "Sick days", 30), end]), 2, None),
        ("another table with one number in common", json!([cover, prices("Prices"), end]), json!([cover, staff, end]), 2, None),
        ("other metrics with one number in common", json!([cover, effect("Effect", "Found at all", "1,280"), end]), json!([cover, effect("Budget", "Licenses", "20"), end]), 2, None),
        ("other words on the cover", json!([cover, end]), json!([{"title": "Finding documents faster", "layout": "cover"}, end]), 1, Some(1)),
        // The names of the departments are most of what these charts say.
        ("another chart of the same departments", json!([cover, budget, end]), json!([cover, departments("Sick days in the departments", "Sick days", [3, 9, 4, 2, 7]), end]), 2, None),
        ("another chart of the same departments at another place", json!([cover, budget, end]), json!([cover, other, departments("Sick days in the departments", "Sick days", [3, 9, 4, 2, 7]), end]), 2, None),
        ("another name for the same values", json!([cover, budget, end]), json!([cover, other, departments("What we may spend", "Euros", [120, 80, 64, 27, 40]), end]), 2, Some(3)),
        ("the next year", json!([cover, budget, end]), json!([cover, other, departments("Next budget of the departments", "Budget", [130, 85, 60, 30, 45]), end]), 2, Some(3)),
    ] {
        let made = document(&compiled(before.clone(), "trust"), &report(before));
        let comment = json!({"id":"note","author":"Reviewer","initials":"R","timestamp":"2026-12-01T09:00:00Z","text":"Please check","x":10,"y":10});
        let noted = run(json!({"op":"add_comment","document":made,"expected_revision":0,"slide_id":format!("slide-{slide}"),"comment":comment}))["document"].clone();
        let output = run(json!({"op":"update_report","document":noted,"expected_revision":noted["revision"],"report":report(after)}));
        let found: Vec<usize> = output["document"]["deck"]["slides"].as_array().unwrap().iter().enumerate().filter(|(_, slide)| slide["review"]["comments"][0]["id"] == "note").map(|(index, _)| index + 1).collect();
        assert_eq!(found, expected.into_iter().collect::<Vec<_>>(), "{case}");
        let lost = output["issues"].as_array().unwrap().iter().any(|issue| issue["code"] == "SLIDE_REVIEW_REMOVED" && issue["message"].as_str().unwrap().contains(&format!("1 comment on slide {slide}")));
        assert_eq!(lost, expected.is_none(), "{case}: {}", output["issues"]);
    }
}

/// What somebody has set on a picture holds as long as the report says the same about that picture, however often it shows it. A chart that is marked as a
/// decoration loses that with its numbers, which is named.
#[test]
fn what_was_set_on_a_picture_or_a_chart_is_kept_or_named() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let set = |document: &Value, slide: usize, id: &Value, metadata: Value| run(json!({"op":"set_accessibility","document":document,"expected_revision":document["revision"],"slide_id":format!("slide-{slide}"),"element_id":id,"metadata":metadata}))["document"].clone();
    let update = |document: &Value, sections: Value| run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report(sections)}));
    let pictures = |document: &Value| elements(&document["deck"]["slides"][0]).into_iter().filter(|element| element["type"] == "picture").cloned().collect::<Vec<_>>();

    let steps = |count: usize| json!([{"title": "How it goes", "layout": "process", "items": (1..=count).map(|index| with(item(&format!("Step {index}"), "One short sentence."), json!({"icon": icon(40)}))).collect::<Vec<_>>()}]);
    let made = document(&compiled(steps(3), "trust"), &report(steps(3)));
    let described = set(&made, 1, &pictures(&made)[0]["id"], json!({"description":"A hand that signs"}));
    let output = update(&described, steps(4));
    assert_eq!((pictures(&output["document"]).len(), &pictures(&output["document"])[0]["alt"], codes(&output)), (4, &json!("A hand that signs"), Vec::new()));

    let growth = |last: u32| json!([{"title": "Growth", "layout": "chart", "chart": {"kind": "column", "categories": ["Q1", "Q2"], "series": [{"name": "Users", "values": [4, last]}]}}]);
    let made = document(&compiled(growth(7), "trust"), &report(growth(7)));
    let chart = elements(&made["deck"]["slides"][0]).into_iter().find(|element| element["type"] == "chart").unwrap()["id"].clone();
    let output = update(&set(&made, 1, &chart, json!({"decorative":true})), growth(8));
    let message = output["issues"].as_array().unwrap().iter().find(|issue| issue["code"] == "SLIDE_REVIEW_REMOVED").map(|issue| issue["message"].as_str().unwrap().to_owned()).unwrap_or_default();
    assert!(message.contains(&format!("the mark of {} as a decoration on slide 1", chart.as_str().unwrap())), "{message}");
}

/// The core records the headers of a table that a diagram draws. Nobody has set them, so nothing is lost when the diagram is taken out.
#[test]
fn only_headers_that_somebody_has_set_are_named_as_lost() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let catalog = run(json!({"op":"part_catalog"}));
    let data = &catalog["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "matrix/labeled").unwrap()["example"]["data"];
    let sections = json!([{"title": "Options", "layout": "diagram", "part": {"preset": "matrix/labeled", "data": data}}, {"title": "Yes", "layout": "statement", "body": ["We start in November."]}]);
    let made = document(&compiled(sections.clone(), "trust"), &report(sections.clone()));
    let (table, headers) = made["deck"]["slides"][0]["review"]["table_headers"].as_object().unwrap().iter().next().unwrap();
    assert_eq!(headers, "both");
    let set = run(json!({"op":"set_table_headers","document":made,"expected_revision":0,"slide_id":"slide-1","element_id":table,"policy":"first_row"}))["document"].clone();
    for (document, expected) in [(&made, vec![]), (&set, vec!["SLIDE_REVIEW_REMOVED"])] {
        let output = run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report(json!([sections[1]]))}));
        assert_eq!(codes(&output), expected, "{}", output["issues"]);
    }
}

/// A presentation that `data_report` makes from a file with four cities. Each number of its three charts and its table is linked to its cell.
fn bound() -> Value { bound_to("City,Sales,Cost\nTokyo,1200,700\nOsaka,800,520\nNagoya,640,410\nKobe,270,180\n") }

/// The same with the four rows of another file, which has the names of the rows in its first column.
fn bound_to(csv: &str) -> Value {
    let source = execute_request(json!({"op":"ingest","input":{"name":"cities.csv","format":"csv","base64":STANDARD.encode(csv),"attribution":{"citation":"Synthetic cities","url":"https://example.com/cities","license":"CC0"}}})).unwrap();
    let mapping = json!({"title":"Cities","period":"2026","table_index":0,"category_column":0,"value_columns":[1, 2],"row_start":0,"row_count":4,"chart_kind":"column"});
    let made = execute_request(json!({"op":"data_report","source":source,"mapping":mapping})).unwrap();
    execute_request(json!({"op":"new_document","id":"cities","deck":made["compiled"]["deck"],"sources":[source],"bindings":made["bindings"],"report":made["report"]})).unwrap()
}

/// The links of a document: the section, the names of the row and the column that the value has on its slide now, and those that its cell has in the file.
/// Each of them holds.
fn links(document: &Value) -> Vec<(usize, [String; 2], [String; 2])> {
    let table = &document["sources"][0]["tables"][0];
    let text = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    document["bindings"].as_array().unwrap().iter().map(|binding| {
        assert_eq!(binding["stale"], false, "{binding}");
        let slides = document["deck"]["slides"].as_array().unwrap();
        let section = slides.iter().position(|slide| slide["id"] == binding["slide_id"]).unwrap();
        let (element, field) = (element(&slides[section], binding["element_id"].as_str().unwrap()), binding["field"].as_str().unwrap());
        let steps: Vec<_> = field.split('/').skip(1).collect();
        let shown = match steps[..] {
            ["categories", row] => [text(&element["categories"][row.parse::<usize>().unwrap()]), "City".into()],
            ["series", column, "values", row] => [text(&element["categories"][row.parse::<usize>().unwrap()]), text(&element["series"][column.parse::<usize>().unwrap()]["name"])],
            ["rows", row, column] => {
                let header = element["rows"][0].as_array().unwrap();
                let names = header.iter().position(|name| *name == table["columns"][0]).unwrap_or(0);
                [text(&element["rows"][row.parse::<usize>().unwrap()][names]), text(&header[column.parse::<usize>().unwrap()])]
            }
            _ => panic!("{field}"),
        };
        let cell = table["locators"].as_array().unwrap().iter().enumerate().find_map(|(row, locators)| Some((row, locators.as_array().unwrap().iter().position(|locator| *locator == binding["locator"])?))).unwrap();
        (section, shown, [text(&table["rows"][cell.0][0]), text(&table["columns"][cell.1])])
    }).collect()
}

/// What the answer says about links that are gone.
fn unlinked(output: &Value) -> &str {
    let mut found = output["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "SOURCE_BINDINGS_REMOVED" && issue["severity"] == "warning").map(|issue| issue["message"].as_str().unwrap());
    (found.next().unwrap_or_default(), assert!(found.next().is_none())).0
}

/// A value of a slide that comes from a file is linked to its cell. When the slides are made anew the link goes with the value, and never to another one.
#[test]
fn the_values_of_a_changed_report_stay_linked_to_the_cells_that_they_come_from() {
    let made = bound();
    let update = |document: &Value, preset: Option<&str>, edit: &dyn Fn(&mut Value)| {
        let mut report = document["report"].clone();
        edit(&mut report);
        let mut request = json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report});
        if let Some(preset) = preset { request["design_preset"] = json!(preset); }
        execute_request(request).unwrap_or_else(|error| panic!("{preset:?}: {error}"))
    };
    let notes = |document: &Value| document["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["notes"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let all = links(&made);
    assert!(all.len() == 48 && all.iter().all(|(_, shown, cell)| shown == cell) && notes(&made).iter().all(|notes| notes.contains("Source ID: sha256:") && notes.contains("License: CC0")));
    // Another title is no reason to forget where the numbers come from.
    let titled = update(&made, None, &|report| { report["title"] = json!("Cities, second edition"); for section in [3, 6] { report["sections"][section]["title"] = json!("All cities"); } });
    assert_eq!((&titled["document"]["bindings"], &titled["document"]["sources"], notes(&titled["document"]), codes(&titled).len()), (&made["bindings"], &made["sources"], notes(&made), 0));
    assert!(execute_request(json!({"op":"export_presentation","document":titled["document"]})).is_ok());
    let undone = execute_request(json!({"op":"undo_transaction","document":titled["document"],"expected_revision":1,"receipt":titled["receipt"]})).unwrap()["document"].clone();
    assert_eq!((&undone["bindings"], &undone["sources"], &undone["report"]), (&made["bindings"], &made["sources"], &made["report"]));
    // The elements have other IDs in a design, and the slides behind a new one other numbers.
    for preset in PRESETS {
        let designed = update(&made, Some(preset), &|_| {});
        assert_eq!((links(&designed["document"]), notes(&designed["document"]), codes(&designed).len()), (all.clone(), notes(&made), 0), "{preset}");
        let longer = update(&designed["document"], None, &|report| report["sections"].as_array_mut().unwrap().insert(1, json!({"title":"In short","layout":"statement","body":["Four cities, two numbers each."]})));
        let behind: Vec<_> = all.iter().cloned().map(|(section, shown, cell)| (section + 1, shown, cell)).collect();
        assert_eq!((links(&longer["document"]), codes(&longer).len()), (behind, 0), "{preset}");
        let new = &notes(&longer["document"]);
        assert!(!new[1].contains("Source ID") && new.iter().filter(|notes| notes.contains("Source ID")).count() == 12, "{preset}");
    }

    // The rows of the first chart are sorted, its columns change places, one row is gone and one number is another.
    let sorted = update(&made, None, &|report| {
        let chart = &mut report["sections"][3]["chart"];
        chart["categories"] = json!(["Kobe", "Osaka", "Tokyo"]);
        chart["series"] = json!([{"name":"Cost","values":[180, 530, 700]}, {"name":"Sales","values":[270, 800, 1200]}]);
    });
    let left = links(&sorted["document"]);
    assert!(left.len() == 44 && left.iter().all(|(_, shown, cell)| shown == cell) && left.iter().filter(|(section, ..)| *section == 3).count() == 8, "{left:?}");
    assert_eq!(unlinked(&sorted), "4 of the 48 values that come from cells of cities.csv are not linked to them any more, for the changed report has others in their place or beside them, names them otherwise or leaves them out: record:3/column:3 in report.sections[3], record:4/column:2 in report.sections[3], record:4/column:3 in report.sections[3] and 1 more. The file itself stays in the presentation");
    // A name in another language is not in the file. The numbers beside it are.
    let translated = update(&made, Some("trust"), &|report| {
        report["sections"][4]["title"] = json!("都市ごとの値");
        report["sections"][4]["chart"]["categories"] = json!(["東京", "大阪", "名古屋", "神戸"]);
        for (row, name) in ["都市", "東京", "大阪", "名古屋", "神戸"].iter().enumerate() { report["sections"][6]["rows"][row][0] = json!(name); }
    });
    let left = links(&translated["document"]);
    let names = |section: usize| left.iter().filter(|(found, ..)| *found == section).map(|(_, shown, cell)| format!("{}={}", shown[0], cell[0])).collect::<std::collections::BTreeSet<_>>();
    for section in [4, 6] { assert_eq!(names(section), ["東京=Tokyo", "大阪=Osaka", "名古屋=Nagoya", "神戸=Kobe"].map(String::from).into(), "{section}"); }
    let told = unlinked(&translated);
    assert!(left.len() == 40 && told.starts_with("8 of the 48 values") && told.contains(": record:2/column:1 in report.sections[4], record:3/column:1 in report.sections[4], record:4/column:1 in report.sections[4] and 5 more"), "{told}");
}

/// The columns and rows of a table may stand in any order. The column with the names of the rows is no exception, and it may have another name or be gone.
#[test]
fn the_links_of_a_table_go_with_its_rows_and_columns() {
    let made = bound();
    for (columns, header, left) in [
        (vec![0, 2, 1], "City", 12), (vec![1, 0, 2], "City", 12), (vec![1, 2, 0], "City", 12), (vec![2, 1, 0], "City", 12), (vec![1, 0], "City", 8),
        (vec![0, 1, 2], "Town", 12), (vec![1, 0, 2], "Town", 12), (vec![2, 1], "City", 8), (vec![1, 2], "City", 8), (vec![2], "City", 4),
    ] {
        // As it was, with the last row first, and with a number that is not from the file.
        for (turned, changed) in [(false, false), (true, false), (true, true)] {
            let mut report = made["report"].clone();
            let mut rows: Vec<Vec<Value>> = report["sections"][6]["rows"].as_array().unwrap().iter().map(|row| columns.iter().map(|column| row[*column].clone()).collect()).collect();
            for (cell, column) in rows[0].iter_mut().zip(&columns) { if *column == 0 { *cell = json!(header); } }
            if turned { rows[1..].reverse(); }
            // The number of the third city. Without the names nothing says any more whose others stand beside it.
            let number = columns.iter().position(|column| *column != 0).unwrap();
            if changed { rows[2][number] = json!("1"); }
            report["sections"][6]["rows"] = json!(rows);
            let output = execute_request(json!({"op":"update_report","document":made,"expected_revision":0,"report":report})).unwrap();
            let document = &output["document"];
            let mut found = std::collections::BTreeSet::new();
            for binding in document["bindings"].as_array().unwrap().iter().filter(|binding| binding["slide_id"] == document["deck"]["slides"][6]["id"]) {
                let cell: Vec<usize> = binding["locator"].as_str().unwrap().split(['/', ':']).filter_map(|step| step.parse().ok()).collect();
                let (row, column) = (cell[0] - 1, columns.iter().position(|column| column + 1 == cell[1]).unwrap());
                assert_eq!(binding["field"], format!("/rows/{}/{column}", if turned { 5 - row } else { row }), "{columns:?} {header} {turned} {changed}: {binding}");
                found.insert((row, column));
            }
            let expected = if !changed { left } else if columns.contains(&0) { left - 1 } else { left - columns.len() };
            assert_eq!((found.len(), document["bindings"].as_array().unwrap().len()), (expected, 36 + expected), "{columns:?} {header} {turned} {changed}: {found:?}");
        }
    }
}

/// The names of the rows are where the first change has put them. A second one finds the rows by these, and not by the numbers in front of them.
#[test]
fn the_names_of_the_rows_are_known_after_other_changes() {
    let update = |document: &Value, rows: Value| {
        let mut report = document["report"].clone();
        report["sections"][6]["rows"] = rows;
        execute_request(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report})).unwrap()["document"].clone()
    };
    let table = |document: &Value| links(document).into_iter().filter(|(section, ..)| *section == 6).map(|(_, shown, cell)| (shown, cell)).collect::<Vec<_>>();
    let ranked = update(&bound(), json!([["Rank", "City", "Sales", "Cost"], ["1", "Tokyo", "1200", "700"], ["2", "Osaka", "800", "520"], ["3", "Nagoya", "640", "410"], ["4", "Kobe", "270", "180"]]));
    assert_eq!(table(&ranked).len(), 12);
    // Osaka and Kobe change places, each with the costs that the other one had. These are not from its row of the file.
    let sorted = update(&ranked, json!([["Rank", "City", "Sales", "Cost"], ["1", "Tokyo", "1200", "700"], ["2", "Kobe", "900", "520"], ["3", "Nagoya", "640", "410"], ["4", "Osaka", "300", "180"]]));
    assert!(table(&sorted).len() == 8 && table(&sorted).iter().all(|(shown, cell)| shown == cell), "{:?}", table(&sorted));
    // Without a number of the file its names are only names.
    let others = json!([["Rank", "City", "Visitors"], ["1", "Tokyo", "5"], ["2", "Kobe", "6"], ["3", "Nagoya", "7"], ["4", "Osaka", "8"]]);
    assert_eq!([&ranked, &sorted].map(|document| table(&update(document, others.clone())).len()), [0, 0]);
    // Ranks have the figures of weeks, and they are none. Under another name weeks are still weeks.
    let weeks = bound_to("Week,Sales,Cost\n1,640,410\n2,1200,700\n3,270,180\n4,800,520\n");
    let ranks = update(&weeks, json!([["Rank", "Sales", "Cost"], ["1", "1200", "700"], ["2", "800", "520"], ["3", "640", "410"], ["4", "270", "180"]]));
    assert!(table(&ranks).iter().all(|(_, cell)| cell[1] != "Week"), "{:?}", table(&ranks));
    let named = update(&weeks, json!([["Calendar week", "Sales", "Cost"], ["2", "1200", "700"], ["4", "800", "520"], ["1", "640", "410"], ["3", "270", "180"]]));
    assert!(table(&named).len() == 12 && table(&named).iter().all(|(shown, cell)| shown[0] == cell[0]), "{:?}", table(&named));
}

/// Whoever takes a value out of the report, or puts others into it, gets no link that says where they come from.
#[test]
fn a_value_that_is_not_from_the_file_is_not_linked_to_it() {
    let made = bound();
    let update = |document: &Value, edit: &dyn Fn(&mut Value)| {
        let mut report = made["report"].clone();
        edit(&mut report);
        execute_request(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report})).unwrap()
    };
    // The second chart is gone, or another one of the same form stands in its place.
    let shorter = update(&made, &|report| { report["sections"].as_array_mut().unwrap().remove(4); });
    assert_eq!(links(&shorter["document"]).len(), 36);
    assert!(unlinked(&shorter).starts_with("12 of the 48 values") && unlinked(&shorter).contains(": record:2/column:2, record:2/column:3, record:2/column:1 and 9 more."), "{}", unlinked(&shorter));
    let other = json!({"title":"Visitors","layout":"chart","chart":{"kind":"line","categories":["Sapporo", "Sendai"],"series":[{"name":"Visitors","values":[1200, 800]}]}});
    let replaced = update(&made, &|report| report["sections"][4] = other.clone());
    assert_eq!((links(&replaced["document"]).iter().filter(|(section, ..)| *section == 4).count(), links(&replaced["document"]).len()), (0, 36));
    assert!(!replaced["document"]["deck"]["slides"][4]["notes"].as_str().unwrap().contains("Source ID"));
    // The same cities say nothing about where other numbers come from. One number of the file is enough to name it.
    let cities = ["Tokyo", "Osaka", "Nagoya", "Kobe"];
    for (first, left) in [(1, 0), (1200, 5)] {
        let chart = json!({"title":"Visitors","layout":"chart","chart":{"kind":"line","categories":cities,"series":[{"name":"Sales","values":[first, 2, 3, 4]}]}});
        let table = json!({"title":"Visitors","layout":"table","rows":[["City", "Sales"], [cities[0], first.to_string()], [cities[1], "2"], [cities[2], "3"], [cities[3], "4"]]});
        for (section, other) in [(4, chart), (6, table)] {
            let replaced = update(&made, &|report| report["sections"][section] = other.clone());
            let kept = links(&replaced["document"]);
            assert_eq!((kept.iter().filter(|(found, ..)| *found == section).count(), kept.len()), (left, 36 + left), "{section}: {first}");
            assert_eq!(replaced["document"]["deck"]["slides"][section]["notes"].as_str().unwrap().contains("Source ID"), left > 0, "{section}: {first}");
        }
    }
    // All links are gone. The file stays, and so does one that nothing was linked to.
    let without = update(&made, &|report| report["sections"].as_array_mut().unwrap().retain(|section| section["layout"] == "statement"));
    assert_eq!((&without["document"]["bindings"], &without["document"]["sources"]), (&json!([]), &made["sources"]));
    let attached = execute_request(json!({"op":"new_document","id":"attached","deck":made["deck"],"sources":made["sources"],"report":made["report"]})).unwrap();
    let again = update(&attached, &|report| report["title"] = json!("Again"));
    assert_eq!((&again["document"]["sources"], &again["document"]["bindings"], codes(&again).len()), (&made["sources"], &json!([]), 0));
    // Somebody changed a number on the slide, so its link did not hold any more. The report still has the number of the file.
    let mut chart = element(&made["deck"]["slides"][3], "data-chart").clone();
    chart["series"][0]["values"][0] = json!(1);
    let transaction = json!({"expected_revision":0,"expected_hash":made["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/3/elements/{}", made["deck"]["slides"][3]["elements"].as_array().unwrap().iter().position(|element| element["id"] == "data-chart").unwrap()),"value":chart}]});
    let edited = execute_request(json!({"op":"transaction","document":made,"transaction":transaction})).unwrap()["document"].clone();
    assert_eq!(edited["bindings"].as_array().unwrap().iter().filter(|binding| binding["stale"] == true).count(), 1);
    let back = update(&edited, &|_| {});
    assert_eq!((&back["document"]["bindings"], unlinked(&back)), (&made["bindings"], ""));
}

/// A report without a design is made for pages of 1280 x 720 pixels. Its presentation may have others by now, and a master for its notes.
#[test]
fn a_report_without_a_design_is_made_anew_for_the_page_of_its_presentation() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let sections = json!([
        {"title": "Search at work", "layout": "cover", "body": ["A plan for one year"]},
        {"title": "The effect", "layout": "metrics", "metrics": [{"label": "Found at all", "value": "87%"}, {"label": "Users", "value": "1,280"}]},
        {"title": "Two ways", "layout": "columns", "body": ["Search everywhere", "Search in one place"]},
        {"title": "The numbers", "layout": "table", "rows": [["Team", "Hours"], ["Sales", "12"], ["Support", "18"]]},
        {"title": "The hours", "layout": "chart", "chart": {"kind": "column", "categories": ["Sales", "Support"], "series": [{"name": "Hours", "values": [12, 18]}]}},
        {"title": "The steps", "layout": "process", "body": ["Collect", "Sort", "Publish"]},
        {"title": "Yes", "layout": "statement", "body": ["We start in November."]}
    ]);
    let input = report(sections.clone());
    let made = document(&run(json!({"op":"compile","report":input})), &input);
    let resized = |width: u32, height: u32, mode: &str| run(json!({"op":"resize_canvas","document":made,"expected_revision":0,"width":width,"height":height,"mode":mode}))["document"].clone();
    let update = |document: &Value| run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":document["report"]}))["document"].clone();
    let size = |document: &Value| (document["deck"]["width"].as_u64().unwrap(), document["deck"]["height"].as_u64().unwrap());
    // The same report on the same page gives the slides that are there.
    for (width, height) in [(1280, 720), (960, 540), (1280, 960), (1600, 900)] {
        let before = resized(width, height, "scale");
        let after = update(&before);
        assert_eq!(size(&after), (u64::from(width), u64::from(height)));
        assert_eq!(after["deck"]["slides"], before["deck"]["slides"], "{width}x{height}");
    }
    // On a very large page the title of the cover stops at the largest size of a text.
    let large = update(&resized(2560, 1440, "keep"));
    assert_eq!((size(&large), &element(&large["deck"]["slides"][0], "title")["font_size"], &element(&large["deck"]["slides"][1], "title")["font_size"], &element(&large["deck"]["slides"][0], "field")["width"]), ((2560, 1440), &json!(120.0), &json!(84.0), &json!(2560.0)));

    let theme = run(json!({"op":"design_defaults"}))["theme"].clone();
    let notes = json!({"width":720,"height":960,"notes_master":{"name":"Notes","background":"@lt1","theme":theme,"elements":[]}});
    let noted = run(json!({"op":"update_auxiliary_design","document":made,"expected_revision":0,"design":notes}))["document"].clone();
    assert!(noted["deck"]["auxiliary_design"].is_object() && update(&noted)["deck"]["auxiliary_design"] == noted["deck"]["auxiliary_design"]);
}

#[test]
fn the_body_of_a_closing_slide_stands_between_its_title_and_the_next_steps() {
    for preset in PRESETS {
        let output = compiled(json!([{"title": "Decide on the trial today", "layout": "closing", "body": ["With a decision in September we start in November."],
            "items": [{"label": "Teams", "detail": "Choose two.", "date": "by Sep 10"}, {"label": "Budget", "detail": "Set the limit.", "date": "by Sep 17"}]}]), preset);
        let slide = &output["deck"]["slides"][0];
        let [title, body, step] = ["Decide on the trial today", "With a decision in September", "Teams"].map(|words| {
            let found: Vec<&Value> = elements(slide).into_iter().filter(|element| element["text"].as_str().is_some_and(|text| text.split_whitespace().collect::<Vec<_>>().join(" ").contains(words))).collect();
            assert_eq!(found.len(), 1, "{preset} {words}");
            (found[0]["y"].as_f64().unwrap(), found[0]["font_size"].as_f64().unwrap())
        });
        assert!(title.0 < body.0 && body.0 < step.0 && title.1 > body.1 * 1.3, "{preset} {title:?} {body:?} {step:?}");
    }
}

#[test]
fn a_report_without_the_new_fields_reads_and_writes_as_before() {
    let old = json!({"title": "T", "subtitle": "", "period": "", "source": "S", "sections": [{"title": "A", "layout": "metrics", "body": [], "metrics": [{"label": "L", "value": "1"}], "rows": []}]});
    let read: ReportInput = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), old);
    assert!(execute_request(json!({"op":"compile","report":old})).unwrap().get("parts").is_none());
}

#[test]
fn a_composed_table_can_be_about_one_column() {
    let compose = |highlight: Value| {
        let document = execute_request(json!({"op":"create_presentation","id":"table","title":"Table","setup":{"design_preset":"trust"}})).unwrap();
        execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{"op":"compose_slide","slide_id":document["deck"]["slides"][0]["id"],"id":"t",
            "spec":{"title":"Options","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"table","rows":[["","A","B"],["Cost","1","2"]],"highlight":highlight}}}}]}))
    };
    let slide = compose(json!(2)).unwrap()["document"]["deck"]["slides"][0].clone();
    let fill = |row: u64, column: u64| element(&slide, "t-primary")["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == row && cell["column"] == column).unwrap()["style"].get("fill").cloned().unwrap_or(Value::Null);
    assert_eq!([fill(0, 1), fill(0, 2), fill(1, 1), fill(1, 2)], [json!("@lt1"), Value::Null, Value::Null, json!("@lt2")]);
    for column in [0, 3] { assert!(compose(json!(column)).unwrap_err().to_string().contains(&format!("table highlight {column} is not one of the columns behind the first"))); }
}

/// What a review of the first slide finds, except what depends on the fonts of a computer.
fn found(output: &Value) -> Vec<String> {
    let document = document(output, &report(sections()));
    execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}})).unwrap()["findings"].as_array().unwrap().iter()
        .map(|finding| finding["code"].as_str().unwrap().to_owned()).filter(|code| code != "FONT_FALLBACK" && code != "CHART_PREVIEW").collect()
}

/// Two strings stand below the title of the last slide. Three or four are points of their own.
#[test]
fn a_closing_slide_has_room_for_four_points() {
    let points = ["Decide in the next meeting", "Ask the service desk", "Choose two teams", "Start in April"];
    for preset in PRESETS {
        for count in 2..=4 {
            let output = compiled(json!([{"title": "Next", "layout": "closing", "body": &points[..count]}]), preset);
            let slide = &output["deck"]["slides"][0];
            assert!(codes(&output).is_empty() && found(&output).is_empty(), "{preset} {count}: {:?} {:?}", output["issues"], found(&output));
            for point in &points[..count] { assert!(words(slide).replace('\n', " ").contains(point), "{preset} {count}: {}", words(slide)); }
            assert_eq!(ids(slide).iter().filter(|id| id.starts_with("s1-action-") && id.len() == "s1-action-1".len()).count(), if count > 2 { count } else { 0 }, "{preset} {count}: {:?}", ids(slide));
        }
    }
    // A divider has the two lines and no more, and says so.
    let error = refusal(json!({"title": "Part one", "layout": "section", "body": &points[..3]}));
    assert!(error.contains("report.sections[0].body has more than the two lines that stand below the title"), "{error}");
}

/// Steps and tiles that composing sets have no gaps and no margins that a review would complain about, also where their texts are not equally long.
#[test]
fn a_review_has_nothing_to_say_about_composed_entries() {
    let entries = |details: &[&str]| details.iter().enumerate().map(|(index, detail)| item(&format!("Step {}", index + 1), detail)).collect::<Vec<_>>();
    let uneven = ["Name a contact.", "Choose the teams, and write down the period and who answers for it.", "Try it.", "Collect the results, with what went well and what has to change in each of the teams.", "Go on."];
    let metric = |label: &str, value: &str, detail: &str| json!({"label": label, "value": value, "detail": detail});
    for preset in PRESETS {
        for section in [
            json!({"title": "Five steps", "layout": "process", "items": entries(&uneven)}),
            json!({"title": "Four steps", "layout": "process", "items": entries(&["Name a contact.", "Choose the teams.", "Try it.", "Go on."])}),
            json!({"title": "The effect", "layout": "metrics", "metrics": [metric("Time per search", "4.2 min", "9.8 min before"), metric("Found at all", "87%", "of 100 tasks"), metric("Rating", "4.1", "of five")]}),
            json!({"title": "Costs", "layout": "table", "rows": [["", "Present contract (without tax)", "Next contract (without tax)", "Difference (each year, without tax)"], ["Fees", "12,345,678", "9,876,543", "-2,469,135"], ["Support", "1,234,567", "987,654", "-246,913"]]}),
        ] {
            let output = compiled(json!([section]), preset);
            assert!(codes(&output).is_empty() && found(&output).is_empty(), "{preset} {}: {:?} {:?}", section["title"], output["issues"], found(&output));
        }
    }
}

/// One of five entries may say nothing or much more than the others.
#[test]
fn five_entries_need_not_be_equally_long() {
    let short = "One short sentence says why.";
    for preset in PRESETS {
        for odd in ["", "This entry alone has a longer explanation, with the reason, the way to get there and the name of the team that does it."] {
            let entries: Vec<Value> = (1..=5).map(|index| item(&format!("Point {index}"), if index == 3 { odd } else { short })).collect();
            let output = compiled(json!([{"title": "Five wishes", "layout": "columns", "items": entries}]), preset);
            let said = words(&output["deck"]["slides"][0]).replace('\n', " ");
            assert!(codes(&output).is_empty() && said.contains(odd) && said.matches(short).count() == 4, "{preset}: {:?} {said}", output["issues"]);
        }
    }
}

/// The names of many parts need more room than the pie. None of them gets lost.
#[test]
fn a_pie_with_many_parts_keeps_their_names() {
    let names = ["North", "South", "East", "West", "Coast", "Islands", "Hills", "Lakes", "Woods", "Plains", "Valley", "Harbor"];
    for preset in PRESETS {
        for (count, more) in [(9, ""), (12, ""), (12, " (all branches of the region)")] {
            let categories: Vec<String> = names[..count].iter().map(|name| format!("{name}{more}")).collect();
            let output = compiled(json!([{"title": "Where the orders come from", "layout": "chart", "chart": {"kind": "pie", "categories": categories, "series": [{"name": "Orders", "values": (0..count).map(|index| 40 - 3 * index).collect::<Vec<_>>()}]}, "items": items(2, "A finding in one sentence.")}]), preset);
            let chart = elements(&output["deck"]["slides"][0]).into_iter().find(|element| element["type"] == "chart").unwrap();
            assert_ne!(chart["options"]["legend"], "hidden", "{preset} {count}");
            let preview = execute_request(json!({"op":"render_element_preview","element":chart,"theme":output["deck"]["design"]["theme"]})).unwrap();
            for name in &names[..count] { assert!(preview["svg"].as_str().unwrap().contains(name), "{preset} {count}{more}: {name}"); }
            assert!(!preview["warnings"].as_array().unwrap().iter().any(|warning| warning["code"].as_str().unwrap().starts_with("CHART_LEGEND")), "{preset} {count}{more}: {}", preview["warnings"]);
        }
    }
}

/// Slides that open, divide or end a deck have no line at their foot, so their source is named among the fields that are not shown.
#[test]
fn a_source_that_no_line_shows_is_named() {
    for (section, shown) in [
        (json!({"title": "Search at work", "layout": "cover", "source": "Survey 2026"}), false),
        (json!({"title": "Today", "layout": "section", "source": "Survey 2026"}), false),
        (json!({"title": "Thank you", "layout": "closing", "body": ["Questions are welcome"], "source": "Survey 2026"}), false),
        (json!({"title": "Next steps", "layout": "closing", "items": items(2, "Choose two."), "source": "Survey 2026"}), true),
        (json!({"title": "Yes", "layout": "statement", "body": ["Yes"], "source": "Survey 2026"}), true),
    ] {
        let output = compiled(json!([section]), "trust");
        let slide = &output["deck"]["slides"][0];
        assert_eq!((words(slide).contains("Source: Survey 2026"), codes(&output)), (shown, if shown { vec![] } else { vec!["SECTION_FIELD_UNUSED"] }), "{section}");
        assert!(slide["notes"].as_str().unwrap().ends_with("Source: Survey 2026"), "{section}");
        if !shown { assert!(output["issues"].as_array().unwrap().iter().any(|issue| issue["message"].as_str().unwrap().contains("report.sections[0].source is not on the slide")), "{section}"); }
    }
}

/// A line that names itself needs no second name, and a word that only begins like one is not one.
#[test]
fn the_foot_names_a_source_once() {
    for (source, expected) in [
        ("資料：情報部門", "資料：情報部門"), ("参考：公開資料", "参考：公開資料"), ("出典 利用者調査", "出典 利用者調査"), ("【資料】社内調査", "【資料】社内調査"), ("Source: the survey", "Source: the survey"),
        ("資料室の調査（2026年）", "出典: 資料室の調査（2026年）"), ("参考になる調査", "出典: 参考になる調査"),
    ] {
        let output = compiled(json!([{"title": "結論", "layout": "statement", "body": ["はい"], "source": source}]), "trust");
        assert_eq!(element(&output["deck"]["slides"][0], "s1-footer")["text"], expected);
    }
    let output = compiled(json!([{"title": "Conclusion", "layout": "statement", "body": ["Yes"], "source": "Source material by the team"}]), "trust");
    assert_eq!(element(&output["deck"]["slides"][0], "s1-footer")["text"], "Source: Source material by the team");
    // Without a source of its own a slide has the title of the report there, which may have two lines on the cover.
    let mut input = report(json!([{"title": "Conclusion", "layout": "statement", "body": ["Yes"]}]));
    input.title = "Search at work\nPlan for 2027".into();
    let output = serde_json::to_value(compile_report_with(&input, &CompileOptions { design_preset: Some("trust".into()) }).unwrap()).unwrap();
    assert_eq!(element(&output["deck"]["slides"][0], "s1-footer")["text"], "Search at work Plan for 2027");
}

/// A long line at the foot is smaller than usual and says its language. Another design sets it as a report of that design has it.
#[test]
fn a_long_line_at_the_foot_keeps_its_language_in_another_design() {
    let mut input = report(json!([{"title": "Reasons", "layout": "columns", "items": items(2, "One short sentence says why.")}]));
    input.title = "アクセスより担当者の承認を見直す満足度より監査から売上から担当の品質から決める、部門が復旧する、資料に記録する、契約より".into();
    let composed = |preset: &str| compile_report_with(&input, &CompileOptions { design_preset: Some(preset.into()) }).map(|output| serde_json::to_value(output).unwrap()["deck"].clone()).map_err(|error| error.to_string());
    let foot = |deck: &Value| { let line = element(&deck["slides"][0], "s1-footer"); json!([line["font_size"], line["format"]["paragraphs"]]) };
    let start = composed("trust").unwrap();
    let run = &foot(&start)[1][0]["runs"][0]["style"];
    assert_eq!((&run["font_size"], &run["language"]), (&json!(16.0), &json!("ja-JP")));
    for preset in PRESETS {
        let next = execute_request(json!({"op":"apply_design_preset","deck":start,"preset_id":preset,"parts":[],"include_warnings":true})).unwrap();
        match composed(preset) {
            Ok(deck) => assert_eq!(foot(&next["deck"]), foot(&deck), "{preset}"),
            // The foot of this design has too little room for the line, which a change of design tells.
            Err(error) => {
                assert!(preset == "minimal" && error.contains("report.title does not fit the foot of the slides"), "{preset}: {error}");
                assert!(next["warnings"].as_array().unwrap().iter().any(|warning| warning["code"] == "PRESET_TEXT_OVERFLOW" && warning["element_id"] == "s1-footer"), "{}", next["warnings"]);
            }
        }
    }
}

#[test]
fn a_refusal_says_what_is_wrong_and_where() {
    let cover = json!({"title": "Search at work", "layout": "cover", "body": ["W".repeat(230)]});
    let part = |preset: &str| json!({"title": "A diagram", "layout": "diagram", "part": {"preset": preset, "data": {"kind": "items", "items": [{"label": "A"}]}}});
    for (section, expected) in [
        (cover, "report.period and report.sections[0].body do not fit the date line of the trust cover; shorten them"),
        (part("no/such"), "report.sections[0]: unknown part variant in preset \"no/such\"; part_catalog lists the preset IDs"),
        (part("matrix/such"), "matrix has matrix/balanced"),
        (json!({"title": "Agenda", "layout": "agenda", "items": items(8, "")}), "report.sections[0].items: an agenda section takes 2-7 items"),
    ] {
        let error = refusal(section.clone());
        assert!(error.contains(expected) && !error.contains("Unsupported"), "{section}\n{error}");
    }
}
