//! What the elements of a slide are called after a change of the report has made the slide anew. Whoever keeps something about the elements outside of the presentation, as a review does with its
//! comments, finds them again by their IDs. At a wrong place a comment is worse than one that is named as gone, so an ID never comes to another item, and what somebody has drawn keeps its own.
use base64::{engine::general_purpose::STANDARD, Engine};
use report_ids::execute_request;
use serde_json::{json, Value};

mod report_ids;

fn run(request: Value) -> Value { execute_request(request).unwrap_or_else(|error| panic!("{error}")) }

fn with(mut value: Value, more: Value) -> Value { value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); value }

fn report(section: &Value) -> Value { json!({"title": "Search at work", "subtitle": "Synthetic example", "period": "2026", "source": "Synthetic data", "sections": [section]}) }

/// A presentation of one slide, in this design, or as versions made it in which a report could be without one.
fn made(section: &Value, design: Option<&str>) -> Value {
    let output = match design {
        Some(design) => run(json!({"op": "compile", "report": report(section), "options": {"design_preset": design}})),
        None => serde_json::to_value(aislide_core::report::compile_new_fixed(serde_json::from_value(report(section)).unwrap(), &Default::default()).unwrap()).unwrap(),
    };
    run(json!({"op": "new_document", "id": "report", "deck": output["deck"], "report": report(section), "parts": output.get("parts").cloned().unwrap_or(json!([]))}))
}

/// The presentation after a change of its section, and maybe of its design.
fn changed(document: &Value, section: &Value, design: Option<&str>) -> Value {
    let mut request = json!({"op": "update_report", "document": document, "expected_revision": document["revision"], "report": report(section)});
    if let Some(design) = design { request["design_preset"] = json!(design); }
    run(request)
}

/// The presentation after an edit by hand.
fn edited(document: &Value, request: Value) -> Value {
    let output = run(with(json!({"document": document, "expected_revision": document["revision"], "slide_id": "s1"}), request));
    output.get("document").unwrap_or_else(|| &output["transaction"]["document"]).clone()
}

fn put(document: &Value, op: &str, path: &str, value: Value) -> Value {
    run(json!({"op": "transaction", "document": document, "transaction": {"expected_revision": document["revision"], "expected_hash": document["hash"], "operations": [{"op": op, "path": path, "value": value}]}}))["document"].clone()
}

/// The presentation in another design that somebody has chosen on its slides.
fn restyled(document: &Value, design: &str) -> Value {
    let output = run(json!({"op": "apply_design_preset", "deck": document["deck"], "preset_id": design, "include_warnings": true}));
    put(document, "replace", "/deck", output["deck"].clone())
}

/// The presentation with something that somebody has drawn on its slide.
fn drawn(document: &Value, id: &str, element: Value) -> Value {
    put(document, "add", "/deck/slides/0/elements/-", with(json!({"id": id, "x": 100, "y": 480, "width": 320, "height": 120}), element))
}

fn elements(document: &Value) -> Vec<&Value> {
    fn collect<'a>(list: &'a Value, all: &mut Vec<&'a Value>) { for element in list.as_array().into_iter().flatten() { all.push(element); collect(&element["children"], all); } }
    let mut all = Vec::new();
    collect(&document["deck"]["slides"][0]["elements"], &mut all);
    all
}

fn id(element: &Value) -> &str { element["id"].as_str().unwrap() }

