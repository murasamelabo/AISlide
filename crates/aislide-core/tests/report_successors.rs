//! What each element of a slide is by now, after a change of the report has made the slides anew. Whoever keeps something about the elements outside of the
//! presentation, as a review does with its comments, finds them again that way. At a wrong place a comment is worse than one that is named as gone, so an element
//! has no successor where nothing tells what it has become.
use base64::{engine::general_purpose::STANDARD, Engine};
use report_ids::execute_request;
use serde_json::{json, Value};
use std::collections::BTreeSet;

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
    let output = run(with(json!({"document": document, "expected_revision": document["revision"], "slide_id": "slide-1"}), request));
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

/// Every element of the slide with its successor, by what they say. The one that has none has nothing behind it, and no two have the same one.
fn goes(case: &str, document: &Value, output: &Value) -> Vec<[String; 2]> {
    let (now, successors) = (elements(&output["document"]), output["successors"]["slide-1"]["elements"].as_object().unwrap_or_else(|| panic!("{case}: the slide is gone")));
    let reached: BTreeSet<&str> = successors.values().map(|id| id.as_str().unwrap()).collect();
    assert_eq!(reached.len(), successors.len(), "{case}: two elements have the same successor: {successors:?}");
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

/// Follows the entries of a slide by their names. Each pair has the name before and after the change, with nothing behind it where the entry is gone. As many texts and
/// pictures of an entry go along as its next form has.
fn follow(case: &str, document: &Value, output: &Value, expected: &[[&str; 2]]) {
    goes(case, document, output);
    let successors = &output["successors"]["slide-1"]["elements"];
    let about = |document: &Value, name: &str, field: &str| -> Vec<String> {
        let named = |text: &str| !name.is_empty() && text.split(|sign: char| !sign.is_alphanumeric()).any(|word| word == name);
        elements(document).into_iter().filter(|element| element[field].as_str().is_some_and(named)).map(|element| id(element).to_owned()).collect()
    };
    for [was, next] in expected {
        for field in ["text", "alt"] {
            let (own, others) = (about(document, was, field), about(&output["document"], next, field));
            let found: Vec<&str> = own.iter().filter_map(|id| successors[id].as_str()).collect();
            assert!(field == "alt" || !own.is_empty(), "{case}: {was} is not on the slide");
            assert!(found.iter().all(|id| others.iter().any(|other| other == id)), "{case}: {field} of {was}: {found:?} is not among {others:?}");
            assert_eq!(found.len(), own.len().min(others.len()), "{case}: {field} of {was}: {own:?} -> {others:?}, found {found:?}");
        }
    }
}

type Slide = fn(&[&str]) -> Value;

fn list(layout: &str, names: &[&str]) -> Value { json!({"title": "Reasons", "layout": layout, "items": names.iter().map(|name| entry(name)).collect::<Vec<_>>()}) }

fn columns(names: &[&str]) -> Value { list("columns", names) }

fn process(names: &[&str]) -> Value { list("process", names) }

fn agenda(names: &[&str]) -> Value { list("agenda", names) }

fn closing(names: &[&str]) -> Value { list("closing", names) }

/// Each card has an icon of its own size.
fn pictured(names: &[&str]) -> Value {
    let size = |name: &str| 40 + name.bytes().map(u32::from).sum::<u32>() % 40;
    json!({"title": "Reasons", "layout": "columns", "items": names.iter().map(|name| with(entry(name), json!({"icon": picture(size(name), size(name), name)}))).collect::<Vec<_>>()})
}

/// The events are in the order of their dates, so another event at a place has the same date.
fn timeline(names: &[&str]) -> Value {
    json!({"title": "Dates", "layout": "timeline", "items": names.iter().enumerate().map(|(at, name)| with(entry(name), json!({"date": format!("2026-{:02}", at + 1)}))).collect::<Vec<_>>()})
}

/// All numbers are the same, so they tell nothing.
fn metrics(names: &[&str]) -> Value {
    json!({"title": "The effect", "layout": "metrics", "metrics": names.iter().map(|name| json!({"label": name, "value": "0", "detail": format!("{name} per month")})).collect::<Vec<_>>()})
}

const NAMES: [&str; 6] = ["Storage", "Names", "Access", "Order", "Search", "Titles"];

/// A card, a row or an event goes with its words, whatever its number is. If it has other words, it is the one between the same two others.
#[test]
fn an_entry_is_known_by_its_words_and_by_the_entries_around_it() {
    let layouts: [(&str, Slide); 7] = [("cards", columns), ("cards with icons", pictured), ("steps", process), ("an agenda", agenda), ("a timeline", timeline), ("numbers", metrics), ("next steps", closing)];
    for (layout, slide) in layouts {
        let before = made(&slide(&NAMES[..3]), Some("trust"));
        for (change, after, expected) in [
            ("two change their places", &["Names", "Storage", "Access"][..], [["Storage", "Storage"], ["Names", "Names"], ["Access", "Access"]]),
            ("one more in front", &["Order", "Storage", "Names", "Access"], [["Storage", "Storage"], ["Names", "Names"], ["Access", "Access"]]),
            ("the first one is gone", &["Names", "Access"], [["Storage", ""], ["Names", "Names"], ["Access", "Access"]]),
            ("the first one is gone, and there is another one at the end", &["Names", "Access", "Order"], [["Storage", ""], ["Names", "Names"], ["Access", "Access"]]),
            ("the last one is gone, and there is another one in front", &["Order", "Storage", "Names"], [["Storage", "Storage"], ["Names", "Names"], ["Access", ""]]),
            ("the second one has other words", &["Storage", "Titles", "Access"], [["Storage", "Storage"], ["Names", "Titles"], ["Access", "Access"]]),
            ("the first one has other words", &["Titles", "Names", "Access"], [["Storage", "Titles"], ["Names", "Names"], ["Access", "Access"]]),
            ("all have other words", &["Order", "Titles", "Search"], [["Storage", "Order"], ["Names", "Titles"], ["Access", "Search"]]),
        ] { follow(&format!("{layout}: {change}"), &before, &changed(&before, &slide(after), None), &expected); }
    }
}

/// The band of a swimlane has no words of its own, for the name of the lane stands in a box on it. It is the band of that name, whatever its place is.
#[test]
fn the_band_of_a_lane_goes_with_its_name() {
    let swimlane = |lanes: &[&str]| diagram("flow/swimlane", json!({"kind": "swimlane", "lanes": lanes,
        "steps": lanes.iter().enumerate().map(|(lane, name)| json!({"id": name.to_lowercase(), "label": format!("{name} agrees"), "lane": lane})).collect::<Vec<_>>(),
        "flows": lanes.windows(2).map(|pair| json!({"from": pair[0].to_lowercase(), "to": pair[1].to_lowercase()})).collect::<Vec<_>>()}));
    let start = ["Storage", "Names", "Access"];
    let document = made(&swimlane(&start), Some("trust"));
    let part = |document: &Value, what: &str, lane: usize| elements(document).into_iter().map(id).find(|id| id.ends_with(&format!("-{what}-{lane}"))).unwrap_or_else(|| panic!("{what} {lane}")).to_owned();
    for (case, lanes, expected) in [
        ("one more in front", &["Order", "Storage", "Names", "Access"][..], [Some(1), Some(2), Some(3)]), ("two change their places", &["Names", "Storage", "Access"], [Some(1), Some(0), Some(2)]),
        ("the first one is gone", &["Names", "Access"], [None, Some(0), Some(1)]), ("the first one is gone, and there is another one at the end", &["Names", "Access", "Order"], [None, Some(0), Some(1)]),
        ("the second one has another name", &["Storage", "Titles", "Access"], [Some(0), Some(1), Some(2)]),
    ] {
        let output = changed(&document, &swimlane(lanes), None);
        goes(case, &document, &output);
        for what in ["g-lane", "n-lane-label"] {
            let found: Vec<Option<&str>> = (0..start.len()).map(|lane| output["successors"]["slide-1"]["elements"][part(&document, what, lane)].as_str()).collect();
            let next: Vec<Option<String>> = expected.iter().map(|lane| lane.map(|lane| part(&output["document"], what, lane))).collect();
            assert_eq!(found, next.iter().map(Option::as_deref).collect::<Vec<_>>(), "{case}: {what}");
        }
    }
}

/// Several arrows can lead from one box to the same other one. What stands at an arrow tells which one it is, or else what its author calls it, but not a name that only
/// counts. One that nothing tells any more is gone.
#[test]
fn each_of_several_arrows_between_two_boxes_is_known_by_its_words() {
    let graph = |arrows: &[[&str; 2]]| json!({"title": "Flow", "layout": "diagram", "graph": {"nodes": [{"id": "client", "label": "Client"}, {"id": "server", "label": "Server"}],
        "edges": arrows.iter().map(|[id, label]| json!({"id": id, "source": "client", "target": "server", "label": label})).collect::<Vec<_>>()}});
    let (named, counted) = ([["log", "signs in"], ["ask", "asks"]], [["e1", "signs in"], ["e2", "asks"]]);
    for (case, before, after, expected) in [
        ("another one in front", &named, &[["hello", "says hello"], ["log", "signs in"], ["ask", "asks"]][..], ["log", "ask"]), ("the first one is gone", &named, &[["ask", "asks"]], ["", "ask"]),
        ("they change their places", &named, &[["ask", "asks"], ["log", "signs in"]], ["log", "ask"]), ("one has other words and another place", &named, &[["ask", "asks"], ["log", "has a password"]], ["log", "ask"]),
        ("the first one is gone, and there is another one at the end", &named, &[["ask", "asks"], ["bye", "signs out"]], ["", "ask"]),
        ("two names for the words of each other", &named, &[["log", "asks"], ["ask", "signs in"]], ["ask", "log"]), ("one gets other words where it is", &counted, &[["e1", "has a password"], ["e2", "asks"]], ["e1", "e2"]),
        ("a number for each, another one in front", &counted, &[["e1", "says hello"], ["e2", "signs in"], ["e3", "asks"]], ["e2", "e3"]), ("a number for each, the first one is gone", &counted, &[["e1", "asks"]], ["", "e1"]),
        ("a number for each, they change their places", &counted, &[["e1", "asks"], ["e2", "signs in"]], ["e2", "e1"]),
        ("no words, another one in front", &[["log", ""], ["ask", ""]], &[["hello", ""], ["log", ""], ["ask", ""]], ["log", "ask"]),
    ] {
        let document = made(&graph(before), Some("trust"));
        let line = |id: &str| if id.is_empty() { String::new() } else { format!("(connector {id})") };
        expect(case, &document, &changed(&document, &graph(after), None), &[0, 1].map(|at| [line(before[at][0]), line(expected[at])]).each_ref().map(|pair| pair.each_ref().map(String::as_str)));
    }
}

/// The words of a box are its name, also if they are a year. What its author calls it tells less, for that can be a number that only counts.
#[test]
fn a_box_that_is_a_year_stays_that_year() {
    let years = |years: &[&str]| json!({"title": "Flow", "layout": "diagram", "graph": {"nodes": years.iter().enumerate().map(|(at, year)| json!({"id": format!("n{at}"), "label": year})).collect::<Vec<_>>(),
        "edges": (1..years.len()).map(|at| json!({"id": format!("e{at}"), "source": format!("n{}", at - 1), "target": format!("n{at}")})).collect::<Vec<_>>()}});
    let document = made(&years(&["2023", "2024", "2025"]), Some("trust"));
    for (case, after, expected) in [
        ("the next year", &["2024", "2025", "2026"][..], [["2023", ""], ["2024", "2024"], ["2025", "2025"], ["(connector e1)", ""], ["(connector e2)", "(connector e1)"]]),
        ("one more in front", &["2022", "2023", "2024", "2025"], [["2023", "2023"], ["2024", "2024"], ["2025", "2025"], ["(connector e1)", "(connector e2)"], ["(connector e2)", "(connector e3)"]]),
    ] { expect(case, &document, &changed(&document, &years(after), None), &expected); }
}

/// A design can set a number in front of the name of an entry, or its value above it. The definition of the diagram tells which words are the name, and that goes along with
/// the entry into another form.
#[test]
fn a_name_is_found_behind_its_number_and_below_its_value() {
    type Form = (&'static str, Slide, fn(usize, &str) -> String);
    fn entries(names: &[&str], value: fn(usize) -> Value) -> Vec<Value> { names.iter().enumerate().map(|(at, name)| with(entry(name), value(at))).collect() }
    let forms: [Form; 3] = [
        ("cards", |names| with(columns(names), json!({"title": "What we compare"})), |_, name| format!("{name} {name} says why.")),
        ("a ranking", |names| diagram("ranking/balanced", json!({"kind": "items", "items": entries(names, |at| json!({"value": 90 - 10 * at}))})), |at, name| format!("0{} {name}", at + 1)),
        ("facts", |names| diagram("list-horizontal/fact-columns", json!({"kind": "fact_columns", "items": entries(names, |at| json!({"value": (40 + at).to_string(), "unit": "h"}))})), |at, name| format!("{} h {name} {name} says why.", 40 + at)),
    ];
    // A name can begin with a number of its own.
    let start = ["Storage", "7 rules", "Access"];
    for (from, slide, says) in &forms {
        let document = made(&slide(&start), Some("public"));
        for (to, other, next) in forms.iter().filter(|(to, ..)| to != from) {
            for names in [&start[..], &["7 rules", "Storage", "Access"], &["Order", "Storage", "7 rules", "Access"], &["7 rules", "Access"]] {
                let expected: Vec<[String; 2]> = start.iter().enumerate().map(|(at, name)| [says(at, name), names.iter().position(|other| other == name).map(|at| next(at, name)).unwrap_or_default()]).collect();
                expect(&format!("{from} that become {to}: {names:?}"), &document, &changed(&document, &other(names), None), &expected.iter().map(|pair| [pair[0].as_str(), pair[1].as_str()]).collect::<Vec<_>>());
            }
        }
    }
}

/// The same entries stand on cards, in a list or in a diagram, by how many there are and how the design sets them. What is said about one of them stays with it.
#[test]
fn an_entry_is_found_again_in_another_form() {
    let same = |count: usize| NAMES[..count].iter().map(|name| [*name, *name]).collect::<Vec<_>>();
    for design in ["trust", "dynamic", "minimal"] {
        let forms: [(&str, Slide, usize, usize); 7] = [("cards", columns, 4, 5), ("cards", columns, 5, 4), ("cards", columns, 5, 6), ("cards with icons", pictured, 4, 5), ("cards with icons", pictured, 5, 4), ("steps", process, 4, 5), ("steps", process, 6, 4)];
        for (what, slide, was, now) in forms {
            let before = made(&slide(&NAMES[..was]), Some(design));
            follow(&format!("{design}: {was} {what} become {now}"), &before, &changed(&before, &slide(&NAMES[..now]), None), &same(was.min(now)));
        }
        let steps = made(&process(&NAMES), Some(design));
        follow(&format!("{design}: six steps get a message"), &steps, &changed(&steps, &with(process(&NAMES), json!({"body": ["One sentence for all of them"]})), None), &same(6));
    }
    // The name of a step stands above its date, and the one of an item in front of its time.
    let items = [["Teams", "by Sep 10"], ["Budget", "by Sep 17"]].map(|[label, date]| json!({"label": label, "date": date}));
    let dated = |layout: &str| json!({"title": "Next steps", "layout": layout, "items": items});
    let steps = made(&dated("closing"), Some("dynamic"));
    expect("next steps that become an agenda", &steps, &changed(&steps, &dated("agenda"), None), &[["Teams", "Teams"], ["by Sep 10", "by Sep 10"], ["Budget", "Budget"], ["by Sep 17", "by Sep 17"]]);
    let slides: [(&str, Slide); 5] = [("cards", columns), ("cards with icons", pictured), ("steps", process), ("numbers", metrics), ("next steps", closing)];
    for (design, other) in [("dynamic", "public"), ("public", "dynamic"), ("dynamic", "minimal"), ("luxury", "dynamic"), ("trust", "luxury"), ("minimal", "stylish")] {
        for (what, slide) in slides {
            let section = slide(&NAMES[..3]);
            let before = made(&section, Some(design));
            follow(&format!("{what} from {design} to {other}"), &before, &changed(&before, &section, Some(other)), &same(3));
            // The slide has the look of the other design already if somebody has chosen it before.
            let before = restyled(&before, other);
            follow(&format!("{what} from {design}, by hand to {other}"), &before, &changed(&before, &section, None), &same(3));
        }
    }
}

/// Several entries can have the same date, the same value or the same short word. That does not make one of them the other.
#[test]
fn a_short_line_in_common_does_not_tell_which_entry_it_is() {
    let next = |steps: &[[&str; 3]]| json!({"title": "Next steps", "layout": "closing", "items": steps.iter().map(|[label, detail, date]| json!({"label": label, "detail": detail, "date": date})).collect::<Vec<_>>()});
    let risks = |risks: &[[&str; 2]]| json!({"title": "Risks", "layout": "columns", "items": risks.iter().map(|[label, detail]| json!({"label": label, "detail": detail})).collect::<Vec<_>>()});
    let numbers = |numbers: &[[&str; 2]]| json!({"title": "Use", "layout": "metrics", "metrics": numbers.iter().map(|[label, value]| json!({"label": label, "value": value})).collect::<Vec<_>>()});
    for (case, before, after, expected) in [
        ("a date", next(&[["Teams", "Choose two", "by Sep 10"], ["Budget", "Set it", "by Sep 17"], ["Room", "Book one", "by Sep 20"]]), next(&[["Budget", "Set it", "by Sep 17"], ["Contract", "Sign it", "by Sep 10"]]), [["Teams", ""], ["Budget", "Budget"]]),
        ("a word", risks(&[["Cost", "High"], ["Time", "Low"], ["Team", "Medium"]]), risks(&[["Time", "Low"], ["Law", "High"]]), [["Cost", ""], ["Time", "Time"]]),
        ("a value", numbers(&[["Errors", "0"], ["Users", "1,280"], ["Teams", "12"]]), numbers(&[["Users", "1,280"], ["Complaints", "0"]]), [["Errors", ""], ["Users", "Users"]]),
    ] {
        let document = made(&before, Some("public"));
        let output = changed(&document, &after, None);
        follow(case, &document, &output, &expected);
        if case == "a value" { expect(case, &document, &output, &[["0", ""], ["1,280", "1,280"]]); }
    }
    // Here a name has gone to the next card, and what explains them is where it was.
    let (files, versions, days) = ("Files are in many places", "Versions look alike to us", "Requests take two days");
    let document = made(&risks(&[["Storage", files], ["Names", versions], ["Access", days]]), Some("public"));
    let output = changed(&document, &risks(&[["Order", files], ["Storage", versions], ["Access", days]]), None);
    expect("a name", &document, &output, &[["Storage Files are in many places", "Order Files are in many places"], ["Names Versions look alike to us", "Storage Versions look alike to us"], ["Access Requests take two days", "Access Requests take two days"]]);
}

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
        ("a table with a message", cities("120"), with(cities("130"), json!({"body": ["Tokyo first"]})), Some("trust"), None, vec![["(table primary)", "(table table)"]]),
        ("a table with a region in front of the cities", sales, regions, Some("trust"), None, vec![["Sales and costs", "Where we earn most"], ["(table primary)", "(table primary)"]]),
        ("another picture in another form", page(320, "Before"), page(120, "After"), Some("trust"), None, vec![["(picture primary)", "(picture left)"], ["Before", "After"], ["Everybody finds the files here", "Everybody finds the files here"]]),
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
    assert_eq!(["slide-1", "slide-2", "slide-3"].map(place), [Some(0), Some(1), Some(2)]);
}

/// In the layout without a design an element is named by its place alone, and so is a text beside the cards. Such a name tells nothing where the words are somewhere else.
#[test]
fn a_name_that_says_only_the_place_belongs_to_what_stands_there() {
    let columns = |texts: &[&str]| json!({"title": "Reasons", "layout": "columns", "body": texts});
    let steps = |texts: &[&str]| json!({"title": "Steps", "layout": "process", "body": texts});
    let decide = |labels: [&str; 2], message: &str| json!({"title": "Reasons", "layout": "columns", "items": labels.map(|label| json!({"label": label})), "body": [message]});
    let [storage, names, access] = ["Files are in many places", "Versions look alike", "Requests take two days"];
    for (case, before, after, design, expected) in [
        ("the first of three is gone", columns(&[storage, names, access]), columns(&[names, access]), None, vec![[storage, ""], [names, names], [access, access]]),
        ("the second of three is gone", columns(&[storage, names, access]), columns(&[storage, access]), None, vec![[storage, storage], [names, ""], [access, access]]),
        ("one step has another name", steps(&["Ask", "Check", "Order"]), steps(&["Ask", "Approve", "Order"]), None, vec![["Ask", "Ask"], ["Check", "Approve"], ["Order", "Order"], ["(group process)", "(group process)"]]),
        ("a card that is the message", decide(["Decide", "Wait"], "Costs rise"), decide(["Wait", "Ask"], "Decide"), Some("public"), vec![["Decide", "Decide"], ["Wait", "Wait"], ["Costs rise", ""]]),
    ] {
        let document = made(&before, design);
        expect(case, &document, &changed(&document, &after, None), &expected);
    }
}

/// The same value can stand in a diagram several times. It is the one between the same two names, wherever it stands there, and what counts the entries stays at its place.
#[test]
fn a_value_in_a_diagram_is_known_by_the_names_around_it() {
    let picture = |preset: &str, data: Value| json!({"title": "Use", "layout": "diagram", "part": {"preset": preset, "data": data}});
    let quarters = |series: [(&str, [u32; 2]); 2]| picture("add-vertical-bar-graph/labeled", json!({"kind": "chart", "categories": ["Q1", "Q2"], "series": series.iter().map(|(name, values)| json!({"name": name, "values": values})).collect::<Vec<_>>()}));
    let (teams, guests) = (("Teams", [12, 24]), ("Guests", [24, 12]));
    let document = made(&quarters([teams, guests]), Some("trust"));
    expect("two series change their places", &document, &changed(&document, &quarters([guests, teams]), None), &[["Q1", "Q1"], ["Q2", "Q2"], ["Teams", "Teams"], ["Guests", "Guests"], ["12", "12"], ["24", "24"]]);

    let ranking = |items: &[(&str, u32)]| picture("ranking/focus", json!({"kind": "items", "center": "", "items": items.iter().map(|(name, value)| json!({"label": name, "detail": "", "value": value})).collect::<Vec<_>>()}));
    let items = [("Storage", 70), ("Names", 40), ("Access", 25)];
    let document = made(&ranking(&items), Some("trust"));
    expect("the first one is gone", &document, &changed(&document, &ranking(&items[1..]), None),
        &[["Storage", ""], ["70", ""], ["Names", "Names"], ["40", "40"], ["Access", "Access"], ["25", "25"], ["#01", "#01"], ["#02", "#02"], ["#03", ""]]);
}

/// What somebody has corrected on a slide is what it was, whatever its ID is by then.
#[test]
fn an_element_is_known_after_an_edit_by_hand() {
    let named = |labels: &[[&str; 2]], layout: &str| json!({"title": "Reasons", "layout": layout, "items": labels.iter().map(|[label, detail]| json!({"label": label, "detail": detail})).collect::<Vec<_>>()});
    let (storage, names, access) = (["Storage", "Many places"], ["Names", "Versions look alike"], ["Access", "Two days"]);
    let of = |document: &Value, name: &str| elements(document).into_iter().find(|element| told(element).starts_with(name)).map(|element| id(element).to_owned()).unwrap();
    let write = |document: &Value, id: &str, text: &str| edited(document, json!({"op": "replace_text_content", "id": id, "text": text}));

    // Another design by hand. The title of the next steps has the ID there that the message has here, and the picture has another one.
    let budget = "We need the budget in June";
    let steps = ["Choose the two teams with the most files", "Sign a contract for the first year"].map(|label| json!({"label": label, "detail": format!("{label}, as the board has decided it in May after two long meetings"), "date": "by June"}));
    let section = json!({"title": "Next steps", "layout": "closing", "body": [budget], "items": steps});
    let document = restyled(&made(&section, Some("public")), "minimal");
    expect("next steps in another design", &document, &changed(&document, &section, None), &[["Next steps", "Next steps"], [budget, budget]]);
    let reasons = NAMES[..4].iter().map(|name| json!({"label": name, "detail": format!("{name} costs all of us an hour on every working day, as the teams say")})).collect::<Vec<_>>();
    let section = json!({"title": "The start page", "layout": "image", "image": picture(320, 180, "The start page"), "items": reasons});
    let document = restyled(&made(&section, Some("public")), "minimal");
    follow("a picture in another design", &document, &changed(&document, &section, None), &[["start", "start"], ["Storage", "Storage"], ["Order", "Order"]]);

    // A word in the editor of a diagram. Every element in it has another ID by then.
    let swot = |first: &str| {
        let panels = [["Strengths", first], ["Weaknesses", "Yearly fees"], ["Opportunities", "Other work"], ["Threats", "Prices"]].map(|[heading, point]| json!({"heading": heading, "points": [point]}));
        json!({"title": "Picture", "layout": "diagram", "part": {"preset": "matrix/swot", "data": {"kind": "swot", "panels": panels}}})
    };
    let document = made(&swot("Starts at once"), Some("trust"));
    let spec: Value = serde_json::from_str(&document["parts"][0]["spec"].to_string().replace("Starts at once", "Starts today")).unwrap();
    let corrected = edited(&document, json!({"op": "update_part", "id": document["parts"][0]["element_id"], "spec": spec}));
    assert_ne!(of(&document, "Weaknesses"), of(&corrected, "Weaknesses"));
    for first in ["Starts at once", "Starts soon"] {
        expect("a corrected diagram", &corrected, &changed(&corrected, &swot(first), None), &[["(group primary)", "(group primary)"], ["Weaknesses", "Weaknesses"], ["Yearly fees", "Yearly fees"], ["Threats", "Threats"], ["Starts today", first]]);
    }

    // A box more in the editor of a graph.
    let flow = json!({"title": "Flow", "layout": "diagram", "graph": {"nodes": [{"id": "a", "label": "Documents"}, {"id": "b", "label": "Index"}, {"id": "c", "label": "Answers"}], "edges": [{"id": "ab", "source": "a", "target": "b"}, {"id": "bc", "source": "b", "target": "c"}]}});
    let document = made(&flow, Some("trust"));
    let more = edited(&document, json!({"op": "apply_graph", "id": document["parts"][0]["element_id"], "operations": [{"op": "put_node", "node": {"id": "d", "label": "Archive", "x": 400, "y": 260}}]}));
    expect("a box more", &more, &changed(&more, &flow, None), &[["(group primary)", "(group primary)"], ["Documents", "Documents"], ["Index", "Index"], ["Answers", "Answers"], ["Archive", ""], ["(connector ab)", "(connector ab)"], ["(connector bc)", "(connector bc)"]]);

    // Another word for a box in the editor, and in the report a box more in front. The one with another word is the same one by its ID.
    let spec: Value = serde_json::from_str(&document["parts"][0]["spec"].to_string().replace("\"Index\"", "\"Guide\"")).unwrap();
    let other = edited(&document, json!({"op": "update_part", "id": document["parts"][0]["element_id"], "spec": spec}));
    assert_eq!(of(&document, "Index"), of(&other, "Guide"));
    let mut front = flow.clone();
    front["graph"]["nodes"].as_array_mut().unwrap().insert(0, json!({"id": "z", "label": "People"}));
    front["graph"]["edges"].as_array_mut().unwrap().insert(0, json!({"id": "za", "source": "z", "target": "a"}));
    expect("another word in a graph", &other, &changed(&other, &front, None), &[["(group primary)", "(group primary)"], ["Documents", "Documents"], ["Guide", "Index"], ["Answers", "Answers"]]);

    // The same other word in the report, where each of the two arrows has the ID of the other one. An arrow is the one between the same two boxes.
    let mut turned: Value = serde_json::from_str(&flow.to_string().replace("\"Index\"", "\"Guide\"")).unwrap();
    turned["graph"]["edges"] = json!([{"id": "ab", "source": "b", "target": "c"}, {"id": "bc", "source": "a", "target": "b"}]);
    expect("arrows with other ends", &other, &changed(&other, &turned, None), &[["Documents", "Documents"], ["Guide", "Guide"], ["Answers", "Answers"], ["(connector ab)", "(connector bc)"], ["(connector bc)", "(connector ab)"]]);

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

    // Two cards whose words have changed their places on the slide alone. A comment is about what its element says.
    let turned = write(&write(&document, &of(&document, "Storage"), "Names\nVersions look alike"), &of(&document, "Names"), "Storage\nMany places");
    let output = changed(&turned, &named(&[storage, names, access], "columns"), None);
    expect("words that have changed their places", &turned, &output, &[["Names Versions look alike", "Names Versions look alike"], ["Storage Many places", "Storage Many places"]]);

    // The same with a number and a name in a diagram, and with a title and a text. If the report has other words for one of them by then, the title is the title still.
    let items = named(&[storage, names, access], "agenda");
    let document = made(&items, Some("trust"));
    let turned = write(&write(&document, &of(&document, "02"), "Names\nVersions look alike"), &of(&document, "Names"), "02");
    expect("a number and a name", &turned, &changed(&turned, &items, None), &[["Names Versions look alike", "Names Versions look alike"], ["02", "02"], ["Access Two days", "Access Two days"], ["03", "03"]]);
    let (wish, search) = ("What we want", "One search for all teams");
    let say = |text: &str| json!({"title": wish, "layout": "statement", "body": [text]});
    let document = made(&say(search), Some("trust"));
    let turned = write(&write(&document, &of(&document, wish), search), &of(&document, search), wish);
    expect("a title and a text", &turned, &changed(&turned, &say(search), None), &[[wish, wish], [search, search]]);
    expect("a title and another text", &turned, &changed(&turned, &say("Everybody finds everything"), None), &[[search, wish], [wish, "Everybody finds everything"]]);
}

/// What somebody has drawn was never in the report. So nothing on the new slide is the same, and nothing that the report had loses its place to it.
#[test]
fn what_somebody_has_drawn_has_no_successor() {
    let chart = |values: [u32; 2]| json!({"kind": "column", "categories": ["Q1", "Q2"], "series": [{"name": "Sales", "values": values}]});
    let sales = json!({"title": "Sales", "layout": "statement", "body": ["They grow"]});
    let document = drawn(&made(&sales, Some("trust")), "mine", with(chart([5, 6]), json!({"type": "chart"})));
    let output = changed(&document, &with(sales, json!({"layout": "chart", "chart": chart([1, 2])})), None);
    expect("a chart where the report has one later", &document, &output, &[["(chart mine)", ""], ["They grow", "They grow"]]);

    let cities = |sales: &str| json!({"title": "Cities", "layout": "table", "rows": [["City", "Sales"], ["Tokyo", sales]]});
    let document = drawn(&made(&cities("120"), Some("trust")), "mine", json!({"type": "table", "rows": [["a", "b"], ["c", "d"]], "font_size": 14}));
    let output = changed(&document, &with(cities("130"), json!({"body": ["Tokyo first"]})), None);
    expect("a table beside the one of the report", &document, &output, &[["(table mine)", ""], ["(table primary)", "(table table)"]]);

    let note = |text: &str| json!({"type": "text", "text": text, "font_size": 18, "color": "202525", "bold": false});
    let document = drawn(&drawn(&made(&columns(&NAMES[..3]), Some("trust")), "s1-message", note("Ask the teams")), "copy", note("Order says why."));
    let output = changed(&document, &with(columns(&NAMES[..4]), json!({"body": ["Storage first"]})), None);
    expect("a note with the name of a message", &document, &output, &[["Ask the teams", ""], ["Order says why.", ""]]);
}

/// The author of a graph gives its boxes and arrows names. These tell what a box in other words is, unless they only count the boxes.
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
            graph(&[["n1", "People"], ["n2", "Files"], ["n3", "Index"], ["n4", "Page"]], &[["e1", "n1", "n2"], ["e2", "n2", "n3"], ["e3", "n3", "n4"]]), vec![["Documents", ""], ["Index", "Index"], ["Page", "Page"], ["(connector e1)", ""], ["(connector e2)", "(connector e3)"]]),
        ("two boxes that change their words", three(&[["bc", "b", "c"]]), graph(&[["a", "Index"], ["b", "Documents"], ["c", "Page"]], &[["bc", "b", "c"]]), vec![["Documents", "Documents"], ["Index", "Index"], ["Page", "Page"]]),
    ] {
        let document = made(&before, Some("trust"));
        expect(case, &document, &changed(&document, &after, None), &expected);
    }
}

