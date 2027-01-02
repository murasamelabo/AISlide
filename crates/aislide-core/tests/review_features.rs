use aislide_core::{comments::{self, Comment}, document::{self, Document, Transaction}, fields, model::Deck, package::Package, pptx, review};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;

fn deck() -> Deck {
    serde_json::from_value(json!({"version":1,"title":"Synthetic review test","width":1280,"height":720,"slides":[{"id":"slide-1","title":"Synthetic","background":"FFFFFF","notes":"Private synthetic notes","elements":[
        {"type":"text","id":"title","x":40,"y":40,"width":1000,"height":80,"text":"Synthetic","font_size":20,"color":"DDDDDD","bold":false},
        {"type":"rect","id":"box","x":40,"y":180,"width":300,"height":150,"fill":"008800"}
    ]}]})).unwrap()
}

fn comment(id: &str) -> Comment {
    serde_json::from_value(json!({"id":id,"author":"Synthetic local reviewer","initials":"SL","timestamp":"2026-09-17T10:15:00Z","text":"@Local only <no service>","x":20,"y":40})).unwrap()
}

fn open(bytes: &[u8]) -> Document {
    serde_json::from_value(document::open_presentation("opened".into(), bytes.to_vec()).unwrap()["document"].clone()).unwrap()
}

