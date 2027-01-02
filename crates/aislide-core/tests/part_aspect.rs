use aislide_core::execute_request;
use serde_json::{json, Value};

const FRAMES: [[f64; 4]; 3] = [[48.0, 120.0, 947.0, 540.0], [48.0, 120.0, 1184.0, 300.0], [48.0, 120.0, 1184.0, 540.0]];

fn children(element: &Value) -> &Vec<Value> { element["children"].as_array().unwrap() }
fn size(element: &Value) -> (f64, f64) { (element["width"].as_f64().unwrap(), element["height"].as_f64().unwrap()) }
fn ratio(element: &Value) -> f64 { let (width, height) = size(element); width / height }

fn marker(element: &Value) -> bool {
    let (width, height) = size(element);
    ["picture", "rect", "shape"].contains(&element["type"].as_str().unwrap())
        && width >= 8.0 && (width - height).abs() <= width.max(height) * 0.05 && width * height <= 1152.0 * 512.0 * 0.03
}

fn with_layout(spec: &Value, frame: [f64; 4], fit: &str) -> Value {
    let mut spec = spec.clone();
    spec["layout"] = json!({"x": frame[0], "y": frame[1], "width": frame[2], "height": frame[3], "show_title": true, "fit": fit});
    spec
}

#[test]
fn every_catalog_part_profiles_its_geometry_keeps_markers_square_and_contains_uniformly() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    for preset in catalog["presets"].as_array().unwrap() {
        let id = preset["id"].as_str().unwrap();
        let example = &preset["example"];
        let profile = execute_request(json!({"op":"part_aspect","spec":example})).unwrap_or_else(|error| panic!("{id}: {error}"));
        assert!(["free", "tolerant", "strict"].contains(&profile["sensitivity"].as_str().unwrap()), "{id}");
        assert_eq!(profile["tolerance"].is_null(), profile["sensitivity"] == "free", "{id}");
        if profile["layout"] == "native" { continue; }
        let natural = execute_request(json!({"op":"create_part","id":"probe","spec":example})).unwrap();
        let mut rendered = 0;
        for frame in FRAMES {
            let Ok(stretched) = execute_request(json!({"op":"create_part","id":"probe","spec":with_layout(example, frame, "stretch")})) else { continue };
            let Ok(contained) = execute_request(json!({"op":"create_part","id":"probe","spec":with_layout(example, frame, "contain")})) else { continue };
            rendered += 1;
            for ((original, stretched), contained) in children(&natural).iter().zip(children(&stretched)).zip(children(&contained)) {
                if marker(original) { assert!((ratio(stretched) / ratio(original) - 1.0).abs() < 0.02, "{id}: stretched marker {} lost its aspect", original["id"]); }
                let (width, height) = size(original);
                if original["type"] != "text" && width >= 2.0 && height >= 2.0 {
                    assert!((ratio(contained) / ratio(original) - 1.0).abs() < 0.01, "{id}: contained {} changed aspect", original["id"]);
                }
            }
        }
        assert!(rendered > 0, "{id} rendered in none of the representative frames");
    }
}

/// The parts that are made for their frame are not drawn to find their profile. Data that such a preset cannot show is refused all the same.
#[test]
fn a_part_that_cannot_be_drawn_has_no_profile() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let presets = catalog["presets"].as_array().unwrap();
    let data = |id: &str| presets.iter().find(|preset| preset["id"] == id).unwrap()["example"]["data"].clone();
    let (items, matrix) = (data("list/balanced"), data("matrix/balanced"));
    let run = |op: &str, spec: &Value| execute_request(json!({"op":op,"id":"probe","spec":spec})).map(|_| ()).map_err(|error| error.to_string());
    let profile = |spec: &Value| execute_request(json!({"op":"part_aspect","spec":spec})).map(|profile| profile["layout"].as_str().unwrap().to_owned()).map_err(|error| error.to_string());
    let mut refused = 0;
    for preset in presets {
        let (id, example) = (preset["id"].as_str().unwrap(), &preset["example"]);
        let native = profile(example).unwrap() == "native";
        for other in [&items, &matrix, &data("contrast/panels"), &data("list/icon-rows")] {
            if other["kind"] == example["data"]["kind"] { continue; }
            let mut wrong = example.clone();
            wrong["data"] = other.clone();
            let (asked, made) = (profile(&wrong).map(|_| ()), run("create_part", &wrong));
            // Only a text that is too long for the frame does not matter here.
            let long = asked.is_ok() && made.as_ref().is_err_and(|error| error.contains(" does not fit"));
            assert!(asked == made || long, "{id} with {}: {asked:?}, {made:?}", other["kind"]);
            refused += usize::from(native && profile(&wrong).is_err());
        }
    }
    assert!(refused > 40, "{refused}");
    let mut panels = presets.iter().find(|preset| preset["id"] == "contrast/panels").unwrap()["example"].clone();
    panels["data"] = items;
    assert!(profile(&panels).unwrap_err().contains("contrast/panels requires comparison_panels data"));
    panels["preset"] = json!("contrast/pannels");
    assert!(profile(&panels).unwrap_err().contains("part_catalog lists the preset IDs"));
}

