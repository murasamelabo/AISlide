//! Slides between the opening and the end: what `compose_slide` makes of a layout pattern and its content, whoever writes them.
use aislide_core::{editing::create_with_setup, execute_request, setup::Setup};
use serde_json::{json, Value};

const DESIGNS: [Option<&str>; 8] = [None, Some("public"), Some("minimal"), Some("stylish"), Some("pop"), Some("dynamic"), Some("trust"), Some("luxury")];

fn document(preset: Option<&str>) -> Value {
    let setup = Setup { design_preset: Some(preset.unwrap_or("none").into()), ..Default::default() };
    serde_json::to_value(create_with_setup("content".into(), "Synthetic content".into(), &setup).unwrap()).unwrap()
}

fn compose(document: &Value, spec: &Value) -> Result<Value, String> {
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
        "operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":spec}]})).map_err(|error| error.to_string())
}

fn tokens(document: &Value) -> Value { execute_request(json!({"op":"design_tokens","deck":document["deck"]})).unwrap() }

fn slide(result: &Value) -> &Value { &result["document"]["deck"]["slides"][0] }

fn elements(slide: &Value) -> &Vec<Value> { slide["elements"].as_array().unwrap() }

fn element<'a>(slide: &'a Value, id: &str) -> &'a Value { elements(slide).iter().find(|element| element["id"] == id).unwrap_or_else(|| panic!("missing element {id}")) }

fn missing(slide: &Value, id: &str) -> bool { elements(slide).iter().all(|element| element["id"] != id) }

fn frame(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|key| element[key].as_f64().unwrap()) }

fn bottom(element: &Value) -> f64 { let [_, y, _, height] = frame(element); y + height }

fn size(element: &Value) -> f64 { element["font_size"].as_f64().unwrap() }

/// Where the words of a card begin. A card without an area is nothing but its words.
fn words(slide: &Value, id: &str) -> [f64; 2] {
    let card = element(slide, id);
    let padding = |side: &str| card["format"]["padding"][side].as_f64().unwrap_or(0.0);
    [frame(card)[0] + padding("left"), frame(card)[1] + padding("top")]
}

/// Where a card begins: its name has an area of its own in one design, and thin lines stand between cards without an area.
fn top(slide: &Value, id: &str) -> f64 {
    elements(slide).iter().filter(|element| { let other = element["id"].as_str().unwrap(); other == id || other == format!("{id}-head") || other.starts_with("c-divider-") }).map(|element| frame(element)[1]).fold(f64::INFINITY, f64::min)
}

/// The part of its frame that the text of an element fills.
fn fill(result: &Value, id: &str) -> f64 {
    let report = execute_request(json!({"op":"measure_layout","deck":result["document"]["deck"]})).unwrap();
    let measured = report["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-1" && entry["element_id"] == id).unwrap_or_else(|| panic!("{id} was not measured"));
    measured["measured_height"].as_f64().unwrap() / measured["height"].as_f64().unwrap()
}

fn card(label: &str, detail: &str) -> Value { json!({"kind":"cards","items":[{"label":label,"detail":detail}]}) }

fn text(paragraphs: &[&str]) -> Value { json!({"kind":"text","paragraphs":paragraphs.iter().map(|text| json!({"runs":[{"text":text}]})).collect::<Vec<_>>()}) }

fn bullets(items: &[&str]) -> Value { json!({"kind":"text","paragraphs":items.iter().map(|text| json!({"bullet":"bullet","runs":[{"text":text}]})).collect::<Vec<_>>()}) }

fn picture(width: u32, height: u32, format: image::ImageFormat) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let image = image::RgbImage::from_fn(width, height, |x, y| image::Rgb([(x * 255 / width) as u8, (y * 255 / height) as u8, 160]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(image).write_to(&mut std::io::Cursor::new(&mut bytes), format).unwrap();
    STANDARD.encode(bytes)
}

fn columns(items: [(&str, &str); 3]) -> Value {
    json!({"title":"三つの柱","pattern":{"id":"columns/3"},"slots":{"column-1":card(items[0].0, items[0].1),"column-2":card(items[1].0, items[1].1),"column-3":card(items[2].0, items[2].1)}})
}

const SHORT: [(&str, &str); 3] = [("明確さ", "1枚に1つのメッセージを置く。"), ("根拠", "数値には必ず出典を付ける。"), ("行動", "決める人と期限で締めくくる。")];
const LONG: [(&str, &str); 3] = [
    ("明確さ", "1枚のスライドには伝えたいことを1つだけ置く。表題はその内容を文で言い切り、本文は表題を支える事実だけにする。補足は話す言葉かノートに移す。"),
    ("根拠", "数値には出典と測定した時期を付ける。比べるときは条件をそろえ、そろわない条件はその場に書く。推測は推測だと分かる言葉で示す。"),
    ("行動", "最後のスライドで、誰が、いつまでに、何を決めるかを示す。決まらなかったことは、次に決める日と担当者を書いて残す。"),
];

#[test]
fn a_card_is_as_tall_as_its_text_and_cards_in_a_row_are_alike() {
    for preset in DESIGNS {
        let before = document(preset);
        let body = tokens(&before)["frames"]["body"].clone();
        for items in [SHORT, LONG] {
            let result = compose(&before, &columns(items)).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
            let frames = ["c-column-1", "c-column-2", "c-column-3"].map(|id| frame(element(slide(&result), id)));
            assert!(frames.iter().all(|other| other[1] == frames[0][1] && other[3] == frames[0][3]), "{preset:?}: {frames:?}");
            assert_eq!(top(slide(&result), "c-column-1"), body["y"].as_f64().unwrap(), "{preset:?}");
            assert!(bottom(element(slide(&result), "c-column-1")) <= body["y"].as_f64().unwrap() + body["height"].as_f64().unwrap());
            let fills = ["c-column-1", "c-column-2", "c-column-3"].map(|id| fill(&result, id));
            assert!(fills.iter().copied().fold(0.0, f64::max) >= 0.6, "{preset:?}: the longest text fills its card: {fills:?}");
        }
    }
}

#[test]
fn a_sparse_slide_takes_one_larger_text_size_and_a_dense_one_that_of_the_design() {
    for preset in DESIGNS {
        let before = document(preset);
        let scale = tokens(&before)["type_scale"].clone();
        let (body, steps) = (scale["body"].as_f64().unwrap(), [0, 1].map(|index| scale["steps"][index].as_f64().unwrap()));
        assert!(body < steps[0] && steps[0] < steps[1], "{preset:?}: {scale}");
        let list = |items: &[&str]| { let result = compose(&before, &json!({"title":"確認すること","pattern":{"id":"text/reading"},"slots":{"body":bullets(items)}})).unwrap(); size(element(slide(&result), "c-body")) };
        assert_eq!(list(&["対象の業務を決める", "測る項目をそろえる", "結果を共有する"]), steps[1], "{preset:?}");
        assert_eq!(list(&LONG.map(|(_, detail)| detail).repeat(2)), body, "{preset:?}");
        // Cards of one slide share a size, and that of short ones is never smaller.
        let sizes = |items| { let result = compose(&before, &columns(items)).unwrap(); ["c-column-1", "c-column-2", "c-column-3"].map(|id| size(element(slide(&result), id))) };
        let (sparse, dense) = (sizes(SHORT), sizes(LONG));
        assert!(sparse == [sparse[0]; 3] && dense == [dense[0]; 3] && sparse[0] >= dense[0] && [body, steps[0], steps[1]].contains(&sparse[0]), "{preset:?}: {sparse:?} {dense:?}");
        // The same slide comes out of the same input.
        assert_eq!(slide(&compose(&before, &columns(SHORT)).unwrap()), slide(&compose(&before, &columns(SHORT)).unwrap()));
    }
}

#[test]
fn a_text_of_two_lines_may_have_shorter_lines_than_a_longer_one() {
    let before = document(None);
    let scale = tokens(&before)["type_scale"].clone();
    let page = |details: [&str; 4]| {
        let slots: serde_json::Map<String, Value> = details.iter().enumerate().map(|(index, detail)| (format!("step-{}", index + 1), card("段階", detail))).collect();
        let result = compose(&before, &json!({"title":"導入の進め方","pattern":{"id":"sequence/steps-h"},"slots":slots})).unwrap();
        size(element(slide(&result), "c-step-1"))
    };
    assert_eq!(page(["対象の文書と部門を選ぶ", "二つの部門で試す", "手順と設定を固める", "残りの部門へ広げる"]), scale["steps"][0].as_f64().unwrap());
    assert_eq!(page(["対象の文書と部門を選び、使う人の権限と責任者を決める", "二つの部門で試し、困った点を記録する", "手順と設定を固める", "残りの部門へ広げる"]), scale["body"].as_f64().unwrap());
}

#[test]
fn margins_stay_as_they_are_where_larger_ones_would_divide_a_word() {
    // Eleven characters: they fit on one line of the larger text only between the usual margins.
    let items = [("置き場所が分散", "部門ごとに四つある"), ("名前が不統一", "最新版を見分けられない"), ("権限の壁", "依頼に二日かかる")];
    let before = document(Some("stylish"));
    let all = tokens(&before);
    let result = compose(&before, &columns(items)).unwrap();
    let cell = element(slide(&result), "c-column-2");
    assert_eq!(size(cell), all["type_scale"]["steps"][0].as_f64().unwrap());
    assert_eq!(cell["format"]["padding"]["left"].as_f64(), all["card"]["padding"].as_f64());
    // Where nothing speaks against it the margins grow with the text.
    let result = compose(&before, &columns([items[0], ("名前が不統一", "最新版を探せない"), items[2]])).unwrap();
    let cell = element(slide(&result), "c-column-2");
    assert!(cell["format"]["padding"]["left"].as_f64() > all["card"]["padding"].as_f64(), "{cell}");
}

#[test]
fn a_card_with_room_takes_one_more_line_rather_than_dividing_a_word() {
    let long = "文書が部門ごとの共有フォルダーに分かれていて、探す前に置き場所を決めるだけで平均四分かかる";
    let items = [("分散", long), ("重複", "古い版の資料がフォルダー内に四つずつ残る"), ("不一致", "検索語と文書内の用語が一致しない")];
    let lines = |preset: &str, items: [(&str, &str); 3], usual: f64| -> [u64; 3] {
        let result = compose(&document(Some(preset)), &columns(items)).unwrap();
        let report = execute_request(json!({"op":"measure_layout","deck":result["document"]["deck"]})).unwrap();
        ["c-column-1", "c-column-2", "c-column-3"].map(|id| {
            assert_eq!(size(element(slide(&result), id)), usual, "the usual size of the design");
            report["measurements"].as_array().unwrap().iter().find(|entry| entry["slide_id"] == "slide-1" && entry["element_id"] == id).unwrap()["lines"].as_u64().unwrap()
        })
    };
    // The second card could do with two lines below its label, "フォル" and "ダー", and has room for three. The third one needs only two.
    assert_eq!(lines("trust", items, 26.0)[1..], [4, 3]);
    // Cards that are all a little taller than they need spend their room on such a line before they move their words away from the top.
    let short = [("分散", "古い版の資料がファイルサーバーに四つずつ残る"), ("重複", "同じ内容の版が複数あり、最新がわからない"), ("不一致", "検索語と文書内の用語が一致しない")];
    assert_eq!(lines("stylish", short, 24.0), [4, 3, 3]);
}

#[test]
fn a_message_follows_the_row_above_it() {
    for preset in DESIGNS {
        let mut spec = columns(SHORT);
        spec["pattern"]["message_band"] = json!(true);
        spec["slots"]["message"] = json!({"kind":"callout","text":"次の資料から三つの柱で見直す。"});
        let before = document(preset);
        let result = compose(&before, &spec).unwrap();
        let (cards, band) = (element(slide(&result), "c-column-1"), element(slide(&result), "c-message"));
        let gap = frame(band)[1] - bottom(cards);
        // White space alone has to be wider than the space between two areas.
        assert!((16.0..=if band["type"] == "text" { 64.0 } else { 40.0 }).contains(&gap), "{preset:?}: {gap}");
        assert_eq!(size(band), size(cards), "{preset:?}");
    }
}

#[test]
fn a_chart_keeps_its_height_and_short_text_beside_it_stands_at_its_middle() {
    let chart = json!({"kind":"chart","chart":{"kind":"column","categories":["Q1","Q2","Q3"],"series":[{"name":"件数","values":[3,5,4]}]}});
    let before = document(Some("trust"));
    let body = tokens(&before)["frames"]["body"].clone();
    let result = compose(&before, &json!({"title":"件数の推移","pattern":{"id":"split/2-1"},"slots":{"primary":chart,"support":text(&["2つ目の四半期に最も多く、その後は落ち着いた。"])}})).unwrap();
    let (chart, support) = (element(slide(&result), "c-primary"), element(slide(&result), "c-support"));
    assert_eq!(frame(chart)[3], body["height"].as_f64().unwrap());
    assert_eq!((frame(support)[3], &support["format"]["vertical"]), (frame(chart)[3], &json!("middle")));
    // Beside a chart the text is open: a box of its own would compete for the first look.
    assert_eq!(support["type"], "text");
}

#[test]
fn paragraphs_get_their_distances_and_bullets_hang_in_the_accent_color() {
    let before = document(Some("trust"));
    let result = compose(&before, &json!({"title":"確認すること","pattern":{"id":"text/reading"},"slots":{"body":bullets(&["対象の業務と担当者を決める", "測る項目と時期をそろえる", "結果を共有する日を決める"])}})).unwrap();
    let body = element(slide(&result), "c-body");
    let paragraphs = body["format"]["paragraphs"].as_array().unwrap();
    let size = size(body);
    for (index, paragraph) in paragraphs.iter().enumerate() {
        assert_eq!(paragraph["line_spacing"], json!({"kind":"percent","value":116666}));
        assert_eq!(paragraph["bullet_color"], "@accent1");
        assert_eq!((paragraph["margin_left"].as_f64(), paragraph["indent"].as_f64()), (Some(size * 9525.0), Some(-size * 9525.0)));
        // Half the text size between two paragraphs, in hundredths of a point, and nothing below the last one.
        assert_eq!(paragraph["space_after"], if index < 2 { json!({"kind":"points","value":(size / 2.0 * 75.0) as u64}) } else { Value::Null }, "{paragraph}");
    }

    let own = json!({"kind":"text","paragraphs":[
        {"bullet":"bullet","bullet_color":"AA0000","margin_left":300000,"indent":-150000,"line_spacing":{"kind":"percent","value":100000},"space_after":{"kind":"points","value":300},"runs":[{"text":"著者の設定"}]},
        {"runs":[{"text":"次の段落"}]}]});
    let result = compose(&before, &json!({"title":"著者の設定","pattern":{"id":"text/reading"},"slots":{"body":own.clone()}})).unwrap();
    let first = &element(slide(&result), "c-body")["format"]["paragraphs"][0];
    for key in ["bullet_color", "margin_left", "indent", "line_spacing", "space_after"] { assert_eq!(first[key], own["paragraphs"][0][key], "{key}"); }
}

/// A composer counts in text sizes and a file in single lines: lines that are 1.4 text sizes apart have a spacing of 116.666% there, and are as high when it is opened.
#[test]
fn composed_pitch_is_written_in_single_lines() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let result = compose(&document(Some("trust")), &json!({"title":"確認すること","pattern":{"id":"text/reading"},"slots":{"body":bullets(&["対象の業務と担当者を決める", "測る項目と時期をそろえる", "結果を共有する日を決める"])}})).unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":result["document"]})).unwrap();
    let package = aislide_core::package::Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap();
    assert_eq!(xml.matches("<a:lnSpc><a:spcPct val=\"116666\"/></a:lnSpc>").count(), 3, "{xml}");
    let opened = execute_request(json!({"op":"open_presentation","id":"opened","base64":exported["base64"]})).unwrap();
    assert!((fill(&opened, "c-body") - fill(&result, "c-body")).abs() < 0.001);
}

