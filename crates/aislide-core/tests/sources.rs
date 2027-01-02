use aislide_core::{execute_request, model::Deck, package::Package, pptx::export_pptx};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

fn ingest(format: &str, name: &str, bytes: &[u8]) -> aislide_core::Result<Value> {
    execute_request(json!({"op":"ingest","input":{"format":format,"name":name,"base64":STANDARD.encode(bytes)}}))
}

fn mapping() -> Value {
    json!({"title":"Provided quarterly values","period":"Provided period","table_index":0,"category_column":0,"value_columns":[1],"row_start":0,"row_count":3,"chart_kind":"column"})
}

fn workbook() -> Vec<u8> {
    let deck: Deck = serde_json::from_value(json!({"version":1,"title":"Fixture","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Fixture","background":"FFFFFF","notes":"Synthetic","elements":[{"type":"chart","id":"chart","x":50,"y":50,"width":1000,"height":500,"kind":"column","categories":["Q1","Q2","Q3"],"series":[{"name":"Value","values":[-2,0,12],"color":"087F73"}]}]}]})).unwrap();
    let package = Package::open(export_pptx(&deck).unwrap()).unwrap();
    package.part("ppt/embeddings/chart1.xlsx").unwrap().to_vec()
}

#[test]
fn csv_values_hash_and_record_locators_are_preserved() {
    let bytes = b"Quarter,Value\r\nQ1,-2\r\nQ2,0\r\nQ3,12\r\n";
    let source = ingest("csv", "provided.csv", bytes).unwrap();
    assert_eq!(source, ingest("csv", "provided.csv", bytes).unwrap());
    assert_eq!(source["tables"][0]["rows"][0][1], "-2");
    assert_eq!(source["tables"][0]["locators"][0][1], "record:2/column:2");
    assert_eq!(source["sha256"].as_str().unwrap().len(), 64);
    assert_ne!(source["sha256"], ingest("csv", "provided.csv", b"Quarter,Value\nQ1,999\n").unwrap()["sha256"]);
}