/// What an element says on one line, or else what it is and the end of its ID.
fn told(element: &Value) -> String {
    let text = element["text"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() { format!("({} {})", element["type"].as_str().unwrap(), id(element).rsplit('-').next().unwrap()) } else { text }
}

/// Every element of the slide with the one that has its ID now, by what they say. Where there is none, nothing stands behind it.
fn goes(document: &Value, output: &Value) -> Vec<[String; 2]> {
    assert_eq!(output["document"]["deck"]["slides"][0]["id"], "s1");
    let now = elements(&output["document"]);
    elements(document).into_iter().map(|element| [told(element), now.iter().find(|next| next["id"] == element["id"]).map(|next| told(next)).unwrap_or_default()]).collect()
}

/// Asks what the elements that say this say by now.
fn expect(case: &str, document: &Value, output: &Value, expected: &[[&str; 2]]) {
    let pairs = goes(document, output);
    for [was, next] in expected {
        let found: Vec<&str> = pairs.iter().filter(|[own, _]| own == was).map(|[_, next]| next.as_str()).collect();
        assert!(!found.is_empty() && found.iter().all(|found| found == next), "{case}: {was} is {found:?} by now: {pairs:?}");
    }
}

/// An entry whose name is in all of its texts, so that these tell which one it is wherever they stand.
fn entry(name: &str) -> Value { json!({"label": name, "detail": format!("{name} says why.")}) }

/// A picture in one color, which tells by its description what it belongs to.
fn picture(width: u32, height: u32, alt: &str) -> Value {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(width, height, image::Rgb([64, 112, 160]))).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    json!({"base64": STANDARD.encode(bytes.into_inner()), "mime_type": "image/png", "alt": alt})
}

fn list(layout: &str, names: &[&str]) -> Value { json!({"title": "Reasons", "layout": layout, "items": names.iter().map(|name| entry(name)).collect::<Vec<_>>()}) }

fn columns(names: &[&str]) -> Value { list("columns", names) }

fn agenda(names: &[&str]) -> Value { list("agenda", names) }

const NAMES: [&str; 4] = ["Storage", "Names", "Access", "Order"];

const BUDGET: &str = "We need the budget in June";

/// The last slide with this many steps that need much room, so that the body can take the place of the title.
fn next_steps(title: &str, count: usize) -> Value {
    let steps = ["Choose the two teams with the most files", "Sign a contract for the first year", "Train everybody for one hour"].map(|label| json!({"label": label, "detail": format!("{label}, as the board has decided it in May after two long meetings"), "date": "by June"}));
    json!({"title": title, "layout": "closing", "body": [BUDGET], "items": steps[..count]})
}

/// `message` on the last slide is its title, or the body where the title stands above it as `title`. The review page goes by that (`targetOf` in tools/review/places.mjs).
#[test]
fn the_message_of_the_last_slide_is_its_title_unless_it_has_another_one() {
    let check = |case: &str, document: &Value, title: &str| {
        let all = elements(document);
        let says = |own: &str| all.iter().find(|element| id(element) == format!("s1-{own}")).map(|element| told(element));
        assert_eq!(document["deck"]["slides"][0]["title"], title, "{case}");
        match says("title") {
            Some(above) => assert_eq!((above.as_str(), says("message").as_deref()), (title, Some(BUDGET)), "{case}"),
            None => assert_eq!((says("message").as_deref(), says("lead-message").as_deref()), (Some(title), Some(BUDGET)), "{case}"),
        }
    };
    for design in ["public", "minimal", "trust"] {
        let document = made(&next_steps("Next steps", 2), Some(design));
        check(design, &document, "Next steps");
        check(design, &changed(&document, &next_steps("Next steps", 3), None)["document"], "Next steps");
        // In another design that somebody has chosen by hand, and with another title since.
        for other in ["public", "minimal"] { check(design, &changed(&restyled(&document, other), &next_steps("What comes next", 2), None)["document"], "What comes next"); }
    }
}

