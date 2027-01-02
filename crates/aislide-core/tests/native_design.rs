use aislide_core::{design::{Design, Master, SlideLayout}, document::{self, Document, Transaction}, editing, package::Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::collections::BTreeSet;

fn source() -> Document {
    let mut deck = editing::create_plain("topology".into(), "Topology".into()).unwrap().deck;
    deck.design = Some(Design::default());
    document::create("topology".into(), deck, vec![], vec![], None).unwrap()
}

fn save(document: &Document) -> Vec<u8> {
    STANDARD.decode(document::export_presentation(document).unwrap()["base64"].as_str().unwrap()).unwrap()
}

fn open(bytes: Vec<u8>) -> Document {
    serde_json::from_value(document::open_presentation("topology".into(), bytes).unwrap()["document"].clone()).unwrap()
}

fn change(document: &Document, deck: aislide_core::model::Deck) -> document::TransactionResult {
    document::transact(document, Transaction { expected_revision: document.revision, expected_hash: document.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":deck}])).unwrap() }).unwrap()
}

#[test]
fn issue32_incomplete_and_extension_color_maps_warn_in_native_and_template_diagnostics_without_rewriting_source() {
    const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
    for master in [false, true] {
        let mut package = Package::open(save(&source())).unwrap();
        let path = if master {"ppt/slideMasters/slideMaster1.xml"} else {"ppt/slideLayouts/slideLayout1.xml"};
        let mut xml = package.text(path).unwrap().to_owned();
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        let (range, replacement) = if master {
            let value = parsed.descendants().find(|node| node.has_tag_name((P, "clrMap"))).unwrap().attribute_node("bg1").unwrap();
            (value.range(), String::new())
        } else {
            let end = parsed.descendants().find(|node| node.has_tag_name((P, "cSld"))).unwrap().range().end;
            let range = parsed.descendants().find(|node| node.has_tag_name((P, "clrMapOvr"))).map(|node| node.range()).unwrap_or(end..end);
            (range, issue32_ovr_tag("dk1", "lt1")[9..].replace("/>", &format!("><a:extLst xmlns:a=\"{A}\"/></a:overrideClrMapping>")))
        };
        xml.replace_range(range, &replacement);
        package.replace_part(path, xml.into_bytes()).unwrap();
        let bytes = package.save().unwrap();
        let document = open(bytes.clone());
        assert_eq!(save(&document), bytes);
        for document in [document, {
            let mut template = Package::open(bytes.clone()).unwrap();
            let types = template.text("[Content_Types].xml").unwrap().replace(
                "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
                "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml");
            template.replace_part("[Content_Types].xml", types.into_bytes()).unwrap();
            aislide_core::templates::load_potx("color-template".into(), template.save().unwrap()).unwrap()
        }] {
            let preview = aislide_core::execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
            let warnings: Vec<_> = preview["warnings"].as_array().unwrap().iter().filter(|warning| warning["code"] == "NATIVE_COLOR_MAPPING_UNSUPPORTED").collect();
            assert!(!warnings.is_empty(), "{master}: missing custom color-map warning");
            assert!(warnings.iter().any(|warning| warning["message"].as_str().unwrap().contains(path)));
            let preflight = aislide_core::execute_request(json!({"op":"preflight_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
            assert!(preflight["findings"].as_array().unwrap().iter().any(|finding| finding["code"] == "NATIVE_COLOR_MAPPING_UNSUPPORTED" && finding["severity"] == "warning"));
        }
    }
}

fn issue32_ovr(b: &str, t: &str) -> String { format!("<a:overrideClrMapping xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" bg1=\"{b}\" tx1=\"{t}\" bg2=\"dk2\" tx2=\"lt2\" accent1=\"accent2\" accent2=\"accent1\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>") }
fn issue32_ovr_tag(b: &str, t: &str) -> String { format!("</p:cSld><p:clrMapOvr xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">{}</p:clrMapOvr>", issue32_ovr(b, t)) }
fn issue32_rep(p: &mut Package, k: &str, pairs: &[(&str, &str)]) { let mut s = p.text(k).unwrap().to_owned(); for (a, b) in pairs { s = s.replace(a, b); } p.replace_part(k, s.into_bytes()).unwrap(); }
fn issue32_fail(d: &Document, v: aislide_core::model::Deck) -> String { document::transact(d, Transaction { expected_revision: d.revision, expected_hash: d.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":v}])).unwrap() }).err().unwrap().to_string() }
fn issue32_fixture() -> (Document, Vec<u8>, Vec<u8>) {
    let (el, base) = (|v| serde_json::from_value(v).unwrap(), source()); let mut d0 = base.deck.clone();
    let txt = |id, c| el(json!({"type":"text","id":id,"x":80,"y":80,"width":400,"height":60,"text":"T","font_size":24,"color":c,"bold":false}));
    d0.design.as_mut().unwrap().layouts[0].elements = vec![txt("t1", "@dk1"), el(json!({"type":"shape","id":"s1","x":80,"y":240,"width":240,"height":90,"preset":"roundRect","fill":"@lt2","stroke":"@dk2","stroke_width":2,"rotation":0,"text":"T","font_size":20,"color":"@dk1","bold":true})), el(json!({"type":"table","id":"g1","x":80,"y":360,"width":500,"height":160,"rows":[["H","V"],["I","42"]],"font_size":18,"format":{"cells":[{"row":1,"column":0,"style":{"fill":"@lt1","text_style":{"color":"@dk1"}}}]}}))];
    d0.slides[0].inherit_background = false; d0.slides[0].notes = "N0".into(); d0.slides[0].elements = vec![txt("sc", "@dk1")];
    let mut pkg = Package::open(save(&change(&base, d0).document)).unwrap();
    issue32_rep(&mut pkg, "ppt/notesMasters/notesMaster1.xml", &[("bg1=\"lt1\" tx1=\"dk1\"", "bg1=\"dk1\" tx1=\"lt1\""), ("accent1=\"accent1\" accent2=\"accent2\"", "accent1=\"accent2\" accent2=\"accent1\"")]);
    issue32_rep(&mut pkg, "ppt/notesSlides/notesSlide1.xml", &[("srgbClr val=\"202525\"", "schemeClr val=\"tx1\"")]);
    issue32_rep(&mut pkg, "ppt/slideMasters/slideMaster1.xml", &[("val=\"lt1\"", "val=\"bg1\"")]);
    issue32_rep(&mut pkg, "ppt/slideLayouts/slideLayout1.xml", &[("val=\"dk1\"", "val=\"tx1\""), ("val=\"lt1\"", "val=\"bg1\""), ("val=\"lt2\"", "val=\"bg2\""), ("val=\"dk2\"", "val=\"tx2\""), ("</p:cSld>", &issue32_ovr_tag("dk1", "lt1"))]);
    issue32_rep(&mut pkg, "ppt/slides/slide1.xml", &[("val=\"lt1\"", "val=\"bg1\""), ("val=\"dk1\"", "val=\"tx1\"")]);
    let bytes = pkg.save().unwrap(); issue32_rep(&mut pkg, "[Content_Types].xml", &[("presentation.main+xml", "template.main+xml")]);
    (base, bytes, pkg.save().unwrap())
}

#[test]
fn issue32_resolves_and_encodes_color_maps_across_parts() {
    use aislide_core::{model::{Element, Slide}, review::check_accessibility as a11y, templates::load_potx};
    let (_, bytes, potx) = issue32_fixture();
    assert!(!document::open_presentation("p".into(), bytes.clone()).unwrap()["warnings"].as_array().unwrap().iter().any(|w| w.as_str().is_some_and(|m| m.contains("Custom native color mapping"))));
    let (doc, td) = (open(bytes.clone()), load_potx("t".into(), potx).unwrap());
    assert_eq!(save(&doc), bytes);
    let (el, val) = (|v| serde_json::from_value(v).unwrap(), |v: &[Element]| serde_json::to_value(v).unwrap());
    let hw = |d: &Document, op, k| aislide_core::execute_request(json!({"op":op,"document":d,"options":{"page_indices":[0]}})).unwrap()[k].as_array().unwrap().iter().any(|w| w["code"] == "NATIVE_COLOR_MAPPING_UNSUPPORTED");
    for c in [&doc, &td] {
        let (l, sj) = (&c.deck.design.as_ref().unwrap().layouts[0], val(&c.deck.slides[0].elements));
        let lj = val(&l.elements); let cs = lj[2]["format"]["cells"].as_array().unwrap();
        assert_eq!((l.background.as_deref(), c.deck.slides[0].background.as_str(), &lj[0]["color"], &lj[1]["fill"], &lj[1]["stroke"], &lj[1]["color"], &sj[0]["color"], &cs[0]["style"]["text_style"]["color"], &cs[2]["style"]["fill"], &cs[2]["style"]["text_style"]["color"]), (Some("@dk1"), "@dk1", &json!("@lt1"), &json!("@dk2"), &json!("@lt2"), &json!("@lt1"), &json!("@lt1"), &json!("@dk1"), &json!("@dk1"), &json!("@lt1")));
        let svg = aislide_core::render::render_slide_svg(&c.deck, 0, false).unwrap().svg;
        assert!(svg.contains("fill=\"#202525\"") && svg.contains("fill=\"#FFFFFF\"") && !hw(c, "preview_presentation", "warnings") && !hw(c, "preflight_presentation", "findings") && !a11y(&c.deck).issues.iter().any(|i| i.element_id.as_deref() == Some("sc") && ["text_contrast_low", "contrast_background_unverified"].contains(&i.code.as_str())));
    }
    let mut low = td.deck.clone(); if let Element::Text { color, .. } = &mut low.slides[0].elements[0] { *color = "@dk1".into(); }
    assert!(a11y(&low).issues.iter().any(|i| i.element_id.as_deref() == Some("sc") && i.code == "text_contrast_low" && i.contrast_ratio == Some(1.0)));
    assert_eq!(doc.deck.slides[0].notes_paragraphs[0].runs[0].style.color.as_deref(), Some("@lt1"));
    let mut np = Package::open(bytes).unwrap(); issue32_rep(&mut np, "ppt/notesMasters/notesMaster1.xml", &[("bg1=\"dk1\" ", "")]);
    issue32_rep(&mut np, "ppt/slides/slide1.xml", &[("val=\"tx1\"", "val=\"@bad\"")]);
    issue32_rep(&mut np, "ppt/slideMasters/slideMaster1.xml", &[("bgPr", "bgRef")]);
    let nw = document::open_presentation("nw".into(), np.save().unwrap()).unwrap();
    assert!(nw["document"]["deck"]["design"]["masters"][0]["background"] == "@lt1" && nw["warnings"].as_array().unwrap().iter().any(|w| w.as_str().is_some_and(|m| m.contains("notesSlide1.xml") && m.contains("Custom native color mapping"))));
    let mut av = serde_json::to_value(&doc.deck).unwrap();
    av["auxiliary_design"]["handout_master"] = json!({"name":"H","background":"@lt1","theme":av["design"]["theme"],"elements":low.slides[0].elements});
    let mut hp = Package::open(save(&change(&doc, serde_json::from_value(av).unwrap()).document)).unwrap();
    let hm = hp.parts().keys().find(|p| p.contains("handoutMaster") && p.ends_with(".xml")).unwrap().clone();
    issue32_rep(&mut hp, &hm, &[("bg1=\"lt1\" tx1=\"dk1\"", "bg1=\"dk1\" tx1=\"lt1\""), ("val=\"lt1\"", "val=\"bg1\""), ("val=\"dk1\"", "val=\"tx1\"")]);
    let ho = serde_json::to_value(&open(hp.save().unwrap()).deck).unwrap();
    assert_eq!((&ho["auxiliary_design"]["handout_master"]["background"], &ho["auxiliary_design"]["handout_master"]["elements"][0]["color"]), (&json!("@dk1"), &json!("@lt1")));
    let mut ins = td.deck.clone(); ins.slides[0].notes_paragraphs[0].runs[0].style.color = Some("@accent1".into());
    ins.slides.push(Slide { id: "s2".into(), title: "I".into(), background: "@dk1".into(), elements: vec![el(json!({"type":"text","id":"it","x":80,"y":80,"width":400,"height":60,"text":"T","font_size":24,"color":"@accent1","bold":false})), el(json!({"type":"chart","id":"ic","x":80,"y":180,"width":500,"height":300,"kind":"bar","categories":["Q1","Q2"],"series":[{"name":"R","values":[10.0,20.0],"color":"@accent1"}]}))], notes: "N0".into(), notes_paragraphs: ins.slides[0].notes_paragraphs.clone(), layout_id: Some("blank".into()), inherit_background: false, hide_master_graphics: false, native_source_id: None, review: None });
    let ib = save(&change(&td, ins).document); let ei = Package::open(ib.clone()).unwrap();
    let ax = ei.text("ppt/slides/aislide-added-1.xml").unwrap();
    assert!(ei.text("ppt/slideLayouts/slideLayout1.xml").unwrap().contains("overrideClrMapping") && ["ppt/charts/chart1.xml", "ppt/notesSlides/aislide-added-1.xml"].into_iter().all(|p| ei.text(p).unwrap().contains("val=\"accent2\"")) && ax.contains("masterClrMapping") && ax.contains("val=\"dk1\"") && ax.contains("val=\"accent2\""));
    let ri = open(ib);
    assert_eq!((ri.deck.slides[1].background.as_str(), ri.deck.slides[1].notes_paragraphs[0].runs[0].style.color.as_deref(), &val(&ri.deck.slides[1].elements)[0]["color"], &val(&ri.deck.slides[1].elements)[1]["series"][0]["color"]), ("@dk1", Some("@accent1"), &json!("@accent1"), &json!("@accent1")));
    let mut cd = ri.deck.clone(); if let Element::Chart { series, .. } = &mut cd.slides[1].elements[1] { series[0].values = vec![15.0, 25.0]; }
    let cb = save(&change(&ri, cd).document);
    assert!(Package::open(cb.clone()).unwrap().text("ppt/charts/chart2.xml").unwrap().contains("val=\"accent2\"") && val(&open(cb).deck.slides[1].elements)[1]["series"][0] == json!({"name":"R","values":[15.0,25.0],"color":"@accent1"}));
    let mut ed = doc.deck.clone(); ed.slides[0].notes = "N1".into(); ed.slides[0].review = Some(Default::default());
    let r0 = &mut ed.slides[0].notes_paragraphs[0].runs[0]; r0.text = "N1".into(); r0.style.color = Some("@accent1".into());
    for e in [&mut ed.slides[0].elements[0], &mut ed.design.as_mut().unwrap().layouts[0].elements[0]] { if let Element::Text { color, .. } = e { *color = "@accent1".into(); } }
    let b = save(&change(&doc, ed).document); let (ep, eo) = (Package::open(b.clone()).unwrap(), open(b));
    assert!(["ppt/slides/slide1.xml", "ppt/slideLayouts/slideLayout1.xml", "ppt/notesSlides/notesSlide1.xml"].into_iter().all(|p| ep.text(p).unwrap().contains("val=\"accent2\"")) && aislide_core::render::render_slide_svg(&eo.deck, 0, false).unwrap().svg.contains("#087F73"));
    assert_eq!((eo.deck.slides[0].notes_paragraphs[0].runs[0].style.color.as_deref(), &val(&eo.deck.slides[0].elements)[0]["color"], &val(&eo.deck.design.as_ref().unwrap().layouts[0].elements)[0]["color"]), (Some("@accent1"), &json!("@accent1"), &json!("@accent1")));
}

#[test]
fn issue32_synthesized_backgrounds_and_ancestor_edits_preserve_or_fail_closed() {
    use aislide_core::design::assign_layout_with_options as assign;
    let raw = issue32_fixture().1; let doc = open(raw.clone()); let mut cl = doc.deck.clone(); cl.design.as_mut().unwrap().layouts[0].background = None;
    assert!(issue32_fail(&doc, cl).contains("inherited background") && save(&doc) == raw);
    let (sm, s1, sf, gr) = ("ppt/slideMasters/slideMaster1.xml", "ppt/slides/slide1.xml", "<a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill>", "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:schemeClr val=\"bg1\"/></a:gs></a:gsLst></a:gradFill>");
    let mut hp = Package::open(save(&source())).unwrap();
    issue32_rep(&mut hp, sm, &[("val=\"lt1\"", "val=\"bg1\""), ("bg1=\"lt1\" tx1=\"dk1\"", "bg1=\"dk1\" tx1=\"lt1\"")]);
    issue32_rep(&mut hp, s1, &[("<a:masterClrMapping/>", &issue32_ovr("dk1", "lt1"))]);
    let mut ha = open(hp.save().unwrap()); ha.deck.slides[0].inherit_background = true;
    let hb = save(&change(&open(hp.save().unwrap()), ha.deck).document); assert!(open(hb.clone()).deck.slides[0].inherit_background);
    let anc = open(hb.clone()); let (mut bg, mut art) = (anc.deck.clone(), anc.deck.clone());
    bg.design.as_mut().unwrap().masters[0].background = "@accent1".into();
    art.design.as_mut().unwrap().masters[0].elements.push(serde_json::from_value(json!({"type":"rect","id":"ma","x":10,"y":10,"width":50,"height":50,"fill":"@accent1"})).unwrap());
    assert!(issue32_fail(&anc, bg).contains("inherited background") && issue32_fail(&anc, art).contains("artwork"));
    hp = Package::open(hb).unwrap(); issue32_rep(&mut hp, sm, &[("val=\"bg1\"", "val=\"accent1\"")]);
    let h2 = open(hp.save().unwrap()); ha = h2.clone(); ha.deck.slides[0].inherit_background = true;
    assert!(issue32_fail(&h2, ha.deck).contains("inherited background"));
    issue32_rep(&mut hp, sm, &[("val=\"accent1\"", "val=\"bg1\"")]); issue32_rep(&mut hp, s1, &[("<p:sld ", "<p:sld showMasterSp=\"0\" "), (&issue32_ovr("dk1", "lt1"), &issue32_ovr("lt2", "dk2"))]);
    let hr = open(hp.save().unwrap()); let (mut hm, mut hre) = (hr.deck.clone(), assign(hr.deck.clone(), "slide-1", "title-content", false).unwrap());
    assert!(issue32_fail(&hr, hre.clone()).contains("inherited background"));
    hm.design.as_mut().unwrap().masters[0].background = "@accent3".into(); hm.slides[0].layout_id = None; hre.slides[0].inherit_background = false;
    assert_eq!((open(save(&change(&hr, hm.clone()).document)).deck.slides[0].background.as_str(), open(save(&change(&hr, hre).document)).deck.slides[0].background.as_str()), ("@lt2", "@lt2"));
    issue32_rep(&mut hp, sm, &[(sf, gr)]);
    assert!(aislide_core::execute_request(json!({"op":"preview_presentation","document":open(hp.save().unwrap()),"options":{"page_indices":[0]}})).unwrap()["warnings"].as_array().unwrap().iter().any(|w| w["code"] == "NATIVE_COLOR_MAPPING_UNSUPPORTED"));
    issue32_rep(&mut hp, sm, &[("bg1=\"dk1\" ", "")]); let u = open(hp.save().unwrap()); let mut ut = u.deck.clone();
    ut.slides[0].title = "X".into(); ut.slides[0].notes = "N2".into(); ut.design.as_mut().unwrap().masters[0].name = "M2".into();
    let mut sr = ut.slides[0].clone(); sr.id = "sr".into(); sr.native_source_id = None; sr.inherit_background = true; ut.slides.push(sr);
    let us = open(save(&change(&u, ut).document));
    assert_eq!((us.deck.slides[0].title.as_str(), us.deck.slides[0].notes.as_str(), us.deck.design.as_ref().unwrap().masters[0].name.as_str(), us.deck.slides.len()), ("X", "N2", "M2", 2));
    assert!(issue32_fail(&u, hm).contains("hierarchy"));
}

#[test]
fn issue32_layout_rebase_and_master_import_respect_color_maps() {
    use aislide_core::{design::assign_layout_with_options as assign, model::Element};
    let (base, bytes, potx) = issue32_fixture();
    let (doc, ovr_l) = (open(bytes.clone()), issue32_ovr_tag("dk1", "lt1"));
    let (el, req, val, b64) = (|v| serde_json::from_value(v).unwrap(), |v| aislide_core::execute_request(v).unwrap(), |v: &[Element]| serde_json::to_value(v).unwrap(), |b: &[u8]| STANDARD.encode(b));
    let fail = |d: &Document, s, l| issue32_fail(d, assign(d.deck.clone(), s, l, true).unwrap());
    let mut gp = Package::open(bytes).unwrap();
    issue32_rep(&mut gp, "ppt/slides/slide1.xml", &[("<a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill>", "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:schemeClr val=\"bg1\"/></a:gs></a:gsLst></a:gradFill>"), ("val=\"tx1\"", "val=\"accent2\"")]);
    issue32_rep(&mut gp, "ppt/slideLayouts/_rels/slideLayout1.xml.rels", &[("../slideMasters/slideMaster1.xml", "../slideLayouts/slideLayout1.xml")]);
    issue32_rep(&mut gp, "ppt/slideLayouts/slideLayout2.xml", &[("</p:cSld>", &ovr_l.replace("accent2=\"accent1\"", "accent2=\"accent2\""))]);
    let gd = open(gp.save().unwrap()); let mut ge = gd.deck.clone(); ge.design.as_mut().unwrap().masters[0].background = "@lt2".into();
    let gs = save(&change(&gd, ge).document);
    assert!(open(gs.clone()).deck.design.as_ref().unwrap().layouts[0].background.as_deref() == Some("@dk1") && Package::open(gs).unwrap().text("ppt/slides/slide1.xml").unwrap().contains("<a:gradFill>") && fail(&gd, "slide-1", "title-content").contains("cannot represent"));
    let mut dp = gp.clone();
    issue32_rep(&mut dp, "ppt/slideLayouts/slideLayout4.xml", &[("</p:sldLayout>", "<c:clrMapOvr xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"/></p:sldLayout>")]);
    issue32_rep(&mut dp, "ppt/slides/_rels/slide1.xml.rels", &[("</Relationships>", "<Relationship Id=\"rIdDgm\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramColors\" Target=\"../slideLayouts/slideLayout4.xml\"/></Relationships>")]);
    issue32_rep(&mut gp, "ppt/slides/slide1.xml", &[("</p:sld>", "<p:timing><a:schemeClr val=\"accent1\"/></p:timing></p:sld>")]);
    assert!(fail(&open(dp.save().unwrap()), "slide-1", "two-columns").contains("unmodeled") && fail(&open(gp.save().unwrap()), "slide-1", "two-columns").contains("unmodeled"));
    let ra = open(save(&change(&doc, assign(doc.deck.clone(), "slide-1", "title-content", true).unwrap()).document));
    assert_eq!((ra.deck.slides[0].inherit_background, &val(&ra.deck.slides[0].elements)[0]["color"]), (true, &json!("@lt1")));
    let cat = req(json!({"op":"inspect_master_source","kind":"potx","base64":b64(&potx)}));
    for (m, id, p, k, i) in [("masters", &cat["masters"][0]["id"], "m", "layouts", 4), ("slides", &cat["slides"][0]["id"], "s", "masters", 1)] {
        let inp = json!({"kind":"potx","base64":b64(&potx),"source_sha256":cat["source_sha256"],"mode":m,"ids":[id],"prefix":p,"name":"I"});
        let prv = req(json!({"op":"preview_master_import","document":base,"expected_revision":base.revision,"expected_hash":base.hash,"input":inp}));
        assert_eq!(req(json!({"op":"import_masters","document":base,"expected_revision":base.revision,"expected_hash":base.hash,"input":inp,"expected_candidate_hash":prv["candidate_hash"]}))["document"]["deck"]["design"][k][i]["background"], "@dk1");
    }
    assert!(aislide_core::slide_import::import(&base, 0, &base.hash, &doc, &["slide-1".into()], "si", None).is_err() && open(save(&aislide_core::slide_import::import(&doc, 0, &doc.hash, &base, &["slide-1".into()], "si", None).unwrap().document)).deck.slides.len() == 2);
    let (mut pd, tp) = (base.deck.clone(), |id, inh| el(json!({"type":"text","id":id,"x":64,"y":80,"width":1152,"height":120,"text":"M","font_size":42,"color":"@dk1","bold":true,"format":{"placeholder":{"kind":"title","index":0},"inherit_layout":inh}})));
    pd.design.as_mut().unwrap().masters[0].elements = vec![tp("pt", false)]; pd.design.as_mut().unwrap().layouts[0].elements = vec![tp("pt", false)];
    pd.slides[0].inherit_background = true; pd.slides[0].elements = vec![tp("st", true)];
    let (dsf, mut pp) = ("<a:solidFill><a:schemeClr val=\"dk1\"/></a:solidFill>", Package::open(save(&change(&base, pd).document)).unwrap());
    issue32_rep(&mut pp, "ppt/slideMasters/slideMaster1.xml", &[("val=\"lt1\"", "val=\"bg1\""), ("val=\"dk1\"", "val=\"tx1\"")]);
    issue32_rep(&mut pp, "ppt/slideLayouts/slideLayout1.xml", &[(dsf, ""), ("</p:cSld>", &ovr_l)]); issue32_rep(&mut pp, "ppt/slides/slide1.xml", &[(dsf, "")]);
    let po = open(pp.save().unwrap()); let pl = &po.deck.design.as_ref().unwrap().layouts[0];
    let mut pt = pp.clone(); issue32_rep(&mut pt, "[Content_Types].xml", &[("presentation.main+xml", "template.main+xml")]);
    assert_eq!((pl.background.as_deref(), po.deck.slides[0].inherit_background, &val(&pl.elements)[0]["color"], &val(&po.deck.slides[0].elements)[0]["color"], &req(json!({"op":"inspect_master_source","kind":"potx","base64":b64(&pt.save().unwrap())}))["masters"][0]["importable"]), (Some("@dk1"), true, &json!("@lt1"), &json!("@lt1"), &json!(false)));
    issue32_rep(&mut pp, "ppt/slides/slide1.xml", &[("<a:masterClrMapping/>", &issue32_ovr("lt2", "accent1"))]);
    let (bb, both) = { let b = pp.save().unwrap(); (b.clone(), open(b)) };
    assert_eq!((save(&both), both.deck.slides[0].background.as_str(), both.deck.slides[0].inherit_background, &val(&both.deck.slides[0].elements)[0]["color"]), (bb, "@lt2", false, &json!("@accent1")));
}

#[test]
fn review46_default_override_color_mapping_does_not_warn() {
    let mut package = Package::open(save(&source())).unwrap();
    let path = "ppt/slideLayouts/slideLayout1.xml";
    let mut xml = package.text(path).unwrap().to_owned();
    let parsed = roxmltree::Document::parse(&xml).unwrap();
    let end = parsed.descendants().find(|node| node.tag_name().name() == "cSld").unwrap().range().end;
    let range = parsed.descendants().find(|node| node.tag_name().name() == "clrMapOvr").map(|node|node.range()).unwrap_or(end..end);
    xml.replace_range(range,"<p:clrMapOvr><a:overrideClrMapping bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/></p:clrMapOvr>");
    package.replace_part(path,xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let opened = document::open_presentation("default-color-map".into(),bytes.clone()).unwrap();
    assert!(!opened["warnings"].as_array().unwrap().iter().any(|warning| warning.as_str().is_some_and(|message|message.contains("Custom native color mapping"))));
    let document: Document = serde_json::from_value(opened["document"].clone()).unwrap();
    assert_eq!(save(&document),bytes);
    let preview = aislide_core::execute_request(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0]}})).unwrap();
    assert!(!preview["warnings"].as_array().unwrap().iter().any(|warning|warning["code"]=="NATIVE_COLOR_MAPPING_UNSUPPORTED"));
}

fn issue23_package(elements: Vec<aislide_core::model::Element>, canvas: (u32, u32)) -> Package {
    let mut deck = source().deck;
    deck.width = canvas.0; deck.height = canvas.1; deck.design = None;
    deck.slides[0].layout_id = None; deck.slides[0].inherit_background = false;
    deck.slides[0].background = "FFFFFF".into(); deck.slides[0].elements = elements;
    Package::open(aislide_core::pptx::export_pptx(&deck).unwrap()).unwrap()
}

fn issue23_shape_range(xml: &str, id: &str) -> std::ops::Range<usize> {
    let parsed = roxmltree::Document::parse(xml).unwrap();
    parsed.descendants().find(|node| node.tag_name().name() == "cNvPr" && node.attribute("name") == Some(id)).unwrap().ancestors()
        .find(|node| node.tag_name().namespace() == Some("http://schemas.openxmlformats.org/presentationml/2006/main") && ["sp", "pic", "grpSp"].contains(&node.tag_name().name())).unwrap().range()
}

fn issue23_edit_shape(package: &mut Package, path: &str, id: &str, edit: impl FnOnce(&str) -> String) {
    let mut xml = package.text(path).unwrap().to_owned();
    let range = issue23_shape_range(&xml, id);
    let replacement = edit(&xml[range.clone()]);
    xml.replace_range(range, &replacement);
    package.replace_part(path, xml.into_bytes()).unwrap();
}

fn issue23_set_frame(package: &mut Package, path: &str, id: &str, bounds: [i64; 4]) {
    let mut xml = package.text(path).unwrap().to_owned();
    let mut replacements = {
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        let range = issue23_shape_range(&xml, id);
        let shape = parsed.descendants().find(|node| node.range() == range).unwrap();
        [("off", [("x", bounds[0]), ("y", bounds[1])]), ("ext", [("cx", bounds[2]), ("cy", bounds[3])])].into_iter().map(|(tag, attributes)| {
            let node = shape.descendants().find(|node| node.has_tag_name(("http://schemas.openxmlformats.org/drawingml/2006/main", tag))).unwrap();
            let mut replacement = xml[node.range()].to_owned();
            for (name, value) in attributes { replacement = replacement.replace(&format!("{name}=\"{}\"", node.attribute(name).unwrap()), &format!("{name}=\"{value}\"")); }
            (node.range(), replacement)
        }).collect::<Vec<_>>()
    };
    replacements.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    for (range, replacement) in replacements { xml.replace_range(range, &replacement); }
    package.replace_part(path, xml.into_bytes()).unwrap();
}

fn issue23_rect(id: &str, x: f64, y: f64, width: f64, height: f64) -> aislide_core::model::Element {
    aislide_core::model::Element::Rect { visual: None, id: id.into(), x, y, width, height, fill: "112233".into() }
}

fn issue23_native_rects() -> Vec<u8> {
    use aislide_core::model::Element;
    let mut deck = source().deck;
    deck.slides[0].elements = vec![
        Element::Rect { visual: None, id: "edge-left".into(), x: 0.0, y: 160.0, width: 160.0, height: 80.0, fill: "112233".into() },
        Element::Rect { visual: None, id: "edge-right".into(), x: f64::from(deck.width) - 160.0, y: 280.0, width: 160.0, height: 80.0, fill: "445566".into() },
        issue23_rect("control", 80.0, 40.0, 160.0, 80.0),
    ];
    let mut package = Package::open(aislide_core::pptx::export_pptx(&deck).unwrap()).unwrap();
    let path = "ppt/slides/slide1.xml";
    let mut xml = package.text(path).unwrap().to_owned();
    let mut replacements = {
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        [("edge-left", "off", "x", -1), ("edge-right", "ext", "cx", 2259)].into_iter().map(|(id, tag, attribute, delta)| {
            let shape = parsed.descendants().find(|node| node.tag_name().name() == "cNvPr" && node.attribute("name") == Some(id)).unwrap().ancestors().find(|node| node.tag_name().name() == "sp").unwrap();
            let frame = shape.descendants().find(|node| node.has_tag_name(("http://schemas.openxmlformats.org/drawingml/2006/main", tag))).unwrap();
            let value = frame.attribute(attribute).unwrap().parse::<i64>().unwrap();
            let replacement = xml[frame.range()].replace(&format!("{attribute}=\"{value}\""), &format!("{attribute}=\"{}\"", value + delta));
            (frame.range(), replacement)
        }).collect::<Vec<_>>()
    };
    replacements.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    for (range, replacement) in replacements { xml.replace_range(range, &replacement); }
    package.replace_part(path, xml.into_bytes()).unwrap();
    package.save().unwrap()
}

#[test]
fn issue23_native_negative_one_emu_rect_stays_in_projection() {
    let document = open(issue23_native_rects());
    let element = document.deck.slides[0].elements.iter().find(|element| element.bounds().0 == "edge-left").expect("native x=-1 EMU rectangle must remain visible");
    assert_eq!(element.bounds().1, 0.0);
    assert!(element.bounds().3 > 159.99);
}

#[test]
fn issue23_native_right_2259_emu_rect_stays_in_projection() {
    let document = open(issue23_native_rects());
    let element = document.deck.slides[0].elements.iter().find(|element| element.bounds().0 == "edge-right").expect("native right overflow of 2259 EMU must remain visible");
    let (_, x, _, width, _) = element.bounds();
    assert!((x + width - f64::from(document.deck.width)).abs() < 1e-8);
}

fn issue23_edges(overflow: i64) -> [(&'static str, [i64; 4]); 4] {
    [("left", [-overflow, 160 * 9525, 160 * 9525, 80 * 9525]),
        ("top", [320 * 9525, -overflow, 160 * 9525, 80 * 9525]),
        ("right", [1120 * 9525, 280 * 9525, 160 * 9525 + overflow, 80 * 9525]),
        ("bottom", [640 * 9525, 640 * 9525, 160 * 9525, 80 * 9525 + overflow])]
}

fn issue23_edge_elements() -> Vec<aislide_core::model::Element> {
    vec![issue23_rect("left", 0.0, 160.0, 160.0, 80.0), issue23_rect("top", 320.0, 0.0, 160.0, 80.0),
        issue23_rect("right", 1120.0, 280.0, 160.0, 80.0), issue23_rect("bottom", 640.0, 640.0, 160.0, 80.0)]
}

#[test]
fn issue23_same_subpixel_tolerance_on_all_edges_keeps_authored_guard_strict() {
    for overflow in [1, 95, 96, 2259, 9524] {
        let mut package = issue23_package(issue23_edge_elements(), (1280, 720));
        for (id, bounds) in issue23_edges(overflow) { issue23_set_frame(&mut package, "ppt/slides/slide1.xml", id, bounds); }
        let bytes = package.save().unwrap();
        let opened = document::open_presentation("issue23".into(), bytes.clone()).unwrap();
        let document: Document = serde_json::from_value(opened["document"].clone()).unwrap();
        let warnings = opened["warnings"].as_array().unwrap();
        assert_eq!(document.deck.slides[0].elements.len(), 4, "overflow {overflow} EMU");
        for (id, bounds) in issue23_edges(overflow) {
            let element = document.deck.slides[0].elements.iter().find(|element| element.bounds().0 == id).unwrap();
            let (_, x, y, width, height) = element.bounds();
            let native = bounds.map(|value| value as f64 / 9525.0);
            assert_eq!(x, native[0].max(0.0)); assert_eq!(y, native[1].max(0.0));
            assert!((width - ((native[0] + native[2]).min(1280.0) - x)).abs() < 1e-8);
            assert!((height - ((native[1] + native[3]).min(720.0) - y)).abs() < 1e-8);
            let expected = format!("{id}={:.6}px", overflow as f64 / 9525.0);
            assert!(warnings.iter().filter_map(|warning| warning.as_str()).any(|warning| warning.contains("slide ") && warning.contains("ppt/slides/slide1.xml") && warning.contains(&format!("element {id}")) && warning.contains(&expected)), "missing scoped edge warning: {warnings:?}");
        }
        assert_eq!(save(&document), bytes);
    }
    for (_, bounds) in issue23_edges(2259) {
        let native = bounds.map(|value| value as f64 / 9525.0);
        let mut deck = source().deck;
        deck.slides[0].elements = vec![issue23_rect("authored", native[0], native[1], native[2], native[3])];
        assert!(aislide_core::model::validate_deck(&deck).is_err());
        assert!(aislide_core::pptx::export_pptx(&deck).is_err());
    }
}

#[test]
fn issue23_normalized_projection_preserves_native_frames_on_unrelated_edit_and_undo() {
    let bytes = issue23_native_rects();
    let original = open(bytes.clone());
    assert_eq!(save(&original), bytes);
    let mut deck = original.deck.clone();
    let control = deck.slides[0].elements.iter_mut().find(|element| element.bounds().0 == "control").unwrap();
    if let aislide_core::model::Element::Rect { fill, .. } = control { *fill = "AABBCC".into(); }
    let changed = change(&original, deck);
    let output = save(&changed.document);
    let before = Package::open(bytes.clone()).unwrap(); let after = Package::open(output.clone()).unwrap();
    for id in ["edge-left", "edge-right"] {
        let before_xml = before.text("ppt/slides/slide1.xml").unwrap(); let after_xml = after.text("ppt/slides/slide1.xml").unwrap();
        assert_eq!(&before_xml[issue23_shape_range(before_xml, id)], &after_xml[issue23_shape_range(after_xml, id)]);
    }
    let reopened = open(output);
    for id in ["edge-left", "edge-right"] {
        assert_eq!(serde_json::to_value(original.deck.slides[0].elements.iter().find(|element| element.bounds().0 == id).unwrap()).unwrap(), serde_json::to_value(reopened.deck.slides[0].elements.iter().find(|element| element.bounds().0 == id).unwrap()).unwrap());
    }
    let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
    assert_eq!(save(&restored.document), bytes);
}

#[test]
fn issue23_master_layout_and_slide_warnings_are_scoped_and_xml_stays_original() {
    let mut deck = source().deck;
    deck.design.as_mut().unwrap().masters[0].elements = issue23_edge_elements();
    deck.design.as_mut().unwrap().layouts.iter_mut().find(|layout| layout.id == "blank").unwrap().elements = issue23_edge_elements();
    deck.slides[0].elements = issue23_edge_elements();
    let mut package = Package::open(aislide_core::pptx::export_pptx(&deck).unwrap()).unwrap();
    let paths = [("master", "ppt/slideMasters/slideMaster1.xml"), ("layout", "ppt/slideLayouts/slideLayout1.xml"), ("slide", "ppt/slides/slide1.xml")];
    for (_, path) in paths { for (id, bounds) in issue23_edges(2259) { issue23_set_frame(&mut package, path, id, bounds); } }
    let bytes = package.save().unwrap();
    let opened = document::open_presentation("issue23-owners".into(), bytes.clone()).unwrap();
    let original: Document = serde_json::from_value(opened["document"].clone()).unwrap();
    let design = original.deck.design.as_ref().unwrap();
    for elements in [&design.masters[0].elements, &design.layouts[0].elements, &original.deck.slides[0].elements] { assert_eq!(elements.len(), 4); }
    for (scope, path) in paths { for (id, _) in issue23_edges(2259) {
        assert!(opened["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str()).any(|warning| warning.contains(&format!("{scope} ")) && warning.contains(path) && warning.contains(&format!("element {id}")) && warning.contains(&format!("{id}=0.237165px"))));
    } }
    assert_eq!(save(&original), bytes);
    let mut deck = original.deck.clone(); deck.title = "Unrelated title edit".into();
    let changed = change(&original, deck);
    let output = Package::open(save(&changed.document)).unwrap();
    for (_, path) in paths { assert_eq!(output.part(path).unwrap(), package.part(path).unwrap(), "{path}"); }
    let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
    assert_eq!(save(&restored.document), bytes);
}

#[test]
fn issue23_read_only_projection_does_not_block_whole_slide_removal() {
    use aislide_core::editing::{self, SlideOperation};
    let mut package = issue23_package(vec![issue23_rect("clipped", 0.0, 160.0, 1280.0, 80.0)], (1280, 720));
    issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "clipped", [-2 * 9525, 160 * 9525, 1280 * 9525, 80 * 9525]);
    let bytes = package.save().unwrap();
    let original = open(bytes.clone());
    let source_id = original.deck.slides[0].id.clone();
    let added = editing::slides(&original, original.revision, &[SlideOperation::Insert { id: Some("survivor".into()), after: None, title: "Surviving slide".into(), layout_id: None }]).unwrap();
    let before = save(&added.document);
    let removed = editing::slides(&added.document, added.document.revision, &[SlideOperation::Remove { slide_id: source_id }]).unwrap();
    assert_eq!(removed.document.deck.slides.len(), 1);
    assert_eq!(removed.document.deck.slides[0].id, "survivor");
    assert_eq!(open(save(&removed.document)).deck.slides.len(), 1);
    let restored = document::undo(&removed.document, removed.document.revision, removed.receipt.unwrap()).unwrap();
    assert_eq!(save(&restored.document), before);
    assert_eq!(save(&original), bytes);
    for (content_type, payload) in [
        ("application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml", "<ds:Signature xmlns:ds='http://www.w3.org/2000/09/xmldsig#'/>"),
        ("application/xml", "<p:modifyVerifier xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main'/>"),
    ] {
        let package = Package::open(before.clone()).unwrap();
        let mut parts = package.parts().clone();
        parts.insert("docProps/guard.xml".into(), payload.as_bytes().to_vec());
        let types = package.text("[Content_Types].xml").unwrap().replace("</Types>", &format!("<Override PartName='/docProps/guard.xml' ContentType='{content_type}'/></Types>"));
        parts.insert("[Content_Types].xml".into(), types.into_bytes());
        let guarded_bytes = Package::from_parts(parts).unwrap().save().unwrap();
        let guarded = open(guarded_bytes.clone());
        let result = editing::slides(&guarded, guarded.revision, &[SlideOperation::Remove { slide_id: guarded.deck.slides[0].id.clone() }]);
        assert!(result.is_err(), "protected source allowed whole-slide removal: {content_type}");
        assert_eq!(save(&guarded), guarded_bytes);
    }
}

#[test]
fn issue23_inside_and_full_canvas_groups_are_unchanged_but_large_group_clip_is_opaque() {
    use aislide_core::model::Element;
    let full = Element::Group { visual: None, id: "full".into(), x: 0.0, y: 0.0, width: 1280.0, height: 720.0, view_width: 1280.0, view_height: 720.0, children: vec![issue23_rect("full-child", 0.0, 0.0, 1280.0, 720.0)] };
    let inside = Element::Group { visual: None, id: "inside".into(), x: 40.0, y: 60.0, width: 400.0, height: 240.0, view_width: 200.0, view_height: 120.0, children: vec![issue23_rect("inside-child", 10.0, 10.0, 100.0, 80.0)] };
    let mut package = issue23_package(vec![full, inside, issue23_rect("probe", 0.0, 300.0, 160.0, 80.0)], (1280, 720));
    let baseline = open(package.save().unwrap());
    issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "probe", [-1, 300 * 9525, 160 * 9525, 80 * 9525]);
    let normalized = open(package.save().unwrap());
    assert_eq!(serde_json::to_value(&normalized.deck.slides[0].elements[..2]).unwrap(), serde_json::to_value(&baseline.deck.slides[0].elements[..2]).unwrap());
    // A group cannot be cut. By up to four pixels it is set back to the edge of the page, and farther out it has no preview.
    for (left, shown, message) in [(2, Some(("full", 0.0, 0.0, 1278.0, 720.0)), "set back to the edge of the page"), (16, None, "retained without preview")] {
        issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "full", [-left * 9525, 0, 1280 * 9525, 720 * 9525]);
        let bytes = package.save().unwrap(); let opened = document::open_presentation("issue23-group".into(), bytes.clone()).unwrap();
        let document: Document = serde_json::from_value(opened["document"].clone()).unwrap();
        assert_eq!(document.deck.slides[0].elements.iter().map(|element| element.bounds()).find(|bounds| bounds.0 == "full"), shown);
        assert!(opened["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str()).any(|warning| warning.contains("element full") && warning.contains(&format!("left={left}.000000px")) && warning.contains(message)), "{}", opened["warnings"]);
        assert_eq!(save(&document), bytes);
    }
}

#[test]
fn issue23_large_flat_rect_is_clipped_locked_and_only_explicit_unlock_materializes_it() {
    let mut package = issue23_package(vec![issue23_rect("background", 0.0, 40.0, 200.0, 120.0)], (1280, 720));
    issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "background", [-16 * 9525, 40 * 9525, 200 * 9525, 120 * 9525]);
    let bytes = package.save().unwrap(); let original = open(bytes.clone());
    let element = original.deck.slides[0].elements.iter().find(|element| element.bounds().0 == "background").expect("flat native rectangle should have a clipped read-only projection");
    assert_eq!(element.bounds(), ("background", 0.0, 40.0, 184.0, 120.0));
    assert!(element.visual().unwrap().locked);
    let rendered = aislide_core::export_static::export_static(&original.deck, &Default::default()).unwrap();
    let pixels = image::load_from_memory(&rendered.artifacts[0].bytes).unwrap().into_rgba8();
    assert_eq!(pixels.get_pixel(0, 60).0, [17, 34, 51, 255]);
    assert_eq!(pixels.get_pixel(183, 60).0, [17, 34, 51, 255]);
    assert_eq!(pixels.get_pixel(184, 60).0, [255, 255, 255, 255]);
    assert_eq!(save(&original), bytes);
    let mut edited = original.deck.clone();
    if let aislide_core::model::Element::Rect { fill, .. } = &mut edited.slides[0].elements[0] { *fill = "AABBCC".into(); }
    let transaction = Transaction { expected_revision: original.revision, expected_hash: original.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":edited}])).unwrap() };
    assert!(document::transact(&original, transaction).err().expect("locked clipped rectangle edits must reject").to_string().contains("locked"));
    let mut unrelated = original.deck.clone(); unrelated.title = "Unrelated edit".into();
    let output = Package::open(save(&change(&original, unrelated).document)).unwrap();
    assert_eq!(output.part("ppt/slides/slide1.xml").unwrap(), package.part("ppt/slides/slide1.xml").unwrap());
    let mut unlocked = original.deck.clone(); *unlocked.slides[0].elements[0].visual_mut().unwrap() = None;
    let changed = change(&original, unlocked);
    let reopened = open(save(&changed.document));
    assert!(!reopened.deck.slides[0].elements[0].visual().is_some_and(|style| style.locked));
    assert_eq!(reopened.deck.slides[0].elements[0].bounds(), ("background", 0.0, 40.0, 184.0, 120.0));
    let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
    assert_eq!(save(&restored.document), bytes);
}

#[test]
fn issue23_png_and_jpeg_clip_composes_existing_crop_without_pixel_shift_or_stretch() {
    use aislide_core::model::{Crop, Element};
    let image = image::RgbImage::from_fn(128, 128, |column, row| image::Rgb([(column * 2) as u8, (row * 2) as u8, if (column / 8 + row / 8) % 2 == 0 { 0 } else { 240 }]));
    for (format, mime_type) in [(image::ImageFormat::Png, "image/png"), (image::ImageFormat::Jpeg, "image/jpeg")] {
        let mut encoded = std::io::Cursor::new(Vec::new()); image.write_to(&mut encoded, format).unwrap();
        let image_bytes = encoded.into_inner();
        let picture = Element::Picture { visual: None, svg: None, id: "background".into(), x: 0.0, y: 0.0, width: 256.0, height: 256.0, base64: STANDARD.encode(&image_bytes), mime_type: mime_type.into(), alt: "Synthetic coordinate raster".into(), crop: Crop { left: 0.125, top: 0.125, right: 0.125, bottom: 0.125 } };
        let mut reference = source().deck; reference.design = None; reference.width = 384; reference.height = 384;
        reference.slides[0].layout_id = None; reference.slides[0].inherit_background = false; reference.slides[0].background = "FFFFFF".into();
        let mut reference_picture = picture.clone();
        if let Element::Picture { width, height, .. } = &mut reference_picture { *width = 384.0; *height = 384.0; }
        reference.slides[0].elements = vec![reference_picture];
        let rendered = aislide_core::export_static::export_static(&reference, &Default::default()).unwrap();
        let reference_pixels = image::load_from_memory(&rendered.artifacts[0].bytes).unwrap().into_rgba8();
        for (offset_x, offset_y) in [(-64, -32), (0, -32), (-32, -64), (-32, 0), (-32, -32)] {
            let mut package = issue23_package(vec![picture.clone()], (320, 320));
            issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "background", [offset_x * 9525, offset_y * 9525, 384 * 9525, 384 * 9525]);
            let bytes = package.save().unwrap(); let original = open(bytes.clone());
            let before = Package::open(bytes.clone()).unwrap();
            let element = original.deck.slides[0].elements.first().expect("native raster must have a clipped read-only projection");
            assert!(element.visual().unwrap().locked);
            if let Element::Picture { base64, crop, .. } = element {
                assert_eq!(STANDARD.decode(base64).unwrap(), image_bytes);
                assert!((crop.left - (0.125 + 0.75 * (-offset_x as f64 / 384.0))).abs() < 1e-10);
                assert!((crop.top - (0.125 + 0.75 * (-offset_y as f64 / 384.0))).abs() < 1e-10);
            } else { panic!("raster projection must stay a picture"); }
            let rendered = aislide_core::export_static::export_static(&original.deck, &Default::default()).unwrap();
            let actual = image::load_from_memory(&rendered.artifacts[0].bytes).unwrap().into_rgba8();
            let expected = image::imageops::crop_imm(&reference_pixels, (-offset_x) as u32, (-offset_y) as u32, 320, 320).to_image();
            assert!(actual.as_raw() == expected.as_raw(), "decoded pixels shifted or stretched: {mime_type}, offset ({offset_x},{offset_y})");
            assert_eq!(save(&original), bytes);
            let mut unrelated = original.deck.clone(); unrelated.title = "Unrelated raster edit".into();
            let changed = change(&original, unrelated);
            let output = Package::open(save(&changed.document)).unwrap();
            for (path, data) in before.parts().iter().filter(|(path, _)| path.starts_with("ppt/slides/") || path.starts_with("ppt/media/")) { assert!(output.part(path).unwrap() == data, "native raster XML or media changed: {path}"); }
            let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
            assert_eq!(save(&restored.document), bytes);
            let mut edited = original.deck.clone();
            if let Element::Picture { alt, .. } = &mut edited.slides[0].elements[0] { *alt = "Implicit edit must reject".into(); }
            let transaction = Transaction { expected_revision: 0, expected_hash: original.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":edited}])).unwrap() };
            assert!(document::transact(&original, transaction).err().expect("locked raster edits must reject").to_string().contains("locked"));
            if offset_x == -64 {
                let mut unlocked = original.deck.clone(); *unlocked.slides[0].elements[0].visual_mut().unwrap() = None;
                let changed = change(&original, unlocked); let reopened = open(save(&changed.document));
                assert!(!reopened.deck.slides[0].elements[0].visual().is_some_and(|style| style.locked));
                let rendered = aislide_core::export_static::export_static(&reopened.deck, &Default::default()).unwrap();
                assert!(image::load_from_memory(&rendered.artifacts[0].bytes).unwrap().into_rgba8().as_raw() == expected.as_raw(), "explicit raster unlock changed decoded pixels");
                let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
                assert_eq!(save(&restored.document), bytes);
            }
        }
    }
}

#[test]
fn issue23_malformed_native_emu_frames_are_not_repaired_into_valid_elements() {
    for (attribute, old, value) in [("cx", "1524000", "0"), ("cx", "1524000", "-1"), ("cx", "1524000", "NaN"), ("cy", "762000", "inf"),
        ("x", "-1", "NaN"), ("x", "-1", "0.5"), ("y", "1524000", "not-a-coordinate"), ("cx", "1524000", "9223372036854775808")] {
        let mut package = Package::open(issue23_native_rects()).unwrap();
        issue23_edit_shape(&mut package, "ppt/slides/slide1.xml", "edge-left", |fragment| {
            let token = format!("{attribute}=\"{old}\""); assert!(fragment.contains(&token));
            fragment.replacen(&token, &format!("{attribute}=\"{value}\""), 1)
        });
        let bytes = package.save().unwrap();
        let opened = document::open_presentation("issue23-malformed".into(), bytes.clone()).unwrap();
        let original: Document = serde_json::from_value(opened["document"].clone()).unwrap();
        assert!(!original.deck.slides[0].elements.iter().any(|element| element.bounds().0 == "edge-left"), "{attribute}={value}");
        assert!(original.deck.slides[0].elements.iter().any(|element| element.bounds().0 == "control"));
        assert!(opened["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str()).any(|warning| warning.contains("slide ") && warning.contains("ppt/slides/slide1.xml") && warning.contains("element edge-left") && warning.contains("native frame")));
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn issue23_one_pixel_is_read_only_and_unsupported_clip_has_quantified_warning() {
    let mut package = issue23_package(vec![issue23_rect("threshold", 0.0, 40.0, 200.0, 120.0)], (1280, 720));
    issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "threshold", [-9525, 40 * 9525, 200 * 9525, 120 * 9525]);
    let opened = document::open_presentation("issue23-threshold".into(), package.save().unwrap()).unwrap();
    let document: Document = serde_json::from_value(opened["document"].clone()).unwrap();
    assert!(document.deck.slides[0].elements[0].visual().unwrap().locked);
    assert!(opened["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str()).any(|warning| warning.contains("clipped read-only") && warning.contains("left=1.000000px")));
    // A flip and an effect leave a rectangle what it is, so it is cut. One that is turned by a degree is not, and it covers a little more; nor is
    // another outline.
    for (label, edit, left, cut) in [("rotation", "<a:xfrm rot=\"60000\">", "17.031914", false), ("outline", "<a:xfrm>", "16.000000", false), ("flip", "<a:xfrm flipH=\"1\">", "16.000000", true), ("opaque-effect", "<a:xfrm>", "16.000000", true)] {
        let mut package = issue23_package(vec![issue23_rect("candidate", 0.0, 40.0, 200.0, 120.0)], (1280, 720));
        issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "candidate", [-16 * 9525, 40 * 9525, 200 * 9525, 120 * 9525]);
        issue23_edit_shape(&mut package, "ppt/slides/slide1.xml", "candidate", |fragment| {
            let value = fragment.replacen("<a:xfrm>", edit, 1);
            match label { "opaque-effect" => value.replace("</p:spPr>", "<a:effectDag/></p:spPr>"), "outline" => value.replace("prst=\"rect\"", "prst=\"ellipse\""), _ => value }
        });
        let bytes = package.save().unwrap(); let opened = document::open_presentation("issue23-unsupported".into(), bytes.clone()).unwrap();
        let document: Document = serde_json::from_value(opened["document"].clone()).unwrap();
        let shown: Vec<_> = document.deck.slides[0].elements.iter().map(|element| (element.bounds(), element.visual().is_some_and(|style| style.locked))).collect();
        assert_eq!(shown, if cut { vec![(("candidate", 0.0, 40.0, 184.0, 120.0), true)] } else { Vec::new() }, "{label}");
        let message = if cut { "clipped read-only" } else { "retained without preview" };
        assert!(opened["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str()).any(|warning| warning.contains("element candidate") && warning.contains(&format!("left={left}px")) && warning.contains(message)), "{label}: {}", opened["warnings"]);
        assert_eq!(save(&document), bytes);
    }
    let table = serde_json::from_value(json!({"type":"table","id":"candidate","x":0,"y":40,"width":200,"height":120,"rows":[["A","B"],["C","D"]],"font_size":16})).unwrap();
    let mut package = issue23_package(vec![table], (1280, 720));
    let path = "ppt/slides/slide1.xml";
    let xml = package.text(path).unwrap().replacen("<p:xfrm>", "<p:xfrm rot=\"60000\">", 1).replacen("<a:off x=\"0\" y=\"381000\"/>", "<a:off x=\"-152400\" y=\"381000\"/>", 1);
    package.replace_part(path, xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap(); let opened = document::open_presentation("issue23-native-frame".into(), bytes.clone()).unwrap();
    assert!(opened["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().is_empty());
    assert!(opened["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str()).any(|warning| warning.contains("element candidate") && warning.contains("left=16.000000px") && warning.contains("rotated native frame")));
    assert_eq!(save(&serde_json::from_value(opened["document"].clone()).unwrap()), bytes);
}

#[test]
fn issue23_subpixel_repair_does_not_relax_preset_font_text_path_or_visual_guards() {
    use aislide_core::model::Element;
    for label in ["preset", "font-family", "font-size", "text", "path", "opacity"] {
        let candidate = match label {
            "font-family" | "font-size" | "text" => serde_json::from_value(json!({"type":"text","id":"candidate","x":0,"y":160,"width":160,"height":80,"text":"TINY","font_size":24,"color":"202525","bold":false,"format":{"font_family":"Aptos"}})).unwrap(),
            "path" => Element::Polygon { visual: None, id: "candidate".into(), x: 0.0, y: 160.0, width: 160.0, height: 80.0, points: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], fill: "112233".into(), stroke: "202525".into(), stroke_width: 0.0 },
            "opacity" => { let mut element = issue23_rect("candidate", 0.0, 160.0, 160.0, 80.0); *element.visual_mut().unwrap() = Some(aislide_core::visual::VisualStyle { opacity: Some(0.5), ..Default::default() }); element },
            _ => issue23_rect("candidate", 0.0, 160.0, 160.0, 80.0),
        };
        let mut package = issue23_package(vec![candidate, issue23_rect("control", 400.0, 40.0, 100.0, 80.0)], (1280, 720));
        issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "candidate", [-1, 160 * 9525, 160 * 9525, 80 * 9525]);
        issue23_edit_shape(&mut package, "ppt/slides/slide1.xml", "candidate", |fragment| {
            let value = match label {
                "preset" => fragment.replace("prst=\"rect\"", "prst=\"not-supported\""),
                "font-family" => fragment.replace("typeface=\"Aptos\"", &format!("typeface=\"{}\"", "A".repeat(200))),
                "font-size" => fragment.replace("sz=\"1800\"", "sz=\"999999\""),
                "text" => fragment.replace("TINY", &"X".repeat(4001)),
                "path" => fragment.replacen("<a:pt x=\"0\" y=\"0\"/>", "<a:pt x=\"999999999999\" y=\"0\"/>", 1),
                _ => fragment.replace("<a:alpha val=\"50000\"/>", "<a:alpha val=\"750000\"/>"),
            };
            assert_ne!(value, fragment, "invalid native fixture {label}"); value
        });
        let bytes = package.save().unwrap(); let opened = document::open_presentation("issue23-invalid-content".into(), bytes.clone()).unwrap();
        let original: Document = serde_json::from_value(opened["document"].clone()).unwrap();
        // More than all of an opacity is all of it, so this one is a rectangle like any other.
        if label == "opacity" {
            let candidate = &original.deck.slides[0].elements[0];
            assert_eq!((candidate.bounds().0, candidate.visual().and_then(|style| style.opacity)), ("candidate", Some(1.0)));
            assert_eq!(save(&original), bytes);
            continue;
        }
        assert_eq!(original.deck.slides[0].elements.len(), 1, "{label}");
        assert_eq!(original.deck.slides[0].elements[0].bounds().0, "control");
        assert!(!opened["warnings"].as_array().unwrap().iter().filter_map(|warning| warning.as_str()).any(|warning| warning.contains("element candidate") && warning.contains("normalized in disposable projection")), "rejected {label} must not be advertised as a normalized projection");
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn issue23_hidden_locks_and_raster_asset_guards_survive_projection() {
    use aislide_core::model::Element;
    let mut candidate = issue23_rect("candidate", 0.0, 160.0, 160.0, 80.0);
    *candidate.visual_mut().unwrap() = Some(aislide_core::visual::VisualStyle { hidden: true, locked: true, ..Default::default() });
    let mut package = issue23_package(vec![candidate], (1280, 720));
    issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "candidate", [-1, 160 * 9525, 160 * 9525, 80 * 9525]);
    let bytes = package.save().unwrap(); let original = open(bytes.clone());
    let style = original.deck.slides[0].elements[0].visual().unwrap(); assert!(style.hidden && style.locked);
    assert!(aislide_core::execute_request(json!({"op":"edit_selection","document":original,"expected_revision":0,"slide_id":original.deck.slides[0].id,"operation":{"op":"translate","ids":["candidate"],"dx":1,"dy":0}})).is_err());
    assert_eq!(save(&original), bytes);
    let mut encoded = std::io::Cursor::new(Vec::new()); image::RgbImage::new(2, 2).write_to(&mut encoded, image::ImageFormat::Png).unwrap();
    let picture: Element = serde_json::from_value(json!({"type":"picture","id":"candidate","x":0,"y":160,"width":160,"height":80,"base64":STANDARD.encode(encoded.into_inner()),"mime_type":"image/png","alt":"Synthetic"})).unwrap();
    for label in ["truncated", "external", "crop"] {
        let mut package = issue23_package(vec![picture.clone(), issue23_rect("control", 400.0, 40.0, 100.0, 80.0)], (1280, 720));
        issue23_set_frame(&mut package, "ppt/slides/slide1.xml", "candidate", [-1, 160 * 9525, 160 * 9525, 80 * 9525]);
        match label {
            "truncated" => { let path = package.parts().keys().find(|path| path.starts_with("ppt/media/")).unwrap().clone(); package.replace_part(&path, package.part(&path).unwrap()[..24].to_vec()).unwrap(); },
            "external" => { let path = "ppt/slides/_rels/slide1.xml.rels"; let xml = package.text(path).unwrap().replace("Target=\"../media/image1.png\"", "Target=\"https://invalid.example/never-fetch.png\" TargetMode=\"External\""); assert!(xml.contains("TargetMode=\"External\"")); package.replace_part(path, xml.into_bytes()).unwrap(); },
            _ => issue23_edit_shape(&mut package, "ppt/slides/slide1.xml", "candidate", |fragment| {
                let value = if fragment.contains("<a:srcRect ") { fragment.replace("<a:srcRect l=\"0\"", "<a:srcRect l=\"100000\"") }
                    else { fragment.replace("<a:stretch>", "<a:srcRect l=\"100000\"/><a:stretch>") };
                assert_ne!(value, fragment, "invalid native crop fixture must change XML"); value
            }),
        }
        let bytes = package.save().unwrap(); let opened = document::open_presentation("issue23-raster-guard".into(), bytes.clone()).unwrap();
        let original: Document = serde_json::from_value(opened["document"].clone()).unwrap();
        assert!(!original.deck.slides[0].elements.iter().any(|element| matches!(element, Element::Picture { .. })), "{label}");
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn issue23_native_projection_keeps_element_budget_and_signed_package_guards() {
    let elements = (0..256).map(|index| issue23_rect(&format!("object-{index}"), 0.0, 40.0, 20.0, 20.0)).collect();
    let mut package = issue23_package(elements, (1280, 720));
    let path = "ppt/slides/slide1.xml"; let xml = package.text(path).unwrap().to_owned();
    let extra = xml[issue23_shape_range(&xml, "object-0")].replace("name=\"object-0\"", "name=\"object-256\"").replace("<p:cNvPr id=\"2\"", "<p:cNvPr id=\"99999\"").replace("<a:off x=\"0\"", "<a:off x=\"-1\"");
    assert!(extra.contains("id=\"99999\""));
    package.replace_part(path, xml.replace("</p:spTree>", &format!("{extra}</p:spTree>")).into_bytes()).unwrap();
    let error = document::open_presentation("issue23-budget".into(), package.save().unwrap()).err().expect("257 native objects must remain over budget").to_string();
    assert!(error.contains("too many") || error.contains("limit"), "{error}");
    let mut parts = Package::open(issue23_native_rects()).unwrap().parts().clone();
    parts.insert("_xmlsignatures/sig1.xml".into(), b"<signature/>".to_vec());
    let bytes = Package::from_parts(parts).unwrap().save().unwrap(); let original = open(bytes.clone());
    assert_eq!(save(&original), bytes);
    let mut deck = original.deck.clone(); deck.title = "Signed edit must reject".into();
    let transaction = Transaction { expected_revision: 0, expected_hash: original.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":deck}])).unwrap() };
    assert!(document::transact(&original, transaction).err().expect("signed package edit must reject").to_string().contains("signed"));
    assert_eq!(save(&original), bytes);
}

#[test]
fn native_topology_add_move_remove_and_undo_retains_unknown_parts() {
    let mut parts = Package::open(save(&source())).unwrap().parts().clone();
    parts.insert("vendor/opaque.bin".into(), vec![1, 2, 3, 4]);
    let mut package = Package::from_parts(parts).unwrap();
    let path = "ppt/slideMasters/slideMaster1.xml";
    let sentinel = "<p:extLst><p:ext uri=\"urn:vendor:retained\"><v:data xmlns:v=\"urn:vendor\" value=\"opaque\"/></p:ext></p:extLst>";
    let xml = package.text(path).unwrap().replace("</p:sldMaster>", &format!("{sentinel}</p:sldMaster>"));
    package.replace_part(path, xml.into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let original = open(bytes.clone());
    assert_eq!(save(&original), bytes);
    let mut deck = original.deck.clone();
    let design = deck.design.as_mut().unwrap();
    design.masters.push(Master { id: "brand-master".into(), name: "Brand master".into(), background: "@accent1".into(), elements: vec![], theme: None });
    design.layouts.push(SlideLayout { id: "brand-layout".into(), name: "Brand layout".into(), master_id: "brand-master".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![] });
    deck.slides[0].layout_id = Some("brand-layout".into());
    let changed = change(&original, deck);
    let output = save(&changed.document);
    let package = Package::open(output.clone()).unwrap();
    assert_eq!(package.part("vendor/opaque.bin").unwrap(), &[1, 2, 3, 4]);
    assert!(package.text(path).unwrap().contains(sentinel));
    let mut numeric = BTreeSet::new();
    for (path, bytes) in package.parts().iter().filter(|(path, _)| path.ends_with(".xml") && (path.contains("slideMasters/") || path.as_str() == "ppt/presentation.xml")) {
        let xml = roxmltree::Document::parse(std::str::from_utf8(bytes).unwrap()).unwrap();
        for node in xml.descendants().filter(|node| ["sldMasterId", "sldLayoutId"].contains(&node.tag_name().name())) {
            assert!(numeric.insert(node.attribute("id").unwrap().to_owned()), "numeric ID collision: {path}");
        }
    }
    let reopened = open(output);
    assert_eq!(reopened.deck.slides[0].layout_id.as_deref(), Some("brand-layout"));
    assert_eq!(reopened.deck.design.as_ref().unwrap().masters.len(), 2);
    let mut moved = reopened.deck.clone();
    let design = moved.design.as_mut().unwrap();
    design.layouts[1].master_id = "brand-master".into();
    design.masters.reverse();
    let moved = open(save(&change(&reopened, moved).document));
    assert_eq!(moved.deck.design.as_ref().unwrap().layouts[1].master_id, "brand-master");
    let mut removed = moved.deck.clone();
    removed.slides[0].layout_id = Some("blank".into());
    let design = removed.design.as_mut().unwrap();
    design.layouts.retain(|layout| layout.id != "brand-layout");
    for layout in &mut design.layouts { layout.master_id = "master-1".into(); }
    design.masters.retain(|master| master.id == "master-1");
    let removed = open(save(&change(&moved, removed).document));
    assert_eq!(removed.deck.design.as_ref().unwrap().masters.len(), 1);
    assert_eq!(removed.deck.design.as_ref().unwrap().layouts.len(), 4);
    let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
    assert_eq!(save(&restored.document), bytes);
}

#[test]
fn deleting_a_referenced_layout_or_master_is_rejected() {
    let document = open(save(&source()));
    let mut deck = document.deck.clone();
    deck.slides[0].layout_id = Some("blank".into());
    deck.design.as_mut().unwrap().layouts.retain(|layout| layout.id != "blank");
    assert!(aislide_core::model::validate_deck(&deck).is_err());
    let mut deck = document.deck.clone();
    deck.design.as_mut().unwrap().masters.clear();
    assert!(aislide_core::model::validate_deck(&deck).is_err());
}

#[test]
fn simultaneous_native_master_layout_and_slide_addition_writes_real_theme_and_art() {
    let original = open(save(&source()));
    let mut deck = original.deck.clone();
    let design = deck.design.as_mut().unwrap();
    design.theme.colors.insert("accent2".into(), "FEDCBA".into());
    design.masters.push(Master { id: "new-master".into(), name: "New & master".into(), background: "@lt1".into(), elements: vec![aislide_core::model::Element::Rect { visual: None, id: "brand-band".into(), x: 0.0, y: 0.0, width: 1280.0, height: 20.0, fill: "@accent2".into() }], theme: None });
    design.layouts.push(SlideLayout { id: "new-layout".into(), name: "New layout".into(), master_id: "new-master".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![] });
    let mut slide = deck.slides[0].clone(); slide.id = "new-slide".into(); slide.layout_id = Some("new-layout".into()); slide.notes = "New speaker notes".into(); deck.slides.push(slide);
    let output = save(&change(&original, deck).document);
    let package = Package::open(output.clone()).unwrap();
    let theme = package.parts().keys().find(|path| path.starts_with("ppt/theme/aislide-theme-")).unwrap();
    assert!(package.text(theme).unwrap().contains("FEDCBA"));
    assert_ne!(theme, "ppt/theme/theme2.xml");
    assert!(package.text("ppt/notesMasters/_rels/notesMaster1.xml.rels").unwrap().contains("../theme/theme2.xml"));
    let reopened = open(output);
    assert_eq!(reopened.deck.slides[1].notes, "New speaker notes");
    assert_eq!(reopened.deck.slides[1].layout_id.as_deref(), Some("new-layout"));
    let master = reopened.deck.design.as_ref().unwrap().masters.iter().find(|master| master.id == "new-master").unwrap();
    assert_eq!(master.elements[0].bounds().0, "brand-band");
}

#[test]
fn different_native_themes_are_retained_and_default_theme_edits_are_owner_scoped() {
    let mut original = source();
    let design = original.deck.design.as_mut().unwrap();
    design.masters.push(Master { id: "second".into(), name: "Second".into(), background: "@lt1".into(), elements: vec![], theme: None });
    design.layouts.push(SlideLayout { id: "second-layout".into(), name: "Second layout".into(), master_id: "second".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![] });
    let original = document::create("topology".into(), original.deck, vec![], vec![], None).unwrap();
    let mut package = Package::open(save(&original)).unwrap();
    let xml = package.text("ppt/theme/theme3.xml").unwrap().replace("087F73", "ABC123");
    package.replace_part("ppt/theme/theme3.xml", xml.clone().into_bytes()).unwrap();
    let document = open(package.save().unwrap());
    assert_eq!(serde_json::to_value(&document.deck.design).unwrap()["masters"][1]["theme"]["colors"]["accent1"], "ABC123");
    let mut deck = document.deck.clone(); deck.title = "Renamed".into();
    let package = Package::open(save(&change(&document, deck).document)).unwrap();
    assert_eq!(package.text("ppt/theme/theme3.xml").unwrap(), xml);
    let mut deck = document.deck.clone(); deck.design.as_mut().unwrap().theme.colors.insert("accent1".into(), "334455".into());
    let result = document::transact(&document, Transaction { expected_revision: 0, expected_hash: document.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":deck}])).unwrap() });
    let updated = Package::open(save(&result.unwrap().document)).unwrap();
    assert_eq!(updated.text("ppt/theme/theme3.xml").unwrap(), xml);
    assert!(updated.text("ppt/theme/theme1.xml").unwrap().contains("334455"));
}

#[test]
fn unknown_relationship_to_a_removed_layout_blocks_deletion() {
    let mut package = Package::open(save(&source())).unwrap();
    let path = "ppt/slides/_rels/slide1.xml.rels";
    let xml = package.text(path).unwrap().replace("</Relationships>", "<Relationship Id=\"rIdVendor\" Type=\"urn:vendor:layout\" Target=\"../slideLayouts/slideLayout4.xml\"/></Relationships>");
    package.replace_part(path, xml.into_bytes()).unwrap();
    let document = open(package.save().unwrap());
    let mut deck = document.deck.clone(); deck.design.as_mut().unwrap().layouts.retain(|layout| layout.id != "section");
    let result = document::transact(&document, Transaction { expected_revision: 0, expected_hash: document.hash.clone(), operations: serde_json::from_value(json!([{"op":"replace","path":"/deck","value":deck}])).unwrap() });
    assert!(matches!(result, Err(aislide_core::Error::Unsupported(_))));
}

#[test]
fn retained_topology_rows_keep_unknown_attributes() {
    let mut package = Package::open(save(&source())).unwrap();
    for (path, tag) in [("ppt/presentation.xml", "sldMasterId"), ("ppt/slideMasters/slideMaster1.xml", "sldLayoutId")] {
        let xml = package.text(path).unwrap().replace(&format!("<p:{tag} id="), &format!("<p:{tag} xmlns:v=\"urn:vendor\" v:retain=\"yes\" id="));
        package.replace_part(path, xml.into_bytes()).unwrap();
    }
    let original = open(package.save().unwrap());
    let mut deck = original.deck.clone();
    let design = deck.design.as_mut().unwrap();
    design.masters.push(Master { id: "extra".into(), name: "Extra".into(), background: "@lt1".into(), elements: vec![], theme: None });
    design.layouts.push(SlideLayout { id: "extra-layout".into(), name: "Extra layout".into(), master_id: "extra".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![] });
    design.layouts.push(SlideLayout { id: "main-extra-layout".into(), name: "Main extra layout".into(), master_id: "master-1".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![] });
    let output = Package::open(save(&change(&original, deck).document)).unwrap();
    for (path, count) in [("ppt/presentation.xml", 1), ("ppt/slideMasters/slideMaster1.xml", 4)] {
        let parsed = roxmltree::Document::parse(output.text(path).unwrap()).unwrap();
        assert_eq!(parsed.descendants().filter(|node| node.attribute(("urn:vendor", "retain")) == Some("yes")).count(), count, "{path}");
    }
}

#[test]
fn layout_assignment_preserves_freeform_objects_with_template_ids() {
    use aislide_core::model::{Element, TextFormat};
    let mut deck = source().deck;
    let slide = &mut deck.slides[0];
    slide.elements.push(Element::Text { visual: None, id: "title".into(), x: 100.0, y: 400.0, width: 200.0, height: 40.0, text: "User content".into(), font_size: 24.0, color: "123456".into(), bold: false, format: TextFormat::default() });
    let slide_id = slide.id.clone();
    let assigned = aislide_core::design::assign_layout_with_options(deck.clone(), &slide_id, "title-content", true).unwrap();
    let retained = assigned.slides[0].elements.iter().find(|element| element.bounds().0 == "title").unwrap();
    assert_eq!(serde_json::to_value(retained).unwrap(), serde_json::to_value(&deck.slides[0].elements[0]).unwrap());
    assert_eq!(assigned.slides[0].elements.len(), 3);
    let repeated = aislide_core::design::assign_layout_with_options(assigned.clone(), &slide_id, "title-content", true).unwrap();
    assert_eq!(serde_json::to_value(repeated).unwrap(), serde_json::to_value(assigned).unwrap());
    // A deck without a design gets one of its page size with its first layout, however narrow the page is.
    deck.design = None; deck.width = 320; deck.height = 720;
    let narrow = aislide_core::design::assign_layout(deck, &slide_id, "title-content").unwrap();
    let layouts = &narrow.design.as_ref().unwrap().layouts;
    assert!(layouts.iter().flat_map(|layout| &layout.elements).all(|element| { let (_, x, _, width, _) = element.bounds(); x >= 0.0 && x + width <= 320.0 }));
}

#[test]
fn authored_master_themes_keep_distinct_fonts_and_owner_scoped_native_edits() {
    let mut deck = source().deck;
    let mut design = serde_json::to_value(deck.design.as_ref().unwrap()).unwrap();
    let mut theme = design["theme"].clone();
    theme["fonts"]["minor"] = json!("Courier New");
    theme["fonts"]["east_asian"] = json!("MS Gothic");
    design["masters"].as_array_mut().unwrap().push(json!({"id":"second","name":"Second","background":"@lt1","elements":[],"theme":theme}));
    design["layouts"].as_array_mut().unwrap().push(json!({"id":"second-layout","name":"Second layout","master_id":"second","elements":[]}));
    deck.design = Some(serde_json::from_value(design).unwrap());
    deck.slides[0].layout_id = Some("second-layout".into());
    let doc = document::create("authored-themes".into(), deck, vec![], vec![], None).unwrap();
    let bytes = save(&doc);
    let original = open(bytes.clone());
    assert_eq!(aislide_core::design::slide_theme(&original.deck.slides[0], original.deck.design.as_ref()).unwrap().fonts.minor, "Courier New");
    let mut updated = original.deck.clone();
    updated.design.as_mut().unwrap().masters[1].theme.as_mut().unwrap().fonts.minor = "Arial".into();
    let before = Package::open(bytes.clone()).unwrap();
    let output = save(&change(&original, updated).document);
    let after = Package::open(output.clone()).unwrap();
    for (path, data) in before.parts().iter().filter(|(path, _)| path.as_str() != "ppt/theme/theme3.xml" && !path.starts_with("customXml/")) {
        assert_eq!(after.part(path).unwrap(), data, "{path}");
    }
    let reopened = open(output);
    assert_eq!(aislide_core::design::slide_theme(&reopened.deck.slides[0], reopened.deck.design.as_ref()).unwrap().fonts.minor, "Arial");
    assert_eq!(save(&original), bytes);
}

/// The words of a cell without a color of their own are white or dark, whichever can be read on its fill in the theme of the slide. A copy of the table is checked
/// against the file with the same theme.
#[test]
fn a_table_on_a_new_slide_is_written_and_copied_with_the_theme_of_its_master() {
    const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    let mut deck = source().deck;
    let mut design = serde_json::to_value(deck.design.as_ref().unwrap()).unwrap();
    let mut theme = design["theme"].clone();
    theme["colors"]["accent3"] = json!("FFF2CC");
    design["masters"].as_array_mut().unwrap().push(json!({"id":"second","name":"Second","background":"@lt1","elements":[],"theme":theme}));
    design["layouts"].as_array_mut().unwrap().push(json!({"id":"second-layout","name":"Second layout","master_id":"second","elements":[]}));
    deck.design = Some(serde_json::from_value(design).unwrap());
    let original = open(save(&document::create("two-themes".into(), deck, vec![], vec![], None).unwrap()));
    let mut deck = original.deck.clone();
    let mut slide = deck.slides[0].clone();
    slide.id = "new-slide".into();
    slide.layout_id = Some(deck.design.as_ref().unwrap().layouts.last().unwrap().id.clone());
    slide.elements = vec![serde_json::from_value(json!({"type":"table","id":"table","x":80,"y":120,"width":600,"height":160,"rows":[["Quay","Ships"],["North","12"]],"font_size":20,
        "format":{"cells":[{"row":0,"column":0,"style":{"fill":"@accent3"}}]}})).unwrap()];
    deck.slides.push(slide);
    let added = change(&original, deck).document;
    // The color of the words in the first cell of each table.
    let colors = |document: &Document| {
        let package = Package::open(save(document)).unwrap();
        let slides: Vec<_> = package.parts().keys().filter(|path| path.starts_with("ppt/slides/") && path.ends_with(".xml")).map(|path| package.text(path).unwrap()).collect();
        slides.into_iter().flat_map(|xml| {
            let parsed = roxmltree::Document::parse(xml).unwrap();
            parsed.descendants().filter(|node| node.has_tag_name((A, "tbl"))).map(|table| {
                let cell = table.descendants().find(|node| node.has_tag_name((A, "tc"))).unwrap();
                let words = cell.descendants().find(|node| node.has_tag_name((A, "rPr"))).unwrap();
                words.descendants().find(|node| node.has_tag_name((A, "schemeClr"))).unwrap().attribute("val").unwrap().to_owned()
            }).collect::<Vec<_>>()
        }).collect::<Vec<_>>()
    };
    assert_eq!(colors(&added), ["dk1"]);
    let copied = aislide_core::execute_request(json!({"op":"edit_elements","document":added,"expected_revision":added.revision,"slide_id":"new-slide","operations":[{"op":"duplicate","id":"table","new_id":"copy"}]})).unwrap();
    assert_eq!(colors(&serde_json::from_value(copied["document"].clone()).unwrap()), ["dk1", "dk1"]);
}

#[test]
fn shared_native_theme_is_cloned_without_losing_unknown_xml_or_other_owner_bytes() {
    let mut deck = source().deck;
    let design = deck.design.as_mut().unwrap();
    design.masters.push(Master { id: "second".into(), name: "Second".into(), background: "@lt1".into(), elements: vec![], theme: None });
    design.layouts.push(SlideLayout { id: "second-layout".into(), name: "Second".into(), master_id: "second".into(), source_id: None, background: None, hide_master_graphics: None, elements: vec![] });
    let mut package = Package::open(aislide_core::pptx::export_pptx(&deck).unwrap()).unwrap();
    let rel = "ppt/slideMasters/_rels/slideMaster2.xml.rels";
    package.replace_part(rel, package.text(rel).unwrap().replace("theme3.xml", "theme1.xml").into_bytes()).unwrap();
    let sentinel = "<a:extLst><a:ext uri=\"urn:vendor:theme\"><v:data xmlns:v=\"urn:vendor\" value=\"preserved\"/></a:ext></a:extLst>";
    package.replace_part("ppt/theme/theme1.xml", package.text("ppt/theme/theme1.xml").unwrap().replace("</a:theme>", &format!("{sentinel}</a:theme>")).into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let original = open(bytes.clone());
    let mut theme = original.deck.design.as_ref().unwrap().theme.clone(); theme.fonts.minor = "Courier New".into();
    let owner = &original.deck.design.as_ref().unwrap().masters[1].id;
    let changed = aislide_core::design::set_master_theme(original.deck.clone(), owner, Some(theme)).unwrap();
    let output = Package::open(save(&change(&original, changed).document)).unwrap();
    assert_eq!(output.part("ppt/theme/theme1.xml").unwrap(), package.part("ppt/theme/theme1.xml").unwrap());
    let clone = output.parts().keys().find(|path| path.starts_with("ppt/theme/aislide-theme-")).unwrap();
    assert!(output.text(clone).unwrap().contains(sentinel));
    assert!(output.text(clone).unwrap().contains("Courier New"));
    assert_eq!(output.part("ppt/slideMasters/_rels/slideMaster1.xml.rels").unwrap(), package.part("ppt/slideMasters/_rels/slideMaster1.xml.rels").unwrap());
    assert_eq!(save(&original), bytes);
}

#[test]
fn extra_same_owner_reference_keeps_original_theme_immutable() {
    let mut package = Package::open(save(&source())).unwrap();
    let path = "ppt/slideMasters/_rels/slideMaster1.xml.rels";
    package.replace_part(path, package.text(path).unwrap().replace("</Relationships>", "<Relationship Id=\"vendor-theme\" Type=\"urn:vendor\" Target=\"../theme/theme1.xml\"/></Relationships>").into_bytes()).unwrap();
    let original = open(package.save().unwrap());
    let mut theme = original.deck.design.as_ref().unwrap().theme.clone(); theme.fonts.minor = "Courier New".into();
    let deck = aislide_core::design::set_master_theme(original.deck.clone(), "master-1", Some(theme)).unwrap();
    let output = Package::open(save(&change(&original, deck).document)).unwrap();
    assert_eq!(output.part("ppt/theme/theme1.xml").unwrap(), package.part("ppt/theme/theme1.xml").unwrap());
    assert!(output.text(path).unwrap().contains("Id=\"vendor-theme\" Type=\"urn:vendor\" Target=\"../theme/theme1.xml\""));
}

#[test]
fn theme_attribute_edits_preserve_unknown_color_transforms_and_other_script_fonts() {
    let mut package = Package::open(save(&source())).unwrap();
    let path = "ppt/theme/theme1.xml";
    let sentinel = "<a:srgbClr val=\"087F73\"><a:alpha val=\"75000\"/></a:srgbClr>";
    let xml = package.text(path).unwrap().replace("<a:srgbClr val=\"087F73\"/>", sentinel).replacen("<a:ea typeface=\"Yu Gothic\"/>", "<a:ea typeface=\"MS Gothic\"/>", 1);
    assert!(xml.contains(sentinel));
    package.replace_part(path, xml.into_bytes()).unwrap();
    let original = open(package.save().unwrap());
    let mut theme = original.deck.design.as_ref().unwrap().theme.clone();
    theme.colors.insert("accent1".into(), "ABC123".into()); theme.fonts.minor = "Courier New".into();
    let deck = aislide_core::design::set_master_theme(original.deck.clone(), "master-1", Some(theme)).unwrap();
    let output = Package::open(save(&change(&original, deck).document)).unwrap();
    assert!(output.text(path).unwrap().contains(&sentinel.replace("087F73", "ABC123")));
    assert!(output.text(path).unwrap().contains("<a:ea typeface=\"MS Gothic\"/>"));
}

/// Black and white of the themes of PowerPoint are colors of the system: a name, and what it stood for when the file was saved. Programs go by the name.
#[test]
fn a_changed_theme_color_does_not_keep_the_name_of_a_system_color() {
    let mut package = Package::open(save(&source())).unwrap();
    let path = "ppt/theme/theme1.xml";
    let mut xml = package.text(path).unwrap().to_owned();
    for (slot, color) in [("dk1", "<a:sysClr val=\"windowText\" lastClr=\"010203\"/>"), ("lt1", "<a:sysClr val=\"window\" lastClr=\"FFFFFF\"/>")] {
        let (start, end) = (xml.find(&format!("<a:{slot}>")).unwrap() + slot.len() + 4, xml.find(&format!("</a:{slot}>")).unwrap());
        xml.replace_range(start..end, color);
    }
    package.replace_part(path, xml.into_bytes()).unwrap();
    let original = open(package.save().unwrap());
    let mut theme = original.deck.design.as_ref().unwrap().theme.clone();
    assert_eq!([theme.colors["dk1"].as_str(), theme.colors["lt1"].as_str()], ["010203", "FFFFFF"]);
    theme.colors.insert("dk1".into(), "1D2B3A".into());
    let deck = aislide_core::design::set_master_theme(original.deck.clone(), "master-1", Some(theme)).unwrap();
    let saved = save(&change(&original, deck).document);
    let output = Package::open(saved.clone()).unwrap();
    let theme = output.text(path).unwrap();
    assert!(!theme.contains("windowText") && theme.contains("val=\"1D2B3A\""), "{theme}");
    assert!(theme.contains("<a:sysClr val=\"window\" lastClr=\"FFFFFF\"/>"), "a color that did not change stays as it is: {theme}");
    assert_eq!(open(saved).deck.design.unwrap().theme.colors["dk1"], "1D2B3A");
}

#[test]
fn default_theme_application_does_not_rebind_explicit_master_content() {
    let mut deck = source().deck;
    let design = deck.design.as_mut().unwrap();
    let theme = design.theme.clone();
    design.masters[0].theme = Some(theme.clone());
    deck.slides[0].elements = vec![serde_json::from_value(json!({"type":"text","id":"explicit","x":40,"y":40,"width":600,"height":80,"text":"Retain literal styling","font_size":24,"color":"202525","bold":false})).unwrap()];
    let before = serde_json::to_value(&deck.slides).unwrap();
    let mut replacement = theme; replacement.colors.insert("dk1".into(), "ABCDEF".into());
    let updated = aislide_core::design::apply_theme(deck, replacement).unwrap();
    assert_eq!(serde_json::to_value(&updated.slides).unwrap(), before);
}

#[test]
fn native_field_instances_keep_inheritance_and_local_geometry_controls() {
    use aislide_core::{fields::{DesignField, DesignFieldKind}, model::Element};
    let mut deck = source().deck;
    for index in 2..=4 {
        let mut slide = deck.slides[0].clone();
        slide.id = format!("slide-{index}");
        deck.slides.push(slide);
    }
    let mut deck = aislide_core::fields::set_design_field(deck, DesignField { master_id: "master-1".into(), layout_id: Some("blank".into()), kind: DesignFieldKind::SlideNumber, reference_date: "2026-09-18".into(), text: String::new() }).unwrap();
    if let Element::Text { x, format, .. } = &mut deck.slides[2].elements[0] { *x = 700.0; format.inherit_layout = false; }
    if let Element::Text { font_size, format, .. } = &mut deck.slides[3].elements[0] { *font_size = 28.0; format.inherit_layout = false; }
    let mut package = Package::open(aislide_core::pptx::export_pptx(&deck).unwrap()).unwrap();
    for path in ["ppt/slides/slide1.xml", "ppt/slides/slide2.xml"] {
        let xml = package.text(path).unwrap().replace("<a:p>", "<a:p xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\" a14:paraId=\"00000042\">")
            .replace("</a:fld>", "<a:extLst><a:ext uri=\"urn:field-instance\"><v:keep xmlns:v=\"urn:vendor\"/></a:ext></a:extLst></a:fld>");
        package.replace_part(path, xml.into_bytes()).unwrap();
    }
    let original = open(package.save().unwrap());
    for slide in &original.deck.slides[..2] {
        assert!(matches!(&slide.elements[0], Element::Text { format, .. } if format.inherit_layout));
    }
    assert!(matches!(&original.deck.slides[3].elements[0], Element::Text { format, .. } if !format.inherit_layout));
    let before: Vec<_> = original.deck.slides.iter().map(|slide| match &slide.elements[0] { Element::Text { format, .. } => format.paragraphs.clone(), _ => panic!() }).collect();
    let mut updated = original.deck.clone();
    let layout_id = updated.slides[0].layout_id.clone().unwrap();
    let mut design = updated.design.clone().unwrap();
    let layout = design.layouts.iter_mut().find(|layout| layout.id == layout_id).unwrap();
    if let Element::Text { x, .. } = &mut layout.elements[0] { *x = 900.0; }
    updated = aislide_core::design::update_design(updated, design).unwrap();
    let changed = change(&original, updated);
    let output = save(&changed.document);
    let saved = Package::open(output.clone()).unwrap();
    for path in ["ppt/slides/slide1.xml", "ppt/slides/slide2.xml"] { assert_eq!(saved.part(path).unwrap(), package.part(path).unwrap()); }
    let reopened = open(output);
    for (index, slide) in reopened.deck.slides.iter().enumerate() {
        assert_eq!(slide.elements[0].bounds().1, if index == 2 { 700.0 } else if index == 3 { original.deck.slides[3].elements[0].bounds().1 } else { 900.0 });
        if let Element::Text { format, .. } = &slide.elements[0] { assert_eq!(format.paragraphs, before[index]); }
    }
    assert_ne!(before[0][0].runs[0].field, before[1][0].runs[0].field);
    let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
    assert_eq!(save(&restored.document), save(&original));
}

#[test]
fn auxiliary_notes_and_handout_masters_are_native_independent_and_editable() {
    let original = open(save(&source()));
    let mut value = serde_json::to_value(&original.deck).unwrap();
    let master = json!({"name":"Auxiliary page","background":"@lt1","theme":value["design"]["theme"],"elements":[{"type":"text","id":"aux-title","x":50,"y":60,"width":500,"height":50,"text":"Notes & handouts","font_size":24,"color":"@accent1","bold":false}]});
    value["auxiliary_design"] = json!({"width":720,"height":960,"notes_master":master,"handout_master":master});
    let changed = change(&original, serde_json::from_value(value).unwrap());
    let output = save(&changed.document);
    let package = Package::open(output.clone()).unwrap();
    assert!(package.text("ppt/presentation.xml").unwrap().contains("handoutMasterIdLst"));
    assert!(package.text("[Content_Types].xml").unwrap().contains("handoutMaster+xml"));
    let reopened = open(output);
    let mut value = serde_json::to_value(&reopened.deck).unwrap();
    assert_eq!(value["auxiliary_design"]["notes_master"]["elements"][0]["text"], "Notes & handouts");
    assert_eq!(value["auxiliary_design"]["handout_master"]["elements"][0]["text"], "Notes & handouts");
    assert_eq!(value["design"]["masters"].as_array().unwrap().len(), 1);
    value["auxiliary_design"]["handout_master"]["elements"][0]["x"] = json!(80);
    value["auxiliary_design"]["handout_master"]["theme"]["colors"]["accent1"] = json!("ABCDEF");
    let moved = open(save(&change(&reopened, serde_json::from_value(value).unwrap()).document));
    let moved = serde_json::to_value(&moved.deck).unwrap();
    assert_eq!(moved["auxiliary_design"]["handout_master"]["elements"][0]["x"], 80.0);
    assert_eq!(moved["auxiliary_design"]["notes_master"]["elements"][0]["x"], 50.0);
    assert_eq!(moved["auxiliary_design"]["handout_master"]["theme"]["colors"]["accent1"], "ABCDEF");
    let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
    assert_eq!(save(&restored.document), save(&original));
}

/// The master of the notes is written by the rules of a slide: what the deck does not have stays on the shape that it stood on, a line keeps its place in a
/// group with coordinates of its own, and a turn that comes with a new container is not lost.
#[test]
fn a_notes_master_is_edited_like_a_slide() {
    const PATH: &str = "ppt/notesMasters/notesMaster1.xml";
    let shape = |id: u32| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="DDEEFF"/></a:solidFill></p:spPr></p:sp>"#);
    let unread = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="99" name="Unread"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="952500" cy="952500"/></p:xfrm><a:graphic><a:graphicData uri="urn:synthetic"/></a:graphic></p:graphicFrame>"#;
    let line = r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="96" name="Line"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off x="1905000" y="1905000"/><a:ext cx="952500" cy="0"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="19050"><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:ln></p:spPr></p:cxnSp>"#;
    let group = format!(r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="95" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="952500" y="3810000"/><a:ext cx="1905000" cy="952500"/><a:chOff x="952500" y="1428750"/><a:chExt cx="1905000" cy="952500"/></a:xfrm></p:grpSpPr>{line}</p:grpSp>"#);
    let mut package = Package::open(save(&source())).unwrap();
    let xml = package.text(PATH).unwrap().to_owned();
    let (start, end) = (xml.find("</p:grpSpPr>").unwrap() + "</p:grpSpPr>".len(), xml.find("</p:spTree>").unwrap());
    package.replace_part(PATH, format!("{}{}{unread}{}{}{group}{}", &xml[..start], shape(92), shape(93), shape(94), &xml[end..]).into_bytes()).unwrap();
    let original = open(package.save().unwrap());
    let master = |document: &Document| serde_json::to_value(&document.deck).unwrap()["auxiliary_design"]["notes_master"].clone();
    assert_eq!(master(&original)["elements"].as_array().unwrap().iter().map(|element| element["type"].as_str().unwrap()).collect::<Vec<_>>(), ["shape", "shape", "shape", "group"]);
    let edited = |edit: &dyn Fn(&mut Vec<serde_json::Value>)| {
        let mut value = serde_json::to_value(&original.deck).unwrap();
        edit(value["auxiliary_design"]["notes_master"]["elements"].as_array_mut().unwrap());
        let bytes = save(&change(&original, serde_json::from_value(value).unwrap()).document);
        (Package::open(bytes.clone()).unwrap().text(PATH).unwrap().to_owned(), master(&open(bytes))["elements"].clone())
    };

    let (xml, _) = edited(&|elements| elements[..3].rotate_right(1));
    let names: Vec<_> = xml.split("<p:cNvPr ").skip(2).map(|rest| rest.split("name=\"").nth(1).unwrap().split('"').next().unwrap()).collect();
    assert_eq!(names, ["Shape 94", "Shape 92", "Unread", "Shape 93", "Group", "Line"]);

    // A route of its own is written as a whole, among the coordinates of the group.
    let (_, elements) = edited(&|elements| { let line = &mut elements[3]["children"][0]; line["height"] = json!(50.0); line["routing"] = json!({"points":[[0.0,0.0],[0.25,0.75],[1.0,1.0]],"custom":true}); });
    let line = &elements[3]["children"][0];
    assert_eq!([&line["x"], &line["y"], &line["width"], &line["height"]], [&json!(100.0), &json!(50.0), &json!(100.0), &json!(50.0)], "{line}");

    let (_, elements) = edited(&|elements| {
        let mut child = elements.remove(0);
        for (field, value) in [("x", 0.0), ("y", 0.0), ("rotation", 30.0)] { child[field] = json!(value); }
        elements.insert(0, json!({"type":"group","id":"new-group","x":300.0,"y":300.0,"width":200.0,"height":100.0,"view_width":200.0,"view_height":100.0,"children":[child]}));
    });
    assert_eq!(elements[0]["children"][0]["rotation"], 30.0, "{elements}");
}

#[test]
fn auxiliary_native_edits_retain_notes_styles_extensions_and_shared_themes() {
    let mut package = Package::open(save(&source())).unwrap();
    let path = "ppt/notesMasters/notesMaster1.xml";
    let sentinel = "<p:notesStyle><a:lvl1pPr marL=\"42\"><a:defRPr sz=\"1300\"/></a:lvl1pPr></p:notesStyle><p:extLst><p:ext uri=\"urn:auxiliary-test\"><v:data xmlns:v=\"urn:vendor\"/></p:ext></p:extLst>";
    package.replace_part(path, package.text(path).unwrap().replace("</p:notesMaster>", &format!("{sentinel}</p:notesMaster>")).into_bytes()).unwrap();
    let rels = "ppt/notesMasters/_rels/notesMaster1.xml.rels";
    package.replace_part(rels, package.text(rels).unwrap().replace("theme2.xml", "theme1.xml").replace("</Relationships>", "<Relationship Id=\"vendor\" Type=\"urn:vendor\" Target=\"../theme/theme1.xml\"/></Relationships>").into_bytes()).unwrap();
    let bytes = package.save().unwrap();
    let original = open(bytes.clone());
    assert_eq!(save(&original), bytes);
    let mut value = serde_json::to_value(&original.deck).unwrap();
    value["auxiliary_design"]["notes_master"]["name"] = json!("Edited notes master");
    value["auxiliary_design"]["notes_master"]["theme"]["colors"]["accent1"] = json!("ABCDEF");
    let changed = change(&original, serde_json::from_value(value).unwrap());
    let updated = Package::open(save(&changed.document)).unwrap();
    assert!(updated.text(path).unwrap().contains(sentinel));
    assert_eq!(updated.part("ppt/theme/theme1.xml").unwrap(), package.part("ppt/theme/theme1.xml").unwrap());
    assert!(updated.text(rels).unwrap().contains("Id=\"vendor\" Type=\"urn:vendor\" Target=\"../theme/theme1.xml\""));
    for (path, content) in package.parts().iter().filter(|(path, _)| path.starts_with("ppt/slides/") || path.starts_with("ppt/notesSlides/")) { assert_eq!(updated.part(path).unwrap(), content, "{path}"); }
    let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
    assert_eq!(save(&restored.document), bytes);
}
/// Gives a theme an accent color as a file can name it.
fn accented(package: &mut Package, path: &str, color: &str) {
    let xml = package.text(path).unwrap().to_owned();
    let (before, rest) = xml.split_once("<a:accent1>").unwrap();
    package.replace_part(path, format!("{before}<a:accent1>{color}{}", &rest[rest.find("</a:accent1>").unwrap()..]).into_bytes()).unwrap();
}

/// A file can name a color as shares of light, by its hue or by its name, in the theme of the notes and of the handouts as in that of the slides.
#[test]
fn the_masters_of_notes_and_handouts_have_the_colors_of_their_themes_however_the_file_names_them() {
    let first = open(save(&source()));
    let mut value = serde_json::to_value(&first.deck).unwrap();
    let master = json!({"name":"Auxiliary page","background":"@lt1","theme":value["design"]["theme"],"elements":[{"type":"text","id":"aux-title","x":50,"y":60,"width":500,"height":50,"text":"Notes","font_size":24,"color":"@accent1","bold":false}]});
    value["auxiliary_design"] = json!({"width":720,"height":960,"notes_master":master,"handout_master":master});
    let plain = Package::open(save(&change(&first, serde_json::from_value(value).unwrap()).document)).unwrap();
    let rels = |kind: &str| plain.parts().keys().find(|path| path.starts_with(&format!("ppt/{kind}Masters/_rels/"))).unwrap().to_owned();
    let theme = |kind: &str| { let xml = plain.text(&rels(kind)).unwrap(); let name = xml.split("theme/").last().unwrap(); format!("ppt/theme/{}", &name[..name.find('"').unwrap()]) };
    let reading = |document: &Document| serde_json::to_value(document).unwrap()["origin"].get("reading").cloned();
    // What earlier versions can read stays theirs.
    assert_eq!(reading(&open(plain.save().unwrap())), None);
    for (color, shown) in [("<a:scrgbClr r=\"100000\" g=\"0\" b=\"21586\"/>", "FF0080"), ("<a:hslClr hue=\"14400000\" sat=\"100000\" lum=\"50000\"/>", "0000FF"), ("<a:prstClr val=\"red\"/>", "FF0000"), ("<a:srgbClr val=\"FF0000\"><a:lumMod val=\"50000\"/></a:srgbClr>", "800000")] {
        for kind in ["notes", "handout"] {
            for shared in [false, true] {
                let mut package = Package::open(plain.save().unwrap()).unwrap();
                let slides = "ppt/theme/theme1.xml";
                if shared {
                    let path = rels(kind); let own = theme(kind);
                    let changed = package.text(&path).unwrap().replace(own.rsplit('/').next().unwrap(), "theme1.xml");
                    package.replace_part(&path, changed.into_bytes()).unwrap();
                    accented(&mut package, slides, color);
                } else { accented(&mut package, &theme(kind), color); }
                let (what, bytes) = (format!("{color} {kind} {shared}"), package.save().unwrap());
                let document = open(bytes.clone());
                let mut value = serde_json::to_value(&document.deck).unwrap();
                let place = format!("/auxiliary_design/{kind}_master/theme/colors/accent1");
                assert_eq!((value.pointer(&place).unwrap(), value["design"]["theme"]["colors"]["accent1"] == shown), (&json!(shown), shared), "{what}");
                assert_eq!(reading(&document), Some(json!(2)), "{what}");
                assert_eq!(save(&document), bytes, "{what}: unchanged");
                // Another color for this master only.
                *value.pointer_mut(&place).unwrap() = json!("ABCDEF");
                let changed = change(&document, serde_json::from_value(value).unwrap());
                let reopened = serde_json::to_value(&open(save(&changed.document)).deck).unwrap();
                assert_eq!((reopened.pointer(&place).unwrap(), &reopened["design"]["theme"]), (&json!("ABCDEF"), &serde_json::to_value(&document.deck).unwrap()["design"]["theme"]), "{what}");
                let restored = document::undo(&changed.document, changed.document.revision, changed.receipt.unwrap()).unwrap();
                assert_eq!(save(&restored.document), bytes, "{what}: undone");
            }
        }
    }
}

/// A document says which reading of its file it holds, also where only the page of the notes is another one. Otherwise the next edit of a document of the
/// first reading writes that page anew.
#[test]
fn a_document_names_the_reading_of_its_notes_master() {
    let path = "ppt/notesMasters/notesMaster1.xml";
    let shape = |look: &str, text: &str| format!("<p:sp><p:nvSpPr><p:cNvPr id=\"90\" name=\"Added\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"600000\" y=\"600000\"/><a:ext cx=\"3000000\" cy=\"900000\"/></a:xfrm>{look}<a:noFill/><a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/>{text}</p:txBody></p:sp>");
    let (rect, run) = ("<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>", "<a:r><a:rPr lang=\"en-US\" sz=\"1200\"><a:solidFill><a:srgbClr val=\"202525\"/></a:solidFill></a:rPr><a:t>One</a:t></a:r>");
    for (what, added, other) in [
        ("plain", shape(rect, &format!("<a:p>{run}</a:p>")), false),
        ("a bullet with a color", shape(rect, &format!("<a:p><a:pPr marL=\"152400\" indent=\"-106680\"><a:buClr><a:srgbClr val=\"FF0000\"/></a:buClr><a:buChar char=\"•\"/></a:pPr>{run}</a:p>")), true),
        ("a hexagon", shape("<a:prstGeom prst=\"hexagon\"><a:avLst><a:gd name=\"adj\" fmla=\"val 40000\"/><a:gd name=\"vf\" fmla=\"val 115470\"/></a:avLst></a:prstGeom>", &format!("<a:p>{run}</a:p>")), true),
    ] {
        let mut package = Package::open(save(&source())).unwrap();
        let xml = package.text(path).unwrap().replace("</p:spTree>", &format!("{added}</p:spTree>"));
        package.replace_part(path, xml.clone().into_bytes()).unwrap();
        let bytes = package.save().unwrap();
        let document = open(bytes.clone());
        assert_eq!(serde_json::to_value(&document).unwrap()["origin"].get("reading"), other.then_some(&json!(2)), "{what}");
        assert_eq!(save(&document), bytes, "{what}: unchanged");
        let mut value = serde_json::to_value(&document.deck).unwrap();
        value["slides"][0]["title"] = json!("Another title");
        let changed = Package::open(save(&change(&document, serde_json::from_value(value).unwrap()).document)).unwrap();
        assert_eq!(changed.text(path).unwrap(), xml, "{what}: after an edit of a slide");
    }
}

/// A saved file with a master of its own before the others, which has the layouts `brand-layout`, with a shape, and `brand-second`. The parts of all three
/// have the names that PowerPoint gives them.
fn branded() -> Vec<u8> {
    let original = open(save(&source()));
    let mut deck = original.deck.clone();
    let design = deck.design.as_mut().unwrap();
    design.masters.push(Master { id: "brand-master".into(), name: "Brand master".into(), background: "@accent1".into(), elements: vec![], theme: None });
    for (id, elements) in [("brand-second", vec![]), ("brand-layout", vec![aislide_core::model::Element::Rect { visual: None, id: "band".into(), x: 0.0, y: 0.0, width: 1280.0, height: 20.0, fill: "@accent2".into() }])] {
        design.layouts.insert(0, SlideLayout { id: id.into(), name: format!("Name of {id}"), master_id: "brand-master".into(), source_id: None, background: None, hide_master_graphics: None, elements });
    }
    let package = Package::open(save(&change(&original, deck).document)).unwrap();
    let names = [("aislide-master-1.xml", "slideMaster2.xml"), ("aislide-layout-1.xml", "slideLayout5.xml"), ("aislide-layout-2.xml", "slideLayout6.xml")];
    let renamed = |text: &str| names.iter().fold(text.to_owned(), |text, (from, to)| text.replace(from, to));
    for (_, to) in names { assert!(!package.parts().keys().any(|path| path.ends_with(to))); }
    let parts = package.parts().iter().map(|(path, bytes)| {
        let relations = path.ends_with(".rels") || path == "[Content_Types].xml";
        (renamed(path), if relations { renamed(std::str::from_utf8(bytes).unwrap()).into_bytes() } else { bytes.clone() })
    }).collect();
    Package::from_parts(parts).unwrap().save().unwrap()
}

fn layout_ids(document: &Document) -> Vec<&str> { document.deck.design.as_ref().unwrap().layouts.iter().map(|layout| layout.id.as_str()).collect() }

/// The numbers of the layouts by the paths of their parts.
fn layout_numbers(package: &Package) -> std::collections::BTreeMap<String, u32> {
    let mut numbers = std::collections::BTreeMap::new();
    for master in package.parts().keys().filter(|path| path.starts_with("ppt/slideMasters/") && path.ends_with(".xml")) {
        let relations = package.text(&format!("ppt/slideMasters/_rels/{}.rels", master.rsplit('/').next().unwrap())).unwrap();
        let relations = roxmltree::Document::parse(relations).unwrap();
        let parsed = roxmltree::Document::parse(package.text(master).unwrap()).unwrap();
        for row in parsed.descendants().filter(|node| node.tag_name().name() == "sldLayoutId") {
            let id = row.attributes().find(|attribute| attribute.name() == "id" && attribute.namespace().is_some()).unwrap().value();
            let target = relations.descendants().find(|node| node.attribute("Id") == Some(id)).unwrap().attribute("Target").unwrap();
            numbers.insert(format!("ppt/slideLayouts/{}", target.rsplit('/').next().unwrap()), row.attribute("id").unwrap().parse().unwrap());
        }
    }
    numbers
}

#[test]
fn masters_and_layouts_keep_ids_and_order_under_the_file_names_of_powerpoint() {
    let file = branded();
    let document = open(file.clone());
    assert_eq!(document.deck.design.as_ref().unwrap().masters.iter().map(|master| master.id.as_str()).collect::<Vec<_>>()[1], "brand-master");
    let ids = layout_ids(&document);
    assert_eq!((ids.len(), &ids[..2]), (6, &["brand-layout", "brand-second"][..]));
    assert_eq!(ids[2..], layout_ids(&open(save(&source())))[..]);
    assert_eq!(document.deck.design.as_ref().unwrap().layouts[0].source_id.as_deref(), Some("ppt/slideLayouts/slideLayout5.xml"));
    assert_eq!(save(&document), file, "a save without an edit");
}

#[test]
fn a_layout_that_powerpoint_deleted_is_gone_and_its_number_with_it() {
    let package = Package::open(branded()).unwrap();
    let mut parts = package.parts().clone();
    // The slide stands on the first layout, and PowerPoint deletes none that is in use.
    let path = package.parts().keys().find(|path| path.starts_with("ppt/slideLayouts/slideLayout") && package.text(path).unwrap().contains("Name of brand-second")).unwrap().clone();
    let number = layout_numbers(&package)[&path];
    let name = path.rsplit('/').next().unwrap().to_owned();
    let without = |xml: &str, gone: &dyn Fn(&roxmltree::Node) -> bool| {
        let range = roxmltree::Document::parse(xml).unwrap().descendants().find(|node| gone(node)).unwrap().range();
        format!("{}{}", &xml[..range.start], &xml[range.end..])
    };
    for (path, xml) in [
        ("[Content_Types].xml", without(package.text("[Content_Types].xml").unwrap(), &|node| node.attribute("PartName").is_some_and(|part| part.ends_with(&format!("/{name}"))))),
        ("ppt/slideMasters/slideMaster2.xml", without(package.text("ppt/slideMasters/slideMaster2.xml").unwrap(), &|node| node.tag_name().name() == "sldLayoutId" && node.attribute("id") == Some(number.to_string().as_str()))),
        ("ppt/slideMasters/_rels/slideMaster2.xml.rels", without(package.text("ppt/slideMasters/_rels/slideMaster2.xml.rels").unwrap(), &|node| node.attribute("Target").is_some_and(|target| target.ends_with(&format!("/{name}"))))),
    ] { parts.insert(path.to_owned(), xml.into_bytes()); }
    parts.retain(|part, _| *part != path && *part != format!("ppt/slideLayouts/_rels/{name}.rels"));
    let file = Package::from_parts(parts).unwrap().save().unwrap();
    let document = open(file.clone());
    let ids = layout_ids(&document);
    assert_eq!((ids.len(), ids[0]), (5, "brand-layout"));
    assert_eq!(save(&document), file, "a save without an edit");

    let mut deck = document.deck.clone();
    deck.design.as_mut().unwrap().layouts.push(SlideLayout { id: "another".into(), name: "Another".into(), master_id: "brand-master".into(), source_id: None, background: None, hide_master_graphics: None,
        elements: vec![aislide_core::model::Element::Rect { visual: None, id: "another-band".into(), x: 0.0, y: 0.0, width: 1280.0, height: 20.0, fill: "@accent2".into() }] });
    let saved = save(&change(&document, deck).document);
    assert!(!layout_numbers(&Package::open(saved.clone()).unwrap()).values().any(|other| *other == number));
    let again = open(saved);
    assert_eq!(layout_ids(&again), [&layout_ids(&document)[..], &["another"]].concat());
    assert_eq!(again.deck.design.as_ref().unwrap().layouts[5].elements[0].bounds().0, "another-band");
}

/// Another program can delete a layout and give its number to a new one.
#[test]
fn a_layout_with_the_number_of_another_one_does_not_get_its_id() {
    let mut package = Package::open(branded()).unwrap();
    let path = package.parts().keys().find(|path| path.starts_with("ppt/slideLayouts/slideLayout") && package.text(path).unwrap().contains("name=\"band\"")).unwrap().clone();
    let created = "<p:extLst><p:ext uri=\"{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}\"><p14:creationId xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" val=\"7\"/></p:ext></p:extLst></p:cSld>";
    let xml = package.text(&path).unwrap().replace("name=\"band\"", "name=\"Foreign\"").replace("</p:cSld>", created);
    package.replace_part(&path, xml.into_bytes()).unwrap();
    let file = package.save().unwrap();
    let document = open(file.clone());
    let layout = &document.deck.design.as_ref().unwrap().layouts[0];
    assert_eq!((layout.name.as_str(), layout.elements[0].bounds().0), ("Name of brand-layout", "Foreign"));
    assert!(layout_ids(&document).iter().all(|id| *id != "brand-layout"));
    assert_eq!(save(&document), file, "a save without an edit");
}
