//! The advice about the design of a deck (`design_advice` of the preflight): every rule speaks beyond its limit and is silent on the other side.

use aislide_core::execute_request;
use serde_json::{json, Value};

fn text(id: &str, frame: [f64; 4], words: &str, size: f64) -> Value {
    json!({"type":"text","id":id,"x":frame[0],"y":frame[1],"width":frame[2],"height":frame[3],"text":words,"font_size":size,"color":"222222","bold":false})
}

fn card(id: &str, frame: [f64; 4], words: &str) -> Value {
    json!({"type":"shape","id":id,"preset":"rect","x":frame[0],"y":frame[1],"width":frame[2],"height":frame[3],"fill":"E8EEF7","stroke":"E8EEF7","stroke_width":0.0,"text":words,"font_size":20.0,"color":"222222","bold":false})
}

fn table(id: &str, frame: [f64; 4]) -> Value {
    json!({"type":"table","id":id,"x":frame[0],"y":frame[1],"width":frame[2],"height":frame[3],"font_size":18.0,"rows":[["Region","Orders"],["North","120"],["East","80"],["South","64"],["West","58"]]})
}

fn slide(id: &str, elements: Vec<Value>) -> Value {
    json!({"id":id,"title":format!("Slide {id}"),"background":"FFFFFF","notes":"","elements":elements})
}

fn title(words: &str) -> Value { text("title", [48.0, 40.0, 1184.0, 56.0], words, 36.0) }

/// A slide that no rule has anything to say about. Two in a row differ in their arrangement.
fn content(number: usize) -> Value {
    let (left, right) = if number % 2 == 0 { (48.0, 688.0) } else { (688.0, 48.0) };
    slide(&format!("s{number}"), vec![title(&format!("Orders grew in region {number}")), table("table", [left, 140.0, 544.0, 440.0]),
        text("body", [right, 140.0, 544.0, 440.0], "Most orders came from the north.\nThe west follows with half of them.\nNew shops open in spring.", 22.0)])
}

fn cover() -> Value { slide("cover", vec![text("title", [48.0, 240.0, 900.0, 120.0], "Orders by region", 60.0), text("by", [48.0, 400.0, 900.0, 40.0], "Sales, April 2027", 22.0)]) }

fn numbered(mut slide: Value) -> Value {
    slide["elements"].as_array_mut().unwrap().push(json!({"type":"text","id":"page","x":1136.0,"y":672.0,"width":96.0,"height":28.0,"text":"1","font_size":16.0,"color":"555555","bold":false,"format":{"placeholder":{"kind":"slide_number","index":12}}}));
    slide
}

fn report(slides: Vec<Value>, pages: &[usize]) -> Value {
    let deck = json!({"version":1,"title":"Advice","width":1280,"height":720,"slides":slides});
    let document = execute_request(json!({"op":"new_document","id":"advice","deck":deck})).unwrap();
    execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":pages}})).unwrap()
}

fn advice(slides: Vec<Value>, pages: &[usize]) -> Vec<Value> { report(slides, pages)["design_advice"].as_array().unwrap().clone() }

fn codes(advice: &[Value]) -> Vec<&str> { advice.iter().map(|piece| piece["code"].as_str().unwrap()).collect() }

/// The advice about one slide with this content below its title.
fn about(elements: Vec<Value>) -> Vec<Value> { advice(vec![slide("s1", std::iter::once(title("Orders grew in every region")).chain(elements).collect())], &[0]) }

fn piece<'a>(advice: &'a [Value], code: &str) -> &'a Value { advice.iter().find(|piece| piece["code"] == code).unwrap_or_else(|| panic!("no {code} in {:?}", codes(advice))) }

