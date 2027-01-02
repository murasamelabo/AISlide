use super::{PartLayout, PartLook, PartSpec};
use crate::{document::{Document, ImportedOrigin, Transaction, TransactionResult}, model::{Deck, Element}, native::{NativeDeck, properties, is_shape}, package::Package, Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Serialize, Deserialize};
use serde_json::json;
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartInstance {
    pub slide_id:String, pub element_id:String, pub spec:PartSpec,
    pub render_sha256:String,
    #[serde(default,skip_serializing_if="Option::is_none")] pub native_sha256:Option<String>,
    #[serde(default)] pub stale:bool,
    #[serde(default,skip_serializing_if="Option::is_none")] pub text_finish:Option<TextFinish>,
    /// The text size of the composed slide that the part was made for: its own text grows up to that size where the part has room
    /// (`parts::enlarge`), and does so again when the part is updated.
    #[serde(default,skip_serializing_if="Option::is_none")] pub text_up_to:Option<f64>,
    /// How the boxes of the part look, where its preset has any: like the cards of the design that its deck had. An update keeps that.
    #[serde(default,skip_serializing_if="Option::is_none")] pub look:Option<PartLook>,
    /// The size of the part where its page has another one than when the part was drawn.
    #[serde(default,skip_serializing_if="Option::is_none")] pub scaled:Option<PartScale>,
}

/// How many times as wide and as high as its definition draws it a part is because its page got another size (`canvas::resize`), and the digest of what it
/// looks like there. Such a part is stale, for an update would draw it for the former page. But nobody has changed it by hand: it takes the colors of another
/// theme, can be copied, and is current again on the former page. `PartInstance::render_sha256` stays that of the former size.
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartScale { pub across:f64, pub down:f64, pub render_sha256:String }

impl PartInstance {
    /// Whether the part was changed since it was drawn, other than by the size of its page.
    pub(crate) fn edited(&self)->bool {self.stale && self.scaled.is_none()}
    /// The digest of the part as its slide shows it.
    pub(crate) fn digest(&self)->&str {self.scaled.as_ref().map_or(&self.render_sha256,|scaled|&scaled.render_sha256)}
    pub(crate) fn digest_mut(&mut self)->&mut String {match &mut self.scaled {Some(scaled)=>&mut scaled.render_sha256,None=>&mut self.render_sha256}}
}

/// Takes down that `deck` came to a page that is `across` times as wide and `down` times as high, with its parts. Those that were changed by hand stay what
/// they are.
pub(crate) fn resized(parts:&mut [PartInstance],deck:&Deck,(across,down):(f64,f64))->Result<()> {
    if (across,down)==(1.0,1.0) {return Ok(());}
    for part in parts.iter_mut().filter(|part|!part.edited()) {
        let Some(element)=deck.slides.iter().find(|slide|slide.id==part.slide_id).and_then(|slide|slide.elements.iter().find(|element|element.bounds().0==part.element_id)) else {continue;};
        let render_sha256=render_hash(element)?;
        let (across,down)=part.scaled.as_ref().map_or((across,down),|scaled|(scaled.across*across,scaled.down*down));
        part.stale=[across,down].iter().any(|factor|(factor-1.0).abs()>1e-6);
        if part.stale {part.scaled=Some(PartScale {across,down,render_sha256});} else {(part.scaled,part.render_sha256)=(None,render_sha256);}
    }
    Ok(())
}

/// How guided creation finished the text of a part after fitting the part to the body frame of its slide (`guided::finish_part`). It is kept
/// with the part so that `update_part` draws a changed definition with the text sizes that the deck was authored with (issues 148 and 155);
/// the creation record, which has the settings, is not there with the default notes. A part that another operation created and one that was
/// saved before this field have none: they are drawn with the sizes of their preset.
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case")]
pub enum TextFinish {
    /// An input without typography settings: the sizes of the preset, and at least 12px.
    Preset,
    /// The same for the event-talk profile, which draws its body text with at least 22px.
    EventTalk,
    /// An input with typography settings.
    Authored(AuthoredText),
}

/// The typography settings of a guided input for the text of its body, resolved for the profile. Both spacings are thousandths of a percent as in a
/// rich paragraph: that of the lines counts in single lines, and that of the paragraphs in text sizes.
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredText {
    pub body_floor:f64, pub line_spacing:u32, pub paragraph_spacing:u32,
    #[serde(default,skip_serializing_if="Option::is_none")] pub font_family:Option<String>,
}

pub(crate) struct NativeRegenerationGuard<'a> {
    origin: Option<&'a ImportedOrigin>,
    original: Option<(Package, std::sync::Arc<NativeDeck>)>,
    /// What the texts of `original` inherit, read once for all the texts of a batch.
    text_styles: crate::text_styles::TextStyles,
    checked: BTreeSet<(String, String)>,
    /// Whether an export measures the texts of the deck and refuses one without room, as it does where no file is behind the deck.
    measured: bool,
    // The language of the deck where the document says it: that of its guided creation record. `update_part` writes the generated
    // descriptions of a part again in it (see `guided::rebuilt_description_form`).
    pub(crate) record_language: Option<&'a str>,
    /// The highest number in the document, above which the entries of its parts get theirs, and the IDs of its report if that makes the slides. A deck that belongs to
    /// no document has neither: its parts come with their IDs.
    numbers: Option<(u64, BTreeSet<String>)>,
}

impl<'a> NativeRegenerationGuard<'a> {
    pub(crate) fn new(document: &'a Document) -> Self {
        let numbers = (document.ids.top(Some(&document.deck), document.report.as_ref(), &document.parts), crate::document::linked(document).into_iter().flat_map(crate::ids::of_report).cloned().collect());
        Self { record_language: document.guided_record.as_ref().map(|record| record.input.language.as_str()), numbers: Some(numbers), ..Self::of(document.origin.as_ref()) }
    }

