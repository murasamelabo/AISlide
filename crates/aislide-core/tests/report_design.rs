use aislide_core::{execute_request, report::{compile_report, compile_report_with, sample_report, ReportInput}, setup::{Setup, DEFAULT}};
use serde_json::{json, Value};

const PRESETS: [&str; 7] = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];

fn japanese_report() -> ReportInput {
    serde_json::from_value(json!({
        "title": "\u{9867}\u{5ba2}\u{4f53}\u{9a13}\u{6539}\u{5584}\u{30d7}\u{30ed}\u{30b0}\u{30e9}\u{30e0} \u{4e2d}\u{9593}\u{5831}\u{544a}",
        "subtitle": "\u{5408}\u{6210}\u{30c7}\u{30fc}\u{30bf}\u{306b}\u{3088}\u{308b}\u{8a2d}\u{8a08}\u{691c}\u{8a3c}\u{7528}\u{306e}\u{30b5}\u{30f3}\u{30d7}\u{30eb}\u{8cc7}\u{6599}\u{3067}\u{3059}\u{3002}",
        "period": "2026\u{5e74} \u{7b2c}3\u{56db}\u{534a}\u{671f} / \u{30c7}\u{30e2}",
        "source": "AISlide \u{306e}\u{5408}\u{6210}\u{30c7}\u{30fc}\u{30bf}\u{3002}\u{5b9f}\u{5728}\u{306e}\u{4e8b}\u{5b9f}\u{3067}\u{306f}\u{3042}\u{308a}\u{307e}\u{305b}\u{3093}\u{3002}",
        "sections": [
            {"title": "\u{9867}\u{5ba2}\u{4f53}\u{9a13}\u{6539}\u{5584}\n\u{4e2d}\u{9593}\u{5831}\u{544a}", "layout": "cover", "body": ["\u{5408}\u{6210}\u{30c7}\u{30fc}\u{30bf} / \u{30c7}\u{30b6}\u{30a4}\u{30f3}\u{691c}\u{8a3c}"]},
            {"title": "\u{6539}\u{5584}\u{306e}\u{4e09}\u{3064}\u{306e}\u{67f1}", "layout": "columns", "body": [
                "\u{901f}\u{3055}\n\u{554f}\u{3044}\u{5408}\u{308f}\u{305b}\u{3078}\u{306e}\u{521d}\u{56de}\u{56de}\u{7b54}\u{3092}\u{65e9}\u{3081}\u{308b}\u{3002}",
                "\u{6b63}\u{78ba}\u{3055}\n\u{56de}\u{7b54}\u{5185}\u{5bb9}\u{3092}\u{4e00}\u{5ea6}\u{3067}\u{6b63}\u{3057}\u{304f}\u{4f1d}\u{3048}\u{308b}\u{3002}",
                "\u{7d99}\u{7d9a}\n\u{6539}\u{5584}\u{306e}\u{52b9}\u{679c}\u{3092}\u{6bce}\u{6708}\u{78ba}\u{8a8d}\u{3059}\u{308b}\u{3002}"]},
            {"title": "\u{4e3b}\u{8981}\u{6307}\u{6a19}\u{ff08}\u{5408}\u{6210}\u{5024}\u{ff09}", "layout": "metrics",
                "metrics": [{"label": "\u{521d}\u{56de}\u{56de}\u{7b54}\u{6642}\u{9593}", "value": "4.2\u{6642}\u{9593}"}, {"label": "\u{89e3}\u{6c7a}\u{7387}", "value": "87%"}, {"label": "\u{6e80}\u{8db3}\u{5ea6}", "value": "4.1/5"}],
                "body": ["\u{6570}\u{5024}\u{306f}\u{3059}\u{3079}\u{3066}\u{8aac}\u{660e}\u{7528}\u{306e}\u{5408}\u{6210}\u{5024}\u{3067}\u{3059}\u{3002}"]},
            {"title": "\u{30c1}\u{30e3}\u{30cd}\u{30eb}\u{5225}\u{306e}\u{72b6}\u{6cc1}", "layout": "table", "body": ["\u{4ef6}\u{6570}\u{306f}\u{5408}\u{6210}\u{30c7}\u{30fc}\u{30bf}\u{3067}\u{3059}\u{3002}"],
                "rows": [["\u{30c1}\u{30e3}\u{30cd}\u{30eb}", "\u{4ef6}\u{6570}", "\u{5bfe}\u{5fdc}\u{65b9}\u{91dd}"], ["\u{96fb}\u{8a71}", "120", "\u{6298}\u{308a}\u{8fd4}\u{3057}\u{3092}\u{77ed}\u{7e2e}"], ["\u{30e1}\u{30fc}\u{30eb}", "340", "\u{30c6}\u{30f3}\u{30d7}\u{30ec}\u{30fc}\u{30c8}\u{6574}\u{5099}"], ["\u{30c1}\u{30e3}\u{30c3}\u{30c8}", "510", "\u{81ea}\u{52d5}\u{5fdc}\u{7b54}\u{3092}\u{62e1}\u{5145}"]]},
            {"title": "\u{56db}\u{534a}\u{671f}\u{3054}\u{3068}\u{306e}\u{554f}\u{3044}\u{5408}\u{308f}\u{305b}\u{4ef6}\u{6570}", "layout": "chart", "body": ["\u{5408}\u{6210}\u{5024}\u{3067}\u{306f}\u{7b2c}2\u{56db}\u{534a}\u{671f}\u{306b}\u{5897}\u{52a0}\u{3057}\u{3066}\u{3044}\u{307e}\u{3059}\u{3002}"],
                "chart": {"kind": "column", "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{"name": "\u{4ef6}\u{6570}\u{ff08}\u{5408}\u{6210}\u{ff09}", "values": [820, 910, 870, 960], "color": "087F73"}]}},
            {"title": "\u{6539}\u{5584}\u{306e}\u{9032}\u{3081}\u{65b9}", "layout": "process", "body": ["\u{73fe}\u{72b6}\u{3092}\u{6e2c}\u{308b}", "\u{539f}\u{56e0}\u{3092}\u{7279}\u{5b9a}\u{3059}\u{308b}", "\u{5bfe}\u{7b56}\u{3092}\u{8a66}\u{3059}", "\u{52b9}\u{679c}\u{3092}\u{78ba}\u{8a8d}\u{3059}\u{308b}"]},
            {"title": "\u{7d50}\u{8ad6}", "layout": "statement", "body": ["\u{521d}\u{56de}\u{56de}\u{7b54}\u{306e}\u{901f}\u{3055}\u{304c}\u{6e80}\u{8db3}\u{5ea6}\u{3092}\u{5de6}\u{53f3}\u{3059}\u{308b}\u{3002}\n\u{6b21}\u{56db}\u{534a}\u{671f}\u{306f}\u{5fdc}\u{7b54}\u{6642}\u{9593}\u{306e}\u{77ed}\u{7e2e}\u{306b}\u{96c6}\u{4e2d}\u{3059}\u{308b}\u{3002}"]},
            {"title": "\u{4e8c}\u{3064}\u{306e}\u{9078}\u{629e}\u{80a2}", "layout": "columns", "body": ["A\u{6848}\n\u{65e2}\u{5b58}\u{4f53}\u{5236}\u{3067}\u{624b}\u{9806}\u{3092}\u{898b}\u{76f4}\u{3059}\u{3002}", "B\u{6848}\n\u{5c02}\u{4efb}\u{30c1}\u{30fc}\u{30e0}\u{3092}\u{65b0}\u{8a2d}\u{3059}\u{308b}\u{3002}"]},
            {"title": "\u{6700}\u{91cd}\u{8981}\u{6307}\u{6a19}", "layout": "metrics", "metrics": [{"label": "\u{4e00}\u{6b21}\u{89e3}\u{6c7a}\u{7387}", "value": "87%"}],
                "body": ["\u{4e00}\u{5ea6}\u{306e}\u{5bfe}\u{5fdc}\u{3067}\u{89e3}\u{6c7a}\u{3057}\u{305f}\u{5272}\u{5408}\u{3002}", "\u{51fa}\u{5178}\u{ff1a}\u{5408}\u{6210}\u{30c7}\u{30fc}\u{30bf}\u{3002}"]},
            {"title": "\u{6b21}\u{306e}\u{56db}\u{3064}\u{306e}\u{884c}\u{52d5}", "layout": "columns", "body": [
                "\u{6e2c}\u{5b9a}\n\u{57fa}\u{6e96}\u{5024}\u{3092}\u{78ba}\u{5b9a}\u{3059}\u{308b}\u{3002}", "\u{8a66}\u{884c}\n\u{5c0f}\u{898f}\u{6a21}\u{306b}\u{8a66}\u{3059}\u{3002}",
                "\u{8a55}\u{4fa1}\n\u{7d50}\u{679c}\u{3092}\u{6bd4}\u{8f03}\u{3059}\u{308b}\u{3002}", "\u{5c55}\u{958b}\n\u{52b9}\u{679c}\u{306e}\u{3042}\u{308b}\u{65bd}\u{7b56}\u{3092}\u{5e83}\u{3052}\u{308b}\u{3002}"]}
        ]
    })).unwrap()
}

fn elements(deck: &Value) -> impl Iterator<Item = (&Value, &Value)> {
    deck["slides"].as_array().unwrap().iter().flat_map(|slide| slide["elements"].as_array().unwrap().iter().map(move |element| (slide, element)))
}

fn run_languages(deck: &Value) -> Vec<String> {
    elements(deck).flat_map(|(_, element)| element["format"]["paragraphs"].as_array().into_iter().flatten())
        .flat_map(|paragraph| paragraph["runs"].as_array().unwrap().iter()).filter_map(|run| run["style"]["language"].as_str().map(String::from)).collect()
}

fn compiled(report: &ReportInput, preset: &str) -> Value {
    let compiled = compile_report_with(report, &Setup { design_preset: Some(preset.into()), ..Default::default() }).unwrap_or_else(|error| panic!("{preset}: {error}"));
    serde_json::to_value(&compiled).unwrap()
}

fn assert_designed(deck: &Value, preset: &str, slides: usize) {
    assert_eq!(deck["slides"].as_array().unwrap().len(), slides);
    let tokens = execute_request(json!({"op":"design_tokens","deck":deck})).unwrap();
    assert_eq!(tokens["source"], format!("preset:{preset}"), "compiled decks keep the unmodified preset design");
    for slide in deck["slides"].as_array().unwrap() {
        assert!(matches!(slide["layout_id"].as_str(), Some("preset-title-only" | "preset-cover" | "preset-statement")), "{preset} {}", slide["id"]);
        assert!(slide.get("hide_master_graphics").is_none(), "{preset} keeps master decorations");
    }
    let report = execute_request(json!({"op":"measure_layout","deck":deck})).unwrap();
    let overflow: Vec<&Value> = report["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "TEXT_OVERFLOW" && !issue["message"].as_str().unwrap().starts_with("layout:") && !issue["message"].as_str().unwrap().starts_with("master:")).collect();
    assert!(overflow.is_empty(), "{preset} overflow {overflow:?}");
    let bytes = execute_request(json!({"op":"export","deck":deck})).unwrap();
    assert!(bytes["base64"].as_str().is_some_and(|value| !value.is_empty()));
}

#[test]
fn every_preset_compiles_the_english_sample_into_pattern_slides() {
    for preset in PRESETS {
        let mut report = sample_report();
        let deck = compiled(&report, preset)["deck"].clone();
        assert_designed(&deck, preset, 12);
        let languages = run_languages(&deck);
        assert!(languages.iter().filter(|language| *language == "en-US").count() > 40, "{preset} English runs are tagged en-US");
        let cover = &deck["slides"][0];
        assert_eq!(cover["layout_id"], "preset-cover");
        let placeholders: Vec<&str> = cover["elements"].as_array().unwrap().iter().filter_map(|element| element["format"]["placeholder"]["kind"].as_str()).collect();
        assert_eq!(placeholders, ["title", "subtitle", "body"], "{preset} cover fills the title, the subtitle and the date line of its layout");
        let meta = cover["elements"].as_array().unwrap().iter().find(|element| element["id"] == "s1-meta").unwrap();
        assert!(meta["text"].as_str().unwrap().contains(&report.period), "{preset}: {}", meta["text"]);
        for (index, slide) in deck["slides"].as_array().unwrap().iter().enumerate() {
            let number = slide["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "slide_number");
            assert_eq!(number.map(|element| element["text"].as_str().unwrap().to_owned()), (index > 0).then(|| (index + 1).to_string()), "{preset} numbers its content slides with a field");
        }
        // Wide letters, so that the title is too long in every font a machine may have.
        report.sections[0].title = "WWWWWWWWW ".repeat(9).trim().into();
        let error = compile_report_with(&report, &Setup { design_preset: Some(preset.into()), ..Default::default() }).unwrap_err().to_string();
        assert!(error.contains(&format!("report.sections[0].title does not fit the {preset} cover title")), "a cover title is never shrunk: {error}");
        // Each line of the body is a card of its own, and the three stand side by side.
        let cards: Vec<_> = deck["slides"][1]["elements"].as_array().unwrap().iter().filter(|element| element["id"].as_str().unwrap().ends_with(".card")).collect();
        assert!(cards.len() == 3 && cards.iter().all(|card| card["y"] == cards[0]["y"]), "{preset} three columns use columns/3");
        let metrics = &deck["slides"][2];
        assert!(metrics["elements"].as_array().unwrap().iter().any(|element| element["id"] == "s3-i4.value"));
        assert!(metrics["elements"].as_array().unwrap().iter().any(|element| element["id"] == "s3-note"), "{preset} a caveat stands in small print");
        let table = &deck["slides"][3];
        assert!(table["elements"].as_array().unwrap().iter().any(|element| element["id"] == "s7-primary" && element["type"] == "table"));
        assert!(table["elements"].as_array().unwrap().iter().any(|element| element["id"] == "s7-decision"), "{preset} the conclusion sits in the message band");
        // What is done in an order has numbers.
        for slide in [7, 10] { assert_eq!(deck["slides"][slide]["elements"].as_array().unwrap().iter().filter(|element| element["id"].as_str().unwrap().ends_with(".number")).count(), 3, "{preset} {slide}"); }
    }
}

#[test]
fn every_preset_compiles_a_japanese_report_with_every_layout() {
    let report = japanese_report();
    for preset in PRESETS {
        let output = compiled(&report, preset);
        let deck = &output["deck"];
        assert_designed(deck, preset, 10);
        let languages = run_languages(deck);
        assert!(languages.iter().filter(|language| *language == "ja-JP").count() > 30, "{preset} Japanese runs are tagged ja-JP");
        let chart = elements(deck).find(|(_, element)| element["type"] == "chart").unwrap().1;
        assert_eq!(chart["series"][0]["color"], "@accent1", "{preset} charts follow theme accents");
        let process = &deck["slides"][5];
        let ids: Vec<&str> = process["elements"].as_array().unwrap().iter().map(|element| element["id"].as_str().unwrap()).collect();
        assert_eq!(ids.iter().filter(|id| id.starts_with("s9-") && id.ends_with(".card")).count(), 4, "{preset} process keeps four steps");
        assert!(ids.iter().any(|id| id.contains(".to.") || id.ends_with(".number")), "{preset} process draws arrows or numbers");
        assert!(output["issues"].as_array().unwrap().iter().any(|issue| issue["code"] == "FONT_PARITY_UNVERIFIED"));
    }
}

/// Beside its message a table has more height than above it, but less width. It keeps its bold names and the columns that its content asks for where one
/// of the two has room for them.
#[test]
fn a_table_is_set_densely_only_where_it_has_no_room_as_usual() {
    let look = |rows: usize| {
        // The long name in the first row takes width from the column beside it, whose texts would stand on one line in columns of one width.
        let cells: Vec<[String; 2]> = (0..rows).map(|row| [if row == 0 { "会議".repeat(25) } else { "部門".into() }, "会議".repeat(13)]).collect();
        let section = json!({"title":"What is open","layout":"table","body":["Decide by Friday"],"rows":std::iter::once(["Case".to_owned(), "State".to_owned()]).chain(cells).collect::<Vec<_>>()});
        let output = compiled(&serde_json::from_value(json!({"title":"Open cases","subtitle":"Synthetic","period":"2026","source":"Synthetic","sections":[section]})).unwrap(), "trust");
        let table = elements(&output["deck"]).find(|(_, element)| element["type"] == "table").unwrap().1;
        let named = table["format"]["cells"].as_array().unwrap().iter().filter(|cell| cell["column"] == 0).all(|cell| cell["style"]["text_style"]["bold"] == true);
        assert_eq!(table["id"], "s1-primary");
        let shared = elements(&output["deck"]).any(|(_, element)| element["id"] == "s1-support");
        (shared, named)
    };
    assert_eq!([6, 7, 9].map(look), [(false, true), (true, true), (false, false)]);
}

fn table(rows: usize, columns: usize, cell: &str, note: &str) -> Value {
    let cells: Vec<Vec<String>> = (0..rows).map(|row| (0..columns).map(|column| if row == 0 { format!("Q{column}") } else if column == 0 { format!("Team {row}") } else { cell.to_owned() }).collect()).collect();
    json!({"title": "What is open", "layout": "table", "body": [note], "rows": cells})
}

fn report_of(sections: Vec<Value>) -> ReportInput {
    serde_json::from_value(json!({"title": "Open cases", "subtitle": "Synthetic", "period": "2026", "source": "Synthetic", "sections": sections})).unwrap()
}

/// A note costs a table that needs the page only the line that it stands on, above the table.
#[test]
fn a_note_leaves_a_large_table_the_width_of_the_page() {
    let (text, note) = (["until the next review", "wait for a reply", "one more day"], "These are the cases that nobody has closed by Friday.");
    for preset in PRESETS {
        let tables = [table(8, 5, &text[..2].join(" and "), note), table(12, 5, text[1], note), table(12, 7, text[2], note), table(12, 7, "120", note)];
        let output = compiled(&report_of(tables.into()), preset);
        assert_designed(&output["deck"], preset, 4);
        for (index, slide) in output["deck"]["slides"].as_array().unwrap().iter().enumerate() {
            let find = |name: &str| slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == format!("s{}-{name}", index + 1));
            let table = find("primary").unwrap();
            let side = |element: &Value, side: &str| element[side].as_f64().unwrap();
            assert!(side(table, "font_size") >= 16.0, "{preset} {index}: {}", table["font_size"]);
            // Short cells leave room for the note as a conclusion below or beside the table.
            let Some(above) = find("lead-message") else { assert!(index == 3 || ["decision", "support"].iter().any(|name| find(name).is_some()), "{preset} {index}"); continue; };
            assert!(index < 3, "{preset}: numbers have room as before");
            let gap = side(table, "y") - side(above, "y") - side(above, "height");
            assert!((12.0..=32.0).contains(&gap) && side(table, "width") == side(above, "width") && side(above, "font_size") >= side(table, "font_size"), "{preset} {index}: {gap} {above}");
            assert!(side(table, "y") + side(table, "height") > 540.0, "{preset} {index}: the table fills the page");
        }
        assert!((0..3).any(|index| elements(&output["deck"]).any(|(_, element)| element["id"] == format!("s{}-lead-message", index + 1))), "{preset}");
    }
}

fn side(element: &Value, side: &str) -> f64 { element[side].as_f64().unwrap_or_else(|| panic!("{side} of {element}")) }

fn chart(kind: &str, categories: usize) -> Value { json!({"kind": kind, "categories": (1..=categories).map(|at| format!("Office {at}")).collect::<Vec<_>>(), "series": [{"name": "Minutes", "values": (1..=categories).collect::<Vec<_>>()}]}) }

/// A conclusion keeps its place whatever stands beside it, and a source or a caveat stands below everything in small print without a ground.
#[test]
fn a_source_or_a_caveat_stands_in_small_print_below_the_content() {
    let items = json!([{"label": "Slots", "detail": "More of them."}, {"label": "Papers", "detail": "Read before."}, {"label": "Notice", "detail": "Quiet hours."}]);
    let dated = json!([{"label": "Slots", "date": "2026-04"}, {"label": "Papers", "date": "2026-05"}]);
    let metrics = json!([{"label": "Wait", "value": "20 min"}, {"label": "Visits", "value": "180"}, {"label": "Desks", "value": "4"}]);
    let graph = json!({"nodes": [{"id": "a", "label": "Slots"}, {"id": "b", "label": "Papers"}], "edges": [{"id": "e", "source": "a", "target": "b"}]});
    let kinds = [
        json!({"layout": "metrics", "metrics": metrics}), json!({"layout": "metrics", "metrics": [metrics[0]]}), json!({"layout": "table", "rows": [["A", "B"], ["One", "1"], ["Two", "2"]]}), json!({"layout": "chart", "chart": chart("column", 4)}), json!({"layout": "chart", "chart": chart("pie", 4)}),
        json!({"layout": "chart", "chart": chart("line", 4), "items": items}), json!({"layout": "columns", "items": items}), json!({"layout": "process", "items": items}), json!({"layout": "timeline", "items": dated}), json!({"layout": "diagram", "graph": graph}), json!({"layout": "agenda", "items": [{"label": "Slots"}, {"label": "Papers"}]}),
    ];
    for [conclusion, note] in [["More slots shorten the wait.", "Note: all values are synthetic."], ["枠を増やすと待ち時間が短くなる。", "注：数値はすべて合成値です。"], ["More slots shorten the wait.", "Source: desk log, 2026"]] {
        for preset in PRESETS {
            let sections = kinds.iter().flat_map(|kind| [json!([conclusion]), json!([conclusion, note]), json!([note])].map(|body| { let mut section = kind.clone(); section["title"] = json!("Waits"); section["body"] = body; section })).collect();
            let deck = compiled(&report_of(sections), preset)["deck"].clone();
            assert_designed(&deck, preset, kinds.len() * 3);
            for (index, slide) in deck["slides"].as_array().unwrap().iter().enumerate() {
                let (all, own) = (slide["elements"].as_array().unwrap(), format!("{}-", slide["id"].as_str().unwrap()));
                let small = all.iter().find(|element| element["id"] == format!("{own}note"));
                let says = |element: &&Value, words: &str| element["text"].as_str().is_some_and(|text| text.contains(words));
                assert!(index % 3 == 2 || all.iter().any(|element| says(&element, conclusion)), "{preset} {index}: the conclusion is there");
                // A single number needs something beside it, and that is the note where nothing else is there.
                if index % 3 == 0 || index == 5 { assert!(small.is_none(), "{preset} {index}"); continue; }
                let small = small.unwrap_or_else(|| panic!("{preset} {index} has no small print"));
                assert_eq!((&small["type"], &small["text"], &small["bold"]), (&json!("text"), &json!(note), &json!(false)), "{preset} {index}");
                assert!((16.0..=18.0).contains(&side(small, "font_size")), "{preset} {index}: {}", small["font_size"]);
                assert_eq!(all.iter().filter(|element| says(element, note)).count(), 1, "{preset} {index}");
                for other in all.iter().filter(|other| !["note", "footer", "page"].iter().any(|name| other["id"] == format!("{own}{name}"))) { assert!(side(other, "y") + side(other, "height") <= side(small, "y") + 0.5, "{preset} {index}: {} reaches into the note", other["id"]); }
            }
        }
    }
}

/// A conclusion and a note leave a chart beside its findings almost as high as the conclusion alone.
#[test]
fn a_note_leaves_a_chart_with_findings_its_height() {
    let items = |language: &str, count: usize| (0..count).map(|at| if language == "ja" { json!({"label": format!("項目{at}"), "detail": "当日に行う。"}) } else { json!({"label": format!("Point {at}"), "detail": "Same day."}) }).collect::<Vec<_>>();
    for preset in PRESETS { for (language, conclusion, note) in [("en", "One more desk cuts the wait.", "Note: preliminary figures."), ("ja", "窓口を一つ増やすと、待ち時間は短くなる。", "注：速報値です。")] {
        let section = |count: usize, body: Value| json!({"title": "Waits", "layout": "chart", "chart": chart("column", 6), "items": items(language, count), "body": body});
        let deck = compiled(&report_of(vec![section(3, json!([conclusion])), section(3, json!([conclusion, note])), section(4, json!([conclusion, note])), section(3, json!([note]))]), preset)["deck"].clone();
        let find = |slide: usize, name: &str| { let slide = &deck["slides"][slide]; slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == format!("{}-{name}", slide["id"].as_str().unwrap())).cloned() };
        let heights = [0, 1, 2, 3].map(|slide| side(&find(slide, "primary").unwrap(), "height"));
        assert!(heights[1..].iter().all(|height| *height >= heights[0] * 0.8), "{preset} {language}: {heights:?}");
        assert!([1, 2, 3].iter().all(|slide| find(*slide, "note").is_some()) && [1, 2].iter().all(|slide| find(*slide, "message").unwrap()["text"] == conclusion), "{preset} {language}");
    } }
}

/// Several strings with an asterisk are findings, and one is a note.
#[test]
fn a_list_with_asterisks_is_no_small_print() {
    let section = |body: Value| json!({"title": "Waits", "layout": "chart", "chart": chart("column", 4), "body": body});
    let deck = compiled(&report_of(vec![section(json!(["* Revenue rose.", "* Costs fell."])), section(json!(["Revenue rose.", "* Without the new desk."])), section(json!(["* Revenue rose.", "* Costs fell.", "Note: synthetic."]))]), "trust")["deck"].clone();
    let notes = |slide: usize| elements(&deck).find(|(_, element)| element["id"] == format!("s{}-note", slide + 1)).map(|(_, element)| element["text"].clone());
    assert_eq!([0, 1, 2].map(notes), [None, Some(json!("* Without the new desk.")), Some(json!("Note: synthetic."))]);
}

/// One line leads to a chart that has the width of the page. Longer words, and all words about a pie or about many bars below one another, stand beside it.
#[test]
fn one_line_leaves_a_chart_the_width_of_the_page() {
    let long = "The second office is the slowest one, because its forms changed in April and many people came twice before they had all the papers that the desk asks for.";
    for preset in PRESETS {
        for (kind, categories) in [("column", 4), ("line", 12), ("bar", 8), ("bar", 32), ("pie", 4), ("doughnut", 4)] {
            let section = |body: Value| json!({"title": "Waits", "layout": "chart", "body": body, "chart": chart(kind, categories)});
            let deck = compiled(&report_of([json!(["The second office is the slowest one."]), json!(["10時台がもっとも長い。"]), json!([long]), json!(["One.", "Two."]), json!([])].map(section).into()), preset)["deck"].clone();
            let find = |slide: usize, name: &str| elements(&deck).find(|(_, element)| element["id"] == format!("s{}-{name}", slide + 1)).map(|(_, element)| element.clone());
            for slide in 0..4 {
                let (above, beside) = (find(slide, "lead-message"), find(slide, "support"));
                if slide > 1 || ["pie", "doughnut"].contains(&kind) || categories == 32 { assert!(above.is_none() && (beside.is_some() || slide == 3), "{preset} {kind} {slide}"); continue; }
                let (above, primary) = (above.unwrap_or_else(|| panic!("{preset} {kind} {slide}: no line above the chart")), find(slide, "primary").unwrap());
                assert_eq!((side(&primary, "x"), side(&primary, "width")), (side(&find(4, "primary").unwrap(), "x"), side(&find(4, "primary").unwrap(), "width")), "{preset} {kind} {slide}");
                assert!(beside.is_none() && side(&above, "font_size") >= 24.0 && side(&above, "height") < side(&above, "font_size") * 2.5 && side(&above, "y") + side(&above, "height") <= side(&primary, "y"), "{preset} {kind} {slide}: {above}");
            }
        }
    }
}

/// A sentence that is alone on its page is larger than the title of other pages. What is too long for that is an ordinary page, but for one with a picture.
#[test]
fn a_statement_is_larger_than_a_title_or_an_ordinary_page() {
    let [english, japanese] = ["Treat retention as a testable priority.", "四月の第二週から、証明書の窓口で一か月試す案をお諮りします。"];
    let [long, more] = ["More people used the new desk this quarter, and replies became faster, because two teams share the queue now. At night there are still too few of us, so many cases wait until the next day.", "この四半期は新しい窓口の利用が増え、問い合わせへの返答が早くなりました。一方で、夜間の対応は担当者が足りず、翌日に持ち越す件数が目立ちます。来月は二つの部署で試します。"];
    let picture = json!({"base64": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "mime_type": "image/png", "alt": "", "arrangement": "band"});
    for preset in PRESETS {
        let section = |body: Value| json!({"title": "What it means", "layout": "statement", "body": body});
        let mut sections: Vec<Value> = [json!([english]), json!([japanese]), json!([english, "Measure the outcome before scaling the program."]), json!([english, "Note: synthetic."]), json!([long]), json!([more]), json!([long, long]), json!(["Growth: it rose.", "Costs: they stayed within the budget of the year.", "Focus: retention comes next, before everything else that we do."])].map(section).into();
        // The large letters of this design have no room for so much below a picture.
        if preset != "dynamic" { sections.push(json!({"title": "What it means", "layout": "statement", "body": [more], "image": picture})); }
        let title = side(&execute_request(json!({"op": "design_tokens", "deck": compiled(&report_of(vec![section(json!(["Yes"]))]), preset)["deck"]})).unwrap()["type_scale"], "title");
        let output = compiled(&report_of(sections), preset);
        for (index, slide) in output["deck"]["slides"].as_array().unwrap().iter().enumerate() {
            let find = |name: &str| slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == format!("s{}-{name}", index + 1));
            let size = |element: &Value| element["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64().unwrap_or_else(|| side(element, "font_size"));
            match index {
                0..=3 => {
                    assert!(size(find("statement").unwrap()) >= title, "{preset} {index}");
                    assert_eq!(find("statement-attribution").map(|note| (note["text"].clone(), side(note, "font_size") <= 18.0)), (index == 3).then(|| (json!("Note: synthetic."), true)), "{preset} {index}");
                }
                8 => assert!(find("statement").is_some() && slide["elements"].as_array().unwrap().iter().any(|element| element["type"] == "picture"), "{preset}: the picture stays"),
                7 => assert_eq!(slide["elements"].as_array().unwrap().iter().filter(|element| element["id"].as_str().unwrap().ends_with(".card")).count(), 3, "{preset}: strings with headings are cards"),
                _ => assert!(find("statement").is_none() && size(find("title").unwrap()) == title && find("body").is_some_and(|body| size(body) < title && body["bold"] == false), "{preset} {index}"),
            }
        }
    }
}

/// Whoever has written a report learns in one answer what has no room in it.
#[test]
fn a_refusal_names_every_place_without_room() {
    let long = "窓口の返答が早くなりました。".repeat(17);
    let mut sections = vec![json!({"title": "Yes", "layout": "statement", "body": ["Yes"]}); 6];
    sections[1] = json!({"title": "W".repeat(99), "layout": "columns", "body": [long, "Short", long, long]});
    sections[2] = json!({"title": "Items", "layout": "columns", "items": (0..6).map(|index| json!({"label": format!("Item {index}"), "detail": if index == 2 { "Short" } else { &long[..] }})).collect::<Vec<_>>()});
    sections[3] = table(12, 8, "a cell with many more words than there are lines for", "A note");
    sections[4] = json!({"title": "None", "layout": "metrics"});
    let refused = |report: &ReportInput, preset: &str| compile_report_with(report, &Setup { design_preset: Some(preset.into()), ..Default::default() }).unwrap_err().to_string();
    let error = refused(&report_of(sections), "trust");
    let reasons: Vec<&str> = error.split("\n- ").collect();
    let expected = [
        "Invalid input: the report cannot be set for 5 reasons", "report.sections[1].title is too long for the trust design: it has 99 characters", "report.sections[1] does not fit the trust design at its type sizes: no room for body[0], body[2], body[3] (",
        "report.sections[2] does not fit the trust design at its type sizes: no room for items[0], items[1], items[3], items[4], items[5] (", "report.sections[3] does not fit the trust design at its type sizes: no room for rows (focus/full); shorten its cells or split the table",
        "report.sections[4]: metrics layout requires metrics",
    ];
    assert!(reasons.len() == expected.len() && reasons.iter().zip(expected).all(|(reason, expected)| reason.starts_with(expected)), "{error}");
    // The foot of the slides has the title of the report, which is told once.
    let mut report = report_of(vec![json!({"title": "Yes", "layout": "columns", "body": ["Yes", "No"]}); 3]);
    report.title = "業務改善計画書確認".chars().cycle().take(120).collect();
    let error = refused(&report, "minimal");
    assert!(error.starts_with("Invalid input: report.title does not fit the foot of the slides in the minimal design") && error.matches("report.").count() == 1, "{error}");
}

fn refused(sections: Vec<Value>, preset: &str) -> String {
    compile_report_with(&report_of(sections), &Setup { design_preset: Some(preset.into()), ..Default::default() }).unwrap_err().to_string()
}

/// Whoever shortens what a refusal names has a slide: the note and not the table, all metrics at once, and no title that has room.
#[test]
fn a_refusal_names_what_has_no_room_and_nothing_else() {
    let long = "窓口の返答が早くなりました。".repeat(17);
    let with_notes = |cell: &str, notes: usize| { let mut section = table(8, 5, cell, ""); section["body"] = json!(vec![&long; notes]); section };
    let words = "a cell with many more words than there are lines for";
    let metrics = |count: usize| json!({"title": "Desks", "layout": "metrics", "metrics": (0..4).map(|at| if at < count { json!({"label": "あ".repeat(48), "value": "あ".repeat(20), "detail": "あ".repeat(120)}) } else { json!({"label": "Short", "value": "12"}) }).collect::<Vec<_>>(), "body": ["x".repeat(200)]});
    let title = "あ".repeat(60);
    for preset in PRESETS {
        let named = |section: Value| {
            let error = refused(vec![section], preset);
            assert!(!error.contains("\n- "), "{preset}: {error}");
            error.split_once("no room for ").unwrap_or_else(|| panic!("{preset}: {error}")).1.split_once(" (").unwrap().0.to_owned()
        };
        assert_eq!([named(with_notes("12", 4)), named(with_notes(&words.repeat(3), 1)), named(with_notes(&words.repeat(3), 4))], ["body", "rows", "body, rows"], "{preset}");
        assert_eq!(named(metrics(3)), "metrics[0], metrics[1], metrics[2]", "{preset}");
        assert_eq!(named(json!({"title": title, "layout": "statement", "body": vec![&long; 4]})), "body", "{preset}");
        compiled(&report_of(vec![with_notes("12", 1), metrics(0), json!({"title": title, "layout": "statement", "body": ["Yes"]})]), preset);
    }
}

/// The texts of a cover stand on each other, and a refusal names each one that has no room.
#[test]
fn a_cover_is_refused_with_all_its_texts() {
    let mut report = report_of(vec![json!({"title": "とても長い題名".repeat(14), "layout": "cover", "body": ["x".repeat(230)]})]);
    report.subtitle = "業務改善計画書確認".chars().cycle().take(200).collect();
    let error = compile_report_with(&report, &Setup { design_preset: Some("trust".into()), ..Default::default() }).unwrap_err().to_string();
    for part in ["cannot be set for 3 reasons", "report.sections[0].title does not fit", "report.subtitle does not fit", "report.period and report.sections[0].body do not fit"] { assert!(error.contains(part), "{error}"); }
}

/// Strings that are short enough one by one are too long together where the slide has them as one message.
#[test]
fn a_body_that_is_too_long_as_one_message_is_named() {
    for section in [json!({"title": "Desks", "layout": "metrics", "metrics": [{"label": "a", "value": "1"}, {"label": "b", "value": "2"}]}), json!({"title": "Today", "layout": "agenda", "items": [{"label": "a"}, {"label": "b"}]})] {
        let mut section = section;
        section["body"] = json!(["x".repeat(238), "x".repeat(238)]);
        assert_eq!(refused(vec![section], "trust"), "Resource limit exceeded: report.sections[0].body: its strings stand in one message on this slide, which has at most 400 characters; actual=477");
    }
}

#[test]
fn a_report_without_a_preset_has_the_default_one_and_preset_errors_are_actionable() {
    let report = sample_report();
    let usual = serde_json::to_value(compile_report(&report).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(compile_report_with(&report, &Setup::default()).unwrap()).unwrap(), usual);
    let mut compiled = execute_request(json!({"op":"compile","report":report})).unwrap();
    assert_eq!(compiled, execute_request(json!({"op":"compile","report":report,"options":{"design_preset":DEFAULT}})).unwrap());
    assert!(compiled.as_object_mut().unwrap().remove("report").is_some_and(|report| report["sections"][0]["id"] == "s1"));
    assert_eq!(compiled, usual);
    assert!(execute_request(json!({"op":"compile","report":report,"options":{"design_preset":"unknown"}})).unwrap_err().to_string().contains("design preset unknown not found"));
    assert!(execute_request(json!({"op":"compile","report":report,"options":{"preset":"trust"}})).is_err(), "unknown option fields are rejected");

    let mut single = japanese_report();
    single.sections[8].body.clear();
    let error = compile_report_with(&single, &Setup { design_preset: Some("trust".into()), ..Default::default() }).unwrap_err().to_string();
    assert!(error.contains("report.sections[8].body") && error.contains("single metric"), "{error}");

    let mut long = japanese_report();
    long.sections[6].body = vec!["\u{9577}\u{3044}\u{6587}\u{7ae0}\u{3002}".repeat(48); 4];
    let error = compile_report_with(&long, &Setup { design_preset: Some("luxury".into()), ..Default::default() }).unwrap_err().to_string();
    assert!(error.contains("report.sections[6] does not fit the luxury design") && error.contains("text/reading"), "{error}");
}

/// The names of a report say what an element shows, and those of a composed slide where it stands. The colors that another theme gives to the words do not depend on that.
#[test]
fn another_theme_colors_a_report_and_a_composed_slide_alike() {
    let entries = [("Rent", "It goes up by a tenth."), ("Power", "It stays as it is."), ("Water", "It falls a little.")];
    let numbers = [("Rent", "800"), ("Power", "270"), ("Water", "90")];
    let slots = |name: &str, block: &dyn Fn(usize) -> Value| (0..3).map(|at| (format!("{name}-{}", at + 1), block(at))).collect::<serde_json::Map<_, _>>();
    let card = |at: usize| json!({"kind": "cards", "items": [{"label": entries[at].0, "detail": entries[at].1}]});
    let number = |at: usize| json!({"kind": "metric", "label": numbers[at].0, "value": numbers[at].1});
    let items = json!(entries.map(|(label, detail)| json!({"label": label, "detail": detail})));
    let metrics = json!(numbers.map(|(label, value)| json!({"label": label, "value": value})));
    // What stands between the title and the foot, without the names.
    let content = |deck: &Value| deck["slides"][0]["elements"].as_array().unwrap().iter().filter(|element| element["format"]["placeholder"].is_null() && !element["id"].as_str().unwrap().ends_with("-page"))
        .map(|element| { let mut element = element.clone(); element.as_object_mut().unwrap().remove("id"); element }).collect::<Vec<_>>();
    for preset in PRESETS {
        for (section, pattern, slots) in [
            (json!({"title": "Costs", "layout": "columns", "items": items}), json!({"id": "columns/3"}), slots("column", &card)), (json!({"title": "Costs", "layout": "metrics", "metrics": metrics}), json!({"id": "columns/3"}), slots("column", &number)),
            (json!({"title": "Costs", "layout": "process", "items": items}), json!({"id": "sequence/steps-h", "count": 3}), slots("step", &card)),
        ] {
            let report = compiled(&serde_json::from_value(json!({"title":"Costs","subtitle":"","period":"2026","source":"Synthetic","sections":[section]})).unwrap(), preset)["deck"].clone();
            let document = execute_request(json!({"op":"create_presentation","id":"costs","title":"Costs","setup":{"design_preset":preset}})).unwrap();
            let composed = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{"op":"compose_slide","slide_id":document["deck"]["slides"][0]["id"],"id":"c","spec":{"title":"Costs","footer":"Costs","pattern":pattern,"slots":slots}}]})).unwrap()["document"]["deck"].clone();
            assert_eq!(content(&report), content(&composed), "{preset}: {section}");
            // On a pale accent the numbers and the names of the cards need the ink, and on a dark one they get the accent back.
            for accents in [["FFE000", "FFD54F"], ["1D3557", "7A1FA2"]] {
                let turned = |deck: &Value| {
                    let mut theme = deck["design"]["theme"].clone();
                    for (name, color) in ["accent1", "accent2"].iter().zip(accents) { theme["colors"][*name] = json!(color); }
                    execute_request(json!({"op":"apply_theme","deck":deck,"theme":theme})).unwrap()
                };
                assert_eq!(content(&turned(&report)), content(&turned(&composed)), "{preset} {accents:?}: {section}");
            }
        }
    }
}
