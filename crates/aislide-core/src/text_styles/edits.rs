//! What an edit of an opened deck means for the style of its texts (`complete_edits`). The model holds what a text shows, and a part of that
//! comes from its layout and its master. So after an edit
//!
//! - a text that was changed or is new gets what it leaves open and inherits (`settle`);
//! - a text whose parents changed shows what its file will show: what it states itself as before, and the rest from its new parents. Those
//!   change with another layout of the slide, with an edit of the layout or its master, and with another master of the layout.
//!
//! What a text states itself stands in the file of the deck before the edit (`Saved`), and what its new parents give it in the package that a
//! save makes of the edited masters and layouts (`native::DesignDraft`). Both are read as an opened file is, so the writer finds nothing left
//! to write into a text that only its parents changed.

use super::*;
use crate::{design::{Design, SlideLayout, inherit, master_theme, rescale, restyled_layouts, restyled_masters, slide_theme}, native::{self, DesignDraft, NativeDeck, NativePart}, origin_cache::Origin, parts::state::PartInstance, reading::Reading};
use roxmltree::Document;

/// A package whose masters and layouts give texts their style, with the part of each layout.
struct Stage { package: Package, layouts: BTreeMap<String, String>, styles: TextStyles }

impl Stage {
    fn new(package: Package, layouts: &[NativePart]) -> Self {
        Self { package, layouts: layouts.iter().map(|part| (part.id.clone(), part.path.clone())).collect(), styles: TextStyles::default() }
    }

    /// What a layout gives a text of a slide, in the active color map.
    fn chain(&self, layout: &str, placeholder: Option<(Class, u32)>) -> Rc<Chain> { self.styles.chain(&self.package, Place::Slide(Some(layout.to_owned())), placeholder) }
}

/// The file of the deck before the edit, with the part of each of its slides.
struct Saved { stage: Stage, slides: Vec<String> }

impl Saved {
    fn of(opened: &Origin, native: &NativeDeck, parts: &[PartInstance], before: &Deck) -> Result<Self> {
        let bytes = native::save_origin(opened, Reading::Second, before, parts)?;
        let mut stage = Stage::new(if std::sync::Arc::ptr_eq(&bytes, opened.bytes()) { opened.package()? } else { Package::open_shared(bytes)? }, &native.layouts);
        let main = crate::pptx::relationship_targets(&stage.package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
        if let Some(identities) = crate::native_design::read_identities(&stage.package, &main)? { stage.layouts.extend(identities.layouts); }
        let slides = crate::pptx::slide_paths(&stage.package)?;
        Ok(Self { stage, slides })
    }
}

fn layout<'a>(design: Option<&'a Design>, slide: &Slide) -> Option<&'a SlideLayout> {
    design?.layout_or_first(slide.layout_id.as_deref())
}

/// The element of a layout or a master that gives a placeholder its style.
fn template<'a>(elements: &'a [Element], placeholder: Option<&Placeholder>) -> Option<&'a Element> {
    placeholder.and_then(|placeholder| elements.iter().find(|element| matches!(element, Element::Text { format, .. } if format.placeholder.as_ref() == Some(placeholder))))
}

fn texts(slide: Option<&Slide>) -> BTreeMap<&str, &Element> {
    slide.map(|slide| element_list(&slide.elements).into_iter().filter(|element| Frame::of(element).is_some()).map(|element| (element.bounds().0, element)).collect()).unwrap_or_default()
}

/// The shape of an element. `binding` has those that the file had when it was opened; one that AISlide added has the identity of its element
/// as its name.
fn shape<'a, 'input>(document: &'a Document<'input>, binding: Option<&NativePart>, id: &str) -> Option<Node<'a, 'input>> {
    fn attribute(node: Node<'_, '_>, name: &str) -> Option<String> { native::properties(node).and_then(|node| node.attribute(name)).map(str::to_owned) }
    let mut shapes = document.descendants().filter(|node| native::is_shape(*node));
    if let Some(known) = binding.and_then(|binding| binding.nodes.get(id)) { return shapes.find(|node| attribute(*node, "id").as_ref() == Some(known)); }
    shapes.find(|node| attribute(*node, "name").as_deref() == Some(id) && !binding.is_some_and(|binding| binding.nodes.values().any(|known| attribute(*node, "id").as_ref() == Some(known))))
}

