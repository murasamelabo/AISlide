use aislide_core::{design_tokens, editing::create_with_setup, execute_request, model::{Deck, Element}, setup::Setup};
use serde_json::json;

const PRESETS: [&str; 7] = ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"];

fn preset_deck(preset: &str) -> Deck {
    create_with_setup("tokens".into(), "Synthetic tokens".into(), &Setup { design_preset: Some(preset.into()), ..Default::default() }).unwrap().deck
}

fn inside(frame: aislide_core::layout_patterns::Frame, width: f64, height: f64) -> bool {
    frame.x >= 0.0 && frame.y >= 0.0 && frame.width > 0.0 && frame.height > 0.0 && frame.x + frame.width <= width && frame.y + frame.height <= height
}

#[test]
fn every_preset_resolves_its_own_frames_spacing_and_type_scale() {
    let catalog = execute_request(json!({"op":"design_presets"})).unwrap();
    for preset in PRESETS {
        let tokens = design_tokens::resolve(&preset_deck(preset)).unwrap();
        let rules = &catalog.as_array().unwrap().iter().find(|entry| entry["id"] == preset).unwrap()["rules"];
        assert_eq!(tokens.source, format!("preset:{preset}"));
        assert_eq!(tokens.margin, rules["margin"].as_f64().unwrap(), "{preset} margin");
        assert_eq!(tokens.type_scale.title, rules["heading_size"].as_f64().unwrap(), "{preset} heading");
        assert_eq!(tokens.type_scale.body, rules["body_size"].as_f64().unwrap(), "{preset} body");
        assert_eq!(tokens.layout_id.as_deref(), Some("preset-title-only"));
        assert_eq!(tokens.template_version, Some(2));
        assert!(tokens.master_graphics);
        let frames = tokens.frames;
        for frame in [frames.title, frames.body, frames.footer, frames.full_page] { assert!(inside(frame, 1280.0, 720.0), "{preset} frame {frame:?}"); }
        assert_eq!(frames.body.x, tokens.margin);
        assert_eq!(frames.body.y, rules["regions"][0]["y"].as_f64().unwrap(), "{preset} body top follows the preset regions");
        assert!(frames.title.y + frames.title.height <= frames.body.y, "{preset} title above body");
        assert!(frames.body.y + frames.body.height <= frames.footer.y, "{preset} footer below body");
        let scale = tokens.type_scale;
        assert!(scale.display > scale.title && scale.metric > scale.title && scale.title > scale.statement && scale.statement > scale.body && scale.body >= scale.caption && scale.caption >= scale.minimum, "{preset} scale {scale:?}");
        assert_eq!(scale.minimum, 16.0);
        assert_eq!(scale.line_spacing, 95.833);
        let gaps = tokens.gaps;
        assert!(gaps.tight <= gaps.peer && gaps.peer <= gaps.contrast && gaps.support <= gaps.contrast, "{preset} gaps {gaps:?}");
        for gap in [gaps.tight, gaps.peer, gaps.support, gaps.contrast] { assert_eq!(gap % 8.0, 0.0, "{preset} gaps stay on the 8px grid"); }
        let scripts = &tokens.scripts;
        assert_eq!((scripts.latin.language, scripts.east_asian.language), ("en-US", "ja-JP"));
        assert!(scripts.latin.title_line > scripts.east_asian.title_line, "{preset} Latin titles fit more characters per line");
        assert_eq!(scripts.latin.title_lines, scripts.east_asian.title_lines);
        assert!(scripts.east_asian.title_lines >= 1);
    }
    let dynamic = design_tokens::resolve(&preset_deck("dynamic")).unwrap();
    assert_eq!(dynamic.scripts.east_asian.title_lines, 1, "60px headings leave one title line");
    let minimal = design_tokens::resolve(&preset_deck("minimal")).unwrap();
    let pop = design_tokens::resolve(&preset_deck("pop")).unwrap();
    assert!(minimal.gaps.contrast > pop.gaps.contrast, "spacious presets separate regions further");
    // What a card is differs from design to design, and none of them has a line along one edge.
    for (surface, designs) in [("tint", vec![("public", 10.0), ("pop", 24.0), ("trust", 6.0)]), ("outline", vec![("stylish", 2.0)]), ("open", vec![("minimal", 0.0), ("luxury", 0.0)]), ("header", vec![("dynamic", 0.0)])] {
        for (preset, radius) in designs {
            let card = serde_json::to_value(design_tokens::resolve(&preset_deck(preset)).unwrap().card).unwrap();
            assert_eq!((card["surface"].as_str(), card["radius"].as_f64()), (Some(surface), Some(radius)), "{preset}");
            assert_eq!(card["fill"], if matches!(surface, "tint" | "header") { "@lt2" } else { "@lt1" }, "{preset}: words stand on this");
            assert!(card.get("rule").is_none(), "{preset}");
        }
    }
}

