//! What the file of an opened deck shows once the deck has another theme, or a slide another layout.
//!
//! The model has six digits for a changed theme color, such as the first accent a quarter darker (`native_color`), and a shape has the
//! gradient or the line that the style matrix of its master gives it (`shape_style`). The file goes on naming the theme color and the style. So
//! the file shows something else when a color of its theme changes or a slide moves to another master, and the deck has to show the same.
//!
//! `Following` gives these values to a deck that was edited, except where the same edit gave an element others. `Shown::expect` is its
//! counterpart for the writer: what a deck shows only because of its theme is no edit, and stays in the file as the theme color it is. `Tied`
//! keeps such digits from an edit that gives every color with the digits of a theme color the name of that color.

use crate::{design::{ColorPlace, Design, SlideLayout, colors, deck_colors_mut, master_theme}, document::ImportedOrigin, model::{Deck, Element, Slide, element_list}, native::NativeDeck, origin_cache::Origin, package::Package, reading::Reading, text_styles::{TextStyles, source, visit}, Error, Result};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet}, sync::Arc};

/// The masters, the layouts and the slides of a deck that do not get their colors and styles from where they have them in another deck.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub(crate) struct Environment {
    /// The colors of each master.
    masters: BTreeMap<String, BTreeMap<String, String>>,
    /// The master of each layout.
    layouts: BTreeMap<String, String>,
    /// For each slide the one that it is in the other deck, and its layout.
    slides: BTreeMap<String, (String, String)>,
}

/// The layout of a slide and its master.
fn place<'a>(slide: &Slide, deck: &'a Deck) -> Option<(&'a str, &'a str)> { deck.design.as_ref()?.layout_or_first(slide.layout_id.as_deref()).map(|layout| (layout.id.as_str(), layout.master_id.as_str())) }

impl Environment {
    /// How `deck` differs from `base`. A master or a layout that `base` does not have counts where a part of `base` has moved to it.
    pub(crate) fn of(base: &Deck, deck: &Deck) -> Self {
        let mut result = Self::default();
        let (Some(old), Some(new)) = (&base.design, &deck.design) else { return result };
        for slide in &deck.slides {
            let (Some(before), Some(layout)) = (source(base, slide), new.layout_or_first(slide.layout_id.as_deref())) else { continue };
            if old.layout_or_first(before.layout_id.as_deref()).is_none_or(|before| before.id != layout.id) { result.slides.insert(slide.id.clone(), (before.id.clone(), layout.id.clone())); }
        }
        for layout in &new.layouts {
            let moved = match old.layouts.iter().find(|before| before.id == layout.id) { Some(before) => before.master_id != layout.master_id, None => result.slides.values().any(|(_, id)| *id == layout.id) };
            if moved { result.layouts.insert(layout.id.clone(), layout.master_id.clone()); }
        }
        for master in &new.masters {
            let colors = &master_theme(new, &master.id).colors;
            let other = match old.masters.iter().find(|before| before.id == master.id) { Some(before) => master_theme(old, &before.id).colors != *colors, None => result.layouts.values().any(|id| *id == master.id) };
            if other { result.masters.insert(master.id.clone(), colors.clone()); }
        }
        result
    }

    pub(crate) fn is_empty(&self) -> bool { self.masters.is_empty() && self.layouts.is_empty() && self.slides.is_empty() }

    fn affects(&self, layout: &SlideLayout) -> bool { self.layouts.contains_key(&layout.id) || self.masters.contains_key(&layout.master_id) }
}

/// A deck as `Environment::of` needs it, without what its slides show.
pub(crate) fn bare(deck: &Deck) -> Deck {
    let mut result = Deck { version: deck.version, title: String::new(), width: deck.width, height: deck.height, slides: Vec::new(), design: None, embedded_fonts: Vec::new(), auxiliary_design: None };
    result.slides = deck.slides.iter().map(|slide| Slide { id: slide.id.clone(), title: String::new(), background: String::new(), elements: Vec::new(), notes: String::new(), notes_paragraphs: Vec::new(), layout_id: slide.layout_id.clone(), inherit_background: false, hide_master_graphics: false, native_source_id: slide.native_source_id.clone(), review: None }).collect();
    result.design = deck.design.as_ref().map(|design| Design {
        theme: design.theme.clone(),
        masters: design.masters.iter().map(|master| crate::design::Master { id: master.id.clone(), name: String::new(), background: String::new(), elements: Vec::new(), theme: master.theme.clone() }).collect(),
        layouts: design.layouts.iter().map(|layout| SlideLayout { id: layout.id.clone(), name: String::new(), master_id: layout.master_id.clone(), source_id: None, background: None, hide_master_graphics: None, elements: Vec::new() }).collect(),
    });
    result
}

