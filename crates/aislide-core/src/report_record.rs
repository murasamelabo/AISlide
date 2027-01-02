//! The report that a presentation was made from, in the record of its file (`provenance::Metadata`) and beside the slides that it has by now. It has the sections
//! whose slides are still there, in the order of these. What the slides say does not change it: it is what they were made from.
use crate::{ids::{of_sections, titled, Ids}, model::Deck, preflight::{nodes, serialized_bytes}, report::{ReportInput, Section}, report_pictures::{missing, RESERVE}, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The version of the field. It goes up when a report of the version before can no longer be read. The file then opens without it.
const VERSION: u64 = 1;

/// What the answer to a save begins with where the file has the report.
pub(crate) const IN_FILE: &str = "REPORT_IN_FILE";

/// How a saved record has the report: as the document has it, with so many of its pictures by name only, or not at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept { Whole, Named(usize), Left }

/// Takes the sections out of a report that have no slide in `deck`, and answers with them. The others get the order of the slides. A report without any is none.
pub(crate) fn follow(report: &mut Option<ReportInput>, deck: &Deck) -> Vec<Section> {
    let Some(followed) = report else { return Vec::new(); };
    let places: BTreeMap<&str, usize> = deck.slides.iter().enumerate().map(|(place, slide)| (slide.id.as_str(), place)).collect();
    let (mut sections, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut followed.sections).into_iter().partition(|section| places.contains_key(section.id.as_str()));
    sections.sort_by_key(|section| places[section.id.as_str()]);
    if sections.is_empty() { *report = None; } else { followed.sections = sections; }
    gone
}

/// What the record of a file with the slides of `deck` has of this report, and the sections that are left out because they have no slide.
pub(crate) fn stored(report: Option<&ReportInput>, deck: &Deck) -> Result<(Option<Value>, Vec<Section>)> {
    let mut report = report.cloned();
    let gone = follow(&mut report, deck);
    let input = report.map(serde_json::to_value).transpose()?;
    Ok((input.map(|input| json!({"version":VERSION,"input":input})), gone))
}

/// The sections of the report in a record that the report of the document does not have. A report that cannot be read has said so when the file was opened.
pub(crate) fn unread(stored: Option<&Value>, report: Option<&ReportInput>) -> Vec<Section> {
    let Some(mut stored) = stored.and_then(|stored| serde_json::from_value::<ReportInput>(stored["input"].clone()).ok()) else { return Vec::new(); };
    let known: BTreeSet<&str> = report.into_iter().flat_map(|report| &report.sections).map(|section| section.id.as_str()).collect();
    stored.sections.retain(|section| !known.contains(section.id.as_str()));
    stored.sections
}

/// What the answer to a save says about the report. `kept` is how the record has it, if it does, `gone` are the sections without a slide, and `unread` those that only
/// the record of the unchanged file has.
pub(crate) fn note(kept: Option<Kept>, gone: &[Section], unread: &[Section]) -> Option<String> {
    let more = match kept {
        None if gone.is_empty() => return None,
        None => return Some("REPORT_NOT_IN_FILE: no slide has the id of a section of the report; the presentation is saved without it".into()),
        Some(Kept::Left) => return Some("REPORT_NOT_IN_FILE: the report has no room in the record of the file or, once that is opened, in its capacity profile, or it has a character that the record cannot hold; the presentation is saved without it".into()),
        Some(Kept::Named(pictures)) => format!(". Pictures that no slide shows are in it by name only, for want of room: {pictures}"),
        Some(Kept::Whole) => String::new(),
    };
    let mut left = if gone.is_empty() { String::new() } else { format!(". It is without the sections that have no slide: {}", titled(gone)) };
    if !unread.is_empty() { left.push_str(&format!(". Nothing was edited, so the file still has sections that the presentation does not have: {}. The first edit or a clean copy takes them out", titled(unread))); }
    Some(format!("{IN_FILE}: the file has the report that the presentation was made from, with its texts, numbers, notes and pictures, also where the slides say something else by now or do not show them any more. export_clean_copy with categories [\"definition\"] makes a copy without the report, the sources and the definitions of the parts{more}{left}"))
}

/// The report of the record of a file that is opened with the slides of `deck`. It can take `room` bytes of the document, some of which stay for edits, and `values`
/// JSON values. The IDs of what has left it are gone. Whatever is wrong with it, the file opens, and a warning says so.
pub(crate) fn imported(stored: &Value, room: usize, values: usize, deck: &Deck, ids: &mut Ids, warnings: &mut Vec<String>) -> Option<ReportInput> {
    let report = match read(stored, room, values) {
        Ok(report) => report,
        Err(reason) => {
            let reason: String = reason.chars().take(200).collect();
            warnings.push(format!("REPORT_NOT_READ: the file has the report that it was made from, but {reason}. The presentation opens without it, and the first edit takes it out of the file"));
            return None;
        }
    };
    let mut report = Some(report);
    let gone = follow(&mut report, deck);
    if !gone.is_empty() {
        for id in of_sections(&gone) { ids.retire(id); }
        let rest = if report.is_some() { "The other sections follow the order of the slides" } else { "No section is left" };
        warnings.push(format!("REPORT_SECTIONS_REMOVED: slides of the report are not in this file, so the report does not have their sections: {}. {rest}. An unchanged save leaves them in the file, and the first edit or a clean copy takes them out", titled(&gone)));
    }
    let unknown = report.as_ref().and_then(|report| missing(report, deck).ok()).unwrap_or_default();
    if !unknown.is_empty() { warnings.push(format!("REPORT_PICTURES_MISSING: the report names pictures that are not in this file, in these sections: {}", titled(&unknown))); }
    report
}

/// The report of a record, or why it cannot be had.
fn read(stored: &Value, room: usize, values: usize) -> std::result::Result<ReportInput, String> {
    if stored["version"].as_u64() != Some(VERSION) { return Err("another version of AISlide wrote it".into()); }
    let input = &stored["input"];
    let report: ReportInput = serde_json::from_value(input.clone()).map_err(|error| format!("it cannot be read ({error})"))?;
    crate::report::validate(&report).map_err(|error| format!("it is not valid ({error})"))?;
    let size = serialized_bytes(&report, usize::MAX, "report").map_err(|error| error.to_string())?;
    if size.saturating_add(RESERVE) > room || nodes(input) > values { return Err("the capacity profile leaves no room for it".into()); }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document, package::Package, provenance::read_stored, report::Layout};
    use base64::{engine::general_purpose::STANDARD, Engine};

    /// A deck of empty slides with these IDs.
    fn deck(ids: impl Iterator<Item = String>) -> Deck {
        let mut deck = crate::editing::create_plain("report".into(), "Synthetic report".into()).unwrap().deck;
        deck.slides = ids.map(|id| { let mut slide = deck.slides[0].clone(); slide.id = id; slide }).collect();
        deck
    }

    fn report(sections: Vec<Section>) -> ReportInput { ReportInput { title: "Synthetic report".into(), subtitle: String::new(), period: String::new(), source: "Synthetic data".into(), sections } }

    fn section(id: &str, title: &str) -> Section { let mut section = Section::new(title, Layout::Statement); section.id = id.into(); section.body = vec!["One sentence.".into()]; section }

    /// The document of the report with an empty slide for each section, what saving it says, and the report in the record of the file.
    fn saved(report: ReportInput) -> (document::Document, Vec<String>, Option<Value>) {
        let slides = deck(report.sections.iter().map(|section| section.id.clone()));
        let document = document::create("report".into(), slides, Vec::new(), Vec::new(), Some(report)).unwrap();
        let answer = document::export_presentation(&document).unwrap();
        let bytes = STANDARD.decode(answer["base64"].as_str().unwrap()).unwrap();
        let record = read_stored(&Package::open(bytes).unwrap()).unwrap().and_then(|(_, metadata)| metadata.report);
        (document, serde_json::from_value(answer["warnings"].clone()).unwrap(), record)
    }

    #[test]
    fn a_report_follows_its_slides() {
        let whole = report([("s1", "One"), ("s2", "Two"), ("s3", "Three")].map(|(id, title)| section(id, title)).to_vec());
        let followed = |ids: &[&str]| {
            let mut report = Some(whole.clone());
            let gone = follow(&mut report, &deck(ids.iter().map(|id| (*id).to_owned())));
            (report.map(|report| report.sections.into_iter().map(|section| section.id).collect::<Vec<_>>()), titled(&gone))
        };
        let ids = |ids: &[&str]| Some(ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>());
        assert_eq!(followed(&["s1", "s2", "s3"]), (ids(&["s1", "s2", "s3"]), String::new()));
        assert_eq!(followed(&["s3", "own", "s1"]), (ids(&["s3", "s1"]), "s2 \"Two\"".into()));
        assert_eq!(followed(&["own"]), (None, "s1 \"One\", s2 \"Two\", s3 \"Three\"".into()));
    }

    #[test]
    fn a_long_list_of_sections_has_the_titles_of_the_first_ones() {
        let sections: Vec<_> = (1..=10).map(|number| section(&format!("s{number}"), "Synthetic")).collect();
        let told = titled(&sections);
        assert_eq!((told.matches("\"Synthetic\"").count(), told.ends_with("s8 \"Synthetic\", s9, s10")), (8, true), "{told}");
    }

    #[test]
    fn the_largest_pictures_are_named_where_the_record_has_no_room_for_them() {
        let pictures = [(1_000_000, 1u8), (750_000, 2)].map(|(bytes, fill)| STANDARD.encode(vec![fill; bytes]));
        let sections = pictures.iter().enumerate().map(|(at, base64)| {
            let mut section = section(&format!("s{}", at + 1), "Picture");
            section.layout = Layout::Image;
            section.image = Some(crate::report::ReportImage { base64: base64.clone(), mime_type: "image/png".into(), alt: "Synthetic".into(), caption: String::new(), arrangement: None, focus: None });
            section
        }).collect();
        let (document, notes, record) = saved(report(sections));
        let record = record.unwrap();
        let of = |at: usize| record["input"]["sections"][at]["image"]["base64"].as_str().unwrap();
        assert_eq!(of(0), crate::report_pictures::name_of(&pictures[0]).unwrap());
        assert!(of(1) == pictures[1], "the smaller one has room");
        assert!(matches!(&notes[..], [note] if note.starts_with(IN_FILE) && note.contains("for want of room: 1")), "{notes:?}");
        assert!(document.report.unwrap().sections[0].image.as_ref().unwrap().base64 == pictures[0], "the document still has it");
    }

    #[test]
    fn a_report_without_room_in_the_record_does_not_stop_a_save() {
        // More than 2 MiB of notes, and more than 100,000 nodes of XML in less.
        let long = (1..=256).map(|number| { let mut section = section(&format!("s{number}"), "Long"); section.notes = "あ".repeat(4000); section }).collect();
        let many = (1..=170).map(|number| {
            let mut section = section(&format!("s{number}"), "Many");
            section.rows = vec![vec!["1".into(); 8]; 12];
            let series = (0..6).map(|series| json!({"name":format!("Series {series}"),"values":vec![1.0; 32],"color":"087F73"})).collect::<Vec<_>>();
            section.chart = Some(serde_json::from_value(json!({"kind":"column","categories":(0..32).map(|index| index.to_string()).collect::<Vec<_>>(),"series":series})).unwrap());
            section
        }).collect();
        for (what, sections) in [("long", long), ("many", many)] {
            let report = report(sections);
            let size = serde_json::to_vec(&report).unwrap().len();
            assert_eq!(size > 2 * 1024 * 1024, what == "long", "{what}: {size}");
            let (_, notes, record) = saved(report);
            assert!(record.is_none() && matches!(&notes[..], [note] if note.starts_with("REPORT_NOT_IN_FILE: the report has no room")), "{what}: {notes:?}");
        }
    }

    #[test]
    fn a_report_is_read_only_where_the_document_has_room_for_it() {
        let slides = deck(["s1", "s2"].into_iter().map(str::to_owned));
        let (record, _) = stored(Some(&report(vec![section("s1", "One"), section("s2", "Two")])), &slides).unwrap();
        let (size, values) = (serde_json::to_vec(&record.as_ref().unwrap()["input"]).unwrap().len(), nodes(&record.as_ref().unwrap()["input"]));
        for (room, values, expected) in [(size + RESERVE, values, true), (size + RESERVE - 1, values, false), (0, values, false), (usize::MAX, values - 1, false)] {
            let mut warnings = Vec::new();
            let read = imported(record.as_ref().unwrap(), room, values, &slides, &mut Ids::default(), &mut warnings);
            assert_eq!(read.is_some(), expected, "{room} {values}");
            assert_eq!(warnings.iter().map(|warning| warning.starts_with("REPORT_NOT_READ") && warning.contains("no room")).collect::<Vec<_>>(), if expected { vec![] } else { vec![true] });
        }
    }

    #[test]
    fn saving_says_which_sections_have_no_slide() {
        let made = |ids: &[&str]| {
            let document = document::create("report".into(), deck(ids.iter().map(|id| (*id).to_owned())), Vec::new(), Vec::new(), Some(report(vec![section("s1", "One"), section("s2", "Two")]))).unwrap();
            document::export_presentation(&document).unwrap()["warnings"].clone()
        };
        let one = made(&["s2"]).to_string();
        assert!(one.contains(IN_FILE) && one.contains("no slide: s1") && !one.contains("s2"), "{one}");
        let none = made(&["own"]).to_string();
        assert!(none.contains("REPORT_NOT_IN_FILE: no slide has the id"), "{none}");
    }
}
