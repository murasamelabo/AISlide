use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn request_returns_only_json_on_stdout() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_aislide"))
        .arg("request").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(br#"{"op":"sample"}"#).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["sections"].as_array().unwrap().len(), 12);
}

fn request(body: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_aislide"))
        .arg("request").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    // The program reads its whole request before it answers, so the answer cannot fill its pipe while the request is written.
    child.stdin.take().unwrap().write_all(body).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn a_large_answer_is_written_whole_and_ends_with_one_line_end() {
    // A deck of 60 slides answers with about half a megabyte: many times the output buffer, so the answer crosses it.
    let mut deck = serde_json::to_value(aislide_core::editing::create_plain("large".into(), "Large answer".into()).unwrap().deck).unwrap();
    let seed = deck["slides"][0].clone();
    deck["slides"] = (0..60).map(|index| {
        let mut slide = seed.clone();
        slide["id"] = format!("slide-{index}").into();
        slide["notes"] = "Synthetic notes. ".repeat(450).into();
        slide
    }).collect();
    let body = serde_json::to_vec(&serde_json::json!({"op":"new_document","id":"large","deck":deck})).unwrap();
    let output = request(&body);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.stdout.len() > 400_000, "{} bytes", output.stdout.len());
    let expected = aislide_core::execute_request(serde_json::from_slice(&body).unwrap()).unwrap();
    let mut bytes = serde_json::to_vec(&expected).unwrap();
    bytes.push(b'\n');
    assert!(output.stdout == bytes, "the answer on standard output is not the serialized answer and a line end");
}