/// An icon is a part of its card, whatever picture it is.
#[test]
fn an_icon_stays_with_its_card() {
    let columns = |cards: &[(&str, u32)]| json!({"title": "Reasons", "layout": "columns", "items": cards.iter().map(|(name, size)| with(entry(name), json!({"icon": picture(*size, *size, "An icon")}))).collect::<Vec<_>>()});
    let document = made(&columns(&[("Storage", 40), ("Names", 41), ("Access", 42)]), Some("trust"));
    for (case, after, expected) in [
        ("two icons change their places", &[("Storage", 41), ("Names", 40), ("Access", 42)][..], [Some("s1-column-1-icon"), Some("s1-column-2-icon"), Some("s1-column-3-icon")]),
        ("the icon of a card that is gone is on another one", &[("Names", 40), ("Access", 42)], [None, Some("s1-left-icon"), Some("s1-right-icon")]),
        ("all have the same one", &[("Order", 40), ("Storage", 40), ("Names", 40), ("Access", 40)], [Some("s1-cell-1-2-icon"), Some("s1-cell-2-1-icon"), Some("s1-cell-2-2-icon")]),
    ] {
        let output = changed(&document, &columns(after), None);
        goes(case, &document, &output);
        let found = [1, 2, 3].map(|number| output["successors"]["slide-1"]["elements"][format!("s1-column-{number}-icon")].as_str());
        assert_eq!(found, expected, "{case}");
    }
}