/// Whether a paragraph states nothing against the frame of its text.
fn open(paragraph: &RichParagraph) -> bool {
    paragraph.runs.len() == 1 && *paragraph == RichParagraph { runs: vec![RichRun { text: paragraph.runs[0].text.clone(), ..Default::default() }], ..Default::default() }
}

fn words(paragraph: &RichParagraph) -> String { paragraph.runs.iter().map(|run| run.text.as_str()).collect() }

/// Whether an edit gave a text something else to show. That it no longer follows its layout as a whole says nothing about it.
fn restated(old: &Element, new: &Element) -> bool {
    let bare = |element: &Element| { let mut element = element.clone(); if let Element::Text { format, .. } = &mut element { format.inherit_layout = false; } element };
    text_changed(Some(&bare(old)), &bare(new))
}

/// Puts the paragraphs of a text into its format. The model takes fewer of them than a file: a text with more stays without.
fn store(format: &mut TextFormat, paragraphs: Vec<RichParagraph>) {
    if crate::rich_text::validate_paragraphs(&paragraphs).is_ok() { format.paragraphs = paragraphs; }
}

/// A client that writes the text alone means its paragraphs to keep their style.
fn rewrite(old: &Element, element: &mut Element) -> Result<()> {
    let (Some((old_text, _, old_format)), Some((text, _, format))) = (Frame::of(old), Frame::of(element)) else { return Ok(()) };
    if format.paragraphs.is_empty() || format.paragraphs != old_format.paragraphs || text == old_text || crate::rich_text::plain_text(&format.paragraphs) != old_text { return Ok(()); }
    let text = text.to_owned();
    let mut unchanged = element.clone();
    if let Element::Text { text, .. } | Element::Shape { text, .. } = &mut unchanged { *text = old_text.to_owned(); }
    *element = crate::rich_text::replace_text_content(unchanged, text)?;
    Ok(())
}

/// Opens what the paragraphs of a text had from their parents, which gave each level the look in `before`. `own` is what the text states.
fn release(paragraphs: &mut [RichParagraph], own: &Own, before: &[Look]) {
    let known = own.paragraphs.len() == paragraphs.len();
    for (index, level) in crate::rich_text::levels(paragraphs).into_iter().enumerate() { follow(&mut paragraphs[index], own.paragraphs.get(index).filter(|_| known), &before[level]); }
}

/// Exact line spacing and the size of a numeral that a text states itself were made for the size that the text had (`design::rescale`).
fn rescale_own(paragraphs: &mut [RichParagraph], own: &Own, heights: (f64, f64), sizes: (f64, f64)) {
    for (paragraph, own) in paragraphs.iter_mut().zip(&own.paragraphs) {
        let mut scaled = paragraph.clone();
        rescale(std::slice::from_mut(&mut scaled), heights, sizes);
        if matches!(own.own.line, Some(Spacing::Points(_))) { paragraph.line_spacing = scaled.line_spacing; }
        for ((run, scaled), own) in paragraph.runs.iter_mut().zip(scaled.runs).zip(&own.runs) { if own.own.style.font_size.is_some() { run.style.font_size = scaled.style.font_size; } }
    }
}

