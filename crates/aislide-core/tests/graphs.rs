use aislide_core::{execute_request, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};

fn graph() -> Value {
    json!({"version":1,"title":"Service topology","subtitle":"Synthetic example","nodes":[
        {"id":"client","label":"Client","kind":"rectangle","x":48,"y":160,"width":200,"height":96},
        {"id":"api","label":"API","kind":"rounded_rectangle","x":560,"y":256,"width":220,"height":112}
    ],"edges":[{"id":"request","source":"client","target":"api","label":"HTTPS","source_port":"right","target_port":"left","route":"straight"}],"groups":[]})
}

#[test]
fn issue91_graph_bounds_errors_name_the_element_every_condition_and_the_values() {
    let create = |spec: &Value| execute_request(json!({"op":"create_graph","id":"bounds","spec":spec}));
    let error_of = |change: &dyn Fn(&mut Value)| { let mut spec = graph(); change(&mut spec); create(&spec).unwrap_err().to_string() };

    let above = error_of(&|spec| spec["nodes"][0]["y"] = json!(24));
    for expected in ["graph node 'client' does not fit the 1152x512 canvas", "y 24 is above the content top 88", "title band", "show_title to false"] { assert!(above.contains(expected), "{above}"); }
    assert!(!above.contains("exceeds") && !above.contains("minimum"), "only the violated condition is named: {above}");

    let below = error_of(&|spec| { spec["nodes"][1]["y"] = json!(450); spec["nodes"][1]["height"] = json!(112); });
    assert!(below.contains("graph node 'api'") && below.contains("y + height = 562 exceeds the canvas height 512"), "{below}");

    let wide = error_of(&|spec| { spec["nodes"][0]["x"] = json!(1000); spec["nodes"][0]["width"] = json!(200); });
    assert!(wide.contains("x + width = 1200 exceeds the canvas width 1152"), "{wide}");

    let small = error_of(&|spec| { spec["nodes"][0]["width"] = json!(40); spec["nodes"][0]["height"] = json!(20); });
    assert!(small.contains("width 40 is below the minimum 64") && small.contains("height 20 is below the minimum 40"), "{small}");

    let several = error_of(&|spec| { spec["nodes"][0]["y"] = json!(10); spec["nodes"][0]["height"] = json!(510); });
    assert!(several.contains("y 10 is above the content top 88") && several.contains("y + height = 520 exceeds the canvas height 512"), "every violated condition is named at once: {several}");

    let group = error_of(&|spec| spec["groups"] = json!([{"id":"zone","label":"Zone","x":0,"y":10,"width":300,"height":200}]));
    assert!(group.contains("graph group 'zone'") && group.contains("y 10 is above the content top 88"), "{group}");

    // Without the title band the content starts at 0, and the message says so.
    let mut untitled = graph();
    untitled["show_title"] = json!(false);
    untitled["nodes"][0]["y"] = json!(0);
    create(&untitled).unwrap();
    untitled["nodes"][0]["y"] = json!(-4);
    let error = create(&untitled).unwrap_err().to_string();
    assert!(error.contains("y -4 is above the content top 0") && !error.contains("title band"), "{error}");
}

#[test]
fn layout_graph_matches_existing_grid_and_preserves_node_edge_properties() {
    let icon = execute_request(json!({"op":"create_graph_icon","base64":STANDARD.encode(r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#008080"/></svg>"##),"mime_type":"image/svg+xml","alt":"Synthetic icon"})).unwrap();
    let mut input = json!({"version":1,"title":"Synthetic grid","subtitle":"Existing grid, not hierarchical","nodes":[
        {"id":"client","label":"Client","detail":"Detail","detail_font_size":14,"text_align":"left","heading_bold":false,"label_fit":"shrink","kind":"rounded_rectangle","width":200,"height":96,"fill":"@accent2","stroke":"123456","color":"@dk2","font_size":20,"icon":icon},
        {"id":"api","label":"API","kind":"ellipse"},
        {"id":"worker","label":"Worker","width":160,"height":72},
        {"id":"store","label":"Store","kind":"cylinder"}
    ],"edges":[{"id":"request","source":"client","target":"api","label":"HTTPS","source_port":"right","target_port":"left","route":"manual","waypoints":[[500,200]],"source_offset":0.2,"target_offset":-0.2,"color":"@accent3","stroke_width":2,"label_color":"@dk2","label_font_size":14,"label_placement":{"position":0.3,"side":"below","offset":8},"badge":{"number":1},"arrow":false,"start_arrow":true,"dashed":true}]});
    for show_title in [true, false] {
        // Without `columns` a diagram with edges is arranged along them: see graph_arrange.rs.
        for columns in [3, 2] {
            input["show_title"] = json!(show_title);
            input["columns"] = json!(columns);
            let before = input.clone();
            let positioned = execute_request(json!({"op":"layout_graph","input":input})).unwrap();
            let mut seed = input.clone();
            seed.as_object_mut().unwrap().remove("columns");
            for node in seed["nodes"].as_array_mut().unwrap() {
                node["x"] = json!(0); node["y"] = json!(if show_title { 88 } else { 0 });
            }
            let expected = execute_request(json!({"op":"transform_graph","spec":seed,"operations":[{"op":"layout","columns":columns}]})).unwrap();
            assert_eq!(positioned, expected);
            assert_eq!(input, before);
            assert_eq!(positioned["groups"], json!([]));
            assert!(positioned.get("columns").is_none());
            assert_eq!(positioned["nodes"][0]["width"], 200.0);
            assert_eq!(positioned["nodes"][0]["icon"], icon);
            assert_eq!(positioned["nodes"][1]["width"], 176.0);
            assert_eq!(positioned["nodes"][1]["height"], 80.0);
            assert_eq!(positioned["nodes"][1]["font_size"], 18.0);
            let canonical = serde_json::from_value::<aislide_core::graphs::GraphSpec>(positioned).unwrap();
            aislide_core::graphs::validate(&canonical).unwrap();
        }
    }
    let single = execute_request(json!({"op":"layout_graph","input":{"version":1,"title":"Defaults","nodes":[{"id":"only","label":"Only"}]}})).unwrap();
    assert_eq!(single["nodes"][0]["x"], 488.0);
    assert_eq!(single["nodes"][0]["y"], 260.0);
}

#[test]
fn layout_graph_rejects_unsupported_fields_and_invalid_graphs() {
    let input = json!({"version":1,"title":"Strict input","nodes":[{"id":"first","label":"First"},{"id":"second","label":"Second"}],"edges":[{"id":"edge","source":"first","target":"second"}]});
    for (field, value) in [("groups", Value::Null), ("layout", json!("hierarchical")), ("columns", json!(0)), ("columns", json!(9)), ("columns", json!(1.5)), ("columns", Value::Null), ("version", json!(2)), ("nodes", json!([])), ("title", json!("x".repeat(81)))] {
        let mut invalid = input.clone(); invalid[field] = value;
        assert!(execute_request(json!({"op":"layout_graph","input":invalid})).is_err(), "accepted {field}");
    }
    for (field, value) in [("x", json!(0)), ("y", json!(88)), ("group", Value::Null), ("parent", json!("other")), ("children", json!([])), ("style", json!({})), ("id", json!("second")), ("id", json!("bad/id")), ("label", json!("x".repeat(161))), ("detail", json!(" ")), ("width", json!(63)), ("height", json!(39)), ("width", Value::Null), ("font_size", json!(41)), ("fill", json!("red")), ("icon", json!({"url":"https://example.invalid/icon.png"}))] {
        let mut invalid = input.clone(); invalid["nodes"][0][field] = value;
        assert!(execute_request(json!({"op":"layout_graph","input":invalid})).is_err(), "accepted node {field}");
    }
    for (field, value) in [("source", json!("missing")), ("target", json!("first")), ("id", json!("first")), ("unknown", json!(true)), ("label", json!("x".repeat(65))), ("stroke_width", json!(0)), ("route", json!("hierarchical"))] {
        let mut invalid = input.clone(); invalid["edges"][0][field] = value;
        assert!(execute_request(json!({"op":"layout_graph","input":invalid})).is_err(), "accepted edge {field}");
    }
    assert!(execute_request(json!({"op":"layout_graph","input":input,"unknown":true})).is_err());
    assert!(execute_request(json!({"op":"create_graph","id":"canonical","spec":input})).is_err());
    assert!(execute_request(json!({"op":"transform_graph","spec":input,"operations":[{"op":"layout","columns":2}]})).is_err());
}

#[test]
fn layout_graph_retains_entity_limits_and_never_resizes_to_fit() {
    let nodes: Vec<_> = (0..48).map(|index| json!({"id":format!("node-{index}"),"label":"Node","width":64,"height":40})).collect();
    let edges: Vec<_> = (0..64).map(|index| json!({"id":format!("edge-{index}"),"source":"node-0","target":"node-1"})).collect();
    let input = json!({"version":1,"title":"Capacity","columns":8,"nodes":nodes,"edges":edges});
    let positioned = execute_request(json!({"op":"layout_graph","input":input})).unwrap();
    assert_eq!(positioned["nodes"].as_array().unwrap().len(), 48);
    assert_eq!(positioned["edges"].as_array().unwrap().len(), 64);
    for node in positioned["nodes"].as_array().unwrap() {
        assert_eq!(node["width"], 64.0); assert_eq!(node["height"], 40.0);
        assert!(node["y"].as_f64().unwrap() >= 88.0);
    }
    for field in ["nodes", "edges"] {
        let mut invalid = input.clone();
        let mut extra = invalid[field][0].clone(); extra["id"] = json!("extra");
        invalid[field].as_array_mut().unwrap().push(extra);
        assert!(execute_request(json!({"op":"layout_graph","input":invalid})).is_err());
    }
    let oversized = json!({"version":1,"title":"No resize","columns":2,"nodes":[{"id":"wide","label":"Wide","width":600},{"id":"other","label":"Other"}]});
    let error = execute_request(json!({"op":"layout_graph","input":oversized})).unwrap_err().to_string();
    assert!(error.contains("grid does not fit existing node sizes"), "{error}");
}

#[test]
fn layout_graph_validates_manual_routes_after_placement() {
    let input = json!({"version":1,"title":"Final validation","show_title":false,"columns":2,"nodes":[{"id":"first","label":"First"},{"id":"second","label":"Second"}],"edges":[{"id":"edge","source":"first","target":"second","source_port":"right","target_port":"left","route":"manual","waypoints":[[376,256]]}]});
    let error = execute_request(json!({"op":"layout_graph","input":input})).unwrap_err().to_string();
    assert!(error.contains("collapsed consecutive segments"), "{error}");
}

fn feedback_graph() -> Value {
    json!({"version":1,"title":"ISOC とデータの流れ（グラフ機能の検証）","subtitle":"","show_title":false,
        "groups":[
            {"id":"portal","label":"Microsoft Defender ポータル","x":24,"y":16,"width":620,"height":300,"padding":16,"header_height":44,"header_font_size":18,"fill":"EAF3FB","stroke":"0B6FC9"},
            {"id":"azure","label":"Azure（サブスクリプション）","x":700,"y":16,"width":428,"height":300,"padding":16,"header_height":44,"header_font_size":18,"fill":"E6F5F2","stroke":"0E8C7F"}
        ],"nodes":[
            {"id":"xdr","label":"Defender XDR","detail":"インシデント・アラート","kind":"rounded_rectangle","x":48,"y":84,"width":220,"height":84,"group":"portal"},
            {"id":"isoc","label":"ISOC","detail":"ケース・自動化・ワークブック","kind":"rounded_rectangle","x":380,"y":84,"width":240,"height":84,"group":"portal","fill":"FFFFFF","stroke":"0F2A44"},
            {"id":"pb","label":"プレイブック生成","x":380,"y":216,"width":240,"height":72,"group":"portal"},
            {"id":"ws","label":"ワークスペース","detail":"UEBA・TI・コネクタ","kind":"cylinder","x":724,"y":84,"width":180,"height":96,"group":"azure"},
            {"id":"lake","label":"データレイク","detail":"未確認","kind":"cylinder","x":930,"y":84,"width":180,"height":96,"group":"azure","stroke":"D9730D"},
            {"id":"src","label":"サードパーティ / Azure ログ","x":724,"y":224,"width":386,"height":64,"group":"azure"},
            {"id":"analyst","label":"SOC アナリスト","kind":"ellipse","x":48,"y":400,"width":220,"height":72}
        ],"edges":[
            {"id":"e1","source":"xdr","target":"isoc","label":"相関済みインシデント","label_placement":{"position":0.5,"side":"above","offset":8},"badge":{"number":1}},
            {"id":"e2","source":"isoc","target":"pb","source_port":"bottom","target_port":"top","source_offset":0.25,"target_offset":0.25,"label":"対応手順","label_placement":{"position":0.5,"side":"below","offset":6},"badge":{"number":2,"position":0.4}},
            {"id":"e3","source":"src","target":"ws","source_port":"top","target_port":"bottom","route":"elbow","label":"取り込み（課金）","color":"0E8C7F","badge":{"number":3,"fill":"FFFFFF"}},
            {"id":"e4","source":"ws","target":"isoc","source_port":"left","target_port":"right","route":"manual","waypoints":[[670,132],[670,126]],"label":"エンリッチ","label_placement":{"position":0.85,"side":"above","offset":8},"badge":{"number":4,"position":0.3}},
            {"id":"e5","source":"ws","target":"lake","source_port":"right","target_port":"left","label":"未確認","dashed":true,"color":"D9730D","label_color":"D9730D","label_font_size":13},
            {"id":"e6","source":"pb","target":"analyst","source_port":"left","target_port":"right","route":"manual","waypoints":[[320,252],[320,436]],"label":"承認して実行","stroke_width":3,"label_placement":{"position":0.8,"side":"above","offset":8},"badge":{"number":5,"position":0.35}}
        ]})
}

fn graph_child<'a>(rendered: &'a Value, suffix: &str) -> &'a Value {
    rendered["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().unwrap().ends_with(suffix)).unwrap()
}

fn nested_child<'a>(rendered: &'a Value, suffix: &str) -> &'a Value {
    fn walk<'a>(children: &'a [Value], suffix: &str) -> Option<&'a Value> {
        children.iter().find_map(|child| if child["id"].as_str().unwrap().ends_with(suffix) { Some(child) } else { child["children"].as_array().and_then(|nested| walk(nested, suffix)) })
    }
    walk(rendered["children"].as_array().unwrap(), suffix).unwrap_or_else(|| panic!("missing {suffix}"))
}

// Text frame of a shape after its embedded padding, in the shape's coordinate space.
fn text_frame(shape: &Value) -> [f64; 4] {
    let [left, top, width, height] = graph_rect(shape);
    let padding = &shape["format"]["padding"];
    let [pad_left, pad_top, pad_right, pad_bottom] = ["left", "top", "right", "bottom"].map(|side| padding[side].as_f64().unwrap());
    [left + pad_left, top + pad_top, width - pad_left - pad_right, height - pad_top - pad_bottom]
}

// Node headings ("-nt-"), node details ("-nd-") and group headers ("-gt-") are embedded as paragraphs of
// their frame shape; the detail starts at the first later paragraph with spacing before it.
fn embedded_label(rendered: &Value, suffix: &str) -> Value {
    let (role, entity) = suffix[1..].split_once('-').unwrap();
    let shape = nested_child(rendered, &format!("-{}-{entity}", if role == "gt" { "g" } else { "n" }));
    let Some(paragraphs) = shape["format"]["paragraphs"].as_array() else {
        // Native reopen keeps a single uniformly styled paragraph as plain shape text.
        assert_ne!(role, "nd", "{suffix} detail requires paragraphs: {shape}");
        return json!({"text":shape["text"],"font_size":shape["font_size"],"color":shape["color"],"bold":shape["bold"],"alignment":shape["format"]["alignment"],"lines":1,"shape":shape["id"]});
    };
    let split = paragraphs.iter().skip(1).position(|paragraph| paragraph.get("space_before").is_some()).map_or(paragraphs.len(), |index| index + 1);
    let selected = if role == "nd" { &paragraphs[split..] } else { &paragraphs[..split] };
    assert!(!selected.is_empty(), "{suffix} has no embedded paragraphs");
    let style = &selected[0]["runs"][0]["style"];
    let text = selected.iter().map(|paragraph| paragraph["runs"].as_array().unwrap().iter().map(|run| run["text"].as_str().unwrap()).collect::<String>()).collect::<Vec<_>>().join("\n");
    json!({"text":text,"font_size":style["font_size"],"color":style["color"],"bold":style["bold"],"alignment":selected[0]["alignment"],"lines":selected.len(),"shape":shape["id"]})
}

fn measured_lines(rendered: &Value, suffix: &str) -> (usize, bool, usize) {
    let typed: aislide_core::model::Deck = serde_json::from_value(deck(rendered.clone())).unwrap();
    let report = aislide_core::layout::measure_layout(&typed).unwrap();
    let measured = report.measurements.iter().find(|entry| entry.element_id.ends_with(suffix)).unwrap_or_else(|| panic!("no measurement for {suffix}"));
    (measured.lines, measured.overflow, measured.missing_glyphs)
}

fn boundary_feedback_graph() -> Value {
    json!({"version":1,"title":"Boundary clearance","show_title":false,
        "groups":[{"id":"left","label":"Left","x":0,"y":20,"width":480,"height":300},{"id":"right","label":"Right","x":560,"y":20,"width":560,"height":300}],
        "nodes":[{"id":"source","label":"Source","x":360,"y":140,"width":96,"height":72,"group":"left"},{"id":"target","label":"Target","x":600,"y":140,"width":96,"height":72,"group":"right"}],
        "edges":[{"id":"boundary","source":"source","target":"target","source_port":"right","target_port":"left","label":"Boundary","label_placement":{"position":0.5,"side":"above","offset":8}}]
    })
}

#[test]
fn feedback_boundary_lines_are_checked_without_treating_group_bodies_as_obstacles() {
    let mut spec = boundary_feedback_graph();
    let original = execute_request(json!({"op":"create_graph","id":"border-test","spec":spec})).unwrap();
    assert_eq!(graph_rect(graph_child(&original, "-et-boundary")), [488.0,140.0,80.0,28.0]);
    spec["edges"][0]["label_placement"]["on_overlap"] = json!("error");
    for label in ["Right", ""] {
        spec["groups"][1]["label"] = json!(label);
        let error = execute_request(json!({"op":"create_graph","id":"border-test","spec":spec})).unwrap_err().to_string();
        assert!(error.contains("-g-right") && error.contains("boundary"), "{error}");
    }
    let mut clear = graph();
    clear["groups"] = json!([{"id":"container","label":"Container","x":0,"y":88,"width":1120,"height":400}]);
    for node in clear["nodes"].as_array_mut().unwrap() { node["group"] = json!("container"); }
    clear["edges"][0]["label_placement"] = json!({"position":0.5,"side":"above","offset":16,"on_overlap":"error"});
    assert!(execute_request(json!({"op":"create_graph","id":"clear-border","spec":clear})).is_ok());
}

#[test]
fn feedback_boundary_lines_are_avoided_by_automatic_labels() {
    let mut spec = boundary_feedback_graph();
    spec["edges"][0].as_object_mut().unwrap().remove("label_placement");
    let rendered = execute_request(json!({"op":"create_graph","id":"automatic-border","spec":spec})).unwrap();
    let label = graph_rect(graph_child(&rendered, "-et-boundary"));
    for border in [[479.25,20.0,1.5,300.0], [559.25,20.0,1.5,300.0]] { assert!(!rects_overlap(label, border), "label crosses border: {label:?}"); }
}

#[test]
fn feedback_group_header_color_is_optional_validated_and_theme_linked() {
    let mut spec = boundary_feedback_graph();
    let original = execute_request(json!({"op":"create_graph","id":"header-color","spec":spec})).unwrap();
    assert_eq!(embedded_label(&original, "-gt-left")["color"], "@dk1");
    spec["groups"][0]["header_color"] = json!("@accent2");
    let colored = execute_request(json!({"op":"create_graph","id":"header-color","spec":spec})).unwrap();
    assert_eq!(embedded_label(&colored, "-gt-left")["color"], "@accent2");
    assert_eq!(nested_child(&colored, "-g-left")["color"], "@accent2");
    assert_eq!(text_frame(nested_child(&colored, "-g-left")), text_frame(nested_child(&original, "-g-left")));
    for value in [json!("none"), json!("red"), json!(17)] {
        spec["groups"][0]["header_color"] = value;
        assert!(execute_request(json!({"op":"create_graph","id":"header-color","spec":spec})).is_err());
    }
    spec["groups"][0].as_object_mut().unwrap().remove("header_color");
    assert_eq!(execute_request(json!({"op":"create_graph","id":"header-color","spec":spec})).unwrap(), original);
}

#[test]
fn feedback_single_line_fit_is_opt_in_bounded_and_preserves_hard_breaks() {
    let mut single_line_cases = 0;
    for width in [96, 112, 128, 144, 160] {
        let mut spec = json!({"version":1,"title":"Label fit","show_title":false,"nodes":[{"id":"service","label":"Microsoft Graph","x":64,"y":80,"width":width,"height":120,"font_size":18} ]});
        let legacy = execute_request(json!({"op":"create_graph","id":"label-fit","spec":spec})).unwrap();
        spec["nodes"][0]["label_fit"] = json!("wrap");
        assert_eq!(execute_request(json!({"op":"create_graph","id":"label-fit","spec":spec})).unwrap(), legacy);
        spec["nodes"][0]["label_fit"] = json!("shrink");
        let fitted = execute_request(json!({"op":"create_graph","id":"label-fit","spec":spec})).unwrap();
        let label = embedded_label(&fitted, "-nt-service");
        assert_eq!(label["text"], "Microsoft Graph");
        assert!((12.0..=18.0).contains(&label["font_size"].as_f64().unwrap()));
        let (lines, _, _) = measured_lines(&fitted, "-n-service");
        if label["font_size"].as_f64().unwrap() < 18.0 { assert_eq!(lines, 1); single_line_cases += 1; }
        spec["nodes"][0]["label"] = json!("Microsoft\nGraph");
        let hard_break = execute_request(json!({"op":"create_graph","id":"label-fit","spec":spec})).unwrap();
        assert_eq!(embedded_label(&hard_break, "-nt-service")["text"], "Microsoft\nGraph");
        assert_eq!(embedded_label(&hard_break, "-nt-service")["font_size"], 18.0);
    }
    assert!(single_line_cases > 0);
}

#[test]
fn graph_labels_are_embedded_in_their_shapes_and_preflight_reads_the_text_frames() {
    let mut spec = boundary_feedback_graph();
    spec["nodes"][0]["detail"] = json!("Checked");
    spec["nodes"][0]["width"] = json!(112); spec["nodes"][0]["height"] = json!(140);
    let mut cramped = spec.clone(); cramped["nodes"][0]["height"] = json!(72); cramped["nodes"][0]["detail"] = json!("Inspected source");
    let error = execute_request(json!({"op":"create_graph","id":"embedded","spec":cramped})).unwrap_err().to_string();
    assert!(error.contains("-n-source") && !error.contains("-nd-source"), "{error}");
    spec["groups"][0]["icon"] = node_icon("#0017c1");
    let rendered = execute_request(json!({"op":"create_graph","id":"embedded","spec":spec})).unwrap();
    let ids: Vec<_> = rendered["children"].as_array().unwrap().iter().map(|child| child["id"].as_str().unwrap()).collect();
    assert!(ids.iter().all(|id| !id.contains("-nt-") && !id.contains("-nd-") && !id.contains("-gt-")), "{ids:?}");
    let source = graph_child(&rendered, "-n-source");
    assert_eq!(source["text"], "Source\nChecked");
    assert_eq!(source["format"]["paragraphs"][0]["runs"][0]["style"]["bold"], true);
    assert_eq!(source["format"]["paragraphs"][1]["runs"][0]["style"]["bold"], false);
    let left = graph_child(&rendered, "-gg-left");
    assert_eq!(left["type"], "group");
    assert_eq!(left["children"].as_array().unwrap().iter().map(|child| child["type"].as_str().unwrap()).collect::<Vec<_>>(), ["shape", "picture"]);
    assert_eq!(nested_child(&rendered, "-g-left")["text"], "Left");
    assert_eq!(graph_child(&rendered, "-g-right")["text"], "Right");
    let document = execute_request(json!({"op":"create_presentation","id":"embedded-preflight","title":"Embedded labels","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":spec})).unwrap();
    let preflight = execute_request(json!({"op":"preflight_presentation","document":inserted["document"]})).unwrap();
    let frame_findings: Vec<_> = preflight["findings"].as_array().unwrap().iter().filter(|finding| ["TEXT_OVERLAP", "CONNECTOR_LABEL_INTERFERENCE"].contains(&finding["code"].as_str().unwrap())
        && finding["element_ids"].as_array().unwrap().iter().any(|id| id.as_str().unwrap().contains("-g-"))).collect();
    assert!(frame_findings.is_empty(), "boundary bodies are not text frames: {frame_findings:?}");
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"embedded-open","base64":saved["base64"]})).unwrap();
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    let restored = &opened["document"]["deck"]["slides"][0]["elements"][0];
    assert_eq!(graph_child(restored, "-n-source")["text"], "Source\nChecked");
    assert_eq!(graph_child(restored, "-gg-left")["type"], "group");
}

