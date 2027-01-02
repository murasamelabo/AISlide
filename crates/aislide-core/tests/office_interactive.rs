use aislide_core::execute_request;
use serde_json::json;
use base64::{Engine, engine::general_purpose::STANDARD};
use aislide_core::package::Package;

#[test]
fn interactive_titles_are_required_even_when_the_visible_title_is_hidden() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    for entry in catalog["presets"].as_array().unwrap().iter().filter(|entry|entry["category"]=="interactive") {
        for appearance in ["plain","showcase"] {
            for show_title in [true,false] {
                for title in [""," \t\n ","\u{3000}"] {
                    let mut spec=entry["example"].clone();
                    spec["title"]=json!(title);
                    spec["data"]["spec"]["appearance"]=json!(appearance);
                    spec["layout"]=json!({"x":0,"y":0,"width":1280,"height":720,"show_title":show_title});
                    for op in ["create_part","preview_interactive","compile_interactive"] {
                        let error=execute_request(json!({"op":op,"id":"blank-title","spec":spec})).expect_err("blank interactive title must not produce an unusable runtime");
                        assert!(error.to_string().contains("interactive.title"),"{op}: {error}");
                    }
                }
            }
        }
    }
}

#[test]
fn showcase_dashboard_heading_does_not_invent_a_count_unit() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let original=&catalog["presets"].as_array().unwrap().iter().find(|entry|entry["id"]=="interactive/dashboard").unwrap()["example"];
    for unit in ["件","%","円","USD",""] {
        for scale in ["linear","logarithmic"] {
            let mut spec=original.clone();
            spec["data"]["spec"]["appearance"]=json!("showcase");
            spec["data"]["spec"]["initial_state"]["scale"]=json!(scale);
            spec["layout"]=json!({"x":0,"y":0,"width":1280,"height":720,"show_title":true});
            for item in spec["data"]["spec"]["items"].as_array_mut().unwrap() {item["unit"]=json!(unit);}
            let view=execute_request(json!({"op":"create_part","id":"units","spec":spec})).unwrap();
            let texts:Vec<_>=view["children"].as_array().unwrap().iter().filter_map(|child|child["text"].as_str()).collect();
            assert!(!texts.iter().any(|text|text.starts_with("件数 /")),"unit {unit}: {texts:?}");
            assert!(texts.contains(&if scale=="linear" {"線形スケール"} else {"対数スケール log(1 + 値)"}));
            if !unit.is_empty() {assert!(texts.iter().any(|text|text.ends_with(&format!(" {unit}"))));}
        }
    }
}