/// Gives a text what its file will show (`found`), but for what the edit gave it: that is what it has otherwise than `base`. `own` is what
/// the text states itself, and `before` and `after` are what its parents give each level.
fn merge(element: &mut Element, base: &Element, own: &Own, found: Style, before: &[Look], after: &[Look]) -> Result<()> {
    rewrite(base, element)?;
    let (Element::Text { text: old_text, font_size: old_size, color: old_color, bold: old_bold, format: old_format, .. }, Element::Text { text, font_size, color, bold, format, .. }) = (base, element) else { return Ok(()) };
    let (size, shade, weight, shown) = found;
    if font_size == old_size { *font_size = size; }
    if color == old_color { *color = shade; }
    if bold == old_bold { *bold = weight; }
    macro_rules! take { ($($field:ident),*) => { $(if format.$field == old_format.$field { format.$field = shown.$field.clone(); })* }; }
    take!(italic, underline, alignment, vertical, bullet, font_family, hyperlink, padding, autofit);
    let known = crate::rich_text::paragraphs(old_text, &shown);
    let mut paragraphs = if text == old_text && format.paragraphs == old_format.paragraphs { known } else {
        let was = crate::rich_text::paragraphs(old_text, old_format);
        let mut paragraphs = crate::rich_text::paragraphs(text, format);
        let mut changed = paragraphs.clone();
        release(&mut changed, own, before);
        for (index, (paragraph, changed)) in paragraphs.iter_mut().zip(changed).enumerate() {
            *paragraph = if was.len() == known.len() && was.get(index) == Some(&*paragraph) { known[index].clone() } else { changed };
        }
        paragraphs
    };
    let frame = Frame::new(*font_size, color, *bold, format);
    settle_all(&mut paragraphs, &frame, after);
    if paragraphs.iter().all(open) { format.paragraphs.clear(); } else { store(format, paragraphs); }
    Ok(())
}

/// The page of the deck: the pixels of an EMU, and its size.
#[derive(Clone, Copy)]
struct Page { scale: (f64, f64), size: (u32, u32) }

/// A text whose parents changed, on a slide or on a layout.
struct Restyled<'a, 'input> {
    /// The part and the shape that the text had before the edit, with its color map.
    package: &'a Package, path: &'a str, shape: Node<'a, 'input>, map: ColorMap,
    /// What its new parents give it: the styles that hold them, its place there, its placeholder, and the element that is its template.
    stage: &'a Stage, tag: &'static str, place: Place, placeholder: Option<(Class, u32)>, template: Option<&'a Element>,
    page: Page,
}

impl Restyled<'_, '_> {
    /// Whether the file gives the text a place of its own.
    fn placed(&self) -> bool { child(self.shape, P, "spPr").is_some_and(|node| child(node, A, "xfrm").is_some()) }

    /// Puts the text where its new parents have it, as it is turned there.
    fn stand(&self, element: &mut Element, spot: Option<Spot>) {
        let Some(frame) = self.template.map(bounds).or_else(|| spot.map(|spot| native::frame_at(spot, self.page.scale, self.page.size))) else { return };
        let mut style = element.visual().cloned();
        if let Some(style) = &mut style { (style.rotation, style.flip_h, style.flip_v) = (None, false, false); }
        native::turn(element, &mut style, spot);
        if let Element::Text { x, y, width, height, visual, .. } = element { [*x, *y, *width, *height] = frame; *visual = style.filter(|style| *style != Default::default()); }
    }

    /// What the text states itself, and what it shows now at the place of `element`: that of its new parents where it follows them, its own one
    /// in the file (`stays`), or one that the edit gave it. The colors are those of the active color map and theme; its own ones keep the slot
    /// of the theme that they had (`native_save::rebase_slide_color_map`).
    fn read(&self, element: &Element, follows: bool, stays: bool) -> Option<(Own, Style)> {
        let body = child(self.shape, P, "txBody")?;
        let (own, plain) = self.map.scope(|| (Own::read(body), native::text_format(self.package, self.path, body, self.template).ok()));
        let mut plain = plain.filter(|_| own.valid)?;
        let chain = self.stage.styles.chain(&self.stage.package, self.place.clone(), self.placeholder);
        let (whole, overhang) = native::before_cut(Some(self.shape).filter(|_| !follows && stays), chain.spot.filter(|_| follows), element, (1.0 / self.page.scale.0, 1.0 / self.page.scale.1));
        plain.3.padding = Some(own.padding(&chain, whole.as_ref().unwrap_or(element), overhang));
        let mut shown = self.stage.styles.reading(&self.stage.package, "", self.tag, self.place.clone(), self.placeholder, &own, body, &plain).unwrap_or(plain);
        if shown.3.padding == Some(TextPadding::default()) { shown.3.padding = None; }
        Some((own, shown))
    }
}

