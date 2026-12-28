//! Where a comment on each element of a slide belongs, after a change of the report has made the slide anew. Whoever keeps something about the elements outside of the
//! presentation, as a review does with its comments, finds them again that way. At a wrong place a comment is worse than one that is named as gone, so an element
//! has no successor where its item is gone. What somebody has drawn stays on the slide and is what it was.
use base64::{engine::general_purpose::STANDARD, Engine};
use report_ids::execute_request;
use serde_json::{json, Value};

mod report_ids;

fn run(request: Value) -> Value { execute_request(request).unwrap_or_else(|error| panic!("{error}")) }

fn with(mut value: Value, more: Value) -> Value { value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); value }

fn report(section: &Value) -> Value { json!({"title": "Search at work", "subtitle": "Synthetic example", "period": "2026", "source": "Synthetic data", "sections": [section]}) }

/// A presentation of one slide, in this design or in none.
fn made(section: &Value, design: Option<&str>) -> Value {
    let mut request = json!({"op": "compile", "report": report(section)});
    if let Some(design) = design { request["options"] = json!({"design_preset": design}); }
    let output = run(request);
    run(json!({"op": "new_document", "id": "report", "deck": output["deck"], "report": report(section), "parts": output.get("parts").cloned().unwrap_or(json!([]))}))
}