#[test]
fn javascript_lab_export_accepts_only_explicit_trusted_kinds_and_preserves_source() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut spec=catalog["presets"].as_array().unwrap().iter().find(|entry|entry["id"]=="interactive/summary").unwrap()["example"].clone();
    spec["data"]["spec"]["appearance"]=json!("showcase");
    spec["title"]=json!("JavaScript実験 </script>");
    spec["layout"]=json!({"x":0,"y":0,"width":1280,"height":720,"show_title":true});
    let document=execute_request(json!({"op":"create_presentation","id":"js-lab","title":"Synthetic JavaScript lab","setup":{"design_preset":"none"}})).unwrap();
    let inserted=execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"lab","spec":spec})).unwrap();
    let document=&inserted["document"];
    let before=execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    for kind in ["simulator","network","priority","playback","comparison","quiz","explorer","canvas"] {
        let request=json!({"op":"export_copilot_interactive","document":document,"acknowledged_experimental":true,
            "javascript_labs":[{"slide_id":"slide-1","element_id":"lab","kind":kind}]});
        let result=execute_request(request).unwrap();
        assert_eq!(result["javascript_lab_components"],1);
        let package=Package::open(STANDARD.decode(result["base64"].as_str().unwrap()).unwrap()).unwrap();
        let xml=roxmltree::Document::parse(package.text("ppt/webextensions/webextension1.xml").unwrap()).unwrap();
        let html:String=serde_json::from_str(xml.descendants().find(|node|node.tag_name().name()=="property").unwrap().attribute("value").unwrap()).unwrap();
        assert!(html.contains("function mountJavascriptLab"));
        assert!(html.contains(&format!("\"kind\":\"{kind}\"")));
        assert!(html.contains("\\u003c/script\\u003e"));
        assert_eq!(html.matches("</script>").count(),1);
        assert!(html.contains("connect-src 'none'"));
        assert!(!html.contains("export function mountJavascriptLab"));
        assert!(!html.contains("appsforoffice.microsoft.com"));
        assert!(html.contains("\"canvas\":{\"height\":720.0,\"width\":1280.0}"));
    }
    for selections in [
        json!([{"slide_id":"slide-1","element_id":"lab","kind":"arbitrary_script"}]),
        json!([{"slide_id":"slide-1","element_id":"missing","kind":"simulator"}]),
        json!([{"slide_id":"slide-1","element_id":"lab","kind":"simulator","javascript":"alert(1)"}]),
        json!([{"slide_id":"slide-1","element_id":"lab","kind":"simulator"},{"slide_id":"slide-1","element_id":"lab","kind":"canvas"}]),
    ] {
        assert!(execute_request(json!({"op":"export_copilot_interactive","document":document,"acknowledged_experimental":true,"javascript_labs":selections})).is_err());
    }
    assert_eq!(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"],before["base64"]);
    let mut four_three=spec.clone();
    four_three["layout"]=json!({"x":0,"y":0,"width":1200,"height":900,"show_title":true});
    let target=execute_request(json!({"op":"new_document","id":"four-three-lab","deck":{"version":1,"title":"4:3 lab","width":1200,"height":900,
        "slides":[{"id":"slide-1","title":"4:3 lab","background":"FFFFFF","notes":"","elements":[]}]}})).unwrap();
    let inserted=execute_request(json!({"op":"insert_part","document":target,"expected_revision":0,"slide_id":"slide-1","id":"lab","spec":four_three})).unwrap();
    let exported=execute_request(json!({"op":"export_copilot_interactive","document":inserted["document"],"acknowledged_experimental":true,
        "javascript_labs":[{"slide_id":"slide-1","element_id":"lab","kind":"simulator"}]})).unwrap();
    let package=Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
    let xml=roxmltree::Document::parse(package.text("ppt/webextensions/webextension1.xml").unwrap()).unwrap();
    let html:String=serde_json::from_str(xml.descendants().find(|node|node.tag_name().name()=="property").unwrap().attribute("value").unwrap()).unwrap();
    assert!(html.contains("\"canvas\":{\"height\":900.0,\"width\":1200.0}"));
}

#[test]
fn hidden_title_minimum_frame_exports_typed_content_but_javascript_labs_keep_their_own_canvas_minimum() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let example=catalog["presets"].as_array().unwrap().iter().find(|entry|entry["id"]=="interactive/summary").unwrap()["example"].clone();
    let lab=|document:&serde_json::Value|json!({"op":"export_copilot_interactive","document":document,"acknowledged_experimental":true,
        "javascript_labs":[{"slide_id":"slide-1","element_id":"short","kind":"simulator"}]});
    let found=|report:&serde_json::Value|report["findings"].as_array().unwrap().iter().filter(|finding|finding["code"]=="INTERACTIVE_LAB_FRAME_TOO_SMALL").cloned().collect::<Vec<_>>();
    for (height,lab_fits) in [(400,false),(479,false),(480,true)] {
        let mut spec=example.clone();
        spec["layout"]=json!({"x":0,"y":0,"width":960,"height":height,"show_title":false});
        let document=execute_request(json!({"op":"create_presentation","id":"short-frame","title":"Synthetic short interactive","setup":{"design_preset":"none"}})).unwrap();
        let inserted=execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"short","spec":spec})).unwrap();
        let document=&inserted["document"];
        // The typed export recompiles the part from its native frame and keeps show_title, so the 960x400 minimum holds there.
        let typed=execute_request(json!({"op":"export_copilot_interactive","document":document,"acknowledged_experimental":true})).unwrap();
        let package=Package::open(STANDARD.decode(typed["base64"].as_str().unwrap()).unwrap()).unwrap();
        assert!(package.part("ppt/media/aislide-interactive-1.png").is_ok());
        // Preflight tells before the export, as information because only the export decides whether a lab is wanted.
        let report=execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
        assert!(report["checks"].as_array().unwrap().iter().any(|check|check=="interactive_lab_frame"),"{report}");
        let findings=found(&report);
        if lab_fits {
            assert!(findings.is_empty(),"{report}");
            assert_eq!(execute_request(lab(document)).unwrap()["javascript_lab_components"],1);
        } else {
            assert_eq!(findings.len(),1,"{report}");
            assert_eq!(findings[0]["severity"],"info");
            assert_eq!(findings[0]["element_ids"],json!(["short"]));
            let message=findings[0]["message"].as_str().unwrap();
            assert!(message.contains(&format!("960x{height}")) && message.contains("960x480") && message.contains("layout.show_title is false"),"{message}");
            // The runtime is verified from 960x480, so it rejects the shorter frame instead of running unverified, naming where and how large.
            let error=execute_request(lab(document)).unwrap_err().to_string();
            for expected in ["JavaScript lab canvas requires finite native dimensions of at least 960x480 and at most 4096x4096","slide slide-1","element short",&format!("is 960x{height}"),"enlarge its frame to at least 960x480","javascript_labs"] {
                assert!(error.contains(expected),"missing {expected:?}: {error}");
            }
        }
    }
}

