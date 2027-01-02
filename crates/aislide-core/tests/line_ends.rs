//! Where the lines of titles and of short texts on cards end: where a reader pauses, after composing and again after an edit, unless somebody has
//! ended them elsewhere.
use aislide_core::{execute_request, package::Package};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

/// A title in the two lines that a reader would choose. In every design it is too long for one.
const JAPANESE: [&str; 2] = ["問い合わせ対応を一つの窓口にまとめると、", "回答までの時間が半分になる"];

fn request(value: Value) -> Value { let name = value["op"].clone(); execute_request(value).unwrap_or_else(|error| panic!("{name}: {error}")) }

fn applied(document: &Value, operations: Value) -> Value {
    request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}))["document"].clone()
}

/// A deck of slides that are composed from these.
fn deck(preset: &str, specs: &[(&str, Value)]) -> Value {
    let new = request(json!({"op":"create_presentation","id":"lines","title":"Lines","setup":{"design_preset":preset}}));
    let mut slides: Vec<Value> = specs.iter().map(|(name, _)| json!({"op":"insert","id":name,"title":name})).collect();
    slides.push(json!({"op":"remove","slide_id":"slide-1"}));
    let empty = request(json!({"op":"edit_slides","document":new,"expected_revision":new["revision"],"operations":slides}))["document"].clone();
    applied(&empty, specs.iter().map(|(slide, spec)| json!({"op":"compose_slide","slide_id":slide,"id":"c","spec":spec})).collect())
}

fn restyled(document: &Value, preset: &str) -> Value {
    let deck = request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":preset,"origin":document["origin"],"parts":document["parts"].as_array().cloned().unwrap_or_default()}));
    request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))["document"].clone()
}

fn file(document: &Value) -> String { request(json!({"op":"export_presentation","document":document}))["base64"].as_str().unwrap().to_owned() }

fn opened(base64: &str) -> Value { request(json!({"op":"open_presentation","id":"opened","base64":base64}))["document"].clone() }

/// The document as it was made, and as it is opened from its file.
fn both(document: &Value) -> [Value; 2] { [document.clone(), opened(&file(document))] }

fn typed(document: &Value, slide: &str, id: &str, text: &str) -> Value {
    request(json!({"op":"replace_text_content","document":document,"expected_revision":document["revision"],"slide_id":slide,"id":id,"text":text}))["document"].clone()
}

fn found_and_replaced(document: &Value, query: &str, replacement: &str) -> Value {
    request(json!({"op":"replace_text","document":document,"expected_revision":document["revision"],"options":{"search":{"query":query},"replacement":replacement,"replace_all":true}}))["document"].clone()
}

fn styled(document: &Value, slide: &str, id: &str, style: Value) -> Value { applied(document, json!([{"op":"set_text_style","slide_id":slide,"ids":[id],"style":style}])) }

fn written(document: &Value, slide: &str, id: &str, paragraphs: Value) -> Value { applied(document, json!([{"op":"set_rich_text","slide_id":slide,"id":id,"paragraphs":paragraphs}])) }

fn slide<'a>(document: &'a Value, id: &str) -> &'a Value { document["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == id || slide["title"] == id).unwrap() }

fn element<'a>(document: &'a Value, page: &str, id: &str) -> &'a Value {
    let elements = document["deck"]["slides"].as_array().unwrap().iter().filter(|slide| slide["id"] == page).flat_map(|slide| slide["elements"].as_array().unwrap());
    elements.clone().find(|element| element["id"] == id).unwrap_or_else(|| panic!("no {id} on {page}: {:?}", elements.map(|element| &element["id"]).collect::<Vec<_>>()))
}

/// The lines of a text: "/" stands for a line break inside a paragraph and "|" for the end of one.
fn lines(document: &Value, page: &str, id: &str) -> String {
    let element = element(document, page, id);
    let Some(paragraphs) = element["format"]["paragraphs"].as_array().filter(|paragraphs| !paragraphs.is_empty()) else { return element["text"].as_str().unwrap().replace('\n', "|"); };
    let line = |paragraph: &Value| paragraph["runs"].as_array().unwrap().iter().map(|run| run["text"].as_str().unwrap()).collect::<String>();
    paragraphs.iter().enumerate().map(|(index, paragraph)| format!("{}{}", if index == 0 { "" } else if paragraph["continued"] == true { "/" } else { "|" }, line(paragraph))).collect()
}

fn card(label: &str, detail: &str) -> Value { json!({"kind":"cards","items":[{"label":label,"detail":detail}]}) }

fn columns(title: &str) -> Value {
    json!({"title":title,"pattern":{"id":"columns/3"},"slots":{"column-1":card("置き場所", "四つに分かれている"),"column-2":card("名前", "揃っていない"),"column-3":card("権限", "部門ごとに違う")}})
}

