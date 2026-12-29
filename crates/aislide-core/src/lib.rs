#![forbid(unsafe_code)]

pub mod package;
mod package_use;
mod former_content;
pub mod limits;
pub mod ids;
pub mod preflight;
pub mod model;
pub mod fonts;
pub mod text_ops;
pub mod proofing;
pub mod rich_text;
mod paragraph_lines;
mod tabs;
pub mod fields;
pub mod comments;
pub mod review;
mod contrast;
pub mod table_format;
pub mod report;
mod report_design;
mod report_merge;
mod report_names;
mod report_pictures;
mod report_record;
mod report_reviews;
mod report_sources;
mod report_titles;
mod report_update;
mod receipt_media;
pub mod pptx;
pub mod protocol;
pub mod generation;
pub mod text_assist;
mod charts;
mod chart_extended;
mod chart_kind;
mod chart_style;
pub mod media;
pub mod photos;
pub mod visual;
pub mod vector;
pub mod geometry_ops;
pub mod image_edit;
pub mod segmentation;
pub mod graphics;
pub mod graphs;
pub mod architecture_icons;
pub mod sources;
pub mod references;
pub mod data_report;
pub mod document;
pub mod recovery;
pub mod editing;
pub mod setup;
pub mod authoring_ops;
pub mod authoring_batch;
pub mod composition;
pub mod recipes;
mod recipe_figures;
mod composition_blocks;
mod composition_cards;
mod composition_fit;
mod composition_pattern;
mod composition_rhythm;
mod composition_stage;
mod stage_picture;
mod composition_table;
mod balanced_lines;
pub mod layout_patterns;
pub mod design_tokens;
pub mod selection;
mod canonical;
pub mod layout;
pub mod authoring_preflight;
pub mod slide_revision;
pub mod slide_import;
pub mod delivery;
pub mod render;
pub mod export_static;
pub mod extraction;
pub mod publication;
pub mod design;
pub mod theme_fonts;
pub mod canvas;
mod scaling;
pub mod templates;
pub mod master_import;
pub mod design_presets;
mod restage;
mod line_ends;
mod notices;
mod preset_stages;
pub mod objects;
mod preset_shapes;
pub mod parts;
pub mod interactive;
pub mod guided;
pub mod proposal;
mod native;
mod reading;
mod native_color;
mod kept_look;
mod shape_style;
mod native_look;
mod preset_path;
mod environment;
mod autofit;
mod native_text;
mod text_origins;
mod table_origins;
mod text_styles;
mod native_projection;
mod origin_cache;
pub mod timing;
mod native_save;
mod xml_meaning;
mod native_slides;
mod native_design;
mod template_effects;
mod composition_mix;
mod provenance;
pub use protocol::execute_request;

pub const GIT_COMMIT: &str = env!("AISLIDE_GIT_COMMIT");

#[derive(Debug, thiserror::Error)]
pub enum Error {
	#[error("Invalid input: {0}")]
	Invalid(String),
	#[error("Unsupported: {0}")]
	Unsupported(String),
	#[error("Resource limit exceeded: {0}")]
	Limit(String),
	#[error("Conflict: {0}")]
	Conflict(String),
	#[error("Generation: {0}")]
	Generation(String),
	#[error("Generation: {0}")]
	ModelOutput(String),
	#[error("Archive: {0}")]
	Zip(#[from] zip::result::ZipError),
	#[error("I/O: {0}")]
	Io(#[from] std::io::Error),
	#[error("XML: {0}")]
	Xml(#[from] roxmltree::Error),
	#[error("JSON: {0}")]
	Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn deserialize_present<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where D: serde::Deserializer<'de>, T: serde::Deserialize<'de> {
    T::deserialize(deserializer).map(Some)
}