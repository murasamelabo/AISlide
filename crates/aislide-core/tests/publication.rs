use aislide_core::{document, publication::publish_presentation, report::{compile_report, sample_report}};
use std::fs;

#[test]
fn native_publication_creates_only_the_pptx_and_refuses_overwrite() {
    let directory = tempfile::tempdir().unwrap();
    let deck = compile_report(&sample_report()).unwrap().deck;
    let made = document::create("report-save".into(), deck.clone(), Vec::new(), Vec::new(), Some(sample_report())).unwrap();
    let document = document::create("one-file-save".into(), deck, Vec::new(), Vec::new(), None).unwrap();
    let path = directory.path().join("single.pptx");
    let published = publish_presentation(&document, &path).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK"));
    assert_eq!((published.bytes, published.warnings), (bytes.len(), vec![]));
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(publish_presentation(&document, &path).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(publish_presentation(&document, &directory.path().join("not-json.json")).is_err());
    let warnings = publish_presentation(&made, &directory.path().join("report.pptx")).unwrap().warnings;
    assert!(matches!(&warnings[..], [warning] if warning.starts_with("REPORT_IN_FILE")), "{warnings:?}");
}