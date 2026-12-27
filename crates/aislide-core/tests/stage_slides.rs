//! The slides that open, divide and close a deck, and the furniture of the slides between them: what `compose_slide` makes with the current
//! preset templates, in a deck without a preset, and in somebody else's template.
use aislide_core::execute_request;
use serde_json::{json, Value};

const PRESETS: [&str; 7] = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];

fn request(value: Value) -> Value { let name = value["op"].clone(); execute_request(value).unwrap_or_else(|error| panic!("{name}: {error}")) }

/// A deck with one empty slide for each of the names; the first slide of a new deck is the first of them.
fn document(preset: Option<&str>, names: &[&str]) -> Value {
    let setup = preset.map_or(json!({}), |id| json!({"design_preset":id}));
    let document = request(json!({"op":"create_presentation","id":"stages","title":"Stages","setup":setup}));
    let mut operations: Vec<Value> = names.iter().map(|name| json!({"op":"insert","id":name,"title":name})).collect();
    operations.push(json!({"op":"remove","slide_id":"slide-1"}));
    request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":operations}))["document"].clone()
}

fn try_compose(document: &Value, specs: &[(&str, Value)]) -> Result<Value, String> {
    let operations: Vec<Value> = specs.iter().map(|(slide, spec)| json!({"op":"compose_slide","slide_id":slide,"id":"c","spec":spec})).collect();
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":operations}))
        .map(|result| result["document"].clone()).map_err(|error| error.to_string())
}

/// A deck in which every one of these slides is composed.
fn deck(preset: Option<&str>, specs: &[(&str, Value)]) -> Value {
    let names: Vec<&str> = specs.iter().map(|(name, _)| *name).collect();
    try_compose(&document(preset, &names), specs).unwrap_or_else(|error| panic!("{preset:?}: {error}"))
}

fn slide<'a>(document: &'a Value, id: &str) -> &'a Value { document["deck"]["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == id).unwrap() }

fn find<'a>(slide: &'a Value, id: &str) -> Option<&'a Value> { slide["elements"].as_array().unwrap().iter().find(|element| element["id"] == id) }

fn element<'a>(slide: &'a Value, id: &str) -> &'a Value { find(slide, id).unwrap_or_else(|| panic!("no {id} in {:?}", ids(slide))) }

fn ids(slide: &Value) -> Vec<&str> { slide["elements"].as_array().unwrap().iter().map(|element| element["id"].as_str().unwrap()).collect() }

fn frame(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|key| element[key].as_f64().unwrap()) }

fn bottom(element: &Value) -> f64 { let [_, y, _, height] = frame(element); y + height }

/// Kind and index of the placeholder of an element, and whether it takes place and look from its layout.
fn placeholder(element: &Value) -> (String, u64, bool) {
    let format = &element["format"];
    (format["placeholder"]["kind"].as_str().unwrap_or("").into(), format["placeholder"]["index"].as_u64().unwrap_or(0), format["inherit_layout"] == true)
}

/// The lines of a text: its paragraphs, or its text where it says nothing about them.
fn broken(element: &Value) -> Vec<String> {
    let Some(paragraphs) = element["format"]["paragraphs"].as_array() else { return element["text"].as_str().unwrap().split('\n').map(str::to_owned).collect(); };
    paragraphs.iter().map(|paragraph| paragraph["runs"].as_array().unwrap().iter().map(|run| run["text"].as_str().unwrap()).collect()).collect()
}

/// Size of the first run, or of the text where its runs name none.
fn size(element: &Value) -> f64 { element["format"]["paragraphs"][0]["runs"][0]["style"]["font_size"].as_f64().unwrap_or_else(|| element["font_size"].as_f64().unwrap()) }

fn text(value: &str) -> Value { json!({"kind":"text","paragraphs":[{"runs":[{"text":value}]}]}) }
fn label(value: &str) -> Value { json!({"kind":"label","text":value}) }
fn card(head: &str, detail: &str) -> Value { json!({"kind":"cards","items":[{"label":head,"detail":detail}]}) }

fn cover(title: &str, meta: Option<&str>) -> Value {
    let mut spec = json!({"title":title,"pattern":{"id":"structure/cover"},"slots":{"subtitle":text("進め方と判断事項")}});
    if let Some(meta) = meta { spec["slots"]["meta"] = label(meta); }
    spec
}
fn section(title: &str, number: Option<&str>, subtitle: Option<&str>) -> Value {
    let mut spec = json!({"title":title,"pattern":{"id":"structure/section"},"slots":{}});
    if let Some(number) = number { spec["slots"]["number"] = label(number); }
    if let Some(subtitle) = subtitle { spec["slots"]["subtitle"] = text(subtitle); }
    spec
}
fn statement(title: &str, sentence: &str) -> Value { json!({"title":title,"pattern":{"id":"focus/statement"},"slots":{"statement":{"kind":"statement","text":sentence}}}) }
fn quote(title: &str, sentence: &str, source: &str) -> Value { json!({"title":title,"pattern":{"id":"text/quote"},"slots":{"quote":{"kind":"quote","text":sentence,"attribution":source}}}) }
fn closing(title: &str, message: &str, actions: usize) -> Value {
    let mut spec = json!({"title":title,"pattern":{"id":"structure/closing","count":actions},"slots":{"message":{"kind":"statement","text":message}}});
    for index in 1..=actions { spec["slots"][format!("action-{index}")] = card("予算の承認", "今月の会議で決定する"); }
    spec
}
fn columns(title: &str) -> Value { json!({"title":title,"pattern":{"id":"columns/3"},"slots":{"column-1":card("置き場所", "四つに分かれている"),"column-2":card("名前", "揃っていない"),"column-3":card("権限", "申請に二日かかる")}}) }

/// One slide of every kind, with short texts that need nothing but the frames of the layouts.
fn family() -> Vec<(&'static str, Value)> {
    vec![
        ("cover", cover("検索の刷新計画", Some("2027年4月12日　企画グループ"))),
        ("section", section("現状と課題", Some("01"), Some("時間がかかる理由を整理する"))),
        ("statement", statement("目指す状態", "三十秒でたどり着ける")),
        ("quote", quote("利用者の声", "探す時間がいちばん長い", "営業部門（架空の発言）")),
        ("columns", columns("時間がかかる三つの理由")),
        ("closing", closing("まとめ", "承認をお願いします", 3)),
    ]
}

