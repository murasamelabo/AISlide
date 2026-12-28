use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_PART_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_PARTS: usize = 4096;

#[derive(Clone, Debug)]
pub struct Package {
    // The archive as it was opened and its expanded parts never change (edits go to `changes` and `removals`), so that a copy of an
    // opened package shares them rather than copying every part.
    original: Arc<Vec<u8>>,
    parts: Arc<BTreeMap<String, Vec<u8>>>,
    changes: BTreeMap<String, Vec<u8>>,
    removals: BTreeSet<String>,
    pub(crate) parents: Answers<crate::native::Parent>,
    pub(crate) color_maps: Answers<crate::native::Mapped>,
}

/// Answers about parts that take a look into several others, such as the color map of a slide, which depends on its layout and its master. The
/// slides of a presentation share a few of these, and a reader or a writer asks for them again with every slide. An answer holds until one of
/// the parts changes that it was read from.
#[derive(Debug)]
pub(crate) struct Answers<T>(Mutex<BTreeMap<String, (T, Vec<String>)>>);

impl<T> Default for Answers<T> { fn default() -> Self { Self(Mutex::new(BTreeMap::new())) } }
impl<T: Clone> Clone for Answers<T> { fn clone(&self) -> Self { Self(Mutex::new(self.lock().clone())) } }

impl<T> Answers<T> {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, (T, Vec<String>)>> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }
    /// Remembers an answer and the parts that it was read from.
    pub(crate) fn put(&self, question: String, answer: T, read: Vec<String>) { self.lock().insert(question, (answer, read)); }
    fn forget(&self, changed: &str) { self.lock().retain(|_, (_, read)| read.iter().all(|part| part != changed)); }
    fn clear(&self) { self.lock().clear(); }
}
impl<T: Clone> Answers<T> {
    pub(crate) fn get(&self, question: &str) -> Option<(T, Vec<String>)> { self.lock().get(question).cloned() }
}