#[test]
fn text_typed_later_in_powerpoint_looks_like_composed_text() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let exported = execute_request(json!({"op":"export_presentation","document":document(Some("trust"))})).unwrap();
    let package = aislide_core::package::Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let master = package.text("ppt/slideMasters/slideMaster1.xml").unwrap();
    let style = master.split_once("<p:bodyStyle>").unwrap().1.split_once("</p:bodyStyle>").unwrap().0;
    assert_eq!(style.matches("<a:lnSpc><a:spcPct val=\"112500\"/></a:lnSpc>").count(), 5, "{style}");
    // The first level says nothing about the space behind a paragraph and the color of a bullet: composed texts leave both open.
    let (first, below) = style.split_once("</a:lvl1pPr>").unwrap();
    assert!(first.starts_with("<a:lvl1pPr marL=\"0\" indent=\"0\">") && first.contains("<a:buNone/>") && !first.contains("<a:spcAft>") && !first.contains("<a:buClr"), "{style}");
    for mark in ["<a:spcAft>", "<a:buClr><a:schemeClr val=\"accent1\"/></a:buClr>", "<a:buChar char=\"\u{2022}\"/>"] { assert_eq!(below.matches(mark).count(), 4, "{mark}: {style}"); }
    // The levels go down from the size that the bodies have on the layouts, and half the size stands between two paragraphs.
    let sizes: Vec<u32> = style.split("<a:defRPr sz=\"").skip(1).map(|rest| rest.split('"').next().unwrap().parse().unwrap()).collect();
    let body = document(Some("trust"))["deck"]["design"]["layouts"].as_array().unwrap().iter().find(|layout| layout["id"] == "preset-title-content").unwrap()["elements"].as_array().unwrap().iter()
        .find(|element| element["format"]["placeholder"]["kind"] == "body").unwrap()["font_size"].as_f64().unwrap();
    assert_eq!(sizes[0], (body * 75.0) as u32);
    assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]) && sizes[1] < sizes[0] && sizes[2] < sizes[1] && sizes.iter().all(|size| size % 50 == 0), "{sizes:?}");
    assert!(below.contains(&format!("<a:spcAft><a:spcPts val=\"{}\"/></a:spcAft>", sizes[1] / 2)), "{style}");
}

/// Below the first level the master gives the bodies a space behind each paragraph and bullets in the accent color, for whoever types there in
/// PowerPoint. A text that asks for neither says so in the file, shows there what the preview shows, and comes back as it was.
#[test]
fn a_list_below_the_first_level_says_in_the_file_what_it_leaves_open() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let ask = |document: &Value, mut request: Value| {
        request["document"] = document.clone(); request["expected_revision"] = document["revision"].clone();
        execute_request(request).unwrap()["document"].clone()
    };
    let body = |document: &Value| elements(&document["deck"]["slides"][1]).iter().find(|element| element["format"]["placeholder"]["kind"] == "body").unwrap().clone();
    let export = |document: &Value| STANDARD.decode(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"].as_str().unwrap()).unwrap();
    // Space behind and color of the bullet of each paragraph in the file.
    let stated = |bytes: &[u8]| -> Vec<(Option<String>, Option<String>)> {
        let package = aislide_core::package::Package::open(bytes.to_vec()).unwrap();
        let xml = package.text("ppt/slides/slide2.xml").unwrap();
        let parsed = roxmltree::Document::parse(xml).unwrap();
        let shape = parsed.descendants().find(|node| node.tag_name().name() == "sp" && node.descendants().any(|node| node.tag_name().name() == "ph" && node.attribute("type") == Some("body"))).unwrap();
        shape.descendants().filter(|node| node.tag_name().name() == "p").map(|paragraph| {
            let part = |names: &[&str]| paragraph.children().find(|node| node.tag_name().name() == "pPr")?.children().find(|node| names.contains(&node.tag_name().name()));
            (part(&["spcAft"]).map(|node| node.first_element_child().unwrap().attribute("val").unwrap().to_owned()),
                part(&["buClr", "buClrTx"]).map(|node| node.first_element_child().and_then(|color| color.attribute("val")).unwrap_or("text").to_owned()))
        }).collect()
    };
    let text = |value: &str| Some(value.to_owned());
    for (preset, layout) in [(Some("trust"), "preset-title-content"), (None, "title-content")] {
        let made = ask(&document(preset), json!({"op":"edit_slides","operations":[{"op":"insert","id":"list","title":"確認すること","layout_id":layout}]}));
        let id = body(&made)["id"].clone();
        let made = ask(&made, json!({"op":"apply_operations","expected_hash":made["hash"],"operations":[{"op":"set_rich_text","slide_id":"list","id":id,"paragraphs":[
            {"bullet":"bullet","runs":[{"text":"体制"}]},
            {"bullet":"bullet","level":1,"runs":[{"text":"担当者を決める"}]},
            {"bullet":"bullet","level":1,"bullet_color":"@accent2","space_after":{"kind":"points","value":600},"runs":[{"text":"期限を決める"}]},
            {"level":2,"runs":[{"text":"補足"}]}]}]}));
        let bytes = export(&made);
        let expected = [(None, None), (text("0"), text("text")), (text("600"), text("accent2")), (text("0"), None)];
        assert_eq!(stated(&bytes), expected, "{preset:?}");

        let reopened = execute_request(json!({"op":"open_presentation","id":"list-reopened","base64":STANDARD.encode(&bytes)})).unwrap()["document"].clone();
        let colors = |document: &Value| body(document)["format"]["paragraphs"].as_array().unwrap().iter().map(|paragraph| paragraph["bullet_color"].clone()).collect::<Vec<_>>();
        assert_eq!(colors(&reopened), [Value::Null, Value::Null, json!("@accent2"), Value::Null], "{preset:?}");
        assert_eq!(export(&reopened), bytes, "{preset:?}");
        let shown = |document: &Value| {
            let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
            measured["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == id).unwrap()["measured_height"].clone()
        };
        assert_eq!(shown(&reopened), shown(&made), "{preset:?}");
        // Other words leave the paragraphs as they are.
        let changed = ask(&reopened, json!({"op":"replace_text_content","slide_id":"list","id":id,"text":"体制\n責任者を決める\n期限を決める\n補足"}));
        assert_eq!((stated(&export(&changed)), colors(&changed)), (expected.to_vec(), colors(&reopened)), "{preset:?}");
    }
}

/// The text of a drawing: size and number of characters of each piece, in the order it is drawn.
fn pieces(element: &Value, into: &mut Vec<(f64, usize)>) {
    let mut add = |size: &Value, text: &Value| { let length = text.as_str().unwrap_or("").trim().chars().count(); if length > 0 { into.push((size.as_f64().unwrap(), length)); } };
    match element["format"]["paragraphs"].as_array().filter(|paragraphs| !paragraphs.is_empty()) {
        Some(paragraphs) => for run in paragraphs.iter().flat_map(|paragraph| paragraph["runs"].as_array().unwrap()) { add(if run["style"]["font_size"].is_null() { &element["font_size"] } else { &run["style"]["font_size"] }, &run["text"]); },
        None => add(&element["font_size"], &element["text"]),
    }
    for child in element["children"].as_array().into_iter().flatten() { pieces(child, into); }
}

/// The smallest size of a drawing and the one that most of its characters have.
fn part_sizes(element: &Value) -> (f64, f64) {
    let mut found = Vec::new();
    pieces(element, &mut found);
    let count = |size: f64| found.iter().filter(|(other, _)| *other == size).map(|(_, length)| length).sum::<usize>();
    let least = found.iter().map(|(size, _)| *size).fold(f64::INFINITY, f64::min);
    (least, found.iter().map(|(size, _)| *size).max_by_key(|size| count(*size)).unwrap())
}

fn names(element: &Value, into: &mut Vec<String>) {
    into.push(element["id"].as_str().unwrap().to_owned());
    for child in element["children"].as_array().into_iter().flatten() { names(child, into); }
}

#[test]
fn the_text_of_a_part_grows_up_to_that_of_its_slide_and_stays_so_when_the_part_changes() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let example = |id: &str| {
        let mut spec = catalog["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == id).unwrap_or_else(|| panic!("{id}"))["example"].clone();
        spec["title"] = json!(""); spec["subtitle"] = json!("");
        spec
    };
    let before = document(Some("trust"));
    let body = tokens(&before)["type_scale"]["body"].as_f64().unwrap();
    let page = |spec: &Value| json!({"title":"図の確認","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"part","show_title":false,"spec":spec}}});
    // The same definition, frame and theme without a slide around it.
    let alone = |spec: &Value| execute_request(json!({"op":"create_part","id":"c-primary","spec":spec,"theme":before["deck"]["design"]["theme"]})).unwrap();
    let update = |document: &Value, spec: &Value| execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"c-primary","spec":spec})).unwrap();
    for preset in ["matrix/harvey-balls", "list/icon-rows", "flow/swimlane"] {
        let result = compose(&before, &page(&example(preset))).unwrap();
        let instance = &result["document"]["parts"][0];
        assert_eq!(instance["text_up_to"].as_f64(), Some(body), "{preset}");
        let (drawn, usual) = (element(slide(&result), "c-primary"), alone(&instance["spec"]));
        let ((least, most), (usual_least, usual_most)) = (part_sizes(drawn), part_sizes(&usual));
        assert!(most > usual_most + 1.9 && most <= body + 0.01 && least >= usual_least, "{preset}: {usual_least}/{usual_most} became {least}/{most}");
        assert_eq!(frame(drawn), frame(&usual), "{preset}");
        let (mut now, mut then) = (Vec::new(), Vec::new());
        names(drawn, &mut now); names(&usual, &mut then);
        assert_eq!(now, then, "{preset}: the pieces keep the names that the definition gives them");

        // The file keeps the size, and so does a change of the part in it.
        let exported = execute_request(json!({"op":"export_presentation","document":result["document"]})).unwrap();
        let reopened = execute_request(json!({"op":"open_presentation","id":"content-reopened","base64":exported["base64"]})).unwrap();
        let kept = &reopened["document"]["parts"][0];
        assert_eq!((&kept["stale"], kept["text_up_to"].as_f64()), (&json!(false), Some(body)), "{preset}");
        let mut changed = kept["spec"].clone();
        changed["subtitle"] = json!("2");
        let updated = update(&reopened["document"], &changed);
        assert_eq!((&updated["document"]["parts"][0]["stale"], updated["document"]["parts"][0]["text_up_to"].as_f64()), (&json!(false), Some(body)), "{preset}");
        assert_eq!(part_sizes(element(slide(&updated), "c-primary")).1, most, "{preset}");
    }
    // A size that the author gave is the size of the text, and the briefing profile has sizes of its own.
    let mut own = example("list/icon-rows");
    own["data"]["body_size"] = json!(18);
    let result = compose(&before, &page(&own)).unwrap();
    assert_eq!(part_sizes(element(slide(&result), "c-primary")), part_sizes(&alone(&result["document"]["parts"][0]["spec"])));
    let mut briefing = page(&example("list/icon-rows"));
    briefing["component_profile"] = json!("technical_briefing");
    let result = compose(&before, &briefing).unwrap();
    assert!(result["document"]["parts"][0].get("text_up_to").is_none());
}

