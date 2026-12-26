use crate::{
    document::Document,
    export_static::{Owner, RenderWarning},
    model::{element_list, Deck, Element, PlaceholderKind},
    native::{self, NativeDeck, NativePart, P},
    package::Package,
    reading::Reading,
    Error, Result,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{cell::RefCell, collections::{BTreeMap, BTreeSet, VecDeque}, sync::Arc};

const MAX_ORIGINS: usize = 8;
const MAX_METADATA_BYTES: usize = 2 * crate::limits::MIB;

#[derive(Default, Serialize)]
struct ProjectionIndex {
    slides: BTreeMap<String, ProjectionPart>,
    layouts: BTreeMap<String, ProjectionPart>,
    masters: BTreeMap<String, ProjectionPart>,
    /// The themes and the layouts of the file, without what its slides show.
    places: Option<Deck>,
}

#[derive(Default, Serialize)]
struct ProjectionPart {
    path: String,
    missing: Vec<String>,
    /// Those of them that stand on the page and not in a group.
    loose: Vec<String>,
    hide_master_graphics: bool,
    unsupported_color_mapping: bool,
    near: Near,
    effects: crate::template_effects::Effects,
}

/// What of a part the deck has only nearly: the styles of its texts, those of its shapes, and the background that it states, as the deck
/// has it, with what that leaves out.
#[derive(Default, Serialize)]
struct Near { texts: Vec<&'static str>, shapes: Vec<&'static str>, background: Option<(String, Option<&'static str>)> }

impl Near {
    fn of(source: &NativeDeck, path: &str) -> Self {
        Self {
            texts: source.text_losses.get(path).into_iter().flatten().map(|loss| loss.name()).collect(),
            shapes: source.shape_losses.get(path).into_iter().flatten().map(|loss| loss.name()).collect(),
            background: source.backgrounds.get(path).map(|(value, loss)| (value.clone(), loss.map(|loss| loss.name()))),
        }
    }
}

struct CacheEntry {
    hash: String,
    index: Arc<ProjectionIndex>,
    metadata_bytes: usize,
}

thread_local! {
    static CACHE: RefCell<VecDeque<CacheEntry>> = const { RefCell::new(VecDeque::new()) };
}

fn cached(hash: &str) -> Option<Arc<ProjectionIndex>> {
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let position = cache.iter().position(|entry| entry.hash == hash)?;
        let entry = cache.remove(position)?;
        let index = Arc::clone(&entry.index);
        cache.push_back(entry);
        Some(index)
    })
}

fn store(hash: String, index: ProjectionIndex) -> Result<Arc<ProjectionIndex>> {
    let metadata_bytes = serde_json::to_vec(&index)?.len();
    let index = Arc::new(index);
    if metadata_bytes <= MAX_METADATA_BYTES {
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            while cache.len() >= MAX_ORIGINS
                || cache.iter().map(|entry| entry.metadata_bytes).sum::<usize>() + metadata_bytes > MAX_METADATA_BYTES
            {
                cache.pop_front();
            }
            cache.push_back(CacheEntry { hash, index: Arc::clone(&index), metadata_bytes });
        });
    }
    Ok(index)
}

