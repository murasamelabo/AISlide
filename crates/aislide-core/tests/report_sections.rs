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

/// The slides that a changed report makes have the IDs of others. The receipt keeps that beyond the answer, for a session can be recovered: an undo, a redo and
/// the check of a recovered history go by it, and an edit by hand says nothing of the kind.
#[test]
fn the_receipt_of_a_changed_report_tells_that_the_slides_were_made_anew() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let page = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
    let [costs, training, background] = [page("Costs", "Licenses are paid for each user."), page("Training", "Two short lessons show the new form."), page("Background", "The old tool ends in June.")];
    let made = document(&compiled(json!([costs, training]), "trust"), &report(json!([costs, training])));
    let update = |options: Value| run(with(json!({"op":"update_report","document":made,"expected_revision":0,"report":report(json!([background, costs]))}), options));
    let undo = |document: &Value, receipt: &Value| run(json!({"op":"undo_transaction","document":document,"expected_revision":document["revision"],"receipt":receipt}));
    let checked = |document: &Value, [past, future]: [Vec<&Value>; 2]| execute_request(json!({"op":"verify_session_recovery","envelope":{"format":"aislide.session","version":2,"capacity_profile":"large","document":document,"past":past,"future":future,"history_boundary":null}}));

    let told = update(json!({"successors": true}));
    let successors = told["successors"].as_object().unwrap();
    assert!(successors["slide-1"]["slide_id"] == "slide-2" && successors["slide-2"].is_null());
    // The receipt leads back, and so do its names. What is on no slide any more has none.
    let names = told["receipt"]["remade"]["names"].as_object().unwrap();
    assert_eq!((names.len(), &names["slide-2"]["slide_id"]), (1, &json!("slide-1")));
    let [there, back] = [&successors["slide-1"], &names["slide-2"]].map(|names| names["elements"].as_object().unwrap());
    assert!(!there.is_empty() && there.len() == back.len() && there.iter().all(|(id, now)| back[now.as_str().unwrap()] == *id));

    let undone = undo(&told["document"], &told["receipt"]);
    assert_eq!((&undone["document"]["hash"], &undone["receipt"]["remade"]["names"]), (&made["hash"], &json!({"slide-1": successors["slide-1"]})));
    let redone = undo(&undone["document"], &undone["receipt"]);
    assert_eq!((&redone["document"]["hash"], &redone["receipt"]["remade"]), (&told["document"]["hash"], &told["receipt"]["remade"]));
    for (document, histories) in [(&told["document"], [vec![&told["receipt"]], Vec::new()]), (&undone["document"], [Vec::new(), vec![&undone["receipt"]]])] {
        let sent = json!(histories);
        let envelope = checked(document, histories).unwrap();
        assert_eq!(json!([envelope["past"], envelope["future"]]), sent);
    }
    let mut other = told["receipt"].clone();
    other["remade"]["names"]["slide-2"]["slide_id"] = json!("x".repeat(81));
    assert!(checked(&told["document"], [vec![&other], Vec::new()]).is_err());

    // Nobody has asked for the names here.
    let quiet = update(json!({}));
    assert_eq!((quiet.get("successors"), &quiet["receipt"]["remade"]), (None, &json!({})));
    assert_eq!(undo(&quiet["document"], &quiet["receipt"])["receipt"]["remade"], json!({}));
    let edit = run(json!({"op":"transaction","document":made,"transaction":{"expected_revision":0,"expected_hash":made["hash"],"operations":[{"op":"replace","path":"/deck/title","value":"Another title"}]}}));
    assert!(edit["receipt"].get("remade").is_none() && undo(&edit["document"], &edit["receipt"])["receipt"].get("remade").is_none());
}

/// A caller can give a report to any slides. What the report
/// has not made is not replaced, and nothing goes to the slide of another section.
#[test]
fn only_the_slides_of_the_report_are_made_anew() {
    let made = bound();
    let slides = made["deck"]["slides"].as_array().unwrap();
    let update = |slides: Vec<Value>| {
        let document = execute_request(json!({"op":"new_document","id":"cities","deck":with(made["deck"].clone(), json!({"slides": slides})),"report":made["report"]})).unwrap();
        execute_request(json!({"op":"update_report","document":document,"expected_revision":0,"report":made["report"]})).map_err(|error| error.to_string())
    };
    let changed = |edit: &dyn Fn(&mut Vec<Value>)| { let mut slides = slides.clone(); edit(&mut slides); slides };
    let own = |id: &str| with(slides[1].clone(), json!({"id": id, "title": "Mine"}));
    assert!(update(slides.clone()).is_ok());
    // The last one is called as the report would call the slide of one more section.
    let next = own(&format!("slide-{}", slides.len() + 1));
    for (what, slides) in [
        ("added in front", changed(&|slides| slides.insert(0, own("mine")))), ("added at the end", changed(&|slides| slides.push(next.clone()))), ("moved", changed(&|slides| slides.swap(3, 4))),
        ("removed", changed(&|slides| { slides.pop(); })), ("replaced", changed(&|slides| slides[2] = own("mine"))),
    ] {
        let error = update(slides).unwrap_err();
        assert!(error.contains("its slides were added, moved or removed since"), "{what}: {error}");
    }
    // The same is true when a transaction has changed the sections of the report alone.
    let section = json!({"title": "Yes", "layout": "statement", "body": ["We start in November."]});
    for operation in [json!({"op":"add","path":"/report/sections/-","value":section}), json!({"op":"remove","path":"/report/sections/1"})] {
        let changed = execute_request(json!({"op":"transaction","document":made,"transaction":{"expected_revision":0,"expected_hash":made["hash"],"operations":[operation]}})).unwrap()["document"].clone();
        let error = execute_request(json!({"op":"update_report","document":changed,"expected_revision":1,"report":changed["report"]})).unwrap_err().to_string();
        assert!(error.contains("or the sections of its report alone, which ends the link between them"), "{operation}: {error}");
    }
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
    let edit = |operations: Value| run(json!({"op":"edit_slides","document":made,"expected_revision":0,"operations":operations})).unwrap()["document"].clone();
    for operations in [
        json!([{"op":"insert","id":"extra","title":"Extra"}]), json!([{"op":"remove","slide_id":"slide-2"}, {"op":"insert","id":"slide-2","title":"Own"}]), json!([{"op":"rename","slide_id":"slide-1","title":"Own"}, {"op":"move","slide_id":"slide-2","index":0}]),
    ] {
        let changed = edit(operations);
        assert!(changed["report"].is_null() && update(&changed, None).unwrap_err().contains("or its slides were added, moved or removed since"));
    }
    // Another name leaves the slides of the report where they are, and a report made anew gives them its own ones.
    let renamed = edit(json!([{"op":"rename","slide_id":"slide-2","title":"Own"}]));
    assert_eq!((&renamed["deck"]["slides"][1]["title"], &renamed["report"]), (&json!("Own"), &made["report"]));
    assert_eq!(update(&renamed, None).unwrap()["document"]["deck"], made["deck"]);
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

/// A report names the pictures that its slides show. One that an edit takes from the last of them is in the report itself then: with the name of a picture that
/// is nowhere nobody could change the report any more.
#[test]
fn a_report_holds_a_picture_that_no_slide_shows_any_more() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let (photo, other) = (picture(320, 180), picture(160, 90));
    let page = |title: &str| json!({"title": title, "layout": "image", "image": with(photo.clone(), json!({"alt": "A page"})), "body": ["Results"]});
    let sections = json!([page("The page"), page("The page again"), {"title": "The point", "layout": "statement", "body": ["One place."]}]);
    let made = document(&compiled(sections.clone(), "public"), &report(sections));
    let edit = |document: &Value, operations: Value| run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}}));
    let undo = |output: &Value| run(json!({"op":"undo_transaction","document":output["document"],"expected_revision":output["document"]["revision"],"receipt":output["receipt"]}));
    let at = |slide: usize| format!("/deck/slides/{slide}/elements/{}", made["deck"]["slides"][slide]["elements"].as_array().unwrap().iter().position(|element| element["type"] == "picture").unwrap());
    let held = |document: &Value| document["report"]["sections"].as_array().unwrap().iter().filter_map(|section| section["image"]["base64"].as_str()).map(|base64| {
        assert!(base64 == photo["base64"] || base64.starts_with("aislide-media:sha256:"));
        base64 == photo["base64"]
    }).collect::<Vec<_>>();

    // Another slide still shows it.
    let one = edit(&made, json!([{"op":"remove","path":at(0)}]))["document"].clone();
    assert_eq!((held(&made), &one["report"]), (vec![false, false], &made["report"]));
    for operation in [json!({"op":"remove","path":at(1)}), json!({"op":"replace","path":format!("{}/base64", at(1)),"value":other["base64"]})] {
        let none = edit(&one, json!([operation]));
        let document = &none["document"];
        assert_eq!(held(document), [true, false], "the first place that names it holds it");
        let undone = undo(&none);
        assert_eq!((&undone["document"]["hash"], &undo(&undone)["document"]["hash"]), (&one["hash"], &document["hash"]));
        // The report as the document has it, and as somebody has read it before.
        for known in [&document["report"], &made["report"]] {
            let mut report = known.clone();
            report["sections"][2]["body"] = json!(["Two places."]);
            let updated = run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report}))["document"].clone();
            assert_eq!(held(&updated), [false, false]);
            for slide in [0, 1] { assert_eq!(updated.pointer(&at(slide)).unwrap()["base64"], photo["base64"]); }
        }
        // It goes on to the other place when the first one is taken out, and is only named again when a slide shows it.
        assert_eq!(held(&edit(document, json!([{"op":"remove","path":"/report/sections/0"}]))["document"]), [true]);
        assert_eq!(held(&edit(document, json!([{"op":"add","path":"/deck/slides/2/elements/-","value":made.pointer(&at(1)).unwrap()}]))["document"]), [false, false]);
    }
    let mut unknown = made["report"].clone();
    unknown["sections"][1]["image"]["base64"] = json!(format!("aislide-media:sha256:{}", "0".repeat(64)));
    let error = execute_request(json!({"op":"update_report","document":made,"expected_revision":0,"report":unknown})).unwrap_err().to_string();
    assert!(error.contains("report.sections[1].image.base64 names a picture that neither the slides nor the report of this presentation have; give the picture itself, or take it out of the report"), "{error}");
}

/// No edit fails for want of room for a picture that no slide shows any more. The report has only its name then, and says so when it is changed.
#[test]
fn a_picture_that_only_the_report_has_leaves_the_room_to_the_slides() {
    let run = |request: Value| execute_request(with(request, json!({"capacity_profile": "legacy"}))).map_err(|error| error.to_string());
    let [photo, other] = [(560, 500), (500, 560)].map(|(width, height)| noise(width, height));
    let sections = |photo: &Value| json!([{"title": "The page", "layout": "image", "image": with(photo.clone(), json!({"alt": "Noise"}))}]);
    let made = run(json!({"op":"new_document","id":"report","deck":compiled(sections(&photo), "trust")["deck"],"report":report(sections(&photo)),"parts":[]})).unwrap();
    let place = made["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element| element["type"] == "picture").unwrap();
    let edit = |document: &Value, operation: Value| run(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[operation]}})).unwrap();
    let held = |document: &Value| document["report"]["sections"][0]["image"]["base64"] == photo["base64"];
    let element = with(made["deck"]["slides"][0]["elements"][place].clone(), other.clone());

    let replaced = edit(&made, json!({"op":"replace","path":format!("/deck/slides/0/elements/{place}"),"value":element}))["document"].clone();
    let removed = edit(&made, json!({"op":"remove","path":format!("/deck/slides/0/elements/{place}")}));
    let added = edit(&removed["document"], json!({"op":"add","path":"/deck/slides/0/elements/-","value":element}))["document"].clone();
    assert_eq!([&made, &replaced, &removed["document"], &added].map(held), [false, false, true, false]);
    assert_eq!([&replaced, &added].map(|document| &document["report"]), [&made["report"]; 2]);
    let taken_back = run(json!({"op":"undo_transaction","document":removed["document"],"expected_revision":1,"receipt":removed["receipt"]})).unwrap();
    assert_eq!(taken_back["document"]["hash"], made["hash"]);
    let update = |document: &Value, report: Value| run(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report}));
    let error = update(&added, added["report"].clone()).unwrap_err();
    assert!(error.contains("report.sections[0].image.base64 names a picture that neither the slides nor the report of this presentation have"), "{error}");
    assert!(update(&added, json!(report(sections(&photo)))).is_ok() && update(&removed["document"], removed["document"]["report"].clone()).is_ok());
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
    assert!(output["issues"].as_array().unwrap().iter().any(|issue| issue["message"].as_str().unwrap().contains(&format!("the description of {} on slide 2 (\"What the table shows\"); set again", of(&made, 1, "table")))), "{}", output["issues"]);
    // In another design a chart has another ID, and it is the only one of its slide.
    let other = update(&noted, &sections, Some("stylish"));
    assert_eq!(review(&other["document"], 2)["accessibility"][of(&other["document"], 2, "chart")]["description"], "What the chart shows");
    // Two slides less take their comments with them.
    let shorter = json!([sections[0], sections[1], sections[2]]);
    let output = update(&noted, &shorter, None);
    let set = [format!("the description of {} on slide 4 (\"What the picture shows\")", of(&made, 3, "picture")), "the reading order on slide 4".to_owned()];
    assert_eq!(named(&output, "SLIDE_REVIEW_REMOVED"), [["1 comment on slide 4 \"The page\"", "1 comment on slide 5 \"Yes\""].map(str::to_owned), set].concat());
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

/// A presentation of these sections with a comment on each of its slides, `on-1` on the first one.
fn commented(sections: &Value) -> Value {
    let mut output = compiled(sections.clone(), "trust");
    for (index, slide) in output["deck"]["slides"].as_array_mut().unwrap().iter_mut().enumerate() {
        slide["review"]["comments"] = json!([{"id":format!("on-{}", index + 1),"author":"Reviewer","initials":"R","timestamp":"2026-12-01T09:00:00Z","text":"Please check","x":10,"y":10}]);
    }
    document(&output, &report(sections.clone()))
}

/// What the answer names with this code, one by one: comments that went along to another title, or what has no place any more.
fn named(output: &Value, code: &str) -> Vec<String> {
    let messages: Vec<&str> = output["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == code).map(|issue| issue["message"].as_str().unwrap()).collect();
    assert!(messages.len() < 2, "{messages:?}");
    messages.iter().flat_map(|message| message.split_once(": ").unwrap().1.rsplit_once("; ").unwrap().0.split(", ").map(str::to_owned)).collect()
}

/// Reports as people change them: a month later, with one subject more or less, in another order, in better words or in another language. Each comment goes to where
/// the subject of its slide is by now. Where the report has left the subject out, the comment is gone and named, also when another subject has got the title, the
/// place, the sentence, the numbers or the names of the first one. A comment on a slide about something else is worse than one that somebody has to write again.
#[test]
fn each_comment_of_a_changed_report_is_on_its_subject_or_named() {
    let cover = |title: &str| json!({"title": title, "layout": "cover"});
    let divider = |title: &str| json!({"title": title, "layout": "section"});
    let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
    let table = |title: &str, rows: Value| json!({"title": title, "layout": "table", "rows": rows});
    let cards = |title: &str, entries: &[[&str; 2]]| json!({"title": title, "layout": "columns", "items": entries.iter().map(|[label, detail]| item(label, detail)).collect::<Vec<_>>()});
    let tiles = |title: &str, entries: &[[&str; 2]]| json!({"title": title, "layout": "metrics", "metrics": entries.iter().map(|[label, value]| json!({"label": label, "value": value})).collect::<Vec<_>>()});
    let chart = |title: &str, names: [&str; 3], series: &[(&str, [u32; 3])]| {
        let series: Vec<Value> = series.iter().map(|(name, values)| json!({"name": name, "values": values})).collect();
        json!({"title": title, "layout": "chart", "chart": {"kind": "column", "categories": names, "series": series}})
    };
    let page = |title: &str, text: &str| json!({"title": title, "layout": "image", "image": with(picture(320, 180), json!({"alt": "配管が並んでいる"})), "body": [text]});
    let shop = |title: &str, visitors: &str, staff: &str| tiles(title, &[["来店者数", visitors], ["従業員", staff]]);
    let country = |sales: &str, customers: &str, staff: &str| tiles("Numbers", &[["Revenue", sales], ["Customers", customers], ["Employees", staff]]);
    let stock = |title: &str, first: [&str; 3], second: [&str; 3]| table(title, json!([["製品", "8月", "9月", "10月"], ["冷蔵庫", first[0], first[1], first[2]], ["洗濯機", second[0], second[1], second[2]]]));
    let costs = |title: &str, setup: &str| table(title, json!([["Item", "First year"], ["Licenses", "18,000"], ["Setup", setup], ["Training", "6,000"]]));
    let person = |name: &str, role: &str, before: &str, topic: &str| cards(name, &[["Role", role], ["Before", before], ["Ask about", topic]]);
    let mechanic = person("Piet de Vries", "Service and spare parts", "Mechanic at a customer", "Delivery times");
    let printer = cards("事例 1", &[["会社", "従業員 80 名の印刷会社です。"], ["困りごと", "見積もりに 2 日かかっていました。"], ["結果", "当日に返せるようになりました。"]]);
    let market = |title: &str, problem: &str| cards(title, &[["会社", "店舗が 12 ある食品スーパーです。"], ["困りごと", problem], ["結果", "廃棄が 3 割減りました。"]]);
    let hospital = |title: &str, result: &str| cards(title, &[["会社", "病床が 200 の病院です。"], ["困りごと", "薬の在庫が合いませんでした。"], ["結果", result]]);
    let (first, last, parking) = (cover("報告"), say("お願い", "ご意見は総務部へお寄せください。"), say("お知らせ", "来客用の駐車場が工事で使えません。"));
    let (dates, thanks) = (say("Dates", "We start in May and end in July."), say("Thank you", "Questions go to the project office."));
    let list = |title: &str, layout: &str, names: [&str; 3]| json!({"title": title, "layout": layout, "items": names.map(|name| json!({"label": name}))});
    let (rules, today) = (["Lock the door", "Close the windows", "Take the key"], ["Rules", "Prices", "Questions"]);
    let tasks = |title: &str, rows: &[[&str; 4]]| table(title, json!([&[["Phase", "Task", "Owner", "Days"]], rows].concat()));
    let opening = [["Prepare", "Choose the hall", "Abe", "4"], ["Prepare", "Print the plans", "Ito", "2"], ["Build", "Put up the shelves", "Abe", "6"], ["Build", "Lay the cables", "Ueda", "3"], ["Open", "Invite the neighbours", "Ito", "1"], ["Open", "Bake the bread", "Kato", "1"]];
    let towns = |page: usize, columns: [&str; 2], rows: [[&str; 3]; 3]| table(&format!("Sales by town {page}"), json!([&[["Town", columns[0], columns[1]]], &rows[..]].concat()));
    let (old, new) = (["2025", "2026"], ["2026", "2027"]);
    // The last column has for each slide the one on which its comment must be by now, or 0 where it is gone.
    for (case, before, after, expected) in [
        ("another shop", json!([first, shop("東京店の実績", "8,200 人", "14 名"), last]), json!([first, shop("大阪店の実績", "6,900 人", "11 名"), last]), &[1, 0, 3][..]),
        ("the next month, with a shop that has closed and a new one", json!([first, shop("東京店の10月の実績", "8,200 人", "14 名"), shop("名古屋店の10月の実績", "5,100 人", "9 名"), shop("福岡店の10月の実績", "4,700 人", "8 名")]),
            json!([first, shop("名古屋店の11月の実績", "5,350 人", "10 名"), shop("福岡店の11月の実績", "4,420 人", "7 名"), shop("札幌店の11月の実績", "3,900 人", "6 名")]), &[1, 0, 2, 3]),
        ("the plans of the next month", json!([first, cards("11月の予定", &[["展示会", "大阪で 2 日間です。"], ["棚卸し", "倉庫を午後に閉めます。"]]), last]),
            json!([first, cards("12月の予定", &[["忘年会", "駅前の店を予約しました。"], ["大掃除", "机の上を片付けます。"]]), last]), &[1, 2, 3]),
        ("other months of the same measure", json!([chart("Overtime is back at the level of last year", ["January", "February", "March"], &[("Overtime in hours", [90, 96, 102])])]),
            json!([chart("Hardly any overtime in winter", ["October", "November", "December"], &[("Overtime in hours", [41, 33, 20])])]), &[1]),
        ("another chapter", json!([first, divider("売上の報告"), say("売上", "売上は 4,820 万円です。")]), json!([first, divider("採用の報告"), say("採用", "内定は 12 名です。")]), &[1, 0, 0]),
        // The slides of each chapter are called as those of the others are.
        ("a chapter in front", json!([first, divider("採用"), say("課題", "応募から面接までに二週間かかる。"), say("対策", "面接の枠を先に決めておきます。"), divider("教育"), say("課題", "講師が一人で休めない。"), say("対策", "録画の教材を十本用意します。")]),
            json!([first, divider("購買"), say("課題", "見積もりを三社から取る手間が大きい。"), say("対策", "定番の品は単価の契約を結びます。"), divider("採用"), say("課題", "応募から面接までに十日かかる。"), say("対策", "面接の枠を月の初めに決めておきます。"),
                divider("教育"), say("課題", "講師が一人なので休めない。"), say("対策", "録画の教材を十二本用意します。")]), &[1, 5, 6, 7, 8, 9, 10]),
        ("a number that another chapter has now", json!([divider("Austria"), country("131", "310", "15"), divider("Denmark"), country("64", "120", "7")]),
            json!([divider("Austria"), country("138", "322", "16"), divider("Denmark"), country("70", "131", "8")]), &[1, 2, 3, 4]),
        ("one of three notices less", json!([first, parking, say("お知らせ", "健康診断の結果を配りました。"), say("お知らせ", "忘年会は 12 月 18 日です。")]), json!([first, parking, say("お知らせ", "忘年会は 12 月 19 日に変わりました。")]), &[1, 2, 0, 3]),
        ("the first of the numbered ones is gone", json!([first, printer, market("事例 2", "売れ残りが多く出ていました。"), hospital("事例 3", "棚卸しが月 1 回で済みます。")]),
            json!([first, market("事例 1", "夕方に売れ残りが多く出ていました。"), hospital("事例 2", "棚卸しが月 1 回になりました。")]), &[1, 0, 2, 3]),
        ("one in front of the numbered ones", json!([first, market("事例 1", "売れ残りが多く出ていました。"), hospital("事例 2", "棚卸しが月 1 回で済みます。")]),
            json!([first, printer, market("事例 2", "夕方に売れ残りが多く出ていました。"), hospital("事例 3", "棚卸しが月 1 回になりました。")]), &[1, 3, 4]),
        ("a new slide that has the title now", json!([tiles("Results", &[["Boxes sold", "640"], ["Boxes left over", "11%"], ["Waiting time", "4 min"]])]),
            json!([tiles("Results of the pilot", &[["Boxes sold", "652"], ["Boxes left over", "11%"], ["Waiting time", "4 min"]]), chart("Results", ["Tastes good", "Too expensive", "Too small"], &[("Guests", [81, 34, 12])])]), &[1]),
        ("two short texts, each under the title of the other one", json!([say("Procurement", "Delayed by two weeks."), say("Training", "On track.")]), json!([say("Procurement", "On track."), say("Training", "Delayed by two weeks.")]), &[1, 2]),
        ("another table of the same products and months", json!([first, stock("製品別の売上（百万円）", ["412", "398", "405"], ["288", "301", "296"]), last]),
            json!([first, stock("製品別の在庫（台）", ["1,240", "1,310", "1,185"], ["860", "905", "874"]), last]), &[1, 0, 3]),
        ("another chart of the same countries and years", json!([chart("Revenue by country", ["Germany", "Austria", "Poland"], &[("2025", [410, 122, 58]), ("2026", [455, 131, 77])])]),
            json!([chart("Headcount by country", ["Germany", "Austria", "Poland"], &[("2025", [61, 14, 6]), ("2026", [64, 15, 11])])]), &[0]),
        ("the same round numbers", json!([tiles("Fees per month", &[["Children", "10 €"], ["Students", "20 €"], ["Adults", "30 €"]])]),
            json!([tiles("Discount for families", &[["Second child", "10 %"], ["Third child", "20 %"], ["Every further child", "30 %"]])]), &[0]),
        ("the same dates", json!([first, say("定例会議の開催日", "定例会議は 10/2、10/16、10/30 に開きます。"), last]), json!([first, say("経費の振り込み", "経費は 10/2、10/16、10/30 に振り込みます。"), last]), &[1, 0, 3]),
        ("a sentence that is built alike", json!([first, say("売上の見通し", "売上は前年を上回る見込みです。"), last]), json!([first, say("人員の見通し", "人員は前年を上回る見込みです。"), last]), &[1, 0, 3]),
        ("the same sentence about something else", json!([first, say("保険の手続き", "詳しくは総務部にお問い合わせください。"), say("休暇", "前の週までに申し出ます。")]),
            json!([first, say("休暇", "前の週までに申し出ます。"), say("社宅の申し込み", "詳しくは総務部にお問い合わせください。")]), &[1, 0, 2]),
        ("another person in the same role", json!([person("Anna Berg", "Head of sales in Berlin", "Ten years in our own logistics", "Contracts with public offices"), mechanic]),
            json!([person("Jonas Falk", "Head of sales in Berlin", "Buyer at a wholesaler", "New markets in the north"), mechanic]), &[0, 2]),
        ("another place, another title and another number", json!([costs("Costs", "25,000"), dates, thanks]), json!([dates, costs("What it costs", "28,000"), thanks]), &[2, 1, 3]),
        ("the same picture at another place under another title", json!([first, page("地下", "検査を待っています。"), last]), json!([first, last, page("地下の配管は検査を待っています", "検査は木曜の予定です。")]), &[1, 3, 2]),
        ("a shorter one", json!([cards("What people ask for", &[["Passwords", "Every fifth request is about a password that somebody has forgotten."], ["Devices", "New laptops, mostly for new colleagues."], ["Access", "Folders and programs of other departments."]])]),
            json!([{"title": "Three things cause most requests", "layout": "columns", "items": [{"label": "Passwords"}, {"label": "Devices"}, {"label": "Access"}]}]), &[1]),
        ("cards in place of a sentence", json!([cover("How we treat data"), say("What we collect", "We store the name, the address and the orders of a customer.")]),
            json!([cover("How we treat data"), cards("Three things about each customer", &[["Name", "We store it with the title."], ["Address", "Where the orders of the customer go."], ["Orders", "What each customer has bought."]])]), &[1, 2]),
        ("a task less in three phases and a better title", json!([first, tasks("How the new shop opens", &opening), thanks]), json!([first, tasks("From the hall to the first customer", &[&opening[..3], &opening[4..]].concat()), thanks]), &[1, 2, 3]),
        ("a task less, and no phase has two of them any more", json!([first, tasks("How the new shop opens", &[opening[0], opening[1], opening[2], opening[4]]), thanks]), json!([first, tasks("From the hall to the first customer", &[opening[0], opening[2], opening[4]]), thanks]), &[1, 2, 3]),
        ("a long table a year later, with three towns more", json!([first, towns(1, old, [["Suita", "412", "983"], ["Kobe", "388", "871"], ["Nara", "455", "764"]]), towns(2, old, [["Otaru", "267", "652"], ["Gifu", "351", "543"], ["Mito", "198", "437"]]), thanks]),
            json!([first, towns(1, new, [["Akita", "905", "991"], ["Kobe", "871", "954"], ["Suita", "983", "921"]]), towns(2, new, [["Nara", "764", "848"], ["Otaru", "652", "731"], ["Gifu", "543", "619"]]), towns(3, new, [["Uji", "312", "508"], ["Mito", "437", "466"], ["Tsu", "205", "281"]]), thanks]), &[1, 2, 3, 5]),
        ("another agenda in front, and the first one is a list now", json!([first, list("Three rules", "agenda", rules), thanks]), json!([first, list("Today", "agenda", today), list("Three rules", "columns", rules), thanks]), &[1, 3, 4]),
        ("the agenda is gone, and a list is one now", json!([first, list("Today", "agenda", today), list("Three rules", "columns", rules), thanks]), json!([first, list("Three rules", "agenda", rules), thanks]), &[1, 0, 2, 3]),
        ("a chart in place of a table", json!([table("Visitors", json!([["Month", "Visitors"], ["April", "412"], ["May", "388"], ["June", "455"]])), thanks]), json!([chart("More visitors in June", ["April", "May", "June"], &[("Visitors", [412, 388, 455])]), thanks]), &[1, 2]),
        ("a translation with one more slide", json!([cover("物流拠点の統合"), cards("統合の目的", &[["在庫を減らす", "二重に持つ在庫をなくします。"], ["配送を早める", "翌日に届く地域を広げます。"]]), tiles("見込まれる効果", &[["在庫", "-18%"], ["配送費", "-6%"], ["翌日配送の範囲", "92%"]])]),
            json!([cover("Merging the logistics centers"), cards("Why we merge", &[["Less stock", "No product is stored twice."], ["Faster delivery", "More areas get their goods the next day."]]), tiles("What we expect", &[["Stock", "-18%"], ["Delivery cost", "-6%"], ["Next-day area", "92%"]]), thanks]), &[1, 2, 3]),
        // One word of a title is corrected, and nothing else on the slide or around it.
        ("a typing error in a title", json!([first, say("申請の手段", "新しい申請は画面から出し、上長が当日に確認します。"), last]), json!([first, say("申請の手順", "新しい申請は画面から出し、上長が当日に確認します。"), last]), &[1, 2, 3]),
        ("another day in a title", json!([first, say("月曜の説明会", "新しい手順を一階の会議室で説明します。"), last]), json!([first, say("火曜の説明会", "新しい手順を一階の会議室で説明します。"), last]), &[1, 2, 3]),
        ("a better word in a title", json!([dates, say("Benefits for our customers", "Orders arrive a day earlier, and the invoice comes by mail."), thanks]), json!([dates, say("Advantages for our customers", "Orders arrive a day earlier, and the invoice comes by mail."), thanks]), &[1, 2, 3]),
        ("a better word above steps", json!([dates, {"title": "Three stages", "layout": "process", "items": [item("1. Plan", "June"), item("2. Test", "June"), item("3. Start", "July")]}, thanks]),
            json!([dates, {"title": "Three steps", "layout": "process", "items": [item("1. Plan", "June"), item("2. Test", "June"), item("3. Start", "July")]}, thanks]), &[1, 2, 3]),
    ] {
        let output = update(&commented(&before), after);
        let mut found = vec![0; expected.len()];
        for (index, slide) in output["document"]["deck"]["slides"].as_array().unwrap().iter().enumerate() {
            for comment in slide["review"]["comments"].as_array().into_iter().flatten() {
                let own: usize = comment["id"].as_str().unwrap().strip_prefix("on-").unwrap().parse().unwrap();
                assert_eq!(std::mem::replace(&mut found[own - 1], index + 1), 0, "{case}: the comment on slide {own} is there twice");
            }
        }
        assert_eq!(found, expected, "{case}");
        let gone: Vec<String> = expected.iter().enumerate().filter(|(_, now)| **now == 0).map(|(index, _)| format!("1 comment on slide {} {}", index + 1, before[index]["title"])).collect();
        assert_eq!(named(&output, "SLIDE_REVIEW_REMOVED"), gone, "{case}");
    }
}

/// A slide with another title may be about something else by now, so the answer names the comments that went there, with both titles. Another date or number in a
/// title is no reason to look. Every slide whose comments are gone is named, however many there are, for nobody would find out otherwise.
#[test]
fn comments_under_another_title_and_lost_ones_are_named() {
    let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
    let sales = |title: &str, sold: &str| json!({"title": title, "layout": "metrics", "metrics": [{"label": "Boxes sold", "value": sold}, {"label": "Waiting time", "value": "4 min"}]});
    let costs = |title: &str| json!({"title": title, "layout": "table", "rows": [["Item", "First year"], ["Licenses", "18,000"], ["Setup", "25,000"], ["Training", "6,000"]]});
    let measures = |title: &str| say(title, "Better labels, a second shift and a new route plan.");
    let (cover, thanks) = (json!({"title": "Search at work", "layout": "cover"}), say("Thank you", "Questions go to the project office."));
    // A comment in the newer format, which stands in a thread, counts as any other.
    let thread = |document: &Value, slide: &str| {
        let draft = json!({"author_name":"Reviewer","created":"2026-12-01T09:00:00Z","body":[{"runs":[{"text":"Is this per year?"}]}]});
        let request = json!({"op":"modern_comment","document":document,"expected_revision":document["revision"],"slide_id":slide,"operation":{"type":"create","draft":draft,"anchor":{"kind":"unknown"}}});
        execute_request(request).unwrap_or_else(|error| panic!("{error}"))["document"].clone()
    };

    let before = json!([cover, sales("Results of October", "640"), costs("Costs"), say("Dates", "We start in May and end in July."),
        measures("Three measures that all warehouses start by next April to halve late deliveries"), say("第 4 回の議題", "予算と人事について話します。"), thanks]);
    let own = thread(&commented(&before), "slide-3");
    let second = with(own["deck"]["slides"][2]["review"]["comments"][0].clone(), json!({"id": "another"}));
    let own = edited(&own, vec![json!({"op":"add","path":"/deck/slides/2/review/comments/-","value":second}), json!({"op":"remove","path":"/deck/slides/3/review"})]);
    // The dates have another title as well, but no comment.
    let output = update(&own, json!([cover, sales("Results of November", "652"), say("When we start", "We start in May and end in July."), costs("What it costs"),
        measures("Fewer late deliveries thanks to labels that are easy to read, a second shift and new routes"), say("第 5 回の議題", "移転と広報について話します。"), thanks]));
    let start = "Three measures that all warehouses start by next April to ha…";
    assert_eq!(named(&output, "SLIDE_REVIEW_MOVED"), ["3 comments from slide 3 \"Costs\" to slide 4 \"What it costs\"".to_owned(),
        format!("1 comment from slide 5 \"{start}\" to slide 5 \"Fewer late deliveries thanks to labels that are easy to read…\"")]);
    assert_eq!(codes(&output), ["SLIDE_REVIEW_MOVED"]);
    // Nothing is lost, so this is no warning.
    assert!(output["issues"].as_array().unwrap().iter().all(|issue| issue["code"] != "SLIDE_REVIEW_MOVED" || issue["severity"] == "info"), "{}", output["issues"]);

    // Of the other settings that are gone, the first three are named, and how many more there are.
    let others = [("Decision", "We start in November."), ("Costs", "Licenses are paid for each user."), ("Training", "Two hours for each team."), ("Support", "The help desk answers until eight."), ("Data", "Everything stays in Frankfurt.")];
    let before: Vec<Value> = std::iter::once(cover.clone()).chain(others.iter().map(|(title, text)| say(title, text))).collect();
    let mut own = thread(&commented(&json!(before)), "slide-3");
    let ordered = |slide: usize| own["deck"]["slides"][slide]["elements"].as_array().unwrap().iter().map(|element| element["id"].clone()).collect::<Vec<_>>();
    let orders = (1..6).map(|slide| json!({"op":"add","path":format!("/deck/slides/{slide}/review/reading_order"),"value":ordered(slide)})).collect();
    own = edited(&own, orders);
    let output = update(&own, json!([cover, thanks]));
    let mut expected: Vec<String> = (2..).zip(others).map(|(slide, (title, _))| format!("{} on slide {slide} \"{title}\"", if slide == 3 { "2 comments" } else { "1 comment" })).collect();
    expected.extend(["the reading order on slide 2", "the reading order on slide 3", "the reading order on slide 4 and 2 more"].map(str::to_owned));
    assert_eq!((named(&output, "SLIDE_REVIEW_REMOVED"), codes(&output)), (expected, vec!["SLIDE_REVIEW_REMOVED"]));

    // Behind ten others the numbers of the slides have to do. Where a title has another line, the message has a space.
    let goods = ["Apples", "Bread", "Cheese", "Dates", "Eggs", "Flour", "Grapes", "Honey", "Juice", "Kale", "Lemons", "Milk"];
    let shelves = |front: &str| json!(goods.iter().enumerate().map(|(at, name)| say(&format!("{front}{name}"), &format!("{name} are on shelf number {}.", at + 1))).collect::<Vec<_>>());
    let own = commented(&shelves(""));
    let slides = |entry: &dyn Fn(&str, &str) -> String| goods.iter().enumerate().map(|(at, name)| entry(&format!("slide {}", at + 1), if at < 10 { name } else { "" })).collect::<Vec<_>>();
    let titled = |slide: &str, title: &str| if title.is_empty() { slide.to_owned() } else { format!("{slide} \"{title}\"") };
    let output = update(&own, shelves("About\n"));
    let expected = slides(&|slide, name| format!("1 comment from {} to {}", titled(slide, name), titled(slide, &if name.is_empty() { String::new() } else { format!("About {name}") })));
    assert_eq!((named(&output, "SLIDE_REVIEW_MOVED"), codes(&output)), (expected, vec!["SLIDE_REVIEW_MOVED"]));
    let output = update(&own, json!([cover, thanks]));
    assert_eq!(named(&output, "SLIDE_REVIEW_REMOVED"), slides(&|slide, name| format!("1 comment on {}", titled(slide, name))));
}

/// The answer for a caller that asks for the successors.
fn followed(document: &Value, sections: &Value, design: Option<&str>) -> Value {
    let mut request = json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report(sections.clone()),"successors":true});
    if let Some(design) = design { request["design_preset"] = json!(design); }
    execute_request(request).unwrap_or_else(|error| panic!("{error}"))
}