#[test]
fn a_title_ends_its_first_line_where_a_reader_pauses_and_its_slide_has_it_whole() {
    // The titles of the design "dynamic" are so large that there is room for one line only.
    for preset in ["public", "minimal", "stylish", "pop", "trust", "luxury"] {
        for (title, set) in [(JAPANESE.concat(), JAPANESE.join("/")), ("One help desk for the whole company, and answers in half the time".into(), "One help desk for the whole company, /and answers in half the time".into())] {
            for document in both(&deck(preset, &[("page", columns(&title))])) {
                assert_eq!(lines(&document, "page", "c-title"), set, "{preset}");
                assert_eq!(document["deck"]["slides"][0]["title"], title, "{preset}");
            }
        }
    }
}

#[test]
fn an_edit_ends_the_lines_of_a_title_anew() {
    for document in both(&deck("trust", &[("page", columns(&JAPANESE.concat()))])) {
        let title = |document: &Value| lines(document, "page", "c-title");
        let text = element(&document, "page", "c-title")["text"].as_str().unwrap();
        // Other words, typed, or found and replaced across the end of the line.
        assert_eq!(title(&typed(&document, "page", "c-title", &text.replace("一つの窓口", "新しい相談窓口"))), "問い合わせ対応を新しい相談窓口にまとめると、/回答までの時間が半分になる");
        assert_eq!(title(&found_and_replaced(&document, "と、回答", "ので、返事")), "問い合わせ対応を一つの窓口にまとめるので、/返事までの時間が半分になる");
        // A title that fits on one line now, and one that does not any more.
        let short = typed(&document, "page", "c-title", "一つの窓口");
        assert_eq!(title(&short), "一つの窓口");
        assert_eq!(title(&typed(&short, "page", "c-title", &JAPANESE.concat())), JAPANESE.join("/"));
        // The same for its size.
        let small = styled(&document, "page", "c-title", json!({"font_size":24}));
        assert_eq!(title(&small), JAPANESE.concat());
        assert_eq!(title(&styled(&small, "page", "c-title", json!({"font_size":42}))), JAPANESE.join("/"));
        // A word in another color is written with the whole title.
        let colored = written(&document, "page", "c-title", json!([{"runs":[{"text":"問い合わせ対応を"},{"text":"一つの窓口","style":{"color":"C00000"}},{"text":"にまとめると、回答までの時間が半分になる"}]}]));
        let colored = styled(&colored, "page", "c-title", json!({"font_size":40}));
        assert_eq!(title(&colored), JAPANESE.join("/"));
        let runs = element(&colored, "page", "c-title")["format"]["paragraphs"].as_array().unwrap().iter().flat_map(|paragraph| paragraph["runs"].as_array().unwrap());
        assert_eq!(runs.filter(|run| run["style"]["color"] == "C00000").map(|run| run["text"].as_str().unwrap()).collect::<Vec<_>>(), ["一つの窓口"]);
        // An undo brings back what was there.
        let edit = request(json!({"op":"replace_text_content","document":document,"expected_revision":document["revision"],"slide_id":"page","id":"c-title","text":"一つの窓口"}));
        let undone = request(json!({"op":"undo_transaction","document":edit["document"],"expected_revision":edit["document"]["revision"],"receipt":edit["receipt"]}));
        assert_eq!(undone["document"]["deck"], document["deck"]);
    }
}

#[test]
fn line_breaks_that_somebody_typed_or_took_out_stay() {
    for document in both(&deck("trust", &[("page", columns(&JAPANESE.concat()))])) {
        let moved = written(&document, "page", "c-title", json!([{"runs":[{"text":"問い合わせ対応を一つの窓口に"}]},{"runs":[{"text":"まとめると、回答までの時間が半分になる"}],"continued":true}]));
        let apart = written(&document, "page", "c-title", json!([{"runs":[{"text":"問い合わせ対応を一つの窓口に"}]},{"runs":[{"text":"まとめると、回答までの時間が半分になる"}]}]));
        let taken = written(&document, "page", "c-title", json!([{"runs":[{"text":JAPANESE.concat()}]}]));
        for (edited, set) in [(moved, "問い合わせ対応を一つの窓口に/まとめると、回答までの時間が半分になる"), (apart, "問い合わせ対応を一つの窓口に|まとめると、回答までの時間が半分になる"), (taken, &JAPANESE.concat())] {
            assert_eq!(lines(&edited, "page", "c-title"), set);
            assert_eq!(lines(&styled(&edited, "page", "c-title", json!({"font_size":40})), "page", "c-title"), set);
        }
    }
}

