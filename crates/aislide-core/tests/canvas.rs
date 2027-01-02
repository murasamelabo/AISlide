use aislide_core::{model::{Deck, Slide, validate_deck}, package::Package, pptx};

fn blank(width: u32, height: u32) -> Deck {
    Deck { version: 1, title: "Canvas".into(), width, height, design: None, embedded_fonts: Vec::new(), auxiliary_design: None, slides: vec![Slide {
        id: "page".into(), title: "Page".into(), background: "FFFFFF".into(), elements: vec![], notes: String::new(), notes_paragraphs: Vec::new(),
        layout_id: None, inherit_background: false, hide_master_graphics: false, native_source_id: None, review: None,
    }] }
}

#[test]
fn variable_page_sizes_validate_and_export_actual_dimensions() {
    for (width, height) in [(1280, 720), (960, 720), (720, 1280), (320, 320), (4096, 4096)] {
        let deck = blank(width, height);
        validate_deck(&deck).unwrap();
        let package = Package::open(pptx::export_pptx(&deck).unwrap()).unwrap();
        let xml = roxmltree::Document::parse(package.text("ppt/presentation.xml").unwrap()).unwrap();
        let size = xml.descendants().find(|node| node.tag_name().name() == "sldSz").unwrap();
        assert_eq!(size.attribute("cx").unwrap().parse::<u64>().unwrap(), u64::from(width) * 9525);
        assert_eq!(size.attribute("cy").unwrap().parse::<u64>().unwrap(), u64::from(height) * 9525);
    }
}

#[test]
fn invalid_canvas_dimensions_remain_rejected() {
    for (width, height) in [(0, 720), (1280, 0), (319, 720), (4097, 720), (720, u32::MAX)] {
        assert!(validate_deck(&blank(width, height)).is_err());
    }
}

fn opened(bytes: Vec<u8>) -> aislide_core::document::Document {
    serde_json::from_value(aislide_core::document::open_presentation("canvas-test".into(), bytes).unwrap()["document"].clone()).unwrap()
}

fn saved(document: &aislide_core::document::Document) -> Vec<u8> {
    use base64::Engine;
    let result = aislide_core::document::export_presentation(document).unwrap();
    base64::engine::general_purpose::STANDARD.decode(result["base64"].as_str().unwrap()).unwrap()
}

#[test]
fn native_page_aspects_and_large_physical_original_are_preserved() {
    for (width, height) in [(960, 720), (720, 1280), (1600, 1000), (4096, 4096)] {
        let bytes = pptx::export_pptx(&blank(width, height)).unwrap();
        let document = opened(bytes.clone());
        assert_eq!((document.deck.width, document.deck.height), (width, height));
        assert_eq!(saved(&document), bytes);
    }
    // A page of up to 4096 pixels has its own size, and a larger one the width of the standard page.
    for (page, size) in [("cx=\"24384000\" cy=\"13716000\"", (2560, 1440)), ("cx=\"51206400\" cy=\"28803600\"", (1280, 720))] {
        let mut package = Package::open(pptx::export_pptx(&blank(1280, 720)).unwrap()).unwrap();
        let xml = package.text("ppt/presentation.xml").unwrap().replace("cx=\"12192000\" cy=\"6858000\"", page);
        package.replace_part("ppt/presentation.xml", xml.into_bytes()).unwrap();
        let bytes = package.save().unwrap();
        let document = opened(bytes.clone());
        assert_eq!((document.deck.width, document.deck.height), size);
        assert_eq!(saved(&document), bytes);
    }
}