    /// The guard of a deck with the file that it was opened from, for a caller that has no document.
    pub(crate) fn of(origin: Option<&'a ImportedOrigin>) -> Self { Self { origin, measured: origin.is_none(), ..Self::unbound() } }

    /// The guard of a deck that is made from nothing: there is no file behind it whose content could be lost.
    pub(crate) fn unbound() -> Self {
        Self { origin: None, original: None, text_styles: Default::default(), checked: BTreeSet::new(), measured: true, record_language: None, numbers: None }
    }

    /// Settles the IDs of the entries of a part before it is drawn in the place of `known`, or as a new one (`ids::settle_part`). It is the part `id` of the
    /// slide with the ID `slide`, and `parts` are those of the deck. Only what the report has drawn has its entries: a copy and a part of one's own do not.
    fn settle(&self, (slide, id): (&str, &str), data: &mut super::PartData, known: Option<&super::PartData>, parts: &[PartInstance]) -> Result<Vec<(&'static str, String)>> {
        let (top, none) = (crate::ids::Ids::default().top(None, None, parts), BTreeSet::new());
        let Some((highest, reported)) = &self.numbers else { return crate::ids::settle_part(data, known, top, &none); };
        crate::ids::check_part(data)?;
        // A definition that was taken from another part has the numbers of that one.
        if known.is_none() { crate::ids::unnumber(data); }
        crate::ids::settle_part(data, known, top.max(*highest), if crate::report::designed_name(slide, id).is_some() { reported } else { &none })
    }

    /// Whether the deck shows its file as PowerPoint does (`reading::Reading::Second`).
    pub(crate) fn second_reading(&self) -> bool { self.origin.is_some_and(|origin| !crate::reading::is_first(&origin.reading)) }

    fn load_original(&mut self) -> Result<()> {
        let Some(origin) = self.origin else { return Ok(()); };
        if self.original.is_none() {
            self.original = Some(crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("part origin".into()))?).native()?);
        }
        Ok(())
    }

    pub(crate) fn check_rich_text(&mut self, source: &str, id: &str) -> Result<()> {
        self.load_original()?;
        if let Some((package, native)) = &self.original {
            if let Some(binding) = native.slides.iter().find(|binding| binding.id == source) { crate::native_save::check_rich_text(package, binding, id, &self.text_styles)?; }
        }
        Ok(())
    }

    /// `in_the_place` of a new part. It is in the file where another part had the name before.
    fn in_the_place(&mut self, slide_id: &str, id: &str) -> Result<Option<String>> {
        self.load_original()?;
        self.original.as_ref().map_or(Ok(None), |(package, native)| in_the_place(package, native, slide_id, id))
    }

    /// What the file has on this slide that the deck does not show.
    pub(crate) fn unseen_on(&mut self, slide: &crate::model::Slide) -> Result<Option<String>> {
        self.load_original()?;
        let source = slide.native_source_id.as_deref().unwrap_or(&slide.id);
        let Some((package, native)) = &self.original else { return Ok(None) };
        let Some((binding, opened)) = native.slides.iter().zip(&native.deck.slides).find(|(binding, _)| binding.id == source) else { return Ok(None) };
        crate::native_save::unseen_on(package, binding, &opened.elements)
    }

    pub(crate) fn check(&mut self, slide: &crate::model::Slide, id: &str) -> Result<()> {
        if self.origin.is_none() { return Ok(()); }
        let source = slide.native_source_id.as_deref().unwrap_or(&slide.id);
        let identity = (source.to_owned(), id.to_owned());
        if self.checked.contains(&identity) { return Ok(()); }
        self.load_original()?;
        if let Some((package, native)) = &self.original {
            if let Some(binding) = native.slides.iter().find(|binding| binding.id == source) {
                let original = native.deck.slides.iter().find(|slide| slide.id == source).and_then(|slide| slide.elements.iter().find(|element| element.bounds().0 == id));
                if let Some(original) = original {
                    for element in crate::model::element_list(std::slice::from_ref(original)) {
                        if let Element::Chart { id, kind, categories, series, options, .. } = element {
                            if !crate::native_save::chart_is_representable(package, binding, id, *kind, categories, series, options)? {
                                return Err(Error::Unsupported("custom native chart dependencies, settings or workbook content cannot be regenerated as a managed part".into()));
                            }
                        }
                    }
                }
            }
        }
        self.checked.insert(identity);
        Ok(())
    }
}

/// The hash a part record keeps for what the part drew: the element without its root frame (a part can be moved and resized) and
/// without the `alt` of its pictures, which a reviewer sets with `set_accessibility` and which an update carries over, so a
/// description is not a manual edit of the drawing. The label colors of a styled chart are left out too, and its text color as long as it is one that
/// the look chooses: they follow the theme and the page of the slide.
pub(crate) fn render_hash(element:&Element)->Result<String> {
    let mut value=serde_json::to_value(element)?;
    if let Some(object)=value.as_object_mut() {for field in ["x","y","width","height"] {object.remove(field);}}
    ignore_alt(&mut value);
    Ok(format!("{:x}",Sha256::digest(crate::canonical::bytes(&value)?)))
}

fn ignore_alt(value:&mut serde_json::Value) {
    match value {
        serde_json::Value::Object(object)=>{
            if object.get("type").is_some_and(|kind|kind=="picture") {object.remove("alt");}
            if let Some(style)=object.get_mut("options").and_then(|options|options.get_mut("style")).and_then(serde_json::Value::as_object_mut) {
                style.remove("label_colors");
                if style.get("text_color").and_then(serde_json::Value::as_str).is_some_and(crate::chart_style::own_ink) {style.remove("text_color");}
            }
            for child in object.values_mut() {ignore_alt(child);}
        }
        serde_json::Value::Array(items)=>for item in items {ignore_alt(item);},
        _=>{}
    }
}

/// Whether `element` is what a part record with the hash `stored` drew.
pub(crate) fn render_matches(element:&Element,stored:&str)->bool {
    render_hash(element).is_ok_and(|hash|hash==stored)
}

/// The digest of what the file says about the element of a part, its charts and pictures included (`xml_meaning`). A save in PowerPoint without an edit
/// leaves it as it is.
pub(crate) fn native_hash(package:&Package,native:&NativeDeck,slide_id:&str,element_id:&str)->Result<String> {
    let part=native.slides.iter().find(|part|part.id==slide_id).ok_or_else(||Error::Conflict("part slide missing".into()))?;
    let numeric=part.nodes.get(element_id).ok_or_else(||Error::Conflict("part native identity missing".into()))?;
    let parsed=crate::pptx::parse(package.text(&part.path)?)?;
    let node=parsed.descendants().find(|node|is_shape(*node) && properties(*node).and_then(|node|node.attribute("id"))==Some(numeric)).ok_or_else(||Error::Conflict("part native shape missing".into()))?;
    let _colors=crate::native::enter_part_color_map(package,&part.path);
    let said=crate::xml_meaning::meaning(node,&|id|crate::xml_meaning::target(package,&part.path,id))?;
    Ok(format!("{:x}",Sha256::digest(crate::canonical::bytes(&said)?)))
}

fn validate_instances(parts:&[PartInstance])->Result<()> {
    if parts.len()>128 {return Err(Error::Limit("more than 128 metadata parts".into()));}
    let mut identities=BTreeSet::new();
    let digest=|text:&str|text.len()==64 && text.bytes().all(|byte|byte.is_ascii_hexdigit());
    for part in parts {
        crate::model::valid_text(&part.slide_id,80)?;crate::model::valid_text(&part.element_id,40)?;
        if !identities.insert((&part.slide_id,&part.element_id)) || !digest(&part.render_sha256) {return Err(Error::Invalid("part metadata identity/hash".into()));}
        if let Some(TextFinish::Authored(text))=&part.text_finish {
            // What the typography settings of a guided input can resolve to, with the bounds that a rich paragraph puts on a font family.
            if !(12.0..=40.0).contains(&text.body_floor) || !(90_000..=200_000).contains(&text.line_spacing) || text.paragraph_spacing>200_000 {return Err(Error::Invalid("part metadata text sizes".into()));}
            crate::rich_text::RunStyle {font_family:text.font_family.clone(),..Default::default()}.validate()?;
        }
        if part.text_up_to.is_some_and(|size|!(8.0..=120.0).contains(&size)) {return Err(Error::Invalid("part metadata text sizes".into()));}
        if let Some(look)=part.look {look.validate()?;}
        if part.scaled.as_ref().is_some_and(|scaled|!digest(&scaled.render_sha256) || ![scaled.across,scaled.down].iter().all(|factor|(0.01..=100.0).contains(factor))) {return Err(Error::Invalid("part metadata size".into()));}
    }
    Ok(())
}

pub(crate) fn imported_parts(parts:Vec<PartInstance>,warnings:&mut Vec<String>)->Result<Vec<PartInstance>> {
    validate_instances(&parts)?;
    let mut retained=Vec::new();
    for (index,part) in parts.into_iter().enumerate() {
        // An image stored as a reference to embedded media that no slide draws any more, or past the budget that opening restores, cannot
        // be drawn again (issue 123).
        if let Some(path)=serde_json::to_value(&part.spec).ok().as_ref().and_then(crate::provenance::unresolved_media) {
            warnings.push(format!("PART_METADATA_UNMANAGED parts[{index}] (slide_id={}, element_id={}): spec{path}: {}; native geometry is retained, but this record is no longer a managed part",part.slide_id,part.element_id,crate::provenance::UNRESOLVED_MEDIA));
            continue;
        }
        match super::validate_spec(&part.spec) {
            Ok(_)=>retained.push(part),
            Err(error)=>{
                let mut detail=format!("spec: {error}");
                if let super::PartData::Timeline {tasks,..}=&part.spec.data {
                    if let Some((task_index,task))=tasks.iter().enumerate().find(|(_,task)|task.label.chars().count()>32) {
                        detail=format!("spec.data.tasks[{task_index}].label: {} > 32 characters",task.label.chars().count());
                    }
                }
                warnings.push(format!("PART_METADATA_UNMANAGED parts[{index}] (slide_id={}, element_id={}): {detail}; native geometry is retained, but this record is no longer a managed part",part.slide_id,part.element_id));
            }
        }
    }
    Ok(retained)
}