fn bounds(element: &Element) -> [f64; 4] { let (_, x, y, width, height) = element.bounds(); [x, y, width, height] }
fn unmoved(old: &Element, new: &Element) -> bool { native::placed_at(old) == native::placed_at(new) }

/// Gives the placeholders of the layouts what they take from a master that was edited, or from another master.
fn complete_layouts(saved: &Saved, native: &NativeDeck, draft: &DesignDraft, page: Page, before: &Design, after: &mut Design) -> Result<()> {
    let edited = restyled_masters(Some(before), after)?;
    let stage = Stage::new(draft.package.clone(), &draft.parts.topology.layouts);
    let Design { theme, masters, layouts } = after;
    for layout in layouts {
        // A layout that the edit adds states its style.
        let Some(old) = before.layouts.iter().find(|old| old.id == layout.id) else { continue };
        if old.master_id == layout.master_id && !edited.contains(&layout.master_id) { continue; }
        let (Some(from), Some(to)) = (saved.stage.layouts.get(&layout.id), stage.layouts.get(&layout.id)) else { continue };
        let Some(document) = native::doc(&saved.stage.package, from) else { continue };
        let binding = native.layouts.iter().find(|part| part.id == layout.id);
        let master = masters.iter().find(|master| master.id == layout.master_id);
        let (theme, master) = (master.and_then(|master| master.theme.as_ref()).unwrap_or(theme), master.map_or(&[][..], |master| &master.elements));
        let map = native::part_color_map(&saved.stage.package, from);
        let palette = saved.stage.styles.looks.palette(&saved.stage.package, from, master_theme(before, &old.master_id));
        let _colors = native::part_color_map(&stage.package, to).enter();
        let _palette = Palette::enter_opt(Some(stage.styles.looks.palette(&stage.package, to, theme)));
        for element in &mut layout.elements {
            let Element::Text { id, format, .. } = &*element else { continue };
            let Some(old) = template(&old.elements, format.placeholder.as_ref()).filter(|old| old.bounds().0 == id) else { continue };
            let Some(shape) = shape(&document, binding, id) else { continue };
            let placeholder = placeholder(shape);
            let was = map.scope(|| { let _palette = Palette::enter_opt(Some(palette)); saved.stage.styles.chain(&saved.stage.package, Place::Layout(from.clone()), placeholder) });
            let now = stage.styles.chain(&stage.package, Place::Layout(to.clone()), placeholder);
            // On a master of AISlide a layout says what it means, and the writer makes the file agree.
            if was.plain || now.plain { continue; }
            let text = Restyled { package: &saved.stage.package, path: from, shape, map, stage: &stage, tag: "sldLayout", place: Place::Layout(to.clone()), placeholder, template: template(master, format.placeholder.as_ref()), page };
            let stays = unmoved(old, element);
            let follows = !text.placed() && stays;
            if follows { text.stand(element, now.spot); }
            let Some((own, found)) = text.read(element, follows, stays) else { continue };
            let before = map.scope(|| { let _palette = Palette::enter_opt(Some(palette)); child(shape, P, "txBody").map(|body| Own::read(body).below(&was).looks) });
            merge(element, old, &own, found, &before.unwrap_or_default(), &own.below(&now).looks)?;
        }
    }
    Ok(())
}