/// A master, a layout or a slide of the file as it shows in a deck. Its pictures are left out.
#[derive(Debug)]
struct Part { background: Option<String>, elements: Vec<Element> }

/// The parts of a file that show otherwise in a deck than they do in the file. The slides go by their ID in the deck.
#[derive(Debug, Default)]
pub(crate) struct Shown { masters: BTreeMap<String, Arc<Part>>, layouts: BTreeMap<String, Arc<Part>>, slides: BTreeMap<String, Arc<Part>> }

/// The parts of the file of `origin` that show otherwise in `deck`, or `None` where all of them are as `native` has them.
pub(crate) fn shown(origin: &Origin, native: &NativeDeck, deck: &Deck) -> Result<Option<Arc<Shown>>> {
    let environment = Environment::of(&native.deck, deck);
    if environment.is_empty() { return Ok(None); }
    let Some(design) = &deck.design else { return Ok(None) };
    // Besides these differences a reading goes by the whole themes, by the masters that the file does not have, and by the layouts to which slides have moved.
    let masters: Vec<_> = design.masters.iter().map(|master| (&master.background, master_theme(design, &master.id))).collect();
    let layouts: Vec<_> = design.layouts.iter().filter(|layout| environment.slides.values().any(|(_, id)| *id == layout.id)).collect();
    let key = crate::origin_cache::digest(&serde_json::to_vec(&(&environment, masters, layouts))?);
    if let Some(shown) = origin.shown(&key) { return Ok(Some(shown)); }
    let shown = Arc::new(Shown::read(origin.package()?, native, deck, &environment)?);
    origin.remember_shown(key, &shown);
    Ok(Some(shown))
}

impl Shown {
    /// Writes the masters and the layouts of `deck` into the package, as a save does, and reads what is on them.
    fn read(mut package: Package, native: &NativeDeck, deck: &Deck, environment: &Environment) -> Result<Self> {
        let (Some(old), Some(design)) = (&native.deck.design, &deck.design) else { return Ok(Self::default()) };
        let main = crate::pptx::relationship_targets(&package, "", "officeDocument")?.into_values().next().ok_or_else(|| Error::Invalid("presentation missing".into()))?;
        let topology = crate::native_design::prepare(&mut package, native, deck, &main)?;
        crate::native_design::patch_themes(&mut package, design, &topology.masters, !native.first)?;
        let record = native.metadata.as_ref().map(|metadata| crate::provenance::Record::of(&package, metadata)).transpose()?;
        let canvas = (native.deck.width, native.deck.height);
        let scale = crate::native::page_scale(&package, &main, canvas)?;
        let styles = TextStyles::default();
        // No answer here depends on the first reading.
        styles.looks.differ();
        let part = |background, mut elements: Vec<Element>| { leave_pictures(&mut elements); Arc::new(Part { background, elements }) };
        let mut result = Self::default();
        for binding in native.masters.iter().filter(|binding| environment.masters.contains_key(&binding.id)) {
            let (_, background, elements, _) = crate::native::read_part(&package, &binding.path, binding.id.clone(), scale, &[], &mut Vec::new(), record.as_ref(), canvas, master_theme(design, &binding.id), Some(&styles))?;
            result.masters.insert(binding.id.clone(), part(background, elements));
        }
        for binding in &native.layouts {
            let Some(layout) = design.layouts.iter().find(|layout| layout.id == binding.id).filter(|layout| environment.affects(layout)) else { continue };
            let master = result.masters.get(&layout.master_id).map(|part| part.elements.as_slice()).or_else(|| old.masters.iter().find(|master| master.id == layout.master_id).map(|master| master.elements.as_slice()));
            let (_, background, elements, _) = crate::native::read_part(&package, &binding.path, binding.id.clone(), scale, master.unwrap_or_default(), &mut Vec::new(), record.as_ref(), canvas, master_theme(design, &layout.master_id), Some(&styles))?;
            result.layouts.insert(binding.id.clone(), part(background, elements));
        }
        for slide in &deck.slides {
            let (Some(before), Some(layout)) = (source(&native.deck, slide), design.layout_or_first(slide.layout_id.as_deref())) else { continue };
            let moved = environment.slides.contains_key(&slide.id);
            if !moved && !environment.affects(layout) { continue; }
            // A copy of a slide shows what the slide does.
            if let Some(same) = Some(&before.id).filter(|id| !moved && !environment.slides.contains_key(*id)).and_then(|id| result.slides.get(id)) { let same = Arc::clone(same); result.slides.insert(slide.id.clone(), same); continue; }
            let binding = native.slides.iter().find(|part| part.id == before.id).ok_or_else(|| Error::Invalid("native slide missing".into()))?;
            let mut layout = layout.clone();
            if let Some(part) = result.layouts.get(&layout.id) { layout.elements = part.elements.clone(); }
            // A text that did not follow its layout when the file was read does not begin to because the slide has another one.
            let follows = crate::design_presets::is_second(&layout) && old.layout_or_first(before.layout_id.as_deref()).is_some_and(crate::design_presets::is_second);
            let read = |package: &Package, styles: &TextStyles| crate::native::read_slide(package, &binding.path, slide.id.clone(), scale, &layout, follows, &mut Vec::new(), record.as_ref(), canvas, master_theme(design, &layout.master_id), Some(styles));
            let (_, background, elements, _) = if moved {
                let mut package = package.clone();
                let target = topology.layouts.iter().find(|part| part.id == layout.id).ok_or_else(|| Error::Unsupported("native slide layout missing".into()))?;
                crate::native_save::place_slide(&mut package, binding, &before.elements, &target.path)?;
                let styles = TextStyles::default();
                styles.looks.differ();
                read(&package, &styles)?
            } else { read(&package, &styles)? };
            result.slides.insert(slide.id.clone(), part(background, elements));
        }
        Ok(result)
    }