fn findings(document: &Value) -> Vec<String> {
    let report = request(json!({"op":"preflight_presentation","document":document}));
    report["findings"].as_array().unwrap().iter().filter(|finding| finding["severity"] != "info" && !finding["code"].as_str().unwrap().contains("FONT") && !finding["code"].as_str().unwrap().contains("GLYPH"))
        .map(|finding| format!("{} {} {}", finding["code"], finding["page_index"], finding["element_ids"])).collect()
}

#[test]
fn every_slide_of_a_preset_deck_fills_the_placeholders_of_its_own_layout() {
    for preset in PRESETS {
        let document = deck(Some(preset), &family());
        for (id, layout, expected) in [
            ("cover", "preset-cover", vec![("c-title", "title", 0), ("c-subtitle", "subtitle", 1), ("c-meta", "body", 13)]),
            ("section", "preset-section", vec![("c-number", "body", 14), ("c-title", "title", 0), ("c-subtitle", "body", 1)]),
            ("statement", "preset-statement", vec![("c-title", "title", 0), ("c-statement", "body", 1), ("c-page", "slide_number", 12)]),
            ("quote", "preset-statement", vec![("c-title", "title", 0), ("c-quote", "body", 1), ("c-page", "slide_number", 12)]),
            ("columns", "preset-title-only", vec![("c-title", "title", 0), ("c-page", "slide_number", 12)]),
            ("closing", "preset-closing", vec![("c-title", "title", 0), ("c-message", "body", 1), ("c-page", "slide_number", 12)]),
        ] {
            let slide = slide(&document, id);
            assert_eq!(slide["layout_id"], layout, "{preset}");
            assert!(slide["inherit_background"] == true && slide["hide_master_graphics"] != true, "{preset} {id} takes page and art from its layout");
            for (name, kind, index) in expected { assert_eq!(placeholder(element(slide, name)), (kind.into(), index, true), "{preset} {id} {name}"); }
        }
        assert_eq!(placeholder(element(slide(&document, "quote"), "c-attribution")).0, "body", "{preset}: the source follows the text, whatever its height is");
        assert_eq!(findings(&document), Vec::<String>::new(), "{preset}");
        assert_eq!(request(json!({"op":"check_accessibility","document":document}))["issues"].as_array().unwrap().iter().filter(|issue| issue["code"] == "title_missing").count(), 0);
    }
}

#[test]
fn a_deck_without_a_preset_gets_the_same_slides_with_their_art_in_one_group() {
    let document = deck(None, &family());
    for (id, background, art) in [("cover", "@lt1", true), ("section", "@accent1", true), ("statement", "@lt2", true), ("closing", "@lt1", true), ("columns", "@lt1", false)] {
        let slide = slide(&document, id);
        assert_eq!((slide["background"].as_str().unwrap(), slide["inherit_background"] == true), (background, false), "{id}");
        assert_eq!(slide["hide_master_graphics"], true);
        assert_eq!(find(slide, "c-art").is_some(), art, "{id}");
        assert_eq!(placeholder(element(slide, "c-title")), ("title".into(), 0, false), "{id} has its title in the outline");
        if art {
            assert_eq!(element(slide, "c-art")["type"], "group", "one click removes the decoration");
            assert!(slide["elements"].as_array().unwrap().iter().filter(|element| element["type"] != "text" && !element["id"].as_str().unwrap().starts_with("c-action")).count() <= 2, "{id}: {:?}", ids(slide));
            assert_eq!(slide["review"]["accessibility"]["c-art"]["decorative"], true);
        }
    }
    assert_eq!(element(slide(&document, "closing"), "c-band")["fill"], "@accent1");
    assert_eq!(findings(&document), Vec::<String>::new());
    // Every color is a slot of the theme, so that the art follows a change of the theme.
    fn colors<'a>(element: &'a Value, found: &mut Vec<&'a str>) {
        for key in ["fill", "stroke", "color"] { found.extend(element[key].as_str()); }
        for child in element["children"].as_array().into_iter().flatten() { colors(child, found); }
        for stop in element["visual"]["gradient"]["stops"].as_array().into_iter().flatten() { colors(stop, found); }
    }
    for element in document["deck"]["slides"].as_array().unwrap().iter().flat_map(|slide| slide["elements"].as_array().unwrap()) {
        let mut found = Vec::new(); colors(element, &mut found);
        assert!(found.iter().all(|color| color.starts_with('@')), "{}: {found:?}", element["id"]);
    }
}

#[test]
fn the_art_of_a_slide_goes_with_one_command() {
    let document = deck(None, &family());
    for id in ["cover", "section", "statement", "quote", "closing"] {
        let before = ids(slide(&document, id));
        let rest: Vec<&str> = before.iter().copied().filter(|name| *name != "c-art").collect();
        assert_eq!(rest.len() + 1, before.len(), "{id}: {before:?}");
        // What the Delete key of the Studio sends, and its command to take a group apart.
        let removed = request(json!({"op":"edit_elements","document":document,"expected_revision":document["revision"],"slide_id":id,"operations":[{"op":"remove","id":"c-art"}]}))["document"].clone();
        assert_eq!(ids(slide(&removed, id)), rest, "{id}");
        let apart = request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":id,"operation":{"op":"ungroup","ids":["c-art"]}}))["transaction"]["document"].clone();
        let names = ids(slide(&apart, id));
        assert!(names.contains(&"c-art-1") && !names.contains(&"c-art"), "{id}: {names:?}");
        for left in [&removed, &apart] { assert!(slide(left, id)["review"].is_null(), "{id}: the mark of the group goes with it"); }
    }
}

#[test]
fn content_on_a_cleared_section_slide_gets_the_paper_back() {
    let apply = |document: &Value, operation: Value| request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[operation]}))["document"].clone();
    let section = deck(None, &[("slide", section("現状と課題", Some("01"), None))]);
    assert_eq!(slide(&section, "slide")["background"], "@accent1");
    let cleared = apply(&section, json!({"op":"remove_elements","slide_id":"slide","ids":ids(slide(&section, "slide"))}));
    assert_eq!(slide(&try_compose(&cleared, &[("slide", columns("時間がかかる三つの理由"))]).unwrap(), "slide")["background"], "@lt1");
    let chosen = apply(&cleared, json!({"op":"set_slide_background","slide_id":"slide","color":"FFF7E6"}));
    assert_eq!(slide(&try_compose(&chosen, &[("slide", columns("時間がかかる三つの理由"))]).unwrap(), "slide")["background"], "FFF7E6", "a page color that somebody chose stays");
}