#[test]
fn lab_frame_finding_only_concerns_interactive_parts_below_the_lab_minimum() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let entry=|id:&str|catalog["presets"].as_array().unwrap().iter().find(|entry|entry["id"]==id).unwrap()["example"].clone();
    let mut titled=entry("interactive/summary");
    titled["layout"]=json!({"x":0,"y":0,"width":1280,"height":720,"show_title":true});
    let mut small_static=entry("list/icon-rows");
    small_static["layout"]=json!({"x":48,"y":120,"width":400,"height":300,"show_title":false});
    let mut document=execute_request(json!({"op":"create_presentation","id":"lab-frame","title":"Synthetic frames","setup":{"design_preset":"none"}})).unwrap();
    for (id,spec) in [("titled",titled),("small",small_static)] {
        let revision=document["revision"].clone();
        document=execute_request(json!({"op":"insert_part","document":document,"expected_revision":revision,"slide_id":"slide-1","id":id,"spec":spec})).unwrap()["document"].clone();
    }
    let report=execute_request(json!({"op":"preflight_presentation","document":document})).unwrap();
    assert!(report["findings"].as_array().unwrap().iter().all(|finding|finding["code"]!="INTERACTIVE_LAB_FRAME_TOO_SMALL"),"{report}");
}

#[test]
fn showcase_appearance_compiles_native_views_without_changing_plain_defaults() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    for entry in catalog["presets"].as_array().unwrap().iter().filter(|entry|entry["category"]=="interactive") {
        let plain=execute_request(json!({"op":"compile_interactive","id":"legacy","spec":entry["example"]})).unwrap();
        let mut spec=entry["example"].clone();
        spec["data"]["spec"]["appearance"]=json!("showcase");
        spec["layout"]=json!({"x":0,"y":0,"width":1280,"height":720,"show_title":true});
        let compiled=execute_request(json!({"op":"compile_interactive","id":"showcase","spec":spec})).unwrap();
        assert_eq!(compiled["views"].as_array().unwrap().len(),plain["views"].as_array().unwrap().len());
        for view in compiled["views"].as_array().unwrap() {
            let children=view["element"]["children"].as_array().unwrap();
            assert!(children.len()<=128);
            assert!(children.iter().any(|child|child["type"]=="rect" && child["fill"]=="@dk1"));
            assert!(children.iter().all(|child|["text","rect"].contains(&child["type"].as_str().unwrap())));
            // No panel has a line at its left or its top edge.
            let areas:Vec<[f64;4]>=children.iter().filter(|child|child["type"]=="rect").map(|area|["x","y","width","height"].map(|key|area[key].as_f64().unwrap())).collect();
            for [x,y,width,height] in &areas {
                let line=|[left,top,across,down]:&[f64;4]|(left,top)==(x,y) && (down==height && *across<=8.0 && across<width || across==width && *down<=8.0 && down<height);
                assert!(!areas.iter().any(line),"{}: {x} {y} {width} {height}",entry["id"]);
            }
            let targets=view["hotspots"].as_array().unwrap();
            assert!(!targets.is_empty() && targets.len()<=8);
            for target in targets {
                let n=|key:&str|target[key].as_f64().unwrap();
                assert!(n("x")>=0.0 && n("y")>=0.0 && n("width")>0.0 && n("height")>0.0);
                assert!(n("x")+n("width")<=1280.0 && n("y")+n("height")<=720.0);
            }
            assert_eq!(view["controls_frame"],json!({"x":32.0,"y":88.0,"width":1216.0,"height":40.0}));
        }
        assert!(entry["example"]["data"]["spec"].get("appearance").is_none());
        spec["layout"]["height"]=json!(512);
        assert!(execute_request(json!({"op":"create_part","id":"small","spec":spec})).is_err());
    }
}