#[test]
fn feedback_creation_diagnostics_are_opt_in_and_leave_the_element_unchanged() {
    let spec = boundary_feedback_graph();
    let element = execute_request(json!({"op":"create_graph","id":"diagnostic-graph","spec":spec})).unwrap();
    let result = execute_request(json!({"op":"create_graph","id":"diagnostic-graph","spec":spec,"include_diagnostics":true})).unwrap();
    assert_eq!(result["element"], element);
    assert_eq!(result["diagnostics"]["status"], "complete");
    assert!(result["diagnostics"]["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "GRAPH_LABEL_BORDER_OVERLAP" && finding["entity_id"] == "boundary"));
    let explicit_false = execute_request(json!({"op":"create_graph","id":"diagnostic-graph","spec":spec,"include_diagnostics":false})).unwrap();
    assert_eq!(explicit_false, element);
}

#[test]
fn feedback_creation_diagnostics_report_badges_wrapping_and_shrink_limits() {
    let mut spec = json!({"version":1,"title":"Graph diagnostics","show_title":false,
        "nodes":[{"id":"source","label":"Microsoft Graph","x":64,"y":160,"width":96,"height":100,"font_size":18},{"id":"target","label":"Target","x":560,"y":160,"width":160,"height":100}],
        "edges":[{"id":"e5","source":"source","target":"target","source_port":"right","target_port":"left","label":"Request","badge":{"number":5,"size":32},"label_placement":{"position":0.5,"side":"above","offset":0}}]
    });
    let result = execute_request(json!({"op":"create_graph","id":"diagnostic-graph","spec":spec,"include_diagnostics":true})).unwrap();
    let findings = result["diagnostics"]["findings"].as_array().unwrap();
    assert!(findings.iter().any(|finding| finding["code"] == "GRAPH_LABEL_OVERLAP" && finding["entity_id"] == "e5" && finding["element_ids"].as_array().unwrap().iter().any(|id| id.as_str().unwrap().ends_with("-eb-e5"))));
    assert!(findings.iter().any(|finding| finding["code"] == "GRAPH_NODE_LABEL_WRAPPED" && finding["entity_id"] == "source" && finding["severity"] == "info"));
    spec["nodes"][0]["width"] = json!(64);
    spec["nodes"][0]["label_fit"] = json!("shrink");
    let result = execute_request(json!({"op":"create_graph","id":"diagnostic-graph","spec":spec,"include_diagnostics":true})).unwrap();
    assert!(result["diagnostics"]["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "GRAPH_NODE_LABEL_SHRINK_LIMIT" && finding["entity_id"] == "source" && finding["severity"] == "warning"));
    assert!(serde_json::to_vec(&result["diagnostics"]).unwrap().len() <= 32768);
}

#[test]
fn feedback_graph_mutations_return_final_diagnostics_outside_document_and_history() {
    let spec = boundary_feedback_graph();
    let document = execute_request(json!({"op":"create_presentation","id":"diagnostic-session","title":"Diagnostics","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":spec})).unwrap();
    assert!(inserted["document"].get("diagnostics").is_none());
    assert!(inserted["receipt"].get("diagnostics").is_none());
    assert_eq!(inserted["diagnostics"]["status"], "complete");
    assert!(inserted["diagnostics"]["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "GRAPH_LABEL_BORDER_OVERLAP" && finding["slide_id"] == "slide-1" && finding["graph_id"] == "flow"));
    let unchanged = execute_request(json!({"op":"apply_graph","document":inserted["document"],"expected_revision":1,"slide_id":"slide-1","id":"flow","operations":[{"op":"move","ids":["source"],"dx":0,"dy":0}]})).unwrap();
    assert!(unchanged["receipt"].is_null());
    assert_eq!(unchanged["document"], inserted["document"]);
    assert_eq!(unchanged["diagnostics"], inserted["diagnostics"]);
    let bounded = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[
        {"op":"add_graph","slide_id":"slide-1","id":"bounded","spec":spec,"layout":{"x":24,"y":36,"width":1080,"height":512,"show_title":false}},
        {"op":"set_slide_background","slide_id":"slide-1","color":"F0F0F0"}
    ]})).unwrap();
    assert_eq!(bounded["diagnostics"]["status"], "complete");
    let label = graph_child(&bounded["document"]["deck"]["slides"][0]["elements"][0], "-et-boundary");
    let finding = bounded["diagnostics"]["findings"].as_array().unwrap().iter().find(|finding| finding["code"] == "GRAPH_LABEL_BORDER_OVERLAP").unwrap();
    assert_eq!(finding["bounds"], json!(graph_rect(label)));
    assert_eq!(finding["graph_id"], "bounded");
    let undone = execute_request(json!({"op":"undo_transaction","document":bounded["document"],"expected_revision":1,"receipt":bounded["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], document["hash"]);
}

#[test]
fn feedback_preflight_suppresses_only_verified_own_graph_badge_pairs() {
    let spec = json!({"version":1,"title":"Known badges","show_title":false,
        "nodes":[{"id":"source","label":"Source","x":64,"y":160,"width":160,"height":80},{"id":"target","label":"Target","x":560,"y":160,"width":160,"height":80}],
        "edges":[{"id":"flow","source":"source","target":"target","source_port":"right","target_port":"left","badge":{"number":5}}]
    });
    let document = execute_request(json!({"op":"create_presentation","id":"badge-provenance","title":"Known badges","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"known","spec":spec})).unwrap();
    let report = execute_request(json!({"op":"preflight_presentation","document":inserted["document"]})).unwrap();
    assert!(!report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONNECTOR_BADGE_OVERLAP"));
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"badge-native","base64":saved["base64"]})).unwrap();
    let report = execute_request(json!({"op":"preflight_presentation","document":opened["document"]})).unwrap();
    assert!(!report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONNECTOR_BADGE_OVERLAP"));
    let rendered = execute_request(json!({"op":"create_graph","id":"known","spec":spec})).unwrap();
    let unmanaged = execute_request(json!({"op":"new_document","id":"unmanaged-badge","deck":deck(rendered)})).unwrap();
    let report = execute_request(json!({"op":"preflight_presentation","document":unmanaged})).unwrap();
    assert!(report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONNECTOR_BADGE_OVERLAP"));
    let badge_id = graph_child(&inserted["document"]["deck"]["slides"][0]["elements"][0], "-eb-flow")["id"].clone();
    let changed = execute_request(json!({"op":"apply_operations","document":inserted["document"],"expected_revision":1,"expected_hash":inserted["document"]["hash"],"operations":[{"op":"set_text_style","slide_id":"slide-1","ids":[badge_id],"style":{"bold":false}}]})).unwrap();
    assert_eq!(changed["document"]["parts"][0]["stale"], true);
    let report = execute_request(json!({"op":"preflight_presentation","document":changed["document"]})).unwrap();
    assert!(report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONNECTOR_BADGE_OVERLAP"));
    fn normalize(value: &mut Value) {
        match value {
            Value::Number(number) => if let Some(value) = number.as_f64() { if value.fract() == 0.0 { *number = (value as i64).into(); } },
            Value::Array(values) => for value in values { normalize(value); },
            Value::Object(values) => for value in values.values_mut() { normalize(value); },
            _ => {},
        }
    }
    use sha2::{Digest, Sha256};
    let mut forged_render = changed["document"]["deck"]["slides"][0]["elements"][0].clone();
    for field in ["x", "y", "width", "height"] { forged_render.as_object_mut().unwrap().remove(field); }
    normalize(&mut forged_render);
    let forged_hash = format!("{:x}", Sha256::digest(serde_json::to_vec(&forged_render).unwrap()));
    let forged = execute_request(json!({"op":"transaction","document":changed["document"],"transaction":{"expected_revision":2,"expected_hash":changed["document"]["hash"],"operations":[
        {"op":"replace","path":"/parts/0/render_sha256","value":forged_hash}
    ]}})).unwrap();
    assert_eq!(forged["document"]["parts"][0]["stale"], false);
    let report = execute_request(json!({"op":"preflight_presentation","document":forged["document"]})).unwrap();
    assert!(report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONNECTOR_BADGE_OVERLAP"));
    let badge_index = inserted["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().position(|element| element["id"].as_str().unwrap().ends_with("-eb-flow")).unwrap();
    let rich = execute_request(json!({"op":"transaction","document":inserted["document"],"transaction":{"expected_revision":1,"expected_hash":inserted["document"]["hash"],"operations":[
        {"op":"add","path":format!("/deck/slides/0/elements/0/children/{badge_index}/format/paragraphs"),"value":[{"runs":[{"text":"5","style":{"bold":false,"color":"FFFFFF"}}]}]}
    ]}})).unwrap();
    let mut rich_render = rich["document"]["deck"]["slides"][0]["elements"][0].clone();
    for field in ["x", "y", "width", "height"] { rich_render.as_object_mut().unwrap().remove(field); }
    normalize(&mut rich_render);
    let rich_hash = format!("{:x}", Sha256::digest(serde_json::to_vec(&rich_render).unwrap()));
    let rich = execute_request(json!({"op":"transaction","document":rich["document"],"transaction":{"expected_revision":2,"expected_hash":rich["document"]["hash"],"operations":[
        {"op":"replace","path":"/parts/0/render_sha256","value":rich_hash}
    ]}})).unwrap();
    assert_eq!(rich["document"]["parts"][0]["stale"], false);
    let report = execute_request(json!({"op":"preflight_presentation","document":rich["document"]})).unwrap();
    assert!(report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONNECTOR_BADGE_OVERLAP"));
    let foreign = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[
        {"op":"add_elements","slide_id":"slide-1","elements":[{"type":"connector","id":"foreign-route","x":288,"y":344,"width":336,"height":0.01,"color":"@accent2","stroke_width":2,"arrow":true}]},
        {"op":"add_graph","slide_id":"slide-1","id":"known","spec":spec}
    ]})).unwrap();
    let report = execute_request(json!({"op":"preflight_presentation","document":foreign["document"]})).unwrap();
    assert!(report["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "CONNECTOR_BADGE_OVERLAP" && finding["element_ids"].as_array().unwrap().contains(&json!("foreign-route"))));
}

#[test]
fn feedback_titleless_manual_waypoints_follow_the_removed_header_band() {
    let mut graph = graph();
    graph["nodes"][1]["y"] = json!(160); graph["nodes"][1]["height"] = json!(96);
    graph["edges"][0]["route"] = json!("manual"); graph["edges"][0]["waypoints"] = json!([[400,208]]);
    graph["edges"][0]["label"] = json!("");
    let part = json!({"version":1,"preset":"diagram/custom","title":graph["title"],"subtitle":graph["subtitle"],"data":{"kind":"diagram","graph":graph},"layout":{"x":0,"y":0,"width":1152,"height":424,"show_title":false}});
    let rendered = execute_request(json!({"op":"create_part","id":"manual-titleless","spec":part})).unwrap();
    let connector = graph_child(&rendered, "-e-request");
    for point in connector["routing"]["points"].as_array().unwrap() {
        let vertical = connector["y"].as_f64().unwrap() + point[1].as_f64().unwrap() * connector["height"].as_f64().unwrap();
        assert!((vertical - 120.0).abs() < 0.001, "{connector}");
    }
}

#[test]
fn feedback_explicit_overlap_policy_preserves_default_and_rejects_strict_collision() {
    let mut spec = feedback_graph();
    let original = execute_request(json!({"op":"create_graph","id":"feedback","spec":spec})).unwrap();
    let label = graph_child(&original, "-et-e1");
    for (field, expected) in [("x",240.0),("y",90.0),("width",168.0),("height",28.0)] { assert_eq!(label[field], expected); }
    spec["edges"][0]["label_placement"]["on_overlap"] = json!("warn");
    assert_eq!(execute_request(json!({"op":"create_graph","id":"feedback","spec":spec})).unwrap(), original);
    let typed: aislide_core::graphs::GraphSpec = serde_json::from_value(spec.clone()).unwrap();
    assert_eq!(typed.edges[0].label_placement.as_ref().unwrap().on_overlap, aislide_core::graphs::GraphLabelOverlap::Warn);
    assert!(serde_json::to_value(typed).unwrap()["edges"][0]["label_placement"].get("on_overlap").is_none());
    for value in [json!("ignore"), Value::Null, json!(true), json!({})] {
        let mut invalid = spec.clone(); invalid["edges"][0]["label_placement"]["on_overlap"] = value;
        assert!(serde_json::from_value::<aislide_core::graphs::GraphSpec>(invalid).is_err());
    }
    spec["edges"][0]["label_placement"]["on_overlap"] = json!("error");
    aislide_core::graphs::validate(&serde_json::from_value(spec.clone()).unwrap()).unwrap();
    let error = execute_request(json!({"op":"create_graph","id":"feedback","spec":spec})).unwrap_err().to_string();
    for expected in ["e1", "-n-xdr", "-n-isoc", "-eb-e1", "offset"] { assert!(error.contains(expected), "missing {expected}: {error}"); }
}

#[test]
fn feedback_strict_labels_accept_clear_frames_and_report_headers_and_prior_labels() {
    let mut spec = graph();
    spec["nodes"][1]["y"] = json!(160); spec["nodes"][1]["height"] = json!(96);
    spec["edges"][0]["label_placement"] = json!({"position":0.5,"side":"above","offset":8,"on_overlap":"error"});
    let strict = execute_request(json!({"op":"create_graph","id":"clear-strict","spec":spec})).unwrap();
    assert_eq!(graph_rect(graph_child(&strict, "-et-request")), [377.5,172.0,53.0,28.0]);
    let document = execute_request(json!({"op":"create_presentation","id":"strict-history","title":"Strict labels","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":spec})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"strict-open","base64":saved["base64"]})).unwrap();
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    assert_eq!(opened["document"]["parts"][0]["spec"]["data"]["graph"]["edges"][0]["label_placement"]["on_overlap"], "error");
    let mut repeated = spec.clone();
    let mut second = spec["edges"][0].clone(); second["id"] = json!("second");
    repeated["edges"].as_array_mut().unwrap().push(second);
    let error = execute_request(json!({"op":"create_graph","id":"prior-label","spec":repeated})).unwrap_err().to_string();
    assert!(error.contains("edge 'request'") && error.contains("-et-second"), "{error}");
    spec["groups"] = json!([{"id":"boundary","label":"Boundary","x":0,"y":88,"width":1000,"height":400}]);
    spec["edges"][0]["label_placement"]["offset"] = json!(80);
    let error = execute_request(json!({"op":"create_graph","id":"header-collision","spec":spec})).unwrap_err().to_string();
    assert!(error.contains("request") && error.contains("-g-boundary"), "{error}");
}

#[test]
fn feedback_strict_icon_labels_ignore_transparent_anchors_but_check_visible_text() {
    let mut spec = graph();
    spec["nodes"][0]["height"] = json!(160); spec["nodes"][0]["font_size"] = json!(12);
    spec["nodes"][0]["presentation"] = json!("icon"); spec["nodes"][0]["icon"] = node_icon("#007a4d");
    spec["nodes"][1]["height"] = json!(160); spec["nodes"][1]["y"] = json!(160);
    spec["edges"][0]["label_placement"] = json!({"position":0,"side":"above","offset":8,"on_overlap":"error"});
    let rendered = execute_request(json!({"op":"create_graph","id":"icon-clear","spec":spec})).unwrap();
    let anchor = graph_child(&rendered, "-n-client");
    assert!(rects_overlap(graph_rect(graph_child(&rendered, "-et-request")), graph_rect(anchor)));
    assert!(!rects_overlap(graph_rect(graph_child(&rendered, "-et-request")), text_frame(anchor)));
    spec["edges"][0]["label_placement"] = json!({"position":0,"side":"below","offset":20,"on_overlap":"error"});
    let error = execute_request(json!({"op":"create_graph","id":"icon-text","spec":spec})).unwrap_err().to_string();
    assert!(error.contains("-n-client") && !error.contains("-nt-client"), "{error}");
}

#[test]
fn review_strict_collision_checks_later_warn_labels_in_both_orders_atomically() {
    let mut spec = graph();
    spec["nodes"][1]["y"] = json!(160); spec["nodes"][1]["height"] = json!(96);
    spec["edges"][0]["label_placement"] = json!({"position":0.5,"side":"above","offset":8,"on_overlap":"error"});
    let document = execute_request(json!({"op":"create_presentation","id":"review-strict","title":"Strict labels","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":spec})).unwrap();
    let before = inserted["document"].clone();
    let mut second = spec["edges"][0].clone(); second["id"] = json!("second");
    second["label_placement"]["on_overlap"] = json!("warn");
    spec["edges"].as_array_mut().unwrap().push(second);
    for reverse in [false, true] {
        let mut candidate = spec.clone();
        if reverse { candidate["edges"].as_array_mut().unwrap().reverse(); }
        let error = execute_request(json!({"op":"create_graph","id":"review-order","spec":candidate})).unwrap_err().to_string();
        assert!(error.contains("request") && error.contains("-et-second"), "{error}");
        let error = execute_request(json!({"op":"update_graph","document":before,"expected_revision":1,"slide_id":"slide-1","id":"flow","spec":candidate})).unwrap_err().to_string();
        assert!(error.contains("request") && error.contains("-et-second"), "{error}");
        let unchanged = execute_request(json!({"op":"apply_graph","document":before,"expected_revision":1,"slide_id":"slide-1","id":"flow","operations":[{"op":"move","ids":["api"],"dx":0,"dy":0}]})).unwrap();
        assert_eq!(unchanged["document"], before); assert!(unchanged["receipt"].is_null());
        let undone = execute_request(json!({"op":"undo_transaction","document":before,"expected_revision":1,"receipt":inserted["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"], document["hash"]);
    }
}

#[test]
fn feedback_native_roundtrip_undo_and_strict_failure_are_atomic() {
    let spec = feedback_graph();
    let document = execute_request(json!({"op":"create_presentation","id":"feedback-history","title":"Feedback history","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":spec})).unwrap();
    let before = inserted["document"].clone();
    let preflight = execute_request(json!({"op":"preflight_presentation","document":before})).unwrap();
    // These node/label frames overlap, but their positioned text does not.
    assert!(!preflight["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "TEXT_OVERLAP" && finding["element_ids"].as_array().unwrap().iter().any(|id| id.as_str().unwrap().ends_with("-et-e1"))), "{preflight}");
    let mut strict = spec.clone(); strict["edges"][0]["label_placement"]["on_overlap"] = json!("error");
    let error = execute_request(json!({"op":"update_graph","document":before,"expected_revision":1,"slide_id":"slide-1","id":"flow","spec":strict})).unwrap_err().to_string();
    assert!(error.contains("e1") && error.contains("-n-xdr"), "{error}");
    let unchanged = execute_request(json!({"op":"apply_graph","document":before,"expected_revision":1,"slide_id":"slide-1","id":"flow","operations":[{"op":"move","ids":["ws"],"dx":0,"dy":0}]})).unwrap();
    assert_eq!(unchanged["document"], before); assert!(unchanged["receipt"].is_null());
    let saved = execute_request(json!({"op":"export_presentation","document":before})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"feedback-open","base64":saved["base64"]})).unwrap();
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    assert_eq!(opened["document"]["parts"][0]["spec"], before["parts"][0]["spec"]);
    let original = &before["deck"]["slides"][0]["elements"][0];
    let restored = &opened["document"]["deck"]["slides"][0]["elements"][0];
    assert_eq!(original["children"].as_array().unwrap().iter().filter(|child| child["id"].as_str().unwrap().contains("-eb-")).count(), 5);
    for suffix in ["-et-e1", "-et-e3", "-et-e5"] {
        let source = graph_child(original, suffix); let native = graph_child(restored, suffix);
        assert_eq!(source["text"], native["text"]);
        for (expected, actual) in graph_rect(source).iter().zip(graph_rect(native)) { assert!((expected - actual).abs() <= 1.0 / 9525.0); }
        assert!((source["font_size"].as_f64().unwrap() - native["font_size"].as_f64().unwrap()).abs() <= 0.02);
    }
    for suffix in ["-nt-ws", "-nd-ws", "-nt-lake", "-nd-isoc", "-gt-portal"] {
        let source = embedded_label(original, suffix); let native = embedded_label(restored, suffix);
        assert_eq!(source["text"], native["text"]);
        assert!((source["font_size"].as_f64().unwrap() - native["font_size"].as_f64().unwrap()).abs() <= 0.02, "{suffix}");
        let (source_shape, native_shape) = (nested_child(original, source["shape"].as_str().unwrap()), nested_child(restored, source["shape"].as_str().unwrap()));
        for (expected, actual) in text_frame(source_shape).iter().zip(text_frame(native_shape)) { assert!((expected - actual).abs() <= 2.0 / 9525.0, "{suffix}"); }
    }
    let mut updated_spec = spec.clone(); updated_spec["nodes"][4]["detail"] = json!("確認待ち");
    let updated = execute_request(json!({"op":"update_graph","document":opened["document"],"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":updated_spec})).unwrap();
    let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":1,"receipt":updated["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], opened["document"]["hash"]);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], saved["base64"]);
    let undone_insert = execute_request(json!({"op":"undo_transaction","document":before,"expected_revision":1,"receipt":inserted["receipt"]})).unwrap();
    assert_eq!(undone_insert["document"]["hash"], document["hash"]);
}

#[test]
fn review_strict_collision_checks_automatic_fallback_in_both_orders() {
    let mut spec = json!({"version":1,"title":"Strict fallback","show_title":false,
        "groups":[{"id":"boundary","label":"Boundary","x":0,"y":0,"width":420,"height":160}],
        "nodes":[
            {"id":"source","label":"A","x":8,"y":40,"width":120,"height":112,"group":"boundary"},
            {"id":"target","label":"B","x":292,"y":40,"width":120,"height":112,"group":"boundary"}
        ],"edges":[
            {"id":"above","source":"source","target":"target","source_port":"right","target_port":"left","label":"ABCDEFGHIJKLMNOPQ","label_placement":{"position":0.5,"side":"above","offset":8}},
            {"id":"below","source":"source","target":"target","source_port":"right","target_port":"left","label":"ABCDEFGHIJKLMNOPQ","label_placement":{"position":0.5,"side":"below","offset":8}},
            {"id":"automatic","source":"source","target":"target","source_port":"right","target_port":"left","label":"R"}
        ]});
    let warning = execute_request(json!({"op":"create_graph","id":"review-fallback","spec":spec})).unwrap();
    let automatic = graph_rect(graph_child(&warning, "-et-automatic"));
    assert!(["-et-above", "-et-below"].iter().any(|suffix| rects_overlap(automatic, graph_rect(graph_child(&warning, suffix)))));
    for index in [0, 1] { spec["edges"][index]["label_placement"]["on_overlap"] = json!("error"); }
    let document = execute_request(json!({"op":"create_presentation","id":"review-fallback-document","title":"Strict fallback","setup":{"design_preset":"none"}})).unwrap();
    for reverse in [false, true] {
        let mut candidate = spec.clone();
        if reverse { candidate["edges"].as_array_mut().unwrap().reverse(); }
        let error = execute_request(json!({"op":"create_graph","id":"review-fallback","spec":candidate})).unwrap_err().to_string();
        assert!(error.contains("-et-automatic"), "{error}");
        let error = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{
            "op":"add_graph","slide_id":"slide-1","id":"review-fallback","spec":candidate,"layout":{"x":24,"y":36,"width":1080,"height":512,"show_title":false}
        }]})).unwrap_err().to_string();
        assert!(error.contains("-et-automatic"), "{error}");
    }
}

#[test]
fn review_strict_collision_checks_badges_inside_nested_groups() {
    let mut spec = graph(); spec["show_title"] = json!(false);
    spec["groups"] = json!([
        {"id":"outer","label":"Outer","x":0,"y":0,"width":1000,"height":500},
        {"id":"inner","label":"Inner","x":16,"y":56,"width":960,"height":400,"parent":"outer"}
    ]);
    for node in spec["nodes"].as_array_mut().unwrap() { node["group"] = json!("inner"); node["y"] = json!(160); node["height"] = json!(96); }
    spec["edges"][0]["label_placement"] = json!({"position":0.5,"side":"above","offset":8});
    let mut second = spec["edges"][0].clone(); second["id"] = json!("second"); second["label"] = json!("");
    second.as_object_mut().unwrap().remove("label_placement"); second["badge"] = json!({"number":2,"position":0.5,"size":24});
    spec["edges"].as_array_mut().unwrap().push(second);
    let warning = execute_request(json!({"op":"create_graph","id":"review-nested","spec":spec})).unwrap();
    assert!(rects_overlap(graph_rect(graph_child(&warning, "-et-request")), graph_rect(graph_child(&warning, "-eb-second"))));
    spec["edges"][0]["label_placement"]["on_overlap"] = json!("error");
    for reverse in [false, true] {
        let mut candidate = spec.clone();
        if reverse { candidate["edges"].as_array_mut().unwrap().reverse(); }
        let error = execute_request(json!({"op":"create_graph","id":"review-nested","spec":candidate})).unwrap_err().to_string();
        assert!(error.contains("request") && error.contains("-eb-second"), "{error}");
    }
}

fn graph_rect(element: &Value) -> [f64; 4] {
    ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap())
}

fn rects_overlap(left: [f64; 4], right: [f64; 4]) -> bool {
    left[0] < right[0] + right[2] && left[0] + left[2] > right[0]
        && left[1] < right[1] + right[3] && left[1] + left[3] > right[1]
}

#[test]
fn feedback_automatic_labels_stay_near_routes_inside_the_common_group() {
    let spec = feedback_graph();
    let rendered = execute_request(json!({"op":"create_graph","id":"feedback-auto","spec":spec})).unwrap();
    for suffix in ["-et-e3", "-et-e5"] {
        let label = graph_child(&rendered, suffix);
        let [left, top, width, height] = graph_rect(label);
        assert!(left >= 716.0 && left + width <= 1112.0 && top >= 60.0 && top + height <= 300.0, "outside common group body: {label}");
        assert!(label["font_size"].as_f64().unwrap() >= 12.0);
        for node in spec["nodes"].as_array().unwrap() { assert!(!rects_overlap(graph_rect(label), graph_rect(node)), "{suffix} overlaps {}: {label}", node["id"]); }
        for badge in rendered["children"].as_array().unwrap().iter().filter(|child| child["id"].as_str().unwrap().contains("-eb-")) {
            assert!(!rects_overlap(graph_rect(label), graph_rect(badge)), "{suffix} overlaps {}", badge["id"]);
        }
        // e3 stays beside its route. e5 has no one-line position in the 26px between its nodes: since issue 141 it is not broken into a
        // column of single characters there, but sits on one line right above the two nodes, over the gap that its route crosses.
        assert!(top + height >= if suffix == "-et-e3" { 172.0 } else { 84.0 }, "label has drifted from its own route: {label}");
        if suffix == "-et-e5" { assert!(width == 48.0 && (left + width / 2.0 - 917.0).abs() <= 13.0, "one line over the gap between the nodes: {label}"); }
    }
    assert!(!rects_overlap(graph_rect(graph_child(&rendered, "-et-e3")), graph_rect(graph_child(&rendered, "-et-e5"))));
    let typed: aislide_core::model::Deck = serde_json::from_value(deck(rendered.clone())).unwrap();
    let report = aislide_core::layout::measure_layout(&typed).unwrap();
    assert!(report.measurements.iter().filter(|entry| entry.element_id.contains("-et-")).all(|entry| !entry.overflow && entry.missing_glyphs == 0));
    for suffix in ["-et-e3", "-et-e5"] { println!("{suffix}: {}", graph_child(&rendered, suffix)); }
}

#[test]
fn feedback_automatic_labels_without_clear_space_keep_a_bounded_fallback() {
    let spec = json!({"version":1,"title":"Crowded group","show_title":false,
        "groups":[{"id":"boundary","label":"Boundary","x":0,"y":0,"width":420,"height":160}],
        "nodes":[
            {"id":"source","label":"A","x":8,"y":40,"width":200,"height":112,"group":"boundary"},
            {"id":"target","label":"B","x":212,"y":40,"width":200,"height":112,"group":"boundary"}
        ],"edges":[{"id":"crowded","source":"source","target":"target","source_port":"right","target_port":"left","label":"R"}]});
    let rendered = execute_request(json!({"op":"create_graph","id":"fallback","spec":spec})).unwrap();
    let label = graph_child(&rendered, "-et-crowded");
    let [left, top, width, height] = graph_rect(label);
    assert!(left >= 8.0 && left + width <= 412.0 && top >= 40.0 && top + height <= 152.0);
    assert!(width >= 12.0 && height >= 12.0 && label["font_size"].as_f64().unwrap() >= 12.0);
    assert!(spec["nodes"].as_array().unwrap().iter().any(|node| rects_overlap(graph_rect(label), graph_rect(node))));
    assert!((top + height / 2.0 - 96.0).abs() <= height / 2.0 + 24.0);
}

#[test]
fn feedback_cylinder_text_excludes_the_cap_without_moving_nodes_or_connections() {
    let spec = feedback_graph();
    let rendered = execute_request(json!({"op":"create_graph","id":"feedback-cylinder","spec":spec})).unwrap();
    for node_id in ["ws", "lake"] {
        let node = graph_child(&rendered, &format!("-n-{node_id}"));
        let [left, top, width, height] = graph_rect(node);
        assert_eq!([top, width, height], [84.0, 180.0, 96.0]);
        let [text_left, text_top, text_width, text_height] = text_frame(node);
        assert!(text_top >= top + height * 0.3, "text overlaps cylinder cap: {node}");
        assert!(text_left >= left && text_left + text_width <= left + width && text_top + text_height <= top + height);
        for role in ["nt", "nd"] { assert!(embedded_label(&rendered, &format!("-{role}-{node_id}"))["font_size"].as_f64().unwrap() >= 12.0); }
    }
    let typed: aislide_core::graphs::GraphSpec = serde_json::from_value(spec).unwrap();
    assert_eq!(aislide_core::graphs::endpoint(&typed.nodes[3], aislide_core::graphs::Port::Bottom, &typed.nodes[5]), (814.0, 180.0, 3));
}

#[test]
fn feedback_cjk_soft_widow_is_fitted_without_changing_text_or_heading() {
    let mut spec = feedback_graph();
    // The default wrap keeps the detail size and accepts the single soft glyph on the last line; shrink reflows it.
    let kept = execute_request(json!({"op":"create_graph","id":"feedback-widow","spec":spec})).unwrap();
    assert!((embedded_label(&kept, "-nd-isoc")["font_size"].as_f64().unwrap() - 14.4).abs() < 1e-9);
    spec["nodes"][1]["detail_fit"] = json!("shrink");
    let rendered = execute_request(json!({"op":"create_graph","id":"feedback-widow","spec":spec})).unwrap();
    let detail = embedded_label(&rendered, "-nd-isoc");
    assert_eq!(detail["text"], "ケース・自動化・ワークブック");
    assert_eq!(embedded_label(&rendered, "-nt-isoc")["font_size"], 18.0);
    assert!((12.0..14.4).contains(&detail["font_size"].as_f64().unwrap()), "single soft glyph should be reflowed: {detail}");
    let (lines, overflow, _) = measured_lines(&rendered, "-n-isoc");
    assert_eq!(lines, 2, "heading plus a one-line detail"); assert!(!overflow);
}

#[test]
fn feedback_cjk_intentional_newline_short_details_and_floor_are_retained() {
    for (detail, width, size) in [("ケース・自動化・ワークブッ\nク",240,14.4), ("未確認",240,14.4), ("Short detail",240,14.4), ("ワークブッ",64,12.0)] {
        let spec = json!({"version":1,"title":"Detail boundary","nodes":[{"id":"detail","label":"A","detail":detail,"detail_font_size":size,"x":80,"y":100,"width":width,"height":120}]});
        let rendered = execute_request(json!({"op":"create_graph","id":"feedback-detail","spec":spec})).unwrap();
        let body = embedded_label(&rendered, "-nd-detail");
        assert_eq!(body["text"], detail); assert_eq!(body["font_size"], size);
    }
}

#[test]
fn review_bounded_layout_refits_cjk_soft_widow_after_final_geometry() {
    let spec = json!({"version":1,"title":"Final detail fitting","show_title":false,
        "nodes":[{"id":"detail","label":"A","detail":"ケース・自動化・ワークブック","detail_fit":"shrink","x":80,"y":100,"width":240,"height":120}]});
    let original = execute_request(json!({"op":"create_graph","id":"review-widow","spec":spec})).unwrap();
    let original_size = embedded_label(&original, "-nd-detail")["font_size"].as_f64().unwrap();
    let layout = json!({"x":24,"y":36,"width":1080,"height":512,"show_title":false});
    let part = json!({"version":1,"preset":"diagram/custom","title":spec["title"],"data":{"kind":"diagram","graph":spec},"layout":layout});
    let bounded = execute_request(json!({"op":"create_part","id":"review-widow","spec":part})).unwrap();
    let document = execute_request(json!({"op":"create_presentation","id":"review-widow-document","title":"Final detail fitting","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{
        "op":"add_graph","slide_id":"slide-1","id":"review-widow","spec":spec,"layout":layout
    }]})).unwrap();
    for rendered in [&bounded, &inserted["document"]["deck"]["slides"][0]["elements"][0]] {
        let detail = embedded_label(rendered, "-nd-detail");
        let heading = embedded_label(rendered, "-nt-detail");
        assert_eq!(detail["text"], spec["nodes"][0]["detail"]);
        assert_eq!(heading["font_size"], embedded_label(&original, "-nt-detail")["font_size"]);
        let size = detail["font_size"].as_f64().unwrap();
        assert!((12.0..original_size).contains(&size), "final soft widow was not refitted: {detail}");
        assert!(size <= heading["font_size"].as_f64().unwrap());
        let shape = graph_child(rendered, "-n-detail");
        let original_shape = graph_child(&original, "-n-detail");
        for (rect, expected) in [(graph_rect(shape), graph_rect(original_shape)), (text_frame(shape), text_frame(original_shape))] {
            let [left, top, width, height] = expected;
            for (actual, expected) in rect.iter().zip([left * 1080.0 / 1152.0, top, width * 1080.0 / 1152.0, height]) { assert!((actual - expected).abs() < 1e-9, "{rect:?}"); }
        }
        let (lines, overflow, missing) = measured_lines(rendered, "-n-detail");
        assert_eq!(lines, 2); assert!(!overflow); assert_eq!(missing, 0);
    }
}

#[test]
fn review_cjk_early_paragraph_widow_is_fitted_and_hard_lines_keep_their_size() {
    for (detail, width, size, expected_lines, shrink) in [
        ("ケース・自動化・ワークブック\nOK",240,14.4,2,true),
        ("ケース・自動化・ワークブッ\nク",240,14.4,2,false),
        ("ワークブッ\nOK",64,12.0,3,false),
    ] {
        let spec = json!({"version":1,"title":"Paragraph tails","show_title":false,
            "nodes":[{"id":"detail","label":"A","detail":detail,"detail_font_size":size,"detail_fit":"shrink","x":80,"y":100,"width":width,"height":160}]});
        let kept = execute_request(json!({"op":"create_graph","id":"review-paragraph","spec":{"version":1,"title":"Paragraph tails","show_title":false,
            "nodes":[{"id":"detail","label":"A","detail":detail,"detail_font_size":size,"x":80,"y":100,"width":width,"height":160}]}})).unwrap();
        assert_eq!(embedded_label(&kept, "-nd-detail")["font_size"], size, "the default wrap never reduces the detail");
        let rendered = execute_request(json!({"op":"create_graph","id":"review-paragraph","spec":spec})).unwrap();
        let body = embedded_label(&rendered, "-nd-detail");
        let fitted_size = body["font_size"].as_f64().unwrap();
        assert_eq!(body["text"], detail);
        assert_eq!(embedded_label(&rendered, "-nt-detail")["font_size"], 18.0);
        if shrink { assert!((12.0..size).contains(&fitted_size), "early paragraph widow was lost: {body}"); }
        else { assert_eq!(fitted_size, size); }
        let (lines, overflow, missing) = measured_lines(&rendered, "-n-detail");
        assert_eq!(lines, expected_lines + 1, "heading plus detail lines"); assert!(!overflow); assert_eq!(missing, 0);
    }
}

#[test]
fn review_bounded_layout_preserves_hard_lines_font_floor_and_unaffected_details() {
    for (detail, width, size, layout_width) in [
        ("ワークブッ\nク",240,14.4,1080), ("未確認",240,14.4,1080),
        ("Short detail",240,14.4,1080), ("ワークブッ",64,12.0,576),
    ] {
        let spec = json!({"version":1,"title":"Bounded paragraph controls",
            "nodes":[{"id":"detail","label":"A","detail":detail,"detail_font_size":size,"x":80,"y":100,"width":width,"height":160}]});
        let document = execute_request(json!({"op":"create_presentation","id":"review-bounded-controls","title":"Bounded paragraph controls","setup":{"design_preset":"none"}})).unwrap();
        let inserted = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{
            "op":"add_graph","slide_id":"slide-1","id":"flow","spec":spec,"layout":{"x":24,"y":36,"width":layout_width,"height":424,"show_title":false}
        }]})).unwrap();
        let rendered = &inserted["document"]["deck"]["slides"][0]["elements"][0];
        let body = embedded_label(rendered, "-nd-detail");
        assert_eq!(body["text"], detail); assert_eq!(body["font_size"], size);
        assert_eq!(embedded_label(rendered, "-nt-detail")["font_size"], 18.0);
        let typed: aislide_core::model::Deck = serde_json::from_value(deck(rendered.clone())).unwrap();
        let report = aislide_core::layout::measure_layout(&typed).unwrap();
        assert!(report.measurements.iter().all(|entry| !entry.overflow && entry.missing_glyphs == 0));
    }
}

