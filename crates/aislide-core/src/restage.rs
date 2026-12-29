//! What another design preset does to words that composing had set for the previous one.
//!
//! A text that follows its layout gets its new place and look from there. On the slides that open, divide and close a deck that is not enough:
//! composing chose the size and the line breaks of a headline for one width and one typeface, gave a long title a larger frame, and put texts
//! without a placeholder below others. So the texts of such a slide are composed again from their words, once as the previous preset had them
//! and once for the new one. A text that is as the previous preset made it becomes what the new one makes of it. Where it differs from that,
//! somebody changed it, and what they changed stays. The same goes for a changed text in any other placeholder of a preset, such as a footer.
//! A text for which the new preset has too little room gets smaller, and the answer says so. A picture of such a slide gets the frame, the corners and
//! the veil of the new preset where it still has those of the previous one.
//!
//! The title of a content slide follows its layout, but the ends of its lines do not. With any change of the design they are set anew.
mod accents;
mod loose;

use crate::{
    composition::CompositionBlock,
    composition_pattern::{lines, overflowing, Chrome},
    composition_stage::{compose, composed, least_title, title_sizes, Kept, Staged},
    design::{slide_theme, Design, SlideLayout, Theme},
    design_tokens::{DesignTokens, Setting},
    document::ImportedOrigin,
    export_static::RenderWarning,
    layout_patterns::Canvas,
    line_ends::{alike, authored, divide, join, same_fonts},
    model::{Bullet, Deck, Element, Placeholder, PlaceholderKind, TextFormat},
    parts::state::PartInstance,
    composition::PicturePlace,
    preset_stages::{manner, picture_frame, Kind, ATTRIBUTION, MAIN, META, NUMERAL, TITLE},
    rich_text::{append, bare, paragraphs, plain_text, RichParagraph, RichRun, RunStyle, OPEN},
    Error, Result,
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Frame = [f64; 4];

/// The smallest size at which a title or a statement still looks like one.
const SMALLEST_HEADLINE: f64 = 24.0;

/// The code of a warning about a text that does not fit.
const OVERFLOW: &str = "PRESET_TEXT_OVERFLOW";

/// The ID of the compositions from which the texts are taken. It is not on any slide.
const SCENE: &str = "scene";

/// The most warnings that an answer has, for a client takes no more.
pub(crate) const WARNINGS: usize = 256;

/// A text of these slides by what it is there. A quotation is a headline as a statement is, and whoever is named below it is its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Role { Title, Subtitle, Meta, Number, Headline, Attribution, Source, Lead, Footer }

impl Role {
    /// By the name that composing gives to a text, behind the ID of the composition.
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "title" => Role::Title, "subtitle" => Role::Subtitle, "meta" => Role::Meta, "number" => Role::Number, "statement" | "quote" | "message" => Role::Headline, "attribution" => Role::Attribution,
            "statement-attribution" | "quote-attribution" | "message-attribution" => Role::Source, "lead-message" => Role::Lead, "footer" => Role::Footer, _ => return None,
        })
    }

    /// What stands on one of these slides.
    fn of(kind: Kind) -> &'static [Self] {
        match kind {
            Kind::Cover => &[Role::Title, Role::Subtitle, Role::Meta, Role::Footer],
            Kind::Section => &[Role::Number, Role::Title, Role::Subtitle, Role::Footer],
            Kind::Statement => &[Role::Title, Role::Headline, Role::Attribution, Role::Source, Role::Lead],
            Kind::Closing => &[Role::Title, Role::Headline, Role::Source],
        }
    }

    /// The placeholder that gives a text its look. The others borrow it from one of these.
    fn placeholder(self) -> Option<u32> {
        match self { Role::Title => Some(TITLE), Role::Subtitle | Role::Headline => Some(MAIN), Role::Meta => Some(META), Role::Number => Some(NUMERAL), Role::Attribution => Some(ATTRIBUTION), Role::Source | Role::Lead | Role::Footer => None }
    }

    /// Whether its place comes from its placeholder too, and not from the text above it.
    fn anchored(self) -> bool { matches!(self, Role::Title | Role::Subtitle | Role::Meta | Role::Headline) }

    /// Whether it stands below the headline, wherever that ends.
    fn trails(self) -> bool { matches!(self, Role::Attribution | Role::Source | Role::Lead) }

    /// Whether the slide has it in display type.
    fn leads(self, kind: Kind) -> bool { self == Role::Headline || self == Role::Title && matches!(kind, Kind::Cover | Kind::Section) }
}

/// The texts of a slide on a layout of the previous preset, before the change. The rest of the slide is not needed, and pictures are large. A slide that
/// was drawn with a picture, because the deck had no layout for it, is none of these: it brings its own design.
pub(crate) struct Page { index: usize, layout_id: String, texts: Vec<Element> }

pub(crate) fn remember(deck: &Deck) -> Vec<Page> {
    deck.slides.iter().enumerate().filter(|(_, slide)| !(slide.hide_master_graphics && slide.elements.iter().any(crate::stage_picture::is_picture))).filter_map(|(index, slide)| {
        let layout_id = slide.layout_id.clone().filter(|id| id.starts_with("preset-"))?;
        Some(Page { index, layout_id, texts: slide.elements.iter().filter(|element| matches!(element, Element::Text { .. })).cloned().collect() })
    }).collect()
}

/// What gives a deck another design.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// One of our presets, which sets the words of its slides.
    Preset,
    /// Other colors or fonts, or other masters and layouts. Composing has set the numbers and the cards of a slide for the fonts that it had. What
    /// somebody put there keeps its size.
    Theme,
}

