use crate::Result;
use serde::Serialize;
use serde_json::{Map, Number, Value};

/// A chart is the same whether it says that an axis is not turned or leaves that out, as the versions before this one did: neither its document nor its part has
/// another hash for it.
fn unturned(chart: &mut Map<String, Value>) {
    let Some(options) = chart.get_mut("options").and_then(Value::as_object_mut) else { return };
    let mut said = false;
    for name in ["primary_axis", "secondary_axis", "category_axis"] {
        let Some(axis) = options.get_mut(name).and_then(Value::as_object_mut) else { continue };
        if axis.get("reverse") != Some(&Value::Bool(false)) { continue; }
        axis.remove("reverse");
        said = true;
        if axis.is_empty() { options.remove(name); }
    }
    if said && options.is_empty() { chart.remove("options"); }
}

fn normalize(value: &mut Value) {
    match value {
        Value::Number(number) => {
            if let Some(parsed) = number.as_f64() {
                if parsed.fract() == 0.0 && parsed.abs() <= 9_007_199_254_740_991.0 { *number = Number::from(parsed as i64); }
            }
        }
        Value::Array(values) => { for entry in values { normalize(entry); } }
        Value::Object(object) => {
            for entry in object.values_mut() { normalize(entry); }
            if object.get("type").is_some_and(|kind| kind == "chart") { unturned(object); }
        }
        _ => {}
    }
}

pub(crate) fn value(input: &impl Serialize) -> Result<Value> { let mut result = serde_json::to_value(input)?; normalize(&mut result); Ok(result) }
pub(crate) fn bytes(input: &impl Serialize) -> Result<Vec<u8>> { Ok(serde_json::to_vec(&value(input)?)?) }
pub(crate) fn equal(left: &Value, right: &Value) -> bool {
    let mut left = left.clone(); let mut right = right.clone(); normalize(&mut left); normalize(&mut right); left == right
}