/// `decoded` receives the origin when it was decoded here, for the caller that goes on to check the same origin.
pub(crate) fn refresh(parts:&mut [PartInstance],deck:&Deck,origin:Option<&ImportedOrigin>,decoded:&mut Option<crate::origin_cache::Origin>)->Result<()> {
    validate_instances(parts)?;
    let original=if !parts.is_empty() {origin.map(|origin|->Result<_>{let opened=crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_|Error::Invalid("part origin".into()))?);let original=opened.native()?;*decoded=Some(opened);Ok(original)}).transpose()?} else {None};
    for part in parts {
        super::validate_spec(&part.spec)?;
        let element=deck.slides.iter().find(|slide|slide.id==part.slide_id).and_then(|slide|slide.elements.iter().find(|element|element.bounds().0==part.element_id));
        let native_changed=match &part.native_sha256 {
            Some(expected)=>original.as_ref().is_none_or(|(package,native)|native_hash(package,native,&part.slide_id,&part.element_id).map_or(true,|hash|&hash!=expected)),
            None=>original.as_ref().is_some_and(|(_,native)|native.slides.iter().any(|slide|slide.id==part.slide_id && slide.nodes.contains_key(&part.element_id))),
        };
        let shows=|digest:&str|!native_changed && element.is_some_and(|element|render_matches(element,digest));
        // Somebody may also have put back what the definition draws, which is no drawing of another page any more.
        if part.scaled.is_some() && !shows(part.digest()) {part.scaled=None;}
        part.stale=part.scaled.is_some() || !shows(&part.render_sha256);
    }
    Ok(())
}

/// The hash of what the file has in the place of this part, if there is something.
fn in_the_place(package:&Package,native:&NativeDeck,slide_id:&str,id:&str)->Result<Option<String>> {
    native.slides.iter().any(|slide|slide.id==slide_id && slide.nodes.contains_key(id)).then(||native_hash(package,native,slide_id,id)).transpose()
}

/// The parts of slides that a changed report has made take the place of what the file has under the same names, whatever somebody has made of that there. One that stays as the document has it
/// knows its place in the file already.
pub(crate) fn replace_native(document:&Document,compiled:&mut crate::report::CompiledReport)->Result<()> {
    let crate::report::CompiledReport {deck,parts,..}=compiled;
    let Some(origin)=document.origin.as_ref().filter(|_|!parts.is_empty()) else {return Ok(());};
    let (package,native)=crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_|Error::Invalid("part origin".into()))?).native()?;
    for part in parts.iter_mut().filter(|part|part.native_sha256.is_none()) {
        let Some(hash)=in_the_place(&package,&native,&part.slide_id,&part.element_id)? else {continue;};
        let Some(element)=deck.slides.iter_mut().find(|slide|slide.id==part.slide_id).and_then(|slide|slide.elements.iter_mut().find(|element|element.bounds().0==part.element_id)) else {continue;};
        explicit_native_padding(element);
        part.native_sha256=Some(hash);
        *part.digest_mut()=render_hash(element)?;
    }
    Ok(())
}

/// The managed parts by the slide and the element that they are in the opened presentation, and whether their XML there still says what
/// AISlide wrote. `parts` are the records of a document that `refresh` has checked. A slide copy shares the XML, and so the answer, of its source.
pub(crate) fn native_parts(parts:&[PartInstance],package:&Package,native:&NativeDeck)->std::collections::BTreeMap<(String,String),bool> {
    // `refresh` marks a part stale for a changed file, and also for a drawing that was edited since the file was opened.
    parts.iter().map(|part| ((part.slide_id.clone(),part.element_id.clone()),part.native_sha256.as_ref().is_some_and(|expected|
        !part.stale || native_hash(package,native,&part.slide_id,&part.element_id).is_ok_and(|hash|&hash==expected)))).collect()
}

pub fn detach(document:&Document,expected_revision:u64,slide_id:&str,id:&str)->Result<TransactionResult> {
    let verified=crate::document::verify(document)?;
    if document.revision!=expected_revision {return Err(Error::Conflict("stale document revision".into()));}
    crate::model::valid_text(slide_id,80)?;crate::model::valid_text(id,40)?;
    let index=document.parts.iter().position(|part|part.slide_id==slide_id && part.element_id==id)
        .ok_or_else(||Error::Invalid(format!("managed part not found (slide_id={slide_id}, element_id={id})")))?;
    if let Some(origin)=&document.origin {
        let package=crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_|Error::Invalid("part origin".into()))?).package()?;
        crate::review::ensure_metadata_detach(&package)?;
    }
    crate::document::transact_verified(verified,Transaction {expected_revision,expected_hash:document.hash.clone(),operations:serde_json::from_value(json!([{"op":"remove","path":format!("/parts/{index}")}]))?})
}

/// Scales a drawing to a canvas of another size (`scaling`). The labels, the numbers and the icons of a diagram need `parts::settle_fitted` afterwards.
pub(crate) fn resize_canvas(element: &mut Element, target_width: f64, target_height: f64) -> super::aspect::Kept {
    fn markers(element: &Element, area: f64, output: &mut BTreeMap<String, [f64; 4]>) {
        if super::aspect::is_marker(element, area) { output.insert(element.bounds().0.into(), super::aspect::frame(element)); }
        if let Element::Group { children, view_width, view_height, .. } = element {
            for child in children { markers(child, view_width * view_height, output); }
        }
    }
    let mut marker_frames = BTreeMap::new();
    markers(element, 0.0, &mut marker_frames);
    let Element::Group { view_width, view_height, children, .. } = element else { return Default::default(); };
    let (horizontal, vertical) = (target_width / *view_width, target_height / *view_height);
    for child in children {
        let mut before = child.clone();
        crate::scaling::scale(child, (horizontal, vertical), horizontal.min(vertical));
        hold(&mut before, child, (horizontal, vertical), &marker_frames);
    }
    (*view_width, *view_height) = (target_width, target_height);
    fn follow(element: &mut Element, kept: &mut super::aspect::Kept) {
        let Element::Group { children, .. } = element else { return; };
        kept.lines.append(&mut super::aspect::follow_markers(children, &kept.places));
        for child in children { follow(child, kept); }
    }
    let mut kept = super::aspect::Kept::default();
    if horizontal != vertical {
        for [x, y, width, height] in marker_frames.values_mut() { *x *= horizontal; *y *= vertical; *width *= horizontal; *height *= vertical; }
        kept.places = marker_frames;
        follow(element, &mut kept);
    }
    kept
}