/// Whoever keeps something about a deck outside of it, as a review does with its comments, knows the slides and elements by their IDs, and after a change of the
/// report these belong to others. A caller that asks is told which slide each one is by now, and which element each of its elements is.
#[test]
fn a_caller_can_ask_what_each_slide_and_element_is_by_now() {
    let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
    let [decision, offices, costs] = [say("Decision", "We start in November."), say("Our offices", "Two of them are new."), say("Costs", "Licenses are paid for each user.")];
    // What somebody has put on a slide is not in the report, so no slide has it any more.
    let own = json!({"type":"text","id":"mine","x":40.0,"y":600.0,"width":300.0,"height":30.0,"text":"As of June","font_size":14.0,"color":"202426","bold":false});
    let document = edited(&commented(&json!([decision, offices, costs])), vec![json!({"op":"add","path":"/deck/slides/0/elements/-","value":own})]);
    // Two slides change their places, a new one stands between them, and the third one is gone.
    let changed = json!([offices, say("Training", "Two hours for each team."), decision]);
    let mut output = followed(&document, &changed, None);
    let on = |was: usize, now: usize| ["title", "statement", "footer", "page"].iter().map(|name| (format!("s{was}-{name}"), json!(format!("s{now}-{name}")))).collect::<serde_json::Map<_, _>>();
    let successors = output.as_object_mut().unwrap().remove("successors");
    assert_eq!(successors, Some(json!({"slide-1": {"slide_id": "slide-3", "elements": on(1, 3)}, "slide-2": {"slide_id": "slide-1", "elements": on(2, 1)}, "slide-3": null})));
    // Nobody gets them without asking, neither in the answer nor in the receipt, and the rest is the same.
    let names = output["receipt"]["remade"].as_object_mut().unwrap().remove("names");
    assert_eq!(names.unwrap().as_object().unwrap().keys().collect::<Vec<_>>(), ["slide-1", "slide-3"]);
    assert_eq!(output, update(&document, changed));
}

/// An element is the one that says the same by now, wherever that stands. Where the report has other words for it, it is the one at its place, for somebody may have
/// asked for just these words. Where nothing tells what it is, it has no successor.
#[test]
fn the_successor_of_an_element_has_its_words_or_its_place() {
    let cards = |entries: &[[&str; 2]]| json!({"title": "What we need", "layout": "columns", "items": entries.iter().map(|[label, detail]| item(label, detail)).collect::<Vec<_>>()});
    let steps = |labels: &[&str]| {
        let nodes: Vec<Value> = labels.iter().enumerate().map(|(at, label)| json!({"id": format!("n{at}"), "label": label})).collect();
        let edges: Vec<Value> = (1..labels.len()).map(|at| json!({"id": format!("e{at}"), "source": format!("n{}", at - 1), "target": format!("n{at}")})).collect();
        json!({"title": "How it goes", "layout": "diagram", "graph": {"nodes": nodes, "edges": edges}})
    };
    let numbers = |entries: &[[&str; 2]]| json!({"title": "In numbers", "layout": "diagram", "part": kpis(entries)});
    let sold = |boxes: &str| json!({"title": "The effect", "layout": "metrics", "metrics": [{"label": "Boxes sold", "value": boxes}, {"label": "Left over", "value": "11%"}]});
    let hours = |last: &str| json!({"title": "The effect", "layout": "table", "rows": [["Team", "Hours"], ["Sales", "12"], ["Support", last]]});
    let growth = |last: u32| json!({"title": "The effect", "layout": "chart", "chart": {"kind": "column", "categories": ["Q1", "Q2"], "series": [{"name": "Users", "values": [4, last]}]}});
    let [storage, names, access, order] = [["Storage", "Files are in many places."], ["Names", "Versions look alike."], ["Access", "Requests take two days."], ["Order", "Nobody clears up."]];
    let (three, short) = (cards(&[storage, names, access]), ["Titles", "Two of them say the same."]);
    let same = [["Storage", "Storage"], ["Names", "Names"], ["Access", "Access"]];
    // An element is called by its first line here, and one without words by the end of its ID.
    let called = |element: &Value| {
        let line = element["text"].as_str().and_then(|text| text.lines().next()).filter(|line| !line.is_empty());
        line.or_else(|| element["id"].as_str()?.rsplit('-').next()).unwrap().to_owned()
    };
    for (case, before, after, design, expected) in [
        ("a card in other words", &three, cards(&[storage, short, access]), None, &[["Storage", "Storage"], ["Names", "Titles"], ["Access", "Access"]][..]),
        ("cards in another order", &three, cards(&[access, storage, names]), None, &same),
        ("a card in front of the others", &three, cards(&[order, storage, names, access]), None, &same),
        ("a new card, and an old one with another explanation", &three, cards(&[order, storage, ["Names", short[1]], access]), None, &same),
        ("a card less", &three, cards(&[storage, access]), None, &[["Storage", "Storage"], ["Names", ""], ["Access", "Access"]]),
        ("another design", &three, three.clone(), Some("minimal"), &same),
        ("another design, another order and other words", &three, cards(&[access, short, storage]), Some("stylish"), &[["Storage", "Storage"], ["Names", "Titles"], ["Access", "Access"]]),
        ("another number", &sold("640"), sold("652"), None, &[["left", "left"], ["640", "652"], ["Boxes sold", "Boxes sold"], ["right", "right"], ["11%", "11%"], ["Left over", "Left over"]]),
        // The words of a step tell which one it is. An arrow has none, and it joins two other steps by now.
        ("steps in another order", &steps(&["Ask", "Check", "Order"]), steps(&["Ask", "Order", "Check"]), None, &[["primary", "primary"], ["e1", ""], ["e2", ""], ["Ask", "Ask"], ["Check", "Check"], ["Order", "Order"]]),
        ("a step in other words", &steps(&["Ask", "Check", "Order"]), steps(&["Ask", "Approve", "Order"]), None, &[["primary", "primary"], ["e1", "e1"], ["e2", "e2"], ["Ask", "Ask"], ["Check", "Approve"], ["Order", "Order"]]),
        // The box behind a number has no words either, but it goes with the number.
        ("numbers of a diagram in another order", &numbers(&[["Sales", "1,200"], ["Costs", "700"]]), numbers(&[["Costs", "700"], ["Sales", "1,200"]]), None,
            &[["primary", "primary"], ["0", "3"], ["Sales", "Sales"], ["1,200", "1,200"], ["3", "0"], ["Costs", "Costs"], ["700", "700"]]),
        // The only table and the only chart of a slide are known whatever they show and wherever they stand.
        ("a table with another value and a message", &hours("18"), with(hours("19"), json!({"body": ["Support takes longer"]})), None, &[["primary", "table"]]),
        ("a chart with another value beside two numbers", &growth(7), with(sold("640"), json!({"chart": growth(8)["chart"]})), None, &[["primary", "chart"]]),
        ("a chart with another value in another design", &growth(7), growth(8), Some("dynamic"), &[["primary", "primary"]]),
    ] {
        let made = made(before, "trust");
        let output = followed(&made, &json!([after]), design);
        let (now, successor) = (&output["document"]["deck"]["slides"][0], &output["successors"]["slide-1"]);
        let own = elements(&made["deck"]["slides"][0]).into_iter().filter(|own| !["s1-title", "s1-footer", "s1-page"].contains(&own["id"].as_str().unwrap()));
        let found: Vec<[String; 2]> = own.map(|own| [called(own), successor["elements"][own["id"].as_str().unwrap()].as_str().map(|id| called(element(now, id))).unwrap_or_default()]).collect();
        assert_eq!(found, expected, "{case}");
    }
}