fn ids(piece: &Value) -> Vec<&str> { piece["element_ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect() }

#[test]
fn a_well_made_deck_gets_no_advice_and_advice_is_never_a_finding() {
    let mut slides = vec![cover()];
    slides.extend((1..=6).map(|number| numbered(content(number))));
    for pages in [vec![0, 1, 2, 3], vec![4, 5, 6]] {
        let report = report(slides.clone(), &pages);
        assert_eq!(report["design_advice"], json!([]));
        assert!(report["checks"].as_array().unwrap().contains(&json!("design_advice")));
    }
    // Neither a severity nor a finding: a deck with much to advise is as valid as any other.
    let report = report((1..=5).map(|number| slide(&format!("s{number}"), vec![title("Only a title")])).collect(), &[0, 1, 2]);
    let pieces = report["design_advice"].as_array().unwrap();
    assert!(!pieces.is_empty());
    for piece in pieces {
        assert!(piece.get("severity").is_none() && !piece["message"].as_str().unwrap().is_empty() && !piece["suggestions"].as_array().unwrap().is_empty(), "{piece}");
        assert!(!report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == piece["code"]), "{piece}");
    }
}

#[test]
fn a_deck_of_five_slides_wants_a_cover() {
    let deck = |count: usize| (1..=count).map(content).collect::<Vec<_>>();
    let said = advice(deck(5), &[3]);
    let opening = piece(&said, "DECK_WITHOUT_OPENING");
    assert_eq!((opening["page_indices"].clone(), opening["slide_ids"].clone()), (json!([0]), json!(["s1"])));
    assert!(!codes(&advice(deck(4), &[0])).contains(&"DECK_WITHOUT_OPENING"));
    let opened: Vec<Value> = std::iter::once(cover()).chain((1..=4).map(content)).collect();
    assert!(!codes(&advice(opened, &[0])).contains(&"DECK_WITHOUT_OPENING"));
}

#[test]
fn a_long_deck_wants_sections_and_page_numbers() {
    let deck = |count: usize, middle: Option<Value>| {
        let mut slides: Vec<Value> = std::iter::once(cover()).chain((1..count).map(content)).collect();
        if let Some(middle) = middle { slides[count / 2] = middle; }
        slides
    };
    let divider = slide("part", vec![text("title", [48.0, 280.0, 900.0, 80.0], "What comes next", 54.0)]);
    let agenda = { let mut agenda = content(20); agenda["title"] = json!("本日の内容"); agenda };
    assert!(codes(&advice(deck(12, None), &[0])).contains(&"DECK_WITHOUT_SECTIONS"));
    for quiet in [deck(11, None), deck(12, Some(divider)), deck(12, Some(agenda))] { assert!(!codes(&advice(quiet, &[0])).contains(&"DECK_WITHOUT_SECTIONS")); }

    assert!(codes(&advice(deck(10, None), &[0])).contains(&"NO_PAGE_NUMBERS"));
    assert!(!codes(&advice(deck(9, None), &[0])).contains(&"NO_PAGE_NUMBERS"));
    assert!(!codes(&advice(deck(10, Some(numbered(content(5)))), &[0])).contains(&"NO_PAGE_NUMBERS"));
}

#[test]
fn slides_in_a_row_with_nothing_but_text_or_with_one_arrangement_are_named() {
    let words = |number: usize| slide(&format!("w{number}"), vec![title(&format!("Point {number}")), text("body", [48.0, 140.0, 1184.0, 440.0], "One thought.\nAnother thought that goes with it.\nA third one.\nAnd what follows from them.\nWho does it.\nBy when.\nWhat it costs.\nWhat we need.", 26.0)]);
    let said = advice(vec![cover(), words(1), words(2), words(3), content(1)], &[0]);
    assert_eq!(piece(&said, "TEXT_ONLY_RUN")["page_indices"], json!([1, 2, 3]));
    assert!(!codes(&said).contains(&"SAME_ARRANGEMENT_RUN"), "text slides are said to be alike only once");
    for quiet in [vec![cover(), words(1), words(2), content(1)], vec![words(1), words(2), cover(), words(3)]] { assert!(!codes(&advice(quiet, &[0])).contains(&"TEXT_ONLY_RUN")); }

    let same = |count: usize| (1..=count).map(|number| content(number * 2)).collect::<Vec<_>>();
    assert_eq!(piece(&advice(same(4), &[0]), "SAME_ARRANGEMENT_RUN")["page_indices"], json!([0, 1, 2, 3]));
    assert!(!codes(&advice(same(3), &[0])).contains(&"SAME_ARRANGEMENT_RUN"));
}

#[test]
fn titles_that_jump_or_change_their_size_are_named_and_a_title_somewhere_else_is_not() {
    let deck = |shift: f64, sizes: [f64; 5]| (1..=5).zip(sizes).map(|(number, size)| {
        let mut slide = content(number);
        slide["elements"][0]["font_size"] = json!(size);
        if number == 3 { slide["elements"][0]["y"] = json!(40.0 + shift); }
        slide
    }).collect::<Vec<_>>();
    let one = [36.0; 5];
    let said = advice(deck(10.0, one), &[0]);
    assert_eq!((piece(&said, "TITLE_JUMPS")["page_indices"].clone(), ids(piece(&said, "TITLE_JUMPS"))), (json!([2]), vec!["title"]));
    for shift in [0.0, 3.0, 120.0] { assert!(!codes(&advice(deck(shift, one), &[0])).contains(&"TITLE_JUMPS"), "{shift}"); }
    assert!(piece(&advice(deck(0.0, [36.0, 32.0, 28.0, 36.0, 36.0]), &[0]), "TITLE_SIZES")["message"].as_str().unwrap().contains("28, 32, 36"));
    assert!(!codes(&advice(deck(0.0, [36.0, 32.0, 32.0, 36.0, 36.0]), &[0])).contains(&"TITLE_SIZES"));
}

#[test]
fn more_than_two_fonts_beside_those_of_the_theme_are_named() {
    let fonts = |families: [&str; 3]| {
        let mut slide = content(1);
        for (index, family) in families.iter().enumerate().filter(|(_, family)| !family.is_empty()) {
            let mut extra = text(&format!("extra{index}"), [48.0, 590.0 + index as f64 * 18.0, 400.0, 16.0], "Note", 16.0);
            extra["format"] = json!({"font_family": family});
            slide["elements"].as_array_mut().unwrap().push(extra);
        }
        advice(vec![slide], &[0])
    };
    assert!(piece(&fonts(["Arial", "Georgia", "Impact"]), "MANY_FONTS")["message"].as_str().unwrap().contains("Arial, Georgia, Impact"));
    assert!(!codes(&fonts(["Arial", "Georgia", ""])).contains(&"MANY_FONTS"));
}

#[test]
fn a_row_of_boxes_with_few_words_is_named_once_and_one_short_box_beside_full_ones_is_not() {
    let long = "The first shop opened in May and sold more than planned from the first week on, although the street was closed for repairs. It now has three people and stays open until eight in the evening. The second one follows in the autumn, at the station, with the same people and the same goods, and a third one is planned for the spring of the next year.";
    let row = |words: [&str; 3]| about(words.iter().enumerate().map(|(index, words)| card(&format!("card{index}"), [48.0 + 400.0 * index as f64, 140.0, 384.0, 440.0], words)).collect());
    let said = row(["Open", "Closed", "Planned"]);
    assert_eq!(codes(&said).iter().filter(|code| **code == "BOX_MOSTLY_EMPTY").count(), 1);
    assert_eq!(ids(piece(&said, "BOX_MOSTLY_EMPTY")), ["card0", "card1", "card2"]);
    assert!(!codes(&row([long, "Closed", "Planned"])).contains(&"BOX_MOSTLY_EMPTY"));
    // Composition makes boxes a little higher than their words need. The height of two lines depends on the fonts of the computer.
    let two = |height: f64| about(vec![card("card", [48.0, 140.0, 400.0, height], "Open\nuntil eight"), table("table", [688.0, 140.0, 544.0, 440.0])]);
    let filled: f64 = piece(&two(440.0), "BOX_MOSTLY_EMPTY")["message"].as_str().unwrap().split("fill ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let words = filled * 4.4;
    assert!(codes(&two((words / 0.26).max(181.0))).contains(&"BOX_MOSTLY_EMPTY") && !codes(&two(words / 0.34)).contains(&"BOX_MOSTLY_EMPTY"), "{filled}");
    // Low boxes, such as a band with one line, are never empty.
    assert!(!codes(&about(vec![card("band", [48.0, 140.0, 1184.0, 160.0], "Open"), table("table", [48.0, 320.0, 1184.0, 260.0])])).contains(&"BOX_MOSTLY_EMPTY"));
}

#[test]
fn a_slide_with_little_below_its_title_is_named_unless_it_is_a_stage_slide() {
    assert!(piece(&about(vec![]), "SLIDE_MOSTLY_EMPTY")["message"].as_str().unwrap().contains("Nothing stands below the title"));
    assert!(codes(&about(vec![text("body", [48.0, 140.0, 1184.0, 440.0], "Two lines\nof text", 20.0)])).contains(&"SLIDE_MOSTLY_EMPTY"), "the frame of a text is not its content");
    assert!(!codes(&about(vec![table("table", [48.0, 140.0, 1184.0, 240.0])])).contains(&"SLIDE_MOSTLY_EMPTY"));
    let statement = slide("s2", vec![text("title", [48.0, 280.0, 1184.0, 90.0], "We open in spring", 64.0)]);
    assert!(!codes(&advice(vec![content(1), statement], &[1])).contains(&"SLIDE_MOSTLY_EMPTY"));
}

#[test]
fn columns_without_boxes_are_measured_with_the_lines_between_them() {
    let columns = |words: [&str; 3], line: f64| {
        let mut elements: Vec<Value> = words.iter().enumerate().map(|(index, words)| text(&format!("column{index}"), [60.0 + 400.0 * index as f64, 220.0, 340.0, 120.0], words, 24.0)).collect();
        elements.extend([430.0, 830.0].iter().enumerate().map(|(index, x)| json!({"type":"rect","id":format!("line{index}"),"x":x,"y":200.0,"width":1.0,"height":line,"fill":"888888"})));
        about(elements)
    };
    let (said, names) = (["Prices stay\nas they are", "Shops open\nuntil eight", "Three people\nare hired"], ["Price", "Shops", "People"]);
    assert!(!codes(&columns(said, 160.0)).contains(&"SLIDE_MOSTLY_EMPTY"));
    // Three names say little, however long the lines beside them are, and little height stays little.
    assert!(codes(&columns(names, 160.0)).contains(&"SLIDE_MOSTLY_EMPTY") && codes(&columns(said, 80.0)).contains(&"SLIDE_MOSTLY_EMPTY"));
}

#[test]
fn a_crowded_slide_is_named_by_the_length_of_its_words() {
    let filled = |count: usize| about(vec![text("body", [48.0, 120.0, 1184.0, 520.0], &"あ".repeat(count), 18.0)]);
    assert!(codes(&filled(450)).contains(&"SLIDE_CROWDED"));
    assert!(!codes(&filled(430)).contains(&"SLIDE_CROWDED"));
}

#[test]
fn a_second_headline_is_named_and_a_large_number_or_a_subtitle_is_not() {
    let beside = |words: &str, size: f64| about(vec![text("second", [48.0, 140.0, 1184.0, 80.0], words, size), table("table", [48.0, 260.0, 1184.0, 320.0])]);
    assert_eq!(ids(piece(&beside("The west follows with half of them", 34.0), "SECOND_HEADLINE")), ["second"]);
    for (words, size) in [("The west follows with half of them", 28.0), ("The west follows with half of them", 56.0), ("+42 %", 36.0)] { assert!(!codes(&beside(words, size)).contains(&"SECOND_HEADLINE"), "{words} {size}"); }
}

#[test]
fn a_title_of_three_lines_and_a_title_said_twice_are_named() {
    let titled = |words: &str| {
        let mut slide = content(1);
        slide["elements"][0] = text("title", [48.0, 16.0, 1184.0, 120.0], words, 30.0);
        slide
    };
    let sentence = "Orders grew in every region of the country during the last year";
    assert_eq!(ids(piece(&advice(vec![titled(&[sentence; 3].join(", and "))], &[0]), "LONG_TITLE")), ["title"]);
    assert!(!codes(&advice(vec![titled(sentence)], &[0])).contains(&"LONG_TITLE"));

    let labelled = |words: &str| about(vec![text("label", [48.0, 130.0, 1184.0, 30.0], words, 20.0), table("table", [48.0, 180.0, 1184.0, 400.0])]);
    assert_eq!(ids(piece(&labelled("Orders grew in  EVERY region"), "TITLE_REPEATED")), ["label"]);
    assert!(!codes(&labelled("Orders per month")).contains(&"TITLE_REPEATED"));
}

#[test]
fn more_than_six_sizes_of_text_are_named() {
    let with = |sizes: &[f64]| about(sizes.iter().enumerate().map(|(index, size)| text(&format!("t{index}"), [48.0, 130.0 + 72.0 * index as f64, 1100.0, 44.0], "A line of words", *size)).collect());
    assert!(codes(&with(&[16.0, 18.0, 20.0, 22.0, 24.0, 26.0])).contains(&"MANY_TEXT_SIZES"));
    assert!(!codes(&with(&[16.0, 18.0, 20.0, 22.0, 24.0, 24.0])).contains(&"MANY_TEXT_SIZES"));
}

#[test]
fn boxes_a_little_off_their_line_and_uneven_gaps_are_named() {
    let words = "The first shop opened in May and sold more than planned. It now has three people and stays open until eight in the evening, on Fridays until ten.";
    let row = |tops: [f64; 3], lefts: [f64; 3]| about((0..3).map(|index| card(&format!("card{index}"), [lefts[index], tops[index], 360.0, 300.0], words)).collect());
    let even = [48.0, 448.0, 848.0];
    let said = row([140.0, 146.0, 140.0], even);
    assert!(piece(&said, "NEARLY_ALIGNED")["message"].as_str().unwrap().contains("6 px") && ids(piece(&said, "NEARLY_ALIGNED")).contains(&"card1"));
    for quiet in [[140.0, 140.0, 140.0], [140.0, 141.0, 140.0], [140.0, 180.0, 140.0]] { assert!(!codes(&row(quiet, even)).contains(&"NEARLY_ALIGNED"), "{quiet:?}"); }
    assert_eq!(ids(piece(&row([140.0; 3], [48.0, 428.0, 848.0]), "UNEVEN_GAPS")), ["card0", "card1", "card2"]);
    assert!(!codes(&row([140.0; 3], even)).contains(&"UNEVEN_GAPS"));

    // Nobody sees where the frame of a text ends, only where its words begin or where their middle is.
    let texts = |frames: [(f64, f64); 3]| about(frames.iter().enumerate().map(|(index, (x, width))| text(&format!("text{index}"), [*x, 140.0, *width, 300.0], words, 24.0)).collect());
    for (even, frames) in [(true, [(48.0, 360.0), (448.0, 330.0), (848.0, 300.0)]), (true, [(58.0, 340.0), (463.0, 330.0), (868.0, 320.0)]), (false, [(48.0, 340.0), (428.0, 330.0), (848.0, 320.0)])] {
        assert_eq!(!codes(&texts(frames)).contains(&"UNEVEN_GAPS"), even, "{frames:?}");
    }
    // The words of a card below its head are no gap between two heads.
    let heads = |bodies: bool| about([(140.0, 100.0), (296.0, 120.0), (472.0, 110.0)].iter().enumerate().flat_map(|(index, (y, height))| {
        let body = bodies.then(|| card(&format!("body{index}"), [48.0, y + 44.0, 1184.0, *height], words));
        body.into_iter().chain([card(&format!("head{index}"), [48.0, *y, 1184.0, 44.0], "Shops")])
    }).collect());
    assert!(codes(&heads(false)).contains(&"UNEVEN_GAPS") && !codes(&heads(true)).contains(&"UNEVEN_GAPS"));
}

#[test]
fn words_at_the_edge_of_the_page_are_named_and_lines_at_its_foot_are_not() {
    let at = |x: f64, y: f64| about(vec![text("note", [x, y, 300.0, 30.0], "Words", 20.0), table("table", [48.0, 180.0, 1184.0, 400.0])]);
    assert_eq!(ids(piece(&at(4.0, 130.0), "CLOSE_TO_EDGE")), ["note"]);
    for (x, y) in [(20.0, 130.0), (4.0, 680.0)] { assert!(!codes(&at(x, y)).contains(&"CLOSE_TO_EDGE"), "{x} {y}"); }
}

#[test]
fn lines_that_end_inside_a_word_or_leave_one_character_are_named() {
    let drawn = |words: &str, width: f64| about(vec![text("note", [48.0, 130.0, width, 120.0], words, 24.0), table("table", [48.0, 270.0, 1184.0, 320.0])]);
    // Eleven characters of 24 px: too wide for a box of 200 px, and one too many for one of 250 px.
    let divided = drawn("インフラストラクチャー", 200.0);
    assert!(piece(&divided, "LINE_ENDS")["message"].as_str().unwrap().contains("note divides \"インフラストラクチャー\""), "{divided:?}");
    let alone = drawn("新しい店を春に開きます", 250.0);
    assert!(piece(&alone, "LINE_ENDS")["message"].as_str().unwrap().contains("note leaves \"す\" alone on its last line"), "{alone:?}");
    for words in ["インフラストラクチャー", "新しい店を春に開きます", "New shops open in spring"] { assert!(!codes(&drawn(words, 600.0)).contains(&"LINE_ENDS"), "{words}"); }
    // A word of its own below a short line is where a reader pauses, but it is lost below a long one.
    for (words, characters) in [("請求書の発行", 4.5), ("問い合わせの受付", 6.5), ("内容を示す", 3.5)] {
        let said = drawn(words, 24.0 * characters);
        assert!(!codes(&said).contains(&"LINE_ENDS"), "{words}: {said:?}");
    }
    let lost = drawn("新しい仕組みによる毎月の請求書の発行", 24.0 * 16.5);
    assert!(piece(&lost, "LINE_ENDS")["message"].as_str().unwrap().contains("note leaves \"発行\" alone on its last line"), "{lost:?}");
    // A list keeps its mark out of the comparison, and a break between two words is one where a reader pauses.
    let mut listed = text("note", [48.0, 130.0, 220.0, 120.0], "New shops open in spring", 24.0);
    listed["format"] = json!({"bullet": "bullet"});
    assert!(!codes(&about(vec![listed, table("table", [48.0, 270.0, 1184.0, 320.0])])).contains(&"LINE_ENDS"));
}

/// Boxes of these heights on one foot, 100 px apart, with these words above and below them.
fn upright(heights: &[f64], above: &[&str], below: &[&str]) -> Vec<Value> {
    let mut elements = Vec::new();
    for (index, height) in heights.iter().enumerate() {
        let x = 96.0 + 100.0 * index as f64;
        elements.push(json!({"type":"rect","id":format!("bar{index}"),"x":x,"y":560.0 - height,"width":64.0,"height":height,"fill":"@accent1"}));
        if let Some(words) = above.get(index) { elements.push(text(&format!("value{index}"), [x - 18.0, 526.0 - height, 100.0, 30.0], words, 20.0)); }
        if let Some(words) = below.get(index) { elements.push(text(&format!("name{index}"), [x - 18.0, 566.0, 100.0, 30.0], words, 20.0)); }
    }
    elements
}

#[test]
fn a_chart_drawn_from_boxes_is_named_and_stairs_and_cards_are_not() {
    let named = |elements: Vec<Value>| { let said = about(elements); said.iter().find(|piece| piece["code"] == "CHART_DRAWN_BY_HAND").map(|piece| ids(piece).into_iter().map(str::to_owned).collect::<Vec<_>>()) };
    let bars = |count: usize| Some((0..count).map(|index| format!("bar{index}")).collect::<Vec<_>>());
    // The numbers stand above the bars; the months below them are numbers as well and rise with nothing.
    let heights = [72.0, 108.0, 186.0, 264.0, 234.0, 312.0];
    let (values, months) = (["12件", "18件", "31件", "44件", "39件", "52件"], ["4月", "5月", "6月", "7月", "8月", "9月"]);
    let chart = upright(&heights, &values, &months);
    assert_eq!(named(chart.clone()), bars(6));
    assert_eq!(named(vec![json!({"type":"group","id":"chart","x":0.0,"y":0.0,"width":1280.0,"height":720.0,"view_width":1280.0,"view_height":720.0,"children":chart})]), bars(6), "in a group as well");
    assert_eq!(named(upright(&[120.0, 60.0, 240.0], &[], &["1,200", "600", "２，４００"])), bars(3), "below them, with other digits");
    // Bars that lie: their own words are the numbers, and each stands before the track of the whole.
    let lying = |widths: [f64; 4], numbers: [&str; 4]| (0..4).flat_map(|index| {
        let bar = |id: String, width: f64, fill: &str, words: &str| json!({"type":"shape","id":id,"preset":"roundRect","x":400.0,"y":160.0 + 90.0 * index as f64,"width":width,"height":28.0,"fill":fill,"stroke":fill,"stroke_width":0.0,"text":words,"font_size":16.0,"color":"FFFFFF","bold":false});
        [bar(format!("track{index}"), 600.0, "@lt2", ""), bar(format!("bar{index}"), widths[index], "@accent1", numbers[index])]
    }).collect::<Vec<_>>();
    assert_eq!(named(lying([600.0, 300.0, 250.0, 150.0], ["24.0%", "12.0%", "10.0%", "6.0%"])), bars(4));

    for quiet in [
        upright(&heights, &["52", "12", "31", "18", "44", "39"], &[]),
        upright(&heights, &[], &[]),
        // Steps count on, and so do years.
        upright(&[100.0, 200.0, 300.0], &["1", "2", "3"], &[]),
        upright(&[100.0, 200.0, 300.0], &["2025年", "2026年", "2027年"], &[]),
        // Boxes of one height are cards, and two bars are no chart.
        upright(&[200.0, 200.0, 200.0], &["10", "20", "30"], &[]),
        upright(&[100.0, 200.0], &["10", "20"], &[]),
        lying([600.0, 300.0, 250.0, 150.0], ["6.0%", "10.0%", "12.0%", "24.0%"]),
    ] { assert_eq!(named(quiet), None); }
}

#[test]
fn colors_that_the_theme_does_not_have_are_named_in_a_deck_of_ones_own() {
    let deck = |fills: &[&str]| fills.iter().enumerate().map(|(index, fill)| slide(&format!("s{index}"), vec![title(&format!("Orders grew in region {index}")), json!({"type":"rect","id":format!("area{index}"),"x":48.0,"y":160.0,"width":600.0,"height":400.0,"fill":fill})])).collect::<Vec<_>>();
    let named = |slides: Vec<Value>| advice(slides, &[0]).into_iter().find(|piece| piece["code"] == "COLORS_OUTSIDE_THEME");
    let piece = named(deck(&["C2189A", "0B7A9B", "c2189a", "FFFFFF"])).unwrap();
    assert_eq!((piece["page_indices"].clone(), piece["element_ids"].clone()), (json!([0, 1, 2]), json!(["area0", "area1", "area2"])));
    assert!(piece["message"].as_str().unwrap().starts_with("3 elements have colors that are not in the theme (0B7A9B, C2189A)"), "{piece}");
    assert!(named(deck(&["C2189A"; 6])).is_some(), "one color all through the deck");
    // The default theme has 087F73, CF5847 and 416CA5: the first two fills are a shade and a tint of them.
    for quiet in [&["055A52", "E9ABA2", "416CA5", "@accent2", "@accent3"][..], &["C2189A"; 5], &["C2189A", "0B7A9B"], &["222222", "8A8F94", "E8EEF7", "D5E0EA"]] { assert_eq!(named(deck(quiet)), None, "{quiet:?}"); }
    // Words, lines and the bars of a chart have colors too, and a part has those that it was given.
    let words = |color: &str| json!({"type":"text","id":"note","x":48.0,"y":160.0,"width":600.0,"height":40.0,"text":"One point","font_size":22.0,"color":"@dk1","bold":false,"format":{"paragraphs":[{"runs":[{"text":"One ","style":{}},{"text":"point","style":{"color":color}}]}]}});
    let line = |color: &str| json!({"type":"connector","id":"line","x":48.0,"y":300.0,"width":600.0,"height":1.0,"color":color,"stroke_width":2.0,"arrow":false});
    let chart = |color: &str| json!({"type":"chart","id":"chart","x":48.0,"y":320.0,"width":600.0,"height":280.0,"kind":"column","categories":["A","B"],"series":[{"name":"Orders","values":[1.0,2.0],"color":color}]});
    let mixed = |colors: [&str; 3]| vec![slide("s", vec![title("Orders grew in every region"), words(colors[0]), line(colors[1]), chart(colors[2])])];
    assert_eq!(named(mixed(["C2189A", "0B7A9B", "C2189A"])).unwrap()["element_ids"], json!(["note", "line", "chart"]));
    assert_eq!(named(mixed(["C2189A", "0B7A9B", "@accent1"])), None);

    // The same slides from a file are what somebody else chose.
    let document = execute_request(json!({"op":"new_document","id":"advice","deck":{"version":1,"title":"Advice","width":1280,"height":720,"slides":deck(&["C2189A", "0B7A9B", "C2189A"])}})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"advice","base64":saved["base64"]})).unwrap()["document"].clone();
    let report = execute_request(json!({"op":"preflight_presentation","document":opened,"options":{"page_indices":[0]}})).unwrap();
    assert!(!codes(report["design_advice"].as_array().unwrap()).contains(&"COLORS_OUTSIDE_THEME"));
}

