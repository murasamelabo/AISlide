use crate::{document::Document, Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}};
use sha2::{Digest, Sha256};

/// `warnings` has what the export says of the file, such as that it has the report of the presentation.
#[derive(Serialize)]
pub struct PublishedPresentation { pub path: PathBuf, pub bytes: usize, pub sha256: String, #[serde(skip_serializing_if = "Vec::is_empty")] pub warnings: Vec<String> }

fn warnings(exported: &serde_json::Value) -> Vec<String> {
    exported["warnings"].as_array().into_iter().flatten().filter_map(|warning| warning.as_str()).map(str::to_owned).collect()
}

pub fn publish_presentation(document: &Document, destination: &Path) -> Result<PublishedPresentation> {
    if !destination.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| extension.eq_ignore_ascii_case("pptx")) { return Err(Error::Invalid("presentation output must use a .pptx filename".into())); }
    match fs::symlink_metadata(destination) {
        Ok(_) => return Err(Error::Io(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "PPTX already exists; choose a new filename to preserve the original"))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Error::Io(error)),
    }
    let exported = crate::document::export_presentation(document)?;
    let bytes = STANDARD.decode(exported["base64"].as_str().ok_or_else(|| Error::Invalid("export archive missing".into()))?).map_err(|_| Error::Invalid("export archive encoding".into()))?;
    let parent = destination.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(&bytes)?;
    temporary.as_file().sync_all()?;
    fs::hard_link(temporary.path(), destination)?;
    let mut persisted = Vec::new();
    fs::File::open(destination)?.take(bytes.len() as u64 + 1).read_to_end(&mut persisted)?;
    if persisted != bytes { return Err(Error::Conflict("PPTX changed during publication, possibly by another application or protection policy. The published file was retained; its protection was not changed.".into())); }
    Ok(PublishedPresentation { path: destination.into(), bytes: bytes.len(), sha256: format!("{:x}", Sha256::digest(&bytes)), warnings: warnings(&exported) })
}
