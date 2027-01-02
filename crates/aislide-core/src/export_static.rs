//! In-memory static export of the validated native scene. No files, Office,
//! browser, network, or source mutations. Scene pixels are 1/96 inch; scale
//! changes raster resolution, not PDF paper size. PDF uses vector paths,
//! including outlined text, and embedded raster pictures, each once for all
//! pages that show it. Top-level objects
//! containing generated effects are rasterized at 2x with an explicit warning;
//! other objects remain vector. SVG pictures use the warned PNG fallback.
//! A positioned invisible Unicode layer provides search/selection and basic
//! structure tags; visible text remains outlined, not editable. Figures use
//! tagged nonpainting proxies; visual artwork is an Artifact. No font programs
//! are embedded. This is not PDF/A, PDF/UA or WCAG certification.
//!
//! Limits: 1-32 unique selected pages from a validated deck (up to 128 slides),
//! scale 0.01-16, output edges <=8192, combined
//! encoded artifacts <=32 MiB (caller may lower), cumulative RGBA <=128 MiB.
//! Working raster accounting reserves 64 MiB for scene/media/output and allows
//! three raster buffers in the remaining 64 MiB. These are allocation budgets,
//! not an OS RSS/deadline guarantee: installed-font caches and library overhead
//! are outside that accounting. Hosts needing hard isolation must supply it.
//! Preview shrink retries may retain up to 16 MiB of SVG/warning allocations
//! within that same working budget. Trees and rasters are rebuilt at each scale.
//! PNG and JPEG pages are drawn up to four at the same time, on as many
//! threads, while three raster buffers for each of them fit in that remaining
//! 64 MiB; their drawings are built one after another first. The pages of a
//! PDF are converted up to four at the same time, at most two of them with
//! effects to rasterise, and joined in page order. Pages that are drawn at the
//! same time share the 32 MiB of decoded pictures that one page may have; the
//! layers of effects on PNG and JPEG pages count towards it, and a page that
//! takes more than that by itself is drawn alone. The output is the same bytes
//! as when pages are drawn one after another.
//! Transparent PNG includes RGBA; JPEG composites onto the explicit RGB matte.
//! Warnings may be escalated with deny_warnings; unsupported content always
//! rejects. Source validation, image validation and scene limits are not waived.
use crate::{
    model::{validate_deck, Deck, Element, Slide},
    render, Error, Result,
};
use image::{ExtendedColorType, ImageEncoder};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet, HashMap}, io::Write, time::{Duration, Instant}};

pub const MAX_DIMENSION: u32 = 8192;
pub const MAX_RENDER_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_SVG_BYTES: usize = 8 * 1024 * 1024;
const MAX_PREVIEW_CACHE_BYTES: usize = 16 * 1024 * 1024;
/// Pages drawn at the same time, at most.
const MAX_DRAW_THREADS: usize = 4;
/// What pages that are drawn at the same time may hold together in decoded pictures and layers of effects. The 64 MiB that `preflight`
/// sets aside has room for the pictures of one page, so several pages share what one may have. A page that takes more by itself, with
/// pictures and effects together, is drawn alone.
const MAX_SHARED_MEDIA_BYTES: usize = render::MAX_PICTURE_BYTES;
/// The stack of a thread that draws a page: what the command line gives the thread on which it runs a request, so that a page which
/// could be drawn there can be drawn here.
const DRAW_STACK_BYTES: usize = 16 * 1024 * 1024;

#[cfg(test)]
thread_local! {
    /// Set by a test to the number of processors that drawing is to see. With one, pages are drawn one after another on the calling
    /// thread, as they were before pages were drawn at the same time.
    static DRAW_PROCESSORS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// How many pages were drawn at the same time, each time that this thread had pages drawn.
    static DRAWN_TOGETHER: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// How many pages were drawn on a thread of their own, in all tests of this process.
#[cfg(test)]
static DRAWN_ON_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct PreviewScene {
    svg: String,
    warnings: Vec<RenderWarning>,
    effects_omitted: bool,
    /// What drawing the page takes beside its raster buffers: its decoded pictures and the layers of its effects.
    media_bytes: usize,
}

impl From<render::RenderedSlide> for PreviewScene {
    fn from(scene: render::RenderedSlide) -> Self {
        Self { svg: scene.svg, warnings: scene.warnings, effects_omitted: scene.effects_omitted, media_bytes: scene.picture_bytes + scene.effect_bytes }
    }
}

impl PreviewScene {
    fn allocated_bytes(&self) -> usize {
        self.svg.capacity()
            + self.warnings.capacity() * std::mem::size_of::<RenderWarning>()
            + self.warnings.iter().map(|warning| {
                warning.code.capacity() + warning.element_id.capacity() + warning.message.capacity()
            }).sum::<usize>()
    }
}

struct CachedPreviewScene {
    page_index: usize,
    validated_scale: f64,
    transparent: bool,
    scene: PreviewScene,
}

/// The drawing of a page that is about to be drawn: one that the preview cache keeps, or the page's own.
enum PreparedScene {
    /// The slot of the cache, and whether asking for this page filled it.
    Kept { slot: usize, fresh: bool },
    Own(PreviewScene),
}

#[cfg(test)]
enum PreviewSceneRef<'a> {
    Cached(&'a PreviewScene),
    Uncached(PreviewScene),
}

#[cfg(test)]
impl AsRef<PreviewScene> for PreviewSceneRef<'_> {
    fn as_ref(&self) -> &PreviewScene {
        match self { Self::Cached(scene) => scene, Self::Uncached(scene) => scene }
    }
}

struct PreviewSceneCache {
    entries: [Option<CachedPreviewScene>; 8],
    allocated_bytes: usize,
    limit: usize,
}

impl PreviewSceneCache {
    /// Reserve the largest possible page or montage (plus rounding) and three
    /// raster buffers before retaining anything, including on failed encodes.
    fn new(options: &PreviewOptions) -> Self {
        let edge = options.max_dimension as usize + 1;
        let working_bytes = 64 * 1024 * 1024 + edge * edge * 4 * 3 + std::mem::size_of::<Self>();
        let limit = if matches!(options.overflow, PreviewOverflow::Shrink) {
            MAX_PREVIEW_CACHE_BYTES.min(MAX_RENDER_BYTES.saturating_sub(working_bytes))
        } else { 0 };
        Self { entries: std::array::from_fn(|_| None), allocated_bytes: 0, limit }
    }

    /// Only scenes without omitted effects are retained. Their filter-budget
    /// check covers smaller scales for this immutable request, never larger
    /// ones. Omitted effects must be reconsidered at every attempted scale.
    /// Do not retain RenderedSlide text/glyph metadata, trees or decoded images.
    fn prepare(&mut self, deck: &Deck, page_index: usize, options: &ExportOptions) -> Result<PreparedScene> {
        if let Some(slot) = self.entries.iter().position(|entry| {
            entry.as_ref().is_some_and(|entry| entry.page_index == page_index
                && entry.transparent == options.transparent && options.scale <= entry.validated_scale)
        }) {
            return Ok(PreparedScene::Kept { slot, fresh: false });
        }
        let scene = render_preview_scene(deck, page_index, options)?;
        let bytes = scene.allocated_bytes();
        if scene.effects_omitted || bytes > self.limit.saturating_sub(self.allocated_bytes) {
            return Ok(PreparedScene::Own(scene));
        }
        let Some(slot) = self.entries.iter().position(Option::is_none) else {
            return Ok(PreparedScene::Own(scene));
        };
        self.allocated_bytes += bytes;
        self.entries[slot] = Some(CachedPreviewScene {
            page_index, validated_scale: options.scale, transparent: options.transparent, scene,
        });
        Ok(PreparedScene::Kept { slot, fresh: true })
    }

    fn kept(&self, slot: usize) -> Result<&PreviewScene> {
        self.entries.get(slot).and_then(Option::as_ref).map(|entry| &entry.scene)
            .ok_or_else(|| Error::Invalid("preview cache entry missing".into()))
    }

    /// Takes back a drawing that `prepare` has just kept, for a page that drawing one page after another would not have reached.
    fn forget(&mut self, slot: usize) {
        if let Some(entry) = self.entries.get_mut(slot).and_then(Option::take) {
            self.allocated_bytes -= entry.scene.allocated_bytes();
        }
    }

    #[cfg(test)]
    fn scene(&mut self, deck: &Deck, page_index: usize, options: &ExportOptions) -> Result<PreviewSceneRef<'_>> {
        Ok(match self.prepare(deck, page_index, options)? {
            PreparedScene::Kept { slot, .. } => PreviewSceneRef::Cached(self.kept(slot)?),
            PreparedScene::Own(scene) => PreviewSceneRef::Uncached(scene),
        })
    }
}