#[test]
fn resize_roundtrip_new_positions_and_undo() {
    use aislide_core::{canvas::{resize, ResizeMode}, document::{transact, Transaction}, model::Element};
    let mut deck = blank(1280, 720);
    deck.slides[0].elements.push(Element::Rect { visual: None, id: "box".into(), x: 640.0, y: 360.0, width: 100.0, height: 50.0, fill: "AABBCC".into() });
    assert!(resize(deck.clone(), 320, 320, ResizeMode::Keep).is_err());
    assert!(resize(deck.clone(), 0, 320, ResizeMode::Scale).is_err());
    let document = opened(pptx::export_pptx(&deck).unwrap());
    let original = saved(&document);
    let mut candidate = resize(document.deck.clone(), 720, 1280, ResizeMode::Scale).unwrap();
    assert_eq!(candidate.slides[0].elements[0].bounds().1, 360.0);
    assert_eq!(candidate.slides[0].elements[0].bounds().2, 640.0);
    candidate.slides[0].elements.push(Element::Rect { visual: None, id: "bottom".into(), x: 500.0, y: 1100.0, width: 100.0, height: 100.0, fill: "ABCDEF".into() });
    let result = transact(&document, Transaction { expected_revision: document.revision, expected_hash: document.hash.clone(), operations: serde_json::from_value(serde_json::json!([{"op":"replace","path":"/deck","value":candidate}])).unwrap() }).unwrap();
    let reopened = opened(saved(&result.document));
    assert_eq!((reopened.deck.width, reopened.deck.height), (720, 1280));
    assert_eq!(reopened.deck.slides[0].elements[1].bounds().2, 1100.0);
    let restored = aislide_core::document::undo(&result.document, result.document.revision, result.receipt.unwrap()).unwrap();
    assert_eq!(saved(&restored.document), original);
}

#[test]
fn portrait_clipboard_and_native_id_bounds_use_the_actual_canvas() {
    use aislide_core::{model::Element, selection::{self, ClipboardFormat, SelectionOperation}};
    let mut deck = blank(720, 1280);
    deck.slides[0].elements.push(Element::Rect { visual: None, id: "bottom".into(), x: 400.0, y: 1000.0, width: 100.0, height: 80.0, fill: "123456".into() });
    let copied = selection::apply(&deck, "page", &SelectionOperation::Copy { ids: vec!["bottom".into()], format: ClipboardFormat::KeepSourceFormatting }, None).unwrap();
    let pasted = selection::apply(&deck, "page", &SelectionOperation::Paste { id_prefix: "copy".into(), dx: 100.0, dy: 100.0 }, copied.clipboard.as_ref()).unwrap();
    assert_eq!(pasted.deck.slides[0].elements[1].bounds().2, 1100.0);
    let allocation = std::collections::BTreeMap::from([("bottom".into(), 2)]);
    selection::validate_native_ids_on_canvas(&deck.slides[0].elements, &allocation, 720, 1280).unwrap();
    assert!(selection::validate_native_ids_on_canvas(&deck.slides[0].elements, &allocation, 1280, 720).is_err());
}

#[test]
fn resizing_a_large_physical_native_page_keeps_its_units_and_marker() {
    use aislide_core::{canvas::{resize, ResizeMode}, document::{transact, Transaction}, model::Element};
    // The first page has its own size, with the units of every page of AISlide. The second one is too large for that and has units of its own.
    for (page, turned) in [("cx=\"24384000\" cy=\"13716000\"", "cx=\"6858000\" cy=\"12192000\""), ("cx=\"51206400\" cy=\"28803600\"", "cx=\"28803600\" cy=\"51206400\"")] {
        let mut package = Package::open(pptx::export_pptx(&blank(1280, 720)).unwrap()).unwrap();
        let xml = package.text("ppt/presentation.xml").unwrap().replace("cx=\"12192000\" cy=\"6858000\"", page);
        package.replace_part("ppt/presentation.xml", xml.into_bytes()).unwrap();
        let document = opened(package.save().unwrap());
        let mut candidate = resize(document.deck.clone(), 720, 1280, ResizeMode::Keep).unwrap();
        candidate.slides[0].elements.push(Element::Rect { visual: None, id: "new-bottom".into(), x: 500.0, y: 1100.0, width: 100.0, height: 100.0, fill: "ABCDEF".into() });
        let result = transact(&document, Transaction { expected_revision: 0, expected_hash: document.hash.clone(), operations: serde_json::from_value(serde_json::json!([{"op":"replace","path":"/deck","value":candidate}])).unwrap() }).unwrap();
        let bytes = saved(&result.document);
        let package = Package::open(bytes.clone()).unwrap();
        assert!(package.text("ppt/presentation.xml").unwrap().contains(turned), "{page}");
        let reopened = opened(bytes);
        assert_eq!((reopened.deck.width, reopened.deck.height), (720, 1280));
        assert_eq!(reopened.deck.slides[0].elements[0].bounds().2, 1100.0);
    }
}

