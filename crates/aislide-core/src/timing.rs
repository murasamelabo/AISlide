//! Where the time of one request goes, for a request that asks.
//!
//! A request object with `"timing": true` gets a `timing` object in its answer: the milliseconds spent in each phase and how often the
//! phase was entered. A request that does not ask is not measured, and its answer is the same bytes as before this module existed: a
//! span then costs one read of a thread-local flag.
//!
//! Phases do not overlap. A span entered inside another one stops the clock of the outer phase until it ends, so the phases and
//! `other` add up to `total`.

use crate::{Error, Result};
use serde_json::{json, Map, Value};
use std::{cell::{Cell, RefCell}, time::{Duration, Instant}};

/// The phases in the order of `NAMES`.
#[derive(Clone, Copy)]
pub(crate) enum Phase {
    /// Checking the request against its budgets and reading it into its typed form.
    Parse,
    /// Verifying the document that the request carries (without `Origin` and `Save` below).
    Verify,
    /// Sealing a document that the request produced.
    Seal,
    /// Digesting, opening and reading the package that a document was opened from.
    Origin,
    /// Writing a deck as a presentation: into its original package, or as a generated one, with its metadata.
    Save,
    /// Reading the installed fonts and preparing a font system.
    Fonts,
    /// Building the slides of a guided presentation (without the measuring below).
    Build,
    /// Applying an edit to a verified document (without the sealing above).
    Edit,
    /// Walking a deck to measure its text and report layout issues (without `Measure`).
    Layout,
    /// Shaping one text to measure it.
    Measure,
    /// Looking up the weight of a font face.
    Weight,
    /// Building the drawing of one page.
    Scene,
    /// Parsing the drawing of a page and rasterising it.
    Raster,
    /// Encoding pages as PNG, JPEG or PDF.
    Encode,
    /// Checking the answer against its budgets.
    Check,
}

const NAMES: [&str; 15] = ["parse", "verify", "seal", "origin", "save", "fonts", "build", "edit", "layout", "measure", "weight", "scene", "raster", "encode", "check"];

struct Record {
    started: Instant,
    /// The open spans, innermost last, each with the moment its clock last started.
    open: Vec<(usize, Instant)>,
    spent: [Duration; NAMES.len()],
    entered: [u64; NAMES.len()],
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static RECORD: RefCell<Option<Record>> = const { RefCell::new(None) };
}

/// Ends its phase when it is dropped.
pub(crate) struct Span(bool);

pub(crate) fn span(phase: Phase) -> Span {
    if !ACTIVE.with(Cell::get) { return Span(false); }
    RECORD.with(|record| {
        let mut record = record.borrow_mut();
        let Some(record) = record.as_mut() else { return Span(false); };
        let now = Instant::now();
        if let Some(&(outer, since)) = record.open.last() { record.spent[outer] += now - since; }
        record.open.push((phase as usize, now));
        record.entered[phase as usize] += 1;
        Span(true)
    })
}

impl Drop for Span {
    fn drop(&mut self) {
        if !self.0 { return; }
        RECORD.with(|record| {
            let mut record = record.borrow_mut();
            let Some(record) = record.as_mut() else { return; };
            let now = Instant::now();
            if let Some((phase, since)) = record.open.pop() { record.spent[phase] += now - since; }
            if let Some(outer) = record.open.last_mut() { outer.1 = now; }
        });
    }
}

/// Whether this thread is measuring a request. Work that is handed to other threads measures itself only then.
pub(crate) fn active() -> bool { ACTIVE.with(Cell::get) }

/// Accounts for work that other threads did while this thread waited since `started`. That time is taken from the phase that is open here and
/// divided between the given phases in proportion to what the threads spent in each, so that the phases still add up to the total.
pub(crate) fn divide(started: Instant, shares: &[(Phase, Duration, u64)]) {
    if !active() { return; }
    RECORD.with(|record| {
        let mut record = record.borrow_mut();
        let Some(record) = record.as_mut() else { return; };
        let waited = started.elapsed();
        if let Some(outer) = record.open.last_mut() { outer.1 += waited; }
        let worked: Duration = shares.iter().map(|share| share.1).sum();
        for &(phase, spent, entered) in shares {
            if !worked.is_zero() { record.spent[phase as usize] += waited.mul_f64(spent.as_secs_f64() / worked.as_secs_f64()); }
            record.entered[phase as usize] += entered;
        }
    });
}