/// A line, a dot or a disc has no words. In a diagram it stays with its entry, or between the same two texts.
#[test]
fn a_mark_in_a_diagram_stays_where_it_belongs() {
    let marks = |case: &str, document: &Value, output: &Value, lost: usize| {
        let pairs = goes(case, document, output);
        assert!(pairs.iter().all(|[was, next]| next.is_empty() || was.starts_with('(') == next.starts_with('(')), "{case}: {pairs:?}");
        assert_eq!(pairs.iter().filter(|[_, next]| next.is_empty()).count(), lost, "{case}: {pairs:?}");
    };
    // Only the box around the event that is emphasized comes and goes.
    let dates = |emphasis: Option<usize>| { let slide = timeline(&NAMES[..3]); match emphasis { Some(at) => with(slide, json!({"highlight": at})), None => slide } };
    for (from, to) in [(Some(1), Some(2)), (None, Some(1)), (Some(0), None)] {
        let document = made(&dates(from), Some("trust"));
        marks(&format!("{from:?} is emphasized, and then {to:?}"), &document, &changed(&document, &dates(to), None), usize::from(from.is_some()));
    }
    for (what, slide) in [("item", agenda as Slide), ("event", timeline)] {
        let document = made(&slide(&NAMES[1..4]), Some("trust"));
        for names in [&NAMES[..4], &NAMES[1..5]] { marks(&format!("one more {what}: {names:?}"), &document, &changed(&document, &slide(names), None), 0); }
        // Somebody has corrected a name in the editor of the diagram, and has put the diagram into a group with the title.
        let part = &document["parts"][0];
        let spec: Value = serde_json::from_str(&part["spec"].to_string().replace(&format!("\"{}\"", NAMES[2]), "\"Rights\"")).unwrap();
        let corrected = edited(&document, json!({"op": "update_part", "id": part["element_id"], "spec": spec}));
        let grouped = edited(&corrected, json!({"op": "edit_selection", "operation": {"op": "group", "ids": ["s1-title", part["element_id"]], "group_id": "together"}}));
        marks(&format!("a corrected {what} in a group"), &grouped, &changed(&grouped, &with(slide(&NAMES[1..4]), json!({"source": "The teams"})), None), 1);
    }
}