fn part(package: &Package, source: &NativeDeck, binding: &NativePart, elements: &[Element], design: bool) -> Result<ProjectionPart> {
    let parsed = crate::pptx::parse(package.text(&binding.path)?)?;
    let root = parsed.root_element();
    let tree = native::child(root, P, "cSld").and_then(|node| native::child(node, P, "spTree"))
        .ok_or_else(|| Error::Invalid("native projection shape tree missing".into()))?;
    let projected: BTreeSet<_> = element_list(elements).into_iter().map(|element| element.bounds().0).collect();
    let identities: BTreeMap<_, _> = binding.nodes.iter().map(|(id, numeric)| (numeric.as_str(), id.as_str())).collect();
    let (mut missing, mut loose) = (BTreeSet::new(), BTreeSet::new());
    for container in tree.children().filter(|node| node.is_element()) {
        let container = crate::interactive::office::static_fallback(container).unwrap_or(container);
        for node in container.descendants().filter(|node| native::is_shape(*node)) {
            let Some(id) = native::properties(node).and_then(|properties| properties.attribute("id"))
                .and_then(|numeric| identities.get(numeric)).copied() else { continue; };
            if projected.contains(id) { continue; }
            if node.ancestors().filter(|ancestor| native::is_shape(*ancestor))
                .any(|ancestor| native::properties(ancestor).is_some_and(|properties| matches!(properties.attribute("hidden"), Some("1" | "true"))))
            { continue; }
            if design && native::placeholder(node).is_some_and(|placeholder| matches!(
                placeholder.kind, PlaceholderKind::Date | PlaceholderKind::Footer | PlaceholderKind::SlideNumber
            )) { continue; }
            if !node.ancestors().skip(1).any(native::is_shape) { loose.insert(id.to_owned()); }
            missing.insert(id.to_owned());
        }
    }
    Ok(ProjectionPart {
        path: binding.path.clone(), missing: missing.into_iter().collect(), loose: loose.into_iter().collect(),
        hide_master_graphics: matches!(root.attribute("showMasterSp"), Some("0" | "false")),
        unsupported_color_mapping: native::part_color_map_unsupported(package, &binding.path),
        near: Near::of(source, &binding.path),
        effects: crate::template_effects::read(package, &binding.path)?,
    })
}

fn build(package: &Package, source: &NativeDeck) -> Result<ProjectionIndex> {
    let mut index = ProjectionIndex { places: source.differs.then(|| crate::environment::bare(&source.deck)), ..Default::default() };
    for binding in &source.slides {
        let slide = source.deck.slides.iter().find(|slide| slide.id == binding.id)
            .ok_or_else(|| Error::Invalid("native projection slide missing".into()))?;
        index.slides.insert(binding.id.clone(), part(package, source, binding, &slide.elements, false)?);
    }
    if let Some(design) = &source.deck.design {
        for binding in &source.layouts {
            let layout = design.layouts.iter().find(|layout| layout.id == binding.id)
                .ok_or_else(|| Error::Invalid("native projection layout missing".into()))?;
            index.layouts.insert(binding.id.clone(), part(package, source, binding, &layout.elements, true)?);
        }
        for binding in &source.masters {
            let master = design.masters.iter().find(|master| master.id == binding.id)
                .ok_or_else(|| Error::Invalid("native projection master missing".into()))?;
            index.masters.insert(binding.id.clone(), part(package, source, binding, &master.elements, true)?);
        }
    }
    Ok(index)
}

// Native verification already reads the origin, including in one-request CLI processes.
/// `sha256` is the digest of the bytes that `package` was opened from.
pub(crate) fn remember(sha256: &str, reading: Reading, package: &Package, source: &NativeDeck) -> Result<()> {
    let key = key(sha256, reading);
    if cached(&key).is_none() { store(key, build(package, source)?)?; }
    Ok(())
}

/// Two documents of the same file can hold different readings of it.
fn key(sha256: &str, reading: Reading) -> String { format!("{sha256}/{}", if reading == Reading::Second { "second" } else { "first" }) }

fn append_warning(part: &ProjectionPart, page_index: usize, warnings: &mut Vec<RenderWarning>) {
    let missing = &part.missing;
    if missing.is_empty() { return; }
    let message = if missing.len() == 1 {
        format!("Native object {} in {} is retained in the PPTX but has no editing projection and is not drawn in this preview; inspect it in Office", missing[0], part.path)
    } else {
        let examples = missing.iter().take(4).map(|id| id.as_str()).collect::<Vec<_>>().join(", ");
        let rest = missing.len().saturating_sub(4);
        let more = if rest > 0 { format!("; {rest} more") } else { String::new() };
        format!("{} native objects in {} are retained in the PPTX but have no editing projection and are not drawn in this preview. Example IDs (lexicographic): {examples}{more}. Inspect the source part in Office; shared design parts are reported once per selected page batch.", missing.len(), part.path)
    };
    warnings.push(RenderWarning {
        code: "NATIVE_OBJECT_NOT_PREVIEWED".into(), page_index,
        element_id: if missing.len() == 1 { missing[0].to_string() } else { String::new() },
        element_ids: Vec::new(),
        scope: None,
        message,
    });
}

