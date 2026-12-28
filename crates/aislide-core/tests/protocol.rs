use aislide_core::execute_request;
use serde_json::json;

#[test]
fn shared_protocol_compiles_exports_and_inspects() {
    let report = execute_request(json!({"op":"sample"})).unwrap();
    let compiled = execute_request(json!({"op":"compile","report":report})).unwrap();
    let exported = execute_request(json!({"op":"export","deck":compiled["deck"]})).unwrap();
    let inspected = execute_request(json!({"op":"inspect","base64":exported["base64"]})).unwrap();
    assert_eq!(inspected["slides"].as_array().unwrap().len(), 12);
    let untouched = execute_request(json!({"op":"roundtrip","base64":exported["base64"]})).unwrap();
    assert_eq!(exported["base64"], untouched["base64"]);
}

#[test]
fn package_manifest_accounts_for_opaque_payloads() {
    use aislide_core::package::Package;
    use base64::{Engine, engine::general_purpose::STANDARD};
    let report = execute_request(json!({"op":"sample"})).unwrap();
    let compiled = execute_request(json!({"op":"compile","report":report})).unwrap();
    let exported = execute_request(json!({"op":"export","deck":compiled["deck"]})).unwrap();
    let mut parts = Package::open(STANDARD.decode(exported["base64"].as_str().unwrap()).unwrap()).unwrap().parts().clone();
    parts.insert("ppt/opaque/preserved.bin".into(), vec![0, 1, 254, 255]);
    let count = parts.len();
    let bytes = Package::from_parts(parts).unwrap().save().unwrap();
    let manifest = execute_request(json!({"op":"package_manifest","base64":STANDARD.encode(bytes)})).unwrap();
    let opaque = manifest["parts"].as_array().unwrap().iter().find(|part| part["path"] == "ppt/opaque/preserved.bin").unwrap();
    assert_eq!(opaque["bytes"], 4);
    assert_eq!(opaque["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(manifest["parts"].as_array().unwrap().len(), count);
}

#[test]
fn protocol_rejects_unknown_operations_fields_and_malformed_base64() {
    for value in [json!({"op":"shell","command":"anything"}), json!({"op":"sample","path":"secret"}), json!({"op":"inspect","base64":"!invalid!"})] {
        assert!(execute_request(value).is_err());
    }
}

#[test]
fn protocol_rejects_extra_scene_fields() {
    let report = execute_request(json!({"op":"sample"})).unwrap();
    let mut compiled = execute_request(json!({"op":"compile","report":report})).unwrap();
    compiled["deck"]["slides"][0]["elements"][0]["script"] = json!("bad");
    assert!(execute_request(json!({"op":"export","deck":compiled["deck"]})).is_err());
}

#[test]
fn provider_status_exposes_configuration_without_credentials() {
    let status = execute_request(json!({"op":"provider_status"})).unwrap();
    assert!(status["configured"].is_boolean());
    assert!(status["remote"].is_boolean());
    assert!(status.get("api_key").is_none());
    assert!(status.get("authorization").is_none());
    assert!(execute_request(json!({"op":"provider_status","endpoint":"http://example.com"})).is_err());
}

#[test]
fn generation_requests_do_not_accept_provider_settings() {
    let invalid = json!({"op":"generate","input":{"prompt":"Test","source_text":"","slide_count":3,"api_key":"not-a-secret","base_url":"http://example.com"}});
    assert!(execute_request(invalid).is_err());
}