/// The table, the chart or the picture of a slide has the same name in every form, and so has a text that stays in its place. The body of another form stands in another place, and a deck without a
/// design has other names for the places.
#[test]
fn a_place_on_the_slide_keeps_its_name() {
    let search = "One search finds the documents of all teams";
    let say = |layout: &str, body: &[&str]| json!({"title": "Conclusion", "layout": layout, "body": body});
    let cities = |sales: &str| json!({"title": "Cities", "layout": "table", "rows": [["City", "Sales"], ["Tokyo", sales]]});
    let page = |width: u32, caption: &str| json!({"title": "The start page", "layout": "image", "image": with(picture(width, 180, "The start page"), json!({"caption": caption})), "body": ["Everybody finds the files here"]});
    let steps = json!({"title": "Next steps", "layout": "closing", "items": [entry("Storage"), entry("Names")]});
    let sales = json!({"title": "Sales and costs", "layout": "table", "rows": [["City", "Sales", "Costs"], ["Tokyo", "1200", "310"], ["Chiba", "640", "190"], ["Osaka", "800", "220"], ["Kobe", "270", "80"]]});
    let regions = json!({"title": "Where we earn most", "layout": "table", "rows": [["Region", "City", "Sales", "Costs"], ["East", "Tokyo", "1213", "323"], ["East", "Chiba", "666", "216"], ["West", "Osaka", "839", "259"], ["West", "Kobe", "322", "132"]]});
    for (case, before, after, design, to, expected) in [
        ("steps for a sentence", json!({"title": "Next steps", "layout": "closing", "body": [BUDGET]}), steps.clone(), Some("trust"), None, vec![["Next steps", ""]]),
        ("cards that are the next steps", with(steps.clone(), json!({"layout": "columns"})), steps, Some("trust"), None, vec![["Next steps", ""]]),
        ("a statement that is a quote", say("statement", &[search]), say("quote", &[search, "The team"]), Some("trust"), None, vec![[search, ""]]),
        ("a statement of two sentences", say("statement", &[search]), say("statement", &["There is a search", "It finds everything"]), Some("trust"), None, vec![[search, "There is a search It finds everything"]]),
        ("another title and a design for a deck without one", say("statement", &[search]), with(say("statement", &[search]), json!({"title": "What we want"})), None, Some("trust"),
            vec![["Conclusion", ""], [search, ""], ["01", ""], ["Search at work", ""]]),
        ("another text and a design for a deck without one", say("statement", &[search]), say("statement", &["There is a search"]), None, Some("trust"), vec![["Conclusion", ""], [search, ""]]),
        ("a table with a message", cities("120"), with(cities("130"), json!({"body": ["Tokyo first"]})), Some("trust"), None, vec![["(table primary)", "(table primary)"], ["Cities", "Cities"]]),
        ("a table with a region in front of the cities", sales, regions, Some("trust"), None, vec![["Sales and costs", "Where we earn most"], ["(table primary)", "(table primary)"]]),
        ("another picture in another form", page(320, "Before"), page(120, "After"), Some("trust"), None, vec![["(picture primary)", "(picture primary)"], ["Before", "After"], ["Everybody finds the files here", "Everybody finds the files here"]]),
    ] {
        let document = made(&before, design);
        expect(case, &document, &changed(&document, &after, to), &expected);
    }
}

/// The slides of a long table have titles that differ by a number alone. When it gets a slide more, each of them is still there.
#[test]
fn the_slides_of_a_long_table_stay_when_it_gets_one_more() {
    let cities = ["Suita", "Sakai", "Tokyo", "Osaka", "Kobe", "Nara", "Otaru", "Akita", "Gifu", "Mito"];
    let pages = |names: &[&str]| {
        let value = |name: &str| name.bytes().map(u32::from).sum::<u32>();
        let chart = json!({"title": "Sales by city", "layout": "chart", "chart": {"kind": "column", "categories": names, "series": [{"name": "Sales", "values": names.iter().map(|name| value(name)).collect::<Vec<_>>()}]}});
        let table = names.chunks(4).enumerate().map(|(page, names)| {
            let mut rows = vec![json!(["City", "Sales"])];
            rows.extend(names.iter().map(|name| json!([name, value(name).to_string()])));
            json!({"title": format!("Rows {}", page + 1), "layout": "table", "rows": rows})
        });
        with(report(&chart), json!({"sections": std::iter::once(chart.clone()).chain(table).collect::<Vec<_>>()}))
    };
    let (before, after) = (pages(&cities[2..]), pages(&cities));
    let compiled = run(json!({"op": "compile", "report": before, "options": {"design_preset": "trust"}}));
    let document = run(json!({"op": "new_document", "id": "report", "deck": compiled["deck"], "report": before}));
    let output = run(json!({"op": "update_report", "document": document, "expected_revision": document["revision"], "report": after}));
    let place = |slide: &str| output["document"]["deck"]["slides"].as_array().unwrap().iter().position(|next| next["id"] == slide);
    assert_eq!(["s1", "s2", "s3"].map(place), [Some(0), Some(1), Some(2)]);
}

