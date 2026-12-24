use aislide_core::{execute_request, guided::GuidedInput, proposal::{self, Brief, Selection}};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn brief(value: Value) -> Brief { serde_json::from_value(value).unwrap() }

fn explanation() -> Value {
    json!({"version": 1, "instruction": "新入社員向けに、社内の認証基盤の仕組みを20分で説明する資料を作って", "language": "ja", "goal": "explanation",
        "audience": "新入社員。認証の基礎知識はない", "delivery": "live", "minutes": 20, "points": [
            {"id": "flow", "label": "サインインの流れ", "relation": "sequence", "items": 5, "evidence": "source"},
            {"id": "parts", "label": "認証基盤の構成要素", "relation": "architecture", "evidence": "source"},
            {"id": "mfa", "label": "多要素認証の種類", "relation": "comparison", "items": 3},
            {"id": "numbers", "label": "月ごとのサインイン失敗件数", "relation": "trend", "items": 12},
            {"id": "screen", "label": "初回設定の画面", "relation": "image"},
            {"id": "faq", "label": "よくある質問"}
        ]})
}

fn decision() -> Value {
    json!({"version": 1, "instruction": "Ask the board to approve moving the data platform to the managed service", "language": "en", "goal": "decision",
        "audience": "Board members", "purpose": "Approve the migration budget", "delivery": "read_alone", "points": [
            {"id": "cost", "label": "Three-year cost of each option", "relation": "magnitude", "items": 3, "evidence": "source", "quantities": true},
            {"id": "options", "label": "Stay, migrate or rebuild", "relation": "comparison", "items": 3, "evidence": "assumption"},
            {"id": "share", "label": "Where the spend goes today", "relation": "composition", "items": 5, "evidence": "source", "quantities": true},
            {"id": "risk", "label": "Migration risks", "relation": "risks", "items": 6, "evidence": "unknown"}
        ]})
}

fn propose(value: Value) -> Value { serde_json::to_value(proposal::propose(&brief(value)).unwrap()).unwrap() }

fn outline<'a>(proposal: &'a Value, id: &str) -> &'a Value {
    proposal["outlines"].as_array().unwrap().iter().find(|outline| outline["id"] == id).unwrap_or_else(|| panic!("outline {id}"))
}

fn point<'a>(proposal: &'a Value, id: &str) -> &'a Value {
    proposal["points"].as_array().unwrap().iter().find(|point| point["id"] == id).unwrap_or_else(|| panic!("point {id}"))
}

/// The slides of an outline as `slot` for a suggested slide and `point:<id>` for a point.
fn sequence(outline: &Value) -> Vec<String> {
    outline["slides"].as_array().unwrap().iter().map(|slide| slide["point_id"].as_str().map_or_else(|| slide["slot"].as_str().unwrap().to_owned(), |id| format!("point:{id}"))).collect()
}

fn selection(value: Value) -> Selection { serde_json::from_value(value).unwrap() }

#[test]
fn every_proposed_preset_exists_in_the_part_catalog() {
    let catalog = aislide_core::parts::catalog();
    let known: BTreeSet<&str> = ["presets", "related"].iter().flat_map(|list| catalog[*list].as_array().unwrap()).map(|entry| entry["id"].as_str().unwrap()).collect();
    let proposed = proposal::proposed_presets();
    assert!(proposed.len() >= 30, "the tables cover lists, diagrams, charts, figures and images");
    let retired: BTreeSet<&str> = catalog["presets"].as_array().unwrap().iter().filter(|entry| entry["deprecated"] == true).map(|entry| entry["id"].as_str().unwrap()).collect();
    for preset in proposed { assert!(known.contains(preset) && !retired.contains(preset), "{preset} is not a preset that part_catalog offers"); }
}

/// The part catalog example of `preset` holding `count` of the things that the proposal counts for it: the example's own entries
/// repeated, each with its own label and ID, and the lists that depend on them adjusted.
fn example_holding(catalog: &Value, preset: &str, count: usize) -> Value {
    let mut spec = ["presets", "related"].iter().flat_map(|list| catalog[*list].as_array().unwrap()).find(|entry| entry["id"] == preset)
        .unwrap_or_else(|| panic!("{preset} is not a preset of part_catalog"))["example"].clone();
    let repeat = |list: &Value| -> Value {
        let list = list.as_array().unwrap();
        (0..count).map(|index| {
            let mut entry = list[index % list.len()].clone();
            if let Some(label) = entry.get("label").and_then(Value::as_str).map(str::to_owned) { entry["label"] = json!(format!("{label} {}", index + 1)); }
            for (field, prefix) in [("id", "e"), ("period", "P")] { if entry.get(field).is_some() { entry[field] = json!(format!("{prefix}{}", index + 1)); } }
            entry
        }).collect()
    };
    let numbered = |prefix: &str| -> Value { (1..=count).map(|index| json!(format!("{prefix} {index}"))).collect() };
    let data = &mut spec["data"];
    let kind = data["kind"].as_str().unwrap().to_owned();
    match kind.as_str() {
        "chart" => {
            data["categories"] = numbered("Category");
            for series in data["series"].as_array_mut().unwrap() { series["values"] = json!((0..count).map(|index| 10 + index).collect::<Vec<_>>()); }
        }
        "tree" => data["nodes"] = (0..count).map(|index| if index == 0 { json!({"id": "n0", "label": "Root"}) }
            else { json!({"id": format!("n{index}"), "label": format!("Node {index}"), "parent": format!("n{}", (index - 1) / 3)}) }).collect(),
        "matrix" => {
            let rows = data["rows"].as_array().unwrap().len();
            data["columns"] = numbered("Option");
            data["cells"] = json!(vec![vec!["Text"; count]; rows]);
        }
        "comparison_panels" => for panel in data["panels"].as_array_mut().unwrap() { panel["items"] = repeat(&panel["items"]); },
        // What it counts are the option and its other side, which it always draws.
        "pros_cons" => {}
        "checks" => {
            data["columns"] = (1..=count).map(|index| json!({"label": format!("Option {index}")})).collect();
            for row in data["rows"].as_array_mut().unwrap() { row["cells"] = json!(vec!["yes"; count]); }
        }
        "org_chart" => data["nodes"] = (0..count).map(|index| if index == 0 { json!({"id": "n0", "name": "Lead"}) }
            else { json!({"id": format!("n{index}"), "name": format!("Unit {index}"), "parent": format!("n{}", (index - 1) / 3)}) }).collect(),
        // Explicit columns keep the steps within the seven columns that a swimlane draws.
        "swimlane" => {
            let lanes = data["lanes"].as_array().unwrap().len();
            data["steps"] = (0..count).map(|index| json!({"id": format!("s{index}"), "label": format!("Step {}", index + 1), "lane": index % lanes, "column": index / lanes})).collect();
            data["flows"] = (1..count).map(|index| json!({"from": format!("s{}", index - 1), "to": format!("s{index}")})).collect();
        }
        kind => {
            let field = match kind {
                "items" | "agenda" | "fact_columns" | "icon_columns" | "image_columns" | "checklist" | "quadrant" => "items",
                "milestones" => "events", "stack" => "layers",
                "icon_rows" | "shift_rows" | "harvey_matrix" => "rows",
                "open_steps" | "rail_steps" | "step_cards" => "steps",
                "timeline" | "raci" | "schedule" => "tasks",
                "kpi_cards" => "cards", "roadmap" => "phases", "fishbone" => "categories", "groups" => "groups", "risk_matrix" => "risks",
                "screenshot_callouts" => "callouts", "architecture" => "elements",
                other => panic!("{preset}: no counted list for data kind {other}"),
            };
            let list = data[field].clone();
            data[field] = repeat(&list);
            match kind {
                // One event stands out at most.
                "milestones" => for (index, event) in data["events"].as_array_mut().unwrap().iter_mut().enumerate() {
                    event["date"] = json!(format!("2027-{:02}-01", index + 1));
                    event.as_object_mut().unwrap().remove("emphasis");
                },
                // Two items in one place are refused.
                "quadrant" => for (index, item) in data["items"].as_array_mut().unwrap().iter_mut().enumerate() {
                    item["x"] = json!(0.1 + 0.2 * (index % 4) as f64);
                    item["y"] = json!(0.25 + 0.5 * (index / 4) as f64);
                },
                // Tasks under one heading stand together.
                "schedule" => for task in data["tasks"].as_array_mut().unwrap() { task.as_object_mut().unwrap().remove("group"); },
                // One relation between the first two elements, so that no relation runs through another box.
                "architecture" => data["relations"] = json!([{"from": "e1", "to": "e2", "label": "Uses"}]),
                // A cell of the risk matrix holds at most four risks.
                "risk_matrix" => for (index, risk) in data["risks"].as_array_mut().unwrap().iter_mut().enumerate() {
                    risk["likelihood"] = json!(index % 5 + 1);
                    risk["impact"] = json!(index / 5 % 5 + 1);
                },
                "screenshot_callouts" => for (index, callout) in data["callouts"].as_array_mut().unwrap().iter_mut().enumerate() {
                    callout["x"] = json!(0.1 + 0.15 * index as f64);
                    callout["y"] = json!(0.15 + 0.13 * index as f64);
                },
                _ => {}
            }
        }
    }
    spec
}