#[test]
fn copilot_export_matches_observed_reference_and_json_string_without_changing_source() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut spec=catalog["presets"].as_array().unwrap().iter().find(|entry|entry["id"]=="interactive/dashboard").unwrap()["example"].clone();
    spec["data"]["spec"]["source"]=json!("</script><img src=x onerror=globalThis.injected=true>");
    let original=execute_request(json!({"op":"create_presentation","id":"copilot-export","title":"Synthetic Copilot format experiment","setup":{"design_preset":"none"}})).unwrap();
    let inserted=execute_request(json!({"op":"insert_part","document":original,"expected_revision":0,"slide_id":"slide-1","id":"experiment","spec":spec})).unwrap();
    let document=&inserted["document"];
    let before=execute_request(json!({"op":"export_presentation","document":document})).unwrap();
    assert!(execute_request(json!({"op":"export_copilot_interactive","document":document,"acknowledged_experimental":false})).is_err());
    let result=execute_request(json!({"op":"export_copilot_interactive","document":document,"acknowledged_experimental":true})).unwrap();
    assert_eq!(result["catalog_id"],"fa000000210");
    assert_eq!(result["experimental"],true);
    assert_eq!(result["public_authoring_api_verified"],false);
    assert_eq!(result["powerpoint_playback_verified"],false);
    assert!(result.get("manifest").is_none());
    let package=Package::open(STANDARD.decode(result["base64"].as_str().unwrap()).unwrap()).unwrap();
    let extension=roxmltree::Document::parse(package.text("ppt/webextensions/webextension1.xml").unwrap()).unwrap();
    let reference=extension.descendants().find(|node|node.tag_name().name()=="reference").unwrap();
    assert_eq!(reference.attribute("id"),Some("fa000000210"));
    assert_eq!(reference.attribute("version"),Some("1.0.0.0"));
    assert_eq!(reference.attribute("store"),Some("en-US"));
    assert_eq!(reference.attribute("storeType"),Some("sdxcatalog"));
    let properties:Vec<_>=extension.descendants().filter(|node|node.tag_name().name()=="property").collect();
    assert_eq!(properties.len(),1);
    assert_eq!(properties[0].attribute("name"),Some("contentBlockHtml"));
    let html:String=serde_json::from_str(properties[0].attribute("value").unwrap()).unwrap();
    assert!(html.starts_with("<!doctype html>"));
    assert_eq!(html.matches("<script>").count(),1);
    assert_eq!(html.matches("</script>").count(),1);
    assert!(!html.contains("<img src=x"));
    assert!(html.contains("\\u003c/script\\u003e"));
    assert!(html.contains("connect-src 'none'"));
    assert!(!html.contains("export function mountInteractive"));
    assert!(!html.contains("office-boot.mjs"));
    assert!(!html.contains("appsforoffice.microsoft.com"));
    assert!(package.part("ppt/media/aislide-interactive-1.png").is_ok());
    assert_eq!(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"],before["base64"]);
    let reopened=execute_request(json!({"op":"open_presentation","id":"inert-copilot","base64":result["base64"]})).unwrap();
    assert_eq!(execute_request(json!({"op":"export_presentation","document":reopened["document"]})).unwrap()["base64"],result["base64"]);
}