/// The cells of a table have colors as shapes do. What nobody sees is no color of the slide: behind a merged cell, on blank words, and in a line without a width.
#[test]
fn cells_and_words_outside_the_theme_are_named_where_they_show() {
    let named = |elements: Vec<Value>| about(elements).into_iter().find(|piece| piece["code"] == "COLORS_OUTSIDE_THEME").map(|piece| piece["element_ids"].clone());
    let tables = |format: &dyn Fn(&str) -> Value| ["C2189A", "0B7A9B", "C2189A"].iter().enumerate().map(|(index, color)| {
        let mut table = table(&format!("table{index}"), [48.0 + 400.0 * index as f64, 140.0, 360.0, 440.0]);
        table["format"] = format(color);
        table
    }).collect::<Vec<_>>();
    let cell = |style: Value| json!({"cells":[{"row":1,"column":1,"style":style}]});
    let words = |text: &str, style: Value| json!({"text_format":{"paragraphs":[{"runs":[{"text":text,"style":style}]}]}});
    let all = Some(json!(["table0", "table1", "table2"]));
    assert_eq!(named(tables(&|color| cell(json!({"fill":color})))), all);
    assert_eq!(named(tables(&|color| cell(json!({"text_style":{"color":color}})))), all);
    assert_eq!(named(tables(&|color| cell(words("120", json!({"color":color}))))), all);
    assert_eq!(named(tables(&|color| cell(json!({"outline":{"color":color,"width":1}})))), all);
    assert_eq!(named(tables(&|color| cell(json!({"outline":{"color":color,"width":0}})))), None);
    let covered = |mut slides: Vec<Value>| { for table in &mut slides { table["rows"][1][1] = json!(""); } slides };
    assert_eq!(named(covered(tables(&|color| json!({"merges":[{"row":1,"column":0,"row_span":1,"col_span":2}],"cells":[{"row":1,"column":1,"style":{"fill":color}}]})))), None);
    // A shape says a color for its words also when it has none, and so does a space between two words.
    let shapes = |change: &dyn Fn(&mut Value, &str)| ["C2189A", "0B7A9B", "C2189A"].iter().enumerate().map(|(index, color)| {
        let mut shape = card(&format!("shape{index}"), [48.0 + 400.0 * index as f64, 140.0, 360.0, 440.0], "Two words");
        change(&mut shape, color);
        shape
    }).collect::<Vec<_>>();
    assert_eq!(named(shapes(&|shape, color| shape["color"] = json!(color))), Some(json!(["shape0", "shape1", "shape2"])));
    assert_eq!(named(shapes(&|shape, color| { shape["color"] = json!(color); shape["text"] = json!(""); })), None);
    assert_eq!(named(shapes(&|shape, color| shape["stroke"] = json!(color))), None);
    assert_eq!(named(shapes(&|shape, color| shape["format"] = json!({"paragraphs":[{"runs":[{"text":"Two","style":{}},{"text":" ","style":{"color":color,"highlight":color}},{"text":"words","style":{}}]}]}))), None);
    assert_eq!(named(shapes(&|shape, color| shape["format"] = json!({"paragraphs":[{"runs":[{"text":"Two ","style":{}},{"text":"words","style":{"highlight":color}}]}]}))), Some(json!(["shape0", "shape1", "shape2"])));
}