/// The two lines of a title have no line spacing of their own. They have none in the opened file either, and other words keep the distance.
#[test]
fn the_lines_of_a_title_keep_their_distance_in_its_file_and_with_other_words() {
    let height = |document: &Value| request(json!({"op":"measure_layout","deck":document["deck"]}))["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == "c-title").unwrap()["measured_height"].as_f64().unwrap();
    let single = |document: &Value| {
        let package = Package::open(STANDARD.decode(file(document)).unwrap()).unwrap();
        package.parts().keys().filter(|name| name.starts_with("ppt/slides/slide")).map(|name| package.text(name).unwrap().matches("<a:lnSpc><a:spcPct val=\"100000\"/>").count()).sum::<usize>()
    };
    let made = deck("trust", &[("page", columns(&JAPANESE.concat()))]);
    let own = height(&made);
    for document in both(&made) {
        assert!((height(&document) - own).abs() < 0.01, "{} and {own}", height(&document));
        assert!(element(&document, "page", "c-title")["format"]["paragraphs"].as_array().unwrap().iter().all(|line| line["line_spacing"].is_null()));
        for continued in [true, false] {
            let edited = written(&document, "page", "c-title", json!([{"runs":[{"text":"問い合わせ対応を一つの窓口に"}]},{"runs":[{"text":"まとめると、回答までの時間が半分になる"}],"continued":continued}]));
            for edited in both(&edited) { assert!((height(&edited) - own).abs() < 0.01, "{continued}: {} and {own}", height(&edited)); }
            assert_eq!(single(&edited), single(&document), "{continued}");
        }
    }
}

/// A sentence on three lines at the size of a statement in the design "trust".
fn statement() -> Value {
    json!({"title":"目指す状態","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":"利用者が答えに早くたどり着けるようにし、担当者が考える時間を取り戻す"}}})
}

#[test]
fn an_edit_of_some_words_leaves_the_other_line_ends_to_composing() {
    for document in both(&deck("trust", &[("page", statement())])) {
        let page = document["deck"]["slides"][0]["id"].as_str().unwrap();
        let [first, second, third] = ["利用者が答えに", "早くたどり着けるようにし、", "担当者が考える時間を取り戻す"];
        assert_eq!(lines(&document, page, "c-statement"), [first, second, third].join("/"));
        let set = |parts: &[&str]| {
            let paragraphs: Vec<Value> = parts.iter().enumerate().map(|(index, part)| json!({"runs":[{"text":part}],"continued":index > 0})).collect();
            lines(&written(&document, page, "c-statement", json!(paragraphs)), page, "c-statement")
        };
        // The second line end stood in the words that were replaced.
        assert_eq!(lines(&found_and_replaced(&document, "し、担当者が考える", "して、担当者が話す"), page, "c-statement"), "利用者が答えに/早くたどり着けるようにして、/担当者が話す時間を取り戻す");
        // A shorter sentence needs two lines only.
        assert_eq!(lines(&found_and_replaced(&document, "し、担当者が考える時間を取り戻す", "する"), page, "c-statement"), "利用者が答えに/早くたどり着けるようにする");
        // Somebody took out a line end that has nothing to do with the words that changed, or typed one.
        for parts in [&[first, "早くたどり着けるようにし、担当者が考える時間を取り戻す"][..], &["利用者が答えに早くたどり着けるようにし、", "担当者が悩む時間を取り戻す"], &[first, second, "担当者が", "悩む時間を取り戻す"]] {
            assert_eq!(set(parts), parts.join("/"));
        }
    }
}

/// A title with a bullet, or with words in several sizes, has lines that nobody sets anew.
#[test]
fn the_lines_of_a_title_in_another_look_stay_as_long_as_they_hold_their_words() {
    for document in both(&deck("trust", &[("page", columns(&JAPANESE.concat()))])) {
        let first = |look: Value| json!([{"runs":[{"text":"問い合わせ対応を"},{"text":"一つの窓口","style":look},{"text":"にまとめると、"}]},{"runs":[{"text":JAPANESE[1]}],"continued":true}]);
        let title = |document: &Value| lines(document, "page", "c-title");
        let bullet = written(&document, "page", "c-title", json!([{"runs":[{"text":JAPANESE[0]}],"bullet":"bullet"},{"runs":[{"text":JAPANESE[1]}],"continued":true}]));
        assert_eq!((title(&bullet), &element(&bullet, "page", "c-title")["format"]["paragraphs"][0]["bullet"]), (JAPANESE.join("/"), &json!("bullet")));
        assert_eq!(title(&written(&document, "page", "c-title", first(json!({"font_size":44})))), JAPANESE.join("/"));
        assert_eq!(title(&written(&document, "page", "c-title", first(json!({"font_size":120})))), JAPANESE.concat());
        // Words in two weights are followed like those in one.
        let light = written(&document, "page", "c-title", first(json!({"bold":false})));
        assert_eq!(title(&light), JAPANESE.join("/"));
        assert_eq!(title(&found_and_replaced(&light, "と、回答", "ので、返事")), "問い合わせ対応を一つの窓口にまとめるので、/返事までの時間が半分になる");
    }
}