/// A plan sizes a slide by the range of its visual, so the part must draw both ends of every range a proposal states.
#[test]
fn every_proposed_preset_draws_both_ends_of_its_range() {
    let catalog = aislide_core::parts::catalog();
    let ranges = proposal::proposed_ranges();
    assert!(ranges.len() >= 30, "the tables state a range for lists, diagrams, charts, figures and images");
    for (preset, low, high) in ranges {
        for count in [low, high] {
            if let Err(error) = execute_request(json!({"op": "create_part", "id": "range", "spec": example_holding(&catalog, preset, count)})) {
                panic!("{preset} is proposed for {low}-{high} items, but the part does not draw {count}: {error}");
            }
        }
    }
}

#[test]
fn a_brief_without_a_goal_asks_before_it_proposes_outlines() {
    let proposal = propose(json!({"version": 1, "instruction": "ゼロトラストについての資料を作って", "language": "ja",
        "points": [{"id": "why", "label": "なぜ必要か", "relation": "cause", "items": 3}]}));
    assert_eq!(proposal["status"], "needs_input");
    assert!(proposal["outlines"].as_array().unwrap().is_empty());
    assert!(proposal.get("profile").is_none());
    let goal = &proposal["questions"][0];
    assert_eq!((goal["id"].as_str(), goal["for"].as_str(), goal["blocking"].as_bool()), (Some("goal"), Some("author"), Some(true)));
    assert_eq!(goal["options"].as_array().unwrap().iter().map(|option| option["value"].as_str().unwrap()).collect::<Vec<_>>(), ["decision", "explanation", "training", "status", "talk"]);
    assert!(proposal["questions"].as_array().unwrap().iter().skip(1).all(|question| question["blocking"] == false));
    // The points are described even while the goal is open.
    assert_eq!(point(&proposal, "why")["visual"]["primary"]["preset"], "tree/fishbone");
    assert_eq!((proposal["model_inference"].as_bool(), proposal["classification_verified"].as_bool(), proposal["facts_verified"].as_bool()), (Some(false), Some(false), Some(false)));
}

#[test]
fn a_brief_without_points_gets_placeholder_outlines_that_cannot_be_accepted() {
    let value = json!({"version": 1, "instruction": "ゼロトラストについての資料を作って", "language": "ja", "goal": "explanation"});
    let proposal = propose(value.clone());
    assert_eq!(proposal["status"], "ready_for_choice");
    assert!(proposal["questions"].as_array().unwrap().iter().any(|question| question["id"] == "points" && question["for"] == "author"));
    for outline in proposal["outlines"].as_array().unwrap() {
        assert_eq!(outline["slides"].as_array().unwrap().iter().filter(|slide| slide["origin"] == "placeholder").count(), 1);
        assert!(outline.get("under_length_by").is_none());
    }
    let error = proposal::accept(&brief(value), &selection(json!({"outline_id": "overview-first", "confirmed_by_user": true}))).unwrap_err().to_string();
    assert!(error.contains("no points yet"), "{error}");
}