    /// What the background of a part of the file shows. `kind` is 0 for a slide of the deck, 1 for a layout and 2 for a master.
    pub(crate) fn background(&self, kind: usize, id: &str) -> Option<&str> { [&self.slides, &self.layouts, &self.masters][kind].get(id)?.background.as_deref() }

    /// Gives the masters and the layouts of `original` what they show in `deck`, and answers the slides of the file as they show there, by
    /// the ID of the slide of `deck`. `native` is `original` as it was read.
    pub(crate) fn expect(&self, original: &mut NativeDeck, native: &NativeDeck, deck: &Deck) -> Result<BTreeMap<String, Slide>> {
        let (Some(before), Some(read)) = (&mut original.deck.design, &native.deck.design) else { return Ok(BTreeMap::new()) };
        for master in &mut before.masters {
            let (Some(part), Some(read)) = (self.masters.get(&master.id), read.masters.iter().find(|read| read.id == master.id)) else { continue };
            carry(&mut master.elements, None, &read.elements, &part.elements, Kind::Placed)?;
            if let Some(background) = &part.background { master.background.clone_from(background); }
        }
        for layout in &mut before.layouts {
            let (Some(part), Some(read)) = (self.layouts.get(&layout.id), read.layouts.iter().find(|read| read.id == layout.id)) else { continue };
            let moved = deck.design.as_ref().and_then(|design| design.layouts.iter().find(|after| after.id == layout.id)).is_some_and(|after| after.master_id != read.master_id);
            carry(&mut layout.elements, None, &read.elements, &part.elements, if moved { Kind::Moved } else { Kind::Placed })?;
            if moved { displace(&mut layout.elements, &read.elements, &part.elements); }
            layout.background.clone_from(&part.background);
        }
        let mut slides = BTreeMap::new();
        for after in &deck.slides {
            let (Some(part), Some(read)) = (self.slides.get(&after.id), source(&native.deck, after)) else { continue };
            let mut slide = original.deck.slides.iter().find(|slide| slide.id == read.id).ok_or_else(|| Error::Invalid("native slide missing".into()))?.clone();
            let moved = place(read, &native.deck) != place(after, deck);
            carry(&mut slide.elements, None, &read.elements, &part.elements, if moved { Kind::Moved } else { Kind::Placed })?;
            if moved { displace(&mut slide.elements, &read.elements, &part.elements); }
            if let (false, Some(background)) = (slide.inherit_background, &part.background) { slide.background.clone_from(background); }
            slides.insert(after.id.clone(), slide);
        }
        Ok(slides)
    }
}

