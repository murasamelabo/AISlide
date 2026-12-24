use crate::{limits::{CapacityLimits, CapacityProfile, ABSOLUTE_IMAGE_ENCODED_BYTES, ABSOLUTE_RASTER_WORK_BYTES, ABSOLUTE_UNIQUE_IMAGES, LARGE, LEGACY, STANDARD}, model::{Deck, Element}, Error, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, io::{self, Write}};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageUsage {
    pub encoded_bytes: usize,
    pub unique_images: usize,
    pub raster_work: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ImageBudgetReport {
    pub usage: ImageUsage,
    pub warnings: Vec<String>,
}

struct BudgetWriter { remaining: usize, written: usize }

impl Write for BudgetWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining { return Err(io::Error::other("serialized byte budget")); }
        self.remaining -= bytes.len();
        self.written += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

pub fn serialized_bytes(value: &impl Serialize, limit: usize, label: &str) -> Result<usize> {
    let mut writer = BudgetWriter { remaining: limit, written: 0 };
    serde_json::to_writer(&mut writer, value).map_err(|error| {
        if error.is_io() { Error::Limit(format!("{label} exceeds {limit} bytes")) } else { Error::Json(error) }
    })?;
    Ok(writer.written)
}

fn profile_label(limits: &CapacityLimits) -> &'static str {
    if limits.slides == LEGACY.slides && limits.image_encoded_bytes == LEGACY.image_encoded_bytes && limits.raster_work_bytes == LEGACY.raster_work_bytes {
        "legacy"
    } else if limits.slides == STANDARD.slides && limits.image_encoded_bytes == STANDARD.image_encoded_bytes && limits.raster_work_bytes == STANDARD.raster_work_bytes {
        "standard"
    } else if limits.slides == LARGE.slides && limits.image_encoded_bytes == LARGE.image_encoded_bytes && limits.raster_work_bytes == LARGE.raster_work_bytes {
        "large"
    } else {
        "custom"
    }
}

pub fn deck(deck: &Deck, limits: &CapacityLimits) -> Result<()> {
    deck_checked(deck, limits, profile_label(limits), false)?;
    Ok(())
}

pub fn check_deck(deck: &Deck, profile: CapacityProfile, allow_over_budget: bool) -> Result<ImageBudgetReport> {
    deck_checked(deck, profile.limits(), profile.as_str(), allow_over_budget)
}

pub fn enforce_image_growth(before: &Deck, after: &Deck, profile: CapacityProfile, allow_existing_over_budget: bool) -> Result<ImageBudgetReport> {
    let report = check_deck(after, profile, allow_existing_over_budget)?;
    if !allow_existing_over_budget || report.warnings.is_empty() {
        return Ok(report);
    }
    let prior = check_deck(before, profile, true)?;
    let limits = profile.limits();
    let p = profile.as_str();
    if report.usage.encoded_bytes > limits.image_encoded_bytes && report.usage.encoded_bytes > prior.usage.encoded_bytes {
        return Err(Error::Limit(format!(
            "deck-wide image payload encoded bytes increased while over {p} profile budget: before={}, after={}, limit={} (capacity_profile={p}); reduce or remove images before adding new ones",
            prior.usage.encoded_bytes, report.usage.encoded_bytes, limits.image_encoded_bytes
        )));
    }
    if report.usage.unique_images > limits.unique_images && report.usage.unique_images > prior.usage.unique_images {
        return Err(Error::Limit(format!(
            "deck-wide unique scene images increased while over {p} profile budget: before={}, after={}, limit={} (capacity_profile={p}); reuse existing images or remove unused ones",
            prior.usage.unique_images, report.usage.unique_images, limits.unique_images
        )));
    }
    if report.usage.raster_work > limits.raster_work_bytes && report.usage.raster_work > prior.usage.raster_work {
        return Err(Error::Limit(format!(
            "deck-wide unique raster work RGBA estimate bytes increased while over {p} profile budget: before={}, after={}, limit={} (capacity_profile={p}); downscale or remove images before adding new ones",
            prior.usage.raster_work, report.usage.raster_work, limits.raster_work_bytes
        )));
    }
    Ok(report)
}