fn append_color_warning(part: &ProjectionPart, page_index: usize, seen: &mut BTreeSet<String>, warnings: &mut Vec<RenderWarning>) {
    if part.unsupported_color_mapping && seen.insert(part.path.clone()) {
        warnings.push(RenderWarning { code: "NATIVE_COLOR_MAPPING_UNSUPPORTED".into(), page_index, element_id: String::new(), element_ids: Vec::new(), scope: None, message: native::color_mapping_warning(&part.path) });
    }
}

/// What some pages show only nearly, one of each kind for all of them: most of it comes from a theme or a master and would be reported for every
/// text and every shape. `first` is the first of the pages that show it, and `pages` their number.
#[derive(Default)]
struct Approximation { first: usize, pages: usize, names: BTreeSet<&'static str> }

impl Approximation {
    fn add(&mut self, page: usize, names: impl IntoIterator<Item = &'static str>) {
        let mut names = names.into_iter().peekable();
        if names.peek().is_none() { return; }
        if self.pages == 0 { self.first = page; }
        self.pages += 1;
        self.names.extend(names);
    }
}

/// The codes and messages of `approximated`, in its order.
fn messages(found: &[Approximation; 3]) -> Vec<(usize, &'static str, String)> {
    let slides = |count: usize| if count == 1 { "1 slide".to_owned() } else { format!("{count} slides") };
    let text = |names: &str, _: usize| format!("the texts of this presentation have styles that AISlide does not model ({names}); they are drawn without them or with the nearest style, and the PPTX keeps them");
    let shape = |names: &str, count: usize| format!("shapes on {} have styles that AISlide does not model ({names}); they are drawn without them or with the nearest look, and the PPTX keeps them", slides(count));
    let background = |names: &str, count: usize| format!("the background of {} is not one plain color ({names}); it is drawn and checked in the one color that comes nearest, and the PPTX keeps it", slides(count));
    let kinds: [(&'static str, &dyn Fn(&str, usize) -> String); 3] = [("TEXT_STYLE_APPROXIMATED", &text), ("SHAPE_STYLE_APPROXIMATED", &shape), ("BACKGROUND_APPROXIMATED", &background)];
    kinds.into_iter().zip(found).filter(|(_, found)| found.pages > 0).map(|((code, message), found)| (found.first, code, message(&found.names.iter().copied().collect::<Vec<_>>().join(", "), found.pages))).collect()
}

/// The texts, the shapes and the backgrounds of `pages` that show only nearly. `part` finds a slide, a layout or a master by its ID, and
/// `shown` has those that show otherwise in this deck than in the file.
fn approximated<'a>(deck: &Deck, pages: &[usize], shown: Option<&crate::environment::Shown>, part: impl Fn(usize, &str) -> Option<&'a Near>) -> Result<[Approximation; 3]> {
    let mut found = [Approximation::default(), Approximation::default(), Approximation::default()];
    for &page in pages {
        let slide = deck.slides.get(page).ok_or_else(|| Error::Invalid("projection warning page index out of range".into()))?;
        let layout = deck.design.as_ref().and_then(|design| slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id)).or_else(|| design.layouts.first()));
        let master = deck.design.as_ref().zip(layout).and_then(|(design, layout)| design.masters.iter().find(|master| master.id == layout.master_id));
        let parts = [part(0, slide.native_source_id.as_deref().unwrap_or(&slide.id)), layout.and_then(|layout| part(1, &layout.id)), master.and_then(|master| part(2, &master.id))];
        let ids = [Some(&slide.id), layout.map(|layout| &layout.id), master.map(|master| &master.id)];
        found[0].add(page, parts.iter().flatten().flat_map(|part| part.texts.iter().copied()).collect::<BTreeSet<_>>());
        let visible = [true, !slide.hide_master_graphics, !slide.hide_master_graphics && layout.is_none_or(|layout| !layout.hides_master())];
        found[1].add(page, parts.iter().zip(visible).filter(|(_, shown)| *shown).filter_map(|(part, _)| *part).flat_map(|part| part.shapes.iter().copied()).collect::<BTreeSet<_>>());
        // The first of the three that has a background gives the page its own. One that is not as it was read has been set since, to a plain color.
        let states = [(!slide.inherit_background).then_some(slide.background.as_str()), layout.and_then(|layout| layout.background.as_deref()), master.map(|master| master.background.as_str())];
        if let Some((value, kind)) = states.into_iter().zip(0..).find_map(|(value, kind)| Some((value?, kind))) {
            let here = shown.zip(ids[kind]).and_then(|(shown, id)| shown.background(kind, id));
            found[2].add(page, parts[kind].and_then(|part| part.background.as_ref()).filter(|(read, _)| here.unwrap_or(read) == value).and_then(|(_, loss)| *loss));
        }
    }
    Ok(found)
}