/// The presentation after a change of its section, and maybe of its design.
fn changed(document: &Value, section: &Value, design: Option<&str>) -> Value {
    let mut request = json!({"op": "update_report", "document": document, "expected_revision": document["revision"], "report": report(section), "successors": true});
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

/// Every element of the slide with its successor, by what they say. The one that has none has nothing behind it.
fn goes(case: &str, document: &Value, output: &Value) -> Vec<[String; 2]> {
    let (now, successors) = (elements(&output["document"]), output["successors"]["s1"]["elements"].as_object().unwrap_or_else(|| panic!("{case}: the slide is gone")));
    let next = |id: &str| successors.get(id).map(|next| told(now.iter().find(|element| element["id"] == *next).unwrap_or_else(|| panic!("{case}: {next} is not on the slide"))));
    elements(document).into_iter().map(|element| [told(element), next(id(element)).unwrap_or_default()]).collect()
}

/// Asks where the elements have gone that say this.
fn expect(case: &str, document: &Value, output: &Value, expected: &[[&str; 2]]) {
    let pairs = goes(case, document, output);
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

/// The texts of a slide that are on no card, such as its title, and its only table, chart or picture stay what they are where the slide has another form.
#[test]
fn what_belongs_to_the_slide_itself_stays_what_it_is() {
    let (budget, search) = ("We need the budget in June", "One search finds the documents of all teams");
    let long = |count: usize| {
        let steps = ["Choose the two teams with the most files", "Sign a contract for the first year", "Train everybody for one hour"].map(|label| json!({"label": label, "detail": format!("{label}, as the board has decided it in May after two long meetings"), "date": "by June"}));
        json!({"title": "Next steps", "layout": "closing", "body": [budget], "items": steps[..count]})
    };
    let say = |layout: &str, body: &[&str]| json!({"title": "Conclusion", "layout": layout, "body": body});
    let cities = |sales: &str| json!({"title": "Cities", "layout": "table", "rows": [["City", "Sales"], ["Tokyo", sales]]});
    let page = |width: u32, caption: &str| json!({"title": "The start page", "layout": "image", "image": with(picture(width, 180, "The start page"), json!({"caption": caption})), "body": ["Everybody finds the files here"]});
    let steps = json!({"title": "Next steps", "layout": "closing", "items": [entry("Storage"), entry("Names")]});
    let sales = json!({"title": "Sales and costs", "layout": "table", "rows": [["City", "Sales", "Costs"], ["Tokyo", "1200", "310"], ["Chiba", "640", "190"], ["Osaka", "800", "220"], ["Kobe", "270", "80"]]});
    let regions = json!({"title": "Where we earn most", "layout": "table", "rows": [["Region", "City", "Sales", "Costs"], ["East", "Tokyo", "1213", "323"], ["East", "Chiba", "666", "216"], ["West", "Osaka", "839", "259"], ["West", "Kobe", "322", "132"]]});
    for (case, before, after, design, to, expected) in [
        ("a third step", long(2), long(3), Some("public"), None, vec![["Next steps", "Next steps"], [budget, budget]]),
        ("a third step in a quiet design", long(2), long(3), Some("minimal"), None, vec![["Next steps", "Next steps"], [budget, budget]]),
        ("steps for a sentence", json!({"title": "Next steps", "layout": "closing", "body": [budget]}), steps.clone(), Some("trust"), None, vec![["Next steps", "Next steps"]]),
        ("cards that are the next steps", with(steps.clone(), json!({"layout": "columns"})), steps, Some("trust"), None, vec![["Next steps", "Next steps"]]),
        ("a statement that is a quote", say("statement", &[search]), say("quote", &[search, "The team"]), Some("trust"), None, vec![[search, search]]),
        ("a statement of two sentences", say("statement", &[search]), say("statement", &["There is a search", "It finds everything"]), Some("trust"), None, vec![[search, "There is a search It finds everything"]]),
        ("another title and a design for a deck without one", say("statement", &[search]), with(say("statement", &[search]), json!({"title": "What we want"})), None, Some("trust"),
            vec![["Conclusion", "What we want"], [search, search], ["01", "1"], ["Search at work", "Search at work"]]),
        ("another text and a design for a deck without one", say("statement", &[search]), say("statement", &["There is a search"]), None, Some("trust"), vec![["Conclusion", "Conclusion"], [search, "There is a search"]]),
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
    let output = run(json!({"op": "update_report", "document": document, "expected_revision": document["revision"], "report": after, "successors": true}));
    let place = |slide: &str| output["document"]["deck"]["slides"].as_array().unwrap().iter().position(|next| next["id"] == output["successors"][slide]["slide_id"]);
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

    // Another design by hand. The title of the next steps has the ID there that the message has here.
    let budget = "We need the budget in June";
    let steps = ["Choose the two teams with the most files", "Sign a contract for the first year"].map(|label| json!({"label": label, "detail": format!("{label}, as the board has decided it in May after two long meetings"), "date": "by June"}));
    let section = json!({"title": "Next steps", "layout": "closing", "body": [budget], "items": steps});
    let document = restyled(&made(&section, Some("public")), "minimal");
    expect("next steps in another design", &document, &changed(&document, &with(section, json!({"title": "What comes next"})), None), &[["Next steps", "What comes next"], [budget, budget]]);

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

/// What somebody has drawn was never in the report. It stays on the slide and is only itself, and nothing that the report had loses its place to it. A text that has the name of the message is gone
/// where the report brings one.
#[test]
fn what_somebody_has_drawn_is_its_own_successor() {
    let chart = |values: [u32; 2]| json!({"kind": "column", "categories": ["Q1", "Q2"], "series": [{"name": "Sales", "values": values}]});
    let sales = json!({"title": "Sales", "layout": "statement", "body": ["They grow"]});
    let document = drawn(&made(&sales, Some("trust")), "mine", with(chart([5, 6]), json!({"type": "chart"})));
    let output = changed(&document, &with(sales, json!({"layout": "chart", "chart": chart([1, 2])})), None);
    expect("a chart where the report has one later", &document, &output, &[["(chart mine)", "(chart mine)"], ["They grow", "They grow"]]);

    let cities = |sales: &str| json!({"title": "Cities", "layout": "table", "rows": [["City", "Sales"], ["Tokyo", sales]]});
    let document = drawn(&made(&cities("120"), Some("trust")), "mine", json!({"type": "table", "rows": [["a", "b"], ["c", "d"]], "font_size": 14}));
    let output = changed(&document, &with(cities("130"), json!({"body": ["Tokyo first"]})), None);
    expect("a table beside the one of the report", &document, &output, &[["(table mine)", "(table mine)"], ["(table primary)", "(table primary)"]]);

    let note = |text: &str| json!({"type": "text", "text": text, "font_size": 18, "color": "202525", "bold": false});
    let document = drawn(&drawn(&made(&columns(&NAMES[..3]), Some("trust")), "s1-message", note("Ask the teams")), "copy", note("Order says why."));
    let output = changed(&document, &with(columns(&NAMES[..4]), json!({"body": ["Storage first"]})), None);
    expect("a note with the name of a message", &document, &output, &[["Ask the teams", ""], ["Order says why.", "Order says why."]]);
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

/// A diagram of the catalog that draws no list has no IDs for what is in it. With the same definition everything is at its place, also in another frame. With another one, if only one number is
/// corrected, nobody can say what is still the same, so all of it comes to the diagram as a whole and never to a neighbour.
#[test]
fn what_stands_in_a_diagram_without_ids_is_known_by_its_definition() {
    let kpis = |costs: &str| json!({"title": "The effect", "layout": "diagram", "part": {"preset": "list-horizontal/kpi-cards", "data": {"kind": "kpi_cards", "cards": [{"label": "Sales", "value": "1,200"}, {"label": "Costs", "value": costs}]}}});
    let document = made(&kpis("700"), Some("trust"));
    let inside: Vec<&str> = elements(&document).into_iter().map(id).filter(|id| id.starts_with("s1-primary-")).collect();
    assert!(inside.len() > 4, "{inside:?}");
    let same = [["(group primary)", "(group primary)"], ["Sales", "Sales"], ["1,200", "1,200"], ["Costs", "Costs"], ["700", "700"]];
    expect("another title", &document, &changed(&document, &with(kpis("700"), json!({"title": "What it brings"})), None), &same);
    expect("a message below it", &document, &changed(&document, &with(kpis("700"), json!({"body": ["Both are better than planned"]})), None), &same);
    let output = changed(&document, &kpis("720"), None);
    for id in inside { assert_eq!(output["successors"]["s1"]["elements"][id], "s1-primary", "{id}"); }
    // The diagram gives way to a sentence. What was in it is nowhere then.
    let output = changed(&document, &json!({"title": "The effect", "layout": "statement", "body": ["Costs fall"]}), None);
    assert!(output["successors"]["s1"]["elements"].as_object().unwrap().keys().all(|id| !id.starts_with("s1-primary")), "{}", output["successors"]);
}

/// Several elements can come to one: the boxes of a diagram without IDs to the diagram, and the two texts of an item to its card. So the names of an undo and of a redo are worked out for each
/// direction, and none of these elements is without a place on the way.
#[test]
fn an_undo_and_a_redo_have_a_place_for_everything_that_comes_to_one_element() {
    let kpis = |costs: &str| json!({"title": "The effect", "layout": "diagram", "part": {"preset": "list-horizontal/kpi-cards", "data": {"kind": "kpi_cards", "cards": [{"label": "Sales", "value": "1,200"}, {"label": "Costs", "value": costs}]}}});
    let cities = |count: usize| {
        let items: Vec<Value> = [["Osaka", "8"], ["Kobe", "8"], ["Nara", "3"], ["Otsu", "4"], ["Tsu", "5"]][..count].iter().map(|[label, detail]| json!({"label": label, "detail": detail})).collect();
        json!({"title": "The cities", "layout": "columns", "items": items})
    };
    let undo = |document: &Value, receipt: &Value| run(json!({"op": "undo_transaction", "document": document, "expected_revision": document["revision"], "receipt": receipt}));
    for (design, before, after, own, next, back) in [
        ("trust", kpis("700"), kpis("720"), "s1-primary-", "s1-primary", "s1-primary"),
        ("public", cities(5), cities(2), "s1-i2.", "s1-i2.card", "s1-i2.label"),
    ] {
        let document = made(&before, Some(design));
        let output = changed(&document, &after, None);
        let undone = undo(&output["document"], &output["receipt"]);
        let redone = undo(&undone["document"], &undone["receipt"]);
        assert_eq!((&undone["document"]["hash"], &redone["document"]["hash"]), (&document["hash"], &output["document"]["hash"]), "{design}");
        assert_eq!((&undone["receipt"]["remade"]["names"]["s1"], &redone["receipt"]["remade"]), (&output["successors"]["s1"], &output["receipt"]["remade"]), "{design}");
        for (document, receipt, to) in [(&document, &undone["receipt"], next), (&output["document"], &output["receipt"], back)] {
            let inside: Vec<&str> = elements(document).into_iter().map(id).filter(|id| id.starts_with(own)).collect();
            assert!(!inside.is_empty(), "{design}");
            for id in inside { assert_eq!(receipt["remade"]["names"]["s1"]["elements"][id], to, "{design}: {id}"); }
        }
    }
}

/// An icon is a part of its card, whatever picture it is.
#[test]
fn an_icon_stays_with_its_card() {
    let columns = |cards: &[(&str, u32)]| json!({"title": "Reasons", "layout": "columns", "items": cards.iter().map(|(name, size)| with(entry(name), json!({"icon": picture(*size, *size, "An icon")}))).collect::<Vec<_>>()});
    let document = made(&columns(&[("Storage", 40), ("Names", 41), ("Access", 42)]), Some("trust"));
    for (case, after, expected) in [
        ("two icons change their places", &[("Storage", 41), ("Names", 40), ("Access", 42)][..], [Some("s1-i2.icon"), Some("s1-i3.icon"), Some("s1-i4.icon")]),
        ("the icon of a card that is gone is on another one", &[("Names", 40), ("Access", 42)], [None, Some("s1-i3.icon"), Some("s1-i4.icon")]),
        ("all have the same one", &[("Order", 40), ("Storage", 40), ("Names", 40), ("Access", 40)], [Some("s1-i2.icon"), Some("s1-i3.icon"), Some("s1-i4.icon")]),
    ] {
        let output = changed(&document, &columns(after), None);
        goes(case, &document, &output);
        let found = [2, 3, 4].map(|number| output["successors"]["s1"]["elements"][format!("s1-i{number}.icon")].as_str());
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
    goes("a copy behind the agenda", &corrected, &output);
    let successors = output["successors"]["s1"]["elements"].as_object().unwrap();
    let within = format!("{}.", root.as_str().unwrap());
    let own: Vec<&str> = elements(&document).into_iter().map(id).filter(|name| name.starts_with(&within)).collect();
    assert!(own.len() > 6, "{own:?}");
    for name in own { assert_eq!(successors[name], *name); }
    let copy: Vec<_> = successors.iter().filter(|(name, _)| name.starts_with("copy")).collect();
    assert!(copy.len() > 6 && copy.iter().all(|(name, next)| *next == name.as_str()), "{copy:?}");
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
    assert!(goes("a text by hand", &own, &output).contains(&["They grow".to_owned(), "They grow".to_owned()]), "{}", output["successors"]);
    assert_eq!(elements(&output["document"]).into_iter().filter(|element| told(element) == "They grow").count(), 1);
}