fn color(design: &Value, value: &Value) -> String {
    let value = value.as_str().unwrap();
    value.strip_prefix('@').map_or(value.into(), |slot| design["theme"]["colors"][slot].as_str().unwrap().into())
}

fn contrast(left: &str, right: &str) -> f64 {
    let luminance = |color: &str| {
        let part = |at: usize| { let value = f64::from(u8::from_str_radix(&color[at..at + 2], 16).unwrap()) / 255.0; if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) } };
        0.2126 * part(0) + 0.7152 * part(2) + 0.0722 * part(4)
    };
    let (left, right) = (luminance(left) + 0.05, luminance(right) + 0.05);
    left.max(right) / left.min(right)
}

/// Whether one solid shape lies behind the whole of a frame.
fn covers(shape: &Value, [x, y, width, height]: [f64; 4]) -> bool {
    if ["opacity", "gradient", "path"].iter().any(|key| !shape["visual"][key].is_null()) { return false; }
    let corners: Vec<[f64; 2]> = match shape["type"].as_str().unwrap() {
        "rect" => vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        // The words of a card stay further away from its edge than its corners are round.
        "shape" if shape["preset"] == "rect" || shape["preset"] == "roundRect" => vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        "polygon" => shape["points"].as_array().unwrap().iter().map(|point| [point[0].as_f64().unwrap(), point[1].as_f64().unwrap()]).collect(),
        _ => return false,
    };
    let [left, top, wide, high] = frame(shape);
    let outline: Vec<[f64; 2]> = corners.into_iter().map(|[across, down]| [left + across * wide, top + down * high]).collect();
    // A point inside a convex outline lies on the same side of all its edges.
    [[x, y], [x + width, y], [x + width, y + height], [x, y + height]].iter().all(|point| {
        let sides: Vec<f64> = outline.iter().zip(outline.iter().cycle().skip(1)).map(|(from, to)| (to[0] - from[0]) * (point[1] - from[1]) - (to[1] - from[1]) * (point[0] - from[0])).collect();
        sides.iter().all(|side| *side >= -0.01) || sides.iter().all(|side| *side <= 0.01)
    })
}

#[test]
fn the_art_of_a_layout_stays_clear_of_its_texts() {
    for preset in PRESETS {
        let new = document(Some(preset), &["cover"]);
        let design = &new["deck"]["design"];
        for layout in design["layouts"].as_array().unwrap() {
            let master = &design["masters"][0];
            let owners = if layout["hide_master_graphics"] == true { vec![layout] } else { vec![master, layout] };
            let drawn: Vec<&Value> = owners.iter().flat_map(|owner| owner["elements"].as_array().unwrap()).filter(|element| element["type"] != "text").collect();
            for words in layout["elements"].as_array().unwrap().iter().filter(|element| element["type"] == "text") {
                let area = frame(words);
                let below = drawn.iter().rev().find(|shape| { let [x, y, width, height] = frame(shape); x < area[0] + area[2] && y < area[1] + area[3] && x + width > area[0] && y + height > area[1] });
                if let Some(shape) = below { assert!(covers(shape, area), "{preset} {}: {} runs behind {}", layout["id"], shape["id"], words["id"]); }
                let page = if layout["background"].is_null() { &master["background"] } else { &layout["background"] };
                let ratio = contrast(&color(design, &words["color"]), &color(design, below.map_or(page, |shape| &shape["fill"])));
                assert!(ratio >= 4.5, "{preset} {} {}: {ratio}", layout["id"], words["id"]);
            }
        }
    }
}

#[test]
fn text_on_the_accent_color_stays_readable_with_a_light_accent() {
    let mut theme = request(json!({"op":"design_defaults"}))["theme"].clone();
    theme["colors"]["accent1"] = json!("FFD54F");
    let new = request(json!({"op":"create_presentation","id":"light","title":"Light","setup":{"theme":theme}}));
    let composed = try_compose(&new, &[("slide-1", section("現状と課題", Some("01"), None))]).unwrap();
    assert_eq!(element(slide(&composed, "slide-1"), "c-title")["color"], "@dk1");
    assert_eq!(element(slide(&deck(None, &[("section", section("現状と課題", None, None))]), "section"), "c-title")["color"], "@lt1");
}

#[test]
fn somebody_elses_template_keeps_its_look() {
    let mut new = document(None, &["cover", "section", "statement", "quote", "closing", "columns"]);
    let design = &mut new["deck"]["design"];
    design["masters"][0]["id"] = json!("company"); design["masters"][0]["background"] = json!("F4EFE6");
    for layout in design["layouts"].as_array_mut().unwrap() { layout["master_id"] = json!("company"); }
    for slide in new["deck"]["slides"].as_array_mut().unwrap() { slide["inherit_background"] = json!(true); }
    let new = request(json!({"op":"new_document","id":"company","deck":new["deck"]}));
    let document = try_compose(&new, &family()).unwrap();
    for slide in document["deck"]["slides"].as_array().unwrap() {
        assert!(slide["elements"].as_array().unwrap().iter().all(|element| element["format"].get("placeholder").is_none_or(Value::is_null)), "{}: a placeholder would take the formatting of the template", slide["id"]);
        for name in ["c-art", "c-band", "c-page"] { assert!(find(slide, name).is_none(), "{} has {name}", slide["id"]); }
        assert_eq!((slide["background"].as_str(), slide["inherit_background"] == true), (Some("@lt1"), true), "{} keeps its page", slide["id"]);
    }
    let statement = slide(&document, "statement");
    assert!(size(element(statement, "c-statement")) > size(element(statement, "c-title")) * 1.8, "one headline there too");
}