fn render_preview_scene(deck: &Deck, page_index: usize, options: &ExportOptions) -> Result<PreviewScene> {
    #[cfg(test)]
    preview_cache_tests::SCENE_RENDERS.with(|count| count.set(count.get() + 1));
    render::render_preview_at_scale(deck, page_index, options.transparent, options.scale).map(PreviewScene::from)
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PreviewLayout {
    #[default]
    Pages,
    ContactSheet,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PreviewFormat {
    #[default]
    Png,
    Jpeg,
}

impl PreviewFormat {
    fn image_format(self) -> image::ImageFormat {
        match self {
            Self::Png => image::ImageFormat::Png,
            Self::Jpeg => image::ImageFormat::Jpeg,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PreviewOverflow {
    #[default]
    Shrink,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PreviewOptions {
    pub page_indices: Option<Vec<usize>>,
    pub max_dimension: u32,
    pub layout: PreviewLayout,
    pub max_output_bytes: usize,
    pub format: PreviewFormat,
    pub overflow: PreviewOverflow,
    /// true adds the preflight of the drawn pages, so that one request answers with the pictures and with what there is to correct in them.
    pub preflight: bool,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self { page_indices: None, max_dimension: 1280, layout: PreviewLayout::Pages, max_output_bytes: 2 * 1024 * 1024,
            format: PreviewFormat::Png, overflow: PreviewOverflow::Shrink, preflight: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreviewImage {
    pub base64: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub byte_length: usize,
    pub sha256: String,
    #[serde(default = "default_preview_scale")]
    pub canvas_scale: f64,
    #[serde(default)]
    pub downscaled_from_canvas: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_scale: Option<f64>,
}

fn default_preview_scale() -> f64 { 1.0 }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreviewPage {
    pub page_index: usize,
    pub slide_id: String,
    pub image_index: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PresentationPreview {
    pub revision: u64,
    pub hash: String,
    #[serde(default)]
    pub canvas_width: u32,
    #[serde(default)]
    pub canvas_height: u32,
    #[serde(default = "default_preview_scale")]
    pub canvas_scale: f64,
    #[serde(default)]
    pub downscaled_from_canvas: bool,
    pub requested_max_dimension: u32,
    pub actual_max_dimension: u32,
    pub quality_reduced: bool,
    pub pages: Vec<PreviewPage>,
    pub images: Vec<PreviewImage>,
    pub warnings: Vec<RenderWarning>,
    pub office_visual_parity: bool,
    /// The preflight of the drawn pages, where the options ask for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preflight: Option<PreviewPreflight>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PreviewPreflight {
    Report(Box<crate::authoring_preflight::PreflightReport>),
    /// The pages are drawn, but the preflight refuses them, for example for the number of their objects.
    Unavailable { unavailable: String },
}

pub fn preview_presentation(document: &crate::document::Document, options: &PreviewOptions) -> Result<PresentationPreview> {
    preview_presentation_verified(crate::document::verify(document)?, options)
}

/// `preview_presentation` for a caller that has verified the document itself.
pub(crate) fn preview_presentation_verified(verified: crate::document::Verified<'_>, options: &PreviewOptions) -> Result<PresentationPreview> {
    let mut preview = drawn_pages(verified.document(), options)?;
    if options.preflight {
        let pages = preview.pages.iter().map(|page| page.page_index).collect();
        let report = crate::authoring_preflight::preflight_presentation_verified(verified, &crate::authoring_preflight::PreflightOptions { page_indices: Some(pages), ..Default::default() });
        preview.preflight = Some(match report {
            Ok(report) => PreviewPreflight::Report(Box::new(report)),
            Err(error) => PreviewPreflight::Unavailable { unavailable: error.to_string() },
        });
    }
    Ok(preview)
}

fn drawn_pages(document: &crate::document::Document, options: &PreviewOptions) -> Result<PresentationPreview> {
    let deck = &document.deck;
    let selected = options.page_indices.clone().unwrap_or_else(|| (0..deck.slides.len()).collect());
    if selected.is_empty() || selected.len() > 8 || selected.iter().any(|index| *index >= deck.slides.len())
        || selected.iter().collect::<BTreeSet<_>>().len() != selected.len()
    {
        return Err(Error::Invalid("preview requires 1-8 unique existing page indices; select a smaller batch with options.page_indices".into()));
    }
    if !(160..=1600).contains(&options.max_dimension) || options.max_output_bytes == 0 || options.max_output_bytes > 2 * 1024 * 1024 {
        return Err(Error::Limit("preview requires 160-1600 pixels and at most 2 MiB encoded images".into()));
    }
    let mut cache = PreviewSceneCache::new(options);
    let mut attempted = Vec::new();
    for dimension in [options.max_dimension, (options.max_dimension * 3 / 4).max(160), (options.max_dimension * 9 / 16).max(160)] {
        if attempted.contains(&dimension) { continue; }
        attempted.push(dimension);
        match preview_attempt(document, options, &selected, dimension, &mut cache) {
            Ok(preview) => return Ok(preview),
            Err(StaticExportError::OutputBudget) => {
                if matches!(options.overflow, PreviewOverflow::Error) { break; }
            }
            Err(StaticExportError::Other(error)) => return Err(error),
        }
    }
    Err(Error::Limit(format!(
        "preview encoded output byte limit exceeded after {} attempt(s) at max_dimension {attempted:?}; select fewer pages, reduce max_dimension, or try format:'jpeg' (JPEG). These may reduce output size but do not guarantee it fits; no partial pages returned",
        attempted.len()
    )))
}

fn preview_attempt(
    document: &crate::document::Document, options: &PreviewOptions, selected: &[usize], max_dimension: u32,
    cache: &mut PreviewSceneCache,
) -> std::result::Result<PresentationPreview, StaticExportError> {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let deck = &document.deck;
    let montage = matches!(options.layout, PreviewLayout::ContactSheet);
    let columns = if montage { (selected.len() as f64).sqrt().ceil() as u32 } else { 1 };
    let rows = if montage { (selected.len() as u32).div_ceil(columns) } else { 1 };
    let gap = if montage { 12 } else { 0 };
    let cell_width = (max_dimension - gap * (columns + 1)) / columns;
    let cell_height = (max_dimension - gap * (rows + 1)) / rows;
    let scale = (f64::from(cell_width) / f64::from(deck.width)).min(f64::from(cell_height) / f64::from(deck.height));
    let output = export_static_inner(deck, &ExportOptions {
        format: match options.format { PreviewFormat::Png => ExportFormat::Png, PreviewFormat::Jpeg => ExportFormat::Jpeg },
        page_indices: Some(selected.to_vec()), scale: scale.max(0.01), max_output_bytes: options.max_output_bytes, ..Default::default()
    }, Some(cache), render::EffectPolicy::Preview)?;
    // Fitting, joining and wrapping the encoded pages.
    let _phase = crate::timing::span(crate::timing::Phase::Encode);
    let mut pages = Vec::new();
    let mut artifacts = output.artifacts;
    let mut remaining = options.max_output_bytes;
    for artifact in &mut artifacts {
        if artifact.width > cell_width || artifact.height > cell_height {
            let pixels = image::load_from_memory_with_format(&artifact.bytes, options.format.image_format())
                .map_err(|error| Error::Invalid(format!("preview image: {error}")))?.into_rgba8();
            artifact.width = (f64::from(deck.width) * scale).floor().max(1.0) as u32;
            artifact.height = (f64::from(deck.height) * scale).floor().max(1.0) as u32;
            let resized = image::imageops::resize(&pixels, artifact.width, artifact.height, image::imageops::FilterType::Lanczos3);
            artifact.bytes = encode_preview_image(&resized, options.format, remaining)?;
        }
        remaining = remaining.checked_sub(artifact.bytes.len()).ok_or(StaticExportError::OutputBudget)?;
    }
    for (index, artifact) in artifacts.iter().enumerate() {
        let page_index = artifact.page_indices[0];
        pages.push(PreviewPage {
            page_index, slide_id: deck.slides[page_index].id.clone(), image_index: if montage { 0 } else { index },
            x: if montage { gap + index as u32 % columns * (artifact.width + gap) } else { 0 },
            y: if montage { gap + index as u32 / columns * (artifact.height + gap) } else { 0 },
            width: artifact.width, height: artifact.height,
        });
    }
    let (tile_width, tile_height) = pages.first().map_or((deck.width, deck.height), |page| (page.width, page.height));
    let raw_scale = (f64::from(tile_width) / f64::from(deck.width)).min(f64::from(tile_height) / f64::from(deck.height));
    let canvas_scale = (raw_scale * 10000.0).round() / 10000.0;
    let downscaled_from_canvas = canvas_scale < 1.0 - 1e-6;
    if montage {
        let width = artifacts[0].width * columns + gap * (columns + 1);
        let height = artifacts[0].height * rows + gap * (rows + 1);
        let mut sheet = image::RgbaImage::from_pixel(width, height, image::Rgba([238, 238, 238, 255]));
        for (artifact, page) in artifacts.iter().zip(&pages) {
            let pixels = image::load_from_memory_with_format(&artifact.bytes, options.format.image_format())
                .map_err(|error| Error::Invalid(format!("preview image: {error}")))?.into_rgba8();
            image::imageops::replace(&mut sheet, &pixels, i64::from(page.x), i64::from(page.y));
        }
        let bytes = encode_preview_image(&sheet, options.format, options.max_output_bytes)?;
        artifacts = vec![ExportArtifact { bytes, mime_type: artifacts[0].mime_type.clone(), page_indices: pages.iter().map(|page| page.page_index).collect(), width, height }];
    }
    let images = artifacts.into_iter().map(|artifact| PreviewImage {
        sha256: format!("{:x}", Sha256::digest(&artifact.bytes)), byte_length: artifact.bytes.len(),
        base64: base64::engine::general_purpose::STANDARD.encode(artifact.bytes),
        mime_type: artifact.mime_type, width: artifact.width, height: artifact.height,
        canvas_scale,
        downscaled_from_canvas,
        tile_width: montage.then_some(tile_width),
        tile_height: montage.then_some(tile_height),
        tile_scale: montage.then_some(canvas_scale),
    }).collect();
    let mut warnings = crate::render::summarize_theme_font_notices(output.warnings);
    warnings.extend(crate::native_projection::warnings(document, selected)?);
    if document.bindings.iter().any(|binding| binding.stale) {
        warnings.push(RenderWarning { code: "SOURCE_BINDINGS_STALE".into(), page_index: pages[0].page_index, element_id: String::new(), element_ids: Vec::new(), scope: None, message: "Preview includes stale source bindings; undo or rebind before export".into() });
    }
    let downscaled = max_dimension < options.max_dimension;
    let quality_reduced = downscaled || output.effects_omitted;
    if downscaled {
        warnings.push(RenderWarning { code: "PREVIEW_DOWNSCALED".into(), page_index: pages[0].page_index, element_id: String::new(), element_ids: Vec::new(), scope: None,
            message: format!("Preview max_dimension reduced from requested {} to actual {max_dimension} pixels to fit the encoded image budget; all {} selected pages are preserved in their requested order", options.max_dimension, pages.len()) });
    }
    let result = PresentationPreview { revision: document.revision, hash: document.hash.clone(),
        canvas_width: deck.width, canvas_height: deck.height, canvas_scale, downscaled_from_canvas,
        requested_max_dimension: options.max_dimension, actual_max_dimension: max_dimension, quality_reduced,
        pages, images, warnings, office_visual_parity: false, preflight: None };
    if serde_json::to_vec(&result).map_err(Error::from)?.len() > 4 * 1024 * 1024 - 65536 {
        return Err(Error::Limit("preview response exceeds 4 MiB; select fewer pages, reduce max_dimension, or try format:'jpeg' without a guarantee of fitting".into()).into());
    }
    Ok(result)
}

fn encode_preview_image(
    pixels: &image::RgbaImage, format: PreviewFormat, limit: usize,
) -> std::result::Result<Vec<u8>, StaticExportError> {
    let mut output = BoundedBytes::new(limit);
    let encoded = match format {
        PreviewFormat::Png => image::codecs::png::PngEncoder::new(&mut output)
            .write_image(pixels.as_raw(), pixels.width(), pixels.height(), ExtendedColorType::Rgba8),
        PreviewFormat::Jpeg => {
            let rgb: Vec<u8> = pixels.pixels().flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, ExportOptions::default().jpeg_quality)
                .write_image(&rgb, pixels.width(), pixels.height(), ExtendedColorType::Rgb8)
        }
    };
    output.check_encoding(encoded, "preview image encoding")?;
    Ok(output.bytes)
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Png,
    Jpeg,
    Pdf,
}

/// Zero-based page selection in output order; None selects all slides. Empty
/// selections and duplicates reject. Transparency omits only page background;
/// JPEG always composites against jpeg_matte. Limits may only be lowered.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub page_indices: Option<Vec<usize>>,
    pub scale: f64,
    pub transparent: bool,
    pub jpeg_quality: u8,
    pub jpeg_matte: [u8; 3],
    pub max_output_bytes: usize,
    pub deny_warnings: bool,
}
impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Png,
            page_indices: None,
            scale: 1.0,
            transparent: false,
            jpeg_quality: 90,
            jpeg_matte: [255; 3],
            max_output_bytes: MAX_OUTPUT_BYTES,
            deny_warnings: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RenderWarning {
    pub code: String,
    pub page_index: usize,
    pub element_id: String,
    /// Every element that a page-level notice covers, such as THEME_FONT_UNSET in a preview; empty for a warning about one element.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub element_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub message: String,
}

impl RenderWarning {
    /// A warning about one element of a slide.
    pub(crate) fn on_slide(code: &str, page_index: usize, element_id: impl Into<String>, message: String) -> Self {
        Self { code: code.into(), page_index, element_id: element_id.into(), element_ids: Vec::new(), scope: Some("slide".into()), message }
    }
}

/// Where the elements stand that a warning is about: its `scope`, and the words for its message. A layout or a master is on several pages, and the
/// `page_index` of its warning is only one of them.
pub(crate) struct Owner { pub scope: String, pub words: String }

impl Owner {
    pub(crate) fn slide(page_index: usize) -> Self { Self { scope: "slide".into(), words: format!("on slide {}", page_index + 1) } }
    /// `kind` is "layout" or "master".
    pub(crate) fn shared(kind: &str, id: &str, name: &str) -> Self { Self { scope: format!("{kind}:{id}"), words: format!("on {kind} '{name}' ({id})") } }
}

#[derive(Debug)]
/// One image per selected page, or one multipage PDF. width/height are the
/// requested preview pixel dimensions, also for PDF. PDF MediaBox dimensions
/// are always deck.width * 0.75 and deck.height * 0.75 points, independent of scale.
pub struct ExportArtifact {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub page_indices: Vec<usize>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug)]
pub struct StaticExport {
    pub artifacts: Vec<ExportArtifact>,
    pub warnings: Vec<RenderWarning>,
    pub(crate) effects_omitted: bool,
    pub office_parity_verified: bool,
    /// False means pages were not flattened. Individual pictures (including
    /// sanitized SVG assets rasterized by core) and warned effect-bearing
    /// top-level objects can still be embedded rasters.
    pub pdf_rasterized: bool,
}

pub(crate) struct BoundedBytes {
    pub bytes: Vec<u8>,
    pub limit: usize,
    exceeded: bool,
}

enum StaticExportError {
    OutputBudget,
    Other(Error),
}

impl From<Error> for StaticExportError {
    fn from(error: Error) -> Self { Self::Other(error) }
}

impl StaticExportError {
    fn into_error(self) -> Error {
        match self {
            Self::OutputBudget => Error::Limit("static image encoding: static export output byte limit".into()),
            Self::Other(error) => error,
        }
    }
}

impl BoundedBytes {
    fn new(limit: usize) -> Self { Self { bytes: Vec::new(), limit, exceeded: false } }

    fn check_encoding(&self, encoded: image::ImageResult<()>, context: &str) -> std::result::Result<(), StaticExportError> {
        // Asked before the answer of the encoder: the PNG encoder writes its last chunk when it is dropped and swallows an error there,
        // so an image that lacks only its end would pass for a whole one.
        if self.exceeded { return Err(StaticExportError::OutputBudget); }
        encoded.map_err(|error| Error::Limit(format!("{context}: {error}")).into())
    }
}
impl Write for BoundedBytes {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(std::io::Error::other("static export output byte limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn preflight(deck: &Deck, options: &ExportOptions) -> Result<(Vec<usize>, u32, u32)> {
    if !options.scale.is_finite() || !(0.01..=16.0).contains(&options.scale) {
        return Err(Error::Limit(
            "static export scale must be finite in 0.01..=16".into(),
        ));
    }
    if options.max_output_bytes == 0
        || options.max_output_bytes > MAX_OUTPUT_BYTES
        || !(1..=100).contains(&options.jpeg_quality)
    {
        return Err(Error::Limit(
            "static export output cap or JPEG quality out of range".into(),
        ));
    }
    let width = (f64::from(deck.width) * options.scale).ceil();
    let height = (f64::from(deck.height) * options.scale).ceil();
    if width < 1.0
        || height < 1.0
        || width > f64::from(MAX_DIMENSION)
        || height > f64::from(MAX_DIMENSION)
    {
        return Err(Error::Limit(
            "static export dimensions must be 1..=8192".into(),
        ));
    }
    let selected_count = options.page_indices.as_ref().map_or(deck.slides.len(), Vec::len);
    if selected_count == 0 || selected_count > 32 {
        return Err(Error::Limit("static export requires 1-32 pages".into()));
    }
    let pages = options
        .page_indices
        .clone()
        .unwrap_or_else(|| (0..deck.slides.len()).collect());
    if pages.is_empty()
        || pages.len() > 32
        || pages.iter().any(|index| *index >= deck.slides.len())
        || pages.iter().collect::<BTreeSet<_>>().len() != pages.len()
    {
        return Err(Error::Invalid(
            "static export requires 1-32 unique existing page indices".into(),
        ));
    }
    let raw = width as u64 * height as u64 * 4;
    if raw * 3 + 64 * 1024 * 1024 > MAX_RENDER_BYTES as u64
        || raw * pages.len() as u64 > MAX_RENDER_BYTES as u64
    {
        return Err(Error::Limit(
            "static export working/cumulative raster budget exceeds 128 MiB".into(),
        ));
    }
    validate_deck(deck)?;
    Ok((pages, width as u32, height as u32))
}

/// All-or-error: no partial artifact list escapes on unsupported content,
/// validation failure, or budget exhaustion. Caller owns publication/printing.
pub fn export_static(deck: &Deck, options: &ExportOptions) -> Result<StaticExport> {
    export_static_inner(deck, options, None, render::EffectPolicy::Strict).map_err(StaticExportError::into_error)
}

/// The pages of a document. In a deck of AISlide somebody chose each effect, so a page whose effects take too much memory is refused. The
/// theme of a presentation from PowerPoint may give every large shape a shadow: such a page goes out without them, and a warning says so.
pub(crate) fn export_document_static(document: &crate::document::Document, options: &ExportOptions) -> Result<StaticExport> {
    let first = document.origin.as_ref().is_none_or(|origin| crate::reading::is_first(&origin.reading));
    export_static_inner(&document.deck, options, None, if first { render::EffectPolicy::Strict } else { render::EffectPolicy::Opened }).map_err(StaticExportError::into_error)
}

pub(crate) fn export_delivery_static(deck: &Deck, options: &ExportOptions) -> Result<StaticExport> {
    export_static_inner(deck, options, None, render::EffectPolicy::DeliveryPdf).map_err(StaticExportError::into_error)
}

fn export_static_inner(
    deck: &Deck, options: &ExportOptions, mut cache: Option<&mut PreviewSceneCache>,
    effects: render::EffectPolicy,
) -> std::result::Result<StaticExport, StaticExportError> {
    let (pages, width, height) = preflight(deck, options)?;
    if options.format == ExportFormat::Pdf {
        return export_pdf(deck, options, pages, width, height, effects).map_err(StaticExportError::from);
    }
    let mut result = StaticExport {
        artifacts: Vec::new(),
        warnings: Vec::new(),
        effects_omitted: false,
        office_parity_verified: false,
        pdf_rasterized: false,
    };
    let mut remaining = options.max_output_bytes;
    let threads = draw_threads(width, height, cache.as_deref().map_or(0, |cache| cache.limit));
    let mut next = 0;
    let mut carried: Option<PreparedScene> = None;
    while next < pages.len() {
        // The drawings of the next pages are built on this thread and in page order, as they were when pages were drawn one after
        // another: building reads the fonts and the caches of this thread. A page that cannot be built ends the window, and its error
        // waits until the pages before it are drawn, because an error of theirs came first then. A page whose pictures and effects have
        // no room beside those of the window ends it as well, and its drawing opens the next one.
        let mut window: Vec<(usize, PreparedScene)> = Vec::with_capacity(threads);
        let mut fresh: Vec<(usize, usize)> = Vec::new();
        let mut refused: Option<StaticExportError> = None;
        let mut own_bytes = 0usize;
        let mut media_bytes = 0usize;
        // Drawings that the cache does not keep stay within the size of about one more than a single one.
        while window.len() < threads && next + window.len() < pages.len() && own_bytes < MAX_SVG_BYTES {
            let page_index = pages[next + window.len()];
            let prepared = match (carried.take(), cache.as_deref_mut()) {
                (Some(prepared), _) => Ok(prepared),
                (None, Some(cache)) => cache.prepare(deck, page_index, options),
                (None, None) => render::render_with_effect_policy(deck, page_index, options.transparent, options.scale, effects).map(|scene| PreparedScene::Own(scene.into())),
            };
            let prepared = match prepared {
                Ok(prepared) => prepared,
                Err(error) => { refused = Some(error.into()); break; }
            };
            if let PreparedScene::Kept { slot, fresh: true } = prepared { fresh.push((window.len(), slot)); }
            let scene = prepared_scene(cache.as_deref(), &prepared)?;
            if options.deny_warnings && !scene.warnings.is_empty() {
                refused = Some(Error::Unsupported(
                    "static export has render warnings".into(),
                ).into());
                break;
            }
            // A page that has no room beside the others opens the next window. One that takes more by itself than a window may share is
            // alone in its window: nothing joins it, and it joins nothing, not even pages without pictures, because their rasters
            // would be in memory beside what it takes.
            if !window.is_empty() && media_bytes + scene.media_bytes > MAX_SHARED_MEDIA_BYTES { carried = Some(prepared); break; }
            media_bytes += scene.media_bytes;
            if let PreparedScene::Own(scene) = &prepared { own_bytes += scene.svg.len(); }
            window.push((page_index, prepared));
        }
        let mut failed: Option<(usize, StaticExportError)> = None;
        {
            let kept = cache.as_deref();
            let scenes = window.iter().map(|(_, prepared)| prepared_scene(kept, prepared)).collect::<Result<Vec<_>>>()?;
            let mut drawn = draw_pages(&scenes, deck, options, width, height, remaining).into_iter();
            for (position, (page_index, _)) in window.iter().enumerate() {
                let scene = scenes[position];
                result.effects_omitted |= scene.effects_omitted;
                result.warnings.extend(scene.warnings.iter().cloned());
                // The first page of a window was drawn with the room that the pages before it left, which is what it had when pages
                // were drawn one after another. The others were drawn with that same room, before the sizes of the pages before them
                // were known. Their bytes are what the smaller room gives whenever they fit it; a page that does not fit it, or that
                // failed, is drawn again here with exactly its room, so that it ends as it did then.
                let output = match drawn.next() {
                    Some(output) if position == 0 => output,
                    Some(Ok(output)) if output.bytes.len() <= remaining => Ok(output),
                    _ => draw_pages(&scenes[position..=position], deck, options, width, height, remaining).pop()
                        .unwrap_or_else(|| Err(Error::Invalid("static export page was not drawn".into()).into())),
                };
                match output {
                    Ok(output) => {
                        remaining -= output.bytes.len();
                        result.artifacts.push(ExportArtifact {
                            bytes: output.bytes,
                            mime_type: if options.format == ExportFormat::Png {
                                "image/png"
                            } else {
                                "image/jpeg"
                            }
                            .into(),
                            page_indices: vec![*page_index],
                            width,
                            height,
                        });
                    }
                    Err(error) => { failed = Some((position, error)); break; }
                }
            }
        }
        if let Some((position, error)) = failed {
            // Drawn one after another, the pages after the failed one were not reached, so the cache did not keep their drawings.
            if let Some(cache) = cache.as_deref_mut() {
                for &(at, slot) in &fresh { if at > position { cache.forget(slot); } }
            }
            return Err(error);
        }
        if let Some(error) = refused { return Err(error); }
        next += window.len();
    }
    Ok(result)
}

/// How many pages are drawn at the same time: at most four, no more than there are processors, and only as many as have room for
/// three raster buffers each beside the 64 MiB that `preflight` sets aside and what the preview cache may keep. Pages with large pictures
/// or effects are drawn fewer at a time (`MAX_SHARED_MEDIA_BYTES`).
fn draw_threads(width: u32, height: u32, kept_bytes: usize) -> usize {
    let rasters = width as usize * height as usize * 4 * 3;
    let room = (MAX_RENDER_BYTES - 64 * 1024 * 1024).saturating_sub(kept_bytes) / rasters.max(1);
    processors().min(MAX_DRAW_THREADS).min(room).max(1)
}

fn processors() -> usize {
    #[cfg(test)]
    if let Some(count) = DRAW_PROCESSORS.with(std::cell::Cell::get) { return count; }
    std::thread::available_parallelism().map_or(1, usize::from)
}

fn prepared_scene<'a>(cache: Option<&'a PreviewSceneCache>, prepared: &'a PreparedScene) -> Result<&'a PreviewScene> {
    match prepared {
        PreparedScene::Own(scene) => Ok(scene),
        PreparedScene::Kept { slot, .. } => cache.ok_or_else(|| Error::Invalid("preview cache entry missing".into()))?.kept(*slot),
    }
}

/// A drawn page, or why it could not be drawn, with the time that rasterising and encoding took (zero unless the request is timed).
type DrawnPage = (std::result::Result<BoundedBytes, StaticExportError>, [Duration; 2]);

/// Draws the pages of one window and answers them in their order. The first is drawn on this thread and each of the others on a thread
/// of its own; a page whose thread cannot be started is drawn here as well. Every page gets `limit` bytes for its encoded form.
fn draw_pages(scenes: &[&PreviewScene], deck: &Deck, options: &ExportOptions, width: u32, height: u32, limit: usize) -> Vec<std::result::Result<BoundedBytes, StaticExportError>> {
    #[cfg(test)]
    DRAWN_TOGETHER.with_borrow_mut(|windows| windows.push(scenes.len()));
    let timed = crate::timing::active();
    let canvas = (deck.width, deck.height);
    let draw = |scene: &PreviewScene| draw_page(scene, canvas, options, width, height, limit, timed);
    let started = Instant::now();
    let drawn: Vec<DrawnPage> = match scenes {
        [] => Vec::new(),
        [scene] => vec![draw(scene)],
        [first, others @ ..] => std::thread::scope(|scope| {
            let draw = &draw;
            let workers: Vec<_> = others.iter().map(|&scene| {
                (std::thread::Builder::new().name("aislide-draw".into()).stack_size(DRAW_STACK_BYTES).spawn_scoped(scope, move || {
                    #[cfg(test)]
                    DRAWN_ON_THREADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    draw(scene)
                }), scene)
            }).collect();
            let mut drawn = vec![draw(first)];
            drawn.extend(workers.into_iter().map(|(worker, scene)| match worker {
                Ok(worker) => worker.join().unwrap_or_else(|payload| std::panic::resume_unwind(payload)),
                Err(_) => draw(scene),
            }));
            drawn
        }),
    };
    if timed {
        // The pages were drawn side by side: the time that passed here is divided as the threads spent theirs.
        let spent = |phase: usize| drawn.iter().map(|(_, spent)| spent[phase]).sum::<Duration>();
        let pages = drawn.len() as u64;
        crate::timing::divide(started, &[(crate::timing::Phase::Raster, spent(0), pages), (crate::timing::Phase::Encode, spent(1), pages)]);
    }
    drawn.into_iter().map(|(output, _)| output).collect()
}

/// Draws one page: parses its drawing, rasterises it and encodes it into at most `limit` bytes. It reads nothing but its arguments and
/// keeps nothing (the drawing carries its text as outlines and its pictures as data, and the libraries that parse, rasterise and encode
/// hold only constant tables), so a page comes out the same on whichever thread it is drawn and whatever is drawn beside it.
fn draw_page(scene: &PreviewScene, canvas: (u32, u32), options: &ExportOptions, width: u32, height: u32, limit: usize, timed: bool) -> DrawnPage {
    let started = timed.then(Instant::now);
    let pixmap = match rasterise_page(scene, canvas, options, width, height) {
        Ok(pixmap) => pixmap,
        Err(error) => return (Err(error.into()), [started.map_or(Duration::ZERO, |started| started.elapsed()), Duration::ZERO]),
    };
    let rasterised = timed.then(Instant::now);
    let output = encode_page(&pixmap, options, width, height, limit);
    let spent = match (started, rasterised) {
        (Some(started), Some(rasterised)) => [rasterised - started, rasterised.elapsed()],
        _ => [Duration::ZERO; 2],
    };
    (output, spent)
}

fn rasterise_page(scene: &PreviewScene, canvas: (u32, u32), options: &ExportOptions, width: u32, height: u32) -> Result<resvg::tiny_skia::Pixmap> {
    let tree = resvg::usvg::Tree::from_str(&scene.svg, &resvg::usvg::Options::default())
        .map_err(|error| Error::Invalid(format!("internal render SVG: {error}")))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| Error::Limit("static raster allocation failed".into()))?;
    if options.format == ExportFormat::Jpeg {
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(
            options.jpeg_matte[0],
            options.jpeg_matte[1],
            options.jpeg_matte[2],
            255,
        ));
    }
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(
            width as f32 / canvas.0 as f32,
            height as f32 / canvas.1 as f32,
        ),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

fn encode_page(pixmap: &resvg::tiny_skia::Pixmap, options: &ExportOptions, width: u32, height: u32, limit: usize) -> std::result::Result<BoundedBytes, StaticExportError> {
    let mut output = BoundedBytes::new(limit);
    let encoded = if options.format == ExportFormat::Png {
        let pixels: Vec<u8> = pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect();
        image::codecs::png::PngEncoder::new(&mut output).write_image(
            &pixels,
            width,
            height,
            ExtendedColorType::Rgba8,
        )
    } else {
        let pixels: Vec<u8> = pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| [pixel.red(), pixel.green(), pixel.blue()])
            .collect();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, options.jpeg_quality)
            .write_image(&pixels, width, height, ExtendedColorType::Rgb8)
    };
    output.check_encoding(encoded, "static image encoding")?;
    Ok(output)
}

fn export_pdf(
    deck: &Deck,
    options: &ExportOptions,
    pages: Vec<usize>,
    width: u32,
    height: u32,
    effects: render::EffectPolicy,
) -> Result<StaticExport> {
    use lopdf::{dictionary, Document, Object};
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let catalog_id = document.new_object_id();
    let structure_id = document.new_object_id();
    let logical_id = document.new_object_id();
    // Converting the drawings into PDF pages with their text and structure.
    let _phase = crate::timing::span(crate::timing::Phase::Encode);
    let mut sections = Vec::new();
    let mut parent_numbers = Vec::new();
    let mut children = Vec::new();
    let mut warnings = Vec::new();
    let mut effects_omitted = false;
    let mut total_svg = 0usize;
    let mut intermediate_bytes = 0usize;
    let mut known = KnownObjects::new();
    let mut semantic_bytes = 0usize;
    let threads = processors().min(MAX_DRAW_THREADS).max(1);
    let mut next = 0;
    let mut carried: Option<PdfPage> = None;
    let mut converted_pages = std::collections::VecDeque::new();
    // The error of a page whose drawing could not be built. It waits until the pages before it are in the document, because an error of
    // theirs came first when pages were converted one after another.
    let mut unbuilt: Option<Error> = None;
    loop {
        if converted_pages.is_empty() {
            // The drawings of the next pages are built on this thread and in page order, with the budgets that add up over the pages
            // checked as they were. A window ends at the page that exceeds one, and at most two of its pages have effects to rasterise
            // (each may take 32 MiB of working rasters; a third page with effects opens the next window). Its pages share the bytes of
            // decoded pictures that one page may have, because the conversion decodes them; a page that has no room there opens the
            // next window as well.
            let mut window: Vec<PdfPage> = Vec::with_capacity(threads);
            window.extend(carried.take());
            let mut with_effects = window.iter().filter(|page| page.effects).count();
            let mut window_svg: usize = window.iter().map(|page| page.scene.svg.len()).sum();
            let mut window_pictures: usize = window.iter().map(|page| page.scene.picture_bytes).sum();
            let mut ended = window.last().is_some_and(|page| page.refused.is_some());
            while !ended && unbuilt.is_none() && window.len() < threads && next < pages.len() && window_svg < MAX_SVG_BYTES {
                let page_index = pages[next];
                next += 1;
                let scene = match render::render_with_effect_policy(deck, page_index, options.transparent, 2.0, effects) {
                    Ok(scene) => scene,
                    Err(error) => { unbuilt = Some(error); break; }
                };
                semantic_bytes += scene.text.iter().map(|span| 512 + span.glyphs.iter().map(|glyph| 128 + glyph.text.len() * 4).sum::<usize>()).sum::<usize>();
                let refused = if semantic_bytes > MAX_SVG_BYTES {
                    Some(Error::Limit("PDF semantic text working budget exceeds 8 MiB".into()))
                } else if options.deny_warnings && !scene.warnings.is_empty() {
                    Some(Error::Unsupported(
                        "static export has render warnings".into(),
                    ))
                } else {
                    total_svg += scene.svg.len();
                    (total_svg > MAX_OUTPUT_BYTES).then(|| Error::Limit("PDF cumulative SVG exceeds 32 MiB".into()))
                };
                let page = PdfPage { page_index, effects: scene.svg.contains("filter="), scene, refused };
                ended = page.refused.is_some();
                if page.effects && with_effects == 2 || window_pictures + page.scene.picture_bytes > MAX_SHARED_MEDIA_BYTES { carried = Some(page); break; }
                with_effects += usize::from(page.effects);
                window_svg += page.scene.svg.len();
                window_pictures += page.scene.picture_bytes;
                window.push(page);
            }
            let converted = convert_pdf_pages(&window);
            converted_pages.extend(window.into_iter().zip(converted));
        }
        // From here on one page, in the order in which it was converted alone: the tree for its text, the budgets, the page as a PDF.
        let Some((page, (text_tree, converted))) = converted_pages.pop_front() else { break; };
        let PdfPage { page_index, scene, refused, .. } = page;
        let page_index = &page_index;
        effects_omitted |= scene.effects_omitted;
        let text_tree = text_tree?;
        if let Some(error) = refused { return Err(error); }
        warnings.extend(scene.warnings);
        let (bytes, effect_count) = converted.unwrap_or_else(|| Err(Error::Invalid("PDF page was not converted".into())))?;
        if effect_count > 0 {
            warnings.push(RenderWarning { code: "PDF_EFFECT_RASTERIZED".into(), page_index: *page_index, element_id: String::new(), element_ids: Vec::new(), scope: None, message: format!("{effect_count} top-level effect objects rendered by resvg at 2x; other page objects remain vector") });
        }
        let mut page_document = Document::load_mem(&bytes)
            .map_err(|error| Error::Invalid(format!("internal generated PDF: {error}")))?;
        page_document.renumber_objects_with(document.max_id + 1);
        document.max_id = page_document.max_id;
        plain_colors(&mut page_document.objects);
        intermediate_bytes += bytes.len().saturating_sub(share_pictures(&mut page_document.objects, &mut known));
        if intermediate_bytes > options.max_output_bytes {
            return Err(Error::Limit("PDF intermediate output byte cap".into()));
        }
        let page_id = *page_document
            .get_pages()
            .values()
            .next()
            .ok_or_else(|| Error::Invalid("PDF converter returned no page".into()))?;
        page_document
            .get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
            .map_err(|error| Error::Invalid(format!("PDF page dictionary: {error}")))?
            .set("Parent", pages_id);
        for (object_id, mut object) in page_document.objects {
            let kind = object
                .as_dict()
                .ok()
                .and_then(|dictionary| dictionary.get(b"Type").ok())
                .and_then(|kind| kind.as_name().ok());
            if matches!(kind, Some(b"Catalog" | b"Pages")) {
                continue;
            }
            sort_pdf_resources(&mut object);
            document.objects.insert(object_id, object);
        }
        let section_id = document.new_object_id();
        let mut content = Vec::new();
        let slide = &deck.slides[*page_index];
        let ids: BTreeSet<_> = crate::model::element_list(&slide.elements).into_iter().map(|element| element.bounds().0.to_owned()).collect();
        let mut tags = Vec::new();
        for span in scene.text.iter().filter(|span| !ids.iter().any(|id| span.element_id == *id || span.element_id.starts_with(&format!("{id}[")))) {
            let tag = pdf_tag(&mut document, section_id, "P");
            content.push(PdfContent { tag, role: "P", span: Some(span), bounds: None });
            tags.push(Object::Reference(tag));
        }
        let ordered: Vec<_> = if let Some(review) = slide.review.as_ref().filter(|review| !review.reading_order.is_empty()) {
            review.reading_order.iter().filter_map(|id| slide.elements.iter().find(|element| element.bounds().0 == id)).collect()
        } else { slide.elements.iter().collect() };
        for element in ordered {
            if let Some(tag) = pdf_element_structure(&mut document, section_id, element, slide, &scene.text, &mut content)? {
                tags.push(Object::Reference(tag));
            }
        }
        document.objects.insert(section_id, Object::Dictionary(dictionary! {"Type"=>"StructElem", "S"=>"Sect", "P"=>logical_id, "Pg"=>page_id, "T"=>pdf_unicode(&slide.title), "K"=>tags}));
        let parent_index = sections.len() as i64;
        let parents = pdf_text(&mut document, page_id, &content, &text_tree, &scene.objects, deck.height as f64)?;
        pdf_links(&mut document, page_id, &slide.elements, &text_tree, &scene.objects, f64::from(deck.width), f64::from(deck.height))?;
        document.get_object_mut(page_id).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("StructParents", parent_index);
        document.get_object_mut(page_id).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("Tabs", Object::Name(b"S".to_vec()));
        sections.push(Object::Reference(section_id));
        parent_numbers.extend([Object::Integer(parent_index), Object::Array(parents)]);
        children.push(Object::Reference(page_id));
    }
    if let Some(error) = unbuilt { return Err(error); }
    document.objects.insert(
        pages_id,
        Object::Dictionary(
            dictionary! {"Type"=>"Pages","Count"=>children.len() as i64,"Kids"=>children},
        ),
    );
    let parent_tree = document.add_object(dictionary! {"Nums"=>parent_numbers});
    document.objects.insert(logical_id, Object::Dictionary(dictionary! {"Type"=>"StructElem", "S"=>"Document", "P"=>structure_id, "K"=>sections}));
    document.objects.insert(structure_id, Object::Dictionary(dictionary! {"Type"=>"StructTreeRoot", "K"=>vec![Object::Reference(logical_id)], "ParentTree"=>parent_tree, "ParentTreeNextKey"=>pages.len() as i64}));
    document.objects.insert(
        catalog_id,
        Object::Dictionary(dictionary! {"Type"=>"Catalog","Pages"=>pages_id,"StructTreeRoot"=>structure_id,"MarkInfo"=>dictionary! {"Marked"=>true}}),
    );
    document.trailer.set("Root", catalog_id);
    let mut output = BoundedBytes::new(options.max_output_bytes);
    document
        .save_to(&mut output)
        .map_err(|error| Error::Limit(format!("PDF output byte cap: {error}")))?;
    Ok(StaticExport {
        artifacts: vec![ExportArtifact {
            bytes: output.bytes,
            mime_type: "application/pdf".into(),
            page_indices: pages,
            width,
            height,
        }],
        warnings,
        effects_omitted,
        office_parity_verified: false,
        pdf_rasterized: false,
    })
}

/// A page on its way into a PDF: its drawing, whether the drawing has effects to rasterise, and the budget that the page exceeds, if any.
struct PdfPage { page_index: usize, scene: render::RenderedSlide, effects: bool, refused: Option<Error> }

/// What the drawing of a page gives: the tree that places its text and, unless the page is refused, the page as a PDF of its own with
/// the number of effects that were rasterised for it.
type ConvertedPdfPage = (Result<svg2pdf::usvg::Tree>, Option<Result<(Vec<u8>, usize)>>);

/// Converts the pages of one window and answers them in their order. The first is converted on this thread and each of the others on a
/// thread of its own; a page whose thread cannot be started is converted here as well.
fn convert_pdf_pages(window: &[PdfPage]) -> Vec<ConvertedPdfPage> {
    #[cfg(test)]
    DRAWN_TOGETHER.with_borrow_mut(|windows| windows.push(window.len()));
    let convert = |page: &PdfPage| convert_pdf_page(&page.scene.svg, page.refused.is_none());
    match window {
        [] => Vec::new(),
        [page] => vec![convert(page)],
        [first, others @ ..] => std::thread::scope(|scope| {
            let workers: Vec<_> = others.iter().map(|page| {
                let (svg, wanted) = (page.scene.svg.as_str(), page.refused.is_none());
                (std::thread::Builder::new().name("aislide-draw".into()).stack_size(DRAW_STACK_BYTES).spawn_scoped(scope, move || {
                    #[cfg(test)]
                    DRAWN_ON_THREADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    convert_pdf_page(svg, wanted)
                }), page)
            }).collect();
            let mut converted = vec![convert(first)];
            converted.extend(workers.into_iter().map(|(worker, page)| match worker {
                Ok(worker) => worker.join().unwrap_or_else(|payload| std::panic::resume_unwind(payload)),
                Err(_) => convert(page),
            }));
            converted
        }),
    }
}

/// Converts the drawing of one page. Like `draw_page` it reads nothing but its arguments and keeps nothing, so a page comes out the same
/// on whichever thread it is converted. A page that is refused for a budget still gets its text tree, because a drawing that cannot be
/// read was reported before the budget.
fn convert_pdf_page(svg: &str, wanted: bool) -> ConvertedPdfPage {
    let text_tree = svg2pdf::usvg::Tree::from_str(svg, &svg2pdf::usvg::Options::default())
        .map_err(|error| Error::Invalid(format!("internal text SVG: {error}")));
    if text_tree.is_err() || !wanted { return (text_tree, None); }
    let converted = || -> Result<(Vec<u8>, usize)> {
        let (svg, effect_count) = pdf_effects(svg)?;
        let tree = svg2pdf::usvg::Tree::from_str(&svg, &svg2pdf::usvg::Options::default())
            .map_err(|error| Error::Invalid(format!("internal PDF SVG: {error}")))?;
        let bytes = svg2pdf::to_pdf(
            &tree,
            svg2pdf::ConversionOptions {
                embed_text: false,
                ..Default::default()
            },
            svg2pdf::PageOptions { dpi: 96.0 },
        )
        .map_err(|error| Error::Unsupported(format!("static SVG to PDF: {error}")))?;
        Ok((bytes, effect_count))
    };
    (text_tree, Some(converted()))
}

/// Puts the resources of a page, or of a group on it, in the order of their names. `svg2pdf` writes them out of a hash map, so a page
/// with two or more images was other bytes each time it was exported.
fn sort_pdf_resources(object: &mut lopdf::Object) {
    let dictionary = match object {
        lopdf::Object::Dictionary(dictionary) => dictionary,
        lopdf::Object::Stream(stream) => &mut stream.dict,
        _ => return,
    };
    let Ok(resources) = dictionary.get_mut(b"Resources").and_then(lopdf::Object::as_dict_mut) else { return };
    for (_, named) in resources.iter_mut() {
        if let Ok(named) = named.as_dict_mut() { named.as_hashmap_mut().sort_keys(); }
    }
}

/// Writes the colors of a page without profiles, as Office does. `svg2pdf` gives those of shapes, groups and masks a profile and pictures none, and
/// Microsoft Edge shows pictures in such a group much too dark and what a mask lets through too faint. It also brightens a picture that is
/// declared as gray, so that one says how bright its grays are: with a palette, or with their gamma where a palette does not fit.
fn plain_colors(page: &mut BTreeMap<lopdf::ObjectId, lopdf::Object>) {
    use lopdf::{dictionary, Object, StringFormat};
    fn plain(object: &mut Object, profiles: &BTreeMap<lopdf::ObjectId, &str>) {
        match object {
            Object::Array(values) => {
                if let [Object::Name(kind), Object::Reference(id)] = values.as_slice() {
                    if let Some(name) = profiles.get(id).filter(|_| kind == b"ICCBased") { *object = Object::Name(name.as_bytes().to_vec()); return; }
                }
                for value in values { plain(value, profiles); }
            }
            Object::Dictionary(dictionary) => for (_, value) in dictionary.iter_mut() { plain(value, profiles); },
            Object::Stream(stream) => for (_, value) in stream.dict.iter_mut() { plain(value, profiles); },
            _ => {}
        }
    }
    // Only a profile is a stream that says how many colors it has.
    let profiles: BTreeMap<_, _> = page.iter().filter_map(|(id, object)| match object.as_stream().ok()?.dict.get(b"N").and_then(Object::as_i64) {
        Ok(3) => Some((*id, "DeviceRGB")),
        Ok(1) => Some((*id, "DeviceGray")),
        _ => None,
    }).collect();
    page.retain(|id, _| !profiles.contains_key(id));
    for object in page.values_mut() { plain(object, &profiles); }
    let masks: BTreeSet<_> = page.values().filter_map(|object| object.as_stream().ok()?.dict.get(b"SMask").ok()?.as_reference().ok()).collect();
    for (_, object) in page.iter_mut().filter(|(id, _)| !masks.contains(id)) {
        let Ok(stream) = object.as_stream_mut() else { continue; };
        let named = |key: &[u8], name: &[u8]| stream.dict.get(key).and_then(Object::as_name).is_ok_and(|value| value == name);
        if !named(b"Subtype", b"Image") || !named(b"ColorSpace", b"DeviceGray") { continue; }
        let samples = named(b"Filter", b"FlateDecode") && stream.dict.get(b"BitsPerComponent").and_then(Object::as_i64).is_ok_and(|bits| bits == 8);
        let grays = if samples {
            let palette = Object::String((0..=u8::MAX).flat_map(|level| [level; 3]).collect(), StringFormat::Hexadecimal);
            vec!["Indexed".into(), "DeviceRGB".into(), 255.into(), palette]
        } else {
            vec!["CalGray".into(), dictionary! {"WhitePoint" => Object::Array(vec![0.9505.into(), 1.into(), 1.089.into()]), "Gamma" => 2.2}.into()]
        };
        stream.dict.set("ColorSpace", grays);
    }
}

/// The pictures that the pages so far have brought, with their masks, by a hash of their bytes: each as it is without its bytes, and its
/// number in the whole file.
type KnownObjects = HashMap<[u8; 32], Vec<(lopdf::Object, lopdf::ObjectId)>>;

/// Takes the pictures out of a page that an earlier page has brought too, like the paper of a master: `svg2pdf` writes each page as a file of
/// its own, with everything that it shows. Answers how many bytes that saves.
fn share_pictures(page: &mut BTreeMap<lopdf::ObjectId, lopdf::Object>, known: &mut KnownObjects) -> usize {
    let picture = |object: &lopdf::Object| object.as_stream().and_then(|stream| stream.dict.get(b"Subtype")).and_then(lopdf::Object::as_name).is_ok_and(|name| name == b"Image");
    let pictures: Vec<_> = page.iter().filter(|(_, object)| picture(object)).map(|(id, _)| *id).collect();
    let mut places = HashMap::new();
    for id in pictures { shared_place(id, page, known, &mut places, 0); }
    places.retain(|from, to| from != to);
    let taken: Vec<_> = places.keys().filter_map(|id| page.remove(id)).collect();
    if !taken.is_empty() { for object in page.values_mut() { renumber(object, &places); } }
    taken.iter().filter_map(|object| object.as_stream().ok()).map(|stream| stream.content.len()).sum()
}

/// The number that object `id` of a page has in the whole file: that of an equal one, or its own. `None` where that cannot be told, because it
/// names something that is not there or goes deeper than a picture and its mask.
fn shared_place(id: lopdf::ObjectId, page: &BTreeMap<lopdf::ObjectId, lopdf::Object>, known: &mut KnownObjects, places: &mut HashMap<lopdf::ObjectId, lopdf::ObjectId>, depth: usize) -> Option<lopdf::ObjectId> {
    use sha2::{Digest, Sha256};
    if let Some(place) = places.get(&id) { return Some(*place); }
    let object = page.get(&id).filter(|_| depth < 4)?;
    let (mut plain, bytes) = match object { lopdf::Object::Stream(stream) => (lopdf::Object::Dictionary(stream.dict.clone()), stream.content.as_slice()), other => (other.clone(), &[][..]) };
    let mut named = Vec::new();
    collect_references(&plain, &mut named);
    for id in named { shared_place(id, page, known, places, depth + 1)?; }
    renumber(&mut plain, places);
    let equal = known.entry(Sha256::digest(bytes).into()).or_default();
    let place = equal.iter().find(|(other, _)| *other == plain).map_or(id, |(_, place)| *place);
    if place == id { equal.push((plain, id)); }
    places.insert(id, place);
    Some(place)
}

fn collect_references(object: &lopdf::Object, found: &mut Vec<lopdf::ObjectId>) {
    match object {
        lopdf::Object::Reference(id) => found.push(*id),
        lopdf::Object::Array(values) => for value in values { collect_references(value, found); },
        lopdf::Object::Dictionary(dictionary) => for (_, value) in dictionary.iter() { collect_references(value, found); },
        _ => {}
    }
}

/// Puts the numbers of `places` into everything that `object` names.
fn renumber(object: &mut lopdf::Object, places: &HashMap<lopdf::ObjectId, lopdf::ObjectId>) {
    match object {
        lopdf::Object::Reference(id) => if let Some(place) = places.get(id) { *id = *place; },
        lopdf::Object::Array(values) => for value in values { renumber(value, places); },
        lopdf::Object::Dictionary(dictionary) => for (_, value) in dictionary.iter_mut() { renumber(value, places); },
        lopdf::Object::Stream(stream) => for (_, value) in stream.dict.iter_mut() { renumber(value, places); },
        _ => {}
    }
}

fn pdf_links(document: &mut lopdf::Document, page_id: lopdf::ObjectId, elements: &[Element], tree: &svg2pdf::usvg::Tree, objects: &[(String, String)], width: f64, height: f64) -> Result<()> {
    use lopdf::{dictionary, Object};
    fn collect<'a>(elements: &'a [Element], links: &mut Vec<(&'a str, &'a str)>) {
        for element in elements {
            if element.visual().is_some_and(|visual| visual.hidden || visual.opacity == Some(0.0)) { continue; }
            match element {
                Element::Text { id, format, .. } | Element::Shape { id, format, .. } => {
                    if let Some(url) = &format.hyperlink { links.push((id, url)); }
                }
                Element::Group { children, .. } => collect(children, links),
                _ => {}
            }
        }
    }
    let mut links = Vec::new(); collect(elements, &mut links);
    let mut annotations = Vec::new();
    for (id, url) in links {
        crate::model::validate_hyperlink(url)?;
        let Some(bounds) = objects.iter().rev().find(|(element_id, _)| element_id == id)
            .and_then(|(_, svg_id)| tree.node_by_id(svg_id)).and_then(|node| node.abs_layer_bounding_box()) else { continue; };
        let left = f64::from(bounds.x()).max(0.0);
        let top = f64::from(bounds.y()).max(0.0);
        let right = f64::from(bounds.right()).min(width);
        let bottom = f64::from(bounds.bottom()).min(height);
        if right <= left || bottom <= top { continue; }
        let rectangle: Vec<Object> = vec![(left * 0.75).into(), ((height - bottom) * 0.75).into(), (right * 0.75).into(), ((height - top) * 0.75).into()];
        let target = reqwest::Url::parse(url).map_err(|_| Error::Invalid("invalid PDF link URL".into()))?;
        let annotation = document.add_object(dictionary! {"Type"=>"Annot", "Subtype"=>"Link", "Rect"=>rectangle,
            "Border"=>vec![Object::Integer(0), Object::Integer(0), Object::Integer(0)], "F"=>4,
            "A"=>dictionary! {"S"=>"URI", "URI"=>Object::string_literal(target.as_str())}});
        annotations.push(Object::Reference(annotation));
    }
    if !annotations.is_empty() { document.get_object_mut(page_id).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("Annots", annotations); }
    Ok(())
}

fn pdf_error(error: lopdf::Error) -> Error {
    Error::Invalid(format!("PDF semantic structure: {error}"))
}

fn pdf_unicode(value: &str) -> lopdf::Object {
    lopdf::Object::String([vec![0xfe, 0xff], value.encode_utf16().flat_map(u16::to_be_bytes).collect()].concat(), lopdf::StringFormat::Hexadecimal)
}

struct PdfContent<'a> {
    tag: lopdf::ObjectId,
    role: &'static str,
    span: Option<&'a render::RenderedText>,
    bounds: Option<(String, [f64; 4])>,
}

fn pdf_tag(document: &mut lopdf::Document, parent: lopdf::ObjectId, role: &str) -> lopdf::ObjectId {
    use lopdf::dictionary;
    document.add_object(dictionary! {"Type"=>"StructElem", "S"=>lopdf::Object::Name(role.as_bytes().to_vec()), "P"=>parent, "K"=>Vec::<lopdf::Object>::new()})
}

fn pdf_element_structure<'a>(
    document: &mut lopdf::Document,
    parent: lopdf::ObjectId,
    element: &Element,
    slide: &Slide,
    spans: &'a [render::RenderedText],
    content: &mut Vec<PdfContent<'a>>,
) -> Result<Option<lopdf::ObjectId>> {
    use lopdf::{dictionary, Object};
    let (id, x, y, width, height) = element.bounds();
    let metadata = slide.review.as_ref().and_then(|review| review.accessibility.get(id));
    if element.visual().is_some_and(|visual| visual.hidden) || metadata.is_some_and(|value| value.decorative == Some(true)) { return Ok(None); }
    let tag = match element {
        Element::Group { children, .. } => {
            let tag = pdf_tag(document, parent, "Sect");
            let mut tags = Vec::new();
            for child in children {
                if let Some(child) = pdf_element_structure(document, tag, child, slide, spans, content)? { tags.push(Object::Reference(child)); }
            }
            document.get_object_mut(tag).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("K", tags);
            tag
        }
        Element::Table { rows, format, .. } => {
            use crate::review::TableHeaders;
            let policy = slide.review.as_ref().and_then(|review| review.table_headers.get(id)).copied().unwrap_or_default();
            let table = pdf_tag(document, parent, "Table");
            let mut row_tags = Vec::new();
            for (row_index, row) in rows.iter().enumerate() {
                let row_tag = pdf_tag(document, table, "TR");
                row_tags.push(Object::Reference(row_tag));
                let mut cells = Vec::new();
                for (column_index, _) in row.iter().enumerate() {
                    let merge = format.merge_at(row_index, column_index);
                    if merge.is_some_and(|merge| (merge.row, merge.column) != (row_index, column_index)) { continue; }
                    let column_header = row_index == 0 && matches!(policy, TableHeaders::FirstRow | TableHeaders::Both);
                    let row_header = column_index == 0 && matches!(policy, TableHeaders::FirstColumn | TableHeaders::Both);
                    let role = if column_header || row_header { "TH" } else { "TD" };
                    let cell = pdf_tag(document, row_tag, role);
                    let mut attributes = dictionary! {"O"=>"Table", "RowSpan"=>merge.map_or(1, |merge| merge.row_span) as i64, "ColSpan"=>merge.map_or(1, |merge| merge.col_span) as i64};
                    if column_header || row_header {
                        let scope = if column_header && row_header { "Both" } else if column_header { "Column" } else { "Row" };
                        attributes.set("Scope", Object::Name(scope.as_bytes().to_vec()));
                    }
                    document.get_object_mut(cell).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("A", attributes);
                    if let Some(span) = spans.iter().find(|span| span.element_id == format!("{id}[{row_index},{column_index}]")) {
                        content.push(PdfContent { tag: cell, role, span: Some(span), bounds: None });
                    }
                    cells.push(Object::Reference(cell));
                }
                document.get_object_mut(row_tag).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("K", cells);
            }
            document.get_object_mut(table).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("K", row_tags);
            table
        }
        _ => {
            let text: Vec<_> = spans.iter().filter(|span| span.element_id == id).collect();
            let description = metadata.and_then(|value| value.description.as_deref().or(value.title.as_deref()))
                .or_else(|| match element { Element::Picture { alt, .. } => Some(alt.as_str()), _ => None });
            if !text.is_empty() {
                let tag = pdf_tag(document, parent, if matches!(element, Element::Chart { .. }) { "Figure" } else { "Div" });
                if let Some(description) = description.filter(|description| !description.is_empty()) {
                    document.get_object_mut(tag).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("Alt", pdf_unicode(description));
                }
                let mut paragraphs = Vec::new();
                for span in text {
                    let paragraph = pdf_tag(document, tag, "P");
                    paragraphs.push(Object::Reference(paragraph));
                    content.push(PdfContent { tag: paragraph, role: "P", span: Some(span), bounds: None });
                }
                document.get_object_mut(tag).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("K", paragraphs);
                tag
            } else if description.is_some() || matches!(element, Element::Picture { .. } | Element::Chart { .. }) {
                let tag = pdf_tag(document, parent, "Figure");
                if let Some(description) = description.filter(|description| !description.is_empty()) {
                    document.get_object_mut(tag).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("Alt", pdf_unicode(description));
                }
                content.push(PdfContent { tag, role: "Figure", span: None, bounds: Some((id.into(), [x, y, width, height])) });
                tag
            } else { return Ok(None); }
        }
    };
    if let Some(title) = metadata.and_then(|value| value.title.as_deref()) {
        document.get_object_mut(tag).and_then(Object::as_dict_mut).map_err(pdf_error)?.set("T", pdf_unicode(title));
    }
    Ok(Some(tag))
}

fn pdf_text(
    document: &mut lopdf::Document,
    page_id: lopdf::ObjectId,
    content: &[PdfContent<'_>],
    tree: &svg2pdf::usvg::Tree,
    objects: &[(String, String)],
    height: f64,
) -> Result<Vec<lopdf::Object>> {
    use lopdf::{content::{Content, Operation}, dictionary, Object, Stream, StringFormat};
    let failure = |error| Error::Invalid(format!("PDF semantic text: {error}"));
    let mut fonts = lopdf::Dictionary::new();
    let mut operations = vec![Operation::new("q", vec![])];
    let mut parents = Vec::new();
    for item in content {
        let mcid = parents.len() as i64;
        parents.push(Object::Reference(item.tag));
        let tag = document.get_object_mut(item.tag).and_then(Object::as_dict_mut).map_err(failure)?;
        tag.set("Pg", page_id);
        tag.set("K", mcid);
        operations.push(Operation::new("BDC", vec![Object::Name(item.role.as_bytes().to_vec()), Object::Dictionary(dictionary! {"MCID"=>mcid})]));
        let Some(span) = item.span else {
            if let Some((element_id, fallback)) = &item.bounds {
                let [x, y, width, box_height] = objects.iter().rev().find(|(id, _)| id == element_id)
                    .and_then(|(_, id)| tree.node_by_id(id)).and_then(|node| node.abs_layer_bounding_box())
                    .map(|bounds| [bounds.x() as f64, bounds.y() as f64, bounds.width() as f64, bounds.height() as f64]).unwrap_or(*fallback);
                let bounds: Vec<Object> = vec![(x * 0.75).into(), ((height - y - box_height) * 0.75).into(), ((x + width) * 0.75).into(), ((height - y) * 0.75).into()];
                document.get_object_mut(item.tag).and_then(Object::as_dict_mut).map_err(failure)?.set("A", dictionary! {"O"=>"Layout", "BBox"=>bounds});
                operations.push(Operation::new("re", vec![(x * 0.75).into(), ((height - y - box_height) * 0.75).into(), (width * 0.75).into(), (box_height * 0.75).into()]));
                operations.push(Operation::new("n", vec![]));
            }
            operations.push(Operation::new("EMC", vec![]));
            continue;
        };
        if span.glyphs.is_empty() {
            operations.push(Operation::new("EMC", vec![]));
            continue;
        }
        let node = tree.node_by_id(&span.svg_id).ok_or_else(|| Error::Invalid(format!("PDF text group missing: {} ({})", span.svg_id, span.element_id)))?;
        let transform = node.abs_transform();
        for chunk in span.glyphs.chunks(255) {
            let mut cmap = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def /CMapName /AISlideUnicode def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
            let mut widths = Vec::new();
            for batch in chunk.chunks(100).enumerate() {
                cmap.push_str(&format!("{} beginbfchar\n", batch.1.len()));
                for (offset, glyph) in batch.1.iter().enumerate() {
                    let code = batch.0 * 100 + offset + 1;
                    // A tab is a wide space here: a control character is not text to a reader of the PDF.
                    let unicode = glyph.text.replace('\t', " ").encode_utf16().map(|unit| format!("{unit:04X}")).collect::<String>();
                    cmap.push_str(&format!("<{code:04X}> <{unicode}>\n"));
                    let advance = (glyph.width / glyph.size * 1000.0) as f32;
                    widths.push(Object::Real(advance));
                }
                cmap.push_str("endbfchar\n");
            }
            cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end\n");
            let unicode_id = document.add_object(Stream::new(dictionary! {}, cmap.into_bytes()));
            let descriptor = document.add_object(dictionary! {
                "Type"=>"FontDescriptor", "FontName"=>"AISlideSemantic", "Flags"=>4,
                "FontBBox"=>vec![0.into(), (-250).into(), 2000.into(), 1000.into()],
                "ItalicAngle"=>0, "Ascent"=>1000, "Descent"=>-250, "CapHeight"=>750, "StemV"=>80,
            });
            let descendant = document.add_object(dictionary! {
                "Type"=>"Font", "Subtype"=>"CIDFontType2", "BaseFont"=>"AISlideSemantic",
                "CIDSystemInfo"=>dictionary! {"Registry"=>Object::string_literal("Adobe"), "Ordering"=>Object::string_literal("Identity"), "Supplement"=>0},
                "FontDescriptor"=>descriptor, "CIDToGIDMap"=>"Identity", "DW"=>1000,
                "W"=>vec![Object::Integer(1), Object::Array(widths)],
            });
            let font_id = document.add_object(dictionary! {
                "Type"=>"Font", "Subtype"=>"Type0", "BaseFont"=>"AISlideSemantic",
                "Encoding"=>"Identity-H", "DescendantFonts"=>vec![Object::Reference(descendant)], "ToUnicode"=>unicode_id,
            });
            let name = format!("ASem{}", fonts.len());
            fonts.set(name.clone(), font_id);
            operations.push(Operation::new("BT", vec![]));
            operations.push(Operation::new("Tr", vec![3.into()]));
            for (index, glyph) in chunk.iter().enumerate() {
                let mut point = svg2pdf::usvg::tiny_skia_path::Point::from_xy(glyph.origin[0] as f32, glyph.origin[1] as f32);
                transform.map_point(&mut point);
                operations.push(Operation::new("Tf", vec![Object::Name(name.as_bytes().to_vec()), (glyph.size * 0.75).into()]));
                operations.push(Operation::new("Tm", vec![transform.sx.into(), (-transform.ky).into(), (-transform.kx).into(), transform.sy.into(), (point.x as f64 * 0.75).into(), ((height - point.y as f64) * 0.75).into()]));
                operations.push(Operation::new("Tj", vec![Object::String(((index + 1) as u16).to_be_bytes().to_vec(), StringFormat::Hexadecimal)]));
            }
            operations.push(Operation::new("ET", vec![]));
        }
        operations.push(Operation::new("EMC", vec![]));
    }
    operations.push(Operation::new("Q", vec![]));
    let resources = document.get_object(page_id).and_then(Object::as_dict).and_then(|page| page.get(b"Resources")).map_err(failure)?.clone();
    let mut resources = match resources { Object::Reference(id) => document.get_object(id).and_then(Object::as_dict).map_err(failure)?.clone(), Object::Dictionary(value) => value, _ => return Err(Error::Invalid("PDF resources dictionary".into())) };
    resources.set("Font", fonts);
    document.get_object_mut(page_id).and_then(Object::as_dict_mut).map_err(failure)?.set("Resources", resources);
    let original = document.get_object(page_id).and_then(Object::as_dict).and_then(|page| page.get(b"Contents")).map_err(failure)?.clone();
    let prefix = document.add_object(Stream::new(dictionary! {}, b"q\n/Artifact BMC\n".to_vec()));
    let suffix = document.add_object(Stream::new(dictionary! {}, b"EMC\nQ\n".to_vec()));
    let mut streams = vec![Object::Reference(prefix)];
    match original { Object::Array(items) => streams.extend(items), item => streams.push(item) }
    streams.push(Object::Reference(suffix));
    document.get_object_mut(page_id).and_then(Object::as_dict_mut).map_err(failure)?.set("Contents", streams);
    let bytes = Content { operations }.encode().map_err(failure)?;
    document.add_page_contents(page_id, bytes).map_err(failure)?;
    Ok(parents)
}

/// A drawn effect as a PNG of at most `limit` bytes.
fn encode_effect(pixels: &[u8], width: u32, height: u32, limit: usize) -> Result<Vec<u8>> {
    let mut output = BoundedBytes::new(limit);
    let encoded = image::codecs::png::PngEncoder::new(&mut output).write_image(pixels, width, height, ExtendedColorType::Rgba8);
    match output.check_encoding(encoded, "PDF effect encoding") {
        Ok(()) => Ok(output.bytes),
        Err(StaticExportError::OutputBudget) => Err(Error::Limit("PDF effect encoding: static export output byte limit".into())),
        Err(StaticExportError::Other(error)) => Err(error),
    }
}

fn pdf_effects(svg: &str) -> Result<(String, usize)> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let parsed = roxmltree::Document::parse(svg)?;
    let effects: Vec<_> = parsed.root_element().children().filter(|node| node.is_element()
        && node.descendants().any(|child| child.attribute("filter").is_some())).collect();
    if effects.is_empty() { return Ok((svg.into(), 0)); }
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())
        .map_err(|error| Error::Invalid(format!("internal effect SVG: {error}")))?;
    let mut bytes = 0u64;
    let mut prepared = Vec::new();
    for element in &effects {
        let node = element.attribute("id").and_then(|id| tree.node_by_id(id))
            .ok_or_else(|| Error::Unsupported("generated effect object could not be resolved".into()))?;
        let bounds = node.abs_layer_bounding_box().ok_or_else(|| Error::Unsupported("effect object has no renderable bounds".into()))?;
        let width = (bounds.width() * 2.0).ceil() as u32;
        let height = (bounds.height() * 2.0).ceil() as u32;
        bytes = bytes.saturating_add(u64::from(width) * u64::from(height) * 4 * 8);
        if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION || bytes > 32 * 1024 * 1024 {
            return Err(Error::Limit("PDF effect raster working budget".into()));
        }
        prepared.push((element.range(), node, bounds, width, height));
    }
    let mut replacements = Vec::new();
    let mut encoded_bytes = 0;
    for (range, node, bounds, width, height) in prepared {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).ok_or_else(|| Error::Limit("PDF effect allocation".into()))?;
        resvg::render_node(node, resvg::tiny_skia::Transform::from_scale(2.0, 2.0), &mut pixmap.as_mut())
            .ok_or_else(|| Error::Unsupported("PDF effect rendering failed".into()))?;
        let pixels: Vec<u8> = pixmap.pixels().iter().flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        }).collect();
        let encoded = encode_effect(&pixels, width, height, MAX_SVG_BYTES.saturating_sub(encoded_bytes) / 2)?;
        let image = format!("<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" xlink:href=\"data:image/png;base64,{}\"/>", bounds.x(), bounds.y(), width as f32 / 2.0, height as f32 / 2.0, STANDARD.encode(encoded));
        encoded_bytes += image.len();
        if encoded_bytes + svg.len() > MAX_SVG_BYTES { return Err(Error::Limit("PDF effect SVG byte budget".into())); }
        replacements.push((range, image));
    }
    let mut result = String::with_capacity(svg.len() + encoded_bytes);
    let mut cursor = 0;
    for (range, image) in replacements {
        result.push_str(&svg[cursor..range.start]);
        result.push_str(&image);
        cursor = range.end;
    }
    result.push_str(&svg[cursor..]);
    Ok((result, effects.len()))
}