/// What holds in a part when `scaling::scale` has scaled an element of it by `sides`; `before` is the element without that. Pictures and markers keep their form.
/// A frame says 8-120px, and a run outside of that is not pulled into it. A line that is drawn stays at least half a pixel wide.
fn hold(before: &mut Element, element: &mut Element, sides: (f64, f64), markers: &BTreeMap<String, [f64; 4]>) {
    let even = sides.0.min(sides.1);
    let kept = sides.0 != sides.1 && (matches!(element, Element::Picture { .. }) || markers.contains_key(element.bounds().0));
    if kept { super::aspect::restore_marker(element, sides.0, sides.1); }
    let run = |before: f64| (before * even).clamp(before.min(8.0), before.max(120.0));
    match (before, &mut *element) {
        (Element::Text { format: was, .. }, Element::Text { font_size, format, .. }) | (Element::Shape { format: was, .. }, Element::Shape { font_size, format, .. }) => {
            *font_size = font_size.clamp(8.0, 120.0);
            if let (true, Some(was), Some(padding)) = (kept, &was.padding, &mut format.padding) { padding.clone_from(was); padding.scale(even, even); }
            let was = was.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.style.font_size);
            for (size, was) in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter_map(|run| run.style.font_size.as_mut()).zip(was) { *size = run(was); }
        }
        (Element::Table { format: was, .. }, Element::Table { font_size, format, .. }) => {
            *font_size = font_size.clamp(8.0, 120.0);
            for (size, was) in format.run_sizes().zip(was.run_sizes()) { *size = run(*was); }
        }
        (Element::Group { children: was, .. }, Element::Group { children, .. }) => for (was, child) in was.iter_mut().zip(children) { hold(was, child, sides, markers); },
        _ => {}
    }
    if let Element::Shape { stroke_width, .. } | Element::Polygon { stroke_width, .. } | Element::Connector { stroke_width, .. } = element {
        *stroke_width = stroke_width.max(if *stroke_width > 0.0 { 0.5 } else { 0.0 });
    }
}

/// The frame of a drawing of this size in the middle of its place, as large as it fits there.
fn contained(place:&PartLayout,width:f64,height:f64)->[f64;4] {
    let scale=(place.width/width).min(place.height/height);
    let (width,height)=(width*scale,height*scale);
    [place.x+(place.width-width)/2.0,place.y+(place.height-height)/2.0,width,height]
}

pub fn change(document:&Document,expected_revision:u64,slide_id:&str,id:&str,spec:&PartSpec,update:bool)->Result<TransactionResult> {
    change_verified(crate::document::verify(document)?,expected_revision,slide_id,id,spec,update)
}

/// `change` for a caller that has verified the document itself.
pub(crate) fn change_verified(verified:crate::document::Verified<'_>,expected_revision:u64,slide_id:&str,id:&str,spec:&PartSpec,update:bool)->Result<TransactionResult> {
    let document=verified.document();
    if document.revision!=expected_revision {return Err(Error::Conflict("stale document revision".into()));}
    let mut parts=document.parts.clone();let mut deck=document.deck.clone();
    let mut native_guard=NativeRegenerationGuard::new(document);
    let mut said=crate::notices::Said::default();
    said.part(slide_id,id,&spec.data,change_in_deck(&mut deck,&mut parts,slide_id,id,spec,update,&mut native_guard)?);
    let result=crate::document::transact_verified(verified,Transaction {expected_revision,expected_hash:document.hash.clone(),operations:serde_json::from_value(json!([{"op":"replace","path":"/deck","value":deck},{"op":"add","path":"/parts","value":parts}]))?})?;
    crate::notices::answer(result,said)
}

fn explicit_native_padding(element: &mut Element) {
    match element {
        Element::Shape { format, .. } => { format.padding.get_or_insert_with(Default::default); }
        Element::Group { children, .. } => { for child in children { explicit_native_padding(child); } }
        _ => {}
    }
}

fn picture_alt_mut<'a>(element: &'a mut Element, id: &str) -> Option<&'a mut String> {
    match element {
        Element::Picture { id: picture_id, alt, .. } if picture_id == id => Some(alt),
        Element::Group { children, .. } => children.iter_mut().find_map(|child| picture_alt_mut(child, id)),
        _ => None,
    }
}

/// What an update of a part does with the review state kept under the IDs of its children. A child that is still drawn under its ID keeps
/// its accessibility settings, as each piece of a managed diagram or list does whose node, edge, group or entry is still there. There a picture
/// also keeps a description set with `set_accessibility` unless the definition's own `alt` changed.
/// Tables drawn in the same slot of a same-kind part carry over their `table_headers` policy under the new table ID. Settings of
/// children or tables that are gone are dropped and returned so the caller can disclose them. Of the descriptions of the root group and
/// charts, only those marked `generated` are written again from the new definition; the others are the user's and are kept. `heading` is
/// the title of the slide.
fn rehome_review(review: &mut Option<crate::review::SlideReview>, page_index: usize, slide_id: &str, heading: &str, root: &str, old: &PartSpec, new: &PartSpec, previous: &Element, next: &mut Element, record_language: Option<&str>) -> (Vec<crate::document::DroppedReview>, Vec<crate::export_static::RenderWarning>) {
    let mut dropped = Vec::new();
    let mut warnings = Vec::new();
    let Some(review_ref) = review.as_mut() else { return (dropped, warnings); };
    let kinds = |element: &Element| -> std::collections::BTreeMap<String, std::mem::Discriminant<Element>> {
        crate::model::element_list(std::slice::from_ref(element)).into_iter().map(|element| (element.bounds().0.to_owned(), std::mem::discriminant(element))).collect()
    };
    let table_ids = |element: &Element| -> Vec<String> {
        crate::model::element_list(std::slice::from_ref(element)).into_iter().filter_map(|child| match child {
            Element::Table { id, .. } => Some(id.clone()),
            _ => None,
        }).collect()
    };
    let chart_ids = |element: &Element| -> Vec<String> {
        crate::model::element_list(std::slice::from_ref(element)).into_iter().filter_map(|child| match child {
            Element::Chart { id, .. } => Some(id.clone()),
            _ => None,
        }).collect()
    };
    let new_auto = crate::guided::part_visual_descriptions(next, new, heading, crate::guided::rebuilt_description_form(record_language, review_ref, previous, old));

    // 1. Rebuild auto-generated accessibility on the part root group while keeping user-authored descriptions intact.
    if let Some(existing_root) = review_ref.accessibility.get(root).cloned() {
        if existing_root.generated {
            if let Some(rebuilt) = new_auto.get(root) {
                if existing_root.title != rebuilt.title || existing_root.description != rebuilt.description {
                    review_ref.accessibility.insert(root.to_owned(), rebuilt.clone());
                    warnings.push(crate::export_static::RenderWarning::on_slide("PART_ACCESSIBILITY_REBUILT", page_index, root,
                        format!("Part '{}' was regenerated; auto-generated accessibility description was rebuilt from the new spec", root)));
                }
            }
        }
    }

    // 2. Rehome or rebuild accessibility for chart children across ID regeneration (same role by chart slot).
    let (old_charts, new_charts) = (chart_ids(previous), chart_ids(next));
    if !old_charts.is_empty() && old_charts.len() == new_charts.len() {
        for (old_id, new_id) in old_charts.iter().zip(&new_charts) {
            let Some(existing_chart) = review_ref.accessibility.remove(old_id) else { continue; };
            if existing_chart.generated {
                if let Some(rebuilt) = new_auto.get(new_id) {
                    review_ref.accessibility.insert(new_id.clone(), rebuilt.clone());
                    warnings.push(crate::export_static::RenderWarning::on_slide("PART_ACCESSIBILITY_REBUILT", page_index, new_id,
                        format!("Part '{}' chart was regenerated ({old_id} -> {new_id}); auto-generated accessibility description was rebuilt from the new spec", root)));
                }
            } else {
                review_ref.accessibility.insert(new_id.clone(), existing_chart);
                if old_id != new_id {
                    warnings.push(crate::export_static::RenderWarning::on_slide("PART_ACCESSIBILITY_REHOMED", page_index, new_id,
                        format!("Part '{}' chart was regenerated ({old_id} -> {new_id}); user-authored accessibility description was preserved on the updated chart", root)));
                }
            }
        }
    }

    let (old_kinds, new_kinds) = (kinds(previous), kinds(next));
    let gone: Vec<String> = review_ref.accessibility.keys().filter(|key| old_kinds.get(*key).is_some_and(|kind| new_kinds.get(*key) != Some(kind))).cloned().collect();
    for element_id in gone {
        review_ref.accessibility.remove(&element_id);
        let reason = if old_charts.contains(&element_id) {
            "chart element is not drawn in the updated part"
        } else {
            "target child element is not drawn in the updated part"
        };
        dropped.push(crate::document::DroppedReview {
            slide_id: slide_id.into(), part_id: root.into(), element_id, kind: "accessibility".into(),
            reason: reason.into(),
        });
    }
    let (old_tables, new_tables) = (table_ids(previous), table_ids(next));
    if std::mem::discriminant(&old.data) == std::mem::discriminant(&new.data) && old_tables.len() == new_tables.len() {
        for (old_id, new_id) in old_tables.iter().zip(&new_tables) {
            if old_id != new_id {
                if let Some(policy) = review_ref.table_headers.remove(old_id) {
                    review_ref.table_headers.insert(new_id.clone(), policy);
                }
            }
        }
    }
    let gone_tables: Vec<String> = review_ref.table_headers.keys().filter(|key| old_kinds.contains_key(*key) && !new_kinds.contains_key(*key)).cloned().collect();
    for table_id in gone_tables {
        review_ref.table_headers.remove(&table_id);
        dropped.push(crate::document::DroppedReview {
            slide_id: slide_id.into(), part_id: root.into(), element_id: table_id, kind: "table_headers".into(),
            reason: "table is not drawn in the updated part".into(),
        });
    }
    let new_icons: BTreeMap<_, _> = crate::graphs::diagram_icons(root, new).into_iter().collect();
    for (id, old_icon) in crate::graphs::diagram_icons(root, old) {
        let Some(new_icon) = new_icons.get(&id) else { continue; };
        // A description set with set_accessibility lives in the picture's own alt, which drawing the part again would reset.
        if let Some(Element::Picture { alt, .. }) = crate::model::element_list(std::slice::from_ref(previous)).into_iter().find(|element| element.bounds().0 == id) {
            if *alt != old_icon.alt && new_icon.alt == old_icon.alt { if let Some(target) = picture_alt_mut(next, &id) { *target = alt.clone(); } }
        }
        // The definition no longer declares the picture decorative, so the decoration it recorded goes.
        if old_icon.decorative && !new_icon.decorative {
            if let Some(entry) = review_ref.accessibility.get_mut(&id) {
                entry.decorative = None;
                if *entry == crate::review::ElementAccessibility::default() { review_ref.accessibility.remove(&id); }
            }
        }
    }
    if *review_ref == crate::review::SlideReview::default() { *review = None; }
    (dropped, warnings)
}