#[test]
fn a_title_grows_upwards_and_is_refused_when_the_page_has_no_room() {
    let long = "全社ナレッジ検索基盤の刷新と生成AI活用に向けた段階導入の計画";
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let short = deck(preset, &[("cover", cover("検索の刷新計画", None))]);
        let document = deck(preset, &[("cover", cover(long, None))]);
        let (short, grown) = (element(slide(&short, "cover"), "c-title"), element(slide(&document, "cover"), "c-title"));
        assert_eq!(size(short), size(grown), "{preset:?}: a title is never made smaller");
        assert_eq!(bottom(short), bottom(grown), "{preset:?}: it stands on the same line");
        assert!(frame(grown)[1] >= 48.0, "{preset:?}");
        let lines = broken(grown);
        assert!((2..=4).contains(&lines.len()), "{preset:?}: {lines:?}");
        assert_eq!(lines.concat(), long, "the words stay as they were");
        assert_eq!(slide(&document, "cover")["title"], long, "the name of the slide has no breaks");
        let error = try_compose(&self::document(preset, &["cover"]), &[("cover", cover(&"とても長い題名を付けた資料".repeat(9), None))]).unwrap_err();
        assert!(error.contains("overflows c-title") && error.contains("font sizes are not reduced"), "{preset:?}: {error}");
    }
}

#[test]
fn a_text_at_the_foot_of_its_frame_has_room_for_the_tails_of_its_last_line() {
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let document = deck(preset, &family());
        for (id, name) in [("cover", "c-title"), ("section", "c-title"), ("statement", "c-title"), ("closing", "c-title")] {
            let element = element(slide(&document, id), name);
            assert_eq!(element["format"]["vertical"], "bottom", "{preset:?} {id}");
            // The tallest of the fonts reaches about an eighth of its size below a line of 1.2.
            assert!(element["format"]["padding"]["bottom"].as_f64().unwrap() >= size(element) * 0.14, "{preset:?} {id}: {}", element["format"]["padding"]);
        }
    }
}

#[test]
fn the_breaks_an_author_puts_into_a_title_stay() {
    let document = deck(Some("trust"), &[("cover", cover("検索の\n刷新計画", None)), ("closing", closing("Summary", "Approve the budget\ntoday", 2))]);
    assert_eq!(broken(element(slide(&document, "cover"), "c-title")), ["検索の", "刷新計画"]);
    assert_eq!(broken(element(slide(&document, "closing"), "c-message")), ["Approve the budget", "today"]);
}

#[test]
fn a_subtitle_of_several_lines_leaves_no_word_alone() {
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        for (value, blank) in [("2027年度上期の進め方と、経営会議で判断いただきたい三つの事項", ""), ("Approach for the first half of FY2027, and three decisions we need from the executive board", " ")] {
            let mut opening = cover("検索の刷新計画", Some("企画グループ")); opening["slots"]["subtitle"] = text(value);
            let document = deck(preset, &[("cover", opening), ("section", section("現状と課題", Some("01"), Some(value)))]);
            for id in ["cover", "section"] {
                let subtitle = element(slide(&document, id), "c-subtitle");
                let lines = broken(subtitle);
                assert_eq!(lines.concat(), value, "{preset:?} {id}: the words stay, and a space stays in front of the break");
                assert!(lines[..lines.len() - 1].iter().all(|line| line.ends_with(blank)), "{preset:?} {id}: {lines:?}");
                assert!(blank.is_empty() || lines.len() > 1, "{preset:?} {id}: {lines:?}");
                let lengths = lines.iter().map(|line| line.chars().count());
                assert!(lengths.clone().min().unwrap() * 5 >= lengths.max().unwrap() * 2, "{preset:?} {id}: {lines:?}");
                assert_eq!(placeholder(subtitle).2, preset.is_some(), "{preset:?} {id}: it still follows the layout");
            }
            assert_eq!(findings(&document), Vec::<String>::new(), "{preset:?}");
        }
    }
    // Breaks of the author stay, and words with a format of their own are left to the text engine.
    let mut formatted = cover("検索の刷新計画", None);
    formatted["slots"]["subtitle"] = json!({"kind":"text","paragraphs":[{"runs":[{"text":"Approach for the first half of FY2027, and three "},{"text":"decisions","style":{"bold":true}},{"text":" we need from the executive board"}]}]});
    let mut divided = cover("検索の刷新計画", None);
    divided["slots"]["subtitle"] = json!({"kind":"text","paragraphs":[{"runs":[{"text":"上期の進め方"}]},{"runs":[{"text":"判断いただきたい三つの事項"}]}]});
    let document = deck(Some("trust"), &[("formatted", formatted), ("divided", divided)]);
    assert_eq!(broken(element(slide(&document, "formatted"), "c-subtitle")).len(), 1);
    assert_eq!(broken(element(slide(&document, "divided"), "c-subtitle")), ["上期の進め方", "判断いただきたい三つの事項"]);
}

#[test]
fn a_section_slide_shows_a_numeral_a_chapter_name_or_only_its_title() {
    for preset in [Some("trust"), Some("luxury"), None] {
        let document = deck(preset, &[("numeral", section("現状と課題", Some("01"), None)), ("named", section("現状と課題", Some("第2章"), None)), ("bare", section("現状と課題", None, None))]);
        let titles = ["numeral", "named", "bare"].map(|id| frame(element(slide(&document, id), "c-title")));
        assert!(titles.iter().all(|frame| *frame == titles[0]), "{preset:?}: the title stands in the same place on every section slide");
        let numeral = element(slide(&document, "numeral"), "c-number");
        assert!(size(numeral) >= 128.0 && bottom(numeral) <= titles[0][1], "{preset:?}: {}", frame(numeral)[1]);
        let named = element(slide(&document, "named"), "c-number");
        assert!(size(named) <= 28.0, "{preset:?}: a chapter name is a line above the title");
        assert!(find(slide(&document, "bare"), "c-number").is_none() && find(slide(&document, "bare"), "c-subtitle").is_none(), "an empty slot leaves nothing");
    }
}

#[test]
fn a_title_of_several_lines_pushes_the_numeral_up() {
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        for title in ["一行の題名", "二行になる\n章の題名", "三行になる\nとても長い\n章の題名"] {
            let document = deck(preset, &[("section", section(title, Some("01"), Some("この章で扱うこと")))]);
            let slide = slide(&document, "section");
            let (numeral, title) = (element(slide, "c-number"), element(slide, "c-title"));
            assert!(frame(numeral)[1] >= 48.0 && bottom(numeral) <= frame(title)[1], "{preset:?}: {:?} above {:?}", frame(numeral), frame(title));
            assert_eq!(findings(&document), Vec::<String>::new(), "{preset:?}");
        }
    }
}

