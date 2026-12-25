//! What a request has already read from the package that its document was opened from.
//!
//! A document opened from a presentation carries that file. Sealing the document opens the file to tell which managed parts are stale
//! and to check that the deck can still be saved into it, and one edit seals twice: the document it is given and the document it
//! produces. Other steps of the same request (the guard for regenerated parts, a selection, the export) open the file again. The file
//! does not change within a request, so the opened package, the deck read from it and the last deck saved into it are kept for the
//! thread, and are gone when the request has ended (`keeping`). The key is the SHA-256 of the decoded bytes at hand, never the digest
//! that a document states, so that a forged origin cannot meet the entry of another file. One origin is kept: a request works on one
//! presentation, and its package can be large.

use crate::{native::NativeDeck, package::Package, Result};
use sha2::{Digest, Sha256};
use std::{cell::{Cell, RefCell}, marker::PhantomData, sync::Arc};

/// A saved presentation is remembered up to the largest archive that any capacity profile exports.
const MAX_SAVED_BYTES: usize = crate::limits::LARGE.archive_bytes;

pub(crate) fn digest(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }

/// The decoded package of an origin and its digest.
pub(crate) struct Origin { bytes: Arc<Vec<u8>>, sha256: String }

#[derive(Default)]
struct Entry {
    sha256: String,
    package: Option<Package>,
    native: Option<Arc<NativeDeck>>,
    /// The first reading, where that is another deck than `native` (`Origin::native_for`).
    first: Option<Arc<NativeDeck>>,
    /// The digests of the canonical forms of `first.deck` and `native.deck`, which a save compares with the deck it is given. A deck that
    /// is the same either way has the first.
    native_deck_sha256: [Option<String>; 2],
    /// What the file shows with other themes, masters and layouts (`environment`), by the digest of these: before an edit and after it.
    shown: Vec<(String, Arc<crate::environment::Shown>)>,
    saved: Option<Saved>,
}

/// The presentation that saving a deck into the origin gave: `deck_sha256` is the digest of the canonical form of that deck as the save
/// compares it, and `native` tells which of the two ways of saving it was.
struct Saved { native: bool, deck_sha256: String, bytes: Arc<Vec<u8>> }

thread_local! {
    static CACHE: RefCell<Option<Entry>> = const { RefCell::new(None) };
    /// How many `Keeping` live on this thread.
    static KEEPING: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// Lets a test run the same request with nothing remembered.
    pub(crate) static DISABLED: Cell<bool> = const { Cell::new(false) };
}

fn disabled() -> bool {
    #[cfg(test)]
    { DISABLED.with(Cell::get) }
    #[cfg(not(test))]
    { false }
}

/// What this thread reads from an origin is kept while one of these lives, and goes with the last of them. It belongs to its thread.
pub(crate) struct Keeping(PhantomData<*const ()>);

/// Keeps what is read from an origin until the answer is dropped: for a request, or for a call that reads the file more than once.
/// Nothing is kept outside of it. The desktop application answers requests on threads that live on, and shows a dialog between two
/// calls into this library: a presentation can be large, and it would stay in memory for as long.
pub(crate) fn keeping() -> Keeping {
    KEEPING.with(|keeping| keeping.set(keeping.get() + 1));
    Keeping(PhantomData)
}

impl Drop for Keeping {
    fn drop(&mut self) {
        let others = KEEPING.with(|keeping| { keeping.set(keeping.get() - 1); keeping.get() });
        if others == 0 { CACHE.with(|cache| cache.take()); }
    }
}