/// Whatever has changed, a successor is on its slide, and no two elements have the same one. Where nothing has changed, each element is its own.
#[test]
fn each_successor_is_on_its_slide_and_there_only_once() {
    let before = sections();
    // All slides behind the cover stand in reverse order. The first card of each is the last one by now, and the second one, which is the first, has another name.
    let mut changed = before.clone();
    changed.as_array_mut().unwrap()[1..].reverse();
    for section in changed.as_array_mut().unwrap().iter_mut().filter(|section| section["layout"] != "timeline") {
        for list in ["items", "metrics"] {
            if let Some(entries) = section.get_mut(list).and_then(Value::as_array_mut) { entries.rotate_left(1); entries[0]["label"] = json!("Something else"); }
        }
    }
    for (design, other, after) in [("trust", None, &before), ("minimal", None, &changed), ("dynamic", Some("public"), &changed)] {
        let made = document(&compiled(before.clone(), design), &report(before.clone()));
        let output = followed(&made, after, other);
        let slides = |document: &Value| document["deck"]["slides"].as_array().unwrap().clone();
        let (was, now) = (slides(&made), slides(&output["document"]));
        assert_eq!(output["successors"].as_object().unwrap().len(), was.len(), "{design}");
        for (index, slide) in was.iter().enumerate() {
            let next = &output["successors"][slide["id"].as_str().unwrap()];
            let at = now.iter().position(|slide| slide["id"] == next["slide_id"]).unwrap_or_else(|| panic!("{design}: slide {} is gone", index + 1));
            assert_eq!(after[at]["title"], before[index]["title"], "{design}");
            let (own, others, found) = (ids(slide), ids(&now[at]), next["elements"].as_object().unwrap());
            let mut reached: Vec<&str> = found.values().map(|id| id.as_str().unwrap()).collect();
            assert!(found.keys().all(|id| own.contains(id)) && reached.iter().all(|id| others.iter().any(|other| other == id)), "{design}: {next}");
            reached.sort_unstable();
            reached.dedup();
            assert_eq!(reached.len(), found.len(), "{design}: {next}");
            if *after == before { assert!(found.len() == own.len() && found.iter().all(|(id, next)| next == id), "{design}: {next}"); }
            // As long as the design is the same, everything that has words is known by them or by its place.
            let worded = elements(slide).into_iter().filter(|own| own["text"].as_str().is_some_and(|text| !text.is_empty()));
            assert!(other.is_some() || worded.into_iter().all(|own| found.contains_key(own["id"].as_str().unwrap())), "{design}: {next}");
        }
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

/// The same with the rows of another file, which has the names of the rows in its first column.
fn bound_to(csv: &str) -> Value { bound_with(csv, json!({"citation":"Synthetic cities","url":"https://example.com/cities","license":"CC0"})) }

/// The same with what else the notes of each slide say about the file.
fn bound_with(csv: &str, attribution: Value) -> Value {
    let source = execute_request(json!({"op":"ingest","input":{"name":"cities.csv","format":"csv","base64":STANDARD.encode(csv),"attribution":attribution}})).unwrap();
    let mapping = json!({"title":"Cities","period":"2026","table_index":0,"category_column":0,"value_columns":[1, 2],"row_start":0,"row_count":csv.lines().count() - 1,"chart_kind":"column"});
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
    assert_eq!(unlinked(&sorted), "4 of the 48 values that come from cells of cities.csv are not linked to them any more, for the changed report has others in their place or beside them, names them otherwise or leaves them out, or a slide has them with a number in front or on two lines: record:3/column:3 in report.sections[3], record:4/column:2 in report.sections[3], record:4/column:3 in report.sections[3] and 1 more. The file itself stays in the presentation");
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

/// Without a chart only the table itself tells which column has the names of its rows. It is the one that tells the rows apart, and not the first one with words.
#[test]
fn a_link_does_not_go_to_a_row_that_says_the_same_under_another_name() {
    let places = |document: &Value| document["bindings"].as_array().unwrap().iter().map(|link| [&link["locator"], &link["field"]].map(|text| text.as_str().unwrap().to_owned())).collect::<Vec<_>>();
    // The first ticket is closed, and a new one has its state and its days.
    let tickets = [["Ticket", "State", "Days"], ["Ticket 101", "open", "5"], ["Ticket 102", "done", "3"], ["Ticket 103", "open", "8"], ["Ticket 104", "open", "5"]];
    let before = from_files("table", "public", &[("Tickets", &tickets[..4])]);
    let output = update(&before, json!([plotted("table", "Tickets", &[&tickets[..1], &tickets[2..]].concat())]));
    let expected = [["record:3/column:2", "/rows/1/1"], ["record:3/column:3", "/rows/1/2"], ["record:4/column:2", "/rows/2/1"], ["record:4/column:3", "/rows/2/2"]];
    assert_eq!(places(&output["document"]), expected);
    assert!(unlinked(&output).starts_with("2 of the 6 values") && unlinked(&output).contains(": record:2/column:2 in report.sections[0], record:2/column:3 in report.sections[0]. "), "{}", unlinked(&output));
    // Somebody has put the region in front of the cities. Tokyo goes, and a city of the same region with the same numbers comes.
    let made = bound_to("City,Sales,Cost\nTokyo,5,2\nOsaka,8,6\nNagoya,6,4\nKobe,7,3\nChiba,9,1\nNara,4,9\n");
    let mut sections: Vec<Value> = made["report"]["sections"].as_array().unwrap().iter().filter(|section| section["layout"] != "chart").cloned().collect();
    let table = sections.iter().position(|section| section["layout"] == "table").unwrap();
    let mut put = |document: &Value, rows: &[[&str; 4]]| {
        sections[table]["rows"] = json!(rows);
        let mut report = document["report"].clone();
        report["sections"] = json!(sections);
        execute_request(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report})).unwrap()["document"].clone()
    };
    let rows = [["Region", "City", "Sales", "Cost"], ["East", "Tokyo", "5", "2"], ["West", "Osaka", "8", "6"], ["East", "Nagoya", "6", "4"], ["West", "Kobe", "7", "3"], ["East", "Chiba", "9", "1"], ["West", "Nara", "4", "9"], ["East", "Saitama", "5", "2"]];
    let regions = put(&made, &rows[..7]);
    let left = [regions.clone(), put(&regions, &[&rows[..1], &rows[2..]].concat())].map(|document| links(&document));
    assert_eq!(left.each_ref().map(Vec::len), [18, 15]);
    assert!(left.iter().flatten().all(|(_, shown, cell)| shown == cell), "{left:?}");
}

/// The slides of a long table are one table: a row has its links on whichever of them it stands. What stands in another table is not the same row.
#[test]
fn the_links_of_a_long_table_go_with_its_rows_from_slide_to_slide() {
    let names: Vec<String> = ["Aka", "Iwa", "Oda", "Uji", "Eda", "Kura"].iter().flat_map(|first| ["mi", "ne", "ta", "shi", "wa"].map(|last| format!("{first}{last}"))).collect();
    let made = |rows: &[usize]| bound_to(&format!("City,Sales,Cost\n{}", rows.iter().enumerate().map(|(row, name)| format!("{},{},{}\n", names[*name], 100 + row * 37 % 89, 10 + row * 53 % 97)).collect::<String>()));
    let rows = |document: &Value| document["report"]["sections"].as_array().unwrap().iter().filter(|section| section["layout"] == "table").flat_map(|section| section["rows"].as_array().unwrap()[1..].to_vec()).collect::<Vec<_>>();
    // The table gets these slides, each with rows of the file by their numbers, and has so many links afterwards. Each one stands at its own value.
    let update = |document: &Value, file: &[Value], header: [&str; 3], pages: &[(String, Vec<usize>)], left: usize| {
        let mut report = document["report"].clone();
        let sections = report["sections"].as_array_mut().unwrap();
        let tables = sections.iter().filter(|section| section["layout"] == "table").count();
        sections.splice(6..6 + tables, pages.iter().map(|(title, rows)| json!({"title":title,"layout":"table","rows":std::iter::once(json!(header)).chain(rows.iter().map(|row| file[*row].clone())).collect::<Vec<_>>()})));
        let output = execute_request(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report})).unwrap();
        let changed = &output["document"];
        let mut found = 0;
        for binding in changed["bindings"].as_array().unwrap().iter().filter(|binding| binding["field"].as_str().unwrap().starts_with("/rows/")) {
            let section = changed["deck"]["slides"].as_array().unwrap().iter().position(|slide| slide["id"] == binding["slide_id"]).unwrap();
            let [place, cell] = ["field", "locator"].map(|name| binding[name].as_str().unwrap().split(['/', ':']).filter_map(|step| step.parse::<usize>().ok()).collect::<Vec<_>>());
            let row = pages[section - 6].1[place[0] - 1];
            assert!(place[1] + 1 == cell[1] && if place[1] == 0 { file[row][0] == file[cell[0] - 2][0] } else { row == cell[0] - 2 }, "{pages:?}: {binding}");
            found += 1;
        }
        assert_eq!(found, left, "{header:?} {pages:?}");
        // The notes of a slide name the file once if it has a value of it, and else not at all.
        for slide in &changed["deck"]["slides"].as_array().unwrap()[6..6 + pages.len()] {
            let from_file = changed["bindings"].as_array().unwrap().iter().any(|binding| binding["slide_id"] == slide["id"]);
            assert_eq!(slide["notes"].as_str().unwrap().matches("Source ID: ").count(), usize::from(from_file), "{pages:?}: {}", slide["id"]);
        }
        output
    };
    let pages = |rows: &[usize], each: usize| rows.chunks(each).enumerate().map(|(page, rows)| (format!("Source rows / {}", page + 1), rows.to_vec())).collect::<Vec<_>>();
    let (long, short) = (made(&(0..30).collect::<Vec<_>>()), made(&(0..10).collect::<Vec<_>>()));
    let (file, city) = (rows(&long), ["City", "Sales", "Cost"]);
    let by_sales = |count: usize| { let mut rows: Vec<usize> = (0..count).collect(); rows.sort_by_key(|row| std::cmp::Reverse(row * 37 % 89)); rows };
    let (all, sorted) = ((0..30).collect::<Vec<_>>(), by_sales(30));
    let late: Vec<usize> = sorted.iter().copied().filter(|row| *row > 10).collect();
    for (header, rows, each, left) in [
        (city, &all[..], 11, 90), (city, &sorted[..], 11, 90), (city, &[&all[..4], &all[5..]].concat()[..], 11, 87), (city, &sorted[..22], 11, 66), (city, &sorted[..], 8, 90), (city, &late[..], 11, 57),
        // The column with the names has another one, or that with the sales where all else is as it was.
        (["Town", "Sales", "Cost"], &sorted[..], 11, 90), (["City", "Revenue", "Cost"], &all[..], 8, 90),
    ] { update(&long, &file, header, &pages(rows, each), left); }
    update(&short, &rows(&short), city, &pages(&by_sales(10), 5), 30);
    // A table gets many more rows, or only the best ones stay, on a slide of any title.
    update(&short, &file, city, &pages(&sorted, 11), 30);
    for (title, count) in [("Source rows / 1", 10), ("The ten best cities", 10), ("Source rows", 5)] { update(&long, &file, city, &[(title.to_owned(), sorted[..count].to_vec())], 3 * count); }
    // Somebody has typed all rows of the second slide. Some of its old ones stand on the first slide now.
    let typed = [&file[..], &(0..11).map(|row| json!([format!("Town {row}"), (500 + row).to_string(), (700 + row).to_string()])).collect::<Vec<_>>()].concat();
    update(&long, &typed, city, &pages(&[&all[..6], &all[11..16], &(30..41).collect::<Vec<_>>(), &all[22..]].concat(), 11), 57);
    // A number that is another one is told with the slide on which its row stands now. This row has come from the first slide to the third.
    let mut other = file.clone();
    other[5][1] = json!("1");
    let told = update(&long, &other, city, &pages(&sorted, 11), 89);
    assert!(unlinked(&told).starts_with("1 of the ") && unlinked(&told).contains(": record:7/column:2 in report.sections[8]. "), "{}", unlinked(&told));

    // Two tables with the same columns. A row that stands in the other one by now has lost its links.
    let named = |titles: [&str; 2], rows: [&[usize]; 2]| [0, 1].map(|page| (titles[page].to_owned(), rows[page].to_vec()));
    let apart = update(&long, &file, city, &named(["East", "West"], [&all[..11], &all[11..22]]), 66)["document"].clone();
    let mixed = by_sales(22);
    let stay = mixed[..11].iter().filter(|row| **row < 11).count() + mixed[11..].iter().filter(|row| **row > 10).count();
    update(&apart, &file, city, &named(["East", "West"], [&mixed[..11], &mixed[11..]]), 3 * stay);
    // Nothing but a number differs in the titles, but both have the same names. The first hall has the numbers of the second one in its fourth row, and only the name there is still its own.
    let halls = made(&[&all[..11], &all[..11]].concat());
    let (file, swapped) = (rows(&halls), [&all[..3], &all[14..15], &all[4..11]].concat());
    update(&halls, &file, city, &named(["Hall 1", "Hall 2"], [&swapped, &[&all[11..14], &all[15..22]].concat()]), 61);
    // Each of them goes over two slides, and then they change places.
    let divided = update(&halls, &file, city, &[pages(&all[..11], 6), pages(&all[11..22], 6)].concat(), 66)["document"].clone();
    update(&divided, &file, city, &[pages(&all[11..22], 6), pages(&all[..11], 6)].concat(), 66);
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
    // The same cities say nothing about where other numbers come from. One number of the file is enough to name it as long as the slide is about the same.
    let cities = ["Tokyo", "Osaka", "Nagoya", "Kobe"];
    for (first, same, left) in [(1, false, 0), (1, true, 0), (1200, false, 0), (1200, true, 5)] {
        for section in [4, 6] {
            let title = if same { made["report"]["sections"][section]["title"].clone() } else { json!("Visitors") };
            let other = if section == 4 { json!({"title":title,"layout":"chart","chart":{"kind":"line","categories":cities,"series":[{"name":"Sales","values":[first, 2, 3, 4]}]}}) }
                else { json!({"title":title,"layout":"table","rows":[["City", "Sales"], [cities[0], first.to_string()], [cities[1], "2"], [cities[2], "3"], [cities[3], "4"]]}) };
            let replaced = update(&made, &|report| report["sections"][section] = other.clone());
            let kept = links(&replaced["document"]);
            assert_eq!((kept.iter().filter(|(found, ..)| *found == section).count(), kept.len()), (left, 36 + left), "{section}: {first} {same}");
            assert_eq!(replaced["document"]["deck"]["slides"][section]["notes"].as_str().unwrap().contains("Source ID"), left > 0, "{section}: {first} {same}");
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

/// A table or a chart of these rows, of which the first one has the names of the columns.
fn plotted(layout: &str, title: &str, rows: &[[&str; 3]]) -> Value {
    if layout == "table" { return json!({"title": title, "layout": layout, "rows": rows}); }
    let names: Vec<&str> = rows[1..].iter().map(|row| row[0]).collect();
    let series = [1, 2].map(|column| json!({"name": rows[0][column], "values": rows[1..].iter().map(|row| row[column].parse::<f64>().unwrap()).collect::<Vec<_>>()}));
    json!({"title": title, "layout": layout, "chart": {"kind": "column", "categories": names, "series": series}})
}

/// A presentation with a slide for each of these lists of rows. Each list is a file, and each number on the slide is linked to its cell.
fn from_files(layout: &str, design: &str, lists: &[(&str, &[[&str; 3]])]) -> Value {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let sections: Value = lists.iter().map(|(title, rows)| plotted(layout, title, rows)).collect();
    let made = compiled(sections.clone(), design);
    let (mut deck, mut sources, mut bindings) = (made["deck"].clone(), Vec::new(), Vec::new());
    for (slide, (title, rows)) in deck["slides"].as_array_mut().unwrap().iter_mut().zip(lists) {
        let csv: String = rows.iter().map(|row| row.join(",") + "\n").collect();
        let source = run(json!({"op":"ingest","input":{"name":format!("{title}.csv"),"format":"csv","base64":STANDARD.encode(csv)}}));
        let (table, id) = (&source["tables"][0], elements(slide).into_iter().find(|element| element["type"] == layout).unwrap()["id"].clone());
        for (row, column) in (0..rows.len() - 1).flat_map(|row| [1, 2].map(|column| (row, column))) {
            let raw = &table["rows"][row][column];
            let (field, value, transform) = if layout == "table" { (format!("/rows/{}/{column}", row + 1), raw.clone(), "display_scalar") }
                else { (format!("/series/{}/values/{row}", column - 1), json!(raw.as_str().unwrap().parse::<f64>().unwrap()), "strict_numeric") };
            bindings.push(json!({"slide_id":slide["id"],"element_id":id,"field":field,"source_id":source["id"],"source_sha256":source["sha256"],"locator":table["locators"][row][column],"value":value,"raw_value":raw,"transform":transform}));
        }
        let notes = format!("{}\n\nSource ID: {}\nSelection: rows 1-{}", slide["notes"].as_str().unwrap_or_default(), source["id"].as_str().unwrap(), rows.len() - 1);
        slide["notes"] = json!(notes);
        sources.push(source);
    }
    run(json!({"op":"new_document","id":"files","deck":deck,"sources":sources,"bindings":bindings,"report":report(sections)}))
}

/// Two tables can have the same names, and small numbers that are in both. A link says which file a number comes from, so it stays with its table: also when each of
/// them has the numbers by now that the other one had.
#[test]
fn a_link_does_not_go_to_another_table_with_the_same_names() {
    let list = |values: [[&'static str; 2]; 4]| {
        let row = |at: usize| [["Tokyo", "Osaka", "Kobe", "Nara"][at], values[at][0], values[at][1]];
        [["City", "April", "May"], row(0), row(1), row(2), row(3)]
    };
    let (incidents, requests) = (list([["6", "5"], ["9", "2"], ["6", "4"], ["9", "4"]]), list([["1", "2"], ["1", "0"], ["3", "2"], ["1", "4"]]));
    // The numbers of Nara stay as they are.
    let (others, own) = (list([["1", "2"], ["1", "0"], ["3", "2"], ["9", "4"]]), list([["6", "5"], ["9", "2"], ["6", "4"], ["1", "4"]]));
    for (layout, design) in ["table", "chart"].into_iter().flat_map(|layout| ["public", "trust"].map(|design| (layout, design))) {
        let before = from_files(layout, design, &[("Incidents by city", &incidents), ("Requests by city", &requests)]);
        assert_eq!(before["bindings"].as_array().unwrap().len(), 16);
        let output = update(&before, json!([plotted(layout, "Incidents by city", &others), plotted(layout, "Requests by city", &own)]));
        let found = |slide: usize| output["document"]["bindings"].as_array().unwrap().iter().filter(|link| link["slide_id"] == output["document"]["deck"]["slides"][slide]["id"]).map(|link| (&link["source_id"], link["locator"].as_str().unwrap())).collect::<Vec<_>>();
        for slide in [0, 1] { let file = &before["sources"][slide]["id"]; assert_eq!(found(slide), [(file, "record:5/column:2"), (file, "record:5/column:3")], "{layout} {design} {slide}"); }
        let told: Vec<_> = output["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "SOURCE_BINDINGS_REMOVED").map(|issue| issue["message"].as_str().unwrap().split(" are not").next().unwrap()).collect();
        assert_eq!(told, ["Incidents by city", "Requests by city"].map(|file| format!("6 of the 8 values that come from cells of {file}.csv")), "{layout} {design}");
    }
}

/// Slides with a table each. The cells of a row stand between lines: "Q1|Sales|12".
fn paged(header: &str, slides: &[(&str, &[&str])]) -> Value {
    slides.iter().map(|(title, rows)| json!({"title": title, "layout": "table", "rows": std::iter::once(&header).chain(rows.iter()).map(|row| row.split('|').collect::<Vec<_>>()).collect::<Vec<_>>()})).collect()
}

/// A presentation with these tables. Their rows are one file, and each cell in one of these columns is linked to its own there.
fn from_one_file(header: &str, slides: &[(&str, &[&str])], columns: &[usize]) -> Value {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let made = compiled(paged(header, slides), "public");
    let csv: String = std::iter::once(&header).chain(slides.iter().flat_map(|(_, rows)| rows.iter())).map(|row| row.replace('|', ",") + "\n").collect();
    let source = run(json!({"op":"ingest","input":{"name":"rows.csv","format":"csv","base64":STANDARD.encode(csv)}}));
    let (table, mut deck, mut bindings, mut first) = (&source["tables"][0], made["deck"].clone(), Vec::new(), 0);
    for (slide, (_, rows)) in deck["slides"].as_array_mut().unwrap().iter_mut().zip(slides) {
        let id = elements(slide).into_iter().find(|element| element["type"] == "table").unwrap()["id"].clone();
        for (row, column) in (0..rows.len()).flat_map(|row| columns.iter().map(move |column| (row, *column))) {
            let raw = &table["rows"][first + row][column];
            bindings.push(json!({"slide_id":slide["id"],"element_id":id,"field":format!("/rows/{}/{column}", row + 1),"source_id":source["id"],"source_sha256":source["sha256"],"locator":table["locators"][first + row][column],"value":raw,"raw_value":raw,"transform":"display_scalar"}));
        }
        slide["notes"] = json!(format!("{}\n\nSource ID: {}\nSelection: rows {}-{}", slide["notes"].as_str().unwrap_or_default(), source["id"].as_str().unwrap(), first + 1, first + rows.len()));
        first += rows.len();
    }
    run(json!({"op":"new_document","id":"rows","deck":deck,"sources":[source],"bindings":bindings,"report":report(paged(header, slides))}))
}

/// How many links are left when a presentation has got these tables. Each of them stands in its own column, and in the row that has the names of its own one.
fn left(document: &Value, header: &str, slides: &[(&str, &[&str])], names: &[&str]) -> usize {
    let output = update(document, paged(header, slides));
    let (changed, file) = (&output["document"], &document["sources"][0]["tables"][0]);
    let named = |header: &Value, row: &Value| names.iter().map(|name| row[header.as_array().unwrap().iter().position(|other| other == name).unwrap()].clone()).collect::<Vec<_>>();
    let links = changed["bindings"].as_array().unwrap();
    for link in links {
        let slide = changed["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == link["slide_id"]).unwrap();
        let rows = &element(slide, link["element_id"].as_str().unwrap())["rows"];
        let [place, cell] = ["field", "locator"].map(|name| link[name].as_str().unwrap().split(['/', ':']).filter_map(|step| step.parse::<usize>().ok()).collect::<Vec<_>>());
        assert!(rows[0][place[1]] == file["columns"][cell[1] - 1] && named(&rows[0], &rows[place[0]]) == named(&file["columns"], &file["rows"][cell[0] - 2]), "{slides:?}: {link}");
    }
    let gone = document["bindings"].as_array().unwrap().len() - links.len();
    assert!(if gone == 0 { unlinked(&output).is_empty() } else { unlinked(&output).starts_with(&format!("{gone} of the ")) }, "{slides:?}: {}", unlinked(&output));
    links.len()
}

/// Quarter and team are the name of a row where neither of them is it alone. A link stays with both, whoever leads the team and whatever number the others have.
#[test]
fn a_row_that_two_columns_name_together_keeps_its_links() {
    let (header, names) = ("Quarter|Team|Lead|Tickets", ["Quarter", "Team"]);
    let rows: [&[&str]; 4] = [
        // All leads are new, or two of them change places. The second quarter stands in front, or it is the only one that is left.
        &["Q1|Sales|Abe|12", "Q1|Lab|Ueda|4", "Q2|Sales|Kato|12", "Q2|Lab|Sato|6"], &["Q1|Sales|Hara|12", "Q1|Lab|Ito|4", "Q2|Sales|Ono|12", "Q2|Lab|Mori|6"],
        &["Q2|Sales|Abe|12", "Q2|Lab|Ueda|6", "Q1|Sales|Kato|12", "Q1|Lab|Sato|4"], &["Q2|Sales|Abe|12", "Q2|Lab|Ueda|6"],
    ];
    for (columns, expected) in [(&[0, 1, 2, 3][..], [12, 14, 12, 6]), (&[3], [4, 4, 4, 2])] {
        let before = from_one_file(header, &[("Tickets", &["Q1|Sales|Ono|12", "Q1|Lab|Ito|4", "Q2|Sales|Hara|12", "Q2|Lab|Mori|6"])], columns);
        assert_eq!(rows.map(|rows| left(&before, header, &[("Tickets", rows)], &names)), expected, "{columns:?}");
    }
    // Months of two regions over two slides. The first region is gone, and those of the other one have come to the first slide.
    let (header, months) = ("Region|Month|Units", ["East|April|7", "East|May|8", "East|June|7", "West|April|7", "West|May|5", "West|June|8"]);
    let before = from_one_file(header, &[("Units 1", &months[..4]), ("Units 2", &months[4..])], &[0, 1, 2]);
    assert_eq!(left(&before, header, &[("Units 1", &months[3..])], &["Region", "Month"]), 9);
    // Each shop has the number now that it had in the other month.
    let (header, shops) = ("店舗|月|件数", ["本店|4月|12", "本店|5月|7", "駅前店|4月|9", "駅前店|5月|5"]);
    let before = from_one_file(header, &[("店舗別の件数", &shops)], &[0, 1, 2]);
    assert_eq!(left(&before, header, &[("店舗別の件数", &["本店|4月|7", "本店|5月|12", shops[2], shops[3]])], &["店舗", "月"]), 10);
}

/// The names of the rows are the same ones on all slides of a table and after each change, also where a slide has so few rows that something else tells them apart.
#[test]
fn the_links_of_a_table_with_groups_go_with_its_rows() {
    // Each region has two towns, and the towns are sorted by their sales now.
    let (header, towns) = ("Region|Town|Sales", ["North|Otaru|164", "North|Akita|358", "East|Mito|593", "East|Tokyo|1200", "Middle|Gifu|427", "Middle|Nagoya|640", "West|Osaka|870", "West|Kobe|615", "South|Beppu|231", "South|Naha|319"]);
    let mut sorted = towns;
    sorted.sort_by_key(|row| std::cmp::Reverse(row.rsplit('|').next().unwrap().parse::<u32>().unwrap()));
    let before = from_one_file(header, &[("Sales by town 1", &towns[..5]), ("Sales by town 2", &towns[5..])], &[0, 1, 2]);
    assert_eq!(left(&before, header, &[("Sales by town 1", &sorted[..5]), ("Sales by town 2", &sorted[5..])], &["Town"]), 30);
    // One country has a town on each slide, and that on the second one has come to the first with its new sales.
    let (header, towns) = ("Country|Town|Sales", ["France|Paris|812", "Italy|Rome|705", "Spain|Madrid|698", "Norway|Oslo|540", "Poland|Warsaw|431", "France|Lyon|395", "Austria|Vienna|377", "Belgium|Ghent|204"]);
    let before = from_one_file(header, &[("Sales by town 1", &towns[..4]), ("Sales by town 2", &towns[4..])], &[0, 1, 2]);
    assert_eq!(left(&before, header, &[("Sales by town 1", &[towns[0], "France|Lyon|720", towns[1], towns[2]]), ("Sales by town 2", &[towns[3], towns[4], towns[6], towns[7]])], &["Town"]), 23);
    // One of six tasks in three phases is gone, and the title is another one. So it is with a table that has other tasks on each slide.
    let (header, tasks) = ("Phase|Task|Owner|Days", ["Prepare|Choose the hall|Abe|4", "Prepare|Print the plans|Ito|2", "Build|Put up the shelves|Abe|6", "Build|Lay the cables|Ueda|3", "Open|Invite the neighbours|Ito|1", "Open|Bake the bread|Kato|1"]);
    let before = from_one_file(header, &[("How the new shop opens", &tasks)], &[0, 1, 2, 3]);
    assert_eq!(left(&before, header, &[("From the hall to the first customer", &[&tasks[..3], &tasks[4..]].concat())], &["Task"]), 20);
    let before = from_one_file(header, &[("The tasks 1", &tasks[..3]), ("The tasks 2", &tasks[3..])], &[0, 1, 2, 3]);
    assert_eq!(left(&before, header, &[("The tasks 1", &tasks[..2]), ("The tasks 2", &tasks[2..4]), ("The tasks 3", &tasks[4..])], &["Task"]), 24);
}

/// A year later the first of two columns with years has gone and another one has come. The links of the one that is still there go with the towns.
#[test]
fn the_links_of_a_long_table_stay_in_the_column_that_another_year_has_left() {
    let before = from_one_file("Town|2025|2026", &[("Sales by town 1", &["Suita|412|983", "Kobe|388|871", "Nara|455|764"]), ("Sales by town 2", &["Otaru|267|652", "Gifu|351|543", "Mito|198|437"])], &[0, 1, 2]);
    let after: [(&str, &[&str]); 3] = [("Sales by town 1", &["Akita|905|991", "Kobe|871|954", "Suita|983|921"]), ("Sales by town 2", &["Nara|764|848", "Otaru|652|731", "Gifu|543|619"]), ("Sales by town 3", &["Uji|312|508", "Mito|437|466", "Tsu|205|281"])];
    assert_eq!(left(&before, "Town|2026|2027", &after, &["Town"]), 12);
    // A plan stays as it is, and what has come of it is new in each month.
    let before = from_one_file("Town|Plan|Actual", &[("Sales by town 1", &["Suita|412|983", "Kobe|388|871", "Nara|455|764"]), ("Sales by town 2", &["Otaru|267|652", "Gifu|351|543", "Mito|198|437"])], &[0, 1, 2]);
    assert_eq!(left(&before, "Town|Plan|Actual", &[("Sales by town 1", &["Gifu|351|612", "Kobe|388|604", "Suita|412|591"]), ("Sales by town 2", &["Mito|198|455", "Nara|455|448", "Otaru|267|401"])], &["Town"]), 12);
}

/// Somebody has a copy of a slide in the report and changes something in it. The slide that is as before keeps its links, wherever the copy stands, and the copy
/// has none.
#[test]
fn a_changed_copy_takes_no_link_from_its_slide() {
    let rows = [["City", "Q1", "Q2"], ["Tokyo", "120", "131"], ["Osaka", "84", "80"]];
    // Two names have changed places, or two numbers, or the rows. Of these only the last says the same.
    let copies = [[rows[0], ["Osaka", "120", "131"], ["Tokyo", "84", "80"]], [rows[0], ["Tokyo", "131", "120"], ["Osaka", "84", "80"]], [rows[0], rows[2], rows[1]]];
    for (layout, design) in ["table", "chart"].into_iter().flat_map(|layout| ["public", "trust"].map(|design| (layout, design))) {
        let before = from_files(layout, design, &[("Visitors", &rows)]);
        for (copy, front) in copies.iter().flat_map(|copy| [(copy, true), (copy, false)]) {
            let (own, copy) = (plotted(layout, "Visitors", &rows), plotted(layout, "Visitors", copy));
            let output = update(&before, if front { json!([copy, own]) } else { json!([own, copy]) });
            let (slides, place) = (&output["document"]["deck"]["slides"], usize::from(front));
            let on: Vec<&Value> = output["document"]["bindings"].as_array().unwrap().iter().map(|link| &link["slide_id"]).collect();
            assert_eq!((on, codes(&output)), (vec![&slides[place]["id"]; 4], Vec::new()), "{layout} {design} {front} {copy}");
            assert_eq!([0, 1].map(|slide| slides[slide]["notes"].as_str().unwrap_or_default().contains("Source ID")), [place == 0, place == 1], "{layout} {design} {front} {copy}");
        }
    }
}

/// A client reads the notes of the slides and gives them back with the report, as often as it likes. They say only once where the numbers come from.
#[test]
fn notes_that_come_back_with_the_report_name_the_file_once() {
    let mut document = bound();
    let notes = |document: &Value| document["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["notes"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let files = |document: &Value| notes(document).iter().map(|notes| notes.matches("Source ID: ").count()).collect::<Vec<_>>();
    let expected = files(&document);
    for turn in 1..=3 {
        let mut report = document["report"].clone();
        for (section, notes) in report["sections"].as_array_mut().unwrap().iter_mut().zip(notes(&document)) { section["notes"] = json!(format!("Say it slowly. {}", notes.trim_start_matches("Say it slowly. "))); }
        let output = execute_request(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report})).unwrap_or_else(|error| panic!("{error}"));
        document = output["document"].clone();
        assert_eq!((files(&document), document["bindings"].as_array().unwrap().len()), (expected.clone(), 48), "{turn}");
        assert!(notes(&document).iter().all(|notes| notes.matches("Say it slowly.").count() == 1), "{turn}");
    }
}

/// Rows of several slides can stand on one by now. Where its notes have no room for the lines that name the file, one warning says so.
#[test]
fn a_slide_without_room_for_the_name_of_the_file_is_told_once() {
    let csv: String = (0..22).map(|row| format!("Town {row},{},{}\n", 100 + row, 200 + row)).collect();
    let made = bound_with(&format!("City,Sales,Cost\n{csv}"), json!({"citation":"c".repeat(1000),"url":format!("https://example.com/{}", "u".repeat(1900)),"license":"CC0","transformation":"t".repeat(1500)}));
    let mut report = made["report"].clone();
    let rows: Vec<Value> = [6, 7].iter().flat_map(|section| report["sections"][*section]["rows"].as_array().unwrap()[1..].to_vec()).collect();
    for (at, section) in [6, 7].into_iter().enumerate() {
        // Every other row of both slides.
        report["sections"][section]["rows"] = std::iter::once(report["sections"][section]["rows"][0].clone()).chain(rows.iter().skip(at).step_by(2).cloned()).collect();
        report["sections"][section]["notes"] = json!("n".repeat(4000));
    }
    let output = execute_request(json!({"op":"update_report","document":made,"expected_revision":made["revision"],"report":report})).unwrap();
    let told: Vec<_> = output["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "SOURCE_NOTE_LEFT_OUT").map(|issue| issue["message"].as_str().unwrap()).collect();
    assert_eq!(told, [6, 7].map(|section| format!("report.sections[{section}].notes leaves no room for the lines that name the cells of cities.csv; the notes of a slide hold 8000 characters")));
    assert_eq!([&output["document"], &made].map(|document| document["bindings"].as_array().unwrap().iter().filter(|link| link["field"].as_str().unwrap().starts_with("/rows/")).count()), [66, 66]);
}

/// The columns of a table can come from two files. The notes name the one that numbers are left from.
#[test]
fn the_notes_do_not_name_a_file_that_no_value_is_from() {
    let rows = [["City", "Sales", "Visitors"], ["Tokyo", "12", "700"], ["Osaka", "8", "520"]];
    let made = from_files("table", "public", &[("Cities", &rows)]);
    let second = execute_request(json!({"op":"ingest","input":{"name":"visitors.csv","format":"csv","base64":STANDARD.encode("City,Number,Visitors\nTokyo,1,700\nOsaka,2,520\n")}})).unwrap();
    let (mut deck, mut bindings) = (made["deck"].clone(), made["bindings"].clone());
    deck["slides"][0]["notes"] = json!(format!("{}\n\nSource ID: {}\nSelection: rows 1-2", deck["slides"][0]["notes"].as_str().unwrap(), second["id"].as_str().unwrap()));
    for link in bindings.as_array_mut().unwrap().iter_mut().filter(|link| link["field"].as_str().unwrap().ends_with("/2")) {
        (link["source_id"], link["source_sha256"]) = (second["id"].clone(), second["sha256"].clone());
    }
    let document = execute_request(json!({"op":"new_document","id":"files","deck":deck,"sources":[made["sources"][0], second],"bindings":bindings,"report":made["report"]})).unwrap();
    for (sales, visitors, named) in [(["12", "8"], ["700", "520"], [1, 1]), (["12", "8"], ["900", "901"], [1, 0]), (["13", "9"], ["700", "520"], [0, 1]), (["13", "9"], ["900", "901"], [0, 0])] {
        let output = update(&document, json!([plotted("table", "Cities", &[rows[0], ["Tokyo", sales[0], visitors[0]], ["Osaka", sales[1], visitors[1]]])]));
        let notes = output["document"]["deck"]["slides"][0]["notes"].as_str().unwrap();
        assert_eq!([0, 1].map(|file| notes.matches(document["sources"][file]["id"].as_str().unwrap()).count()), named, "{sales:?} {visitors:?}");
    }
}

/// The source of a report can have several lines, of which each may stand in the notes for itself.
#[test]
fn notes_that_come_back_name_a_source_of_two_lines_once() {
    for source in ["Survey of March", "Survey of March\n412 answers", "Survey of March  \n412 answers\n\n"] {
        let given = |notes: &str| json!({"title": "Costs", "subtitle": "Spring", "period": "2026", "source": source, "sections": [{"title": "Costs", "layout": "statement", "body": ["We pay by month."], "notes": notes}]});
        let notes = |report: Value| compile_report_with(&serde_json::from_value(report).unwrap(), &CompileOptions { design_preset: None }).unwrap().deck.slides[0].notes.clone();
        let first = notes(given("Say it slowly."));
        assert_eq!((first.as_str(), notes(given(&first)).trim_end()), (format!("Say it slowly.\n\nSource: {source}").as_str(), first.trim_end()));
        // One line of the source alone is not the source.
        let said = notes(given("412 answers"));
        assert_eq!(said, format!("412 answers\n\nSource: {source}"));
    }
}

/// A number says nothing without the label beside it. A link that somebody has put on a metric goes where this label goes, in any design.
#[test]
fn the_links_of_a_metric_go_with_its_label() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let source = run(json!({"op":"ingest","input":{"name":"cities.csv","format":"csv","base64":STANDARD.encode("City,Sales\nTokyo,12\nOsaka,8\nKobe,8\nNara,3\n")}}));
    let (cells, locators) = (&source["tables"][0]["rows"], &source["tables"][0]["locators"]);
    const CITIES: [[&str; 2]; 4] = [["Tokyo", "12"], ["Osaka", "8"], ["Kobe", "8"], ["Nara", "3"]];
    let sections = |metrics: &[[&str; 2]]| json!([{"title": "The cities", "layout": "metrics", "metrics": metrics.iter().map(|[label, value]| json!({"label": label, "value": value})).collect::<Vec<_>>()}]);
    // The labels or the values on the slide, in the order of the report.
    let texts = |document: &Value, what: &str| elements(&document["deck"]["slides"][0]).into_iter().filter(|element| element["id"].as_str().unwrap().split('-').any(|step| step == what)).cloned().collect::<Vec<_>>();
    let link = |document: &Value, row: usize, column: usize| json!({"slide_id":"slide-1","element_id":texts(document, ["label", "value"][column])[row]["id"],"field":"/text","source_id":source["id"],"source_sha256":source["sha256"],
        "locator":locators[row][column],"value":CITIES[row][column],"raw_value":cells[row][column],"transform":"display_scalar"});
    // For each city of the file the place at which its label is linked now, and that of its number.
    let linked = |output: &Value| {
        let (document, mut found) = (&output["document"], [["-"; 2]; 4].map(|links| links.map(String::from)));
        for binding in document["bindings"].as_array().unwrap() {
            assert_eq!(binding["stale"], false, "{binding}");
            let (row, column) = (0..4).flat_map(|row| [(row, 0), (row, 1)]).find(|(row, column)| locators[*row][*column] == binding["locator"]).unwrap();
            found[row][column] = texts(document, ["label", "value"][column]).iter().position(|element| element["id"] == binding["element_id"]).unwrap().to_string();
        }
        found.map(|links| links.concat()).join(" ")
    };
    for (index, preset) in std::iter::once(None).chain(PRESETS.map(Some)).enumerate() {
        let input = report(sections(&CITIES));
        let made = serde_json::to_value(compile_report_with(&input, &CompileOptions { design_preset: preset.map(str::to_owned) }).unwrap()).unwrap();
        let bindings: Vec<Value> = (0..4).flat_map(|row| [0, 1].map(|column| link(&json!({"deck": made["deck"]}), row, column))).collect();
        let document = run(json!({"op":"new_document","id":"cities","deck":made["deck"],"sources":[source],"bindings":bindings,"report":input}));
        let update = |document: &Value, metrics: &[[&str; 2]], other: Option<&str>| {
            let request = json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report(sections(metrics))});
            run(match other { Some(preset) => with(request, json!({"design_preset": preset})), None => request })
        };
        let [tokyo, osaka, kobe, nara] = CITIES;
        assert_eq!(linked(&update(&document, &CITIES, Some(PRESETS[index % 7]))), "00 11 22 33", "{preset:?}");
        for (metrics, expected) in [
            // Two cities with the same number change places, or all others move up.
            (vec![tokyo, kobe, osaka, nara], "00 22 11 33"), (vec![osaka, kobe, nara, tokyo], "33 00 11 22"), (vec![osaka, kobe, nara], "-- 00 11 22"),
            // One number is another by now, and one city is.
            (vec![["Tokyo", "14"], osaka, kobe, nara], "0- 11 22 33"), (vec![["Sendai", "14"], osaka, kobe, nara], "-- 11 22 33"),
            // Only the labels are others, as in a translated report.
            (vec![["東京", "12"], ["大阪", "8"], ["神戸", "8"], ["奈良", "3"]], "-0 -1 -2 -3"),
            // The same cities with other numbers are not from the file.
            (vec![["Tokyo", "1"], ["Osaka", "2"], ["Kobe", "4"], ["Nara", "5"]], "-- -- -- --"),
        ] {
            let output = update(&document, &metrics, None);
            assert_eq!(linked(&output), expected, "{preset:?}: {metrics:?}");
            let gone = expected.matches('-').count();
            assert!(if gone == 0 { unlinked(&output).is_empty() } else { unlinked(&output).starts_with(&format!("{gone} of the 8 values")) }, "{preset:?}: {metrics:?}: {}", output["issues"]);
        }
        // Somebody has called the second city otherwise on the slide, and has taken out the first one as well.
        let rename = json!({"op":"set_rich_text","slide_id":"slide-1","id":texts(&document, "label")[1]["id"],"paragraphs":[{"runs":[{"text":"Sakai"}]}]});
        let tile = ["label", "value"].map(|what| texts(&document, what)[0]["id"].clone());
        let first = json!({"op":"remove_elements","slide_id":"slide-1","ids":tile});
        for (operations, expected) in [(vec![rename.clone()], "00 11 22 33"), (vec![rename, first], "-- 11 22 33")] {
            let corrected = run(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":operations}))["document"].clone();
            assert_eq!(linked(&update(&corrected, &CITIES, None)), expected, "{preset:?}");
        }
    }
}

/// A number in a text says nothing without the name of its card, which a design may set as a text of its own, and neither do the author of a quote or a text in a
/// diagram without the rest. A link goes with all of it to where it stands now, also in another design, and a description with a text of the same lines. Where
/// something else stands there, they are named as lost.
#[test]
fn what_is_set_on_a_text_goes_with_its_card() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let source = run(json!({"op":"ingest","input":{"name":"cities.csv","format":"csv","base64":STANDARD.encode("City,Sales\nOsaka,8\nKobe,8\n")}}));
    let table = &source["tables"][0];
    // Where a slide says a word on a line of its own: the element and the field.
    let places = |slide: &Value, word: &str| elements(slide).into_iter().filter_map(|element| {
        let line = element["format"]["paragraphs"].as_array()?.iter().position(|line| line["runs"][0]["text"] == word)?;
        Some((element["id"].as_str().unwrap().to_owned(), format!("/format/paragraphs/{line}/runs/0/text")))
    }).collect::<Vec<_>>();
    let section = |layout: &str, title: &str, items: &[(&str, &str)]| json!({"title": title, "layout": layout, "items": items.iter().map(|(city, detail)| json!({"label": city, "detail": detail, "date": if layout == "timeline" { "May" } else { "" }})).collect::<Vec<_>>()});
    let quote = |title: &str, text: &str| json!({"title": title, "layout": "quote", "body": [text, "Osaka"]});
    let other = json!({"title": "Yes", "layout": "statement", "body": ["We start in November."]});
    let mut cases = Vec::new();
    for (design, layout, more, text) in [("public", "columns", &[][..], "s1-left"), ("dynamic", "columns", &[], "s1-left"), ("dynamic", "process", &[], "s1-step-1"), ("public", "columns", &[("Nara", "3"), ("Otsu", "4"), ("Tsu", "5")], "s1-detail-1")] {
        let cities = |title: &str, first: [&str; 2], number: &str| section(layout, title, &[&[(first[0], "8"), (first[1], number)][..], more].concat());
        let (same, five) = (cities("The cities", ["Osaka", "Kobe"], "8"), [("Tsu", "5"), ("Kobe", "8"), ("Osaka", "8"), ("Nara", "3"), ("Otsu", "4")]);
        cases.push((design, text, "8", same.clone(), vec![
            (design, json!([cities("Some cities", ["Osaka", "Kobe"], "8")]), Some((0, 0))), (design, json!([other, cities("The cities", ["Kobe", "Osaka"], "8")]), Some((1, 1))),
            (design, json!([cities("The cities", ["Osaka", "Kobe"], "9")]), Some((0, 0))), (design, json!([cities("The cities", ["Kyoto", "Kobe"], "8")]), None),
            ("public", json!([same]), Some((0, 0))), ("dynamic", json!([same]), Some((0, 0))), (design, json!([section(layout, "The cities", &five)]), Some((0, 1))),
        ]));
    }
    // In rows the names of the steps have numbers, which are others at another place.
    let long = "A longer explanation of this step. It needs two or three lines on the slide and says who does what until when.";
    let steps = |cities: &[(&str, &str)]| section("process", "The steps", &[cities, &[("Nara", long), ("Otsu", long), ("Tsu", long)]].concat());
    let (four, five, six) = (steps(&[("Osaka", "8")]), steps(&[("Kobe", "3"), ("Osaka", "8")]), steps(&[("Kobe", "3"), ("Kyoto", "4"), ("Osaka", "8")]));
    cases.push(("public", "s1-step-1", "8", four.clone(), vec![("public", json!([five]), Some((0, 0)))]));
    cases.push(("public", "s1-detail-2", "8", five, vec![("public", json!([six]), Some((0, 0))), ("public", json!([four]), Some((0, 0)))]));
    let events = |cities: [&str; 2]| section("timeline", "The cities", &cities.map(|city| (city, "8")));
    cases.push(("public", "s1-primary-", "8", events(["Osaka", "Kobe"]), vec![("public", json!([other, events(["Osaka", "Kobe"])]), Some((1, 0))), ("public", json!([events(["Kobe", "Osaka"])]), None)]));
    cases.push(("public", "s1-attribution", "Osaka", quote("A voice", "It works."), vec![("public", json!([quote("What they say", "It works.")]), Some((0, 0))), ("public", json!([quote("A voice", "It is fast.")]), None)]));
    // The link may be on the line or on the whole text of an element that has no other line.
    let field = |slide: &Value, (id, line): (String, String), word: &str, whole: bool| if whole && element(slide, &id)["text"] == word { (id, "/text".to_owned()) } else { (id, line) };
    for ((design, text, word, before, changes), whole) in cases.iter().flat_map(|case| [(case.clone(), false), (case.clone(), true)]) {
        let made = compiled(json!([before]), design);
        let (id, place) = field(&made["deck"]["slides"][0], places(&made["deck"]["slides"][0], word)[0].clone(), word, whole);
        assert!(id.starts_with(text), "{design} {id}: {before}");
        if whole && place != "/text" { continue; }
        let column = usize::from(word == "8");
        let binding = json!({"slide_id":"slide-1","element_id":id,"field":place,"source_id":source["id"],"source_sha256":source["sha256"],"locator":table["locators"][0][column],"value":word,"raw_value":table["rows"][0][column],"transform":"display_scalar"});
        let linked = run(json!({"op":"new_document","id":"cities","deck":made["deck"],"parts":made.get("parts").cloned().unwrap_or(json!([])),"sources":[source],"bindings":[binding],"report":report(json!([before]))}));
        let set = run(json!({"op":"set_accessibility","document":linked,"expected_revision":0,"slide_id":"slide-1","element_id":id,"metadata":{"description":"What Osaka has"}}))["document"].clone();
        for (other, sections, expected) in changes {
            let output = run(json!({"op":"update_report","document":set,"expected_revision":1,"report":report(sections.clone()),"design_preset":other}));
            let slides = output["document"]["deck"]["slides"].as_array().unwrap();
            let expected = expected.map(|(slide, place)| (format!("slide-{}", slide + 1), field(&slides[slide], places(&slides[slide], word)[place].clone(), word, whole)));
            let links: Vec<_> = output["document"]["bindings"].as_array().unwrap().iter().map(|link| ["slide_id", "element_id", "field"].map(|name| link[name].as_str().unwrap().to_owned())).map(|[slide, id, field]| (slide, (id, field))).collect();
            assert_eq!(links, expected.clone().into_iter().collect::<Vec<_>>(), "{design} {id}: {other} {sections}");
            assert_eq!(unlinked(&output).starts_with("1 of the 1 values"), expected.is_none(), "{}", output["issues"]);
            // The words of the text, of which there may be more or fewer in the design by now.
            let said = |slide: &Value, id: &str| element(slide, id)["text"].clone();
            let expected = expected.filter(|(slide, (now, _))| said(slides.iter().find(|other| other["id"] == *slide).unwrap(), now) == said(&made["deck"]["slides"][0], &id));
            let described: Vec<_> = slides.iter().flat_map(|slide| slide["review"]["accessibility"].as_object().into_iter().flatten().filter(|(_, set)| set["description"] == "What Osaka has").map(|(id, _)| (slide["id"].as_str().unwrap().to_owned(), id.clone()))).collect();
            assert_eq!(described, expected.iter().map(|(slide, (id, _))| (slide.clone(), id.clone())).collect::<Vec<_>>(), "{design} {id}: {other} {sections}");
            assert_eq!(output["issues"].to_string().contains(&format!("the description of {id} on slide 1")), expected.is_none(), "{}", output["issues"]);
        }
    }
}

/// A presentation of one section, `design` being empty for the fixed layout, in which each line of a text is linked to a cell of its own, except in the frame of the
/// slide. Each such text has a description. With `whole` the link of a text with one line is on the text and not on the line.
fn linked(section: &Value, design: &str, whole: bool) -> Value {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let options = if design.is_empty() { json!({}) } else { json!({"design_preset": design}) };
    let made = run(json!({"op":"compile","report":report(json!([section])),"options":options}));
    let mut places = Vec::new();
    for element in elements(&made["deck"]["slides"][0]) {
        let (id, text) = (element["id"].as_str().unwrap(), element["text"].as_str().unwrap_or_default());
        let framed = ["title", "footer", "page", "period"].contains(&id.strip_prefix("s1-").unwrap_or(id)) || id.starts_with("s1-marker-") || id.ends_with("-number");
        if text.is_empty() || framed { continue; }
        let lines = element["format"]["paragraphs"].as_array().filter(|lines| !lines.is_empty() && !(whole && lines.len() == 1));
        let Some(lines) = lines else { places.push((id, "/text".to_owned(), text)); continue };
        places.extend(lines.iter().enumerate().map(|(line, paragraph)| (id, format!("/format/paragraphs/{line}/runs/0/text"), paragraph["runs"][0]["text"].as_str().unwrap_or_default())));
    }
    // A cell of a file has no spaces at its ends, and a design may end a line behind one.
    places.retain(|(_, _, text)| !text.is_empty() && text.trim() == *text);
    assert!(places.len() > 1, "{:?}", ids(&made["deck"]["slides"][0]));
    let csv = places.iter().fold("Text,Place\n".to_owned(), |csv, (id, field, text)| format!("{csv}\"{text}\",{id}{}\n", field.replace('/', " ")));
    let source = run(json!({"op":"ingest","input":{"name":"texts.csv","format":"csv","base64":STANDARD.encode(csv)}}));
    let table = &source["tables"][0];
    let bindings: Vec<Value> = places.iter().enumerate().map(|(row, (id, field, text))| json!({"slide_id":"slide-1","element_id":id,"field":field,"source_id":source["id"],"source_sha256":source["sha256"],
        "locator":table["locators"][row][0],"value":text,"raw_value":table["rows"][row][0],"transform":"display_scalar"})).collect();
    let mut deck = made["deck"].clone();
    for (id, ..) in &places { deck["slides"][0]["review"]["accessibility"][*id] = json!({"description": format!("About {id}")}); }
    run(json!({"op":"new_document","id":"texts","deck":deck,"parts":made.get("parts").cloned().unwrap_or(json!([])),"sources":[source],"bindings":bindings,"report":report(json!([section]))}))
}

/// The links of a document by their cells: the element and the field.
fn places(document: &Value) -> Vec<[String; 3]> {
    let mut found: Vec<_> = document["bindings"].as_array().unwrap().iter().map(|link| ["locator", "element_id", "field"].map(|name| link[name].as_str().unwrap().to_owned())).collect();
    found.sort();
    found
}

/// The descriptions on the first slide that somebody has set.
fn descriptions(document: &Value) -> Vec<[String; 2]> {
    let set = document["deck"]["slides"][0]["review"]["accessibility"].as_object();
    set.into_iter().flatten().filter_map(|(id, set)| Some([id.clone(), set["description"].as_str().filter(|_| set["generated"] != true)?.to_owned()])).collect()
}

fn update(document: &Value, sections: Value) -> Value {
    execute_request(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report(sections)})).unwrap_or_else(|error| panic!("{error}"))
}