#[test]
fn the_date_line_of_a_cover_grows_upwards_and_never_into_the_subtitle() {
    let long = ["2027年4月12日　全社情報システム本部 デジタル基盤企画グループ　発表者 検証用の架空の氏名"; 4].join("　");
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let place = |spec: Value| frame(element(slide(&deck(preset, &[("cover", spec)]), "cover"), "c-meta"));
        let (short, grown) = (place(cover("検索の刷新計画", Some("企画グループ"))), place(cover("検索の刷新計画", Some(&long))));
        assert!((short[1] + short[3] - grown[1] - grown[3]).abs() < 0.01, "{preset:?}: it keeps its lower edge");
        assert!(grown[1] < short[1], "{preset:?}: {short:?} and {grown:?}");
        let mut crowded = cover("検索の刷新計画", Some(&long));
        crowded["slots"]["subtitle"]["paragraphs"] = json!((1..=5).map(|line| json!({"runs":[{"text":format!("{line}行目")}]})).collect::<Vec<_>>());
        let error = try_compose(&document(preset, &["cover"]), &[("cover", crowded)]).unwrap_err();
        assert!(error.contains("overflows c-meta") || error.contains("overflows c-subtitle"), "{preset:?}: {error}");
    }
}

#[test]
fn a_statement_takes_smaller_type_before_it_divides_a_word() {
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let set = |word: &str| broken(element(slide(&deck(preset, &[("statement", statement("決めること", &format!("{word}を承認する")))]), "statement"), "c-statement"));
        let lines = set("コミュニケーションプラットフォーム");
        assert!(lines.iter().any(|line| line.contains("コミュニケーションプラットフォーム")), "{preset:?}: {lines:?}");
        // Three designs have no room for this one in the smallest type of a statement. It is divided once there, and the other line ends where a reader pauses.
        let word = "コミュニケーションプラットフォームマイグレーション";
        let lines = set(word);
        let once = lines.len() == 3 && lines[..2].concat() == format!("{word}を") && lines[2] == "承認する";
        assert!(lines.iter().any(|line| line.contains(word)) || once && matches!(preset, Some("stylish" | "pop" | "dynamic")), "{preset:?}: {lines:?}");
    }
}

#[test]
fn a_lead_and_a_source_of_their_own_find_a_place() {
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let lead = |mut spec: Value| { spec["pattern"]["lead"] = json!(true); spec["slots"]["lead-message"] = text("対象は全社の文書"); spec };
        let mut sourced = quote("利用者の声", "探す時間がいちばん長い", "");
        sourced["slots"]["attribution"] = label("営業部門（架空の発言）");
        let document = deck(preset, &[("statement", lead(statement("目指す状態", "三十秒でたどり着ける"))), ("quote", sourced.clone()), ("closing", lead(closing("まとめ", "承認をお願いします", 3)))]);
        let (first, last) = (slide(&document, "statement"), slide(&document, "closing"));
        assert!(frame(element(first, "c-lead-message"))[1] >= frame(element(first, "c-statement"))[1], "{preset:?}");
        let line = element(last, "c-lead-message");
        assert!(frame(line)[1] >= 336.0 && bottom(line) <= frame(element(last, "c-action-1"))[1], "{preset:?}: between the band and the cards");
        assert_eq!(element(slide(&document, "quote"), "c-attribution")["text"], "営業部門（架空の発言）");
        assert_eq!(findings(&document), Vec::<String>::new(), "{preset:?}");
        sourced["slots"]["quote"]["attribution"] = json!("企画部門");
        assert!(try_compose(&self::document(preset, &["quote"]), &[("quote", sourced)]).unwrap_err().contains("given twice"));
    }
}

#[test]
fn statement_and_closing_slides_have_one_headline() {
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let document = deck(preset, &family());
        for (id, headline) in [("statement", "c-statement"), ("quote", "c-quote"), ("closing", "c-message")] {
            let slide = slide(&document, id);
            let (label, headline) = (element(slide, "c-title"), element(slide, headline));
            assert!(size(headline) >= size(label) * 2.0, "{preset:?} {id}: {} above {}", size(label), size(headline));
            assert!(bottom(label) <= frame(headline)[1]);
        }
        // The same words twice would be one too many: the sentence is the title then.
        let same = deck(preset, &[("closing", closing("承認をお願いします", "承認をお願いします", 2))]);
        let slide = slide(&same, "closing");
        assert!(find(slide, "c-title").is_none());
        assert_eq!(placeholder(element(slide, "c-message")).0, "title");
    }
}

#[test]
fn a_long_statement_takes_a_smaller_size_of_the_design_and_never_another() {
    let sentence = "データを集めることではなく、使われる仕組みをつくることが目的である。小さく始めて、確かめながら広げていく。";
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let new = document(preset, &["statement"]);
        let scale = request(json!({"op":"design_tokens","deck":new["deck"]}))["type_scale"].clone();
        let composed = try_compose(&new, &[("statement", statement("考え方", sentence))]).unwrap();
        let headline = element(slide(&composed, "statement"), "c-statement");
        assert!(["display", "title", "statement"].iter().any(|role| scale[role] == size(headline)), "{preset:?}: {} is not in {scale}", size(headline));
        assert_eq!(broken(headline).concat(), sentence);
        assert!(try_compose(&new, &[("statement", statement("考え方", &sentence.repeat(7)))]).unwrap_err().contains("overflows c-statement"), "{preset:?}");
    }
}

#[test]
fn the_actions_of_a_closing_slide_stand_in_one_row_below_the_band() {
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        for count in 2..=4 {
            let document = deck(preset, &[("closing", closing("まとめ", "承認をお願いします", count))]);
            let slide = slide(&document, "closing");
            let cards: Vec<[f64; 4]> = (1..=count).map(|index| frame(element(slide, &format!("c-action-{index}")))).collect();
            assert!(cards.iter().all(|card| card[1] == cards[0][1] && card[3] == cards[0][3] && (card[2] - cards[0][2]).abs() <= 1.0), "{preset:?} {count}: {cards:?}");
            assert!(cards[0][1] >= 336.0 && cards[0][1] + cards[0][3] <= 640.0, "{preset:?} {count}: {:?}", cards[0]);
            assert!(cards.windows(2).all(|pair| pair[0][0] + pair[0][2] + 16.0 <= pair[1][0]));
        }
    }
}