#[test]
fn graph_edge_styles_are_optional_bounded_and_rendered() {
    let original = graph();
    let legacy = execute_request(json!({"op":"create_graph","id":"edge-style","spec":original})).unwrap();
    let mut explicit = original.clone();
    for field in ["stroke_width", "label_color", "label_font_size"] { explicit["edges"][0][field] = Value::Null; }
    assert_eq!(execute_request(json!({"op":"create_graph","id":"edge-style","spec":explicit})).unwrap(), legacy);
    let typed: aislide_core::graphs::GraphSpec = serde_json::from_value(explicit).unwrap();
    let serialized = serde_json::to_value(typed).unwrap();
    for field in ["stroke_width", "label_color", "label_font_size"] { assert!(serialized["edges"][0].get(field).is_none()); }
    let mut styled = original.clone();
    styled["edges"][0]["stroke_width"] = json!(4.5);
    styled["edges"][0]["label_color"] = json!("C02040");
    styled["edges"][0]["label_font_size"] = json!(10);
    let rendered = execute_request(json!({"op":"create_graph","id":"edge-style","spec":styled})).unwrap();
    let children = rendered["children"].as_array().unwrap();
    let edge = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-e-request")).unwrap();
    let label = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-et-request")).unwrap();
    assert_eq!(edge["stroke_width"], 4.5);
    assert_eq!(label["color"], "C02040");
    assert_eq!(label["font_size"], 10.0);
    for (field, value) in [("stroke_width", json!(0.25)), ("stroke_width", json!(13)), ("label_font_size", json!(7)), ("label_font_size", json!(41)), ("label_color", json!("bad-color"))] {
        let mut invalid = original.clone(); invalid["edges"][0][field] = value;
        assert!(execute_request(json!({"op":"create_graph","id":"invalid-style","spec":invalid})).is_err(), "{field}");
    }
}

#[test]
fn graph_explicit_label_and_badge_positions_follow_the_route() {
    let mut spec = graph();
    spec["nodes"][1]["y"] = json!(160); spec["nodes"][1]["height"] = json!(96);
    spec["edges"][0]["label_font_size"] = json!(10);
    spec["edges"][0]["label_placement"] = json!({"position":0.25,"side":"above","offset":6});
    spec["edges"][0]["badge"] = json!({"number":8,"position":0.75,"size":24,"font_size":12,"fill":"FFFFFF","color":"C02040"});
    for side in ["above", "below"] {
        spec["edges"][0]["label_placement"]["side"] = json!(side);
        let rendered = execute_request(json!({"op":"create_graph","id":"positioned","spec":spec})).unwrap();
        let children = rendered["children"].as_array().unwrap();
        let label = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-et-request")).unwrap();
        assert_eq!(label["x"].as_f64().unwrap() + label["width"].as_f64().unwrap() / 2.0, 326.0);
        let facing_edge = if side == "above" { label["y"].as_f64().unwrap() + label["height"].as_f64().unwrap() } else { label["y"].as_f64().unwrap() };
        assert_eq!(facing_edge, if side == "above" { 202.0 } else { 214.0 });
        let badge = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-eb-request")).unwrap();
        assert_eq!(badge["type"], "shape"); assert_eq!(badge["preset"], "ellipse"); assert_eq!(badge["text"], "8");
        assert_eq!(badge["x"], 470.0); assert_eq!(badge["y"], 196.0); assert_eq!(badge["color"], "C02040");
        for (index, node) in spec["nodes"].as_array().unwrap().iter().enumerate() {
            let suffix = format!("-n-{}", node["id"].as_str().unwrap());
            let rendered_node = children.iter().find(|child| child["id"].as_str().unwrap().ends_with(&suffix)).unwrap();
            for field in ["x", "y", "width", "height"] { assert_eq!(rendered_node[field].as_f64(), spec["nodes"][index][field].as_f64()); }
        }
    }
    for (field, value) in [("label_placement", json!({"position":1.1,"side":"above"})), ("label_placement", json!({"position":0.5,"side":"above","offset":-1})), ("badge", json!({"number":0})), ("badge", json!({"number":100})), ("badge", json!({"number":1,"size":8}))] {
        let mut invalid = spec.clone(); invalid["edges"][0][field] = value;
        assert!(execute_request(json!({"op":"create_graph","id":"invalid-position","spec":invalid})).is_err());
    }
    spec["edges"][0]["label_placement"] = json!({"position":0.5,"side":"above","offset":128});
    spec["nodes"][0]["y"] = json!(88); spec["nodes"][1]["y"] = json!(88);
    assert!(execute_request(json!({"op":"create_graph","id":"outside-position","spec":spec})).is_err());
}

#[test]
fn graph_bounded_annotations_honor_declared_font_minimum_and_reopen() {
    for size in [8, 11] {
        let mut spec = graph();
        spec["edges"][0]["label_font_size"] = json!(size);
        spec["edges"][0]["badge"] = json!({"number":2,"position":0.75,"size":24,"font_size":size});
        spec["groups"] = json!([{"id":"boundary","label":"Boundary","x":0,"y":88,"width":1000,"height":400,"padding":8,"header_height":32,"header_font_size":size}]);
        for node in spec["nodes"].as_array_mut().unwrap() { node["group"] = json!("boundary"); }
        let document = execute_request(json!({"op":"create_presentation","id":"bounded-annotations","title":"Annotation size","setup":{"design_preset":"none"}})).unwrap();
        let inserted = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{
            "op":"add_graph","slide_id":"slide-1","id":"architecture","spec":spec,"layout":{"x":64,"y":144,"width":1152,"height":512,"show_title":true}
        }]})).unwrap();
        let children = inserted["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap();
        for suffix in ["-et-request", "-eb-request"] {
            let annotation = children.iter().find(|child| child["id"].as_str().unwrap().ends_with(suffix)).unwrap();
            assert_eq!(annotation["font_size"].as_f64(), Some(f64::from(size)), "{suffix}");
        }
        assert_eq!(embedded_label(&inserted["document"]["deck"]["slides"][0]["elements"][0], "-gt-boundary")["font_size"].as_f64(), Some(f64::from(size)));
        let mut bounded = json!({"version":1,"preset":"diagram/custom","title":spec["title"],"subtitle":spec["subtitle"],"data":{"kind":"diagram","graph":spec},"layout":{"x":64,"y":144,"width":576,"height":512,"show_title":true}});
        bounded["data"]["graph"]["edges"][0]["badge"] = Value::Null;
        let compact = execute_request(json!({"op":"create_part","id":"compact-annotations","spec":bounded})).unwrap();
        let compact_children = compact["children"].as_array().unwrap();
        let compact_label = compact_children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-et-request")).unwrap();
        let compact_size = compact_label["font_size"].as_f64().unwrap();
        assert!((8.0..=f64::from(size)).contains(&compact_size));
        if size == 11 { assert!(compact_size < 11.0, "fixture must exercise fitting below 12px"); }
        for node in compact_children.iter().filter(|child| child["id"].as_str().unwrap().contains("-n-")) { assert!(node["font_size"].as_f64().unwrap() >= 12.0); }
        bounded["data"]["graph"]["nodes"][0]["label"] = json!("M".repeat(60));
        let error = execute_request(json!({"op":"create_part","id":"body-floor","spec":bounded})).unwrap_err().to_string();
        assert!(error.contains("12px"), "{error}");
        let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
        let reopened = execute_request(json!({"op":"open_presentation","id":"bounded-annotations-open","base64":saved["base64"]})).unwrap();
        assert_eq!(reopened["document"]["parts"][0]["stale"], false);
        assert_eq!(reopened["document"]["parts"][0]["spec"], inserted["document"]["parts"][0]["spec"]);
        let undone = execute_request(json!({"op":"undo_transaction","document":inserted["document"],"expected_revision":1,"receipt":inserted["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"], document["hash"]);
    }
}

#[test]
fn graph_group_spacing_controls_containment_header_and_layout() {
    let mut spec = graph();
    spec["groups"] = json!([{"id":"boundary","label":"Boundary","x":24,"y":120,"width":1000,"height":368,"padding":16,"header_height":24,"header_font_size":8}]);
    spec["nodes"][0]["y"] = json!(144);
    for node in spec["nodes"].as_array_mut().unwrap() { node["group"] = json!("boundary"); }
    let rendered = execute_request(json!({"op":"create_graph","id":"spacing","spec":spec})).unwrap();
    let frame = graph_child(&rendered, "-g-boundary");
    assert_eq!(text_frame(frame), [44.0, 128.0, 960.0, 12.0]);
    assert_eq!(frame["font_size"], 8.0); assert_eq!(embedded_label(&rendered, "-gt-boundary")["font_size"], 8.0);
    assert_eq!(frame["format"]["vertical"], "middle");
    let layout = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"layout","columns":2}]})).unwrap();
    assert_eq!(layout["nodes"][0]["x"], 182.0);
    assert_eq!(layout["nodes"][0]["y"], 260.0);
    let mut outside = spec.clone(); outside["nodes"][0]["y"] = json!(143);
    assert!(execute_request(json!({"op":"create_graph","id":"spacing-invalid","spec":outside})).is_err());
    for (field, value) in [("padding", -1), ("padding", 65), ("header_height", 10), ("header_font_size", 7), ("header_font_size", 40)] {
        let mut invalid = spec.clone(); invalid["groups"][0][field] = json!(value);
        assert!(execute_request(json!({"op":"create_graph","id":"spacing-invalid","spec":invalid})).is_err(), "{field}");
    }
}

#[test]
fn review_legacy_small_groups_accept_omitted_spacing_controls() {
    for height in [40, 48] {
        let mut spec = graph();
        spec["groups"] = json!([{"id":"empty","label":"Legacy","x":900,"y":88,"width":200,"height":height}]);
        let original = execute_request(json!({"op":"create_graph","id":"legacy-small","spec":spec})).unwrap();
        for field in ["padding", "header_height", "header_font_size"] { spec["groups"][0][field] = Value::Null; }
        assert_eq!(execute_request(json!({"op":"create_graph","id":"legacy-small","spec":spec})).unwrap(), original);
        let exported = execute_request(json!({"op":"export","deck":deck(original)})).unwrap();
        execute_request(json!({"op":"open_presentation","id":"legacy-small-open","base64":exported["base64"]})).unwrap();
    }
}

#[test]
fn graph_containment_errors_report_actual_and_required_bounds() {
    let mut spec = graph(); spec["show_title"] = json!(false);
    spec["groups"] = json!([{"id":"boundary","label":"Boundary","x":0,"y":10,"width":1000,"height":450,"padding":12,"header_height":30,"header_font_size":13}]);
    spec["nodes"][0]["group"] = json!("boundary"); spec["nodes"][0]["y"] = json!(40);
    execute_request(json!({"op":"create_graph","id":"contained","spec":spec})).unwrap();
    for (horizontal, vertical) in [(8,40), (48,39), (900,40), (48,390)] {
        let mut invalid = spec.clone(); invalid["nodes"][0]["x"] = json!(horizontal); invalid["nodes"][0]["y"] = json!(vertical);
        let message = execute_request(json!({"op":"create_graph","id":"outside-group","spec":invalid})).unwrap_err().to_string();
        for expected in ["graph node", "client", "boundary", "x >= 12", "y >= 40", "right <= 988", "bottom <= 448", "padding=12", "header_height=30"] {
            assert!(message.contains(expected), "missing {expected}: {message}");
        }
        assert!(message.contains(&format!("actual x={horizontal}, y={vertical}, width=200, height=96")), "{message}");
    }
    spec["groups"].as_array_mut().unwrap().push(json!({"id":"inner","label":"Inner","x":12,"y":39,"width":200,"height":100,"parent":"boundary"}));
    let message = execute_request(json!({"op":"create_graph","id":"outside-parent","spec":spec})).unwrap_err().to_string();
    for expected in ["graph group", "inner", "boundary", "y >= 40", "actual x=12, y=39"] { assert!(message.contains(expected), "missing {expected}: {message}"); }
}

fn deck(element: Value) -> Value {
    json!({"version":1,"title":"Graph fixture","width":1280,"height":720,"slides":[{"id":"slide","title":"Graph","background":"FFFFFF","notes":"Synthetic fixture","elements":[element]}]})
}

#[test]
fn graph_manual_routes_offsets_preserve_nodes_native_metadata_and_undo() {
    let mut spec = graph();
    spec["edges"][0]["route"] = json!("manual");
    spec["edges"][0]["waypoints"] = json!([[360,176],[440,248],[360,352],[480,400]]);
    spec["edges"][0]["source_offset"] = json!(-0.25);
    spec["edges"][0]["target_offset"] = json!(0.25);
    spec["edges"][0]["start_arrow"] = json!(true); spec["edges"][0]["dashed"] = json!(true);
    spec["edges"].as_array_mut().unwrap().push(graph()["edges"][0].clone());
    spec["edges"][1]["id"] = json!("parallel");
    let document = execute_request(json!({"op":"create_presentation","id":"manual-graph","title":"Manual graph","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"architecture","spec":spec})).unwrap();
    let original = &inserted["document"]["deck"]["slides"][0]["elements"][0];
    let children = original["children"].as_array().unwrap();
    let source = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-n-client")).unwrap();
    assert_eq!(source["x"], 48.0); assert_eq!(source["y"], 160.0);
    assert_eq!(source["visual"]["connection_sites"], json!([{"x":1.0,"y":0.25,"angle":0.0},{"x":1.0,"y":0.5,"angle":0.0}]));
    let edge = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-e-request")).unwrap();
    assert_eq!(edge["routing"]["custom"], true); assert_eq!(edge["routing"]["points"].as_array().unwrap().len(), 6);
    assert_eq!(edge["start"]["element_id"], source["id"]); assert_eq!(edge["start"]["site"], 0);
    let parallel = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-e-parallel")).unwrap();
    assert_eq!(parallel["start"]["element_id"], source["id"]); assert_eq!(parallel["start"]["site"], 1);
    assert_eq!(parallel["routing"].get("custom"), None);
    let typed: aislide_core::graphs::GraphSpec = serde_json::from_value(spec.clone()).unwrap();
    assert_eq!(aislide_core::graphs::edge_points(&typed.nodes[0], &typed.nodes[1], &typed.edges[0]), vec![[248.0,184.0],[360.0,176.0],[440.0,248.0],[360.0,352.0],[480.0,400.0],[560.0,340.0]]);
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap();
    assert!(xml.contains("<a:cxn ")); assert!(xml.contains("<a:custGeom>")); assert!(xml.contains("<a:lnTo>"));
    let opened = execute_request(json!({"op":"open_presentation","id":"manual-open","base64":saved["base64"]})).unwrap();
    let before = &opened["document"];
    assert_eq!(before["parts"][0]["stale"], false);
    assert_eq!(before["parts"][0]["spec"], inserted["document"]["parts"][0]["spec"]);
    let restored = before["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap();
    assert_eq!(restored.len(), children.len());
    for child in children {
        let native = restored.iter().find(|native| native["id"] == child["id"]).unwrap();
        for field in ["type", "preset", "visual", "routing", "start", "end", "arrow", "flip_v"] { assert_eq!(native[field], child[field], "{field}"); }
        for field in ["x", "y", "width", "height"] {
            assert!((native[field].as_f64().unwrap() - child[field].as_f64().unwrap()).abs() <= 1.0 / 9525.0, "{field}");
        }
    }
    let updated = execute_request(json!({"op":"apply_graph","document":before,"expected_revision":0,"slide_id":"slide-1","id":"architecture","operations":[{"op":"move","ids":["client","api"],"dx":16,"dy":8}]})).unwrap();
    assert_eq!(updated["document"]["parts"][0]["spec"]["data"]["graph"]["edges"][0]["waypoints"], json!([[376.0,184.0],[456.0,256.0],[376.0,360.0],[496.0,408.0]]));
    let updated_saved = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"manual-updated","base64":updated_saved["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["stale"], false);
    let unchanged = execute_request(json!({"op":"apply_graph","document":before,"expected_revision":0,"slide_id":"slide-1","id":"architecture","operations":[{"op":"move","ids":["client"],"dx":0,"dy":0}]})).unwrap();
    assert_eq!(unchanged["document"]["hash"], before["hash"]); assert!(unchanged["receipt"].is_null());
    let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":1,"receipt":updated["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], before["hash"]);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], saved["base64"]);
    let moved = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"move","ids":["client"],"dx":16,"dy":0}]})).unwrap();
    assert_eq!(moved["edges"][0]["waypoints"], json!([[360.0,176.0],[440.0,248.0],[360.0,352.0],[480.0,400.0]]));
}

#[test]
fn graph_manual_routes_and_offsets_reject_ambiguous_or_unsupported_input() {
    for edge in [
        json!({"route":"manual"}), json!({"waypoints":[[320,200]]}),
        json!({"route":"manual","waypoints":[[320,200],[320,200]]}),
        json!({"route":"manual","waypoints":[[320,80]]}),
        json!({"route":"manual","waypoints":[[1200,200]]}),
        json!({"route":"manual","waypoints":vec![[320,200];17]}),
        json!({"source_offset":0.51}), json!({"target_offset":-0.51}),
    ] {
        let mut spec = graph(); spec["edges"][0].as_object_mut().unwrap().extend(edge.as_object().unwrap().clone());
        assert!(execute_request(json!({"op":"create_graph","id":"invalid-manual","spec":spec})).is_err(), "{edge}");
    }
}