/// A slide whose layout gives its texts another style than before the edit.
struct Moved<'a> {
    saved: &'a Saved,
    stage: &'a Stage,
    page: Page,
    /// The slide before the edit: its part, its shapes, its color map and its theme.
    path: &'a str,
    document: Document<'a>,
    binding: Option<&'a NativePart>,
    map: ColorMap,
    palette: Palette,
    /// The parts of its layouts before and after the edit, and whether it is the same one.
    from: &'a str,
    to: &'a str,
    same: bool,
    /// The elements of the layout as the edit gave it, and with what they take from the master.
    sent: &'a [Element],
    layout: &'a [Element],
}

impl Moved<'_> {
    /// What the old layout gave the text, in the colors that the slide had.
    fn before(&self, placeholder: Option<(Class, u32)>) -> Rc<Chain> { self.earlier(|| self.saved.stage.chain(self.from, placeholder)) }

    fn earlier<T>(&self, read: impl FnOnce() -> T) -> T { self.map.scope(|| { let _palette = Palette::enter_opt(Some(self.palette)); read() }) }

    /// Gives a text that takes its style from the layout what it shows now. The answer is false for a text that does not, and for one that
    /// `complete_edits` completes as any other: the masters of AISlide give a text no more than its frame.
    fn restyle(&self, old: &Element, element: &mut Element) -> Result<bool> {
        let (Element::Text { text: old_text, height: old_height, font_size: old_size, format: old_format, .. }, Element::Text { id, format, .. }) = (old, &*element) else { return Ok(false) };
        let inherits = format.inherit_layout;
        if format.placeholder.is_none() || !inherits && !self.same { return Ok(false); }
        let Some(shape) = shape(&self.document, self.binding, id) else { return Ok(false) };
        let was = placeholder(shape);
        let now = if old_format.placeholder == format.placeholder { was } else { format.placeholder.as_ref().map(placeholder_of) };
        let (sent, template) = (template(self.sent, format.placeholder.as_ref()), template(self.layout, format.placeholder.as_ref()));
        let (before, after) = (self.before(was), self.stage.chain(self.to, now));
        let Some(body) = child(shape, P, "txBody").filter(|body| native::body_text(*body) == *old_text) else { return Ok(false) };
        if before.plain || inherits && template.is_none() { return Ok(false); }
        let text = Restyled { package: &self.saved.stage.package, path: self.path, shape, map: self.map, stage: self.stage, tag: "sld", place: Place::Slide(Some(self.to.to_owned())), placeholder: now, template, page: self.page };
        // An edit of the design or another layout gave the text the look of its template. A text that the edit left alone has its old one.
        let left = crate::canonical::bytes(old)? == crate::canonical::bytes(element)?;
        let base = match sent { Some(sent) if inherits && !left => inherit(old, sent), _ => old.clone() };
        let stays = unmoved(&base, element);
        let follows = inherits || !text.placed() && stays;
        // Where the text goes: to the place that its layout gives it, unless the edit gave it another one.
        let mut target = element.clone();
        if follows && stays { text.stand(&mut target, after.spot); }
        let Some((own, mut found)) = text.read(&target, follows && stays, stays) else { return Ok(false) };
        let before = self.earlier(|| Own::read(body).below(&before));
        if after.plain {
            if !inherits { return Ok(false); }
            // On a master of AISlide a paragraph that states nothing has the style of the frame. What it had from its old level goes.
            rewrite(old, element)?;
            let Element::Text { text, format, .. } = element else { return Ok(false) };
            let mut paragraphs = crate::rich_text::paragraphs(text, format);
            release(&mut paragraphs, &own, &before.looks);
            if paragraphs.iter().all(open) { format.paragraphs.clear(); } else { store(format, paragraphs); }
            return Ok(true);
        }
        if inherits { rescale_own(&mut found.3.paragraphs, &own, (*old_height, bounds(&target)[3]), (*old_size, found.0)); }
        merge(element, &base, &own, found, &before.looks, &own.below(&after).looks)?;
        if follows && stays { text.stand(element, after.spot); }
        // The text follows its layout as a whole where it has nothing but its words and its paragraphs.
        if let Element::Text { format, .. } = &mut *element { format.inherit_layout = follows && template.is_some(); }
        let whole = match template { Some(template) if follows => crate::canonical::bytes(element)? == crate::canonical::bytes(&inherit(element, template))?, _ => false };
        if let Element::Text { format, .. } = element { format.inherit_layout = whole; }
        Ok(true)
    }
}