#[test]
fn content_slides_show_their_number_and_cover_and_section_slides_never_do() {
    let number = |document: &Value, id: &str| find(slide(document, id), "c-page").map(|element| element["text"].as_str().unwrap().to_owned());
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let document = deck(preset, &family());
        let shown: Vec<_> = family().iter().map(|(id, _)| number(&document, id)).collect();
        assert_eq!(shown, [None, None, Some("3".into()), Some("4".into()), Some("5".into()), Some("6".into())], "{preset:?}");
        // A slide that moves takes its new place, in the preview, in the document and in the file.
        let moved = request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"move","slide_id":"closing","index":2}]}))["document"].clone();
        assert_eq!(["closing", "statement", "quote", "columns"].map(|id| number(&moved, id).unwrap()), ["3", "4", "5", "6"], "{preset:?}");
        let exported = request(json!({"op":"export_presentation","document":moved}));
        let opened = request(json!({"op":"open_presentation","id":"opened","base64":exported["base64"]}))["document"].clone();
        let numbers: Vec<_> = opened["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "slide_number").map(|element| element["text"].as_str().unwrap().to_owned())).collect();
        assert_eq!(numbers, [None, None, Some("3".into()), Some("4".into()), Some("5".into()), Some("6".into())], "{preset:?}");
    }
    let mut spec = columns("時間がかかる三つの理由"); spec["page_number"] = json!(false);
    assert_eq!(number(&deck(Some("trust"), &[("columns", spec)]), "columns"), None);
    let mut spec = cover("検索の刷新計画", None); spec["page_number"] = json!(true);
    assert_eq!(number(&deck(Some("trust"), &[("cover", spec)]), "cover"), None);
}

#[test]
fn a_slide_number_in_another_font_is_not_worth_a_warning() {
    // No machine has this font, so every text of these decks is drawn in another one.
    let missing = "AISlide Deliberately Missing Font";
    for setup in [json!({"font_family":missing}), json!({"font_family":missing,"design_preset":"trust"})] {
        let new = request(json!({"op":"create_presentation","id":"fonts","title":"Fonts","setup":setup}));
        let document = try_compose(&new, &[("slide-1", columns("Three reasons"))]).unwrap();
        assert_eq!(element(slide(&document, "slide-1"), "c-page")["text"], "1");
        let reports = [
            ("preview", request(json!({"op":"preview_presentation","document":document}))["warnings"].clone()),
            ("preflight", request(json!({"op":"preflight_presentation","document":document}))["findings"].clone()),
            ("layout report", request(json!({"op":"measure_layout","deck":document["deck"]}))["issues"].clone()),
        ];
        for (name, entries) in reports {
            let warns = |id: &str| entries.as_array().unwrap().iter().filter(|entry| entry["code"] == "FONT_FALLBACK")
                .any(|entry| entry["element_id"] == id || entry["element_ids"] == json!([id]) || entry["message"].as_str().unwrap().starts_with(&format!("slide-1 / {id} ")));
            assert!(warns("c-title"), "{name}: a title in another font may need another look");
            assert!(!warns("c-page"), "{name}: {entries}");
        }
    }
}

#[test]
fn the_footer_of_a_composition_fills_the_footer_of_the_layout() {
    let with = |mut spec: Value| { spec["footer"] = json!("社外秘"); spec };
    for preset in PRESETS {
        let document = deck(Some(preset), &[("columns", with(columns("三つの理由"))), ("statement", with(statement("状態", "三十秒でたどり着ける"))), ("closing", with(closing("まとめ", "承認をお願いします", 2))), ("cover", with(cover("検索の刷新計画", Some("企画グループ")))), ("bare", columns("三つの理由"))]);
        for id in ["columns", "statement", "closing"] { assert_eq!(placeholder(element(slide(&document, id), "c-footer")), ("footer".into(), 11, true), "{preset} {id}"); }
        let cover = slide(&document, "cover");
        let (footer, meta) = (element(cover, "c-footer"), element(cover, "c-meta"));
        assert!(placeholder(footer).0.is_empty() && frame(footer)[1] >= bottom(meta), "{preset}: a cover has it below the date line");
        assert!(find(slide(&document, "bare"), "c-footer").is_none(), "{preset}: no empty text box");
        assert_eq!(findings(&document), Vec::<String>::new(), "{preset}");
    }
}

#[test]
fn a_long_footer_takes_the_smallest_size_before_it_is_refused() {
    let new = document(Some("trust"), &["columns"]);
    let sizes: Vec<Option<f64>> = (30..200).step_by(4).map(|count| {
        let mut spec = columns("三つの理由"); spec["footer"] = json!("出".repeat(count));
        match try_compose(&new, &[("columns", spec)]) { Ok(document) => Some(size(element(slide(&document, "columns"), "c-footer"))), Err(error) => { assert!(error.contains("overflows c-footer"), "{error}"); None } }
    }).collect();
    let mut steps = sizes.clone(); steps.dedup();
    assert!(matches!(steps.as_slice(), [Some(normal), Some(small), None] if *normal > *small && *small == 16.0), "{sizes:?}");
}