/// What somebody has corrected on a slide is what it was: an element is the one of its name, whatever it says by then.
#[test]
fn an_element_is_known_after_an_edit_by_hand() {
    let named = |labels: &[[&str; 2]], layout: &str| json!({"title": "Reasons", "layout": layout, "items": labels.iter().map(|[label, detail]| json!({"label": label, "detail": detail})).collect::<Vec<_>>()});
    let (storage, names, access) = (["Storage", "Many places"], ["Names", "Versions look alike"], ["Access", "Two days"]);
    let of = |document: &Value, name: &str| elements(document).into_iter().find(|element| told(element).starts_with(name)).map(|element| id(element).to_owned()).unwrap();
    let write = |document: &Value, id: &str, text: &str| edited(document, json!({"op": "replace_text_content", "id": id, "text": text}));
    // With a source at its foot the slide is made anew, and all else is as before.
    let sourced = |section: &Value| with(section.clone(), json!({"source": "The teams"}));

    // A box more in the editor of a graph.
    let flow = json!({"title": "Flow", "layout": "diagram", "graph": {"nodes": [{"id": "a", "label": "Documents"}, {"id": "b", "label": "Index"}, {"id": "c", "label": "Answers"}], "edges": [{"id": "ab", "source": "a", "target": "b"}, {"id": "bc", "source": "b", "target": "c"}]}});
    let document = made(&flow, Some("trust"));
    let more = edited(&document, json!({"op": "apply_graph", "id": document["parts"][0]["element_id"], "operations": [{"op": "put_node", "node": {"id": "d", "label": "Archive", "x": 400, "y": 260}}]}));
    expect("a box more", &more, &changed(&more, &sourced(&flow), None), &[["(group primary)", "(group primary)"], ["Documents", "Documents"], ["Index", "Index"], ["Answers", "Answers"], ["Archive", "Archive"], ["(connector ab)", "(connector ab)"], ["(connector bc)", "(connector bc)"]]);

    // Another word for a box in the editor, and in the report a box more in front. The one with another word is the same one by its ID.
    let spec: Value = serde_json::from_str(&document["parts"][0]["spec"].to_string().replace("\"Index\"", "\"Guide\"")).unwrap();
    let other = edited(&document, json!({"op": "update_part", "id": document["parts"][0]["element_id"], "spec": spec}));
    assert_eq!(of(&document, "Index"), of(&other, "Guide"));
    let mut front = flow.clone();
    front["graph"]["nodes"].as_array_mut().unwrap().insert(0, json!({"id": "z", "label": "People"}));
    front["graph"]["edges"].as_array_mut().unwrap().insert(0, json!({"id": "za", "source": "z", "target": "a"}));
    expect("another word in a graph", &other, &changed(&other, &front, None), &[["(group primary)", "(group primary)"], ["Documents", "Documents"], ["Guide", "Index"], ["Answers", "Answers"]]);

    // Other words for an item in its place, and in the report one more in front.
    let document = made(&named(&[storage, names, access], "agenda"), Some("trust"));
    let corrected = write(&document, &of(&document, "Names"), "Names\nAll versions look alike");
    let output = changed(&corrected, &named(&[["Order", "Nobody clears up"], storage, names, access], "agenda"), None);
    expect("a corrected item", &corrected, &output, &[["Storage Many places", "Storage Many places"], ["Names All versions look alike", "Names Versions look alike"], ["Access Two days", "Access Two days"]]);

    // A card that somebody has taken off, and in the report other words for the next one.
    let document = made(&named(&[storage, names, access], "columns"), Some("trust"));
    let fewer = edited(&document, json!({"op": "edit_elements", "operations": [{"op": "remove", "id": of(&document, "Storage")}]}));
    let output = changed(&fewer, &named(&[storage, ["Titles", "They are the same"], access], "columns"), None);
    expect("a card less", &fewer, &output, &[["Names Versions look alike", "Titles They are the same"], ["Access Two days", "Access Two days"]]);

    // Two cards whose words have changed their places on the slide alone. They stay so, and each of them is still the one of its item.
    let turned = write(&write(&document, &of(&document, "Storage"), "Names\nVersions look alike"), &of(&document, "Names"), "Storage\nMany places");
    let output = changed(&turned, &sourced(&named(&[storage, names, access], "columns")), None);
    expect("words that have changed their places", &turned, &output, &[["Names Versions look alike", "Names Versions look alike"], ["Storage Many places", "Storage Many places"]]);
    // The slide of an unchanged section stays, and so does everything on it, also what somebody has drawn there.
    let own = drawn(&turned, "note", json!({"type": "text", "text": "Ask the teams", "font_size": 18, "color": "202525", "bold": false}));
    let output = changed(&own, &named(&[storage, names, access], "columns"), None);
    assert_eq!(output["document"]["hash"], own["hash"]);
    expect("the same section", &own, &output, &[["Names Versions look alike", "Names Versions look alike"], ["Ask the teams", "Ask the teams"]]);
}