#[test]
fn office_components_compile_every_allowed_control_state_using_the_shared_core() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    for entry in catalog["presets"].as_array().unwrap().iter().filter(|entry|entry["category"]=="interactive") {
        let spec=&entry["example"];
        let payload=execute_request(json!({"op":"compile_interactive","id":"office","spec":spec})).unwrap();
        let views=payload["views"].as_array().unwrap();
        assert!(!views.is_empty() && views.len()<=128);
        for view in views {
            let expected=execute_request(json!({"op":"preview_interactive","id":"office","spec":spec,"state":view["state"]})).unwrap();
            assert_eq!(expected["element"],view["element"]);
            assert_eq!(expected["state"],view["state"]);
        }
        assert!(views.iter().any(|view|view["state"]==payload["initial_state"]));
    }
}

#[test]
fn content_manifest_has_its_own_identity_and_rejects_unsafe_runtime_urls() {
    let manifest=execute_request(json!({"op":"powerpoint_addin_manifest","runtime_url":"https://localhost:4198/office.html"})).unwrap();
    let xml=manifest["manifest"].as_str().unwrap();
    assert!(xml.contains("ContentApp"));
    assert!(xml.contains("27b2fe44-fec3-4a21-b8bd-73781ec5b010"));
    assert!(!xml.contains("fa000000210"));
    for url in ["http://localhost/office.html","file:///office.html","https://a:b@host/office.html","https://host/office.html?token=private","https://host/office.html#code","https://host/evil.html"] {
        assert!(execute_request(json!({"op":"powerpoint_addin_manifest","runtime_url":url})).is_err(),"{url}");
    }
}

#[test]
fn content_addin_export_is_explicit_readonly_and_preserves_both_fallback_layers() {
        let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
        let spec=&catalog["presets"].as_array().unwrap().iter().find(|entry|entry["id"]=="interactive/dashboard").unwrap()["example"];
        let original=execute_request(json!({"op":"create_presentation","id":"office-export","title":"Synthetic example","setup":{"design_preset":"none"}})).unwrap();
        let inserted=execute_request(json!({"op":"insert_part","document":original,"expected_revision":0,"slide_id":"slide-1","id":"interactive","spec":spec})).unwrap();
        let document=&inserted["document"];
        let before=execute_request(json!({"op":"export_presentation","document":document})).unwrap();
        let options=json!({"runtime_url":"https://localhost:4198/office.html","catalog":{"kind":"file_system","location":"\\\\localhost\\AISlideAddins"}});
        let result=execute_request(json!({"op":"export_powerpoint_interactive","document":document,"options":options})).unwrap();
        assert_eq!(result["components"],1);
        assert_eq!(result["powerpoint_playback_verified"],false);
        assert_eq!(result["requires_addin_installation"],true);
        let package=Package::open(STANDARD.decode(result["base64"].as_str().unwrap()).unwrap()).unwrap();
        let slide=roxmltree::Document::parse(package.text("ppt/slides/slide1.xml").unwrap()).unwrap();
        let mc="http://schemas.openxmlformats.org/markup-compatibility/2006";
        assert_eq!(slide.descendants().filter(|node|node.has_tag_name((mc,"AlternateContent"))).count(),1);
        let fallback=slide.descendants().find(|node|node.has_tag_name((mc,"Fallback"))).unwrap();
        assert!(fallback.children().any(|node|node.tag_name().name()=="grpSp"));
        let extension=roxmltree::Document::parse(package.text("ppt/webextensions/webextension1.xml").unwrap()).unwrap();
        let reference=extension.descendants().find(|node|node.tag_name().name()=="reference").unwrap();
        assert_eq!(reference.attribute("storeType"),Some("FileSystem"));
        assert_eq!(reference.attribute("id"),Some("27b2fe44-fec3-4a21-b8bd-73781ec5b010"));
        let value=extension.descendants().find(|node|node.tag_name().name()=="property").unwrap().attribute("value").unwrap();
        let payload:serde_json::Value=serde_json::from_str(value).unwrap();
        assert_eq!(payload["template"],"dashboard");
        assert!(!payload["views"].as_array().unwrap().is_empty());
        assert!(extension.descendants().any(|node|node.tag_name().name()=="snapshot" && node.attribute(("http://schemas.openxmlformats.org/officeDocument/2006/relationships","embed"))==Some("rIdSnapshot")));
        assert!(package.part("ppt/media/aislide-interactive-1.png").unwrap().starts_with(b"\x89PNG"));
        assert!(package.text("[Content_Types].xml").unwrap().contains("application/vnd.ms-office.webextension+xml"));
        assert!(!result["manifest"].as_str().unwrap().contains("fa000000210"));
        assert_eq!(execute_request(json!({"op":"export_presentation","document":document})).unwrap()["base64"],before["base64"]);
        for location in ["C:\\not-a-catalog", "\\\\?\\C:\\device", "\\\\server\\share\\..\\outside", "\\\\server", "\\\\server\\share\nbad"] {
            let mut bad=options.clone();bad["catalog"]["location"]=json!(location);
            assert!(execute_request(json!({"op":"export_powerpoint_interactive","document":document,"options":bad})).is_err(),"{location}");
        }
        let opened=execute_request(json!({"op":"open_presentation","id":"office-readonly","base64":result["base64"]})).unwrap();
        assert_eq!(execute_request(json!({"op":"export_presentation","document":opened["document"]})).unwrap()["base64"],result["base64"]);
}