/// Whether the file sets each of these texts, given by its slide and its identity, in another way than AISlide measures a text: in columns, without
/// wrapping its lines, or turned. The model does not know that, and a scale worked out from such a measurement would be wrong.
pub(crate) fn set_otherwise(origin: &ImportedOrigin, texts: &[(&Slide, &str)]) -> Result<Vec<bool>> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let opened = Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("origin base64".into()))?);
    let (package, native) = opened.native()?;
    let styles = TextStyles::default();
    let mut documents = BTreeMap::new();
    Ok(texts.iter().map(|(slide, id)| {
        let mut read = || -> Option<bool> {
            let binding = native.slides.iter().find(|part| &part.id == slide.native_source_id.as_ref().unwrap_or(&slide.id)).filter(|part| part.nodes.contains_key(*id))?;
            let document = documents.entry(&binding.path).or_insert_with(|| native::doc(&package, &binding.path)).as_ref()?;
            let shape = shape(document, Some(binding), id)?;
            let body = Body::read(child(shape, P, "txBody")?);
            let _map = native::enter_part_color_map(&package, &binding.path);
            let body = styles.chain_of(&package, &binding.path, shape).map_or(body, |chain| body.or(&chain.body));
            Some([Loss::Vertical, Loss::Turned, Loss::Columns, Loss::Unwrapped].iter().any(|loss| body.lost[*loss as usize] == Some(true)))
        };
        read().unwrap_or(false)
    }).collect())
}