fn milliseconds(duration: Duration) -> Value { json!((duration.as_secs_f64() * 1_000_000.0).round() / 1000.0) }

/// Measures one request from `begin` to `finish`.
pub(crate) struct Timer(());

/// Takes the `timing` member out of a request and starts measuring when it is `true`.
pub(crate) fn begin(request: &mut Value) -> Result<Option<Timer>> {
    match request.as_object_mut().and_then(|request| request.remove("timing")) {
        None | Some(Value::Bool(false)) => Ok(None),
        Some(Value::Bool(true)) => {
            RECORD.with(|record| *record.borrow_mut() = Some(Record { started: Instant::now(), open: Vec::new(), spent: [Duration::ZERO; NAMES.len()], entered: [0; NAMES.len()] }));
            ACTIVE.with(|active| active.set(true));
            Ok(Some(Timer(())))
        }
        Some(_) => Err(Error::Invalid("timing must be true or false".into())),
    }
}

impl Timer {
    /// Adds the `timing` object to an answer that is an object. An error and an answer of another shape pass unchanged.
    pub(crate) fn finish(self, answer: Result<Value>) -> Result<Value> {
        let record = RECORD.with(|record| record.borrow_mut().take());
        let mut answer = answer?;
        if let (Some(record), Some(object)) = (record, answer.as_object_mut()) {
            let total = record.started.elapsed();
            let measured: Duration = record.spent.iter().sum();
            let mut phases = Map::new();
            let mut counts = Map::new();
            for (index, name) in NAMES.iter().enumerate() {
                if record.entered[index] == 0 { continue; }
                phases.insert((*name).into(), milliseconds(record.spent[index]));
                counts.insert((*name).into(), json!(record.entered[index]));
            }
            phases.insert("other".into(), milliseconds(total.saturating_sub(measured)));
            object.insert("timing".into(), json!({"unit":"ms","total":milliseconds(total),"phases":phases,"counts":counts}));
        }
        Ok(answer)
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        ACTIVE.with(|active| active.set(false));
        RECORD.with(|record| *record.borrow_mut() = None);
    }
}