#[test]
fn preflight_flags_stretching_beyond_each_parts_measured_tolerance() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut flagged = 0;
    for preset in catalog["presets"].as_array().unwrap() {
        let id = preset["id"].as_str().unwrap();
        let profile = execute_request(json!({"op":"part_aspect","spec":preset["example"]})).unwrap();
        for fit in ["stretch", "contain"] {
            let spec = with_layout(&preset["example"], FRAMES[0], fit);
            let deck = json!({"version":1,"title":"Aspect","width":1280,"height":720,"slides":[{"id":"slide","title":"Aspect","background":"FFFFFF","notes":"","elements":[]}]});
            let document = execute_request(json!({"op":"new_document","id":"aspect","deck":deck})).unwrap();
            let Ok(inserted) = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"probe","spec":spec})) else { continue };
            let report = execute_request(json!({"op":"preflight_presentation","document":inserted["document"],"options":{"page_indices":[0]}})).unwrap();
            let warned = report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "PART_ASPECT_DISTORTED");
            let distortion = (947.0 / 1152.0_f64).max(540.0 / 512.0) / (947.0 / 1152.0_f64).min(540.0 / 512.0);
            let expected = fit == "stretch" && profile["tolerance"].as_f64().is_some_and(|tolerance| distortion > tolerance);
            assert_eq!(warned, expected, "{id} {fit}: {}", profile);
            flagged += usize::from(warned);
        }
    }
    assert!(flagged >= 10, "only {flagged} stretched parts were flagged");
}

#[test]
fn ranking_prefers_slots_near_the_part_canvas_for_shape_sensitive_parts() {
    let ranked = execute_request(json!({"op":"rank_layout_patterns","part":"grow/balanced"})).unwrap();
    assert_eq!(ranked["part"]["sensitivity"], "strict");
    let patterns = ranked["patterns"].as_array().unwrap();
    assert_eq!(patterns[0]["fit"], "stretch", "{}", patterns[0]);
    let position = |id: &str| patterns.iter().position(|entry| entry["pattern_id"] == id).unwrap();
    assert!(position("focus/full-band") < position("sequence/cycle"));
    let cycle = patterns.iter().find(|entry| entry["pattern_id"] == "sequence/cycle").unwrap();
    assert_eq!(cycle["fit"], "contain");
    let resolved = execute_request(json!({"op":"resolve_layout_pattern","pattern_id":"sequence/cycle","options":{"part":"grow/balanced"}})).unwrap();
    assert_eq!(resolved["slots"][0]["part_fit"]["fit"], "contain");
    assert!(resolved["slots"][1]["part_fit"].is_null());
    let free = execute_request(json!({"op":"rank_layout_patterns","part":"list/rows"})).unwrap();
    assert_eq!(free["part"]["sensitivity"], "free");
    assert_eq!(free["patterns"][0]["pattern_id"], "focus/full");
    assert!(execute_request(json!({"op":"rank_layout_patterns","part":"missing/preset"})).is_err());
}

