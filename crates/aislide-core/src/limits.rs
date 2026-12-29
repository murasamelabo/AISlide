use serde::{Deserialize, Serialize};

pub const MIB: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CapacityProfile {
    Legacy,
    Standard,
    #[default]
    Large,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct CapacityLimits {
    pub slides: usize,
    pub elements_per_slide: usize,
    pub elements_total: usize,
    pub group_depth: usize,
    pub document_bytes: usize,
    pub request_bytes: usize,
    pub archive_bytes: usize,
    pub image_encoded_bytes: usize,
    pub unique_images: usize,
    pub raster_work_bytes: usize,
    pub json_nodes: usize,
    pub json_depth: usize,
}

pub const LEGACY: CapacityLimits = CapacityLimits {
    slides: 32, elements_per_slide: 256, elements_total: 2048, group_depth: 8,
    document_bytes: 2 * MIB, request_bytes: 4 * MIB, archive_bytes: 3 * MIB - 1024,
    image_encoded_bytes: 3 * MIB, unique_images: 128, raster_work_bytes: 64 * MIB, json_nodes: 250_000, json_depth: 64,
};

pub const STANDARD: CapacityLimits = CapacityLimits {
    slides: 128, elements_total: 8192, document_bytes: 8 * MIB,
    request_bytes: 16 * MIB, archive_bytes: 8 * MIB,
    image_encoded_bytes: 6 * MIB, unique_images: 128, raster_work_bytes: 128 * MIB,
    ..LEGACY
};

pub const LARGE: CapacityLimits = CapacityLimits {
    slides: 256, document_bytes: 32 * MIB, request_bytes: 96 * MIB,
    archive_bytes: 16 * MIB,
    image_encoded_bytes: 16 * MIB, unique_images: 256, raster_work_bytes: 256 * MIB,
    ..STANDARD
};

/// Hard safety ceilings for existing imported presentations opened with over-budget warnings.
pub const ABSOLUTE_IMAGE_ENCODED_BYTES: usize = 32 * MIB;
pub const ABSOLUTE_UNIQUE_IMAGES: usize = 512;
pub const ABSOLUTE_RASTER_WORK_BYTES: usize = 512 * MIB;

pub const MAX_PROVENANCE_IDENTITIES: usize = LARGE.slides + 8 + 32;

pub fn profiles() -> serde_json::Value { serde_json::json!({"default": CapacityProfile::default(), "legacy": LEGACY, "standard": STANDARD, "large": LARGE}) }

impl CapacityProfile {
    pub const fn limits(self) -> &'static CapacityLimits {
        match self { Self::Legacy => &LEGACY, Self::Standard => &STANDARD, Self::Large => &LARGE }
    }

    pub const fn as_str(self) -> &'static str {
        match self { Self::Legacy => "legacy", Self::Standard => "standard", Self::Large => "large" }
    }
}