/// What somebody has drawn was never in the report. It stays on the slide under its own ID, and nothing that the report has comes under it. Only a text that somebody has named like the message
/// gives its ID to that of the report.
#[test]
fn what_somebody_has_drawn_keeps_its_id() {
    let chart = |values: [u32; 2]| json!({"kind": "column", "categories": ["Q1", "Q2"], "series": [{"name": "Sales", "values": values}]});
    let sales = json!({"title": "Sales", "layout": "statement", "body": ["They grow"]});
    let document = drawn(&made(&sales, Some("trust")), "mine", with(chart([5, 6]), json!({"type": "chart"})));
    let output = changed(&document, &with(sales, json!({"layout": "chart", "chart": chart([1, 2])})), None);
    expect("a chart where the report has one later", &document, &output, &[["(chart mine)", "(chart mine)"], ["They grow", ""]]);

    let cities = |sales: &str| json!({"title": "Cities", "layout": "table", "rows": [["City", "Sales"], ["Tokyo", sales]]});
    let document = drawn(&made(&cities("120"), Some("trust")), "mine", json!({"type": "table", "rows": [["a", "b"], ["c", "d"]], "font_size": 14}));
    let output = changed(&document, &with(cities("130"), json!({"body": ["Tokyo first"]})), None);
    expect("a table beside the one of the report", &document, &output, &[["(table mine)", "(table mine)"], ["(table primary)", "(table primary)"]]);

    let note = |text: &str| json!({"type": "text", "text": text, "font_size": 18, "color": "202525", "bold": false});
    let document = drawn(&drawn(&made(&columns(&NAMES[..3]), Some("trust")), "s1-message", note("Ask the teams")), "copy", note("Order says why."));
    let output = changed(&document, &with(columns(&NAMES[..4]), json!({"body": ["Storage first"]})), None);
    expect("a note with the name of a message", &document, &output, &[["Ask the teams", "Storage first"], ["Order says why.", "Order says why."]]);
}

