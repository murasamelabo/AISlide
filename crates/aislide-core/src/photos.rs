//! The photos that come with AISlide, for slides that open, divide or close a deck. A caller writes `photo:meeting` where a picture has its base64, and gets
//! an ordinary JPEG: decks and files hold the picture, never the name. They are from Wikimedia Commons; `photos.json` names the author and the source of each.
use crate::{Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

/// What a name begins with. A colon is no character of base64, so nothing else is taken for a name.
pub const PREFIX: &str = "photo:";
/// Each file is a JPEG of this size, 3:2.
pub const SIZE: [u32; 2] = [1920, 1280];

/// What `photos.json` says about each file. A name never gets another picture, another `focus` or other words in `shows`, because a report that is sent again
/// would change its slide: a better one gets a name of its own, such as `meeting-2`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Photo {
    pub name: String,
    pub group: String,
    pub subject: Wording,
    /// What is to be seen.
    pub shows: Wording,
    /// `calm`, `warm`, `serious` or `lively`.
    pub mood: String,
    /// How light it is and how warm its colors are, such as `light neutral`.
    pub tone: String,
    /// The point that stays in view where the caller names none, in parts of width and height.
    pub focus: [f64; 2],
    /// The side with room for words: `left`, `right`, `top` or `none`.
    pub calm: String,
    /// Whether people are to be seen.
    pub people: bool,
    pub author: String,
    pub source: String,
    /// Where the license can be looked up: a snapshot of the page, a review of it, or that the author gave the file to this project.
    pub evidence: String,
    pub original_sha256: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Wording { pub en: String, pub ja: String }

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: u32,
    /// Where the photos are from.
    pub origin: String,
    pub license: String,
    pub license_url: String,
    pub photos: Vec<Photo>,
}

macro_rules! files { ($($name:literal),+ $(,)?) => { [$(($name, include_bytes!(concat!("photos/", $name, ".jpg")).as_slice())),+] }; }

/// The files under their names, in the order of the catalog.
const FILES: [(&str, &[u8]); 24] = files![
    "meeting", "team", "desk", "office", "city", "technology", "finance", "logistics", "factory", "construction", "shop", "cafe", "energy", "health",
    "sky", "stars", "sea", "mountain", "forest", "morning", "road", "books", "community", "food",
];

/// All photos, in the order in which they are shown to a caller.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(include_str!("photos/photos.json")).expect("photos.json is a catalog"))
}

/// The bytes of a photo.
pub fn file(name: &str) -> Option<&'static [u8]> { FILES.iter().find(|(known, _)| *known == name).map(|(_, bytes)| *bytes) }

/// The photo that a picture of a deck is.
pub(crate) fn by_hash(sha256: &str) -> Option<&'static Photo> { catalog().photos.iter().find(|photo| photo.sha256 == sha256) }

/// Puts the pictures in the places of their names, in every picture of a request: an object with `base64` and `mime_type`. Fonts, archives and evidence have
/// no `mime_type`, so a name there stays and is refused as any other text. A stored `document` is left alone: it holds pictures only, and its hash is about
/// what it says. `room` is how many bytes the request may still grow; a short name can stand in very many places.
pub fn resolve(request: &mut Value, mut room: usize) -> Result<()> {
    let Value::Object(fields) = &mut *request else { return Ok(()); };
    let document = fields.remove("document");
    let placed = place(request, &mut room).map_err(|refused| {
        let Refused { path, name, known } = refused;
        let path = if path.is_empty() { "picture" } else { &path };
        if known { return Error::Limit(format!("{path}: the request has no room for so many preset photos; use fewer of them")); }
        let names: Vec<&str> = catalog().photos.iter().map(|photo| photo.name.as_str()).collect();
        Error::Invalid(format!("{path}: there is no preset photo {name:?}; there are {}. preset_photos describes them", names.join(", ")))
    });
    if let (Some(document), Value::Object(fields)) = (document, request) { fields.insert("document".into(), document); }
    placed
}

/// A name that got no picture, and where it stands.
struct Refused { path: String, name: String, known: bool }

fn place(value: &mut Value, room: &mut usize) -> std::result::Result<(), Refused> {
    let below = |step: String, mut refused: Refused| {
        let joint = if refused.path.is_empty() || refused.path.starts_with('[') { "" } else { "." };
        refused.path = format!("{step}{joint}{}", refused.path);
        refused
    };
    match value {
        Value::Object(fields) => {
            let name = fields.get("base64").and_then(Value::as_str).and_then(|text| text.strip_prefix(PREFIX)).filter(|_| fields.get("mime_type").is_some_and(Value::is_string)).map(str::to_owned);
            if let Some(name) = name {
                let Some(bytes) = file(&name) else { return Err(Refused { path: String::new(), name, known: false }); };
                let Some(left) = room.checked_sub(bytes.len().div_ceil(3) * 4) else { return Err(Refused { path: String::new(), name, known: true }); };
                *room = left;
                fields.insert("base64".into(), STANDARD.encode(bytes).into());
                fields.insert("mime_type".into(), "image/jpeg".into());
                return Ok(());
            }
            for (key, child) in fields { place(child, room).map_err(|refused| below(key.clone(), refused))?; }
            Ok(())
        }
        Value::Array(items) => {
            for (index, child) in items.iter_mut().enumerate() { place(child, room).map_err(|refused| below(format!("[{index}]"), refused))?; }
            Ok(())
        }
        _ => Ok(()),
    }
}