fn deck_checked(deck: &Deck, limits: &CapacityLimits, profile_name: &'static str, allow_over_budget: bool) -> Result<ImageBudgetReport> {
    if deck.slides.is_empty() || deck.slides.len() > limits.slides {
        return Err(Error::Limit(format!("expected 1-{} slides (capacity_profile={profile_name})", limits.slides)));
    }
    let mut total = 0;
    let mut images = ImageBudget::new(profile_name, allow_over_budget);
    let mut charts = 0;
    for slide in &deck.slides {
        let mut per_slide = 0;
        images.owner_placements = 0;
        elements(&slide.elements, 0, &mut per_slide, &mut total, &mut images, ("slide", &slide.id), limits)?;
        charts += crate::model::element_list(&slide.elements).iter().filter(|element| matches!(element, Element::Chart { .. })).count();
    }
    if let Some(design) = &deck.design {
        for (kind, id, template) in design.masters.iter().map(|master| ("master", master.id.as_str(), &master.elements)).chain(design.layouts.iter().map(|layout| ("layout", layout.id.as_str(), &layout.elements))) {
            let mut per_slide = 0;
            images.owner_placements = 0;
            elements(template, 0, &mut per_slide, &mut total, &mut images, (kind, id), limits)?;
            charts += crate::model::element_list(template).iter().filter(|element| matches!(element, Element::Chart { .. })).count();
        }
    }
    let mut auxiliary_parts = 0;
    if let Some(auxiliary) = &deck.auxiliary_design {
        for (kind, master) in [("notes_master", &auxiliary.notes_master), ("handout_master", &auxiliary.handout_master)] {
            if let Some(master) = master {
                let mut per_slide = 0;
                images.owner_placements = 0;
                elements(&master.elements, 0, &mut per_slide, &mut total, &mut images, (kind, &master.name), limits)?;
                charts += crate::model::element_list(&master.elements).iter().filter(|element| matches!(element, Element::Chart { .. })).count();
                auxiliary_parts += 3;
            }
        }
    }
    let design_parts = deck.design.as_ref().map_or(5, |design| design.masters.len() * 3 + design.layouts.len() * 2);
    if 16 + deck.slides.len() * 4 + design_parts + auxiliary_parts + charts * 3 + images.resources.len() * 2 > crate::package::MAX_PARTS {
        return Err(Error::Limit("generated resource part budget".into()));
    }
    Ok(ImageBudgetReport {
        usage: ImageUsage {
            encoded_bytes: images.encoded_bytes,
            unique_images: images.resources.len(),
            raster_work: images.raster_work,
        },
        warnings: images.warnings,
    })
}

struct ImageBudget {
    encoded_bytes: usize,
    raster_work: usize,
    placements: usize,
    owner_placements: usize,
    resources: BTreeSet<[u8; 32]>,
    profile_name: &'static str,
    allow_over_budget: bool,
    warned_encoded: bool,
    warned_unique: bool,
    warned_raster: bool,
    warnings: Vec<String>,
}

impl ImageBudget {
    fn new(profile_name: &'static str, allow_over_budget: bool) -> Self {
        Self {
            encoded_bytes: 0, raster_work: 0, placements: 0, owner_placements: 0,
            resources: BTreeSet::new(), profile_name, allow_over_budget,
            warned_encoded: false, warned_unique: false, warned_raster: false, warnings: Vec::new(),
        }
    }