/// The author of a graph gives its boxes and arrows names. These tell what each of them is, whatever it says, where an arrow leads and whether they only count the boxes.
#[test]
fn a_box_and_an_arrow_of_a_graph_are_known_by_what_the_author_calls_them() {
    let graph = |nodes: &[[&str; 2]], edges: &[[&str; 3]]| json!({"title": "Flow", "layout": "diagram", "graph": {
        "nodes": nodes.iter().map(|[id, label]| json!({"id": id, "label": label})).collect::<Vec<_>>(), "edges": edges.iter().map(|[id, source, target]| json!({"id": id, "source": source, "target": target})).collect::<Vec<_>>(),
    }});
    let three = |arrows: &[[&str; 3]]| graph(&[["a", "Documents"], ["b", "Index"], ["c", "Page"]], arrows);
    for (case, before, after, expected) in [
        ("a box with another name, and one more", three(&[["ab", "a", "b"], ["bc", "b", "c"]]), graph(&[["a", "Files"], ["b", "Index"], ["c", "Page"], ["d", "Users"]], &[["ab", "a", "b"], ["bc", "b", "c"], ["cd", "c", "d"]]),
            vec![["Documents", "Files"], ["Index", "Index"], ["Page", "Page"], ["(connector ab)", "(connector ab)"], ["(connector bc)", "(connector bc)"]]),
        ("another arrow for one that is gone", three(&[["ab", "a", "b"], ["bc", "b", "c"]]), three(&[["ac", "a", "c"], ["bc", "b", "c"]]), vec![["Documents", "Documents"], ["(connector ab)", ""], ["(connector bc)", "(connector bc)"]]),
        ("an arrow to another box", three(&[["ask", "a", "b"], ["answer", "b", "c"]]), three(&[["ask", "a", "c"], ["answer", "b", "c"]]), vec![["(connector ask)", "(connector ask)"], ["(connector answer)", "(connector answer)"]]),
        ("boxes that are only counted", graph(&[["n1", "Documents"], ["n2", "Index"], ["n3", "Page"]], &[["e1", "n1", "n2"], ["e2", "n2", "n3"]]),
            graph(&[["n1", "People"], ["n2", "Files"], ["n3", "Index"], ["n4", "Page"]], &[["e1", "n1", "n2"], ["e2", "n2", "n3"], ["e3", "n3", "n4"]]), vec![["Documents", "People"], ["Index", "Files"], ["Page", "Index"], ["(connector e1)", "(connector e1)"], ["(connector e2)", "(connector e2)"]]),
        ("two boxes that change their words", three(&[["bc", "b", "c"]]), graph(&[["a", "Index"], ["b", "Documents"], ["c", "Page"]], &[["bc", "b", "c"]]), vec![["Documents", "Index"], ["Index", "Documents"], ["Page", "Page"]]),
    ] {
        let document = made(&before, Some("trust"));
        expect(case, &document, &changed(&document, &after, None), &expected);
    }
}

/// A diagram of the catalog that draws no list has no IDs for what is in it. With the same definition in the same frame everything has its name. With another one, if only one number is corrected,
/// nobody can say what is still the same, so all names are other ones, and none comes to a neighbour. The diagram as a whole has its name.
#[test]
fn what_stands_in_a_diagram_without_ids_is_called_by_its_definition() {
    let kpis = |costs: &str| json!({"title": "The effect", "layout": "diagram", "part": {"preset": "list-horizontal/kpi-cards", "data": {"kind": "kpi_cards", "cards": [{"label": "Sales", "value": "1,200"}, {"label": "Costs", "value": costs}]}}});
    let document = made(&kpis("700"), Some("trust"));
    let inside: Vec<&str> = elements(&document).into_iter().map(id).filter(|id| id.starts_with("s1-primary-")).collect();
    assert!(inside.len() > 4, "{inside:?}");
    let names = |output: &Value| elements(&output["document"]).into_iter().map(|element| id(element).to_owned()).collect::<Vec<_>>();
    let whole = ["(group primary)", "(group primary)"];
    for (case, more) in [("another title", json!({"title": "What it brings"})), ("a message below it", json!({"body": ["Both are better than planned"]}))] {
        let output = changed(&document, &with(kpis("700"), more), None);
        expect(case, &document, &output, &[whole]);
        for [was, next] in goes(&document, &output).into_iter().filter(|[was, _]| ["Sales", "1,200", "Costs", "700"].contains(&was.as_str())) { assert!(next.is_empty() || next == was, "{case}: {was} is {next}"); }
    }
    let output = changed(&document, &kpis("720"), None);
    expect("another number", &document, &output, &[whole]);
    assert!(names(&output).iter().all(|name| !inside.contains(&name.as_str())), "{inside:?}: {:?}", names(&output));
    // The diagram gives way to a sentence. What was in it is nowhere then.
    let output = changed(&document, &json!({"title": "The effect", "layout": "statement", "body": ["Costs fall"]}), None);
    assert!(names(&output).iter().all(|name| !name.starts_with("s1-primary")), "{:?}", names(&output));
}