#[test]
fn resize_scales_master_placeholders_and_group_child_canvas() {
    use aislide_core::{canvas::{resize, ResizeMode}, design::{self, Design}, document::{transact, Transaction}, model::Element};
    let mut deck = blank(1280, 720); deck.design = Some(Design::default());
    deck = design::assign_layout(deck, "page", "title-content").unwrap();
    deck.slides[0].elements.push(Element::Group { visual: None, id: "group".into(), x: 500.0, y: 400.0, width: 200.0, height: 200.0, view_width: 200.0, view_height: 200.0, children: vec![Element::Rect { visual: None, id: "child".into(), x: 20.0, y: 20.0, width: 100.0, height: 100.0, fill: "ABCDEF".into() }] });
    let authored = aislide_core::document::create("canvas-test".into(), deck, vec![], vec![], None).unwrap();
    let document = opened(saved(&authored));
    let candidate = resize(document.deck.clone(), 960, 720, ResizeMode::Scale).unwrap();
    let result = transact(&document, Transaction { expected_revision: 0, expected_hash: document.hash.clone(), operations: serde_json::from_value(serde_json::json!([{"op":"replace","path":"/deck","value":candidate}])).unwrap() }).unwrap();
    let reopened = opened(saved(&result.document));
    assert_eq!((reopened.deck.width, reopened.deck.height), (960, 720));
    assert_eq!(reopened.deck.slides[0].elements[0].bounds().1, 48.0);
    let group = reopened.deck.slides[0].elements.iter().find(|element| element.bounds().0 == "group").unwrap();
    if let Element::Group { width, view_width, children, .. } = group {
        assert_eq!(*width, 150.0); assert_eq!(*view_width, 150.0); assert_eq!(children[0].bounds().1, 15.0);
    } else { panic!("group not preserved"); }
}

fn resized(document: &aislide_core::document::Document, width: u32, height: u32) -> aislide_core::document::TransactionResult {
    aislide_core::authoring_ops::resize_canvas(document, document.revision, width, height, aislide_core::canvas::ResizeMode::Scale).unwrap()
}

/// The XML of the first slide of a deck with these elements, and the deck with the changed XML opened from its file.
fn opened_with(elements: serde_json::Value, edit: impl FnOnce(String) -> String) -> aislide_core::document::Document {
    let mut deck = blank(1280, 720);
    deck.slides[0].elements = serde_json::from_value(elements).unwrap();
    let mut package = Package::open(pptx::export_pptx(&deck).unwrap()).unwrap();
    let xml = edit(package.text("ppt/slides/slide1.xml").unwrap().to_owned());
    package.replace_part("ppt/slides/slide1.xml", xml.into_bytes()).unwrap();
    opened(package.save().unwrap())
}

fn slide_xml(document: &aislide_core::document::Document) -> String { Package::open(saved(document)).unwrap().text("ppt/slides/slide1.xml").unwrap().to_owned() }