/// The bytes of the pictures are not needed, and there can be many of them.
fn leave_pictures(elements: &mut [Element]) {
    for element in elements {
        match element { Element::Picture { base64, svg, .. } => { base64.clear(); *svg = None; } Element::Group { children, .. } => leave_pictures(children), _ => {} }
    }
}

/// What an edit of the themes, the masters or the layouts of a deck changes on the parts of its file.
pub(crate) struct Following { native: Arc<NativeDeck>, before: Option<Arc<Shown>>, after: Option<Arc<Shown>> }

impl Following {
    /// `None` for every other edit.
    pub(crate) fn of(origin: &ImportedOrigin, before: &Deck, after: &Deck) -> Result<Option<Self>> {
        if Environment::of(before, after).is_empty() { return Ok(None); }
        use base64::{Engine, engine::general_purpose::STANDARD};
        let origin = Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("origin base64".into()))?);
        let (_, native) = origin.native()?;
        Ok(Some(Self { before: shown(&origin, &native, before)?, after: shown(&origin, &native, after)?, native }))
    }

    /// Gives `deck` what its parts show since the edit. `before` is the deck before it. A text that follows its layout, on a slide that got
    /// another one, has a turn of its own (`late`): its style is completed first (`text_styles::complete_edits`), and only what it states
    /// itself follows here.
    pub(crate) fn apply(&self, before: &Deck, deck: &mut Deck, late: bool) -> Result<()> {
        let (Some(file), Some(old)) = (&self.native.deck.design, &before.design) else { return Ok(()) };
        let places: Vec<_> = deck.slides.iter().map(|slide| place(slide, deck).map(|(layout, master)| (layout.to_owned(), master.to_owned()))).collect();
        if let Some(design) = deck.design.as_mut().filter(|_| !late) {
            for master in &mut design.masters {
                let (Some(read), Some(old)) = (file.masters.iter().find(|read| read.id == master.id), old.masters.iter().find(|old| old.id == master.id)) else { continue };
                let [was, now] = [&self.before, &self.after].map(|shown| shown.as_ref().and_then(|shown| shown.masters.get(&master.id)));
                carry(&mut master.elements, Some(&old.elements), was.map_or(&read.elements, |part| &part.elements), now.map_or(&read.elements, |part| &part.elements), Kind::Placed)?;
                let [was, now] = [was, now].map(|part| part.map_or(Some(&read.background), |part| part.background.as_ref()));
                if let (Some(was), Some(now)) = (was, now) { if master.background == *was && old.background == *was { master.background.clone_from(now); } }
            }
            for layout in &mut design.layouts {
                let (Some(read), Some(old)) = (file.layouts.iter().find(|read| read.id == layout.id), old.layouts.iter().find(|old| old.id == layout.id)) else { continue };
                let [was, now] = [&self.before, &self.after].map(|shown| shown.as_ref().and_then(|shown| shown.layouts.get(&layout.id)));
                let kind = if old.master_id == layout.master_id { Kind::Placed } else { Kind::Moved };
                carry(&mut layout.elements, Some(&old.elements), was.map_or(&read.elements, |part| &part.elements), now.map_or(&read.elements, |part| &part.elements), kind)?;
                let [was, now] = [was, now].map(|part| part.map_or(&read.background, |part| &part.background));
                if layout.background == *was && old.background == *was { layout.background.clone_from(now); }
            }
        }
        for (slide, place_now) in deck.slides.iter_mut().zip(places) {
            let (Some(read), Some(old)) = (source(&self.native.deck, slide), source(before, slide)) else { continue };
            let moved = place(old, before) != place_now.as_ref().map(|(layout, master)| (layout.as_str(), master.as_str()));
            if late && !moved { continue; }
            let was = self.before.as_ref().and_then(|shown| shown.slides.get(&old.id));
            let now = self.after.as_ref().and_then(|shown| shown.slides.get(&slide.id));
            let kind = if late { Kind::Inheriting } else if moved { Kind::Moved } else { Kind::Placed };
            carry(&mut slide.elements, Some(&old.elements), was.map_or(&read.elements, |part| &part.elements), now.map_or(&read.elements, |part| &part.elements), kind)?;
            let own = |slide: &Slide| (!slide.inherit_background).then(|| slide.background.clone());
            let [was, now] = [was, now].map(|part| part.map_or_else(|| own(read), |part| part.background.clone()));
            if let (Some(was), Some(now)) = (was, now) { if own(slide).as_ref() == Some(&was) && own(old).as_ref() == Some(&was) { slide.background = now; } }
        }
        Ok(())
    }
}