/// Several arrows at a database or a network begin side by side on its outline, in the drawing, in the file and in the file that is opened again.
#[test]
fn arrows_join_a_cylinder_and_a_cloud_beside_the_middle_of_a_side() {
    let number = |value: &Value| value.as_f64().unwrap();
    for (kind, preset) in [("cylinder", "can"), ("cloud", "cloud")] {
        for (port, other) in [("right", "left"), ("left", "right"), ("top", "bottom"), ("bottom", "top")] {
            let spec = json!({"version":1,"title":"Ports","show_title":false,"groups":[],
                "nodes":[{"id":"store","label":"Orders","kind":kind,"x":480,"y":200,"width":200,"height":96},
                    {"id":"app","label":"App","x":if port == "right" { 900 } else if port == "left" { 40 } else { 480 },"y":if port == "top" { 20 } else if port == "bottom" { 400 } else { 200 },"width":200,"height":96}],
                "edges":[{"id":"write","source":"app","target":"store","source_port":other,"target_port":port,"source_offset":-0.2,"target_offset":-0.2},
                    {"id":"read","source":"store","target":"app","source_port":port,"target_port":other,"source_offset":0.2,"target_offset":0.2}]});
            let graph = execute_request(json!({"op":"create_graph","id":"ports","spec":spec})).unwrap();
            let children = graph["children"].as_array().unwrap();
            let store = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-n-store")).unwrap();
            assert_eq!(store["preset"], preset);
            let sites = store["visual"]["connection_sites"].as_array().unwrap();
            assert_eq!(sites.len(), 2);
            let upright = matches!(port, "top" | "bottom");
            for (site, along) in sites.iter().zip([0.3, 0.7]) {
                let (along_side, inside) = if upright { (number(&site["x"]), number(&site["y"])) } else { (number(&site["y"]), number(&site["x"])) };
                assert_eq!(along_side, along, "{kind} {port}");
                let depth = if matches!(port, "right" | "bottom") { 1.0 - inside } else { inside };
                // The sides of a cylinder are straight there, its lid falls by a twelfth of 12 pixels, and a cloud is round everywhere.
                match (kind, upright) {
                    ("cylinder", false) => assert_eq!(depth, 0.0),
                    ("cylinder", true) => assert!((depth * 96.0 - 12.0 * (1.0 - 0.84_f64.sqrt())).abs() < 0.01, "{port} {depth}"),
                    _ => assert!((0.0..0.2).contains(&depth), "{port} {depth}"),
                }
            }
            let ends: Vec<_> = children.iter().filter(|child| child["type"] == "connector").map(|child| (number(&child["x"]), number(&child["y"]))).collect();
            assert!(ends.len() == 2 && ends[0] != ends[1], "{kind} {port}: {ends:?}");
            let exported = execute_request(json!({"op":"export","deck":deck(graph.clone())})).unwrap();
            let opened = execute_request(json!({"op":"open_presentation","id":"ports","base64":exported["base64"]})).unwrap();
            // The first warning says what an opened file is in general.
            assert_eq!(opened["warnings"].as_array().unwrap().len(), 1, "{kind} {port}: {}", opened["warnings"]);
            let again = opened["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().last().unwrap()["children"].as_array().unwrap().iter().find(|child| child["preset"] == preset).unwrap().clone();
            assert_eq!(again["visual"]["connection_sites"], store["visual"]["connection_sites"], "{kind} {port}");
        }
    }
}

#[test]
fn issue127_offset_endpoints_level_with_a_node_center_draw_straight_and_elbow_presets() {
    // Synthetic layout from the issue: the hub's right-side point at offset -0.4140625 lies at y = (0.5 - 0.4140625) * 512 = 44, level with
    // the center of the card's left side. Rounding the side position first put it 0.000256 px lower, and the connector frame, widened to
    // its 0.01 px floor, left the route [[0,0.0256],[1,0]] off its corners, which no DrawingML connector preset draws.
    let spec = |offset: f64, card_y: f64, route: &str| json!({"version":1,"title":"Repro","show_title":false,"groups":[],
        "nodes":[{"id":"hub","label":"Hub","kind":"rectangle","x":0,"y":0,"width":240,"height":512},
            {"id":"card","label":"Card","kind":"rectangle","x":400,"y":card_y,"width":752,"height":88}],
        "edges":[{"id":"e","source":"hub","target":"card","source_port":"right","target_port":"left","source_offset":offset,"route":route}]});
    let preset = |graph: &Value| {
        let exported = execute_request(json!({"op":"export","deck":deck(graph.clone())})).unwrap();
        let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
        let xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned();
        ["straightConnector1", "bentConnector3"].into_iter().find(|name| xml.contains(&format!("<a:prstGeom prst=\"{name}\""))).unwrap_or("none")
    };
    for route in ["straight", "elbow"] {
        // Exactly level, the card 0.004 px lower, and the hub's point 0.006 px lower: all closer than the frame floor, so one level line.
        for (offset, card_y) in [(-0.4140625, 0.0), (-0.4140625, 0.004), (44.006 / 512.0 - 0.5, 0.0)] {
            let label = format!("{route} offset={offset} card_y={card_y}");
            let graph = execute_request(json!({"op":"create_graph","id":"repro","spec":spec(offset, card_y, route)})).unwrap_or_else(|error| panic!("{label}: {error}"));
            let edge = graph_child(&graph, "-e-e");
            assert_eq!(edge["routing"]["points"], json!([[0.0, 0.0], [1.0, 0.0]]), "{label}");
            assert_eq!(edge["height"], 0.01, "{label}");
            assert!((edge["y"].as_f64().unwrap() - 44.0).abs() < 0.01 && edge["x"] == 240.0 && edge["width"] == 160.0, "{label}: {edge}");
            assert_eq!(preset(&graph), "straightConnector1", "{label}");
        }
        // Points 0.02 px apart are a real offset: the frame takes that height and the route still runs corner to corner.
        let graph = execute_request(json!({"op":"create_graph","id":"repro","spec":spec(-0.4140625, 0.02, route)})).unwrap();
        let edge = graph_child(&graph, "-e-e");
        let expected = if route == "straight" { json!([[0.0, 0.0], [1.0, 1.0]]) } else { json!([[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [1.0, 1.0]]) };
        assert_eq!(edge["routing"]["points"], expected, "{route}");
        assert!((edge["height"].as_f64().unwrap() - 0.02).abs() < 1e-9, "{route}: {edge}");
        assert_eq!(preset(&graph), if route == "straight" { "straightConnector1" } else { "bentConnector3" }, "{route}");
    }
    // The same on a vertical edge: the bottom-side point at offset -0.4140625 of a 1024 px side lies at x = 88, the center of the box below.
    let vertical = json!({"version":1,"title":"Repro","show_title":false,"groups":[],
        "nodes":[{"id":"top","label":"Top","kind":"rectangle","x":0,"y":0,"width":1024,"height":100},
            {"id":"box","label":"Box","kind":"rectangle","x":40,"y":300,"width":96,"height":100}],
        "edges":[{"id":"e","source":"top","target":"box","source_port":"bottom","target_port":"top","source_offset":-0.4140625,"route":"elbow"}]});
    let graph = execute_request(json!({"op":"create_graph","id":"repro","spec":vertical})).unwrap();
    let edge = graph_child(&graph, "-e-e");
    assert_eq!(edge["routing"]["points"], json!([[0.0, 0.0], [0.0, 1.0]]));
    assert_eq!([edge["x"].clone(), edge["width"].clone()], [json!(88.0), json!(0.01)]);
    // `diagram/custom` parts draw the same graph.
    let part = json!({"version":1,"preset":"diagram/custom","title":"Repro","data":{"kind":"diagram","graph":spec(-0.4140625, 0.0, "straight")}});
    assert!(execute_request(json!({"op":"create_part","id":"repro-part","spec":part})).is_ok());
}

fn node_icon(color: &str) -> Value {
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><rect width="32" height="16" fill="{color}"/></svg>"#);
    let picture = execute_request(json!({"op":"create_asset","id":"icon","base64":STANDARD.encode(svg),"mime_type":"image/svg+xml","alt":"Client icon","size":48})).unwrap();
    json!({"base64":picture["base64"],"mime_type":picture["mime_type"],"alt":picture["alt"]})
}

#[test]
fn graph_noop_update_preserves_other_parts_order_and_receipt() {
    let mut document = execute_request(json!({"op":"create_presentation","id":"graph-order","title":"Synthetic graph order","setup":{"design_preset":"none"}})).unwrap();
    for id in ["first", "second"] {
        let added = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":id,"spec":graph()})).unwrap();
        document = added["document"].clone();
    }
    for id in ["first", "second"] {
        for operation in ["update_graph", "apply_graph"] {
            let mut request = json!({"op":operation,"document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":id});
            if operation == "update_graph" { request["spec"] = graph(); }
            else { request["operations"] = json!([{"op":"move","ids":["client"],"dx":0,"dy":0}]); }
            let unchanged = execute_request(request).unwrap();
            assert_eq!(unchanged["document"], document, "{operation} on {id}");
            assert!(unchanged["receipt"].is_null(), "no-op must not clear session Redo");
        }
    }
}

#[test]
fn graph_updates_preserve_inserted_part_layout_and_noop_hash() {
    let spec = graph();
    let layout = json!({"x":24,"y":36,"width":1152,"height":424,"show_title":false});
    let part = json!({"version":1,"preset":"diagram/custom","title":spec["title"],"subtitle":spec["subtitle"],"data":{"kind":"diagram","graph":spec},"layout":layout});
    let document = execute_request(json!({"op":"create_presentation","id":"graph-part-layout","title":"Layout","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"architecture","spec":part})).unwrap();
    let before = &inserted["document"];
    let original = &before["deck"]["slides"][0]["elements"][0];
    assert!(original["children"].as_array().unwrap().iter().all(|child| !child["id"].as_str().unwrap().ends_with("-title")));
    for operation in ["apply_graph", "update_graph"] {
        let mut request = json!({"op":operation,"document":before,"expected_revision":1,"slide_id":"slide-1","id":"architecture"});
        if operation == "apply_graph" {
            request["operations"] = json!([{"op":"move","ids":["client"],"dx":0,"dy":0}]);
        } else { request["spec"] = spec.clone(); }
        let unchanged = execute_request(request).unwrap();
        assert_eq!(unchanged["document"]["hash"], before["hash"], "{operation} must preserve content identity");
        assert_eq!(unchanged["document"]["parts"], before["parts"], "{operation}");
        assert_eq!(unchanged["document"]["parts"][0]["stale"], false);
        assert_eq!(unchanged["document"]["deck"]["slides"][0]["elements"][0], *original, "{operation} must preserve all child fonts and frames");
        let mut moved_spec = spec.clone(); moved_spec["nodes"][0]["x"] = json!(64);
        let mut request = json!({"op":operation,"document":before,"expected_revision":1,"slide_id":"slide-1","id":"architecture"});
        if operation == "apply_graph" {
            request["operations"] = json!([{"op":"move","ids":["client"],"dx":16,"dy":0}]);
        } else { request["spec"] = moved_spec; }
        let moved = execute_request(request).unwrap();
        assert_eq!(moved["document"]["parts"][0]["spec"]["layout"], before["parts"][0]["spec"]["layout"]);
        assert_eq!(moved["document"]["parts"][0]["stale"], false);
        assert_eq!(moved["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0]["x"], 64.0);
        let group = &moved["document"]["deck"]["slides"][0]["elements"][0];
        for field in ["x","y","width","height","view_width","view_height"] { assert_eq!(group[field], original[field], "{field}"); }
        let children = group["children"].as_array().unwrap();
        assert!(children.iter().all(|child| !child["id"].as_str().unwrap().ends_with("-title")));
        assert_eq!(children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-n-client")).unwrap()["x"], 64.0);
        let undone = execute_request(json!({"op":"undo_transaction","document":moved["document"],"expected_revision":2,"receipt":moved["receipt"]})).unwrap();
        for field in ["hash","deck","parts"] { assert_eq!(undone["document"][field], before[field], "{operation}: {field}"); }
    }
}

#[test]
fn graph_layout_updates_reject_unrelated_stale_and_invalid_metadata() {
    let spec = graph();
    let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
    let mut other_slide = scene["slides"][0].clone(); other_slide["id"] = json!("other-slide");
    scene["slides"].as_array_mut().unwrap().push(other_slide);
    let document = execute_request(json!({"op":"new_document","id":"layout-guards","deck":scene})).unwrap();
    let chart = json!({"version":1,"preset":"pie-chart/focus","title":"Other part","data":{"kind":"chart","categories":["One","Two"],"series":[{"name":"Synthetic","values":[1,2]}]},"layout":{"x":0,"y":0,"width":1152,"height":512,"show_title":true}});
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide","id":"other","spec":chart})).unwrap();
    let mut part = json!({"version":1,"preset":"diagram/custom","title":spec["title"],"subtitle":spec["subtitle"],"data":{"kind":"diagram","graph":spec},"layout":{"x":40,"y":100,"width":1152,"height":512,"show_title":true}});
    let inserted = execute_request(json!({"op":"insert_part","document":inserted["document"],"expected_revision":1,"slide_id":"other-slide","id":"architecture","spec":part})).unwrap();
    part["layout"] = json!({"x":24,"y":36,"width":1152,"height":424,"show_title":false});
    let inserted = execute_request(json!({"op":"insert_part","document":inserted["document"],"expected_revision":2,"slide_id":"slide","id":"architecture","spec":part})).unwrap();
    let before = &inserted["document"];
    let children = before["deck"]["slides"][0]["elements"][1]["children"].as_array().unwrap();
    let heading = children.iter().position(|child| child["id"].as_str().unwrap().ends_with("-n-client")).unwrap();
    let stale = execute_request(json!({"op":"transaction","document":before,"transaction":{"expected_revision":3,"expected_hash":before["hash"],"operations":[
        {"op":"replace","path":format!("/deck/slides/0/elements/1/children/{heading}/text"),"value":"Manual edit"},
        {"op":"replace","path":format!("/deck/slides/0/elements/1/children/{heading}/format/paragraphs/0/runs/0/text"),"value":"Manual edit"}
    ]}})).unwrap();
    assert_eq!(stale["document"]["parts"][2]["stale"], true);
    let mut invalid = before.clone(); invalid["parts"][2]["spec"]["layout"]["width"] = json!(-1);
    let mut tampered = before.clone(); tampered["hash"] = json!("0".repeat(64));
    for operation in ["update_graph", "apply_graph"] {
        let request = |document: &Value, id: &str| {
            let mut request = json!({"op":operation,"document":document,"expected_revision":document["revision"],"slide_id":"slide","id":id});
            if operation == "update_graph" { request["spec"] = spec.clone(); }
            else { request["operations"] = json!([{"op":"move","ids":["client"],"dx":0,"dy":0}]); }
            request
        };
        let unchanged = execute_request(request(before, "architecture")).unwrap();
        assert_eq!(unchanged["document"]["hash"], before["hash"]);
        assert_eq!(unchanged["document"]["parts"], before["parts"]);
        assert!(execute_request(request(before, "other")).unwrap_err().to_string().contains("managed graph metadata not found"));
        assert!(execute_request(request(before, "missing")).is_err());
        assert!(execute_request(request(&stale["document"], "architecture")).unwrap_err().to_string().contains("stale"));
        assert!(execute_request(request(&invalid, "architecture")).is_err());
        assert!(execute_request(request(&tampered, "architecture")).is_err());
        assert_eq!(execute_request(request(before, "architecture")).unwrap()["document"]["hash"], before["hash"]);
    }
}

#[test]
fn graph_title_band_opt_out_preserves_defaults_and_uses_full_canvas() {
    let original=graph();
    let legacy=execute_request(json!({"op":"create_graph","id":"title-mode","spec":original})).unwrap();
    let mut explicit=original.clone();explicit["show_title"]=json!(true);
    for node in explicit["nodes"].as_array_mut().unwrap() {
        node["detail"]=Value::Null;node["detail_font_size"]=Value::Null;node["text_align"]=Value::Null;node["heading_bold"]=json!(true);
    }
    assert_eq!(legacy,execute_request(json!({"op":"create_graph","id":"title-mode","spec":explicit})).unwrap());
    let typed:aislide_core::graphs::GraphSpec=serde_json::from_value(explicit).unwrap();
    let serialized=serde_json::to_value(typed).unwrap();
    assert!(serialized.get("show_title").is_none());
    for node in serialized["nodes"].as_array().unwrap() {
        for field in ["detail","detail_font_size","text_align","heading_bold"] {assert!(node.get(field).is_none());}
    }
    let mut spec=original;spec["nodes"][0]["y"]=json!(0);
    assert!(execute_request(json!({"op":"create_graph","id":"title-mode","spec":spec})).is_err());
    spec["show_title"]=json!(false);
    let element=execute_request(json!({"op":"create_graph","id":"title-mode","spec":spec})).unwrap();
    let children=element["children"].as_array().unwrap();
    assert!(children.iter().all(|child|!child["id"].as_str().unwrap().ends_with("-title") && !child["id"].as_str().unwrap().ends_with("-subtitle")));
    for field in ["x","y","width","height","view_width","view_height"] {assert_eq!(element[field],legacy[field]);}
    assert!(execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"move","ids":["client"],"dx":0,"dy":-1}]})).is_err());
    let grid=json!({"version":1,"title":"Full canvas","show_title":false,"nodes":[{"id":"tall","label":"Tall","x":0,"y":0,"width":200,"height":450}]});
    let placed=execute_request(json!({"op":"transform_graph","spec":grid,"operations":[{"op":"layout","columns":1}]})).unwrap();
    assert_eq!(placed["nodes"][0]["y"],31.0);
    execute_request(json!({"op":"create_graph","id":"full-grid","spec":placed})).unwrap();
    let mut grouped=spec.clone();
    grouped["groups"]=json!([{"id":"boundary","label":"Boundary","x":0,"y":0,"width":1100,"height":480}]);
    grouped["nodes"][0]["y"]=json!(48);grouped["nodes"][0]["group"]=json!("boundary");
    execute_request(json!({"op":"create_graph","id":"top-group","spec":grouped})).unwrap();
    grouped["nodes"][0]["y"]=json!(39);
    assert!(execute_request(json!({"op":"create_graph","id":"group-header","spec":grouped})).is_err());
}

fn detailed_graph(presentation: &str) -> Value {
    let mut spec=graph();spec["show_title"]=json!(false);
    let node=&mut spec["nodes"][0];
    node["y"]=json!(0);node["width"]=json!(360);node["height"]=json!(240);node["font_size"]=json!(24);
    node["detail"]=json!("Validate access\nRecord outcome");node["detail_font_size"]=json!(16);
    node["presentation"]=json!(presentation);node["icon"]=node_icon("#007a4d");
    spec
}

#[test]
fn graph_hidden_title_relationship_labels_can_use_the_top_band() {
    let spec=json!({"version":1,"title":"Hidden","show_title":false,"nodes":[
        {"id":"source","label":"Source","x":0,"y":0,"width":200,"height":40},
        {"id":"target","label":"Target","x":500,"y":0,"width":200,"height":40}
    ],"edges":[{"id":"request","source":"source","target":"target","source_port":"right","target_port":"left","label":"HTTPS"}]});
    let element=execute_request(json!({"op":"create_graph","id":"top-label","spec":spec})).unwrap();
    let label=element["children"].as_array().unwrap().iter().find(|child|child["id"].as_str().unwrap().ends_with("-et-request")).unwrap();
    assert!((0.0..88.0).contains(&label["y"].as_f64().unwrap()));
    assert!(label["y"].as_f64().unwrap()>20.0 || label["y"].as_f64().unwrap()+label["height"].as_f64().unwrap()<20.0);
}

#[test]
fn graph_node_detail_defaults_and_fitting_preserve_font_hierarchy() {
    for presentation in ["card","icon"] {
        let mut spec=detailed_graph(presentation);
        spec["nodes"][0].as_object_mut().unwrap().remove("detail_font_size");
        let element=execute_request(json!({"op":"create_graph","id":"detail-defaults","spec":spec})).unwrap();
        let heading=embedded_label(&element,"-nt-client");
        let detail=embedded_label(&element,"-nd-client");
        assert_eq!(heading["bold"],true);
        assert!((detail["font_size"].as_f64().unwrap()-19.2).abs()<0.001);
        spec["nodes"][0]["label"]=json!("A longer heading needs to fit");
        spec["nodes"][0]["width"]=json!(200);
        spec["nodes"][0]["detail"]=json!("Detail");
        let wrapped=execute_request(json!({"op":"create_graph","id":"detail-wrapping","spec":spec})).unwrap();
        assert_eq!(embedded_label(&wrapped,"-nt-client")["font_size"],24.0);
        assert!((embedded_label(&wrapped,"-nd-client")["font_size"].as_f64().unwrap()-19.2).abs()<0.001);
        spec["nodes"][0]["label_fit"]=json!("shrink");
        let fitted=execute_request(json!({"op":"create_graph","id":"detail-fitting","spec":spec})).unwrap();
        let heading=embedded_label(&fitted,"-nt-client");
        let detail=embedded_label(&fitted,"-nd-client");
        assert!(heading["font_size"].as_f64().unwrap()<24.0);
        assert!(detail["font_size"].as_f64().unwrap()<=heading["font_size"].as_f64().unwrap());
    }
}

#[test]
fn bounded_graph_part_card_keeps_detail_below_final_heading() {
    bounded_graph_part_font_hierarchy("card");
}

#[test]
fn bounded_graph_part_icon_keeps_detail_below_final_heading() {
    bounded_graph_part_font_hierarchy("icon");
}

fn bounded_graph_part_font_hierarchy(presentation: &str) {
    let mut spec = detailed_graph(presentation);
    spec["nodes"].as_array_mut().unwrap().truncate(1);
    spec["edges"] = json!([]);
    spec["nodes"][0]["width"] = json!(320);
    spec["nodes"][0]["height"] = json!(300);
    spec["nodes"][0]["detail"] = json!("Body");
    let original = execute_request(json!({"op":"create_graph","id":"hierarchy","spec":spec})).unwrap();
    let find = |group: &Value, suffix: &str| -> Value {
        group["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().unwrap().ends_with(suffix)).unwrap().clone()
    };
    assert_eq!(embedded_label(&original, "-nt-client")["font_size"], 24.0);
    assert_eq!(embedded_label(&original, "-nd-client")["font_size"], 16.0);
    let layout = json!({"x":24,"y":36,"width":1152,"height":256,"show_title":false});
    let part = json!({"version":1,"preset":"diagram/custom","title":spec["title"],"subtitle":spec["subtitle"],"data":{"kind":"diagram","graph":spec},"layout":layout});
    let bounded = execute_request(json!({"op":"create_part","id":"hierarchy","spec":part})).unwrap();
    let assert_hierarchy = |group: &Value| {
        let heading = embedded_label(group, "-nt-client");
        let detail = embedded_label(group, "-nd-client");
        let heading_size = heading["font_size"].as_f64().unwrap();
        let detail_size = detail["font_size"].as_f64().unwrap();
        assert!((12.0..16.0).contains(&heading_size), "expected final heading to shrink: {heading_size}");
        assert!(detail_size >= 12.0 && detail_size <= heading_size, "{presentation}: detail {detail_size} exceeds final heading {heading_size}");
        let preview = execute_request(json!({"op":"render_element_preview","element":find(group, "-n-client")})).unwrap();
        assert!(preview["warnings"].as_array().unwrap().iter().all(|warning| !warning["code"].as_str().unwrap().contains("OVERFLOW")), "{preview}");
    };
    assert_hierarchy(&bounded);
    assert_eq!(text_frame(&find(&bounded, "-n-client"))[3], text_frame(&find(&original, "-n-client"))[3] / 2.0);
    assert_eq!(find(&bounded, "-n-client")["stroke_width"], find(&original, "-n-client")["stroke_width"]);
    let document = execute_request(json!({"op":"create_presentation","id":"bounded-hierarchy","title":"Hierarchy","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"hierarchy","spec":part})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"hierarchy-open","base64":saved["base64"]})).unwrap();
    assert_hierarchy(&opened["document"]["deck"]["slides"][0]["elements"][0]);
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    assert_eq!(opened["document"]["parts"][0]["spec"], inserted["document"]["parts"][0]["spec"]);
    let mut updated_part = opened["document"]["parts"][0]["spec"].clone();
    updated_part["data"]["graph"]["nodes"][0]["detail"] = json!("Updated body");
    let updated = execute_request(json!({"op":"update_part","document":opened["document"],"expected_revision":0,"slide_id":"slide-1","id":"hierarchy","spec":updated_part})).unwrap();
    assert_hierarchy(&updated["document"]["deck"]["slides"][0]["elements"][0]);
    assert_eq!(updated["document"]["parts"][0]["spec"], updated_part);
    assert_eq!(updated["document"]["parts"][0]["stale"], false);
    let saved_update = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"hierarchy-reopen","base64":saved_update["base64"]})).unwrap();
    assert_hierarchy(&reopened["document"]["deck"]["slides"][0]["elements"][0]);
    assert_eq!(reopened["document"]["parts"][0]["stale"], false);
    let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":1,"receipt":updated["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], opened["document"]["hash"]);
    let mut too_small = part.clone(); too_small["layout"]["height"] = json!(128);
    assert!(execute_request(json!({"op":"create_part","id":"below-floor","spec":too_small})).is_err());
}

#[test]
fn graph_node_details_are_native_bounded_and_aligned_for_cards_and_icons() {
    for presentation in ["card","icon"] {
        for alignment in [None,Some("left"),Some("center"),Some("right")] {
            let mut spec=detailed_graph(presentation);
            if let Some(alignment)=alignment {spec["nodes"][0]["text_align"]=json!(alignment);}
            spec["nodes"][0]["heading_bold"]=json!(false);
            let element=execute_request(json!({"op":"create_graph","id":"details","spec":spec})).unwrap();
            let children=element["children"].as_array().unwrap();
            let find=|suffix:&str|children.iter().find(|child|child["id"].as_str().unwrap().ends_with(suffix)).unwrap();
            assert!(children.iter().all(|child|!child["id"].as_str().unwrap().contains("-nt-") && !child["id"].as_str().unwrap().contains("-nd-")));
            let shape=find("-n-client");
            let heading=embedded_label(&element,"-nt-client");let detail=embedded_label(&element,"-nd-client");
            assert_eq!(shape["type"],"shape");
            assert_eq!(heading["text"],"Client");assert_eq!(detail["text"],spec["nodes"][0]["detail"]);
            assert_eq!(heading["bold"],false);assert_eq!(detail["bold"],false);
            assert_eq!(heading["alignment"],alignment.unwrap_or("left"));
            assert_eq!(detail["alignment"],alignment.unwrap_or("left"));
            assert_eq!(shape["format"]["alignment"],alignment.unwrap_or("left"));
            assert_eq!(shape["format"]["vertical"],"top");
            assert!(detail["font_size"].as_f64().unwrap()>=12.0);
            assert!(detail["font_size"].as_f64().unwrap()<=heading["font_size"].as_f64().unwrap());
            let gap=&shape["format"]["paragraphs"][1]["space_before"];
            assert_eq!(gap,&json!({"kind":"points","value":600}),"8px gap between heading and detail");
            let [frame_left,frame_top,frame_width,frame_height]=text_frame(shape);
            let [node_left,node_top,node_width,node_height]=graph_rect(shape);
            assert!(frame_left>=node_left && frame_top>=node_top && frame_left+frame_width<=node_left+node_width && frame_top+frame_height<=node_top+node_height);
            let picture=find("-ni-client");
            if presentation=="icon" {assert!(picture["y"].as_f64().unwrap()+picture["height"].as_f64().unwrap()+8.0<=frame_top);}
            else {assert!(picture["x"].as_f64().unwrap()+picture["width"].as_f64().unwrap()<frame_left);}
            let edge=find("-e-request");assert_eq!(edge["start"]["element_id"],shape["id"]);
            let preview=execute_request(json!({"op":"render_element_preview","element":shape})).unwrap();
            assert!(preview["warnings"].as_array().unwrap().iter().all(|warning|!warning["code"].as_str().unwrap().contains("OVERFLOW")),"{preview}");
        }
    }
}

#[test]
fn graph_node_detail_validation_and_schema_are_bounded() {
    for (field,value) in [("detail",json!("x".repeat(241))),("detail",json!(" ")),("detail",json!("bad\u{0001}text")),("detail_font_size",json!(11.9)),("detail_font_size",json!(40.1)),("detail_font_size",json!(25)),("text_align",json!("justify")),("heading_bold",json!("yes"))] {
        let mut spec=detailed_graph("card");spec["nodes"][0][field]=value;
        assert!(execute_request(json!({"op":"create_graph","id":"invalid-detail","spec":spec})).is_err(),"{field}");
        assert!(execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"move","ids":["client"],"dx":0,"dy":0}]})).is_err(),"{field}");
    }
    let mut missing=graph();missing["nodes"][0]["detail_font_size"]=json!(12);
    assert!(execute_request(json!({"op":"create_graph","id":"missing-detail","spec":missing})).is_err());
    let mut small=detailed_graph("icon");small["nodes"][0]["height"]=json!(40);
    assert!(execute_request(json!({"op":"create_graph","id":"small-detail","spec":small})).is_err());
    let mut spec=detailed_graph("card");spec["nodes"][0]["detail"]=json!("\u{1f4ac}".repeat(240));
    let mut typed:aislide_core::graphs::GraphSpec=serde_json::from_value(spec).unwrap();
    aislide_core::graphs::validate(&typed).unwrap();
    for invalid in [f64::NAN,f64::INFINITY,f64::NEG_INFINITY] {
        typed.nodes[0].detail_font_size=Some(invalid);
        assert!(aislide_core::graphs::validate(&typed).is_err());
    }
    let catalog=execute_request(json!({"op":"graph_catalog"})).unwrap();
    let definitions=catalog["schema"].get("$defs").or_else(||catalog["schema"].get("definitions")).unwrap();
    assert_eq!(definitions["GraphNode"]["properties"]["detail"]["maxLength"],240);
    assert_eq!(definitions["GraphNode"]["properties"]["detail_font_size"]["minimum"],12);
    assert_eq!(definitions["GraphNode"]["properties"]["detail_font_size"]["maximum"],40);
    assert_eq!(definitions["GraphTextAlign"]["enum"],json!(["left","center","right"]));
    assert_eq!(catalog["canvas"]["content_top_without_title"],0.0);
}