/// Completes the texts that an edit changed or added, and those whose parents it changed. A text that was read from the file or was completed
/// before stays as it is, so this may run after every edit. `before` is the deck before the edit, and `parts` are its managed parts.
pub(crate) fn complete_edits(origin: &ImportedOrigin, parts: &[PartInstance], before: &Deck, after: &mut Deck) -> Result<()> {
    if after.slides.is_empty() { return Ok(()); }
    // Another page size brings the layouts and the texts on them to another size alike.
    let resized = (before.width, before.height) != (after.width, after.height);
    let growth = (f64::from(after.width) / f64::from(before.width)).min(f64::from(after.height) / f64::from(before.height));
    let restyled = if resized { BTreeSet::new() } else { restyled_layouts(before.design.as_ref(), after.design.as_ref())? };
    let mut edited = Vec::new();
    for (index, slide) in after.slides.iter().enumerate() {
        let previous = source(before, slide);
        let id = layout(after.design.as_ref(), slide).map(|layout| &layout.id);
        let moved = !resized && previous.is_some_and(|previous| layout(before.design.as_ref(), previous).map(|layout| &layout.id) != id || id.is_some_and(|id| restyled.contains(id)));
        let old = texts(previous);
        if moved || element_list(&slide.elements).into_iter().any(|element| text_changed(old.get(element.bounds().0).copied(), element)) { edited.push((index, moved)); }
    }
    if edited.is_empty() && restyled.is_empty() { return Ok(()); }
    use base64::{Engine, engine::general_purpose::STANDARD};
    let opened = Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("origin base64".into()))?);
    let (package, native) = opened.native()?;
    let saved = if !restyled.is_empty() || edited.iter().any(|(_, moved)| *moved) || !restyled_layouts(native.deck.design.as_ref(), before.design.as_ref())?.is_empty() {
        Some(Saved::of(&opened, &native, parts, before)?)
    } else { None };
    let page = Page { scale: native::deck_scale(&package, &native.deck)?, size: (after.width, after.height) };
    let mut sent = None;
    let drafted = if restyled.is_empty() { None } else {
        // A design that cannot be written is refused with the whole edit, which says why.
        if after.design.as_ref().is_none_or(|design| crate::design::validate_design_on_canvas(design, after.width, after.height).is_err()) { return Ok(()); }
        let Ok(mut draft) = DesignDraft::masters(&opened, Reading::Second, before, after) else { return Ok(()) };
        sent = after.design.clone();
        if let (Some(saved), Some(before), Some(design)) = (&saved, &before.design, &mut after.design) { complete_layouts(saved, &native, &draft, page, before, design)?; }
        if draft.layouts(after).is_err() { return Ok(()); }
        Some(Stage::new(draft.package, &draft.parts.topology.layouts))
    };
    // Where the design stays, the deck before the edit has the masters and layouts, and the opened file has them where they were never edited.
    let as_opened = if drafted.is_none() && saved.is_none() { Some(Stage::new(package.clone(), &native.layouts)) } else { None };
    let Some(stage) = drafted.as_ref().or(saved.as_ref().map(|saved| &saved.stage)).or(as_opened.as_ref()) else { return Ok(()) };
    let Deck { slides, design, .. } = after;
    let sent = sent.as_ref().or(design.as_ref());
    for (index, moved) in edited {
        let slide = &mut slides[index];
        let previous = source(before, slide);
        let old = texts(previous);
        let Some(target) = layout(design.as_ref(), slide) else { continue };
        let Some(path) = stage.layouts.get(&target.id) else { continue };
        let binding = native.slides.iter().find(|part| &part.id == slide.native_source_id.as_ref().unwrap_or(&slide.id));
        let moved = saved.as_ref().filter(|_| moved).zip(previous).and_then(|(saved, previous)| {
            let from = saved.slides.get(before.slides.iter().position(|slide| slide.id == previous.id)?)?;
            let old_layout = layout(before.design.as_ref(), previous)?;
            Some(Moved {
                saved, stage, page, path: from, document: native::doc(&saved.stage.package, from)?, binding, map: native::part_color_map(&saved.stage.package, from),
                palette: saved.stage.styles.looks.palette(&saved.stage.package, from, slide_theme(previous, before.design.as_ref())?),
                from: saved.stage.layouts.get(&old_layout.id)?, to: path, same: old_layout.id == target.id, sent: &layout(sent, slide)?.elements, layout: &target.elements,
            })
        });
        let document = binding.and_then(|binding| native::doc(&package, &binding.path));
        let parent = native::part_color_map(&stage.package, path);
        let _colors = moved.as_ref().map(|moved| &moved.document).or(document.as_ref()).map_or(parent, |document| native::resolve_color_map(document.root_element(), parent).0).enter();
        let own = moved.as_ref().map(|moved| (&moved.saved.stage.package, moved.path)).or(binding.map(|binding| (&package, binding.path.as_str())));
        let _palette = Palette::enter_opt(slide_theme(slide, design.as_ref()).map(|theme| {
            let palette = stage.styles.looks.palette(&stage.package, path, theme);
            own.map_or(palette, |(package, path)| crate::shape_style::palette_under(package, path, palette))
        }));
        let read = texts(binding.and_then(|binding| native.deck.slides.iter().find(|slide| slide.id == binding.id)));
        visit(&mut slide.elements, &mut |element| {
            let old = old.get(element.bounds().0).copied();
            if let (Some(moved), Some(old)) = (&moved, old) { if moved.restyle(old, element)? { return Ok(()); } }
            if !text_changed(old, element) { return Ok(()); }
            let Some((_, _, format)) = Frame::of(element) else { return Ok(()) };
            let shape = binding.filter(|binding| binding.nodes.contains_key(element.bounds().0)).and_then(|binding| shape(document.as_ref()?, Some(binding), element.bounds().0));
            let body = shape.and_then(|shape| child(shape, P, "txBody"));
            // The model has no kind for some placeholders, such as the prompt of a picture. The file has it.
            let kept = old.and_then(Frame::of).is_some_and(|(_, _, old)| old.placeholder == format.placeholder);
            let placeholder = match shape.filter(|_| kept) { Some(shape) => placeholder(shape), None => format.placeholder.as_ref().map(placeholder_of) };
            // AISlide writes a new text box whole, and a text that is new to the file has no other parents than its layout.
            if body.is_none() && placeholder.is_none() { return Ok(()); }
            let chain = stage.chain(path, placeholder);
            let whole = body.is_some_and(|body| complete(body, placeholder.map(|_| &chain.parents)));
            // A text that somebody has added to a deck of AISlide in PowerPoint has parents that do not say how far its lines are apart.
            if chain.plain && (whole || body.is_none_or(|body| states_nothing(body) && chain.parents.levels[0].line.is_some())) || placeholder.is_none() && whole { return Ok(()); }
            let stated = body.map(Own::read);
            let below = |chain: &Chain| match &stated { Some(own) => own.below(chain), None => chain.parents.below(shape.and_then(referenced)).into_owned() };
            let parents = below(&chain);
            // These are the parents on the page as it was. A text that has come to another one is as large as they are there.
            let looks = if resized { parents.looks.iter().map(|look| look.clone().scaled(growth)).collect() } else { std::borrow::Cow::Borrowed(&parents.looks[..]) };
            if let Some(old) = old { rewrite(old, element)?; }
            let mut frame = Frame::of(element).map(|(_, frame, _)| frame).ok_or_else(|| Error::Invalid("text missing".into()))?;
            frame.run.font_family.get_or_insert_with(|| "@minor".into());
            let mut cleared = false;
            {
                let (Element::Text { id, text, format, .. } | Element::Shape { id, text, format, .. }) = &mut *element else { return Ok(()) };
                let mut paragraphs = crate::rich_text::paragraphs(text, format);
                if let Some((old, (old_text, _, old_format))) = old.and_then(|old| Some((old, Frame::of(old)?))) {
                    let own = stated.as_ref().filter(|_| read.get(id.as_str()).is_some_and(|read| !text_changed(Some(read), old))).filter(|own| own.paragraphs.len() == paragraphs.len());
                    let own = |index: usize| own.map(|own| &own.paragraphs[index]);
                    let was = crate::rich_text::paragraphs(old_text, old_format);
                    if let Some(previous) = moved.as_ref().filter(|_| format.inherit_layout).map(|moved| moved.before(old_format.placeholder.as_ref().map(placeholder_of))) {
                        let previous = below(&previous);
                        for (index, level) in crate::rich_text::levels(&paragraphs).into_iter().enumerate() { follow(&mut paragraphs[index], own(index), &previous.looks[level]); }
                    } else if was.len() == paragraphs.len() {
                        let (levels, old) = (crate::rich_text::levels(&paragraphs), crate::rich_text::levels(&was));
                        for (index, (paragraph, was)) in paragraphs.iter_mut().zip(&was).enumerate().filter(|(_, (paragraph, was))| words(paragraph) == words(was)) {
                            // A paragraph on another level takes the style of that one, but for what it states itself.
                            if levels[index] != old[index] { follow(paragraph, own(index), &looks[old[index]]); }
                            cleared |= paragraph.tabs.is_empty() && !was.tabs.is_empty() && was.tabs == parents.looks[old[index]].tabs;
                        }
                    }
                }
                settle_all(&mut paragraphs, &frame, &looks);
                if !format.paragraphs.is_empty() || !paragraphs.iter().all(open) { store(format, paragraphs); }
            }
            // A paragraph cannot say that it has no tab stops where its parents have some.
            if cleared && old.is_some_and(|old| bounds(old) == bounds(element) && !restated(old, element)) {
                return Err(Error::Unsupported("the text takes its tab stops from the layout or the master and cannot be without them; give it other tab stops, or edit those of the layout in PowerPoint".into()));
            }
            Ok(())
        })?;
    }
    Ok(())
}