#[test]
fn another_design_and_another_page_end_the_lines_of_a_title_themselves() {
    // The first of these lines is too long for the larger titles of the other design.
    let [wide, narrow] = ["問い合わせ対応を新しい共通の相談窓口にまとめると、/回答までの時間が半分になる", "問い合わせ対応を新しい共通の相談窓口に/まとめると、回答までの時間が半分になる"];
    let whole = wide.replace('/', "");
    for document in both(&deck("trust", &[("page", columns(&whole))])) {
        let state = |document: &Value| (lines(document, "page", "c-title"), document["deck"]["slides"][0]["title"].as_str().unwrap().to_owned());
        assert_eq!(state(&document), (wide.into(), whole.clone()));
        let other = restyled(&document, "stylish");
        assert_eq!(state(&other), (narrow.into(), whole.clone()));
        assert_eq!(state(&restyled(&other, "trust")), state(&document));
        let page = request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":960,"height":720,"mode":"scale"}))["document"].clone();
        assert_eq!(state(&page), (wide.into(), whole.clone()));
    }
}

#[test]
fn a_title_without_room_for_its_lines_gets_them_as_soon_as_it_has_the_room() {
    for document in both(&deck("trust", &[("page", columns(&JAPANESE.concat()))])) {
        let own = element(&document, "page", "c-title");
        let wide = |document: &Value, width: f64| applied(document, json!([{"op":"set_frame","slide_id":"page","id":"c-title","frame":{"x":own["x"],"y":own["y"],"width":width,"height":own["height"]}}]));
        // Two lines have room in this frame. The narrow one would need three.
        let narrow = wide(&document, 700.0);
        assert_eq!(lines(&narrow, "page", "c-title"), JAPANESE.concat());
        assert_eq!(lines(&wide(&narrow, own["width"].as_f64().unwrap()), "page", "c-title"), JAPANESE.join("/"));
    }
}

/// The names of steps, each alone in the middle of its tile.
fn steps() -> Value {
    json!({"title":"進め方","pattern":{"id":"sequence/steps-h","count":5},"slots":{
        "step-1":card("申請を受け付ける", ""),"step-2":card("内容を確かめる", ""),"step-3":card("担当者を決める", ""),"step-4":card("上司が承認する", ""),"step-5":card("結果を知らせる", "")}})
}

#[test]
fn an_edit_ends_the_lines_of_a_name_on_a_card_anew() {
    for document in both(&deck("trust", &[("page", steps())])) {
        let name = |document: &Value| lines(document, "page", "c-step-1");
        assert_eq!(name(&document), "申請を/受け付ける");
        assert_eq!(name(&found_and_replaced(&document, "申請を受け", "依頼を受け")), "依頼を/受け付ける");
        assert_eq!(name(&styled(&document, "page", "c-step-1", json!({"font_size":16}))), "申請を受け付ける");
        // A sentence that somebody writes there is wrapped by the text engine.
        let long = "相談窓口の担当者を決めて、全員に知らせてから受け付けを始める";
        assert_eq!(name(&typed(&document, "page", "c-step-1", long)), long);
        assert_eq!(name(&written(&document, "page", "c-step-1", json!([{"runs":[{"text":"申請を受け"}]},{"runs":[{"text":"付ける"}],"continued":true}]))), "申請を受け/付ける");
    }
}

#[test]
fn an_edit_ends_the_lines_of_the_large_sentences_anew() {
    let cover = json!({"title":"問い合わせ対応を一つの窓口にまとめ、回答までの時間を半分に減らす刷新計画のご説明","pattern":{"id":"structure/cover"},"slots":{"subtitle":{"kind":"text","paragraphs":[{"runs":[{"text":"情報部門"}]}]}}});
    for document in both(&deck("trust", &[("cover", cover), ("statement", statement())])) {
        assert_eq!(lines(&document, "cover", "c-title"), "問い合わせ対応を一つの窓口に/まとめ、回答までの時間を/半分に減らす刷新計画のご説明");
        assert_eq!(lines(&found_and_replaced(&document, "刷新計画のご説明", "計画"), "cover", "c-title"), "問い合わせ対応を一つの/窓口にまとめ、回答までの/時間を半分に減らす計画");
        assert_eq!(lines(&document, "statement", "c-statement"), "利用者が答えに/早くたどり着けるようにし、/担当者が考える時間を取り戻す");
        let other = restyled(&document, "luxury");
        assert_eq!(lines(&restyled(&other, "trust"), "cover", "c-title"), lines(&document, "cover", "c-title"));
        assert_eq!(lines(&restyled(&other, "trust"), "statement", "c-statement"), lines(&document, "statement", "c-statement"));
    }
}