    fn add(&mut self, element: &Element, owner: (&str, &str), limits: &CapacityLimits) -> Result<()> {
        let Element::Picture { id, base64, mime_type, svg, .. } = element else { return Ok(()); };
        self.placements += 1;
        self.owner_placements += 1;
        let mut hash = Sha256::new();
        for field in [mime_type.as_bytes(), base64.as_bytes(), svg.as_deref().unwrap_or("").as_bytes()] {
            hash.update(field.len().to_le_bytes()); hash.update(field);
        }
        if !self.resources.insert(hash.finalize().into()) { return Ok(()); }
        self.encoded_bytes = self.encoded_bytes.checked_add(base64.len()).and_then(|count| count.checked_add(svg.as_ref().map_or(0, String::len)))
            .ok_or_else(|| Error::Limit("deck-wide image size overflow".into()))?;
        if self.encoded_bytes > ABSOLUTE_IMAGE_ENCODED_BYTES {
            return Err(self.error("image payload encoded bytes (hard safety ceiling)", self.encoded_bytes, ABSOLUTE_IMAGE_ENCODED_BYTES, owner, id));
        }
        if self.encoded_bytes > limits.image_encoded_bytes {
            if self.allow_over_budget {
                if !self.warned_encoded {
                    self.warned_encoded = true;
                    self.warnings.push(self.warning_message("image payload encoded bytes", self.encoded_bytes, limits.image_encoded_bytes, owner, id));
                }
            } else {
                return Err(self.error("image payload encoded bytes", self.encoded_bytes, limits.image_encoded_bytes, owner, id));
            }
        }
        if self.resources.len() > ABSOLUTE_UNIQUE_IMAGES {
            return Err(self.error("unique scene images (hard safety ceiling)", self.resources.len(), ABSOLUTE_UNIQUE_IMAGES, owner, id));
        }
        if self.resources.len() > limits.unique_images {
            if self.allow_over_budget {
                if !self.warned_unique {
                    self.warned_unique = true;
                    self.warnings.push(self.warning_message("unique scene images", self.resources.len(), limits.unique_images, owner, id));
                }
            } else {
                return Err(self.error("unique scene images", self.resources.len(), limits.unique_images, owner, id));
            }
        }
        let bytes = decode_archive(base64, 1024 * 1024)?;
        let format = match mime_type.as_str() { "image/png" => image::ImageFormat::Png, "image/jpeg" => image::ImageFormat::Jpeg, _ => return Err(Error::Unsupported("only PNG and JPEG raster images are accepted".into())) };
        let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(bytes), format).into_dimensions()
            .map_err(|_| Error::Invalid("invalid raster dimensions".into()))?;
        if width == 0 || height == 0 || width > 4096 || height > 4096 { return Err(Error::Limit("image dimensions exceed 4096px".into())); }
        self.raster_work = self.raster_work.checked_add(width as usize * height as usize * 4)
            .ok_or_else(|| Error::Limit("deck-wide raster work overflow".into()))?;
        if self.raster_work > ABSOLUTE_RASTER_WORK_BYTES {
            return Err(self.error("unique raster work RGBA estimate bytes (hard safety ceiling)", self.raster_work, ABSOLUTE_RASTER_WORK_BYTES, owner, id));
        }
        if self.raster_work > limits.raster_work_bytes {
            if self.allow_over_budget {
                if !self.warned_raster {
                    self.warned_raster = true;
                    self.warnings.push(self.warning_message("unique raster work RGBA estimate bytes", self.raster_work, limits.raster_work_bytes, owner, id));
                }
            } else {
                return Err(self.error("unique raster work RGBA estimate bytes", self.raster_work, limits.raster_work_bytes, owner, id));
            }
        }
        Ok(())
    }

    fn format_diagnostic(&self, budget: &str, total: usize, limit: usize, owner: (&str, &str), element_id: &str) -> String {
        let bounded = |value: &str| value.chars().take(80).map(|character| if character.is_control() { ' ' } else { character }).collect::<String>();
        let hint = match self.profile_name {
            "legacy" => "; capacity_profile=legacy (standard/large raise image budgets)",
            "standard" => "; capacity_profile=standard (large raises image budgets)",
            "large" => "; capacity_profile=large",
            _ => "",
        };
        format!("deck-wide {budget}: total={total}, limit={limit}{hint}; first crossing {} {} element {}; placements={}, distinct_resources={}, owner_placements={} (through crossing); reduce image size or reuse identical MIME/base64/retained SVG payloads",
            owner.0, bounded(owner.1), bounded(element_id), self.placements, self.resources.len(), self.owner_placements)
    }

    fn error(&self, budget: &str, total: usize, limit: usize, owner: (&str, &str), element_id: &str) -> Error {
        Error::Limit(self.format_diagnostic(budget, total, limit, owner, element_id))
    }

    fn warning_message(&self, budget: &str, total: usize, limit: usize, owner: (&str, &str), element_id: &str) -> String {
        format!("Opened over profile image budget ({}); existing slides remain editable, but edits that increase image usage are rejected until usage is within budget",
            self.format_diagnostic(budget, total, limit, owner, element_id))
    }
}

pub(crate) fn element_image_budget(items: &[Element], depth: usize) -> Result<()> {
    elements(items, depth, &mut 0, &mut 0, &mut ImageBudget::new("large", false), ("element collection", "standalone"), &crate::limits::LARGE)
}

