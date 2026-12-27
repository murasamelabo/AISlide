use aislide_core::execute_request;
use serde_json::{json, Value};

// The native presets that choose their own text size: what they accept, what they draw, and how they say what does not fit.
const FIGURES: [(&str, &str); 10] = [
    ("gantt-chart/schedule", "schedule"), ("flow/milestones", "milestones"), ("matrix/checks", "checks"), ("matrix/quadrant", "quadrant"), ("matrix/swot", "swot"),
    ("contrast/pros-cons", "pros_cons"), ("list/checklist", "checklist"), ("layer/stack", "stack"), ("tree/org-chart", "org_chart"), ("list/code", "code"),
];

/// The whole body of a pattern slide, and two thirds of its width.
const BODY: [f64; 4] = [48.0, 120.0, 1184.0, 540.0];
const NARROW: [f64; 4] = [48.0, 120.0, 768.0, 540.0];

fn catalog() -> Vec<Value> { execute_request(json!({"op":"part_catalog"})).unwrap()["presets"].as_array().unwrap().clone() }

fn entry<'a>(catalog: &'a [Value], id: &str) -> &'a Value { catalog.iter().find(|entry| entry["id"] == id).unwrap_or_else(|| panic!("missing {id}")) }

fn example(id: &str) -> Value { entry(&catalog(), id)["example"].clone() }

fn spec(preset: &str, title: &str, data: Value) -> Value { json!({"version":1,"preset":preset,"title":title,"data":data}) }

fn framed(spec: &Value, [x, y, width, height]: [f64; 4]) -> Value {
    let mut spec = spec.clone();
    spec["layout"] = json!({"x":x,"y":y,"width":width,"height":height,"show_title":false});
    spec
}

fn create(spec: &Value) -> Result<Value, String> { execute_request(json!({"op":"create_part","id":"figure","spec":spec})).map_err(|error| error.to_string()) }

fn drawn(spec: &Value) -> Value { create(spec).unwrap_or_else(|error| panic!("{}: {error}", spec["preset"])) }

fn refused(spec: &Value) -> String { match create(spec) { Ok(_) => panic!("{} was drawn: {}", spec["preset"], spec["data"]), Err(error) => error } }

fn children(element: &Value) -> &Vec<Value> { element["children"].as_array().unwrap() }

fn of<'a>(element: &'a Value, kind: &str) -> Vec<&'a Value> { children(element).iter().filter(|child| child["type"] == kind).collect() }

fn number(value: &Value, field: &str) -> f64 { value[field].as_f64().unwrap_or_else(|| panic!("{field} of {value}")) }

/// The child whose text is `text`.
fn said<'a>(element: &'a Value, text: &str) -> &'a Value { children(element).iter().find(|child| child["text"] == text).unwrap_or_else(|| panic!("no text {text:?} in {:?}", children(element).iter().map(|child| child["text"].clone()).filter(|text| !text.is_null() && text != "").collect::<Vec<_>>())) }

fn middle(value: &Value) -> [f64; 2] { [number(value, "x") + number(value, "width") / 2.0, number(value, "y") + number(value, "height") / 2.0] }

fn deck(element: &Value) -> Value { json!({"version":1,"title":"Figures","width":1280,"height":720,"slides":[{"id":"slide","title":"Figure","background":"FFFFFF","notes":"","elements":[element]}]}) }

/// A document with `spec` as a managed part on its first slide.
fn managed(spec: &Value) -> Value {
    let document = execute_request(json!({"op":"create_presentation","id":"figures","title":"Figures"})).unwrap();
    execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"figure","spec":spec})).unwrap_or_else(|error| panic!("{}: {error}", spec["preset"]))["document"].clone()
}

/// What preflight warns about, without information and without the fonts that this machine lacks.
fn findings(document: &Value) -> Vec<Value> {
    let report = execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
    report["findings"].as_array().unwrap().iter().filter(|finding| finding["severity"] != "info" && finding["code"] != "FONT_FALLBACK").cloned().collect()
}

fn sizes(element: &Value, output: &mut Vec<f64>) {
    match element {
        Value::Object(fields) => for (key, value) in fields { if key == "font_size" { output.extend(value.as_f64()); } else { sizes(value, output); } },
        Value::Array(values) => for value in values { sizes(value, output); },
        _ => {}
    }
}

/// What preflight says of every part with bullets, `flow/roadmap` as well: its preview draws them and their indent approximately.
const BULLETS: [&str; 2] = ["BULLET_LAYOUT_APPROXIMATION", "INDENT_APPROXIMATION"];

/// The measured texts of a part.
fn measured(element: &Value) -> Vec<Value> { execute_request(json!({"op":"measure_layout","deck":deck(element)})).unwrap()["measurements"].as_array().unwrap().clone() }

/// How many lines the text `text` takes.
fn lines_of(element: &Value, text: &str) -> u64 {
    let id = &said(element, text)["id"];
    measured(element).iter().find(|measurement| measurement["element_id"] == *id).unwrap()["lines"].as_u64().unwrap()
}

fn size_of(element: &Value, text: &str) -> f64 { number(said(element, text), "font_size") }

/// The lines that run from top to bottom: where they are, and from where to where they go.
fn uprights(element: &Value) -> Vec<(f64, [f64; 2])> {
    children(element).iter().filter(|child| child["type"] != "text" && number(child, "width") <= 2.5 && number(child, "height") >= 8.0)
        .map(|child| (middle(child)[0], [number(child, "y"), number(child, "y") + number(child, "height")])).collect()
}

/// The texts that an upright runs through, with the place of the line.
fn crossed(element: &Value) -> Vec<String> {
    let lines = uprights(element);
    of(element, "text").iter().filter(|text| text["text"] != "").flat_map(|text| {
        let [x, y, width, height] = ["x", "y", "width", "height"].map(|field| number(text, field));
        lines.iter().filter(|(line, [from, to])| *line > x + 1.0 && *line < x + width - 1.0 && to.min(y + height) - from.max(y) > 1.0)
            .map(|(line, _)| format!("{} at {line:.0}", text["text"])).collect::<Vec<_>>()
    }).collect()
}

fn schedule(tasks: Value) -> Value { spec("gantt-chart/schedule", "Plan", json!({"kind":"schedule","tasks":tasks})) }

#[test]
fn figure_presets_are_in_the_catalog_with_keywords_in_both_languages_and_take_their_own_kind_only() {
    let catalog = catalog();
    for (id, kind) in FIGURES {
        let entry = entry(&catalog, id);
        assert_eq!((entry["recommended"].as_bool(), entry["specialized"].as_bool().unwrap_or(false)), (Some(true), false), "{id}");
        for field in ["use_when", "avoid_when"] { assert!(entry[field].as_str().unwrap().len() > 60, "{id} {field}"); }
        // What not to use the preset for names the preset to use instead.
        assert!(catalog.iter().any(|other| other["id"] != id && entry["avoid_when"].as_str().unwrap().contains(other["id"].as_str().unwrap())), "{id}: {}", entry["avoid_when"]);
        let keywords: Vec<&str> = entry["keywords"].as_array().unwrap().iter().map(|word| word.as_str().unwrap()).collect();
        assert!(keywords.iter().any(|word| word.is_ascii()) && keywords.iter().any(|word| !word.is_ascii()), "{id}: {keywords:?}");
        assert_eq!((entry["example"]["preset"].as_str(), entry["example"]["data"]["kind"].as_str(), entry["example"]["subtitle"].as_str()), (Some(id), Some(kind), Some("Synthetic example")), "{id}");
        assert_eq!(drawn(&entry["example"]), drawn(&entry["example"]), "{id} is drawn the same twice");
        let mut other = entry["example"].clone();
        other["preset"] = json!("flow/cards");
        assert!(create(&other).is_err(), "{id}: another preset takes {kind}");
        let mut other = example("flow/cards");
        other["preset"] = json!(id);
        assert!(create(&other).is_err(), "{id} takes step_cards");
        let mut unknown = entry["example"].clone();
        unknown["data"]["emoji"] = json!(true);
        assert!(create(&unknown).is_err(), "{id} takes an unknown field");
    }
}

#[test]
fn figures_fit_the_usual_frames_and_stay_managed_parts() {
    let narrower = [64.0, 144.0, 1000.0, 500.0];
    for (id, _) in FIGURES {
        for (place, frame) in [("default", None), ("body", Some(BODY)), ("narrow", Some(NARROW))] {
            let mut spec = example(id);
            if let Some(frame) = frame { spec = framed(&spec, frame); }
            let document = managed(&spec);
            let found: Vec<_> = findings(&document).into_iter().filter(|finding| !BULLETS.contains(&finding["code"].as_str().unwrap())).collect();
            assert!(found.is_empty(), "{id} {place}: {found:?}");
            let element = &document["deck"]["slides"][0]["elements"][0];
            assert!(measured(element).iter().all(|text| text["overflow"] == false), "{id} {place}");
            let mut fonts = Vec::new();
            sizes(element, &mut fonts);
            assert!(fonts.iter().all(|size| *size >= 14.0), "{id} {place}: {fonts:?}");
            // The figure uses the height of its frame and stays inside it.
            let drawn = children(element).iter().filter(|child| child["type"] != "text" || child["text"] != "");
            let bottom = drawn.map(|child| number(child, "y") + number(child, "height")).fold(0.0, f64::max);
            assert!(bottom > number(element, "view_height") * 0.6 && bottom <= number(element, "view_height") + 0.5, "{id} {place}: ends at {bottom} of {}", element["view_height"]);

            let exported = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
            let opened = execute_request(json!({"op":"open_presentation","id":"figures","base64":exported["base64"]})).unwrap()["document"].clone();
            assert_eq!((opened["parts"][0]["spec"]["preset"].as_str(), opened["parts"][0]["stale"].as_bool()), (Some(id), Some(false)), "{id} {place}");
            let mut changed = framed(&spec, narrower);
            changed["title"] = json!("Another title");
            let updated = execute_request(json!({"op":"update_part","document":opened,"expected_revision":opened["revision"],"slide_id":"slide-1","id":"figure","spec":changed})).unwrap_or_else(|error| panic!("{id} {place}: {error}"));
            // An update after reopening writes the padding of every shape, also where it is zero; all the rest is what a new part has.
            let plain = |document: &Value| children(&document["deck"]["slides"][0]["elements"][0]).iter().map(|child| { let mut child = child.clone(); if let Some(format) = child["format"].as_object_mut() { format.remove("padding"); } child }).collect::<Vec<_>>();
            assert_eq!(plain(&updated["document"]), plain(&managed(&changed)), "{id} {place} is drawn again as a new part would be");
        }
    }
}