/// The footer of each slide, by its placeholder.
fn footers(document: &Value) -> Vec<Option<&str>> {
    document["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == "footer").map(|element| element["text"].as_str().unwrap())).collect()
}

fn set_field(document: &Value, master: &str, kind: &str, text: &str) -> Value {
    let deck = request(json!({"op":"set_design_field","deck":document["deck"],"field":{"master_id":master,"kind":kind,"reference_date":"2026-12-22","text":text}}));
    request(json!({"op":"new_document","id":"fields","deck":deck}))
}

#[test]
fn a_footer_for_the_whole_deck_appears_where_the_layouts_have_a_place_for_it() {
    let mut sourced = columns("三つの理由"); sourced["footer"] = json!("出典：社内調査");
    let made = deck(Some("trust"), &[("cover", cover("検索の刷新計画", None)), ("columns", sourced), ("closing", closing("まとめ", "承認をお願いします", 2))]);
    assert_eq!(footers(&made), [None, Some("出典：社内調査"), None], "a preset offers it and does not switch it on");
    let named = set_field(&made, "preset-master", "footer", "社外秘");
    assert_eq!(footers(&named), [None, Some("出典：社内調査"), Some("社外秘")], "a slide with a footer of its own keeps it");
    let longer = request(json!({"op":"edit_slides","document":named,"expected_revision":named["revision"],"operations":[{"op":"insert","id":"later","after":"closing","title":"later"}]}))["document"].clone();
    let longer = try_compose(&longer, &[("later", columns("三つの条件"))]).unwrap();
    assert_eq!(footers(&longer).last(), Some(&Some("社外秘")), "a slide composed later has it too");
    let next = request(json!({"op":"apply_design_preset","deck":longer["deck"],"preset_id":"pop"}));
    let next = request(json!({"op":"new_document","id":"next","deck":next}));
    assert_eq!(footers(&next), [None, Some("出典：社内調査"), Some("社外秘"), Some("社外秘")], "the next preset keeps the words");
    assert_eq!(request(json!({"op":"design_tokens","deck":next["deck"]}))["source"], "preset:pop");
    assert_eq!(findings(&next), Vec::<String>::new());
    let cleared = set_field(&next, "preset-master", "footer", "");
    assert_eq!(footers(&cleared), [None, Some("出典：社内調査"), None, None], "without words nothing is left on the slides");
}

/// Whether two elements lie on each other by more than a rounding.
fn meets(one: &Value, other: &Value) -> bool {
    let ([x, y, width, height], [left, top, wide, high]) = (frame(one), frame(other));
    (x + width).min(left + wide) - x.max(left) > 0.5 && (y + height).min(top + high) - y.max(top) > 0.5
}

/// Every slide and every layout has a date that is as large as the footer and lies on nothing but the ground.
fn dates_are_clear(document: &Value, name: &str) {
    let design = &document["deck"]["design"];
    let footer = element(&design["masters"][0], "preset-footer");
    let of = |owner: &Value| owner["elements"].as_array().unwrap().clone();
    let art = |layout: &Value| -> Vec<Value> { [Some(layout), (layout["hide_master_graphics"] != true).then(|| &design["masters"][0])].into_iter().flatten().flat_map(of).filter(|element| element["type"] != "text").collect() };
    let layouts = design["layouts"].as_array().unwrap();
    let slides = document["deck"]["slides"].as_array().unwrap().iter().map(|slide| (slide, layouts.iter().find(|layout| layout["id"] == slide["layout_id"]).unwrap()));
    for (owner, layout) in slides.chain(layouts.iter().map(|layout| (layout, layout))) {
        let (dates, others): (Vec<Value>, Vec<Value>) = of(owner).into_iter().chain(art(layout)).partition(|element| element["format"]["placeholder"]["kind"] == "date");
        assert_eq!(dates.len(), 1, "{name} {}", owner["id"]);
        assert_eq!((dates[0]["font_size"].as_f64(), frame(&dates[0])[3]), (footer["font_size"].as_f64(), frame(footer)[3]), "{name} {}", owner["id"]);
        let under: Vec<&Value> = others.iter().filter(|other| meets(other, &dates[0]) && !covers(other, frame(&dates[0]))).map(|other| &other["id"]).collect();
        assert!(under.is_empty(), "{name} {}: {:?} on {under:?}", owner["id"], frame(&dates[0]));
    }
}

/// The footer of a preset goes from margin to margin. A date that somebody adds stands beside or above it, and goes along when the deck gets another design.
#[test]
fn a_date_has_a_place_of_its_own_in_every_design() {
    let dressed = |document: &Value, preset: &str| { let deck = request(json!({"op":"apply_design_preset","deck":document["deck"],"preset_id":preset})); request(json!({"op":"new_document","id":"next","deck":deck})) };
    for (at, preset) in PRESETS.into_iter().enumerate() {
        let mut slides = family();
        for (_, spec) in slides.iter_mut().filter(|(name, _)| matches!(*name, "statement" | "columns" | "closing")) { spec["footer"] = json!("出典：社内調査"); }
        let made = set_field(&deck(Some(preset), &slides), "preset-master", "date", "");
        let opened = request(json!({"op":"open_presentation","id":"opened","base64":request(json!({"op":"export_presentation","document":made}))["base64"]}))["document"].clone();
        let next = PRESETS[(at + 1) % PRESETS.len()];
        for (name, document) in [(preset.to_owned(), made.clone()), (format!("{preset} to {next}"), dressed(&made, next)), (format!("{preset} to {next} from a file"), dressed(&opened, next))] {
            dates_are_clear(&document, &name);
            // The check names every date whose text a viewer may refresh.
            let others: Vec<String> = findings(&document).into_iter().filter(|finding| !finding.contains("FIELD_CACHED_TEXT")).collect();
            assert_eq!(others, Vec::<String>::new(), "{name}");
        }
    }
}

#[test]
fn numbers_and_footer_switched_on_in_the_design_reach_every_slide() {
    // The Studio asks for a field, keeps the design that comes back and saves it. The slides are made by hand, so none of them has a number.
    let field = |deck: &Value, kind: &str, text: &str| request(json!({"op":"set_design_field","deck":deck,"field":{"master_id":"preset-master","kind":kind,"reference_date":"2026-12-22","text":text}}))["design"].clone();
    let shown = |document: &Value| -> Vec<(Option<String>, Option<String>)> { document["deck"]["slides"].as_array().unwrap().iter().map(|slide| { let text = |kind: &str| slide["elements"].as_array().unwrap().iter().find(|element| element["format"]["placeholder"]["kind"] == kind).map(|element| element["text"].as_str().unwrap().to_owned()); (text("slide_number"), text("footer")) }).collect() };
    let mut made = document(Some("trust"), &["cover", "text", "blank"])["deck"].clone();
    for (slide, layout) in [("cover", "preset-cover"), ("text", "preset-title-content")] { made = request(json!({"op":"assign_layout","deck":made,"slide_id":slide,"layout_id":layout})); }
    let made = request(json!({"op":"new_document","id":"made","deck":made}));
    assert_eq!(shown(&made), [(None, None), (None, None), (None, None)]);
    let opened = request(json!({"op":"open_presentation","id":"opened","base64":request(json!({"op":"export_presentation","document":made}))["base64"]}))["document"].clone();
    for document in [&made, &opened] {
        let mut deck = document["deck"].clone();
        for (kind, text) in [("slide_number", ""), ("footer", "社外秘")] { let design = field(&deck, kind, text); deck = request(json!({"op":"update_design","deck":deck,"design":design})); }
        let edited = request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck","value":deck}]}}))["document"].clone();
        let expected = [(None, None), (Some("2".to_owned()), Some("社外秘".to_owned())), (Some("3".to_owned()), Some("社外秘".to_owned()))];
        assert_eq!(shown(&edited), expected);
        let again = request(json!({"op":"open_presentation","id":"again","base64":request(json!({"op":"export_presentation","document":edited}))["base64"]}))["document"].clone();
        assert_eq!(shown(&again), expected, "in the file too");
        assert_eq!(request(json!({"op":"design_tokens","deck":again["deck"]}))["source"], "preset:trust");
        // Both stay on under the next preset, and a slide that gets a layout then has them.
        let next = request(json!({"op":"apply_design_preset","deck":again["deck"],"preset_id":"stylish"}));
        let next = request(json!({"op":"assign_layout","deck":next,"slide_id":"cover","layout_id":"preset-two-columns"}));
        assert_eq!(shown(&json!({"deck":next}))[0], (Some("1".to_owned()), Some("社外秘".to_owned())));
    }
}

#[test]
fn a_number_drawn_on_a_slide_moves_to_the_place_the_deck_gives_to_numbers() {
    let numbers = |document: &Value| -> Vec<Vec<(String, String, bool)>> { document["deck"]["slides"].as_array().unwrap().iter().map(|slide| slide["elements"].as_array().unwrap().iter().filter(|element| element["format"]["placeholder"]["kind"] == "slide_number").map(|element| (element["id"].as_str().unwrap().into(), element["text"].as_str().unwrap().into(), placeholder(element).2)).collect()).collect() };
    let made = deck(None, &[("columns", columns("三つの理由")), ("closing", closing("まとめ", "承認をお願いします", 2))]);
    let own = |number: &str, follows: bool| vec![("c-page".to_owned(), number.to_owned(), follows)];
    assert_eq!(numbers(&made), [own("1", false), own("2", false)]);
    let placed = set_field(&made, "master-1", "slide_number", "");
    assert_eq!(numbers(&placed), [own("1", true), own("2", true)], "one number on each slide, now where the layout has it");
    for document in [&made, &placed] {
        let copied = request(json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"duplicate","slide_id":"columns","id":"copy"}]}))["document"].clone();
        assert_eq!(numbers(&copied).iter().flatten().map(|(_, number, _)| number.as_str()).collect::<Vec<_>>(), ["1", "2", "3"], "a copy shows its own place");
    }
}