/// A graph that shows its title keeps its nodes below the 88px title band; one without a title starts at the top.
fn titleless_graph(show_title: bool) -> Value {
    let top = if show_title { 88.0 } else { 0.0 };
    json!({"version":1,"title":"Aspect","show_title":show_title,
        "nodes":[{"id":"a","label":"A","kind":"rounded_rectangle","x":0,"y":top,"width":240,"height":120},
                 {"id":"b","label":"B","kind":"rounded_rectangle","x":900,"y":380,"width":240,"height":120}],
        "edges":[{"id":"e1","source":"a","target":"b"}]})
}

fn graph_part_findings(graph_title: bool, layout_title: bool, height: f64) -> (Value, Vec<Value>) {
    let spec = json!({"version":1,"preset":"diagram/custom","title":"Aspect","data":{"kind":"diagram","graph":titleless_graph(graph_title)},
        "layout":{"x":64,"y":144,"width":1152,"height":height,"show_title":layout_title}});
    let document = execute_request(json!({"op":"create_presentation","id":"aspect-graph","title":"Aspect","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"g1","spec":spec.clone()})).unwrap();
    let report = execute_request(json!({"op":"preflight_presentation","document":inserted["document"],"options":{"page_indices":[0]}})).unwrap();
    let findings = report["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "PART_ASPECT_DISTORTED").cloned().collect();
    (execute_request(json!({"op":"part_aspect","spec":spec})).unwrap(), findings)
}

#[test]
fn issue15_graph_without_its_own_title_maps_the_full_canvas_height() {
    // Neither the graph nor the layout shows a title: the renderer keeps all 512px of content height.
    let (profile, equal_scale) = graph_part_findings(false, false, 512.0);
    assert_eq!(profile["canvas"][1], 512.0, "{profile}");
    assert!(equal_scale.is_empty(), "a 1152x512 frame is drawn at equal scale and must not warn: {equal_scale:?}");
    let (profile, squashed) = graph_part_findings(false, false, 424.0);
    assert_eq!(profile["canvas"][1], 512.0, "{profile}");
    assert_eq!(squashed.len(), 1, "a 1152x424 frame squashes the figure to 0.83x and must warn: {squashed:?}");
}

#[test]
fn issue15_graph_with_a_title_still_loses_the_removed_title_band() {
    // The graph owns a title that the layout removes: the renderer shifts the figure up by 88px and maps 424px.
    let (profile, equal_scale) = graph_part_findings(true, false, 424.0);
    assert_eq!(profile["canvas"][1], 424.0, "{profile}");
    assert!(equal_scale.is_empty(), "{equal_scale:?}");
    let (_, stretched) = graph_part_findings(true, false, 512.0);
    assert_eq!(stretched.len(), 1, "{stretched:?}");
    // A layout that keeps its title always maps 512px, whatever the graph says.
    let (profile, kept) = graph_part_findings(true, true, 512.0);
    assert_eq!(profile["canvas"][1], 512.0, "{profile}");
    assert!(kept.is_empty(), "{kept:?}");
}

#[test]
fn issue15_rendered_scale_agrees_with_the_preflight_profile() {
    // The warning is only meaningful if the rendered node height follows the same canvas height as the profile.
    for (graph_title, layout_title, height, canvas) in [(false, false, 424.0, 512.0), (true, false, 424.0, 424.0), (false, true, 424.0, 512.0)] {
        let spec = json!({"version":1,"preset":"diagram/custom","title":"Aspect","data":{"kind":"diagram","graph":titleless_graph(graph_title)},
            "layout":{"x":64,"y":144,"width":1152,"height":height,"show_title":layout_title}});
        let profile = execute_request(json!({"op":"part_aspect","spec":spec.clone()})).unwrap();
        assert_eq!(profile["canvas"][1], canvas, "graph title {graph_title}, layout title {layout_title}");
        let part = execute_request(json!({"op":"create_part","id":"probe","spec":spec})).unwrap();
        let node = part["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().is_some_and(|id| id.ends_with("-n-a"))).unwrap();
        let expected = 120.0 * height / canvas;
        assert!((node["height"].as_f64().unwrap() - expected).abs() < 0.5, "node height {} should be {expected}", node["height"]);
    }
}


/// The ends of lines that are not at the outline of the shape they are fixed to, and those that leave it neither level nor upright.
fn loose_ends(part: &Value) -> Vec<String> {
    let number = |value: &Value| value.as_f64().unwrap();
    let mut loose = Vec::new();
    for line in children(part).iter().filter(|child| child["type"] == "connector" && !child["routing"].is_null()) {
        let [x, y, width, height] = ["x", "y", "width", "height"].map(|field| number(&line[field]));
        let points: Vec<[f64; 2]> = line["routing"]["points"].as_array().unwrap().iter().map(|point| [x + number(&point[0]) * width, y + number(&point[1]) * height]).collect();
        for (end, point, next) in [("start", points[0], points[1]), ("end", points[points.len() - 1], points[points.len() - 2])] {
            let shape = children(part).iter().find(|child| child["id"] == line[end]["element_id"]).unwrap();
            let across = (point[0] - number(&shape["x"])) / number(&shape["width"]) * 2.0 - 1.0;
            let down = (point[1] - number(&shape["y"])) / number(&shape["height"]) * 2.0 - 1.0;
            let reach = match shape["preset"].as_str().unwrap() { "ellipse" => across.hypot(down), "diamond" => across.abs() + down.abs(), _ => across.abs().max(down.abs()) };
            if (reach - 1.0).abs() > 0.01 { loose.push(format!("{} {end}: {reach:.3} of the way to the outline", line["id"])); }
            if (point[0] - next[0]).abs() > 0.05 && (point[1] - next[1]).abs() > 0.05 { loose.push(format!("{} {end}: neither level nor upright", line["id"])); }
        }
    }
    loose
}

/// A small circle or square keeps its form in a frame of another shape, and what belongs to it goes with it: lines end at its outline and stay where they are
/// otherwise, its icon lies in it, and its text keeps its distance from the outline. An icon that stands for a node keeps the place of the node.
#[test]
fn what_belongs_to_a_small_round_or_square_node_goes_with_it() {
    let icon = json!({"base64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==","mime_type":"image/png","alt":"Synthetic mark"});
    let edges = json!([
        {"id":"one","source":"a","target":"b"}, {"id":"two","source":"a","target":"c"}, {"id":"three","source":"c","target":"e"}, {"id":"four","source":"b","target":"e","route":"elbow"},
        {"id":"five","source":"e","target":"f","route":"elbow","source_port":"right","target_port":"bottom"},
        {"id":"six","source":"f","target":"c","source_port":"left","target_port":"right","source_offset":0.3,"target_offset":-0.25,"route":"manual","waypoints":[[720,283],[720,127.5]]},
        {"id":"beside","source":"wide","target":"f","source_port":"top","target_port":"bottom","target_offset":25.0 / 110.0},
        {"id":"bent","source":"e","target":"wide","source_port":"right","target_port":"left","route":"elbow"}
    ]);
    let looks = [
        ("round", [("ellipse", json!({})), ("ellipse", json!({})), ("rectangle", json!({})), ("diamond", json!({}))]),
        ("detail", [("rectangle", json!({"detail":"At the gate"})), ("rounded_rectangle", json!({"detail":"By hand"})), ("rectangle", json!({"detail":"Hall 2"})), ("rectangle", json!({}))]),
        ("icon", [("rectangle", json!({"icon":icon})), ("rounded_rectangle", json!({"icon":icon})), ("rectangle", json!({"icon":icon,"presentation":"icon"})), ("ellipse", json!({}))]),
    ];
    let places = [("a", "Receive", 100, 100), ("b", "Check", 100, 360), ("c", "Store", 500, 100), ("e", "Send", 500, 360), ("f", "Pay", 900, 195)];
    for (look, kinds) in looks {
        let mut nodes: Vec<Value> = places.iter().zip(kinds.iter().chain([&("ellipse", json!({}))])).map(|((id, label, x, y), (kind, more))| {
            let mut node = json!({"id":id,"label":label,"kind":kind,"x":x,"y":y,"width":110,"height":110,"font_size":14});
            node.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            node
        }).collect();
        nodes.push(json!({"id":"wide","label":"Books","kind":"rectangle","x":880,"y":400,"width":200,"height":60,"font_size":14}));
        let spec = json!({"version":1,"preset":"diagram/custom","title":"Way of the goods","data":{"kind":"diagram","graph":{"version":1,"title":"Way of the goods","show_title":false,"nodes":nodes,"edges":edges}}});
        for [width, height] in [[1152.0, 512.0], [900.0, 480.0], [1152.0, 360.0], [760.0, 460.0]] {
            let case = format!("{look} {width}x{height}");
            let mut spec = spec.clone();
            spec["layout"] = json!({"x":60,"y":150,"width":width,"height":height,"show_title":false});
            let part = execute_request(json!({"op":"create_part","id":"probe","spec":spec})).unwrap_or_else(|error| panic!("{case}: {error}"));
            assert_eq!(loose_ends(&part), Vec::<String>::new(), "{case}");
            for (edge, point, expected) in [("beside", 0, 980.0), ("beside", 1, 980.0), ("bent", 1, 745.0), ("bent", 2, 745.0), ("six", 1, 720.0), ("six", 2, 720.0)] {
                let line = children(&part).iter().find(|child| child["id"].as_str().unwrap().ends_with(&format!("-e-{edge}"))).unwrap();
                let at = line["x"].as_f64().unwrap() + line["routing"]["points"][point][0].as_f64().unwrap() * line["width"].as_f64().unwrap();
                assert!((at - expected * width / 1152.0).abs() < 0.02, "{case}: {edge} went from {} to {at}", expected * width / 1152.0);
            }
            for (index, (id, _, x, y)) in places.iter().enumerate() {
                let named = |role: &str| children(&part).iter().find(|child| child["id"].as_str().unwrap().ends_with(&format!("-{role}-{id}")));
                let shape = named("n").unwrap();
                let [left, top, wide, tall] = ["x", "y", "width", "height"].map(|field| shape[field].as_f64().unwrap());
                let center = [f64::from(*x) + 55.0, f64::from(*y) + 55.0].iter().zip([width / 1152.0, height / 512.0]).map(|(at, scale)| at * scale).collect::<Vec<_>>();
                assert!((left + wide / 2.0 - center[0]).abs() < 0.01 && (top + tall / 2.0 - center[1]).abs() < 0.01, "{case}: {id} is not in the middle of its place");
                if look == "icon" && index == 2 {
                    assert!((wide - 110.0 * width / 1152.0).abs() < 0.01 && (tall - 110.0 * height / 512.0).abs() < 0.01, "{case}: {shape}");
                    continue;
                }
                assert!((wide - tall).abs() < 0.01, "{case}: {id} lost its form: {wide} x {tall}");
                if let Some(icon) = named("ni") {
                    let [x, y, width, height] = ["x", "y", "width", "height"].map(|field| icon[field].as_f64().unwrap());
                    assert!(x >= left + 4.0 && y >= top + 4.0 && x + width <= left + wide - 4.0 && y + height <= top + tall - 4.0, "{case}: the icon of {id} is not in it");
                }
                if look == "detail" && index < 3 {
                    let [above, before] = ["top", "left"].map(|side| shape["format"]["padding"][side].as_f64().unwrap());
                    assert!(above >= tall * 0.07 && before >= wide * 0.07, "{case}: the text of {id} is {above} and {before} from the outline of {wide}");
                }
            }
        }
    }
}

/// What can be added can be exported. The text of a small circle has the room of that circle and not that of its place in the stretched diagram, and where it does
/// not fit, the edit says so.
#[test]
fn a_part_that_is_added_is_one_that_an_export_takes() {
    let catalog = execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut spec = catalog["presets"].as_array().unwrap().iter().find(|preset| preset["id"] == "flow/swimlane").unwrap()["example"].clone();
    let created = execute_request(json!({"op":"create_presentation","id":"lanes","title":"Lanes","setup":{"design_preset":"trust"}})).unwrap();
    let mut taken = 0;
    for width in [420, 480, 560, 600, 640, 760] {
        for height in [360, 420, 480] {
            spec["layout"] = json!({"x":60,"y":170,"width":width,"height":height,"show_title":false});
            match execute_request(json!({"op":"apply_operations","document":created,"expected_revision":created["revision"],"expected_hash":created["hash"],"operations":[{"op":"add_part","slide_id":"slide-1","id":"lanes","spec":spec}]})) {
                Ok(added) => { taken += 1; execute_request(json!({"op":"export_presentation","document":added["document"]})).unwrap_or_else(|error| panic!("{width}x{height}: {error}")); }
                Err(error) => assert!(error.to_string().contains("does not fit"), "{width}x{height}: {error}"),
            }
        }
    }
    assert!(taken >= 6, "only {taken} were added");
}


/// The frame of an element in its part.
fn frame(element: &Value) -> [f64; 4] { ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap()) }

/// The points of a line in its part.
fn route(line: &Value) -> Vec<[f64; 2]> {
    let [x, y, width, height] = frame(line);
    line["routing"]["points"].as_array().unwrap().iter().map(|point| [x + point[0].as_f64().unwrap() * width, y + point[1].as_f64().unwrap() * height]).collect()
}

/// How far a point is from a line.
fn away(points: &[[f64; 2]], at: [f64; 2]) -> f64 {
    points.windows(2).map(|run| {
        let way = [run[1][0] - run[0][0], run[1][1] - run[0][1]];
        let share = (((at[0] - run[0][0]) * way[0] + (at[1] - run[0][1]) * way[1]) / (way[0] * way[0] + way[1] * way[1]).max(1e-9)).clamp(0.0, 1.0);
        (run[0][0] + way[0] * share - at[0]).hypot(run[0][1] + way[1] * share - at[1])
    }).fold(f64::INFINITY, f64::min)
}

/// Two lines between two small circles that move together when the circles keep their form: each takes its number and its label along, which stays on its side.
#[test]
fn labels_and_numbers_go_with_the_lines_of_small_circles() {
    let node = |id: &str, x: i32| json!({"id":id,"label":"A","kind":"ellipse","x":x,"y":190,"width":130,"height":130,"font_size":14});
    let spec = |width: f64, height: f64| json!({"version":1,"preset":"diagram/custom","title":"Both ways","data":{"kind":"diagram","graph":{"version":1,"title":"Both ways","show_title":false,
        "nodes":[node("a", 100), node("b", 900)],
        "edges":[
            {"id":"there","source":"a","target":"b","source_port":"right","target_port":"left","source_offset":-0.35,"target_offset":-0.35,"label":"go","label_placement":{"position":0.3,"side":"above","offset":6},"badge":{"number":1,"position":0.5,"size":36}},
            {"id":"back","source":"b","target":"a","source_port":"left","target_port":"right","source_offset":0.35,"target_offset":0.35,"label":"up","label_placement":{"position":0.3,"side":"above","offset":6},"badge":{"number":2,"position":0.5,"size":36}}
        ]}},"layout":{"x":60,"y":150,"width":width,"height":height,"show_title":false}});
    let drawn = |width: f64, height: f64| execute_request(json!({"op":"create_part","id":"probe","spec":spec(width, height)})).unwrap_or_else(|error| panic!("{width}x{height}: {error}"));
    let named = |part: &Value, role: &str, id: &str| children(part).iter().find(|child| child["id"].as_str().unwrap().ends_with(&format!("-{role}-{id}"))).unwrap().clone();
    let side = |part: &Value, edge: &str| { let ([_, top, _, height], line) = (frame(&named(part, "et", edge)), route(&named(part, "e", edge))); top + height / 2.0 - line[0][1] };
    let usual = drawn(1152.0, 512.0);
    // Between two circles of half the width the lines stand closer together than in the drawing.
    for [width, height] in [[600.0, 512.0], [520.0, 460.0], [1152.0, 360.0]] {
        let part = drawn(width, height); let case = format!("{width}x{height}");
        assert_eq!(loose_ends(&part), Vec::<String>::new(), "{case}");
        for edge in ["there", "back"] {
            let line = route(&named(&part, "e", edge));
            let [x, y, wide, tall] = frame(&named(&part, "eb", edge));
            assert!(away(&line, [x + wide / 2.0, y + tall / 2.0]) < 0.05, "{case}: the number of {edge} is not on its line");
            assert_eq!(side(&part, edge) < 0.0, side(&usual, edge) < 0.0, "{case}: the label of {edge} went to the other side");
            let [x, y, wide, tall] = frame(&named(&part, "et", edge));
            for other in ["there", "back"] {
                let at = route(&named(&part, "e", other))[0][1];
                assert!(at <= y + 4.0 || at >= y + tall - 4.0, "{case}: {other} at {at} runs through the label of {edge}, {y} to {}", y + tall);
            }
            assert!(away(&line, [x + wide / 2.0, y + tall / 2.0]) <= tall / 2.0 + 12.0, "{case}: the label of {edge} stayed behind");
        }
    }
}

/// A text that has no room in a small shape that keeps its form stays in the place of the shape, where it always was, and the part is not refused for it.
#[test]
fn a_small_shape_without_room_for_its_text_is_no_reason_to_refuse_a_part() {
    let icon = json!({"base64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==","mime_type":"image/png","alt":"Synthetic mark"});
    for kind in ["rectangle", "ellipse", "cylinder"] {
        for [width, height] in [[1152.0, 200.0], [1152.0, 260.0], [420.0, 512.0]] {
            let spec = json!({"version":1,"preset":"diagram/custom","title":"Small","data":{"kind":"diagram","graph":{"version":1,"title":"Small","show_title":false,"edges":[],
                "nodes":[{"id":"a","label":"Payment","kind":kind,"x":100,"y":100,"width":116,"height":116,"font_size":16,"icon":icon}]}},"layout":{"x":60,"y":150,"width":width,"height":height,"show_title":false}});
            let part = execute_request(json!({"op":"create_part","id":"probe","spec":spec})).unwrap_or_else(|error| panic!("{kind} {width}x{height}: {error}"));
            let named = |role: &str| children(&part).iter().find(|child| child["id"].as_str().unwrap().ends_with(&format!("-{role}-a"))).unwrap();
            let ([_, _, wide, tall], [_, _, across, down]) = (frame(named("n")), frame(named("ni")));
            assert!((wide - tall).abs() < 0.01 && across > 0.0 && (across - down).abs() < 0.01, "{kind} {width}x{height}: {wide} x {tall}, {across} x {down}");
        }
    }
}

/// The number of a line stands on it by design, also in a frame that has another shape than the drawing.
#[test]
fn preflight_does_not_take_the_number_of_a_line_for_an_overlap_in_a_stretched_diagram() {
    let node = |id: &str, x: i32| json!({"id":id,"label":"A","kind":"ellipse","x":x,"y":190,"width":120,"height":120,"font_size":14});
    let created = execute_request(json!({"op":"create_presentation","id":"way","title":"Way","setup":{"design_preset":"trust"}})).unwrap();
    // The first number is drawn with 24 px, the second one with 15 px, which is smaller than what counts as a badge elsewhere.
    for (size, font) in [(40, 14), (25, 9)] {
        let spec = json!({"version":1,"preset":"diagram/custom","title":"One way","data":{"kind":"diagram","graph":{"version":1,"title":"One way","show_title":false,"nodes":[node("a", 100), node("b", 900)],
            "edges":[{"id":"there","source":"a","target":"b","source_port":"right","target_port":"left","badge":{"number":1,"position":0.4,"size":size,"font_size":font}}]}},"layout":{"x":60,"y":150,"width":700,"height":500,"show_title":false}});
        let added = execute_request(json!({"op":"apply_operations","document":created,"expected_revision":created["revision"],"expected_hash":created["hash"],"operations":[{"op":"add_part","slide_id":"slide-1","id":"way","spec":spec}]})).unwrap_or_else(|error| panic!("{size}: {error}"));
        let report = execute_request(json!({"op":"preflight_presentation","document":added["document"]})).unwrap();
        assert!(report["findings"].as_array().unwrap().iter().all(|finding| !["CONNECTOR_BADGE_OVERLAP", "CONNECTOR_LABEL_INTERFERENCE"].contains(&finding["code"].as_str().unwrap())), "{size}: {}", report["findings"]);
    }
}