#[test]
fn json_types_and_json_pointer_escaping_are_preserved() {
    let source = ingest("json", "provided.json", br#"[{"Net/revenue":12.5,"active":true},{"Net/revenue":null,"active":false}]"#).unwrap();
    assert_eq!(source["tables"][0]["rows"][0][0], 12.5);
    assert_eq!(source["tables"][0]["rows"][0][1], true);
    assert_eq!(source["tables"][0]["rows"][1][0], Value::Null);
    assert_eq!(source["tables"][0]["locators"][0][0], "/0/Net~1revenue");
}

#[test]
fn xlsx_cells_are_read_without_executing_formulas() {
    let source = ingest("xlsx", "provided.xlsx", &workbook()).unwrap();
    assert_eq!(source["tables"][0]["name"], "Sheet1");
    assert_eq!(source["tables"][0]["rows"][0][1], -2.0);
    assert_eq!(source["tables"][0]["locators"][0][1], "Sheet1!B2");
    let mut package = Package::open(workbook()).unwrap();
    let sheet = package.text("xl/worksheets/sheet1.xml").unwrap().replace("<v>-2</v>", "<f>WEBSERVICE(&quot;https://example.invalid&quot;)</f><v>-2</v>");
    package.replace_part("xl/worksheets/sheet1.xml", sheet.into_bytes()).unwrap();
    let formula = ingest("xlsx", "cached.xlsx", &package.save().unwrap()).unwrap();
    assert!(formula["warnings"].as_array().unwrap().iter().any(|warning| warning.as_str().unwrap().contains("cached")));
    assert_eq!(formula["tables"][0]["rows"][0][1], -2.0);
}

#[test]
fn dangerous_or_unbounded_spreadsheets_are_rejected_before_reading_ranges() {
    let mut package = Package::open(workbook()).unwrap();
    let sheet = package.text("xl/worksheets/sheet1.xml").unwrap().replace("r=\"B4\"", "r=\"XFD1048576\"");
    package.replace_part("xl/worksheets/sheet1.xml", sheet.into_bytes()).unwrap();
    assert!(ingest("xlsx", "sparse-bomb.xlsx", &package.save().unwrap()).is_err());
    assert!(ingest("csv", "duplicate.csv", b"Same,Same\n1,2\n").is_err());
    assert!(ingest("json", "nested.json", br#"[{"value":{"nested":1}}]"#).is_err());
    assert!(ingest("csv", "large.csv", format!("Label,Value\n{},1\n", "X".repeat(2001)).as_bytes()).is_err());
    assert!(ingest("csv", "oversized.csv", &vec![b'x'; 2 * 1024 * 1024 + 1]).is_err());
}

#[test]
fn mapped_data_report_binds_chart_values_to_exact_source_cells() {
    let source = ingest("csv", "provided.csv", b"Quarter,Value\nQ1,-2\nQ2,0\nQ3,12\n").unwrap();
    let result = execute_request(json!({"op":"data_report","source":source,"mapping":mapping()})).unwrap();
    assert_eq!(result["compiled"]["deck"]["slides"].as_array().unwrap().len(), 12);
    let bindings = result["bindings"].as_array().unwrap();
    assert!(bindings.iter().any(|binding| binding["locator"] == "record:4/column:2" && binding["value"] == 12.0 && binding["source_id"] == source["id"]));
    assert!(bindings.iter().any(|binding| binding["element_id"].as_str().unwrap().ends_with("-primary") && binding["field"] == "/rows/3/1" && binding["locator"] == "record:4/column:2" && binding["value"] == "12"));
    // Each of them names the slide by the ID of its section, and the value stands there.
    let slides = result["compiled"]["deck"]["slides"].as_array().unwrap();
    for binding in bindings {
        let at = slides.iter().position(|slide| slide["id"] == binding["slide_id"]).unwrap_or_else(|| panic!("{binding}"));
        assert_eq!(result["report"]["sections"][at]["id"], binding["slide_id"]);
        let element = slides[at]["elements"].as_array().unwrap().iter().find(|element| element["id"] == binding["element_id"]).unwrap();
        assert_eq!(element.pointer(binding["field"].as_str().unwrap()), Some(&binding["value"]), "{binding}");
    }
    let mut changed = source.clone();
    changed["tables"][0]["rows"][0][1] = json!("999");
    assert!(execute_request(json!({"op":"data_report","source":changed,"mapping":mapping()})).is_err());
}

#[test]
fn mapping_never_coerces_missing_or_formula_values_to_numbers() {
    for value in ["", "=1+1", "not-a-number", "NaN"] {
        let source = ingest("csv", "provided.csv", format!("Quarter,Value\nQ1,{value}\nQ2,0\nQ3,12\n").as_bytes()).unwrap();
        assert!(execute_request(json!({"op":"data_report","source":source,"mapping":mapping()})).is_err());
    }
}

#[test]
fn markdown_is_retained_as_plain_evidence_not_executed() {
    let source = ingest("markdown", "notes.md", b"# Notes\n<script>alert(1)</script>\n").unwrap();
    assert_eq!(source["text"], "# Notes\n<script>alert(1)</script>\n");
    assert!(source["tables"].as_array().unwrap().is_empty());
}

#[test]
fn attribution_is_retained_in_the_source_and_generated_notes_without_network_access() {
    let source = execute_request(json!({"op":"ingest","input":{"format":"csv","name":"attributed.csv","base64":STANDARD.encode(b"Quarter,Value\nQ1,1\nQ2,2\nQ3,3\n"),"attribution":{"citation":"Fixture source","url":"https://example.invalid/data","license":"test-only","transformation":"No transform"}}})).unwrap();
    let report = execute_request(json!({"op":"data_report","source":source,"mapping":mapping()})).unwrap();
    assert_eq!(source["attribution"]["citation"], "Fixture source");
    assert!(report["compiled"]["deck"]["slides"][0]["notes"].as_str().unwrap().contains("https://example.invalid/data"));
}

/// A table with this many rows and columns of numbers, in a file with a long name. The names have `length` characters.
fn large(language: &str, rows: usize, numbers: usize, length: usize) -> (Value, Value) {
    let words = if language == "ja" { "窓口で受け付けた問い合わせの件数と返答までの時間" } else { "Cases that a desk has taken and the days until a reply " };
    let name = |at: usize| format!("{at} {}", words.chars().cycle().skip(at).take(length).collect::<String>());
    let header = std::iter::once(words.chars().take(4).collect()).chain((0..numbers).map(name)).collect::<Vec<_>>().join(",");
    let lines = (0..rows).map(|row| std::iter::once(name(row)).chain((0..numbers).map(|column| (row * 137 + column * 911).to_string())).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\n");
    let file = format!("{}.csv", words.chars().cycle().take(190).collect::<String>());
    let mapping = json!({"title":"Cases","period":"2026","table_index":0,"category_column":0,"value_columns":(1..=numbers).collect::<Vec<_>>(),"row_start":0,"row_count":rows,"chart_kind":"column"});
    (ingest("csv", &file, format!("{header}\n{lines}\n").as_bytes()).unwrap(), mapping)
}

#[test]
fn a_data_report_has_as_many_rows_on_a_page_as_its_design_has_room_for() {
    for (language, length) in [("ja", 16), ("en", 34)] {
        let (source, mapping) = large(language, 32, 6, length);
        for options in [json!({}), json!({"design_preset":"luxury"})] {
            let made = execute_request(json!({"op":"data_report","source":source,"mapping":mapping,"options":options})).unwrap_or_else(|error| panic!("{language} {options}: {error}"));
            let slides = made["compiled"]["deck"]["slides"].as_array().unwrap();
            let find = |slide: &Value, id: &Value| slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == *id).cloned().unwrap();
            let tables: Vec<&Value> = slides.iter().filter(|slide| slide["title"].as_str().unwrap().starts_with("Source rows / ")).collect();
            let counts: Vec<usize> = tables.iter().map(|slide| slide["elements"].as_array().unwrap().iter().find_map(|element| element["rows"].as_array()).unwrap().len() - 1).collect();
            assert!(counts.iter().sum::<usize>() == 32 && counts.iter().max().unwrap() - counts.iter().min().unwrap() <= 1 && counts.len() > 3, "{language} {options}: {counts:?}");
            assert!(tables.iter().all(|slide| slide["notes"].as_str().unwrap().starts_with("Values retain source order")));
            // The slides have the name of the file with its middle left out, and the notes have all of it.
            let name = source["name"].as_str().unwrap();
            assert!(slides[0]["notes"].as_str().unwrap().contains(name) && !slides[0]["elements"].to_string().contains(name) && slides[0]["elements"].to_string().contains(".csv"));
            // The counts and the charts have their caveat in small print, and the charts and the tables the file at their foot.
            assert!(slides[2..6].iter().all(|slide| find(slide, &json!(format!("{}-note", slide["id"].as_str().unwrap())))["text"].as_str().unwrap().starts_with("Note: ")));
            assert!(slides[3..6].iter().chain(tables.iter().copied()).all(|slide| slide["elements"].to_string().contains(".csv")));
            // Three charts and the tables show every cell, each where its link says.
            let bindings = made["bindings"].as_array().unwrap();
            assert_eq!(bindings.len(), 32 * 7 * 4);
            for binding in bindings {
                let slide = slides.iter().find(|slide| slide["id"] == binding["slide_id"]).unwrap();
                assert_eq!(find(slide, &binding["element_id"]).pointer(binding["field"].as_str().unwrap()), Some(&binding["value"]), "{binding}");
            }
        }
    }
}

#[test]
fn the_foot_of_a_data_report_has_the_name_of_the_file_as_far_as_every_design_has_room() {
    for (name, foot) in [
        ("customer-satisfaction-survey-2026-spring.csv".to_owned(), "customer-satisfaction-survey-2026-spring.csv / CSV".to_owned()),
        (format!("{}.csv", "W".repeat(90)), format!("{}\u{2026}{}.csv / CSV", "W".repeat(44), "W".repeat(11))),
        (format!("{}.csv", "\u{9867}".repeat(90)), format!("{}\u{2026}{}.csv / CSV", "\u{9867}".repeat(44), "\u{9867}".repeat(11))),
    ] {
        let source = ingest("csv", &name, b"Quarter,Revenue,Cost\nQ1,120,90\nQ2,132,94\n").unwrap();
        for preset in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
            let mapping = json!({"title":"Figures","period":"2026","table_index":0,"category_column":0,"value_columns":[1,2],"row_start":0,"row_count":2,"chart_kind":"column"});
            let output = execute_request(json!({"op":"data_report","source":source,"mapping":mapping,"options":{"design_preset":preset}})).unwrap_or_else(|error| panic!("{preset} {name}: {error}"));
            let slide = &output["compiled"]["deck"]["slides"][3];
            let footer = slide["elements"].as_array().unwrap().iter().find(|element| element["id"].as_str().unwrap().ends_with("-footer")).unwrap();
            assert!(footer["text"].as_str().unwrap().ends_with(&foot), "{preset} {footer}");
        }
    }
}

#[test]
fn a_data_report_that_is_refused_names_rows_and_columns_of_the_file() {
    let refused = |source: &Value, mapping: &Value| execute_request(json!({"op":"data_report","source":source,"mapping":mapping,"options":{"design_preset":"trust"}})).unwrap_err().to_string();
    // Numbers that are written with this many digits.
    let source = ingest("csv", "wide.csv", format!("Desk,Cases of the desks in a whole year,Days\nTokyo,1,2\nOsaka,{0}3,x\nKyoto,{0}3,x\n", "0".repeat(250)).as_bytes()).unwrap();
    let mut chosen = json!({"title":"Cases","period":"2026","table_index":0,"category_column":0,"value_columns":[1],"row_start":0,"row_count":2,"chart_kind":"column"});
    for options in [json!({}), json!({"design_preset":"luxury"})] {
        let error = execute_request(json!({"op":"data_report","source":source,"mapping":chosen,"options":options})).unwrap_err().to_string();
        assert_eq!(error, "Resource limit exceeded: record:3/column:2 (row 2 of column \"Cases of the desks in a whole year\"): text exceeds 200 characters");
    }
    chosen["value_columns"] = json!([2]);
    assert!(refused(&source, &chosen).contains("record:3/column:3 (row 2 of column \"Days\"): selected numeric cell"), "{}", refused(&source, &chosen));
    (chosen["row_count"], chosen["title"]) = (json!(1), json!("W".repeat(120)));
    assert!(refused(&source, &chosen).contains("mapping.title: text exceeds 100 characters"), "{}", refused(&source, &chosen));
}