/// A diagram of the catalog.
fn diagram(preset: &str, data: Value) -> Value { json!({"title": "What we compare", "layout": "diagram", "part": {"preset": preset, "data": data}}) }

/// All rows have the same numbers, so that only their names tell them apart.
fn bars(names: &[&str]) -> Value {
    diagram("horizontal-bar-graph/bullet", json!({"kind": "bullet_graphs", "rows": names.iter().map(|name| json!({"label": name, "actual": 6, "target": 8, "ranges": [4, 7, 10]})).collect::<Vec<_>>()}))
}

fn discs(names: &[&str]) -> Value {
    diagram("matrix/harvey-balls", json!({"kind": "harvey_matrix", "columns": ["Speed", "Price"], "rows": names.iter().map(|name| json!({"label": name, "levels": [1, 3]})).collect::<Vec<_>>()}))
}

/// What a diagram is drawn with, in this order.
fn drawing(document: &Value) -> Vec<&Value> { elements(document).into_iter().filter(|element| id(element).starts_with("s1-primary-") || id(element).starts_with("s1-primary.")).collect() }

/// The bars and the discs in the row of a name have no words, and the numbers there are the same in every row. All of them go with the name.
#[test]
fn what_stands_in_the_row_of_a_name_goes_with_it() {
    let row = |document: &Value, name: &str| -> Vec<String> {
        let (all, middle) = (drawing(document), |element: &Value| element["y"].as_f64().unwrap() + element["height"].as_f64().unwrap() / 2.0);
        let own = all.iter().find(|element| told(element) == name).unwrap_or_else(|| panic!("{name} is not in the diagram"));
        all.iter().filter(|element| (middle(element) - middle(own)).abs() < own["height"].as_f64().unwrap() / 2.0 - 3.0).map(|element| id(element).to_owned()).collect()
    };
    let [storage, names, access, order, ..] = NAMES;
    for (what, slide) in [("bars", bars as Slide), ("discs", discs)] {
        let document = made(&slide(&[storage, names, access]), Some("trust"));
        for after in [&[names, storage, access][..], &[names, access], &[order, storage, names, access]] {
            let output = changed(&document, &slide(after), None);
            goes(what, &document, &output);
            let successors = &output["successors"]["slide-1"]["elements"];
            for name in [storage, names, access] {
                let own = row(&document, name);
                let next: Vec<Option<&str>> = own.iter().map(|id| successors[id].as_str()).collect();
                let there = if after.contains(&name) { row(&output["document"], name) } else { Vec::new() };
                assert!(own.len() > 5, "{what}: {name} has {own:?} beside it");
                assert_eq!(next, if there.is_empty() { vec![None; own.len()] } else { there.iter().map(|id| Some(id.as_str())).collect() }, "{what}: the row of {name} in {after:?}");
            }
        }
    }
}

/// A design writes the number of an entry in front of its name, or its value behind it. With another number or another value it is the same entry.
#[test]
fn a_name_is_known_by_its_words_whatever_number_is_beside_it() {
    let entries = |preset: &str, list: &[(&str, Option<u32>)]| {
        let items = list.iter().map(|(name, value)| match value { Some(value) => with(entry(name), json!({"value": value})), None => entry(name) }).collect::<Vec<_>>();
        diagram(preset, json!({"kind": "items", "center": "Service", "items": items}))
    };
    let steps = |list: &[&str]| diagram("flow/cards", json!({"kind": "step_cards", "steps": list.iter().map(|name| with(entry(name), json!({"outcome": format!("{name} is done")}))).collect::<Vec<_>>()}));
    let flows = |list: &[(&str, u32)]| {
        let nodes: Vec<Value> = list.iter().map(|(name, _)| *name).chain(["Sales"]).enumerate().map(|(at, name)| json!({"id": format!("n{at}"), "label": name})).collect();
        let links: Vec<Value> = list.iter().enumerate().map(|(at, (_, value))| json!({"from": format!("n{at}"), "to": format!("n{}", list.len()), "value": value})).collect();
        diagram("flow/sankey", json!({"kind": "sankey", "unit": "k", "nodes": nodes, "links": links}))
    };
    let ranked = |list: &[(&str, u32)]| entries("ranking/labeled", &list.iter().map(|(name, value)| (*name, Some(*value))).collect::<Vec<_>>());
    let around = |list: &[&str]| entries("radiation/labeled", &list.iter().map(|name| (*name, None)).collect::<Vec<_>>());
    for (case, before, after, expected) in [
        ("the first one is gone", ranked(&[("Storage", 70), ("Names", 40), ("Access", 25)]), ranked(&[("Names", 40), ("Access", 25)]),
            &[["01 Storage", ""], ["70", ""], ["Storage says why.", ""], ["02 Names", "01 Names"], ["40", "40"], ["Names says why.", "Names says why."], ["03 Access", "02 Access"], ["25", "25"]][..]),
        ("two change their places, and one has another value", ranked(&[("Storage", 70), ("Names", 40)]), ranked(&[("Names", 75), ("Storage", 70)]), &[["01 Storage", "02 Storage"], ["70", "70"], ["02 Names", "01 Names"], ["40", "75"]]),
        ("a step more", steps(&["Storage", "Names"]), steps(&["Order", "Storage", "Names"]),
            &[["STEP 1", "STEP 1"], ["STEP 2", "STEP 2"], ["Storage Storage says why.", "Storage Storage says why."], ["Storage is done", "Storage is done"], ["Names Names says why.", "Names Names says why."], ["Names is done", "Names is done"]]),
        // The names stand in the circle, and with their numbers in the list beside it.
        ("one more around a circle", around(&["Storage", "Names", "Access"]), around(&["Order", "Storage", "Names", "Access"]),
            &[["Storage", "Storage"], ["1. Storage", "2. Storage"], ["Names", "Names"], ["2. Names", "3. Names"], ["Access", "Access"], ["3. Access", "4. Access"], ["Service", "Service"]]),
        ("two change their places around a circle", around(&["Storage", "Names", "Access"]), around(&["Names", "Storage", "Access"]),
            &[["Storage", "Storage"], ["1. Storage", "2. Storage"], ["Names", "Names"], ["2. Names", "1. Names"], ["Access", "Access"], ["3. Access", "3. Access"]]),
        ("other values behind the names", flows(&[("Search", 48), ("Order", 32)]), flows(&[("Order", 36), ("Search", 44)]), &[["Search 48k", "Search 44k"], ["Order 32k", "Order 36k"], ["Sales 80k", "Sales 80k"]]),
    ] {
        let document = made(&before, Some("trust"));
        expect(case, &document, &changed(&document, &after, None), expected);
    }
}

/// The same words stand below several names. Each of them goes with the name that it is drawn behind.
#[test]
fn words_that_stand_there_several_times_go_with_the_name_above_them() {
    let groups = |preset: &str, list: &[[&str; 4]]| diagram(preset, json!({"kind": "groups", "groups": list.iter().map(|[name, items @ ..]| json!({"label": name, "items": items})).collect::<Vec<_>>()}));
    let around = |list: &[&str]| diagram("radiation/labeled", json!({"kind": "items", "center": "Service", "items": list.iter().map(|name| json!({"label": name, "detail": "By June"})).collect::<Vec<_>>()}));
    let [storage, names, access, order, ..] = NAMES;
    let teams = [[storage, "Plan", "Build", "Measure"], [names, "Plan", "Build", "Measure"]];
    let turned = [[storage, "Build", "Plan", "Measure"], [names, "Measure", "Plan", "Build"]];
    // What each text says without the number in front of it, and the name that is drawn before it.
    let written = |document: &Value| -> Vec<(String, [String; 2])> {
        let mut name = String::new();
        drawing(document).into_iter().map(|element| (element, told(element))).filter(|(element, words)| element["text"].as_str().is_some_and(|text| !text.is_empty()) && words != "Service").map(|(element, words)| {
            let words = words.trim_start_matches(|sign: char| sign.is_ascii_digit() || sign == '.' || sign == ' ').to_owned();
            if NAMES.contains(&words.as_str()) { name.clone_from(&words); }
            (id(element).to_owned(), [words, name.clone()])
        }).collect()
    };
    for (case, before, after) in [
        ("items in another order", groups("list-set/balanced", &teams), groups("list-set/balanced", &turned)), ("headings in another order", groups("list-set/balanced", &teams), groups("list-set/balanced", &[teams[1], teams[0]])),
        ("items of a set in another order", groups("set/balanced", &teams), groups("set/balanced", &turned)), ("one more", around(&NAMES[..3]), around(&[order, storage, names, access])),
        ("another order", around(&NAMES[..3]), around(&[names, access, storage])), ("one less", around(&NAMES[..3]), around(&[names, access])),
    ] {
        let document = made(&before, Some("trust"));
        let output = changed(&document, &after, None);
        goes(case, &document, &output);
        let now = written(&output["document"]);
        for (id, was) in written(&document) {
            let next = output["successors"]["slide-1"]["elements"][&id].as_str().map(|next| now.iter().find(|(id, _)| id == next).unwrap_or_else(|| panic!("{case}: {next} says nothing")).1.clone());
            assert_eq!(next, now.iter().find(|(_, next)| *next == was).map(|_| was.clone()), "{case}: {was:?}");
        }
    }
}

/// A comment on a cell of a table is about its row and its column, whatever stands there by now. A longer note is known by its words.
#[test]
fn a_cell_belongs_to_its_row_and_its_column() {
    let duties = |roles: [&str; 2], tasks: [(&str, [&str; 2]); 2]| {
        diagram("matrix/raci", json!({"kind": "raci", "roles": roles, "tasks": tasks.map(|(name, letters)| json!({"label": name, "assignments": letters}))}))
    };
    let journey = |notes: [&str; 3]| {
        let rows = [("Pain", notes), ("Help", ["Filters", "Summaries", "A contact"])].map(|(name, cells)| json!({"label": name, "cells": cells}));
        diagram("flow/journey", json!({"kind": "journey", "stages": ["Search", "Read", "Decide"], "emotions": [1, -1, 2], "rows": rows}))
    };
    let (choose, train) = (("Choose the tool", ["A", "R"]), ("Train the teams", ["I", "A/R"]));
    let first = duties(["Sponsor", "Office"], [choose, train]);
    let same = ["Choose the tool", "Train the teams", "Sponsor", "Office", "A", "R", "I", "A/R"].map(|words| [words, words]);
    for (case, before, after, expected) in [
        ("tasks in another order", &first, duties(["Sponsor", "Office"], [train, choose]), &same[..]),
        ("roles in another order", &first, duties(["Office", "Sponsor"], [("Choose the tool", ["R", "A"]), ("Train the teams", ["A/R", "I"])]), &same),
        ("other letters", &first, duties(["Sponsor", "Office"], [("Choose the tool", ["R", "A"]), train]), &[["Choose the tool", "Choose the tool"], ["A", "R"], ["R", "A"], ["I", "I"], ["A/R", "A/R"]]),
        ("notes in another order", &journey(["Too many hits", "Long pages", "Nobody answers"]), journey(["Nobody answers", "Long pages", "Too many hits"]),
            &[["Too many hits", "Too many hits"], ["Long pages", "Long pages"], ["Nobody answers", "Nobody answers"], ["Pain", "Pain"], ["Filters", "Filters"]]),
    ] {
        let document = made(before, Some("trust"));
        expect(case, &document, &changed(&document, &after, None), expected);
    }
}