#[test]
fn boxes_with_a_strong_line_along_one_edge_are_named() {
    let rect = |id: &str, frame: [f64; 4], fill: &str| json!({"type":"rect","id":id,"x":frame[0],"y":frame[1],"width":frame[2],"height":frame[3],"fill":fill});
    let named = |elements: Vec<Value>| about(elements).into_iter().find(|piece| piece["code"] == "BOXES_WITH_EDGE_LINE");
    // Two boxes with words, each with this line: from the corner of its box, its size and its color.
    let boxes = |line: [f64; 4], fill: &str| [48.0, 400.0].iter().enumerate().flat_map(|(index, left)| {
        vec![card(&format!("box{index}"), [*left, 160.0, 320.0, 160.0], "Fewer calls and shorter waiting times for everybody"), rect(&format!("line{index}"), [left + line[0], 160.0 + line[1], line[2], line[3]], fill)]
    }).collect::<Vec<_>>();
    let piece = named(boxes([0.0, 0.0, 320.0, 4.0], "1D5093")).unwrap();
    assert_eq!((ids(&piece), piece["page_indices"].clone()), (vec!["box0", "box1"], json!([0])));
    assert!(piece["message"].as_str().unwrap().starts_with("2 boxes have a strong line along their left or top edge"), "{piece}");
    // At the left, beside the box, shorter than it, and in a color of the theme.
    for (line, fill) in [([0.0, 0.0, 6.0, 160.0], "1D5093"), ([-6.0, 0.0, 6.0, 160.0], "@accent1"), ([0.0, 12.0, 4.0, 136.0], "C92D32")] { assert!(named(boxes(line, fill)).is_some(), "{line:?}"); }
    // A quiet line, one at the foot, one between the words, a short mark and a head with room for words.
    for (line, fill) in [([0.0, 0.0, 320.0, 4.0], "D5DCE6"), ([0.0, 0.0, 320.0, 1.0], "1D5093"), ([0.0, 156.0, 320.0, 4.0], "1D5093"), ([24.0, 60.0, 272.0, 3.0], "1D5093"), ([0.0, 0.0, 72.0, 4.0], "1D5093"), ([0.0, 0.0, 320.0, 36.0], "1D5093")] {
        assert_eq!(named(boxes(line, fill)), None, "{line:?} {fill}");
    }
    // One box is an emphasis, a line without a box a mark, and an area without words no box.
    assert_eq!(named(boxes([0.0, 0.0, 320.0, 4.0], "1D5093").into_iter().take(2).collect()), None);
    assert_eq!(named((0..3).flat_map(|index| { let top = 160.0 + index as f64 * 120.0; vec![rect(&format!("line{index}"), [48.0, top, 4.0, 80.0], "1D5093"), text(&format!("text{index}"), [64.0, top, 600.0, 80.0], "Fewer calls and shorter waiting times", 22.0)] }).collect()), None);
    assert_eq!(named((0..2).flat_map(|index| { let left = 48.0 + index as f64 * 400.0; vec![rect(&format!("area{index}"), [left, 160.0, 320.0, 160.0], "E8EEF7"), rect(&format!("line{index}"), [left, 160.0, 320.0, 4.0], "1D5093")] }).collect()), None);
    // A frame without a fill is a box as well, and a connector is a line.
    let framed = [48.0, 400.0].iter().enumerate().flat_map(|(index, left)| {
        let mut frame = card(&format!("box{index}"), [*left, 160.0, 320.0, 160.0], "Fewer calls and shorter waiting times");
        frame["fill"] = json!("none"); frame["stroke"] = json!("B8C0CC"); frame["stroke_width"] = json!(1.0);
        vec![frame, json!({"type":"connector","id":format!("line{index}"),"x":left,"y":160.0,"width":320.0,"height":1.0,"color":"1D5093","stroke_width":4.0,"arrow":false})]
    }).collect::<Vec<_>>();
    assert!(named(framed).is_some());

    // The same slide from a file is what somebody else chose.
    let deck = json!({"version":1,"title":"Advice","width":1280,"height":720,"slides":[slide("s1", std::iter::once(title("Orders grew in every region")).chain(boxes([0.0, 0.0, 320.0, 4.0], "1D5093")).collect())]});
    let document = execute_request(json!({"op":"new_document","id":"advice","deck":deck})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"advice","base64":saved["base64"]})).unwrap()["document"].clone();
    let report = execute_request(json!({"op":"preflight_presentation","document":opened,"options":{"page_indices":[0]}})).unwrap();
    assert!(!codes(report["design_advice"].as_array().unwrap()).contains(&"BOXES_WITH_EDGE_LINE"));
}

