use crate::{model::{CELL, ChartKind, ChartSeries, Element, element_list, valid_text}, report::{CompiledReport, Layout, Metric, ReportChart, ReportInput, Section, compile_report_with}, setup::Setup, sources::{SourceDocument, validate_source}, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, ops::Range};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataMapping {
    pub title: String, pub period: String, pub table_index: usize, pub category_column: usize,
    pub value_columns: Vec<usize>, pub row_start: usize, pub row_count: usize, pub chart_kind: ChartKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceBinding {
    pub slide_id: String, pub element_id: String, pub field: String,
    pub source_id: String, pub source_sha256: String, pub locator: String,
    pub value: Value, pub raw_value: Value, pub transform: String,
    #[serde(default)]
    pub stale: bool,
}

/// What the notes of a slide say about the file that it was made from. `selection` names the cells.
pub(crate) fn source_note(source: &SourceDocument, selection: &str) -> String {
    let citation = source.attribution.as_ref().map(|attribution| format!("\nCitation: {}\nURL (not fetched by the core): {}\nLicense: {}\nTransformation: {}", attribution.citation, attribution.url, attribution.license, attribution.transformation));
    format!("\n\nSource ID: {}\nSelection: {selection}{}", source.id, citation.unwrap_or_default())
}

#[derive(Serialize)]
pub struct DataReport { pub report: ReportInput, pub compiled: CompiledReport, pub bindings: Vec<SourceBinding> }

fn section(title: &str, layout: Layout, body: Vec<String>) -> Section {
    Section { body, ..Section::new(title, layout) }
}

/// A name that is too long for a slide, with its beginning and its end.
fn short(name: &str, most: usize) -> String {
    let count = name.chars().count();
    if count <= most { return name.into(); }
    let tail = most / 4;
    name.chars().take(most - tail - 1).chain(['\u{2026}']).chain(name.chars().skip(count - tail)).collect()
}

/// Rows on as few pages as hold `most` of them, as many on each as on the others.
fn pages(rows: usize, most: usize) -> Vec<Range<usize>> {
    let count = rows.div_ceil(most);
    (0..count).map(|page| page * rows / count..(page + 1) * rows / count).collect()
}

/// What is wrong with the report in the words of whoever has chosen the cells, who does not know its sections: `places` says what each of them shows.
fn told(error: Error, places: &[String]) -> Error {
    let say = |reason: String| {
        let reason = reason.replace("report.period and report.sections[0].body do", "mapping.period does").replace("report.sections[0].title", "mapping.title").replace("report.title", "mapping.title").replace("report.period", "mapping.period");
        let named = places.iter().enumerate().fold(reason.clone(), |reason, (index, place)| reason.replace(&format!("report.sections[{index}]"), place));
        if named == reason { reason } else { format!("{named}. Choose fewer columns, or shorten their names and cells in the file") }
    };
    match error { Error::Invalid(reason) => Error::Invalid(say(reason)), Error::Limit(reason) => Error::Limit(say(reason)), other => other }
}

pub(crate) fn display(value: &Value) -> String { match value { Value::String(text) => text.clone(), Value::Null => String::new(), value => value.to_string() } }

pub(crate) fn number(value: &Value) -> Result<f64> {
    let parsed = match value { Value::Number(value) => value.as_f64(), Value::String(value) => value.trim().parse::<f64>().ok(), _ => None };
    parsed.filter(|number| number.is_finite() && number.abs() <= 1e15).ok_or_else(|| Error::Invalid("selected numeric cell is missing, nonnumeric, a formula, or outside +/-1e15; no imputation was applied".into()))
}

pub fn data_report(source: &SourceDocument, mapping: &DataMapping, setup: &Setup) -> Result<DataReport> {
    validate_source(source)?; valid_text(&mapping.title, 120)?; valid_text(&mapping.period, 80)?;
    let table = source.tables.get(mapping.table_index).ok_or_else(|| Error::Invalid("selected source table does not exist".into()))?;
    if mapping.category_column >= table.columns.len() || mapping.value_columns.is_empty() || mapping.value_columns.len() > 6 || !(1..=32).contains(&mapping.row_count) { return Err(Error::Invalid("select a category, 1-6 numeric columns, and 1-32 rows".into())); }
    let mut columns = BTreeSet::new();
    if mapping.value_columns.iter().any(|column| *column >= table.columns.len() || !columns.insert(*column)) { return Err(Error::Invalid("numeric columns must exist and be distinct".into())); }
    let end = mapping.row_start.checked_add(mapping.row_count).filter(|end| *end <= table.rows.len()).ok_or_else(|| Error::Invalid("selected row range is outside the source".into()))?;
    let selected = &table.rows[mapping.row_start..end];
    let cell = |row: usize, column: usize, error: Error| {
        let place = format!("{} (row {} of column \"{}\")", table.locators[mapping.row_start + row][column], mapping.row_start + row + 1, short(&table.columns[column], 40));
        match error { Error::Invalid(reason) => Error::Invalid(format!("{place}: {reason}")), Error::Limit(reason) => Error::Limit(format!("{place}: {reason}")), other => other }
    };
    let categories: Vec<String> = selected.iter().map(|row| display(&row[mapping.category_column])).collect();
    for (row, category) in categories.iter().enumerate() {
        valid_text(category, 80).and_then(|()| if category.is_empty() { Err(Error::Invalid("category cells must not be empty".into())) } else { Ok(()) }).map_err(|error| cell(row, mapping.category_column, error))?;
    }
    // Without a color of its own a series takes the next accent of the deck's theme.
    let series = mapping.value_columns.iter().map(|column| Ok(ChartSeries { name: table.columns[*column].clone(), values: selected.iter().enumerate().map(|(at, row)| number(&row[*column]).and_then(|value| valid_text(&display(&row[*column]), CELL).map(|()| value)).map_err(|error| cell(at, *column, error))).collect::<Result<Vec<_>>>()?, ..Default::default() })).collect::<Result<Vec<_>>>()?;
    // The notes of each slide have the whole name, in the source of the report.
    let file = short(&source.name, 80);
    // So much of it has room at the foot in every design, whatever letters it has.
    let foot = format!("{} / {}", short(&source.name, 60), short(&table.name, 30));
    let mut sections = vec![
        section(&mapping.title, Layout::Cover, vec!["SOURCE-BOUND DATA REPORT".into()]),
        section("Source and selection", Layout::Columns, vec![format!("File\n{file}"), format!("Table\n{}", table.name), format!("Rows {}-{}\nSelected explicitly. The source data is not independently verified.", mapping.row_start + 1, end)]),
        section("Selected data scope", Layout::Metrics, vec!["Note: counts describe the selected input rectangle, not business outcomes.".into()]),
    ];
    sections[2].metrics = [Metric { label: "Rows selected".into(), value: mapping.row_count.to_string(), ..Default::default() }, Metric { label: "Numeric series".into(), value: series.len().to_string(), ..Default::default() }, Metric { label: "Provided values".into(), value: (mapping.row_count * series.len()).to_string(), ..Default::default() }].into();
    // The links of each section. Its slide and the chart or the table there have their IDs as soon as the report is compiled.
    let mut linked: Vec<(usize, SourceBinding)> = Vec::new();
    for (position, (title, kind)) in [("Provided values by category", mapping.chart_kind), ("Ordered values", ChartKind::Line), ("Category comparison", ChartKind::Bar)].into_iter().enumerate() {
        let mut slide = Section { source: foot.clone(), ..section(title, Layout::Chart, vec!["Note: same source values on each chart; no causal inference.".into()]) };
        slide.chart = Some(ReportChart { kind, categories: categories.clone(), series: series.clone(), options: Default::default() });
        for (row_index, row) in selected.iter().enumerate() {
            for (series_index, column) in mapping.value_columns.iter().enumerate() {
                linked.push((position + 3, SourceBinding { slide_id: String::new(), element_id: String::new(), field: format!("/series/{series_index}/values/{row_index}"), source_id: source.id.clone(), source_sha256: source.sha256.clone(), locator: table.locators[mapping.row_start + row_index][*column].clone(), value: json!(series[series_index].values[row_index]), raw_value: row[*column].clone(), transform: "strict_numeric".into(), stale: false }));
            }
            linked.push((position + 3, SourceBinding { slide_id: String::new(), element_id: String::new(), field: format!("/categories/{row_index}"), source_id: source.id.clone(), source_sha256: source.sha256.clone(), locator: table.locators[mapping.row_start + row_index][mapping.category_column].clone(), value: json!(categories[row_index]), raw_value: row[mapping.category_column].clone(), transform: "display_scalar".into(), stale: false }));
        }
        sections.push(slide);
    }
    let selected_columns: Vec<usize> = std::iter::once(mapping.category_column).chain(mapping.value_columns.iter().copied()).collect();
    let mut report = ReportInput { title: mapping.title.clone(), subtitle: file.clone(), period: mapping.period.clone(), source: format!("{} / SHA-256 {} / input data not independently verified", source.name, source.sha256), sections: Vec::new() };
    let tables = |pages: &[Range<usize>]| -> Vec<Section> { pages.iter().enumerate().map(|(page, rows)| {
        let mut slide = Section { source: foot.clone(), ..section(&format!("Source rows / {}", page + 1), Layout::Table, Vec::new()) };
        // A line below the table would take the room of two rows from it.
        slide.notes = "Values retain source order; spreadsheet formulas are not recalculated.".into();
        slide.rows.push(selected_columns.iter().map(|column| table.columns[*column].clone()).collect());
        slide.rows.extend(selected[rows.clone()].iter().map(|row| selected_columns.iter().map(|column| display(&row[*column])).collect()));
        slide
    }).collect() };
    // As many rows on a page as the design has room for. Below the header a table takes eleven.
    let mut split = pages(selected.len(), 11);
    while split[split.len() - 1].len() > 1 {
        // The first page without room is enough to know that.
        if tables(&split).into_iter().all(|page| { report.sections = vec![page]; compile_report_with(&report, setup).is_ok() }) { break; }
        split = pages(selected.len(), split[split.len() - 1].len() - 1);
    }
    let first = sections.len();
    for (page, rows) in split.iter().enumerate() {
        for (line, row_index) in rows.clone().enumerate() {
            for (output_column, column) in selected_columns.iter().enumerate() {
                let value = &selected[row_index][*column];
                linked.push((first + page, SourceBinding { slide_id: String::new(), element_id: String::new(), field: format!("/rows/{}/{output_column}", line + 1),
                    source_id: source.id.clone(), source_sha256: source.sha256.clone(), locator: table.locators[mapping.row_start + row_index][*column].clone(), value: json!(display(value)), raw_value: value.clone(), transform: "display_scalar".into(), stale: false }));
            }
        }
    }
    sections.extend(tables(&split));
    for title in ["Reading the evidence", "Validation boundaries"].iter().skip(split.len() - 1) {
        sections.push(section(title, Layout::Columns, vec!["Retained\nThe source values and their exact cell locations.".into(), "Not filled in\nMissing values are not replaced with zero.".into(), "Not established\nParsing shows the structure of the data, not factual correctness or statistical significance.".into()]));
    }
    sections.push(section("From source to presentation", Layout::Process, vec!["Read source".into(), "Map fields".into(), "Validate values".into(), "Export a copy".into()]));
    sections.push(section("Interpretation limits", Layout::Columns, vec!["Provided values only\nPatterns, causes and recommendations require domain review.".into(), "Connecting lines\nThey follow the order of the source rows and do not establish a time series.".into()]));
    sections.push(section("Source identity", Layout::Columns, vec![format!("File\n{file}"), format!("SHA-256\n{}", source.sha256), "What it shows\nHashes of the bytes and of the extracted content support integrity checks, not authentication or fact verification.".into()]));
    report.sections = sections;
    let report = crate::ids::filled(&report)?.into_owned();
    let names = selected_columns.iter().map(|column| format!("\"{}\"", short(&table.columns[*column], 30))).collect::<Vec<_>>().join(", ");
    let mut compiled = compile_report_with(&report, setup).map_err(|error| told(error, &report.sections.iter().enumerate().map(|(index, section)| {
        let rows = index.checked_sub(first).and_then(|page| split.get(page)).cloned().unwrap_or(0..selected.len());
        format!("the slide \"{}\" with rows {}-{} and the columns {names}", section.title, mapping.row_start + rows.start + 1, mapping.row_start + rows.end)
    }).collect::<Vec<_>>()))?;
    // A slide of these has one chart or one table, which shows the values.
    let shown: Vec<Option<String>> = compiled.deck.slides.iter().map(|slide| element_list(&slide.elements).into_iter().find(|element| matches!(element, Element::Chart { .. } | Element::Table { .. })).map(|element| element.bounds().0.to_owned())).collect();
    let bindings = linked.into_iter().map(|(section, binding)| {
        let element_id = shown[section].clone().ok_or_else(|| Error::Invalid(format!("the slide \"{}\" does not show its values", report.sections[section].title)))?;
        Ok(SourceBinding { slide_id: report.sections[section].id.clone(), element_id, ..binding })
    }).collect::<Result<_>>()?;
    let selection = format!("table {}, rows {}-{}, category column {}, numeric columns {:?}", table.name, mapping.row_start + 1, end, mapping.category_column + 1, mapping.value_columns.iter().map(|column| column + 1).collect::<Vec<_>>());
    for slide in &mut compiled.deck.slides { slide.notes.push_str(&source_note(source, &selection)); }
    crate::model::validate_deck(&compiled.deck)?;
    Ok(DataReport { report, compiled, bindings })
}