/// An icon is a part of its card, whatever picture it is.
#[test]
fn an_icon_stays_with_its_card() {
    let columns = |cards: &[(&str, u32)]| json!({"title": "Reasons", "layout": "columns", "items": cards.iter().map(|(name, size)| with(entry(name), json!({"icon": picture(*size, *size, "An icon")}))).collect::<Vec<_>>()});
    let document = made(&columns(&[("Storage", 40), ("Names", 41), ("Access", 42)]), Some("trust"));
    for (case, after, expected) in [
        ("two icons change their places", &[("Storage", 41), ("Names", 40), ("Access", 42)][..], [true, true, true]),
        ("the icon of a card that is gone is on another one", &[("Names", 40), ("Access", 42)], [false, true, true]),
        ("all have the same one", &[("Order", 40), ("Storage", 40), ("Names", 40), ("Access", 40)], [true, true, true]),
    ] {
        let output = changed(&document, &columns(after), None);
        let there: Vec<&str> = elements(&output["document"]).into_iter().map(id).collect();
        let found = ["s1-i2.icon", "s1-i3.icon", "s1-i4.icon"].map(|name| there.contains(&name));
        assert_eq!(found, expected, "{case}");
    }
}

/// A copy of a diagram, also one behind it, has the same entries. Each element of the report stays its own one, in other words as well, and so does each one of the copy.
#[test]
fn a_copy_takes_nothing_from_the_entries_of_the_report() {
    let document = made(&agenda(&NAMES[..3]), Some("trust"));
    let root = document["parts"][0]["element_id"].clone();
    let copied = edited(&document, json!({"op": "edit_elements", "operations": [{"op": "duplicate", "id": root, "new_id": "copy"}, {"op": "order", "id": "copy", "index": 0}]}));
    let mut spec = document["parts"][0]["spec"].clone();
    spec["data"]["items"][1]["label"] = json!("Rights");
    let corrected = edited(&copied, json!({"op": "update_part", "id": root, "spec": spec}));
    let output = changed(&corrected, &with(agenda(&NAMES[..3]), json!({"source": "The teams"})), None);
    let within = format!("{}.", root.as_str().unwrap());
    let own: Vec<&str> = elements(&document).into_iter().map(id).filter(|name| name.starts_with(&within)).collect();
    assert!(own.len() > 6, "{own:?}");
    let there: Vec<&str> = elements(&output["document"]).into_iter().map(id).collect();
    let copy: Vec<&str> = elements(&corrected).into_iter().map(id).filter(|name| name.starts_with("copy")).collect();
    assert!(copy.len() > 6 && own.iter().chain(&copy).all(|name| there.contains(name)), "{own:?} {copy:?}: {there:?}");
}

/// A text that somebody has written on the slide is none that the report has made, whatever it is called and even if it says the same as one that was taken off. It stays, and that one stays away.
#[test]
fn a_text_that_is_named_like_the_title_of_a_list_is_only_itself() {
    let sales = |title: &str| json!({"title": title, "layout": "statement", "body": ["They grow"]});
    let document = made(&sales("Sales"), Some("trust"));
    let statement = elements(&document).into_iter().find(|element| told(element) == "They grow").map(|element| id(element).to_owned()).unwrap();
    let fewer = edited(&document, json!({"op": "edit_elements", "operations": [{"op": "remove", "id": statement}]}));
    let own = drawn(&fewer, "note.title", json!({"type": "text", "text": "They grow", "font_size": 20, "color": "1F2937", "bold": false}));
    let output = changed(&own, &sales("Our sales"), None);
    expect("a text by hand", &own, &output, &[["They grow", "They grow"]]);
    assert_eq!(elements(&output["document"]).into_iter().filter(|element| told(element) == "They grow").count(), 1);
}