/// Composing leaves more room between two slots than between the cards of one, sets a text without a card a little higher than the cards beside it, and a
/// longer number smaller on the line of the others. None of that is a fault. What somebody moves on such a slide is one.
#[test]
fn what_composing_sets_apart_is_no_fault_and_what_somebody_moves_is_one() {
    let words = |paragraphs: &[&str]| json!({"kind":"text","paragraphs":paragraphs.iter().map(|words| json!({"runs":[{"text":words}]})).collect::<Vec<_>>()});
    let cards = |items: [(&str, &str); 2]| json!({"kind":"cards","items":items.map(|(label, detail)| json!({"label":label,"detail":detail}))});
    let metric = |value: &str, label: &str| json!({"kind":"metric","value":value,"label":label,"detail":""});
    let (first, second, third) = (("窓口をまとめる", "入口を一つにする。"), ("資料を整える", "新しい資料だけを残す。"), ("担当を決める", "部門ごとに一人を決める。"));
    let specs = [
        json!({"title":"検索の刷新で変わること","pattern":{"id":"split/1-1"},"slots":{"left":cards([first, second]),"right":cards([second, third])}}),
        json!({"title":"検索の刷新で変わること","pattern":{"id":"split/1-3"},"slots":{"rail":words(&["入口を一つにする。", "新しい資料だけを残す。"]),"content":cards([first, second])}}),
        json!({"title":"検索の刷新で変わること","pattern":{"id":"columns/5-compact"},"slots":{"item-1":metric("94%", "満足した人"),"item-2":metric("1,200万円", "年間の費用"),"item-3":metric("-47%", "問い合わせ"),"item-4":metric("2.4倍", "検索の回数"),"item-5":metric("45,900", "探した時間")}}),
    ];
    let places = |document: &Value| -> Vec<Value> {
        let report = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
        report["design_advice"].as_array().unwrap().iter().filter(|piece| ["NEARLY_ALIGNED", "UNEVEN_GAPS"].contains(&piece["code"].as_str().unwrap())).cloned().collect()
    };
    for preset in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
        let new = execute_request(json!({"op":"create_presentation","id":"advice","title":"Advice","setup":{"design_preset":preset}})).unwrap();
        for (index, spec) in specs.iter().enumerate() {
            let document = execute_request(json!({"op":"apply_operations","document":new,"expected_revision":0,"expected_hash":new["hash"],"operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":spec}]})).unwrap()["document"].clone();
            assert_eq!(places(&document), Vec::<Value>::new(), "{preset}, slide {index}");
            if index > 0 { continue; }
            for (x, y, code) in [(10.0, 0.0, "UNEVEN_GAPS"), (0.0, 7.0, "NEARLY_ALIGNED")] {
                let slide = &document["deck"]["slides"][0];
                let ids: Vec<&str> = slide["elements"].as_array().unwrap().iter().filter_map(|element| element["id"].as_str().filter(|id| id.starts_with("c-right-c1"))).collect();
                let operation = json!({"op":"translate","ids":ids,"dx":-x,"dy":y});
                let moved = execute_request(json!({"op":"edit_selection","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","operation":operation})).unwrap()["transaction"]["document"].clone();
                // In a design with wide margins the cards of a slot stand below each other, and either move misses a common line.
                let code = if preset == "luxury" { "NEARLY_ALIGNED" } else { code };
                assert!(codes(&places(&moved)).contains(&code), "{preset}: {code} in {:?}", places(&moved));
            }
        }
    }
}