/// The colors of a deck that are a changed color of its theme in the file, and have the digits of another color of the theme: in many themes one
/// accent is a tint of another. A new theme gives each of them its own new color.
pub(crate) struct Tied {
    /// The colors of the theme of the deck.
    theme: BTreeMap<String, String>,
    /// The digits of each such color of an element.
    places: BTreeMap<Place, Colors>,
}

/// A slide (0), a layout (1) or a master (2), and an element of it, or none for the background.
type Place = (usize, String, String);
type Colors = BTreeMap<ColorPlace, String>;

impl Tied {
    pub(crate) fn of(origin: &ImportedOrigin, deck: &mut Deck) -> Result<Option<Self>> {
        if Reading::of(origin) != Reading::Second { return Ok(None); }
        let Some(theme) = deck.design.as_ref().map(|design| design.theme.colors.clone()) else { return Ok(None) };
        let named = |color: &str| theme.values().any(|value| value.eq_ignore_ascii_case(color));
        let mut found: BTreeMap<Place, Colors> = BTreeMap::new();
        deck_colors_mut(deck, &mut |(kind, id), element, place, color| { found.entry((kind, id.to_owned(), element.to_owned())).or_default().insert(place, color.clone()); });
        found.retain(|_, colors| colors.values().any(|color| named(color)));
        if found.is_empty() { return Ok(None); }
        use base64::{Engine, engine::general_purpose::STANDARD};
        let origin = Origin::new(STANDARD.decode(&origin.base64).map_err(|_| Error::Invalid("origin base64".into()))?);
        let (_, native) = origin.native()?;
        // What the file shows with other digits in every theme names one of its colors.
        let mut other = bare(deck); other.design.clone_from(&deck.design);
        let Some(design) = &mut other.design else { return Ok(None) };
        for theme in std::iter::once(&mut design.theme).chain(design.masters.iter_mut().filter_map(|master| master.theme.as_mut())) {
            for color in theme.colors.values_mut() { if let Ok(value) = u32::from_str_radix(color, 16) { *color = format!("{:06X}", (value ^ 0x0055_5555) & 0x00FF_FFFF); } }
        }
        let (was, now) = (shown(&origin, &native, deck)?, shown(&origin, &native, &other)?);
        let mut places = BTreeMap::new();
        for (place, mut list) in found {
            let (kind, id, element) = (place.0, &place.1, &place.2);
            let read = match kind {
                0 => deck.slides.iter().find(|slide| &slide.id == id).and_then(|slide| source(&native.deck, slide)).map(|slide| (Some(&slide.background), slide.elements.as_slice())),
                1 => native.deck.design.as_ref().and_then(|design| design.layouts.iter().find(|layout| &layout.id == id)).map(|layout| (layout.background.as_ref(), layout.elements.as_slice())),
                _ => native.deck.design.as_ref().and_then(|design| design.masters.iter().find(|master| &master.id == id)).map(|master| (Some(&master.background), master.elements.as_slice())),
            };
            let Some(read) = read else { continue };
            let [was, now] = [&was, &now].map(|shown| {
                let part = shown.as_ref().and_then(|shown| [&shown.slides, &shown.layouts, &shown.masters][kind].get(id));
                let (background, elements) = part.map_or(read, |part| (part.background.as_ref(), part.elements.as_slice()));
                if element.is_empty() { return background.into_iter().map(|color| (ColorPlace::PAGE, color.clone())).collect::<Colors>(); }
                let mut list = Colors::new();
                if let Some(same) = element_list(elements).into_iter().find(|other| other.bounds().0 == element) { colors(same, &mut |place, color| { list.insert(place, color.to_owned()); }); }
                list
            });
            // With other words or rows than in the file a color can have another place. It is known by its digits there.
            let edited = list.keys().ne(was.keys());
            let differs = |(place, color): (&ColorPlace, &String)| now.get(place) != Some(color);
            list.retain(|place, color| {
                let color = &*color;
                if !named(color) { return false; }
                if was.get(place) == Some(color) { return differs((place, color)); }
                edited && was.iter().filter(|(other, shown)| other.role == place.role && *shown == color).any(differs)
            });
            if !list.is_empty() { places.insert(place, list); }
        }
        Ok((!places.is_empty()).then_some(Self { theme, places }))
    }