#[test]
fn graph_node_details_and_hidden_title_roundtrip_update_and_undo() {
    for presentation in ["card","icon"] {
        let spec=detailed_graph(presentation);
        let document=execute_request(json!({"op":"create_presentation","id":"detail-history","title":"Details","setup":{"design_preset":"none"}})).unwrap();
        let inserted=execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"architecture","spec":spec})).unwrap();
        let saved=execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
        let opened=execute_request(json!({"op":"open_presentation","id":"detail-open","base64":saved["base64"]})).unwrap();
        assert_eq!(opened["document"]["parts"][0]["stale"],false);
        assert_eq!(opened["document"]["parts"][0]["spec"],inserted["document"]["parts"][0]["spec"]);
        let children=opened["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap();
        let restored_shape=children.iter().find(|child|child["id"].as_str().unwrap().ends_with("-n-client")).unwrap();
        assert_eq!(restored_shape["text"],"Client\nValidate access\nRecord outcome","{restored_shape}");
        assert!(children.iter().all(|child|!child["id"].as_str().unwrap().ends_with("-title")));
        let restored_group=&opened["document"]["deck"]["slides"][0]["elements"][0];
        for (suffix,bold) in [("-nt-client",true),("-nd-client",false)] {
            let restored=embedded_label(restored_group,suffix);
            assert_eq!(restored["bold"],bold);assert_eq!(restored["alignment"],"left");
        }
        let mut node=spec["nodes"][0].clone();node["detail"]=json!("Updated detail");node["text_align"]=json!("right");
        let updated=execute_request(json!({"op":"apply_graph","document":opened["document"],"expected_revision":0,"slide_id":"slide-1","id":"architecture","operations":[{"op":"put_node","node":node}]})).unwrap();
        assert_eq!(updated["document"]["parts"][0]["stale"],false);
        let updated_saved=execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
        let reopened=execute_request(json!({"op":"open_presentation","id":"detail-updated","base64":updated_saved["base64"]})).unwrap();
        assert_eq!(reopened["document"]["parts"][0]["stale"],false);
        assert_eq!(reopened["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0]["detail"],"Updated detail");
        let undone=execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":1,"receipt":updated["receipt"]})).unwrap();
        assert_eq!(undone["document"]["hash"],opened["document"]["hash"]);
        assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"],saved["base64"]);
    }
}

#[test]
fn graph_relationship_labels_are_transparent_and_clear_of_routes() {
    for (source, target, source_port, target_port, route) in [
        ([80, 180], [500, 180], "right", "left", "straight"),
        ([500, 180], [80, 180], "left", "right", "straight"),
        ([280, 100], [280, 360], "bottom", "top", "straight"),
        ([280, 360], [280, 100], "top", "bottom", "straight"),
        ([80, 140], [720, 360], "right", "left", "elbow"),
        ([80, 140], [720, 360], "right", "left", "straight"),
        ([80, 88], [270, 88], "right", "left", "straight"),
        ([80, 180], [256, 180], "right", "left", "straight"),
    ] {
        let spec = json!({"version":1,"title":"Clear relationship","nodes":[
            {"id":"source","label":"Source","x":source[0],"y":source[1],"width":176,"height":80},
            {"id":"target","label":"Target","x":target[0],"y":target[1],"width":176,"height":80}
        ],"edges":[{"id":"traffic","source":"source","target":"target","label":"1 HTTPS","source_port":source_port,"target_port":target_port,"route":route}]});
        let result = execute_request(json!({"op":"create_graph","id":"clear-label","spec":spec}));
        if source == [80, 180] && target == [256, 180] {
            assert!(result.unwrap_err().to_string().contains("connector path must have length"));
            continue;
        }
        let rendered = result.unwrap();
        let children = rendered["children"].as_array().unwrap();
        let label = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-et-traffic")).unwrap();
        assert_eq!(label["type"], "text", "Relationship labels must not have a shape background or fixed shape padding");
        assert!(label.get("fill").is_none());
        let left = label["x"].as_f64().unwrap(); let top = label["y"].as_f64().unwrap();
        let right = left + label["width"].as_f64().unwrap(); let bottom = top + label["height"].as_f64().unwrap();
        assert!(left >= 0.0 && right <= 1152.0 && top >= 88.0 && bottom <= 512.0);
        let typed: aislide_core::graphs::GraphSpec = serde_json::from_value(spec).unwrap();
        let points = aislide_core::graphs::edge_points(&typed.nodes[0], &typed.nodes[1], &typed.edges[0]);
        for segment in points.windows(2) {
            for step in 0..=200 {
                let fraction = f64::from(step) / 200.0;
                let horizontal = segment[0][0] + (segment[1][0] - segment[0][0]) * fraction;
                let vertical = segment[0][1] + (segment[1][1] - segment[0][1]) * fraction;
                assert!(horizontal < left - 2.0 || horizontal > right + 2.0 || vertical < top - 2.0 || vertical > bottom + 2.0,
                    "Relationship label overlaps its {route} connector: {label}");
            }
        }
        let connector = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-e-traffic")).unwrap();
        assert_eq!(connector["arrow"], true);
        assert!(connector["start"]["element_id"].as_str().unwrap().ends_with("-n-source"));
        assert!(connector["end"]["element_id"].as_str().unwrap().ends_with("-n-target"));
    }
}

#[test]
fn graph_relationship_labels_use_visible_icon_bounds_for_short_elbows() {
    let icon = node_icon("#007a4d");
    let spec = json!({"version":1,"title":"Short service route","nodes":[
        {"id":"endpoint","label":"Private endpoint","presentation":"icon","icon":icon,"x":352,"y":360,"width":176,"height":128,"font_size":12},
        {"id":"sql","label":"SQL Database","presentation":"icon","icon":icon,"x":620,"y":352,"width":152,"height":128,"font_size":12}
    ],"edges":[{"id":"data","source":"endpoint","target":"sql","label":"3 SQL","source_port":"right","target_port":"left","route":"elbow"}]});
    let rendered = execute_request(json!({"op":"create_graph","id":"short-label","spec":spec})).unwrap();
    let label = rendered["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().unwrap().ends_with("-et-data")).unwrap();
    assert_eq!(label["type"], "text");
    let center = label["y"].as_f64().unwrap() + label["height"].as_f64().unwrap() / 2.0;
    assert!((center - 420.0).abs() <= 48.0, "Keep the label next to the short route, not below the service frames: {label}");
    let preview = execute_request(json!({"op":"render_element_preview","element":label})).unwrap();
    assert!(preview["warnings"].as_array().unwrap().iter().all(|warning| !warning["code"].as_str().unwrap().contains("OVERFLOW")), "The complete short label must remain visible: {}", preview["warnings"]);
}

fn cloud_graph() -> Value {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="#007a4d"/></svg>"##;
    let icon = execute_request(json!({"op":"create_graph_icon","base64":STANDARD.encode(svg),"mime_type":"image/svg+xml","alt":"Synthetic service"})).unwrap();
    json!({"version":1,"title":"Synthetic cloud","nodes":[
        {"id":"service","label":"Service\ninstance","presentation":"icon","kind":"rectangle","x":88,"y":296,"width":160,"height":120,"font_size":16,"group":"subnet","icon":icon},
        {"id":"peer","label":"Peer","x":560,"y":320,"width":176,"height":80,"group":"vpc"}
    ],"edges":[{"id":"traffic","source":"service","target":"peer","source_port":"right","target_port":"left"}],"groups":[
        {"id":"subnet","label":"Subnet","parent":"vpc","x":64,"y":240,"width":400,"height":224},
        {"id":"vpc","label":"VPC","parent":"region","x":48,"y":192,"width":920,"height":288},
        {"id":"region","label":"Region","parent":"cloud","x":32,"y":144,"width":960,"height":344},
        {"id":"cloud","label":"Cloud","x":16,"y":96,"width":1000,"height":408,"icon":node_icon("#0017c1")}
    ]})
}

#[test]
fn cloud_graph_icon_presentation_and_nested_boundaries() {
    use sha2::{Digest, Sha256};
    let legacy = execute_request(json!({"op":"create_graph","id":"legacy","spec":graph()})).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(serde_json::to_vec(&legacy).unwrap())), "50ea7f5d63f239f4d9abd412fffd988484b7908d2ccedad768a4470c979a9cb7");
    let spec = cloud_graph();
    let element = execute_request(json!({"op":"create_graph","id":"cloud-test","spec":spec})).unwrap();
    let children = element["children"].as_array().unwrap();
    let find = |suffix: &str| children.iter().find(|child| child["id"].as_str().unwrap().ends_with(suffix)).unwrap();
    let picture = find("-ni-service");
    let anchor = find("-n-service");
    let label = embedded_label(&element, "-nt-service");
    let [_, frame_top, _, frame_height] = text_frame(anchor);
    assert_eq!(label["text"], "Service\ninstance");
    assert_eq!(picture["base64"], spec["nodes"][0]["icon"]["base64"]);
    assert_eq!(picture["width"], picture["height"]);
    assert!((56.0..=96.0).contains(&picture["height"].as_f64().unwrap()));
    assert!(picture["y"].as_f64().unwrap() + picture["height"].as_f64().unwrap() + 8.0 <= frame_top);
    assert!(frame_height >= 38.4);
    assert_eq!(anchor["fill"], "none");
    assert_eq!(anchor["stroke_width"], 0.0);
    let edge = find("-e-traffic");
    assert_eq!(edge["start"]["element_id"], anchor["id"]);
    let order: Vec<_> = children.iter().filter_map(|child| child["id"].as_str()).filter_map(|id| id.rsplit_once("-g-").or_else(|| id.rsplit_once("-gg-")).map(|(_, entity)| entity)).collect();
    assert_eq!(order, ["cloud", "region", "vpc", "subnet"]);
    let cloud = find("-gg-cloud");
    assert_eq!(cloud["type"], "group");
    assert_eq!(graph_rect(cloud), [16.0, 96.0, 1000.0, 408.0]);
    let header = nested_child(&element, "-gi-cloud");
    let frame = nested_child(&element, "-g-cloud");
    assert_eq!(graph_rect(frame), [0.0, 0.0, 1000.0, 408.0]);
    assert_eq!(header["width"].as_f64().unwrap() / header["height"].as_f64().unwrap(), 2.0);
    assert!(header["x"].as_f64().unwrap() + header["width"].as_f64().unwrap() < text_frame(frame)[0]);
    assert_eq!(embedded_label(&element, "-gt-cloud")["text"], "Cloud");
}

#[test]
fn cloud_graph_defaults_preserve_legacy_serialization_and_flat_order() {
    use aislide_core::graphs::{GraphPresentation, GraphSpec};
    let mut legacy = graph();
    legacy["groups"] = json!([
        {"id":"second","label":"Second","x":16,"y":104,"width":300,"height":240},
        {"id":"first","label":"First","x":500,"y":120,"width":500,"height":300}
    ]);
    let typed: GraphSpec = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(typed.nodes[0].presentation, GraphPresentation::Card);
    let serialized = serde_json::to_value(&typed).unwrap();
    assert!(serialized["nodes"].as_array().unwrap().iter().all(|node| node.get("presentation").is_none()));
    assert!(serialized["groups"].as_array().unwrap().iter().all(|group| group.get("parent").is_none() && group.get("icon").is_none()));
    let original = execute_request(json!({"op":"create_graph","id":"legacy-flat","spec":legacy})).unwrap();
    for node in legacy["nodes"].as_array_mut().unwrap() { node["presentation"] = json!("card"); }
    for group in legacy["groups"].as_array_mut().unwrap() { group["parent"] = Value::Null; group["icon"] = Value::Null; }
    let explicit: GraphSpec = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(serde_json::to_vec(&typed).unwrap(), serde_json::to_vec(&explicit).unwrap());
    assert_eq!(original, execute_request(json!({"op":"create_graph","id":"legacy-flat","spec":legacy})).unwrap());
    let boundaries: Vec<_> = original["children"].as_array().unwrap().iter().filter(|child| child["id"].as_str().unwrap().contains("-g-")).collect();
    assert!(boundaries[0]["id"].as_str().unwrap().ends_with("-g-second"));
    assert!(boundaries[1]["id"].as_str().unwrap().ends_with("-g-first"));
}

#[test]
fn cloud_graph_rejects_invalid_hierarchies_namespace_collisions_and_icons() {
    let original = cloud_graph();
    for case in ["self", "missing", "node-parent", "cycle", "depth", "containment", "header", "node-group-id", "edge-group-id", "node-edge-id", "duplicate-group", "missing-icon", "small-icon-frame", "unknown-presentation", "group-icon", "group-icon-extra", "dashed-group"] {
        let mut spec = original.clone();
        match case {
            "self" => spec["groups"][0]["parent"] = json!("subnet"),
            "missing" => spec["groups"][0]["parent"] = json!("absent"),
            "node-parent" => spec["groups"][0]["parent"] = json!("service"),
            "cycle" => spec["groups"][3]["parent"] = json!("vpc"),
            "depth" => spec["groups"].as_array_mut().unwrap().push(json!({"id":"fifth","label":"Fifth","parent":"subnet","x":80,"y":288,"width":360,"height":160})),
            "containment" => spec["groups"][0]["x"] = json!(48),
            "header" => spec["groups"][0]["y"] = json!(220),
            "node-group-id" => spec["nodes"][0]["id"] = json!("subnet"),
            "edge-group-id" => spec["edges"][0]["id"] = json!("cloud"),
            "node-edge-id" => spec["edges"][0]["id"] = json!("peer"),
            "duplicate-group" => spec["groups"][0]["id"] = json!("vpc"),
            "missing-icon" => spec["nodes"][0]["icon"] = Value::Null,
            "small-icon-frame" => spec["nodes"][0]["height"] = json!(40),
            "unknown-presentation" => spec["nodes"][0]["presentation"] = json!("image"),
            "group-icon" => spec["groups"][3]["icon"]["mime_type"] = json!("image/jpeg"),
            "group-icon-extra" => spec["groups"][3]["icon"]["url"] = json!("https://example.invalid/icon.png"),
            "dashed-group" => spec["groups"][0]["dashed"] = json!(true),
            _ => unreachable!(),
        }
        assert!(execute_request(json!({"op":"create_graph","id":"invalid-cloud","spec":spec})).is_err(), "{case}");
        assert!(execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"move","ids":["peer"],"dx":0,"dy":0}]})).is_err(), "{case}");
    }
    let mut excessive = original.clone();
    for index in 0..2 { excessive["nodes"][index]["icon"] = json!({"base64":"A".repeat(800000),"mime_type":"image/png"}); }
    for index in 0..2 { excessive["groups"][index]["icon"] = json!({"base64":"A".repeat(800000),"mime_type":"image/png"}); }
    assert!(execute_request(json!({"op":"create_graph","id":"budget","spec":excessive})).unwrap_err().to_string().contains("3 MiB"));
    let typed: aislide_core::graphs::GraphSpec = serde_json::from_value(original).unwrap();
    for invalid in [f64::NAN, f64::INFINITY] {
        assert!(aislide_core::graphs::transform(&typed, &[aislide_core::graphs::GraphOperation::Move { ids: vec!["cloud".into()], dx: invalid, dy: 0.0 }]).is_err());
    }
}

#[test]
fn cloud_graph_moves_descendants_once_and_removes_boundaries_without_resources() {
    let spec = cloud_graph();
    let moved = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"move","ids":["cloud","region","subnet","service","peer","traffic"],"dx":8,"dy":4}]})).unwrap();
    for collection in ["nodes", "groups"] {
        for (before, after) in spec[collection].as_array().unwrap().iter().zip(moved[collection].as_array().unwrap()) {
            assert_eq!(before["id"], after["id"]);
            assert_eq!(after["x"].as_f64().unwrap(), before["x"].as_f64().unwrap() + 8.0);
            assert_eq!(after["y"].as_f64().unwrap(), before["y"].as_f64().unwrap() + 4.0);
        }
    }
    let mut replacement = spec["groups"][3].clone(); replacement["x"] = json!(24); replacement["y"] = json!(100);
    let put = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"put_group","group":replacement}]})).unwrap();
    assert_eq!(put, moved);
    replacement["width"] = json!(100);
    assert!(execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"put_group","group":replacement}]})).is_err());
    let mut reparent = spec["groups"][0].clone(); reparent["parent"] = json!("cloud");
    let changed = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"put_group","group":reparent}]})).unwrap();
    assert_eq!(changed["groups"][0]["parent"], "cloud");
    assert_eq!(changed["nodes"][0]["x"], 88.0);
    assert_eq!(changed["groups"][0]["width"], 400.0);
    for selection in [json!(["region"]), json!(["region","vpc"]), json!(["cloud"]), json!(["cloud","subnet"])] {
        let removed = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"remove","ids":selection}]})).unwrap();
        assert_eq!(removed["nodes"].as_array().unwrap().len(), 2);
        assert_eq!(removed["edges"].as_array().unwrap().len(), 1);
        for collection in ["nodes", "groups"] {
            for after in removed[collection].as_array().unwrap() {
                let before = spec[collection].as_array().unwrap().iter().find(|entry| entry["id"] == after["id"]).unwrap();
                for field in ["x", "y", "width", "height"] { assert_eq!(before[field].as_f64(), after[field].as_f64()); }
            }
        }
        if selection == json!(["region","vpc"]) { assert_eq!(removed["groups"][0]["parent"], "cloud"); assert_eq!(removed["nodes"][1]["group"], "cloud"); }
        if selection == json!(["cloud"]) { assert!(removed["groups"][2].get("parent").is_none()); }
    }
    let deleted = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"remove","ids":["region","service"]}]})).unwrap();
    assert_eq!(deleted["nodes"].as_array().unwrap().len(), 1);
    assert!(deleted["edges"].as_array().unwrap().is_empty());
    for operation in [json!({"op":"move","ids":["cloud"],"dx":0,"dy":20}), json!({"op":"move","ids":["unknown"],"dx":0,"dy":0}), json!({"op":"move","ids":["service","service"],"dx":0,"dy":0})] {
        assert!(execute_request(json!({"op":"transform_graph","spec":spec,"operations":[operation]})).is_err());
    }
    assert!(execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"layout","columns":2}]})).unwrap_err().to_string().contains("nested"));
}

#[test]
fn cloud_graph_limits_include_sixteen_groups_and_rendered_children() {
    let catalog = execute_request(json!({"op":"graph_catalog"})).unwrap();
    assert_eq!(catalog["limits"], json!({"nodes":48,"edges":64,"groups":16,"group_depth":4,"rendered_elements":256,"waypoints_per_edge":16}));
    let mut spec = graph();
    spec["groups"] = json!((0..16).map(|index| json!({"id":format!("boundary-{index}"),"label":"Boundary","x":16,"y":104,"width":300,"height":240})).collect::<Vec<_>>());
    execute_request(json!({"op":"create_graph","id":"sixteen","spec":spec})).unwrap();
    spec["groups"].as_array_mut().unwrap().push(json!({"id":"excess","label":"Excess","x":16,"y":104,"width":300,"height":240}));
    assert!(execute_request(json!({"op":"create_graph","id":"seventeen","spec":spec})).is_err());
    spec["groups"].as_array_mut().unwrap().pop();
    let icon = node_icon("#007a4d");
    spec["nodes"] = json!((0..48).map(|index| json!({"id":format!("node-{index}"),"label":"Node","x":if index % 2 == 0 { 48 } else { 560 },"y":160,"width":160,"height":120,"font_size":16,"presentation":"icon","icon":icon})).collect::<Vec<_>>());
    spec["edges"] = json!((0..64).map(|index| json!({"id":format!("edge-{index}"),"source":"node-0","target":"node-1"})).collect::<Vec<_>>());
    execute_request(json!({"op":"create_graph","id":"within-rendered-limit","spec":spec})).unwrap();
    for group in spec["groups"].as_array_mut().unwrap() { group["icon"] = icon.clone(); }
    assert!(execute_request(json!({"op":"create_graph","id":"rendered-limit","spec":spec})).unwrap_err().to_string().contains("too many scene elements"));
}

#[test]
fn cloud_graph_icon_images_preserve_source_aspect_and_all_kind_ports() {
    use sha2::{Digest, Sha256};
    for (format, mime) in [(image::ImageFormat::Png, "image/png"), (image::ImageFormat::Jpeg, "image/jpeg")] {
        for (width, height) in [(512, 256), (256, 512), (256, 256)] {
            let raster = image::RgbImage::from_pixel(width, height, image::Rgb([0, 96, 192]));
            let mut output = std::io::Cursor::new(Vec::new()); raster.write_to(&mut output, format).unwrap();
            let bytes = output.into_inner(); let encoded = STANDARD.encode(&bytes);
            let mut spec = cloud_graph();
            spec["nodes"][0]["icon"] = json!({"base64":encoded,"mime_type":mime,"alt":"Original raster"});
            spec["groups"][3]["icon"] = spec["nodes"][0]["icon"].clone();
            let element = execute_request(json!({"op":"create_graph","id":"aspect","spec":spec})).unwrap();
            for picture in element["children"].as_array().unwrap().iter().filter(|child| child["type"] == "picture") {
                assert_eq!(Sha256::digest(STANDARD.decode(picture["base64"].as_str().unwrap()).unwrap()), Sha256::digest(&bytes));
                assert_eq!(picture["width"].as_f64().unwrap() / picture["height"].as_f64().unwrap(), width as f64 / height as f64);
                assert!(picture["width"].as_f64().unwrap() <= 96.0 && picture["height"].as_f64().unwrap() <= 96.0);
            }
        }
    }
    for kind in ["rectangle", "rounded_rectangle", "ellipse", "diamond", "cylinder", "cloud"] {
        let mut spec = cloud_graph(); spec["nodes"][0]["kind"] = json!(kind);
        let icon = execute_request(json!({"op":"create_graph","id":"kind","spec":spec})).unwrap();
        spec["nodes"][0]["presentation"] = json!("card"); spec["nodes"][0]["label"] = json!("Node");
        let card = execute_request(json!({"op":"create_graph","id":"kind","spec":spec})).unwrap();
        let edge = |element: &Value| element["children"].as_array().unwrap().iter().find(|child| child["type"] == "connector").unwrap().clone();
        for field in ["x", "y", "width", "height", "routing"] { assert_eq!(edge(&icon)[field], edge(&card)[field], "{kind}"); }
        assert_eq!(edge(&icon)["start"]["site"], edge(&card)["start"]["site"], "{kind}");
    }
}

#[test]
fn cloud_graph_native_roundtrip_child_update_ungroup_and_exact_undo() {
    let spec = cloud_graph();
    let document = execute_request(json!({"op":"create_presentation","id":"cloud-history","title":"Synthetic cloud","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"architecture","spec":spec})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"cloud-open","base64":saved["base64"]})).unwrap();
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    assert_eq!(opened["document"]["parts"][0]["spec"]["data"]["graph"], inserted["document"]["parts"][0]["spec"]["data"]["graph"]);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"], saved["base64"]);
    let updated = execute_request(json!({"op":"apply_graph","document":opened["document"],"expected_revision":0,"slide_id":"slide-1","id":"architecture","operations":[{"op":"move","ids":["cloud","region","subnet","service"],"dx":8,"dy":4},{"op":"move","ids":["service"],"dx":8,"dy":0}]})).unwrap();
    assert_eq!(updated["document"]["revision"], 1);
    let updated_saved = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"cloud-updated","base64":updated_saved["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["stale"], false);
    assert_eq!(reopened["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0]["x"], 104.0);
    let removed = execute_request(json!({"op":"apply_graph","document":reopened["document"],"expected_revision":0,"slide_id":"slide-1","id":"architecture","operations":[{"op":"remove","ids":["region","vpc"]}]})).unwrap();
    let removed_saved = execute_request(json!({"op":"export_presentation","document":removed["document"]})).unwrap();
    let removed_open = execute_request(json!({"op":"open_presentation","id":"cloud-ungrouped","base64":removed_saved["base64"]})).unwrap();
    assert_eq!(removed_open["document"]["parts"][0]["stale"], false);
    let children = removed_open["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap();
    let edge = children.iter().find(|child| child["type"] == "connector").unwrap();
    for (endpoint, suffix, frame) in [("start", "-n-service", [104.0, 300.0, 160.0, 120.0]), ("end", "-n-peer", [568.0, 324.0, 176.0, 80.0])] {
        let target = children.iter().find(|child| child["id"] == edge[endpoint]["element_id"]).unwrap();
        assert!(target["id"].as_str().unwrap().ends_with(suffix));
        for (field, expected) in ["x", "y", "width", "height"].into_iter().zip(frame) { assert_eq!(target[field].as_f64().unwrap(), expected); }
    }
    let package = Package::open(STANDARD.decode(removed_saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap();
    let native = roxmltree::Document::parse(xml).unwrap();
    let connector = native.descendants().find(|node| node.tag_name().name() == "cxnSp").unwrap();
    for connection in ["stCxn", "endCxn"] {
        let target_id = connector.descendants().find(|node| node.tag_name().name() == connection).unwrap().attribute("id").unwrap();
        let target = native.descendants().find(|node| node.tag_name().name() == "sp" && node.descendants().any(|property| property.tag_name().name() == "cNvPr" && property.attribute("id") == Some(target_id))).unwrap();
        assert!(target.descendants().any(|node| node.tag_name().name() == "prstGeom" && node.attribute("prst") == Some("rect")));
        if connection == "stCxn" { assert!(target.descendants().any(|node| node.tag_name().name() == "noFill")); }
    }
    let restored_graph = &removed_open["document"]["parts"][0]["spec"]["data"]["graph"];
    assert_eq!(restored_graph["groups"][0]["parent"], "cloud");
    let mut expected_nodes = reopened["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"].clone();
    expected_nodes[1]["group"] = json!("cloud");
    assert_eq!(restored_graph["nodes"], expected_nodes);
    let undone_remove = execute_request(json!({"op":"undo_transaction","document":removed["document"],"expected_revision":1,"receipt":removed["receipt"]})).unwrap();
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undone_remove["document"]})).unwrap()["base64"], updated_saved["base64"]);
    let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":1,"receipt":updated["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], opened["document"]["hash"]);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], saved["base64"]);
}

#[test]
fn graph_icon_preparation_bounds_svg_png_and_jpeg_without_upscaling_rasters() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><path d="M0 0h32v16H0z" fill="#007a4d"/></svg>"##;
    let prepared = execute_request(json!({"op":"create_graph_icon","base64":STANDARD.encode(svg),"mime_type":"image/svg+xml","alt":"Prepared SVG"})).unwrap();
    assert_eq!(prepared["mime_type"], "image/png");
    let info = aislide_core::media::inspect_raster(prepared["base64"].as_str().unwrap(), "image/png").unwrap();
    assert_eq!((info.width, info.height), (256, 128));
    for (format, mime) in [(image::ImageFormat::Png, "image/png"), (image::ImageFormat::Jpeg, "image/jpeg")] {
        for width in [64, 512] {
            let raster = image::RgbImage::from_pixel(width, width / 2, image::Rgb([0, 96, 192]));
            let mut output = std::io::Cursor::new(Vec::new());
            raster.write_to(&mut output, format).unwrap();
            let encoded = STANDARD.encode(output.into_inner());
            let icon = execute_request(json!({"op":"create_graph_icon","base64":encoded,"mime_type":mime,"alt":"Raster icon"})).unwrap();
            assert_eq!(icon["mime_type"], mime);
            assert_eq!(icon["alt"], "Raster icon");
            let info = aislide_core::media::inspect_raster(icon["base64"].as_str().unwrap(), mime).unwrap();
            assert_eq!((info.width, info.height), (width.min(256), width.min(256) / 2));
            if width < 256 { assert_eq!(icon["base64"], encoded); }
        }
    }
    assert!(execute_request(json!({"op":"create_graph_icon","base64":STANDARD.encode("<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>"),"mime_type":"image/svg+xml"})).is_err());
}