#[test]
fn slides_that_the_core_composes_have_no_box_with_an_edge_line() {
    for preset in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
        let document = execute_request(json!({"op":"create_presentation","id":"advice","title":"Advice","setup":{"design_preset":preset}})).unwrap();
        let cards: serde_json::Map<String, Value> = ["Collect", "Compare", "Decide"].iter().enumerate().map(|(index, label)| (format!("column-{}", index + 1), json!({"kind":"cards","items":[{"label":label,"detail":format!("{label} the synthetic facts")}]}))).collect();
        let mut slots = Value::Object(cards);
        slots["message"] = json!({"kind":"callout","text":"Start with the first step"});
        let composed = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[
            {"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"Three steps","pattern":{"id":"columns/3","message_band":true},"slots":slots}}
        ]})).unwrap();
        let report = execute_request(json!({"op":"preflight_presentation","document":composed["document"],"options":{"page_indices":[0]}})).unwrap();
        assert!(!codes(report["design_advice"].as_array().unwrap()).contains(&"BOXES_WITH_EDGE_LINE"), "{preset}: {report}");
    }
    // The fixed layouts of a report and its layouts in the design of a preset.
    let report = execute_request(json!({"op":"sample"})).unwrap();
    for options in [json!({}), json!({"design_preset":"trust"}), json!({"design_preset":"dynamic"})] {
        let deck = execute_request(json!({"op":"compile","report":report,"options":options})).unwrap()["deck"].clone();
        let slides = deck["slides"].as_array().unwrap().len();
        let document = execute_request(json!({"op":"new_document","id":"advice","deck":deck})).unwrap();
        for start in (0..slides).step_by(8) {
            let pages: Vec<usize> = (start..slides.min(start + 8)).collect();
            let answer = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":pages}})).unwrap();
            assert!(!codes(answer["design_advice"].as_array().unwrap()).contains(&"BOXES_WITH_EDGE_LINE"), "{options}: {}", answer["design_advice"]);
        }
    }
}