/// No line may run through a label: not the line of today, not the grid of a new year, and not the dashes below another milestone.
#[test]
fn no_line_of_a_schedule_runs_through_a_label() {
    let tasks = json!([{"label":"Design","start":"2027-10-04","end":"2027-11-19","status":"done"}, {"label":"Build","start":"2027-11-22","end":"2028-01-28","status":"active","progress":0.4}, {"label":"Hand over","start":"2028-01-31","end":"2028-03-31"}]);
    let milestone = |label: &str, date: &str, task: &str| json!({"label":label,"date":date,"task":task});
    let mut checked = 0;
    for frame in [None, Some(BODY), Some(NARROW)] {
        for scale in [Value::Null, json!("month"), json!("quarter")] {
            for today in ["", "2027-12-10", "2028-01-03"] {
                for milestones in [
                    // A few days before today and a few days after it, on the day itself, around the new year, at both ends, and on a bar.
                    vec![milestone("Tool approved", "2027-12-07", "")], vec![milestone("Tool approved", "2027-12-13", "")], vec![milestone("Tool approved", "2027-12-10", "")],
                    vec![milestone("Release", "2027-12-29", ""), milestone("Review", "2028-01-05", "")], vec![milestone("Kick-off", "2027-10-04", ""), milestone("Operations take over", "2028-03-31", "")],
                    vec![milestone("Pilot", "2027-12-07", "Build")], vec![milestone("Accepted", "2028-01-28", "Build"), milestone("Tool approved", "2027-12-08", "")],
                ] {
                    let mut spec = schedule(tasks.clone());
                    spec["data"]["scale"] = scale.clone();
                    spec["data"]["today"] = json!(today);
                    spec["data"]["milestones"] = json!(milestones);
                    if let Some(frame) = frame { spec = framed(&spec, frame); }
                    let place = format!("{frame:?} {scale} today {today:?} {milestones:?}");
                    let element = create(&spec).unwrap_or_else(|error| panic!("{place}: {error}"));
                    let crossed = crossed(&element);
                    assert!(crossed.is_empty(), "{place}: a line runs through {crossed:?}");
                    // Each label stands beside its diamond, or beside the bar that its diamond closes.
                    let diamonds: Vec<&Value> = children(&element).iter().filter(|child| child["preset"] == "diamond").collect();
                    assert_eq!(diamonds.len(), milestones.len(), "{place}");
                    for milestone in &milestones {
                        let label = of(&element, "text").into_iter().find(|text| text["text"].as_str().unwrap().starts_with(&format!("{} ", milestone["label"].as_str().unwrap()))).unwrap_or_else(|| panic!("{place}: no label"));
                        let gap = diamonds.iter().map(|diamond| {
                            let [from, to] = [number(diamond, "x"), number(diamond, "x") + number(diamond, "width")];
                            let far = (number(label, "x") - to).max(from - number(label, "x") - number(label, "width"));
                            if (middle(label)[1] - middle(diamond)[1]).abs() < 2.0 { far } else { f64::INFINITY }
                        }).fold(f64::INFINITY, f64::min);
                        if milestone["task"] == "" { assert!((0.0..8.0).contains(&gap), "{place}: {gap} px between {} and its diamond", label["text"]); }
                    }
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 189);
}

#[test]
fn figures_take_the_largest_text_at_which_everything_has_room() {
    let points = |text: &str, count: usize| vec![text.to_owned(); count];
    // Two short points in each field of a whole slide are not written as small as four long ones.
    let swot = |text: &str, count: usize| framed(&spec("matrix/swot", "Position", json!({"kind":"swot","panels":(0..4).map(|_| json!({"points":points(text, count)})).collect::<Vec<_>>()})), BODY);
    let pros = |text: &str, count: usize| framed(&spec("contrast/pros-cons", "Choice", json!({"kind":"pros_cons","pros":points(text, count),"cons":points(text, count)})), BODY);
    for (name, few, many) in [
        ("swot", swot("Short decision paths", 2), swot("A longer point that explains itself in more words than a line of the field has", 4)),
        ("pros_cons", pros("Reports without manual work", 2), pros("A longer point that explains itself in more words than one line of its column holds, twice", 6)),
    ] {
        let largest = |spec: &Value| { let mut fonts = Vec::new(); for child in of(&drawn(spec), "text") { sizes(&child["format"]["paragraphs"], &mut fonts); } fonts.into_iter().fold(0.0, f64::max) };
        let (few, many) = (largest(&few), largest(&many));
        assert!(few >= 24.0 && many < few, "{name}: {few} px for a few short points, {many} px for many long ones");
    }
    // All four fields share one size.
    let mut uneven = swot("Short decision paths", 2);
    uneven["data"]["panels"][3]["points"] = json!(["A longer point that explains itself in more words than a line of the field has"]);
    let element = drawn(&uneven);
    let mut fonts: Vec<f64> = of(&element, "text").iter().filter(|text| text["text"].as_str().unwrap().contains("Short decision paths") || text["text"].as_str().unwrap().contains("A longer point")).flat_map(|text| { let mut fonts = Vec::new(); sizes(&text["format"]["paragraphs"], &mut fonts); fonts }).collect();
    fonts.sort_by(f64::total_cmp); fonts.dedup();
    assert!(!fonts.is_empty() && fonts.len() <= 2, "headings and points, one size each: {fonts:?}");
}

/// A guided deck of one page that shows `spec`, with a declaration for each number and each day in its data.
fn guided(spec: &Value, language: &str, context: Option<&str>) -> Value {
    fn declare(value: &Value, path: &str, output: &mut Vec<Value>) {
        match value {
            Value::Number(_) => output.push(json!({"path":path,"value":value,"evidence_id":"source"})),
            Value::String(text) if text.len() == 10 && text.bytes().enumerate().all(|(at, byte)| if at == 4 || at == 7 { byte == b'-' } else { byte.is_ascii_digit() }) => output.push(json!({"path":path,"value":value,"evidence_id":"source"})),
            Value::Array(values) => for (index, value) in values.iter().enumerate() { declare(value, &format!("{path}/{index}"), output); },
            Value::Object(fields) => for (key, value) in fields { declare(value, &format!("{path}/{key}"), output); },
            _ => {}
        }
    }
    let mut numbers = Vec::new();
    declare(&spec["data"], "/data", &mut numbers);
    json!({"version":1,"profile_id":"status-report","title":"Synthetic briefing","audience":"Decision owners","purpose":"Decide the next step","governing_message":"The evidence comes first.","language":language,
        "evidence":[{"id":"source","kind":"source","reference":"Synthetic test fixture","statement":"The values are given."}],
        "authoring":{"context":context,"ledger_notes":"none"},
        "slides":[{"id":"page","section":"Figure","headline":"Read the figure before deciding.","sentence_form":"explanation","pattern_id":"native-part","question":"What does it show?","parent_message":"governing","transition":"then","parallel_basis":"figure",
            "part":spec,"support":[{"clause":"Read the figure before deciding.","body_paths":["/data"],"evidence_ids":["source"]}],"numbers":numbers}]})
}

fn guided_part(document: &Value) -> &Value { document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "guided-part-1").unwrap() }

/// The text of a figure is sized for the size that guided creation raises it to, so each example passes in every context.
#[test]
fn guided_creation_finishes_every_figure_in_each_context() {
    for (id, _) in FIGURES {
        // Without a context the part is scaled to its place as it is drawn, which takes the smallest text of 14 px a little below that.
        for (context, floor) in [(None, 13.5), (Some("reading"), 16.0), (Some("projection"), 24.0)] {
            let created = execute_request(json!({"op":"create_guided_presentation","id":"figures","input":guided(&example(id), "en", context)})).unwrap_or_else(|error| panic!("{id} {context:?}: {error}"));
            let document = &created["document"];
            let found: Vec<_> = findings(document).into_iter().filter(|finding| !BULLETS.contains(&finding["code"].as_str().unwrap())).collect();
            assert!(found.is_empty(), "{id} {context:?}: {found:?}");
            let part = guided_part(document);
            let mut fonts = Vec::new();
            for text in children(part).iter().filter(|child| child["text"].as_str().is_some_and(|text| !text.is_empty())) { sizes(text, &mut fonts); }
            let scale = (number(part, "width") / number(part, "view_width")).min(number(part, "height") / number(part, "view_height"));
            assert!(fonts.iter().all(|size| size * scale >= floor - 0.01), "{id} {context:?}: {fonts:?} at {scale}");
            let measured = execute_request(json!({"op":"measure_layout","deck":document["deck"]})).unwrap();
            assert!(measured["measurements"].as_array().unwrap().iter().all(|text| text["overflow"] == false), "{id} {context:?}");
        }
    }
}

/// A figure with too many entries is refused before anything is drawn: at the first entry without room, with how many fit at which size.
/// That number holds: with so many the figure is drawn, with one more it is not. What is too long is named by its path.
#[test]
fn an_overfull_figure_names_how_many_entries_fit() {
    let times = |count: usize, make: &dyn Fn(usize) -> Value| Value::Array((0..count).map(make).collect());
    let detail = "The owner confirms the scope and the date before the next step.";
    let refusal = |id: &str, data: &Value| -> Option<Value> {
        let checked = execute_request(json!({"op":"validate_guided_presentation","input":guided(&spec(id, "Figure", data.clone()), "en", Some("projection"))})).unwrap();
        let found = checked["diagnostics"].as_array().into_iter().flatten().find(|diagnostic| diagnostic["code"] == "PART_TEXT_OVERFLOW").cloned();
        assert_eq!(found.is_none(), checked["ready"] == true, "{id}: {checked}");
        if let Some(found) = &found { assert!(found["measured_px"].as_u64().unwrap() > found["available_px"].as_u64().unwrap(), "{found}"); }
        found
    };
    for (id, list, count, data) in [
        ("gantt-chart/schedule", "tasks", 10, json!({"kind":"schedule","tasks":times(10, &|index| json!({"label":format!("Task {}", index + 1),"start":"2027-04-05","end":"2027-04-30","group":(["Prepare","Build","Test","Run"][index / 3])})),"milestones":[{"label":"Go-live","date":"2027-04-30"}]})),
        ("matrix/checks", "rows", 8, json!({"kind":"checks","columns":[{"label":"Build"},{"label":"Buy"}],"rows":times(8, &|index| json!({"label":format!("Requirement {}", index + 1),"cells":["yes","no"]}))})),
        ("matrix/quadrant", "items", 8, json!({"kind":"quadrant","x_axis":{"label":"Effort"},"y_axis":{"label":"Benefit"},"items":times(8, &|index| json!({"label":format!("Measure {}", index + 1),"x":0.1 + 0.1 * index as f64,"y":0.5,"detail":detail}))})),
        ("contrast/pros-cons", "pros", 6, json!({"kind":"pros_cons","pros":times(6, &|_| json!(detail)),"cons":["One"]})),
        ("list/checklist", "items", 8, json!({"kind":"checklist","items":times(8, &|index| json!({"label":format!("Point {}", index + 1),"detail":detail}))})),
        ("layer/stack", "layers", 6, json!({"kind":"stack","layers":times(6, &|index| json!({"label":format!("Layer {}", index + 1),"detail":"What it is for","items":[{"label":"Part"}]}))})),
    ] {
        let found = refusal(id, &data).unwrap_or_else(|| panic!("{id} holds {count}"));
        let fits: usize = found["path"].as_str().unwrap().strip_prefix(&format!("/data/{list}/")).unwrap_or_else(|| panic!("{found}")).parse().unwrap();
        assert!((2..count).contains(&fits) && found["message"].as_str().unwrap().contains(&format!("at 24px this frame holds {fits} of the {count} ")), "{found}");
        for (kept, drawn) in [(fits, true), (fits + 1, false)] {
            let mut fewer = data.clone();
            fewer[list].as_array_mut().unwrap().truncate(kept);
            assert_eq!(refusal(id, &fewer).is_none(), drawn, "{id} with {kept} {list}");
        }
    }
    for (id, path, data) in [
        ("flow/milestones", "/data/events/3/label", json!({"kind":"milestones","events":times(8, &|index| json!({"date":"Q1","label":if index == 3 { "Verantwortungsübergabe" } else { "Step" }}))})),
        ("matrix/swot", "/data/panels/2/points", json!({"kind":"swot","panels":times(4, &|panel| json!({"points":times(if panel == 2 { 4 } else { 1 }, &|_| json!(detail))}))})),
        ("tree/org-chart", "/data/nodes/3", json!({"kind":"org_chart","nodes":times(4, &|index| json!({"id":index.to_string(),"parent":if index == 0 { Value::Null } else { json!((index - 1).to_string()) },"name":"Service desk","role":"First contact"}))})),
        ("list/code", "/data/code", json!({"kind":"code","code":vec!["line"; 18].join("\n")})),
        ("matrix/checks", "/data/columns/1/label", json!({"kind":"checks","columns":times(5, &|column| json!({"label":if column == 1 { "Telekommunikationsdienst" } else { "Build" }})),"rows":times(2, &|_| json!({"label":"Audit log","cells":["yes","no","yes","no","yes"]}))})),
    ] {
        let found = refusal(id, &data).unwrap_or_else(|| panic!("{id} was drawn"));
        assert_eq!(found["path"], path, "{found}");
        assert!(found["message"].as_str().unwrap().contains("at 24px"), "{found}");
    }
    // The texts of a figure are too tall together where each of them has its lines: the tallest is named, with fewer lines than it needs.
    let low = |id: &str, data: Value, height: f64| refused(&framed(&spec(id, "Figure", data), [48.0, 120.0, 900.0, height]));
    let events = times(5, &|index| json!({"date":format!("Q{}", index + 1),"label":"Decision of the board","detail":detail}));
    let panels = times(4, &|_| json!({"points":vec!["Short decision paths"; 4]}));
    for height in [280.0, 300.0, 316.0, 320.0] {
        let message = low("matrix/swot", json!({"kind":"swot","panels":panels}), height);
        assert!(message.contains("panel text \"Short decision paths Short") && !message.contains("holds 4 lines"), "{height}: {message}");
    }
    for height in [176.0, 200.0, 220.0] {
        let message = low("flow/milestones", json!({"kind":"milestones","events":events}), height);
        assert!(message.contains("event text \"Q") && message.contains("that is the room for its date, label and detail together"), "{height}: {message}");
    }
}

/// Guided creation checks a part as it is drawn and again when its text is finished. Which of the two takes more room depends on the text
/// and on how the part's own frame is fitted to the slide. Code has the exact place of its lines both times.
#[test]
fn code_fits_as_it_is_drawn_and_as_guided_creation_finishes_it() {
    for layout in [Value::Null, json!({"x":64,"y":144,"width":1152,"height":360}), json!({"x":64,"y":144,"width":900,"height":560,"show_title":false})] {
        for (columns, context) in [(40, "reading"), (50, "reading"), (60, "reading"), (50, "projection")] {
            let line = "x".repeat(columns);
            let mut part = spec("list/code", "Code", json!({"kind":"code","code":vec![line.as_str(); 4].join("\n"),"line_numbers":true,"callouts":[{"line":2,"text":"What changes"}]}));
            if !layout.is_null() { part["layout"] = layout.clone(); }
            let created = execute_request(json!({"op":"create_guided_presentation","id":"figures","input":guided(&part, "en", Some(context))})).unwrap_or_else(|error| panic!("{columns} {context} {layout}: {error}"));
            let measured = execute_request(json!({"op":"measure_layout","deck":created["document"]["deck"]})).unwrap();
            assert!(measured["measurements"].as_array().unwrap().iter().all(|text| text["overflow"] == false), "{columns} {context} {layout}");
        }
    }
}

/// A frame that is too small is refused in words, also where two parts of a figure have no room beside each other.
#[test]
fn a_small_frame_is_used_in_another_way_or_refused_in_words() {
    let catalog = catalog();
    for (id, _) in FIGURES {
        for [width, height] in [[320.0, 120.0], [320.0, 400.0], [440.0, 300.0], [455.0, 700.0], [1200.0, 120.0]] {
            if let Err(error) = create(&framed(&entry(&catalog, id)["example"], [0.0, 0.0, width, height])) { assert!(error.contains("fit") || error.contains("needs at least"), "{id} {width}x{height}: {error}"); }
        }
    }
    // Remarks stand beside the code where both have a column, otherwise below it.
    for (width, below) in [(400.0, true), (900.0, false)] {
        let element = drawn(&framed(&spec("list/code", "Code", json!({"kind":"code","code":"npm ci\nnpm test","callouts":[{"line":1,"text":"What changes"}]})), [0.0, 0.0, width, 400.0]));
        let (code, remark) = (said(&element, "npm ci\nnpm test"), said(&element, "What changes"));
        assert_eq!([number(remark, "y") > number(code, "y") + number(code, "height") - 1.0, number(remark, "x") > number(code, "x") + number(code, "width") - 1.0], [below, !below], "{width}");
    }
    // Events at equal distances have no better spacing left, so the message says how many of them have room.
    let events: Vec<Value> = (1..=8).map(|month| json!({"date":format!("2027-0{month}-01"),"label":format!("Step {month}")})).collect();
    let steps = |count: usize| framed(&spec("flow/milestones", "Steps", json!({"kind":"milestones","events":&events[..count]})), [0.0, 0.0, 390.0, 400.0]);
    let error = refused(&steps(8));
    assert!(error.contains("beside its marker and its text needs at least 104px; use at most 5 events, enlarge the part frame or split the slide"), "{error}");
    drawn(&steps(5));
    // With a long word for today its flag is wider than the smallest frame.
    let plan = json!({"kind":"schedule","tasks":[{"label":"A","start":"2027-12-06","end":"2027-12-31"}],"today":"2027-12-20","words":{"today":"本日時点の実績と見込みの境目です"}});
    let error = refused(&framed(&spec("gantt-chart/schedule", "Plan", plan), [0.0, 0.0, 320.0, 400.0]));
    assert!(error.contains("the words of today's line do not fit the part frame"), "{error}");
}

/// The alternative text of a figure says what the figure says: who reports to whom, which option meets what, what is late. The words around
/// the author's texts are in the language of the deck, and the words of the marks are those that the slide shows.
#[test]
fn the_alternative_text_says_what_the_figure_says_in_the_language_of_the_deck() {
    let described = |id: &str, language: &str, title: &str, data: &Value| {
        let created = execute_request(json!({"op":"create_guided_presentation","id":"figures","input":guided(&spec(id, title, data.clone()), language, None)})).unwrap_or_else(|error| panic!("{id} {language}: {error}"));
        let metadata = created["document"]["deck"]["slides"][0]["review"]["accessibility"]["guided-part-1"].clone();
        assert_eq!((metadata["title"].as_str(), metadata["generated"].as_bool()), (Some(title), Some(true)), "{id} {language}");
        metadata["description"].as_str().unwrap().to_owned()
    };
    for (id, title, data, expected) in [
        ("gantt-chart/schedule", "Plan", json!({"kind":"schedule","today":"2027-05-10","tasks":[{"label":"Design","start":"2027-04-01","end":"2027-04-30","status":"done"},{"label":"Build","group":"Pilot","start":"2027-05-03","end":"2027-06-25","status":"late","progress":0.25,"owner":"IT"}],"milestones":[{"label":"Go-live","date":"2027-07-01"}]}),
            "Plan. Period: 2027-04-01 to 2027-07-01. Tasks: Design (2027-04-01 to 2027-04-30, Done); Pilot / Build (2027-05-03 to 2027-06-25, Late, 25% complete, owner IT). Milestones: Go-live 2027-07-01. Line for today: 2027-05-10"),
        ("flow/milestones", "Dates", json!({"kind":"milestones","spacing":"proportional","events":[{"date":"2027-04-01","label":"Kick-off","detail":"The team is complete."},{"date":"2027-09-01","label":"Go-live","emphasis":true}]}),
            "Dates. Events in order: 2027-04-01: Kick-off (The team is complete); 2027-09-01: Go-live. Emphasized: Go-live. Distances are proportional to the time between events"),
        ("matrix/checks", "Options", json!({"kind":"checks","columns":[{"label":"Build"},{"label":"Buy","highlight":true}],"rows":[{"label":"Audit log","cells":["partial","yes"]},{"label":"Price","cells":["na","$9"]}],"note":"Prices per user."}),
            "Options. Rows and columns: Audit log: Build = Partly; Buy = Yes. Price: Build = Not applicable; Buy = $9. Highlighted column: Buy. Prices per user"),
        ("matrix/quadrant", "Priorities", json!({"kind":"quadrant","x_axis":{"label":"Effort","low":"Low","high":"High"},"y_axis":{"label":"Benefit"},"quadrants":["First","Plan","Later","Never"],"items":[{"label":"Templates","x":0.2,"y":0.8,"detail":"Ready to use."},{"label":"App","x":0.5,"y":0.3}]}),
            "Priorities. Axes: horizontal Effort (Low to High); vertical Benefit. Items, each axis from 0 to 1: 1. Templates (Effort 0.2, Benefit 0.8, First, Ready to use); 2. App (Effort 0.5, Benefit 0.3)"),
        ("matrix/swot", "Position", json!({"kind":"swot","panels":[{"points":["Known products."]},{"points":["Few people"]},{"points":["New regions"]},{"points":["Lower prices","Fewer suppliers"]}]}),
            "Position. Strengths (Internal, Helpful): Known products. Weaknesses (Internal, Harmful): Few people. Opportunities (External, Helpful): New regions. Threats (External, Harmful): Lower prices; Fewer suppliers"),
        ("contrast/pros-cons", "Choice", json!({"kind":"pros_cons","pros":["One place"],"cons":["Training","Data must move."],"verdict":"Start small."}),
            "Choice. Pros: One place. Cons: Training; Data must move. Verdict: Start small"),
        ("list/checklist", "Readiness", json!({"kind":"checklist","items":[{"label":"Access","status":"done"},{"label":"Data","status":"blocked","detail":"The export fails.","owner":"IT","due":"Week 3"},{"label":"Training"}]}),
            "Readiness. Done: Access. Open: Training. Blocked: Data (IT, Week 3, The export fails)"),
        ("layer/stack", "System", json!({"kind":"stack","layers":[{"label":"Channels","items":[{"label":"Web"},{"label":"Phone","emphasis":true}]},{"label":"Data","detail":"One store."}],"side":{"label":"Security","items":[{"label":"Sign-in"}]}}),
            "System. Layers from the top: Channels: Web, Phone (highlighted). Data: One store. Across all layers: Security: Sign-in"),
        ("tree/org-chart", "Team", json!({"kind":"org_chart","nodes":[{"id":"a","name":"Lead","role":"Decides"},{"id":"b","parent":"a","name":"Office","assistant":true},{"id":"c","parent":"a","name":"Design"},{"id":"d","parent":"c","name":"Research","emphasis":true}]}),
            "Team. At the top: Lead (Decides). Assistants: Office. Reporting to Lead: Design. Reporting to Design: Research, highlighted"),
        ("list/code", "Command", json!({"kind":"code","style":"terminal","language":"Shell","code":"$ check\nok\nok","caption":"Before the start.","highlight":[{"from":2,"to":3}],"callouts":[{"line":1,"text":"Run it once."}]}),
            "Command. Before the start. Terminal text (Shell), 3 lines. Highlighted lines: 2-3. Remarks: line 1: Run it once"),
    ] { assert_eq!(described(id, "en", title, &data), expected, "{id}"); }
    for (id, title, data, expected) in [
        ("gantt-chart/schedule", "計画", json!({"kind":"schedule","today":"2027-05-10","tasks":[{"label":"設計","start":"2027-04-01","end":"2027-04-30","status":"done"},{"label":"構築","group":"試行","start":"2027-05-03","end":"2027-06-25","status":"late","progress":0.25,"owner":"情シス"}],"milestones":[{"label":"運用開始","date":"2027-07-01"}]}),
            "計画。期間：2027-04-01から2027-07-01。作業：設計（2027-04-01から2027-04-30、完了）、試行 / 構築（2027-05-03から2027-06-25、遅延、進捗25%、担当情シス）。マイルストーン：運用開始 2027-07-01。今日の線：2027-05-10。"),
        ("flow/milestones", "節目", json!({"kind":"milestones","events":[{"date":"2027-04-01","label":"開始","detail":"体制がそろう。"},{"date":"秋","label":"全社展開","emphasis":true}]}),
            "節目。時系列：2027-04-01 開始（体制がそろう）、秋 全社展開。強調：全社展開。間隔は等間隔で、期間の長さを示さない。"),
        ("matrix/checks", "選択肢", json!({"kind":"checks","columns":[{"label":"自社開発"},{"label":"購入","highlight":true}],"rows":[{"label":"監査ログ","cells":["partial","yes"]},{"label":"月額","cells":["na","900円"]}]}),
            "選択肢。行と列：監査ログ：自社開発 = 一部対応、購入 = 対応。月額：自社開発 = 対象外、購入 = 900円。強調した列：購入。"),
        ("matrix/quadrant", "優先順位", json!({"kind":"quadrant","x_axis":{"label":"手間","low":"小","high":"大"},"y_axis":{"label":"効果","low":"小","high":"大"},"items":[{"label":"定型文","x":0.2,"y":0.8,"detail":"すぐに使える。"}]}),
            "優先順位。軸：横は手間（小から大）、縦は効果（小から大）。項目（軸上の位置は0から1）：1. 定型文（手間 0.2、効果 0.8、すぐに使える）。"),
        ("matrix/swot", "現状", json!({"kind":"swot","panels":[{"points":["製品に詳しい。"]},{"points":["担当が少ない"]},{"points":["新しい地域"]},{"points":["低価格の競合"]}]}),
            "現状。強み（内部環境、プラス要因）：製品に詳しい。弱み（内部環境、マイナス要因）：担当が少ない。機会（外部環境、プラス要因）：新しい地域。脅威（外部環境、マイナス要因）：低価格の競合。"),
        ("contrast/pros-cons", "判断", json!({"kind":"pros_cons","pros":["窓口が一つになる。"],"cons":["研修が必要"],"verdict":"2チームから始める。"}),
            "判断。メリット：窓口が一つになる。デメリット：研修が必要。結論：2チームから始める。"),
        ("list/checklist", "準備", json!({"kind":"checklist","items":[{"label":"権限","status":"done"},{"label":"データ","status":"blocked","detail":"出力に失敗する。","owner":"情シス","due":"第3週"}]}),
            "準備。完了：権限。停止中：データ（情シス、第3週、出力に失敗する）。"),
        ("layer/stack", "構成", json!({"kind":"stack","layers":[{"label":"入口","items":[{"label":"Web"},{"label":"電話","emphasis":true}]},{"label":"データ","detail":"一つの保管先。"}],"side":{"label":"認証","items":[{"label":"サインイン"}]}}),
            "構成。上から順の層：入口：Web、電話（強調）。データ：一つの保管先。すべての層にまたがるもの：認証：サインイン。"),
        ("tree/org-chart", "体制", json!({"kind":"org_chart","nodes":[{"id":"a","name":"責任者","role":"最終判断"},{"id":"b","parent":"a","name":"事務局","assistant":true},{"id":"c","parent":"a","name":"設計"}]}),
            "体制。最上位：責任者（最終判断）。補佐：事務局。責任者の下：設計。"),
        ("list/code", "確認コマンド", json!({"kind":"code","code":"check\nok","callouts":[{"line":2,"text":"成功した場合。"}]}),
            "確認コマンド。コード、2行。注記：2行目：成功した場合。"),
    ] { assert_eq!(described(id, "ja", title, &data), expected, "{id}"); }
}

/// A date and a position on two axes are claims: guided creation asks where they come from. A wording such as `Q3` is not one.
#[test]
fn guided_creation_asks_for_the_source_of_dates_and_positions() {
    let issues = |spec: &Value, without: &str| -> Vec<String> {
        let mut input = guided(spec, "en", None);
        let numbers = input["slides"][0]["numbers"].as_array_mut().unwrap();
        let before = numbers.len();
        numbers.retain(|entry| entry["path"] != without);
        assert!(without.is_empty() || numbers.len() + 1 == before, "{without} was not declared");
        execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["issues"].as_array().unwrap().iter().map(|issue| issue.as_str().unwrap().to_owned()).collect()
    };
    let mut checklist = example("list/checklist");
    checklist["data"]["items"][0]["due"] = json!("2027-08-20");
    for (spec, path, kind) in [
        (example("gantt-chart/schedule"), "/data/today", "date"), (example("gantt-chart/schedule"), "/data/tasks/0/start", "date"), (example("gantt-chart/schedule"), "/data/tasks/4/end", "date"),
        (example("gantt-chart/schedule"), "/data/tasks/2/progress", "number"), (example("gantt-chart/schedule"), "/data/milestones/1/date", "date"), (example("flow/milestones"), "/data/events/2/date", "date"),
        (checklist, "/data/items/0/due", "date"), (example("matrix/quadrant"), "/data/items/0/x", "number"), (example("matrix/quadrant"), "/data/items/4/y", "number"),
    ] {
        assert!(issues(&spec, "").is_empty(), "{path}: {:?}", issues(&spec, ""));
        assert_eq!(issues(&spec, path), [format!("page: {kind} at {path} has no source or assumption")]);
    }
    let mut quarters = example("flow/milestones");
    for (index, date) in ["Q1", "Q2", "Q3", "Week 40", "Year end"].iter().enumerate() { quarters["data"]["events"][index]["date"] = json!(date); }
    assert!(issues(&quarters, "").is_empty());
    // A month is a date as well, and the value of a declaration is the text of the part.
    quarters["data"]["events"][1]["date"] = json!("2027-04");
    assert_eq!(issues(&quarters, ""), ["page: date at /data/events/1/date has no source or assumption"]);
    let mut input = guided(&example("gantt-chart/schedule"), "en", None);
    let entry = input["slides"][0]["numbers"].as_array_mut().unwrap().iter_mut().find(|entry| entry["path"] == "/data/today").unwrap();
    entry["value"] = json!("2027-06-26");
    let refused = execute_request(json!({"op":"validate_guided_presentation","input":input})).unwrap()["issues"].clone();
    assert!(refused.as_array().unwrap().iter().any(|issue| issue == "page: numeric evidence path/value mismatch"), "{refused}");
}

/// A Japanese name has no space to break at: a figure prefers the size at which its names stay whole.
#[test]
fn japanese_names_are_not_broken_where_a_smaller_size_keeps_them_whole() {
    let stack = framed(&spec("layer/stack", "サービス基盤の構成", json!({"kind":"stack","layers":[
        {"label":"利用者の入口","items":[{"label":"社内ポータル"},{"label":"モバイルアプリ"},{"label":"問い合わせ窓口"},{"label":"音声自動応答"},{"label":"取引先向けサイト"}]},
        {"label":"業務サービス","items":[{"label":"受付と振り分け"},{"label":"回答の作成"},{"label":"承認ワークフロー"},{"label":"通知と配信"}]},
        {"label":"データ","items":[{"label":"対応履歴"},{"label":"ナレッジ記事"},{"label":"顧客マスター"}]}
    ]})), BODY);
    let element = drawn(&stack);
    for layer in stack["data"]["layers"].as_array().unwrap() { for item in layer["items"].as_array().unwrap() {
        let label = item["label"].as_str().unwrap();
        assert_eq!(lines_of(&element, label), 1, "{label} at {} px", size_of(&element, label));
    } }

    // One long name among short ones has the wider box that it needs, so that no text has to be smaller. The other boxes stay equally wide.
    let stack = spec("layer/stack", "データ活用基盤", json!({"kind":"stack","layers":[
        {"label":"利用","items":[{"label":"経営ダッシュボード"},{"label":"レポート"},{"label":"アラート通知"},{"label":"外部への提供"},{"label":"分析用の環境"}]},
        {"label":"分析","items":[{"label":"売上分析"},{"label":"需要予測"},{"label":"顧客分析"},{"label":"在庫分析"}]}
    ]}));
    let element = drawn(&stack);
    assert_eq!((lines_of(&element, "経営ダッシュボード"), size_of(&element, "経営ダッシュボード")), (1, 20.0));
    let width = |label: &str| number(said(&element, label), "width");
    assert!(width("経営ダッシュボード") > width("レポート") + 20.0);
    for (one, other) in [("レポート", "アラート通知"), ("レポート", "分析用の環境"), ("売上分析", "在庫分析")] { assert!((width(one) - width(other)).abs() < 0.01, "{one}, {other}"); }
}

/// PowerPoint or a browser may set the theme's font wider than the substitute that is measured here. No text takes another line there,
/// which would have no height. Code has its own font, which every Office has.
#[test]
fn texts_keep_their_lines_in_a_font_that_runs_a_little_wider() {
    let catalog = catalog();
    for (id, _) in FIGURES {
        let element = drawn(&entry(&catalog, id)["example"]);
        let mut wider = element.clone();
        for child in wider["children"].as_array_mut().unwrap() {
            if !child["text"].is_string() || child["format"]["paragraphs"][0]["runs"][0]["style"]["font_family"] == "Consolas" { continue; }
            let scaled = |value: &Value| json!(value.as_f64().unwrap() * 1.07);
            child["font_size"] = scaled(&child["font_size"]);
            for paragraph in child.pointer_mut("/format/paragraphs").and_then(Value::as_array_mut).into_iter().flatten() { for run in paragraph["runs"].as_array_mut().unwrap() {
                if run["style"]["font_size"].is_number() { run["style"]["font_size"] = scaled(&run["style"]["font_size"]); }
            } }
        }
        for (before, after) in measured(&element).iter().zip(measured(&wider)) {
            let text = children(&element).iter().find(|child| child["id"] == before["element_id"]).map(|child| child["text"].clone());
            assert_eq!((&before["element_id"], &before["lines"]), (&after["element_id"], &after["lines"]), "{id}: {text:?}");
        }
    }
}

/// A name that is longer than the lines below it keeps the text of an event as wide as it is, so that only a smaller size takes a lone
/// character off the last line. Whether there is one: without its last two characters the text needs a line less.
#[test]
fn an_event_does_not_leave_a_character_alone_on_its_last_line() {
    let events = [("創業", "大阪で三名の事務所を開く。"), ("最初の自社製品", "在庫管理の製品を発売。"), ("東京に進出", "関東の顧客対応を始める。"), ("従業員が百名に", "開発部門を二つに分ける。"),
        ("海外拠点", "シンガポールに拠点を置く。"), ("クラウドへ移行", "全製品をクラウドで提供。"), ("株式を公開", "東証に上場する。"), ("新しい事業", "生成AIの支援を始める。")];
    let element = drawn(&framed(&spec("flow/milestones", "会社のあゆみ", json!({"kind":"milestones","events":events.iter().enumerate()
        .map(|(index, (label, detail))| json!({"date":format!("{}", 2004 + 3 * index),"label":label,"detail":detail})).collect::<Vec<_>>()})), BODY));
    for (index, (label, detail)) in events.iter().enumerate() {
        let text = format!("{}\n{label}\n{detail}", 2004 + 3 * index);
        let without = |value: &str| value.chars().take(value.chars().count() - 2).collect::<String>();
        let mut shorter = element.clone();
        let child = shorter["children"].as_array_mut().unwrap().iter_mut().find(|child| child["text"] == text.as_str()).unwrap_or_else(|| panic!("no text {text:?}"));
        child["text"] = json!(without(&text));
        let run = child["format"]["paragraphs"].as_array_mut().unwrap().last_mut().unwrap()["runs"].as_array_mut().unwrap().last_mut().unwrap();
        assert_eq!(run["text"], *detail);
        run["text"] = json!(without(detail));
        assert_eq!(lines_of(&element, &text), lines_of(&shorter, &without(&text)), "{detail}");
    }
}

/// The lines on which the paragraph `index` of `child` stands, found by cutting it off after each character. A text that ends with a sign has
/// the character before it on the same line, because the sign never begins one.
fn set(element: &Value, child: &Value, index: usize) -> Vec<String> {
    let mut paragraph = child["format"]["paragraphs"][index].clone();
    let characters: Vec<char> = paragraph["runs"][0]["text"].as_str().unwrap().chars().collect();
    let mut cuts = element.clone();
    cuts["children"] = (1..=characters.len()).map(|count| {
        let mut child = child.clone();
        let cut: String = characters[..count].iter().collect();
        paragraph["runs"][0]["text"] = json!(cut);
        child["format"]["paragraphs"] = json!([paragraph]);
        (child["id"], child["text"]) = (json!(format!("cut-{count}")), json!(cut));
        child
    }).collect();
    let measurements = measured(&cuts);
    let mut lines: Vec<String> = Vec::new();
    for (index, character) in characters.iter().enumerate() {
        let id = format!("cut-{}", index + 1);
        let count = measurements.iter().find(|measurement| measurement["element_id"] == id.as_str()).unwrap()["lines"].as_u64().unwrap();
        if count as usize > lines.len() { lines.push(String::new()); }
        lines.last_mut().unwrap().push(*character);
    }
    for index in 1..lines.len() {
        while lines[index].starts_with(|first| "、。・：）」ーっゃゅょッャュョ".contains(first)) { let last = lines[index - 1].pop().unwrap(); lines[index].insert(0, last); }
    }
    lines
}

/// A text engine fills its lines, and Japanese ends them in the middle of a word then. A figure gives up some width, shares it differently or
/// takes a smaller size where that avoids it. Every one of these pages had such a line end before it did.
#[test]
fn no_line_of_a_japanese_figure_ends_within_a_word() {
    let labels = |values: &[&str]| values.iter().map(|label| json!({"label":label})).collect::<Vec<_>>();
    let checks = |corner: &str, columns: &[&str], rows: &[&str]| {
        let cells: Vec<&str> = ["yes", "partial", "no", "yes"][..columns.len()].to_vec();
        json!({"kind":"checks","corner_label":corner,"columns":labels(columns),"rows":rows.iter().map(|label| json!({"label":label,"cells":cells})).collect::<Vec<_>>()})
    };
    let long = checks("選定で確認した観点", &["現行システムの延命（保守延長）", "パッケージ製品への置き換え", "自社での再開発", "クラウドサービスの利用"],
        &["既存の会計システムと人事システムにそのまま接続できる", "利用部門だけで画面と帳票を変えられる", "障害が起きたときに夜間と休日も対応を受けられる", "法令の改正に追加費用なしで対応する", "五年間の費用（百万円）", "切り替えまでの期間"]);
    let panels = |values: [&[&str]; 4]| json!({"kind":"swot","panels":values.map(|points| json!({"points":points}))});
    // With the names of the rows beside them the fields are just wide enough for "もっと便利に、という" at the largest size.
    let mut voices = panels([&["請求書の再発行"], &["使い方の相談", "担当者の変更"], &["一括登録", "承認の代行", "英語の画面"], &["もっと便利に、という声"]]);
    (voices["columns"], voices["rows"]) = (json!(["要望が明確", "要望があいまい"]), json!(["対応済み", "未対応"]));
    let cases = [
        ("gantt-chart/schedule", NARROW, json!({"kind":"schedule","tasks":[{"label":"請求書の再発行は電話でしか受け付けていない","start":"2027-04-04","end":"2027-04-30"},
            {"label":"駅から徒歩三分の立地と、十年続く常連客とのつながりがある","start":"2027-04-13","end":"2027-05-11","owner":"監査ログの保管"}]})),
        ("flow/milestones", NARROW, json!({"kind":"milestones","events":[{"date":"2027-02-15","label":"計画の承認","detail":"対象範囲と予算を確定する。"},{"date":"2027-04-12","label":"試行の開始","detail":"二つの部門が日常業務で使い始める。"},
            {"date":"2027-06-30","label":"試行の評価","detail":"全社へ広げるかどうかを経営会議で判断する。"},{"date":"2027-09-01","label":"全社展開","detail":"全拠点で切り替える。"},{"date":"2028-01-15","label":"運用へ移管","detail":"運用部門が問い合わせを引き継ぐ。"}]})),
        ("matrix/checks", BODY, long.clone()), ("matrix/checks", [64.0, 144.0, 1152.0, 424.0], long),
        ("matrix/checks", NARROW, checks("必要な条件", &["現行の継続", "機能の追加", "新しいサービス"], &["シングルサインオン", "スマートフォンでの利用", "操作の記録", "既存の帳票を使い続けられる", "年間の費用"])),
        ("matrix/quadrant", NARROW, json!({"kind":"quadrant","x_axis":{"label":"手間","low":"小さい","high":"大きい"},"y_axis":{"label":"効果","low":"小さい","high":"大きい"},"items":[
            {"label":"障害が起きたときに夜間と休日も対応を受けられる","x":0.15,"y":0.85,"detail":"経営ダッシュボードで部門別の進み具合を毎週確認する"},
            {"label":"オンラインで完結する手続きを増やし、窓口の待ち時間を減らす","x":0.8,"y":0.8,"detail":"オンラインで完結する手続きを増やし、窓口の待ち時間を減らす"}]})),
        ("matrix/swot", BODY, panels([&["駅から徒歩三分の立地と、十年続く常連客とのつながりがある", "仕入れ先が近く、毎朝届く", "少人数でも回る厨房", "予約の半分は電話を使わない"],
            &["席数が二十で、週末の夜は断ることが多い", "調理できる人が二人だけ"], &["近くに三百人規模のオフィスが移ってくる"], &["最低賃金の引き上げ"]])),
        ("matrix/swot", NARROW, voices),
        ("contrast/pros-cons", [64.0, 144.0, 1152.0, 424.0], json!({"kind":"pros_cons","pros":["すべての依頼を一か所で受けられる"],"cons":["部門ごとに二週間の研修がいる"],
            "verdict":"対応中の案件を新しい画面に移す必要がある。オンラインで完結する手続きを増やし、窓口の待ち時間を減らす。"})),
        ("list/checklist", NARROW, json!({"kind":"checklist","items":[{"label":"カスタマーサポートの返信テンプレートを見直す","detail":"問い合わせの七割は同じ質問の繰り返し"},
            {"label":"セキュリティ審査","detail":"対応中の案件を新しい画面に移す必要がある","owner":"データ移行のリハーサル","due":"2027-05-05"}]})),
        ("layer/stack", [48.0, 120.0, 1020.0, 540.0], json!({"kind":"stack","layers":[{"label":"利用","detail":"現場と経営が見る画面","items":labels(&["経営ダッシュボード", "部門別レポート", "アラート通知", "外部への提供", "分析用の環境"])},
            {"label":"分析","detail":"加工済みの指標","items":labels(&["売上分析", "需要予測", "顧客分析", "在庫分析"])}],"side":{"label":"統制","items":labels(&["データ辞書", "権限", "監査", "保存期間"])}})),
        ("tree/org-chart", NARROW, json!({"kind":"org_chart","nodes":[{"id":"top","name":"経営会議","role":"外部の監査人が、操作の記録と承認の流れを確認する"},{"id":"a","parent":"top","name":"情報システム部","role":"パートナーポータル"},
            {"id":"b","parent":"top","name":"計画の承認","role":"品質保証"},{"id":"c","parent":"b","name":"監査ログの保管","role":"経営ダッシュボードで部門別の進み具合を毎週確認する"},{"id":"d","parent":"b","name":"サービス企画の責任者","role":"品質保証"}]})),
        ("list/code", NARROW, json!({"kind":"code","code":vec!["node tools/build.mjs --release"; 7].join("\n"),"callouts":[{"line":1,"text":"夜間と休日の問い合わせに対応する"},{"line":2,"text":"退職者のアカウントを当日中に止める仕組みがない"}]})),
    ];
    let (kanji, kana, katakana) = (|character| ('\u{4e00}'..='\u{9fff}').contains(&character), |character| ('\u{3041}'..='\u{309f}').contains(&character), |character| ('\u{30a1}'..='\u{30ff}').contains(&character));
    // Words that were divided between two characters of one script.
    let whole = |lines: &[String]| ["しか", "業務", "会議", "つながり"].iter().all(|word| lines.concat().matches(word).count() == lines.join("\n").matches(word).count());
    for (preset, frame, data) in cases {
        let element = drawn(&framed(&spec(preset, "図の題名", data), frame));
        for measurement in measured(&element) {
            let child = children(&element).iter().find(|child| child["id"] == measurement["element_id"]).unwrap();
            let paragraphs = child["format"]["paragraphs"].as_array().map_or(0, Vec::len);
            if measurement["lines"].as_u64().unwrap() as usize <= paragraphs { continue; }
            for index in 0..paragraphs {
                let lines = set(&element, child, index);
                // Two characters look left over below a long line, not below a name of four ("アラート / 通知").
                let (last, longest) = (lines.last().unwrap().chars().count(), lines.iter().map(|line| line.chars().count()).max().unwrap());
                assert!(last > 2 || 2 * last >= longest, "{preset}: {lines:?}");
                assert!(whole(&lines), "{preset}: {lines:?}");
                for pair in lines.windows(2) {
                    let (last, next) = (pair[0].chars().last().unwrap(), pair[1].chars().next().unwrap());
                    assert!(!(katakana(last) && (katakana(next) || kana(next)) || kanji(last) && kana(next)), "{preset}: {lines:?}");
                }
            }
        }
    }
}

/// The mark of an emphasized entry is larger than the others, which matters where it stands at the edge of the figure.
#[test]
fn every_event_and_every_item_can_be_the_emphasized_one() {
    for frame in [BODY, NARROW] {
        for chosen in 0..4 {
            let events: Vec<Value> = [("Q1", "Pilot"), ("Q2", "Report"), ("Q3", "Decision"), ("Q4", "Rollout")].iter().enumerate()
                .map(|(index, (date, label))| json!({"date":date,"label":label,"emphasis":index == chosen})).collect();
            drawn(&framed(&spec("flow/milestones", "Steps", json!({"kind":"milestones","events":events})), frame));
            let items: Vec<Value> = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].iter().enumerate()
                .map(|(index, (x, y))| json!({"label":format!("Corner {index}"),"x":x,"y":y,"emphasis":index == chosen})).collect();
            drawn(&framed(&spec("matrix/quadrant", "Corners", json!({"kind":"quadrant","x_axis":{"label":"Effort"},"y_axis":{"label":"Benefit"},"items":items})), frame));
        }
    }
}

/// The presets that the catalog no longer offers still draw. Each names a preset that is offered and draws the same data; only the schedule
/// asks for dates in place of named periods.
#[test]
fn a_deprecated_preset_still_draws_and_names_the_preset_to_use_instead() {
    let catalog = catalog();
    let retired: Vec<(&str, &str)> = catalog.iter().filter(|entry| entry["deprecated"] == true).map(|entry| (entry["id"].as_str().unwrap(), entry["replacement"].as_str().unwrap())).collect();
    assert_eq!(retired.len(), 9, "{retired:?}");
    for (id, replacement) in retired {
        let old = entry(&catalog, id);
        let new = entry(&catalog, replacement);
        assert!(new["deprecated"].is_null() && old["recommended"].is_null(), "{id} -> {replacement}");
        drawn(&old["example"]);
        let mut moved = old["example"].clone();
        moved["preset"] = json!(replacement);
        if replacement == "gantt-chart/schedule" { assert!(create(&moved).is_err()); } else { drawn(&moved); }
    }
    assert!(catalog.iter().all(|entry| entry["deprecated"] == true || entry["replacement"].is_null()));
}

#[test]
fn schedule_validation_names_the_task_and_the_date() {
    let base = || spec("gantt-chart/schedule", "Plan", json!({"kind":"schedule","tasks":[
        {"label":"Design","start":"2027-04-01","end":"2027-04-30"}, {"label":"Build","start":"2027-05-03","end":"2027-06-25","status":"active","progress":0.5}
    ],"milestones":[{"label":"Go","date":"2027-06-25"}]}));
    drawn(&base());
    let cases: [(&str, Value, &str); 16] = [
        ("/data/tasks/0/start", json!("2027-02-29"), "schedule tasks[0].start must be a calendar day written YYYY-MM-DD; got \"2027-02-29\""),
        ("/data/tasks/1/end", json!("25/06/2027"), "schedule tasks[1].end must be a calendar day written YYYY-MM-DD"),
        ("/data/tasks/1/end", json!("2027-05-02"), "schedule tasks[1].end 2027-05-02 is before its start 2027-05-03"),
        ("/data/tasks/1/progress", json!(1.2), "schedule tasks[1].progress must be a share from 0 to 1"),
        ("/data/tasks/0/progress", json!(0.5), "schedule tasks[0].progress is for a task whose status is active or late"),
        ("/data/tasks/0/label", json!(""), "schedule tasks[0].label is required"),
        ("/data/tasks/0/label", json!("two\nlines"), "schedule tasks[0].label must be one line"),
        ("/data/tasks/0/owner", json!("x".repeat(13)), "schedule tasks[0].owner exceeds 12 Unicode scalars"),
        ("/data/tasks", json!([]), "schedule tasks require 1-10 items"),
        ("/data/milestones/0/date", json!("June"), "schedule milestones[0].date must be a calendar day"),
        ("/data/milestones/0/task", json!("Test"), "schedule milestones[0].task must be the label of a task"),
        ("/data/start", json!("2027-04-02"), "schedule tasks[0].start is before the start of the schedule, 2027-04-02"),
        ("/data/end", json!("2027-06-24"), "schedule tasks[1].end is after the end of the schedule, 2027-06-24"),
        ("/data/today", json!("2028-01-01"), "schedule today 2028-01-01 is outside the periods that the schedule draws"),
        ("/data/end", json!("2028-06-30"), ""),
        ("/data/scale", json!("week"), ""),
    ];
    for (path, value, expected) in cases {
        let mut spec = base();
        *spec.pointer_mut(path.rsplit_once('/').unwrap().0).unwrap().as_object_mut().map(|object| object.entry(path.rsplit_once('/').unwrap().1).or_insert(Value::Null)).unwrap() = value.clone();
        if expected.is_empty() { drawn(&spec); continue; }
        let error = refused(&spec);
        assert!(error.contains(expected), "{path} = {value}: {error}");
    }
    // Two tasks of one name: a milestone cannot say which of them it belongs to.
    let mut twice = base();
    twice["data"]["tasks"][1]["label"] = json!("Design");
    twice["data"]["milestones"][0]["task"] = json!("Design");
    assert!(refused(&twice).contains("schedule milestones[0].task must be the label of only one task"));
    // A year in weeks has more columns than a slide shows.
    let mut long = schedule(json!([{"label":"Operate","start":"2027-01-04","end":"2027-12-20"}]));
    long["data"]["scale"] = json!("week");
    assert!(refused(&long).contains("schedule has 51 columns and at most 24 have room: use a longer scale (month or quarter) or a shorter schedule"));
    long["data"]["scale"] = json!("month");
    drawn(&long);
}

#[test]
fn milestones_validation_asks_for_order_and_for_dates_where_distances_mean_time() {
    let base = |spacing: &str, dates: [&str; 3]| spec("flow/milestones", "Dates", json!({"kind":"milestones","spacing":spacing,"events":dates.iter().map(|date| json!({"date":date,"label":format!("Event {date}")})).collect::<Vec<_>>()}));
    drawn(&base("equal", ["Q1", "Q2", "Q4"]));
    drawn(&base("equal", ["2027-01", "Spring", "2026-01"]));
    drawn(&base("proportional", ["2027-01", "2027-04-15", "2027-12-31"]));
    for (spacing, dates, expected) in [
        ("proportional", ["2027-01", "Q2", "2027-12"], "milestones events[1].date must be a day (2027-04-01) or a month (2027-04) where the spacing is proportional; got \"Q2\""),
        ("equal", ["2027-03", "2027-01", "2027-12"], "milestones events[1].date 2027-01 must be later than events[0].date 2027-03; list the events in the order of their dates"),
        ("proportional", ["2027-01-01", "2027-01-01", "2027-12-01"], "milestones events[1].date 2027-01-01 must be later than events[0].date"),
    ] { let error = refused(&base(spacing, dates)); assert!(error.contains(expected), "{error}"); }
    let mut two = base("equal", ["Q1", "Q2", "Q3"]);
    for index in [0, 2] { two["data"]["events"][index]["emphasis"] = json!(true); }
    assert!(refused(&two).contains("milestones allow emphasis on one event"));
    // Two events of one week in a plan of three years have no room beside each other where distances mean time.
    let close = spec("flow/milestones", "Dates", json!({"kind":"milestones","spacing":"proportional","events":[
        {"date":"2027-01-01","label":"First release"}, {"date":"2027-01-04","label":"Second release"}, {"date":"2027-01-07","label":"Third release"}, {"date":"2029-12-31","label":"End of life"}]}));
    let error = refused(&close);
    assert!(error.contains("beside its marker with proportional spacing") && error.contains("use spacing \"equal\""), "{error}");
}

#[test]
fn matrix_presets_validate_their_cells_axes_and_headings() {
    let mut checks = example("matrix/checks");
    for (value, expected) in [("Yes", "checks rows[1].cells[0] \"Yes\": write yes, no, partial or na in lower case for a mark"), ("N/A", "checks rows[1].cells[0] \"N/A\": write yes, no, partial or na"), ("", "checks rows[1].cells[0] is required"), ("thirteen chars", "checks rows[1].cells[0] exceeds 12 Unicode scalars")] {
        checks["data"]["rows"][1]["cells"][0] = json!(value);
        let error = refused(&checks);
        assert!(error.contains(expected), "{error}");
    }
    checks["data"]["rows"][1]["cells"] = json!(["yes", "no"]);
    assert!(refused(&checks).contains("checks rows[1].cells must have one cell per column: 2 given for 3 columns"));
    let mut checks = example("matrix/checks");
    checks["data"]["columns"][0]["highlight"] = json!(true);
    assert!(refused(&checks).contains("checks allow highlight on one column"));

    let mut quadrant = example("matrix/quadrant");
    quadrant["data"]["items"][0]["x"] = json!(1.01);
    assert!(refused(&quadrant).contains("quadrant items[0].x must be a share of the axis from 0 to 1"));
    let mut quadrant = example("matrix/quadrant");
    quadrant["data"]["quadrants"] = json!(["one", "two"]);
    assert!(refused(&quadrant).contains("quadrant quadrants must have four names"));
    // Two markers in one place: the message names both and says how far to move one of them.
    let mut quadrant = example("matrix/quadrant");
    quadrant["data"]["items"][1]["x"] = json!(0.19);
    quadrant["data"]["items"][1]["y"] = json!(0.73);
    let error = refused(&quadrant);
    assert!(error.contains("matrix/quadrant items[1] \"Self-service page\" covers items[0] \"Reply templates\"") && error.contains("move one of them by about"), "{error}");

    let mut swot = example("matrix/swot");
    swot["data"]["panels"][2]["heading"] = json!("Chances");
    assert!(refused(&swot).contains("swot panels: give all four headings, or none"));
    let mut swot = example("matrix/swot");
    swot["data"]["panels"].as_array_mut().unwrap().pop();
    assert!(refused(&swot).contains("swot panels require 4-4 items") || refused(&swot).contains("swot panels require 4 items"), "{}", refused(&swot));
    let mut swot = example("matrix/swot");
    swot["data"]["rows"] = json!(["Inside"]);
    assert!(refused(&swot).contains("swot rows must have two names or be left out"));
}

#[test]
fn a_swot_with_its_headings_written_out_is_the_same_figure() {
    let figure = |headings: Option<[&str; 4]>| -> Vec<Value> {
        let panels: Vec<Value> = (0..4).map(|index| match headings { Some(names) => json!({"heading":names[index],"points":["One point"]}), None => json!({"points":["One point"]}) }).collect();
        children(&drawn(&spec("matrix/swot", "Position", json!({"kind":"swot","panels":panels})))).iter().map(|child| json!([child["text"], child["fill"], child["x"], child["y"]])).collect()
    };
    let texts = |headings: [&str; 4]| figure(Some(headings)).iter().filter_map(|child| child[0].as_str().map(String::from)).filter(|text| !text.is_empty()).collect::<Vec<_>>();
    assert_eq!(figure(Some(["Strengths", "Weaknesses", "Opportunities", "Threats"])), figure(None));
    let japanese = texts(["強み", "弱み", "機会", "脅威"]);
    for expected in ["S", "T", "強み", "プラス要因", "外部環境"] { assert!(japanese.iter().any(|text| text == expected), "{expected} {japanese:?}"); }
    // Another framework, or the four in another order, has the names that its author gave and no others.
    for own in [["Keep", "Stop", "Start", "Change"], ["Weaknesses", "Strengths", "Opportunities", "Threats"]] {
        let texts = texts(own);
        assert!(texts.iter().all(|text| !["S", "W", "Helpful", "Internal"].contains(&text.as_str())), "{texts:?}");
    }
}

#[test]
fn org_chart_and_code_validation_name_what_is_wrong_with_the_structure() {
    let chart = |nodes: Value| spec("tree/org-chart", "People", json!({"kind":"org_chart","nodes":nodes}));
    for (nodes, expected) in [
        (json!([{"id":"a","name":"A"}, {"id":"b","name":"B"}]), "org_chart needs one box without a parent, the top one; a second top box needs a chart of its own"),
        (json!([{"id":"a","parent":"b","name":"A"}, {"id":"b","parent":"a","name":"B"}]), "org_chart needs one box without a parent, the top one"),
        (json!([{"id":"top","name":"T"}, {"id":"a","parent":"b","name":"A"}, {"id":"b","parent":"a","name":"B"}]), "org_chart nodes report to each other in a circle"),
        (json!([{"id":"a","name":"A"}, {"id":"b","parent":"c","name":"B"}]), "org_chart nodes[1].parent \"c\" is not the id of a node"),
        (json!([{"id":"a","name":"A"}, {"id":"a","parent":"a","name":"B"}]), "duplicate org_chart node id a"),
        (json!([{"id":"a","name":"A"}, {"id":"b b","parent":"a","name":"B"}]), "org_chart node id must be 1-24 ASCII letters, digits, '-' or '_'"),
        (json!([{"id":"a","name":"A"}, {"id":"b","parent":"a","name":"B"}, {"id":"c","parent":"b","name":"C","assistant":true}]), "org_chart nodes[2]: an assistant stands beside the top box, so its parent must be \"a\""),
        (json!([{"id":"a","name":"A"}, {"id":"b","parent":"a","name":"B","assistant":true}, {"id":"c","parent":"b","name":"C"}]), "org_chart nodes[1]: nobody can report to an assistant"),
        (json!([{"id":"a","name":"A"}, {"id":"b","parent":"a","name":"B"}, {"id":"c","parent":"b","name":"C"}, {"id":"d","parent":"c","name":"D"}, {"id":"e","parent":"d","name":"E"}]), "org_chart allows at most four levels"),
    ] { let error = refused(&chart(nodes)); assert!(error.contains(expected), "{expected}: {error}"); }

    let code = |edit: &dyn Fn(&mut Value)| { let mut spec = spec("list/code", "Code", json!({"kind":"code","code":"one\ntwo\nthree"})); edit(&mut spec["data"]); spec };
    drawn(&code(&|_| ()));
    let cases: [(&dyn Fn(&mut Value), &str); 9] = [
        (&|data| data["code"] = json!("x\n".repeat(19)), "code has 19 lines and a slide shows at most 18"),
        (&|data| data["code"] = json!(format!("ok\n{}", "x".repeat(81))), "code line 2 has 81 columns and at most 80 fit"),
        (&|data| data["code"] = json!("あ".repeat(41)), "code line 1 has 82 columns and at most 80 fit (a full-width character counts as two)"),
        (&|data| data["code"] = json!("one\r\ntwo"), "code must use LF line breaks"),
        (&|data| data["code"] = json!(" \n "), "code is required"),
        (&|data| data["highlight"] = json!([{"from":2,"to":4}]), "code highlight[0] must name lines from 1 to 3"),
        (&|data| data["highlight"] = json!([{"from":3,"to":2}]), "code highlight[0] must name lines from 1 to 3, the first one before the last one"),
        (&|data| data["callouts"] = json!([{"line":4,"text":"x"}]), "code callouts[0].line must be a line from 1 to 3"),
        (&|data| data["callouts"] = json!([{"line":2,"text":"x"},{"line":2,"text":"y"}]), "code callouts[1].line must come after the line of the callout before it"),
    ];
    for (edit, expected) in cases { let error = refused(&code(edit)); assert!(error.contains(expected), "{expected}: {error}"); }
}

/// A schedule of several years names every year once above its first period, and no label of its head stands on another.
#[test]
fn a_schedule_of_several_years_names_every_year_once() {
    for (label, mark) in [("Roll-out", ""), ("全国への展開", "年")] {
        for (scale, last) in [(Value::Null, 2027), (Value::Null, 2028), (Value::Null, 2030), (Value::Null, 2031), (json!("month"), 2028), (json!("quarter"), 2031)] {
            let mut spec = schedule(json!([{"label":label,"start":"2027-04-01","end":format!("{last}-12-31")}]));
            spec["data"]["scale"] = scale.clone();
            let element = drawn(&spec);
            let place = format!("{label} {scale} to {last}");
            let head: Vec<&Value> = of(&element, "text").into_iter().filter(|text| { let words = text["text"].as_str().unwrap(); !words.is_empty() && !words.starts_with(label) }).collect();
            let named: Vec<&str> = head.iter().map(|text| text["text"].as_str().unwrap()).filter(|words| words.strip_suffix(mark).is_some_and(|year| year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit()))).collect();
            assert_eq!(named, (2027..=last).map(|year| format!("{year}{mark}")).collect::<Vec<_>>(), "{place}");
            assert!(head.len() > named.len() + 2, "{place}: the periods have names");
            for (index, one) in head.iter().enumerate() {
                for other in &head[index + 1..] {
                    let apart = |start: &str, size: &str| number(one, start) + number(one, size) <= number(other, start) + 0.5 || number(other, start) + number(other, size) <= number(one, start) + 0.5;
                    assert!(apart("x", "width") || apart("y", "height"), "{place}: {} on {}", one["text"], other["text"]);
                }
            }
        }
    }
    let error = refused(&schedule(json!([{"label":"Roll-out","start":"2027-04-01","end":"2034-12-31"}])));
    assert!(error.contains("31 columns and at most 24 have room"), "{error}");
}