/// Somebody has added an entry in the editor of a diagram. If the changed report has it, too, it is that one. If not, it is gone, and the others are what they were.
#[test]
fn an_entry_that_somebody_has_added_to_a_diagram_is_known_where_the_report_gets_it_too() {
    let [first, second, third, ..] = NAMES;
    for (what, slide) in [("items", agenda as Slide), ("events", timeline), ("bars", bars), ("discs", discs)] {
        let (before, more) = (slide(&NAMES[..2]), slide(&NAMES[..3]));
        let (document, mut spec) = (made(&before, Some("trust")), made(&more, Some("trust"))["parts"][0]["spec"].clone());
        // The new entry of a list has no ID yet. The others have those of this deck, which are the same in both.
        for list in ["items", "events"] { if let Some(added) = spec["data"].get_mut(list).and_then(|entries| entries.get_mut(2)) { added.as_object_mut().unwrap().remove("id"); } }
        let added = edited(&document, json!({"op": "update_part", "id": document["parts"][0]["element_id"], "spec": spec}));
        for (case, after, third_now) in [("the report has it, too", more, third), ("the report has another title only", with(before, json!({"title": "What is next"})), "")] {
            follow(&format!("{what}: {case}"), &added, &changed(&added, &after, None), &[[first, first], [second, second], [third, third_now]]);
        }
    }
}

/// The only picture of a diagram is the same one, whatever stands beside it.
#[test]
fn a_diagram_keeps_its_only_picture() {
    let callouts = |names: &[&str]| {
        let list: Vec<Value> = names.iter().enumerate().map(|(at, name)| with(entry(name), json!({"x": 0.2 + 0.2 * at as f64, "y": 0.3}))).collect();
        diagram("list-enumeration/screenshot-callouts", json!({"kind": "screenshot_callouts", "image": picture(320, 200, NAMES[1]), "callouts": list}))
    };
    let document = made(&callouts(&NAMES[..3]), Some("trust"));
    for names in [&NAMES[1..3], &NAMES[1..5]] { follow(&format!("{names:?}"), &document, &changed(&document, &callouts(names), None), &[[NAMES[1], NAMES[1]], [NAMES[2], NAMES[2]]]); }
}

/// A diagram whose entries have a name and something that is said about each of them.
fn items(preset: &str, list: &[(&str, Value)]) -> Value { diagram(preset, json!({"kind": "items", "items": list.iter().map(|(name, more)| with(json!({"label": name}), more.clone())).collect::<Vec<_>>()})) }

/// A table with a number in each of its cells.
fn table(columns: [&str; 3], rows: &[(&str, [u32; 3])]) -> Value {
    diagram("matrix/heatmap", json!({"kind": "heatmap", "columns": columns, "rows": rows.iter().map(|(name, values)| json!({"label": name, "values": values})).collect::<Vec<_>>()}))
}

fn tasks(list: &[[&str; 4]]) -> Value {
    diagram("list/checklist", json!({"kind": "checklist", "items": list.iter().map(|[name, owner, due, status]| json!({"label": name, "owner": owner, "due": due, "status": status})).collect::<Vec<_>>()}))
}

/// The elements of a diagram that are like this, each with the ID of its successor.
fn reached<'a>(document: &'a Value, output: &'a Value, like: fn(&Value) -> bool) -> Vec<(&'a Value, Option<&'a str>)> {
    let successors = &output["successors"]["slide-1"]["elements"];
    drawing(document).into_iter().filter(|element| like(element)).map(|element| (element, successors[id(element)].as_str())).collect()
}

/// Where the middle of an element is.
fn center(element: &Value) -> [f64; 2] { [("x", "width"), ("y", "height")].map(|(from, long)| element[from].as_f64().unwrap() + element[long].as_f64().unwrap() / 2.0) }

/// A year or a letter can be a name, and a name can begin with digits behind the number that the design writes in front of it.
#[test]
fn an_entry_can_be_called_by_a_number() {
    let ranked = |names: &[&str]| items("ranking/balanced", &names.iter().zip([90, 80, 70, 60]).map(|(name, value)| (*name, json!({"value": value}))).collect::<Vec<_>>());
    let numbers = |columns| table(columns, &[("North", [92, 94, 95]), ("East", [88, 86, 84])]);
    let next = |columns| table(columns, &[("North", [94, 95, 97]), ("East", [86, 84, 81])]);
    for (case, before, after, expected) in [
        ("the years of a table move on", numbers(["2023", "2024", "2025"]), next(["2024", "2025", "2026"]), &[["2023", ""], ["2024", "2024"], ["2025", "2025"], ["92", ""], ["94", "94"], ["95", "95"], ["88", ""], ["86", "86"]][..]),
        ("columns that have a letter", numbers(["A", "B", "C"]), next(["B", "C", "D"]), &[["A", ""], ["B", "B"], ["C", "C"], ["92", ""], ["94", "94"], ["95", "95"]]),
        ("names that begin with digits", ranked(&["5G network", "2FA", "2025"]), ranked(&["2026", "2FA", "5G network", "2025"]),
            &[["01 5G network", "03 5G network"], ["90", "70"], ["02 2FA", "02 2FA"], ["80", "80"], ["03 2025", "04 2025"], ["70", "60"]]),
    ] {
        let document = made(&before, Some("trust"));
        expect(case, &document, &changed(&document, &after, None), expected);
    }
}

/// The value of an entry, its difference and what it is compared with are no names. With other ones the entry is the same.
#[test]
fn a_value_goes_with_the_name_above_it() {
    let cards = |list: [[&str; 4]; 3]| {
        let cards = list.map(|[name, value, delta, comparison]| json!({"label": name, "value": value, "unit": "%", "delta": delta, "comparison": comparison, "status": "good"}));
        diagram("list-horizontal/kpi-cards", json!({"kind": "kpi_cards", "cards": cards}))
    };
    let document = made(&cards([["Occupancy", "71", "+2.1 pt", "May 68.9"], ["Punctuality", "92", "-0.4 pt", "May 92.4"], ["Returns", "4", "+0.3 pt", "May 3.7"]]), Some("trust"));
    let after = cards([["Punctuality", "95", "+3.0 pt", "June 92"], ["Occupancy", "74", "+3.0 pt", "June 71"], ["Returns", "3", "-1.0 pt", "June 4"]]);
    let expected = [["Occupancy", "Occupancy"], ["71 % +2.1 pt May 68.9", "74 % +3.0 pt June 71"], ["92 % -0.4 pt May 92.4", "95 % +3.0 pt June 92"], ["4 % +0.3 pt May 3.7", "3 % -1.0 pt June 4"]];
    expect("two change their places in the next month", &document, &changed(&document, &after, None), &expected);
}

/// Ratings from 1 to 5 do not count the entries, though all of these numbers are there.
#[test]
fn a_rating_stays_in_its_cell() {
    let ratings = |first| table(["Price", "Speed", "Support"], &[("Tool A", [first, 4, 5]), ("Tool B", [1, 2, 3]), ("Tool C", [5, 1, 2])]);
    let document = made(&ratings(3), Some("trust"));
    let output = changed(&document, &ratings(4), None);
    let expected: Vec<Option<&str>> = drawing(&output["document"]).into_iter().map(|element| Some(id(element))).collect();
    assert_eq!(reached(&document, &output, |_| true).into_iter().map(|(_, next)| next).collect::<Vec<_>>(), expected, "{:?}", goes("another rating", &document, &output));
}

/// Several entries can have the same owner or the same state. Only a longer explanation tells which one it is about, or the place between the same two entries as before.
#[test]
fn what_several_entries_can_have_does_not_tell_which_one_it_is() {
    let steps = |list: &[(&str, &str)]| items("flow/balanced", &list.iter().map(|(name, detail)| (*name, json!({"detail": detail}))).collect::<Vec<_>>());
    let [tents, band, plan] = [["Order the tents", "Mia", "3 May", "open"], ["Book the band", "Tom", "10 May", "open"], ["Print the plan", "Ana", "17 May", "open"]];
    let [model, teams] = [("Build the model", "Planned"), ("Train the teams", "Not yet")];
    for (case, before, after, expected) in [
        ("a new task of the same owner", tasks(&[tents, band, plan]), tasks(&[band, plan, ["Clean the hall", "Mia", "24 May", "open"]]),
            &[["Order the tents", ""], ["Mia", ""], ["3 May", ""], ["Book the band", "Book the band"], ["Tom", "Tom"], ["10 May", "10 May"], ["Ana", "Ana"]][..]),
        ("a new step in the same state", steps(&[("Collect the data", "In progress"), model, teams]), steps(&[model, teams, ("Write the guide", "In progress")]), &[["Collect the data", ""], ["In progress", ""], ["Planned", "Planned"]]),
        ("a step with another name", steps(&[("Collect the data", "All teams send their lists."), model, teams]), steps(&[model, teams, ("Gather the lists", "All teams send their lists.")]),
            &[["Collect the data", "Gather the lists"], ["All teams send their lists.", "All teams send their lists."], ["Build the model", "Build the model"]]),
        ("a task with another name between the same two", tasks(&[tents, band, plan]), tasks(&[tents, ["Hire the band", "Tom", "10 May", "open"], plan]), &[["Book the band", "Hire the band"], ["Tom", "Tom"], ["Mia", "Mia"]]),
    ] {
        let document = made(&before, Some("trust"));
        expect(case, &document, &changed(&document, &after, None), expected);
    }
}

/// The last item of one list and the first one of the next stand beside each other in the drawing, but they are not the same one.
#[test]
fn an_item_stays_in_its_list() {
    let groups = |sales: &[&str], finance: &[&str]| diagram("list-set/balanced", json!({"kind": "groups", "groups": [{"label": "Sales", "items": sales}, {"label": "Finance", "items": finance}]}));
    let document = made(&groups(&["Forecast", "Offers", "Contracts"], &["Budget", "Invoices"]), Some("trust"));
    for (case, sales, next) in [("one less", &["Forecast", "Offers"][..], ""), ("another name", &["Forecast", "Offers", "Deals"], "Deals")] {
        expect(case, &document, &changed(&document, &groups(sales, &["Cash plan", "Budget", "Invoices"]), None), &[["Contracts", next], ["Offers", "Offers"], ["Budget", "Budget"], ["Invoices", "Invoices"]]);
    }
}