/// Changes the design of a deck. `origin` and `parts` are those of its document, for a deck that was opened from a file. Where PowerPoint left
/// more in a text than AISlide can write anew, a save refuses another look for it, and with it the whole change. Such a text keeps the look that
/// it has, and a warning names it. With `told` the warnings also name whatever else has no room for one of its texts any more.
pub(crate) fn redesign(deck: Deck, origin: Option<&ImportedOrigin>, parts: &[PartInstance], told: bool, cause: Cause, change: impl FnOnce(Deck) -> Result<(Deck, Vec<RenderWarning>)>) -> Result<(Deck, Vec<RenderWarning>)> {
    crate::document::check_origin(origin)?;
    let change = |mut deck: Deck| -> Result<(Deck, Vec<RenderWarning>)> {
        let texts = told.then(|| texts(&mut deck));
        let titles = join(&mut deck)?;
        let (loose, tables, previous) = (loose::remember(&deck, cause), crate::composition_table::tables(&mut deck), deck.design.clone().unwrap_or_default());
        let groups = told.then(|| crate::parts::themes::groups(&mut deck));
        let tied = match origin { Some(origin) => crate::environment::Tied::of(origin, &mut deck)?, None => None };
        let (mut deck, mut warnings) = change(deck)?;
        if let Some(tied) = &tied { tied.keep(&mut deck); }
        divide(&mut deck, &titles)?;
        accents::settle(&previous, &mut deck, origin.is_some());
        let found = loose::settle(&loose, &previous, &mut deck, &warnings)?;
        warnings.extend(found);
        crate::composition_table::follow(&tables, &mut deck);
        crate::stage_picture::settle_all(&mut deck);
        if let (Some(texts), Some(groups)) = (texts, groups) {
            let found = overflowing_texts(&texts, &deck, &warnings)?;
            warnings.extend(found);
            let without_room = |page_index, element_id, message| RenderWarning { code: OVERFLOW.into(), page_index, element_id, element_ids: Vec::new(), scope: None, message };
            warnings.extend(crate::composition_table::overflowing(&tables, &deck).into_iter().map(|(page, id, cells)| without_room(page, id,
                format!("In the new design the text of the cells {} (row, column) does not fit; shorten it, or give the table or their columns more room", cells.join(" ")))));
            let found = match crate::parts::themes::overflowing(&groups, &mut deck, parts, origin) { Err(Error::Unsupported(_)) => Vec::new(), found => found? };
            warnings.extend(found.into_iter().map(|(page, id, words)| without_room(page, id,
                format!("In the new design a text in this group does not fit: '{words}'; shorten it or give it more room"))));
        }
        warnings.sort_by_key(|warning| warning.page_index);
        Ok((deck, warnings))
    };
    let Some(origin) = origin else { return change(deck); };
    // A text that follows its layout has no look of its own that a save would write, but a field can leave the place that its layout gives it
    // (`fields::step_aside_from`). A table can have other columns and another ink in its header.
    let mut texts: BTreeMap<(String, String), Element> = deck.slides.iter().flat_map(|slide| slide.elements.iter()
        .filter(|element| match element { Element::Text { .. } => !follows(element) || crate::fields::special(element).is_some(), Element::Shape { text, .. } => !text.trim().is_empty(), Element::Table { .. } => true, _ => false })
        .map(move |element| ((slide.id.clone(), element.bounds().0.to_owned()), element.clone()))).collect();
    let (mut deck, mut warnings) = change(deck)?;
    for slide in &deck.slides {
        for element in &slide.elements {
            let key = (slide.id.clone(), element.bounds().0.to_owned());
            let Some(was) = texts.get_mut(&key) else { continue; };
            if follows(was) && follows(element) { texts.remove(&key); continue; }
            if let Element::Text { format, .. } = was { format.inherit_layout = false; }
            // The surface of a shape is another matter.
            let mut same = was.clone();
            if !matches!(element, Element::Text { .. }) { same = element.clone(); wear(&mut same, was.clone()); }
            if crate::canonical::bytes(&same)? == crate::canonical::bytes(element)? { texts.remove(&key); }
        }
    }
    if texts.is_empty() { return Ok((deck, warnings)); }
    let file = crate::preflight::decode_origin(&origin.base64, crate::limits::LARGE.archive_bytes, None)?;
    // Whatever else is wrong with the change is for the edit of the document to say.
    let (_, refused) = crate::native_save::with_refused_texts(|| crate::native::save_origin(&file, crate::reading::Reading::of(origin), &deck, parts));
    for (slide, id) in refused {
        let Some(page_index) = deck.slides.iter().position(|entry| entry.id == slide) else { continue; };
        let Some(now) = deck.slides[page_index].elements.iter_mut().find(|element| element.bounds().0 == id) else { continue; };
        let Some(was) = texts.remove(&(slide, id.clone())) else { continue; };
        let what = if matches!(was, Element::Table { .. }) { "the text of this table" } else { "this text" };
        wear(now, was);
        warnings.retain(|warning| warning.page_index != page_index || warning.element_id != id);
        warnings.push(RenderWarning { code: "PRESET_TEXT_KEPT".into(), page_index, element_id: id, element_ids: Vec::new(), scope: None, message: format!("PowerPoint gave {what} formatting that AISlide cannot write anew, so it keeps the look and the place that it had; change it in PowerPoint") });
    }
    warnings.sort_by_key(|warning| warning.page_index);
    Ok((deck, warnings))
}

/// Gives a text the words and the look of another one. A shape keeps its surface and its place, a text box or a table nothing.
fn wear(element: &mut Element, other: Element) {
    match (element, other) {
        (Element::Shape { text, font_size, color, bold, format, .. }, Element::Shape { text: words, font_size: size, color: ink, bold: heavy, format: look, .. }) => { *text = words; *font_size = size; *color = ink; *bold = heavy; *format = look; }
        (element, other) => *element = other,
    }
}

/// The text boxes and shapes of a deck whose words stay as large as they are, for `overflowing_texts`.
fn texts(deck: &mut Deck) -> Deck {
    let slides = deck.slides.iter_mut().map(|slide| crate::model::sketch(slide, fixed)).collect();
    crate::model::sketched(deck, slides)
}

/// Whether an element has words that PowerPoint does not make smaller by itself. What a field says is not known here.
fn fixed(element: &Element) -> bool {
    matches!(element, Element::Text { text, format, .. } | Element::Shape { text, format, .. } if !text.trim().is_empty() && format.autofit.is_none()) && !crate::fields::has_fields(element)
}

/// Names the texts that had room in `before` and have none in `after`, but for those of which the warnings say so already. Another typeface does that, and so
/// does a layout with a smaller frame.
fn overflowing_texts(before: &Deck, after: &Deck, named: &[RenderWarning]) -> Result<Vec<RenderWarning>> {
    let (mut found, usual) = (Vec::new(), Theme::default());
    let told: BTreeSet<(usize, &str)> = named.iter().filter(|warning| warning.code == OVERFLOW).map(|warning| (warning.page_index, warning.element_id.as_str())).collect();
    for (page, (previous, slide)) in before.slides.iter().zip(&after.slides).enumerate() {
        let themes = [(previous, before), (slide, after)].map(|(slide, deck)| slide_theme(slide, deck.design.as_ref()).unwrap_or(&usual));
        let same = same_fonts(themes);
        let mut earlier = previous.elements.iter();
        for now in slide.elements.iter().filter(|element| fixed(element)) {
            let id = now.bounds().0;
            // The elements stay in their order as a rule.
            let Some(was) = earlier.find(|element| element.bounds().0 == id).or_else(|| { earlier = previous.elements.iter(); earlier.find(|element| element.bounds().0 == id) }) else { continue; };
            if same && alike(was, now) || told.contains(&(page, id)) { continue; }
            match fits(now, themes[1]) {
                Ok(true) => continue,
                Ok(false) => {}
                // Without a font nothing can be measured.
                Err(Error::Unsupported(_)) => return Ok(found),
                Err(error) => return Err(error),
            }
            if fits(was, themes[0])? { found.push(cramped(page, id, largest(now), None)); }
        }
    }
    Ok(found)
}