impl Origin {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        let _phase = crate::timing::span(crate::timing::Phase::Origin);
        let sha256 = digest(&bytes);
        Self { bytes: Arc::new(bytes), sha256 }
    }

    pub(crate) fn sha256(&self) -> &str { &self.sha256 }

    pub(crate) fn bytes(&self) -> &Arc<Vec<u8>> { &self.bytes }

    /// Reads what is kept for this origin. Nothing is kept for another origin.
    fn kept<T>(&self, read: impl FnOnce(&Entry) -> Option<T>) -> Option<T> {
        if disabled() { return None; }
        CACHE.with(|cache| cache.borrow().as_ref().filter(|entry| entry.sha256 == self.sha256).and_then(read))
    }

    /// Keeps something for this origin, in place of what was kept for another origin.
    fn keep(&self, write: impl FnOnce(&mut Entry)) {
        if disabled() || KEEPING.with(Cell::get) == 0 { return; }
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.as_ref().is_none_or(|entry| entry.sha256 != self.sha256) { *cache = Some(Entry { sha256: self.sha256.clone(), ..Entry::default() }); }
            if let Some(entry) = cache.as_mut() { write(entry); }
        });
    }

    /// The opened package. The caller gets its own copy to change; the copy shares the archive and its expanded parts.
    pub(crate) fn package(&self) -> Result<Package> {
        if let Some(package) = self.kept(|entry| entry.package.clone()) { return Ok(package); }
        let _phase = crate::timing::span(crate::timing::Phase::Origin);
        let package = Package::open_shared(Arc::clone(&self.bytes))?;
        self.keep(|entry| entry.package = Some(package.clone()));
        Ok(package)
    }

    /// The opened package and the deck read from it.
    pub(crate) fn native(&self) -> Result<(Package, Arc<NativeDeck>)> {
        let package = self.package()?;
        if let Some(native) = self.kept(|entry| entry.native.clone()) { return Ok((package, native)); }
        let _phase = crate::timing::span(crate::timing::Phase::Origin);
        let native = Arc::new(crate::native::read(&package)?);
        self.keep(|entry| entry.native = Some(Arc::clone(&native)));
        Ok((package, native))
    }

    /// The deck as a document has it that was opened from this origin (`ImportedOrigin::reading`). For most files both readings are the same.
    pub(crate) fn native_for(&self, reading: crate::reading::Reading) -> Result<(Package, Arc<NativeDeck>)> {
        let read = self.native();
        // A document of an earlier version does not depend on what the second reading makes of its file.
        let native = match (reading, read) { (crate::reading::Reading::Second, read) => return read, (_, Ok((package, native))) if !native.differs => return Ok((package, native)), (_, read) => read.ok().map(|(_, native)| native) };
        let package = self.package()?;
        if let Some(first) = self.kept(|entry| entry.first.clone()) { return Ok((package, first)); }
        let _phase = crate::timing::span(crate::timing::Phase::Origin);
        let mut first = crate::native::read_first(&package)?;
        // The text styles that cannot be drawn are the same for both.
        if let Some(native) = native { first.text_losses = native.text_losses.clone(); }
        let first = Arc::new(first);
        self.keep(|entry| entry.first = Some(Arc::clone(&first)));
        Ok((package, first))
    }

    /// What the file shows with the themes, the masters and the layouts of this digest, when it was one of the last two.
    pub(crate) fn shown(&self, key: &str) -> Option<Arc<crate::environment::Shown>> { self.kept(|entry| entry.shown.iter().find(|(other, _)| other == key).map(|(_, shown)| Arc::clone(shown))) }

    pub(crate) fn remember_shown(&self, key: String, shown: &Arc<crate::environment::Shown>) {
        self.keep(|entry| { if entry.shown.len() > 1 { entry.shown.remove(0); } entry.shown.push((key, Arc::clone(shown))); });
    }

    /// The digest of the canonical form of a deck read from the package.
    pub(crate) fn native_deck_sha256(&self, native: &NativeDeck) -> Result<String> {
        let reading = usize::from(native.differs);
        if let Some(sha256) = self.kept(|entry| entry.native_deck_sha256[reading].clone()) { return Ok(sha256); }
        let sha256 = digest(&crate::canonical::bytes(&native.deck)?);
        self.keep(|entry| entry.native_deck_sha256[reading] = Some(sha256.clone()));
        Ok(sha256)
    }

    /// The presentation that the deck with this canonical digest was saved as, when it was the last one saved into this origin.
    pub(crate) fn saved(&self, native: bool, deck_sha256: &str) -> Option<Arc<Vec<u8>>> {
        self.kept(|entry| entry.saved.as_ref().filter(|saved| saved.native == native && saved.deck_sha256 == deck_sha256).map(|saved| Arc::clone(&saved.bytes)))
    }

    pub(crate) fn remember_saved(&self, native: bool, deck_sha256: String, bytes: &Arc<Vec<u8>>) {
        if bytes.len() > MAX_SAVED_BYTES { return; }
        self.keep(|entry| entry.saved = Some(Saved { native, deck_sha256, bytes: Arc::clone(bytes) }));
    }
}