#[test]
fn a_part_in_a_place_that_its_author_chose_has_text_up_to_that_of_the_deck() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let example = |id: &str, layout: Value| {
        let mut spec = catalog["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == id).unwrap_or_else(|| panic!("{id}"))["example"].clone();
        spec["layout"] = layout;
        spec
    };
    let place = json!({"x":72,"y":192,"width":1136,"height":440,"show_title":false});
    for design in [Some("trust"), None] {
        let before = document(design);
        let body = tokens(&before)["type_scale"]["body"].as_f64().unwrap();
        let insert = |spec: &Value| execute_request(json!({"op":"insert_part","document":before,"expected_revision":before["revision"],"slide_id":"slide-1","id":"part","spec":spec})).unwrap();
        let mut spec = example("list-horizontal/kpi-cards", place.clone());
        let result = insert(&spec);
        assert_eq!(result["document"]["parts"][0]["text_up_to"].as_f64(), Some(body), "{design:?}");
        let theme = before["deck"]["design"]["theme"].clone();
        let mut usual = json!({"op":"create_part","id":"part","spec":spec});
        if !theme.is_null() { usual["theme"] = theme; }
        let ((least, most), (usual_least, usual_most)) = (part_sizes(element(slide(&result), "part")), part_sizes(&execute_request(usual).unwrap()));
        assert!(least > usual_least + 0.9 && most >= usual_most && most <= body.max(usual_most) + 0.01, "{design:?}: {usual_least}/{usual_most} became {least}/{most}");
        // It stays so when the part changes.
        spec["subtitle"] = json!("2");
        let updated = execute_request(json!({"op":"update_part","document":result["document"],"expected_revision":result["document"]["revision"],"slide_id":"slide-1","id":"part","spec":spec})).unwrap();
        assert_eq!(updated["document"]["parts"][0]["text_up_to"].as_f64(), Some(body), "{design:?}");
        assert_eq!(part_sizes(element(slide(&updated), "part")), (least, most), "{design:?}");
        // A part without a place, one whose boxes choose their size, and a diagram with nodes of its own have the sizes of their definition.
        let graph = execute_request(json!({"op":"layout_graph","input":{"version":1,"title":"Handover","columns":2,"nodes":[{"id":"a","label":"Draft"},{"id":"b","label":"Review"}],"edges":[]}})).unwrap();
        let diagram = json!({"version":1,"preset":"diagram/custom","title":"Handover","data":{"kind":"diagram","graph":graph},"layout":place});
        for spec in [example("list-horizontal/kpi-cards", Value::Null), example("list-horizontal/labeled", place.clone()), diagram] {
            assert!(insert(&spec)["document"]["parts"][0].get("text_up_to").is_none(), "{design:?} {}", spec["preset"]);
        }
    }
}

/// Size and weight of every run of a drawing, in the order they are drawn.
fn runs(element: &Value, into: &mut Vec<(f64, bool)>) {
    let bold = |value: &Value| value["bold"].as_bool();
    match element["format"]["paragraphs"].as_array().filter(|paragraphs| !paragraphs.is_empty()) {
        Some(paragraphs) => for run in paragraphs.iter().flat_map(|paragraph| paragraph["runs"].as_array().unwrap()).filter(|run| !run["text"].as_str().unwrap().trim().is_empty()) {
            into.push((run["style"]["font_size"].as_f64().unwrap_or(size(element)), bold(&run["style"]).or(bold(element)).unwrap_or(false)));
        },
        None if element["text"].as_str().is_some_and(|text| !text.trim().is_empty()) => into.push((size(element), bold(element).unwrap_or(false))),
        None => {}
    }
    for child in element["children"].as_array().into_iter().flatten() { runs(child, into); }
}

#[test]
fn larger_text_takes_nothing_from_the_headings_and_the_other_text_of_a_part() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let before = document(Some("trust"));
    for (preset, grows) in [("vertical-flow/focus", true), ("pyramid/balanced", true), ("ranking/balanced", true), ("puzzle/balanced", false), ("cycle/balanced", false)] {
        let mut spec = catalog["presets"].as_array().unwrap().iter().find(|entry| entry["id"] == preset).unwrap()["example"].clone();
        spec["title"] = json!(""); spec["subtitle"] = json!("");
        let result = compose(&before, &json!({"title":"図の確認","pattern":{"id":"split/2-1"},"slots":{"primary":{"kind":"part","show_title":false,"spec":spec},"support":text(&["図の読み方を一文で添える。"])}})).unwrap();
        let drawn = element(slide(&result), "c-primary");
        let usual = execute_request(json!({"op":"create_part","id":"c-primary","spec":result["document"]["parts"][0]["spec"],"theme":before["deck"]["design"]["theme"]})).unwrap();
        let (mut now, mut then) = (Vec::new(), Vec::new());
        runs(drawn, &mut now); runs(&usual, &mut then);
        assert_eq!(now.len(), then.len(), "{preset}");
        assert!(now.iter().zip(&then).all(|(now, then)| now.0 >= then.0 * 0.99), "{preset}: {then:?} became {now:?}");
        for (now, then) in now.windows(2).zip(then.windows(2)) {
            if then[0].0 > then[1].0 { assert!(now[0].0 >= now[1].0 * (then[0].0 / then[1].0).min(1.08) * 0.98, "{preset}: a heading got lost: {then:?} became {now:?}"); }
            else if then[0].1 && !then[1].1 { assert!(now[0].0 / now[1].0 >= then[0].0 / then[1].0 * 0.98, "{preset}: a heading got smaller against its text: {then:?} became {now:?}"); }
        }
        assert!(!grows || part_sizes(drawn).1 >= part_sizes(&usual).1 + 1.0, "{preset}: {then:?} became {now:?}");
        let report = execute_request(json!({"op":"measure_layout","deck":result["document"]["deck"]})).unwrap();
        let overflow: Vec<&Value> = report["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "TEXT_OVERFLOW" && issue["message"].as_str().unwrap().contains("c-primary")).collect();
        assert!(overflow.is_empty(), "{preset}: {overflow:?}");
    }
}

#[test]
fn the_lines_of_a_part_end_where_a_reader_pauses_and_text_beside_it_stands_at_its_middle() {
    let detail = "残りの部門へ順に広げ、効果を測る";
    let steps: Vec<Value> = ["対象文書を棚卸しし、権限を整理する", "二部門で使い、手順と設定を固める", detail].iter().map(|detail| json!({"label":"段階","detail":detail,"outcome":"手順書"})).collect();
    let before = document(Some("trust"));
    let spec = json!({"version":1,"preset":"flow/cards","title":"","subtitle":"","data":{"kind":"step_cards","steps":steps}});
    let result = compose(&before, &json!({"title":"導入の進め方","pattern":{"id":"split/1-2"},"slots":{
        "lead": text(&["どの段階も、終わりに効果を測ってから次へ進む。"]), "primary": {"kind":"part","show_title":false,"spec":spec}}})).unwrap();
    let part = element(slide(&result), "c-primary");
    let drawn: Vec<&Value> = part["children"].as_array().unwrap().iter().filter(|child| child["text"].as_str().is_some_and(|text| text.contains(detail))).collect();
    let [words] = drawn[..] else { panic!("the third step has one text") };
    let size = words["format"]["paragraphs"][1]["runs"][0]["style"]["font_size"].as_f64().unwrap();
    let padding = &words["format"]["padding"];
    let inner = (words["width"].as_f64().unwrap() - padding["left"].as_f64().unwrap() - padding["right"].as_f64().unwrap()) / size;
    // Eleven characters up to the comma, and not one more.
    assert!((11.0..12.0).contains(&inner), "{inner} characters of {size}px in {words}");
    // The steps end far above the foot of their slot. The text beside them stands at their middle, not at that of the slot.
    let foot = part["children"].as_array().unwrap().iter().map(bottom).fold(0.0, f64::max);
    let ([_, top, _, height], [_, y, _, tall]) = (frame(part), frame(element(slide(&result), "c-lead")));
    assert!(foot < height * 0.8 && y == top && (tall - foot).abs() < 1.5, "the part is drawn down to {foot} of {height}px, the text stands in {tall}px");
    // Entries around a center leave as much room above as below. The middle of what it shows is that of its slot.
    let items = ["計画", "実行", "確認", "改善"].map(|label| json!({"label":label,"detail":""}));
    let cycle = json!({"version":1,"preset":"radiation/balanced","title":"","subtitle":"","data":{"kind":"items","items":items}});
    let result = compose(&before, &json!({"title":"改善の回し方","pattern":{"id":"split/2-1"},"slots":{"primary":{"kind":"part","show_title":false,"spec":cycle},"support":text(&["確認で分かったことを次の計画に入れる。"])}})).unwrap();
    let (part, words) = (element(slide(&result), "c-primary"), element(slide(&result), "c-support"));
    let edge = |edge: fn(&Value) -> f64, pick: fn(f64, f64) -> f64| part["children"].as_array().unwrap().iter().map(edge).reduce(pick).unwrap();
    let ([_, top, _, height], [_, y, _, tall]) = (frame(part), frame(words));
    let (from, to) = (edge(|child| frame(child)[1], f64::min), edge(bottom, f64::max));
    assert!(from > height * 0.05 && (y + tall / 2.0 - top - (from + to) / 2.0).abs() < height * 0.05, "the part is drawn from {from} to {to} of {height}px, the text stands from {} to {}px", y - top, y - top + tall);
}