/// Records that the definition declares these pictures decorative. The definition is authoritative for what it declares: it replaces a
/// description kept for the picture and is applied each time the part is drawn, so it does not have to be set again after an update.
pub(crate) fn declare_decoration(review: &mut Option<crate::review::SlideReview>, declared: &[String]) {
    for id in declared {
        let entry = review.get_or_insert_with(Default::default).accessibility.entry(id.clone()).or_default();
        entry.decorative = Some(true);
        entry.description = None;
    }
}

/// The headers that the tables of a part have by its structure: `matrix/labeled` draws column headings across the first row and row
/// headings down the first column.
fn declared_headers(spec: &PartSpec) -> Option<crate::review::TableHeaders> {
    matches!(spec.data, super::PartData::Matrix { .. }).then_some(crate::review::TableHeaders::Both)
}

/// The headers that the core declares for the table `id` of a slide that it has made: those of the part in which the table stands, or else the first row.
pub(crate) fn headers_of(slide: &crate::model::Slide, parts: &[PartInstance], id: &str) -> Option<crate::review::TableHeaders> {
    let holds = |part: &&PartInstance| slide.elements.iter().find(|element| part.slide_id == slide.id && element.bounds().0 == part.element_id)
        .is_some_and(|root| crate::model::element_list(std::slice::from_ref(root)).iter().any(|element| element.bounds().0 == id));
    parts.iter().find(holds).map_or(Some(crate::review::TableHeaders::FirstRow), |part| declared_headers(&part.spec))
}

/// Records these headers for the tables of a part. Preserves any explicit policy already recorded on the table (for example, carried over across
/// `update_part`).
pub(crate) fn declare_table_headers(review: &mut Option<crate::review::SlideReview>, spec: &PartSpec, element: &Element) {
    let Some(default_policy) = declared_headers(spec) else { return; };
    for child in crate::model::element_list(std::slice::from_ref(element)) {
        if let Element::Table { id, .. } = child {
            review.get_or_insert_with(Default::default).table_headers.entry(id.clone()).or_insert(default_policy);
        }
    }
}

/// The page to go back to for a part that got another size with its page, which is `page` by now: there it is what its definition draws. From a page of other
/// proportions there is no such way: it makes the texts of the whole deck smaller, or is refused for them.
pub(crate) fn former_page(part:&PartInstance,page:(u32,u32))->Option<(u32,u32)> {
    let scaled=part.scaled.as_ref().filter(|scaled|(scaled.across/scaled.down-1.0).abs()<=0.005)?;
    let side=|side:u32,factor:f64|Some((f64::from(side)/factor).round()).filter(|former|(former*factor-f64::from(side)).abs()<1e-3).map(|former|former as u32);
    let former=(side(page.0,scaled.across)?,side(page.1,scaled.down)?);
    crate::canvas::validate_size(former.0,former.1).is_ok().then_some(former)
}

/// The refusal to draw a part again that is no longer what its definition drew, with the ways on. `page` is that of its deck. Many get here by giving a part
/// another size with an edit of its frame, which an update could have done.
pub(crate) fn stale(part:&PartInstance,page:(u32,u32))->Error {
    let (slide_id,id)=(&part.slide_id,&part.element_id);
    if let Some((width,height))=former_page(part,page) {
        return Error::Conflict(format!("part metadata is stale: {id} on slide {slide_id} got another size with its page, and an update would draw it for a page of {width} x {height}. Bring the page back to that size with resize_canvas and mode scale, update the part and resize the page again, or insert a new part"));
    }
    if part.scaled.is_some() {
        return Error::Conflict(format!("part metadata is stale: {id} on slide {slide_id} came from a page of other proportions, and an update would draw it for that page. Undo the change of the page, leave the part as it is, or insert a new part"));
    }
    Error::Conflict(format!("part metadata is stale: {id} on slide {slide_id} was edited or scaled after it was drawn, and an update would discard that. Undo that edit, retain manual edits and leave the part as it is, or insert a new part. To give a part another size, update it with a new layout instead of using set_frame or resize_canvas"))
}

pub(crate) fn change_in_deck(deck:&mut Deck,parts:&mut Vec<PartInstance>,slide_id:&str,id:&str,spec:&PartSpec,update:bool,native_guard:&mut NativeRegenerationGuard<'_>)->Result<(Vec<crate::document::DroppedReview>, Vec<crate::export_static::RenderWarning>)> {
    let text_up_to=if update {None} else {beside(spec,||crate::design_tokens::resolve(deck).ok().map(|tokens|tokens.type_scale.body))};
    change_with_text(deck,parts,slide_id,id,spec,update,text_up_to,native_guard)
}