#[test]
fn other_designs_use_neutral_defaults_and_an_edited_preset_stays_one_while_its_layouts_have_room() {
    let plain = aislide_core::editing::create_plain("plain".into(), "Synthetic".into()).unwrap().deck;
    let tokens = design_tokens::resolve(&plain).unwrap();
    assert_eq!((tokens.source.as_str(), tokens.template_version), ("default", None));
    assert_eq!(tokens.layout_id.as_deref(), Some("blank"));
    assert!(!tokens.master_graphics);
    assert_eq!([tokens.frames.body.x, tokens.frames.body.y, tokens.frames.body.width, tokens.frames.body.height], [48.0, 120.0, 1184.0, 540.0], "matches the layout-pattern default body");
    assert_eq!(tokens.type_scale.body, 20.0);
    let mut edited = preset_deck("trust");
    let design = edited.design.as_mut().unwrap();
    let master = design.masters.iter_mut().find(|master| master.id == "preset-master").unwrap();
    master.background = "@lt2".into();
    let title = |deck: &mut Deck, at: f64, wide: f64| {
        let layout = deck.design.as_mut().unwrap().layouts.iter_mut().find(|layout| layout.id == "preset-title-only").unwrap();
        for element in layout.elements.iter_mut().filter(|element| element.bounds().0 == "title") { if let Element::Text { x, width, .. } = element { (*x, *width) = (at, wide); } }
    };
    title(&mut edited, 88.0, 1000.0);
    let kept = design_tokens::resolve(&edited).unwrap();
    assert_eq!((kept.source.as_str(), kept.layout_id.as_deref(), kept.master_graphics), ("preset:trust", Some("preset-title-only"), true));
    assert_eq!((kept.frames.title.x, kept.frames.title.width), (88.0, 1000.0), "the title stands where the layout has it now");
    title(&mut edited, 88.0, 100.0);
    let neutral = design_tokens::resolve(&edited).unwrap();
    assert_eq!(neutral.source, "default", "a layout without room for a title is no longer that of the preset");
    let card = |tokens: &design_tokens::DesignTokens| { let card = serde_json::to_value(&tokens.card).unwrap(); (card["surface"].clone(), card["radius"].as_f64()) };
    assert_eq!((card(&neutral), card(&tokens)), (("tint".into(), Some(6.0)), ("tint".into(), Some(10.0))), "but new cards still look like those on its slides");
    let mut open = preset_deck("minimal");
    open.design.as_mut().unwrap().masters.iter_mut().find(|master| master.id == "preset-master").unwrap().background = "@lt2".into();
    title(&mut open, 88.0, 100.0);
    assert_eq!(card(&design_tokens::resolve(&open).unwrap()), ("open".into(), Some(0.0)));
    // A file keeps what tells this.
    let document = execute_request(json!({"op":"new_document","id":"edited","deck":open})).unwrap();
    let saved = execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"opened","base64":saved["base64"]})).unwrap();
    let read = execute_request(json!({"op":"design_tokens","deck":opened["document"]["deck"]})).unwrap();
    assert_eq!((&read["source"], &read["card"]["surface"]), (&json!("default"), &json!("open")));
    let mut wide = plain.clone();
    wide.width = 1920; wide.height = 1080;
    let scaled = design_tokens::resolve(&wide).unwrap();
    assert_eq!(scaled.type_scale.body, 30.0, "default sizes scale with the canvas height");
    assert!(inside(scaled.frames.body, 1920.0, 1080.0));
}

#[test]
fn design_tokens_operation_reports_json_tokens() {
    let deck = preset_deck("luxury");
    let tokens = execute_request(json!({"op":"design_tokens","deck":deck})).unwrap();
    assert_eq!(tokens["version"], 1);
    assert_eq!(tokens["source"], "preset:luxury");
    assert_eq!(tokens["frames"]["body"]["x"], 104.0);
    assert_eq!(tokens["colors"]["accent"], "@accent1");
    assert_eq!(tokens["scripts"]["east_asian"]["language"], "ja-JP");
    assert!(execute_request(json!({"op":"design_tokens","deck":{"version":1}})).is_err());
}