impl Package {
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        Self::open_shared(Arc::new(bytes))
    }

    /// `open` for archive bytes that the caller goes on using.
    pub(crate) fn open_shared(bytes: Arc<Vec<u8>>) -> Result<Self> {
        #[cfg(test)]
        OPENED.with(|count| count.set(count.get() + 1));
        if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]) {
            return Err(Error::Unsupported("OLE container: encrypted/protected Office files or legacy .ppt are not standard unencrypted Open XML PPTX. AISlide does not remove protection; use an authorized unencrypted PPTX.".into()));
        }
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(Error::Limit("compressed archive > 64 MiB".into()));
        }
        let entry_count = preflight_directory(&bytes)?;
        let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice()))?;
        if archive.len() != entry_count {
            return Err(Error::Invalid("duplicate or inconsistent ZIP directory entries".into()));
        }
        if archive.len() > MAX_PARTS {
            return Err(Error::Limit("archive entries > 4096".into()));
        }
        let mut parts = BTreeMap::new();
        let mut names = BTreeSet::new();
        let mut total = 0usize;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            let name = entry.name().to_string();
            validate_name(name.trim_end_matches('/'))?;
            if !names.insert(name.to_ascii_lowercase()) {
                return Err(Error::Invalid("duplicate archive part".into()));
            }
            if entry.encrypted() || entry.is_symlink() {
                return Err(Error::Unsupported("encrypted or symlink entry".into()));
            }
            if entry.is_dir() {
                continue;
            }
            if entry.size() > MAX_PART_BYTES as u64 {
                return Err(Error::Limit("archive part > 16 MiB".into()));
            }
            let remaining = MAX_TOTAL_BYTES - total;
            if entry.size() > remaining as u64 { return Err(Error::Limit("expanded archive budget".into())); }
            let mut data = Vec::new();
            Read::by_ref(&mut entry)
                .take(MAX_PART_BYTES.min(remaining) as u64 + 1)
                .read_to_end(&mut data)?;
            total += data.len();
            if data.len() > MAX_PART_BYTES || total > MAX_TOTAL_BYTES {
                return Err(Error::Limit("expanded archive budget".into()));
            }
            if data.len() as u64 != entry.size() {
                return Err(Error::Invalid("inconsistent archive size".into()));
            }
            parts.insert(name, data);
        }
        Ok(Self { original: bytes, parts: Arc::new(parts), changes: BTreeMap::new(), removals: BTreeSet::new(), parents: Answers::default(), color_maps: Answers::default() })
    }

    pub fn from_parts(parts: BTreeMap<String, Vec<u8>>) -> Result<Self> {
        if parts.len() > MAX_PARTS {
            return Err(Error::Limit("too many parts".into()));
        }
        let mut total = 0;
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in parts {
            validate_name(&name)?;
            total += data.len();
            if data.len() > MAX_PART_BYTES || total > MAX_TOTAL_BYTES {
                return Err(Error::Limit("package payload budget".into()));
            }
            writer.start_file(name, options())?;
            writer.write_all(&data)?;
        }
        Self::open(writer.finish()?.into_inner())
    }

    pub fn save(&self) -> Result<Vec<u8>> {
        if self.changes.is_empty() && self.removals.is_empty() {
            return Ok(self.original.to_vec());
        }
        let mut original = ZipArchive::new(Cursor::new(self.original.as_slice()))?;
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.set_raw_comment(original.comment().to_vec().into_boxed_slice());
        for index in 0..original.len() {
            let entry = original.by_index(index)?;
            if self.removals.contains(entry.name()) { continue; }
            if let Some(replacement) = self.changes.get(entry.name()) {
                writer.start_file(entry.name(), entry.options())?;
                writer.write_all(replacement)?;
            } else {
                writer.raw_copy_file(entry)?;
            }
        }
        for (name, bytes) in self.changes.iter().filter(|(name, _)| !self.parts.contains_key(*name)) {
            writer.start_file(name, options())?;
            writer.write_all(bytes)?;
        }
        let bytes = writer.finish()?.into_inner();
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(Error::Limit("saved archive > 64 MiB".into()));
        }
        Ok(bytes)
    }

    pub fn parts(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.parts
    }

    /// The package as it was opened, without the edits.
    pub(crate) fn opened(&self) -> Self {
        Self { original: Arc::clone(&self.original), parts: Arc::clone(&self.parts), changes: BTreeMap::new(), removals: BTreeSet::new(), parents: Answers::default(), color_maps: Answers::default() }
    }

    pub(crate) fn part_names(&self) -> BTreeSet<&str> { self.parts.keys().chain(self.changes.keys()).filter(|name| !self.removals.contains(*name)).map(String::as_str).collect() }

    pub(crate) fn remove_part(&mut self, name: &str) -> Result<()> {
        if !self.part_names().contains(name) { return Err(Error::Invalid(format!("missing part {name}"))); }
        self.changes.remove(name);
        if self.parts.contains_key(name) { self.removals.insert(name.to_owned()); }
        self.parents.clear(); self.color_maps.clear();
        Ok(())
    }

    pub(crate) fn add_part(&mut self, name: String, bytes: Vec<u8>) -> Result<()> {
        validate_name(&name)?;
        if self.part_names().iter().any(|existing| existing.eq_ignore_ascii_case(&name)) { return Err(Error::Conflict("new package part already exists".into())); }
        if self.part_names().len() >= MAX_PARTS { return Err(Error::Limit("archive entries > 4096".into())); }
        let total: usize = self.part_names().iter().map(|name| self.part(name).map_or(0, |bytes| bytes.len())).sum();
        if bytes.len() > MAX_PART_BYTES || total + bytes.len() > MAX_TOTAL_BYTES { return Err(Error::Limit("new package part exceeds payload budget".into())); }
        self.removals.remove(&name); self.changes.insert(name, bytes);
        self.parents.clear(); self.color_maps.clear();
        Ok(())
    }

    pub fn part(&self, name: &str) -> Result<&[u8]> {
        if self.removals.contains(name) { return Err(Error::Invalid(format!("missing part {name}"))); }
        self.changes.get(name).or_else(|| self.parts.get(name))
            .map(Vec::as_slice)
            .ok_or_else(|| Error::Invalid(format!("missing part {name}")))
    }

    pub fn text(&self, name: &str) -> Result<&str> {
        std::str::from_utf8(self.part(name)?)
            .map_err(|_| Error::Unsupported("non-UTF-8 XML part".into()))
    }

    pub fn changed_parts(&self) -> Vec<String> {
        self.changes.keys().chain(self.removals.iter()).cloned().collect()
    }

    pub fn replace_part(&mut self, name: &str, bytes: Vec<u8>) -> Result<()> {
        if self.removals.contains(name) { return Err(Error::Invalid(format!("missing part {name}"))); }
        let original = self.parts.get(name).or_else(|| self.changes.get(name))
            .ok_or_else(|| Error::Invalid(format!("missing part {name}")))?;
        let total: usize = self.part_names().iter().map(|part_name| {
            if *part_name == name { bytes.len() }
            else { self.part(part_name).map_or(0, |data| data.len()) }
        }).sum();
        if bytes.len() > MAX_PART_BYTES || total > MAX_TOTAL_BYTES {
            return Err(Error::Limit("replacement payload budget".into()));
        }
        if original == &bytes && self.parts.contains_key(name) {
            self.changes.remove(name);
        } else {
            self.changes.insert(name.to_string(), bytes);
        }
        self.parents.forget(name); self.color_maps.forget(name);
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    /// How many archives this thread has opened, so that a test can count them for one request.
    pub(crate) static OPENED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many bytes a part takes in a saved package.
pub(crate) fn packed(part: &[u8]) -> Result<usize> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("part", options())?;
    writer.write_all(part)?;
    Ok(writer.finish()?.into_inner().len())
}