#[cfg(test)]
pub(crate) fn clear() { CACHE.with(|cache| *cache.borrow_mut() = None); }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Document, protocol::execute_request};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde_json::{json, Value};

    fn parsed(value: &Value) -> Document { serde_json::from_value(value.clone()).unwrap() }

    /// A deck with a managed part and a picture, saved as a PPTX and opened again, so that the document carries the file as its origin.
    fn opened(id: &str) -> Value {
        let created = serde_json::to_value(crate::editing::create(id.into(), format!("Synthetic {id}")).unwrap()).unwrap();
        let slide = created["deck"]["slides"][0]["id"].clone();
        let mut pixels = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(8, 6, image::Rgba([32, 96, 160, 255])).write_to(&mut pixels, image::ImageFormat::Png).unwrap();
        let managed = execute_request(json!({"op":"apply_operations","document":created,"expected_revision":0,"expected_hash":created["hash"],"operations":[
            {"op":"add_part","slide_id":slide,"id":"steps","spec":{"version":1,"preset":"list-horizontal/balanced","title":"Synthetic steps","subtitle":"Synthetic example","data":{"kind":"items","items":[{"label":"Check"},{"label":"Act"}]}}},
            {"op":"add_picture","slide_id":slide,"id":"photo","base64":STANDARD.encode(pixels.into_inner()),"mime_type":"image/png","alt":"Synthetic picture"}
        ]})).unwrap();
        let exported = execute_request(json!({"op":"export_presentation","document":managed["document"]})).unwrap();
        let document = execute_request(json!({"op":"open_presentation","id":id,"base64":exported["base64"]})).unwrap()["document"].clone();
        assert!(document["origin"]["native"] == true && !document["parts"].as_array().unwrap().is_empty());
        document
    }

    fn notes(document: &Value, text: &str) -> Value {
        json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"update_notes","slide_id":document["deck"]["slides"][0]["id"],"notes":text}]})
    }

    /// The opened document after an edit, so that its deck is no longer the one that the file reads as.
    fn edited(document: &Value) -> Value { execute_request(notes(document, "A note that the file does not hold")).unwrap()["document"].clone() }

    /// What one run opened, read and wrote: archives opened, packages read as a deck, decks written into the package.
    fn counted<T>(run: impl FnOnce() -> T) -> (T, [usize; 3]) {
        let counters: [&'static std::thread::LocalKey<Cell<usize>>; 3] = [&crate::package::OPENED, &crate::native::READS, &crate::native::WRITES];
        for counter in counters { counter.with(|count| count.set(0)); }
        let result = run();
        (result, counters.map(|counter| counter.with(Cell::get)))
    }

    /// The answer of a request as the bytes it is sent as, or its error.
    fn answer(request: &Value, remembering: bool) -> std::result::Result<Vec<u8>, String> {
        clear();
        DISABLED.with(|disabled| disabled.set(!remembering));
        let result = execute_request(request.clone()).map(|value| serde_json::to_vec(&value).unwrap()).map_err(|error| error.to_string());
        DISABLED.with(|disabled| disabled.set(false));
        result
    }

    #[test]
    fn requests_answer_the_same_bytes_with_and_without_what_is_remembered() {
        let opened = opened("origin-memo");
        let edited = edited(&opened);
        let pptx = execute_request(json!({"op":"export_presentation","document":edited})).unwrap()["base64"].clone();
        let mut requests = vec![("open_presentation".to_string(), json!({"op":"open_presentation","id":"again","base64":pptx}))];
        for (label, document) in [("opened", &opened), ("edited", &edited)] {
            let slide = document["deck"]["slides"][0]["id"].clone();
            let part = document["parts"][0].clone();
            let mut spec = part["spec"].clone();
            spec["title"] = json!("Another heading");
            let update = json!({"op":"update_part","document":document,"expected_revision":document["revision"],"slide_id":part["slide_id"],"id":part["element_id"],"spec":spec});
            let updated = execute_request(update.clone()).unwrap();
            let all = [
                ("verify", json!({"op":"verify_recovery","document":document})),
                ("notes", notes(document, "Another note")),
                ("patch", json!({"op":"transaction","document":document,"transaction":{"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"replace","path":"/deck/slides/0/notes","value":"Patched"}]}})),
                ("update_part", update),
                ("undo", json!({"op":"undo_transaction","document":updated["document"],"expected_revision":updated["document"]["revision"],"receipt":updated["receipt"]})),
                ("detach_part", json!({"op":"detach_part","document":document,"expected_revision":document["revision"],"slide_id":part["slide_id"],"id":part["element_id"]})),
                ("duplicate_slide", json!({"op":"edit_slides","document":document,"expected_revision":document["revision"],"operations":[{"op":"duplicate","slide_id":slide,"id":"copy"}]})),
                ("export_presentation", json!({"op":"export_presentation","document":document})),
                ("export_project", json!({"op":"export_project","document":document})),
                ("inspect_document", json!({"op":"inspect_document","document":document})),
                ("preview", json!({"op":"preview_presentation","document":document,"options":{"page_indices":[0],"max_dimension":320,"layout":"pages","format":"png"}})),
                ("delivery", json!({"op":"prepare_delivery","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"options":{"page_indices":[0]}})),
            ];
            requests.extend(all.into_iter().map(|(name, request)| (format!("{label}: {name}"), request)));
        }
        let mut succeeded = 0;
        for (name, request) in &requests {
            let plain = answer(request, false);
            assert_eq!(answer(request, true), plain, "{name}");
            succeeded += usize::from(plain.is_ok());
        }
        // A request that fails the same way both times proves little: all but a few must succeed.
        assert!(succeeded + 4 >= requests.len(), "{succeeded} of {} requests succeeded", requests.len());
    }

    #[test]
    fn one_request_opens_and_reads_its_origin_once() {
        let opened = opened("origin-count");
        let edited = edited(&opened);
        let (document, changed) = (parsed(&opened), parsed(&edited));
        assert_eq!(counted(|| execute_request(notes(&opened, "Counted")).unwrap()).1, [1, 1, 1], "a whole request");
        // The calls below are the steps of a request, which keeps the origin until it ends.
        let _request = keeping();
        assert_eq!(counted(|| crate::document::verify(&document).unwrap().revision).1, [1, 1, 0], "verify");
        // What the verification kept answers the next one.
        assert_eq!(counted(|| crate::document::verify(&document).unwrap().revision).1, [0, 0, 0], "verify again");
        clear();
        let operations: Vec<crate::authoring_batch::Operation> = serde_json::from_value(notes(&opened, "Counted")["operations"].clone()).unwrap();
        assert_eq!(counted(|| crate::authoring_batch::apply_operations(&document, document.revision, &document.hash, &operations).unwrap().document.revision).1, [1, 1, 1], "an edit");
        // The deck of an edited document is written into the package to check that it can be saved; the export that follows the
        // verification saves the same deck and takes the same bytes.
        clear();
        let ((), [_, reads, writes]) = counted(|| { crate::document::export_presentation(&changed).unwrap(); });
        assert_eq!([reads, writes], [2, 1], "export: the origin and the exported file are each read once, and the deck is written once");
        DISABLED.with(|disabled| disabled.set(true));
        let ((), [archives, reads, writes]) = counted(|| { crate::document::verify(&changed).unwrap(); });
        DISABLED.with(|disabled| disabled.set(false));
        assert_eq!([archives, reads, writes], [2, 2, 1], "with nothing remembered, the part check and the save check each open and read the origin");
    }

    #[test]
    fn one_origin_is_kept_and_a_forged_origin_does_not_meet_it() {
        let (first, second) = (opened("origin-first"), opened("origin-second"));
        assert_ne!(first["origin"]["sha256"], second["origin"]["sha256"]);
        let (first_document, second_document) = (parsed(&first), parsed(&second));
        let kept = || CACHE.with(|cache| cache.borrow().as_ref().map(|entry| entry.sha256.clone()));
        let _request = keeping();
        assert_eq!(counted(|| crate::document::verify(&first_document).unwrap().revision).1, [1, 1, 0]);
        assert_eq!(kept().as_deref(), first["origin"]["sha256"].as_str());
        assert_eq!(counted(|| crate::document::verify(&second_document).unwrap().revision).1, [1, 1, 0]);
        assert_eq!(kept().as_deref(), second["origin"]["sha256"].as_str());
        // The first origin was replaced, so it is opened again.
        assert_eq!(counted(|| crate::document::verify(&first_document).unwrap().revision).1, [1, 1, 0]);
        assert_eq!(kept().as_deref(), first["origin"]["sha256"].as_str());
        // A document that states the digest of the kept origin over other bytes is refused as it is with nothing remembered, and so is
        // one that carries the kept bytes under another digest.
        let mut other_bytes = first.clone();
        other_bytes["origin"]["base64"] = second["origin"]["base64"].clone();
        let mut other_digest = first.clone();
        other_digest["origin"]["sha256"] = second["origin"]["sha256"].clone();
        let mut not_a_package = first.clone();
        not_a_package["origin"]["base64"] = json!(STANDARD.encode(b"not the verified package"));
        for forged in [other_bytes, other_digest, not_a_package] {
            let request = json!({"op":"verify_recovery","document":forged});
            DISABLED.with(|disabled| disabled.set(true));
            let plain = execute_request(request.clone()).map_err(|error| error.to_string());
            DISABLED.with(|disabled| disabled.set(false));
            crate::document::verify(&first_document).unwrap();
            assert!(plain.is_err());
            assert_eq!(execute_request(request).map_err(|error| error.to_string()), plain);
        }
    }

    #[test]
    fn nothing_of_a_presentation_is_kept_after_a_request() {
        let kept = || CACHE.with(|cache| cache.borrow().is_some());
        let opened = opened("origin-ends");
        assert!(!kept(), "creating, exporting and opening");
        let edited = edited(&opened);
        let (document, changed) = (parsed(&opened), parsed(&edited));
        let verify = json!({"op":"verify_recovery","document":opened});
        assert_eq!(counted(|| execute_request(verify.clone()).unwrap()).1[0], 1);
        assert!(!kept(), "a request that succeeds");
        let mut forged = opened.clone();
        forged["hash"] = json!("0".repeat(64));
        let (refused, [archives, ..]) = counted(|| execute_request(json!({"op":"verify_recovery","document":forged})));
        assert!(refused.is_err() && archives == 1 && !kept(), "a request that fails after it has opened the presentation");
        assert!(std::panic::catch_unwind(|| { let _request = keeping(); crate::document::verify(&document).unwrap(); assert!(kept()); panic!("a request that panics"); }).is_err());
        assert!(!kept(), "a request that panics");
        // The desktop application verifies a document, lets the user choose a file and saves the document there. Each of these calls
        // opens the presentation once, and nothing of it waits for the user.
        assert_eq!(counted(|| crate::document::verify(&changed).unwrap().revision).1, [1, 1, 1], "verify");
        assert!(!kept(), "verifying a document");
        let directory = tempfile::tempdir().unwrap();
        let ((), saving) = counted(|| { crate::publication::publish_presentation(&changed, &directory.path().join("saved.pptx")).unwrap(); });
        assert_eq!(saving, counted(|| { let _request = keeping(); crate::document::export_presentation(&changed).unwrap(); }).1, "saving a presentation opens no more than a request does");
        assert!(!kept(), "saving a presentation");
        let ((), saving) = counted(|| { crate::publication::publish_project(&changed, &directory.path().join("pair.pptx")).unwrap(); });
        assert_eq!(saving, counted(|| { let _request = keeping(); crate::document::export(&changed).unwrap(); }).1, "saving a project opens no more than a request does");
        assert!(!kept(), "saving a project");
        // A call within a request leaves what the request keeps.
        let request = keeping();
        crate::document::verify(&document).unwrap();
        crate::document::export_presentation(&document).unwrap();
        assert!(kept(), "within a request");
        drop(request);
        assert!(!kept(), "after it");
        // Outside of a request, a file is read again each time.
        let origin = Origin::new(STANDARD.decode(opened["origin"]["base64"].as_str().unwrap()).unwrap());
        for _ in 0..2 { assert_eq!(counted(|| { origin.native().unwrap(); }).1, [1, 1, 0]); }
        assert!(!kept(), "outside of a request");
    }

    #[test]
    fn a_copy_of_the_kept_package_is_changed_without_changing_what_is_kept() {
        let opened = opened("origin-copy");
        let bytes = STANDARD.decode(opened["origin"]["base64"].as_str().unwrap()).unwrap();
        let _request = keeping();
        let origin = Origin::new(bytes.clone());
        let mut copy = origin.package().unwrap();
        let name = copy.parts().keys().find(|name| name.starts_with("ppt/slides/") && name.ends_with(".xml")).unwrap().clone();
        let removed = copy.parts().keys().find(|name| name.starts_with("ppt/slides/_rels/")).unwrap().clone();
        let mut fresh = Package::open(bytes.clone()).unwrap();
        for package in [&mut copy, &mut fresh] {
            package.replace_part(&name, b"<replaced/>".to_vec()).unwrap();
            package.remove_part(&removed).unwrap();
        }
        assert_eq!(copy.save().unwrap(), fresh.save().unwrap());
        let kept = origin.package().unwrap();
        assert!(kept.changed_parts().is_empty());
        assert_eq!(kept.part(&name).unwrap(), Package::open(bytes.clone()).unwrap().part(&name).unwrap());
        assert_eq!(kept.save().unwrap(), bytes);
    }

    #[test]
    fn the_older_import_remembers_the_deck_it_saved_last() {
        let opened = opened("origin-import");
        let imported = execute_request(json!({"op":"import_document","id":"imported","base64":opened["origin"]["base64"]})).unwrap()["document"].clone();
        assert!(imported["origin"]["base64"].is_string() && imported["origin"]["native"] != true);
        for request in [json!({"op":"verify_recovery","document":imported}), json!({"op":"export_presentation","document":imported}), notes(&imported, "A note"),
            json!({"op":"save_import","base64":imported["origin"]["base64"],"deck":imported["deck"]})] {
            assert_eq!(answer(&request, true), answer(&request, false), "{}", request["op"]);
        }
        let document = parsed(&imported);
        let origin = Origin::new(STANDARD.decode(&document.origin.as_ref().unwrap().base64).unwrap());
        let _request = keeping();
        let first = crate::import::save_import_origin(&origin, &document.deck).unwrap();
        let (second, [archives, _, _]) = counted(|| crate::import::save_import_origin(&origin, &document.deck).unwrap());
        assert!(Arc::ptr_eq(&first, &second) && archives == 0);
    }
}