#[test]
fn outlines_describe_each_point_once_and_place_the_points_differently() {
    let proposal = propose(explanation());
    assert_eq!(proposal["status"], "ready_for_choice");
    assert_eq!(proposal["profile"]["id"], "technical-explainer");
    assert_eq!(proposal["points"].as_array().unwrap().len(), 6);
    let ids: Vec<_> = proposal["outlines"].as_array().unwrap().iter().map(|outline| outline["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["overview-first", "problem-first", "walkthrough"], "the recommended outline comes first");
    assert_eq!(proposal["outlines"].as_array().unwrap().iter().filter(|outline| outline["recommended"] == true).count(), 1);
    assert!(!outline(&proposal, "overview-first")["recommended_because"].as_str().unwrap().is_empty());
    // A slot takes the point that already covers it, so the outlines do not suggest a slide the brief has.
    assert_eq!(sequence(outline(&proposal, "overview-first")), ["orientation", "point:parts", "point:flow", "point:mfa", "point:numbers", "point:screen", "point:faq", "limits", "summary"]);
    assert_eq!(sequence(outline(&proposal, "walkthrough")), ["orientation", "point:flow", "point:parts", "point:mfa", "point:numbers", "point:screen", "point:faq", "pitfalls", "summary"]);
    assert_eq!(sequence(outline(&proposal, "problem-first")), ["problem", "approach", "point:flow", "point:parts", "point:numbers", "point:screen", "point:faq", "point:mfa", "summary"]);
    let overview = &outline(&proposal, "overview-first")["slides"][1];
    assert_eq!((overview["slot"].as_str(), overview["role"].as_str(), overview["section"].as_str()), (Some("overview"), Some("overview"), Some("全体像")));
    assert!(!overview["information"].as_array().unwrap().is_empty(), "a point placed in a slot also gets what the slot asks for");
    // Every suggested slide is described once, and every outline slide refers to a point or to one of them.
    let suggested: Vec<_> = proposal["suggested"].as_array().unwrap().iter().map(|slide| slide["slot"].as_str().unwrap()).collect();
    assert_eq!(suggested.iter().collect::<BTreeSet<_>>().len(), suggested.len());
    for outline in proposal["outlines"].as_array().unwrap() {
        for (index, slide) in outline["slides"].as_array().unwrap().iter().enumerate() {
            assert_eq!(slide["id"], format!("s{}", index + 1));
            if slide["origin"] == "suggested" { assert!(suggested.contains(&slide["slot"].as_str().unwrap())); } else { point(&proposal, slide["point_id"].as_str().unwrap()); }
        }
    }
    assert_eq!(proposal["budget"]["basis"], "minutes_rule_of_thumb");
    assert_eq!(proposal["budget"]["range"], json!([7, 20]));
}

#[test]
fn keep_order_moves_no_point_and_a_slot_is_taken_only_where_it_stands() {
    let mut value = explanation();
    value["keep_order"] = json!(true);
    let proposal = propose(value);
    for outline in proposal["outlines"].as_array().unwrap() {
        let points: Vec<_> = sequence(outline).into_iter().filter(|entry| entry.starts_with("point:")).collect();
        assert_eq!(points, ["point:flow", "point:parts", "point:mfa", "point:numbers", "point:screen", "point:faq"], "{}", outline["id"]);
    }
    // The first point is the route, so it stands where the walkthrough shows one and takes that slot.
    let walkthrough = outline(&proposal, "walkthrough");
    assert_eq!(sequence(walkthrough), ["orientation", "point:flow", "point:parts", "point:mfa", "point:numbers", "point:screen", "point:faq", "pitfalls", "summary"]);
    assert_eq!((walkthrough["slides"][1]["slot"].as_str(), walkthrough["slides"][1]["section"].as_str()), (Some("flow"), Some("全体の流れ")));
    // The components come second, so "overview first" still opens with an overview of its own and names the point it overlaps.
    let overview = outline(&proposal, "overview-first");
    assert_eq!(sequence(overview), ["orientation", "overview", "point:flow", "point:parts", "point:mfa", "point:numbers", "point:screen", "point:faq", "limits", "summary"]);
    assert_eq!((overview["slides"][1]["origin"].as_str(), overview["slides"][1]["overlaps_point"].as_str(), overview["slides"][1]["optional"].as_bool()), (Some("suggested"), Some("parts"), Some(true)));
    assert!(overview["slides"].as_array().unwrap().iter().all(|slide| slide["origin"] != "point" || slide.get("slot").is_none()));
    // A comparison in the middle does not stand where "problem first" compares the alternatives.
    let problem = outline(&proposal, "problem-first");
    let alternatives = problem["slides"].as_array().unwrap().iter().find(|slide| slide["slot"] == "alternatives").unwrap();
    assert_eq!((alternatives["origin"].as_str(), alternatives["overlaps_point"].as_str()), (Some("suggested"), Some("mfa")));
    assert_eq!((problem["slides"][1]["slot"].as_str(), problem["slides"][1].get("overlaps_point")), (Some("approach"), None), "no point is a change");
    // Without the order kept the point moves into the slot, so no added slide overlaps a point.
    let moved = propose(explanation());
    assert!(moved["outlines"].as_array().unwrap().iter().flat_map(|outline| outline["slides"].as_array().unwrap()).all(|slide| slide.get("overlaps_point").is_none()));

    // The last point takes a closing slot where it stands.
    let mut value = explanation();
    value["keep_order"] = json!(true);
    value["points"].as_array_mut().unwrap().push(json!({"id": "others", "label": "他の方式との違い", "relation": "comparison", "items": 3, "evidence": "source"}));
    let proposal = propose(value);
    let problem = outline(&proposal, "problem-first");
    assert_eq!(sequence(problem).iter().rev().take(2).map(String::as_str).collect::<Vec<_>>(), ["summary", "point:others"]);
    let last = problem["slides"].as_array().unwrap().iter().find(|slide| slide["point_id"] == "others").unwrap();
    assert_eq!((last["slot"].as_str(), last["role"].as_str(), last["section"].as_str()), (Some("alternatives"), Some("comparison"), Some("他の方法との比較")));
}

#[test]
fn charts_and_images_wait_for_the_material() {
    let proposal = propose(explanation());
    let trend = &point(&proposal, "numbers")["visual"];
    assert_eq!(trend["primary"]["kind"], "text");
    assert!(trend.get("split").is_none(), "twelve data points are not twelve rows to split");
    assert_eq!(trend["withheld"].as_array().unwrap().iter().map(|entry| entry["preset"].as_str().unwrap()).collect::<Vec<_>>(), ["line-graph/balanced", "vertical-bar-graph/balanced"]);
    assert!(point(&proposal, "numbers")["information"].as_array().unwrap().iter().any(|need| need["status"] == "missing"));
    let screen = &point(&proposal, "screen")["visual"];
    assert_eq!(screen["primary"]["preset"], "list/rows");
    assert_eq!(screen["withheld"][0]["preset"], "list-enumeration/screenshot-callouts");
    let questions: Vec<_> = proposal["questions"].as_array().unwrap().iter().map(|question| (question["id"].as_str().unwrap(), question["for"].as_str().unwrap(), question["point_ids"].clone())).collect();
    assert_eq!(questions, [
        ("relation", "author", json!(["faq"])), ("quantities", "user", json!(["numbers"])), ("image", "user", json!(["screen"])),
        ("evidence", "user", json!(["mfa", "numbers", "screen", "faq"])), ("purpose", "user", Value::Null),
    ]);
    assert!(proposal["questions"][3]["question"].as_str().unwrap().contains("「多要素認証の種類」「月ごとのサインイン失敗件数」"));

    let mut value = explanation();
    value["points"][3]["quantities"] = json!(true);
    value["points"][4]["image"] = json!(true);
    let proposal = propose(value);
    let trend = &point(&proposal, "numbers")["visual"];
    assert_eq!(trend["primary"]["preset"], "line-graph/balanced");
    assert_eq!(trend["alternatives"][0]["preset"], "vertical-bar-graph/balanced");
    assert!(trend["alternatives"][0].get("needs").is_none(), "alternatives are listed without their content needs");
    assert!(trend.get("withheld").is_none());
    assert_eq!(point(&proposal, "screen")["visual"]["primary"]["preset"], "list-enumeration/screenshot-callouts");
    assert!(!proposal["questions"].as_array().unwrap().iter().any(|question| question["id"] == "quantities" || question["id"] == "image"));
}

#[test]
fn exclusions_remove_candidates_and_never_add_one() {
    let lists = ["list/rows", "list/balanced", "list-horizontal/columns", "list-enumeration/grid", "list/agenda"];
    let mut value = explanation();
    value["exclusions"] = json!({"visuals": true});
    let proposal = propose(value);
    for entry in proposal["points"].as_array().unwrap().iter().chain(proposal["suggested"].as_array().unwrap()) {
        let Some(visual) = entry.get("visual") else { continue };
        for candidate in std::iter::once(&visual["primary"]).chain(visual["alternatives"].as_array().into_iter().flatten()) {
            assert!(candidate["kind"] == "text" || lists.contains(&candidate["preset"].as_str().unwrap()), "{candidate}");
        }
    }
    assert_eq!(point(&proposal, "flow")["visual"]["primary"]["preset"], "list/balanced");
    assert_eq!(point(&proposal, "parts")["visual"]["primary"]["preset"], "list/rows");

    let mut value = explanation();
    value["exclusions"] = json!({"diagrams": true, "icons": true});
    value["points"][5] = json!({"id": "risks", "label": "運用上のリスク", "relation": "risks", "items": 3});
    let proposal = propose(value);
    assert_eq!(point(&proposal, "flow")["visual"]["primary"]["preset"], "list/balanced");
    let risks = &point(&proposal, "risks")["visual"];
    assert_eq!(risks["primary"]["preset"], "list/rows");
    assert!(risks["withheld"].as_array().unwrap().iter().any(|entry| entry["preset"] == "list/icon-rows"));
    assert!(!serde_json::to_string(&proposal["points"]).unwrap().contains("\"preset\":\"list-horizontal/icon-columns\",\"name\"") || point(&proposal, "risks")["visual"]["primary"]["preset"] != "list-horizontal/icon-columns");

    // A brief that shows no image asks for none: the slide describes the screen in text, and no open item waits for an image.
    for exclusions in [json!({"images": true}), json!({"visuals": true})] {
        let mut value = explanation();
        value["exclusions"] = exclusions.clone();
        let proposal = propose(value.clone());
        let screen = point(&proposal, "screen");
        assert_eq!(screen["visual"]["primary"]["preset"], "list/rows", "{exclusions}");
        assert!(screen["information"].as_array().unwrap().iter().all(|need| need["status"] != "missing"), "{exclusions}: {screen}");
        assert!(proposal["questions"].as_array().unwrap().iter().all(|question| question["id"] != "image"), "{exclusions}");
        let plan = serde_json::to_value(proposal::accept(&brief(value), &selection(json!({"outline_id": "overview-first", "visuals": {"s7": "text"}, "confirmed_by_user": true}))).unwrap()).unwrap();
        let slide = plan["slides"].as_array().unwrap().iter().find(|slide| slide["point_id"] == "screen").unwrap()["id"].clone();
        assert!(plan["open_items"].as_array().unwrap().iter().all(|item| item["scope"] != slide || item["status"] != "missing"), "{exclusions}: {}", plan["open_items"]);
    }
}

#[test]
fn a_point_that_exceeds_one_slide_leads_with_the_fewest_slides_and_is_not_planned_undivided() {
    let value = json!({"version": 1, "instruction": "申請手順の研修資料", "language": "ja", "goal": "training", "points": [
        {"id": "steps", "label": "申請の手順", "relation": "sequence", "items": 12, "evidence": "source"},
        {"id": "roles", "label": "承認者の役割", "relation": "roles", "items": 4, "evidence": "source"}
    ]});
    let proposal = propose(value.clone());
    let steps = &point(&proposal, "steps")["visual"];
    // Numbered rows hold eight, so two slides are enough; the diagrams of five and of four stages would need three.
    assert_eq!((steps["primary"]["preset"].as_str(), steps["split"].as_u64()), (Some("list/balanced"), Some(2)));
    assert!(steps["note"].as_str().unwrap().contains("12件"));
    assert!(steps.get("alternatives").is_none(), "nothing else holds twelve steps on one slide either");
    assert_eq!(steps["withheld"].as_array().unwrap().iter().map(|entry| entry["preset"].as_str().unwrap()).collect::<Vec<_>>(), ["flow/open-steps", "vertical-flow/rail", "flow/cards"]);
    assert_eq!(steps["withheld"][0]["reason"], "12件は1枚に収まる数（2〜5件）を超える。使う場合は3枚に分けるか、項目を絞る");
    assert!(point(&proposal, "roles")["visual"].get("split").is_none());
    assert_eq!(point(&proposal, "steps")["role"], "instruction");
    let split = proposal["questions"].as_array().unwrap().iter().find(|question| question["id"] == "split").unwrap();
    assert_eq!(split["point_ids"], json!(["steps"]));

    // A plan slide is one slide: the point is divided or reduced first, or the user chooses a text-led page.
    assert_eq!(outline(&proposal, "goal-first")["slides"][2]["point_id"], "steps");
    let brief = brief(value);
    let accept = |visuals: Value| proposal::accept(&brief, &selection(json!({"outline_id": "goal-first", "visuals": visuals, "confirmed_by_user": true})));
    let error = accept(json!({})).unwrap_err().to_string();
    assert!(error.contains("slide \"s3\" presents point \"steps\", whose 12 items exceed what one slide holds with \"list/balanced\" (2-8). Divide the point into 2 points in the brief or reduce its items"), "{error}");
    let error = accept(json!({"s3": "list/balanced"})).unwrap_err().to_string();
    assert!(error.contains("It holds 2-8 items on one slide, and point \"steps\" has 12"), "{error}");
    assert_eq!(accept(json!({"s3": "text"})).unwrap().slides[2].visual.kind, "text");
}

#[test]
fn a_visual_that_does_not_hold_the_items_is_held_back_with_the_count() {
    let proposal = propose(json!({"version": 1, "instruction": "x", "language": "en", "goal": "explanation", "points": [
        {"id": "options", "label": "Three ways to sign in", "relation": "comparison", "items": 3, "evidence": "source"},
        {"id": "rename", "label": "The renamed setting", "relation": "change", "items": 1, "evidence": "source"},
        {"id": "one", "label": "The one rule", "relation": "peers", "items": 1, "evidence": "source"}
    ]}));
    // Two panels hold two options, so the table that holds three leads and the panels are listed with the count.
    let options = &point(&proposal, "options")["visual"];
    assert_eq!(options["primary"]["preset"], "matrix/labeled");
    assert_eq!(options["alternatives"].as_array().unwrap().iter().map(|candidate| candidate["preset"].as_str().unwrap()).collect::<Vec<_>>(), ["matrix/checks", "matrix/harvey-balls"]);
    assert_eq!(options["withheld"], json!([
        {"preset": "contrast/panels", "name": "Two paired panels", "reason": "3 items exceed what one slide holds (2); using it means splitting the point across 2 slides or reducing the items"},
        {"preset": "contrast/pros-cons", "name": "Pros and cons", "reason": "3 items exceed what one slide holds (1-2); using it means splitting the point across 2 slides or reducing the items"}
    ]));
    assert!(options.get("split").is_none());
    // From-to rows show at least two changes.
    let rename = &point(&proposal, "rename")["visual"];
    assert_eq!(rename["primary"]["preset"], "contrast/panels");
    assert_eq!(rename["withheld"][0], json!({"preset": "before-after/shift", "name": "From-to rows", "reason": "It shows 2-5 items and the point has 1"}));
    // Nothing shows a single item, so the page is text-led and says why.
    let one = &point(&proposal, "one")["visual"];
    assert_eq!((one["primary"]["kind"].as_str(), one["withheld"].as_array().unwrap().len(), one.get("split")), (Some("text"), 3, None));
    assert!(one["note"].as_str().unwrap().contains("No visual fits"));
}

#[test]
fn the_requested_length_drops_suggested_slides_first_and_reports_the_rest() {
    let mut value = explanation();
    value["slide_count"] = json!(7);
    let proposal = propose(value);
    assert_eq!(proposal["budget"], json!({"basis": "slide_count", "target": 7, "guided_slide_limit": 32, "note": "指定された枚数に合わせる"}));
    let recommended = outline(&proposal, "overview-first");
    assert_eq!(sequence(recommended), ["point:parts", "point:flow", "point:mfa", "point:numbers", "point:screen", "point:faq", "summary"]);
    assert_eq!(recommended["left_out_for_length"].as_array().unwrap().iter().map(|entry| entry["slot"].as_str().unwrap()).collect::<Vec<_>>(), ["limits", "orientation"]);
    assert!(recommended.get("over_length_by").is_none());
    // Slides that no outline keeps are not described.
    assert!(!proposal["suggested"].as_array().unwrap().iter().any(|slide| slide["slot"] == "limits"));

    let mut value = explanation();
    value["slide_count"] = json!(4);
    let proposal = propose(value);
    assert_eq!(outline(&proposal, "overview-first")["over_length_by"], 2);
    assert_eq!(sequence(outline(&proposal, "overview-first")).len(), 6, "points are never dropped");
    assert!(proposal["questions"].as_array().unwrap().iter().any(|question| question["id"] == "length:over"));

    let mut value = explanation();
    value["slide_count"] = json!(20);
    let proposal = propose(value);
    assert_eq!(outline(&proposal, "overview-first")["under_length_by"], 11);
    assert!(proposal["questions"].as_array().unwrap().iter().any(|question| question["id"] == "length:under"));

    let mut value = explanation();
    value["slide_count"] = json!(1);
    value["points"] = json!([{"id": "only", "label": "要点", "relation": "peers", "items": 3, "evidence": "source"}]);
    let proposal = propose(value);
    assert_eq!(proposal["outlines"].as_array().unwrap().len(), 1, "one slide leaves nothing to tell outlines apart");
    assert_eq!(sequence(&proposal["outlines"][0]), ["point:only"]);
}

#[test]
fn minutes_set_the_length_only_when_a_speaker_presents() {
    // Minutes without a delivery are read as speaking time, and the note says so.
    let mut value = explanation();
    value.as_object_mut().unwrap().remove("delivery");
    let proposal = propose(value);
    assert_eq!((proposal["budget"]["basis"].as_str(), proposal["budget"]["range"].clone()), (Some("minutes_rule_of_thumb"), json!([7, 20])));
    assert!(proposal["budget"]["note"].as_str().unwrap().contains("使い方の指定がない"));
    assert!(!proposal["questions"].as_array().unwrap().iter().any(|question| question["id"] == "length"));

    // A deck that is read alone has no speaking time: the minutes are not converted, and the length is asked.
    let mut value = explanation();
    value["delivery"] = json!("read_alone");
    let proposal = propose(value);
    assert_eq!((proposal["budget"]["basis"].as_str(), proposal["budget"].get("range"), proposal["budget"].get("target")), (Some("content"), None, None));
    assert!(proposal["budget"]["note"].as_str().unwrap().contains("20分の指定は枚数に換算していない"));
    let length = proposal["questions"].as_array().unwrap().iter().find(|question| question["id"] == "length").unwrap();
    assert!(length["question"].as_str().unwrap().contains("20分という時間は枚数に換算していません"), "{length}");
    for outline in proposal["outlines"].as_array().unwrap() { assert!(outline.get("over_length_by").is_none() && outline.get("under_length_by").is_none()); }

    // Three minutes of speaking do not carry six points, and an hour expects more slides than they fill.
    let mut value = explanation();
    value["minutes"] = json!(3);
    let proposal = propose(value);
    assert_eq!(outline(&proposal, "overview-first")["over_length_by"], 3);
    let over = proposal["questions"].as_array().unwrap().iter().find(|question| question["id"] == "length:over").unwrap();
    assert!(over["question"].as_str().unwrap().contains("話す時間（3分）から見積もった目安（1〜3枚）"), "{over}");
    let mut value = explanation();
    value["minutes"] = json!(60);
    let proposal = propose(value);
    assert_eq!(outline(&proposal, "overview-first")["under_length_by"], 11);
    let under = proposal["questions"].as_array().unwrap().iter().find(|question| question["id"] == "length:under").unwrap();
    assert!(under["question"].as_str().unwrap().contains("話す時間（60分）から見積もった目安（20〜60枚）"), "{under}");
}

#[test]
fn a_decision_deck_keeps_its_tables_and_compares_without_pies() {
    let proposal = propose(decision());
    assert_eq!(proposal["profile"], json!({"id": "consulting-decision", "exact": true, "reason": "A deck that asks for decisions opens and closes with the decision tables"}));
    let recommended = &proposal["outlines"][0];
    assert_eq!(recommended["id"], "options-first");
    assert_eq!(sequence(recommended), ["decision-summary", "point:options", "point:cost", "point:share", "point:risk", "decision-close"]);
    for index in [0, 5] { assert_eq!(recommended["slides"][index]["optional"], false); }
    let tables: Vec<_> = proposal["suggested"].as_array().unwrap().iter().map(|slide| (slide["slot"].as_str().unwrap(), slide["visual"]["primary"]["kind"].as_str().unwrap(), slide["visual"]["primary"]["preset"].as_str().unwrap())).collect();
    assert_eq!(tables, [("decision-summary", "template", "C02"), ("decision-close", "template", "C03")]);
    let share = &point(&proposal, "share")["visual"];
    assert_eq!(share["primary"]["preset"], "horizontal-bar-graph/balanced");
    assert_eq!(share["withheld"][0]["preset"], "pie-chart/balanced");
    assert!(proposal["questions"].as_array().unwrap().iter().any(|question| question["id"] == "decisions"));
    let unknown = proposal["questions"].as_array().unwrap().iter().find(|question| question["id"] == "evidence:unknown").unwrap();
    assert_eq!(unknown["point_ids"], json!(["risk"]));
    assert!(unknown["question"].as_str().unwrap().ends_with("\"Migration risks\"?"));

    // The same composition may be a doughnut outside a decision deck.
    let mut value = decision();
    value["goal"] = json!("status");
    assert_eq!(point(&propose(value), "share")["visual"]["primary"]["preset"], "pie-chart/balanced");

    let mut value = decision();
    value["slide_count"] = json!(3);
    let short = propose(value);
    assert_eq!(sequence(&short["outlines"][0]).first().map(String::as_str), Some("decision-summary"));
    assert_eq!(sequence(&short["outlines"][0]).last().map(String::as_str), Some("decision-close"));
    assert_eq!(short["outlines"][0]["over_length_by"], 3);

    // One requested slide does not take the tables from a deck with several points: the outline is reported as too long.
    let mut value = decision();
    value["slide_count"] = json!(1);
    let one = propose(value);
    assert_eq!(one["outlines"].as_array().unwrap().len(), 2);
    assert_eq!(sequence(&one["outlines"][0]), ["decision-summary", "point:options", "point:cost", "point:share", "point:risk", "decision-close"]);
    assert_eq!(one["outlines"][0]["over_length_by"], 5);
    assert!(one["questions"].as_array().unwrap().iter().any(|question| question["id"] == "decisions"));
    assert!(one["questions"].as_array().unwrap().iter().any(|question| question["id"] == "length:over"));
    // One slide for one point is that point alone, and no table of decisions is asked for.
    let mut value = decision();
    value["slide_count"] = json!(1);
    value["points"].as_array_mut().unwrap().truncate(1);
    let single = propose(value);
    assert_eq!(single["outlines"].as_array().unwrap().iter().map(sequence).collect::<Vec<_>>(), [["point:cost"]]);
    assert!(!single["questions"].as_array().unwrap().iter().any(|question| question["id"] == "decisions"));
}

#[test]
fn each_goal_names_a_profile_and_recommends_one_of_its_outlines() {
    for (goal, profile, exact) in [("decision", "consulting-decision", true), ("explanation", "technical-explainer", true), ("training", "technical-explainer", false), ("status", "status-report", true), ("talk", "event-talk", true)] {
        for language in ["ja", "en"] {
            let proposal = propose(json!({"version": 1, "instruction": "x", "language": language, "goal": goal, "points": [
                {"id": "a", "label": "A", "relation": "peers", "items": 3, "evidence": "source"}, {"id": "b", "label": "B", "relation": "change", "items": 2, "evidence": "source"}]}));
            assert_eq!((proposal["profile"]["id"].as_str(), proposal["profile"]["exact"].as_bool()), (Some(profile), Some(exact)), "{goal}");
            let outlines = proposal["outlines"].as_array().unwrap();
            assert!(outlines.len() >= 2, "{goal} offers a choice");
            assert_eq!(outlines[0]["recommended"], true);
            for outline in outlines {
                let slides = sequence(outline);
                assert_eq!(slides.iter().filter(|entry| entry.starts_with("point:")).count(), 2, "{goal} {}", outline["id"]);
                for text in [&outline["name"], &outline["summary"], &outline["use_when"]] {
                    let japanese = text.as_str().unwrap().chars().any(|character| ('\u{3040}'..='\u{30ff}').contains(&character) || ('\u{4e00}'..='\u{9fff}').contains(&character));
                    assert_eq!(japanese, language == "ja", "{goal} {language}: {text}");
                }
            }
        }
    }
    // A change point moves the status report and the talk to the outline that opens with it.
    let status = propose(json!({"version": 1, "instruction": "x", "language": "en", "goal": "status", "points": [{"id": "b", "label": "B", "relation": "change", "items": 2}]}));
    assert_eq!((status["outlines"][0]["id"].as_str(), sequence(&status["outlines"][0]).first().map(String::as_str)), (Some("change-first"), Some("point:b")));
}

#[test]
fn accept_requires_the_user_and_a_selection_the_proposal_offers() {
    let brief = brief(explanation());
    let reject = |value: Value| proposal::accept(&brief, &selection(value)).unwrap_err().to_string();
    assert!(reject(json!({"outline_id": "overview-first", "visuals": {"s7": "text"}, "confirmed_by_user": false})).contains("confirmed_by_user must be true"));
    assert!(reject(json!({"outline_id": "story", "confirmed_by_user": true})).contains("choose one of: overview-first, problem-first, walkthrough"));
    assert!(reject(json!({"outline_id": "overview-first", "confirmed_by_user": true})).contains("slide \"s7\" has no visual because its point has no relation"));
    assert!(reject(json!({"outline_id": "overview-first", "visuals": {"s7": "list/not-a-preset"}, "confirmed_by_user": true})).contains("neither \"text\" nor a preset of part_catalog"));
    assert!(reject(json!({"outline_id": "overview-first", "visuals": {"s12": "text"}, "confirmed_by_user": true})).contains("not a slide of outline"));
    assert!(reject(json!({"outline_id": "overview-first", "visuals": {"s7": "text"}, "omit": ["s7"], "confirmed_by_user": true})).contains("both name \"s7\""));
    assert!(reject(json!({"outline_id": "overview-first", "omit": ["s7", "s7"], "confirmed_by_user": true})).contains("repeats \"s7\""));
    assert!(reject(json!({"outline_id": "overview-first", "omit": ["s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9"], "confirmed_by_user": true})).contains("removes every slide"));

    let decision = self::brief(decision());
    let reject = |value: Value| proposal::accept(&decision, &selection(value)).unwrap_err().to_string();
    assert!(reject(json!({"outline_id": "options-first", "omit": ["s1"], "confirmed_by_user": true})).contains("cannot be removed"));
    assert!(reject(json!({"outline_id": "options-first", "visuals": {"s6": "list/rows"}, "confirmed_by_user": true})).contains("whose form is fixed"));

    let blocked = self::brief(json!({"version": 1, "instruction": "x", "language": "en"}));
    assert!(proposal::accept(&blocked, &selection(json!({"outline_id": "overview-first", "confirmed_by_user": true}))).unwrap_err().to_string().contains("no goal"));
}

#[test]
fn a_plan_records_the_choices_the_input_shapes_and_what_stays_open() {
    let brief = brief(explanation());
    let chosen = selection(json!({"outline_id": "walkthrough", "visuals": {"s2": "vertical-flow/rail", "s4": "list-enumeration/grid", "s7": "text"}, "omit": ["s8"], "confirmed_by_user": true}));
    let plan = serde_json::to_value(proposal::accept(&brief, &chosen).unwrap()).unwrap();
    assert_eq!((plan["outline_id"].as_str(), plan["profile"]["id"].as_str(), plan["goal"].as_str()), (Some("walkthrough"), Some("technical-explainer"), Some("explanation")));
    assert_eq!(plan["instruction"], explanation()["instruction"], "the instruction is recorded verbatim");
    assert_eq!(plan["authoring"], json!({"context": "projection"}));
    let slides: Vec<_> = plan["slides"].as_array().unwrap().iter().map(|slide| (slide["id"].as_str().unwrap(), slide["visual"]["preset"].as_str().unwrap_or(slide["visual"]["kind"].as_str().unwrap()), slide["visual"]["choice"].as_str().unwrap())).collect();
    assert_eq!(slides, [
        ("s1", "list/agenda", "recommended"), ("s2", "vertical-flow/rail", "alternative"), ("s3", "diagram/custom", "recommended"), ("s4", "list-enumeration/grid", "other"),
        ("s5", "text", "recommended"), ("s6", "list/rows", "recommended"), ("s7", "text", "other"), ("s9", "list-horizontal/columns", "recommended"),
    ]);
    assert_eq!(plan["omitted"], json!(["s8"]));
    // A grid is a visual for equal-status items, not one the rules give a comparison: it is planned without a reason, with the
    // needs its own table states, and with an open item that its fit was not checked.
    let grid = &plan["slides"][3]["visual"];
    assert_eq!((grid.get("reason"), grid["needs"].as_str(), grid["name"].as_str()), (None, Some("各項目の短い見出しと説明"), Some("格子状に並べた項目")));
    let flow = &plan["slides"][1];
    assert_eq!((flow["slot"].as_str(), flow["role"].as_str(), flow["point_id"].as_str(), flow["label"].as_str()), (Some("flow"), Some("overview"), Some("flow"), Some("サインインの流れ")));
    assert!(!flow["visual"]["needs"].as_str().unwrap().is_empty(), "the plan states what the chosen visual needs");
    // One synthetic example per chosen part preset, and none for text pages.
    let inputs = plan["inputs"].as_object().unwrap();
    assert_eq!(inputs.keys().map(String::as_str).collect::<Vec<_>>(), ["diagram/custom", "list-enumeration/grid", "list-horizontal/columns", "list/agenda", "list/rows", "vertical-flow/rail"]);
    for (preset, example) in inputs { assert_eq!(example["preset"], *preset); assert_eq!(example["version"], 1); }
    let open: Vec<_> = plan["open_items"].as_array().unwrap().iter().map(|item| (item["scope"].as_str().unwrap(), item["status"].as_str().unwrap())).collect();
    assert_eq!(open, [("s4", "to_confirm"), ("s4", "to_confirm"), ("s5", "missing"), ("s5", "to_confirm"), ("s6", "missing"), ("s6", "to_confirm"), ("s7", "to_confirm"), ("deck", "missing")]);
    assert!(plan["open_items"][0]["handling"].as_str().unwrap().contains("part_catalog"), "a visual from outside the rules of its slide is checked against the catalog");
    assert!(plan["open_items"][4]["handling"].as_str().unwrap().contains("画像"), "the handling of an open item follows what is missing");
    assert!(plan["build"].as_array().unwrap().iter().any(|step| step.as_str().unwrap().contains("文字だけのページ")));
    assert_eq!((plan["confirmed_by_user"].as_bool(), plan["model_inference"].as_bool(), plan["facts_verified"].as_bool()), (Some(true), Some(false), Some(false)));

    // The hash names the plan: the same choices give the same plan and another choice another one.
    let again = proposal::accept(&brief, &chosen).unwrap();
    assert_eq!(plan["plan_hash"], again.plan_hash);
    assert_eq!(plan["plan_hash"].as_str().unwrap().len(), 64);
    let accept = |visuals: Value, omit: Value| proposal::accept(&brief, &selection(json!({"outline_id": "walkthrough", "visuals": visuals, "omit": omit, "confirmed_by_user": true}))).unwrap();
    let other = accept(json!({"s7": "text"}), json!([]));
    assert_ne!(plan["plan_hash"], other.plan_hash);
    assert_eq!(plan["brief_hash"], other.brief_hash);
    // Spelling out a default, or listing the removed slides in another order, leads to the same plan and so to the same hash.
    assert_eq!(accept(json!({"s1": "list/agenda", "s5": "text", "s7": "text"}), json!([])).plan_hash, other.plan_hash);
    let removed = accept(json!({"s7": "text"}), json!(["s8", "s1"]));
    assert_eq!(removed.omitted, ["s1", "s8"]);
    assert_eq!(removed.plan_hash, accept(json!({"s7": "text"}), json!(["s1", "s8"])).plan_hash);
    assert_ne!(removed.plan_hash, other.plan_hash);
}

#[test]
fn accept_refuses_a_visual_that_the_brief_rules_out_for_the_slide() {
    let reject = |source: &Brief, outline: &str, visuals: Value| proposal::accept(source, &selection(json!({"outline_id": outline, "visuals": visuals, "confirmed_by_user": true}))).unwrap_err().to_string();
    // overview-first: s1 orientation, s2 parts, s3 flow, s4 mfa, s5 numbers, s6 screen, s7 faq, s8 limits, s9 summary.
    let explain = brief(explanation());
    let error = reject(&explain, "overview-first", json!({"s5": "line-graph/balanced", "s7": "text"}));
    assert!(error.contains("selection.visuals[\"s5\"] is \"line-graph/balanced\", which the plan cannot use. It draws measured values, and point \"numbers\" has none at hand. Set quantities to true on the point"), "{error}");
    // A chart that the tables do not name is judged by its family in the part catalog, and a diagram by whether its part can be made
    // without values.
    assert!(reject(&explain, "overview-first", json!({"s5": "area-graph/balanced", "s7": "text"})).contains("It draws measured values"));
    for preset in ["ranking/balanced", "matrix/heatmap", "flow/sankey", "scale-contrast/focus", "map/focus"] {
        let error = reject(&explain, "overview-first", json!({"s5": preset, "s7": "text"}));
        assert!(error.contains("It draws measured values, and point \"numbers\" has none at hand"), "{preset}: {error}");
    }
    let places = proposal::accept(&explain, &selection(json!({"outline_id": "overview-first", "visuals": {"s5": "map/balanced", "s7": "text"}, "confirmed_by_user": true}))).unwrap();
    assert_eq!((places.slides[4].visual.preset.as_deref(), places.slides[4].visual.choice), (Some("map/balanced"), "other"), "a map of places draws without values");
    let error = reject(&explain, "overview-first", json!({"s9": "vertical-bar-graph/balanced", "s7": "text"}));
    assert!(error.contains("a slide that the outline adds has none at hand. Add a point with quantities set to true"), "{error}");
    assert!(reject(&explain, "overview-first", json!({"s6": "list-horizontal/image-columns", "s7": "text"})).contains("It shows an approved image, and point \"screen\" has none"));
    let error = reject(&explain, "overview-first", json!({"s4": "contrast/panels", "s7": "text"}));
    assert!(error.contains("It holds 2 items on one slide, and point \"mfa\" has 3. Divide the point into 2 points in the brief or reduce its items, and propose again, or choose another visual or \"text\""), "{error}");
    // A visual of another relation is held to the widest count the tables give it.
    assert!(reject(&explain, "overview-first", json!({"s3": "flow/roadmap", "s7": "text"})).contains("It holds 2-4 items on one slide, and point \"flow\" has 5"));

    let mut value = explanation();
    value["exclusions"] = json!({"diagrams": true});
    let error = reject(&brief(value.clone()), "overview-first", json!({"s3": "flow/open-steps", "s7": "text"}));
    assert!(error.contains("which the plan cannot use. The brief excludes diagrams. Remove the exclusion from the brief and propose again"), "{error}");
    assert!(reject(&brief(value), "overview-first", json!({"s3": "venn/balanced", "s7": "text"})).contains("The brief excludes diagrams"), "the catalog names the family of a preset outside the tables");
    // A diagram that draws measured values is a chart to a brief that excludes charts, even with the values at hand.
    let mut value = explanation();
    value["points"][3]["quantities"] = json!(true);
    value["exclusions"] = json!({"charts": true});
    let charted = brief(value);
    for preset in ["line-graph/balanced", "ranking/balanced", "matrix/heatmap", "flow/sankey", "scale-contrast/balanced"] {
        assert!(reject(&charted, "overview-first", json!({"s5": preset, "s7": "text"})).contains("The brief excludes charts"), "{preset}");
    }
    let places = proposal::accept(&charted, &selection(json!({"outline_id": "overview-first", "visuals": {"s5": "map/balanced", "s7": "text"}, "confirmed_by_user": true}))).unwrap();
    assert_eq!(places.slides[4].visual.preset.as_deref(), Some("map/balanced"), "a diagram that draws no values is not a chart");
    let mut value = explanation();
    value["exclusions"] = json!({"visuals": true});
    assert!(reject(&brief(value.clone()), "overview-first", json!({"s3": "list-horizontal/icon-cards", "s7": "text"})).contains("The brief asks for text only"));
    let listed = proposal::accept(&brief(value), &selection(json!({"outline_id": "overview-first", "visuals": {"s3": "list/labeled", "s7": "text"}, "confirmed_by_user": true}))).unwrap();
    assert_eq!((listed.slides[2].visual.preset.as_deref(), listed.slides[2].visual.choice), (Some("list/labeled"), "other"), "a list stays available under text only");

    // options-first: s1 decision-summary, s2 options, s3 cost, s4 share, s5 risk, s6 decision-close.
    let decide = brief(decision());
    assert!(reject(&decide, "options-first", json!({"s4": "pie-chart/balanced"})).contains("A decision deck compares with bars instead of a pie. Choose a bar chart for the same values, or choose another visual or \"text\""));
    assert!(reject(&decide, "options-first", json!({"s4": "pie-chart/focus"})).contains("A decision deck compares with bars instead of a pie"));
    // Each decision names an analysis slide with a part, so the tables do not stand without one.
    let error = reject(&decide, "options-first", json!({"s2": "text", "s3": "text", "s4": "text", "s5": "text"}));
    assert!(error.contains("needs an analysis slide with a part"), "{error}");
    let error = proposal::accept(&decide, &selection(json!({"outline_id": "options-first", "omit": ["s2", "s3", "s4", "s5"], "confirmed_by_user": true}))).unwrap_err().to_string();
    assert!(error.contains("needs an analysis slide with a part"), "{error}");
}

#[test]
fn image_examples_in_a_plan_carry_no_image_bytes() {
    let mut value = explanation();
    value["points"][4]["image"] = json!(true);
    let plan = serde_json::to_value(proposal::accept(&brief(value), &selection(json!({"outline_id": "overview-first", "visuals": {"s7": "text"}, "confirmed_by_user": true}))).unwrap()).unwrap();
    let example = &plan["inputs"]["list-enumeration/screenshot-callouts"];
    assert_eq!(example["data"]["kind"], "screenshot_callouts");
    let text = serde_json::to_string(example).unwrap();
    assert!(text.contains("<base64 of an approved image"), "{text}");
    assert!(text.len() < 2000, "the synthetic image is not copied into the plan");
}

#[test]
fn alignment_compares_a_guided_input_with_the_plan_by_slide_visual_profile_and_language() {
    let brief = brief(explanation());
    let chosen = selection(json!({"outline_id": "overview-first", "visuals": {"s7": "text"}, "omit": ["s8"], "confirmed_by_user": true}));
    let plan = serde_json::to_value(proposal::accept(&brief, &chosen).unwrap()).unwrap();
    let slide = |id: &str, preset: &str| {
        let catalog = aislide_core::parts::catalog();
        let part = ["presets", "related"].iter().flat_map(|list| catalog[*list].as_array().unwrap()).find(|entry| entry["id"] == preset).unwrap()["example"].clone();
        json!({"id": id, "section": "s", "headline": "h", "sentence_form": "statement", "pattern_id": "native-part", "question": "q", "parent_message": "governing", "transition": "t", "parallel_basis": "p", "part": part, "support": []})
    };
    let input = |slides: Vec<Value>, profile: &str, language: &str| -> GuidedInput {
        serde_json::from_value(json!({"version": 1, "profile_id": profile, "title": "t", "audience": "a", "purpose": "p", "governing_message": "g", "language": language, "evidence": [], "slides": slides})).unwrap()
    };
    let planned: Vec<Value> = plan["slides"].as_array().unwrap().iter().filter(|slide| slide["visual"]["kind"] == "part").map(|entry| slide(entry["id"].as_str().unwrap(), entry["visual"]["preset"].as_str().unwrap())).collect();
    assert_eq!(planned.len(), 6);

    let aligned = serde_json::to_value(proposal::alignment(&brief, &chosen, &input(planned.clone(), "technical-explainer", "ja")).unwrap()).unwrap();
    assert_eq!(aligned["aligned"], true, "{aligned}");
    assert_eq!((aligned["planned_slides"].as_u64(), aligned["supplied_slides"].as_u64(), aligned["order_changed"].as_bool()), (Some(8), Some(6), Some(false)));
    assert_eq!(aligned["added_after_creation"], json!(["s5", "s7"]), "text-led pages are added after guided creation");
    assert_eq!(aligned["plan_hash"], plan["plan_hash"]);
    assert_eq!((aligned["model_inference"].as_bool(), aligned["classification_verified"].as_bool(), aligned["facts_verified"].as_bool()), (Some(false), Some(false), Some(false)));

    let mut changed = planned.clone();
    changed.swap(0, 1);
    changed[2] = slide("s3", "vertical-flow/rail");
    changed.remove(3);
    changed.push(slide("extra", "list/rows"));
    let report = serde_json::to_value(proposal::alignment(&brief, &chosen, &input(changed, "status-report", "en")).unwrap()).unwrap();
    assert_eq!(report["aligned"], false);
    assert_eq!((report["missing"].clone(), report["unplanned"].clone(), report["order_changed"].as_bool()), (json!(["s4"]), json!(["extra"]), Some(true)));
    assert_eq!(report["differences"], json!([
        {"scope": "s3", "field": "visual", "planned": "flow/open-steps", "supplied": "vertical-flow/rail"},
        {"scope": "deck", "field": "profile", "planned": "technical-explainer", "supplied": "status-report"},
        {"scope": "deck", "field": "language", "planned": "ja", "supplied": "en"}
    ]));

    // A repeated slide ID is reported once, every copy is compared with the plan, and the order is that of the first copies.
    let mut repeated = planned.clone();
    repeated.insert(2, slide("s3", "vertical-flow/rail"));
    repeated.extend([slide("extra", "list/rows"), slide("extra", "list/rows")]);
    let report = serde_json::to_value(proposal::alignment(&brief, &chosen, &input(repeated, "technical-explainer", "ja")).unwrap()).unwrap();
    assert_eq!((report["aligned"].as_bool(), report["order_changed"].as_bool(), report["supplied_slides"].as_u64()), (Some(false), Some(false), Some(9)));
    assert_eq!((report["duplicated"].clone(), report["unplanned"].clone(), report.get("missing")), (json!(["s3", "extra"]), json!(["extra"]), None));
    assert_eq!(report["differences"], json!([{"scope": "s3", "field": "visual", "planned": "flow/open-steps", "supplied": "vertical-flow/rail"}]));
    let mut twice = planned.clone();
    twice.push(planned[0].clone());
    let report = serde_json::to_value(proposal::alignment(&brief, &chosen, &input(twice, "technical-explainer", "ja")).unwrap()).unwrap();
    assert_eq!((report["aligned"].as_bool(), report["duplicated"].clone(), report["order_changed"].as_bool(), report.get("differences")), (Some(false), json!(["s1"]), Some(false), None));

    // A slide supplied for a planned text-led page differs from the plan, and so does a planned part slide that comes without a part.
    let mut partial = planned.clone();
    partial.insert(4, slide("s5", "list/rows"));
    partial[0].as_object_mut().unwrap().remove("part");
    let report = serde_json::to_value(proposal::alignment(&brief, &chosen, &input(partial, "technical-explainer", "ja")).unwrap()).unwrap();
    assert_eq!((report["aligned"].as_bool(), report["added_after_creation"].clone(), report.get("missing"), report["order_changed"].as_bool()), (Some(false), json!(["s7"]), None, Some(false)));
    assert_eq!(report["differences"], json!([
        {"scope": "s1", "field": "visual", "planned": "list/agenda", "supplied": "no part (pattern_id native-part)"},
        {"scope": "s5", "field": "visual", "planned": "text", "supplied": "list/rows"}
    ]));

    // A decision table is compared by the pattern of its slide.
    let decide = self::brief(decision());
    let chosen = selection(json!({"outline_id": "options-first", "confirmed_by_user": true}));
    let table = |id: &str, pattern: &str| { let mut value = slide(id, "list/rows"); value["pattern_id"] = json!(pattern); value.as_object_mut().unwrap().remove("part"); value };
    let report = serde_json::to_value(proposal::alignment(&decide, &chosen, &input(vec![table("s1", "C02"), table("s6", "C02")], "consulting-decision", "en")).unwrap()).unwrap();
    assert_eq!(report["differences"], json!([{"scope": "s6", "field": "visual", "planned": "C03", "supplied": "C02"}]));
    assert_eq!((report["missing"].clone(), report["planned_slides"].as_u64()), (json!(["s2", "s3", "s4", "s5"]), Some(6)));
}

#[test]
fn a_brief_states_its_limits() {
    let reject = |value: Value| proposal::propose(&brief(value)).unwrap_err().to_string();
    let base = |points: Value| json!({"version": 1, "instruction": "x", "language": "en", "points": points});
    assert!(reject(json!({"version": 2, "instruction": "x", "language": "en"})).contains("brief version"));
    assert!(reject(json!({"version": 1, "instruction": "  ", "language": "en"})).contains("instruction must not be empty"));
    assert!(reject(json!({"version": 1, "instruction": "x".repeat(2001), "language": "en"})).contains("at most 2000"));
    assert!(reject(json!({"version": 1, "instruction": "x", "language": "en", "minutes": 0})).contains("minutes must be 1..480"));
    assert!(reject(json!({"version": 1, "instruction": "x", "language": "en", "slide_count": 129})).contains("slide_count must be 1..128"));
    assert!(reject(base(json!([{"id": "a", "label": "A"}, {"id": "a", "label": "B"}]))).contains("repeats \"a\""));
    assert!(reject(base(json!([{"id": "-a", "label": "A"}]))).contains("starting with a letter or digit"));
    assert!(reject(base(json!([{"id": "a", "label": "line\nbreak"}]))).contains("must be one line"));
    assert!(reject(base(json!([{"id": "a", "label": "A", "items": 65}]))).contains("items must be 1..64"));
    assert!(reject(base(Value::Array((0..25).map(|index| json!({"id": format!("p{index}"), "label": "P"})).collect()))).contains("at most 24 points"));
    assert!(serde_json::from_value::<Brief>(json!({"version": 1, "instruction": "x", "language": "en", "topic": "y"})).is_err(), "unknown fields are rejected");
    assert!(serde_json::from_value::<Brief>(json!({"version": 1, "instruction": "x", "language": "fr"})).is_err());
    assert!(serde_json::from_value::<Selection>(json!({"outline_id": "a"})).is_err(), "the confirmation is always stated");
}

#[test]
fn the_protocol_serves_the_guide_the_proposal_the_plan_and_the_alignment() {
    let guide = execute_request(json!({"op": "proposal_guide"})).unwrap();
    assert_eq!(guide["relations"].as_array().unwrap().len(), 20);
    assert_eq!(guide["goals"].as_array().unwrap().iter().map(|goal| goal["id"].as_str().unwrap()).collect::<Vec<_>>(), ["decision", "explanation", "training", "status", "talk"]);
    assert_eq!(guide["goals"][1]["outlines"].as_array().unwrap().len(), 3);
    assert!(guide["relations"].as_array().unwrap().iter().all(|relation| !relation["description"]["ja"].as_str().unwrap().is_empty() && !relation["visuals"].as_array().unwrap().is_empty()));
    assert!(guide["brief_schema"]["properties"]["points"].is_object());
    assert_eq!((guide["model_inference"].as_bool(), guide["classification_verified"].as_bool(), guide["facts_verified"].as_bool()), (Some(false), Some(false), Some(false)));

    let proposal = execute_request(json!({"op": "propose_presentation", "brief": explanation()})).unwrap();
    assert_eq!(proposal["status"], "ready_for_choice");
    assert_eq!(proposal["brief_hash"], propose(explanation())["brief_hash"]);
    let chosen = json!({"outline_id": "overview-first", "visuals": {"s7": "text"}, "confirmed_by_user": true});
    let plan = execute_request(json!({"op": "accept_proposal", "brief": explanation(), "selection": chosen})).unwrap();
    assert_eq!(plan["slides"].as_array().unwrap().len(), 9);
    let first = json!({"id": "s1", "section": "s", "headline": "h", "sentence_form": "statement", "pattern_id": "native-part", "question": "q", "parent_message": "governing", "transition": "t", "parallel_basis": "p", "part": plan["inputs"]["list/agenda"], "support": []});
    let input = json!({"version": 1, "profile_id": "technical-explainer", "title": "t", "audience": "a", "purpose": "p", "governing_message": "g", "language": "ja", "evidence": [], "slides": [first]});
    let report = execute_request(json!({"op": "proposal_alignment", "brief": explanation(), "selection": chosen, "input": input})).unwrap();
    assert_eq!((report["aligned"].as_bool(), report["missing"].as_array().unwrap().len(), report.get("differences")), (Some(false), 6, None));
    assert!(execute_request(json!({"op": "propose_presentation", "brief": explanation(), "selection": chosen})).is_err(), "an operation rejects fields it does not define");
}