#[test]
fn a_request_that_asks_gets_its_timing_with_the_phases_around_the_core() {
    let plain = request(br#"{"op":"sample"}"#);
    let timed = request(br#"{"op":"sample","timing":true}"#);
    assert!(plain.status.success() && timed.status.success() && timed.stderr.is_empty());
    let mut value: serde_json::Value = serde_json::from_slice(&timed.stdout).unwrap();
    let timing = value.as_object_mut().unwrap().remove("timing").unwrap();
    // Without its timing, the answer is the answer of the request that did not ask.
    let mut rest = serde_json::to_vec(&value).unwrap();
    rest.push(b'\n');
    assert!(rest == plain.stdout);
    for phase in ["read", "parse", "check", "serialise", "other"] {
        assert!(timing["phases"][phase].as_f64().is_some_and(|spent| spent >= 0.0), "{phase}: {timing}");
    }
    // The program read the JSON and the core read the request from it: both are `parse`.
    assert_eq!(timing["counts"]["parse"], 2, "{timing}");
    let sum: f64 = timing["phases"].as_object().unwrap().values().map(|value| value.as_f64().unwrap()).sum();
    assert!((sum - timing["total"].as_f64().unwrap()).abs() < 0.02, "{timing}");
    assert!(!String::from_utf8_lossy(&plain.stdout).contains("timing"));
}

#[test]
fn a_generated_diagram_stays_one_when_the_file_is_opened_again() {
    let directory = tempfile::tempdir().unwrap();
    let [input, output] = ["input.json", "report.pptx"].map(|name| directory.path().join(name));
    let report = serde_json::json!({"title":"Synthetic rollout","subtitle":"","period":"","source":"Synthetic example","sections":[
        {"title":"Three dates lead to the rollout","layout":"timeline","items":[{"label":"Choose the tool","date":"2027-04"},{"label":"Run the trial","date":"2027-09"},{"label":"Go live","date":"2028-01"}]}]});
    std::fs::write(&input, serde_json::to_vec(&report).unwrap()).unwrap();
    let generated = Command::new(env!("CARGO_BIN_EXE_aislide")).arg("generate").arg(&input).arg(&output).args(["--design-preset", "trust"]).output().unwrap();
    assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
    let inspected = Command::new(env!("CARGO_BIN_EXE_aislide")).arg("inspect").arg(&output).output().unwrap();
    assert!(inspected.status.success(), "{}", String::from_utf8_lossy(&inspected.stderr));
    let opened = aislide_core::document::open_presentation("report".into(), std::fs::read(&output).unwrap()).unwrap();
    let parts = opened["document"]["parts"].as_array().unwrap();
    assert_eq!(parts.iter().map(|part| (part["spec"]["preset"].as_str().unwrap(), part["stale"].as_bool().unwrap())).collect::<Vec<_>>(), [("flow/milestones", false)]);
}

#[test]
fn a_generated_file_has_its_report() {
    let directory = tempfile::tempdir().unwrap();
    let [input, output] = ["input.json", "report.pptx"].map(|name| directory.path().join(name));
    let section = serde_json::json!({"title":"One portal replaces three ways to ask","layout":"statement","body":["One form, one queue, one owner."]});
    std::fs::write(&input, serde_json::to_vec(&serde_json::json!({"title":"Synthetic portal","subtitle":"","period":"","source":"Synthetic example","sections":[section]})).unwrap()).unwrap();
    let generated = Command::new(env!("CARGO_BIN_EXE_aislide")).arg("generate").arg(&input).arg(&output).output().unwrap();
    assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
    let answer: serde_json::Value = serde_json::from_slice(&generated.stdout).unwrap();
    assert!(answer["warnings"].as_array().unwrap().iter().any(|warning| warning.as_str().unwrap().starts_with("REPORT_IN_FILE")), "{answer}");
    let opened = aislide_core::document::open_presentation("report".into(), std::fs::read(&output).unwrap()).unwrap();
    let section = &opened["document"]["report"]["sections"][0];
    assert_eq!((&section["id"], &section["title"]), (&serde_json::json!("s1"), &serde_json::json!("One portal replaces three ways to ask")));
    let tokens = aislide_core::execute_request(serde_json::json!({"op":"design_tokens","deck":opened["document"]["deck"]})).unwrap();
    assert_eq!(tokens["source"], format!("preset:{}", aislide_core::setup::DEFAULT), "no design is named");
}

/// `generate` asks for the structure alone. A diagram in the report does not change that: a character without a glyph is no reason to refuse the file, with one or without.
#[test]
fn a_diagram_brings_no_layout_check_into_generate() {
    let directory = tempfile::tempdir().unwrap();
    let [input, output] = ["input.json", "report.pptx"].map(|name| directory.path().join(name));
    let dates = serde_json::json!({"title":"Three dates lead to the rollout","layout":"timeline","items":[{"label":"Choose the tool","date":"2027-04"},{"label":"Run the trial","date":"2027-09"},{"label":"Go live","date":"2028-01"}]});
    let sign = serde_json::json!({"title":"One sign \u{F0000} has no glyph","layout":"statement","body":["One form, one queue, one owner."]});
    for (sections, diagrams) in [(vec![sign.clone()], 0), (vec![dates, sign], 1)] {
        let report = serde_json::json!({"title":"Synthetic rollout","subtitle":"","period":"","source":"Synthetic example","sections":sections});
        std::fs::write(&input, serde_json::to_vec(&report).unwrap()).unwrap();
        let _ = std::fs::remove_file(&output);
        let generated = Command::new(env!("CARGO_BIN_EXE_aislide")).arg("generate").arg(&input).arg(&output).args(["--design-preset", "trust"]).output().unwrap();
        assert!(generated.status.success(), "{diagrams} diagrams: {}", String::from_utf8_lossy(&generated.stderr));
        let opened = aislide_core::document::open_presentation("report".into(), std::fs::read(&output).unwrap()).unwrap();
        assert_eq!(opened["document"]["parts"].as_array().map_or(0, |parts| parts.iter().filter(|part| part["stale"] == false).count()), diagrams);
    }
}

#[test]
fn generate_tells_what_the_deck_leaves_out() {
    let directory = tempfile::tempdir().unwrap();
    let generate = |name: &str, more: serde_json::Value| -> Vec<(String, String)> {
        let [input, output] = ["json", "pptx"].map(|kind| directory.path().join(format!("{name}.{kind}")));
        let mut section = serde_json::json!({"title":"One portal replaces three ways to ask","layout":"statement","body":["One form, one queue, one owner."]});
        section.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let report = serde_json::json!({"title":"Synthetic portal","subtitle":"","period":"","source":"Synthetic example","sections":[section]});
        std::fs::write(&input, serde_json::to_vec(&report).unwrap()).unwrap();
        let generated = Command::new(env!("CARGO_BIN_EXE_aislide")).arg("generate").arg(&input).arg(&output).args(["--design-preset", "trust"]).output().unwrap();
        assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
        let answer: serde_json::Value = serde_json::from_slice(&generated.stdout).unwrap();
        assert_eq!((&answer["slides"], answer["bytes"].as_u64().unwrap()), (&serde_json::json!(1), std::fs::metadata(&output).unwrap().len()));
        let said = |issue: &serde_json::Value| ["code", "message"].map(|field| issue[field].as_str().unwrap().to_owned());
        answer["issues"].as_array().unwrap().iter().map(said).map(|[code, message]| (code, message)).filter(|(code, _)| code == "SECTION_FIELD_UNUSED").collect()
    };
    assert!(generate("whole", serde_json::json!({})).is_empty());
    let left_out = generate("short", serde_json::json!({"metrics":[{"label":"Requests","value":"120"}]}));
    assert!(left_out.len() == 1 && left_out[0].1.contains("report.sections[0].metrics"), "{left_out:?}");
}

#[test]
fn generate_does_not_overwrite_an_existing_destination() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.json");
    let output = directory.path().join("report.pptx");
    std::fs::write(&input, serde_json::to_vec(&aislide_core::report::sample_report()).unwrap()).unwrap();
    let first = Command::new(env!("CARGO_BIN_EXE_aislide")).arg("generate").arg(&input).arg(&output).output().unwrap();
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let original = std::fs::read(&output).unwrap();
    let second = Command::new(env!("CARGO_BIN_EXE_aislide")).arg("generate").arg(&input).arg(&output).output().unwrap();
    assert!(!second.status.success());
    assert_eq!(std::fs::read(output).unwrap(), original);
}

/// `generate` reads its file without a request around it, and finds a preset photo by name all the same.
#[test]
fn generate_puts_a_preset_photo_in_the_place_of_its_name() {
    let directory = tempfile::tempdir().unwrap();
    let generate = |name: &str| {
        let [input, output] = ["json", "pptx"].map(|kind| directory.path().join(format!("{name}.{kind}")));
        let image = serde_json::json!({"base64":format!("photo:{name}"),"mime_type":"image/jpeg","alt":""});
        let report = serde_json::json!({"title":"Synthetic harbor","subtitle":"","period":"","source":"Synthetic example","sections":[{"title":"Synthetic harbor","layout":"cover","image":image}]});
        std::fs::write(&input, serde_json::to_vec(&report).unwrap()).unwrap();
        (Command::new(env!("CARGO_BIN_EXE_aislide")).arg("generate").arg(&input).arg(&output).args(["--design-preset", "trust"]).output().unwrap(), output)
    };
    let (generated, output) = generate("sea");
    assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
    let package = aislide_core::package::Package::open(std::fs::read(output).unwrap()).unwrap();
    let photo = aislide_core::photos::file("sea").unwrap();
    assert!(package.parts().values().any(|bytes| bytes.as_slice() == photo), "the file holds the photo as it is");
    let (refused, output) = generate("lighthouse");
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success() && !output.exists() && error.contains("report.sections[0].image: there is no preset photo"), "{error}");
}
