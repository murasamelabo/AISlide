use crate::{design::{Design, Theme}, document::{self, Document}, native::{A, R, REL}, native_save::{apply, set_attribute}, package::Package, pptx::{parse, relationship_targets}, Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::{BTreeMap, BTreeSet};

#[path = "template_selection.rs"]
mod selection;

const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml";
const POTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml";
const THEME: &str = "application/vnd.openxmlformats-officedocument.theme+xml";
const MANAGER: &str = "application/vnd.openxmlformats-officedocument.themeManager+xml";

fn safe(package: &Package) -> Result<()> {
    if package.part_names().iter().any(|path| {
        let path = path.to_ascii_lowercase();
        path.ends_with("vbaproject.bin") || path.starts_with("_xmlsignatures/") || path.ends_with("/encryptedpackage") || path.ends_with("/encryptioninfo")
    }) { return Err(Error::Unsupported("macro, signed or protected template conversion is not supported".into())); }
    let parsed = parse(package.text("[Content_Types].xml")?)?;
    if !parsed.root_element().has_tag_name((CT, "Types")) { return Err(Error::Invalid("template content types root".into())); }
    let mut parts = BTreeSet::new();
    for node in parsed.root_element().children().filter(|node| node.is_element()) {
        if let Some(path) = node.attribute("PartName") { if !parts.insert(path.to_ascii_lowercase()) { return Err(Error::Invalid("duplicate template content type override".into())); } }
        let kind = node.attribute("ContentType").unwrap_or("").to_ascii_lowercase();
        if kind.contains("macroenabled") || kind.contains("vbaproject") || kind.contains("digital-signature") { return Err(Error::Unsupported("macro or signed template format".into())); }
    }
    Ok(())
}

fn content_type(package: &Package, part: &str) -> Result<String> {
    let parsed = parse(package.text("[Content_Types].xml")?)?;
    parsed.root_element().children().find(|node| node.has_tag_name((CT, "Override")) && node.attribute("PartName") == Some(format!("/{part}").as_str()))
        .and_then(|node| node.attribute("ContentType")).map(str::to_owned).ok_or_else(|| Error::Unsupported("declared template main/theme content type missing".into()))
}

fn main_part(package: &Package) -> Result<String> {
    let roots = relationship_targets(package, "", "officeDocument")?;
    if roots.len() != 1 { return Err(Error::Invalid("template requires exactly one declared officeDocument".into())); }
    roots.into_values().next().ok_or_else(|| Error::Invalid("template main part missing".into()))
}

fn convert(mut package: Package, expected: &str, target: &str) -> Result<Vec<u8>> {
    safe(&package)?;
    let main = main_part(&package)?;
    if content_type(&package, &main)? != expected { return Err(Error::Unsupported("template factory requires the explicitly selected non-macro format".into())); }
    let xml = package.text("[Content_Types].xml")?.to_owned(); let parsed = parse(&xml)?;
    let entry = parsed.root_element().children().find(|node| node.has_tag_name((CT, "Override")) && node.attribute("PartName") == Some(format!("/{main}").as_str())).ok_or_else(|| Error::Invalid("template main content type missing".into()))?;
    let mut edits = Vec::new(); set_attribute(&xml, entry, "ContentType", target, &mut edits)?;
    package.replace_part("[Content_Types].xml", apply(xml, edits)?)?;
    crate::provenance::remove_other_versions(&mut package)?;
    crate::provenance::forget_removed(&mut package)?;
    package.save()
}

pub fn load_potx(id: String, bytes: Vec<u8>) -> Result<Document> { Ok(open_potx(id, bytes, None)?.0) }

/// The document made from a template, and what opening the presentation in it says.
pub(crate) fn open_potx(id: String, bytes: Vec<u8>, options: Option<&TemplateImportOptions>) -> Result<(Document, Vec<String>)> {
    let pptx = match options {
        Some(options) => selection::select(bytes, options)?.save()?,
        None => convert(Package::open(bytes)?, POTX, PPTX)?,
    };
    let mut result = document::open_presentation(id, pptx)?;
    Ok((serde_json::from_value(result["document"].take())?, serde_json::from_value(result["warnings"].take())?))
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TemplateImportOptions {
    pub include_sample_slides: bool,
    #[schemars(length(max = 32))]
    pub layout_ids: Vec<String>,
    #[schemars(length(max = 32))]
    pub layout_names: Vec<String>,
    #[schemars(length(max = 8))]
    pub master_ids: Vec<String>,
    #[schemars(length(max = 8))]
    pub master_names: Vec<String>,
    pub strip_sections: bool,
    /// Removes the slide transitions (`p:transition`) of the retained masters, layouts and sample slides from the imported copy. PowerPoint
    /// applies the one on a master or layout to every slide that inherits it. Default false.
    pub strip_transitions: bool,
    /// Removes the animations (`p:timing`) of the retained masters, layouts and sample slides from the imported copy. Default false.
    pub strip_animations: bool,
    pub source_sha256: Option<String>,
}

impl Default for TemplateImportOptions {
    fn default() -> Self {
        Self { include_sample_slides: true, layout_ids: vec![], layout_names: vec![], master_ids: vec![], master_names: vec![], strip_sections: false, strip_transitions: false, strip_animations: false, source_sha256: None }
    }
}

pub fn inspect_potx(bytes: Vec<u8>) -> Result<serde_json::Value> {
    selection::inspect(bytes, None)
}

/// Inspects the template and, for the given import options, reports what the import would retain and remove without creating a document.
pub fn inspect_potx_with_options(bytes: Vec<u8>, options: Option<&TemplateImportOptions>) -> Result<serde_json::Value> {
    selection::inspect(bytes, options)
}

pub fn load_potx_with_options(id: String, bytes: Vec<u8>, options: &TemplateImportOptions) -> Result<Document> { Ok(open_potx(id, bytes, Some(options))?.0) }

fn strip_sections(package: &mut Package, main: &str) -> Result<()> {
    let xml = package.text(main)?.to_owned(); let parsed = parse(&xml)?;
    let edits = crate::native::child(parsed.root_element(), crate::native::P, "extLst").into_iter()
        .flat_map(|list| list.children()).filter(|node| node.has_tag_name((crate::native::P, "ext")))
        .flat_map(|entry| entry.children()).filter(|node| node.has_tag_name(("http://schemas.microsoft.com/office/powerpoint/2010/main", "sectionLst")))
        .map(|node| (node.range(), String::new())).collect::<Vec<_>>();
    if !edits.is_empty() { package.replace_part(main, apply(xml, edits)?)?; }
    Ok(())
}

pub(crate) fn master_source(bytes: Vec<u8>, potx: bool) -> Result<Package> {
    let package = Package::open(bytes)?;
    safe(&package)?;
    let main = main_part(&package)?;
    if content_type(&package, &main)? != if potx { POTX } else { PPTX } {
        return Err(Error::Unsupported("master source must match the selected non-macro PPTX or POTX format".into()));
    }
    if potx { Package::open(convert(package, POTX, PPTX)?) } else { Ok(package) }
}

pub fn export_potx(document: &Document) -> Result<Vec<u8>> {
    let result = document::export_presentation(document)?;
    let bytes = STANDARD.decode(result["base64"].as_str().ok_or_else(|| Error::Invalid("presentation export bytes missing".into()))?).map_err(|_| Error::Invalid("presentation export encoding".into()))?;
    convert(Package::open(bytes)?, PPTX, POTX)
}

pub fn load_thmx(bytes: Vec<u8>) -> Result<Theme> { open_thmx(bytes, &mut Vec::new()) }

/// `load_thmx`, which tells in `warnings` which colors the theme has only nearly.
pub(crate) fn open_thmx(bytes: Vec<u8>, warnings: &mut Vec<String>) -> Result<Theme> {
    let package = Package::open(bytes)?;
    safe(&package)?;
    let main = main_part(&package)?;
    let path = match content_type(&package, &main)?.as_str() {
        THEME => main,
        MANAGER => {
            let parsed = parse(package.text(&main)?)?;
            if !parsed.root_element().has_tag_name((A, "themeManager")) { return Err(Error::Unsupported("THMX theme manager root".into())); }
            let targets = relationship_targets(&package, &main, "theme")?;
            if targets.len() != 1 { return Err(Error::Unsupported("THMX requires exactly one declared theme".into())); }
            targets.into_values().next().ok_or_else(|| Error::Invalid("THMX theme missing".into()))?
        }
        _ => return Err(Error::Unsupported("not an explicitly declared non-macro THMX theme".into())),
    };
    if content_type(&package, &path)? != THEME || !parse(package.text(&path)?)?.root_element().has_tag_name((A, "theme")) { return Err(Error::Unsupported("THMX theme part type".into())); }
    crate::native::read_theme_telling(&package, &path, true, warnings)
}

pub fn export_thmx(theme: &Theme) -> Result<Vec<u8>> {
    crate::design::validate_theme(theme)?;
    let mut deck = crate::editing::create("theme-export".into(), theme.name.clone())?.deck;
    let mut design = Design::default(); design.layouts.truncate(1); design.theme = theme.clone(); deck.design = Some(design);
    let generated = Package::open(crate::pptx::export_pptx(&deck)?)?;
    let parts = BTreeMap::from([
        ("[Content_Types].xml".into(), format!("<Types xmlns=\"{CT}\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Override PartName=\"/theme/theme/themeManager.xml\" ContentType=\"{MANAGER}\"/><Override PartName=\"/theme/theme/theme1.xml\" ContentType=\"{THEME}\"/></Types>").into_bytes()),
        ("_rels/.rels".into(), format!("<Relationships xmlns=\"{REL}\"><Relationship Id=\"rId1\" Type=\"{R}/officeDocument\" Target=\"theme/theme/themeManager.xml\"/></Relationships>").into_bytes()),
        ("theme/theme/themeManager.xml".into(), format!("<a:themeManager xmlns:a=\"{A}\"/>").into_bytes()),
        ("theme/theme/_rels/themeManager.xml.rels".into(), format!("<Relationships xmlns=\"{REL}\"><Relationship Id=\"rId1\" Type=\"{R}/theme\" Target=\"theme1.xml\"/></Relationships>").into_bytes()),
        ("theme/theme/theme1.xml".into(), generated.part("ppt/theme/theme1.xml")?.to_vec()),
    ]);
    Package::from_parts(parts)?.save()
}