fn options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 512 || name.starts_with('/')
        || name.contains(['\\', ':', '\0', '?', '#'])
        || name.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(Error::Invalid("unsafe archive part name".into()));
    }
    Ok(())
}

fn preflight_directory(bytes: &[u8]) -> Result<usize> {
    if bytes.len() < 22 { return Err(Error::Invalid("truncated ZIP".into())); }
    let word = |index: usize| u16::from_le_bytes([bytes[index], bytes[index + 1]]) as usize;
    let dword = |index: usize| u32::from_le_bytes([bytes[index], bytes[index + 1], bytes[index + 2], bytes[index + 3]]) as usize;
    let start = bytes.len().saturating_sub(65_557);
    let end = (start..=bytes.len() - 22).rev().find(|&index| {
        bytes[index..index + 4] == [0x50, 0x4b, 0x05, 0x06] && index + 22 + word(index + 20) == bytes.len()
    }).ok_or_else(|| Error::Invalid("ZIP end record not found".into()))?;
    let entries = word(end + 10);
    if word(end + 4) != 0 || word(end + 6) != 0 || word(end + 8) != entries || entries == 65_535 {
        return Err(Error::Unsupported("ZIP64 or multi-disk archives".into()));
    }
    if entries > MAX_PARTS { return Err(Error::Limit("archive entries > 4096".into())); }
    let mut cursor = dword(end + 16);
    let size = dword(end + 12);
    if cursor.checked_add(size) != Some(end) { return Err(Error::Invalid("ZIP directory bounds".into())); }
    for _entry in 0..entries {
        if cursor + 46 > end || bytes[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err(Error::Invalid("truncated ZIP directory entry".into()));
        }
        if dword(cursor + 20) == u32::MAX as usize || dword(cursor + 24) == u32::MAX as usize || dword(cursor + 42) == u32::MAX as usize {
            return Err(Error::Unsupported("ZIP64 entry".into()));
        }
        cursor += 46 + word(cursor + 28) + word(cursor + 30) + word(cursor + 32);
    }
    if cursor != end { return Err(Error::Invalid("ZIP directory size/count mismatch".into())); }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(kind: &str, target: &str) -> Vec<u8> {
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="../{target}"/></Relationships>"#).into_bytes()
    }

    /// A part that says nothing, or only which colors of the theme are its background and its text.
    fn part(root: &str, colors: Option<(&str, &str)>) -> Vec<u8> {
        let map = colors.map(|(background, text)| {
            let others: String = ["accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"].map(|slot| format!(r#" {slot}="{slot}""#)).concat();
            let map = format!(r#"bg1="{background}" tx1="{text}" bg2="lt2" tx2="dk2"{others}"#);
            if root == "sldMaster" { format!("<p:clrMap {map}/>") } else { format!("<p:clrMapOvr><a:overrideClrMapping {map}/></p:clrMapOvr>") }
        }).unwrap_or_default();
        format!(r#"<p:{root} xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{map}</p:{root}>"#).into_bytes()
    }

    /// The parents and the color map of a part are remembered, because a reader and a writer ask for them with every slide. What is remembered
    /// must end with a change of any part that it was read from.
    #[test]
    fn what_is_remembered_about_a_part_ends_with_the_parts_that_it_was_read_from() {
        const SLIDES: [&str; 2] = ["ppt/slides/slide1.xml", "ppt/slides/slide2.xml"];
        const LAYOUTS: [&str; 2] = ["ppt/slideLayouts/slideLayout1.xml", "ppt/slideLayouts/slideLayout2.xml"];
        let mut package = Package::from_parts([
            (SLIDES[0], part("sld", None)), ("ppt/slides/_rels/slide1.xml.rels", links("slideLayout", "slideLayouts/slideLayout1.xml")),
            (SLIDES[1], part("sld", None)), ("ppt/slides/_rels/slide2.xml.rels", links("slideLayout", "slideLayouts/slideLayout1.xml")),
            (LAYOUTS[0], part("sldLayout", None)), ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", links("slideMaster", "slideMasters/slideMaster1.xml")),
            (LAYOUTS[1], part("sldLayout", None)), ("ppt/slideLayouts/_rels/slideLayout2.xml.rels", links("slideMaster", "slideMasters/slideMaster2.xml")),
            ("ppt/slideMasters/slideMaster1.xml", part("sldMaster", Some(("lt1", "dk1")))), ("ppt/slideMasters/slideMaster2.xml", part("sldMaster", Some(("dk1", "lt1")))),
        ].map(|(name, bytes)| (name.to_owned(), bytes)).into()).unwrap();
        let backgrounds = |package: &Package| SLIDES.map(|slide| crate::native::part_color_map(package, slide).resolve("bg1").to_owned());
        let parent = |package: &Package| crate::native::parent_part(package, SLIDES[0], "sld").map(|(layout, _)| layout);
        assert_eq!((parent(&package).as_deref(), backgrounds(&package)), (Some(LAYOUTS[0]), ["lt1", "lt1"].map(str::to_owned)));

        package.replace_part("ppt/slides/_rels/slide1.xml.rels", links("slideLayout", "slideLayouts/slideLayout2.xml")).unwrap();
        assert_eq!((parent(&package).as_deref(), backgrounds(&package)), (Some(LAYOUTS[1]), ["dk1", "lt1"].map(str::to_owned)), "the slide has another layout");
        package.replace_part("ppt/slideMasters/slideMaster1.xml", part("sldMaster", Some(("accent1", "lt1")))).unwrap();
        assert_eq!(backgrounds(&package), ["dk1", "accent1"], "a master has other colors, and the slide has them from there through its layout");
        package.replace_part(LAYOUTS[0], part("sldLayout", Some(("accent2", "lt1")))).unwrap();
        assert_eq!(backgrounds(&package), ["dk1", "accent2"], "a layout has colors of its own");
        let mut copy = package.clone();
        copy.replace_part(SLIDES[1], part("sld", Some(("accent3", "lt1")))).unwrap();
        assert_eq!((backgrounds(&copy), backgrounds(&package)), (["dk1", "accent3"].map(str::to_owned), ["dk1", "accent2"].map(str::to_owned)), "a copy of the package goes its own way");

        package.remove_part(LAYOUTS[1]).unwrap();
        assert_eq!((parent(&package), backgrounds(&package)), (None, ["lt1", "accent2"].map(str::to_owned)), "the layout is gone, so the usual colors apply");
        package.add_part(LAYOUTS[1].into(), part("sldLayout", None)).unwrap();
        assert_eq!((parent(&package).as_deref(), backgrounds(&package)), (Some(LAYOUTS[1]), ["dk1", "accent2"].map(str::to_owned)), "the layout is back");
    }
}