/// PowerPoint takes the text of a group as large as it says, whatever the size of the group. Its previews here scale it with the group, so the
/// two only agree while the group is as large as it is within itself.
#[test]
fn a_group_and_everything_in_it_take_another_page_size_once() {
    let words = serde_json::json!({"type":"text","id":"words","x":20,"y":10,"width":160,"height":60,"text":"Grouped","font_size":24,"bold":false,"color":"@dk1","format":{"padding":{"left":8,"right":8,"top":4,"bottom":4}}});
    let inner = serde_json::json!({"type":"group","id":"inner","x":100,"y":100,"width":200,"height":80,"view_width":200,"view_height":80,"children":[words]});
    let group = serde_json::json!([{"type":"group","id":"outer","x":400,"y":200,"width":400,"height":200,"view_width":400,"view_height":200,"children":[inner]}]);
    let document = opened_with(group.clone(), |xml| xml);
    let result = resized(&document, 960, 540);
    let find = |document: &aislide_core::document::Document| {
        let deck = serde_json::to_value(&document.deck).unwrap();
        let outer = deck["slides"][0]["elements"][0].clone();
        let inner = outer["children"][0].clone();
        let text = inner["children"][0].clone();
        [outer, inner, text]
    };
    for document in [&result.document, &opened(saved(&result.document))] {
        let [outer, inner, text] = find(document);
        assert_eq!([&outer["width"], &outer["view_width"], &outer["height"], &outer["view_height"]], [300.0, 300.0, 150.0, 150.0]);
        assert_eq!([&inner["x"], &inner["width"], &inner["view_width"], &inner["view_height"]], [75.0, 150.0, 150.0, 60.0]);
        assert_eq!([&text["x"], &text["width"], &text["height"], &text["font_size"]], [15.0, 120.0, 45.0, 18.0]);
        assert_eq!([&text["format"]["padding"]["left"], &text["format"]["padding"]["top"]], [6.0, 3.0]);
    }
    let restored = aislide_core::document::undo(&result.document, result.document.revision, result.receipt.unwrap()).unwrap();
    assert_eq!(saved(&restored.document), saved(&document));

    // Something that the model does not know keeps its place and its measure in the group, and so does the group.
    let unknown = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="p14" xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main"/></mc:AlternateContent>"#;
    let document = opened_with(serde_json::json!([group[0]["children"][0]]), |xml| { let end = xml.rfind("</p:grpSp>").unwrap(); format!("{}{unknown}{}", &xml[..end], &xml[end..]) });
    let xml = slide_xml(&resized(&document, 960, 540).document);
    assert!(xml.contains(unknown));
    let tree = roxmltree::Document::parse(&xml).unwrap();
    let measure = |name: &str| tree.descendants().filter(|node| node.tag_name().name() == name).map(|node| node.attribute("cx").unwrap().parse::<i64>().unwrap() / 9525).collect::<Vec<_>>();
    assert_eq!(measure("chExt"), [0, 200]);
    assert_eq!(measure("ext").into_iter().filter(|width| *width > 0).collect::<Vec<_>>(), [150, 160], "the group is smaller, its text stands in it as before");
    assert!(xml.contains("sz=\"1350\""), "{xml}");
}

#[test]
fn a_table_and_its_cells_take_another_page_size() {
    let cell = serde_json::json!({"fill":"@lt2","outline":{"color":"@dk1","width":2},"padding":{"left":12,"right":12,"top":4,"bottom":4},"text_style":{"font_size":16,"bold":true}});
    let table = serde_json::json!([{"type":"table","id":"table","x":80,"y":120,"width":800,"height":120,"font_size":20,"rows":[["Channel","Requests"],["Mail","340"]],
        "format":{"column_widths":{"unit":"absolute","values":[500,300]},"row_heights":{"unit":"absolute","values":[70,50]},"cells":[{"row":1,"column":0,"style":cell}]}}]);
    // The dash of a cell border is not in the model.
    let document = opened_with(table, |xml| xml.replace("</a:solidFill></a:lnL>", "</a:solidFill><a:prstDash val=\"dash\"/></a:lnL>"));
    let result = resized(&document, 960, 720);
    for document in [&result.document, &opened(saved(&result.document))] {
        let table = serde_json::to_value(&document.deck.slides[0].elements[0]).unwrap();
        assert_eq!([&table["width"], &table["height"], &table["font_size"]], [600.0, 120.0, 15.0]);
        assert_eq!([&table["format"]["column_widths"]["values"], &table["format"]["row_heights"]["values"]], [&serde_json::json!([375.0, 225.0]), &serde_json::json!([70.0, 50.0])]);
        let style = &table["format"]["cells"].as_array().unwrap().iter().find(|cell| cell["row"] == 1 && cell["column"] == 0).unwrap()["style"];
        assert_eq!(style["padding"], serde_json::json!({"left":9.0,"right":9.0,"top":4.0,"bottom":4.0}));
        // The file counts in whole EMU.
        assert!((style["outline"]["width"].as_f64().unwrap() - 1.5).abs() < 1e-3 && style["text_style"]["font_size"] == 12.0, "{style}");
    }
    let xml = slide_xml(&result.document);
    assert!(xml.contains("<a:lnL w=\"14288\">") && xml.contains("<a:prstDash val=\"dash\"/>"), "{xml}");
    let restored = aislide_core::document::undo(&result.document, result.document.revision, result.receipt.unwrap()).unwrap();
    assert_eq!(saved(&restored.document), saved(&document));
}