#[test]
fn graph_node_icons_render_as_native_pictures_with_separate_labels_and_connections() {
    let mut spec = graph();
    spec["nodes"][0]["icon"] = node_icon("#0017c1");
    let element = execute_request(json!({"op":"create_graph","id":"icons","spec":spec})).unwrap();
    let children = element["children"].as_array().unwrap();
    let picture = children.iter().find(|child| child["type"] == "picture").unwrap();
    let shape = children.iter().find(|child| child["id"].as_str().unwrap().ends_with("-n-client")).unwrap();
    let [label_x, _, label_width, _] = text_frame(shape);
    assert_eq!(shape["text"], "Client");
    let connector = children.iter().find(|child| child["type"] == "connector").unwrap();
    assert_eq!(picture["base64"], spec["nodes"][0]["icon"]["base64"]);
    assert_eq!(picture["alt"], "Client icon");
    assert_eq!(picture["width"].as_f64().unwrap() / picture["height"].as_f64().unwrap(), 2.0);
    assert!(picture["x"].as_f64().unwrap() >= 48.0);
    assert!(picture["y"].as_f64().unwrap() >= 160.0);
    assert!(picture["y"].as_f64().unwrap() + picture["height"].as_f64().unwrap() <= 256.0);
    assert!(picture["x"].as_f64().unwrap() + picture["width"].as_f64().unwrap() < label_x);
    assert!(label_x + label_width <= 248.0);
    assert!(connector["start"]["element_id"].as_str().unwrap().ends_with("-n-client"));
    let saved = execute_request(json!({"op":"export","deck":deck(element)})).unwrap();
    let bytes = STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap();
    let package = Package::open(bytes).unwrap();
    assert!(package.text("ppt/slides/slide1.xml").unwrap().contains("<p:pic>"));
    assert_eq!(package.parts().keys().filter(|name| name.starts_with("ppt/media/")).count(), 1);
    let opened = execute_request(json!({"op":"open_presentation","id":"icon-open","base64":saved["base64"]})).unwrap();
    let restored = opened["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().find(|child| child["type"] == "picture").unwrap();
    assert_eq!(restored["base64"], spec["nodes"][0]["icon"]["base64"]);
    let mut default_width = graph();
    default_width["nodes"][0]["width"] = json!(176);
    default_width["nodes"][0]["label"] = json!("Application");
    default_width["nodes"][0]["icon"] = node_icon("#0017c1");
    let compact = execute_request(json!({"op":"create_graph","id":"compact","spec":default_width})).unwrap();
    let compact_shape = compact["children"].as_array().unwrap().iter().find(|child| child["id"].as_str().unwrap().ends_with("-n-client")).unwrap();
    assert!(text_frame(compact_shape)[2] >= 97.0);
}

#[test]
fn graph_icons_reject_invalid_images_and_preserve_icon_free_output() {
    let icon = node_icon("#007a4d");
    for replacement in [
        json!({"base64":"https://example.invalid/icon.png","mime_type":"image/png","alt":"URL"}),
        json!({"base64":STANDARD.encode("<svg/>"),"mime_type":"image/svg+xml","alt":"Raw SVG"}),
        json!({"base64":icon["base64"],"mime_type":"image/jpeg","alt":"Wrong MIME"}),
        json!({"base64":icon["base64"],"mime_type":"image/png","alt":"x".repeat(501)}),
        json!({"base64":icon["base64"],"mime_type":"image/png","alt":"External","url":"https://example.invalid/icon.png"}),
    ] {
        let mut spec = graph(); spec["nodes"][0]["icon"] = replacement;
        assert!(execute_request(json!({"op":"create_graph","id":"bad-icon","spec":spec})).is_err());
        assert!(execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"move","ids":["client"],"dx":8,"dy":0}]})).is_err());
    }
    let mut excessive = graph();
    excessive["nodes"] = json!((0..4).map(|index| json!({"id":format!("node-{index}"),"label":"Node","x":48,"y":160,"icon":{"base64":"A".repeat(800000),"mime_type":"image/png"}})).collect::<Vec<_>>());
    excessive["edges"] = json!([]);
    assert!(execute_request(json!({"op":"create_graph","id":"budget","spec":excessive})).unwrap_err().to_string().contains("3 MiB"));
    let original = execute_request(json!({"op":"create_graph","id":"unchanged","spec":graph()})).unwrap();
    let mut without_icon = graph(); without_icon["nodes"][0]["icon"] = Value::Null;
    assert_eq!(original, execute_request(json!({"op":"create_graph","id":"unchanged","spec":without_icon})).unwrap());
}

#[test]
fn graph_icons_follow_nodes_for_all_shapes_without_changing_connection_sites() {
    let icon = node_icon("#0017c1");
    for kind in ["rectangle", "rounded_rectangle", "ellipse", "diamond", "cylinder", "cloud"] {
        let mut spec = graph(); spec["nodes"][0]["kind"] = json!(kind);
        let plain = execute_request(json!({"op":"create_graph","id":"plain","spec":spec})).unwrap();
        spec["nodes"][0]["icon"] = icon.clone();
        let original = execute_request(json!({"op":"create_graph","id":"icon","spec":spec})).unwrap();
        let children = original["children"].as_array().unwrap();
        let picture = children.iter().find(|child| child["type"] == "picture").unwrap();
        let plain_edge = plain["children"].as_array().unwrap().iter().find(|child| child["type"] == "connector").unwrap();
        let icon_edge = children.iter().find(|child| child["type"] == "connector").unwrap();
        assert_eq!(plain_edge["start"]["site"], icon_edge["start"]["site"], "{kind}");
        assert_eq!(plain_edge["x"], icon_edge["x"], "{kind}");
        let moved = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"move","ids":["client"],"dx":24,"dy":16}]})).unwrap();
        assert_eq!(moved["nodes"][0]["icon"], icon);
        let rendered = execute_request(json!({"op":"create_graph","id":"moved","spec":moved})).unwrap();
        let shifted = rendered["children"].as_array().unwrap().iter().find(|child| child["type"] == "picture").unwrap();
        assert_eq!(shifted["x"].as_f64().unwrap(), picture["x"].as_f64().unwrap() + 24.0);
        assert_eq!(shifted["y"].as_f64().unwrap(), picture["y"].as_f64().unwrap() + 16.0);
    }
}