/// An item can move from one layer to another. The box of each layer stays with the others in it.
#[test]
fn a_box_stays_with_most_of_the_names_in_it() {
    let layers = |list: [&[&str]; 3]| {
        let layers = ["Channels", "Services", "Data"].iter().zip(list).map(|(name, items)| json!({"label": name, "items": items.iter().map(|item| json!({"label": item})).collect::<Vec<_>>()})).collect::<Vec<_>>();
        diagram("layer/stack", json!({"kind": "stack", "layers": layers}))
    };
    let document = made(&layers([&["Web", "Phone", "Store"], &["Orders", "Payment"], &["Customers", "Products"]]), Some("trust"));
    let boxes = |element: &Value| element["preset"] == "roundRect" && element["text"].as_str().is_none_or(str::is_empty);
    for (case, list) in [("to the next layer", [&["Phone", "Store"][..], &["Web", "Orders", "Payment"], &["Customers", "Products"]]), ("to the last layer", [&["Phone", "Store"], &["Orders", "Payment"], &["Customers", "Products", "Web"]])] {
        let output = changed(&document, &layers(list), None);
        let expected: Vec<Option<&str>> = drawing(&output["document"]).into_iter().filter(|element| boxes(element)).map(|element| Some(id(element))).collect();
        let found: Vec<Option<&str>> = reached(&document, &output, boxes).into_iter().map(|(_, next)| next).collect();
        assert_eq!((found.len(), found), (3, expected), "{case}: {:?}", goes(case, &document, &output));
    }
}

/// A comment on a mark is about its cell or its task, whatever the mark says by now.
#[test]
fn a_mark_stays_in_its_cell_when_it_looks_otherwise() {
    let checks = |cell: &str| {
        let rows = [("Backup", ["yes", "no"]), ("Support", ["yes", cell]), ("Export", ["partial", "yes"])].map(|(name, cells)| json!({"label": name, "cells": cells}));
        diagram("matrix/checks", json!({"kind": "checks", "corner_label": "Item", "columns": [{"label": "Plan A"}, {"label": "Plan B"}], "rows": rows}))
    };
    let states = |first: &str, last: &str| tasks(&[["Order the tents", "Mia", "3 May", first], ["Book the band", "Tom", "10 May", last], ["Print the plan", "Ana", "17 May", "open"]]);
    for (case, before, after) in [("yes is no by now", checks("yes"), checks("no")), ("no is yes by now", checks("no"), checks("yes")), ("a task is done and one is blocked", states("open", "done"), states("done", "blocked"))] {
        let document = made(&before, Some("trust"));
        let output = changed(&document, &after, None);
        let now = drawing(&output["document"]);
        for (element, next) in reached(&document, &output, |element| element["text"].as_str().is_none_or(str::is_empty)) {
            let next = next.and_then(|next| now.iter().find(|element| id(element) == next)).unwrap_or_else(|| panic!("{case}: {} at {:?} is gone", told(element), center(element)));
            assert!(center(element).iter().zip(center(next)).all(|(was, is)| (was - is).abs() < 6.0), "{case}: {} is at {:?} by now and not at {:?}", told(element), center(next), center(element));
        }
    }
}

/// The line under the headings of a table and those between its rows belong to no row, so each of them stays where it is when there is one more.
#[test]
fn the_lines_of_a_table_stay_where_they_are() {
    let duties = |tasks: &[(&str, [&str; 3])]| {
        let tasks = tasks.iter().map(|(name, letters)| json!({"label": name, "assignments": letters})).collect::<Vec<_>>();
        diagram("matrix/raci", json!({"kind": "raci", "roles": ["Lead", "Design", "Legal"], "tasks": tasks}))
    };
    let all = [("Order the tents", ["A", "R", "C"]), ("Book the band", ["R", "A", "I"]), ("Print the plan", ["I", "R", "A"]), ("Clean the hall", ["A", "C", "R"])];
    let document = made(&duties(&all[1..]), Some("trust"));
    let output = changed(&document, &duties(&all), None);
    let now = drawing(&output["document"]);
    let lines = reached(&document, &output, |element| element["preset"] == "rect" && element["height"].as_f64().unwrap() < 4.0);
    assert!(lines.len() > 1, "{} lines", lines.len());
    for (element, next) in lines {
        let next = now.iter().find(|element| Some(id(element)) == next).unwrap_or_else(|| panic!("the line at {:?} is gone", center(element)));
        assert_eq!([&next["y"], &next["height"]], [&element["y"], &element["height"]]);
    }
}

/// A number in front of a name says which one of them this is. Anywhere else, such as in a field of two axes, it marks its entry.
#[test]
fn a_number_goes_with_its_entry_where_no_name_stands_behind_it() {
    let field = |list: &[(&str, f64, f64)]| {
        let axis = |name: &str| json!({"label": name, "low": "Low", "high": "High"});
        let items = list.iter().map(|(name, x, y)| json!({"label": name, "x": x, "y": y})).collect::<Vec<_>>();
        diagram("matrix/quadrant", json!({"kind": "quadrant", "quadrants": ["Do first", "Plan", "If time allows", "Leave out"], "x_axis": axis("Effort"), "y_axis": axis("Benefit"), "items": items}))
    };
    let all = [("Reply templates", 0.18, 0.72), ("Service page", 0.4, 0.9), ("Chat assistant", 0.82, 0.78), ("Mobile app", 0.7, 0.2)];
    let document = made(&field(&all[1..]), Some("trust"));
    let output = changed(&document, &field(&all), None);
    let now = drawing(&output["document"]);
    let numbers = |element: &Value| element["text"].as_str().is_some_and(|text| text.parse::<u32>().is_ok());
    let found: Vec<[String; 2]> = reached(&document, &output, numbers).into_iter().map(|(element, next)| {
        let next = now.iter().find(|element| Some(id(element)) == next).unwrap_or_else(|| panic!("{} is gone", told(element)));
        assert_eq!(center(element), center(next), "{} is somewhere else by now", told(element));
        [told(element), told(next)]
    }).collect();
    // The three in the field are drawn first, and then those in the list beside it.
    assert_eq!(found, [["1", "2"], ["2", "3"], ["3", "4"], ["1", "1"], ["2", "2"], ["3", "3"]]);
}

/// An arrow has no words. It is the same one if it leads from the same entry to the same next one, and the arc of a circle is the one with the number of its entry.
#[test]
fn an_arrow_goes_along_with_its_entries() {
    let list = |preset: &str, names: &[&str]| items(preset, &names.iter().map(|name| (*name, json!({"detail": format!("{name} says why.")}))).collect::<Vec<_>>());
    let [storage, names, access, order, ..] = NAMES;
    for (case, preset, after, expected) in [
        ("one more between the first two", "flow/balanced", [storage, order, names, access], &[None, Some(2)][..]), ("one more at the end", "flow/balanced", [storage, names, access, order], &[Some(0), Some(1)]),
        ("one more in front", "cycle/balanced", [order, storage, names, access], &[Some(1), Some(2), Some(3)]),
    ] {
        let document = made(&list(preset, &[storage, names, access]), Some("trust"));
        let output = changed(&document, &list(preset, &after), None);
        let arrows = |element: &Value| element["type"] == "polygon";
        let now: Vec<&str> = drawing(&output["document"]).into_iter().filter(|element| arrows(element)).map(id).collect();
        let found: Vec<Option<usize>> = reached(&document, &output, arrows).into_iter().map(|(_, next)| next.map(|next| now.iter().position(|other| *other == next).unwrap())).collect();
        assert_eq!(found, expected, "{case}");
    }
}

/// A design draws the ID of a risk twice, in the matrix and in the list beside it. Both go with their risk, also where two of them have come into the same field.
#[test]
fn a_risk_keeps_its_dot() {
    let risks = |list: &[(&str, &str, u32, u32)]| {
        diagram("matrix/risk", json!({"kind": "risk_matrix", "risks": list.iter().map(|(id, name, likelihood, impact)| json!({"id": id, "label": name, "likelihood": likelihood, "impact": impact})).collect::<Vec<_>>()}))
    };
    let [delay, budget, staff] = [("R1", "Supplier delay"), ("R2", "Budget overrun"), ("R3", "Staff turnover")];
    let at = |(id, name): (&'static str, &'static str), likelihood, impact| (id, name, likelihood, impact);
    for (case, before, after) in [
        ("into the field of the next one", vec![at(delay, 3, 3), at(budget, 2, 3)], vec![at(delay, 2, 3), at(budget, 2, 3)]),
        ("out of the same field", vec![at(delay, 4, 2), at(budget, 4, 2), at(staff, 1, 5)], vec![at(delay, 4, 2), at(budget, 2, 2), at(staff, 1, 5)]),
        ("past each other", vec![at(delay, 1, 4), at(budget, 5, 4), at(staff, 3, 2)], vec![at(delay, 5, 4), at(budget, 1, 4), at(staff, 3, 2)]),
        ("in another order", vec![at(delay, 3, 3), at(budget, 3, 3), at(staff, 2, 1)], vec![at(staff, 3, 3), at(delay, 3, 3), at(budget, 1, 2)]),
    ] {
        let document = made(&risks(&before), Some("trust"));
        let output = changed(&document, &risks(&after), None);
        let now = drawing(&output["document"]);
        let numbers = reached(&document, &output, |element| element["text"].as_str().is_some_and(|text| ["R1", "R2", "R3"].contains(&text.trim())));
        assert_eq!(numbers.len(), 2 * before.len(), "{case}");
        for (element, next) in numbers {
            let next = now.iter().find(|element| Some(id(element)) == next).unwrap_or_else(|| panic!("{case}: {} at {:?} is gone", told(element), center(element)));
            // The one in the matrix has another size than the one in the list.
            assert_eq!((told(next), &next["width"]), (told(element), &element["width"]), "{case}: at {:?}", center(element));
        }
    }
}

/// What stands in the row of one name and in the column of another one never goes to another cell. Where nothing like it is there any more it is gone.
#[test]
fn what_is_in_a_cell_never_goes_to_another_one() {
    let names = ["Tokyo office", "Osaka office", "Kobe office"];
    let duties = |roles: [&str; 3], rows: [[&str; 3]; 3]| diagram("matrix/raci", json!({"kind": "raci", "roles": roles, "tasks": names.iter().zip(rows).map(|(name, letters)| json!({"label": name, "assignments": letters})).collect::<Vec<_>>()}));
    let checks = |columns: [&str; 3], rows: [[&str; 3]; 3]| diagram("matrix/checks", json!({"kind": "checks", "corner_label": "Office", "columns": columns.map(|name| json!({"label": name})), "rows": names.iter().zip(rows).map(|(name, cells)| json!({"label": name, "cells": cells})).collect::<Vec<_>>()}));
    let levels = |columns: [&str; 3], rows: [[u32; 3]; 3]| diagram("matrix/harvey-balls", json!({"kind": "harvey_matrix", "columns": columns, "rows": names.iter().zip(rows).map(|(name, levels)| json!({"label": name, "levels": levels})).collect::<Vec<_>>()}));
    let (columns, turned) = (["Speed", "Costs", "Scale"], ["Scale", "Costs", "Speed"]);
    // The row and the column of an element, if it is in a cell.
    let cell = |document: &Value, element: &Value| {
        let small = element["width"].as_f64().unwrap() < 200.0 && element["height"].as_f64().unwrap() < 90.0;
        let near = |names: &[&str; 3], line: usize, far: f64| drawing(document).into_iter().find(|other| names.contains(&told(other).as_str()) && (center(other)[line] - center(element)[line]).abs() < far).map(told);
        near(&names, 1, 16.0).zip(near(&columns, 0, 30.0)).filter(|(row, column)| small && ![row, column].contains(&&told(element)))
    };
    for (case, before, after, [own, kept]) in [
        ("an empty cell is another one by now", duties(columns, [["A/R", "C", ""], ["C", "A/R", "C"], ["I", "R", "A"]]), duties(columns, [["A/R", "", "I"], ["C", "A/R", "C"], ["I", "R", "A"]]), [8, 7]),
        ("the first column has the same letter, but another name", duties(columns, [["A/R", "C", "I"], ["A/R", "I", "C"], ["A/R", "R", "I"]]), duties(turned, [["A/R", "C", ""], ["A/R", "", "I"], ["A/R", "I", ""]]), [9, 6]),
        ("two answers are others by now", checks(columns, [["no", "partial", "yes"], ["no", "partial", "yes"], ["partial", "yes", "yes"]]), checks(columns, [["partial", "partial", "yes"], ["no", "partial", "yes"], ["no", "yes", "yes"]]), [18, 18]),
        ("two levels are others by now", levels(columns, [[1, 4, 4], [4, 3, 0], [4, 4, 3]]), levels(columns, [[4, 4, 4], [2, 3, 0], [4, 4, 3]]), [15, 13]),
    ] {
        let document = made(&before, Some("trust"));
        let output = changed(&document, &after, None);
        let now = drawing(&output["document"]);
        let (mut all, mut found) = (0, 0);
        for (element, next) in reached(&document, &output, |_| true) {
            let Some(place) = cell(&document, element) else { continue };
            all += 1;
            let Some(next) = next else { continue };
            found += 1;
            let next = now.iter().find(|element| id(element) == next).unwrap();
            assert_eq!(cell(&output["document"], next), Some(place), "{case}: {}", told(element));
        }
        assert_eq!([all, found], [own, kept], "{case}: {:?}", goes(case, &document, &output));
    }
}