#[cfg(test)]
mod preview_cache_tests {
    use super::*;

    std::thread_local! {
        pub(super) static SCENE_RENDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn document() -> crate::document::Document {
        let deck: Deck = serde_json::from_value(serde_json::json!({
            "version": 1, "title": "Preview cache", "width": 320, "height": 320,
            "slides": [{"id": "page", "title": "Pixels", "background": "FFFFFF", "notes": "",
                "elements": [{"type": "rect", "id": "red", "x": 20, "y": 30,
                    "width": 80, "height": 60, "fill": "FF0000"},
                    {"type": "text", "id": "cut", "x": 140, "y": 30, "width": 40, "height": 20,
                    "text": "Too large", "font_size": 24, "color": "000000", "bold": false}]}]
        })).unwrap();
        crate::document::create("preview-cache".into(), deck, vec![], vec![], None).unwrap()
    }

    #[test]
    fn preview_shrink_reuses_scene() {
        let document = document();
        let reference = export_static(&document.deck, &ExportOptions { scale: 0.75, ..Default::default() }).unwrap();
        let options = PreviewOptions {
            max_dimension: 320, max_output_bytes: reference.artifacts[0].bytes.len(), ..Default::default()
        };
        SCENE_RENDERS.with(|count| count.set(0));
        let preview = preview_presentation(&document, &options).unwrap();
        assert_eq!(preview.actual_max_dimension, 240);
        let renders = SCENE_RENDERS.with(std::cell::Cell::get);
        assert_eq!(renders, 1, "successful shrink must not regenerate the same page SVG");
        assert_eq!(preview.warnings.iter().filter(|warning| warning.code == "TEXT_OVERFLOW").count(), 1);
        preview_presentation(&document, &options).unwrap();
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 2, "cache must not survive a request");
        eprintln!("PREVIEW_CACHE_METRIC successful_shrink_attempts=2 scene_generations={renders} requests=2 total_scene_generations=2");
    }