/// Draws a part of `deck`, which is that of `before` after an edit, again for the frame that it has: one of its texts has no room in the typefaces that its
/// slide got. Where the part cannot be drawn for them either, or a note of the review would be lost with one of its pieces, it stays as it is.
pub(crate) fn draw_again(before:&Document,deck:&mut Deck,parts:&mut Vec<PartInstance>,slide_id:&str,id:&str) {
    let (Some(slide),Some(part))=(deck.slides.iter().position(|slide|slide.id==slide_id),parts.iter().position(|part|part.slide_id==slide_id && part.element_id==id)) else {return;};
    let known=(deck.slides[slide].clone(),parts[part].clone());
    let drawn=change_in_deck(deck,parts,slide_id,id,&known.1.spec,true,&mut NativeRegenerationGuard::new(before));
    if !drawn.is_ok_and(|(dropped,_)|dropped.is_empty()) {(deck.slides[slide],parts[part])=known;}
}

/// The size that the text of a new part may take in a place that its author gave it: that of the body text around it, as on a composed slide. Parts
/// with boxes choose the size for their frame alone, and the names in a diagram have the sizes that its definition gives them.
pub(crate) fn beside(spec:&PartSpec,body:impl FnOnce()->Option<f64>)->Option<f64> {
    if spec.layout.is_none() || super::sizes_itself(spec) || matches!(spec.data,super::PartData::Diagram {..}) {return None;}
    body().map(|size|size.clamp(8.0,120.0))
}

/// The review notes that an edit of a part loses and its warnings, or why it failed: `PartFailure::Overflow` where the drawing for the usual page has texts
/// without room once it has the size of the part.
type Changed=std::result::Result<(Vec<crate::document::DroppedReview>, Vec<crate::export_static::RenderWarning>),super::PartFailure>;

/// The place that a slide has for a part without a layout: the region of its own layout, or the share of a page that is smaller than the usual one. A part
/// that is updated has it as long as it stands there, and on such a smaller page the place that its definition names. The second value tells whether the
/// part was drawn for it.
fn place(deck:&Deck,parts:&[PartInstance],slide_id:&str,id:&str,spec:&PartSpec,update:bool)->Option<(PartLayout,bool)> {
    let titled=|spec:&PartSpec|!spec.title.trim().is_empty();
    let place=PartLayout {show_title:titled(spec),..crate::canvas::region_of_part(deck,slide_id).or_else(||crate::canvas::place_of_part(deck,slide_id))?};
    if !update {return Some((place,false));}
    let part=parts.iter().find(|part|part.slide_id==slide_id && part.element_id==id && part.text_finish.is_none())?;
    if let Some(layout)=&part.spec.layout {
        // The band of the title comes and goes with it. Without a title before and now it stays as it is, also as an empty strip.
        let show_title=if titled(spec)==titled(&part.spec) {layout.show_title} else {titled(spec)};
        let kept=crate::canvas::lacks_room(deck) || [layout.width,layout.height]==[place.width,place.height];
        return kept.then(||(PartLayout {show_title,..layout.clone()},true));
    }
    let (_,x,y,width,height)=deck.slides.iter().find(|slide|slide.id==slide_id)?.elements.iter().find(|element|element.bounds().0==id)?.bounds();
    contained(&place,width,height).iter().zip([x,y,width,height]).all(|(middle,own)|(middle-own).abs()<0.01).then_some((place,false))
}

/// `change_in_deck` for a new part whose text may become as large as `text_up_to`: that of the slide it is composed on.
///
/// A part without a layout is drawn for the usual page and brought to its size. Where a text is clipped in that, it is drawn for the place that its slide has
/// for it, and where it does not fit there either, with boxes that are planned for texts of the least size.
#[allow(clippy::too_many_arguments)]
pub(crate) fn change_with_text(deck:&mut Deck,parts:&mut Vec<PartInstance>,slide_id:&str,id:&str,spec:&PartSpec,update:bool,text_up_to:Option<f64>,native_guard:&mut NativeRegenerationGuard<'_>)->Result<(Vec<crate::document::DroppedReview>, Vec<crate::export_static::RenderWarning>)> {
    if spec.layout.is_some() {return change_once(deck,parts,slide_id,id,spec,update,text_up_to,false,native_guard).map_err(super::PartFailure::into_error);}
    let mut placed=place(deck,parts,slide_id,id,spec,update).map(|(layout,known)|(PartSpec {layout:Some(layout),..spec.clone()},known));
    // A part that got its place when it was new keeps it, whatever its text is now.
    if let Some((placed,_))=placed.take_if(|(_,known)|*known) {
        if let Ok(changed)=change_once(deck,parts,slide_id,id,&placed,true,None,false,native_guard) {return Ok(changed);}
    }
    let clipped=match change_once(deck,parts,slide_id,id,spec,update,text_up_to,false,native_guard) {
        Err(super::PartFailure::Overflow(texts))=>super::PartFailure::Overflow(texts).into_error(),
        changed=>return changed.map_err(super::PartFailure::into_error),
    };
    if let Some((placed,_))=placed {
        let text_up_to=beside(&placed,||crate::design_tokens::resolve(deck).ok().map(|tokens|tokens.type_scale.body));
        if let Ok(changed)=change_once(deck,parts,slide_id,id,&placed,update,text_up_to,false,native_guard) {return Ok(changed);}
    }
    change_once(deck,parts,slide_id,id,spec,update,text_up_to,true,native_guard).map_err(|_|clipped)
}

/// `change_with_text` with one drawing. `planned` plans the boxes of a part without a layout for the size that its texts have in the end.
#[allow(clippy::too_many_arguments)]
fn change_once(deck:&mut Deck,parts:&mut Vec<PartInstance>,slide_id:&str,id:&str,spec:&PartSpec,update:bool,text_up_to:Option<f64>,planned:bool,native_guard:&mut NativeRegenerationGuard<'_>)->Changed {
    let recorded=parts.iter().find(|part|update && part.slide_id==slide_id && part.element_id==id);
    // A part without a place of its own is drawn for the usual page, and its corners grow with the rest of it.
    let factor=if spec.layout.is_some() {1.0} else {crate::canvas::share((f64::from(deck.width),f64::from(deck.height))).0.max(1.0)};
    let cards=PartLook::on(deck,factor);
    // A part that looks alike in every design has no look. It takes that of the cards of its slide when it becomes another preset.
    let look=recorded.and_then(|part|part.look).unwrap_or(cards);
    super::with_look(look,||change_with_look(deck,parts,slide_id,id,spec,update,text_up_to,look,planned,native_guard))
}