fn elements(items: &[Element], depth: usize, per_slide: &mut usize, total: &mut usize, images: &mut ImageBudget, owner: (&str, &str), limits: &CapacityLimits) -> Result<()> {
    if depth > limits.group_depth { return Err(Error::Limit("group nesting > 8".into())); }
    *per_slide += items.len();
    *total += items.len();
    if *per_slide > limits.elements_per_slide || *total > limits.elements_total { return Err(Error::Limit("too many scene elements".into())); }
    for element in items {
        match element {
            Element::Group { children, .. } => elements(children, depth + 1, per_slide, total, images, owner, limits)?,
            Element::Picture { .. } => images.add(element, owner, limits)?,
            _ => {}
        }
    }
    Ok(())
}

pub fn standard_deck(deck_value: &Deck) -> Result<()> { deck(deck_value, &STANDARD) }

/// How many values a value of JSON has with itself, as `value` counts them.
pub(crate) fn nodes(value: &serde_json::Value) -> usize {
    1 + match value {
        serde_json::Value::Object(object) => object.values().map(nodes).sum(),
        serde_json::Value::Array(array) => array.iter().map(nodes).sum::<usize>(),
        _ => 0,
    }
}

pub fn value(value: &serde_json::Value, limits: &CapacityLimits, cancellation: Option<&crate::generation::CancellationToken>) -> Result<()> {
    fn visit(value: &serde_json::Value, depth: usize, nodes: &mut usize, limits: &CapacityLimits, cancellation: Option<&crate::generation::CancellationToken>) -> Result<()> {
        *nodes += 1;
        if depth > limits.json_depth || *nodes > limits.json_nodes { return Err(Error::Limit("JSON depth or node budget".into())); }
        if *nodes % 1024 == 1 && cancellation.is_some_and(|token| token.is_cancelled()) { return Err(Error::Generation("operation cancelled".into())); }
        match value {
            serde_json::Value::Object(object) => {
                for child in object.values() { visit(child, depth + 1, nodes, limits, cancellation)?; }
                if let Some(sections) = object.get("sections").and_then(serde_json::Value::as_array) {
                    if sections.len() > limits.slides { return Err(Error::Limit(format!("expected at most {} report sections", limits.slides))); }
                }
                if let Some(slides) = object.get("slides").and_then(serde_json::Value::as_array) {
                    if object.contains_key("version") {
                        if slides.is_empty() || slides.len() > limits.slides { return Err(Error::Limit(format!("expected 1-{} slides", limits.slides))); }
                        let mut total = 0;
                        for slide in slides {
                            let mut count = 0;
                            scene_elements(&slide["elements"], 0, &mut count, &mut total, limits)?;
                        }
                        if let Some(design) = object.get("design") {
                            for collection in ["masters", "layouts"] {
                                for template in design[collection].as_array().into_iter().flatten() {
                                    scene_elements(&template["elements"], 0, &mut 0, &mut total, limits)?;
                                }
                            }
                        }
                    }
                }
                if object.contains_key("deck") && object.contains_key("sources") && object.contains_key("bindings") {
                    serialized_bytes(object, limits.document_bytes, "complete document including immutable origin")?;
                    if let Some(encoded) = object.get("origin").and_then(|origin|origin.get("base64")).and_then(serde_json::Value::as_str) {
                        archive_admission(encoded, limits.archive_bytes)?;
                    }
                }
            }
            serde_json::Value::Array(array) => for child in array { visit(child, depth + 1, nodes, limits, cancellation)?; },
            _ => {}
        }
        Ok(())
    }
    visit(value, 0, &mut 0, limits, cancellation)
}

fn scene_elements(value: &serde_json::Value, depth: usize, count: &mut usize, total: &mut usize, limits: &CapacityLimits) -> Result<()> {
    if depth > limits.group_depth { return Err(Error::Limit("group nesting > 8".into())); }
    if let Some(items) = value.as_array() {
        *count += items.len(); *total += items.len();
        if *count > limits.elements_per_slide || *total > limits.elements_total { return Err(Error::Limit("too many scene elements".into())); }
        for item in items {
            if let Some(children) = item.get("children") { scene_elements(children, depth + 1, count, total, limits)?; }
        }
    }
    Ok(())
}