#[test]
fn the_briefing_profile_keeps_its_frames_in_a_deck_with_a_preset() {
    let mut spec = columns("三つの理由"); spec["component_profile"] = json!("technical_briefing"); spec["footer"] = json!("出典：社内調査（合成データ）");
    for preset in PRESETS {
        let document = deck(Some(preset), &[("columns", spec.clone())]);
        let slide = slide(&document, "columns");
        assert_eq!(placeholder(element(slide, "c-title")), ("title".into(), 0, false), "{preset}: a title in the outline, in the look of the profile");
        let (page, footer) = (element(slide, "c-page"), element(slide, "c-footer"));
        assert_eq!((&page["text"], page["font_size"].as_f64()), (&json!("1"), Some(16.0)));
        assert!(frame(footer)[0] + frame(footer)[2] <= frame(page)[0], "{preset}: one line for both");
        assert_eq!(findings(&document), ["\"SMALL_TEXT\" 0 [\"c-footer\"]"], "{preset}: only the source line, which the profile sets at 14px");
    }
}

#[test]
fn only_pattern_mode_draws_a_slide_number() {
    let spec = json!({"title":"ブロック","blocks":[{"kind":"callout","text":"内容"}],"page_number":true});
    assert!(try_compose(&document(Some("trust"), &["blocks"]), &[("blocks", spec)]).unwrap_err().contains("page_number requires pattern mode"));
}

#[test]
fn stage_slides_come_back_from_a_file_as_they_were() {
    for preset in PRESETS.map(Some).into_iter().chain([None]) {
        let mut specs = family();
        specs.push(("long", section("Current state and three issues to solve", Some("02"), Some("Approach for the first half of FY2027, and three decisions we need from the executive board"))));
        let document = deck(preset, &specs);
        let exported = request(json!({"op":"export_presentation","document":document}));
        let answer = request(json!({"op":"open_presentation","id":"opened","base64":exported["base64"]}));
        // One remark comes with every file. With any other one the Studio opens its list of remarks each time somebody opens the deck.
        assert_eq!(answer["warnings"].as_array().unwrap().len(), 1, "{preset:?}: {}", answer["warnings"]);
        let opened = answer["document"].clone();
        for (before, after) in document["deck"]["slides"].as_array().unwrap().iter().zip(opened["deck"]["slides"].as_array().unwrap()) {
            assert_eq!(before["title"], after["title"], "{preset:?}");
            assert_eq!(before["elements"].as_array().unwrap().len(), after["elements"].as_array().unwrap().len(), "{preset:?} {}: {:?}", before["id"], ids(after));
            for (made, read) in before["elements"].as_array().unwrap().iter().zip(after["elements"].as_array().unwrap()) {
                assert_eq!(made["text"], read["text"], "{preset:?}");
                assert_eq!(made["format"]["placeholder"], read["format"]["placeholder"], "{preset:?} {}", made["id"]);
                assert_eq!(made["format"]["inherit_layout"] == true, read["format"]["inherit_layout"] == true, "{preset:?} {}", made["id"]);
                for (left, right) in frame(made).into_iter().zip(frame(read)) { assert!((left - right).abs() < 0.01, "{preset:?} {}: {left} and {right}", made["id"]); }
            }
        }
    }
}

#[test]
fn stage_slides_fit_pages_of_other_sizes() {
    for (width, height) in [(960, 720), (1920, 1080), (1000, 562)] {
        let mut new = document(None, &["cover", "section", "statement", "quote", "columns", "closing"]);
        new["deck"]["width"] = json!(width); new["deck"]["height"] = json!(height);
        for layout in new["deck"]["design"]["layouts"].as_array_mut().unwrap() { layout["elements"] = json!([]); }
        let new = request(json!({"op":"new_document","id":"canvas","deck":new["deck"]}));
        let document = try_compose(&new, &family()).unwrap_or_else(|error| panic!("{width}x{height}: {error}"));
        for slide in document["deck"]["slides"].as_array().unwrap() {
            for element in slide["elements"].as_array().unwrap() {
                let [x, y, w, h] = frame(element);
                assert!(x >= 0.0 && y >= 0.0 && x + w <= f64::from(width) + 0.01 && y + h <= f64::from(height) + 0.01, "{width}x{height} {} {}: {:?}", slide["id"], element["id"], frame(element));
            }
        }
        assert_eq!(findings(&document), Vec::<String>::new(), "{width}x{height}");
    }
}