/// The words of a legend stand on one line. Where they do not, the refusal names the legend and what helps, and not the rows of the figure.
#[test]
fn a_legend_without_room_is_refused_with_a_way_out() {
    let long = |count: usize| "確認と承認が済んだもの全部です".chars().cycle().take(count).collect::<String>();
    let [items, row] = [json!([{"label":"一つ目","status":"done"}, {"label":"二つ目","status":"blocked"}, {"label":"三つ目","status":"na"}, {"label":"四つ目"}]), json!({"label":"一つ目","cells":["yes","partial","no","na"]})];
    let tasks = json!([{"label":"一つ目","start":"2027-04-01","end":"2027-04-30","status":"done"}, {"label":"二つ目","start":"2027-05-01","end":"2027-05-31","status":"active"}, {"label":"三つ目","start":"2027-05-01","end":"2027-05-31","status":"late"}, {"label":"四つ目","start":"2027-06-01","end":"2027-06-30"}]);
    for spec in [
        spec("list/checklist", "確認", json!({"kind":"checklist","items":items,"words":{"done":long(20),"open":long(20),"blocked":long(20),"na":long(20)}})),
        spec("matrix/checks", "比較", json!({"kind":"checks","columns":[{"label":"甲"},{"label":"乙"},{"label":"丙"},{"label":"丁"}],"rows":[row, row],"words":{"yes":long(20),"partial":long(20),"no":long(20),"na":long(20)}})),
        spec("gantt-chart/schedule", "予定", json!({"kind":"schedule","tasks":tasks,"words":{"planned":long(16),"active":long(16),"done":long(16),"late":long(16)}})),
    ] {
        let mut spec = framed(&spec, [48.0, 120.0, 640.0, 540.0]);
        let error = refused(&spec);
        assert!(error.contains("the words of the legend do not fit") && error.contains("legend:false"), "{}: {error}", spec["preset"]);
        spec["data"]["legend"] = json!(false);
        drawn(&spec);
        let mut spec = framed(&spec, BODY);
        spec["data"]["legend"] = json!(true);
        spec["data"]["words"] = json!({});
        drawn(&spec);
    }
}