pub fn archive_admission(encoded: &str, limit: usize) -> Result<()> {
    if encoded.len() > limit.div_ceil(3) * 4 { return Err(Error::Limit("encoded archive budget".into())); }
    let padding = if encoded.ends_with("==") { 2 } else if encoded.ends_with('=') { 1 } else { 0 };
    if base64::decoded_len_estimate(encoded.len()).saturating_sub(padding) > limit { return Err(Error::Limit("decoded archive budget".into())); }
    Ok(())
}

/// `decode_archive` for the origin of a document, with the digest of what was decoded. `decoded` is the same text already decoded, when
/// the caller has it; the admission and the size are checked all the same.
pub(crate) fn decode_origin(encoded: &str, limit: usize, decoded: Option<crate::origin_cache::Origin>) -> Result<crate::origin_cache::Origin> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let _phase = crate::timing::span(crate::timing::Phase::Origin);
    archive_admission(encoded, limit)?;
    let origin = match decoded {
        Some(origin) => origin,
        None => crate::origin_cache::Origin::new(STANDARD.decode(encoded).map_err(|_| Error::Invalid("invalid base64".into()))?),
    };
    if origin.bytes().len() > limit { return Err(Error::Limit("decoded archive budget".into())); }
    Ok(origin)
}

pub fn decode_archive(encoded: &str, limit: usize) -> Result<Vec<u8>> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    archive_admission(encoded, limit)?;
    let bytes = STANDARD.decode(encoded).map_err(|_| Error::Invalid("invalid base64".into()))?;
    if bytes.len() > limit { return Err(Error::Limit("decoded archive budget".into())); }
    Ok(bytes)
}

pub fn json(bytes: &[u8]) -> Result<serde_json::Value> {
    use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
    struct Seed<'a> { nodes: &'a mut usize, depth: usize }
    impl<'de> DeserializeSeed<'de> for Seed<'_> {
        type Value = ();
        fn deserialize<Decoder: Deserializer<'de>>(self, decoder: Decoder) -> std::result::Result<(), Decoder::Error> {
            *self.nodes += 1;
            if *self.nodes > STANDARD.json_nodes || self.depth > STANDARD.json_depth {
                return Err(serde::de::Error::custom("JSON depth or node budget"));
            }
            decoder.deserialize_any(self)
        }
    }
    impl<'de> Visitor<'de> for Seed<'_> {
        type Value = ();
        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result { formatter.write_str("bounded JSON") }
        fn visit_bool<Failure: serde::de::Error>(self, _: bool) -> std::result::Result<(), Failure> { Ok(()) }
        fn visit_i64<Failure: serde::de::Error>(self, _: i64) -> std::result::Result<(), Failure> { Ok(()) }
        fn visit_u64<Failure: serde::de::Error>(self, _: u64) -> std::result::Result<(), Failure> { Ok(()) }
        fn visit_f64<Failure: serde::de::Error>(self, _: f64) -> std::result::Result<(), Failure> { Ok(()) }
        fn visit_str<Failure: serde::de::Error>(self, _: &str) -> std::result::Result<(), Failure> { Ok(()) }
        fn visit_unit<Failure: serde::de::Error>(self) -> std::result::Result<(), Failure> { Ok(()) }
        fn visit_seq<Sequence: SeqAccess<'de>>(self, mut sequence: Sequence) -> std::result::Result<(), Sequence::Error> {
            while sequence.next_element_seed(Seed { nodes: self.nodes, depth: self.depth + 1 })?.is_some() {}
            Ok(())
        }
        fn visit_map<Mapping: MapAccess<'de>>(self, mut mapping: Mapping) -> std::result::Result<(), Mapping::Error> {
            while mapping.next_key::<IgnoredAny>()?.is_some() {
                mapping.next_value_seed(Seed { nodes: self.nodes, depth: self.depth + 1 })?;
            }
            Ok(())
        }
    }
    if bytes.len() > crate::limits::LARGE.request_bytes { return Err(Error::Limit("JSON request exceeds 96 MiB".into())); }
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    Seed { nodes: &mut 0, depth: 0 }.deserialize(&mut decoder)?;
    decoder.end()?;
    Ok(serde_json::from_slice(bytes)?)
}