fn kpis(cards: &[[&str; 2]]) -> Value {
    json!({"preset": "list-horizontal/kpi-cards", "data": {"kind": "kpi_cards", "cards": cards.iter().map(|[label, value]| json!({"label": label, "value": value})).collect::<Vec<_>>()}})
}

/// Several texts of a slide can say the same, on one card, on several or in a diagram. Each of them keeps its own link and its own description.
#[test]
fn texts_that_say_the_same_keep_what_is_set_on_each() {
    let metric = |label: &str, value: &str, detail: &str| json!({"label": label, "value": value, "detail": detail});
    let sections = [
        json!({"title": "Twice", "layout": "columns", "items": [item("100", "100"), item("100", "100"), item("Osaka", "270")]}),
        json!({"title": "Twice", "layout": "columns", "items": [item("100", "100"), item("100", "100"), item("Osaka", "270"), item("270", "Osaka"), item("1. Plan", "270")]}),
        json!({"title": "Twice", "layout": "process", "items": [item("1. Plan", "June"), item("2. Plan", "June"), item("June", "June")]}),
        json!({"title": "Twice", "layout": "metrics", "metrics": [metric("Sales", "100", "100"), metric("Sales", "100", "up"), metric("100", "100", "Sales")]}),
        json!({"title": "Twice", "layout": "quote", "body": ["Abe", "Abe"]}),
        json!({"title": "Twice", "layout": "diagram", "part": kpis(&[["Sales", "100"], ["Sales", "100"], ["100", "Sales"]])}),
        json!({"title": "Twice", "layout": "diagram", "graph": {"nodes": [{"id": "title", "label": "Web"}, {"id": "b", "label": "Web"}, {"id": "a", "label": "Data"}], "edges": [{"id": "e", "source": "title", "target": "b", "label": "Web"}]}}),
    ];
    for section in &sections {
        for (design, whole) in ["public", "dynamic", "trust"].into_iter().flat_map(|design| [(design, false), (design, true)]) {
            let before = linked(section, design, whole);
            let output = update(&before, json!([with(section.clone(), json!({"title": "Once more"}))]));
            assert_eq!((places(&output["document"]), descriptions(&output["document"]), codes(&output)), (places(&before), descriptions(&before), Vec::new()), "{design} {section}");
        }
    }
}

/// "1. Platz" and "2. Platz" are two places. Only the numbers that a design has put in front of the names of steps say nothing.
#[test]
fn a_number_in_a_name_belongs_to_it() {
    let ranking = |cities: [&str; 3]| json!({"title": "Rangliste", "layout": "columns", "items": cities.iter().enumerate().map(|(index, city)| item(&format!("{}. Platz", index + 1), city)).collect::<Vec<_>>()});
    for design in ["public", "dynamic"] {
        let before = linked(&ranking(["Berlin", "Hamburg", "Bonn"]), design, false);
        let output = update(&before, json!([ranking(["Hamburg", "Berlin", "Bonn"])]));
        let third = |found: Vec<[String; 3]>| found.into_iter().filter(|[_, id, _]| id.contains("column-3")).collect::<Vec<_>>();
        assert_eq!((places(&output["document"]), codes(&output)), (third(places(&before)), vec!["SLIDE_REVIEW_REMOVED", "SOURCE_BINDINGS_REMOVED"]), "{design}");
        assert!(descriptions(&output["document"]).iter().all(|[id, _]| id.contains("column-3")), "{design}: {:?}", descriptions(&output["document"]));
        assert!(unlinked(&output).starts_with("4 of the 6 values"), "{}", unlinked(&output));
    }
}

/// A design ends the lines of a Japanese text itself, and at other places when the text gets another size. The card says the same nevertheless. A value that stands on
/// two lines has no field of its own any more, so its link is gone and named.
#[test]
fn the_end_of_a_line_is_no_change_of_a_card() {
    let steps = |last: &str| json!({"title": "都市ごとの売上", "layout": "process", "items": [item("東京本社", "1280\n利用している部署が増えています。"),
        item("大阪支社", "7275\n担当者の確認が 1 回で済みます。担当者を 2 人から 1 人にしました。申請から承認までの日数が短くなりました。"), item("神戸工場", last)]});
    let long = "640\n前の年より 12% 増えています。新しい店が 3 つ開きました。夜間の問い合わせには自動の応答で答えます。次の月には、ほかの都市にも同じ形を広げる予定です。担当者を 2 人から 1 人にしました。";
    for (design, [was, now]) in ["public", "stylish", "trust"].into_iter().flat_map(|design| [(design, ["640\n新しい店が 3 つ開きました。", long]), (design, [long, "640\n新しい店が 3 つ開きました。"])]) {
        // The name and the number of the steps, which stand on lines of their own.
        let all = linked(&steps(was), design, false);
        let short = |link: &&Value| ["東京本社", "1280", "大阪支社", "7275"].iter().any(|word| link["value"] == *word);
        let bindings: Vec<Value> = all["bindings"].as_array().unwrap().iter().filter(short).cloned().collect();
        assert_eq!(bindings.len(), 4, "{design}");
        let before = execute_request(json!({"op":"new_document","id":"steps","deck":all["deck"],"parts":all.get("parts").cloned().unwrap_or(json!([])),"sources":all["sources"],"bindings":bindings,"report":report(json!([steps(was)]))})).unwrap();
        let output = update(&before, json!([steps(now)]));
        let words = |document: &Value| document["bindings"].as_array().unwrap().iter().map(|link| {
            let (slide, id) = (&document["deck"]["slides"][0], link["element_id"].as_str().unwrap());
            (link["value"].clone(), element(slide, id)["text"].as_str().unwrap().split_whitespace().collect::<String>())
        }).collect::<Vec<_>>();
        assert_eq!(words(&output["document"]), words(&before), "{design}");
        let kept = descriptions(&output["document"]).len();
        assert_eq!(kept, descriptions(&before).iter().filter(|[id, _]| !element(&before["deck"]["slides"][0], id)["text"].as_str().unwrap().contains("神戸工場")).count(), "{design}");
    }

    // Here the line has ended at another place before.
    let section = json!({"title": "Two ways", "layout": "columns", "items": [item("Osaka", "800 people in two offices"), item("Kobe", "270")]});
    let made = linked(&section, "public", false);
    let slide = &made["deck"]["slides"][0];
    let at = slide["elements"].as_array().unwrap().iter().position(|element| element["text"] == "Osaka\n800 people in two offices").unwrap();
    let mut lines = slide["elements"][at]["format"]["paragraphs"].as_array().unwrap().clone();
    let mut rest = lines[1].clone();
    (lines[1]["runs"][0]["text"], rest["runs"][0]["text"], rest["continued"]) = (json!("800 people "), json!("in two offices"), json!(true));
    lines.push(rest);
    let path = |field: &str| format!("/deck/slides/0/elements/{at}/{field}");
    let links: Vec<Value> = made["bindings"].as_array().unwrap().iter().filter(|link| link["value"] != "800 people in two offices").cloned().collect();
    let broken = execute_request(json!({"op":"transaction","document":made,"transaction":{"expected_revision":0,"expected_hash":made["hash"],"operations":[
        {"op":"replace","path":"/bindings","value":links}, {"op":"replace","path":path("format/paragraphs"),"value":lines}, {"op":"replace","path":path("text"),"value":"Osaka\n800 people \nin two offices"}
    ]}})).unwrap()["document"].clone();
    let output = update(&broken, json!([section]));
    assert_eq!((places(&output["document"]), descriptions(&output["document"]), codes(&output)), (places(&broken), descriptions(&made), Vec::new()));
}