/// The lines of a tree belong to the entry that they lead to, also if that is below another one by now.
#[test]
fn the_lines_of_a_tree_go_with_the_entry_that_they_lead_to() {
    let tree = |nodes: &[[&str; 2]]| diagram("tree/labeled", json!({"kind": "tree", "nodes": nodes.iter().map(|[name, parent]| json!({"id": name.to_lowercase(), "label": name, "parent": (!parent.is_empty()).then(|| parent.to_lowercase())})).collect::<Vec<_>>()}));
    let start = [["Board", ""], ["Product", "Board"], ["Finance", "Board"], ["Legal", "Product"], ["People", "Finance"]];
    let document = made(&tree(&start), Some("trust"));
    // Two lines lead to an entry: one down to half the height of its box, and one from there to the box.
    let line = |document: &Value, line: &Value| {
        let end = line["y"].as_f64().unwrap() + line["height"].as_f64().unwrap();
        let name = drawing(document).into_iter().find(|name| !told(name).is_empty() && name["type"] == "text" && (center(name)[1] - end).abs() < 1.0).map(told).expect("an entry at the end of the line");
        (name, line["width"].as_f64() > line["height"].as_f64())
    };
    for (case, after) in [
        ("another one above it", &[["Board", ""], ["Product", "Board"], ["Finance", "Board"], ["Legal", "Finance"], ["People", "Finance"]][..]),
        ("one more in front", &[["Board", ""], ["Support", "Board"], ["Product", "Board"], ["Finance", "Board"], ["Legal", "Product"], ["People", "Finance"]]),
        ("one less", &[["Board", ""], ["Product", "Board"], ["Finance", "Board"], ["People", "Finance"]]),
        ("two change their places", &[["Board", ""], ["Finance", "Board"], ["Product", "Board"], ["Legal", "Product"], ["People", "Finance"]]),
        ("two change their places, and one is below another one", &[["Board", ""], ["Finance", "Board"], ["Product", "Finance"], ["Legal", "Product"], ["People", "Board"]]),
    ] {
        let output = changed(&document, &tree(after), None);
        let lines = reached(&document, &output, |element| element["type"] == "connector");
        assert_eq!(lines.len(), 2 * (start.len() - 1), "{case}");
        for (element, next) in lines {
            let own = line(&document, element);
            let expected = after.iter().any(|[name, _]| *name == own.0).then(|| own.clone());
            let next = next.map(|next| line(&output["document"], drawing(&output["document"]).into_iter().find(|element| id(element) == next).unwrap()));
            assert_eq!(next, expected, "{case}: the line to {}", own.0);
        }
    }
}

/// A diagram with something to click is followed like any other one, though its elements are called otherwise. The entry that is chosen stands there twice.
#[test]
fn what_stands_in_a_diagram_with_something_to_click_goes_with_its_entry() {
    let shown = |template: &str, list: [(&str, &str, u32); 3]| {
        let items = list.map(|(name, group, value)| json!({"id": name.to_lowercase(), "label": name, "group_id": group, "value": value, "unit": "events", "detail": format!("{name} says why."), "action": format!("Ask the {name}."), "values": [format!("{name} first"), format!("{name} then")]}));
        let groups = json!([{"id": "before", "label": "Before"}, {"id": "after", "label": "After"}]);
        diagram(&format!("interactive/{template}"), json!({"kind": "interactive", "spec": {"version": 1, "template": template, "source": "Synthetic data", "dimensions": ["Purpose", "Control"], "groups": groups, "items": items, "initial_state": {"selected_id": "harbor"}}}))
    };
    let (harbor, valley, meadow) = (("Harbor", "before", 120), ("Valley", "after", 60), ("Meadow", "after", 40));
    // The name in whose row something stands. The panel on the right is about the one that is chosen.
    let whose = |all: &[&Value], element: &Value| {
        let row = |name: &&&Value| { let [top, high] = ["y", "height"].map(|field| name[field].as_f64().unwrap()); (top..top + high).contains(&center(element)[1]) };
        let named = all.iter().filter(|other| other["x"] == 0.0 && ["Harbor", "Valley", "Meadow"].iter().any(|name| other["text"] == *name));
        named.filter(|_| element["x"].as_f64().unwrap() < 600.0).find(row).map(|name| told(name))
    };
    for template in ["summary", "dashboard"] {
        let document = made(&shown(template, [harbor, valley, meadow]), Some("trust"));
        for (case, after) in [("two exchanged", [valley, harbor, meadow]), ("the last one in front", [meadow, harbor, valley]), ("other values", [("Harbor", "before", 90), ("Valley", "after", 70), ("Meadow", "after", 10)])] {
            let output = changed(&document, &shown(template, after), None);
            let (was, now) = (drawing(&document), drawing(&output["document"]));
            let mut followed = 0;
            for (element, next) in reached(&document, &output, |_| true) {
                let Some(own) = whose(&was, element) else { continue };
                let Some(next) = next else { assert_eq!(own, "Harbor", "{template}, {case}: {element} has no successor"); continue };
                assert_eq!(whose(&now, now.iter().find(|other| other["id"] == *next).unwrap()), Some(own), "{template}, {case}: {element} is {next}");
                followed += 1;
            }
            assert!(followed >= 5, "{template}, {case}: {followed}");
        }
    }
}

/// A table from team to team has each name in its rows and in its columns, and a flow can have the same plans on both sides. Such a name stays in its line, and what stands in the
/// cells or beside it goes along.
#[test]
fn a_name_in_the_rows_and_in_the_columns_stays_in_its_line() {
    const TEAMS: [&str; 5] = ["Sales", "Service", "Plant", "Finance", "Legal"];
    let teams = |rows: &[usize], columns: &[usize]| {
        let rows = rows.iter().map(|from| json!({"label": TEAMS[*from], "values": columns.iter().map(|to| 10 + 5 * from + to).collect::<Vec<_>>()})).collect::<Vec<_>>();
        diagram("matrix/heatmap", json!({"kind": "heatmap", "columns": columns.iter().map(|to| TEAMS[*to]).collect::<Vec<_>>(), "rows": rows}))
    };
    let plans = |left: [&str; 3], right: [&str; 3]| {
        let nodes = [("a", left), ("b", right)].into_iter().flat_map(|(side, names)| names.map(|name| json!({"id": format!("{side}-{name}"), "label": name}))).collect::<Vec<_>>();
        let links = [("Basic", "Basic", 60), ("Basic", "Team", 20), ("Team", "Team", 40), ("Team", "Pro", 12), ("Pro", "Pro", 30), ("Pro", "Basic", 5)];
        diagram("flow/sankey", json!({"kind": "sankey", "unit": "k", "nodes": nodes, "links": links.map(|(from, to, value)| json!({"from": format!("a-{from}"), "to": format!("b-{to}"), "value": value}))}))
    };
    // In the table a name stands above all of the cells or beside them, and in the flow at the left or at the right.
    let table: fn([f64; 2]) -> bool = |[_, y]| y < 40.0;
    let flow: fn([f64; 2]) -> bool = |[x, _]| x < 568.0;
    let (four, sorted) = (&[0, 1, 2, 3][..], &["Pro", "Team", "Basic"]);
    let start = ["Basic", "Team", "Pro"];
    for (case, before, after, line, least) in [
        ("two teams change places", teams(four, four), teams(&[1, 0, 2, 3], &[1, 0, 2, 3]), table, 24), ("two teams change places in the rows", teams(four, four), teams(&[1, 0, 2, 3], four), table, 24),
        ("one more in front", teams(four, four), teams(&[4, 0, 1, 2, 3], &[4, 0, 1, 2, 3]), table, 24), ("the first one is gone", teams(four, four), teams(&[1, 2, 3], &[1, 2, 3]), table, 15),
        ("the plans are sorted the other way", plans(start, start), plans(*sorted, *sorted), flow, 6), ("those at the right alone", plans(start, start), plans(start, *sorted), flow, 6),
    ] {
        let document = made(&before, Some("trust"));
        let output = changed(&document, &after, None);
        let now = drawing(&output["document"]);
        let own = |element: &Value| (told(element), line(center(element)));
        let mut found = 0;
        for (element, next) in reached(&document, &output, |element| element["text"].as_str().is_some_and(|text| !text.trim().is_empty())) {
            let there = now.iter().any(|other| own(other) == own(element));
            let next = next.map(|next| own(now.iter().find(|other| id(other) == next).unwrap()));
            assert_eq!(next, there.then(|| own(element)), "{case}");
            found += usize::from(there);
        }
        assert!(found >= least, "{case}: {found}");
    }
}