fn save(document: &Document) -> Vec<u8> {
    STANDARD.decode(document::export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap()
}

fn transact(document: &Document, deck: Deck) -> Document {
    document::transact(document, Transaction { expected_revision: document.revision, expected_hash: document.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":deck}])).unwrap() }).unwrap().document
}

fn modern_fixture() -> Vec<u8> {
    let mut parts = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap().parts().clone();
    let ns = "http://schemas.microsoft.com/office/powerpoint/2018/8/main";
    let rel = "http://schemas.microsoft.com/office/2018/10/relationships";
    let author = "{11111111-1111-4111-8111-111111111111}";
    let other = "{22222222-2222-4222-8222-222222222222}";
    parts.insert("ppt/comments/modern.xml".into(), format!(r#"<m:cmLst xmlns:m="{ns}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><m:cm id="{{33333333-3333-4333-8333-333333333333}}" authorId="{author}" created="2026-09-19T10:00:00Z" status="closed"><m:unknownAnchor/><m:replyLst><m:reply id="{{44444444-4444-4444-8444-444444444444}}" authorId="{other}" created="2026-09-19T10:01:00Z" status="resolved"><m:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Reply fixture</a:t></a:r></a:p></m:txBody></m:reply></m:replyLst><m:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr b="1"/><a:t>Thread fixture</a:t></a:r></a:p></m:txBody><m:extLst xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x="urn:synthetic:phase6" mc:Ignorable="x"><x:sentinel value="KEEP-UNKNOWN"/></m:extLst></m:cm></m:cmLst>"#).into_bytes());
    parts.insert("ppt/authors/modern.xml".into(), format!(r#"<m:authorLst xmlns:m="{ns}"><m:author id="{author}" name="Same local name" userId="Same local name" providerId="None"/><m:author id="{other}" name="Same local name" userId="Same local name" providerId="None"/></m:authorLst>"#).into_bytes());
    let mut package = Package::from_parts(parts).unwrap();
    for (path, fragment) in [
        ("[Content_Types].xml", "<Override PartName=\"/ppt/comments/modern.xml\" ContentType=\"application/vnd.ms-powerpoint.comments+xml\"/><Override PartName=\"/ppt/authors/modern.xml\" ContentType=\"application/vnd.ms-powerpoint.authors+xml\"/>".to_owned()),
        ("ppt/slides/_rels/slide1.xml.rels", format!("<Relationship Id=\"modernComment\" Type=\"{rel}/comments\" Target=\"../comments/modern.xml\"/>")),
        ("ppt/_rels/presentation.xml.rels", format!("<Relationship Id=\"modernAuthors\" Type=\"{rel}/authors\" Target=\"authors/modern.xml\"/>")),
        ("ppt/slides/slide1.xml", format!("<p:extLst><p:ext uri=\"{{6950BFC3-D8DA-4A85-94F7-54DA5524770B}}\"><m:commentRel xmlns:m=\"{ns}\" r:id=\"modernComment\"/></p:ext></p:extLst>")),
    ] {
        let mut xml = package.text(path).unwrap().to_owned();
        let end = xml.rfind("</").unwrap();
        xml.insert_str(end, &fragment);
        package.replace_part(path, xml.into_bytes()).unwrap();
    }
    package.save().unwrap()
}

#[test]
fn modern_body_can_be_edited_repeatedly_after_native_reopen() {
    use comments::modern::{self, Anchor, Draft, Operation};
    let draft = Draft { author_name: "Synthetic editor".into(), initials: None, created: "2026-09-19T11:00:00Z".into(), body: serde_json::from_value(json!([{"runs":[{"text":"Original", "style":{"bold":true}}]}])).unwrap() };
    let created = modern::apply(&deck(), "slide-1", Operation::Create { draft, anchor: Anchor::Unknown }).unwrap();
    let mut document = open(&pptx::export_pptx(&created).unwrap());
    let id = document.deck.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap()[0].id.clone();
    for text in ["First edit", "Second edit", "Third edit"] {
        let body = serde_json::from_value(json!([{"runs":[{"text":text,"style":{"italic":true}}]}])).unwrap();
        let changed = aislide_core::authoring_ops::update_review(&document, document.revision, |deck| modern::apply(deck, "slide-1", Operation::UpdateBody { comment_id: id.clone(), body })).unwrap();
        let bytes = save(&changed.document);
        document = open(&bytes);
        assert_eq!(document.deck.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap()[0].body[0].runs[0].text, text);
        assert_eq!(save(&document), bytes);
    }
}

#[test]
fn modern_native_order_changes_reject_without_mutating_the_document() {
    use comments::modern::{self, Anchor, Draft, Operation};
    let draft = Draft { author_name: "Synthetic editor".into(), initials: None, created: "2026-09-19T11:00:00Z".into(), body: serde_json::from_value(json!([{"runs":[{"text":"Ordered"}]}])).unwrap() };
    let mut created = modern::apply(&deck(), "slide-1", Operation::Create { draft: draft.clone(), anchor: Anchor::Unknown }).unwrap();
    created = modern::apply(&created, "slide-1", Operation::Create { draft: draft.clone(), anchor: Anchor::Unknown }).unwrap();
    let id = created.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap()[0].id.clone();
    for _ in 0..2 { created = modern::apply(&created, "slide-1", Operation::Reply { thread_id: id.clone(), draft: draft.clone() }).unwrap(); }
    let bytes = pptx::export_pptx(&created).unwrap();
    let document = open(&bytes);
    for replies in [false, true] {
        let mut candidate = document.deck.clone();
        let threads = candidate.slides[0].review.as_mut().unwrap().modern_threads.as_mut().unwrap();
        if replies { threads[0].replies.reverse(); } else { threads.reverse(); }
        let result = aislide_core::execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document.revision,"expected_hash":document.hash,"operations":[{"op":"replace","path":"/deck","value":candidate}]}}));
        assert!(result.is_err(), "unsupported native comment reordering must not silently succeed");
        assert_eq!(save(&document), bytes);
    }
}

#[test]
fn modern_independent_xml_reads_three_states_and_preserves_noop_bytes() {
    let bytes = modern_fixture();
    let document = open(&bytes);
    if let Ok(directory) = std::env::var("AISLIDE_PHASE6_ARTIFACT_DIR") { std::fs::write(std::path::Path::new(&directory).join("modern-independent.pptx"), &bytes).unwrap(); }
    let value = serde_json::to_value(&document.deck.slides[0].review).unwrap();
    assert_eq!(value["modern_threads"][0]["status"], "closed");
    assert_eq!(value["modern_threads"][0]["replies"][0]["status"], "resolved");
    assert_ne!(value["modern_threads"][0]["author"]["id"], value["modern_threads"][0]["replies"][0]["author"]["id"]);
    assert!(value.get("comments").is_none());
    assert_eq!(save(&document), bytes);
}

#[test]
fn modern_comment_scheme_colors_resolve_with_the_default_map_not_the_slide_override() {
    let mut package = Package::open(modern_fixture()).unwrap();
    let comments = package.text("ppt/comments/modern.xml").unwrap().replace("<a:rPr b=\"1\"/>", "<a:rPr b=\"1\"><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill></a:rPr>");
    assert!(comments.contains("schemeClr"), "the fixture comment must carry a scheme color");
    package.replace_part("ppt/comments/modern.xml", comments.into_bytes()).unwrap();
    let slide = package.text("ppt/slides/slide1.xml").unwrap().replace("<a:masterClrMapping/>", "<a:overrideClrMapping bg1=\"dk1\" tx1=\"lt1\" bg2=\"dk2\" tx2=\"lt2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>");
    assert!(slide.contains("overrideClrMapping"), "the fixture slide must remap bg1");
    package.replace_part("ppt/slides/slide1.xml", slide.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let document = open(&bytes);
    let value = serde_json::to_value(&document.deck.slides[0].review).unwrap();
    assert_eq!(value["modern_threads"][0]["body"][0]["runs"][0]["style"]["color"], "@lt1", "a comment belongs to no color map, so bg1 resolves through the default map");
    assert_eq!(save(&document), bytes);
}

#[test]
fn modern_status_reply_save_preserves_unknown_and_other_parts() {
    let bytes = modern_fixture();
    let original = open(&bytes);
    let mut value = serde_json::to_value(&original.deck).unwrap();
    let thread = &mut value["slides"][0]["review"]["modern_threads"][0];
    thread["status"] = json!("active");
    let mut reply = thread["replies"][0].clone();
    reply["id"] = json!("{55555555-5555-4555-8555-555555555555}");
    reply["author"]["id"] = json!("{66666666-6666-4666-8666-666666666666}");
    thread["replies"].as_array_mut().unwrap().push(reply);
    let changed = transact(&original, serde_json::from_value(value).unwrap());
    let saved = save(&changed);
    let reopened = open(&saved);
    let review = serde_json::to_value(&reopened.deck.slides[0].review).unwrap();
    assert_eq!(review["modern_threads"][0]["status"], "active");
    assert_eq!(review["modern_threads"][0]["replies"].as_array().unwrap().len(), 2);
    let before = Package::open(bytes.clone()).unwrap();
    let after = Package::open(saved).unwrap();
    assert!(after.text("ppt/comments/modern.xml").unwrap().contains("KEEP-UNKNOWN"));
    for (path, data) in before.parts() {
        if path != "ppt/comments/modern.xml" && path != "ppt/authors/modern.xml" && !path.contains("aislide") { assert_eq!(after.part(path).unwrap(), data, "{path}"); }
    }
    assert_eq!(save(&original), bytes);
}

#[test]
fn modern_authors_named_only_in_a_reply_or_a_task_stay() {
    use comments::modern::{self, Operation, Status};
    const AUTHORS: [&str; 2] = ["{11111111-1111-4111-8111-111111111111}", "{22222222-2222-4222-8222-222222222222}"];
    let plain = modern_fixture();
    let mut package = Package::open(plain.clone()).unwrap();
    let task = package.text("ppt/comments/modern.xml").unwrap().replace(" status=\"closed\"", &format!(" status=\"closed\" assignedTo=\"{}\"", AUTHORS[1]));
    assert!(task.contains("assignedTo"));
    package.replace_part("ppt/comments/modern.xml", task.into_bytes()).unwrap();
    let assigned = package.save().unwrap();
    let reopen = || Operation::SetStatus { comment_id: "{33333333-3333-4333-8333-333333333333}".into(), status: Status::Active };
    let remove = || Operation::Remove { comment_id: "{44444444-4444-4444-8444-444444444444}".into() };
    for (name, bytes, operation, authors) in [("reply", &plain, reopen(), 2), ("task", &assigned, remove(), 2), ("neither", &plain, remove(), 1)] {
        let document = open(bytes);
        let changed = aislide_core::authoring_ops::update_review(&document, document.revision, |deck| modern::apply(deck, "slide-1", operation)).unwrap().document;
        let saved = save(&changed);
        let package = Package::open(saved.clone()).unwrap();
        let listed = package.text("ppt/authors/modern.xml").unwrap();
        assert_eq!(AUTHORS.iter().filter(|id| listed.contains(**id)).count(), authors, "{name}");
        assert_eq!(save(&open(&saved)), saved, "{name}");
    }
}

#[test]
fn modern_fresh_offline_writer_and_clean_copy_remove_exact_comment_links() {
    use comments::modern::{self, Anchor, Draft, Operation};
    let draft = Draft { author_name: "Offline local".into(), initials: None, created: "2026-09-19T11:00:00Z".into(), body: serde_json::from_value(json!([{"runs":[{"text":"Synthetic <&> rich", "style":{"bold":true}}]}])).unwrap() };
    let next = modern::apply(&deck(), "slide-1", Operation::Create { draft: draft.clone(), anchor: Anchor::Unknown }).unwrap();
    let next = modern::apply(&next, "slide-1", Operation::Create { draft, anchor: Anchor::Unknown }).unwrap();
    let bytes = pptx::export_pptx(&next).unwrap();
    let original = open(&bytes);
    let threads = original.deck.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap();
    assert_eq!(threads.len(), 2);
    assert_ne!(threads[0].id, threads[1].id);
    assert_ne!(threads[0].author.id, threads[1].author.id);
    assert_eq!(threads[0].author.provider_id, "None");
    assert_eq!(threads[0].body[0].runs[0].text, "Synthetic <&> rich");
    let clean = review::export_clean_copy(&original, &clean_options(&[review::InspectionCategory::Comments])).unwrap();
    let package = Package::open(clean.bytes).unwrap();
    assert!(!package.text("ppt/slides/slide1.xml").unwrap().contains("6950BFC3-D8DA-4A85-94F7-54DA5524770B"));
    assert!(!package.text("[Content_Types].xml").unwrap().contains("ms-powerpoint.authors"));
    assert!(!package.parts().keys().any(|path| path.starts_with("ppt/comments/") || path.starts_with("ppt/authors/")));
    assert_eq!(save(&original), bytes);
}

#[test]
fn modern_invalid_identities_namespaces_and_metadata_fail_closed() {
    for (path, from, to) in [
        ("ppt/comments/modern.xml", "{44444444-4444-4444-8444-444444444444}", "{33333333-3333-4333-8333-333333333333}"),
        ("ppt/comments/modern.xml", "authorId=\"{22222222-2222-4222-8222-222222222222}\"", "authorId=\"{99999999-9999-4999-8999-999999999999}\""),
        ("ppt/comments/modern.xml", "2026-09-19T10:00:00Z", "2026-02-30T10:00:00Z"),
        ("ppt/comments/modern.xml", "2018/8/main", "2018/8/forged"),
        ("[Content_Types].xml", "application/vnd.ms-powerpoint.comments+xml", "application/xml"),
        ("ppt/slides/_rels/slide1.xml.rels", "Id=\"modernComment\"", "Id=\"modernComment\" TargetMode=\"External\""),
        ("ppt/authors/modern.xml", "{22222222-2222-4222-8222-222222222222}", "{11111111-1111-4111-8111-111111111111}"),
    ] {
        let mut package = Package::open(modern_fixture()).unwrap();
        let xml = package.text(path).unwrap().replace(from, to);
        package.replace_part(path, xml.into_bytes()).unwrap();
        let result = document::open_presentation("invalid".into(), package.save().unwrap());
        assert!(result.is_err(), "malformed fixture accepted: {path} / {from}");
    }
    let original = open(&modern_fixture());
    for field in ["created", "author", "anchor"] {
        let mut next = serde_json::to_value(&original.deck).unwrap();
        next["slides"][0]["review"]["modern_threads"][0][field] = match field { "created" => json!("2026-09-19T12:00:00Z"), "author" => { let mut author = next["slides"][0]["review"]["modern_threads"][0]["author"].clone(); author["name"] = json!("Forged local name"); author }, _ => json!({"kind":"preserved"}) };
        assert!(document::transact(&original, Transaction { expected_revision: original.revision, expected_hash: original.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":next}])).unwrap() }).is_err());
    }
}

#[test]
fn pii_candidates_are_masked_scoped_and_never_clean_copy_categories() {
    let mut next = deck();
    next.slides[0].notes = "SYNTHETIC.person@example.invalid +1 (202) 555-0147".into();
    let original = open(&pptx::export_pptx(&next).unwrap());
    let report = serde_json::to_value(review::inspect_document(&original).unwrap()).unwrap();
    let candidates = report["candidates"].as_array().expect("separate manual review candidates");
    for scope in ["current_deck", "embedded_origin"] {
        assert!(candidates.iter().any(|candidate| candidate["rule"] == "email_candidate" && candidate["scope"] == scope));
        assert!(candidates.iter().any(|candidate| candidate["rule"] == "phone_candidate" && candidate["scope"] == scope));
    }
    let serialized = report.to_string();
    for sentinel in ["SYNTHETIC.person", "example.invalid", "555-0147", "ppt/", "Private synthetic notes"] { assert!(!serialized.contains(sentinel), "inspection leaked content"); }
    for candidate in candidates { assert_eq!(candidate["masked_value"], "[REDACTED]"); assert!(candidate["locations"].as_array().unwrap().iter().all(|location| location.as_array().unwrap().iter().all(|value| value.is_u64()))); }
    assert!(serde_json::from_value::<review::CleanCopyOptions>(json!({"new_document_id":"clean","categories":["email_candidate"],"confirmed":true})).is_err());
    next.slides[0].notes = "2026-09-19 {33333333-3333-4333-8333-333333333333}".into();
    let report = serde_json::to_value(review::inspect_document(&open(&pptx::export_pptx(&next).unwrap())).unwrap()).unwrap();
    assert!(!report["candidates"].as_array().unwrap().iter().any(|candidate| candidate["rule"] == "phone_candidate"));
}

#[test]
fn accessibility_table_headers_are_declared_not_styling_and_survive_native_save() {
    let mut value = serde_json::to_value(deck()).unwrap();
    value["slides"][0]["elements"].as_array_mut().unwrap().push(json!({"type":"table","id":"table","x":40,"y":400,"width":700,"height":200,"rows":[["Heading",""],["Row","Value"]],"font_size":20}));
    value["slides"][0]["review"] = json!({"table_headers":{"table":"first_row"}});
    let next: Deck = serde_json::from_value(value).unwrap();
    let report = review::check_accessibility(&next);
    assert!(report.issues.iter().any(|issue| issue.code == "table_declared_header_empty"));
    let original = open(&pptx::export_pptx(&next).unwrap());
    let review = serde_json::to_value(&original.deck.slides[0].review).unwrap();
    assert_eq!(review["table_headers"]["table"], "first_row");
    let mut value = serde_json::to_value(&original.deck).unwrap();
    value["slides"][0]["review"]["table_headers"]["table"] = json!("none");
    let next = transact(&original, serde_json::from_value(value).unwrap());
    let reopened = open(&save(&next));
    let report = review::check_accessibility(&reopened.deck);
    assert!(!report.issues.iter().any(|issue| issue.code == "table_declared_header_empty"));
    assert!(report.issues.iter().any(|issue| issue.code == "table_headers_none_review"));
}

#[test]
fn modern_protocol_operations_are_reachable_and_revision_guarded() {
    let original = open(&modern_fixture());
    let thread_id = original.deck.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap()[0].id.clone();
    let result = aislide_core::execute_request(json!({"op":"modern_comment","document":original,"expected_revision":original.revision,"slide_id":"slide-1","operation":{"type":"reply","thread_id":thread_id,"draft":{"author_name":"Same local name","created":"2026-09-19T12:00:00Z","body":[{"runs":[{"text":"Protocol reply"}]}]}}})).unwrap();
    let next: Document = serde_json::from_value(result["document"].clone()).unwrap();
    assert_eq!(next.revision, original.revision + 1);
    assert_eq!(next.deck.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap()[0].replies.len(), 2);
    assert!(aislide_core::execute_request(json!({"op":"modern_comment","document":next,"expected_revision":original.revision,"slide_id":"slide-1","operation":{"type":"set_status","comment_id":thread_id,"status":"active"}})).is_err());
}

#[test]
fn modern_opaque_body_protection_external_refs_and_omission_are_safe() {
    use comments::modern::{self, Operation, Status};
    let mut package = Package::open(modern_fixture()).unwrap();
    let xml = package.text("ppt/comments/modern.xml").unwrap().replace("<a:rPr b=\"1\"/>", "<a:rPr b=\"1\"><a:extLst><a:ext uri=\"synthetic-rich\"><x:keep xmlns:x=\"urn:synthetic\"/></a:ext></a:extLst></a:rPr>");
    package.replace_part("ppt/comments/modern.xml", xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let original = open(&bytes);
    let id = original.deck.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap()[0].id.clone();
    let next = modern::apply(&original.deck, "slide-1", Operation::SetStatus { comment_id: id.clone(), status: Status::Active }).unwrap();
    let next = transact(&original, next);
    assert!(Package::open(save(&next)).unwrap().text("ppt/comments/modern.xml").unwrap().contains("synthetic-rich"));
    assert!(aislide_core::authoring_ops::update_review(&original, original.revision, |deck| modern::apply(deck, "slide-1", Operation::UpdateBody { comment_id: id.clone(), body: serde_json::from_value(json!([{"runs":[{"text":"Replace"}]}])).unwrap() })).is_err());
    let mut omitted = original.deck.clone(); omitted.slides[0].review.as_mut().unwrap().modern_threads = None;
    let omitted = transact(&original, omitted);
    assert_eq!(open(&save(&omitted)).deck.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap().len(), 1);
    assert!(aislide_core::editing::slides(&original, original.revision, &[aislide_core::editing::SlideOperation::Duplicate { slide_id: "slide-1".into(), id: Some("copy".into()) }]).is_err());
    for path in ["_xmlsignatures/sig1.xml", "docMetadata/LabelInfo.xml", "ppt/comments/_rels/modern.xml.rels"] {
        let mut parts = Package::open(bytes.clone()).unwrap().parts().clone();
        let xml = if path.ends_with(".rels") { "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"external\" Type=\"urn:synthetic:link\" TargetMode=\"External\" Target=\"https://example.invalid/\"/></Relationships>" } else { "<sentinel/>" };
        parts.insert(path.into(), xml.as_bytes().to_vec());
        let input = Package::from_parts(parts).unwrap().save().unwrap();
        let original = open(&input);
        assert_eq!(save(&original), input);
        assert!(aislide_core::authoring_ops::update_review(&original, original.revision, |deck| modern::apply(deck, "slide-1", Operation::SetStatus { comment_id: id.clone(), status: Status::Active })).is_err(), "modern mutation accepted unsafe package");
    }
}

#[test]
fn modern_guids_are_unique_across_slides_and_omitted_copy_is_rejected() {
    let original = open(&modern_fixture());
    let mut next = original.deck.clone();
    let mut second = next.slides[0].clone(); second.id = "second".into(); second.native_source_id = None;
    next.slides.push(second);
    assert!(pptx::export_pptx(&next).is_err(), "duplicate modern GUIDs across slides must reject");
    let mut omitted = original.deck.clone(); omitted.slides[0].review.as_mut().unwrap().modern_threads = None;
    let omitted = transact(&original, omitted);
    assert!(aislide_core::editing::slides(&omitted, omitted.revision, &[aislide_core::editing::SlideOperation::Duplicate { slide_id: "slide-1".into(), id: Some("copy".into()) }]).is_err());
}

#[test]
fn accessibility_effective_master_theme_and_combined_table_metadata() {
    let mut next = deck();
    next.design = Some(aislide_core::design::Design::default());
    let design = next.design.as_mut().unwrap();
    let mut theme = design.theme.clone(); theme.colors.insert("dk1".into(), "FFFFFF".into());
    design.masters[0].theme = Some(theme);
    next.slides[0].layout_id = Some("blank".into());
    let mut value = serde_json::to_value(&next).unwrap();
    value["slides"][0]["elements"][0]["color"] = json!("@dk1");
    value["slides"][0]["elements"].as_array_mut().unwrap().push(json!({"type":"table","id":"table","x":40,"y":400,"width":700,"height":200,"rows":[["Heading","Heading"],["Row","Value"]],"font_size":20}));
    value["slides"][0]["review"] = json!({"table_headers":{"table":"both"},"accessibility":{"table":{"decorative":true,"description":"Meaningful table"}}});
    let next: Deck = serde_json::from_value(value).unwrap();
    let report = review::check_accessibility(&next);
    assert!(report.issues.iter().any(|issue| issue.code == "text_contrast_low" && issue.contrast_ratio == Some(1.0)));
    let bytes = pptx::export_pptx(&next).unwrap();
    let package = Package::open(bytes.clone()).unwrap();
    let parsed = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    let props = parsed.descendants().find(|node| node.tag_name().name() == "cNvPr" && node.attribute("name") == Some("table")).unwrap();
    assert_eq!(props.children().filter(|node| node.tag_name().name() == "extLst").count(), 1);
    let reopened = open(&bytes);
    let review = reopened.deck.slides[0].review.as_ref().unwrap();
    assert_eq!(review.table_headers["table"], aislide_core::review::TableHeaders::Both);
    assert_eq!(review.accessibility["table"].decorative, Some(true));
}

#[test]
fn modern_body_edit_preserves_frame_and_rejects_unrepresented_font_variants() {
    use comments::modern::{self, Operation};
    let mut package = Package::open(modern_fixture()).unwrap();
    let xml = package.text("ppt/comments/modern.xml").unwrap().replace("<a:bodyPr/>", "<a:bodyPr lIns=\"12345\" anchor=\"b\"/>");
    package.replace_part("ppt/comments/modern.xml", xml.into_bytes()).unwrap();
    let original = open(&package.save().unwrap());
    let thread = &original.deck.slides[0].review.as_ref().unwrap().modern_threads.as_ref().unwrap()[0];
    let id = thread.id.clone(); let mut body = thread.body.clone(); body[0].runs[0].text = "Updated <&> body".into();
    let next = aislide_core::authoring_ops::update_review(&original, original.revision, |deck| modern::apply(deck, "slide-1", Operation::UpdateBody { comment_id: id.clone(), body: body.clone() })).unwrap().document;
    let saved = Package::open(save(&next)).unwrap();
    assert_eq!(saved.text("ppt/comments/modern.xml").unwrap().matches("lIns=\"12345\"").count(), 2);
    let xml = package.text("ppt/comments/modern.xml").unwrap().replace("<a:rPr b=\"1\"/>", "<a:rPr b=\"1\"><a:latin typeface=\"Arial\"/><a:ea typeface=\"Unrepresented synthetic font\"/><a:cs typeface=\"Arial\"/></a:rPr>");
    package.replace_part("ppt/comments/modern.xml", xml.into_bytes()).unwrap();
    let original = open(&package.save().unwrap());
    assert!(aislide_core::authoring_ops::update_review(&original, original.revision, |deck| modern::apply(deck, "slide-1", Operation::UpdateBody { comment_id: id, body })).is_err());
}

#[test]
fn modern_simple_anchors_are_typed_and_complex_monikers_remain_preserved() {
    let slide = "<pc:sldMkLst xmlns:pc=\"http://schemas.microsoft.com/office/powerpoint/2013/main/command\"><pc:docMk/><pc:sldMk sldId=\"256\" cId=\"1\"/></pc:sldMkLst>";
    let shape = format!("<ac:deMkLst xmlns:ac=\"http://schemas.microsoft.com/office/drawing/2013/main/command\">{slide}<ac:spMk id=\"2\" creationId=\"{{11111111-1111-4111-8111-111111111111}}\"/></ac:deMkLst>");
    for (anchor, kind) in [(slide.to_owned(), "slide"), (shape.clone(), "shape"), (format!("{shape}{shape}"), "preserved")] {
        let mut package = Package::open(modern_fixture()).unwrap();
        let xml = package.text("ppt/comments/modern.xml").unwrap().replace("<m:unknownAnchor/>", &anchor);
        package.replace_part("ppt/comments/modern.xml", xml.into_bytes()).unwrap();
        let bytes = package.save().unwrap(); let original = open(&bytes);
        let value = serde_json::to_value(&original.deck.slides[0].review).unwrap();
        assert_eq!(value["modern_threads"][0]["anchor"]["kind"], kind);
        if kind != "preserved" { assert_eq!(value["modern_threads"][0]["anchor"]["slide_id"], 256); assert_eq!(value["modern_threads"][0]["anchor"]["slide_creation_id"], 1); }
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn native_comments_roundtrip_resolve_reply_remove_preserving_other_parts() {
    let deck = comments::add(&deck(), "slide-1", comment("first")).unwrap();
    let bytes = pptx::export_pptx(&deck).unwrap();
    let package = Package::open(bytes.clone()).unwrap();
    assert!(package.parts().iter().any(|(_, data)| String::from_utf8_lossy(data).contains("<p:cmLst")));
    assert!(package.parts().iter().any(|(_, data)| String::from_utf8_lossy(data).contains("<p:cmAuthor ")));
    let original = open(&bytes); assert_eq!(save(&original), bytes);
    let changed = comments::reply(&original.deck, "slide-1", "first", comment("reply")).unwrap();
    let changed = comments::resolve(&changed, "slide-1", "first", true).unwrap();
    let changed = transact(&original, changed); let saved = save(&changed);
    let reopened = open(&saved);
    let comments = &reopened.deck.slides[0].review.as_ref().unwrap().comments;
    assert_eq!(comments.len(), 2); assert!(comments[0].resolved); assert_eq!(comments[1].parent_id.as_deref(), Some("first"));
    assert_eq!(comments[0].timestamp, "2026-09-17T10:15:00Z");
    let updated = Package::open(saved).unwrap();
    assert_eq!(updated.part("ppt/slides/slide1.xml").unwrap(), package.part("ppt/slides/slide1.xml").unwrap());
    let removed = transact(&reopened, comments::remove(&reopened.deck, "slide-1", "first").unwrap());
    assert!(open(&save(&removed)).deck.slides[0].review.as_ref().is_none_or(|review| review.comments.is_empty()));
    assert_eq!(save(&original), bytes);
}

#[test]
fn native_duplicate_comments_have_independent_indices() {
    let deck = comments::add(&deck(), "slide-1", comment("first")).unwrap();
    let original = open(&pptx::export_pptx(&deck).unwrap());
    let duplicated = aislide_core::editing::slides(&original, original.revision, &[aislide_core::editing::SlideOperation::Duplicate { slide_id: "slide-1".into(), id: Some("copy".into()) }]).unwrap().document;
    let copied = open(&save(&duplicated));
    let first = &copied.deck.slides[0].review.as_ref().unwrap().comments[0];
    let second = &copied.deck.slides[1].review.as_ref().unwrap().comments[0];
    assert_ne!((first.native_author_id, first.native_index), (second.native_author_id, second.native_index));
    let changed = comments::remove(&copied.deck, &copied.deck.slides[1].id, "first").unwrap();
    let changed = open(&save(&transact(&copied, changed)));
    assert_eq!(changed.deck.slides[0].review.as_ref().unwrap().comments.len(), 1);
    assert!(changed.deck.slides[1].review.as_ref().is_none_or(|review| review.comments.is_empty()));
}

#[test]
fn native_preservation_resolving_comments_keeps_complete_text_and_raw_xml() {
    let deck = comments::add(&deck(), "slide-1", comment("split-text")).unwrap();
    let mut package = Package::open(pptx::export_pptx(&deck).unwrap()).unwrap();
    let path = package.parts().iter().find(|(_, bytes)| String::from_utf8_lossy(bytes).contains("<p:cmLst")).unwrap().0.clone();
    let mut xml = package.text(&path).unwrap().to_owned();
    let parsed = roxmltree::Document::parse(&xml).unwrap();
    let range = parsed.descendants().find(|node| node.has_tag_name(("http://schemas.openxmlformats.org/presentationml/2006/main", "text"))).unwrap().range();
    let original_text = "<p:text>HEAD<!--separator-->TAIL &amp; END</p:text>";
    xml.replace_range(range, original_text);
    package.replace_part(&path, xml.into_bytes()).unwrap();
    let original_bytes = package.save().unwrap();
    let original = open(&original_bytes);
    assert_eq!(original.deck.slides[0].review.as_ref().unwrap().comments[0].text, "HEADTAIL & END");
    let changed = comments::resolve(&original.deck, "slide-1", "split-text", true).unwrap();
    let changed = transact(&original, changed);
    let bytes = save(&changed);
    let updated = Package::open(bytes.clone()).unwrap();
    assert!(updated.text(&path).unwrap().contains(original_text));
    assert_eq!(open(&bytes).deck.slides[0].review.as_ref().unwrap().comments[0].text, "HEADTAIL & END");
    assert_eq!(save(&original), original_bytes);
}

#[test]
fn native_accessibility_and_actual_reading_order_survive_reopen() {
    let original = open(&pptx::export_pptx(&deck()).unwrap());
    let next = review::set_accessibility(&original.deck, "slide-1", "box", Some(review::ElementAccessibility { title: Some("Status".into()), description: Some("Synthetic green indicator".into()), decorative: Some(true), ..Default::default() })).unwrap();
    let next = review::set_reading_order(&next, "slide-1", vec!["box".into(), "title".into()]).unwrap();
    let next = transact(&original, next); let bytes = save(&next); let reopened = open(&bytes);
    assert_eq!(reopened.deck.slides[0].elements[0].bounds().0, "box");
    let review = reopened.deck.slides[0].review.as_ref().unwrap();
    assert_eq!(review.reading_order, ["box", "title"]);
    assert_eq!(review.accessibility["box"].description.as_deref(), Some("Synthetic green indicator"));
    assert_eq!(review.accessibility["box"].decorative, Some(true));
    let package = Package::open(bytes).unwrap(); let parsed = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert!(parsed.descendants().any(|node| node.tag_name().name() == "decorative" && node.attribute("val") == Some("1")));
}

#[test]
fn contrast_checker_is_numeric_and_explicit_about_coverage() {
    assert!((review::contrast_ratio("000000", "FFFFFF").unwrap() - 21.0).abs() < 1e-10);
    assert_eq!(review::contrast_ratio("777777", "777777").unwrap(), 1.0);
    assert!(review::contrast_ratio("@dk1", "FFFFFF").is_err());
    let report = review::check_accessibility(&deck());
    assert!(!report.wcag_certified);
    assert!(report.issues.iter().any(|issue| issue.code == "text_contrast_low" && issue.required_ratio == Some(4.5)));
    assert!(report.issues.iter().any(|issue| issue.code == "reading_order_review"));
}

#[test]
fn fields_are_native_deterministic_and_body_edits_keep_identity() {
    let mut deck = deck();
    deck.slides[0].elements[0] = serde_json::from_value(json!({"type":"text","id":"title","x":40,"y":40,"width":1000,"height":80,"text":"Page 9 end","font_size":24,"color":"000000","bold":false,"format":{"paragraphs":[{"runs":[{"text":"Page "},{"text":"9","field":{"id":"{00112233-4455-6677-8899-aabbccddeeff}","kind":"slidenum"}},{"text":" end"}]}]}})).unwrap();
    let next = fields::refresh(&deck, "2026-09-17").unwrap();
    assert_eq!(serde_json::to_value(&next.slides[0].elements[0]).unwrap()["text"], "Page 1 end");
    let changed = aislide_core::rich_text::replace_text_content(next.slides[0].elements[0].clone(), "Slide 1 end".into()).unwrap();
    let value = serde_json::to_value(&changed).unwrap();
    let retained: Vec<_> = value["format"]["paragraphs"][0]["runs"].as_array().unwrap().iter().filter_map(|run| run.get("field")).collect();
    assert_eq!(retained.len(), 1);
    assert_eq!(retained[0]["id"], "{00112233-4455-6677-8899-aabbccddeeff}");
    assert!(aislide_core::rich_text::replace_text_content(changed, "Slide end".into()).is_err());
    let bytes = pptx::export_pptx(&next).unwrap();
    let package = Package::open(bytes.clone()).unwrap();
    let parsed = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert!(parsed.descendants().any(|node| node.tag_name().name() == "fld" && node.attribute("type") == Some("slidenum")));
    let reopened = open(&bytes); assert_eq!(save(&reopened), bytes);
    assert!(fields::has_fields(&reopened.deck.slides[0].elements[0]));
}

#[test]
fn inherited_fields_refresh_per_slide_without_mutating_shared_templates() {
    let mut deck = deck();
    let template: aislide_core::model::Element = serde_json::from_value(json!({
        "type":"text","id":"page-number","x":1100,"y":660,"width":100,"height":40,
        "text":"9","font_size":18,"color":"@dk1","bold":false,
        "format":{"placeholder":{"kind":"slide_number","index":10},"paragraphs":[{"runs":[
            {"text":"9","field":{"id":"{00000000-0000-0000-0000-000000000010}","kind":"slidenum"}}
        ]}]}
    })).unwrap();
    let mut design = aislide_core::design::Design::default();
    design.masters[0].elements.push(template.clone());
    design.layouts[0].elements.push(template);
    deck.design = Some(design);
    deck = aislide_core::design::assign_layout(deck, "slide-1", "blank").unwrap();
    let mut second = deck.slides[0].clone(); second.id = "slide-2".into(); deck.slides.push(second);
    let bytes = pptx::export_pptx(&deck).unwrap();
    let before = Package::open(bytes.clone()).unwrap();
    for path in ["ppt/slideMasters/slideMaster1.xml", "ppt/slideLayouts/slideLayout1.xml", "ppt/slides/slide1.xml"] {
        let parsed = roxmltree::Document::parse(before.text(path).unwrap()).unwrap();
        assert!(parsed.descendants().any(|node| node.tag_name().name() == "fld" && node.attribute("type") == Some("slidenum")), "{path}");
        assert!(parsed.descendants().any(|node| node.tag_name().name() == "ph" && node.attribute("type") == Some("sldNum")), "{path}");
    }
    let refreshed = fields::refresh(&deck, "2026-09-18").unwrap();
    for (index, slide) in refreshed.slides.iter().enumerate() {
        let field = slide.elements.iter().find(|element| fields::has_fields(element)).unwrap();
        assert_eq!(serde_json::to_value(field).unwrap()["text"], (index + 1).to_string());
    }
    assert_eq!(serde_json::to_value(&refreshed.design).unwrap(), serde_json::to_value(&deck.design).unwrap());
    let refreshed_bytes = fields::refresh_native(bytes.clone(), "2026-09-18").unwrap();
    let after = Package::open(refreshed_bytes.clone()).unwrap();
    for path in ["ppt/slideMasters/slideMaster1.xml", "ppt/slideLayouts/slideLayout1.xml"] {
        assert_eq!(after.part(path).unwrap(), before.part(path).unwrap());
    }
    let reopened = open(&refreshed_bytes);
    for (index, slide) in reopened.deck.slides.iter().enumerate() {
        let field = slide.elements.iter().find(|element| fields::has_fields(element)).unwrap();
        assert_eq!(serde_json::to_value(field).unwrap()["text"], (index + 1).to_string());
    }
    assert_eq!(save(&open(&bytes)), bytes);
}

fn clean_options(categories: &[review::InspectionCategory]) -> review::CleanCopyOptions {
    review::CleanCopyOptions { new_document_id: "new-clean-copy".into(), categories: categories.iter().copied().collect(), confirmed: true }
}

#[test]
fn clean_copy_requires_explicit_action_and_removes_only_selected_categories() {
    use review::InspectionCategory::*;
    let deck = comments::add(&deck(), "slide-1", comment("first")).unwrap();
    let bytes = pptx::export_pptx(&deck).unwrap(); let original = open(&bytes);
    let before = serde_json::to_vec(&original).unwrap();
    let mut options = clean_options(&[Notes]); options.confirmed = false;
    assert!(review::export_clean_copy(&original, &options).is_err());
    options.confirmed = true; options.new_document_id = original.id.clone();
    assert!(review::export_clean_copy(&original, &options).is_err());
    let cleaned = review::export_clean_copy(&original, &clean_options(&[Notes])).unwrap();
    assert_eq!(cleaned.document.id, "new-clean-copy"); assert!(cleaned.document.deck.slides[0].notes.is_empty());
    assert_eq!(cleaned.document.deck.slides[0].review.as_ref().unwrap().comments.len(), 1);
    let old = Package::open(bytes).unwrap(); let new = Package::open(cleaned.bytes).unwrap();
    for (path, data) in old.parts().iter().filter(|(path, _)| path.starts_with("ppt/comments/") || path.starts_with("ppt/aislide-commentAuthors") || path.as_str() == "ppt/theme/theme1.xml") { assert_eq!(new.part(path).unwrap(), data); }
    assert!(!new.parts().keys().any(|path| ["ppt/notesSlides/", "ppt/notesMasters/"].iter().any(|folder| path.starts_with(folder)) || path == "ppt/theme/theme2.xml"), "the notes went with their master and its theme");
    assert_eq!(serde_json::to_vec(&original).unwrap(), before);
    let cleaned = review::export_clean_copy(&original, &clean_options(&[Comments])).unwrap();
    assert!(!cleaned.document.deck.slides[0].notes.is_empty());
    assert!(cleaned.document.deck.slides[0].review.as_ref().is_none_or(|review| review.comments.is_empty()));
}

fn sourced() -> Document {
    let source = aislide_core::sources::ingest(serde_json::from_value(json!({"name":"fixture.csv","format":"csv","base64":STANDARD.encode("Value\nSynthetic\n")})).unwrap()).unwrap();
    let binding = aislide_core::data_report::SourceBinding { slide_id: "slide-1".into(), element_id: "title".into(), field: "/text".into(), source_id: source.id.clone(), source_sha256: source.sha256.clone(), locator: source.tables[0].locators[0][0].clone(), value: json!("Synthetic"), raw_value: source.tables[0].rows[0][0].clone(), transform: "display_scalar".into(), stale: false };
    document::create("sourced".into(), deck(), vec![source], vec![binding], None).unwrap()
}

#[test]
fn the_record_goes_without_the_custom_xml_of_others_and_that_takes_it_along() {
    use review::InspectionCategory::*;
    let source = sourced(); let source_bytes = save(&source);
    let mut parts = Package::open(source_bytes).unwrap().parts().clone();
    parts.insert("customXml/vendor.xml".into(), b"<v:private xmlns:v='urn:vendor'>SYNTHETIC_PRIVATE_SENTINEL</v:private>".to_vec());
    let original = open(&Package::from_parts(parts).unwrap().save().unwrap());
    let inspection = serde_json::to_string(&review::inspect_document(&original).unwrap()).unwrap();
    assert!(!inspection.contains("SYNTHETIC_PRIVATE_SENTINEL"));
    assert!(!inspection.contains("Private synthetic notes"));
    assert!(!inspection.contains("Synthetic local reviewer"));
    for (category, vendor) in [(Definition, true), (CustomXml, false)] {
        let cleaned = review::export_clean_copy(&original, &clean_options(&[category])).unwrap();
        assert!(cleaned.document.sources.is_empty()); assert!(cleaned.document.bindings.is_empty());
        let package = Package::open(cleaned.bytes).unwrap();
        assert_eq!(package.parts().keys().filter(|path| path.starts_with("customXml/")).collect::<Vec<_>>(), if vendor { vec!["customXml/vendor.xml"] } else { vec![] }, "{category:?}");
    }
    let kept = review::export_clean_copy(&original, &clean_options(&[Comments])).unwrap().document;
    assert_eq!(serde_json::to_value((&kept.sources, &kept.bindings)).unwrap(), serde_json::to_value((&original.sources, &original.bindings)).unwrap());
    assert_eq!(original.sources.len(), 1); assert_eq!(original.bindings.len(), 1);
}

#[test]
fn unused_media_uses_opc_reachability_and_keeps_external_relationships_inert() {
    use review::InspectionCategory::*;
    let mut parts = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap().parts().clone();
    parts.insert("ppt/media/orphan.png".into(), b"synthetic-unused-media".to_vec());
    parts.insert("ppt/media/reachable.png".into(), b"synthetic-referenced-media".to_vec());
    let path = "ppt/slides/_rels/slide1.xml.rels";
    let xml = String::from_utf8(parts[path].clone()).unwrap().replace("</Relationships>", "<Relationship Id='keep' Type='urn:vendor:media' Target='../media/reachable.png'/><Relationship Id='external' Type='urn:vendor:external' TargetMode='External' Target='https://invalid.example/do-not-fetch'/></Relationships>");
    parts.insert(path.into(), xml.into_bytes());
    let types = String::from_utf8(parts["[Content_Types].xml"].clone()).unwrap().replace("</Types>", "<Default Extension='png' ContentType='image/png'/></Types>");
    parts.insert("[Content_Types].xml".into(), types.into_bytes());
    let original = open(&Package::from_parts(parts).unwrap().save().unwrap());
    let cleaned = review::export_clean_copy(&original, &clean_options(&[UnusedMedia])).unwrap();
    let package = Package::open(cleaned.bytes).unwrap();
    assert!(package.part("ppt/media/orphan.png").is_err());
    assert_eq!(package.part("ppt/media/reachable.png").unwrap(), b"synthetic-referenced-media");
    assert!(package.text(path).unwrap().contains("https://invalid.example/do-not-fetch"));
}

#[test]
fn native_offslide_and_hidden_objects_are_inspected_and_removed_on_copy() {
    use review::InspectionCategory::*;
    let mut package = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap();
    let xml = package.text("ppt/slides/slide1.xml").unwrap().to_owned(); let parsed = roxmltree::Document::parse(&xml).unwrap();
    let shape = parsed.descendants().find(|node| node.tag_name().name() == "sp" && node.descendants().any(|node| node.attribute("name") == Some("box"))).unwrap();
    let original_shape = &xml[shape.range()];
    let hidden = original_shape.replace("name=\"box\"", "name=\"hidden\" hidden=\"1\"").replace("id=\"3\"", "id=\"99\"");
    let outside = original_shape.replace("name=\"box\"", "name=\"outside\"").replace("id=\"3\"", "id=\"100\"").replace("x=\"381000\"", "x=\"20000000\"");
    package.replace_part("ppt/slides/slide1.xml", xml.replace("</p:spTree>", &format!("{hidden}{outside}</p:spTree>")).into_bytes()).unwrap();
    let bytes = package.save().unwrap(); let original = open(&bytes);
    let report = review::inspect_document(&original).unwrap();
    assert!(report.findings.iter().any(|finding| finding.category == OffSlide && finding.count > 0));
    assert!(report.findings.iter().any(|finding| finding.category == Invisible && finding.count > 0));
    let cleaned = review::export_clean_copy(&original, &clean_options(&[OffSlide, Invisible])).unwrap();
    let package = Package::open(cleaned.bytes).unwrap(); let xml = package.text("ppt/slides/slide1.xml").unwrap();
    assert!(!xml.contains("name=\"hidden\"")); assert!(!xml.contains("name=\"outside\"")); assert!(xml.contains("name=\"box\""));
    assert_eq!(save(&original), bytes);
}

#[test]
fn issue20_labelled_slide_without_comments_duplicates_without_changing_label() {
    use aislide_core::editing::{self, SlideOperation};
    let label_path = "docMetadata/LabelInfo.xml";
    let label = b"<clbl:labelList xmlns:clbl='http://schemas.microsoft.com/office/2020/mipLabelMetadata'><clbl:label id='{00112233-4455-6677-8899-aabbccddeeff}' enabled='1'/></clbl:labelList>";
    let override_xml = "<Override PartName='/docMetadata/LabelInfo.xml' ContentType='application/vnd.ms-office.classificationlabels+xml'/>";
    let relationship_xml = "<Relationship Id='synthetic-label' Type='http://schemas.microsoft.com/office/2020/02/relationships/classificationlabels' Target='docMetadata/LabelInfo.xml'/>";
    for (mode, with_comments) in [("none", false), ("legacy", true), ("modern-empty", false)] {
        let deck = if with_comments { comments::add(&deck(), "slide-1", comment("first")).unwrap() } else { deck() };
        let mut package = Package::open(if mode == "modern-empty" { modern_fixture() } else { pptx::export_pptx(&deck).unwrap() }).unwrap();
        if mode == "modern-empty" {
            package.replace_part("ppt/comments/modern.xml", b"<m:cmLst xmlns:m='http://schemas.microsoft.com/office/powerpoint/2018/8/main'/>".to_vec()).unwrap();
            package = Package::open(package.save().unwrap()).unwrap();
        }
        let types = package.text("[Content_Types].xml").unwrap().replace("</Types>", &format!("{override_xml}</Types>"));
        let relationships = package.text("_rels/.rels").unwrap().replace("</Relationships>", &format!("{relationship_xml}</Relationships>"));
        let mut parts = package.parts().clone();
        parts.insert("[Content_Types].xml".into(), types.into_bytes());
        parts.insert("_rels/.rels".into(), relationships.into_bytes());
        parts.insert(label_path.into(), label.to_vec());
        let source = Package::from_parts(parts).unwrap().save().unwrap();
        let original = open(&source);
        assert_eq!(save(&original), source);
        let duplicated = editing::slides(&original, original.revision, &[SlideOperation::Duplicate { slide_id: "slide-1".into(), id: Some("copy".into()) }]);
        if with_comments {
            let error = match duplicated { Ok(_) => panic!("labelled comments must not be rewritten by duplication"), Err(error) => error };
            assert!(error.to_string().contains("slide duplication with comments"), "{error}");
        } else {
            let duplicated = duplicated.unwrap();
            assert_eq!(duplicated.document.deck.slides.len(), 2);
            let bytes = save(&duplicated.document);
            let saved = Package::open(bytes.clone()).unwrap();
            assert_eq!(saved.part(label_path).unwrap(), label);
            assert!(saved.text("[Content_Types].xml").unwrap().contains(override_xml));
            assert!(saved.text("_rels/.rels").unwrap().contains(relationship_xml));
            assert_eq!(open(&bytes).deck.slides.len(), 2);
            let restored = document::undo(&duplicated.document, duplicated.document.revision, duplicated.receipt.unwrap()).unwrap();
            assert_eq!(restored.document.hash, original.hash);
            assert_eq!(save(&restored.document), source);
        }
        assert_eq!(save(&original), source);
    }
}

#[test]
fn issue20_slide_copy_retains_signature_and_edit_protection_guards() {
    use aislide_core::editing::{self, SlideOperation};
    for mode in ["content-type", "relationship", "signature-xml", "modify-verifier", "encrypted-xml"] {
        let package = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap();
        let mut parts = package.parts().clone();
        let kind = if mode == "content-type" { "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml" } else { "application/xml" };
        let payload = match mode {
            "signature-xml" => "<ds:Signature xmlns:ds='http://www.w3.org/2000/09/xmldsig#'/>",
            "encrypted-xml" => "<enc:EncryptedData xmlns:enc='http://www.w3.org/2001/04/xmlenc#'/>",
            _ => "<sentinel xmlns='urn:synthetic:protected'/>"
        };
        parts.insert("docProps/protected.xml".into(), payload.as_bytes().to_vec());
        let types = package.text("[Content_Types].xml").unwrap().replace("</Types>", &format!("<Override PartName='/docProps/protected.xml' ContentType='{kind}'/></Types>"));
        parts.insert("[Content_Types].xml".into(), types.into_bytes());
        if mode == "relationship" {
            let xml = package.text("_rels/.rels").unwrap().replace("</Relationships>", "<Relationship Id='synthetic-signature' Type='http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin' Target='docProps/protected.xml'/></Relationships>");
            parts.insert("_rels/.rels".into(), xml.into_bytes());
        }
        if mode == "modify-verifier" {
            let xml = package.text("ppt/presentation.xml").unwrap().replace("</p:presentation>", "<p:modifyVerifier/></p:presentation>");
            parts.insert("ppt/presentation.xml".into(), xml.into_bytes());
        }
        let source = Package::from_parts(parts).unwrap().save().unwrap();
        let original = open(&source);
        let result = editing::slides(&original, original.revision, &[SlideOperation::Duplicate { slide_id: "slide-1".into(), id: Some("copy".into()) }]);
        assert!(result.is_err(), "protected slide copy accepted: {mode}");
        assert_eq!(save(&original), source, "source changed: {mode}");
    }
}

fn pr24_package(path: &str, kind: &str, payload: Vec<u8>) -> Vec<u8> {
    let package = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap();
    let mut parts = package.parts().clone();
    parts.insert(path.into(), payload);
    let types = package.text("[Content_Types].xml").unwrap().replace("</Types>", &format!("<Override PartName='/{path}' ContentType='{kind}'/></Types>"));
    parts.insert("[Content_Types].xml".into(), types.into_bytes());
    Package::from_parts(parts).unwrap().save().unwrap()
}

fn pr24_utf16(xml: &str, little_endian: bool, bom: bool) -> Vec<u8> {
    let mut bytes = if !bom { vec![] } else if little_endian { vec![0xff, 0xfe] } else { vec![0xfe, 0xff] };
    bytes.extend(xml.encode_utf16().flat_map(|unit| if little_endian { unit.to_le_bytes() } else { unit.to_be_bytes() }));
    bytes
}

#[test]
fn pr24_unrelated_opaque_parts_do_not_block_native_edits_or_copies() {
    use aislide_core::editing::{self, SlideOperation};
    let xml = "<?xml version='1.0' encoding='UTF-16'?><data>Opaque synthetic content</data>";
    let mut cases = vec![
        ("ppt/media/encryption-overview.png", "image/png", b"synthetic opaque media".to_vec()),
        ("customXml/vendor.xml", "application/xml", b"<data><Signature/><EncryptedData/><modifyVerifier/></data>".to_vec()),
        ("customXml/vendor.xml", "application/xml", b"<data xmlns='urn:synthetic:vendor'><Signature/><EncryptedData/><modifyVerifier/></data>".to_vec()),
        ("customXml/vendor.xml", "application/xml", b"<unclosed>".to_vec()),
        ("customXml/vendor.xml", "application/xml", vec![0xff, 0x80]),
        ("customXml/vendor.xml", "application/vnd.synthetic.signature+xml", b"<data/>".to_vec()),
    ];
    for little_endian in [true, false] {
        for bom in [true, false] { cases.push(("customXml/vendor.xml", "application/xml", pr24_utf16(xml, little_endian, bom))); }
    }
    for (path, kind, payload) in cases {
        let bytes = pr24_package(path, kind, payload.clone());
        let original = open(&bytes);
        assert_eq!(save(&original), bytes);
        let changed = document::transact(&original, Transaction {
            expected_revision: original.revision, expected_hash: original.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Edited synthetic notes"}])).unwrap(),
        }).unwrap_or_else(|error| panic!("unprotected {path} rejected: {error}"));
        let saved = save(&changed.document);
        assert_eq!(Package::open(saved.clone()).unwrap().part(path).unwrap(), payload);
        assert_eq!(open(&saved).deck.slides[0].notes, "Edited synthetic notes");
        let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
        assert_eq!(save(&restored.document), bytes);
        let duplicated = editing::slides(&original, original.revision, &[SlideOperation::Duplicate { slide_id: "slide-1".into(), id: Some("copy".into()) }]).unwrap();
        assert_eq!(Package::open(save(&duplicated.document)).unwrap().part(path).unwrap(), payload);
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn pr24_real_protection_blocks_native_edits_with_marker_locations() {
    let p = "http://schemas.openxmlformats.org/presentationml/2006/main";
    let ds = "http://www.w3.org/2000/09/xmldsig#";
    let enc = "http://www.w3.org/2001/04/xmlenc#";
    let mut cases = vec![
        ("_xmlsignatures/sig1.xml", "application/xml", b"<opaque/>".to_vec(), "_xmlsignatures/sig1.xml".to_owned()),
        ("EncryptionInfo", "application/octet-stream", vec![0xff], "EncryptionInfo".to_owned()),
        ("ppt/EncryptedPackage", "application/octet-stream", vec![0xff], "ppt/EncryptedPackage".to_owned()),
        ("customXml/vendor.xml", "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml", b"<unclosed>".to_vec(), "digital-signature-xmlsignature+xml".to_owned()),
        ("customXml/vendor.xml", "application/xml", format!("<p:modifyVerifier xmlns:p='{p}'/>").into_bytes(), "modifyVerifier".to_owned()),
        ("customXml/vendor.xml", "application/xml", format!("<ds:Signature xmlns:ds='{ds}'/>").into_bytes(), "Signature".to_owned()),
        ("customXml/vendor.xml", "application/xml", format!("<enc:EncryptedData xmlns:enc='{enc}'/>").into_bytes(), "EncryptedData".to_owned()),
    ];
    for (namespace, name) in [(p, "modifyVerifier"), (ds, "Signature"), (enc, "EncryptedData")] {
        let xml = format!("<?xml version='1.0' encoding='UTF-16'?><marker:{name} xmlns:marker='{namespace}'/>");
        for little_endian in [true, false] {
            for bom in [true, false] { cases.push(("customXml/vendor.xml", "application/xml", pr24_utf16(&xml, little_endian, bom), name.to_owned())); }
        }
    }
    for (path, kind, payload, marker) in cases {
        let bytes = pr24_package(path, kind, payload);
        let original = open(&bytes);
        assert_eq!(save(&original), bytes);
        let error = document::transact(&original, Transaction {
            expected_revision: original.revision, expected_hash: original.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Must not commit"}])).unwrap(),
        }).err().unwrap_or_else(|| panic!("protected {path} allowed native editing")).to_string();
        assert!(error.contains("native editing") && error.contains(path) && error.contains(&marker), "{error}");
        assert_eq!(save(&original), bytes);
    }
    let path = "_rels/.rels";
    let package = Package::open(pr24_package("customXml/vendor.xml", "application/xml", b"<unclosed>".to_vec())).unwrap();
    let mut package = package;
    let xml = package.text(path).unwrap().replace("</Relationships>", "<Relationship Id='synthetic-signature' Type='http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin' Target='customXml/vendor.xml'/></Relationships>");
    package.replace_part(path, xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let original = open(&bytes);
    let error = document::transact(&original, Transaction {
        expected_revision: original.revision, expected_hash: original.hash.clone(),
        operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Must not commit"}])).unwrap(),
    }).err().unwrap().to_string();
    assert!(error.contains(path) && error.contains("synthetic-signature"), "{error}");
    assert_eq!(save(&original), bytes);
}

#[test]
fn pr24_modern_comment_protection_error_names_the_operation_and_part() {
    let label_path = "docMetadata/LabelInfo.xml";
    let mut parts = Package::open(modern_fixture()).unwrap().parts().clone();
    parts.insert(label_path.into(), b"<label/>".to_vec());
    let bytes = Package::from_parts(parts).unwrap().save().unwrap();
    let original = open(&bytes);
    let mut changed = original.deck.clone();
    changed.slides[0].review.as_mut().unwrap().modern_threads.as_mut().unwrap()[0].status = comments::modern::Status::Active;
    let error = document::transact(&original, Transaction {
        expected_revision: original.revision, expected_hash: original.hash.clone(),
        operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":changed}])).unwrap(),
    }).err().unwrap().to_string();
    assert!(error.contains("modern comment editing") && error.contains(label_path), "{error}");
    assert_eq!(save(&original), bytes);
}

#[test]
fn pr24_duplicate_content_type_declarations_cannot_hide_protection() {
    for fragment in [
        "<Override PartName='/ppt/slides/slide1.xml' ContentType='application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml'/>",
        "<Override PartName='/ppt/slides/slide1.xml' ContentType='application/xml'/>",
        "<Default Extension='xml' ContentType='application/xml'/>",
    ] {
        let mut package = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap();
        let xml = package.text("[Content_Types].xml").unwrap().replace("</Types>", &format!("{fragment}</Types>"));
        package.replace_part("[Content_Types].xml", xml.into_bytes()).unwrap();
        let bytes = package.save().unwrap();
        let original = open(&bytes);
        let error = document::transact(&original, Transaction {
            expected_revision: original.revision, expected_hash: original.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Must not commit"}])).unwrap(),
        }).err().unwrap_or_else(|| panic!("duplicate OPC type allowed native editing")).to_string();
        assert!(error.contains("[Content_Types].xml") && error.contains("duplicate"), "{error}");
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn pr24_optional_xml_beyond_scan_limits_stays_opaque() {
    for (path, kind, root) in [
        ("customXml/vendor.xml", "application/xml", "data"),
        ("ppt/media/vendor.svg", "image/svg+xml", "svg"),
    ] {
        let namespace = if root == "svg" { "http://www.w3.org/2000/svg" } else { "urn:synthetic:vendor" };
        let start = format!("<{root} xmlns='{namespace}'>");
        let end = format!("</{root}>");
        let cases = [
            ("size", format!("{start}{}{end}", " ".repeat(4 * 1024 * 1024)).into_bytes()),
            ("node", format!("{start}{}{end}", "<node/>".repeat(100_001)).into_bytes()),
            ("depth", format!("{start}{}{}{end}", "<node>".repeat(65), "</node>".repeat(65)).into_bytes()),
            ("DTD", format!("<!DOCTYPE {root} [<!ENTITY value 'synthetic'>]>{start}&value;{end}").into_bytes()),
            ("external DTD", format!("<!DOCTYPE {root} SYSTEM 'https://example.invalid/never-fetch.dtd'>{start}{end}").into_bytes()),
        ];
        for (reason, payload) in cases {
            let bytes = pr24_package(path, kind, payload.clone());
            let original = open(&bytes);
            assert_eq!(save(&original), bytes);
            let changed = document::transact(&original, Transaction {
                expected_revision: original.revision, expected_hash: original.hash.clone(),
                operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Edited synthetic notes"}])).unwrap(),
            }).unwrap_or_else(|error| panic!("optional {path} with {reason} rejected: {error}"));
            let saved = save(&changed.document);
            assert_eq!(Package::open(saved.clone()).unwrap().part(path).unwrap(), payload);
            assert_eq!(open(&saved).deck.slides[0].notes, "Edited synthetic notes");
            let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
            assert_eq!(save(&restored.document), bytes);
            assert!(fields::refresh_native(bytes.clone(), "2026-10-11").is_err(), "strict field refresh must still reject {reason}");
            assert_eq!(save(&original), bytes);
        }
    }
}

#[test]
fn pr24_protection_scan_does_not_resolve_unrelated_relationship_targets() {
    use aislide_core::editing::{self, SlideOperation};
    let path = "docProps/_rels/vendor.xml.rels";
    let ns = "http://schemas.openxmlformats.org/package/2006/relationships";
    for target in ["attachments/my%20file.bin", "mailto:synthetic@example.invalid"] {
        let payload = format!("<Relationships xmlns='{ns}'><Relationship Id='vendor-link' Type='urn:synthetic:attachment' Target='{target}'/></Relationships>").into_bytes();
        let bytes = pr24_package(path, "application/vnd.openxmlformats-package.relationships+xml", payload.clone());
        let original = open(&bytes);
        let changed = document::transact(&original, Transaction {
            expected_revision: original.revision, expected_hash: original.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Edited synthetic notes"}])).unwrap(),
        }).unwrap_or_else(|error| panic!("opaque relationship target {target} rejected: {error}"));
        assert_eq!(Package::open(save(&changed.document)).unwrap().part(path).unwrap(), payload);
        let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
        assert_eq!(save(&restored.document), bytes);
        let copied = editing::slides(&original, original.revision, &[SlideOperation::Duplicate { slide_id: "slide-1".into(), id: Some("copy".into()) }]).unwrap();
        assert_eq!(Package::open(save(&copied.document)).unwrap().part(path).unwrap(), payload);

        let signed = String::from_utf8(payload).unwrap().replace("urn:synthetic:attachment", &format!("{ns}/digital-signature/origin"));
        let signed_bytes = pr24_package(path, "application/vnd.openxmlformats-package.relationships+xml", signed.into_bytes());
        let guarded = open(&signed_bytes);
        let error = document::transact(&guarded, Transaction {
            expected_revision: guarded.revision, expected_hash: guarded.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Must not commit"}])).unwrap(),
        }).err().unwrap().to_string();
        assert!(error.contains(path) && error.contains("signed package relationship") && error.contains("vendor-link"), "{error}");
        assert_eq!(save(&guarded), signed_bytes);
    }
}

#[test]
fn pr24_unscannable_optional_xml_does_not_hide_declared_protection() {
    let path = "customXml/vendor.xml";
    for payload in [
        format!("<data>{}</data>", " ".repeat(4 * 1024 * 1024)).into_bytes(),
        b"<!DOCTYPE data [<!ENTITY value 'synthetic'>]><data>&value;</data>".to_vec(),
    ] {
        let bytes = pr24_package(path, "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml", payload);
        let original = open(&bytes);
        let error = document::transact(&original, Transaction {
            expected_revision: original.revision, expected_hash: original.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Must not commit"}])).unwrap(),
        }).err().unwrap().to_string();
        assert!(error.contains(path) && error.contains("protected content type"), "{error}");
        assert_eq!(save(&original), bytes);
    }
    let mut package = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap();
    let xml = package.text("ppt/presentation.xml").unwrap().replace("</p:presentation>", &format!("<p:extLst>{}{}</p:extLst></p:presentation>", "<p:ext>".repeat(65), "</p:ext>".repeat(65)));
    package.replace_part("ppt/presentation.xml", xml.into_bytes()).unwrap();
    let error = document::open_presentation("guarded".into(), package.save().unwrap()).err().unwrap().to_string();
    assert!(error.contains("XML depth"), "{error}");
}

#[test]
fn signed_and_labelled_packages_refuse_clean_copy_and_field_refresh() {
    use review::InspectionCategory::*;
    for path in ["_xmlsignatures/sig1.xml", "docMetadata/LabelInfo.xml"] {
        let mut parts = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap().parts().clone();
        parts.insert(path.into(), b"<sentinel xmlns='urn:synthetic-protection'/>".to_vec());
        let bytes = Package::from_parts(parts).unwrap().save().unwrap(); let original = open(&bytes);
        assert!(review::export_clean_copy(&original, &clean_options(&[Comments, Notes, CustomXml, Definition])).is_err());
        assert!(fields::refresh_native(bytes.clone(), "2026-09-17").is_err());
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn native_field_refresh_changes_only_supported_caches() {
    let mut value = serde_json::to_value(deck()).unwrap();
    value["slides"][0]["elements"][0]["text"] = json!("9 unknown");
    value["slides"][0]["elements"][0]["format"] = json!({"paragraphs":[{"runs":[
        {"text":"9","field":{"id":"{00000000-0000-0000-0000-000000000001}","kind":"slidenum"}},
        {"text":" unknown","field":{"id":"{00000000-0000-0000-0000-000000000002}","kind":"vendor-kind"}}
    ]}]});
    let bytes = pptx::export_pptx(&serde_json::from_value(value).unwrap()).unwrap();
    let old = Package::open(bytes.clone()).unwrap();
    let refreshed = fields::refresh_native(bytes, "2026-09-17").unwrap(); let opened = open(&refreshed);
    assert_eq!(serde_json::to_value(&opened.deck.slides[0].elements[0]).unwrap()["text"], "1 unknown");
    let package = Package::open(refreshed.clone()).unwrap();
    for (path, data) in old.parts().iter().filter(|(path, _)| path.as_str() != "ppt/slides/slide1.xml") { assert_eq!(package.part(path).unwrap(), data); }
    assert!(package.text("ppt/slides/slide1.xml").unwrap().contains("vendor-kind"));
    assert_eq!(fields::refresh_native(refreshed.clone(), "2026-09-17").unwrap(), refreshed);
}

#[test]
fn removing_source_bound_hidden_content_requires_definition_selection() {
    use review::InspectionCategory::*;
    let source = sourced(); let mut value = serde_json::to_value(&source.deck).unwrap();
    value["slides"][0]["elements"][0]["visual"] = json!({"hidden":true});
    let source = transact(&source, serde_json::from_value(value).unwrap()); let source = open(&save(&source));
    let snapshot = serde_json::to_vec(&source).unwrap();
    assert!(review::export_clean_copy(&source, &clean_options(&[Invisible])).is_err());
    let cleaned = review::export_clean_copy(&source, &clean_options(&[Invisible, Definition])).unwrap();
    assert!(cleaned.document.sources.is_empty()); assert!(cleaned.document.bindings.is_empty());
    assert!(cleaned.document.deck.slides[0].elements.iter().all(|element| element.bounds().0 != "title"));
    assert_eq!(serde_json::to_vec(&source).unwrap(), snapshot);
}

#[test]
fn foreign_comment_extensions_survive_and_native_identity_cannot_be_reassigned() {
    let deck = comments::add(&deck(), "slide-1", comment("first")).unwrap();
    let mut package = Package::open(pptx::export_pptx(&deck).unwrap()).unwrap();
    let path = package.parts().keys().find(|path| path.starts_with("ppt/comments/")).unwrap().clone();
    let sentinel = "<p:ext uri=\"urn:vendor:retain\"><v:state xmlns:v=\"urn:vendor\" value=\"retained\"/></p:ext>";
    let xml = package.text(&path).unwrap().replace("</p:extLst>", &format!("{sentinel}</p:extLst>"));
    package.replace_part(&path, xml.into_bytes()).unwrap(); let original = open(&package.save().unwrap());
    let changed = comments::resolve(&original.deck, "slide-1", "first", true).unwrap();
    let changed = transact(&original, changed);
    assert!(Package::open(save(&changed)).unwrap().text(&path).unwrap().contains(sentinel));
    let mut invalid = original.deck.clone(); invalid.slides[0].review.as_mut().unwrap().comments[0].native_index = Some(9999);
    assert!(document::transact(&original, Transaction { expected_revision: original.revision, expected_hash: original.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":invalid}])).unwrap() }).is_err());
    assert!(comments::validate_timestamp("2026-09-17T+1:15:00Z").is_err());
}

#[test]
fn field_refresh_follows_slide_order_and_validates_duplicate_ids() {
    let mut value = serde_json::to_value(deck()).unwrap();
    value["slides"][0]["elements"][0]["text"] = json!("9 1/1/2000");
    value["slides"][0]["elements"][0]["format"] = json!({"paragraphs":[{"runs":[
        {"text":"9","field":{"id":"{00000000-0000-0000-0000-000000000001}","kind":"slidenum"}}, {"text":" "},
        {"text":"1/1/2000","field":{"id":"{00000000-0000-0000-0000-000000000002}","kind":"datetime1"}}
    ]}]});
    let mut first = value["slides"][0].clone(); first["id"] = json!("copy"); value["slides"].as_array_mut().unwrap().insert(0, first);
    let refreshed = fields::refresh(&serde_json::from_value(value.clone()).unwrap(), "2024-02-29").unwrap();
    let result = serde_json::to_value(&refreshed).unwrap();
    assert_eq!(result["slides"][0]["elements"][0]["text"], "1 2/29/2024");
    assert_eq!(result["slides"][1]["elements"][0]["text"], "2 2/29/2024");
    value["slides"][0]["elements"][0]["format"]["paragraphs"][0]["runs"][2]["field"]["id"] = json!("00000000-0000-0000-0000-000000000001");
    assert!(serde_json::from_value::<Deck>(value).is_err());
}

#[test]
fn adding_field_to_opened_native_presentation_emits_real_field() {
    let original = open(&pptx::export_pptx(&deck()).unwrap());
    let mut next = original.deck.clone();
    let mut value = serde_json::to_value(&next.slides[0].elements[0]).unwrap();
    value["text"] = json!("Page 1");
    value["format"]["paragraphs"] = json!([{"runs":[{"text":"Page "},{"text":"1","field":{"id":"{00112233-4455-6677-8899-aabbccddeeff}","kind":"slidenum"}}]}]);
    next.slides[0].elements[0] = serde_json::from_value(value).unwrap();
    let updated = transact(&original, next); let bytes = save(&updated);
    assert!(fields::has_fields(&open(&bytes).deck.slides[0].elements[0]));
    let package = Package::open(bytes).unwrap();
    let parsed = roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert_eq!(parsed.descendants().filter(|node| node.tag_name().name() == "fld").count(), 1);
}

#[test]
fn duplicate_display_names_do_not_merge_native_author_identities() {
    let deck = comments::add(&deck(), "slide-1", comment("first")).unwrap();
    let mut package = Package::open(pptx::export_pptx(&deck).unwrap()).unwrap();
    let authors = package.parts().keys().find(|path| path.starts_with("ppt/aislide-commentAuthors")).unwrap().clone();
    let comments_path = package.parts().keys().find(|path| path.starts_with("ppt/comments/")).unwrap().clone();
    let xml = package.text(&authors).unwrap().replace("</p:cmAuthorLst>", "<p:cmAuthor id=\"7\" name=\"Synthetic local reviewer\" initials=\"SL\" lastIdx=\"1\" clrIdx=\"7\"/></p:cmAuthorLst>");
    package.replace_part(&authors, xml.into_bytes()).unwrap();
    let xml = package.text(&comments_path).unwrap().replace("authorId=\"0\"", "authorId=\"7\"");
    package.replace_part(&comments_path, xml.into_bytes()).unwrap();
    let original = open(&package.save().unwrap());
    let next = comments::resolve(&original.deck, "slide-1", "first", true).unwrap();
    let reopened = open(&save(&transact(&original, next)));
    assert_eq!(reopened.deck.slides[0].review.as_ref().unwrap().comments[0].native_author_id, Some(7));
}

#[test]
fn master_field_operation_materializes_unique_linked_placeholders_and_keeps_rich_content() {
    let mut source = deck(); source.design = Some(aislide_core::design::Design::default());
    source.slides[0].layout_id = Some("blank".into());
    let mut second = source.slides[0].clone(); second.id = "slide-2".into(); source.slides.push(second);
    let source = serde_json::to_value(source).unwrap();
    let updated = aislide_core::execute_request(json!({"op":"set_design_field","deck":source,"field":{"master_id":"master-1","kind":"slide_number","reference_date":"2026-09-18"}})).unwrap();
    let updated: Deck = serde_json::from_value(updated).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    for (index, slide) in updated.slides.iter().enumerate() {
        let field = serde_json::to_value(slide.elements.iter().find(|element| fields::has_fields(element)).unwrap()).unwrap();
        assert_eq!(field["text"], (index + 1).to_string());
        assert_eq!(field["format"]["placeholder"]["kind"], "slide_number");
        assert!(ids.insert(field["format"]["paragraphs"][0]["runs"][0]["field"]["id"].as_str().unwrap().to_owned()));
    }
    let original = open(&pptx::export_pptx(&updated).unwrap());
    let refreshed = fields::refresh(&original.deck, "2026-09-19").unwrap();
    let design = refreshed.design.clone().unwrap();
    let reapplied = aislide_core::design::update_design(refreshed.clone(), design).unwrap();
    assert_eq!(serde_json::to_value(&refreshed.slides).unwrap(), serde_json::to_value(&reapplied.slides).unwrap());
    assert_eq!(open(&save(&transact(&original, reapplied))).deck.slides.len(), 2);
    let mut current = original;
    for (kind, text, date) in [("footer", "First footer", "2026-09-18"), ("footer", "Updated footer", "2026-09-18"), ("date", "", "2026-09-18"), ("date", "", "2026-09-19")] {
        let next = aislide_core::execute_request(json!({"op":"set_design_field","deck":current.deck,"field":{"master_id":current.deck.design.as_ref().unwrap().masters[0].id,"kind":kind,"reference_date":date,"text":text}})).unwrap();
        let next: Deck = serde_json::from_value(next).unwrap();
        let expected = if kind == "date" { if date.ends_with("19") { "9/19/2026" } else { "9/18/2026" } } else { text };
        for slide in &next.slides {
            assert!(slide.elements.iter().any(|element| serde_json::to_value(element).unwrap()["text"] == expected));
        }
        current = open(&save(&transact(&current, next)));
    }
}

#[test]
fn static_field_projection_uses_current_page_order_without_mutating_caches() {
    let mut source = deck(); source.design = Some(aislide_core::design::Design::default());
    let source = aislide_core::execute_request(json!({"op":"set_design_field","deck":source,"field":{"master_id":"master-1","kind":"slide_number","reference_date":"2026-09-18"}})).unwrap();
    let mut source: Deck = serde_json::from_value(source).unwrap();
    let mut second = source.slides[0].clone(); second.id = "second".into(); source.slides.insert(0, second);
    let before = serde_json::to_value(&source).unwrap();
    let expected = fields::refresh(&source, "2026-09-18").unwrap();
    let actual_svg = aislide_core::render::render_slide_svg(&source, 1, false).unwrap().svg;
    let expected_svg = aislide_core::render::render_slide_svg(&expected, 1, false).unwrap().svg;
    assert_eq!(actual_svg, expected_svg);
    assert_eq!(serde_json::to_value(&source).unwrap(), before);
}

#[test]
fn pr14_protection_element_names_outside_elements_do_not_block_native_edits() {
    let p = "http://schemas.openxmlformats.org/presentationml/2006/main";
    let all = "Signature EncryptedData modifyVerifier";
    // The three names appear, but never as an element of a protection namespace: comment, text, attribute, other namespaces.
    let xmls = [
        format!("<data><!-- {all} --></data>"),
        format!("<data>{all}</data>"),
        format!("<data note='{all}'/>"),
        format!("<data xmlns='urn:synthetic:vendor'><Signature/><EncryptedData/><modifyVerifier/></data>"),
        format!("<v:Signature xmlns:v='urn:synthetic:vendor'><v:EncryptedData/></v:Signature>"),
        // Same local name, but not the presentation namespace; the real element is {p}modifyVerifier.
        format!("<modifyVerifier xmlns='urn:synthetic:not-{p}'/>"),
        format!("<data xmlns:p='{p}'><p:modifyVerifierLike/><p:Signatures/></data>"),
    ];
    let mut cases: Vec<(String, Vec<u8>)> = xmls.iter().map(|xml| (xml.clone(), xml.clone().into_bytes())).collect();
    for xml in &xmls {
        let declared = format!("<?xml version='1.0' encoding='UTF-16'?>{xml}");
        for little_endian in [true, false] {
            for bom in [true, false] { cases.push((format!("{xml} as UTF-16 {}{}", if little_endian { "LE" } else { "BE" }, if bom { " with BOM" } else { "" }), pr24_utf16(&declared, little_endian, bom))); }
        }
    }
    for (name, payload) in cases {
        let bytes = pr24_package("customXml/vendor.xml", "application/xml", payload.clone());
        let original = open(&bytes);
        assert_eq!(save(&original), bytes, "{name}");
        let changed = document::transact(&original, Transaction {
            expected_revision: original.revision, expected_hash: original.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Edited synthetic notes"}])).unwrap(),
        }).unwrap_or_else(|error| panic!("{name}: rejected as protected: {error}"));
        let saved = save(&changed.document);
        assert_eq!(Package::open(saved.clone()).unwrap().part("customXml/vendor.xml").unwrap(), payload, "{name}");
        assert_eq!(open(&saved).deck.slides[0].notes, "Edited synthetic notes", "{name}");
    }
}

#[test]
fn pr14_real_markers_block_native_edits_in_every_namespace_form_and_encoding() {
    let p = "http://schemas.openxmlformats.org/presentationml/2006/main";
    let ds = "http://www.w3.org/2000/09/xmldsig#";
    let enc = "http://www.w3.org/2001/04/xmlenc#";
    let mut cases: Vec<(String, String, String)> = Vec::new();
    for (namespace, name) in [(p, "modifyVerifier"), (ds, "Signature"), (enc, "EncryptedData")] {
        for xml in [
            // Default namespace, prefix, nested below other elements, and next to comments that mention all three names.
            format!("<{name} xmlns='{namespace}'/>"),
            format!("<m:{name} xmlns:m='{namespace}'/>"),
            format!("<data><inner><m:{name} xmlns:m='{namespace}'/></inner></data>"),
            format!("<data><!-- Signature EncryptedData modifyVerifier --><m:{name} xmlns:m='{namespace}'/></data>"),
            format!("<data xmlns='{namespace}'><{name}/></data>"),
        ] { cases.push((xml.clone(), xml, name.to_owned())); }
    }
    let mut encoded: Vec<(String, Vec<u8>, String)> = cases.iter().map(|(label, xml, name)| (label.clone(), xml.clone().into_bytes(), name.clone())).collect();
    for (label, xml, name) in &cases {
        let declared = format!("<?xml version='1.0' encoding='UTF-16'?>{xml}");
        for little_endian in [true, false] {
            for bom in [true, false] { encoded.push((format!("{label} as UTF-16 {}{}", if little_endian { "LE" } else { "BE" }, if bom { " with BOM" } else { "" }), pr24_utf16(&declared, little_endian, bom), name.clone())); }
        }
    }
    for (label, payload, marker) in encoded {
        let bytes = pr24_package("customXml/vendor.xml", "application/xml", payload);
        let original = open(&bytes);
        let error = document::transact(&original, Transaction {
            expected_revision: original.revision, expected_hash: original.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Must not commit"}])).unwrap(),
        }).err().unwrap_or_else(|| panic!("{label}: protected marker allowed native editing")).to_string();
        assert!(error.contains("native editing") && error.contains("customXml/vendor.xml") && error.contains(&marker), "{label}: {error}");
        assert_eq!(save(&original), bytes, "{label}");
    }
}

#[test]
fn pr14_strict_operations_still_inspect_xml_without_protection_element_names() {
    // Only the label-preserving native scan may skip an XML part by element name; strict operations also look for classification labels.
    for namespace in ["http://schemas.microsoft.com/office/2020/mipLabelMetadata", "urn:synthetic:sensitivitylabel"] {
        let mut parts = Package::open(pptx::export_pptx(&deck()).unwrap()).unwrap().parts().clone();
        parts.insert("docProps/core.xml".into(), format!("<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\"><label:protected xmlns:label=\"{namespace}\"/></cp:coreProperties>").into_bytes());
        let bytes = Package::from_parts(parts).unwrap().save().unwrap();
        let original = open(&bytes);
        // Label-preserving native edits keep the label and succeed.
        let edited = document::transact(&original, Transaction {
            expected_revision: original.revision, expected_hash: original.hash.clone(),
            operations: serde_json::from_value(json!([{"op":"replace","path":"/deck/slides/0/notes","value":"Edited synthetic notes"}])).unwrap(),
        }).unwrap_or_else(|error| panic!("{namespace}: native edit rejected: {error}"));
        assert!(Package::open(save(&edited.document)).unwrap().text("docProps/core.xml").unwrap().contains(namespace));
        // Strict operations still refuse it.
        let options = review::CleanCopyOptions { new_document_id: "clean".into(), categories: [review::InspectionCategory::Notes].into_iter().collect(), confirmed: true };
        let error = review::export_clean_copy(&original, &options).err().unwrap_or_else(|| panic!("{namespace}: clean copy accepted a label")).to_string();
        assert!(error.contains("protected") || error.contains("label"), "{namespace}: {error}");
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn issue105_clean_copy_detaches_stale_part_specs_and_custom_xml_removes_provenance() {
    use review::InspectionCategory::*;
    let created = aislide_core::execute_request(json!({"op":"create_presentation","id":"issue105","title":"Clean provenance","setup":{"design_preset":"none"}})).unwrap();
    let part_one = json!({"version":1,"preset":"list/icon-rows","title":"旧い見出し（合成）","data":{"kind":"icon_rows","rows":[
        {"label":"旧ラベル1","detail":"連絡先 legacy-owner@example.com（合成）"},
        {"label":"旧ラベル2","detail":"補足"}
    ]},"layout":{"x":64,"y":120,"width":1152,"height":240,"show_title":true}});
    let part_two = json!({"version":1,"preset":"list/icon-rows","title":"健全な見出し（合成）","data":{"kind":"icon_rows","rows":[
        {"label":"健全ラベル1","detail":"残す説明"},
        {"label":"健全ラベル2","detail":"残す補足"}
    ]},"layout":{"x":64,"y":380,"width":1152,"height":240,"show_title":true}});
    let with_one = aislide_core::execute_request(json!({"op":"insert_part","document":created,"expected_revision":0,"slide_id":"slide-1","id":"stale-part","spec":part_one})).unwrap();
    let with_two = aislide_core::execute_request(json!({"op":"insert_part","document":with_one["document"],"expected_revision":1,"slide_id":"slide-1","id":"healthy-part","spec":part_two})).unwrap();
    let group_children = with_two["document"]["deck"]["slides"][0]["elements"][0]["children"].as_array().unwrap();
    let heading_id = group_children[0]["id"].as_str().unwrap().to_owned();
    let row_id = group_children.iter().find(|child| child["text"].as_str().is_some_and(|t| t.contains("legacy-owner@example.com"))).unwrap()["id"].as_str().unwrap().to_owned();
    let edited_heading = aislide_core::execute_request(json!({"op":"replace_text_content","document":with_two["document"],"expected_revision":2,"slide_id":"slide-1","id":heading_id,"text":"新しい見出し（合成）"})).unwrap();
    let edited_row = aislide_core::execute_request(json!({"op":"replace_text_content","document":edited_heading["document"],"expected_revision":3,"slide_id":"slide-1","id":row_id,"text":"新ラベル1\n差し替えた説明"})).unwrap();
    let with_notes = aislide_core::execute_request(json!({"op":"transaction","document":edited_row["document"],"transaction":{
        "expected_revision":4,"expected_hash":edited_row["document"]["hash"],
        "operations":[{"op":"replace","path":"/deck/slides/0/notes","value":"合成ノート"}]
    }})).unwrap();
    let working: Document = serde_json::from_value(with_notes["document"].clone()).unwrap();

    let before = review::inspect_document(&working).unwrap();
    let before_json = serde_json::to_string(&before).unwrap();
    assert!(!before_json.contains("旧い見出し") && !before_json.contains("legacy-owner@example.com"), "inspection never leaks content");
    let definition = before.findings.iter().find(|finding| finding.category == Definition).unwrap();
    assert!(definition.aislide_provenance);
    assert_eq!((definition.managed_parts, definition.stale_parts), (2, 1));
    assert_eq!(before.findings.iter().filter(|finding| finding.preselected).map(|finding| finding.category).collect::<Vec<_>>(), [Definition]);
    assert!(before.candidates.iter().any(|candidate| candidate.rule == "email_candidate" && candidate.surface == "part_metadata"), "{before:?}");

    // Selecting custom_xml removes AISlide provenance completely; neither stale nor healthy part specs remain in the archive.
    let no_custom = review::export_clean_copy(&working, &review::CleanCopyOptions {
        new_document_id: "issue105-no-custom".into(), categories: [CustomXml].into_iter().collect(), confirmed: true,
    }).unwrap();
    assert!(no_custom.warnings.iter().any(|warning| warning.contains("AISlide provenance metadata was removed") && warning.contains("update_part")), "{:?}", no_custom.warnings);
    let archive = Package::open(no_custom.bytes.clone()).unwrap();
    assert!(!archive.parts().keys().any(|name| name.starts_with("customXml/")), "{:?}", archive.parts().keys());
    for (_, bytes) in archive.parts() {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("旧い見出し") && !text.contains("legacy-owner@example.com"));
    }
    assert!(archive.text("ppt/slides/slide1.xml").unwrap().contains("新しい見出し（合成）"));
    assert!(no_custom.document.parts.is_empty());
    let left = no_custom.inspection.findings.iter().find(|finding| finding.category == Definition).unwrap();
    assert_eq!((left.count, left.aislide_provenance, left.managed_parts, left.stale_parts), (0, false, 0, 0));
    assert!(no_custom.inspection.candidates.is_empty(), "{:?}", no_custom.inspection.candidates);
    // Visible slide elements remain editable as native elements even after provenance removal.
    let reopened = serde_json::to_value(&no_custom.document).unwrap();
    let native_text_id = reopened["deck"]["slides"][0]["elements"][0]["children"][0]["id"].as_str().unwrap().to_owned();
    assert!(aislide_core::execute_request(json!({"op":"replace_text_content","document":reopened,"expected_revision":0,"slide_id":reopened["deck"]["slides"][0]["id"],"id":native_text_id,"text":"さらに編集した見出し"})).is_ok());

    // Even when custom_xml is NOT selected, stale part specs are detached while healthy managed parts remain regenerable.
    let notes_only = review::export_clean_copy(&working, &review::CleanCopyOptions {
        new_document_id: "issue105-notes-only".into(), categories: [Notes].into_iter().collect(), confirmed: true,
    }).unwrap();
    assert!(notes_only.warnings.iter().any(|warning| warning.contains("1 stale managed part")), "{:?}", notes_only.warnings);
    assert_eq!(notes_only.document.parts.len(), 1);
    assert_eq!(notes_only.document.parts[0].element_id, "healthy-part");
    assert!(!notes_only.document.parts[0].stale);
    let kept_archive = Package::open(notes_only.bytes.clone()).unwrap();
    for (_, bytes) in kept_archive.parts() {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("旧い見出し") && !text.contains("legacy-owner@example.com"), "stale spec text must not survive in clean copy");
    }
    let kept = notes_only.inspection.findings.iter().find(|finding| finding.category == Definition).unwrap();
    assert_eq!((kept.aislide_provenance, kept.managed_parts, kept.stale_parts), (true, 1, 0));
    let mut updated_healthy = part_two;
    updated_healthy["title"] = json!("更新した健全な見出し");
    assert!(aislide_core::execute_request(json!({"op":"update_part","document":notes_only.document,"expected_revision":0,"slide_id":"slide-1","id":"healthy-part","spec":updated_healthy})).is_ok());

    // Reopening a saved PPTX with a stale part and detaching it immediately drops `stale_parts` and `managed_parts` to 0 for that part.
    let reopened_working: Document = serde_json::from_value(
        aislide_core::execute_request(json!({"op":"open_presentation","id":"issue105-reopened","base64":STANDARD.encode(save(&working))})).unwrap()["document"].clone()
    ).unwrap();
    let detached = aislide_core::execute_request(json!({"op":"detach_part","document":reopened_working,"expected_revision":0,"slide_id":"slide-1","id":"stale-part"})).unwrap();
    let after_detach = review::inspect_document(&serde_json::from_value(detached["document"].clone()).unwrap()).unwrap();
    let after_detach = after_detach.findings.iter().find(|finding| finding.category == Definition).unwrap();
    assert_eq!((after_detach.managed_parts, after_detach.stale_parts), (1, 0), "{after_detach:?}");

    // Guided `summary` deck with a manually edited (stale) part: `definition.count >= 1` matches `aislide_provenance: true`,
    // and cleaning either `comments` or `custom_xml` strips the pre-edit `PartSpec` from `guided_record` as well.
    let guided_input = json!({
        "version":1,"profile_id":"technical-explainer","language":"ja","title":"要約デッキ","audience":"開発者","purpose":"点検の確認","governing_message":"合成データで確認する",
        "authoring":{"headline_style":"keyword","ledger_notes":"summary"},
        "evidence":[{"id":"E1","kind":"source","reference":"合成資料","statement":"合成の確認文"}],
        "slides":[{"id":"gs1","section":"構成","headline":"見出し","question":"残るか","parent_message":"governing","pattern_id":"native-part","sentence_form":"explanation","parallel_basis":"項目","transition":"終わり",
            "support":[{"clause":"見出し","body_paths":["/data/rows/0/detail"],"evidence_ids":["E1"]}],
            "part":{"version":1,"preset":"list/icon-rows","title":"誘導の見出し","subtitle":"旧サブタイトル","data":{"kind":"icon_rows","rows":[
                {"label":"行A","detail":"説明A"},{"label":"行B","detail":"説明B"}]}}}]
    });
    let guided_created = aislide_core::execute_request(json!({"op":"create_guided_presentation","id":"issue105-guided","input":guided_input})).unwrap();
    let guided_text_id = guided_created["document"]["deck"]["slides"][0]["elements"].as_array().unwrap()
        .iter().find(|el| el["id"] == "guided-part-1").unwrap()["children"].as_array().unwrap()
        .iter().find(|el| el["text"] == "旧サブタイトル").unwrap()["id"].as_str().unwrap().to_owned();
    let guided_edited = aislide_core::execute_request(json!({"op":"replace_text_content","document":guided_created["document"],"expected_revision":guided_created["document"]["revision"],"slide_id":"gs1","id":guided_text_id,"text":"新サブタイトル"})).unwrap();
    let guided_doc: Document = serde_json::from_value(guided_edited["document"].clone()).unwrap();
    let guided_inspected = review::inspect_document(&guided_doc).unwrap();
    let guided = guided_inspected.findings.iter().find(|finding| finding.category == Definition).unwrap();
    assert!(guided.count >= 1 && guided.aislide_provenance && guided.stale_parts == 1, "{guided:?}");
    // The description of the part has the former subtitle too.
    assert!(serde_json::to_string(&guided_doc.deck.slides[0].review).unwrap().contains("旧サブタイトル"));
    for categories in [vec![Comments], vec![CustomXml], vec![Definition]] {
        let cleaned_guided = review::export_clean_copy(&guided_doc, &review::CleanCopyOptions {
            new_document_id: "issue105-guided-clean".into(), categories: categories.into_iter().collect(), confirmed: true,
        }).unwrap();
        assert!(cleaned_guided.warnings.iter().any(|warning| warning.contains("gs1/guided-part-1") && warning.contains("set_accessibility")), "{:?}", cleaned_guided.warnings);
        let zip = Package::open(cleaned_guided.bytes).unwrap();
        for (name, bytes) in zip.parts().iter().filter(|(name, _)| name.starts_with("customXml/") || name.starts_with("ppt/slides/")) {
            assert!(!String::from_utf8_lossy(bytes).contains("旧サブタイトル"), "pre-edit spec text leaked in {name}");
        }
    }
}

#[test]
fn issue115_clean_copy_custom_xml_only_preserves_classification_label_parts() {
    use review::InspectionCategory::*;
    let created = aislide_core::execute_request(json!({"op":"create_presentation","id":"issue115-lbl","title":"Labelled","setup":{"design_preset":"none"}})).unwrap();
    let with_refs = aislide_core::execute_request(json!({"op":"set_references","document":created,"expected_revision":0,"expected_hash":created["hash"],"options":{
        "placement":"appendix_only","title":"References","entries":[
            {"id":"ref-a","name":"Source A","url":"https://example.com/a","slide_ids":["slide-1"],"publish":true}
        ]
    }})).unwrap()["document"].clone();
    let exported = aislide_core::execute_request(json!({"op":"export_presentation","document":with_refs})).unwrap();
    let raw = STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap();
    let label_path = "docMetadata/LabelInfo.xml";
    let label_bytes = b"<clbl:labelList xmlns:clbl='http://schemas.microsoft.com/office/2020/mipLabelMetadata'><clbl:label id='{00112233-4455-6677-8899-aabbccddeeff}' enabled='1'/></clbl:labelList>";
    let mut parts = Package::open(raw).unwrap().parts().clone();
    parts.insert(label_path.into(), label_bytes.to_vec());
    let ct = String::from_utf8(parts.get("[Content_Types].xml").unwrap().clone()).unwrap()
        .replace("</Types>", "<Override PartName=\"/docMetadata/LabelInfo.xml\" ContentType=\"application/vnd.ms-office.classificationlabels+xml\"/></Types>");
    parts.insert("[Content_Types].xml".into(), ct.into_bytes());
    let rels = String::from_utf8(parts.get("_rels/.rels").unwrap().clone()).unwrap()
        .replace("</Relationships>", "<Relationship Id=\"rIdSyntheticLabel\" Type=\"http://schemas.microsoft.com/office/2020/02/relationships/classificationlabels\" Target=\"docMetadata/LabelInfo.xml\"/></Relationships>");
    parts.insert("_rels/.rels".into(), rels.into_bytes());
    let labelled_bytes = Package::from_parts(parts).unwrap().save().unwrap();
    let labelled_doc = open(&labelled_bytes);

    // custom_xml-only clean copy succeeds and preserves label parts intact while stripping AISlide provenance.
    let clean = review::export_clean_copy(&labelled_doc, &clean_options(&[CustomXml])).unwrap();
    let out_pkg = Package::open(clean.bytes).unwrap();
    assert_eq!(out_pkg.part(label_path).unwrap(), label_bytes);
    assert!(out_pkg.text("[Content_Types].xml").unwrap().contains("classificationlabels+xml"));
    assert!(out_pkg.text("_rels/.rels").unwrap().contains("rIdSyntheticLabel"));
    assert!(!out_pkg.parts().keys().any(|p| p.starts_with("customXml/")));
    assert!(clean.document.references.is_none());
    // So does the choice of its own metadata, which is what a copy to give away is without.
    let clean = review::export_clean_copy(&labelled_doc, &clean_options(&[Definition])).unwrap();
    assert_eq!(Package::open(clean.bytes).unwrap().part(label_path).unwrap(), label_bytes);

    // Selecting Notes on the same labelled package is still rejected.
    assert!(review::export_clean_copy(&labelled_doc, &clean_options(&[Notes])).is_err());
}