/// Somebody groups the texts of a card, puts one behind the others, changes the order in which they are read, takes a diagram apart or has a copy beside a card. No
/// word is another one, so everything that is set on them goes along.
#[test]
fn what_is_set_on_a_text_does_not_depend_on_the_arrangement() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let metrics = json!({"title": "The cities", "layout": "metrics", "metrics": [{"label": "Tokyo", "value": "1280"}, {"label": "Osaka", "value": "800"}, {"label": "Kobe", "value": "800"}]});
    let cities = [["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"], ["Nara", "640"], ["Otsu", "30"]].map(|[city, number]| item(city, number));
    let columns = |count: usize| json!({"title": "The cities", "layout": "columns", "items": cities[..count]});
    let quote = json!({"title": "A voice", "layout": "quote", "body": ["It works.", "Abe"]});
    let diagram = json!({"title": "The cities", "layout": "diagram", "part": kpis(&[["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "800"]])});
    for (section, design) in [(&metrics, ""), (&metrics, "public"), (&metrics, "dynamic"), (&columns(3), "dynamic"), (&columns(5), "public"), (&quote, "trust"), (&diagram, "trust")] {
        let before = linked(section, design, false);
        let step = |document: &Value, more: Value| { let output = run(with(json!({"document":document,"expected_revision":document["revision"],"slide_id":"slide-1"}), more)); output.pointer("/transaction/document").unwrap_or(&output["document"]).clone() };
        let top = |document: &Value| document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().map(|element| element["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let arranged = if section == &diagram {
            let group = before["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["type"] == "group").unwrap()["id"].clone();
            let apart = step(&step(&before, json!({"op":"detach_part","id":group})), json!({"op":"edit_selection","operation":{"op":"ungroup","ids":[group]}}));
            assert!(top(&apart).len() > top(&before).len() + 5);
            vec![("a diagram in its parts", apart)]
        } else {
            let own: Vec<String> = top(&before).into_iter().filter(|id| places(&before).iter().any(|[_, linked, _]| linked == id)).collect();
            let two = json!({"op":"edit_selection","operation":{"op":"group","ids":own[..2],"group_id":"my-group"}});
            let mut read = top(&before);
            read.reverse();
            vec![
                ("grouped", step(&before, two)), ("behind the others", step(&before, json!({"op":"edit_elements","operations":[{"op":"order","id":own[1],"index":0}]}))),
                ("read the other way round", step(&before, json!({"op":"set_reading_order","order":read}))), ("with a copy", step(&before, json!({"op":"edit_elements","operations":[{"op":"duplicate","id":own[0],"new_id":format!("{}-copy", own[0])}]}))),
            ]
        };
        for (what, arranged) in arranged {
            let output = update(&arranged, json!([with(section.clone(), json!({"title": "The cities in December"}))]));
            assert_eq!((places(&output["document"]), descriptions(&output["document"])), (places(&before), descriptions(&before)), "{design} {what}: {section}");
            // The copy is no part of the report, so its own links are gone with it.
            let (all, copied) = (places(&arranged).len(), places(&arranged).len() - places(&before).len());
            assert!(if copied == 0 { unlinked(&output).is_empty() } else { unlinked(&output).starts_with(&format!("{copied} of the {all} values")) }, "{design} {what}: {}", output["issues"]);
        }
    }
    // Of two metrics with one name the first one was taken off the slide.
    let section = json!({"title": "The cities", "layout": "metrics", "metrics": [{"label": "Sales", "value": "1280"}, {"label": "Sales", "value": "800"}, {"label": "Costs", "value": "30"}]});
    let before = linked(&section, "public", false);
    let first: Vec<Value> = elements(&before["deck"]["slides"][0]).iter().filter(|element| element["id"].as_str().unwrap().starts_with("s1-column-1")).map(|element| json!({"op":"remove","id":element["id"]})).collect();
    let shorter = run(json!({"op":"edit_elements","document":before,"expected_revision":0,"slide_id":"slide-1","operations":first}))["document"].clone();
    let left = |found: Vec<[String; 3]>| found.into_iter().filter(|[_, id, _]| !id.starts_with("s1-column-1")).collect::<Vec<_>>();
    assert_eq!(places(&update(&shorter, json!([with(section, json!({"title": "The cities in December"}))]))["document"]), left(places(&before)));
}

/// An icon belongs to its card. What the report says about it is on the slide anyway, and what somebody has said on the slide goes along with the card as long as that
/// says the same. An icon that the slide has only once is known by itself.
#[test]
fn the_description_of_an_icon_goes_with_its_card() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    // All cards have the same icon, or each city has one of its own.
    let offices = |cities: &[[&str; 2]], alt: &str, own: bool| json!([{"title": "Offices", "layout": "columns", "items": cities.iter().map(|[city, detail]| {
        let size = if own { 40 + city.bytes().map(u32::from).sum::<u32>() % 23 } else { 40 };
        let picture = if alt.is_empty() { icon(size) } else { with(picture(size, size), json!({"alt": format!("{alt} {city}")})) };
        with(item(city, detail), json!({"icon": picture}))
    }).collect::<Vec<_>>()}]);
    let [tokyo, osaka, kobe] = [["Tokyo", "12 people"], ["Osaka", "8 people"], ["Kobe", "3 people"]];
    // The city of each card with the description of its icon.
    let shown = |document: &Value| {
        let slide = &document["deck"]["slides"][0];
        (1..=3).map(|card| {
            let on: Vec<_> = elements(slide).into_iter().filter(|element| element["id"].as_str().unwrap().starts_with(&format!("s1-column-{card}"))).collect();
            let city = ["Tokyo", "Osaka", "Kobe", "Kyoto"].into_iter().find(|city| on.iter().any(|element| element["text"].as_str().is_some_and(|text| text.starts_with(city)))).unwrap();
            format!("{city}: {}", on.iter().find(|element| element["type"] == "picture").unwrap()["alt"].as_str().unwrap())
        }).collect::<Vec<_>>()
    };
    for design in ["public", "dynamic"] {
        let made = |sections: &Value| document(&compiled(sections.clone(), design), &report(sections.clone()));
        let before = made(&offices(&[tokyo, osaka, kobe], "Building in", false));
        assert_eq!(shown(&before), ["Tokyo: Building in Tokyo", "Osaka: Building in Osaka", "Kobe: Building in Kobe"]);
        let output = update(&before, offices(&[osaka, tokyo, kobe], "Building in", false));
        assert_eq!((shown(&output["document"]), codes(&output)), (vec!["Osaka: Building in Osaka".to_owned(), "Tokyo: Building in Tokyo".into(), "Kobe: Building in Kobe".into()], Vec::new()), "{design}");

        for (own, cities, expected) in [
            (false, [osaka, tokyo, kobe], Some(1)), (false, [osaka, kobe, ["Tokyo", "14 people"]], None), (false, [["Kyoto", "12 people"], osaka, kobe], None),
            (true, [osaka, kobe, tokyo], Some(2)), (true, [osaka, kobe, ["Tokyo", "14 people"]], Some(2)),
        ] {
            let before = made(&offices(&[tokyo, osaka, kobe], "", own));
            let icon = elements(&before["deck"]["slides"][0]).into_iter().find(|element| element["type"] == "picture").unwrap()["id"].clone();
            let described = run(json!({"op":"set_accessibility","document":before,"expected_revision":0,"slide_id":"slide-1","element_id":icon,"metadata":{"description":"Where we started"}}))["document"].clone();
            let output = update(&described, offices(&cities, "", own));
            let mut words = [cities[0][0], cities[1][0], cities[2][0]].map(|city| format!("{city}: "));
            if let Some(card) = expected { words[card] += "Where we started"; }
            assert_eq!((shown(&output["document"]), codes(&output)), (words.to_vec(), if expected.is_some() { vec![] } else { vec!["SLIDE_REVIEW_REMOVED"] }), "{design} {own} {cities:?}");
        }
    }
}

/// The report marks some of its icons as decoration and describes others. These marks are those of the changed report, and one that somebody has taken away or
/// replaced on the slide stays as it is there.
#[test]
fn the_marks_of_a_report_are_its_own_until_somebody_changes_them() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let [forms, training, support] = [["Forms", "All forms are online."], ["Training", "All teams have had theirs."], ["Support", "The desk is open."]];
    let marks = |deck: &Value| {
        let slide = &deck["slides"][0];
        let pictures: Vec<_> = elements(slide).into_iter().filter(|element| element["type"] == "picture").map(|element| (element["id"].clone(), element["alt"].clone())).collect();
        (pictures, slide["review"]["accessibility"].clone())
    };
    for (layout, design) in ["columns", "process", "closing"].into_iter().flat_map(|layout| ["public", "dynamic", "luxury"].map(|design| (layout, design))) {
        // The same icon is on each card, with a description on the first one.
        let ready = |cards: [[&str; 2]; 3], word: &str| {
            let items: Vec<Value> = cards.iter().enumerate().map(|(at, [label, detail])| with(item(label, detail), json!({"icon": if at == 0 { with(picture(24, 24), json!({"alt": "Done"})) } else { icon(24) }}))).collect();
            json!([{"title": "What is ready", "layout": layout, "items": items}, {"title": "Then", "layout": "statement", "body": [format!("We start {word}.")]}])
        };
        let (before, after) = (ready([forms, training, support], "today"), ready([training, forms, support], "today"));
        let own = document(&compiled(before.clone(), design), &report(before));
        let output = update(&own, after.clone());
        assert_eq!((marks(&output["document"]["deck"]), codes(&output)), (marks(&compiled(after, design)["deck"]), Vec::new()), "{layout} {design}");

        let second = elements(&own["deck"]["slides"][0]).into_iter().filter(|element| element["type"] == "picture").nth(1).unwrap()["id"].clone();
        for metadata in [json!({"decorative": false}), json!({}), Value::Null, json!({"description": "A form"})] {
            let set = run(json!({"op":"set_accessibility","document":own,"expected_revision":0,"slide_id":"slide-1","element_id":second,"metadata":metadata}))["document"].clone();
            assert_ne!(marks(&set["deck"]), marks(&own["deck"]), "{layout} {design} {metadata}");
            let output = update(&set, ready([forms, training, support], "tomorrow"));
            assert_eq!((marks(&output["document"]["deck"]), codes(&output)), (marks(&set["deck"]), Vec::new()), "{layout} {design} {metadata}");
        }
    }
}

/// Every design has the icons in its own colors, so the same drawing in another color is the same icon, on a card and in a diagram. Another drawing is another one.
#[test]
fn an_icon_in_another_color_keeps_its_description() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let drawing = |[red, green, blue]: [u8; 3], step: u32| {
        let pixels = image::RgbaImage::from_fn(24, 24, |x, y| image::Rgba([red, green, blue, if (x / step + y) % 3 == 0 { 0 } else { (x * 11).min(255) as u8 }]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        json!({"base64": STANDARD.encode(bytes.into_inner()), "mime_type": "image/png", "alt": "", "decorative": true})
    };
    let (blue, red) = ([30, 90, 200], [180, 40, 40]);
    // Three cards, and five that are the rows of one diagram.
    for count in [3, 5] {
        let cards = |color: [u8; 3], step: u32| {
            let cities = ["Tokyo", "Osaka", "Kobe", "Nara", "Kyoto"];
            let items: Vec<Value> = cities[..count].iter().enumerate().map(|(at, city)| with(item(city, &format!("It has {} rooms and a garden.", at + 12)), json!({"icon": drawing(color, step + at as u32)}))).collect();
            json!([{"title": "Offices", "layout": "columns", "items": items}])
        };
        let own = document(&compiled(cards(blue, 1), "public"), &report(cards(blue, 1)));
        let icons = |document: &Value| elements(&document["deck"]["slides"][0]).into_iter().filter(|element| element["type"] == "picture").map(|element| [element["id"].clone(), element["alt"].clone()]).collect::<Vec<_>>();
        let set = run(json!({"op":"set_accessibility","document":own,"expected_revision":0,"slide_id":"slide-1","element_id":icons(&own)[1][0],"metadata":{"description":"Where we started"}}))["document"].clone();
        for (sections, design, kept) in [(cards(red, 1), "public", true), (cards(red, 1), "trust", true), (cards(blue, 6), "public", false)] {
            let output = run(json!({"op":"update_report","document":set,"expected_revision":set["revision"],"report":report(sections),"design_preset":design}));
            let mut expected = vec![""; count];
            if kept { expected[1] = "Where we started"; }
            let found: Vec<Value> = icons(&output["document"]).into_iter().map(|[_, alt]| alt).collect();
            assert_eq!((found, codes(&output)), (expected.into_iter().map(Value::from).collect(), if kept { vec![] } else { vec!["SLIDE_REVIEW_REMOVED"] }), "{count} {design} {kept}");
        }
    }
}

/// The number of a page is another one behind a new slide, and is a decoration as before if somebody has marked it so. A table that somebody has put beside the one of
/// the report does not take its headers away.
#[test]
fn a_mark_stays_with_the_frame_and_the_headers_with_their_table() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let statement = |title: &str| json!({"title": title, "layout": "statement", "body": [format!("We start in {title}.")]});
    let table = json!({"title": "Hours", "layout": "table", "rows": [["Team", "Hours"], ["Sales", "12"], ["Support", "18"]]});
    let sections = json!([statement("May"), statement("June")]);
    let made = document(&compiled(sections.clone(), "trust"), &report(sections));
    let marked = run(json!({"op":"set_accessibility","document":made,"expected_revision":0,"slide_id":"slide-2","element_id":"s2-page","metadata":{"decorative":true}}))["document"].clone();
    let output = update(&marked, json!([statement("April"), statement("May"), statement("June")]));
    assert_eq!((&output["document"]["deck"]["slides"][2]["review"]["accessibility"]["s3-page"]["decorative"], codes(&output)), (&json!(true), Vec::new()));

    let plain = document(&run(json!({"op":"compile","report":report(json!([table]))})), &report(json!([table])));
    let of = |document: &Value| elements(&document["deck"]["slides"][0]).into_iter().find(|element| element["type"] == "table").unwrap().clone();
    let own = with(of(&plain), json!({"id": "my-table", "rows": [["Team", "Days"], ["Sales", "2"], ["Support", "3"]], "y": 560.0, "height": 90.0}));
    let both = run(json!({"op":"transaction","document":plain,"transaction":{"expected_revision":0,"expected_hash":plain["hash"],"operations":[{"op":"add","path":"/deck/slides/0/elements/-","value":own}]}}))["document"].clone();
    let set = run(json!({"op":"set_table_headers","document":both,"expected_revision":1,"slide_id":"slide-1","element_id":of(&plain)["id"],"policy":"both"}))["document"].clone();
    let output = run(json!({"op":"update_report","document":set,"expected_revision":2,"report":report(json!([table])),"design_preset":"trust"}));
    assert_eq!((&output["document"]["deck"]["slides"][0]["review"]["table_headers"], codes(&output)), (&json!({of(&output["document"])["id"].as_str().unwrap(): "both"}), Vec::new()));
}

/// The document after these operations on it.
fn edited(document: &Value, operations: Vec<Value>) -> Value {
    let request = json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}});
    execute_request(request).unwrap_or_else(|error| panic!("{error}"))["document"].clone()
}

/// The document with a description of each of these elements of its first slide, which has some already.
fn described(document: &Value, ids: &[impl AsRef<str>]) -> Value {
    edited(document, ids.iter().map(|id| { let id = id.as_ref(); json!({"op":"add","path":format!("/deck/slides/0/review/accessibility/{id}"),"value":{"description":format!("About {id}")}}) }).collect())
}

/// All words of a diagram can be there again, one behind the other as before, while one of them stands in another cell or on another arrow, or while a bar is longer.
/// What was set in the diagram is about something else then, so all of it is gone and named. Another title, another look and more space beside a word change nothing.
#[test]
fn a_diagram_is_the_same_only_if_its_boxes_and_arrows_are() {
    let diagram = |preset: &str, data: Value| json!({"title": "The load", "layout": "diagram", "part": {"preset": preset, "data": data}});
    let matrix = |cells: [[&str; 2]; 2]| diagram("matrix/balanced", json!({"kind": "matrix", "columns": ["2025", "2026"], "rows": ["North", "South"], "cells": cells}));
    let lanes = |first: &str, second: &str| diagram("flow/swimlane", json!({"kind": "swimlane", "lanes": ["Sales", "Stock"], "steps": [{"id": "a", "label": "Check", "lane": 0, "shape": "decision"}, {"id": "b", "label": "Refuse", "lane": 0}, {"id": "c", "label": "Ship", "lane": 1}], "flows": [{"from": "a", "to": "b", "label": first}, {"from": "a", "to": "c", "label": second}]}));
    let journey = |cells: [&str; 3]| diagram("flow/journey", json!({"kind": "journey", "stages": ["Search", "Order", "Return"], "rows": [{"label": "Calls", "cells": cells}]}));
    let plan = |end: usize| diagram("gantt-chart/balanced", json!({"kind": "timeline", "periods": ["Q1", "Q2", "Q3"], "tasks": [{"label": "Design", "start": 0, "end": end}, {"label": "Build", "start": 1, "end": 3}]}));
    let steps = |look: Value| diagram("flow/open-steps", with(json!({"kind": "open_steps", "steps": [{"label": "Plan", "detail": "800"}, {"label": "Build", "detail": "270"}]}), look));
    let graph = |edges: [[&str; 3]; 2]| {
        let edges: Vec<Value> = edges.iter().enumerate().map(|(at, [source, target, label])| json!({"id": format!("e{at}"), "source": source, "target": target, "label": label})).collect();
        json!({"title": "The load", "layout": "diagram", "graph": {"nodes": [{"id": "a", "label": "Web"}, {"id": "b", "label": "Search"}, {"id": "c", "label": "Data"}], "edges": edges}})
    };
    // A design sets five long entries as the rows of one diagram. Two of them have the same icon.
    let offices = |icons: [usize; 2], space: &str| {
        let entry = |city: &str| item(&format!("{city}{space}"), &format!("{space}has a team of its own that answers calls from the whole region every day"));
        let entries: Vec<Value> = ["Tokyo", "Osaka", "Kobe", "Nara", "Kyoto"].iter().enumerate().map(|(at, city)| if icons.contains(&at) { with(entry(city), json!({"icon": icon(40)})) } else { entry(city) }).collect();
        json!({"title": "The load", "layout": "columns", "items": entries})
    };
    // Each text of the diagram is linked and described, and so is all that has no words, the diagram itself included.
    let set = |section: &Value| {
        let made = linked(section, "public", false);
        let silent: Vec<_> = elements(&made["deck"]["slides"][0]).into_iter().filter(|element| element["text"].as_str().unwrap_or_default().is_empty()).map(|element| element["id"].as_str().unwrap()).collect();
        assert!(silent.contains(&"s1-primary"), "{silent:?}");
        described(&made, &silent)
    };
    let moved = [
        (matrix([["800", ""], ["", "270"]]), matrix([["", "800"], ["", "270"]])), (lanes("800", ""), lanes("", "800")), (journey(["800", "", ""]), journey(["", "800", ""])), (plan(1), plan(2)),
        (graph([["a", "b", "800"], ["b", "c", ""]]), graph([["b", "c", "800"], ["a", "b", ""]])), (graph([["a", "b", "800"], ["b", "c", ""]]), graph([["a", "b", ""], ["b", "c", "800"]])),
        (offices([0, 1], ""), offices([1, 2], "")),
    ];
    for (was, now) in &moved {
        let before = set(was);
        let (output, count) = (update(&before, json!([now])), places(&before).len());
        assert_eq!((places(&output["document"]), descriptions(&output["document"]), codes(&output)), (Vec::new(), Vec::new(), vec!["SLIDE_REVIEW_REMOVED", "SOURCE_BINDINGS_REMOVED"]), "{now}");
        assert!(unlinked(&output).starts_with(&format!("{count} of the {count} values")), "{}", unlinked(&output));
    }
    // What each link and each description is about: the words of its element, and which one of those of its type with these words it is.
    let about = |document: &Value| {
        let slide = &document["deck"]["slides"][0];
        let said = |element: &Value| (element["type"].as_str().unwrap().to_owned(), element["text"].as_str().unwrap_or_default().split_whitespace().collect::<String>());
        let which = |id: &str| { let own = said(element(slide, id)); let at = elements(slide).into_iter().filter(|other| said(other) == own).position(|other| other["id"] == id); (own, at) };
        let links: Vec<_> = places(document).into_iter().map(|[cell, id, field]| (cell, which(&id), field)).collect();
        let mut words: Vec<_> = descriptions(document).into_iter().map(|[id, words]| (words, which(&id))).collect();
        words.sort();
        (links, words)
    };
    let mut same: Vec<(Value, Value, &str)> = moved.iter().flat_map(|(was, _)| [(was.clone(), with(was.clone(), json!({"title": "December"})), "public"), (was.clone(), was.clone(), "trust")]).collect();
    same.extend([(steps(json!({})), steps(json!({"accent": "B3261E"})), "public"), (offices([0, 1], ""), offices([0, 1], " "), "public")]);
    for (was, now, design) in &same {
        let before = set(was);
        let output = execute_request(json!({"op":"update_report","document":before,"expected_revision":before["revision"],"report":report(json!([now])),"design_preset":design})).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!((about(&output["document"]), codes(&output)), (about(&before), Vec::new()), "{design} {now}");
    }
}

/// Somebody has marked all that has no words on a slide as a decoration. Where the changed report has words now, the mark would hide them, so it is gone and named.
#[test]
fn a_mark_never_hides_words() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let silent = |slide: &Value| -> Vec<String> { elements(slide).into_iter().filter(|element| element["type"] != "table" && element["text"].as_str().unwrap_or_default().is_empty()).map(|element| element["id"].as_str().unwrap().to_owned()).collect() };
    let cities = [["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]];
    let metrics = json!({"title": "Sales", "layout": "metrics", "metrics": cities.map(|[label, value]| json!({"label": label, "value": value}))});
    let columns = json!({"title": "Sales", "layout": "columns", "items": cities.map(|[label, detail]| item(label, detail))});
    let table = json!({"title": "Sales", "layout": "table", "rows": [["City", "Sales"], ["Tokyo", "1280"]]});
    let told = |section: &Value| with(section.clone(), json!({"body": ["Kobe is not counted."]}));
    // Without a design a slide has an empty text for the words below its content.
    let [text, cards]: [&[&str]; 2] = [&["body"], &["s1-column-1", "s1-column-2", "s1-column-3"]];
    for (design, was, now, lost) in [("", &table, told(&table), text), ("", &metrics, told(&metrics), text), ("public", &metrics, columns.clone(), cards), ("dynamic", &metrics, columns.clone(), cards)] {
        let options = if design.is_empty() { json!({}) } else { json!({"design_preset": design}) };
        let mut marked = document(&run(json!({"op":"compile","report":report(json!([was])),"options":options})), &report(json!([was])));
        let mut expected = silent(&marked["deck"]["slides"][0]);
        assert!(lost.iter().all(|id| expected.contains(&id.to_string())), "{expected:?}");
        for id in &expected { marked = run(json!({"op":"set_accessibility","document":marked,"expected_revision":marked["revision"],"slide_id":"slide-1","element_id":id,"metadata":{"decorative":true}}))["document"].clone(); }
        let output = update(&marked, json!([now]));
        let slide = &output["document"]["deck"]["slides"][0];
        let mut marks: Vec<String> = slide["review"]["accessibility"].as_object().into_iter().flatten().filter(|(_, set)| set["decorative"] == true && set["generated"] != true).map(|(id, _)| id.clone()).collect();
        expected.retain(|id| !lost.contains(&id.as_str()));
        marks.sort(); expected.sort();
        assert_eq!((&marks, codes(&output)), (&expected, vec!["SLIDE_REVIEW_REMOVED"]), "{design} {now}");
        assert!(marks.iter().all(|id| silent(slide).contains(id)) && lost.iter().all(|id| !silent(slide).contains(&id.to_string())), "{design} {now}");
        for id in lost { assert!(output["issues"].to_string().contains(&format!("the mark of {id} as a decoration on slide 1")), "{design} {id}: {}", output["issues"]); }
    }
}

/// Somebody has put a word right on the slide, or a text of their own beside the others. The section says what it said before, so all links are still there, and so
/// are the descriptions of all other texts.
#[test]
fn what_somebody_has_corrected_on_the_slide_ends_no_link() {
    let cities = [["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]];
    let columns = json!({"title": "The cities", "layout": "columns", "items": cities.map(|[label, detail]| item(label, detail))});
    let metrics = json!({"title": "The cities", "layout": "metrics", "metrics": cities.map(|[label, value]| json!({"label": label, "value": value}))});
    let weeks: Vec<Value> = ["Plan", "Build", "Tset", "Ship", "Learn"].iter().enumerate().map(|(at, label)| with(item(label, &format!("{}00 hours", at + 1)), json!({"date": format!("Week {}", at + 1)}))).collect();
    let plan = json!({"title": "The plan", "layout": "timeline", "items": weeks});
    // The title of the report stands in the footer.
    let renamed = |document: &Value, section: &Value| execute_request(json!({"op":"update_report","document":document,"expected_revision":document["revision"],
        "report":with(json!(report(json!([section]))), json!({"title": "Search in December"}))})).unwrap_or_else(|error| panic!("{error}"));
    for (section, design, word, right) in [(&plan, "public", "Tset", "Test"), (&columns, "public", "Osaka", "Osaka City"), (&columns, "dynamic", "Osaka", "Osaka City"), (&metrics, "public", "Osaka", "Osaka City"), (&metrics, "dynamic", "Osaka", "Osaka City")] {
        let before = linked(section, design, false);
        let slide = &before["deck"]["slides"][0];
        let link = before["bindings"].as_array().unwrap().iter().find(|link| link["value"] == word).unwrap_or_else(|| panic!("{word} has no link in {design}"));
        let (id, field) = (link["element_id"].as_str().unwrap(), link["field"].as_str().unwrap());
        // A text of a diagram stands in its group.
        let path = slide["elements"].as_array().unwrap().iter().enumerate().find_map(|(at, own)| {
            if own["id"] == id { return Some(format!("/deck/slides/0/elements/{at}")); }
            own["children"].as_array()?.iter().position(|child| child["id"] == id).map(|child| format!("/deck/slides/0/elements/{at}/children/{child}"))
        }).unwrap_or_else(|| panic!("{id} is not on the slide"));
        let text = element(slide, id)["text"].as_str().unwrap().replace(word, right);
        let corrected = edited(&before, vec![json!({"op":"replace","path":format!("{path}{field}"),"value":right}), json!({"op":"replace","path":format!("{path}/text"),"value":text})]);
        let output = renamed(&corrected, section);
        let others = descriptions(&before).into_iter().filter(|[own, _]| own != id).collect::<Vec<_>>();
        assert_eq!((places(&output["document"]), descriptions(&output["document"]), codes(&output)), (places(&before), others, vec!["SLIDE_REVIEW_REMOVED"]), "{design} {section}: {}", output["issues"]);
    }
    // A design calls the caption of a picture and the name in a card like this.
    for (section, design, id) in [(&plan, "public", "s1-primary-caption"), (&columns, "public", "s1-column-2-label"), (&columns, "dynamic", "s1-column-2-label"), (&metrics, "public", "s1-column-2-detail")] {
        let before = linked(section, design, false);
        let own = json!({"type":"text","id":id,"x":40.0,"y":600.0,"width":300.0,"height":30.0,"text":"As of June","font_size":14.0,"color":"202426","bold":false});
        let output = renamed(&edited(&before, vec![json!({"op":"add","path":"/deck/slides/0/elements/-","value":own})]), section);
        assert_eq!((places(&output["document"]), descriptions(&output["document"]), codes(&output)), (places(&before), descriptions(&before), Vec::new()), "{design} {id}");
        assert!(!words(&output["document"]["deck"]["slides"][0]).contains("As of June"), "{design} {id}");
    }
}

/// A description goes along with its card, and a mark stays at its place. Where both would end on one element, the mark goes with its card as well.
#[test]
fn two_settings_never_end_on_one_element() {
    let cities = [["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]];
    let offices = |order: [usize; 3]| json!({"title": "Offices", "layout": "columns", "items": order.map(|at| { let [city, number] = cities[at]; with(item(city, number), json!({"icon": icon(40 + at as u32)})) })});
    let before = described(&linked(&offices([0, 1, 2]), "public", false), &["s1-column-1-icon-disc"]);
    let marked = edited(&before, vec![json!({"op":"add","path":"/deck/slides/0/review/accessibility/s1-column-2-icon-disc","value":{"decorative":true}})]);
    let output = update(&marked, json!([offices([1, 0, 2])]));
    let set = &output["document"]["deck"]["slides"][0]["review"]["accessibility"];
    let [first, second] = [&set["s1-column-1-icon-disc"], &set["s1-column-2-icon-disc"]];
    assert_eq!((&first["decorative"], &second["description"], codes(&output)), (&json!(true), &json!("About s1-column-1-icon-disc"), Vec::new()), "{set}");
    assert_eq!((places(&output["document"]).len(), descriptions(&output["document"]).len()), (places(&marked).len(), descriptions(&marked).len()), "{set}");
}

/// Some designs set metrics without a ground. The disc behind an icon is still the one of its card, wherever this stands.
#[test]
fn what_has_no_words_is_known_by_its_role_on_the_card() {
    let tile = |city: &str, value: &str, size| json!({"label": city, "value": value, "icon": icon(size)});
    let sales = |tiles: [Value; 2]| json!({"title": "Sales", "layout": "metrics", "metrics": tiles});
    let [tokyo, osaka] = [tile("Tokyo", "1280", 40), tile("Osaka", "800", 41)];
    let before = described(&linked(&sales([tokyo.clone(), osaka.clone()]), "trust", false), &["s1-left", "s1-left-icon-disc"]);
    let request = |design: &str| json!({"op":"update_report","document":before,"expected_revision":before["revision"],"report":report(json!([sales([osaka.clone(), tokyo.clone()])])),"design_preset":design});
    for (design, ground) in [("public", true), ("luxury", false)] {
        let output = execute_request(request(design)).unwrap_or_else(|error| panic!("{error}"));
        let set: Vec<_> = descriptions(&output["document"]).into_iter().filter(|[_, words]| words == "About s1-left" || words == "About s1-left-icon-disc").collect();
        let expected = [["s1-right", "About s1-left"], ["s1-right-icon-disc", "About s1-left-icon-disc"]].map(|entry| entry.map(str::to_owned));
        assert_eq!(set, expected[usize::from(!ground)..], "{design}");
        assert_eq!(output["issues"].to_string().contains("the description of s1-left on slide 1"), !ground, "{design}: {}", output["issues"]);
    }
}

/// A slide with a card or a metric for each of these names with its number. A metric has one more line about its name.
fn cities(layout: &str, entries: &[[&str; 2]]) -> Value {
    if layout == "metrics" {
        return json!({"title": "The cities", "layout": layout, "metrics": entries.iter().map(|[label, value]| json!({"label": label, "value": value, "detail": format!("since {label}")})).collect::<Vec<_>>()});
    }
    json!({"title": "The cities", "layout": layout, "items": entries.iter().map(|[label, detail]| item(label, detail)).collect::<Vec<_>>()})
}

/// A presentation of one section on which nothing is linked or set, `design` being empty for the fixed layout.
fn made(section: &Value, design: &str) -> Value {
    let (input, options) = (report(json!([section])), if design.is_empty() { json!({}) } else { json!({"design_preset": design}) });
    document(&execute_request(json!({"op":"compile","report":input,"options":options})).unwrap_or_else(|error| panic!("{error}")), &input)
}

/// The document after somebody has written other lines for these ones on its first slide, two for one or an empty one as well. Each element that has the line `gone`, or
/// whose name begins with it, is taken out.
fn by_hand(document: &Value, lines: &[(&str, &str)], gone: &str) -> Value {
    let other = |text: &str| text.split('\n').map(|line| lines.iter().find(|(was, _)| *was == line).map_or(line, |(_, now)| *now)).collect::<Vec<_>>().join("\n");
    let written: Vec<Value> = elements(&document["deck"]["slides"][0]).into_iter().filter_map(|own| {
        let (was, now) = (own["text"].as_str()?, other(own["text"].as_str()?));
        let paragraphs: Vec<Value> = now.split('\n').map(|line| json!({"runs": [{"text": line}]})).collect();
        (was != now).then(|| json!({"op":"set_rich_text","slide_id":"slide-1","id":own["id"],"paragraphs":paragraphs}))
    }).collect();
    let mut next = document.clone();
    if !written.is_empty() {
        let request = json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":written});
        next = execute_request(request).unwrap_or_else(|error| panic!("{error}"))["document"].clone();
    }
    if gone.is_empty() { return next; }
    // A text of a diagram stands in its group.
    fn left(list: &Value, out: &dyn Fn(&Value) -> bool) -> Vec<Value> {
        list.as_array().unwrap().iter().filter(|own| !out(own)).map(|own| if own["children"].is_array() { with(own.clone(), json!({"children": left(&own["children"], out)})) } else { own.clone() }).collect()
    }
    let out = |own: &Value| own["id"].as_str().unwrap().starts_with(gone) || own["text"].as_str().is_some_and(|text| text.split('\n').any(|line| line == gone));
    let slide = &next["deck"]["slides"][0];
    let (mut review, mut bindings) = (slide["review"].clone(), next["bindings"].as_array().unwrap().clone());
    for own in elements(slide).into_iter().filter(|own| out(own)) {
        review["accessibility"].as_object_mut().unwrap().remove(own["id"].as_str().unwrap());
        bindings.retain(|link| link["element_id"] != own["id"]);
    }
    edited(&next, vec![
        json!({"op":"replace","path":"/bindings","value":bindings}), json!({"op":"replace","path":"/deck/slides/0/review","value":review}),
        json!({"op":"replace","path":"/deck/slides/0/elements","value":left(&slide["elements"], &out)}),
    ])
}

/// The document with a link from this line of its first slide to the only cell of another file, in place of the link that it has.
fn tied(document: &Value, line: &str) -> Value {
    let (id, field) = elements(&document["deck"]["slides"][0]).into_iter().find_map(|own| {
        let at = own["format"]["paragraphs"].as_array().into_iter().flatten().position(|paragraph| paragraph["runs"][0]["text"] == line);
        let field = at.map(|at| format!("/format/paragraphs/{at}/runs/0/text")).or_else(|| (own["text"] == line).then(|| "/text".to_owned()))?;
        Some((&own["id"], field))
    }).unwrap_or_else(|| panic!("no text has the line {line}"));
    let source = execute_request(json!({"op":"ingest","input":{"name":"later.csv","format":"csv","base64":STANDARD.encode(format!("Text\n\"{line}\"\n"))}})).unwrap_or_else(|error| panic!("{error}"));
    let table = &source["tables"][0];
    let mut bindings = document["bindings"].as_array().unwrap().clone();
    bindings.retain(|other| other["element_id"] != *id || other["field"] != field.as_str());
    bindings.push(json!({"slide_id":"slide-1","element_id":id,"field":field,"source_id":source["id"],"source_sha256":source["sha256"],"locator":table["locators"][0][0],"value":line,"raw_value":table["rows"][0][0],"transform":"display_scalar"}));
    edited(document, vec![json!({"op":"add","path":"/sources/-","value":source}), json!({"op":"replace","path":"/bindings","value":bindings})])
}

/// The document after somebody has set this on an element of its first slide.
fn setting(document: &Value, id: &str, metadata: Value) -> Value {
    execute_request(json!({"op":"set_accessibility","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","element_id":id,"metadata":metadata})).unwrap_or_else(|error| panic!("{id}: {error}"))["document"].clone()
}

/// How many descriptions and marks the answer names as gone: three of them, and the number of the others.
fn unset(output: &Value) -> usize {
    let Some(issue) = output["issues"].as_array().unwrap().iter().find(|issue| issue["code"] == "SLIDE_REVIEW_REMOVED") else { return 0 };
    let list = issue["message"].as_str().unwrap().split("as they were before: ").nth(1).unwrap().split(';').next().unwrap();
    let more: usize = list.strip_suffix(" more").and_then(|list| list.rsplit(' ').next()?.parse().ok()).unwrap_or(0);
    more + ["the description of ", "the mark of "].iter().map(|what| list.matches(what).count()).sum::<usize>()
}

/// The words of an element of the first slide.
fn text(document: &Value, id: &str) -> Value { element(&document["deck"]["slides"][0], id)["text"].clone() }

/// Each description that was on a text of `before` is on one with the same words now, or the answer names it as gone.
fn kept_or_named(before: &Value, output: &Value) {
    let (was, now) = (descriptions(before), descriptions(&output["document"]));
    for [id, words] in &now {
        let own = &was.iter().find(|[_, other]| other == words).unwrap()[0];
        assert_eq!(text(&output["document"], id), text(before, own), "{words} is on {id}");
    }
    assert_eq!(now.len() + unset(output), was.len(), "{}", output["issues"]);
}

/// Somebody corrects texts on a slide, writes one line more, empties a text or takes a card out. As long as only the title of the report changes, the slide says
/// again what it said when it was made. So all links that are still there have their places again, whatever stands there by now. Only the texts that somebody has
/// written lose their descriptions, which are named.
#[test]
fn whatever_somebody_has_written_on_a_slide_its_links_are_there_again() {
    let [tokyo, osaka, kobe] = [["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]];
    let [cards, tiles] = ["columns", "metrics"].map(|layout| cities(layout, &[tokyo, osaka, kobe]));
    let [same_cards, same_tiles] = ["columns", "metrics"].map(|layout| cities(layout, &[osaka, osaka, kobe]));
    let steps: Vec<Value> = ["Plan", "Build", "Tset", "Ship", "Learn"].iter().enumerate().map(|(at, label)| with(item(label, &format!("{}00 hours", at + 1)), json!({"date": format!("Week {}", at + 1)}))).collect();
    let plan = json!({"title": "The plan", "layout": "timeline", "items": steps});
    let name = ("Osaka", "Osaka City");
    for (section, design, lines, gone) in [
        // Of two that say the same the first one is gone. What is set on the second one stays there.
        (&same_cards, "public", vec![], "s1-column-1"), (&same_cards, "dynamic", vec![], "s1-column-1"), (&same_tiles, "public", vec![], "s1-column-1"),
        // One is corrected and another one is gone.
        (&cards, "public", vec![name], "s1-column-3"), (&cards, "dynamic", vec![name], "s1-column-3"), (&tiles, "public", vec![name], "s1-column-3"), (&tiles, "dynamic", vec![name], "s1-column-3"),
        (&plan, "public", vec![("Tset", "Test")], "Ship"),
        // Of the three texts of a metric only one is as it was.
        (&tiles, "public", vec![name, ("800", "820")], ""), (&tiles, "dynamic", vec![name, ("800", "820")], ""),
        // A line in front of the name, an empty text and an empty card.
        (&cards, "public", vec![("Osaka", "New\nOsaka")], ""), (&cards, "dynamic", vec![("800", "")], ""), (&cards, "public", vec![("Osaka", ""), ("800", "")], ""),
    ] {
        let before = linked(section, design, false);
        let written = by_hand(&before, &lines, gone);
        let output = update(&written, json!([with(section.clone(), json!({"title": "Once more"}))]));
        assert_eq!((places(&output["document"]), unlinked(&output)), (places(&written), ""), "{design} {lines:?} {gone}: {section}");
        let others: Vec<_> = descriptions(&written).into_iter().filter(|[id, _]| text(&written, id) == text(&before, id)).collect();
        assert_eq!((descriptions(&output["document"]), unset(&output)), (others.clone(), descriptions(&written).len() - others.len()), "{design} {lines:?} {gone}: {section}");
    }
    // The title is no part of what the cards say, and it is as before when only another field changes.
    let numbers = [tokyo, osaka, kobe].map(|[label, value]| json!({"label": label, "value": value}));
    let metrics = json!({"title": "The cities", "layout": "metrics", "metrics": numbers});
    for design in ["public", ""] {
        let before = tied(&linked(&metrics, design, false), "The cities");
        let written = by_hand(&before, &[("The cities", "Our cities")], "");
        let output = update(&written, json!([with(metrics.clone(), json!({"source": "Another survey"}))]));
        assert_eq!((places(&output["document"]), codes(&output)), (places(&before), Vec::new()), "{design}");
    }
}

/// Somebody has exchanged two cards on the slide, or only their names. The next slide has them where the report has them, so each value has its own link there, and
/// has none where the report has only one of the two any more. A text with other words may have got its description before or after that, and nobody can say which of
/// the two cards it is about. It is gone and named.
#[test]
fn the_links_of_two_cards_that_somebody_has_exchanged_stay_with_their_values() {
    let names = vec![("Tokyo", "Osaka"), ("Osaka", "Tokyo")];
    let all = [names.clone(), vec![("1280", "800"), ("800", "1280"), ("since Tokyo", "since Osaka"), ("since Osaka", "since Tokyo")]].concat();
    for (layout, design) in [("columns", "public"), ("columns", "dynamic"), ("metrics", "public"), ("metrics", "dynamic")] {
        for (tokyo, lines) in [("800", &names), ("1280", &all)] {
            let section = cities(layout, &[["Tokyo", tokyo], ["Osaka", "800"], ["Kobe", "270"]]);
            let before = linked(&section, design, false);
            let exchanged = by_hand(&before, lines, "");
            let output = update(&exchanged, json!([with(section, json!({"title": "Once more"}))]));
            assert_eq!((places(&output["document"]), unlinked(&output)), (places(&before), ""), "{layout} {design} {tokyo}");
            let mut outputs = vec![output];
            for card in [["Tokyo", tokyo], ["Osaka", "800"]] {
                let sections = json!([cities(layout, &[card, ["Kobe", "270"]])]);
                let (output, expected) = (update(&exchanged, sections.clone()), update(&before, sections));
                assert_eq!((places(&output["document"]), unlinked(&output)), (places(&expected["document"]), unlinked(&expected)), "{layout} {design} {tokyo} {card:?}");
                outputs.push(output);
            }
            for output in outputs {
                for [id, words] in descriptions(&output["document"]) {
                    let own = words.strip_prefix("About ").unwrap();
                    assert_eq!(text(&exchanged, own), text(&before, own), "{layout} {design} {tokyo}: {words} is on {id}");
                }
                kept_or_named(&exchanged, &output);
            }
        }
    }
}

/// Somebody has corrected a card on the slide. A change of another card in the report takes nothing away from it. Where the report gets the same correction, what is set
/// on the corrected card stays, such as the link of its new value.
#[test]
fn a_corrected_card_keeps_its_links_when_the_report_changes() {
    let [tokyo, osaka, kobe] = [["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]];
    for (layout, design) in [("columns", "public"), ("columns", "dynamic"), ("metrics", "public"), ("metrics", "dynamic")] {
        let before = linked(&cities(layout, &[tokyo, osaka, kobe]), design, false);
        let written = by_hand(&before, &[("Osaka", "Osaka City")], "");
        let output = update(&written, json!([cities(layout, &[tokyo, osaka, ["Kobe", "280"]])]));
        // The third card has another value, which is not from the file. This is not about the name beside it.
        let others = |document: &Value| places(document).into_iter().filter(|[_, id, _]| !id.starts_with("s1-column-3")).collect::<Vec<_>>();
        assert_eq!(others(&output["document"]), others(&before), "{layout} {design}");
        assert!(output["document"]["bindings"].as_array().unwrap().iter().all(|link| link["value"] != "270") && !unlinked(&output).is_empty(), "{layout} {design}: {}", output["issues"]);
        kept_or_named(&written, &output);

        let written = tied(&by_hand(&before, &[("800", "820")], ""), "820");
        let output = update(&written, json!([cities(layout, &[tokyo, ["Osaka", "820"], kobe])]));
        assert_eq!((places(&output["document"]), descriptions(&output["document"]), codes(&output)), (places(&written), descriptions(&written), Vec::new()), "{layout} {design}");
    }
}

/// A timeline has a box around the event that it is about. No word changes when another event gets the box, but the description of the box would be about something else
/// there. A mark only says that a line or a box means nothing by itself. That is as true after a change of a word, so all marks stay.
#[test]
fn the_description_of_the_box_around_an_event_does_not_go_to_another_event() {
    let plan = |highlight: Option<usize>, hours: &str| {
        let items: Vec<Value> = [("Plan", "100 hours"), ("Build", "200 hours"), ("Test", "300 hours"), ("Ship", hours)].iter().enumerate().map(|(at, (label, detail))| with(item(label, detail), json!({"date": format!("Week {}", at + 1)}))).collect();
        json!({"title": "The plan", "layout": "timeline", "items": items, "highlight": highlight})
    };
    let wordless = |own: &Value| own["type"] != "group" && own["text"].as_str().unwrap_or_default().is_empty();
    // The box without words that has the text with this word in it.
    let around = |document: &Value, word: &str| {
        let all = elements(&document["deck"]["slides"][0]);
        let [left, top, right, bottom] = edges(all.iter().find(|own| own["text"].as_str().is_some_and(|text| text.contains(word))).unwrap());
        let outside = |own: &Value| { let [x, y, end, foot] = edges(own); x <= left && y <= top && end >= right && foot >= bottom };
        all.iter().find(|own| own["type"] == "shape" && wordless(own) && outside(own)).unwrap_or_else(|| panic!("no box is around {word}"))["id"].as_str().unwrap().to_owned()
    };
    for design in ["public", "dynamic"] {
        let before = made(&plan(Some(1), "400 hours"), design);
        let own = around(&before, "Build");
        let set = setting(&before, &own, json!({"description": "It runs now"}));
        let output = update(&set, json!([with(plan(Some(1), "400 hours"), json!({"title": "Our plan"}))]));
        assert_eq!((descriptions(&output["document"]), codes(&output)), (vec![[around(&output["document"], "Build"), "It runs now".to_owned()]], Vec::new()), "{design}");
        let output = update(&set, json!([plan(Some(2), "400 hours")]));
        assert_eq!((descriptions(&output["document"]), codes(&output)), (Vec::new(), vec!["SLIDE_REVIEW_REMOVED"]), "{design}");
        assert!(output["issues"].to_string().contains(&format!("the description of {own} on slide 1")), "{design}: {}", output["issues"]);

        // The lines, the points and the box of the timeline.
        let marks = |document: &Value| Value::Object(elements(&document["deck"]["slides"][0]).into_iter().filter(|own| wordless(own)).map(|own| (own["id"].as_str().unwrap().to_owned(), json!({"decorative": true}))).collect());
        for highlight in [None, Some(1)] {
            let before = made(&plan(highlight, "400 hours"), design);
            assert!(marks(&before).as_object().unwrap().len() > 8, "{design} {highlight:?}");
            let set = marks(&before).as_object().unwrap().iter().fold(before, |document, (id, mark)| setting(&document, id, mark.clone()));
            let output = update(&set, json!([plan(highlight, "700 hours")]));
            assert_eq!((&output["document"]["deck"]["slides"][0]["review"]["accessibility"], codes(&output)), (&marks(&output["document"]), Vec::new()), "{design} {highlight:?}");
        }
    }
}

/// Somebody has changed the data of a diagram on the slide and has set something in it then. That is about the diagram as it stands there. Where the report draws its own
/// one again, all words are there as well, but the value is in another column or the bar at another place, so it is gone and named. It stays where the report gets the
/// same change.
#[test]
fn what_is_set_in_a_diagram_that_somebody_has_changed_is_about_that_one() {
    let diagram = |preset: &str, data: Value| json!({"title": "The load", "layout": "diagram", "part": {"preset": preset, "data": data}});
    let matrix = |cells: [[&str; 2]; 2]| diagram("matrix/balanced", json!({"kind": "matrix", "columns": ["2025", "2026"], "rows": ["North", "South"], "cells": cells}));
    let bars = |order: [usize; 4]| {
        let steps = [("Start", 100, true), ("Growth", 30, false), ("Cost", -20, false), ("Finish", 110, true)].map(|(label, value, total)| json!({"label": label, "value": value, "total": total}));
        diagram("water-fall/balanced", json!({"kind": "waterfall", "unit": "Units", "steps": order.map(|at| steps[at].clone())}))
    };
    for (was, now, word) in [(matrix([["800", ""], ["", "270"]]), matrix([["", "800"], ["", "270"]]), "800"), (bars([0, 1, 2, 3]), bars([0, 2, 1, 3]), "-20")] {
        let drawn = made(&was, "public");
        let part = &drawn["parts"][0];
        let spec = with(part["spec"].clone(), json!({"data": now["part"]["data"]}));
        let changed = execute_request(json!({"op":"update_part","document":drawn,"expected_revision":drawn["revision"],"slide_id":"slide-1","id":part["element_id"],"spec":spec})).unwrap_or_else(|error| panic!("{error}"))["document"].clone();
        // The text comes after the box that it belongs to.
        let all = elements(&changed["deck"]["slides"][0]);
        let at = all.iter().position(|own| own["text"] == word).unwrap();
        assert_eq!(all[at - 1]["type"], "rect", "{word}");
        let set = all[at - 1..=at].iter().map(|own| own["id"].as_str().unwrap()).fold(tied(&changed, word), |document, id| setting(&document, id, json!({"description": format!("About {id}")})));
        for (section, gone) in [(&was, 2), (&now, 0)] {
            let output = update(&set, json!([with(section.clone(), json!({"title": "Our load"}))]));
            let expected = if gone == 0 { (places(&set), descriptions(&set), Vec::new()) } else { (Vec::new(), Vec::new(), vec!["SLIDE_REVIEW_REMOVED", "SOURCE_BINDINGS_REMOVED"]) };
            assert_eq!((places(&output["document"]), descriptions(&output["document"]), codes(&output)), expected, "{section}");
            assert_eq!(unset(&output), gone, "{section}: {}", output["issues"]);
        }
    }
}

/// Somebody has said about an icon the opposite of what the report says, and the other cards have the same icon. When its card gets another value, the setting may be gone,
/// but not without a word. On another place the disc behind an icon is still the one of its card, and so is what is set on it.
#[test]
fn what_is_set_on_an_icon_goes_with_its_card_or_is_named() {
    let offices = |cards: [(&str, &str, Value); 3]| json!({"title": "Offices", "layout": "columns", "items": cards.map(|(city, number, icon)| with(item(city, number), json!({"icon": icon})))});
    for design in ["public", "dynamic"] {
        for (first, decorative) in [(icon(40), false), (with(icon(40), json!({"alt": "Our main office", "decorative": false})), true)] {
            let section = |number: &str| offices([("Tokyo", number, first.clone()), ("Osaka", "800", icon(40)), ("Kobe", "270", icon(40))]);
            let output = update(&setting(&made(&section("1280"), design), "s1-column-1-icon", json!({"decorative": decorative})), json!([section("1290")]));
            let kept = output["document"]["deck"]["slides"][0]["review"]["accessibility"]["s1-column-1-icon"]["decorative"] == decorative;
            let named = output["issues"].as_array().unwrap().iter().any(|issue| issue["code"] == "SLIDE_REVIEW_REMOVED" && issue["message"].as_str().unwrap().contains(" s1-column-1-icon "));
            assert!(kept != named, "{design} {decorative}: kept {kept}, {}", output["issues"]);
        }

        let section = |order: [usize; 3]| offices(order.map(|at| { let (city, number) = [("Tokyo", "1280"), ("Osaka", "800"), ("Kobe", "270")][at]; (city, number, icon(40 + at as u32)) }));
        let disc = |at: usize| format!("s1-column-{}-icon-disc", at + 1);
        let settings = [json!({"description": "Where we started"}), json!({"decorative": true}), json!({"decorative": true})];
        let set = settings.iter().enumerate().fold(made(&section([0, 1, 2]), design), |document, (at, metadata)| setting(&document, &disc(at), metadata.clone()));
        for order in [[1, 2, 0], [2, 0, 1]] {
            let output = update(&set, json!([section(order)]));
            let found = [0, 1, 2].map(|at| output["document"]["deck"]["slides"][0]["review"]["accessibility"][disc(at)].clone());
            assert_eq!((found, codes(&output)), (order.map(|at| settings[at].clone()), Vec::new()), "{design} {order:?}");
        }
    }
}

/// Without a design all steps of a process are in one group. The others are what they were when one more comes at the end or the last one goes, and each of them keeps
/// what is set on it.
#[test]
fn the_other_steps_of_a_process_keep_what_is_set_on_them() {
    let steps = |names: &[&str]| json!({"title": "The plan", "layout": "process", "body": names});
    let before = made(&steps(&["Plan", "Build", "Ship"]), "");
    // Descriptions of the texts, or marks on all that the steps are made of.
    for (kind, marked) in [("process-text-", false), ("process-", true)] {
        let metadata = |id: &str| if marked { json!({"decorative": true}) } else { json!({"description": format!("About {id}")}) };
        let all: Vec<String> = ids(&before["deck"]["slides"][0]).into_iter().filter(|id| id.starts_with(kind)).collect();
        let set = all.iter().fold(before.clone(), |document, id| setting(&document, id, metadata(id)));
        for names in [&["Plan", "Build", "Ship", "Learn"][..], &["Plan", "Build"]] {
            let output = update(&set, json!([steps(names)]));
            let slide = &output["document"]["deck"]["slides"][0];
            let left: serde_json::Map<String, Value> = all.iter().filter(|id| ids(slide).contains(id)).map(|id| (id.clone(), metadata(id))).collect();
            assert!(left.len() >= 2, "{names:?}");
            assert_eq!((&slide["review"]["accessibility"], unset(&output)), (&json!(left), all.len() - left.len()), "{names:?} {kind}: {}", output["issues"]);
        }
    }
}

/// The document after somebody has put another design on its slides. The report stays as it was.
fn redesigned(document: &Value, design: &str) -> Value {
    let request = json!({"op":"apply_design_preset","deck":document["deck"],"parts":document.get("parts").unwrap_or(&json!([])),"preset_id":design,"include_warnings":true});
    let output = execute_request(request).unwrap_or_else(|error| panic!("{design}: {error}"));
    edited(document, vec![json!({"op":"replace","path":"/deck","value":output["deck"]})])
}

/// Somebody describes a diagram and takes one of its lines away. The next slide has the line again, for the report has it, and the description stays when only the
/// title changes. When the report gets other arrows, the description is about a diagram that is not there any more, so it is gone and named, whichever line was taken
/// away.
#[test]
fn a_diagram_without_one_of_its_lines_is_still_known_by_its_arrows() {
    let lanes = |flows: [[&str; 2]; 2]| {
        let steps = json!([{"id": "a", "label": "Check", "lane": 0, "shape": "decision"}, {"id": "b", "label": "Refuse", "lane": 0}, {"id": "c", "label": "Ship", "lane": 1}]);
        let data = json!({"kind": "swimlane", "lanes": ["Sales", "Stock"], "steps": steps, "flows": flows.map(|[from, to]| json!({"from": from, "to": to}))});
        json!({"title": "The load", "layout": "diagram", "part": {"preset": "flow/swimlane", "data": data}})
    };
    let graph = |edges: [[&str; 2]; 2]| {
        let edges: Vec<Value> = edges.iter().enumerate().map(|(at, [source, target])| json!({"id": format!("e{at}"), "source": source, "target": target})).collect();
        json!({"title": "The load", "layout": "diagram", "graph": {"nodes": [{"id": "a", "label": "Web"}, {"id": "b", "label": "Search"}, {"id": "c", "label": "Data"}], "edges": edges}})
    };
    for (was, now) in [(lanes([["a", "b"], ["a", "c"]]), lanes([["a", "b"], ["b", "c"]])), (graph([["a", "b"], ["b", "c"]]), graph([["a", "b"], ["c", "b"]]))] {
        let drawn = made(&was, "public");
        let all = drawn["deck"]["slides"][0]["elements"].as_array().unwrap();
        let at = all.iter().position(|own| own["type"] == "group").unwrap();
        let set = setting(&drawn, all[at]["id"].as_str().unwrap(), json!({"description": "How the work goes on"}));
        let lines: Vec<usize> = all[at]["children"].as_array().unwrap().iter().enumerate().filter(|(_, own)| own["type"] == "connector").map(|(line, _)| line).collect();
        assert_eq!(lines.len(), 2, "{was}");
        for line in lines {
            let shorter = edited(&set, vec![json!({"op":"remove","path":format!("/deck/slides/0/elements/{at}/children/{line}")})]);
            let output = update(&shorter, json!([with(was.clone(), json!({"title": "Our load"}))]));
            assert_eq!((descriptions(&output["document"]), codes(&output)), (descriptions(&set), Vec::new()), "without {line}: {was}");
            let output = update(&shorter, json!([now]));
            assert_eq!((descriptions(&output["document"]), codes(&output), unset(&output)), (Vec::new(), vec!["SLIDE_REVIEW_REMOVED"], 1), "without {line}: {now}");
        }
    }
}

/// Somebody puts a copy of a chart or a table beside it. The copy has the same links, but the report knows nothing of it. So its links are gone and named, wherever it
/// stands and whatever numbers it has got, and those of the chart or the table are all where they were. Where only the copy is left on the slide, its links go to the
/// chart or the table that the report puts there again.
#[test]
fn the_links_of_a_copy_do_not_go_to_the_table_of_the_report() {
    let run = |request: Value| execute_request(request).unwrap_or_else(|error| panic!("{error}"));
    let titled = |document: &Value, more: Value| {
        let report = with(document["report"].clone(), json!({"title": "Cities, second edition"}));
        run(with(json!({"op":"update_report","document":document,"expected_revision":document["revision"],"report":report}), more))
    };
    let sorted = |document: &Value| { let mut all = links(document); all.sort(); all };
    let plain = bound();
    let designed = titled(&plain, json!({"design_preset": "trust"}))["document"].clone();
    for before in [&plain, &designed] {
        for (section, kind, field, value) in [(3, "chart", "series/0/values/0", json!(1300)), (6, "table", "rows/1/1", json!("1300"))] {
            let slide = &before["deck"]["slides"][section];
            let own = &slide["elements"].as_array().unwrap().iter().find(|own| own["type"] == kind).unwrap()["id"];
            let arranged = |document: &Value, operation: Value| run(json!({"op":"edit_elements","document":document,"expected_revision":document["revision"],"slide_id":slide["id"],"operations":[operation]}))["document"].clone();
            let copied = arranged(before, json!({"op":"duplicate","id":own,"new_id":"my-copy"}));
            let at = copied["deck"]["slides"][section]["elements"].as_array().unwrap().iter().position(|own| own["id"] == "my-copy").unwrap();
            let behind = arranged(&copied, json!({"op":"order","id":"my-copy","index":0}));
            let written = edited(&copied, vec![json!({"op":"replace","path":format!("/deck/slides/{section}/elements/{at}/{field}"),"value":value})]);
            for (what, document, more) in [("beside it", &copied, json!({})), ("behind it", &behind, json!({})), ("with another number", &written, json!({})), ("in another design", &copied, json!({"design_preset": "dynamic"}))] {
                let output = titled(document, more);
                assert_eq!(sorted(&output["document"]), sorted(before), "a copy of the {kind} {what}");
                assert!(unlinked(&output).starts_with("12 of the 60 values"), "a copy of the {kind} {what}: {}", output["issues"]);
            }
            let output = titled(&arranged(&copied, json!({"op":"remove","id":own})), json!({}));
            assert_eq!((sorted(&output["document"]), codes(&output)), (sorted(before), Vec::new()), "only a copy of the {kind}");
        }
    }
}

/// Somebody writes the number of a card once more below it and links this line to the same cell. The next slide has the number once, so this link is gone and named,
/// and the one of the report stays. Where somebody has written a line in front of the others, each link is at its own words again, also when the slides have got a
/// design that divides the cards in another way. There a number that stands twice on a card loses its links, for nobody can say which one is meant.
#[test]
fn a_line_that_somebody_has_added_does_not_take_the_place_of_another_one() {
    let section = cities("columns", &[["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]]);
    for [from, to] in [["public", "public"], ["dynamic", "dynamic"], ["public", "dynamic"], ["dynamic", "public"]] {
        let (start, expected) = (linked(&section, from, false), places(&linked(&section, to, false)));
        let before = if from == to { start } else { redesigned(&start, to) };
        let again = |document: &Value| update(document, json!([with(section.clone(), json!({"title": "Once more"}))]));
        let output = again(&by_hand(&before, &[("Osaka", "New\nOsaka")], ""));
        assert_eq!((places(&output["document"]), unlinked(&output)), (expected.clone(), ""), "{from} {to}");
        let own = before["bindings"].as_array().unwrap().iter().find(|link| link["value"] == "800").unwrap();
        let line: usize = own["field"].as_str().unwrap().split('/').nth(3).unwrap().parse().unwrap();
        let below = with(own.clone(), json!({"field": format!("/format/paragraphs/{}/runs/0/text", line + 1)}));
        let output = again(&edited(&by_hand(&before, &[("800", "800\n800")], ""), vec![json!({"op":"add","path":"/bindings/-","value":below})]));
        let left: Vec<_> = expected.iter().filter(|[locator, ..]| from == to || own["locator"] != locator.as_str()).cloned().collect();
        assert_eq!(places(&output["document"]), left, "{from} {to}");
        assert!(unlinked(&output).starts_with(&format!("{} of the 7 values", 7 - left.len())), "{from} {to}: {}", output["issues"]);
    }
}

/// Somebody puts another design on the slides and corrects a word in a diagram. The next slide draws the diagram in this design, where its parts have other names. All
/// links are at their values again, and each text that nobody has written keeps its description. That of the corrected text is gone and named, and so is that of the
/// diagram itself, which stays only where nothing was corrected.
#[test]
fn a_corrected_diagram_keeps_its_links_in_another_design() {
    let entries = [["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]];
    let weeks: Vec<Value> = entries.iter().enumerate().map(|(at, [label, detail])| with(item(label, detail), json!({"date": format!("Week {}", at + 1)}))).collect();
    let plan = json!({"title": "The cities", "layout": "timeline", "items": weeks});
    let diagram = json!({"title": "The cities", "layout": "diagram", "part": kpis(&entries)});
    for (section, group) in [(plan, "s1-primary"), (cities("agenda", &entries), "s1-part"), (diagram, "s1-primary")] {
        let drawn = described(&linked(&section, "public", false), &[group]);
        for design in ["trust", "dynamic"] {
            let (before, expected) = (redesigned(&drawn, design), places(&linked(&section, design, false)));
            for lines in [&[("Kobe", "Kobe City")][..], &[]] {
                let written = by_hand(&before, lines, "");
                let output = update(&written, json!([with(section.clone(), json!({"title": "Once more"}))]));
                assert_eq!((places(&output["document"]), unlinked(&output)), (expected.clone(), ""), "{design} {lines:?}: {section}");
                let kept: Vec<String> = descriptions(&output["document"]).into_iter().map(|[_, words]| words).collect();
                for [id, words] in descriptions(&written) {
                    let same = if id == group { lines.is_empty() } else { text(&written, &id) == text(&before, &id) };
                    assert_eq!(kept.contains(&words), same, "{design} {lines:?} {words}: {section}");
                }
                kept_or_named(&written, &output);
            }
        }
    }
}

/// Somebody has changed the data of a diagram on the slide, has set something in it and has put another design on the slides. It is still another diagram than that of
/// the report, so what is set in it is gone and named. It stays where the report gets the same change.
#[test]
fn a_changed_diagram_is_another_one_in_another_design_as_well() {
    let matrix = |cells: [[&str; 2]; 2]| json!({"title": "The load", "layout": "diagram", "part": {"preset": "matrix/balanced", "data": {"kind": "matrix", "columns": ["2025", "2026"], "rows": ["North", "South"], "cells": cells}}});
    let (was, now) = (matrix([["800", ""], ["", "270"]]), matrix([["", "800"], ["", "270"]]));
    let drawn = made(&was, "public");
    let part = &drawn["parts"][0];
    let spec = with(part["spec"].clone(), json!({"data": now["part"]["data"]}));
    let request = json!({"op":"update_part","document":drawn,"expected_revision":drawn["revision"],"slide_id":"slide-1","id":part["element_id"],"spec":spec});
    let changed = tied(&execute_request(request).unwrap_or_else(|error| panic!("{error}"))["document"], "800");
    let set = setting(&changed, changed["bindings"][0]["element_id"].as_str().unwrap(), json!({"description": "More than planned"}));
    for design in ["trust", "dynamic"] {
        let before = redesigned(&set, design);
        for (section, left) in [(&was, 0), (&now, 1)] {
            let output = update(&before, json!([with(section.clone(), json!({"title": "Our load"}))]));
            assert_eq!([places(&output["document"]).len(), descriptions(&output["document"]).len(), unset(&output)], [left, left, 1 - left], "{design} {section}: {}", output["issues"]);
            assert_eq!(unlinked(&output).starts_with("1 of the 1 values"), left == 0, "{design} {section}: {}", output["issues"]);
        }
    }
}

/// Some designs set the name of a card and its number as one text, others as two. Somebody puts a design of the other kind on the slides and corrects the name or the
/// number on a card. The next slide has the texts of this design, and each link is at its value on the same card again. Of two lines that say the same each one has its
/// own link.
#[test]
fn a_corrected_card_keeps_its_links_in_another_design() {
    let entries = [["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]];
    let [columns, process, closing] = ["columns", "process", "closing"].map(|layout| cities(layout, &entries));
    let twice = cities("columns", &[["Osaka", "12 %\n12 %"], ["Kobe", "9 %\n8 %"], ["Nara", "1 %\n2 %"]]);
    // Long steps stand below one another and have one text each in both designs.
    let long = "A longer explanation of this step. It needs two or three lines on the slide and says who does what until when.";
    let steps = json!({"title": "The cities", "layout": "process", "items": entries.map(|[city, number]| item(city, &format!("{number} people work there. {long}")))});
    // The title of the report stands in the footer. That of a closing slide is one of its linked texts.
    let renamed = |document: &Value, section: &Value| execute_request(json!({"op":"update_report","document":document,"expected_revision":document["revision"],
        "report":with(json!(report(json!([section]))), json!({"title": "Search in December"}))})).unwrap_or_else(|error| panic!("{error}"));
    for (section, other) in [(columns, true), (process, true), (closing, true), (twice, true), (steps, false)] {
        for [from, to] in [["public", "dynamic"], ["dynamic", "public"]] {
            let (start, expected) = (linked(&section, from, false), places(&linked(&section, to, false)));
            assert_eq!(places(&start) != expected, other, "{from} {to}: {section}");
            let before = redesigned(&start, to);
            for lines in [&[("Osaka", "Osaka City")][..], &[("800", "820"), ("12 %", "13 %")], &[("Osaka", "Osaka City"), ("800", "820"), ("12 %", "13 %")], &[]] {
                let written = by_hand(&before, lines, "");
                let output = renamed(&written, &section);
                assert_eq!((places(&output["document"]), unlinked(&output)), (expected.clone(), ""), "{from} {to} {lines:?}: {section}");
                kept_or_named(&written, &output);
            }
        }
    }
}

/// Long steps have their numbers in front of their names. The report exchanges the first two. Every description goes along with its step: that of the explanation, and
/// that of the name, which has another number in front of it now.
#[test]
fn the_description_of_a_name_goes_along_when_its_step_gets_another_number() {
    let long = "A longer explanation of this step. It needs two or three lines on the slide and says who does what until when.";
    let [tokyo, osaka] = [["Tokyo", "1280"], ["Osaka", "800"]];
    let steps = |first: [[&str; 2]; 2]| cities("process", &[&first[..], &[["Kobe", long], ["Nara", long], ["Otsu", long]]].concat());
    for design in ["public", "dynamic"] {
        let texts = ["s1-detail-1", "s1-detail-2", "s1-label-1", "s1-label-2"];
        let before = texts.iter().fold(made(&steps([tokyo, osaka]), design), |document, id| setting(&document, id, json!({"description": format!("About {id}")})));
        assert_eq!(texts.map(|id| text(&before, id)), ["1280", "800", "1. Tokyo", "2. Osaka"], "{design}");
        let output = update(&before, json!([steps([osaka, tokyo])]));
        assert_eq!(texts.map(|id| text(&output["document"], id)), ["800", "1280", "1. Osaka", "2. Tokyo"], "{design}");
        let expected = [["s1-detail-1", "About s1-detail-2"], ["s1-detail-2", "About s1-detail-1"], ["s1-label-1", "About s1-label-2"], ["s1-label-2", "About s1-label-1"]];
        assert_eq!((descriptions(&output["document"]), codes(&output)), (expected.map(|entry| entry.map(String::from)).to_vec(), Vec::new()), "{design}: {}", output["issues"]);
    }
}

/// The diagram of an agenda gets another place and another name as soon as the slide has a message.
#[test]
fn an_agenda_that_gets_a_message_keeps_the_description_of_its_diagram() {
    let agenda = json!({"title": "Today", "layout": "agenda", "items": [item("Search", "How it works"), item("Costs", "What it takes")]});
    let set = |document: &Value| { let mut words: Vec<String> = descriptions(document).into_iter().map(|[_, words]| words).collect(); words.sort(); (places(document).len(), words) };
    for design in ["public", "trust"] {
        let before = described(&linked(&agenda, design, false), &["s1-part"]);
        let output = update(&before, json!([with(agenda.clone(), json!({"body": ["We stop at noon."]}))]));
        assert!(descriptions(&output["document"]).contains(&["s1-primary".to_owned(), "About s1-part".to_owned()]), "{design}: {}", output["issues"]);
        assert_eq!((set(&output["document"]), codes(&output)), (set(&before), Vec::new()), "{design}");
    }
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
        (json!({"title": "One\nTwo\nThree", "layout": "columns", "items": items(2, "")}), "report.sections[0].title is too long for the trust design: it has 3 lines, and there is room for 2 of about "),
        (json!({"title": "W".repeat(99), "layout": "columns", "items": items(2, "")}), "report.sections[0].title is too long for the trust design: it has 99 characters, and about "),
    ] {
        let error = refusal(section.clone());
        assert!(error.contains(expected) && !error.contains("Unsupported"), "{section}\n{error}");
    }
}

/// An arrow between two steps is about these two, so its description goes along with them. Where one of them does not follow the other any more, or has another name, it is
/// gone and named.
#[test]
fn the_description_of_an_arrow_goes_with_the_two_steps_beside_it() {
    let arrows = |document: &Value| -> Vec<String> { ids(&document["deck"]["slides"][0]).into_iter().filter(|id| id.starts_with("s1-connector-") || id.starts_with("process-link-")).collect() };
    let start = ["Tokyo", "Osaka", "Kobe"];
    for design in ["public", "luxury", ""] {
        let steps = |names: &[&str], detail: &str| if design.is_empty() { json!({"title": "The way", "layout": "process", "body": names}) } else { cities("process", &names.iter().map(|name| [*name, detail]).collect::<Vec<_>>()) };
        let before = made(&steps(&start, "1280"), design);
        let about = |names: &[&str], at: usize| format!("From {} to {}", names[at], names[at + 1]);
        assert_eq!(arrows(&before).len(), 2, "{design}");
        let set = arrows(&before).iter().enumerate().fold(before.clone(), |document, (at, id)| setting(&document, id, json!({"description": about(&start, at)})));
        let other: [&[&str]; 6] = [&["Nara", "Tokyo", "Osaka", "Kobe"], &["Osaka", "Kobe", "Nara"], &["Tokyo", "Nara", "Osaka", "Kobe"], &["Osaka", "Tokyo", "Kobe"], &["Tokyo", "Osaka", "Kobe", "Nara"], &["Tokyo", "Nara", "Kobe"]];
        for (names, detail) in other.into_iter().map(|names| (names, "1280")).chain([(&start[..], "1290")]) {
            let output = update(&set, json!([steps(names, detail)]));
            let ways: Vec<String> = (0..start.len() - 1).map(|at| about(&start, at)).collect();
            let left: Vec<[String; 2]> = arrows(&output["document"]).into_iter().enumerate().map(|(at, id)| [id, about(names, at)]).filter(|[_, way]| ways.contains(way)).collect();
            assert_eq!((descriptions(&output["document"]), unset(&output)), (left.clone(), ways.len() - left.len()), "{design} {names:?}: {}", output["issues"]);
        }
    }
}

/// Where the steps stand in rows, a thin line leads from each number to the next one. It is what the arrow between two cards is.
#[test]
fn the_description_of_a_line_goes_with_the_two_steps_beside_it() {
    let start = ["Tokyo", "Osaka", "Kobe", "Nara", "Akita"];
    let steps = |names: &[&str]| cities("process", &names.iter().map(|name| [*name, "1280"]).collect::<Vec<_>>());
    let about = |names: &[&str], at: usize| format!("From {} to {}", names[at], names[at + 1]);
    for design in ["trust", "minimal"] {
        let before = made(&steps(&start), design);
        let lines = |document: &Value| -> Vec<String> { ids(&document["deck"]["slides"][0]).into_iter().filter(|id| id.starts_with("s1-line-")).collect() };
        assert_eq!(lines(&before).len(), 4, "{design}: {:?}", ids(&before["deck"]["slides"][0]));
        let set = lines(&before).iter().enumerate().fold(before.clone(), |document, (at, id)| setting(&document, id, json!({"description": about(&start, at)})));
        for names in [&["Gifu", "Tokyo", "Osaka", "Kobe", "Nara", "Akita"][..], &["Tokyo", "Gifu", "Osaka", "Kobe", "Nara", "Akita"], &["Osaka", "Tokyo", "Kobe", "Nara", "Akita"], &["Tokyo", "Osaka", "Gifu", "Nara", "Akita"], &["Osaka", "Kobe", "Nara", "Akita", "Gifu"]] {
            let output = update(&set, json!([steps(names)]));
            let ways: Vec<String> = (0..start.len() - 1).map(|at| about(&start, at)).collect();
            let left: Vec<[String; 2]> = lines(&output["document"]).into_iter().enumerate().map(|(at, id)| [id, about(names, at)]).filter(|[_, way]| ways.contains(way)).collect();
            assert_eq!((descriptions(&output["document"]), unset(&output)), (left.clone(), ways.len() - left.len()), "{design} {names:?}: {}", output["issues"]);
        }
    }
}

/// The thin line above a text of a slide without a design is a part of that text, so its description goes along with it, or is gone and named as well.
#[test]
fn the_description_of_the_line_above_a_text_goes_with_the_text() {
    let slide = |names: &[&str]| json!({"title": "The cities", "layout": "columns", "body": names});
    let document = ["body-0", "rule-0", "body-1", "rule-1"].iter().fold(made(&slide(&["Tokyo", "Osaka"]), ""), |document, id| setting(&document, id, json!({"description": format!("About {id}")})));
    let said = |id: &str, about: &str| [id.to_owned(), format!("About {about}")];
    for (names, expected) in [
        (&["Kobe", "Tokyo", "Osaka"][..], vec![said("body-1", "body-0"), said("body-2", "body-1"), said("rule-1", "rule-0"), said("rule-2", "rule-1")]),
        (&["Osaka", "Kobe"], vec![said("body-0", "body-1"), said("rule-0", "rule-1")]), (&["Osaka", "Tokyo"], vec![said("body-0", "body-1"), said("body-1", "body-0"), said("rule-0", "rule-1"), said("rule-1", "rule-0")]),
    ] {
        let output = update(&document, json!([slide(names)]));
        assert_eq!((descriptions(&output["document"]), unset(&output)), (expected.clone(), 4 - expected.len()), "{names:?}: {}", output["issues"]);
    }
}

/// The number of a step is called otherwise where the steps stand in rows, and so is the title of the last slide where steps follow it. A description stays with them.
#[test]
fn the_description_of_a_number_and_of_a_title_stays_in_another_form() {
    let steps = |count: usize| cities("process", &["Tokyo", "Osaka", "Kobe", "Nara", "Akita"].map(|name| [name, "1280"])[..count]);
    let (sentence, next) = (json!({"title": "Next steps", "layout": "closing", "body": ["We need the budget in June"]}), json!({"title": "Next steps", "layout": "closing", "items": items(2, "Choose two.")}));
    for ([before, own], [after, other]) in [([steps(4), json!("s1-step-2-number")], [steps(5), json!("s1-marker-2")]), ([sentence, json!("s1-title")], [next, json!("s1-message")])] {
        for ([before, own], [after, other]) in [([&before, &own], [&after, &other]), ([&after, &other], [&before, &own])] {
            let output = update(&setting(&made(before, "trust"), own.as_str().unwrap(), json!({"description": "What stands here"})), json!([after]));
            assert_eq!((descriptions(&output["document"]), unset(&output)), (vec![[other.as_str().unwrap().to_owned(), "What stands here".to_owned()]], 0), "{own}: {}", output["issues"]);
        }
    }
}

/// With a message below it a diagram has less room and can leave out some of its words, such as the dates of its tasks. The only one of a slide is the same one as long as its
/// definition is.
#[test]
fn the_description_of_the_only_diagram_stays_with_its_definition() {
    let task = |label: &str, start: &str, end: &str| json!({"label": label, "start": start, "end": end});
    let slide = |last: &str, body: Value| with(json!({"title": "The plan", "layout": "diagram", "part": {"preset": "gantt-chart/schedule", "data": {"kind": "schedule", "tasks": [
        task("Collect", "2027-04-01", "2027-04-30"), task("Select", "2027-04-19", "2027-05-21"), task("Configure", "2027-05-24", "2027-07-16"), task("Move", "2027-06-07", "2027-07-30"), task("Train", "2027-07-19", "2027-08-27"),
        task("Check", "2027-08-02", "2027-08-31"), task(last, "2027-08-09", "2027-08-31")]}}}), body);
    let (alone, message) = (json!({}), json!({"body": ["We start in April and are ready in September."]}));
    for design in ["public", "dynamic"] {
        for (case, before, after, last, kept) in [("a message", &alone, &message, "Open", true), ("no message any more", &message, &alone, "Open", true), ("a message and another task", &alone, &message, "Close", false)] {
            let document = made(&slide("Open", before.clone()), design);
            let group = document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["type"] == "group").unwrap()["id"].as_str().unwrap().to_owned();
            let output = update(&setting(&document, &group, json!({"description": "Seven tasks from April to August"})), json!([slide(last, after.clone())]));
            let dates = [&document, &output["document"]].map(|document| words(&document["deck"]["slides"][0]).contains("30 Apr"));
            assert_eq!(dates, [before == &alone, after == &alone], "{design}, {case}: only the slide without a message has the dates");
            let said: Vec<String> = descriptions(&output["document"]).into_iter().map(|[_, said]| said).collect();
            assert_eq!((said, unset(&output)), (vec!["Seven tasks from April to August".to_owned(); usize::from(kept)], usize::from(!kept)), "{design}, {case}: {}", output["issues"]);
        }
    }
}

/// A mark that is gone is named with the first words of its element, for the ID says nothing about a slide that is another one by now.
#[test]
fn a_mark_that_is_gone_is_named_with_the_words_of_its_element() {
    let table = |city: &str| json!({"title": "Sales", "layout": "table", "rows": [["City", "Sales"], [city, "1280"]]});
    let chart = |sales: u32| json!({"title": "Sales", "layout": "chart", "chart": {"kind": "column", "categories": ["Tokyo", "Osaka"], "series": [{"name": "Yearly sales", "values": [sales, 800]}]}});
    let swot = |first: &str| {
        let panels = [first, "Weak", "Chance", "Risk"].map(|heading| json!({"heading": heading, "points": [format!("{heading} point")]}));
        json!({"title": "Sales", "layout": "diagram", "part": {"preset": "matrix/swot", "data": {"kind": "swot", "panels": panels}}})
    };
    for (was, now, id, words) in [
        (cities("columns", &[["Tokyo", "1280"], ["Osaka", "800"], ["Kobe", "270"]]), cities("columns", &[["Tokyo", "1280"], ["Nara", "90"], ["Kobe", "270"]]), "s1-column-2", "Osaka 800"),
        (table("Tokyo"), table("Osaka"), "s1-primary", "City"), (chart(1280), chart(1290), "s1-primary", "Yearly sales"), (swot("Strong"), swot("Good"), "s1-primary", "Strong"),
    ] {
        let output = update(&setting(&made(&was, "public"), id, json!({"decorative": true})), json!([now]));
        let named = format!("the mark of {id} as a decoration on slide 1 (\"{words}\")");
        assert!(output["issues"].as_array().unwrap().iter().any(|issue| issue["code"] == "SLIDE_REVIEW_REMOVED" && issue["message"].as_str().unwrap().contains(&named)), "{named}: {}", output["issues"]);
    }
}

/// A date, a footer and numbers that are switched on for the deck are none of the content of its report. The slides that are made anew have them as those before.
#[test]
fn what_is_switched_on_for_the_deck_stays_when_its_report_changes() {
    let kinds = ["date", "footer", "slide_number"];
    let fields = |document: &Value| -> Vec<Vec<(String, String, String)>> {
        let slides = document["deck"]["slides"].as_array().unwrap().iter();
        slides.map(|slide| kinds.iter().flat_map(|kind| elements(slide).into_iter().filter(move |element| element["format"]["placeholder"]["kind"] == *kind)
            .map(move |element| (kind.to_string(), element["text"].as_str().unwrap().to_owned(), format!("{:?}", edges(element))))).collect()).collect()
    };
    for design in ["public", "pop", "minimal", ""] {
        let sections = |detail: &str| {
            let cover = json!({"title": "Search at work", "layout": "cover", "body": ["Plan"]});
            let last = if design.is_empty() { json!({"title": "Next", "layout": "statement", "body": [detail]}) } else { json!({"title": "Next", "layout": "closing", "items": [item("Call", detail), item("Write", "Later")]}) };
            let middle = if design.is_empty() { json!({"title": "The way", "layout": "process", "body": ["Tokyo", "Osaka", detail]}) } else { cities("columns", &[["Tokyo", "1280"], ["Osaka", detail]]) };
            json!([cover, middle, last])
        };
        let options = if design.is_empty() { json!({}) } else { json!({"design_preset": design}) };
        let start = document(&execute_request(json!({"op":"compile","report":report(sections("800")),"options":options})).unwrap(), &report(sections("800")));
        let deck = kinds.iter().fold(start["deck"].clone(), |deck, kind| {
            let master = deck["design"]["masters"][0]["id"].as_str().unwrap_or("master-1").to_owned();
            execute_request(json!({"op":"set_design_field","deck":deck,"field":{"master_id":master,"kind":kind,"reference_date":"2026-12-26","text":if *kind == "footer" { "Harbor office" } else { "" }}})).unwrap()
        });
        let dated = edited(&start, vec![json!({"op":"replace","path":"/deck","value":deck})]);
        let output = update(&dated, sections("900"));
        let (before, after) = (fields(&dated), fields(&output["document"]));
        assert!(before.iter().all(|slide| slide.iter().any(|(kind, words, _)| kind == "date" && words == "12/26/2026")), "{design}: {before:?}");
        assert_eq!(after, before, "{design}");
        // The next report keeps them, too, and whatever is said about one of them goes along.
        let next = followed(&output["document"], &sections("950"), None);
        assert_eq!(fields(&next["document"]), after, "{design}");
        let kind = |element: &Value| element["format"]["placeholder"]["kind"].as_str().map(str::to_owned);
        for (at, old) in output["document"]["deck"]["slides"].as_array().unwrap().iter().enumerate() {
            let gone = &next["successors"][old["id"].as_str().unwrap()];
            assert_eq!(gone["slide_id"], next["document"]["deck"]["slides"][at]["id"], "{design}");
            for field in elements(old).into_iter().filter(|field| kinds.iter().any(|name| field["format"]["placeholder"]["kind"] == *name)) {
                let now = elements(&next["document"]["deck"]["slides"][at]).into_iter().find(|element| element["id"] == gone["elements"][field["id"].as_str().unwrap()]);
                assert_eq!(now.and_then(kind), kind(field), "{design}: {} on slide {}", field["id"], at + 1);
            }
        }
    }
}

/// A deck that was made without a design gets one with its first date, number or theme, and its slides stay as they are. A changed report makes them as if all of
/// this had come after it. When the report asks for more than these slides have room for, all of them get the plain arrangement, and the answer says so.
#[test]
fn a_date_or_a_theme_leaves_the_slides_of_a_report_without_a_design_at_their_places() {
    let sections = |word: &str| json!([
        {"title": "Harbor report", "layout": "cover", "body": [word]}, {"title": "What we do", "layout": "columns", "body": [format!("First {word}"), "Second point"]},
        {"title": "Numbers", "layout": "metrics", "metrics": [{"label": word, "value": "12"}, {"label": "Ships", "value": "34%"}], "body": ["Since May"]},
        {"title": "Quays", "layout": "table", "rows": [["Quay", "Ships"], ["North", "12"], [word, "9"]]}, {"title": "The way", "layout": "process", "body": ["Enter", word, "Leave"]},
        {"title": "Ships per year", "layout": "chart", "chart": {"kind": "column", "categories": ["2025", "2026"], "series": [{"name": word, "values": [12, 25], "color": "087F73"}]}}, {"title": "Next", "layout": "statement", "body": [word]},
    ]);
    let made = |word: &str| document(&execute_request(json!({"op":"compile","report":report(sections(word)),"options":{}})).unwrap(), &report(sections(word)));
    let deck = |document: &Value, deck: Value| edited(document, vec![json!({"op":"replace","path":"/deck","value":deck})]);
    let field = |document: &Value, kind: &str| {
        let field = json!({"master_id":"master-1","kind":kind,"reference_date":"2026-12-26","text":if kind == "footer" { "Harbor office" } else { "" }});
        deck(document, execute_request(json!({"op":"set_design_field","deck":document["deck"],"field":field})).unwrap())
    };
    let colored = |document: &Value, accent: &str| {
        let mut theme = field(document, "date")["deck"]["design"]["theme"].clone();
        for (key, color) in [("accent1", accent), ("dk1", "1B1035"), ("lt1", "FFF8E7")] { theme["colors"][key] = json!(color); }
        theme
    };
    let themed = |document: &Value, accent: &str| deck(document, execute_request(json!({"op":"apply_theme","deck":document["deck"],"theme":colored(document, accent)})).unwrap());
    let master = |document: &Value, accent: &str| deck(document, execute_request(json!({"op":"set_master_theme","deck":document["deck"],"master_id":"master-1","theme":colored(document, accent)})).unwrap());
    let larger = |document: &Value| execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":1920,"height":1080,"mode":"scale"})).unwrap()["document"].clone();
    type Way<'a> = (&'a str, Box<dyn Fn(&Value) -> Value + 'a>);
    let ways: [Way<'_>; 10] = [
        ("nothing", Box::new(Value::clone)), ("a date", Box::new(|document| field(document, "date"))), ("a footer", Box::new(|document| field(document, "footer"))), ("numbers", Box::new(|document| field(document, "slide_number"))),
        ("all three", Box::new(|document| ["footer", "slide_number", "date"].iter().fold(document.clone(), |document, kind| field(&document, kind)))),
        ("a theme", Box::new(|document| themed(document, "7A1FA2"))), ("a theme and numbers", Box::new(|document| field(&themed(document, "7A1FA2"), "slide_number"))),
        // White words cannot be read on these two colors, so the header of the table is dark.
        ("a pale theme", Box::new(|document| themed(document, "FFC000"))), ("a date and a pale theme for its master", Box::new(|document| master(&field(document, "date"), "A8E6CF"))),
        ("a larger page and a date", Box::new(|document| field(&larger(document), "date"))),
    ];
    for (name, way) in &ways {
        let output = update(&way(&made("boats")), sections("ferries"));
        let expected = way(&made("ferries"));
        for part in ["slides", "design"] { assert_eq!(output["document"]["deck"][part], expected["deck"][part], "{name}: {part}"); }
        assert!(!codes(&output).contains(&"DESIGN_ARRANGEMENT_PLAIN"), "{name}");
        // So it is after the next change.
        assert_eq!(update(&output["document"], sections("boats"))["document"]["deck"]["slides"], way(&made("boats"))["deck"]["slides"], "{name}, once more");
    }
    let mut more = sections("ferries");
    more.as_array_mut().unwrap().push(json!({"title": "Today", "layout": "agenda", "items": [{"label": "Ships"}, {"label": "Quays"}]}));
    let output = update(&field(&made("boats"), "date"), more.clone());
    let issue = output["issues"].as_array().unwrap().iter().find(|issue| issue["code"] == "DESIGN_ARRANGEMENT_PLAIN").unwrap();
    assert!(issue["message"].as_str().unwrap().starts_with("report.sections[7].layout: an agenda section has no place in a report without a design"), "{issue}");
    // They have it from now on, and it is told once.
    assert!(output["document"]["deck"]["slides"].as_array().unwrap().iter().all(|slide| slide["layout_id"] == "blank"));
    assert!(!codes(&update(&output["document"], more)).contains(&"DESIGN_ARRANGEMENT_PLAIN"));
}

/// The master of a design can have a theme of its own. White words cannot be read on this accent, so the header of a table that a changed report brings is dark.
#[test]
fn a_changed_report_is_made_for_the_theme_of_its_master() {
    let quays = |ships: &str| json!({"title": "Quays", "layout": "table", "rows": [["Quay", "Ships"], ["North", ships]]});
    let heads = |document: &Value| {
        let table = elements(&document["deck"]["slides"][0]).into_iter().find(|element| element["type"] == "table").unwrap();
        table["format"]["cells"].as_array().unwrap().iter().filter(|cell| cell["row"] == 0).map(|cell| cell["style"]["text_style"]["color"].clone()).collect::<Vec<_>>()
    };
    let before = made(&quays("12"), "trust");
    assert_eq!(heads(&before), [json!(null), json!(null)]);
    let mut theme = before["deck"]["design"]["theme"].clone();
    theme["colors"]["accent1"] = json!("FFC000");
    let deck = execute_request(json!({"op":"set_master_theme","deck":before["deck"],"master_id":"preset-master","theme":theme})).unwrap();
    let output = update(&edited(&before, vec![json!({"op":"replace","path":"/deck","value":deck})]), json!([quays("14")]));
    assert_eq!(heads(&output["document"]), [json!("@dk1"), json!("@dk1")]);
}

/// The slides of a long table can have titles that differ in a month or in a day of the week alone. A row that has come to the next slide keeps its links there.
#[test]
fn the_links_of_a_long_table_go_along_where_only_a_month_tells_its_slides_apart() {
    let cities = ["Tokyo|120", "Osaka|91", "Kobe|45", "Nara|37", "Sendai|25", "Otaru|18"];
    for [first, second] in [["Sales 1", "Sales 2"], ["Sales in May", "Sales in June"], ["Shifts on Monday", "Shifts on Tuesday"], ["5月の売上", "6月の売上"]] {
        let before = from_one_file("City|Sales", &[(first, &cities[..3]), (second, &cities[3..])], &[0, 1]);
        assert_eq!(left(&before, "City|Sales", &[(first, &cities[..2]), (second, &cities[2..])], &["City"]), 12, "{first}");
    }
}

/// Two slides have become one. It is the first of them, and the comments of the other one are named.
#[test]
fn a_slide_made_of_two_keeps_the_comments_of_the_first() {
    let cards = |title: &str, names: &[&str]| json!({"title": title, "layout": "columns", "items": names.iter().map(|name| json!({"label": name, "detail": format!("{name} take two days.")})).collect::<Vec<_>>()});
    let (requests, repairs) = (["Passwords", "Laptops", "Folders"], ["Printers", "Phones", "Screens"]);
    let before = commented(&json!([cards("Requests", &requests), cards("Repairs", &repairs)]));
    let output = update(&before, json!([cards("Requests and repairs", &[requests, repairs].concat())]));
    let kept: Vec<&Value> = output["document"]["deck"]["slides"].as_array().unwrap().iter().flat_map(|slide| slide["review"]["comments"].as_array().into_iter().flatten()).map(|comment| &comment["id"]).collect();
    assert_eq!(kept, ["on-1"]);
    assert_eq!(named(&output, "SLIDE_REVIEW_MOVED"), ["1 comment from slide 1 \"Requests\" to slide 1 \"Requests and repairs\""]);
    assert_eq!(named(&output, "SLIDE_REVIEW_REMOVED"), ["1 comment on slide 2 \"Repairs\""]);
}

/// Somebody has written another title on a slide and has told the report about it. Its comments are on the slide with this title then, whatever the section said before.
#[test]
fn comments_go_with_the_title_that_a_slide_has_by_now() {
    let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
    let (results, team) = (say("Results", "The pilot saved 12 hours a week."), say("Team", "Five people work on it."));
    let write = |document: &Value, id: &str, text: &str| execute_request(json!({"op":"replace_text_content","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":id,"text":text})).unwrap()["document"].clone();
    let place = |output: &Value, slide: usize| output["document"]["deck"]["slides"].as_array().unwrap().iter().position(|next| next["review"]["comments"].as_array().into_iter().flatten().any(|comment| comment["id"] == format!("on-{slide}")));
    let edited = write(&write(&commented(&json!([results, team])), "s1-title", "Risks"), "s1-statement", "The supplier may deliver late.");
    let output = update(&edited, json!([say("Results", "The pilot saved 14 hours a week."), say("Risks", "The supplier may deliver late."), team]));
    assert_eq!((place(&output, 1), place(&output, 2), codes(&output)), (Some(1), Some(2), Vec::new()));
    // The report knows nothing about the new title, so the slide is the one of its section.
    let output = update(&edited, json!([team, say("Results", "The pilot saved 14 hours a week.")]));
    assert_eq!((place(&output, 1), place(&output, 2)), (Some(1), Some(0)));
    // A transaction has changed the order of the sections alone: the slides still tell which is which.
    let made = commented(&json!([say("Costs", "They fall by a third."), team]));
    let turned = execute_request(json!({"op":"transaction","document":made,"transaction":{"expected_revision":made["revision"],"expected_hash":made["hash"],"operations":[{"op":"move","from":"/report/sections/1","path":"/report/sections/0"}]}})).unwrap()["document"].clone();
    let output = update(&turned, json!([team, say("Costs", "They fall by a third.")]));
    assert_eq!((place(&output, 1), place(&output, 2), codes(&output)), (Some(1), Some(0), Vec::new()));
}

/// Another number that is a name is another title. The date of the next report is none, unless both dates are there.
#[test]
fn comments_on_a_slide_with_another_number_are_named() {
    let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
    let (seats, fence) = ("Seats for forty, with a projector.", "Forty volunteers paint the fence behind the school.");
    let week = |number: u32, people: [&str; 4]| json!({"title": format!("Week {number}"), "layout": "table", "rows": [["Day", "Early", "Late"], ["Monday", people[0], people[1]], ["Thursday", people[2], people[3]]]});
    let (first, second) = (["Anna", "Ben", "Carl", "Dora"], ["Emil", "Fay", "Gus", "Hana"]);
    for (old, new, moved) in [
        (json!([say("Hall 2", seats)]), json!([say("Hall 3", seats)]), &["1 comment from slide 1 \"Hall 2\" to slide 1 \"Hall 3\""][..]),
        (json!([say("第1工場", seats)]), json!([say("第2工場", seats)]), &["1 comment from slide 1 \"第1工場\" to slide 1 \"第2工場\""]),
        (json!([say("Report of week 24", fence)]), json!([say("Report of week 25", fence)]), &[]),
        (json!([week(24, first), week(25, second)]), json!([week(25, second), week(26, first)]), &["1 comment from slide 1 \"Week 24\" to slide 2 \"Week 26\""]),
    ] {
        let output = update(&commented(&old), new.clone());
        assert_eq!((named(&output, "SLIDE_REVIEW_MOVED"), named(&output, "SLIDE_REVIEW_REMOVED")), (moved.iter().map(|text| (*text).to_owned()).collect(), Vec::new()), "{old} {new}");
    }
}

/// Somebody has set the order in which the cards of a slide are read. When the report has them in another order, each card is still read where it was read before. Where the
/// order was that of the report, it is that of the changed report.
#[test]
fn a_reading_order_goes_with_the_cards() {
    let card = |name: &str| json!({"label": name, "detail": format!("{name} is paid every month")});
    let section = |layout: &str, design: &str, names: &[&str]| {
        let (field, cards): (&str, Vec<Value>) = if design.is_empty() { ("body", names.iter().map(|name| card(name)["detail"].clone()).collect()) } else { ("items", names.iter().map(|name| card(name)).collect()) };
        json!([{"title": "Costs of the harbor", "layout": layout, field: cards}])
    };
    for (layout, design) in [("columns", "public"), ("columns", "trust"), ("columns", "stylish"), ("process", "trust"), ("process", "luxury"), ("columns", "")] {
        let made = made(&section(layout, design, &["Rent", "Staff", "Power"])[0], design);
        let texts = |document: &Value| -> Vec<String> {
            let slide = &document["deck"]["slides"][0];
            let words = |id: &Value| element(slide, id.as_str().unwrap()).to_string();
            let mut found: Vec<String> = slide["review"]["reading_order"].as_array().unwrap().iter().filter_map(|id| ["Rent", "Staff", "Power", "Visitors"].into_iter().find(|name| words(id).contains(name))).map(str::to_owned).collect();
            found.dedup();
            found
        };
        let slide = &made["deck"]["slides"][0];
        let order = |names: [&str; 3]| -> Vec<Value> {
            let ids: Vec<&Value> = slide["elements"].as_array().unwrap().iter().collect();
            let on = |element: &&&Value| names.iter().position(|name| element.to_string().contains(name));
            let mut cards: Vec<&&Value> = ids.iter().filter(|element| on(element).is_some()).collect();
            cards.sort_by_key(|element| on(element));
            ids.iter().filter(|element| on(element).is_none()).chain(cards).map(|element| element["id"].clone()).collect()
        };
        for (read, changed, expected) in [
            (["Power", "Staff", "Rent"], ["Staff", "Power", "Rent"], ["Power", "Staff", "Rent"]), (["Power", "Rent", "Staff"], ["Power", "Staff", "Rent"], ["Power", "Rent", "Staff"]),
            (["Rent", "Staff", "Power"], ["Staff", "Power", "Rent"], ["Staff", "Power", "Rent"]), (["Power", "Staff", "Rent"], ["Rent", "Staff", "Power"], ["Power", "Staff", "Rent"]),
            // Only one card was put elsewhere, and the report has changed the order of the two others or of all three.
            (["Power", "Rent", "Staff"], ["Staff", "Rent", "Power"], ["Power", "Rent", "Staff"]), (["Staff", "Rent", "Power"], ["Power", "Staff", "Rent"], ["Staff", "Rent", "Power"]),
            (["Rent", "Power", "Staff"], ["Staff", "Rent", "Power"], ["Rent", "Power", "Staff"]),
            // A new card takes the turn of the one that is gone, wherever it stands.
            (["Power", "Rent", "Staff"], ["Visitors", "Staff", "Power"], ["Power", "Visitors", "Staff"]), (["Rent", "Power", "Staff"], ["Staff", "Visitors", "Rent"], ["Rent", "Visitors", "Staff"]),
            (["Rent", "Staff", "Power"], ["Visitors", "Rent", "Staff"], ["Visitors", "Rent", "Staff"]),
        ] {
            let set = execute_request(json!({"op":"set_reading_order","document":made,"expected_revision":made["revision"],"slide_id":"slide-1","order":order(read)})).unwrap()["document"].clone();
            let output = update(&set, section(layout, design, &changed));
            assert_eq!((texts(&output["document"]), codes(&output)), (expected.map(str::to_owned).to_vec(), Vec::new()), "{layout} of {design}: {read:?} and then {changed:?}");
        }
    }
}

/// The number of a step stands where it stood, whatever the step says by now. So where a card is read in another turn than its place tells, it is read with the number that
/// it has now, and not with the one that it had.
#[test]
fn a_reading_order_keeps_the_numbers_with_their_cards() {
    let says = [("Rent", "The hall is paid every month"), ("Staff", "Five people work in two shifts"), ("Power", "The cranes need most of it"), ("Visitors", "Most guests come from Norway")];
    let sentence = |name: &str| says.iter().find(|(other, _)| *other == name).unwrap().1;
    for design in ["", "trust", "luxury", "dynamic"] {
        let section = |names: &[&str]| if design.is_empty() { json!({"title": "Costs of the harbor", "layout": "columns", "body": names.iter().map(|name| sentence(name)).collect::<Vec<_>>()}) }
            else { json!({"title": "Costs of the harbor", "layout": "process", "items": names.iter().map(|name| json!({"label": name, "detail": sentence(name)})).collect::<Vec<_>>()}) };
        let made = made(&section(&["Rent", "Staff", "Power"]), design);
        // Which step an element belongs to, by its ID: `body-0` and `number-0`, or `s1-step-1`, `s1-step-1-head` and `s1-step-1-number`.
        let step = |id: &str| -> Option<usize> {
            let own = if design.is_empty() { id.strip_prefix("body-").or_else(|| id.strip_prefix("number-"))? } else { id.strip_prefix("s1-step-")? };
            own.split('-').next()?.parse::<usize>().ok().map(|number| number - usize::from(!design.is_empty()))
        };
        let ids: Vec<&str> = made["deck"]["slides"][0]["elements"].as_array().unwrap().iter().map(|element| element["id"].as_str().unwrap()).collect();
        for (read, changed, expected) in [([2, 0, 1], ["Power", "Staff", "Rent"], ["Power", "Rent", "Staff"]), ([0, 2, 1], ["Staff", "Rent", "Power"], ["Rent", "Power", "Staff"]), ([1, 0, 2], ["Staff", "Visitors", "Rent"], ["Staff", "Rent", "Visitors"])] {
            let mut order = ids.clone();
            order.sort_by_key(|id| step(id).map(|own| read.iter().position(|other| *other == own)));
            let set = execute_request(json!({"op":"set_reading_order","document":made,"expected_revision":made["revision"],"slide_id":"slide-1","order":order})).unwrap()["document"].clone();
            let output = update(&set, json!([section(&changed)]));
            let mut turns: Vec<&str> = output["document"]["deck"]["slides"][0]["review"]["reading_order"].as_array().unwrap().iter().filter_map(|id| step(id.as_str().unwrap())).map(|step| changed[step]).collect();
            turns.dedup();
            assert_eq!((turns, codes(&output)), (expected.to_vec(), Vec::new()), "{design}: {read:?} and then {changed:?}");
        }
    }
}

/// The report of a document keeps what its author has said about the order of bars, for its slides are made anew from it.
#[test]
fn the_bars_of_a_report_run_as_it_says() {
    let bars = |options: Value| json!({"title": "Visitors", "layout": "chart", "chart": {"kind": "bar", "categories": ["North", "South"], "series": [{"name": "2026", "values": [3, 4]}], "options": options}});
    let turned = |document: &Value| elements(&document["deck"]["slides"][0]).into_iter().find(|element| element["type"] == "chart").unwrap()["options"]["category_axis"]["reverse"] == true;
    for design in ["", "trust"] {
        for (options, expected) in [(json!({}), true), (json!({"category_axis": {"reverse": true}}), true), (json!({"category_axis": {"reverse": false}}), false), (json!({"category_axis": {"reverse": false, "label_position": "low"}}), false)] {
            let document = made(&bars(options.clone()), design);
            assert_eq!(document["report"]["sections"][0]["chart"].get("options").cloned().unwrap_or(json!({})), options, "{design}");
            let saved = execute_request(json!({"op":"export_project","document":document})).unwrap();
            let opened = execute_request(json!({"op":"open_project","base64":saved["base64"],"checkpoint":saved["checkpoint"]})).unwrap();
            let again = execute_request(json!({"op":"update_report","document":opened,"expected_revision":opened["revision"],"report":opened["report"]})).unwrap()["document"].clone();
            assert_eq!([&document, &opened, &again].map(turned), [expected; 3], "{design}: {options}");
        }
    }
}

/// A transaction can change the report alone. What people have set on a slide is about what it shows then, and not about the section that stands in its place.
#[test]
fn comments_are_about_what_a_slide_shows_when_the_report_has_changed_alone() {
    let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
    let alone = |document: &Value, sections: &Value| execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/report/sections","value":sections}]}})).unwrap()["document"].clone();
    let places = |output: &Value, count: usize| (1..=count).map(|slide| output["document"]["deck"]["slides"].as_array().unwrap().iter().position(|next| next["review"]["comments"].as_array().into_iter().flatten().any(|comment| comment["id"] == format!("on-{slide}")))).collect::<Vec<_>>();
    let (team, hiring) = (say("Team", "Five people work on it."), say("Hiring", "Two more people start in May."));
    for subject in [
        say("Costs", "The rent has gone up by 9%."),
        json!({"title": "Costs", "layout": "columns", "items": [item("Rent", "It has gone up by 9%"), item("Power", "The price is fixed until June")]}),
        json!({"title": "Costs", "layout": "metrics", "metrics": [{"label": "Rent", "value": "4,310"}, {"label": "Power", "value": "1,270"}]}),
        json!({"title": "Costs", "layout": "table", "rows": [["Item", "2026"], ["Rent", "4,310"], ["Power", "1,270"], ["Water", "386"]]}),
        json!({"title": "Costs", "layout": "chart", "chart": {"kind": "bar", "categories": ["Rent", "Power", "Water"], "series": [{"name": "2026", "values": [4310, 1270, 386]}]}}),
    ] {
        let made = commented(&json!([subject, team]));
        // Another subject stands in its place, and the changed report has the first one nowhere, or on a slide of its own.
        let replaced = alone(&made, &json!([hiring, team]));
        let output = update(&replaced, json!([hiring, team]));
        assert_eq!((places(&output, 2), named(&output, "SLIDE_REVIEW_REMOVED")), (vec![None, Some(1)], vec!["1 comment on slide 1 \"Costs\"".to_owned()]), "{subject}");
        let output = update(&replaced, json!([hiring, team, subject]));
        assert_eq!((places(&output, 2), codes(&output)), (vec![Some(2), Some(1)], Vec::new()), "{subject}");
        // The same subject under another title is still the one of its slide.
        let renamed = with(subject.clone(), json!({"title": "What the house takes"}));
        let output = update(&alone(&made, &json!([renamed, team])), json!([renamed, team]));
        assert_eq!((places(&output, 2), codes(&output)), (vec![Some(0), Some(1)], Vec::new()), "{subject}");
    }
    // The same names beside other values make no subject the same. Metrics with the same labels at the same place are still taken for each other, and that is named.
    let figures = |title: &str, name: &str, values: [&str; 3]| json!({"title": title, "layout": "table", "rows": [["Town", name], ["Tokyo", values[0]], ["Osaka", values[1]], ["Kobe", values[2]]]});
    let cards = |title: &str, values: [&str; 3]| json!({"title": title, "layout": "metrics", "metrics": [{"label": "Tokyo", "value": values[0]}, {"label": "Osaka", "value": values[1]}, {"label": "Kobe", "value": values[2]}]});
    for (sales, visitors) in [(figures("Sales", "Sales", ["1,200", "800", "270"]), figures("Visitors", "Visitors", ["51", "62", "73"])), (cards("Sales", ["1,200", "800", "270"]), cards("Visitors", ["51", "62", "73"]))] {
        let replaced = alone(&commented(&json!([sales, team])), &json!([visitors, team]));
        let output = update(&replaced, json!([visitors, team]));
        let named = [named(&output, "SLIDE_REVIEW_REMOVED"), named(&output, "SLIDE_REVIEW_MOVED")].concat();
        assert_eq!((places(&output, 2)[1], named.len()), (Some(1), 1), "{sales}: {named:?}");
        assert_eq!(places(&output, 2)[0], Some(0).filter(|_| sales["layout"] == "metrics"), "{sales}: {named:?}");
        assert_eq!(places(&update(&replaced, json!([visitors, team, sales])), 2), [Some(2), Some(1)], "{sales}");
    }
    // Two slides with the same title are told apart by what they show.
    let (pilot, suppliers) = (say("Results", "The pilot saved 12 hours a week."), say("Results", "The suppliers deliver two days earlier."));
    let turned = json!([suppliers, team, pilot]);
    let output = update(&alone(&commented(&json!([pilot, team, suppliers])), &turned), turned.clone());
    assert_eq!((places(&output, 3), codes(&output)), (vec![Some(2), Some(1), Some(0)], Vec::new()));
    // That holds as well if both say much of the same.
    let shift = |first: &str, second: &str| json!({"title": "Shift", "layout": "table", "rows": [["Day", "Who"], ["Monday", "Anna"], ["Tuesday", "Ben"], ["Thursday", first], ["Friday", second]]});
    let (early, late) = (shift("Carl", "Dora"), shift("Emil", "Fay"));
    let turned = json!([late, team, early]);
    let output = update(&alone(&commented(&json!([early, team, late])), &turned), turned.clone());
    assert_eq!((places(&output, 3), codes(&output)), (vec![Some(2), Some(1), Some(0)], Vec::new()));
}

/// A document whose report has other sections by now, and whose slides are the ones that it had.
fn told_alone(document: &Value, sections: &Value) -> Value { edited(document, vec![json!({"op":"replace","path":"/report/sections","value":sections})]) }

/// On which slide each comment is by now.
fn commented_places(output: &Value, count: usize) -> Vec<Option<usize>> {
    let slides = output["document"]["deck"]["slides"].as_array().unwrap();
    let is_on = |slide: &Value, id: &str| slide["review"]["comments"].as_array().into_iter().flatten().any(|comment| comment["id"] == id);
    (1..=count).map(|comment| slides.iter().position(|slide| is_on(slide, &format!("on-{comment}")))).collect()
}

/// A transaction can put another subject below a title that stays. The slide still shows the first one, so what people have set there goes where it goes without that
/// transaction, whatever the slide has: a table, a chart, cards, a diagram or a picture.
#[test]
fn comments_are_about_what_a_slide_shows_when_the_title_has_stayed() {
    let below = |title: &str, content: &Value| with(content.clone(), json!({"title": title}));
    let bars = |name: &str, categories: [&str; 3], values: [u32; 3]| json!({"layout": "chart", "chart": {"kind": "bar", "categories": categories, "series": [{"name": name, "values": values}]}});
    let events = |events: [[&str; 3]; 2]| json!({"layout": "timeline", "items": events.map(|[date, label, detail]| with(item(label, detail), json!({"date": date})))});
    let nodes = |names: [&str; 3]| json!({"layout": "diagram", "graph": {"nodes": names.iter().enumerate().map(|(at, name)| json!({"id": format!("n{at}"), "label": name})).collect::<Vec<_>>(), "edges": [{"id": "a", "source": "n0", "target": "n1"}, {"id": "b", "source": "n1", "target": "n2"}]}});
    let photo = |width: u32, caption: &str| json!({"layout": "image", "image": with(picture(width, 180), json!({"alt": "A photo", "caption": caption})), "body": ["Taken last week"]});
    let (cover, team) = (json!({"title": "The year of the shop", "layout": "cover", "body": ["For the board"]}), json!({"title": "Team", "layout": "statement", "body": ["Five people work on it."]}));
    let chapter = json!({"layout": "section"});
    let rent = json!({"layout": "table", "rows": [["Item", "2026"], ["Rent", "4,310"], ["Power", "1,270"], ["Water", "386"]]});
    let cards = json!({"layout": "columns", "items": [item("Norway", "Guests stay for a week"), item("Chile", "Groups come in January")]});
    for (old, new) in [
        (rent.clone(), json!({"layout": "table", "rows": [["Country", "Visitors"], ["Norway", "812"], ["Chile", "95"], ["Japan", "2,204"]]})),
        // The names of the rows are the same, and what stands beside them is not.
        (rent, json!({"layout": "table", "rows": [["Item", "Name"], ["Rent", "Anna"], ["Power", "Ben"], ["Water", "Carl"]]})),
        (bars("2026", ["Rent", "Power", "Water"], [4310, 1270, 386]), bars("Complaints", ["Rent", "Power", "Water"], [3, 5, 4])),
        (json!({"layout": "metrics", "metrics": [{"label": "Rent", "value": "4,310"}, {"label": "Power", "value": "1,270"}]}), json!({"layout": "metrics", "metrics": [{"label": "Norway", "value": "812"}, {"label": "Chile", "value": "95"}]})),
        (json!({"layout": "statement", "body": ["The rent has gone up by 9%.", "The contract ends in June."]}), json!({"layout": "statement", "body": ["Visitors from Norway stay longest.", "Guides speak four languages."]})),
        (json!({"layout": "columns", "items": [item("家賃", "9% 上がりました"), item("電気", "6 月まで据え置きです")]}), json!({"layout": "columns", "items": [item("団体客", "1 月に多く訪れます"), item("案内係", "4 か国語を話します")]})),
        (events([["2027-04-01", "Opening", "The doors open"], ["2027-05-15", "Survey", "We ask the visitors"]]), events([["2028-02-01", "Tender", "Builders send offers"], ["2028-09-15", "Roof", "Workers replace the tiles"]])),
        (nodes(["Front desk", "Warehouse", "Driver"]), nodes(["Visitor", "Ticket gate", "Museum guide"])),
        (photo(320, "The shop at the quay"), photo(300, "The old museum tower")),
        (photo(320, "Photo"), photo(300, "Photo")),
        (chapter.clone(), cards.clone()),
        (cards, chapter),
    ] {
        let (first, second) = (below("What we know", &old), below("What we know", &new));
        let made = commented(&json!([cover, first, team]));
        let alone = told_alone(&made, &json!([cover, second, team]));
        // With the same title and the same words, another chart or picture is a new state of the first one, also where the report has that as well. A chapter has no more
        // than its title.
        let behind = if second["chart"].is_null() && second["image"].is_null() && first["layout"] != "section" { 3 } else { 1 };
        for (sections, expected) in [
            (json!([cover, second, team, below("Last year", &old)]), Some([0, behind, 2].map(Some).to_vec())),
            (json!([cover, below("Last year", &old), team, second]), None),
            (json!([cover, below("Last year", &old), team]), Some([0, 1, 2].map(Some).to_vec())),
            (json!([cover, first, team]), Some([0, 1, 2].map(Some).to_vec())),
            (json!([cover, team]), Some(vec![Some(0), None, Some(1)])),
            (json!([cover, second, team]), None), (json!([cover, below("Last year", &new), team]), None),
        ] {
            let [plain, output] = [&made, &alone].map(|document| update(document, sections.clone()));
            assert_eq!(commented_places(&output, 3), commented_places(&plain, 3), "{old} and then {new}: {sections}");
            assert_eq!(codes(&output), codes(&plain), "{old} and then {new}: {sections}");
            if let Some(expected) = expected { assert_eq!(commented_places(&output, 3), expected, "{old} and then {new}: {sections}"); }
        }
    }
    // Two of five rows are the same. The changed report tells whether somebody has written on the slide or another table has come: it has the first one as well.
    let rows = |others: [[&str; 2]; 3]| {
        let rows = [&[["Item", "2026"], ["Rent", "4,310"], ["Power", "1,270"]][..], &others[..]].concat();
        json!({"layout": "table", "rows": rows})
    };
    let [old, new] = [rows([["Water", "386"], ["Phone", "77"], ["Paper", "41"]]), rows([["Guides", "905"], ["Tickets", "612"], ["Coffee", "58"]])];
    let made = commented(&json!([cover, below("What we know", &old), team]));
    let alone = told_alone(&made, &json!([cover, below("What we know", &new), team]));
    for (sections, expected) in [
        (json!([cover, below("What we know", &new), team, below("Last year", &old)]), 3), (json!([cover, below("Last year", &old), team, below("What we know", &new)]), 1),
        (json!([cover, below("Last year", &old), team]), 1), (json!([cover, below("What we know", &new), team]), 1),
    ] {
        for document in [&made, &alone] { assert_eq!(commented_places(&update(document, sections.clone()), 3), [0, expected, 2].map(Some), "{sections}"); }
    }
    // Without a design no slide can be made from a chapter. The slide with the chart still shows no chapter.
    let costs = below("What we know", &bars("2026", ["Rent", "Power", "Water"], [4310, 1270, 386]));
    let mut plain = execute_request(json!({"op":"compile","report":report(json!([costs, team]))})).unwrap();
    plain["deck"]["slides"][0]["review"]["comments"] = json!([{"id":"on-1","author":"Reviewer","initials":"R","timestamp":"2026-12-01T09:00:00Z","text":"Please check","x":10,"y":10}]);
    let alone = told_alone(&document(&plain, &report(json!([costs, team]))), &json!([{"title": "What we know", "layout": "section"}, team]));
    assert_eq!(commented_places(&update(&alone, json!([below("Last year", &costs), team])), 1), [Some(0)]);
}

/// The values of such a slide keep their links to the file that they come from, where the changed report has them.
#[test]
fn links_go_with_what_a_slide_shows_when_the_title_has_stayed() {
    let (cities, others) = (["Tokyo|120", "Osaka|91", "Kobe|45"], ["Nara|37", "Sendai|25", "Otaru|18"]);
    let before = from_one_file("City|Sales", &[("Sales", &cities), ("The north", &others)], &[0, 1]);
    let staff = json!({"title": "Sales", "layout": "table", "rows": [["Team", "People"], ["Front desk", "5"], ["Drivers", "11"]]});
    let sections = |first: &Value| { let mut sections = before["report"]["sections"].clone(); sections[0] = first.clone(); sections };
    let alone = told_alone(&before, &sections(&staff));
    let moved = with(before["report"]["sections"][0].clone(), json!({"title": "Last year"}));
    let mut next = sections(&staff);
    next.as_array_mut().unwrap().push(moved);
    for (sections, expected) in [(next, [("slide-2", 6), ("slide-3", 6)]), (before["report"]["sections"].clone(), [("slide-1", 6), ("slide-2", 6)])] {
        let output = update(&alone, sections);
        let mut found = std::collections::BTreeMap::new();
        for link in output["document"]["bindings"].as_array().unwrap() { assert_ne!(link["stale"], true); *found.entry(link["slide_id"].as_str().unwrap()).or_insert(0) += 1; }
        assert_eq!((found.into_iter().collect::<Vec<_>>(), codes(&output)), (expected.to_vec(), Vec::new()));
    }
}

/// Somebody has corrected a word or a number on a slide by hand. It is still the slide of its section, also when the changed report gives that one another title.
#[test]
fn comments_stay_on_a_slide_that_somebody_has_corrected() {
    let say = |title: &str, texts: &[&str]| json!({"title": title, "layout": "statement", "body": texts});
    let team = say("Team", &["Five people work on it."]);
    let (rent, end) = ("The rent has gone up by 9%.", "The contract ends in June.");
    for (was, now) in [([rent, end], [rent, "The contract ends in July."]), ([rent, end], ["The rent has fallen by 9%.", end]), ([rent, end], ["The rent has gone up by 10%.", "The contract ends in July."]), (["家賃は 9% 上がりました。", "契約は 6 月に終わります。"], ["家賃は 8% 上がりました。", "契約は 7 月に終わります。"])] {
        let made = commented(&json!([say("What we know", &was), team]));
        let mut edited = made.clone();
        for (was, now) in was.iter().zip(now).filter(|(was, now)| *was != now) {
            let id = elements(&edited["deck"]["slides"][0]).into_iter().find(|element| element["text"].as_str().is_some_and(|text| text.contains(was))).unwrap_or_else(|| panic!("{was}"));
            let text = id["text"].as_str().unwrap().replace(was, now);
            edited = execute_request(json!({"op":"replace_text_content","document":edited,"expected_revision":edited["revision"],"slide_id":"slide-1","id":id["id"],"text":text})).unwrap()["document"].clone();
        }
        for sections in [json!([say("Last year", &was), team]), json!([team, say("Last year", &was)]), json!([say("What we know", &["Two more people start in May."]), team])] {
            let output = update(&edited, sections.clone());
            let place = sections.as_array().unwrap().iter().position(|section| section["title"] != "Team");
            assert_eq!(commented_places(&output, 2), [place, place.map(|at| 1 - at)], "{now:?}: {sections}");
        }
    }
    // Nothing is left on the slide but its title and its frame, or its title is a text by now and a text the title.
    let made = commented(&json!([say("What we know", &[rent, end]), team]));
    let slide = &made["deck"]["slides"][0];
    let left: Vec<&Value> = slide["elements"].as_array().unwrap().iter().filter(|element| ["s1-title", "s1-footer", "s1-page"].contains(&element["id"].as_str().unwrap())).collect();
    let emptied = edited(&made, vec![json!({"op":"replace","path":"/deck/slides/0/elements","value":left})]);
    let write = |document: &Value, id: &str, text: &str| execute_request(json!({"op":"replace_text_content","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":id,"text":text})).unwrap()["document"].clone();
    let one = commented(&json!([say("What we know", &[rent]), team]));
    let exchanged = write(&write(&one, "s1-title", rent), "s1-statement", "What we know");
    for (document, texts) in [(emptied, vec![rent, end]), (exchanged, vec![rent])] {
        let sections = json!([say("Last year", &texts), team]);
        assert_eq!(commented_places(&update(&document, sections.clone()), 2), [Some(0), Some(1)], "{sections}");
    }
}