/// What the answer says of a text for which the new design has too little room: its sizes before and after, or that it does not fit at the size
/// that it has.
fn cramped(page_index: usize, id: &str, size: f64, reduced: Option<(f64, f64)>) -> RenderWarning {
    let shown = |size: f64| (size * 100.0).round() / 100.0;
    let (code, message) = match reduced.map(|(from, to)| (shown(from), shown(to))) {
        None => (OVERFLOW, format!("The text does not fit its frame in the new design at {}px; shorten it or give it more room", shown(size))),
        Some((from, to)) => ("PRESET_TEXT_REDUCED", format!("The new design has no room for this text at {from}px, so it is {to}px now; shorten it and set it at {from}px for the look of the design")),
    };
    RenderWarning { code: code.into(), page_index, element_id: id.into(), element_ids: Vec::new(), scope: None, message }
}

/// One of the two presets: its layouts as the deck has them, and what composing takes from it on the usual page, for which it is made.
struct Side<'a> { design: &'a Design, theme: &'a Theme, tokens: DesignTokens }

impl<'a> Side<'a> {
    /// `None` for a deck without the current templates, which has no slides of this kind.
    fn new(design: &'a Design) -> Option<Self> {
        let ((width, height), geometry) = (crate::canvas::USUAL, crate::design_presets::recognize(design)?);
        let tokens = crate::design_tokens::preset_tokens(Canvas { width, height }, &geometry);
        (tokens.setting == Setting::Second).then(|| Self { design, theme: crate::design::master_theme(design, "preset-master"), tokens })
    }

    fn layout(&self, id: &str) -> Option<&'a SlideLayout> { self.design.layouts.iter().find(|layout| layout.id == id) }
}

/// Brings the texts of slides on preset layouts to the preset that the deck has now; `pages` and `previous` are from before. The reader of the deck
/// has its text `by` times as large.
pub(crate) fn restage(pages: &[Page], previous: &Design, deck: &mut Deck, by: f64) -> Result<Vec<RenderWarning>> {
    let mut warnings = Vec::new();
    let Some(design) = deck.design.take() else { return Ok(warnings); };
    if let (Some(old), Some(new)) = (Side::new(previous), Side::new(&design)) {
        for page in pages {
            let Some(slide) = deck.slides.get_mut(page.index).filter(|slide| slide.layout_id.as_ref() == Some(&page.layout_id)) else { continue; };
            let (Some(before), Some(after)) = (old.layout(&page.layout_id), new.layout(&page.layout_id)) else { continue; };
            match turn(page, &mut slide.elements, [&old, &new], [before, after], by) {
                Ok(found) => warnings.extend(found),
                // Without a font nothing can be measured, and the texts stay as their layouts have them.
                Err(Error::Unsupported(_)) => break,
                Err(error) => return Err(error),
            }
        }
    }
    deck.design = Some(design);
    Ok(warnings)
}