/// Adds a phase that was measured outside `execute_request`, such as reading the request or writing the answer, to the `timing` of an
/// answer that has one. It does nothing to an answer without `timing`.
pub fn add_phase(answer: &mut Value, name: &str, elapsed: Duration) {
    let Some(timing) = answer.get_mut("timing").and_then(Value::as_object_mut) else { return; };
    let sum = |value: Option<&Value>| milliseconds(Duration::from_secs_f64(value.and_then(Value::as_f64).unwrap_or(0.0) / 1000.0) + elapsed);
    let total = sum(timing.get("total"));
    timing.insert("total".into(), total);
    if let Some(phases) = timing.get_mut("phases").and_then(Value::as_object_mut) {
        let spent = sum(phases.get(name));
        phases.insert(name.into(), spent);
    }
    if let Some(counts) = timing.get_mut("counts").and_then(Value::as_object_mut) {
        let entered = counts.get(name).and_then(Value::as_u64).unwrap_or(0) + 1;
        counts.insert(name.into(), json!(entered));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::execute_request;

    fn created() -> Value { serde_json::to_value(crate::editing::create_plain("timing".into(), "Synthetic timing".into()).unwrap()).unwrap() }

    fn notes(document: &Value) -> Value {
        json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"update_notes","slide_id":document["deck"]["slides"][0]["id"],"notes":"A note"}]})
    }

    fn requests() -> Vec<Value> {
        let document = created();
        vec![
            json!({"op":"sample"}),
            json!({"op":"capacity_profiles"}),
            json!({"op":"verify_recovery","document":document}),
            notes(&document),
            json!({"op":"export_presentation","document":document}),
            json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0],"max_dimension":320,"layout":"pages","format":"png"}}),
            json!({"op":"export_static","document":document,"options":{"format":"pdf","page_indices":[0]}}),
            json!({"op":"measure_layout","deck":document["deck"]}),
        ]
    }

    fn with(request: &Value, timing: Value) -> Value { let mut request = request.clone(); request["timing"] = timing; request }

    #[test]
    fn an_answer_that_did_not_ask_is_the_same_bytes_and_one_that_asked_adds_only_timing() {
        for request in requests() {
            let op = request["op"].clone();
            let plain = execute_request(request.clone()).unwrap();
            assert!(plain.get("timing").is_none(), "{op}");
            assert_eq!(serde_json::to_vec(&execute_request(with(&request, json!(false))).unwrap()).unwrap(), serde_json::to_vec(&plain).unwrap(), "{op}: timing false");
            let mut timed = execute_request(with(&request, json!(true))).unwrap();
            let timing = timed.as_object_mut().unwrap().remove("timing").unwrap_or_else(|| panic!("{op}: no timing"));
            assert_eq!(serde_json::to_vec(&timed).unwrap(), serde_json::to_vec(&plain).unwrap(), "{op}: the rest of a timed answer");
            // Nothing stays measured after the answer.
            assert!(!active() && RECORD.with(|record| record.borrow().is_none()), "{op}");
            assert_eq!(serde_json::to_vec(&execute_request(request).unwrap()).unwrap(), serde_json::to_vec(&plain).unwrap(), "{op}: after a timed request");
            assert_eq!(timing["unit"], "ms");
            let phases = timing["phases"].as_object().unwrap();
            let counts = timing["counts"].as_object().unwrap();
            assert!(phases.keys().all(|name| name == "other" || NAMES.contains(&name.as_str())) && counts.keys().all(|name| phases.contains_key(name)), "{op}: {timing}");
            assert_eq!((counts["parse"].as_u64(), counts["check"].as_u64()), (Some(1), Some(1)), "{op}");
            // The phases do not overlap: with `other` they add up to the total, within the rounding of each to a microsecond.
            let sum: f64 = phases.values().map(|value| value.as_f64().unwrap()).sum();
            let total = timing["total"].as_f64().unwrap();
            assert!(phases.values().all(|value| value.as_f64().unwrap() >= 0.0) && (sum - total).abs() <= 0.001 * (phases.len() + 1) as f64, "{op}: {sum} of {total}");
        }
    }

    #[test]
    fn the_phases_of_an_edit_a_preview_and_an_export_are_named() {
        let document = created();
        let counts = |request: Value| execute_request(with(&request, json!(true))).unwrap()["timing"]["counts"].clone();
        let edit = counts(notes(&document));
        assert_eq!((edit["verify"].as_u64(), edit["seal"].as_u64()), (Some(1), Some(1)), "{edit}");
        assert!(edit["edit"].as_u64() >= Some(1), "{edit}");
        let preview = counts(json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0],"max_dimension":320,"layout":"pages","format":"png"}}));
        assert_eq!((preview["verify"].as_u64(), preview["scene"].as_u64(), preview["raster"].as_u64()), (Some(1), Some(1), Some(1)), "{preview}");
        assert!(preview["encode"].as_u64() >= Some(1), "{preview}");
        let export = counts(json!({"op":"export_presentation","document":document}));
        assert!(export["verify"].as_u64() == Some(1) && export["save"].as_u64() >= Some(1) && export["layout"].as_u64() == Some(1), "{export}");
        // Compiling has measured the texts of the report, so that one of them needs other words to be weighed again.
        let mut deck = serde_json::to_value(crate::report::compile_report(&crate::report::sample_report()).unwrap().deck).unwrap();
        let text = deck["slides"][0]["elements"].as_array_mut().unwrap().iter_mut().find(|element| element["type"] == "text").unwrap();
        text["text"] = json!("Words that nobody has measured yet");
        text["format"]["paragraphs"] = json!([]);
        let layout = counts(json!({"op":"measure_layout","deck":deck}));
        assert!(layout["layout"].as_u64() == Some(1) && layout["measure"].as_u64() >= Some(1) && layout["weight"].as_u64() >= Some(1), "{layout}");
    }

    #[test]
    fn a_timing_that_is_not_true_or_false_is_refused_and_a_failed_request_leaves_nothing_measured() {
        let error = execute_request(json!({"op":"sample","timing":1})).unwrap_err().to_string();
        assert!(error.contains("timing must be true or false"), "{error}");
        let plain = execute_request(json!({"op":"no_such_operation"})).unwrap_err().to_string();
        assert_eq!(execute_request(json!({"op":"no_such_operation","timing":true})).unwrap_err().to_string(), plain);
        assert!(!active() && RECORD.with(|record| record.borrow().is_none()));
        // A span outside a timed request does nothing.
        drop(span(Phase::Verify));
        assert!(RECORD.with(|record| record.borrow().is_none()));
        // An answer that is not an object passes unchanged.
        let mut request = json!({"timing":true});
        let timer = begin(&mut request).unwrap().unwrap();
        assert_eq!(request, json!({}));
        assert_eq!(timer.finish(Ok(json!([1, 2]))).unwrap(), json!([1, 2]));
        assert!(!active());
    }

    #[test]
    fn an_inner_phase_stops_the_clock_of_the_outer_one_and_work_on_other_threads_is_divided() {
        let mut request = json!({"timing":true});
        let timer = begin(&mut request).unwrap().unwrap();
        {
            let _outer = span(Phase::Verify);
            std::thread::sleep(Duration::from_millis(20));
            {
                let _inner = span(Phase::Save);
                std::thread::sleep(Duration::from_millis(40));
            }
            let started = Instant::now();
            std::thread::sleep(Duration::from_millis(40));
            divide(started, &[(Phase::Raster, Duration::from_millis(300), 4), (Phase::Encode, Duration::from_millis(100), 4)]);
        }
        let timing = timer.finish(Ok(json!({}))).unwrap()["timing"].clone();
        let phase = |name: &str| timing["phases"][name].as_f64().unwrap();
        // A sleep is never shorter than asked, but a busy machine makes it any amount longer, so a phase has a lower bound only.
        assert!(phase("verify") >= 20.0 && phase("save") >= 40.0 && phase("raster") >= 30.0 && phase("encode") >= 10.0, "{timing}");
        assert!((phase("raster") / phase("encode") - 3.0).abs() < 0.01, "{timing}");
        assert_eq!(timing["counts"], json!({"verify":1,"save":1,"raster":4,"encode":4}));
        // The phases add up to the total only while the outer one has neither the 40 ms of the inner one nor the 40 ms that were divided.
        let sum: f64 = timing["phases"].as_object().unwrap().values().map(|value| value.as_f64().unwrap()).sum();
        assert!((sum - timing["total"].as_f64().unwrap()).abs() < 0.01, "{timing}");
    }

    #[test]
    fn a_phase_measured_outside_is_added_to_an_answer_with_timing_only() {
        let mut plain = json!({"document":{}});
        add_phase(&mut plain, "read", Duration::from_millis(5));
        assert_eq!(plain, json!({"document":{}}));
        let mut timed = json!({"timing":{"unit":"ms","total":10.5,"phases":{"parse":1.0,"other":9.5},"counts":{"parse":1}}});
        add_phase(&mut timed, "parse", Duration::from_micros(2500));
        add_phase(&mut timed, "serialise", Duration::from_millis(4));
        assert_eq!(timed, json!({"timing":{"unit":"ms","total":17.0,"phases":{"parse":3.5,"serialise":4.0,"other":9.5},"counts":{"parse":2,"serialise":1}}}));
    }
}