/// What opening a presentation says about the styles that the deck has only nearly.
pub(crate) fn approximations(source: &NativeDeck) -> Result<Vec<String>> {
    let parts = [&source.slides, &source.layouts, &source.masters].map(|bindings| bindings.iter().map(|binding| (binding.id.as_str(), Near::of(source, &binding.path))).collect::<BTreeMap<_, _>>());
    let pages: Vec<_> = (0..source.deck.slides.len()).collect();
    Ok(messages(&approximated(&source.deck, &pages, None, |kind, id| parts[kind].get(id))?).into_iter().map(|(_, code, message)| format!("{code}: {message}")).collect())
}

fn origin_index(document: &Document) -> Result<Option<Arc<ProjectionIndex>>> {
    let Some(origin) = document.origin.as_ref().filter(|origin| origin.native) else { return Ok(None); };
    let reading = Reading::of(origin);
    if let Some(index) = cached(&key(&origin.sha256, reading)) { return Ok(Some(index)); }
    let decoded = crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("native origin encoding".into()))?);
    if decoded.sha256() != origin.sha256 { return Err(Error::Conflict("import origin hash mismatch".into())); }
    let (package, source) = decoded.native_for(reading)?;
    Ok(Some(store(key(&origin.sha256, reading), build(&package, &source)?)?))
}

pub(crate) fn warnings(document: &Document, pages: &[usize]) -> Result<Vec<RenderWarning>> {
    let Some(index) = origin_index(document)? else { return Ok(Vec::new()); };
    let moved = index.places.as_ref().is_some_and(|places| !crate::environment::Environment::of(places, &document.deck).is_empty());
    let shown = document.origin.as_ref().filter(|origin| moved && Reading::of(origin) == Reading::Second).map(|origin| {
        let decoded = crate::origin_cache::Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("native origin encoding".into()))?);
        let (_, source) = decoded.native()?;
        crate::environment::shown(&decoded, &source, &document.deck)
    }).transpose()?.flatten();
    selected_warnings(&document.deck, pages, &index, shown.as_deref())
}

/// What a change of the page size does not reach: the objects that the deck does not have. The file keeps them where they are and as large as they are. One that
/// stands in a group goes with the group. Names those of a layout or a master once, with the first slide on it. One that no slide uses yet has its own content
/// scaled as well, and somebody may take it later.
pub(crate) fn unresized(document: &Document) -> Result<Vec<RenderWarning>> {
    let Some(index) = origin_index(document)? else { return Ok(Vec::new()); };
    let deck = &document.deck;
    let mut parts: Vec<(usize, &ProjectionPart, Owner)> = Vec::new();
    for (page, slide) in deck.slides.iter().enumerate() {
        parts.extend(index.slides.get(slide.native_source_id.as_deref().unwrap_or(&slide.id)).map(|part| (page, part, Owner::slide(page))));
        let Some(design) = &deck.design else { continue; };
        let Some(layout) = design.layouts.iter().find(|layout| slide.layout_id.as_ref() == Some(&layout.id)).or_else(|| design.layouts.first()) else { continue; };
        let master = design.masters.iter().find(|master| master.id == layout.master_id);
        let shared = [
            index.layouts.get(&layout.id).map(|part| (part, Owner::shared("layout", &layout.id, &layout.name))),
            master.and_then(|master| Some((index.masters.get(&master.id)?, Owner::shared("master", &master.id, &master.name)))),
        ];
        for (part, owner) in shared.into_iter().flatten() {
            if !parts.iter().any(|(_, known, _)| known.path == part.path) { parts.push((page, part, owner)); }
        }
    }
    let layouts = deck.design.iter().flat_map(|design| &design.layouts).filter_map(|layout| Some((index.layouts.get(&layout.id)?, Owner::shared("layout", &layout.id, &layout.name))));
    let masters = deck.design.iter().flat_map(|design| &design.masters).filter_map(|master| Some((index.masters.get(&master.id)?, Owner::shared("master", &master.id, &master.name))));
    for (part, Owner { scope, words }) in layouts.chain(masters) {
        if !parts.iter().any(|(_, known, _)| known.path == part.path) { parts.push((0, part, Owner { scope, words: format!("{words}, which no slide uses,") })); }
    }
    Ok(parts.into_iter().filter(|(_, part, _)| !part.loose.is_empty()).take(256).map(|(page_index, part, owner)| {
        let (names, count) = (part.loose.iter().take(4).map(String::as_str).collect::<Vec<_>>().join(", "), part.loose.len());
        let rest = if count > 4 { format!(" and {} more", count - 4) } else { String::new() };
        let kept = if count == 1 { "is not read by AISlide, so it keeps the place and the size that it had; move and resize it in PowerPoint" }
            else { "are not read by AISlide, so they keep the places and the sizes that they had; move and resize them in PowerPoint" };
        RenderWarning { code: "NATIVE_OBJECT_NOT_RESIZED".into(), page_index, element_id: if count == 1 { names.clone() } else { String::new() }, element_ids: Vec::new(), scope: Some(owner.scope), message: format!("{names}{rest} {} {kept}", owner.words) }
    }).collect())
}