    /// Gives the colors that got the name of another one their digits back, for `Following` to give them their new ones.
    pub(crate) fn keep(&self, deck: &mut Deck) {
        deck_colors_mut(deck, &mut |(kind, id), element, place, color| {
            let Some(digits) = self.places.get(&(kind, id.to_owned(), element.to_owned())).and_then(|colors| colors.get(&place)) else { return };
            if color.strip_prefix('@').and_then(|key| self.theme.get(key)).is_some_and(|old| old.eq_ignore_ascii_case(digits)) { color.clone_from(digits); }
        });
    }
}

/// What of the elements of a part may follow.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// The part stands where it stood, with other colors: an element that is as it was read becomes the one that is read now.
    Placed,
    /// The part has another layout or master, whose text styles do not reach its texts by themselves: colors, lines and effects follow.
    Moved,
    /// The texts of a moved slide that follow its layout.
    Inheriting,
}

/// The values that a theme or a style matrix gives, besides colors.
const LOOKS: [&str; 19] = ["fill", "stroke_width", "opacity", "gradient", "shadow", "glow", "soft_edge", "reflection", "blur", "distance", "angle", "radius", "start_opacity", "end_opacity", "end_position", "dashed", "start_arrow", "arrow", "highlight"];

/// An element without its children, which follow on their own, and without the bytes of a picture.
fn value(element: &Element) -> Result<Value> {
    Ok(match element { Element::Group { visual, .. } | Element::Picture { visual, .. } => json!({"visual": visual}), _ => serde_json::to_value(element)? })
}

fn put(element: &mut Element, value: Value) -> Result<()> {
    if let Element::Group { visual, .. } | Element::Picture { visual, .. } = element { *visual = serde_json::from_value(value["visual"].clone())?; } else { *element = serde_json::from_value(value)?; }
    Ok(())
}

/// Takes out of the runs of a text what they do not have in `was`. A run that the file sets as the former layout does would state that look on another layout, but what of it stays there is
/// settled by then (`text_styles::complete_edits`).
fn unstated(format: &mut Value, was: &Value) {
    let paragraphs = format["paragraphs"].as_array_mut().into_iter().flatten().enumerate();
    for (at, paragraph) in paragraphs {
        for (run, own) in paragraph["runs"].as_array_mut().into_iter().flatten().enumerate() {
            let was = &was["paragraphs"][at]["runs"][run]["style"];
            if let Some(style) = own["style"].as_object_mut() { style.retain(|name, _| was.get(name).is_some_and(|was| !was.is_null())); }
        }
    }
}

/// Gives the elements of `target` that are as in `was` what they are in `now`. `edited` has them before the edit: what an edit gave them stays.
fn carry(target: &mut [Element], edited: Option<&[Element]>, was: &[Element], now: &[Element], kind: Kind) -> Result<()> {
    fn all(elements: &[Element]) -> BTreeMap<&str, &Element> { element_list(elements).into_iter().map(|element| (element.bounds().0, element)).collect() }
    let (was, now, edited) = (all(was), all(now), edited.map(all).unwrap_or_default());
    visit(target, &mut |element| {
        let id = element.bounds().0.to_owned();
        let (Some(was), Some(now)) = (was.get(id.as_str()), now.get(id.as_str())) else { return Ok(()) };
        let inherits = matches!(element, Element::Text { format, .. } if format.inherit_layout);
        if kind == Kind::Moved && inherits || kind == Kind::Inheriting && !inherits { return Ok(()); }
        let (was, mut now) = (value(was)?, value(now)?);
        if kind == Kind::Inheriting { if let Some(format) = now.get_mut("format") { unstated(format, &was["format"]); } }
        if was == now { return Ok(()); }
        let before = edited.get(id.as_str()).map(|element| value(element)).transpose()?;
        let mut next = value(element)?;
        if next == was && before.as_ref().is_none_or(|before| *before == was) && (kind == Kind::Placed || was["type"] != now["type"]) { return put(element, now); }
        // What was a rectangle and gets a line is another kind of element. It keeps what an edit made of it.
        if was["type"] != now["type"] { return Ok(()); }
        if kind == Kind::Inheriting {
            let (Some(next), Some(was), Some(now)) = (next.get_mut("format"), was.get("format"), now.get("format")) else { return Ok(()) };
            follow(next, before.as_ref().and_then(|before| before.get("format")), was, now);
        } else { follow(&mut next, before.as_ref(), &was, &now); }
        // The first color of a gradient is the fill as well, and its opacity is that of its stops.
        if let Some(color) = next["visual"]["gradient"]["stops"][0].get("color").cloned() {
            next["fill"] = color;
            if let Some(visual) = next["visual"].as_object_mut() { visual.remove("opacity"); }
        }
        put(element, next)
    })
}