/// A list can have the same line twice, such as the total of each city or a task for two groups. What stands beside it tells which one it is.
#[test]
fn one_of_two_lines_with_the_same_name_is_known_by_what_stands_beside_it() {
    let (berlin, rome) = ([("Berlin", [12, 14, 16]), ("Total", [21, 23, 25])], [("Rome", [31, 33, 35]), ("Total", [41, 43, 45])]);
    let cities = |list: [[(&str, [u32; 3]); 2]; 2]| table(["April", "May", "June"], &list.concat());
    let [first, hall, second] = [["Send the invitation", "Mia", "3 May", "open"], ["Book the hall", "Tom", "10 May", "open"], ["Send the invitation", "Ana", "17 May", "open"]];
    let dated = |[name, owner, _, status]: [&'static str; 4], date: &'static str| [name, owner, date, status];
    let [early, late] = [dated(first, "2027-05-03"), dated(second, "2027-05-17")];
    for (case, before, after, same) in [
        ("two cities with their totals", cities([berlin, rome]), cities([rome, berlin]), &["Berlin", "12", "14", "16", "21", "23", "25", "Rome", "31", "41", "43", "45"][..]),
        // The first total has the value of the second one by now, and stays the first one.
        ("two cities a month later", cities([berlin, rome]), cities([[berlin[0], ("Total", [41, 24, 26])], [rome[0], ("Total", [46, 47, 48])]]), &["Berlin", "12", "14", "16", "Rome", "31", "33", "35"]),
        ("a task for two groups", tasks(&[first, hall, second]), tasks(&[second, hall, first]), &["Mia", "3 May", "Tom", "10 May", "Ana", "17 May"]),
        // A design writes such a date in its own way, so nothing but the owner is left that tells the two apart.
        ("a task for two groups on two dates", tasks(&[early, hall, late]), tasks(&[late, hall, early]), &["Mia", "Tom", "Ana"]),
    ] {
        let document = made(&before, Some("trust"));
        let output = changed(&document, &after, None);
        expect(case, &document, &output, &same.iter().map(|text| [*text; 2]).collect::<Vec<_>>());
        if case == "two cities a month later" { expect(case, &document, &output, &[["21", "41"], ["41", "46"]]); }
    }
}

/// A box is that of its step, whether something is said about the step or not.
#[test]
fn the_box_of_a_step_stays_when_its_explanation_goes_or_comes() {
    let steps = |second: Value| {
        let detail = |text: &str| json!({"detail": text});
        [("Collect", detail("All requests come in through one form.")), ("Check", second), ("Decide", detail("The board meets every Friday.")), ("Tell", detail("The answer goes out by mail."))]
    };
    let (said, silent) = (steps(json!({"detail": "Two people read each request."})), steps(json!({})));
    let boxes = |element: &Value| element["type"] == "rect";
    for preset in ["flow/balanced", "vertical-flow/balanced"] {
        for (case, before, after) in [("goes", &said, &silent), ("comes", &silent, &said)] {
            let document = made(&items(preset, before), Some("trust"));
            let output = changed(&document, &items(preset, after), None);
            let now = drawing(&output["document"]);
            let at = |element: &Value| ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap());
            let mut stay = 0;
            for (element, next) in reached(&document, &output, boxes) {
                let Some(same) = now.iter().find(|other| boxes(other) && at(other) == at(element)) else { continue };
                assert_eq!(next, Some(id(same)), "{preset}, {case}: the box at {:?}", at(element));
                stay += 1;
            }
            assert!(stay >= 4, "{preset}, {case}: {stay}");
        }
    }
    // In this design the heading and the explanation of a card have a box each, and the one below the heading is empty where nothing is said.
    let cards = |second: Value| json!({"title": "Reasons", "layout": "columns", "items": [entry("Storage"), with(json!({"label": "Names"}), second), entry("Access")]});
    let document = made(&cards(json!({})), Some("dynamic"));
    let output = changed(&document, &cards(json!({"detail": "Names says why."})), None);
    assert_eq!(output["successors"]["slide-1"]["elements"]["s1-column-2"], "s1-column-2");
}

/// Marks have no words. Where one list gets another entry, or the value of a bar is zero and no bar is drawn, those that are left do not go to the next ones.
#[test]
fn a_mark_does_not_go_to_another_one_where_there_are_more_or_fewer() {
    let domains = |second: &[&str]| {
        let groups = [&["Plan", "Build", "Measure"][..], second, &["Plan", "Build", "Measure"]].iter().enumerate().map(|(at, names)| json!({"label": format!("Domain {}", at + 1), "items": names})).collect::<Vec<_>>();
        diagram("set/balanced", json!({"kind": "groups", "groups": groups}))
    };
    let document = made(&domains(&["Plan", "Build", "Measure"]), Some("trust"));
    let output = changed(&document, &domains(&["Explore", "Plan", "Build", "Measure"]), None);
    let now = drawing(&output["document"]);
    // The words behind a dot, and how far at the left it stands.
    let line = |all: &[&Value], dot: &Value| {
        let [x, y] = center(dot);
        let words = all.iter().filter(|other| !told(other).starts_with('(') && (center(other)[1] - y).abs() < 6.0 && center(other)[0] > x).min_by(|one, other| center(one)[0].total_cmp(&center(other)[0]));
        (told(words.unwrap()), x.round())
    };
    let dots = reached(&document, &output, |element| element["preset"] == "ellipse");
    assert_eq!(dots.len(), 9);
    for (dot, next) in dots {
        let own = line(&drawing(&document), dot);
        assert_eq!(next.map(|next| line(&now, now.iter().find(|other| id(other) == next).unwrap())), Some(own.clone()), "{own:?}");
    }

    let rows = |actual: u32| {
        let row = |name: &str, actual: u32| json!({"label": name, "actual": actual, "target": 40, "ranges": [30, 36, 45]});
        diagram("horizontal-bar-graph/bullet", json!({"kind": "bullet_graphs", "rows": [row("Revenue", 38), row("Margin", actual), row("Score", 42)]}))
    };
    let document = made(&rows(35), Some("trust"));
    let output = changed(&document, &rows(0), None);
    let now = drawing(&output["document"]);
    let mut followed = 0;
    for (element, next) in reached(&document, &output, |element| element["preset"] == "rect" && told(element).starts_with('(')) {
        let Some(next) = next else { continue };
        let next = now.iter().find(|other| id(other) == next).unwrap();
        assert_eq!([&next["y"], &next["height"]], [&element["y"], &element["height"]], "{} is {}", told(element), told(next));
        followed += 1;
    }
    assert!(followed >= 10, "{followed}");
}

/// Everything on the card of an entry stays together, also if another entry has the same name: its number, its box and what is said about it.
#[test]
fn a_card_goes_as_a_whole_where_another_one_has_its_name() {
    let card = |value: &str, delta: &str| json!({"label": "Revenue", "value": value, "delta": delta});
    let (year, quarter, margin) = (card("12.4", "+8.2% YoY"), card("48.2", "+3.1% QoQ"), json!({"label": "Margin", "value": "31%", "delta": "-0.4 pt"}));
    let churn = json!({"label": "Churn", "value": "2.9%", "delta": "+0.4 pt"});
    let cards = |list: &[&Value]| diagram("list-horizontal/kpi-cards", json!({"kind": "kpi_cards", "cards": list}));
    let step = |name: &str, detail: &str| (name.to_owned(), json!({"detail": detail}));
    let [draft, build, last] = [step("Review", "Two people read the first draft."), step("Build", "The team makes the pages."), step("Review", "The board reads the final version.")];
    let steps = |list: [&(String, Value); 3]| items("flow/balanced", &list.map(|(name, detail)| (name.as_str(), detail.clone())));
    for (case, before, after, places) in [
        ("two cards side by side", cards(&[&year, &quarter, &margin]), cards(&[&quarter, &year, &margin]), &[1, 0, 2][..]), ("the first one to the end", cards(&[&year, &margin, &quarter]), cards(&[&margin, &quarter, &year]), &[2, 0, 1]),
        ("the first step and the last one", steps([&draft, &build, &last]), steps([&last, &build, &draft]), &[2, 1, 0]),
        // As many cards have a name of their own as have the same one.
        ("two of four cards", cards(&[&year, &quarter, &margin, &churn]), cards(&[&quarter, &year, &margin, &churn]), &[1, 0, 2, 3]),
        ("the other two of them", cards(&[&year, &quarter, &margin, &churn]), cards(&[&year, &quarter, &churn, &margin]), &[0, 1, 3, 2]),
    ] {
        let document = made(&before, Some("trust"));
        let output = changed(&document, &after, None);
        let now = drawing(&output["document"]);
        let column = |element: &Value| (center(element)[0] / (1136.0 / places.len() as f64)) as usize;
        let own = |element: &Value| element["type"] != "polygon" && element["text"].as_str().is_none_or(|text| text.parse::<u32>().is_err());
        for (element, next) in reached(&document, &output, |_| true).into_iter().filter(|(element, _)| own(element)) {
            let next = now.iter().find(|other| Some(id(other)) == next).unwrap_or_else(|| panic!("{case}: {} at {:?} is gone", told(element), center(element)));
            assert_eq!(column(next), places[column(element)], "{case}: {} at {:?} is {} at {:?}", told(element), center(element), told(next), center(next));
        }
    }
}

/// Several groups can have the same points. A group that is gone takes its points along, and those of a new one are not the same.
#[test]
fn a_point_of_a_group_that_is_gone_is_none_of_a_new_group() {
    let quarters = |preset: &str, points: [&str; 3], names: &[&str]| diagram(preset, json!({"kind": "groups", "groups": names.iter().map(|name| json!({"label": name, "items": points})).collect::<Vec<_>>()}));
    // Each text with the heading in front of it.
    let listed = |document: &Value| {
        let mut heading = String::new();
        drawing(document).into_iter().filter(|element| element["text"].as_str().is_some_and(|text| !text.trim().is_empty())).map(|element| {
            if told(element).starts_with("Quarter") { heading = told(element); }
            (id(element).to_owned(), (heading.clone(), told(element)))
        }).collect::<Vec<_>>()
    };
    let (short, long) = (["Revenue", "Costs", "Staff"], ["Income from services", "Rent and electricity", "Wages and insurance"]);
    for (preset, points) in [("set/balanced", short), ("set/balanced", long), ("list-set/balanced", short)] {
        let document = made(&quarters(preset, points, &["Quarter 1", "Quarter 2", "Quarter 3"]), Some("trust"));
        for after in [&["Quarter 2", "Quarter 3", "Quarter 4"][..], &["Quarter 4", "Quarter 1", "Quarter 2"], &["Quarter 3", "Quarter 4", "Quarter 5"], &["Quarter 3", "Quarter 1"]] {
            let output = changed(&document, &quarters(preset, points, after), None);
            let now = listed(&output["document"]);
            for (element, own) in listed(&document) {
                let next = output["successors"]["slide-1"]["elements"][&element].as_str().map(|next| &now.iter().find(|(other, _)| other == next).unwrap().1);
                assert_eq!(next, Some(&own).filter(|(heading, _)| after.contains(&heading.as_str())), "{preset}, {after:?}: {own:?}");
            }
        }
    }
}

/// A team that has another name by now only in the rows is still in the columns. The cells of its row are the same ones.
#[test]
fn the_cells_of_a_row_stay_where_its_name_changes_and_a_column_has_the_old_one() {
    let teams = |rows: [&str; 3], columns: [&str; 3]| table(columns, &[(rows[0], [11, 12, 13]), (rows[1], [21, 22, 23]), (rows[2], [31, 32, 33])]);
    let (own, other) = (["Sales", "Service", "Plant"], ["Sales", "Support", "Plant"]);
    let cells = ["11", "12", "13", "21", "22", "23", "31", "32", "33"].map(|cell| [cell; 2]);
    for (case, before, after) in [("a row", teams(own, own), teams(other, own)), ("a column", teams(own, own), teams(own, other)), ("a row, and back", teams(other, own), teams(own, own))] {
        let document = made(&before, Some("trust"));
        expect(case, &document, &changed(&document, &after, None), &cells);
    }
}

/// A copy of a diagram, also one behind it, has the same entries. Each element of the report stays its own one, in other words as well, and none of the copy takes its place.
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
    let successors = output["successors"]["slide-1"]["elements"].as_object().unwrap();
    let within = format!("{}.", root.as_str().unwrap());
    let own: Vec<&str> = elements(&document).into_iter().map(id).filter(|name| name.starts_with(&within)).collect();
    assert!(own.len() > 6, "{own:?}");
    for name in own { assert_eq!(successors[name], *name); }
    assert!(!successors.keys().any(|name| name.starts_with("copy")), "{successors:?}");
}

/// A text that somebody has written on the slide is none that the report has made, whatever it is called and even if it says the same as one that is gone.
#[test]
fn a_text_that_is_named_like_the_title_of_a_list_is_nobodys_successor() {
    let sales = |title: &str| json!({"title": title, "layout": "statement", "body": ["They grow"]});
    let document = made(&sales("Sales"), Some("trust"));
    let statement = elements(&document).into_iter().find(|element| told(element) == "They grow").map(|element| id(element).to_owned()).unwrap();
    let fewer = edited(&document, json!({"op": "edit_elements", "operations": [{"op": "remove", "id": statement}]}));
    let own = drawn(&fewer, "note.title", json!({"type": "text", "text": "They grow", "font_size": 20, "color": "1F2937", "bold": false}));
    let output = changed(&own, &sales("Our sales"), None);
    assert!(goes("a text by hand", &own, &output).contains(&["They grow".to_owned(), String::new()]), "{}", output["successors"]);
}