/// Where a transition or animations that a slide shows are set.
#[derive(Clone, Debug)]
pub(crate) struct EffectSource { pub scope: &'static str, pub id: String, pub name: String }

/// The transition a slide shows in a slide show and the parts that set animations, read from the package the document was opened from.
#[derive(Debug)]
pub(crate) struct PageEffects { pub page_index: usize, pub transition: Option<(crate::template_effects::Transition, EffectSource)>, pub animations: Vec<EffectSource> }

/// A slide's own transition wins, else its layout's, else its master's, as PowerPoint inherits it. An explicit transition without an effect
/// overrides what would be inherited. Animations are listed wherever they are set; their inheritance is not asserted.
pub(crate) fn effects(document: &Document, pages: &[usize]) -> Result<Vec<PageEffects>> {
    let Some(index) = origin_index(document)? else { return Ok(Vec::new()); };
    let deck = &document.deck;
    let mut result = Vec::new();
    for &page in pages {
        let slide = deck.slides.get(page).ok_or_else(|| Error::Invalid("projection effects page index out of range".into()))?;
        let source_id = slide.native_source_id.as_deref().unwrap_or(&slide.id);
        let mut sources = Vec::new();
        if let Some(part) = index.slides.get(source_id) { sources.push((EffectSource { scope: "slide", id: slide.id.clone(), name: slide.title.clone() }, &part.effects)); }
        let layout = deck.design.as_ref().and_then(|design| {
            slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id)).or_else(|| design.layouts.first())
        });
        if let (Some(design), Some(layout)) = (&deck.design, layout) {
            if let Some(part) = index.layouts.get(&layout.id) { sources.push((EffectSource { scope: "layout", id: layout.id.clone(), name: layout.name.clone() }, &part.effects)); }
            if let Some(part) = index.masters.get(&layout.master_id) {
                let name = design.masters.iter().find(|master| master.id == layout.master_id).map(|master| master.name.clone()).unwrap_or_default();
                sources.push((EffectSource { scope: "master", id: layout.master_id.clone(), name }, &part.effects));
            }
        }
        let transition = sources.iter().find_map(|(source, effects)| effects.transition.clone().map(|transition| (transition, source.clone())));
        let animations = sources.iter().filter(|(_, effects)| effects.animations).map(|(source, _)| source.clone()).collect();
        result.push(PageEffects { page_index: page, transition, animations });
    }
    Ok(result)
}