/// Issue #158: `resize_canvas` with `keep` refused every smaller canvas on a new presentation, because the placeholders of its layouts did
/// not fit, and named "title", which is on no slide. The layouts follow the canvas now; an element of a slide that does not fit is named.
#[test]
fn issue158_keep_takes_a_smaller_canvas_and_names_the_slide_element_that_does_not_fit() {
    use aislide_core::execute_request;
    use serde_json::{json, Value};
    let resize = |document: &Value, width: u32, height: u32, mode: &str| execute_request(json!({"op":"resize_canvas","document":document,"expected_revision":document["revision"],"width":width,"height":height,"mode":mode}));
    let add = |document: &Value, elements: Value| execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"add_elements","slide_id":"slide-1","elements":elements}]})).unwrap()["document"].clone();
    let text = |id: &str, x: f64, y: f64, size: f64| json!({"type":"text","id":id,"x":x,"y":y,"width":300,"height":60,"text":"Kept","font_size":size,"color":"000000","bold":false});
    let frame = |element: &Value| ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap());
    let size = |document: &Value| (document["deck"]["width"].as_u64().unwrap(), document["deck"]["height"].as_u64().unwrap());
    let new = execute_request(json!({"op":"create_presentation","id":"issue158","title":"Resize","setup":{"design_preset":"none"}})).unwrap();
    for (width, height) in [(1200, 700), (640, 360), (320, 320), (720, 1280)] {
        let resized = resize(&new, width, height, "keep").unwrap_or_else(|error| panic!("{width}x{height}: {error}"))["document"].clone();
        assert_eq!(size(&resized), (width.into(), height.into()));
        for element in resized["deck"]["design"]["layouts"].as_array().unwrap().iter().flat_map(|layout| layout["elements"].as_array().unwrap()) {
            let [x, y, element_width, element_height] = frame(element);
            assert!(x + element_width <= f64::from(width) && y + element_height <= f64::from(height) && element["font_size"].as_f64().unwrap() >= 8.0, "{width}x{height}: {element}");
        }
        // The file is a presentation of that size.
        let exported = execute_request(json!({"op":"export_presentation","document":resized})).unwrap();
        assert_eq!(size(&execute_request(json!({"op":"open_presentation","id":"opened","base64":exported["base64"]})).unwrap()["document"]), (width.into(), height.into()));
    }

    // What is on the slides stays where it is; a placeholder that takes its place from the layout goes with the layout.
    let mut deck: Deck = serde_json::from_value(new["deck"].clone()).unwrap();
    deck.slides[0].elements = vec![serde_json::from_value(text("near", 64.0, 100.0, 20.0)).unwrap()];
    let deck = aislide_core::design::assign_layout(deck, "slide-1", "title-content").unwrap();
    let document = execute_request(json!({"op":"new_document","id":"issue158-content","deck":deck})).unwrap();
    let element = |document: &Value, id: &str| document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == id).unwrap().clone();
    for (name, document) in [("authored", document.clone()), ("opened", serde_json::to_value(opened(saved(&serde_json::from_value(document.clone()).unwrap()))).unwrap())] {
        let resized = resize(&document, 640, 360, "keep").unwrap_or_else(|error| panic!("{name}: {error}"))["document"].clone();
        assert_eq!(element(&resized, "near"), element(&document, "near"), "{name}");
        assert_eq!(frame(&element(&resized, "title")), [32.0, 40.0, 576.0, 60.0], "{name}");
        assert_eq!(element(&resized, "title")["format"]["inherit_layout"], true, "{name}");
        let again = serde_json::to_value(opened(saved(&serde_json::from_value(resized).unwrap()))).unwrap();
        assert_eq!((size(&again), frame(&element(&again, "title"))), ((640, 360), [32.0, 40.0, 576.0, 60.0]), "{name}");
        // On a canvas that the layouts fit, they stay as they are.
        let larger = resize(&document, 1400, 800, "keep").unwrap()["document"].clone();
        assert_eq!((&larger["deck"]["design"], &larger["deck"]["slides"]), (&document["deck"]["design"], &document["deck"]["slides"]), "{name}");
    }

    let crowded = add(&new, json!([text("inside", 20.0, 20.0, 20.0), text("outside", 900.0, 600.5, 20.0), text("below", 20.0, 640.0, 20.0)]));
    let error = resize(&crowded, 1000, 620, "keep").unwrap_err().to_string();
    for part in ["slide slide-1", "element outside", "x 900, y 600.5, 300x60", "1000x620", "1 more", "mode scale"] { assert!(error.contains(part), "{part}: {error}"); }
    assert!(resize(&crowded, 1000, 620, "scale").is_ok());

    // Scaling a text out of the range of sizes says which text, what size it would have and that the resize is the cause.
    let sized = add(&new, json!([text("headline", 20.0, 20.0, 24.0)]));
    let error = resize(&sized, 320, 4096, "scale").unwrap_err().to_string();
    for part in ["resize_canvas scale to 320x4096", "slide slide-1", "element headline", "6px", "8-120px", "mode keep"] { assert!(error.contains(part), "{part}: {error}"); }
    assert!(resize(&new, 320, 4096, "scale").is_ok(), "the text of a layout is a pattern and stays at a size that a deck can have");
}