#[test]
fn numbers_in_a_table_stand_at_the_right_and_its_rows_stay_rows() {
    let rows = json!([["部門","件数","前年比"],["営業","120件","+12%"],["開発","98件","-3%"],["管理","45件","+1%"]]);
    for preset in DESIGNS {
        let result = compose(&document(preset), &json!({"title":"部門ごとの件数","pattern":{"id":"compare/table-full"},"slots":{"table":{"kind":"table","rows":rows},"decision":{"kind":"callout","text":"営業の増え方を次に確かめる。"}}})).unwrap();
        let table = element(slide(&result), "c-table");
        assert!(frame(table)[3] <= 4.0 * 72.0, "{preset:?}: {:?}", frame(table));
        let style = |row: u64, column: u64| table["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == row && cell["column"] == column).unwrap()["style"].clone();
        for row in 0..4 {
            assert_eq!(style(row, 0)["text_style"]["bold"], true);
            assert_eq!(style(row, 1)["text_style"]["bold"], row == 0);
            for column in 1..3 { assert_eq!(style(row, column)["text_format"]["alignment"], "right", "{preset:?} {row},{column}"); }
            assert!(style(row, 0)["text_format"]["alignment"] != "right");
        }
    }
}

/// Rows with a long text in each cell have room without bold names in the first column, and tables were taken that way before there were any.
#[test]
fn a_table_that_is_too_dense_for_bold_names_goes_without_them() {
    let said = "Review the request with the team and the customer before the start of the work";
    let lanes = |rows: usize, columns: usize, length: usize| json!({"title":"Who does what","pattern":{"id":"sequence/swimlane","count":2},"slots":{"lane-1":{"kind":"label","text":"Operations"},"lane-2":{"kind":"label","text":"Purchasing"},
        "canvas":{"kind":"table","rows":vec![vec![said[..length].trim(); columns]; rows]}}});
    let document = document(Some("trust"));
    let bold = |result: &Value| -> Vec<bool> {
        let table = element(slide(result), "c-canvas");
        table["format"]["cells"].as_array().unwrap().iter().filter(|cell| cell["column"] == 0 && cell["row"] != 0).map(|cell| cell["style"]["text_style"]["bold"].as_bool().unwrap()).collect()
    };
    // The more rows there are, the less room is left: first the names are bold, then nothing but the header is, and in the end the table is refused. How long a text is
    // that takes one line more in bold letters depends on the typeface.
    let without: usize = [52, 56, 60, 64, 68, 72].into_iter().map(|length| {
        let looks: Vec<Option<Vec<bool>>> = (1..=12).map(|rows| compose(&document, &lanes(rows, 3, length)).ok().map(|result| bold(&result))).collect();
        let named = looks.iter().take_while(|look| look.as_ref().is_some_and(|bold| bold.iter().all(|bold| *bold))).count();
        let taken = looks.iter().take_while(|look| look.is_some()).count();
        assert!((2..12).contains(&taken) && named >= 1 && looks[named..taken].iter().flatten().all(|bold| bold.iter().all(|bold| !*bold)), "{length}: {looks:?}");
        assert!(looks[taken..].iter().all(Option::is_none), "{length}: {looks:?}");
        taken - named
    }).sum();
    assert!(without > 0, "every table that is taken has bold names");
    assert!(compose(&document, &lanes(12, 3, 60)).unwrap_err().contains("table c-canvas does not fit at"));
}

/// The room around the text and the tracks of a table belong to the frames, so nothing gets tighter on another page.
#[test]
fn cards_and_tables_take_another_page_size() {
    let rows = json!([["部門","件数","前年比"],["営業","120件","+12%"],["開発","98件","-3%"],["管理","45件","+1%"]]);
    let table = json!({"title":"部門ごとの件数","pattern":{"id":"compare/table-full"},"slots":{"table":{"kind":"table","rows":rows},"decision":{"kind":"callout","text":"営業の増え方を次に確かめる。"}}});
    for preset in DESIGNS {
        for spec in [&columns(SHORT), &columns(LONG), &table] {
            let before = compose(&document(preset), spec).unwrap();
            for [width, height] in [[960, 540], [1024, 768], [1920, 1080]] {
                let place = format!("{preset:?} {} on {width}x{height}", spec["title"]);
                let request = json!({"op":"resize_canvas","document":before["document"],"expected_revision":before["document"]["revision"],"width":width,"height":height,"mode":"scale"});
                let after = execute_request(request).unwrap_or_else(|error| panic!("{place}: {error}"));
                let measured = execute_request(json!({"op":"measure_layout","deck":after["document"]["deck"]})).unwrap();
                let overflow: Vec<&Value> = measured["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "TEXT_OVERFLOW").collect();
                assert!(overflow.is_empty(), "{place}: {overflow:?}");
                let factors = [f64::from(width) / 1280.0, f64::from(height) / 720.0];
                for (old, new) in elements(slide(&before)).iter().zip(elements(slide(&after))) {
                    let id = &new["id"];
                    for (side, factor) in [("left", factors[0]), ("right", factors[0]), ("top", factors[1]), ("bottom", factors[1])] {
                        let [old, new] = [old, new].map(|element| element["format"]["padding"][side].as_f64().unwrap_or(0.0));
                        assert!((old * factor - new).abs() < 1e-6, "{place}: {id} {side} {old} -> {new}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_photo_fills_its_slot_where_little_is_lost_and_a_caption_follows_the_picture() {
    let before = document(Some("trust"));
    let image = |base64: String, mime: &str| json!({"kind":"image","base64":base64,"mime_type":mime,"alt":"Synthetic gradient"});
    let page = |image: Value| json!({"title":"現場の様子","pattern":{"id":"split/1-1"},"slots":{"left":image,"right":text(&["設置した場所と向きを示す。"])}});
    let photo = |width, height| picture(width, height, image::ImageFormat::Jpeg);
    let ratio = |element: &Value| frame(element)[2] / frame(element)[3];
    let cut = |element: &Value| ["left", "right", "top", "bottom"].map(|side| element["crop"][side].as_f64().unwrap_or(0.0));

    let close = compose(&before, &page(image(photo(660, 600), "image/jpeg"))).unwrap();
    let shown = element(slide(&close), "c-left");
    assert!(cut(shown).iter().all(|part| *part <= 0.15 + 1e-6) && cut(shown).iter().any(|part| *part > 0.0), "{:?}", cut(shown));
    // A tall photo would lose its head and its feet: it is shown whole.
    let tall = compose(&before, &page(image(photo(300, 640), "image/jpeg"))).unwrap();
    let shown = element(slide(&tall), "c-left");
    assert!(cut(shown) == [0.0; 4] && (ratio(shown) - 300.0 / 640.0).abs() < 0.01);
    // A PNG is mostly a screenshot, with words up to its edges.
    let screen = compose(&before, &page(image(picture(660, 600, image::ImageFormat::Png), "image/png"))).unwrap();
    let shown = element(slide(&screen), "c-left");
    assert!(cut(shown) == [0.0; 4] && (ratio(shown) - 660.0 / 600.0).abs() < 0.01);

    // Photos side by side get one shape, a little off each of them. Screens stay whole and stand on one line with their captions.
    let gallery = |mime: &str, format: image::ImageFormat| {
        let shown = |width, height| image(picture(width, height, format), mime);
        let label = |text: &str| json!({"kind":"label","text":text});
        let result = compose(&before, &json!({"title":"三つの拠点","pattern":{"id":"media/gallery-3"},"slots":{"image-1":shown(600, 400),"image-2":shown(640, 360),"image-3":shown(480, 400),"caption-1":label("東京"),"caption-2":label("名古屋"),"caption-3":label("福岡")}})).unwrap();
        [1, 2, 3].map(|index| (frame(element(slide(&result), &format!("c-image-{index}"))), frame(element(slide(&result), &format!("c-caption-{index}")))))
    };
    let photos = gallery("image/jpeg", image::ImageFormat::Jpeg);
    // The three columns differ by a pixel where their width is no whole number.
    assert!(photos.iter().all(|(picture, caption)| (picture[2] - photos[0].0[2]).abs() <= 1.0 && [picture[1], picture[3], caption[1]] == [photos[0].0[1], photos[0].0[3], photos[0].1[1]]), "{photos:?}");
    let screens = gallery("image/png", image::ImageFormat::Png);
    assert!(screens.iter().all(|(picture, caption)| (picture[1] + picture[3] - screens[0].0[1] - screens[0].0[3]).abs() < 1.0 && caption[1] == screens[0].1[1]), "{screens:?}");
    assert!((screens[1].0[2] / screens[1].0[3] - 640.0 / 360.0).abs() < 0.01);

    let mut captioned = image(photo(640, 480), "image/jpeg");
    captioned["caption"] = json!("設置後の様子（合成画像）");
    let result = compose(&before, &page(captioned.clone())).unwrap();
    let (shown, caption) = (element(slide(&result), "c-left"), element(slide(&result), "c-left-caption"));
    assert!((4.0..=16.0).contains(&(frame(caption)[1] - bottom(shown))), "{:?} {:?}", frame(shown), frame(caption));
    assert_eq!(size(caption), tokens(&before)["type_scale"]["caption"].as_f64().unwrap());
    let twice = json!({"title":"図","pattern":{"id":"focus/image-caption"},"slots":{"image":captioned,"caption":{"kind":"label","text":"もう一つの説明"}}});
    assert!(compose(&before, &twice).unwrap_err().contains("two captions"));
}

#[test]
fn an_icon_stands_at_the_head_of_its_card_and_is_a_decoration_without_a_description() {
    let icon = picture(48, 48, image::ImageFormat::Png);
    let with = |label: &str, detail: &str, alt: Option<&str>| {
        let mut picture = json!({"base64":icon,"mime_type":"image/png"});
        if let Some(alt) = alt { picture["alt"] = json!(alt); }
        json!({"kind":"cards","items":[{"label":label,"detail":detail,"icon":picture}]})
    };
    for preset in DESIGNS {
        let before = document(preset);
        let spec = json!({"title":"三つの柱","pattern":{"id":"columns/3"},"slots":{"column-1":with("明確さ", "1枚に1つのメッセージを置く。", None),"column-2":with("根拠", "数値に出典を付ける。", Some("虫めがね")),"column-3":card("行動", "期限で締めくくる。")}});
        let result = compose(&before, &spec).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
        let composed = slide(&result);
        let (disc, drawing, cell) = (frame(element(composed, "c-column-1-icon-disc")), frame(element(composed, "c-column-1-icon")), frame(element(composed, "c-column-1")));
        assert!(disc[2] == disc[3] && disc[2] >= 44.0, "{preset:?}: {disc:?}");
        assert!(drawing[0] > disc[0] && drawing[1] > disc[1] && drawing[0] + drawing[2] < disc[0] + disc[2], "{preset:?}");
        assert!(disc[1] + disc[3] <= words(composed, "c-column-1")[1], "{preset:?}: the icon stands above the words");
        assert!(element(composed, "c-column-1")["type"] == "text" || disc[1] >= cell[1] && disc[1] + disc[3] < cell[1] + cell[3], "{preset:?}: the icon stands in its card");
        assert_eq!(frame(element(composed, "c-column-2-icon-disc"))[1], disc[1], "{preset:?}: icons share a line");
        // The third card has none, and its words still start where those of its neighbors do.
        assert!(missing(composed, "c-column-3-icon"));
        let start = |id: &str| (words(composed, id)[1], element(composed, id)["format"]["padding"]["left"].clone());
        assert_eq!(start("c-column-3"), start("c-column-1"), "{preset:?}");
        let accessibility = &composed["review"]["accessibility"];
        assert_eq!(accessibility["c-column-1-icon"]["decorative"], true, "{preset:?}");
        assert!(accessibility["c-column-2-icon"]["decorative"].is_null(), "{preset:?}");
        // Every decoration is listed once for a person to look at, and nothing else about it.
        let report = execute_request(json!({"op":"check_accessibility","document":result["document"]})).unwrap();
        let findings: Vec<&Value> = report["issues"].as_array().unwrap().iter().filter(|issue| issue["element_id"] == "c-column-1-icon" && issue["status"] != "manual_review").collect();
        assert!(findings.is_empty(), "{preset:?}: {findings:?}");
    }
    // A card without an icon is drawn as if there were none.
    let before = document(Some("trust"));
    let mut null = columns(SHORT);
    for column in ["column-1", "column-2", "column-3"] { null["slots"][column]["items"][0]["icon"] = Value::Null; }
    assert_eq!(slide(&compose(&before, &null).unwrap()), slide(&compose(&before, &columns(SHORT)).unwrap()));
    // The error says which card has the unusable picture.
    let mut broken = columns(SHORT);
    broken["slots"]["column-2"]["items"][0]["icon"] = json!({"base64":"bm90IGEgcGljdHVyZQ==","mime_type":"image/png"});
    let error = compose(&before, &broken).unwrap_err();
    assert!(error.contains("icon of column-2: items[0]"), "{error}");
    let stacked = json!({"title":"Blocks","blocks":[with("Label", "Detail", None)]});
    assert!(compose(&before, &stacked).unwrap_err().contains("require a pattern"));
}

#[test]
fn an_icon_stands_beside_the_words_of_a_flat_card_and_above_those_of_a_numbered_step() {
    let icon = json!({"base64":picture(48, 48, image::ImageFormat::Png),"mime_type":"image/png"});
    let card = |label: &str, detail: &str| json!({"kind":"cards","items":[{"label":label,"detail":detail,"icon":icon}]});
    let chart = json!({"kind":"chart","chart":{"kind":"column","categories":["Q1","Q2","Q3"],"series":[{"name":"件数","values":[3,5,4]}]}});
    for preset in DESIGNS {
        let before = document(preset);
        let result = compose(&before, &json!({"title":"図と三つの要点","pattern":{"id":"compound/main-stack"},"slots":{"primary":chart,"insight-1":card("一つの場所", ""),"insight-2":card("部門の権限", ""),"insight-3":card("共通の名前", "")}})).unwrap();
        let ([left, _], [x, _, side, _]) = (words(slide(&result), "c-insight-1"), frame(element(slide(&result), "c-insight-1-icon-disc")));
        assert!(left >= x + side, "{preset:?}: the words start at {left}, the icon ends at {}", x + side);
        // The same words in a column have room below the icon.
        let result = compose(&before, &json!({"title":"三つの要点","pattern":{"id":"columns/3"},"slots":{"column-1":card("一つの場所", ""),"column-2":card("部門の権限", ""),"column-3":card("共通の名前", "")}})).unwrap();
        assert!(words(slide(&result), "c-column-1")[1] >= bottom(element(slide(&result), "c-column-1-icon-disc")), "{preset:?}: the icon of a column");

        // The number of a step stands at the other end of the line of its icon, and a long label would run into it.
        let result = compose(&before, &json!({"title":"二つの段階","pattern":{"id":"sequence/steps-h","count":2},"slots":{"step-1":card("保管先と権限を棚卸しして一覧にまとめる", "四つの保管先を順に調べる。"),"step-2":card("一つにまとめる", "部門ごとに移す。")}})).unwrap();
        let ([left, top], disc) = (words(slide(&result), "c-step-1"), element(slide(&result), "c-step-1-icon-disc"));
        assert!(top >= bottom(element(slide(&result), "c-step-1-number")), "{preset:?}: the number of a step");
        // A number on the head of the card leaves the line of the icon to the words.
        let ([x, _, side, _], crowned) = (frame(disc), !missing(slide(&result), "c-step-1-head"));
        assert!(top >= bottom(disc) || crowned && left >= x + side, "{preset:?}: the icon of a step");
    }
}

#[test]
fn a_metric_keeps_its_value_large_and_its_icon_beside_it() {
    let icon = json!({"base64":picture(48, 48, image::ImageFormat::Png),"mime_type":"image/png"});
    let metric = |value: &str, label: &str| json!({"kind":"metric","value":value,"label":label,"icon":icon});
    for preset in DESIGNS {
        let before = document(preset);
        let scale = tokens(&before)["type_scale"].clone();
        let result = compose(&before, &json!({"title":"主要な指標","pattern":{"id":"grid/2x2"},"slots":{"cell-1-1":metric("42%", "利用率"),"cell-1-2":metric("1.8倍", "処理件数"),"cell-2-1":metric("120件", "問い合わせ"),"cell-2-2":metric("4.6", "満足度")}})).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
        let composed = slide(&result);
        let values = ["1-1", "1-2", "2-1", "2-2"].map(|cell| size(element(composed, &format!("c-cell-{cell}-value"))));
        assert!(values.iter().all(|value| *value == values[0]), "{preset:?}: metrics of one slide share a size: {values:?}");
        assert!(values[0] >= scale["metric"].as_f64().unwrap() * 0.6, "{preset:?}: {values:?}");
        let (value, label, disc) = (frame(element(composed, "c-cell-1-1-value")), frame(element(composed, "c-cell-1-1-label")), frame(element(composed, "c-cell-1-1-icon-disc")));
        assert!(label[1] - (value[1] + value[3]) <= 12.0, "{preset:?}: the label is close to its value");
        assert!(disc[1] + disc[3] <= value[1] + value[3] || disc[1] >= value[1] + value[3], "{preset:?}: the icon is not between value and label");
    }
    // Five narrow tiles: a label on one line is read faster than a slightly larger one on two.
    let metric = |value: &str, label: &str| json!({"kind":"metric","value":value,"label":label});
    let slots = json!({"item-1":metric("42%", "検索時間の短縮"),"item-2":metric("3.8", "満足度（5点満点）"),"item-3":metric("120", "月間の問い合わせ"),"item-4":metric("906", "利用者数"),"item-5":metric("72%", "検索の成功率")});
    for preset in DESIGNS {
        let result = compose(&document(preset), &json!({"title":"主要な指標","pattern":{"id":"columns/5-compact"},"slots":slots})).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
        let label = element(slide(&result), "c-item-2-label");
        // A label on the accent color has some of that above and below it.
        let around = if label["type"] == "shape" { 32.0 } else { 0.0 };
        assert!(frame(label)[3] < size(label) * 1.6 + around, "{preset:?}: {label}");
    }
}

/// The numbers of one design are larger than those of the others, but none among several is larger than one alone. All of them grow with the page.
#[test]
fn numbers_beside_each_other_are_not_larger_than_one_alone() {
    let metric = |value: &str| json!({"kind":"metric","value":value,"label":"Requests"});
    let several = json!({"title":"Three numbers","pattern":{"id":"columns/3"},"slots":{"column-1":metric("7"),"column-2":metric("8"),"column-3":metric("9")}});
    let alone = json!({"title":"One number","pattern":{"id":"focus/kpi-hero"},"slots":{"metric":metric("7"),"context":text(&["All requests of the year."]),"evidence":text(&["The others needed a second person."])}});
    let start = document(Some("dynamic"));
    let [usual, large] = [[1280, 720], [1920, 1080]].map(|[width, height]| {
        let there = execute_request(json!({"op":"resize_canvas","document":start,"expected_revision":start["revision"],"width":width,"height":height,"mode":"scale"})).unwrap()["document"].clone();
        [(&several, "c-column-1-value"), (&alone, "c-metric-value")].map(|(spec, id)| {
            let result = compose(&there, spec).unwrap();
            let value = element(slide(&result), id);
            // A frame says at most 120 px, so larger letters say their size themselves.
            value["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64().unwrap_or(size(value))
        })
    });
    assert!(usual == [120.0; 2] && large[0] > usual[0] && large[0] <= large[1], "{usual:?} and {large:?}");
}

#[test]
fn a_long_value_in_a_narrow_tile_leaves_the_numbers_beside_it_their_size() {
    let metric = |value: &str, label: &str, detail: &str| json!({"kind":"metric","value":value,"label":label,"detail":detail});
    let slots = |last: Value| json!({"column-1":metric("4,567円", "一件あたりの費用", ""),"column-2":metric("98.7%", "期限までの回答", ""),"column-3":metric("345件", "問い合わせ", ""),"column-4":last});
    let long = metric("二〇二六年四月から", "始める時期", "最初の三か月は、総務部門の問い合わせだけを受け付ける。");
    for preset in DESIGNS {
        let before = document(preset);
        let composed = |last: Value| compose(&before, &json!({"title":"主要な指標","pattern":{"id":"columns/4"},"slots":slots(last)})).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
        let values = |deck: &Value| [1, 2, 3, 4].map(|column| size(element(&deck["slides"][0], &format!("c-column-{column}-value"))));
        let result = composed(long.clone());
        let deck = &result["document"]["deck"];
        let sizes = values(deck);
        assert!(sizes[0] >= tokens(&before)["type_scale"]["metric"].as_f64().unwrap() * 0.6 && sizes[1..3] == [sizes[0]; 2] && sizes[3] < sizes[0], "{preset:?}: {sizes:?}");
        // All of them are on one line, and the smaller one stands on the line of the others.
        let measured = execute_request(json!({"op":"measure_layout","deck":deck})).unwrap();
        let ends = [1, 4].map(|column| {
            let id = format!("c-column-{column}-value");
            let text = measured["measurements"].as_array().unwrap().iter().find(|text| text["element_id"] == id.as_str()).unwrap();
            assert_eq!((&text["lines"], &text["overflow"]), (&json!(1), &json!(false)), "{preset:?}: {text}");
            bottom(element(slide(&result), &id)) - size(element(slide(&result), &id)) * 0.2
        });
        assert!((ends[0] - ends[1]).abs() < 2.0, "{preset:?}: {ends:?}");
        let labels = [1, 2, 3, 4].map(|column| frame(element(slide(&result), &format!("c-column-{column}-label")))[1]);
        assert_eq!(labels, [labels[0]; 4], "{preset:?}");
        // Another design leaves the numbers large as well.
        for other in ["public", "dynamic", "luxury"] {
            let changed = execute_request(json!({"op":"apply_design_preset","deck":deck,"preset_id":other})).unwrap();
            let sizes = values(&changed);
            assert!(sizes[1..3] == [sizes[0]; 2] && sizes[3] < sizes[0] * 0.8, "{preset:?} to {other}: {sizes:?}");
        }
    }
}

#[test]
fn dashboards_headed_visuals_profiles_logos_and_larger_grids_are_set_in_every_design() {
    let label = |text: &str| json!({"kind":"label","text":text});
    let metric = |value: &str, label: &str| json!({"kind":"metric","value":value,"label":label});
    let chart = |kind: &str, values: [f64; 4]| json!({"kind":"chart","chart":{"kind":kind,"categories":["4月","5月","6月","7月"],"series":[{"name":"件数","values":values,"color":"@accent1"}]}});
    let photo = |width, height| json!({"kind":"image","base64":picture(width, height, image::ImageFormat::Png),"mime_type":"image/png","alt":"見本"});
    let profile = |name: &str, work: &str| json!({"kind":"text","paragraphs":[{"runs":[{"text":name,"style":{"bold":true}}]},{"runs":[{"text":work}]}]});
    let cells = |rows: usize, columns: usize, detail: &str| (0..rows * columns).map(|index| (format!("cell-{}-{}", index / columns + 1, index % columns + 1), card("受付の窓口", detail))).collect::<serde_json::Map<_, _>>();
    for preset in DESIGNS {
        let before = document(preset);
        let set = |title: &str, pattern: Value, slots: Value| {
            let result = compose(&before, &json!({"title":title,"pattern":pattern,"slots":slots})).unwrap_or_else(|error| panic!("{preset:?} {pattern}: {error}"));
            let measured = execute_request(json!({"op":"measure_layout","deck":result["document"]["deck"]})).unwrap();
            assert!(measured["measurements"].as_array().unwrap().iter().all(|text| text["overflow"] == false), "{preset:?} {pattern}: {measured}");
            let checked = execute_request(json!({"op":"preflight_presentation","document":result["document"]})).unwrap();
            assert!(checked["findings"].as_array().unwrap().iter().all(|finding| finding["severity"] != "error"), "{preset:?} {pattern}: {}", checked["findings"]);
            result
        };
        // The headings of the charts stand on one line, each above its own chart, and look like headings.
        let result = set("上期の対応の状況", json!({"id":"compound/dashboard","count":3}), json!({"metric-1":metric("1,280件", "受け付けた件数"),"metric-2":metric("8分", "対応時間"),"metric-3":metric("92%", "当日中の回答"),
            "heading-1":label("月ごとの受付件数"),"chart-1":chart("column", [180.0, 196.0, 210.0, 224.0]),"heading-2":label("対応時間（分）"),"chart-2":chart("line", [12.0, 11.0, 9.0, 8.0])}));
        let headed = |result: &Value, visuals: [&str; 2]| {
            let (names, charts) = ([1, 2].map(|index| element(slide(result), &format!("c-heading-{index}")).clone()), visuals.map(|id| frame(element(slide(result), id))));
            assert_eq!(frame(&names[0])[1], frame(&names[1])[1], "{preset:?}");
            assert_eq!((charts[0][1], charts[0][3]), (charts[1][1], charts[1][3]), "{preset:?}");
            for (name, chart) in names.iter().zip(charts) { assert!(bottom(name) <= chart[1] && frame(name)[0] >= chart[0] - 1.0 && frame(name)[0] < chart[0] + chart[2] * 0.2, "{preset:?}: {name} {chart:?}"); }
            if preset.is_some() { assert!(names.iter().all(|name| name["bold"] == true && size(name) >= tokens(&before)["type_scale"]["body"].as_f64().unwrap()), "{preset:?}: {names:?}"); }
        };
        headed(&result, ["c-chart-1", "c-chart-2"]);
        assert!(bottom(element(slide(&result), "c-metric-1-value")) < frame(element(slide(&result), "c-heading-1"))[1], "{preset:?}");
        for count in [2, 3] {
            let slots: serde_json::Map<_, _> = (1..=count).flat_map(|index| [(format!("heading-{index}"), label("月ごとの受付件数")), (format!("visual-{index}"), chart("column", [180.0, 196.0, 210.0, 224.0]))]).collect();
            headed(&set("件数と時間", json!({"id":"compare/visuals","count":count}), Value::Object(slots)), ["c-visual-1", "c-visual-2"]);
        }
        // A picture stands beside the words about it.
        let people = ["1-1", "1-2", "2-1", "2-2"].iter().flat_map(|end| [(format!("image-{end}"), photo(240, 300)), (format!("profile-{end}"), profile("山田 花子", "問い合わせ窓口の運用と、対応状況の集計を受け持つ。"))]).collect::<serde_json::Map<_, _>>();
        let result = set("取り組みを進める四人", json!({"id":"media/profiles"}), Value::Object(people));
        for end in ["1-1", "1-2", "2-1", "2-2"] {
            let (image, words) = (frame(element(slide(&result), &format!("c-image-{end}"))), frame(element(slide(&result), &format!("c-profile-{end}"))));
            assert!(image[0] + image[2] < words[0] && words[1] >= image[1] - 0.01 && words[1] + words[3] <= image[1] + image[3] + 40.0, "{preset:?} {end}: {image:?} {words:?}");
        }
        // The last places of a wall of logos may stay empty.
        let logos = ["1-1", "1-2", "1-3", "1-4", "2-1", "2-2"].iter().map(|end| (format!("logo-{end}"), photo(300, 120))).collect::<serde_json::Map<_, _>>();
        let result = set("導入した部門", json!({"id":"media/logos"}), Value::Object(logos));
        assert_eq!(elements(slide(&result)).iter().filter(|element| element["type"] == "picture").count(), 6, "{preset:?}");
        // The heads of the cards and the large title of one design leave room for one line.
        let explained = if preset == Some("dynamic") { "過去の回答から下書きを作る。" } else { "過去の回答と規程から下書きを作り、担当者が確かめてから送る。" };
        for (pattern, rows, columns, detail) in [("grid/2x3", 3, 2, explained), ("grid/3x3", 3, 3, "備品と会議室")] {
            let result = set("対象にする窓口", json!({"id":pattern}), Value::Object(cells(rows, columns, detail)));
            let frames: Vec<_> = (0..rows * columns).map(|index| frame(element(slide(&result), &format!("c-cell-{}-{}", index / columns + 1, index % columns + 1)))).collect();
            assert!(frames.iter().all(|other| (other[2] - frames[0][2]).abs() <= 1.0 && (other[3] - frames[0][3]).abs() <= 1.0), "{preset:?} {pattern}: {frames:?}");
        }
    }
}

#[test]
fn stacks_beside_each_other_stay_in_line_when_one_of_them_has_a_longer_text() {
    type Slots = serde_json::Map<String, Value>;
    let label = |text: &str| json!({"kind":"label","text":text});
    let chart = json!({"kind":"chart","chart":{"kind":"column","categories":["4月","5月","6月"],"series":[{"name":"件数","values":[20, 40, 30],"color":"@accent1"}]}});
    let photo = json!({"kind":"image","base64":picture(480, 320, image::ImageFormat::Png),"mime_type":"image/png","alt":"見本"});
    let names = ["件数", "六月までの問い合わせの件数と前の年の同じ月との比較", "費用"];
    let steps = [("画面を開く", "案内のメールにあるリンクを使う。"), ("内容を入力する", "期間と理由を入力し、必要な書類を添付してから、上長の名前を選んで送る。"), ("結果を待つ", "承認されるとメールが届く。")];
    let row = |role: &str, count: usize, content: &dyn Fn(usize) -> Value| (0..count).map(|index| (format!("{role}-{}", index + 1), content(index))).collect::<Slots>();
    let visuals = |role: &str, count: usize, visual: &Value| row(role, count, &|_| visual.clone());
    let metrics = row("metric", 3, &|index| { let (value, name) = [("12件", "障害"), ("4.8%", "解約率"), ("1,240", "問い合わせ")][index]; json!({"kind":"metric","value":value,"label":name}) });
    let pages: [(&str, [&str; 2], usize, Vec<Slots>); 4] = [
        ("compare/visuals", ["heading", "visual"], 3, vec![row("heading", 3, &|index| label(names[index])), visuals("visual", 3, &chart)]),
        ("media/gallery-3", ["caption", "image"], 3, vec![row("caption", 3, &|index| label(names[index])), visuals("image", 3, &photo)]),
        ("media/image-steps", ["step", "image"], 3, vec![row("step", 3, &|index| card(steps[index].0, steps[index].1)), visuals("image", 3, &photo)]),
        ("compound/dashboard", ["heading", "chart"], 2, vec![metrics, row("heading", 2, &|index| label(["件数", "六月までの問い合わせの件数と、前の年の同じ月と比べた増え方"][index])), visuals("chart", 2, &chart)]),
    ];
    for preset in DESIGNS {
        for (pattern, roles, count, slots) in &pages {
            let slots: Slots = slots.iter().flatten().map(|(slot, content)| (slot.clone(), content.clone())).collect();
            let result = compose(&document(preset), &json!({"title":"上期の対応の状況","pattern":{"id":pattern,"count":3},"slots":slots})).unwrap_or_else(|error| panic!("{preset:?} {pattern}: {error}"));
            let measured = execute_request(json!({"op":"measure_layout","deck":result["document"]["deck"]})).unwrap();
            let lines = |index: usize| measured["measurements"].as_array().unwrap().iter().find(|text| text["element_id"] == format!("c-{}-{index}", roles[0]).as_str()).unwrap()["lines"].as_u64().unwrap();
            assert!(lines(2) > lines(1), "{preset:?} {pattern}");
            for role in roles {
                let frames: Vec<_> = (1..=*count).map(|index| { let [_, y, _, height] = frame(element(slide(&result), &format!("c-{role}-{index}"))); [y, height] }).collect();
                // The columns are whole pixels wide, not all of them the same, and the height of a picture goes by its width.
                assert!(frames.iter().all(|other| other.iter().zip(frames[0]).all(|(one, other)| (one - other).abs() < 1.0)), "{preset:?} {pattern} {role}: {frames:?}");
            }
        }
    }
}

#[test]
fn the_words_around_a_number_are_smaller_than_the_number() {
    let metric = |value: &str, label: &str| json!({"kind":"metric","value":value,"label":label});
    for preset in DESIGNS {
        let before = document(preset);
        let body = tokens(&before)["type_scale"]["body"].as_f64().unwrap();
        let result = compose(&before, &json!({"title":"見込まれる効果","pattern":{"id":"split/1-1"},"slots":{"left":metric("年約 45,900 時間", "発注の作業時間"),"right":metric("対応済み", "問い合わせの状況")}})).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
        let value = element(slide(&result), "c-left-value");
        let parts: Vec<(&str, f64)> = value["format"]["paragraphs"][0]["runs"].as_array().unwrap().iter().map(|run| (run["text"].as_str().unwrap(), run["style"]["font_size"].as_f64().unwrap_or(size(value)))).collect();
        assert_eq!((parts.iter().map(|(text, _)| *text).collect::<Vec<_>>(), &value["text"]), (vec!["年約 ", "45,900", " 時間"], &json!("年約 45,900 時間")), "{preset:?}");
        assert!(parts[0].1 == parts[2].1 && (body..=parts[1].1 * 0.7).contains(&parts[0].1), "{preset:?}: {parts:?}");
        assert!(fill(&result, "c-left-value") <= 1.0, "{preset:?}");
        // A value without a number is one text.
        assert_eq!(element(slide(&result), "c-right-value")["format"]["paragraphs"][0]["runs"].as_array().unwrap().len(), 1, "{preset:?}");
    }
}

#[test]
fn an_emphasis_has_the_accent_and_the_corners_of_its_design() {
    let corners = |element: &Value| element["visual"]["adjustments"][0]["value"].as_f64().map_or(0.0, |value| (value * frame(element)[3] / 100_000.0).round());
    for preset in DESIGNS {
        let base = document(preset);
        // Beside a green first accent a sentence in the red second one looks like a warning.
        let (accent, radius) = if preset.is_some() { ("@accent1", tokens(&base)["card"]["radius"].as_f64().unwrap()) } else { ("@accent2", 0.0) };
        let composed = |style: &str, profile: Option<&str>| {
            let mut spec = columns(SHORT);
            spec["pattern"]["message_band"] = json!(true);
            spec["slots"]["message"] = json!({"kind":"emphasis","emphasis":{"style":style},"paragraphs":[{"runs":[{"text":"来月から始める。"}]}]});
            if let Some(profile) = profile { spec["component_profile"] = json!(profile); }
            compose(&base, &spec).unwrap_or_else(|error| panic!("{preset:?} {style}: {error}"))
        };
        for style in ["auto", "closing", "inline"] {
            let result = composed(style, None);
            if preset.is_some() { assert_eq!(element(slide(&result), "c-message")["format"]["paragraphs"][0]["runs"][0]["style"]["color"], accent, "{preset:?} {style}"); }
            if style == "closing" { assert_eq!(element(slide(&result), "c-message-separator")["fill"], accent, "{preset:?}"); }
        }
        for (style, stroke) in [("outline", accent), ("tint", accent), ("solid", "@dk1")] {
            let result = composed(style, None);
            let surface = element(slide(&result), "c-message-surface");
            assert_eq!((&surface["stroke"], corners(surface)), (&json!(stroke), radius.min(frame(surface)[3] / 2.0).round()), "{preset:?} {style}");
        }
        let (ruled, framed) = (composed("closing", Some("technical_briefing")), composed("outline", Some("technical_briefing")));
        assert_eq!(element(slide(&ruled), "c-message-separator")["fill"], "@accent2", "{preset:?}: the profile has colors of its own");
        let surface = element(slide(&framed), "c-message-surface");
        assert_eq!((&surface["stroke"], corners(surface)), (&json!("@accent2"), 0.0), "{preset:?}");
    }
}

#[test]
fn a_message_keeps_its_distance_from_the_edge_of_its_band_on_a_full_slide() {
    let metric = |value: &str, label: &str, detail: &str| json!({"kind":"metric","value":value,"label":label,"detail":detail});
    let slots = json!({"cell-1-1":metric("4.8 %", "欠品率", "社内の目標は 2 %"),"cell-1-2":metric("売上の 2.9 %", "廃棄", ""),"cell-2-1":metric("月 130 件", "発注の誤り", ""),
        "cell-2-2":metric("年約 45,900 時間", "発注の作業時間", "42 店舗、1 店舗あたり週 21 時間"),
        "message":{"kind":"callout","text":"原因は、担当者の経験への依存、天気や催事の情報が届かないこと、棚卸しが月 1 回で在庫の数が合わないことです。"}});
    for preset in DESIGNS {
        let result = compose(&document(preset), &json!({"title":"発注の手作業が生む損失","pattern":{"id":"grid/2x2","message_band":true},"slots":slots})).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
        let report = execute_request(json!({"op":"preflight_presentation","document":result["document"],"options":{"page_indices":[0]}})).unwrap();
        assert!(report["findings"].as_array().unwrap().iter().all(|finding| finding["code"] != "CONTAINER_PADDING"), "{preset:?}: {}", report["findings"]);
    }
}

/// The lines that a text was given, each with whether it goes on behind a line break.
fn lines(element: &Value) -> Vec<(String, bool)> {
    element["format"]["paragraphs"].as_array().unwrap().iter().map(|paragraph| (paragraph["runs"].as_array().unwrap().iter().map(|run| run["text"].as_str().unwrap()).collect(), paragraph["continued"] == true)).collect()
}

#[test]
fn a_name_on_a_card_ends_its_lines_where_a_reader_pauses() {
    // In a narrow card the first name ends its first line in front of a particle at best, and the second one inside a word.
    let names = ["会社のツールだけを使う", "企画のアイデア出し", "表計算の式やコードの下書き", "入れてよい情報を確かめる"];
    let mut broken = 0;
    for preset in DESIGNS {
        for detail in ["", "手順は社内の案内にあります。"] {
            let slots: serde_json::Map<String, Value> = names.iter().enumerate().map(|(index, name)| (format!("column-{}", index + 1), card(name, detail))).collect();
            let result = compose(&document(preset), &json!({"title":"使うときの約束","pattern":{"id":"columns/4"},"slots":slots})).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
            let report = execute_request(json!({"op":"preflight_presentation","document":result["document"],"options":{"page_indices":[0]}})).unwrap();
            assert!(report["design_advice"].as_array().unwrap().iter().all(|piece| piece["code"] != "LINE_ENDS"), "{preset:?} {detail:?}: {}", report["design_advice"]);
            for (index, name) in names.iter().enumerate() {
                let (id, head) = (format!("c-column-{}", index + 1), format!("c-column-{}-head", index + 1));
                let lines = lines(element(slide(&result), if missing(slide(&result), &head) { &id } else { &head }));
                // The name stays one paragraph, whatever its lines.
                let own = 1 + lines.iter().skip(1).take_while(|(_, continued)| *continued).count();
                assert_eq!(lines[..own].iter().map(|(text, _)| text.as_str()).collect::<String>(), *name, "{preset:?} {detail:?}");
                // So does the sentence below it.
                assert_eq!(lines[own..].iter().filter(|(_, continued)| !continued).count(), usize::from(!detail.is_empty() && missing(slide(&result), &head)), "{preset:?} {detail:?}: {lines:?}");
                broken += own - 1;
            }
        }
    }
    assert!(broken > 8, "{broken}");
}

#[test]
fn a_short_sentence_below_a_name_ends_its_lines_at_a_pause() {
    // The name keeps the frame from getting so narrow that "120人が" stands on a line of its own.
    let details = ["9月10日\n営業と開発を候補とする。", "9月17日\n初年度は2,700万円まで。", "9月24日", "11月4日\n120人が参加する。"];
    let slots = json!({"message":{"kind":"statement","text":"決めていただきたいこと"},"action-1":card("試す部門を決める", details[0]),"action-2":card("上限を決める", details[1]),
        "action-3":card("責任者を決める", details[2]),"action-4":card("試行を始める", details[3])});
    for preset in DESIGNS {
        let made = compose(&document(preset), &json!({"title":"次の一手","pattern":{"id":"structure/closing"},"slots":slots})).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
        let report = execute_request(json!({"op":"preflight_presentation","document":made["document"],"options":{"page_indices":[0]}})).unwrap();
        let ends: Vec<&Value> = report["design_advice"].as_array().unwrap().iter().filter(|piece| piece["code"] == "LINE_ENDS").collect();
        assert!(ends.is_empty(), "{preset:?}: {ends:?}");
        for (index, detail) in details.iter().enumerate() {
            let words = element(slide(&made), &format!("c-action-{}", index + 1))["text"].as_str().unwrap().replace('\n', "");
            assert!(words.ends_with(&detail.replace('\n', "")), "{preset:?}: {words}");
        }
    }
}

#[test]
fn names_alone_are_large_tiles_and_five_of_them_stand_in_two_rows() {
    for preset in DESIGNS {
        let before = document(preset);
        let body = tokens(&before)["type_scale"]["body"].as_f64().unwrap();
        let composed = |pattern: &str, names: &[(&str, &str)]| {
            let slots: serde_json::Map<String, Value> = names.iter().map(|(slot, name)| ((*slot).to_owned(), card(name, ""))).collect();
            slide(&compose(&before, &json!({"title":"使うときの約束","pattern":{"id":pattern},"slots":slots})).unwrap_or_else(|error| panic!("{preset:?} {pattern}: {error}"))).clone()
        };
        let two = composed("split/1-1", &[("left", "会社のツールだけを使う"), ("right", "入れてはいけない情報を入れない")]);
        let [left, right] = ["c-left", "c-right"].map(|id| element(&two, id));
        assert!([left, right].iter().all(|card| card["format"]["alignment"] == "center" && size(card) > body && size(card) == size(left)), "{preset:?}: {left} {right}");
        // Where they have no area of their own, the line between them is as high as the tiles of the other designs.
        let tile = if missing(&two, "c-divider-1") { left } else { element(&two, "c-divider-1") };
        assert!(frame(tile)[3] >= 200.0 && frame(left)[3] == frame(right)[3], "{preset:?}: {:?} {:?}", frame(tile), frame(left));
        // A sentence is read from its left edge.
        let sentence = composed("split/1-1", &[("left", "個人で契約したサービスには、仕事の情報を入れないようにします"), ("right", "会社のツールだけを使う")]);
        assert_eq!(element(&sentence, "c-left")["format"]["alignment"], "left", "{preset:?}");
        let five = composed("grid/3x2", &[("cell-1-1", "文章の下書き"), ("cell-1-2", "議事録の要約"), ("cell-1-3", "翻訳"), ("cell-2-1", "企画のアイデア出し"), ("cell-2-2", "表計算の式やコードの下書き")]);
        let [first, third, fourth, fifth] = ["1-1", "1-3", "2-1", "2-2"].map(|cell| frame(element(&five, &format!("c-cell-{cell}"))));
        let (before, behind) = (fourth[0] - first[0], third[0] + third[2] - fifth[0] - fifth[2]);
        assert!(before > 100.0 && (before - behind).abs() <= 2.0 && fourth[1] == fifth[1] && fourth[1] > first[1], "{preset:?}: {before} {behind}");
        // Six fill their rows, and cards with an explanation keep the places of the pattern.
        let read = compose(&document(preset), &json!({"title":"使い道","pattern":{"id":"grid/3x2"},"slots":{"cell-1-1":card("下書き", "文章の案を作る。"),"cell-1-2":card("要約", "会議の記録を短くする。"),"cell-1-3":card("翻訳", "英語の資料を読む。"),"cell-2-1":card("案出し", "企画の案を広げる。"),"cell-2-2":card("表計算", "式の案を出す。")}})).unwrap();
        assert_eq!(frame(element(slide(&read), "c-cell-2-1"))[0], frame(element(slide(&read), "c-cell-1-1"))[0], "{preset:?}");
    }
}


/// Where the nodes of a composed diagram stand on the slide: the top and the bottom of each, by its ID.
fn nodes(slide: &Value) -> Vec<(String, [f64; 2])> {
    let graph = elements(slide).iter().find(|element| element["type"] == "group").unwrap();
    let ([_, y, _, height], view) = (frame(graph), graph["view_height"].as_f64().unwrap());
    let scale = |value: f64| y + value * height / view;
    graph["children"].as_array().unwrap().iter().filter(|child| child["type"] == "shape" && child["text"].as_str().is_some_and(|text| !text.is_empty()))
        .map(|child| { let [_, top, _, tall] = frame(child); (child["text"].as_str().unwrap().replace('\n', ""), [scale(top), scale(top + tall)]) }).collect()
}

/// The name of a lane belongs to the row of boxes beside it. All names of a slide have one size, which gets smaller before a word is divided and
/// where a row is too low for a name.
#[test]
fn the_names_of_lanes_are_whole_and_stand_beside_their_rows() {
    let words: [&[&str]; 5] = [&["情報", "システム", "部門"], &["申請する", "部門"], &["ナレッジ", "管理", "事務局", "（全社版）"], &["経理部"], &["監査室"]];
    let lanes = words.map(|words| words.concat());
    let rows = [["申請", "回答"], ["確認", "設定"], ["利用開始", "評価"], ["記録", "見直し"], ["点検", "報告"]];
    for preset in DESIGNS {
        for (count, band) in [(3, false), (4, false), (5, false), (3, true), (4, true)] {
            let nodes_of = |rows: &[[&str; 2]]| rows.iter().flatten().enumerate().map(|(index, label)| json!({"id":format!("n{index}"),"label":label})).collect::<Vec<_>>();
            let edges: Vec<Value> = (0..count).map(|row| json!({"id":format!("e{row}"),"source":format!("n{}", row * 2),"target":format!("n{}", row * 2 + 1)})).collect();
            let mut slots: serde_json::Map<String, Value> = lanes[..count].iter().enumerate().map(|(index, name)| (format!("lane-{}", index + 1), json!({"kind":"label","text":name}))).collect();
            slots.insert("canvas".into(), json!({"kind":"graph","input":{"version":1,"title":"利用の流れ","show_title":count < 5,"columns":2,"nodes":nodes_of(&rows[..count]),"edges":edges}}));
            if band { slots.insert("message".into(), text(&["申請から三営業日で使い始められる"])); }
            let at = format!("{preset:?} {count} {band}");
            let result = compose(&document(preset), &json!({"title":"申請から利用開始までの流れ","pattern":{"id":"sequence/swimlane","count":count,"message_band":band},"slots":slots})).unwrap_or_else(|error| panic!("{at}: {error}"));
            let slide = slide(&result);
            let nodes = nodes(slide);
            let measured = execute_request(json!({"op":"measure_layout","deck":result["document"]["deck"]})).unwrap();
            let frames: Vec<[f64; 4]> = (1..=count).map(|lane| frame(element(slide, &format!("c-lane-{lane}")))).collect();
            // Rows that are too low for a long name even in the smallest size leave it a little more room than the others.
            let near = if frames.iter().all(|frame| frame[3] == frames[0][3]) { 1.0 } else { 10.0 };
            assert!(near == 1.0 || band || count == 5, "{at}: {frames:?}");
            assert!(frames.windows(2).all(|pair| pair[1][1] - pair[0][1] - pair[0][3] >= 8.0), "{at}: {frames:?}");
            let mut sizes = Vec::new();
            for (index, name) in lanes[..count].iter().enumerate() {
                let lane = element(slide, &format!("c-lane-{}", index + 1));
                let set = lane["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64().unwrap_or(size(lane));
                let written: Vec<String> = if lane["format"]["paragraphs"].as_array().is_some_and(|paragraphs| !paragraphs.is_empty()) { lines(lane).into_iter().map(|(text, _)| text).collect() } else { vec![lane["text"].as_str().unwrap().to_owned()] };
                // Some lines end by a break and others by the right margin. Every character is as wide as the text is high.
                let margin = |side: &str| lane["format"]["padding"][side].as_f64().unwrap_or(0.0);
                let most = ((lane["width"].as_f64().unwrap() - margin("left") - margin("right")) / set + 1e-6).floor() as usize;
                let own: Vec<String> = written.iter().flat_map(|line| line.chars().collect::<Vec<_>>().chunks(most).map(|line| line.iter().collect::<String>()).collect::<Vec<_>>()).collect();
                assert_eq!(own.concat(), *name, "{at}");
                // Every line begins with a word of the name.
                let starts = |parts: &[&str]| parts.iter().scan(0, |at, part| { *at += part.chars().count(); Some(*at) }).collect::<Vec<_>>();
                let (whole, set_on) = (starts(words[index]), starts(&own.iter().map(String::as_str).collect::<Vec<_>>()));
                assert!(set_on.iter().all(|end| whole.contains(end)), "{at}: {own:?}");
                let measured = measured["measurements"].as_array().unwrap().iter().find(|entry| entry["element_id"] == lane["id"]).unwrap().clone();
                assert_eq!((&measured["lines"], &measured["overflow"]), (&json!(own.len()), &json!(false)), "{at}: {name}");
                sizes.push(set);
                let [_, top, _, height] = frame(lane);
                for label in rows[index] {
                    let [from, to] = nodes.iter().find(|(text, _)| text == label).unwrap_or_else(|| panic!("{label}: {nodes:?}")).1;
                    assert!((top + height / 2.0 - (from + to) / 2.0).abs() <= near, "{at}: {name} at {top} + {height}, {label} from {from} to {to}");
                }
            }
            assert!(sizes.iter().all(|size| *size == sizes[0] && *size >= 16.0), "{at}: {sizes:?}");
        }
    }
}

/// On a larger page the column with the names of the lanes is wider, so that they stay on one line with the text of that page, and the number of a tile is larger.
#[test]
fn names_and_numbers_are_as_large_as_their_page() {
    let label = |text: &str| json!({"kind":"label","text":text});
    let lanes = json!({"title":"Who does what","pattern":{"id":"sequence/swimlane","count":3},"slots":{"lane-1":label("Operations"),"lane-2":label("Infrastructure"),"lane-3":label("Procurement"),"canvas":{"kind":"table","rows":[["Q1","Q2"],["Order","Check"],["Pay","Close"],["Plan","Send"]]}}});
    let hero = json!({"title":"One number","pattern":{"id":"focus/kpi-hero"},"slots":{"metric":{"kind":"metric","value":"94%","label":"Answered in time"},"context":text(&["All requests of the year."]),"evidence":text(&["The others needed a second person."])}});
    let largest = |element: &Value| element["format"]["paragraphs"].as_array().into_iter().flatten().flat_map(|paragraph| paragraph["runs"].as_array().unwrap()).filter_map(|run| run["style"]["font_size"].as_f64()).fold(size(element), f64::max);
    for preset in [None, Some("trust"), Some("luxury")] {
        let start = document(preset);
        let composed = |page: [u32; 2], spec: &Value| {
            let there = execute_request(json!({"op":"resize_canvas","document":start,"expected_revision":start["revision"],"width":page[0],"height":page[1],"mode":"scale"})).unwrap()["document"].clone();
            compose(&there, spec).unwrap_or_else(|error| panic!("{preset:?} {page:?}: {error}"))
        };
        let usual = [composed([1280, 720], &lanes), composed([1280, 720], &hero)];
        for (page, factor) in [([1920, 1080], 1.5), ([2560, 1440], 2.0), ([3840, 2160], 3.0)] {
            let name = format!("{preset:?} {page:?}");
            let [names, number] = [composed(page, &lanes), composed(page, &hero)];
            let measured = execute_request(json!({"op":"measure_layout","deck":names["document"]["deck"]})).unwrap();
            for lane in ["c-lane-1", "c-lane-2", "c-lane-3"] {
                let text = measured["measurements"].as_array().unwrap().iter().find(|text| text["element_id"] == lane).unwrap();
                assert_eq!((&text["lines"], &text["overflow"]), (&json!(1), &json!(false)), "{name}: {text}");
                let [there, here] = [&names, &usual[0]].map(|result| element(slide(result), lane));
                assert!((frame(there)[2] - frame(here)[2] * factor).abs() < 1.1 && largest(there) > largest(here) * factor - 2.1, "{name}: {there}");
            }
            let [there, here] = [&number, &usual[1]].map(|result| largest(element(slide(result), "c-metric-value")));
            assert!((there - here * factor).abs() < 2.1, "{name}: {there} for {here}");
        }
    }
}

/// The column with the names of the lanes is wider on a larger page as long as the table beside it has room. The longest cells that fit get all that they had before.
#[test]
fn the_names_of_lanes_leave_a_dense_table_its_room() {
    let start = document(None);
    let page = execute_request(json!({"op":"resize_canvas","document":start,"expected_revision":start["revision"],"width":1920,"height":1080,"mode":"scale"})).unwrap()["document"].clone();
    // With words of one letter every line of a cell gains some of them in a wider table, whatever the font.
    let words = "a o e n s ".repeat(20);
    let column = |length: usize| {
        let rows = vec![[words[..length].trim_end(); 2]; 12];
        let label = |text: &str| json!({"kind":"label","text":text});
        let made = compose(&page, &json!({"title":"Who does what","pattern":{"id":"sequence/swimlane","count":2},"slots":{"lane-1":label("Operations"),"lane-2":label("Finance"),"canvas":{"kind":"table","rows":rows}}}));
        made.ok().map(|result| frame(element(slide(&result), "c-lane-1"))[2])
    };
    let (mut fits, mut full) = (10, words.len());
    assert_eq!((column(fits), column(full)), (Some(240.0), None));
    while full - fits > 1 {
        let middle = (fits + full) / 2;
        if column(middle).is_some() { fits = middle; } else { full = middle; }
    }
    assert_eq!(column(fits), Some(160.0), "{fits} letters");
}

/// Names that are too tall for their lanes beside a table or a chart get smaller. Then the space beside them does, and at last they are captions without
/// an area. They stay whole all the time.
#[test]
fn names_that_are_too_tall_for_their_lanes_give_way_before_the_slide_is_refused() {
    let table = json!({"kind":"table","rows":[["Step","State"],["Request","open"],["Check","done"]]});
    let chart = json!({"kind":"chart","chart":{"kind":"column","categories":["Q1","Q2"],"series":[{"name":"Requests","values":[3,5],"color":"@accent1"}]}});
    let composed = |document: &Value, names: &[String], canvas: &Value| {
        let mut slots: serde_json::Map<String, Value> = names.iter().enumerate().map(|(lane, name)| (format!("lane-{}", lane + 1), json!({"kind":"label","text":name}))).collect();
        slots.insert("canvas".into(), canvas.clone());
        let result = compose(document, &json!({"title":"Who does what","pattern":{"id":"sequence/swimlane","count":names.len()},"slots":slots}))?;
        let lanes: Vec<Value> = (1..=names.len()).map(|lane| element(slide(&result), &format!("c-lane-{lane}")).clone()).collect();
        assert!(lanes.iter().all(|lane| fill(&result, lane["id"].as_str().unwrap()) <= 1.0), "{lanes:?}");
        assert!(lanes.windows(2).all(|pair| size(&pair[0]) == size(&pair[1]) && bottom(&pair[0]) + 15.0 <= frame(&pair[1])[1]), "{lanes:?}");
        Ok::<_, String>(lanes)
    };
    // So many lines are as high in one font as in another.
    let stack = |count: usize| vec!["Q"; count].join("\n");
    for preset in DESIGNS {
        let document = document(preset);
        let caption = tokens(&document)["type_scale"]["caption"].as_f64().unwrap();
        for canvas in [&table, &chart] {
            let [low, tall] = [1, if preset.is_none() { 6 } else { 4 }].map(|count| composed(&document, &vec![stack(count); 4], canvas).unwrap_or_else(|error| panic!("{preset:?} {count}: {error}")));
            assert!((caption..size(&low[0])).contains(&size(&tall[0])), "{preset:?}: {} and {}", low[0], tall[0]);
        }
    }
    let trust = document(Some("trust"));
    // Every character is as wide as the text is high, so three lines have no room for the usual space beside them.
    let close = composed(&trust, &vec!["会議".repeat(12); 5], &table).unwrap();
    let space = close[0]["format"]["padding"]["left"].as_f64().unwrap();
    assert!(close[0]["type"] == "shape" && space > 0.0 && space < 12.0, "{}", close[0]);
    // As bold letters these lines would fill an area from edge to edge.
    let plain = composed(&trust, &vec![stack(10); 2], &table).unwrap();
    assert!(plain[0]["type"] == "text" && plain[0]["bold"] == false && size(&plain[0]) == 18.0, "{}", plain[0]);
    assert!(composed(&trust, &vec![stack(11); 2], &table).unwrap_err().contains("overflows c-lane-"));
}

/// A message is as tall as its page asks for, and where the table above it needs the room as tall as its words.
#[test]
fn a_message_leaves_a_dense_table_its_room() {
    let start = document(None);
    let page = execute_request(json!({"op":"resize_canvas","document":start,"expected_revision":start["revision"],"width":1920,"height":1080,"mode":"scale"})).unwrap()["document"].clone();
    // One row after the other gets one more line.
    let height = |lines: usize| {
        let rows: Vec<_> = (0..12).map(|row| [vec!["a"; 1 + (lines + 11 - row) / 12].join("\n"), "b".to_owned()]).collect();
        let made = compose(&page, &json!({"title":"What is open","pattern":{"id":"compare/table-full"},"slots":{"table":{"kind":"table","rows":rows},"decision":{"kind":"callout","text":"Decide by Friday"}}}));
        made.ok().map(|result| frame(element(slide(&result), "c-decision"))[3])
    };
    let heights: Vec<Option<f64>> = (0..36).map(height).collect();
    let taken = heights.iter().take_while(|height| height.is_some()).count();
    assert!((2..36).contains(&taken) && heights[taken..].iter().all(Option::is_none), "{heights:?}");
    assert!(heights[0] >= Some(108.0) && heights[taken - 1] < heights[0], "{heights:?}");
}

/// Names beside an explanation keep the size of the design and end their lines where a reader pauses.
#[test]
fn the_names_beside_an_explanation_keep_their_words() {
    let names = ["情報システム部門", "ナレッジ管理事務局（全社版）", "経理部"];
    let detail = "問い合わせの内容を担当者が確認し、三営業日以内に回答する仕組みへ切り替える。";
    for preset in DESIGNS {
        let mut slots = serde_json::Map::new();
        for (index, name) in names.iter().enumerate() {
            slots.insert(format!("label-{}", index + 1), json!({"kind":"label","text":name}));
            slots.insert(format!("detail-{}", index + 1), text(&[detail]));
        }
        let result = compose(&document(preset), &json!({"title":"窓口ごとの役割","pattern":{"id":"text/label-detail","count":3},"slots":slots})).unwrap_or_else(|error| panic!("{preset:?}: {error}"));
        for (index, name) in names.iter().enumerate() {
            let label = element(slide(&result), &format!("c-label-{}", index + 1));
            let own: Vec<String> = if label["format"]["paragraphs"].as_array().is_some_and(|paragraphs| !paragraphs.is_empty()) { lines(label).into_iter().map(|(text, _)| text).collect() } else { vec![label["text"].as_str().unwrap().to_owned()] };
            assert_eq!(own.concat(), *name, "{preset:?}");
            assert!(own.iter().all(|line| line.chars().count() > 2 && !line.starts_with(['）', '、', '。'])), "{preset:?}: {own:?}");
        }
    }
}


/// Sentences in open text need different widths. Each ends its lines at a pause, and they take the height for it that the chart or the card beside
/// them gives.
#[test]
fn sentences_beside_a_chart_or_a_card_take_the_lines_that_keep_their_words() {
    let chart = json!({"kind":"chart","chart":{"kind":"column","categories":["4月","5月","6月"],"series":[{"name":"件数","values":[3,4,6]}]}});
    let texts = [
        ["研修と窓口を用意して広げる。", "需要予測をもとに発注量を自動で計算し、欠品と過剰在庫を減らす。"],
        ["迷ったときは一人で抱え込まず、早めに相談してもらえると助かります。", "毎月の集計は自動で行われるため、手作業での転記は必要ありません。"],
        ["検索の条件を保存しておくと、次からは一度の操作で探せるようになります。", "ご不明な点がありましたら、担当者までお気軽にお知らせください。"],
    ];
    for preset in &DESIGNS[1..] {
        for said in &texts {
            for (pattern, slot, beside, other) in [("split/2-1", "support", "primary", chart.clone()), ("split/1-3", "rail", "content", card("通知", "閲覧できる範囲は、所属と役割に応じて自動的に決まります。"))] {
                let slots: serde_json::Map<String, Value> = [(slot.to_owned(), text(said)), (beside.to_owned(), other)].into_iter().collect();
                let made = compose(&document(*preset), &json!({"title":"使い方","pattern":{"id":pattern},"slots":slots})).unwrap_or_else(|error| panic!("{preset:?} {pattern}: {error}"));
                let report = execute_request(json!({"op":"preflight_presentation","document":made["document"],"options":{"page_indices":[0]}})).unwrap();
                let ends: Vec<&Value> = report["design_advice"].as_array().unwrap().iter().filter(|piece| piece["code"] == "LINE_ENDS").collect();
                assert!(ends.is_empty(), "{preset:?} {pattern}: {ends:?}");
                let (words, name) = (element(slide(&made), &format!("c-{slot}")), format!("c-{slot}"));
                assert_eq!(lines(words).into_iter().map(|(text, _)| text).collect::<String>(), said.concat(), "{preset:?} {pattern}");
                assert!(fill(&made, &name) <= 1.0, "{preset:?} {pattern}: the text is taller than its frame");
                if slot == "support" {
                    // The lines that it takes for this do not move it away from the middle of the chart.
                    assert_eq!(words["format"]["vertical"], "middle", "{preset:?}");
                } else if !matches!(preset, Some("minimal" | "luxury")) {
                    // The card gets as tall as the text beside it, which begins below its upper edge. In two designs it has no edges.
                    let ends = [bottom(words), bottom(element(slide(&made), "c-content"))];
                    assert!(ends[0] <= ends[1] + 0.5 && frame(words)[1] >= top(slide(&made), "c-content") + 8.0, "{preset:?}: the text ends at {} px, the card at {} px", ends[0], ends[1]);
                }
            }
        }
    }
}

/// A long word in the name of a lane gets the space beside it before it is divided.
#[test]
fn a_long_word_in_the_name_of_a_lane_takes_the_space_beside_it() {
    for preset in [None, Some("trust"), Some("stylish")] {
        let whole: Vec<f64> = (8..=24).filter_map(|letters| {
            let name = json!({"kind":"label","text":"n".repeat(letters)});
            let table = json!({"kind":"table","rows":[["Step","State"],["Request","open"],["Check","done"]]});
            let result = compose(&document(preset), &json!({"title":"Who does what","pattern":{"id":"sequence/swimlane","count":2},"slots":{"lane-1":name,"lane-2":{"kind":"label","text":"Team"},"canvas":table}})).unwrap_or_else(|error| panic!("{preset:?} {letters}: {error}"));
            assert_eq!(element(slide(&result), "c-lane-1")["width"], 160.0);
            let measured = execute_request(json!({"op":"measure_layout","deck":result["document"]["deck"]})).unwrap();
            let name = measured["measurements"].as_array().unwrap().iter().find(|text| text["element_id"] == "c-lane-1").unwrap().clone();
            assert_eq!(name["overflow"], false, "{preset:?} {letters}");
            (name["lines"] == 1).then(|| name["measured_width"].as_f64().unwrap())
        }).collect();
        // There are 12 px beside a name, and 4 px at least.
        assert!(whole.iter().any(|width| *width > 160.0 - 24.0) && whole.iter().all(|width| *width <= 160.0 - 8.0), "{preset:?}: {whole:?}");
    }
}

/// The deck with one of its fields switched on for all slides.
fn switched(document: &Value, kind: &str, text: &str) -> Value {
    let field = json!({"master_id":document["deck"]["design"]["masters"][0]["id"],"kind":kind,"reference_date":"2026-12-26","text":text});
    let deck = execute_request(json!({"op":"set_design_field","deck":document["deck"],"field":field})).unwrap();
    execute_request(json!({"op":"new_document","id":"fields","deck":deck})).unwrap()
}

/// The same with a date, a footer and a number, in this order.
fn with_fields(document: &Value, order: [&str; 3]) -> Value {
    order.into_iter().fold(document.clone(), |document, kind| switched(&document, kind, if kind == "footer" { "Harbor office" } else { "" }))
}

/// The date, the footer and the number of a slide: the words and the place of each.
fn fields(slide: &Value) -> Vec<(&str, &str, [f64; 4])> {
    let kinds = ["date", "footer", "slide_number"].into_iter();
    kinds.flat_map(|kind| elements(slide).iter().filter(move |element| element["format"]["placeholder"]["kind"] == kind).map(move |element| (kind, element["text"].as_str().unwrap(), frame(element)))).collect()
}

fn halves(footer: &str) -> Value { json!({"title":"What is open","footer":footer,"pattern":{"id":"split/1-1"},"slots":{"left":text(&["One"]),"right":text(&["Two"])}}) }

/// A slide has the date, the footer and the number as soon as they are switched on for its deck, and is an empty one all the same. It looks alike whether they are switched
/// on before it is composed or afterwards, and whichever comes first.
#[test]
fn a_slide_with_nothing_but_the_fields_of_its_deck_is_an_empty_one() {
    let blocks = json!({"title":"What is open","footer":"Source: synthetic","blocks":[card("One", "First")]});
    let pattern = json!({"title":"What is open","pattern":{"id":"split/1-1"},"slots":{"left":text(&["One"]),"right":text(&["Two"])}});
    let orders = [["date", "footer", "slide_number"], ["footer", "slide_number", "date"], ["slide_number", "date", "footer"]];
    for design in DESIGNS {
        for spec in [&blocks, &pattern] {
            let slides: Vec<Value> = orders.into_iter().flat_map(|order| {
                let before = compose(&with_fields(&document(design), order), spec).unwrap_or_else(|error| panic!("{design:?} {order:?}: {error}"));
                let after = with_fields(&compose(&document(design), spec).unwrap()["document"], order);
                [slide(&before).clone(), after["deck"]["slides"][0].clone()]
            }).collect();
            let shown: Vec<_> = fields(&slides[0]).into_iter().map(|(kind, words, _)| (kind, words)).collect();
            assert_eq!(shown, [("date", "12/26/2026"), ("footer", "Harbor office"), ("slide_number", "1")], "{design:?} {spec}");
            for slide in &slides { assert_eq!(fields(slide), fields(&slides[0]), "{design:?} {spec}"); }
        }
        // A slide that is filled with a pattern has them like the others of its deck, whenever it was inserted. One that opens a chapter has only the date.
        let dated = with_fields(&document(design), orders[0]);
        let inserted = json!([{"op":"insert","id":"next","after":"slide-1","title":"Next"},{"op":"insert","id":"chapter","after":"next","title":"Chapter"}]);
        let longer = execute_request(json!({"op":"edit_slides","document":dated,"expected_revision":dated["revision"],"operations":inserted})).unwrap()["document"].clone();
        let chapter = json!({"title":"Chapter","pattern":{"id":"structure/section"},"slots":{}});
        let filled = [("next", &pattern), ("chapter", &chapter)].map(|(slide, spec)| json!({"op":"compose_slide","slide_id":slide,"id":format!("c-{slide}"),"spec":spec}));
        let filled = execute_request(json!({"op":"apply_operations","document":longer,"expected_revision":longer["revision"],"expected_hash":longer["hash"],"operations":filled})).unwrap();
        let shown = |at: usize| fields(&filled["document"]["deck"]["slides"][at]).into_iter().map(|(kind, words, _)| (kind.to_owned(), words.to_owned())).collect::<Vec<_>>();
        assert_eq!(shown(1), [("date", "12/26/2026"), ("footer", "Harbor office"), ("slide_number", "2")].map(|(kind, words)| (kind.to_owned(), words.to_owned())), "{design:?}");
        assert_eq!(shown(2), [("date".to_owned(), "12/26/2026".to_owned())], "{design:?}");
    }
    // What somebody has moved or added is content, and it is never replaced. A footer in its place keeps the words that it has.
    let dated = with_fields(&document(Some("public")), orders[0]);
    let first = &dated["deck"]["slides"][0];
    let at = |kind: &str| elements(first).iter().position(|element| element["format"]["placeholder"]["kind"] == kind).unwrap();
    let own = |change: &dyn Fn(&mut Value)| { let mut deck = dated["deck"].clone(); change(&mut deck["slides"][0]["elements"]); execute_request(json!({"op":"new_document","id":"own","deck":deck})).unwrap() };
    let moved = own(&|elements| { elements[at("date")]["x"] = json!(300.0); elements[at("date")]["format"]["inherit_layout"] = json!(false); });
    let written = own(&|elements| { elements[at("footer")]["text"] = json!("Valley office"); elements[at("footer")]["format"]["paragraphs"] = json!([]); });
    let added = own(&|elements| { let mut text = elements[at("footer")].clone(); (text["id"], text["format"]) = (json!("own"), json!({})); elements.as_array_mut().unwrap().push(text); });
    for (case, document) in [(at("date"), moved), (elements(first).len(), added)] {
        let error = compose(&document, &pattern).unwrap_err();
        assert!(error.contains(&format!("slide slide-1 holds {};", document["deck"]["slides"][0]["elements"][case]["id"].as_str().unwrap())), "{error}");
    }
    for spec in [&blocks, &pattern] {
        let shown: Vec<_> = fields(slide(&compose(&written, spec).unwrap())).into_iter().map(|(kind, words, _)| (kind.to_owned(), words.to_owned())).collect();
        assert_eq!(shown, [("date", "12/26/2026"), ("footer", "Valley office"), ("slide_number", "1")].map(|(kind, words)| (kind.to_owned(), words.to_owned())), "{spec}");
    }
}

/// The source line of a slide says what it says, whatever footer the deck gets. It takes the place of the footer of a design, and stands beside the one of another deck.
#[test]
fn a_source_line_keeps_its_words_when_the_deck_gets_a_footer() {
    for design in DESIGNS {
        let start = document(design);
        let composed = compose(&start, &halves("Source: synthetic")).unwrap()["document"].clone();
        let later = switched(&composed, "footer", "Harbor office");
        let before = compose(&switched(&start, "footer", "Harbor office"), &halves("Source: synthetic")).unwrap()["document"].clone();
        for (words, document) in [("Harbor office", &later), ("Valley office", &switched(&later, "footer", "Valley office")), ("Harbor office", &before), ("Valley office", &switched(&before, "footer", "Valley office"))] {
            let slide = &document["deck"]["slides"][0];
            assert_eq!(element(slide, "c-footer")["text"], "Source: synthetic", "{design:?}");
            let shown: Vec<_> = fields(slide).into_iter().filter(|(kind, ..)| *kind == "footer").map(|(_, words, _)| words).collect();
            assert_eq!(shown, [if design.is_some() { "Source: synthetic" } else { words }], "{design:?}");
        }
    }
}

/// A source line keeps all its words. A long one gets the smallest size of its design and then a second line; it never runs under the number behind it nor over what is above.
#[test]
fn a_long_source_line_gets_a_second_line_and_ends_before_the_number() {
    let sentence = "Source: a survey of the visitors of the harbor, with all the answers that came by post and those that people gave at the counter, without the ones of the staff and of the crews that stayed there";
    let cover = |footer: &str| json!({"title":"What is open","footer":footer,"pattern":{"id":"structure/cover"},"slots":{"subtitle":text(&["In the harbor"])}});
    let lengths = [40, 80, 100, 120, 140, 160, 180, sentence.len()];
    let mut starts: Vec<(String, Value)> = DESIGNS.into_iter().map(|design| (format!("{design:?}"), document(design))).collect();
    starts.push(("a deck with numbers of its own".into(), switched(&document(None), "slide_number", "")));
    for (name, start) in &starts {
        for (what, spec) in [("a slide", &halves as &dyn Fn(&str) -> Value), ("a cover", &cover)] {
            let mut counts = Vec::new();
            for length in lengths {
                let (case, line) = (format!("{length} letters on {what} in {name}"), sentence[..length].trim_end());
                let result = compose(start, &spec(line)).unwrap_or_else(|error| panic!("{case}: {error}"));
                let slide = slide(&result);
                let footer = element(slide, "c-footer");
                assert_eq!(footer["text"], line, "{case}");
                let measured = execute_request(json!({"op":"measure_layout","deck":result["document"]["deck"]})).unwrap();
                let own = measured["measurements"].as_array().unwrap().iter().find(|text| text["element_id"] == "c-footer").unwrap().clone();
                assert_eq!(own["overflow"], false, "{case}: {own}");
                counts.push(own["lines"].as_array().map_or_else(|| own["lines"].as_u64().unwrap(), |lines| lines.len() as u64));
                let [left, top, width, height] = frame(footer);
                for (kind, _, [x, y, _, tall]) in fields(slide) {
                    if kind == "slide_number" && y < top + height && top < y + tall { assert!(left + width <= x - 15.9, "{case}: the line ends at {}, and the number stands at {x}", left + width); }
                }
                let above = ["c-left", "c-right", "c-subtitle", "c-title"].into_iter().filter(|id| !missing(slide, id)).map(|id| bottom(element(slide, id))).fold(0.0, f64::max);
                assert!(above <= top + 0.1 && top + height <= 720.0, "{case}: from {top} to {}, below {above}", top + height);
            }
            assert!(counts.is_sorted() && counts.first() == Some(&1) && counts.last() == Some(&2), "{what} in {name}: {counts:?}");
        }
    }
}