fn selected_warnings(deck: &Deck, pages: &[usize], index: &ProjectionIndex, shown: Option<&crate::environment::Shown>) -> Result<Vec<RenderWarning>> {
    let mut warnings = Vec::new();
    let mut seen = BTreeSet::new();
    let mut seen_colors = BTreeSet::new();
    for &page in pages {
        let slide = deck.slides.get(page).ok_or_else(|| Error::Invalid("projection warning page index out of range".into()))?;
        let source_id = slide.native_source_id.as_deref().unwrap_or(&slide.id);
        if let Some(part) = index.slides.get(source_id) { append_warning(part, page, &mut warnings); append_color_warning(part, page, &mut seen_colors, &mut warnings); }
        let layout = deck.design.as_ref().and_then(|design| {
            slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id)).or_else(|| design.layouts.first())
        });
        if let Some(layout) = layout {
            let source_layout = index.layouts.get(&layout.id);
            let source_master = index.masters.get(&layout.master_id);
            if let Some(part) = source_layout {
                append_color_warning(part, page, &mut seen_colors, &mut warnings);
                if !slide.hide_master_graphics && seen.insert(part.path.as_str()) { append_warning(part, page, &mut warnings); }
            }
            if let Some(part) = source_master { append_color_warning(part, page, &mut seen_colors, &mut warnings); }
            if !slide.hide_master_graphics && source_layout.is_none_or(|part| !part.hide_master_graphics) {
                if let Some(part) = source_master {
                    if seen.insert(part.path.as_str()) { append_warning(part, page, &mut warnings); }
                }
            }
        }
    }
    let near = |kind: usize, id: &str| [&index.slides, &index.layouts, &index.masters][kind].get(id).map(|part| &part.near);
    for (page_index, code, message) in messages(&approximated(deck, pages, shown, near)?) { warnings.push(RenderWarning { code: code.into(), page_index, element_id: String::new(), element_ids: Vec::new(), scope: None, message }); }
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_origin_inventory_is_reused_without_entering_document_content() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        let generated = crate::editing::create("projection-cache".into(), "Synthetic cache".into()).unwrap();
        let bytes = crate::pptx::export_pptx(&generated.deck).unwrap();
        let opened = crate::document::open_presentation("projection-cache".into(), bytes).unwrap();
        let document: Document = serde_json::from_value(opened["document"].clone()).unwrap();
        let hash = &key(&document.origin.as_ref().unwrap().sha256, Reading::First);
        let first = cached(hash).expect("native verification primes the inventory");
        assert!(warnings(&document, &[0]).unwrap().is_empty());
        crate::document::verify(&document).unwrap();
        assert!(Arc::ptr_eq(&first, &cached(hash).unwrap()));
        assert!(!serde_json::to_string(&document).unwrap().contains("projection_index"));
        let mut forged = document;
        forged.origin.as_mut().unwrap().base64 = STANDARD.encode(b"not the verified package");
        assert!(crate::document::verify(&forged).is_err());
    }

    #[test]
    fn inventory_cache_evicts_by_origin_count_and_metadata_bytes() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        for index in 0..MAX_ORIGINS {
            store(format!("origin-{index}"), ProjectionIndex::default()).unwrap();
        }
        assert!(cached("origin-0").is_some());
        store("next-origin".into(), ProjectionIndex::default()).unwrap();
        assert!(cached("origin-0").is_some());
        assert!(cached("origin-1").is_none());
        for index in 0..MAX_ORIGINS {
            let mut inventory = ProjectionIndex::default();
            inventory.masters.insert("master".into(), ProjectionPart {
                path: "ppt/slideMasters/slideMaster1.xml".into(),
                missing: vec!["x".repeat(MAX_METADATA_BYTES / 3)], ..Default::default()
            });
            store(format!("sized-{index}"), inventory).unwrap();
        }
        CACHE.with(|cache| {
            let cache = cache.borrow();
            assert!(cache.len() < MAX_ORIGINS);
            assert!(cache.iter().map(|entry| entry.metadata_bytes).sum::<usize>() <= MAX_METADATA_BYTES);
        });
        let mut oversized = ProjectionIndex::default();
        oversized.masters.insert("master".into(), ProjectionPart {
            path: "ppt/slideMasters/slideMaster1.xml".into(),
            missing: vec!["x".repeat(MAX_METADATA_BYTES)], ..Default::default()
        });
        let retained = store("oversized".into(), oversized).unwrap();
        assert_eq!(retained.masters["master"].missing[0].len(), MAX_METADATA_BYTES);
        assert!(cached("oversized").is_none());
    }
}