/// A shape of another program may have no text body, as one in the master of the Ion theme has none. The size that its text gets with the page has to
/// stand somewhere, so the shape gets a body.
#[test]
fn a_shape_without_a_text_body_follows_the_page() {
    let document = opened_with(serde_json::json!([{"type":"shape","id":"bare","preset":"ellipse","x":100,"y":100,"width":200,"height":100,"fill":"AABBCC","stroke":"000000","stroke_width":2,"rotation":0,"text":"","font_size":32,"color":"000000","bold":false}]), |xml| {
        let (start, end) = (xml.find("<p:txBody>").unwrap(), xml.find("</p:txBody>").unwrap() + "</p:txBody>".len());
        format!("{}{}", &xml[..start], &xml[end..])
    });
    let size = |document: &aislide_core::document::Document| match &document.deck.slides[0].elements[0] { aislide_core::model::Element::Shape { font_size, .. } => *font_size, other => panic!("{other:?}") };
    assert!(!slide_xml(&document).contains("<p:txBody"));
    let smaller = resized(&document, 960, 540).document;
    assert_eq!(size(&smaller), size(&document) * 0.75);
    let xml = slide_xml(&smaller);
    assert!(xml.find("</p:spPr>").unwrap() < xml.find("<p:txBody").unwrap(), "{xml}");
    assert_eq!(size(&opened(saved(&smaller))), size(&smaller));
}