/// Takes the frame from every object of `target` that its layout or its master gave it and that has another one there now, or none. The deck keeps
/// the old one, which is an edit for the writer then. A text that follows its layout goes with it.
fn displace(target: &mut [Element], was: &[Element], now: &[Element]) {
    let find = |elements: &[Element], id: &str| elements.iter().find(|element| element.bounds().0 == id).map(crate::native::placed_at);
    for element in target.iter_mut().filter(|element| !matches!(element, Element::Text { format, .. } if format.inherit_layout)) {
        let id = element.bounds().0.to_owned();
        if find(was, &id).is_some_and(|was| find(now, &id).as_ref() != Some(&was)) { crate::native::take_place(element); }
    }
}

fn is_color(value: &Value) -> bool { value.as_str().is_some_and(|value| value.starts_with('@') || value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit())) }

/// A gradient without its colors.
fn blend(value: &Value) -> Option<Value> {
    let mut gradient = value.get("visual")?.get("gradient").filter(|gradient| gradient.is_object())?.clone();
    for stop in gradient.get_mut("stops").and_then(Value::as_array_mut).into_iter().flatten() { stop["color"] = Value::Null; }
    Some(gradient)
}

/// Changes the colors and looks of `target` from those of `was` to those of `now`, value by value.
fn follow(target: &mut Value, edited: Option<&Value>, was: &Value, now: &Value) {
    if was == now { return; }
    // A plain fill that becomes a gradient, or a gradient of another kind, is one value with the color of the fill.
    if was.get("fill").is_some() && blend(was) != blend(now) {
        let fill = |value: &Value| (value["fill"].clone(), value["visual"]["gradient"].clone());
        if fill(target) == fill(was) && edited.is_none_or(|edited| fill(edited) == fill(was)) {
            let (color, gradient) = fill(now);
            target["fill"] = color;
            if !target["visual"].is_object() { target["visual"] = json!({}); }
            if let Some(visual) = target["visual"].as_object_mut() { if gradient.is_null() { visual.remove("gradient"); } else { visual.insert("gradient".into(), gradient); } }
        }
        let mut was = was.clone(); let mut now = now.clone();
        for value in [&mut was, &mut now] { value["fill"] = Value::Null; if let Some(visual) = value["visual"].as_object_mut() { visual.remove("gradient"); } }
        return follow(target, edited, &was, &now);
    }
    match (target, was, now) {
        (Value::Object(target), Value::Object(was), Value::Object(now)) => {
            for key in was.keys().chain(now.keys()).collect::<BTreeSet<_>>() {
                let given = |value: &serde_json::Map<String, Value>| value.get(key).filter(|value| !value.is_null()).cloned();
                let (from, to) = (given(was), given(now));
                if from == to { continue; }
                let nested = |value: &Option<Value>| value.as_ref().is_some_and(|value| value.is_object() || value.is_array());
                if key == "visual" || nested(&from) && nested(&to) {
                    let empty = json!({});
                    let (from, to) = (from.unwrap_or_else(|| empty.clone()), to.unwrap_or_else(|| empty.clone()));
                    let inner = target.entry(key.clone()).or_insert(Value::Null);
                    if inner.is_null() { *inner = if from.is_array() { json!([]) } else { empty.clone() }; }
                    follow(inner, edited.map(|edited| edited.get(key).filter(|value| !value.is_null()).unwrap_or(&empty)), &from, &to);
                    if inner.as_object().is_some_and(serde_json::Map::is_empty) || inner.as_array().is_some_and(Vec::is_empty) { target.remove(key); }
                    continue;
                }
                if !LOOKS.contains(&key.as_str()) && ![&from, &to].into_iter().flatten().all(is_color) { continue; }
                if given(target) != from || edited.and_then(Value::as_object).is_some_and(|edited| given(edited) != from) { continue; }
                match to { Some(to) => { target.insert(key.clone(), to); } None => { target.remove(key); } }
            }
        }
        (Value::Array(target), Value::Array(was), Value::Array(now)) if was.len() == now.len() => {
            let edited = edited.and_then(Value::as_array);
            if target.len() == was.len() && edited.is_none_or(|edited| edited.len() == was.len()) {
                for (index, item) in target.iter_mut().enumerate() { follow(item, edited.map(|edited| &edited[index]), &was[index], &now[index]); }
            } else {
                // The edit gave a text other paragraphs, or a paragraph other runs. They still have the colors that they had.
                let mut colors = BTreeMap::new();
                for (was, now) in was.iter().zip(now) { pairs(was, now, &mut colors); }
                for item in target { recolor(item, &colors); }
            }
        }
        _ => {}
    }
}