#[test]
fn the_headline_of_a_guided_slide_ends_its_lines_so_and_stays_the_title_of_its_slide() {
    let headline = "問い合わせ対応を一つの窓口にまとめると、回答までの時間が半分になり、担当者の負担も減る";
    let input = json!({"version":1,"title":"Lines","language":"ja","profile_id":"technical-explainer","audience":"検証担当","purpose":"行末","governing_message":"合成データで確かめる",
        "authoring":{"context":"reading","headline_style":"keyword","ledger_notes":"none"},"evidence":[{"id":"E1","kind":"source","reference":"synthetic","statement":"合成データ"}],
        "slides":[{"id":"s1","section":"構成","headline":headline,"question":"何が変わるか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"項目","transition":"終わり",
            "support":[{"clause":headline,"body_paths":["/data/rows/0/label"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"list/icon-rows","title":"項目","data":{"kind":"icon_rows","rows":[{"label":"見本 A","detail":"説明 A"},{"label":"見本 B","detail":"説明 B"}]}}}]});
    let document = request(json!({"op":"create_guided_presentation","id":"guided","input":input}))["document"].clone();
    let state = |document: &Value| {
        let findings = request(json!({"op":"preflight_presentation","document":document}))["findings"].clone();
        assert!(findings.as_array().unwrap().iter().all(|finding| finding["code"] != "SLIDE_TITLE_MISMATCH"), "{findings}");
        (lines(document, "s1", "headline"), slide(document, "s1")["title"].as_str().unwrap().to_owned())
    };
    let set = |first: &str| (format!("{first}/回答までの時間が半分になり、担当者の負担も減る"), format!("{first}回答までの時間が半分になり、担当者の負担も減る"));
    let after = set("問い合わせ対応を新しい共通の窓口にまとめると、");
    for document in both(&document) {
        assert_eq!(state(&document), set("問い合わせ対応を一つの窓口にまとめると、"));
        assert_eq!(state(&found_and_replaced(&document, "一つの", "新しい共通の")), after);
    }
    let revision = json!({"document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"slide_id":"s1","edits":[{"op":"replace_text","id":"headline","text":headline.replace("一つの", "新しい共通の")}]});
    let with = |op: &str, more: Value| { let mut value = revision.clone(); value["op"] = json!(op); for (key, more) in more.as_object().unwrap() { value[key] = more.clone(); } request(value) };
    let preview = with("preview_slide_revision", json!({}));
    assert_eq!(state(&with("apply_slide_revision", json!({"candidate_hash":preview["candidate_hash"]}))["document"]), after);
}

fn table() -> Value {
    let rows = json!([["観点","市販サービス","自社開発"],["運用の負担","更新は提供元が行い、社内の作業は少ない","改修と保守を続ける専任の担当者を置く"],["機能の拡張","追加の契約で増やせる","必要に応じて自由に作れる"],["年間の費用","2,600万円","1,500万円"]]);
    json!({"title":"買うか作るか","pattern":{"id":"compare/table-full"},"slots":{"table":{"kind":"table","rows":rows},"decision":{"kind":"callout","text":"来月の会議で決める。"}}})
}

fn padding(document: &Value, [row, column]: [usize; 2]) -> Value {
    let cells = element(document, "page", "c-table")["format"]["cells"].as_array().unwrap();
    cells.iter().find(|cell| cell["row"] == row && cell["column"] == column).unwrap()["style"]["padding"].clone()
}

/// The words of a cell as far as its first line holds them. Each character of these texts is as wide as the text is tall.
fn first(document: &Value, [row, column]: [usize; 2]) -> String {
    let (table, padding) = (element(document, "page", "c-table"), padding(document, [row, column]));
    let [left, right] = ["left", "right"].map(|side| padding[side].as_f64().unwrap());
    let across = table["format"]["column_widths"]["values"][column].as_f64().unwrap() - left - right;
    table["rows"][row][column].as_str().unwrap().chars().take((across / table["font_size"].as_f64().unwrap() + 0.01) as usize).collect()
}

fn in_table(document: &Value, operations: Value) -> Value {
    request(json!({"op":"edit_table","document":document,"expected_revision":document["revision"],"slide_id":"page","id":"c-table","operations":operations}))["document"].clone()
}

#[test]
fn the_space_beside_the_words_of_a_table_follows_an_edit() {
    let said = |row: usize, column: usize, text: &str| json!([{"op":"set_cell_text","row":row,"column":column,"text":text}]);
    for document in both(&deck("trust", &[("page", table())])) {
        assert_eq!([1, 2].map(|column| first(&document, [1, column])), ["更新は提供元が行い、社内の", "改修と保守を続ける専任の"]);
        assert_eq!((element(&document, "page", "c-table")["rows"][1][1].as_str(), padding(&document, [2, 1])["right"].as_f64()), (Some("更新は提供元が行い、社内の作業は少ない"), Some(12.0)));
        let words = in_table(&document, said(1, 1, "更新と監視は提供元が受け持ち、社内には残らない"));
        assert_eq!([1, 2].map(|column| first(&words, [1, column])), ["更新と監視は提供元が受け持ち、", "改修と保守を続ける専任の"]);
        // A short text needs no margin, and with a longer one it comes back.
        let short = in_table(&document, said(1, 1, "少ない"));
        assert_eq!(padding(&short, [1, 1])["right"].as_f64(), Some(12.0));
        assert_eq!(first(&in_table(&short, said(1, 1, "更新は提供元が行い、社内の作業は少ない")), [1, 1]), "更新は提供元が行い、社内の");
        // A row more, and a table that is narrower or that somebody drags at its corner.
        let row = in_table(&document, json!([{"op":"insert_row","index":1,"values":["開始までの期間","二か月","十か月"]},{"op":"set_cell_text","row":2,"column":2,"text":"改修と保守を続ける担当者を社内に置く"}]));
        // The longer name in the first column gets the width that it needs, which leaves the next column less.
        assert_eq!([1, 2].map(|column| first(&row, [2, column])), ["更新は提供元が行い、", "改修と保守を続ける担当者を"]);
        let own = element(&document, "page", "c-table");
        let [x, y, width, height] = ["x", "y", "width", "height"].map(|field| own[field].as_f64().unwrap());
        let narrow = applied(&document, json!([{"op":"set_frame","slide_id":"page","id":"c-table","frame":{"x":x,"y":y,"width":width * 0.85,"height":height}}]));
        assert_eq!([1, 2].map(|column| first(&narrow, [1, column])), ["更新は提供元が行い、", "改修と保守を続ける専任の"]);
        let dragged = |across: f64, down: f64| {
            let operation = json!({"op":"resize","ids":["c-table"],"x":x,"y":y,"width":width * across,"height":height * down});
            request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"page","operation":operation}))["transaction"]["document"].clone()
        };
        let beside = |document: &Value| ["left", "right"].map(|side| (padding(document, [1, 1])[side].as_f64().unwrap() * 10.0).round() / 10.0);
        let small = dragged(0.8, 0.9);
        assert_eq!([1, 2].map(|column| first(&small, [1, column])), ["更新は提供元が行い、社内の", "改修と保守を続ける専任の"]);
        assert_eq!((beside(&small)[0], beside(&in_table(&small, said(1, 1, "少ない")))), (9.6, [9.6, 9.6]), "the space at both sides has become smaller with the table");
        assert_eq!(beside(&dragged(1.0, 0.6)), [12.0, 12.0], "the smaller text has room on one line");
    }
}

/// Words that fill the lines of their cell need the space that shorter ones left beside them. A further line and a higher row would come only from that space.
#[test]
fn a_table_keeps_its_rows_for_words_that_fill_the_lines_of_a_cell() {
    let mut spec = table();
    spec["slots"]["table"]["rows"].as_array_mut().unwrap().insert(3, json!(["社内の教育","提供元の教材を使い、講師は要らない","手引きと教材を作り、講師も育てる"]));
    for design in ["public", "trust", "luxury"] {
        for document in both(&deck(design, &[("page", spec.clone())])) {
            let own = element(&document, "page", "c-table");
            let tracks = |document: &Value| ["column_widths", "row_heights"].map(|tracks| element(document, "page", "c-table")["format"][tracks].clone());
            let (across, size) = (own["format"]["column_widths"]["values"][1].as_f64().unwrap() - 24.0, own["font_size"].as_f64().unwrap());
            assert!(padding(&document, [1, 1])["right"].as_f64() > Some(12.0) && !tracks(&document)[1].is_null(), "{design}");
            let each = (across * 0.995 / size) as usize;
            let words: String = "更新と保守は提供元が受け持ち社内の担当者は月に一度だけ結果を見て次の予定を決めるので作業はほとんど残らない".chars().take(each * 2).collect();
            let full = in_table(&document, json!([{"op":"set_cell_text","row":1,"column":1,"text":words}]));
            assert_eq!(tracks(&full), tracks(&document), "{design}");
            assert_eq!(first(&full, [1, 1]), words.chars().take(each).collect::<String>(), "{design}");
        }
    }
}

#[test]
fn the_space_that_somebody_sets_in_a_table_stays() {
    let around = |left: f64, right: f64| json!({"left":left,"right":right,"top":4.0,"bottom":4.0});
    let set = |right: f64| json!({"op":"set_cell_style","row":1,"column":1,"style":{"padding":around(12.0, right)}});
    for document in both(&deck("trust", &[("page", table())])) {
        let wide = in_table(&document, json!([set(40.0)]));
        assert_eq!(padding(&wide, [1, 1]), around(12.0, 40.0));
        let later = in_table(&wide, json!([{"op":"set_cell_text","row":1,"column":1,"text":"更新と監視は提供元が受け持ち、社内には残らない"},{"op":"set_cell_text","row":1,"column":2,"text":"少ない"}]));
        assert_eq!((padding(&later, [1, 1]), padding(&later, [1, 2])), (around(12.0, 40.0), around(12.0, 12.0)), "the cell beside it follows as before");
        let even = in_table(&document, json!([{"op":"set_cell_style","row":1,"column":1,"style":{"padding":around(20.0, 20.0)}}]));
        let later = in_table(&even, json!([{"op":"set_cell_text","row":1,"column":1,"text":"更新と監視は提供元が受け持ち、社内には残らない"}]));
        assert_eq!(padding(&later, [1, 1]), around(20.0, 20.0));
    }
}

/// Rows that somebody has set stay so, even one that is too low for its text. When a text gets longer later, its row grows, and the others give the height,
/// each as much as it has to spare.
#[test]
fn the_rows_that_somebody_sets_in_a_table_stay() {
    let rows = |document: &Value| -> Vec<f64> { element(document, "page", "c-table")["format"]["row_heights"]["values"].as_array().unwrap().iter().map(|height| height.as_f64().unwrap()).collect() };
    let without_room = |document: &Value| request(json!({"op":"measure_layout","deck":document["deck"]}))["measurements"].as_array().unwrap().iter().filter(|entry| entry["overflow"] == true).count();
    for document in both(&deck("trust", &[("page", table())])) {
        let height: f64 = rows(&document).iter().sum();
        let set = |heights: [f64; 3]| {
            let heights = [heights[0], heights[1], heights[2], height - heights.iter().sum::<f64>()];
            (in_table(&document, json!([{"op":"update_format","format":{"row_heights":{"unit":"absolute","values":heights}}}])), heights)
        };
        for heights in [[36.0, 110.0, 70.0], [60.0, 90.0, 120.0], [44.0, 160.0, 44.0]] {
            let (own, asked) = set(heights);
            assert_eq!(rows(&own), asked);
        }
        let (own, had) = set([44.0, 160.0, 44.0]);
        let longer = in_table(&own, json!([{"op":"set_cell_text","row":2,"column":1,"text":"追加の契約で増やせるが、使わない機能の費用もかかる"}]));
        let has = rows(&longer);
        assert_eq!((has.iter().sum::<f64>(), without_room(&longer)), (height, 0), "{has:?}");
        assert!(has[2] > had[2] + 10.0 && has[1] > has[2] && had[1] - has[1] > had[0] - has[0] && had[1] - has[1] > had[3] - has[3], "the highest row gives the most: {had:?} and {has:?}");
        // A row more has a height of its own, and the others are as high beside each other as before.
        let more = in_table(&own, json!([{"op":"insert_row","index":4,"values":["開始までの期間","二か月","十か月"]}]));
        assert!(rows(&more).len() == 5 && rows(&more)[1] > rows(&more)[0] * 2.0, "{:?}", rows(&more));
    }
}

#[test]
fn the_titles_of_a_report_without_a_design_end_their_lines_so_as_well() {
    let report = json!({"title":"Lines","subtitle":"Synthetic","period":"2026","source":"Synthetic","sections":[{"title":JAPANESE.concat(),"layout":"columns","body":["一つにまとめる","答えを集める"]}]});
    let deck = serde_json::to_value(aislide_core::report::compile_new_fixed(serde_json::from_value(report.clone()).unwrap(), &Default::default()).unwrap().compiled.deck).unwrap();
    let page = deck["slides"].as_array().unwrap().iter().find(|slide| slide["title"] == JAPANESE.concat()).unwrap()["id"].as_str().unwrap().to_owned();
    let document = request(json!({"op":"new_document","id":"report","deck":deck,"report":report}));
    assert_eq!(lines(&document, &page, "title"), JAPANESE.join("/"));
    assert_eq!(lines(&found_and_replaced(&document, "一つの", "新しい"), &page, "title"), "問い合わせ対応を新しい窓口にまとめると、/回答までの時間が半分になる");
}

/// PowerPoint puts an equation between the words of a paragraph. AISlide does not know it and writes no such paragraph anew.
#[test]
fn no_edit_fails_because_a_line_would_end_elsewhere() {
    let mut package = Package::open(STANDARD.decode(file(&deck("trust", &[("page", columns(&JAPANESE.concat()))]))).unwrap()).unwrap();
    let part = "ppt/slides/slide1.xml";
    let xml = package.text(part).unwrap().to_owned();
    let shape = xml.find("name=\"c-title\"").unwrap();
    let end = shape + xml[shape..].find("</a:p>").unwrap();
    package.replace_part(part, format!("{}<a14:m xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\"/>{}", &xml[..end], &xml[end..]).into_bytes()).unwrap();
    let document = opened(&STANDARD.encode(package.save().unwrap()));
    let page = document["deck"]["slides"][0]["id"].as_str().unwrap();
    let own = element(&document, page, "c-title");
    let narrow = applied(&document, json!([{"op":"set_frame","slide_id":page,"id":"c-title","frame":{"x":own["x"],"y":own["y"],"width":800,"height":own["height"]}}]));
    assert_eq!((element(&narrow, page, "c-title")["width"].as_f64(), lines(&narrow, page, "c-title")), (Some(800.0), JAPANESE.join("/")));
    let saved = Package::open(STANDARD.decode(file(&narrow)).unwrap()).unwrap();
    assert!(saved.text(part).unwrap().contains("<a14:m "));
}


/// The words of a text, one string for each of its paragraphs, whatever its lines.
fn whole(document: &Value, page: &str, id: &str) -> Vec<String> {
    let element = element(document, page, id);
    let Some(paragraphs) = element["format"]["paragraphs"].as_array().filter(|paragraphs| !paragraphs.is_empty()) else { return element["text"].as_str().unwrap().split('\n').map(str::to_owned).collect(); };
    let mut all: Vec<String> = Vec::new();
    for paragraph in paragraphs {
        let line: String = paragraph["runs"].as_array().unwrap().iter().map(|run| run["text"].as_str().unwrap()).collect();
        if paragraph["continued"] == true { all.last_mut().unwrap().push_str(&line); } else { all.push(line); }
    }
    all
}

/// A line that composing ends takes nothing from the text and adds nothing to it: whoever takes the line breaks out has the words that somebody
/// wrote, with every space and in every language, also after another size and another design.
#[test]
fn the_words_come_back_when_the_line_breaks_go() {
    let texts = [
        ("japanese", "問い合わせ対応を一つの窓口にまとめると、回答までの時間が半分になる"),
        ("mixed", "来年度に Copilot の使い方を広げ、OneDrive/SharePoint の置き場所を一つにまとめる"),
        ("english", "One help desk for the whole company, self-service first, answers twice as fast"),
        ("chinese", "把所有问题集中到一个窗口，回答时间可以缩短一半，员工也更容易找到答案"),
        ("wide-space", "第一四半期　問い合わせ窓口をまとめる　第二四半期　回答を早くする"),
    ];
    for preset in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
        let cards = |text: &str| json!({"title":"三つの柱","pattern":{"id":"columns/3"},"slots":{"column-1":card(text, ""),"column-2":card("短い名前", text),"column-3":card("短い名前", "短い説明。")}});
        let statement = |text: &str| json!({"title":"目指す状態","pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":text}}});
        let specs: Vec<(String, Value)> = texts.iter().flat_map(|(name, text)| [(format!("{name}-cards"), cards(text)), (format!("{name}-statement"), statement(text))]).collect();
        let document = deck(preset, &specs.iter().map(|(name, spec)| (name.as_str(), spec.clone())).collect::<Vec<_>>());
        let next = if preset == "trust" { "dynamic" } else { "trust" };
        let mut small = document.clone();
        for (name, _) in texts { small = styled(&small, &format!("{name}-statement"), "c-statement", json!({"font_size":31})); }
        let [_, stored] = both(&document);
        let again = restyled(&stored, next);
        for (document, way) in [(&document, "composed"), (&small, "smaller"), (&stored, "from a file"), (&restyled(&document, next), next), (&again, "from a file and in another design")] {
            for (name, text) in texts {
                assert_eq!(whole(document, &format!("{name}-statement"), "c-statement"), [text], "{preset} {way} {name}");
                let words: Vec<String> = document["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == format!("{name}-cards")).unwrap()["elements"].as_array().unwrap().iter()
                    .filter(|element| element["id"].as_str().unwrap().starts_with("c-column-")).flat_map(|element| whole(document, &format!("{name}-cards"), element["id"].as_str().unwrap())).collect();
                assert_eq!(words.iter().filter(|words| *words == text).count(), 2, "{preset} {way} {name}: {words:?}");
            }
        }
    }
}