#[test]
fn a_picture_larger_than_its_pixels_is_named() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(200, 100, image::Rgb([40, 90, 160])).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let base64 = STANDARD.encode(bytes.into_inner());
    let shown = |width: f64, height: f64| about(vec![json!({"type":"picture","id":"photo","x":48.0,"y":140.0,"width":width,"height":height,"base64":base64,"mime_type":"image/png","alt":"A shop"}), table("table", [688.0, 140.0, 544.0, 440.0])]);
    assert_eq!(ids(piece(&shown(600.0, 300.0), "PICTURE_ENLARGED")), ["photo"]);
    assert!(!codes(&shown(280.0, 140.0)).contains(&"PICTURE_ENLARGED"));
}

#[test]
fn advice_about_the_deck_does_not_depend_on_the_checked_pages_and_the_list_stays_short() {
    let slides: Vec<Value> = (1..=30).map(content).collect();
    let deck_wide = |said: Vec<Value>| said.into_iter().filter(|piece| piece["code"].as_str().unwrap().starts_with("DECK_") || piece["code"] == "NO_PAGE_NUMBERS").collect::<Vec<_>>();
    assert_eq!(deck_wide(advice(slides.clone(), &[0])), deck_wide(advice(slides, &[20, 21])));
    // Eight slides with four pieces each.
    let poor = |number: usize| slide(&format!("p{number}"), vec![title("Orders"), text("again", [4.0, 130.0, 500.0, 50.0], "Orders", 36.0),
        card("a", [48.0, 200.0, 300.0, 300.0], "One"), card("b", [400.0, 206.0, 300.0, 300.0], "Two"), text("wide", [48.0, 520.0, 200.0, 80.0], "インフラストラクチャー", 24.0)]);
    let said = advice((1..=8).map(poor).collect(), &[0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(said.len(), 24);
}