/// A bar that stands on its side keeps its place among the others on a page of other proportions, on the page itself and in a group: its width lies
/// along the height of the page. One at the edge would be refused if it were measured the other way.
#[test]
fn an_object_on_its_side_follows_the_page() {
    use aislide_core::canvas::{resize, ResizeMode};
    // Turned by 90 degrees, 200 x 40 px at -80, 180 cover 0 to 40 and 100 to 300 px. The box beside it has the same height.
    // Nearly on its side it covers a little more, and lies on the page with its frame as before.
    for turned in [90.0, 84.0] {
        let bar = |id: &str, turn: f64| serde_json::json!({"type":"shape","id":id,"preset":"rect","x":-80,"y":180,"width":200,"height":40,"fill":"AABBCC","stroke":"000000","stroke_width":1,"rotation":turn,"text":"Side","font_size":20,"color":"000000","bold":false,"format":{"padding":{"left":8,"right":4,"top":2,"bottom":6}}});
        let beside = |id: &str| serde_json::json!({"type":"rect","id":id,"x":60,"y":100,"width":300,"height":200,"fill":"AABBCC"});
        let group = serde_json::json!({"type":"group","id":"group","x":600,"y":100,"width":400,"height":300,"view_width":400,"view_height":300,"children":[bar("inner",turned + 180.0),beside("inner-box")]});
        let mut deck = blank(1280, 720);
        deck.slides[0].elements = serde_json::from_value(serde_json::json!([bar("bar", turned), beside("box"), group])).unwrap();
        let place = |element: &aislide_core::model::Element| { let (_, x, y, width, height) = element.bounds(); [x, y, width, height].map(|value| (value * 100.0).round() / 100.0) };
        for (width, height) in [(1920, 1080), (960, 720), (720, 1280), (2000, 500)] {
            let (across, down) = (f64::from(width) / 1280.0, f64::from(height) / 720.0);
            let resized = resize(deck.clone(), width, height, ResizeMode::Scale).unwrap_or_else(|error| panic!("{width} x {height}: {error}"));
            validate_deck(&resized).unwrap();
            let [bar, beside, aislide_core::model::Element::Group { view_width, view_height, children, .. }] = resized.slides[0].elements.as_slice() else { panic!("three elements") };
            let rounded = |value: f64| (value * 100.0).round() / 100.0;
            for (bar, beside) in [(bar, beside), (&children[0], &children[1])] {
                let ([x, y, long, wide], [_, top, _, tall]) = (place(bar), place(beside));
                assert_eq!([long, wide], [200.0 * down, 40.0 * across].map(rounded), "{width} x {height}");
                assert!((y + wide / 2.0 - long / 2.0 - top).abs() < 0.02 && (long - tall).abs() < 0.02 && (x + long / 2.0 - wide / 2.0).abs() < 0.02, "{width} x {height}: {x} {y} {long} {wide}");
            }
            assert_eq!([*view_width, *view_height].map(rounded), [400.0 * across, 300.0 * down].map(rounded));
            let aislide_core::model::Element::Shape { format, .. } = bar else { panic!("a shape") };
            let padding = serde_json::to_value(&format.padding).unwrap();
            assert_eq!((rounded(padding["left"].as_f64().unwrap()), rounded(padding["top"].as_f64().unwrap())), (rounded(8.0 * down), rounded(2.0 * across)));
            // The file has it in the same place.
            let document = opened(pptx::export_pptx(&resized).unwrap());
            assert_eq!(place(&document.deck.slides[0].elements[0]).map(|value| (value * 10.0).round()), place(bar).map(|value| (value * 10.0).round()));
        }
        // It fits a larger page as it is, and keeps its place there.
        for (width, height) in [(1920, 1080), (1280, 640)] {
            let kept = resize(deck.clone(), width, height, ResizeMode::Keep).unwrap();
            assert_eq!(place(&kept.slides[0].elements[0]), [-80.0, 180.0, 200.0, 40.0]);
        }
        assert!(resize(deck, 1280, 320, ResizeMode::Keep).is_err());
    }
}