/// An interactive part that got another size with its page cannot be exported as it was made. The refusal names the page to go back to, where there is one.
#[test]
fn an_interactive_part_on_another_page_names_the_way_back() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let mut spec=catalog["presets"].as_array().unwrap().iter().find(|entry|entry["id"]=="interactive/summary").unwrap()["example"].clone();
    spec["layout"]=json!({"x":0,"y":0,"width":1280,"height":720,"show_title":true});
    let document=execute_request(json!({"op":"create_presentation","id":"page","title":"Synthetic page","setup":{"design_preset":"none"}})).unwrap();
    let made=execute_request(json!({"op":"insert_part","document":document,"expected_revision":0,"slide_id":"slide-1","id":"part","spec":spec})).unwrap()["document"].clone();
    for (width,height,advice) in [(1920,1080,"Bring the page back to 1280 x 720 with resize_canvas"),(1280,960,"came from a page of other proportions. Undo the change of the page")] {
        let there=execute_request(json!({"op":"resize_canvas","document":made,"expected_revision":1,"width":width,"height":height,"mode":"scale"})).unwrap()["document"].clone();
        let error=execute_request(json!({"op":"export_copilot_interactive","document":there,"acknowledged_experimental":true})).unwrap_err().to_string();
        assert!(error.contains("part on slide slide-1") && error.contains(advice) && error.contains("or insert the part again"),"{width} x {height}: {error}");
    }
}