#[test]
fn graph_icon_metadata_reopens_replaces_removes_and_undoes_with_stale_image_protection() {
    let mut spec = graph(); spec["nodes"][0]["icon"] = node_icon("#0017c1");
    let document = execute_request(json!({"op":"create_presentation","id":"graph-icons","title":"Icon history","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"architecture","spec":spec})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"icons-open","base64":saved["base64"]})).unwrap();
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    assert_eq!(opened["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0]["icon"], spec["nodes"][0]["icon"]);
    let changed_icon = node_icon("#007a4d");
    let mut replacement = spec.clone(); replacement["nodes"][0]["icon"] = changed_icon.clone();
    let updated = execute_request(json!({"op":"update_graph","document":opened["document"],"expected_revision":0,"slide_id":"slide-1","id":"architecture","spec":replacement})).unwrap();
    let updated_saved = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let updated_opened = execute_request(json!({"op":"open_presentation","id":"icons-updated","base64":updated_saved["base64"]})).unwrap();
    assert_eq!(updated_opened["document"]["parts"][0]["stale"], false);
    assert_eq!(updated_opened["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0]["icon"], changed_icon);
    replacement["nodes"][0]["icon"] = Value::Null;
    let removed = execute_request(json!({"op":"update_graph","document":updated["document"],"expected_revision":1,"slide_id":"slide-1","id":"architecture","spec":replacement})).unwrap();
    assert!(removed["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().all(|child| child["type"] != "picture"));
    let undone = execute_request(json!({"op":"undo_transaction","document":removed["document"],"expected_revision":2,"receipt":removed["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], updated["document"]["hash"]);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], updated_saved["base64"]);
    let mut package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    let image_path = package.parts().keys().find(|name| name.starts_with("ppt/media/")).unwrap().clone();
    package.replace_part(&image_path, STANDARD.decode(changed_icon["base64"].as_str().unwrap()).unwrap()).unwrap();
    // The record stores the icon as a reference to the picture that the slide draws (issue 123), so once another editor replaces that
    // picture, the record cannot draw the graph again: it leaves management with a warning, and the replaced picture stays on the slide.
    let external = execute_request(json!({"op":"open_presentation","id":"external-icon","base64":STANDARD.encode(package.save().unwrap())})).unwrap();
    assert_eq!(external["document"]["parts"].as_array().map_or(0, Vec::len), 0);
    let warnings = external["warnings"].to_string();
    assert!(warnings.contains("PART_METADATA_UNMANAGED") && warnings.contains("spec.data.graph.nodes[0].icon.base64"), "{warnings}");
    let pictures = external["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().filter(|child| child["type"] == "picture").map(|child| child["base64"].clone()).collect::<Vec<_>>();
    assert_eq!(pictures, [changed_icon["base64"].clone()]);
    assert!(execute_request(json!({"op":"update_graph","document":external["document"],"expected_revision":0,"slide_id":"slide-1","id":"architecture","spec":spec})).unwrap_err().to_string().contains("managed graph metadata not found"));
}

#[test]
fn graph_api_creates_native_attached_nodes_and_recomputes_moved_endpoints() {
    let spec = graph();
    let first = execute_request(json!({"op":"create_graph","id":"topology","spec":spec})).unwrap();
    assert_eq!(first["type"], "group");
    assert_eq!(first, execute_request(json!({"op":"create_graph","id":"topology","spec":spec})).unwrap());
    let edge = first["children"].as_array().unwrap().iter().find(|element| element["type"] == "connector").unwrap();
    assert!(edge["start"]["element_id"].is_string());
    assert!(edge["end"]["element_id"].is_string());
    assert_eq!(edge["x"], 248.0);
    assert_eq!(edge["width"], 312.0);
    let mut moved = spec;
    moved["nodes"][1]["x"] = json!(720);
    let result = execute_request(json!({"op":"create_graph","id":"topology","spec":moved})).unwrap();
    let moved_edge = result["children"].as_array().unwrap().iter().find(|element| element["type"] == "connector").unwrap();
    assert_eq!(moved_edge["width"], 472.0);
    let exported = execute_request(json!({"op":"export","deck":deck(first)})).unwrap();
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap();
    assert!(xml.contains("<p:cxnSp>"));
    assert!(xml.contains("<a:stCxn"));
    assert!(xml.contains("<a:endCxn"));
    assert!(!package.parts().keys().any(|path| path.starts_with("ppt/media/")));
}

#[test]
fn graph_contract_rejects_ambiguous_ids_missing_endpoints_and_excessive_counts() {
    for modify in ["duplicate", "endpoint", "bounds", "count", "group"] {
        let mut spec = graph();
        match modify {
            "duplicate" => spec["nodes"][1]["id"] = json!("client"),
            "endpoint" => spec["edges"][0]["target"] = json!("missing"),
            "bounds" => spec["nodes"][0]["x"] = json!(-1),
            "count" => spec["nodes"] = json!((0..49).map(|index| json!({"id":format!("node-{index}"),"label":"Node","kind":"rectangle","x":48,"y":160,"width":200,"height":96})).collect::<Vec<_>>()),
            "group" => spec["nodes"][0]["group"] = json!("missing"),
            _ => unreachable!(),
        }
        assert!(execute_request(json!({"op":"create_graph","id":"invalid","spec":spec})).is_err(), "{modify}");
    }
    let catalog = execute_request(json!({"op":"graph_catalog"})).unwrap();
    assert_eq!(catalog["limits"]["nodes"], 48);
    assert!(catalog["examples"].as_array().is_some_and(|examples| examples.len() >= 3));
    assert_eq!(execute_request(json!({"op":"part_catalog"})).unwrap()["presets"].as_array().unwrap().len(), 145);
}

#[test]
fn routed_reverse_edges_preserve_geometry_arrows_and_native_connections() {
    let mut spec = graph();
    spec["edges"][0] = json!({"id":"reply","source":"api","target":"client","source_port":"left","target_port":"right","route":"elbow","label":"Reply","start_arrow":true,"dashed":true});
    let element = execute_request(json!({"op":"create_graph","id":"reverse","spec":spec})).unwrap();
    let edge = element["children"].as_array().unwrap().iter().find(|element| element["type"] == "connector").unwrap();
    let points = edge["routing"]["points"].as_array().unwrap();
    assert!(points.len() >= 3);
    assert_eq!(points.first().unwrap()[0], 1.0);
    assert_eq!(points.last().unwrap()[0], 0.0);
    assert!(points.windows(2).all(|pair| pair[0][0] == pair[1][0] || pair[0][1] == pair[1][1]));
    let exported = execute_request(json!({"op":"export","deck":deck(element.clone())})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"reverse-open","base64":exported["base64"]})).unwrap();
    let restored = opened["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().find(|element| element["type"] == "connector").unwrap();
    assert_eq!(restored["routing"], edge["routing"]);
    assert_eq!(restored["arrow"], true);
    let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap();
    assert!(xml.contains("<a:prstGeom prst=\"bentConnector3\""));
    assert!(xml.contains("<a:headEnd type=\"triangle\""));
    assert!(xml.contains("<a:prstDash val=\"dash\""));
}

#[test]
fn graph_routes_use_office_presets_in_every_port_direction() {
    for route in ["straight", "elbow"] {
        for source_port in ["top", "left", "bottom", "right"] {
            for target_port in ["top", "left", "bottom", "right"] {
                let mut spec = graph();
                spec["edges"][0] = json!({"id":"route","source":"api","target":"client","source_port":source_port,"target_port":target_port,"route":route,"start_arrow":true,"dashed":true});
                let element = execute_request(json!({"op":"create_graph","id":"ports","spec":spec})).unwrap();
                let edge = element["children"].as_array().unwrap().iter().find(|element| element["type"] == "connector").unwrap();
                let exported = execute_request(json!({"op":"export","deck":deck(element.clone())})).unwrap();
                let package = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
                let xml = package.text("ppt/slides/slide1.xml").unwrap();
                assert!(!xml.contains("<a:custGeom>"), "{route} {source_port} {target_port}");
                assert!(xml.contains("Connector"), "{route} {source_port} {target_port}");
                let opened = execute_request(json!({"op":"open_presentation","id":"ports-open","base64":exported["base64"]})).unwrap();
                let restored = opened["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap().iter().find(|element| element["type"] == "connector").unwrap();
                assert_eq!(restored["routing"], edge["routing"], "{route} {source_port} {target_port}");
                assert_eq!(restored["start"], edge["start"]);
                assert_eq!(restored["end"], edge["end"]);
                assert_eq!(restored["arrow"], true);
                assert_eq!(restored["flip_v"], false);
            }
        }
    }
}

#[test]
fn routed_connectors_reject_unrepresentable_paths_before_export() {
    for points in [
        json!([[0,0],[0.25,0.25],[1,1]]),
        json!([[0.1,0],[1,1]]),
        json!([[0,0],[0.123456,0],[0.123456,1],[1,1]]),
        json!([[0,0],[0.25,0],[0.25,0.75],[1,0.75],[1,1]]),
    ] {
        let mut element = execute_request(json!({"op":"create_graph","id":"invalid-route","spec":graph()})).unwrap();
        let edge = element["children"].as_array_mut().unwrap().iter_mut().find(|element| element["type"] == "connector").unwrap();
        edge["routing"]["points"] = points;
        assert!(execute_request(json!({"op":"export","deck":deck(element)})).is_err());
    }
}

#[test]
fn graph_ports_match_native_shape_connection_sites() {
    use aislide_core::graphs::{GraphNode, Port, endpoint};
    let other: GraphNode = serde_json::from_value(graph()["nodes"][1].clone()).unwrap();
    for (kind, sites, positions) in [
        ("rectangle", [0,1,2,3], [[0.5,0.0],[0.0,0.5],[0.5,1.0],[1.0,0.5]]),
        ("rounded_rectangle", [0,1,2,3], [[0.5,0.0],[0.0,0.5],[0.5,1.0],[1.0,0.5]]),
        ("diamond", [0,1,2,3], [[0.5,0.0],[0.0,0.5],[0.5,1.0],[1.0,0.5]]),
        ("ellipse", [0,2,4,6], [[0.5,0.0],[0.0,0.5],[0.5,1.0],[1.0,0.5]]),
        ("cylinder", [1,2,3,4], [[0.5,0.0],[0.0,0.5],[0.5,1.0],[1.0,0.5]]),
        ("cloud", [3,2,1,0], [[0.5,1235.0/21600.0],[67.0/21600.0,0.5],[0.5,21577.0/21600.0],[21582.0/21600.0,0.5]]),
    ] {
        let node: GraphNode = serde_json::from_value(json!({"id":"node","label":"Node","kind":kind,"x":48,"y":160,"width":200,"height":96})).unwrap();
        for (index, port) in [Port::Top, Port::Left, Port::Bottom, Port::Right].into_iter().enumerate() {
            let actual = endpoint(&node, port, &other);
            assert_eq!(actual.2, sites[index], "{kind} {port:?}");
            assert!((actual.0 - node.x - positions[index][0] * node.width).abs() < 1e-9);
            assert!((actual.1 - node.y - positions[index][1] * node.height).abs() < 1e-9);
            let mut spec = graph(); spec["nodes"][0]["kind"] = json!(kind);
            spec["edges"][0]["source_port"] = serde_json::to_value(port).unwrap();
            let element = execute_request(json!({"op":"create_graph","id":"sites","spec":spec})).unwrap();
            let saved = execute_request(json!({"op":"export","deck":deck(element)})).unwrap();
            execute_request(json!({"op":"open_presentation","id":"sites-open","base64":saved["base64"]})).unwrap();
        }
    }
}

#[test]
fn element_commands_duplicate_managed_graphs_and_remove_attached_edges_atomically() {
    let document = execute_request(json!({"op":"create_presentation","id":"element-commands","title":"Objects","setup":{"design_preset":"none"}})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"architecture","spec":graph()})).unwrap();
    let duplicated = execute_request(json!({"op":"edit_elements","document":inserted["document"],"expected_revision":1,"slide_id":"slide-1","operations":[{"op":"duplicate","id":"architecture","new_id":"copy"}]})).unwrap();
    assert_eq!(duplicated["document"]["parts"].as_array().unwrap().len(), 2);
    assert!(duplicated["document"]["parts"].as_array().unwrap().iter().all(|part| part["stale"] == false));
    let removed = execute_request(json!({"op":"edit_elements","document":duplicated["document"],"expected_revision":2,"slide_id":"slide-1","operations":[{"op":"remove","id":"copy"}]})).unwrap();
    assert_eq!(removed["document"]["parts"].as_array().unwrap().len(), 1);
    let undone = execute_request(json!({"op":"undo_transaction","document":removed["document"],"expected_revision":3,"receipt":removed["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], duplicated["document"]["hash"]);
}

/// The copy of a diagram has names of its own, as if it had been drawn under its ID, so an update of either finds what somebody has set in it.
#[test]
fn a_copied_diagram_keeps_what_is_set_in_it_when_it_changes() {
    let document = execute_request(json!({"op":"create_presentation","id":"copied-graph","title":"Objects","setup":{"design_preset":"none"}})).unwrap();
    let document = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":graph()})).unwrap()["document"].clone();
    let select = |operation: Value, clipboard: &Value| execute_request(json!({"op":"edit_selection","document":document,"expected_revision":1,"slide_id":"slide-1","operation":operation,"clipboard":clipboard})).unwrap();
    let mut clipboard = select(json!({"op":"copy","ids":["flow"],"format":"keep_source_formatting"}), &Value::Null)["clipboard"].clone();
    let paste = |prefix: &str, clipboard: &Value| select(json!({"op":"paste","id_prefix":prefix,"dx":0,"dy":0}), clipboard)["transaction"]["document"].clone();
    let duplicated = execute_request(json!({"op":"edit_elements","document":document,"expected_revision":1,"slide_id":"slide-1","operations":[{"op":"duplicate","id":"flow","new_id":"flow2"}]})).unwrap()["document"].clone();
    let copy = |document: &Value| document["deck"]["slides"][0]["elements"].as_array().unwrap().last().unwrap().clone();
    let names = |group: &Value| group["children"].as_array().unwrap().iter().map(|child| child["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    for (id, document) in [("flow2", duplicated), ("pasted-1", paste("pasted", &clipboard))] {
        let (drawn, client) = (copy(&document), format!("{id}.graph-n-client"));
        let mut spec = graph();
        assert_eq!(drawn["id"], id);
        assert_eq!(names(&drawn), names(&execute_request(json!({"op":"create_graph","id":id,"spec":spec})).unwrap()));
        assert_eq!(graph_child(&drawn, "-e-request")["start"]["element_id"], client);

        spec["nodes"][0]["label"] = json!("Browser");
        let updated = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":2,"expected_hash":document["hash"],"operations":[
            {"op":"set_accessibility","slide_id":"slide-1","element_id":client,"metadata":{"title":"Entry point"}},
            {"op":"update_graph","slide_id":"slide-1","id":id,"spec":spec}
        ]})).unwrap();
        assert!(updated.get("dropped_review").is_none(), "{id}: {}", updated["dropped_review"]);
        assert_eq!(graph_child(&copy(&updated["document"]), "-n-client")["text"], "Browser", "{id}");
        assert_eq!(names(&copy(&updated["document"])), names(&drawn));
        let mut expected = json!({}); expected[client.as_str()] = json!({"title":"Entry point"});
        assert_eq!(updated["document"]["deck"]["slides"][0]["review"]["accessibility"], expected);
    }
    // What comes from elsewhere is no managed diagram, and none can have an ID as long as this one, so the names in the copy are counted.
    let long = "p".repeat(60);
    clipboard.as_object_mut().unwrap().remove("source_document");
    let pasted = copy(&paste(&long, &clipboard));
    assert_eq!(names(&pasted), (2..names(&pasted).len() + 2).map(|number| format!("{long}-{number}")).collect::<Vec<_>>());
}

#[test]
fn the_longest_ids_of_a_part_and_of_its_nodes_fit_in_the_names() {
    let (root, node, edge) = ("r".repeat(40), "n".repeat(24), "e".repeat(24));
    let mut spec = graph();
    spec["nodes"][0]["id"] = json!(node); spec["nodes"][0]["icon"] = node_icon("#007a4d");
    spec["edges"][0]["id"] = json!(edge); spec["edges"][0]["source"] = json!(node); spec["edges"][0]["badge"] = json!({"number":1});
    let part = json!({"version":1,"preset":"diagram/custom","title":"Service topology","subtitle":"Synthetic example","data":{"kind":"diagram","graph":spec},"layout":{"x":64,"y":100,"width":1152,"height":512,"show_title":true}});
    for request in [json!({"op":"create_graph","id":root,"spec":spec}), json!({"op":"create_part","id":root,"spec":part})] {
        let element = execute_request(request).unwrap();
        for name in [format!("{root}.graph-ni-{node}"), format!("{root}.graph-eb-{edge}")] { assert_eq!(graph_child(&element, &name)["id"], name); }
        assert!(element["children"].as_array().unwrap().iter().all(|child| child["id"].as_str().unwrap().len() <= 80));
        execute_request(json!({"op":"new_document","id":"longest","deck":deck(element)})).unwrap();
    }
}

/// Whoever numbers the nodes or the edges anew leaves every comment, description and link on another one.
#[test]
fn an_update_that_gives_the_entries_other_ids_says_so() {
    let spec = |nodes: &[(&str, &str)]| json!({"version":1,"title":"Search","show_title":false,"edges":[],
        "nodes":nodes.iter().enumerate().map(|(index, (id, label))| json!({"id":id,"label":label,"x":40 + 260 * index,"y":120,"width":200,"height":80})).collect::<Vec<_>>()});
    let document = execute_request(json!({"op":"create_presentation","id":"renumbered","title":"Search","setup":{"design_preset":"none"}})).unwrap();
    let document = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":spec(&[("n1", "Documents"), ("n2", "Index")])})).unwrap()["document"].clone();
    let update = |document: &Value, spec: Value| {
        let updated = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"update_graph","slide_id":"slide-1","id":"flow","spec":spec}]})).unwrap();
        let warnings = updated["render_warnings"].as_array().into_iter().flatten().filter(|warning| warning["code"] == "GRAPH_IDS_RENUMBERED").cloned().collect::<Vec<_>>();
        (updated["document"].clone(), warnings)
    };
    let warnings = |nodes: &[(&str, &str)]| update(&document, spec(nodes)).1;
    let found = warnings(&[("n1", "People"), ("n2", "Documents"), ("n3", "Index")]);
    assert!(found.len() == 1 && found[0]["element_id"] == "flow" && found[0]["page_index"] == 0, "{found:?}");
    let message = found[0]["message"].as_str().unwrap();
    assert!(message.contains("'Documents' was n1 and is n2") && message.contains("'Index' was n2 and is n3") && !message.contains("People"), "{message}");
    // Other words, a new node in front, a node that is gone, a new ID in place of an old one, and a label that says nothing about which node it is.
    for nodes in [&[("n1", "Files"), ("n2", "Index")][..], &[("n0", "People"), ("n1", "Documents"), ("n2", "Index")], &[("n2", "Index")], &[("docs", "Documents"), ("n2", "Index")], &[("n1", "Index"), ("n2", "Index")]] {
        assert_eq!(warnings(nodes), Vec::<Value>::new(), "{nodes:?}");
    }
    let joined = |edges: &[(&str, &str, [&str; 2])]| {
        let mut spec = spec(&[("n1", "Documents"), ("n2", "Index"), ("n3", "Answers")]);
        spec["edges"] = edges.iter().map(|(id, label, [source, target])| json!({"id":id,"label":label,"source":source,"target":target})).collect();
        spec
    };
    let (document, found) = update(&document, joined(&[("e1", "feeds", ["n1", "n2"]), ("e2", "gives", ["n2", "n3"])]));
    assert_eq!(found, Vec::<Value>::new());
    let (_, found) = update(&document, joined(&[("e1", "asks", ["n3", "n2"]), ("e2", "feeds", ["n1", "n2"]), ("e3", "gives", ["n2", "n3"])]));
    let message = found[0]["message"].as_str().unwrap();
    assert!(message.contains("'feeds' was e1 and is e2") && message.contains("'gives' was e2 and is e3") && !message.contains("asks"), "{message}");
    let (_, found) = update(&document, joined(&[("e0", "asks", ["n3", "n2"]), ("e1", "feeds", ["n1", "n2"]), ("e2", "returns", ["n2", "n3"])]));
    assert_eq!(found, Vec::<Value>::new());
}

/// What a diagram has left on the slide keeps its names, so another diagram there needs an ID of its own.
#[test]
fn a_diagram_that_was_taken_apart_leaves_its_names_in_use() {
    let document = execute_request(json!({"op":"create_presentation","id":"apart","title":"Objects","setup":{"design_preset":"none"}})).unwrap();
    let document = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":graph()})).unwrap()["document"].clone();
    let document = execute_request(json!({"op":"detach_part","document":document,"expected_revision":1,"slide_id":"slide-1","id":"flow"})).unwrap()["document"].clone();
    let document = execute_request(json!({"op":"edit_selection","document":document,"expected_revision":2,"slide_id":"slide-1","operation":{"op":"ungroup","ids":["flow"]}})).unwrap()["transaction"]["document"].clone();
    let insert = |id: &str| execute_request(json!({"op":"insert_graph","document":document,"expected_revision":3,"slide_id":"slide-1","id":id,"spec":graph()}));
    let error = insert("flow").unwrap_err().to_string();
    assert!(error.contains("duplicate element ID"), "{error}");
    insert("flow2").unwrap();
}

#[test]
fn the_diagnostics_of_a_diagram_name_it_and_its_elements() {
    let created = execute_request(json!({"op":"create_graph","id":"flow","spec":boundary_feedback_graph(),"include_diagnostics":true})).unwrap();
    let findings = created["diagnostics"]["findings"].as_array().unwrap();
    assert!(!findings.is_empty() && findings.iter().all(|finding| finding["graph_id"] == "flow"), "{findings:?}");
    let known = created["element"]["children"].as_array().unwrap();
    for id in findings.iter().flat_map(|finding| finding["element_ids"].as_array().unwrap()) {
        assert!(id.as_str().unwrap().starts_with("flow.graph-") && known.iter().any(|child| child["id"] == *id), "{id}");
    }
}

#[test]
fn managed_graphs_share_parts_history_and_preserve_native_edits() {
    let mut scene = deck(json!({})); scene["slides"][0]["elements"] = json!([]);
    let document = execute_request(json!({"op":"new_document","id":"managed","deck":scene})).unwrap();
    let inserted = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide","id":"architecture","spec":graph()})).unwrap();
    assert_eq!(inserted["document"]["parts"][0]["spec"]["preset"], "diagram/custom");
    let saved = execute_request(json!({"op":"export_presentation","document":inserted["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"managed-open","base64":saved["base64"]})).unwrap();
    assert_eq!(opened["document"]["parts"][0]["stale"], false);
    let mut spec = graph(); spec["nodes"][1]["x"] = json!(720); spec["edges"][0]["route"] = json!("elbow");
    let updated = execute_request(json!({"op":"update_graph","document":opened["document"],"expected_revision":0,"slide_id":"slide","id":"architecture","spec":spec})).unwrap();
    let updated_saved = execute_request(json!({"op":"export_presentation","document":updated["document"]})).unwrap();
    let updated_opened = execute_request(json!({"op":"open_presentation","id":"updated","base64":updated_saved["base64"]})).unwrap();
    assert_eq!(updated_opened["document"]["parts"][0]["stale"], false);
    assert_eq!(updated_opened["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][1]["x"], 720.0);
    let undone = execute_request(json!({"op":"undo_transaction","document":updated["document"],"expected_revision":1,"receipt":updated["receipt"]})).unwrap();
    assert_eq!(undone["document"]["hash"], opened["document"]["hash"]);
    assert_eq!(execute_request(json!({"op":"export_presentation","document":undone["document"]})).unwrap()["base64"], saved["base64"]);
    let mut package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replace(">API<", ">Changed externally<");
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let external = execute_request(json!({"op":"open_presentation","id":"external","base64":STANDARD.encode(package.save().unwrap())})).unwrap();
    assert_eq!(external["document"]["parts"][0]["stale"], true);
    assert!(execute_request(json!({"op":"update_graph","document":external["document"],"expected_revision":0,"slide_id":"slide","id":"architecture","spec":graph()})).unwrap_err().to_string().contains("stale"));
}

#[test]
fn graph_operations_move_groups_align_and_remove_incident_edges_atomically() {
    let mut spec = graph();
    spec["groups"] = json!([{"id":"zone","label":"Boundary","x":16,"y":104,"width":300,"height":240}]);
    spec["nodes"][0]["group"] = json!("zone");
    let moved = execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"move","ids":["zone","client"],"dx":32,"dy":8}]})).unwrap();
    assert_eq!(moved["nodes"][0]["x"], 80.0);
    assert_eq!(moved["groups"][0]["x"], 48.0);
    let removed = execute_request(json!({"op":"transform_graph","spec":moved,"operations":[{"op":"remove","ids":["client"]}]})).unwrap();
    assert_eq!(removed["nodes"].as_array().unwrap().len(), 1);
    assert!(removed["edges"].as_array().unwrap().is_empty());
    let aligned = execute_request(json!({"op":"transform_graph","spec":graph(),"operations":[{"op":"align","ids":["client","api"],"alignment":"top"}]})).unwrap();
    assert_eq!(aligned["nodes"][0]["y"], aligned["nodes"][1]["y"]);
    let arranged = execute_request(json!({"op":"transform_graph","spec":graph(),"operations":[{"op":"layout","columns":2}]})).unwrap();
    assert_ne!(arranged["nodes"][0]["x"], arranged["nodes"][1]["x"]);
    execute_request(json!({"op":"create_graph","id":"arranged","spec":arranged})).unwrap();
    assert!(execute_request(json!({"op":"transform_graph","spec":graph(),"operations":[{"op":"move","ids":["client"],"dx":10000,"dy":0}]})).is_err());
}

fn lane_diagram() -> Value {
    json!({"version":1,"title":"Swimlane","subtitle":"","show_title":false,
        "groups":[
            {"id":"L0","label":"Lane A","x":0,"y":0,"width":1152,"height":200},
            {"id":"L1","label":"Lane B","x":0,"y":216,"width":1152,"height":240}
        ],"nodes":[
            {"id":"a","label":"Start","kind":"rounded_rectangle","x":40,"y":70,"width":160,"height":64,"group":"L0"},
            {"id":"b","label":"Review","detail":"Check the request","kind":"rounded_rectangle","x":300,"y":290,"width":236,"height":100,"group":"L1"},
            {"id":"c","label":"調査を任せる","detail":"playbook を実行","kind":"rounded_rectangle","x":700,"y":300,"width":150,"height":76,"group":"L1","font_size":16,"detail_font_size":14}
        ],"edges":[
            {"id":"e1","source":"a","target":"b","route":"elbow","source_port":"right","target_port":"top"},
            {"id":"e2","source":"b","target":"c","route":"straight"}
        ]})
}

fn lane_part(graph: Value) -> Value {
    json!({"version":1,"preset":"diagram/custom","title":graph["title"].clone(),"data":{"kind":"diagram","graph":graph},"layout":{"x":64,"y":104,"width":1152,"height":512,"show_title":false}})
}

fn lane_result(graph: Value) -> Value {
    let document = execute_request(json!({"op":"create_presentation","id":"lanes-document","title":"Lanes","setup":{"design_preset":"none"}})).unwrap();
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[
        {"op":"add_part","slide_id":"slide-1","id":"lanes","spec":lane_part(graph)}
    ]})).unwrap()
}

fn preflight_codes(document: &Value, code: &str) -> Vec<Value> { preflight_codes_with(document, code, json!({})) }

fn preflight_codes_with(document: &Value, code: &str, options: Value) -> Vec<Value> {
    let report = execute_request(json!({"op":"preflight_presentation","document":document,"options":options})).unwrap();
    report["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == code).cloned().collect()
}

#[test]
fn issue82_cross_lane_connectors_and_engine_set_node_padding_are_not_findings() {
    let result = lane_result(lane_diagram());
    let document = &result["document"];
    assert_eq!(result["diagnostics"]["findings"], json!([]), "{result}");
    assert!(preflight_codes(document, "CONNECTOR_LABEL_INTERFERENCE").is_empty());
    assert!(preflight_codes(document, "CONTAINER_PADDING").is_empty());
    let lanes = &document["deck"]["slides"][0]["elements"][0];
    for node in ["-n-a", "-n-b", "-n-c"] {
        let padding = &nested_child(lanes, node)["format"]["padding"];
        assert!(padding["top"].as_f64().unwrap() >= 8.0 && padding["bottom"].as_f64().unwrap() >= 8.0, "{node}: {padding}");
    }
    // Raising the padding of the detail node keeps its text where the layout put it, within the node.
    let node = nested_child(lanes, "-n-c");
    assert_eq!((node["height"].as_f64(), node["format"]["padding"]["top"].as_f64(), node["format"]["padding"]["bottom"].as_f64()), (Some(76.0), Some(8.0), Some(8.0)));
    assert_eq!(node["text"], "調査を任せる\nplaybook を実行");
}

#[test]
fn issue82_a_connector_over_the_group_heading_is_reported_with_its_part() {
    let mut graph = lane_diagram();
    graph["nodes"].as_array_mut().unwrap().push(json!({"id":"d","label":"Done","kind":"rounded_rectangle","x":40,"y":330,"width":160,"height":64,"group":"L1"}));
    graph["edges"].as_array_mut().unwrap().push(json!({"id":"e3","source":"a","target":"d","route":"manual","source_port":"left","target_port":"left","waypoints":[[30,102],[30,362]]}));
    let result = lane_result(graph);
    let findings = preflight_codes(&result["document"], "CONNECTOR_LABEL_INTERFERENCE");
    assert_eq!(findings.len(), 1, "only the connector that crosses the heading text: {findings:?}");
    let ids = findings[0]["element_ids"].as_array().unwrap();
    assert!(ids[0].as_str().unwrap().ends_with("-g-L1") && ids[1].as_str().unwrap().ends_with("-e-e3"), "{ids:?}");
    assert_eq!(findings[0]["severity"], "warning");
    assert_eq!(findings[0]["part_ids"], json!(["lanes"]));
}

#[test]
fn issue82_findings_name_the_managed_part_only_for_objects_inside_it() {
    let result = lane_result(lane_diagram());
    let document = &result["document"];
    let added = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[
        {"op":"add_elements","slide_id":"slide-1","elements":[{"type":"text","id":"note","x":64,"y":640,"width":300,"height":30,"text":"Small note","font_size":10,"color":"000000","bold":false}]}
    ]})).unwrap();
    let findings = preflight_codes(&added["document"], "SMALL_TEXT");
    let inside: Vec<_> = findings.iter().filter(|finding| finding["element_ids"][0].as_str().unwrap().contains("-n-")).collect();
    assert!(!inside.is_empty() && inside.iter().all(|finding| finding["part_ids"] == json!(["lanes"])), "{findings:?}");
    let note = findings.iter().find(|finding| finding["element_ids"] == json!(["note"])).unwrap();
    assert!(note.get("part_ids").is_none(), "{note}");
}

#[test]
fn issue82_a_changed_diagram_keeps_the_frame_test_for_its_group_headings() {
    let result = lane_result(lane_diagram());
    let saved = execute_request(json!({"op":"export_presentation","document":result["document"]})).unwrap();
    let mut package = Package::open(STANDARD.decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().replace(">Start<", ">Begin<");
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    let changed = execute_request(json!({"op":"open_presentation","id":"changed-lanes","base64":STANDARD.encode(package.save().unwrap())})).unwrap();
    assert_eq!(changed["document"]["parts"][0]["stale"], true);
    let findings = preflight_codes(&changed["document"], "CONNECTOR_LABEL_INTERFERENCE");
    assert!(findings.iter().any(|finding| finding["element_ids"][0].as_str().unwrap().ends_with("-g-L1")), "an edited diagram is no longer verified: {findings:?}");
}

#[test]
fn issue82_text_that_cannot_keep_the_padding_floor_is_reported_by_the_diagram() {
    let mut graph = lane_diagram();
    graph["nodes"].as_array_mut().unwrap().push(json!({"id":"tight","label":"Tight node","detail":"Detail text","kind":"rounded_rectangle","x":900,"y":300,"width":200,"height":60,"group":"L1","font_size":16,"detail_font_size":16}));
    let result = lane_result(graph.clone());
    let diagnostics = result["diagnostics"]["findings"].as_array().unwrap();
    let finding = diagnostics.iter().find(|finding| finding["code"] == "GRAPH_NODE_PADDING").unwrap_or_else(|| panic!("{result}"));
    assert_eq!((finding["severity"].as_str(), finding["entity_id"].as_str()), (Some("warning"), Some("tight")));
    assert!(finding["element_ids"][0].as_str().unwrap().ends_with("-n-tight"));
    assert_eq!(diagnostics.iter().filter(|finding| finding["code"] == "GRAPH_NODE_PADDING").count(), 1, "the nodes that fit are not reported");
    // The layout is not pushed out to meet the floor; preflight still sees the card as it is, and names the part to edit.
    let padding = preflight_codes(&result["document"], "CONTAINER_PADDING");
    assert_eq!(padding.len(), 1, "{padding:?}");
    assert!(padding[0]["element_ids"][0].as_str().unwrap().ends_with("-n-tight"));
    assert_eq!(padding[0]["part_ids"], json!(["lanes"]));
    // The reported height is enough: the same text then keeps the padding.
    let message = finding["message"].as_str().unwrap();
    let required: f64 = message.split("at least ").nth(1).unwrap().split("px").next().unwrap().parse().unwrap();
    assert!(required > 60.0, "{message}");
    graph["nodes"][3]["height"] = json!(required);
    let grown = lane_result(graph);
    assert_eq!(grown["diagnostics"]["findings"], json!([]), "{grown}");
    assert!(preflight_codes(&grown["document"], "CONTAINER_PADDING").is_empty());
}

// A node whose Japanese detail wraps so that one character is left on the last line at some widths. Which widths depend on the installed
// fonts, so the tests look for one at which `detail_fit:"shrink"` reduces the detail instead of assuming it.
fn detail_graph(width: u32, fit: Option<&str>, detail_font_size: Option<u32>) -> Value {
    let mut node = json!({"id":"n","label":"分析者（人）","font_size":17,"detail":"Unified RBAC でアクセス権限を付与する","kind":"rounded_rectangle","x":40,"y":40,"width":width,"height":160});
    if let Some(fit) = fit { node["detail_fit"] = json!(fit); }
    if let Some(size) = detail_font_size { node["detail_font_size"] = json!(size); }
    json!({"version":1,"title":"Detail","show_title":false,"nodes":[node],"edges":[],"groups":[]})
}

fn drawn_detail_size(element: &Value) -> f64 {
    nested_child(element, "-n-n")["format"]["paragraphs"].as_array().unwrap().last().unwrap()["runs"][0]["style"]["font_size"].as_f64().unwrap()
}

fn created_detail(width: u32, fit: Option<&str>, detail_font_size: Option<u32>) -> (Value, Value) {
    let created = execute_request(json!({"op":"create_graph","id":"detail","spec":detail_graph(width, fit, detail_font_size),"include_diagnostics":true})).unwrap();
    (created["element"].clone(), created["diagnostics"]["findings"].clone())
}

fn shrinking_width(detail_font_size: Option<u32>) -> u32 {
    let requested = detail_font_size.map_or(13.6, f64::from);
    (140..=300).find(|width| drawn_detail_size(&created_detail(*width, Some("shrink"), detail_font_size).0) < requested)
        .expect("a CJK-capable font must leave one character alone on a last line at some width")
}

#[test]
fn issue81_detail_keeps_its_size_unless_the_node_opts_into_shrinking() {
    for (specified, requested) in [(Some(15), 15.0), (None, 13.6)] {
        let width = shrinking_width(specified);
        for fit in [None, Some("wrap")] {
            let (element, findings) = created_detail(width, fit, specified);
            assert!((drawn_detail_size(&element) - requested).abs() < 1e-9, "wrap keeps the size and accepts the short last line: {fit:?}");
            assert_eq!(findings, json!([]));
        }
        let (element, findings) = created_detail(width, Some("shrink"), specified);
        let drawn = drawn_detail_size(&element);
        assert!(drawn < requested && drawn >= 12.0, "{drawn}");
        let findings = findings.as_array().unwrap();
        assert_eq!(findings.len(), 1, "{findings:?}");
        let finding = &findings[0];
        assert_eq!((finding["code"].as_str(), finding["severity"].as_str(), finding["entity_id"].as_str()), (Some("GRAPH_NODE_DETAIL_SHRUNK"), Some("info"), Some("n")));
        assert_eq!(finding["font_size"].as_f64(), Some(drawn));
        assert!(finding["element_ids"][0].as_str().unwrap().ends_with("-n-n"));
        let message = finding["message"].as_str().unwrap();
        let origin = if specified.is_some() { "specifies detail_font_size 15.0px" } else { "uses the default detail size 13.6px" };
        assert!(message.contains(&format!("from {requested:.1}px to {drawn:.1}px")) && message.contains(origin) && message.contains("detail_fit to wrap"), "{message}");
    }
}

#[test]
fn issue81_detail_fit_is_a_validated_optional_setting() {
    let width = shrinking_width(Some(15));
    let spec = detail_graph(width, Some("shrink"), Some(15));
    let typed: aislide_core::graphs::GraphSpec = serde_json::from_value(spec.clone()).unwrap();
    assert_eq!(typed.nodes[0].detail_fit, aislide_core::graphs::GraphDetailFit::Shrink);
    assert_eq!(serde_json::to_value(&typed).unwrap()["nodes"][0]["detail_fit"], "shrink");
    let wrap: aislide_core::graphs::GraphSpec = serde_json::from_value(detail_graph(width, Some("wrap"), Some(15))).unwrap();
    assert!(serde_json::to_value(&wrap).unwrap()["nodes"][0].get("detail_fit").is_none(), "the default is omitted from serialization");
    for invalid in [json!("truncate"), Value::Null, json!(true), json!({})] {
        let mut broken = spec.clone(); broken["nodes"][0]["detail_fit"] = invalid;
        assert!(serde_json::from_value::<aislide_core::graphs::GraphSpec>(broken).is_err());
    }
    let catalog = execute_request(json!({"op":"graph_catalog"})).unwrap();
    assert_eq!(catalog["node_text"]["detail_fit"]["default"], "wrap");
    let definitions = &catalog["schema"]["$defs"];
    assert!(definitions["GraphNode"]["properties"].get("detail_fit").is_some());
    assert!(definitions["GraphDetailFit"].to_string().contains("shrink"), "{definitions}");
}

#[test]
fn issue81_managed_parts_report_the_same_reduction_after_add_update_and_reopen() {
    let width = shrinking_width(Some(15));
    let result = lane_result(detail_graph(width, Some("shrink"), Some(15)));
    let shrunk = |value: &Value| value["diagnostics"]["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "GRAPH_NODE_DETAIL_SHRUNK").count();
    assert_eq!(shrunk(&result), 1, "{result}");
    let document = &result["document"];
    let element = &document["deck"]["slides"][0]["elements"][0];
    assert!(drawn_detail_size(element) < 15.0);
    let mut spec = document["parts"][0]["spec"].clone();
    spec["data"]["graph"]["nodes"][0]["detail_fit"] = json!("wrap");
    let updated = execute_request(json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"lanes","spec":spec})).unwrap();
    assert_eq!(updated["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0].get("detail_fit"), None);
    assert_eq!(drawn_detail_size(&updated["document"]["deck"]["slides"][0]["elements"][0]), 15.0, "wrapping restores the size the node asks for");
    assert_eq!(updated["diagnostics"]["findings"], json!([]), "no stale finding survives the update: {updated}");
    let saved = execute_request(json!({"op":"export_presentation","document":result["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"detail-reopened","base64":saved["base64"]})).unwrap();
    assert_eq!(reopened["document"]["parts"][0]["spec"]["data"]["graph"]["nodes"][0]["detail_fit"], "shrink");
    assert_eq!(reopened["document"]["parts"][0]["stale"], false);
}

#[test]
fn issue81_small_text_in_a_managed_node_names_the_node_the_text_and_the_repair() {
    let width = shrinking_width(Some(15));
    let report = |fit: &str| {
        let result = lane_result(detail_graph(width, Some(fit), Some(15)));
        let findings = preflight_codes_with(&result["document"], "SMALL_TEXT", json!({"min_font_size":15}));
        (result, findings)
    };
    let (_, wrapped) = report("wrap");
    assert!(wrapped.iter().all(|finding| !finding["element_ids"][0].as_str().unwrap().ends_with("-n-n")), "a 15px detail meets a floor of 15: {wrapped:?}");
    let (result, findings) = report("shrink");
    let finding = findings.iter().find(|finding| finding["element_ids"][0].as_str().unwrap().ends_with("-n-n")).unwrap_or_else(|| panic!("{findings:?}"));
    assert_eq!(finding["severity"], "warning");
    assert_eq!(finding["part_ids"], json!(["lanes"]));
    let message = finding["message"].as_str().unwrap();
    assert!(message.starts_with("Node 'n' of diagram 'lanes': its detail is drawn at "), "{message}");
    assert!(message.contains("the node asks for 15.0px through detail_font_size; its detail_fit is shrink"), "{message}");
    let suggestions = finding["suggestions"].as_array().unwrap().iter().map(|value| value.as_str().unwrap()).collect::<Vec<_>>().join("\n");
    for expected in ["Widen node 'n'", "Set detail_fit to 'wrap' on node 'n'", "update_part or update_graph on 'lanes'"] { assert!(suggestions.contains(expected), "{expected}: {suggestions}"); }
    let drawn = drawn_detail_size(&result["document"]["deck"]["slides"][0]["elements"][0]);
    assert!(message.contains(&format!("{drawn:.1}px")), "{message} / {drawn}");
}

#[test]
fn issue97_detail_nodes_wrap_headings_by_default_report_shrink_diagnostics_and_name_overflowing_fields() {
    let base_spec = |fit: Option<&str>| {
        let mut with_detail = json!({"id":"with_detail","label":"追加の処理・必要なとき","detail":"余裕が足りなければ、次の経路に分けます","font_size":15,"detail_font_size":13,"x":40,"y":40,"width":170,"height":165});
        if let Some(fit) = fit { with_detail["label_fit"] = json!(fit); }
        let no_detail = json!({"id":"no_detail","label":"追加の処理・必要なとき","font_size":15,"x":260,"y":40,"width":170,"height":165});
        json!({"version":1,"title":"Wrap vs shrink","show_title":false,"nodes":[with_detail, no_detail],"edges":[],"groups":[]})
    };
    let document = execute_request(json!({"op":"create_presentation","id":"issue97","title":"Issue 97","setup":{"design_preset":"none"}})).unwrap();
    for fit in [None, Some("wrap")] {
        let part = json!({"version":1,"preset":"diagram/custom","title":"Wrap vs shrink","data":{"kind":"diagram","graph":base_spec(fit)},"layout":{"x":64,"y":144,"width":1152,"height":512,"show_title":false}});
        let inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"diag","spec":part})).unwrap();
        let group = &inserted["document"]["deck"]["slides"][0]["elements"][0];
        assert_eq!(embedded_label(group, "-nt-with_detail")["font_size"], 15.0, "{fit:?}");
        assert_eq!(embedded_label(group, "-nd-with_detail")["font_size"], 13.0, "{fit:?}");
        assert_eq!(embedded_label(group, "-nt-no_detail")["font_size"], 15.0, "{fit:?}");
        let findings = inserted["diagnostics"]["findings"].as_array().unwrap();
        for entity in ["with_detail", "no_detail"] {
            assert!(findings.iter().any(|finding| finding["code"] == "GRAPH_NODE_LABEL_WRAPPED" && finding["entity_id"] == entity && finding["font_size"] == 15.0),
                "{fit:?} missing wrapped info for {entity}: {findings:?}");
        }
    }

    // Repro step 5: a 170x300 node with parentheses and detail succeeds at 15px heading and 13px detail.
    let tall = json!({"version":1,"preset":"diagram/custom","title":"Tall","data":{"kind":"diagram","graph":{
        "version":1,"title":"Tall","show_title":false,
        "nodes":[{"id":"n1","label":"追加の処理（必要なとき）","detail":"余裕が足りなければ、次の経路に分けます","font_size":15,"detail_font_size":13,"x":40,"y":40,"width":170,"height":300}],
        "edges":[],"groups":[]
    }}});
    let created_tall = execute_request(json!({"op":"create_part","id":"tall","spec":tall})).unwrap();
    assert_eq!(embedded_label(&created_tall, "-nt-n1")["font_size"], 15.0);
    assert_eq!(embedded_label(&created_tall, "-nd-n1")["font_size"], 13.0);

    // Explicit `label_fit: "shrink"` shrinks the single-line heading, caps detail when needed, and reports GRAPH_NODE_LABEL_SHRUNK with detail cap info.
    let shrink_spec = json!({"version":1,"title":"Shrink","show_title":false,
        "nodes":[{"id":"shrunk","label":"追加の処理・必要なとき","label_fit":"shrink","detail":"余裕が足りなければ、次の経路に分けます","font_size":15,"detail_font_size":14,"x":40,"y":40,"width":170,"height":165}],
        "edges":[],"groups":[]});
    let shrunk = execute_request(json!({"op":"create_graph","id":"shrink-diag","spec":shrink_spec,"include_diagnostics":true})).unwrap();
    let heading_drawn = embedded_label(&shrunk["element"], "-nt-shrunk")["font_size"].as_f64().unwrap();
    let detail_drawn = embedded_label(&shrunk["element"], "-nd-shrunk")["font_size"].as_f64().unwrap();
    assert!(heading_drawn < 15.0 && heading_drawn >= 12.0, "{heading_drawn}");
    assert!(detail_drawn <= heading_drawn, "{detail_drawn} vs {heading_drawn}");
    let findings = shrunk["diagnostics"]["findings"].as_array().unwrap();
    let shrink_finding = findings.iter().find(|finding| ["GRAPH_NODE_LABEL_SHRUNK", "GRAPH_NODE_LABEL_SHRINK_LIMIT"].contains(&finding["code"].as_str().unwrap()) && finding["entity_id"] == "shrunk")
        .unwrap_or_else(|| panic!("{findings:?}"));
    if detail_drawn < 14.0 {
        assert!(shrink_finding["message"].as_str().unwrap().contains("detail_font_size 14.0px"), "{shrink_finding}");
    }

    // Overflow messages distinguish `label` vs `detail` and report measured vs available px without leaking `-nt-` / `-nd-`.
    let label_overflow = json!({"version":1,"title":"Overflow","show_title":false,
        "nodes":[{"id":"n1","label":"見出しがとても長く狭い箱の高さに入りきらない合成テキストです","detail":"短い","font_size":20,"detail_font_size":12,"x":40,"y":40,"width":110,"height":80}],
        "edges":[],"groups":[]});
    let label_err = execute_request(json!({"op":"create_graph","id":"ov","spec":label_overflow})).unwrap_err().to_string();
    assert!(label_err.contains("node 'n1'") && label_err.contains("-n-n1") && !label_err.contains("-nt-") && label_err.contains("label does not fit") && label_err.contains("measured ") && label_err.contains("available "), "{label_err}");

    let detail_overflow = json!({"version":1,"title":"Overflow","show_title":false,
        "nodes":[{"id":"n1","label":"短い","detail":"説明文がとても長く狭い箱の残りの高さに入りきらない合成テキストです。さらに行を増やします","font_size":15,"detail_font_size":14,"x":40,"y":40,"width":130,"height":90}],
        "edges":[],"groups":[]});
    let detail_err = execute_request(json!({"op":"create_graph","id":"ov","spec":detail_overflow})).unwrap_err().to_string();
    assert!(detail_err.contains("node 'n1'") && detail_err.contains("-n-n1") && !detail_err.contains("-nd-") && detail_err.contains("detail does not fit") && detail_err.contains("measured ") && detail_err.contains("available "), "{detail_err}");

    // Scaled PartLayouts (`height < 512` and `width < 1152`) also run the #97 pipeline directly: 1-line wrap headings keep their size,
    // `label_fit: "shrink"` wraps at the 12px floor with GRAPH_NODE_LABEL_SHRINK_LIMIT, and overflowing wrap nodes report structured label/detail errors.
    let shorter_part = json!({"version":1,"preset":"diagram/custom","title":"Shorter","data":{"kind":"diagram","graph":{
        "version":1,"title":"Shorter","show_title":true,
        "nodes":[{"id":"c1","label":"短い見出し","detail":"説明文","font_size":20,"detail_font_size":14,"x":40,"y":120,"width":260,"height":180}],
        "edges":[],"groups":[]
    }},"layout":{"x":64,"y":144,"width":1152,"height":424,"show_title":false}});
    let shorter = execute_request(json!({"op":"create_part","id":"shorter","spec":shorter_part})).unwrap();
    assert_eq!(embedded_label(&shorter, "-nt-c1")["font_size"], 20.0);
    assert_eq!(embedded_label(&shorter, "-nd-c1")["font_size"], 14.0);

    // An enlarged PartLayout (`1280x720`) succeeds when the enlarged node frame fits text that overflowed 1152x512.
    let enlarged_graph = json!({
        "version":1,"title":"Enlarged","show_title":false,
        "nodes":[{"id":"e1","label":"拡大後の高さなら収まる二行の見出し","detail":"拡大後の高さなら収まる二行の説明文","font_size":18,"detail_font_size":14,"x":20,"y":20,"width":200,"height":84}],
        "edges":[],"groups":[]
    });
    assert!(execute_request(json!({"op":"create_graph","id":"enlarged-raw","spec":enlarged_graph})).is_err());
    let enlarged_part = json!({"version":1,"preset":"diagram/custom","title":"Enlarged","data":{"kind":"diagram","graph":enlarged_graph},"layout":{"x":0,"y":0,"width":1280,"height":720,"show_title":false}});
    assert!(execute_request(json!({"op":"create_part","id":"enlarged","spec":enlarged_part})).is_ok());

    let narrow_shrink = json!({"version":1,"preset":"diagram/custom","title":"Narrow shrink","data":{"kind":"diagram","graph":{
        "version":1,"title":"Narrow shrink","show_title":false,
        "nodes":[{"id":"s1","label":"半幅でも12pxの下限に達したら折り返す見出し","label_fit":"shrink","detail":"補足","font_size":18,"detail_font_size":14,"x":40,"y":40,"width":340,"height":240}],
        "edges":[],"groups":[]
    }},"layout":{"x":64,"y":144,"width":576,"height":512,"show_title":false}});
    let narrow_inserted = execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"narrow","spec":narrow_shrink})).unwrap();
    let narrow_group = &narrow_inserted["document"]["deck"]["slides"][0]["elements"][0];
    assert_eq!(embedded_label(narrow_group, "-nt-s1")["font_size"], 12.0);
    assert_eq!(embedded_label(narrow_group, "-nd-s1")["font_size"], 12.0);
    assert!(narrow_inserted["diagnostics"]["findings"].as_array().unwrap().iter().any(|f| f["code"] == "GRAPH_NODE_LABEL_SHRINK_LIMIT" && f["entity_id"] == "s1"), "{narrow_inserted}");

    let narrow_wrap_overflow = json!({"version":1,"preset":"diagram/custom","title":"Narrow wrap","data":{"kind":"diagram","graph":{
        "version":1,"title":"Narrow wrap","show_title":false,
        "nodes":[{"id":"w1","label":"半幅で折り返し行数が増えて収まらない長い見出しの合成テキスト","detail":"説明文も複数行になる合成テキスト","font_size":18,"detail_font_size":14,"x":40,"y":40,"width":300,"height":96}],
        "edges":[],"groups":[]
    }},"layout":{"x":64,"y":144,"width":576,"height":512,"show_title":false}});
    let narrow_err = execute_request(json!({"op":"create_part","id":"narrow-ov","spec":narrow_wrap_overflow})).unwrap_err().to_string();
    assert!(narrow_err.contains("node 'w1'") && narrow_err.contains("measured ") && narrow_err.contains("available "), "{narrow_err}");

    // Mixed layout (`width > 1152` + `height < content_height`): vertical compression still applies consistently for both `wrap` and `shrink`
    // rather than failing when a height-compressed diagram is also widened.
    for fit in ["wrap", "shrink"] {
        let mixed_graph = json!({
            "version":1,"title":"Mixed","show_title":false,
            "nodes":[{"id":"m1","label":"見出しの収容確認","label_fit":fit,"detail":"説明文\n補足行","font_size":24,"detail_font_size":16,"x":40,"y":20,"width":220,"height":176}],
            "edges":[],"groups":[]
        });
        let height_only = json!({"version":1,"preset":"diagram/custom","title":"Mixed","data":{"kind":"diagram","graph":mixed_graph},"layout":{"x":0,"y":0,"width":1152,"height":256,"show_title":false}});
        let wider_and_shorter = json!({"version":1,"preset":"diagram/custom","title":"Mixed","data":{"kind":"diagram","graph":mixed_graph},"layout":{"x":0,"y":0,"width":1248,"height":256,"show_title":false}});
        let h_only = execute_request(json!({"op":"create_part","id":"h-only","spec":height_only})).unwrap_or_else(|e| panic!("{fit} height-only failed: {e}"));
        let widened = execute_request(json!({"op":"create_part","id":"widened","spec":wider_and_shorter})).unwrap_or_else(|e| panic!("{fit} widened+shortened failed: {e}"));
        let h_head = embedded_label(&h_only, "-nt-m1")["font_size"].as_f64().unwrap();
        let w_head = embedded_label(&widened, "-nt-m1")["font_size"].as_f64().unwrap();
        let w_detail = embedded_label(&widened, "-nd-m1")["font_size"].as_f64().unwrap();
        assert!(w_head >= 12.0 && w_head >= h_head, "{fit}: widened heading {w_head} regressed below height-only {h_head}");
        assert!(w_detail >= 12.0 && w_detail <= w_head, "{fit}: detail {w_detail} exceeds heading {w_head}");
    }
}

// Issue 141: two nodes `gap` pixels apart and a 27px label on the edge between them. The one-line frame of the label is 62px wide.
fn issue141_gap_graph(gap: u32, y: u32, height: u32) -> Value {
    json!({"version":1,"title":"Gap","show_title":false,"nodes":[
        {"id":"a","label":"利用者","x":8,"y":y,"width":128,"height":height},
        {"id":"b","label":"アプリ","x":136 + gap,"y":y,"width":176,"height":height}
    ],"edges":[{"id":"e","source":"a","target":"b","source_port":"right","target_port":"left","label":"使う","label_font_size":27}],"groups":[]})
}

fn issue141_created(id: &str, spec: &Value) -> Value {
    execute_request(json!({"op":"create_graph","id":id,"spec":spec,"include_diagnostics":true})).unwrap()
}

fn issue141_codes(created: &Value) -> Vec<String> {
    created["diagnostics"]["findings"].as_array().unwrap().iter().map(|finding| finding["code"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn issue141_a_short_label_stays_on_one_line_in_a_gap_that_holds_it_without_the_search_margin() {
    // 64px between the nodes hold the 62px frame, but not with the 3px that the search first keeps free on both sides.
    let created = issue141_created("issue141-gap64", &issue141_gap_graph(64, 192, 96));
    let label = graph_rect(graph_child(&created["element"], "-et-e"));
    assert_eq!(label[2], 62.0, "the frame keeps its one-line width: {label:?}");
    assert_eq!(measured_lines(&created["element"], "-et-e").0, 1);
    assert!(label[0] >= 136.0 && label[0] + label[2] <= 200.0, "{label:?}");
    for node in ["-n-a", "-n-b"] { assert!(!rects_overlap(label, graph_rect(graph_child(&created["element"], node))), "{node}: {label:?}"); }
    assert!((label[1] + label[3] / 2.0 - 240.0).abs() <= 48.0, "the label stays beside its route: {label:?}");
    assert_eq!(created["diagnostics"]["findings"], json!([]));
    // 72px hold the frame with the margin: a position that was clear before does not move.
    let wide = issue141_created("issue141-gap72", &issue141_gap_graph(72, 192, 96));
    assert_eq!(graph_rect(graph_child(&wide["element"], "-et-e")), [141.0, 184.75, 62.0, 47.25]);
    assert_eq!(wide["diagnostics"]["findings"], json!([]));
}

#[test]
fn issue141_a_free_one_line_position_along_the_route_is_found_before_the_frame_narrows() {
    // The middle of both routes lies on the left border of the group (x = 540) and a quarter of the way the node `app` is in the way.
    // Each route also blocks the side of the other label that faces it. Between 30 and 45 % of the way a one-line frame is clear.
    let spec = json!({"version":1,"title":"Border","show_title":false,"groups":[{"id":"g","label":"認証基盤","x":540,"y":96,"width":580,"height":400}],
        "nodes":[{"id":"app","label":"社内アプリ","x":232,"y":200,"width":136,"height":96},{"id":"idp","label":"サインイン窓口","group":"g","x":592,"y":200,"width":240,"height":96}],
        "edges":[
            {"id":"ask","source":"app","target":"idp","source_port":"right","target_port":"left","source_offset":-0.25,"target_offset":-0.25,"label":"認証を依頼","label_font_size":27},
            {"id":"token","source":"idp","target":"app","source_port":"left","target_port":"right","source_offset":0.25,"target_offset":0.25,"label":"トークン","label_font_size":27}]});
    let created = issue141_created("issue141-border", &spec);
    for (edge, width) in [("ask", 143.0), ("token", 116.0)] {
        let suffix = format!("-et-{edge}");
        let label = graph_rect(graph_child(&created["element"], &suffix));
        assert_eq!(label[2], width, "{edge} keeps its one-line width: {label:?}");
        assert_eq!(measured_lines(&created["element"], &suffix).0, 1, "{edge}");
        assert!(label[0] >= 368.0 && label[0] + label[2] <= 540.0, "{edge} lies between the node and the border: {label:?}");
        // The routes run at y = 224 and y = 272; each label is on the outer side of its own.
        if edge == "ask" { assert!(label[1] + label[3] <= 224.0 && label[1] + label[3] >= 200.0, "{label:?}"); } else { assert!(label[1] >= 272.0 && label[1] <= 296.0, "{label:?}"); }
    }
    assert_eq!(created["diagnostics"]["findings"], json!([]));
}

#[test]
fn issue141_a_label_without_a_one_line_position_still_wraps_and_the_wrap_is_reported() {
    // The nodes fill the height of the diagram and leave 40px between them: no place holds the 62px frame, beside the route or beyond the nodes.
    let spec = issue141_gap_graph(40, 8, 496);
    let created = issue141_created("issue141-tall", &spec);
    let label = graph_rect(graph_child(&created["element"], "-et-e"));
    assert_eq!(measured_lines(&created["element"], "-et-e").0, 2);
    assert!(label[0] >= 136.0 && label[0] + label[2] <= 176.0, "the narrowed frame is clear of the nodes: {label:?}");
    let findings = created["diagnostics"]["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{findings:?}");
    let finding = &findings[0];
    assert_eq!((finding["code"].as_str(), finding["severity"].as_str(), finding["entity_id"].as_str()), (Some("GRAPH_EDGE_LABEL_WRAPPED"), Some("info"), Some("e")));
    assert_eq!((finding["lines"].as_u64(), finding["font_size"].as_f64()), (Some(2), Some(27.0)));
    assert!(finding["element_ids"][0].as_str().unwrap().ends_with("-et-e") && finding["element_ids"].as_array().unwrap().len() == 1, "{finding}");
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("2 lines") && message.contains("label_placement"), "{message}");
    // The result of a transaction that draws the diagram carries the same finding.
    let document = execute_request(json!({"op":"create_presentation","id":"issue141-document","title":"Synthetic","setup":{"design_preset":"none"}})).unwrap();
    let part = json!({"version":1,"preset":"diagram/custom","title":"Gap","data":{"kind":"diagram","graph":spec}});
    let added = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{"op":"add_part","slide_id":"slide-1","id":"p1","spec":part}]})).unwrap();
    let reported: Vec<_> = added["diagnostics"]["findings"].as_array().unwrap().iter().map(|finding| (finding["code"].as_str().unwrap(), finding["entity_id"].as_str().unwrap(), finding["slide_id"].as_str().unwrap())).collect();
    assert_eq!(reported, [("GRAPH_EDGE_LABEL_WRAPPED", "e", "slide-1")], "{added}");
}

#[test]
fn issue141_explicit_placement_and_explicit_line_breaks_are_kept_and_not_reported_as_wrapped() {
    // The author's placement keeps its frame, clear of the nodes or not.
    let mut placed = issue141_gap_graph(64, 192, 96);
    placed["edges"][0]["label_placement"] = json!({"position":0.5,"side":"above","offset":0});
    let created = issue141_created("issue141-placed", &placed);
    assert_eq!(graph_rect(graph_child(&created["element"], "-et-e")), [137.0, 192.75, 62.0, 47.25]);
    assert_eq!(created["diagnostics"]["findings"], json!([]));
    let mut over = issue141_gap_graph(40, 8, 496);
    over["edges"][0]["label_placement"] = json!({"position":0.5,"side":"above","offset":0});
    let created = issue141_created("issue141-placed-over", &over);
    assert_eq!(graph_rect(graph_child(&created["element"], "-et-e")), [125.0, 208.75, 62.0, 47.25]);
    assert_eq!(issue141_codes(&created), ["GRAPH_LABEL_OVERLAP"]);
    // Lines that the author broke are not a wrap.
    let mut broken = issue141_gap_graph(40, 8, 496);
    broken["edges"][0]["label"] = json!("使\nう");
    let created = issue141_created("issue141-broken", &broken);
    assert_eq!(measured_lines(&created["element"], "-et-e").0, 2);
    assert_eq!(created["diagnostics"]["findings"], json!([]));
}

#[test]
fn issue141_a_label_that_overlaps_wherever_it_goes_keeps_the_fewest_lines() {
    // A node behind the others covers every position, so the search falls back to the best of the overlapping ones. The one-line frame
    // touches nothing but that node; a narrower frame would not touch less and would break the word.
    let mut spec = issue141_gap_graph(64, 192, 96);
    spec["nodes"].as_array_mut().unwrap().insert(0, json!({"id":"back","label":"背景","x":0,"y":100,"width":600,"height":300}));
    let created = issue141_created("issue141-backed", &spec);
    let label = graph_rect(graph_child(&created["element"], "-et-e"));
    assert_eq!(label[2], 62.0, "{label:?}");
    assert_eq!(measured_lines(&created["element"], "-et-e").0, 1);
    for node in ["-n-a", "-n-b"] { assert!(!rects_overlap(label, graph_rect(graph_child(&created["element"], node))), "{node}: {label:?}"); }
    let findings = created["diagnostics"]["findings"].as_array().unwrap();
    assert_eq!(issue141_codes(&created), ["GRAPH_LABEL_OVERLAP"], "{findings:?}");
    let overlapped: Vec<_> = findings[0]["element_ids"].as_array().unwrap().iter().skip(1).map(|id| id.as_str().unwrap().rsplit('-').next().unwrap()).collect();
    assert_eq!(overlapped, ["back"], "{findings:?}");
}

#[test]
fn issue141_a_label_that_overlaps_wherever_it_goes_keeps_its_size_at_a_position_further_out() {
    // 40px between the nodes do not hold the 62px frame of the 27px label, and a node behind the others covers every position. Above
    // the nodes the one-line frame touches only that node, which no frame can avoid: it is taken there at 27px. The fallback used to
    // rank the usual positions alone, where only a 12px label fits between the nodes without touching them.
    let mut spec = issue141_gap_graph(40, 192, 96);
    spec["nodes"].as_array_mut().unwrap().insert(0, json!({"id":"back","label":"背景","x":0,"y":100,"width":600,"height":300}));
    let created = issue141_created("issue141-backed-narrow", &spec);
    let text = graph_child(&created["element"], "-et-e");
    let label = graph_rect(text);
    assert_eq!(text["font_size"], 27.0, "{text}");
    assert_eq!(label[2], 62.0, "{label:?}");
    assert_eq!(measured_lines(&created["element"], "-et-e").0, 1);
    for node in ["-n-a", "-n-b"] { assert!(!rects_overlap(label, graph_rect(graph_child(&created["element"], node))), "{node}: {label:?}"); }
    let findings = created["diagnostics"]["findings"].as_array().unwrap();
    assert_eq!(issue141_codes(&created), ["GRAPH_LABEL_OVERLAP"], "{findings:?}");
    let overlapped: Vec<_> = findings[0]["element_ids"].as_array().unwrap().iter().skip(1).map(|id| id.as_str().unwrap().rsplit('-').next().unwrap()).collect();
    assert_eq!(overlapped, ["back"], "{findings:?}");
}

// Issue 143: an icon node with a heading and a detail. `changes` replaces fields of the node; a null removes the field.
fn issue143_icon_graph(changes: Value) -> Value {
    let mut node = json!({"id":"idp","label":"サインイン窓口","detail":"ID プロバイダー","presentation":"icon","icon":node_icon("#007a4d"),"x":568,"y":176,"width":240,"height":132,"font_size":27,"detail_font_size":27});
    for (key, value) in changes.as_object().unwrap() {
        if value.is_null() { node.as_object_mut().unwrap().remove(key); } else { node[key] = value.clone(); }
    }
    json!({"version":1,"title":"流れ","show_title":false,"nodes":[node],"edges":[],"groups":[]})
}

#[test]
fn issue143_icon_nodes_reserve_the_measured_height_of_text_that_wraps_by_itself() {
    // A heading and a detail of one line each already had room: that layout does not move.
    let plain = execute_request(json!({"op":"create_graph","id":"issue143-plain","spec":issue143_icon_graph(json!({}))})).unwrap();
    assert_eq!(graph_rect(graph_child(&plain, "-ni-idp")), [647.5, 180.0, 81.0, 40.5]);
    assert_eq!(graph_child(&plain, "-n-idp")["format"]["padding"]["top"], 52.5);
    // The heading wraps into two lines at these widths; at 200px the detail does too. One line was reserved for each, and the icon took the rest.
    for (name, width, height, detail_lines) in [("heading", 240, 170, 1), ("both", 200, 230, 2)] {
        let spec = issue143_icon_graph(json!({"label":"サインイン窓口と利用者の確認","width":width,"height":height}));
        let created = execute_request(json!({"op":"create_graph","id":format!("issue143-{name}"),"spec":spec,"include_diagnostics":true})).unwrap_or_else(|error| panic!("{name}: {error}"));
        let rendered = &created["element"];
        let (shape, picture) = (graph_child(rendered, "-n-idp"), graph_rect(graph_child(rendered, "-ni-idp")));
        let frame = text_frame(shape);
        assert!(picture[3] >= 24.0, "{name}: the icon keeps a visible size: {picture:?}");
        assert!(picture[1] + picture[3] + 8.0 <= frame[1] + 1e-6, "{name}: {picture:?} / {frame:?}");
        assert!(frame[1] + frame[3] <= 176.0 + f64::from(height), "{name}: {frame:?}");
        let (lines, overflow, missing) = measured_lines(rendered, "-n-idp");
        assert_eq!((lines, overflow, missing), (2 + detail_lines, false, 0), "{name}");
        let wrapped: Vec<_> = created["diagnostics"]["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "GRAPH_NODE_LABEL_WRAPPED").map(|finding| finding["lines"].as_u64().unwrap()).collect();
        assert_eq!(wrapped, [2], "{name}: {created}");
    }
}

#[test]
fn issue143_an_icon_label_without_detail_starts_under_the_icon_like_one_with_detail() {
    // The distance from the icon to the frame of the text, which the text is aligned to the top of.
    let gap = |changes: Value| {
        let rendered = execute_request(json!({"op":"create_graph","id":"issue143-gap","spec":issue143_icon_graph(changes)})).unwrap();
        let (shape, picture) = (graph_child(&rendered, "-n-idp"), graph_rect(graph_child(&rendered, "-ni-idp")));
        assert_eq!(shape["format"]["vertical"], "top", "{shape}");
        text_frame(shape)[1] - (picture[1] + picture[3])
    };
    let with_detail = gap(json!({}));
    let without_detail = gap(json!({"detail":null,"detail_font_size":null,"height":124}));
    assert!((with_detail - 8.0).abs() < 1e-6 && (without_detail - 8.0).abs() < 1e-6, "{with_detail} / {without_detail}");
}

fn issue159_graph(node: Value) -> Value {
    let mut first = json!({"id":"a","label":"大きい文字","x":40,"y":40,"width":64,"height":40,"font_size":40});
    for (name, value) in node.as_object().unwrap() { first[name] = value.clone(); }
    json!({"version":1,"title":"構成","show_title":false,"nodes":[first,{"id":"b","label":"B","x":900,"y":40,"width":200,"height":80}],"edges":[]})
}

/// Issue #159: a wrapped label that is still too tall for its node was drawn smaller, down to 12px, and the diagnostics only said that it
/// wraps. A warning now gives the size that was asked for and the size that was drawn, and the height that it names holds the label.
#[test]
fn issue159_a_label_that_is_drawn_smaller_than_its_font_size_is_a_warning() {
    let created = |node: Value| execute_request(json!({"op":"create_graph","id":"sizes","spec":issue159_graph(node),"include_diagnostics":true})).unwrap();
    let codes = |result: &Value| result["diagnostics"]["findings"].as_array().unwrap().iter().map(|finding| (finding["code"].as_str().unwrap().to_owned(), finding["severity"].as_str().unwrap().to_owned())).collect::<Vec<_>>();
    let pair = |code: &str, severity: &str| (code.to_owned(), severity.to_owned());
    let mut nodes = vec![json!({}), json!({"label":"OpenTelemetryCollectorExporter","width":200,"height":80}), json!({"label":"二行に\n分けた見出し","width":160,"height":70}), json!({"label":"二行に\n分けた見出し","width":160,"height":70,"label_fit":"shrink"})];
    for kind in ["rectangle", "ellipse", "diamond", "cylinder", "cloud"] { nodes.push(json!({"kind":kind,"label":"大きい文字の見出し","width":220,"height":90})); }
    for node in nodes {
        let result = created(node.clone());
        let drawn = embedded_label(&result["element"], "-nt-a")["font_size"].as_f64().unwrap();
        assert!((12.0..40.0).contains(&drawn), "{node}: {drawn}");
        let finding = result["diagnostics"]["findings"].as_array().unwrap().iter().find(|finding| finding["code"] == "GRAPH_NODE_LABEL_SHRUNK").unwrap_or_else(|| panic!("{node}: {result}"));
        assert_eq!((&finding["severity"], &finding["entity_id"], finding["font_size"].as_f64()), (&json!("warning"), &json!("a"), Some(drawn)), "{node}");
        let message = finding["message"].as_str().unwrap();
        assert!(message.contains(&format!("drawn at {drawn:.1}px instead of 40.0px")), "{message}");
        // The advice is one that works.
        let height: f64 = message.split("about ").nth(1).unwrap().split("px").next().unwrap().parse().unwrap();
        let mut taller = node.clone();
        taller["height"] = json!(height);
        let result = created(taller);
        assert_eq!(embedded_label(&result["element"], "-nt-a")["font_size"], 40.0, "{node}: {height}");
        assert!(!codes(&result).iter().any(|(code, _)| code == "GRAPH_NODE_LABEL_SHRUNK"), "{node}: {result}");
    }
    // A label that keeps its size is not reported, and one that may shrink is reported as before.
    assert_eq!(codes(&created(json!({"width":300,"height":120}))), []);
    assert_eq!(codes(&created(json!({"label_fit":"shrink"}))), [pair("GRAPH_NODE_LABEL_SHRINK_LIMIT", "warning")]);
    assert_eq!(codes(&created(json!({"label_fit":"shrink","width":200,"height":80}))), [pair("GRAPH_NODE_LABEL_SHRUNK", "info")]);
}

/// Issue #159: the edit of the diagram, the preflight and a reopened presentation say the same. Preflight does not advise a larger font size
/// for a label that already asks for more than the floor.
#[test]
fn issue159_edits_and_preflight_name_the_node_whose_label_is_drawn_smaller() {
    let added = lane_result(issue159_graph(json!({})));
    let finding = added["diagnostics"]["findings"].as_array().unwrap().iter().find(|finding| finding["code"] == "GRAPH_NODE_LABEL_SHRUNK").unwrap_or_else(|| panic!("{added}")).clone();
    assert_eq!((&finding["graph_id"], &finding["slide_id"]), (&json!("lanes"), &json!("slide-1")));
    let saved = execute_request(json!({"op":"export_presentation","document":added["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"issue159","base64":saved["base64"]})).unwrap()["document"].clone();
    for document in [&added["document"], &reopened] {
        let shrunk = preflight_codes(document, "GRAPH_NODE_LABEL_SHRUNK");
        assert_eq!(shrunk.len(), 1, "{shrunk:?}");
        assert_eq!((&shrunk[0]["severity"], &shrunk[0]["part_ids"]), (&json!("warning"), &json!(["lanes"])));
        assert!(shrunk[0]["message"].as_str().unwrap().starts_with("Node 'a' of diagram 'lanes': Node label is drawn at 14.0px instead of 40.0px"), "{}", shrunk[0]);
        let small = preflight_codes(document, "SMALL_TEXT").into_iter().find(|finding| finding["element_ids"][0].as_str().unwrap().ends_with("-n-a")).unwrap();
        assert!(small["message"].as_str().unwrap().contains("the node asks for 40.0px through font_size; its label_fit is wrap"), "{small}");
        let advice = small["suggestions"].to_string();
        assert!(!advice.contains("Raise font_size") && advice.contains("Make node 'a' wider or taller"), "{small}");
    }
    // A label whose own size is below the floor still gets the advice to raise it.
    let low = lane_result(issue159_graph(json!({"font_size":13,"width":300,"height":120})));
    let small = preflight_codes(&low["document"], "SMALL_TEXT").into_iter().find(|finding| finding["element_ids"][0].as_str().unwrap().ends_with("-n-a")).unwrap();
    assert!(small["suggestions"].to_string().contains("Raise font_size on node 'a' to at least 16"), "{small}");
}

/// Issue #159, the same for the text under a heading: a layout that is lower than the diagram leaves a detail less room, and it was drawn
/// smaller although `detail_fit` was not `shrink`.
#[test]
fn issue159_a_layout_that_reduces_a_detail_is_reported() {
    let graph = json!({"version":1,"title":"構成","show_title":false,"nodes":[{"id":"n","label":"見出し","detail":"説明の文が二行に渡る長さになっている場合の例です","font_size":28,"detail_font_size":16,"x":40,"y":40,"width":240,"height":120}],"edges":[]});
    let part = |height: u32| execute_request(json!({"op":"create_presentation","id":"issue159","title":"Layout","setup":{"design_preset":"none"}})).and_then(|document| execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"part",
        "spec":{"version":1,"preset":"diagram/custom","title":"構成","data":{"kind":"diagram","graph":graph},"layout":{"x":64,"y":100,"width":1152,"height":height,"show_title":false}}}))).unwrap();
    let detail = |result: &Value| embedded_label(&result["document"]["deck"]["slides"][0]["elements"][0], "-nd-n")["font_size"].as_f64().unwrap();
    let reported = |result: &Value| result["diagnostics"]["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "GRAPH_NODE_DETAIL_SHRUNK").cloned().collect::<Vec<_>>();
    let full = part(512);
    assert_eq!((detail(&full), reported(&full)), (16.0, Vec::new()));
    let lower = part(320);
    let drawn = detail(&lower);
    assert!((12.0..16.0).contains(&drawn), "{drawn}");
    let found = reported(&lower);
    assert!(found.len() == 1 && found[0]["severity"] == "warning" && found[0]["font_size"] == drawn, "{found:?}");
    assert!(found[0]["message"].as_str().unwrap().contains(&format!("drawn at {drawn:.1}px instead of 16.0px, its detail_font_size")), "{found:?}");
    // The label is reduced as well, and the height that would do for the label alone is no advice for the two.
    let label = lower["diagnostics"]["findings"].as_array().unwrap().iter().find(|finding| finding["code"] == "GRAPH_NODE_LABEL_SHRUNK").unwrap_or_else(|| panic!("{lower}"));
    assert!(label["message"].as_str().unwrap().contains("Make the node taller or wider"), "{label}");
    let saved = execute_request(json!({"op":"export_presentation","document":lower["document"]})).unwrap();
    let reopened = execute_request(json!({"op":"open_presentation","id":"issue159-layout","base64":saved["base64"]})).unwrap()["document"].clone();
    for document in [&lower["document"], &reopened] {
        for code in ["GRAPH_NODE_DETAIL_SHRUNK", "GRAPH_NODE_LABEL_SHRUNK"] { assert_eq!(preflight_codes(document, code).len(), 1, "{code}"); }
    }
}

#[test]
fn a_revision_keeps_the_diagnostics_of_the_diagram_that_it_leaves() {
    let mut spec = boundary_feedback_graph();
    let document = execute_request(json!({"op":"create_presentation","id":"revised-graph","title":"Diagnostics","setup":{"design_preset":"none"}})).unwrap();
    let document = execute_request(json!({"op":"insert_graph","document":document,"expected_revision":0,"slide_id":"slide-1","id":"flow","spec":spec})).unwrap()["document"].clone();
    spec["nodes"][0]["label"] = json!("Origin");
    let mut request = json!({"op":"preview_slide_revision","document":document,"expected_revision":1,"expected_hash":document["hash"],"slide_id":"slide-1","edits":[{"op":"update_graph","id":"flow","spec":spec}]});
    let preview = execute_request(request.clone()).unwrap();
    request["op"] = json!("apply_slide_revision"); request["candidate_hash"] = preview["candidate_hash"].clone();
    let applied = execute_request(request).unwrap();
    assert!(applied["diagnostics"]["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "GRAPH_LABEL_BORDER_OVERLAP" && finding["graph_id"] == "flow"), "{}", applied["diagnostics"]);
    assert_eq!(preview["diagnostics"], applied["diagnostics"]);
}