/// Brings the texts of one slide from one preset to the other.
fn turn(page: &Page, elements: &mut [Element], sides: [&Side<'_>; 2], layouts: [&SlideLayout; 2], by: f64) -> Result<Vec<RenderWarning>> {
    let [old, new] = sides;
    let mut warnings = Vec::new();
    let staged = Kind::of(&page.layout_id);
    let mut frames = layouts.map(|layout| picture_frame(&layout.elements));
    let mut set = match staged { Some((kind, place)) => stage(kind, place, page, elements, sides, layouts, &mut frames)?, None => BTreeMap::new() };
    if let (Some((_, Some(place))), [Some(was), Some(now)]) = (staged, frames) {
        crate::stage_picture::turn(elements, [was, now], place, &manner(new.tokens.source.strip_prefix("preset:").unwrap_or("")), new.theme);
    }
    for was in &page.texts {
        let id = was.bounds().0;
        let Some(now) = elements.iter_mut().find(|element| element.bounds().0 == id) else { continue; };
        let reduced = match set.remove(id) {
            Some((element, reduced)) => { *now = element; reduced }
            None if follows(now) => refit(was, now, sides, layouts)?,
            None => match renew(was, now, sides, layouts)? { Some((element, reduced)) => { *now = element; reduced } None => continue },
        };
        // A text that was too long for its frame before is not one that the preset has to answer for.
        if !fits(now, new.theme)? && fits(was, old.theme)? { warnings.push(cramped(page.index, id, size(now) * by, None)); }
        else if let Some((from, to)) = reduced { warnings.push(cramped(page.index, id, size(now) * by, Some((from * by, to * by)))); }
    }
    Ok(warnings)
}

/// The size at which a layout sets the text of a placeholder.
fn offered(layout: &SlideLayout, placeholder: Option<&Placeholder>) -> Option<f64> {
    layout.elements.iter().find_map(|template| match template { Element::Text { font_size, format, .. } if placeholder.is_some() && format.placeholder.as_ref() == placeholder => Some(*font_size), _ => None })
}

/// A text that follows its layout on a slide with other content has its place and look already. A title or a footer for which the new preset has
/// no room gets smaller, and goes back to the size of its layout with the next preset that has it.
fn refit(was: &Element, now: &mut Element, [old, new]: [&Side<'_>; 2], [before, after]: [&SlideLayout; 2]) -> Result<Option<(f64, f64)>> {
    let Element::Text { format, .. } = &*now else { return Ok(None); };
    // Composing sets a long footer in the smallest size at once.
    let (least, at_once) = match format.placeholder.as_ref().map(|placeholder| placeholder.kind) { Some(PlaceholderKind::Title) => (SMALLEST_HEADLINE, false), Some(PlaceholderKind::Footer) => (new.tokens.type_scale.minimum, true), _ => (f64::INFINITY, false) };
    let (Some(from), Some(to)) = (offered(before, format.placeholder.as_ref()), offered(after, format.placeholder.as_ref())) else { return Ok(None); };
    let eased = || -> Result<f64> {
        let mut made = was.clone();
        resize(&mut made, from);
        ease(&mut made, least, at_once, old.theme)?;
        Ok(size(&made))
    };
    if size(was) == from || size(was) == eased()? { resize(now, to); }
    // A long footer that had the smallest size already is not news.
    let small = at_once && size(was) <= least;
    if !small && !fits(was, old.theme)? { return Ok(None); }
    Ok(ease(now, least, at_once, new.theme)?.filter(|_| !small))
}

/// A text in a placeholder that does not follow its layout any more, because somebody changed it. What they left as the previous preset had it
/// comes from the new one all the same. `None` for a text that has no placeholder in both layouts.
fn renew(was: &Element, now: &Element, sides: [&Side<'_>; 2], layouts: [&SlideLayout; 2]) -> Result<Option<(Element, Option<(f64, f64)>)>> {
    // The same words as a layout sets them.
    let given = |layout: &SlideLayout| {
        let mut element = was.clone();
        let Element::Text { text, format, .. } = &mut element else { return None; };
        offered(layout, format.placeholder.as_ref())?;
        let plain = |run: RichRun| RichRun { style: RunStyle { language: run.style.language, alternative_language: run.style.alternative_language, ..Default::default() }, text: run.text, field: run.field };
        format.paragraphs = paragraphs(text, format).into_iter().map(|paragraph| RichParagraph { runs: paragraph.runs.into_iter().map(plain).collect(), ..Default::default() }).collect();
        format.inherit_layout = true;
        crate::design::follow(&mut element, layout);
        // While it is dressed it says its look itself.
        if let Element::Text { format, .. } = &mut element { format.inherit_layout = false; }
        Some(element)
    };
    let (Some(made), Some(mut next)) = (given(layouts[0]), given(layouts[1])) else { return Ok(None); };
    let worn = size(was);
    resize(&mut next, worn);
    dress(&mut next, &recolored(Changes::between(was, &made)?.whole, was, now));
    keep(was, &made, now, &mut next, false);
    let mut lines = match &next { Element::Text { text, format, .. } => paragraphs(text, format), _ => return Ok(None) };
    for (((line, own), plain), current) in lines.iter_mut().zip(spelled(was)).zip(spelled(&made)).zip(spelled(now)) {
        for (((run, own), plain), current) in line.runs.iter_mut().zip(&own.runs).zip(&plain.runs).zip(current.runs) {
            let mut style = apart(&own.style, &plain.style)?;
            // The size of the whole text is settled below, and a color of the previous theme has become one of the new theme by now.
            if style.font_size == Some(worn) { style.font_size = None; }
            if style.color.is_some() { style.color = current.style.color; }
            if style.highlight.is_some() { style.highlight = current.style.highlight; }
            run.style.overlay(&style);
        }
        let said = apart(&RichParagraph { runs: Vec::new(), ..own }, &RichParagraph { runs: Vec::new(), ..plain })?;
        *line = RichParagraph { runs: std::mem::take(&mut line.runs), ..said };
    }
    fill(&mut next, lines);
    if let Element::Text { x, y, width, height, visual, .. } = &mut next {
        if !close(frame(was), frame(&made)) { [*x, *y, *width, *height] = frame(was); }
        if was.visual() != made.visual() { *visual = now.visual().cloned(); }
    }
    let reduced = refit(was, &mut next, sides, layouts)?;
    hold(&mut next, layouts[1])?;
    Ok(Some((next, reduced)))
}

/// The texts of a slide that composing may have made, with their places among `texts`. A placeholder that was filled by hand counts too.
fn roles(kind: Kind, texts: &[Element]) -> BTreeMap<Role, usize> {
    let names = composed(texts);
    let named = |element: &Element| names.get(element.bounds().0).and_then(|name| Role::named(name));
    let filled = |element: &Element| placeholder(element).and_then(|index| Role::of(kind).iter().copied().find(|role| role.placeholder() == Some(index)));
    let mut found: BTreeMap<Role, usize> = BTreeMap::new();
    for by in [&named as &dyn Fn(&Element) -> Option<Role>, &filled] {
        for (index, element) in texts.iter().enumerate() {
            if words(element).trim().is_empty() || crate::fields::has_fields(element) || found.values().any(|at| *at == index) { continue; }
            if let Some(role) = by(element).filter(|role| Role::of(kind).contains(role)) { found.entry(role).or_insert(index); }
        }
    }
    found
}

/// What a slide says, as composing takes it.
#[derive(Clone)]
struct Scene {
    kind: Kind,
    /// Where the slide has a picture. It is none of the words.
    place: Option<PicturePlace>,
    /// Whether somebody gave the title its size, which the layout then has. Composing takes no other one.
    sized: bool,
    words: BTreeMap<Role, String>,
    /// Whether the headline is the title of the slide as well, because both say the same.
    entitled: bool,
}

/// The texts of a scene in one design, and what that design had no room for: the sizes before and after of a text that had to get smaller, and
/// the texts that fit at no size that can be read.
#[derive(Clone, Default)]
struct Set { texts: BTreeMap<Role, Element>, reduced: BTreeMap<Role, (f64, f64)>, crowded: BTreeSet<Role>, picture: Option<Frame> }

impl Scene {
    /// The words that composing was given for these texts, and what it made of them. The lines inside a paragraph come from composing as a rule.
    /// Where it would set others, somebody typed the breaks, and they belong to the words.
    fn read(kind: Kind, place: Option<PicturePlace>, page: &Page, at: &BTreeMap<Role, usize>, side: &Side<'_>, layout: &SlideLayout) -> Result<Option<(Self, Set)>> {
        let written: BTreeMap<Role, &str> = at.iter().map(|(role, index)| (*role, words(&page.texts[*index]))).collect();
        let mut scene = Self {
            kind, place, sized: false,
            words: at.iter().map(|(role, index)| (*role, authored(&page.texts[*index]))).collect(),
            entitled: !at.contains_key(&Role::Title) && at.get(&Role::Headline).is_some_and(|index| placeholder(&page.texts[*index]) == Some(TITLE)),
        };
        loop {
            let Some(set) = scene.set(side, layout)? else { return Ok(None); };
            let mut typed = false;
            for (role, text) in &mut scene.words {
                if text != written[role] && set.texts.get(role).is_none_or(|made| words(made) != written[role]) { written[role].clone_into(text); typed = true; }
            }
            if !typed { return Ok(Some((scene, set))); }
        }
    }

    fn compose(&self, theme: &Theme, layout: &SlideLayout, tokens: &DesignTokens) -> Result<Staged> {
        let words = |role: Role| self.words.get(&role).map(String::as_str);
        // Composing needs a title and a headline. Nobody sees one that the slide does not have.
        let needed = |role: Role| words(role).unwrap_or("-");
        let mut blocks = BTreeMap::new();
        for (role, slot) in [(Role::Subtitle, "subtitle"), (Role::Meta, "meta"), (Role::Number, "number"), (Role::Attribution, "attribution"), (Role::Lead, "lead-message")] {
            if let Some(text) = words(role) { blocks.insert(slot.to_owned(), CompositionBlock::Text { paragraphs: lines(text) }); }
        }
        let (slot, text) = match self.kind { Kind::Cover | Kind::Section => ("title", needed(Role::Title)), Kind::Statement => ("statement", needed(Role::Headline)), Kind::Closing => ("message", needed(Role::Headline)) };
        blocks.insert(slot.to_owned(), match words(Role::Source) { Some(source) => CompositionBlock::Quote { text: text.into(), attribution: source.into() }, None => CompositionBlock::Statement { text: text.into() } });
        let chrome = Chrome { title: needed(if self.entitled { Role::Headline } else { Role::Title }), footer: words(Role::Footer).unwrap_or_default(), number: None, layouts: std::slice::from_ref(layout) };
        compose(self.kind, Kept { place: self.place, sized: self.sized }, tokens, theme, SCENE, &chrome, &blocks, Vec::new(), None)
    }

    /// These texts in a design: at its own sizes where they fit, else as much smaller as they need. `None` where there is no room for any words.
    fn set(&self, side: &Side<'_>, layout: &SlideLayout) -> Result<Option<Set>> {
        let role = |id: &str| id.strip_prefix(SCENE).and_then(|name| Role::named(name.strip_prefix('-')?));
        let (mut scene, mut layout, mut tokens, mut set) = (self.clone(), layout.clone(), side.tokens.clone(), Set::default());
        for (role, text) in &mut scene.words {
            // More than composing takes. It is measured as it is, below.
            let most = if role.leads(self.kind) { 400 } else if *role == Role::Source { 200 } else { continue };
            if text.chars().count() > most { set.crowded.insert(*role); *text = "-".into(); }
        }
        loop {
            let staged = scene.compose(side.theme, &layout, &tokens).and_then(|staged| Ok((crate::layout::first_overflow(&staged.elements, side.theme)?, staged)));
            let crowded = match staged {
                Ok((None, staged)) => { set.picture = staged.picture; set.texts = staged.elements.into_iter().filter_map(|element| Some((role(element.bounds().0)?, element))).collect(); return Ok(Some(set)); }
                Ok((Some(id), _)) => role(&id),
                Err(error) => match overflowing(&error) { Some(id) => role(id), None => return Err(error) },
            };
            let Some(role) = crowded else { return Ok(None); };
            match smaller(self.kind, role, self.sized, &mut layout, &mut tokens) {
                Some((from, to)) => set.reduced.entry(role).or_insert((from, to)).1 = to,
                None if set.crowded.insert(role) => { scene.words.insert(role, "-".into()); }
                None => return Ok(None),
            }
        }
    }
}

/// The next smaller size. All presets have even sizes, and a step is small enough to go unnoticed.
fn step(size: f64) -> f64 { (size * 0.47).floor() * 2.0 }

/// Makes the size from which composing sets a text one step smaller, and gives it before and after. `None` at the last one that can be read.
fn smaller(kind: Kind, role: Role, sized: bool, layout: &mut SlideLayout, tokens: &mut DesignTokens) -> Option<(f64, f64)> {
    let least = if role.leads(kind) { SMALLEST_HEADLINE } else { tokens.type_scale.minimum };
    // Composing tries a headline at the sizes of a title and of a statement by itself, and a title at smaller ones too.
    let pictured = Kind::of(&layout.id).is_some_and(|(_, place)| place.is_some());
    let most = if role == Role::Headline { tokens.type_scale.statement } else if role == Role::Title && role.leads(kind) && !sized { least_title(f64::INFINITY, tokens, pictured) } else { f64::INFINITY };
    let size = if role == Role::Footer || role == Role::Source && kind == Kind::Closing { &mut tokens.type_scale.caption } else {
        let index = role.placeholder()?;
        // The digits of a section are as large as their frame is high.
        match layout.elements.iter_mut().find(|element| placeholder(element) == Some(index))? { Element::Text { height, font_size, .. } => if role == Role::Number { height } else { font_size }, _ => return None }
    };
    let from = size.min(most);
    let to = step(from);
    if to < least { return None; }
    *size = to;
    Some((from, to))
}

fn words(element: &Element) -> &str { match element { Element::Text { text, .. } => text, _ => "" } }

fn placeholder(element: &Element) -> Option<u32> { match element { Element::Text { format, .. } => format.placeholder.as_ref().map(|placeholder| placeholder.index), _ => None } }

fn follows(element: &Element) -> bool { matches!(element, Element::Text { format, .. } if format.inherit_layout) }

/// Whether a text leaves its look to its frame and its lines to the text engine.
fn open(element: &Element) -> bool { matches!(element, Element::Text { format, .. } if bare(&format.paragraphs)) }

pub(crate) fn frame(element: &Element) -> Frame { let (_, x, y, width, height) = element.bounds(); [x, y, width, height] }

pub(crate) fn fits(element: &Element, theme: &Theme) -> Result<bool> { Ok(crate::layout::first_overflow(std::slice::from_ref(element), theme)?.is_none()) }

/// The size that all words of a text have: the one that each of its runs says, or that of its frame.
fn size(element: &Element) -> f64 {
    let Element::Text { font_size, format, .. } = element else { return 0.0; };
    let mut said = format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter(|run| !run.text.is_empty()).map(|run| run.style.font_size);
    said.next().flatten().filter(|size| said.all(|other| other == Some(*size))).unwrap_or(*font_size)
}

/// The size of the largest words of a text box or a shape.
fn largest(element: &Element) -> f64 {
    let (Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. }) = element else { return 0.0; };
    paragraphs(text, format).iter().flat_map(|line| &line.runs).filter(|run| !run.text.is_empty()).map(|run| run.style.font_size.unwrap_or(*font_size)).reduce(f64::max).unwrap_or(*font_size)
}

/// Says the size of a text, which is `worn` now, where it belongs: in its frame, or in its runs if the text follows a layout of another size or
/// is larger than a frame can say. Runs with a size of their own keep it.
pub(crate) fn say_size(element: &mut Element, worn: f64, size: f64) {
    let (Element::Text { text, font_size, format, .. } | Element::Shape { text, font_size, format, .. }) = element else { return; };
    if !format.inherit_layout { *font_size = size.min(120.0); }
    let said = (size != *font_size).then_some(size);
    // A text without paragraphs is Japanese in the file, and stays so with those that it gets for its size.
    let plain = format.paragraphs.is_empty();
    let mut paragraphs = paragraphs(text, format);
    for run in paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| run.style.font_size.is_none_or(|own| own == worn)) {
        run.style.font_size = said;
        if plain && !run.text.is_empty() { run.style.language = Some("ja-JP".into()); }
    }
    format.paragraphs = if bare(&paragraphs) { Vec::new() } else { paragraphs };
}

/// Gives a text another size, and its lines the pitch that goes with it.
fn resize(element: &mut Element, to: f64) {
    let from = size(element);
    if let Element::Text { format, .. } = element {
        for paragraph in &mut format.paragraphs { if let Some(spacing) = &mut paragraph.line_spacing { *spacing = spacing.scaled(to / from, 1); } }
    }
    say_size(element, from, to);
}

/// Makes a text smaller until it fits its frame, and gives its size before and after.
fn ease(element: &mut Element, least: f64, at_once: bool, theme: &Theme) -> Result<Option<(f64, f64)>> {
    let from = size(element);
    let mut to = from;
    while !fits(element, theme)? {
        let next = if at_once { least } else { step(to) };
        if next >= to || next < least { break; }
        to = next;
        resize(element, to);
    }
    Ok((to < from).then_some((from, to)))
}

/// The entries of `own` that `made` does not have, or has with another value.
fn apart<T: Serialize + DeserializeOwned>(own: &T, made: &T) -> Result<T> { sifted(own, made, false) }

/// The entries that both have with the same value.
fn common<T: Serialize + DeserializeOwned>(own: &T, other: &T) -> Result<T> { sifted(own, other, true) }

fn sifted<T: Serialize + DeserializeOwned>(own: &T, other: &T, same: bool) -> Result<T> {
    let (mut own, other) = (serde_json::to_value(own)?, serde_json::to_value(other)?);
    if let Value::Object(entries) = &mut own { entries.retain(|key, value| (other.get(key) == Some(&*value)) == same); }
    Ok(serde_json::from_value(own)?)
}

/// What somebody changed in the look of a text: the style of all its words, and for each character that is not a space what its run and its
/// paragraph say besides, and whether it begins that paragraph.
struct Changes { whole: RunStyle, marks: Vec<(RunStyle, RichParagraph, bool)> }

impl Changes {
    fn between(own: &Element, made: &Element) -> Result<Self> {
        let basis = spelled(made).into_iter().next().unwrap_or_default();
        let style = basis.runs.first().map(|run| run.style.clone()).unwrap_or_default();
        let plain = RichParagraph { runs: Vec::new(), ..basis };
        let framed = match own { Element::Text { format, .. } => format.bullet, _ => Bullet::None };
        let mut found = Vec::new();
        for mut paragraph in spelled(own) {
            let runs = std::mem::take(&mut paragraph.runs);
            let said = apart(&paragraph, &plain)?;
            // Only the first line of a paragraph has its bullet. The others stand below its words.
            let bulleted = said.bullet.unwrap_or(framed) != Bullet::None;
            let below = if bulleted { RichParagraph { bullet: Some(Bullet::None), bullet_character: None, bullet_color: None, numbering: None, number_start: None, ..said.clone() } } else { said.clone() };
            let mut started = false;
            for run in runs {
                let count = run.text.chars().filter(|character| !character.is_whitespace()).count();
                if count == 0 { continue; }
                let (style, first) = (apart(&run.style, &style)?, usize::from(!started));
                if !started { found.push((style.clone(), said.clone(), !paragraph.continued, first)); started = true; }
                if count > first { found.push((style, below.clone(), false, count - first)); }
            }
        }
        let mut whole = found.first().map(|(style, ..)| style.clone()).unwrap_or_default();
        for (style, ..) in &found { whole = common(&whole, style)?; }
        // The frame of a text cannot say these.
        whole = RunStyle { baseline: None, highlight: None, language: None, alternative_language: None, ..whole };
        let mut marks = Vec::new();
        for (style, said, begins, count) in found { marks.extend(std::iter::repeat_n((apart(&style, &whole)?, said, begins), count)); }
        Ok(Self { whole, marks })
    }

    /// The marks on the same words in other lines.
    fn on(&self, lines: Vec<RichParagraph>) -> Result<Vec<RichParagraph>> {
        if self.marks.iter().all(|(style, said, _)| *style == Default::default() && *said == Default::default()) { return Ok(lines); }
        let (mut at, mut above) = (0, RichParagraph::default());
        lines.into_iter().map(|line| {
            let (said, begins) = self.marks.get(at).map(|(_, said, begins)| (said.clone(), *begins)).unwrap_or_default();
            // Where somebody began a paragraph with a look of its own, it begins again. Otherwise a line behind a break goes on with its paragraph.
            let line = if line.continued && begins && said != RichParagraph::default() { RichParagraph { runs: line.runs, ..above.clone() } } else { line };
            if !line.continued { above = RichParagraph { runs: Vec::new(), ..line.clone() }; }
            let mut runs = Vec::new();
            for run in &line.runs {
                for character in run.text.chars() {
                    if !character.is_whitespace() { at += 1; }
                    let mut style = run.style.clone();
                    if let Some((own, ..)) = self.marks.get(at.saturating_sub(1)) { style.overlay(own); }
                    append(&mut runs, character.to_string(), style);
                }
            }
            let (mut own, said) = (serde_json::to_value(&line)?, serde_json::to_value(RichParagraph { runs: if runs.is_empty() { line.runs.clone() } else { runs }, ..said })?);
            if let (Value::Object(own), Value::Object(said)) = (&mut own, said) { own.extend(said); }
            let line: RichParagraph = serde_json::from_value(own)?;
            // Behind a line break it has the look of its paragraph.
            Ok(if line.continued { RichParagraph { runs: line.runs, continued: true, ..Default::default() } } else { line })
        }).collect()
    }
}

/// The paragraphs of a text with the whole look of their words, whether the runs say it, as they do in a file, or their frame.
fn spelled(element: &Element) -> Vec<RichParagraph> {
    let Element::Text { text, font_size, color, bold, format, .. } = element else { return Vec::new(); };
    // A text that says no language was not given one by anybody.
    let frame = RunStyle { language: None, ..RunStyle::frame(*font_size, color, *bold, format) };
    let mut paragraphs = paragraphs(text, format);
    for paragraph in &mut paragraphs {
        brief(paragraph, format);
        for run in &mut paragraph.runs { let mut style = frame.clone(); style.overlay(&run.style); run.style = style; }
    }
    paragraphs
}

/// Leaves out of a paragraph what goes without saying in its frame.
fn brief(paragraph: &mut RichParagraph, format: &TextFormat) {
    if paragraph.alignment == Some(format.alignment) { paragraph.alignment = None; }
    // A paragraph that chooses its character or its way of counting says that it has a bullet as well.
    let chosen = paragraph.bullet_character.is_some() || paragraph.numbering.is_some() || paragraph.number_start.is_some();
    if paragraph.bullet == Some(format.bullet) && !chosen { paragraph.bullet = None; }
    if paragraph.line_spacing == Some(OPEN) { paragraph.line_spacing = None; }
}

/// Puts words into a text.
fn fill(element: &mut Element, mut paragraphs: Vec<RichParagraph>) {
    let Element::Text { text, font_size, color, bold, format, .. } = element else { return; };
    let frame = RunStyle::frame(*font_size, color, *bold, format);
    for paragraph in &mut paragraphs { brief(paragraph, format); for run in &mut paragraph.runs { run.style.drop_frame_style(&frame); } }
    *text = plain_text(&paragraphs);
    format.paragraphs = if bare(&paragraphs) { Vec::new() } else { paragraphs };
}

/// Gives a text or a template what somebody chose for all words of the text; its size is another matter.
fn dress(element: &mut Element, style: &RunStyle) {
    let Element::Text { color, bold, format, .. } = element else { return; };
    if let Some(value) = &style.color { color.clone_from(value); }
    *bold = style.bold.unwrap_or(*bold);
    format.italic = style.italic.unwrap_or(format.italic);
    format.underline = style.underline.unwrap_or(format.underline);
    if style.font_family.is_some() { format.font_family.clone_from(&style.font_family); }
}

/// A look that somebody chose. A color of the previous theme has become one of the new theme by now.
fn recolored(style: RunStyle, was: &Element, now: &Element) -> RunStyle {
    match (was, now) { (Element::Text { color: was, .. }, Element::Text { color: now, .. }) if style.color.as_ref() == Some(was) => RunStyle { color: Some(now.clone()), ..style }, _ => style }
}

/// Whether a text stands where composing puts it. A title and a date line grow upwards with their words and a headline downwards. What has its
/// place from another text is somewhere else once that text is `edited`.
fn in_place(kind: Kind, role: Role, own: Frame, made: Frame, offered: Option<Frame>, edited: bool) -> bool {
    let [x, y, width, height] = own;
    close(own, made) || offered.is_some_and(|offered| close(own, offered)) || near(x, made[0]) && near(width, made[2]) && match role {
        Role::Title if role.leads(kind) => near(y + height, made[1] + made[3]),
        Role::Meta => near(y + height, made[1] + made[3]),
        Role::Headline => near(y, made[1]),
        Role::Number | Role::Attribution | Role::Source | Role::Lead => edited,
        _ => false,
    }
}

/// A file keeps places in units that are no fractions of a pixel.
fn near(one: f64, other: f64) -> bool { (one - other).abs() < 0.6 }

pub(crate) fn close(one: Frame, other: Frame) -> bool { one.iter().zip(other).all(|(one, other)| near(*one, other)) }

/// What somebody changed in one text: its look, its size and its place.
struct Edit { changes: Changes, size: Option<f64>, frame: Option<Frame> }

/// Takes over what somebody changed in the frame of a text, as it is `now`. A template gets only what its lines are measured with.
fn keep(own: &Element, made: &Element, now: &Element, next: &mut Element, template: bool) {
    let (Element::Text { format: own, .. }, Element::Text { format: made, .. }, Element::Text { format: now, .. }, Element::Text { format: next, .. }) = (own, made, now, next) else { return; };
    macro_rules! keep { ($($field:ident),*) => { $(if own.$field != made.$field { next.$field.clone_from(&now.$field); })* }; }
    keep!(alignment, vertical, padding);
    if !template { keep!(bullet, hyperlink, placeholder, autofit); }
}

/// Lets a text follow the layout where it is as the layout has it, but for the size of its words. Any other says its look itself.
fn hold(element: &mut Element, layout: &SlideLayout) -> Result<()> {
    let (worn, own) = (size(element), match &*element { Element::Text { format, .. } => format.placeholder.clone(), _ => None });
    if let Some(offered) = offered(layout, own.as_ref()) {
        let mut held = element.clone();
        if let Element::Text { font_size, format, .. } = &mut held { *font_size = offered; format.inherit_layout = true; }
        say_size(&mut held, worn, worn);
        let mut given = held.clone();
        crate::design::follow(&mut given, layout);
        if crate::canonical::bytes(&given)? == crate::canonical::bytes(&held)? { *element = held; return Ok(()); }
    }
    if let Element::Text { format, .. } = element { format.inherit_layout = false; }
    say_size(element, worn, worn);
    Ok(())
}

/// The texts of a slide that opens, divides or closes the deck, for the new preset: by ID, each with its sizes before and after if it had to get
/// smaller. `now` is the slide as its new layout has it.
/// `frames` are those of the picture in both, which a title of several lines makes lower.
#[allow(clippy::type_complexity)]
fn stage(kind: Kind, place: Option<PicturePlace>, page: &Page, now: &[Element], [old, new]: [&Side<'_>; 2], [before, after]: [&SlideLayout; 2], frames: &mut [Option<Frame>; 2]) -> Result<BTreeMap<String, (Element, Option<(f64, f64)>)>> {
    let at = roles(kind, &page.texts);
    let mut settled = BTreeMap::new();
    let Some((scene, made)) = Scene::read(kind, place, page, &at, old, before)? else { return Ok(settled); };
    let texts: BTreeMap<Role, (&Element, &Element, &Element)> = at.iter().filter_map(|(role, index)| {
        let own = &page.texts[*index];
        Some((*role, (own, made.texts.get(role)?, now.iter().find(|element| element.bounds().0 == own.bounds().0)?)))
    }).collect();
    let moved = |own: &Element, made: &Element| !close(frame(own), frame(made));
    let edited = texts.iter().any(|(role, (own, made, _))| role.leads(kind) && moved(own, made));
    let mut edits = BTreeMap::new();
    for (role, (own, made, now)) in &texts {
        let offered = before.elements.iter().find(|template| role.placeholder().is_some() && placeholder(template) == role.placeholder());
        let Changes { whole, marks } = Changes::between(own, made)?;
        let changes = Changes { whole: recolored(whole, own, now), marks };
        // Composing sets a headline in one of a few sizes, and so it does with a title.
        let usual = |own: &f64| offered.is_some_and(|template| size(template) == *own || *role == Role::Title && role.leads(kind) && title_sizes(size(template), &old.tokens, place.is_some()).contains(own))
            || *role == Role::Headline && [old.tokens.type_scale.display, old.tokens.type_scale.title, old.tokens.type_scale.statement].contains(own);
        let size = changes.whole.font_size.filter(|own| !usual(own));
        let frame = Some(frame(own)).filter(|own| !in_place(kind, *role, *own, frame(made), offered.map(frame), edited));
        edits.insert(*role, Edit { changes, size, frame });
    }
    let shifted = |role: Role| role.anchored() && edits.get(&role).is_some_and(|edit| edit.frame.is_some());
    // What somebody changed goes into the layout that the texts are composed with, so that their lines are measured in it: always the look,
    // and the place for those that have another one.
    let composed = |places: bool| -> Result<Option<Set>> {
        let (mut layout, mut scene) = (after.clone(), scene.clone());
        for (role, edit) in &edits {
            let (own, made, now) = texts[role];
            let Some(template) = layout.elements.iter_mut().find(|template| role.placeholder().is_some() && placeholder(template) == role.placeholder()) else { continue; };
            dress(template, &edit.changes.whole);
            keep(own, made, now, template, true);
            let Element::Text { x, y, width, height, font_size, .. } = template else { continue; };
            if let Some(size) = edit.size.filter(|_| *role != Role::Number) {
                *font_size = size.min(120.0);
                scene.sized |= *role == Role::Title && role.leads(kind);
            }
            if let Some(frame) = edit.frame.filter(|_| places && role.anchored()) {
                // A title that was put above or beside the large digits has their room as well.
                let digits = after.elements.iter().find(|template| placeholder(template) == Some(NUMERAL)).map_or(0.0, |template| template.bounds().4);
                if *role == Role::Title && frame[1] < crate::composition_stage::TITLE_TOP + digits { scene.words.remove(&Role::Number); }
                [*x, *y, *width, *height] = frame;
            }
        }
        if crate::canonical::bytes(&layout)? == crate::canonical::bytes(after)? { Ok(None) } else { scene.set(new, &layout) }
    };
    let Some(plain) = scene.set(new, after)? else { return Ok(settled); };
    *frames = [made.picture.or(frames[0]), plain.picture.or(frames[1])];
    let dressed = composed(false)?;
    let placed = if texts.keys().any(|role| shifted(*role)) { composed(true)? } else { None };
    for (role, edit) in &edits {
        let (own, made, now) = texts[role];
        // Words that somebody typed into a placeholder are left to it as long as they fit there.
        let typed = open(own) && !open(made);
        if typed && follows(now) && fits(now, new.theme)? { settled.insert(own.bounds().0.to_owned(), (now.clone(), None)); continue; }
        let set = if shifted(*role) || role.trails() && shifted(Role::Headline) { placed.as_ref().filter(|set| !set.crowded.contains(role)) } else { None };
        let (set, framed) = (set.or(dressed.as_ref()).unwrap_or(&plain), set.is_some());
        let Some(mut element) = set.texts.get(role).cloned() else { continue; };
        // These have no template of their own for all of their look. They borrow it from that of another text, which somebody may have given another one.
        if let Some(own) = plain.texts.get(role).filter(|_| matches!(role, Role::Number | Role::Source | Role::Lead | Role::Footer)) {
            let ([x, y, width, height], [left, _, wide, high]) = (frame(&element), frame(own));
            if [x, width] == [left, wide] {
                element = own.clone();
                // The line above a title stands on it, and what belongs to a headline hangs below it.
                if let Element::Text { y: top, .. } = &mut element { *top = if *role == Role::Number { y + height - high } else { y }; }
            } else if let (Element::Text { color, bold, format, .. }, Element::Text { color: hue, bold: weight, format: look, .. }) = (&mut element, own) {
                (*bold, format.italic, format.underline, format.alignment) = (*weight, look.italic, look.underline, look.alignment);
                color.clone_from(hue);
                format.font_family.clone_from(&look.font_family);
            }
        }
        if let Element::Text { id, x, y, width, height, visual, .. } = &mut element {
            own.bounds().0.clone_into(id);
            *visual = now.visual().cloned();
            if let Some(frame) = edit.frame.filter(|_| !(framed && role.anchored())) { [*x, *y, *width, *height] = frame; }
        }
        dress(&mut element, &edit.changes.whole);
        keep(own, made, now, &mut element, false);
        if let Some(size) = edit.size.filter(|_| !role.anchored() && *role != Role::Attribution) { resize(&mut element, size); }
        let composed = if set.crowded.contains(role) { lines(&scene.words[role]) } else { match &element { Element::Text { text, format, .. } => paragraphs(text, format), _ => Vec::new() } };
        // Line breaks that composing would not make are somebody's own, and stay as long as the text fits with them.
        let mut broken = element.clone();
        let own_lines = !typed && !set.crowded.contains(role) && words(own) != words(made);
        if let Some(line) = composed.first().filter(|_| own_lines) {
            let lines = words(own).split('\n').map(|words| { let mut line = line.clone(); line.runs.truncate(1); if let Some(run) = line.runs.first_mut() { run.text = words.into(); } line }).collect();
            fill(&mut broken, edit.changes.on(lines)?);
        }
        if own_lines && fits(&broken, new.theme)? { element = broken; } else { fill(&mut element, edit.changes.on(composed)?); }
        let mut reduced = set.reduced.get(role).copied();
        if fits(own, old.theme)? {
            let least = if role.leads(kind) { SMALLEST_HEADLINE } else { new.tokens.type_scale.minimum };
            if let Some((from, to)) = ease(&mut element, least, false, new.theme)? { reduced = Some((reduced.map_or(from, |(from, _)| from), to)); }
        }
        hold(&mut element, after)?;
        settled.insert(own.bounds().0.to_owned(), (element, reduced));
    }
    Ok(settled)
}