/// A part without a layout is enlarged with its text on a page larger than the usual one, and so are the views, the picture and the lab that an export makes of it.
/// In the region of a layout it can be a little smaller than on the usual page. A frame that is too small for such a part is refused there too.
#[test]
fn an_interactive_part_on_a_larger_page_is_exported_with_text_as_large_as_on_the_slide() {
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let options=json!({"runtime_url":"https://localhost:4198/office.html","catalog":{"kind":"file_system","location":"\\\\localhost\\AISlideAddins"}});
    // The sizes of all texts of a drawing as somebody sees them.
    let sizes=|drawing:&serde_json::Value|{
        let scale=drawing["width"].as_f64().unwrap()/drawing["view_width"].as_f64().unwrap();
        drawing["children"].as_array().unwrap().iter().filter_map(|child|Some(child["font_size"].as_f64()?*scale)).collect::<Vec<_>>()
    };
    let property=|exported:&serde_json::Value|{
        let package=Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap();
        let extension=roxmltree::Document::parse(package.text("ppt/webextensions/webextension1.xml").unwrap()).unwrap();
        let value=extension.descendants().find(|node|node.tag_name().name()=="property").unwrap().attribute("value").unwrap().to_owned();
        value
    };
    for id in ["interactive/summary","interactive/dashboard","interactive/comparison"] {
        let spec=&catalog["presets"].as_array().unwrap().iter().find(|entry|entry["id"]==id).unwrap()["example"];
        for (width,height,region) in [(1280,720,false),(1920,1080,false),(3840,2160,false),(2560,1440,true)] {
            let name=format!("{id} on {width} x {height}");
            let created=execute_request(json!({"op":"create_presentation","id":"larger","title":"Synthetic page","setup":if region {json!({"design_preset":"trust"})} else {json!({})}})).unwrap();
            let mut page=execute_request(json!({"op":"resize_canvas","document":created,"expected_revision":0,"width":width,"height":height,"mode":"scale"})).unwrap()["document"].clone();
            if region {
                let deck=execute_request(json!({"op":"assign_layout","deck":page["deck"],"slide_id":"slide-1","layout_id":"preset-visual-content"})).unwrap();
                page=execute_request(json!({"op":"new_document","id":"region","deck":deck})).unwrap();
            }
            let document=execute_request(json!({"op":"insert_part","document":page,"expected_revision":page["revision"],"slide_id":"slide-1","id":"part","spec":spec})).unwrap()["document"].clone();
            let at=document["deck"]["slides"][0]["elements"].as_array().unwrap().iter().position(|element|element["id"]=="part").unwrap();
            let slide=&document["deck"]["slides"][0]["elements"][at];
            assert_eq!(slide["width"].as_f64().unwrap()<1152.0,region,"{name}");
            let payload:serde_json::Value=serde_json::from_str(&property(&execute_request(json!({"op":"export_powerpoint_interactive","document":document,"options":options})).unwrap())).unwrap();
            for view in payload["views"].as_array().unwrap() { assert_eq!((&view["element"]["width"],&view["element"]["height"]),(&slide["width"],&slide["height"]),"{name}"); }
            let first=&payload["views"].as_array().unwrap().iter().find(|view|view["state"]==payload["initial_state"]).unwrap()["element"];
            let (shown,exported)=(sizes(slide),sizes(first));
            assert!(!shown.is_empty() && shown.len()==exported.len() && shown.iter().zip(&exported).all(|(slide,view)|(slide-view).abs()<0.01),"{name}: {shown:?} on the slide, {exported:?} in the view");
            let lab=property(&execute_request(json!({"op":"export_copilot_interactive","document":document,"acknowledged_experimental":true,"javascript_labs":[{"slide_id":"slide-1","element_id":"part","kind":"simulator"}]})).unwrap());
            assert!(lab.contains("\\\"canvas\\\":{\\\"height\\\":512.0,\\\"width\\\":1152.0}"),"{name}");
            let small=execute_request(json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":format!("/deck/slides/0/elements/{at}/width"),"value":950}]}})).unwrap()["document"].clone();
            let error=execute_request(json!({"op":"export_powerpoint_interactive","document":small,"options":options})).unwrap_err().to_string();
            assert!(error.contains("a frame of at least 960x480"),"{name}: {error}");
        }
    }
}

#[test]
fn a_report_names_an_interactive_diagram_by_the_title_of_its_slide() {
    fn texts<'a>(elements:&'a serde_json::Value,found:&mut Vec<&'a str>) {
        for element in elements.as_array().unwrap() { found.extend(element["text"].as_str()); if element["children"].is_array() { texts(&element["children"],found); } }
    }
    let catalog=execute_request(json!({"op":"part_catalog"})).unwrap();
    let long="What the new identity service of the city does for every office, and what each of them does first";
    let mut seen=0;
    for entry in catalog["presets"].as_array().unwrap().iter().filter(|entry|entry["category"]=="interactive") {
        seen+=1;
        for (title,name) in [("What identity\ndoes","What identity does".to_owned()),(long,long.chars().take(80).collect())] {
            let report=json!({"title":"Identity","subtitle":"For the offices","period":"2026","source":"Synthetic data","sections":[
                {"title":title,"layout":"diagram","part":{"preset":entry["id"],"data":entry["example"]["data"]}}]});
            let made=execute_request(json!({"op":"compile","report":report,"options":{"design_preset":"trust"}})).unwrap_or_else(|error|panic!("{}: {error}",entry["id"]));
            let spec=&made["parts"][0]["spec"];
            assert_eq!((&spec["title"],&spec["layout"]["show_title"]),(&json!(name),&json!(false)),"{}",entry["id"]);
            // The slide says its title once.
            let mut shown=Vec::new(); texts(&made["deck"]["slides"][0]["elements"],&mut shown);
            assert_eq!(shown.iter().filter(|text|text.starts_with(&title[..12])).count(),1,"{}: {shown:?}",entry["id"]);
        }
    }
    assert_eq!(seen,5);
}