/// The colors of `was` with those that stand at their place in `now`, and `None` for a color that became several.
fn pairs(was: &Value, now: &Value, colors: &mut BTreeMap<String, Option<String>>) {
    match (was, now) {
        (Value::Object(was), Value::Object(now)) => for (key, was) in was { if let Some(now) = now.get(key) { pairs(was, now, colors); } },
        (Value::Array(was), Value::Array(now)) if was.len() == now.len() => for (was, now) in was.iter().zip(now) { pairs(was, now, colors); },
        (Value::String(from), Value::String(to)) if is_color(was) && is_color(now) => {
            let entry = colors.entry(from.clone()).or_insert_with(|| Some(to.clone()));
            if entry.as_ref() != Some(to) { *entry = None; }
        }
        _ => {}
    }
}

fn recolor(value: &mut Value, colors: &BTreeMap<String, Option<String>>) {
    match value {
        Value::Object(value) => for (key, value) in value { if key != "text" { recolor(value, colors); } },
        Value::Array(value) => for value in value { recolor(value, colors); },
        Value::String(color) => if let Some(Some(next)) = colors.get(color.as_str()) { color.clone_from(next); },
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slide that moved to a layout which the file does not have takes the places of its texts from the layout of the deck. The same request may have
    /// read the file with that layout before an edit and reads it again after the edit.
    #[test]
    fn a_reading_that_is_kept_belongs_to_the_layout_to_which_a_slide_has_moved() {
        let deck = crate::design::assign_layout(crate::editing::create_plain("moved".into(), "Moved".into()).unwrap().deck, "slide-1", "title-content").unwrap();
        let document: crate::document::Document = serde_json::from_value(crate::execute_request(json!({"op":"new_document","id":"moved","deck":deck})).unwrap()).unwrap();
        let origin = Origin::new(crate::document::structural_bytes(&document).unwrap().0);
        let (_, native) = origin.native().unwrap();
        let moved = |left: f64| {
            let mut deck = native.deck.clone();
            let design = deck.design.as_mut().unwrap();
            let mut layout = design.layout_or_first(deck.slides[0].layout_id.as_deref()).unwrap().clone();
            layout.id = "another".into();
            for element in &mut layout.elements { if let Element::Text { x, width, .. } = element { (*x, *width) = (left, 400.0); } }
            design.layouts.push(layout);
            deck.slides[0].layout_id = Some("another".into());
            deck
        };
        let decks = [80.0, 240.0].map(moved);
        let read = |deck: &Deck| shown(&origin, &native, deck).unwrap().unwrap();
        let fresh = decks.each_ref().map(|deck| format!("{:?}", read(deck)));
        assert_ne!(fresh[0], fresh[1]);
        let _request = crate::origin_cache::keeping();
        assert_eq!(decks.each_ref().map(|deck| format!("{:?}", read(deck))), fresh);
        assert!(Arc::ptr_eq(&read(&decks[1]), &read(&decks[1])), "the same deck is read once");
    }
}