    #[test]
    fn preview_cache_capacity_accounts_allocations_and_falls_back() {
        let mut document = document();
        let mut second = document.deck.slides[0].clone();
        second.id = "second".into();
        document.deck.slides.push(second);
        let options = ExportOptions::default();
        let scene = render_preview_scene(&document.deck, 0, &options).unwrap();
        let bytes = scene.allocated_bytes();
        assert!(bytes > scene.svg.capacity());
        let mut cache = PreviewSceneCache::new(&PreviewOptions::default());
        let edge = PreviewOptions::default().max_dimension as usize + 1;
        assert!(cache.limit + std::mem::size_of::<PreviewSceneCache>() + 64 * 1024 * 1024 + edge * edge * 4 * 3 <= MAX_RENDER_BYTES);
        assert_eq!(PreviewSceneCache::new(&PreviewOptions { max_dimension: 1600, ..Default::default() }).limit, MAX_PREVIEW_CACHE_BYTES);
        assert_eq!(PreviewSceneCache::new(&PreviewOptions { overflow: PreviewOverflow::Error, ..Default::default() }).limit, 0);
        cache.limit = bytes - 1;
        SCENE_RENDERS.with(|count| count.set(0));
        for scale in [1.0, 0.75] {
            assert!(matches!(cache.scene(&document.deck, 0, &ExportOptions { scale, ..options.clone() }).unwrap(), PreviewSceneRef::Uncached(_)));
        }
        assert_eq!(cache.allocated_bytes, 0);
        assert!(cache.entries.iter().all(Option::is_none));
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 2);
        cache.limit = bytes;
        let pointer = cache.scene(&document.deck, 0, &options).unwrap().as_ref().svg.as_ptr();
        assert_eq!(cache.allocated_bytes, bytes);
        let smaller = ExportOptions { scale: 0.75, ..options.clone() };
        assert_eq!(cache.scene(&document.deck, 0, &smaller).unwrap().as_ref().svg.as_ptr(), pointer);
        for _ in 0..2 {
            assert!(matches!(cache.scene(&document.deck, 1, &smaller).unwrap(), PreviewSceneRef::Uncached(_)));
            assert_eq!(cache.allocated_bytes, bytes);
        }
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 5);
        assert_eq!(cache.entries.iter().flatten().map(|entry| entry.scene.allocated_bytes()).sum::<usize>(), bytes);
        eprintln!("PREVIEW_CACHE_METRIC retained_bytes={bytes} limit_bytes={} overflow_pages_retained=0", cache.limit);
    }

    #[test]
    fn preview_cache_full_keeps_fallback_bytes_and_strict_stops_once() {
        let document = document();
        let reference = export_static(&document.deck, &ExportOptions { scale: 0.75, ..Default::default() }).unwrap();
        let options = PreviewOptions { max_dimension: 320, max_output_bytes: reference.artifacts[0].bytes.len(), ..Default::default() };
        let mut cache = PreviewSceneCache::new(&options);
        cache.limit = 0;
        SCENE_RENDERS.with(|count| count.set(0));
        assert!(matches!(preview_attempt(&document, &options, &[0], 320, &mut cache), Err(StaticExportError::OutputBudget)));
        let uncached = preview_attempt(&document, &options, &[0], 240, &mut cache).ok().unwrap();
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 2);
        assert_eq!(cache.allocated_bytes, 0);
        let cached = preview_presentation(&document, &options).unwrap();
        assert_eq!(serde_json::to_value(uncached).unwrap(), serde_json::to_value(cached).unwrap());
        SCENE_RENDERS.with(|count| count.set(0));
        let error = preview_presentation(&document, &PreviewOptions { overflow: PreviewOverflow::Error, ..options.clone() }).unwrap_err();
        assert!(matches!(error, Error::Limit(_)) && error.to_string().contains("1 attempt"));
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 1);
        SCENE_RENDERS.with(|count| count.set(0));
        let error = preview_presentation(&document, &PreviewOptions { max_output_bytes: 1, ..options }).unwrap_err();
        assert!(matches!(error, Error::Limit(_)) && error.to_string().contains("3 attempt"));
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 1);
    }

    #[test]
    fn preview_cache_does_not_bypass_scale_checks_or_retry_render_errors() {
        let mut source = document().deck;
        source.slides[0].elements = vec![serde_json::from_value(serde_json::json!({
            "type": "rect", "id": "effect", "x": 0, "y": 0, "width": 300, "height": 300, "fill": "FF0000",
            "visual": {"shadow": {"color": "000000", "opacity": 0.5, "blur": 100, "distance": 200, "angle": 45}}
        })).unwrap()];
        let document = crate::document::create("preview-filter".into(), source, vec![], vec![], None).unwrap();
        let options = PreviewOptions { max_dimension: 320, max_output_bytes: 1, ..Default::default() };
        let mut cache = PreviewSceneCache::new(&options);
        assert!(cache.scene(&document.deck, 0, &ExportOptions { scale: 0.75, ..Default::default() }).is_ok());
        assert!(matches!(export_static(&document.deck, &ExportOptions::default()), Err(Error::Limit(message)) if message.contains("filter working budget")));
        for scale in [1.0, 1.25, 1.0] {
            let scene = cache.scene(&document.deck, 0, &ExportOptions { scale, ..Default::default() }).unwrap();
            assert!(matches!(scene, PreviewSceneRef::Uncached(_)));
            assert!(scene.as_ref().effects_omitted);
            assert!(scene.as_ref().warnings.iter().any(|warning| warning.code == "EFFECT_APPROXIMATION" && warning.message.contains(&format!("scale={scale}"))));
            assert!(!scene.as_ref().svg.contains("<filter"));
        }
        let smaller = cache.scene(&document.deck, 0, &ExportOptions { scale: 0.5, ..Default::default() }).unwrap();
        assert!(matches!(smaller, PreviewSceneRef::Cached(_)));
        assert!(!smaller.as_ref().effects_omitted);
        assert!(smaller.as_ref().svg.contains("<filter"));
        SCENE_RENDERS.with(|count| count.set(0));
        let error = preview_presentation(&document, &options).unwrap_err();
        assert!(matches!(error, Error::Limit(message) if message.contains("3 attempt")));
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 2, "omitted scene must be regenerated at the smaller scale before reuse");
        assert_eq!(cache.entries.iter().flatten().count(), 1, "omitted scenes must not be cached");
        SCENE_RENDERS.with(|count| count.set(0));
        let opaque = cache.scene(&document.deck, 0, &ExportOptions { scale: 0.5, ..Default::default() }).unwrap().as_ref().svg.clone();
        let transparent = cache.scene(&document.deck, 0, &ExportOptions { scale: 0.5, transparent: true, ..Default::default() }).unwrap();
        assert_ne!(opaque, transparent.as_ref().svg);
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 1);
        let mut source = document.deck.clone();
        source.slides[0].elements.push(serde_json::from_value(serde_json::json!({"type":"chart","id":"unsupported","x":10,"y":10,"width":150,"height":110,"kind":"column","categories":["A"],"series":[{"name":"S","values":[1.0],"color":"2563EB"}]})).unwrap());
        let document = crate::document::create("preview-unsupported".into(), source, vec![], vec![], None).unwrap();
        SCENE_RENDERS.with(|count| count.set(0));
        assert!(matches!(preview_presentation(&document, &options), Err(Error::Unsupported(message)) if message.contains("chart unsupported: static chart")));
        assert_eq!(SCENE_RENDERS.with(std::cell::Cell::get), 1, "non-effect errors must not trigger shrink retries");
    }

    #[test]
    fn issue16_omission_preserves_all_non_effect_svg_and_pdf_warning_denial() {
        let mut source = document().deck;
        source.width = 1280;
        source.height = 720;
        source.slides[0].elements = vec![serde_json::from_value(serde_json::json!({
            "type":"group","id":"effects","x":40,"y":40,"width":640,"height":390,"view_width":640,"view_height":390,
            "visual":{"rotation":10,"flip_h":true,"soft_edge":60,
                "shadow":{"color":"000000","opacity":0.4,"blur":40,"distance":30,"angle":45},
                "glow":{"color":"0000FF","opacity":0.3,"radius":40},
                "reflection":{"blur":20,"distance":10,"start_opacity":0.5,"end_opacity":0,"end_position":1}},
            "children":[{"type":"rect","id":"gradient","x":0,"y":0,"width":600,"height":300,"fill":"FF0000",
                "visual":{"soft_edge":30,"gradient":{"kind":"linear","angle":45,
                    "stops":[{"offset":0,"color":"FF0000","opacity":1},{"offset":1,"color":"00FF00","opacity":0.5}]}}},
                {"type":"text","id":"label","x":20,"y":20,"width":400,"height":80,
                    "text":"Unchanged content","font_size":24,"color":"000000","bold":true},
                {"type":"rect","id":"opacity","x":20,"y":100,"width":80,"height":80,"fill":"0000FF","visual":{"opacity":0.7}}]
        })).unwrap()];
        validate_deck(&source).unwrap();
        let original = serde_json::to_value(&source).unwrap();
        let mut clean = original.clone();
        for path in ["/slides/0/elements/0/visual", "/slides/0/elements/0/children/0/visual"] {
            let style = clean.pointer_mut(path).unwrap().as_object_mut().unwrap();
            for effect in ["shadow", "glow", "soft_edge", "reflection"] { style.remove(effect); }
        }
        let clean = serde_json::from_value(clean).unwrap();
        let rendered = render::render_preview_at_scale(&source, 0, true, 1.0).unwrap();
        assert!(rendered.effects_omitted);
        assert_eq!(rendered.svg, render::render_slide_svg(&clean, 0, true).unwrap().svg);
        assert_eq!(rendered.warnings.iter().filter(|warning| warning.code == "EFFECT_APPROXIMATION").count(), 1);
        assert!(matches!(export_delivery_static(&source, &ExportOptions { format: ExportFormat::Pdf, deny_warnings: true, ..Default::default() }), Err(Error::Unsupported(message)) if message.contains("render warnings")));
        assert_eq!(serde_json::to_value(&source).unwrap(), original);
    }

    #[test]
    fn issue16_approximation_retains_image_and_expanded_node_limits() {
        use base64::Engine;
        let mut source = document().deck;
        let picture = image::RgbaImage::from_pixel(2048, 2048, image::Rgba([255, 0, 0, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        source.slides[0].elements = (0..3).map(|index| serde_json::from_value(serde_json::json!({
            "type":"picture","id":format!("picture-{index}"),"x":0,"y":0,"width":300,"height":300,
            "base64":base64::engine::general_purpose::STANDARD.encode(bytes.get_ref()),"mime_type":"image/png","alt":"Synthetic",
            "visual":{"soft_edge":100}
        })).unwrap()).collect();
        assert!(matches!(render::render_preview_at_scale(&source, 0, false, 1.0), Err(Error::Limit(message)) if message.contains("decoded-image budget")));
        source.slides[0].elements.truncate(1);
        if let Element::Picture { svg, .. } = &mut source.slides[0].elements[0] {
            *svg = Some(base64::engine::general_purpose::STANDARD.encode("<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'><image href='https://example.invalid/private'/></svg>"));
        }
        assert!(matches!(render::render_preview_at_scale(&source, 0, false, 4.0), Err(Error::Unsupported(message)) if message.contains("SVG") || message.contains("external")));
        if let Element::Picture { base64, .. } = &mut source.slides[0].elements[0] { *base64 = "invalid".into(); }
        assert!(render::render_preview_at_scale(&source, 0, false, 4.0).is_err());
        let mut children = (0..128).map(|index| serde_json::json!({"type":"rect","id":format!("leaf-{index}"),"x":0,"y":0,"width":1,"height":1,"fill":"FF0000"})).collect::<Vec<_>>();
        for depth in 0..7 {
            children = vec![serde_json::json!({"type":"group","id":format!("level-{depth}"),"x":0,"y":0,"width":1,"height":1,"view_width":1,"view_height":1,
                "visual":{"reflection":{"blur":0,"distance":0,"start_opacity":1,"end_opacity":0,"end_position":1}},"children":children})];
        }
        source.slides[0].elements = serde_json::from_value(serde_json::json!(children)).unwrap();
        assert!(matches!(render::render_preview_at_scale(&source, 0, false, 1.0), Err(Error::Limit(message)) if message.contains("8192 objects") && message.contains("leaf-") && message.contains("slide page")));
    }
}

#[cfg(test)]
mod draw_tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    use std::sync::atomic::Ordering;

    /// Seven pages: a part, a chart with text, a picture, a picture made from an SVG with text, a shape with a shadow, a table with a
    /// polygon, and text alone.
    fn drawn_document() -> crate::document::Document {
        let request = |value: Value| crate::protocol::execute_request(value).unwrap();
        let mut deck = serde_json::to_value(crate::editing::create_plain("drawn".into(), "Drawn pages".into()).unwrap().deck).unwrap();
        let mut state = 7u32;
        let noise = image::RgbaImage::from_fn(96, 64, |_, _| {
            let mut channel = || { state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (state >> 24) as u8 };
            image::Rgba([channel(), channel(), channel(), 255])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        noise.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let placed = |element: crate::model::Element, x: u32, y: u32, width: u32, height: u32| {
            let mut element = serde_json::to_value(element).unwrap();
            element["x"] = json!(x); element["y"] = json!(y); element["width"] = json!(width); element["height"] = json!(height);
            element
        };
        let picture = placed(crate::media::create_picture("picture", STANDARD.encode(png.into_inner()), "image/png", "Synthetic noise").unwrap(), 80, 160, 480, 320);
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="80"><rect width="240" height="80" fill="#e8f1f0"/><text x="12" y="52" font-family="sans-serif" font-size="32" fill="#0033aa">Synthetic</text></svg>"##;
        let vector = placed(crate::media::create_asset("vector", STANDARD.encode(svg), "image/svg+xml", "Synthetic label", 240.0).unwrap(), 80, 160, 720, 240);
        assert!(matches!(vector["svg"].as_str(), Some(svg) if !svg.is_empty()), "the SVG picture keeps its source");
        let text = |id: &str, text: &str, y: u32| json!({"type":"text","id":id,"x":80,"y":y,"width":1040,"height":90,"text":text,"font_size":32,"color":"202525","bold":false,"format":{}});
        let pages = vec![
            vec![text("part-title", "A part below", 40)],
            vec![text("chart-title", "Synthetic values by quarter", 40), json!({"type":"chart","id":"chart","x":80,"y":160,"width":900,"height":440,"kind":"column","categories":["Q1","Q2","Q3"],"series":[{"name":"Synthetic","values":[2,4,3],"color":"087F73"}],"options":{"legend":"top","data_labels":{"show_value":true}}})],
            vec![text("picture-title", "Synthetic picture", 40), picture],
            vec![text("vector-title", "Synthetic vector picture with text", 40), vector],
            vec![text("shadow-title", "合成した図形と影", 40), json!({"type":"shape","id":"shape","x":120,"y":200,"width":400,"height":200,"preset":"roundRect","fill":"087F73","stroke":"202525","stroke_width":3,"text":"Label","font_size":24,"color":"FFFFFF","bold":true,
                "format":{"alignment":"center","vertical":"middle"},"visual":{"shadow":{"color":"000000","opacity":0.3,"blur":4,"distance":2,"angle":45}}})],
            vec![json!({"type":"table","id":"table","x":80,"y":80,"width":800,"height":240,"rows":[["Header","Value"],["One","Two"],["Three","Four"]],"font_size":20}),
                json!({"type":"polygon","id":"polygon","x":900,"y":400,"width":200,"height":160,"points":[[0,0],[1,0],[0.5,1]],"fill":"087F73","stroke":"202525","stroke_width":2})],
            vec![text("words", "Text alone, long enough to wrap onto a second line of this wide frame when it is set large", 200)],
        ];
        let first = deck["slides"][0].clone();
        deck["slides"] = pages.into_iter().enumerate().map(|(index, elements)| {
            let mut slide = first.clone();
            slide["id"] = json!(format!("slide-{}", index + 1)); slide["title"] = json!(format!("Page {}", index + 1)); slide["elements"] = json!(elements);
            slide
        }).collect();
        let created = request(json!({"op":"new_document","id":"drawn","deck":deck}));
        let spec = json!({"version":1,"preset":"list-horizontal/balanced","title":"Synthetic steps","subtitle":"Synthetic example","data":{"kind":"items","items":[{"label":"Check"},{"label":"Act"}]}});
        let changed = request(json!({"op":"apply_operations","document":created,"expected_revision":0,"expected_hash":created["hash"],"operations":[{"op":"add_part","slide_id":"slide-1","id":"steps","spec":spec}]}));
        let document: crate::document::Document = serde_json::from_value(changed["document"].clone()).unwrap();
        assert!(document.deck.slides.len() == 7 && document.parts.len() == 1);
        document
    }

    /// Runs with drawing seeing this many processors.
    fn seeing<T>(processors: usize, run: impl FnOnce() -> T) -> T {
        DRAW_PROCESSORS.with(|seen| seen.set(Some(processors)));
        let result = run();
        DRAW_PROCESSORS.with(|seen| seen.set(None));
        result
    }

    /// Everything that a static export answers, with each artifact as its digest, or its error.
    fn exported(deck: &Deck, options: &ExportOptions) -> String {
        match export_static(deck, options) {
            Ok(export) => json!({"artifacts": export.artifacts.iter().map(|artifact| json!([format!("{:x}", Sha256::digest(&artifact.bytes)), artifact.bytes.len(), artifact.mime_type, artifact.page_indices, artifact.width, artifact.height])).collect::<Vec<_>>(),
                "warnings": export.warnings, "effects_omitted": export.effects_omitted, "office_parity_verified": export.office_parity_verified, "pdf_rasterized": export.pdf_rasterized}).to_string(),
            Err(error) => format!("error: {error:?}"),
        }
    }

    fn previewed(document: &crate::document::Document, options: &PreviewOptions) -> String {
        match preview_presentation(document, options) {
            Ok(preview) => serde_json::to_string(&preview).unwrap(),
            Err(error) => format!("error: {error:?}"),
        }
    }

    // The tests draw at half size: a debug build rasterises slowly.
    fn half() -> ExportOptions { ExportOptions { scale: 0.5, ..Default::default() } }

    /// Runs with drawing seeing four processors and answers as well how many pages were drawn at the same time, each time.
    fn drawn_together<T>(run: impl FnOnce() -> T) -> (T, Vec<usize>) {
        DRAWN_TOGETHER.with_borrow_mut(Vec::clear);
        let result = seeing(4, run);
        // The end of a PDF is a window without pages.
        (result, DRAWN_TOGETHER.with_borrow_mut(std::mem::take).into_iter().filter(|&pages| pages > 0).collect())
    }

    /// The seven pages with one more picture on some of them. It is small as a file and takes 16 MiB once it is decoded, so that two
    /// pages with it take exactly what the pages drawn at the same time may share.
    fn document_with_large_pictures(pages: &[usize]) -> crate::document::Document {
        let mut document = drawn_document();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2048, 2048, image::Rgba([8, 127, 115, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut picture = crate::media::create_picture("large", STANDARD.encode(png.into_inner()), "image/png", "Synthetic surface").unwrap();
        if let Element::Picture { x, y, width, height, .. } = &mut picture { (*x, *y, *width, *height) = (1000.0, 520.0, 120.0, 120.0); }
        for &page in pages { document.deck.slides[page].elements.push(picture.clone()); }
        document
    }

    fn sizes(deck: &Deck, options: &ExportOptions) -> Vec<usize> {
        seeing(1, || export_static(deck, options)).unwrap().artifacts.iter().map(|artifact| artifact.bytes.len()).collect()
    }

    #[test]
    fn an_image_that_lacks_only_its_end_is_over_the_limit() {
        // A PNG file ends in a chunk of twelve bytes. The encoder writes it when it is dropped and cannot report that it did not fit.
        let pixels = image::RgbaImage::from_pixel(8, 4, image::Rgba([8, 127, 115, 255]));
        for format in [PreviewFormat::Png, PreviewFormat::Jpeg] {
            let Ok(whole) = encode_preview_image(&pixels, format, usize::MAX) else { panic!("the image was not encoded") };
            assert!(matches!(encode_preview_image(&pixels, format, whole.len()), Ok(bytes) if bytes == whole), "{format:?} at its size");
            for short in 1..=13 {
                assert!(matches!(encode_preview_image(&pixels, format, whole.len() - short), Err(StaticExportError::OutputBudget)), "{format:?} {short} bytes short");
            }
        }
        // The picture of an effect in a PDF. The encoder reports a shortage of thirteen bytes itself, and the words are the same.
        let whole = encode_effect(&pixels, 8, 4, usize::MAX).unwrap();
        assert_eq!(encode_effect(&pixels, 8, 4, whole.len()).unwrap(), whole);
        for short in 1..=13 {
            let error = encode_effect(&pixels, 8, 4, whole.len() - short).unwrap_err().to_string();
            assert!(error.ends_with("PDF effect encoding: static export output byte limit"), "{short} bytes short: {error}");
        }
        let document = drawn_document();
        let small = ExportOptions { page_indices: Some(vec![6]), scale: 0.05, ..Default::default() };
        let size = sizes(&document.deck, &small)[0];
        assert!(exported(&document.deck, &ExportOptions { max_output_bytes: size, ..small.clone() }).starts_with("{\"artifacts\""));
        for short in [1, 12] {
            let answer = exported(&document.deck, &ExportOptions { max_output_bytes: size - short, ..small.clone() });
            assert!(answer.contains("static export output byte limit"), "{short} bytes short: {answer}");
        }
    }

    #[test]
    fn pages_drawn_at_the_same_time_are_the_bytes_of_pages_drawn_one_after_another() {
        let document = drawn_document();
        let deck = &document.deck;
        let one = seeing(1, || exported(deck, &half()));
        assert!(one.starts_with("{\"artifacts\"") && one.matches("image/png").count() == 7, "{one}");
        let sizes = sizes(deck, &half());
        let before = DRAWN_ON_THREADS.load(Ordering::Relaxed);
        assert_eq!(seeing(4, || exported(deck, &half())), one);
        // Seven pages in windows of four: three and two pages leave this thread.
        assert!(DRAWN_ON_THREADS.load(Ordering::Relaxed) >= before + 5, "pages were not drawn on threads of their own");
        assert_eq!(seeing(3, || exported(deck, &half())), one);

        let mut exports = vec![
            ("JPEG", ExportOptions { format: ExportFormat::Jpeg, jpeg_matte: [250, 250, 245], ..half() }, 4),
            ("transparent PNG at a quarter", ExportOptions { transparent: true, scale: 0.25, ..Default::default() }, 16),
            ("PNG of some pages out of order", ExportOptions { page_indices: Some(vec![6, 2, 3, 0, 4]), scale: 0.6, ..Default::default() }, 2),
            ("PNG with warnings refused", ExportOptions { deny_warnings: true, ..half() }, 4),
            ("PDF", ExportOptions { format: ExportFormat::Pdf, ..Default::default() }, 4),
        ];
        // The output limit ends the export at a page: where the page just fits, one byte before that, and well before.
        for pages in [1, 2, 5, 7] {
            let fitting: usize = sizes[..pages].iter().sum();
            for limit in [fitting, fitting - 1, fitting - sizes[pages - 1] / 2] { exports.push(("PNG up to a limit", ExportOptions { max_output_bytes: limit, ..half() }, 4)); }
        }
        for (name, options, processors) in &exports {
            assert_eq!(seeing(*processors, || exported(deck, options)), seeing(1, || exported(deck, options)), "{name} with {processors} processors, limit {}", options.max_output_bytes);
        }
        let limited = |limit: usize| seeing(4, || exported(deck, &ExportOptions { max_output_bytes: limit, ..half() }));
        assert_eq!(limited(sizes.iter().sum()), one);
        assert!(limited(sizes.iter().sum::<usize>() - 1).contains("static export output byte limit"));
        assert!(limited(sizes.iter().sum::<usize>() - sizes[6] / 2).contains("static export output byte limit"));
        assert!(limited(sizes[0] + sizes[1] / 2).contains("static export output byte limit"));

        let pages = |indices: Vec<usize>, max_dimension: u32, format: PreviewFormat, layout: PreviewLayout, max_output_bytes: usize, overflow: PreviewOverflow|
            PreviewOptions { page_indices: Some(indices), max_dimension, max_output_bytes, layout, format, overflow, preflight: false };
        let all = PreviewOptions::default().max_output_bytes;
        let drawn: usize = sizes.iter().sum();
        let previews = [
            ("PNG pages", pages(vec![0, 1, 2, 3, 4, 5, 6], 640, PreviewFormat::Png, PreviewLayout::Pages, 2 * 1024 * 1024, PreviewOverflow::Shrink)),
            ("JPEG pages", pages(vec![6, 5, 4, 3, 2, 1, 0], 480, PreviewFormat::Jpeg, PreviewLayout::Pages, all, PreviewOverflow::Shrink)),
            ("contact sheet", pages(vec![0, 1, 2, 3, 4, 5, 6], 640, PreviewFormat::Jpeg, PreviewLayout::ContactSheet, all, PreviewOverflow::Shrink)),
            ("PNG contact sheet", pages(vec![1, 2, 3, 4], 640, PreviewFormat::Png, PreviewLayout::ContactSheet, all, PreviewOverflow::Shrink)),
            ("pages that are shrunk to fit", pages(vec![0, 1, 2, 3, 4, 5, 6], 640, PreviewFormat::Png, PreviewLayout::Pages, drawn * 3 / 4, PreviewOverflow::Shrink)),
            ("pages that do not fit after shrinking", pages(vec![0, 1, 2, 3, 4, 5, 6], 640, PreviewFormat::Png, PreviewLayout::Pages, drawn / 8, PreviewOverflow::Shrink)),
            ("pages that do not fit", pages(vec![0, 1, 2, 3, 4, 5, 6], 640, PreviewFormat::Png, PreviewLayout::Pages, sizes[0] + sizes[1] / 2, PreviewOverflow::Error)),
        ];
        let mut answers = Vec::new();
        for (name, options) in &previews {
            let one = seeing(1, || previewed(&document, options));
            assert_eq!(seeing(4, || previewed(&document, options)), one, "{name}");
            answers.push(one);
        }
        assert!(answers[0].starts_with("{") && !answers[0].contains("PREVIEW_DOWNSCALED"), "{}", &answers[0][..answers[0].len().min(300)]);
        assert!(answers[4].contains("PREVIEW_DOWNSCALED"), "the shrinking case did not shrink: {}", &answers[4][..answers[4].len().min(300)]);
        assert!(answers[5].starts_with("error: Limit") && answers[5].contains("3 attempt"), "{}", answers[5]);
        assert!(answers[6].starts_with("error: Limit") && answers[6].contains("1 attempt"), "{}", answers[6]);
    }

    #[test]
    fn a_page_that_fails_is_reported_before_a_later_page_that_cannot_be_built_and_leaves_the_cache_as_it_was() {
        let mut document = drawn_document();
        let options = PreviewOptions { page_indices: Some((0..7).collect()), max_dimension: 640, max_output_bytes: 2 * 1024 * 1024, ..Default::default() };
        let previewed: Vec<usize> = seeing(1, || preview_presentation(&document, &options)).unwrap().images.iter().map(|image| image.byte_length).collect();
        assert_eq!(previewed.len(), 7);
        // The second page does not fit: one after another, the cache then keeps the first two drawings and has not built the third.
        let kept = |processors: usize, document: &crate::document::Document| seeing(processors, || {
            let limited = PreviewOptions { max_output_bytes: previewed[0] + previewed[1] / 2, ..options.clone() };
            let mut cache = PreviewSceneCache::new(&limited);
            preview_cache_tests::SCENE_RENDERS.with(|count| count.set(0));
            let failed = matches!(preview_attempt(document, &limited, &[0, 1, 2, 3, 4, 5, 6], 640, &mut cache), Err(StaticExportError::OutputBudget));
            let pages: Vec<_> = cache.entries.iter().map(|entry| entry.as_ref().map(|entry| entry.page_index)).collect();
            (failed, pages, cache.allocated_bytes, preview_cache_tests::SCENE_RENDERS.with(std::cell::Cell::get))
        });
        let (failed, pages, bytes, built) = kept(1, &document);
        assert!(failed && pages[..3] == [Some(0), Some(1), None] && built == 2, "{pages:?} {built}");
        let (failed, pages_together, bytes_together, built_together) = kept(4, &document);
        assert!(failed && pages_together == pages && bytes_together == bytes, "{pages_together:?} {bytes_together} {bytes}");
        assert_eq!(built_together, 4, "the window of four was built before its second page failed");

        // The fourth page cannot be built. A limit that the second page exceeds is still reported first, as it was one after another.
        let sizes = sizes(&document.deck, &half());
        document.deck.slides[3].elements.push(serde_json::from_value(json!({"type":"chart","id":"unsupported","x":10,"y":500,"width":150,"height":110,"kind":"column","categories":["A"],"series":[{"name":"S","values":[1.0],"color":"2563EB"}]})).unwrap());
        let deck = &document.deck;
        let unbuilt = seeing(1, || exported(deck, &half()));
        assert!(unbuilt.contains("chart unsupported: static chart"), "{unbuilt}");
        let small = ExportOptions { max_output_bytes: sizes[0] + sizes[1] / 2, ..half() };
        let limit = seeing(1, || exported(deck, &small));
        assert!(limit.contains("static export output byte limit"), "{limit}");
        let some = ExportOptions { page_indices: Some(vec![0, 1, 2]), ..half() };
        for processors in [2, 4] {
            assert_eq!(seeing(processors, || exported(deck, &half())), unbuilt);
            assert_eq!(seeing(processors, || exported(deck, &small)), limit);
            assert_eq!(seeing(processors, || exported(deck, &some)), seeing(1, || exported(deck, &some)));
        }
    }

    #[test]
    fn pages_drawn_at_the_same_time_share_what_one_page_may_have_of_pictures_and_effects() {
        let document = document_with_large_pictures(&[0, 1, 2]);
        let deck = &document.deck;
        for options in [half(), ExportOptions { format: ExportFormat::Jpeg, deny_warnings: true, ..half() }, ExportOptions { format: ExportFormat::Pdf, ..Default::default() }] {
            let one = seeing(1, || exported(deck, &options));
            let (together, windows) = drawn_together(|| exported(deck, &options));
            assert_eq!(together, one, "{:?}", options.format);
            // The third large picture has no room beside the first two. The pages after it hold little, so three of them join it.
            if !options.deny_warnings { assert_eq!(windows, [2, 4, 1], "{:?}", options.format); }
        }
        // Without the large pictures nothing keeps four pages apart.
        assert_eq!(drawn_together(|| exported(&drawn_document().deck, &half())).1, [4, 3]);

        // A shadow of 1024 x 624 pixels takes 19.5 MiB of layers at full size and a quarter of that at half size.
        let shadow: Element = serde_json::from_value(json!({"type":"rect","id":"large-shadow","x":100,"y":60,"width":1000,"height":600,"fill":"087F73",
            "visual":{"shadow":{"color":"000000","opacity":0.3,"blur":4,"distance":2,"angle":45}}})).unwrap();
        let mut deck = drawn_document().deck;
        for page in [4, 5, 6] { deck.slides[page].elements.push(shadow.clone()); }
        for (scale, expected) in [(1.0, vec![1, 1, 1]), (0.5, vec![3])] {
            let options = ExportOptions { page_indices: Some(vec![5, 4, 6]), scale, ..Default::default() };
            let one = seeing(1, || exported(&deck, &options));
            let (together, windows) = drawn_together(|| exported(&deck, &options));
            assert_eq!(together, one, "effects at {scale}");
            assert_eq!(windows, expected, "effects at {scale}");
        }

        // With a large picture as well, the fifth page takes more alone than the pages of a window share. It is drawn alone wherever it
        // stands: after pages that hold neither pictures nor effects, it would otherwise be drawn beside their rasters.
        let mut deck = document_with_large_pictures(&[4]).deck;
        deck.slides[4].elements.push(shadow);
        for (pages, expected) in [(vec![0, 5, 4, 6], vec![2, 1, 1]), (vec![0, 1, 5, 4], vec![3, 1]), (vec![4, 0, 5, 6], vec![1, 3])] {
            for format in [ExportFormat::Png, ExportFormat::Jpeg] {
                let options = ExportOptions { page_indices: Some(pages.clone()), format, ..Default::default() };
                let one = seeing(1, || exported(&deck, &options));
                assert!(one.starts_with("{\"artifacts\""), "{one}");
                let (together, windows) = drawn_together(|| exported(&deck, &options));
                assert_eq!(together, one, "{pages:?} {format:?}");
                assert_eq!(windows, expected, "{pages:?} {format:?}");
            }
        }
    }

    #[test]
    fn a_drawing_that_waits_for_room_is_not_kept_when_a_page_before_it_fails() {
        let document = document_with_large_pictures(&[0, 1, 2]);
        let attempt = |processors: usize, max_output_bytes: usize, kept: bool| seeing(processors, || {
            let options = PreviewOptions { max_dimension: 640, max_output_bytes, ..Default::default() };
            let mut cache = PreviewSceneCache::new(&options);
            if !kept { cache.limit = 0; }
            preview_cache_tests::SCENE_RENDERS.with(|count| count.set(0));
            let sizes = match preview_attempt(&document, &options, &[0, 1, 2, 3], 640, &mut cache) {
                Ok(preview) => Some(preview.images.iter().map(|image| image.byte_length).collect::<Vec<_>>()),
                Err(StaticExportError::OutputBudget) => None,
                Err(error) => panic!("{}", error.into_error()),
            };
            let pages: Vec<_> = cache.entries.iter().flatten().map(|entry| entry.page_index).collect();
            (sizes, pages, cache.allocated_bytes, preview_cache_tests::SCENE_RENDERS.with(std::cell::Cell::get))
        });
        let one = attempt(1, 2 * 1024 * 1024, true);
        assert_eq!(attempt(4, 2 * 1024 * 1024, true), one);
        let Some(sizes) = one.0 else { panic!("the pages do not fit") };
        assert_eq!((one.1, one.3), (vec![0, 1, 2, 3], 4), "every page is built once, also the one that waits");
        assert_eq!(attempt(4, 2 * 1024 * 1024, false), (Some(sizes.clone()), vec![], 0, 4), "nor is it built again when the cache has no place for it");
        // The second page does not fit. The third was built, had no room beside the first two, and is forgotten.
        let (none, pages, bytes, built) = attempt(1, sizes[0] + sizes[1] / 2, true);
        assert_eq!((none, pages, built), (None, vec![0, 1], 2));
        assert_eq!(attempt(4, sizes[0] + sizes[1] / 2, true), (None, vec![0, 1], bytes, 3));
    }

    #[test]
    fn pdf_pages_converted_at_the_same_time_are_the_bytes_of_pages_converted_one_after_another() {
        let mut document = drawn_document();
        // Shadows on five more pages, one of them the page with the picture. With the page that has one already, six of seven pages have
        // effects to rasterise, and no window takes more than two of them.
        for index in [0, 1, 2, 5, 6] {
            document.deck.slides[index].elements.push(serde_json::from_value(json!({"type":"rect","id":format!("shadow-{index}"),"x":900,"y":560,"width":200,"height":100,"fill":"087F73",
                "visual":{"shadow":{"color":"000000","opacity":0.3,"blur":4,"distance":2,"angle":45}}})).unwrap());
        }
        let deck = &document.deck;
        let pdf = ExportOptions { format: ExportFormat::Pdf, ..Default::default() };
        let one = seeing(1, || exported(deck, &pdf));
        assert!(one.contains("application/pdf") && one.matches("PDF_EFFECT_RASTERIZED").count() == 6, "{one}");
        assert_eq!(seeing(1, || exported(deck, &pdf)), one, "the pages of this deck are not the same bytes twice even one after another");
        let before = DRAWN_ON_THREADS.load(Ordering::Relaxed);
        assert_eq!(seeing(4, || exported(deck, &pdf)), one);
        assert!(DRAWN_ON_THREADS.load(Ordering::Relaxed) >= before + 3, "pages were not converted on threads of their own");
        let size = seeing(1, || export_static(deck, &pdf)).unwrap().artifacts[0].bytes.len();
        let cases = [
            ("two at a time", pdf.clone(), 2),
            ("three at a time", pdf.clone(), 3),
            ("some pages out of order", ExportOptions { page_indices: Some(vec![6, 2, 3, 0, 4, 5]), transparent: true, ..pdf.clone() }, 4),
            ("warnings refused", ExportOptions { deny_warnings: true, ..pdf.clone() }, 4),
            ("a limit that the document just fits", ExportOptions { max_output_bytes: size, ..pdf.clone() }, 4),
            ("a limit one byte short", ExportOptions { max_output_bytes: size - 1, ..pdf.clone() }, 4),
            ("a limit that the pages exceed half way", ExportOptions { max_output_bytes: size / 2, ..pdf.clone() }, 4),
            ("a limit that the first pages exceed", ExportOptions { max_output_bytes: size / 6, ..pdf.clone() }, 4),
        ];
        let mut answers = Vec::new();
        for (name, options, processors) in &cases {
            let one = seeing(1, || exported(deck, options));
            assert_eq!(seeing(*processors, || exported(deck, options)), one, "{name}");
            answers.push(one);
        }
        assert!(answers[4].contains("application/pdf") && answers[5].starts_with("error: Limit") && answers[6].contains("PDF intermediate output byte cap"), "{} {}", answers[5], answers[6]);

        // The fourth page cannot be built: a limit that an earlier page exceeds is still reported first, and without one the fourth page is.
        let mut unbuildable = document.deck.clone();
        unbuildable.slides[3].elements.push(serde_json::from_value(json!({"type":"chart","id":"unsupported","x":10,"y":500,"width":150,"height":110,"kind":"column","categories":["A"],"series":[{"name":"S","values":[1.0],"color":"2563EB"}]})).unwrap());
        let unbuilt = seeing(1, || exported(&unbuildable, &pdf));
        assert!(unbuilt.contains("chart unsupported: static chart"), "{unbuilt}");
        let small = ExportOptions { max_output_bytes: size / 6, ..pdf.clone() };
        let limit = seeing(1, || exported(&unbuildable, &small));
        assert!(limit.contains("PDF intermediate output byte cap"), "{limit}");
        for processors in [2, 4] {
            assert_eq!(seeing(processors, || exported(&unbuildable, &pdf)), unbuilt);
            assert_eq!(seeing(processors, || exported(&unbuildable, &small)), limit);
        }
    }

    #[test]
    fn a_pdf_page_with_several_images_is_the_same_bytes_every_time() {
        let mut document = drawn_document();
        let picture = serde_json::to_value(&document.deck.slides[2].elements[1]).unwrap();
        let mut pixels = image::load_from_memory(&STANDARD.decode(picture["base64"].as_str().unwrap()).unwrap()).unwrap().to_rgba8();
        for index in 0..5u8 {
            let mut copy = picture.clone();
            // Each has pixels of its own, because the same picture is in the file once.
            pixels.put_pixel(0, 0, image::Rgba([index, index, index, 255]));
            let mut png = std::io::Cursor::new(Vec::new());
            pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
            copy["base64"] = json!(STANDARD.encode(png.into_inner()));
            copy["id"] = json!(format!("copy-{index}")); copy["x"] = json!(600 + u32::from(index) * 90); copy["y"] = json!(200); copy["width"] = json!(80); copy["height"] = json!(60);
            document.deck.slides[2].elements.push(serde_json::from_value(copy).unwrap());
        }
        let page = ExportOptions { format: ExportFormat::Pdf, page_indices: Some(vec![2]), ..Default::default() };
        let bytes = export_static(&document.deck, &page).unwrap().artifacts.remove(0).bytes;
        // Six images come out of a hash map in the same order once in 720 times.
        for _ in 0..3 { assert!(export_static(&document.deck, &page).unwrap().artifacts[0].bytes == bytes, "the page is other bytes the next time"); }
        let pdf = lopdf::Document::load_mem(&bytes).unwrap();
        let images = pdf.objects.values().filter(|object| object.as_stream().and_then(|stream| stream.dict.get(b"Subtype")).and_then(lopdf::Object::as_name).is_ok_and(|name| name == b"Image")).count();
        assert!(images >= 6, "{images} images");
    }

    #[test]
    fn as_many_pages_are_drawn_together_as_have_room_for_their_rasters() {
        let threads = |processors: usize, width: u32, height: u32, kept: usize| seeing(processors, || draw_threads(width, height, kept));
        assert_eq!(threads(1, 1280, 720, 0), 1);
        assert_eq!(threads(2, 1280, 720, 0), 2);
        assert_eq!(threads(16, 1280, 720, 0), 4);
        assert_eq!(threads(16, 1280, 720, MAX_PREVIEW_CACHE_BYTES), 4);
        // Three rasters of 1600 x 900 are 16.5 MiB: three such pages fit in 64 MiB, two beside a full preview cache.
        assert_eq!(threads(16, 1600, 900, 0), 3);
        assert_eq!(threads(16, 1600, 900, MAX_PREVIEW_CACHE_BYTES), 2);
        // The largest raster that `preflight` lets through still gets its one thread.
        assert_eq!(threads(16, 2364, 2364, 0), 1);
        assert_eq!(threads(16, 8192, 8192, MAX_PREVIEW_CACHE_BYTES), 1);
        for (width, height, kept) in [(1280u32, 720u32, 0usize), (1600, 900, MAX_PREVIEW_CACHE_BYTES), (1920, 1080, 0), (640, 360, MAX_PREVIEW_CACHE_BYTES)] {
            let together = threads(16, width, height, kept);
            assert!(together == 1 || together * width as usize * height as usize * 4 * 3 + kept + 64 * 1024 * 1024 <= MAX_RENDER_BYTES, "{width} {height} {kept}");
        }
    }
}