/// `change_once` inside `with_look`: `look` is the look that all of its drawings have.
#[allow(clippy::too_many_arguments)]
fn change_with_look(deck:&mut Deck,parts:&mut Vec<PartInstance>,slide_id:&str,id:&str,spec:&PartSpec,update:bool,text_up_to:Option<f64>,look:PartLook,planned:bool,native_guard:&mut NativeRegenerationGuard<'_>)->Changed {
    if !update && parts.len()>=128 {return Err(Error::Limit("more than 128 metadata parts".into()).into());}
    let page_index=deck.slides.iter().position(|slide|slide.id==slide_id).ok_or_else(||Error::Invalid("unknown part slide".into()))?;
    let (page,_)=crate::canvas::share((f64::from(deck.width),f64::from(deck.height)));
    let region=crate::canvas::region_of_part(deck,slide_id).filter(|_|!update);
    let found=crate::canvas::is_found(deck,slide_id,spec);
    let slide=&mut deck.slides[page_index];
    let fallback=crate::design::Theme::default();
    let existing=parts.iter().position(|part|part.slide_id==slide_id && part.element_id==id);
    let mut effective_spec=spec.clone();
    // How guided creation finished the text of the part that is updated, and the size that the part is drawn again for: the size that it has,
    // unless the definition gives it another layout.
    let mut finish=None;
    let mut entries=Vec::new();
    if !update {native_guard.settle((slide_id,id),&mut effective_spec.data,None,parts)?;}
    if update {
        let index=existing.ok_or_else(||Error::Invalid("part metadata missing".into()))?;
        if parts[index].stale {return Err(stale(&parts[index],(deck.width,deck.height)).into());}
        let current=slide.elements.iter().find(|element|element.bounds().0==id).ok_or_else(||Error::Conflict("part element missing".into()))?;
        if !render_matches(current,&parts[index].render_sha256) {return Err(Error::Conflict(format!("part metadata is stale after an earlier edit in this batch: {id} on slide {slide_id}. Update the part before that edit, or leave the edit out")).into());}
        if crate::model::element_list(std::slice::from_ref(current)).iter().any(|element|element.visual().is_some_and(|visual|visual.locked || visual.hidden)) {return Err(Error::Unsupported("unlock and show the managed part before updating".into()).into());}
        entries=native_guard.settle((slide_id,id),&mut effective_spec.data,Some(&parts[index].spec.data),parts)?;
        let same_layout=spec.layout.as_ref().is_none_or(|layout|parts[index].spec.layout.as_ref().is_some_and(|previous| [previous.x,previous.y,previous.width,previous.height]==[layout.x,layout.y,layout.width,layout.height]));
        if let (Some(rules),Element::Group {view_width,view_height,..})=(&parts[index].text_finish,current) {
            // Guided creation drew the part at its layout and then fitted it to the body of its slide: an update does the same.
            finish=Some((rules.clone(),spec.layout.as_ref().filter(|_|!same_layout).map_or((*view_width,*view_height),|layout|(layout.width,layout.height)),same_layout));
        } else if let Some(layout)=effective_spec.layout.as_mut().filter(|_|same_layout) {
            let (_,x,y,width,height)=current.bounds();
            layout.x=x;layout.y=y;layout.width=width;layout.height=height;
        }
        // Nothing to draw again, unless a text has no room in the typefaces of its slide. A description in another form still gets
        // the one that is written today, and what the definition declares about its pictures and tables comes back where it was cleared by hand.
        let theme=crate::design::slide_theme(slide,deck.design.as_ref()).unwrap_or(&fallback);
        if crate::canonical::bytes(&effective_spec)?==crate::canonical::bytes(&parts[index].spec)? && crate::layout::first_overflow(std::slice::from_ref(current),theme)?.is_none() {
            let (mut next,mut review)=(current.clone(),slide.review.clone());
            let result=rehome_review(&mut review,page_index,slide_id,&slide.title,id,&parts[index].spec,&effective_spec,current,&mut next,native_guard.record_language);
            let (_,mut declared)=crate::graphs::with_decorative_pictures(||super::enlarge::create(id,&effective_spec,theme,parts[index].text_up_to));
            let drawn:BTreeSet<_>=crate::model::element_list(std::slice::from_ref(current)).iter().map(|element|element.bounds().0).collect();
            declared.retain(|picture|drawn.contains(picture.as_str()));
            declare_decoration(&mut review,&declared);
            declare_table_headers(&mut review,&effective_spec,current);
            if review==slide.review {return Ok(Default::default());}
            slide.review=review;
            return Ok(result);
        }
        native_guard.check(slide,id)?;
    }
    // An update may keep a band that is already empty, but must not introduce one.
    if !(found || update && existing.is_some_and(|index| super::title_band_empty(&parts[index].spec))) { super::validate_title_band(spec)?; }
    let slide_theme = crate::design::slide_theme(slide,deck.design.as_ref()).unwrap_or(&fallback).clone();
    // The size that a part without a layout is brought to.
    let size=if let Some(region)=&region {let [..,width,height]=contained(region,1152.0,512.0);Some([width,height])}
        else {slide.elements.iter().find(|element|update && element.bounds().0==id).and_then(|element|match element {Element::Group {view_width,view_height,..}=>Some([*view_width,*view_height]),_=>None})};
    let hint=match (&finish,size) {
        (Some((rules,(width,height),_)),_)=>crate::guided::finish_hint(rules,&effective_spec,*width,*height),
        (None,Some([width,height])) if planned=>Some(super::TextHint {floor:8.0,line_spacing:crate::rich_text::OPEN,paragraph_spacing:0.0,horizontal:width/1152.0,vertical:height/512.0}),
        _=>None,
    };
    let text_up_to=text_up_to.or_else(||existing.and_then(|index|parts[index].text_up_to));
    let (created,mut declared)=crate::graphs::with_decorative_pictures(||super::with_text_hint(hint,||super::enlarge::create(id,&effective_spec,&slide_theme,text_up_to)));
    let (mut element,locations)=created.map_err(super::PartFailure::into_error)?;
    // Drawings that were given up for this one have noted their icons as well.
    declared.retain(|picture|crate::model::element_list(std::slice::from_ref(&element)).iter().any(|drawn|drawn.bounds().0==picture.as_str()));
    let is_diagram = matches!(effective_spec.data, super::PartData::Diagram { .. } | super::PartData::Swimlane { .. } | super::PartData::Architecture { .. });
    // On a page that is larger than the usual one all of a part without a layout is larger, its text included. In the region of a layout it grows as far as it
    // has room, and an update finds the size that the part got when it was new.
    let mut larger = false;
    if let (true, Element::Group { view_width, view_height, .. }) = (page > 1.0 && effective_spec.layout.is_none() && finish.is_none(), &element) {
        let (across, down) = match (&region, size) {
            (Some(region), _) => { let [.., width, _] = contained(region, *view_width, *view_height); (width / view_width, width / view_width) }
            (None, Some([width, height])) => (width / view_width, height / view_height),
            (None, None) => (page, page),
        };
        larger = across > 1.0 && (across - down).abs() < 1e-6;
        if larger { crate::canvas::enlarge(&mut element, across); }
    }
    if let (None, Some(region), Element::Group { x, y, width, height, .. }) = (&effective_spec.layout, &region, &mut element) {
        [*x, *y, *width, *height] = contained(region, *width, *height);
        let target = (*width, *height);
        if !larger {
            // Scaling the part into the region scaled the padding of its cards with it: every kind of part gets the 8px floor back where
            // its text still fits (issues 98 and 144), as guided creation does after fitting a part into the body frame.
            resize_canvas(&mut element, target.0, target.1);
            crate::graphs::restore_part_padding(&mut element, is_diagram, &slide_theme)?;
        }
        let overflows = super::layout_overflows(&element, &slide_theme)?;
        if !overflows.is_empty() { return Err(super::PartFailure::Overflow(super::part_overflow_details(&effective_spec.preset, overflows, &locations))); }
    }
    if finish.is_none() {
        super::end_lines(&mut element,&effective_spec,&slide_theme)?;
        // The label and the detail of a node are one text by now, in the frame of its shape. A diagram that an export would refuse for that is refused here.
        if is_diagram && native_guard.measured {
            if let Some(overflow)=super::layout_overflow(&element,&slide_theme)? {return Err(Error::Invalid(super::frame_clipping_message(&overflow,&locations)).into());}
        }
    }
    let native_sha256=match existing {Some(index)=>parts[index].native_sha256.clone(),None=>native_guard.in_the_place(slide_id,id)?};
    if native_sha256.is_some() && finish.is_none() { explicit_native_padding(&mut element); }
    let mut dropped = Vec::new();
    let mut warnings = Vec::new();
    if update {
        let index=existing.ok_or_else(||Error::Invalid("part metadata missing".into()))?;
        if parts[index].stale {return Err(stale(&parts[index],(deck.width,deck.height)).into());}
        let target_frame = slide.elements.iter().find(|element| element.bounds().0 == id)
            .ok_or_else(|| Error::Conflict("part element missing".into()))?
            .clone();
        if let Some((rules,(width,height),same_layout))=&finish {
            crate::guided::finish_part(&mut element,id,&effective_spec,rules,*width,*height,&slide_theme)?;
            // Only after the fit, which must not scale the padding that a shape has by default.
            if native_sha256.is_some() { explicit_native_padding(&mut element); }
            if let (true,Element::Group{x,y,width,height,..})=(*same_layout,&mut element) {let bounds=target_frame.bounds();*x=bounds.1;*y=bounds.2;*width=bounds.3;*height=bounds.4;}
            if let Some(message)=crate::guided::finished_overflow(slide_id,&element,&effective_spec,rules,&locations,&slide_theme)? {return Err(Error::Invalid(message).into());}
        } else if effective_spec.layout.is_none() {
            if let (Some([width, height]), false) = (size, larger) {
                let kept=resize_canvas(&mut element, width, height);
                super::settle_fitted(id,&effective_spec,&mut element,&kept,&slide_theme)?;
            }
            if let Element::Group{x,y,width,height,..}=&mut element {let bounds=target_frame.bounds();*x=bounds.1;*y=bounds.2;*width=bounds.3;*height=bounds.4;}
            // The part is drawn again at its canvas size and scaled into the frame it has, so the padding floor is restored again too.
            if !larger { crate::graphs::restore_part_padding(&mut element, is_diagram, &slide_theme)?; }
            let overflows = super::layout_overflows(&element, &slide_theme)?;
            if !overflows.is_empty() { return Err(super::PartFailure::Overflow(super::part_overflow_details(&effective_spec.preset, overflows, &locations))); }
        }
        let current=slide.elements.iter_mut().find(|element|element.bounds().0==id).ok_or_else(||Error::Conflict("part element missing".into()))?;
        // Settings made for the children stay with those that are drawn again, and go with the others.
        let (d, w) = rehome_review(&mut slide.review,page_index,slide_id,&slide.title,id,&parts[index].spec,&effective_spec,current,&mut element,native_guard.record_language);
        dropped = d;
        warnings = w;
        if let (super::PartData::Diagram {graph:before},super::PartData::Diagram {graph:after})=(&parts[index].spec.data,&effective_spec.data) {
            warnings.extend(crate::graphs::renumbered(before,after).map(|message|crate::export_static::RenderWarning::on_slide("GRAPH_IDS_RENUMBERED",page_index,id,message)));
        }
        warnings.extend(entries.into_iter().map(|(code,message)|crate::export_static::RenderWarning::on_slide(code,page_index,id,message)));
        declare_decoration(&mut slide.review,&declared);
        declare_table_headers(&mut slide.review,&effective_spec,&element);
        *current=element.clone();
    } else {
        if existing.is_some() || slide.elements.iter().any(|element|element.bounds().0==id) {return Err(Error::Conflict("part identity already exists".into()).into());}
        slide.elements.push(element.clone());
        declare_decoration(&mut slide.review,&declared);
        declare_table_headers(&mut slide.review,&effective_spec,&element);
    }
    let look=look.recorded(&effective_spec);
    let instance=PartInstance {slide_id:slide_id.into(),element_id:id.into(),spec:effective_spec,render_sha256:render_hash(&element)?,native_sha256,stale:false,text_finish:finish.map(|(rules,..)|rules),text_up_to,look,scaled:None};
    if let Some(index)=existing {parts[index]=instance;} else {parts.push(instance);}
    Ok((dropped, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing of a part goes with its canvas as everything does that is scaled, and has limits of its own: a frame says no less than 8 px, a run that is
    /// smaller stays as it is, no line gets thinner than half a pixel, and a marker keeps its form.
    #[test]
    fn a_drawing_is_scaled_with_its_canvas_and_stays_readable() {
        let format = |size: f64| json!({"padding":{"left":8,"right":8,"top":4,"bottom":4},"paragraphs":[{"bullet":"bullet","margin_left":171450,"indent":-171450,"tabs":[{"position":381000}],"space_after":{"kind":"points","value":600},"runs":[{"text":"Words","style":{"font_size":size}}]}]});
        let shape = |id: &str, frame: [f64; 4], stroke: f64, size: f64| json!({"type":"shape","id":id,"x":frame[0],"y":frame[1],"width":frame[2],"height":frame[3],"preset":"rect","fill":"@lt2","stroke":"@dk1","stroke_width":stroke,"text":"Words","font_size":10,"color":"@dk1","bold":false,"format":format(size)});
        let mut turned = shape("turned", [20.0, 40.0, 24.0, 24.0], 2.0, 300.0);
        turned["rotation"] = json!(90);
        let mut drawing: Element = serde_json::from_value(json!({"type":"group","id":"part","x":5,"y":6,"width":400,"height":200,"view_width":400,"view_height":200,"children":[
            shape("card", [0.0, 0.0, 160.0, 40.0], 0.75, 24.0), shape("bare", [0.0, 50.0, 160.0, 40.0], 0.0, 6.0),
            {"type":"group","id":"inner","x":200,"y":0,"width":200,"height":100,"view_width":200,"view_height":100,"children":[shape("marker", [100.0, 40.0, 24.0, 24.0], 2.0, 300.0), turned]},
            {"type":"table","id":"table","x":0,"y":120,"width":200,"height":80,"rows":[["Words"]],"font_size":20,"format":{"cells":[{"row":0,"column":0,"style":{"text_format":{"paragraphs":format(24.0)["paragraphs"]}}}]}},
        ]})).unwrap();
        let kept = resize_canvas(&mut drawing, 200.0, 200.0);
        let drawn = serde_json::to_value(&drawing).unwrap();
        let found = |id: &str| crate::model::element_list(std::slice::from_ref(&drawing)).into_iter().find(|element| element.bounds().0 == id).map(|element| serde_json::to_value(element).unwrap()).unwrap();
        let frame = |element: &serde_json::Value| ["x", "y", "width", "height"].map(|field| element[field].as_f64().unwrap());
        assert_eq!((frame(&drawn), &drawn["view_width"], &drawn["view_height"]), ([5.0, 6.0, 400.0, 200.0], &json!(200.0), &json!(200.0)), "the caller places the part");
        let (card, bare, marker) = (found("card"), found("bare"), found("marker"));
        assert_eq!((frame(&card), &card["font_size"], &card["stroke_width"]), ([0.0, 0.0, 80.0, 40.0], &json!(8.0), &json!(0.5)));
        assert_eq!(card["format"]["padding"], json!({"left":4.0,"right":4.0,"top":4.0,"bottom":4.0}));
        assert_eq!(bare["stroke_width"], 0.0, "what has no line gets none");
        // It is as wide as high in the middle of its place, which is 12 px wide and 24 px high now.
        assert_eq!((frame(&marker), kept.places["marker"]), ([50.0, 46.0, 12.0, 12.0], [50.0, 40.0, 12.0, 24.0]));
        assert_eq!(marker["format"]["padding"], json!({"left":4.0,"right":4.0,"top":2.0,"bottom":2.0}));
        // The same holds for one on its side, whose width goes along the height of the canvas.
        let turned = found("turned");
        assert_eq!((frame(&turned), &turned["format"]["padding"]), ([10.0, 46.0, 12.0, 12.0], &marker["format"]["padding"]));
        for (element, size) in [(&card["format"], 12.0), (&bare["format"], 6.0), (&marker["format"], 150.0), (&found("table")["format"]["cells"][0]["style"]["text_format"], 12.0)] {
            let paragraph = &element["paragraphs"][0];
            assert_eq!(paragraph["runs"][0]["style"]["font_size"], size, "{element}");
            assert_eq!((&paragraph["margin_left"], &paragraph["indent"], &paragraph["tabs"][0]["position"], &paragraph["space_after"]["value"]), (&json!(85725), &json!(-85725), &json!(190500), &json!(300)), "{element}");
        }
    }
}
